pub trait ClientVisible {
    fn visibility(&self) -> Option<&[String]>;
}

pub fn is_visible_to_client(visibility: Option<&[String]>, client_kind: Option<&str>) -> bool {
    match (visibility, client_kind) {
        (Some(visibility), Some(client_kind)) => visibility.iter().any(|kind| kind == client_kind),
        _ => true,
    }
}

pub fn filter_listed_sessions<'a, T: ClientVisible>(
    sessions: &'a [T],
    client_kind: Option<&str>,
) -> Vec<&'a T> {
    if client_kind.is_none() {
        return sessions.iter().collect();
    }
    sessions
        .iter()
        .filter(|session| is_visible_to_client(session.visibility(), client_kind))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct S {
        visibility: Option<Vec<String>>,
    }

    impl ClientVisible for S {
        fn visibility(&self) -> Option<&[String]> {
            self.visibility.as_deref()
        }
    }

    #[core::prelude::v1::test]
    fn treats_missing_visibility_or_client_kind_as_visible() {
        assert!(is_visible_to_client(None, Some("tui")));
        assert!(is_visible_to_client(Some(&["desktop".to_string()]), None));
        assert!(is_visible_to_client(Some(&["desktop".to_string(), "tui".to_string()]), Some("tui")));
        assert!(!is_visible_to_client(Some(&["desktop".to_string()]), Some("tui")));
    }

    #[core::prelude::v1::test]
    fn filters_sessions_for_client_kind() {
        let sessions = vec![
            S { visibility: None },
            S { visibility: Some(vec!["desktop".to_string()]) },
            S { visibility: Some(vec!["tui".to_string()]) },
        ];
        assert_eq!(filter_listed_sessions(&sessions, None).len(), 3);
        assert_eq!(filter_listed_sessions(&sessions, Some("tui")).len(), 2);
    }
}