//! Desktop methods ported from chat/OpenInMenu.rs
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
    pub fn openin_menu_card_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let openin_menu_card: AnyElement = {
            let mut items: Vec<AnyElement> = Vec::new();
            let open_path_pre = self
                .selected
                .as_ref()
                .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
                .map(|row| {
                    if !row.cwd.is_empty() {
                        row.cwd.clone()
                    } else {
                        row.workspace_root.clone()
                    }
                })
                .unwrap_or_default();
            for (ix, app) in self.open_apps.iter().enumerate() {
                let label = open_app_label(app).to_string();
                let app_owned = app.clone();
                let open_path = open_path_pre.clone();
                items.push(
                    div()
                        .id(("openin-item", ix))
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(label.clone()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.show_openin_menu = false;
                                if let Some(sid) = this.selected.clone() {
                                    let _ = this.cmd_tx.send(UiCmd::OpenInApp(
                                        sid,
                                        app_owned.clone(),
                                        open_path.clone(),
                                    ));
                                } else {
                                    this.status = t(this.locale(), "status.select_session").to_string();
                                }
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            }
            div()
                .id("openin-menu")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _ev, _w, cx| {
                        cx.stop_propagation();
                    }),
                )
                .absolute()
                .top(px(PANEL_HEAD_H))
                .right(px(16.))
                .w(px(200.))
                .rounded(px(10.))
                .bg(th.raised)
                .border(px(0.5))
                .border_color(th.line)
                .shadow(vec![BoxShadow {
                    color: hsla(0.0, 0.0, 0.0, 0.08),
                    offset: point(px(0.0), px(8.0)),
                    blur_radius: px(24.0),
                    spread_radius: px(-6.0),
                    inset: false,
                }])
                .flex()
                .flex_col()
                .py(px(4.))
                .children(items)
                .into_any_element()
        };
        openin_menu_card
    }
}
