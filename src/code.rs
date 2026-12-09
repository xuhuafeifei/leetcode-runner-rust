//! Solution-file helpers ported from the JetBrains plugin's `Question` helpers:
//! wrap the editable region with `lc-start-line` / `lc-end-line`, extract that
//! region for the judge, and replace it when applying a past submission.

/// Marker lines (comment-prefixed) that bound the editable solution body.
pub const LINE_START: &str = "lc-start-line";
pub const LINE_END: &str = "lc-end-line";

/// The text between the start/end markers. Empty when markers are missing or broken.
pub fn core_code(content: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in content.lines() {
        if line.contains(LINE_START) {
            inside = true;
            continue;
        }
        if line.contains(LINE_END) {
            break;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim().to_owned()
}

/// Code to send to the judge: the marked core when present, otherwise the whole file.
pub fn typed_code(content: &str) -> String {
    let core = core_code(content);
    if core.is_empty() { content.trim().to_owned() } else { core }
}

/// How many lines sit above the first line of [`typed_code`] in the local file.
/// Judge `Line N` in `Solution.*` maps to local line `N + offset`.
pub fn typed_code_line_offset(content: &str) -> usize {
    let core = core_code(content);
    if core.is_empty() {
        return 0;
    }
    for (index, line) in content.lines().enumerate() {
        if line.contains(LINE_START) {
            return index + 1;
        }
    }
    0
}

/// Number of lines in the code the judge sees (for ignoring driver traceback frames).
pub fn typed_code_line_count(content: &str) -> usize {
    typed_code(content).lines().count()
}

/// Rewrite LeetCode `Solution.py` line refs to the local solution path when they
/// fall inside the submitted core. Leaves driver / wrapper frames unchanged.
pub fn remap_judge_error(text: &str, local_path: &str, offset: usize, core_lines: usize) -> String {
    if text.is_empty() || (offset == 0 && local_path.is_empty()) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut first_local: Option<usize> = None;
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if let Some((mapped, rest)) = remap_line_ref(line, local_path, offset, core_lines) {
            first_local.get_or_insert(mapped);
            out.push_str(&rest);
        } else {
            out.push_str(line);
        }
    }
    if let Some(local_line) = first_local {
        if !local_path.is_empty() {
            out.push_str(&format!("\n→ {local_path}:{local_line}"));
        }
    }
    out
}

fn rewrite_solution_path(text: &str, local_path: &str) -> String {
    if local_path.is_empty() {
        return text.to_owned();
    }
    if let Some(start) = text.find("(Solution.") {
        if let Some(rel) = text[start..].find(')') {
            let end = start + rel + 1;
            return format!("{}({}){}", &text[..start], local_path, &text[end..]);
        }
    }
    text.to_owned()
}

fn remap_line_ref(line: &str, local_path: &str, offset: usize, core_lines: usize) -> Option<(usize, String)> {
    // "Line 16 in minimumAverageDifference (Solution.py)"
    if let Some(rest) = line.strip_prefix("Line ") {
        let mut parts = rest.splitn(2, ' ');
        let number = parts.next()?;
        let tail = parts.next().unwrap_or("");
        let judge_line: usize = number.parse().ok()?;
        if judge_line == 0 || judge_line > core_lines {
            return None;
        }
        let local_line = judge_line + offset;
        if let Some(after_in) = tail.strip_prefix("in ") {
            let rewritten = rewrite_solution_path(after_in, local_path);
            return Some((local_line, format!("Line {local_line} in {rewritten}")));
        }
        // "Line 5: SyntaxError: ..."
        if tail.starts_with(':') {
            return Some((local_line, format!("Line {local_line}{tail}")));
        }
    }
    // "... on line 77" inside a message (IndentationError, etc.)
    if let Some(pos) = line.find(" on line ") {
        let (head, tail) = line.split_at(pos);
        let number = tail[" on line ".len()..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .unwrap_or("");
        let judge_line: usize = number.parse().ok()?;
        if judge_line == 0 || judge_line > core_lines {
            return None;
        }
        let local_line = judge_line + offset;
        let suffix = &tail[" on line ".len() + number.len()..];
        return Some((local_line, format!("{head} on line {local_line}{suffix}")));
    }
    None
}

/// Replace the marked core with `new_core`, or rebuild a marked file when markers are gone.
pub fn replace_core(content: &str, new_core: &str, comment: &str) -> String {
    let new_core = new_core.trim_end();
    if !content.contains(LINE_START) || !content.contains(LINE_END) {
        return wrap(&content_prefix_without_core(content), new_core, comment);
    }
    let mut out = String::with_capacity(content.len().saturating_add(new_core.len()));
    let mut inside = false;
    let mut replaced = false;
    for line in content.lines() {
        if line.contains(LINE_START) {
            out.push_str(line);
            out.push('\n');
            out.push_str(new_core);
            if !new_core.is_empty() {
                out.push('\n');
            }
            inside = true;
            replaced = true;
            continue;
        }
        if line.contains(LINE_END) {
            inside = false;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if !inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        return wrap(content, new_core, comment);
    }
    out
}

/// Header + markers + core, as written for a brand-new solution file.
pub fn wrap(header: &str, core: &str, comment: &str) -> String {
    let mut out = String::new();
    let header = header.trim_end();
    if !header.is_empty() {
        out.push_str(header);
        out.push('\n');
    }
    out.push_str(comment);
    out.push(' ');
    out.push_str(LINE_START);
    out.push('\n');
    let core = core.trim_end();
    if !core.is_empty() {
        out.push_str(core);
        out.push('\n');
    }
    out.push_str(comment);
    out.push(' ');
    out.push_str(LINE_END);
    out.push('\n');
    out
}

fn content_prefix_without_core(content: &str) -> String {
    // Keep only leading comment/header lines when markers are missing.
    content
        .lines()
        .take_while(|line| {
            let t = line.trim_start();
            t.starts_with("//")
                || t.starts_with('#')
                || t.starts_with("--")
                || t.starts_with(';')
                || t.starts_with('%')
                || t.is_empty()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_between_markers() {
        let src = "// head\n// lc-start-line\nclass Solution {}\n// lc-end-line\n";
        assert_eq!(typed_code(src), "class Solution {}");
    }

    #[test]
    fn falls_back_without_markers() {
        assert_eq!(typed_code("int main() {}"), "int main() {}");
    }

    #[test]
    fn replace_keeps_header() {
        let src = "// 1. Two Sum\n// lc-start-line\nold\n// lc-end-line\n";
        let next = replace_core(src, "new()", "//");
        assert!(next.contains("// 1. Two Sum"));
        assert!(next.contains("new()"));
        assert!(!next.contains("old"));
    }

    #[test]
    fn maps_judge_lines_past_the_header() {
        let src = "# head\n# more\n# lc-start-line\nclass Solution:\n    def f(self):\n        a\n# lc-end-line\n";
        assert_eq!(typed_code_line_offset(src), 3);
        assert_eq!(typed_code_line_count(src), 3);
        let err = "NameError: name 'a' is not defined\n    a\nLine 3 in f (Solution.py)";
        let mapped = remap_judge_error(err, ".leetcode/x.leetcode.py", 3, 3);
        assert!(mapped.contains("Line 6 in f (.leetcode/x.leetcode.py)"));
        assert!(mapped.contains("→ .leetcode/x.leetcode.py:6"));
    }
}
