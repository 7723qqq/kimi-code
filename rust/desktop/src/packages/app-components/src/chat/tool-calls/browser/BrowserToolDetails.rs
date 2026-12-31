//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserToolDetails.vue` (420 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserToolDetails.vue";
pub const TS_LINES: usize = 420;

pub const TS_FUNCTIONS: &[&str] = &["isPanelSection", "restValue", "emptyOutput"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub view: Value,
    pub running: bool,
    pub sessionId: String,
}

pub fn is_panel_section(kind: &str) -> bool {
    !matches!(kind, "error" | "request" | "result" | "page")
}

pub fn rest_value(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

pub fn empty_output(running: bool) -> String {
    if running {
        tr_en("tools.output.waiting")
    } else {
        tr_en("tools.output.empty")
    }
}

pub fn browser_tool_details_el(running: bool, sections: &[(String, String)], th: Theme) -> Div {
    let mut root = div().flex().flex_col().gap(px(6.));
    if sections.is_empty() {
        return root.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.sunken)
                .px(px(10.))
                .py(px(6.))
                .text_size(px(11.))
                .text_color(th.faint)
                .child(empty_output(running)),
        );
    }
    for (kind, text) in sections {
        let mut sec = div().flex().flex_col().gap(px(2.)).text_size(px(11.));
        if is_panel_section(kind) {
            sec = sec.rounded(px(6.)).border(px(1.)).border_color(th.line).bg(th.sunken).p(px(6.));
        }
        sec = sec
            .child(div().font_weight(FontWeight::MEDIUM).text_color(th.faint).child(kind.clone()))
            .child(div().text_color(th.text).child(text.clone()));
        root = root.child(sec);
    }
    root
}


use crate::packages::app_components::src::chat::tool_calls::browser::BrowserTable::BrowserTableCell;
use crate::packages::app_components::src::chat::tool_calls::browserToolView::{
    BrowserCandidateRow, BrowserElementRow, BrowserFact, BrowserSection, BrowserTabRow,
    BrowserToolView, BrowserValue,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n::{t, Locale};

const KNOWN_ERROR_CODES: &[&str] = &[
    "SNAPSHOT_EXPIRED",
    "OUTPUT_LIMIT",
    "BROWSER_USER_TAKEOVER",
    "INVALID_REQUEST",
    "BROWSER_UNAVAILABLE",
    "TAB_NOT_FOUND",
    "TAB_NOT_ACTIVE",
    "NAVIGATION_FAILED",
    "CANNOT_GO_BACK",
    "CANNOT_GO_FORWARD",
    "WAIT_TIMEOUT",
    "OPERATION_ABORTED",
    "STALE_SNAPSHOT",
    "COORDINATE_OUT_OF_BOUNDS",
    "PAGE_NOT_READY",
    "STALE_ELEMENT",
    "ELEMENT_NOT_FOUND",
    "ELEMENT_NOT_INTERACTABLE",
    "UNSUPPORTED_ELEMENT",
    "INTERNAL_ERROR",
];

#[derive(Clone, Debug, PartialEq)]
pub struct RestGroup {
    pub source: String,
    pub entries: Vec<crate::packages::app_components::src::chat::tool_calls::browserToolView::BrowserRestEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserToolDetailsEvent {
    OpenMedia(Value),
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserToolDetailsState {
    pub tool: ToolCall,
    pub view: Option<BrowserToolView>,
    pub running: bool,
    pub session_id: Option<String>,
    pub locale: Locale,
    pub events: Vec<BrowserToolDetailsEvent>,
}

impl BrowserToolDetailsState {
    pub fn new(
        tool: ToolCall,
        view: Option<BrowserToolView>,
        running: bool,
        session_id: Option<String>,
        locale: Locale,
    ) -> Self {
        Self { tool, view, running, session_id, locale, events: Vec::new() }
    }

    pub fn sync_props(
        &mut self,
        tool: ToolCall,
        view: Option<BrowserToolView>,
        running: bool,
        session_id: Option<String>,
    ) {
        self.tool = tool;
        self.view = view;
        self.running = running;
        self.session_id = session_id;
    }

    fn section(&self, kind: &str) -> Option<&BrowserSection> {
        self.view
            .as_ref()?
            .sections
            .iter()
            .find(|section| match (section, kind) {
                (BrowserSection::Error { .. }, "error") => true,
                (BrowserSection::Request { .. }, "request") => true,
                (BrowserSection::Result { .. }, "result") => true,
                (BrowserSection::Page { .. }, "page") => true,
                (BrowserSection::Receipt { .. }, "receipt") => true,
                (BrowserSection::Shot { .. }, "shot") => true,
                (BrowserSection::Candidates { .. }, "candidates") => true,
                (BrowserSection::Elements { .. }, "elements") => true,
                (BrowserSection::Text { .. }, "text") => true,
                (BrowserSection::Table { .. }, "table") => true,
                (BrowserSection::Tabs { .. }, "tabs") => true,
                _ => false,
            })
    }

    pub fn error_code(&self) -> Option<String> {
        match self.section("error")? {
            BrowserSection::Error { code, .. } => Some(code.clone()),
            _ => None,
        }
    }

    pub fn error_text(&self) -> String {
        let Some(code) = self.error_code() else {
            return String::new();
        };
        if !KNOWN_ERROR_CODES.contains(&code.as_str()) {
            return String::new();
        }
        t(self.locale, &format!("tools.browser.detail.errors.{code}")).to_string()
    }

    pub fn summary(&self) -> Vec<BrowserFact> {
        let mut facts = Vec::new();
        if let Some(BrowserSection::Request { facts: items }) = self.section("request") {
            facts.extend(items.iter().cloned());
        }
        if let Some(BrowserSection::Result { facts: items }) = self.section("result") {
            facts.extend(items.iter().cloned());
        }
        if let Some(BrowserSection::Page { title, url, changes, .. }) = self.section("page") {
            if !title.is_empty() && !changes.iter().any(|change| change.key == "pageTitle") {
                facts.push(BrowserFact {
                    key: "pageTitle".into(),
                    value: BrowserValue::Text(title.clone()),
                });
            }
            if !url.is_empty() {
                facts.push(BrowserFact {
                    key: "pageUrl".into(),
                    value: BrowserValue::Url(url.clone()),
                });
            }
        }
        facts
    }

    pub fn panels(&self) -> Vec<BrowserSection> {
        self.view
            .as_ref()
            .map(|view| {
                view.sections
                    .iter()
                    .filter(|section| match section {
                        BrowserSection::Error { .. }
                        | BrowserSection::Request { .. }
                        | BrowserSection::Result { .. }
                        | BrowserSection::Page { .. } => false,
                        _ => true,
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn text_cell(value: Option<&String>) -> Option<BrowserTableCell> {
        value.map(|value| BrowserTableCell::Text(value.clone()))
    }

    fn code_cell(value: Option<&String>) -> Option<BrowserTableCell> {
        value.map(|value| BrowserTableCell::Code(value.clone()))
    }

    fn flag_cell(value: Option<bool>) -> Option<BrowserTableCell> {
        value.map(|value| BrowserTableCell::Other(json!({"type": "bool", "value": value}).to_string()))
    }

    pub fn element_rows(&self, rows: &[BrowserElementRow]) -> Vec<Vec<Option<BrowserTableCell>>> {
        rows.iter()
            .map(|row| {
                vec![
                    Self::code_cell(row.r#ref.as_ref()),
                    Self::code_cell(row.role.as_ref()),
                    Self::text_cell(row.name.as_ref()),
                    Self::text_cell(row.text.as_ref()),
                    Self::text_cell(row.value.as_ref()),
                    Some(BrowserTableCell::States(row.states.clone())),
                ]
            })
            .collect()
    }

    pub fn candidate_rows(&self, rows: &[BrowserCandidateRow]) -> Vec<Vec<Option<BrowserTableCell>>> {
        rows.iter()
            .map(|row| {
                vec![
                    Some(BrowserTableCell::Text(
                        t(
                            self.locale,
                            &format!("tools.browser.detail.relation.{}", row.relation),
                        )
                        .to_string(),
                    )),
                    Self::code_cell(row.r#ref.as_ref()),
                    Self::code_cell(row.role.as_ref()),
                    Self::text_cell(row.name.as_ref()),
                    Self::code_cell(row.tagName.as_ref()),
                    Self::code_cell(row.id.as_ref()),
                    if row.classes.is_empty() {
                        None
                    } else {
                        Some(BrowserTableCell::Code(row.classes.join(" ")))
                    },
                    Self::code_cell(row.evidence.as_ref()),
                    Self::flag_cell(row.clickable),
                    Self::flag_cell(row.disabled),
                    row.bounds.map(|bounds| {
                        BrowserTableCell::Other(
                            json!({
                                "type": "region",
                                "x": bounds.x,
                                "y": bounds.y,
                                "width": bounds.width,
                                "height": bounds.height,
                            })
                            .to_string(),
                        )
                    }),
                ]
            })
            .collect()
    }

    pub fn tab_rows(&self, rows: &[BrowserTabRow]) -> Vec<Vec<Option<BrowserTableCell>>> {
        rows.iter()
            .map(|row| {
                vec![
                    Self::code_cell(row.tabId.as_ref()),
                    Self::text_cell(row.title.as_ref()),
                    row.url.as_ref().map(|url| {
                        BrowserTableCell::Other(json!({"type": "url", "url": url}).to_string())
                    }),
                    Self::flag_cell(row.controlled),
                    Self::flag_cell(row.visible),
                    Self::flag_cell(row.loading),
                ]
            })
            .collect()
    }

    pub fn rest_groups(&self) -> Vec<RestGroup> {
        let rest = self
            .view
            .as_ref()
            .map(|view| view.rest.as_slice())
            .unwrap_or(&[]);
        ["args", "result"]
            .into_iter()
            .map(|source| RestGroup {
                source: source.to_string(),
                entries: rest
                    .iter()
                    .filter(|entry| entry.source == source)
                    .cloned()
                    .collect(),
            })
            .filter(|group| !group.entries.is_empty())
            .collect()
    }

    pub fn output_text(&self) -> String {
        self.tool.output.join("\n")
    }

    pub fn empty_output_text(&self) -> String {
        if self.running {
            t(self.locale, "tools.output.waiting").to_string()
        } else {
            t(self.locale, "tools.output.empty").to_string()
        }
    }

    pub fn on_open_media(&mut self, payload: Value) {
        self.events.push(BrowserToolDetailsEvent::OpenMedia(payload));
    }

    pub fn close(&mut self) {
        self.events.clear();
    }
}

fn pick<'a, T>(items: &'a [T], matches: impl Fn(&T) -> bool) -> Option<&'a T> {
    items.iter().find(|item| matches(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn filters_summary_sections_and_stringifies_rest_values() {
        assert!(!is_panel_section("error"));
        assert!(!is_panel_section("page"));
        assert!(is_panel_section("elements"));
        assert_eq!(rest_value(&Value::String("ok".into())), "ok");
        assert_eq!(rest_value(&json!({"a": 1})), r#"{"a":1}"#);
    }
}
