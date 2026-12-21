//! Port of `packages/app-client/src/stores/pinia.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
use std::sync::OnceLock;
pub const TS_SOURCE: &str = "packages/app-client/src/stores/pinia.ts";
pub const TS_LINES: usize = 3;
static CLIENT_PINIA: OnceLock<ClientPinia> = OnceLock::new();
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientPinia {
    pub id: u64,
}
pub fn client_pinia() -> &'static ClientPinia {
    CLIENT_PINIA.get_or_init(|| ClientPinia { id: 1 })
}