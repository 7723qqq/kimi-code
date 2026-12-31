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

#[derive(Default)]
pub struct DesktopDeviceFsApi;

impl DesktopDeviceFsApi {
    pub fn for_host(host_id: Option<&str>) -> Result<RoutedDeviceFsApi, String> {
        Ok(RoutedDeviceFsApi { api: crate::packages::app_client::src::client::deps::get_device_api(host_id)? })
    }
}

pub struct RoutedDeviceFsApi {
    api: std::sync::Arc<dyn crate::packages::app_client::src::client::deps::KimiWebApi>,
}

impl DeviceFsApi for DesktopDeviceFsApi {
    fn browse_fs(&mut self, path: Option<&str>, aborted: bool) -> Result<FsBrowseResult, String> { Self::for_host(None)?.browse_fs(path, aborted) }
    fn suggest_files_at_roots(&mut self, roots: &[String], query: &str, limit: u32, show_hidden: bool, aborted: bool) -> Result<Vec<FsSuggestionItem>, String> { Self::for_host(None)?.suggest_files_at_roots(roots, query, limit, show_hidden, aborted) }
    fn get_fs_home(&mut self) -> Result<FsHome, String> { Self::for_host(None)?.get_fs_home() }
    fn mkdir_fs(&mut self, path: &str) -> Result<String, String> { Self::for_host(None)?.mkdir_fs(path) }
    fn get_workspace_project_config_dirs(&mut self, root: &str) -> Result<Vec<String>, String> { Self::for_host(None)?.get_workspace_project_config_dirs(root) }
}

impl DeviceFsApi for RoutedDeviceFsApi {
    fn browse_fs(&mut self, path: Option<&str>, aborted: bool) -> Result<FsBrowseResult, String> {
        if aborted { return Err("aborted".into()); }
        let data = self.api.call("browseFs", &serde_json::json!([path]))?;
        Ok(FsBrowseResult { path: data.get("path").and_then(Value::as_str).ok_or("browseFs: missing path")?.into(),
            parent: data.get("parent").and_then(Value::as_str).map(str::to_string),
            entries: data.get("entries").and_then(Value::as_array).cloned().ok_or("browseFs: missing entries")? })
    }
    fn suggest_files_at_roots(&mut self, roots: &[String], query: &str, limit: u32, show_hidden: bool, aborted: bool) -> Result<Vec<FsSuggestionItem>, String> {
        if aborted { return Err("aborted".into()); }
        let data = self.api.call("suggestFilesAtRoots", &serde_json::json!([roots, { "query": query, "limit": limit, "showHidden": show_hidden }]))?;
        data.get("items").and_then(Value::as_array).ok_or("suggestFilesAtRoots: missing items")?.iter().map(|item| Ok(FsSuggestionItem {
            kind: item.get("kind").and_then(Value::as_str).ok_or("suggestFilesAtRoots: missing kind")?.into(),
            path: item.get("path").and_then(Value::as_str).ok_or("suggestFilesAtRoots: missing path")?.into(),
        })).collect()
    }
    fn get_fs_home(&mut self) -> Result<FsHome, String> {
        let data = self.api.call("getFsHome", &serde_json::json!([]))?;
        Ok(FsHome { home: data.get("home").and_then(Value::as_str).ok_or("getFsHome: missing home")?.into(),
            recent_roots: data.get("recentRoots").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() })
    }
    fn mkdir_fs(&mut self, path: &str) -> Result<String, String> {
        self.api.call("mkdirFs", &serde_json::json!([path]))?.get("path").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "mkdirFs: missing path".into())
    }
    fn get_workspace_project_config_dirs(&mut self, root: &str) -> Result<Vec<String>, String> {
        let data = self.api.call("getWorkspaceProjectConfigDirs", &serde_json::json!([root]))?;
        data.as_array().ok_or("getWorkspaceProjectConfigDirs: expected array")?.iter().map(|value| value.as_str().map(str::to_string).ok_or_else(|| "getWorkspaceProjectConfigDirs: expected path".into())).collect()
    }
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