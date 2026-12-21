//! Port of `packages/app-components/src/sidebar/groupScopedProps.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/groupScopedProps.ts";
pub const TS_LINES: usize = 70;
pub const ACTIVE_SESSION_IN_OTHER_GROUP: &str = "#active-session-in-other-group";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionGroupLike {
    pub workspace_id: String,
    pub session_ids: Vec<String>,
}

pub fn workspace_ids_containing_session(groups: &[SessionGroupLike], session_id: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    if session_id.is_empty() {
        return ids;
    }
    for group in groups {
        if group.session_ids.iter().any(|id| id == session_id) {
            ids.insert(group.workspace_id.clone());
        }
    }
    ids
}

pub fn scoped_active_session_id(active_session_id: &str, group_contains_active: bool) -> String {
    if active_session_id.is_empty() || group_contains_active {
        active_session_id.to_string()
    } else {
        ACTIVE_SESSION_IN_OTHER_GROUP.to_string()
    }
}

pub struct GroupRecordScoper<T: Clone> {
    previous: BTreeMap<String, Rc<BTreeMap<String, T>>>,
    empty: Rc<BTreeMap<String, T>>,
    same_value: Box<dyn Fn(&T, &T) -> bool>,
}

impl<T: Clone> GroupRecordScoper<T> {
    pub fn new(same_value: impl Fn(&T, &T) -> bool + 'static) -> Self {
        Self {
            previous: BTreeMap::new(),
            empty: Rc::new(BTreeMap::new()),
            same_value: Box::new(same_value),
        }
    }

    fn same_record(&self, a: &BTreeMap<String, T>, b: &BTreeMap<String, T>) -> bool {
        if a.len() != b.len() {
            return false;
        }
        for (key, value) in a {
            match b.get(key) {
                Some(other) if (self.same_value)(value, other) => {}
                _ => return false,
            }
        }
        true
    }

    pub fn scope(
        &mut self,
        groups: &[SessionGroupLike],
        source: &BTreeMap<String, T>,
    ) -> BTreeMap<String, Rc<BTreeMap<String, T>>> {
        let mut next = BTreeMap::new();
        for group in groups {
            let mut scoped: Option<BTreeMap<String, T>> = None;
            for session in &group.session_ids {
                if let Some(value) = source.get(session) {
                    scoped.get_or_insert_with(BTreeMap::new).insert(session.clone(), value.clone());
                }
            }
            let value = match scoped {
                None => self.empty.clone(),
                Some(scoped) => match self.previous.get(&group.workspace_id) {
                    Some(prior) if !prior.is_empty() && self.same_record(prior, &scoped) => prior.clone(),
                    _ => Rc::new(scoped),
                },
            };
            next.insert(group.workspace_id.clone(), value);
        }
        self.previous = next.clone();
        next
    }
}

pub fn create_group_scoped_records<T: Clone + 'static>(
    same_value: impl Fn(&T, &T) -> bool + 'static,
) -> GroupRecordScoper<T> {
    GroupRecordScoper::new(same_value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn scopes_and_reuses_prior_records() {
        let groups = vec![
            SessionGroupLike { workspace_id: "w1".into(), session_ids: vec!["s1".into(), "s2".into()] },
            SessionGroupLike { workspace_id: "w2".into(), session_ids: vec!["s3".into()] },
        ];
        assert_eq!(workspace_ids_containing_session(&groups, "s2").into_iter().collect::<Vec<_>>(), vec!["w1"]);
        assert!(workspace_ids_containing_session(&groups, "").is_empty());
        assert_eq!(scoped_active_session_id("s1", true), "s1");
        assert_eq!(scoped_active_session_id("s1", false), ACTIVE_SESSION_IN_OTHER_GROUP);
        assert_eq!(scoped_active_session_id("", false), "");
        let mut scoper = create_group_scoped_records::<i32>(|a, b| a == b);
        let source = BTreeMap::from([("s1".to_string(), 1), ("s2".to_string(), 2), ("s3".to_string(), 3)]);
        let first = scoper.scope(&groups, &source);
        assert_eq!(*first["w1"], BTreeMap::from([("s1".into(), 1), ("s2".into(), 2)]));
        let second = scoper.scope(&groups, &source);
        assert!(Rc::ptr_eq(&first["w1"], &second["w1"]));
        let mut source2 = source.clone();
        source2.insert("s2".into(), 9);
        let third = scoper.scope(&groups, &source2);
        assert!(!Rc::ptr_eq(&second["w1"], &third["w1"]));
        let empty_source = BTreeMap::new();
        let fourth = scoper.scope(&groups, &empty_source);
        assert!(fourth["w1"].is_empty());
    }
}