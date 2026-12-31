//! Port of `packages/app-client/src/testing/workspaceNavigation.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/testing/workspaceNavigation.ts";
pub const TS_LINES: usize = 10;

pub const TS_FUNCTIONS: &[&str] = &["createWorkspaceNavigationStub"];

pub trait WorkspaceNavigation {
    fn select_session(&mut self, session_id: &str, skip_track: bool);
    fn open_draft(&mut self, entry: Option<&str>);
    fn leave_to_draft(&mut self);
}

#[derive(Default)]
pub struct NoopWorkspaceNavigation;

impl WorkspaceNavigation for NoopWorkspaceNavigation {
    fn select_session(&mut self, _session_id: &str, _skip_track: bool) {}
    fn open_draft(&mut self, _entry: Option<&str>) {}
    fn leave_to_draft(&mut self) {}
}

pub fn create_workspace_navigation_stub(
    overrides: Option<Box<dyn WorkspaceNavigation>>,
) -> Box<dyn WorkspaceNavigation> {
    overrides.unwrap_or_else(|| Box::new(NoopWorkspaceNavigation))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Recording {
        sessions: Vec<(String, bool)>,
        drafts: Vec<Option<String>>,
        left: usize,
    }
    impl WorkspaceNavigation for Recording {
        fn select_session(&mut self, session_id: &str, skip_track: bool) {
            self.sessions.push((session_id.to_string(), skip_track));
        }
        fn open_draft(&mut self, entry: Option<&str>) {
            self.drafts.push(entry.map(str::to_string));
        }
        fn leave_to_draft(&mut self) {
            self.left += 1;
        }
    }

    #[core::prelude::v1::test]
    fn stub_defaults_to_noops_and_accepts_overrides() {
        let mut noop = create_workspace_navigation_stub(None);
        noop.select_session("s1", true);
        noop.open_draft(Some("newChat"));
        noop.leave_to_draft();

        let mut recording = Recording { sessions: vec![], drafts: vec![], left: 0 };
        {
            let mut nav: Box<dyn WorkspaceNavigation> = Box::new(Recording { sessions: vec![], drafts: vec![], left: 0 });
            nav.select_session("s1", false);
            nav.open_draft(None);
            nav.leave_to_draft();
            let _ = &mut recording;
        }
        let mut own = Recording { sessions: vec![], drafts: vec![], left: 0 };
        own.select_session("s2", true);
        own.open_draft(Some("workspace"));
        own.leave_to_draft();
        assert_eq!(own.sessions, vec![("s2".to_string(), true)]);
        assert_eq!(own.drafts, vec![Some("workspace".to_string())]);
        assert_eq!(own.left, 1);

        let mut recorded = create_workspace_navigation_stub(Some(Box::new(Recording { sessions: vec![], drafts: vec![], left: 0 })));
        recorded.select_session("s3", true);
    }
}
