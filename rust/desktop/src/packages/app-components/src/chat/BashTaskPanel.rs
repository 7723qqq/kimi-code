//! Port of `packages/app-components/src/chat/BashTaskPanel.vue` (266 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::packages::app_core::src::client::types::AgentMember;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/BashTaskPanel.vue";
pub const TS_LINES: usize = 266;

pub const TS_FUNCTIONS: &[&str] = &[
    "command",
    "outputLines",
    "running",
    "showStatus",
    "markCopied",
    "emptyMessage",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const COPIED_RESET_MS: u64 = 1400;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub member: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopiedKind {
    Command,
    Output,
}

pub fn command(member: Option<&AgentMember>) -> Option<String> {
    let raw = member?.prompt.as_str();
    if raw.trim().is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

pub fn bash_task_panel_el(member: Option<&AgentMember>, th: Theme) -> Div {
    let mut root = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(6.));
    if let Some(cmd) = command(member) {
        root = root.child(
            div()
                .rounded(px(6.))
                .bg(th.well)
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(format!("$ {cmd}")),
        );
    }
    let lines = output_lines(member);
    if !lines.is_empty() {
        root = root.child(div().text_size(px(11.)).text_color(th.muted).child(lines.join("\n")));
    }
    root
}

pub fn output_lines(member: Option<&AgentMember>) -> Vec<String> {
    let Some(member) = member else {
        return Vec::new();
    };
    let cmd = command(Some(member));
    let placeholder = cmd.as_ref().map(|c| format!("$ {c}"));
    let mut seen = HashSet::new();
    let mut blocks = Vec::new();
    let joined = member.outputLines.join("\n");
    for raw in [member.text.as_str(), joined.as_str()] {
        let block = raw.trim();
        if block.is_empty() || seen.contains(block) {
            continue;
        }
        if placeholder.as_deref() == Some(block) {
            continue;
        }
        seen.insert(block.to_string());
        blocks.push(block.to_string());
    }
    blocks
        .into_iter()
        .flat_map(|b| b.split('\n').map(str::to_string).collect::<Vec<_>>())
        .collect()
}

pub fn running(member: Option<&AgentMember>) -> bool {
    member.is_some_and(|m| m.status == "running" && m.phase != "suspended")
}

pub fn suspended_reason(member: Option<&AgentMember>) -> Option<&str> {
    let m = member?;
    if m.phase == "suspended" && !m.suspendedReason.is_empty() {
        Some(m.suspendedReason.as_str())
    } else {
        None
    }
}

pub fn show_status(member: Option<&AgentMember>) -> bool {
    let Some(m) = member else {
        return false;
    };
    running(Some(m))
        || suspended_reason(Some(m)).is_some()
        || m.status == "failed"
        || m.status == "cancelled"
}

pub fn empty_message(output_unavailable: bool, is_running: bool) -> String {
    if output_unavailable {
        tr_en("tools.output.unavailable")
    } else if is_running {
        tr_en("tools.output.waiting")
    } else {
        tr_en("tools.output.empty")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BashTaskPanelState {
    pub identity: Option<String>,
    pub copied_for: Option<CopiedKind>,
}

impl BashTaskPanelState {
    pub fn set_identity(&mut self, next: Option<String>) {
        if self.identity != next {
            self.identity = next;
            self.copied_for = None;
        }
    }

    pub fn on_copy_finished(&mut self, owner: Option<&str>, ok: bool, kind: CopiedKind) {
        if ok && self.identity.as_deref() == owner {
            self.copied_for = Some(kind);
        }
    }

    pub fn on_copy_timer(&mut self) {
        self.copied_for = None;
    }

    pub fn mark_copied(&mut self, kind: CopiedKind) {
        self.copied_for = Some(kind);
    }

    pub fn set_scroller(&mut self, _has_scroller: bool) -> bool {
        _has_scroller
    }

    pub fn jump_to_bottom(&self) -> bool {
        true
    }

    pub fn copy_command(&mut self, member: Option<&AgentMember>, owner: Option<&str>, ok: bool) -> Option<String> {
        let cmd = command(member)?;
        self.on_copy_finished(owner, ok, CopiedKind::Command);
        Some(cmd)
    }

    pub fn copy_output(&mut self, member: Option<&AgentMember>, owner: Option<&str>, ok: bool) -> Option<String> {
        let lines = output_lines(member);
        if lines.is_empty() {
            return None;
        }
        self.on_copy_finished(owner, ok, CopiedKind::Output);
        Some(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn dedupes_output_skips_placeholder_and_gates_copy_feedback() {
        let mut m = AgentMember::default();
        m.id = "b1".into();
        m.prompt = "ls -la".into();
        m.text = "$ ls -la".into();
        m.outputLines = vec!["a".into(), "b".into()];
        m.status = "running".into();
        assert_eq!(command(Some(&m)), Some("ls -la".into()));
        assert_eq!(output_lines(Some(&m)), vec!["a", "b"]);
        assert!(running(Some(&m)));
        assert!(show_status(Some(&m)));

        let mut state = BashTaskPanelState::default();
        state.set_identity(Some("b1".into()));
        state.on_copy_finished(Some("b1"), true, CopiedKind::Command);
        assert_eq!(state.copied_for, Some(CopiedKind::Command));
        state.set_identity(Some("b2".into()));
        assert_eq!(state.copied_for, None);
    }
}
