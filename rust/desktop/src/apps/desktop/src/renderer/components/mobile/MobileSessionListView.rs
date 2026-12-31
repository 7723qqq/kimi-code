//! Port of `apps/desktop/src/renderer/components/mobile/MobileSessionListView.vue` (536 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileSessionListView.vue";
pub const TS_LINES: usize = 536;

pub const TS_FUNCTIONS: &[&str] = &[
    "sessionMatchesQuery",
    "effectiveGrouped",
    "isGroupCollapsed",
    "emptyStateMessageKey",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn mobile_session_list_view_el(rows: Vec<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut list = div().flex().flex_col().gap(px(4.)).p(px(8.));
    for r in rows {
        list = list.child(r);
    }
    list
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub groups: Vec<Value>,
    pub flatSessions: Vec<Value>,
    pub pinnedSessions: Vec<Value>,
    pub pinnedIds: Vec<String>,
    pub pinnedEntries: Vec<Value>,
    pub flatHasMore: bool,
    pub flatLoadingMore: bool,
    pub activeWorkspaceId: Option<String>,
    pub activeId: String,
    pub attentionBySession: Value,
    pub unreadBySession: Value,
    pub fixedWorkspaceId: Option<String>,
    pub showSearch: bool,
    pub showModeSwitch: bool,
    pub compact: bool,
}

pub fn session_matches_query(session: &Value, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let title = session.get("title").and_then(Value::as_str).unwrap_or("");
    let last_prompt = session.get("lastPrompt").and_then(Value::as_str).unwrap_or("");
    let ws_name = session.get("workspaceName").and_then(Value::as_str).unwrap_or("");
    title.to_lowercase().contains(&q)
        || last_prompt.to_lowercase().contains(&q)
        || ws_name.to_lowercase().contains(&q)
}

pub fn effective_grouped(
    fixed_workspace_id: Option<&str>,
    show_mode_switch: bool,
    view_mode: &str,
) -> bool {
    let is_fixed = fixed_workspace_id.map(|id| !id.is_empty()).unwrap_or(false);
    !is_fixed && show_mode_switch && view_mode == "grouped"
}

pub fn is_group_collapsed(collapsed: bool, query: &str) -> bool {
    collapsed && query.trim().is_empty()
}

pub fn empty_state_message_key(query: &str, is_fixed_project: bool, grouped: bool) -> &'static str {
    if !query.trim().is_empty() {
        "mobile.noMatchingSessions"
    } else if grouped {
        "workspace.noWorkspace"
    } else if is_fixed_project {
        "mobile.noSessionsInProject"
    } else {
        "sidebar.noSessions"
    }
}


use crate::packages::app_client::src::stores::sessionList::SESSIONS_EXPAND_BATCH;
use crate::packages::app_core::src::lib::format_zoned_date_time::parse_iso_secs;
use crate::packages::app_core::src::lib::safe_storage::StringStorage;
use crate::packages::app_core::src::lib::storage::{
    load_mobile_switcher_view_mode, save_mobile_switcher_view_mode, SidebarViewMode,
};
use crate::packages::app_i18n::src::i18n::t;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum MobilePinnedListItem {
    Workspace {
        key: String,
        group: Value,
        items: Vec<Value>,
    },
    Session {
        key: String,
        session: Value,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileSessionListEvent {
    Select(String),
    CreateInWorkspace(String),
    MenuProject(String),
    Rename { id: String, title: String },
    Archive(String),
    Delete(String),
    TogglePin(String),
    ToggleUnread(String),
    LoadMore(String),
    EnsureFlatSessions,
    LoadMoreFlatSessions,
}

#[derive(Clone, Debug)]
pub struct MobileSessionListViewState {
    pub props: Props,
    pub locale: Locale,
    pub view_mode: String,
    pub search_query: String,
    pub collapsed_ids: HashSet<String>,
    pub visible_limits: HashMap<String, usize>,
    pub pinned_section_collapsed: bool,
    pub sheet_session: Option<Value>,
    pub sheet_mode: String,
    pub rename_input: String,
    pub events: Vec<MobileSessionListEvent>,
}

impl Default for MobileSessionListViewState {
    fn default() -> Self {
        Self {
            props: Props {
                showSearch: true,
                showModeSwitch: true,
                ..Props::default()
            },
            locale: Locale::En,
            view_mode: "flat".into(),
            search_query: String::new(),
            collapsed_ids: HashSet::new(),
            visible_limits: HashMap::new(),
            pinned_section_collapsed: false,
            sheet_session: None,
            sheet_mode: "menu".into(),
            rename_input: String::new(),
            events: Vec::new(),
        }
    }
}

fn updated_ms(session: &Value) -> i64 {
    session
        .get("updatedAt")
        .and_then(Value::as_str)
        .and_then(parse_iso_secs)
        .unwrap_or(0)
        .saturating_mul(1000)
}

fn workspace_id_of(group: &Value) -> String {
    group
        .get("workspace")
        .and_then(|workspace| workspace.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn group_sessions(group: &Value) -> Vec<Value> {
    group
        .get("sessions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn session_id_of(session: &Value) -> String {
    session
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

impl MobileSessionListViewState {
    pub fn new(storage: &dyn StringStorage, props: Props, locale: Locale) -> Self {
        let view_mode = load_mobile_switcher_view_mode(storage).as_str().to_string();
        let mut state = Self {
            props,
            locale,
            view_mode,
            ..Self::default()
        };
        if state.view_mode == "flat" {
            state.events.push(MobileSessionListEvent::EnsureFlatSessions);
        }
        state
    }

    pub fn normalized_query(&self) -> String {
        self.search_query.trim().to_lowercase()
    }

    pub fn is_fixed_project(&self) -> bool {
        self.props
            .fixedWorkspaceId
            .as_ref()
            .is_some_and(|id| !id.is_empty())
    }

    pub fn fixed_group(&self) -> Option<Value> {
        if !self.is_fixed_project() {
            return None;
        }
        let fixed = self.props.fixedWorkspaceId.as_deref()?;
        self.props
            .groups
            .iter()
            .find(|group| workspace_id_of(group) == fixed)
            .cloned()
    }

    pub fn effective_grouped(&self) -> bool {
        effective_grouped(
            self.props.fixedWorkspaceId.as_deref(),
            self.props.showModeSwitch,
            &self.view_mode,
        )
    }

    pub fn view_options(&self) -> Vec<(&'static str, String)> {
        vec![
            ("flat", t(self.locale, "mobile.viewFlat").to_string()),
            ("grouped", t(self.locale, "mobile.viewGrouped").to_string()),
        ]
    }

    pub fn set_view_mode(&mut self, mode: &str, storage: &mut dyn StringStorage) -> bool {
        if mode != "flat" && mode != "grouped" {
            return false;
        }
        let changed = self.view_mode != mode;
        self.view_mode = mode.to_string();
        save_mobile_switcher_view_mode(
            storage,
            if mode == "grouped" {
                SidebarViewMode::Grouped
            } else {
                SidebarViewMode::Flat
            },
        );
        if mode == "flat" {
            self.events.push(MobileSessionListEvent::EnsureFlatSessions);
        }
        changed
    }

    pub fn matches_query(&self, session: &Value) -> bool {
        session_matches_query(session, &self.search_query)
    }

    pub fn pinned_session_id_set(&self) -> HashSet<String> {
        self.props.pinnedIds.iter().cloned().collect()
    }

    pub fn pinned_workspace_id_set(&self) -> HashSet<String> {
        let mut set = HashSet::new();
        for entry in &self.props.pinnedEntries {
            if entry.get("kind").and_then(Value::as_str) == Some("workspace") {
                if let Some(id) = entry
                    .get("group")
                    .and_then(|group| group.get("workspace"))
                    .and_then(|workspace| workspace.get("id"))
                    .and_then(Value::as_str)
                {
                    set.insert(id.to_string());
                }
            }
        }
        set
    }

    pub fn visible_pinned_items(&self) -> Vec<MobilePinnedListItem> {
        if self.is_fixed_project() {
            return Vec::new();
        }
        let normalized = self.normalized_query();
        let mut out = Vec::new();
        for entry in &self.props.pinnedEntries {
            let key = entry
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if entry.get("kind").and_then(Value::as_str) == Some("workspace") {
                let group = entry.get("group").cloned().unwrap_or(Value::Null);
                let items: Vec<Value> = group_sessions(&group)
                    .into_iter()
                    .filter(|session| self.matches_query(session))
                    .collect();
                if !normalized.is_empty() && items.is_empty() {
                    continue;
                }
                out.push(MobilePinnedListItem::Workspace { key, group, items });
            } else if let Some(session) = entry.get("session").cloned() {
                if !self.matches_query(&session) {
                    continue;
                }
                out.push(MobilePinnedListItem::Session { key, session });
            }
        }
        out
    }

    pub fn has_visible_pinned(&self) -> bool {
        !self.visible_pinned_items().is_empty()
    }

    pub fn flat_rows(&self) -> Vec<Value> {
        let mut rows = if self.is_fixed_project() {
            self.fixed_group()
                .map(|group| group_sessions(&group))
                .unwrap_or_default()
                .into_iter()
                .filter(|session| self.matches_query(session))
                .collect::<Vec<_>>()
        } else {
            let pinned_sessions = self.pinned_session_id_set();
            let pinned_workspaces = self.pinned_workspace_id_set();
            self.props
                .flatSessions
                .iter()
                .filter(|session| {
                    let id = session_id_of(session);
                    let workspace_id = session
                        .get("workspaceId")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    !pinned_sessions.contains(&id)
                        && !pinned_workspaces.contains(workspace_id)
                })
                .filter(|session| self.matches_query(session))
                .cloned()
                .collect::<Vec<_>>()
        };
        rows.sort_by(|a, b| updated_ms(b).cmp(&updated_ms(a)));
        rows
    }

    pub fn sorted_groups(&self) -> Vec<Value> {
        let mut indexed: Vec<(usize, i64, Value)> = self
            .props
            .groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let ms = group_sessions(group)
                    .first()
                    .map(updated_ms)
                    .unwrap_or(0);
                (index, ms, group.clone())
            })
            .collect();
        indexed.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        indexed.into_iter().map(|(_, _, group)| group).collect()
    }

    pub fn filtered_groups(&self) -> Vec<(Value, Vec<Value>)> {
        let pinned_sessions = self.pinned_session_id_set();
        let pinned_workspaces = self.pinned_workspace_id_set();
        let normalized = self.normalized_query();
        let mut out = Vec::new();
        for group in self.sorted_groups() {
            let workspace_id = workspace_id_of(&group);
            if pinned_workspaces.contains(&workspace_id) {
                continue;
            }
            let items: Vec<Value> = group_sessions(&group)
                .into_iter()
                .filter(|session| {
                    !pinned_sessions.contains(&session_id_of(session)) && self.matches_query(session)
                })
                .collect();
            if !normalized.is_empty() && items.is_empty() {
                continue;
            }
            out.push((group, items));
        }
        out
    }

    pub fn is_collapsed(&self, id: &str) -> bool {
        self.collapsed_ids.contains(id) && self.normalized_query().is_empty()
    }

    pub fn toggle_collapse(&mut self, id: &str) -> bool {
        let next = !self.collapsed_ids.contains(id);
        if next {
            self.collapsed_ids.insert(id.to_string());
        } else {
            self.collapsed_ids.remove(id);
        }
        next
    }

    pub fn display_limit_for(&self, group: &Value) -> usize {
        let workspace_id = workspace_id_of(group);
        self.visible_limits
            .get(&workspace_id)
            .copied()
            .unwrap_or_else(|| {
                group
                    .get("initialCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize
            })
    }

    pub fn on_expand(&mut self, group: &Value) -> Option<String> {
        let workspace_id = workspace_id_of(group);
        let next = self.display_limit_for(group) + SESSIONS_EXPAND_BATCH as usize;
        self.visible_limits.insert(workspace_id.clone(), next);
        let count = group_sessions(group).len();
        let has_more = group
            .get("hasMore")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if count < next && has_more {
            self.events
                .push(MobileSessionListEvent::LoadMore(workspace_id.clone()));
            Some(workspace_id)
        } else {
            None
        }
    }

    pub fn on_collapse(&mut self, id: &str) -> bool {
        self.visible_limits.remove(id).is_some()
    }

    pub fn open_session_sheet(&mut self, session: Value) {
        self.rename_input = session
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.sheet_session = Some(session);
        self.sheet_mode = "menu".into();
    }

    pub fn close_session_sheet(&mut self) {
        self.sheet_session = None;
    }

    pub fn sheet_pinned(&self) -> bool {
        self.sheet_session
            .as_ref()
            .map(|session| self.pinned_session_id_set().contains(&session_id_of(session)))
            .unwrap_or(false)
    }

    pub fn toggle_pin_from_sheet(&mut self) -> Option<String> {
        let session = self.sheet_session.as_ref()?;
        let id = session_id_of(session);
        self.events
            .push(MobileSessionListEvent::TogglePin(id.clone()));
        self.close_session_sheet();
        Some(id)
    }

    pub fn sheet_unread(&self) -> bool {
        let Some(session) = self.sheet_session.as_ref() else {
            return false;
        };
        let id = session_id_of(session);
        self.props
            .unreadBySession
            .get(&id)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn toggle_unread_from_sheet(&mut self) -> Option<String> {
        let session = self.sheet_session.as_ref()?;
        let id = session_id_of(session);
        self.events
            .push(MobileSessionListEvent::ToggleUnread(id.clone()));
        self.close_session_sheet();
        Some(id)
    }

    pub fn start_sheet_rename(&mut self) -> bool {
        let Some(session) = self.sheet_session.as_ref() else {
            return false;
        };
        self.rename_input = session
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.sheet_mode = "rename".into();
        true
    }

    pub fn submit_sheet_rename(&mut self) -> Option<String> {
        let session = self.sheet_session.clone()?;
        let title = self.rename_input.trim().to_string();
        if title.is_empty() {
            return None;
        }
        let id = session_id_of(&session);
        self.events.push(MobileSessionListEvent::Rename {
            id,
            title: title.clone(),
        });
        self.close_session_sheet();
        Some(title)
    }

    pub fn archive_from_sheet(&mut self, id: &str) {
        self.events
            .push(MobileSessionListEvent::Archive(id.to_string()));
        self.close_session_sheet();
    }

    pub fn delete_from_sheet(&mut self, id: &str) {
        self.events
            .push(MobileSessionListEvent::Delete(id.to_string()));
        self.close_session_sheet();
    }

    pub fn on_select(&mut self, id: &str) {
        self.events
            .push(MobileSessionListEvent::Select(id.to_string()));
    }

    pub fn on_create_in_workspace(&mut self, workspace_id: &str) {
        self.events
            .push(MobileSessionListEvent::CreateInWorkspace(workspace_id.to_string()));
    }

    pub fn on_menu_project(&mut self, workspace_id: &str) {
        self.events
            .push(MobileSessionListEvent::MenuProject(workspace_id.to_string()));
    }

    pub fn on_load_more_flat_sessions(&mut self) {
        self.events.push(MobileSessionListEvent::LoadMoreFlatSessions);
    }

    pub fn toggle_pinned_section(&mut self) -> bool {
        self.pinned_section_collapsed = !self.pinned_section_collapsed;
        self.pinned_section_collapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn filters_sessions_and_derives_grouped_and_empty_states() {
        let s = json!({ "title": "Fix bug", "lastPrompt": "cargo test", "workspaceName": "kimi" });
        assert!(session_matches_query(&s, ""));
        assert!(session_matches_query(&s, "BUG"));
        assert!(session_matches_query(&s, "cargo"));
        assert!(session_matches_query(&s, "kimi"));
        assert!(!session_matches_query(&s, "missing"));

        assert!(effective_grouped(None, true, "grouped"));
        assert!(!effective_grouped(Some("w1"), true, "grouped"));
        assert!(!effective_grouped(None, false, "grouped"));
        assert!(!effective_grouped(None, true, "flat"));
        assert!(is_group_collapsed(true, "  "));
        assert!(!is_group_collapsed(true, "abc"));
        assert_eq!(empty_state_message_key("x", false, false), "mobile.noMatchingSessions");
        assert_eq!(empty_state_message_key("", false, true), "workspace.noWorkspace");
        assert_eq!(empty_state_message_key("", true, false), "mobile.noSessionsInProject");
        assert_eq!(empty_state_message_key("", false, false), "sidebar.noSessions");
    }
}
