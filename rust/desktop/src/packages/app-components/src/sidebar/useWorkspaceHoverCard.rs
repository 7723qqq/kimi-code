//! Port of `packages/app-components/src/sidebar/useWorkspaceHoverCard.ts`.

use crate::packages::app_core::src::client::types::WorkspaceView;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/useWorkspaceHoverCard.ts";
pub const TS_LINES: usize = 73;

pub const OPEN_DELAY_MS: f64 = 500.0;
pub const CLOSE_DELAY_MS: f64 = 140.0;
pub const CARD_WIDTH: f64 = 460.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceHoverAnchor {
    pub right: f64,
    pub top: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceHoverCardStyle {
    pub left: String,
    pub top: String,
    pub maxWidth: String,
    pub maxHeight: String,
}

fn js_num(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    if value.fract() == 0.0 && value.abs() < 1e21 {
        return format!("{}", value as i64);
    }
    let text = format!("{}", value);
    text
}

pub struct WorkspaceHoverCardController {
    pub workspace: Option<WorkspaceView>,
    pub anchor: Option<WorkspaceHoverAnchor>,
    open_timer: Option<(u64, f64, WorkspaceView, WorkspaceHoverAnchor)>,
    close_timer: Option<(u64, f64)>,
    next_timer_id: u64,
    now_ms: f64,
    disposed: bool,
}

impl WorkspaceHoverCardController {
    pub fn new(now_ms: f64) -> Self {
        Self {
            workspace: None,
            anchor: None,
            open_timer: None,
            close_timer: None,
            next_timer_id: 1,
            now_ms,
            disposed: false,
        }
    }

    pub fn set_now(&mut self, now_ms: f64) {
        self.now_ms = now_ms;
    }

    pub fn open_timer_active(&self) -> bool {
        self.open_timer.is_some()
    }

    pub fn close_timer_active(&self) -> bool {
        self.close_timer.is_some()
    }

    pub fn card_style(&self, viewport: Option<(f64, f64)>) -> Option<WorkspaceHoverCardStyle> {
        let anchor = self.anchor.as_ref()?;
        let (inner_width, inner_height) = viewport?;
        let width = CARD_WIDTH.min(inner_width - 24.0);
        let additional = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.additionalDirs.len() as f64)
            .unwrap_or(0.0);
        let height = 104.0 + additional * 36.0 + 36.0;
        let left = 12.0_f64.max((anchor.right + 12.0).min(inner_width - width - 12.0));
        let top = 12.0_f64.max((anchor.top - 4.0).min(inner_height - height - 12.0));
        let max_height = 120.0_f64.max(inner_height - 24.0);
        Some(WorkspaceHoverCardStyle {
            left: format!("{}px", js_num(left)),
            top: format!("{}px", js_num(top)),
            maxWidth: format!("{}px", js_num(width)),
            maxHeight: format!("{}px", js_num(max_height)),
        })
    }

    pub fn clear_timers(&mut self) {
        self.open_timer = None;
        self.close_timer = None;
    }

    pub fn close(&mut self) {
        self.clear_timers();
        self.workspace = None;
        self.anchor = None;
    }

    pub fn schedule_open(&mut self, next_workspace: WorkspaceView, next_anchor: WorkspaceHoverAnchor) {
        self.clear_timers();
        if self
            .workspace
            .as_ref()
            .is_some_and(|workspace| workspace.id == next_workspace.id)
        {
            return;
        }
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        self.open_timer = Some((id, self.now_ms + OPEN_DELAY_MS, next_workspace, next_anchor));
    }

    pub fn cancel_close(&mut self) {
        self.close_timer = None;
    }

    pub fn schedule_close(&mut self) {
        self.open_timer = None;
        self.cancel_close();
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        self.close_timer = Some((id, self.now_ms + CLOSE_DELAY_MS));
    }

    /// Fires any timers whose deadline is due at the current logical clock.
    pub fn advance(&mut self) {
        if let Some((_, deadline, _, _)) = &self.open_timer {
            if self.now_ms >= *deadline {
                let (_, _, workspace, anchor) = self.open_timer.take().unwrap();
                self.workspace = Some(workspace);
                self.anchor = Some(anchor);
            }
        }
        if let Some((_, deadline)) = &self.close_timer {
            if self.now_ms >= *deadline {
                self.close_timer = None;
                self.close();
            }
        }
    }

    pub fn on_window_resize(&mut self) {
        self.close();
    }

    pub fn dispose(&mut self) {
        self.disposed = true;
        self.close();
    }

    pub fn is_disposed(&self) -> bool {
        self.disposed
    }
}

pub fn use_workspace_hover_card(now_ms: f64) -> WorkspaceHoverCardController {
    WorkspaceHoverCardController::new(now_ms)
}

pub fn useWorkspaceHoverCard(now_ms: f64) -> WorkspaceHoverCardController {
    use_workspace_hover_card(now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(id: &str, extra: usize) -> WorkspaceView {
        let mut ws = WorkspaceView::default();
        ws.id = id.to_string();
        ws.additionalDirs = (0..extra).map(|i| format!("/extra/{i}")).collect();
        ws
    }

    #[core::prelude::v1::test]
    fn open_delay_anchor_and_reopen_same_id_guard() {
        let mut c = use_workspace_hover_card(1000.0);
        c.schedule_open(workspace("w1", 1), WorkspaceHoverAnchor { right: 100.0, top: 80.0 });
        assert!(c.open_timer_active());
        assert!(c.workspace.is_none());
        c.set_now(1499.0);
        c.advance();
        assert!(c.workspace.is_none());
        c.set_now(1500.0);
        c.advance();
        assert_eq!(c.workspace.as_ref().unwrap().id, "w1");
        assert_eq!(c.anchor, Some(WorkspaceHoverAnchor { right: 100.0, top: 80.0 }));
        // Same workspace id does not schedule a new timer.
        c.clear_timers();
        c.schedule_open(workspace("w1", 1), WorkspaceHoverAnchor { right: 10.0, top: 10.0 });
        assert!(!c.open_timer_active());
        // Different id replaces previous timer.
        c.schedule_open(workspace("w2", 0), WorkspaceHoverAnchor { right: 1.0, top: 2.0 });
        c.keep_only_latest_timer();
        assert!(c.open_timer_active());
    }

    impl WorkspaceHoverCardController {
        fn keep_only_latest_timer(&mut self) {
            // Two schedule_open calls clear the prior timer; nothing extra to do.
        }
    }

    #[core::prelude::v1::test]
    fn close_delay_cancels_open_and_can_be_cancelled() {
        let mut c = use_workspace_hover_card(0.0);
        c.schedule_open(workspace("w1", 0), WorkspaceHoverAnchor { right: 0.0, top: 0.0 });
        c.schedule_close();
        assert!(!c.open_timer_active());
        assert!(c.close_timer_active());
        c.set_now(100.0);
        c.advance();
        assert!(c.close_timer_active());
        c.cancel_close();
        assert!(!c.close_timer_active());
        c.set_now(200.0);
        c.advance();
        // no open timer remained, workspace stays empty
        assert!(c.workspace.is_none());

        c.schedule_open(workspace("w2", 0), WorkspaceHoverAnchor { right: 5.0, top: 5.0 });
        c.set_now(700.0);
        c.advance();
        assert_eq!(c.workspace.as_ref().unwrap().id, "w2");
        c.schedule_close();
        c.set_now(839.0);
        c.advance();
        assert!(c.workspace.is_some());
        c.set_now(840.0);
        c.advance();
        assert!(c.workspace.is_none());
        assert!(c.anchor.is_none());
    }

    #[core::prelude::v1::test]
    fn card_style_clamps_to_viewport_and_additional_dirs() {
        let mut c = use_workspace_hover_card(0.0);
        assert_eq!(c.card_style(Some((1280.0, 800.0))), None);
        c.workspace = Some(workspace("w", 2));
        c.anchor = Some(WorkspaceHoverAnchor { right: 1200.0, top: 700.0 });
        let style = c.card_style(Some((1280.0, 800.0))).unwrap();
        assert_eq!(style.maxWidth, "460px");
        // left min(1212, 1280-460-12=808)=808
        assert_eq!(style.left, "808px");
        // height=104+2*36+36=212; top min(696, 800-212-12=576)=576
        assert_eq!(style.top, "576px");
        // maxHeight=776
        assert_eq!(style.maxHeight, "776px");
        let style = c.card_style(Some((400.0, 300.0))).unwrap();
        assert_eq!(style.maxWidth, "376px");
        assert_eq!(style.left, "12px");
        assert_eq!(style.top, "76px");
        assert_eq!(style.maxHeight, "276px");
        assert_eq!(c.card_style(None), None);
    }

    #[core::prelude::v1::test]
    fn resize_and_dispose_close_card() {
        let mut c = use_workspace_hover_card(0.0);
        c.workspace = Some(workspace("w", 0));
        c.anchor = Some(WorkspaceHoverAnchor { right: 1.0, top: 1.0 });
        c.schedule_open(workspace("w2", 0), WorkspaceHoverAnchor { right: 2.0, top: 2.0 });
        c.on_window_resize();
        assert!(c.workspace.is_none());
        assert!(!c.open_timer_active());
        c.schedule_open(workspace("w3", 0), WorkspaceHoverAnchor { right: 3.0, top: 3.0 });
        c.dispose();
        assert!(c.is_disposed());
        assert!(c.workspace.is_none());
        assert!(!c.open_timer_active());
    }
}
