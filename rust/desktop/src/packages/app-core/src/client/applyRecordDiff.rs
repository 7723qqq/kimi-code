//! Ported from packages/app-core/src/client/applyRecordDiff.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;

pub fn applyRecordDiff<T: Clone + PartialEq>(target: &mut HashMap<String, T>, next: &HashMap<String, T>) {
    for (key, value) in next {
        let same = target.get(key).map(|old| old == value).unwrap_or(false);
        if !same {
            target.insert(key.clone(), value.clone());
        }
    }
    let stale: Vec<String> = target
        .keys()
        .filter(|key| !next.contains_key(*key))
        .cloned()
        .collect();
    for key in stale {
        target.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn applies_patch_and_deletes_stale_keys() {
        let mut target = HashMap::new();
        target.insert("a".into(), 1);
        target.insert("b".into(), 2);
        let mut next = HashMap::new();
        next.insert("a".into(), 1);
        next.insert("c".into(), 3);
        applyRecordDiff(&mut target, &next);
        assert_eq!(target.get("a"), Some(&1));
        assert_eq!(target.get("c"), Some(&3));
        assert!(!target.contains_key("b"));
    }
}