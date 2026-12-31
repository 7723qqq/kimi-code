//! Port of `apps/desktop/src/main/release/pr-preview.ts` (503 lines).
//!
//! The Electron and event-loop parts become injectable Rust: HTTP goes through
//! the crate's `ConfigFetch` trait, and the app state, runtime context, progress
//! sink, relaunch callback and clock are fields of `PrPreviewServiceDeps`. The
//! async fs calls become blocking ones.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::diagnostics::log;
use crate::apps::desktop::src::main::release::pr_preview_runtime::{
    get_pr_preview_runtime_context, native_preview_arch, native_preview_platform,
    PrPreviewHostRuntime, PrPreviewRuntimeContext,
};
use crate::apps::desktop::src::main::release::pr_preview_state::{
    find_latest_compatible_cached_bundle_for_pr_sync, inspect_cached_bundles_sync,
    pr_preview_bundle_dir, pr_preview_bundles_dir, pr_preview_staging_dir,
    pr_preview_update_info_to_value, read_bundle_manifest_sync, read_persisted_pr_preview_state,
    verify_bundle_files_sync, write_persisted_pr_preview_state, MAX_CACHED_PREVIEW_BUNDLES,
};
use crate::apps::desktop::src::main::release::pr_preview_tgz::{
    extractNpmTarballToDirectory, ExtractTgzOptions,
};
use crate::apps::desktop::src::main::release::release_channel::is_canary_channel_enabled;
use crate::apps::desktop::src::shared::pr_preview::{
    as_pr_preview_active_info, as_pr_preview_manifest, as_pr_preview_rollback_notice,
    as_pr_preview_update_info, normalize_active_pr_preview_update, parse_pr_number_input,
    pr_preview_backend_executable_name, HostCompatFingerprint, PrPreviewActiveInfo,
    PrPreviewExitResult, PrPreviewExitStatus, PrPreviewManifest, PrPreviewProgress,
    PrPreviewProgressPhase, PrPreviewRollbackReason, PrPreviewStartFailureCode,
    PrPreviewStartResult, PrPreviewState, PrPreviewUpdateInfo, PrPreviewUpdatePhase,
    PR_PREVIEW_PACKAGE_NAME, PR_PREVIEW_REPO_FULL_NAME,
};
use crate::packages::app_client::src::client::useSessionAdmin::iso_of_ms;
use crate::packages::product::src::client_configs::node::client_configs::{
    ConfigFetch, FetchInit, FetchResponse,
};
use crate::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub const TS_SOURCE: &str = "apps/desktop/src/main/release/pr-preview.ts";
pub const TS_LINES: usize = 736;

pub const TS_FUNCTIONS: &[&str] = &[
    "getPrPreviewState",
    "dismissPrPreviewRollbackNotice",
    "cancelPrPreviewDownload",
    "startPrPreview",
    "checkPrPreviewUpdate",
    "stopPrPreviewUpdateMonitor",
    "startPrPreviewUpdateMonitor",
    "exitPrPreview",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PrPreviewServiceDeps", "interface"),
    ("PrPreviewUpdateMonitorOptions", "interface"),
    ("getPrPreviewState", "function"),
    ("dismissPrPreviewRollbackNotice", "function"),
    ("cancelPrPreviewDownload", "function"),
    ("startPrPreview", "function"),
    ("checkPrPreviewUpdate", "function"),
    ("stopPrPreviewUpdateMonitor", "function"),
    ("startPrPreviewUpdateMonitor", "function"),
    ("exitPrPreview", "function"),
];

pub const GITHUB_API_BASE: &str = "https://api.github.com";
pub const PKG_PR_NEW_BASE: &str = "https://pkg.pr.new";
pub const PROGRESS_THROTTLE_MS: u64 = 80;
pub const REQUEST_TIMEOUT_MS: u64 = 60_000;
pub const UPDATE_CHECK_TIMEOUT_MS: u64 = 15_000;
pub const INITIAL_UPDATE_CHECK_DELAY_MS: u64 = 2_000;
pub const PENDING_UPDATE_POLL_MS: u64 = 20_000;
pub const IDLE_UPDATE_POLL_MS: u64 = 60_000;

/// HTTP response carrying headers for ETag caching and `pkg.pr.new` HEAD probes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrPreviewHttpResponse {
    pub ok: bool,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl PrPreviewHttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub trait PrPreviewHeaderFetch: Send + Sync {
    fn fetch(&self, url: &str, init: &FetchInit) -> Result<PrPreviewHttpResponse, String>;
}

pub struct ReqwestHeaderFetch;

impl PrPreviewHeaderFetch for ReqwestHeaderFetch {
    fn fetch(&self, url: &str, init: &FetchInit) -> Result<PrPreviewHttpResponse, String> {
        let timeout = if init.timeout_ms.is_finite() && init.timeout_ms > 0.0 {
            Duration::from_millis(init.timeout_ms as u64)
        } else {
            Duration::from_millis(REQUEST_TIMEOUT_MS)
        };
        let client = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|error| error.to_string())?;
        let method = reqwest::Method::from_bytes(init.method.as_bytes()).unwrap_or(reqwest::Method::GET);
        let mut request = client.request(method, url);
        if !init.body.is_empty() {
            request = request.body(init.body.clone());
        }
        for (name, value) in &init.headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let response = request.send().map_err(|error| error.to_string())?;
        let status = response.status();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(key, value)| {
                value
                    .to_str()
                    .ok()
                    .map(|text| (key.as_str().to_ascii_lowercase(), text.to_string()))
            })
            .collect();
        let body = if init.method.eq_ignore_ascii_case("HEAD") {
            Vec::new()
        } else {
            response.bytes().map(|bytes| bytes.to_vec()).map_err(|error| error.to_string())?
        };
        Ok(PrPreviewHttpResponse {
            ok: status.is_success(),
            status: status.as_u16(),
            headers,
            body,
        })
    }
}

struct ConfigFetchHeaderAdapter(Arc<dyn ConfigFetch>);

impl PrPreviewHeaderFetch for ConfigFetchHeaderAdapter {
    fn fetch(&self, url: &str, init: &FetchInit) -> Result<PrPreviewHttpResponse, String> {
        let response = self.0.fetch(url, init)?;
        Ok(PrPreviewHttpResponse {
            ok: response.ok,
            status: response.status,
            headers: Vec::new(),
            body: response.body,
        })
    }
}

/// pr-preview.ts: ResolvedGitHubPull
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedGitHubPull {
    pub pr: u64,
    pub headSha: Option<String>,
    pub branch: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
}

/// pr-preview.ts: probePkgPrNewHead outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PkgPrNewProbe {
    Ready { commit_sha: Option<String> },
    NotFound,
    Unavailable,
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
#[derive(Clone, Default)]
pub struct PrPreviewServiceDeps {
    pub fetchImpl: Option<Arc<dyn ConfigFetch>>,
    pub headerFetch: Option<Arc<dyn PrPreviewHeaderFetch>>,
    pub userDataDir: Option<String>,
    pub hostVersion: Option<String>,
    pub isPackaged: Option<bool>,
    pub hostCompat: Option<HostCompatFingerprint>,
    pub platform: Option<String>,
    pub arch: Option<String>,
    pub onProgress: Option<Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    pub onStateChanged: Option<Arc<dyn Fn(&PrPreviewState) + Send + Sync>>,
    pub shouldBlockRelaunch: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    pub triggerRelaunch: Option<Arc<dyn Fn() + Send + Sync>>,
    pub runtimeContext: Option<Arc<dyn Fn() -> Option<PrPreviewRuntimeContext> + Send + Sync>>,
    pub hostRuntime: Option<PrPreviewHostRuntime>,
    pub cancelSignal: Option<Arc<AtomicBool>>,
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

/// pr-preview.ts: PrPreviewUpdateMonitorOptions
#[derive(Clone, Default)]
pub struct PrPreviewUpdateMonitorOptions {
    pub service: PrPreviewServiceDeps,
    pub initialDelayMs: Option<u64>,
    pub pendingIntervalMs: Option<u64>,
    pub idleIntervalMs: Option<u64>,
}

/// Handle returned by `startPrPreviewUpdateMonitor`.
#[derive(Clone, Default)]
pub struct PrPreviewUpdateMonitorHandle {
    stopped: Arc<AtomicBool>,
}

impl PrPreviewUpdateMonitorHandle {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

struct ResolvedHostDeps {
    fetch_impl: Option<Arc<dyn ConfigFetch>>,
    header_fetch: Arc<dyn PrPreviewHeaderFetch>,
    user_data_dir: String,
    host_version: String,
    is_packaged: bool,
    host_compat: HostCompatFingerprint,
    platform: String,
    arch: String,
    on_progress: Option<Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    on_state_changed: Option<Arc<dyn Fn(&PrPreviewState) + Send + Sync>>,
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

fn active_update_monitor_slot() -> &'static Mutex<Option<Arc<AtomicBool>>> {
    static SLOT: OnceLock<Mutex<Option<Arc<AtomicBool>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

#[derive(Clone, Debug)]
struct CachedPullOutcome {
    etag: String,
    outcome: Result<ResolvedGitHubPull, PrPreviewStartResult>,
}

fn pull_etag_cache() -> &'static Mutex<HashMap<String, CachedPullOutcome>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedPullOutcome>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn in_flight_update_checks() -> &'static Mutex<HashSet<String>> {
    static IN_FLIGHT: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

/// pr-preview.ts: githubHeaders
pub fn github_headers(primary_token: Option<&str>, fallback_token: Option<&str>) -> Vec<(String, String)> {
    github_headers_with_etag(primary_token, fallback_token, None)
}

pub fn github_headers_with_etag(
    primary_token: Option<&str>,
    fallback_token: Option<&str>,
    if_none_match: Option<&str>,
) -> Vec<(String, String)> {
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
    if let Some(etag) = if_none_match {
        headers.push(("if-none-match".to_string(), etag.to_string()));
    }
    headers
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrPreviewHostIssue {
    pub code: PrPreviewStartFailureCode,
    pub message: String,
    pub detail: String,
}

pub fn native_pr_preview_user_data_dir(home: &Path, version: &str, packaged: bool) -> PathBuf {
    let channel = if crate::release::release_channel::is_dev_canary_override(packaged) {
        "dev-canary"
    } else {
        crate::release::release_channel::release_channel_name(version, packaged)
    };
    home.join("desktop-native").join(channel)
}

pub fn native_pr_preview_service_deps() -> PrPreviewServiceDeps {
    let session = crate::release::pr_preview_launcher::child_session();
    let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
    PrPreviewServiceDeps {
        userDataDir: Some(session.and_then(|value| value["userDataDir"].as_str()).map(str::to_string).unwrap_or_else(|| native_pr_preview_user_data_dir(&crate::home::kimi_home(), &version, packaged).to_string_lossy().into_owned())),
        appVersion: Some(version),
        appIsPackaged: Some(packaged),
        hostRuntime: Some(PrPreviewHostRuntime::Gpui),
        shouldBlockRelaunch: Some(Arc::new(crate::app::native_lifecycle::confirm_relaunch_blocking)),
        processPlatform: Some(native_preview_platform().to_string()),
        processArch: Some(native_preview_arch().to_string()),
        ..Default::default()
    }
}

impl PrPreviewServiceDeps {
    pub fn host_issue(&self) -> Option<PrPreviewHostIssue> {
        let host = self.resolve();
        if !is_canary_channel_enabled(&host.host_version, host.is_packaged) {
            return Some(PrPreviewHostIssue {
                code: PrPreviewStartFailureCode::Unavailable,
                message: "PR preview requires a Canary or development host".into(),
                detail: format!("Host {} (packaged={})", host.host_version, host.is_packaged),
            });
        }
        if self.hostRuntime.unwrap_or_default() == PrPreviewHostRuntime::Gpui {
            return crate::release::pr_preview_native::native_package_name(&format!("{}-{}", host.platform, host.arch)).err().map(|detail| PrPreviewHostIssue {
                code: PrPreviewStartFailureCode::IncompatibleAbi,
                message: "This platform has no GPUI preview artifact".into(),
                detail,
            });
        }
        if host.host_compat.electron_major == 0
            || host.host_compat.electron_version.split('.').next().and_then(|v| v.parse::<u64>().ok()) != Some(host.host_compat.electron_major)
            || host.host_compat.node_pty_version.trim().is_empty()
        {
            return Some(PrPreviewHostIssue {
                code: PrPreviewStartFailureCode::IncompatibleAbi,
                message: "The host Electron/node-pty ABI fingerprint is incomplete".into(),
                detail: format!("Electron {} / node-pty {}", host.host_compat.electron_version, host.host_compat.node_pty_version),
            });
        }
        None
    }

    /// pr-preview.ts: isPreviewFeatureAvailable
    pub fn is_preview_feature_available(&self) -> bool {
        let runtime = self.runtime();
        let version = self
            .hostVersion
            .clone()
            .or_else(|| runtime.as_ref().map(|ctx| ctx.host_version.clone()))
            .or_else(|| self.appVersion.clone())
            .unwrap_or_else(|| crate::release::pr_preview_launcher::host_identity().0);
        let is_packaged = self.isPackaged.or(self.appIsPackaged).unwrap_or(!cfg!(debug_assertions));
        is_canary_channel_enabled(&version, is_packaged)
    }

    fn runtime(&self) -> Option<PrPreviewRuntimeContext> {
        match &self.runtimeContext {
            Some(provider) => provider(),
            None => get_pr_preview_runtime_context(),
        }
    }

    pub fn user_data_dir(&self) -> String {
        self.userDataDir.clone().or_else(|| self.appUserDataDir.clone()).unwrap_or_else(|| {
            let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
            native_pr_preview_user_data_dir(&crate::home::kimi_home(), &version, packaged).to_string_lossy().into_owned()
        })
    }

    fn resolve(&self) -> ResolvedHostDeps {
        let runtime = self.runtime();
        let host_version = self
            .hostVersion
            .clone()
            .or_else(|| runtime.as_ref().map(|ctx| ctx.host_version.clone()))
            .or_else(|| self.appVersion.clone())
            .unwrap_or_else(|| crate::release::pr_preview_launcher::host_identity().0);
        let is_packaged = self.isPackaged.or(self.appIsPackaged).unwrap_or(!cfg!(debug_assertions));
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
            .unwrap_or_else(|| native_preview_platform().to_string());
        let arch = self
            .arch
            .clone()
            .or_else(|| self.processArch.clone())
            .unwrap_or_else(|| native_preview_arch().to_string());
        let fetch_impl = self.fetchImpl.clone();
        let header_fetch: Arc<dyn PrPreviewHeaderFetch> = match &self.headerFetch {
            Some(fetch) => fetch.clone(),
            None => match &self.fetchImpl {
                Some(fetch) => Arc::new(ConfigFetchHeaderAdapter(fetch.clone())),
                None => Arc::new(ReqwestHeaderFetch),
            },
        };
        let trigger_relaunch: Arc<dyn Fn() + Send + Sync> = match &self.triggerRelaunch {
            Some(callback) => callback.clone(),
            None => {
                let argv = self.relaunchArgv.clone().unwrap_or_else(|| std::env::args().collect());
                Arc::new(move || crate::app::relaunch::schedule_desktop_relaunch(&argv))
            }
        };
        ResolvedHostDeps {
            fetch_impl,
            header_fetch,
            user_data_dir,
            host_version,
            is_packaged,
            host_compat,
            platform,
            arch,
            on_progress: self.onProgress.clone(),
            on_state_changed: self.onStateChanged.clone(),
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
        .unwrap_or_else(|| crate::release::pr_preview_launcher::host_identity().0);
    let persisted = read_persisted_pr_preview_state(&deps.user_data_dir());
    if !deps.is_preview_feature_available() {
        return PrPreviewState {
            available: false,
            host_version,
            active: if deps.hostRuntime.unwrap_or_default() == PrPreviewHostRuntime::Gpui {
                as_pr_preview_active_info(persisted.get("active").unwrap_or(&Value::Null))
            } else { None },
            last_rollback: as_pr_preview_rollback_notice(persisted.get("lastRollback").unwrap_or(&Value::Null)),
            update: None,
        };
    }
    let active = runtime
        .as_ref()
        .map(|ctx| ctx.active.clone())
        .or_else(|| as_pr_preview_active_info(persisted.get("active").unwrap_or(&Value::Null)));
    let persisted_update = persisted.get("update").and_then(as_pr_preview_update_info);
    PrPreviewState {
        available: true,
        host_version,
        update: normalize_active_pr_preview_update(active.as_ref(), persisted_update.as_ref()),
        active,
        last_rollback: as_pr_preview_rollback_notice(persisted.get("lastRollback").unwrap_or(&Value::Null)),
    }
}

/// pr-preview.ts: dismissPrPreviewRollbackNotice
pub fn dismissPrPreviewRollbackNotice(deps: &PrPreviewServiceDeps) -> Result<(), String> {
    let user_data_dir = deps.user_data_dir();
    let persisted = read_persisted_pr_preview_state(&user_data_dir);
    if persisted.get("lastRollback") == Some(&Value::Null) {
        return Ok(());
    }
    let mut next = persisted;
    if let Some(object) = next.as_object_mut() {
        object.insert("lastRollback".to_string(), Value::Null);
    }
    write_persisted_pr_preview_state(&user_data_dir, &next)?;
    if let Some(changed) = &deps.onStateChanged {
        changed(&getPrPreviewState(deps));
    }
    Ok(())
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
    let adapter = ConfigFetchHeaderAdapterRef(fetch_impl);
    resolve_pull_request_metadata_with_etag(pr, &adapter, signal, headers, None, REQUEST_TIMEOUT_MS)
}

struct ConfigFetchHeaderAdapterRef<'a>(&'a dyn ConfigFetch);

impl PrPreviewHeaderFetch for ConfigFetchHeaderAdapterRef<'_> {
    fn fetch(&self, url: &str, init: &FetchInit) -> Result<PrPreviewHttpResponse, String> {
        let response = self.0.fetch(url, init)?;
        Ok(PrPreviewHttpResponse {
            ok: response.ok,
            status: response.status,
            headers: Vec::new(),
            body: response.body,
        })
    }
}

pub fn resolve_pull_request_metadata_with_etag(
    pr: u64,
    header_fetch: &dyn PrPreviewHeaderFetch,
    signal: &AtomicBool,
    base_headers: &[(String, String)],
    etag_key: Option<&str>,
    timeout_ms: u64,
) -> Result<ResolvedGitHubPull, PrPreviewStartResult> {
    let cached = etag_key.and_then(|key| {
        pull_etag_cache()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(key)
            .cloned()
    });
    let mut headers = base_headers.to_vec();
    if let Some(entry) = &cached {
        headers.push(("if-none-match".to_string(), entry.etag.clone()));
    }
    let url = format!("{GITHUB_API_BASE}/repos/{PR_PREVIEW_REPO_FULL_NAME}/pulls/{pr}");
    let init = FetchInit {
        method: "GET".to_string(),
        headers,
        body: String::new(),
        timeout_ms: timeout_ms as f64,
    };
    let response = match header_fetch.fetch(&url, &init) {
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

    if response.status == 304 {
        if let Some(entry) = cached {
            return entry.outcome;
        }
    }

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

    let cache_and_return = |outcome: Result<ResolvedGitHubPull, PrPreviewStartResult>| {
        if let (Some(key), Some(etag)) = (
            etag_key,
            response.header("etag").map(str::trim).filter(|etag| !etag.is_empty()),
        ) {
            pull_etag_cache()
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .insert(
                    key.to_string(),
                    CachedPullOutcome {
                        etag: etag.to_string(),
                        outcome: outcome.clone(),
                    },
                );
        }
        outcome
    };

    if !head_full_name.eq_ignore_ascii_case(PR_PREVIEW_REPO_FULL_NAME) {
        return cache_and_return(Err(PrPreviewStartResult::Error {
            code: PrPreviewStartFailureCode::ForkNotAllowed,
            message: "External fork pull requests are blocked for security".to_string(),
            detail: Some(if head_full_name.is_empty() {
                "unknown fork".to_string()
            } else {
                head_full_name.to_string()
            }),
        }));
    }

    cache_and_return(Ok(ResolvedGitHubPull {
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
    }))
}

/// pr-preview.ts: probePkgPrNewHead
pub fn probe_pkg_pr_new_head(
    ref_name: &str,
    header_fetch: &dyn PrPreviewHeaderFetch,
    signal: &AtomicBool,
    timeout_ms: u64,
) -> PkgPrNewProbe {
    if is_aborted(signal) {
        return PkgPrNewProbe::Unavailable;
    }
    let url = format!("{PKG_PR_NEW_BASE}/{PR_PREVIEW_REPO_FULL_NAME}/{PR_PREVIEW_PACKAGE_NAME}@{ref_name}");
    let init = FetchInit {
        method: "HEAD".to_string(),
        headers: Vec::new(),
        body: String::new(),
        timeout_ms: timeout_ms as f64,
    };
    let Ok(res) = header_fetch.fetch(&url, &init) else {
        return PkgPrNewProbe::Unavailable;
    };
    if res.status == 404 {
        return PkgPrNewProbe::NotFound;
    }
    if !res.ok {
        return PkgPrNewProbe::Unavailable;
    }
    let raw_key = res.header("x-commit-key").map(str::trim).unwrap_or("");
    let prefix = format!("{}:", PR_PREVIEW_REPO_FULL_NAME.to_ascii_lowercase());
    let sha = if raw_key.len() >= prefix.len()
        && raw_key[..prefix.len()].eq_ignore_ascii_case(&prefix)
    {
        raw_key[prefix.len()..].to_ascii_lowercase()
    } else {
        String::new()
    };
    PkgPrNewProbe::Ready {
        commit_sha: if is_commit_sha(&sha) { Some(sha) } else { None },
    }
}

pub enum TarballDownload {
    Ok { buffer: Vec<u8> },
    Failed { status: Option<u16>, error: Option<String> },
}

const MAX_PREVIEW_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

fn read_preview_download_body(
    reader: &mut impl std::io::Read,
    pr: u64,
    total: Option<u64>,
    signal: &AtomicBool,
    on_progress: Option<&Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    now: &(dyn Fn() -> f64 + Send + Sync),
) -> Result<Vec<u8>, String> {
    if total.is_some_and(|total| total > MAX_PREVIEW_DOWNLOAD_BYTES) {
        return Err("Preview download exceeds the compressed size limit".into());
    }
    let mut body = Vec::new();
    let mut chunk = [0_u8; 64 * 1024];
    let mut last_emit_at = now();
    loop {
        if is_aborted(signal) { return Err("Preview download cancelled".into()); }
        let count = reader.read(&mut chunk).map_err(|error| error.to_string())?;
        if is_aborted(signal) { return Err("Preview download cancelled".into()); }
        if count == 0 { break; }
        if body.len() as u64 + count as u64 > MAX_PREVIEW_DOWNLOAD_BYTES {
            return Err("Preview download exceeds the compressed size limit".into());
        }
        body.extend_from_slice(&chunk[..count]);
        let time = now();
        if should_emit_progress(last_emit_at, time) {
            progress(on_progress, pr, PrPreviewProgressPhase::Downloading, Some(body.len() as f64), total.map(|n| n as f64));
            last_emit_at = time;
        }
    }
    progress(on_progress, pr, PrPreviewProgressPhase::Downloading, Some(body.len() as f64), total.map(|n| n as f64));
    Ok(body)
}

fn download_tarball_stream(
    url: &str, pr: u64, signal: &AtomicBool,
    on_progress: Option<&Arc<dyn Fn(&PrPreviewProgress) + Send + Sync>>,
    now: &(dyn Fn() -> f64 + Send + Sync),
) -> TarballDownload {
    progress(on_progress, pr, PrPreviewProgressPhase::Downloading, Some(0.0), None);
    let result = (|| {
        if is_aborted(signal) { return Err("Preview download cancelled".into()); }
        let client = reqwest::blocking::Client::builder().timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build().map_err(|error| error.to_string())?;
        let mut response = client.get(url).send().map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Ok(TarballDownload::Failed { status: Some(response.status().as_u16()), error: None });
        }
        let total = response.content_length();
        let buffer = read_preview_download_body(&mut response, pr, total, signal, on_progress, now)?;
        Ok(TarballDownload::Ok { buffer })
    })();
    result.unwrap_or_else(|error| TarballDownload::Failed { status: None, error: Some(error) })
}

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
    let last_emit_at = 0.0;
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
    let Some(pr) = parse_pr_number_input(raw_input) else {
        return start_result_error(
            PrPreviewStartFailureCode::InvalidPr,
            "Enter a valid PR number or MoonshotAI/kimi-code pull request URL",
            None,
        );
    };
    if let Some(issue) = deps.host_issue() {
        return start_result_error(issue.code, issue.message, Some(issue.detail));
    }

    let signal = match &deps.cancelSignal {
        Some(signal) => signal.clone(),
        None => {
            cancelPrPreviewDownload();
            let signal = Arc::new(AtomicBool::new(false));
            *lock_abort_slot() = Some(signal.clone());
            signal
        }
    };
    if is_aborted(&signal) {
        return PrPreviewStartResult::Cancelled;
    }

    let host = deps.resolve();
    let emit_progress = host.on_progress.clone();
    let headers = github_headers(
        deps.githubToken.as_deref().or(env_token("GITHUB_TOKEN").as_deref()),
        deps.ghToken.as_deref().or(env_token("GH_TOKEN").as_deref()),
    );

    let outcome = if deps.hostRuntime.unwrap_or_default() == PrPreviewHostRuntime::Gpui {
        native_service::start(pr, deps, &signal)
    } else { (|| -> PrPreviewStartResult {
        progress(emit_progress.as_ref(), pr, PrPreviewProgressPhase::Resolving, None, None);
        if is_aborted(&signal) {
            return PrPreviewStartResult::Cancelled;
        }
        let pull = match resolve_pull_request_metadata_with_etag(
            pr,
            host.header_fetch.as_ref(),
            &signal,
            &headers,
            None,
            REQUEST_TIMEOUT_MS,
        ) {
            Ok(pull) => pull,
            Err(result) => return result,
        };
        if is_aborted(&signal) {
            return PrPreviewStartResult::Cancelled;
        }

        let cached_for_sha = |sha: &str| -> Option<String> {
            let cached_dir = pr_preview_bundle_dir(&host.user_data_dir, sha).ok()?;
            let cached_manifest_raw = read_bundle_manifest_sync(&cached_dir)?;
            let cached_manifest = as_pr_preview_manifest(&cached_manifest_raw)?;
            if cached_manifest.pr == pr
                && check_bundle_compatibility(
                    &cached_dir,
                    &cached_manifest,
                    &host.host_compat,
                    &host.platform,
                    &host.arch,
                )
                .ok
            {
                Some(cached_dir.to_string_lossy().into_owned())
            } else {
                None
            }
        };

        let mut final_bundle_dir: Option<String> = pull.headSha.as_deref().and_then(cached_for_sha);

        let candidate_refs: Vec<String> = match pull.headSha.as_ref() {
            Some(head_sha) => vec![head_sha.clone(), pr.to_string()],
            None => vec![pr.to_string()],
        };

        for reference in candidate_refs {
            if is_aborted(&signal) {
                return PrPreviewStartResult::Cancelled;
            }
            if final_bundle_dir.is_some() {
                break;
            }
            let is_exact_head = pull.headSha.as_deref() == Some(reference.as_str());
            let tarball_url = format!("{PKG_PR_NEW_BASE}/{PR_PREVIEW_REPO_FULL_NAME}/{PR_PREVIEW_PACKAGE_NAME}@{reference}");
            let download = match &host.fetch_impl {
                Some(fetch) => download_tarball_buffer(&tarball_url, pr, fetch.as_ref(), emit_progress.as_ref(), host.now.as_ref()),
                None => download_tarball_stream(&tarball_url, pr, &signal, emit_progress.as_ref(), host.now.as_ref()),
            };

            if is_aborted(&signal) {
                return PrPreviewStartResult::Cancelled;
            }

            let downloaded = match download {
                TarballDownload::Ok { buffer } => buffer,
                TarballDownload::Failed { status, error } => {
                    if status == Some(404) && is_exact_head {
                        if let Some(cached_for_pr) = find_latest_compatible_cached_bundle_for_pr_sync(
                            &host.user_data_dir,
                            pr,
                            &host.host_compat,
                            &host.platform,
                            &host.arch,
                        ) {
                            let probe = probe_pkg_pr_new_head(
                                &pr.to_string(),
                                host.header_fetch.as_ref(),
                                &signal,
                                REQUEST_TIMEOUT_MS,
                            );
                            if is_aborted(&signal) {
                                return PrPreviewStartResult::Cancelled;
                            }
                            match probe {
                                PkgPrNewProbe::NotFound => {
                                    final_bundle_dir = Some(cached_for_pr);
                                    break;
                                }
                                PkgPrNewProbe::Ready { commit_sha: Some(sha) } => {
                                    final_bundle_dir = cached_for_sha(&sha);
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }
                    if let Some(cached_for_pr) = find_latest_compatible_cached_bundle_for_pr_sync(
                        &host.user_data_dir,
                        pr,
                        &host.host_compat,
                        &host.platform,
                        &host.arch,
                    ) {
                        if status == Some(404) || !is_exact_head {
                            final_bundle_dir = Some(cached_for_pr);
                            break;
                        }
                    }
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
            if is_aborted(&signal) {
                return PrPreviewStartResult::Cancelled;
            }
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
                if is_aborted(&signal) {
                    return Err(PrPreviewStartResult::Cancelled);
                }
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
                if is_exact_head {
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

        let Some(final_bundle_dir) = final_bundle_dir else {
            return start_result_error(
                PrPreviewStartFailureCode::CorruptBundle,
                "Verified preview bundle manifest disappeared unexpectedly",
                None,
            );
        };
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

        let initial_update = pull
            .headSha
            .as_deref()
            .filter(|sha| *sha != final_manifest.commit_sha.as_str())
            .map(|sha| PrPreviewUpdateInfo {
                latest_commit_sha: sha.to_string(),
                latest_short_sha: short_sha(sha),
                phase: PrPreviewUpdatePhase::Pending,
            });

        if let Some(update) = &initial_update {
            if let Some(runtime_active) = host.runtime_context.as_ref().map(|ctx| &ctx.active) {
                if runtime_active.pr == final_manifest.pr
                    && runtime_active.commit_sha == final_manifest.commit_sha
                {
                    let mut persisted = read_persisted_pr_preview_state(&host.user_data_dir);
                    if let Some(obj) = persisted.as_object_mut() {
                        obj.insert("update".to_string(), pr_preview_update_info_to_value(update));
                    }
                    let _ = write_persisted_pr_preview_state(&host.user_data_dir, &persisted);
                    if let Some(on_state_changed) = &host.on_state_changed {
                        on_state_changed(&getPrPreviewState(deps));
                    }
                    return start_result_error(
                        PrPreviewStartFailureCode::ArtifactNotReady,
                        format!("Preview bundle for PR #{pr} is not ready yet"),
                        Some(update.latest_short_sha.clone()),
                    );
                }
            }
        }

        if is_aborted(&signal) {
            return PrPreviewStartResult::Cancelled;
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

        let mut next_state = serde_json::Map::new();
        next_state.insert("schemaVersion".to_string(), json!(1));
        next_state.insert(
            "active".to_string(),
            json!({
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
            }),
        );
        next_state.insert("bootFailures".to_string(), json!(0));
        next_state.insert("lastRollback".to_string(), Value::Null);
        if let Some(update) = &initial_update {
            next_state.insert("update".to_string(), pr_preview_update_info_to_value(update));
        }

        if let Err(error) = write_persisted_pr_preview_state(&host.user_data_dir, &Value::Object(next_state)) {
            log::error("[kimi-desktop] failed to start PR preview", Some(&error));
            return start_result_error(PrPreviewStartFailureCode::NetworkError, error, None);
        }

        prune_cached_bundles_keeping(
            &host.user_data_dir,
            &[active_info.commit_sha.clone()],
            MAX_CACHED_PREVIEW_BUNDLES,
        );
        if let Some(on_state_changed) = &host.on_state_changed {
            on_state_changed(&getPrPreviewState(deps));
        }
        progress(emit_progress.as_ref(), pr, PrPreviewProgressPhase::Ready, None, None);
        (host.trigger_relaunch)();
        PrPreviewStartResult::Relaunching(active_info)
    })() };

    {
        let mut slot = lock_abort_slot();
        if slot.as_ref().is_some_and(|active| Arc::ptr_eq(active, &signal)) {
            *slot = None;
        }
    }
    outcome
}

#[path = "pr-preview-native-service.rs"]
mod native_service;

/// pr-preview.ts: checkPrPreviewUpdate
pub fn checkPrPreviewUpdate(deps: &PrPreviewServiceDeps) -> PrPreviewState {
    if deps.hostRuntime.unwrap_or_default() == PrPreviewHostRuntime::Gpui {
        return native_service::check_update(deps);
    }
    let initial = getPrPreviewState(deps);
    let Some(active) = initial.active.clone() else {
        return initial;
    };
    if !initial.available {
        return initial;
    }

    let host = deps.resolve();
    let inflight_key = format!("{}:{}:{}", host.user_data_dir, active.pr, active.commit_sha);
    {
        let mut inflight = in_flight_update_checks()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if !inflight.insert(inflight_key.clone()) {
            return initial;
        }
    }

    let result = (|| -> PrPreviewState {
        let signal = AtomicBool::new(false);
        let headers = github_headers(
            deps.githubToken.as_deref().or(env_token("GITHUB_TOKEN").as_deref()),
            deps.ghToken.as_deref().or(env_token("GH_TOKEN").as_deref()),
        );
        let persisted = read_persisted_pr_preview_state(&host.user_data_dir);
        let persisted_update = persisted.get("update").and_then(as_pr_preview_update_info);
        let previous = normalize_active_pr_preview_update(Some(&active), persisted_update.as_ref());
        let etag_key = format!("{}:{}", host.user_data_dir, active.pr);
        let resolved = resolve_pull_request_metadata_with_etag(
            active.pr,
            host.header_fetch.as_ref(),
            &signal,
            &headers,
            Some(&etag_key),
            UPDATE_CHECK_TIMEOUT_MS,
        );
        let mut next = previous.clone();

        match resolved {
            Err(PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::ForkNotAllowed,
                ..
            }) => {
                next = None;
            }
            Err(_) => {
                if let Some(prev) = &previous {
                    if prev.phase == PrPreviewUpdatePhase::Pending {
                        if matches!(
                            probe_pkg_pr_new_head(
                                &prev.latest_commit_sha,
                                host.header_fetch.as_ref(),
                                &signal,
                                UPDATE_CHECK_TIMEOUT_MS,
                            ),
                            PkgPrNewProbe::Ready { .. }
                        ) {
                            next = Some(PrPreviewUpdateInfo {
                                phase: PrPreviewUpdatePhase::Ready,
                                ..prev.clone()
                            });
                        }
                    }
                }
            }
            Ok(pull) => {
                if let Some(latest_sha) = pull.headSha {
                    if latest_sha == active.commit_sha {
                        next = None;
                    } else {
                        let cached = pr_preview_bundle_dir(&host.user_data_dir, &latest_sha)
                            .ok()
                            .and_then(|dir| read_bundle_manifest_sync(&dir))
                            .and_then(|raw| as_pr_preview_manifest(&raw));
                        let already_ready = previous
                            .as_ref()
                            .is_some_and(|p| p.latest_commit_sha == latest_sha && p.phase == PrPreviewUpdatePhase::Ready)
                            || cached.is_some_and(|m| m.pr == active.pr);
                        let mut phase = if already_ready {
                            PrPreviewUpdatePhase::Ready
                        } else {
                            PrPreviewUpdatePhase::Pending
                        };
                        if phase == PrPreviewUpdatePhase::Pending
                            && matches!(
                                probe_pkg_pr_new_head(
                                    &latest_sha,
                                    host.header_fetch.as_ref(),
                                    &signal,
                                    UPDATE_CHECK_TIMEOUT_MS,
                                ),
                                PkgPrNewProbe::Ready { .. }
                            )
                        {
                            phase = PrPreviewUpdatePhase::Ready;
                        }
                        next = Some(PrPreviewUpdateInfo {
                            latest_short_sha: short_sha(&latest_sha),
                            latest_commit_sha: latest_sha,
                            phase,
                        });
                    }
                } else if let Some(prev) = &previous {
                    if prev.phase == PrPreviewUpdatePhase::Pending {
                        if matches!(
                            probe_pkg_pr_new_head(
                                &prev.latest_commit_sha,
                                host.header_fetch.as_ref(),
                                &signal,
                                UPDATE_CHECK_TIMEOUT_MS,
                            ),
                            PkgPrNewProbe::Ready { .. }
                        ) {
                            next = Some(PrPreviewUpdateInfo {
                                phase: PrPreviewUpdatePhase::Ready,
                                ..prev.clone()
                            });
                        }
                    }
                } else if let PkgPrNewProbe::Ready { commit_sha: Some(cursor_sha) } = probe_pkg_pr_new_head(
                    &active.pr.to_string(),
                    host.header_fetch.as_ref(),
                    &signal,
                    UPDATE_CHECK_TIMEOUT_MS,
                ) {
                    if cursor_sha != active.commit_sha {
                        next = Some(PrPreviewUpdateInfo {
                            latest_short_sha: short_sha(&cursor_sha),
                            latest_commit_sha: cursor_sha,
                            phase: PrPreviewUpdatePhase::Ready,
                        });
                    }
                }
            }
        }

        let latest_persisted = read_persisted_pr_preview_state(&host.user_data_dir);
        let current_active = deps
            .runtime()
            .map(|ctx| ctx.active)
            .or_else(|| as_pr_preview_active_info(latest_persisted.get("active").unwrap_or(&Value::Null)));
        let current_persisted_update = latest_persisted.get("update").and_then(as_pr_preview_update_info);
        let current_update = normalize_active_pr_preview_update(current_active.as_ref(), current_persisted_update.as_ref());
        let same_active = current_active
            .as_ref()
            .is_some_and(|cur| cur.pr == active.pr && cur.commit_sha == active.commit_sha);
        let update_changed = current_update.as_ref().map(|u| (&u.latest_commit_sha, u.phase))
            != next.as_ref().map(|u| (&u.latest_commit_sha, u.phase));

        if same_active && update_changed {
            let mut updated = latest_persisted;
            if let Some(obj) = updated.as_object_mut() {
                match &next {
                    Some(info) => {
                        obj.insert("update".to_string(), pr_preview_update_info_to_value(info));
                    }
                    None => {
                        obj.remove("update");
                    }
                }
            }
            let _ = write_persisted_pr_preview_state(&host.user_data_dir, &updated);
            let updated_state = getPrPreviewState(deps);
            if let Some(on_state_changed) = &host.on_state_changed {
                on_state_changed(&updated_state);
            }
            return updated_state;
        }
        getPrPreviewState(deps)
    })();

    in_flight_update_checks()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .remove(&inflight_key);
    result
}

/// pr-preview.ts: stopPrPreviewUpdateMonitor
pub fn stopPrPreviewUpdateMonitor() {
    let mut slot = active_update_monitor_slot()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if let Some(flag) = slot.take() {
        flag.store(true, Ordering::SeqCst);
    }
}

fn sleep_until_stopped(stopped: &AtomicBool, delay_ms: u64) -> bool {
    let mut remaining = delay_ms;
    while remaining > 0 {
        if stopped.load(Ordering::SeqCst) {
            return true;
        }
        let step = remaining.min(50);
        std::thread::sleep(Duration::from_millis(step));
        remaining -= step;
    }
    stopped.load(Ordering::SeqCst)
}

/// pr-preview.ts: startPrPreviewUpdateMonitor
pub fn startPrPreviewUpdateMonitor(options: PrPreviewUpdateMonitorOptions) -> PrPreviewUpdateMonitorHandle {
    stopPrPreviewUpdateMonitor();
    let initial = getPrPreviewState(&options.service);
    if !initial.available || initial.active.is_none() {
        let stopped = Arc::new(AtomicBool::new(true));
        return PrPreviewUpdateMonitorHandle { stopped };
    }

    let stopped = Arc::new(AtomicBool::new(false));
    *active_update_monitor_slot()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Some(stopped.clone());

    let handle = PrPreviewUpdateMonitorHandle { stopped: stopped.clone() };
    let initial_delay = options.initialDelayMs.unwrap_or(INITIAL_UPDATE_CHECK_DELAY_MS);
    let pending_interval = options.pendingIntervalMs.unwrap_or(PENDING_UPDATE_POLL_MS);
    let idle_interval = options.idleIntervalMs.unwrap_or(IDLE_UPDATE_POLL_MS);
    let deps = options.service;

    std::thread::spawn(move || {
        let mut delay = initial_delay;
        loop {
            if sleep_until_stopped(&stopped, delay) {
                break;
            }
            let state = checkPrPreviewUpdate(&deps);
            if stopped.load(Ordering::SeqCst) || !state.available || state.active.is_none() {
                break;
            }
            delay = if state.update.as_ref().is_some_and(|u| u.phase == PrPreviewUpdatePhase::Pending) {
                pending_interval
            } else {
                idle_interval
            };
        }
    });

    handle
}

/// pr-preview.ts: exitPrPreview
pub fn exitPrPreview(deps: &PrPreviewServiceDeps) -> PrPreviewExitResult {
    if deps.hostRuntime.unwrap_or_default() == PrPreviewHostRuntime::Gpui {
        return native_service::exit(deps);
    }
    if !deps.is_preview_feature_available() && deps.hostRuntime.unwrap_or_default() == PrPreviewHostRuntime::Electron {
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
    stopPrPreviewUpdateMonitor();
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
    if let Some(changed) = &host.on_state_changed {
        changed(&getPrPreviewState(deps));
    }
    if deps.hostRuntime.unwrap_or_default() == PrPreviewHostRuntime::Gpui && host.runtime_context.is_none() {
        return PrPreviewExitResult { status: PrPreviewExitStatus::Noop, error: None };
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
        crate::release::pr_preview_runtime::pr_preview_test_guard()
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
            hostRuntime: Some(PrPreviewHostRuntime::Electron),
            runtimeContext: Some(Arc::new(|| None)),
            hostCompat: Some(compat()),
            platform: Some("win32".into()),
            arch: Some("x64".into()),
            now: Some(Arc::new(|| 0.0)),
            ..Default::default()
        }
    }

    struct NativePreviewFixture(PathBuf);

    impl NativePreviewFixture {
        fn new() -> Self {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp")
                .join(format!("native-preview-service-{}", uuid_v4_string()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for NativePreviewFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_admission_uses_real_host_channel_and_runtime_fingerprint() {
        let _guard = guard();
        set_pr_preview_runtime_context(None);
        let native = native_pr_preview_service_deps();
        let resolved = native.resolve();
        assert_eq!(resolved.host_version, crate::release::pr_preview_launcher::host_identity().0);
        assert_eq!(resolved.is_packaged, !cfg!(debug_assertions));
        assert_eq!(resolved.platform, native_preview_platform());
        assert_eq!(resolved.arch, native_preview_arch());
        assert_eq!(native.hostRuntime, Some(PrPreviewHostRuntime::Gpui));
        assert!(resolved.host_compat.electron_version.is_empty());
        let home = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_ne!(native_pr_preview_user_data_dir(home, "1.0.0", true), native_pr_preview_user_data_dir(home, "1.0.0-canary.1", true));
        assert_ne!(native_pr_preview_user_data_dir(home, "1.0.0", true), native_pr_preview_user_data_dir(home, "1.0.0", false));

        let fixture = NativePreviewFixture::new();
        let mut deps = base_deps(&fixture.0);
        assert_eq!(deps.host_issue(), None);
        deps.hostVersion = Some("1.2.3".into());
        assert_eq!(deps.host_issue().unwrap().code, PrPreviewStartFailureCode::Unavailable);
        deps.isPackaged = Some(false);
        assert_eq!(deps.host_issue(), None);
        deps.hostRuntime = Some(PrPreviewHostRuntime::Gpui);
        assert_eq!(deps.host_issue(), None);
        deps.arch = Some("unsupported".into());
        assert_eq!(deps.host_issue().unwrap().code, PrPreviewStartFailureCode::IncompatibleAbi);
        deps.arch = Some("x64".into());
        deps.hostRuntime = Some(PrPreviewHostRuntime::Electron);
        deps.hostCompat.as_mut().unwrap().electron_major = 31;
        assert_eq!(deps.host_issue().unwrap().code, PrPreviewStartFailureCode::IncompatibleAbi);
        deps.hostCompat = Some(compat());
        deps.hostCompat.as_mut().unwrap().node_pty_version.clear();
        assert_eq!(deps.host_issue().unwrap().code, PrPreviewStartFailureCode::IncompatibleAbi);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_stream_preserves_binary_and_emits_incremental_progress() {
        let body: Vec<u8> = (0..200_000).map(|n| (n % 256) as u8).collect();
        let mut reader = std::io::Cursor::new(body.clone());
        let observed = Arc::new(Mutex::new(Vec::new()));
        let progress_log = observed.clone();
        let callback: Arc<dyn Fn(&PrPreviewProgress) + Send + Sync> = Arc::new(move |progress| progress_log.lock().unwrap().push(progress.clone()));
        let clock = AtomicUsize::new(0);
        let now = || clock.fetch_add(80, Ordering::SeqCst) as f64;
        let result = read_preview_download_body(&mut reader, 42, Some(body.len() as u64), &AtomicBool::new(false), Some(&callback), &now).unwrap();
        assert_eq!(result, body);
        let observed = observed.lock().unwrap();
        assert!(observed.len() > 2);
        assert_eq!(observed[0].downloaded_bytes, Some(65_536.));
        assert_eq!(observed.last().unwrap().downloaded_bytes, Some(200_000.));
        assert!(observed.iter().all(|p| p.phase == PrPreviewProgressPhase::Downloading && p.total_bytes == Some(200_000.)));
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_stream_observes_cancel_and_size_admission_before_reading_more() {
        let signal = Arc::new(AtomicBool::new(false));
        let cancel = signal.clone();
        let callback: Arc<dyn Fn(&PrPreviewProgress) + Send + Sync> = Arc::new(move |_| cancel.store(true, Ordering::SeqCst));
        let mut reader = std::io::Cursor::new(vec![0xff; 200_000]);
        let clock = AtomicUsize::new(0);
        let now = || clock.fetch_add(80, Ordering::SeqCst) as f64;
        assert!(read_preview_download_body(&mut reader, 42, None, &signal, Some(&callback), &now).unwrap_err().contains("cancelled"));
        assert_eq!(reader.position(), 65_536);
        let mut reader = std::io::Cursor::new(vec![0xff; 32]);
        assert!(read_preview_download_body(&mut reader, 42, Some(MAX_PREVIEW_DOWNLOAD_BYTES + 1), &AtomicBool::new(false), None, &|| 0.).unwrap_err().contains("size limit"));
        assert_eq!(reader.position(), 0);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_stream_requests_get_and_preserves_gzip_over_http() {
        let body = bundle_tgz(&manifest_json(42));
        let response_body = body.clone();
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut peer = loop {
                match listener.accept() {
                    Ok((peer, _)) => break peer,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(1)),
                    Err(error) => panic!("preview fixture accept failed: {error}"),
                }
            };
            peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && request.len() < 4096 {
                peer.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            peer.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", response_body.len()).as_bytes()).unwrap();
            peer.write_all(&response_body).unwrap();
            String::from_utf8(request).unwrap()
        });
        let download = download_tarball_stream(&format!("http://{address}/preview.tgz"), 42, &AtomicBool::new(false), None, &|| 0.);
        let request = server.join().unwrap();
        assert!(request.starts_with("GET /preview.tgz HTTP/1.1\r\n"));
        let TarballDownload::Ok { buffer } = download else { panic!("binary preview download failed"); };
        assert_eq!(buffer, body);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_cancellation_prevents_extract_or_activation_and_cleans_staging() {
        let _guard = guard();
        for phase in [PrPreviewProgressPhase::Extracting, PrPreviewProgressPhase::Verifying] {
            let fixture = NativePreviewFixture::new();
            let fetch = Arc::new(StubFetch::default());
            fetch.push("/pulls/42", Ok(pull_response(SHA, "MoonshotAI/kimi-code")));
            fetch.push("pkg.pr.new", Ok(tarball_response(bundle_tgz(&manifest_json(42)))));
            let signal = Arc::new(AtomicBool::new(false));
            let cancel = signal.clone();
            let mut deps = base_deps(&fixture.0);
            deps.fetchImpl = Some(fetch);
            deps.cancelSignal = Some(signal);
            deps.onProgress = Some(Arc::new(move |progress| {
                if progress.phase == phase { cancel.store(true, Ordering::SeqCst); }
            }));
            deps.triggerRelaunch = Some(Arc::new(|| panic!("cancelled preview must not relaunch")));
            assert_eq!(startPrPreview("42", &deps), PrPreviewStartResult::Cancelled);
            let user_data = fixture.0.to_string_lossy();
            assert!(!pr_preview_state_path(&user_data).exists());
            assert!(!pr_preview_bundle_dir(&user_data, SHA).unwrap().exists());
            let staged = pr_preview_staging_dir(&user_data);
            assert!(!staged.exists() || std::fs::read_dir(staged).unwrap().next().is_none());
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_exit_cleans_a_stable_host_selection_without_relaunching() {
        let _guard = guard();
        let fixture = NativePreviewFixture::new();
        let mut deps = base_deps(&fixture.0);
        deps.hostRuntime = Some(PrPreviewHostRuntime::Gpui);
        deps.hostVersion = Some("1.2.3".into());
        deps.triggerRelaunch = Some(Arc::new(|| panic!("the native host is already running")));
        let user_data = fixture.0.to_string_lossy();
        write_persisted_pr_preview_state(&user_data, &json!({"active": active_json(42), "bootFailures": 2})).unwrap();
        let state = getPrPreviewState(&deps);
        assert!(!state.available);
        assert_eq!(state.active.as_ref().unwrap().pr, 42);
        assert_eq!(exitPrPreview(&deps), PrPreviewExitResult { status: PrPreviewExitStatus::Noop, error: None });
        assert!(read_persisted_pr_preview_state(&user_data)["active"].is_null());
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_exit_reports_persistence_failure_before_state_notification() {
        let _guard = guard();
        let fixture = NativePreviewFixture::new();
        let mut deps = base_deps(&fixture.0);
        let user_data = fixture.0.to_string_lossy();
        write_persisted_pr_preview_state(&user_data, &json!({"active": active_json(42)})).unwrap();
        let state_path = pr_preview_state_path(&user_data);
        let saved_path = fixture.0.join("saved-state.json");
        deps.shouldBlockRelaunch = Some(Arc::new(move || {
            std::fs::rename(&state_path, &saved_path).unwrap();
            std::fs::create_dir(&state_path).unwrap();
            false
        }));
        let notified = Arc::new(AtomicUsize::new(0));
        let notification_count = notified.clone();
        deps.onStateChanged = Some(Arc::new(move |_| { notification_count.fetch_add(1, Ordering::SeqCst); }));
        deps.triggerRelaunch = Some(Arc::new(|| panic!("failed persistence must not relaunch")));
        let result = exitPrPreview(&deps);
        assert_eq!(result.status, PrPreviewExitStatus::Error);
        assert!(result.error.is_some_and(|error| !error.is_empty()));
        assert_eq!(notified.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read_dir(pr_preview_root_dir(&user_data)).unwrap().count(), 1);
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
        dismissPrPreviewRollbackNotice(&deps).unwrap();
        let persisted = read_persisted_pr_preview_state(&user_data);
        assert_eq!(persisted.get("lastRollback"), Some(&Value::Null));
        assert_eq!(persisted.get("bootFailures").and_then(Value::as_i64), Some(2));

        let mut stable = base_deps(&dir);
        stable.hostVersion = Some("1.2.3".into());
        write_persisted_pr_preview_state(
            &user_data,
            &json!({"schemaVersion": 1, "active": null, "bootFailures": 0, "lastRollback": {"reason": "x"}}),
        )
        .unwrap();
        dismissPrPreviewRollbackNotice(&stable).unwrap();
        assert_eq!(read_persisted_pr_preview_state(&user_data).get("lastRollback"), Some(&Value::Null));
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

    #[derive(Default)]
    struct StubHeaderFetch {
        responses: Mutex<Vec<(String, Result<PrPreviewHttpResponse, String>)>>,
        calls: Mutex<Vec<(String, String, Vec<(String, String)>)>>,
    }

    impl StubHeaderFetch {
        fn push(&self, url_part: &str, response: Result<PrPreviewHttpResponse, String>) {
            self.responses.lock().unwrap().push((url_part.to_string(), response));
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl PrPreviewHeaderFetch for StubHeaderFetch {
        fn fetch(&self, url: &str, init: &FetchInit) -> Result<PrPreviewHttpResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((init.method.clone(), url.to_string(), init.headers.clone()));
            let mut responses = self.responses.lock().unwrap();
            let index = responses
                .iter()
                .position(|(part, _)| url.contains(part.as_str()))
                .expect("unexpected header fetch");
            responses.remove(index).1
        }
    }

    #[core::prelude::v1::test]
    fn probes_pkg_pr_new_head_and_parses_commit_key() {
        let header_fetch = StubHeaderFetch::default();
        let next_sha = "b".repeat(40);
        header_fetch.push(
            &next_sha,
            Ok(PrPreviewHttpResponse {
                ok: true,
                status: 200,
                headers: vec![("x-commit-key".to_string(), format!("moonshotai/kimi-code:{}", next_sha.to_uppercase()))],
                body: Vec::new(),
            }),
        );
        header_fetch.push(
            "@42",
            Ok(PrPreviewHttpResponse {
                ok: false,
                status: 404,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        );
        header_fetch.push(
            "@99",
            Ok(PrPreviewHttpResponse {
                ok: false,
                status: 503,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        );
        let signal = AtomicBool::new(false);
        assert_eq!(
            probe_pkg_pr_new_head(&next_sha, &header_fetch, &signal, UPDATE_CHECK_TIMEOUT_MS),
            PkgPrNewProbe::Ready { commit_sha: Some(next_sha) }
        );
        assert_eq!(
            probe_pkg_pr_new_head("42", &header_fetch, &signal, UPDATE_CHECK_TIMEOUT_MS),
            PkgPrNewProbe::NotFound
        );
        assert_eq!(
            probe_pkg_pr_new_head("99", &header_fetch, &signal, UPDATE_CHECK_TIMEOUT_MS),
            PkgPrNewProbe::Unavailable
        );
        assert_eq!(header_fetch.calls()[0].0, "HEAD");
    }

    #[core::prelude::v1::test]
    fn resolve_metadata_caches_and_reuses_etag_on_304() {
        let _guard = guard();
        let header_fetch = StubHeaderFetch::default();
        let etag_key = format!("test-etag-{}", uuid_v4_string());
        header_fetch.push(
            "/pulls/42",
            Ok(PrPreviewHttpResponse {
                ok: true,
                status: 200,
                headers: vec![("etag".to_string(), "W/\"abc\"".to_string())],
                body: json!({
                    "head": { "sha": SHA, "ref": "feat", "repo": { "full_name": "MoonshotAI/kimi-code" } },
                    "title": "Cached Title",
                    "user": { "login": "alice" }
                })
                .to_string()
                .into_bytes(),
            }),
        );
        header_fetch.push(
            "/pulls/42",
            Ok(PrPreviewHttpResponse {
                ok: false,
                status: 304,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        );
        let signal = AtomicBool::new(false);
        let headers = github_headers(None, None);
        let first = resolve_pull_request_metadata_with_etag(
            42,
            &header_fetch,
            &signal,
            &headers,
            Some(&etag_key),
            UPDATE_CHECK_TIMEOUT_MS,
        )
        .unwrap();
        let second = resolve_pull_request_metadata_with_etag(
            42,
            &header_fetch,
            &signal,
            &headers,
            Some(&etag_key),
            UPDATE_CHECK_TIMEOUT_MS,
        )
        .unwrap();
        assert_eq!(first, second);
        let second_headers = &header_fetch.calls()[1].2;
        assert!(second_headers.iter().any(|(k, v)| k == "if-none-match" && v == "W/\"abc\""));
    }

    #[core::prelude::v1::test]
    fn check_update_transitions_pending_to_ready_and_clears_on_same_sha_or_fork() {
        let _guard = guard();
        let dir = temp_dir("update-check");
        let user_data = dir.to_string_lossy().into_owned();
        let next_sha = "b".repeat(40);
        std::fs::create_dir_all(pr_preview_root_dir(&user_data)).unwrap();
        write_persisted_pr_preview_state(
            &user_data,
            &json!({
                "schemaVersion": 1,
                "active": active_json(42),
                "bootFailures": 0,
                "lastRollback": null
            }),
        )
        .unwrap();

        let state_events = Arc::new(Mutex::new(Vec::new()));
        let events_sink = state_events.clone();
        let mut deps = base_deps(&dir);
        deps.onStateChanged = Some(Arc::new(move |state: &PrPreviewState| {
            events_sink.lock().unwrap().push(state.update.clone());
        }));

        // 1. New SHA with 404 HEAD -> pending
        let hf = Arc::new(StubHeaderFetch::default());
        hf.push(
            "/pulls/42",
            Ok(PrPreviewHttpResponse {
                ok: true,
                status: 200,
                headers: Vec::new(),
                body: json!({
                    "head": { "sha": next_sha, "ref": "feat", "repo": { "full_name": "MoonshotAI/kimi-code" } },
                    "title": "PR 42"
                })
                .to_string()
                .into_bytes(),
            }),
        );
        hf.push(
            &next_sha,
            Ok(PrPreviewHttpResponse { ok: false, status: 404, headers: Vec::new(), body: Vec::new() }),
        );
        deps.headerFetch = Some(hf);
        let state = checkPrPreviewUpdate(&deps);
        assert_eq!(state.update.as_ref().map(|u| u.phase), Some(PrPreviewUpdatePhase::Pending));

        // 2. Same SHA now returns 200 HEAD -> ready
        let hf = Arc::new(StubHeaderFetch::default());
        hf.push(
            "/pulls/42",
            Ok(PrPreviewHttpResponse {
                ok: true,
                status: 200,
                headers: Vec::new(),
                body: json!({
                    "head": { "sha": next_sha, "ref": "feat", "repo": { "full_name": "MoonshotAI/kimi-code" } },
                    "title": "PR 42"
                })
                .to_string()
                .into_bytes(),
            }),
        );
        hf.push(
            &next_sha,
            Ok(PrPreviewHttpResponse { ok: true, status: 200, headers: Vec::new(), body: Vec::new() }),
        );
        deps.headerFetch = Some(hf);
        let state = checkPrPreviewUpdate(&deps);
        assert_eq!(state.update.as_ref().map(|u| u.phase), Some(PrPreviewUpdatePhase::Ready));

        // 3. Fork error clears update
        let hf = Arc::new(StubHeaderFetch::default());
        hf.push(
            "/pulls/42",
            Ok(PrPreviewHttpResponse {
                ok: true,
                status: 200,
                headers: Vec::new(),
                body: json!({
                    "head": { "sha": next_sha, "ref": "feat", "repo": { "full_name": "fork/kimi-code" } }
                })
                .to_string()
                .into_bytes(),
            }),
        );
        deps.headerFetch = Some(hf);
        let state = checkPrPreviewUpdate(&deps);
        assert_eq!(state.update, None);
        assert_eq!(state_events.lock().unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn start_and_stop_update_monitor_lifecycle() {
        let _guard = guard();
        let dir = temp_dir("monitor");
        let deps = base_deps(&dir);
        let handle = startPrPreviewUpdateMonitor(PrPreviewUpdateMonitorOptions {
            service: deps,
            initialDelayMs: Some(50),
            pendingIntervalMs: Some(50),
            idleIntervalMs: Some(50),
        });
        assert!(handle.is_stopped());
        stopPrPreviewUpdateMonitor();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn native_payload_tgz(root: &Path, sha: &str, corrupt: bool) -> (Vec<u8>,String) {
        let (manifest,hash) = crate::release::pr_preview_native::fixtures::write_bundle(root,"win32-x64",sha,None);
        if corrupt { std::fs::write(root.join("assets/index.html"),b"changed-payload").unwrap(); }
        let mut tar = Vec::new();
        push_tar_entry(&mut tar,"package/gpui-manifest.json",&std::fs::read(root.join("gpui-manifest.json")).unwrap());
        for entry in manifest["files"].as_array().unwrap() {
            let path = entry["path"].as_str().unwrap();
            push_tar_entry(&mut tar,&format!("package/{path}"),&std::fs::read(root.join(path)).unwrap());
        }
        tar.extend_from_slice(&[0;1024]);
        let mut encoder = GzEncoder::new(Vec::new(),Compression::default());
        encoder.write_all(&tar).unwrap();
        (encoder.finish().unwrap(),hash)
    }

    fn native_ci_status(sha: &str, hash: &str) -> FetchResponse {
        response(200,&json!([{"context":"gpui-preview/win32-x64","state":"success","creator":{"login":"github-actions[bot]"},
            "description":format!("sha256:{hash}"),"target_url":crate::release::pr_preview_native::native_package_url("win32-x64",sha).unwrap()}]).to_string())
    }

    fn native_service_fixture(dir: &Path, fetch: Arc<StubFetch>, relaunches: Arc<AtomicUsize>) -> PrPreviewServiceDeps {
        let mut deps = base_deps(dir);
        deps.hostRuntime = Some(PrPreviewHostRuntime::Gpui);
        deps.fetchImpl = Some(fetch);
        deps.triggerRelaunch = Some(Arc::new(move || { relaunches.fetch_add(1,Ordering::SeqCst); }));
        deps.cancelSignal = Some(Arc::new(AtomicBool::new(false)));
        deps
    }

    fn queue_native_payload(fetch: &StubFetch, sha: &str, hash: &str, tgz: Vec<u8>) {
        fetch.push("/pulls/42",Ok(pull_response(sha,"MoonshotAI/kimi-code")));
        fetch.push("/statuses",Ok(native_ci_status(sha,hash)));
        fetch.push("gpui-win32-x64-preview@",Ok(tarball_response(tgz)));
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_download_verify_cache_activate_and_exit_contract() {
        let _guard = guard();
        let fixture = crate::release::pr_preview_native::fixtures::Fixture::new();
        let (tgz,hash) = native_payload_tgz(&fixture.0.join("payload"),SHA,false);
        let fetch = Arc::new(StubFetch::default());
        queue_native_payload(&fetch,SHA,&hash,tgz);
        let relaunches = Arc::new(AtomicUsize::new(0));
        let mut deps = native_service_fixture(&fixture.0,fetch.clone(),relaunches.clone());
        let phases = Arc::new(Mutex::new(Vec::new()));
        let observed = phases.clone();
        deps.onProgress = Some(Arc::new(move |progress| observed.lock().unwrap().push(progress.phase)));
        let PrPreviewStartResult::Relaunching(active) = startPrPreview("42",&deps) else { panic!("Native download did not activate"); };
        assert!(active.native_included);
        assert!(!active.native_fallback);
        assert_eq!(active.commit_sha,SHA);
        assert_eq!(relaunches.load(Ordering::SeqCst),1);
        let state = read_persisted_pr_preview_state(&deps.user_data_dir());
        assert_eq!(state["native"]["manifestSha256"],hash);
        assert_eq!(state["active"]["commitSha"],SHA);
        let cache = crate::release::pr_preview_native::native_bundle_dir(&deps.user_data_dir(),SHA).unwrap();
        assert_eq!(std::fs::read(cache.join("assets/index.html")).unwrap(),b"native-preview-resource");
        assert!(pr_preview_root_dir(&deps.user_data_dir()).join("gpui-trust").join(format!("{SHA}.json")).is_file());
        let phases = phases.lock().unwrap();
        for phase in [PrPreviewProgressPhase::Resolving,PrPreviewProgressPhase::Downloading,PrPreviewProgressPhase::Extracting,PrPreviewProgressPhase::Verifying,PrPreviewProgressPhase::Ready] { assert!(phases.contains(&phase)); }
        drop(phases);
        fetch.push("/pulls/42",Ok(pull_response(SHA,"MoonshotAI/kimi-code")));
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Relaunching(_)));
        assert_eq!(fetch.calls().len(),4);
        let running = runtime_context("1.2.3-canary.1",active);
        deps.runtimeContext = Some(Arc::new(move || Some(running.clone())));
        assert_eq!(exitPrPreview(&deps).status,PrPreviewExitStatus::Relaunching);
        assert_eq!(relaunches.load(Ordering::SeqCst),3);
        assert!(read_persisted_pr_preview_state(&deps.user_data_dir())["active"].is_null());
        deps.runtimeContext = Some(Arc::new(|| None));
        assert_eq!(exitPrPreview(&deps).status,PrPreviewExitStatus::Noop);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_rejects_untrusted_status_forks_and_corrupt_downloads() {
        let _guard = guard();
        for case in ["status","fork","corrupt"] {
            let fixture = crate::release::pr_preview_native::fixtures::Fixture::new();
            let fetch = Arc::new(StubFetch::default());
            if case == "fork" { fetch.push("/pulls/42",Ok(pull_response(SHA,"outside/fork"))); }
            else {
                let (tgz,hash) = native_payload_tgz(&fixture.0.join("payload"),SHA,case == "corrupt");
                if case == "corrupt" { queue_native_payload(&fetch,SHA,&hash,tgz); }
                else {
                    fetch.push("/pulls/42",Ok(pull_response(SHA,"MoonshotAI/kimi-code")));
                    fetch.push("/statuses",Ok(response(200,"[]")));
                }
            }
            let relaunches = Arc::new(AtomicUsize::new(0));
            let deps = native_service_fixture(&fixture.0,fetch.clone(),relaunches.clone());
            let result = startPrPreview("42",&deps);
            let expected = match case {"fork" => PrPreviewStartFailureCode::ForkNotAllowed,"corrupt" => PrPreviewStartFailureCode::CorruptBundle,_ => PrPreviewStartFailureCode::ArtifactNotReady};
            assert!(matches!(result,PrPreviewStartResult::Error {code,..} if code == expected),"{case}");
            assert_eq!(relaunches.load(Ordering::SeqCst),0);
            assert!(read_persisted_pr_preview_state(&deps.user_data_dir())["active"].is_null());
            assert!(!pr_preview_root_dir(&deps.user_data_dir()).join("gpui-trust").exists());
            if case == "corrupt" { assert_eq!(std::fs::read_dir(pr_preview_root_dir(&deps.user_data_dir()).join("gpui-staging")).unwrap().count(),0); }
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_cancel_and_block_do_not_change_selection_or_relaunch() {
        let _guard = guard();
        let fixture = crate::release::pr_preview_native::fixtures::Fixture::new();
        let fetch = Arc::new(StubFetch::default());
        let relaunches = Arc::new(AtomicUsize::new(0));
        let mut deps = native_service_fixture(&fixture.0,fetch.clone(),relaunches.clone());
        deps.cancelSignal.as_ref().unwrap().store(true,Ordering::SeqCst);
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Cancelled));
        assert!(fetch.calls().is_empty());
        deps.cancelSignal.as_ref().unwrap().store(false,Ordering::SeqCst);
        let (tgz,hash) = native_payload_tgz(&fixture.0.join("payload"),SHA,false);
        queue_native_payload(&fetch,SHA,&hash,tgz);
        deps.shouldBlockRelaunch = Some(Arc::new(|| true));
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Cancelled));
        assert_eq!(relaunches.load(Ordering::SeqCst),0);
        assert!(read_persisted_pr_preview_state(&deps.user_data_dir())["active"].is_null());
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_phase_cancellation_cleans_owned_stage_without_activation() {
        let _guard = guard();
        for phase in [PrPreviewProgressPhase::Extracting,PrPreviewProgressPhase::Verifying] {
            let fixture = crate::release::pr_preview_native::fixtures::Fixture::new();
            let (tgz,hash) = native_payload_tgz(&fixture.0.join("payload"),SHA,false);
            let fetch = Arc::new(StubFetch::default());
            queue_native_payload(&fetch,SHA,&hash,tgz);
            let relaunches = Arc::new(AtomicUsize::new(0));
            let mut deps = native_service_fixture(&fixture.0,fetch,relaunches.clone());
            let signal = deps.cancelSignal.clone().unwrap();
            deps.onProgress = Some(Arc::new(move |progress| { if progress.phase == phase { signal.store(true,Ordering::SeqCst); } }));
            assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Cancelled));
            assert_eq!(relaunches.load(Ordering::SeqCst),0);
            assert!(!pr_preview_state_path(&deps.user_data_dir()).exists());
            assert!(!crate::release::pr_preview_native::native_bundle_dir(&deps.user_data_dir(),SHA).unwrap().exists());
            assert_eq!(std::fs::read_dir(pr_preview_root_dir(&deps.user_data_dir()).join("gpui-staging")).unwrap().count(),0);
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_running_update_waits_for_trusted_new_platform_artifact() {
        let _guard = guard();
        let fixture = crate::release::pr_preview_native::fixtures::Fixture::new();
        let (tgz,hash) = native_payload_tgz(&fixture.0.join("payload"),SHA,false);
        let fetch = Arc::new(StubFetch::default());
        queue_native_payload(&fetch,SHA,&hash,tgz);
        let relaunches = Arc::new(AtomicUsize::new(0));
        let mut deps = native_service_fixture(&fixture.0,fetch.clone(),relaunches.clone());
        let PrPreviewStartResult::Relaunching(active) = startPrPreview("42",&deps) else { panic!("Initial native preview did not activate"); };
        let running = runtime_context("1.2.3-canary.1",active);
        deps.runtimeContext = Some(Arc::new(move || Some(running.clone())));
        let next = "1".repeat(40);
        fetch.push("/pulls/42",Ok(pull_response(&next,"MoonshotAI/kimi-code")));
        fetch.push("/statuses",Ok(response(200,"[]")));
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Error {code:PrPreviewStartFailureCode::ArtifactNotReady,..}));
        let state = read_persisted_pr_preview_state(&deps.user_data_dir());
        assert_eq!(state["active"]["commitSha"],SHA);
        assert_eq!(state["update"]["phase"],"pending");
        assert_eq!(relaunches.load(Ordering::SeqCst),1);
        fetch.push("/pulls/42",Ok(pull_response(&next,"MoonshotAI/kimi-code")));
        fetch.push("/statuses",Ok(native_ci_status(&next,&"a".repeat(64))));
        let checked = checkPrPreviewUpdate(&deps);
        assert_eq!(checked.update.unwrap().phase,PrPreviewUpdatePhase::Ready);
        assert_eq!(read_persisted_pr_preview_state(&deps.user_data_dir())["active"]["commitSha"],SHA);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_corrupt_cache_is_not_reused_without_new_verified_download() {
        let _guard = guard();
        let fixture = crate::release::pr_preview_native::fixtures::Fixture::new();
        let (tgz,hash) = native_payload_tgz(&fixture.0.join("payload"),SHA,false);
        let fetch = Arc::new(StubFetch::default());
        queue_native_payload(&fetch,SHA,&hash,tgz);
        let relaunches = Arc::new(AtomicUsize::new(0));
        let deps = native_service_fixture(&fixture.0,fetch.clone(),relaunches.clone());
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Relaunching(_)));
        let cache = crate::release::pr_preview_native::native_bundle_dir(&deps.user_data_dir(),SHA).unwrap();
        std::fs::write(cache.join("assets/index.html"),b"tampered").unwrap();
        fetch.push("/pulls/42",Ok(pull_response(SHA,"MoonshotAI/kimi-code")));
        fetch.push("/statuses",Ok(response(200,"[]")));
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Error {code:PrPreviewStartFailureCode::ArtifactNotReady,..}));
        assert_eq!(relaunches.load(Ordering::SeqCst),1);
        let (tgz,_) = native_payload_tgz(&fixture.0.join("replacement"),SHA,false);
        queue_native_payload(&fetch,SHA,&hash,tgz);
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Relaunching(_)));
        assert_eq!(std::fs::read(cache.join("assets/index.html")).unwrap(),b"native-preview-resource");
        assert_eq!(std::fs::read_dir(pr_preview_root_dir(&deps.user_data_dir()).join("gpui-quarantine")).unwrap().count(),1);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_restart_failure_restores_activation_and_exit_state() {
        let _guard = guard();
        let fixture = crate::release::pr_preview_native::fixtures::Fixture::new();
        let (tgz,hash) = native_payload_tgz(&fixture.0.join("payload"),SHA,false);
        let fetch = Arc::new(StubFetch::default());
        queue_native_payload(&fetch,SHA,&hash,tgz);
        let mut deps = native_service_fixture(&fixture.0,fetch.clone(),Arc::new(AtomicUsize::new(0)));
        let PrPreviewStartResult::Relaunching(active) = startPrPreview("42",&deps) else { panic!("Initial native preview did not activate"); };
        let mut previous = read_persisted_pr_preview_state(&deps.user_data_dir());
        previous["bootFailures"] = json!(2);
        write_persisted_pr_preview_state(&deps.user_data_dir(),&previous).unwrap();
        let mut running = runtime_context("1.2.3-canary.1",active);
        running.request_exit = Some(Arc::new(|| Err("launcher is closed".into())));
        deps.runtimeContext = Some(Arc::new(move || Some(running.clone())));
        deps.triggerRelaunch = None;
        assert_eq!(exitPrPreview(&deps).status,PrPreviewExitStatus::Error);
        assert_eq!(read_persisted_pr_preview_state(&deps.user_data_dir()),previous);
        fetch.push("/pulls/42",Ok(pull_response(SHA,"MoonshotAI/kimi-code")));
        assert!(matches!(startPrPreview("42",&deps),PrPreviewStartResult::Error {code:PrPreviewStartFailureCode::NetworkError,..}));
        assert_eq!(read_persisted_pr_preview_state(&deps.user_data_dir()),previous);
    }
}
