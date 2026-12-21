//! Port of packages/app-core/src/lib/sessionRecency.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub trait SessionRecencyItem: Clone {
    fn id(&self) -> &str;
    fn updated_at(&self) -> &str;
}

pub fn insert_session_by_recency<T: SessionRecencyItem>(sessions: &[T], session: T) -> Vec<T> {
    let self_index = sessions.iter().position(|s| s.id() == session.id());
    if let Some(index) = self_index {
        if sessions[index].updated_at() == session.updated_at() {
            return sessions
                .iter()
                .map(|s| if s.id() == session.id() { session.clone() } else { s.clone() })
                .collect();
        }
    }
    let mut rest: Vec<T> = sessions.iter().filter(|s| s.id() != session.id()).cloned().collect();
    let at = rest.iter().position(|s| s.updated_at() < session.updated_at());
    match at {
        None => rest.push(session),
        Some(index) => rest.insert(index, session),
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct Row {
        id: &'static str,
        updated_at: &'static str,
    }

    impl SessionRecencyItem for Row {
        fn id(&self) -> &str {
            self.id
        }

        fn updated_at(&self) -> &str {
            self.updated_at
        }
    }

    #[core::prelude::v1::test]
    fn inserts_descending_by_updated_at() {
        let rows = vec![
            Row { id: "a", updated_at: "2026-01-03" },
            Row { id: "b", updated_at: "2026-01-01" },
        ];
        let next = insert_session_by_recency(&rows, Row { id: "c", updated_at: "2026-01-02" });
        assert_eq!(next.iter().map(|r| r.id).collect::<Vec<_>>(), vec!["a", "c", "b"]);
        let newest = insert_session_by_recency(&next, Row { id: "d", updated_at: "2026-01-04" });
        assert_eq!(newest.iter().map(|r| r.id).collect::<Vec<_>>(), vec!["d", "a", "c", "b"]);
        let updated = insert_session_by_recency(&next, Row { id: "b", updated_at: "2026-01-09" });
        assert_eq!(updated.iter().map(|r| r.id).collect::<Vec<_>>(), vec!["b", "a", "c"]);
    }

    #[core::prelude::v1::test]
    fn replaces_same_timestamp_without_reordering() {
        let rows = vec![Row { id: "a", updated_at: "t1" }, Row { id: "b", updated_at: "t0" }];
        let next = insert_session_by_recency(&rows, Row { id: "a", updated_at: "t1" });
        assert_eq!(next.iter().map(|r| r.id).collect::<Vec<_>>(), vec!["a", "b"]);
    }
}