//! Browser overlay view and tab state (renderer/components/browser-overlay).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::shared::browser_control::BrowserTabControl;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;

#[derive(Clone, Debug)]
pub struct BrowserTabState {
    pub view: Option<Entity<WebView>>,
    pub url: String,
    pub id: String,
    pub generation: u64,
    pub title_cache: String,
    pub custom_title: String,
    pub favicon: Option<String>,
    pub loading: bool,
    pub muted: bool,
    pub zoom_factor: f64,
    pub device: Option<crate::apps::desktop::src::shared::browser_device::BrowserDeviceState>,
    pub emulate_focus: bool,
    pub controlled: Option<BrowserTabControl>,
}

pub struct BrowserOverlayView {
    pub focus_handle: FocusHandle,
    pub selected: usize,
    pub focused_once: bool,
    pub prompt_input: Option<Entity<TextareaState>>,
    pub _prompt_sub: Option<Subscription>,
    pub prompt_for: String,
    pub prompt_checked: bool,
    pub scroll: ScrollHandle,
    pub ann_open: std::collections::HashSet<String>,
    pub ann_classes_expanded: bool,
    pub ann_feedback: String,
}

pub fn browser_overlay_menu_navigation_index(
    key: &str,
    shift: bool,
    index: i32,
    count: usize,
) -> Option<i32> {
    if !matches!(
        key.to_ascii_lowercase().as_str(),
        "arrowdown" | "arrowup" | "home" | "end" | "tab"
    ) {
        let lower = key.to_ascii_lowercase();
        if !matches!(lower.as_str(), "arrowdown" | "arrowup" | "home" | "end" | "tab") {
            return None;
        }
    }
    if count == 0 {
        return Some(-1);
    }
    let lower = key.to_ascii_lowercase();
    if lower == "home" {
        return Some(0);
    }
    if lower == "end" {
        return Some(count as i32 - 1);
    }
    let direction = if lower == "arrowup" || (lower == "tab" && shift) {
        -1
    } else {
        1
    };
    if index < 0 {
        return Some(if direction == -1 {
            count as i32 - 1
        } else {
            0
        });
    }
    Some(
        (index + direction + count as i32).rem_euclid(count as i32),
    )
}

impl BrowserOverlayView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = browser_overlay_current().map(|(_, c)| c);
        let mut prompt_input: Option<Entity<TextareaState>> = None;
        let mut prompt_sub: Option<Subscription> = None;
        let mut prompt_for = String::new();
        let mut prompt_checked = false;
        if let Some(BrowserOverlayConfigData::Dialog(d)) = &current {
            prompt_for = d.dialog_id.clone();
            if let Some((_, checked, _)) = &d.checkbox {
                prompt_checked = *checked;
            }
            if let Some(input) = &d.input {
                if !input.read_only {
                    let entity = cx.new(|cx| {
                        TextareaState::new(window, cx)
                            .placeholder(input.placeholder.clone())
                            .auto_grow(1, if input.single_line { 1 } else { 3 })
                    });
                    if !input.value.is_empty() {
                        let entity2 = entity.clone();
                        let v = input.value.clone();
                        entity2.update(cx, |state, cx| {
                            state.set_value(&v, window, cx);
                        });
                    }
                    let sub = cx.subscribe(&entity, |this, _input, event, cx| {
                        if let InputEvent::PressEnter { .. } = event {
                            this.overlay_send_dialog_action("confirm", cx);
                        }
                    });
                    prompt_input = Some(entity);
                    prompt_sub = Some(sub);
                }
            }
        }
        let selected = match &current {
            Some(BrowserOverlayConfigData::Menu { items, .. }) => {
                let enabled = browser_overlay_enabled_indices(items);
                enabled
                    .iter()
                    .position(|ix| {
                        matches!(
                            items.get(*ix),
                            Some(BrowserOverlayEntryData::Item {
                                selected: Some(true),
                                ..
                            })
                        )
                    })
                    .unwrap_or(0)
            }
            _ => 0,
        };
        Self {
            focus_handle: cx.focus_handle(),
            selected,
            focused_once: false,
            prompt_input,
            _prompt_sub: prompt_sub,
            prompt_for,
            prompt_checked,
            scroll: ScrollHandle::new(),
            ann_open: std::collections::HashSet::new(),
            ann_classes_expanded: false,
            ann_feedback: String::new(),
        }
    }

    fn overlay_prompt_value(&self, cx: &mut Context<Self>) -> Option<String> {
        self.prompt_input
            .as_ref()
            .map(|i| i.read(cx).value().to_string())
    }

    fn overlay_send_dialog_action(&mut self, action: &str, cx: &mut Context<Self>) {
        let value = self.overlay_prompt_value(cx);
        let checked = if matches!(
            browser_overlay_current(),
            Some((_, BrowserOverlayConfigData::Dialog(ref d))) if d.checkbox.is_some()
        ) {
            Some(self.prompt_checked)
        } else {
            None
        };
        browser_overlay_send(BrowserOverlayActionMsg::DialogAction {
            dialog_id: self.prompt_for.clone(),
            action: action.to_string(),
            value,
            checked,
        });
    }

    fn overlay_click_item(&mut self, item_id: &str) {
        let menu_id = match browser_overlay_current() {
            Some((_, BrowserOverlayConfigData::Menu { menu_id, .. })) => menu_id.clone(),
            _ => return,
        };
        browser_overlay_send(BrowserOverlayActionMsg::MenuItem {
            menu_id,
            item_id: item_id.to_string(),
            keep_open: false,
        });
    }

    fn overlay_activate_enabled(&mut self, items: &[BrowserOverlayEntryData], ix: usize, cx: &mut Context<Self>) {
        match items.get(ix) {
            Some(BrowserOverlayEntryData::Item { id, disabled, .. }) => {
                if !*disabled {
                    let id = id.clone();
                    self.overlay_click_item(&id);
                }
            }
            Some(BrowserOverlayEntryData::Choices { id, value, disabled, .. }) => {
                if !*disabled && !value.is_empty() {
                    let id = value.clone();
                    let _ = id;
                    let value_id = value.clone();
                    self.overlay_click_item(&value_id);
                    let _ = id;
                }
            }
            Some(BrowserOverlayEntryData::Zoom {
                reset_action,
                reset_disabled,
                ..
            }) => {
                if !*reset_disabled {
                    let id = reset_action.clone();
                    self.overlay_click_item(&id);
                }
                let _ = cx;
            }
            _ => {}
        }
    }

    fn overlay_adjust_enabled(&mut self, items: &[BrowserOverlayEntryData], ix: usize, forward: bool) {
        match items.get(ix) {
            Some(BrowserOverlayEntryData::Choices {
                value,
                options,
                disabled,
                ..
            }) => {
                if *disabled || options.is_empty() {
                    return;
                }
                let cur = options
                    .iter()
                    .position(|(oid, _)| oid == value)
                    .unwrap_or(0);
                let next = if forward {
                    (cur + 1) % options.len()
                } else if cur == 0 {
                    options.len() - 1
                } else {
                    cur - 1
                };
                let id = options[next].0.clone();
                self.overlay_click_item(&id);
            }
            Some(BrowserOverlayEntryData::Zoom {
                decrease_action,
                decrease_disabled,
                increase_action,
                increase_disabled,
                ..
            }) => {
                if forward && !*increase_disabled {
                    let id = increase_action.clone();
                    self.overlay_click_item(&id);
                } else if !forward && !*decrease_disabled {
                    let id = decrease_action.clone();
                    self.overlay_click_item(&id);
                }
            }
            _ => {}
        }
    }

    fn overlay_on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some((_, cfg)) = browser_overlay_current() else {
            return;
        };
        let key = ev.keystroke.key.clone();
        let shift = ev.keystroke.modifiers.shift;
        if key.eq_ignore_ascii_case("escape") {
            match &cfg {
                BrowserOverlayConfigData::Menu { .. } => {
                    browser_overlay_send(BrowserOverlayActionMsg::Dismiss {
                        reason: "escape".to_string(),
                        value: None,
                    });
                }
                BrowserOverlayConfigData::Dialog(d) => {
                    if d.loading {
                        return;
                    }
                    let single_prompt = d
                        .input
                        .as_ref()
                        .map(|i| i.single_line)
                        .unwrap_or(false);
                    if !d.dismissible && single_prompt {
                        browser_overlay_send(BrowserOverlayActionMsg::DialogAction {
                            dialog_id: d.dialog_id.clone(),
                            action: "cancel".to_string(),
                            value: None,
                            checked: None,
                        });
                    } else if d.dismissible {
                        browser_overlay_send(BrowserOverlayActionMsg::Dismiss {
                            reason: "escape".to_string(),
                            value: self.overlay_prompt_value(cx),
                        });
                    }
                }
            }
            return;
        }
        match cfg {
            BrowserOverlayConfigData::Menu { items, .. } => {
                let enabled = browser_overlay_enabled_indices(&items);
                if enabled.is_empty() {
                    return;
                }
                if self.selected >= enabled.len() {
                    self.selected = enabled.len() - 1;
                }
                if let Some(next) =
                    browser_overlay_menu_navigation_index(&key, shift, self.selected as i32, enabled.len())
                {
                    if next >= 0 {
                        self.selected = next as usize;
                        cx.notify();
                    }
                    return;
                }
                let ix = enabled[self.selected];
                if key.eq_ignore_ascii_case("enter") || key == " " || key.eq_ignore_ascii_case("space") {
                    self.overlay_activate_enabled(&items, ix, cx);
                } else if key.eq_ignore_ascii_case("arrowright") {
                    self.overlay_adjust_enabled(&items, ix, true);
                } else if key.eq_ignore_ascii_case("arrowleft") {
                    self.overlay_adjust_enabled(&items, ix, false);
                }
            }
            BrowserOverlayConfigData::Dialog(d) => {
                if d.loading {
                    return;
                }
                if key.eq_ignore_ascii_case("enter") {
                    let single = d.input.as_ref().map(|i| i.single_line).unwrap_or(false);
                    if !single {
                        browser_overlay_send(BrowserOverlayActionMsg::DialogAction {
                            dialog_id: d.dialog_id.clone(),
                            action: "confirm".to_string(),
                            value: self.overlay_prompt_value(cx),
                            checked: if d.checkbox.is_some() {
                                Some(self.prompt_checked)
                            } else {
                                None
                            },
                        });
                    }
                }
            }
        }
    }

    fn render_menu_entry(
        &mut self,
        th: Theme,
        m: &BrowserOverlayMenuData,
        ix: usize,
        icon_gutter: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = &m.items[ix];
        match entry {
            BrowserOverlayEntryData::Separator => div()
                .id(("browser-overlay-sep", ix))
                .h(px(1.))
                .mx(px(8.))
                .my(px(4.))
                .bg(th.line)
                .into_any_element(),
            BrowserOverlayEntryData::Section { label, .. } => div()
                .id(("browser-overlay-section", ix))
                .px(px(12.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(th.muted)
                .child(label.clone())
                .into_any_element(),
            BrowserOverlayEntryData::Note { label, .. } => div()
                .id(("browser-overlay-note", ix))
                .px(px(12.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(th.muted)
                .child(label.clone())
                .into_any_element(),
            BrowserOverlayEntryData::Choices {
                id: _,
                label,
                icon,
                value,
                options,
                disabled,
                notice,
            } => {
                let mut col = div()
                    .id(("browser-overlay-choices", ix))
                    .px(px(12.))
                    .py(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(4.));
                let mut head = div().flex().flex_row().items_center().gap_2();
                if icon_gutter && !icon.is_empty() {
                    head = head.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(browser_overlay_icon_glyph(icon).to_string()),
                    );
                }
                head = head.child(
                    div()
                        .text_size(px(13.))
                        .when(*disabled, |d| d.text_color(th.faint))
                        .child(label.clone()),
                );
                col = col.child(head);
                let mut seg = div().flex().flex_row().gap(px(4.)).flex_wrap();
                for (oidx, (oid, olabel)) in options.iter().enumerate() {
                    let oid_c = oid.clone();
                    let active = oid == value;
                    let dis = *disabled;
                    seg = seg.child(
                        div()
                            .id(("browser-overlay-choice", ix * 16 + oidx))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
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
                                    if !dis {
                                        this.overlay_click_item(&oid_c);
                                    }
                                    let _ = cx;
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
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.))
                                    .text_color(th.muted)
                                    .child(msg.clone()),
                            )
                            .child(
                                div()
                                    .id(("browser-overlay-notice-link", ix))
                                    .px(px(6.))
                                    .text_size(px(11.))
                                    .text_color(th.accent)
                                    .cursor_pointer()
                                    .child(link_label.clone())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            cx.stop_propagation();
                                            this.overlay_click_item(&action_c);
                                        }),
                                    ),
                            ),
                    );
                }
                col.into_any_element()
            }
            BrowserOverlayEntryData::Zoom {
                id: _,
                label,
                icon,
                value,
                decrease_action,
                decrease_label: _,
                increase_action,
                increase_label: _,
                reset_action,
                reset_label: _,
                decrease_disabled,
                increase_disabled,
                reset_disabled,
            } => {
                let dec = decrease_action.clone();
                let inc = increase_action.clone();
                let rst = reset_action.clone();
                let dec_dis = *decrease_disabled;
                let inc_dis = *increase_disabled;
                let rst_dis = *reset_disabled;
                let mut row = div()
                    .id(("browser-overlay-zoom", ix))
                    .px(px(12.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2();
                if icon_gutter && !icon.is_empty() {
                    row = row.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(browser_overlay_icon_glyph(icon).to_string()),
                    );
                }
                row = row
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .id(("browser-overlay-zoom-dec", ix))
                            .w(px(26.))
                            .h(px(26.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!dec_dis, |d| d.cursor_pointer().hover(|h| h.bg(th.hover)))
                            .when(dec_dis, |d| d.opacity(0.4))
                            .text_size(px(14.))
                            .text_color(th.muted)
                            .child("−")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    if !dec_dis {
                                        this.overlay_click_item(&dec);
                                    }
                                }),
                            ),
                    )
                    .child(
                        div()
                            .min_w(px(48.))
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(value.clone()),
                    )
                    .child(
                        div()
                            .id(("browser-overlay-zoom-inc", ix))
                            .w(px(26.))
                            .h(px(26.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!inc_dis, |d| d.cursor_pointer().hover(|h| h.bg(th.hover)))
                            .when(inc_dis, |d| d.opacity(0.4))
                            .text_size(px(14.))
                            .text_color(th.muted)
                            .child("+")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    if !inc_dis {
                                        this.overlay_click_item(&inc);
                                    }
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id(("browser-overlay-zoom-reset", ix))
                            .w(px(26.))
                            .h(px(26.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!rst_dis, |d| d.cursor_pointer().hover(|h| h.bg(th.hover)))
                            .when(rst_dis, |d| d.opacity(0.4))
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .child("⟳")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    if !rst_dis {
                                        this.overlay_click_item(&rst);
                                    }
                                }),
                            ),
                    );
                row.into_any_element()
            }
            BrowserOverlayEntryData::Item {
                id,
                label,
                icon,
                shortcut,
                disabled,
                selected,
                danger,
                starred,
                description,
                detail,
                tone,
                actions,
                progress,
                ..
            } => {
                let enabled = browser_overlay_enabled_indices(&m.items);
                let highlighted = enabled
                    .iter()
                    .position(|e| *e == ix)
                    .map(|pos| pos == self.selected)
                    .unwrap_or(false);
                let is_selected = *selected == Some(true);
                let item_id = id.clone();
                let dis = *disabled;
                let tone_color = if *danger || tone.as_deref() == Some("danger") {
                    th.danger
                } else if tone.as_deref() == Some("warning") {
                    th.warning
                } else {
                    th.text
                };
                let mut row = div()
                    .id(("browser-overlay-item", ix))
                    .min_h(px(32.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.))
                    .when(is_selected, |d| d.bg(th.accent_soft))
                    .when(highlighted && !is_selected, |d| d.bg(th.hover))
                    .when(!dis, |d| d.cursor_pointer())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            if !dis {
                                this.overlay_click_item(&item_id);
                            }
                            let _ = cx;
                        }),
                    );
                if icon_gutter {
                    let glyph = browser_overlay_icon_glyph(icon);
                    row = row.child(
                        div()
                            .w(px(20.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(if dis { th.faint } else { th.muted })
                            .child(glyph.to_string()),
                    );
                }
                let mut col = div().flex_1().min_w_0().flex().flex_col();
                let mut title = div().flex().flex_row().items_center().gap(px(6.)).min_w_0();
                title = title.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(if dis { th.faint } else { tone_color })
                        .child(label.clone()),
                );
                col = col.child(title);
                if let Some(desc) = description {
                    col = col.child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(desc.clone()),
                    );
                }
                if let Some((plabel, pvalue, _paused)) = progress {
                    let _ = plabel;
                    let frac = pvalue.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                    col = col.child(
                        div()
                            .mt(px(4.))
                            .h(px(4.))
                            .w_full()
                            .rounded(px(2.))
                            .bg(th.line)
                            .child(
                                div()
                                    .h(px(4.))
                                    .rounded(px(2.))
                                    .bg(th.accent)
                                    .w(px((frac * 160.0).max(0.0))),
                            ),
                    );
                }
                row = row.child(col);
                if let Some(det) = detail {
                    row = row.child(
                        div()
                            .flex_none()
                            .max_w(px(120.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(det.clone()),
                    );
                }
                if *starred {
                    row = row.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(th.warning)
                            .child("★"),
                    );
                }
                if is_selected && !m.preserve_focus {
                    row = row.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(th.accent)
                            .child("✓"),
                    );
                }
                if !shortcut.is_empty() {
                    row = row.child(
                        div()
                            .flex_none()
                            .px(px(4.))
                            .py(px(1.))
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
                            .id(("browser-overlay-item-action", ix * 8 + aix))
                            .w(px(26.))
                            .h(px(26.))
                            .flex_none()
                            .rounded(px(6.))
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
                                    if !adis {
                                        this.overlay_click_item(&aid);
                                    }
                                }),
                            ),
                    );
                }
                row.into_any_element()
            }
        }
    }

    fn render_menu(&mut self, th: Theme, m: BrowserOverlayMenuData, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let vh = f32::from(window.viewport_size().height);
        let icon_gutter = m.items.iter().any(|e| match e {
            BrowserOverlayEntryData::Item { icon, .. } | BrowserOverlayEntryData::Zoom { icon, .. } => !icon.is_empty(),
            _ => false,
        });
        let footer_start = m.footer_start.unwrap_or(m.items.len());
        let mut list = div()
            .id("browser-overlay-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col();
        for ix in 0..footer_start.min(m.items.len()) {
            list = list.child(self.render_menu_entry(th, &m, ix, icon_gutter, cx));
        }
        let mut card = div()
            .id("browser-overlay-menu-card")
            .w_full()
            .max_h(px((vh - BROWSER_OVERLAY_GUTTER * 2.0).max(120.0)))
            .rounded(px(10.))
            .bg(th.bg)
            .border(px(1.))
            .border_color(th.line)
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.18),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(-6.0),
                inset: false,
            }])
            .flex()
            .flex_col()
            .p(px(4.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev, _w, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(list);
        if m.footer_start.is_some() {
            let mut footer = div().flex_none().flex().flex_col();
            for ix in footer_start..m.items.len() {
                footer = footer.child(self.render_menu_entry(th, &m, ix, icon_gutter, cx));
            }
            card = card.child(
                div()
                    .border_t(px(1.))
                    .border_color(th.line)
                    .child(footer),
            );
        }
        div()
            .id("browser-overlay-menu-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                this.overlay_on_key(ev, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev, _w, cx| {
                    browser_overlay_send(BrowserOverlayActionMsg::Dismiss {
                        reason: "dismiss".to_string(),
                        value: None,
                    });
                    let _ = cx;
                }),
            )
            .size_full()
            .p(px(BROWSER_OVERLAY_GUTTER))
            .flex()
            .flex_col()
            .items_start()
            .child(card)
            .into_any_element()
    }

    fn render_annotation_details(
        &mut self,
        th: Theme,
        cap: BrowserCaptureData,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let loc = browser_overlay_theme().1;
        let lbl = |k: &str| t(loc, k).to_string();
        let mut root = div().flex().flex_col().gap(px(2.)).min_w_0();
        let copy_btn = |root: gpui_kit::Div, bid: String, value: String, cx: &mut Context<Self>| {
            let v = value.clone();
            let copied = lbl("browserReference.details.copied");
            root.child(
                div()
                    .id(bid)
                    .px(px(4.))
                    .cursor_pointer()
                    .rounded(px(4.))
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .hover(|h| h.bg(th.hover))
                    .child("⧉")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(ClipboardItem::new_string(v.clone()));
                            this.ann_feedback = copied.clone();
                            cx.notify();
                        }),
                    ),
            )
        };
        let prop_row = |key: &str, value: &str| {
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .py(px(2.))
                .child(
                    div()
                        .w(px(72.))
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(key.to_string()),
                )
                .child(div().flex_1().min_w_0().text_size(px(11.)).text_color(th.text).child(value.to_string()))
        };
        if let Some(idv) = cap.attr("id") {
            if !idv.is_empty() {
                root = root.child(prop_row("ID", idv));
            }
        }
        let classes: Vec<&str> = cap
            .attr("class")
            .map(|c| c.split_whitespace().collect())
            .unwrap_or_default();
        if !classes.is_empty() {
            let mut class_box = div().flex().flex_col().gap(px(4.)).py(px(2.));
            class_box = class_box.child(div().text_size(px(11.)).text_color(th.muted).child(lbl("browserReference.details.classes")));
            let group_label = |name: &str| -> String {
                let mut segs: Vec<&str> = name.split(':').collect();
                segs.pop();
                if segs.iter().any(|s| ["sm", "md", "lg", "xl", "2xl"].contains(s)) {
                    lbl("browserReference.details.responsive")
                } else if segs.iter().any(|s| ["dark", "light"].contains(s)) {
                    lbl("browserReference.details.theme")
                } else if segs
                    .iter()
                    .any(|s| ["hover", "focus", "focus-visible", "active", "disabled", "group-hover", "peer-checked"].contains(s))
                {
                    lbl("browserReference.details.interaction")
                } else {
                    lbl("browserReference.details.base")
                }
            };
            let pill_for = |class_box: gpui_kit::Div, name: &str, seq: usize, cx: &mut Context<Self>| {
                let mut pill = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.))
                    .px(px(4.))
                    .rounded(px(4.))
                    .bg(th.sunken)
                    .border(px(1.))
                    .border_color(th.line)
                    .text_size(px(11.))
                    .text_color(th.text)
                    .child(name.to_string());
                pill = copy_btn(pill, format!("ann-class-copy-{seq}"), name.to_string(), cx);
                if !read_only {
                    let cls = name.to_string();
                    pill = pill.child(
                        div()
                            .id(format!("ann-class-insert-{seq}"))
                            .px(px(4.))
                            .cursor_pointer()
                            .rounded(px(4.))
                            .text_color(th.muted)
                            .hover(|h| h.bg(th.hover))
                            .child("+")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, w, cx| {
                                    cx.stop_propagation();
                                    if let Some(ent) = this.prompt_input.clone() {
                                        let cur = ent.read(cx).value().to_string();
                                        let next = format!("{cur}{cls}");
                                        ent.update(cx, |state, cx| {
                                            state.set_value(&next, w, cx);
                                        });
                                    }
                                }),
                            ),
                    );
                }
                class_box.child(pill)
            };
            if self.ann_classes_expanded {
                let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
                for name in &classes {
                    let gl = group_label(name);
                    match groups.iter_mut().find(|(l, _)| *l == gl) {
                        Some((_, vals)) => vals.push(name),
                        None => groups.push((gl, vec![name])),
                    }
                }
                let multi = groups.len() > 1;
                let mut seq = 0usize;
                for (gl, vals) in &groups {
                    if multi {
                        class_box = class_box.child(
                            div()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(gl.clone()),
                        );
                    }
                    let mut row = div().flex().flex_row().flex_wrap().gap(px(4.));
                    for name in vals {
                        row = pill_for(row, name, seq, cx);
                        seq += 1;
                    }
                    class_box = class_box.child(row);
                }
            } else {
                let mut row = div().flex().flex_row().flex_wrap().gap(px(4.));
                for (seq, name) in classes.iter().take(6).enumerate() {
                    row = pill_for(row, name, seq, cx);
                }
                class_box = class_box.child(row);
            }
            if classes.len() > 6 {
                let more_label = if self.ann_classes_expanded {
                    lbl("browserReference.details.less")
                } else {
                    format!(
                        "{} {} {}",
                        lbl("browserReference.details.more"),
                        classes.len() - 6,
                        lbl("browserReference.details.items")
                    )
                };
                class_box = class_box.child(
                    div()
                        .id("ann-classes-more")
                        .cursor_pointer()
                        .py(px(2.))
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(more_label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                cx.stop_propagation();
                                this.ann_classes_expanded = !this.ann_classes_expanded;
                                cx.notify();
                            }),
                        ),
                );
            }
            root = root.child(class_box);
        }
        let section = |root: gpui_kit::Div,
                           key: &'static str,
                           title: String,
                           detail: String,
                           cx: &mut Context<Self>| {
            let open = self.ann_open.contains(key);
            let detail_opt = (!detail.is_empty()).then_some(detail.as_str());
            let head = crate::apps::desktop::src::renderer::components::browser_overlay::AnnotationSection::annotation_section_header_el(
                th,
                &title,
                detail_opt,
                open,
            )
            .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        cx.stop_propagation();
                        if this.ann_open.contains(key) {
                            this.ann_open.remove(key);
                        } else {
                            this.ann_open.insert(key.to_string());
                        }
                        cx.notify();
                    }),
                );
            (root.child(head), open)
        };
        let rounded = |v: f64| -> String {
            let r = (v * 100.0).round() / 100.0;
            if r == r.trunc() && r.abs() < 1e15 {
                format!("{}", r as i64)
            } else {
                format!("{r}")
            }
        };
        {
            let (root2, open) = section(
                root,
                "geometry",
                lbl("browserReference.details.geometry"),
                String::new(),
                cx,
            );
            root = root2;
            if open {
                let mut sec = div().flex().flex_col().pb(px(6.));
                for (k, v) in [
                    ("Selector", cap.selector.as_deref()),
                    ("XPath", cap.xpath.as_deref()),
                ] {
                    if let Some(v) = v {
                        if !v.is_empty() {
                            let mut r = prop_row(k, v);
                            r = copy_btn(r, format!("ann-copy-geo-{k}"), v.to_string(), cx);
                            sec = sec.child(r);
                        }
                    }
                }
                let size_text = format!(
                    "{} {} px · {} {} px",
                    lbl("browserReference.details.width"),
                    rounded(cap.bounds.2),
                    lbl("browserReference.details.height"),
                    rounded(cap.bounds.3)
                );
                sec = sec.child(prop_row(&lbl("browserReference.details.size"), &size_text));
                let pos_text = format!("X {} · Y {}", rounded(cap.bounds.0), rounded(cap.bounds.1));
                sec = sec.child(prop_row(&lbl("browserReference.details.position"), &pos_text));
                root = root.child(sec);
            }
        }
        if !cap.is_region {
            let mut semantics: Vec<(String, String)> = Vec::new();
            if let Some(v) = &cap.role {
                if !v.is_empty() {
                    semantics.push(("role".to_string(), v.clone()));
                }
            }
            if let Some(v) = &cap.accessible_name {
                if !v.is_empty() {
                    semantics.push(("name".to_string(), v.clone()));
                }
            }
            if let Some(v) = &cap.text {
                if !v.is_empty() {
                    semantics.push(("text".to_string(), v.clone()));
                }
            }
            for (k, v) in &cap.attributes {
                if k == "id" || k == "class" || k.starts_with("data-") {
                    continue;
                }
                let val = if k == "disabled" || k == "readonly" {
                    "true".to_string()
                } else {
                    v.clone()
                };
                if !val.is_empty() {
                    semantics.push((k.clone(), val));
                }
            }
            if !semantics.is_empty() {
                let (root2, open) = section(
                    root,
                    "semantics",
                    lbl("browserReference.details.semantics"),
                    String::new(),
                    cx,
                );
                root = root2;
                if open {
                    let mut sec = div().flex().flex_col().pb(px(6.));
                    for (k, v) in &semantics {
                        sec = sec.child(prop_row(k, v));
                    }
                    root = root.child(sec);
                }
            }
            let data_rows: Vec<&(String, String)> = cap
                .attributes
                .iter()
                .filter(|(k, _)| k.starts_with("data-"))
                .collect();
            if !data_rows.is_empty() {
                let detail = format!(
                    "{} {}",
                    data_rows.len(),
                    if data_rows.len() == 1 {
                        lbl("browserReference.details.item")
                    } else {
                        lbl("browserReference.details.items")
                    }
                );
                let (root2, open) = section(
                    root,
                    "data",
                    lbl("browserReference.details.data"),
                    detail,
                    cx,
                );
                root = root2;
                if open {
                    let mut sec = div().flex().flex_col().pb(px(6.));
                    for (ix, (k, v)) in data_rows.iter().enumerate() {
                        let mut r = prop_row(k, v);
                        r = copy_btn(r, format!("ann-copy-data-{ix}"), (*v).clone(), cx);
                        sec = sec.child(r);
                    }
                    root = root.child(sec);
                }
            }
            if cap.attributes_truncated {
                root = root.child(
                    div()
                        .py(px(4.))
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(lbl("browserReference.details.truncated")),
                );
            }
        }
        let rel = {
            let secs = ((browser_now_ms() - cap.captured_ms) / 1000).max(0);
            let (val, unit_en, unit_zh) = if secs < 60 {
                (secs, "second", "秒")
            } else if secs < 3600 {
                (secs / 60, "minute", "分钟")
            } else if secs < 86400 {
                (secs / 3600, "hour", "小时")
            } else {
                (secs / 86400, "day", "天")
            };
            match loc {
                Locale::Zh => {
                    if secs == 0 {
                        "刚刚".to_string()
                    } else {
                        format!("{val} {unit_zh}前")
                    }
                }
                Locale::En => {
                    if secs == 0 {
                        "just now".to_string()
                    } else if val == 1 {
                        format!("1 {unit_en} ago")
                    } else {
                        format!("{val} {unit_en}s ago")
                    }
                }
            }
        };
        {
            let (root2, open) = section(
                root,
                "source",
                lbl("browserReference.details.source"),
                rel,
                cx,
            );
            root = root2;
            if open {
                let mut sec = div().flex().flex_col().pb(px(6.));
                sec = sec.child(prop_row(&lbl("browserReference.details.pageTitle"), &cap.page_title));
                sec = sec.child(prop_row(&lbl("browserReference.details.url"), &cap.page_url));
                sec = sec.child(prop_row(
                    &lbl("browserReference.details.capturedAt"),
                    &browser_format_abs_ms(cap.captured_ms),
                ));
                let vp_text = format!(
                    "{} {} px · {} {} px · {} {}% · {} {}",
                    lbl("browserReference.details.width"),
                    rounded(cap.viewport.0),
                    lbl("browserReference.details.height"),
                    rounded(cap.viewport.1),
                    lbl("browserReference.details.zoom"),
                    rounded(cap.viewport.4 * 100.0),
                    lbl("browserReference.details.pixelRatio"),
                    rounded(cap.viewport.5)
                );
                sec = sec.child(prop_row(&lbl("browserReference.details.viewport"), &vp_text));
                root = root.child(sec);
            }
        }
        if !self.ann_feedback.is_empty() {
            root = root.child(
                div()
                    .py(px(2.))
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(self.ann_feedback.clone()),
            );
        }
        root.into_any_element()
    }

    fn render_dialog(&mut self, th: Theme, d: BrowserOverlayDialogData, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let (card_w, _card_h) = browser_overlay_dialog_estimate(&d, vw);
        let dialog_id = d.dialog_id.clone();
        let mut card = div()
            .id("browser-overlay-dialog-card")
            .w(px(card_w))
            .max_h(px((vh - BROWSER_OVERLAY_GUTTER * 2.0).max(160.0)))
            .rounded(px(12.))
            .bg(th.bg)
            .border(px(1.))
            .border_color(if d.agent.is_some() { th.accent } else { th.line })
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.25),
                offset: point(px(0.0), px(12.0)),
                blur_radius: px(32.0),
                spread_radius: px(-8.0),
                inset: false,
            }])
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev, _w, cx| {
                    cx.stop_propagation();
                    let _ = cx;
                }),
            );
        let mut head = div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(12.))
            .px(px(22.))
            .pt(px(18.))
            .pb(px(10.));
        head = head.child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(15.))
                .text_color(th.text)
                .child(d.title.clone()),
        );
        if d.dismissible {
            let did = dialog_id.clone();
            let loading = d.loading;
            head = head.child(
                div()
                    .id("browser-overlay-dialog-close")
                    .w(px(28.))
                    .h(px(28.))
                    .flex_none()
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!loading, |x| x.cursor_pointer().hover(|h| h.bg(th.hover)))
                    .when(loading, |x| x.opacity(0.4))
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child("✕")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            if !loading {
                                this.overlay_send_dialog_action("cancel", cx);
                            }
                        }),
                    ),
            );
        }
        card = card.child(head);
        if let Some(agent) = &d.agent {
            let badge_text = if agent.chosen {
                agent.label.clone()
            } else {
                agent.label.clone()
            };
            card = card.child(
                div()
                    .px(px(22.))
                    .pb(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(10.))
                                    .border(px(1.))
                                    .border_color(th.accent)
                                    .text_size(px(11.))
                                    .text_color(th.accent)
                                    .child(format!("🤖 {badge_text}")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(agent.hint.clone()),
                    ),
            );
        }
        let mut body = div()
            .id("browser-overlay-dialog-body")
            .px(px(22.))
            .pb(px(6.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .overflow_y_scroll();
        if !d.message.is_empty() {
            body = body.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(d.message.clone()),
            );
        }
        if !d.files.is_empty() {
            let mut files = div()
                .id("browser-overlay-dialog-files")
                .max_h(px(140.))
                .overflow_y_scroll()
                .border(px(1.))
                .border_color(th.line)
                .rounded(px(8.))
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(2.));
            for path in &d.files {
                files = files.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(path.clone()),
                );
            }
            body = body.child(files);
        }
        if let Some(ann) = &d.annotation {
            let ann = ann.clone();
            let ann_read_only = d.input.as_ref().map(|i| i.read_only).unwrap_or(false);
            let details_el = self.render_annotation_details(th, ann, ann_read_only, cx);
            let scroll_state = crate::apps::desktop::src::renderer::components::browser_overlay::AnnotationScroll::AnnotationScrollState::default();
            body = body.child(
                crate::apps::desktop::src::renderer::components::browser_overlay::AnnotationScroll::annotation_scroll_el(
                    &scroll_state,
                    details_el,
                ),
            );
        }
        if let Some(input) = &d.input {
            if input.read_only {
                body = body.child(
                    div()
                        .border(px(1.))
                        .border_color(th.line)
                        .rounded(px(6.))
                        .px(px(8.))
                        .py(px(6.))
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(input.value.clone()),
                );
            } else if let Some(entity) = &self.prompt_input {
                if !input.single_line {
                    if !input.label.is_empty() {
                        body = body.child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(input.label.clone()),
                        );
                    }
                    body = body.child(
                        div()
                            .border(px(1.))
                            .border_color(th.line_strong)
                            .rounded(px(6.))
                            .px(px(8.))
                            .py(px(4.))
                            .child(
                                Textarea::new(entity)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    );
                } else {
                    body = body.child(
                        div()
                            .border(px(1.))
                            .border_color(th.line_strong)
                            .rounded(px(6.))
                            .px(px(8.))
                            .child(
                                Textarea::new(entity)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    );
                }
            }
        }
        if let Some((label, checked, disabled)) = &d.checkbox {
            let dis = *disabled || d.loading;
            let on = self.prompt_checked;
            let _ = checked;
            body = body.child(
                div()
                    .id("browser-overlay-dialog-checkbox")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .when(!dis, |x| x.cursor_pointer())
                    .when(dis, |x| x.opacity(0.5))
                    .child(
                        div()
                            .text_size(px(15.))
                            .text_color(th.accent)
                            .child(if on { "☑" } else { "☐" }),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(label.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            if !dis {
                                this.prompt_checked = !this.prompt_checked;
                                cx.notify();
                            }
                        }),
                    ),
            );
        }
        card = card.child(body);
        let mut foot = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .gap(px(10.))
            .px(px(22.))
            .py(px(14.));
        if let Some((label, disabled)) = &d.auxiliary {
            let did = dialog_id.clone();
            let dis = *disabled || d.loading;
            foot = foot.child(
                div()
                    .id("browser-overlay-dialog-aux")
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .when(!dis, |x| x.cursor_pointer().hover(|h| h.bg(th.hover)))
                    .when(dis, |x| x.opacity(0.45))
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(label.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            if !dis {
                                this.overlay_send_dialog_action("auxiliary", cx);
                            }
                            let _ = did;
                        }),
                    ),
            );
        }
        if !d.single_action {
            let dis = d.loading;
            foot = foot.child(
                div()
                    .id("browser-overlay-dialog-cancel")
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.bg)
                    .when(!dis, |x| x.cursor_pointer().hover(|h| h.bg(th.hover)))
                    .when(dis, |x| x.opacity(0.45))
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child(d.cancel_label.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            if !dis {
                                this.overlay_send_dialog_action("cancel", cx);
                            }
                        }),
                    ),
            );
        }
        {
            let dis = d.loading;
            let confirm_bg = if d.variant_primary { th.accent } else { th.danger };
            foot = foot.child(
                div()
                    .id("browser-overlay-dialog-confirm")
                    .px(px(14.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(confirm_bg)
                    .when(!dis, |x| x.cursor_pointer())
                    .when(dis, |x| x.opacity(0.6))
                    .text_size(px(13.))
                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                    .child(d.confirm_label.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            if !dis {
                                this.overlay_send_dialog_action("confirm", cx);
                            }
                        }),
                    ),
            );
        }
        card = card.child(foot);
        div()
            .id("browser-overlay-dialog-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                this.overlay_on_key(ev, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    let dismissible = matches!(
                        browser_overlay_current(),
                        Some((_, BrowserOverlayConfigData::Dialog(ref dd))) if dd.dismissible
                    );
                    if dismissible {
                        browser_overlay_send(BrowserOverlayActionMsg::Dismiss {
                            reason: "dismiss".to_string(),
                            value: this.overlay_prompt_value(cx),
                        });
                    }
                    cx.notify();
                }),
            )
            .size_full()
            .p(px(BROWSER_OVERLAY_GUTTER))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(hsla(0.0, 0.0, 0.0, 0.28))
            .child(card)
            .into_any_element()
    }
}

impl Render for BrowserOverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (scheme, _) = browser_overlay_theme();
        let th = theme_for_scheme(&scheme);
        let Some((_, cfg)) = browser_overlay_current() else {
            return div().into_any_element();
        };
        if !self.focused_once {
            self.focused_once = true;
            let focus_prompt = matches!(&cfg, BrowserOverlayConfigData::Dialog(d) if d.input.is_some() && !d.preserve_focus);
            if focus_prompt {
                if let Some(entity) = &self.prompt_input {
                    let handle = entity.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                } else {
                    let handle = self.focus_handle.clone();
                    window.focus(&handle, cx);
                }
            } else {
                let handle = self.focus_handle.clone();
                window.focus(&handle, cx);
            }
        }
        let menu_data = browser_overlay_menu_of(&cfg);
        match cfg {
            BrowserOverlayConfigData::Menu { .. } => {
                self.render_menu(th, menu_data.unwrap(), window, cx)
            }
            BrowserOverlayConfigData::Dialog(d) => self.render_dialog(th, d, window, cx),
        }
    }
}

