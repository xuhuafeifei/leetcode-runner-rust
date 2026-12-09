//! HTML for the problem panel, and the comment header written into a file.

use crate::config::Site;
use crate::i18n::tr;
use crate::model::Question;

const CSS: &str = r#"
:root { color-scheme: light dark; }
body { margin: 0; padding: 14px 16px 24px; font: 14px/1.65 -apple-system, "SF Pro Text", "PingFang SC", sans-serif; color: #1f2328; background: #fff; word-break: break-word; }
@media (prefers-color-scheme: dark) { body { color: #e6edf3; background: #1c1f24; } a { color: #6cb6ff; } .hint { color: #8b949e; } pre, code, .badge, .tag { background: #24292f; } }
h1 { font-size: 17px; margin: 0 0 8px; line-height: 1.35; }
a { color: #0b62c4; text-decoration: none; }
.meta { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin: 0 0 12px; font-size: 12px; }
.badge, .tag { padding: 1px 8px; border-radius: 999px; background: #00000010; }
.easy { color: #1a9f5a; } .medium { color: #d99100; } .hard { color: #e04949; }
.hint { color: #57606a; font-size: 12.5px; }
.content img { max-width: 100%; height: auto; }
.content pre { padding: 10px 12px; border-radius: 8px; overflow-x: auto; font: 12.5px/1.5 ui-monospace, SFMono-Regular, Menlo, monospace; background: #0000000a; }
.content code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
.content p { margin: 0 0 10px; }
.content ul, .content ol { margin: 0 0 10px; padding-left: 22px; }
"#;

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Make relative / protocol-relative media URLs absolute against the site.
pub fn rewrite_media_urls(html: &str, site: Site) -> String {
    let base = site.base();
    let mut out = html.to_owned();
    for attr in ["src=\"", "src='", "href=\"", "href='"] {
        let quote = if attr.ends_with('"') { '"' } else { '\'' };
        let mut from = 0;
        while let Some(rel) = out[from..].find(attr) {
            let start = from + rel + attr.len();
            let Some(end) = out[start..].find(quote) else { break };
            let end = start + end;
            let url = &out[start..end];
            let absolute = absolute_url(url, &base);
            if absolute != url {
                out.replace_range(start..end, &absolute);
                from = start + absolute.len() + 1;
            } else {
                from = end + 1;
            }
        }
    }
    out
}

fn absolute_url(url: &str, base: &str) -> String {
    let url = url.trim();
    if url.is_empty() || url.starts_with("data:") || url.starts_with("blob:") || url.starts_with('#') {
        return url.to_owned();
    }
    if url.starts_with("//") {
        return format!("https:{url}");
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        return url.to_owned();
    }
    if url.starts_with('/') {
        return format!("{base}{url}");
    }
    format!("{base}/{url}")
}

/// Drops the parts of LeetCode's statement HTML that must not run in the panel.
fn sanitize(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while i < html.len() {
        let mut skipped = false;
        for tag in ["<script", "<iframe", "<object", "<embed", "<style"] {
            if lower[i..].starts_with(tag) {
                let close = format!("</{}", &tag[1..]);
                match lower[i..].find(&close) {
                    Some(offset) => {
                        i += offset;
                        i += lower[i..].find('>').map_or(0, |end| end + 1);
                    }
                    None => i = html.len(),
                }
                skipped = true;
                break;
            }
        }
        if skipped {
            continue;
        }
        let c = html[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    let mut cleaned = out.replace("javascript:", "").replace("data:text/html", "");
    // Strip inline event handlers (onload=, onclick=, …).
    while let Some(start) = cleaned.to_ascii_lowercase().find(" on") {
        let rest = &cleaned[start + 3..];
        if let Some(eq) = rest.find('=') {
            let after_eq = &rest[eq + 1..];
            let end = match after_eq.chars().next() {
                Some('"') => after_eq[1..].find('"').map(|i| start + 3 + eq + 1 + 1 + i + 1),
                Some('\'') => after_eq[1..].find('\'').map(|i| start + 3 + eq + 1 + 1 + i + 1),
                _ => after_eq.find(|c: char| c.is_whitespace() || c == '>').map(|i| start + 3 + eq + 1 + i),
            };
            if let Some(end) = end {
                cleaned.replace_range(start..end, "");
                continue;
            }
        }
        break;
    }
    cleaned
}

pub fn html_to_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut last_space = false;
    let mut i = 0;
    while i < html.len() {
        let ch = html[i..].chars().next().unwrap_or(' ');
        if ch == '<' {
            in_tag = true;
            let lower = html[i..].to_ascii_lowercase();
            if ["</p", "</pre", "</li", "<br", "</h", "</div"].iter().any(|tag| lower.starts_with(tag)) {
                text.push('\n');
                last_space = true;
            }
            i += 1;
            continue;
        }
        if ch == '>' {
            in_tag = false;
            i += 1;
            continue;
        }
        if in_tag {
            i += ch.len_utf8();
            continue;
        }
        if ch.is_whitespace() {
            if !last_space {
                text.push(' ');
                last_space = true;
            }
        } else {
            text.push(ch);
            last_space = false;
        }
        i += ch.len_utf8();
    }
    decode_entities(&text).lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_owned()
}

fn decode_entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn difficulty_key(difficulty: &str) -> Option<&'static str> {
    match difficulty.to_ascii_lowercase().as_str() {
        "easy" => Some("difficulty.easy"),
        "medium" => Some("difficulty.medium"),
        "hard" => Some("difficulty.hard"),
        _ => None,
    }
}

fn difficulty_class(difficulty: &str) -> &'static str {
    match difficulty.to_ascii_lowercase().as_str() {
        "easy" => "easy",
        "medium" => "medium",
        "hard" => "hard",
        _ => "hint",
    }
}

fn difficulty_label(difficulty: &str) -> String {
    difficulty_key(difficulty).map(tr).unwrap_or_else(|| difficulty.to_owned())
}

pub fn statement_html(question: &Question, site: Site, zh: bool, file: Option<&str>) -> String {
    let title = escape(&format!("{}. {}", question.question_frontend_id, question.display_title(zh)));
    let mut meta = String::new();
    if let Some(difficulty) = question.difficulty.as_deref() {
        meta.push_str(&format!(
            "<span class=\"badge {}\">{}</span>",
            difficulty_class(difficulty),
            escape(&difficulty_label(difficulty))
        ));
    }
    if question.is_paid_only {
        meta.push_str(&format!("<span class=\"badge\">{}</span>", escape(&tr("problem.paidOnly"))));
    }
    for tag in question.topic_tags.iter().take(6) {
        let name = if zh { tag.translated_name.clone().unwrap_or_else(|| tag.name.clone()) } else { tag.name.clone() };
        meta.push_str(&format!("<span class=\"tag\">{}</span>", escape(&name)));
    }
    let url = format!("{}/problems/{}/", site.base(), question.title_slug);
    meta.push_str(&format!(
        "<a href=\"{}\" target=\"_blank\">{}</a>",
        escape(&url),
        escape(&tr("problem.openInBrowser"))
    ));

    let mut extra = String::new();
    if let Some(file) = file {
        extra.push_str(&format!("<p class=\"hint\">{}{}</p>", escape(&tr("problem.file")), escape(file)));
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>{CSS}</style></head><body>\
         <h1>{title}</h1><div class=\"meta\">{meta}</div>{extra}\
         <div class=\"content\">{}</div></body></html>",
        sanitize(&question.statement(zh))
    )
}

fn value_text(value: &serde_json::Value, key: &str) -> String {
    match value.get(key) {
        Some(serde_json::Value::Array(items)) => {
            items.iter().filter_map(|item| item.as_str()).collect::<Vec<_>>().join("\n")
        }
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(num)) => num.to_string(),
        _ => String::new(),
    }
}

fn push_labeled_block(out: &mut String, label: &str, body: &str) {
    if body.trim().is_empty() {
        return;
    }
    out.push_str(&format!(
        "<div class=\"case\"><div class=\"case-label\">{}</div><pre>{}</pre></div>",
        escape(label),
        escape(body)
    ));
}

fn string_list(value: &serde_json::Value, key: &str) -> Vec<String> {
    match value.get(key) {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect(),
        Some(serde_json::Value::String(text)) => vec![text.clone()],
        _ => Vec::new(),
    }
}

fn compare_flags(value: &serde_json::Value) -> Option<String> {
    value
        .get("compare_result")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .or_else(|| {
            value.get("correct_answer").and_then(|v| match v {
                serde_json::Value::Bool(true) => Some("1".repeat(
                    value
                        .get("total_testcases")
                        .and_then(|t| t.as_u64().or_else(|| t.as_str()?.parse().ok()))
                        .unwrap_or(0) as usize,
                )),
                _ => None,
            })
        })
}

fn total_cases(value: &serde_json::Value) -> usize {
    value
        .get("total_testcases")
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
        .map(|n| n as usize)
        .or_else(|| compare_flags(value).map(|flags| flags.len()))
        .or_else(|| {
            let answers = string_list(value, "code_answer");
            (!answers.is_empty()).then_some(answers.len())
        })
        .unwrap_or(0)
}

/// Per-case run report, matching JetBrains `createRunCodeResultBuilder`.
fn append_run_cases(out: &mut String, value: &serde_json::Value, data_input: Option<&str>, html: bool) {
    let total = total_cases(value);
    if total == 0 {
        return;
    }
    let flags = compare_flags(value).unwrap_or_default();
    let answers = string_list(value, "code_answer");
    let expected = string_list(value, "expected_code_answer");
    let stdout = string_list(value, "std_output_list");
    let inputs: Vec<&str> = data_input.unwrap_or("").lines().collect();
    let width = if total > 0 && !inputs.is_empty() && inputs.len() % total == 0 {
        inputs.len() / total
    } else {
        0
    };
    for i in 0..total {
        let ok = flags.chars().nth(i).map(|c| c == '1').unwrap_or(false);
        let mark = if ok { "✅" } else { "❌" };
        let title = format!("{} {} {mark}", tr("result.case"), i + 1);
        if html {
            out.push_str(&format!(
                "<div class=\"case\"><div class=\"case-label\">{}</div>",
                escape(&title)
            ));
        } else {
            out.push_str("--------------");
            out.push_str(&title);
            out.push_str("--------------\n");
        }
        if let Some(text) = stdout.get(i).filter(|text| !text.trim().is_empty()) {
            if html {
                push_labeled_block(out, &tr("result.stdout"), text);
            } else {
                out.push_str(&format!("{}:\n{text}\n", tr("result.stdout")));
            }
        }
        if width > 0 {
            let start = i * width;
            let end = (start + width).min(inputs.len());
            let chunk = inputs[start..end].join("\n");
            if !chunk.trim().is_empty() {
                if html {
                    push_labeled_block(out, &tr("result.input"), &chunk);
                } else {
                    out.push_str(&format!("{}:\n{chunk}\n", tr("result.input")));
                }
            }
        }
        if let Some(text) = answers.get(i) {
            if html {
                push_labeled_block(out, &tr("result.output"), text);
            } else {
                out.push_str(&format!("{}:\n{text}\n", tr("result.output")));
            }
        }
        if let Some(text) = expected.get(i) {
            if html {
                push_labeled_block(out, &tr("result.expected"), text);
            } else {
                out.push_str(&format!("{}:\n{text}\n", tr("result.expected")));
            }
        }
        if html {
            out.push_str("</div>");
        }
    }
}

fn append_submit_failure(out: &mut String, value: &serde_json::Value, html: bool) {
    if crate::judge::is_accepted(value) {
        return;
    }
    let title = format!("{} ❌", tr("result.lastCase"));
    if html {
        out.push_str(&format!(
            "<div class=\"case\"><div class=\"case-label\">{}</div>",
            escape(&title)
        ));
    } else {
        out.push_str("--------------");
        out.push_str(&title);
        out.push_str("--------------\n");
    }
    let stdout = value_text(value, "std_output");
    if !stdout.trim().is_empty() {
        if html {
            push_labeled_block(out, &tr("result.stdout"), &stdout);
        } else {
            out.push_str(&format!("{}:\n{stdout}\n", tr("result.stdout")));
        }
    }
    let input = value_text(value, "last_testcase");
    if !input.trim().is_empty() {
        if html {
            push_labeled_block(out, &tr("result.input"), &input);
        } else {
            out.push_str(&format!("{}:\n{input}\n", tr("result.input")));
        }
    }
    let output = value_text(value, "code_output");
    if !output.trim().is_empty() {
        if html {
            push_labeled_block(out, &tr("result.output"), &output);
        } else {
            out.push_str(&format!("{}:\n{output}\n", tr("result.output")));
        }
    }
    let expected = value_text(value, "expected_output");
    if !expected.trim().is_empty() {
        if html {
            push_labeled_block(out, &tr("result.expected"), &expected);
        } else {
            out.push_str(&format!("{}:\n{expected}\n", tr("result.expected")));
        }
    }
    if html {
        out.push_str("</div>");
    }
}

/// Maps LeetCode `Solution.*` line numbers onto the local solution file.
#[derive(Clone, Copy, Default)]
pub struct LocalSource<'a> {
    pub path: &'a str,
    pub line_offset: usize,
    pub core_lines: usize,
}

fn map_judge_text(text: &str, local: Option<LocalSource<'_>>) -> String {
    match local {
        Some(src) if !text.is_empty() => {
            crate::code::remap_judge_error(text, src.path, src.line_offset, src.core_lines)
        }
        _ => text.to_owned(),
    }
}

fn judge_error_text(value: &serde_json::Value, short_key: &str, full_key: &str) -> String {
    let a = value_text(value, short_key);
    let b = value_text(value, full_key);
    if b.len() > a.len() { b } else { a }
}

/// The full verdict as plain text for the IDE console.
pub fn console_report(
    value: &serde_json::Value,
    kind: crate::judge::Kind,
    slug: &str,
    data_input: Option<&str>,
) -> String {
    console_report_with(value, kind, slug, data_input, None)
}

pub fn console_report_with(
    value: &serde_json::Value,
    kind: crate::judge::Kind,
    slug: &str,
    data_input: Option<&str>,
    local: Option<LocalSource<'_>>,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("===== {slug} =====\n"));
    out.push_str(&format!("{}\n", crate::judge::verdict(value)));
    let mut line = Vec::new();
    if let Some(runtime) = value.get("status_runtime").or_else(|| value.get("runtime")).and_then(|v| v.as_str()) {
        line.push(format!("{}: {}", tr("result.runtime"), runtime));
    }
    if let Some(memory) = value.get("status_memory").or_else(|| value.get("memory")).and_then(|v| v.as_str()) {
        line.push(format!("{}: {}", tr("result.memory"), memory));
    }
    if let Some(passed) = value.get("total_correct").and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok())) {
        let total = total_cases(value);
        line.push(format!("{}: {passed}/{total}", tr("result.tests")));
    }
    if !line.is_empty() {
        out.push_str(&line.join("   "));
        out.push('\n');
    }
    let compile = map_judge_text(&judge_error_text(value, "compile_error", "full_compile_error"), local);
    if !compile.trim().is_empty() {
        out.push_str(&format!("{}:\n{compile}\n", tr("result.compile")));
    }
    let runtime_err = map_judge_text(&judge_error_text(value, "runtime_error", "full_runtime_error"), local);
    if !runtime_err.trim().is_empty() {
        out.push_str(&format!("{}:\n{runtime_err}\n", tr("result.runtimeError")));
    }
    match kind {
        crate::judge::Kind::Run => append_run_cases(&mut out, value, data_input, false),
        crate::judge::Kind::Submit => append_submit_failure(&mut out, value, false),
    }
    out.push('\n');
    out
}

/// The verdict as a small HTML block for the statement pane.
pub fn result_fragment(value: &serde_json::Value, kind: crate::judge::Kind, data_input: Option<&str>) -> String {
    result_fragment_with(value, kind, data_input, None)
}

pub fn result_fragment_with(
    value: &serde_json::Value,
    kind: crate::judge::Kind,
    data_input: Option<&str>,
    local: Option<LocalSource<'_>>,
) -> String {
    if crate::judge::is_pending(value) {
        return format!(
            "<div class=\"result pending\"><b>{}</b><p class=\"hint\">{}</p>\
             <button type=\"button\" class=\"action\" data-action=\"refresh-result\">{}</button></div>",
            escape(&tr("result.pending")),
            escape(&tr("result.pendingHint")),
            escape(&tr("action.refreshResult"))
        );
    }
    let accepted = crate::judge::is_accepted(value);
    let class = if accepted { "ok" } else { "bad" };
    let mut out = format!("<div class=\"result {class}\"><b>{}</b>", escape(&crate::judge::verdict(value)));
    let mut facts = Vec::new();
    if let Some(runtime) = value.get("status_runtime").or_else(|| value.get("runtime")).and_then(|v| v.as_str()) {
        facts.push(format!("{} {}", escape(&tr("result.runtime")), escape(runtime)));
    }
    if let Some(memory) = value.get("status_memory").or_else(|| value.get("memory")).and_then(|v| v.as_str()) {
        facts.push(format!("{} {}", escape(&tr("result.memory")), escape(memory)));
    }
    if let Some(passed) = value.get("total_correct").and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok())) {
        let total = total_cases(value);
        facts.push(format!("{} {passed}/{total}", escape(&tr("result.tests"))));
    }
    if !facts.is_empty() {
        out.push_str(&format!("<span class=\"facts\">{}</span>", facts.join(" · ")));
    }
    push_labeled_block(
        &mut out,
        &tr("result.compile"),
        &map_judge_text(&judge_error_text(value, "compile_error", "full_compile_error"), local),
    );
    push_labeled_block(
        &mut out,
        &tr("result.runtimeError"),
        &map_judge_text(&judge_error_text(value, "runtime_error", "full_runtime_error"), local),
    );
    match kind {
        crate::judge::Kind::Run => append_run_cases(&mut out, value, data_input, true),
        crate::judge::Kind::Submit => append_submit_failure(&mut out, value, true),
    }
    out.push_str("</div>");
    out
}

/// Short, remapped error body for the failure popup (runtime / compile).
pub fn judge_error_summary(value: &serde_json::Value, local: Option<LocalSource<'_>>) -> Option<String> {
    let runtime = map_judge_text(&judge_error_text(value, "runtime_error", "full_runtime_error"), local);
    if !runtime.trim().is_empty() {
        return Some(runtime);
    }
    let compile = map_judge_text(&judge_error_text(value, "compile_error", "full_compile_error"), local);
    if !compile.trim().is_empty() {
        return Some(compile);
    }
    None
}

/// The statement without a document wrapper: what the split editor injects.
pub fn statement_fragment(question: &Question, site: Site, zh: bool) -> String {
    let mut out = String::from("<div class=\"meta\">");
    if let Some(difficulty) = question.difficulty.as_deref() {
        out.push_str(&format!(
            "<span class=\"badge {}\">{}</span>",
            difficulty_class(difficulty),
            escape(&difficulty_label(difficulty))
        ));
    }
    if question.is_paid_only {
        out.push_str(&format!("<span class=\"badge\">{}</span>", escape(&tr("problem.paidOnly"))));
    }
    for tag in question.topic_tags.iter().take(6) {
        let name = if zh { tag.translated_name.clone().unwrap_or_else(|| tag.name.clone()) } else { tag.name.clone() };
        out.push_str(&format!("<span class=\"tag\">{}</span>", escape(&name)));
    }
    let url = format!("{}/problems/{}/", site.base(), question.title_slug);
    out.push_str(&format!(
        "<a href=\"#\" data-open=\"{}\">{}</a></div>",
        escape(&url),
        escape(&tr("problem.openInBrowser"))
    ));
    let body = rewrite_media_urls(&sanitize(&question.statement(zh)), site);
    out.push_str(&format!("<div class=\"content\">{body}"));
    if let Some(samples) = samples_block(question) {
        out.push_str(&samples);
    }
    out.push_str("</div>");
    out
}

/// Raw judge samples so the pane still shows inputs when CDN figures fail.
fn samples_block(question: &Question) -> Option<String> {
    let raw = question.sample_input();
    if raw.trim().is_empty() {
        return None;
    }
    Some(format!(
        "<h3>{}</h3><pre>{}</pre>",
        escape(&tr("problem.samples")),
        escape(&raw)
    ))
}

pub fn empty_problem_html() -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>{CSS}</style></head><body>\
         <p class=\"hint\">{}</p></body></html>",
        escape(&tr("problem.empty"))
    )
}

fn comment_line(out: &mut String, comment: &str, text: &str) {
    out.push_str(comment);
    if !text.is_empty() {
        out.push(' ');
        out.push_str(text);
    }
    out.push('\n');
}

/// The comment block at the top of a new solution file.
pub fn file_header(question: &Question, site: Site, lang_slug: &str, zh: bool, statement: bool) -> String {
    let comment = crate::lang::header_comment(lang_slug);
    let mut out = String::new();
    comment_line(&mut out, comment, &format!("{}. {}", question.question_frontend_id, question.display_title(zh)));
    comment_line(&mut out, comment, &format!("{}/problems/{}/", site.base(), question.title_slug));
    if let Some(difficulty) = question.difficulty.as_deref() {
        comment_line(&mut out, comment, &difficulty_label(difficulty));
    }
    out.push('\n');
    if statement {
        let text = html_to_text(&question.statement(zh));
        if !text.is_empty() {
            for line in text.lines() {
                comment_line(&mut out, comment, line);
            }
            out.push('\n');
        }
    }
    out
}

/// The official starter code for a language, or a note when LeetCode has none.
pub fn default_code(question: &Question, lang_slug: &str) -> String {
    question.snippet(lang_slug).map(str::to_owned).unwrap_or_else(|| {
        let comment = crate::lang::header_comment(lang_slug);
        format!("{comment} {}\n", tr("problem.noSnippet"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        Question {
            question_frontend_id: "1".into(),
            title: "Two Sum".into(),
            title_slug: "two-sum".into(),
            difficulty: Some("Easy".into()),
            content: Some("<p>Find <code>two</code> numbers.</p><script>bad()</script>".into()),
            code_snippets: vec![crate::model::CodeSnippet {
                lang: "C++".into(),
                lang_slug: "cpp".into(),
                code: "class Solution {};".into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn statements_lose_scripts_and_handlers() {
        let _host = openidea_plugin::mock::MockHost::install();
        let html = statement_html(&question(), Site::Cn, false, None);
        assert!(html.contains("Find <code>two</code> numbers."));
        assert!(!html.contains("bad()"));
    }

    #[test]
    fn media_urls_become_absolute() {
        let html = rewrite_media_urls(
            r##"<img src="//assets.leetcode.cn/a.png"><img src="/x.png"><a href="#y">"##,
            Site::Cn,
        );
        assert!(html.contains("https://assets.leetcode.cn/a.png"), "{html}");
        assert!(html.contains("https://leetcode.cn/x.png"), "{html}");
        assert!(html.contains(r##"href="#y""##), "{html}");
    }

    #[test]
    fn the_header_follows_the_language_comment() {
        let _host = openidea_plugin::mock::MockHost::install();
        let header = file_header(&question(), Site::Cn, "python3", false, true);
        assert!(header.starts_with("# 1. Two Sum"), "{header}");
        assert!(header.contains("# Find two numbers."));
        assert_eq!(default_code(&question(), "cpp"), "class Solution {};");
    }

    #[test]
    fn html_becomes_plain_text() {
        assert_eq!(html_to_text("<p>a <b>b</b></p><p>c</p>"), "a b\nc");
    }

    #[test]
    fn markdown_keeps_math_and_tables() {
        let html = markdown_to_html("复杂度 $O(\\log n)$\n\n| a | b |\n| - | - |\n| 1 | 2 |\n");
        assert!(html.contains("class=\"math\""), "{html}");
        assert!(html.contains("<table>"), "{html}");
    }

    #[test]
    fn markdown_simplifies_latex_text_commands() {
        let html = markdown_to_html("答案至多为 \\texttt{H} 的个数。由于 \\texttt{H.H}，以及 \\textit{hamsters}。");
        assert!(html.contains("<code>H</code>"), "{html}");
        assert!(html.contains("<code>H.H</code>"), "{html}");
        assert!(html.contains("<em>hamsters</em>"), "{html}");
        assert!(!html.contains("\\texttt"), "{html}");
        assert!(!html.contains("\\textit"), "{html}");
    }

    #[test]
    fn html_articles_are_not_reparsed_as_markdown() {
        let html = markdown_to_html("<p>already <b>html</b></p>");
        assert_eq!(html, "<p>already <b>html</b></p>");
    }
}

/// The list of solution articles for the pane's Solutions tab.
pub fn solutions_fragment(list: &crate::model::SolutionList) -> String {
    if list.edges.is_empty() {
        return format!("<p class=\"hint\">{}</p>", escape(&tr("solutions.empty")));
    }
    let mut out = format!("<p class=\"hint\">{}</p><ul class=\"solutions\">", escape(&tr("solutions.count")));
    for edge in &list.edges {
        let node = &edge.node;
        let author = node
            .author
            .as_ref()
            .and_then(|author| author.display_name())
            .unwrap_or_default();
        let votes = node
            .upvote_count
            .map(|votes| format!(" · {}", tr("solutions.votes").replace("{votes}", &votes.to_string())))
            .unwrap_or_default();
        let lang = node.language_label().unwrap_or_default();
        let mut detail = Vec::new();
        if !lang.is_empty() {
            detail.push(lang);
        }
        if !author.is_empty() {
            detail.push(author);
        }
        let detail = if detail.is_empty() {
            String::new()
        } else {
            format!(" · {}", detail.join(" · "))
        };
        out.push_str(&format!(
            "<li><a href=\"#\" data-slug=\"{}\">{}</a><span class=\"hint\">{}{}</span></li>",
            escape(&node.slug),
            escape(&node.title),
            escape(&detail),
            escape(&votes)
        ));
    }
    out.push_str("</ul>");
    out
}

/// Submission history list for the History tab.
pub fn history_fragment(list: &crate::model::SubmissionList) -> String {
    if list.submissions.is_empty() {
        return format!("<p class=\"hint\">{}</p>", escape(&tr("history.empty")));
    }
    let mut out = format!("<p class=\"hint\">{}</p><ul class=\"solutions\">", escape(&tr("history.count")));
    for item in &list.submissions {
        let status = item.status_display.clone().unwrap_or_else(|| "?".into());
        let lang = item.lang.clone().unwrap_or_default();
        let runtime = item.runtime.clone().unwrap_or_default();
        let memory = item.memory.clone().unwrap_or_default();
        let mut detail = Vec::new();
        if !lang.is_empty() {
            detail.push(lang);
        }
        if !runtime.is_empty() {
            detail.push(runtime);
        }
        if !memory.is_empty() {
            detail.push(memory);
        }
        out.push_str(&format!(
            "<li><a href=\"#\" data-submission=\"{}\" class=\"{}\">{}</a><span class=\"hint\">{}</span></li>",
            escape(&item.id),
            if item.is_accepted() { "ok" } else { "bad" },
            escape(&status),
            escape(&detail.join(" · "))
        ));
    }
    out.push_str("</ul>");
    out
}

/// One submission's detail with an Apply button.
pub fn history_detail_fragment(detail: &crate::model::SubmissionDetail, id: &str) -> String {
    let lang = detail.language_label();
    let mut facts = Vec::new();
    if !lang.is_empty() {
        facts.push(lang);
    }
    if let Some(status) = detail.status_display.as_deref().filter(|text| !text.is_empty()) {
        facts.push(status.to_owned());
    }
    if let Some(runtime) = detail.runtime.as_deref().filter(|text| !text.is_empty()) {
        facts.push(format!("{} {runtime}", tr("result.runtime")));
    }
    if let Some(memory) = detail.memory.as_deref().filter(|text| !text.is_empty()) {
        facts.push(format!("{} {memory}", tr("result.memory")));
    }
    let code = detail.code.as_deref().unwrap_or("").trim();
    let mut out = format!(
        "<div class=\"meta\"><span class=\"hint\">{}</span></div>",
        escape(&facts.join(" · "))
    );
    if code.is_empty() {
        out.push_str(&format!("<p class=\"hint\">{}</p>", escape(&tr("history.noCode"))));
    } else {
        out.push_str(&format!(
            "<button type=\"button\" class=\"action\" data-apply=\"{}\">{}</button><pre class=\"code\">{}</pre>",
            escape(id),
            escape(&tr("action.apply")),
            escape(code)
        ));
    }
    out
}

/// Turns common text-mode LaTeX (`\texttt{…}`, `\textit{…}`, …) into Markdown
/// so solution write-ups don't show raw commands. Skips fenced / inline code.
fn simplify_latex_text(markdown: &str) -> String {
    const CMDS: &[(&str, &str, &str)] = &[
        ("\\texttt{", "`", "`"),
        ("\\textit{", "*", "*"),
        ("\\emph{", "*", "*"),
        ("\\textbf{", "**", "**"),
        ("\\textrm{", "", ""),
        ("\\textsf{", "", ""),
        ("\\text{", "", ""),
    ];
    let bytes = markdown.as_bytes();
    let mut out = String::with_capacity(markdown.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut ticks = 0;
            while i + ticks < bytes.len() && bytes[i + ticks] == b'`' {
                ticks += 1;
            }
            if ticks >= 3 {
                let fence = &markdown[i..i + ticks];
                out.push_str(fence);
                i += ticks;
                if let Some(end) = markdown[i..].find(fence) {
                    out.push_str(&markdown[i..i + end + ticks]);
                    i += end + ticks;
                }
                continue;
            }
            if ticks == 1 {
                out.push('`');
                i += 1;
                if let Some(end) = markdown[i..].find('`') {
                    out.push_str(&markdown[i..=i + end]);
                    i += end + 1;
                }
                continue;
            }
        }
        let mut replaced = false;
        for &(cmd, open, close) in CMDS {
            if markdown[i..].starts_with(cmd) {
                let start = i + cmd.len();
                if let Some(inner) = braced_group(&markdown[start..]) {
                    out.push_str(open);
                    out.push_str(&simplify_latex_text(inner));
                    out.push_str(close);
                    i = start + inner.len() + 1;
                    replaced = true;
                    break;
                }
            }
        }
        if replaced {
            continue;
        }
        let ch = markdown[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Content of a `{…}` group starting at `text` (the first char after `{`).
fn braced_group(text: &str) -> Option<&str> {
    let mut depth = 1usize;
    for (idx, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[..idx]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Turns LeetCode-style `$…$` / `$$…$$` into HTML spans before Markdown runs.
/// Code fences and `` `inline` `` are left alone.
fn protect_math(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len() + 32);
    let bytes = markdown.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Fenced code block: ``` … ```
        if bytes[i] == b'`' {
            let mut ticks = 0;
            while i + ticks < bytes.len() && bytes[i + ticks] == b'`' {
                ticks += 1;
            }
            if ticks >= 3 {
                let fence = &markdown[i..i + ticks];
                out.push_str(fence);
                i += ticks;
                if let Some(end) = markdown[i..].find(fence) {
                    out.push_str(&markdown[i..i + end + ticks]);
                    i += end + ticks;
                }
                continue;
            }
            // Inline code: `…`
            if ticks == 1 {
                out.push('`');
                i += 1;
                if let Some(end) = markdown[i..].find('`') {
                    out.push_str(&markdown[i..=i + end]);
                    i += end + 1;
                }
                continue;
            }
        }
        // Block math $$…$$
        if markdown[i..].starts_with("$$") {
            if let Some(end) = markdown[i + 2..].find("$$") {
                let body = markdown[i + 2..i + 2 + end].trim();
                out.push_str("<div class=\"math-block\">");
                out.push_str(&escape(body));
                out.push_str("</div>\n\n");
                i += 2 + end + 2;
                continue;
            }
        }
        // Inline math $…$ (single $, not $$)
        if bytes[i] == b'$' && !markdown[i..].starts_with("$$") {
            if let Some(end) = markdown[i + 1..].find('$') {
                let body = &markdown[i + 1..i + 1 + end];
                if !body.is_empty() && !body.contains('\n') {
                    out.push_str("<code class=\"math\">");
                    out.push_str(&escape(body));
                    out.push_str("</code>");
                    i += 1 + end + 1;
                    continue;
                }
            }
        }
        let ch = markdown[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Renders a solution body: HTML as-is, otherwise GFM Markdown (+ light math).
pub fn markdown_to_html(markdown: &str) -> String {
    let trimmed = markdown.trim_start();
    // Some articles are already HTML fragments from the site.
    if trimmed.starts_with('<') {
        return markdown.to_owned();
    }
    use pulldown_cmark::{Options, Parser, html};
    let prepared = protect_math(&simplify_latex_text(markdown));
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_SMART_PUNCTUATION);
    let parser = Parser::new_ext(&prepared, options);
    let mut out = String::new();
    html::push_html(&mut out, parser);
    out
}

/// One solution article's body.
pub fn article_fragment(article: &crate::model::SolutionArticle) -> String {
    let lang = article.language_label().unwrap_or_default();
    let author = article.author_name().unwrap_or_default();
    let mut badges = Vec::new();
    if !lang.is_empty() {
        badges.push(format!("<span class=\"badge\">{}</span>", escape(&lang)));
    }
    if !author.is_empty() {
        badges.push(format!("<span class=\"hint\">{}</span>", escape(&author)));
    }
    let meta = if badges.is_empty() {
        String::new()
    } else {
        format!("<div class=\"meta\">{}</div>", badges.join(""))
    };
    format!(
        "<h2>{}</h2>{meta}<div class=\"content md\">{}</div>",
        escape(&article.title),
        sanitize(&markdown_to_html(&article.content))
    )
}
