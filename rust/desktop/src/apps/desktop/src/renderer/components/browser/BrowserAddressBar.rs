//! Browser address bar with history suggestion menu.
//! Port of `apps/desktop/src/renderer/components/browser/BrowserAddressBar.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::renderer::lib::browserAddressSuggestions::{
    browserSuggestionDisplayDifference, browserSuggestionVisibleChars,
    clipBrowserSuggestionDisplay, distinguishBrowserSuggestionUrls,
    groupBrowserHistorySuggestions, matchBrowserHistorySuggestions, BrowserAddressSuggestion,
    BrowserSuggestionClip,
};
use crate::apps::desktop::src::renderer::lib::browserMenuNavigation::next_browser_menu_index;
use crate::apps::desktop::src::renderer::lib::browserTextHighlight::{
    browserQueryTerms, findBrowserCommonRange, findBrowserTextMatches, foldBrowserText,
    splitBrowserTextHighlights, BrowserTextRange, BrowserTextSegment,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserAddressBar.vue";
pub const TS_LINES: usize = 293;

pub const TS_FUNCTIONS: &[&str] = &["queryFragmentRanges", "emphasisRanges", "boundedQueryTerms"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const BROWSER_ADDRESS_MENU_WIDTH: f64 = 360.0;
pub const BROWSER_SUGGESTION_LIMIT: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub modelValue: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserAddressSuggestionItem {
    pub id: String,
    pub url: String,
    pub title: String,
    pub description: String,
    pub favicon: Option<String>,
    pub label_segments: Vec<BrowserTextSegment>,
    pub description_segments: Vec<BrowserTextSegment>,
}

pub fn bounded_query_terms(query: &str) -> String {
    browserQueryTerms(&foldBrowserText(query))
        .join(" ")
        .chars()
        .take(1024)
        .collect()
}

fn query_fragment_ranges(source: &str, clip: &BrowserSuggestionClip, terms: &str) -> Vec<BrowserTextRange> {
    if clip.display == source || clip.elisions.is_empty() {
        return Vec::new();
    }
    let display_units: Vec<u16> = clip.display.encode_utf16().collect();
    let mut ranges = Vec::new();
    let mut cursor = 0usize;
    let mut boundaries = clip.elisions.clone();
    boundaries.push(display_units.len());
    for boundary in boundaries {
        if boundary > display_units.len() || boundary < cursor {
            continue;
        }
        let fragment = String::from_utf16_lossy(&display_units[cursor..boundary]);
        if let Some(range) = findBrowserCommonRange(&fragment, terms) {
            if range.end.saturating_sub(range.start) >= 8 {
                ranges.push(BrowserTextRange {
                    start: cursor + range.start,
                    end: cursor + range.end,
                });
            }
        }
        cursor = boundary.saturating_add(1);
    }
    ranges
}

fn emphasis_ranges(source: &str, clip: &BrowserSuggestionClip, terms: &str) -> Vec<BrowserTextRange> {
    let mut sorted = findBrowserTextMatches(&clip.display, terms);
    sorted.extend(query_fragment_ranges(source, clip, terms));
    sorted.sort_by_key(|range| range.start);
    let mut merged: Vec<BrowserTextRange> = Vec::new();
    for range in sorted {
        if let Some(last) = merged.last_mut() {
            if range.start <= last.end {
                last.end = last.end.max(range.end);
                continue;
            }
        }
        merged.push(BrowserTextRange {
            start: range.start,
            end: range.end,
        });
    }
    merged.truncate(64);
    merged
}

pub fn browser_address_suggestion_items(
    history: &[Value],
    query: &str,
    width: f64,
) -> Vec<BrowserAddressSuggestionItem> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let groups = groupBrowserHistorySuggestions(history);
    let suggestions: Vec<BrowserAddressSuggestion> =
        matchBrowserHistorySuggestions(&groups, query, BROWSER_SUGGESTION_LIMIT);
    if suggestions.is_empty() {
        return Vec::new();
    }
    let visible = browserSuggestionVisibleChars(width);
    let terms = bounded_query_terms(query);
    let urls: Vec<String> = suggestions.iter().map(|s| s.url.clone()).collect();
    let descriptions = distinguishBrowserSuggestionUrls(&urls, visible, &terms);
    suggestions
        .into_iter()
        .enumerate()
        .map(|(index, suggestion)| {
            let title = suggestion
                .title
                .clone()
                .filter(|title| !title.is_empty())
                .or_else(|| {
                    suggestion
                        .entry
                        .get("title")
                        .and_then(Value::as_str)
                        .filter(|title| !title.is_empty())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| suggestion.url.clone());
            let label_clip = clipBrowserSuggestionDisplay(&title, visible.min(256.0), &terms, None, None);
            let description_source = descriptions
                .get(index)
                .cloned()
                .unwrap_or_else(|| suggestion.url.clone());
            let description_clip = clipBrowserSuggestionDisplay(
                &description_source,
                visible.min(1024.0),
                &terms,
                browserSuggestionDisplayDifference(&descriptions, index),
                Some(1024),
            );
            let label_ranges = emphasis_ranges(&title, &label_clip, &terms);
            let description_ranges = emphasis_ranges(&description_source, &description_clip, &terms);
            let favicon = suggestion
                .entry
                .get("favicon")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            BrowserAddressSuggestionItem {
                id: format!("history-{index}"),
                url: suggestion.url.clone(),
                title,
                description: description_clip.display.clone(),
                favicon,
                label_segments: splitBrowserTextHighlights(&label_clip.display, Some(&label_ranges)),
                description_segments: splitBrowserTextHighlights(
                    &description_clip.display,
                    Some(&description_ranges),
                ),
            }
        })
        .collect()
}

impl Desktop {
    pub fn browser_address_history(&self) -> Vec<Value> {
        self.settings_data
            .get("browser")
            .and_then(|data| data.get("records"))
            .and_then(|records| records.get("history"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub fn browser_address_suggestions(&self, query: &str) -> Vec<BrowserAddressSuggestionItem> {
        let history = self.browser_address_history();
        browser_address_suggestion_items(&history, query, BROWSER_ADDRESS_MENU_WIDTH)
    }

    pub fn browser_address_selected(&self) -> i64 {
        self.browser_address_selected
    }

    pub fn browser_navigate_address(&mut self, raw: &str, cx: &mut Context<Self>) {
        let Some(id) = self.browser_tabs.get(self.browser_active_tab).map(|tab| tab.id.clone()) else { return; };
        if let Err(error) = self.browser_navigate_native_url(&id, raw, cx) { self.browser_error = Some(error); }
        cx.notify();
    }

    pub fn browser_address_submit(&mut self, cx: &mut Context<Self>) {
        let query = self.browser_input.read(cx).value().to_string();
        let selected = self.browser_address_selected;
        let suggestions = self.browser_address_suggestions(&query);
        let target = if selected >= 0 && (selected as usize) < suggestions.len() {
            suggestions[selected as usize].url.clone()
        } else {
            query.trim().to_string()
        };
        self.browser_address_selected = -1;
        if target.is_empty() {
            return;
        }
        self.browser_navigate_address(&target, cx);
    }

    pub fn browser_address_navigate_selection(&mut self, step: i64, cx: &mut Context<Self>) -> bool {
        let query = self.browser_input.read(cx).value().to_string();
        let suggestions = self.browser_address_suggestions(&query);
        if suggestions.is_empty() {
            return false;
        }
        self.browser_address_selected = next_browser_menu_index(
            self.browser_address_selected,
            suggestions.len() as i64,
            step,
        );
        cx.notify();
        true
    }

    pub fn browser_address_escape(&mut self, cx: &mut Context<Self>) {
        self.browser_address_selected = -1;
        self.browser_input_pending_value = Some(self.browser_url.clone());
        cx.notify();
    }

    pub fn browser_address_choose(&mut self, url: &str, cx: &mut Context<Self>) {
        self.browser_address_selected = -1;
        self.browser_navigate_address(url, cx);
    }

    pub fn browser_address_suggestion_el(
        &mut self,
        th: Theme,
        cx: &mut Context<Self>,
        width: f32,
    ) -> Option<AnyElement> {
        let query = self.browser_input.read(cx).value().to_string();
        let suggestions = self.browser_address_suggestions(&query);
        if suggestions.is_empty() {
            return None;
        }
        let selected = self.browser_address_selected;
        let mut menu = div()
            .id("browser-address-suggestions")
            .mx(px(8.))
            .rounded(px(12.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .flex()
            .flex_col()
            .py(px(4.))
            .w(px(width.max(180.)));
        for (index, item) in suggestions.into_iter().enumerate() {
            let is_selected = selected == index as i64;
            let title = render_highlight_segments(&item.label_segments, th, 12.0);
            let description = render_highlight_segments(&item.description_segments, th, 11.0);
            let url = item.url.clone();
            let mut row = div()
                .id(("browser-address-suggestion", index))
                .px(px(10.))
                .py(px(5.))
                .cursor_pointer()
                .when(is_selected, |d| d.bg(th.accent_soft))
                .when(!is_selected, |d| d.hover(|h| h.bg(th.hover)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _window, cx| {
                        cx.stop_propagation();
                        this.browser_address_choose(&url, cx);
                    }),
                );
            if let Some(favicon) = item.favicon {
                row = row.child(
                    div()
                        .w(px(14.))
                        .h(px(14.))
                        .mr(px(4.))
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(if favicon.starts_with("data:image/") { "▣" } else { "↗" }),
                );
            }
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().flex().flex_row().items_center().truncate().child(title))
                    .child(div().flex().flex_row().items_center().truncate().child(description)),
            );
            menu = menu.child(row);
        }
        Some(menu.into_any_element())
    }
}

fn render_highlight_segments(segments: &[BrowserTextSegment], th: Theme, size: f32) -> AnyElement {
    let mut row = div().flex().flex_row().items_center().min_w_0().text_size(px(size));
    for segment in segments {
        row = row.child(
            div()
                .when(segment.r#match, |d| d.text_color(th.text).font_weight(FontWeight::MEDIUM))
                .when(!segment.r#match, |d| d.text_color(th.muted))
                .child(segment.text.clone()),
        );
    }
    row.into_any_element()
}

pub trait BrowserAddressBarHost {
    fn fetch_history(&mut self) -> Option<Vec<Value>>;
    fn show_overlay_menu(&mut self, width: f64);
    fn refresh_overlay_menu(&mut self);
    fn close_overlay_menu(&mut self);
    fn overlay_menu_open(&self) -> bool;
    fn overlay_menu_closing(&self) -> bool;
    fn emit_model_value(&mut self, value: &str);
    fn emit_navigate(&mut self);
    fn emit_focus(&mut self);
    fn emit_blur(&mut self);
    fn select_input(&mut self);
    fn focus_input(&mut self);
    fn root_width(&self) -> f64;
}

#[derive(Default)]
pub struct DesktopBrowserAddressBarHost {
    pub history: Vec<Value>,
    pub value: String,
    pub menu_open: bool,
    pub menu_closing: bool,
    pub width: f64,
    pub focused: bool,
    pub selected: bool,
    pub navigates: u64,
}

impl BrowserAddressBarHost for DesktopBrowserAddressBarHost {
    fn fetch_history(&mut self) -> Option<Vec<Value>> { Some(self.history.clone()) }
    fn show_overlay_menu(&mut self, width: f64) { self.width = width; self.menu_open = true; self.menu_closing = false; }
    fn refresh_overlay_menu(&mut self) {}
    fn close_overlay_menu(&mut self) { self.menu_open = false; self.menu_closing = true; }
    fn overlay_menu_open(&self) -> bool { self.menu_open }
    fn overlay_menu_closing(&self) -> bool { self.menu_closing }
    fn emit_model_value(&mut self, value: &str) { self.value = value.to_string(); }
    fn emit_navigate(&mut self) { self.navigates += 1; }
    fn emit_focus(&mut self) { self.focused = true; }
    fn emit_blur(&mut self) { self.focused = false; }
    fn select_input(&mut self) { self.selected = true; }
    fn focus_input(&mut self) { self.focused = true; }
    fn root_width(&self) -> f64 { self.width }
}

#[derive(Clone, Debug, Default)]
pub struct BrowserAddressBarState {
    pub focused: bool,
    pub pointer_focus: bool,
    pub pending_arrow_steps: Vec<i64>,
    pub history: Option<Vec<Value>>,
    pub suggestions: Vec<BrowserAddressSuggestionItem>,
    pub suggestion_query: String,
    pub selected: i64,
    pub menu_width: f64,
    pub disposed: bool,
    pub request_serial: u64,
    pub next_suggestion_id: u64,
}

impl BrowserAddressBarState {
    pub fn suggestion_id(&mut self, url: &str) -> String {
        if let Some(existing) = self.suggestions.iter().find(|s| s.url == url) {
            return existing.id.clone();
        }
        let id = format!("history-{}", self.next_suggestion_id);
        self.next_suggestion_id += 1;
        id
    }

    pub fn resize_suggestions(&mut self, host: &mut dyn BrowserAddressBarHost) {
        self.menu_width = host.root_width().round().max(180.0);
        host.show_overlay_menu(self.menu_width);
    }

    pub fn show_suggestions(&mut self, host: &mut dyn BrowserAddressBarHost, value: &str) {
        if !self.focused {
            return;
        }
        let Some(ref history) = self.history else {
            return;
        };
        let width = if self.menu_width > 0.0 { self.menu_width } else { BROWSER_ADDRESS_MENU_WIDTH };
        self.suggestion_query = value.trim().to_string();
        self.suggestions = browser_address_suggestion_items(history, &self.suggestion_query, width);
        self.selected = -1;
        if self.suggestions.is_empty() {
            host.close_overlay_menu();
            return;
        }
        if host.overlay_menu_open() && !host.overlay_menu_closing() {
            host.refresh_overlay_menu();
        } else {
            self.resize_suggestions(host);
        }
    }

    pub fn load_history(&mut self, host: &mut dyn BrowserAddressBarHost) -> bool {
        let Some(data) = host.fetch_history() else {
            return false;
        };
        if self.disposed {
            return false;
        }
        self.history = Some(data);
        true
    }

    pub fn request_suggestions(&mut self, host: &mut dyn BrowserAddressBarHost, model_value: &str) {
        self.request_serial += 1;
        let serial = self.request_serial;
        let loaded = self.load_history(host);
        if !loaded || self.disposed || !self.focused {
            if serial == self.request_serial {
                self.pending_arrow_steps.clear();
            }
            return;
        }
        self.show_suggestions(host, model_value);
        if !self.pending_arrow_steps.is_empty() && host.overlay_menu_open() {
            let steps = std::mem::take(&mut self.pending_arrow_steps);
            let len = self.suggestions.len() as i64;
            for step in steps {
                self.selected = next_browser_menu_index(self.selected, len, step);
            }
            host.refresh_overlay_menu();
        }
        self.pending_arrow_steps.clear();
    }

    pub fn update(&mut self, host: &mut dyn BrowserAddressBarHost, value: &str) {
        self.pending_arrow_steps.clear();
        host.emit_model_value(value);
        if self.history.is_none() {
            self.request_suggestions(host, value);
        } else {
            self.show_suggestions(host, value);
        }
    }

    pub fn navigate(&mut self, host: &mut dyn BrowserAddressBarHost, value: &str) {
        host.close_overlay_menu();
        self.selected = -1;
        self.pending_arrow_steps.clear();
        host.emit_model_value(value);
        host.emit_navigate();
    }

    pub fn on_mouse_down(
        &mut self,
        host: &mut dyn BrowserAddressBarHost,
        button: i32,
        ctrl_on_macos: bool,
        target_is_input: bool,
        model_value: &str,
    ) {
        if button != 0 || ctrl_on_macos {
            self.pending_arrow_steps.clear();
            host.close_overlay_menu();
            return;
        }
        if self.focused {
            if !target_is_input {
                return;
            }
            self.pending_arrow_steps.clear();
            if self.history.is_none() {
                self.request_suggestions(host, model_value);
            } else {
                self.show_suggestions(host, model_value);
            }
            return;
        }
        self.pointer_focus = true;
    }

    pub fn on_pointer_release(&mut self) {
        self.pointer_focus = false;
    }

    pub fn on_focus(&mut self, host: &mut dyn BrowserAddressBarHost, model_value: &str) {
        if self.focused {
            return;
        }
        self.focused = true;
        self.history = None;
        host.emit_focus();
        host.select_input();
        if self.pointer_focus {
            self.pointer_focus = false;
            self.request_suggestions(host, model_value);
        }
    }

    pub fn clear_focus(&mut self, host: &mut dyn BrowserAddressBarHost) {
        self.pointer_focus = false;
        self.pending_arrow_steps.clear();
        if !self.focused {
            return;
        }
        self.focused = false;
        host.emit_blur();
    }

    pub fn on_blur(&mut self, host: &mut dyn BrowserAddressBarHost, has_related_target: bool) {
        if !has_related_target && host.overlay_menu_open() {
            return;
        }
        if has_related_target {
            host.close_overlay_menu();
        }
        self.clear_focus(host);
    }

    pub fn on_keydown(
        &mut self,
        host: &mut dyn BrowserAddressBarHost,
        key: &str,
        is_composing: bool,
        model_value: &str,
        current_url: &str,
    ) -> bool {
        if is_composing {
            return false;
        }
        match key {
            "Enter" => {
                let target = if host.overlay_menu_open() && self.selected >= 0 {
                    self.suggestions
                        .get(self.selected as usize)
                        .map(|s| s.url.clone())
                        .unwrap_or_else(|| model_value.to_string())
                } else {
                    model_value.to_string()
                };
                self.navigate(host, &target);
                true
            }
            "Escape" => {
                host.close_overlay_menu();
                self.selected = -1;
                self.pending_arrow_steps.clear();
                host.emit_model_value(current_url);
                host.select_input();
                true
            }
            "ArrowDown" | "ArrowUp" => {
                let step = if key == "ArrowDown" { 1 } else { -1 };
                if self.history.is_none() {
                    self.pending_arrow_steps.push(step);
                    self.request_suggestions(host, model_value);
                    return true;
                }
                if !host.overlay_menu_open() || host.overlay_menu_closing() {
                    self.show_suggestions(host, model_value);
                }
                if self.suggestions.is_empty() {
                    return false;
                }
                self.selected = next_browser_menu_index(self.selected, self.suggestions.len() as i64, step);
                host.refresh_overlay_menu();
                true
            }
            _ => false,
        }
    }

    pub fn focus_programmatic(&mut self, host: &mut dyn BrowserAddressBarHost) {
        self.pointer_focus = false;
        self.selected = -1;
        self.pending_arrow_steps.clear();
        host.close_overlay_menu();
        host.focus_input();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> Vec<Value> {
        vec![
            json!({"url": "https://a.example/docs/one", "title": "Alpha Docs", "visitedAt": 4}),
            json!({"url": "https://b.example/page", "title": "Beta Page", "visitedAt": 3}),
            json!({"url": "https://b.example/other", "title": "Beta Other", "visitedAt": 2}),
            json!({"url": "https://c.example/", "title": "Gamma", "visitedAt": 1}),
        ]
    }

    #[core::prelude::v1::test]
    fn matches_history_and_clips_with_highlights() {
        let items = browser_address_suggestion_items(&history(), "docs", 360.0);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://a.example/docs/one");
        assert!(items[0].label_segments.iter().any(|s| s.r#match));
        assert!(browser_address_suggestion_items(&history(), "", 360.0).is_empty());
        assert!(browser_address_suggestion_items(&history(), "missing", 360.0).is_empty());
    }

    #[core::prelude::v1::test]
    fn bounded_terms_fold_and_dedupe() {
        assert_eq!(bounded_query_terms(" ALPHA   docs alpha "), "alpha docs");
    }
}
