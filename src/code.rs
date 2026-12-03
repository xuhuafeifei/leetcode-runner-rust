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
}
