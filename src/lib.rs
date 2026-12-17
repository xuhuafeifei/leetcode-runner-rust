//! LeetCode Runner for OpenIDEA.
//!
//! The session cookie lives in the system keychain; the plugin only ever writes
//! `{{secret:leetcode-cookie}}` into a header. Everything the user sees goes
//! through `i18n::tr`, so English and Chinese stay in step.

mod api;
mod code;
mod config;
mod filters;
mod i18n;
mod judge;
mod lang;
mod model;
mod playlists;
mod queries;
mod render;

use openidea_plugin::host::{self, storage};
use openidea_plugin::views::{Body, Button, View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, LogLevel, NotificationLevel, PickItem, Plugin, StatusItem, register_plugin};

use crate::api::Client;
use crate::config::Config;
use crate::model::{Brief, UserStatus};

const VIEW_ACCOUNT: &str = "account";

const VIEW_CONSOLE: &str = "console";
const KEY_CONSOLE: &str = "console.text";
/// Keeps the console buffer from growing without bound.
const CONSOLE_LIMIT: usize = 40_000;
const KEY_LIST: &str = "list.cache";
const KEY_QUERY: &str = "list.query";
const KEY_CATEGORY: &str = "list.category";
const KEY_DIFFICULTY: &str = "list.difficulty";
const KEY_STATUS: &str = "list.status";
const KEY_PLAYLIST: &str = "list.playlist";
const KEY_LIST_VISIBLE: &str = "list.visible";
/// How many filtered rows to paint at once (keeps the HTML panel snappy).
const LIST_CHUNK: usize = 200;

const KEY_LAST: &str = "last";
const STATUS_ID: &str = "leetcode";
const KEY_NAME: &str = "account.name";
const KEY_VIEW: &str = "view.account";
const KEY_OPENING: &str = "open.in_flight";
const KEY_PANEL: &str = "view.panel"; // "account" | "list" | "calendar"
const KEY_NAV_STACK: &str = "nav.stack"; // JSON array of panel ids
const KEY_NAV_INDEX: &str = "nav.index";
const KEY_LIST_ROWS: &str = "list.rows.html"; // cached problem-list markup (no chrome)
/// Cooperative catalog fetch: one GraphQL page per view-message tick.
const KEY_LIST_FETCH: &str = "list.fetch"; // JSON { skip, total, token }
const KEY_TODAY_SLUG: &str = "today.slug";
const KEY_TODAY_DONE: &str = "today.done";
const KEY_CAL_YEAR: &str = "calendar.year";
const KEY_CAL_MONTH: &str = "calendar.month";
const KEY_CAL_SELECTED: &str = "calendar.selected";
/// When set, the calendar HTML asks JS to post `calendar-fetch` after paint.
const KEY_CAL_FETCH: &str = "calendar.fetch"; // "1" = need background refetch
const STMT_LOADING_MARK: &str = "data-leetcode-loading=\"1\"";
const LIST_PAGE: u32 = 100;
/// Package SVGs from leetcode-runner (`icons/daily.svg` / `icons/flame.svg`), registered by
/// `contributes.commands` and looked up via OpenIDEA's `ext:pluginIcon/<pluginId>/<fnv1a>` names.
const ICON_TODAY: &str = "ext:pluginIcon/fgbg.leetcode-runner/7c3ddc0c";
const ICON_TODAY_DONE: &str = "ext:pluginIcon/fgbg.leetcode-runner/ba95aab7";

#[derive(Default)]
pub struct Runner;

fn store(key: &str, value: &str) {
    let _ = storage::set(key, value);
}

/// The problem a solution file belongs to (`two-sum.leetcode.cpp` → `two-sum`).
fn slug_of_path(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?.trim();
    if let Some(stem) = name.strip_suffix(".testcase.txt") {
        return (!stem.is_empty()).then(|| stem.to_owned());
    }
    let stem = name.rsplit_once('.').map(|(stem, _)| stem)?;
    let slug = stem.strip_suffix(".leetcode").unwrap_or(stem);
    (!slug.is_empty()).then(|| slug.to_owned())
}

/// Absolute path of a solution / testcase file tied to this invocation.
fn solution_editor_path(ctx: &Invocation) -> Option<String> {
    if let Some(editor) = ctx.editor() {
        let path = editor.path();
        if slug_of_path(&path).is_some() {
            return Some(path);
        }
    }
    let editors = host::open_editors().ok()?;
    if let Some(path) = editors
        .iter()
        .find(|editor| editor.active)
        .and_then(|editor| slug_of_path(&editor.path).map(|_| editor.path.clone()))
    {
        return Some(path);
    }
    editors.into_iter().find_map(|editor| {
        let path = editor.path;
        let slug = slug_of_path(&path)?;
        // Prefer real solution files over testcase buffers.
        if path.contains(".leetcode.") || path.ends_with(".testcase.txt") {
            Some(path).filter(|_| !slug.is_empty())
        } else {
            None
        }
    })
}

/// The open solution file and the project it belongs to.
/// Falls back to the last opened problem's file on disk (statement webview
/// focus often leaves `ctx.editor()` empty — same as JetBrains / openidea port).
fn active_solution(ctx: &Invocation) -> Option<(openidea_plugin::Project, String)> {
    if let Some(path) = solution_editor_path(ctx) {
        let project = host::project_of(&path)?;
        let root = project.root().ok()?;
        let relative = path.strip_prefix(root.trim_end_matches('/'))?.trim_start_matches('/').to_owned();
        return Some((project, relative));
    }
    let slug = get(KEY_LAST)?;
    let project = ctx
        .project()
        .or_else(|| host::projects().ok()?.into_iter().next())?;
    let config = Config::load();
    let lang = get(&lang_key(&slug)).unwrap_or_else(|| config.lang.clone());
    let relative = config.solution_path(&slug, &lang);
    project.exists(&relative).ok().filter(|&ok| ok)?;
    Some((project, relative))
}

/// The problem in front: editor path first, then the last opened slug.
fn active_slug(ctx: &Invocation) -> Option<String> {
    solution_editor_path(ctx)
        .and_then(|path| slug_of_path(&path))
        .or_else(|| get(KEY_LAST).filter(|slug| !slug.is_empty()))
}

fn qid_key(slug: &str) -> String {
    format!("qid.{slug}")
}

fn input_key(slug: &str) -> String {
    format!("input.{slug}")
}

fn lang_key(slug: &str) -> String {
    format!("lang.{slug}")
}

const KEY_REGION_CN: &str = "region.cn";
const KEY_REGION_SOURCE: &str = "region.source"; // "ip" | "fallback"

/// Whether statements and titles should be Chinese.
fn content_zh() -> bool {
    match get("statement.lang").as_deref() {
        Some("zh") => true,
        Some("en") => false,
        _ => {
            Config::load().site == config::Site::Cn
                || get(KEY_REGION_CN).as_deref() == Some("1")
                || i18n::uses_chinese(&host::locale())
        }
    }
}

/// Resolve whether defaults should be Chinese.
///
/// Only a successful IP lookup is cached as authoritative. A failed probe must
/// not lock the user into `.com` + English just because the IDE UI language is
/// English — fall back to Chinese (required net is leetcode.cn).
fn region_prefers_chinese() -> bool {
    if get(KEY_REGION_SOURCE).as_deref() == Some("ip") {
        return get(KEY_REGION_CN).as_deref() == Some("1");
    }
    if let Some(cn) = detect_region_cn_via_ip() {
        store(KEY_REGION_CN, if cn { "1" } else { "0" });
        store(KEY_REGION_SOURCE, "ip");
        host::log(LogLevel::Info, &format!("region: cn={cn} source=ip"));
        return cn;
    }
    // No reliable IP: prefer Chinese defaults (required net is leetcode.cn).
    let cn = true;
    store(KEY_REGION_CN, "1");
    store(KEY_REGION_SOURCE, "fallback");
    host::log(LogLevel::Info, "region: cn=true source=fallback");
    cn
}

fn fetch_text(url: &str) -> Option<String> {
    use openidea_plugin::HttpRequest;
    let request = HttpRequest {
        method: "GET".to_owned(),
        url: url.to_owned(),
        headers: Vec::new(),
        body: None,
        timeout_ms: Some(1_500),
    };
    let response = host::fetch(&request).ok()?;
    if !(200..300).contains(&response.status) {
        return None;
    }
    Some(String::from_utf8_lossy(&response.body).into_owned())
}

fn detect_region_cn_via_ip() -> Option<bool> {
    // Prefer a China-reachable probe. Cloudflare is often blocked in CN and
    // used to lock English-IDE users into `.com` + en.
    detect_region_ipip()
}

/// `https://myip.ipip.net` replies like `当前 IP：… 来自于：中国 …`.
fn detect_region_ipip() -> Option<bool> {
    let text = fetch_text("https://myip.ipip.net")?;
    if ["中国", "香港", "台湾", "澳门"].iter().any(|mark| text.contains(mark)) {
        return Some(true);
    }
    if text.contains("来自于：") || text.contains("IP：") {
        return Some(false);
    }
    None
}

fn stmt_key(slug: &str) -> String {
    format!("stmt.v2.{slug}")
}

fn title_key(slug: &str) -> String {
    format!("title.{slug}")
}

fn clear_statement_cache() {
    for prefix in ["stmt.", "stmt.v2.", "title."] {
        if let Ok(keys) = storage::keys(prefix) {
            for key in keys {
                let _ = storage::delete(&key);
            }
        }
    }
}

/// Fill only missing prefs from IP/locale. Never overwrites a key the user (or a
/// previous default write) already stored.
fn apply_system_defaults() -> bool {
    let cn = region_prefers_chinese();
    let mut changed = false;

    if get("site").is_none() {
        store("site", if cn { "leetcode.cn" } else { "leetcode.com" });
        changed = true;
    }
    if get("statement.lang").is_none() {
        store("statement.lang", if cn { "zh" } else { "en" });
        changed = true;
    }
    if get("lang").is_none() {
        store("lang", config::LANG_DEFAULT);
        changed = true;
    }
    changed
}

/// Wipe site / 题面语言 / 默认编程语言, then re-seed from IP.
fn clear_system_prefs() {
    for key in [
        "site",
        "site.manual",
        "statement.lang",
        "lang",
        KEY_REGION_CN,
        KEY_REGION_SOURCE,
        KEY_LIST,
        KEY_QUERY,
        KEY_CATEGORY,
        KEY_DIFFICULTY,
        KEY_STATUS,
        KEY_PLAYLIST,
        KEY_LIST_VISIBLE,
    ] {
        let _ = storage::delete(key);
    }
    clear_statement_cache();
    let _ = apply_system_defaults();
    let config = Config::load();
    let content = get("statement.lang").unwrap_or_else(|| if content_zh() { "zh".into() } else { "en".into() });
    notify(
        NotificationLevel::Info,
        &i18n::tr_with(
            "prefs.cleared",
            &[
                ("site", config.site.host().to_owned()),
                ("lang", config.lang.clone()),
                ("content", content),
            ],
        ),
    );
}

/// Appends to the console buffer and shows the console panel.
fn console_write(text: &str) {
    let mut buffer = get(KEY_CONSOLE).unwrap_or_default();
    buffer.push_str(text);
    if buffer.len() > CONSOLE_LIMIT {
        let mut cut = buffer.len() - CONSOLE_LIMIT;
        while cut < buffer.len() && !buffer.is_char_boundary(cut) {
            cut += 1;
        }
        let marker = i18n::tr("console.truncated");
        buffer = format!("{marker}\n{}", &buffer[cut..]);
    }
    store(KEY_CONSOLE, &buffer);
    host::refresh_view(VIEW_CONSOLE);
    let _ = host::reveal_view(VIEW_CONSOLE);
}

fn cached_list() -> Vec<Brief> {
    get(KEY_LIST).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

fn list_query() -> Option<String> {
    get(KEY_QUERY).filter(|query| !query.trim().is_empty())
}

fn list_category() -> String {
    get(KEY_CATEGORY).unwrap_or_default()
}

fn list_difficulty() -> String {
    get(KEY_DIFFICULTY).unwrap_or_default()
}

fn list_status() -> String {
    get(KEY_STATUS).unwrap_or_default()
}

fn list_playlist() -> String {
    get(KEY_PLAYLIST).unwrap_or_default()
}

fn any_list_filter() -> bool {
    list_query().is_some()
        || !list_category().is_empty()
        || !list_difficulty().is_empty()
        || !list_status().is_empty()
        || !list_playlist().is_empty()
}

fn list_visible() -> usize {
    get(KEY_LIST_VISIBLE)
        .and_then(|value| value.parse().ok())
        .filter(|n: &usize| *n > 0)
        .unwrap_or(LIST_CHUNK)
}

fn reset_list_visible() {
    let _ = storage::delete(KEY_LIST_VISIBLE);
}

fn set_list_filter(key: &str, raw: &str) {
    let value = if raw == "all" { "" } else { raw };
    if value.is_empty() {
        let _ = storage::delete(key);
    } else {
        store(key, value);
    }
}

fn clear_list_filters() {
    for key in [KEY_QUERY, KEY_CATEGORY, KEY_DIFFICULTY, KEY_STATUS, KEY_PLAYLIST] {
        let _ = storage::delete(key);
    }
    reset_list_visible();
    invalidate_list_rows();
}

/// Handles native-pick filter chips and clear.
fn apply_list_filter_message(message: &str) -> Result<bool, Error> {
    if message == "filter-clear" {
        clear_list_filters();
        nav_push("list");
        host::refresh_view(VIEW_ACCOUNT);
        return Ok(true);
    }
    if let Some(kind) = message.strip_prefix("pick-filter:") {
        return pick_list_filter(kind);
    }
    Ok(false)
}

fn display_list() -> Vec<Brief> {
    let category = list_category();
    let difficulty = list_difficulty();
    let status = list_status();
    let playlist = list_playlist();
    let query = list_query();
    cached_list()
        .into_iter()
        .filter(|problem| playlists::matches(problem, &playlist))
        .filter(|problem| filters::category_matches(problem, &category))
        .filter(|problem| filters::difficulty_matches(problem, &difficulty))
        .filter(|problem| filters::status_matches(problem, &status))
        .filter(|problem| {
            let Some(query) = query.as_deref() else {
                return true;
            };
            let needle = query.to_ascii_lowercase();
            problem.frontend_question_id.contains(needle.trim())
                || problem.title.to_ascii_lowercase().contains(&needle)
                || problem
                    .title_cn
                    .as_deref()
                    .map(|title| title.to_ascii_lowercase().contains(&needle))
                    .unwrap_or(false)
                || problem.title_slug.to_ascii_lowercase().contains(&needle)
        })
        .collect()
}

fn store_list_data(items: &[Brief]) {
    if let Ok(json) = serde_json::to_string(items) {
        store(KEY_LIST, &json);
    }
}

fn store_list(items: &[Brief]) {
    store_list_data(items);
    invalidate_list_rows();
}

fn invalidate_list_rows() {
    let _ = storage::delete(KEY_LIST_ROWS);
}

fn paint_list(items: &[Brief]) {
    store_list(items);
    host::refresh_view(VIEW_ACCOUNT);
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct ListFetch {
    skip: u32,
    total: u64,
    token: u64,
}

fn list_fetch_state() -> Option<ListFetch> {
    get(KEY_LIST_FETCH).and_then(|json| serde_json::from_str(&json).ok())
}

fn store_list_fetch(state: &ListFetch) {
    if let Ok(json) = serde_json::to_string(state) {
        store(KEY_LIST_FETCH, &json);
    }
}

fn clear_list_fetch() {
    let _ = storage::delete(KEY_LIST_FETCH);
}

fn next_list_fetch_token() -> u64 {
    let next = get("list.fetch.token")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
        .saturating_add(1);
    store("list.fetch.token", &next.to_string());
    next
}

fn current_panel() -> String {
    let panel = get(KEY_PANEL).unwrap_or_default();
    if panel == "calendar" || panel == "account" || panel == "list" {
        panel
    } else if host::secret_is_set(api::COOKIE_SECRET) && !cached_list().is_empty() {
        "list".into()
    } else {
        "account".into()
    }
}

fn nav_stack() -> Vec<String> {
    get(KEY_NAV_STACK)
        .and_then(|json| serde_json::from_str(&json).ok())
        .filter(|stack: &Vec<String>| !stack.is_empty())
        .unwrap_or_else(|| vec!["list".into()])
}

fn nav_index() -> usize {
    let stack = nav_stack();
    get(KEY_NAV_INDEX)
        .and_then(|v| v.parse().ok())
        .map(|i: usize| i.min(stack.len().saturating_sub(1)))
        .unwrap_or(stack.len().saturating_sub(1))
}

fn store_nav(stack: &[String], index: usize) {
    if let Ok(json) = serde_json::to_string(stack) {
        store(KEY_NAV_STACK, &json);
    }
    store(KEY_NAV_INDEX, &index.min(stack.len().saturating_sub(1)).to_string());
}

/// Push a panel onto the history stack (like navigating in a browser).
fn nav_push(panel: &str) {
    let mut stack = nav_stack();
    let mut index = nav_index();
    if stack.get(index).map(String::as_str) == Some(panel) {
        store(KEY_PANEL, panel);
        return;
    }
    if index + 1 < stack.len() {
        stack.truncate(index + 1);
    }
    stack.push(panel.to_owned());
    index = stack.len() - 1;
    store_nav(&stack, index);
    store(KEY_PANEL, panel);
}

fn panel_title(panel: &str) -> String {
    match panel {
        "calendar" => i18n::tr("nav.calendar"),
        "account" => i18n::tr("nav.account"),
        _ => i18n::tr("nav.list"),
    }
}

fn browser_nav_html(signed_in: bool) -> String {
    if !signed_in {
        return String::new();
    }
    let stack = nav_stack();
    let index = nav_index();
    let can_back = index > 0;
    let can_forward = index + 1 < stack.len();
    let panel = stack.get(index).map(String::as_str).unwrap_or("list");
    format!(
        "<nav class=\"browser-nav\" aria-label=\"navigation\">\
           <button type=\"button\" data-nav=\"back\" title=\"{}\" {back_dis}>←</button>\
           <button type=\"button\" data-nav=\"forward\" title=\"{}\" {fwd_dis}>→</button>\
           <button type=\"button\" data-nav=\"home\" title=\"{}\">⌂</button>\
           <span class=\"nav-title\">{}</span>\
         </nav>",
        escape(&i18n::tr("action.navBack")),
        escape(&i18n::tr("action.navForward")),
        escape(&i18n::tr("action.home")),
        escape(&panel_title(panel)),
        back_dis = if can_back { "" } else { "disabled" },
        fwd_dis = if can_forward { "" } else { "disabled" },
    )
}

fn notify(level: NotificationLevel, body: &str) {
    host::notify(level, &i18n::tr("notify.title"), body);
}

/// Toast + blocking dialog (success and failure). Red ✕ when the IDE maps
/// title `错误` / `Error` that way; otherwise green “?” until Plugin API alert lands.
fn popup_ok(body: &str) {
    notify(NotificationLevel::Info, body);
    let _ = host::confirm(&i18n::tr("notify.title"), body);
}

fn popup_err(body: &str) {
    notify(NotificationLevel::Error, body);
    let _ = host::confirm(&i18n::tr("notify.errorTitle"), body);
}

fn statement_i18n() -> serde_json::Value {
    let keys = [
        "tab.problem",
        "tab.solutions",
        "tab.history",
        "action.run",
        "action.submit",
        "action.testcase",
        "action.resetCode",
        "action.refreshResult",
        "action.apply",
        "action.copy",
        "action.copied",
        "statement.loading",
        "statement.waiting",
        "statement.noFile",
        "solutions.back",
        "history.back",
    ];
    let mut map = serde_json::Map::new();
    for key in keys {
        map.insert(key.to_owned(), serde_json::Value::String(i18n::tr(key)));
    }
    serde_json::Value::Object(map)
}

fn post_statement(payload: serde_json::Value) {
    let mut payload = payload;
    if let Some(object) = payload.as_object_mut() {
        object.insert("i18n".into(), statement_i18n());
    }
    if let Err(error) = host::post_view_message("statement", &payload.to_string()) {
        host::log(LogLevel::Warn, &format!("post_view_message: {error}"));
    }
}

/// Push the statement pane. Do not block on CDN image downloads — that kept the
/// title spinner up for many seconds. Images use absolute URLs and load in the
/// webview; sample text remains as a fallback when a figure fails.
fn publish_statement(title: &str, html: &str) {
    post_statement(serde_json::json!({ "tab": "problem", "title": title, "html": html }));
}

fn get(key: &str) -> Option<String> {
    storage::get(key).ok().flatten()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn difficulty_class(difficulty: Option<&str>) -> &'static str {
    match difficulty.map(|value| value.to_ascii_lowercase()).as_deref() {
        Some("easy") => "easy",
        Some("medium") => "medium",
        Some("hard") => "hard",
        _ => "unknown",
    }
}

fn difficulty_label(difficulty: Option<&str>, zh: bool) -> String {
    match difficulty.map(|value| value.to_ascii_lowercase()).as_deref() {
        Some("easy") => i18n::tr_for("difficulty.easy", zh),
        Some("medium") => i18n::tr_for("difficulty.medium", zh),
        Some("hard") => i18n::tr_for("difficulty.hard", zh),
        Some(other) => other.to_owned(),
        None => String::new(),
    }
}

fn status_class(status: Option<&str>) -> &'static str {
    filters::status_bucket(status)
}

/// LeetCode may send `acRate` as a ratio (0–1) or as a percent (0–100).
fn format_ac_rate(rate: f64) -> String {
    let pct = if (0.0..=1.0).contains(&rate) { rate * 100.0 } else { rate };
    format!("{pct:.1}%")
}

fn account_shell(body: &str) -> String {
    account_shell_with(body, None)
}

/// `fetch` kicks a zero-delay `postMessage` so the next page/calendar refetch
/// runs as its own host call — other buttons can queue in between.
fn account_shell_with(body: &str, fetch: Option<&str>) -> String {
    let signed_in = host::secret_is_set(api::COOKIE_SECRET);
    let chrome = browser_nav_html(signed_in);
    let fetch_attr = fetch
        .map(|kind| format!(" data-fetch=\"{}\"", escape(kind)))
        .unwrap_or_default();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>{ACCOUNT_CSS}</style></head>\
         <body{fetch_attr}>{chrome}{body}<script>{ACCOUNT_JS}</script></body></html>"
    )
}

fn account_html(config: &Config, name: Option<&str>, has_cookie: bool) -> String {
    let site = config.site.host();
    let (state, title) = match (name, has_cookie) {
        (Some(name), _) => ("in", i18n::tr_with("account.signedIn", &[("name", name.to_owned())])),
        (None, true) => ("warn", i18n::tr("account.unverified")),
        (None, false) => ("out", i18n::tr("account.signedOut")),
    };
    let inner = if let Some(name) = name {
        let (heading, hint) = if cached_list().is_empty() {
            (
                i18n::tr("login.successTitle"),
                i18n::tr_with("login.successHint", &[("name", name.to_owned())]),
            )
        } else {
            (title, i18n::tr("list.hint"))
        };
        format!(
            "<section class=\"card\">\
               <div class=\"badge {state}\"></div>\
               <h1>{}</h1>\
               <p class=\"sub\">{}</p>\
               <p class=\"hint\">{}</p>\
             </section>",
            escape(&heading),
            escape(&i18n::tr_with("account.site", &[("site", site.to_owned())])),
            escape(&hint)
        )
    } else {
        let steps = i18n::tr_with("account.steps", &[("site", site.to_owned())]);
        let mut list = String::new();
        for (i, line) in steps.lines().filter(|line| !line.trim().is_empty()).enumerate() {
            let text = line.trim().trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '、' || c.is_whitespace());
            list.push_str(&format!(
                "<li><span class=\"n\">{}</span><span>{}</span></li>",
                i + 1,
                escape(text)
            ));
        }
        format!(
            "<section class=\"card\">\
               <div class=\"badge {state}\"></div>\
               <h1>{}</h1>\
               <p class=\"sub\">{}</p>\
               <p class=\"hint\">{}</p>\
               <ol class=\"steps\">{}</ol>\
             </section>",
            escape(&title),
            escape(&i18n::tr_with("account.site", &[("site", site.to_owned())])),
            escape(&i18n::tr_with("account.hint", &[("site", site.to_owned())])),
            list
        )
    };
    account_shell(&format!("<div class=\"pad\">{inner}</div>"))
}

fn build_problem_rows(problems: &[Brief], zh: bool) -> String {
    let mut rows = String::with_capacity(problems.len().saturating_mul(180));
    for problem in problems {
        let diff_class = difficulty_class(problem.difficulty.as_deref());
        let diff = difficulty_label(problem.difficulty.as_deref(), zh);
        let st = status_class(problem.status.as_deref());
        let vip = if problem.paid_only {
            format!("<span class=\"chip vip\">{}</span>", escape(&i18n::tr("problem.paidOnly")))
        } else {
            String::new()
        };
        let rate = problem
            .ac_rate
            .map(|rate| {
                format!(
                    "<span class=\"rate\" title=\"{}\">{}</span>",
                    escape(&i18n::tr("list.acRate")),
                    escape(&format_ac_rate(rate))
                )
            })
            .unwrap_or_default();
        let diff_chip = if diff.is_empty() {
            String::new()
        } else {
            format!("<span class=\"chip {diff_class}\">{}</span>", escape(&diff))
        };
        rows.push_str(&format!(
            "<button type=\"button\" class=\"row\" data-slug=\"{}\">\
               <span class=\"status {st}\" aria-hidden=\"true\"></span>\
               <span class=\"body\">\
                 <span class=\"line\">\
                   <span class=\"id\">{}</span>\
                   <span class=\"name\">{}</span>\
                 </span>\
                 <span class=\"line sub\">{}{}{rate}</span>\
               </span>\
             </button>",
            escape(&problem.title_slug),
            escape(&problem.frontend_question_id),
            escape(&problem.display_title(zh)),
            diff_chip,
            vip,
        ));
    }
    rows
}

fn filter_value_label(options: &[(&str, &str)], active: &str) -> String {
    options
        .iter()
        .find(|(slug, _)| *slug == active)
        .map(|(_, key)| i18n::tr(key))
        .unwrap_or_else(|| i18n::tr("filter.any"))
}

/// Compact chip that opens OpenIDEA's native `host::pick` (not an HTML `<select>`).
fn filter_chip(kind: &str, label: &str, options: &[(&str, &str)], active: &str) -> String {
    let on = if active.is_empty() { "" } else { " is-on" };
    let value = escape(&filter_value_label(options, active));
    format!(
        "<button type=\"button\" class=\"filter-chip{on}\" data-pick-filter=\"{}\" title=\"{}\">\
           <span class=\"k\">{}</span><span class=\"v\">{}</span><span class=\"chev\" aria-hidden=\"true\">▾</span>\
         </button>",
        escape(kind),
        escape(label),
        escape(label),
        value,
    )
}

fn filter_bar_html() -> String {
    let filtering = any_list_filter();
    let clear = if filtering {
        format!(
            "<button type=\"button\" class=\"filter-clear\" data-filter-clear=\"1\" title=\"{}\">{}</button>",
            escape(&i18n::tr("filter.clear")),
            escape(&i18n::tr("filter.clearShort"))
        )
    } else {
        String::new()
    };
    format!(
        "<div class=\"filters\" role=\"toolbar\" aria-label=\"{}\">\
           {}{}{}{}\
           {clear}\
         </div>",
        escape(&i18n::tr("filter.bar")),
        filter_chip("playlist", &i18n::tr("filter.playlist"), playlists::OPTIONS, &list_playlist()),
        filter_chip("category", &i18n::tr("filter.category"), filters::CATEGORY, &list_category()),
        filter_chip("difficulty", &i18n::tr("filter.difficulty"), filters::DIFFICULTY, &list_difficulty()),
        filter_chip("status", &i18n::tr("filter.status"), filters::STATUS, &list_status()),
    )
}

fn pick_filter_options(kind: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match kind {
        "playlist" => Some(playlists::OPTIONS),
        "category" => Some(filters::CATEGORY),
        "difficulty" => Some(filters::DIFFICULTY),
        "status" => Some(filters::STATUS),
        _ => None,
    }
}

fn filter_storage_key(kind: &str) -> Option<&'static str> {
    match kind {
        "playlist" => Some(KEY_PLAYLIST),
        "category" => Some(KEY_CATEGORY),
        "difficulty" => Some(KEY_DIFFICULTY),
        "status" => Some(KEY_STATUS),
        _ => None,
    }
}

fn pick_list_filter(kind: &str) -> Result<bool, Error> {
    let Some(options) = pick_filter_options(kind) else {
        return Ok(false);
    };
    let Some(key) = filter_storage_key(kind) else {
        return Ok(false);
    };
    let title = match kind {
        "playlist" => i18n::tr("filter.playlist"),
        "category" => i18n::tr("filter.category"),
        "difficulty" => i18n::tr("filter.difficulty"),
        "status" => i18n::tr("filter.status"),
        _ => return Ok(false),
    };
    let items: Vec<PickItem> = options
        .iter()
        .map(|(slug, i18n_key)| {
            let id = if slug.is_empty() { "all" } else { *slug };
            PickItem::new(id, &i18n::tr(i18n_key))
        })
        .collect();
    let Some(chosen) = host::pick(&title, &items)? else {
        return Ok(true);
    };
    set_list_filter(key, &chosen);
    reset_list_visible();
    invalidate_list_rows();
    nav_push("list");
    host::refresh_view(VIEW_ACCOUNT);
    Ok(true)
}

/// Compact problem list: filter dropdowns, then a windowed row list.
fn problems_html(problems: &[Brief], zh: bool, banner: Option<&str>, total_filtered: usize) -> String {
    let visible = problems.len();
    // Reuse cached row markup when returning home — rebuilding thousands of rows is the lag.
    let cache_key = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        if zh { "zh" } else { "en" },
        list_query().unwrap_or_default(),
        list_playlist(),
        list_category(),
        list_difficulty(),
        list_status(),
        visible
    );
    let rows = match get(KEY_LIST_ROWS) {
        Some(cached) if cached.starts_with(&format!("{cache_key}\n")) => {
            cached.split_once('\n').map(|(_, body)| body.to_owned()).unwrap_or_default()
        }
        _ => {
            let built = build_problem_rows(problems, zh);
            store(KEY_LIST_ROWS, &format!("{cache_key}\n{built}"));
            built
        }
    };
    let head = banner
        .map(|text| format!("<div class=\"banner\">{}</div>", escape(text)))
        .unwrap_or_default();
    let more = if visible < total_filtered {
        format!(
            "<div class=\"more-wrap\">\
               <button type=\"button\" class=\"more\" data-more=\"1\">{}</button>\
             </div>",
            escape(&i18n::tr_with(
                "list.more",
                &[
                    ("shown", visible.to_string()),
                    ("total", total_filtered.to_string()),
                ],
            ))
        )
    } else {
        String::new()
    };
    let fetch = list_fetch_state().map(|_| "list");
    account_shell_with(
        &format!("{head}{}<div class=\"list\">{rows}</div>{more}", filter_bar_html()),
        fetch,
    )
}

fn cal_month_key(year: i32, month: u32) -> String {
    format!("calendar.month.{year}-{month:02}")
}

/// Civil date in UTC+8 (LeetCode CN daily boundary).
fn today_ymd() -> (i32, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
        + 8 * 3600;
    civil_from_days(secs.div_euclid(86_400) as i32)
}

/// Howard Hinnant civil_from_days (days since 1970-01-01 → y-m-d).
fn civil_from_days(days: i32) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i32) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 30,
    }
}

/// weekday of day 1: 0 = Sunday … 6 = Saturday.
fn weekday_sun0(year: i32, month: u32, day: u32) -> u32 {
    let (y, m, d) = (year, month, day);
    let y = if m < 3 { y - 1 } else { y };
    let m = if m < 3 { m + 12 } else { m };
    let k = y % 100;
    let j = y / 100;
    let h = (d as i32 + (13 * (m as i32 + 1)) / 5 + k + k / 4 + j / 4 + 5 * j).rem_euclid(7);
    // Zeller: 0=Saturday … convert to 0=Sunday.
    ((h + 6) % 7) as u32
}

fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let idx = year * 12 + (month as i32 - 1) + delta;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

fn cached_month_challenges(year: i32, month: u32) -> Vec<crate::model::DailyChallenge> {
    get(&cal_month_key(year, month))
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Current-month cache fetched earlier in the month is missing later days
/// (e.g. cached on the 11th → 12–14 look empty until we refetch).
fn month_cache_missing_today(year: i32, month: u32, list: &[crate::model::DailyChallenge]) -> bool {
    let (ty, tm, td) = today_ymd();
    if year != ty || month != tm {
        return false;
    }
    let today = format!("{ty}-{tm:02}-{td:02}");
    !list.iter().any(|c| c.date == today)
}

fn load_month_challenges(year: i32, month: u32) -> Result<Vec<crate::model::DailyChallenge>, Error> {
    load_month_challenges_opts(year, month, false)
}

fn load_month_challenges_opts(
    year: i32,
    month: u32,
    force_refresh: bool,
) -> Result<Vec<crate::model::DailyChallenge>, Error> {
    let key = cal_month_key(year, month);
    if !force_refresh {
        if let Some(list) = get(&key)
            .and_then(|json| serde_json::from_str::<Vec<crate::model::DailyChallenge>>(&json).ok())
            .filter(|list| !list.is_empty())
        {
            if !month_cache_missing_today(year, month, &list) {
                return Ok(list);
            }
            host::log(
                LogLevel::Info,
                &format!("calendar cache stale for {year}-{month:02}; refetching"),
            );
        }
    }
    let config = Config::load();
    let month_data = Client::new(config.site).for_question().daily_month(year, month)?;
    // Never cache an empty month — a failed/partial fetch would stick forever.
    if !month_data.challenges.is_empty() {
        if let Ok(json) = serde_json::to_string(&month_data.challenges) {
            store(&key, &json);
        }
    } else {
        let _ = storage::delete(&key);
    }
    Ok(month_data.challenges)
}

fn calendar_html(year: i32, month: u32, selected: &str, challenges: &[crate::model::DailyChallenge], zh: bool) -> String {
    let (ty, tm, td) = today_ymd();
    let today = format!("{ty}-{tm:02}-{td:02}");
    let by_date: std::collections::BTreeMap<&str, &crate::model::DailyChallenge> =
        challenges.iter().map(|c| (c.date.as_str(), c)).collect();

    let weekdays = if zh {
        ["日", "一", "二", "三", "四", "五", "六"]
    } else {
        ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
    };
    let mut week = String::from("<div class=\"cal-week\">");
    for label in weekdays {
        week.push_str(&format!("<span>{}</span>", escape(label)));
    }
    week.push_str("</div>");

    let first_wd = weekday_sun0(year, month, 1);
    let dim = days_in_month(year, month);
    let mut cells = String::from("<div class=\"cal-grid\">");
    for _ in 0..first_wd {
        cells.push_str("<div class=\"cal-cell muted\"></div>");
    }
    for day in 1..=dim {
        let date = format!("{year}-{month:02}-{day:02}");
        let challenge = by_date.get(date.as_str());
        let mut class = String::from("cal-cell");
        if date == today {
            class.push_str(" today");
        }
        if date == selected {
            class.push_str(" selected");
        }
        if let Some(item) = challenge {
            class.push_str(" has");
            let (dot_class, dot_title) = if item.is_finished() {
                class.push_str(" done");
                ("dot done", i18n::tr("calendar.done"))
            } else {
                ("dot todo", i18n::tr("calendar.todo"))
            };
            cells.push_str(&format!(
                "<button type=\"button\" class=\"{class}\" data-day=\"{}\" title=\"{}\">\
                   <span class=\"num\">{day}</span><span class=\"{dot_class}\" title=\"{}\"></span>\
                 </button>",
                escape(&date),
                escape(&item.display_title(zh)),
                escape(&dot_title),
            ));
        } else {
            class.push_str(" muted");
            cells.push_str(&format!("<div class=\"{class}\"><span class=\"num\">{day}</span></div>"));
        }
    }
    cells.push_str("</div>");

    let card = match by_date.get(selected) {
        Some(item) => {
            let q = item.question.as_ref();
            let id = q.and_then(|q| q.frontend_question_id.as_deref()).unwrap_or("?");
            let slug = q.and_then(|q| q.title_slug.as_deref()).unwrap_or("");
            let title = item.display_title(zh);
            let diff = q.and_then(|q| q.difficulty.as_deref()).unwrap_or("");
            let diff_label = if diff.is_empty() {
                String::new()
            } else {
                format!(
                    "<span class=\"chip {}\">{}</span>",
                    difficulty_class(Some(diff)),
                    escape(&difficulty_label(Some(diff), zh))
                )
            };
            let status = if item.is_finished() {
                i18n::tr("calendar.done")
            } else {
                i18n::tr("calendar.todo")
            };
            if slug.is_empty() {
                format!("<p class=\"cal-empty\">{}</p>", escape(&i18n::tr("calendar.noChallenge")))
            } else {
                format!(
                    "<div class=\"cal-card\">\
                       <p class=\"meta\">{} · {diff_label} · {}</p>\
                       <p class=\"title\">{} {}</p>\
                       <button type=\"button\" class=\"open\" data-slug=\"{}\">{}</button>\
                     </div>",
                    escape(selected),
                    escape(&status),
                    escape(id),
                    escape(&title),
                    escape(slug),
                    escape(&i18n::tr("calendar.open")),
                )
            }
        }
        None => format!("<p class=\"cal-empty\">{}</p>", escape(&i18n::tr("calendar.noChallenge"))),
    };

    let title = if zh {
        format!("{year} 年 {month} 月")
    } else {
        const NAMES: [&str; 12] =
            ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!("{} {year}", NAMES.get((month as usize).saturating_sub(1)).copied().unwrap_or("?"))
    };

    let fetch = (get(KEY_CAL_FETCH).as_deref() == Some("1")).then_some("calendar");
    account_shell_with(
        &format!(
            "<div class=\"cal\">\
               <div class=\"cal-head\">\
                 <h2>{}</h2>\
                 <div class=\"cal-nav\">\
                   <button type=\"button\" data-cal=\"prev\" title=\"{}\">‹</button>\
                   <button type=\"button\" data-cal=\"today\" title=\"{}\">{}</button>\
                   <button type=\"button\" data-cal=\"next\" title=\"{}\">›</button>\
                 </div>\
               </div>\
               {week}{cells}\
               <p class=\"cal-hint\">{}</p>\
               {card}\
             </div>",
            escape(&title),
            escape(&i18n::tr("calendar.prev")),
            escape(&i18n::tr("calendar.today")),
            escape(&i18n::tr("calendar.todayShort")),
            escape(&i18n::tr("calendar.next")),
            escape(&i18n::tr("calendar.dotHint")),
        ),
        fetch,
    )
}

const ACCOUNT_JS: &str = r#"
(function () {
  var api = window.openidea;
  if (!api || !api.postMessage) return;
  // Cooperative background work: one host call per tick so the plugin stays responsive.
  var fetchKind = document.body.getAttribute('data-fetch');
  if (fetchKind === 'list' || fetchKind === 'calendar') {
    setTimeout(function () { api.postMessage(fetchKind === 'list' ? 'list-fetch-continue' : 'calendar-fetch'); }, 0);
  }
  var lastSlug = '';
  var lastAt = 0;
  document.addEventListener('click', function (event) {
    var chrome = event.target.closest('[data-nav]');
    if (chrome) {
      event.preventDefault();
      event.stopPropagation();
      api.postMessage('nav:' + chrome.getAttribute('data-nav'));
      return;
    }
    var nav = event.target.closest('[data-cal]');
    if (nav) {
      event.preventDefault();
      event.stopPropagation();
      api.postMessage('calendar:' + nav.getAttribute('data-cal'));
      return;
    }
    var day = event.target.closest('[data-day]');
    if (day) {
      event.preventDefault();
      event.stopPropagation();
      api.postMessage('calendar-day:' + day.getAttribute('data-day'));
      return;
    }
    var clearFilters = event.target.closest('[data-filter-clear]');
    if (clearFilters) {
      event.preventDefault();
      event.stopPropagation();
      api.postMessage('filter-clear');
      return;
    }
    var pick = event.target.closest('[data-pick-filter]');
    if (pick) {
      event.preventDefault();
      event.stopPropagation();
      api.postMessage('pick-filter:' + (pick.getAttribute('data-pick-filter') || ''));
      return;
    }
    var more = event.target.closest('[data-more]');
    if (more) {
      event.preventDefault();
      event.stopPropagation();
      api.postMessage('list-more');
      return;
    }
    var row = event.target.closest('[data-slug]');
    if (!row) return;
    event.preventDefault();
    event.stopPropagation();
    var slug = row.getAttribute('data-slug') || '';
    var now = Date.now();
    // Double-clicks and host Activate+click both used to queue many opens;
    // each finished with a modal notify. Debounce hard.
    if (slug === lastSlug && now - lastAt < 1200) return;
    lastSlug = slug;
    lastAt = now;
    document.querySelectorAll('.row.active').forEach(function (el) { el.classList.remove('active'); });
    row.classList.add('active');
    api.postMessage('open-problem:' + slug);
  });
})();
"#;

const CONSOLE_CSS: &str = r#"
html, body { height: 100%; }
body { margin: 0; padding: 8px 12px; font: 12.5px/1.55 var(--openidea-font-mono, ui-monospace, Menlo, monospace);
  color: var(--openidea-fg, #1f2328); background: transparent; min-height: 100%; }
.hint { color: var(--openidea-fg-muted, #57606a); margin: 8px 0; }
pre { margin: 0; white-space: pre-wrap; word-break: break-word; }
.ctx {
  position: fixed; z-index: 20; min-width: 140px; padding: 4px 0; margin: 0;
  list-style: none; border-radius: 6px;
  background: var(--openidea-bg-elevated, #fff);
  border: 1px solid var(--openidea-border, #d0d7de);
  box-shadow: 0 8px 24px color-mix(in srgb, var(--openidea-fg, #000) 18%, transparent);
}
.ctx button {
  display: block; width: 100%; border: 0; background: transparent; text-align: left;
  padding: 6px 12px; font: inherit; color: inherit; cursor: pointer;
}
.ctx button:hover { background: color-mix(in srgb, var(--openidea-fg, #000) 8%, transparent); }
"#;

const CONSOLE_JS: &str = r#"
(function () {
  // Always land on the newest log after a run/submit refresh.
  function scrollBottom() {
    var end = document.getElementById('console-end');
    if (end && end.scrollIntoView) {
      end.scrollIntoView({ block: 'end' });
      return;
    }
    var root = document.scrollingElement || document.documentElement || document.body;
    root.scrollTop = root.scrollHeight;
  }
  scrollBottom();
  requestAnimationFrame(scrollBottom);
  setTimeout(scrollBottom, 0);

  var api = window.openidea;
  if (!api || !api.postMessage) return;
  var menu = null;
  function hide() {
    if (menu) { menu.remove(); menu = null; }
  }
  document.addEventListener('click', hide);
  document.addEventListener('contextmenu', function (event) {
    event.preventDefault();
    hide();
    menu = document.createElement('div');
    menu.className = 'ctx';
    menu.style.left = event.clientX + 'px';
    menu.style.top = event.clientY + 'px';
    var btn = document.createElement('button');
    btn.type = 'button';
    btn.textContent = document.body.getAttribute('data-clear') || 'Clear';
    btn.addEventListener('click', function (e) {
      e.stopPropagation();
      hide();
      api.postMessage('clear');
    });
    menu.appendChild(btn);
    document.body.appendChild(menu);
  });
})();
"#;

const ACCOUNT_CSS: &str = r#"
:root {
  --easy: var(--openidea-success, #2db55d);
  --medium: var(--openidea-warning, #ffb800);
  --hard: var(--openidea-danger, #ef4743);
  --gap: 8px;
}
* { box-sizing: border-box; }
body {
  margin: 0; padding: 0;
  font: calc(var(--openidea-font-size, 13px) * 0.98)/1.4 var(--openidea-font-ui, -apple-system, "SF Pro Text", "PingFang SC", "Segoe UI", sans-serif);
  color: var(--openidea-fg, #1f2328); background: transparent;
  -webkit-font-smoothing: antialiased;
}
.pad { padding: 12px; }
.card {
  position: relative; padding: 14px 14px 14px 16px; border-radius: 10px;
  background: var(--openidea-bg-elevated, color-mix(in srgb, var(--openidea-fg, #000) 4%, transparent));
  border: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 10%, transparent));
}
.card .badge {
  position: absolute; left: 0; top: 14px; bottom: 14px; width: 3px; border-radius: 0 2px 2px 0;
  background: var(--openidea-fg-muted, #8b949e);
}
.card .badge.in { background: var(--easy); }
.card .badge.warn { background: var(--medium); }
.card .badge.out { background: var(--openidea-fg-muted, #8b949e); }
.card h1 {
  margin: 0 0 4px; font-size: 14px; font-weight: 650; letter-spacing: -.01em;
  color: var(--openidea-fg-strong, inherit);
}
.card .sub { margin: 0 0 10px; font-size: 12px; color: var(--openidea-fg-muted, #57606a); }
.card .hint { margin: 0; font-size: 12.5px; color: var(--openidea-fg-muted, #57606a); line-height: 1.55; }
.steps {
  list-style: none; margin: 12px 0 0; padding: 0; display: flex; flex-direction: column; gap: 8px;
}
.steps li {
  display: grid; grid-template-columns: 22px 1fr; gap: 8px; align-items: start;
  font-size: 12.5px; line-height: 1.45; color: var(--openidea-fg, inherit);
}
.steps .n {
  width: 22px; height: 22px; border-radius: 50%; display: inline-flex; align-items: center; justify-content: center;
  font-size: 11px; font-weight: 700; color: var(--openidea-fg-on-accent, #fff);
  background: var(--openidea-accent, #0b62c4);
}
.banner {
  margin: 0; padding: 8px 12px; font-size: 12px; font-weight: 550;
  color: var(--openidea-fg-muted, #57606a);
  background: color-mix(in srgb, var(--openidea-accent, #0b62c4) 8%, transparent);
  border-bottom: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 8%, transparent));
}
.filters {
  display: flex; flex-wrap: nowrap; gap: 6px; align-items: center;
  padding: 6px 8px; margin: 0; overflow-x: auto;
  border-bottom: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 8%, transparent));
  background: var(--openidea-bg-elevated, color-mix(in srgb, var(--openidea-fg, #000) 3%, transparent));
}
.filter-chip {
  flex: 0 0 auto;
  display: inline-flex; align-items: center; gap: 4px;
  max-width: 42%;
  font: inherit; font-size: 12px; font-weight: 650; height: 28px;
  padding: 0 8px 0 10px;
  border: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 14%, transparent));
  border-radius: 999px; background: var(--openidea-bg, transparent); color: inherit; cursor: pointer;
}
.filter-chip .k {
  color: var(--openidea-fg-muted, #57606a); font-weight: 650;
}
.filter-chip .v {
  max-width: 7.5em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
}
.filter-chip .chev {
  font-size: 10px; opacity: .7; margin-left: 1px;
}
.filter-chip:hover {
  border-color: color-mix(in srgb, var(--openidea-accent, #0b62c4) 35%, transparent);
  background: var(--openidea-bg-hover, color-mix(in srgb, var(--openidea-fg, #000) 5%, transparent));
}
.filter-chip.is-on {
  border-color: color-mix(in srgb, var(--openidea-accent, #0b62c4) 50%, transparent);
  background: var(--openidea-bg-selected, color-mix(in srgb, var(--openidea-accent, #0b62c4) 10%, transparent));
}
.filter-chip.is-on .k { color: var(--openidea-accent, #0b62c4); }
.filter-clear {
  flex: 0 0 auto; margin-left: auto;
  font: inherit; font-size: 12px; font-weight: 650; height: 28px; padding: 0 10px;
  border: 1px dashed var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 18%, transparent));
  border-radius: 999px; background: transparent; color: var(--openidea-fg-muted, #57606a); cursor: pointer;
}
.filter-clear:hover {
  color: var(--openidea-accent, #0b62c4);
  border-color: color-mix(in srgb, var(--openidea-accent, #0b62c4) 40%, transparent);
}
.more-wrap { padding: 8px 10px 12px; }
.more {
  width: 100%; font: inherit; font-size: 12.5px; font-weight: 650; height: 32px;
  border: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 12%, transparent));
  border-radius: 8px; background: transparent; color: inherit; cursor: pointer;
}
.more:hover {
  background: var(--openidea-bg-hover, color-mix(in srgb, var(--openidea-fg, #000) 6%, transparent));
}
.list { display: flex; flex-direction: column; padding: 6px; gap: 2px; }
.row {
  display: grid; grid-template-columns: 14px minmax(0, 1fr); gap: 8px; align-items: start;
  width: 100%; margin: 0; padding: 8px 10px;
  border: 1px solid transparent; border-radius: 8px;
  background: transparent; color: inherit; font: inherit; text-align: left; cursor: pointer;
}
.row:hover {
  background: var(--openidea-bg-hover, color-mix(in srgb, var(--openidea-fg, #000) 6%, transparent));
}
.row.active, .row:focus-visible {
  background: var(--openidea-bg-selected, color-mix(in srgb, var(--openidea-accent, #0b62c4) 12%, transparent));
  border-color: color-mix(in srgb, var(--openidea-accent, #0b62c4) 28%, transparent);
  outline: none;
}
.status {
  width: 8px; height: 8px; margin-top: 5px; border-radius: 50%;
  background: color-mix(in srgb, var(--openidea-fg-muted, #8b949e) 45%, transparent);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--openidea-fg-muted, #8b949e) 12%, transparent);
}
.status.ac {
  background: var(--easy);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--easy) 22%, transparent);
}
.status.tried {
  background: var(--medium);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--medium) 22%, transparent);
}
.cal {
  padding: 10px 10px 14px;
}
.browser-nav {
  display: flex; align-items: center; gap: 4px;
  padding: 6px 8px; margin: 0; position: sticky; top: 0; z-index: 2;
  border-bottom: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 10%, transparent));
  background: var(--openidea-bg, #fff);
}
.browser-nav button {
  font: inherit; font-size: 13px; font-weight: 650; min-width: 28px; height: 26px; padding: 0 8px;
  border: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 12%, transparent));
  border-radius: 6px; background: transparent; color: inherit; cursor: pointer;
}
.browser-nav button:hover:not(:disabled) {
  background: var(--openidea-bg-hover, color-mix(in srgb, var(--openidea-fg, #000) 6%, transparent));
}
.browser-nav button:disabled { opacity: .35; cursor: default; }
.browser-nav .nav-title {
  margin-left: 6px; font-size: 12px; font-weight: 650;
  color: var(--openidea-fg-muted, #57606a); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
}
.cal-head {
  display: flex; align-items: center; justify-content: space-between; gap: 8px;
  margin: 0 0 10px;
}
.cal-head h2 {
  margin: 0; flex: 1; font-size: 14px; font-weight: 650; letter-spacing: -.01em;
}
.cal-nav {
  display: inline-flex; gap: 4px;
}
.cal-nav button {
  font: inherit; font-size: 12px; font-weight: 650; min-width: 28px; height: 28px;
  border: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 12%, transparent));
  border-radius: 7px; background: transparent; color: inherit; cursor: pointer;
}
.cal-nav button:hover {
  background: var(--openidea-bg-hover, color-mix(in srgb, var(--openidea-fg, #000) 6%, transparent));
}
.cal-week {
  display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 2px; margin: 0 0 4px;
  font-size: 11px; font-weight: 650; color: var(--openidea-fg-muted, #57606a); text-align: center;
}
.cal-grid {
  display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 3px;
}
.cal-cell {
  aspect-ratio: 1; min-height: 34px; padding: 0; border: 1px solid transparent; border-radius: 8px;
  background: transparent; color: inherit; font: inherit; cursor: default;
  display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 2px;
}
.cal-cell.has {
  cursor: pointer;
  background: var(--openidea-bg-elevated, color-mix(in srgb, var(--openidea-fg, #000) 4%, transparent));
  border-color: var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 10%, transparent));
}
.cal-cell.has:hover {
  background: var(--openidea-bg-hover, color-mix(in srgb, var(--openidea-fg, #000) 6%, transparent));
}
.cal-cell.selected {
  border-color: color-mix(in srgb, var(--openidea-accent, #0b62c4) 55%, transparent);
  background: var(--openidea-bg-selected, color-mix(in srgb, var(--openidea-accent, #0b62c4) 12%, transparent));
}
.cal-cell.today .num { color: var(--openidea-accent, #0b62c4); font-weight: 700; }
.cal-cell .num { font-size: 12px; line-height: 1; }
.cal-cell .dot {
  width: 6px; height: 6px; border-radius: 50%;
}
.cal-cell .dot.todo { background: #f5a524; }
.cal-cell .dot.done { background: #3fae5b; }
.cal-cell.muted { opacity: .35; }
.cal-card {
  margin-top: 12px; padding: 12px; border-radius: 10px;
  border: 1px solid var(--openidea-border, color-mix(in srgb, var(--openidea-fg, #000) 10%, transparent));
  background: var(--openidea-bg-elevated, color-mix(in srgb, var(--openidea-fg, #000) 4%, transparent));
}
.cal-card .meta { margin: 0 0 6px; font-size: 12px; color: var(--openidea-fg-muted, #57606a); }
.cal-card .title {
  margin: 0 0 10px; font-size: 14px; font-weight: 650; line-height: 1.35; letter-spacing: -.01em;
}
.cal-card .open {
  font: inherit; font-size: 12.5px; font-weight: 650; padding: 6px 12px; border-radius: 8px;
  border: 1px solid var(--openidea-accent, #0b62c4); background: transparent;
  color: var(--openidea-accent, #0b62c4); cursor: pointer;
}
.cal-card .open:hover {
  background: color-mix(in srgb, var(--openidea-accent, #0b62c4) 12%, transparent);
}
.cal-hint {
  margin: 8px 0 0; font-size: 11px; line-height: 1.35;
  color: var(--openidea-fg-muted, #57606a);
}
.cal-empty { margin-top: 12px; font-size: 12.5px; color: var(--openidea-fg-muted, #57606a); }
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--medium) 22%, transparent);
}
.body { min-width: 0; display: flex; flex-direction: column; gap: 4px; }
.line { display: flex; align-items: baseline; gap: 6px; min-width: 0; }
.line.sub { gap: 6px; flex-wrap: wrap; }
.id {
  flex: 0 0 auto; min-width: 1.6em; font-size: 11.5px; font-weight: 600;
  font-variant-numeric: tabular-nums; color: var(--openidea-fg-muted, #57606a);
}
.name {
  min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  font-size: 13px; font-weight: 600; letter-spacing: -.01em;
  color: var(--openidea-fg-strong, var(--openidea-fg, inherit));
}
.chip {
  display: inline-flex; align-items: center; height: 18px; padding: 0 7px;
  border-radius: 999px; font-size: 10.5px; font-weight: 650; letter-spacing: .02em;
  line-height: 1; white-space: nowrap;
  background: color-mix(in srgb, var(--openidea-fg-muted, #8b949e) 14%, transparent);
  color: var(--openidea-fg-muted, #57606a);
}
.chip.easy { color: var(--easy); background: color-mix(in srgb, var(--easy) 14%, transparent); }
.chip.medium { color: var(--medium); background: color-mix(in srgb, var(--medium) 16%, transparent); }
.chip.hard { color: var(--hard); background: color-mix(in srgb, var(--hard) 14%, transparent); }
.chip.vip {
  color: #9a7b1a; background: color-mix(in srgb, #daa520 18%, transparent);
}
.rate {
  margin-left: auto; font-size: 11px; font-variant-numeric: tabular-nums;
  color: var(--openidea-fg-muted, #57606a);
}
"#;

impl Runner {
    fn client(config: &Config) -> Client {
        Client::new(config.site)
    }

    fn set_status(&self, text: String) {
        host::set_status_item(
            STATUS_ID,
            &StatusItem { text, tooltip: Some(i18n::tr("notify.title")), command: Some("account".to_owned()) },
        );
    }

    fn show_signed_out(&self) {
        self.set_status(i18n::tr("status.signedOut"));
    }

    fn show_unverified(&self) {
        self.set_status(i18n::tr("status.unverified"));
    }

    fn show_signed_in(&self, name: &str) {
        self.set_status(i18n::tr_with("status.signedIn", &[("name", name.to_owned())]));
    }

    /// Refreshes the account view from what is stored locally.
    fn render_account(&self, config: &Config) {
        let name = get(KEY_NAME);
        store(KEY_VIEW, &account_html(config, name.as_deref(), host::secret_is_set(api::COOKIE_SECRET)));
        host::refresh_view(VIEW_ACCOUNT);
    }

    /// Takes the cookie from the clipboard, for when the user copied it elsewhere.
    fn login_from_clipboard(&mut self) -> Result<Option<String>, Error> {
        let content = host::read_clipboard()?;
        let text = content.text.ok_or_else(|| Error::Failed(i18n::tr("login.clipboardEmpty")))?;
        self.sign_in_with(&text)
    }

    fn sign_in_with(&mut self, pasted: &str) -> Result<Option<String>, Error> {
        let config = Config::load();
        let cookie = api::cookie_from_paste(pasted).ok_or_else(|| Error::Failed(i18n::tr("login.empty")))?;
        if !api::has_session(&cookie) {
            return Err(Error::Failed(i18n::tr("login.noSession")));
        }
        host::secret_set(api::COOKIE_SECRET, &cookie)?;

        // The cookie belongs to one site only: ask both before giving up.
        let mut working = None;
        for site in [config.site, if config.site == config::Site::Cn { config::Site::Com } else { config::Site::Cn }] {
            let mut client = Self::client(&Config { site, ..config.clone() });
            client.learn_csrf_from_cookie(&cookie);
            if let Ok(status) = client.user_status() {
                if status.is_signed_in {
                    working = Some((site, status));
                    break;
                }
            }
        }
        match working {
            Some((site, status)) => {
                if site != config.site {
                    store("site", site.host());
                    let _ = storage::delete(KEY_LIST);
                    notify(NotificationLevel::Info, &i18n::tr_with("site.detected", &[("site", site.host().to_owned())]));
                }
                let config = Config { site, ..config };
                let mut client = Self::client(&config);
                client.learn_csrf_from_cookie(&cookie);
                let name = status.display_name();
                store(KEY_NAME, &name);
                self.show_signed_in(&name);
                // Paint the signed-in success state immediately. Do not block on
                // fetching the full problem catalog — that left the UI stuck on
                // "未登录" for the whole download.
                self.render_account(&config);
                let message = i18n::tr_with("login.ok", &[("name", name)]);
                notify(NotificationLevel::Info, &message);
                Ok(Some(message))
            }
            None => {
                let _ = host::secret_delete(api::COOKIE_SECRET);
                Err(Error::Failed(i18n::tr("login.expired")))
            }
        }
    }

    fn login(&mut self) -> Result<Option<String>, Error> {
        let site = Config::load().site.host().to_owned();
        let pasted = match host::input_multiline(&i18n::tr_with("login.prompt", &[("site", site)]), None)? {
            Some(value) => value,
            None => return Ok(None),
        };
        self.sign_in_with(&pasted)
    }

    /// Opens a problem: writes its file, shows the statement, focuses the editor.
    fn open(&mut self, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        let input = match arg.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => value.to_owned(),
            None => match host::input(&i18n::tr("open.prompt"), None)? {
                Some(value) => value,
                None => return Ok(None),
            },
        };
        let slug = if input.chars().all(|c| c.is_ascii_digit()) {
            let config = Config::load();
            let mut client = Self::client(&config);
            client
                .question_by_id(&input)?
                .map(|brief| brief.title_slug)
                .ok_or_else(|| Error::Failed(i18n::tr_with("open.notFoundId", &[("id", input.clone())])))?
        } else {
            config::slug_from_input(&input).ok_or_else(|| Error::Failed(i18n::tr("open.badInput")))?
        };
        self.open_slug(ctx, &slug)
    }

    fn open_slug(&mut self, ctx: &Invocation, slug: &str) -> Result<Option<String>, Error> {
        // Clicks / Activate / double-clicks used to stack: long wait, then a
        // modal notify for every queued open. One in-flight open at a time.
        if get(KEY_OPENING).as_deref() == Some(slug) {
            host::log(LogLevel::Info, &format!("open ignored duplicate {slug}"));
            return Ok(None);
        }
        store(KEY_OPENING, slug);
        let result = self.open_slug_inner(ctx, slug);
        let _ = storage::delete(KEY_OPENING);
        result
    }

    fn open_slug_inner(&mut self, ctx: &Invocation, slug: &str) -> Result<Option<String>, Error> {
        let config = Config::load();
        let project = ctx.project().ok_or_else(|| Error::Failed(i18n::tr("error.noProject")))?;
        let zh = content_zh();
        let lang_slug = get(&lang_key(slug)).unwrap_or_else(|| config.lang.clone());
        let relative = config.solution_path(slug, &lang_slug);
        let file_exists = project.exists(&relative).unwrap_or(false);

        // Re-opening a known problem should not wait on GraphQL again.
        if file_exists {
            if let (Some(title), Some(html), Some(_)) = (get(&title_key(slug)), get(&stmt_key(slug)), get(&qid_key(slug))) {
                if !html.contains(STMT_LOADING_MARK) {
                    store(KEY_LAST, slug);
                    let absolute = format!("{}/{}", project.root()?.trim_end_matches('/'), relative);
                    let _ = host::open_editor(&absolute, None);
                    publish_statement(&title, &render::rewrite_media_urls(&html, config.site));
                    return Ok(Some(title));
                }
            }
        }

        // Paint the editor + pane immediately, then fetch. Waiting on GraphQL
        // before open_editor left the UI on a spinner for 10s+.
        let loading_title = slug.to_owned();
        let loading_html = format!(
            "<p class=\"hint loading\" {STMT_LOADING_MARK}>{}</p>",
            escape(&i18n::tr("statement.loading"))
        );
        store(&title_key(slug), &loading_title);
        store(&stmt_key(slug), &loading_html);
        store(&lang_key(slug), &lang_slug);
        store(KEY_LAST, slug);

        if !file_exists {
            let comment = lang::header_comment(&lang_slug);
            project.write_file(&relative, &format!("{comment} {slug}\n\n"))?;
        }
        let absolute = format!("{}/{}", project.root()?.trim_end_matches('/'), relative);
        let _ = host::open_editor(&absolute, None);
        publish_statement(&loading_title, &loading_html);

        let task = host::begin_task(&i18n::tr("statement.loading"), true);
        let mut client = Self::client(&config).for_question();
        let question = match client.question(slug) {
            Ok(question) => question,
            Err(error) => {
                let message = error.to_string();
                let html = format!("<p class=\"hint\">{}</p>", escape(&message));
                let _ = storage::delete(&stmt_key(slug));
                let _ = storage::delete(&title_key(slug));
                publish_statement(&loading_title, &html);
                return Err(error);
            }
        };
        if task.is_cancelled() {
            return Err(Error::Cancelled);
        }

        let title = format!("{}. {}", question.question_frontend_id, question.display_title(zh));
        let html = render::statement_fragment(&question, config.site, zh);
        store(&qid_key(slug), &question.question_id);
        store(&input_key(slug), &question.sample_input());
        store(&title_key(slug), &title);
        store(&stmt_key(slug), &html);

        if !file_exists {
            // Title + full statement as comments, then lc-start/end around the starter
            // (same as JetBrains `buildQuestionComment` — readable while coding).
            let header = render::file_header(&question, config.site, &lang_slug, zh, true);
            let starter = render::default_code(&question, &lang_slug);
            let text = code::wrap(&header, &starter, lang::header_comment(&lang_slug));
            project.write_file(&relative, &text)?;
        }

        host::refresh_view(VIEW_ACCOUNT);
        publish_statement(&title, &html);
        Ok(Some(title))
    }

    /// Judges the open solution file and returns the verdict as HTML.
    fn judge_current(&mut self, ctx: &Invocation, kind: judge::Kind) -> Result<String, Error> {
        let config = Config::load();
        let (project, relative) = active_solution(ctx).ok_or_else(|| {
            if ctx.project().is_none() {
                Error::Failed(i18n::tr("error.noProject"))
            } else {
                Error::Failed(i18n::tr("error.noSolution"))
            }
        })?;
        let slug = slug_of_path(&relative)
            .or_else(|| get(KEY_LAST))
            .ok_or_else(|| Error::Failed(i18n::tr("error.noSolution")))?;
        let file_text = match project.document(&relative) {
            Ok(document) => document.text,
            Err(_) => project.read_file(&relative)?,
        };
        let code = code::typed_code(&file_text);
        if code.trim().is_empty() {
            return Err(Error::Failed(i18n::tr("error.emptyCode")));
        }
        let lang_slug = std::path::Path::new(&relative)
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(lang::by_ext)
            .map(|language| language.slug.to_owned())
            .unwrap_or_else(|| config.lang.clone());
        let question_id = match get(&qid_key(&slug)).filter(|id| !id.is_empty()) {
            Some(id) => id,
            None => {
                let question = Self::client(&config).question(&slug)?;
                store(&qid_key(&slug), &question.question_id);
                store(&input_key(&slug), &question.sample_input());
                question.question_id
            }
        };
        let testcase = config.testcase_path(&slug);
        let input = if project.exists(&testcase).unwrap_or(false) {
            project.read_file(&testcase)?
        } else {
            let sample = get(&input_key(&slug)).unwrap_or_default();
            if !sample.trim().is_empty() {
                let _ = project.write_file(&testcase, &format!("{}\n", sample.trim_end()));
            }
            sample
        };
        if kind == judge::Kind::Run && input.trim().is_empty() {
            return Err(Error::Failed(i18n::tr("error.noTestcase")));
        }

        let title = match kind {
            judge::Kind::Run => i18n::tr("action.run"),
            judge::Kind::Submit => i18n::tr("action.submit"),
        };
        let task = host::begin_task(&title, true);
        let mut client = Self::client(&config);
        let value = match kind {
            judge::Kind::Run => judge::run(&mut client, &slug, &question_id, &lang_slug, &code, &input, &task)?,
            judge::Kind::Submit => judge::submit(&mut client, &slug, &question_id, &lang_slug, &code, &task)?,
        };
        let local = render::LocalSource {
            path: relative.as_str(),
            line_offset: code::typed_code_line_offset(&file_text),
            core_lines: code::typed_code_line_count(&file_text),
        };
        let html = render::result_fragment_with(&value, kind, Some(input.trim()), Some(local));
        let line = judge::verdict(&value);
        host::log(LogLevel::Info, &format!("judge {kind:?} {slug}: {line}"));
        let mut detail = format!("{title} · {slug}: {line}");
        if let Some(error) = render::judge_error_summary(&value, Some(local)) {
            detail.push_str("\n\n");
            detail.push_str(&error);
        }
        if judge::is_accepted(&value) {
            popup_ok(&detail);
        } else {
            let key = if judge::status_code(&value) == Some(11) {
                "judge.wrongAnswer"
            } else if judge::status_code(&value) == Some(15) {
                "judge.runtimeError"
            } else if judge::status_code(&value) == Some(20) {
                "judge.compileError"
            } else {
                "judge.notPassed"
            };
            popup_err(&i18n::tr_with(key, &[("detail", detail)]));
        }
        console_write(&render::console_report_with(
            &value,
            kind,
            &slug,
            Some(input.trim()),
            Some(local),
        ));
        let _ = host::reveal_view(VIEW_CONSOLE);
        Ok(html)
    }

    /// Replies to the pane's buttons with a result or an error block.
    /// Returns `Err` so Find Action / editor.title also surface the failure.
    fn answer_pane(&mut self, ctx: &Invocation, kind: judge::Kind) -> Result<(), Error> {
        match self.judge_current(ctx, kind) {
            Ok(html) => {
                post_statement(serde_json::json!({ "tab": "problem", "result": html }));
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                popup_err(&message);
                console_write(&format!("error: {message}\n\n"));
                post_statement(serde_json::json!({ "tab": "problem", "error": escape(&message) }));
                Err(error)
            }
        }
    }

    /// Polls a previously unfinished judge result.
    fn refresh_pending(&mut self, ctx: &Invocation) {
        let Some(slug) = active_slug(ctx) else {
            post_statement(serde_json::json!({ "tab": "problem", "error": escape(&i18n::tr("error.noSolution")) }));
            return;
        };
        let Some(id) = judge::peek_pending(&slug) else {
            post_statement(serde_json::json!({
                "tab": "problem",
                "error": escape(&i18n::tr("error.judgeTimeout"))
            }));
            return;
        };
        let config = Config::load();
        let task = host::begin_task(&i18n::tr("action.refreshResult"), true);
        let mut client = Self::client(&config);
        let payload = match judge::refresh(&mut client, &slug, &id, &task) {
            Ok(value) => {
                if !judge::is_pending(&value) {
                    let _ = judge::take_pending(&slug);
                }
                let line = judge::verdict(&value);
                let detail = format!("{slug}: {line}");
                if judge::is_accepted(&value) {
                    popup_ok(&detail);
                } else {
                    let key = if judge::status_code(&value) == Some(11) {
                        "judge.wrongAnswer"
                    } else {
                        "judge.notPassed"
                    };
                    popup_err(&i18n::tr_with(key, &[("detail", detail)]));
                }
                console_write(&render::console_report(&value, judge::Kind::Submit, &slug, None));
                serde_json::json!({ "tab": "problem", "result": render::result_fragment(&value, judge::Kind::Submit, None) })
            }
            Err(error) => {
                let message = error.to_string();
                popup_err(&message);
                console_write(&format!("error: {message}\n\n"));
                serde_json::json!({ "tab": "problem", "error": escape(&message) })
            }
        };
        post_statement(payload);
    }

    /// Picks the language used for new solution files.
    fn pick_language(&mut self) -> Result<Option<String>, Error> {
        let items: Vec<PickItem> = lang::ALL.iter().map(|language| PickItem::new(language.slug, language.name)).collect();
        let picked = host::pick(&i18n::tr("action.language"), &items);
        host::log(LogLevel::Info, &format!("language pick: {:?}", picked.as_ref().map(|item| item.is_some())));
        let chosen = match picked? {
            Some(slug) => slug,
            None => return Ok(None),
        };
        store("lang", &chosen);
        // Drop the per-problem language cache so the new default applies.
        if let Ok(keys) = storage::keys("lang.") {
            for key in keys {
                let _ = storage::delete(&key);
            }
        }
        host::refresh_view(VIEW_ACCOUNT);
        notify(NotificationLevel::Info, &i18n::tr_with("lang.changed", &[("lang", chosen.clone())]));
        Ok(Some(chosen))
    }

    /// Auto (follow the IDE) or an explicit statement language.
    fn pick_content(&mut self) -> Result<Option<String>, Error> {
        let items = vec![
            PickItem::new("auto", &i18n::tr("content.auto")),
            PickItem::new("zh", &i18n::tr("content.zh")),
            PickItem::new("en", &i18n::tr("content.en")),
        ];
        let chosen = match host::pick(&i18n::tr("action.content"), &items)? {
            Some(value) => value,
            None => return Ok(None),
        };
        if chosen == "auto" {
            let _ = storage::delete("statement.lang");
        } else {
            store("statement.lang", &chosen);
        }
        // Cached statements are per language: drop them so the choice shows.
        clear_statement_cache();
        host::refresh_view(VIEW_ACCOUNT);
        Ok(Some(chosen))
    }

    /// Lets the user pick the site; the cached list belongs to one site only.
    fn pick_site(&mut self) -> Result<Option<String>, Error> {
        let current = Config::load().site;
        let items = vec![
            PickItem::new("leetcode.cn", "leetcode.cn"),
            PickItem::new("leetcode.com", "leetcode.com"),
        ];
        let picked = host::pick(&i18n::tr("action.site"), &items);
        host::log(LogLevel::Info, &format!("site pick: {:?}", picked.as_ref().map(|item| item.is_some())));
        let chosen = match picked? {
            Some(host_name) => host_name,
            None => return Ok(None),
        };
        if chosen != current.host() {
            let _ = storage::delete(KEY_LIST);
        }
        store("site", &chosen);
        host::refresh_view(VIEW_ACCOUNT);
        notify(NotificationLevel::Info, &i18n::tr_with("site.changed", &[("site", chosen.clone())]));
        Ok(Some(chosen))
    }

    /// Sends the solution list, or one article, to the pane.
    fn answer_solutions(&mut self, ctx: &Invocation, article: Option<&str>) {
        let Some(slug) = active_slug(ctx) else {
            post_statement(serde_json::json!({ "tab": "solutions", "html": escape(&i18n::tr("statement.noFile")) }));
            return;
        };
        let config = Config::load();
        let mut client = Self::client(&config);
        let result = match article {
            Some(article) => client.solution_article(article).map(|value| render::article_fragment(&value)),
            None => client.solutions(&slug).map(|value| render::solutions_fragment(&value)),
        };
        let html = match result {
            Ok(html) => html,
            Err(error) => {
                // Show the real failure (Cloudflare, GraphQL, decode, …). The old
                // "site has no solutions API" copy hid every error behind one lie.
                host::log(LogLevel::Warn, &format!("solutions {slug}: {error}"));
                let url = format!("{}/problems/{slug}/solutions/", config.site.base());
                format!(
                    "<p class=\"hint\">{}</p><p class=\"hint\">{}</p><p><a href=\"#\" data-open=\"{}\">{}</a></p>",
                    escape(&error.to_string()),
                    escape(&i18n::tr("solutions.openInBrowserHint")),
                    escape(&url),
                    escape(&i18n::tr("problem.openInBrowser"))
                )
            }
        };
        post_statement(serde_json::json!({ "tab": "solutions", "html": html, "article": article.is_some() }));
    }

    /// Sends the submission history, or one submission's detail, to the pane.
    fn answer_history(&mut self, ctx: &Invocation, submission_id: Option<&str>) {
        let Some(slug) = active_slug(ctx) else {
            post_statement(serde_json::json!({ "tab": "history", "html": escape(&i18n::tr("statement.noFile")) }));
            return;
        };
        let config = Config::load();
        let mut client = Self::client(&config);
        let payload = match submission_id {
            Some(id) => match client.submission_detail(id) {
                Ok(detail) => serde_json::json!({
                    "tab": "history",
                    "html": render::history_detail_fragment(&detail, id),
                    "detail": true
                }),
                Err(error) => {
                    host::log(LogLevel::Warn, &format!("submission {id}: {error}"));
                    serde_json::json!({
                        "tab": "history",
                        "html": format!("<p class=\"hint\">{}</p>", escape(&error.to_string())),
                        "detail": true
                    })
                }
            },
            None => match client.submissions(&slug) {
                Ok(list) => serde_json::json!({
                    "tab": "history",
                    "html": render::history_fragment(&list),
                    "detail": false
                }),
                Err(error) => {
                    host::log(LogLevel::Warn, &format!("history {slug}: {error}"));
                    serde_json::json!({
                        "tab": "history",
                        "html": format!(
                            "<p class=\"hint\">{}</p><p class=\"hint\">{}</p>",
                            escape(&i18n::tr("history.unavailable")),
                            escape(&error.to_string())
                        ),
                        "detail": false
                    })
                }
            },
        };
        post_statement(payload);
    }

    /// Replaces the open solution file with a past submission's code.
    fn apply_submission(&mut self, ctx: &Invocation, id: &str) {
        let Some((project, relative)) = active_solution(ctx) else {
            notify(NotificationLevel::Warning, &i18n::tr("error.noSolution"));
            return;
        };
        if !host::confirm(&i18n::tr("notify.title"), &i18n::tr("history.applyConfirm")).unwrap_or(false) {
            return;
        }
        let config = Config::load();
        let mut client = Self::client(&config);
        match client.submission_detail(id) {
            Ok(detail) => {
                let Some(code) = detail.code.filter(|code| !code.trim().is_empty()) else {
                    notify(NotificationLevel::Warning, &i18n::tr("history.noCode"));
                    return;
                };
                let comment = std::path::Path::new(&relative)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .and_then(lang::by_ext)
                    .map(|language| language.comment)
                    .unwrap_or("//");
                let current = project.read_file(&relative).unwrap_or_default();
                let next = code::replace_core(&current, &code, comment);
                if let Err(error) = project.write_file(&relative, &next) {
                    notify(NotificationLevel::Error, &error.to_string());
                    return;
                }
                notify(NotificationLevel::Info, &i18n::tr("history.applied"));
            }
            Err(error) => notify(NotificationLevel::Error, &error.to_string()),
        }
    }

    /// Edit / reset testcases — same flow as the JetBrains `TestCaseDialog`.
    fn open_testcase(&mut self, ctx: &Invocation) -> Result<Option<String>, Error> {
        let config = Config::load();
        let (project, relative) = active_solution(ctx).ok_or_else(|| Error::Failed(i18n::tr("error.noSolution")))?;
        let slug = slug_of_path(&relative).ok_or_else(|| Error::Failed(i18n::tr("error.noSolution")))?;
        let path = config.testcase_path(&slug);
        let mut defaults = get(&input_key(&slug)).unwrap_or_default();
        if defaults.trim().is_empty() {
            let question = Self::client(&config).for_question().question(&slug)?;
            defaults = question.sample_input();
            store(&input_key(&slug), &defaults);
            store(&qid_key(&slug), &question.question_id);
        }
        if !project.exists(&path).unwrap_or(false) {
            project.write_file(&path, &format!("{}\n", defaults.trim_end()))?;
        }
        let current = project.read_file(&path).unwrap_or_else(|_| defaults.clone());

        let choice = host::pick(
            &i18n::tr("action.testcase"),
            &[
                PickItem::new("edit", &i18n::tr("testcase.edit")),
                PickItem::new("reset", &i18n::tr("testcase.reset")),
                PickItem::new("file", &i18n::tr("testcase.openFile")),
            ],
        )?;
        match choice.as_deref() {
            Some("edit") => {
                let edited = host::input_multiline(&i18n::tr("testcase.prompt"), Some(current.trim_end()))?;
                let Some(edited) = edited else {
                    return Ok(None);
                };
                project.write_file(&path, &format!("{}\n", edited.trim_end()))?;
                notify(NotificationLevel::Info, &i18n::tr("testcase.saved"));
                Ok(Some(path))
            }
            Some("reset") => {
                project.write_file(&path, &format!("{}\n", defaults.trim_end()))?;
                notify(NotificationLevel::Info, &i18n::tr("testcase.resetDone"));
                Ok(Some(path))
            }
            Some("file") => {
                let absolute = format!("{}/{}", project.root()?.trim_end_matches('/'), path);
                let _ = host::open_editor(&absolute, None);
                Ok(Some(path))
            }
            _ => Ok(None),
        }
    }

    /// Replace the open solution's marked core with LeetCode's official starter
    /// (same place as Run / Submit: coding toolbar + console).
    fn reset_default_code(&mut self, ctx: &Invocation) -> Result<Option<String>, Error> {
        let config = Config::load();
        let (project, relative) = active_solution(ctx).ok_or_else(|| Error::Failed(i18n::tr("error.noSolution")))?;
        let slug = slug_of_path(&relative).ok_or_else(|| Error::Failed(i18n::tr("error.noSolution")))?;
        let lang_slug = std::path::Path::new(&relative)
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(lang::by_ext)
            .map(|language| language.slug.to_owned())
            .unwrap_or_else(|| config.lang.clone());
        if !host::confirm(&i18n::tr("notify.title"), &i18n::tr("resetCode.confirm")).unwrap_or(false) {
            return Ok(None);
        }
        let task = host::begin_task(&i18n::tr("action.resetCode"), true);
        let question = Self::client(&config).for_question().question(&slug)?;
        if task.is_cancelled() {
            return Err(Error::Cancelled);
        }
        store(&qid_key(&slug), &question.question_id);
        store(&input_key(&slug), &question.sample_input());
        let starter = question.snippet(&lang_slug).map(str::to_owned);
        let Some(starter) = starter.filter(|code| !code.trim().is_empty()) else {
            return Err(Error::Failed(i18n::tr("resetCode.missing")));
        };
        let comment = lang::header_comment(&lang_slug);
        let current = match project.document(&relative) {
            Ok(document) => document.text,
            Err(_) => project.read_file(&relative)?,
        };
        let next = code::replace_core(&current, &starter, comment);
        project.write_file(&relative, &next)?;
        let message = i18n::tr("resetCode.done");
        notify(NotificationLevel::Info, &message);
        Ok(Some(message))
    }

    /// The statement for a problem, fetched and cached the first time a file is opened.
    fn load_statement(&mut self, slug: &str) -> Result<(String, String), Error> {
        let config = Config::load();
        if let (Some(title), Some(html)) = (get(&title_key(slug)), get(&stmt_key(slug))) {
            // Another open is already fetching this slug — do not start a second GraphQL.
            if html.contains(STMT_LOADING_MARK) {
                return Ok((title, html));
            }
            return Ok((title, render::rewrite_media_urls(&html, config.site)));
        }
        if get(KEY_OPENING).as_deref() == Some(slug) {
            let title = slug.to_owned();
            let html = format!(
                "<p class=\"hint loading\" {STMT_LOADING_MARK}>{}</p>",
                escape(&i18n::tr("statement.loading"))
            );
            return Ok((title, html));
        }
        let mut client = Self::client(&config).for_question();
        let question = client.question(slug)?;
        let zh = content_zh();
        let title = format!("{}. {}", question.question_frontend_id, question.display_title(zh));
        let html = render::statement_fragment(&question, config.site, zh);
        store(&title_key(slug), &title);
        store(&stmt_key(slug), &html);
        store(&qid_key(slug), &question.question_id);
        store(&input_key(slug), &question.sample_input());
        Ok((title, html))
    }

    /// Starts a cooperative catalog fetch: first page paints immediately; more
    /// pages continue via `list-fetch-continue` view messages so other actions
    /// can run between pages.
    fn refresh_list(&mut self, keyword: Option<&str>) -> Result<Option<String>, Error> {
        let _ = storage::delete(KEY_QUERY);
        reset_list_visible();
        clear_list_fetch();
        store_list_data(&[]);
        invalidate_list_rows();
        nav_push("list");
        self.fetch_list_page(keyword, 0, next_list_fetch_token())
    }

    /// One GraphQL page (100 problems). Schedules the next page through the
    /// account webview when more remain.
    fn fetch_list_page(&mut self, keyword: Option<&str>, skip: u32, token: u64) -> Result<Option<String>, Error> {
        let task = host::begin_task(&i18n::tr("list.loading"), true);
        if task.is_cancelled() {
            clear_list_fetch();
            return Err(Error::Cancelled);
        }
        let config = Config::load();
        let mut client = Self::client(&config);
        let (page, has_more, page_total) = client.questions(keyword, skip, LIST_PAGE)?;
        if task.is_cancelled() {
            clear_list_fetch();
            return Err(Error::Cancelled);
        }
        let page_len = page.len();
        let empty = page_len == 0;
        let mut all = if skip == 0 { Vec::new() } else { cached_list() };
        all.extend(page);
        let total = if page_total > 0 { page_total } else { all.len() as u64 };
        let done = !has_more || empty || all.len() as u64 >= total || page_len < LIST_PAGE as usize;
        paint_list(&all);
        if done {
            clear_list_fetch();
            Ok(Some(i18n::tr_with(
                "list.count",
                &[("shown", format!("{} / {total}", all.len()))],
            )))
        } else {
            store_list_fetch(&ListFetch {
                skip: skip.saturating_add(LIST_PAGE),
                total,
                token,
            });
            // Re-render so `data-fetch="list"` schedules the next tick.
            host::refresh_view(VIEW_ACCOUNT);
            Ok(Some(i18n::tr_with(
                "list.loadingProgress",
                &[("shown", all.len().to_string()), ("total", total.to_string())],
            )))
        }
    }

    fn continue_list_fetch(&mut self) -> Result<(), Error> {
        let Some(state) = list_fetch_state() else {
            return Ok(());
        };
        // A newer refresh invalidated this continuation.
        if get("list.fetch.token").and_then(|v| v.parse().ok()) != Some(state.token) {
            clear_list_fetch();
            return Ok(());
        }
        let _ = self.fetch_list_page(None, state.skip, state.token)?;
        Ok(())
    }

    fn continue_calendar_fetch(&mut self) -> Result<(), Error> {
        if get(KEY_CAL_FETCH).as_deref() != Some("1") {
            return Ok(());
        }
        let _ = storage::delete(KEY_CAL_FETCH);
        let (ty, tm, _) = today_ymd();
        let year = get(KEY_CAL_YEAR).and_then(|v| v.parse().ok()).unwrap_or(ty);
        let month = get(KEY_CAL_MONTH).and_then(|v| v.parse().ok()).unwrap_or(tm);
        // KEY_CAL_FETCH is only set when the cache is missing today — always refetch.
        let _ = load_month_challenges_opts(year, month, true)?;
        host::refresh_view(VIEW_ACCOUNT);
        Ok(())
    }

    fn search(&mut self) -> Result<Option<String>, Error> {
        let keyword = match host::input(&i18n::tr("list.searchPrompt"), list_query().as_deref())? {
            Some(value) if !value.trim().is_empty() => value,
            Some(_) => {
                let _ = storage::delete(KEY_QUERY);
                invalidate_list_rows();
                nav_push("list");
                host::refresh_view(VIEW_ACCOUNT);
                return Ok(Some(i18n::tr("action.clearSearch")));
            }
            None => return Ok(None),
        };
        let needle = keyword.trim().to_owned();
        if cached_list().is_empty() {
            // Need a catalog first; fetch the full list, then filter locally.
            self.refresh_list(None)?;
        }
        store(KEY_QUERY, &needle);
        reset_list_visible();
        invalidate_list_rows();
        nav_push("list");
        host::refresh_view(VIEW_ACCOUNT);
        let shown = display_list().len();
        Ok(Some(i18n::tr_with(
            "list.filtered",
            &[("shown", shown.to_string()), ("query", needle)],
        )))
    }

    fn clear_search(&mut self) -> Result<Option<String>, Error> {
        let _ = storage::delete(KEY_QUERY);
        reset_list_visible();
        invalidate_list_rows();
        nav_push("list");
        host::refresh_view(VIEW_ACCOUNT);
        Ok(Some(i18n::tr("action.clearSearch")))
    }

    fn sign_out(&mut self) -> Result<Option<String>, Error> {
        let _ = host::secret_delete(api::COOKIE_SECRET);
        let _ = storage::delete(KEY_NAME);
        self.show_signed_out();
        self.render_account(&Config::load());
        Ok(Some(i18n::tr("signOut.done")))
    }

    fn account(&mut self) -> Result<Option<String>, Error> {
        let config = Config::load();
        // Force the account card even when a problem list is cached — otherwise
        // the button appears to do nothing because render keeps showing the list.
        nav_push("account");
        if !host::secret_is_set(api::COOKIE_SECRET) {
            self.show_signed_out();
            self.render_account(&config);
            host::reveal_view(VIEW_ACCOUNT)?;
            let message = i18n::tr("account.signedOut");
            notify(NotificationLevel::Info, &message);
            return Ok(Some(message));
        }
        let status = Self::client(&config).user_status()?;
        if !status.is_signed_in {
            let _ = host::secret_delete(api::COOKIE_SECRET);
            let _ = storage::delete(KEY_NAME);
            self.show_signed_out();
            self.render_account(&config);
            host::reveal_view(VIEW_ACCOUNT)?;
            return Err(Error::Failed(i18n::tr("login.expired")));
        }
        let name = status.display_name();
        store(KEY_NAME, &name);
        self.show_signed_in(&name);
        let _ = self.refresh_today_badge();
        self.render_account(&config);
        host::reveal_view(VIEW_ACCOUNT)?;
        let message = i18n::tr_with(
            "account.statusDetail",
            &[("name", name.clone()), ("site", config.site.host().to_owned())],
        );
        notify(NotificationLevel::Info, &message);
        Ok(Some(message))
    }

    /// Cache today's challenge slug / done flag for the flame button.
    fn refresh_today_badge(&mut self) -> Result<(), Error> {
        let config = Config::load();
        if !host::secret_is_set(api::COOKIE_SECRET) {
            let _ = storage::delete(KEY_TODAY_SLUG);
            let _ = storage::delete(KEY_TODAY_DONE);
            return Ok(());
        }
        match Self::client(&config).quick().question_of_today() {
            Ok(today) => {
                if let Some(slug) = today.question.as_ref().and_then(|q| q.title_slug.clone()) {
                    store(KEY_TODAY_SLUG, &slug);
                }
                store(KEY_TODAY_DONE, if today.is_finished() { "1" } else { "0" });
            }
            Err(error) => {
                host::log(LogLevel::Warn, &format!("today badge: {error}"));
            }
        }
        Ok(())
    }

    /// Apply a panel from history without network I/O (keeps home/back snappy).
    fn apply_panel(&mut self, panel: &str) -> Result<(), Error> {
        store(KEY_PANEL, panel);
        if panel == "list" && cached_list().is_empty() {
            let _ = self.refresh_list(None)?;
            return Ok(());
        }
        host::refresh_view(VIEW_ACCOUNT);
        Ok(())
    }

    /// Leave account / calendar and show the problem list (home).
    fn show_home(&mut self) -> Result<(), Error> {
        nav_push("list");
        self.apply_panel("list")
    }

    fn nav_back(&mut self) -> Result<(), Error> {
        let stack = nav_stack();
        let index = nav_index();
        if index == 0 {
            return Ok(());
        }
        let next = index - 1;
        store_nav(&stack, next);
        self.apply_panel(&stack[next])
    }

    fn nav_forward(&mut self) -> Result<(), Error> {
        let stack = nav_stack();
        let index = nav_index();
        if index + 1 >= stack.len() {
            return Ok(());
        }
        let next = index + 1;
        store_nav(&stack, next);
        self.apply_panel(&stack[next])
    }

    /// Same as the JB flame button: refresh streak state, then open today's problem.
    fn open_today(&mut self, ctx: &Invocation) -> Result<Option<String>, Error> {
        let task = host::begin_task(&i18n::tr("today.loading"), true);
        // Overnight sessions can keep yesterday's solved flame — refresh first.
        let _ = self.refresh_today_badge();
        if task.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let slug = match get(KEY_TODAY_SLUG).filter(|s| !s.is_empty()) {
            Some(slug) => slug,
            None => {
                let config = Config::load();
                let today = Self::client(&config).quick().question_of_today().map_err(|error| {
                    host::log(LogLevel::Warn, &format!("today open: {error}"));
                    error
                })?;
                let slug = today
                    .question
                    .as_ref()
                    .and_then(|q| q.title_slug.clone())
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| Error::Failed(i18n::tr("today.missing")))?;
                store(KEY_TODAY_SLUG, &slug);
                store(KEY_TODAY_DONE, if today.is_finished() { "1" } else { "0" });
                slug
            }
        };
        if task.is_cancelled() {
            return Err(Error::Cancelled);
        }
        // Side panel: show the month view. Open the problem first so a slow
        // calendar fetch cannot make the flame feel dead (JB opens the file).
        let (y, m, d) = today_ymd();
        let selected = format!("{y}-{m:02}-{d:02}");
        store(KEY_CAL_YEAR, &y.to_string());
        store(KEY_CAL_MONTH, &m.to_string());
        store(KEY_CAL_SELECTED, &selected);
        nav_push("calendar");
        host::refresh_view(VIEW_ACCOUNT);
        let opened = self.open_slug(ctx, &slug)?;
        // Force-refresh the current month so overnight / mid-month cache cannot hide today.
        if let Ok(challenges) = load_month_challenges_opts(y, m, true) {
            if let Some(today) = challenges.iter().find(|c| c.date == selected) {
                if let Some(s) = today.question.as_ref().and_then(|q| q.title_slug.clone()) {
                    store(KEY_TODAY_SLUG, &s);
                }
                store(KEY_TODAY_DONE, if today.is_finished() { "1" } else { "0" });
            }
            host::refresh_view(VIEW_ACCOUNT);
        }
        Ok(opened.or_else(|| Some(i18n::tr("action.today"))))
    }

    fn calendar_nav(&mut self, action: &str) -> Result<(), Error> {
        let (ty, tm, td) = today_ymd();
        let mut year = get(KEY_CAL_YEAR).and_then(|v| v.parse().ok()).unwrap_or(ty);
        let mut month = get(KEY_CAL_MONTH).and_then(|v| v.parse().ok()).unwrap_or(tm);
        let mut selected = get(KEY_CAL_SELECTED).unwrap_or_else(|| format!("{ty}-{tm:02}-{td:02}"));
        match action {
            "prev" => {
                let shifted = shift_month(year, month, -1);
                year = shifted.0;
                month = shifted.1;
                selected = format!("{year}-{month:02}-01");
            }
            "next" => {
                let shifted = shift_month(year, month, 1);
                year = shifted.0;
                month = shifted.1;
                selected = format!("{year}-{month:02}-01");
            }
            "today" => {
                year = ty;
                month = tm;
                selected = format!("{ty}-{tm:02}-{td:02}");
            }
            _ => {}
        }
        store(KEY_CAL_YEAR, &year.to_string());
        store(KEY_CAL_MONTH, &month.to_string());
        store(KEY_CAL_SELECTED, &selected);
        store(KEY_PANEL, "calendar");
        // Jumping to "今" must refetch — mid-month cache often stops at an older day.
        let force = action == "today";
        let _ = load_month_challenges_opts(year, month, force)?;
        host::refresh_view(VIEW_ACCOUNT);
        Ok(())
    }

    fn calendar_select_day(&mut self, date: &str) -> Result<(), Error> {
        store(KEY_CAL_SELECTED, date);
        store(KEY_PANEL, "calendar");
        if let Some((y, rest)) = date.split_once('-') {
            if let Some((m, _)) = rest.split_once('-') {
                if let (Ok(year), Ok(month)) = (y.parse::<i32>(), m.parse::<u32>()) {
                    store(KEY_CAL_YEAR, &year.to_string());
                    store(KEY_CAL_MONTH, &month.to_string());
                    let _ = load_month_challenges(year, month)?;
                }
            }
        }
        host::refresh_view(VIEW_ACCOUNT);
        Ok(())
    }
}

impl UserStatus {
    fn display_name(&self) -> String {
        self.real_name
            .clone()
            .or_else(|| self.username.clone())
            .or_else(|| self.user_slug.clone())
            .unwrap_or_else(|| "?".to_owned())
    }
}

impl Plugin for Runner {
    fn activate(&mut self, _ctx: &openidea_plugin::Context) -> Result<(), Error> {
        host::log(LogLevel::Info, "activated");
        let seeded = apply_system_defaults();
        let config = Config::load();
        if seeded {
            host::log(
                LogLevel::Info,
                &format!(
                    "defaults: site={} lang={} content={:?}",
                    config.site.host(),
                    config.lang,
                    get("statement.lang")
                ),
            );
        }
        host::log(LogLevel::Info, &format!("state: cookie={} name={:?} site={}", host::secret_is_set(api::COOKIE_SECRET), get(KEY_NAME), config.site.host()));
        if !host::secret_is_set(api::COOKIE_SECRET) {
            let _ = storage::delete(KEY_NAME);
            self.show_signed_out();
            self.render_account(&config);
            return Ok(());
        }
        // The cookie survives rebuilds; the cached name may not. Ask the site
        // once so the panel tells the truth right after an upgrade.
        match Self::client(&config).quick().user_status() {
            Ok(status) if status.is_signed_in => {
                let name = status.display_name();
                store(KEY_NAME, &name);
                self.show_signed_in(&name);
            }
            Ok(_) => {
                let _ = host::secret_delete(api::COOKIE_SECRET);
                let _ = storage::delete(KEY_NAME);
                self.show_signed_out();
            }
            Err(_) => self.show_unverified(),
        }
        let _ = self.refresh_today_badge();
        self.render_account(&config);
        Ok(())
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "open" => self.open(ctx, arg),
            "run" => {
                self.answer_pane(ctx, judge::Kind::Run)?;
                Ok(None)
            }
            "submit" => {
                self.answer_pane(ctx, judge::Kind::Submit)?;
                Ok(None)
            }
            "testcase" => self.open_testcase(ctx),
            "reset-code" => self.reset_default_code(ctx),
            "clear-console" => {
                let _ = storage::delete(KEY_CONSOLE);
                host::refresh_view(VIEW_CONSOLE);
                Ok(Some(i18n::tr("action.clearConsole")))
            }
            "show-list" => {
                host::reveal_view(VIEW_ACCOUNT)?;
                Ok(None)
            }
            "list" => {
                nav_push("list");
                invalidate_list_rows();
                self.refresh_list(None)
            }
            "today" | "today-done" => self.open_today(ctx),
            "pick-language" => self.pick_language(),
            "pick-site" => self.pick_site(),
            "pick-content" => self.pick_content(),
            "search" => self.search(),
            "login" => self.login(),
            "sign-in-clipboard" => self.login_from_clipboard(),
            "sign-out" => self.sign_out(),
            "account" => self.account(),
            other => Err(Error::Invalid(format!("unknown command {other}"))),
        }
    }
}

impl Views for Runner {
    fn render(&mut self, view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        host::log(LogLevel::Info, &format!("render {view}"));
        let config = Config::load();
        match view {
            VIEW_ACCOUNT => {
                let filtered = display_list();
                let total_filtered = filtered.len();
                let visible_n = list_visible().min(total_filtered);
                let problems: Vec<Brief> = filtered.into_iter().take(visible_n).collect();
                let signed_in = host::secret_is_set(api::COOKIE_SECRET);
                let filtering = any_list_filter();
                let content = match get("statement.lang").as_deref() {
                    Some("zh") => i18n::tr("content.zh"),
                    Some("en") => i18n::tr("content.en"),
                    _ => i18n::tr("content.auto"),
                };
                let status = if let Some(query) = list_query() {
                    i18n::tr_with(
                        "list.filtered",
                        &[("shown", total_filtered.to_string()), ("query", query)],
                    )
                } else if filtering {
                    i18n::tr_with("list.count", &[("shown", total_filtered.to_string())])
                } else {
                    format!(
                        "{} · {} · {content} · {}",
                        config.site.host(),
                        config.lang,
                        i18n::tr_with("list.count", &[("shown", total_filtered.to_string())])
                    )
                };
                let panel = current_panel();
                let show_calendar = signed_in && panel == "calendar";
                let show_account = !signed_in
                    || panel == "account"
                    || (!show_calendar && total_filtered == 0 && !filtering && cached_list().is_empty());
                let body = if show_calendar {
                    let (ty, tm, td) = today_ymd();
                    let year = get(KEY_CAL_YEAR).and_then(|v| v.parse().ok()).unwrap_or(ty);
                    let month = get(KEY_CAL_MONTH).and_then(|v| v.parse().ok()).unwrap_or(tm);
                    let selected = get(KEY_CAL_SELECTED).unwrap_or_else(|| format!("{ty}-{tm:02}-{td:02}"));
                    // Never block render on GraphQL — paint cache, kick a background refetch if stale.
                    let challenges = cached_month_challenges(year, month);
                    if month_cache_missing_today(year, month, &challenges) {
                        store(KEY_CAL_FETCH, "1");
                    }
                    Body::Html(calendar_html(year, month, &selected, &challenges, content_zh()))
                } else if signed_in && !show_account {
                    let banner = if let Some(fetch) = list_fetch_state() {
                        Some(i18n::tr_with(
                            "list.loadingProgress",
                            &[
                                ("shown", cached_list().len().to_string()),
                                ("total", fetch.total.to_string()),
                            ],
                        ))
                    } else if filtering {
                        Some(status.clone())
                    } else {
                        None
                    };
                    Body::Html(problems_html(
                        &problems,
                        content_zh(),
                        banner.as_deref(),
                        total_filtered,
                    ))
                } else {
                    Body::Html(account_html(&config, get(KEY_NAME).as_deref(), signed_in))
                };
                // Daily icons come from package SVGs (copied from leetcode-runner), registered via
                // contributes.commands and addressed as ext:pluginIcon/… hashes OpenIDEA assigns.
                let mut view = View::new(body).button(Button::new("open", &i18n::tr("action.open")).icon("plus"));
                if signed_in {
                    let today_icon = if get(KEY_TODAY_DONE).as_deref() == Some("1") {
                        ICON_TODAY_DONE
                    } else {
                        ICON_TODAY
                    };
                    view = view
                        .button(Button::new("today", &i18n::tr("action.today")).icon(today_icon))
                        .button(Button::new("list", &i18n::tr("action.refresh")).icon("refresh"))
                        .button(Button::new("search", &i18n::tr("action.search")).icon("search"));
                    if filtering {
                        view = view.button(Button::new("clear-search", &i18n::tr("action.clearSearch")).icon("close"));
                    }
                    view = view
                        .button(Button::new("pick-language", &i18n::tr("action.language")).icon("file-code"))
                        .button(Button::new("pick-content", &i18n::tr("action.content")).icon("file-md"))
                        .button(Button::new("pick-site", &i18n::tr("action.site")).icon("web"))
                        .button(Button::new("reset-prefs", &i18n::tr("action.resetPrefs")).icon("revert"))
                        .button(Button::new("account-status", &i18n::tr("action.accountStatus")).icon("profile"))
                        .button(Button::new("sign-out", &i18n::tr("action.signOut")).icon("close"));
                } else {
                    view = view
                        .button(Button::new("sign-in", &i18n::tr("action.signIn")).icon("profile"))
                        .button(Button::new("sign-in-clipboard", &i18n::tr("action.signInClipboard")).icon("paste"))
                        .button(Button::new("pick-site", &i18n::tr("action.site")).icon("web"))
                        .button(Button::new("reset-prefs", &i18n::tr("action.resetPrefs")).icon("revert"));
                }
                Ok(view.status(&status))
            }
            VIEW_CONSOLE => {
                let text = get(KEY_CONSOLE).unwrap_or_default();
                let clear = escape(&i18n::tr("action.clearConsole"));
                let inner = if text.is_empty() {
                    format!("<p class=\"hint\">{}</p>", escape(&i18n::tr("console.empty")))
                } else {
                    format!("<pre>{}</pre><div id=\"console-end\"></div>", escape(&text))
                };
                let body = Body::Html(format!(
                    "<!doctype html><html><head><meta charset=\"utf-8\"><style>{}</style></head>\
                     <body data-clear=\"{}\">{inner}<script>{}</script></body></html>",
                    CONSOLE_CSS, clear, CONSOLE_JS
                ));
                Ok(View::new(body)
                    .button(Button::new("run", &i18n::tr("action.run")).icon("run"))
                    .button(Button::new("submit", &i18n::tr("action.submit")).icon("upload"))
                    .button(Button::new("testcase", &i18n::tr("action.testcase")).icon("file-code"))
                    .button(Button::new("reset-code", &i18n::tr("action.resetCode")).icon("revert"))
                    .button(Button::new("clear", &i18n::tr("action.clear"))))
            }
            _ => Ok(View::message("")),
        }
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view == "statement" {
            if let ViewEvent::Message(message) = event {
                host::log(LogLevel::Info, &format!("pane message: {message}"));
                match message.as_str() {
                    "run" => {
                        let _ = self.answer_pane(ctx, judge::Kind::Run);
                        return Ok(());
                    }
                    "submit" => {
                        let _ = self.answer_pane(ctx, judge::Kind::Submit);
                        return Ok(());
                    }
                    "testcase" => {
                        if let Err(error) = self.open_testcase(ctx) {
                            let message = error.to_string();
                            notify(NotificationLevel::Error, &message);
                            console_write(&format!("error: {message}\n\n"));
                            post_statement(serde_json::json!({ "tab": "problem", "error": escape(&message) }));
                        }
                        return Ok(());
                    }
                    "reset-code" => {
                        if let Err(error) = self.reset_default_code(ctx) {
                            let message = error.to_string();
                            notify(NotificationLevel::Error, &message);
                            console_write(&format!("error: {message}\n\n"));
                        }
                        return Ok(());
                    }
                    "refresh-result" => {
                        self.refresh_pending(ctx);
                        return Ok(());
                    }
                    "solutions" => {
                        self.answer_solutions(ctx, None);
                        return Ok(());
                    }
                    "history" => {
                        self.answer_history(ctx, None);
                        return Ok(());
                    }
                    other if other.starts_with("open:") => {
                        let _ = host::open_url(&other["open:".len()..]);
                        return Ok(());
                    }
                    other if other.starts_with("solution:") => {
                        self.answer_solutions(ctx, Some(&other["solution:".len()..]));
                        return Ok(());
                    }
                    other if other.starts_with("submission:") => {
                        self.answer_history(ctx, Some(&other["submission:".len()..]));
                        return Ok(());
                    }
                    other if other.starts_with("apply:") => {
                        self.apply_submission(ctx, &other["apply:".len()..]);
                        return Ok(());
                    }
                    _ => {}
                }
                let slug = active_slug(ctx);
                host::log(LogLevel::Info, &format!("statement asked, slug={slug:?}"));
                match slug {
                    Some(slug) => match self.load_statement(&slug) {
                        Ok((title, html)) => {
                            publish_statement(&title, &html);
                            if judge::peek_pending(&slug).is_some() {
                                post_statement(serde_json::json!({
                                    "tab": "problem",
                                    "result": render::result_fragment(
                                        &serde_json::json!({
                                            "pending": true,
                                            "status_msg": i18n::tr("result.pending"),
                                        }),
                                        judge::Kind::Submit,
                                        None,
                                    ),
                                }));
                            }
                        }
                        Err(error) => {
                            host::log(LogLevel::Warn, &format!("statement for {slug}: {error}"));
                            post_statement(serde_json::json!({
                                "tab": "problem",
                                "title": slug,
                                "html": escape(&error.to_string())
                            }));
                        }
                    },
                    None => post_statement(serde_json::json!({
                        "tab": "problem",
                        "title": "",
                        "html": format!("<p class=\"hint\">{}</p>", escape(&i18n::tr("statement.noFile")))
                    })),
                }
            }
            return Ok(());
        }
        if view == VIEW_CONSOLE {
            if let ViewEvent::Message(message) = &event {
                if message == "clear" {
                    let _ = storage::delete(KEY_CONSOLE);
                    host::refresh_view(VIEW_CONSOLE);
                    return Ok(());
                }
            }
        }
        if view == VIEW_ACCOUNT {
            if let ViewEvent::Message(message) = &event {
                if let Some(slug) = message.strip_prefix("open-problem:") {
                    store(KEY_PANEL, "list");
                    self.open_slug(ctx, slug)?;
                    host::refresh_view(VIEW_ACCOUNT);
                    return Ok(());
                }
                match message.as_str() {
                    "nav:home" => {
                        self.show_home()?;
                        return Ok(());
                    }
                    "nav:back" => {
                        self.nav_back()?;
                        return Ok(());
                    }
                    "nav:forward" => {
                        self.nav_forward()?;
                        return Ok(());
                    }
                    _ => {}
                }
                if let Some(action) = message.strip_prefix("calendar:") {
                    self.calendar_nav(action)?;
                    return Ok(());
                }
                if let Some(date) = message.strip_prefix("calendar-day:") {
                    self.calendar_select_day(date)?;
                    return Ok(());
                }
                if apply_list_filter_message(message)? {
                    return Ok(());
                }
                if message == "list-more" {
                    let next = list_visible().saturating_add(LIST_CHUNK);
                    store(KEY_LIST_VISIBLE, &next.to_string());
                    invalidate_list_rows();
                    host::refresh_view(VIEW_ACCOUNT);
                    return Ok(());
                }
                if message == "list-fetch-continue" {
                    self.continue_list_fetch()?;
                    return Ok(());
                }
                if message == "calendar-fetch" {
                    self.continue_calendar_fetch()?;
                    return Ok(());
                }
            }
            // List rows already open via `open-problem:` from ACCOUNT_JS.
            // Ignoring Activate avoids a second queued open (and another dialog).
            if let ViewEvent::Activate(_) = &event {
                return Ok(());
            }
            // Only the list's own buttons are handled here; everything else
            // falls through to the shared match below.
            if let ViewEvent::Button(id) = &event {
                match id.as_str() {
                    "list" => {
                        nav_push("list");
                        invalidate_list_rows();
                        self.refresh_list(None)?;
                        host::refresh_view(VIEW_ACCOUNT);
                        return Ok(());
                    }
                    "today" => {
                        self.open_today(ctx)?;
                        return Ok(());
                    }
                    "search" => {
                        self.search()?;
                        return Ok(());
                    }
                    "clear-search" => {
                        self.clear_search()?;
                        return Ok(());
                    }
                    "open" => {
                        nav_push("list");
                        self.open(ctx, None)?;
                        host::refresh_view(VIEW_ACCOUNT);
                        return Ok(());
                    }
                    "reset-prefs" => {
                        if host::confirm(&i18n::tr("notify.title"), &i18n::tr("prefs.clearConfirm")).unwrap_or(false) {
                            clear_system_prefs();
                            host::refresh_view(VIEW_ACCOUNT);
                        }
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }
        let ViewEvent::Button(id) = event else { return Ok(()) };
        match (view, id.as_str()) {
            (VIEW_ACCOUNT, "sign-in") => {
                self.login()?;
                return Ok(());
            }
            (VIEW_ACCOUNT, "sign-in-clipboard") => {
                self.login_from_clipboard()?;
                return Ok(());
            }
            (VIEW_CONSOLE, "run") => {
                let _ = self.answer_pane(ctx, judge::Kind::Run);
                return Ok(());
            }
            (VIEW_CONSOLE, "submit") => {
                let _ = self.answer_pane(ctx, judge::Kind::Submit);
                return Ok(());
            }
            (VIEW_CONSOLE, "testcase") => {
                let _ = self.open_testcase(ctx);
                return Ok(());
            }
            (VIEW_CONSOLE, "reset-code") => {
                let _ = self.reset_default_code(ctx);
                return Ok(());
            }
            (VIEW_CONSOLE, "clear") => {
                let _ = storage::delete(KEY_CONSOLE);
                host::refresh_view(VIEW_CONSOLE);
                return Ok(());
            }
            (VIEW_ACCOUNT, "account-status") => {
                self.account()?;
                host::refresh_view(VIEW_ACCOUNT);
                return Ok(());
            }
            (VIEW_ACCOUNT, "today") => {
                self.open_today(ctx)?;
                return Ok(());
            }
            (VIEW_ACCOUNT, "pick-language") => {
                self.pick_language()?;
                return Ok(());
            }
            (VIEW_ACCOUNT, "pick-site") => {
                self.pick_site()?;
                return Ok(());
            }
            (VIEW_ACCOUNT, "pick-content") => {
                self.pick_content()?;
                return Ok(());
            }
            (VIEW_ACCOUNT, "sign-out") => {
                self.sign_out()?;
            }
            _ => return Ok(()),
        }
        host::refresh_view(view);
        Ok(())
    }
}

register_plugin!(Runner, views);
