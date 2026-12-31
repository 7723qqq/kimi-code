//! Port of `packages/app-components/src/chat/tool-calls/BashTool.vue` (221 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    arg_fallback_text, parse_arg_record, str_value,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_components::src::chat::tool_calls::useToolCard::{
    set_history_state_bool, use_history_state_bool,
};
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/BashTool.vue";
pub const TS_LINES: usize = 221;

pub const TS_FUNCTIONS: &[&str] = &["command", "cwd", "panelTitle", "canExpand", "canDetach"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn command(arg: &str) -> String {
    if let Some(d) = parse_arg_record(arg) {
        if let Some(cmd) = d
            .get("command")
            .and_then(str_value)
            .or_else(|| d.get("cmd").and_then(str_value))
            .or_else(|| d.get("script").and_then(str_value))
        {
            return cmd.trim().to_string();
        }
    }
    arg_fallback_text(arg).trim().to_string()
}

pub fn cwd(arg: &str) -> String {
    let Some(d) = parse_arg_record(arg) else {
        return String::new();
    };
    d.get("cwd")
        .and_then(str_value)
        .or_else(|| d.get("workdir").and_then(str_value))
        .or_else(|| d.get("directory").and_then(str_value))
        .unwrap_or("")
        .to_string()
}

pub fn panel_title(tool_name: &str) -> String {
    let trimmed = tool_name.trim();
    if trimmed.is_empty() {
        "Bash".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn can_expand(tool: &ToolCall) -> bool {
    !tool.output.is_empty() || tool.status == "running" || !command(&tool.arg).is_empty()
}

pub fn can_detach(tool: &ToolCall, detachable: bool) -> bool {
    tool.status == "running" && detachable
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BashToolEvent {
    Detach(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct BashToolState {
    pub tool: ToolCall,
    pub mobile: bool,
    pub locale: Locale,
    pub open: bool,
    pub command_wrap: bool,
    pub output_wrap: bool,
    pub ever_opened: bool,
    pub scrollbars_created: bool,
    pub events: Vec<BashToolEvent>,
}

impl BashToolState {
    pub fn new(tool: ToolCall, mobile: bool, locale: Locale) -> Self {
        let can_expand_value = can_expand(&tool);
        let open_key = format!("tool:{}:open", tool.id);
        let open = use_history_state_bool(&open_key, tool.defaultExpanded && can_expand_value);
        let command_wrap = use_history_state_bool(&format!("tool:{}:commandWrap", tool.id), false);
        let output_wrap = use_history_state_bool(&format!("tool:{}:outputWrap", tool.id), false);
        Self {
            tool,
            mobile,
            locale,
            open,
            command_wrap,
            output_wrap,
            ever_opened: open,
            scrollbars_created: false,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, tool: ToolCall, mobile: bool) {
        let previous_id = self.tool.id.clone();
        let key_matches = previous_id == tool.id;
        self.tool = tool;
        self.mobile = mobile;
        if !key_matches {
            self.open = use_history_state_bool(
                &format!("tool:{}:open", self.tool.id),
                self.tool.defaultExpanded && self.can_expand(),
            );
            self.command_wrap =
                use_history_state_bool(&format!("tool:{}:commandWrap", self.tool.id), false);
            self.output_wrap =
                use_history_state_bool(&format!("tool:{}:outputWrap", self.tool.id), false);
            self.ever_opened = self.open;
        }
        if self.tool.defaultExpanded && self.can_expand() {
            self.set_open(true);
        }
    }

    pub fn status(&self) -> &str {
        self.tool.status.as_str()
    }

    pub fn command_text(&self) -> String {
        command(&self.tool.arg)
    }

    pub fn cwd_text(&self) -> String {
        cwd(&self.tool.arg)
    }

    pub fn panel_title(&self) -> String {
        panel_title(&self.tool.name)
    }

    pub fn is_running(&self) -> bool {
        self.tool.status == "running"
    }

    pub fn has_output(&self) -> bool {
        !self.tool.output.is_empty()
    }

    pub fn output_text(&self) -> String {
        self.tool.output.join("\n")
    }

    pub fn can_expand(&self) -> bool {
        can_expand(&self.tool)
    }

    pub fn show_command(&self) -> bool {
        self.open || self.ever_opened
    }

    pub fn can_detach(&self, resolved_detachable: bool) -> bool {
        self.is_running() && resolved_detachable
    }

    pub fn set_open(&mut self, value: bool) {
        self.open = value;
        set_history_state_bool(&format!("tool:{}:open", self.tool.id), value);
        if value {
            self.ever_opened = true;
        }
    }

    pub fn toggle_open(&mut self) -> bool {
        if !self.can_expand() {
            return false;
        }
        self.set_open(!self.open);
        true
    }

    pub fn set_command_wrap(&mut self, value: bool) {
        self.command_wrap = value;
        set_history_state_bool(&format!("tool:{}:commandWrap", self.tool.id), value);
    }

    pub fn set_output_wrap(&mut self, value: bool) {
        self.output_wrap = value;
        set_history_state_bool(&format!("tool:{}:outputWrap", self.tool.id), value);
    }

    pub fn sync_scrollbars(&mut self, boxes_present: bool) -> bool {
        if !self.show_command() || !boxes_present {
            return false;
        }
        if !self.scrollbars_created {
            self.scrollbars_created = true;
            return true;
        }
        false
    }

    pub fn detach(&mut self, resolved_detachable: bool) -> Option<String> {
        if !self.can_detach(resolved_detachable) {
            return None;
        }
        let id = self.tool.id.clone();
        self.events.push(BashToolEvent::Detach(id.clone()));
        Some(id)
    }

    pub fn on_before_unmount(&mut self) {
        self.scrollbars_created = false;
    }
}

pub fn bash_tool_el(
    tool: &ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let cmd = command(&tool.arg);
    let dir = cwd(&tool.arg);
    let title = panel_title(&tool.name);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(title));
    if !cmd.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(cmd.clone()));
    }
    if !dir.is_empty() {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(dir.clone()));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && can_expand(tool) {
        let mut inner = div().flex().flex_col().gap(px(6.));
        if !cmd.is_empty() {
            inner = inner.child(
                div()
                    .rounded(px(6.))
                    .bg(th.well)
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(format!("$ {cmd}")),
            );
        }
        if !tool.output.is_empty() {
            inner = inner.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
        }
        let panel_props = super::ToolPanel::Props {
            title: panel_title(&tool.name),
            meta: dir,
            copyText: tool.output.join("\n"),
            flush: false,
            scroll: true,
            compact: true,
        };
        root = root.child(super::ToolPanel::tool_panel_el(
            &panel_props,
            false,
            th,
            None,
            None,
            inner.into_any_element(),
        ));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extracts_command_cwd_and_expand_flags() {
        assert_eq!(command(r#"{"command":" cargo test "}"#), "cargo test");
        assert_eq!(command(r#"{"cmd":"ls"}"#), "ls");
        assert_eq!(cwd(r#"{"workdir":"/repo"}"#), "/repo");
        assert_eq!(panel_title("  "), "Bash");
        let mut tool = ToolCall::default();
        tool.arg = r#"{"command":"pwd"}"#.into();
        tool.status = "running".into();
        assert!(can_expand(&tool));
        assert!(can_detach(&tool, true));
        assert!(!can_detach(&tool, false));
    }
}
