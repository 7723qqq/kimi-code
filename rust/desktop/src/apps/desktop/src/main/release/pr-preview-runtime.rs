//! Port of `apps/desktop/src/main/release/pr-preview-runtime.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::pr_preview::{HostCompatFingerprint, PrPreviewActiveInfo};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrPreviewHostRuntime {
    #[default]
    Gpui,
    Electron,
}

pub fn native_preview_platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

pub fn native_preview_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    }
}

pub const TS_SOURCE: &str = "apps/desktop/src/main/release/pr-preview-runtime.ts";
pub const TS_LINES: usize = 63;
pub const GLOBAL_RUNTIME_KEY: &str = "__KIMI_PR_PREVIEW_RUNTIME__";

#[derive(Clone)]
pub struct PrPreviewRuntimeContext {
    pub bootstrapped: bool,
    pub host_version: String,
    pub host_app_path: String,
    pub host_resources_path: String,
    pub host_compat: HostCompatFingerprint,
    pub bundle_dir: String,
    pub native_dir: Option<String>,
    pub backend_executable: String,
    pub active: PrPreviewActiveInfo,
    pub request_exit: Option<Arc<dyn Fn() -> Result<serde_json::Value, String> + Send + Sync>>,
}

fn runtime_slot() -> &'static Mutex<Option<PrPreviewRuntimeContext>> {
    static SLOT: OnceLock<Mutex<Option<PrPreviewRuntimeContext>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn set_pr_preview_runtime_context(context: Option<PrPreviewRuntimeContext>) {
    *runtime_slot().lock().unwrap() = context;
}

pub fn is_pr_preview_active() -> bool {
    runtime_slot().lock().unwrap().is_some()
}

pub fn get_effective_host_compat(default_compat: HostCompatFingerprint) -> HostCompatFingerprint {
    runtime_slot().lock().unwrap().as_ref().map(|ctx| ctx.host_compat.clone()).unwrap_or(default_compat)
}

pub fn resolve_pr_preview_renderer_dist_root() -> Option<String> {
    let guard = runtime_slot().lock().unwrap();
    let ctx = guard.as_ref()?;
    let dist_dir = join_path(&ctx.bundle_dir, &["desktop-dist"]);
    if Path::new(&join_path(&dist_dir, &["index.html"])).exists() { Some(dist_dir) } else { None }
}

pub fn resolve_pr_preview_native_resource(segments: &[&str]) -> Option<String> {
    let guard = runtime_slot().lock().unwrap();
    let ctx = guard.as_ref()?;
    let native_dir = ctx.native_dir.as_ref()?;
    let candidate = join_path(native_dir, segments);
    if Path::new(&candidate).exists() { Some(candidate) } else { None }
}

pub fn resolve_pr_preview_backend_executable() -> Option<String> {
    let guard = runtime_slot().lock().unwrap();
    let ctx = guard.as_ref()?;
    if Path::new(&ctx.backend_executable).exists() { Some(ctx.backend_executable.clone()) } else { None }
}

fn join_path(base: &str, segments: &[&str]) -> String {
    let sep = if base.contains('\\') || (base.len() >= 2 && base.as_bytes()[1] == b':') { '\\' } else { '/' };
    let mut out = base.trim_end_matches(['/', '\\']).to_string();
    for segment in segments {
        out.push(sep);
        out.push_str(segment.trim_matches(['/', '\\']));
    }
    out
}

pub fn get_pr_preview_runtime_context() -> Option<PrPreviewRuntimeContext> {
    runtime_slot().lock().unwrap_or_else(|poison| poison.into_inner()).clone()
}

#[cfg(test)]
pub fn pr_preview_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static GUARD: OnceLock<Mutex<()>> = OnceLock::new();
    GUARD.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|poison| poison.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compat() -> HostCompatFingerprint {
        HostCompatFingerprint { desktop_version: "1".into(), electron_version: "2".into(), electron_major: 2, node_pty_version: "3".into(), native_source_hash: "4".into(), windows_bash_lock_hash: "5".into(), backend_source_hash: "6".into() }
    }
    fn active() -> PrPreviewActiveInfo {
        PrPreviewActiveInfo { pr: 7, commit_sha: "a".into(), short_sha: "a".into(), branch: "b".into(), title: None, author: None, built_at: "t".into(), activated_at: "t".into(), native_included: false, native_fallback: false }
    }

    #[core::prelude::v1::test]
    fn resolves_preview_paths_and_compat() {
        let _guard = pr_preview_test_guard();
        set_pr_preview_runtime_context(None);
        assert!(get_pr_preview_runtime_context().is_none());
        assert!(!is_pr_preview_active());
        assert_eq!(get_effective_host_compat(compat()).desktop_version, "1");
        assert_eq!(resolve_pr_preview_renderer_dist_root(), None);
        let dir = std::env::temp_dir().join(format!("kimi-preview-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let bundle = dir.join("bundle");
        let dist = bundle.join("desktop-dist");
        let native = dir.join("native");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::create_dir_all(&native).unwrap();
        std::fs::write(dist.join("index.html"), "ok").unwrap();
        std::fs::write(native.join("addon.node"), "ok").unwrap();
        std::fs::write(dir.join("backend"), "ok").unwrap();
        let context = PrPreviewRuntimeContext {
            bootstrapped: true, host_version: "1".into(), host_app_path: dir.to_string_lossy().into(), host_resources_path: dir.to_string_lossy().into(),
            host_compat: compat(), bundle_dir: bundle.to_string_lossy().into(), native_dir: Some(native.to_string_lossy().into()),
            backend_executable: dir.join("backend").to_string_lossy().into(), active: active(),
            request_exit: Some(Arc::new(|| Ok(serde_json::json!({"status": "relaunching"})))),
        };
        set_pr_preview_runtime_context(Some(context));
        assert!(is_pr_preview_active());
        let snapshot = get_pr_preview_runtime_context().unwrap();
        assert_eq!(snapshot.host_version, "1");
        assert_eq!(snapshot.active.pr, 7);
        assert_eq!(snapshot.request_exit.as_ref().unwrap()().unwrap()["status"], "relaunching");
        assert!(resolve_pr_preview_renderer_dist_root().unwrap().ends_with("desktop-dist"));
        assert!(resolve_pr_preview_native_resource(&["addon.node"]).is_some());
        assert!(resolve_pr_preview_native_resource(&["missing.node"]).is_none());
        assert!(resolve_pr_preview_backend_executable().is_some());
        set_pr_preview_runtime_context(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}