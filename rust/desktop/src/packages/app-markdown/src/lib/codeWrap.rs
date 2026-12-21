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