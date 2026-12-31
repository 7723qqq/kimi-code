//! Ported from apps/desktop/src/main/browser/browser-agent-downloads.ts (68 lines).
//! Limit default from apps/desktop/src/shared/browser-data.ts:35 and
//! formatDownloadBytes from apps/desktop/src/shared/browser-download-status.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const BROWSER_AGENT_DOWNLOAD_LIMIT_DEFAULT: i64 = 1_024 * 1_024 * 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserDownloadsAccess {
    Granted,
    Denied,
}

impl BrowserDownloadsAccess {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserAgentDownloadLocation {
    pub path: String,
    pub custom: bool,
    pub fallback: bool,
    pub access: BrowserDownloadsAccess,
}

fn write_probe_path(directory: &str) -> String {
    format!(
        "{}/.kimi-code-write-probe-{}",
        directory.trim_end_matches(['/', '\\']),
        random_hex16()
    )
}

pub fn probe_downloads_access_sync(directory: &str) -> BrowserDownloadsAccess {
    if std::fs::read_dir(directory).is_err() {
        return BrowserDownloadsAccess::Denied;
    }
    let probe = write_probe_path(directory);
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            BrowserDownloadsAccess::Granted
        }
        Err(error) => {
            let code = match error.kind() {
                std::io::ErrorKind::PermissionDenied => Some("EACCES"),
                _ => None,
            };
            downloads_access_from_error(code)
        }
    }
}

pub fn probe_downloads_access(directory: &str) -> BrowserDownloadsAccess {
    probe_downloads_access_sync(directory)
}

/// browser-agent-downloads.ts: agentDownloadFallbackDirectory
pub fn agent_download_fallback_directory(kimi_code_home: Option<&str>, home_dir: &str) -> String {
    let root = match kimi_code_home {
        Some(value) if !value.is_empty() => value.to_string(),
        _ => format!("{}/.kimi-code", home_dir.trim_end_matches(['/', '\\'])),
    };
    format!("{}/browser/downloads", root.trim_end_matches(['/', '\\']))
}

/// browser-agent-downloads.ts: resolveAgentDownloadLocation
pub fn resolve_agent_download_location(
    custom: Option<&str>,
    access: BrowserDownloadsAccess,
    downloads: &str,
    kimi_code_home: Option<&str>,
    home_dir: &str,
) -> BrowserAgentDownloadLocation {
    if let Some(custom) = custom.filter(|value| !value.is_empty()) {
        return BrowserAgentDownloadLocation { path: custom.to_string(), custom: true, fallback: false, access };
    }
    if access == BrowserDownloadsAccess::Denied {
        return BrowserAgentDownloadLocation {
            path: agent_download_fallback_directory(kimi_code_home, home_dir),
            custom: false,
            fallback: true,
            access: BrowserDownloadsAccess::Denied,
        };
    }
    BrowserAgentDownloadLocation { path: downloads.to_string(), custom: false, fallback: false, access }
}

/// browser-agent-downloads.ts: downloadsAccessFromError — only EPERM/EACCES/EROFS
/// mean denied.
pub fn downloads_access_from_error(code: Option<&str>) -> BrowserDownloadsAccess {
    match code {
        Some("EPERM") | Some("EACCES") | Some("EROFS") => BrowserDownloadsAccess::Denied,
        _ => BrowserDownloadsAccess::Granted,
    }
}

/// browser-agent-downloads.ts: agentDownloadLimit
pub fn agent_download_limit(preference: Option<i64>) -> Option<i64> {
    preference.or(Some(BROWSER_AGENT_DOWNLOAD_LIMIT_DEFAULT))
}

/// browser-agent-downloads.ts: agentDownloadOverLimit
pub fn agent_download_over_limit(bytes: i64, limit: Option<i64>) -> bool {
    matches!(limit, Some(limit) if bytes > limit)
}

/// shared/browser-download-status.ts: formatDownloadBytes
pub fn format_download_bytes(value: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut amount = value.max(0) as f64;
    let mut unit = 0usize;
    while amount >= 1_024.0 && unit < UNITS.len() - 1 {
        amount /= 1_024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", amount.round() as i64)
    } else if amount < 100.0 {
        format!("{amount:.1} {}", UNITS[unit])
    } else {
        format!("{:.0} {}", amount, UNITS[unit])
    }
}

/// browser-agent-downloads.ts: agentDownloadLimitMessage
pub fn agent_download_limit_message(name: &str, bytes: i64, limit: i64, streaming: bool) -> String {
    let size = if streaming {
        format!("it passed {} and exceeds", format_download_bytes(bytes))
    } else {
        format!("{} exceeds", format_download_bytes(bytes))
    };
    format!(
        "Download of {name:?} blocked: {size} the {} agent download limit set in Settings. Ask the user to download it or raise the limit.",
        format_download_bytes(limit)
    )
}

pub fn agent_downloads_self_checks() -> Result<(), String> {
    if agent_download_fallback_directory(None, "/home/u") != "/home/u/.kimi-code/browser/downloads" {
        return Err("fallback home".into());
    }
    if agent_download_fallback_directory(Some("/kimi"), "/home/u") != "/kimi/browser/downloads" {
        return Err("fallback env".into());
    }
    let custom = resolve_agent_download_location(Some("/c"), BrowserDownloadsAccess::Granted, "/d", None, "/home/u");
    if !custom.custom || custom.fallback || custom.path != "/c" {
        return Err("custom".into());
    }
    let denied = resolve_agent_download_location(None, BrowserDownloadsAccess::Denied, "/d", Some("/kimi"), "/home/u");
    if !denied.fallback || denied.path != "/kimi/browser/downloads" || denied.access != BrowserDownloadsAccess::Denied {
        return Err("denied fallback".into());
    }
    let granted = resolve_agent_download_location(None, BrowserDownloadsAccess::Granted, "/d", None, "/home/u");
    if granted.fallback || granted.path != "/d" {
        return Err("granted".into());
    }
    for (code, want) in [("EPERM", BrowserDownloadsAccess::Denied), ("EACCES", BrowserDownloadsAccess::Denied), ("EROFS", BrowserDownloadsAccess::Denied), ("ENOENT", BrowserDownloadsAccess::Granted), ("", BrowserDownloadsAccess::Granted)] {
        let got = downloads_access_from_error(if code.is_empty() { None } else { Some(code) });
        if got != want {
            return Err(format!("access {code}"));
        }
    }
    if agent_download_limit(None) != Some(BROWSER_AGENT_DOWNLOAD_LIMIT_DEFAULT) {
        return Err("default limit".into());
    }
    if agent_download_limit(Some(5)) != Some(5) || agent_download_limit(Some(-1)) != Some(-1) {
        return Err("explicit limit".into());
    }
    if !agent_download_over_limit(6, Some(5)) || agent_download_over_limit(5, Some(5)) || agent_download_over_limit(10, None) {
        return Err("over limit".into());
    }
    let cases: &[(i64, &str)] = &[(0, "0 B"), (512, "512 B"), (1_024, "1.0 KB"), (1_536, "1.5 KB"), (100 * 1_024, "100 KB"), (1_024 * 1_024 * 1_024, "1.0 GB")];
    for (value, want) in cases {
        let got = format_download_bytes(*value);
        if got != *want {
            return Err(format!("format {value} = {got}, want {want}"));
        }
    }
    let message = agent_download_limit_message("a.zip", 2 * 1_024 * 1_024 * 1_024, 1_024 * 1_024 * 1_024, false);
    if !message.contains("\"a.zip\"") || !message.contains("2.0 GB exceeds") || !message.contains("1.0 GB agent download limit") {
        return Err(format!("message: {message}"));
    }
    let streaming = agent_download_limit_message("a.zip", 2 * 1_024 * 1_024 * 1_024, 1_024 * 1_024 * 1_024, true);
    if !streaming.contains("it passed 2.0 GB and exceeds") {
        return Err(format!("streaming: {streaming}"));
    }
    Ok(())
}
