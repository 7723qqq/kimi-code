//! Mirror of `packages/app-components/src/composer/LinkCardHost.vue` (11 lines)
//! plus the GPUI renderer for `LinkCard.vue`.
//!
//! Declarative Vue host template that teleports `LinkCard` into
//! `linkCardState.mount.container`. The singleton state is implemented in
//! `composer::linkCard` (`mount_link_card`, `with_link_card`,
//! `link_card_state_id`).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composer::link_card::{with_link_card, with_link_card_mut};
use crate::packages::app_composer::src::features::link::edit::parse_edited_link;
use crate::packages::app_composer::src::features::link::url::{parse_http_url, LinkAttrs};
use crate::packages::app_composer::src::transcript::mentionTooltip::LinkCardMode;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/LinkCardHost.vue";
pub const TS_LINES: usize = 11;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn link_card_edit_next(href: &str, label: &str, original_label: &str) -> Option<LinkAttrs> {
    let mut next = parse_edited_link(href, label)?;
    next.custom_label = if next.label != original_label {
        Some(true)
    } else {
        None
    };
    Some(next)
}

impl Desktop {
    pub fn link_card_host_el(
        &mut self,
        th: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let info = with_link_card(|entry| {
            (
                entry.id,
                entry.mount.attrs.label.clone(),
                entry.mount.attrs.href.clone(),
                entry.mount.editable,
                entry.mount.initial_mode,
            )
        });
        let Some((id, original_label, original_href, editable, initial_mode)) = info else {
            self.link_card_entry_id = None;
            self.link_card_hidden_id = None;
            return None;
        };
        if self.link_card_hidden_id == Some(id) {
            return None;
        }
        if self.link_card_entry_id != Some(id) {
            self.link_card_entry_id = Some(id);
            self.link_card_mode = initial_mode;
            self.link_card_label_in.update(cx, |state, cx| {
                state.set_value(&original_label, window, cx);
            });
            self.link_card_href_in.update(cx, |state, cx| {
                state.set_value(&original_href, window, cx);
            });
            if initial_mode == LinkCardMode::Edit {
                let _ = with_link_card_mut(|entry| (entry.mount.set_editing)(true));
                self.link_card_label_in.update(cx, |state, cx| {
                    state.focus(window, cx);
                });
            }
        }
        let locale = self.locale();
        let editing = self.link_card_mode == LinkCardMode::Edit;
        let label_now = self.link_card_label_in.read(cx).value().to_string();
        let href_now = self.link_card_href_in.read(cx).value().to_string();
        let mut card = div()
            .id("link-card-host")
            .absolute()
            .right(px(24.))
            .bottom(px(120.))
            .w(px(360.))
            .rounded(px(12.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.10),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(-6.0),
                inset: false,
            }])
            .p(px(12.))
            .flex()
            .flex_col()
            .gap_3();
        if !editing {
            card = card
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(locale, "composer.linkTextLabel")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(original_label.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(locale, "composer.linkUrlLabel")),
                        )
                        .child({
                            let href = original_href.clone();
                            div()
                                .id("link-card-open-url")
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .cursor_pointer()
                                .text_size(px(13.))
                                .text_color(th.accent)
                                .child(href.clone())
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        open_url(&href);
                                    }),
                                )
                        }),
                );
        } else {
            let href_trim = href_now.trim();
            let invalid =
                !href_trim.is_empty() && parse_http_url(href_trim).is_none();
            let mut rows = div().flex().flex_col().gap_2();
            rows = rows
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(locale, "composer.linkEditTextField")),
                        )
                        .child(
                            div()
                                .id("link-card-label-input")
                                .rounded(px(7.))
                                .border(px(1.))
                                .border_color(th.line_strong)
                                .px(px(8.))
                                .py(px(4.))
                                .child(
                                    Textarea::new(&self.link_card_label_in)
                                        .appearance(false)
                                        .bordered(false)
                                        .w_full(),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(locale, "composer.linkEditUrlField")),
                        )
                        .child(
                            div()
                                .id("link-card-href-input")
                                .rounded(px(7.))
                                .border(px(1.))
                                .border_color(if invalid { th.danger } else { th.line_strong })
                                .px(px(8.))
                                .py(px(4.))
                                .child(
                                    Textarea::new(&self.link_card_href_in)
                                        .appearance(false)
                                        .bordered(false)
                                        .w_full(),
                                ),
                        ),
                );
            if invalid {
                rows = rows.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.danger)
                        .child(t(locale, "composer.linkEditInvalidUrl")),
                );
            }
            card = card.child(rows);
        }
        if editing || editable {
            let mut actions = div().flex().flex_row().justify_end().gap_1();
            if editing {
                let id_for_cancel = id;
                actions = actions.child(
                    div()
                        .id("link-card-cancel")
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(28.))
                        .px(px(10.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(t(locale, "common.cancel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                let _ = with_link_card_mut(|entry| (entry.mount.close)());
                                this.link_card_hidden_id = Some(id_for_cancel);
                                this.link_card_mode = LinkCardMode::View;
                                cx.notify();
                            }),
                        ),
                );
                let edited = parse_edited_link(&href_now, &label_now);
                let can_save = edited.is_some();
                let id_for_save = id;
                let label_original = original_label.clone();
                actions = actions.child(
                    div()
                        .id("link-card-save")
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(28.))
                        .px(px(10.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.accent)
                        .when(can_save, |d| d.cursor_pointer())
                        .when(!can_save, |d| d.opacity(0.4))
                        .bg(th.accent)
                        .text_size(px(12.))
                        .text_color(th.bg)
                        .child(t(locale, "composer.linkEditSave"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                let label = this
                                    .link_card_label_in
                                    .read(cx)
                                    .value()
                                    .to_string();
                                let href = this
                                    .link_card_href_in
                                    .read(cx)
                                    .value()
                                    .to_string();
                                let Some(next) =
                                    link_card_edit_next(&href, &label, &label_original)
                                else {
                                    return;
                                };
                                let _ = with_link_card_mut(|entry| (entry.mount.save)(next));
                                this.link_card_hidden_id = Some(id_for_save);
                                this.link_card_mode = LinkCardMode::View;
                                cx.notify();
                            }),
                        ),
                );
            } else if editable {
                let id_for_remove = id;
                actions = actions.child(
                    div()
                        .id("link-card-remove")
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(28.))
                        .px(px(10.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(t(locale, "composer.linkRemove"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                let _ = with_link_card_mut(|entry| (entry.mount.remove)());
                                this.link_card_hidden_id = Some(id_for_remove);
                                cx.notify();
                            }),
                        ),
                );
                actions = actions.child(
                    div()
                        .id("link-card-edit")
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(28.))
                        .px(px(10.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(t(locale, "composer.linkEditTitle"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                cx.stop_propagation();
                                this.link_card_mode = LinkCardMode::Edit;
                                let _ = with_link_card_mut(|entry| (entry.mount.set_editing)(true));
                                this.link_card_label_in.update(cx, |state, cx| {
                                    state.focus(_w, cx);
                                });
                                cx.notify();
                            }),
                        ),
                );
            }
            card = card.child(actions);
        }
        Some(card.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn edit_next_sets_custom_label_only_when_changed() {
        let unchanged = link_card_edit_next("https://example.com/a", "A", "A").unwrap();
        assert_eq!(unchanged.custom_label, None);
        assert_eq!(unchanged.label, "A");
        let changed = link_card_edit_next("https://example.com/b", "B", "A").unwrap();
        assert_eq!(changed.custom_label, Some(true));
        assert!(link_card_edit_next("not a url", "B", "A").is_none());
    }
}
