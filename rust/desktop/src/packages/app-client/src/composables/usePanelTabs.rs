//! Port of `packages/app-client/src/composables/usePanelTabs.ts`.
//!
//! Panel layout, tab policies, session snapshots, browser leases and auxiliary subscriptions.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePanelTabs.ts";
pub const TS_LINES: usize = 1514;

pub const TS_FUNCTIONS: &[&str] = &[
    "panelDraftContextKey",
    "destroyPanelSessionSnapshot",
    "forkPanelBrowserTabs",
    "usePanelTabs",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("UsePanelTabsOptions", "interface"),
    ("PREVIEW_MIN", "const"),
    ("panelDraftContextKey", "function"),
    ("destroyPanelSessionSnapshot", "function"),
    ("forkPanelBrowserTabs", "function"),
    ("usePanelTabs", "function"),
];

pub const MAIN_AGENT_ID: &str = "main";
pub const PREVIEW_WIDTH_KEY: &str = "kimi-web.file-preview-width";
pub const PREVIEW_MIN: f64 = 338.0;
pub const MAX_PARKED_BROWSER_TABS: usize = 16;
/// The persisted panel-tab snapshot cap and per-entry size guard.
pub const PANEL_SNAPSHOT_MAX_ENTRIES: usize = 100;
pub const PANEL_SNAPSHOT_MAX_BYTES: usize = 256 * 1024;

/// `panelDraftContextKey`: the draft bucket for a workspace.
pub fn panel_draft_context_key(workspace_id: &str) -> String {
    format!("__draft__:{workspace_id}")
}

use crate::packages::app_client::src::composables::useViewportWidth::{
    clamp_panel_width, panel_max_width,
};

/// `previewAreaWidth`: everything left of the side panel.
pub fn preview_area_width(viewport_width: f64, side_width: f64) -> f64 {
    (viewport_width - side_width).max(0.0)
}

/// `previewMax`.
pub fn preview_max(preview_area: f64) -> f64 {
    panel_max_width(preview_area, PREVIEW_MIN, PREVIEW_MIN)
}

/// `clampPreviewWidth`: rounded, never below the minimum.
pub fn clamp_preview_width(width: f64, preview_area: f64) -> f64 {
    clamp_panel_width(width.round(), PREVIEW_MIN, preview_max(preview_area))
}

/// `defaultPreviewWidth`: half the preview area, clamped.
pub fn default_preview_width(preview_area: f64) -> f64 {
    clamp_preview_width(preview_area / 2.0, preview_area)
}

/// `conversationWidth`: the chat column shrinks by the panel width only when
/// the panel is visible and not expanded.
pub fn conversation_width(preview_area: f64, panel_visible: bool, panel_expanded: bool, panel_width: f64) -> f64 {
    let reserved = if panel_visible && !panel_expanded { panel_width } else { 0.0 };
    (preview_area - reserved).max(0.0)
}

/// `panelMotion`: a suppressed motion counter forces a snap.
pub fn panel_motion(motion_suppressed: u32) -> &'static str {
    if motion_suppressed > 0 { "snap" } else { "animate" }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelTab {
    pub id: String,
    pub r#type: String,
    pub payload: Option<String>,
}

pub fn browser_id_of(tab: &PanelTab) -> Option<String> {
    let raw = tab.payload.as_deref()?;
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(payload) => payload.get("browserId").and_then(serde_json::Value::as_str).map(str::to_string),
        Err(_) => Some(raw.rsplit_once(':').map(|(_, id)| id).unwrap_or(raw).to_string()),
    }
}

pub fn tab_key(tab: &PanelTab) -> Option<String> {
    use crate::packages::app_client::src::panel::panelRegistry::{panel_registry_entry, PanelTabType};
    let definition = panel_registry_entry(PanelTabType::parse(&tab.r#type)?)?;
    let key_of = definition.key_of?;
    let raw = tab.payload.as_deref()?;
    let payload = serde_json::from_str::<serde_json::Value>(raw).unwrap_or_else(|_| match tab.r#type.as_str() {
        "file" => serde_json::json!({ "path": raw }),
        "agent" => serde_json::json!({ "subagentId": raw }),
        "compaction" => serde_json::json!({ "turnId": raw }),
        _ => serde_json::Value::Null,
    });
    Some(format!("{}:{}", tab.r#type, key_of(&payload)))
}

/// `nextTabId` over a running counter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabIdCounter {
    next: u64,
}

impl TabIdCounter {
    pub fn next_id(&mut self) -> String {
        self.next += 1;
        format!("panel-tab-{}", self.next)
    }
}

/// `sessionBrowserTabs`: browser tabs belong to the session in their payload.
pub fn session_browser_tabs<'a>(tabs: &'a [PanelTab], session_id: &str) -> Vec<&'a PanelTab> {
    tabs.iter()
        .filter(|tab| tab.r#type == "browser")
        .filter(|tab| tab.payload.as_deref().is_some_and(|payload| {
            match serde_json::from_str::<serde_json::Value>(payload) {
                Ok(value) => value.get("sessionId").and_then(serde_json::Value::as_str) == Some(session_id),
                Err(_) => payload.split_once(':').is_some_and(|(owner, _)| owner == session_id),
            }
        }))
        .collect()
}

/// `openedTabIndex`: right after the opener, or at the end when the opener is absent or gone.
pub fn opened_tab_index(tabs: &[PanelTab], opener_id: Option<&str>) -> i64 {
    let Some(opener_id) = opener_id else {
        return tabs.len() as i64;
    };
    tabs.iter()
        .position(|tab| tab.id == opener_id)
        .map(|index| (index + 1) as i64)
        .unwrap_or(tabs.len() as i64)
}

/// `moveTabAfter`: remove the tab and insert it right after the target.
pub fn move_tab_after(tabs: &mut Vec<PanelTab>, id: &str, after_id: &str) {
    let Some(index) = tabs.iter().position(|tab| tab.id == id) else {
        return;
    };
    if id == after_id || !tabs.iter().any(|candidate| candidate.id == after_id) {
        return;
    }
    let tab = tabs.remove(index);
    if let Some(target) = tabs.iter().position(|candidate| candidate.id == after_id) {
        tabs.insert(target + 1, tab);
    }
}

/// One persisted snapshot entry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelSnapshot {
    pub tabs: Vec<PanelTab>,
    pub activeTabId: Option<String>,
    pub savedAt: u64,
    pub workspace_id: Option<String>,
    pub visible: bool,
    pub expanded: bool,
}

/// `restore`: newest first, capped by count and per-entry size, keeping only
/// entries whose savedAt is newer than the entry they replace.
pub fn restore_snapshots(entries: &[(String, PanelSnapshot, usize)]) -> Vec<(String, PanelSnapshot)> {
    let mut kept: Vec<(String, PanelSnapshot)> = Vec::new();
    let mut sorted: Vec<&(String, PanelSnapshot, usize)> = entries.iter().collect();
    sorted.sort_by(|a, b| b.1.savedAt.cmp(&a.1.savedAt));
    for (key, snapshot, bytes) in sorted {
        if kept.len() >= PANEL_SNAPSHOT_MAX_ENTRIES || *bytes > PANEL_SNAPSHOT_MAX_BYTES {
            continue;
        }
        if let Some(existing) = kept.iter().find(|(existing, _)| existing == key) {
            if existing.1.savedAt >= snapshot.savedAt {
                continue;
            }
        }
        kept.retain(|(existing, _)| existing != key);
        kept.push((key.clone(), snapshot.clone()));
    }
    kept
}

/// `parkedBrowserTabs`: tabs above the parked limit are suspended oldest first.
pub fn tabs_to_park(parked: &[String], limit: usize) -> Vec<String> {
    if parked.len() <= limit {
        return Vec::new();
    }
    parked[..parked.len() - limit].to_vec()
}

/// `renameBrowserTab` / `updateBrowserTabTitle` keep a non-empty title only.
pub fn normalized_tab_title(title: &str) -> Option<String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Complete stateful tab controller matching core operations in `usePanelTabs.ts`
/// (`makeTab`, `createTab`, `cycleTab`, `closeOtherTabs`, `closeTabsToRight`,
/// `closeAllTabs`, `hidePanel`, `showPanel`, `toggleExpanded`, `leaveChatView`,
/// `bumpInteractionVersion`, `isCompactionPanelOpen`, `touchSnapshot`,
/// `discardSnapshot`, `trimParkedBrowserTabs`, `destroySessionSnapshot`).
#[derive(Clone, Debug, Default)]
pub struct PanelTabsState {
    pub tabs: Vec<PanelTab>,
    pub active_tab_id: Option<String>,
    pub visible: bool,
    pub expanded: bool,
    pub can_expand: bool,
    pub interaction_version: u64,
    pub snapshots: Vec<(String, PanelSnapshot)>,
    pub parked_browser_tabs: Vec<String>,
    pub id_counter: TabIdCounter,
    pub displayed_context_key: Option<String>,
    pub displayed_workspace_id: Option<String>,
    pub destroyed_contexts: std::collections::HashSet<String>,
    pub suspended_browsers: std::collections::HashSet<String>,
    pub removed_tabs: Vec<PanelTab>,
    pub suspended_tabs: Vec<PanelTab>,
}

impl PanelTabsState {
    pub fn active_tab(&self) -> Option<&PanelTab> {
        let id = self.active_tab_id.as_deref()?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn make_tab(&mut self, tab_type: &str, payload: Option<String>) -> PanelTab {
        PanelTab {
            id: self.id_counter.next_id(),
            r#type: tab_type.to_string(),
            payload,
        }
    }

    pub fn create_tab(&mut self, tab_type: &str, payload: Option<String>) -> PanelTab {
        let tab = self.make_tab(tab_type, payload);
        self.tabs.push(tab.clone());
        tab
    }

    pub fn activate_tab(&mut self, id: &str) -> bool {
        if !self.tabs.iter().any(|t| t.id == id) {
            return false;
        }
        self.active_tab_id = Some(id.to_string());
        self.visible = true;
        self.interaction_version += 1;
        true
    }

    pub fn close_tab(&mut self, id: &str) -> Option<PanelTab> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;
        let removed = self.tabs.remove(idx);
        if self.active_tab_id.as_deref() == Some(id) {
            self.active_tab_id = self
                .tabs
                .get(idx)
                .or_else(|| self.tabs.last())
                .map(|t| t.id.clone());
            if self.tabs.is_empty() {
                self.visible = false;
                self.expanded = false;
            }
        }
        self.interaction_version += 1;
        self.removed_tabs.push(removed.clone());
        Some(removed)
    }

    pub fn cycle_tab(&mut self, direction: isize) -> bool {
        if !self.visible || self.tabs.len() < 2 {
            return false;
        }
        let len = self.tabs.len() as isize;
        let idx = self
            .tabs
            .iter()
            .position(|t| self.active_tab_id.as_deref() == Some(t.id.as_str()))
            .unwrap_or(0) as isize;
        let next = ((idx + direction) % len + len) % len;
        let next_id = self.tabs[next as usize].id.clone();
        self.activate_tab(&next_id)
    }

    pub fn close_other_tabs(&mut self, keep_id: &str) {
        let remove_ids: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.id != keep_id)
            .map(|t| t.id.clone())
            .collect();
        for id in remove_ids {
            self.close_tab(&id);
        }
    }

    pub fn close_tabs_to_right(&mut self, anchor_id: &str) {
        let Some(idx) = self.tabs.iter().position(|t| t.id == anchor_id) else {
            return;
        };
        let remove_ids: Vec<String> = self.tabs[idx + 1..].iter().map(|t| t.id.clone()).collect();
        for id in remove_ids {
            self.close_tab(&id);
        }
    }

    pub fn close_all_tabs(&mut self) {
        let remove_ids: Vec<String> = self.tabs.iter().map(|t| t.id.clone()).collect();
        for id in remove_ids {
            self.close_tab(&id);
        }
    }

    pub fn hide_panel(&mut self) -> bool {
        if !self.visible {
            return false;
        }
        self.visible = false;
        self.expanded = false;
        self.interaction_version += 1;
        true
    }

    pub fn show_panel(&mut self) {
        self.visible = true;
        self.interaction_version += 1;
    }

    pub fn toggle_expanded(&mut self) {
        if !self.can_expand {
            return;
        }
        self.expanded = !self.expanded;
        if self.expanded {
            self.visible = true;
        }
        self.interaction_version += 1;
    }

    pub fn leave_chat_view(&mut self) {
        self.expanded = false;
        self.interaction_version += 1;
    }

    pub fn bump_interaction_version(&mut self) {
        self.interaction_version += 1;
    }

    pub fn is_compaction_panel_open(&self, turn_id: &str) -> bool {
        self.visible
            && self.active_tab().is_some_and(|tab| tab.r#type == "compaction" &&
                (tab.payload.as_deref() == Some(turn_id) || tab.payload.as_deref()
                    .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
                    .is_some_and(|payload| payload.get("turnId").and_then(serde_json::Value::as_str) == Some(turn_id))))
    }

    pub fn touch_snapshot(&mut self, key: &str, snapshot: PanelSnapshot) {
        self.snapshots.retain(|(k, _)| k != key);
        self.snapshots.push((key.to_string(), snapshot));
        while self.snapshots.len() > PANEL_SNAPSHOT_MAX_ENTRIES {
            let (_, removed) = self.snapshots.remove(0);
            self.removed_tabs.extend(removed.tabs);
        }
    }

    pub fn discard_snapshot(&mut self, key: &str) -> bool {
        let before = self.snapshots.len();
        self.snapshots.retain(|(k, _)| k != key);
        self.snapshots.len() != before
    }

    pub fn destroy_session_snapshot(&mut self, session_id: &str) {
        self.destroyed_contexts.insert(session_id.to_string());
        let mut removed = std::collections::BTreeMap::new();
        if let Some(index) = self.snapshots.iter().position(|(key, _)| key == session_id) {
            for tab in self.snapshots.remove(index).1.tabs { removed.insert(tab.id.clone(), tab); }
        }
        if self.displayed_context_key.as_deref() == Some(session_id) {
            for tab in std::mem::take(&mut self.tabs) { removed.insert(tab.id.clone(), tab); }
            self.active_tab_id = None;
            self.visible = false;
            self.expanded = false;
        }
        self.removed_tabs.extend(removed.into_values());
    }

    pub fn move_tab(&mut self, id: &str, index: usize) -> bool {
        let Some(from) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        let target = index.min(self.tabs.len().saturating_sub(1));
        if from == target {
            return false;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(target, tab);
        self.interaction_version += 1;
        true
    }

    pub fn add_tab_in_background(&mut self, tab_type: &str, payload: Option<String>) -> PanelTab {
        let tab = self.make_tab(tab_type, payload);
        self.tabs.push(tab.clone());
        tab
    }

    pub fn open_tab(&mut self, tab_type: &str, payload: Option<String>) -> PanelTab {
        let candidate = PanelTab {
            id: String::new(),
            r#type: tab_type.to_string(),
            payload: payload.clone(),
        };
        use crate::packages::app_client::src::panel::panelRegistry::{panel_registry_entry, PanelTabPolicy, PanelTabType};
        let singleton = PanelTabType::parse(tab_type).and_then(panel_registry_entry)
            .is_some_and(|definition| definition.policy == PanelTabPolicy::Singleton);
        let key = tab_key(&candidate);
        if let Some(index) = self.tabs.iter().position(|tab| tab.r#type == tab_type
            && (singleton || key.as_ref().is_some_and(|key| tab_key(tab).as_ref() == Some(key)))) {
            if payload.is_some() {
                self.tabs[index].payload = payload;
            }
            let existing = self.tabs[index].clone();
            self.activate_tab(&existing.id);
            return existing;
        }
        let tab = self.create_tab(tab_type, payload);
        let id = tab.id.clone();
        self.activate_tab(&id);
        tab
    }

    pub fn browser_tab_owner(&self, browser_id: &str) -> Option<(String, String)> {
        let matches = |tab: &PanelTab| {
            tab.r#type == "browser" && browser_id_of(tab).as_deref() == Some(browser_id)
        };
        if let Some(tab) = self.tabs.iter().find(|t| matches(t)) {
            return Some((self.displayed_context_key.clone().unwrap_or_else(|| "__active__".into()), tab.id.clone()));
        }
        for (session_id, snapshot) in &self.snapshots {
            if let Some(tab) = snapshot.tabs.iter().find(|t| matches(t)) {
                return Some((session_id.clone(), tab.id.clone()));
            }
        }
        None
    }

    pub fn controlled_browser_sessions(&self, controlled: &[String]) -> Vec<String> {
        let mut sessions: Vec<String> = self
            .snapshots
            .iter()
            .map(|(k, _)| k.clone())
            .filter(|k| is_browser_session_controlled(controlled, k))
            .collect();
        sessions.sort();
        sessions.dedup();
        sessions
    }

    pub fn capture_snapshot(&mut self, session_id: &str, saved_at: u64) {
        use crate::packages::app_client::src::panel::panelRegistry::{panel_registry_entry, PanelTabType};
        if self.destroyed_contexts.contains(session_id) { return; }
        let tabs: Vec<_> = self.tabs.iter().filter(|tab| PanelTabType::parse(&tab.r#type)
            .and_then(panel_registry_entry).is_some_and(|entry| entry.restorable)).cloned().collect();
        if tabs.is_empty() && !self.visible {
            self.discard_snapshot(session_id);
            return;
        }
        let snapshot = PanelSnapshot {
            activeTabId: self.active_tab_id.clone().filter(|id| tabs.iter().any(|tab| &tab.id == id)),
            tabs,
            savedAt: saved_at,
            workspace_id: self.displayed_workspace_id.clone(),
            visible: self.visible,
            expanded: self.expanded,
        };
        self.touch_snapshot(session_id, snapshot);
        let _ = self.trim_parked_browser_tabs(MAX_PARKED_BROWSER_TABS);
    }

    pub fn restore_snapshot(&mut self, session_id: &str) -> bool {
        self.restore_snapshot_with_targets(session_id, &[], None)
    }

    pub fn restore_snapshot_with_targets(&mut self, session_id: &str, tasks: &[PanelTaskRef], side_agents: Option<&[String]>) -> bool {
        let Some(index) = self.snapshots.iter().position(|(key, _)| key == session_id) else { return false; };
        let (_, snapshot) = self.snapshots.remove(index);
        let source_empty = snapshot.tabs.is_empty();
        let mut tabs = Vec::new();
        let mut survivor_by_key: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut active = None;
        for mut tab in snapshot.tabs {
            let selected = snapshot.activeTabId.as_deref() == Some(tab.id.as_str());
            if let Some(raw) = tab.payload.as_deref() {
                if let Ok(mut payload) = serde_json::from_str::<serde_json::Value>(raw) {
                    if tab.r#type == "agent" {
                        let agent = payload.get("subagentId").and_then(serde_json::Value::as_str).unwrap_or("");
                        let agent = self.resolve_agent_target(tasks, agent);
                        payload["sessionId"] = serde_json::json!(session_id);
                        payload["subagentId"] = serde_json::json!(agent);
                        tab.payload = Some(payload.to_string());
                    } else if tab.r#type == "btw" && side_agents.is_some_and(|agents| !payload.get("agentId")
                        .and_then(serde_json::Value::as_str).is_some_and(|agent| agents.iter().any(|id| id == agent))) {
                        continue;
                    }
                }
            }
            if let Some(key) = tab_key(&tab) {
                if let Some(survivor) = survivor_by_key.get(&key) {
                    if selected { active = Some(survivor.clone()); }
                    continue;
                }
                survivor_by_key.insert(key, tab.id.clone());
            }
            if tab.r#type == "browser" {
                if let Some(id) = browser_id_of(&tab) { self.suspended_browsers.remove(&id); }
            }
            if selected { active = Some(tab.id.clone()); }
            tabs.push(tab);
        }
        self.active_tab_id = active.or_else(|| tabs.last().map(|tab| tab.id.clone()));
        self.visible = snapshot.visible && (!tabs.is_empty() || source_empty);
        self.expanded = self.visible && snapshot.expanded;
        self.tabs = tabs;
        self.displayed_context_key = Some(session_id.into());
        self.displayed_workspace_id = snapshot.workspace_id;
        self.interaction_version += 1;
        true
    }

    pub fn drain_removed_tabs(&mut self, host: &mut dyn PanelTabsHost) {
        let mut released = std::collections::HashSet::new();
        for tab in std::mem::take(&mut self.removed_tabs) {
            if !released.insert(tab.id.clone()) { continue; }
            if tab.r#type == "browser" {
                if let Some(id) = browser_id_of(&tab) {
                    self.suspended_browsers.remove(&id);
                    self.suspended_tabs.retain(|pending| browser_id_of(pending).as_deref() != Some(id.as_str()));
                }
            }
            host.on_tab_removed(&tab);
        }
    }

    pub fn trim_parked_browser_tabs(&mut self, limit: usize) -> Vec<String> {
        self.trim_parked_browser_tabs_protected(limit, None, None, false)
    }

    pub fn trim_parked_browser_tabs_protected(&mut self, limit: usize, protected_context: Option<&str>, protected_tab: Option<&str>, suspend: bool) -> Vec<String> {
        let displayed = self.displayed_context_key.clone();
        let mut count = self.snapshots.iter().filter(|(context, _)| Some(context.as_str()) != protected_context && displayed.as_deref() != Some(context.as_str()))
            .map(|(_, snapshot)| snapshot.tabs.iter().filter(|tab| tab.r#type == "browser" && browser_id_of(tab).is_some_and(|id| !self.suspended_browsers.contains(&id))).count()).sum::<usize>();
        let mut evicted = Vec::new();
        while count > limit {
            let candidate = self.snapshots.iter().enumerate().filter(|(_, (context, _))| Some(context.as_str()) != protected_context && displayed.as_deref() != Some(context.as_str()))
                .find_map(|(snapshot_index, (_, snapshot))| snapshot.tabs.iter().enumerate().find(|(_, tab)| {
                    tab.r#type == "browser" && Some(tab.id.as_str()) != protected_tab && browser_id_of(tab).is_some_and(|id| !self.suspended_browsers.contains(&id))
                        && !tab.payload.as_deref().and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok()).is_some_and(|payload| payload.get("controlled").is_some())
                }).map(|(tab_index, _)| (snapshot_index, tab_index)));
            let Some((snapshot_index, tab_index)) = candidate else { break; };
            let tab = self.snapshots[snapshot_index].1.tabs[tab_index].clone();
            if let Some(id) = browser_id_of(&tab) {
                if suspend { self.suspended_browsers.insert(id.clone()); }
                else { self.suspended_browsers.remove(&id); }
                evicted.push(id);
            }
            if suspend { self.suspended_tabs.push(tab); }
            else {
                let snapshot = &mut self.snapshots[snapshot_index].1;
                snapshot.tabs.remove(tab_index);
                if snapshot.activeTabId.as_deref() == Some(tab.id.as_str()) { snapshot.activeTabId = None; }
                self.removed_tabs.push(tab);
                if self.snapshots[snapshot_index].1.tabs.is_empty() { self.snapshots.remove(snapshot_index); }
            }
            count -= 1;
        }
        self.parked_browser_tabs = self.snapshots.iter().flat_map(|(_, snapshot)| snapshot.tabs.iter()).filter_map(browser_id_of).filter(|id| !self.suspended_browsers.contains(id)).collect();
        evicted
    }

    pub fn drain_suspended_tabs(&mut self, host: &mut dyn PanelTabsHost) {
        let mut suspended = std::collections::HashSet::new();
        for tab in std::mem::take(&mut self.suspended_tabs) {
            let Some(id) = browser_id_of(&tab) else { continue; };
            if self.suspended_browsers.contains(&id) && suspended.insert(id) { host.on_browser_suspended(&tab); }
        }
    }

    pub fn without_motion<T>(&mut self, motion_suppressed: &mut u32, run: impl FnOnce(&mut Self) -> T) -> T {
        *motion_suppressed += 1;
        let result = run(self);
        *motion_suppressed = motion_suppressed.saturating_sub(1);
        result
    }

    pub fn is_session_destroyed(&self, destroyed_contexts: &std::collections::BTreeSet<String>, session_id: &str) -> bool {
        destroyed_contexts.contains(session_id)
    }

    pub fn agent_task_of<'a>(&self, tasks: &'a [PanelTaskRef], target: &str) -> Option<&'a PanelTaskRef> {
        tasks.iter().find(|tk| tk.agent_id.as_deref() == Some(target) || tk.id == target)
    }

    pub fn agent_task_description_of<'a>(&self, tasks: &'a [PanelTaskRef], target: &str) -> Option<&'a str> {
        self.agent_task_of(tasks, target)
            .and_then(|tk| tk.description.as_deref())
            .filter(|d| !d.is_empty())
    }

    pub fn is_shell_tab(&self, tasks: &[PanelTaskRef], subagent_id: &str, shell_task_flag: bool) -> bool {
        match self.agent_task_of(tasks, subagent_id) {
            Some(tk) => tk.kind == "bash",
            None => shell_task_flag,
        }
    }

    pub fn resolve_agent_target(&self, tasks: &[PanelTaskRef], target: &str) -> String {
        self.agent_task_of(tasks, target)
            .and_then(|tk| tk.agent_id.clone())
            .unwrap_or_else(|| target.to_string())
    }

    pub fn release_streamed_output(
        &self,
        streamed_output: &mut Option<(String, String)>,
        mut unwatch: impl FnMut(&str, &str, &str),
    ) {
        if let Some((session_id, task_id)) = streamed_output.take() {
            unwatch(&session_id, "main", &task_id);
        }
    }

    pub fn streamed_output_of<'a>(
        &self,
        session_id: &str,
        task_id: &str,
        lookup: impl FnOnce(&str, &str, &str) -> Option<&'a str>,
    ) -> Option<&'a str> {
        lookup(session_id, "main", task_id)
    }

    pub fn sync_agent_conversation(
        &self,
        subscribed_agent: &mut Option<(String, String)>,
        tasks: &[PanelTaskRef],
        want: Option<(&str, &str, bool)>,
        mut deactivate: impl FnMut(&str, &str),
        mut activate: impl FnMut(&str, &str),
    ) {
        let active_want = if self.visible && self.active_tab().is_some_and(|t| t.r#type == "agent") {
            want
        } else {
            None
        };
        if let (Some((sub_sid, sub_aid)), Some((want_sid, want_aid, is_shell))) = (subscribed_agent.as_ref(), active_want) {
            if sub_sid == want_sid && sub_aid == want_aid {
                let task = self.agent_task_of(tasks, sub_aid);
                if should_activate_conversation(
                    is_shell || task.is_some_and(|t| t.kind == "bash"),
                    task.map(|t| t.kind.as_str()),
                    task.and_then(|t| t.agent_id.as_deref()),
                    sub_aid,
                ) {
                    return;
                }
            }
        }
        if let Some((old_sid, old_aid)) = subscribed_agent.take() {
            deactivate(&old_sid, &old_aid);
        }
        if let Some((want_sid, want_aid, is_shell)) = active_want {
            let task = self.agent_task_of(tasks, want_aid);
            if should_activate_conversation(
                is_shell || task.is_some_and(|t| t.kind == "bash"),
                task.map(|t| t.kind.as_str()),
                task.and_then(|t| t.agent_id.as_deref()),
                want_aid,
            ) {
                activate(want_sid, want_aid);
                *subscribed_agent = Some((want_sid.to_string(), want_aid.to_string()));
            }
        }
    }

    pub fn update_browser_tab_json(
        &mut self,
        id: &str,
        mut update: impl FnMut(&mut serde_json::Map<String, serde_json::Value>) -> bool,
    ) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id && t.r#type == "browser") else {
            return false;
        };
        let mut obj = tab
            .payload
            .as_deref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        if !update(&mut obj) {
            return false;
        }
        tab.payload = Some(serde_json::Value::Object(obj).to_string());
        true
    }

    pub fn rename_browser_tab(&mut self, id: &str, title: &str) -> bool {
        let trimmed = title.trim();
        let custom: String = trimmed.chars().take(512).collect();
        self.update_browser_tab_json(id, |obj| {
            if custom.is_empty() {
                obj.remove("customTitle");
            } else {
                obj.insert("customTitle".into(), serde_json::Value::String(custom.clone()));
            }
            true
        })
    }

    pub fn update_browser_tab_title(&mut self, id: &str, title: &str) -> bool {
        let normalized = title.trim();
        self.update_browser_tab_json(id, |obj| {
            let next = if normalized.is_empty() { None } else { Some(normalized) };
            if obj.get("title").and_then(|v| v.as_str()) == next {
                return false;
            }
            match next {
                Some(t) => obj.insert("title".into(), serde_json::Value::String(t.to_string())),
                None => obj.remove("title"),
            };
            true
        })
    }

    pub fn update_browser_tab_loading(&mut self, id: &str, loading: bool) -> bool {
        self.update_browser_tab_json(id, |obj| {
            if obj.get("loading").and_then(|v| v.as_bool()).unwrap_or(false) == loading {
                return false;
            }
            obj.insert("loading".into(), serde_json::Value::Bool(loading));
            true
        })
    }

    pub fn update_browser_tab_favicon(&mut self, id: &str, favicon: Option<&str>) -> bool {
        self.update_browser_tab_json(id, |obj| {
            if obj.get("favicon").and_then(|v| v.as_str()) == favicon {
                return false;
            }
            match favicon {
                Some(f) => obj.insert("favicon".into(), serde_json::Value::String(f.to_string())),
                None => obj.remove("favicon"),
            };
            true
        })
    }

    pub fn update_session_browser_tabs(
        &mut self,
        active_context_key: &str,
        session_id: &str,
        mut update: impl FnMut(Vec<PanelTab>) -> Vec<PanelTab>,
    ) -> bool {
        if session_id == active_context_key {
            self.tabs = update(std::mem::take(&mut self.tabs));
            return true;
        }
        if let Some((_, snapshot)) = self.snapshots.iter_mut().find(|(k, _)| k == session_id) {
            snapshot.tabs = update(std::mem::take(&mut snapshot.tabs));
            return true;
        }
        false
    }

    pub fn close_session_browser_tab(
        &mut self,
        active_context_key: &str,
        session_id: &str,
        id: &str,
        expected_lease_id: Option<&str>,
    ) -> Option<PanelTab> {
        let matches_lease = |tab: &PanelTab| -> bool {
            match expected_lease_id {
                None => true,
                Some(lease) => tab
                    .payload
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                    .and_then(|v| v.pointer("/controlled/leaseId").and_then(|x| x.as_str()).map(str::to_string))
                    .as_deref()
                    == Some(lease),
            }
        };
        if session_id == active_context_key {
            let ok = self.tabs.iter().any(|t| t.id == id && t.r#type == "browser" && matches_lease(t));
            if !ok {
                return None;
            }
            return self.close_tab(id);
        }
        let (_, snapshot) = self.snapshots.iter_mut().find(|(k, _)| k == session_id)?;
        let idx = snapshot.tabs.iter().position(|t| t.id == id && t.r#type == "browser" && matches_lease(t))?;
        let removed = snapshot.tabs.remove(idx);
        if snapshot.activeTabId.as_deref() == Some(id) {
            snapshot.activeTabId = snapshot.tabs.get(idx).or_else(|| snapshot.tabs.last()).map(|t| t.id.clone());
        }
        Some(removed)
    }

    pub fn control_browser_tab(
        &mut self,
        active_context_key: &str,
        session_id: &str,
        id: Option<&str>,
        turn_id: &str,
        lease_id: &str,
        controller: Option<serde_json::Value>,
    ) -> bool {
        let has_tab = match id {
            None => true,
            Some(target_id) => {
                if session_id == active_context_key {
                    self.tabs.iter().any(|t| t.id == target_id && t.r#type == "browser")
                } else {
                    self.snapshots
                        .iter()
                        .find(|(k, _)| k == session_id)
                        .is_some_and(|(_, s)| s.tabs.iter().any(|t| t.id == target_id && t.r#type == "browser"))
                }
            }
        };
        if !has_tab {
            return false;
        }
        self.update_session_browser_tabs(active_context_key, session_id, |tabs| {
            tabs.into_iter()
                .map(|mut tab| {
                    if tab.r#type != "browser" {
                        return tab;
                    }
                    let mut obj = tab
                        .payload
                        .as_deref()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                        .and_then(|v| v.as_object().cloned())
                        .unwrap_or_default();
                    if id == Some(tab.id.as_str()) {
                        let mut controlled = serde_json::Map::new();
                        controlled.insert("leaseId".into(), serde_json::Value::String(lease_id.to_string()));
                        controlled.insert("turnId".into(), serde_json::Value::String(turn_id.to_string()));
                        controlled.insert("status".into(), serde_json::Value::String("running".into()));
                        if let Some(ref ctrl) = controller {
                            controlled.insert("controller".into(), ctrl.clone());
                        }
                        obj.insert("controlled".into(), serde_json::Value::Object(controlled));
                    } else {
                        obj.remove("controlled");
                    }
                    tab.payload = Some(serde_json::Value::Object(obj).to_string());
                    tab
                })
                .collect()
        })
    }

    pub fn release_browser_tab(
        &mut self,
        active_context_key: &str,
        session_id: &str,
        id: &str,
        expected_lease_id: &str,
    ) -> bool {
        let tabs: &[PanelTab] = if session_id == active_context_key {
            &self.tabs
        } else if let Some((_, snap)) = self.snapshots.iter().find(|(k, _)| k == session_id) {
            &snap.tabs
        } else {
            return false;
        };
        let lease_matches = tabs
            .iter()
            .find(|t| t.id == id && t.r#type == "browser")
            .and_then(|t| t.payload.as_deref())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .and_then(|v| v.pointer("/controlled/leaseId").and_then(|x| x.as_str()).map(str::to_string))
            .as_deref()
            == Some(expected_lease_id);
        if !lease_matches {
            return false;
        }
        self.update_session_browser_tabs(active_context_key, session_id, |mut tabs| {
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) {
                if let Some(mut payload) = tab.payload.as_deref().and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok()) {
                    if let Some(object) = payload.as_object_mut() { object.remove("controlled"); }
                    tab.payload = Some(payload.to_string());
                }
            }
            tabs
        })
    }

    pub fn release_browser_run(
        &mut self,
        active_context_key: &str,
        session_id: &str,
        agent_id: &str,
        generation: u64,
        turn_id: u64,
    ) -> bool {
        let mut released = false;
        self.update_session_browser_tabs(active_context_key, session_id, |tabs| {
            tabs.into_iter()
                .map(|mut tab| {
                    if tab.r#type != "browser" {
                        return tab;
                    }
                    let mut obj = tab
                        .payload
                        .as_deref()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                        .and_then(|v| v.as_object().cloned())
                        .unwrap_or_default();
                    let matches = obj
                        .get("controlled")
                        .and_then(|c| c.pointer("/controller/run"))
                        .is_some_and(|r| {
                            r.get("agentId").and_then(|x| x.as_str()) == Some(agent_id)
                                && r.get("generation").and_then(|x| x.as_u64()) == Some(generation)
                                && r.get("turnId").and_then(|x| x.as_u64()) == Some(turn_id)
                        });
                    if matches {
                        obj.remove("controlled");
                        released = true;
                        tab.payload = Some(serde_json::Value::Object(obj).to_string());
                    }
                    tab
                })
                .collect()
        });
        if released {
            let _ = self.trim_parked_browser_tabs(MAX_PARKED_BROWSER_TABS);
        }
        released
    }

    pub fn release_browser_main_control(&mut self, active_context_key: &str, session_id: &str) -> bool {
        let mut released = false;
        self.update_session_browser_tabs(active_context_key, session_id, |tabs| {
            tabs.into_iter()
                .map(|mut tab| {
                    if tab.r#type != "browser" {
                        return tab;
                    }
                    let mut obj = tab
                        .payload
                        .as_deref()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                        .and_then(|v| v.as_object().cloned())
                        .unwrap_or_default();
                    let has_main = obj
                        .get("controlled")
                        .is_some_and(|c| c.get("controller").is_none());
                    if has_main {
                        obj.remove("controlled");
                        released = true;
                        tab.payload = Some(serde_json::Value::Object(obj).to_string());
                    }
                    tab
                })
                .collect()
        });
        if released {
            let _ = self.trim_parked_browser_tabs(MAX_PARKED_BROWSER_TABS);
        }
        released
    }

    pub fn sync_browser_controls(
        &mut self,
        active_session_id: Option<&str>,
        get_state: impl Fn(&str) -> (Option<String>, &'static str),
    ) -> bool {
        let mut sessions: Vec<String> = self.snapshots.iter().map(|(k, _)| k.clone()).collect();
        if let Some(sid) = active_session_id {
            if !sessions.iter().any(|s| s == sid) {
                sessions.push(sid.to_string());
            }
        }
        let active_key = active_session_id.unwrap_or("");
        let mut released = false;
        for sid in sessions {
            let (turn_id, status) = get_state(&sid);
            self.update_session_browser_tabs(active_key, &sid, |tabs| {
                tabs.into_iter()
                    .map(|mut tab| {
                        if tab.r#type != "browser" {
                            return tab;
                        }
                        let mut obj = tab
                            .payload
                            .as_deref()
                            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                            .and_then(|v| v.as_object().cloned())
                            .unwrap_or_default();
                        let Some(ctrl) = obj.get("controlled").and_then(|v| v.as_object()).cloned() else {
                            return tab;
                        };
                        if ctrl.contains_key("controller") {
                            return tab;
                        }
                        let ctrl_turn = ctrl.get("turnId").and_then(|v| v.as_str());
                        let ended = status != "unknown" && (status == "idle" || turn_id.as_deref() != ctrl_turn);
                        if !ended && ctrl.get("status").and_then(|v| v.as_str()) == Some(status) {
                            return tab;
                        }
                        if ended {
                            obj.remove("controlled");
                            released = true;
                        } else {
                            let mut next = ctrl;
                            next.insert("status".into(), serde_json::Value::String(status.to_string()));
                            obj.insert("controlled".into(), serde_json::Value::Object(next));
                        }
                        tab.payload = Some(serde_json::Value::Object(obj).to_string());
                        tab
                    })
                    .collect()
            });
        }
        if released {
            let _ = self.trim_parked_browser_tabs(MAX_PARKED_BROWSER_TABS);
        }
        released
    }

    pub fn reset_diff_state(&self, diff_mode: &mut &'static str, diff_path: &mut Option<String>) {
        *diff_mode = "list";
        *diff_path = None;
    }

    pub fn open_diff_detail(
        &mut self,
        root: Option<&str>,
        diff_mode: &mut &'static str,
        diff_path: &mut Option<String>,
        clear_file_diff: impl FnOnce(),
    ) -> PanelTab {
        let existing = self.tabs.iter().find(|t| t.r#type == "diff").cloned();
        let current_root = existing.as_ref().and_then(|t| t.payload.as_deref());
        if existing.is_none() || current_root != root {
            self.reset_diff_state(diff_mode, diff_path);
            if existing.is_some() {
                clear_file_diff();
            }
        }
        self.open_tab("diff", root.map(str::to_string))
    }

    pub fn close_diff_detail(&mut self) -> Option<PanelTab> {
        let id = self.tabs.iter().find(|t| t.r#type == "diff").map(|t| t.id.clone())?;
        self.close_tab(&id)
    }

    pub fn select_diff_file(
        &self,
        path: &str,
        root: Option<&str>,
        diff_mode: &mut &'static str,
        diff_path: &mut Option<String>,
        load_file_diff: impl FnOnce(&str, Option<&str>),
    ) {
        *diff_mode = "detail";
        *diff_path = Some(path.to_string());
        load_file_diff(path, root);
    }

    pub fn open_turn_diff(&mut self, payload: &str) -> Option<PanelTab> {
        if self.visible {
            if let Some(active) = self.active_tab() {
                if active.r#type == "turn-diff" && active.payload.as_deref() == Some(payload) {
                    let id = active.id.clone();
                    let _ = self.close_tab(&id);
                    return None;
                }
            }
        }
        Some(self.open_tab("turn-diff", Some(payload.to_string())))
    }

    pub fn open_file_preview(&mut self, payload: &str) -> PanelTab {
        self.open_tab("file", Some(payload.to_string()))
    }

    pub fn open_files_panel(&mut self) -> PanelTab {
        self.open_tab("files", None)
    }

    pub fn update_tab_payload(&mut self, id: &str, payload: Option<String>) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        tab.payload = payload;
        true
    }

    pub fn update_tab_presentation(
        &self,
        presentations: &mut std::collections::BTreeMap<String, PanelTabPresentation>,
        id: &str,
        presentation: Option<PanelTabPresentation>,
    ) {
        match presentation {
            Some(p) => {
                presentations.insert(id.to_string(), p);
            }
            None => {
                presentations.remove(id);
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelTaskRef {
    pub id: String,
    pub kind: String,
    pub agent_id: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelTabPresentation {
    pub title: Option<String>,
    pub icon: Option<String>,
    pub favicon: Option<String>,
    pub status_icon: Option<String>,
    pub status_label: Option<String>,
}

/// `destroyPanelSessionSnapshot(sessionId)`: removes any cached snapshot for `sessionId`.
pub fn destroy_panel_session_snapshot(state: &mut PanelTabsState, session_id: &str) {
    state.destroy_session_snapshot(session_id);
}

/// `forkPanelBrowserTabs(source, target, clone)`: clones every browser tab from
/// `source`'s snapshot into `target`'s snapshot, preserving the active browser
/// tab index and dropping `controlled` leases via the supplied `clone` closure.
pub fn fork_panel_browser_tabs(
    state: &mut PanelTabsState,
    source: &str,
    target: &str,
    active_session_id: Option<&str>,
    saved_at: u64,
    mut clone: impl FnMut(&str) -> Result<String, String>,
) -> Result<usize, String> {
    if source == target {
        return Ok(0);
    }
    let source_tabs = if active_session_id == Some(source) {
        (state.tabs.clone(), state.active_tab_id.clone(), state.visible)
    } else if let Some((_, snap)) = state.snapshots.iter().find(|(k, _)| k == source) {
        (snap.tabs.clone(), snap.activeTabId.clone(), snap.visible)
    } else {
        return Ok(0);
    };
    let mut cloned: Vec<PanelTab> = Vec::new();
    let mut cloned_active_id: Option<String> = None;
    for tab in &source_tabs.0 {
        if tab.r#type != "browser" {
            continue;
        }
        let Some(ref payload) = tab.payload else {
            continue;
        };
        let next_payload = match clone(payload) {
            Ok(raw) => match serde_json::from_str::<serde_json::Value>(&raw) {
                Ok(mut payload) if payload.is_object() => {
                    payload.as_object_mut().unwrap().remove("controlled");
                    payload.to_string()
                }
                _ => raw,
            },
            Err(error) => {
                state.removed_tabs.extend(cloned);
                return Err(error);
            }
        };
        let new_tab = state.make_tab("browser", Some(next_payload));
        if source_tabs.1.as_deref() == Some(tab.id.as_str()) {
            cloned_active_id = Some(new_tab.id.clone());
        }
        cloned.push(new_tab);
    }
    if cloned.is_empty() {
        return Ok(0);
    }
    let count = cloned.len();
    if let Some(index) = state.snapshots.iter().position(|(key, _)| key == target) {
        let (_, previous) = state.snapshots.remove(index);
        state.removed_tabs.extend(previous.tabs);
    }
    state.touch_snapshot(
        target,
        PanelSnapshot {
            tabs: cloned,
            visible: source_tabs.2 && cloned_active_id.is_some(),
            activeTabId: cloned_active_id,
            savedAt: saved_at,
            expanded: false,
            workspace_id: None,
        },
    );
    let _ = state.trim_parked_browser_tabs_protected(MAX_PARKED_BROWSER_TABS, Some(target), None, false);
    if active_session_id == Some(target) {
        state.restore_snapshot(target);
    }
    Ok(count)
}

/// Rust counterpart of `usePanelTabs(options)`: returns an initialized state handle.
pub fn use_panel_tabs(can_expand: bool) -> PanelTabsState {
    PanelTabsState {
        can_expand,
        ..Default::default()
    }
}

pub fn should_activate_conversation(is_shell: bool, task_kind: Option<&str>, task_agent_id: Option<&str>, subagent_id: &str) -> bool {
    if is_shell {
        return false;
    }
    match task_kind {
        None => true,
        Some(kind) => kind == "subagent" && task_agent_id == Some(subagent_id),
    }
}

pub fn is_browser_session_controlled(controlled_sessions: &[String], session_id: &str) -> bool {
    controlled_sessions.iter().any(|s| s == session_id)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentToolMetadata {
    pub name: Option<String>,
    pub subagent_type: Option<String>,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub status: Option<String>,
    pub output_lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentPanelMember {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub subagent_type: Option<String>,
    pub model: Option<String>,
    pub thinking_effort: Option<String>,
    pub prompt: Option<String>,
    pub phase: String,
    pub status: String,
    pub output_loading: bool,
    pub output_unavailable: bool,
    pub output_lines: Vec<String>,
}

pub trait PanelTabsHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn active_session_id(&self) -> Option<String> {
        None
    }
    fn active_workspace_id(&self) -> Option<String> {
        None
    }
    fn compaction_turn_text(&self, _turn_id: &str) -> Option<String> {
        None
    }
    fn tool_arg_for_agent(&self, _agent_id: &str) -> Option<(String, Option<String>, Vec<String>)> {
        None
    }
    fn agent_conversation_entry(&self, _session_id: &str, _subagent_id: &str) -> Option<(bool, bool, Option<String>, Option<String>)> {
        None
    }
    fn agent_conversation_turns(&self, _session_id: &str, _subagent_id: &str) -> Vec<serde_json::Value> {
        Vec::new()
    }
    fn agent_running_of(&self, _session_id: &str, _subagent_id: &str) -> bool {
        false
    }
    fn load_older_agent_messages(&mut self, _session_id: &str, _subagent_id: &str) {}
    fn open_side_chat_on(&mut self, _parent_id: &str, _prompt: Option<&str>) -> Option<(String, u64, bool)> {
        None
    }
    fn start_session_and_open_side_chat(&mut self, _workspace_id: &str, _prompt: Option<&str>) -> Option<(String, Option<String>, u64, bool)> {
        None
    }
    fn restore_side_chat_target(&mut self, _session_id: &str, _agent_id: &str, _seq: u64) {}
    fn clone_browser_tab(&mut self, _payload: &str) -> Option<String> {
        None
    }
    fn on_tab_removed(&mut self, _tab: &PanelTab) {}
    fn on_browser_suspended(&mut self, tab: &PanelTab) { self.on_tab_removed(tab); }
}

pub struct PanelTabsExtraController;

impl Default for PanelTabsExtraController {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelTabsExtraController {
    pub fn new() -> Self { Self }

    pub fn next_tab_id(&mut self, state: &mut PanelTabsState) -> String {
        state.id_counter.next_id()
    }

    pub fn tab_title(host: &dyn PanelTabsHost, tab_type: &str, payload: Option<&str>) -> String {
        if let Some(raw) = payload {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
                for key in ["customTitle", "title", "path", "label"] {
                    if let Some(s) = val.get(key).and_then(serde_json::Value::as_str).filter(|s| !s.is_empty()) {
                        return s.to_string();
                    }
                }
            }
        }
        host.translate(&format!("panel.tab.{tab_type}"))
    }

    pub fn add_session_browser_tab(&mut self, state: &mut PanelTabsState, session_id: &str, payload: &str) -> PanelTab {
        let tab = state.make_tab("browser", Some(payload.to_string()));
        if state.displayed_context_key.as_deref() == Some(session_id) {
            state.tabs.push(tab.clone());
            state.activate_tab(&tab.id);
        } else {
            let mut snapshot = state.snapshots.iter().find(|(key, _)| key == session_id).map(|(_, snapshot)| snapshot.clone()).unwrap_or_default();
            snapshot.tabs.push(tab.clone());
            snapshot.activeTabId = Some(tab.id.clone());
            snapshot.visible = true;
            state.touch_snapshot(session_id, snapshot);
        }
        tab
    }

    pub fn compaction_panel_text_of(&self, host: &dyn PanelTabsHost, tabs: &[PanelTab], turn_id: &str) -> Option<String> {
        if let Some(text) = host.compaction_turn_text(turn_id).filter(|t| !t.is_empty()) {
            return Some(text);
        }
        for tab in tabs {
            if tab.r#type != "compaction" {
                continue;
            }
            if let Some(raw) = tab.payload.as_deref() {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
                    if val.get("turnId").and_then(serde_json::Value::as_str) == Some(turn_id) {
                        return val.get("text").and_then(serde_json::Value::as_str).map(str::to_string);
                    }
                }
            }
        }
        None
    }

    pub fn open_compaction_panel(&mut self, state: &mut PanelTabsState, host: &dyn PanelTabsHost, turn_id: &str) {
        let payload = serde_json::json!({
            "turnId": turn_id,
            "text": self.compaction_panel_text_of(host, &state.tabs, turn_id),
        })
        .to_string();
        state.open_tab("compaction", Some(payload));
    }

    pub fn agent_conversation_state_of(&self, host: &dyn PanelTabsHost, session_id: &str, subagent_id: &str) -> Option<(bool, bool, Option<String>, Option<String>)> {
        host.agent_conversation_entry(session_id, subagent_id)
    }

    pub fn agent_tool_metadata(&self, host: &dyn PanelTabsHost, agent_id: &str) -> AgentToolMetadata {
        let Some((arg, status, output_lines)) = host.tool_arg_for_agent(agent_id) else {
            return AgentToolMetadata::default();
        };
        let Ok(input) = serde_json::from_str::<serde_json::Value>(&arg) else {
            return AgentToolMetadata { status, output_lines, ..Default::default() };
        };
        let str_opt = |k: &str| input.get(k).and_then(serde_json::Value::as_str).map(str::to_string);
        AgentToolMetadata {
            name: str_opt("description"),
            subagent_type: str_opt("subagent_type"),
            prompt: str_opt("prompt"),
            model: str_opt("model"),
            thinking: str_opt("thinking"),
            status,
            output_lines,
        }
    }

    pub fn subagent_panel_prompt(loaded: bool, has_more: bool, opener_text: Option<&str>, fallback_prompt: Option<&str>) -> Option<String> {
        if !loaded || has_more {
            return fallback_prompt.map(str::to_string);
        }
        match opener_text {
            Some(t) if !t.is_empty() => Some(t.to_string()),
            _ => fallback_prompt.map(str::to_string),
        }
    }

    pub fn agent_panel_member_of(&self, host: &dyn PanelTabsHost, session_id: &str, subagent_id: &str, shell_task: bool) -> AgentPanelMember {
        if shell_task {
            return AgentPanelMember {
                id: subagent_id.to_string(),
                kind: "bash".to_string(),
                phase: "completed".to_string(),
                status: "completed".to_string(),
                ..Default::default()
            };
        }
        let entry = self.agent_conversation_state_of(host, session_id, subagent_id);
        let (loaded, has_more, last_result, opener_text) = match entry {
            Some((l, h, r, o)) => (l, h, r, o),
            None => (false, false, None, None),
        };
        let running = host.agent_running_of(session_id, subagent_id);
        let meta = self.agent_tool_metadata(host, subagent_id);
        let cancelled = last_result.as_deref() == Some("cancelled");
        let failed = last_result.as_deref() == Some("failed") || meta.status.as_deref() == Some("error");
        let phase = if running {
            "working"
        } else if cancelled {
            "cancelled"
        } else if failed {
            "failed"
        } else if !loaded {
            "queued"
        } else {
            "completed"
        };
        let status = if running || (!loaded && !cancelled && !failed) {
            "running"
        } else if cancelled {
            "cancelled"
        } else if failed {
            "failed"
        } else {
            "completed"
        };
        AgentPanelMember {
            id: subagent_id.to_string(),
            kind: "subagent".to_string(),
            name: meta.name.unwrap_or_else(|| subagent_id.to_string()),
            subagent_type: meta.subagent_type,
            model: meta.model,
            thinking_effort: meta.thinking,
            prompt: Self::subagent_panel_prompt(loaded, has_more, opener_text.as_deref(), meta.prompt.as_deref()),
            phase: phase.to_string(),
            status: status.to_string(),
            output_loading: false,
            output_unavailable: false,
            output_lines: meta.output_lines,
        }
    }

    pub fn agent_panel_turns_of(&self, host: &dyn PanelTabsHost, session_id: &str, subagent_id: &str) -> Vec<serde_json::Value> {
        host.agent_conversation_turns(session_id, subagent_id)
    }

    pub fn load_older_agent_messages(&self, host: &mut dyn PanelTabsHost, session_id: &str, subagent_id: &str) {
        host.load_older_agent_messages(session_id, subagent_id);
    }

    pub fn open_agent_panel(&mut self, state: &mut PanelTabsState, session_id: &str, subagent_id: &str, shell_task: bool) {
        if subagent_id.is_empty() || session_id.is_empty() {
            return;
        }
        let payload = serde_json::json!({
            "sessionId": session_id,
            "subagentId": subagent_id,
            "shellTask": shell_task,
        })
        .to_string();
        state.open_tab("agent", Some(payload));
    }

    pub fn snapshot_btw_for(&mut self, state: &mut PanelTabsState, session_id: &str, agent_id: &str, seq: u64) {
        if state.destroyed_contexts.contains(session_id) { return; }
        let payload = serde_json::json!({ "parentId": session_id, "agentId": agent_id, "seq": seq }).to_string();
        let tab = state.make_tab("btw", Some(payload));
        let mut snapshot = state.snapshots.iter().find(|(key, _)| key == session_id).map(|(_, snapshot)| snapshot.clone()).unwrap_or_default();
        snapshot.tabs.retain(|tab| !(tab.r#type == "btw" && tab.payload.as_deref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .is_some_and(|value| value.get("agentId").and_then(serde_json::Value::as_str) == Some(agent_id))));
        snapshot.activeTabId = Some(tab.id.clone());
        snapshot.visible = true;
        snapshot.tabs.push(tab);
        state.touch_snapshot(session_id, snapshot);
    }

    pub fn open_side_chat_tab(&mut self, state: &mut PanelTabsState, host: &mut dyn PanelTabsHost, prompt: Option<&str>) -> (Option<String>, Option<String>, bool) {
        let active_sid = host.active_session_id();
        let active_ws = host.active_workspace_id();
        if active_sid.is_none() {
            let Some(ws_id) = active_ws else {
                return (None, None, false);
            };
            let Some((created_id, agent_id, seq, sent)) = host.start_session_and_open_side_chat(&ws_id, prompt) else {
                return (None, None, false);
            };
            if let Some(aid) = agent_id.as_deref() {
                if host.active_session_id().as_deref() != Some(created_id.as_str()) {
                    self.snapshot_btw_for(state, &created_id, aid, seq);
                } else {
                    let payload = serde_json::json!({ "parentId": created_id, "agentId": aid, "seq": seq }).to_string();
                    state.open_tab("btw", Some(payload));
                    state.visible = true;
                }
            }
            return (Some(created_id), agent_id, sent);
        }
        let parent = active_sid.unwrap();
        let Some((agent_id, seq, sent)) = host.open_side_chat_on(&parent, prompt) else {
            return (Some(parent), None, false);
        };
        if host.active_session_id().as_deref() != Some(parent.as_str()) {
            self.snapshot_btw_for(state, &parent, &agent_id, seq);
        } else {
            let payload = serde_json::json!({ "parentId": parent, "agentId": agent_id, "seq": seq }).to_string();
            state.open_tab("btw", Some(payload));
            state.visible = true;
        }
        (Some(parent), Some(agent_id), sent)
    }

    pub fn fork_browser_tabs(&mut self, host: &mut dyn PanelTabsHost, state: &mut PanelTabsState, source: &str, target: &str) -> Result<usize, String> {
        let active = host.active_session_id();
        let saved_at = state.snapshots.iter().find(|(key, _)| key == source).map(|(_, snapshot)| snapshot.savedAt).unwrap_or(0);
        let result = fork_panel_browser_tabs(state, source, target, active.as_deref(), saved_at,
            |payload| host.clone_browser_tab(payload).ok_or_else(|| "browser tab clone failed".into()));
        state.drain_removed_tabs(host);
        result
    }

    pub fn hydrate_stored_snapshot(&mut self, state: &mut PanelTabsState, host: &mut dyn PanelTabsHost, session_id: &str, stored: PanelSnapshot) -> PanelSnapshot {
        let mut tabs = Vec::with_capacity(stored.tabs.len());
        let mut active_tab_id = None;
        for tab in stored.tabs {
            if tab.r#type == "btw" {
                if let Some(raw) = tab.payload.as_deref() {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
                        if let (Some(aid), Some(seq)) = (
                            val.get("agentId").and_then(serde_json::Value::as_str),
                            val.get("seq").and_then(serde_json::Value::as_u64),
                        ) {
                            host.restore_side_chat_target(session_id, aid, seq);
                        }
                    }
                }
            }
            let id = self.next_tab_id(state);
            if stored.activeTabId.as_deref() == Some(tab.id.as_str()) {
                active_tab_id = Some(id.clone());
            }
            tabs.push(PanelTab {
                id,
                r#type: tab.r#type,
                payload: tab.payload,
            });
        }
        PanelSnapshot { tabs, activeTabId: active_tab_id, ..stored }
    }

    pub fn with_native_browser_tabs(&self, snapshot: PanelSnapshot, native: &[PanelTab], active_browser_id: Option<&str>) -> PanelSnapshot {
        let bid_of = |tab: &PanelTab| -> Option<String> {
            tab.payload
                .as_deref()
                .and_then(|p| serde_json::from_str::<serde_json::Value>(p).ok())
                .and_then(|v| v.get("browserId").and_then(serde_json::Value::as_str).map(str::to_string))
        };
        let mut native_map: std::collections::HashMap<String, PanelTab> = std::collections::HashMap::new();
        for tab in native {
            if let Some(bid) = bid_of(tab) {
                native_map.insert(bid, tab.clone());
            }
        }
        let prior_active = snapshot.activeTabId.as_deref().and_then(|id| snapshot.tabs.iter().find(|tab| tab.id == id)).cloned();
        let mut used = std::collections::HashSet::new();
        let mut tabs = Vec::new();
        for tab in snapshot.tabs {
            if tab.r#type != "browser" {
                tabs.push(tab);
                continue;
            }
            if let Some(bid) = bid_of(&tab) {
                if let Some(current) = native_map.get(&bid) {
                    if used.insert(bid) {
                        tabs.push(current.clone());
                    }
                }
            }
        }
        for tab in native {
            if let Some(bid) = bid_of(tab) {
                if used.insert(bid) {
                    tabs.push(tab.clone());
                }
            }
        }
        let active_tab_id = prior_active.and_then(|active| {
            if active.r#type == "browser" {
                bid_of(&active).and_then(|id| tabs.iter().find(|tab| tab.r#type == "browser" && bid_of(tab).as_deref() == Some(id.as_str())).map(|tab| tab.id.clone()))
            } else { tabs.iter().find(|tab| tab.id == active.id).map(|tab| tab.id.clone()) }
        }).or_else(|| active_browser_id.and_then(|id| tabs.iter()
            .find(|tab| tab.r#type == "browser" && bid_of(tab).as_deref() == Some(id)).map(|tab| tab.id.clone())));
        PanelSnapshot { tabs, visible: snapshot.visible && active_tab_id.is_some(), activeTabId: active_tab_id, ..snapshot }
    }

    pub fn destroy_context(&mut self, host: &mut dyn PanelTabsHost, state: &mut PanelTabsState, key: &str) {
        state.destroyed_contexts.insert(key.to_string());
        let mut removed = std::collections::HashMap::new();
        if let Some(index) = state.snapshots.iter().position(|(id, _)| id == key) {
            let (_, snapshot) = state.snapshots.remove(index);
            for tab in snapshot.tabs { removed.insert(tab.id.clone(), tab); }
        }
        let current = state.displayed_context_key.clone().or_else(|| host.active_session_id());
        if current.as_deref() == Some(key) {
            for tab in std::mem::take(&mut state.tabs) { removed.insert(tab.id.clone(), tab); }
            state.active_tab_id = None;
            state.visible = false;
            state.expanded = false;
        }
        for tab in removed.into_values() { host.on_tab_removed(&tab); }
        state.drain_removed_tabs(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, kind: &str, payload: Option<&str>) -> PanelTab {
        PanelTab { id: id.to_string(), r#type: kind.to_string(), payload: payload.map(str::to_string) }
    }

    #[core::prelude::v1::test]
    fn computes_preview_and_conversation_widths() {
        assert_eq!(panel_draft_context_key("w1"), "__draft__:w1");
        assert_eq!(preview_area_width(1200.0, 300.0), 900.0);
        assert_eq!(preview_area_width(200.0, 300.0), 0.0);
        let area = 2000.0;
        assert_eq!(preview_max(area), panel_max_width(area, PREVIEW_MIN, PREVIEW_MIN));
        assert_eq!(clamp_preview_width(100.0, area), PREVIEW_MIN);
        assert_eq!(clamp_preview_width(1000.4, area), 1000.0);
        assert_eq!(default_preview_width(area), clamp_preview_width(1000.0, area));
        assert_eq!(conversation_width(area, false, false, 500.0), area);
        assert_eq!(conversation_width(area, true, false, 500.0), area - 500.0);
        assert_eq!(conversation_width(area, true, true, 500.0), area);
        assert_eq!(conversation_width(100.0, true, false, 500.0), 0.0);
        assert_eq!(panel_motion(0), "animate");
        assert_eq!(panel_motion(1), "snap");
    }

    #[core::prelude::v1::test]
    fn tracks_tab_ids_keys_and_browser_buckets() {
        let mut counter = TabIdCounter::default();
        assert_eq!(counter.next_id(), "panel-tab-1");
        assert_eq!(counter.next_id(), "panel-tab-2");
        let tabs = vec![
            tab("t1", "browser", Some("s1:b1")),
            tab("t2", "browser", Some("s2:b2")),
            tab("t3", "file", Some("f1")),
            tab("t4", "browser", None),
        ];
        let in_s1 = session_browser_tabs(&tabs, "s1");
        assert_eq!(in_s1.iter().map(|tab| tab.id.as_str()).collect::<Vec<_>>(), vec!["t1"]);
        assert_eq!(opened_tab_index(&tabs, Some("t2")), 2);
        assert_eq!(opened_tab_index(&tabs, Some("gone")), 4);
        assert_eq!(opened_tab_index(&tabs, None), 4);
        assert_eq!(tab_key(&tabs[0]), None);
        assert_eq!(tab_key(&tabs[2]), Some("file:f1".into()));
        assert_eq!(tab_key(&tabs[3]), None);
    }

    #[core::prelude::v1::test]
    fn moves_tabs_after_targets() {
        let mut tabs = vec![tab("a", "file", None), tab("b", "file", None), tab("c", "file", None)];
        move_tab_after(&mut tabs, "a", "c");
        assert_eq!(tabs.iter().map(|tab| tab.id.as_str()).collect::<Vec<_>>(), vec!["b", "c", "a"]);
        move_tab_after(&mut tabs, "b", "missing");
        assert_eq!(tabs.iter().map(|tab| tab.id.as_str()).collect::<Vec<_>>(), vec!["b", "c", "a"]);
        move_tab_after(&mut tabs, "b", "b");
        assert_eq!(tabs[0].id, "b");
        move_tab_after(&mut tabs, "missing", "a");
    }

    #[core::prelude::v1::test]
    fn restores_snapshots_and_parks_tabs() {
        let snapshot = |saved_at: u64, active: &str| PanelSnapshot {
            tabs: vec![tab("t", "file", None)],
            activeTabId: Some(active.to_string()),
            savedAt: saved_at,
            visible: true,
            ..Default::default()
        };
        let entries = vec![
            ("old".to_string(), snapshot(1, "a"), 100),
            ("new".to_string(), snapshot(5, "b"), 100),
            ("big".to_string(), snapshot(9, "c"), PANEL_SNAPSHOT_MAX_BYTES + 1),
        ];
        let restored = restore_snapshots(&entries);
        let keys: Vec<&str> = restored.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, vec!["new", "old"]);
        assert_eq!(restored[0].1.activeTabId.as_deref(), Some("b"));
        // A newer entry for the same key wins.
        let entries = vec![("k".to_string(), snapshot(1, "a"), 10), ("k".to_string(), snapshot(2, "b"), 10)];
        assert_eq!(restore_snapshots(&entries)[0].1.activeTabId.as_deref(), Some("b"));
        let entries = vec![("k".to_string(), snapshot(2, "b"), 10), ("k".to_string(), snapshot(1, "a"), 10)];
        assert_eq!(restore_snapshots(&entries)[0].1.activeTabId.as_deref(), Some("b"));

        assert!(tabs_to_park(&[], 2).is_empty());
        assert_eq!(tabs_to_park(&["a".into(), "b".into(), "c".into()], 2), vec!["a".to_string()]);
        assert_eq!(normalized_tab_title("  Page  "), Some("Page".to_string()));
        assert_eq!(normalized_tab_title("   "), None);
    }

    #[core::prelude::v1::test]
    fn browser_reclamation_protects_contexts_leases_and_restored_resources() {
        let mut state = PanelTabsState { displayed_context_key: Some("shown".into()), ..Default::default() };
        for (context, controlled) in [("shown", false), ("protected", false), ("leased", true), ("old", false), ("new", false)] {
            let mut payload = serde_json::json!({ "browserId": format!("browser-{context}"), "sessionId": context });
            if controlled { payload["controlled"] = serde_json::json!({ "owner": "automation" }); }
            state.snapshots.push((context.into(), PanelSnapshot { tabs: vec![tab(context, "browser", Some(&payload.to_string()))], visible: true, ..Default::default() }));
        }
        let evicted = state.trim_parked_browser_tabs_protected(1, Some("protected"), Some("new"), true);
        assert_eq!(evicted, vec!["browser-old"]);
        assert!(state.suspended_browsers.contains("browser-old"));
        assert_eq!(state.snapshots.iter().map(|(_, snapshot)| snapshot.tabs.len()).sum::<usize>(), 5);
        assert!(state.restore_snapshot("old"));
        assert!(!state.suspended_browsers.contains("browser-old"));
        assert_eq!(state.tabs[0].id, "old");
        assert!(state.removed_tabs.is_empty());
    }

    #[core::prelude::v1::test]
    fn manages_panel_tabs_lifecycle_cycling_closing_and_snapshots() {
        let mut st = PanelTabsState { can_expand: true, ..Default::default() };
        let t1 = st.create_tab("file", Some("a.rs".into()));
        let t2 = st.create_tab("compaction", Some("turn-1".into()));
        let t3 = st.create_tab("browser", Some("b1".into()));
        assert!(st.activate_tab(&t2.id));
        assert!(st.is_compaction_panel_open("turn-1"));
        assert!(st.cycle_tab(1));
        assert_eq!(st.active_tab_id.as_deref(), Some(t3.id.as_str()));
        assert!(st.cycle_tab(1));
        assert_eq!(st.active_tab_id.as_deref(), Some(t1.id.as_str()));
        assert!(st.cycle_tab(-1));
        assert_eq!(st.active_tab_id.as_deref(), Some(t3.id.as_str()));

        st.toggle_expanded();
        assert!(st.expanded);
        st.leave_chat_view();
        assert!(!st.expanded);
        assert!(st.hide_panel());
        assert!(!st.hide_panel());
        st.show_panel();
        assert!(st.visible);

        st.close_tabs_to_right(&t1.id);
        assert_eq!(st.tabs.len(), 1);
        st.close_all_tabs();
        assert!(st.tabs.is_empty());
        assert!(!st.visible);

        st.snapshots = (0..20).map(|i| {
            let payload = serde_json::json!({ "browserId": format!("b{i}"), "sessionId": format!("s{i}") }).to_string();
            (format!("s{i}"), PanelSnapshot { tabs: vec![tab(&format!("t{i}"), "browser", Some(&payload))], ..Default::default() })
        }).collect();
        let evicted = st.trim_parked_browser_tabs(MAX_PARKED_BROWSER_TABS);
        assert_eq!(evicted, vec!["b0", "b1", "b2", "b3"]);
        assert_eq!(st.parked_browser_tabs.len(), MAX_PARKED_BROWSER_TABS);
        assert!(st.suspended_browsers.is_empty());
        assert_eq!(st.removed_tabs.len(), 4);

        assert!(should_activate_conversation(false, Some("subagent"), Some("a1"), "a1"));
        assert!(!should_activate_conversation(true, Some("subagent"), Some("a1"), "a1"));
        assert!(!should_activate_conversation(false, Some("bash"), None, "a1"));
    }
}
