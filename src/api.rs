//! The LeetCode HTTP client. Every request goes through `host::fetch`, so the
//! IDE enforces the `net:` capability and the cookie only ever exists in the
//! system keychain; the plugin writes `{{secret:leetcode-cookie}}`.

use openidea_plugin::{Error, HttpRequest, LogLevel, host};
use serde_json::{Value, json};

use crate::config::Site;
use crate::i18n::{tr, tr_with};
use crate::model::{Brief, DailyChallenge, DailyMonth, Question, SolutionArticle, SolutionList, TodayRecord, UserStatus};
use crate::queries;

/// Keychain entry holding the whole `Cookie` header value.
pub const COOKIE_SECRET: &str = "leetcode-cookie";
const CSRF_KEY: &str = "csrf";
const USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const TIMEOUT_MS: u32 = 12_000;
const QUESTION_TIMEOUT_MS: u32 = 8_000;
const SNIPPET_CHARS: usize = 160;

pub struct Resp {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Result<Value, Error> {
        serde_json::from_slice(&self.body).map_err(|_| self.describe())
    }

    /// Turns a failed response into a message that says what to do next.
    pub fn describe(&self) -> Error {
        let text = self.text();
        if text.contains("Just a moment") || text.contains("cf-challenge") || text.contains("challenge-platform") {
            return Error::Failed(tr("error.cloudflare"));
        }
        if !(200..300).contains(&self.status) {
            return Error::Failed(tr_with("error.http", &[("status", self.status.to_string())]));
        }
        let snippet: String = text.chars().take(SNIPPET_CHARS).collect();
        Error::Failed(format!("{} {snippet}", tr("error.notJson")))
    }
}

pub struct Client {
    pub site: Site,
    csrf: Option<String>,
    timeout_ms: u32,
}

impl Client {
    pub fn new(site: Site) -> Self {
        let csrf = host::storage::get(&format!("{CSRF_KEY}.{}", site.host())).ok().flatten();
        Self { site, csrf, timeout_ms: TIMEOUT_MS }
    }

    /// A short verify for activation, which has a 5 s budget of its own.
    pub fn quick(self) -> Self {
        Self { timeout_ms: 2_500, ..self }
    }

    /// Problem statement fetch — fail faster than the judge timeout.
    pub fn for_question(self) -> Self {
        Self { timeout_ms: QUESTION_TIMEOUT_MS, ..self }
    }

    pub fn logged_in(&self) -> bool {
        host::secret_is_set(COOKIE_SECRET)
    }

    fn require_login(&self) -> Result<(), Error> {
        if self.logged_in() {
            Ok(())
        } else {
            Err(Error::Failed(tr("account.hint")))
        }
    }

    /// Learns the CSRF token from a Cookie header the user pasted.
    pub fn learn_csrf_from_cookie(&mut self, cookie: &str) {
        if let Some(token) = csrf_from_cookie(cookie) {
            self.set_csrf(&token);
        }
    }

    fn set_csrf(&mut self, token: &str) {
        if token.is_empty() || self.csrf.as_deref() == Some(token) {
            return;
        }
        self.csrf = Some(token.to_owned());
        let _ = host::storage::set(&format!("{CSRF_KEY}.{}", self.site.host()), token);
    }

    /// Picks up the token the site hands out so POSTs match the session.
    fn remember_csrf(&mut self, headers: &[(String, String)]) {
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("set-cookie") {
                continue;
            }
            for part in value.split(';') {
                if let Some(token) = part.trim().strip_prefix("csrftoken=") {
                    let token = token.split(',').next().unwrap_or("").trim();
                    self.set_csrf(token);
                }
            }
        }
    }

    fn send(&mut self, method: &str, url: &str, body: Option<String>, content_type: Option<&str>) -> Result<Resp, Error> {
        self.require_login()?;
        let mut request = HttpRequest {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            body: body.map(String::into_bytes),
            timeout_ms: Some(self.timeout_ms),
        };
        request.headers.push(("User-Agent".into(), USER_AGENT.into()));
        request.headers.push(("Accept".into(), "application/json, text/plain, */*".into()));
        request.headers.push(("Cookie".into(), format!("{{{{secret:{COOKIE_SECRET}}}}}")));
        request.headers.push(("Referer".into(), format!("{}/", self.site.base())));
        request.headers.push(("Origin".into(), self.site.base()));
        if let Some(content_type) = content_type {
            request.headers.push(("Content-Type".into(), content_type.to_owned()));
        }
        if let Some(csrf) = &self.csrf {
            request.headers.push(("x-csrftoken".into(), csrf.clone()));
        }
        let response = match host::fetch(&request) {
            Ok(response) => response,
            Err(Error::Denied(capability)) => {
                return Err(Error::Failed(tr_with("error.denied", &[("capability", capability)])));
            }
            Err(error) => return Err(error),
        };
        self.remember_csrf(&response.headers);
        Ok(Resp { status: response.status, body: response.body })
    }

    /// A JSON POST to a judge endpoint.
    pub fn post_json(&mut self, url: &str, body: &Value) -> Result<Resp, Error> {
        self.send("POST", url, Some(body.to_string()), Some("application/json"))
    }

    /// A JSON GET, used by the `/check/` poll.
    pub fn get_json(&mut self, url: &str) -> Result<Value, Error> {
        self.send("GET", url, None, None)?.json()
    }

    /// The solution articles LeetCode lists for a problem.
    pub fn solutions(&mut self, slug: &str) -> Result<SolutionList, Error> {
        let variables = json!({ "questionSlug": slug, "skip": 0, "first": 20 });
        // The field name, like the article field, differs per site.
        let (query, field) = match self.site {
            Site::Cn => (queries::SOLUTION_LIST, "questionSolutionArticles"),
            Site::Com => (queries::SOLUTION_LIST_COM, "ugcArticleSolutionArticles"),
        };
        let data = self.graphql(query, variables)?;
        serde_json::from_value(data.get(field).cloned().unwrap_or(Value::Null))
            .map_err(|_| Error::Failed(tr("error.decode")))
    }

    /// One solution article's content.
    pub fn solution_article(&mut self, slug: &str) -> Result<SolutionArticle, Error> {
        let (query, field) = match self.site {
            Site::Cn => (queries::SOLUTION_ARTICLE, "solutionArticle"),
            Site::Com => (queries::SOLUTION_ARTICLE_COM, "ugcArticleSolutionArticle"),
        };
        let data = self.graphql(query, json!({ "slug": slug }))?;
        let article = data.get(field).filter(|value| !value.is_null()).cloned();
        let article = article.ok_or_else(|| Error::Failed(tr("solutions.empty")))?;
        serde_json::from_value(article).map_err(|_| Error::Failed(tr("error.decode")))
    }

    /// Recent submissions for a problem.
    pub fn submissions(&mut self, slug: &str) -> Result<crate::model::SubmissionList, Error> {
        let data = self.graphql(
            queries::SUBMISSION_LIST,
            json!({ "offset": 0, "limit": 20, "lastKey": "", "questionSlug": slug }),
        )?;
        let list = data
            .get("submissionList")
            .filter(|value| !value.is_null())
            .cloned()
            .ok_or_else(|| Error::Failed(tr("history.unavailable")))?;
        serde_json::from_value(list).map_err(|error| {
            host::log(LogLevel::Warn, &format!("submissionList decode: {error}"));
            Error::Failed(tr("error.decode"))
        })
    }

    /// Full detail (including code) for one submission id.
    pub fn submission_detail(&mut self, id: &str) -> Result<crate::model::SubmissionDetail, Error> {
        let (query, variables, field) = match self.site {
            Site::Cn => (
                queries::SUBMISSION_DETAIL_CN,
                json!({ "submissionId": id.trim() }),
                "submissionDetail",
            ),
            Site::Com => {
                let id_num: i64 = id.trim().parse().map_err(|_| Error::Failed(tr("error.decode")))?;
                (
                    queries::SUBMISSION_DETAIL_COM,
                    json!({ "submissionId": id_num }),
                    "submissionDetails",
                )
            }
        };
        let data = self.graphql(query, variables)?;
        let detail = data
            .get(field)
            .filter(|value| !value.is_null())
            .cloned()
            .ok_or_else(|| Error::Failed(tr("history.noCode")))?;
        serde_json::from_value(detail).map_err(|error| {
            host::log(LogLevel::Warn, &format!("submission detail decode: {error}"));
            Error::Failed(tr("error.decode"))
        })
    }

    pub fn graphql(&mut self, query: &str, variables: Value) -> Result<Value, Error> {
        let url = format!("{}/graphql", self.site.base());
        let body = json!({ "query": query, "variables": variables }).to_string();
        let response = self.send("POST", &url, Some(body), Some("application/json"))?;
        let value = response.json()?;
        if let Some(errors) = value.get("errors").filter(|errors| !errors.is_null()) {
            let message = errors
                .as_array()
                .and_then(|list| list.first())
                .and_then(|first| first.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            return Err(Error::Failed(tr_with("error.graphql", &[("message", message.to_owned())])));
        }
        value.get("data").cloned().ok_or_else(|| Error::Failed(tr("error.noData")))
    }

    pub fn user_status(&mut self) -> Result<UserStatus, Error> {
        let data = self.graphql(queries::USER_STATUS, json!({}))?;
        serde_json::from_value(data.get("userStatus").cloned().unwrap_or(Value::Null))
            .map_err(|_| Error::Failed(tr("error.decode")))
    }

    pub fn question(&mut self, slug: &str) -> Result<Question, Error> {
        self.timeout_ms = self.timeout_ms.min(QUESTION_TIMEOUT_MS);
        let data = self.graphql(queries::QUESTION_DATA, json!({ "titleSlug": slug }))?;
        let question = data.get("question").filter(|value| !value.is_null()).cloned();
        let question =
            question.ok_or_else(|| Error::Failed(tr_with("error.question", &[("slug", slug.to_owned())])))?;
        serde_json::from_value(question).map_err(|_| Error::Failed(tr("error.decode")))
    }

    /// Today's daily challenge, if the site returns one.
    pub fn question_of_today(&mut self) -> Result<TodayRecord, Error> {
        self.timeout_ms = self.timeout_ms.min(QUESTION_TIMEOUT_MS);
        match self.site {
            Site::Cn => {
                let data = self.graphql(queries::QUESTION_OF_TODAY_CN, json!({}))?;
                let records = data.get("todayRecord").and_then(Value::as_array).cloned().unwrap_or_default();
                let first = records.into_iter().next().unwrap_or(Value::Null);
                serde_json::from_value(first).map_err(|_| Error::Failed(tr("error.decode")))
            }
            Site::Com => {
                let data = self.graphql(queries::QUESTION_OF_TODAY_COM, json!({}))?;
                let value = data
                    .get("activeDailyCodingChallengeQuestion")
                    .cloned()
                    .unwrap_or(Value::Null);
                serde_json::from_value(value).map_err(|_| Error::Failed(tr("error.decode")))
            }
        }
    }

    /// All daily challenges in one calendar month.
    pub fn daily_month(&mut self, year: i32, month: u32) -> Result<DailyMonth, Error> {
        self.timeout_ms = self.timeout_ms.min(QUESTION_TIMEOUT_MS);
        let variables = json!({ "year": year, "month": month as i32 });
        match self.site {
            Site::Cn => {
                let data = self.graphql(queries::DAILY_MONTH_CN, variables)?;
                let records = data.get("dailyQuestionRecords").cloned().unwrap_or(Value::Null);
                if records.is_null() {
                    return Err(Error::Failed(tr("calendar.unsupported")));
                }
                let challenges: Vec<DailyChallenge> = serde_json::from_value(records).map_err(|error| {
                    host::log(LogLevel::Warn, &format!("daily month decode: {error}"));
                    Error::Failed(tr("error.decode"))
                })?;
                Ok(DailyMonth { challenges })
            }
            Site::Com => {
                let data = self.graphql(queries::DAILY_MONTH_COM, variables)?;
                let value = data.get("dailyCodingChallengeV2").cloned().unwrap_or(Value::Null);
                if value.is_null() {
                    return Err(Error::Failed(tr("calendar.unsupported")));
                }
                serde_json::from_value(value).map_err(|error| {
                    host::log(LogLevel::Warn, &format!("daily month decode: {error}"));
                    Error::Failed(tr("error.decode"))
                })
            }
        }
    }

    /// One page of the problem list, optionally filtered by a keyword.
    pub fn questions(&mut self, keyword: Option<&str>, skip: u32, limit: u32) -> Result<(Vec<Brief>, bool, u64), Error> {
        let filters = match keyword.map(str::trim).filter(|keyword| !keyword.is_empty()) {
            Some(keyword) => json!({ "searchKeywords": keyword }),
            None => json!({}),
        };
        let variables = json!({
            "categorySlug": "all-code-essentials",
            "skip": skip,
            "limit": limit,
            "filters": filters,
        });
        let data = self.graphql(queries::PROBLEM_SET, variables)?;
        let list = data.get("problemsetQuestionList").filter(|value| !value.is_null()).cloned().unwrap_or(Value::Null);
        if list.is_null() {
            return Ok((Vec::new(), false, 0));
        }
        let has_more = list.get("hasMore").and_then(Value::as_bool).unwrap_or(false);
        let total = list.get("total").and_then(Value::as_u64).unwrap_or(0);
        let questions = list
            .get("questions")
            .cloned()
            .map(serde_json::from_value::<Vec<Brief>>)
            .transpose()
            .map_err(|_| Error::Failed(tr("error.decode")))?
            .unwrap_or_default();
        Ok((questions, has_more, total))
    }

    /// The list entry for a frontend id (the number shown on the site).
    pub fn question_by_id(&mut self, id: &str) -> Result<Option<Brief>, Error> {
        let (questions, _, _) = self.questions(Some(id), 0, 20)?;
        Ok(questions.into_iter().find(|question| question.frontend_question_id == id))
    }
}

/// Pulls the cookie out of whatever the user pasted: a bare `Cookie` header,
/// the header with its name, a whole `curl` command from "Copy as cURL", or a
/// bare session token.
pub fn cookie_from_paste(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let lower = input.to_ascii_lowercase();
    if let Some(start) = lower.find("cookie:") {
        let rest = &input[start + "cookie:".len()..];
        let value = rest.split(['\'', '"', '\n']).next()?.trim();
        return clean(value);
    }
    if lower.contains("leetcode_session=") {
        let start = lower.find("leetcode_session=")?;
        let rest = &input[start..];
        let value = rest.split(['\'', '"', '\n']).next()?.trim();
        return clean(value);
    }
    if input.starts_with("-b ") || input.starts_with("--cookie ") {
        let value = input.split_once(' ')?.1.trim().trim_matches(['\'', '"']);
        return clean(value);
    }
    // A bare token: the LEETCODE_SESSION value itself.
    if !input.contains('=') && !input.contains(char::is_whitespace) && input.len() > 20 {
        return Some(format!("LEETCODE_SESSION={input}"));
    }
    clean(input)
}

fn clean(value: &str) -> Option<String> {
    let value = value.trim().trim_matches(['\'', '"']).trim();
    let value = value.strip_suffix('\\').unwrap_or(value).trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_owned())
    }
}

/// Whether a Cookie header / paste contains a session token.
pub fn has_session(cookie: &str) -> bool {
    cookie.to_ascii_lowercase().contains("leetcode_session=")
}

/// Pulls `csrftoken` out of a Cookie header value.
pub fn csrf_from_cookie(cookie: &str) -> Option<String> {
    for part in cookie.split(';') {
        let part = part.trim();
        let (name, value) = part.split_once('=')?;
        if name.eq_ignore_ascii_case("csrftoken") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_header_is_accepted() {
        assert_eq!(
            cookie_from_paste("LEETCODE_SESSION=abc; csrftoken=xyz").as_deref(),
            Some("LEETCODE_SESSION=abc; csrftoken=xyz")
        );
    }

    #[test]
    fn the_header_name_is_stripped() {
        assert_eq!(cookie_from_paste("Cookie: LEETCODE_SESSION=abc; csrftoken=x").as_deref(), Some("LEETCODE_SESSION=abc; csrftoken=x"));
    }

    #[test]
    fn a_curl_command_is_understood() {
        let paste = "curl 'https://leetcode.cn/graphql' -H 'cookie: LEETCODE_SESSION=abc; csrftoken=x' --data 'q=1'";
        assert_eq!(cookie_from_paste(paste).as_deref(), Some("LEETCODE_SESSION=abc; csrftoken=x"));
    }

    #[test]
    fn a_bare_session_token_is_wrapped() {
        let token = "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9abcdefghijklmnop";
        assert_eq!(cookie_from_paste(token).as_deref(), Some(format!("LEETCODE_SESSION={token}").as_str()));
    }

    #[test]
    fn empty_input_is_none() {
        assert_eq!(cookie_from_paste("   "), None);
    }

    #[test]
    fn session_check_is_case_insensitive() {
        assert!(has_session("leetcode_session=abc; csrftoken=x"));
        assert!(has_session("LEETCODE_SESSION=abc"));
        assert!(!has_session("csrftoken=only"));
    }

    #[test]
    fn csrf_is_read_from_the_cookie() {
        assert_eq!(csrf_from_cookie("LEETCODE_SESSION=a; csrftoken=tok; other=1").as_deref(), Some("tok"));
    }
}
