//! UI strings. English is the source catalog; zh-CN is a full translation;
//! anything else falls back to English. Keys live in `locales/*.json`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use openidea_plugin::host::{self, storage};

const EN: &str = include_str!("../locales/en.json");
const ZH_CN: &str = include_str!("../locales/zh-CN.json");

fn parse(text: &str) -> BTreeMap<String, String> {
    serde_json::from_str::<BTreeMap<String, String>>(text).unwrap_or_default()
}

fn english() -> &'static BTreeMap<String, String> {
    static MAP: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| parse(EN))
}

fn chinese() -> &'static BTreeMap<String, String> {
    static MAP: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| parse(ZH_CN))
}

/// `zh-CN`, `zh-TW` and `zh` use the Chinese catalog; the rest use English.
pub fn uses_chinese(locale: &str) -> bool {
    locale.to_ascii_lowercase().starts_with("zh")
}

/// Plugin chrome follows region/site when the IDE UI language is English.
/// Otherwise a CN user with an English IDE stays stuck on English labels.
fn prefer_chinese() -> bool {
    if uses_chinese(&host::locale()) {
        return true;
    }
    match storage::get("statement.lang").ok().flatten().as_deref() {
        Some("zh") => return true,
        Some("en") => return false,
        _ => {}
    }
    if storage::get("region.cn").ok().flatten().as_deref() == Some("1") {
        return true;
    }
    storage::get("site").ok().flatten().as_deref() == Some("leetcode.cn")
}

fn lookup(key: &str) -> String {
    let catalog = if prefer_chinese() { chinese() } else { english() };
    catalog
        .get(key)
        .or_else(|| english().get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// One string, in the user's language.
pub fn tr(key: &str) -> String {
    lookup(key)
}

/// One string from an explicit catalog (题面中文时难度标签也走中文，不跟 IDE 语言绑死).
pub fn tr_for(key: &str, use_chinese: bool) -> String {
    let catalog = if use_chinese { chinese() } else { english() };
    catalog
        .get(key)
        .or_else(|| english().get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// One string with `{name}` placeholders filled in.
pub fn tr_with(key: &str, args: &[(&str, String)]) -> String {
    let mut text = lookup(key);
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_catalogs_have_the_same_keys() {
        let en = parse(EN);
        let zh = parse(ZH_CN);
        let mut missing: Vec<&String> = en.keys().filter(|key| !zh.contains_key(*key)).collect();
        missing.sort();
        assert!(missing.is_empty(), "zh-CN is missing: {missing:?}");
        let mut extra: Vec<&String> = zh.keys().filter(|key| !en.contains_key(*key)).collect();
        extra.sort();
        assert!(extra.is_empty(), "zh-CN has keys English does not: {extra:?}");
    }

    #[test]
    fn placeholders_are_filled() {
        // `tr` asks the host for the UI language; the mock answers "en".
        let _host = openidea_plugin::mock::MockHost::install();
        assert_eq!(tr_with("error.http", &[("status", "403".into())]), "LeetCode returned HTTP 403.");
        assert!(tr("account.hint").contains("Sign In"));
    }
}
