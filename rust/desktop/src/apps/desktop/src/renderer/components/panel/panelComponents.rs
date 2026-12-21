//! Port of `apps/desktop/src/renderer/components/panel/panelComponents.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/panel/panelComponents.ts";
pub const TS_LINES: usize = 25;

pub fn panel_component(tab_type: &str) -> Option<&'static str> {
    match tab_type {
        "file" => Some("FilePreviewPanel"),
        "files" => Some("FilesPanel"),
        "diff" => Some("DiffView"),
        "turn-diff" => Some("TurnDiffPanel"),
        "compaction" => Some("CompactionPanel"),
        "agent" => Some("AgentPanel"),
        "btw" => Some("SideChatPanel"),
        "inspector" => Some("InspectorPane"),
        "context" => Some("ContextPanel"),
        _ => None,
    }
}

pub fn panel_component_map() -> Vec<(&'static str, &'static str)> {
    ["file", "files", "diff", "turn-diff", "compaction", "agent", "btw", "inspector", "context"]
        .into_iter()
        .filter_map(|k| panel_component(k).map(|v| (k, v)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_all_panel_tab_types() {
        assert_eq!(panel_component("file"), Some("FilePreviewPanel"));
        assert_eq!(panel_component("btw"), Some("SideChatPanel"));
        assert_eq!(panel_component("context"), Some("ContextPanel"));
        assert_eq!(panel_component("unknown"), None);
        assert_eq!(panel_component_map().len(), 9);
    }
}