//! Port of `apps/desktop/src/renderer/components/panel/PanelTabBar.vue` (802 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/panel/PanelTabBar.vue";
pub const TS_LINES: usize = 802;

pub const TS_FUNCTIONS: &[&str] = &[
    "awaitsPermission",
    "controlStatus",
    "tabTooltipText",
    "controlLabel",
    "browserLoading",
    "faviconOf",
    "visibleFaviconOf",
    "onFaviconLoad",
    "onFaviconError",
    "onTabKeydown",
    "selectContextAction",
    "onTabAnimationEnd",
    "openSingletonTypes",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tabs: Vec<Value>,
    pub activeTabId: Value,
    pub revealedTabId: Value,
    pub expanded: bool,
    pub visible: bool,
    pub canExpand: bool,
    pub canOpenDiff: bool,
    pub canOpenFiles: bool,
    pub canOpenTerm: bool,
    pub canOpenBrowser: bool,
    pub canForkBrowser: bool,
    pub browserStates: Value,
    pub canOpenBtw: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabKeyAction {
    Move { tab_id: String, to_index: isize },
    OpenContextMenu { tab_id: String },
    Activate { tab_id: String },
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextActionOutcome {
    MoveToBottom { tab_id: String },
    Close { tab_id: String },
    CloseOthers { tab_id: String },
    CloseToRight { tab_id: String },
    CloseAll,
    Ignored,
}

pub fn awaits_permission(tab: &Value, pending_browser_ids: &HashSet<String>) -> bool {
    if tab.get("type").and_then(Value::as_str) != Some("browser") {
        return false;
    }
    tab.get("payload")
        .and_then(|p| p.get("browserId"))
        .and_then(Value::as_str)
        .map(|id| pending_browser_ids.contains(id))
        .unwrap_or(false)
}

pub fn control_status(tab: &Value) -> Option<&str> {
    if tab.get("type").and_then(Value::as_str) != Some("browser") {
        return None;
    }
    tab.get("payload")
        .and_then(|p| p.get("controlled"))
        .and_then(|c| c.get("status"))
        .and_then(Value::as_str)
}

pub fn control_label(tab: &Value, locale: Locale) -> String {
    match control_status(tab) {
        Some("paused") => t(locale, "browser.controlPaused").to_string(),
        Some("unknown") => t(locale, "browser.controlUnknown").to_string(),
        _ => t(locale, "browser.controlledTab").to_string(),
    }
}

pub fn tab_tooltip_text<'a>(tab: &'a Value, pending_browser_ids: &HashSet<String>) -> Option<&'a str> {
    if tab.get("type").and_then(Value::as_str) == Some("browser") {
        return if awaits_permission(tab, pending_browser_ids) {
            None
        } else {
            tab.get("title").and_then(Value::as_str)
        };
    }
    tab.get("presentation")
        .and_then(|p| p.get("title"))
        .and_then(Value::as_str)
        .or_else(|| tab.get("title").and_then(Value::as_str))
}

pub fn browser_loading(tab: &Value) -> bool {
    tab.get("type").and_then(Value::as_str) == Some("browser")
        && tab
            .get("payload")
            .and_then(|p| p.get("loading"))
            .and_then(Value::as_bool)
            == Some(true)
}

pub fn favicon_of(tab: &Value) -> Option<&str> {
    if tab.get("type").and_then(Value::as_str) != Some("browser") {
        return None;
    }
    tab.get("payload")
        .and_then(|p| p.get("favicon"))
        .and_then(Value::as_str)
}

pub fn tab_aria_label(tab: &Value, pending_browser_ids: &HashSet<String>, locale: Locale) -> String {
    let title = tab.get("title").and_then(Value::as_str).unwrap_or("");
    if awaits_permission(tab, pending_browser_ids) {
        format!("{title} — {}", t(locale, "browser.permissionPending"))
    } else {
        tab.get("presentation")
            .and_then(|p| p.get("title"))
            .and_then(Value::as_str)
            .unwrap_or(title)
            .to_string()
    }
}

pub fn has_http_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http:") || lower.starts_with("https:")
}

pub fn can_copy_browser_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("file:")
}

#[derive(Clone, Debug, Default)]
pub struct BrokenFaviconTracker {
    pub broken: HashSet<String>,
    previous: Vec<(String, Option<String>, bool)>,
}

impl BrokenFaviconTracker {
    pub fn sync_tabs(&mut self, tabs: &[Value]) {
        let next: Vec<(String, Option<String>, bool)> = tabs
            .iter()
            .map(|tab| {
                let id = tab.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let fav = favicon_of(tab).map(str::to_string);
                let loading = browser_loading(tab);
                (id, fav, loading)
            })
            .collect();
        let reset: HashSet<&str> = next
            .iter()
            .filter(|(id, fav, loading)| {
                match self.previous.iter().find(|(pid, _, _)| pid == id) {
                    None => true,
                    Some((_, pfav, ploading)) => pfav != fav || (*loading && !*ploading),
                }
            })
            .map(|(id, _, _)| id.as_str())
            .collect();
        let live_ids: HashSet<&str> = next.iter().map(|(id, _, _)| id.as_str()).collect();
        self.broken.retain(|key| {
            live_ids
                .iter()
                .any(|id| key.starts_with(&format!("{id}:")) && !reset.contains(id))
        });
        self.previous = next;
    }

    pub fn visible_favicon<'a>(&self, tab: &'a Value) -> Option<&'a str> {
        let fav = favicon_of(tab)?;
        let id = tab.get("id").and_then(Value::as_str).unwrap_or("");
        if self.broken.contains(&format!("{id}:{fav}")) {
            None
        } else {
            Some(fav)
        }
    }

    pub fn mark_loaded(&mut self, tab_id: &str, src: &str) {
        self.broken.remove(&format!("{tab_id}:{src}"));
    }

    pub fn mark_error(&mut self, tab_id: &str, src: &str) {
        self.broken.insert(format!("{tab_id}:{src}"));
    }
}

pub fn handle_tab_keydown(
    tabs: &[Value],
    index: usize,
    key: &str,
    alt_key: bool,
    shift_key: bool,
    is_composing: bool,
) -> TabKeyAction {
    if is_composing || index >= tabs.len() {
        return TabKeyAction::None;
    }
    let id = tabs[index].get("id").and_then(Value::as_str).unwrap_or("").to_string();
    if alt_key && (key == "ArrowLeft" || key == "ArrowRight") {
        let delta = if key == "ArrowLeft" { -1 } else { 1 };
        return TabKeyAction::Move {
            tab_id: id,
            to_index: index as isize + delta,
        };
    }
    if key == "ContextMenu" || (shift_key && key == "F10") {
        return TabKeyAction::OpenContextMenu { tab_id: id };
    }
    let target = match key {
        "ArrowLeft" => index.saturating_sub(1),
        "ArrowRight" => (index + 1).min(tabs.len() - 1),
        "Home" => 0,
        "End" => tabs.len() - 1,
        _ => return TabKeyAction::None,
    };
    if target == index {
        return TabKeyAction::None;
    }
    let next_id = tabs[target].get("id").and_then(Value::as_str).unwrap_or("").to_string();
    TabKeyAction::Activate { tab_id: next_id }
}

pub fn select_context_action(
    tabs: &[Value],
    action: &str,
    id: &str,
    movable_terminal: bool,
) -> ContextActionOutcome {
    if !tabs.iter().any(|t| t.get("id").and_then(Value::as_str) == Some(id)) {
        return ContextActionOutcome::Ignored;
    }
    match action {
        "move" if movable_terminal => ContextActionOutcome::MoveToBottom { tab_id: id.to_string() },
        "close" => ContextActionOutcome::Close { tab_id: id.to_string() },
        "close-others" => ContextActionOutcome::CloseOthers { tab_id: id.to_string() },
        "close-to-right" => ContextActionOutcome::CloseToRight { tab_id: id.to_string() },
        "close-all" => ContextActionOutcome::CloseAll,
        _ => ContextActionOutcome::Ignored,
    }
}

pub fn next_add_menu_index(current: Option<usize>, len: usize, down: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let idx = current.map(|i| i as isize).unwrap_or(-1);
    let next = if down {
        (idx + 1).rem_euclid(len as isize)
    } else {
        (idx - 1 + len as isize).rem_euclid(len as isize)
    };
    Some(next as usize)
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelTabBarEvent {
    Activate(String),
    Move { id: String, index: isize },
    MoveToBottom { id: String, index: usize },
    Close(String),
    Add(String),
    BrowserTabAction { tab_id: String, action: String },
    CloseOthers(String),
    CloseToRight(String),
    CloseAll,
    ToggleExpanded,
    Hide,
}

#[derive(Clone, Debug)]
pub struct PanelTabBarState {
    pub props: Props,
    pub locale: Locale,
    pub pending_browser_ids: HashSet<String>,
    pub broken_favicons: BrokenFaviconTracker,
    pub entering_tab_ids: HashSet<String>,
    pub context_menu: Option<(String, f64, f64, bool)>,
    pub add_menu_open: bool,
    pub add_menu_listeners: bool,
    pub browser_context_tab_id: Option<String>,
    pub browser_context_open: bool,
    pub events: Vec<PanelTabBarEvent>,
}

impl Default for PanelTabBarState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            pending_browser_ids: HashSet::new(),
            broken_favicons: BrokenFaviconTracker::default(),
            entering_tab_ids: HashSet::new(),
            context_menu: None,
            add_menu_open: false,
            add_menu_listeners: false,
            browser_context_tab_id: None,
            browser_context_open: false,
            events: Vec::new(),
        }
    }
}

impl PanelTabBarState {
    pub fn awaits_permission(&self, tab: &Value) -> bool {
        awaits_permission(tab, &self.pending_browser_ids)
    }

    pub fn control_label(&self, tab: &Value) -> String {
        control_label(tab, self.locale)
    }

    pub fn tab_tooltip_text<'a>(&self, tab: &'a Value) -> Option<&'a str> {
        tab_tooltip_text(tab, &self.pending_browser_ids)
    }

    pub fn favicon_of<'a>(&self, tab: &'a Value) -> Option<&'a str> {
        favicon_of(tab)
    }

    pub fn visible_favicon<'a>(&self, tab: &'a Value) -> Option<&'a str> {
        self.broken_favicons.visible_favicon(tab)
    }

    pub fn sync_tabs(&mut self) {
        let tabs = self.props.tabs.clone();
        self.broken_favicons.sync_tabs(&tabs);
    }

    pub fn on_favicon_load(&mut self, tab_id: &str, src: &str) {
        self.broken_favicons.mark_loaded(tab_id, src);
    }

    pub fn on_favicon_error(&mut self, tab_id: &str, src: &str) {
        self.broken_favicons.mark_error(tab_id, src);
    }

    pub fn on_tab_keydown(&mut self, index: usize, key: &str, alt_key: bool, shift_key: bool, is_composing: bool) -> TabKeyAction {
        let action = handle_tab_keydown(&self.props.tabs, index, key, alt_key, shift_key, is_composing);
        match &action {
            TabKeyAction::Move { tab_id, to_index } => {
                self.events.push(PanelTabBarEvent::Move {
                    id: tab_id.clone(),
                    index: *to_index,
                });
            }
            TabKeyAction::OpenContextMenu { tab_id } => {
                self.events.push(PanelTabBarEvent::Activate(tab_id.clone()));
            }
            TabKeyAction::Activate { tab_id } => {
                self.events
                    .push(PanelTabBarEvent::Activate(tab_id.clone()));
            }
            TabKeyAction::None => {}
        }
        action
    }

    pub fn on_revealed_tab(&mut self, tab_id: &str) -> bool {
        self.entering_tab_ids.insert(tab_id.to_string())
    }

    pub fn on_tab_animation_end(&mut self, tab_id: &str) -> bool {
        if !self.entering_tab_ids.contains(tab_id) {
            return false;
        }
        self.entering_tab_ids.remove(tab_id);
        true
    }

    pub fn select_context_action(&mut self, action: &str, id: &str, movable_terminal: bool) -> ContextActionOutcome {
        let outcome = select_context_action(&self.props.tabs, action, id, movable_terminal);
        match &outcome {
            ContextActionOutcome::MoveToBottom { tab_id } => {
                self.events
                    .push(PanelTabBarEvent::MoveToBottom { id: tab_id.clone(), index: 0 });
            }
            ContextActionOutcome::Close { tab_id } => {
                self.events.push(PanelTabBarEvent::Close(tab_id.clone()));
            }
            ContextActionOutcome::CloseOthers { tab_id } => {
                self.events.push(PanelTabBarEvent::CloseOthers(tab_id.clone()));
            }
            ContextActionOutcome::CloseToRight { tab_id } => {
                self.events
                    .push(PanelTabBarEvent::CloseToRight(tab_id.clone()));
            }
            ContextActionOutcome::CloseAll => {
                self.events.push(PanelTabBarEvent::CloseAll);
            }
            ContextActionOutcome::Ignored => {}
        }
        outcome
    }

    pub fn open_context_menu(&mut self, tab: &Value, x: f64, y: f64, keyboard: bool) {
        let id = tab.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if tab.get("type").and_then(Value::as_str) == Some("browser") {
            self.close_add_menu(false);
            self.browser_context_tab_id = Some(id);
            self.browser_context_open = true;
            self.context_menu = Some((String::new(), x.max(0.0), y.max(0.0), keyboard));
            return;
        }
        self.close_add_menu(false);
        self.context_menu = Some((id, x, y, keyboard));
    }

    pub fn close_context_menu(&mut self) -> bool {
        let had = self.context_menu.is_some() || self.browser_context_open;
        self.context_menu = None;
        self.browser_context_open = false;
        self.browser_context_tab_id = None;
        had
    }

    pub fn on_tabs_changed(&mut self) {
        self.close_context_menu();
    }

    pub fn open_add_menu(&mut self) -> bool {
        self.close_context_menu();
        if self.add_menu_open {
            return false;
        }
        self.add_menu_open = true;
        self.add_menu_listeners = true;
        true
    }

    pub fn close_add_menu(&mut self, _refocus: bool) -> bool {
        let was_open = self.add_menu_open;
        self.add_menu_open = false;
        self.add_menu_listeners = false;
        was_open
    }

    pub fn pick_add(&mut self, kind: &str) -> bool {
        self.close_add_menu(true);
        self.events.push(PanelTabBarEvent::Add(kind.to_string()));
        true
    }

    pub fn on_close_tab(&mut self, id: &str) {
        self.events.push(PanelTabBarEvent::Close(id.to_string()));
    }

    pub fn on_hide(&mut self) {
        self.events.push(PanelTabBarEvent::Hide);
    }

    pub fn toggle_expanded(&mut self) {
        self.events.push(PanelTabBarEvent::ToggleExpanded);
    }

    pub fn on_doc_mousedown(&mut self, inside_menu: bool, inside_button: bool) -> bool {
        if inside_menu || inside_button {
            return false;
        }
        self.close_add_menu(false)
    }

    pub fn on_doc_keydown(&mut self, key: &str) -> bool {
        if key != "Escape" {
            return false;
        }
        self.close_add_menu(true)
    }

    pub fn on_menu_keydown(&mut self, current: Option<usize>, len: usize, down: bool) -> Option<usize> {
        next_add_menu_index(current, len, down)
    }

    pub fn on_visible_change(&mut self, visible: bool) {
        if !visible {
            self.close_add_menu(false);
            self.close_context_menu();
        }
    }

    pub fn on_active_tab_change(&mut self) {
        self.close_add_menu(false);
        self.close_context_menu();
    }

    pub fn on_unmounted(&mut self) {
        self.add_menu_listeners = false;
        self.close_context_menu();
    }

    pub fn open_singleton_types(&self) -> HashSet<String> {
        let mut set = HashSet::new();
        for tab in &self.props.tabs {
            let kind = tab.get("type").and_then(Value::as_str).unwrap_or("");
            let singleton = matches!(kind, "files" | "changes" | "browser" | "terminal" | "diff" | "panel")
                && tab
                    .get("policy")
                    .and_then(Value::as_str)
                    .map(|policy| policy == "singleton")
                    .unwrap_or(false);
            if singleton {
                set.insert(kind.to_string());
            }
        }
        set
    }
}

pub fn panel_tab_bar_el(state: &PanelTabBarState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if !state.props.visible {
        return div().into_any_element();
    }
    let th = crate::packages::app_ui::src::theme::theme();
    let active_id = state.props.activeTabId.as_str();
    div()
        .h(px(36.0))
        .px(px(8.0))
        .border_b_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .items_center()
        .gap(px(4.0))
        .children(state.props.tabs.iter().map(|tab| {
            let id = tab.get("id").and_then(Value::as_str).unwrap_or("");
            let active = active_id == Some(id);
            let title = tab.get("title").and_then(Value::as_str).unwrap_or(id);
            div()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(if active { th.panel_tab_selected } else { th.bg })
                .text_xs()
                .text_color(if active { th.text_strong } else { th.muted })
                .child(title.to_string())
        }))
        .into_any_element()
}

/// `visibleFaviconOf(tab)`: returns the favicon URL unless marked broken for this tab.
pub fn visible_favicon_of(tracker: &BrokenFaviconTracker, tab: &Value) -> Option<String> {
    tracker.visible_favicon(tab).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_broken_favicons_and_resets_on_reload() {
        let mut tracker = BrokenFaviconTracker::default();
        let tab = json!({ "id": "t1", "type": "browser", "title": "Docs", "payload": { "browserId": "b1", "favicon": "https://a/f.ico", "loading": false } });
        tracker.sync_tabs(&[tab.clone()]);
        assert_eq!(tracker.visible_favicon(&tab), Some("https://a/f.ico"));
        tracker.mark_error("t1", "https://a/f.ico");
        assert_eq!(tracker.visible_favicon(&tab), None);
        let reloading = json!({ "id": "t1", "type": "browser", "title": "Docs", "payload": { "browserId": "b1", "favicon": "https://a/f.ico", "loading": true } });
        tracker.sync_tabs(&[reloading.clone()]);
        assert_eq!(tracker.visible_favicon(&reloading), Some("https://a/f.ico"));
    }

    #[core::prelude::v1::test]
    fn handles_tab_keyboard_navigation_and_context_actions() {
        let tabs = vec![
            json!({ "id": "a", "type": "files", "title": "Files" }),
            json!({ "id": "b", "type": "browser", "title": "Web", "payload": { "browserId": "b1", "controlled": { "status": "paused" } } }),
            json!({ "id": "c", "type": "term", "title": "Term" }),
        ];
        let mut pending = HashSet::new();
        pending.insert("b1".to_string());
        assert!(awaits_permission(&tabs[1], &pending));
        assert_eq!(tab_tooltip_text(&tabs[1], &pending), None);
        assert_eq!(control_status(&tabs[1]), Some("paused"));

        assert_eq!(handle_tab_keydown(&tabs, 1, "ArrowLeft", false, false, false), TabKeyAction::Activate { tab_id: "a".into() });
        assert_eq!(handle_tab_keydown(&tabs, 0, "ArrowLeft", false, false, false), TabKeyAction::None);
        assert_eq!(handle_tab_keydown(&tabs, 1, "ArrowRight", true, false, false), TabKeyAction::Move { tab_id: "b".into(), to_index: 2 });
        assert_eq!(handle_tab_keydown(&tabs, 1, "F10", false, true, false), TabKeyAction::OpenContextMenu { tab_id: "b".into() });
        assert_eq!(handle_tab_keydown(&tabs, 1, "Home", false, false, true), TabKeyAction::None);

        assert_eq!(select_context_action(&tabs, "close-others", "a", false), ContextActionOutcome::CloseOthers { tab_id: "a".into() });
        assert_eq!(select_context_action(&tabs, "move", "c", true), ContextActionOutcome::MoveToBottom { tab_id: "c".into() });
        assert_eq!(select_context_action(&tabs, "move", "c", false), ContextActionOutcome::Ignored);
        assert_eq!(select_context_action(&tabs, "close", "missing", false), ContextActionOutcome::Ignored);
        assert_eq!(next_add_menu_index(None, 3, true), Some(0));
        assert_eq!(next_add_menu_index(Some(0), 3, false), Some(2));
        assert!(has_http_url("https://example.com"));
        assert!(can_copy_browser_url("file:///tmp/a.html"));
        assert!(!can_copy_browser_url("javascript:alert(1)"));
    }
}

pub fn icon_of(tab_type: &str) -> &'static str {
    match tab_type {
        "diff" => "diff",
        "files" => "folder-closed",
        "term" => "terminal",
        "browser" => "browser",
        "btw" => "side-chat",
        _ => "file",
    }
}

pub fn is_movable_terminal(tab: &Value, has_panel_tab: impl Fn(&str) -> bool) -> bool {
    if tab.get("type").and_then(Value::as_str) != Some("term") {
        return false;
    }
    let Some(pty_id) = tab
        .get("payload")
        .and_then(|p| p.get("ptyId"))
        .and_then(Value::as_str)
    else {
        return false;
    };
    has_panel_tab(pty_id)
}

pub fn activate_from_click(state: &mut PanelTabBarState, consumed_drag_click: bool, id: &str) -> bool {
    if consumed_drag_click {
        return false;
    }
    state.events.push(PanelTabBarEvent::Activate(id.to_string()));
    true
}

pub fn set_tab_ref(refs: &mut std::collections::HashMap<String, usize>, id: &str, handle: Option<usize>) {
    match handle {
        Some(h) => {
            refs.insert(id.to_string(), h);
        }
        None => {
            refs.remove(id);
        }
    }
}

pub fn open_browser_tab_menu(
    state: &mut PanelTabBarState,
    tab: &Value,
    x: f64,
    y: f64,
    overlay_available: bool,
) -> bool {
    if tab.get("type").and_then(Value::as_str) != Some("browser") || !overlay_available {
        return false;
    }
    state.close_add_menu(false);
    state.open_context_menu(tab, x.max(0.0), y.max(0.0), false);
    true
}

pub fn on_tab_context_menu(
    state: &mut PanelTabBarState,
    tab: &Value,
    client_x: f64,
    client_y: f64,
    overlay_available: bool,
) -> bool {
    open_browser_tab_menu(state, tab, client_x, client_y, overlay_available)
}

pub fn open_add_menu_from_keyboard(state: &mut PanelTabBarState) -> bool {
    state.open_add_menu()
}

pub fn toggle_add_menu(state: &mut PanelTabBarState) -> bool {
    if state.add_menu_open {
        state.close_add_menu(false);
        false
    } else {
        state.open_add_menu()
    }
}

pub fn on_menu_focus_leave(
    state: &mut PanelTabBarState,
    overlay_available: bool,
    related_in_menu: bool,
    related_in_button: bool,
) -> bool {
    if overlay_available || related_in_menu || related_in_button {
        return false;
    }
    state.close_add_menu(false)
}
