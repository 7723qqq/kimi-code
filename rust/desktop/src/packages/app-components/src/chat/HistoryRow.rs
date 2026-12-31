//! Port of `packages/app-components/src/chat/HistoryRow.vue` (20 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/HistoryRow.vue";
pub const TS_LINES: usize = 20;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub state: BTreeMap<String, Value>,
}

impl Props {
    pub fn provide_state(&self) -> &BTreeMap<String, Value> {
        &self.state
    }
}

pub fn history_row_el(child: AnyElement, th: Theme) -> Div {
    let _ = th;
    div().w_full().child(child)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn provides_row_scoped_history_state_map() {
        let mut props = Props::default();
        props.state.insert("open".into(), Value::Bool(true));
        assert_eq!(props.provide_state().get("open"), Some(&Value::Bool(true)));
    }
}
