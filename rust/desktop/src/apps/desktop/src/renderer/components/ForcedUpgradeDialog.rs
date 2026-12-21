//! Desktop methods ported from renderer/components/ForcedUpgradeDialog.rs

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

    pub fn fu_dialog_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (min_version, deadline) = self.fu_pending.as_ref()?;
        let locale = self.locale();
        let remaining = deadline
            .saturating_duration_since(std::time::Instant::now())
            .as_secs();
        let skip_label = if remaining > 0 {
            t(locale, "fu.skip_in").replace("{seconds}", &remaining.to_string())
        } else {
            t(locale, "fu.skip").to_string()
        };
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .text_size(px(15.))
                .line_height(px(21.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(t(locale, "fu.title")),
        );
        col = col.child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(th.text)
                .child(t(locale, "fu.body").replace("{version}", min_version)),
        );
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(
                    t(locale, "fu.current")
                        .replace("{version}", env!("CARGO_PKG_VERSION")),
                ),
        );
        let can_skip = remaining == 0;
        let btn_skip = div()
            .id("fu-skip")
            .flex_none()
            .px(px(12.))
            .py(px(5.))
            .rounded(px(6.))
            .border(px(0.5))
            .border_color(th.line)
            .when(can_skip, |d| d.cursor_pointer().hover(|d| d.bg(th.hover)))
            .when(!can_skip, |d| d.opacity(0.45))
            .text_size(px(13.))
            .text_color(th.text)
            .child(skip_label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    let ready = this
                        .fu_pending
                        .as_ref()
                        .map(|(_, deadline)| {
                            deadline.saturating_duration_since(std::time::Instant::now())
                                .is_zero()
                        })
                        .unwrap_or(false);
                    if ready {
                        this.fu_pending = None;
                    }
                    cx.notify();
                }),
            );
        let btn_upgrade = div()
            .id("fu-upgrade")
            .flex_none()
            .px(px(12.))
            .py(px(5.))
            .rounded(px(6.))
            .bg(th.accent)
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
            .child(t(locale, "fu.upgrade"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    this.status = t(this.locale(), "fu.installer_managed").to_string();
                    this.panel_open = true;
                    this.panel_page = PanelPage::Settings;
                    this.settings_section = "advanced".to_string();
                    this.settings_error = None;
                    cx.notify();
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
                .child(btn_skip)
                .child(btn_upgrade),
        );
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(10.))
                .border(px(0.5))
                .border_color(th.danger)
                .bg(th.raised)
                .shadow_sm()
                .px(px(16.))
                .py(px(12.))
                .child(col)
                .into_any_element(),
        )
    }
}
