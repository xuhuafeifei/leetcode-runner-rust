//! Running and submitting code on LeetCode's judge.

use openidea_plugin::Error;
use openidea_plugin::host::{self, Task};
use serde_json::{Value, json};

use crate::api::Client;
use crate::i18n::tr;

const POLL_MS: u64 = 400;
const MAX_POLLS: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Run,
    Submit,
}

pub fn run(
    client: &mut Client,
    slug: &str,
    question_id: &str,
    lang: &str,
    code: &str,
    data_input: &str,
    task: &Task,
) -> Result<Value, Error> {
    let url = format!("{}/problems/{}/interpret_solution/", client.site.base(), slug);
    let body = json!({
        "lang": lang,
        "question_id": question_id,
        "typed_code": code,
        "data_input": data_input,
        "title_slug": slug,
    });
    let value = client.post_json(&url, &body)?.json()?;
    let id = id_of(&value, &["interpret_id", "submission_id"])
        .ok_or_else(|| Error::Failed(format!("{} {}", tr("error.rejected"), short(&value))))?;
    poll(client, slug, &id, task)
}

pub fn submit(client: &mut Client, slug: &str, question_id: &str, lang: &str, code: &str, task: &Task) -> Result<Value, Error> {
    let url = format!("{}/problems/{}/submit/", client.site.base(), slug);
    let body = json!({
        "lang": lang,
        "question_id": question_id,
        "typed_code": code,
        "title_slug": slug,
    });
    let value = client.post_json(&url, &body)?.json()?;
    let id = id_of(&value, &["submission_id", "interpret_id"])
        .ok_or_else(|| Error::Failed(format!("{} {}", tr("error.rejected"), short(&value))))?;
    poll(client, slug, &id, task)
}

/// Re-checks a previously unfinished interpret / submit.
pub fn refresh(client: &mut Client, slug: &str, id: &str, task: &Task) -> Result<Value, Error> {
    poll(client, slug, id, task)
}

fn id_of(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| match value.get(*key) {
        Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
        Some(Value::Number(id)) => Some(id.to_string()),
        _ => None,
    })
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    text.chars().take(160).collect()
}

fn pending_key(slug: &str) -> String {
    format!("pending.{slug}")
}

pub fn store_pending(slug: &str, id: &str) {
    let _ = host::storage::set(&pending_key(slug), id);
}

pub fn take_pending(slug: &str) -> Option<String> {
    let key = pending_key(slug);
    let id = host::storage::get(&key).ok().flatten().filter(|value| !value.is_empty());
    if id.is_some() {
        let _ = host::storage::delete(&key);
    }
    id
}

pub fn peek_pending(slug: &str) -> Option<String> {
    host::storage::get(&pending_key(slug)).ok().flatten().filter(|value| !value.is_empty())
}

fn poll(client: &mut Client, slug: &str, id: &str, task: &Task) -> Result<Value, Error> {
    let url = format!("{}/submissions/detail/{}/check/", client.site.base(), id);
    for attempt in 0..MAX_POLLS {
        if task.is_cancelled() {
            store_pending(slug, id);
            return Err(Error::Cancelled);
        }
        task.report(attempt, Some(MAX_POLLS), None);
        let value = client.get_json(&url)?;
        if is_ready(&value) {
            let _ = host::storage::delete(&pending_key(slug));
            return Ok(value);
        }
        pause(POLL_MS);
    }
    // DESIGN wait model C: keep the id so the panel can refresh later.
    store_pending(slug, id);
    Ok(json!({
        "pending": true,
        "submission_id": id,
        "status_msg": tr("result.pending"),
    }))
}

/// Ready only when the judge published a `status_code` (or Accepted by msg).
pub fn is_ready(value: &Value) -> bool {
    if value.get("pending").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    if status_code(value).is_some() {
        return true;
    }
    matches_accepted_msg(value.get("status_msg").and_then(Value::as_str))
}

pub fn is_pending(value: &Value) -> bool {
    value.get("pending").and_then(Value::as_bool) == Some(true)
}

pub fn status_code(value: &Value) -> Option<i64> {
    value.get("status_code").and_then(|code| {
        code.as_i64().or_else(|| code.as_str().and_then(|text| text.trim().parse().ok()))
    })
}

fn as_count(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()))
}

fn matches_accepted_msg(message: Option<&str>) -> bool {
    matches!(message, Some(msg) if msg.eq_ignore_ascii_case("Accepted") || msg == "通过")
}

/// Case counts from interpret/submit. Prefer these over bare `status_code == 10`:
/// a Run that finishes without crashing often still reports code 10 / "通过"
/// while `total_correct < total_testcases`.
fn case_counts(value: &Value) -> Option<(u64, u64)> {
    let correct = as_count(value, "total_correct")?;
    let total = as_count(value, "total_testcases")
        .or_else(|| {
            value
                .get("compare_result")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().count() as u64)
        })
        .or_else(|| match value.get("code_answer") {
            Some(Value::Array(items)) if !items.is_empty() => Some(items.len() as u64),
            _ => None,
        })?;
    if total == 0 {
        return None;
    }
    Some((correct, total))
}

fn compare_all_passed(value: &Value) -> Option<bool> {
    let flags = value.get("compare_result").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    Some(flags.chars().all(|c| c == '1'))
}

/// True only when every test case passed (JB `isCorrectAnswer` parity).
pub fn is_accepted(value: &Value) -> bool {
    if is_pending(value) {
        return false;
    }
    // Explicit error codes always fail, even if counts look odd.
    match status_code(value) {
        Some(11 | 12 | 13 | 14 | 15 | 16 | 20) => return false,
        _ => {}
    }
    // Always prefer per-case evidence over status_code / "通过".
    if let Some((correct, total)) = case_counts(value) {
        return correct == total;
    }
    if let Some(all) = compare_all_passed(value) {
        return all;
    }
    if let Some(ok) = value.get("correct_answer").and_then(Value::as_bool) {
        return ok;
    }
    status_code(value) == Some(10) || matches_accepted_msg(value.get("status_msg").and_then(Value::as_str))
}

/// A short, localized verdict line.
pub fn verdict(value: &Value) -> String {
    if is_pending(value) {
        return tr("result.pending");
    }
    // Run often returns status_code 10 with failing cases — never trust that alone.
    if let Some((correct, total)) = case_counts(value) {
        return if correct == total {
            tr("verdict.accepted")
        } else {
            tr("verdict.wrong")
        };
    }
    if let Some(all) = compare_all_passed(value) {
        return if all {
            tr("verdict.accepted")
        } else {
            tr("verdict.wrong")
        };
    }
    if let Some(ok) = value.get("correct_answer").and_then(Value::as_bool) {
        return if ok {
            tr("verdict.accepted")
        } else {
            tr("verdict.wrong")
        };
    }
    let message = value.get("status_msg").and_then(Value::as_str).unwrap_or("");
    let key = match status_code(value) {
        Some(10) => Some("verdict.accepted"),
        Some(11) => Some("verdict.wrong"),
        Some(12) => Some("verdict.memory"),
        Some(14) => Some("verdict.timeout"),
        Some(15) => Some("verdict.runtime"),
        Some(20) => Some("verdict.compile"),
        _ if matches_accepted_msg(Some(message)) => Some("verdict.accepted"),
        _ => None,
    };
    match key {
        Some(key) => tr(key),
        None if !message.is_empty() => message.to_owned(),
        None => tr("verdict.unknown"),
    }
}

fn pause(ms: u64) {
    #[cfg(target_arch = "wasm32")]
    std::thread::sleep(std::time::Duration::from_millis(ms));
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_is_not_ready() {
        assert!(!is_ready(&json!({"state": "PENDING"})));
        assert!(!is_ready(&json!({"state": "STARTED", "task_finish_time": 0})));
        assert!(!is_ready(&json!({"pending": true, "submission_id": "1"})));
        assert!(is_ready(&json!({"status_code": 10})));
        assert!(is_ready(&json!({"status_msg": "Accepted"})));
    }

    #[test]
    fn ids_come_from_either_endpoint() {
        assert_eq!(id_of(&json!({"interpret_id": "a"}), &["interpret_id"]).as_deref(), Some("a"));
        assert_eq!(id_of(&json!({"submission_id": 7}), &["submission_id"]).as_deref(), Some("7"));
    }

    #[test]
    fn run_status_10_with_failed_cases_is_not_accepted() {
        let _host = openidea_plugin::mock::MockHost::install();
        let value = json!({
            "status_code": 10,
            "status_msg": "Accepted",
            "run_success": true,
            "total_correct": "1",
            "total_testcases": "3",
            "compare_result": "100",
        });
        assert!(!is_accepted(&value));
        assert_eq!(verdict(&value), tr("verdict.wrong"));
    }

    #[test]
    fn run_status_10_without_total_testcases_uses_compare_result() {
        let _host = openidea_plugin::mock::MockHost::install();
        // Mirrors CN interpret payloads that omit total_testcases but still
        // ship compare_result / code_answer (console can show 1/2 either way).
        let value = json!({
            "status_code": 10,
            "status_msg": "通过",
            "run_success": true,
            "total_correct": 1,
            "compare_result": "01",
            "code_answer": ["false", "false"],
        });
        assert!(!is_accepted(&value));
        assert_eq!(verdict(&value), tr("verdict.wrong"));
    }

    #[test]
    fn run_all_cases_passed_is_accepted() {
        let _host = openidea_plugin::mock::MockHost::install();
        let value = json!({
            "status_code": 10,
            "status_msg": "通过",
            "total_correct": 3,
            "total_testcases": 3,
            "compare_result": "111",
        });
        assert!(is_accepted(&value));
        assert_eq!(verdict(&value), tr("verdict.accepted"));
    }

    #[test]
    fn submit_wrong_answer_code_still_fails() {
        let _host = openidea_plugin::mock::MockHost::install();
        let value = json!({
            "status_code": 11,
            "status_msg": "Wrong Answer",
            "total_correct": 40,
            "total_testcases": 50,
        });
        assert!(!is_accepted(&value));
        assert_eq!(verdict(&value), tr("verdict.wrong"));
    }
}
