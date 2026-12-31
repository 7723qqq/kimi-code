//! Port of `packages/app-components/src/settings/HostTestResult.vue` (113 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/HostTestResult.vue";
pub const TS_LINES: usize = 113;

pub const TS_FUNCTIONS: &[&str] = &["copyDetail", "copyCommand"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const UPDATE_COMMAND: &str = "kimi upgrade";
pub const INSTALL_COMMAND: &str = "curl -fsSL https://code.kimi.com/kimi-code/install.sh | bash";
pub const COPY_FEEDBACK_MS: f64 = 1200.0;

pub fn command_for_failure(failure: Option<&str>) -> &'static str {
    match failure {
        Some("executor_not_found") => INSTALL_COMMAND,
        Some("executor_outdated") => UPDATE_COMMAND,
        _ => "",
    }
}

pub fn host_test_result_el(state: &str, reason: &str, th: Theme) -> Div {
    let ok = state == "ok" || state == "ready";
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if ok { th.success_bd } else { th.danger_bd })
        .bg(if ok { th.success_soft } else { th.danger_soft })
        .px(px(10.))
        .py(px(6.))
        .text_size(px(12.))
        .text_color(if ok { th.success } else { th.danger })
        .child(reason.to_string())
}

pub fn command_label_key(failure: Option<&str>) -> &'static str {
    if failure == Some("executor_not_found") {
        "settings.hosts.copyInstallCommand"
    } else {
        "settings.hosts.copyUpdateCommand"
    }
}

pub trait HostTestResultHost {
    fn copy_text_to_clipboard(&mut self, text: &str) -> bool;
}

pub struct DesktopHostTestResultHost<'a> {
    pub app: &'a mut App,
}

impl HostTestResultHost for DesktopHostTestResultHost<'_> {
    fn copy_text_to_clipboard(&mut self, text: &str) -> bool {
        self.app.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        true
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostTestResultProps {
    pub state: String,
    pub endpoint: String,
    pub failure: Option<String>,
    pub reason: Option<String>,
    pub hint: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostTestResultState {
    pub props: HostTestResultProps,
    pub copied: bool,
    pub command_copied: bool,
    pub copied_deadline: Option<f64>,
    pub command_copied_deadline: Option<f64>,
    pub disposed: bool,
}

impl Default for HostTestResultState {
    fn default() -> Self {
        Self::new(HostTestResultProps::default())
    }
}

impl HostTestResultState {
    pub fn new(props: HostTestResultProps) -> Self {
        Self {
            props,
            copied: false,
            command_copied: false,
            copied_deadline: None,
            command_copied_deadline: None,
            disposed: false,
        }
    }

    pub fn command(&self) -> &'static str {
        command_for_failure(self.props.failure.as_deref())
    }

    pub fn command_label_key(&self) -> &'static str {
        command_label_key(self.props.failure.as_deref())
    }

    pub fn sync_props(&mut self, props: HostTestResultProps) {
        let changed = self.props.state != props.state
            || self.props.endpoint != props.endpoint
            || self.props.failure != props.failure
            || self.props.reason != props.reason
            || self.props.detail != props.detail;
        self.props = props;
        if changed {
            self.command_copied = false;
            self.command_copied_deadline = None;
        }
    }

    pub fn copy_detail(&mut self, host: &mut dyn HostTestResultHost, now_ms: f64) -> bool {
        let text = self.props.detail.clone().unwrap_or_default();
        if !host.copy_text_to_clipboard(&text) {
            return false;
        }
        self.copied = true;
        self.copied_deadline = Some(now_ms + COPY_FEEDBACK_MS);
        true
    }

    pub fn copy_command(&mut self, host: &mut dyn HostTestResultHost, now_ms: f64) -> bool {
        if !host.copy_text_to_clipboard(self.command()) {
            return false;
        }
        self.command_copied = true;
        self.command_copied_deadline = Some(now_ms + COPY_FEEDBACK_MS);
        true
    }

    pub fn tick(&mut self, now_ms: f64) {
        if self.copied_deadline.is_some_and(|deadline| deadline <= now_ms) {
            self.copied = false;
            self.copied_deadline = None;
        }
        if self
            .command_copied_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.command_copied = false;
            self.command_copied_deadline = None;
        }
    }

    pub fn on_unmounted(&mut self) {
        self.disposed = true;
        self.copied = false;
        self.command_copied = false;
        self.copied_deadline = None;
        self.command_copied_deadline = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        allow: bool,
        copied: Vec<String>,
    }

    impl HostTestResultHost for Host {
        fn copy_text_to_clipboard(&mut self, text: &str) -> bool {
            if !self.allow {
                return false;
            }
            self.copied.push(text.to_string());
            true
        }
    }

    #[core::prelude::v1::test]
    fn maps_host_failure_to_remediation_command() {
        assert_eq!(command_for_failure(Some("executor_not_found")), INSTALL_COMMAND);
        assert_eq!(command_for_failure(Some("executor_outdated")), UPDATE_COMMAND);
        assert_eq!(command_for_failure(Some("auth_failed")), "");
        assert_eq!(command_label_key(Some("executor_not_found")), "settings.hosts.copyInstallCommand");
        assert_eq!(command_label_key(Some("executor_outdated")), "settings.hosts.copyUpdateCommand");
    }

    #[core::prelude::v1::test]
    fn copies_detail_and_command_with_timed_feedback_and_reset() {
        let mut host = Host { allow: true, copied: Vec::new() };
        let mut state = HostTestResultState::new(HostTestResultProps {
            state: "failed".into(),
            endpoint: "host".into(),
            failure: Some("executor_not_found".into()),
            detail: Some("log text".into()),
            ..Default::default()
        });
        assert_eq!(state.command(), INSTALL_COMMAND);
        assert!(state.copy_detail(&mut host, 1000.0));
        assert!(state.copied);
        assert_eq!(state.copied_deadline, Some(2200.0));
        assert_eq!(host.copied[0], "log text");
        state.tick(2199.0);
        assert!(state.copied);
        state.tick(2200.0);
        assert!(!state.copied);

        assert!(state.copy_command(&mut host, 3000.0));
        assert!(state.command_copied);
        assert_eq!(host.copied[1], INSTALL_COMMAND);

        state.sync_props(HostTestResultProps {
            state: "failed".into(),
            endpoint: "host".into(),
            failure: Some("executor_outdated".into()),
            ..Default::default()
        });
        assert!(!state.command_copied);
        assert_eq!(state.command(), UPDATE_COMMAND);
        assert_eq!(state.command_label_key(), "settings.hosts.copyUpdateCommand");

        host.allow = false;
        assert!(!state.copy_detail(&mut host, 4000.0));
        assert!(state.copy_command(&mut host, 4000.0) == false);
        state.copy_command(&mut Host { allow: true, copied: Vec::new() }, 5000.0);
        state.on_unmounted();
        assert!(state.disposed);
        assert!(!state.copied && !state.command_copied);
    }
}
