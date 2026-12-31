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
                .bg(th.bg)
                .border(px(1.))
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenInMenuState {
    pub menu_open: bool,
    pub session_target_id: Option<String>,
    pub copied_path: bool,
    pub top: f64,
    pub left: f64,
}

pub fn execute_open(target_path: Option<&str>, app_id: &str) -> Option<(String, String)> {
    let path = target_path.map(str::trim).filter(|p| !p.is_empty())?;
    Some((app_id.to_string(), path.to_string()))
}

pub fn handle_open_target(
    state: &mut OpenInMenuState,
    target_path: Option<&str>,
    app_id: &str,
) -> Option<(String, String)> {
    state.session_target_id = Some(app_id.to_string());
    close_menu(state);
    execute_open(target_path, app_id)
}

pub fn handle_quick_open(
    quick_target_id: Option<&str>,
    target_path: Option<&str>,
) -> Option<(String, String)> {
    let id = quick_target_id?;
    execute_open(target_path, id)
}

pub fn on_doc_click(state: &mut OpenInMenuState, inside_menu: bool, inside_trigger: bool) {
    if !inside_menu && !inside_trigger {
        close_menu(state);
    }
}

pub fn on_resize(state: &mut OpenInMenuState) {
    close_menu(state);
}

pub fn on_doc_keydown(state: &mut OpenInMenuState, key: &str) -> bool {
    if key != "Escape" {
        return false;
    }
    close_menu(state);
    true
}

pub fn open_menu(
    state: &mut OpenInMenuState,
    trigger_bottom: f64,
    trigger_top: f64,
    trigger_right: f64,
    menu_w: f64,
    menu_h: f64,
    viewport_h: f64,
) {
    if state.menu_open {
        close_menu(state);
        return;
    }
    let gap = 4.0;
    let margin = 8.0;
    let mut top = trigger_bottom + gap;
    if top + menu_h > viewport_h - margin {
        top = (trigger_top - menu_h - gap).max(margin);
    }
    let left = (trigger_right - menu_w).max(margin);
    state.top = top.round();
    state.left = left.round();
    state.menu_open = true;
}

pub fn close_menu(state: &mut OpenInMenuState) {
    state.menu_open = false;
}

pub fn copy_path(state: &mut OpenInMenuState, path: Option<&str>, ok: bool) -> bool {
    if path.map(str::trim).filter(|p| !p.is_empty()).is_none() || !ok {
        return false;
    }
    state.copied_path = true;
    true
}
