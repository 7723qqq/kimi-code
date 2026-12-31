//! Desktop methods ported from stores/permissions.rs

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

    pub fn perm_resolved_default(&self) -> String {
        if self.perm_sticky_at_ms > 0 && self.perm_sticky_at_ms >= self.perm_daemon_default_at_ms {
            self.perm_sticky.clone()
        } else {
            self.perm_daemon_default
                .clone()
                .unwrap_or_else(|| "manual".to_string())
        }
    }

    pub fn perm_for_session(&self, sid: &str) -> Option<String> {
        self.perm_explicit
            .get(sid)
            .cloned()
            .or_else(|| self.perm_modes.get(sid).cloned())
    }

    pub fn perm_for_draft(&self) -> String {
        self.perm_draft_pick
            .clone()
            .unwrap_or_else(|| self.perm_resolved_default())
    }

    pub fn perm_for_draft_prompt(&self) -> Option<String> {
        if let Some(pick) = &self.perm_draft_pick {
            return Some(pick.clone());
        }
        if self.perm_sticky_at_ms >= self.perm_run_started_at_ms {
            return Some(self.perm_sticky.clone());
        }
        if !self.perm_daemon_default_seen {
            return None;
        }
        if self.perm_sticky_at_ms > 0 && self.perm_sticky_at_ms >= self.perm_daemon_default_at_ms {
            return Some(self.perm_sticky.clone());
        }
        Some(
            self.perm_daemon_default
                .clone()
                .unwrap_or_else(|| "manual".to_string()),
        )
    }

    pub fn perm_for_active(&self) -> String {
        match &self.selected {
            Some(sid) => self
                .perm_for_session(sid)
                .unwrap_or_else(|| self.perm_resolved_default()),
            None => self.perm_for_draft(),
        }
    }

    pub fn perm_sync_display(&mut self) {
        self.perm_mode = self.perm_for_active();
    }

    pub fn perm_set_sticky(&mut self, mode: &str) {
        self.perm_sticky = mode.to_string();
        self.perm_sticky_at_ms = perm_now_ms();
        self.save_ui_state();
    }

    pub fn perm_begin_explicit_write(&mut self, sid: &str, mode: &str) -> u64 {
        self.perm_explicit_write_seq += 1;
        let seq = self.perm_explicit_write_seq;
        self.perm_explicit.insert(sid.to_string(), mode.to_string());
        self.perm_explicit_seq.insert(sid.to_string(), seq);
        seq
    }

    pub fn perm_pick_in_session(&mut self, sid: &str, mode: &str) -> u64 {
        let seq = self.perm_begin_explicit_write(sid, mode);
        self.perm_sticky_seq = seq;
        self.perm_set_sticky(mode);
        seq
    }

    pub fn perm_pick_in_draft(&mut self, mode: &str) {
        self.perm_draft_pick = Some(mode.to_string());
        self.perm_set_sticky(mode);
        self.perm_sticky_seq = 0;
    }

    pub fn set_permission(&mut self, mode: &str) {
        let sid = self.selected.clone().filter(|s| !s.is_empty());
        match sid {
            Some(sid) => {
                self.perm_pick_in_session(&sid, mode);
                self.perm_mode = mode.to_string();
                self.note_submit_prep_start(&sid);
                let _ = self
                    .cmd_tx
                    .send(UiCmd::SetPermMode(sid, mode.to_string()));
            }
            None => {
                self.perm_pick_in_draft(mode);
                self.perm_mode = mode.to_string();
            }
        }
    }

    pub fn perm_enter_draft(&mut self) {
        self.perm_draft_pick = None;
        self.perm_draft_generation += 1;
    }

    pub fn perm_materialize_draft(&mut self, sid: &str, mode: Option<&str>) {
        let Some(mode) = mode else { return };
        if self.perm_explicit.contains_key(sid) {
            return;
        }
        self.perm_begin_explicit_write(sid, mode);
    }

    pub fn perm_settle_explicit(&mut self, sid: &str, seq: Option<u64>, ok: bool) {
        let Some(seq) = seq else { return };
        if self.perm_explicit_seq.get(sid).copied() != Some(seq) {
            return;
        }
        self.perm_explicit.remove(sid);
        self.perm_explicit_seq.remove(sid);
        if !ok && self.perm_sticky_seq == seq {
            self.perm_sticky_at_ms = 0;
            self.save_ui_state();
            self.perm_sticky_seq = 0;
        }
    }

    pub fn settle_explicit_mode(&mut self, sid: &str, mode: &str, ok: bool) {
        if self.perm_explicit.get(sid).map(|m| m.as_str()) == Some(mode) {
            let seq = self.perm_explicit_seq.get(sid).copied();
            self.perm_settle_explicit(sid, seq, ok);
        }
    }

    pub fn perm_fold_daemon_mode(&mut self, sid: &str, mode: &str) {
        if self.perm_modes.get(sid).map(|m| m.as_str()) == Some(mode) {
            return;
        }
        self.perm_modes.insert(sid.to_string(), mode.to_string());
        self.save_ui_state();
    }

    pub fn perm_note_daemon_default_write_initiated(&mut self, mode: &str) -> u64 {
        self.perm_settings_write_seq += 1;
        let id = self.perm_settings_write_seq;
        self.perm_settings_write_stamps
            .push((id, perm_now_ms(), mode.to_string()));
        id
    }

    pub fn perm_consume_daemon_default_write_stamp(&mut self, id: u64) {
        let Some(idx) = self
            .perm_settings_write_stamps
            .iter()
            .position(|e| e.0 == id)
        else {
            return;
        };
        let entry = self.perm_settings_write_stamps[idx].clone();
        if self.perm_sticky_at_ms < entry.1 {
            self.perm_sticky_at_ms = 0;
            self.save_ui_state();
        }
        self.perm_settings_write_stamps.remove(idx);
    }

    pub fn perm_clear_daemon_default_write_initiated(&mut self, id: u64) {
        self.perm_settings_write_stamps.retain(|e| e.0 != id);
    }

    #[allow(dead_code)]
    pub fn perm_reconcile_daemon_default_write_stamps(&mut self, current: Option<&str>) {
        let stamps = std::mem::take(&mut self.perm_settings_write_stamps);
        let mut cleared = false;
        for entry in &stamps {
            if current == Some(entry.2.as_str()) && self.perm_sticky_at_ms < entry.1 {
                cleared = true;
            }
        }
        if cleared {
            self.perm_sticky_at_ms = 0;
            self.save_ui_state();
        }
    }

    pub fn perm_set_daemon_default(&mut self, mode: Option<String>) {
        if !self.perm_daemon_default_seen {
            let observed = self.perm_observed_daemon_default.clone();
            if let Some(observed_flat) = observed {
                if mode != observed_flat && self.perm_sticky_at_ms < self.perm_run_started_at_ms {
                    self.perm_sticky_at_ms = 0;
                }
            }
        } else if mode != self.perm_daemon_default {
            let stamp_idx = self
                .perm_settings_write_stamps
                .iter()
                .position(|e| Some(e.2.as_str()) == mode.as_deref());
            let write_stamp = stamp_idx.map(|i| self.perm_settings_write_stamps[i].1);
            self.perm_daemon_default_at_ms = write_stamp.unwrap_or_else(perm_now_ms);
            if write_stamp.is_none() || self.perm_sticky_at_ms < write_stamp.unwrap_or(0) {
                self.perm_sticky_at_ms = 0;
            }
            if let Some(idx) = stamp_idx {
                self.perm_settings_write_stamps.remove(idx);
            }
        }
        self.perm_daemon_default_seen = true;
        self.perm_daemon_default = mode.clone();
        self.perm_observed_daemon_default = Some(mode);
        self.save_ui_state();
        self.perm_sync_display();
    }

    pub fn session_teardown_gen_for(&self, sid: &str) -> u64 {
        self.perm_teardown_gen.get(sid).copied().unwrap_or(0)
    }

    pub fn note_submit_prep_start(&mut self, sid: &str) {
        *self
            .perm_submit_prep_in_flight
            .entry(sid.to_string())
            .or_insert(0) += 1;
    }

    pub fn note_submit_prep_end(&mut self, sid: &str) {
        let remaining = self
            .perm_submit_prep_in_flight
            .get(sid)
            .copied()
            .unwrap_or(1)
            .saturating_sub(1);
        if remaining == 0 {
            self.perm_submit_prep_in_flight.remove(sid);
        } else {
            self.perm_submit_prep_in_flight.insert(sid.to_string(), remaining);
        }
    }

    pub fn perm_clear_session_runtime(&mut self, sid: &str) {
        let next_gen = self.session_teardown_gen_for(sid) + 1;
        self.perm_teardown_gen.insert(sid.to_string(), next_gen);
        if let Some(idx) = self.perm_teardown_order.iter().position(|e| e == sid) {
            self.perm_teardown_order.remove(idx);
        }
        self.perm_teardown_order.push(sid.to_string());
        while self.perm_teardown_order.len() > SESSION_TEARDOWN_GEN_CAP {
            let mut keep: Vec<String> = Vec::new();
            let mut unguarded: Vec<String> = Vec::new();
            for entry in &self.perm_teardown_order {
                if self
                    .perm_submit_prep_in_flight
                    .get(entry)
                    .copied()
                    .unwrap_or(0)
                    > 0
                {
                    keep.push(entry.clone());
                } else {
                    unguarded.push(entry.clone());
                }
            }
            let overflow = self.perm_teardown_order.len() - SESSION_TEARDOWN_GEN_CAP;
            let evict_count = overflow.min(unguarded.len());
            if evict_count == 0 {
                break;
            }
            let evicting: Vec<String> = unguarded.iter().take(evict_count).cloned().collect();
            if evicting.is_empty() {
                break;
            }
            for entry in &evicting {
                self.perm_teardown_gen.remove(entry);
            }
            let mut next_order: Vec<String> = keep;
            next_order.extend(unguarded.iter().skip(evicting.len()).cloned());
            self.perm_teardown_order = next_order;
        }
        self.perm_explicit.remove(sid);
        self.perm_explicit_seq.remove(sid);
        self.forget_session_warnings(sid);
    }

    pub fn perm_clear_session(&mut self, sid: &str) {
        self.perm_clear_session_runtime(sid);
        if self.perm_modes.remove(sid).is_some() {
            self.save_ui_state();
        }
    }

    pub fn perm_prune_sessions(&mut self, live: &std::collections::HashSet<String>) {
        let mut known: Vec<String> = Vec::new();
        for sid in self.perm_explicit.keys() {
            if !known.contains(sid) {
                known.push(sid.clone());
            }
        }
        for sid in self.perm_modes.keys() {
            if !known.contains(sid) {
                known.push(sid.clone());
            }
        }
        for sid in self.perm_submit_prep_in_flight.keys() {
            if !known.contains(sid) {
                known.push(sid.clone());
            }
        }
        for sid in known {
            if !live.contains(&sid) {
                self.perm_clear_session_runtime(&sid);
            }
        }
    }
}

pub fn perm_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn perm_mode_from_str(value: Option<&str>) -> Option<String> {
    match value {
        Some("manual") | Some("auto") | Some("yolo") => value.map(|s| s.to_string()),
        _ => None,
    }
}

pub fn load_perm_sticky(value: &Value) -> String {
    perm_mode_from_str(value.get("perm_sticky").and_then(Value::as_str))
        .unwrap_or_else(|| "manual".to_string())
}

pub fn load_perm_sticky_at_ms(value: &Value) -> i64 {
    let raw = value.get("perm_sticky_at").and_then(Value::as_i64);
    if let Some(n) = raw {
        if n > 0 {
            return n;
        }
    }
    if raw.is_none() && value.get("perm_sticky").is_some() {
        return 1;
    }
    0
}

pub fn load_perm_modes(value: &Value) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    if let Some(obj) = value.get("perm_by_session").and_then(Value::as_object) {
        for (id, mode) in obj {
            if let Some(m) = perm_mode_from_str(mode.as_str()) {
                out.insert(id.clone(), m);
            }
        }
    }
    out
}

pub fn load_perm_observed(value: &Value) -> Option<Option<String>> {
    match value.get("perm_daemon_default_observed").and_then(Value::as_str) {
        Some("none") => Some(None),
        Some(raw) => perm_mode_from_str(Some(raw)).map(Some),
        None => None,
    }
}


#[derive(Clone)]
pub struct OccupiedPending {
    pub session_id: String,
    pub holder_display: String,
    pub stage: u8,
    pub retry: OccupiedRetry,
}

#[derive(Clone)]
pub struct OccupiedDraftBackup {
    pub text: String,
    pub attachments: Vec<UploadedFile>,
    pub skills: Vec<(String, String, String)>,
    pub pills: Vec<InlinePillEntry>,
    pub opt_line: Option<(usize, String)>,
}

#[derive(Clone, Default)]
pub struct PermissionsHooks {
    pub persist_session_profile: Option<std::rc::Rc<dyn Fn(Option<&str>, &str) -> bool>>,
}

impl std::fmt::Debug for PermissionsHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PermissionsHooks")
            .field("has_persist", &self.persist_session_profile.is_some())
            .finish()
    }
}

thread_local! {
    static PERMISSIONS_HOOKS: std::cell::RefCell<Option<PermissionsHooks>> =
        const { std::cell::RefCell::new(None) };
}

pub fn set_permissions_hooks(hooks: Option<PermissionsHooks>) {
    PERMISSIONS_HOOKS.with(|slot| *slot.borrow_mut() = hooks);
}

#[derive(Clone, Debug, Default)]
pub struct PermissionsStoreState {
    pub explicit: std::collections::HashMap<String, String>,
    pub explicit_seq: std::collections::HashMap<String, u64>,
    pub explicit_write_seq: u64,
    pub modes: std::collections::HashMap<String, String>,
    pub sticky: String,
    pub sticky_at_ms: i64,
    pub sticky_seq: u64,
    pub daemon_default: Option<String>,
    pub daemon_default_at_ms: i64,
    pub daemon_default_seen: bool,
    pub run_started_at_ms: i64,
    pub settings_default_write_stamps: Vec<(u64, i64, String)>,
    pub settings_default_write_seq: u64,
    pub draft_pick: Option<String>,
    pub draft_generation: u64,
    pub observed_daemon_default: Option<Option<String>>,
    pub teardown_gen: std::collections::HashMap<String, u64>,
    pub teardown_order: Vec<String>,
    pub submit_prep_in_flight: std::collections::HashMap<String, usize>,
}

const PERM_TEARDOWN_GEN_CAP: usize = 200;

impl PermissionsStoreState {
    pub fn new() -> Self {
        Self {
            sticky: "manual".to_string(),
            run_started_at_ms: perm_now_ms(),
            ..Self::default()
        }
    }

    pub fn resolved_default(&self) -> String {
        if self.sticky_at_ms > 0 && self.sticky_at_ms >= self.daemon_default_at_ms {
            self.sticky.clone()
        } else {
            self.daemon_default
                .clone()
                .unwrap_or_else(|| "manual".to_string())
        }
    }

    pub fn for_session(&self, sid: &str) -> Option<String> {
        self.explicit
            .get(sid)
            .cloned()
            .or_else(|| self.modes.get(sid).cloned())
    }

    pub fn for_draft(&self) -> String {
        self.draft_pick
            .clone()
            .unwrap_or_else(|| self.resolved_default())
    }

    pub fn for_draft_prompt(&self) -> Option<String> {
        if let Some(pick) = &self.draft_pick {
            return Some(pick.clone());
        }
        if self.sticky_at_ms >= self.run_started_at_ms {
            return Some(self.sticky.clone());
        }
        if !self.daemon_default_seen {
            return None;
        }
        Some(self.resolved_default())
    }

    pub fn for_active(&self, active_session_id: Option<&str>) -> String {
        match active_session_id {
            Some(sid) => self
                .for_session(sid)
                .unwrap_or_else(|| self.resolved_default()),
            None => self.for_draft(),
        }
    }

    pub fn explicit_seq_for(&self, sid: &str) -> Option<u64> {
        self.explicit_seq.get(sid).copied()
    }

    pub fn begin_explicit_write(&mut self, sid: &str, mode: &str) -> u64 {
        self.explicit_write_seq += 1;
        let seq = self.explicit_write_seq;
        self.explicit.insert(sid.to_string(), mode.to_string());
        self.explicit_seq.insert(sid.to_string(), seq);
        seq
    }

    pub fn set_sticky(&mut self, mode: &str) {
        self.sticky = mode.to_string();
        self.sticky_at_ms = perm_now_ms();
    }

    pub fn pick_in_session(&mut self, sid: &str, mode: &str) -> u64 {
        let seq = self.begin_explicit_write(sid, mode);
        self.sticky_seq = seq;
        self.set_sticky(mode);
        seq
    }

    pub fn pick_in_draft(&mut self, mode: &str) {
        self.draft_pick = Some(mode.to_string());
        self.set_sticky(mode);
        self.sticky_seq = 0;
    }

    pub fn set_permission(&mut self, active_session_id: Option<&str>, mode: &str) {
        match active_session_id {
            Some(sid) => {
                self.pick_in_session(sid, mode);
                PERMISSIONS_HOOKS.with(|slot| {
                    if let Some(ref hooks) = *slot.borrow() {
                        if let Some(ref cb) = hooks.persist_session_profile {
                            let _ = cb(Some(sid), mode);
                        }
                    }
                });
            }
            None => self.pick_in_draft(mode),
        }
    }

    pub fn enter_draft(&mut self) {
        self.draft_pick = None;
        self.draft_generation += 1;
    }

    pub fn materialize_draft(&mut self, sid: &str, mode: Option<&str>) {
        if let Some(mode) = mode {
            if !self.explicit.contains_key(sid) {
                let _ = self.begin_explicit_write(sid, mode);
            }
        }
    }

    pub fn settle_explicit(&mut self, sid: &str, seq: Option<u64>, ok: bool) {
        let Some(seq) = seq else { return };
        if self.explicit_seq.get(sid).copied() != Some(seq) {
            return;
        }
        self.explicit.remove(sid);
        self.explicit_seq.remove(sid);
        if !ok && self.sticky_seq == seq {
            self.sticky_at_ms = 0;
            self.sticky_seq = 0;
        }
    }

    pub fn fold_daemon_mode(&mut self, sid: &str, mode: &str) {
        if self.modes.get(sid).map(String::as_str) == Some(mode) {
            return;
        }
        self.modes.insert(sid.to_string(), mode.to_string());
    }

    pub fn note_daemon_default_write_initiated(&mut self, mode: &str) -> u64 {
        self.settings_default_write_seq += 1;
        let id = self.settings_default_write_seq;
        self.settings_default_write_stamps
            .push((id, perm_now_ms(), mode.to_string()));
        id
    }

    pub fn consume_daemon_default_write_stamp(&mut self, id: u64) {
        let Some(idx) = self
            .settings_default_write_stamps
            .iter()
            .position(|e| e.0 == id)
        else {
            return;
        };
        if self.sticky_at_ms < self.settings_default_write_stamps[idx].1 {
            self.sticky_at_ms = 0;
        }
        self.settings_default_write_stamps.remove(idx);
    }

    pub fn clear_daemon_default_write_initiated(&mut self, id: u64) {
        self.settings_default_write_stamps.retain(|e| e.0 != id);
    }

    pub fn reconcile_daemon_default_write_stamps(&mut self, current: Option<&str>) {
        let stamps = std::mem::take(&mut self.settings_default_write_stamps);
        if stamps
            .iter()
            .any(|e| current == Some(e.2.as_str()) && self.sticky_at_ms < e.1)
        {
            self.sticky_at_ms = 0;
        }
    }

    pub fn set_daemon_default(&mut self, mode: Option<String>) {
        if !self.daemon_default_seen {
            if let Some(ref observed) = self.observed_daemon_default {
                if mode != *observed && self.sticky_at_ms < self.run_started_at_ms {
                    self.sticky_at_ms = 0;
                }
            }
        } else if mode != self.daemon_default {
            let stamp_idx = self
                .settings_default_write_stamps
                .iter()
                .position(|e| Some(e.2.as_str()) == mode.as_deref());
            let write_stamp = stamp_idx.map(|i| self.settings_default_write_stamps[i].1);
            self.daemon_default_at_ms = write_stamp.unwrap_or_else(perm_now_ms);
            if write_stamp.is_none() || self.sticky_at_ms < write_stamp.unwrap_or(0) {
                self.sticky_at_ms = 0;
            }
            if let Some(idx) = stamp_idx {
                self.settings_default_write_stamps.remove(idx);
            }
        }
        self.daemon_default_seen = true;
        self.daemon_default = mode.clone();
        self.observed_daemon_default = Some(mode);
    }

    pub fn session_teardown_gen_for(&self, sid: &str) -> u64 {
        self.teardown_gen.get(sid).copied().unwrap_or(0)
    }

    pub fn note_submit_prep_start(&mut self, sid: &str) {
        *self
            .submit_prep_in_flight
            .entry(sid.to_string())
            .or_insert(0) += 1;
    }

    pub fn note_submit_prep_end(&mut self, sid: &str) {
        let remaining = self
            .submit_prep_in_flight
            .get(sid)
            .copied()
            .unwrap_or(1)
            .saturating_sub(1);
        if remaining == 0 {
            self.submit_prep_in_flight.remove(sid);
        } else {
            self.submit_prep_in_flight.insert(sid.to_string(), remaining);
        }
    }

    pub fn clear_session_runtime(&mut self, sid: &str) {
        let next_gen = self.session_teardown_gen_for(sid) + 1;
        self.teardown_gen.insert(sid.to_string(), next_gen);
        self.teardown_order.retain(|e| e != sid);
        self.teardown_order.push(sid.to_string());
        while self.teardown_order.len() > PERM_TEARDOWN_GEN_CAP {
            let overflow = self.teardown_order.len() - PERM_TEARDOWN_GEN_CAP;
            let mut keep = Vec::new();
            let mut unguarded = Vec::new();
            for entry in &self.teardown_order {
                if self.submit_prep_in_flight.get(entry).copied().unwrap_or(0) > 0 {
                    keep.push(entry.clone());
                } else {
                    unguarded.push(entry.clone());
                }
            }
            let evict_count = overflow.min(unguarded.len());
            if evict_count == 0 {
                break;
            }
            for entry in unguarded.iter().take(evict_count) {
                self.teardown_gen.remove(entry);
            }
            keep.extend(unguarded.into_iter().skip(evict_count));
            self.teardown_order = keep;
        }
        self.explicit.remove(sid);
        self.explicit_seq.remove(sid);
    }

    pub fn clear_session(&mut self, sid: &str) {
        self.clear_session_runtime(sid);
        self.modes.remove(sid);
    }

    pub fn prune_sessions(&mut self, live: &std::collections::HashSet<String>) {
        let mut known = std::collections::HashSet::new();
        known.extend(self.explicit.keys().cloned());
        known.extend(self.modes.keys().cloned());
        known.extend(self.submit_prep_in_flight.keys().cloned());
        for sid in known {
            if !live.contains(&sid) {
                self.clear_session_runtime(&sid);
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

pub fn permissions_store() -> std::sync::Arc<std::sync::Mutex<PermissionsStoreState>> {
    static STORE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<PermissionsStoreState>>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(PermissionsStoreState::new()))).clone()
}
