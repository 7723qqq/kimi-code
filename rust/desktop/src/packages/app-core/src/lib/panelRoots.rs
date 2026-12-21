use super::root_key::workspaceRootKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelRoots {
    pub root: String,
    pub roots: Vec<String>,
}

pub struct PanelRootSession {
    pub cwd: String,
}

pub struct PanelRootWorkspace {
    pub root: String,
    pub additional_dirs: Vec<String>,
}

pub fn panel_roots(
    session: Option<&PanelRootSession>,
    workspace: Option<&PanelRootWorkspace>,
) -> PanelRoots {
    let Some(workspace) = workspace else {
        let root = session.map(|s| s.cwd.clone()).unwrap_or_default();
        let roots = if root.is_empty() { Vec::new() } else { vec![root.clone()] };
        return PanelRoots { root, roots };
    };
    let root = match session {
        Some(session) if !session.cwd.is_empty() => session.cwd.clone(),
        _ => workspace.root.clone(),
    };
    let mut registered = vec![workspace.root.clone()];
    registered.extend(workspace.additional_dirs.iter().cloned());
    let root_key = workspaceRootKey(&root);
    let reachable: &[String] = if registered.iter().any(|dir| workspaceRootKey(dir) == root_key) {
        &registered
    } else {
        &workspace.additional_dirs
    };
    let mut seen = std::collections::HashSet::new();
    let mut roots = Vec::new();
    for dir in std::iter::once(&root).chain(reachable.iter()) {
        let key = workspaceRootKey(dir);
        if seen.insert(key) {
            roots.push(dir.clone());
        }
    }
    PanelRoots { root, roots }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn uses_session_cwd_without_workspace() {
        let session = PanelRootSession { cwd: "/repo/a".to_string() };
        let result = panel_roots(Some(&session), None);
        assert_eq!(result.root, "/repo/a");
        assert_eq!(result.roots, vec!["/repo/a"]);
        let empty = panel_roots(None, None);
        assert_eq!(empty.root, "");
        assert!(empty.roots.is_empty());
    }

    #[core::prelude::v1::test]
    fn deduplicates_reachable_roots_and_falls_back_to_additional_dirs() {
        let workspace = PanelRootWorkspace {
            root: "/repo/root".to_string(),
            additional_dirs: vec!["/repo/extra".to_string(), "/repo/root".to_string()],
        };
        let session = PanelRootSession { cwd: String::new() };
        let from_workspace = panel_roots(Some(&session), Some(&workspace));
        assert_eq!(from_workspace.root, "/repo/root");
        assert_eq!(from_workspace.roots, vec!["/repo/root", "/repo/extra"]);

        let external = PanelRootSession { cwd: "/outside".to_string() };
        let detached = panel_roots(Some(&external), Some(&workspace));
        assert_eq!(detached.root, "/outside");
        assert_eq!(detached.roots, vec!["/outside", "/repo/extra", "/repo/root"]);
    }
}