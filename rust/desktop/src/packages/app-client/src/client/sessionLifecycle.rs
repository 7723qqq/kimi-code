//! Port of packages/app-client/src/client/sessionLifecycle.ts.

use crate::packages::app_client::src::client::observation_scope::ObservationScope;

pub trait SessionLifecycleHandler {
    fn on_session_destroyed(&mut self, _session_id: &str) {}
    fn on_session_deleted(&mut self, _session_id: &str) {}
    fn on_session_forked(&mut self, _source_session_id: &str, _target_session_id: &str) {}
    fn on_workspace_destroyed(
        &mut self,
        _workspace_id: &str,
        _root: &str,
        _session_ids: &[String],
    ) {
    }
}

#[derive(Default)]
pub struct SessionLifecycle {
    pub session_read_scope: ObservationScope,
    pub workspace_read_scope: ObservationScope,
    handlers: Option<Box<dyn SessionLifecycleHandler>>,
}

impl SessionLifecycle {
    pub fn new(handlers: Option<Box<dyn SessionLifecycleHandler>>) -> Self {
        Self {
            session_read_scope: ObservationScope::new(),
            workspace_read_scope: ObservationScope::new(),
            handlers,
        }
    }

    pub fn set_handlers(&mut self, handlers: Option<Box<dyn SessionLifecycleHandler>>) {
        self.handlers = handlers;
    }

    pub fn notify_session_destroyed(&mut self, session_id: &str) {
        self.session_read_scope.forget(session_id);
        if let Some(handlers) = self.handlers.as_mut() {
            handlers.on_session_destroyed(session_id);
        }
    }

    pub fn notify_session_deleted(&mut self, session_id: &str) {
        if let Some(handlers) = self.handlers.as_mut() {
            handlers.on_session_deleted(session_id);
        }
    }

    pub fn notify_session_forked(&mut self, source_session_id: &str, target_session_id: &str) {
        if let Some(handlers) = self.handlers.as_mut() {
            handlers.on_session_forked(source_session_id, target_session_id);
        }
    }

    pub fn notify_workspace_destroyed(
        &mut self,
        workspace_id: &str,
        root: &str,
        session_ids: &[String],
    ) {
        self.workspace_read_scope.forget(workspace_id);
        for session_id in session_ids {
            self.session_read_scope.forget(session_id);
        }
        if let Some(handlers) = self.handlers.as_mut() {
            handlers.on_workspace_destroyed(workspace_id, root, session_ids);
        }
    }
}

pub fn set_session_lifecycle_handlers(
    state: &mut SessionLifecycle,
    handlers: Option<Box<dyn SessionLifecycleHandler>>,
) {
    state.set_handlers(handlers);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Recorder {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl SessionLifecycleHandler for Recorder {
        fn on_session_destroyed(&mut self, session_id: &str) {
            self.log.borrow_mut().push(format!("destroyed:{session_id}"));
        }
        fn on_session_deleted(&mut self, session_id: &str) {
            self.log.borrow_mut().push(format!("deleted:{session_id}"));
        }
        fn on_session_forked(&mut self, source: &str, target: &str) {
            self.log.borrow_mut().push(format!("forked:{source}->{target}"));
        }
        fn on_workspace_destroyed(&mut self, workspace_id: &str, root: &str, ids: &[String]) {
            self.log.borrow_mut().push(format!(
                "workspace:{workspace_id}:{root}:{}",
                ids.join(",")
            ));
        }
    }

    #[core::prelude::v1::test]
    fn notifies_handlers_and_forgets_read_scopes() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut lifecycle =
            SessionLifecycle::new(Some(Box::new(Recorder { log: log.clone() })));
        lifecycle.session_read_scope.activate(Some("s1"));
        lifecycle.session_read_scope.offscreen_options("s2");
        lifecycle.workspace_read_scope.activate(Some("w1"));
        lifecycle.notify_session_destroyed("s1");
        assert!(lifecycle.session_read_scope.options("s1").is_aborted());
        lifecycle.notify_session_deleted("s3");
        lifecycle.notify_session_forked("s1", "s4");
        lifecycle.notify_workspace_destroyed("w1", "/repo", &["s2".to_string()]);
        assert!(lifecycle.workspace_read_scope.options("w1").is_aborted());
        assert!(lifecycle.session_read_scope.options("s2").is_aborted());
        assert_eq!(
            *log.borrow(),
            vec![
                "destroyed:s1",
                "deleted:s3",
                "forked:s1->s4",
                "workspace:w1:/repo:s2",
            ]
        );
    }
}