//! Desktop methods ported from chat/WorkspaceTrustDialog.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::packages::app_client::src::lib::chat_gate::{
    compute_gate_verdict, ChatGateInput, ChatGateVerdict,
    MANAGED_KIMI_CODE_PROVIDER_ID as CHAT_GATE_MANAGED_PROVIDER_ID,
};
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn chat_gate_verdict(&self) -> &'static str {
        let session_row = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id));
        let session_model = session_row.map(|s| s.model.clone()).unwrap_or_default();
        let resolved = self
            .models
            .iter()
            .find(|m| m.id == session_model)
            .or_else(|| self.models.iter().find(|m| m.id == self.cc_default_model));
        if resolved.is_none()
            && !self.models_loaded
            && !self.models.is_empty()
            && session_row.is_some_and(|s| s.model.is_empty())
        {
            return "ok";
        }
        let verdict = compute_gate_verdict(ChatGateInput {
            chat_model: resolved.map(|m| m.id.clone()),
            chat_model_managed: resolved
                .is_some_and(|m| m.provider == CHAT_GATE_MANAGED_PROVIDER_ID),
            models_ready: self.models_loaded,
            has_models: !self.models.is_empty(),
            signed_in: self.auth_signed_in == Some(true),
            is_free: self.auth_is_free,
        });
        match verdict {
            ChatGateVerdict::Ok => "ok",
            ChatGateVerdict::Login => "login",
            ChatGateVerdict::Upgrade => "upgrade",
            ChatGateVerdict::PickModel => "pick-model",
            ChatGateVerdict::ConfigureModel => "configure-model",
        }
    }
}

pub fn on_dialog_close(host: &mut Desktop, cx: &mut Context<Desktop>) {
    host.trust_gate_open = false;
    cx.notify();
}

pub fn on_keydown(host: &mut Desktop, key: &str, cx: &mut Context<Desktop>) -> bool {
    if key == "Escape" && host.trust_gate_open {
        on_dialog_close(host, cx);
        return true;
    }
    false
}

pub fn workspace_trust_dialog_el(
    root_path: &str,
    title: &str,
    error: Option<&str>,
    busy_label: Option<&str>,
    footer_actions: Vec<AnyElement>,
    th: Theme,
) -> Div {
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()))
        .child(div().rounded(px(6.)).bg(th.sunken).px(px(8.)).py(px(6.)).text_size(px(11.)).text_color(th.muted).child(root_path.to_string()));
    if let Some(error) = error {
        dialog = dialog.child(div().id("workspace-trust-error").text_size(px(12.)).text_color(th.danger).child(error.to_string()));
    }
    if let Some(label) = busy_label {
        dialog = dialog.child(div().id("workspace-trust-busy").text_size(px(12.)).text_color(th.muted).child(label.to_string()));
    }
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        dialog = dialog.child(foot);
    }
    dialog
}

impl Desktop {

    pub fn active_trust_root(&self) -> Option<String> {
        if let Some(id) = self.selected.as_ref() {
            if let Some(row) = self.sessions.iter().find(|s| &s.id == id) {
                if !row.workspace_root.is_empty() {
                    return Some(row.workspace_root.clone());
                }
                if !row.cwd.is_empty() {
                    return Some(row.cwd.clone());
                }
                return None;
            }
            return None;
        }
        let root = workspace_root();
        if root.is_empty() {
            None
        } else {
            Some(root)
        }
    }

    pub fn active_trust_target(&self) -> Option<WorkspaceTrustTarget> {
        let root = self.active_trust_root()?;
        let row = self.selected.as_ref().and_then(|id| self.sessions.iter().find(|row| &row.id == id));
        Some(WorkspaceTrustTarget::new(root, row.map(|row| row.workspace_id.clone()), row.map(|row| row.host_id.clone())))
    }

    pub fn active_trust_key(&self) -> Option<String> {
        self.active_trust_target().map(|target| self.workspace_trust.key(&target))
    }

    pub fn ws_trust_show(&self, key: &str) -> bool {
        self.workspace_trust.trusted.get(key) != Some(&true) || self.workspace_trust.errors.contains_key(key) || self.workspace_trust.pending.contains_key(key)
    }

    pub fn ws_trust_denied(&self, key: &str) -> bool {
        self.workspace_trust.trusted.get(key) == Some(&false) || self.workspace_trust.errors.contains_key(key)
    }

    pub fn ws_trust_pending(&self, key: &str) -> bool {
        self.ws_trust_show(key) && !self.ws_trust_denied(key)
    }

    pub fn ws_trust_pending_active(&self) -> bool {
        self.active_trust_key().map(|key| self.ws_trust_pending(&key)).unwrap_or(false)
    }

    pub fn show_trust_dialog(&self) -> bool {
        let Some(key) = self.active_trust_key() else { return false; };
        if !self.ws_trust_denied(&key) { return false; }
        if self.trust_gate_open { return true; }
        let is_empty_draft = self.lines.is_empty() && (self.loaded || self.selected.is_none());
        (is_empty_draft || self.workspace_trust.errors.contains_key(&key)) && !self.workspace_trust.rejected.contains(&key)
    }

    pub fn request_workspace_trust(&mut self, target: WorkspaceTrustTarget, trusted: Option<bool>, cx: &mut Context<Self>) {
        let Some(request) = self.workspace_trust.begin(target) else { return; };
        let command = match trusted {
            Some(value) => UiCmd::SetWorkspaceTrust(request.clone(), value),
            None => UiCmd::FetchWorkspaceTrust(request.clone()),
        };
        if self.cmd_tx.send(command).is_err() {
            let key = if trusted.is_some() { "workspace.trust.writeFailedTitle" } else { "workspace.trust.readFailedTitle" };
            let error = t(self.locale(), key).to_string();
            self.workspace_trust.settle(&WorkspaceTrustReply { request, workspace_id: None, result: Err(error) });
        }
        cx.notify();
    }

    pub fn fetch_workspace_trust(&mut self, target: WorkspaceTrustTarget, cx: &mut Context<Self>) {
        self.request_workspace_trust(target, None, cx);
    }

    pub fn fetch_active_trust(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self.active_trust_target() { self.fetch_workspace_trust(target, cx); }
    }

    pub fn gate_submit_for_trust(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(target) = self.active_trust_target() else { return self.selected.is_none(); };
        let key = self.workspace_trust.key(&target);
        if !self.ws_trust_show(&key) { return true; }
        if self.ws_trust_denied(&key) { self.trust_gate_open = true; }
        if !self.ws_trust_denied(&key) || self.workspace_trust.errors.contains_key(&key) {
            self.fetch_workspace_trust(target, cx);
        }
        cx.notify();
        false
    }

    pub fn set_workspace_trust_by_root(&mut self, root: String, workspace_id: Option<String>, trusted: bool, cx: &mut Context<Self>) {
        let host_id = if let Some(id) = workspace_id.as_deref().filter(|id| !id.is_empty()) {
            if let Some(row) = self.sessions.iter().find(|row| row.workspace_id == id) {
                Some(row.host_id.clone())
            } else {
                let entry = self.settings_data.get("workspaces").and_then(|data| {
                    Self::settings_array(data, &["items", "workspaces"]).into_iter().find(|row| row.get("id").and_then(Value::as_str) == Some(id))
                });
                let Some(entry) = entry else {
                    self.status = t(self.locale(), "workspace.trust.writeFailedTitle").to_string();
                    cx.notify();
                    return;
                };
                entry.get("host_id").or_else(|| entry.get("hostId")).and_then(Value::as_str).map(str::to_string)
            }
        } else { None };
        self.request_workspace_trust(WorkspaceTrustTarget::new(root, workspace_id, host_id), Some(trusted), cx);
    }

    pub fn trust_active_workspace(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self.active_trust_target() { self.request_workspace_trust(target, Some(true), cx); }
    }

    pub fn reject_active_trust(&mut self, cx: &mut Context<Self>) {
        self.trust_gate_open = false;
        if self.lines.is_empty() {
            if let Some(key) = self.active_trust_key() { self.workspace_trust.rejected.insert(key); }
        }
        cx.notify();
    }
}
