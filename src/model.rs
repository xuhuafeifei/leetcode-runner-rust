//! What LeetCode's GraphQL and judge endpoints send back.

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// GraphQL often sends ids / timestamps as numbers on one site and strings on the other.
fn stringish<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match Value::deserialize(deserializer)? {
        Value::String(text) => text,
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

fn option_stringish<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(match value {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(flag)) => Some(flag.to_string()),
        Some(other) => Some(other.to_string()),
    })
}

fn option_status_code<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(match value {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => number.as_i64(),
        Some(Value::String(text)) => text.parse().ok(),
        _ => None,
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Question {
    pub question_id: String,
    pub question_frontend_id: String,
    pub title: String,
    pub title_slug: String,
    pub translated_title: Option<String>,
    pub content: Option<String>,
    pub translated_content: Option<String>,
    pub difficulty: Option<String>,
    pub is_paid_only: bool,
    pub status: Option<String>,
    pub sample_test_case: Option<String>,
    pub example_testcases: Option<String>,
    pub meta_data: Option<String>,
    pub code_snippets: Vec<CodeSnippet>,
    pub topic_tags: Vec<TopicTag>,
}

impl Question {
    /// The title in the user's language, falling back to English.
    pub fn display_title(&self, zh: bool) -> String {
        match (zh, self.translated_title.as_deref()) {
            (true, Some(title)) if !title.is_empty() => title.to_owned(),
            _ => self.title.clone(),
        }
    }

    pub fn statement(&self, zh: bool) -> String {
        match (zh, self.translated_content.as_deref()) {
            (true, Some(html)) if !html.is_empty() => html.to_owned(),
            _ => self.content.clone().unwrap_or_default(),
        }
    }

    pub fn snippet(&self, lang_slug: &str) -> Option<&str> {
        self.code_snippets
            .iter()
            .find(|snippet| snippet.lang_slug == lang_slug)
            .map(|snippet| snippet.code.as_str())
    }

    /// The sample input a judge run starts from.
    pub fn sample_input(&self) -> String {
        self.example_testcases
            .clone()
            .or_else(|| self.sample_test_case.clone())
            .unwrap_or_default()
            .trim_matches('\n')
            .to_owned()
    }

    pub fn is_solved(&self) -> bool {
        self.status.as_deref() == Some("ac")
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeSnippet {
    pub lang: String,
    pub lang_slug: String,
    pub code: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TopicTag {
    pub name: String,
    pub translated_name: Option<String>,
    pub slug: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Brief {
    pub frontend_question_id: String,
    pub title: String,
    pub title_cn: Option<String>,
    pub title_slug: String,
    pub difficulty: Option<String>,
    pub status: Option<String>,
    pub paid_only: bool,
    pub ac_rate: Option<f64>,
    pub topic_tags: Vec<TagName>,
}

impl Brief {
    pub fn display_title(&self, zh: bool) -> String {
        match (zh, self.title_cn.as_deref()) {
            (true, Some(title)) if !title.is_empty() => title.to_owned(),
            _ => self.title.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TagName {
    pub name: String,
    pub name_translated: Option<String>,
    pub slug: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UserStatus {
    pub is_signed_in: bool,
    pub username: Option<String>,
    pub real_name: Option<String>,
    pub user_slug: Option<String>,
    pub is_premium: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TodayRecord {
    pub date: Option<String>,
    pub user_status: Option<String>,
    pub question: Option<TodayQuestion>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TodayQuestion {
    #[serde(default, deserialize_with = "option_stringish")]
    pub question_id: Option<String>,
    #[serde(default, deserialize_with = "option_stringish")]
    pub frontend_question_id: Option<String>,
    pub title: Option<String>,
    pub title_cn: Option<String>,
    pub title_slug: Option<String>,
    pub difficulty: Option<String>,
    pub status: Option<String>,
    #[serde(alias = "isPaidOnly", default)]
    pub paid_only: bool,
}

impl TodayRecord {
    pub fn is_finished(&self) -> bool {
        self.user_status
            .as_deref()
            .map(|status| status.eq_ignore_ascii_case("FINISH") || status.eq_ignore_ascii_case("Completed"))
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyMonth {
    pub challenges: Vec<DailyChallenge>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyChallenge {
    pub date: String,
    pub user_status: Option<String>,
    pub question: Option<DailyChallengeQuestion>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyChallengeQuestion {
    #[serde(default, deserialize_with = "option_stringish")]
    pub frontend_question_id: Option<String>,
    pub title: Option<String>,
    pub title_cn: Option<String>,
    pub title_slug: Option<String>,
    pub difficulty: Option<String>,
}

impl DailyChallenge {
    pub fn is_finished(&self) -> bool {
        self.user_status
            .as_deref()
            .map(|status| {
                status.eq_ignore_ascii_case("FINISH")
                    || status.eq_ignore_ascii_case("Completed")
                    || status.eq_ignore_ascii_case("Finish")
            })
            .unwrap_or(false)
    }

    pub fn display_title(&self, zh: bool) -> String {
        let Some(question) = self.question.as_ref() else {
            return String::new();
        };
        match (zh, question.title_cn.as_deref()) {
            (true, Some(title)) if !title.is_empty() => title.to_owned(),
            _ => question.title.clone().unwrap_or_default(),
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_defaults_are_usable() {
        let question = Question::default();
        assert_eq!(question.snippet("cpp"), None);
        assert_eq!(question.sample_input(), "");
        assert!(!question.is_solved());
    }

    #[test]
    fn submission_list_accepts_cn_shaped_fields() {
        let json = r#"{
          "hasNext": false,
          "submissions": [
            {
              "id": 123456,
              "status": "AC",
              "statusDisplay": "通过",
              "lang": "python3",
              "runtime": "40 ms",
              "memory": "16 MB",
              "timestamp": 1710000000,
              "isPending": "Not Pending"
            }
          ]
        }"#;
        let list: SubmissionList = serde_json::from_str(json).unwrap();
        assert_eq!(list.submissions[0].id, "123456");
        assert_eq!(list.submissions[0].status.as_deref(), Some("AC"));
        assert_eq!(list.submissions[0].timestamp.as_deref(), Some("1710000000"));
        assert_eq!(list.submissions[0].is_pending, Some(false));
        assert!(list.submissions[0].is_accepted());
    }

    #[test]
    fn submission_detail_accepts_cn_scalar_lang() {
        let json = r#"{
          "code": "print(1)",
          "runtime": "0 ms",
          "memory": "1 MB",
          "lang": "python3",
          "langVerboseName": "Python3",
          "statusDisplay": "Accepted"
        }"#;
        let detail: SubmissionDetail = serde_json::from_str(json).unwrap();
        assert_eq!(detail.language_label(), "Python3");
        assert_eq!(detail.code.as_deref(), Some("print(1)"));
    }

    #[test]
    fn titles_prefer_the_translation_only_for_chinese() {
        let question = Question { title: "Two Sum".into(), translated_title: Some("两数之和".into()), ..Default::default() };
        assert_eq!(question.display_title(true), "两数之和");
        assert_eq!(question.display_title(false), "Two Sum");
    }

    #[test]
    fn statement_falls_back_to_english_when_no_translation() {
        let question = Question { content: Some("<p>EN</p>".into()), ..Default::default() };
        assert_eq!(question.statement(true), "<p>EN</p>");
        assert_eq!(question.statement(false), "<p>EN</p>");
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SolutionList {
    pub total_num: u64,
    pub edges: Vec<SolutionEdge>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SolutionEdge {
    pub node: SolutionNode,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SolutionNode {
    pub slug: String,
    pub title: String,
    pub upvote_count: Option<i64>,
    pub author: Option<SolutionAuthor>,
    #[serde(default)]
    pub tags: Vec<SolutionTag>,
    /// `.com` UGC articles use `topicTags` instead of `tags`.
    #[serde(default)]
    pub topic_tags: Vec<SolutionTag>,
}

impl SolutionNode {
    pub fn language_label(&self) -> Option<String> {
        language_from_tags(self.tags.iter().chain(self.topic_tags.iter()))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SolutionTag {
    pub name: Option<String>,
    pub name_translated: Option<String>,
    pub slug: Option<String>,
    pub tag_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SolutionAuthor {
    pub username: Option<String>,
    pub profile: Option<SolutionProfile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SolutionProfile {
    pub real_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SolutionArticle {
    pub slug: String,
    pub title: String,
    pub content: String,
    pub author: Option<SolutionAuthor>,
    #[serde(default)]
    pub tags: Vec<SolutionTag>,
    #[serde(default)]
    pub topic_tags: Vec<SolutionTag>,
}

impl SolutionAuthor {
    pub fn display_name(&self) -> Option<String> {
        self.profile
            .as_ref()
            .and_then(|profile| profile.real_name.clone())
            .filter(|name| !name.trim().is_empty())
            .or_else(|| self.username.clone().filter(|name| !name.trim().is_empty()))
    }
}

impl SolutionArticle {
    pub fn language_label(&self) -> Option<String> {
        language_from_tags(self.tags.iter().chain(self.topic_tags.iter()))
            .or_else(|| language_from_markdown(&self.content))
    }

    pub fn author_name(&self) -> Option<String> {
        self.author.as_ref().and_then(SolutionAuthor::display_name)
    }
}

fn language_from_tags<'a>(tags: impl Iterator<Item = &'a SolutionTag>) -> Option<String> {
    let mut fallback = None;
    for tag in tags {
        let slug = tag.slug.as_deref().unwrap_or("").trim();
        let name = tag
            .name_translated
            .as_deref()
            .or(tag.name.as_deref())
            .unwrap_or("")
            .trim();
        let tag_type = tag.tag_type.as_deref().unwrap_or("").to_ascii_uppercase();
        if tag_type.contains("LANG") {
            let label = if !name.is_empty() {
                name.to_owned()
            } else if let Some(lang) = crate::lang::by_slug(slug) {
                lang.name.to_owned()
            } else if !slug.is_empty() {
                slug.to_owned()
            } else {
                continue;
            };
            return Some(label);
        }
        if fallback.is_none() {
            if let Some(lang) = crate::lang::by_slug(slug).or_else(|| crate::lang::by_name(name)) {
                fallback = Some(lang.name.to_owned());
            }
        }
    }
    fallback
}

fn language_from_markdown(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("```").or_else(|| trimmed.strip_prefix("~~~")) else {
            continue;
        };
        let token = rest.split_whitespace().next().unwrap_or("").trim().trim_matches(|c| c == '{' || c == '}');
        if token.is_empty() {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        let slug = match lower.as_str() {
            "py" | "python" => "python3",
            "js" => "javascript",
            "ts" => "typescript",
            "c++" | "cxx" => "cpp",
            "go" => "golang",
            "cs" | "c#" => "csharp",
            other => other,
        };
        if let Some(lang) = crate::lang::by_slug(slug).or_else(|| crate::lang::by_name(token)) {
            return Some(lang.name.to_owned());
        }
        return Some(token.to_owned());
    }
    None
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubmissionList {
    pub has_next: bool,
    pub submissions: Vec<SubmissionBrief>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubmissionBrief {
    #[serde(deserialize_with = "stringish")]
    pub id: String,
    /// `.com` may send `10`; `.cn` often sends `"AC"` / `"WA"`.
    #[serde(default, deserialize_with = "option_stringish")]
    pub status: Option<String>,
    pub status_display: Option<String>,
    pub lang: Option<String>,
    #[serde(default, deserialize_with = "option_stringish")]
    pub runtime: Option<String>,
    #[serde(default, deserialize_with = "option_stringish")]
    pub memory: Option<String>,
    #[serde(default, deserialize_with = "option_stringish")]
    pub timestamp: Option<String>,
    /// `.cn` returns `"Not Pending"` / `"Pending"`, not a JSON boolean.
    #[serde(default, deserialize_with = "option_pending")]
    pub is_pending: Option<bool>,
}

fn option_pending<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match Option::<Value>::deserialize(deserializer)? {
        None | Some(Value::Null) => None,
        Some(Value::Bool(flag)) => Some(flag),
        Some(Value::String(text)) => {
            let lower = text.to_ascii_lowercase();
            if lower.contains("not") {
                Some(false)
            } else if lower.contains("pending") || lower == "true" || lower == "1" {
                Some(true)
            } else {
                Some(false)
            }
        }
        Some(Value::Number(number)) => Some(number.as_i64() != Some(0)),
        Some(_) => None,
    })
}

impl SubmissionBrief {
    pub fn is_accepted(&self) -> bool {
        if let Some(status) = self.status.as_deref() {
            let status = status.trim();
            if status == "10" || status.eq_ignore_ascii_case("ac") || status.eq_ignore_ascii_case("a_10") {
                return true;
            }
        }
        let display = self.status_display.as_deref().unwrap_or("").trim();
        display.eq_ignore_ascii_case("Accepted") || display == "通过"
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubmissionDetail {
    pub code: Option<String>,
    #[serde(default, deserialize_with = "option_stringish")]
    pub runtime: Option<String>,
    #[serde(default, deserialize_with = "option_stringish")]
    pub memory: Option<String>,
    #[serde(default, deserialize_with = "option_status_code")]
    pub status_code: Option<i64>,
    /// `.com` returns `{ name, verboseName }`; `.cn` returns a plain string.
    #[serde(default, deserialize_with = "submission_lang")]
    pub lang: Option<SubmissionLang>,
    /// CN-only companion to the scalar `lang` field.
    pub lang_verbose_name: Option<String>,
    pub status_display: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubmissionLang {
    pub name: Option<String>,
    pub verbose_name: Option<String>,
}

fn submission_lang<'de, D>(deserializer: D) -> Result<Option<SubmissionLang>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) => Ok(Some(SubmissionLang { name: Some(name), verbose_name: None })),
        Some(Value::Object(map)) => {
            let name = map.get("name").and_then(Value::as_str).map(str::to_owned);
            let verbose_name = map
                .get("verboseName")
                .or_else(|| map.get("verbose_name"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            Ok(Some(SubmissionLang { name, verbose_name }))
        }
        Some(other) => Err(de::Error::custom(format!("unexpected lang: {other}"))),
    }
}

impl SubmissionDetail {
    pub fn language_label(&self) -> String {
        if let Some(verbose) = self.lang_verbose_name.as_deref().filter(|text| !text.is_empty()) {
            return verbose.to_owned();
        }
        self.lang
            .as_ref()
            .and_then(|lang| lang.verbose_name.clone().or_else(|| lang.name.clone()))
            .unwrap_or_default()
    }
}
