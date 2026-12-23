//! Port of `packages/app-client/src/composables/usePanelTabs.ts`.
//!
//! The TS composable owns Vue refs for the side panel (tabs, width, drag
//! state, persistence). Rust keeps the pure layout math and small helpers:
//! preview width clamping, conversation width, tab ids/keys, browser-tab
//! bucketing and tab-restore ordering.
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
pub const PREVIEW_MIN: f64 = 320.0;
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

/// `tabKey`: only tabs that carry a payload get a key.
pub fn tab_key(tab: &PanelTab) -> Option<String> {
    tab.payload.as_ref().map(|payload| format!("{}:{payload}", tab.r#type))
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
        .filter(|tab| tab.payload.as_deref().map(|payload| payload.starts_with(session_id)).unwrap_or(false))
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
        assert_eq!(tab_key(&tabs[0]), Some("browser:s1:b1".to_string()));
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
}
