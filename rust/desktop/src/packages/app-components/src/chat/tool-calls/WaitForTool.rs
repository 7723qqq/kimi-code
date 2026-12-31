//! Port of `packages/app-components/src/chat/tool-calls/WaitForTool.vue` (203 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value,
};
use crate::packages::app_core::src::lib::format_duration::format_duration_default;
use crate::packages::app_core::src::lib::parse_wait_for_result::{
    parseWaitForResult, WaitForResult,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/WaitForTool.vue";
pub const TS_LINES: usize = 203;

pub const TS_FUNCTIONS: &[&str] = &[
    "taskId",
    "statusBadgeVariant",
    "firstOutputLine",
    "waitedLabel",
    "canExpand",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn task_id(arg: &str) -> Option<String> {
    let d = parse_arg_record(arg)?;
    d.get("task_id")
        .and_then(str_value)
        .or_else(|| d.get("taskId").and_then(str_value))
        .map(str::to_string)
}

pub fn status_badge_variant(finished_status: Option<&str>) -> &'static str {
    match finished_status {
        Some("completed") => "success",
        Some("failed") | Some("lost") => "danger",
        Some("timed_out") | Some("killed") => "warning",
        _ => "neutral",
    }
}

pub fn first_output_line(output: &[String]) -> &str {
    output.iter().find(|l| !l.trim().is_empty()).map(String::as_str).unwrap_or("")
}

pub fn parse_result(status: &str, output: &[String]) -> Option<WaitForResult> {
    if status == "error" {
        None
    } else {
        parseWaitForResult(Some(output))
    }
}

pub fn waited_label(result: Option<&WaitForResult>, locale: &str) -> String {
    let Some(r) = result else {
        return String::new();
    };
    if r.status == "no_tasks" {
        return String::new();
    }
    format_duration_default(r.waited_ms, locale)
}


use crate::packages::app_components::src::chat::tool_calls::useToolCard::{
    set_history_state_bool, use_history_state_bool, use_tool_card,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use serde_json::Map;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitForDetailRow {
    Field {
        key: String,
        label: String,
        value: String,
        mono: bool,
    },
    RunningTasks {
        key: String,
        label: String,
        items: Vec<String>,
        more: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct WaitForToolState {
    pub tool: ToolCall,
    pub mobile: bool,
    pub locale: Locale,
    pub status: String,
    pub args: Option<Map<String, Value>>,
    pub has_output: bool,
    pub tool_name_label: String,
    pub open: bool,
}

impl WaitForToolState {
    pub fn new(tool: ToolCall, mobile: bool, locale: Locale) -> Self {
        let card_props = crate::packages::app_components::src::chat::tool_calls::useToolCard::ToolCardProps {
            tool: tool.clone(),
            mobile: Some(mobile),
        };
        let translator = |key: &str, _params: Option<&Map<String, Value>>| t(locale, key).to_string();
        let card = use_tool_card(&card_props, &translator);
        let can_expand = Self::can_expand_for(&tool, &card);
        let key = format!("tool:{}:open", tool.id);
        let open = use_history_state_bool(&key, tool.defaultExpanded && can_expand);
        Self {
            tool,
            mobile,
            locale,
            status: card.status,
            args: card.args,
            has_output: card.has_output,
            tool_name_label: card.tool_name_label,
            open,
        }
    }

    fn can_expand_for(
        tool: &crate::packages::app_core::src::client::types::ToolCall,
        _card: &crate::packages::app_components::src::chat::tool_calls::useToolCard::ToolCardModel,
    ) -> bool {
        let status = tool.status.as_str();
        let result = parse_result(status, &tool.output);
        details_for(tool, status, result.as_ref(), Locale::En).len() > 0 || !tool.output.is_empty()
    }

    pub fn sync_props(&mut self, tool: ToolCall, mobile: bool) {
        let previous_id = self.tool.id.clone();
        self.tool = tool;
        self.mobile = mobile;
        if self.tool.id != previous_id {
            self.status = self.tool.status.clone();
            self.args = parse_arg_record(&self.tool.arg);
            self.has_output = !self.tool.output.is_empty();
            let key = format!("tool:{}:open", self.tool.id);
            self.open = use_history_state_bool(&key, self.tool.defaultExpanded && self.can_expand());
        }
        if self.tool.defaultExpanded && self.can_expand() {
            self.open = true;
            set_history_state_bool(&format!("tool:{}:open", self.tool.id), true);
        }
    }

    pub fn task_id(&self) -> Option<String> {
        let args = self.args.as_ref()?;
        args.get("task_id")
            .and_then(str_value)
            .or_else(|| args.get("taskId").and_then(str_value))
            .map(str::to_string)
    }

    pub fn result(&self) -> Option<WaitForResult> {
        parse_result(&self.status, &self.tool.output)
    }

    pub fn finished_status_label(&self) -> String {
        let Some(status) = self
            .result()
            .and_then(|result| result.finished_status)
        else {
            return String::new();
        };
        let key = match status.as_str() {
            "completed" => "conversation.notification.status.completed",
            "failed" => "conversation.notification.status.failed",
            "timed_out" => "conversation.notification.status.timed_out",
            "killed" => "conversation.notification.status.killed",
            "lost" => "conversation.notification.status.lost",
            _ => return status,
        };
        t(self.locale, key).to_string()
    }

    pub fn status_badge_variant(&self) -> &'static str {
        status_badge_variant(
            self.result()
                .and_then(|result| result.finished_status)
                .as_deref(),
        )
    }

    pub fn first_output_line(&self) -> String {
        first_output_line(&self.tool.output).to_string()
    }

    pub fn headline(&self) -> String {
        if self.status == "running" {
            return match self.task_id() {
                Some(id) => t(self.locale, "tools.waitfor.waitingTask").replace("{id}", &id),
                None => t(self.locale, "tools.waitfor.waitingAny").to_string(),
            };
        }
        if self.status == "error" {
            return self.first_output_line();
        }
        let Some(result) = self.result() else {
            return self.task_id().unwrap_or_else(|| self.first_output_line());
        };
        match result.status.as_str() {
            "completed" => result
                .finished_description
                .or(result.task_id)
                .unwrap_or_default(),
            "timed_out" => {
                if result.running_count > 0.0 {
                    t(self.locale, "tools.waitfor.stillRunning")
                        .replace("{count}", &(result.running_count as i64).to_string())
                } else {
                    t(self.locale, "tools.waitfor.timedOut").to_string()
                }
            }
            "interrupted" => t(self.locale, "tools.waitfor.interrupted").to_string(),
            "no_tasks" => t(self.locale, "tools.waitfor.noTasks").to_string(),
            _ => String::new(),
        }
    }

    pub fn waited(&self) -> String {
        let Some(result) = self.result() else {
            return String::new();
        };
        if result.status == "no_tasks" {
            return String::new();
        }
        format_duration_default(result.waited_ms, self.locale.as_str())
    }

    pub fn chip(&self) -> String {
        let waited = self.waited();
        if !waited.is_empty() {
            waited
        } else {
            self.tool.timing.clone()
        }
    }

    pub fn details(&self) -> Vec<WaitForDetailRow> {
        let result = self.result();
        details_for(&self.tool, &self.status, result.as_ref(), self.locale)
    }

    pub fn can_expand(&self) -> bool {
        !self.details().is_empty() || self.has_output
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

fn details_for(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    status: &str,
    result: Option<&WaitForResult>,
    locale: Locale,
) -> Vec<WaitForDetailRow> {
    let Some(r) = result else {
        return Vec::new();
    };
    let completed = r.status == "completed";
    let waited = if r.status == "no_tasks" {
        String::new()
    } else {
        format_duration_default(r.waited_ms, locale.as_str())
    };
    let finished_label = r
        .finished_status
        .as_deref()
        .map(|status| match status {
            "completed" => "conversation.notification.status.completed",
            "failed" => "conversation.notification.status.failed",
            "timed_out" => "conversation.notification.status.timed_out",
            "killed" => "conversation.notification.status.killed",
            "lost" => "conversation.notification.status.lost",
            _ => "",
        })
        .map(|key| {
            if key.is_empty() {
                r.finished_status.clone().unwrap_or_default()
            } else {
                t(locale, key).to_string()
            }
        })
        .unwrap_or_default();
    let result_key = match r.status.as_str() {
        "completed" => "tools.waitfor.result.completed",
        "timed_out" => "tools.waitfor.timedOut",
        "interrupted" => "tools.waitfor.result.interrupted",
        _ => "tools.waitfor.noTasks",
    };
    let mut rows = vec![
        WaitForDetailRow::Field {
            key: "result".into(),
            label: t(locale, "tools.waitfor.field.result").to_string(),
            value: t(locale, result_key).to_string(),
            mono: false,
        },
        WaitForDetailRow::Field {
            key: "task".into(),
            label: t(locale, "tools.waitfor.field.task").to_string(),
            value: r.task_id.clone().unwrap_or_default(),
            mono: true,
        },
        WaitForDetailRow::Field {
            key: "taskStatus".into(),
            label: t(locale, "tools.waitfor.field.taskStatus").to_string(),
            value: if completed { finished_label } else { String::new() },
            mono: false,
        },
        WaitForDetailRow::Field {
            key: "description".into(),
            label: t(locale, "tools.waitfor.field.description").to_string(),
            value: if completed {
                r.finished_description.clone().unwrap_or_default()
            } else {
                String::new()
            },
            mono: false,
        },
        WaitForDetailRow::Field {
            key: "waited".into(),
            label: t(locale, "tools.waitfor.field.waited").to_string(),
            value: waited,
            mono: false,
        },
        WaitForDetailRow::Field {
            key: "timeout".into(),
            label: t(locale, "tools.waitfor.field.timeout").to_string(),
            value: r
                .timeout_ms
                .map(|timeout| format_duration_default(timeout, locale.as_str()))
                .unwrap_or_default(),
            mono: false,
        },
        WaitForDetailRow::Field {
            key: "finishedDuringWait".into(),
            label: t(locale, "tools.waitfor.field.finishedDuringWait").to_string(),
            value: if r.extra_count > 0 {
                r.extra_count.to_string()
            } else {
                String::new()
            },
            mono: false,
        },
        WaitForDetailRow::Field {
            key: "stillRunning".into(),
            label: t(locale, "tools.waitfor.field.stillRunning").to_string(),
            value: if r.running_count > 0.0 {
                (r.running_count as i64).to_string()
            } else {
                String::new()
            },
            mono: false,
        },
    ];
    if !r.running_samples.is_empty() {
        let remaining = r.running_count - r.running_samples.len() as f64;
        rows.push(WaitForDetailRow::RunningTasks {
            key: "runningTasks".into(),
            label: t(locale, "tools.waitfor.field.runningTasks").to_string(),
            items: r.running_samples.clone(),
            more: (remaining > 0.0).then(|| {
                t(locale, "tools.waitfor.moreRunning")
                    .replace("{count}", &(remaining as i64).to_string())
            }),
        });
    }
    rows.push(WaitForDetailRow::Field {
        key: "warning".into(),
        label: t(locale, "tools.waitfor.field.warning").to_string(),
        value: r.warning.clone().unwrap_or_default(),
        mono: false,
    });
    let _ = (tool, status);
    rows.into_iter()
        .filter(|row| match row {
            WaitForDetailRow::Field { value, .. } => !value.is_empty(),
            WaitForDetailRow::RunningTasks { .. } => true,
        })
        .collect()
}

pub fn wait_for_tool_el(
    tool: &ToolCall,
    open: bool,
    locale: Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let tid = task_id(&tool.arg).unwrap_or_default();
    let parsed = parse_result(&tool.status, &tool.output);
    let waited = waited_label(parsed.as_ref(), locale.as_str());
    let badge_color = match status_badge_variant(parsed.as_ref().map(|r| r.status.as_str())) {
        "success" => th.success,
        "danger" => th.danger,
        "warning" => th.warning,
        _ => th.faint,
    };
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child("WaitFor"));
    if !tid.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(tid));
    }
    if !waited.is_empty() {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(badge_color).child(waited));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !tool.output.is_empty() {
        root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    root
}

fn running_tasks_row(running_count: usize, running_samples: &[String]) -> Option<(Vec<String>, usize)> {
    if running_samples.is_empty() {
        return None;
    }
    let remaining = running_count.saturating_sub(running_samples.len());
    Some((running_samples.to_vec(), remaining))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_waitfor_badge_variants_and_task_id() {
        assert_eq!(task_id(r#"{"taskId":"t-9"}"#), Some("t-9".into()));
        assert_eq!(status_badge_variant(Some("completed")), "success");
        assert_eq!(status_badge_variant(Some("failed")), "danger");
        assert_eq!(status_badge_variant(Some("timed_out")), "warning");
        assert_eq!(status_badge_variant(None), "neutral");
        assert_eq!(first_output_line(&[" ".into(), "done".into()]), "done");
    }
}
