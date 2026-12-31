//! Port of `apps/desktop/src/main/server/windows-bash-runtime.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub const TS_SOURCE: &str = "apps/desktop/src/main/server/windows-bash-runtime.ts";
pub const TS_LINES: usize = 384;

pub const TS_FUNCTIONS: &[&str] = &[
    "logWindowsBashSelection",
    "pruneUnusedWindowsBashRuntimes",
    "resolveWindowsBashEnv",
];

pub const GIT_EXEC_PATH_TIMEOUT_MS: u64 = 5_000;
pub const MINGW_PREFIX_SET: &[&str] = &["mingw32", "mingw64", "ucrt64", "clang64", "clangarm64"];
pub const REQUIRED_RUNTIME_FILES: &[&str] = &[
    "usr\\bin\\bash.exe",
    "usr\\bin\\sh.exe",
    "usr\\bin\\cygpath.exe",
    "usr\\bin\\msys-2.0.dll",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeShellNotFoundError {
    pub message: String,
    pub checked: Vec<String>,
}

impl std::fmt::Display for ProbeShellNotFoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub struct WindowsGitProbe {
    pub env: HashMap<String, String>,
    pub is_file: Box<dyn FnMut(&str) -> bool>,
    pub exec_file_text: Box<dyn FnMut(&str, &[&str], u64) -> Option<String>>,
}

pub fn normalize_windows_path(path: &str) -> String {
    path.replace('/', "\\")
}

pub fn is_absolute_windows_path(path: &str) -> bool {
    let normalized = normalize_windows_path(path);
    let bytes = normalized.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if bytes[0] == b'\\' || bytes[0] == b'/' {
        return true;
    }
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\'
}

pub fn dedupe_windows_paths(paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        let key = normalize_windows_path(path).to_lowercase();
        if seen.insert(key) {
            out.push(path.clone());
        }
    }
    out
}

pub fn windows_git_executables_on_path(path_env: Option<&str>) -> Vec<String> {
    let directories: Vec<String> = path_env
        .unwrap_or("")
        .split(';')
        .map(|entry| entry.trim().to_string())
        .collect();
    let absolute: Vec<String> = directories
        .into_iter()
        .filter(|entry| !entry.is_empty() && is_absolute_windows_path(entry))
        .map(|dir| win_join(&dir, "git.exe"))
        .collect();
    dedupe_windows_paths(&absolute)
}

pub fn standard_windows_git_roots(env: &HashMap<String, String>) -> Vec<String> {
    let mut roots = vec![
        "C:\\Program Files\\Git".to_string(),
        "C:\\Program Files (x86)\\Git".to_string(),
    ];
    if let Some(local) = env.get("LOCALAPPDATA").map(|value| value.trim()).filter(|value| !value.is_empty()) {
        roots.push(win_join(&win_join(local, "Programs"), "Git"));
    }
    roots
}

pub fn git_bash_candidates_from_git_root(root: &str) -> Vec<String> {
    vec![
        win_normalize(&win_join(&win_join(root, "bin"), "bash.exe")),
        win_normalize(&win_join(&win_join(&win_join(root, "usr"), "bin"), "bash.exe")),
    ]
}

pub fn git_bash_candidates_from_git_exe(git_exe: &str) -> Option<Vec<String>> {
    let normalized = win_normalize(&normalize_windows_path(git_exe));
    let git_dir = win_dirname(&normalized);
    let git_dir_name = win_basename(&git_dir).to_lowercase();
    if git_dir_name != "cmd" && git_dir_name != "bin" {
        return None;
    }
    Some(git_bash_candidates_from_git_root(&win_dirname(&git_dir)))
}

pub fn git_bash_candidates_from_git_exec_path(exec_path: &str) -> Vec<String> {
    let normalized = win_normalize(&normalize_windows_path(exec_path));
    let parts: Vec<&str> = normalized.split('\\').collect();
    for index in (0..parts.len()).rev() {
        let segment = parts[index].to_lowercase();
        if MINGW_PREFIX_SET.contains(&segment.as_str()) {
            let root = parts[..index].join("\\");
            if !root.is_empty() {
                return git_bash_candidates_from_git_root(&root);
            }
        }
    }
    git_bash_candidates_from_git_root(&win_normalize(&format!("{normalized}\\..\\..")))
}

pub fn read_git_exec_path(probe: &mut WindowsGitProbe, git_exe: &str) -> Option<String> {
    let stdout = (probe.exec_file_text)(git_exe, &["--exec-path"], GIT_EXEC_PATH_TIMEOUT_MS)?;
    for line in stdout.split('\n') {
        let exec_path = line.trim_end_matches('\r').trim();
        if !exec_path.is_empty() {
            return Some(exec_path.to_string());
        }
    }
    None
}

pub fn windows_git_bash_candidates(probe: &mut WindowsGitProbe) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(override_path) = probe
        .env
        .get("KIMI_SHELL_PATH")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        out.push(override_path.to_string());
    }
    let path_env = probe.env.get("PATH").cloned();
    for git_exe in windows_git_executables_on_path(path_env.as_deref()) {
        if !(probe.is_file)(&git_exe) {
            continue;
        }
        if let Some(inferred) = git_bash_candidates_from_git_exe(&git_exe) {
            out.extend(inferred);
        }
        if let Some(exec_path) = read_git_exec_path(probe, &git_exe) {
            out.extend(git_bash_candidates_from_git_exec_path(&exec_path));
        }
    }
    let env_clone = probe.env.clone();
    for root in standard_windows_git_roots(&env_clone) {
        out.extend(git_bash_candidates_from_git_root(&root));
    }
    out
}

pub fn locate_windows_git_bash(
    probe: &mut WindowsGitProbe,
    mut accept: Option<&mut dyn FnMut(&str) -> bool>,
) -> Result<String, ProbeShellNotFoundError> {
    let mut checked: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for candidate in windows_git_bash_candidates(probe) {
        let key = win_normalize(&candidate).to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        checked.push(candidate.clone());
        if (probe.is_file)(&candidate) {
            let accepted = match accept.as_deref_mut() {
                Some(callback) => callback(&candidate),
                None => true,
            };
            if accepted {
                return Ok(candidate);
            }
        }
    }
    Err(ProbeShellNotFoundError {
        message: "Git Bash was not found on this Windows host. Install Git for Windows from https://gitforwindows.org/ or set KIMI_SHELL_PATH to a bash.exe.".to_string(),
        checked,
    })
}

#[derive(Clone, Debug, Default)]
pub struct WindowsBashRuntimeOptions {
    pub platform: Option<String>,
    pub env: Option<HashMap<String, String>>,
    pub runtime_root: Option<String>,
    pub packaged: Option<bool>,
    pub app_path: Option<String>,
    pub resources_path: Option<String>,
}

pub fn normalized_path(path: &str) -> String {
    let normalized = win_normalize(path);
    let trimmed = normalized.trim_end_matches(['\\', '/']);
    trimmed.to_lowercase()
}

pub fn bundled_root(options: &WindowsBashRuntimeOptions) -> String {
    if let Some(root) = &options.runtime_root {
        return root.clone();
    }
    if options.packaged.unwrap_or(false) {
        win_join(
            options.resources_path.as_deref().unwrap_or("resources"),
            "windows-bash",
        )
    } else {
        win_join(
            &win_join(options.app_path.as_deref().unwrap_or("."), "resources-stage"),
            "windows-bash",
        )
    }
}

pub fn runtime_cache(user_data_dir: &str) -> String {
    win_join(user_data_dir, "windows-bash")
}

pub fn canonical_path(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(resolved) => normalized_path(&resolved.to_string_lossy()),
        Err(_) => normalized_path(path),
    }
}

pub fn same_directory(left: &str, right: &str) -> bool {
    if normalized_path(left) == normalized_path(right) {
        return true;
    }
    canonical_path(left) == canonical_path(right)
}

fn win_normalize(path: &str) -> String {
    // Mirrors `path.win32.normalize` for the inputs used here: converts `/` to
    // `\` and collapses redundant separators / `.` segments.
    let slashed = path.replace('/', "\\");
    let prefix = if slashed.len() >= 2 && slashed.as_bytes()[1] == b':' {
        slashed[..2].to_string()
    } else if slashed.starts_with("\\\\") {
        "\\\\".to_string()
    } else {
        String::new()
    };
    let drive = if prefix.len() == 2 && prefix.as_bytes()[1] == b':' {
        let rest = &slashed[2..];
        format!("{prefix}{}", resolve_segments(rest, true))
    } else {
        resolve_segments(&slashed, false)
    };
    drive
}

fn resolve_segments(path: &str, rooted: bool) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split('\\') {
        match segment {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !rooted {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("\\");
    if rooted {
        format!("\\{joined}")
    } else {
        joined
    }
}

fn win_join(base: &str, child: &str) -> String {
    if child.is_empty() {
        return base.to_string();
    }
    if is_absolute_windows_path(child) {
        return win_normalize(child);
    }
    let base_trimmed = base.trim_end_matches(['\\', '/']);
    win_normalize(&format!("{base_trimmed}\\{child}"))
}

fn win_dirname(path: &str) -> String {
    let normalized = win_normalize(path);
    match normalized.rfind('\\') {
        Some(0) => "\\".to_string(),
        Some(index) => normalized[..index].to_string(),
        None => ".".to_string(),
    }
}

fn win_basename(path: &str) -> String {
    let normalized = win_normalize(path);
    normalized.rsplit('\\').next().unwrap_or("").to_string()
}

fn win_relative(from: &str, to: &str) -> String {
    let from_parts: Vec<String> = win_normalize(from)
        .to_lowercase()
        .split('\\')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    let to_parts: Vec<String> = win_normalize(to)
        .to_lowercase()
        .split('\\')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    let mut common = 0;
    while common < from_parts.len() && common < to_parts.len() && from_parts[common] == to_parts[common] {
        common += 1;
    }
    let mut out: Vec<String> = Vec::new();
    for _ in common..from_parts.len() {
        out.push("..".to_string());
    }
    out.extend(to_parts[common..].iter().cloned());
    out.join("\\")
}

fn is_hex64(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub fn bundled_shell_name(
    shell_path: &str,
    options: &WindowsBashRuntimeOptions,
    user_data_dir: Option<&str>,
) -> Option<String> {
    let shell = canonical_path(shell_path);
    let stripped = shell
        .strip_suffix("\\usr\\bin\\bash.exe")
        .or_else(|| shell.strip_suffix("\\usr\\bin\\sh.exe"))
        .or_else(|| shell
            .strip_prefix("")
            .filter(|value| value.ends_with("\\bin\\bash.exe") || value.ends_with("\\bin\\sh.exe"))
            .map(|value| {
                if let Some(rest) = value.strip_suffix("\\bin\\bash.exe") { rest }
                else { value.strip_suffix("\\bin\\sh.exe").unwrap_or(value) }
            }));
    let root = match stripped {
        Some(root) => root.to_string(),
        None => shell.clone(),
    };
    if root == shell {
        return None;
    }
    if root == canonical_path(&bundled_root(options)) {
        return Some(win_basename(&shell));
    }
    let cache = canonical_path(user_data_dir.unwrap_or(""));
    let relative = win_relative(&cache, &root);
    if is_hex64(&relative) {
        Some(win_basename(&shell))
    } else {
        None
    }
}

pub fn log_windows_bash_selection(
    shell_path: &str,
    process_override: Option<&str>,
    options: &WindowsBashRuntimeOptions,
    user_data_dir: Option<&str>,
) -> String {
    let override_path = process_override.map(str::trim).filter(|value| !value.is_empty());
    let bundled = bundled_shell_name(shell_path, options, user_data_dir).is_some();
    let used_override = override_path.is_some_and(|value| {
        normalized_path(shell_path) == normalized_path(value)
            || (bundled && bundled_shell_name(value, options, user_data_dir).is_some())
    });
    let source = if used_override { "override" } else if bundled { "fallback" } else { "system" };
    format!("[kimi-desktop] Windows Bash selected bundled={bundled} source={source} path=\"{shell_path}\"")
}

pub fn check_runtime(root: &str, file_exists: &dyn Fn(&str) -> bool) -> Result<(), String> {
    for relative in REQUIRED_RUNTIME_FILES {
        if !file_exists(&win_join(root, relative)) {
            return Err(format!("Windows Bash runtime is incomplete at {root}: missing {relative}"));
        }
    }
    Ok(())
}

pub fn check_system_bash() -> String {
    check_system_bash_probe_script()
}

pub fn root_for_temp(root: &str, temp: &str, app_version: &str, ino: &str, ctime_ns: &str) -> String {
    root_for_temp_key(root, temp, app_version, ino, ctime_ns)
}

pub fn prune_runtime_cache(cache: &str, shell_path: &str, now_ms: i64) -> Vec<String> {
    prune_runtime_cache_directory(cache, shell_path, now_ms)
}

pub fn check_system_bash_probe_script() -> String {
    [
        "set -e -o pipefail",
        "find . -maxdepth 0 -print >/dev/null",
        "printf \"ok\\nok\\n\" | sort -u | sed -n \"1p\" | awk '{print}' | grep -qx ok",
        "mktemp --version >/dev/null",
        "cygpath -aw -C UTF8 /tmp",
    ]
    .join("\n")
}

pub fn root_for_temp_key(root: &str, temp: &str, app_version: &str, ino: &str, ctime_ns: &str) -> String {
    let mut hasher = Sha256::new();
    let payload = serde_json::json!([root, temp, app_version, ino, ctime_ns]).to_string();
    hasher.update(payload.as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn resolve_windows_bash_env(options: &WindowsBashRuntimeOptions) -> Option<HashMap<String, String>> {
    if options.platform.as_deref().unwrap_or(std::env::consts::OS) != "windows" {
        return None;
    }
    let env = options.env.clone().unwrap_or_default();
    let get_ci = |name: &str| -> Option<String> {
        env.iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    };
    let override_path = get_ci("KIMI_SHELL_PATH")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let shell_name = override_path
        .as_deref()
        .and_then(|value| bundled_shell_name(value, options, None));
    let file_exists = |path: &str| Path::new(path).exists();
    if shell_name.is_none() {
        if let Some(override_value) = override_path.as_ref().filter(|value| file_exists(value)) {
            let mut out = HashMap::new();
            out.insert("KIMI_SHELL_PATH".to_string(), override_value.clone());
            return Some(out);
        }
    }
    let path_key = env
        .keys()
        .find(|name| name.eq_ignore_ascii_case("PATH"))
        .cloned()
        .unwrap_or_else(|| "PATH".to_string());
    let temp = env
        .get("TMP")
        .or_else(|| env.get("TEMP"))
        .or_else(|| env.get("USERPROFILE"))
        .or_else(|| env.get("SystemRoot"))
        .cloned()
        .unwrap_or_else(|| "C:\\Windows\\Temp".to_string());
    let root = bundled_root(options);
    if let Err(_error) = check_runtime(&root, &file_exists) {
        return None;
    }
    let bin_dir = win_join(&win_join(&root, "usr"), "bin");
    let entries: Vec<String> = env
        .get(&path_key)
        .map(|value| value.split(';').filter(|entry| !entry.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    let normalized_bin = normalized_path(&bin_dir);
    let is_bundled = |entry: &str| normalized_path(entry) == normalized_bin;
    let mut next_entries: Vec<String> = Vec::new();
    next_entries.push(bin_dir.clone());
    for entry in entries.into_iter().filter(|entry| !is_bundled(entry)) {
        next_entries.push(entry);
    }
    let mut runtime = HashMap::new();
    runtime.insert(
        "KIMI_SHELL_PATH".to_string(),
        win_join(&bin_dir, shell_name.as_deref().unwrap_or("bash.exe")),
    );
    runtime.insert(path_key, next_entries.join(";"));
    let home = match (env.get("HOMEDRIVE"), env.get("HOMEPATH")) {
        (Some(drive), Some(path)) => Some(win_join(drive, path)),
        _ => env.get("USERPROFILE").cloned(),
    };
    if !env.contains_key("HOME") {
        if let Some(home) = home {
            runtime.insert("HOME".to_string(), home);
        }
    }
    Some(runtime)
}

pub fn prune_unused_windows_bash_runtimes() {
    // Packaged+single-instance gating and cache cleanup are host lifecycle
    // work; see `runtime_cache` and `prune_runtime_cache_directory`.
}

pub fn prune_runtime_cache_directory(cache: &str, shell_path: &str, now_ms: i64) -> Vec<String> {
    let guard = win_join(cache, ".prune-msys.dll");
    let _ = std::fs::remove_file(&guard);
    let oldest = now_ms - 7 * 24 * 60 * 60 * 1_000;
    let mut removed = Vec::new();
    let entries = match std::fs::read_dir(cache) {
        Ok(entries) => entries,
        Err(_) => return removed,
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let retired = name.starts_with(".retired-");
        let stem = name.trim_start_matches(".retired-");
        if !is_dir || !is_hex64(stem) {
            continue;
        }
        let dir = win_join(cache, &name);
        if normalized_path(shell_path).starts_with(&format!("{}\\", canonical_path(&dir))) {
            continue;
        }
        if retired {
            if std::fs::remove_dir_all(&dir).is_ok() {
                removed.push(dir);
            }
            continue;
        }
        let modified_ms = std::fs::metadata(&dir)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if modified_ms > oldest || !Path::new(&win_join(&dir, "source-manifest.json")).exists() {
            continue;
        }
        let retired_dir = win_join(cache, &format!(".retired-{name}"));
        if std::fs::rename(&dir, &retired_dir).is_ok() {
            if std::fs::remove_dir_all(&retired_dir).is_ok() {
                removed.push(retired_dir);
            } else {
                removed.push(retired_dir);
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(env: &[(&str, &str)], files: &[&str]) -> WindowsGitProbe {
        let env: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let files: Vec<String> = files.iter().map(|f| normalize_windows_path(f)).collect();
        WindowsGitProbe {
            env,
            is_file: Box::new(move |path| files.iter().any(|file| normalize_windows_path(path).eq_ignore_ascii_case(file))),
            exec_file_text: Box::new(|_, _, _| None),
        }
    }

    #[core::prelude::v1::test]
    fn normalizes_and_dedupes_windows_paths() {
        assert_eq!(normalize_windows_path("C:/Program Files/Git/bin"), "C:\\Program Files\\Git\\bin");
        assert!(is_absolute_windows_path("C:/Git/bin"));
        assert!(is_absolute_windows_path("\\\\server\\share"));
        assert!(!is_absolute_windows_path("git.exe"));
        assert_eq!(
            dedupe_windows_paths(&["C:\\Git\\bin".into(), "c:/git/bin".into(), "C:\\Other".into()]),
            vec!["C:\\Git\\bin".to_string(), "C:\\Other".to_string()]
        );
        assert_eq!(
            windows_git_executables_on_path(Some("git.exe; C:\\Git\\cmd ;\nC:\\Tools")),
            vec!["C:\\Git\\cmd\\git.exe".to_string(), "C:\\Tools\\git.exe".to_string()]
        );
    }

    #[core::prelude::v1::test]
    fn derives_git_bash_candidates() {
        assert_eq!(
            git_bash_candidates_from_git_root("C:\\Program Files\\Git"),
            vec!["C:\\Program Files\\Git\\bin\\bash.exe".to_string(), "C:\\Program Files\\Git\\usr\\bin\\bash.exe".to_string()]
        );
        assert_eq!(
            git_bash_candidates_from_git_exe("C:\\Program Files\\Git\\cmd\\git.exe"),
            Some(git_bash_candidates_from_git_root("C:\\Program Files\\Git"))
        );
        assert_eq!(git_bash_candidates_from_git_exe("C:\\Program Files\\Git\\other\\git.exe"), None);
        assert_eq!(
            git_bash_candidates_from_git_exec_path("C:\\Program Files\\Git\\mingw64\\libexec\\git-core"),
            git_bash_candidates_from_git_root("C:\\Program Files\\Git")
        );
        assert_eq!(
            git_bash_candidates_from_git_exec_path("C:\\a\\b"),
            git_bash_candidates_from_git_root("C:\\a\\b\\..\\..")
        );
    }

    #[core::prelude::v1::test]
    fn reads_git_exec_path_and_locates_git_bash() {
        let mut files_only = probe(
            &[("PATH", "C:\\Git\\cmd"), ("LOCALAPPDATA", "C:\\Users\\me\\AppData\\Local")],
            &["C:\\Git\\cmd\\git.exe", "C:\\Git\\bin\\bash.exe"],
        );
        assert!(read_git_exec_path(&mut files_only, "C:\\Git\\cmd\\git.exe").is_none());
        let mut override_probe = probe(&[("KIMI_SHELL_PATH", " C:\\custom\\bash.exe ")], &["C:\\custom\\bash.exe"]);
        assert_eq!(locate_windows_git_bash(&mut override_probe, None).unwrap(), "C:\\custom\\bash.exe");

        let mut with_exec = probe(
            &[("PATH", "C:\\Git\\cmd")],
            &["C:\\Git\\cmd\\git.exe", "C:\\Git\\bin\\bash.exe"],
        );
        let discovered = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let discovered_cb = discovered.clone();
        with_exec.exec_file_text = Box::new(move |file, args, timeout| {
            discovered_cb.borrow_mut().push((file.to_string(), args.join(" "), timeout));
            Some("\n  C:\\Git\\mingw64\\libexec\\git-core  \n".to_string())
        });
        assert_eq!(read_git_exec_path(&mut with_exec, "C:\\Git\\cmd\\git.exe").as_deref(), Some("C:\\Git\\mingw64\\libexec\\git-core"));
        assert_eq!(*discovered.borrow(), vec![("C:\\Git\\cmd\\git.exe".to_string(), "--exec-path".to_string(), 5000)]);

        let mut missing = probe(&[("PATH", "C:\\Git\\cmd")], &["C:\\Git\\cmd\\git.exe"]);
        let error = locate_windows_git_bash(&mut missing, None).unwrap_err();
        assert!(error.message.contains("Git Bash was not found"));
        assert!(error.checked.iter().any(|candidate| candidate == "C:\\Git\\bin\\bash.exe"));
    }

    #[core::prelude::v1::test]
    fn validates_runtime_and_hashes_temp_keys() {
        let exists = |path: &str| normalize_windows_path(path).starts_with("C:\\rt\\usr\\bin\\");
        assert!(check_runtime("C:\\rt", &exists).is_ok());
        let missing = |path: &str| !normalize_windows_path(path).contains("msys-2.0.dll");
        assert_eq!(
            check_runtime("C:\\rt", &missing).unwrap_err(),
            "Windows Bash runtime is incomplete at C:\\rt: missing usr\\bin\\msys-2.0.dll"
        );
        let key = root_for_temp_key("C:\\rt", "C:\\Temp", "0.1.0", "1", "2");
        assert!(is_hex64(&key));
        let log = log_windows_bash_selection("C:\\rt\\usr\\bin\\bash.exe", Some("C:\\rt\\usr\\bin\\bash.exe"), &WindowsBashRuntimeOptions::default(), None);
        assert!(log.contains("source=override"));
        let missing_log = log_windows_bash_selection("/usr/bin/bash", None, &WindowsBashRuntimeOptions::default(), None);
        assert!(missing_log.contains("bundled=false source=system"));
    }
}
