//! Port of `packages/app-components/src/composer/LinkCardHost.vue` (10 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/LinkCardHost.vue";
pub const TS_LINES: usize = 10;

pub const TS_FUNCTIONS: &[&str] = &["isMounted"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_mounted(has_state: bool) -> bool {
    has_state
}

pub fn link_card_host_el(card: Option<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut host = div();
    if let Some(c) = card {
        host = host.child(c);
    }
    host
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn mounts_link_card_when_state_is_present() {
        assert!(is_mounted(true));
        assert!(!is_mounted(false));
    }
}
