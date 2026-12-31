//! Port of `packages/app-components/src/AppToasts.vue` (265 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::stores::warnings::WarningNotice;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::packages::app_ui::src::components::ui::toastTypes::{
    ToastMode, ToastOptions, ToastVariant,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/AppToasts.vue";
pub const TS_LINES: usize = 265;

pub const TS_FUNCTIONS: &[&str] = &[
    "transitionName",
    "removeCommand",
    "closeCommand",
    "closeNotice",
    "noticeVariant",
    "noticeOptions",
    "groups",
    "dockStyle",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn transition_name(position: &str) -> &'static str {
    if position == "bottom-right" {
        "app-toast-right"
    } else if position.starts_with("top") {
        "app-toast-top"
    } else {
        "app-toast-bottom"
    }
}

pub fn notice_variant(severity: &str) -> &'static str {
    match severity {
        "error" => "danger",
        "success" => "success",
        "info" => "info",
        _ => "warning",
    }
}

pub fn app_toasts_el(items: &[(String, String)], th: Theme) -> Div {
    let mut stack = div().flex().flex_col().gap(px(6.));
    for (severity, msg) in items {
        let (fg, bg, bd) = match notice_variant(severity) {
            "danger" => (th.danger, th.danger_soft, th.danger_bd),
            "success" => (th.success, th.success_soft, th.success_bd),
            "info" => (th.accent, th.accent_soft, th.line),
            _ => (th.warning, th.warning_soft, th.warning_bd),
        };
        stack = stack.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(bd)
                .bg(bg)
                .px(px(12.))
                .py(px(8.))
                .text_size(px(12.))
                .text_color(fg)
                .child(msg.clone()),
        );
    }
    stack
}


pub const TOAST_POSITIONS: &[&str] = &[
    "top-center",
    "top-right",
    "bottom-center",
    "bottom-right",
];

#[derive(Clone, Debug, PartialEq)]
pub struct AppToastCommandItem {
    pub id: u64,
    pub key: Option<u64>,
    pub options: ToastOptions,
}

#[derive(Clone)]
pub struct AppToastNoticeItem {
    pub id: u64,
    pub key: String,
    pub warning: WarningNotice,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppToastInputEvent {
    pub kind: String,
    pub options: Option<ToastOptions>,
    pub key: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppToastsEvent {
    DismissToastByKey(u64),
    DismissWarning(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppToastsGroupItem {
    pub key: String,
    pub options: ToastOptions,
    pub command_id: Option<u64>,
    pub notice_id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppToastsGroup {
    pub position: String,
    pub items: Vec<AppToastsGroupItem>,
}

#[derive(Clone)]
pub struct AppToastsState {
    pub command_items: Vec<AppToastCommandItem>,
    pub notice_items: Vec<AppToastNoticeItem>,
    pub next_command_id: u64,
    pub next_notice_id: u64,
    pub events: Vec<AppToastsEvent>,
    pub dock_height: Option<f64>,
    pub locale: Locale,
}

impl Default for AppToastsState {
    fn default() -> Self {
        Self {
            command_items: Vec::new(),
            notice_items: Vec::new(),
            next_command_id: 1,
            next_notice_id: 1,
            events: Vec::new(),
            dock_height: None,
            locale: Locale::En,
        }
    }
}

impl AppToastsState {
    pub fn new(locale: Locale) -> Self {
        Self { locale, ..Self::default() }
    }

    pub fn remove_command(&mut self, id: u64) -> bool {
        let before = self.command_items.len();
        self.command_items.retain(|item| item.id != id);
        before != self.command_items.len()
    }

    pub fn close_command(&mut self, id: u64) -> bool {
        let Some(item) = self.command_items.iter().find(|item| item.id == id).cloned() else {
            return false;
        };
        self.remove_command(id);
        if let Some(key) = item.key {
            self.events.push(AppToastsEvent::DismissToastByKey(key));
        }
        true
    }

    pub fn on_toast_event(&mut self, event: AppToastInputEvent) -> bool {
        if event.kind == "dismiss" {
            let Some(key) = event.key else {
                return false;
            };
            if let Some(item) = self
                .command_items
                .iter()
                .find(|item| item.key == Some(key))
                .cloned()
            {
                self.remove_command(item.id);
                return true;
            }
            return false;
        }
        let Some(options) = event.options else {
            return false;
        };
        let mode = options.mode.unwrap_or(ToastMode::Stack);
        let position = options
            .position
            .clone()
            .unwrap_or_else(|| "top-center".to_string());
        if mode == ToastMode::Replace {
            let mut replaced_keys = Vec::new();
            self.command_items.retain(|item| {
                let is_replaced = item.options.mode.unwrap_or(ToastMode::Stack) == ToastMode::Replace
                    && item
                        .options
                        .position
                        .clone()
                        .unwrap_or_else(|| "top-center".to_string())
                        == position;
                if is_replaced {
                    if let Some(key) = item.key {
                        replaced_keys.push(key);
                    }
                }
                !is_replaced
            });
            for key in replaced_keys {
                self.events.push(AppToastsEvent::DismissToastByKey(key));
            }
        }
        let id = self.next_command_id;
        self.next_command_id += 1;
        self.command_items.push(AppToastCommandItem {
            id,
            key: event.key,
            options,
        });
        true
    }

    pub fn sync_warnings(&mut self, warnings: &[WarningNotice]) {
        let mut unmatched = self.notice_items.clone();
        let mut next = Vec::new();
        for warning in warnings {
            let key = warning.key.clone();
            let at = unmatched.iter().position(|item| item.key == key);
            if let Some(index) = at {
                let mut reused = unmatched.remove(index);
                reused.warning = warning.clone();
                next.push(reused);
            } else {
                let id = self.next_notice_id;
                self.next_notice_id += 1;
                next.push(AppToastNoticeItem {
                    id,
                    key,
                    warning: warning.clone(),
                });
            }
        }
        self.notice_items = next;
    }

    pub fn close_notice(&mut self, id: u64) -> bool {
        let Some(item) = self.notice_items.iter().find(|item| item.id == id).cloned() else {
            return false;
        };
        self.notice_items.retain(|current| current.id != id);
        self.events.push(AppToastsEvent::DismissWarning(item.key));
        true
    }

    pub fn notice_variant(warning: &WarningNotice) -> ToastVariant {
        match warning.severity.as_str() {
            "error" => ToastVariant::Danger,
            "success" => ToastVariant::Success,
            "info" => ToastVariant::Info,
            _ => ToastVariant::Warning,
        }
    }

    pub fn notice_options(&self, warning: &WarningNotice) -> ToastOptions {
        ToastOptions {
            variant: Some(Self::notice_variant(warning)),
            title: Some(warning.title.clone()),
            message: Some(warning.message.clone()),
            details: warning
                .details
                .iter()
                .map(|(label, value)| json!({ "label": label, "value": value }))
                .collect(),
            copy_link: warning.copy_link.as_ref().map(|(label, copied, url)| {
                json!({ "label": label, "copiedLabel": copied, "url": url })
            }),
            dismiss_label: Some(t(self.locale, "warnings.dismiss").to_string()),
            position: Some(warning.position.clone()),
            duration: if warning.persistent { Some(0.0) } else { None },
            ..ToastOptions::default()
        }
    }

    pub fn groups(&self) -> Vec<AppToastsGroup> {
        TOAST_POSITIONS
            .iter()
            .map(|position| {
                let mut items = Vec::new();
                for item in &self.command_items {
                    if item
                        .options
                        .position
                        .clone()
                        .unwrap_or_else(|| "top-center".to_string())
                        != *position
                    {
                        continue;
                    }
                    items.push(AppToastsGroupItem {
                        key: format!("c{}", item.id),
                        options: item.options.clone(),
                        command_id: Some(item.id),
                        notice_id: None,
                    });
                }
                for item in &self.notice_items {
                    let options = self.notice_options(&item.warning);
                    if options
                        .position
                        .clone()
                        .unwrap_or_else(|| "top-center".to_string())
                        != *position
                    {
                        continue;
                    }
                    items.push(AppToastsGroupItem {
                        key: format!("n{}", item.id),
                        options,
                        command_id: None,
                        notice_id: Some(item.id),
                    });
                }
                AppToastsGroup {
                    position: (*position).to_string(),
                    items,
                }
            })
            .collect()
    }

    pub fn dock_style(&self) -> Option<String> {
        self.dock_height
            .map(|height| format!("--dock-h: {height}px"))
    }

    pub fn set_dock_height(&mut self, height: Option<f64>) {
        self.dock_height = height;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_toast_transition_and_notice_variant() {
        assert_eq!(transition_name("bottom-right"), "app-toast-right");
        assert_eq!(transition_name("top-center"), "app-toast-top");
        assert_eq!(transition_name("bottom-left"), "app-toast-bottom");
        assert_eq!(notice_variant("error"), "danger");
        assert_eq!(notice_variant("success"), "success");
        assert_eq!(notice_variant("info"), "info");
        assert_eq!(notice_variant("warn"), "warning");
    }

    fn warning(key: &str, severity: &str, position: &str) -> WarningNotice {
        WarningNotice {
            severity: severity.into(),
            title: "Title".into(),
            message: "Message".into(),
            details: vec![("k".into(), "v".into())],
            copy_link: Some(("Copy".into(), "Copied".into(), "https://x".into())),
            position: position.into(),
            persistent: true,
            key: key.into(),
        }
    }

    #[core::prelude::v1::test]
    fn manages_command_toasts_replace_mode_and_dismiss() {
        let mut s = AppToastsState::new(Locale::En);
        let stack = ToastOptions {
            mode: Some(ToastMode::Stack),
            position: Some("top-center".into()),
            ..ToastOptions::default()
        };
        assert!(s.on_toast_event(AppToastInputEvent {
            kind: "show".into(),
            options: Some(stack.clone()),
            key: Some(1),
        }));
        assert_eq!(s.command_items.len(), 1);
        assert!(!s.on_toast_event(AppToastInputEvent {
            kind: "show".into(),
            options: None,
            key: Some(2),
        }));

        let replace = ToastOptions {
            mode: Some(ToastMode::Replace),
            position: Some("top-right".into()),
            ..ToastOptions::default()
        };
        s.on_toast_event(AppToastInputEvent {
            kind: "show".into(),
            options: Some(replace.clone()),
            key: Some(2),
        });
        s.on_toast_event(AppToastInputEvent {
            kind: "show".into(),
            options: Some(replace),
            key: Some(3),
        });
        assert_eq!(s.command_items.len(), 2);
        assert!(s.events.contains(&AppToastsEvent::DismissToastByKey(2)));

        assert!(s.close_command(1));
        assert_eq!(s.command_items.len(), 1);
        assert_eq!(s.events.last(), Some(&AppToastsEvent::DismissToastByKey(1)));
        assert!(s.on_toast_event(AppToastInputEvent {
            kind: "dismiss".into(),
            options: None,
            key: Some(3),
        }));
        assert!(s.command_items.is_empty());

        s.set_dock_height(Some(42.0));
        assert_eq!(s.dock_style().as_deref(), Some("--dock-h: 42px"));
        s.set_dock_height(None);
        assert_eq!(s.dock_style(), None);
    }

    #[core::prelude::v1::test]
    fn syncs_warnings_groups_and_closes_notice() {
        let mut s = AppToastsState::new(Locale::En);
        s.sync_warnings(&[warning("k1", "error", "top-center"), warning("k2", "warn", "bottom-right")]);
        assert_eq!(s.notice_items.len(), 2);
        let first_id = s.notice_items[0].id;
        s.sync_warnings(&[warning("k1", "success", "top-center"), warning("k3", "info", "top-center")]);
        assert_eq!(s.notice_items.len(), 2);
        assert_eq!(s.notice_items[0].id, first_id);
        assert_eq!(s.notice_items[0].warning.severity, "success");
        assert_eq!(s.notice_items[1].key, "k3");

        let options = s.notice_options(&warning("x", "error", "top-center"));
        assert_eq!(options.variant, Some(ToastVariant::Danger));
        assert_eq!(options.duration, Some(0.0));
        assert_eq!(options.dismiss_label.as_deref(), Some(t(Locale::En, "warnings.dismiss")));
        assert_eq!(s.notice_options(&warning("x", "success", "top-center")).variant, Some(ToastVariant::Success));
        assert_eq!(s.notice_options(&warning("x", "info", "top-center")).variant, Some(ToastVariant::Info));
        assert_eq!(s.notice_options(&warning("x", "warn", "top-center")).variant, Some(ToastVariant::Warning));

        let groups = s.groups();
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].position, "top-center");
        assert_eq!(groups[0].items.len(), 2);
        assert_eq!(groups[0].items[0].key, format!("n{first_id}"));
        assert!(s.close_notice(first_id));
        assert_eq!(s.events.last(), Some(&AppToastsEvent::DismissWarning("k1".into())));
        assert_eq!(s.notice_items.len(), 1);
    }

}
