//! Port of `packages/app-components/src/chat/BlockList.vue` (50 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/BlockList.vue";
pub const TS_LINES: usize = 50;

pub const TS_FUNCTIONS: &[&str] = &["rowState", "stateKey", "keys"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub itemKey: Value,
    pub enabled: bool,
    pub scope: String,
    pub gap: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockListRow {
    pub key: String,
    pub posinset: usize,
    pub setsize: usize,
    pub padding_top_px: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct BlockListState {
    pub state_key: String,
    pub records: BTreeMap<String, BTreeMap<String, Value>>,
}

impl BlockListState {
    pub fn new(scope: &str) -> Self {
        let effective_scope = if scope.is_empty() { "items" } else { scope };
        Self {
            state_key: format!("blocks:{effective_scope}"),
            records: BTreeMap::new(),
        }
    }

    pub fn row_state(&mut self, key: &str) -> &mut BTreeMap<String, Value> {
        self.records.entry(key.to_string()).or_default()
    }
}

pub fn block_list_el(children: Vec<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut list = div().flex().flex_col().gap(px(8.));
    for child in children {
        list = list.child(child);
    }
    list
}

impl BlockListState {

    pub fn build_rows(
        &mut self,
        items: &[Value],
        item_key: impl Fn(&Value, usize) -> String,
        gap: Option<&dyn Fn(&Value, usize) -> i64>,
    ) -> Vec<BlockListRow> {
        let setsize = items.len();
        items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let key = item_key(item, index);
                let _ = self.row_state(&key);
                BlockListRow {
                    key,
                    posinset: index + 1,
                    setsize,
                    padding_top_px: gap.map(|g| g(item, index)),
                }
            })
            .collect()
    }

    pub fn keys(&self, items: &[Value], item_key: impl Fn(&Value, usize) -> String) -> Vec<String> {
        items
            .iter()
            .enumerate()
            .map(|(index, item)| item_key(item, index))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_aria_indexed_rows_and_preserves_row_state() {
        let mut state = BlockListState::new("");
        assert_eq!(state.state_key, "blocks:items");
        state.row_state("k1").insert("open".into(), Value::Bool(true));
        let items = vec![Value::from("a"), Value::from("b")];
        let gap = |_: &Value, idx: usize| if idx > 0 { 4 } else { 0 };
        let rows = state.build_rows(&items, |_, idx| format!("k{}", idx + 1), Some(&gap));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].posinset, 1);
        assert_eq!(rows[0].setsize, 2);
        assert_eq!(rows[0].padding_top_px, Some(0));
        assert_eq!(rows[1].padding_top_px, Some(4));
        assert_eq!(state.row_state("k1").get("open"), Some(&Value::Bool(true)));
    }
}
