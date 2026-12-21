//! Port of `apps/desktop/src/renderer/lib/panelLauncher.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::contracts::Translator;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/panelLauncher.ts";
pub const TS_LINES: usize = 49;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(non_camel_case_types)]
pub enum PanelLauncherType {
    Diff,
    Browser,
    Term,
    Files,
    Btw,
    Inspector,
}

impl Default for PanelLauncherType {
    fn default() -> Self { Self::Diff }
}

impl PanelLauncherType {
    pub const ORDER: [PanelLauncherType; 6] = [Self::Diff, Self::Browser, Self::Term, Self::Files, Self::Btw, Self::Inspector];
    pub fn as_str(self) -> &'static str {
        match self { Self::Diff => "diff", Self::Browser => "browser", Self::Term => "term", Self::Files => "files", Self::Btw => "btw", Self::Inspector => "inspector" }
    }
    pub fn icon(self) -> &'static str {
        match self { Self::Diff => "file-diff", Self::Browser => "browser", Self::Term => "terminal", Self::Files => "folder-closed", Self::Btw => "message", Self::Inspector => "microscope" }
    }
    pub fn i18n_key(self) -> &'static str {
        match self { Self::Diff => "panel.tabs.diff", Self::Browser => "panel.tabs.browser", Self::Term => "panel.tabs.term", Self::Files => "panel.tabs.files", Self::Btw => "sideChat.title", Self::Inspector => "panel.tabs.inspector" }
    }
}

pub fn panel_launcher_shortcut_keys_with(type_: PanelLauncherType, resolved: &dyn Fn(&str) -> Vec<String>) -> Vec<String> {
    match type_ {
        PanelLauncherType::Diff => resolved("openDiffTab"),
        PanelLauncherType::Browser => vec!["mod".into(), "t".into()],
        PanelLauncherType::Term => resolved("toggleTerminal"),
        PanelLauncherType::Btw => resolved("toggleSideChat"),
        PanelLauncherType::Files => resolved("toggleFilesPanel"),
        PanelLauncherType::Inspector => Vec::new(),
    }
}

pub fn panel_launcher_shortcut_keys(type_: PanelLauncherType) -> Vec<String> {
    panel_launcher_shortcut_keys_with(type_, &|id| match id {
        "openDiffTab" => vec!["mod".into(), "shift".into(), "d".into()],
        "toggleTerminal" => vec!["mod".into(), "j".into()],
        "toggleSideChat" => vec!["mod".into(), "shift".into(), "s".into()],
        "toggleFilesPanel" => vec!["mod".into(), "shift".into(), "e".into()],
        _ => Vec::new(),
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelLauncherItem {
    pub r#type: PanelLauncherType,
    pub icon: String,
    pub label: String,
    pub keys: Vec<String>,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelLauncherCanOpen {
    pub diff: bool,
    pub browser: bool,
    pub term: bool,
    pub files: bool,
    pub btw: bool,
}

impl PanelLauncherCanOpen {
    fn get(&self, type_: PanelLauncherType) -> bool {
        match type_ { PanelLauncherType::Diff => self.diff, PanelLauncherType::Browser => self.browser, PanelLauncherType::Term => self.term, PanelLauncherType::Files => self.files, PanelLauncherType::Btw => self.btw, PanelLauncherType::Inspector => false }
    }
}

pub fn panel_launcher_items_with(
    can_open: &PanelLauncherCanOpen,
    t: &Translator<'_>,
    desktop: bool,
    debug: bool,
    resolved: &dyn Fn(&str) -> Vec<String>,
) -> Vec<PanelLauncherItem> {
    PanelLauncherType::ORDER.iter().copied()
        .filter(|ty| desktop || !matches!(ty, PanelLauncherType::Browser | PanelLauncherType::Term))
        .filter(|ty| debug || !matches!(ty, PanelLauncherType::Inspector))
        .map(|ty| PanelLauncherItem {
            r#type: ty,
            icon: ty.icon().to_string(),
            label: t(ty.i18n_key(), None),
            keys: if desktop { panel_launcher_shortcut_keys_with(ty, resolved) } else { Vec::new() },
            disabled: ty != PanelLauncherType::Inspector && !can_open.get(ty),
        })
        .collect()
}

pub fn panel_launcher_items(can_open: &PanelLauncherCanOpen, t: &Translator<'_>, desktop: bool, debug: bool) -> Vec<PanelLauncherItem> {
    panel_launcher_items_with(can_open, t, desktop, debug, &|id| match id {
        "openDiffTab" => vec!["mod".into(), "shift".into(), "d".into()],
        "toggleTerminal" => vec!["mod".into(), "j".into()],
        "toggleSideChat" => vec!["mod".into(), "shift".into(), "s".into()],
        "toggleFilesPanel" => vec!["mod".into(), "shift".into(), "e".into()],
        _ => Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(key: &str, _: Option<&serde_json::Map<String, serde_json::Value>>) -> String { format!("T:{key}") }

    #[core::prelude::v1::test]
    fn builds_launcher_items_with_bridge_and_trace_filters() {
        assert_eq!(panel_launcher_shortcut_keys(PanelLauncherType::Browser), vec!["mod", "t"]);
        assert!(panel_launcher_shortcut_keys(PanelLauncherType::Inspector).is_empty());
        let mut can = PanelLauncherCanOpen::default();
        can.diff = true;
        let web = panel_launcher_items(&can, &tr, false, false);
        assert_eq!(web.iter().map(|i| i.r#type).collect::<Vec<_>>(), vec![PanelLauncherType::Diff, PanelLauncherType::Files, PanelLauncherType::Btw]);
        assert!(web.iter().all(|i| i.keys.is_empty()));
        assert!(!web[0].disabled && web[1].disabled);
        let desktop = panel_launcher_items(&can, &tr, true, true);
        assert_eq!(desktop.len(), 6);
        assert_eq!(desktop[1].keys, vec!["mod", "t"]);
        assert_eq!(desktop[4].label, "T:sideChat.title");
        assert!(!desktop[5].disabled);
    }
}