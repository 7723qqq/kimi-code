//! Port of `apps/desktop/src/main/release/pr-preview.ts` (503 lines).
//!
//! The Electron and event-loop parts become injectable Rust: HTTP goes through
//! the crate's `ConfigFetch` trait, and the app state, runtime context, progress
//! sink, relaunch callback and clock are fields of `PrPreviewServiceDeps`. The
//! async fs calls become blocking ones.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::diagnostics::log;
use crate::apps::desktop::src::main::release::pr_preview_runtime::PrPreviewRuntimeContext;
use crate::apps::desktop::src::main::release::pr_preview_state::{
    inspect_cached_bundles_sync, pr_preview_bundle_dir, pr_preview_bundles_dir,
    pr_preview_staging_dir, read_bundle_manifest_sync, read_persisted_pr_preview_state,
    verify_bundle_files_sync, write_persisted_pr_preview_state, MAX_CACHED_PREVIEW_BUNDLES,
};
use crate::apps::desktop::src::main::release::pr_preview_tgz::{
    extractNpmTarballToDirectory, ExtractTgzOptions,
};
use crate::apps::desktop::src::main::release::release_channel::is_canary_channel_enabled;
use crate::apps::desktop::src::shared::pr_preview::{
    as_pr_preview_active_info, as_pr_preview_manifest, as_pr_preview_rollback_notice,
    pr_preview_backend_executable_name, parse_pr_number_input, HostCompatFingerprint,
    PrPreviewActiveInfo, PrPreviewExitResult, PrPreviewExitStatus, PrPreviewManifest,
    PrPreviewProgress, PrPreviewProgressPhase, PrPreviewRollbackReason, PrPreviewStartFailureCode,
    PrPreviewStartResult, PrPreviewState, PR_PREVIEW_PACKAGE_NAME, PR_PREVIEW_REPO_FULL_NAME,
};
use crate::packages::app_client::src::client::useSessionAdmin::iso_of_ms;
use crate::packages::product::src::client_configs::node::client_configs::{
    ConfigFetch, FetchInit, FetchResponse, ReqwestFetch,
};
use crate::prelude::*;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "apps/desktop/src/main/release/pr-preview.ts";
pub const TS_LINES: usize = 503;

pub const TS_FUNCTIONS: &[&str] = &["getPrPreviewState", "dismissPrPreviewRollbackNotice", "cancelPrPreviewDownload", "startPrPreview", "exitPrPreview"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PrPreviewServiceDeps", "interface"),
    ("getPrPreviewState", "function"),
    ("dismissPrPreviewRollbackNotice", "function"),
    ("cancelPrPreviewDownload", "function"),
    ("startPrPreview", "function"),
    ("exitPrPreview", "function"),
];

pub const GITHUB_API_BASE: &str = "https://api.github.com";
pub const PKG_PR_NEW_BASE: &str = "https://pkg.pr.new";
pub const PROGRESS_THROTTLE_MS: u64 = 80;
pub const REQUEST_TIMEOUT_MS: u64 = 60_000;

/// pr-preview.ts: ResolvedGitHubPull
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedGitHubPull {
    pub pr: u64,
    pub headSha: Option<String>,
    pub branch: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
}

/// pr-preview-state.ts: ManifestCompatibilityResult (the Rust state module
/// never ported checkBundleCompatibility, so it lands here with it).
#[derive(Clone, Debug, PartialEq)]
pub struct ManifestCompatibilityResult {
    pub ok: bool,
    pub code: PrPreviewStartFailureCode,
    pub message: String,
    pub detail: Option<String>,
    pub nativeDir: Option<String>,
    pub nativeIncluded: bool,
    pub nativeFallback: bool,
    pub backendExecutable: Option<String>,
}

/// pr-preview.ts: PrPreviewServiceDeps. Every host dependency is injectable;
/// `None` falls back to the real host exactly where the TS uses its default.
#[derive(Default)]
pub struct PrPreviewServiceDeps {
    pub fetchImpl: Option<Arc<dyn ConfigFetch>>,
    pub userDataDir: Option<String>,
    pub hostVersion: Option<String>,
    pub isPackaged: Option<bool>,
    pub hostCompat: Option<HostCompatFingerprint>,
    pub platform: Option<String>,
    pub arch: Option<String>,
    pub onProgress: Option<Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    pub shouldBlockRelaunch: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    pub triggerRelaunch: Option<Arc<dyn Fn() + Send + Sync>>,
    /// pr-preview-runtime.ts getPrPreviewRuntimeContext(); injectable because
    /// the runtime Rust module exposes no public getter.
    pub runtimeContext: Option<Arc<dyn Fn() -> Option<PrPreviewRuntimeContext> + Send + Sync>>,
    /// Electron `app.getVersion()` / `app.isPackaged` / `app.getPath('userData')`.
    pub appVersion: Option<String>,
    pub appIsPackaged: Option<bool>,
    pub appUserDataDir: Option<String>,
    /// The `__KIMI_HOST_COMPAT__` build default behind getEffectiveHostCompat().
    pub defaultHostCompat: Option<HostCompatFingerprint>,
    /// process.platform / process.arch.
    pub processPlatform: Option<String>,
    pub processArch: Option<String>,
    /// GITHUB_TOKEN / GH_TOKEN.
    pub githubToken: Option<String>,
    pub ghToken: Option<String>,
    /// Date.now().
    pub now: Option<Arc<dyn Fn() -> f64 + Send + Sync>>,
    /// scheduleDesktopRelaunch reads process.argv; inject it for the real fallback.
    pub relaunchArgv: Option<Vec<String>>,
}

struct ResolvedHostDeps {
    fetch_impl: Arc<dyn ConfigFetch>,
    user_data_dir: String,
    host_version: String,
    is_packaged: bool,
    host_compat: HostCompatFingerprint,
    platform: String,
    arch: String,
    on_progress: Option<Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    should_block_relaunch: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    trigger_relaunch: Arc<dyn Fn() + Send + Sync>,
    runtime_context: Option<PrPreviewRuntimeContext>,
    now: Arc<dyn Fn() -> f64 + Send + Sync>,
}

/// HostCompatFingerprint without `Default` in the shared port.
pub fn empty_host_compat() -> HostCompatFingerprint {
    HostCompatFingerprint {
        desktop_version: String::new(),
        electron_version: String::new(),
        electron_major: 0,
        node_pty_version: String::new(),
        native_source_hash: String::new(),
        windows_bash_lock_hash: String::new(),
        backend_source_hash: String::new(),
    }
}

fn env_token(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|value| value.trim().to_string())
}

fn system_now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

fn active_abort_slot() -> &'static Mutex<Option<Arc<AtomicBool>>> {
    static SLOT: OnceLock<Mutex<Option<Arc<AtomicBool>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn lock_abort_slot() -> std::sync::MutexGuard<'static, Option<Arc<AtomicBool>>> {
    active_abort_slot().lock().unwrap_or_else(|poison| poison.into_inner())
}

/// pr-preview.ts: githubHeaders
pub fn github_headers(primary_token: Option<&str>, fallback_token: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("accept".to_string(), "application/vnd.github+json".to_string()),
        ("user-agent".to_string(), "kimi-code-desktop-pr-preview".to_string()),
    ];
    let token = match primary_token {
        Some(token) if !token.is_empty() => Some(token),
        _ => fallback_token,
    };
    if let Some(token) = token {
        headers.push(("authorization".to_string(), format!("Bearer {token}")));
    }
    headers
}

impl PrPreviewServiceDeps {
    /// pr-preview.ts: isPreviewFeatureAvailable
    pub fn is_preview_feature_available(&self) -> bool {
        let runtime = self.runtime();
        let version = self
            .hostVersion
            .clone()
            .or_else(|| runtime.as_ref().map(|ctx| ctx.host_version.clone()))
            .or_else(|| self.appVersion.clone())
            .unwrap_or_default();
        let is_packaged = self.isPackaged.or(self.appIsPackaged).unwrap_or(false);
        is_canary_channel_enabled(&version, is_packaged)
    }

    fn runtime(&self) -> Option<PrPreviewRuntimeContext> {
        self.runtimeContext.as_ref().and_then(|provider| provider())
    }

    fn user_data_dir(&self) -> String {
        self.userDataDir.clone().or_else(|| self.appUserDataDir.clone()).unwrap_or_default()
    }

    fn resolve(&self) -> ResolvedHostDeps {
        let runtime = self.runtime();
        let host_version = self
            .hostVersion
            .clone()
            .or_else(|| runtime.as_ref().map(|ctx| ctx.host_version.clone()))
            .or_else(|| self.appVersion.clone())
            .unwrap_or_default();
        let is_packaged = self.isPackaged.or(self.appIsPackaged).unwrap_or(false);
        let user_data_dir = self.user_data_dir();
        let host_compat = self
            .hostCompat
            .clone()
            .or_else(|| runtime.as_ref().map(|ctx| ctx.host_compat.clone()))
            .or_else(|| self.defaultHostCompat.clone())
            .unwrap_or_else(empty_host_compat);
        let platform = self
            .platform
            .clone()
            .or_else(|| self.processPlatform.clone())
            .unwrap_or_else(|| std::env::consts::OS.to_string());
        let arch = self
            .arch
            .clone()
            .or_else(|| self.processArch.clone())
            .unwrap_or_else(|| std::env::consts::ARCH.to_string());
        let fetch_impl: Arc<dyn ConfigFetch> = self.fetchImpl.clone().unwrap_or_else(|| Arc::new(ReqwestFetch));
        let trigger_relaunch: Arc<dyn Fn() + Send + Sync> = match &self.triggerRelaunch {
            Some(callback) => callback.clone(),
            None => {
                let argv = self.relaunchArgv.clone().unwrap_or_else(|| std::env::args().collect());
                Arc::new(move || crate::app::relaunch::schedule_desktop_relaunch(&argv))
            }
        };
        ResolvedHostDeps {
            fetch_impl,
            user_data_dir,
            host_version,
            is_packaged,
            host_compat,
            platform,
            arch,
            on_progress: self.onProgress.clone(),
            should_block_relaunch: self.shouldBlockRelaunch.clone(),
            trigger_relaunch,
            runtime_context: runtime,
            now: self.now.clone().unwrap_or_else(|| Arc::new(system_now_ms)),
        }
    }
}

/// pr-preview.ts: getPrPreviewState
pub fn getPrPreviewState(deps: &PrPreviewServiceDeps) -> PrPreviewState {
    let runtime = deps.runtime();
    let host_version = deps
        .hostVersion
        .clone()
        .or_else(|| runtime.as_ref().map(|ctx| ctx.host_version.clone()))
        .or_else(|| deps.appVersion.clone())
        .unwrap_or_default();
    if !deps.is_preview_feature_available() {
        return PrPreviewState {
            available: false,
            host_version,
            active: None,
            last_rollback: None,
        };
    }
    let persisted = read_persisted_pr_preview_state(&deps.user_data_dir());
    PrPreviewState {
        available: true,
        host_version,
        active: runtime
            .as_ref()
            .map(|ctx| ctx.active.clone())
            .or_else(|| as_pr_preview_active_info(persisted.get("active").unwrap_or(&Value::Null))),
        last_rollback: as_pr_preview_rollback_notice(persisted.get("lastRollback").unwrap_or(&Value::Null)),
    }
}

/// pr-preview.ts: dismissPrPreviewRollbackNotice
pub fn dismissPrPreviewRollbackNotice(deps: &PrPreviewServiceDeps) {
    if !deps.is_preview_feature_available() {
        return;
    }
    let user_data_dir = deps.user_data_dir();
    let persisted = read_persisted_pr_preview_state(&user_data_dir);
    if persisted.get("lastRollback") == Some(&Value::Null) {
        return;
    }
    let mut next = persisted;
    if let Some(object) = next.as_object_mut() {
        object.insert("lastRollback".to_string(), Value::Null);
    }
    let _ = write_persisted_pr_preview_state(&user_data_dir, &next);
}

/// pr-preview.ts: cancelPrPreviewDownload
pub fn cancelPrPreviewDownload() {
    let mut slot = lock_abort_slot();
    if let Some(flag) = slot.take() {
        flag.store(true, Ordering::SeqCst);
    }
}

fn is_aborted(signal: &AtomicBool) -> bool {
    signal.load(Ordering::SeqCst)
}

fn record_field<'a>(record: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    record?.as_object()?.get(key)
}

fn is_commit_sha(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(7).collect()
}

fn progress(
    on_progress: Option<&Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    pr: u64,
    phase: PrPreviewProgressPhase,
    downloaded_bytes: Option<f64>,
    total_bytes: Option<f64>,
) {
    if let Some(callback) = on_progress {
        callback(&PrPreviewProgress {
            pr,
            phase,
            downloaded_bytes,
            total_bytes,
        });
    }
}

/// pr-preview.ts: the `now - lastEmitAt >= PROGRESS_THROTTLE_MS` guard.
pub fn should_emit_progress(last_emit_at: f64, now: f64) -> bool {
    now - last_emit_at >= PROGRESS_THROTTLE_MS as f64
}

/// pr-preview.ts: resolvePullRequestMetadata. `Err` carries the returned
/// PrPreviewStartResult; `Ok` the resolved pull.
pub fn resolve_pull_request_metadata(
    pr: u64,
    fetch_impl: &dyn ConfigFetch,
    signal: &AtomicBool,
    headers: &[(String, String)],
) -> Result<ResolvedGitHubPull, PrPreviewStartResult> {
    let url = format!("{GITHUB_API_BASE}/repos/{PR_PREVIEW_REPO_FULL_NAME}/pulls/{pr}");
    let init = FetchInit {
        method: "GET".to_string(),
        headers: headers.to_vec(),
        body: String::new(),
        timeout_ms: 0.0,
    };
    let response = match fetch_impl.fetch(&url, &init) {
        Ok(response) => response,
        Err(error) => {
            if is_aborted(signal) {
                return Err(PrPreviewStartResult::Cancelled);
            }
            return Err(PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NetworkError,
                message: "Failed to reach GitHub API".to_string(),
                detail: Some(error),
            });
        }
    };

    if response.status == 404 {
        return Err(PrPreviewStartResult::Error {
            code: PrPreviewStartFailureCode::NotFound,
            message: format!("PR #{pr} does not exist in {PR_PREVIEW_REPO_FULL_NAME}"),
            detail: None,
        });
    }

    if response.status == 403 || response.status == 429 {
        return Ok(ResolvedGitHubPull {
            pr,
            ..Default::default()
        });
    }

    if !response.ok {
        return Err(PrPreviewStartResult::Error {
            code: PrPreviewStartFailureCode::NetworkError,
            message: format!("GitHub API returned HTTP {}", response.status),
            detail: None,
        });
    }

    let data: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    let head = data.get("head");
    let head_repo = record_field(head, "repo");
    let head_full_name = record_field(head_repo, "full_name")
        .and_then(Value::as_str)
        .unwrap_or("");

    if !head_full_name.eq_ignore_ascii_case(PR_PREVIEW_REPO_FULL_NAME) {
        return Err(PrPreviewStartResult::Error {
            code: PrPreviewStartFailureCode::ForkNotAllowed,
            message: "External fork pull requests are blocked for security".to_string(),
            detail: Some(if head_full_name.is_empty() {
                "unknown fork".to_string()
            } else {
                head_full_name.to_string()
            }),
        });
    }

    Ok(ResolvedGitHubPull {
        pr,
        headSha: record_field(head, "sha")
            .and_then(Value::as_str)
            .filter(|sha| is_commit_sha(sha))
            .map(str::to_ascii_lowercase),
        branch: record_field(head, "ref").and_then(Value::as_str).map(str::to_string),
        title: data.get("title").and_then(Value::as_str).map(str::to_string),
        author: record_field(data.get("user"), "login")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

enum TarballDownload {
    Ok { buffer: Vec<u8> },
    Failed { status: Option<u16>, error: Option<String> },
}

/// pr-preview.ts: downloadTarballBuffer. The streaming body is one blocking
/// body; each chunk updates progress under the 80 ms throttle.
pub fn download_tarball_buffer(
    url: &str,
    pr: u64,
    fetch_impl: &dyn ConfigFetch,
    on_progress: Option<&Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    now: &(dyn Fn() -> f64 + Send + Sync),
) -> TarballDownload {
    let init = FetchInit {
        method: "GET".to_string(),
        headers: Vec::new(),
        body: String::new(),
        timeout_ms: 0.0,
    };
    let response: FetchResponse = match fetch_impl.fetch(url, &init) {
        Ok(response) => response,
        Err(error) => {
            return TarballDownload::Failed {
                status: None,
                error: Some(error),
            }
        }
    };

    if !response.ok {
        return TarballDownload::Failed {
            status: Some(response.status),
            error: None,
        };
    }

    let body = response.body;
    let total_bytes = if body.is_empty() { None } else { Some(body.len() as f64) };
    let mut downloaded_bytes = 0usize;
    let mut last_emit_at = 0.0;
    progress(
        on_progress,
        pr,
        PrPreviewProgressPhase::Downloading,
        Some(0.0),
        total_bytes,
    );
    downloaded_bytes += body.len();
    let now = now();
    if should_emit_progress(last_emit_at, now) {
        last_emit_at = now;
        progress(
            on_progress,
            pr,
            PrPreviewProgressPhase::Downloading,
            Some(downloaded_bytes as f64),
            total_bytes,
        );
    }
    progress(
        on_progress,
        pr,
        PrPreviewProgressPhase::Downloading,
        Some(downloaded_bytes as f64),
        total_bytes,
    );
    TarballDownload::Ok { buffer: body }
}

/// pr-preview-state.ts: checkBundleCompatibility (no Rust twin existed).
pub fn check_bundle_compatibility(
    bundle_dir: &Path,
    manifest: &PrPreviewManifest,
    host_compat: &HostCompatFingerprint,
    platform: &str,
    arch: &str,
) -> ManifestCompatibilityResult {
    let failure = |code: PrPreviewStartFailureCode, message: &str, detail: Option<String>| {
        ManifestCompatibilityResult {
            ok: false,
            code,
            message: message.to_string(),
            detail,
            nativeDir: None,
            nativeIncluded: false,
            nativeFallback: false,
            backendExecutable: None,
        }
    };
    let expected_repo = PR_PREVIEW_REPO_FULL_NAME.to_ascii_lowercase();
    if manifest.repo.to_ascii_lowercase() != expected_repo || manifest.head_repo.to_ascii_lowercase() != expected_repo {
        return failure(
            PrPreviewStartFailureCode::ForkNotAllowed,
            "External fork pull requests cannot be previewed",
            Some(format!("{} -> {}", manifest.head_repo, manifest.repo)),
        );
    }
    if manifest.electron_major != host_compat.electron_major {
        return failure(
            PrPreviewStartFailureCode::IncompatibleAbi,
            "Electron runtime version is incompatible with this Canary build",
            Some(format!(
                "Canary Electron {} vs PR Electron {}",
                host_compat.electron_version, manifest.electron_version
            )),
        );
    }
    if manifest.node_pty_version != host_compat.node_pty_version {
        return failure(
            PrPreviewStartFailureCode::IncompatibleAbi,
            "Native terminal dependency (node-pty) changed in this PR",
            Some(format!(
                "Canary node-pty {} vs PR node-pty {}",
                host_compat.node_pty_version, manifest.node_pty_version
            )),
        );
    }
    if !verify_bundle_files_sync(bundle_dir) {
        return failure(
            PrPreviewStartFailureCode::CorruptBundle,
            "Preview bundle is missing required entry files",
            None,
        );
    }

    let target_key = format!("{platform}-{arch}");
    if !manifest.backend_platforms.iter().any(|entry| entry == &target_key) {
        return failure(
            PrPreviewStartFailureCode::IncompatibleAbi,
            "Preview bundle does not include a backend executable for this platform",
            Some(format!("No {target_key} backend in bundle")),
        );
    }
    let backend_executable = bundle_dir
        .join("backend")
        .join(&target_key)
        .join(pr_preview_backend_executable_name(platform))
        .to_string_lossy()
        .into_owned();
    if !Path::new(&backend_executable).exists() {
        return failure(
            PrPreviewStartFailureCode::CorruptBundle,
            "Preview bundle is missing its backend executable",
            Some(format!("Missing backend executable for {target_key}")),
        );
    }

    let compatible = ManifestCompatibilityResult {
        ok: true,
        code: PrPreviewStartFailureCode::Unavailable,
        message: String::new(),
        detail: None,
        nativeDir: None,
        nativeIncluded: false,
        nativeFallback: false,
        backendExecutable: Some(backend_executable.clone()),
    };
    if platform == "linux" || manifest.native_source_hash == host_compat.native_source_hash {
        return compatible;
    }

    let candidate_native_dir = bundle_dir.join("native").join(&target_key).to_string_lossy().into_owned();
    if manifest.native_platforms.iter().any(|entry| entry == &target_key) && Path::new(&candidate_native_dir).exists() {
        return ManifestCompatibilityResult {
            nativeDir: Some(candidate_native_dir),
            nativeIncluded: true,
            ..compatible
        };
    }

    ManifestCompatibilityResult {
        nativeFallback: true,
        ..compatible
    }
}

/// pr-preview-state.ts: pruneCachedBundlesSync(userDataDir, keepShas, maxTotal).
/// The Rust state module's prune takes no keep set and does not sort by mtime,
/// so the faithful variant lives here.
pub fn prune_cached_bundles_keeping(user_data_dir: &str, keep_shas: &[String], max_total: usize) -> (usize, i64) {
    let staging_root = pr_preview_staging_dir(user_data_dir);
    if staging_root.exists() {
        let _ = std::fs::remove_dir_all(&staging_root);
    }

    let mut bundles = inspect_cached_bundles_sync(user_data_dir);
    bundles.sort_by(|a, b| b.2.cmp(&a.2));
    let pinned_count = bundles.iter().filter(|bundle| keep_shas.contains(&bundle.0)).count();
    let max_non_pinned = max_total.saturating_sub(pinned_count);
    let mut kept_non_pinned = 0usize;
    let mut removed_count = 0usize;
    let mut freed_bytes = 0i64;

    for (sha, path, _, bytes) in bundles {
        if keep_shas.contains(&sha) {
            continue;
        }
        if kept_non_pinned < max_non_pinned {
            kept_non_pinned += 1;
            continue;
        }
        if std::fs::remove_dir_all(&path).is_ok() {
            removed_count += 1;
            freed_bytes += bytes;
        }
    }
    (removed_count, freed_bytes)
}

fn start_result_error(
    code: PrPreviewStartFailureCode,
    message: impl Into<String>,
    detail: Option<String>,
) -> PrPreviewStartResult {
    PrPreviewStartResult::Error {
        code,
        message: message.into(),
        detail,
    }
}

/// pr-preview.ts: startPrPreview
pub fn startPrPreview(raw_input: &str, deps: &PrPreviewServiceDeps) -> PrPreviewStartResult {
    if !deps.is_preview_feature_available() {
        return PrPreviewStartResult::Unavailable;
    }

    let Some(pr) = parse_pr_number_input(raw_input) else {
        return start_result_error(
            PrPreviewStartFailureCode::InvalidPr,
            "Enter a valid PR number or MoonshotAI/kimi-code pull request URL",
            None,
        );
    };

    cancelPrPreviewDownload();
    let signal = Arc::new(AtomicBool::new(false));
    *lock_abort_slot() = Some(signal.clone());

    let host = deps.resolve();
    let emit_progress = host.on_progress.clone();
    let headers = github_headers(
        deps.githubToken.as_deref().or(env_token("GITHUB_TOKEN").as_deref()),
        deps.ghToken.as_deref().or(env_token("GH_TOKEN").as_deref()),
    );

    let outcome = (|| -> PrPreviewStartResult {
        progress(emit_progress.as_ref(), pr, PrPreviewProgressPhase::Resolving, None, None);
        let pull = match resolve_pull_request_metadata(pr, host.fetch_impl.as_ref(), &signal, &headers) {
            Ok(pull) => pull,
            Err(result) => return result,
        };

        let mut final_bundle_dir: Option<String> = None;

        if let Some(head_sha) = pull.headSha.as_deref() {
            if let Ok(cached_dir) = pr_preview_bundle_dir(&host.user_data_dir, head_sha) {
                if let Some(cached_manifest_raw) = read_bundle_manifest_sync(&cached_dir) {
                    if let Some(cached_manifest) = as_pr_preview_manifest(&cached_manifest_raw) {
                        if cached_manifest.pr == pr {
                            let cached_compat = check_bundle_compatibility(
                                &cached_dir,
                                &cached_manifest,
                                &host.host_compat,
                                &host.platform,
                                &host.arch,
                            );
                            if cached_compat.ok {
                                final_bundle_dir = Some(cached_dir.to_string_lossy().into_owned());
                            }
                        }
                    }
                }
            }
        }

        if final_bundle_dir.is_none() {
            let reference = pull.headSha.clone().unwrap_or_else(|| pr.to_string());
            let tarball_url = format!("{PKG_PR_NEW_BASE}/{PR_PREVIEW_REPO_FULL_NAME}/{PR_PREVIEW_PACKAGE_NAME}@{reference}");
            let download =
                download_tarball_buffer(&tarball_url, pr, host.fetch_impl.as_ref(), emit_progress.as_ref(), host.now.as_ref());

            if is_aborted(&signal) {
                return PrPreviewStartResult::Cancelled;
            }

            let downloaded = match download {
                TarballDownload::Ok { buffer } => buffer,
                TarballDownload::Failed { status, error } => {
                    if status == Some(404) {
                        return start_result_error(
                            PrPreviewStartFailureCode::ArtifactNotReady,
                            format!("Preview bundle for PR #{pr} is not ready yet"),
                            pull.headSha.as_deref().map(short_sha),
                        );
                    }
                    return start_result_error(
                        PrPreviewStartFailureCode::NetworkError,
                        match status {
                            Some(status) => format!("Failed to download preview bundle (HTTP {status})"),
                            None => "Failed to download preview bundle".to_string(),
                        },
                        error,
                    );
                }
            };

            progress(emit_progress.as_ref(), pr, PrPreviewProgressPhase::Extracting, None, None);
            let stage_dir = pr_preview_staging_dir(&host.user_data_dir)
                .join(uuid_v4_string())
                .to_string_lossy()
                .into_owned();
            let stage_outcome: Result<String, PrPreviewStartResult> = (|| {
                extractNpmTarballToDirectory(&downloaded, &stage_dir, &ExtractTgzOptions::default()).map_err(|error| {
                    start_result_error(
                        PrPreviewStartFailureCode::CorruptBundle,
                        "Failed to unpack PR preview bundle",
                        Some(error),
                    )
                })?;
                progress(emit_progress.as_ref(), pr, PrPreviewProgressPhase::Verifying, None, None);
                let manifest = read_bundle_manifest_sync(&Path::new(&stage_dir))
                    .as_ref()
                    .and_then(as_pr_preview_manifest);
                let Some(manifest) = manifest else {
                    return Err(start_result_error(
                        PrPreviewStartFailureCode::CorruptBundle,
                        "Downloaded preview package does not contain a valid manifest.json",
                        None,
                    ));
                };
                if manifest.pr != pr {
                    return Err(start_result_error(
                        PrPreviewStartFailureCode::CorruptBundle,
                        format!("Bundle PR mismatch (expected #{pr}, got #{})", manifest.pr),
                        None,
                    ));
                }
                if let Some(head_sha) = pull.headSha.as_deref() {
                    if manifest.commit_sha != head_sha {
                        return Err(start_result_error(
                            PrPreviewStartFailureCode::CorruptBundle,
                            format!(
                                "Bundle commit SHA mismatch (expected {}, got {})",
                                short_sha(head_sha),
                                short_sha(&manifest.commit_sha)
                            ),
                            None,
                        ));
                    }
                }
                let compat = check_bundle_compatibility(
                    &Path::new(&stage_dir),
                    &manifest,
                    &host.host_compat,
                    &host.platform,
                    &host.arch,
                );
                if !compat.ok {
                    return Err(start_result_error(compat.code, compat.message, compat.detail));
                }

                std::fs::create_dir_all(pr_preview_bundles_dir(&host.user_data_dir)).map_err(|error| {
                    start_result_error(
                        PrPreviewStartFailureCode::CorruptBundle,
                        "Failed to unpack PR preview bundle",
                        Some(error.to_string()),
                    )
                })?;
                let dest_dir = pr_preview_bundle_dir(&host.user_data_dir, &manifest.commit_sha).map_err(|error| {
                    start_result_error(
                        PrPreviewStartFailureCode::CorruptBundle,
                        "Failed to unpack PR preview bundle",
                        Some(error),
                    )
                })?;
                if dest_dir.exists() {
                    std::fs::remove_dir_all(&dest_dir).map_err(|error| {
                        start_result_error(
                            PrPreviewStartFailureCode::CorruptBundle,
                            "Failed to unpack PR preview bundle",
                            Some(error.to_string()),
                        )
                    })?;
                }
                std::fs::rename(&stage_dir, &dest_dir).map_err(|error| {
                    start_result_error(
                        PrPreviewStartFailureCode::CorruptBundle,
                        "Failed to unpack PR preview bundle",
                        Some(error.to_string()),
                    )
                })?;
                Ok(dest_dir.to_string_lossy().into_owned())
            })();
            let _ = std::fs::remove_dir_all(&stage_dir);
            match stage_outcome {
                Ok(dest_dir) => final_bundle_dir = Some(dest_dir),
                Err(result) => return result,
            }
        }

        let final_bundle_dir = final_bundle_dir.unwrap_or_default();
        let final_manifest = read_bundle_manifest_sync(&Path::new(&final_bundle_dir))
            .as_ref()
            .and_then(as_pr_preview_manifest);
        let Some(final_manifest) = final_manifest else {
            return start_result_error(
                PrPreviewStartFailureCode::CorruptBundle,
                "Verified preview bundle manifest disappeared unexpectedly",
                None,
            );
        };
        let final_compat = check_bundle_compatibility(
            &Path::new(&final_bundle_dir),
            &final_manifest,
            &host.host_compat,
            &host.platform,
            &host.arch,
        );
        if !final_compat.ok {
            return start_result_error(final_compat.code, final_compat.message, final_compat.detail);
        }

        if let Some(should_block) = &host.should_block_relaunch {
            if should_block() {
                return PrPreviewStartResult::Cancelled;
            }
        }

        let active_info = PrPreviewActiveInfo {
            pr: final_manifest.pr,
            commit_sha: final_manifest.commit_sha.clone(),
            short_sha: short_sha(&final_manifest.commit_sha),
            branch: pull.branch.clone().unwrap_or_else(|| final_manifest.branch.clone()),
            title: pull.title.clone().or_else(|| final_manifest.title.clone()),
            author: pull.author.clone(),
            built_at: final_manifest.built_at.clone(),
            activated_at: iso_of_ms((host.now)() as i64),
            native_included: final_compat.nativeIncluded,
            native_fallback: final_compat.nativeFallback,
        };

        if let Err(error) = write_persisted_pr_preview_state(
            &host.user_data_dir,
            &json!({
                "schemaVersion": 1,
                "active": {
                    "pr": active_info.pr,
                    "commitSha": active_info.commit_sha,
                    "shortSha": active_info.short_sha,
                    "branch": active_info.branch,
                    "title": active_info.title,
                    "author": active_info.author,
                    "builtAt": active_info.built_at,
                    "activatedAt": active_info.activated_at,
                    "nativeIncluded": active_info.native_included,
                    "nativeFallback": active_info.native_fallback,
                },
                "bootFailures": 0,
                "lastRollback": null,
            }),
        ) {
            log::error("[kimi-desktop] failed to start PR preview", Some(&error));
            return start_result_error(PrPreviewStartFailureCode::NetworkError, error, None);
        }

        prune_cached_bundles_keeping(
            &host.user_data_dir,
            &[active_info.commit_sha.clone()],
            MAX_CACHED_PREVIEW_BUNDLES,
        );
        progress(emit_progress.as_ref(), pr, PrPreviewProgressPhase::Ready, None, None);
        (host.trigger_relaunch)();
        PrPreviewStartResult::Relaunching(active_info)
    })();

    {
        let mut slot = lock_abort_slot();
        if slot.as_ref().is_some_and(|active| Arc::ptr_eq(active, &signal)) {
            *slot = None;
        }
    }
    outcome
}

/// pr-preview.ts: exitPrPreview
pub fn exitPrPreview(deps: &PrPreviewServiceDeps) -> PrPreviewExitResult {
    if !deps.is_preview_feature_available() {
        return PrPreviewExitResult {
            status: PrPreviewExitStatus::Unavailable,
            error: None,
        };
    }
    let host = deps.resolve();
    let persisted = read_persisted_pr_preview_state(&host.user_data_dir);
    let persisted_active = as_pr_preview_active_info(persisted.get("active").unwrap_or(&Value::Null));
    if host.runtime_context.is_none() && persisted_active.is_none() {
        return PrPreviewExitResult {
            status: PrPreviewExitStatus::Noop,
            error: None,
        };
    }
    if let Some(should_block) = &host.should_block_relaunch {
        if should_block() {
            return PrPreviewExitResult {
                status: PrPreviewExitStatus::Cancelled,
                error: None,
            };
        }
    }
    if let Err(error) = write_persisted_pr_preview_state(
        &host.user_data_dir,
        &json!({
            "schemaVersion": 1,
            "active": null,
            "bootFailures": 0,
            "lastRollback": null,
        }),
    ) {
        return PrPreviewExitResult {
            status: PrPreviewExitStatus::Error,
            error: Some(error),
        };
    }
    (host.trigger_relaunch)();
    PrPreviewExitResult {
        status: PrPreviewExitStatus::Relaunching,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::main::release::pr_preview_runtime::{
        get_effective_host_compat, set_pr_preview_runtime_context,
    };
    use crate::apps::desktop::src::main::release::pr_preview_state::{
        pr_preview_root_dir, pr_preview_state_path,
    };
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    use std::sync::atomic::AtomicUsize;
    use std::sync::MutexGuard;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    /// The module slots (abort signal, runtime context) are process-global.
    fn guard() -> MutexGuard<'static, ()> {
        static GUARD: OnceLock<Mutex<()>> = OnceLock::new();
        GUARD.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|poison| poison.into_inner())
    }

    fn temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kimi-pr-preview-service-{label}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn compat() -> HostCompatFingerprint {
        HostCompatFingerprint {
            desktop_version: "1.0.0".into(),
            electron_version: "30.0.0".into(),
            electron_major: 30,
            node_pty_version: "1.0.0".into(),
            native_source_hash: "native-hash".into(),
            windows_bash_lock_hash: "bash-hash".into(),
            backend_source_hash: "backend-hash".into(),
        }
    }

    fn manifest() -> PrPreviewManifest {
        PrPreviewManifest {
            schema_version: 1,
            repo: "MoonshotAI/kimi-code".into(),
            head_repo: "MoonshotAI/kimi-code".into(),
            pr: 42,
            commit_sha: SHA.into(),
            branch: "feat".into(),
            title: Some("Manifest title".into()),
            built_at: "2026-01-01T00:00:00.000Z".into(),
            desktop_version: "1.0.0".into(),
            electron_version: "30.0.0".into(),
            electron_major: 30,
            node_pty_version: "1.0.0".into(),
            native_source_hash: "native-hash".into(),
            native_platforms: vec!["win32-x64".into()],
            windows_bash_lock_hash: "bash-hash".into(),
            backend_source_hash: "backend-hash".into(),
            backend_platforms: vec!["win32-x64".into(), "linux-x64".into()],
        }
    }

    fn manifest_json(pr: u64) -> Value {
        json!({
            "schemaVersion": 1, "repo": "MoonshotAI/kimi-code", "headRepo": "MoonshotAI/kimi-code",
            "pr": pr, "commitSha": SHA, "branch": "feat", "title": "Manifest title",
            "builtAt": "2026-01-01T00:00:00.000Z", "desktopVersion": "1.0.0", "electronVersion": "30.0.0",
            "electronMajor": 30, "nodePtyVersion": "1.0.0", "nativeSourceHash": "native-hash",
            "nativePlatforms": ["win32-x64"], "windowsBashLockHash": "bash-hash",
            "backendSourceHash": "backend-hash", "backendPlatforms": ["win32-x64", "linux-x64"]
        })
    }

    fn active_json(pr: u64) -> Value {
        json!({
            "pr": pr, "commitSha": SHA, "shortSha": "0123456", "branch": "b",
            "builtAt": "t1", "activatedAt": "t2", "nativeIncluded": false, "nativeFallback": false
        })
    }

    fn active_info(pr: u64) -> PrPreviewActiveInfo {
        PrPreviewActiveInfo {
            pr,
            commit_sha: SHA.into(),
            short_sha: "0123456".into(),
            branch: "b".into(),
            title: None,
            author: None,
            built_at: "t".into(),
            activated_at: "t".into(),
            native_included: false,
            native_fallback: false,
        }
    }

    fn runtime_context(host_version: &str, active: PrPreviewActiveInfo) -> PrPreviewRuntimeContext {
        PrPreviewRuntimeContext {
            bootstrapped: true,
            host_version: host_version.into(),
            host_app_path: String::new(),
            host_resources_path: String::new(),
            host_compat: compat(),
            bundle_dir: String::new(),
            native_dir: None,
            backend_executable: String::new(),
            active,
            request_exit: None,
        }
    }

    /// The four required entry files plus the backend executable.
    fn write_bundle(root: &Path, manifest_value: &Value) {
        std::fs::create_dir_all(root.join("out")).unwrap();
        std::fs::create_dir_all(root.join("desktop-dist")).unwrap();
        std::fs::create_dir_all(root.join("backend").join("win32-x64")).unwrap();
        std::fs::write(root.join("manifest.json"), manifest_value.to_string()).unwrap();
        std::fs::write(root.join("out/main.cjs"), "x").unwrap();
        std::fs::write(root.join("out/preload.cjs"), "x").unwrap();
        std::fs::write(root.join("desktop-dist/index.html"), "x").unwrap();
        std::fs::write(root.join("backend").join("win32-x64").join("kimi-desktop-backend.exe"), "x").unwrap();
        // Other platforms need their own backend file for the target-key check.
        std::fs::create_dir_all(root.join("backend").join("linux-x64")).unwrap();
        std::fs::write(root.join("backend").join("linux-x64").join("kimi-desktop-backend"), "x").unwrap();
    }

    fn tar_header(name: &str, size: usize) -> [u8; 512] {
        let mut block = [0u8; 512];
        let name_bytes = name.as_bytes();
        block[..name_bytes.len()].copy_from_slice(name_bytes);
        block[100..108].copy_from_slice(format!("{:07o}\0", 0o644).as_bytes());
        block[124..136].copy_from_slice(format!("{:011o}\0", size).as_bytes());
        block[156] = b'0';
        block
    }

    fn push_tar_entry(tar: &mut Vec<u8>, name: &str, content: &[u8]) {
        tar.extend_from_slice(&tar_header(name, content.len()));
        tar.extend_from_slice(content);
        let pad = (512 - content.len() % 512) % 512;
        tar.extend(std::iter::repeat(0u8).take(pad));
    }

    /// A gzipped npm tarball carrying the manifest and every entry file.
    fn bundle_tgz(manifest_value: &Value) -> Vec<u8> {
        let mut tar = Vec::new();
        push_tar_entry(&mut tar, "package/manifest.json", manifest_value.to_string().as_bytes());
        push_tar_entry(&mut tar, "package/out/main.cjs", b"x");
        push_tar_entry(&mut tar, "package/out/preload.cjs", b"x");
        push_tar_entry(&mut tar, "package/desktop-dist/index.html", b"x");
        push_tar_entry(&mut tar, "package/backend/win32-x64/kimi-desktop-backend.exe", b"x");
        tar.extend_from_slice(&[0u8; 1024]);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&tar).unwrap();
        encoder.finish().unwrap()
    }

    #[derive(Default)]
    struct StubFetch {
        responses: std::sync::Mutex<Vec<(String, Result<FetchResponse, String>)>>,
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl StubFetch {
        fn push(&self, url_part: &str, response: Result<FetchResponse, String>) {
            self.responses.lock().unwrap().push((url_part.to_string(), response));
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl ConfigFetch for StubFetch {
        fn fetch(&self, url: &str, _init: &FetchInit) -> Result<FetchResponse, String> {
            self.calls.lock().unwrap().push(url.to_string());
            let mut responses = self.responses.lock().unwrap();
            let index = responses
                .iter()
                .position(|(part, _)| url.contains(part.as_str()))
                .expect("unexpected fetch");
            responses.remove(index).1
        }
    }

    fn response(status: u16, body: &str) -> FetchResponse {
        FetchResponse {
            ok: (200..300).contains(&status),
            status,
            body: body.as_bytes().to_vec(),
        }
    }

    fn tarball_response(tgz: Vec<u8>) -> FetchResponse {
        FetchResponse {
            ok: true,
            status: 200,
            body: tgz,
        }
    }

    fn pull_response(sha: &str, full_name: &str) -> FetchResponse {
        response(
            200,
            &json!({"head": {"sha": sha, "ref": "feat", "repo": {"full_name": full_name}}, "title": "Remote title", "user": {"login": "author"}}).to_string(),
        )
    }

    fn base_deps(dir: &Path) -> PrPreviewServiceDeps {
        PrPreviewServiceDeps {
            userDataDir: Some(dir.to_string_lossy().into_owned()),
            hostVersion: Some("1.2.3-canary.1".into()),
            isPackaged: Some(true),
            hostCompat: Some(compat()),
            platform: Some("win32".into()),
            arch: Some("x64".into()),
            now: Some(Arc::new(|| 0.0)),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn github_headers_prefer_the_primary_token() {
        let headers = github_headers(None, None);
        assert_eq!(headers.len(), 2);
        assert_eq!(headers[0], ("accept".to_string(), "application/vnd.github+json".to_string()));
        assert_eq!(headers[1], ("user-agent".to_string(), "kimi-code-desktop-pr-preview".to_string()));
        assert_eq!(github_headers(Some("primary"), Some("fallback"))[2].1, "Bearer primary");
        assert_eq!(github_headers(Some(""), Some("fallback"))[2].1, "Bearer fallback");
        // A blank primary token is truthy in JS, so it wins over the fallback.
        assert_eq!(github_headers(Some(" "), Some("fallback"))[2].1, "Bearer  ");
        assert_eq!(github_headers(Some(""), None).len(), 2);
    }

    #[core::prelude::v1::test]
    fn feature_availability_follows_the_canary_channel() {
        let mut deps = PrPreviewServiceDeps {
            hostVersion: Some("1.2.3".into()),
            isPackaged: Some(true),
            ..Default::default()
        };
        assert!(!deps.is_preview_feature_available());
        deps.isPackaged = Some(false);
        assert!(deps.is_preview_feature_available());
        deps.isPackaged = Some(true);
        deps.hostVersion = Some("1.2.3-canary.4".into());
        assert!(deps.is_preview_feature_available());
    }

    #[core::prelude::v1::test]
    fn state_is_unavailable_off_canary_and_reads_persisted_state_on_canary() {
        let _guard = guard();
        let dir = temp_dir("state");
        let mut deps = base_deps(&dir);
        deps.hostVersion = Some("1.2.3".into());
        let state = getPrPreviewState(&deps);
        assert!(!state.available);
        assert_eq!(state.host_version, "1.2.3");
        assert_eq!(state.active, None);
        assert_eq!(state.last_rollback, None);

        deps.hostVersion = Some("1.2.3-canary.1".into());
        let state = getPrPreviewState(&deps);
        assert!(state.available);
        assert_eq!(state.active, None);
        let user_data = deps.userDataDir.clone().unwrap();
        std::fs::create_dir_all(pr_preview_root_dir(&user_data)).unwrap();
        std::fs::write(
            pr_preview_state_path(&user_data),
            json!({
                "schemaVersion": 1,
                "active": active_json(7),
                "bootFailures": 0,
                "lastRollback": {
                    "pr": 7, "commitSha": SHA, "shortSha": "0123456", "branch": "b",
                    "reason": "boot-error", "rolledBackAt": "t3"
                }
            })
            .to_string(),
        )
        .unwrap();
        let state = getPrPreviewState(&deps);
        assert_eq!(state.active.unwrap().pr, 7);
        assert_eq!(state.last_rollback.unwrap().reason, PrPreviewRollbackReason::BootError);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn state_prefers_the_runtime_active_info_and_host_version() {
        let _guard = guard();
        let dir = temp_dir("runtime-state");
        let mut deps = base_deps(&dir);
        deps.hostVersion = None;
        // The runtime context carries the canary version the availability gate reads.
        deps.runtimeContext = Some(Arc::new(|| Some(runtime_context("1.2.3-canary.1", active_info(9)))));
        let state = getPrPreviewState(&deps);
        assert_eq!(state.host_version, "1.2.3-canary.1");
        assert_eq!(state.active.unwrap().pr, 9);

        // The slot itself round-trips through the runtime module's real getter.
        set_pr_preview_runtime_context(Some(runtime_context("slot-version", active_info(3))));
        assert_eq!(get_effective_host_compat(empty_host_compat()).desktop_version, "1.0.0");
        set_pr_preview_runtime_context(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn dismiss_clears_only_an_existing_rollback_notice() {
        let _guard = guard();
        let dir = temp_dir("dismiss");
        let deps = base_deps(&dir);
        let user_data = deps.userDataDir.clone().unwrap();
        std::fs::create_dir_all(pr_preview_root_dir(&user_data)).unwrap();
        write_persisted_pr_preview_state(
            &user_data,
            &json!({"schemaVersion": 1, "active": null, "bootFailures": 2, "lastRollback": {
                "pr": 7, "commitSha": SHA, "shortSha": "0123456", "branch": "b",
                "reason": "boot-error", "rolledBackAt": "t3"
            }}),
        )
        .unwrap();
        dismissPrPreviewRollbackNotice(&deps);
        let persisted = read_persisted_pr_preview_state(&user_data);
        assert_eq!(persisted.get("lastRollback"), Some(&Value::Null));
        assert_eq!(persisted.get("bootFailures").and_then(Value::as_i64), Some(2));

        // Off canary the notice is left alone.
        let mut stable = base_deps(&dir);
        stable.hostVersion = Some("1.2.3".into());
        write_persisted_pr_preview_state(
            &user_data,
            &json!({"schemaVersion": 1, "active": null, "bootFailures": 0, "lastRollback": {"reason": "x"}}),
        )
        .unwrap();
        dismissPrPreviewRollbackNotice(&stable);
        assert!(read_persisted_pr_preview_state(&user_data).get("lastRollback").is_some_and(|v| !v.is_null()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn cancel_sets_and_clears_the_active_signal() {
        let _guard = guard();
        cancelPrPreviewDownload();
        let flag = Arc::new(AtomicBool::new(false));
        *lock_abort_slot() = Some(flag.clone());
        cancelPrPreviewDownload();
        assert!(flag.load(Ordering::SeqCst));
        assert!(lock_abort_slot().is_none());
    }

    #[core::prelude::v1::test]
    fn progress_throttle_matches_the_80ms_window() {
        assert!(!should_emit_progress(0.0, 79.0));
        assert!(should_emit_progress(0.0, 80.0));
        assert!(should_emit_progress(1_000.0, 1_081.0));
        // 80.5ms elapsed is past the 80ms window.
        assert!(should_emit_progress(1_000.0, 1_080.5));
        assert!(!should_emit_progress(1_000.0, 1_079.5));
    }

    #[core::prelude::v1::test]
    fn compatibility_rejects_forks_abi_mismatches_and_missing_backend() {
        let _guard = guard();
        let dir = temp_dir("compat");
        write_bundle(&dir, &manifest_json(42));
        let host = compat();
        assert!(check_bundle_compatibility(&dir, &manifest(), &host, "win32", "x64").ok);

        let mut forked = manifest();
        forked.head_repo = "someone/kimi-code".into();
        let result = check_bundle_compatibility(&dir, &forked, &host, "win32", "x64");
        assert_eq!(result.code, PrPreviewStartFailureCode::ForkNotAllowed);
        assert_eq!(result.detail.as_deref(), Some("someone/kimi-code -> MoonshotAI/kimi-code"));

        let mut wrong_electron = manifest();
        wrong_electron.electron_version = "31.0.0".into();
        wrong_electron.electron_major = 31;
        let result = check_bundle_compatibility(&dir, &wrong_electron, &host, "win32", "x64");
        assert_eq!(result.code, PrPreviewStartFailureCode::IncompatibleAbi);
        assert_eq!(result.message, "Electron runtime version is incompatible with this Canary build");

        let mut wrong_pty = manifest();
        wrong_pty.node_pty_version = "2.0.0".into();
        let result = check_bundle_compatibility(&dir, &wrong_pty, &host, "win32", "x64");
        assert_eq!(result.code, PrPreviewStartFailureCode::IncompatibleAbi);
        assert_eq!(result.message, "Native terminal dependency (node-pty) changed in this PR");

        let missing = temp_dir("compat-missing");
        let result = check_bundle_compatibility(&missing, &manifest(), &host, "win32", "x64");
        assert_eq!(result.code, PrPreviewStartFailureCode::CorruptBundle);
        assert_eq!(result.message, "Preview bundle is missing required entry files");

        let result = check_bundle_compatibility(&dir, &manifest(), &host, "darwin", "arm64");
        assert_eq!(result.code, PrPreviewStartFailureCode::IncompatibleAbi);
        assert_eq!(result.detail.as_deref(), Some("No darwin-arm64 backend in bundle"));

        std::fs::remove_file(dir.join("backend").join("win32-x64").join("kimi-desktop-backend.exe")).unwrap();
        let result = check_bundle_compatibility(&dir, &manifest(), &host, "win32", "x64");
        assert_eq!(result.code, PrPreviewStartFailureCode::CorruptBundle);
        assert_eq!(result.detail.as_deref(), Some("Missing backend executable for win32-x64"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn compatibility_reports_native_inclusion_and_fallback() {
        let _guard = guard();
        let dir = temp_dir("native");
        write_bundle(&dir, &manifest_json(42));
        let host = compat();
        let result = check_bundle_compatibility(&dir, &manifest(), &host, "win32", "x64");
        assert!(result.ok);
        assert!(!result.nativeIncluded);
        assert!(!result.nativeFallback);
        assert!(result.backendExecutable.unwrap().ends_with("kimi-desktop-backend.exe"));

        // linux skips the native section even with a different hash.
        let mut changed_host = compat();
        changed_host.native_source_hash = "other".into();
        let linux = check_bundle_compatibility(&dir, &manifest(), &changed_host, "linux", "x64");
        assert!(linux.ok);
        assert!(!linux.nativeIncluded);

        let fallback = check_bundle_compatibility(&dir, &manifest(), &changed_host, "win32", "x64");
        assert!(fallback.ok);
        assert!(!fallback.nativeIncluded);
        assert!(fallback.nativeFallback);

        std::fs::create_dir_all(dir.join("native").join("win32-x64")).unwrap();
        let included = check_bundle_compatibility(&dir, &manifest(), &changed_host, "win32", "x64");
        assert!(included.ok);
        assert!(included.nativeIncluded);
        assert!(!included.nativeFallback);
        assert!(included.nativeDir.unwrap().ends_with("win32-x64"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn prune_keeps_pinned_and_newest_unpinned_bundles() {
        let _guard = guard();
        let dir = temp_dir("prune");
        let user_data = dir.to_string_lossy().into_owned();
        let bundles = pr_preview_bundles_dir(&user_data);
        // Creation order is the mtime order: c, b, d, a, e.
        let creation = ["c", "b", "d", "a", "e"];
        let mut shas = std::collections::BTreeMap::new();
        for letter in creation {
            std::thread::sleep(std::time::Duration::from_millis(15));
            let sha = letter.repeat(40);
            write_bundle(&bundles.join(&sha), &manifest_json(1));
            shas.insert(letter, sha);
        }
        std::fs::create_dir_all(pr_preview_staging_dir(&user_data)).unwrap();
        let pinned = vec![shas["a"].clone()];
        let (removed, freed) = prune_cached_bundles_keeping(&user_data, &pinned, MAX_CACHED_PREVIEW_BUNDLES);
        // maxTotal 3, one pinned: the two newest unpinned (e, d) stay; c and b go.
        assert_eq!(removed, 2);
        assert!(freed > 0);
        assert!(!pr_preview_staging_dir(&user_data).exists());
        assert!(bundles.join(&shas["a"]).exists(), "pinned bundle survives");
        assert!(bundles.join(&shas["e"]).exists());
        assert!(bundles.join(&shas["d"]).exists());
        assert!(!bundles.join(&shas["c"]).exists());
        assert!(!bundles.join(&shas["b"]).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn start_flow_downloads_verifies_persists_and_relaunches() {
        let _guard = guard();
        let dir = temp_dir("start");
        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(&SHA.to_uppercase(), "MoonshotAI/kimi-code")));
        fetch.push("pkg.pr.new", Ok(tarball_response(bundle_tgz(&manifest_json(42)))));
        let relaunched = Arc::new(AtomicUsize::new(0));
        let relaunch_flag = relaunched.clone();
        let progress_log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let progress_flag = progress_log.clone();
        let mut deps = base_deps(&dir);
        deps.fetchImpl = Some(fetch.clone());
        deps.triggerRelaunch = Some(Arc::new(move || {
            relaunch_flag.fetch_add(1, Ordering::SeqCst);
        }));
        deps.onProgress = Some(Arc::new(move |progress: &PrPreviewProgress| {
            progress_flag.lock().unwrap().push(progress.phase);
        }));
        let result = startPrPreview("PR #42", &deps);
        let PrPreviewStartResult::Relaunching(info) = result else {
            panic!("expected relaunching, got {result:?}");
        };
        assert_eq!(info.pr, 42);
        assert_eq!(info.commit_sha, SHA);
        assert_eq!(info.short_sha, "0123456");
        assert_eq!(info.branch, "feat");
        assert_eq!(info.title.as_deref(), Some("Remote title"));
        assert_eq!(info.author.as_deref(), Some("author"));
        assert_eq!(info.activated_at, "1970-01-01T00:00:00.000Z");
        assert!(!info.native_included);
        assert!(!info.native_fallback);
        assert_eq!(relaunched.load(Ordering::SeqCst), 1);
        assert_eq!(
            *progress_log.lock().unwrap(),
            vec![
                PrPreviewProgressPhase::Resolving,
                PrPreviewProgressPhase::Downloading,
                PrPreviewProgressPhase::Downloading,
                PrPreviewProgressPhase::Extracting,
                PrPreviewProgressPhase::Verifying,
                PrPreviewProgressPhase::Ready,
            ]
        );
        let user_data = deps.userDataDir.clone().unwrap();
        let persisted = read_persisted_pr_preview_state(&user_data);
        assert_eq!(persisted.get("active").and_then(|a| a.get("pr")).and_then(Value::as_i64), Some(42));
        assert!(!pr_preview_staging_dir(&user_data).exists());
        assert!(pr_preview_bundle_dir(&user_data, SHA).unwrap().exists());
        let calls = fetch.calls();
        assert!(calls[0].ends_with("/repos/MoonshotAI/kimi-code/pulls/42"));
        assert_eq!(calls[1], format!("https://pkg.pr.new/MoonshotAI/kimi-code/@moonshot-ai/kimi-code-desktop-preview@{SHA}"));
        assert!(lock_abort_slot().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn start_flow_reuses_a_compatible_cached_bundle() {
        let _guard = guard();
        let dir = temp_dir("cached");
        let user_data = dir.to_string_lossy().into_owned();
        let cached = pr_preview_bundle_dir(&user_data, SHA).unwrap();
        write_bundle(&cached, &manifest_json(42));
        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
        let mut deps = base_deps(&dir);
        deps.fetchImpl = Some(fetch.clone());
        deps.triggerRelaunch = Some(Arc::new(|| {}));
        assert!(matches!(startPrPreview("42", &deps), PrPreviewStartResult::Relaunching(_)));
        assert_eq!(fetch.calls().len(), 1, "no tarball download for a cached bundle");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn start_flow_maps_input_github_and_download_failures() {
        let _guard = guard();
        let dir = temp_dir("failures");
        let mut deps = base_deps(&dir);
        deps.fetchImpl = Some(Arc::new(StubFetch::default()));
        assert_eq!(
            startPrPreview("nope", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::InvalidPr,
                message: "Enter a valid PR number or MoonshotAI/kimi-code pull request URL".into(),
                detail: None,
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Err("offline".into()));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NetworkError,
                message: "Failed to reach GitHub API".into(),
                detail: Some("offline".into()),
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(response(404, "")));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NotFound,
                message: "PR #42 does not exist in MoonshotAI/kimi-code".into(),
                detail: None,
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(response(500, "")));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NetworkError,
                message: "GitHub API returned HTTP 500".into(),
                detail: None,
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "fork/kimi-code")));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::ForkNotAllowed,
                message: "External fork pull requests are blocked for security".into(),
                detail: Some("fork/kimi-code".into()),
            }
        );

        // A 403 rate limit resolves without metadata and falls back to the PR number.
        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(response(403, "")));
        fetch.push("pkg.pr.new", Ok(response(404, "")));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::ArtifactNotReady,
                message: "Preview bundle for PR #42 is not ready yet".into(),
                detail: None,
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
        fetch.push("pkg.pr.new", Ok(response(500, "")));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NetworkError,
                message: "Failed to download preview bundle (HTTP 500)".into(),
                detail: None,
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
        fetch.push("pkg.pr.new", Err("reset".into()));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::NetworkError,
                message: "Failed to download preview bundle".into(),
                detail: Some("reset".into()),
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn start_flow_rejects_manifest_mismatches_and_blocks_relaunch() {
        let _guard = guard();
        let dir = temp_dir("verify");
        let mut deps = base_deps(&dir);
        deps.triggerRelaunch = Some(Arc::new(|| {}));

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
        fetch.push("pkg.pr.new", Ok(tarball_response(bundle_tgz(&manifest_json(7)))));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::CorruptBundle,
                message: "Bundle PR mismatch (expected #42, got #7)".into(),
                detail: None,
            }
        );

        let other_sha = "b".repeat(40);
        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(&other_sha, "MoonshotAI/kimi-code")));
        fetch.push("pkg.pr.new", Ok(tarball_response(bundle_tgz(&manifest_json(42)))));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::CorruptBundle,
                message: "Bundle commit SHA mismatch (expected bbbbbbb, got 0123456)".into(),
                detail: None,
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
        let mut incompatible = manifest_json(42);
        incompatible["backendPlatforms"] = json!(["linux-x64"]);
        fetch.push("pkg.pr.new", Ok(tarball_response(bundle_tgz(&incompatible))));
        deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::IncompatibleAbi,
                message: "Preview bundle does not include a backend executable for this platform".into(),
                detail: Some("No win32-x64 backend in bundle".into()),
            }
        );

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
        fetch.push("pkg.pr.new", Ok(tarball_response(bundle_tgz(&manifest_json(42)))));
        deps.fetchImpl = Some(fetch);
        deps.shouldBlockRelaunch = Some(Arc::new(|| true));
        assert_eq!(startPrPreview("42", &deps), PrPreviewStartResult::Cancelled);
        deps.shouldBlockRelaunch = None;

        let fetch = Arc::new(StubFetch::default());
        fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
        fetch.push("pkg.pr.new", Ok(tarball_response(bundle_tgz(&json!({"schemaVersion": 1})))));
        let invalid_dir = temp_dir("verify-invalid");
        let mut invalid_deps = base_deps(&invalid_dir);
        invalid_deps.triggerRelaunch = Some(Arc::new(|| {}));
        invalid_deps.fetchImpl = Some(fetch);
        assert_eq!(
            startPrPreview("42", &invalid_deps),
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::CorruptBundle,
                message: "Downloaded preview package does not contain a valid manifest.json".into(),
                detail: None,
            }
        );
        let _ = std::fs::remove_dir_all(&invalid_dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn exit_flow_covers_unavailable_noop_cancelled_and_relaunch() {
        let _guard = guard();
        let dir = temp_dir("exit");
        let user_data = dir.to_string_lossy().into_owned();
        let mut deps = base_deps(&dir);

        deps.hostVersion = Some("1.2.3".into());
        assert_eq!(
            exitPrPreview(&deps),
            PrPreviewExitResult { status: PrPreviewExitStatus::Unavailable, error: None }
        );
        deps.hostVersion = Some("1.2.3-canary.1".into());
        assert_eq!(exitPrPreview(&deps), PrPreviewExitResult { status: PrPreviewExitStatus::Noop, error: None });

        std::fs::create_dir_all(pr_preview_root_dir(&user_data)).unwrap();
        write_persisted_pr_preview_state(
            &user_data,
            &json!({"schemaVersion": 1, "active": active_json(1), "bootFailures": 0, "lastRollback": null}),
        )
        .unwrap();
        deps.shouldBlockRelaunch = Some(Arc::new(|| true));
        assert_eq!(
            exitPrPreview(&deps),
            PrPreviewExitResult { status: PrPreviewExitStatus::Cancelled, error: None }
        );

        deps.shouldBlockRelaunch = None;
        let relaunched = Arc::new(AtomicUsize::new(0));
        let flag = relaunched.clone();
        deps.triggerRelaunch = Some(Arc::new(move || {
            flag.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(
            exitPrPreview(&deps),
            PrPreviewExitResult { status: PrPreviewExitStatus::Relaunching, error: None }
        );
        assert_eq!(relaunched.load(Ordering::SeqCst), 1);
        assert_eq!(read_persisted_pr_preview_state(&user_data).get("active"), Some(&Value::Null));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
