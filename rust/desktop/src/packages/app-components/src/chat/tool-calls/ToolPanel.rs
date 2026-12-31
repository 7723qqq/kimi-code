//! Port of `packages/app-components/src/chat/tool-calls/ToolPanel.vue` (141 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/ToolPanel.vue";
pub const TS_LINES: usize = 141;

pub const TS_FUNCTIONS: &[&str] = &["showsHeader", "copyIconName"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const COPIED_RESET_MS: u64 = 1500;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub title: String,
    pub meta: String,
    pub copyText: String,
    pub flush: bool,
    pub scroll: bool,
    pub compact: bool,
}

pub fn shows_header(props: &Props, has_head_slot: bool, has_actions_slot: bool) -> bool {
    !props.title.is_empty()
        || !props.meta.is_empty()
        || !props.copyText.is_empty()
        || has_head_slot
        || has_actions_slot
}

pub fn copy_icon_name(copied: bool) -> &'static str {
    if copied {
        "check"
    } else {
        "copy"
    }
}


pub trait ToolPanelHost {
    fn copy_text_to_clipboard(&mut self, text: &str) -> bool;
    fn now_ms(&self) -> f64;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopToolPanelHost {
    pub last_copied: Option<String>,
}

impl ToolPanelHost for DesktopToolPanelHost {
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

#[derive(Clone, Debug, PartialEq)]
pub struct ToolPanelState {
    pub props: Props,
    pub copied: bool,
    pub reset_deadline: Option<f64>,
}

impl Default for ToolPanelState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            copied: false,
            reset_deadline: None,
        }
    }
}

impl ToolPanelState {
    pub fn new(props: Props) -> Self {
        Self { props, copied: false, reset_deadline: None }
    }

    pub fn sync_props(&mut self, props: Props) {
        self.props = props;
    }

    pub fn copy(&mut self, host: &mut dyn ToolPanelHost) -> bool {
        if self.props.copyText.is_empty() || !host.copy_text_to_clipboard(&self.props.copyText) {
            return false;
        }
        self.copied = true;
        self.reset_deadline = Some(host.now_ms() + COPIED_RESET_MS as f64);
        true
    }

    pub fn copy_icon_name(&self) -> &'static str {
        copy_icon_name(self.copied)
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self.reset_deadline.is_some_and(|deadline| deadline <= now_ms) {
            self.copied = false;
            self.reset_deadline = None;
            return true;
        }
        false
    }
}

pub fn tool_panel_el(
    props: &Props,
    copied: bool,
    th: Theme,
    head_slot: Option<AnyElement>,
    actions_slot: Option<AnyElement>,
    body: AnyElement,
) -> Div {
    let has_head = head_slot.is_some();
    let has_actions = actions_slot.is_some();
    let mut root = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .flex()
        .flex_col();
    if shows_header(props, has_head, has_actions) {
        let mut head = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .border_b(px(1.))
            .border_color(th.line)
            .px(px(10.))
            .py(px(if props.compact { 4. } else { 6. }))
            .text_size(px(11.));
        let mut left = div().flex().flex_row().items_center().gap(px(8.)).min_w_0();
        if !props.title.is_empty() {
            left = left.child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(props.title.clone()),
            );
        }
        if !props.meta.is_empty() {
            left = left.child(div().text_color(th.faint).truncate().child(props.meta.clone()));
        }
        if let Some(slot) = head_slot {
            left = left.child(slot);
        }
        head = head.child(left);
        let mut right = div().flex().flex_row().items_center().gap(px(6.)).flex_none();
        if !props.copyText.is_empty() {
            right = right.child(
                div()
                    .text_size(px(11.))
                    .text_color(if copied { th.success } else { th.muted })
                    .child(copy_icon_name(copied).to_string()),
            );
        }
        if let Some(slot) = actions_slot {
            right = right.child(slot);
        }
        head = head.child(right);
        root = root.child(head);
    }
    let mut content = div().child(body);
    if !props.flush {
        content = content.p(px(if props.compact { 6. } else { 8. }));
    }
    root.child(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn determines_header_visibility_and_copy_icon() {
        let props = Props::default();
        assert!(!shows_header(&props, false, false));
        assert!(shows_header(&props, true, false));
        assert_eq!(copy_icon_name(false), "copy");
        assert_eq!(copy_icon_name(true), "check");
    }
}
