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
