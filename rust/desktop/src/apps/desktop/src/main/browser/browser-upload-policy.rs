//! Ported from apps/desktop/src/main/browser/browser-upload-policy.ts (43 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserUploadPermissionMode {
    Manual,
    Auto,
    Yolo,
    Unrestricted,
}

impl BrowserUploadPermissionMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "auto" => Some(Self::Auto),
            "yolo" => Some(Self::Yolo),
            "unrestricted" => Some(Self::Unrestricted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserUploadContext {
    pub workspace_root: Option<String>,
    pub downloads_directory: String,
    pub home_directory: String,
    pub permission_mode: Option<BrowserUploadPermissionMode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserUploadDecision {
    Ok { path: String, needs_approval: bool },
    Deny { reason: String },
}

fn is_absolute(path: &str) -> bool {
    Path::new(path).is_absolute()
}

/// node:path.relative + the `contains` predicate from the TS module.
pub fn path_contains(root: &str, target: &str) -> bool {
    let root = Path::new(root);
    let target = Path::new(target);
    match target.strip_prefix(root) {
        Ok(relative) => relative.as_os_str().is_empty() || !relative.starts_with(".."),
        Err(_) => false,
    }
}

fn resolved_path(path: &str) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

fn resolved_root(root: Option<&str>) -> Option<PathBuf> {
    let root = root?;
    if root.is_empty() || !is_absolute(root) {
        return None;
    }
    resolved_path(root)
}

/// browser-upload-policy.ts: fileUploadNeedsApproval
pub fn file_upload_needs_approval(path: &str, context: &BrowserUploadContext) -> BrowserUploadDecision {
    if !is_absolute(path) {
        return BrowserUploadDecision::Deny {
            reason: format!("{} is not an absolute path.", json!(path)),
        };
    }
    let Some(resolved) = resolved_path(path) else {
        return BrowserUploadDecision::Deny {
            reason: format!("{} does not exist.", json!(path)),
        };
    };
    let metadata = std::fs::metadata(&resolved).ok();
    if metadata.as_ref().map(|m| !m.is_file()).unwrap_or(true) {
        return BrowserUploadDecision::Deny {
            reason: format!("{} is not a regular file.", json!(path)),
        };
    }
    let workspace_root = resolved_root(context.workspace_root.as_deref());
    let downloads_root = resolved_root(Some(&context.downloads_directory));
    let home_root = resolved_root(Some(&context.home_directory));
    let downloads_is_own_folder = match (&downloads_root, &home_root) {
        (Some(downloads), Some(home)) => !path_contains(&downloads.to_string_lossy(), &home.to_string_lossy()),
        _ => false,
    };
    let mut roots: Vec<Option<PathBuf>> = vec![workspace_root];
    if downloads_is_own_folder {
        roots.push(downloads_root);
    }
    let resolved_text = resolved.to_string_lossy().to_string();
    let trusted = roots
        .iter()
        .flatten()
        .any(|root| path_contains(&root.to_string_lossy(), &resolved_text));
    let auto_approve = matches!(
        context.permission_mode,
        Some(BrowserUploadPermissionMode::Auto) | Some(BrowserUploadPermissionMode::Unrestricted)
    );
    BrowserUploadDecision::Ok { path: resolved_text, needs_approval: !trusted && !auto_approve }
}

pub fn upload_policy_self_checks() -> Result<(), String> {
    let base = std::env::temp_dir().join(format!("kimi-upload-{}", uuid_v4_string()));
    let workspace = base.join("workspace");
    let downloads = base.join("downloads");
    let home = base.join("home");
    std::fs::create_dir_all(&workspace).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&downloads).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let inside = workspace.join("a.txt");
    std::fs::write(&inside, b"x").map_err(|e| e.to_string())?;
    let outside = downloads.join("b.txt");
    std::fs::write(&outside, b"x").map_err(|e| e.to_string())?;
    let context = BrowserUploadContext {
        workspace_root: Some(workspace.to_string_lossy().to_string()),
        downloads_directory: downloads.to_string_lossy().to_string(),
        home_directory: home.to_string_lossy().to_string(),
        permission_mode: None,
    };
    match file_upload_needs_approval(&inside.to_string_lossy(), &context) {
        BrowserUploadDecision::Ok { needs_approval, .. } if !needs_approval => {}
        other => return Err(format!("workspace file: {other:?}")),
    }
    match file_upload_needs_approval(&outside.to_string_lossy(), &context) {
        BrowserUploadDecision::Ok { needs_approval, .. } if !needs_approval => {}
        other => return Err(format!("downloads file: {other:?}")),
    }
    let auto = BrowserUploadContext {
        permission_mode: Some(BrowserUploadPermissionMode::Auto),
        ..context.clone()
    };
    match file_upload_needs_approval(&outside.to_string_lossy(), &auto) {
        BrowserUploadDecision::Ok { needs_approval, .. } if !needs_approval => {}
        other => return Err(format!("auto approve: {other:?}")),
    }
    if !matches!(
        file_upload_needs_approval("relative.txt", &context),
        BrowserUploadDecision::Deny { .. }
    ) {
        return Err("relative path".into());
    }
    let missing = base.join("missing.txt");
    if !matches!(
        file_upload_needs_approval(&missing.to_string_lossy(), &context),
        BrowserUploadDecision::Deny { .. }
    ) {
        return Err("missing file".into());
    }
    if !matches!(
        file_upload_needs_approval(&workspace.to_string_lossy(), &context),
        BrowserUploadDecision::Deny { .. }
    ) {
        return Err("directory is not a file".into());
    }
    let _ = std::fs::remove_dir_all(&base);
    Ok(())
}
