//! Browser download button and downloads bubble menu.
//! Port of `apps/desktop/src/renderer/components/browser/BrowserDownloadButton.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::renderer::lib::browser_downloads::{
    aggregate_browser_download_progress, browser_download_indicator, can_cancel_download,
    can_open_download, can_pause_download, can_resume_download, can_retry_download,
    download_bubble_status, download_progress, is_paused_download, is_download_in_progress,
    recent_browser_downloads, BrowserDownloadItem, BROWSER_DOWNLOAD_BUBBLE_LIMIT,
};
use crate::apps::desktop::src::shared::browser_overlay::{
    browser_overlay_item, BrowserOverlayActionButton, BrowserOverlayEntryData,
};
use crate::prelude::*;
use super::BrowserDeviceToolbar::browser_t;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserDownloadButton.vue";
pub const TS_LINES: usize = 224;

pub const TS_FUNCTIONS: &[&str] = &["rowActions", "row", "menuItems", "runAction"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SEE_ALL_DOWNLOAD_ITEMS: &str = "see-all";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub browserId: Value,
}

fn value_str<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
}

fn value_f64(value: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| {
        value
            .get(*key)
            .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok())))
    })
}

fn value_bool(value: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter().find_map(|key| value.get(*key).and_then(Value::as_bool))
}

pub fn browser_download_item_from_record(value: &Value) -> Option<BrowserDownloadItem> {
    let id = value_str(value, &["id"])?.to_string();
    let filename = value_str(value, &["filename", "name"]).unwrap_or("").to_string();
    let url = value_str(value, &["url"]).unwrap_or("").to_string();
    let state = value_str(value, &["state", "status"]).unwrap_or("completed").to_string();
    Some(BrowserDownloadItem {
        id,
        url,
        url_truncated: value_bool(value, &["urlTruncated", "url_truncated"]),
        filename,
        save_path: value_str(value, &["savePath", "path"]).map(str::to_string),
        path_truncated: value_bool(value, &["pathTruncated", "path_truncated"]),
        state,
        started_at: value_f64(value, &["startedAt", "started_at"]).unwrap_or(0.0),
        ended_at: value_f64(value, &["endedAt", "ended_at"]),
        received_bytes: value_f64(value, &["receivedBytes", "received_bytes"]).unwrap_or(0.0),
        total_bytes: value_f64(value, &["totalBytes", "total_bytes"]).unwrap_or(0.0),
        file_missing: value_bool(value, &["fileMissing", "file_missing"]),
        active: value_bool(value, &["active"]),
        resumable: value_bool(value, &["resumable"]),
        pausable: value_bool(value, &["pausable"]),
        retryable: value_bool(value, &["retryable"]),
        retry_mode: value_str(value, &["retryMode", "retry_mode"]).map(str::to_string),
        speed: value_f64(value, &["speed"]),
    })
}

pub fn browser_download_items_from_data(data: &Value) -> Vec<BrowserDownloadItem> {
    data.get("records")
        .and_then(|records| records.get("downloads"))
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(browser_download_item_from_record)
                .collect()
        })
        .unwrap_or_default()
}

fn translate_with(t: &dyn Fn(&str) -> String, key: &str, params: &[(&str, String)]) -> String {
    let mut text = t(key);
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

pub fn action_id(action: &str, id: &str) -> String {
    format!("{action}:{id}")
}

pub fn can_auto_open(
    active: bool,
    menu_open: bool,
    any_menu_open: bool,
    open_dialog_count: usize,
    visibility_hidden: bool,
    has_focus: bool,
) -> bool {
    active && !menu_open && !any_menu_open && open_dialog_count == 0 && !visibility_hidden && has_focus
}

pub fn clear_auto_close(auto_opened: &mut bool, auto_close_timer: &mut Option<u64>) {
    *auto_close_timer = None;
    *auto_opened = false;
}

pub fn row_actions(locale: Locale, entry: &BrowserDownloadItem) -> Vec<BrowserOverlayActionButton> {
    browser_download_row_actions(locale, entry)
}

pub fn row(locale: Locale, entry: &BrowserDownloadItem) -> BrowserOverlayEntryData {
    let tr = |key: &str, params: &[(&str, String)], _plural: Option<f64>| -> String {
        let mut text = browser_t(locale, key);
        for (name, value) in params {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    };
    let name: String = if !entry.filename.is_empty() {
        entry.filename.clone()
    } else if !entry.url.is_empty() {
        entry.url.clone()
    } else {
        entry.id.clone()
    };
    let name: String = name.chars().take(256).collect();
    let paused = is_paused_download(entry);
    let description: String = download_bubble_status(&tr, entry).chars().take(1024).collect();
    let actions = row_actions(locale, entry);
    let mut item = browser_overlay_item(&action_id("row", &entry.id), &name, "file");
    if let BrowserOverlayEntryData::Item {
        description: desc,
        tone,
        keep_open,
        progress,
        actions: item_actions,
        ..
    } = &mut item
    {
        *desc = Some(description);
        if entry.state == "interrupted" {
            *tone = Some("danger".to_string());
        }
        *keep_open = !can_open_download(entry);
        if entry.state == "progressing" {
            let label = format!(
                "{} {}",
                tr(
                    if paused {
                        "browser.downloads.paused"
                    } else {
                        "browser.downloads.progressing"
                    },
                    &[],
                    None
                ),
                name
            );
            *progress = Some((
                label.chars().take(256).collect(),
                download_progress(entry),
                paused,
            ));
        }
        *item_actions = actions;
    }
    item
}

pub fn browser_download_bubble_items(
    locale: Locale,
    items: &[BrowserDownloadItem],
    now: f64,
) -> Vec<BrowserOverlayEntryData> {
    let recent = recent_browser_downloads(items, &std::collections::HashMap::new(), now, None);
    let limit = BROWSER_DOWNLOAD_BUBBLE_LIMIT;
    let entries = &recent[..recent.len().min(limit)];
    let mut out = vec![BrowserOverlayEntryData::Section {
        id: "downloads-recent".to_string(),
        label: browser_t(locale, "browser.downloads.recent"),
    }];
    if entries.is_empty() {
        out.push(BrowserOverlayEntryData::Note {
            id: "downloads-empty".to_string(),
            label: browser_t(locale, "browser.downloads.empty"),
        });
    } else {
        for entry in entries {
            out.push(row(locale, entry));
        }
    }
    out.push(BrowserOverlayEntryData::Separator);
    out.push(browser_overlay_item(
        SEE_ALL_DOWNLOAD_ITEMS,
        &browser_t(locale, "browser.downloads.seeAll"),
        "list",
    ));
    out
}

pub fn browser_download_row_actions(locale: Locale, entry: &BrowserDownloadItem) -> Vec<BrowserOverlayActionButton> {
    let t = |key: &str| browser_t(locale, key);
    let mut out = Vec::new();
    let action = |kind: &str, label_key: &str, icon: &str, keep_open: bool| BrowserOverlayActionButton {
        id: action_id(kind, &entry.id),
        label: t(label_key).to_string(),
        icon: icon.to_string(),
        keep_open,
    };
    if can_pause_download(entry) {
        out.push(action("pause", "browser.downloads.pause", "pause", true));
    }
    if can_resume_download(entry) {
        out.push(action("resume", "browser.downloads.resume", "play", true));
    }
    if can_retry_download(entry) {
        out.push(action("retry", "browser.downloads.retry", "refresh", true));
    }
    if can_cancel_download(entry) {
        out.push(action("cancel", "browser.downloads.cancel", "close", true));
    }
    if can_open_download(entry) {
        out.push(action("show", "browser.downloads.showInFolder", "folder", false));
    }
    out
}

pub fn download_bubble_indicator(items: &[BrowserDownloadItem]) -> crate::apps::desktop::src::renderer::lib::browser_downloads::BrowserDownloadIndicator {
    browser_download_indicator(aggregate_browser_download_progress(items))
}

impl Desktop {
    pub fn browser_download_items(&self) -> Vec<BrowserDownloadItem> {
        native_download_items_value().iter().filter_map(browser_download_item_from_record).collect()
    }

    pub fn browser_download_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let visible = (self.panel_open && self.panel_page == PanelPage::Browser)
            .then(|| self.browser_tabs.get(self.browser_active_tab).map(|tab| tab.id.as_str())).flatten();
        native_download_set_visible(visible);
        native_download_set_controls(self.browser_tabs.iter().filter_map(|tab| tab.controlled.as_ref().map(|control| (tab.id.clone(), control.lease_id.clone()))).collect());
        let changed = native_download_poll();
        let notices = native_download_take_notices();
        let had_notices = !notices.is_empty();
        for notice in notices {
            if !notice.message.is_empty() { self.status = notice.message; }
            if notice.outcome == "moved" {
                if let (Some(id), Some(path)) = (notice.id.as_deref(), notice.path.as_deref()) {
                    for (_, record) in &mut self.browser_control.dialog_history {
                        if record.get("downloadId").and_then(Value::as_str) == Some(id) { record["files"] = json!([path]); }
                    }
                    for record in &mut self.browser_control.state.records {
                        if record.get("downloadId").and_then(Value::as_str) == Some(id) { record["files"] = json!([path]); }
                    }
                    self.status = t(self.locale(), "browser.controlMoveDone").to_string();
                    self.browser_control.dialog_version += 1;
                    self.browser_control.published_dialog_version = 0;
                    self.browser_control_publish_dialogs();
                }
                continue;
            }
            if notice.outcome.is_empty() || notice.outcome == "move-failed" { continue; }
            let now = browser_now_ms();
            let id = notice.id.clone().unwrap_or_else(|| format!("native-download-{now}"));
            let record = json!({ "id": format!("native-download:{id}"), "kind": "download", "origin": notice.origin,
                "message": notice.filename, "outcome": if notice.outcome == "interrupted" { "cancelled" } else { notice.outcome.as_str() },
                "answerer": "auto", "openedAt": now, "settledAt": now,
                "downloadId": notice.id, "files": notice.path.map(|path| vec![path]) });
            self.browser_control.dialog_history.retain(|(_, old)| old.get("id") != record.get("id"));
            self.browser_control.dialog_history.push((notice.tab_id, record));
            let excess = self.browser_control.dialog_history.len().saturating_sub(64);
            if excess > 0 { self.browser_control.dialog_history.drain(..excess); }
            self.browser_control.dialog_version += 1;
            self.browser_control.published_dialog_version = 0;
        }
        if changed {
            let rows = native_download_items_value();
            let data = self.settings_data.entry("browser".to_string()).or_insert_with(|| json!({}));
            if !data.is_object() { *data = json!({}); }
            if !data.get("records").is_some_and(Value::is_object) { data["records"] = json!({}); }
            data["records"]["downloads"] = Value::Array(rows);
            if let Some((_, cfg)) = browser_overlay_current() {
                if let Some(menu) = browser_overlay_menu_of(&cfg).filter(|menu| menu.menu_id.starts_with("browser.downloads.")) {
                    let refreshed = self.browser_download_menu_data(menu.anchor);
                    browser_overlay_set(browser_overlay_cfg_menu(refreshed), self.theme_scheme.clone(), self.locale());
                    self.browser_overlay_refresh_window(cx);
                }
            }
        }
        let find_changed = native_browser_find_changed();
        changed || had_notices || find_changed
    }

    pub fn browser_download_menu_data(
        &self,
        anchor: (f32, f32, f32, f32),
    ) -> BrowserOverlayMenuData {
        let tab_id = self
            .browser_tabs
            .get(self.browser_active_tab)
            .map(|t| t.id.clone())
            .unwrap_or_else(|| "none".to_string());
        let items = self.browser_download_items();
        let entries = browser_download_bubble_items(self.locale(), &items, browser_now_ms() as f64);
        let row_count = entries.iter().filter(|entry| matches!(entry, BrowserOverlayEntryData::Item { id, .. } if id.starts_with("row:"))).count();
        let footer_start = row_count.max(1) + 1;
        BrowserOverlayMenuData {
            menu_id: format!("browser.downloads.{tab_id}"),
            anchor,
            placement: "bottom-end".to_string(),
            offset: 4.0,
            width: 340.0,
            max_height: None,
            auto_width: false,
            preserve_focus: false,
            initial_focus_first: false,
            items: entries,
            footer_start: Some(footer_start),
            query: String::new(),
        }
    }

    pub fn browser_download_bubble_action(&mut self, item_id: &str, cx: &mut Context<Self>) -> bool {
        if item_id == SEE_ALL_DOWNLOAD_ITEMS {
            self.browser_section = "downloads".to_string();
            self.open_panel_page(PanelPage::Settings, cx);
            self.settings_section = "browser".to_string();
            self.browser_downloads_seen = true;
            cx.notify();
            return true;
        }
        let Some((kind, id)) = item_id.split_once(':') else {
            return false;
        };
        let items = self.browser_download_items();
        let Some(entry) = items.iter().find(|entry| entry.id == id).cloned() else {
            return false;
        };
        let result = match kind {
            "row" | "show" | "open" if can_open_download(&entry) => {
                self.browser_downloads_seen = true;
                native_download_open(id, if kind == "show" { "show" } else { "open" }, self.locale())
            }
            "pause" if can_pause_download(&entry) => native_download_control(id, kind, None),
            "resume" if can_resume_download(&entry) => native_download_control(id, kind, None),
            "cancel" if can_cancel_download(&entry) => native_download_control(id, kind, None),
            "retry" if can_retry_download(&entry) => {
                let tab_id = self.browser_tabs.get(self.browser_active_tab).map(|tab| tab.id.clone());
                native_download_control(id, kind, tab_id.as_deref())
            }
            _ => return false,
        };
        let handled = match result {
            Ok(changed) => changed,
            Err(error) => { self.status = error; false }
        };
        self.browser_download_tick(cx);
        cx.notify();
        handled
    }

    pub fn browser_download_button_el(&mut self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let items = self.browser_download_items();
        let indicator = download_bubble_indicator(&items);
        let has_active = items.iter().any(is_download_in_progress);
        let ring_color = if self.browser_downloads_seen || !has_active {
            th.muted
        } else {
            th.accent
        };
        let label = browser_t(self.locale(), "browser.downloads.title");
        let button = div()
            .id("browser-download-button")
            .w(px(28.))
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|d| d.bg(th.hover))
            .text_size(px(14.))
            .text_color(ring_color)
            .child(if indicator.ring { "◔" } else { "⬇" })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let pos = ev.position;
                    let anchor = (f32::from(pos.x) - 310.0, f32::from(pos.y) + 22.0, 1.0, 1.0);
                    let is_open = matches!(
                        browser_overlay_current(),
                        Some((_, BrowserOverlayConfigData::Menu { menu_id, .. }))
                            if menu_id.starts_with("browser.downloads.")
                    );
                    if is_open {
                        this.browser_overlay_close("programmatic", cx);
                    } else {
                        this.browser_downloads_seen = true;
                        let data = this.browser_download_menu_data(anchor);
                        this.browser_overlay_open_menu(data, window, cx);
                    }
                    let _ = label;
                }),
            );
        Some(button.into_any_element())
    }

    pub fn menu_items(
        &self,
        locale: Locale,
        items: &[BrowserDownloadItem],
        now: f64,
    ) -> Vec<BrowserOverlayEntryData> {
        browser_download_bubble_items(locale, items, now)
    }

    pub fn run_action(&mut self, item_id: &str, cx: &mut Context<Self>) -> bool {
        self.browser_download_bubble_action(item_id, cx)
    }
}

pub fn toggle(
    host: &mut Desktop,
    anchor: (f32, f32, f32, f32),
    window: &mut Window,
    cx: &mut Context<Desktop>,
) {
    let is_open = matches!(
        browser_overlay_current(),
        Some((_, BrowserOverlayConfigData::Menu { menu_id, .. }))
            if menu_id.starts_with("browser.downloads.")
    );
    if is_open {
        host.browser_overlay_close("programmatic", cx);
    } else {
        host.browser_downloads_seen = true;
        let data = host.browser_download_menu_data(anchor);
        host.browser_overlay_open_menu(data, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, state: &str) -> Value {
        json!({
            "id": id,
            "url": "https://example.com/file.zip",
            "filename": format!("{id}.zip"),
            "savePath": format!("/tmp/{id}.zip"),
            "state": state,
            "startedAt": 1000,
            "totalBytes": 100,
            "receivedBytes": 50
        })
    }

    #[core::prelude::v1::test]
    fn parses_records_and_builds_bubble_rows() {
        let data = json!({ "records": { "downloads": [record("a", "progressing"), record("b", "completed")] } });
        let items = browser_download_items_from_data(&data);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].received_bytes, 50.0);
        assert_eq!(items[0].save_path.as_deref(), Some("/tmp/a.zip"));
        let rows = browser_download_bubble_items(Locale::En, &items, 1500.0);
        assert!(matches!(&rows[0], BrowserOverlayEntryData::Section { id, .. } if id == "downloads-recent"));
        assert!(rows.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Item { id, progress: Some(_), .. } if id == "row:a")));
        assert!(matches!(rows.last(), Some(BrowserOverlayEntryData::Item { id, .. }) if id == SEE_ALL_DOWNLOAD_ITEMS));
    }

    #[core::prelude::v1::test]
    fn empty_list_has_note_and_indicator_is_determinate_for_sized_transfers() {
        let rows = browser_download_bubble_items(Locale::En, &[], 0.0);
        assert!(rows.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Note { id, .. } if id == "downloads-empty")));
        let items = vec![browser_download_item_from_record(&record("a", "progressing")).unwrap()];
        let indicator = download_bubble_indicator(&items);
        assert!(indicator.ring);
        assert!(!indicator.indeterminate);
        assert_eq!(indicator.pct, 50.0);
    }
}
