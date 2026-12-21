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

impl Desktop {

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
                .border(px(0.5))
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
            let mut pv = div()
                .flex()
                .flex_col()
                .gap_1()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border(px(0.5))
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
                );
            for (k, v) in Self::settings_scalar_rows(&entry) {
                pv = pv.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(120.)).flex_none().text_color(th.muted).child(k))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
            if let Some(caps) = entry.get("capabilities").and_then(Value::as_array) {
                for cap in caps {
                    let cap_text = cap
                        .as_str()
                        .map(|x| x.to_string())
                        .unwrap_or_else(|| Self::settings_pick(cap, &["name", "id", "kind"]));
                    if !cap_text.is_empty() {
                        pv = pv.child(
                            div()
                                .px(px(10.))
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(tr_fmt_named(self.locale(), "能力: {cap_text}", &[("cap_text", (cap_text).to_string())])),
                        );
                    }
                }
            }
            let detail_pid = Self::settings_pick(&entry, &["id", "plugin_id", "name"]);
            {
                let info_match = self.plugin_info.clone().filter(|info| {
                    Self::settings_pick(info, &["id", "plugin_id"]) == detail_pid
                });
                let pick_of = |src: &Value, keys: &[&str]| -> String {
                    Self::settings_pick(src, keys)
                };
                let cmds: Vec<(String, String, String)> = self
                    .plugin_commands
                    .iter()
                    .filter(|c| c.0 == detail_pid)
                    .cloned()
                    .collect();
                if !cmds.is_empty() {
                    pv = pv.child(
                        div()
                            .px(px(10.))
                            .pt(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child("命令"),
                    );
                    for (_cpid, cname, cdesc) in &cmds {
                        pv = pv.child(
                            div()
                                .px(px(10.))
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(format!(
                                    "/{detail_pid}:{cname}{}",
                                    if cdesc.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" · {cdesc}")
                                    }
                                )),
                        );
                    }
                }
                let hooks_src: Vec<Value> = info_match
                    .as_ref()
                    .and_then(|i| i.get("hooks"))
                    .or_else(|| entry.get("hooks"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if !hooks_src.is_empty() {
                    pv = pv.child(
                        div()
                            .px(px(10.))
                            .pt(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child("钩子"),
                    );
                    for hook in &hooks_src {
                        let ev = Self::settings_pick(hook, &["event"]);
                        let matcher = Self::settings_pick(hook, &["matcher"]);
                        let command = Self::settings_pick(hook, &["command"]);
                        pv = pv.child(
                            div()
                                .px(px(10.))
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(format!(
                                    "{ev}{} {command}",
                                    if matcher.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" [{matcher}]")
                                    }
                                )),
                        );
                    }
                }
                let agents_src: Vec<String> = info_match
                    .as_ref()
                    .and_then(|i| i.get("agents"))
                    .or_else(|| entry.get("agents"))
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                if !agents_src.is_empty() {
                    pv = pv.child(
                        div()
                            .px(px(10.))
                            .pt(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child("智能体"),
                    );
                    for agent in &agents_src {
                        pv = pv.child(
                            div()
                                .px(px(10.))
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(agent.clone()),
                        );
                    }
                }
                let diags_src: Vec<Value> = info_match
                    .as_ref()
                    .and_then(|i| i.get("diagnostics"))
                    .or_else(|| entry.get("diagnostics"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if !diags_src.is_empty() {
                    pv = pv.child(
                        div()
                            .px(px(10.))
                            .pt(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child("诊断"),
                    );
                    for diag in &diags_src {
                        let sev = Self::settings_pick(diag, &["severity"]);
                        let sev_label = match sev.as_str() {
                            "error" => "错误",
                            "warn" => "警告",
                            _ => "信息",
                        };
                        let msg = Self::settings_pick(diag, &["message"]);
                        pv = pv.child(
                            div()
                                .px(px(10.))
                                .text_size(px(12.))
                                .text_color(if sev == "error" {
                                    th.danger
                                } else if sev == "warn" {
                                    th.warning
                                } else {
                                    th.muted
                                })
                                .child(format!("{sev_label}: {msg}")),
                        );
                    }
                }
                let source_summary: String = info_match
                    .as_ref()
                    .and_then(|i| {
                        let gh = i.get("github")?;
                        let owner = gh.get("owner")?.as_str()?;
                        let repo = gh.get("repo")?.as_str()?;
                        let r = gh.get("ref")?;
                        let kind = r.get("kind").and_then(Value::as_str).unwrap_or("");
                        let value = r.get("value").and_then(Value::as_str).unwrap_or("");
                        Some(format!("{owner}/{repo} ({kind}: {value})"))
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        pick_of(
                            info_match.as_ref().unwrap_or(&entry),
                            &["originalSource", "original_source", "source"],
                        )
                    });
                let author_label: String = info_match
                    .as_ref()
                    .and_then(|i| {
                        let a = i.get("author")?;
                        let name = a.get("name").and_then(Value::as_str).unwrap_or("");
                        let email = a.get("email").and_then(Value::as_str).unwrap_or("");
                        match (name.is_empty(), email.is_empty()) {
                            (false, false) => Some(format!("{name} <{email}>")),
                            (false, true) => Some(name.to_string()),
                            (true, false) => Some(email.to_string()),
                            (true, true) => None,
                        }
                    })
                    .unwrap_or_default();
                let license = pick_of(
                    info_match.as_ref().unwrap_or(&entry),
                    &["license"],
                );
                let root_path = pick_of(info_match.as_ref().unwrap_or(&entry), &["root"]);
                let manifest_path =
                    pick_of(info_match.as_ref().unwrap_or(&entry), &["manifestPath", "manifest_path"]);
                let shadowed_path = pick_of(
                    info_match.as_ref().unwrap_or(&entry),
                    &["shadowedManifestPath", "shadowed_manifest_path"],
                );
                let hook_count = info_match
                    .as_ref()
                    .and_then(|i| i.get("hookCount").or_else(|| i.get("hook_count")))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let command_count = info_match
                    .as_ref()
                    .and_then(|i| i.get("commandCount").or_else(|| i.get("command_count")))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                if !source_summary.is_empty()
                    || !author_label.is_empty()
                    || !license.is_empty()
                    || !root_path.is_empty()
                    || hook_count > 0
                    || command_count > 0
                {
                    pv = pv.child(
                        div()
                            .px(px(10.))
                            .pt(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child("详情"),
                    );
                    let meta_rows: [(&str, String); 6] = [
                        ("来源", source_summary),
                        ("作者", author_label),
                        ("许可证", license),
                        ("安装路径", root_path.clone()),
                        ("清单路径", manifest_path),
                        ("被遮蔽清单", shadowed_path),
                    ];
                    for (label, value) in &meta_rows {
                        if value.is_empty() {
                            continue;
                        }
                        pv = pv.child(
                            div()
                                .flex()
                                .gap_2()
                                .px(px(10.))
                                .text_size(px(12.))
                                .child(
                                    div().w(px(90.)).flex_none().text_color(th.muted).child(label.to_string()),
                                )
                                .child(div().flex_1().min_w_0().text_color(th.text).child(value.clone())),
                        );
                    }
                    if !root_path.is_empty() {
                        let reveal_path = root_path.clone();
                        let btn_reveal = self.settings_btn(
                            "plugin-detail-reveal",
                            "打开文件夹",
                            th,
                            cx,
                            move |this, cx| {
                                if let Some(sid) = this.selected.clone() {
                                    let _ = this.cmd_tx.send(UiCmd::FsReveal(sid, reveal_path.clone()));
                                }
                                cx.notify();
                            },
                        );
                        pv = pv.child(div().px(px(10.)).child(btn_reveal));
                    }
                    if hook_count > 0 || command_count > 0 {
                        pv = pv.child(
                            div()
                                .px(px(10.))
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(format!("钩子 {hook_count} · 命令 {command_count}")),
                        );
                    }
                }
            }
            if !detail_pid.is_empty() {
                if let Some(info) = self.plugin_info.clone() {
                    if Self::settings_pick(&info, &["id", "plugin_id"]) == detail_pid {
                        if let Some(servers) = info.get("mcpServers").and_then(Value::as_array) {
                            if !servers.is_empty() {
                                pv = pv.child(
                                    div()
                                        .px(px(10.))
                                        .pt(px(4.))
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.text)
                                        .child(t(self.locale(), "pl.mcp_servers")),
                                );
                                for srv in servers {
                                    let sname = Self::settings_pick(srv, &["name"]);
                                    if sname.is_empty() {
                                        continue;
                                    }
                                    let s_enabled =
                                        srv.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                                    let s_label = Self::settings_pick(
                                        srv,
                                        &["displayName", "display_name", "name"],
                                    );
                                    let mut srow = div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .px(px(10.))
                                        .text_size(px(12.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_color(th.text)
                                                .child(format!(
                                                    "{} · {}",
                                                    s_label,
                                                    if s_enabled { "已启用" } else { "已停用" }
                                                )),
                                        );
                                    let pid_c = detail_pid.clone();
                                    let sname_c = sname.clone();
                                    let busy =
                                        self.plugin_info_busy.as_deref() == Some(sname.as_str());
                                    let detail_managed =
                                        entry.get("managed").and_then(Value::as_bool).unwrap_or(false);
                                    if detail_managed {
                                        srow = srow.child(
                                            div()
                                                .flex_none()
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .bg(th.accent_soft)
                                                .text_size(px(11.))
                                                .text_color(th.text)
                                                .child(self.tr_text("企业受管")),
                                        );
                                    } else {
                                        let btn = self.settings_btn(
                                            "plugin-mcp-toggle",
                                            if busy {
                                                "…"
                                            } else if s_enabled {
                                                "停用"
                                            } else {
                                                "启用"
                                            },
                                            th,
                                            cx,
                                            move |this, cx| {
                                                if this.plugin_info_busy.is_none() {
                                                    this.plugin_info_busy = Some(sname_c.clone());
                                                    let _ = this.cmd_tx.send(UiCmd::PluginMcpToggle(
                                                        pid_c.clone(),
                                                        sname_c.clone(),
                                                        !s_enabled,
                                                    ));
                                                }
                                                cx.notify();
                                            },
                                        );
                                        srow = srow.child(btn);
                                    }
                                    let s_transport = Self::settings_pick(srv, &["transport"]);
                                    if !s_transport.is_empty() && s_transport != "stdio" {
                                        for (bid, blabel, verb) in [
                                            ("plugin-mcp-authorize", "授权", "begin"),
                                            ("plugin-mcp-auth-reset", "重置授权", "reset"),
                                        ] {
                                            let pid2 = detail_pid.clone();
                                            let sname2 = sname.clone();
                                            let btn2 = self.settings_btn(
                                                bid,
                                                blabel,
                                                th,
                                                cx,
                                                move |this, cx| {
                                                    let body = json!({
                                                        "source": "plugin",
                                                        "pluginId": pid2,
                                                        "serverName": sname2,
                                                    });
                                                    this.settings_act(
                                                        "mcp",
                                                        "POST",
                                                        format!("/api/v1/mcp/auth:{verb}"),
                                                        Some(body),
                                                        cx,
                                                    );
                                                },
                                            );
                                            srow = srow.child(btn2);
                                        }
                                    }
                                    pv = pv.child(srow);
                                    let s_desc = Self::settings_pick(srv, &["description"]);
                                    if !s_desc.is_empty() {
                                        pv = pv.child(
                                            div()
                                                .px(px(10.))
                                                .text_size(px(11.))
                                                .text_color(th.muted)
                                                .child(s_desc),
                                        );
                                    }
                                    let mut transport_lines: Vec<String> = Vec::new();
                                    let s_command = Self::settings_pick(srv, &["command"]);
                                    if s_transport == "stdio" && !s_command.is_empty() {
                                        let mut parts = vec![s_command];
                                        if let Some(args) = srv.get("args").and_then(Value::as_array) {
                                            for a in args {
                                                if let Some(s) = a.as_str() {
                                                    parts.push(s.to_string());
                                                }
                                            }
                                        }
                                        transport_lines.push(tr_fmt_named(
                                            self.locale(),
                                            "命令：{command}",
                                            &[("command", parts.join(" "))],
                                        ));
                                    }
                                    let s_url = Self::settings_pick(srv, &["url"]);
                                    if !s_url.is_empty() {
                                        transport_lines.push(tr_fmt_named(
                                            self.locale(),
                                            "地址：{url}",
                                            &[("url", s_url)],
                                        ));
                                    }
                                    let s_cwd = Self::settings_pick(srv, &["cwd"]);
                                    if !s_cwd.is_empty() {
                                        transport_lines.push(tr_fmt_named(
                                            self.locale(),
                                            "工作目录：{cwd}",
                                            &[("cwd", s_cwd)],
                                        ));
                                    }
                                    for (keys_key, template) in [
                                        ("envKeys", "环境变量：{keys}"),
                                        ("headerKeys", "请求头：{keys}"),
                                    ] {
                                        let keys: Vec<String> = srv
                                            .get(keys_key)
                                            .and_then(Value::as_array)
                                            .map(|a| {
                                                a.iter()
                                                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        if !keys.is_empty() {
                                            transport_lines.push(tr_fmt_named(
                                                self.locale(),
                                                template,
                                                &[("keys", keys.join(", "))],
                                            ));
                                        }
                                    }
                                    for line in transport_lines {
                                        pv = pv.child(
                                            div()
                                                .px(px(10.))
                                                .text_size(px(11.))
                                                .text_color(th.faint)
                                                .child(line),
                                        );
                                    }
                                }
                            }
                            if let Some(skills) = info.get("skills").and_then(Value::as_array) {
                                if !skills.is_empty() {
                                    pv = pv.child(
                                        div()
                                            .px(px(10.))
                                            .pt(px(4.))
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(th.text)
                                            .child(self.tr_text("技能")),
                                    );
                                    for skill in skills {
                                        let skill_name = Self::settings_pick(
                                            skill,
                                            &["displayName", "display_name", "name"],
                                        );
                                        if skill_name.is_empty() {
                                            continue;
                                        }
                                        let skill_desc = Self::settings_pick(skill, &["description"]);
                                        let skill_desc = if skill_desc.is_empty() {
                                            self.tr_text("使用指引")
                                        } else {
                                            skill_desc
                                        };
                                        pv = pv.child(
                                            div()
                                                .px(px(10.))
                                                .text_size(px(12.))
                                                .text_color(th.text)
                                                .child(format!("{skill_name} · {skill_desc}")),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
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
        for entry in Self::settings_array(&plugins_data, &["plugins", "items"]) {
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
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .child(text_cell);
            if managed {
                row = row.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(th.accent_soft)
                        .text_size(px(11.))
                        .text_color(th.text)
                        .child(self.tr_text("企业受管")),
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
                row_block = row_block.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.danger)
                        .child(Self::plugin_error_message(&row_error_raw, self.locale())),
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
                .border(px(0.5))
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
            let mut guide_foot = div().flex().gap_2();
            guide_foot = guide_foot.child(self.settings_btn(
                "plugin-webbridge-later",
                "稍后再说",
                th,
                cx,
                |this, cx| {
                    this.plugin_webbridge_guide_dismissed = true;
                    cx.notify();
                },
            ));
            guide_foot = guide_foot.child(self.settings_btn(
                "plugin-webbridge-done",
                "已完成",
                th,
                cx,
                |this, cx| {
                    this.plugin_webbridge_guide_dismissed = true;
                    cx.notify();
                },
            ));
            guide = guide.child(guide_foot);
            col = col.child(guide);
        }
        col = col.child(self.settings_input_el(&self.plugin_source_in, th));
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
        if let Some(market) = data.get("marketplace") {
            for entry in Self::settings_array(market, &["entries", "items", "marketplace"]) {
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
                                if version.is_empty() {
                                    String::new()
                                } else {
                                    format!(" {version}")
                                }
                            )),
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
                        .child(div().text_size(px(12.)).text_color(th.text).child(name.clone()))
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
