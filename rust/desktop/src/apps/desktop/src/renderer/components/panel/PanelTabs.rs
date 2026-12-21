//! Desktop methods ported from renderer/components/panel/PanelTabs.rs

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

    // Invariant: panel_page mirrors panel_tabs[panel_active_tab].page
    // whenever an active tab exists; panel_tabs is the source of truth.
    pub fn panel_sync_page(&mut self) {
        if let Some(ix) = self.panel_active_tab {
            if let Some(tab) = self.panel_tabs.get(ix) {
                self.panel_page = tab.page;
            }
        }
    }

    pub fn panel_keyed_ns(&self, key: &str) -> String {
        format!("{}\u{1f}{}", self.panel_context_key(), key)
    }

    pub fn panel_keyed_current_key(&self, page: PanelPage) -> String {
        match page {
            PanelPage::File => self
                .preview_path
                .as_ref()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default(),
            PanelPage::AgentPanel => self.agent_panel_id.clone().unwrap_or_default(),
            PanelPage::Compaction => self
                .compaction_panel
                .as_ref()
                .map(|(turn_id, _)| turn_id.clone())
                .unwrap_or_default(),
            PanelPage::SideChat => self
                .side_session
                .clone()
                .or_else(|| self.selected.clone())
                .unwrap_or_default(),
            PanelPage::Browser => self
                .browser_tabs
                .get(self.browser_active_tab)
                .map(|tab| tab.id.clone())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub fn next_side_chat_seq(&self, parent: &str) -> u64 {
        let mut max_seq = self
            .panel_tabs
            .iter()
            .filter(|tab| {
                tab.page == PanelPage::SideChat
                    && (tab.parent_id == parent || (tab.parent_id.is_empty() && tab.key == parent))
            })
            .map(|tab| tab.seq)
            .max()
            .unwrap_or(0);
        if let Some(entries) = self.side_snapshots.get(parent) {
            max_seq = max_seq.max(entries.len() as u64);
        }
        max_seq + 1
    }

    pub fn new_panel_tab(&self, page: PanelPage, key: String) -> PanelTab {
        match page {
            PanelPage::Browser => {
                let browser_id = self
                    .browser_tabs
                    .iter()
                    .find(|tab| tab.id == key)
                    .map(|tab| tab.id.clone())
                    .unwrap_or_else(|| self.panel_keyed_current_key(page));
                PanelTab {
                    page,
                    key: browser_id.clone(),
                    browser_id,
                    seq: 0,
                    agent_id: String::new(),
                    parent_id: String::new(),
                }
            }
            PanelPage::SideChat => {
                let parent_id = if key.is_empty() {
                    self.panel_keyed_current_key(page)
                } else {
                    key
                };
                let agent_id =
                    if self.side_session.as_deref() == Some(parent_id.as_str()) {
                        self.side_agent.clone().unwrap_or_default()
                    } else {
                        String::new()
                    };
                let seq = self.next_side_chat_seq(&parent_id);
                PanelTab {
                    page,
                    key: parent_id.clone(),
                    browser_id: String::new(),
                    seq,
                    agent_id,
                    parent_id,
                }
            }
            _ => PanelTab {
                page,
                key,
                browser_id: String::new(),
                seq: 0,
                agent_id: String::new(),
                parent_id: String::new(),
            },
        }
    }

    pub fn panel_sync_browser_tab_id(&mut self) {
        let active_id = self
            .browser_tabs
            .get(self.browser_active_tab)
            .map(|tab| tab.id.clone())
            .unwrap_or_default();
        for tab in &mut self.panel_tabs {
            if tab.page == PanelPage::Browser {
                tab.browser_id = active_id.clone();
                tab.key = active_id.clone();
            }
        }
    }

    pub fn panel_keyed_save_active(&mut self, cx: Option<&mut Context<Self>>) {
        let Some(ix) = self.panel_active_tab else {
            return;
        };
        let Some(tab) = self.panel_tabs.get(ix).cloned() else {
            return;
        };
        let mut key = tab.key.clone();
        if key.is_empty() {
            key = self.panel_keyed_current_key(tab.page);
        }
        match tab.page {
            PanelPage::File => {
                if key.is_empty() {
                    return;
                }
                let off = self.preview_scroll.offset();
                self.panel_file_payloads.insert(
                    self.panel_keyed_ns(&key),
                    FilePanelPayload {
                        path: self.preview_path.clone(),
                        kind: self.preview_kind.clone(),
                        scroll: (f32::from(off.x), f32::from(off.y)),
                        truncated: self.preview_truncated,
                    },
                );
            }
            PanelPage::AgentPanel => {
                if key.is_empty() && self.agent_panel_id.is_none() {
                    return;
                }
                self.panel_agent_payloads.insert(
                    self.panel_keyed_ns(&key),
                    self.agent_panel_id.clone(),
                );
            }
            PanelPage::Compaction => {
                if key.is_empty() && self.compaction_panel.is_none() {
                    return;
                }
                self.panel_compaction_payloads.insert(
                    self.panel_keyed_ns(&key),
                    self.compaction_panel.clone(),
                );
            }
            PanelPage::SideChat => {
                if key.is_empty() {
                    return;
                }
                let ns = self.panel_keyed_ns(&key);
                let input = match cx {
                    Some(cx) => Some(self.side_input.read(cx).value().to_string()),
                    None => self
                        .panel_side_payloads
                        .get(&ns)
                        .and_then(|p| p.input.clone()),
                };
                let off = self.side_scroll.offset();
                self.panel_side_payloads.insert(
                    ns,
                    SidePanelPayload {
                        agent: self.side_agent.clone(),
                        session: self.side_session.clone(),
                        view: self.side_view.clone(),
                        loaded: self.side_loaded,
                        error: self.side_error.clone(),
                        input,
                        running: self.side_running,
                        scroll: (f32::from(off.x), f32::from(off.y)),
                        active_ix: self.side_active_ix,
                    },
                );
            }
            _ => {}
        }
    }

    pub fn panel_keyed_restore_active(&mut self, restore_side: bool) {
        let Some(ix) = self.panel_active_tab else {
            return;
        };
        let Some(tab) = self.panel_tabs.get(ix).cloned() else {
            return;
        };
        let mut key = tab.key.clone();
        if key.is_empty() {
            key = self.panel_keyed_current_key(tab.page);
        }
        match tab.page {
            PanelPage::File => {
                if key.is_empty() {
                    return;
                }
                let ns = self.panel_keyed_ns(&key);
                if let Some(p) = self.panel_file_payloads.get(&ns).cloned() {
                    self.preview_path = p.path;
                    self.preview_kind = p.kind;
                    self.preview_truncated = p.truncated;
                    self.preview_scroll
                        .set_offset(Point::new(px(p.scroll.0), px(p.scroll.1)));
                } else {
                    let path = PathBuf::from(&key);
                    if self.preview_path.as_deref() != Some(path.as_path()) {
                        self.select_preview(path);
                    }
                }
            }
            PanelPage::AgentPanel => {
                if !key.is_empty() {
                    if let Some(v) = self
                        .panel_agent_payloads
                        .get(&self.panel_keyed_ns(&key))
                        .cloned()
                    {
                        self.agent_panel_id = v;
                    }
                    if self.agent_panel_id.is_none() {
                        self.agent_panel_id = Some(key);
                    }
                }
            }
            PanelPage::Compaction => {
                if key.is_empty() {
                    return;
                }
                if let Some(v) = self
                    .panel_compaction_payloads
                    .get(&self.panel_keyed_ns(&key))
                    .cloned()
                {
                    self.compaction_panel = v;
                } else if self
                    .compaction_panel
                    .as_ref()
                    .map(|(turn_id, _)| turn_id.as_str())
                    != Some(key.as_str())
                {
                    self.compaction_panel = None;
                }
            }
            PanelPage::SideChat => {
                if !restore_side || key.is_empty() {
                    return;
                }
                let Some(p) = self
                    .panel_side_payloads
                    .get(&self.panel_keyed_ns(&key))
                    .cloned()
                else {
                    return;
                };
                self.side_agent = p.agent;
                self.side_session = p.session;
                self.side_view = p.view;
                self.side_loaded = p.loaded;
                self.side_error = p.error;
                self.side_running = p.running;
                self.side_active_ix = p.active_ix;
                self.side_lines_cache.clear();
                self.side_lines_key = 0;
                self.side_scroll
                    .set_offset(Point::new(px(p.scroll.0), px(p.scroll.1)));
                if let Some(text) = p.input {
                    self.agent_prefill_pending
                        .push((self.side_input.clone(), text));
                }
            }
            _ => {}
        }
    }

    pub fn panel_keyed_evict(&mut self, tab: &PanelTab) {
        if tab.key.is_empty() {
            return;
        }
        let ns = self.panel_keyed_ns(&tab.key);
        match tab.page {
            PanelPage::File => {
                self.panel_file_payloads.remove(&ns);
            }
            PanelPage::AgentPanel => {
                self.panel_agent_payloads.remove(&ns);
            }
            PanelPage::Compaction => {
                self.panel_compaction_payloads.remove(&ns);
            }
            PanelPage::SideChat => {
                self.panel_side_payloads.remove(&ns);
            }
            _ => {}
        }
    }

    pub fn open_panel_keyed(&mut self, page: PanelPage, key: String, cx: &mut Context<Self>) {
        self.panel_keyed_save_active(Some(cx));
        if !self.panel_open {
            self.panel_expanded = false;
        }
        self.panel_open = true;
        if let Some(ix) = self
            .panel_tabs
            .iter()
            .position(|tab| tab.page == page && tab.key == key)
        {
            self.panel_active_tab = Some(ix);
        } else {
            let tab = self.new_panel_tab(page, key);
            self.panel_tabs.push(tab);
            self.panel_active_tab = Some(self.panel_tabs.len() - 1);
        }
        self.panel_sync_page();
        self.panel_keyed_restore_active(true);
        self.terminal_focused = false;
        cx.notify();
    }

    pub fn open_panel_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let key = path.to_string_lossy().replace('\\', "/");
        self.open_panel_keyed(PanelPage::File, key, cx);
    }

    pub fn panel_reconcile_page(&mut self) {
        if self.panel_page == PanelPage::Launcher {
            return;
        }
        if let Some(ix) = self.panel_active_tab {
            if self.panel_tabs.get(ix).map(|tab| tab.page) == Some(self.panel_page) {
                return;
            }
        }
        if let Some(ix) = self.panel_tabs.iter().position(|tab| tab.page == self.panel_page) {
            self.panel_active_tab = Some(ix);
        } else {
            let tab = self.new_panel_tab(
                self.panel_page,
                self.panel_keyed_current_key(self.panel_page),
            );
            self.panel_tabs.push(tab);
            self.panel_active_tab = Some(self.panel_tabs.len() - 1);
        }
        self.panel_sync_page();
    }

    pub fn open_panel_page(&mut self, page: PanelPage, cx: &mut Context<Self>) {
        if page == PanelPage::Launcher {
            self.panel_page = page;
            self.terminal_focused = false;
            cx.notify();
            return;
        }
        self.panel_keyed_save_active(Some(cx));
        if !self.panel_open {
            self.panel_expanded = false;
        }
        self.panel_open = true;
        if page.policy_reuses_existing() {
            if let Some(ix) = self.panel_tabs.iter().position(|tab| tab.page == page) {
                self.panel_active_tab = Some(ix);
            } else {
                let tab = self.new_panel_tab(page, self.panel_keyed_current_key(page));
                self.panel_tabs.push(tab);
                self.panel_active_tab = Some(self.panel_tabs.len() - 1);
            }
        } else {
            let tab = self.new_panel_tab(page, self.panel_keyed_current_key(page));
            self.panel_tabs.push(tab);
            self.panel_active_tab = Some(self.panel_tabs.len() - 1);
        }
        self.panel_sync_page();
        self.panel_keyed_restore_active(true);
        self.terminal_focused = false;
        cx.notify();
    }

    pub fn panel_tab_title_for(&self, tab: &PanelTab) -> String {
        match tab.page {
            PanelPage::File => {
                if !tab.key.is_empty() {
                    if let Some(name) = Path::new(&tab.key).file_name() {
                        let title = truncate(&name.to_string_lossy(), 24);
                        if !title.is_empty() {
                            return title;
                        }
                    }
                }
                self.preview_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| truncate(&n.to_string_lossy(), 24))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| tab.page.title(self.locale()).to_string())
            }
            PanelPage::Browser => {
                let resolved = self
                    .browser_tabs
                    .iter()
                    .find(|t| !tab.browser_id.is_empty() && t.id == tab.browser_id)
                    .or_else(|| self.browser_tabs.get(self.browser_active_tab));
                let title = match resolved {
                    Some(t) if !t.custom_title.trim().is_empty() => {
                        truncate(t.custom_title.trim(), 24)
                    }
                    Some(t) => truncate(t.title_cache.trim(), 24),
                    None => String::new(),
                };
                if title.is_empty() {
                    tab.page.title(self.locale()).to_string()
                } else {
                    title
                }
            }
            PanelPage::SideChat => {
                let base = t(self.locale(), "sideChat.title");
                if tab.seq > 1 {
                    format!("{base} {}", tab.seq)
                } else {
                    base.to_string()
                }
            }
            _ => tab.page.title(self.locale()).to_string(),
        }
    }

    pub fn panel_tab_title(&self) -> String {
        if let Some(ix) = self.panel_active_tab {
            if let Some(tab) = self.panel_tabs.get(ix) {
                return self.panel_tab_title_for(tab);
            }
        }
        match self.panel_page {
            PanelPage::File => self
                .preview_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| truncate(&n.to_string_lossy(), 24))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.panel_page.title(self.locale()).to_string()),
            PanelPage::Browser => self
                .browser_tabs
                .get(self.browser_active_tab)
                .map(|t| truncate(t.title_cache.trim(), 24))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.panel_page.title(self.locale()).to_string()),
            _ => self.panel_page.title(self.locale()).to_string(),
        }
    }

    pub fn close_panel_tab(&mut self, ix: usize) {
        if ix >= self.panel_tabs.len() {
            return;
        }
        self.panel_keyed_save_active(None);
        let removed_tab = self.panel_tabs[ix].clone();
        let was_active = self.panel_active_tab == Some(ix);
        self.panel_tabs.remove(ix);
        self.panel_ctx_menu = None;
        if self.panel_tabs.is_empty() {
            self.panel_active_tab = None;
            self.panel_open = false;
            self.panel_expanded = false;
            self.panel_page = PanelPage::Launcher;
            self.terminal_focused = false;
            self.panel_keyed_evict(&removed_tab);
            return;
        }
        if was_active {
            let next = ix.min(self.panel_tabs.len() - 1);
            self.panel_active_tab = Some(next);
            self.panel_sync_page();
        } else if let Some(active) = self.panel_active_tab {
            if active > ix {
                self.panel_active_tab = Some(active - 1);
            }
            self.panel_sync_page();
        }
        self.panel_keyed_evict(&removed_tab);
        self.panel_keyed_restore_active(true);
    }

    pub fn close_other_panel_tabs(&mut self, ix: usize) {
        if ix >= self.panel_tabs.len() || self.panel_tabs.len() <= 1 {
            return;
        }
        self.panel_keyed_save_active(None);
        let removed_tabs: Vec<PanelTab> = self
            .panel_tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != ix)
            .map(|(_, tab)| tab.clone())
            .collect();
        let keep = self.panel_tabs[ix].clone();
        self.panel_tabs = vec![keep];
        self.panel_active_tab = Some(0);
        self.panel_ctx_menu = None;
        self.panel_sync_page();
        for tab in &removed_tabs {
            self.panel_keyed_evict(tab);
        }
        self.panel_keyed_restore_active(true);
    }

    pub fn close_panel_tabs_to_right(&mut self, ix: usize) {
        if ix >= self.panel_tabs.len() {
            return;
        }
        self.panel_keyed_save_active(None);
        let removed_tabs: Vec<PanelTab> =
            self.panel_tabs.iter().skip(ix + 1).cloned().collect();
        self.panel_tabs.truncate(ix + 1);
        if let Some(active) = self.panel_active_tab {
            if active > ix {
                self.panel_active_tab = Some(ix);
            }
        }
        self.panel_ctx_menu = None;
        self.panel_sync_page();
        for tab in &removed_tabs {
            self.panel_keyed_evict(tab);
        }
        self.panel_keyed_restore_active(true);
    }

    pub fn close_all_panel_tabs(&mut self) {
        let removed_tabs: Vec<PanelTab> = self.panel_tabs.clone();
        self.panel_tabs.clear();
        self.panel_active_tab = None;
        self.panel_open = false;
        self.panel_expanded = false;
        self.panel_page = PanelPage::Launcher;
        self.panel_ctx_menu = None;
        self.panel_add_open = false;
        self.terminal_focused = false;
        for tab in &removed_tabs {
            self.panel_keyed_evict(tab);
        }
    }

    pub fn cycle_panel_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.panel_open || self.panel_tabs.len() < 2 {
            return;
        }
        let len = self.panel_tabs.len();
        let cur = self.panel_active_tab.unwrap_or(0).min(len - 1);
        let next = if forward {
            (cur + 1) % len
        } else {
            (cur + len - 1) % len
        };
        self.panel_keyed_save_active(Some(cx));
        self.panel_active_tab = Some(next);
        self.panel_open = true;
        self.panel_sync_page();
        self.panel_keyed_restore_active(true);
        self.terminal_focused = false;
        cx.notify();
    }

    pub fn activate_panel_tab_at(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.panel_tabs.len() {
            return;
        }
        self.panel_keyed_save_active(Some(cx));
        self.panel_active_tab = Some(ix);
        self.panel_open = true;
        self.panel_sync_page();
        self.panel_keyed_restore_active(true);
        self.panel_ctx_menu = None;
        self.panel_add_open = false;
        self.terminal_focused = false;
        self.capture_panel_snapshot();
        cx.notify();
    }

    pub fn move_active_panel_tab(&mut self, delta: i32, cx: &mut Context<Self>) {
        let Some(cur) = self.panel_active_tab else {
            return;
        };
        let len = self.panel_tabs.len();
        if len < 2 || cur >= len {
            return;
        }
        let to = (cur as i32 + delta).clamp(0, len as i32 - 1) as usize;
        if to == cur {
            return;
        }
        let tab = self.panel_tabs.remove(cur);
        self.panel_tabs.insert(to, tab);
        self.panel_active_tab = Some(to);
        self.capture_panel_snapshot();
        cx.notify();
    }

    pub fn panel_context_key(&self) -> String {
        self.selected
            .clone()
            .unwrap_or_else(|| "__draft__:none".to_string())
    }

    pub fn capture_panel_snapshot(&mut self) {
        let key = self.panel_context_key();
        if self.panel_tabs.is_empty() && !self.panel_open {
            self.panel_snapshots.remove(&key);
            self.panel_snapshot_persist_forget(&key);
            return;
        }
        let snap = PanelSnapshot {
            tabs: self.panel_tabs.clone(),
            active: self.panel_active_tab,
            panel_open: self.panel_open,
            panel_expanded: self.panel_expanded,
            preview_width: self.preview_width,
        };
        self.panel_snapshots.insert(key.clone(), snap);
        self.panel_snapshot_persist_store(&key);
    }

    pub fn apply_panel_snapshot(&mut self, snap: PanelSnapshot) {
        self.panel_tabs = snap.tabs;
        self.panel_active_tab = snap
            .active
            .filter(|ix| *ix < self.panel_tabs.len());
        self.panel_open = snap.panel_open;
        self.panel_expanded = snap.panel_expanded && snap.panel_open;
        if snap.preview_width > 0.0 {
            self.preview_width = snap.preview_width;
        }
        if self.panel_tabs.is_empty() {
            self.panel_page = PanelPage::Launcher;
        } else {
            self.panel_sync_page();
        }
    }

    pub fn restore_panel_snapshot(&mut self, key: &str) {
        if let Some(snap) = self.panel_snapshots.remove(key) {
            self.apply_panel_snapshot(snap);
        } else if let Some(snap) = self.panel_snapshot_load(key) {
            self.apply_panel_snapshot(snap);
            if self.panel_active_tab.is_none() && !self.panel_tabs.is_empty() {
                self.panel_active_tab = Some(self.panel_tabs.len() - 1);
                self.panel_sync_page();
            }
        } else {
            self.panel_tabs.clear();
            self.panel_active_tab = None;
            self.panel_open = false;
            self.panel_expanded = false;
            self.panel_page = PanelPage::Launcher;
        }
        self.panel_ctx_menu = None;
        self.panel_add_open = false;
    }

    pub fn panel_snapshot_persist_store(&self, key: &str) {
        let Some(snap) = self.panel_snapshots.get(key) else {
            return;
        };
        let draft = key.starts_with("__draft__:");
        let mut tabs: Vec<Value> = Vec::new();
        let mut active_index: Option<usize> = None;
        for (orig_ix, tab) in snap.tabs.iter().enumerate() {
            let (ty, payload): (&str, Value) = match tab.page {
                PanelPage::Launcher | PanelPage::Settings => continue,
                PanelPage::Files => ("files", json!({})),
                PanelPage::Terminal => ("term", json!({})),
                PanelPage::Browser => {
                    let resolved = self
                        .browser_tabs
                        .iter()
                        .find(|t| !tab.browser_id.is_empty() && t.id == tab.browser_id)
                        .or_else(|| self.browser_tabs.get(self.browser_active_tab));
                    let browser_id = if tab.browser_id.is_empty() {
                        resolved.map(|t| t.id.clone()).unwrap_or_default()
                    } else {
                        tab.browser_id.clone()
                    };
                    let mut payload = json!({
                        "browserId": browser_id,
                    });
                    if let Some(t) = resolved {
                        if !t.title_cache.trim().is_empty() {
                            payload["title"] = json!(t.title_cache);
                        }
                        if !t.custom_title.trim().is_empty() {
                            payload["customTitle"] = json!(t.custom_title);
                        }
                    }
                    ("browser", payload)
                }
                PanelPage::Changes => ("diff", json!({})),
                PanelPage::SideChat => (
                    "btw",
                    json!({
                        "parentId": if tab.parent_id.is_empty() {
                            tab.key.clone()
                        } else {
                            tab.parent_id.clone()
                        },
                        "agentId": if tab.agent_id.is_empty() {
                            self.side_agent.clone().unwrap_or_default()
                        } else {
                            tab.agent_id.clone()
                        },
                        "seq": tab.seq.max(1),
                    }),
                ),
                PanelPage::Context => ("context", json!({})),
                PanelPage::File => ("file", json!({ "path": tab.key })),
                PanelPage::TurnDiff => ("turn-diff", json!({ "turnId": tab.key })),
                PanelPage::Compaction => ("compaction", json!({ "turnId": tab.key })),
                PanelPage::AgentPanel => (
                    "agent",
                    json!({
                        "sessionId": if draft { "" } else { key },
                        "subagentId": tab.key,
                    }),
                ),
            };
            if snap.active == Some(orig_ix) {
                active_index = Some(tabs.len());
            }
            tabs.push(json!({ "type": ty, "payload": payload }));
        }
        let saved_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let entry = json!({
            "tabs": tabs,
            "activeIndex": active_index,
            "visible": snap.panel_open,
            "expanded": snap.panel_expanded,
            "previewWidth": snap.preview_width,
            "savedAt": saved_at,
        });
        if entry.to_string().len() > 256 * 1024 {
            return;
        }
        let path = kimi_home().join("desktop-prefs.json");
        let mut prefs = read_local_json_for_init();
        if !prefs.is_object() {
            prefs = json!({});
        }
        let map = prefs
            .as_object_mut()
            .unwrap()
            .entry("kimi-web.panel-tabs.v1")
            .or_insert_with(|| json!({}));
        if !map.is_object() {
            *map = json!({});
        }
        map.as_object_mut().unwrap().insert(key.to_string(), entry);
        while map.as_object().map(|m| m.len()).unwrap_or(0) > 100 {
            let oldest = map
                .as_object()
                .unwrap()
                .iter()
                .min_by_key(|(_, v)| v.get("savedAt").and_then(Value::as_i64).unwrap_or(0))
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    map.as_object_mut().unwrap().remove(&k);
                }
                None => break,
            }
        }
        let _ = write_json_atomic(&path, &prefs);
    }

    pub fn panel_snapshot_persist_forget(&self, key: &str) {
        let path = kimi_home().join("desktop-prefs.json");
        let mut prefs = read_local_json_for_init();
        let removed = prefs
            .as_object_mut()
            .and_then(|root| root.get_mut("kimi-web.panel-tabs.v1"))
            .and_then(Value::as_object_mut)
            .map(|m| m.remove(key).is_some())
            .unwrap_or(false);
        if removed {
            let _ = write_json_atomic(&path, &prefs);
        }
    }

    pub fn panel_snapshot_load(&self, key: &str) -> Option<PanelSnapshot> {
        let prefs = read_local_json_for_init();
        let entry = prefs.get("kimi-web.panel-tabs.v1")?.get(key)?;
        let raw_tabs = entry.get("tabs")?.as_array()?;
        let mut tabs: Vec<PanelTab> = Vec::new();
        let mut seen: Vec<((PanelPage, String), usize)> = Vec::new();
        let mut active_map: std::collections::HashMap<usize, usize> =
            std::collections::HashMap::new();
        for (raw_ix, item) in raw_tabs.iter().enumerate() {
            let Some(ty) = item.get("type").and_then(Value::as_str) else {
                continue;
            };
            let payload = item.get("payload");
            let str_field = |name: &str| -> String {
                payload
                    .and_then(|p| p.get(name))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let mut tab_browser_id = String::new();
            let mut tab_seq: u64 = 0;
            let mut tab_agent_id = String::new();
            let mut tab_parent_id = String::new();
            let (page, tab_key) = match ty {
                "files" => (PanelPage::Files, String::new()),
                "term" => (PanelPage::Terminal, String::new()),
                "browser" => {
                    tab_browser_id = str_field("browserId");
                    (PanelPage::Browser, tab_browser_id.clone())
                }
                "diff" => (PanelPage::Changes, String::new()),
                "btw" => {
                    tab_parent_id = str_field("parentId");
                    tab_agent_id = str_field("agentId");
                    tab_seq = payload
                        .and_then(|p| p.get("seq"))
                        .and_then(Value::as_i64)
                        .filter(|s| *s > 0)
                        .unwrap_or(1) as u64;
                    (PanelPage::SideChat, tab_parent_id.clone())
                }
                "context" => (PanelPage::Context, String::new()),
                "file" => (PanelPage::File, str_field("path")),
                "turn-diff" => (PanelPage::TurnDiff, str_field("turnId")),
                "compaction" => (PanelPage::Compaction, str_field("turnId")),
                "agent" => (PanelPage::AgentPanel, str_field("subagentId")),
                _ => continue,
            };
            if page == PanelPage::File && tab_key.is_empty() {
                continue;
            }
            let dedup_key = match page {
                PanelPage::File
                | PanelPage::AgentPanel
                | PanelPage::Compaction
                    if !tab_key.is_empty() =>
                {
                    Some((page, tab_key.clone()))
                }
                _ => None,
            };
            if let Some(dk) = dedup_key {
                if let Some(&(_, survivor)) = seen.iter().find(|(k, _)| *k == dk) {
                    active_map.insert(raw_ix, survivor);
                    continue;
                }
                seen.push((dk, tabs.len()));
            }
            active_map.insert(raw_ix, tabs.len());
            tabs.push(PanelTab {
                page,
                key: tab_key,
                browser_id: tab_browser_id,
                seq: tab_seq,
                agent_id: tab_agent_id,
                parent_id: tab_parent_id,
            });
        }
        let raw_active = entry.get("activeIndex").and_then(Value::as_i64);
        let active = raw_active
            .and_then(|a| if a >= 0 { Some(a as usize) } else { None })
            .and_then(|raw| active_map.get(&raw).copied());
        let visible = entry.get("visible").and_then(Value::as_bool).unwrap_or(false);
        let expanded = entry
            .get("expanded")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let preview_width = entry
            .get("previewWidth")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        Some(PanelSnapshot {
            tabs,
            active,
            panel_open: visible,
            panel_expanded: expanded,
            preview_width,
        })
    }
}
