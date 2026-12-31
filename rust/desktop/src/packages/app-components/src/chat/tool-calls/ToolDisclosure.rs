//! Port of `packages/app-components/src/chat/tool-calls/ToolDisclosure.vue` (310 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/ToolDisclosure.vue";
pub const TS_LINES: usize = 310;

pub const TS_FUNCTIONS: &[&str] = &["chevronLabel", "shouldToggle", "showsStatusIndicator"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub status: String,
    pub open: bool,
    pub expandable: bool,
}

pub fn chevron_label(open: bool) -> String {
    if open {
        tr_en("tools.disclosure.collapse")
    } else {
        tr_en("tools.disclosure.expand")
    }
}

pub fn should_toggle(expandable: bool) -> bool {
    expandable
}

pub fn shows_status_indicator(status: &str) -> bool {
    status != "ok"
}


pub fn chevron_label_for(open: bool, locale: Locale) -> String {
    i18n::t(
        locale,
        if open { "tools.disclosure.collapse" } else { "tools.disclosure.expand" },
    )
    .to_string()
}

pub trait ToolDisclosureHost {
    fn pin_scroll(&mut self);
    fn track(&mut self, event: &str, payload: Value);
}

#[derive(Default)]
pub struct DesktopToolDisclosureHost {
    pub pin_count: u64,
}

impl ToolDisclosureHost for DesktopToolDisclosureHost {
    fn pin_scroll(&mut self) { self.pin_count += 1; }
    fn track(&mut self, event: &str, payload: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolDisclosureEvent {
    Toggle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolDisclosureState {
    pub status: String,
    pub open: bool,
    pub expandable: bool,
    pub locale: Locale,
    pub head_present: bool,
    pub pending_pin_scroll: bool,
    pub events: Vec<ToolDisclosureEvent>,
}

impl ToolDisclosureState {
    pub fn new(status: &str, open: bool, expandable: bool, locale: Locale) -> Self {
        Self {
            status: status.to_string(),
            open,
            expandable,
            locale,
            head_present: true,
            pending_pin_scroll: false,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, status: &str, open: bool, expandable: bool) {
        self.status = status.to_string();
        self.open = open;
        self.expandable = expandable;
    }

    pub fn chevron_label(&self) -> String {
        chevron_label_for(self.open, self.locale)
    }

    pub fn toggle(&mut self, host: &mut dyn ToolDisclosureHost) -> bool {
        if !should_toggle(self.expandable) {
            return false;
        }
        host.track(
            "ui_element_toggled",
            json!({
                "element": "tool_call",
                "expanded": !self.open,
                "sample_rate": 1,
            }),
        );
        self.events.push(ToolDisclosureEvent::Toggle);
        if self.head_present {
            self.pending_pin_scroll = true;
            host.pin_scroll();
        }
        true
    }

    pub fn take_pending_pin_scroll(&mut self) -> bool {
        let value = self.pending_pin_scroll;
        self.pending_pin_scroll = false;
        value
    }
}

pub fn tool_disclosure_el(
    status: &str,
    open: bool,
    expandable: bool,
    locale: Locale,
    th: Theme,
    leading: Option<AnyElement>,
    summary: AnyElement,
    body: Option<AnyElement>,
) -> Div {
    let mut head = div().flex().flex_row().items_center().gap(px(6.)).min_w_0();
    if let Some(lead) = leading {
        head = head.child(lead);
    }
    head = head.child(summary);
    if shows_status_indicator(status) {
        let color = match status {
            "error" => th.danger,
            "running" => th.warning,
            _ => th.faint,
        };
        head = head.child(div().flex_none().text_size(px(11.)).text_color(color).child(status.to_string()));
    }
    if expandable {
        head = head.child(
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(th.faint)
                .child(chevron_label_for(open, locale)),
        );
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && expandable {
        if let Some(b) = body {
            root = root.child(b);
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn gates_toggle_and_status_indicator_visibility() {
        assert!(!should_toggle(false));
        assert!(should_toggle(true));
        assert!(!shows_status_indicator("ok"));
        assert!(shows_status_indicator("running"));
        assert!(shows_status_indicator("error"));
        assert_eq!(chevron_label(true), tr_en("tools.disclosure.collapse"));
        assert_eq!(chevron_label(false), tr_en("tools.disclosure.expand"));
    }
}
