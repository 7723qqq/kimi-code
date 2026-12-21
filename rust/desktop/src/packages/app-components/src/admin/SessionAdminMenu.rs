//! Port of `packages/app-components/src/admin/SessionAdminMenu.vue` (87 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/SessionAdminMenu.vue";
pub const TS_LINES: usize = 87;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionAdminMenuMode", "type"),
    ("SessionAdminMenuAction", "type"),
];

pub type SessionAdminMenuMode = String;
pub const SESSION_ADMIN_MENU_MODE_VALUES: &[&str] = &["single", "rowActions", "multi"];
pub type SessionAdminMenuAction = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub mode: SessionAdminMenuMode,
    pub targetArchived: bool,
    pub counts: Value,
}
