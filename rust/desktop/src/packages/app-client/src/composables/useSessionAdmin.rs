//! Port of `packages/app-client/src/composables/useSessionAdmin.ts` (31 lines).
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub use crate::packages::app_client::src::client::useSessionAdmin::{
    build_session_admin_ids_query, build_session_admin_query, day_end_ms, day_start_ms,
    iso_of_ms, session_admin_filters_key, ListSessionsInput, SelectionState,
    SessionAdminFilters,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionAdmin.ts";
pub const TS_LINES: usize = 31;

#[derive(Clone, Debug, Default)]
pub struct SessionAdminObserver {
    pub seeded: bool,
    pub selection: SelectionState,
}

pub fn create_shared_session_admin() -> SessionAdminObserver {
    SessionAdminObserver::default()
}

pub fn observe_session_admin_seeding(obs: &mut SessionAdminObserver, main_view: &str) -> bool {
    obs.on_main_view_change(main_view)
}

pub fn use_session_admin() -> SessionAdminObserver {
    create_shared_session_admin()
}

impl SessionAdminObserver {
    pub fn on_main_view_change(&mut self, main_view: &str) -> bool {
        if main_view == "sessionAdmin" && !self.seeded {
            self.seeded = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn seeds_once_when_entering_session_admin_view() {
        let mut obs = SessionAdminObserver::default();
        assert!(!obs.on_main_view_change("chat"));
        assert!(!obs.seeded);
        assert!(obs.on_main_view_change("sessionAdmin"));
        assert!(obs.seeded);
        assert!(!obs.on_main_view_change("sessionAdmin"));
    }
}
