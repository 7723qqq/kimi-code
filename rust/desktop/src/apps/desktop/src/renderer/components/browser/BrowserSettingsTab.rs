//! Desktop methods ported from renderer/components/browser/BrowserSettingsTab.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {
    fn browser_apply_preferences(&mut self, value: Value, cx: &mut Context<Self>) {
        match native_download_update_preferences(&value) {
            Ok(_) => self.settings_local("browser", "browser-prefs.json", value, cx),
            Err(error) => { self.settings_error = Some(error); cx.notify(); }
        }
    }

    pub fn settings_browser(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.browser")));
        let mut prefs = data.get("local").filter(|value| value.is_object()).cloned().unwrap_or_else(|| json!({}));
        if let Some(native) = native_download_preferences_value().as_object() {
            for key in ["agentControl", "subagentControl", "agentLocalFiles", "askWhereToSave", "agentDownloadDirectory", "agentDownloadLimitBytes"] {
                if let Some(value) = native.get(key) { prefs[key] = value.clone(); }
            }
        }
        let defaults = json!({
            "agentControl": true,
            "subagentControl": false,
            "agentLocalFiles": false,
            "searchEngine": "google",
            "autoplay": "block",
            "sound": "muted",
            "askWhereToSave": true,
            "defaultZoomFactor": 1.0,
            "customUserAgent": Value::Null,
            "agentDownloadLimitBytes": 1073741824_i64,
        });
        if let Some(obj) = prefs.as_object_mut() {
            if let Some(defs) = defaults.as_object() {
                for (k, v) in defs {
                    obj.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
        for (bix2, &(key, label)) in [
            ("settings", "设置"),
            ("downloads", "下载"),
            ("history", "历史"),
            ("sites", "站点"),
        ]
        .iter()
        .enumerate()
        {
            let active = self.browser_section == key;
            let key_owned = key.to_string();
            col = col.child(
                div()
                    .id(("browser-section", bix2))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .border(px(1.))
                    .border_color(th.line)
                    .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.browser_section = key_owned.clone();
                            cx.notify();
                        }),
                    ),
            );
        }
        if self.browser_section == "downloads" {
            let downloads = native_download_items_value();
            if downloads.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "browser.downloads.empty")),
                );
            }
            let dl_query = self
                .browser_dl_query_in
                .read(cx)
                .value()
                .trim()
                .to_lowercase();
            let mut downloads_sorted: Vec<Value> = downloads
                .iter()
                .filter(|e| {
                    if dl_query.is_empty() {
                        return true;
                    }
                    let hay = format!(
                        "{} {}",
                        Self::settings_pick(e, &["filename", "name", "id"]),
                        Self::settings_pick(e, &["url"])
                    )
                    .to_lowercase();
                    hay.contains(&dl_query)
                })
                .cloned()
                .collect();
            downloads_sorted.sort_by_key(|e| {
                std::cmp::Reverse(e.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0) as i64)
            });
            col = col.child(self.settings_input_el(&self.browser_dl_query_in, th));
            let mut prev_day = String::new();
            for entry in &downloads_sorted {
                let started0 = entry.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0) as i64;
                let day0 = local_day_key(started0);
                if day0 != prev_day {
                    prev_day = day0.clone();
                    col = col.child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(browser_day_label(&day0, &self.ui_locale)),
                    );
                }
                let fname = Self::settings_pick(entry, &["filename", "name", "id"]);
                let fstate = Self::settings_pick(entry, &["state", "status"]);
                let did = Self::settings_pick(entry, &["id"]);
                let started = entry.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0) as i64;
                let received = entry.get("receivedBytes").and_then(Value::as_f64).unwrap_or(0.0) as i64;
                let total = entry.get("totalBytes").and_then(Value::as_f64).unwrap_or(0.0) as i64;
                let save_path = Self::settings_pick(entry, &["savePath", "path"]);
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(format!(
                                "{fname} · {fstate} · {received}/{total} · {}",
                                format_epoch_ms(started)
                            )),
                    );
                if let Some(item) = super::BrowserDownloadButton::browser_download_item_from_record(entry) {
                    let actions = super::BrowserDownloadButton::browser_download_row_actions(self.locale(), &item);
                    for action in actions {
                        let action_id = action.id.clone();
                        row = row.child(self.settings_btn("browser-download-action", &action.label, th, cx, move |this, cx| {
                            this.browser_download_bubble_action(&action_id, cx);
                        }));
                    }
                    if crate::apps::desktop::src::renderer::lib::browser_downloads::can_open_download(&item) {
                        let action_id = format!("open:{did}");
                        row = row.child(self.settings_btn("browser-download-open", t(self.locale(), "browser.downloads.openDialog.open"), th, cx, move |this, cx| {
                            this.browser_download_bubble_action(&action_id, cx);
                        }));
                    }
                    if item.active != Some(true) && item.state != "progressing" {
                        let remove_id = did.clone();
                        row = row.child(self.settings_btn("browser-download-remove", t(self.locale(), "browser.downloads.remove"), th, cx, move |this, cx| {
                            if let Err(error) = native_download_remove(&remove_id) { this.settings_error = Some(error); }
                            this.browser_download_tick(cx);
                            cx.notify();
                        }));
                    }
                }
                col = col.child(row);
            }
            if !downloads.is_empty() {
                let btn_clear = self.settings_btn("browser-downloads-clear", "清空下载记录", th, cx, |this, cx| {
                    if let Err(error) = native_download_clear() { this.settings_error = Some(error); }
                    this.browser_download_tick(cx);
                    cx.notify();
                });
                col = col.child(btn_clear);
            }
            return content.child(col);
        }
        if self.browser_section == "history" {
            let history = data
                .get("records")
                .and_then(|r| r.get("history"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if history.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(self.tr_text("暂无历史记录（来自 Electron 桌面端 ui-state.json）")),
                );
            }
            let hist_query = self
                .browser_hist_query_in
                .read(cx)
                .value()
                .trim()
                .to_lowercase();
            let mut history_sorted: Vec<Value> = history
                .iter()
                .filter(|e| {
                    if hist_query.is_empty() {
                        return true;
                    }
                    let hay = format!(
                        "{} {}",
                        Self::settings_pick(e, &["title", "url"]),
                        Self::settings_pick(e, &["url"])
                    )
                    .to_lowercase();
                    hay.contains(&hist_query)
                })
                .cloned()
                .collect();
            history_sorted.sort_by_key(|e| {
                std::cmp::Reverse(e.get("visitedAt").and_then(Value::as_i64).unwrap_or(0))
            });
            col = col.child(self.settings_input_el(&self.browser_hist_query_in, th));
            let mut prev_day = String::new();
            for entry in &history_sorted {
                let title = Self::settings_pick(entry, &["title", "url"]);
                let url = Self::settings_pick(entry, &["url"]);
                let visited = entry.get("visitedAt").and_then(Value::as_i64).unwrap_or(0);
                let day0 = local_day_key(visited);
                if day0 != prev_day {
                    prev_day = day0.clone();
                    col = col.child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(browser_day_label(&day0, &self.ui_locale)),
                    );
                }
                let mut hrow = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(format!("{} · {} · {}", title, url, format_epoch_ms(visited))),
                    );
                if !url.is_empty() {
                    let open_url_v = url.clone();
                    let btn_open = self.settings_btn("browser-history-open", "打开", th, cx, move |this, cx| {
                        let _ = this.cmd_tx.send(UiCmd::OpenBrowserUrl(open_url_v.clone()));
                        cx.notify();
                    });
                    hrow = hrow.child(btn_open);
                }
                col = col.child(hrow);
            }
            if !history.is_empty() {
                let btn_clear = self.settings_btn("browser-history-clear", "清除历史", th, cx, |this, cx| {
                    match native_download_clear_history() {
                        Ok(()) => { let _ = this.cmd_tx.send(UiCmd::BrowserClearRecords("history".to_string())); }
                        Err(error) => this.settings_error = Some(error),
                    }
                    cx.notify();
                });
                col = col.child(btn_clear);
            }
            return content.child(col);
        }
        if self.browser_section == "sites" {
            let panel = self.browser_sites_panel(th, cx);
            return content.child(col.child(panel));
        }
        let agent_on = prefs.get("agentControl").and_then(Value::as_bool).unwrap_or(true);
        for (bix, (key, label)) in [
            ("agentControl", "允许智能体控制浏览器"),
            ("subagentControl", "允许子智能体控制浏览器"),
            ("agentLocalFiles", "允许智能体访问本地文件"),
            ("askWhereToSave", "保存时询问位置"),
        ]
        .iter()
        .enumerate()
        {
            let key = *key;
            let label = *label;
            let on = prefs.get(key).and_then(Value::as_bool).unwrap_or(false);
            let disabled = (key == "subagentControl" || key == "agentLocalFiles") && !agent_on;
            let mut next = prefs.clone();
            next[key] = json!(!on);
            col = col.child(self.settings_btn("browser-native-preference", &format!("{} {}", if on { "☑" } else { "☐" }, self.tr_text(label)), th, cx, move |this, cx| {
                if !disabled { this.browser_apply_preferences(next.clone(), cx); }
            }));
        }
        let cycle_row = |label: &str, current: String, options: Vec<String>, prefs_now: &Value, key: &str, ix: usize, this: &mut Desktop, cx: &mut Context<Self>| {
            let prefs_c = prefs_now.clone();
            let key_c = key.to_string();
            let label_c = label.to_string();
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(label_c),
                )
                .child(
                    div()
                        .id(("browser-cycle", ix))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(current.clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this2, _ev, _w, cx2| {
                                let idx = options.iter().position(|o| o == &current).unwrap_or(0);
                                let next = options[(idx + 1) % options.len()].clone();
                                let mut merged = prefs_c.clone();
                                if let Some(obj) = merged.as_object_mut() {
                                    if key_c == "defaultZoomFactor" {
                                        if let Ok(f) = next.parse::<f64>() {
                                            obj.insert(key_c.clone(), json!(f));
                                        }
                                    } else {
                                        obj.insert(key_c.clone(), Value::String(next));
                                    }
                                }
                                this2.browser_apply_preferences(merged, cx2);
                            }),
                        ),
                )
        };
        let f64_of = |v: &Value, key: &str, d: f64| v.get(key).and_then(Value::as_f64).unwrap_or(d);
        col = col.child(cycle_row("搜索引擎", prefs.get("searchEngine").and_then(Value::as_str).unwrap_or("google").to_string(), vec!["google".into(), "bing".into(), "duckduckgo".into(), "baidu".into()], &prefs, "searchEngine", 0, self, cx));
        col = col.child(cycle_row("自动播放", prefs.get("autoplay").and_then(Value::as_str).unwrap_or("block").to_string(), vec!["block".into(), "allow".into()], &prefs, "autoplay", 1, self, cx));
        col = col.child(cycle_row("声音", prefs.get("sound").and_then(Value::as_str).unwrap_or("muted").to_string(), vec!["muted".into(), "on".into()], &prefs, "sound", 2, self, cx));
        let zoom = f64_of(&prefs, "defaultZoomFactor", 1.0);
        let zoom_opts: Vec<String> = ["0.75", "0.9", "1", "1.1", "1.25", "1.5"].iter().map(|s| s.to_string()).collect();
        let zoom_cur = if zoom == 1.0 { "1".to_string() } else { zoom.to_string() };
        col = col.child(cycle_row("默认缩放", zoom_cur, zoom_opts, &prefs, "defaultZoomFactor", 3, self, cx));
        {
            let limit_opts: [(&str, Option<i64>); 5] = [
                ("100 MB", Some(104857600)),
                ("500 MB", Some(524288000)),
                ("1 GB", Some(1073741824)),
                ("5 GB", Some(5368709120)),
                ("不限", None),
            ];
            let limit_cur: Option<i64> = match prefs.get("agentDownloadLimitBytes") {
                Some(Value::Null) => None,
                Some(v) => v.as_i64(),
                None => Some(1073741824),
            };
            let limit_label = limit_opts
                .iter()
                .find(|(_, v)| *v == limit_cur)
                .map(|(l, _)| *l)
                .unwrap_or("1 GB")
                .to_string();
            let prefs_for_limit = prefs.clone();
            let btn_limit = self.settings_btn(
                "browser-download-limit",
                &tr_fmt_named(self.locale(), "下载上限: {limit_label}", &[("limit_label", (limit_label).to_string())]),
                th,
                cx,
                move |this, cx| {
                    let idx = limit_opts.iter().position(|(_, v)| *v == limit_cur).unwrap_or(2);
                    let next = limit_opts[(idx + 1) % limit_opts.len()].1;
                    let mut merged = prefs_for_limit.clone();
                    if let Some(obj) = merged.as_object_mut() {
                        match next {
                            Some(n) => {
                                obj.insert("agentDownloadLimitBytes".to_string(), json!(n));
                            }
                            None => {
                                obj.insert("agentDownloadLimitBytes".to_string(), Value::Null);
                            }
                        }
                    }
                    this.browser_apply_preferences(merged, cx);
                },
            );
            col = col.child(btn_limit);
        }
        {
            let dl_dir = prefs
                .get("agentDownloadDirectory")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut drow = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(tr_fmt_named(
                            self.locale(),
                            "智能体下载目录: {dir}",
                            &[(
                                "dir",
                                (if dl_dir.is_empty() {
                                    "默认".to_string()
                                } else {
                                    dl_dir.clone()
                                }),
                            )],
                        )),
                );
            if !dl_dir.is_empty() {
                let prefs_for_reset = prefs.clone();
                let btn_reset_dir = self.settings_btn(
                    "browser-agent-download-reset",
                    "恢复默认目录",
                    th,
                    cx,
                    move |this, cx| {
                        let mut merged = prefs_for_reset.clone();
                        if let Some(obj) = merged.as_object_mut() {
                            obj.insert("agentDownloadDirectory".to_string(), Value::Null);
                        }
                        this.browser_apply_preferences(merged, cx);
                    },
                );
                drow = drow.child(btn_reset_dir);
            }
            let prefs_for_choose = prefs.clone();
            drow = drow.child(self.settings_btn("browser-agent-download-choose", t(self.locale(), "browser.settings.agentDownloadChoose"), th, cx, move |this, cx| {
                match native_download_choose_directory() {
                    Ok(Some(directory)) => {
                        let mut merged = prefs_for_choose.clone();
                        merged["agentDownloadDirectory"] = json!(directory);
                        this.browser_apply_preferences(merged, cx);
                    }
                    Ok(None) => {}
                    Err(error) => this.settings_error = Some(error),
                }
                cx.notify();
            }));
            col = col.child(drow);
        }
        {
            let tab_title_preview = prefs
                .get("tabTitleMode")
                .and_then(Value::as_str)
                .unwrap_or("workspace · session");
            col = col.child(
                crate::packages::app_components::src::settings::BrowserTabTitleSetting::browser_tab_title_setting_el(
                    tab_title_preview,
                    th,
                ),
            );
        }
        let content = content.child(col);
        return self.browser_user_agent_settings(th, data, cx, content);
    }
}

pub trait BrowserSettingsTabHost {
    fn bridge_available(&self) -> bool;
    fn browser_get_data(&mut self) -> Result<Value, String>;
    fn browser_get_downloads(&mut self) -> Result<Vec<Value>, String>;
    fn browser_update_preferences(&mut self, patch: &Value) -> Result<Value, String>;
    fn browser_choose_agent_download_directory(&mut self) -> Result<Value, String>;
    fn browser_check_downloads_access(&mut self) -> Result<Value, String>;
    fn browser_clear_history(&mut self) -> Result<Value, String>;
    fn browser_clear_downloads(&mut self) -> Result<Value, String>;
    fn browser_open_download(&mut self, id: &str, action: &str) -> Result<bool, String>;
    fn browser_remove_download(&mut self, id: &str) -> Result<bool, String>;
    fn copy_text(&mut self, text: &str) -> bool;
    fn track_setting_changed(&mut self, key: &str, value: &str);
}

#[derive(Clone, Debug)]
pub struct DesktopBrowserSettingsTabHost {
    pub ui_state_path: std::path::PathBuf,
    pub last_copied: Option<String>,
}

impl Default for DesktopBrowserSettingsTabHost {
    fn default() -> Self {
        Self {
            ui_state_path: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
            last_copied: None,
        }
    }
}

impl DesktopBrowserSettingsTabHost {
    fn snapshot_value(&self) -> Result<Value, String> {
        native_download_snapshot_value()
    }
}

impl BrowserSettingsTabHost for DesktopBrowserSettingsTabHost {
    fn bridge_available(&self) -> bool {
        true
    }
    fn browser_get_data(&mut self) -> Result<Value, String> {
        self.snapshot_value()
    }
    fn browser_get_downloads(&mut self) -> Result<Vec<Value>, String> {
        Ok(native_download_items_value())
    }
    fn browser_update_preferences(&mut self, patch: &Value) -> Result<Value, String> {
        native_download_update_preferences(patch)?;
        self.snapshot_value()
    }
    fn browser_choose_agent_download_directory(&mut self) -> Result<Value, String> {
        native_download_choose_directory()?;
        self.snapshot_value()
    }
    fn browser_check_downloads_access(&mut self) -> Result<Value, String> {
        native_download_check_access()?;
        self.snapshot_value()
    }
    fn browser_clear_history(&mut self) -> Result<Value, String> {
        native_download_clear_history()?;
        self.snapshot_value()
    }
    fn browser_clear_downloads(&mut self) -> Result<Value, String> {
        native_download_clear()?;
        self.snapshot_value()
    }
    fn browser_open_download(&mut self, id: &str, action: &str) -> Result<bool, String> {
        match action {
            "open" | "show" => native_download_open(id, action, initial_locale()),
            "pause" | "resume" | "cancel" | "retry" => native_download_control(id, action, None),
            _ => Err("Invalid browser download action".to_string()),
        }
    }
    fn browser_remove_download(&mut self, id: &str) -> Result<bool, String> {
        native_download_remove(id)
    }
    fn copy_text(&mut self, text: &str) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
    fn track_setting_changed(&mut self, key: &str, value: &str) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            "browser_setting_changed",
            json!({ "key": key, "value": value }),
        );
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserSettingsTabState {
    pub snapshot: Option<Value>,
    pub downloads: Vec<Value>,
    pub downloads_revision: u64,
    pub loading: bool,
    pub checking_access: bool,
    pub history_query: String,
    pub download_query: String,
    pub failed_favicons: std::collections::BTreeSet<String>,
    pub active_section: String,
    pub copied_download: Option<String>,
}

impl BrowserSettingsTabState {
    pub fn on_favicon_error(&mut self, favicon: Option<&str>) {
        if let Some(fav) = favicon {
            self.failed_favicons.insert(fav.to_string());
        }
    }

    pub fn set_section(&mut self, value: &str) {
        if matches!(value, "settings" | "downloads" | "history" | "sites") {
            self.active_section = value.to_string();
        }
    }

    pub fn set_autoplay(&mut self, host: &mut dyn BrowserSettingsTabHost, value: &str) {
        if host.bridge_available() && matches!(value, "block" | "allow") {
            if let Ok(next) = host.browser_update_preferences(&json!({ "autoplay": value })) {
                self.snapshot = Some(next);
            }
        }
    }

    pub fn set_sound(&mut self, host: &mut dyn BrowserSettingsTabHost, value: &str) {
        if host.bridge_available() && matches!(value, "muted" | "on") {
            if let Ok(next) = host.browser_update_preferences(&json!({ "sound": value })) {
                self.snapshot = Some(next);
            }
        }
    }

    pub fn set_search_engine(&mut self, host: &mut dyn BrowserSettingsTabHost, value: &str) {
        if !host.bridge_available() || value.is_empty() {
            return;
        }
        if let Ok(next) = host.browser_update_preferences(&json!({ "searchEngine": value })) {
            self.snapshot = Some(next);
            host.track_setting_changed("browser-search-engine", value);
        }
    }

    pub fn refresh_downloads(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        if !host.bridge_available() {
            return;
        }
        let rev = self.downloads_revision;
        if let Ok(next) = host.browser_get_downloads() {
            if rev == self.downloads_revision {
                self.downloads = next;
            }
        }
    }

    pub fn refresh(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        if !host.bridge_available() {
            return;
        }
        self.loading = true;
        self.failed_favicons.clear();
        if let Ok(next) = host.browser_get_data() {
            self.snapshot = Some(next);
        }
        if self.active_section == "downloads" {
            self.refresh_downloads(host);
        }
        self.loading = false;
    }

    pub fn set_agent_control(&mut self, host: &mut dyn BrowserSettingsTabHost, value: bool) {
        if !host.bridge_available() {
            return;
        }
        if let Ok(next) = host.browser_update_preferences(&json!({ "agentControl": value })) {
            self.snapshot = Some(next);
            host.track_setting_changed("browser-agent-control", if value { "on" } else { "off" });
        }
    }

    pub fn set_subagent_control(&mut self, host: &mut dyn BrowserSettingsTabHost, value: bool) {
        if !host.bridge_available() {
            return;
        }
        if let Ok(next) = host.browser_update_preferences(&json!({ "subagentControl": value })) {
            self.snapshot = Some(next);
            host.track_setting_changed("browser-subagent-control", if value { "on" } else { "off" });
        }
    }

    pub fn set_agent_local_files(&mut self, host: &mut dyn BrowserSettingsTabHost, value: bool) {
        if !host.bridge_available() {
            return;
        }
        if let Ok(next) = host.browser_update_preferences(&json!({ "agentLocalFiles": value })) {
            self.snapshot = Some(next);
        }
    }

    pub fn set_ask_where_to_save(&mut self, host: &mut dyn BrowserSettingsTabHost, value: bool) {
        if !host.bridge_available() {
            return;
        }
        if let Ok(next) = host.browser_update_preferences(&json!({ "askWhereToSave": value })) {
            self.snapshot = Some(next);
            host.track_setting_changed("browser-ask-where-to-save", if value { "on" } else { "off" });
        }
    }

    pub fn set_agent_download_limit(&mut self, host: &mut dyn BrowserSettingsTabHost, value: &str) {
        if !host.bridge_available() {
            return;
        }
        let patch = if value == "unlimited" {
            json!({ "agentDownloadLimitBytes": Value::Null })
        } else {
            let Ok(n) = value.parse::<i64>() else { return };
            json!({ "agentDownloadLimitBytes": n })
        };
        if let Ok(next) = host.browser_update_preferences(&patch) {
            self.snapshot = Some(next);
            host.track_setting_changed("browser-agent-download-limit", value);
        }
    }

    pub fn choose_agent_download_directory(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        let was_custom = self
            .snapshot
            .as_ref()
            .and_then(|s| s.pointer("/agentDownloads/custom"))
            .and_then(Value::as_bool)
            == Some(true);
        let prev_path = self
            .snapshot
            .as_ref()
            .and_then(|s| s.pointer("/agentDownloads/path"))
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Ok(next) = host.browser_choose_agent_download_directory() {
            let is_custom = next.pointer("/agentDownloads/custom").and_then(Value::as_bool) == Some(true);
            let next_path = next.pointer("/agentDownloads/path").and_then(Value::as_str).map(str::to_string);
            self.snapshot = Some(next);
            if is_custom && (!was_custom || next_path != prev_path) {
                host.track_setting_changed("browser-agent-download-location", "custom");
            }
        }
    }

    pub fn reset_agent_download_directory(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        if !host.bridge_available() {
            return;
        }
        if let Ok(next) = host.browser_update_preferences(&json!({ "agentDownloadDirectory": Value::Null })) {
            self.snapshot = Some(next);
            host.track_setting_changed("browser-agent-download-location", "default");
        }
    }

    pub fn check_downloads_access(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        if self.checking_access {
            return;
        }
        self.checking_access = true;
        if let Ok(next) = host.browser_check_downloads_access() {
            self.snapshot = Some(next);
        }
        self.checking_access = false;
    }

    pub fn set_default_zoom(&mut self, host: &mut dyn BrowserSettingsTabHost, value: &str) {
        if !host.bridge_available() {
            return;
        }
        let Ok(zoom) = value.parse::<f64>() else { return };
        if !zoom.is_finite() {
            return;
        }
        if let Ok(next) = host.browser_update_preferences(&json!({ "defaultZoomFactor": zoom })) {
            self.snapshot = Some(next);
            host.track_setting_changed("browser-default-zoom", value);
        }
    }

    pub fn clear_history(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        if host.bridge_available() {
            if let Ok(next) = host.browser_clear_history() {
                self.snapshot = Some(next);
            }
        }
    }

    pub fn clear_downloads(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        if !host.bridge_available() {
            return;
        }
        if let Ok(next) = host.browser_clear_downloads() {
            self.snapshot = Some(next);
            self.refresh_downloads(host);
        }
    }

    pub fn open_download(&mut self, host: &mut dyn BrowserSettingsTabHost, id: &str, action: &str) {
        if !host.bridge_available() {
            return;
        }
        if host.browser_open_download(id, action).unwrap_or(false) {
            return;
        }
        self.refresh_downloads(host);
    }

    pub fn control_download(&mut self, host: &mut dyn BrowserSettingsTabHost, id: &str, action: &str) {
        self.open_download(host, id, action);
    }

    pub fn copy_download_link(&mut self, host: &mut dyn BrowserSettingsTabHost, id: &str, url: &str) {
        if host.copy_text(url) {
            self.copied_download = Some(id.to_string());
        }
    }

    pub fn remove_download(&mut self, host: &mut dyn BrowserSettingsTabHost, id: &str) {
        if !host.bridge_available() {
            return;
        }
        if !host.browser_remove_download(id).unwrap_or(false) {
            self.refresh_downloads(host);
            return;
        }
        self.downloads_revision += 1;
        self.downloads
            .retain(|entry| entry.get("id").and_then(Value::as_str) != Some(id));
    }

    pub fn group_by_date(entries: &[Value], ts_field: &str) -> Vec<(i64, Vec<Value>)> {
        let mut groups: std::collections::BTreeMap<i64, Vec<Value>> = std::collections::BTreeMap::new();
        for entry in entries {
            let ts = entry.get(ts_field).and_then(Value::as_i64).unwrap_or(0);
            let day = ts.div_euclid(86_400_000) * 86_400_000;
            groups.entry(day).or_default().push(entry.clone());
        }
        groups.into_iter().rev().collect()
    }

    pub fn format_group_date(day_ms: i64, today_ms: i64) -> String {
        if day_ms == today_ms {
            "browser.records.today".to_string()
        } else if day_ms == today_ms - 86_400_000 {
            "browser.records.yesterday".to_string()
        } else {
            let (y, m, d) = epoch_to_ymd(day_ms.div_euclid(1000));
            format!("{y:04}-{m:02}-{d:02}")
        }
    }

    pub fn format_date(ms: i64) -> String {
        let secs = ms.div_euclid(1000);
        let tod = secs.rem_euclid(86_400);
        format!("{:02}:{:02}", tod / 3600, (tod % 3600) / 60)
    }

    pub fn download_status(status: &str) -> String {
        status.to_string()
    }

    pub fn on_window_focus(&mut self, host: &mut dyn BrowserSettingsTabHost) {
        if self.active_section == "downloads" {
            self.refresh_downloads(host);
        }
    }
}
