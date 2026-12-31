//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserLiveEntry.vue` (88 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
    browser_tool_receipt, browser_tool_source_from_tool_call, browser_tool_tab, is_browser_tool,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserLiveEntry.vue";
pub const TS_LINES: usize = 88;

pub const TS_FUNCTIONS: &[&str] = &["browserTools", "activeAgentId", "latestReceiptId", "isHidden"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
}

pub fn is_hidden(state_present: bool, visible: bool) -> bool {
    state_present && !visible
}

pub fn browser_tools(tools: &[ToolCall]) -> Vec<&ToolCall> {
    tools.iter().filter(|t| is_browser_tool(&t.name)).collect()
}

pub fn active_agent_id<'a>(tools: &[&'a ToolCall]) -> Option<&'a str> {
    let chosen = tools
        .iter()
        .rev()
        .find(|t| t.status == "running")
        .or_else(|| tools.last())?;
    (!chosen.agentId.is_empty()).then_some(chosen.agentId.as_str())
}

pub fn latest_receipt_id(
    tools: &[&ToolCall],
    agent_id: Option<&str>,
    tab_id: Option<&str>,
) -> Option<String> {
    for tool in tools.iter().rev() {
        let tool_agent = (!tool.agentId.is_empty()).then_some(tool.agentId.as_str());
        let src = browser_tool_source_from_tool_call(tool);
        if tool_agent != agent_id || browser_tool_tab(&src).as_deref() != tab_id {
            continue;
        }
        if let Some(id) = browser_tool_receipt(&src) {
            return Some(id);
        }
    }
    None
}

pub fn browser_live_entry_el(
    visible: bool,
    label: &str,
    receipt_id: Option<&str>,
    th: Theme,
) -> Div {
    if !visible {
        return div();
    }
    let mut row = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .child(div().flex_none().text_color(th.accent).child("◎"))
        .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(label.to_string()));
    if let Some(rid) = receipt_id.filter(|s| !s.is_empty()) {
        row = row.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(rid.to_string()));
    }
    row
}

fn show(session_id: Option<&str>, live_view_show: &mut dyn FnMut(&str)) {
    if let Some(sid) = session_id {
        live_view_show(sid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn picks_running_agent_and_gates_hidden_state() {
        assert!(!is_hidden(false, false));
        assert!(is_hidden(true, false));
        assert!(!is_hidden(true, true));
        let mut t1 = ToolCall::default();
        t1.agentId = "a1".into();
        t1.status = "running".into();
        let mut t2 = ToolCall::default();
        t2.agentId = "a2".into();
        t2.status = "ok".into();
        let list = [(&t1), (&t2)];
        assert_eq!(active_agent_id(&list), Some("a1"));
    }
}
