//! Port of `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenuEntry.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::renderer::lib::browserTextHighlight::{
    findBrowserTextMatches, splitBrowserTextHighlights, BrowserTextRange, BrowserTextSegment,
};
use crate::apps::desktop::src::shared::browser_overlay::{
    browser_overlay_enabled_indices, browser_overlay_icon_glyph, browser_overlay_item,
    BrowserOverlayEntryData,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenuEntry.vue";
pub const TS_LINES: usize = 79;

pub const TS_FUNCTIONS: &[&str] = &["segments"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub item: Value,
}

pub fn menu_entry_segments(
    text: &str,
    ranges: Option<&[BrowserTextRange]>,
    highlight_query: Option<&str>,
) -> Vec<BrowserTextSegment> {
    match ranges {
        Some(ranges) => splitBrowserTextHighlights(text, Some(ranges)),
        None => match highlight_query.filter(|query| !query.is_empty()) {
            Some(query) => splitBrowserTextHighlights(text, Some(&findBrowserTextMatches(text, query))),
            None => splitBrowserTextHighlights(text, None),
        },
    }
}

pub fn menu_entry_has_icon_gutter(items: &[BrowserOverlayEntryData]) -> bool {
    items.iter().any(|entry| match entry {
        BrowserOverlayEntryData::Item { icon, favicon, .. } => !icon.is_empty() || favicon.is_some(),
        BrowserOverlayEntryData::Zoom { icon, .. } => !icon.is_empty(),
        _ => false,
    })
}

pub fn menu_entry_action_id(entry: &BrowserOverlayEntryData) -> Option<String> {
    match entry {
        BrowserOverlayEntryData::Item { id, disabled, .. } if !*disabled => Some(id.clone()),
        BrowserOverlayEntryData::Choices { value, disabled, options, .. }
            if !*disabled && options.iter().any(|(id, _)| id == value) =>
        {
            Some(value.clone())
        }
        BrowserOverlayEntryData::Zoom { reset_action, reset_disabled, .. } if !*reset_disabled => {
            Some(reset_action.clone())
        }
        _ => None,
    }
}

pub fn menu_entry_action_button_ids(entry: &BrowserOverlayEntryData) -> Vec<String> {
    match entry {
        BrowserOverlayEntryData::Item { actions, disabled, .. } if !*disabled => {
            actions.iter().map(|action| action.id.clone()).collect()
        }
        _ => Vec::new(),
    }
}

pub fn menu_entry_is_highlighted(items: &[BrowserOverlayEntryData], index: usize, selected: usize) -> bool {
    browser_overlay_enabled_indices(items)
        .iter()
        .position(|ix| *ix == index)
        .map(|position| position == selected)
        .unwrap_or(false)
}

pub fn browser_overlay_menu_entry_el(
    th: Theme,
    entry: &BrowserOverlayEntryData,
    icon_gutter: bool,
    selected: usize,
    index: usize,
    cx: &mut Context<Desktop>,
) -> AnyElement {
    match entry {
        BrowserOverlayEntryData::Separator => div()
            .id(("browser-overlay-entry-sep", index))
            .h(px(1.))
            .mx(px(8.))
            .my(px(4.))
            .bg(th.line)
            .into_any_element(),
        BrowserOverlayEntryData::Section { label, .. } => div()
            .id(("browser-overlay-entry-section", index))
            .px(px(12.))
            .py(px(6.))
            .text_size(px(12.))
            .text_color(th.muted)
            .child(label.clone())
            .into_any_element(),
        BrowserOverlayEntryData::Note { label, .. } => div()
            .id(("browser-overlay-entry-note", index))
            .px(px(12.))
            .py(px(4.))
            .text_size(px(11.))
            .text_color(th.muted)
            .child(label.clone())
            .into_any_element(),
        BrowserOverlayEntryData::Item {
            id,
            label,
            icon,
            favicon,
            shortcut,
            disabled,
            selected: item_selected,
            danger,
            starred,
            description,
            detail,
            tone,
            actions,
            progress,
            ..
        } => {
            let highlighted = selected == index;
            let dis = *disabled;
            let item_id = id.clone();
            let tone_color = if *danger || tone.as_deref() == Some("danger") {
                th.danger
            } else if tone.as_deref() == Some("warning") {
                th.warning
            } else {
                th.text
            };
            let mut row = div()
                .id(("browser-overlay-entry-item", index))
                .min_h(px(32.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(7.))
                .flex()
                .flex_row()
                .items_start()
                .gap(px(6.))
                .when(*item_selected == Some(true), |d| d.bg(th.accent_soft))
                .when(highlighted && *item_selected != Some(true), |d| d.bg(th.hover))
                .when(!dis, |d| d.cursor_pointer())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        cx.stop_propagation();
                        if dis {
                            return;
                        }
                        if let Some(menu_id) = match browser_overlay_current() {
                            Some((_, BrowserOverlayConfigData::Menu { menu_id, .. })) => Some(menu_id),
                            _ => None,
                        } {
                            this.browser_overlay_menu_item(&menu_id, &item_id, cx);
                        }
                    }),
                );
            if icon_gutter {
                let glyph = if favicon.is_some() {
                    "▣".to_string()
                } else {
                    browser_overlay_icon_glyph(icon).to_string()
                };
                row = row.child(
                    div()
                        .w(px(20.))
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(if dis { th.faint } else { th.muted })
                        .child(glyph),
                );
            }
            let mut col = div().flex_1().min_w_0().flex().flex_col();
            let label_segments = menu_entry_segments(label, None, None);
            let mut title_row = div().flex().flex_row().items_center().gap_1().min_w_0();
            for segment in label_segments {
                title_row = title_row.child(
                    div()
                        .when(segment.r#match, |d| d.font_weight(FontWeight::MEDIUM))
                        .truncate()
                        .text_size(px(13.))
                        .text_color(if dis { th.faint } else { tone_color })
                        .child(segment.text),
                );
            }
            col = col.child(title_row);
            if let Some(desc) = description {
                let mut desc_row = div().flex().flex_row().flex_wrap().text_size(px(11.)).text_color(th.muted);
                for segment in menu_entry_segments(desc, None, None) {
                    desc_row = desc_row.child(
                        div()
                            .when(segment.r#match, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(segment.text),
                    );
                }
                col = col.child(desc_row);
            }
            if let Some((plabel, pvalue, paused)) = progress {
                let label = plabel.chars().take(256).collect::<String>();
                let fraction = pvalue.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                col = col.child(
                    div()
                        .id(("browser-overlay-progress", index))
                        .text_size(px(10.))
                        .text_color(if *paused { th.muted } else { th.accent })
                        .child(label)
                        .child(
                            div()
                                .mt(px(3.))
                                .h(px(4.))
                                .w_full()
                                .rounded(px(2.))
                                .bg(th.line)
                                .child(
                                    div()
                                        .h(px(4.))
                                        .rounded(px(2.))
                                        .bg(if *paused { th.muted } else { th.accent })
                                        .w(px((fraction * 160.0).max(0.0))),
                                ),
                        ),
                );
            }
            row = row.child(col);
            if let Some(detail) = detail {
                row = row.child(
                    div()
                        .flex_none()
                        .max_w(px(120.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(detail.clone()),
                );
            }
            if *starred {
                row = row.child(div().flex_none().text_size(px(12.)).text_color(th.warning).child("★"));
            }
            if *item_selected == Some(true) {
                row = row.child(div().flex_none().text_size(px(12.)).text_color(th.accent).child("✓"));
            }
            if !shortcut.is_empty() {
                row = row.child(
                    div()
                        .flex_none()
                        .px(px(4.))
                        .rounded(px(4.))
                        .border(px(1.))
                        .border_color(th.line)
                        .text_size(px(10.))
                        .text_color(th.muted)
                        .child(shortcut.join("+")),
                );
            }
            for (aix, action) in actions.iter().enumerate() {
                let aid = action.id.clone();
                let adis = dis;
                row = row.child(
                    div()
                        .id(("browser-overlay-entry-action", index * 8 + aix))
                        .w(px(26.))
                        .h(px(26.))
                        .flex_none()
                        .rounded(px(7.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!adis, |d| d.cursor_pointer().hover(|h| h.bg(th.hover)))
                        .when(adis, |d| d.opacity(0.4))
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(browser_overlay_icon_glyph(&action.icon).to_string())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                if adis {
                                    return;
                                }
                                if let Some(menu_id) = match browser_overlay_current() {
                                    Some((_, BrowserOverlayConfigData::Menu { menu_id, .. })) => Some(menu_id),
                                    _ => None,
                                } {
                                    this.browser_overlay_menu_item(&menu_id, &aid, cx);
                                }
                            }),
                        ),
                );
            }
            row.into_any_element()
        }
        BrowserOverlayEntryData::Choices { label, icon, value, options, disabled, notice, .. } => {
            let mut col = div()
                .id(("browser-overlay-entry-choices", index))
                .px(px(12.))
                .py(px(4.))
                .flex()
                .flex_col()
                .gap(px(4.));
            let mut head = div().flex().flex_row().items_center().gap_2().child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(browser_overlay_icon_glyph(icon).to_string()),
            );
            head = head.child(div().text_size(px(13.)).text_color(th.text).child(label.clone()));
            col = col.child(head);
            let mut seg = div().flex().flex_row().gap_1().flex_wrap();
            for (oidx, (oid, olabel)) in options.iter().enumerate() {
                let oid_c = oid.clone();
                let active = oid == value;
                let dis = *disabled;
                seg = seg.child(
                    div()
                        .id(("browser-overlay-entry-choice", index * 16 + oidx))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .when(active, |d| d.bg(th.accent_soft))
                        .when(!dis, |d| d.cursor_pointer())
                        .when(dis, |d| d.opacity(0.45))
                        .text_size(px(12.))
                        .text_color(if active { th.text } else { th.muted })
                        .child(olabel.clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                if dis {
                                    return;
                                }
                                if let Some(menu_id) = match browser_overlay_current() {
                                    Some((_, BrowserOverlayConfigData::Menu { menu_id, .. })) => Some(menu_id),
                                    _ => None,
                                } {
                                    this.browser_overlay_menu_item(&menu_id, &oid_c, cx);
                                }
                            }),
                        ),
                );
            }
            col = col.child(seg);
            if let Some((msg, link_label, action_id)) = notice {
                let action_c = action_id.clone();
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().text_size(px(11.)).text_color(th.muted).child(msg.clone()))
                        .child(
                            div()
                                .id(("browser-overlay-entry-notice", index))
                                .px(px(6.))
                                .text_size(px(11.))
                                .text_color(th.accent)
                                .cursor_pointer()
                                .child(link_label.clone())
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        if let Some(menu_id) = match browser_overlay_current() {
                                            Some((_, BrowserOverlayConfigData::Menu { menu_id, .. })) => Some(menu_id),
                                            _ => None,
                                        } {
                                            this.browser_overlay_menu_item(&menu_id, &action_c, cx);
                                        }
                                    }),
                                ),
                        ),
                );
            }
            col.into_any_element()
        }
        BrowserOverlayEntryData::Zoom { .. } => {
            let value = match entry {
                BrowserOverlayEntryData::Zoom { id, label, icon, value, decrease_action, decrease_label, increase_action, increase_label, reset_action, reset_label, decrease_disabled, increase_disabled, reset_disabled } => json!({
                    "id": id, "label": label, "icon": icon, "value": value,
                    "decreaseAction": decrease_action, "decreaseLabel": decrease_label,
                    "increaseAction": increase_action, "increaseLabel": increase_label,
                    "resetAction": reset_action, "resetLabel": reset_label,
                    "decreaseDisabled": decrease_disabled,
                    "increaseDisabled": increase_disabled,
                    "resetDisabled": reset_disabled,
                }),
                _ => Value::Null,
            };
            crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayZoomItem::browser_overlay_zoom_item_el(
                th,
                &value,
                icon_gutter,
                cx,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::browser_overlay::browser_overlay_item;

    #[core::prelude::v1::test]
    fn splits_highlights_for_entry_text() {
        let segments = menu_entry_segments("Alpha docs", None, Some("docs"));
        assert!(segments.iter().any(|segment| segment.r#match && segment.text == "docs"));
        let raw = menu_entry_segments("plain", None, None);
        assert_eq!(raw.len(), 1);
        assert!(!raw[0].r#match);
    }

    #[core::prelude::v1::test]
    fn resolves_entry_actions_and_icon_gutter() {
        let mut item = browser_overlay_item("open", "Open", "search");
        assert_eq!(menu_entry_action_id(&item).as_deref(), Some("open"));
        assert!(menu_entry_has_icon_gutter(&[item.clone()]));
        if let BrowserOverlayEntryData::Item { disabled, actions, .. } = &mut item {
            *disabled = true;
            actions.push(crate::apps::desktop::src::shared::browser_overlay::BrowserOverlayActionButton {
                id: "act".into(),
                label: "Act".into(),
                icon: "plus".into(),
                keep_open: false,
            });
        }
        assert_eq!(menu_entry_action_id(&item), None);
        assert!(menu_entry_action_button_ids(&item).is_empty());
        assert!(!menu_entry_has_icon_gutter(&[BrowserOverlayEntryData::Separator]));
    }
}
