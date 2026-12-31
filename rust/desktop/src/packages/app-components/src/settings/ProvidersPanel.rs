//! Desktop methods ported from settings/ProvidersPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::packages::app_core::src::lib::provider_form::MANAGED_KIMI_CODE_PROVIDER_ID;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn cc_upstream(&self, alias: &str) -> String {
        self.cc_config_models
            .get(alias)
            .and_then(|m| m.get("model"))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .unwrap_or_else(|| alias.to_string())
    }

    pub fn settings_providers(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        let btn_refresh_all =
            self.settings_btn("providers-refresh-all", "刷新全部模型", th, cx, |this, cx| {
                this.settings_act("providers", "POST", "/api/v1/providers:refresh".into(), Some(json!({})), cx);
            });
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.providers")))
                .child(div().flex_1())
                .child(btn_refresh_all),
        );
        let providers_data = data.get("providers").cloned().unwrap_or(Value::Null);
        let mut provider_entries = Self::settings_array(&providers_data, &["items", "providers"]);
        provider_entries.sort_by(|a, b| {
            Self::settings_pick(a, &["id"]).cmp(&Self::settings_pick(b, &["id"]))
        });
        let managed_in_list = provider_entries
            .iter()
            .any(|e| Self::settings_pick(e, &["id"]) == MANAGED_KIMI_CODE_PROVIDER_ID);
        let catalog_entries: Vec<Value> = data
            .get("catalog")
            .map(|c| Self::settings_array(c, &["items", "providers", "catalog"]))
            .unwrap_or_default();
        let preset_icon_of = |catalog_id: &str| -> Option<&'static str> {
            match catalog_id {
                "kimi-for-coding" | "kimi-code-plan-cn" | "kimi-code-plan-global"
                | "kimi-for-coding-global" => Some("kimi"),
                "zai-coding-plan" => Some("zai"),
                "zhipuai-coding-plan" => Some("zhipu"),
                "deepseek" => Some("deepseek"),
                "minimax-coding-plan" | "minimax-cn-coding-plan" => Some("minimax"),
                "alibaba-coding-plan" | "alibaba-coding-plan-cn" => Some("qwen"),
                _ => None,
            }
        };
        let clean_catalog_name = |name: &str| -> String {
            let mut stripped = String::new();
            let mut chars = name.chars();
            while let Some(c) = chars.next() {
                if c == '(' {
                    for c2 in chars.by_ref() {
                        if c2 == ')' {
                            break;
                        }
                    }
                    stripped.push(' ');
                } else {
                    stripped.push(c);
                }
            }
            let filtered: String = stripped
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == ' ')
                .collect();
            filtered.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let host_of = |url: &str| -> String {
            let trimmed = url.trim();
            let lower = trimmed.to_ascii_lowercase();
            let (default_port, after_scheme) = if lower.starts_with("https://") {
                (":443", &trimmed["https://".len()..])
            } else if lower.starts_with("http://") {
                (":80", &trimmed["http://".len()..])
            } else {
                ("", trimmed)
            };
            let host = after_scheme
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("")
                .to_lowercase();
            if !default_port.is_empty() {
                host.strip_suffix(default_port).unwrap_or(&host).to_string()
            } else {
                host
            }
        };
        let brand_icon_of = |pid: &str, pbase: &str| -> Option<&'static str> {
            if pid == MANAGED_KIMI_CODE_PROVIDER_ID {
                return Some("kimi");
            }
            if let Some(icon) = preset_icon_of(pid) {
                return Some(icon);
            }
            for cand in &catalog_entries {
                let cid = Self::settings_pick(cand, &["id", "catalog_id"]);
                let Some(icon) = preset_icon_of(&cid) else {
                    continue;
                };
                let cname = Self::settings_pick(cand, &["name"]);
                if !cname.is_empty() && clean_catalog_name(&cname) == pid {
                    return Some(icon);
                }
            }
            if pbase.trim().is_empty() {
                return None;
            }
            let phost = host_of(pbase);
            if phost.is_empty() {
                return None;
            }
            for cand in &catalog_entries {
                let cid = Self::settings_pick(cand, &["id", "catalog_id"]);
                let Some(icon) = preset_icon_of(&cid) else {
                    continue;
                };
                let cbase = Self::settings_pick(cand, &["baseUrl", "base_url"]);
                if !cbase.is_empty() && host_of(&cbase) == phost {
                    return Some(icon);
                }
            }
            None
        };
        for entry in provider_entries {
            if Self::settings_pick(&entry, &["id"]) == MANAGED_KIMI_CODE_PROVIDER_ID {
                continue;
            }
            let id = Self::settings_pick(&entry, &["id", "provider_id"]);
            let title = Self::settings_pick(&entry, &["display_name", "name", "id"]);
            let ty = Self::settings_pick(&entry, &["type"]);
            let base_url = Self::settings_pick(&entry, &["base_url"]);
            let models_count = data
                .get("config")
                .and_then(|c| c.get("models"))
                .and_then(Value::as_object)
                .map(|obj| {
                    obj.values()
                        .filter(|m| m.get("provider").and_then(Value::as_str) == Some(id.as_str()))
                        .count()
                })
                .unwrap_or_else(|| {
                    entry
                        .get("models")
                        .and_then(Value::as_array)
                        .map(|a| a.len())
                        .unwrap_or(0)
                });
            let brand_icon = brand_icon_of(&id, &base_url);
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    crate::packages::app_components::src::settings::ProviderBrandIcon::provider_brand_icon_with_brand_el(
                        &id,
                        brand_icon,
                        th,
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(12.)).text_color(th.text).child(title.clone()))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(format!(
                                    "{}{} · {} 个模型",
                                    ty,
                                    if base_url.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" · {base_url}")
                                    },
                                    models_count
                                )),
                        ),
                );
            let is_managed = id == MANAGED_KIMI_CODE_PROVIDER_ID;
            if is_managed {
                row = row.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(th.accent_soft)
                        .text_size(px(11.))
                        .text_color(th.text)
                        .child(self.tr_text("托管订阅")),
                );
            }
            if !id.is_empty() && !is_managed {
                let edit_id = id.clone();
                let btn = self.settings_btn("provider-edit", "编辑", th, cx, move |this, cx| {
                    this.provider_detail_for = Some(edit_id.clone());
                    let _ = this
                        .cmd_tx
                        .send(UiCmd::SettingsFetch(format!("provider_detail:{edit_id}")));
                    this.status = "正在加载提供商详情…".into();
                    cx.notify();
                });
                row = row.child(btn);
                let delete_id = id.clone();
                let del_label = if self.provider_delete_confirm.as_deref() == Some(id.as_str()) {
                    "确认删除?"
                } else {
                    "删除"
                };
                let btn = self.settings_btn("provider-delete", del_label, th, cx, move |this, cx| {
                    if this.provider_delete_confirm.as_deref() == Some(delete_id.as_str()) {
                        this.provider_delete_confirm = None;
                        this.settings_act(
                            "providers",
                            "DELETE",
                            format!("/api/v1/providers/{}", url_escape_segment(&delete_id)),
                            None,
                            cx,
                        );
                    } else {
                        this.provider_delete_confirm = Some(delete_id.clone());
                        cx.notify();
                    }
                });
                row = row.child(btn);
            }
            col = col.child(row);
        }
        {
            let managed_label = if managed_in_list {
                let acct = crate::packages::app_components::src::settings::ManagedProviderView::account_name(
                    Some(self.auth_nickname.as_str()),
                    None,
                );
                if acct.is_empty() {
                    "Kimi 订阅（托管）".to_string()
                } else {
                    format!("Kimi 订阅（托管）· {acct}")
                }
            } else {
                "Kimi 订阅（托管）· 未登录".to_string()
            };
            let mut mrow = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    crate::packages::app_components::src::settings::ProviderBrandIcon::provider_brand_icon_with_brand_el(
                        "Kimi",
                        Some("kimi"),
                        th,
                    ),
                )
                .child(
                    crate::packages::app_components::src::settings::ManagedProviderView::managed_provider_view_el(
                        &managed_label,
                        th,
                    )
                    .flex_1()
                    .min_w_0()
                    .border(px(0.))
                    .bg(rgba(0))
                    .p(px(0.)),
                );
            if managed_in_list {
                mrow = mrow.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(th.accent_soft)
                        .text_size(px(11.))
                        .text_color(th.text)
                        .child(self.tr_text("托管订阅")),
                );
            } else {
                mrow = mrow.child(self.settings_btn("provider-managed-login", "登录", th, cx, |this, cx| {
                    this.open_settings_section("account", cx);
                }));
            }
            col = col.child(mrow);
            if managed_in_list {
                let managed_models: Vec<String> = data
                    .get("config")
                    .and_then(|c| c.get("models"))
                    .and_then(Value::as_object)
                    .map(|obj| {
                        obj.values()
                            .filter(|m| {
                                m.get("provider").and_then(Value::as_str)
                                    == Some(MANAGED_KIMI_CODE_PROVIDER_ID)
                            })
                            .filter_map(|m| {
                                let name = m.get("model").and_then(Value::as_str)?;
                                let ctx = m
                                    .get("max_context_size")
                                    .and_then(Value::as_i64)
                                    .unwrap_or(0);
                                let suffix = if ctx > 0 {
                                    format!(
                                        " {}",
                                        crate::packages::app_components::src::settings::ManagedProviderView::format_context(
                                            &ctx.to_string()
                                        )
                                    )
                                } else {
                                    String::new()
                                };
                                Some(format!("{name}{suffix}"))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !managed_models.is_empty() {
                    col = col.child(
                        crate::packages::app_components::src::settings::ProviderModelTable::provider_model_table_el(
                            &managed_models,
                            th,
                        ),
                    );
                }
                let btn_refresh_oauth = self.settings_btn(
                    "providers-refresh-oauth",
                    "刷新 OAuth 模型",
                    th,
                    cx,
                    |this, cx| {
                        this.settings_act(
                            "providers",
                            "POST",
                            "/api/v1/providers:refresh_oauth".into(),
                            Some(json!({})),
                            cx,
                        );
                    },
                );
                col = col.child(btn_refresh_oauth);
            }
        }
        // Create form
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("预设（目录）")));
        {
            let mut preset_row = div().flex().flex_wrap().gap_1();
            for (pix, preset_id) in [
                "kimi-for-coding",
                "kimi-code-plan-global",
                "zai-coding-plan",
                "zhipuai-coding-plan",
                "deepseek",
                "minimax-coding-plan",
                "minimax-cn-coding-plan",
                "alibaba-coding-plan",
                "alibaba-coding-plan-cn",
            ]
            .iter()
            .enumerate()
            {
                let preset_owned = preset_id.to_string();
                preset_row = preset_row.child(
                    div()
                        .id(("provider-preset", pix))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .hover(|d| d.bg(th.hover))
                        .child(preset_owned.clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.catalog_import_for = Some(preset_owned.clone());
                                this.status = tr_fmt_named(this.locale(), "已选择预设 {preset_owned}，请在下方目录导入区填写并确认", &[("preset_owned", (preset_owned).to_string())]);
                                cx.notify();
                            }),
                        ),
                );
            }
            col = col.child(preset_row);
        }
        col = col.child(
            crate::packages::app_components::src::settings::ProviderForm::provider_form_el(
                &self.tr_text("新建提供商"),
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        crate::packages::app_components::src::settings::ProviderBrandIcon::provider_brand_icon_el(
                            "kimi",
                            th,
                        ),
                    )
                    .child(
                        crate::packages::app_components::src::settings::AddProviderPage::add_provider_page_el(
                            &self.tr_text("新建提供商"),
                            crate::packages::app_components::src::settings::provider_model_advanced_dialog::provider_model_advanced_dialog_el(
                                &self.tr_text("高级模型设置"),
                                div().into_any_element(),
                                th,
                            )
                            .into_any_element(),
                            th,
                        ),
                    )
                    .into_any_element(),
                th,
            ),
        );
        if let Some(edit_id_now) = self.provider_editing.clone() {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(self.tr_text("ID")),
                    )
                    .child(
                        crate::packages::app_components::src::settings::ProviderIdField::provider_id_field_el(
                            &edit_id_now,
                            false,
                            th,
                        ),
                    ),
            );
        } else {
            col = col.child(self.settings_input_el(&self.provider_id_in, th));
        }
        col = col.child(self.settings_input_el(&self.provider_name_in, th));
        col = col.child(self.settings_input_el(&self.provider_type_in, th));
        col = col.child(self.settings_input_el(&self.provider_url_in, th));
        col = col.child(self.settings_input_el(&self.provider_key_in, th));
        col = col.child(self.settings_input_el(&self.provider_models_in, th));
        col = col.child(self.settings_input_el(&self.provider_key_env_in, th));
        col = col.child(self.settings_input_el(&self.provider_default_model_in, th));
        col = col.child(self.settings_input_el(&self.provider_headers_in, th));
        col = col.child(self.settings_input_el(&self.provider_env_in, th));
        col = col.child(self.settings_input_el(&self.provider_models_json_in, th));
        col = col.child(self.settings_input_el(&self.provider_maxctx_in, th));
        let btn_fetch_models = self.settings_btn("provider-fetch-models", "拉取模型列表", th, cx, |this, cx| {
            let ty = this.provider_type_in.read(cx).value().trim().to_string();
            let type_value = if ty.is_empty() {
                "openai".to_string()
            } else {
                ty
            };
            if type_value == "vertexai" {
                this.settings_error = Some(this.tr_text("该类型不支持拉取模型列表"));
                cx.notify();
                return;
            }
            let base_url = this.provider_url_in.read(cx).value().trim().to_string();
            let effective_base = if base_url.is_empty() {
                match type_value.as_str() {
                    "anthropic" => "https://api.anthropic.com".to_string(),
                    "google-genai" => "https://generativelanguage.googleapis.com".to_string(),
                    "openai" | "openai_responses" => "https://api.openai.com/v1".to_string(),
                    _ => String::new(),
                }
            } else {
                base_url
            };
            if effective_base.is_empty() {
                this.settings_error = Some(this.tr_text("请先填写 Base URL"));
                cx.notify();
                return;
            }
            let api_key = this.provider_key_in.read(cx).value().trim().to_string();
            let req_val = json!({
                "type": type_value,
                "baseUrl": effective_base,
                "apiKey": api_key,
            });
            if crate::apps::desktop::src::main::system::provider_models_fetch::as_provider_models_fetch_request(&req_val).is_none() {
                this.settings_error = Some(this.tr_text("模型列表请求参数无效"));
                cx.notify();
                return;
            }
            this.provider_models_gen += 1;
            let fetch_gen = this.provider_models_gen;
            let _ = this.cmd_tx.send(UiCmd::FetchProviderModels(
                type_value,
                effective_base,
                api_key,
                fetch_gen,
            ));
            this.status = "正在拉取模型列表…".into();
            cx.notify();
        });
        col = col.child(btn_fetch_models);
        let create_label = if self.provider_editing.is_some() {
            "保存修改"
        } else {
            "添加提供商"
        };
        let btn_create = self.settings_btn("provider-create", create_label, th, cx, |this, cx| {
            let models_json_text = this.provider_models_json_in.read(cx).value().trim().to_string();
            let mut models: Vec<Value> = Vec::new();
            if !models_json_text.is_empty() {
                match serde_json::from_str::<Value>(&models_json_text) {
                    Ok(Value::Array(arr)) => {
                        for entry in &arr {
                            let model_name = entry
                                .get("model")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim();
                            if model_name.is_empty() {
                                this.settings_error = Some("模型 ID 不能为空".into());
                                cx.notify();
                                return;
                            }
                            let ctx_ok = match entry
                                .get("max_context_size")
                                .or_else(|| entry.get("maxContextSize"))
                            {
                                Some(Value::Number(n)) => n.as_i64().map(|v| v >= 1).unwrap_or(false),
                                Some(Value::String(s)) => {
                                    s.trim().parse::<i64>().map(|v| v >= 1).unwrap_or(false)
                                }
                                _ => false,
                            };
                            if !ctx_ok {
                                this.settings_error = Some("模型上下文大小无效（须为 ≥1 的整数）".into());
                                cx.notify();
                                return;
                            }
                        }
                        models = arr;
                    }
                    _ => {
                        this.settings_error = Some(this.tr_text("模型表 JSON 无效（须为数组）"));
                        cx.notify();
                        return;
                    }
                }
            } else {
                let maxctx_text = this.provider_maxctx_in.read(cx).value().trim().to_string();
                if maxctx_text.is_empty() {
                    this.settings_error = Some("模型上下文大小不能为空".into());
                    cx.notify();
                    return;
                }
                let maxctx: i64 = match maxctx_text.parse() {
                    Ok(v) if v >= 1 => v,
                    _ => {
                        this.settings_error = Some("模型上下文大小无效（须为 ≥1 的整数）".into());
                        cx.notify();
                        return;
                    }
                };
                for m in this.provider_models_in.read(cx).value().split(',') {
                    let m = m.trim();
                    if !m.is_empty() {
                        models.push(json!({ "model": m, "max_context_size": maxctx }));
                    }
                }
            }
            let ty = this.provider_type_in.read(cx).value().trim().to_string();
            let type_value = if ty.is_empty() { "openai".to_string() } else { ty };
            let display_name = this.provider_name_in.read(cx).value().trim().to_string();
            let base_url = this.provider_url_in.read(cx).value().trim().to_string();
            let api_key = this.provider_key_in.read(cx).value().trim().to_string();
            if this.provider_editing.is_none() {
                if display_name.is_empty() {
                    this.settings_error = Some(this.tr_text("提供商名称不能为空"));
                    cx.notify();
                    return;
                }
                if api_key.is_empty() {
                    this.settings_error = Some(this.tr_text("新建提供商必须填写 API Key"));
                    cx.notify();
                    return;
                }
            }
            {
                let key_env_v = this.provider_key_env_in.read(cx).value().trim().to_string();
                if !api_key.is_empty() && !key_env_v.is_empty() {
                    this.settings_error = Some(this.tr_text("API Key 与 API Key 环境变量不能同时填写"));
                    cx.notify();
                    return;
                }
            }
            if base_url.is_empty() {
                this.settings_error = Some("Base URL 不能为空".into());
                cx.notify();
                return;
            }
            if models.is_empty() {
                this.settings_error = Some("至少需要一个模型".into());
                cx.notify();
                return;
            }
            {
                let def_model_v = this.provider_default_model_in.read(cx).value().trim().to_string();
                if !def_model_v.is_empty() {
                    let in_list = models
                        .iter()
                        .any(|m| m.get("model").and_then(Value::as_str) == Some(def_model_v.as_str()));
                    if !in_list {
                        this.settings_error = Some("默认模型必须在模型列表内".into());
                        cx.notify();
                        return;
                    }
                }
            }
            if let Some(edit_id) = this.provider_editing.clone() {
                let mut body = json!({ "type": type_value, "models": models });
                if !display_name.is_empty() {
                    body["display_name"] = Value::String(if display_name == edit_id {
                        String::new()
                    } else {
                        display_name
                    });
                }
                if !base_url.is_empty() {
                    body["base_url"] = Value::String(base_url);
                }
                if !api_key.is_empty() {
                    body["api_key"] = Value::String(api_key);
                } else if this.provider_edit_had_key {
                    body["api_key"] = Value::String(String::new());
                }
                {
                    let key_env = this.provider_key_env_in.read(cx).value().trim().to_string();
                    if !key_env.is_empty() {
                        body["api_key_env"] = Value::String(key_env);
                    }
                    let def_model = this.provider_default_model_in.read(cx).value().trim().to_string();
                    if !def_model.is_empty() {
                        body["default_model"] = Value::String(def_model);
                    } else if this.provider_edit_had_default {
                        body["default_model"] = Value::Null;
                    }
                    {
                        let kv_obj = |text: &str| -> Value {
                            let mut obj = serde_json::Map::new();
                            for line in text.lines() {
                                let line = line.trim();
                                if line.is_empty() {
                                    continue;
                                }
                                if let Some((k, v)) = line.split_once('=') {
                                    obj.insert(k.trim().to_string(), Value::String(v.trim().to_string()));
                                }
                            }
                            Value::Object(obj)
                        };
                        let headers_text = this.provider_headers_in.read(cx).value().to_string();
                        if !headers_text.trim().is_empty() {
                            body["custom_headers"] = kv_obj(&headers_text);
                        } else if this.provider_edit_had_headers {
                            body["custom_headers"] = json!({});
                        }
                        let env_text = this.provider_env_in.read(cx).value().to_string();
                        if !env_text.trim().is_empty() {
                            body["env"] = kv_obj(&env_text);
                        } else if this.provider_edit_had_env {
                            body["env"] = json!({});
                        }
                    }
                }
                this.settings_act(
                    "providers",
                    "PUT",
                    format!("/api/v1/providers/{}", url_escape_segment(&edit_id)),
                    Some(body),
                    cx,
                );
            } else {
                let id = this.provider_id_in.read(cx).value().trim().to_string();
                if id.is_empty() {
                    this.settings_error = Some("提供商 ID 不能为空".into());
                    cx.notify();
                    return;
                }
                {
                    let mut chars = id.chars();
                    let first_ok = chars.next().map(|c| c.is_alphanumeric()).unwrap_or(false);
                    let rest_ok = id
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == ' ');
                    if !first_ok || !rest_ok {
                        this.settings_error =
                            Some("提供商 ID 无效（须以字母或数字开头，仅含字母、数字、-、_ 与空格）".into());
                        cx.notify();
                        return;
                    }
                }
                let mut body = json!({ "id": id, "type": type_value, "models": models });
                if !display_name.is_empty() {
                    body["display_name"] = Value::String(display_name);
                }
                if !base_url.is_empty() {
                    body["base_url"] = Value::String(base_url);
                }
                if !api_key.is_empty() {
                    body["api_key"] = Value::String(api_key);
                }
                {
                    let key_env = this.provider_key_env_in.read(cx).value().trim().to_string();
                    if !key_env.is_empty() {
                        body["api_key_env"] = Value::String(key_env);
                    }
                    let def_model = this.provider_default_model_in.read(cx).value().trim().to_string();
                    if !def_model.is_empty() {
                        body["default_model"] = Value::String(def_model);
                    }
                    {
                        let kv_obj = |text: &str| -> Value {
                            let mut obj = serde_json::Map::new();
                            for line in text.lines() {
                                let line = line.trim();
                                if line.is_empty() {
                                    continue;
                                }
                                if let Some((k, v)) = line.split_once('=') {
                                    obj.insert(k.trim().to_string(), Value::String(v.trim().to_string()));
                                }
                            }
                            Value::Object(obj)
                        };
                        let headers_text = this.provider_headers_in.read(cx).value().to_string();
                        if !headers_text.trim().is_empty() {
                            body["custom_headers"] = kv_obj(&headers_text);
                        }
                        let env_text = this.provider_env_in.read(cx).value().to_string();
                        if !env_text.trim().is_empty() {
                            body["env"] = kv_obj(&env_text);
                        }
                    }
                }
                this.settings_act("providers", "POST", "/api/v1/providers".into(), Some(body), cx);
            }
        });
        col = col.child(btn_create);
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("从注册表导入")));
        col = col.child(self.settings_input_el(&self.registry_url_in, th));
        col = col.child(self.settings_input_el(&self.registry_key_in, th));
        let btn_registry = self.settings_btn("provider-import-registry", "导入注册表", th, cx, |this, cx| {
            let url = this.registry_url_in.read(cx).value().trim().to_string();
            if url.is_empty() {
                this.settings_error = Some("注册表 URL 不能为空".into());
                cx.notify();
                return;
            }
            let mut body = json!({ "url": url });
            let key = this.registry_key_in.read(cx).value().trim().to_string();
            if !key.is_empty() {
                body["api_key"] = Value::String(key);
            }
            this.settings_act("providers", "POST", "/api/v1/providers:import_registry".into(), Some(body), cx);
        });
        col = col.child(btn_registry);
        if let Some(catalog) = data.get("catalog") {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("目录导入")));
            col = col.child(self.settings_input_el(&self.catalog_search_in, th));
            let catalog_query = self
                .catalog_search_in
                .read(cx)
                .value()
                .trim()
                .to_lowercase();
            if self.catalog_import_for.is_some() {
                col = col.child(self.settings_input_el(&self.catalog_base_url_in, th));
            }
            for entry in Self::settings_array(catalog, &["items", "providers", "catalog"]) {
                let cid = Self::settings_pick(&entry, &["catalog_id", "id"]);
                let title = Self::settings_pick(&entry, &["name", "display_name", "id", "catalog_id"]);
                if !catalog_query.is_empty()
                    && !title.to_lowercase().contains(&catalog_query)
                    && !cid.to_lowercase().contains(&catalog_query)
                {
                    continue;
                }
                let rejected_reason = entry
                    .get("rejected")
                    .and_then(|r| r.as_str().map(|x| x.to_string()))
                    .filter(|x| !x.is_empty())
                    .or_else(|| {
                        if entry.get("rejected").and_then(Value::as_bool) == Some(true) {
                            Some("条目已被拒绝".to_string())
                        } else {
                            None
                        }
                    });
                let desc = Self::settings_pick(&entry, &["description", "provider_type", "type"]);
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
                                "{}{}",
                                title,
                                if desc.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {desc}")
                                }
                            )),
                    );
                if rejected_reason.is_some() {
                    row = row.child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(th.danger)
                            .child(tr_fmt(self.locale(), "已拒绝: {}", &[(rejected_reason.unwrap_or_default()).to_string()])),
                    );
                } else if !cid.is_empty() {
                    let import_id = cid.clone();
                    let is_confirm = self.catalog_import_for.as_deref() == Some(cid.as_str());
                    let btn_label = if is_confirm { "确认导入" } else { "导入" };
                    let btn = self.settings_btn("provider-import-catalog", btn_label, th, cx, move |this, cx| {
                        if this.catalog_import_for.as_deref() != Some(import_id.as_str()) {
                            this.catalog_import_for = Some(import_id.clone());
                            cx.notify();
                            return;
                        }
                        this.catalog_import_for = None;
                        let mut body = json!({ "catalog_id": import_id });
                        let base_url = this.catalog_base_url_in.read(cx).value().trim().to_string();
                        if !base_url.is_empty() {
                            body["base_url"] = Value::String(base_url);
                        }
                        let api_key = this.provider_key_in.read(cx).value().trim().to_string();
                        if !api_key.is_empty() {
                            body["api_key"] = Value::String(api_key);
                        }
                        let pid_in = this.provider_id_in.read(cx).value().trim().to_string();
                        if !pid_in.is_empty() {
                            body["id"] = Value::String(pid_in);
                        }
                        let pname = this.provider_name_in.read(cx).value().trim().to_string();
                        if !pname.is_empty() {
                            body["display_name"] = Value::String(pname);
                        }
                        this.settings_act(
                            "providers",
                            "POST",
                            "/api/v1/providers:import_catalog".into(),
                            Some(body),
                            cx,
                        );
                    });
                    row = row.child(btn);
                }
                col = col.child(row);
            }
        }
        content.child(col)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProvidersPanelView {
    List,
    Add,
    Edit { provider_id: String },
    Managed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvidersPanelState {
    pub view: ProvidersPanelView,
    pub loading: bool,
    pub refreshing_all: bool,
    pub flash_id: String,
}

impl Default for ProvidersPanelState {
    fn default() -> Self {
        Self {
            view: ProvidersPanelView::List,
            loading: true,
            refreshing_all: false,
            flash_id: String::new(),
        }
    }
}

pub fn navigate(state: &mut ProvidersPanelState, next: ProvidersPanelView) {
    state.view = next;
}

pub fn back_to_list(state: &mut ProvidersPanelState) {
    navigate(state, ProvidersPanelView::List);
}

pub fn flash_row(state: &mut ProvidersPanelState, id: &str) {
    state.flash_id = id.to_string();
}

pub fn on_added(state: &mut ProvidersPanelState, id: &str) {
    state.view = ProvidersPanelView::List;
    flash_row(state, id);
}

pub fn on_deleted(state: &mut ProvidersPanelState) {
    state.view = ProvidersPanelView::List;
}

pub fn on_managed_row(state: &mut ProvidersPanelState, signed_in: bool) -> Option<&'static str> {
    if signed_in {
        navigate(state, ProvidersPanelView::Managed);
        None
    } else {
        Some("login")
    }
}

pub fn refresh_all(state: &mut ProvidersPanelState) -> bool {
    if state.refreshing_all {
        return false;
    }
    state.refreshing_all = true;
    true
}

pub fn model_count_for(provider_id: &str, config_models: &serde_json::Map<String, Value>) -> usize {
    config_models
        .values()
        .filter(|m| m.get("provider").and_then(Value::as_str) == Some(provider_id))
        .count()
}
