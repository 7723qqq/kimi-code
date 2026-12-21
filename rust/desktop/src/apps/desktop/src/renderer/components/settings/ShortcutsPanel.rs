//! Desktop methods ported from renderer/components/settings/ShortcutsPanel.rs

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
                                let reserved = is_reserved_binding(&binding, &apply_id);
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
