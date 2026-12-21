//! Shell environment import, ported from
//! apps/desktop/src/main/system/shell-env.ts.
//!
//! The desktop app inherits a stripped environment on macOS/Linux (launched
//! from Finder/Systemd), so it probes the user's login shell once at startup
//! and merges the missing variables in.

use std::collections::HashSet;
use std::process::{Command, Stdio};

pub const PROBE_TIMEOUT_MS: u64 = 10_000;
pub const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

pub const DENY_EXACT: [&str; 16] = [
    "PWD",
    "OLDPWD",
    "SHLVL",
    "_",
    "TERM",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TERM_SESSION_ID",
    "TERMINFO",
    "COLORTERM",
    "ZSH",
    "OH_MY_ZSH",
    "HISTFILE",
    "HISTSIZE",
    "SAVEHIST",
    "ELECTRON_RUN_AS_NODE",
];

pub const DENY_KIMI_EXACT: [&str; 16] = [
    "KIMI_CODE_PASSWORD",
    "KIMI_CODE_CUSTOM_HEADERS",
    "KIMI_BASE_URL",
    "KIMI_WEB_SEARCH_BASE_URL",
    "KIMI_WEB_FETCH_BASE_URL",
    "KIMI_CODE_CORS_ORIGINS",
    "KIMI_CODE_ALLOWED_HOSTS",
    "KIMI_CODE_DISABLE_HOST_CHECK",
    "KIMI_DISABLE_OAUTH_LOCK",
    "KIMI_SERVER_URL",
    "KIMI_RENDERER_DEV_URL",
    "KIMI_DESKTOP_DEV_SUPERVISOR",
    "KIMI_DESKTOP_NO_SHELL_ENV",
    "KIMI_DESKTOP_ORIGINAL_ENV",
    "KIMI_PLUGIN_ROOT",
    "KIMI_WSL_CLIPBOARD_IMAGE_PATH",
];

fn has_prefix(key: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| key.starts_with(prefix))
}

/// `isDenied`: shell bookkeeping vars, KIMI_* secrets, and the Electron
/// runtime vars are never imported.
pub fn is_denied(key: &str) -> bool {
    if DENY_EXACT.contains(&key) {
        return true;
    }
    if has_prefix(key, &["ZSH_", "ITERM_", "BASH_FUNC_", "__CF", "DYLD_", "LD_"]) {
        return true;
    }
    if let Some(rest) = key.strip_prefix("KIMI_") {
        if DENY_KIMI_EXACT.contains(&key) {
            return true;
        }
        if rest.starts_with("MODEL_") {
            return true;
        }
        if key.ends_with("_API_KEY") {
            return true;
        }
    }
    false
}

/// `parseShellEnvDump`: extract the `{…}` payload between the two marks.
pub fn parse_shell_env_dump(stdout: &str, mark: &str) -> serde_json::Map<String, serde_json::Value> {
    let Some(start) = stdout.find(mark) else {
        return serde_json::Map::new();
    };
    let after = &stdout[start + mark.len()..];
    let Some(open) = after.find('{') else {
        return serde_json::Map::new();
    };
    let rest = &after[open..];
    let Some(end) = rest.rfind(mark) else {
        return serde_json::Map::new();
    };
    let payload = &rest[..end];
    match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

/// `mergePathEntries`: append absolute shell PATH entries not already present.
pub fn merge_path_entries(target: &mut serde_json::Map<String, serde_json::Value>, shell_path: &str) -> bool {
    let current = target
        .get("PATH")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut seen: HashSet<String> = current
        .split(':')
        .filter(|entry| !entry.is_empty())
        .map(str::to_string)
        .collect();
    let mut additions = Vec::new();
    for entry in shell_path.split(':') {
        if !entry.starts_with('/') || seen.contains(entry) {
            continue;
        }
        seen.insert(entry.to_string());
        additions.push(entry.to_string());
    }
    if additions.is_empty() {
        return false;
    }
    let merged = if current.is_empty() {
        additions.join(":")
    } else {
        format!("{}:{}", current, additions.join(":"))
    };
    target.insert("PATH".into(), serde_json::Value::String(merged));
    true
}

/// `mergeShellEnv`: apply shell values that are not denied and not already set.
pub fn merge_shell_env(
    target: &mut serde_json::Map<String, serde_json::Value>,
    shell_env: &serde_json::Map<String, serde_json::Value>,
) -> Vec<String> {
    let mut applied = Vec::new();
    for (key, value) in shell_env {
        if key == "PATH" {
            if let Some(path) = value.as_str() {
                if merge_path_entries(target, path) {
                    applied.push("PATH".to_string());
                }
            }
            continue;
        }
        if is_denied(key) || target.contains_key(key) {
            continue;
        }
        target.insert(key.clone(), value.clone());
        applied.push(key.clone());
    }
    applied
}

/// `userShell`: `$SHELL` first, then the passwd entry.
pub fn user_shell() -> Option<String> {
    if let Ok(shell) = std::env::var("SHELL") {
        let trimmed = shell.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    #[cfg(unix)]
    {
        let out = Command::new("getent").args(["passwd", &current_user()]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let shell = text.lines().next()?.rsplit(':').next()?.trim();
        if shell.is_empty() {
            None
        } else {
            Some(shell.to_string())
        }
    }
    #[cfg(not(unix))]
    {
        None
    }
}

#[cfg(unix)]
fn current_user() -> String {
    std::env::var("USER").unwrap_or_default()
}

/// `execShellEnvDump`: run the login shell with the probe payload and parse
/// the marked JSON. The probe binary is this executable with
/// `KIMI_SHELL_ENV_PROBE=1`, which prints the environment and exits.
pub fn exec_shell_env_dump(shell: &str, mark: &str) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let script = format!(
        "\"{}\" -p '\"{}\" + JSON.stringify(process.env) + \"{}\"'",
        exe.display(),
        mark,
        mark
    );
    let out = Command::new(shell)
        .args(["-l", "-i", "-c", &script])
        .env("KIMI_PROBE_BIN", exe.as_os_str())
        .env("KIMI_SHELL_ENV_PROBE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("shell env probe failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if stdout.len() > MAX_OUTPUT_BYTES {
        return Err("shell env dump exceeded max output".into());
    }
    let env = parse_shell_env_dump(&stdout, mark);
    if env.is_empty() {
        return Err("env mark missing from shell output".into());
    }
    Ok(env)
}

/// `resolveShellEnv`: probe once, strip the probe-only vars, merge the rest.
pub fn resolve_shell_env() -> Result<Vec<String>, String> {
    if cfg!(windows) {
        return Ok(Vec::new());
    }
    if let Ok(disabled) = std::env::var("KIMI_DESKTOP_NO_SHELL_ENV") {
        if !disabled.is_empty() && disabled != "0" {
            return Ok(Vec::new());
        }
    }
    let shell = user_shell().ok_or("no resolvable user shell")?;
    let mark: String = {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{:032x}", nanos).chars().take(12).collect()
    };
    let mut shell_env = exec_shell_env_dump(&shell, &mark)?;
    shell_env.remove("ELECTRON_RUN_AS_NODE");
    shell_env.remove("ELECTRON_NO_ATTACH_CONSOLE");
    shell_env.remove("KIMI_PROBE_BIN");
    let mut target = serde_json::Map::new();
    for (key, value) in std::env::vars() {
        target.insert(key, serde_json::Value::String(value));
    }
    Ok(merge_shell_env(&mut target, &shell_env))
}

pub fn shell_env_self_checks() -> Result<(), String> {
    // denied keys
    for key in ["PWD", "TERM", "ZSH_VERSION", "DYLD_INSERT_LIBRARIES", "KIMI_MODEL_X", "KIMI_FOO_API_KEY", "KIMI_CODE_PASSWORD"] {
        if !is_denied(key) {
            return Err(format!("is_denied accepted {key}"));
        }
    }
    for key in ["PATH", "HOME", "KIMI_CODE_HOME", "EDITOR", "FOO_API_KEY"] {
        if is_denied(key) {
            return Err(format!("is_denied rejected {key}"));
        }
    }
    // parseShellEnvDump
    let dump = "noise MARK{\"A\":\"1\",\"PATH\":\"/bin\"}MARK tail";
    let parsed = parse_shell_env_dump(dump, "MARK");
    if parsed.get("A").and_then(|v| v.as_str()) != Some("1") {
        return Err("parse_shell_env_dump lost A".into());
    }
    if !parse_shell_env_dump("no mark here", "MARK").is_empty() {
        return Err("parse_shell_env_dump accepted a missing mark".into());
    }
    // mergeShellEnv: denied and existing keys are skipped
    let mut target = serde_json::Map::new();
    target.insert("HOME".into(), serde_json::json!("/home/me"));
    let mut shell_env = serde_json::Map::new();
    shell_env.insert("HOME".into(), serde_json::json!("/home/other"));
    shell_env.insert("TERM".into(), serde_json::json!("xterm"));
    shell_env.insert("EDITOR".into(), serde_json::json!("vim"));
    let applied = merge_shell_env(&mut target, &shell_env);
    if applied != vec!["EDITOR".to_string()] {
        return Err(format!("merge_shell_env applied wrong keys: {applied:?}"));
    }
    if target.get("HOME").and_then(|v| v.as_str()) != Some("/home/me") {
        return Err("merge_shell_env overwrote an existing key".into());
    }
    // mergePathEntries appends only new absolute entries
    let mut target = serde_json::Map::new();
    target.insert("PATH".into(), serde_json::json!("/usr/bin"));
    if !merge_path_entries(&mut target, "/usr/bin:/opt/bin:relative") {
        return Err("merge_path_entries reported no additions".into());
    }
    if target.get("PATH").and_then(|v| v.as_str()) != Some("/usr/bin:/opt/bin") {
        return Err(format!("merge_path_entries wrong: {:?}", target.get("PATH")));
    }
    if merge_path_entries(&mut target, "/usr/bin:/opt/bin") {
        return Err("merge_path_entries reported additions for a subset".into());
    }
    Ok(())
}
