use super::search_highlight::path_search_key;

pub trait WorkspacePickerItem {
    fn name(&self) -> &str;
    fn root(&self) -> &str;
    fn short_path(&self) -> &str;
    fn host_id(&self) -> Option<&str>;
}

pub fn filter_workspaces<'a, T: WorkspacePickerItem>(
    workspaces: &'a [T],
    query: &str,
    host_text: Option<&dyn Fn(&str) -> Vec<String>>,
) -> Vec<&'a T> {
    let normalized = path_search_key(query.trim());
    if normalized.is_empty() {
        return workspaces.iter().collect();
    }
    workspaces
        .iter()
        .filter(|workspace| {
            let extra = match (workspace.host_id(), host_text) {
                (Some(host_id), Some(provider)) => provider(host_id),
                _ => Vec::new(),
            };
            let mut candidates = vec![
                workspace.name().to_string(),
                workspace.root().to_string(),
                workspace.short_path().to_string(),
            ];
            candidates.extend(extra);
            candidates
                .iter()
                .any(|value| path_search_key(value).contains(&normalized))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Workspace {
        name: &'static str,
        root: &'static str,
        short_path: &'static str,
        host_id: Option<&'static str>,
    }

    impl WorkspacePickerItem for Workspace {
        fn name(&self) -> &str {
            self.name
        }
        fn root(&self) -> &str {
            self.root
        }
        fn short_path(&self) -> &str {
            self.short_path
        }
        fn host_id(&self) -> Option<&str> {
            self.host_id
        }
    }

    #[core::prelude::v1::test]
    fn filters_by_normalized_name_path_and_host_text() {
        let workspaces = vec![
            Workspace { name: "Alpha", root: "D:\\Repo\\Alpha", short_path: "D:/Repo/Alpha", host_id: Some("h1") },
            Workspace { name: "Beta", root: "/home/u/beta", short_path: "~/beta", host_id: None },
        ];
        assert_eq!(filter_workspaces(&workspaces, "  ", None).len(), 2);
        assert_eq!(filter_workspaces(&workspaces, "repo\\alpha", None).len(), 1);
        let host = |id: &str| if id == "h1" { vec!["RemoteBox".to_string()] } else { vec![] };
        assert_eq!(filter_workspaces(&workspaces, "remotebox", Some(&host)).len(), 1);
        assert_eq!(filter_workspaces(&workspaces, "remotebox", None).len(), 0);
    }
}