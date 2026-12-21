//! Desktop methods ported from renderer/components/browser/BrowserSettingsTab.rs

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

    pub fn settings_browser(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.browser")));
        let mut prefs = data.get("local").cloned().unwrap_or_else(|| json!({}));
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
                    .border(px(0.5))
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
            let downloads = data
                .get("records")
                .and_then(|r| r.get("downloads"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if downloads.is_empty() {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(self.tr_text("暂无下载记录（来自 Electron 桌面端 ui-state.json）")),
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
                std::cmp::Reverse(e.get("startedAt").and_then(Value::as_i64).unwrap_or(0))
            });
            col = col.child(self.settings_input_el(&self.browser_dl_query_in, th));
            let mut prev_day = String::new();
            for entry in &downloads_sorted {
                let started0 = entry.get("startedAt").and_then(Value::as_i64).unwrap_or(0);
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
                let started = entry.get("startedAt").and_then(Value::as_i64).unwrap_or(0);
                let received = entry.get("receivedBytes").and_then(Value::as_i64).unwrap_or(0);
                let total = entry.get("totalBytes").and_then(Value::as_i64).unwrap_or(0);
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
                if !save_path.is_empty() {
                    let open_p = save_path.clone();
                    row = row.child(
                        div()
                            .id("browser-download-open")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(self.tr_text("打开"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    open_local_path(&open_p);
                                    cx.notify();
                                }),
                            ),
                    );
                }
                if !did.is_empty() {
                    let remove_id = did.clone();
                    let btn = self.settings_btn("browser-download-remove", "移除", th, cx, move |this, cx| {
                        let _ = this.cmd_tx.send(UiCmd::BrowserRemoveDownload(remove_id.clone()));
                        cx.notify();
                    });
                    row = row.child(btn);
                }
                col = col.child(row);
            }
            if !downloads.is_empty() {
                let btn_clear = self.settings_btn("browser-downloads-clear", "清空下载记录", th, cx, |this, cx| {
                    let _ = this.cmd_tx.send(UiCmd::BrowserClearRecords("downloads".to_string()));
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
                    let _ = this.cmd_tx.send(UiCmd::BrowserClearRecords("history".to_string()));
                    cx.notify();
                });
                col = col.child(btn_clear);
            }
            return content.child(col);
        }
        if self.browser_section == "sites" {
            let mut sites: Vec<Value> = prefs
                .get("sites")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            sites.sort_by(|a, b| {
                Self::settings_pick(a, &["origin"]).cmp(&Self::settings_pick(b, &["origin"]))
            });
            macro_rules! site_cycle_row {
                ($label:expr, $current:expr, $options:expr, $set_key:expr, $prefs_now:expr, $ix:expr, $origin:expr) => {{
                    let prefs_c = $prefs_now.clone();
                    let origin_c: String = $origin;
                    let options_c: Vec<String> = $options;
                    let current_c: String = $current;
                    let set_key_c: String = $set_key.into();
                    self.settings_btn(
                        "browser-site-cycle",
                        &format!("{}: {}", $label, current_c),
                        th,
                        cx,
                        move |this, cx| {
                            let idx = options_c
                                .iter()
                                .position(|o| *o == current_c)
                                .unwrap_or(0);
                            let next = options_c[(idx + 1) % options_c.len()].clone();
                            let mut merged = prefs_c.clone();
                            if let Some(arr) = merged
                                .get_mut("sites")
                                .and_then(Value::as_array_mut)
                            {
                                if let Some(site) = arr.iter_mut().find(|s| {
                                    s.get("origin").and_then(Value::as_str)
                                        == Some(origin_c.as_str())
                                }) {
                                    if let Some(field) = set_key_c.strip_prefix("perm:") {
                                        let perms = site.as_object_mut().and_then(|obj| {
                                            Some(
                                                obj.entry("permissions".to_string())
                                                    .or_insert_with(|| json!({})),
                                            )
                                        });
                                        if let Some(pobj) =
                                            perms.and_then(|v| v.as_object_mut())
                                        {
                                            pobj.insert(
                                                field.to_string(),
                                                Value::String(next.clone()),
                                            );
                                        }
                                    } else if let Some(obj) = site.as_object_mut() {
                                        obj.insert(
                                            set_key_c.clone(),
                                            Value::String(next.clone()),
                                        );
                                    }
                                }
                            }
                            this.settings_local("browser", "browser-prefs.json", merged, cx);
                        },
                    )
                }};
            }
            if let Some(origin) = self.browser_site_selected.clone() {
                let site = sites
                    .iter()
                    .find(|s| Self::settings_pick(s, &["origin"]) == origin)
                    .cloned()
                    .unwrap_or_else(|| json!({ "origin": origin.clone(), "permissions": {} }));
                col = col.child(self.settings_btn(
                    "browser-site-back",
                    "返回列表",
                    th,
                    cx,
                    |this, cx| {
                        this.browser_site_selected = None;
                        this.browser_site_clear_confirm = false;
                        cx.notify();
                    },
                ));
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(origin.clone()),
                );
                let perm_label = |key: &str| -> String {
                    match key {
                        "location" => "位置".to_string(),
                        "camera" => "摄像头".to_string(),
                        "microphone" => "麦克风".to_string(),
                        "notifications" => "通知".to_string(),
                        "clipboard" => "剪贴板读取".to_string(),
                        "clipboardWrite" => "剪贴板写入".to_string(),
                        "fullscreen" => "全屏".to_string(),
                        "midi" => "MIDI".to_string(),
                        "midiSysex" => "MIDI 系统独占".to_string(),
                        _ => key.to_string(),
                    }
                };
                let setting_label = |v: &str| -> String {
                    match v {
                        "ask" => "每次询问".to_string(),
                        "allow" => "允许".to_string(),
                        "block" => "阻止".to_string(),
                        "default" => "默认".to_string(),
                        "on" => "开启".to_string(),
                        "muted" => "静音".to_string(),
                        other => other.to_string(),
                    }
                };
                let prefs_now = prefs.clone();
                col = col.child(site_cycle_row!(
                    "自动播放",
                    setting_label(
                        site.get("autoplay").and_then(Value::as_str).unwrap_or("default")
                    ),
                    vec![
                        "default".to_string(),
                        "allow".to_string(),
                        "block".to_string()
                    ],
                    "autoplay",
                    prefs_now,
                    0,
                    origin.clone()
                ));
                col = col.child(site_cycle_row!(
                    "声音",
                    setting_label(site.get("sound").and_then(Value::as_str).unwrap_or("default")),
                    vec![
                        "default".to_string(),
                        "on".to_string(),
                        "muted".to_string()
                    ],
                    "sound",
                    prefs_now,
                    1,
                    origin.clone()
                ));
                for (pix, perm) in [
                    "location",
                    "camera",
                    "microphone",
                    "notifications",
                    "clipboard",
                    "clipboardWrite",
                    "fullscreen",
                    "midi",
                    "midiSysex",
                ]
                .iter()
                .enumerate()
                {
                    let cur = site
                        .get("permissions")
                        .and_then(|p| p.get(*perm))
                        .and_then(Value::as_str)
                        .unwrap_or("ask")
                        .to_string();
                    col = col.child(site_cycle_row!(
                        perm_label(perm),
                        setting_label(&cur),
                        vec![
                            "ask".to_string(),
                            "allow".to_string(),
                            "block".to_string()
                        ],
                        format!("perm:{perm}"),
                        prefs_now,
                        2 + pix,
                        origin.clone()
                    ));
                }
                if self.browser_site_clear_confirm {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child(tr_fmt_named(
                                self.locale(),
                                "确定要清除 {origin} 的站点数据吗？",
                                &[("origin", origin.clone())],
                            )),
                    );
                    let prefs_c = prefs.clone();
                    let origin_c = origin.clone();
                    let btn_clear = self.settings_btn(
                        "browser-site-clear-confirm",
                        "确认清除",
                        th,
                        cx,
                        move |this, cx| {
                            let mut merged = prefs_c.clone();
                            if let Some(arr) = merged
                                .get_mut("sites")
                                .and_then(Value::as_array_mut)
                            {
                                if let Some(site) = arr.iter_mut().find(|s| {
                                    s.get("origin").and_then(Value::as_str)
                                        == Some(origin_c.as_str())
                                }) {
                                    if let Some(obj) = site.as_object_mut() {
                                        obj.insert(
                                            "permissions".to_string(),
                                            json!({}),
                                        );
                                        obj.remove("autoplay");
                                        obj.remove("sound");
                                    }
                                }
                            }
                            this.browser_site_clear_confirm = false;
                            this.settings_local("browser", "browser-prefs.json", merged, cx);
                        },
                    );
                    col = col.child(btn_clear);
                } else {
                    let btn_ask_clear = self.settings_btn(
                        "browser-site-clear-ask",
                        "清除站点数据",
                        th,
                        cx,
                        |this, cx| {
                            this.browser_site_clear_confirm = true;
                            cx.notify();
                        },
                    );
                    col = col.child(btn_ask_clear);
                }
            } else {
                let site_query = self
                    .browser_site_query_in
                    .read(cx)
                    .value()
                    .trim()
                    .to_lowercase();
                col = col.child(self.settings_input_el(&self.browser_site_query_in, th));
                let visible_sites: Vec<Value> = sites
                    .iter()
                    .filter(|s| {
                        site_query.is_empty()
                            || Self::settings_pick(s, &["origin"])
                                .to_lowercase()
                                .contains(&site_query)
                    })
                    .cloned()
                    .collect();
                if visible_sites.is_empty() {
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child("暂无站点记录"),
                    );
                }
                for site in &visible_sites {
                    let s_origin = Self::settings_pick(site, &["origin"]);
                    if s_origin.is_empty() {
                        continue;
                    }
                    let sel_origin = s_origin.clone();
                    let btn = self.settings_btn(
                        "browser-site-open",
                        &s_origin,
                        th,
                        cx,
                        move |this, cx| {
                            this.browser_site_selected = Some(sel_origin.clone());
                            this.browser_site_clear_confirm = false;
                            cx.notify();
                        },
                    );
                    col = col.child(btn);
                }
            }
            return content.child(col);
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
            col = col.child(self.local_toggle_row(
                th,
                label,
                on,
                &prefs,
                key,
                "browser",
                "browser-prefs.json",
                20 + bix,
                (key == "subagentControl" || key == "agentLocalFiles") && !agent_on,
                cx,
            ));
        }
        // Cycle rows stored in browser-prefs.json via settings_local with file override:
        // local_toggle_row writes desktop-prefs.json; browser cycles write browser-prefs.json below.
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
                        .rounded(px(6.))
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
                                this2.settings_local("browser", "browser-prefs.json", merged, cx2);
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
                    this.settings_local("browser", "browser-prefs.json", merged, cx);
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
                        this.settings_local("browser", "browser-prefs.json", merged, cx);
                    },
                );
                drow = drow.child(btn_reset_dir);
            }
            col = col.child(drow);
        }
        let _ = &mut prefs;
        col = col.child(self.settings_input_el(&self.browser_ua_in, th));
        let prefs_for_ua = prefs.clone();
        let btn_ua = self.settings_btn("browser-ua-apply", "应用自定义 UA", th, cx, move |this, cx| {
            let ua = this.browser_ua_in.read(cx).value().trim().to_string();
            if !ua.is_empty() {
                if ua.chars().count() > 512 {
                    this.settings_error = Some("UA 文本过长（最多 512 个字符）".into());
                    cx.notify();
                    return;
                }
                if ua.contains(['\n', '\r']) {
                    this.settings_error = Some("UA 文本不能包含换行".into());
                    cx.notify();
                    return;
                }
                if !is_valid_custom_ua(&ua) {
                    this.settings_error = Some("UA 文本无效".into());
                    cx.notify();
                    return;
                }
            }
            let mut merged = prefs_for_ua.clone();
            if let Some(obj) = merged.as_object_mut() {
                if ua.is_empty() {
                    obj.insert("customUserAgent".to_string(), Value::Null);
                } else {
                    obj.insert("customUserAgent".to_string(), Value::String(ua));
                }
            }
            this.settings_local("browser", "browser-prefs.json", merged, cx);
        });
        col = col.child(btn_ua);
        {
            let preset_entries: Vec<(String, String)> = prefs
                .get("userAgentPresets")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| {
                            if let Some(obj) = p.as_object() {
                                let name = obj
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let value = obj
                                    .get("value")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                if value.is_empty() {
                                    None
                                } else {
                                    Some((if name.is_empty() { value.clone() } else { name }, value))
                                }
                            } else {
                                let v = p.as_str().unwrap_or("").to_string();
                                if v.is_empty() {
                                    None
                                } else {
                                    Some((v.clone(), v))
                                }
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            for (pname, pvalue) in &preset_entries {
                let prefs_for_preset = prefs.clone();
                let pvalue_c = pvalue.clone();
                let btn_preset = self.settings_btn(
                    "browser-ua-preset",
                    pname,
                    th,
                    cx,
                    move |this, cx| {
                        let mut merged = prefs_for_preset.clone();
                        if let Some(obj) = merged.as_object_mut() {
                            obj.insert(
                                "customUserAgent".to_string(),
                                Value::String(pvalue_c.clone()),
                            );
                        }
                        this.settings_local("browser", "browser-prefs.json", merged, cx);
                    },
                );
                let prefs_for_del = prefs.clone();
                let pname_c = pname.clone();
                let btn_del_preset = self.settings_btn(
                    "browser-ua-preset-delete",
                    "删除预设",
                    th,
                    cx,
                    move |this, cx| {
                        let mut merged = prefs_for_del.clone();
                        if let Some(arr) = merged
                            .get_mut("userAgentPresets")
                            .and_then(Value::as_array_mut)
                        {
                            arr.retain(|p| {
                                p.get("name").and_then(Value::as_str) != Some(pname_c.as_str())
                                    && p.as_str() != Some(pname_c.as_str())
                            });
                        }
                        this.settings_local("browser", "browser-prefs.json", merged, cx);
                    },
                );
                col = col.child(
                    div()
                        .flex()
                        .gap_1()
                        .items_center()
                        .child(btn_preset)
                        .child(btn_del_preset),
                );
            }
            col = col.child(self.settings_input_el(&self.browser_ua_preset_name_in, th));
            let prefs_for_save_preset = prefs.clone();
            let btn_save_preset = self.settings_btn(
                "browser-ua-preset-save",
                "保存为预设",
                th,
                cx,
                move |this, cx| {
                    let ua = this.browser_ua_in.read(cx).value().trim().to_string();
                    let pname = this
                        .browser_ua_preset_name_in
                        .read(cx)
                        .value()
                        .trim()
                        .to_string();
                    let existing: Vec<Value> = prefs_for_save_preset
                        .get("userAgentPresets")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let fail = |this: &mut Desktop, cx: &mut Context<Self>, msg: &str| {
                        this.settings_error = Some(msg.to_string());
                        cx.notify();
                    };
                    if existing.len() >= 20 {
                        fail(this, cx, "预设数量已达上限（20 个）");
                        return;
                    }
                    if pname.is_empty() {
                        fail(this, cx, "预设名称不能为空");
                        return;
                    }
                    if pname.chars().count() > 60 {
                        fail(this, cx, "预设名称过长（最多 60 个字符）");
                        return;
                    }
                    if pname.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f) {
                        fail(this, cx, "预设名称无效");
                        return;
                    }
                    let key = pname.to_lowercase();
                    let dup = existing.iter().any(|p| {
                        p.get("name")
                            .and_then(Value::as_str)
                            .map(|n| n.trim().to_lowercase() == key)
                            .unwrap_or(false)
                    });
                    if dup {
                        fail(this, cx, "预设名称已存在");
                        return;
                    }
                    if !is_valid_custom_ua(&ua) {
                        fail(this, cx, "当前 UA 文本无效，无法保存预设");
                        return;
                    }
                    let mut merged = prefs_for_save_preset.clone();
                    if let Some(obj) = merged.as_object_mut() {
                        let mut next = existing.clone();
                        next.push(json!({ "name": pname, "value": ua }));
                        obj.insert("userAgentPresets".to_string(), Value::Array(next));
                    }
                    this.settings_local("browser", "browser-prefs.json", merged, cx);
                },
            );
            col = col.child(btn_save_preset);
        }
        content.child(col)
    }
}
