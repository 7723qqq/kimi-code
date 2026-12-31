//! Home directory helper (apps/desktop/src/main/home.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn kimi_home() -> PathBuf {
    if let Ok(home) = std::env::var("KIMI_CODE_HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    let base = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    PathBuf::from(base).join(".kimi-code")
}

pub fn default_kimi_home() -> PathBuf {
    let base = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    PathBuf::from(base).join(".kimi-code")
}

pub fn workspace_root() -> String {
    if let Ok(ws) = std::env::var("KIMI_DESKTOP_WORKSPACE") {
        if !ws.is_empty() {
            return ws;
        }
    }
    std::env::current_dir()
        .map(|d| d.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| ".".into())
}



// Telemetry slice. TS authority: diagnostics/track.ts (pending cap 200),
// app/identity.ts + packages/oauth/src/identity.ts (device_id file),
// app/launch-state.ts (launch record/heartbeat/abnormal evaluation),
// diagnostics/system-metrics.ts (sampling), backend/diagnostics/telemetry.ts
// (consent + super properties) -> agent-core cloudTransport payload ->
// packages/oauth/src/region.ts telemetryEndpoint (external, by region).
// kap-server exposes no /track route; the only local /track is the desktop
// backend inbox forwarding into the backend queue (diagnostics/inbox.ts),
// which has no Rust counterpart.
pub fn resolve_kimi_home() -> std::path::PathBuf {
    if let Ok(configured) = std::env::var("KIMI_CODE_HOME") {
        if !configured.is_empty() {
            return std::path::PathBuf::from(configured);
        }
    }
    kimi_home()
}
