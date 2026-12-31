//! Port of `apps/desktop/src/renderer/components/remote-control/RemoteControlShare.vue` (122 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/remote-control/RemoteControlShare.vue";
pub const TS_LINES: usize = 122;
pub const COPIED_RESET_MS: u64 = 2_000;

pub const TS_FUNCTIONS: &[&str] = &["copyLabelKey", "copyIcon", "trackPayload"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub url: String,
    pub source: String,
}

pub fn copy_label_key(copied: bool) -> &'static str {
    if copied { "remoteControl.copied" } else { "remoteControl.copyLink" }
}

pub fn copy_icon(copied: bool) -> &'static str {
    if copied { "check" } else { "copy" }
}

pub fn copy_telemetry(source: &str, ok: bool) -> Value {
    json!({
        "action": "copy_link",
        "source": source,
        "outcome": if ok { "ok" } else { "error" },
    })
}

pub fn open_telemetry(source: &str) -> Value {
    json!({ "action": "open_link", "source": source })
}


use crate::apps::desktop::src::renderer::lib::remoteControlQr::{
    create_remote_control_qr_data_url, QrOptions,
};

#[derive(Clone, Debug, PartialEq)]
pub enum RemoteControlShareEvent {
    Track { name: String, payload: Value },
}

#[derive(Clone, Debug)]
pub struct RemoteControlShareState {
    pub url: String,
    pub source: String,
    pub qr_data_url: Option<String>,
    pub qr_generation: u64,
    pub copied: bool,
    pub copy_failed: bool,
    pub copied_deadline: Option<f64>,
    pub events: Vec<RemoteControlShareEvent>,
}

impl Default for RemoteControlShareState {
    fn default() -> Self {
        Self {
            url: String::new(),
            source: "panel".into(),
            qr_data_url: None,
            qr_generation: 0,
            copied: false,
            copy_failed: false,
            copied_deadline: None,
            events: Vec::new(),
        }
    }
}

impl RemoteControlShareState {
    pub fn new(url: &str, source: &str) -> Self {
        Self {
            url: url.to_string(),
            source: source.to_string(),
            ..Self::default()
        }
    }

    pub fn begin_qr_generation(
        &mut self,
        encode: &dyn Fn(&str, &QrOptions) -> Result<String, String>,
    ) -> Option<(u64, Option<String>)> {
        self.qr_generation += 1;
        self.qr_data_url = None;
        if self.url.is_empty() {
            return Some((self.qr_generation, None));
        }
        let next = create_remote_control_qr_data_url(&self.url, encode);
        Some((self.qr_generation, next))
    }

    pub fn apply_qr_result(&mut self, generation: u64, next: Option<String>) -> bool {
        if generation != self.qr_generation {
            return false;
        }
        self.qr_data_url = next;
        true
    }

    pub fn copy_link(&mut self, ok: bool, now_ms: f64) -> bool {
        self.copy_failed = false;
        if !ok {
            self.copy_failed = true;
            self.events.push(RemoteControlShareEvent::Track {
                name: "remote_control_action".into(),
                payload: copy_telemetry(&self.source, false),
            });
            return false;
        }
        self.events.push(RemoteControlShareEvent::Track {
            name: "remote_control_action".into(),
            payload: copy_telemetry(&self.source, true),
        });
        self.copied = true;
        self.copied_deadline = Some(now_ms + COPIED_RESET_MS as f64);
        true
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self
            .copied_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.copied = false;
            self.copied_deadline = None;
            return true;
        }
        false
    }

    pub fn open_remote_page(&mut self) {
        self.events.push(RemoteControlShareEvent::Track {
            name: "remote_control_action".into(),
            payload: open_telemetry(&self.source),
        });
    }

    pub fn on_before_unmount(&mut self) {
        self.copied_deadline = None;
    }
}

pub fn remote_control_share_el(state: &RemoteControlShareState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    div()
        .p(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(div().text_xs().text_color(th.text).child(state.url.clone()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(th.send_bg)
                        .text_xs()
                        .text_color(th.send_icon)
                        .child(copy_label_key(state.copied)),
                )
                .when(state.copy_failed, |el| {
                    el.child(div().text_xs().text_color(th.danger).child("Copy failed"))
                }),
        )
        .into_any_element()
}

pub fn track_payload(session_id: &str, mode: &str) -> Value {
    json!({
        "session_id": session_id,
        "mode": mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_share_labels_and_telemetry() {
        assert_eq!(copy_label_key(true), "remoteControl.copied");
        assert_eq!(copy_label_key(false), "remoteControl.copyLink");
        assert_eq!(copy_icon(true), "check");
        assert_eq!(copy_telemetry("panel", true)["outcome"], "ok");
        assert_eq!(copy_telemetry("conflict_dialog", false)["outcome"], "error");
        assert_eq!(open_telemetry("panel")["action"], "open_link");
    }
}
