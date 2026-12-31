//! Port of `packages/app-components/src/chat/tool-calls/CronTool.vue` (190 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value,
};
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use crate::packages::app_core::src::lib::parse_cron_tool_result::{
    parseCronCreateResult, parseCronDeleteResult, parseCronListResult,
};
use crate::packages::app_core::src::lib::cron_schedule::humanize_cron_schedule_for_locale;
use crate::packages::app_core::src::lib::format_zoned_date_time::format_zoned_date_time;
use crate::packages::app_core::src::lib::tool_text::{toolLabel, toolSummary};
use crate::packages::app_components::src::chat::tool_calls::useToolCard::{
    set_history_state_bool, use_history_state_bool,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/CronTool.vue";
pub const TS_LINES: usize = 190;

pub const TS_FUNCTIONS: &[&str] = &["promptArg", "promptPreview", "isParsed"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn prompt_arg(arg: &str) -> String {
    parse_arg_record(arg)
        .and_then(|d| d.get("prompt").and_then(str_value).map(str::to_string))
        .unwrap_or_default()
}

pub fn prompt_preview(value: Option<&str>) -> String {
    let Some(v) = value.filter(|s| !s.is_empty()) else {
        return String::new();
    };
    match serde_json::from_str::<Value>(v) {
        Ok(Value::String(s)) => s,
        _ => v.to_string(),
    }
}

pub fn is_parsed(tool_name: &str, status: &str, output: &[String]) -> bool {
    if status != "ok" {
        return false;
    }
    match normalizeToolName(tool_name).as_str() {
        "croncreate" => parseCronCreateResult(Some(output)).is_some(),
        "crondelete" => parseCronDeleteResult(Some(output)).is_some(),
        "cronlist" => parseCronListResult(Some(output)).is_some(),
        _ => false,
    }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CronDetailRow {
    pub key: String,
    pub value: String,
    pub mono: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CronToolState {
    pub tool: ToolCall,
    pub mobile: bool,
    pub locale: Locale,
    pub open: bool,
    pub cron_context: Option<CronJobFields>,
}

fn cron_translate(locale: Locale, key: &str, params: Option<&serde_json::Map<String, Value>>) -> String {
    let mut out = t(locale, key).to_string();
    if let Some(params) = params {
        for (name, value) in params {
            let text = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
            out = out.replace(&format!("{{{name}}}"), &text);
        }
    }
    out
}

impl CronToolState {
    pub fn new(tool: ToolCall, mobile: bool, locale: Locale) -> Self {
        let mut state = Self {
            tool,
            mobile,
            locale,
            open: false,
            cron_context: None,
        };
        let can_expand = state.can_expand();
        let key = format!("tool:{}:open", state.tool.id);
        state.open = use_history_state_bool(&key, state.tool.defaultExpanded && can_expand);
        state
    }

    pub fn sync_props(&mut self, tool: ToolCall, mobile: bool) {
        let previous = self.tool.id.clone();
        self.tool = tool;
        self.mobile = mobile;
        if previous != self.tool.id {
            let can_expand = self.can_expand();
            self.open = use_history_state_bool(
                &format!("tool:{}:open", self.tool.id),
                self.tool.defaultExpanded && can_expand,
            );
        }
        if self.tool.defaultExpanded && self.can_expand() {
            self.open = true;
            set_history_state_bool(&format!("tool:{}:open", self.tool.id), true);
        }
    }

    pub fn status(&self) -> &str {
        self.tool.status.as_str()
    }

    pub fn kind(&self) -> String {
        normalizeToolName(&self.tool.name)
    }

    pub fn args(&self) -> Option<serde_json::Map<String, Value>> {
        parse_arg_record(&self.tool.arg)
    }

    pub fn prompt_arg(&self) -> String {
        self.args()
            .and_then(|args| args.get("prompt").and_then(str_value).map(str::to_string))
            .unwrap_or_default()
    }

    pub fn summary(&self) -> String {
        let translator = |key: &str, params: Option<&serde_json::Map<String, Value>>| {
            cron_translate(self.locale, key, params)
        };
        toolSummary(&translator, &self.tool.name, &self.tool.arg, false)
    }

    pub fn summary_full(&self) -> String {
        let translator = |key: &str, params: Option<&serde_json::Map<String, Value>>| {
            cron_translate(self.locale, key, params)
        };
        toolSummary(&translator, &self.tool.name, &self.tool.arg, true)
    }

    pub fn tool_label(&self) -> String {
        let translator = |key: &str, params: Option<&serde_json::Map<String, Value>>| {
            cron_translate(self.locale, key, params)
        };
        toolLabel(&translator, &self.tool.name, Some(&self.tool.arg))
    }

    pub fn created(&self) -> Option<CronJobFields> {
        if self.status() == "ok" && self.kind() == "croncreate" {
            parseCronCreateResult(Some(&self.tool.output))
        } else {
            None
        }
    }

    pub fn deleted(&self) -> Option<CronJobFields> {
        if self.status() == "ok" && self.kind() == "crondelete" {
            parseCronDeleteResult(Some(&self.tool.output))
        } else {
            None
        }
    }

    pub fn list(&self) -> Option<CronListResult> {
        if self.status() == "ok" && self.kind() == "cronlist" {
            parseCronListResult(Some(&self.tool.output))
        } else {
            None
        }
    }

    pub fn schedule_text(&self, cron: &str, recurring: bool) -> String {
        humanize_cron_schedule_for_locale(self.locale, cron, recurring).unwrap_or_default()
    }

    pub fn next_fire_text(&self, value: &str) -> String {
        if value.is_empty() || value == "null" {
            return "—".to_string();
        }
        format_zoned_date_time(self.locale.as_str(), value)
    }

    pub fn details(&self) -> Vec<CronDetailRow> {
        let deleted = self.deleted();
        let fields: Option<CronJobFields> = if deleted.is_some() {
            self.cron_context.clone().or(deleted.clone())
        } else {
            self.created()
        };
        let Some(f) = fields else {
            return Vec::new();
        };
        let get = |key: &str| f.get(key).cloned().unwrap_or_default();
        let cron = get("cron");
        let recurring = f.get("recurring").map(String::as_str);
        let recurring_text = match recurring {
            Some("false") => t(self.locale, "tools.cron.recurring.no").to_string(),
            Some(_) => t(self.locale, "tools.cron.recurring.yes").to_string(),
            None => String::new(),
        };
        let prompt = if deleted.is_some() {
            get("prompt")
        } else {
            self.prompt_arg()
        };
        let next_fire = if deleted.is_some() {
            String::new()
        } else {
            self.next_fire_text(&get("nextFireAt"))
        };
        let rows = vec![
            CronDetailRow { key: "id".into(), value: get("id"), mono: true },
            CronDetailRow { key: "cron".into(), value: cron.clone(), mono: true },
            CronDetailRow {
                key: "schedule".into(),
                value: if cron.is_empty() {
                    String::new()
                } else {
                    self.schedule_text(&cron, recurring != Some("false"))
                },
                mono: false,
            },
            CronDetailRow { key: "prompt".into(), value: prompt, mono: false },
            CronDetailRow { key: "recurring".into(), value: recurring_text, mono: false },
            CronDetailRow { key: "nextFireAt".into(), value: next_fire, mono: false },
        ];
        rows.into_iter().filter(|row| !row.value.is_empty()).collect()
    }

    pub fn job_meta(&self, job: &CronJobFields) -> String {
        let get = |key: &str| job.get(key).cloned().unwrap_or_default();
        let cron = get("cron");
        let recurring_flag = job.get("recurring").map(String::as_str) != Some("false");
        let recurring = t(
            self.locale,
            if recurring_flag {
                "tools.cron.recurring.yes"
            } else {
                "tools.cron.recurring.no"
            },
        )
        .to_string();
        let schedule = self.schedule_text(&cron, recurring_flag);
        let next_fire = self.next_fire_text(&get("nextFireAt"));
        let stale = if job.get("stale").map(String::as_str) == Some("true") {
            t(self.locale, "conversation.cron.finalDelivery").to_string()
        } else {
            String::new()
        };
        [
            if !schedule.is_empty() { schedule } else { cron },
            recurring,
            next_fire,
            stale,
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }

    pub fn parsed(&self) -> bool {
        self.created().is_some() || self.deleted().is_some() || self.list().is_some()
    }

    pub fn has_output(&self) -> bool {
        !self.tool.output.is_empty()
    }

    pub fn show_args(&self) -> bool {
        !self.parsed() && !self.summary_full().is_empty() && self.summary_full() != self.summary()
    }

    pub fn can_expand(&self) -> bool {
        !self.details().is_empty()
            || self.list().is_some()
            || self.show_args()
            || (!self.parsed() && self.has_output())
    }

    pub fn set_open(&mut self, value: bool) {
        self.open = value;
        set_history_state_bool(&format!("tool:{}:open", self.tool.id), value);
    }

    pub fn toggle(&mut self) -> bool {
        if !self.can_expand() {
            return false;
        }
        self.set_open(!self.open);
        true
    }
}

pub fn cron_tool_el(
    tool: &ToolCall,
    open: bool,
    locale: Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let st = CronToolState::new(tool.clone(), false, locale);
    let summary = st.summary();
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(st.tool_label()));
    if !summary.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(summary));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && st.can_expand() {
        let rows = st.details();
        if !rows.is_empty() {
            let mut body = div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.sunken)
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.));
            for row in rows {
                body = body.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.))
                        .text_size(px(11.))
                        .child(div().flex_none().text_color(th.faint).child(row.key))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(row.value)),
                );
            }
            root = root.child(body);
        } else if st.has_output() {
            root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn unwraps_json_string_prompt_previews() {
        assert_eq!(prompt_arg(r#"{"prompt":"Run checks"}"#), "Run checks");
        assert_eq!(prompt_preview(Some(r#""hello""#)), "hello");
        assert_eq!(prompt_preview(Some("plain")), "plain");
        assert_eq!(prompt_preview(None), "");
        assert!(!is_parsed("croncreate", "error", &[]));
    }
}
