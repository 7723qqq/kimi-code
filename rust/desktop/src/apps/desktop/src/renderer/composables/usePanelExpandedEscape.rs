//! Port of `apps/desktop/src/renderer/composables/usePanelExpandedEscape.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/usePanelExpandedEscape.ts";
pub const TS_LINES: usize = 76;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EscapeKeyEvent {
    pub key: String,
    pub ctrl_key: bool,
    pub meta_key: bool,
    pub alt_key: bool,
    pub shift_key: bool,
    pub repeat: bool,
    pub is_ime: bool,
    pub default_prevented: bool,
    pub target: Option<u64>,
    pub active_element: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EscapeEventOutcome {
    pub prevent_default: bool,
    pub stop_immediate_propagation: bool,
    pub toggled_expanded: bool,
    pub cleared_table_selection: bool,
}

pub trait PanelExpandedEscapeDom {
    fn is_mobile(&self) -> bool;
    fn any_overlay_open(&self) -> bool;
    fn composer_popup_open(&self) -> bool;
    fn panel_visible(&self) -> bool;
    fn panel_expanded(&self) -> bool;
    fn active_tab_type(&self) -> Option<String>;
    fn toggle_expanded(&mut self);
    fn open_dialog_count(&self) -> usize;
    fn open_browser_overlay_dialog_count(&self) -> usize;
    fn any_menu_open(&self) -> bool;
    fn node_is_editable(&self, node: Option<u64>) -> bool;
    fn node_is_terminal(&self, node: Option<u64>) -> bool;
    fn node_has_nested_escape_owner(&self, node: Option<u64>) -> bool;
    fn clear_selected_table_at(&mut self, node: Option<u64>) -> bool;
    fn add_keydown_listener(&mut self, listener_id: u64);
    fn remove_keydown_listener(&mut self, listener_id: u64);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopPanelExpandedEscapeDom {
    pub is_mobile: bool,
    pub any_overlay_open: bool,
    pub composer_popup_open: bool,
    pub panel_visible: bool,
    pub panel_expanded: bool,
    pub active_tab_type: Option<String>,
    pub open_dialog_count: usize,
    pub open_browser_overlay_dialog_count: usize,
    pub any_menu_open: bool,
    pub listeners: Vec<u64>,
    pub cleared_table_at: Option<Option<u64>>,
}

impl PanelExpandedEscapeDom for DesktopPanelExpandedEscapeDom {
    fn is_mobile(&self) -> bool { self.is_mobile }
    fn any_overlay_open(&self) -> bool { self.any_overlay_open }
    fn composer_popup_open(&self) -> bool { self.composer_popup_open }
    fn panel_visible(&self) -> bool { self.panel_visible }
    fn panel_expanded(&self) -> bool { self.panel_expanded }
    fn active_tab_type(&self) -> Option<String> { self.active_tab_type.clone() }
    fn toggle_expanded(&mut self) { self.panel_expanded = !self.panel_expanded; }
    fn open_dialog_count(&self) -> usize { self.open_dialog_count }
    fn open_browser_overlay_dialog_count(&self) -> usize { self.open_browser_overlay_dialog_count }
    fn any_menu_open(&self) -> bool { self.any_menu_open }
    fn node_is_editable(&self, _node: Option<u64>) -> bool { false }
    fn node_is_terminal(&self, _node: Option<u64>) -> bool { false }
    fn node_has_nested_escape_owner(&self, _node: Option<u64>) -> bool { false }
    fn clear_selected_table_at(&mut self, node: Option<u64>) -> bool {
        self.cleared_table_at = Some(node);
        node.is_some()
    }
    fn add_keydown_listener(&mut self, listener_id: u64) {
        if !self.listeners.contains(&listener_id) {
            self.listeners.push(listener_id);
        }
    }
    fn remove_keydown_listener(&mut self, listener_id: u64) {
        self.listeners.retain(|id| *id != listener_id);
    }
}

pub struct PanelExpandedEscapeRegistration {
    pub listener_id: u64,
}

impl PanelExpandedEscapeRegistration {
    pub fn dispose(self, dom: &mut impl PanelExpandedEscapeDom) {
        dom.remove_keydown_listener(self.listener_id);
    }
}

pub fn handle_panel_expanded_escape(
    dom: &mut impl PanelExpandedEscapeDom,
    event: &EscapeKeyEvent,
) -> EscapeEventOutcome {
    let none = EscapeEventOutcome { prevent_default: false, stop_immediate_propagation: false, toggled_expanded: false, cleared_table_selection: false };
    if dom.is_mobile() || !dom.panel_visible() || !dom.panel_expanded() {
        return none;
    }
    if event.key != "Escape" || event.ctrl_key || event.meta_key || event.alt_key || event.shift_key {
        return none;
    }
    if event.repeat || event.is_ime || event.default_prevented {
        return none;
    }
    if dom.open_dialog_count() > 0 || dom.open_browser_overlay_dialog_count() > 0 {
        return none;
    }
    if dom.any_overlay_open() || dom.any_menu_open() || dom.composer_popup_open() {
        return none;
    }
    if dom.active_tab_type().as_deref() == Some("btw") {
        return none;
    }
    if dom.node_is_editable(event.target) || dom.node_is_editable(event.active_element) {
        return none;
    }
    if dom.node_is_terminal(event.target) || dom.node_is_terminal(event.active_element) {
        return none;
    }
    if dom.node_has_nested_escape_owner(event.target) || dom.node_has_nested_escape_owner(event.active_element) {
        return none;
    }
    let cleared = dom.clear_selected_table_at(event.target) || dom.clear_selected_table_at(event.active_element);
    let toggled = if !cleared {
        dom.toggle_expanded();
        true
    } else {
        false
    };
    EscapeEventOutcome { prevent_default: true, stop_immediate_propagation: true, toggled_expanded: toggled, cleared_table_selection: cleared }
}

pub fn register_panel_expanded_escape(
    dom: &mut impl PanelExpandedEscapeDom,
    listener_id: u64,
) -> PanelExpandedEscapeRegistration {
    dom.add_keydown_listener(listener_id);
    PanelExpandedEscapeRegistration { listener_id }
}

pub fn is_editable_node(dom: &impl PanelExpandedEscapeDom, node: Option<u64>) -> bool {
    dom.node_is_editable(node)
}

pub fn is_terminal_node(dom: &impl PanelExpandedEscapeDom, node: Option<u64>) -> bool {
    dom.node_is_terminal(node)
}

pub fn has_nested_escape_owner(dom: &impl PanelExpandedEscapeDom, node: Option<u64>) -> bool {
    dom.node_has_nested_escape_owner(node)
}

pub fn on_keydown(
    dom: &mut impl PanelExpandedEscapeDom,
    event: &EscapeKeyEvent,
) -> EscapeEventOutcome {
    handle_panel_expanded_escape(dom, event)
}

pub fn use_panel_expanded_escape(
    dom: &mut impl PanelExpandedEscapeDom,
    listener_id: u64,
) -> PanelExpandedEscapeRegistration {
    register_panel_expanded_escape(dom, listener_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dom {
        mobile: bool,
        visible: bool,
        expanded: bool,
        tab: Option<String>,
        overlays: usize,
        editable: Vec<u64>,
        terminal: Vec<u64>,
        nested: Vec<u64>,
        clearable: Vec<u64>,
        listeners: Vec<u64>,
        toggles: usize,
    }
    impl PanelExpandedEscapeDom for Dom {
        fn is_mobile(&self) -> bool { self.mobile }
        fn any_overlay_open(&self) -> bool { false }
        fn composer_popup_open(&self) -> bool { false }
        fn panel_visible(&self) -> bool { self.visible }
        fn panel_expanded(&self) -> bool { self.expanded }
        fn active_tab_type(&self) -> Option<String> { self.tab.clone() }
        fn toggle_expanded(&mut self) { self.toggles += 1; }
        fn open_dialog_count(&self) -> usize { self.overlays }
        fn open_browser_overlay_dialog_count(&self) -> usize { 0 }
        fn any_menu_open(&self) -> bool { false }
        fn node_is_editable(&self, node: Option<u64>) -> bool { node.map(|n| self.editable.contains(&n)).unwrap_or(false) }
        fn node_is_terminal(&self, node: Option<u64>) -> bool { node.map(|n| self.terminal.contains(&n)).unwrap_or(false) }
        fn node_has_nested_escape_owner(&self, node: Option<u64>) -> bool { node.map(|n| self.nested.contains(&n)).unwrap_or(false) }
        fn clear_selected_table_at(&mut self, node: Option<u64>) -> bool { node.map(|n| self.clearable.contains(&n)).unwrap_or(false) }
        fn add_keydown_listener(&mut self, id: u64) { self.listeners.push(id); }
        fn remove_keydown_listener(&mut self, id: u64) { self.listeners.retain(|l| *l != id); }
    }
    fn event() -> EscapeKeyEvent { EscapeKeyEvent { key: "Escape".into(), target: Some(1), active_element: Some(2), ..Default::default() } }
    fn dom() -> Dom {
        Dom { mobile: false, visible: true, expanded: true, tab: Some("files".into()), overlays: 0, editable: vec![9], terminal: vec![8], nested: vec![7], clearable: vec![6], listeners: vec![], toggles: 0 }
    }

    #[core::prelude::v1::test]
    fn toggles_clears_and_respects_guards() {
        let mut d = dom();
        let out = handle_panel_expanded_escape(&mut d, &event());
        assert!(out.prevent_default && out.toggled_expanded);
        assert_eq!(d.toggles, 1);
        let mut blocked = event();
        blocked.key = "Enter".into();
        assert!(!handle_panel_expanded_escape(&mut d, &blocked).prevent_default);
        blocked = event();
        blocked.target = Some(9);
        assert!(!handle_panel_expanded_escape(&mut d, &blocked).prevent_default);
        blocked.target = Some(6);
        let out = handle_panel_expanded_escape(&mut d, &blocked);
        assert!(out.cleared_table_selection);
        assert!(!out.toggled_expanded);
        d.overlays = 1;
        assert!(!handle_panel_expanded_escape(&mut d, &event()).prevent_default);
        let mut d2 = dom();
        d2.tab = Some("btw".into());
        assert!(!handle_panel_expanded_escape(&mut d2, &event()).prevent_default);
        let mut d3 = dom();
        let reg = register_panel_expanded_escape(&mut d3, 5);
        assert_eq!(d3.listeners, vec![5]);
        reg.dispose(&mut d3);
        assert!(d3.listeners.is_empty());
    }
}