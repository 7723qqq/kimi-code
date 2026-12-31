//! Desktop methods ported from renderer/components/settings/ShortcutsPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn settings_shortcuts(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.shortcuts")));
        col = col.child(
            div()
                .text_size(px(11.))
                .text_color(th.faint)
                .child(self.tr("shortcuts.text_note")),
        );
        col = col.child(self.settings_input_el(&self.shortcut_search_in, th));
        let query = self
            .shortcut_search_in
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let defaults = data.get("defaults").cloned().unwrap_or_else(|| json!({}));
        let overrides = data.get("overrides").cloned().unwrap_or_else(|| json!({}));
        let overrides_obj = overrides.as_object().cloned().unwrap_or_default();
        let mut rows: Vec<(String, String, String)> = Vec::new();
        if let Some(obj) = defaults.as_object() {
            for (id, v) in obj {
                let label = v.get("label").and_then(Value::as_str).unwrap_or(id).to_string();
                let binding = v.get("binding").and_then(Value::as_str).unwrap_or("").to_string();
                rows.push((id.clone(), label, binding));
            }
        }
        const SHORTCUT_ORDER: [&str; 24] = [
            "summonApp", "captureScreenshot", "newSession", "closeSessionView", "searchSessions",
            "archiveSession", "toggleSideChat", "toggleSidebar", "toggleRightPanel", "openFolder",
            "openInDefaultApp", "openSettings", "toggleTerminal", "nextPanelTab", "previousPanelTab",
            "openDiffTab", "toggleFilesPanel", "sidebarTabOpen", "sidebarTabDone",
            "sidebarTabWorkspaces", "selectPrevSibling", "selectNextSibling", "composer.send",
            "composer.newline",
        ];
        rows.sort_by_key(|r| {
            SHORTCUT_ORDER
                .iter()
                .position(|x| *x == r.0.as_str())
                .unwrap_or(usize::MAX)
        });
        for (id, label, default_binding) in &rows {
            if !query.is_empty()
                && !label.to_lowercase().contains(&query)
                && !id.to_lowercase().contains(&query)
            {
                continue;
            }
            let effective: Option<String> = match overrides_obj.get(id) {
                Some(Value::Null) => None,
                Some(Value::String(s)) => Some(s.clone()),
                _ => Some(default_binding.clone()),
            };
            let effective_label = effective.clone().unwrap_or_else(|| "未分配".to_string());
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
                        .child(div().text_size(px(12.)).text_color(th.text).child(label.clone()))
                        .child(div().text_size(px(11.)).text_color(th.muted).child(format!("{id} · {effective_label}")))
                        .when(
                            (id == "summonApp"
                                && HK_SUMMON_FAILED.load(std::sync::atomic::Ordering::Relaxed))
                                || (id == "captureScreenshot"
                                    && HK_SHOT_FAILED.load(std::sync::atomic::Ordering::Relaxed)),
                            |d| {
                                d.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(th.danger)
                                        .child("系统全局快捷键注册失败（可能已被占用）"),
                                )
                            },
                        ),
                );
            if overrides_obj.contains_key(id.as_str()) {
                let reset_id = id.clone();
                let overrides_for_reset = overrides.clone();
                let defaults_for_reset = defaults.clone();
                let default_binding_for_reset = default_binding.clone();
                let btn_reset = self.settings_btn("shortcut-reset", "重置", th, cx, move |this, cx| {
                    let mut next = overrides_for_reset.clone();
                    if let Some(obj) = next.as_object_mut() {
                        obj.remove(&reset_id);
                    }
                    if !default_binding_for_reset.is_empty() {
                        let conflict = defaults_for_reset.as_object().map(|obj| {
                            obj.iter().any(|(oid, v)| {
                                if oid == &reset_id {
                                    return false;
                                }
                                let ob = match next.get(oid) {
                                    Some(Value::Null) => None,
                                    Some(Value::String(s)) => Some(s.clone()),
                                    _ => v
                                        .get("binding")
                                        .and_then(Value::as_str)
                                        .map(|x| x.to_string()),
                                };
                                ob.map(|b| {
                                    normalize_binding(&b)
                                        == normalize_binding(&default_binding_for_reset)
                                })
                                .unwrap_or(false)
                            })
                        }).unwrap_or(false);
                        if conflict {
                            this.settings_error =
                                Some(this.tr_text("恢复默认绑定将与现绑定冲突"));
                            cx.notify();
                            return;
                        }
                    }
                    this.settings_local("shortcuts", "shortcut-overrides.json", next, cx);
                    cx.notify();
                });
                row = row.child(btn_reset);
            }
            if effective.is_some() {
                let clear_id = id.clone();
                let overrides_for_clear = overrides.clone();
                let btn_clear = self.settings_btn("shortcut-clear", "清除", th, cx, move |this, cx| {
                    let mut next = overrides_for_clear.clone();
                    if let Some(obj) = next.as_object_mut() {
                        obj.insert(clear_id.clone(), Value::Null);
                    }
                    this.settings_local("shortcuts", "shortcut-overrides.json", next, cx);
                    cx.notify();
                });
                row = row.child(btn_clear);
            }
            let edit_id = id.clone();
            let btn_edit = self.settings_btn("shortcut-edit", "编辑", th, cx, move |this, cx| {
                this.shortcut_edit_for = Some(edit_id.clone());
                cx.notify();
            });
            row = row.child(btn_edit);
            let rec_id = id.clone();
            let btn_rec = self.settings_btn("shortcut-record", "录制", th, cx, move |this, cx| {
                this.shortcut_edit_for = Some(rec_id.clone());
                this.shortcut_recording = true;
                cx.notify();
            });
            row = row.child(btn_rec);
            col = col.child(row);
            if self.shortcut_edit_for.as_deref() == Some(id.as_str()) {
                if self.shortcut_recording {
                    col = col.child(
                        div()
                            .px(px(12.))
                            .text_size(px(11.))
                            .text_color(th.accent)
                            .child(self.tr_text("按下组合键进行录制（Esc 取消）…")),
                    );
                }
                let apply_id = id.clone();
                let overrides_for_apply = overrides.clone();
                let defaults_for_apply = defaults.clone();
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .child(self.settings_input_el(&self.shortcut_edit_in, th)),
                        )
                        .child({
                            self.settings_btn("shortcut-apply", "应用", th, cx, move |this, cx| {
                                let binding = this.shortcut_edit_in.read(cx).value().trim().to_lowercase();
                                if binding.is_empty() {
                                    this.settings_error = Some(this.tr_text("绑定不能为空（清除请用清除按钮）"));
                                    cx.notify();
                                    return;
                                }
                                let reserved = crate::apps::desktop::src::renderer::lib::shortcutSettings::is_reserved_binding(&binding, &apply_id);
                                if reserved {
                                    this.settings_error = Some(this.tr_text("该组合为保留键"));
                                    cx.notify();
                                    return;
                                }
                                if let Some(kind) = shortcut_binding_validation(&binding, &apply_id) {
                                    this.settings_error = Some(this.tr_text(
                                        if kind == "notGlobal" {
                                            "该组合无法注册为系统全局快捷键"
                                        } else {
                                            "该组合不被接受（全局动作需功能键或带修饰键）"
                                        },
                                    ));
                                    cx.notify();
                                    return;
                                }
                                let conflict = defaults_for_apply.as_object().map(|obj| {
                                    obj.iter().any(|(oid, v)| {
                                        if oid == &apply_id {
                                            return false;
                                        }
                                        let ob = match overrides_for_apply.get(oid) {
                                            Some(Value::Null) => None,
                                            Some(Value::String(s)) => Some(s.clone()),
                                            _ => v.get("binding").and_then(Value::as_str).map(|s| s.to_string()),
                                        };
                                        let eq = ob
                                            .as_deref()
                                            .map(|b| normalize_binding(b) == normalize_binding(&binding))
                                            .unwrap_or(false);
                                        eq || (oid == "composer.send"
                                            && normalize_binding(&binding) == "mod+enter")
                                    })
                                }).unwrap_or(false);
                                if conflict {
                                    this.settings_error = Some(this.tr_text("该绑定已被其他动作占用"));
                                    cx.notify();
                                    return;
                                }
                                let mut next = overrides_for_apply.clone();
                                if let Some(obj) = next.as_object_mut() {
                                    obj.insert(apply_id.clone(), Value::String(binding));
                                }
                                this.shortcut_edit_for = None;
                                this.settings_local("shortcuts", "shortcut-overrides.json", next, cx);
                            })
                        }),
                );
            }
        }
        let btn_reset_all = self.settings_btn("shortcut-reset-all", "恢复全部默认", th, cx, move |this, cx| {
            this.settings_local("shortcuts", "shortcut-overrides.json", json!({}), cx);
        });
        col = col.child(btn_reset_all);
        content.child(col)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShortcutsPanelAction {
    pub id: String,
    pub label: String,
    pub desc: String,
    pub scope: String,
    pub default_binding: Option<String>,
}

pub trait ShortcutsPanelHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn resolved_binding(&self, _id: &str) -> Option<String> {
        None
    }
    fn set_binding(&mut self, _id: &str, _binding: Option<&str>) {}
    fn reset_binding(&mut self, _id: &str) {}
    fn reset_all_bindings(&mut self) {}
    fn find_conflict(&self, _scope: &str, _binding: &str, _exclude_id: &str) -> Option<String> {
        None
    }
    fn set_menu_suspended(&mut self, _suspended: bool) {}
    fn set_global_recording(&mut self, _active: bool) {}
    fn track_change(&mut self, _action: &str, _op: &str) {}
    fn os_global_failure(&self, _id: &str) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopShortcutsPanelHost {
    pub bindings: std::collections::BTreeMap<String, String>,
    pub menu_suspended: bool,
    pub global_recording: bool,
    pub failures: std::collections::BTreeMap<String, String>,
}

impl ShortcutsPanelHost for DesktopShortcutsPanelHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn resolved_binding(&self, id: &str) -> Option<String> {
        self.bindings.get(id).cloned()
    }
    fn set_binding(&mut self, id: &str, binding: Option<&str>) {
        if let Some(b) = binding {
            self.bindings.insert(id.to_string(), b.to_string());
        } else {
            self.bindings.remove(id);
        }
    }
    fn reset_binding(&mut self, id: &str) {
        self.bindings.remove(id);
    }
    fn reset_all_bindings(&mut self) {
        self.bindings.clear();
    }
    fn find_conflict(&self, _scope: &str, binding: &str, exclude_id: &str) -> Option<String> {
        self.bindings
            .iter()
            .find(|(k, v)| k.as_str() != exclude_id && v.as_str() == binding)
            .map(|(k, _)| k.clone())
    }
    fn set_menu_suspended(&mut self, suspended: bool) {
        self.menu_suspended = suspended;
    }
    fn set_global_recording(&mut self, active: bool) {
        self.global_recording = active;
    }
    fn track_change(&mut self, action: &str, op: &str) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            "shortcut_changed",
            json!({ "action": action, "op": op }),
        );
    }
    fn os_global_failure(&self, id: &str) -> Option<String> {
        self.failures.get(id).cloned()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ShortcutsPanelController {
    pub query: String,
    pub recording_id: Option<String>,
    pub record_error: Option<String>,
    pub row_error: Option<(String, String)>,
    pub live_keys: Vec<String>,
    pub saving: bool,
    pub is_apple: bool,
}

impl ShortcutsPanelController {
    pub fn new(is_apple: bool) -> Self {
        Self { is_apple, ..Default::default() }
    }

    pub fn modifier_keys_of(&self, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Vec<String> {
        let mut keys = Vec::new();
        if self.is_apple && ctrl {
            keys.push("ctrl".to_string());
        }
        if alt {
            keys.push("alt".to_string());
        }
        if shift {
            keys.push("shift".to_string());
        }
        if if self.is_apple { meta } else { ctrl } {
            keys.push("mod".to_string());
        }
        keys
    }

    pub fn matches_query(&self, action: &ShortcutsPanelAction, q: &str, binding_text: Option<&str>) -> bool {
        if q.is_empty() {
            return true;
        }
        let lower = q.to_lowercase();
        if action.label.to_lowercase().contains(&lower) || action.desc.to_lowercase().contains(&lower) {
            return true;
        }
        binding_text
            .map(|b| b.to_lowercase().contains(&lower))
            .unwrap_or(false)
    }

    pub fn binding_keys(&self, host: &dyn ShortcutsPanelHost, id: &str) -> Vec<String> {
        host.resolved_binding(id)
            .map(|b| b.split('+').map(str::to_string).collect())
            .unwrap_or_default()
    }

    pub fn set_menu_suspended(&self, host: &mut dyn ShortcutsPanelHost, suspended: bool) {
        host.set_menu_suspended(suspended);
    }

    pub fn start_recording(&mut self, host: &mut dyn ShortcutsPanelHost, action_id: &str) {
        self.recording_id = Some(action_id.to_string());
        self.record_error = None;
        self.row_error = None;
        self.live_keys.clear();
        self.set_menu_suspended(host, true);
        host.set_global_recording(true);
    }

    pub fn stop_recording(&mut self, host: &mut dyn ShortcutsPanelHost) {
        self.recording_id = None;
        self.record_error = None;
        self.live_keys.clear();
        self.set_menu_suspended(host, false);
        host.set_global_recording(false);
    }

    pub fn finish_os_global_recording(&mut self, host: &mut dyn ShortcutsPanelHost, id: &str) -> bool {
        self.saving = true;
        self.recording_id = None;
        host.set_global_recording(false);
        self.saving = false;
        self.record_error = None;
        self.live_keys.clear();
        self.set_menu_suspended(host, false);
        if self.row_error.as_ref().map(|(rid, _)| rid.as_str()) == Some(id) {
            self.row_error = None;
        }
        host.os_global_failure(id).is_none()
    }

    pub fn os_global_failure_message(&self, host: &dyn ShortcutsPanelHost, id: &str) -> String {
        match host.os_global_failure(id).as_deref() {
            Some("channel-disabled") => host.translate("shortcuts.channelDisabled"),
            Some("invalid") => host.translate("shortcuts.invalid"),
            _ => host.translate("shortcuts.globalTaken"),
        }
    }

    pub fn on_record_keydown(
        &mut self,
        host: &mut dyn ShortcutsPanelHost,
        key: &str,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
        scope: &str,
        binding: Option<&str>,
    ) -> bool {
        let Some(id) = self.recording_id.clone() else {
            return false;
        };
        if key == "Escape" && !meta && !ctrl && !alt && !shift {
            self.stop_recording(host);
            return true;
        }
        let Some(b) = binding else {
            self.live_keys = self.modifier_keys_of(ctrl, alt, shift, meta);
            return true;
        };
        if let Some(conflict) = host.find_conflict(scope, b, &id) {
            self.record_error = Some(format!("Conflict: {conflict}"));
            self.live_keys.clear();
            return true;
        }
        host.set_binding(&id, Some(b));
        host.track_change(&id, "assign");
        self.stop_recording(host);
        true
    }

    pub fn on_reset(&mut self, host: &mut dyn ShortcutsPanelHost, action: &ShortcutsPanelAction) {
        if let Some(def) = action.default_binding.as_deref() {
            if let Some(conflict) = host.find_conflict(&action.scope, def, &action.id) {
                self.row_error = Some((action.id.clone(), format!("Conflict: {conflict}")));
                return;
            }
        }
        self.row_error = None;
        host.reset_binding(&action.id);
        host.track_change(&action.id, "reset");
    }

    pub fn on_clear(&self, host: &mut dyn ShortcutsPanelHost, action: &ShortcutsPanelAction) {
        host.set_binding(&action.id, None);
        host.track_change(&action.id, "clear");
    }

    pub fn on_reset_all(&mut self, host: &mut dyn ShortcutsPanelHost) {
        self.row_error = None;
        host.reset_all_bindings();
        host.track_change("*", "reset_all");
    }

    pub fn on_record_keyup(&mut self, ctrl: bool, alt: bool, shift: bool, meta: bool) {
        if self.recording_id.is_none() {
            return;
        }
        self.live_keys = self.modifier_keys_of(ctrl, alt, shift, meta);
    }

    pub fn on_visibility_change(&mut self, host: &mut dyn ShortcutsPanelHost, hidden: bool) {
        if hidden && self.recording_id.is_some() {
            self.stop_recording(host);
        }
    }
}
