//! Port of `apps/desktop/src/main/app/failure-dialog.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/app/failure-dialog.ts";
pub const TS_LINES: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FailureDialogCopy {
    pub title: String,
    pub detail: String,
    pub ok: String,
    pub copy_link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageBoxRequest {
    pub kind: &'static str,
    pub title: String,
    pub message: String,
    pub detail: String,
    pub buttons: Vec<String>,
    pub default_id: usize,
    pub no_link: bool,
}

pub trait FailureDialogHost {
    fn runtime_locale(&self) -> Option<String>;
    fn app_locale(&self) -> String;
    fn show_message_box(&self, request: MessageBoxRequest) -> Result<usize, String>;
    fn show_message_box_async(&self, _request: MessageBoxRequest, _copy_link: Option<String>) -> bool { false }
    fn write_clipboard(&self, text: &str);
    fn log_warn(&self, message: &str);
}

pub struct DesktopFailureDialogHost {
    pub runtime_locale: Option<String>,
    pub default_button: usize,
    pub clipboard: std::sync::Mutex<Option<String>>,
}

impl Default for DesktopFailureDialogHost {
    fn default() -> Self {
        Self { runtime_locale: None, default_button: 0, clipboard: std::sync::Mutex::new(None) }
    }
}

impl FailureDialogHost for DesktopFailureDialogHost {
    fn runtime_locale(&self) -> Option<String> { self.runtime_locale.clone() }
    fn app_locale(&self) -> String {
        crate::apps::desktop::src::main::app::ui_state::initial_locale().as_str().to_string()
    }
    fn show_message_box(&self, request: MessageBoxRequest) -> Result<usize, String> {
        Err("Native desktop message boxes require the asynchronous GPUI dialog dispatcher".into())
    }
    fn show_message_box_async(&self, request: MessageBoxRequest, copy_link: Option<String>) -> bool {
        super::native_dialog::show_request(request, copy_link)
    }
    fn write_clipboard(&self, text: &str) {
        if let Ok(mut slot) = self.clipboard.lock() {
            *slot = Some(text.to_string());
        }
    }
    fn log_warn(&self, message: &str) {
        crate::apps::desktop::src::main::diagnostics::log::warn(message);
    }
}

type FailureToastSender = Box<dyn Fn(&str, Option<&str>) -> bool + Send>;

fn sender_slot() -> &'static Mutex<Option<FailureToastSender>> {
    static SLOT: OnceLock<Mutex<Option<FailureToastSender>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn set_failure_toast_sender(sender: impl Fn(&str, Option<&str>) -> bool + Send + 'static) {
    *sender_slot().lock().unwrap() = Some(Box::new(sender));
}

pub fn reset_failure_toast_sender() {
    *sender_slot().lock().unwrap() = None;
}

pub fn show_failure_feedback(
    host: &impl FailureDialogHost,
    kind: &str,
    zh: &FailureDialogCopy,
    en: &FailureDialogCopy,
    url: Option<&str>,
) {
    let sent = {
        let slot = sender_slot().lock().unwrap();
        match slot.as_ref() {
            Some(sender) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sender(kind, url))),
            None => Ok(false),
        }
    };
    match sent {
        Ok(true) => return,
        Ok(false) => {}
        Err(_) => host.log_warn("[kimi-desktop] failure toast failed: panic"),
    }
    show_failure_dialog(host, zh, en, url);
}

pub fn select_failure_copy<'a>(
    runtime_locale: Option<&str>,
    app_locale: &str,
    zh: &'a FailureDialogCopy,
    en: &'a FailureDialogCopy,
) -> &'a FailureDialogCopy {
    match runtime_locale {
        Some("zh") => zh,
        Some("en") => en,
        _ => {
            if app_locale.to_lowercase().starts_with("zh") { zh } else { en }
        }
    }
}

pub fn show_failure_dialog(
    host: &impl FailureDialogHost,
    zh: &FailureDialogCopy,
    en: &FailureDialogCopy,
    url: Option<&str>,
) {
    let runtime_locale = host.runtime_locale();
    let app_locale = host.app_locale();
    let copy = select_failure_copy(runtime_locale.as_deref(), &app_locale, zh, en);
    let copy_link = url.and_then(|u| copy.copy_link.as_ref().map(|label| (label.clone(), u.to_string())));
    let mut buttons = vec![copy.ok.clone()];
    if let Some((label, _)) = &copy_link {
        buttons.push(label.clone());
    }
    let request = MessageBoxRequest {
        kind: "warning",
        title: copy.title.clone(),
        message: copy.title.clone(),
        detail: copy.detail.clone(),
        buttons,
        default_id: 0,
        no_link: true,
    };
    if host.show_message_box_async(request.clone(), copy_link.as_ref().map(|(_, url)| url.clone())) { return; }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host.show_message_box(request)));
    match result {
        Ok(Ok(response)) => {
            if let Some((_, link_url)) = copy_link {
                if response == 1 {
                    host.write_clipboard(&link_url);
                }
            }
        }
        Ok(Err(error)) => host.log_warn(&format!("[kimi-desktop] failure dialog failed: {error}")),
        Err(_) => host.log_warn("[kimi-desktop] failure dialog failed: panic"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Host {
        locale: Option<String>,
        app_locale: String,
        clipboard: RefCell<Vec<String>>,
        logs: RefCell<Vec<String>>,
        response: usize,
    }
    impl FailureDialogHost for Host {
        fn runtime_locale(&self) -> Option<String> { self.locale.clone() }
        fn app_locale(&self) -> String { self.app_locale.clone() }
        fn show_message_box(&self, request: MessageBoxRequest) -> Result<usize, String> {
            assert_eq!(request.kind, "warning");
            Ok(self.response)
        }
        fn write_clipboard(&self, text: &str) { self.clipboard.borrow_mut().push(text.to_string()); }
        fn log_warn(&self, message: &str) { self.logs.borrow_mut().push(message.to_string()); }
    }

    #[core::prelude::v1::test]
    fn selects_copy_and_copies_link() {
        let zh = FailureDialogCopy { title: "失败".into(), detail: "d".into(), ok: "好".into(), copy_link: Some("复制".into()) };
        let en = FailureDialogCopy { title: "Fail".into(), detail: "d".into(), ok: "OK".into(), copy_link: Some("Copy".into()) };
        assert_eq!(select_failure_copy(None, "zh-CN", &zh, &en).title, "失败");
        assert_eq!(select_failure_copy(Some("en"), "zh-CN", &zh, &en).title, "Fail");
        let host = Host { locale: None, app_locale: "zh-CN".into(), clipboard: RefCell::new(vec![]), logs: RefCell::new(vec![]), response: 1 };
        reset_failure_toast_sender();
        show_failure_feedback(&host, "startup", &zh, &en, Some("https://help"));
        assert_eq!(&*host.clipboard.borrow(), &["https://help"]);
        set_failure_toast_sender(|_, _| true);
        show_failure_feedback(&host, "startup", &zh, &en, Some("https://help"));
        reset_failure_toast_sender();
        assert_eq!(host.clipboard.borrow().len(), 1);
    }
}