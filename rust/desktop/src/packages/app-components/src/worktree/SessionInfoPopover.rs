//! Port of `packages/app-components/src/worktree/SessionInfoPopover.vue` (133 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n::{self, Locale};
use crate::prelude::*;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/SessionInfoPopover.vue";
pub const TS_LINES: usize = 133;

pub const TS_FUNCTIONS: &[&str] = &["hasOutput", "copyLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const COPY_RESET_MS: u64 = 1500;

pub fn has_output(output: &str) -> bool {
    !output.trim().is_empty()
}

pub fn copy_label(copy_state: &str) -> String {
    match copy_state {
        "copied" => tr_en("worktreeSession.outputCopied"),
        "failed" => tr_en("worktreeSession.copyFailed"),
        _ => tr_en("worktreeSession.copyOutput"),
    }
}

use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};

pub fn copy_label_for(copy_state: &str, locale: Locale) -> String {
    let key = match copy_state {
        "copied" => "worktreeSession.outputCopied",
        "failed" => "worktreeSession.copyFailed",
        _ => "worktreeSession.copyOutput",
    };
    t(locale, key).to_string()
}

pub fn session_info_popover_el(
    props: &SessionInfoPopoverProps,
    copy_state: &str,
    locale: Locale,
    th: Theme,
) -> Div {
    let mut pop = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(props.title.clone()));
    if !props.body.is_empty() {
        pop = pop.child(div().text_size(px(12.)).text_color(th.muted).child(props.body.clone()));
    }
    if has_output(&props.output) {
        pop = pop
            .child(
                div()
                    .rounded(px(7.))
                    .bg(th.sunken)
                    .p(px(8.))
                    .text_size(px(11.))
                    .text_color(th.text)
                    .child(props.output.clone()),
            )
            .child(div().text_size(px(11.)).text_color(th.accent).child(copy_label_for(copy_state, locale)));
    }
    pop
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionInfoPopoverProps {
    pub title: String,
    pub body: String,
    pub output: String,
    pub busy: bool,
    pub label: Option<String>,
}

pub trait SessionInfoPopoverHost {
    fn copy_text_to_clipboard(&mut self, text: &str) -> bool;
    fn now_ms(&self) -> f64;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopSessionInfoPopoverHost {
    pub last_copied: Option<String>,
}

impl SessionInfoPopoverHost for DesktopSessionInfoPopoverHost {
    fn copy_text_to_clipboard(&mut self, text: &str) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
}

#[derive(Clone, Debug)]
pub struct SessionInfoPopoverState {
    pub props: SessionInfoPopoverProps,
    pub menu: AnchoredMenu,
    pub copy_state: String,
    pub copy_deadline: Option<f64>,
}

impl Default for SessionInfoPopoverState {
    fn default() -> Self {
        Self {
            props: SessionInfoPopoverProps::default(),
            menu: AnchoredMenu::new(),
            copy_state: "idle".into(),
            copy_deadline: None,
        }
    }
}

impl SessionInfoPopoverState {
    pub fn new(props: SessionInfoPopoverProps) -> Self {
        Self { props, ..Self::default() }
    }

    pub fn sync_props(&mut self, props: SessionInfoPopoverProps) {
        self.props = props;
    }

    pub fn has_output(&self) -> bool {
        has_output(&self.props.output)
    }

    pub fn toggle(&mut self, dom: &mut dyn AnchoredMenuDom, trigger: u64, rect: MenuRect) -> bool {
        self.menu.toggle_anchored(trigger, rect, true, dom);
        self.menu.open
    }

    pub fn close(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.menu.close(dom);
    }

    pub fn copy_output(&mut self, host: &mut dyn SessionInfoPopoverHost) -> bool {
        let ok = host.copy_text_to_clipboard(&self.props.output);
        self.copy_state = if ok { "copied" } else { "failed" }.to_string();
        self.copy_deadline = Some(host.now_ms() + COPY_RESET_MS as f64);
        ok
    }

    pub fn copy_label(&self, locale: Locale) -> String {
        copy_label_for(&self.copy_state, locale)
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self.copy_deadline.is_some_and(|deadline| deadline <= now_ms) {
            self.copy_state = "idle".into();
            self.copy_deadline = None;
            return true;
        }
        false
    }

    pub fn on_before_unmount(&mut self) {
        self.copy_deadline = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_non_empty_output() {
        assert!(!has_output("  \n "));
        assert!(has_output("fatal: not a git repo"));
    }
}
