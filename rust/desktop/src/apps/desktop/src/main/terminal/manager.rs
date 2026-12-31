//! Port of `apps/desktop/src/main/terminal/manager.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Clone, Debug)]
pub struct TermRun {
    pub text: String,
    pub fg: Option<u32>,
    pub bg: Option<u32>,
    pub bold: bool,
    pub cursor: bool,
    pub inverse: bool,
    pub dim: bool,
}

pub struct TermTabSnapshot {
    pub grid: Option<Arc<std::sync::Mutex<Term<TermEventProxy>>>>,
    pub writer: Option<Arc<std::sync::Mutex<Box<dyn std::io::Write + Send>>>>,
    pub child: Option<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
    pub live: Arc<AtomicBool>,
    pub master: Option<Box<dyn portable_pty::MasterPty + Send>>,
    pub dims_shared: Arc<std::sync::Mutex<(u16, u16)>>,
    pub dims: (u16, u16),
    pub lines: Vec<TerminalRow>,
    pub exited: Option<String>,
    pub owner: String,
    pub pid: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct TermSshTarget {
    pub host: String,
    pub identity_file: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TermProcessEntry {
    pub pid: u32,
    pub ppid: u32,
    pub pgid: Option<i64>,
    pub foreground_group: Option<i64>,
    pub binary: String,
}

#[derive(Clone, Debug)]
pub struct TermInspectRequest {
    pub tab_id: u64,
    pub shell: String,
    pub cwd: String,
    pub pid: Option<u32>,
    pub known: bool,
}

#[derive(Clone, Debug)]
pub struct TermActivityInfo {
    pub tab_id: u64,
    pub state: &'static str,
    pub binary: String,
    pub cwd: String,
    pub processes: Vec<(u32, String)>,
}

pub struct TermCwdTip {
    pub text: String,
    pub bg: Hsla,
    pub fg: Hsla,
}

impl Render for TermCwdTip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(6.))
            .py(px(2.))
            .rounded(px(4.))
            .bg(self.bg)
            .text_color(self.fg)
            .text_size(px(11.))
            .child(self.text.clone())
    }
}

pub struct TerminalRow {
    pub runs: Vec<TermRun>,
    pub cursor_col: Option<usize>,
}

pub struct TermDims {
    pub cols: usize,
    pub rows: usize,
}

impl alacritty_terminal::grid::Dimensions for TermDims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub type TermWriter = Arc<std::sync::Mutex<Box<dyn Write + Send>>>;

pub struct TermEventProxy {
    pub writer: TermWriter,
    pub dims: Arc<std::sync::Mutex<(u16, u16)>>,
}

impl EventListener for TermEventProxy {
    fn send_event(&self, event: TermEvent) {
        let text: Option<String> = match event {
            TermEvent::PtyWrite(text) => Some(text),
            TermEvent::TextAreaSizeRequest(format) => {
                let (cols, rows) = self.dims.lock().map(|d| *d).unwrap_or((80, 24));
                Some(format(TermWindowSize {
                    num_lines: rows,
                    num_cols: cols,
                    cell_width: 0,
                    cell_height: 0,
                }))
            }
            _ => None,
        };
        if let Some(text) = text {
            if let Ok(mut writer) = self.writer.lock() {
                let _ = writer.write_all(text.as_bytes());
                let _ = writer.flush();
            }
        }
    }
}

pub fn keystroke_to_pty_bytes(ks: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    if ks.modifiers.platform {
        return None;
    }
    let key = ks.key.to_lowercase();
    let alt = ks.modifiers.alt;
    let with_alt = |bytes: &[u8]| -> Vec<u8> {
        if alt {
            let mut v = vec![27u8];
            v.extend_from_slice(bytes);
            v
        } else {
            bytes.to_vec()
        }
    };
    let mod_param: u32 = 1
        + if ks.modifiers.shift { 1 } else { 0 }
        + if alt { 2 } else { 0 }
        + if ks.modifiers.control { 4 } else { 0 };
    if mod_param > 1 {
        let modified: Option<String> = match key.as_str() {
            "arrowup" | "up" => Some(format!("\x1b[1;{mod_param}A")),
            "arrowdown" | "down" => Some(format!("\x1b[1;{mod_param}B")),
            "arrowright" | "right" => Some(format!("\x1b[1;{mod_param}C")),
            "arrowleft" | "left" => Some(format!("\x1b[1;{mod_param}D")),
            "home" => Some(format!("\x1b[1;{mod_param}H")),
            "end" => Some(format!("\x1b[1;{mod_param}F")),
            "insert" => Some(format!("\x1b[2;{mod_param}~")),
            "delete" => Some(format!("\x1b[3;{mod_param}~")),
            "pageup" => Some(format!("\x1b[5;{mod_param}~")),
            "pagedown" => Some(format!("\x1b[6;{mod_param}~")),
            "f1" => Some(format!("\x1b[1;{mod_param}P")),
            "f2" => Some(format!("\x1b[1;{mod_param}Q")),
            "f3" => Some(format!("\x1b[1;{mod_param}R")),
            "f4" => Some(format!("\x1b[1;{mod_param}S")),
            "f5" => Some(format!("\x1b[15;{mod_param}~")),
            "f6" => Some(format!("\x1b[17;{mod_param}~")),
            "f7" => Some(format!("\x1b[18;{mod_param}~")),
            "f8" => Some(format!("\x1b[19;{mod_param}~")),
            "f9" => Some(format!("\x1b[20;{mod_param}~")),
            "f10" => Some(format!("\x1b[21;{mod_param}~")),
            "f11" => Some(format!("\x1b[23;{mod_param}~")),
            "f12" => Some(format!("\x1b[24;{mod_param}~")),
            _ => None,
        };
        if let Some(seq) = modified {
            return Some(seq.into_bytes());
        }
    }
    let named: Option<&[u8]> = match key.as_str() {
        "enter" | "return" | "kp_enter" | "keypadenter" => Some(b"\r"),
        "backspace" => Some(b"\x7f"),
        "tab" => {
            if ks.modifiers.shift {
                Some(b"\x1b[Z")
            } else {
                Some(b"\t")
            }
        }
        "escape" => Some(b"\x1b"),
        "arrowup" | "up" => Some(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }),
        "arrowdown" | "down" => Some(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }),
        "arrowright" | "right" => Some(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }),
        "arrowleft" | "left" => Some(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }),
        "home" => Some(if app_cursor { b"\x1bOH" } else { b"\x1b[H" }),
        "end" => Some(if app_cursor { b"\x1bOF" } else { b"\x1b[F" }),
        "pageup" => Some(b"\x1b[5~"),
        "pagedown" => Some(b"\x1b[6~"),
        "insert" => Some(b"\x1b[2~"),
        "delete" => Some(b"\x1b[3~"),
        "f1" => Some(b"\x1bOP"),
        "f2" => Some(b"\x1bOQ"),
        "f3" => Some(b"\x1bOR"),
        "f4" => Some(b"\x1bOS"),
        "f5" => Some(b"\x1b[15~"),
        "f6" => Some(b"\x1b[17~"),
        "f7" => Some(b"\x1b[18~"),
        "f8" => Some(b"\x1b[19~"),
        "f9" => Some(b"\x1b[20~"),
        "f10" => Some(b"\x1b[21~"),
        "f11" => Some(b"\x1b[23~"),
        "f12" => Some(b"\x1b[24~"),
        "shift" | "control" | "alt" | "meta" | "cmd" | "command" | "super" | "win"
        | "capslock" | "fn" => return None,
        _ => None,
    };
    if let Some(bytes) = named {
        return Some(with_alt(bytes));
    }
    if ks.modifiers.control {
        if key == "space" {
            return Some(with_alt(&[0]));
        }
        let bytes = key.as_bytes();
        if bytes.len() == 1 {
            let c = bytes[0].to_ascii_lowercase();
            if c.is_ascii_lowercase() {
                return Some(with_alt(&[c - b'a' + 1]));
            }
            return match c {
                b'[' => Some(with_alt(&[27])),
                b'\\' => Some(with_alt(&[28])),
                b']' => Some(with_alt(&[29])),
                b'^' => Some(with_alt(&[30])),
                b'_' => Some(with_alt(&[31])),
                _ => None,
            };
        }
        return None;
    }
    let text = ks
        .key_char
        .clone()
        .or_else(|| if key.len() == 1 || key == "space" { Some(key.clone()) } else { None });
    let text = text?;
    let mut out: Vec<u8> = Vec::new();
    if alt {
        out.push(27);
    }
    if key == "space" && ks.key_char.is_none() {
        out.push(b' ');
    } else {
        out.extend_from_slice(text.as_bytes());
    }
    Some(out)
}

pub fn shell_candidates() -> Vec<String> {
    #[cfg(windows)]
    {
        let mut v: Vec<String> = Vec::new();
        let program_files = std::env::var("ProgramFiles")
            .unwrap_or_else(|_| "C:\\Program Files".to_string())
            .trim_end_matches('\\')
            .to_string();
        let pwsh_path = format!("{program_files}\\PowerShell\\7\\pwsh.exe");
        if std::path::Path::new(&pwsh_path).is_file() {
            v.push(pwsh_path);
        }
        for candidate in ["pwsh.exe", "powershell.exe"] {
            if !v.iter().any(|existing| existing.eq_ignore_ascii_case(candidate)) {
                v.push(candidate.to_string());
            }
        }
        let system_root = std::env::var("SystemRoot")
            .unwrap_or_else(|_| "C:\\Windows".to_string())
            .trim_end_matches('\\')
            .to_string();
        let powershell_path =
            format!("{system_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        if std::path::Path::new(&powershell_path).is_file()
            && !v.iter().any(|existing| existing.eq_ignore_ascii_case(&powershell_path))
        {
            v.push(powershell_path);
        }
        let comspec = std::env::var("COMSPEC")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "cmd.exe".to_string());
        if !v.contains(&comspec) {
            v.push(comspec);
        }
        v
    }
    #[cfg(not(windows))]
    {
        if let Ok(shell) = std::env::var("SHELL") {
            if !shell.is_empty() {
                return vec![shell];
            }
        }
        vec![if cfg!(target_os = "macos") {
            "/bin/zsh".to_string()
        } else {
            "/bin/sh".to_string()
        }]
    }
}

pub fn terminal_home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "/".to_string())
}

pub fn normalize_terminal_ssh_target(host: &str, identity_file: Option<&str>) -> Option<TermSshTarget> {
    if host.is_empty() || host.starts_with('-') {
        return None;
    }
    Some(TermSshTarget {
        host: host.to_string(),
        identity_file: identity_file
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        cwd: None,
    })
}

pub fn resolve_ssh_executable() -> String {
    #[cfg(not(windows))]
    {
        "ssh".to_string()
    }
    #[cfg(windows)]
    {
        let path_value = std::env::var("PATH")
            .or_else(|_| std::env::var("Path"))
            .unwrap_or_default();
        for raw_dir in path_value.split(';') {
            let dir = raw_dir.trim().trim_matches('"');
            if dir.is_empty() {
                continue;
            }
            let candidate = format!("{}\\ssh.exe", dir.trim_end_matches('\\'));
            if std::path::Path::new(&candidate).is_file() {
                return candidate;
            }
        }
        let system_root = std::env::var("SystemRoot")
            .unwrap_or_else(|_| "C:\\Windows".to_string())
            .trim_end_matches('\\')
            .to_string();
        let open_ssh = format!("{system_root}\\System32\\OpenSSH\\ssh.exe");
        if std::path::Path::new(&open_ssh).is_file() {
            return open_ssh;
        }
        let program_files = std::env::var("ProgramFiles")
            .unwrap_or_else(|_| "C:\\Program Files".to_string())
            .trim_end_matches('\\')
            .to_string();
        let git_ssh = format!("{program_files}\\Git\\usr\\bin\\ssh.exe");
        if std::path::Path::new(&git_ssh).is_file() {
            return git_ssh;
        }
        "ssh.exe".to_string()
    }
}

pub fn build_ssh_terminal_args(ssh: &TermSshTarget, cwd: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-t".to_string(),
        "-o".to_string(),
        "ServerAliveInterval=15".to_string(),
        "-o".to_string(),
        "ServerAliveCountMax=3".to_string(),
        "-o".to_string(),
        "StrictHostKeyChecking=accept-new".to_string(),
    ];
    if let Some(identity) = &ssh.identity_file {
        if !identity.is_empty() {
            args.push("-i".to_string());
            args.push(identity.clone());
            args.push("-o".to_string());
            args.push("IdentitiesOnly=yes".to_string());
        }
    }
    args.push("--".to_string());
    args.push(ssh.host.clone());
    if let Some(cwd) = cwd {
        if !cwd.is_empty() {
            args.push(format!(
                "cd {}; exec \"${{SHELL:-/bin/sh}}\" -l",
                sh_quote_terminal(cwd)
            ));
        }
    }
    args
}

pub fn read_terminal_processes() -> Option<Vec<TermProcessEntry>> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name | ConvertTo-Json -Compress",
        ]);
        cmd.creation_flags(0x0800_0000);
        let out = run_capture_with_timeout(cmd, Duration::from_millis(5000))?;
        Some(parse_windows_terminal_processes(&out))
    }
    #[cfg(not(windows))]
    {
        let mut cmd = std::process::Command::new("/bin/ps");
        cmd.args(["-axo", "pid=,ppid=,pgid=,tpgid=,stat=,comm="]);
        let out = run_capture_with_timeout(cmd, Duration::from_millis(3000))?;
        Some(parse_unix_terminal_processes(&out))
    }
}

pub fn inspect_terminal_activity(
    requested: &[TermInspectRequest],
    entries: Option<&[TermProcessEntry]>,
) -> Vec<TermActivityInfo> {
    requested
        .iter()
        .map(|req| {
            if !req.known {
                TermActivityInfo {
                    tab_id: req.tab_id,
                    state: "exited",
                    binary: String::new(),
                    cwd: String::new(),
                    processes: Vec::new(),
                }
            } else {
                terminal_activity_of(req, entries)
            }
        })
        .collect()
}

pub fn terminal_inspect_ids_valid(ids: &[String]) -> bool {
    ids.len() <= 512
        && ids
            .iter()
            .all(|id| !id.is_empty() && id.len() <= 128)
}

pub fn ansi_color_to_rgb(color: alacritty_terminal::vte::ansi::Color, dark: bool) -> Option<u32> {
    const PALETTE_DARK: [u32; 16] = [
        0x484f58, 0xf85149, 0x3fb950, 0xd29922, 0x1a88ff, 0xd2a8ff, 0x76e3ea, 0xd9d9d9,
        0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
    ];
    const PALETTE_LIGHT: [u32; 16] = [
        0x24292f, 0xc0392b, 0x0e7a38, 0xa9610a, 0x1783ff, 0x8250df, 0x1b7c83, 0x1a1a1a,
        0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
    ];
    let palette = if dark { &PALETTE_DARK } else { &PALETTE_LIGHT };
    match color {
        alacritty_terminal::vte::ansi::Color::Named(named) => {
            let v = named as u32;
            if v < 16 {
                Some(palette[v as usize])
            } else if (259..267).contains(&v) {
                Some(palette[(v - 259) as usize])
            } else {
                None
            }
        }
        alacritty_terminal::vte::ansi::Color::Spec(rgb) => {
            Some(((rgb.r as u32) << 16) | ((rgb.g as u32) << 8) | rgb.b as u32)
        }
        alacritty_terminal::vte::ansi::Color::Indexed(i) => {
            let i = i as u32;
            if i < 16 {
                Some(palette[i as usize])
            } else if i < 232 {
                let i = i - 16;
                let levels = [0u32, 95, 135, 175, 215, 255];
                let r = levels[(i / 36) as usize];
                let g = levels[((i % 36) / 6) as usize];
                let b = levels[(i % 6) as usize];
                Some((r << 16) | (g << 8) | b)
            } else {
                let v = 8 + (i - 232) * 10;
                Some((v << 16) | (v << 8) | v)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Port of `apps/desktop/src/main/terminal/manager.ts` lifecycle state machine.
// ---------------------------------------------------------------------------

pub const MAX_DIMENSION: i64 = 500;
pub const DEFAULT_COLS: i64 = 80;
pub const DEFAULT_ROWS: i64 = 24;
pub const MAX_INPUT_CHARS: usize = 1_000_000;
pub const MAX_TERMINALS: usize = 32;

static TERMINAL_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn clamp_dimension(value: Option<f64>, fallback: i64) -> u16 {
    let raw = match value {
        Some(v) if v.is_finite() => v.round() as i64,
        _ => fallback,
    };
    raw.clamp(1, MAX_DIMENSION) as u16
}

pub fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn bump_terminal_generation() -> u64 {
    TERMINAL_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

pub fn current_terminal_generation() -> u64 {
    TERMINAL_GENERATION.load(std::sync::atomic::Ordering::SeqCst)
}

fn join_win32(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim_end_matches(['\\', '/']))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\\")
}

/// TS `resolveDefaultShell`.
pub fn resolve_default_shell<F>(
    platform: &str,
    env: &std::collections::BTreeMap<String, String>,
    path_exists: F,
) -> String
where
    F: Fn(&str) -> bool,
{
    if platform == "win32" {
        let program_files = env
            .get("ProgramFiles")
            .map(String::as_str)
            .unwrap_or("C:\\Program Files");
        let pwsh = join_win32(&[program_files, "PowerShell", "7", "pwsh.exe"]);
        if path_exists(&pwsh) {
            return pwsh;
        }
        let path_value = env
            .get("PATH")
            .or_else(|| env.get("Path"))
            .map(String::as_str)
            .unwrap_or("");
        for dir in path_value.split(';') {
            if dir.is_empty() {
                continue;
            }
            let candidate = join_win32(&[dir, "pwsh.exe"]);
            if path_exists(&candidate) {
                return candidate;
            }
        }
        let system_root = env
            .get("SystemRoot")
            .map(String::as_str)
            .unwrap_or("C:\\Windows");
        let powershell = join_win32(&[system_root, "System32", "WindowsPowerShell", "v1.0", "powershell.exe"]);
        if path_exists(&powershell) {
            return powershell;
        }
        return env
            .get("COMSPEC")
            .cloned()
            .unwrap_or_else(|| "cmd.exe".to_string());
    }
    if let Some(shell) = env.get("SHELL").filter(|s| !s.is_empty()) {
        return shell.clone();
    }
    if platform == "darwin" {
        "/bin/zsh".to_string()
    } else {
        "/bin/sh".to_string()
    }
}

/// TS `resolveSshExecutable`.
pub fn resolve_ssh_executable_with<F>(
    platform: &str,
    env: &std::collections::BTreeMap<String, String>,
    path_exists: F,
) -> String
where
    F: Fn(&str) -> bool,
{
    if platform != "win32" {
        return "ssh".to_string();
    }
    let path_value = env
        .get("PATH")
        .or_else(|| env.get("Path"))
        .map(String::as_str)
        .unwrap_or("");
    for raw_dir in path_value.split(';') {
        let dir = raw_dir.trim().trim_matches('"');
        if dir.is_empty() {
            continue;
        }
        let candidate = join_win32(&[dir, "ssh.exe"]);
        if path_exists(&candidate) {
            return candidate;
        }
    }
    let system_root = env
        .get("SystemRoot")
        .map(String::as_str)
        .unwrap_or("C:\\Windows");
    let open_ssh = join_win32(&[system_root, "System32", "OpenSSH", "ssh.exe"]);
    if path_exists(&open_ssh) {
        return open_ssh;
    }
    let program_files = env
        .get("ProgramFiles")
        .map(String::as_str)
        .unwrap_or("C:\\Program Files");
    let git_ssh = join_win32(&[program_files, "Git", "usr", "bin", "ssh.exe"]);
    if path_exists(&git_ssh) {
        return git_ssh;
    }
    "ssh.exe".to_string()
}

/// TS `defaultShellEnv`.
pub fn default_shell_env(
    platform: &str,
    locale: &str,
    env: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, String> {
    let mut clean = std::collections::BTreeMap::new();
    for (k, v) in env {
        if k == "KIMI_CODE_REGION_MARKER" {
            continue;
        }
        clean.insert(k.clone(), v.clone());
    }
    if platform != "win32" && !clean.contains_key("LANG") && !clean.contains_key("LC_ALL") {
        clean.insert(
            "LANG".to_string(),
            if locale.to_lowercase().starts_with("zh") {
                "zh_CN.UTF-8".to_string()
            } else {
                "en_US.UTF-8".to_string()
            },
        );
    }
    clean
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeTerminalInfo {
    pub id: String,
    pub shell: String,
    pub cwd: String,
}

#[derive(Clone, Debug, Default)]
pub struct NativeTerminalCreateOptions {
    pub cwd: Option<String>,
    pub cols: Option<f64>,
    pub rows: Option<f64>,
    pub ssh: Option<TermSshTarget>,
}

pub struct PtySpawnOptions {
    pub name: String,
    pub cwd: String,
    pub env: std::collections::BTreeMap<String, String>,
    pub cols: u16,
    pub rows: u16,
}

pub trait ManagedPty: Send + Sync {
    fn pid(&self) -> Option<u32>;
    fn write(&self, data: &str);
    fn resize(&self, cols: u16, rows: u16);
    fn kill(&self);
    fn set_on_data(&self, listener: Arc<dyn Fn(String) + Send + Sync>);
    fn set_on_exit(&self, listener: Arc<dyn Fn(Option<i32>) + Send + Sync>);
}

struct ManagedTerminalEntry {
    pty: Arc<dyn ManagedPty>,
    info: NativeTerminalInfo,
    gen: u64,
}

pub struct TerminalManagerDeps {
    pub platform: String,
    pub env: std::collections::BTreeMap<String, String>,
    pub home_dir: String,
    pub locale: Arc<dyn Fn() -> String + Send + Sync>,
    pub spawn_pty: Arc<dyn Fn(&str, &[String], PtySpawnOptions) -> Arc<dyn ManagedPty> + Send + Sync>,
    pub path_exists: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub is_directory: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub push_output: Arc<dyn Fn(&str, &str) + Send + Sync>,
    pub push_exit: Arc<dyn Fn(&str, Option<i32>) + Send + Sync>,
}

#[derive(Clone)]
pub struct TerminalManager {
    deps: Arc<TerminalManagerDeps>,
    terminals: Arc<std::sync::Mutex<std::collections::HashMap<String, ManagedTerminalEntry>>>,
    live_ptys: Arc<std::sync::Mutex<usize>>,
    next_id: Arc<std::sync::atomic::AtomicU64>,
}

impl TerminalManager {
    pub fn new(deps: TerminalManagerDeps) -> Self {
        Self {
            deps: Arc::new(deps),
            terminals: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            live_ptys: Arc::new(std::sync::Mutex::new(0)),
            next_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
        }
    }

    fn shell_label(shell_path: &str) -> String {
        let normalized = shell_path.replace('\\', "/");
        let base = normalized.rsplit('/').next().unwrap_or(&normalized);
        if base.to_lowercase().ends_with(".exe") {
            base[..base.len() - 4].to_string()
        } else {
            base.to_string()
        }
    }

    fn resolve_cwd(&self, cwd: Option<&str>) -> String {
        match cwd {
            Some(c) if !c.is_empty() && (self.deps.is_directory)(c) => c.to_string(),
            _ => self.deps.home_dir.clone(),
        }
    }

    pub fn create(&self, options: NativeTerminalCreateOptions) -> Result<NativeTerminalInfo, String> {
        if self.terminals.lock().unwrap().len() >= MAX_TERMINALS {
            return Err(format!("terminal limit reached ({MAX_TERMINALS})"));
        }
        let gen = current_terminal_generation();
        let file = match &options.ssh {
            Some(_) => resolve_ssh_executable_with(&self.deps.platform, &self.deps.env, |p| (self.deps.path_exists)(p)),
            None => resolve_default_shell(&self.deps.platform, &self.deps.env, |p| (self.deps.path_exists)(p)),
        };
        let args = match &options.ssh {
            Some(ssh) => build_ssh_terminal_args(ssh, options.cwd.as_deref()),
            None => Vec::new(),
        };
        let spawn_cwd = if options.ssh.is_some() {
            self.deps.home_dir.clone()
        } else {
            self.resolve_cwd(options.cwd.as_deref())
        };
        let reported_cwd = if options.ssh.is_some() {
            options
                .cwd
                .clone()
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| "~".to_string())
        } else {
            spawn_cwd.clone()
        };
        let cols = clamp_dimension(options.cols, DEFAULT_COLS);
        let rows = clamp_dimension(options.rows, DEFAULT_ROWS);
        let pty = (self.deps.spawn_pty)(
            &file,
            &args,
            PtySpawnOptions {
                name: "xterm-256color".to_string(),
                cwd: spawn_cwd,
                env: default_shell_env(&self.deps.platform, &(self.deps.locale)(), &self.deps.env),
                cols,
                rows,
            },
        );
        *self.live_ptys.lock().unwrap() += 1;
        if gen != current_terminal_generation() {
            let live = self.live_ptys.clone();
            pty.set_on_exit(Arc::new(move |_| {
                let mut g = live.lock().unwrap();
                *g = g.saturating_sub(1);
            }));
            pty.kill();
            return Err("terminal-create superseded by a renderer navigation".to_string());
        }
        let id = format!(
            "term-{}",
            self.next_id.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        );
        let info = NativeTerminalInfo {
            id: id.clone(),
            shell: Self::shell_label(&file),
            cwd: reported_cwd,
        };
        self.terminals.lock().unwrap().insert(
            id.clone(),
            ManagedTerminalEntry {
                pty: pty.clone(),
                info: info.clone(),
                gen,
            },
        );
        let terms = self.terminals.clone();
        let deps = self.deps.clone();
        let data_id = id.clone();
        pty.set_on_data(Arc::new(move |data| {
            if terms.lock().unwrap().contains_key(&data_id) {
                (deps.push_output)(&data_id, &data);
            }
        }));
        let terms = self.terminals.clone();
        let deps = self.deps.clone();
        let live = self.live_ptys.clone();
        let exit_id = id;
        pty.set_on_exit(Arc::new(move |exit_code| {
            {
                let mut g = live.lock().unwrap();
                *g = g.saturating_sub(1);
            }
            if terms.lock().unwrap().remove(&exit_id).is_some() {
                (deps.push_exit)(&exit_id, exit_code);
            }
        }));
        Ok(info)
    }

    pub fn write(&self, id: &str, data: &str) {
        if data.is_empty() {
            return;
        }
        let pty = self.terminals.lock().unwrap().get(id).map(|e| e.pty.clone());
        if let Some(pty) = pty {
            let mut u16_count = 0usize;
            let mut end_byte = data.len();
            for (idx, ch) in data.char_indices() {
                let units = ch.len_utf16();
                if u16_count + units > MAX_INPUT_CHARS {
                    end_byte = idx;
                    break;
                }
                u16_count += units;
            }
            pty.write(&data[..end_byte]);
        }
    }

    pub fn resize(&self, id: &str, cols: f64, rows: f64) {
        let pty = self.terminals.lock().unwrap().get(id).map(|e| e.pty.clone());
        if let Some(pty) = pty {
            pty.resize(
                clamp_dimension(Some(cols), DEFAULT_COLS),
                clamp_dimension(Some(rows), DEFAULT_ROWS),
            );
        }
    }

    pub fn close(&self, id: &str) {
        let entry = self.terminals.lock().unwrap().remove(id);
        if let Some(entry) = entry {
            entry.pty.kill();
        }
    }

    pub fn kill_all(&self) {
        let entries: Vec<ManagedTerminalEntry> = {
            let mut map = self.terminals.lock().unwrap();
            map.drain().map(|(_, v)| v).collect()
        };
        for entry in entries {
            entry.pty.kill();
        }
    }

    pub fn kill_stale(&self) {
        let current = current_terminal_generation();
        let stale: Vec<Arc<dyn ManagedPty>> = {
            let mut map = self.terminals.lock().unwrap();
            let ids: Vec<String> = map
                .iter()
                .filter(|(_, e)| e.gen < current)
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| map.remove(&id).map(|e| e.pty))
                .collect()
        };
        for pty in stale {
            pty.kill();
        }
    }

    pub fn size(&self) -> usize {
        self.terminals.lock().unwrap().len()
    }

    pub fn live_count(&self) -> usize {
        *self.live_ptys.lock().unwrap()
    }

    pub fn generation(&self) -> u64 {
        current_terminal_generation()
    }
}

#[cfg(test)]
mod manager_lifecycle_tests {
    use super::*;
    use std::sync::Mutex;

    struct FakePty {
        killed: Arc<std::sync::atomic::AtomicBool>,
        writes: Arc<Mutex<Vec<String>>>,
        resizes: Arc<Mutex<Vec<(u16, u16)>>>,
        on_data: Mutex<Option<Arc<dyn Fn(String) + Send + Sync>>>,
        on_exit: Mutex<Option<Arc<dyn Fn(Option<i32>) + Send + Sync>>>,
    }

    impl FakePty {
        fn new() -> Self {
            Self {
                killed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                writes: Arc::new(Mutex::new(Vec::new())),
                resizes: Arc::new(Mutex::new(Vec::new())),
                on_data: Mutex::new(None),
                on_exit: Mutex::new(None),
            }
        }
        fn emit_exit(&self, code: Option<i32>) {
            let cb = self.on_exit.lock().unwrap().clone();
            if let Some(cb) = cb {
                cb(code);
            }
        }
    }

    impl ManagedPty for FakePty {
        fn pid(&self) -> Option<u32> { Some(42) }
        fn write(&self, data: &str) { self.writes.lock().unwrap().push(data.to_string()); }
        fn resize(&self, cols: u16, rows: u16) { self.resizes.lock().unwrap().push((cols, rows)); }
        fn kill(&self) {
            self.killed.store(true, std::sync::atomic::Ordering::SeqCst);
            self.emit_exit(Some(0));
        }
        fn set_on_data(&self, listener: Arc<dyn Fn(String) + Send + Sync>) { *self.on_data.lock().unwrap() = Some(listener); }
        fn set_on_exit(&self, listener: Arc<dyn Fn(Option<i32>) + Send + Sync>) { *self.on_exit.lock().unwrap() = Some(listener); }
    }

    #[core::prelude::v1::test]
    fn enforces_shell_env_clamping_and_terminal_limit() {
        let mut env = std::collections::BTreeMap::new();
        env.insert("KIMI_CODE_REGION_MARKER".into(), "drop".into());
        let cleaned = default_shell_env("darwin", "zh-CN", &env);
        assert!(!cleaned.contains_key("KIMI_CODE_REGION_MARKER"));
        assert_eq!(cleaned.get("LANG").map(String::as_str), Some("zh_CN.UTF-8"));
        assert_eq!(resolve_default_shell("darwin", &env, |_| false), "/bin/zsh");
        assert_eq!(resolve_default_shell("linux", &env, |_| false), "/bin/sh");
        assert_eq!(clamp_dimension(Some(999.0), DEFAULT_COLS), 500);
        assert_eq!(clamp_dimension(Some(0.0), DEFAULT_COLS), 1);
        assert_eq!(clamp_dimension(Some(f64::NAN), DEFAULT_ROWS), 24);
        assert_eq!(sh_quote("a'b"), "'a'\\''b'");

        let exits = Arc::new(Mutex::new(Vec::<String>::new()));
        let exits_cb = exits.clone();
        let manager = TerminalManager::new(TerminalManagerDeps {
            platform: "darwin".into(),
            env,
            home_dir: "/home/u".into(),
            locale: Arc::new(|| "en".into()),
            spawn_pty: Arc::new(|_, _, _| Arc::new(FakePty::new())),
            path_exists: Arc::new(|_| false),
            is_directory: Arc::new(|p| p == "/proj"),
            push_output: Arc::new(|_, _| {}),
            push_exit: Arc::new(move |id, _| exits_cb.lock().unwrap().push(id.to_string())),
        });

        let mut ids = Vec::new();
        for _ in 0..MAX_TERMINALS {
            let info = manager
                .create(NativeTerminalCreateOptions {
                    cwd: Some("/proj".into()),
                    cols: Some(100.0),
                    rows: Some(30.0),
                    ssh: None,
                })
                .unwrap();
            assert_eq!(info.shell, "zsh");
            assert_eq!(info.cwd, "/proj");
            ids.push(info.id);
        }
        assert!(manager.create(NativeTerminalCreateOptions::default()).is_err());
        assert_eq!(manager.size(), MAX_TERMINALS);
        manager.kill_all();
        assert_eq!(manager.size(), 0);
        assert_eq!(manager.live_count(), 0);
        assert!(exits.lock().unwrap().is_empty());
    }
}

static GLOBAL_TERMINAL_MANAGER: std::sync::OnceLock<std::sync::Mutex<Option<TerminalManager>>> =
    std::sync::OnceLock::new();

fn terminal_manager_slot() -> &'static std::sync::Mutex<Option<TerminalManager>> {
    GLOBAL_TERMINAL_MANAGER.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn create_terminal_manager(deps: TerminalManagerDeps) -> TerminalManager {
    TerminalManager::new(deps)
}

pub fn init_terminal_manager(deps: TerminalManagerDeps) {
    if let Ok(mut slot) = terminal_manager_slot().lock() {
        *slot = Some(TerminalManager::new(deps));
    }
}

pub fn get_terminal_manager() -> &'static std::sync::Mutex<Option<TerminalManager>> {
    terminal_manager_slot()
}

pub fn kill_all_terminals() {
    if let Ok(slot) = terminal_manager_slot().lock() {
        if let Some(mgr) = slot.as_ref() {
            mgr.kill_all();
        }
    }
}

pub fn kill_stale_terminals() {
    if let Ok(slot) = terminal_manager_slot().lock() {
        if let Some(mgr) = slot.as_ref() {
            mgr.kill_stale();
        }
    }
}

pub fn wait_for_terminal_exits(timeout_ms: u64) -> Option<bool> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        let live = {
            let slot = terminal_manager_slot().lock().ok()?;
            let mgr = slot.as_ref()?;
            mgr.live_count()
        };
        if live == 0 {
            return Some(true);
        }
        if std::time::Instant::now() >= deadline {
            return Some(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn finish_terminal_wait(drained: &mut bool, value: bool) -> bool {
    *drained = value;
    value
}

pub fn load_spawn(available: bool) -> Result<(), &'static str> {
    if available {
        Ok(())
    } else {
        Err("pty-spawn-unavailable")
    }
}

pub fn mark_exited(live_count: &mut usize) -> bool {
    *live_count = live_count.saturating_sub(1);
    *live_count == 0
}
