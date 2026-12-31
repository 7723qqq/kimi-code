//! Port of `packages/app-client/src/panel/panelApi.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::{FilePreviewRequest, TurnFileChange};

pub const TS_SOURCE: &str = "packages/app-client/src/panel/panelApi.ts";
pub const TS_LINES: usize = 30;
pub const PANEL_API_KEY: &str = "symbol:panelApi";

pub type PanelTabType = String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelTurnDiffPayload {
    pub turnId: String,
    pub daemonTurnId: Option<u64>,
    pub sessionId: Option<String>,
    pub cwd: Option<String>,
    pub change: TurnFileChange,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelCompactionTarget {
    pub turnId: String,
}

pub trait PanelApi {
    fn open_file(&mut self, req: FilePreviewRequest);
    fn open_agent(&mut self, id: &str);
    fn open_context(&mut self) {}
    fn open_turn_diff(&mut self, payload: PanelTurnDiffPayload);
    fn open_compaction(&mut self, _target: &PanelCompactionTarget) {}
    fn is_compaction_open(&self, _turn_id: &str) -> bool {
        false
    }
    fn open_diff(&mut self);
    fn open_btw(&mut self);
    fn open_term(&mut self);
    fn is_visible(&self) -> bool;
    fn is_expanded(&self) -> bool;
    fn active_tab_type(&self) -> Option<PanelTabType>;
    fn active_tab_pure_preview(&self) -> bool;
    fn pfc_host(&self) -> Option<String>;
    fn toggle_panel(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopPanelApi {
    pub visible: bool,
    pub expanded: bool,
    pub active_tab: Option<PanelTabType>,
}

impl PanelApi for DesktopPanelApi {
    fn open_file(&mut self, _req: FilePreviewRequest) { self.visible = true; }
    fn open_agent(&mut self, _id: &str) { self.visible = true; }
    fn open_turn_diff(&mut self, _payload: PanelTurnDiffPayload) { self.visible = true; }
    fn open_diff(&mut self) { self.visible = true; }
    fn open_btw(&mut self) { self.visible = true; }
    fn open_term(&mut self) { self.visible = true; }
    fn is_visible(&self) -> bool { self.visible }
    fn is_expanded(&self) -> bool { self.expanded }
    fn active_tab_type(&self) -> Option<PanelTabType> { self.active_tab.clone() }
    fn active_tab_pure_preview(&self) -> bool { false }
    fn pfc_host(&self) -> Option<String> { None }
    fn toggle_panel(&mut self) { self.visible = !self.visible; }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Mock {
        visible: bool,
        expanded: bool,
        active: Option<PanelTabType>,
        pure_preview: bool,
        host: Option<String>,
        file: Option<FilePreviewRequest>,
        agent: Option<String>,
        context_opened: usize,
        diff: Option<PanelTurnDiffPayload>,
        compaction: Option<PanelCompactionTarget>,
        opened_diff: usize,
        opened_btw: usize,
        opened_term: usize,
    }

    impl PanelApi for Mock {
        fn open_file(&mut self, req: FilePreviewRequest) {
            self.file = Some(req);
        }
        fn open_agent(&mut self, id: &str) {
            self.agent = Some(id.to_string());
        }
        fn open_context(&mut self) {
            self.context_opened += 1;
        }
        fn open_turn_diff(&mut self, payload: PanelTurnDiffPayload) {
            self.diff = Some(payload);
        }
        fn open_compaction(&mut self, target: &PanelCompactionTarget) {
            self.compaction = Some(target.clone());
        }
        fn is_compaction_open(&self, turn_id: &str) -> bool {
            self.compaction
                .as_ref()
                .map(|target| target.turnId == turn_id)
                .unwrap_or(false)
        }
        fn open_diff(&mut self) {
            self.opened_diff += 1;
        }
        fn open_btw(&mut self) {
            self.opened_btw += 1;
        }
        fn open_term(&mut self) {
            self.opened_term += 1;
        }
        fn is_visible(&self) -> bool {
            self.visible
        }
        fn is_expanded(&self) -> bool {
            self.expanded
        }
        fn active_tab_type(&self) -> Option<PanelTabType> {
            self.active.clone()
        }
        fn active_tab_pure_preview(&self) -> bool {
            self.pure_preview
        }
        fn pfc_host(&self) -> Option<String> {
            self.host.clone()
        }
        fn toggle_panel(&mut self) {
            self.visible = !self.visible;
        }
    }

    #[core::prelude::v1::test]
    fn optional_members_default_without_breaking_required_contract() {
        struct Minimal;
        impl PanelApi for Minimal {
            fn open_file(&mut self, _req: FilePreviewRequest) {}
            fn open_agent(&mut self, _id: &str) {}
            fn open_turn_diff(&mut self, _payload: PanelTurnDiffPayload) {}
            fn open_diff(&mut self) {}
            fn open_btw(&mut self) {}
            fn open_term(&mut self) {}
            fn is_visible(&self) -> bool {
                false
            }
            fn is_expanded(&self) -> bool {
                false
            }
            fn active_tab_type(&self) -> Option<PanelTabType> {
                None
            }
            fn active_tab_pure_preview(&self) -> bool {
                false
            }
            fn pfc_host(&self) -> Option<String> {
                None
            }
            fn toggle_panel(&mut self) {}
        }
        let mut api = Minimal;
        api.open_context();
        api.open_compaction(&PanelCompactionTarget {
            turnId: "turn-1".to_string(),
        });
        assert!(!api.is_compaction_open("turn-1"));
        assert_eq!(PANEL_API_KEY, "symbol:panelApi");
    }

    #[core::prelude::v1::test]
    fn routes_typed_file_agent_and_turn_diff_payloads() {
        let mut api = Mock::default();
        let mut request = FilePreviewRequest::default();
        request.path = "src/lib.rs".to_string();
        api.open_file(request);
        assert_eq!(api.file.as_ref().unwrap().path, "src/lib.rs");
        api.open_agent("agent-7");
        assert_eq!(api.agent.as_deref(), Some("agent-7"));
        let payload = PanelTurnDiffPayload {
            turnId: "t1".to_string(),
            daemonTurnId: Some(42),
            sessionId: Some("s1".to_string()),
            cwd: Some("/repo".to_string()),
            change: TurnFileChange::default(),
        };
        api.open_turn_diff(payload.clone());
        assert_eq!(api.diff, Some(payload));
        api.open_compaction(&PanelCompactionTarget {
            turnId: "t1".to_string(),
        });
        assert!(api.is_compaction_open("t1"));
        assert!(!api.is_compaction_open("t2"));
        api.toggle_panel();
        assert!(api.is_visible());
        api.open_diff();
        api.open_btw();
        api.open_term();
        assert_eq!((api.opened_diff, api.opened_btw, api.opened_term), (1, 1, 1));
    }
}