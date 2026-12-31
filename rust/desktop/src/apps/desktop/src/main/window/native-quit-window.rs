use crate::app::quit_confirm::{offers_session_continue, quit_confirm_dialog_options, quit_confirm_detail, QuitConfirmPrompt, QuitLocale};
use crate::packages::app_ui::src::components::ui::{Button, Checkbox};
use crate::prelude::*;
use gpui_kit::*;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQuitAnswer { pub confirmed: bool, pub continue_sessions: bool }

struct NativeQuitView {
    options: Value,
    checkbox: bool,
    checked: bool,
    reply: Option<mpsc::SyncSender<NativeQuitAnswer>>,
    cancelled: Arc<AtomicBool>,
    focus: FocusHandle,
}

impl NativeQuitView {
    fn answer(&mut self, confirmed: bool, window: &mut Window) {
        if let Some(reply) = self.reply.take() {
            let confirmed = confirmed && !self.cancelled.load(Ordering::Acquire);
            let _ = reply.try_send(NativeQuitAnswer { confirmed, continue_sessions: confirmed && self.checkbox && self.checked });
        }
        window.remove_window();
    }
}
impl Drop for NativeQuitView {
    fn drop(&mut self) {
        if let Some(reply) = self.reply.take() { let _ = reply.try_send(NativeQuitAnswer { confirmed: false, continue_sessions: false }); }
    }
}
impl Render for NativeQuitView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = theme();
        let mut body = div().id("native-quit-confirmation").role(Role::Dialog).size_full().p(px(24.)).flex().flex_col().gap(px(16.)).bg(th.bg).text_color(th.text)
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(self.options["message"].as_str().unwrap_or("").to_string()))
            .child(div().flex_1().text_size(px(13.)).child(self.options["detail"].as_str().unwrap_or("").to_string()));
        if self.checkbox {
            let weak = cx.weak_entity();
            body = body.child(Checkbox::NativeCheckbox::new("native-continue-sessions", Checkbox::Props { modelValue: self.checked, label: self.options["checkboxLabel"].as_str().unwrap_or("").to_string(), ..Default::default() })
                .on_change(move |checked, _, cx| { let _ = weak.update(cx, |this, cx| { this.checked = checked; cx.notify(); }); }));
        }
        let cancel = cx.weak_entity();
        let confirm = cx.weak_entity();
        body.child(div().flex().justify_end().gap(px(8.))
            .child(Button::NativeButton::new("native-quit-cancel", Button::Props { variant: "secondary".into(), ..Default::default() }, self.options["buttons"][0].as_str().unwrap_or("").to_string()).focus_handle(&self.focus)
                .on_click(move |window, cx| { let _ = cancel.update(cx, |this, _| this.answer(false, window)); }))
            .child(Button::NativeButton::new("native-quit-confirm", Button::Props { danger: true, ..Default::default() }, self.options["buttons"][1].as_str().unwrap_or("").to_string())
                .on_click(move |window, cx| { let _ = confirm.update(cx, |this, _| this.answer(true, window)); })))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") { this.answer(false, window); window.prevent_default(); cx.stop_propagation(); }
            }))
    }
}

pub fn show(prompt: QuitConfirmPrompt, reasons: &[String], locale: QuitLocale, cancelled: Arc<AtomicBool>, cx: &mut App) -> mpsc::Receiver<NativeQuitAnswer> {
    let mut options = quit_confirm_dialog_options(locale, &prompt);
    if prompt.purpose == "quit" { options["detail"] = json!(quit_confirm_detail(locale, reasons)); }
    let title = options["message"].as_str().unwrap_or("").to_string();
    let checkbox = offers_session_continue(&prompt);
    let (reply, receiver) = mpsc::sync_channel(1);
    let dimensions = size(px(520.), px(if checkbox { 320. } else { 280. }));
    let bounds = cx.displays().first().map(|display| {
        let area = display.bounds();
        Bounds { origin: point(area.origin.x + (area.size.width - dimensions.width) / 2., area.origin.y + (area.size.height - dimensions.height) / 2.), size: dimensions }
    }).unwrap_or(Bounds { origin: point(px(100.), px(100.)), size: dimensions });
    gpui_kit::open_window(WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        app_id: Some(crate::app::identity::native_app_id()),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(420.), px(240.))), is_resizable: false, is_minimizable: false, ..Default::default()
    }, cx, move |window, cx| {
        let handle = window.window_handle();
        let cancel = cancelled.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(30)).await;
                match handle.update(cx, |_, window, _| { if cancel.load(Ordering::Acquire) { window.remove_window(); true } else { false } }) { Ok(false) => {}, _ => break }
            }
        }).detach();
        cx.new(|cx| { let focus = cx.focus_handle(); window.focus(&focus, cx); NativeQuitView { options, checkbox, checked: checkbox, reply: Some(reply), cancelled, focus } })
    }).detach_and_log_err(cx);
    receiver
}
