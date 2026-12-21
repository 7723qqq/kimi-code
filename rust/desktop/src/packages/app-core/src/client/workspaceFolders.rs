//! Ported from packages/app-core/src/client/workspaceFolders.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceFolder {
    pub path: String,
    pub primary: bool,
}

pub fn workspaceFolders(root: &str, additional_dirs: Option<&[String]>) -> Vec<WorkspaceFolder> {
    if root.is_empty() {
        return Vec::new();
    }
    let mut out = vec![WorkspaceFolder {
        path: root.to_string(),
        primary: true,
    }];
    if let Some(dirs) = additional_dirs {
        out.extend(dirs.iter().map(|path| WorkspaceFolder {
            path: path.clone(),
            primary: false,
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_primary_then_additional_folders() {
        let dirs = vec!["C:/extra".to_string()];
        let folders = workspaceFolders("C:/root", Some(&dirs));
        assert_eq!(folders.len(), 2);
        assert!(folders[0].primary);
        assert!(!folders[1].primary);
        assert!(workspaceFolders("", Some(&dirs)).is_empty());
    }
}