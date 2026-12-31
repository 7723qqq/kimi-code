//! Port of `packages/app-components/src/composer/ShellCommandDialog.vue` (129 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;
use crate::prelude::*;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ShellCommandDialog.vue";
pub const TS_LINES: usize = 129;

pub const TS_FUNCTIONS: &[&str] = &["output", "closeAction"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub open: bool,
    pub command: String,
    pub status: String,
    pub stdout: String,
    pub stderr: String,
    pub isError: bool,
    pub backgrounded: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellDialogCloseAction {
    Cancel,
    Close,
}

pub fn output(props: &Props) -> String {
    if let Some(err) = props.error.as_deref().filter(|s| !s.is_empty()) {
        return err.to_string();
    }
    let out = props.stdout.trim_end();
    let err = props.stderr.trim_end();
    if !out.is_empty() && !err.is_empty() {
        format!("{out}\n{err}")
    } else if !out.is_empty() {
        out.to_string()
    } else if !err.is_empty() {
        err.to_string()
    } else if props.isError {
        tr_en("composer.shellExitError")
    } else {
        tr_en("composer.shellNoOutput")
    }
}

pub fn close_action(status: &str) -> ShellDialogCloseAction {
    if status == "running" {
        ShellDialogCloseAction::Cancel
    } else {
        ShellDialogCloseAction::Close
    }
}

pub fn shell_command_dialog_el(props: &Props, th: Theme) -> Div {
    let text = output(props);
    div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .rounded(px(6.))
                .bg(th.well)
                .px(px(8.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(format!("$ {}", props.command)),
        )
        .child(
            div()
                .rounded(px(6.))
                .bg(th.sunken)
                .p(px(8.))
                .text_size(px(11.))
                .text_color(if props.isError { th.danger } else { th.muted })
                .child(text),
        )
}

fn on_close(status: &str) -> &'static str {
    if status == "running" { "cancel" } else { "close" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn merges_stdout_stderr_and_chooses_cancel_while_running() {
        let props = Props {
            stdout: "out  ".into(),
            stderr: "err\n".into(),
            status: "done".into(),
            ..Default::default()
        };
        assert_eq!(output(&props), "out\nerr");
        assert_eq!(close_action("running"), ShellDialogCloseAction::Cancel);
        assert_eq!(close_action("done"), ShellDialogCloseAction::Close);

        let with_err = Props { error: Some("boom".into()), ..props };
        assert_eq!(output(&with_err), "boom");
    }
}
