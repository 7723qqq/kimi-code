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