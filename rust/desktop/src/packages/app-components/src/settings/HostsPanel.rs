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
                if host_status == "ready"
                    || host_status.is_empty()
                    || crate::packages::app_client::src::composables::useHostWorkspaceRefresh::should_load_host_models(
                        &id,
                        Some(&id),
                        (!host_status.is_empty()).then_some(host_status.as_str()),
                    )
                {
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
            {
                let raw_state = Self::settings_pick(&entry, &["status", "state"]);
                let enabled_flag = entry.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                let last_err = Self::settings_pick(&entry, &["error", "last_error", "lastError"]);
                let eff = crate::packages::app_components::src::HostNotice::effective_state(
                    if !enabled_flag { "disabled" } else { raw_state.as_str() },
                    !last_err.is_empty(),
                );
                if crate::packages::app_components::src::HostNotice::is_visible(eff) {
                    let msg = if !last_err.is_empty() { last_err } else { eff.to_string() };
                    col = col.child(crate::packages::app_components::src::HostNotice::host_notice_el(
                        eff,
                        &msg,
                        th,
                    ));
                }
            }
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
                    crate::packages::app_components::src::settings::HostTestResult::host_test_result_el(
                        "failed",
                        &self.host_test_reason,
                        th,
                    ),
                );
            }
            let command: &str = crate::packages::app_components::src::settings::HostTestResult::command_for_failure(
                Some(self.host_test_failure.as_str()),
            );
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostPanelRow {
    pub id: String,
    pub name: Option<String>,
    pub host: String,
    pub identity_file: Option<String>,
    pub remote_bin: Option<String>,
    pub enabled: bool,
    pub connect_error: Option<String>,
    pub connect_failure: Option<String>,
    pub remote_version: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SshConfigHostEntry {
    pub alias: String,
    pub host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostTestFailureView {
    pub failure: Option<String>,
    pub reason: String,
    pub hint: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostDraftDefinition {
    pub host: String,
    pub identity_file: Option<String>,
    pub remote_bin: Option<String>,
    pub name: Option<String>,
    pub enabled: Option<bool>,
}

pub trait HostsPanelHost {
    fn hosts(&self) -> Vec<HostPanelRow>;
    fn host_connecting(&self, id: &str) -> bool;
    fn host_needs_login(&self, id: &str) -> bool;
    fn host_copy_status(&self, id: &str) -> Option<String>;
    fn host_account(&self, id: &str) -> Option<String>;
    fn focus_host_id(&self) -> Option<String>;
    fn add_if_empty(&self) -> bool;
    fn loaded(&self) -> bool;
    fn request_focus(&mut self, id: Option<&str>);
    fn take_add_if_empty(&mut self);
    fn load_ssh_config(&mut self) -> Result<(Option<String>, bool, Vec<SshConfigHostEntry>), String>;
    fn pick_identity_file(&mut self, default_dir: Option<&str>) -> Option<String>;
    fn load_account(&mut self, id: &str);
    fn test_host(&mut self, def: &HostDraftDefinition) -> Result<(bool, Option<String>, String, String, String), String>;
    fn save_host(&mut self, id: &str, def: &HostDraftDefinition) -> Result<(), String>;
    fn connect_host(&mut self, id: &str) -> Result<(), String>;
    fn copy_providers(&mut self, id: &str);
    fn sign_out_host(&mut self, id: &str) -> Result<(), String>;
    fn remove_host(&mut self, id: &str) -> Result<(), String>;
    fn load_hosts_store(&mut self) -> Result<(), String>;
    fn confirm_delete(&mut self, name: &str) -> bool;
    fn confirm_copy(&mut self, name: &str) -> bool;
    fn new_uuid_prefix(&mut self) -> String;
    fn failure_label(&self, failure: Option<&str>, version: Option<&str>) -> String;
}

pub struct DesktopHostsPanelHost<'a> {
    pub locale: crate::packages::app_i18n::src::i18n::Locale,
    pub confirm: &'a mut dyn FnMut(&str, &str) -> bool,
    pub pick_identity: &'a mut dyn FnMut(Option<&str>) -> Option<String>,
}

struct HostPanelTranslator(crate::packages::app_i18n::src::i18n::Locale);
impl crate::packages::app_components::src::composables::useHostFailureText::Translator for HostPanelTranslator {
    fn t(&self, key: &str, params: Option<&std::collections::HashMap<String, String>>) -> String {
        let mut text = t(self.0, key).to_string();
        for (name, value) in params.into_iter().flatten() { text = text.replace(&format!("{{{name}}}"), value); }
        text
    }
}

fn native_host_definition(def: &HostDraftDefinition) -> Value {
    let mut value = json!({ "host": def.host });
    for (key, next) in [("identityFile", &def.identity_file), ("remoteBin", &def.remote_bin), ("name", &def.name)] {
        if let Some(next) = next { value[key] = json!(next); }
    }
    if let Some(enabled) = def.enabled { value["enabled"] = json!(enabled); }
    value
}

impl HostsPanelHost for DesktopHostsPanelHost<'_> {
    fn hosts(&self) -> Vec<HostPanelRow> {
        crate::packages::app_client::src::stores::hosts::hosts_store().hosts().iter().map(|value| {
            use crate::packages::app_components::src::composables::desktopHost as host;
            let optional = |key| value.get(key).and_then(Value::as_str).filter(|value| !value.is_empty()).map(str::to_string);
            HostPanelRow { id: host::string(value, "id"), name: optional("name"), host: host::string(value, "host"), identity_file: optional("identityFile"), remote_bin: optional("remoteBin"),
                enabled: value.get("enabled").and_then(Value::as_bool) != Some(false), connect_error: optional("connectError"), connect_failure: optional("connectFailure"), remote_version: optional("remoteVersion") }
        }).collect()
    }
    fn host_connecting(&self, id: &str) -> bool { crate::packages::app_client::src::stores::hosts::hosts_store().connecting().get(id) == Some(&true) }
    fn host_needs_login(&self, id: &str) -> bool { crate::packages::app_client::src::stores::hosts::hosts_store().needs_login(Some(id)) }
    fn host_copy_status(&self, id: &str) -> Option<String> {
        use crate::packages::app_client::src::stores::hosts::{hosts_store, HostProviderCopy};
        hosts_store().provider_copies().get(id).map(|copy| match copy { HostProviderCopy::Copying => "copying", HostProviderCopy::Failed => "failed", HostProviderCopy::Done { .. } => "done" }.into())
    }
    fn host_account(&self, id: &str) -> Option<String> {
        use crate::packages::app_client::src::stores::hosts::{hosts_store, HostAccount};
        hosts_store().accounts().get(id).map(|account| match account { HostAccount::SignedIn { .. } => "signedIn", HostAccount::SignedOut { .. } => "signedOut" }.into())
    }
    fn focus_host_id(&self) -> Option<String> { crate::packages::app_client::src::stores::hosts::hosts_store().focus_host_id() }
    fn add_if_empty(&self) -> bool { crate::packages::app_client::src::stores::hosts::hosts_store().add_if_empty() }
    fn loaded(&self) -> bool { crate::packages::app_client::src::stores::hosts::hosts_store().loaded() }
    fn request_focus(&mut self, id: Option<&str>) { crate::packages::app_client::src::stores::hosts::hosts_store().request_focus(id.map(str::to_string), false); }
    fn take_add_if_empty(&mut self) { crate::packages::app_client::src::stores::hosts::hosts_store().take_add_if_empty(); }
    fn load_ssh_config(&mut self) -> Result<(Option<String>, bool, Vec<SshConfigHostEntry>), String> {
        let value = crate::packages::app_client::src::stores::hosts::hosts_store().load_ssh_config()?;
        let entries = value.get("hosts").and_then(Value::as_array).ok_or("SSH config response requires hosts")?.iter().map(|entry| {
            let alias = entry.get("alias").and_then(Value::as_str).ok_or("SSH config entry requires alias")?.into();
            Ok(SshConfigHostEntry { alias, host_name: entry.get("hostName").and_then(Value::as_str).map(str::to_string), user: entry.get("user").and_then(Value::as_str).map(str::to_string),
                port: entry.get("port").and_then(Value::as_u64).and_then(|port| u16::try_from(port).ok()) })
        }).collect::<Result<_, String>>()?;
        Ok((value.get("configPath").and_then(Value::as_str).map(str::to_string), value.get("exists").and_then(Value::as_bool).unwrap_or(false), entries))
    }
    fn pick_identity_file(&mut self, default_dir: Option<&str>) -> Option<String> { (self.pick_identity)(default_dir) }
    fn load_account(&mut self, id: &str) { crate::packages::app_client::src::stores::hosts::hosts_store().load_account(id); }
    fn test_host(&mut self, def: &HostDraftDefinition) -> Result<(bool, Option<String>, String, String, String), String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        use crate::packages::app_components::src::composables::useHostFailureText::{host_failure_hint, host_failure_label};
        let value = crate::packages::app_client::src::stores::hosts::hosts_store().test(&native_host_definition(def), None)?;
        let failure = value.get("connectFailure").and_then(Value::as_str).map(str::to_string);
        let detail = host::string(&value, "connectError"); let translator = HostPanelTranslator(self.locale);
        let reason = host_failure_label(&translator, failure.as_deref(), value.get("remoteVersion").and_then(Value::as_str));
        let reason = if reason.is_empty() { detail.lines().next().unwrap_or_default().into() } else { reason };
        let hint = host_failure_hint(&translator, failure.as_deref(), Some(&def.host), def.name.as_deref());
        Ok((host::boolean(&value, "connected"), failure, reason, hint, detail))
    }
    fn save_host(&mut self, id: &str, def: &HostDraftDefinition) -> Result<(), String> { crate::packages::app_client::src::stores::hosts::hosts_store().save(id, &native_host_definition(def)) }
    fn connect_host(&mut self, id: &str) -> Result<(), String> {
        let store = crate::packages::app_client::src::stores::hosts::hosts_store(); store.connect(id)?; store.load().map(|_| ())
    }
    fn copy_providers(&mut self, id: &str) { crate::packages::app_client::src::stores::hosts::hosts_store().copy_providers(id); }
    fn sign_out_host(&mut self, id: &str) -> Result<(), String> { crate::packages::app_client::src::stores::hosts::hosts_store().sign_out(id) }
    fn remove_host(&mut self, id: &str) -> Result<(), String> { crate::packages::app_client::src::stores::hosts::hosts_store().remove(id) }
    fn load_hosts_store(&mut self) -> Result<(), String> { crate::packages::app_client::src::stores::hosts::hosts_store().load().map(|_| ()) }
    fn confirm_delete(&mut self, name: &str) -> bool { (self.confirm)("delete", name) }
    fn confirm_copy(&mut self, name: &str) -> bool { (self.confirm)("copy", name) }
    fn new_uuid_prefix(&mut self) -> String { crate::apps::desktop::src::main::browser::browser_elements_read::uuid_v4().chars().take(8).collect() }
    fn failure_label(&self, failure: Option<&str>, version: Option<&str>) -> String {
        crate::packages::app_components::src::composables::useHostFailureText::host_failure_label(&HostPanelTranslator(self.locale), failure, version)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostsPanelState {
    pub page_mode: String,
    pub add_tab: String,
    pub original_id: String,
    pub name: String,
    pub host: String,
    pub identity_file: String,
    pub remote_bin: String,
    pub advanced_open: bool,
    pub open_detail_id: String,
    pub copy_feedback_id: String,
    pub busy: bool,
    pub testing: bool,
    pub error: String,
    pub test_failure: Option<HostTestFailureView>,
    pub pending_ids: std::collections::BTreeSet<String>,
    pub flash_id: String,
    pub load_failed: bool,
    pub ssh_config_path: Option<String>,
    pub ssh_hosts_exists: bool,
    pub ssh_hosts: Vec<SshConfigHostEntry>,
    pub ssh_hosts_loaded: bool,
    pub ssh_hosts_loading: bool,
    pub ssh_hosts_failed: bool,
    pub adding_host: String,
    pub target_touched: bool,
    pub row_menu_open: bool,
    pub row_menu_id: String,
}

impl HostsPanelState {
    pub fn display_name(row: &HostPanelRow) -> String {
        row.name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&row.id)
            .to_string()
    }

    pub fn enabled(&self, row: &HostPanelRow) -> bool {
        row.enabled
    }

    pub fn connection_state(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> &'static str {
        if !row.enabled {
            return "disabled";
        }
        if self.pending_ids.contains(&row.id) || host.host_connecting(&row.id) {
            return "connecting";
        }
        if row.connect_error.is_some() || row.connect_failure.is_some() {
            return "failed";
        }
        "ready"
    }

    pub fn retrying(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> bool {
        self.connection_state(host, row) == "connecting"
            && (row.connect_error.is_some() || row.connect_failure.is_some())
    }

    pub fn status_label(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> String {
        if self.retrying(host, row) {
            "workspace.hostState.retrying".to_string()
        } else {
            format!("workspace.hostState.{}", self.connection_state(host, row))
        }
    }

    pub fn shows_failure(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> bool {
        self.connection_state(host, row) == "failed" || self.retrying(host, row)
    }

    pub fn copy_feedback(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> Option<String> {
        if self.copy_feedback_id == row.id && self.connection_state(host, row) == "ready" {
            host.host_copy_status(&row.id)
        } else {
            None
        }
    }

    pub fn row_notice(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> Option<&'static str> {
        if self.connection_state(host, row) == "ready" && host.host_needs_login(&row.id) {
            return Some("needsModels");
        }
        match self.copy_feedback(host, row).as_deref() {
            Some("failed") => Some("copyFailed"),
            Some("copying") => Some("copying"),
            Some("done") => Some("copied"),
            _ => None,
        }
    }

    pub fn is_expandable(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> bool {
        if self.shows_failure(host, row) {
            return true;
        }
        matches!(self.row_notice(host, row), Some("needsModels" | "copyFailed"))
    }

    pub fn failure_open(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> bool {
        self.open_detail_id == row.id && self.shows_failure(host, row)
    }

    pub fn toggle_detail(&mut self, id: &str) {
        self.open_detail_id = if self.open_detail_id == id {
            String::new()
        } else {
            id.to_string()
        };
    }

    pub fn on_row_lead_click(&mut self, host: &dyn HostsPanelHost, row: &HostPanelRow) {
        if self.is_expandable(host, row) {
            self.toggle_detail(&row.id);
        }
    }

    pub fn row_failure_summary(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> String {
        let lbl = host.failure_label(row.connect_failure.as_deref(), row.remote_version.as_deref());
        if !lbl.is_empty() {
            return lbl;
        }
        row.connect_error
            .as_deref()
            .and_then(|e| e.lines().next())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("settings.hosts.showDetails")
            .to_string()
    }

    pub fn notice_open(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> bool {
        self.open_detail_id == row.id
            && matches!(self.row_notice(host, row), Some("needsModels" | "copyFailed"))
    }

    pub fn notice_text(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> &'static str {
        match self.row_notice(host, row) {
            Some("needsModels") => "settings.hosts.setupNeeded",
            Some("copyFailed") => "settings.hosts.copyFailedStatus",
            Some("copying") => "settings.hosts.copyingStatus",
            Some("copied") => "settings.hosts.localCopied",
            _ => "",
        }
    }

    pub fn setup_text(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> &'static str {
        match self.copy_feedback(host, row).as_deref() {
            Some("failed") => "settings.hosts.localFailed",
            _ => "settings.hosts.setupHint",
        }
    }

    pub fn dot_for(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> &'static str {
        match self.connection_state(host, row) {
            "ready" => "ok",
            "connecting" => "running",
            "failed" => "error",
            _ => "idle",
        }
    }

    pub fn clear_result(&mut self) {
        self.error.clear();
        self.test_failure = None;
    }

    pub fn cancel_test(&mut self) {
        self.testing = false;
        self.clear_result();
    }

    pub fn flash_row(&mut self, host_id: &str) {
        self.flash_id = host_id.to_string();
    }

    pub fn apply_focus_host(&mut self, host: &mut dyn HostsPanelHost) {
        let target_id = host.focus_host_id();
        let open_add = host.add_if_empty();
        if target_id.is_none() && !open_add {
            return;
        }
        if !host.loaded() {
            return;
        }
        let rows = host.hosts();
        let row = target_id.as_deref().and_then(|id| rows.iter().find(|r| r.id == id));
        host.request_focus(None);
        self.cancel_test();
        self.fill_form(None);
        self.page_mode = "list".to_string();
        if open_add && rows.is_empty() {
            self.start_add(host);
            return;
        }
        if let Some(row) = row {
            if self.is_expandable(host, row) {
                self.open_detail_id = row.id.clone();
            }
            self.flash_row(&row.id);
        }
    }

    pub fn load_hosts(&mut self, host: &mut dyn HostsPanelHost) {
        if self.ssh_hosts_loading {
            return;
        }
        self.ssh_hosts_loading = true;
        self.ssh_hosts_failed = false;
        match host.load_ssh_config() {
            Ok((path, exists, entries)) => {
                self.ssh_config_path = path;
                self.ssh_hosts_exists = exists;
                self.ssh_hosts = entries;
                self.ssh_hosts_loaded = true;
            }
            Err(_) => {
                self.ssh_hosts_failed = true;
            }
        }
        self.ssh_hosts_loading = false;
    }

    pub fn host_target(entry: &SshConfigHostEntry) -> String {
        let hn = entry.host_name.as_deref().unwrap_or(&entry.alias);
        let with_user = match &entry.user {
            Some(u) => format!("{u}@{hn}"),
            None => hn.to_string(),
        };
        match entry.port {
            Some(p) => format!("{with_user}:{p}"),
            None => with_user,
        }
    }

    pub fn available_name(&self, host: &dyn HostsPanelHost, alias: &str) -> String {
        let base: String = alias.chars().take(64).collect();
        let taken: std::collections::HashSet<String> = host.hosts().iter().map(Self::display_name).collect();
        if !taken.contains(&base) {
            return base;
        }
        let stem: String = base.chars().take(60).collect();
        let mut suffix = 2usize;
        while taken.contains(&format!("{stem}-{suffix}")) {
            suffix += 1;
        }
        format!("{stem}-{suffix}")
    }

    pub fn toggle_row_menu(&mut self, host: &mut dyn HostsPanelHost, row: &HostPanelRow) {
        if self.row_menu_open && self.row_menu_id == row.id {
            self.row_menu_open = false;
            return;
        }
        if self.connection_state(host, row) == "ready" && host.host_account(&row.id).is_none() {
            host.load_account(&row.id);
        }
        self.row_menu_id = row.id.clone();
        self.row_menu_open = true;
    }

    pub fn browse_identity_file(&mut self, host: &mut dyn HostsPanelHost) {
        let default_dir = self.ssh_config_path.as_deref().and_then(|p| {
            let idx = p.rfind(|c| c == '/' || c == '\\')?;
            Some(&p[..idx])
        });
        if let Some(picked) = host.pick_identity_file(default_dir) {
            self.identity_file = picked;
            self.clear_result();
        }
    }

    pub fn fill_form(&mut self, row: Option<&HostPanelRow>) {
        self.original_id = row.map(|r| r.id.clone()).unwrap_or_default();
        self.name = row.map(Self::display_name).unwrap_or_default();
        self.host = row.map(|r| r.host.clone()).unwrap_or_default();
        self.identity_file = row.and_then(|r| r.identity_file.clone()).unwrap_or_default();
        self.remote_bin = row.and_then(|r| r.remote_bin.clone()).unwrap_or_default();
        self.advanced_open = !self.remote_bin.is_empty();
        self.target_touched = false;
        self.clear_result();
    }

    pub fn open_add_page(&mut self, host: &dyn HostsPanelHost) {
        let configured: std::collections::HashSet<String> = host.hosts().into_iter().map(|r| r.host).collect();
        let has_detected = self.ssh_hosts.iter().any(|e| !configured.contains(&e.alias));
        self.add_tab = if has_detected { "config" } else { "manual" }.to_string();
    }

    pub fn start_add(&mut self, host: &mut dyn HostsPanelHost) {
        host.take_add_if_empty();
        self.row_menu_open = false;
        self.fill_form(None);
        self.page_mode = "add".to_string();
        if !self.ssh_hosts_loaded {
            self.load_hosts(host);
        }
        self.open_add_page(host);
    }

    pub fn set_add_source(&mut self, source: &str) {
        let next = if source == "manual" { "manual" } else { "config" };
        if self.add_tab == next {
            return;
        }
        if next == "config" {
            self.cancel_test();
        }
        self.add_tab = next.to_string();
        self.clear_result();
    }

    pub fn start_edit(&mut self, row: &HostPanelRow) {
        self.row_menu_open = false;
        self.fill_form(Some(row));
        self.page_mode = "edit".to_string();
    }

    pub fn back(&mut self) {
        self.cancel_test();
        self.fill_form(None);
        self.page_mode = "list".to_string();
    }

    pub fn cancel(&mut self) {
        if self.testing {
            self.cancel_test();
        } else {
            self.back();
        }
    }

    pub fn on_keydown(&mut self, key: &str) -> bool {
        if key != "Escape" || self.busy {
            return false;
        }
        if self.page_mode == "list" && !self.testing {
            return false;
        }
        self.cancel();
        true
    }

    pub fn draft_definition(&self, original: Option<&HostPanelRow>) -> HostDraftDefinition {
        let display_name = self.name.trim();
        let target = self.host.trim();
        let normalized_host = if !target.contains("://") && target.split(':').count() == 2 && target.split(':').nth(1).is_some_and(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty()) {
            format!("ssh://{target}")
        } else {
            target.to_string()
        };
        let unnamed = original.is_some_and(|o| o.name.is_none() && display_name == o.id);
        HostDraftDefinition {
            host: normalized_host,
            identity_file: (!self.identity_file.trim().is_empty()).then(|| self.identity_file.trim().to_string()),
            remote_bin: (!self.remote_bin.trim().is_empty()).then(|| self.remote_bin.trim().to_string()),
            name: (!unnamed).then(|| display_name.to_string()),
            enabled: original.and_then(|o| (!o.enabled).then_some(false)),
        }
    }

    pub fn connection_key(def: &HostDraftDefinition) -> String {
        json!([def.host, def.identity_file, def.remote_bin]).to_string()
    }

    pub fn test(&mut self, host: &mut dyn HostsPanelHost, original: Option<&HostPanelRow>) -> bool {
        self.testing = true;
        self.clear_result();
        let def = self.draft_definition(original);
        let ok = match host.test_host(&def) {
            Ok((true, _, _, _, _)) => true,
            Ok((false, failure, reason, hint, detail)) => {
                self.test_failure = Some(HostTestFailureView { failure, reason, hint, detail });
                false
            }
            Err(detail) => {
                self.test_failure = Some(HostTestFailureView {
                    failure: None,
                    reason: String::new(),
                    hint: String::new(),
                    detail,
                });
                false
            }
        };
        self.testing = false;
        ok
    }

    pub fn new_host_id(&self, host: &mut dyn HostsPanelHost) -> String {
        let existing: std::collections::HashSet<String> = host.hosts().into_iter().map(|r| r.id).collect();
        loop {
            let prefix = host.new_uuid_prefix();
            let id = format!("host-{prefix}");
            if !existing.contains(&id) {
                return id;
            }
        }
    }

    pub fn write_host(
        &mut self,
        host: &mut dyn HostsPanelHost,
        existing_id: &str,
        saved: &HostDraftDefinition,
        expand_on_failure: bool,
    ) -> Option<String> {
        self.busy = true;
        self.clear_result();
        let host_id = if existing_id.is_empty() {
            self.new_host_id(host)
        } else {
            existing_id.to_string()
        };
        let out = if host.save_host(&host_id, saved).is_err() {
            self.error = "settings.hosts.saveFailed".to_string();
            None
        } else {
            self.back();
            self.flash_row(&host_id);
            if saved.enabled != Some(false) {
                self.reconnect(host, &host_id, expand_on_failure);
            }
            Some(host_id)
        };
        self.busy = false;
        out
    }

    pub fn save(&mut self, host: &mut dyn HostsPanelHost) -> bool {
        self.target_touched = true;
        if self.busy || self.testing || self.name.trim().is_empty() || self.host.trim().is_empty() {
            return false;
        }
        let orig = host.hosts().into_iter().find(|r| r.id == self.original_id);
        let saved = self.draft_definition(orig.as_ref());
        let needs_test = saved.enabled != Some(false)
            && orig.as_ref().is_none_or(|b| {
                Self::connection_key(&saved)
                    != json!([b.host, b.identity_file, b.remote_bin]).to_string()
            });
        if needs_test && !self.test(host, orig.as_ref()) {
            return false;
        }
        self.write_host(host, &self.original_id.clone(), &saved, false).is_some()
    }

    pub fn save_anyway(&mut self, host: &mut dyn HostsPanelHost) -> bool {
        if self.busy || self.testing || self.name.trim().is_empty() || self.host.trim().is_empty() {
            return false;
        }
        let orig = host.hosts().into_iter().find(|r| r.id == self.original_id);
        let saved = self.draft_definition(orig.as_ref());
        self.write_host(host, &self.original_id.clone(), &saved, true).is_some()
    }

    pub fn add_host(&mut self, host: &mut dyn HostsPanelHost, entry: &SshConfigHostEntry) {
        if self.busy || self.testing || !self.adding_host.is_empty() {
            return;
        }
        self.adding_host = entry.alias.clone();
        let def = HostDraftDefinition {
            host: entry.alias.clone(),
            name: Some(self.available_name(host, &entry.alias)),
            ..HostDraftDefinition::default()
        };
        let _ = self.write_host(host, "", &def, true);
        self.adding_host.clear();
    }

    pub fn set_enabled(&mut self, host: &mut dyn HostsPanelHost, row: &HostPanelRow, value: bool) {
        if self.pending_ids.contains(&row.id) || self.busy || value == row.enabled {
            return;
        }
        self.error.clear();
        self.pending_ids.insert(row.id.clone());
        let def = HostDraftDefinition {
            host: row.host.clone(),
            identity_file: row.identity_file.clone(),
            remote_bin: row.remote_bin.clone(),
            name: row.name.clone(),
            enabled: (!value).then_some(false),
        };
        let ok = host.save_host(&row.id, &def).is_ok();
        self.pending_ids.remove(&row.id);
        if !ok {
            self.error = "settings.hosts.saveFailed".to_string();
            return;
        }
        if value {
            self.reconnect(host, &row.id, false);
        }
    }

    pub fn copy_row(&mut self, host: &mut dyn HostsPanelHost, host_id: &str) {
        self.copy_feedback_id = host_id.to_string();
        host.copy_providers(host_id);
    }

    pub fn copy_to_row(&mut self, host: &mut dyn HostsPanelHost, row: &HostPanelRow) {
        self.row_menu_open = false;
        if host.confirm_copy(&Self::display_name(row)) {
            self.copy_row(host, &row.id);
        }
    }

    pub fn reconnect(&mut self, host: &mut dyn HostsPanelHost, host_id: &str, expand_on_failure: bool) {
        self.row_menu_open = false;
        if host.connect_host(host_id).is_err() {
            self.reload(host);
        }
        if expand_on_failure {
            if let Some(row) = host.hosts().into_iter().find(|r| r.id == host_id) {
                if self.connection_state(host, &row) == "failed" {
                    self.open_detail_id = host_id.to_string();
                }
            }
        }
    }

    pub fn account(&self, host: &dyn HostsPanelHost, row: &HostPanelRow) -> Option<String> {
        if self.connection_state(host, row) == "ready" {
            host.host_account(&row.id)
        } else {
            None
        }
    }

    pub fn sign_out_label() -> &'static str {
        "settings.hosts.kimiSignOut"
    }

    pub fn sign_out_row(&mut self, host: &mut dyn HostsPanelHost, host_id: &str) {
        self.row_menu_open = false;
        self.error.clear();
        if host.sign_out_host(host_id).is_err() {
            self.error = "settings.hosts.signOutFailed".to_string();
        }
    }

    pub fn remove(&mut self, host: &mut dyn HostsPanelHost, row: &HostPanelRow) {
        self.row_menu_open = false;
        if self.busy || !host.confirm_delete(&Self::display_name(row)) {
            return;
        }
        self.busy = true;
        self.error.clear();
        if host.remove_host(&row.id).is_ok() {
            self.back();
        } else {
            self.error = "settings.hosts.deleteFailed".to_string();
        }
        self.busy = false;
    }

    pub fn reload(&mut self, host: &mut dyn HostsPanelHost) {
        self.load_failed = host.load_hosts_store().is_err();
    }
}
