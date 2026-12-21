//! Desktop methods ported from renderer/composables/useTrayAttention.rs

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

    pub fn tray_attention_snapshot(&self) -> TrayAttentionState {
        let selected_questions = self.pending_questions().len() as u32;
        let mut st = TrayAttentionState::default();
        for row in &self.sessions {
            let flag = self.unread.get(&row.id).copied().unwrap_or(false);
            let is_selected = self.selected.as_deref() == Some(row.id.as_str());
            let (approvals, questions) = match fanout_pending_counts(&row.id) {
                Some(counts) => counts,
                None if is_selected => {
                    let approvals = if self
                        .pending
                        .as_ref()
                        .map(|p| p.kind == "approval")
                        .unwrap_or(false)
                    {
                        1
                    } else {
                        0
                    };
                    (approvals, selected_questions)
                }
                None => (0, 0),
            };
            if !flag && approvals == 0 && questions == 0 {
                continue;
            }
            if flag {
                st.unread += 1;
            }
            st.approvals += approvals;
            st.questions += questions;
            if st.items.len() < 50 {
                st.items.push(TrayAttentionItemState {
                    session_id: row.id.clone(),
                    title: row.title.clone(),
                    unread: flag,
                    approvals,
                    questions,
                });
            }
        }
        st
    }

    pub fn tray_poll(&mut self, cx: &mut Context<Self>) {
        for cmd in tray_drain_commands() {
            match cmd {
                TrayCmd::OpenSession(id) => self.open_session(id, cx),
                TrayCmd::ExportDiagnostics => {
                    match export_diagnostics_zip(
                        "-",
                        &self.backend.clone(),
                        &self.ui_locale.clone(),
                        &self.theme_scheme.clone(),
                        &self.prevent_sleep_mode.clone(),
                        self.sessions.len(),
                        self.selected.as_deref(),
                        self.shortcut_overrides.len(),
                    ) {
                        Ok(path) => {
                            self.status = tr_fmt(
                                self.locale(),
                                "诊断日志已导出: {}",
                                &[(path.to_string_lossy()).to_string()],
                            );
                        }
                        Err(e) => {
                            self.status = format!("导出日志失败: {e}");
                        }
                    }
                }
                TrayCmd::OpenLogsFolder => {
                    let dir = kimi_home().join("logs");
                    let _ = std::fs::create_dir_all(&dir);
                    open_local_path(&dir.to_string_lossy());
                }
                TrayCmd::Quit => {
                    if (self.is_running || self.last_remote_enabled) && !self.quit_dont_ask {
                        self.quit_confirm_pending = true;
                        cx.notify();
                    } else {
                        tray_delete_icon();
                        self.capture_panel_snapshot();
                        mark_clean_exit();
                        cx.quit();
                    }
                }
            }
        }
        tray_set_attention(self.tray_attention_snapshot());
        tray_set_locale(self.locale());
    }
}
