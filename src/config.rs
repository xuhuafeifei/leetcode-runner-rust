//! Which site the plugin talks to, and the defaults the user chose in settings.

use openidea_plugin::host;

pub const DIR_DEFAULT: &str = ".leetcode";
pub const LANG_DEFAULT: &str = "python3";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    Cn,
    Com,
}

impl Site {
    pub fn host(self) -> &'static str {
        match self {
            Site::Cn => "leetcode.cn",
            Site::Com => "leetcode.com",
        }
    }

    pub fn base(self) -> String {
        format!("https://{}", self.host())
    }

    /// Reads a site from a settings value, a URL or a bare host name.
    pub fn parse(value: &str) -> Option<Site> {
        let value = value.trim().to_ascii_lowercase();
        let value = value
            .strip_prefix("https://")
            .or_else(|| value.strip_prefix("http://"))
            .unwrap_or(&value);
        match value.split('/').next()?.trim() {
            "leetcode.cn" | "leetcode-cn.com" => Some(Site::Cn),
            "leetcode.com" => Some(Site::Com),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub site: Site,
    pub lang: String,
    pub dir: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { site: Site::Cn, lang: LANG_DEFAULT.to_owned(), dir: DIR_DEFAULT.to_owned() }
    }
}

impl Config {
    pub fn load() -> Self {
        // A choice made in the panel beats the settings page: that page always
        // answers with its schema default, which would hide the panel's value.
        let site = host::storage::get("site")
            .ok()
            .flatten()
            .or_else(|| host::setting_string("site"))
            .and_then(|value| Site::parse(&value))
            .unwrap_or(Site::Cn);
        let lang = host::storage::get("lang")
            .ok()
            .flatten()
            .or_else(|| host::setting_string("lang"))
            .filter(|value| crate::lang::by_slug(value).is_some())
            .unwrap_or_else(|| LANG_DEFAULT.to_owned());
        let dir = host::storage::get("dir")
            .ok()
            .flatten()
            .or_else(|| host::setting_string("dir"))
            .map(|value| normalize_dir(&value))
            .unwrap_or_else(|| DIR_DEFAULT.to_owned());
        Self { site, lang, dir }
    }

    /// Project-relative path of the solution file for a problem.
    pub fn solution_path(&self, slug: &str, lang_slug: &str) -> String {
        format!("{}/{}.leetcode.{}", self.dir, slug, crate::lang::ext_for(lang_slug))
    }

    pub fn testcase_path(&self, slug: &str) -> String {
        format!("{}/{}.testcase.txt", self.dir, slug)
    }
}

fn normalize_dir(value: &str) -> String {
    let trimmed = value.trim().trim_matches('/').trim();
    if trimmed.is_empty() || trimmed.starts_with("..") || trimmed.contains("/../") {
        return DIR_DEFAULT.to_owned();
    }
    trimmed.to_owned()
}

/// The slug in what the user typed: a URL, a slug, or a frontend id.
pub fn slug_from_input(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if let Some(rest) = input.split("/problems/").nth(1) {
        let slug = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
        if !slug.is_empty() {
            return Some(slug.to_owned());
        }
    }
    if input.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Some(input.to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_parse_from_urls_and_hosts() {
        assert_eq!(Site::parse("https://leetcode.cn/"), Some(Site::Cn));
        assert_eq!(Site::parse("leetcode.com"), Some(Site::Com));
        assert_eq!(Site::parse("example.com"), None);
    }

    #[test]
    fn directories_cannot_escape_the_project() {
        assert_eq!(normalize_dir(" .leetcode/ "), ".leetcode");
        assert_eq!(normalize_dir(""), DIR_DEFAULT);
        assert_eq!(normalize_dir("../etc"), DIR_DEFAULT);
    }

    #[test]
    fn slugs_come_out_of_urls_and_plain_input() {
        assert_eq!(slug_from_input("https://leetcode.cn/problems/two-sum/description/").as_deref(), Some("two-sum"));
        assert_eq!(slug_from_input("two-sum").as_deref(), Some("two-sum"));
        assert_eq!(slug_from_input("   "), None);
    }

    #[test]
    fn paths_use_the_language_extension() {
        let config = Config::default();
        assert_eq!(config.solution_path("two-sum", "rust"), ".leetcode/two-sum.leetcode.rs");
        assert_eq!(config.testcase_path("two-sum"), ".leetcode/two-sum.testcase.txt");
    }
}
