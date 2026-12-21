//! Model select menu component (renderer/composer/ModelSelectMenu.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

impl Desktop {
    pub fn composer_model_menu_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sel_id = self.selected.clone().unwrap_or_default();
        let menu_shadow = vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.08),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(-6.0),
            inset: false,
        }];
        let mut model_menu: Option<AnyElement> = None;
        if self.show_model_menu {
            let mut items: Vec<AnyElement> = Vec::new();
            if self.models.is_empty() {
                items.push(
                    div()
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(th.faint)
                                .child(t(self.locale(), "hdr.no_models")),
                        )
                        .into_any_element(),
                );
            }
            let cur_model = self
                .selected
                .as_ref()
                .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
                .map(|s| s.model.clone())
                .unwrap_or_default();
            for (ix, model_info) in self.models.iter().enumerate() {
                let mid = model_info.id.clone();
                let label = model_info.label.clone();
                let is_cur = mid == cur_model;
                let target = sel_id.clone();
                items.push(
                    div()
                        .id(("model-menu-item", ix))
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(label),
                        )
                        .when(is_cur, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_size(px(13.))
                                    .text_color(th.accent)
                                    .child("✓"),
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.show_model_menu = false;
                                if target.is_empty() {
                                    this.status = t(this.locale(), "status.select_session").to_string();
                                } else if this.try_model_switch_confirm(&target, &mid, cx) {
                                    // confirmation dialog opened
                                } else {
                                    let _ = this
                                        .cmd_tx
                                        .send(UiCmd::SetModel(target.clone(), mid.clone()));
                                }
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            }
            model_menu = Some(
                div()
                    .id("model-menu")
                    .w(px(280.))
                    .max_w(px(340.))
                    .rounded(px(10.))
                    .bg(th.raised)
                    .border(px(0.5))
                    .border_color(th.line)
                    .shadow(menu_shadow)
                    .flex()
                    .flex_col()
                    .py(px(4.))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev, _w, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .children(items)
                    .into_any_element(),
            );
        }
        model_menu
    }
}
