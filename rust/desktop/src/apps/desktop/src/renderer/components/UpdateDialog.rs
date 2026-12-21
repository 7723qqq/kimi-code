//! Desktop methods ported from renderer/components/UpdateDialog.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    // useUpdateStatus.ts visible: idle hidden; an available version the user
    // skipped stays hidden until a manual check or pill click clears it.
    pub fn update_visible(&self) -> bool {
        match self.update_status.state {
            UpdateState::Idle => false,
            UpdateState::Available => {
                !(self.update_status.version.is_some()
                    && self.update_status.version == self.update_skipped_version)
            }
            _ => true,
        }
    }

    pub fn update_clear_skipped(&mut self) {
        if self.update_skipped_version.is_some() {
            self.update_skipped_version = None;
            update_write_ui_state_key("updateSkippedVersion", Value::Null);
        }
    }

    // CustomTitleBar.vue:191 mounts UpdateIndicator after the menubar; the
    // pill click opens the update dialog (tracker openDialog semantics).
    pub fn update_pill_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.update_visible() {
            return None;
        }
        let locale = self.locale();
        let status = &self.update_status;
        let (text, glyph) = match status.state {
            UpdateState::Available => (t(locale, "sidebar.update").to_string(), "↓"),
            UpdateState::Downloading => (format!("{}%", status.percent.unwrap_or(0)), "↓"),
            UpdateState::Downloaded => (t(locale, "sidebar.updateDone").to_string(), "↓"),
            UpdateState::Error => (t(locale, "sidebar.updateFailed").to_string(), "⚠"),
            UpdateState::Idle => return None,
        };
        Some(
            div()
                .id("titlebar-update-pill")
                .ml(px(8.))
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .px(px(10.))
                .py(px(3.))
                .rounded_full()
                .bg(th.accent)
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                .child(glyph)
                .child(text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.update_clear_skipped();
                        this.update_dialog_open = true;
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    // updater.ts install(): the state must be downloaded; the launch is
    // spawn-installer + restore inherited env + mark_clean_exit + exit,
    // mirroring relaunch_self's hook order.
    pub fn update_install_now(&mut self, cx: &mut Context<Self>) {
        if self.update_status.state != UpdateState::Downloaded {
            return;
        }
        {
            let mut shared = update_lock();
            if shared.install_pending {
                return;
            }
            shared.install_pending = true;
        }
        let launched = update_lock()
            .downloaded_path
            .clone()
            .map(|path| update_launch_installer(&path))
            .unwrap_or(false);
        if !launched {
            update_lock().install_pending = false;
            self.update_install_confirm = false;
            self.status = t(self.locale(), "fu.installer_managed").to_string();
            cx.notify();
            return;
        }
        mark_quit_started();
        restore_inherited_runtime_env();
        mark_clean_exit();
        std::process::exit(0);
    }

    // UpdateDialog.vue state machine: available (skip/download), downloading
    // (percent + background), downloaded (later/restart behind a restart
    // confirmation), error (message + retry), plus the auto-download toggle.
    pub fn update_dialog_el(
        &self,
        th: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.update_dialog_open {
            return None;
        }
        let status = &self.update_status;
        if status.state == UpdateState::Idle {
            return None;
        }
        let locale = self.locale();
        let version_text = status.version.clone().unwrap_or_default();
        let title = match status.state {
            UpdateState::Available | UpdateState::Downloading => {
                t(locale, "sidebar.updateAvailable").replace("{version}", &version_text)
            }
            UpdateState::Downloaded => {
                t(locale, "sidebar.updateReady").replace("{version}", &version_text)
            }
            UpdateState::Error => t(locale, "sidebar.updateFailed").to_string(),
            UpdateState::Idle => String::new(),
        };
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .text_size(px(15.))
                .line_height(px(21.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(title),
        );
        if status.state != UpdateState::Error {
            let release_date_text = match status.release_date.as_deref() {
                None | Some("") => String::new(),
                Some(raw) => {
                    let date = if update_iso_ms(raw).is_some() && raw.len() >= 10 {
                        &raw[..10]
                    } else {
                        raw
                    };
                    t(locale, "sidebar.updateReleaseDate").replace("{date}", date)
                }
            };
            let mut parts: Vec<String> = Vec::new();
            if !release_date_text.is_empty() {
                parts.push(release_date_text);
            }
            parts.push(
                t(locale, "sidebar.updateCurrentVersion")
                    .replace("{version}", env!("CARGO_PKG_VERSION")),
            );
            col = col.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(th.faint)
                    .child(parts.join(" · ")),
            );
        }
        let notes = status.changelog_text(locale);
        if !notes.is_empty() {
            let mut notes_col = div().flex().flex_col().gap(px(6.)).child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.faint)
                    .child(t(locale, "sidebar.updateWhatsNew")),
            );
            let mut scroll = div()
                .id("update-notes-scroll")
                .flex()
                .flex_col()
                .gap(px(4.))
                .max_h(px(360.))
                .overflow_y_scroll()
                .track_scroll(&self.update_notes_scroll);
            for block in markdown_blocks(&notes, th, &window.text_style()) {
                scroll = scroll.child(block);
            }
            notes_col = notes_col.child(scroll);
            col = col.child(notes_col);
        }
        if status.state == UpdateState::Error {
            if let Some(message) = &status.message {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(message.clone()),
                );
            }
        }
        if status.state == UpdateState::Downloaded && self.update_install_confirm {
            col = col
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "app.updateRestartTitle")),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(locale, "app.updateRestartMessage")),
                );
            let btn_cancel = div()
                .id("update-install-cancel")
                .flex_none()
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .border(px(0.5))
                .border_color(th.line)
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .text_size(px(13.))
                .text_color(th.text)
                .child(t(locale, "common.cancel"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.update_install_confirm = false;
                        cx.notify();
                    }),
                );
            let btn_confirm = div()
                .id("update-install-confirm")
                .flex_none()
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(th.accent)
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                .child(t(locale, "app.updateRestartConfirm"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.update_install_now(cx);
                    }),
                );
            col = col.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1())
                    .child(btn_cancel)
                    .child(btn_confirm),
            );
        } else {
            let mut row = div().w_full().flex().flex_row().items_center().gap(px(8.)).child(div().flex_1());
            match status.state {
                UpdateState::Available => {
                    let btn_skip = div()
                        .id("update-skip")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .border(px(0.5))
                        .border_color(th.line)
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "sidebar.updateSkip"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                if this.update_status.state == UpdateState::Available {
                                    if let Some(version) = this.update_status.version.clone() {
                                        this.update_skipped_version = Some(version.clone());
                                        update_write_ui_state_key(
                                            "updateSkippedVersion",
                                            Value::String(version),
                                        );
                                    }
                                }
                                this.update_dialog_open = false;
                                cx.notify();
                            }),
                        );
                    let btn_download = div()
                        .id("update-download")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(th.accent)
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                        .child(t(locale, "sidebar.updateDownloadNow"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                let _ = this.cmd_tx.send(UiCmd::UpdateDownload);
                                cx.notify();
                            }),
                        );
                    row = row.child(btn_skip).child(btn_download);
                }
                UpdateState::Downloading => {
                    let btn_background = div()
                        .id("update-background")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .border(px(0.5))
                        .border_color(th.line)
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "sidebar.updateBackground"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.update_dialog_open = false;
                                cx.notify();
                            }),
                        );
                    let btn_downloading = div()
                        .id("update-downloading")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(th.accent)
                        .opacity(0.45)
                        .text_size(px(13.))
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                        .child(
                            t(locale, "sidebar.updateDownloadingButton").replace(
                                "{percent}",
                                &status.percent.unwrap_or(0).to_string(),
                            ),
                        );
                    row = row.child(btn_background).child(btn_downloading);
                }
                UpdateState::Downloaded => {
                    let btn_later = div()
                        .id("update-later")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .border(px(0.5))
                        .border_color(th.line)
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "sidebar.updateRestartLater"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.update_dialog_open = false;
                                cx.notify();
                            }),
                        );
                    let btn_restart = div()
                        .id("update-restart")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(th.accent)
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                        .child(t(locale, "sidebar.updateRestartNow"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.update_install_confirm = true;
                                cx.notify();
                            }),
                        );
                    row = row.child(btn_later).child(btn_restart);
                }
                UpdateState::Error => {
                    let btn_retry = div()
                        .id("update-retry")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(th.danger)
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                        .child(t(locale, "sidebar.updateRetry"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                let _ = this.cmd_tx.send(UiCmd::UpdateDownload);
                                cx.notify();
                            }),
                        );
                    row = row.child(btn_retry);
                }
                UpdateState::Idle => {}
            }
            col = col.child(row);
            let auto_label = format!(
                "{} {}",
                if self.update_auto_download { "☑" } else { "☐" },
                t(locale, "sidebar.updateAutoDownload")
            );
            let btn_auto = div()
                .id("update-auto-download")
                .flex_none()
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .text_size(px(12.))
                .text_color(th.muted)
                .child(auto_label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.update_auto_download = !this.update_auto_download;
                        let _ = this
                            .cmd_tx
                            .send(UiCmd::UpdateSetAutoDownload(this.update_auto_download));
                        cx.notify();
                    }),
                );
            col = col.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(div().flex_1())
                    .child(btn_auto),
            );
        }
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(10.))
                .border(px(0.5))
                .border_color(th.line)
                .bg(th.raised)
                .shadow_sm()
                .px(px(16.))
                .py(px(12.))
                .child(col)
                .into_any_element(),
        )
    }
}
