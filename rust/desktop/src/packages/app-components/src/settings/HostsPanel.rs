//! Desktop methods ported from settings/HostsPanel.rs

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

    pub fn host_save(&mut self, skip_test: bool, cx: &mut Context<Self>) {
        let target_raw = self.host_target_in.read(cx).value().trim().to_string();
        if target_raw.is_empty() {
            self.settings_error = Some("主机地址不能为空".into());
            cx.notify();
            return;
        }
        let name = self.host_name_in.read(cx).value().trim().to_string();
        let editing_id = self.host_editing.clone();
        if editing_id.is_none() && name.is_empty() {
            self.settings_error = Some("主机名称不能为空".into());
            cx.notify();
            return;
        }
        if name.chars().count() > 64 {
            self.settings_error = Some("主机名称过长（最多 64 个字符）".into());
            cx.notify();
            return;
        }
        if !name.is_empty()
            && self
                .host_display_names
                .iter()
                .any(|(id, n)| n == &name && Some(id.as_str()) != editing_id.as_deref())
        {
            self.settings_error = Some("主机名称已存在".into());
            cx.notify();
            return;
        }
        let identity = self.host_identity_in.read(cx).value().trim().to_string();
        let remote_bin = self.host_remote_bin_in.read(cx).value().trim().to_string();
        if !skip_test {
            let composite = format!("{target_raw}|{identity}|{remote_bin}");
            if self.host_tested_for.as_deref() != Some(composite.as_str()) {
                let host = host_target_normalize(&target_raw);
                let mut body = json!({ "host": host });
                if !name.is_empty() {
                    body["name"] = Value::String(name);
                }
                if !identity.is_empty() {
                    body["identity_file"] = Value::String(identity);
                }
                if !remote_bin.is_empty() {
                    body["remote_bin"] = Value::String(remote_bin);
                }
                self.host_save_pending = true;
                self.host_testing = true;
                self.status = "正在测试主机连接…".into();
                self.settings_act("hosts", "POST", "/api/v1/hosts:test".into(), Some(body), cx);
                return;
            }
        }
        let host = host_target_normalize(&target_raw);
        let id = match &editing_id {
            Some(id) => id.clone(),
            None => {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos())
                    .unwrap_or(0);
                format!(
                    "host-{:08x}",
                    nanos ^ (std::process::id()).wrapping_mul(2654435761)
                )
            }
        };
        let mut body = json!({ "host": host });
        if !name.is_empty() {
            body["name"] = Value::String(name);
        }
        if !identity.is_empty() {
            body["identity_file"] = Value::String(identity);
        }
        if !remote_bin.is_empty() {
            body["remote_bin"] = Value::String(remote_bin);
        }
        if editing_id.is_some() && !self.host_edit_enabled {
            body["enabled"] = Value::Bool(false);
        }
        self.settings_act(
            "hosts",
            "PUT",
            format!("/api/v1/hosts/{id}"),
            Some(body),
            cx,
        );
    }

    pub fn settings_hosts(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.hosts")));
        let hosts_data = data.get("hosts").cloned().unwrap_or(Value::Null);
        let configured_ids: Vec<String> = Self::settings_array(&hosts_data, &["hosts", "items"])
            .iter()
            .filter_map(|e| {
                let id = Self::settings_pick(e, &["id"]);
                if id.is_empty() { None } else { Some(id) }
            })
            .collect();
        self.host_display_names = Self::settings_array(&hosts_data, &["hosts", "items"])
            .iter()
            .map(|e| {
                let id = Self::settings_pick(e, &["id"]);
                let nm = Self::settings_pick(e, &["name"]);
                (id.clone(), if nm.is_empty() { id.clone() } else { nm })
            })
            .collect();
        let configured_hosts: Vec<String> = Self::settings_array(&hosts_data, &["hosts", "items"])
            .iter()
            .filter_map(|e| {
                let h = Self::settings_pick(e, &["host", "ssh_host", "address", "hostname"]);
                if h.is_empty() { None } else { Some(h) }
            })
            .collect();
        for entry in Self::settings_array(&hosts_data, &["hosts", "items"]) {
            let id = Self::settings_pick(&entry, &["id"]);
            let name = Self::settings_pick(&entry, &["name", "id"]);
            let target = Self::settings_pick(&entry, &["ssh_host", "host", "address", "hostname"]);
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
                            name,
                            if target.is_empty() {
                                String::new()
                            } else {
                                format!(" · {target}")
                            }
                        )),
                );
            if !id.is_empty() {
                let enabled_now = entry.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                let toggle_host = target.clone();
                let toggle_name = name.clone();
                let toggle_id = id.clone();
                let toggle_identity = Self::settings_pick(&entry, &["identity_file"]);
                let toggle_bin = Self::settings_pick(&entry, &["remote_bin"]);
                let btn = self.settings_btn(
                    "host-toggle-enabled",
                    if enabled_now { "停用" } else { "启用" },
                    th,
                    cx,
                    move |this, cx| {
                        let mut body = json!({ "host": toggle_host });
                        if !toggle_name.is_empty() {
                            body["name"] = Value::String(toggle_name.clone());
                        }
                        if !toggle_identity.is_empty() {
                            body["identity_file"] = Value::String(toggle_identity.clone());
                        }
                        if !toggle_bin.is_empty() {
                            body["remote_bin"] = Value::String(toggle_bin.clone());
                        }
                        if enabled_now {
                            body["enabled"] = Value::Bool(false);
                        }
                        this.settings_act(
                            "hosts",
                            "PUT",
                            format!("/api/v1/hosts/{}", url_escape_segment(&toggle_id)),
                            Some(body),
                            cx,
                        );
                    },
                );
                row = row.child(btn);
                let connect_id = id.clone();
                let btn = self.settings_btn("host-connect", "连接", th, cx, move |this, cx| {
                    this.settings_act(
                        "hosts",
                        "POST",
                        "/api/v1/hosts:connect".into(),
                        Some(json!({ "id": connect_id })),
                        cx,
                    );
                });
                row = row.child(btn);
                if !target.is_empty() {
                    let ssh_host = target.clone();
                    let ssh_identity = Self::settings_pick(&entry, &["identity_file"]);
                    let btn = self.settings_btn(
                        "host-ssh-terminal",
                        self.tr("terminal.openSshTerminal"),
                        th,
                        cx,
                        move |this, cx| {
                            match normalize_terminal_ssh_target(
                                &ssh_host,
                                Some(&ssh_identity),
                            ) {
                                Some(ssh) => this.term_new_ssh_tab(ssh, cx),
                                None => {
                                    this.status = this
                                        .tr("terminal.sshNotConfigured")
                                        .replace("{host}", &ssh_host);
                                    cx.notify();
                                }
                            }
                        },
                    );
                    row = row.child(btn);
                }
                {
                    let edit_id = id.clone();
                    let edit_target = target.clone();
                    let edit_name = name.clone();
                    let edit_identity = Self::settings_pick(&entry, &["identity_file"]);
                    let edit_bin = Self::settings_pick(&entry, &["remote_bin"]);
                    let edit_enabled = enabled_now;
                    let btn = self.settings_btn("host-edit", "编辑", th, cx, move |this, cx| {
                        this.host_editing = Some(edit_id.clone());
                        this.host_edit_enabled = edit_enabled;
                        this.host_test_failed = false;
                        this.host_tested_for = Some(format!(
                            "{}|{}|{}",
                            edit_target, edit_identity, edit_bin
                        ));
                        this.agent_prefill_pending
                            .push((this.host_target_in.clone(), edit_target.clone()));
                        this.agent_prefill_pending
                            .push((this.host_name_in.clone(), edit_name.clone()));
                        this.agent_prefill_pending
                            .push((this.host_identity_in.clone(), edit_identity.clone()));
                        this.agent_prefill_pending
                            .push((this.host_remote_bin_in.clone(), edit_bin.clone()));
                        cx.notify();
                    });
                    row = row.child(btn);
                }
                let delete_id = id.clone();
                let del_label = if self.host_delete_confirm.as_deref() == Some(id.as_str()) {
                    "确认删除?"
                } else {
                    "删除"
                };
                let btn = self.settings_btn("host-delete", del_label, th, cx, move |this, cx| {
                    if this.host_delete_confirm.as_deref() == Some(delete_id.as_str()) {
                        this.host_delete_confirm = None;
                        this.settings_act(
                            "hosts",
                            "DELETE",
                            format!("/api/v1/hosts/{}", url_escape_segment(&delete_id)),
                            None,
                            cx,
                        );
                    } else {
                        this.host_delete_confirm = Some(delete_id.clone());
                        cx.notify();
                    }
                });
                row = row.child(btn);
                let host_status = Self::settings_pick(&entry, &["status", "state"]);
                if host_status == "ready" || host_status.is_empty() {
                let copy_id = id.clone();
                let btn = self.settings_btn("host-copy-providers", "复制Providers", th, cx, move |this, cx| {
                    let _ = this.cmd_tx.send(UiCmd::CopyProviders(copy_id.clone()));
                    cx.notify();
                });
                row = row.child(btn);
                let btn = self.settings_btn("host-create-project", "在此新建项目", th, cx, |this, cx| {
                    this.open_settings_section("workspaces", cx);
                    let _ = this.cmd_tx.send(UiCmd::FsBrowse(None));
                    this.status = "选择目录以在该主机上创建项目".into();
                    cx.notify();
                });
                row = row.child(btn);
                }
            }
            col = col.child(row);
        }
        if let Some(ssh_data) = data.get("ssh_hosts") {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child("SSH 配置中已检测的主机"));
            let exists = ssh_data.get("exists").and_then(Value::as_bool).unwrap_or(false);
            if !exists {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child("无 ~/.ssh/config"),
                );
            }
            let config_path = ssh_data
                .get("config_path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !config_path.is_empty() {
                let open_path = config_path.clone();
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.))
                                .text_color(th.faint)
                                .child(config_path),
                        )
                        .child(self.settings_btn("host-open-ssh-config", "打开", th, cx, move |_this, cx| {
                            #[cfg(windows)]
                            {
                                let _ = Command::new("notepad").arg(&open_path).spawn();
                            }
                            #[cfg(target_os = "macos")]
                            {
                                let _ = Command::new("open").arg("-t").arg(&open_path).spawn();
                            }
                            #[cfg(all(not(windows), not(target_os = "macos")))]
                            {
                                let _ = Command::new("xdg-open").arg(&open_path).spawn();
                            }
                            cx.notify();
                        })),
                );
            }
            for entry in Self::settings_array(ssh_data, &["hosts", "items"]) {
                let alias = Self::settings_pick(&entry, &["alias", "name", "id"]);
                if alias.is_empty()
                    || configured_ids.contains(&alias)
                    || configured_hosts.contains(&alias)
                {
                    continue;
                }
                let host_name = Self::settings_pick(&entry, &["host_name", "host", "hostname"]);
                let add_alias = alias.clone();
                let btn = self.settings_btn("host-ssh-add", "添加", th, cx, move |this, cx| {
                    let nanos = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.subsec_nanos())
                        .unwrap_or(0);
                    let new_id = format!(
                        "host-{:08x}",
                        nanos ^ (std::process::id()).wrapping_mul(2654435761)
                    );
                    this.settings_act(
                        "hosts",
                        "PUT",
                        format!("/api/v1/hosts/{}", url_escape_segment(&new_id)),
                        Some(json!({ "host": add_alias.clone(), "name": add_alias.clone() })),
                        cx,
                    );
                });
                col = col.child(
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
                                .child(format!("{alias} · {host_name}")),
                        )
                        .child(btn),
                );
            }
        }
        col = col.child(div().text_size(px(12.)).text_color(th.muted).child("新建/测试主机"));
        col = col.child(self.settings_input_el(&self.host_target_in, th));
        col = col.child(self.settings_input_el(&self.host_name_in, th));
        col = col.child(self.settings_input_el(&self.host_identity_in, th));
        col = col.child(self.settings_input_el(&self.host_remote_bin_in, th));
        let btn_test = self.settings_btn("host-test", "测试连接", th, cx, |this, cx| {
            let host = this.host_target_in.read(cx).value().trim().to_string();
            if host.is_empty() {
                this.settings_error = Some("主机地址不能为空".into());
                cx.notify();
                return;
            }
            let host = host_target_normalize(&host);
            let mut body = json!({ "host": host });
            let name = this.host_name_in.read(cx).value().trim().to_string();
            if !name.is_empty() {
                body["name"] = Value::String(name);
            }
            let identity = this.host_identity_in.read(cx).value().trim().to_string();
            if !identity.is_empty() {
                body["identity_file"] = Value::String(identity);
            }
            let remote_bin = this.host_remote_bin_in.read(cx).value().trim().to_string();
            if !remote_bin.is_empty() {
                body["remote_bin"] = Value::String(remote_bin);
            }
            this.host_testing = true;
            this.host_test_failed = false;
            this.host_test_copied = false;
            this.host_detail_copied = false;
            this.settings_act("hosts", "POST", "/api/v1/hosts:test".into(), Some(body), cx);
            cx.notify();
        });
        let btn_put = self.settings_btn("host-put", "保存主机", th, cx, |this, cx| {
            this.host_save(false, cx);
        });
        let mut form_row = div().flex().gap_1().child(btn_test).child(btn_put);
        if self.host_test_failed {
            let btn_anyway = self.settings_btn("host-save-anyway", "跳过测试仍保存", th, cx, |this, cx| {
                this.host_save(true, cx);
            });
            form_row = form_row.child(btn_anyway);
        }
        if self.host_editing.is_some() {
            let btn_cancel_edit = self.settings_btn("host-cancel-edit", "取消编辑", th, cx, |this, cx| {
                this.host_editing = None;
                this.host_edit_enabled = true;
                this.host_test_failed = false;
                this.agent_prefill_pending
                    .push((this.host_target_in.clone(), String::new()));
                this.agent_prefill_pending
                    .push((this.host_name_in.clone(), String::new()));
                this.agent_prefill_pending
                    .push((this.host_identity_in.clone(), String::new()));
                this.agent_prefill_pending
                    .push((this.host_remote_bin_in.clone(), String::new()));
                cx.notify();
            });
            form_row = form_row.child(btn_cancel_edit);
        }
        if self.host_testing {
            let endpoint = self.host_target_in.read(cx).value().trim().to_string();
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(div().flex_none().child(self.tr_text("正在测试连接")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(th.faint)
                            .child(endpoint),
                    ),
            );
        } else if self.host_test_failed {
            let mut failure_block = div().flex().flex_col().gap_1();
            if !self.host_test_reason.is_empty() {
                failure_block = failure_block.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.danger)
                        .child(self.host_test_reason.clone()),
                );
            }
            let command: &str = match self.host_test_failure.as_str() {
                "executor_not_found" => {
                    "curl -fsSL https://code.kimi.com/kimi-code/install.sh | bash"
                }
                "executor_outdated" => "kimi upgrade",
                _ => "",
            };
            if !self.host_test_hint.is_empty() || !command.is_empty() {
                let mut solution = div().flex().items_center().gap_2().flex_wrap();
                if !self.host_test_hint.is_empty() {
                    solution = solution.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(self.host_test_hint.clone()),
                    );
                }
                if !command.is_empty() {
                    let command_owned = command.to_string();
                    let copied_now = self.host_test_copied;
                    let full_label = if copied_now {
                        "已复制".to_string()
                    } else if self.host_test_failure == "executor_not_found" {
                        "复制安装命令".to_string()
                    } else {
                        "复制更新命令".to_string()
                    };
                    solution = solution.child(self.settings_btn(
                        "host-test-copy-command",
                        &full_label,
                        th,
                        cx,
                        move |this, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                command_owned.clone(),
                            ));
                            this.host_test_copied = true;
                            cx.notify();
                        },
                    ));
                }
                failure_block = failure_block.child(solution);
            }
            if !self.host_test_detail.is_empty() {
                let detail_owned = self.host_test_detail.clone();
                let detail_copied = self.host_detail_copied;
                let mut detail_row = div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(self.host_test_detail.clone()),
                    );
                detail_row = detail_row.child(self.settings_btn(
                    "host-test-copy-detail",
                    if detail_copied { "已复制" } else { "复制" },
                    th,
                    cx,
                    move |this, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(detail_owned.clone()));
                        this.host_detail_copied = true;
                        cx.notify();
                    },
                ));
                failure_block = failure_block.child(detail_row);
            }
            col = col.child(failure_block);
        }
        col = col.child(form_row);
        content.child(col)
    }
}
