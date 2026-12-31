use gpui_kit::*;
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

struct Notice { title: String, detail: String, buttons: Vec<String>, copy: Option<String> }
fn notices() -> &'static Mutex<VecDeque<Notice>> {
    static NOTICES: OnceLock<Mutex<VecDeque<Notice>>> = OnceLock::new();
    NOTICES.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn enqueue(notice: Notice) -> bool {
    let Ok(mut notices) = notices().try_lock() else { return false; };
    if notices.len() >= 32 { return false; }
    notices.push_back(notice);
    true
}

pub fn warning(title: &str, detail: &str) -> bool {
    enqueue(Notice { title: title.into(), detail: detail.chars().take(32_768).collect(), buttons: vec![crate::i18n::t(super::ui_state::initial_locale(), "app.externalLinkOpenFailedOk").to_string()], copy: None })
}

pub fn show_request(request: super::failure_dialog::MessageBoxRequest, copy: Option<String>) -> bool {
    enqueue(Notice { title: request.title, detail: request.detail, buttons: request.buttons, copy })
}

pub fn install_failure_feedback() {
    super::failure_dialog::set_failure_toast_sender(|kind, url| {
        let locale = super::ui_state::initial_locale();
        let notice = crate::renderer::lib::desktopFailureToasts::desktop_failure_notice(kind, &|key| crate::i18n::t(locale, key).to_string(), url);
        let mut buttons = vec![crate::i18n::t(locale, "app.externalLinkOpenFailedOk").to_string()];
        if let Some(copy) = &notice.copy_link { buttons.push(copy.label.clone()); }
        enqueue(Notice { title: notice.title, detail: notice.message, buttons, copy: notice.copy_link.map(|copy| copy.url) })
    });
}

pub fn attach(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
            if handle.update(cx, |_, _, _| ()).is_err() { break; }
            let notice = notices().lock().unwrap_or_else(|error| error.into_inner()).pop_front();
            let Some(notice) = notice else { continue; };
            let labels = notice.buttons.iter().map(String::as_str).collect::<Vec<_>>();
            let receiver = match handle.update(cx, |_, window, cx| window.prompt(PromptLevel::Warning, &notice.title, Some(&notice.detail), &labels, cx)) {
                Ok(receiver) => receiver,
                Err(_) => break,
            };
            if receiver.await == Ok(1) {
                if let Some(link) = notice.copy { let _ = cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(link))); }
            }
        }
    }).detach();
}

pub fn shutdown() {
    super::failure_dialog::reset_failure_toast_sender();
    notices().lock().unwrap_or_else(|error| error.into_inner()).clear();
}
