//! Desktop methods ported from settings/McpPanel.rs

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

    pub fn settings_mcp(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.mcp_servers")));
        {
            let btn_inspect = self.settings_btn("mcp-inspect-all", "检查全部", th, cx, |this, cx| {
                this.settings_act("mcp", "POST", "/api/v1/mcp/servers:inspect".into(), Some(json!({})), cx);
            });
            col = col.child(btn_inspect);
        }
        let servers = data
            .get("servers")
            .cloned()
            .unwrap_or(Value::Null);
        for entry in Self::settings_array(&servers, &["servers", "items"]) {
            let name = Self::settings_pick(&entry, &["name", "id"]);
            let cfg_obj = entry.get("config").cloned().unwrap_or(Value::Null);
            let detail = {
                let d = Self::settings_pick(&cfg_obj, &["command", "url", "transport", "type"]);
                if d.is_empty() {
                    Self::settings_pick(&entry, &["command", "url", "transport", "type"])
                } else {
                    d
                }
            };
            let source_label = Self::settings_pick(&entry, &["source"]);
            let mutable = entry.get("mutable").and_then(Value::as_bool).unwrap_or(true);
            let display = {
                let mut dtext = name.clone();
                if !detail.is_empty() {
                    dtext.push_str(&format!(" · {detail}"));
                }
                if !source_label.is_empty() {
                    dtext.push_str(&format!(" · [{source_label}]"));
                }
                if !mutable {
                    dtext.push_str(" · 只读");
                }
                dtext
            };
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
                        .child(display),
                );
            if !name.is_empty() {
                if mutable {
                    let edit_name = name.clone();
                    let edit_target = {
                        let url_v = Self::settings_pick(&cfg_obj, &["url"]);
                        if !url_v.is_empty() {
                            url_v
                        } else {
                            let cmd_v = Self::settings_pick(&cfg_obj, &["command"]);
                            let args_v = cfg_obj
                                .get("args")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                })
                                .unwrap_or_default();
                            if args_v.is_empty() {
                                cmd_v
                            } else {
                                format!("{cmd_v} {args_v}")
                            }
                        }
                    };
                    let edit_transport = Self::settings_pick(&cfg_obj, &["transport"]);
                    let btn = self.settings_btn("mcp-edit", "编辑", th, cx, move |this, cx| {
                        this.mcp_transport = match edit_transport.as_str() {
                            "http" => "http".to_string(),
                            "sse" => "sse".to_string(),
                            _ => "stdio".to_string(),
                        };
                        this.mcp_editing = Some(edit_name.clone());
                        this.agent_prefill_pending
                            .push((this.mcp_name_in.clone(), edit_name.clone()));
                        this.agent_prefill_pending
                            .push((this.mcp_target_in.clone(), edit_target.clone()));
                        cx.notify();
                    });
                    row = row.child(btn);
                }
                let test_name = name.clone();
                let btn = self.settings_btn("mcp-test", "测试", th, cx, move |this, cx| {
                    this.settings_act(
                        "mcp",
                        "POST",
                        "/api/v1/mcp/servers:test".into(),
                        Some(json!({ "name": test_name })),
                        cx,
                    );
                });
                row = row.child(btn);
                if mutable {
                let del_name = name.clone();
                let btn = self.settings_btn("mcp-delete", "删除", th, cx, move |this, cx| {
                    this.settings_act(
                        "mcp",
                        "DELETE",
                        format!("/api/v1/mcp/servers/{}", url_escape_segment(&del_name)),
                        None,
                        cx,
                    );
                });
                row = row.child(btn);
                }
            }
            col = col.child(row);
        }
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("新建 MCP 服务器")));
        col = col.child(self.settings_input_el(&self.mcp_name_in, th));
        col = col.child(self.settings_input_el(&self.mcp_target_in, th));
        let transport_cur = self.mcp_transport.clone();
        let btn_transport = self.settings_btn(
            "mcp-transport",
            &tr_fmt_named(self.locale(), "传输: {transport_cur}", &[("transport_cur", (transport_cur).to_string())]),
            th,
            cx,
            move |this, cx| {
                this.mcp_transport = match transport_cur.as_str() {
                    "stdio" => "http".to_string(),
                    "http" => "sse".to_string(),
                    _ => "stdio".to_string(),
                };
                cx.notify();
            },
        );
        col = col.child(btn_transport);
        let btn_add_mcp = self.settings_btn(
            "mcp-create",
            if self.mcp_editing.is_some() {
                "保存修改"
            } else {
                "添加服务器"
            },
            th,
            cx,
            |this, cx| {
                let name = this.mcp_name_in.read(cx).value().trim().to_string();
                let target = this.mcp_target_in.read(cx).value().trim().to_string();
                if name.is_empty() || target.is_empty() {
                    this.settings_error = Some("名称与命令/URL 不能为空".into());
                    cx.notify();
                    return;
                }
                let transport = this.mcp_transport.clone();
                let build_body = |include_name: bool| -> Value {
                    let mut b = serde_json::Map::new();
                    if include_name {
                        b.insert("name".to_string(), Value::String(name.clone()));
                    }
                    b.insert("transport".to_string(), Value::String(transport.clone()));
                    if transport == "stdio" {
                        let mut parts = target.split_whitespace();
                        let command = parts.next().unwrap_or("").to_string();
                        let args: Vec<String> = parts.map(|a| a.to_string()).collect();
                        b.insert("command".to_string(), Value::String(command));
                        b.insert(
                            "args".to_string(),
                            Value::Array(args.into_iter().map(Value::String).collect()),
                        );
                    } else {
                        b.insert("url".to_string(), Value::String(target.clone()));
                    }
                    Value::Object(b)
                };
                if let Some(edit_name) = this.mcp_editing.clone() {
                    this.mcp_editing = None;
                    this.settings_act(
                        "mcp",
                        "PUT",
                        format!("/api/v1/mcp/servers/{}", url_escape_segment(&edit_name)),
                        Some(build_body(false)),
                        cx,
                    );
                } else {
                    this.settings_act(
                        "mcp",
                        "POST",
                        "/api/v1/mcp/servers".into(),
                        Some(build_body(true)),
                        cx,
                    );
                }
            },
        );
        col = col.child(btn_add_mcp);
        if let Some(statuses) = data.get("auth_statuses") {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child(self.tr_text("授权状态")));
            for entry in Self::settings_array(statuses, &["statuses", "items"]) {
                let name = Self::settings_pick(&entry, &["name", "server_name", "id"]);
                let status = Self::settings_pick(&entry, &["auth_status", "authStatus", "status", "state"]);
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.))
                    .child(div().flex_1().min_w_0().text_color(th.text).child(name.clone()))
                    .child(div().flex_none().text_color(th.muted).child(status.clone()));
                if !name.is_empty() {
                    let show_begin = status.is_empty()
                        || status == "oauth-required"
                        || status == "oauth-expired"
                        || status == "needs-auth";
                    let show_reset = status.is_empty() || status == "oauth-authorized";
                    if show_begin {
                        let begin_name = name.clone();
                        let begin_source = Self::settings_pick(&entry, &["source"]);
                        let begin_plugin_id = Self::settings_pick(&entry, &["plugin_id"]);
                        let begin_server_name = Self::settings_pick(&entry, &["server_name"]);
                        let btn = self.settings_btn("mcp-auth-begin", "授权", th, cx, move |this, cx| {
                            let source = if begin_source.is_empty() {
                                "global".to_string()
                            } else {
                                begin_source.clone()
                            };
                            let mut body = json!({ "source": source, "name": begin_name });
                            if begin_source == "plugin" {
                                body = json!({
                                    "source": "plugin",
                                    "pluginId": begin_plugin_id,
                                    "serverName": if begin_server_name.is_empty() { begin_name.clone() } else { begin_server_name.clone() },
                                });
                            }
                            this.settings_act(
                                "mcp",
                                "POST",
                                "/api/v1/mcp/auth:begin".into(),
                                Some(body),
                                cx,
                            );
                        });
                        row = row.child(btn);
                    }
                    if show_reset {
                        let reset_name = name.clone();
                        let reset_source = Self::settings_pick(&entry, &["source"]);
                        let reset_plugin_id = Self::settings_pick(&entry, &["plugin_id", "pluginId"]);
                        let reset_server_name = Self::settings_pick(&entry, &["server_name", "serverName"]);
                        let btn = self.settings_btn("mcp-auth-reset", "重置授权", th, cx, move |this, cx| {
                            let body = if reset_source == "plugin" {
                                json!({
                                    "source": "plugin",
                                    "pluginId": reset_plugin_id,
                                    "serverName": if reset_server_name.is_empty() { reset_name.clone() } else { reset_server_name.clone() },
                                })
                            } else {
                                json!({ "source": "global", "name": reset_name })
                            };
                            this.settings_act(
                                "mcp",
                                "POST",
                                "/api/v1/mcp/auth:reset".into(),
                                Some(body),
                                cx,
                            );
                        });
                        row = row.child(btn);
                    }
                }
                col = col.child(row);
            }
            if let Some(flow_id) = self.mcp_flow_id.clone() {
                let complete_flow = flow_id.clone();
                let btn_complete =
                    self.settings_btn("mcp-auth-complete", "完成授权", th, cx, move |this, cx| {
                        this.settings_act(
                            "mcp",
                            "POST",
                            "/api/v1/mcp/auth:complete".into(),
                            Some(json!({ "flowId": complete_flow })),
                            cx,
                        );
                    });
                let cancel_flow = flow_id.clone();
                let btn_cancel =
                    self.settings_btn("mcp-auth-cancel", "取消授权", th, cx, move |this, cx| {
                        this.mcp_flow_id = None;
                        this.status = "已取消 MCP 授权".into();
                        this.settings_act(
                            "mcp",
                            "POST",
                            "/api/v1/mcp/auth:cancel".into(),
                            Some(json!({ "flowId": cancel_flow })),
                            cx,
                        );
                        cx.notify();
                    });
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(btn_complete)
                        .child(btn_cancel),
                );
            }
        }
        content.child(col)
    }
}
