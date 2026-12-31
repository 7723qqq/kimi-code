//! Port of `apps/desktop/src/renderer/lib/panelTabContextMenu.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/panelTabContextMenu.ts";
pub const TS_LINES: usize = 82;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelTabContextItem {
    pub id: String,
    pub icon: String,
    pub label: String,
    pub disabled: bool,
}

pub fn panel_tab_context_items(
    t: &impl Fn(&str) -> String,
    index: i64,
    count: i64,
    move_to: Option<&str>,
) -> Vec<PanelTabContextItem> {
    let mut items = vec![
        PanelTabContextItem { id: "close".into(), icon: "close".into(), label: t("panel.closeTab"), disabled: false },
        PanelTabContextItem { id: "close-others".into(), icon: "tab-close-others".into(), label: t("panel.closeOthers"), disabled: count <= 1 },
        PanelTabContextItem { id: "close-to-right".into(), icon: "tab-close-right".into(), label: t("panel.closeToRight"), disabled: index < 0 || index == count - 1 },
        PanelTabContextItem { id: "close-all".into(), icon: "tabs-close-all".into(), label: t("panel.closeAll"), disabled: false },
    ];
    if move_to == Some("right") {
        items.push(PanelTabContextItem { id: "move".into(), icon: "arrow-right".into(), label: t("terminal.moveToRightPanel"), disabled: false });
    }
    if move_to == Some("bottom") {
        items.push(PanelTabContextItem { id: "move".into(), icon: "arrow-down".into(), label: t("terminal.moveToBottomPanel"), disabled: false });
    }
    items
}

pub fn panel_tab_close_action(action: &str) -> Option<String> {
    match action {
        "close" => Some("close".into()),
        "close-others" => Some("others".into()),
        "close-to-right" => Some("right".into()),
        "close-all" => Some("all".into()),
        _ => None,
    }
}


#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelTabContextMenuState {
    pub menu_id: String,
    pub tab_id: Option<String>,
    pub open: bool,
}

impl PanelTabContextMenuState {
    pub fn new(id: &str) -> Self {
        Self { menu_id: id.to_string(), tab_id: None, open: false }
    }

    pub fn items(&self, build: impl FnOnce(Option<&str>) -> Vec<PanelTabContextItem>) -> Vec<PanelTabContextItem> {
        build(self.tab_id.as_deref())
    }

    pub fn select(&self, action: &str) -> Option<(String, String)> {
        let tab_id = self.tab_id.clone()?;
        Some((action.to_string(), tab_id))
    }

    pub fn show(&mut self, tab_id: &str, _x: f64, _y: f64, _keyboard: bool, overlay_available: bool) -> bool {
        self.tab_id = Some(tab_id.to_string());
        self.open = true;
        overlay_available
    }

    pub fn close(&mut self) -> bool {
        let was = self.open || self.tab_id.is_some();
        self.open = false;
        was
    }
}

pub fn use_panel_tab_context_menu(id: &str) -> PanelTabContextMenuState {
    PanelTabContextMenuState::new(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_items_and_maps_actions() {
        let t = |k: &str| k.to_string();
        let items = panel_tab_context_items(&t, 0, 2, Some("right"));
        assert_eq!(items.len(), 5);
        assert!(!items[1].disabled);
        assert!(!items[2].disabled);
        assert_eq!(items[4].label, "terminal.moveToRightPanel");
        let items = panel_tab_context_items(&t, 0, 1, Some("bottom"));
        assert!(items[1].disabled);
        assert!(items[2].disabled);
        assert_eq!(panel_tab_close_action("close-others").as_deref(), Some("others"));
        assert_eq!(panel_tab_close_action("move"), None);
    }
}