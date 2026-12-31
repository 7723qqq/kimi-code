//! Ported from apps/desktop/src/main/system/msys2.ts (106 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const MSYS2_BASH_CANDIDATES: [&str; 1] = [r"C:\msys64\usr\bin\bash.exe"];
pub const MSYS2_PROMPT_MARKER: &str = "msys2-prompted";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Msys2Status {
    pub should_prompt: bool,
    pub installed: bool,
    pub bash_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Msys2InstallResult {
    pub ok: bool,
    pub bash_path: Option<String>,
    pub error: Option<String>,
}

/// system/msys2.ts: Msys2Deps. The TS dependency bag is a plain struct here;
/// `run` is the only effectful member and is supplied by the caller.
pub struct Msys2Deps {
    pub platform: String,
    pub env_shell_path: Option<String>,
    pub marker_path: String,
    pub is_file: Box<dyn Fn(&str) -> bool>,
    pub write_marker: Box<dyn Fn() -> bool>,
    pub run: Box<dyn Fn(&str, &[&str]) -> Option<i32>>,
}

fn run(command: &str, args: &[&str]) -> Option<i32> {
    run_command(command, args)
}

pub fn create_msys2_deps(platform: String, env_shell_path: Option<String>, marker_path: String) -> Msys2Deps {
    let marker = marker_path.clone();
    Msys2Deps {
        platform,
        env_shell_path,
        marker_path,
        is_file: Box::new(default_is_file),
        write_marker: Box::new(move || default_write_marker(&marker)),
        run: Box::new(run),
    }
}

/// system/msys2.ts: run (spawn + close code, null on spawn error).
pub fn run_command(command: &str, args: &[&str]) -> Option<i32> {
    match std::process::Command::new(command)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
    {
        Ok(status) => status.code(),
        Err(_) => None,
    }
}

/// system/msys2.ts: createMsys2Deps default `isFile` (fs.access).
pub fn default_is_file(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// system/msys2.ts: createMsys2Deps default `writeMarker`.
pub fn default_write_marker(marker_path: &str) -> bool {
    if let Some(parent) = std::path::Path::new(marker_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(marker_path, chrono_now_iso()).is_ok()
}

fn chrono_now_iso() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let (y, mo, d) = civil_from_days(secs.div_euclid(86_400));
    let sod = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// system/msys2.ts: detectMsys2Bash
pub fn detect_msys2_bash(deps: &Msys2Deps) -> Option<String> {
    if let Some(override_path) = deps.env_shell_path.as_deref().map(|v| v.trim()) {
        if !override_path.is_empty() && override_path.to_ascii_lowercase().contains("msys64") {
            if (deps.is_file)(override_path) {
                return Some(override_path.to_string());
            }
        }
    }
    for candidate in MSYS2_BASH_CANDIDATES {
        if (deps.is_file)(candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

/// system/msys2.ts: getMsys2Status
pub fn get_msys2_status(deps: &Msys2Deps) -> Msys2Status {
    if deps.platform != "win32" {
        return Msys2Status { should_prompt: false, installed: false, bash_path: None };
    }
    if deps.env_shell_path.as_deref().map(|v| v.trim().len()).unwrap_or(0) > 0 {
        return Msys2Status { should_prompt: false, installed: false, bash_path: None };
    }
    if (deps.is_file)(&deps.marker_path) {
        return Msys2Status { should_prompt: false, installed: false, bash_path: None };
    }
    match detect_msys2_bash(deps) {
        Some(bash_path) => Msys2Status { should_prompt: false, installed: true, bash_path: Some(bash_path) },
        None => Msys2Status { should_prompt: true, installed: false, bash_path: None },
    }
}

/// system/msys2.ts: installMsys2
pub fn install_msys2(deps: &Msys2Deps) -> Msys2InstallResult {
    let exit_code = (deps.run)(
        "winget",
        &[
            "install",
            "MSYS2.MSYS2",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    );
    match exit_code {
        None => return Msys2InstallResult { ok: false, bash_path: None, error: Some("winget-not-found".into()) },
        Some(0) => {}
        Some(_) => return Msys2InstallResult { ok: false, bash_path: None, error: Some("winget-failed".into()) },
    }
    for candidate in MSYS2_BASH_CANDIDATES {
        if (deps.is_file)(candidate) {
            return Msys2InstallResult { ok: true, bash_path: Some(candidate.to_string()), error: None };
        }
    }
    Msys2InstallResult { ok: false, bash_path: None, error: Some("bash-not-found".into()) }
}

/// system/msys2.ts: setUserShellPath
pub fn set_user_shell_path(deps: &Msys2Deps, bash_path: &str) -> bool {
    (deps.run)("setx", &["KIMI_SHELL_PATH", bash_path]) == Some(0)
}

/// system/msys2.ts: skipMsys2Prompt
pub fn skip_msys2_prompt(deps: &Msys2Deps) {
    (deps.write_marker)();
}

pub fn msys2_self_checks() -> Result<(), String> {
    let mk = |platform: &str, shell: Option<&str>, marker_exists: bool, bash_exists: bool, marker: &str| Msys2Deps {
        platform: platform.to_string(),
        env_shell_path: shell.map(|s| s.to_string()),
        marker_path: marker.to_string(),
        is_file: Box::new({
            let marker = marker.to_string();
            move |p: &str| {
                if p == marker {
                    marker_exists
                } else {
                    bash_exists
                }
            }
        }),
        write_marker: Box::new(|| true),
        run: Box::new(|_, _| Some(0)),
    };
    let linux = mk("linux", None, false, true, "/tmp/m");
    if get_msys2_status(&linux).should_prompt {
        return Err("non-win32 must not prompt".into());
    }
    let with_shell = mk("win32", Some(r"C:\msys64\usr\bin\bash.exe"), false, true, "/tmp/m");
    if get_msys2_status(&with_shell).should_prompt {
        return Err("KIMI_SHELL_PATH must suppress prompt".into());
    }
    let marked = mk("win32", None, true, true, "/tmp/m");
    if get_msys2_status(&marked).should_prompt {
        return Err("marker must suppress prompt".into());
    }
    let installed = mk("win32", None, false, true, "/tmp/m");
    let status = get_msys2_status(&installed);
    if status.should_prompt || !status.installed || status.bash_path.as_deref() != Some(MSYS2_BASH_CANDIDATES[0]) {
        return Err(format!("installed status: {status:?}"));
    }
    let missing = mk("win32", None, false, false, "/tmp/m");
    let status = get_msys2_status(&missing);
    if !status.should_prompt || status.installed {
        return Err(format!("missing status: {status:?}"));
    }
    let override_ok = mk("win32", Some(r"D:\tools\msys64\usr\bin\bash.exe"), false, false, "/tmp/m");
    if detect_msys2_bash(&override_ok).as_deref() != Some(r"D:\tools\msys64\usr\bin\bash.exe") {
        return Err("msys64 override".into());
    }
    let override_bad = mk("win32", Some(r"D:\tools\git\bin\bash.exe"), false, false, "/tmp/m");
    if detect_msys2_bash(&override_bad).is_some() {
        return Err("non-msys64 override must be ignored".into());
    }
    let install_ok = Msys2Deps {
        run: Box::new(|_, _| Some(0)),
        is_file: Box::new(|_| true),
        ..mk("win32", None, false, false, "/tmp/m")
    };
    if !install_msys2(&install_ok).ok {
        return Err("install ok".into());
    }
    let install_missing = Msys2Deps {
        run: Box::new(|_, _| None),
        ..mk("win32", None, false, false, "/tmp/m")
    };
    if install_msys2(&install_missing).error.as_deref() != Some("winget-not-found") {
        return Err("winget-not-found".into());
    }
    let install_failed = Msys2Deps {
        run: Box::new(|_, _| Some(1)),
        ..mk("win32", None, false, false, "/tmp/m")
    };
    if install_msys2(&install_failed).error.as_deref() != Some("winget-failed") {
        return Err("winget-failed".into());
    }
    let no_bash = Msys2Deps {
        run: Box::new(|_, _| Some(0)),
        is_file: Box::new(|_| false),
        ..mk("win32", None, false, false, "/tmp/m")
    };
    if install_msys2(&no_bash).error.as_deref() != Some("bash-not-found") {
        return Err("bash-not-found".into());
    }
    Ok(())
}
