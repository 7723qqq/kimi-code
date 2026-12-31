//! Port of the pure helpers in packages/app-markdown/src/lib/codeWrap.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::{HashMap, HashSet};

pub const CODE_WRAP_CLASS: &str = "md-code-wrap";
pub const CODE_WRAP_TOGGLE_CLASS: &str = "md-code-wrap-toggle";
pub const CODE_NUMS_CLASS: &str = "md-code-nums";
pub const CODE_NUMS_TOGGLE_CLASS: &str = "md-code-nums-toggle";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeBlockToggleLabels {
    pub wrap: String,
    pub unwrap: String,
    pub show_nums: String,
    pub hide_nums: String,
    pub copy: String,
}

pub fn toggle_wrap_index<T: Eq + std::hash::Hash + Clone>(wrapped: &mut HashSet<T>, key: T) -> bool {
    let next = !wrapped.contains(&key);
    if next {
        wrapped.insert(key.clone());
    } else {
        wrapped.remove(&key);
    }
    next
}

pub fn diff_wrap_keys(codes: &[String]) -> Vec<String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    codes
        .iter()
        .map(|code| {
            let n = seen.entry(code.as_str()).or_insert(0);
            *n += 1;
            format!("{}#{}", n, code)
        })
        .collect()
}

pub fn prune_wrap_keys<T: Eq + std::hash::Hash + Clone>(wrapped: &mut HashSet<T>, keys: &[T]) {
    if wrapped.is_empty() {
        return;
    }
    let live: HashSet<&T> = keys.iter().collect();
    wrapped.retain(|key| live.contains(key));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[core::prelude::v1::test]
    fn tracks_wrapped_blocks_and_dedupes_keys() {
        let mut wrapped = HashSet::new();
        assert!(toggle_wrap_index(&mut wrapped, 7usize));
        assert!(wrapped.contains(&7));
        assert!(!toggle_wrap_index(&mut wrapped, 7usize));
        assert!(wrapped.is_empty());

        assert_eq!(
            diff_wrap_keys(&["a".to_string(), "b".to_string(), "a".to_string()]),
            vec!["1#a", "1#b", "2#a"]
        );
        wrapped.extend([1usize, 2, 3]);
        prune_wrap_keys(&mut wrapped, &[2, 3]);
        assert!(!wrapped.contains(&1));
        assert!(wrapped.contains(&2));
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeBlockToggleState {
    pub wrapped: bool,
    pub show_nums: bool,
    pub line_count: usize,
    pub copy_tooltip: String,
    pub wrap_tooltip: String,
    pub nums_tooltip: String,
    pub overflow: &'static str,
    pub nums_attr: &'static str,
    pub nums_gutter: Option<String>,
    pub has_diffs_container: bool,
    pub has_action_row: bool,
}

pub fn find_toggle(state: &CodeBlockToggleState, toggle_class: &str) -> bool {
    match toggle_class {
        CODE_WRAP_TOGGLE_CLASS => state.has_action_row,
        CODE_NUMS_TOGGLE_CLASS => state.has_action_row && state.has_diffs_container,
        _ => false,
    }
}

pub fn find_action_row(state: &CodeBlockToggleState) -> bool {
    state.has_action_row
}

pub fn apply_code_block_state(state: &mut CodeBlockToggleState) {
    if !state.has_diffs_container {
        return;
    }
    state.overflow = if state.wrapped { "wrap" } else { "scroll" };
    state.nums_attr = if state.show_nums { "on" } else { "off" };
    if state.show_nums {
        let digits = state.line_count.max(1).to_string().len();
        state.nums_gutter = Some(format!("{}ch", (digits + 1).max(4)));
    } else {
        state.nums_gutter = None;
    }
}

pub fn sync_one_toggle(
    state: &mut CodeBlockToggleState,
    toggle_class: &str,
    labels: &CodeBlockToggleLabels,
) {
    if !find_toggle(state, toggle_class) {
        return;
    }
    match toggle_class {
        CODE_NUMS_TOGGLE_CLASS => {
            state.nums_tooltip = if state.show_nums {
                labels.hide_nums.clone()
            } else {
                labels.show_nums.clone()
            };
        }
        CODE_WRAP_TOGGLE_CLASS => {
            state.wrap_tooltip = if state.wrapped {
                labels.unwrap.clone()
            } else {
                labels.wrap.clone()
            };
        }
        _ => {}
    }
}

pub fn sync_toggle_state(state: &mut CodeBlockToggleState, labels: &CodeBlockToggleLabels) {
    sync_one_toggle(state, CODE_NUMS_TOGGLE_CLASS, labels);
    sync_one_toggle(state, CODE_WRAP_TOGGLE_CLASS, labels);
    apply_code_block_state(state);
}

pub fn toggle_code_state(
    state: &mut CodeBlockToggleState,
    state_class: &str,
    labels: &CodeBlockToggleLabels,
) {
    match state_class {
        CODE_WRAP_CLASS => state.wrapped = !state.wrapped,
        CODE_NUMS_CLASS => state.show_nums = !state.show_nums,
        _ => {}
    }
    sync_toggle_state(state, labels);
}

pub fn ensure_code_copy_tooltip(state: &mut CodeBlockToggleState, copy: &str) {
    if find_action_row(state) && state.copy_tooltip != copy {
        state.copy_tooltip = copy.to_string();
    }
}

pub fn ensure_one_toggle(
    state: &mut CodeBlockToggleState,
    toggle_class: &str,
    labels: &CodeBlockToggleLabels,
) -> bool {
    if !find_action_row(state) {
        return false;
    }
    sync_one_toggle(state, toggle_class, labels);
    find_toggle(state, toggle_class)
}

pub fn ensure_code_block_toggles(
    state: &mut CodeBlockToggleState,
    labels: &CodeBlockToggleLabels,
) -> bool {
    ensure_code_copy_tooltip(state, &labels.copy);
    if state.has_diffs_container {
        let _ = ensure_one_toggle(state, CODE_NUMS_TOGGLE_CLASS, labels);
    }
    let wrap = ensure_one_toggle(state, CODE_WRAP_TOGGLE_CLASS, labels);
    apply_code_block_state(state);
    wrap
}