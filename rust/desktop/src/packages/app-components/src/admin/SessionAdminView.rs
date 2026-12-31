//! Port of `packages/app-components/src/admin/SessionAdminView.vue` (276 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/SessionAdminView.vue";
pub const TS_LINES: usize = 276;

pub const TS_FUNCTIONS: &[&str] = &["presetDays", "shouldApplyOnEnter"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn preset_days(preset: &str) -> Option<u32> {
    match preset {
        "3d" => Some(3),
        "7d" => Some(7),
        "30d" => Some(30),
        _ => None,
    }
}

pub fn should_apply_on_enter(any_overlay_open: bool) -> bool {
    !any_overlay_open
}

pub fn preset_updated_to(now_ms: f64, preset: &str) -> String {
    let Some(days) = preset_days(preset) else { return String::new(); };
    let (year, month, day, _, _) = local_civil_from_unix_secs((now_ms / 1000.0).floor() as i64);
    let shifted = days_from_civil(year, month as i64, day as i64) - days as i64;
    let (y, m, d) = epoch_to_ymd(shifted * 86_400);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn status_filter_options(locale: Locale) -> Vec<FilterSelectOption> {
    [("all", "admin.statusAll"), ("open", "admin.statusOpen"), ("done", "admin.statusDone")]
        .into_iter().map(|(value, key)| FilterSelectOption {
            value: value.into(), label: t(locale, key).to_string(), dot: (value != "all").then(|| value.into()),
        }).collect()
}

pub fn time_filter_options(locale: Locale) -> Vec<FilterSelectOption> {
    [("all", None), ("3d", Some(3)), ("7d", Some(7)), ("30d", Some(30))]
        .into_iter().map(|(value, days): (&str, Option<i64>)| FilterSelectOption {
            value: value.into(),
            label: days.map(|n| t(locale, "admin.timeDaysAgo").replace("{n}", &n.to_string())).unwrap_or_else(|| t(locale, "admin.timeAll").to_string()),
            dot: None,
        }).collect()
}

pub fn session_admin_view_el(
    filters_bar: AnyElement,
    table: AnyElement,
    pagination: AnyElement,
    th: Theme,
) -> Div {
    div()
        .size_full()
        .bg(th.bg)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(filters_bar)
        .child(table)
        .child(pagination)
}

use crate::packages::app_client::src::client::admin_batch_toast::SessionAdminBatchDirection;
use crate::packages::app_client::src::client::useSessionAdmin::SessionAdminFilters;
use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::app_core::src::client::types::WorkspaceView;
use crate::packages::app_core::src::lib::format_zoned_date_time::{
    days_from_civil, epoch_to_ymd, local_civil_from_unix_secs,
};
use crate::packages::app_components::src::admin::FilterSelect::FilterSelectOption;
use crate::packages::app_components::src::admin::SessionAdminPagination::SessionAdminPaginationState;
use crate::packages::app_components::src::admin::SessionAdminTable::SessionAdminTableProps;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub trait SessionAdminViewHost {
    fn main_view(&self) -> String;
    fn session_admin_filters(&self) -> SessionAdminFilters;
    fn apply_session_admin_filters(&mut self, filters: SessionAdminFilters);
    fn now_ms(&self) -> f64;
    fn session_admin_items(&self) -> Vec<AppSession>;
    fn session_admin_total(&self) -> usize;
    fn session_admin_loading(&self) -> bool;
    fn session_admin_page(&self) -> usize;
    fn session_admin_page_size(&self) -> usize;
    fn session_admin_workspaces(&self) -> Vec<WorkspaceView>;
}

pub struct DesktopSessionAdminViewHost<'a> {
    pub view: String,
    pub live: &'a mut crate::packages::app_client::src::client::useSessionAdmin::SessionAdminLiveState,
    pub commands: DesktopCommandSender,
    pub workspaces: &'a [WorkspaceView],
}

impl SessionAdminViewHost for DesktopSessionAdminViewHost<'_> {
    fn main_view(&self) -> String { self.view.clone() }
    fn session_admin_filters(&self) -> SessionAdminFilters { self.live.state.filters.clone() }
    fn apply_session_admin_filters(&mut self, filters: SessionAdminFilters) {
        if !crate::packages::app_client::src::client::useSessionAdmin::valid_session_admin_dates(&filters) {
            self.live.error = Some("invalid session admin date range".into()); return;
        }
        self.live.apply_filters(filters);
        let (request, query) = self.live.begin_page();
        if let Err(error) = self.commands.send(UiCmd::SessionAdminFetch(request, query)) { self.live.state.loading = false; self.live.error = Some(error.to_string()); }
    }
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
    fn session_admin_items(&self) -> Vec<AppSession> {
        let result = self.live.rows.iter().cloned().map(crate::packages::app_client::src::client::usePromptPipeline::app_session_from_value).collect::<Result<_, _>>();
        result.unwrap_or_else(|error| { crate::packages::app_components::src::composables::desktopHost::warn(&error); Vec::new() })
    }
    fn session_admin_total(&self) -> usize { self.live.state.total }
    fn session_admin_loading(&self) -> bool { self.live.state.loading }
    fn session_admin_page(&self) -> usize { self.live.state.page }
    fn session_admin_page_size(&self) -> usize { self.live.state.page_size }
    fn session_admin_workspaces(&self) -> Vec<WorkspaceView> { self.workspaces.to_vec() }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionAdminViewEvent {
    ArchiveSessions(Vec<String>),
    RestoreSessions(Vec<String>),
    UpdatePage(usize),
    UpdatePageSize(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionAdminViewState {
    pub batch_running: Option<SessionAdminBatchDirection>,
    pub locale: Locale,
    pub draft_workspaces: Vec<String>,
    pub draft_status: String,
    pub draft_time_preset: String,
    pub ws_menu_open: bool,
    pub status_select_open: bool,
    pub time_select_open: bool,
    pub events: Vec<SessionAdminViewEvent>,
}

impl SessionAdminViewState {
    pub fn new(
        host: &dyn SessionAdminViewHost,
        batch_running: Option<SessionAdminBatchDirection>,
        locale: Locale,
    ) -> Self {
        let mut state = Self {
            batch_running,
            locale,
            draft_workspaces: Vec::new(),
            draft_status: "all".into(),
            draft_time_preset: "all".into(),
            ws_menu_open: false,
            status_select_open: false,
            time_select_open: false,
            events: Vec::new(),
        };
        state.seed_draft(host);
        state
    }

    pub fn sync_batch_running(&mut self, batch_running: Option<SessionAdminBatchDirection>) {
        self.batch_running = batch_running;
    }

    fn preset_days(preset: &str) -> Option<i64> {
        preset_days(preset).map(|days| days as i64)
    }

    pub fn preset_to_updated_to(&self, host: &dyn SessionAdminViewHost, preset: &str) -> String {
        preset_updated_to(host.now_ms(), preset)
    }

    pub fn updated_to_to_preset(&self, host: &dyn SessionAdminViewHost, updated_to: &str) -> String {
        for preset in ["3d", "7d", "30d"] {
            if self.preset_to_updated_to(host, preset) == updated_to {
                return preset.to_string();
            }
        }
        "all".to_string()
    }

    pub fn seed_draft(&mut self, host: &dyn SessionAdminViewHost) {
        let applied = host.session_admin_filters();
        self.draft_workspaces = applied.workspaceIds;
        self.draft_status = applied.status;
        self.draft_time_preset = if applied.updatedFrom.is_empty() {
            self.updated_to_to_preset(host, &applied.updatedTo)
        } else {
            "all".to_string()
        };
    }

    pub fn on_main_view_changed(&mut self, host: &dyn SessionAdminViewHost) -> bool {
        if host.main_view() == "sessionAdmin" {
            self.seed_draft(host);
            return true;
        }
        false
    }

    pub fn apply_query(&mut self, host: &mut dyn SessionAdminViewHost) {
        let updated_to = self.preset_to_updated_to(host, &self.draft_time_preset);
        host.apply_session_admin_filters(SessionAdminFilters {
            workspaceIds: self.draft_workspaces.clone(),
            status: self.draft_status.clone(),
            updatedFrom: String::new(),
            updatedTo: updated_to,
        });
    }

    pub fn reset_query(&mut self, host: &mut dyn SessionAdminViewHost) {
        self.draft_workspaces.clear();
        self.draft_status = "all".into();
        self.draft_time_preset = "all".into();
        host.apply_session_admin_filters(SessionAdminFilters {
            workspaceIds: Vec::new(),
            status: "all".into(),
            updatedFrom: String::new(),
            updatedTo: String::new(),
        });
    }

    pub fn set_ws_menu_open(&mut self, open: bool) {
        self.ws_menu_open = open;
    }

    pub fn set_status_select_open(&mut self, open: bool) {
        self.status_select_open = open;
    }

    pub fn set_time_select_open(&mut self, open: bool) {
        self.time_select_open = open;
    }

    pub fn any_overlay_open(&self) -> bool {
        self.ws_menu_open || self.status_select_open || self.time_select_open
    }

    pub fn on_filter_enter(&mut self, host: &mut dyn SessionAdminViewHost) -> bool {
        if self.any_overlay_open() {
            return false;
        }
        self.apply_query(host);
        true
    }

    pub fn status_options(&self) -> Vec<FilterSelectOption> {
        status_filter_options(self.locale)
    }

    pub fn time_options(&self) -> Vec<FilterSelectOption> {
        time_filter_options(self.locale)
    }

    pub fn table_props(&self, host: &dyn SessionAdminViewHost) -> SessionAdminTableProps {
        SessionAdminTableProps {
            items: host.session_admin_items(),
            total: host.session_admin_total(),
            loading: host.session_admin_loading(),
            workspaces: host.session_admin_workspaces(),
            batch_running: self.batch_running,
        }
    }

    pub fn pagination_state(&self, host: &dyn SessionAdminViewHost) -> SessionAdminPaginationState {
        SessionAdminPaginationState::new(
            host.session_admin_page(),
            host.session_admin_page_size(),
            host.session_admin_total(),
            self.locale,
        )
    }

    pub fn emit_archive_sessions(&mut self, ids: Vec<String>) {
        self.events.push(SessionAdminViewEvent::ArchiveSessions(ids));
    }

    pub fn emit_restore_sessions(&mut self, ids: Vec<String>) {
        self.events.push(SessionAdminViewEvent::RestoreSessions(ids));
    }

    pub fn emit_update_page(&mut self, page: usize) {
        self.events.push(SessionAdminViewEvent::UpdatePage(page));
    }

    pub fn emit_update_page_size(&mut self, page_size: usize) {
        self.events.push(SessionAdminViewEvent::UpdatePageSize(page_size));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_time_presets_and_gates_enter_submission() {
        assert_eq!(preset_days("all"), None);
        assert_eq!(preset_days("3d"), Some(3));
        assert_eq!(preset_days("7d"), Some(7));
        assert_eq!(preset_days("30d"), Some(30));
        assert!(should_apply_on_enter(false));
        assert!(!should_apply_on_enter(true));
    }

    #[core::prelude::v1::test]
    fn live_filter_helpers_share_local_calendar_bounds_and_localized_options() {
        let now = crate::packages::app_client::src::client::useSessionAdmin::day_start_ms("2026-03-02") as f64 + 43_200_000.;
        assert_eq!(preset_updated_to(now, "all"), "");
        assert_eq!(preset_updated_to(now, "3d"), "2026-02-27");
        assert_eq!(preset_updated_to(now, "7d"), "2026-02-23");
        assert_eq!(preset_updated_to(now, "30d"), "2026-01-31");
        for locale in [Locale::En, Locale::Zh] {
            let statuses = status_filter_options(locale);
            assert_eq!(statuses.iter().map(|option| option.value.as_str()).collect::<Vec<_>>(), vec!["all", "open", "done"]);
            assert_eq!(statuses[1].label, t(locale, "admin.statusOpen"));
            assert_eq!(statuses[2].label, t(locale, "admin.statusDone"));
            let times = time_filter_options(locale);
            assert_eq!(times.iter().map(|option| option.value.as_str()).collect::<Vec<_>>(), vec!["all", "3d", "7d", "30d"]);
            assert_eq!(times[1].label, t(locale, "admin.timeDaysAgo").replace("{n}", "3"));
        }
    }
}
