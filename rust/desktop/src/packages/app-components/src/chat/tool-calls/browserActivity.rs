//! Port of `packages/app-components/src/chat/tool-calls/browserActivity.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::packages::app_components::src::chat::tool_calls::browserPages::{
    browser_page_key, readable_browser_url, BrowserPageTracker,
};
use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
    browser_tool_action, browser_tool_click_name, browser_tool_data, BrowserToolContext,
    BrowserToolSource,
};
use crate::packages::app_components::src::chat::tool_calls::tool_args::{str_value, url_host};
use crate::packages::app_core::src::lib::activity_summary::{
    ActivityClauseProvider, ActivitySummaryTool, SummaryClause, SummaryFragment,
};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserActivity.ts";
pub const TS_LINES: usize = 343;

pub const TS_FUNCTIONS: &[&str] = &["digestBrowserActivity", "browserHandledDialogs", "browserClauseProvider"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserVisitedPage", "interface"),
    ("BrowserActionCount", "interface"),
    ("BrowserOperationCount", "interface"),
    ("BrowserActivityDigest", "interface"),
    ("BrowserActivityOptions", "interface"),
    ("BrowserHandledDialog", "interface"),
    ("Translate", "type"),
    ("BrowserActivitySource", "type"),
    ("BrowserActionCategory", "type"),
    ("digestBrowserActivity", "function"),
    ("browserHandledDialogs", "function"),
    ("browserClauseProvider", "function"),
];

pub const BROWSER_ACTION_CATEGORY_VALUES: &[&str] = &[
    "click", "fill", "select", "check", "screenshot", "scroll", "press", "drag", "hover",
];

pub const BROWSER_DIALOG_RECORD_ICONS: &[(&str, &str)] = &[
    ("alert", "info"),
    ("confirm", "help-circle"),
    ("prompt", "keyboard"),
    ("beforeunload", "log-out"),
    ("file", "file"),
    ("upload", "attachment"),
    ("download", "download"),
    ("external-app", "external-link"),
    ("print", "printer"),
    ("screen-capture", "device-desktop"),
    ("bluetooth", "bolt"),
    ("file-picker", "folder"),
];

const CATEGORY_ORDER: &[&str] = &[
    "click", "fill", "select", "check", "screenshot", "scroll", "press", "drag", "hover",
];

const READS: &[&str] = &["page.text.snapshot", "page.visual.snapshot"];

const PAGE_SUBJECTS: &[&str] = &[
    "page.text.snapshot",
    "page.elements.snapshot",
    "page.visual.snapshot",
    "page.visual.crop",
    "page.wait_for",
    "tab.wait_for_load",
    "tab.get_state",
];

const SHOWN_ACTIONS: usize = 2;
const SUBJECT_LIMIT: usize = 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserVisitedPage {
    pub url: String,
    pub label: String,
    pub titled: bool,
    pub read: bool,
    pub visits: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserActionCount {
    pub category: String,
    pub count: f64,
    pub failed: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOperationCount {
    pub action: String,
    pub count: f64,
    pub failed: f64,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserActivityDigest {
    pub total: f64,
    pub failed: f64,
    pub retried: f64,
    pub pages: Vec<BrowserVisitedPage>,
    pub actions: Vec<BrowserActionCount>,
    pub operations: Vec<BrowserOperationCount>,
    pub(crate) tracker: BrowserPageTracker,
    pub(crate) titles: HashMap<String, String>,
}

impl BrowserActivityDigest {
    pub fn current_page(
        &self,
        tool: &BrowserActivitySource,
        tab_id: Option<&str>,
    ) -> Option<String> {
        let tab_id = tab_id?;
        let url = self.tracker.current(&agent_tab(tool, tab_id))?;
        Some(
            self.titles
                .get(url)
                .cloned()
                .or_else(|| self.tracker.label(url).map(str::to_string))
                .unwrap_or_else(|| url_host(url)),
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserActivitySource {
    pub id: Option<String>,
    pub arg: String,
    pub output: Option<Vec<String>>,
    pub status: Option<String>,
    pub agent_id: Option<String>,
}

impl BrowserActivitySource {
    fn to_tool_source(&self) -> BrowserToolSource {
        BrowserToolSource {
            id: self.id.clone(),
            name: None,
            arg: self.arg.clone(),
            output: self.output.clone(),
            result_text: None,
            status: self.status.clone(),
            agent_id: self.agent_id.clone(),
            media: None,
        }
    }
}

impl From<&ActivitySummaryTool> for BrowserActivitySource {
    fn from(tool: &ActivitySummaryTool) -> Self {
        BrowserActivitySource {
            id: tool.id.clone(),
            arg: tool.arg.clone(),
            output: tool.output.clone(),
            status: Some(tool.status.clone()),
            agent_id: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserHandledDialog {
    pub id: String,
    pub kind: String,
    pub origin: String,
    pub message: Option<String>,
    pub text: Option<String>,
    pub outcome: String,
    pub answerer: String,
    pub settled_at: f64,
    pub files: Vec<String>,
}
pub type BrowserActivityContextFn<'a> = Box<dyn Fn(&BrowserActivitySource) -> Option<BrowserToolContext> + 'a>;

pub struct BrowserActivityOptions<'a> {
    pub context: Option<BrowserActivityContextFn<'a>>,
    pub recovered: Option<HashSet<usize>>,
}

impl Default for BrowserActivityOptions<'_> {
    fn default() -> Self {
        BrowserActivityOptions {
            context: None,
            recovered: None,
        }
    }
}

fn record<'a>(value: &'a Value) -> Option<&'a Map<String, Value>> {
    value.as_object()
}

fn category(operation: &str, result: Option<&Map<String, Value>>) -> Option<&'static str> {
    category_for(operation, result)
}

fn category_for(operation: &str, result: Option<&Map<String, Value>>) -> Option<&'static str> {
    if operation == "page.visual.click_if_interactive"
        && result
            .and_then(|r| r.get("click"))
            .and_then(Value::as_object)
            .and_then(|c| c.get("outcome"))
            .and_then(Value::as_str)
            == Some("no_target")
    {
        return None;
    }
    Some(match operation {
        "page.element.click" | "page.visual.click" | "page.visual.click_if_interactive" => "click",
        "page.element.fill" | "page.element.type_text" | "page.visual.type_text" => "fill",
        "page.element.select_option" => "select",
        "page.element.set_checked" => "check",
        "page.visual.snapshot" => "screenshot",
        "page.visual.scroll" => "scroll",
        "page.element.press_key" | "page.visual.press_key" => "press",
        "page.visual.drag" => "drag",
        "page.element.hover" | "page.visual.hover" => "hover",
        _ => return None,
    })
}

fn failed(tool: &BrowserActivitySource, result: Option<&Map<String, Value>>) -> bool {
    tool.status.as_deref() == Some("error")
        || result.and_then(|r| r.get("ok")) == Some(&Value::Bool(false))
}

fn agent_tab(tool: &BrowserActivitySource, tab_id: &str) -> String {
    let agent = tool.agent_id.clone().unwrap_or_else(|| "main".to_string());
    serde_json::to_string(&json!([agent, tab_id])).unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
struct VisitedEntry {
    read: bool,
    visits: f64,
    address: Option<String>,
}

struct DigestBuilder<'a> {
    tracker: BrowserPageTracker,
    titles: HashMap<String, String>,
    visited: Vec<(String, VisitedEntry)>,
    categories: Vec<BrowserActionCount>,
    operations: Vec<BrowserOperationCount>,
    total: f64,
    failures: f64,
    retried: f64,
    context_of: &'a dyn Fn(usize, &BrowserActivitySource) -> Option<BrowserToolContext>,
    recovered: Option<&'a HashSet<usize>>,
}

impl<'a> DigestBuilder<'a> {
    fn visit(&mut self, url: &str) -> &mut VisitedEntry {
        if let Some(pos) = self.visited.iter().position(|(key, _)| key == url) {
            return &mut self.visited[pos].1;
        }
        self.visited.push((url.to_string(), VisitedEntry::default()));
        &mut self.visited.last_mut().unwrap().1
    }

    fn run(mut self, tools: &[BrowserActivitySource]) -> BrowserActivityDigest {
        for (index, tool) in tools.iter().enumerate() {
            self.total += 1.0;
            let tool_source = tool.to_tool_source();
            let data = browser_tool_data(&tool_source);
            let result = data.result.as_ref().and_then(Value::as_object);
            let did_fail = failed(tool, result);
            let recovered = did_fail
                && self
                    .recovered
                    .is_some_and(|set| set.contains(&index));
            if recovered {
                self.retried += 1.0;
            } else if did_fail {
                self.failures += 1.0;
            }
            let Some(args) = data.args.as_ref().and_then(Value::as_object) else {
                continue;
            };
            let context = (self.context_of)(index, tool);
            if let Some(ctx) = context.as_ref() {
                if let (Some(url), Some(title)) = (ctx.url.as_ref(), ctx.title.as_ref()) {
                    self.titles.insert(url.clone(), title.clone());
                }
            }
            let (operation, action) = browser_tool_action(Some(args));
            if let Some(existing) = self.operations.iter_mut().find(|entry| entry.action == action) {
                existing.count += 1.0;
                if did_fail {
                    existing.failed += 1.0;
                }
            } else {
                self.operations.push(BrowserOperationCount {
                    action: action.clone(),
                    count: 1.0,
                    failed: if did_fail { 1.0 } else { 0.0 },
                });
            }
            if !recovered {
                if let Some(counts) = category_for(&operation, result) {
                    if let Some(existing) = self.categories.iter_mut().find(|entry| entry.category == counts) {
                        existing.count += 1.0;
                        if did_fail {
                            existing.failed += 1.0;
                        }
                    } else {
                        self.categories.push(BrowserActionCount {
                            category: counts.to_string(),
                            count: 1.0,
                            failed: if did_fail { 1.0 } else { 0.0 },
                        });
                    }
                }
            }
            let succeeded = tool.status.as_deref() == Some("ok")
                && result.and_then(|r| r.get("ok")) == Some(&Value::Bool(true));
            let tab = if succeeded {
                result
                    .and_then(|r| r.get("tab"))
                    .and_then(Value::as_object)
            } else {
                None
            };
            let tab_id = tab
                .and_then(|t| t.get("tabId"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| args.get("tabId").and_then(Value::as_str).filter(|s| !s.is_empty()));
            let key = tab_id.map(|id| agent_tab(tool, id));
            let previous = context
                .as_ref()
                .and_then(|ctx| ctx.previous_tab.as_ref())
                .and_then(|prev| prev.get("url"))
                .and_then(browser_page_key);
            if let (Some(key), Some(previous)) = (key.as_ref(), previous.as_ref()) {
                let previous_title = context
                    .as_ref()
                    .and_then(|ctx| ctx.previous_tab.as_ref())
                    .and_then(|prev| prev.get("title"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                self.tracker.seed(key, previous, previous_title);
            }
            if !succeeded {
                continue;
            }
            let url = tab.and_then(|t| t.get("url")).and_then(browser_page_key);
            if let (Some(url), Some(key)) = (url.as_ref(), key.as_ref()) {
                let before = self.tracker.current(key).map(str::to_string);
                let via = if operation == "page.element.click" {
                    context.as_ref().and_then(|ctx| ctx.element.clone())
                } else {
                    browser_tool_click_name(data.result.as_ref())
                };
                let title = tab
                    .and_then(|t| t.get("title"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                self.tracker.observe(key, url, title, via.as_deref());
                let raw_url = tab.and_then(|t| t.get("url")).and_then(Value::as_str).filter(|s| !s.is_empty());
                let address = raw_url.unwrap_or(url.as_str()).to_string();
                let before_matches = before.as_deref() == Some(url.as_str());
                let entry = self.visit(url);
                entry.address = Some(address);
                if !before_matches {
                    entry.visits += 1.0;
                }
            }
            if READS.contains(&operation.as_str()) {
                let current = key.as_ref().and_then(|k| self.tracker.current(k)).map(str::to_string);
                let at = url
                    .clone()
                    .or(current)
                    .or_else(|| context.as_ref().and_then(|ctx| ctx.url.clone()));
                if let Some(at) = at {
                    let matches_context = context
                        .as_ref()
                        .and_then(|ctx| ctx.url.as_ref())
                        .is_some_and(|ctx_url| ctx_url == &at);
                    let context_address = context.as_ref().and_then(|ctx| ctx.address.clone());
                    let entry = self.visit(&at);
                    entry.read = true;
                    if matches_context && entry.address.is_none() {
                        entry.address = context_address;
                    }
                }
            }
        }

        let mut pages = Vec::new();
        for (url, entry) in &self.visited {
            let display_url = entry.address.clone().unwrap_or_else(|| url.clone());
            let label = self
                .titles
                .get(url)
                .cloned()
                .or_else(|| self.tracker.label(url).map(str::to_string));
            let titled = label.is_some();
            pages.push(BrowserVisitedPage {
                url: display_url.clone(),
                label: label.unwrap_or_else(|| readable_browser_url(&display_url)),
                titled,
                read: entry.read,
                visits: entry.visits,
            });
        }

        let mut actions = self.categories.clone();
        actions.sort_by(|a, b| {
            b.count
                .partial_cmp(&a.count)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    let ai = CATEGORY_ORDER.iter().position(|c| c == &a.category).unwrap_or(usize::MAX) as i64;
                    let bi = CATEGORY_ORDER.iter().position(|c| c == &b.category).unwrap_or(usize::MAX) as i64;
                    ai.cmp(&bi)
                })
        });

        BrowserActivityDigest {
            total: self.total,
            failed: self.failures,
            retried: self.retried,
            pages,
            actions,
            operations: self.operations.clone(),
            tracker: self.tracker.clone(),
            titles: self.titles.clone(),
        }
    }
}

pub fn digest_browser_activity(
    tools: &[BrowserActivitySource],
    options: BrowserActivityOptions<'_>,
) -> BrowserActivityDigest {
    let context = options.context;
    let context_of = |_index: usize, tool: &BrowserActivitySource| -> Option<BrowserToolContext> {
        context.as_ref().and_then(|f| f(tool))
    };
    DigestBuilder {
        tracker: BrowserPageTracker::new(),
        titles: HashMap::new(),
        visited: Vec::new(),
        categories: Vec::new(),
        operations: Vec::new(),
        total: 0.0,
        failures: 0.0,
        retried: 0.0,
        context_of: &context_of,
        recovered: options.recovered.as_ref(),
    }
    .run(tools)
}

fn dialog_kind_known(kind: &str) -> bool {
    BROWSER_DIALOG_RECORD_ICONS.iter().any(|(key, _)| *key == kind)
}

fn handled_dialog(value: &Value) -> Option<BrowserHandledDialog> {
    let item = value.as_object()?;
    let id = item.get("id").and_then(str_value)?.to_string();
    let kind = item.get("kind").and_then(str_value)?.to_string();
    let outcome = item.get("outcome").and_then(str_value)?.to_string();
    let answerer = item.get("answerer").and_then(str_value)?.to_string();
    if !dialog_kind_known(&kind) {
        return None;
    }
    const OUTCOMES: &[&str] = &[
        "accepted", "dismissed", "left", "stayed", "uploaded", "saved", "denied", "timed-out",
        "cancelled", "blocked", "too-large",
    ];
    const ANSWERERS: &[&str] = &["agent", "user", "auto"];
    if !OUTCOMES.contains(&outcome.as_str()) || !ANSWERERS.contains(&answerer.as_str()) {
        return None;
    }
    let files = item
        .get("files")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let message = item.get("message").and_then(str_value).map(str::to_string);
    let text = item.get("text").and_then(Value::as_str).map(str::to_string);
    let origin = item.get("origin").and_then(str_value).unwrap_or("").to_string();
    let settled_at = match item.get("settledAt") {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    };
    Some(BrowserHandledDialog {
        id,
        kind,
        origin,
        message,
        text,
        outcome,
        answerer,
        settled_at,
        files,
    })
}

pub fn browser_handled_dialogs(tools: &[BrowserActivitySource]) -> Vec<BrowserHandledDialog> {
    let mut by_id: Vec<BrowserHandledDialog> = Vec::new();
    for tool in tools {
        let tool_source = tool.to_tool_source();
        let data = browser_tool_data(&tool_source);
        let Some(handled) = data
            .result
            .as_ref()
            .and_then(|result| result.get("handledDialogs"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for value in handled {
            let Some(dialog) = handled_dialog(value) else { continue; };
            if let Some(pos) = by_id.iter().position(|entry| entry.id == dialog.id) {
                by_id.remove(pos);
            }
            by_id.push(dialog);
        }
    }
    by_id.sort_by(|a, b| {
        a.settled_at
            .partial_cmp(&b.settled_at)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    by_id
}

fn graphemes(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let mut cluster = String::new();
        let first = chars[i];
        cluster.push(first);
        i += 1;
        // Regional indicator pair.
        if ('\u{1F1E6}'..='\u{1F1FF}').contains(&first) && i < chars.len() && ('\u{1F1E6}'..='\u{1F1FF}').contains(&chars[i]) {
            cluster.push(chars[i]);
            i += 1;
        }
        loop {
            if i >= chars.len() {
                break;
            }
            let ch = chars[i];
            if is_combining(ch) || ('\u{FE00}'..='\u{FE0F}').contains(&ch) || ('\u{1F3FB}'..='\u{1F3FF}').contains(&ch) {
                cluster.push(ch);
                i += 1;
                continue;
            }
            if ch == '\u{200D}' && i + 1 < chars.len() {
                cluster.push(ch);
                cluster.push(chars[i + 1]);
                i += 2;
                continue;
            }
            break;
        }
        out.push(cluster);
    }
    out
}

fn is_combining(ch: char) -> bool {
    matches!(ch as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF |
        0xFE20..=0xFE2F | 0x0900..=0x0903 | 0x093A..=0x094F | 0x3099..=0x309A)
}

fn clipped(value: &str) -> String {
    let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let parts = graphemes(&text);
    if parts.len() > SUBJECT_LIMIT {
        format!("{}…", parts[..SUBJECT_LIMIT].join(""))
    } else {
        text
    }
}

fn subject(
    tool: &BrowserActivitySource,
    context: Option<&BrowserToolContext>,
    digest: &BrowserActivityDigest,
) -> Option<String> {
    let tool_source = tool.to_tool_source();
    let data = browser_tool_data(&tool_source);
    let args = data.args.as_ref().and_then(Value::as_object);
    let operation = args
        .and_then(|a| a.get("operation"))
        .and_then(str_value)
        .unwrap_or("");
    if operation.starts_with("page.element.") {
        return context.and_then(|ctx| ctx.element.clone());
    }
    if operation == "tab.search"
        || (operation == "browser.create_tab"
            && args.and_then(|a| a.get("query")).and_then(str_value).is_some())
    {
        return args.and_then(|a| a.get("query")).and_then(str_value).map(str::to_string);
    }
    if operation == "tab.navigate" || operation == "browser.create_tab" {
        let url = args.and_then(|a| a.get("url")).and_then(str_value)?;
        let host = url_host(url);
        return Some(if host.is_empty() { url.to_string() } else { host });
    }
    if operation == "page.visual.press_key" {
        if let Some(keys) = args.and_then(|a| a.get("keys")).and_then(Value::as_array) {
            let joined = keys
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" + ");
            if !joined.is_empty() {
                return Some(joined);
            }
        }
    }
    if PAGE_SUBJECTS.contains(&operation) {
        let tab_id = args.and_then(|a| a.get("tabId")).and_then(str_value);
        if let Some(page) = digest.current_page(tool, tab_id) {
            return Some(page);
        }
        return context.and_then(|ctx| ctx.page.clone());
    }
    None
}

pub struct BrowserClauseProvider<'a> {
    t: Box<dyn Fn(&str, Option<&Value>) -> String + 'a>,
    context_of: Option<Box<dyn Fn(&ActivitySummaryTool) -> Option<BrowserToolContext> + 'a>>,
    recovered: Option<HashSet<usize>>,
}

impl<'a> BrowserClauseProvider<'a> {
    fn translate(&self, key: &str, params: Option<Value>) -> String {
        (self.t)(key, params.as_ref())
    }

    fn digest_summary(&self, tools: &[ActivitySummaryTool]) -> BrowserActivityDigest {
        let sources: Vec<BrowserActivitySource> = tools.iter().map(BrowserActivitySource::from).collect();
        let context_of = |index: usize, _source: &BrowserActivitySource| -> Option<BrowserToolContext> {
            self.context_of.as_ref().and_then(|f| f(&tools[index]))
        };
        DigestBuilder {
            tracker: BrowserPageTracker::new(),
            titles: HashMap::new(),
            visited: Vec::new(),
            categories: Vec::new(),
            operations: Vec::new(),
            total: 0.0,
            failures: 0.0,
            retried: 0.0,
            context_of: &context_of,
            recovered: self.recovered.as_ref(),
        }
        .run(&sources)
    }
}

pub struct BrowserClauseOptions<'a> {
    pub context_of: Option<Box<dyn Fn(&ActivitySummaryTool) -> Option<BrowserToolContext> + 'a>>,
    pub recovered: Option<HashSet<usize>>,
}

impl Default for BrowserClauseOptions<'_> {
    fn default() -> Self {
        BrowserClauseOptions {
            context_of: None,
            recovered: None,
        }
    }
}

pub fn browser_clause_provider<'a, T>(t: T, options: BrowserClauseOptions<'a>) -> BrowserClauseProvider<'a>
where
    T: Fn(&str, Option<&Value>) -> String + 'a,
{
    BrowserClauseProvider {
        t: Box::new(t),
        context_of: options.context_of,
        recovered: options.recovered,
    }
}

impl<'a> ActivityClauseProvider for BrowserClauseProvider<'a> {
    fn kind(&self) -> &str {
        "browser"
    }

    fn done(&self, tools: &[ActivitySummaryTool], live: bool) -> Option<Vec<SummaryClause>> {
        let summary = self.digest_summary(tools);
        let visited: Vec<&BrowserVisitedPage> = summary.pages.iter().filter(|p| p.visits > 0.0).collect();
        let read: Vec<&BrowserVisitedPage> = summary.pages.iter().filter(|p| p.read).collect();
        let tone = if live { "faint" } else { "normal" };
        let failed_fragment = |count: f64| SummaryFragment {
            text: self.translate("tools.activity.failedClause", Some(json!({"count": count}))),
            tone: tone.to_string(),
        };
        if live {
            let text = if !visited.is_empty() {
                self.translate(
                    "tools.browser.activity.livePages",
                    Some(json!({"count": visited.len()})),
                )
            } else if !read.is_empty() {
                self.translate(
                    "tools.browser.activity.liveRead",
                    Some(json!({"count": read.len()})),
                )
            } else {
                format!(
                    "{}{}",
                    self.translate("tools.activity.liveDonePrefix", None),
                    self.translate(
                        "tools.group.typed.browser.done",
                        Some(json!({"count": tools.len()})),
                    )
                )
            };
            let mut fragments = vec![SummaryFragment {
                text,
                tone: tone.to_string(),
            }];
            if summary.failed > 0.0 {
                fragments.push(failed_fragment(summary.failed));
            }
            return Some(vec![SummaryClause {
                fragments,
                title: None,
            }]);
        }
        let mut clauses: Vec<SummaryClause> = Vec::new();
        if !visited.is_empty() {
            let combined = !read.is_empty() && read.iter().all(|page| page.visits > 0.0);
            let text = if combined {
                self.translate(
                    "tools.browser.activity.pagesRead",
                    Some(json!({"count": visited.len(), "read": read.len()})),
                )
            } else {
                self.translate(
                    "tools.browser.activity.pages",
                    Some(json!({"count": visited.len()})),
                )
            };
            clauses.push(SummaryClause {
                fragments: vec![SummaryFragment {
                    text,
                    tone: tone.to_string(),
                }],
                title: None,
            });
            if !read.is_empty() && !combined {
                clauses.push(SummaryClause {
                    fragments: vec![SummaryFragment {
                        text: self.translate(
                            "tools.browser.activity.read",
                            Some(json!({"count": read.len()})),
                        ),
                        tone: tone.to_string(),
                    }],
                    title: None,
                });
            }
        } else if !read.is_empty() {
            clauses.push(SummaryClause {
                fragments: vec![SummaryFragment {
                    text: self.translate(
                        "tools.browser.activity.read",
                        Some(json!({"count": read.len()})),
                    ),
                    tone: tone.to_string(),
                }],
                title: None,
            });
        }
        let shown: Vec<&BrowserActionCount> = summary.actions.iter().take(SHOWN_ACTIONS).collect();
        for entry in &shown {
            let mut fragments = vec![SummaryFragment {
                text: self.translate(
                    &format!("tools.browser.activity.actions.{}", entry.category),
                    Some(json!({"count": entry.count})),
                ),
                tone: tone.to_string(),
            }];
            if entry.failed > 0.0 {
                fragments.push(failed_fragment(entry.failed));
            }
            clauses.push(SummaryClause {
                fragments,
                title: None,
            });
        }
        let shown_failed: f64 = shown.iter().map(|entry| entry.failed).sum();
        let others = summary.failed - shown_failed;
        if clauses.is_empty() {
            let mut fragments = vec![SummaryFragment {
                text: self.translate(
                    "tools.group.typed.browser.done",
                    Some(json!({"count": tools.len()})),
                ),
                tone: tone.to_string(),
            }];
            if others > 0.0 {
                fragments.push(failed_fragment(others));
            }
            return Some(vec![SummaryClause {
                fragments,
                title: None,
            }]);
        }
        if others > 0.0 {
            clauses.push(SummaryClause {
                fragments: vec![SummaryFragment {
                    text: self.translate(
                        "tools.browser.activity.otherFailed",
                        Some(json!({"count": others})),
                    ),
                    tone: tone.to_string(),
                }],
                title: None,
            });
        }
        Some(clauses)
    }

    fn doing(&self, summary_tool: &ActivitySummaryTool, finished: &[ActivitySummaryTool]) -> Option<String> {
        let tool = BrowserActivitySource::from(summary_tool);
        let tool_source = tool.to_tool_source();
        let data = browser_tool_data(&tool_source);
        let args = data.args.as_ref()?.as_object()?;
        let (_, action) = browser_tool_action(Some(args));
        let label = self.translate(
            &format!("tools.browser.actions.{action}.running"),
            None,
        );
        let context = self.context_of.as_ref().and_then(|f| f(summary_tool));
        let digest = self.digest_summary(finished);
        let target = subject(&tool, context.as_ref(), &digest);
        Some(match target {
            Some(target) => self.translate(
                "tools.browser.activity.doing",
                Some(json!({"action": label, "target": clipped(&target)})),
            ),
            None => label,
        })
    }

    fn tail(&self, tools: &[ActivitySummaryTool], _live: bool) -> Option<SummaryClause> {
        let retried = self.digest_summary(tools).retried;
        if retried > 0.0 {
            Some(SummaryClause {
                fragments: vec![SummaryFragment {
                    text: self.translate(
                        "tools.browser.activity.retried",
                        Some(json!({"count": retried})),
                    ),
                    tone: "faint".to_string(),
                }],
                title: None,
            })
        } else {
            None
        }
    }

    fn detail(&self, tools: &[ActivitySummaryTool]) -> Option<String> {
        let summary = self.digest_summary(tools);
        let items: Vec<String> = summary
            .operations
            .iter()
            .map(|entry| {
                let action = self.translate(
                    &format!("tools.browser.actions.{}.approval", entry.action),
                    None,
                );
                if entry.failed > 0.0 {
                    self.translate(
                        "tools.browser.activity.breakdownFailed",
                        Some(json!({"action": action, "count": entry.count, "failed": entry.failed})),
                    )
                } else {
                    self.translate(
                        "tools.browser.activity.breakdownItem",
                        Some(json!({"action": action, "count": entry.count})),
                    )
                }
            })
            .collect();
        let separator = self.translate("tools.browser.activity.breakdownSeparator", None);
        Some(self.translate(
            "tools.browser.activity.breakdown",
            Some(json!({"count": summary.total, "items": items.join(&separator)})),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BROWSER_PROTOCOL;

    fn tool(operation: &str, extra: Value, result: Value, status: &str) -> BrowserActivitySource {
        let mut args = Map::new();
        args.insert("protocol".into(), json!(BROWSER_PROTOCOL));
        args.insert("operation".into(), json!(operation));
        if let Value::Object(extra) = extra {
            for (k, v) in extra {
                args.insert(k, v);
            }
        }
        let result_text = match result {
            Value::Object(mut map) => {
                map.entry("ok").or_insert(json!(true));
                Value::Object(map).to_string()
            }
            other => other.to_string(),
        };
        BrowserActivitySource {
            id: Some("id".into()),
            arg: Value::Object(args).to_string(),
            output: Some(vec![result_text]),
            status: Some(status.into()),
            agent_id: None,
        }
    }

    #[test]
    fn digest_counts_pages_actions_and_failures() {
        let navigate = tool(
            "tab.navigate",
            json!({"tabId": "t1", "url": "https://example.com/a"}),
            json!({"tab": {"tabId": "t1", "url": "https://example.com/a", "title": "Example"}}),
            "ok",
        );
        let read = tool(
            "page.text.snapshot",
            json!({"tabId": "t1"}),
            json!({"tab": {"tabId": "t1", "url": "https://example.com/a", "title": "Example"}}),
            "ok",
        );
        let click = tool(
            "page.visual.click",
            json!({"tabId": "t1"}),
            json!({"tab": {"tabId": "t1", "url": "https://example.com/b", "title": "B"}, "click": {"outcome": "clicked"}}),
            "ok",
        );
        let failed_click = tool(
            "page.visual.click",
            json!({"tabId": "t1"}),
            json!({"ok": false}),
            "error",
        );
        let digest = digest_browser_activity(&[navigate, read, click, failed_click], Default::default());
        assert_eq!(digest.total, 4.0);
        assert_eq!(digest.failed, 1.0);
        assert_eq!(digest.retried, 0.0);
        assert_eq!(digest.pages.len(), 2);
        assert_eq!(digest.pages[0].url, "https://example.com/a");
        assert_eq!(digest.pages[0].label, "Example");
        assert_eq!(digest.pages[1].label, "B");
        assert_eq!(digest.pages[1].visits, 1.0);
        assert_eq!(digest.operations.len(), 3);
        let click_op = digest.operations.iter().find(|o| o.action == "click").unwrap();
        assert_eq!(click_op.count, 2.0);
        assert_eq!(click_op.failed, 1.0);
        let digest_with_recovered = digest_browser_activity(
            &[tool("page.visual.click", json!({"tabId": "t1"}), json!({"ok": false}), "error")],
            BrowserActivityOptions { context: None, recovered: Some(HashSet::from([0usize])) },
        );
        assert_eq!(digest_with_recovered.retried, 1.0);
        assert_eq!(digest_with_recovered.failed, 0.0);
        assert!(digest_with_recovered.actions.is_empty());
    }

    #[test]
    fn dialogs_are_deduplicated_and_sorted() {
        let make = |id: &str, settled: f64| {
            tool(
                "tab.get_state",
                json!({"tabId": "t1"}),
                json!({"handledDialogs": [{"id": id, "kind": "alert", "outcome": "accepted", "answerer": "agent", "settledAt": settled, "origin": "https://a.test"}]}),
                "ok",
            )
        };
        let dialogs = browser_handled_dialogs(&[make("d1", 5.0), make("d2", 2.0)]);
        assert_eq!(dialogs.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), vec!["d2", "d1"]);
        let updated = browser_handled_dialogs(&[make("d1", 5.0), make("d1", 9.0)]);
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].settled_at, 9.0);
    }

    #[test]
    fn clause_provider_summarizes_activity() {
        let t = |key: &str, params: Option<&Value>| -> String {
            match params {
                Some(p) => format!("{key}:{p}"),
                None => key.to_string(),
            }
        };
        let provider = browser_clause_provider(t, BrowserClauseOptions::default());
        assert_eq!(provider.kind(), "browser");
        let tools = vec![
            ActivitySummaryTool {
                name: "mcp__desktop_browser__run".into(),
                arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "tab.navigate", "tabId": "t1", "url": "https://example.com/a"}).to_string(),
                status: "ok".into(),
                id: Some("1".into()),
                output: Some(vec![json!({"ok": true, "tab": {"tabId": "t1", "url": "https://example.com/a", "title": "A"}}).to_string()]),
            },
            ActivitySummaryTool {
                name: "mcp__desktop_browser__run".into(),
                arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "page.visual.click", "tabId": "t1"}).to_string(),
                status: "ok".into(),
                id: Some("2".into()),
                output: Some(vec![json!({"ok": true, "tab": {"tabId": "t1", "url": "https://example.com/a", "title": "A"}, "click": {"outcome": "clicked"}}).to_string()]),
            },
            ActivitySummaryTool {
                name: "mcp__desktop_browser__run".into(),
                arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "page.text.snapshot", "tabId": "t1"}).to_string(),
                status: "ok".into(),
                id: Some("4".into()),
                output: Some(vec![json!({"ok": true, "tab": {"tabId": "t1", "url": "https://example.com/a", "title": "A"}}).to_string()]),
            },
        ];
        let clauses = provider.done(&tools, false).unwrap();
        assert_eq!(clauses.len(), 2);
        assert!(clauses[0].fragments[0].text.starts_with("tools.browser.activity.pagesRead"));
        assert!(clauses[1].fragments[0].text.starts_with("tools.browser.activity.actions.click"));
        let detail = provider.detail(&tools).unwrap();
        assert!(detail.starts_with("tools.browser.activity.breakdown"));
        let doing = provider
            .doing(
                &ActivitySummaryTool {
                    name: "mcp__desktop_browser__run".into(),
                    arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "tab.navigate", "url": "https://example.com/a"}).to_string(),
                    status: "running".into(),
                    id: Some("3".into()),
                    output: None,
                },
                &tools,
            )
            .unwrap();
        assert!(doing.starts_with("tools.browser.activity.doing"));
        assert!(doing.contains("example.com"));
        assert_eq!(provider.tail(&tools, false), None);
    }
}