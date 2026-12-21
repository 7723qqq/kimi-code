//! Desktop methods ported from chat/WorkspaceTrustDialog.rs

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
        if let Some(m) = resolved {
            let managed = m.provider == "managed:kimi-code";
            return if self.auth_is_free && managed {
                "upgrade"
            } else {
                "ok"
            };
        }
        if self.models_loaded {
            return "ok";
        }
        if !self.models.is_empty() {
            if session_row.is_some_and(|s| s.model.is_empty()) {
                return "ok";
            }
            return "pick-model";
        }
        match self.auth_signed_in {
            Some(true) => {
                if self.auth_is_free {
                    "upgrade"
                } else {
                    "configure-model"
                }
            }
            _ => "login",
        }
    }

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

    pub fn active_trust_key(&self) -> Option<String> {
        self.active_trust_root().map(|r| normalize_ws_key(&r))
    }

    pub fn ws_trust_show(&self, key: &str) -> bool {
        self.trust_by_root.get(key) != Some(&true) || self.trust_error_by_root.contains_key(key)
    }

    pub fn ws_trust_denied(&self, key: &str) -> bool {
        self.trust_by_root.get(key) == Some(&false)
            || self.trust_error_by_root.contains_key(key)
    }

    pub fn ws_trust_pending(&self, key: &str) -> bool {
        self.ws_trust_show(key) && !self.ws_trust_denied(key)
    }

    pub fn ws_trust_pending_active(&self) -> bool {
        self.active_trust_key()
            .map(|k| self.ws_trust_pending(&k))
            .unwrap_or(false)
    }

    pub fn show_trust_dialog(&self) -> bool {
        let Some(key) = self.active_trust_key() else {
            return false;
        };
        if !self.ws_trust_denied(&key) {
            return false;
        }
        if self.trust_gate_open {
            return true;
        }
        let is_empty_draft = self.lines.is_empty() && (self.loaded || self.selected.is_none());
        let rejected = self.trust_rejected_roots.iter().any(|r| r == &key);
        is_empty_draft && !rejected
    }

    pub fn fetch_workspace_trust(&mut self, root: String, cx: &mut Context<Self>) {
        let key = normalize_ws_key(&root);
        if key.is_empty() || self.trust_loading_roots.contains(&key) {
            return;
        }
        self.trust_loading_roots.insert(key);
        let _ = self.cmd_tx.send(UiCmd::FetchWorkspaceTrust(root));
        cx.notify();
    }

    pub fn fetch_active_trust(&mut self, cx: &mut Context<Self>) {
        if let Some(root) = self.active_trust_root() {
            self.fetch_workspace_trust(root, cx);
        }
    }

    pub fn gate_submit_for_trust(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.active_trust_key() else {
            return true;
        };
        if !self.ws_trust_show(&key) {
            return true;
        }
        if self.ws_trust_denied(&key) {
            self.trust_gate_open = true;
            if self.trust_error_by_root.contains_key(&key) {
                if let Some(root) = self.active_trust_root() {
                    self.fetch_workspace_trust(root, cx);
                }
            }
        } else if let Some(root) = self.active_trust_root() {
            self.fetch_workspace_trust(root, cx);
        }
        cx.notify();
        false
    }

    pub fn set_workspace_trust_by_root(
        &mut self,
        root: String,
        workspace_id: Option<String>,
        trusted: bool,
        cx: &mut Context<Self>,
    ) {
        let key = normalize_ws_key(&root);
        if key.is_empty() || self.trust_loading_roots.contains(&key) {
            return;
        }
        self.trust_loading_roots.insert(key);
        let _ = self
            .cmd_tx
            .send(UiCmd::SetWorkspaceTrust(root, workspace_id, trusted));
        cx.notify();
    }

    pub fn trust_active_workspace(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_trust_root() else {
            return;
        };
        let key = normalize_ws_key(&root);
        if self.trust_loading_roots.contains(&key) {
            return;
        }
        let workspace_id = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|row| row.workspace_id.clone())
            .filter(|s| !s.is_empty());
        self.set_workspace_trust_by_root(root, workspace_id, true, cx);
    }

    pub fn reject_active_trust(&mut self, cx: &mut Context<Self>) {
        self.trust_gate_open = false;
        if self.lines.is_empty() {
            if let Some(key) = self.active_trust_key() {
                if !self.trust_rejected_roots.iter().any(|r| r == &key) {
                    self.trust_rejected_roots.push(key);
                }
            }
        }
        cx.notify();
    }
}
