//! Port of `apps/desktop/src/renderer/lib/terminalCloseGuard.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::Cell;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/terminalCloseGuard.ts";
pub const TS_LINES: usize = 44;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosingTerminalTab {
    pub id: String,
    pub title: String,
    pub pty_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProcess {
    pub binary: String,
    pub pid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalActivity {
    pub id: String,
    pub state: String,
    pub processes: Vec<TerminalProcess>,
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmOptions {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub cancel_label: String,
    pub variant: String,
}

pub struct TerminalCloseGuard {
    inspect: Box<dyn Fn(&[String]) -> Vec<TerminalActivity>>,
    confirm: Box<dyn Fn(&ConfirmOptions) -> bool>,
    t: Box<dyn Fn(&str) -> String>,
    pending: Cell<bool>,
}

impl TerminalCloseGuard {
    pub fn new(
        inspect: impl Fn(&[String]) -> Vec<TerminalActivity> + 'static,
        confirm: impl Fn(&ConfirmOptions) -> bool + 'static,
        t: impl Fn(&str) -> String + 'static,
    ) -> Self {
        Self { inspect: Box::new(inspect), confirm: Box::new(confirm), t: Box::new(t), pending: Cell::new(false) }
    }

    pub fn check(&self, tabs: &[ClosingTerminalTab]) -> bool {
        if self.pending.get() {
            return false;
        }
        let terminals: Vec<&ClosingTerminalTab> = tabs.iter().filter(|tab| tab.pty_id.is_some()).collect();
        if terminals.is_empty() {
            return true;
        }
        self.pending.set(true);
        let result = (|| {
            let ids: Vec<String> = terminals.iter().map(|t| t.pty_id.clone().unwrap()).collect();
            let activity = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.inspect)(&ids))).unwrap_or_default();
            let mut blocked: Vec<String> = Vec::new();
            for tab in &terminals {
                let state = activity.iter().find(|item| Some(&item.id) == tab.pty_id.as_ref());
                let state_name = state.map(|s| s.state.as_str()).unwrap_or("");
                if state_name == "idle" || state_name == "exited" {
                    continue;
                }
                let processes = if state_name == "busy" {
                    state
                        .map(|s| s.processes.iter().map(|p| format!("{} (PID {})", p.binary, p.pid)).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default()
                } else {
                    (self.t)("terminal.closeUnknown")
                };
                let mut entry = format!("{}\n{}", tab.title, processes);
                if let Some(cwd) = state.and_then(|s| s.cwd.as_ref()) {
                    if !cwd.is_empty() {
                        entry.push('\n');
                        entry.push_str(cwd);
                    }
                }
                blocked.push(entry);
            }
            if blocked.is_empty() {
                return true;
            }
            let options = ConfirmOptions {
                title: (self.t)("terminal.closeRunningTitle"),
                message: format!("{}\n\n{}", (self.t)("terminal.closeRunningMessage"), blocked.join("\n\n")),
                confirm_label: (self.t)("terminal.closeRunningConfirm"),
                cancel_label: (self.t)("common.cancel"),
                variant: "danger".to_string(),
            };
            (self.confirm)(&options)
        })();
        self.pending.set(false);
        result
    }
}

pub fn create_terminal_close_guard(
    inspect: impl Fn(&[String]) -> Vec<TerminalActivity> + 'static,
    confirm: impl Fn(&ConfirmOptions) -> bool + 'static,
    t: impl Fn(&str) -> String + 'static,
) -> TerminalCloseGuard {
    TerminalCloseGuard::new(inspect, confirm, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn skips_idle_and_prompts_for_running() {
        let guard = TerminalCloseGuard::new(
            |_| vec![
                TerminalActivity { id: "p1".into(), state: "busy".into(), processes: vec![TerminalProcess { binary: "vim".into(), pid: 42 }], cwd: Some("/tmp".into()) },
            ],
            |opts| {
                assert!(opts.message.contains("vim (PID 42)"));
                assert!(opts.message.contains("/tmp"));
                opts.variant == "danger"
            },
            |key| key.to_string(),
        );
        let tab = ClosingTerminalTab { id: "t1".into(), title: "zsh".into(), pty_id: Some("p1".into()) };
        assert!(guard.check(&[tab.clone()]));
        let guard2 = TerminalCloseGuard::new(|_| vec![], |_| false, |k| k.to_string());
        let plain = ClosingTerminalTab { id: "t2".into(), title: "x".into(), pty_id: None };
        assert!(guard2.check(&[plain]));
    }
}