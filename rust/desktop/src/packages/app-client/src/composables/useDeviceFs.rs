//! Port of `packages/app-client/src/composables/useDeviceFs.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useDeviceFs.ts";
pub const TS_LINES: usize = 46;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FsBrowseResult {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsSuggestionItem {
    pub kind: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FsHome {
    pub home: String,
    pub recent_roots: Vec<String>,
}

pub trait DeviceFsApi {
    fn browse_fs(&mut self, path: Option<&str>, aborted: bool) -> Result<FsBrowseResult, String>;
    fn suggest_files_at_roots(&mut self, roots: &[String], query: &str, limit: u32, show_hidden: bool, aborted: bool) -> Result<Vec<FsSuggestionItem>, String>;
    fn get_fs_home(&mut self) -> Result<FsHome, String>;
    fn mkdir_fs(&mut self, path: &str) -> Result<String, String>;
    fn get_workspace_project_config_dirs(&mut self, root: &str) -> Result<Vec<String>, String>;
}

pub fn resolve_local_path(root: &str, path: &str) -> String {
    if path.is_empty() {
        return root.to_string();
    }
    if path.starts_with('/') || (path.len() >= 2 && path.as_bytes()[1] == b':') {
        return path.to_string();
    }
    let sep = if root.contains('\\') { '\\' } else { '/' };
    format!("{}{sep}{}", root.trim_end_matches(['/', '\\']), path.trim_start_matches(['/', '\\']))
}

pub fn browse_fs(api: &mut impl DeviceFsApi, path: Option<&str>, aborted: bool, has_host_id: bool) -> Result<FsBrowseResult, ()> {
    match api.browse_fs(path, aborted) {
        Ok(result) => Ok(result),
        Err(e) if has_host_id => Err(()),
        Err(_) => Ok(FsBrowseResult { path: String::new(), parent: None, entries: Vec::new() }),
    }
}

pub fn search_fs(api: &mut impl DeviceFsApi, root: &str, query: &str, aborted: bool) -> Result<Vec<(String, String)>, String> {
    let items = api.suggest_files_at_roots(&[root.to_string()], query, 150, true, aborted)?;
    Ok(items
        .into_iter()
        .filter(|item| item.kind == "directory")
        .map(|item| (resolve_local_path(root, &item.path), item.path))
        .collect())
}

pub fn get_fs_home(api: &mut impl DeviceFsApi) -> FsHome {
    api.get_fs_home().unwrap_or_default()
}

pub fn mkdir_fs(api: &mut impl DeviceFsApi, path: &str) -> Result<String, String> {
    api.mkdir_fs(path)
}

pub fn fetch_workspace_project_config_dirs(
    api: &mut impl DeviceFsApi,
    root: &str,
    log_warn: &impl Fn(&str, &str, &str),
) -> Option<Vec<String>> {
    match api.get_workspace_project_config_dirs(root) {
        Ok(dirs) => Some(dirs),
        Err(error) => {
            log_warn("[kimi-code] getWorkspaceProjectConfigDirs failed for", root, &error);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Api {
        fail: bool,
    }
    impl DeviceFsApi for Api {
        fn browse_fs(&mut self, path: Option<&str>, _: bool) -> Result<FsBrowseResult, String> {
            if self.fail { Err("x".into()) } else { Ok(FsBrowseResult { path: path.unwrap_or("").into(), parent: None, entries: vec![] }) }
        }
        fn suggest_files_at_roots(&mut self, _: &[String], _: &str, _: u32, _: bool, _: bool) -> Result<Vec<FsSuggestionItem>, String> {
            Ok(vec![
                FsSuggestionItem { kind: "directory".into(), path: "sub".into() },
                FsSuggestionItem { kind: "file".into(), path: "f.txt".into() },
            ])
        }
        fn get_fs_home(&mut self) -> Result<FsHome, String> { Err("no home".into()) }
        fn mkdir_fs(&mut self, p: &str) -> Result<String, String> { Ok(p.into()) }
        fn get_workspace_project_config_dirs(&mut self, _: &str) -> Result<Vec<String>, String> { Err("bad".into()) }
    }

    #[core::prelude::v1::test]
    fn handles_fallbacks_and_suggestions() {
        assert_eq!(resolve_local_path("/a", "b/c"), "/a/b/c");
        assert_eq!(resolve_local_path("/a/", "/b"), "/b");
        let mut api = Api { fail: true };
        assert!(browse_fs(&mut api, None, false, true).is_err());
        assert_eq!(browse_fs(&mut api, None, false, false).unwrap(), FsBrowseResult::default());
        let items = search_fs(&mut api, "/root", "s", false).unwrap();
        assert_eq!(items, vec![("/root/sub".to_string(), "sub".to_string())]);
        assert_eq!(get_fs_home(&mut api), FsHome::default());
        let logs = std::cell::RefCell::new(Vec::<String>::new());
        assert!(fetch_workspace_project_config_dirs(&mut api, "/r", &|a, b, c| logs.borrow_mut().push(format!("{a} {b} {c}"))).is_none());
        assert_eq!(logs.borrow()[0], "[kimi-code] getWorkspaceProjectConfigDirs failed for /r bad");
    }
}