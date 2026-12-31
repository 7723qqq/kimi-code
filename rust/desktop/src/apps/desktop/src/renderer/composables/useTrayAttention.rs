//! Desktop methods ported from renderer/composables/useTrayAttention.rs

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
                    crate::app::native_lifecycle::request_quit();
                }
            }
        }
        tray_set_attention(self.tray_attention_snapshot());
        tray_set_locale(self.locale());
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayAttentionSessionInput {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub archived: bool,
    pub pending_interaction: Option<String>,
    pub workspace_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayRecentItem {
    pub session_id: String,
    pub title: String,
    pub workspace_name: String,
    pub updated_at: String,
}

#[derive(Clone, Default)]
pub struct TrayAttentionCounts {
    pub unread: u32,
    pub approvals: u32,
    pub questions: u32,
    pub items: Vec<TrayAttentionItemState>,
    pub recent_items: Vec<TrayRecentItem>,
}

pub fn build_tray_attention(
    sessions: &[TrayAttentionSessionInput],
    visible_ids: &std::collections::HashSet<String>,
    unread_by_session: &std::collections::HashMap<String, bool>,
    pending_by_session: &std::collections::HashMap<String, (u32, u32)>,
) -> TrayAttentionCounts {
    let mut out = TrayAttentionCounts::default();
    let mut attention_ids = std::collections::HashSet::new();
    for s in sessions {
        if !visible_ids.contains(&s.id) {
            continue;
        }
        let flag = unread_by_session.get(&s.id).copied().unwrap_or(false);
        let (mut approvals, mut questions) = pending_by_session
            .get(&s.id)
            .copied()
            .unwrap_or_else(|| match s.pending_interaction.as_deref() {
                Some("approval") => (1, 0),
                Some("question") => (0, 1),
                _ => (0, 0),
            });
        if !flag && approvals == 0 && questions == 0 {
            continue;
        }
        if flag {
            out.unread += 1;
        }
        out.approvals += approvals;
        out.questions += questions;
        attention_ids.insert(s.id.clone());
        out.items.push(TrayAttentionItemState {
            session_id: s.id.clone(),
            title: s.title.clone(),
            unread: flag,
            approvals,
            questions,
        });
        let _ = (&mut approvals, &mut questions);
    }
    let mut recent: Vec<&TrayAttentionSessionInput> = sessions
        .iter()
        .filter(|s| visible_ids.contains(&s.id) && !s.archived && !attention_ids.contains(&s.id))
        .collect();
    recent.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    for s in recent.into_iter().take(5) {
        out.recent_items.push(TrayRecentItem {
            session_id: s.id.clone(),
            title: s.title.clone(),
            workspace_name: s.workspace_name.clone(),
            updated_at: s.updated_at.clone(),
        });
    }
    out
}

pub fn tray_attention_equal(a: &TrayAttentionCounts, b: &TrayAttentionCounts) -> bool {
    a.unread == b.unread
        && a.approvals == b.approvals
        && a.questions == b.questions
        && a.recent_items == b.recent_items
        && a.items.len() == b.items.len()
        && a.items.iter().zip(b.items.iter()).all(|(x, y)| {
            x.session_id == y.session_id
                && x.title == y.title
                && x.unread == y.unread
                && x.approvals == y.approvals
                && x.questions == y.questions
        })
}

pub fn create_tray_attention_reporter(
    last_pushed: &mut Option<TrayAttentionCounts>,
    next: TrayAttentionCounts,
) -> Option<TrayAttentionCounts> {
    if last_pushed.as_ref().is_some_and(|prev| tray_attention_equal(prev, &next)) {
        return None;
    }
    *last_pushed = Some(next.clone());
    Some(next)
}

pub fn create_tray_session_selector(session_id: &str, open_session: impl FnOnce(&str)) {
    open_session(session_id);
}

pub fn run_when_initialized(initialized: bool, f: impl FnOnce()) -> bool {
    if initialized {
        f();
        true
    } else {
        false
    }
}

pub fn create_tray_locale_sync(locale: &str) -> &'static str {
    if locale == "zh" { "zh" } else { "en" }
}

pub fn use_tray_attention(
    initialized: bool,
    sessions: &[TrayAttentionSessionInput],
    visible_ids: &std::collections::HashSet<String>,
    unread_by_session: &std::collections::HashMap<String, bool>,
    pending_by_session: &std::collections::HashMap<String, (u32, u32)>,
) -> Option<TrayAttentionCounts> {
    if !initialized {
        return None;
    }
    Some(build_tray_attention(
        sessions,
        visible_ids,
        unread_by_session,
        pending_by_session,
    ))
}
