pub trait OpenGroupLike {
    fn session_count(&self) -> usize;
    fn workspace_id(&self) -> &str;
}

pub fn visible_open_groups<'a, T: OpenGroupLike>(
    groups: Vec<&'a T>,
    active_workspace_id: Option<&str>,
    status_tabs: bool,
) -> Vec<&'a T> {
    if !status_tabs {
        return groups;
    }
    groups
        .into_iter()
        .filter(|group| {
            group.session_count() > 0 || active_workspace_id == Some(group.workspace_id())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Group {
        sessions: usize,
        workspace: &'static str,
    }

    impl OpenGroupLike for Group {
        fn session_count(&self) -> usize {
            self.sessions
        }
        fn workspace_id(&self) -> &str {
            self.workspace
        }
    }

    #[core::prelude::v1::test]
    fn keeps_only_non_empty_or_active_groups_when_status_tabs_enabled() {
        let a = Group { sessions: 0, workspace: "a" };
        let b = Group { sessions: 0, workspace: "b" };
        let c = Group { sessions: 2, workspace: "c" };
        let groups = vec![&a, &b, &c];
        let all = visible_open_groups(groups.clone(), Some("b"), false);
        assert_eq!(all.len(), 3);
        let filtered = visible_open_groups(groups, Some("b"), true);
        assert_eq!(filtered.iter().map(|g| g.workspace).collect::<Vec<_>>(), vec!["b", "c"]);
    }
}