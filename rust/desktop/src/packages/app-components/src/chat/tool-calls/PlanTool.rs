//! Port of `packages/app-components/src/chat/tool-calls/PlanTool.vue` (131 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/PlanTool.vue";
pub const TS_LINES: usize = 131;

pub const TS_FUNCTIONS: &[&str] = &["planPath", "canExpand"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
    pub resolveFilePath: Value,
    pub resolveImage: Value,
}

pub fn plan_path(tool: &ToolCall) -> Option<&str> {
    if let Some(plan) = tool.plan.as_ref() {
        if !plan.path.is_empty() {
            return Some(plan.path.as_str());
        }
    }
    if !tool.planPath.is_empty() {
        Some(tool.planPath.as_str())
    } else {
        None
    }
}

pub fn can_expand(tool: &ToolCall) -> bool {
    tool.plan.is_some() || plan_path(tool).is_some() || !tool.output.is_empty()
}


use crate::packages::app_components::src::chat::tool_calls::useToolCard::{
    set_history_state_bool, use_history_state_bool,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanToolEvent {
    OpenPlanFile { path: String, content: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanToolState {
    pub tool: ToolCall,
    pub mobile: bool,
    pub locale: Locale,
    pub open: bool,
    pub events: Vec<PlanToolEvent>,
}

impl PlanToolState {
    pub fn new(tool: ToolCall, mobile: bool, locale: Locale) -> Self {
        let expandable = can_expand(&tool);
        let key = format!("tool:{}:open", tool.id);
        let open = use_history_state_bool(&key, tool.defaultExpanded);
        let _ = expandable;
        Self { tool, mobile, locale, open, events: Vec::new() }
    }

    pub fn sync_props(&mut self, tool: ToolCall, mobile: bool) {
        let previous_id = self.tool.id.clone();
        self.tool = tool;
        self.mobile = mobile;
        if previous_id != self.tool.id {
            self.open = use_history_state_bool(
                &format!("tool:{}:open", self.tool.id),
                self.tool.defaultExpanded,
            );
        }
        if self.tool.defaultExpanded {
            self.set_open(true);
        }
    }

    pub fn plan(&self) -> Option<&crate::packages::app_core::src::api::types::SessionPlan> {
        self.tool.plan.as_ref()
    }

    pub fn path(&self) -> Option<String> {
        self.plan()
            .map(|plan| plan.path.clone())
            .or_else(|| (!self.tool.planPath.is_empty()).then(|| self.tool.planPath.clone()))
    }

    pub fn can_expand(&self) -> bool {
        can_expand(&self.tool)
    }

    pub fn review_label(&self) -> Option<String> {
        let state = self.plan()?.review.state.as_str();
        if state.is_empty() {
            return None;
        }
        Some(t(self.locale, &format!("tools.plan.review.{state}")).to_string())
    }

    pub fn open_plan_file(&mut self) -> bool {
        let Some(path) = self.path() else {
            return false;
        };
        let content = self.plan().map(|plan| plan.plan.clone());
        self.events
            .push(PlanToolEvent::OpenPlanFile { path, content });
        true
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

pub fn plan_tool_el(
    tool: &ToolCall,
    open: bool,
    locale: Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let path = plan_path(tool).unwrap_or("").to_string();
    let review_label = tool
        .plan
        .as_ref()
        .map(|p| p.review.state.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| t(locale, &format!("tools.plan.review.{s}")).to_string());
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child("Plan"));
    if !path.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(path));
    }
    if let Some(label) = review_label {
        head = head.child(
            div()
                .flex_none()
                .rounded(px(6.))
                .bg(th.accent_soft)
                .px(px(6.))
                .py(px(1.))
                .text_size(px(11.))
                .text_color(th.accent)
                .child(label),
        );
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && can_expand(tool) {
        let lines: Vec<String> = if let Some(plan) = tool.plan.as_ref().filter(|p| !p.plan.is_empty()) {
            plan.plan.split('\n').map(str::to_string).collect()
        } else {
            tool.output.clone()
        };
        if !lines.is_empty() {
            root = root.child(super::OutputPanel::output_panel_el(&lines, "", th));
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::SessionPlan;

    #[core::prelude::v1::test]
    fn resolves_plan_path_and_expandability() {
        let mut tool = ToolCall::default();
        assert!(!can_expand(&tool));
        tool.planPath = "plan.md".into();
        assert_eq!(plan_path(&tool), Some("plan.md"));
        assert!(can_expand(&tool));
        let mut plan = SessionPlan::default();
        plan.path = "override.md".into();
        tool.plan = Some(plan);
        assert_eq!(plan_path(&tool), Some("override.md"));
    }
}
