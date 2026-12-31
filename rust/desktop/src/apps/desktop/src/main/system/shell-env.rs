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
        if rest.starts_with("MODEL_") || rest.starts_with("CODE_EXPERIMENTAL_") || rest.starts_with("DESKTOP_NATIVE_") || rest.starts_with("DESKTOP_PROCESS_") || rest.starts_with("SHELL_ENV_") {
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
            if let Some(path) = value.as_str().filter(|value| !value.contains('\0')) {
                if merge_path_entries(target, path) {
                    applied.push("PATH".to_string());
                }
            }
            continue;
        }
        if is_denied(key) || target.contains_key(key) || value.as_str().is_none() || key.is_empty() || key.contains(['=', '\0']) || value.as_str().is_some_and(|value| value.contains('\0')) {
            continue;
        }
        target.insert(key.clone(), value.clone());
        applied.push(key.clone());
    }
    applied
}

pub fn start_shell_env_probe(
    target: &mut serde_json::Map<String, serde_json::Value>,
    shell_env: &serde_json::Map<String, serde_json::Value>,
) -> Vec<String> {
    merge_shell_env(target, shell_env)
}

pub const SHELL_ENV_PROBE_SWITCH: &str = "--native-shell-env-probe";

fn active_probe() -> &'static std::sync::Mutex<Option<u32>> {
    static PROBE: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
    &PROBE
}

pub fn stop_shell_env_probe() {
    if let Some(pid) = *active_probe().lock().unwrap_or_else(|error| error.into_inner()) {
        terminate_probe_group(pid);
    }
}

fn terminate_probe_group(pid: u32) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(pid) {
        extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
        unsafe { kill(-pid, 9); }
    }
}

pub fn run_shell_env_probe_entry(args: &[std::ffi::OsString]) -> Option<std::process::ExitCode> {
    if args.get(1).is_none_or(|arg| arg != SHELL_ENV_PROBE_SWITCH) { return None; }
    let result = (|| -> Result<(), String> {
        let mark = args.get(2).and_then(|arg| arg.to_str()).filter(|mark| mark.len() == 24 && mark.bytes().all(|byte| byte.is_ascii_hexdigit())).ok_or("Invalid shell environment probe marker")?;
        if args.len() != 3 { return Err("Unexpected shell environment probe arguments".into()); }
        let environment: serde_json::Map<String, serde_json::Value> = std::env::vars_os().filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?.into()))).collect();
        let bytes = serde_json::to_vec(&environment).map_err(|error| error.to_string())?;
        if bytes.len() + mark.len() * 2 > MAX_OUTPUT_BYTES { return Err("Shell environment exceeds probe limit".into()); }
        use std::io::Write;
        let mut output = std::io::stdout().lock();
        output.write_all(mark.as_bytes()).and_then(|_| output.write_all(&bytes)).and_then(|_| output.write_all(mark.as_bytes())).and_then(|_| output.flush()).map_err(|error| error.to_string())
    })();
    Some(if result.is_ok() { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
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
        #[cfg(target_os = "macos")]
        let mut command = { let mut command = Command::new("/usr/bin/dscl"); command.args([".", "-read", &format!("/Users/{}", current_user()), "UserShell"]); command };
        #[cfg(not(target_os = "macos"))]
        let mut command = { let mut command = Command::new("getent"); command.args(["passwd", &current_user()]); command };
        let out = super::command::capture(command, std::time::Duration::from_secs(3), 64 * 1024).ok()?;
        if !out.status.success() { return None; }
        let text = String::from_utf8_lossy(&out.stdout);
        let shell = text.lines().next()?.rsplit(':').next()?.trim();
        (!shell.is_empty()).then(|| shell.to_string())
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

/// Runs the login shell in a bounded process group and reads a native probe payload.
#[cfg(unix)]
pub fn exec_shell_env_dump(shell: &str, mark: &str) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    use std::io::Read;
    if mark.len() != 24 || !mark.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Err("Invalid shell environment probe marker".into()); }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let script = format!("\"$KIMI_PROBE_BIN\" {SHELL_ENV_PROBE_SWITCH} {mark}");
    let mut command = Command::new(shell);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if let Ok(owner) = std::env::var(crate::release::pr_preview_processes::OWNER_ENV) {
            let owner: serde_json::Value = serde_json::from_str(&owner).map_err(|error| format!("Invalid native process owner: {error}"))?;
            let executable = owner["executable"].as_str().filter(|value| std::path::Path::new(value).is_absolute()).ok_or("Missing native process owner executable")?;
            command = Command::new(executable);
            command.args([crate::release::pr_preview_processes::PROCESS_SWITCH, "--", shell]);
        }
        command.process_group(0);
    }
    let mut child = command.args(["-l", "-i", "-c", &script])
        .env("KIMI_PROBE_BIN", &exe).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|error| format!("shell env probe failed: {error}"))?;
    let pid = child.id();
    *active_probe().lock().unwrap_or_else(|error| error.into_inner()) = Some(pid);
    let result = (|| -> Result<Vec<u8>, String> {
        use std::os::fd::AsRawFd;
        extern "C" { fn fcntl(fd: i32, operation: i32, ...) -> i32; }
        let mut output = child.stdout.take().ok_or("shell env probe stdout unavailable")?;
        #[cfg(target_os = "macos")]
        let nonblocking = 4;
        #[cfg(not(target_os = "macos"))]
        let nonblocking = 2048;
        let flags = unsafe { fcntl(output.as_raw_fd(), 3) };
        if flags < 0 || unsafe { fcntl(output.as_raw_fd(), 4, flags | nonblocking) } < 0 { return Err(std::io::Error::last_os_error().to_string()); }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(PROBE_TIMEOUT_MS);
        let mut bytes = Vec::new();
        let mut buffer = [0_u8; 8192];
        loop {
            if std::time::Instant::now() >= deadline { return Err("shell env probe timed out".into()); }
            match output.read(&mut buffer) {
                Ok(0) => return Ok(bytes),
                Ok(count) => {
                    if bytes.len() + count > MAX_OUTPUT_BYTES { return Err("shell env dump exceeded max output".into()); }
                    bytes.extend_from_slice(&buffer[..count]);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(10)),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {},
                Err(error) => return Err(error.to_string()),
            }
        }
    })();
    {
        let mut active = active_probe().lock().unwrap_or_else(|error| error.into_inner());
        terminate_probe_group(pid);
        let _ = child.kill();
        let waited = child.wait().map_err(|error| error.to_string());
        *active = None;
        waited?;
    }
    let bytes = result?;
    let stdout = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
    let environment = parse_shell_env_dump(stdout, mark);
    if environment.is_empty() { return Err("env mark missing from shell output".into()); }
    Ok(environment)
}

#[cfg(not(unix))]
pub fn exec_shell_env_dump(_shell: &str, _mark: &str) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    Err("Login-shell environment probing is available on Unix".into())
}

/// `resolveShellEnv`: probe once, strip the probe-only vars, merge the rest.
pub fn resolve_shell_env() -> Result<Vec<String>, String> {
    static PROBE: std::sync::OnceLock<Result<serde_json::Map<String, serde_json::Value>, String>> = std::sync::OnceLock::new();
    let shell_env = PROBE.get_or_init(resolve_shell_env_once).as_ref().map_err(Clone::clone)?;
    let mut target = std::env::vars_os().filter_map(|(key, value)| Some((key.into_string().ok()?, serde_json::Value::String(value.into_string().ok()?)))).collect();
    let applied = merge_shell_env(&mut target, shell_env);
    for key in &applied {
        if let Some(value) = target.get(key).and_then(serde_json::Value::as_str) { std::env::set_var(key, value); }
    }
    Ok(applied)
}

fn resolve_shell_env_once() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    if cfg!(windows) {
        return Ok(serde_json::Map::new());
    }
    if let Ok(disabled) = std::env::var("KIMI_DESKTOP_NO_SHELL_ENV") {
        if !disabled.is_empty() && disabled != "0" {
            return Ok(serde_json::Map::new());
        }
    }
    let shell = user_shell().ok_or("no resolvable user shell")?;
    let mut random = [0_u8; 12];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    let mark: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut shell_env = exec_shell_env_dump(&shell, &mark)?;
    shell_env.remove("ELECTRON_RUN_AS_NODE");
    shell_env.remove("ELECTRON_NO_ATTACH_CONSOLE");
    shell_env.remove("KIMI_PROBE_BIN");
    shell_env.retain(|key, value| !is_denied(key) && !key.is_empty() && !key.contains(['=', '\0']) && value.as_str().is_some_and(|value| !value.contains('\0')));
    Ok(shell_env)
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
