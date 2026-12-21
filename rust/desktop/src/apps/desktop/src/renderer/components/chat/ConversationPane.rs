//! Desktop methods ported from renderer/components/chat/ConversationPane.rs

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

    pub fn try_load_older(&mut self) {
        if self.loading_older
            || self.view_agent != "main"
            || self.view.get("hasMore").and_then(Value::as_bool) != Some(true)
        {
            return;
        }
        let off_y = f32::from(self.scroll.offset().y);
        if off_y <= -320.0 {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(ordinal) = self
            .view
            .get("turns")
            .and_then(Value::as_array)
            .and_then(|t| t.first())
            .and_then(|t| t.get("ordinal"))
            .and_then(Value::as_i64)
        else {
            return;
        };
        self.loading_older = true;
        self.older_anchor = Some((off_y, f32::from(self.scroll.max_offset().y), 0));
        let _ = self.cmd_tx.send(UiCmd::LoadOlder(id, ordinal));
    }

    pub fn turn_history_fetch(&mut self, cx: &mut Context<Self>) {
        let n: i64 = self.turn_hist_in.read(cx).value().trim().parse().unwrap_or(0);
        self.turn_hist_number = n;
        if n <= 0 {
            self.status = "请输入回合序号".into();
            cx.notify();
            return;
        }
        if let Some(sid) = self.selected.clone() {
            let _ = self.cmd_tx.send(UiCmd::TurnFileChanges(sid, n));
        }
        cx.notify();
    }

    pub fn scroll_to_transcript_line(&mut self, line_ix: usize, cx: &mut Context<Self>) {
        if self.transcript_fold_hidden.contains(&line_ix) {
            if let Some(line) = self.lines.get(line_ix) {
                self.expanded.insert(format!("fold-{}", line.turn_id));
            }
            self.transcript_pending_scroll = Some(line_ix);
            cx.notify();
            return;
        }
        self.at_bottom = false;
        if let Some(mapped) = self.transcript_line_child.get(line_ix).copied().flatten() {
            self.scroll.scroll_to_top_of_item(mapped);
            return;
        }
        let mut j = line_ix;
        while j > 0 {
            j -= 1;
            if let Some(mapped) = self.transcript_line_child.get(j).copied().flatten() {
                self.scroll.scroll_to_top_of_item(mapped);
                return;
            }
        }
    }

    pub fn find_matched_lines(&self) -> Vec<usize> {
        if self.find_query.is_empty() {
            return Vec::new();
        }
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.text.contains(&self.find_query))
            .map(|(ix, _)| ix)
            .collect()
    }

    pub fn find_advance(&mut self, forward: bool, cx: &mut Context<Self>) {
        let matches = self.find_matched_lines();
        if matches.is_empty() {
            return;
        }
        let next = match self.find_pos {
            None => {
                if forward {
                    0
                } else {
                    matches.len() - 1
                }
            }
            Some(pos) => {
                if forward {
                    (pos + 1) % matches.len()
                } else if pos == 0 {
                    matches.len() - 1
                } else {
                    pos - 1
                }
            }
        };
        self.find_pos = Some(next);
        self.scroll_to_transcript_line(matches[next], cx);
        cx.notify();
    }

    pub fn search_items(&self) -> Vec<SearchItem> {
        let q = self.search_query.trim().to_lowercase();
        let mut workspaces: Vec<(String, String)> = Vec::new();
        for s in &self.sessions {
            let gkey = if s.workspace_root.is_empty() {
                s.cwd.clone()
            } else {
                s.workspace_root.clone()
            };
            if gkey.is_empty() || workspaces.iter().any(|(k, _)| k == &gkey) {
                continue;
            }
            workspaces.push((gkey.clone(), path_basename(&gkey)));
        }
        let mut items: Vec<SearchItem> = Vec::new();
        if q.is_empty() {
            for (gkey, name) in workspaces.iter().take(3) {
                items.push(SearchItem::Workspace {
                    gkey: gkey.clone(),
                    name: name.clone(),
                });
            }
        } else {
            let qpath = q.replace('\\', "/");
            let mut matched = 0usize;
            for (gkey, name) in &workspaces {
                if name.to_lowercase().contains(&q)
                    || gkey.to_lowercase().replace('\\', "/").contains(&qpath)
                {
                    items.push(SearchItem::Workspace {
                        gkey: gkey.clone(),
                        name: name.clone(),
                    });
                    matched += 1;
                    if matched >= 50 {
                        break;
                    }
                }
            }
        }
        let mut session_count = 0usize;
        for s in &self.sessions {
            if !q.is_empty() {
                let ws_root = if s.workspace_root.is_empty() {
                    &s.cwd
                } else {
                    &s.workspace_root
                };
                let ws_name = path_basename(ws_root);
                if !(s.title.to_lowercase().contains(&q)
                    || s.last_prompt.to_lowercase().contains(&q)
                    || ws_name.to_lowercase().contains(&q))
                {
                    continue;
                }
            }
            items.push(SearchItem::Session(s.id.clone()));
            session_count += 1;
            if session_count >= 200 {
                break;
            }
        }
        items
    }

    pub fn activate_search_item(&mut self, item: &SearchItem, cx: &mut Context<Self>) {
        match item {
            SearchItem::Workspace { gkey, .. } => {
                self.search_open = false;
                self.list_mode_flat = false;
                self.sessions_section_collapsed = false;
                self.collapsed_groups.remove(gkey);
                self.highlight_ws = Some(gkey.clone());
                self.pending_locate_ws = Some(gkey.clone());
                cx.notify();
            }
            SearchItem::Session(id) => {
                self.search_open = false;
                if let Some(row) = self.sessions.iter().find(|s| &s.id == id).cloned() {
                    let gkey = if row.workspace_root.is_empty() {
                        row.cwd.clone()
                    } else {
                        row.workspace_root.clone()
                    };
                    self.side_tab = if row.archived {
                        SideTab::Done
                    } else {
                        SideTab::Running
                    };
                    self.list_mode_flat = false;
                    self.sessions_section_collapsed = false;
                    self.collapsed_groups.remove(&gkey);
                    self.highlight_ws = Some(gkey.clone());
                    self.pending_locate_ws = Some(gkey);
                }
                self.open_session(id.clone(), cx);
            }
        }
    }
}
