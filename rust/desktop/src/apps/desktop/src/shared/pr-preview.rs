//! Port of apps/desktop/src/shared/pr-preview.ts (validators and input parsing).

use serde_json::Value;

pub const PR_PREVIEW_REPO_FULL_NAME: &str = "MoonshotAI/kimi-code";
pub const PR_PREVIEW_PACKAGE_NAME: &str = "@moonshot-ai/kimi-code-desktop-preview";

pub fn pr_preview_backend_executable_name(platform: &str) -> &'static str {
    if platform == "win32" {
        "kimi-desktop-backend.exe"
    } else {
        "kimi-desktop-backend"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostCompatFingerprint {
    pub desktop_version: String,
    pub electron_version: String,
    pub electron_major: u64,
    pub node_pty_version: String,
    pub native_source_hash: String,
    pub windows_bash_lock_hash: String,
    pub backend_source_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrPreviewManifest {
    pub schema_version: u32,
    pub repo: String,
    pub head_repo: String,
    pub pr: u64,
    pub commit_sha: String,
    pub branch: String,
    pub title: Option<String>,
    pub built_at: String,
    pub desktop_version: String,
    pub electron_version: String,
    pub electron_major: u64,
    pub node_pty_version: String,
    pub native_source_hash: String,
    pub native_platforms: Vec<String>,
    pub windows_bash_lock_hash: String,
    pub backend_source_hash: String,
    pub backend_platforms: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrPreviewActiveInfo {
    pub pr: u64,
    pub commit_sha: String,
    pub short_sha: String,
    pub branch: String,
    pub title: Option<String>,
    pub author: Option<String>,
    pub built_at: String,
    pub activated_at: String,
    pub native_included: bool,
    pub native_fallback: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrPreviewRollbackReason {
    CrashLoop,
    BootError,
    IncompatibleHost,
    MissingBundle,
    DisabledByFlag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrPreviewRollbackNotice {
    pub pr: u64,
    pub commit_sha: String,
    pub short_sha: String,
    pub branch: String,
    pub title: Option<String>,
    pub reason: PrPreviewRollbackReason,
    pub detail: Option<String>,
    pub rolled_back_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrPreviewUpdatePhase {
    Pending,
    Ready,
}

impl PrPreviewUpdatePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Ready => "ready",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrPreviewUpdateInfo {
    pub latest_commit_sha: String,
    pub latest_short_sha: String,
    pub phase: PrPreviewUpdatePhase,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrPreviewState {
    pub available: bool,
    pub host_version: String,
    pub active: Option<PrPreviewActiveInfo>,
    pub last_rollback: Option<PrPreviewRollbackNotice>,
    pub update: Option<PrPreviewUpdateInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrPreviewProgressPhase {
    Resolving,
    Downloading,
    Extracting,
    Verifying,
    Ready,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrPreviewProgress {
    pub pr: u64,
    pub phase: PrPreviewProgressPhase,
    pub downloaded_bytes: Option<f64>,
    pub total_bytes: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrPreviewStartFailureCode {
    InvalidPr,
    NotFound,
    ForkNotAllowed,
    ArtifactNotReady,
    IncompatibleAbi,
    CorruptBundle,
    NetworkError,
    Cancelled,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrPreviewStartResult {
    Relaunching(PrPreviewActiveInfo),
    Cancelled,
    Unavailable,
    Error {
        code: PrPreviewStartFailureCode,
        message: String,
        detail: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrPreviewExitStatus {
    Relaunching,
    Noop,
    Cancelled,
    Unavailable,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrPreviewExitResult {
    pub status: PrPreviewExitStatus,
    pub error: Option<String>,
}

fn is_record(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

fn is_pos_int(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    let number = value.as_f64()?;
    if !number.is_finite() || number.trunc() != number || number <= 0.0 || number > 9_007_199_254_740_991.0 {
        return None;
    }
    Some(number as u64)
}

fn is_non_neg_num(value: Option<&Value>) -> Option<f64> {
    let number = value?.as_f64()?;
    if number.is_finite() && number >= 0.0 {
        Some(number)
    } else {
        None
    }
}

fn is_str(value: Option<&Value>) -> Option<&str> {
    value?.as_str()
}

fn is_commit_sha(value: Option<&Value>) -> Option<&str> {
    let text = is_str(value)?;
    if text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(text)
    } else {
        None
    }
}

fn parse_github_pr_path(path: &str) -> Option<u64> {
    let path = path.trim_start_matches('/');
    let mut parts = path.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if parts.next()? != "pull" {
        return None;
    }
    let number = parts.next()?;
    let full_name = format!("{owner}/{repo}");
    if !full_name.eq_ignore_ascii_case(PR_PREVIEW_REPO_FULL_NAME) {
        return None;
    }
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let parsed: f64 = number.parse().ok()?;
    if parsed > 9_007_199_254_740_991.0 || parsed <= 0.0 {
        return None;
    }
    Some(parsed as u64)
}

fn parse_url_pr_number(raw: &str) -> Option<u64> {
    let scheme_end = raw.find("://")?;
    let scheme = &raw[..scheme_end];
    if scheme.is_empty()
        || !scheme
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic())
        || !scheme
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return None;
    }
    let rest = &raw[scheme_end + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let hostname = host_port.split(':').next().unwrap_or(host_port);
    if !hostname.eq_ignore_ascii_case("github.com") {
        return None;
    }
    let tail = &rest[authority_end..];
    let path_end = tail.find(['?', '#']).unwrap_or(tail.len());
    let path = &tail[..path_end];
    parse_github_pr_path(path)
}

pub fn parse_pr_number_input(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower.strip_prefix("pr").map(str::trim_start).unwrap_or(&lower);
    let rest = rest.strip_prefix('#').unwrap_or(rest);
    if !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()) {
        let parsed: f64 = rest.parse().ok()?;
        if parsed.is_finite() && parsed.trunc() == parsed && parsed > 0.0 && parsed <= 9_007_199_254_740_991.0 {
            return Some(parsed as u64);
        }
        return None;
    }
    parse_url_pr_number(trimmed)
}

pub fn as_pr_preview_manifest(value: &Value) -> Option<PrPreviewManifest> {
    let record = is_record(value)?;
    if record.get("schemaVersion").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let repo = is_str(record.get("repo"))?.to_string();
    let head_repo = is_str(record.get("headRepo"))?.to_string();
    let pr = is_pos_int(record.get("pr"))?;
    let commit_sha = is_commit_sha(record.get("commitSha"))?.to_ascii_lowercase();
    let branch = is_str(record.get("branch"))?;
    if branch.trim().is_empty() {
        return None;
    }
    let branch = branch.to_string();
    let built_at = is_str(record.get("builtAt"))?.to_string();
    let desktop_version = is_str(record.get("desktopVersion"))?.to_string();
    let electron_version = is_str(record.get("electronVersion"))?.to_string();
    let electron_major = is_pos_int(record.get("electronMajor"))?;
    let node_pty_version = is_str(record.get("nodePtyVersion"))?.to_string();
    let native_source_hash = is_str(record.get("nativeSourceHash"))?.to_string();
    let native_platforms: Vec<String> = record
        .get("nativePlatforms")?
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    let windows_bash_lock_hash = is_str(record.get("windowsBashLockHash"))?.to_string();
    let backend_source_hash = is_str(record.get("backendSourceHash"))?.to_string();
    let backend_platforms: Vec<String> = record
        .get("backendPlatforms")?
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    let title = is_str(record.get("title"))
        .filter(|text| !text.trim().is_empty())
        .map(str::to_string);
    Some(PrPreviewManifest {
        schema_version: 1,
        repo,
        head_repo,
        pr,
        commit_sha,
        branch,
        title,
        built_at,
        desktop_version,
        electron_version,
        electron_major,
        node_pty_version,
        native_source_hash,
        native_platforms,
        windows_bash_lock_hash,
        backend_source_hash,
        backend_platforms,
    })
}

struct PrIdentityFields {
    pr: u64,
    commit_sha: String,
    short_sha: String,
    branch: String,
    title: Option<String>,
}

fn parse_pr_identity_fields(record: &serde_json::Map<String, Value>) -> Option<PrIdentityFields> {
    let pr = is_pos_int(record.get("pr"))?;
    let commit_sha = is_commit_sha(record.get("commitSha"))?.to_ascii_lowercase();
    let short_sha = is_str(record.get("shortSha"))?.to_string();
    let branch = is_str(record.get("branch"))?.to_string();
    let title = is_str(record.get("title")).map(str::to_string);
    Some(PrIdentityFields {
        pr,
        commit_sha,
        short_sha,
        branch,
        title,
    })
}

pub fn as_pr_preview_active_info(value: &Value) -> Option<PrPreviewActiveInfo> {
    let record = is_record(value)?;
    let built_at = is_str(record.get("builtAt"))?.to_string();
    let activated_at = is_str(record.get("activatedAt"))?.to_string();
    let native_included = record.get("nativeIncluded")?.as_bool()?;
    let native_fallback = record.get("nativeFallback")?.as_bool()?;
    let base = parse_pr_identity_fields(record)?;
    let author = is_str(record.get("author")).map(str::to_string);
    Some(PrPreviewActiveInfo {
        pr: base.pr,
        commit_sha: base.commit_sha,
        short_sha: base.short_sha,
        branch: base.branch,
        title: base.title,
        author,
        built_at,
        activated_at,
        native_included,
        native_fallback,
    })
}

fn parse_rollback_reason(text: &str) -> Option<PrPreviewRollbackReason> {
    match text {
        "crash-loop" => Some(PrPreviewRollbackReason::CrashLoop),
        "boot-error" => Some(PrPreviewRollbackReason::BootError),
        "incompatible-host" => Some(PrPreviewRollbackReason::IncompatibleHost),
        "missing-bundle" => Some(PrPreviewRollbackReason::MissingBundle),
        "disabled-by-flag" => Some(PrPreviewRollbackReason::DisabledByFlag),
        _ => None,
    }
}

pub fn as_pr_preview_rollback_notice(value: &Value) -> Option<PrPreviewRollbackNotice> {
    let record = is_record(value)?;
    let reason = parse_rollback_reason(is_str(record.get("reason"))?)?;
    let rolled_back_at = is_str(record.get("rolledBackAt"))?.to_string();
    let base = parse_pr_identity_fields(record)?;
    let detail = is_str(record.get("detail")).map(str::to_string);
    Some(PrPreviewRollbackNotice {
        pr: base.pr,
        commit_sha: base.commit_sha,
        short_sha: base.short_sha,
        branch: base.branch,
        title: base.title,
        reason,
        detail,
        rolled_back_at,
    })
}

pub fn as_pr_preview_update_info(value: &Value) -> Option<PrPreviewUpdateInfo> {
    let record = is_record(value)?;
    let latest_commit_sha = is_commit_sha(record.get("latestCommitSha"))?.to_ascii_lowercase();
    let latest_short_sha = is_str(record.get("latestShortSha"))?.to_string();
    let phase = match is_str(record.get("phase"))? {
        "pending" => PrPreviewUpdatePhase::Pending,
        "ready" => PrPreviewUpdatePhase::Ready,
        _ => return None,
    };
    Some(PrPreviewUpdateInfo {
        latest_commit_sha,
        latest_short_sha,
        phase,
    })
}

pub fn normalize_active_pr_preview_update(
    active: Option<&PrPreviewActiveInfo>,
    update: Option<&PrPreviewUpdateInfo>,
) -> Option<PrPreviewUpdateInfo> {
    let active = active?;
    let update = update?;
    if update.latest_commit_sha == active.commit_sha {
        return None;
    }
    Some(update.clone())
}

pub fn as_pr_preview_state(value: &Value) -> Option<PrPreviewState> {
    let record = is_record(value)?;
    let available = record.get("available")?.as_bool()?;
    let host_version = is_str(record.get("hostVersion"))?.to_string();
    let active = match record.get("active")? {
        Value::Null => None,
        other => Some(as_pr_preview_active_info(other)?),
    };
    let last_rollback = match record.get("lastRollback")? {
        Value::Null => None,
        other => Some(as_pr_preview_rollback_notice(other)?),
    };
    let raw_update = match record.get("update") {
        None | Some(Value::Null) => None,
        Some(other) => Some(as_pr_preview_update_info(other)?),
    };
    let update = normalize_active_pr_preview_update(active.as_ref(), raw_update.as_ref());
    Some(PrPreviewState {
        available,
        host_version,
        active,
        last_rollback,
        update,
    })
}

fn parse_progress_phase(text: &str) -> Option<PrPreviewProgressPhase> {
    match text {
        "resolving" => Some(PrPreviewProgressPhase::Resolving),
        "downloading" => Some(PrPreviewProgressPhase::Downloading),
        "extracting" => Some(PrPreviewProgressPhase::Extracting),
        "verifying" => Some(PrPreviewProgressPhase::Verifying),
        "ready" => Some(PrPreviewProgressPhase::Ready),
        _ => None,
    }
}

pub fn as_pr_preview_progress(value: &Value) -> Option<PrPreviewProgress> {
    let record = is_record(value)?;
    let pr = is_pos_int(record.get("pr"))?;
    let phase = parse_progress_phase(is_str(record.get("phase"))?)?;
    Some(PrPreviewProgress {
        pr,
        phase,
        downloaded_bytes: is_non_neg_num(record.get("downloadedBytes")),
        total_bytes: is_non_neg_num(record.get("totalBytes")),
    })
}

fn parse_failure_code(text: &str) -> Option<PrPreviewStartFailureCode> {
    match text {
        "invalid-pr" => Some(PrPreviewStartFailureCode::InvalidPr),
        "not-found" => Some(PrPreviewStartFailureCode::NotFound),
        "fork-not-allowed" => Some(PrPreviewStartFailureCode::ForkNotAllowed),
        "artifact-not-ready" => Some(PrPreviewStartFailureCode::ArtifactNotReady),
        "incompatible-abi" => Some(PrPreviewStartFailureCode::IncompatibleAbi),
        "corrupt-bundle" => Some(PrPreviewStartFailureCode::CorruptBundle),
        "network-error" => Some(PrPreviewStartFailureCode::NetworkError),
        "cancelled" => Some(PrPreviewStartFailureCode::Cancelled),
        "unavailable" => Some(PrPreviewStartFailureCode::Unavailable),
        _ => None,
    }
}

pub fn as_pr_preview_start_result(value: &Value) -> Option<PrPreviewStartResult> {
    let record = is_record(value)?;
    match record.get("status").and_then(Value::as_str)? {
        "cancelled" => Some(PrPreviewStartResult::Cancelled),
        "unavailable" => Some(PrPreviewStartResult::Unavailable),
        "relaunching" => {
            let info = as_pr_preview_active_info(record.get("info")?)?;
            Some(PrPreviewStartResult::Relaunching(info))
        }
        "error" => {
            let code = parse_failure_code(is_str(record.get("code"))?)?;
            let message = is_str(record.get("message"))?.to_string();
            let detail = is_str(record.get("detail")).map(str::to_string);
            Some(PrPreviewStartResult::Error {
                code,
                message,
                detail,
            })
        }
        _ => None,
    }
}

pub fn as_pr_preview_exit_result(value: &Value) -> Option<PrPreviewExitResult> {
    let record = is_record(value)?;
    let status = match is_str(record.get("status"))? {
        "relaunching" => PrPreviewExitStatus::Relaunching,
        "noop" => PrPreviewExitStatus::Noop,
        "cancelled" => PrPreviewExitStatus::Cancelled,
        "unavailable" => PrPreviewExitStatus::Unavailable,
        "error" => PrPreviewExitStatus::Error,
        _ => return None,
    };
    let error = is_str(record.get("error")).map(str::to_string);
    Some(PrPreviewExitResult { status, error })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    #[core::prelude::v1::test]
    fn parses_pr_numbers_and_urls() {
        assert_eq!(parse_pr_number_input("123"), Some(123));
        assert_eq!(parse_pr_number_input(" PR #42 "), Some(42));
        assert_eq!(parse_pr_number_input("#7"), Some(7));
        assert_eq!(parse_pr_number_input("0"), None);
        assert_eq!(parse_pr_number_input("-1"), None);
        assert_eq!(parse_pr_number_input("https://github.com/MoonshotAI/kimi-code/pull/99"), Some(99));
        assert_eq!(pr_preview_backend_executable_name("win32"), "kimi-desktop-backend.exe");
        assert_eq!(pr_preview_backend_executable_name("linux"), "kimi-desktop-backend");
        assert_eq!(parse_pr_number_input("https://github.com/other/repo/pull/99"), None);
        assert_eq!(parse_pr_number_input("https://gitlab.com/MoonshotAI/kimi-code/pull/99"), None);
        assert_eq!(parse_pr_number_input("https://github.com/MoonshotAI/kimi-code/pull/99/files"), Some(99));
        assert_eq!(parse_pr_number_input("https://github.com/MoonshotAI/kimi-code/issues/99"), None);
        assert_eq!(parse_pr_number_input("not a number"), None);
    }

    #[core::prelude::v1::test]
    fn validates_manifests_and_active_info() {
        let manifest = json!({
            "schemaVersion": 1, "repo": "MoonshotAI/kimi-code", "headRepo": "fork/kimi-code",
            "pr": 12, "commitSha": SHA.to_uppercase(), "branch": "main", "title": "  ",
            "builtAt": "2026-01-01T00:00:00Z", "desktopVersion": "1.0.0", "electronVersion": "30.0.0",
            "electronMajor": 30, "nodePtyVersion": "1.0.0", "nativeSourceHash": "abc",
            "nativePlatforms": ["win32"], "windowsBashLockHash": "def", "backendSourceHash": "ghi",
            "backendPlatforms": ["linux", "win32"]
        });
        let parsed = as_pr_preview_manifest(&manifest).unwrap();
        assert_eq!(parsed.commit_sha, SHA);
        assert_eq!(parsed.title, None);
        assert_eq!(parsed.native_platforms, vec!["win32".to_string()]);
        let mut invalid = manifest.clone();
        invalid["branch"] = json!("   ");
        assert!(as_pr_preview_manifest(&invalid).is_none());
        let mut invalid_schema = manifest;
        invalid_schema["schemaVersion"] = json!(2);
        assert!(as_pr_preview_manifest(&invalid_schema).is_none());

        let active = as_pr_preview_active_info(&json!({
            "pr": 1, "commitSha": SHA, "shortSha": "0123456", "branch": "feat", "author": "me",
            "builtAt": "t1", "activatedAt": "t2", "nativeIncluded": true, "nativeFallback": false
        }))
        .unwrap();
        assert_eq!(active.short_sha, "0123456");
        assert_eq!(active.author.as_deref(), Some("me"));
    }

    #[core::prelude::v1::test]
    fn validates_state_rollback_progress_and_results() {
        let rollback = as_pr_preview_rollback_notice(&json!({
            "pr": 3, "commitSha": SHA, "shortSha": "0123456", "branch": "main",
            "reason": "crash-loop", "rolledBackAt": "t", "detail": "boom"
        }))
        .unwrap();
        assert_eq!(rollback.reason, PrPreviewRollbackReason::CrashLoop);
        let state = as_pr_preview_state(&json!({
            "available": true, "hostVersion": "1.0", "active": null, "lastRollback": null
        }))
        .unwrap();
        assert!(state.active.is_none());
        assert!(state.update.is_none());
        assert!(as_pr_preview_state(&json!({"available": true, "hostVersion": "1.0"})).is_none());

        let other_sha = "b".repeat(40);
        let active_state = as_pr_preview_state(&json!({
            "available": true,
            "hostVersion": "1.0",
            "active": {
                "pr": 3, "commitSha": SHA, "shortSha": "0123456", "branch": "main",
                "builtAt": "t1", "activatedAt": "t2", "nativeIncluded": false, "nativeFallback": false
            },
            "lastRollback": null,
            "update": {
                "latestCommitSha": other_sha,
                "latestShortSha": "bbbbbbb",
                "phase": "ready"
            }
        }))
        .unwrap();
        assert_eq!(
            active_state.update,
            Some(PrPreviewUpdateInfo {
                latest_commit_sha: other_sha,
                latest_short_sha: "bbbbbbb".to_string(),
                phase: PrPreviewUpdatePhase::Ready,
            })
        );
        let same_sha_state = as_pr_preview_state(&json!({
            "available": true,
            "hostVersion": "1.0",
            "active": {
                "pr": 3, "commitSha": SHA, "shortSha": "0123456", "branch": "main",
                "builtAt": "t1", "activatedAt": "t2", "nativeIncluded": false, "nativeFallback": false
            },
            "lastRollback": null,
            "update": {
                "latestCommitSha": SHA,
                "latestShortSha": "0123456",
                "phase": "pending"
            }
        }))
        .unwrap();
        assert_eq!(same_sha_state.update, None);
        assert!(as_pr_preview_state(&json!({
            "available": true, "hostVersion": "1.0", "active": null, "lastRollback": null,
            "update": { "latestCommitSha": "bad", "latestShortSha": "bad", "phase": "ready" }
        })).is_none());

        let progress = as_pr_preview_progress(&json!({
            "pr": 5, "phase": "downloading", "downloadedBytes": 10, "totalBytes": -1
        }))
        .unwrap();
        assert_eq!(progress.phase, PrPreviewProgressPhase::Downloading);
        assert_eq!(progress.downloaded_bytes, Some(10.0));
        assert_eq!(progress.total_bytes, None);

        assert_eq!(
            as_pr_preview_start_result(&json!({"status": "cancelled"})),
            Some(PrPreviewStartResult::Cancelled)
        );
        let failure = as_pr_preview_start_result(&json!({
            "status": "error", "code": "corrupt-bundle", "message": "bad", "detail": "x"
        }))
        .unwrap();
        assert_eq!(
            failure,
            PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::CorruptBundle,
                message: "bad".to_string(),
                detail: Some("x".to_string()),
            }
        );
        let exit = as_pr_preview_exit_result(&json!({"status": "error", "error": "oops"})).unwrap();
        assert_eq!(exit.status, PrPreviewExitStatus::Error);
        assert_eq!(exit.error.as_deref(), Some("oops"));
        assert!(as_pr_preview_exit_result(&json!({"status": "other"})).is_none());
    }
}
