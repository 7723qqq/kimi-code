//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserSources.vue` (402 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::packages::app_core::src::client::types::ChatTurn;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserSources.vue";
pub const TS_LINES: usize = 402;

pub const TS_FUNCTIONS: &[&str] = &["sites", "pageSummary", "tag", "isVisible"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SITE_PREVIEW: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub turns: Vec<Value>,
}

pub fn is_visible(page_count: usize, dialog_count: usize) -> bool {
    page_count > 0 || dialog_count > 0
}

pub fn preview_sites(urls: &[String]) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for url in urls {
        let host = browser_page_host(url);
        if !seen.insert(host.clone()) {
            continue;
        }
        out.push((host, url.clone()));
        if out.len() == SITE_PREVIEW {
            break;
        }
    }
    out
}

pub fn tag_label(read: bool, visits: usize) -> String {
    if read {
        tr_en("tools.browser.sources.readTag")
    } else if visits > 1 {
        tr_en("tools.browser.sources.visits").replace("{count}", &visits.to_string())
    } else {
        tr_en("tools.browser.sources.passedTag")
    }
}

pub fn browser_sources_el(groups: &[BrowserSourceGroup], open: bool, th: Theme) -> Div {
    if groups.is_empty() {
        return div();
    }
    let page_count: usize = groups.iter().map(|g| g.pages.len()).sum();
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.))
                .text_color(th.muted)
                .child(if open { "▾" } else { "▸" })
                .child(format!("{page_count} pages")),
        );
    if open {
        let mut body = div().pl(px(12.)).flex().flex_col().gap(px(4.));
        for group in groups {
            body = body.child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(group.title.clone()),
            );
        }
        root = root.child(body);
    }
    root
}


use crate::packages::app_components::src::chat::tool_calls::browserActivity::{
    browser_handled_dialogs, digest_browser_activity, BrowserActivityOptions,
    BrowserActivitySource, BrowserHandledDialog, BrowserVisitedPage,
};
use crate::packages::app_components::src::chat::tool_calls::browserPages::{
    browser_page_host, readable_browser_url,
};
use crate::packages::app_components::src::chat::tool_calls::useToolCard::{
    set_history_state_bool, use_history_state_bool,
};
use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::is_browser_tool;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub trait BrowserSourcesHost {
    fn favicon(&self, url: &str) -> Option<String>;
    fn refresh_favicons(&mut self);
    fn open_sidebar_url(&mut self, url: &str) -> bool;
    fn open_external(&mut self, url: &str);
    fn copy_text_to_clipboard(&mut self, text: &str) -> bool;
    fn now_ms(&self) -> f64;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserSourcesHost {
    pub last_copied: Option<String>,
}

impl BrowserSourcesHost for DesktopBrowserSourcesHost {
    fn favicon(&self, _url: &str) -> Option<String> { None }
    fn refresh_favicons(&mut self) {}
    fn open_sidebar_url(&mut self, _url: &str) -> bool { false }
    fn open_external(&mut self, _url: &str) {}
    fn copy_text_to_clipboard(&mut self, text: &str) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSourceGroup {
    pub key: String,
    pub title: String,
    pub pages: Vec<BrowserVisitedPage>,
}

fn source_from_tool(tool: &crate::packages::app_core::src::client::types::ToolCall) -> BrowserActivitySource {
    BrowserActivitySource {
        id: (!tool.id.is_empty()).then(|| tool.id.clone()),
        arg: tool.arg.clone(),
        output: Some(tool.output.clone()),
        status: Some(tool.status.clone()),
        agent_id: (!tool.agentId.is_empty()).then(|| tool.agentId.clone()),
    }
}

fn translate(locale: Locale, key: &str, params: Value) -> String {
    let mut text = t(locale, key).to_string();
    if let Value::Object(map) = params {
        for (name, value) in map {
            let value = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
            text = text.replace(&format!("{{{name}}}"), &value);
        }
    }
    text
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSourcesState {
    pub turns: Vec<ChatTurn>,
    pub locale: Locale,
    pub open: bool,
    pub copied: Option<String>,
    pub copied_deadline: Option<f64>,
    pub broken: HashSet<String>,
}

impl BrowserSourcesState {
    pub fn new(turns: Vec<ChatTurn>, locale: Locale) -> Self {
        Self {
            turns,
            locale,
            open: use_history_state_bool("browser-sources:open", false),
            copied: None,
            copied_deadline: None,
            broken: HashSet::new(),
        }
    }

    pub fn sync_turns(&mut self, turns: Vec<ChatTurn>) {
        self.turns = turns;
    }

    pub fn set_open(&mut self, value: bool) {
        self.open = value;
        set_history_state_bool("browser-sources:open", value);
    }

    pub fn tools(&self) -> Vec<crate::packages::app_core::src::client::types::ToolCall> {
        let mut out = Vec::new();
        for turn in &self.turns {
            for tool in &turn.tools {
                if is_browser_tool(&tool.name) {
                    out.push(tool.clone());
                }
            }
            for block in &turn.blocks {
                if block.get("kind").and_then(Value::as_str) == Some("tool") {
                    if let Some(tool) = block.get("tool").and_then(Value::as_object) {
                        let mut call = crate::packages::app_core::src::client::types::ToolCall::default();
                        call.id = tool.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                        call.name = tool.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                        call.arg = tool.get("arg").and_then(Value::as_str).unwrap_or("").to_string();
                        call.status = tool.get("status").and_then(Value::as_str).unwrap_or("").to_string();
                        call.output = tool
                            .get("output")
                            .and_then(Value::as_array)
                            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
                            .unwrap_or_default();
                        if is_browser_tool(&call.name) {
                            out.push(call);
                        }
                    }
                }
            }
        }
        out
    }

    fn sources(&self) -> Vec<BrowserActivitySource> {
        self.tools().iter().map(source_from_tool).collect()
    }

    pub fn pages(&self) -> Vec<BrowserVisitedPage> {
        let sources = self.sources();
        if sources.is_empty() {
            return Vec::new();
        }
        digest_browser_activity(&sources, BrowserActivityOptions::default()).pages
    }

    pub fn dialogs(&self) -> Vec<BrowserHandledDialog> {
        let sources = self.sources();
        if sources.is_empty() {
            return Vec::new();
        }
        browser_handled_dialogs(&sources)
    }

    pub fn read_pages(&self) -> Vec<BrowserVisitedPage> {
        self.pages().into_iter().filter(|page| page.read).collect()
    }

    pub fn passed_pages(&self) -> Vec<BrowserVisitedPage> {
        self.pages().into_iter().filter(|page| !page.read).collect()
    }

    pub fn page_summary(&self) -> Option<String> {
        let pages = self.pages();
        if pages.is_empty() {
            return None;
        }
        let read = pages.iter().filter(|page| page.read).count();
        let passed = pages.len() - read;
        Some(if read == 0 {
            translate(
                self.locale,
                "tools.browser.sources.visited",
                json!({"count": passed}),
            )
        } else if passed == 0 {
            translate(self.locale, "tools.browser.sources.read", json!({"count": read}))
        } else {
            translate(
                self.locale,
                "tools.browser.sources.readAndPassed",
                json!({"read": read, "passed": passed}),
            )
        })
    }

    pub fn summary(&self) -> String {
        let dialogs = self.dialogs().len();
        [
            self.page_summary(),
            (dialogs > 0).then(|| {
                translate(
                    self.locale,
                    "tools.browser.sources.dialogs",
                    json!({"count": dialogs}),
                )
            }),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }

    pub fn dialog_title(&self, dialog: &BrowserHandledDialog) -> String {
        t(self.locale, &format!("browser.dialogRecords.kinds.{}", dialog.kind)).to_string()
    }

    pub fn dialog_outcome(&self, dialog: &BrowserHandledDialog) -> String {
        let outcome = t(
            self.locale,
            &format!("browser.dialogRecords.outcomes.{}", dialog.outcome),
        );
        let answerer = t(
            self.locale,
            &format!("browser.dialogRecords.answerers.{}", dialog.answerer),
        );
        t(self.locale, "browser.dialogRecords.answeredBy")
            .replace("{outcome}", outcome)
            .replace("{answerer}", answerer)
    }

    pub fn groups(&self) -> Vec<BrowserSourceGroup> {
        vec![
            BrowserSourceGroup {
                key: "read".into(),
                title: t(self.locale, "tools.browser.sources.readGroup").to_string(),
                pages: self.read_pages(),
            },
            BrowserSourceGroup {
                key: "passed".into(),
                title: t(self.locale, "tools.browser.sources.passedGroup").to_string(),
                pages: self.passed_pages(),
            },
        ]
        .into_iter()
        .filter(|group| !group.pages.is_empty())
        .collect()
    }

    pub fn sites(&self) -> Vec<(String, String)> {
        let mut urls: Vec<String> = self
            .read_pages()
            .into_iter()
            .chain(self.passed_pages())
            .map(|page| page.url)
            .collect();
        let _ = &mut urls;
        preview_sites(&urls)
    }

    pub fn visible(&self) -> bool {
        is_visible(self.pages().len(), self.dialogs().len())
    }

    pub fn on_mounted(&mut self, host: &mut dyn BrowserSourcesHost) {
        if !self.pages().is_empty() {
            host.refresh_favicons();
        }
    }

    pub fn favicon(&self, host: &dyn BrowserSourcesHost, url: &str) -> Option<String> {
        let source = host.favicon(url)?;
        (!self.broken.contains(&source)).then_some(source)
    }

    pub fn mark_broken(&mut self, host: &dyn BrowserSourcesHost, url: &str) {
        if let Some(source) = host.favicon(url) {
            self.broken.insert(source);
        }
    }

    pub fn address(&self, page: &BrowserVisitedPage) -> String {
        if page.titled {
            readable_browser_url(&page.url)
        } else {
            browser_page_host(&page.url)
        }
    }

    pub fn tag(&self, page: &BrowserVisitedPage) -> String {
        if page.read {
            t(self.locale, "tools.browser.sources.readTag").to_string()
        } else if page.visits > 1.0 {
            translate(
                self.locale,
                "tools.browser.sources.visits",
                json!({"count": page.visits as i64}),
            )
        } else {
            t(self.locale, "tools.browser.sources.passedTag").to_string()
        }
    }

    pub fn open_page(&mut self, host: &mut dyn BrowserSourcesHost, url: &str) -> bool {
        if host.open_sidebar_url(url) {
            true
        } else {
            host.open_external(url);
            true
        }
    }

    pub fn copy(&mut self, host: &mut dyn BrowserSourcesHost, url: &str) -> bool {
        if !host.copy_text_to_clipboard(url) {
            return false;
        }
        self.copied = Some(url.to_string());
        self.copied_deadline = Some(host.now_ms() + 1500.0);
        true
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self.copied_deadline.is_some_and(|deadline| deadline <= now_ms) {
            self.copied = None;
            self.copied_deadline = None;
            return true;
        }
        false
    }

    pub fn on_before_unmount(&mut self) {
        self.copied_deadline = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn dedupes_preview_sites_and_caps_at_three() {
        let urls = vec![
            "https://a.com/1".into(),
            "https://a.com/2".into(),
            "https://b.com/1".into(),
            "https://c.com/1".into(),
            "https://d.com/1".into(),
        ];
        let sites = preview_sites(&urls);
        assert_eq!(sites.len(), 3);
        assert_eq!(sites[0].0, "a.com");
        assert!(is_visible(0, 1));
        assert!(!is_visible(0, 0));
    }
}
