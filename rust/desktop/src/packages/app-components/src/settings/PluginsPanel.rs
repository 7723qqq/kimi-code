//! Desktop methods ported from settings/PluginsPanel.rs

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
use crate::packages::app_core::src::api::types::AppPluginReloadSummary;

impl Desktop {
    fn native_plugin_details_for_entry(&self, entry: &Value, data: &Value, cx: &mut Context<Self>) -> AnyElement {
        use crate::packages::app_components::src::settings::PluginDetails::NativePluginDetails;
        let id = Self::settings_pick(entry, &["id", "plugin_id", "marketplace_id"]);
        let installed = Self::settings_array(&data["plugins"], &["plugins", "items"]).iter()
            .any(|plugin| Self::settings_pick(plugin, &["id", "plugin_id"]) == id);
        let desktop = cx.entity().downgrade();
        NativePluginDetails::new(SharedString::from(format!("plugin-details:{id}")), id, if installed { "installed" } else { "marketplace" },
            self.plugin_market_source.clone(), data.to_string(), self.locale(), self.cmd_tx.clone(), move |_, events, _, cx| {
                let _ = desktop.update(cx, |desktop, cx| {
                    if events.iter().any(|event| matches!(event, crate::packages::app_components::src::settings::PluginDetails::PluginDetailsEvent::Back)) { desktop.plugin_detail_entry = None; }
                    if let Err(error) = desktop.cmd_tx.send(UiCmd::SettingsFetch("plugins".into())) { desktop.context_error = Some(error.to_string()); }
                    cx.notify();
                });
            }).into_any_element()
    }

    pub fn settings_plugins(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        if let Some(preview) = self.plugin_preview.clone() {
            let mut pv = div()
                .flex()
                .flex_col()
                .gap_1()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.accent)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.plugin_preview")))
                        .child(div().flex_1())
                        .child({
                            self.settings_btn("plugin-preview-close", "关闭", th, cx, |this, cx| {
                                this.plugin_preview = None;
                                cx.notify();
                            })
                        }),
                );
            for (k, v) in Self::settings_scalar_rows(&preview) {
                pv = pv.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(120.)).flex_none().text_color(th.muted).child(k))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
            col = col.child(pv);
        }
        if let Some(entry) = self.plugin_detail_entry.clone() {
            let pv = div()
                .flex()
                .flex_col()
                .gap_1()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.accent)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.plugin_detail")))
                        .child(div().flex_1())
                        .child({
                            self.settings_btn("plugin-detail-close", "关闭", th, cx, |this, cx| {
                                this.plugin_detail_entry = None;
                                cx.notify();
                            })
                        }),
                )
                .child(
                    self.native_plugin_details_for_entry(&entry, data, cx),
                );
            col = col.child(pv);
        }
        if self.plugin_detail_entry.is_some() || self.plugin_preview.is_some() {
            return content.child(col);
        }
        let updates_btn_label = if self.plugin_updates_busy {
            t(self.locale(), "pl.checking").to_string()
        } else {
            t(self.locale(), "pl.check_updates").to_string()
        };
        let btn_reload = self.settings_btn("plugin-reload", "重载插件", th, cx, |this, cx| {
            this.settings_act("plugins", "POST", "/api/v1/plugins:reload".into(), Some(json!({})), cx);
        });
        let btn_updates = self.settings_btn("plugin-check-updates", &updates_btn_label, th, cx, |this, cx| {
            if !this.plugin_updates_busy {
                this.plugin_updates_busy = true;
                let _ = this.cmd_tx.send(UiCmd::PluginUpdatesCheck);
            }
            cx.notify();
        });
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.installed_plugins")))
                .child(div().flex_1())
                .child(btn_reload)
                .child(btn_updates),
        );
        let plugins_data = data.get("plugins").cloned().unwrap_or(Value::Null);
        let installed_arr = Self::settings_array(&plugins_data, &["plugins", "items"]);
        let (installed_custom_vms, installed_market_vms): (
            Vec<crate::packages::app_client::src::composables::usePlugins::PluginViewModel>,
            Vec<crate::packages::app_client::src::composables::usePlugins::PluginViewModel>,
        ) = installed_arr
            .iter()
            .fold((Vec::new(), Vec::new()), |(mut custom, mut market), entry| {
                let id = Self::settings_pick(entry, &["id", "plugin_id", "name"]);
                let origin = Self::settings_pick(entry, &["source", "origin", "marketplace"]);
                let mut vm = crate::packages::app_client::src::composables::usePlugins::PluginViewModel {
                    id: id.clone(),
                    installId: id,
                    catalogEntry: None,
                    installedPlugin: None,
                    capability: None,
                    capabilityRequired: false,
                    capabilityUnavailable: false,
                    cloudOnly: false,
                    official: entry.get("official").and_then(Value::as_bool).unwrap_or(false),
                    displayName: Self::settings_pick(entry, &["name", "display_name", "id"]),
                    shortDescription: Self::settings_pick(
                        entry,
                        &["shortDescription", "short_description", "description", "desc"],
                    ),
                    longDescription: None,
                    iconUrl: None,
                    updateAvailable: entry.get("updateAvailable").and_then(Value::as_bool).unwrap_or(false),
                    updateStatus: None,
                };
                let sel_key = crate::packages::app_components::src::settings::usePluginDetails::plugin_selection_id(
                    &vm,
                    if origin == "marketplace" {
                        crate::packages::app_components::src::settings::usePluginDetails::PluginSourceView::Marketplace
                    } else {
                        crate::packages::app_components::src::settings::usePluginDetails::PluginSourceView::Installed
                    },
                );
                if !sel_key.is_empty() {
                    vm.installId = sel_key;
                }
                if origin == "marketplace" {
                    market.push(vm);
                } else {
                    custom.push(vm);
                }
                (custom, market)
            });
        if !installed_custom_vms.is_empty() || !installed_market_vms.is_empty() {
            let mut plugin_sections: Vec<crate::packages::app_components::src::settings::plugin_section_list::PluginListSection> = Vec::new();
            if !installed_custom_vms.is_empty() {
                plugin_sections.push(crate::packages::app_components::src::settings::plugin_section_list::PluginListSection {
                    key: "custom".to_string(),
                    title: self.tr_text("自定义"),
                    rows: installed_custom_vms.clone(),
                });
            }
            if !installed_market_vms.is_empty() {
                plugin_sections.push(crate::packages::app_components::src::settings::plugin_section_list::PluginListSection {
                    key: "marketplace".to_string(),
                    title: self.tr_text("市场"),
                    rows: installed_market_vms.clone(),
                });
            }
            col = col.child(
                crate::packages::app_components::src::settings::installed_plugins::installed_plugins_el(
                    &installed_custom_vms,
                    &installed_market_vms,
                    self.locale(),
                    th,
                ),
            );
            col = col.child(
                crate::packages::app_components::src::settings::plugin_section_list::plugin_section_list_el(
                    &plugin_sections,
                    th,
                ),
            );
        }
        for entry in installed_arr {
            let id = Self::settings_pick(&entry, &["id", "plugin_id", "name"]);
            let title = Self::settings_pick(&entry, &["name", "display_name", "id"]);
            let version = Self::settings_pick(&entry, &["version"]);
            let enabled = entry.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let managed = entry.get("managed").and_then(Value::as_bool).unwrap_or(false);
            let short_desc = Self::settings_pick(
                &entry,
                &["shortDescription", "short_description", "description", "desc"],
            );
            let mut text_cell = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(format!(
                            "{}{} · {}",
                            title,
                            if version.is_empty() {
                                String::new()
                            } else {
                                format!(" {version}")
                            },
                            if enabled { "已启用" } else { "已停用" }
                        )),
                );
            if !short_desc.is_empty() && short_desc != "-" {
                text_cell = text_cell.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(short_desc),
                );
            }
            let icon_glyph = title
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "P".to_string());
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .child(crate::packages::app_components::src::settings::PluginIcon::plugin_icon_el(
                    "md",
                    &icon_glyph,
                    th,
                ))
                .child(text_cell);
            if managed {
                row = row.child(
                    crate::packages::app_components::src::settings::plugin_membership_badge::plugin_membership_badge_el(
                        self.locale(),
                        th,
                    )
                    .flex_none(),
                );
            }
            let load_error = entry.get("state").and_then(Value::as_str) == Some("error")
                || entry.get("hasErrors").and_then(Value::as_bool) == Some(true)
                || entry.get("has_errors").and_then(Value::as_bool) == Some(true);
            if load_error {
                row = row.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(th.accent_soft)
                        .text_size(px(11.))
                        .text_color(th.danger)
                        .child(self.tr_text("加载异常")),
                );
            }
            if !id.is_empty() && !managed {
                if let Some(upd) = self.plugin_updates.iter().find(|u| {
                    Self::settings_pick(u, &["id", "plugin_id"]) == id
                        && u.get("updateAvailable").and_then(Value::as_bool) == Some(true)
                }) {
                    let display_version = {
                        let v = Self::settings_pick(upd, &["displayVersion", "display_version"]);
                        if v.is_empty() {
                            upd.get("latest")
                                .and_then(|l| l.get("value"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string()
                        } else {
                            v
                        }
                    };
                    row = row.child(
                        div()
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(th.accent_soft)
                            .text_size(px(11.))
                            .text_color(th.accent)
                            .child(tr_fmt_named(
                                self.locale(),
                                "有更新：{version}",
                                &[("version", display_version.clone())],
                            )),
                    );
                    let catalog_id = Self::settings_pick(&entry, &["catalogId", "catalog_id"]);
                    let origin = Self::settings_pick(&entry, &["origin"]);
                    let original_source =
                        Self::settings_pick(&entry, &["originalSource", "original_source"]);
                    let market_entry = if catalog_id.is_empty() {
                        None
                    } else {
                        data.get("marketplace")
                            .and_then(|m| {
                                Self::settings_array(m, &["entries", "items", "marketplace"])
                                    .into_iter()
                                    .find(|me| {
                                        Self::settings_pick(me, &["id", "marketplace_id", "plugin_id"])
                                            == catalog_id
                                    })
                            })
                    };
                    let update_body: Option<Value> =
                        if origin == "marketplace" || !catalog_id.is_empty() {
                            let mut body = json!({ "marketplaceId": catalog_id.clone() });
                            if let Some(src) = &self.plugin_market_source {
                                body["marketplaceSource"] = Value::String(src.clone());
                            }
                            if let Some(me) = &market_entry {
                                let mv = Self::settings_pick(me, &["version"]);
                                if !mv.is_empty() {
                                    body["expectedVersion"] = Value::String(mv);
                                }
                                if let Some(sha) = me
                                    .get("sha256sum")
                                    .or_else(|| me.get("sha256"))
                                    .and_then(Value::as_str)
                                {
                                    body["expectedSha256"] = Value::String(sha.to_string());
                                }
                                Some(body)
                            } else if catalog_id.is_empty() {
                                None
                            } else {
                                Some(body)
                            }
                        } else if !original_source.is_empty() {
                            Some(json!({ "source": original_source }))
                        } else {
                            None
                        };
                    if let Some(body) = update_body {
                        let btn = self.settings_btn(
                            "plugin-update",
                            t(self.locale(), "pl.update"),
                            th,
                            cx,
                            move |this, cx| {
                                this.settings_act(
                                    "plugins",
                                    "POST",
                                    "/api/v1/plugins".into(),
                                    Some(body.clone()),
                                    cx,
                                );
                            },
                        );
                        row = row.child(btn);
                    }
                }
            }
            if !id.is_empty() {
                let detail_entry_c = entry.clone();
                let info_id = id.clone();
                let btn_detail_p = self.settings_btn("plugin-detail-open", "详情", th, cx, move |this, cx| {
                    this.plugin_detail_entry = Some(detail_entry_c.clone());
                    this.plugin_info = None;
                    this.plugin_info_busy = None;
                    let _ = this.cmd_tx.send(UiCmd::PluginInfoFetch(info_id.clone()));
                    cx.notify();
                });
                row = row.child(btn_detail_p);
            }
            if !id.is_empty() && !managed {
                let toggle_id = id.clone();
                let btn = self.settings_btn(
                    if enabled { "plugin-disable" } else { "plugin-enable" },
                    if enabled { "停用" } else { "启用" },
                    th,
                    cx,
                    move |this, cx| {
                        let verb = if enabled { "disable" } else { "enable" };
                        this.settings_act(
                            "plugins",
                            "POST",
                            format!("/api/v1/plugins/{}:{verb}", url_escape_segment(&toggle_id)),
                            Some(json!({})),
                            cx,
                        );
                    },
                );
                row = row.child(btn);
                let remove_id = id.clone();
                let remove_pending =
                    self.plugin_remove_pending.as_deref() == Some(id.as_str());
                let btn = self.settings_btn(
                    "plugin-remove",
                    if remove_pending { "确认移除?" } else { "移除" },
                    th,
                    cx,
                    move |this, cx| {
                        if this.plugin_remove_pending.as_deref() != Some(remove_id.as_str()) {
                            this.plugin_remove_pending = Some(remove_id.clone());
                            cx.notify();
                            return;
                        }
                        this.plugin_remove_pending = None;
                        this.settings_act(
                            "plugins",
                            "POST",
                            format!("/api/v1/plugins/{}:remove", url_escape_segment(&remove_id)),
                            Some(json!({})),
                            cx,
                        );
                    },
                );
                row = row.child(btn);
            }
            let mut row_block = div().flex().flex_col().gap_1().child(row);
            if self.plugin_remove_pending.as_deref() == Some(id.as_str()) && !id.is_empty() {
                row_block = row_block.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.danger)
                        .child(tr_fmt_named(
                            self.locale(),
                            "卸载 {name} 将删除其本地文件，之后可以重新安装",
                            &[("name", title.clone())],
                        )),
                );
            }
            let capability_unavailable =
                entry.get("capabilityUnavailable").and_then(Value::as_bool) == Some(true);
            let unsupported = entry.get("supported").and_then(Value::as_bool) == Some(false)
                || entry
                    .get("capability")
                    .and_then(|c| c.get("supported"))
                    .and_then(Value::as_bool)
                    == Some(false);
            let cloud_only = entry.get("cloudOnly").and_then(Value::as_bool) == Some(true)
                || entry.get("cloud_only").and_then(Value::as_bool) == Some(true);
            if capability_unavailable {
                row_block = row_block.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(self.tr_text("能力状态暂不可用，请重试后再安装")),
                );
            } else if unsupported {
                row_block = row_block.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(self.tr_text("当前设备不支持")),
                );
            }
            if cloud_only {
                row_block = row_block.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(self.tr_text("暂不支持云端安装")),
                );
            }
            let row_error_raw = Self::settings_pick(&entry, &["error"]);
            if !row_error_raw.is_empty() {
                let err_msg = Self::plugin_error_message(&row_error_raw, self.locale());
                row_block = row_block.child(
                    crate::packages::app_components::src::settings::PluginStatus::plugin_status_el(
                        &err_msg,
                        true,
                        th,
                    ),
                );
            }
            col = col.child(row_block);
        }
        let webbridge_installed =
            Self::settings_array(&plugins_data, &["plugins", "items"]).iter().any(|e| {
                Self::settings_pick(e, &["id", "plugin_id"]) == "kimi-webbridge"
                    || Self::settings_pick(e, &["catalogId", "catalog_id"]) == "kimi-webbridge"
            });
        if webbridge_installed && !self.plugin_webbridge_guide_dismissed {
            let mut guide = div()
                .flex()
                .flex_col()
                .gap_1()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.accent)
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(self.tr_text("连接浏览器扩展")),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(self.tr_text("选择浏览器，在扩展商店中安装并启用 Kimi 浏览器扩展")),
                );
            for (browser_label, browser_url) in [
                (
                    "Chrome",
                    "https://chromewebstore.google.com/detail/kimi-webbridge/fldmhceldgbpfpkbgopacenieobmligc",
                ),
                (
                    "Edge",
                    "https://microsoftedge.microsoft.com/addons/detail/kimi-webbridge/bnlffdbcfnanfbknnlaflhlhkocccckg",
                ),
            ] {
                let url_owned = browser_url.to_string();
                guide = guide.child(self.settings_btn(
                    "plugin-webbridge-browser",
                    browser_label,
                    th,
                    cx,
                    move |this, cx| {
                        open_url(&url_owned);
                        cx.notify();
                    },
                ));
            }
            col = col.child(
                crate::packages::app_components::src::settings::WebBridgeGuideDialog::web_bridge_guide_dialog_el(
                    true,
                    &self.tr_text("浏览器扩展指引"),
                    th,
                    vec![
                        self.settings_btn(
                            "plugin-webbridge-later",
                            "稍后再说",
                            th,
                            cx,
                            |this, cx| {
                                this.plugin_webbridge_guide_dismissed = true;
                                cx.notify();
                            },
                        )
                        .into_any_element(),
                        self.settings_btn(
                            "plugin-webbridge-done",
                            "已完成",
                            th,
                            cx,
                            |this, cx| {
                                this.plugin_webbridge_guide_dismissed = true;
                                cx.notify();
                            },
                        )
                        .into_any_element(),
                    ],
                )
                .child(guide),
            );
        }
        let src_preview = self.plugin_source_in.read(cx).value().trim().to_string();
        col = col.child(
            crate::packages::app_components::src::settings::add_plugin_dialog::add_plugin_dialog_el(
                &src_preview,
                false,
                None,
                th,
                vec![self.settings_input_el(&self.plugin_source_in, th).into_any_element()],
            ),
        );
        if self.plugin_custom_trust_pending {
            let src_now = self.plugin_source_in.read(cx).value().trim().to_string();
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(tr_fmt_named(
                        self.locale(),
                        "即将从「{source}」安装自定义插件。插件可以访问您的本地环境与工具，请确保您信任该来源。",
                        &[("source", src_now)],
                    )),
            );
        }
        let btn_install_source = self.settings_btn(
            "plugin-install-source",
            if self.plugin_custom_trust_pending {
                "信任并安装"
            } else {
                "按路径/URL 安装"
            },
            th,
            cx,
            |this, cx| {
                let source = this.plugin_source_in.read(cx).value().trim().to_string();
                if source.is_empty() {
                    this.settings_error = Some("插件来源不能为空".into());
                    cx.notify();
                    return;
                }
                if !this.plugin_custom_trust_pending {
                    this.plugin_custom_trust_pending = true;
                    cx.notify();
                    return;
                }
                this.plugin_custom_trust_pending = false;
                this.plugin_custom_install_pending = true;
                this.settings_act(
                    "plugins",
                    "POST",
                    "/api/v1/plugins".into(),
                    Some(json!({ "source": source })),
                    cx,
                );
            },
        );
        col = col.child(btn_install_source);
        {
            let src_cur = self.plugin_market_source.clone();
            col = col.child(self.settings_input_el(&self.plugin_market_source_in, th));
            let mut srow = div().flex().gap_1();
            let btn_apply_src =
                self.settings_btn("plugin-market-source-apply", "应用来源", th, cx, |this, cx| {
                    let v = this
                        .plugin_market_source_in
                        .read(cx)
                        .value()
                        .trim()
                        .to_string();
                    this.plugin_market_source = if v.is_empty() { None } else { Some(v) };
                    let _ = this
                        .cmd_tx
                        .send(UiCmd::PluginMarketFetch(this.plugin_market_source.clone()));
                    cx.notify();
                });
            srow = srow.child(btn_apply_src);
            if src_cur.is_some() {
                let btn_reset_src = self.settings_btn(
                    "plugin-market-source-reset",
                    "重置来源",
                    th,
                    cx,
                    |this, cx| {
                        this.plugin_market_source = None;
                        let _ = this.cmd_tx.send(UiCmd::PluginMarketFetch(None));
                        cx.notify();
                    },
                );
                srow = srow.child(btn_reset_src);
                srow = srow.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(self.tr_text("自定义市场来源生效中")),
                );
            }
            col = col.child(srow);
        }
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("市场")));
        col = col.child(self.settings_input_el(&self.plugin_search_in, th));
        let plugin_query = self.plugin_search_in.read(cx).value().trim().to_lowercase();
        if !plugin_query.is_empty() {
            col = col.child(
                crate::packages::app_ui::src::components::ui::MenuSearch::Props {
                    modelValue: plugin_query.clone(),
                    placeholder: self.tr_text("搜索插件"),
                    ariaLabel: self.tr_text("搜索插件"),
                    divider: false,
                    activeDescendant: String::new(),
                    controls: String::new(),
                }
                .menu_search_el(),
            );
        }
        if let Some(market) = data.get("marketplace") {
            let market_arr = Self::settings_array(market, &["entries", "items", "marketplace"]);
            let market_vms: Vec<crate::packages::app_client::src::composables::usePlugins::PluginViewModel> =
                market_arr
                    .iter()
                    .map(|entry| {
                        let mid = Self::settings_pick(entry, &["id", "marketplace_id", "plugin_id"]);
                        crate::packages::app_client::src::composables::usePlugins::PluginViewModel {
                            id: mid.clone(),
                            installId: mid,
                            catalogEntry: None,
                            installedPlugin: None,
                            capability: None,
                            capabilityRequired: false,
                            capabilityUnavailable: false,
                            cloudOnly: false,
                            official: entry.get("official").and_then(Value::as_bool).unwrap_or(false),
                            displayName: Self::settings_pick(entry, &["name", "display_name", "id"]),
                            shortDescription: Self::settings_pick(
                                entry,
                                &["short_description", "description", "desc"],
                            ),
                            longDescription: None,
                            iconUrl: None,
                            updateAvailable: false,
                            updateStatus: None,
                        }
                    })
                    .collect();
            if !market_vms.is_empty() {
                col = col.child(
                    crate::packages::app_components::src::settings::plugin_marketplace::plugin_marketplace_el(
                        &market_vms,
                        &plugin_query,
                        self.locale(),
                        th,
                    ),
                );
            }
            for entry in market_arr {
                let mid = Self::settings_pick(&entry, &["id", "marketplace_id", "plugin_id"]);
                let title = Self::settings_pick(&entry, &["name", "display_name", "id"]);
                if !plugin_query.is_empty() {
                    let desc_text = Self::settings_pick(&entry, &["short_description", "description", "desc"]);
                    if !title.to_lowercase().contains(&plugin_query)
                        && !desc_text.to_lowercase().contains(&plugin_query)
                    {
                        continue;
                    }
                }
                let version = Self::settings_pick(&entry, &["version"]);
                let icon_glyph = title
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "P".to_string());
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(crate::packages::app_components::src::settings::PluginIcon::plugin_icon_el(
                        "md",
                        &icon_glyph,
                        th,
                    ))
                    .child(
                        crate::packages::app_components::src::settings::PluginRow::plugin_row_el(
                            &title,
                            (!version.is_empty()).then_some(version.as_str()),
                            None,
                            th,
                            None,
                        )
                        .flex_1()
                        .min_w_0(),
                    );
                if !mid.is_empty() {
                    let preview_id = mid.clone();
                    let preview_version = version.clone();
                    let preview_sha = entry
                        .get("sha256sum")
                        .or_else(|| entry.get("sha256"))
                        .and_then(Value::as_str)
                        .map(|s| s.to_string());
                    let market_source = self.plugin_market_source.clone();
                    let btn = self.settings_btn("plugin-preview", "预览", th, cx, move |this, cx| {
                        let mut body = json!({ "marketplaceId": preview_id });
                        if let Some(src) = &market_source {
                            body["marketplaceSource"] = Value::String(src.clone());
                        }
                        if !preview_version.is_empty() {
                            body["expectedVersion"] = Value::String(preview_version.clone());
                        }
                        if let Some(sha) = &preview_sha {
                            body["expectedSha256"] = Value::String(sha.clone());
                        }
                        this.settings_act("plugins", "POST", "/api/v1/plugins/preview".into(), Some(body), cx);
                    });
                    row = row.child(btn);
                    let install_id = mid.clone();
                    let mut body = json!({ "marketplaceId": install_id });
                    if let Some(src) = &self.plugin_market_source {
                        body["marketplaceSource"] = Value::String(src.clone());
                    }
                    if !version.is_empty() {
                        body["expectedVersion"] = Value::String(version);
                    }
                    if let Some(sha) = entry
                        .get("sha256sum")
                        .or_else(|| entry.get("sha256"))
                        .and_then(Value::as_str)
                    {
                        body["expectedSha256"] = Value::String(sha.to_string());
                    }
                    let already_installed = Self::settings_array(&plugins_data, &["plugins", "items"])
                        .iter()
                        .any(|p| {
                            Self::settings_pick(p, &["id", "plugin_id"]) == mid
                                || Self::settings_pick(p, &["catalogId", "catalog_id"]) == mid
                        });
                    if !already_installed {
                        let official =
                            entry
                                .get("distribution")
                                .and_then(|d| d.get("category"))
                                .and_then(Value::as_str)
                                == Some("official")
                                || entry.get("tier").and_then(Value::as_str) == Some("official")
                                || entry.get("official").and_then(Value::as_bool) == Some(true);
                        let trust_pending = self.plugin_trust_pending.as_deref() == Some(mid.as_str());
                        let install_label: &'static str =
                            if trust_pending { "信任并安装" } else { "安装" };
                        let mid_c = mid.clone();
                        let btn = self.settings_btn(
                            "plugin-install-market",
                            install_label,
                            th,
                            cx,
                            move |this, cx| {
                                if !official
                                    && this.plugin_trust_pending.as_deref()
                                        != Some(mid_c.as_str())
                                {
                                    this.plugin_trust_pending = Some(mid_c.clone());
                                    cx.notify();
                                    return;
                                }
                                if this.plugin_trust_pending.as_deref() == Some(mid_c.as_str()) {
                                    this.plugin_trust_pending = None;
                                }
                                if mid_c == "kimi-datasource" {
                                    this.plugin_custom_install_pending = true;
                                }
                                this.settings_act(
                                    "plugins",
                                    "POST",
                                    "/api/v1/plugins".into(),
                                    Some(body.clone()),
                                    cx,
                                );
                            },
                        );
                        row = row.child(btn);
                    }
                }
                if !mid.is_empty() && self.plugin_trust_pending.as_deref() == Some(mid.as_str()) {
                    let src_label = {
                        let s = Self::settings_pick(&entry, &["source"]);
                        if s.is_empty() { mid.clone() } else { s }
                    };
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(tr_fmt_named(
                                self.locale(),
                                "「{name}」为第三方插件（{source}）。插件可以访问您的本地环境与工具，请仅安装您信任的插件。",
                                &[
                                    ("name", title.clone()),
                                    ("source", src_label),
                                ],
                            )),
                    );
                }
                col = col.child(row);
            }
        }
        content.child(col)
    }

    pub fn settings_skills(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.skills_session")));
        let skill_entries: Vec<crate::packages::app_components::src::dialogs::SkillsDialog::SkillEntry> =
            Self::settings_array(data, &["skills", "items"])
                .into_iter()
                .map(|sk| {
                    let name = Self::settings_pick(&sk, &["name", "id"]);
                    let description = Self::settings_pick(&sk, &["description", "desc"]);
                    let path = Self::settings_pick(&sk, &["path"]);
                    let source = Self::settings_pick(&sk, &["source"]);
                    let ws_dir = Self::settings_pick(&sk, &["workspaceDir", "workspace_dir"]);
                    let cmd = crate::packages::app_components::src::dialogs::SkillsDialog::skill_command(&source, &name);
                    crate::packages::app_components::src::dialogs::SkillsDialog::SkillEntry {
                        skill: crate::packages::app_core::src::api::types::AppSkill {
                            name,
                            description,
                            path: path.clone(),
                            source: source.clone(),
                            workspaceDir: ws_dir,
                        },
                        command: cmd,
                        source_label: (!source.is_empty()).then_some(source),
                        can_reveal: !path.is_empty(),
                    }
                })
                .collect();
        if !skill_entries.is_empty() {
            col = col.child(
                crate::packages::app_components::src::dialogs::SkillsDialog::skills_dialog_el(
                    &skill_entries,
                    "",
                    th,
                ),
            );
        }
        if let Some(err) = data.get("error").and_then(Value::as_str) {
            return content.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child(err.to_string()),
            );
        }
        let sid = self.selected.clone().unwrap_or_default();
        for entry in Self::settings_array(data, &["skills", "items"]) {
            let name = Self::settings_pick(&entry, &["name", "id"]);
            let desc = Self::settings_pick(&entry, &["description", "summary"]);
            let source = Self::settings_pick(&entry, &["source", "origin"]);
            let cmd = crate::packages::app_components::src::dialogs::SkillsDialog::skill_command(&source, &name);
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_size(px(12.)).text_color(th.text).child(name.clone()))
                                .child(div().text_size(px(11.)).font_family(code_font_name()).text_color(th.faint).child(cmd)),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(desc),
                        ),
                );
            if !name.is_empty() && !sid.is_empty() {
                let skill_name = name.clone();
                let skill_sid = sid.clone();
                let btn = self.settings_btn("skill-activate", "激活", th, cx, move |this, cx| {
                    this.settings_act(
                        "skills",
                        "POST",
                        format!(
                            "/api/v1/sessions/{}/skills/{}:activate",
                            url_escape_segment(&skill_sid),
                            url_escape_segment(&skill_name)
                        ),
                        Some(json!({ "prompt_id": promptId::newPromptId() })),
                        cx,
                    );
                });
                row = row.child(btn);
            }
            col = col.child(row);
        }
        content.child(col)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginsPanelRow {
    pub id: String,
    pub display_name: String,
    pub short_description: Option<String>,
    pub installed_id: Option<String>,
}

pub trait PluginsPanelHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn toast(&mut self, variant: &str, title: &str, message: Option<&str>);
    fn pick_path(&mut self, _kind: &str) -> Option<String> {
        None
    }
    fn install_source(&mut self, _source: &str) -> Result<Option<(String, String)>, String> {
        Ok(None)
    }
    fn authorize_plugin(&mut self, _id: &str) {}
    fn set_marketplace_source(&mut self, _source: Option<&str>) {}
    fn reload_plugins(&mut self) -> Option<AppPluginReloadSummary> {
        None
    }
    fn check_updates(&mut self) -> Option<(usize, Option<String>)> {
        Some((0, None))
    }
}

pub struct DesktopPluginsPanelHost<'a> {
    pub shelf: &'a mut crate::packages::app_client::src::composables::usePlugins::PluginsShelfState,
    pub commands: DesktopCommandSender,
    pub pick_plugin_path: &'a mut dyn FnMut(&str) -> Option<String>,
    pub show_toast: &'a mut dyn FnMut(&str, &str, Option<&str>),
    pub persist_source: &'a mut dyn FnMut(Option<&str>),
    pub locale: Locale,
}

impl PluginsPanelHost for DesktopPluginsPanelHost<'_> {
    fn translate(&self, key: &str) -> String { t(self.locale, key).to_string() }
    fn toast(&mut self, variant: &str, title: &str, message: Option<&str>) { (self.show_toast)(variant, title, message); }
    fn pick_path(&mut self, kind: &str) -> Option<String> { (self.pick_plugin_path)(kind) }
    fn install_source(&mut self, source: &str) -> Result<Option<(String, String)>, String> {
        use super::PluginActions::plugin_rpc;
        use crate::packages::app_client::src::composables::usePlugins::{busy_key, DesktopPluginsApi, CUSTOM_INSTALL_ROW_ID};
        let key = busy_key(CUSTOM_INSTALL_ROW_ID, "install");
        if self.shelf.busy.get(&key) == Some(&true) { return Err("plugin installation is already running".into()); }
        self.shelf.busy.insert(key.clone(), true); self.shelf.row_errors.remove(CUSTOM_INSTALL_ROW_ID);
        let result = plugin_rpc("installPlugin", json!([source])).and_then(|installed| {
            let id = installed["id"].as_str().filter(|id| !id.is_empty()).ok_or("installed plugin requires id")?.to_string();
            let name = installed["displayName"].as_str().unwrap_or(&id).to_string(); Ok(Some((id, name)))
        });
        self.shelf.busy.remove(&key);
        match &result { Ok(_) => self.shelf.refresh(&DesktopPluginsApi, true), Err(error) => { self.shelf.row_errors.insert(CUSTOM_INSTALL_ROW_ID.into(), error.clone()); } }
        result
    }
    fn authorize_plugin(&mut self, id: &str) {
        use super::PluginActions::PluginActionsHost;
        let mut host = super::PluginActions::DesktopPluginActionsHost { state: self.shelf.list_state_view(), marketplace_source: self.shelf.marketplace_source.clone(), command_sender: Some(self.commands.clone()) };
        host.authorize_plugin(id);
        self.shelf.row_errors = host.state.row_errors;
    }
    fn set_marketplace_source(&mut self, source: Option<&str>) {
        self.shelf.marketplace_source = source.map(str::trim).filter(|source| !source.is_empty()).map(str::to_string);
        self.shelf.catalog_error = None;
        (self.persist_source)(self.shelf.marketplace_source.as_deref());
        self.shelf.refresh(&crate::packages::app_client::src::composables::usePlugins::DesktopPluginsApi, true);
    }
    fn reload_plugins(&mut self) -> Option<AppPluginReloadSummary> {
        if self.shelf.reloading { return None; }
        self.shelf.reloading = true;
        let result = super::PluginActions::plugin_rpc("reloadPlugins", json!([])).and_then(|value| {
            let ids = |key: &str| -> Result<Vec<String>, String> {
                value[key].as_array().ok_or_else(|| format!("plugin reload response requires {key}"))?.iter()
                    .map(|id| id.as_str().map(str::to_string).ok_or_else(|| format!("plugin reload {key} requires plugin ids"))).collect()
            };
            let summary = AppPluginReloadSummary { added: ids("added")?, removed: ids("removed")?,
                errors: value["errors"].as_array().ok_or("plugin reload response requires errors")?.clone() };
            if summary.errors.iter().any(|error| !error["id"].is_string() || !error["message"].is_string()) { return Err("plugin reload errors require id and message".into()); }
            self.shelf.last_reload_summary = Some(value);
            self.shelf.refresh(&crate::packages::app_client::src::composables::usePlugins::DesktopPluginsApi, true);
            Ok(summary)
        });
        self.shelf.reloading = false;
        match result { Ok(summary) => Some(summary), Err(error) => { self.shelf.error = Some(error); None } }
    }
    fn check_updates(&mut self) -> Option<(usize, Option<String>)> {
        if self.shelf.checking_updates { return None; }
        self.shelf.checking_updates = true;
        let result = super::PluginActions::plugin_rpc("checkPluginUpdates", json!([])).and_then(|value| {
            use crate::packages::app_client::src::composables::usePlugins::UpdateStatus;
            let updates = value.as_array().ok_or("plugin update response requires an array")?;
            let mut next = std::collections::HashMap::new();
            for update in updates {
                let id = update["id"].as_str().filter(|id| !id.is_empty()).ok_or("plugin update requires id")?;
                let available = update["updateAvailable"].as_bool().ok_or("plugin update requires updateAvailable")?;
                next.insert(id.to_string(), UpdateStatus { updateAvailable: Some(available) });
            }
            let available = updates.iter().filter(|update| update["updateAvailable"].as_bool() == Some(true)).count();
            let failed = updates.iter().find(|update| update["checkFailed"].as_bool() == Some(true))
                .map(|update| update["errorMessage"].as_str().unwrap_or_default().to_string());
            self.shelf.updates_by_id = next;
            Ok((available, failed))
        });
        self.shelf.checking_updates = false;
        match result { Ok(summary) => Some(summary), Err(error) => { self.shelf.error = Some(error); None } }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PluginsPanelController {
    pub active_view: String,
    pub selected_row_id: Option<String>,
    pub details_return_row_id: Option<String>,
    pub search: String,
    pub custom_open: bool,
    pub custom_source: String,
    pub custom_busy: bool,
    pub custom_error: Option<String>,
    pub source_open: bool,
    pub source_input: String,
    pub marketplace_source: Option<String>,
    pub loading: bool,
    pub marketplace_rows: Vec<PluginsPanelRow>,
    pub installed_rows: Vec<PluginsPanelRow>,
}

impl PluginsPanelController {
    pub fn new(initial_view: &str) -> Self {
        Self {
            active_view: if initial_view == "installed" {
                "installed".to_string()
            } else {
                "marketplace".to_string()
            },
            ..Default::default()
        }
    }

    pub fn open_initial_details(&mut self, plugin_id: &str) -> bool {
        let found = self
            .marketplace_rows
            .iter()
            .find(|r| r.id == plugin_id)
            .cloned();
        if let Some(row) = found {
            self.open_details(&row);
            true
        } else {
            false
        }
    }

    pub fn selection_id(row: &PluginsPanelRow, view: &str) -> String {
        if view == "installed" {
            row.installed_id.clone().unwrap_or_else(|| row.id.clone())
        } else {
            row.id.clone()
        }
    }

    pub fn select_view(&mut self, value: &str) {
        self.active_view = if value == "installed" {
            "installed".to_string()
        } else {
            "marketplace".to_string()
        };
    }

    pub fn matches_search(&self, row: &PluginsPanelRow) -> bool {
        let query = self.search.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        row.display_name.to_lowercase().contains(&query)
            || row
                .short_description
                .as_deref()
                .map(|d| d.to_lowercase().contains(&query))
                .unwrap_or(false)
    }

    pub fn browse_custom_folder(&mut self, host: &mut dyn PluginsPanelHost) {
        if let Some(picked) = host.pick_path("directory") {
            self.custom_source = picked;
        }
    }

    pub fn browse_marketplace_source(&mut self, host: &mut dyn PluginsPanelHost) {
        if let Some(picked) = host.pick_path("file") {
            self.source_input = picked;
        }
    }

    pub fn submit_custom(&mut self, host: &mut dyn PluginsPanelHost) {
        let source = self.custom_source.trim().to_string();
        if source.is_empty() || self.custom_busy {
            return;
        }
        self.custom_busy = true;
        self.custom_error = None;
        match host.install_source(&source) {
            Ok(installed) => {
                if let Some((id, display_name)) = installed {
                    if id == "kimi-datasource" {
                        let title = host.translate("settings.plugins.quotaNotice").replace("{name}", &display_name);
                        host.toast("info", &title, None);
                    }
                    host.authorize_plugin(&id);
                }
                self.custom_source.clear();
                self.custom_open = false;
                self.active_view = "installed".to_string();
                self.selected_row_id = None;
            }
            Err(err) => {
                self.custom_error = Some(err);
            }
        }
        self.custom_busy = false;
    }

    pub fn open_custom_dialog(&mut self) {
        self.custom_error = None;
        self.custom_open = true;
    }

    pub fn open_source_dialog(&mut self) {
        self.source_input = self.marketplace_source.clone().unwrap_or_default();
        self.source_open = true;
    }

    pub fn submit_source(&mut self, host: &mut dyn PluginsPanelHost) {
        if self.loading {
            return;
        }
        let next = self.source_input.trim().to_string();
        host.set_marketplace_source(Some(&next));
        self.marketplace_source = if next.is_empty() { None } else { Some(next) };
        self.source_open = false;
    }

    pub fn reset_source(&mut self, host: &mut dyn PluginsPanelHost) {
        if self.loading {
            return;
        }
        self.source_input.clear();
        host.set_marketplace_source(None);
        self.marketplace_source = None;
        self.source_open = false;
    }

    pub fn run_reload(&self, host: &mut dyn PluginsPanelHost) {
        let Some(summary) = host.reload_plugins() else { return; };
        if !summary.errors.is_empty() {
            let title = host.translate("settings.plugins.reloadErrors").replace("{count}", &summary.errors.len().to_string());
            let message = summary.errors.iter().map(|error| format!("{}: {}", error["id"].as_str().unwrap_or_default(), error["message"].as_str().unwrap_or_default())).collect::<Vec<_>>().join("; ");
            host.toast("danger", &title, Some(&message));
        } else {
            let title = host.translate("settings.plugins.reloadSuccess").replace("{added}", &summary.added.len().to_string()).replace("{removed}", &summary.removed.len().to_string());
            host.toast("success", &title, None);
        }
    }

    pub fn run_check_updates(&self, host: &mut dyn PluginsPanelHost) {
        let Some((available, failed_msg)) = host.check_updates() else { return; };
        if available > 0 {
            let title = host.translate("settings.plugins.updatesFound").replace("{count}", &available.to_string());
            host.toast("info", &title, None);
        } else if let Some(message) = failed_msg {
            let title = host.translate("settings.plugins.updatesCheckError").replace("{message}", &message);
            host.toast("danger", &title, None);
        } else {
            host.toast("success", &host.translate("settings.plugins.updatesUpToDate"), None);
        }
    }

    pub fn open_details(&mut self, row: &PluginsPanelRow) {
        self.details_return_row_id = Some(row.id.clone());
        self.custom_open = false;
        self.selected_row_id = Some(Self::selection_id(row, &self.active_view));
    }

    pub fn close_details(&mut self) -> Option<String> {
        self.selected_row_id = None;
        self.details_return_row_id.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        reload: Option<AppPluginReloadSummary>, updates: Option<(usize, Option<String>)>,
        toasts: Vec<(String, String, Option<String>)>, installed: Option<(String, String)>, authorized: Vec<String>,
    }
    impl PluginsPanelHost for Host {
        fn translate(&self, key: &str) -> String { match key {
            "settings.plugins.reloadSuccess" => "{added} added, {removed} removed",
            "settings.plugins.reloadErrors" => "{count} errors",
            "settings.plugins.updatesFound" => "{count} updates",
            "settings.plugins.updatesCheckError" => "check failed: {message}",
            "settings.plugins.quotaNotice" => "{name} uses quota",
            _ => key,
        }.into() }
        fn toast(&mut self, variant: &str, title: &str, message: Option<&str>) { self.toasts.push((variant.into(), title.into(), message.map(str::to_string))); }
        fn reload_plugins(&mut self) -> Option<AppPluginReloadSummary> { self.reload.clone() }
        fn check_updates(&mut self) -> Option<(usize, Option<String>)> { self.updates.clone() }
        fn install_source(&mut self, _source: &str) -> Result<Option<(String, String)>, String> { Ok(self.installed.clone()) }
        fn authorize_plugin(&mut self, id: &str) { self.authorized.push(id.into()); }
    }

    #[core::prelude::v1::test]
    fn panel_actions_include_reload_and_update_results_in_copy() {
        let panel = PluginsPanelController::new("installed");
        let mut host = Host { reload: Some(AppPluginReloadSummary { added: vec!["a".into(), "b".into()], removed: vec!["c".into()], ..Default::default() }), updates: Some((3, None)), ..Default::default() };
        panel.run_reload(&mut host); panel.run_check_updates(&mut host);
        assert_eq!(host.toasts, vec![("success".into(), "2 added, 1 removed".into(), None), ("info".into(), "3 updates".into(), None)]);
        host.reload = Some(AppPluginReloadSummary { errors: vec![json!({ "id": "a", "message": "invalid" }), json!({ "id": "b", "message": "missing" })], ..Default::default() });
        host.updates = Some((0, Some("offline".into())));
        panel.run_reload(&mut host); panel.run_check_updates(&mut host);
        assert_eq!(host.toasts[2], ("danger".into(), "2 errors".into(), Some("a: invalid; b: missing".into())));
        assert_eq!(host.toasts[3], ("danger".into(), "check failed: offline".into(), None));
    }

    #[core::prelude::v1::test]
    fn custom_install_includes_plugin_name_and_authorizes() {
        let mut panel = PluginsPanelController::new("marketplace"); panel.custom_source = "plugin-source".into(); panel.custom_open = true;
        let mut host = Host { installed: Some(("kimi-datasource".into(), "Data source".into())), ..Default::default() };
        panel.submit_custom(&mut host);
        assert_eq!(host.toasts, vec![("info".into(), "Data source uses quota".into(), None)]);
        assert_eq!(host.authorized, vec!["kimi-datasource"]);
        assert_eq!(panel.active_view, "installed"); assert!(!panel.custom_open); assert!(panel.custom_source.is_empty());
    }
}
