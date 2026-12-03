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
    matches!(value.get("status_msg").and_then(Value::as_str), Some("Accepted"))
}

pub fn is_pending(value: &Value) -> bool {
    value.get("pending").and_then(Value::as_bool) == Some(true)
}

pub fn status_code(value: &Value) -> Option<i64> {
    value.get("status_code").and_then(|code| {
        code.as_i64().or_else(|| code.as_str().and_then(|text| text.trim().parse().ok()))
    })
}

pub fn is_accepted(value: &Value) -> bool {
    status_code(value) == Some(10) || value.get("status_msg").and_then(Value::as_str) == Some("Accepted")
}

/// A short, localized verdict line.
pub fn verdict(value: &Value) -> String {
    if is_pending(value) {
        return tr("result.pending");
    }
    let message = value.get("status_msg").and_then(Value::as_str).unwrap_or("");
    let key = match status_code(value) {
        Some(10) => Some("verdict.accepted"),
        Some(11) => Some("verdict.wrong"),
        Some(12) => Some("verdict.memory"),
        Some(14) => Some("verdict.timeout"),
        Some(15) => Some("verdict.runtime"),
        Some(20) => Some("verdict.compile"),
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
}
