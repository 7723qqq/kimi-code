//! Port of `packages/app-components/src/chat/tool-calls/AgentTool.vue` (204 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/AgentTool.vue";
pub const TS_LINES: usize = 204;

pub const TS_FUNCTIONS: &[&str] = &[
    "parseAgentInput",
    "displayStatus",
    "modelLine",
    "headline",
    "doneCount",
    "canDetach",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentInput {
    pub description: Option<String>,
    pub subagent_type: Option<String>,
    pub run_in_background: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn parse_agent_input(arg: &str) -> AgentInput {
    if arg.is_empty() {
        return AgentInput::default();
    }
    let Ok(val) = serde_json::from_str::<Value>(arg) else {
        return AgentInput::default();
    };
    let Some(obj) = val.as_object() else {
        return AgentInput::default();
    };
    AgentInput {
        description: obj.get("description").and_then(Value::as_str).map(str::to_string),
        subagent_type: obj.get("subagent_type").and_then(Value::as_str).map(str::to_string),
        run_in_background: obj.get("run_in_background").and_then(Value::as_bool) == Some(true),
    }
}

pub fn display_status<'a>(tool_status: &'a str, task_state: Option<&str>) -> &'a str {
    match task_state {
        Some("run") => "running",
        Some("done") => "ok",
        Some("fail") => "error",
        Some("cancelled") => "cancelled",
        _ => tool_status,
    }
}

pub fn model_line(
    agent_type: Option<&str>,
    model_display: Option<&str>,
    effort: Option<&str>,
) -> String {
    [agent_type, model_display, effort]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn headline(run_in_background: bool) -> String {
    if run_in_background {
        tr_en("tools.agent.backgroundAgent")
    } else {
        tr_en("tools.agent.foregroundAgent")
    }
}

pub fn done_count(display_status: &str) -> usize {
    usize::from(display_status == "ok")
}

pub fn can_detach(run_in_background: bool, tool_status: &str, detachable: bool) -> bool {
    !run_in_background && tool_status == "running" && detachable
}

pub fn agent_target<'a>(tool: &'a ToolCall, resolved: Option<&'a str>) -> Option<&'a str> {
    if !tool.agentId.is_empty() {
        Some(tool.agentId.as_str())
    } else {
        resolved
    }
}

pub fn agent_tool_el(
    tool: &ToolCall,
    open: bool,
    task_state: Option<&str>,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let input = parse_agent_input(&tool.arg);
    let st = display_status(&tool.status, task_state);
    let title = headline(input.run_in_background);
    let desc = input.description.clone().unwrap_or_default();
    let meta = model_line(input.subagent_type.as_deref(), None, None);
    let status_color = match st {
        "error" => th.danger,
        "running" => th.warning,
        "ok" => th.success,
        _ => th.faint,
    };
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(title));
    if !desc.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(desc));
    }
    if !meta.is_empty() {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(meta));
    }
    if st != "ok" {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(status_color).child(st.to_string()));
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

fn on_open_agent(agent_target: Option<&str>, open_agent: &mut dyn FnMut(&str)) {
    if let Some(target) = agent_target {
        open_agent(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_agent_args_and_resolves_status_and_detach() {
        let input = parse_agent_input(
            r#"{"description":"Audit code","subagent_type":"research","run_in_background":true}"#,
        );
        assert_eq!(input.description.as_deref(), Some("Audit code"));
        assert_eq!(input.subagent_type.as_deref(), Some("research"));
        assert!(input.run_in_background);
        assert_eq!(display_status("running", Some("done")), "ok");
        assert_eq!(display_status("running", Some("fail")), "error");
        assert_eq!(done_count("ok"), 1);
        assert_eq!(done_count("running"), 0);
        assert!(!can_detach(true, "running", true));
        assert!(can_detach(false, "running", true));
        assert_eq!(model_line(Some("research"), Some("K2"), Some("high")), "research · K2 · high");
    }
}
