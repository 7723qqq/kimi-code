// Terminal panel helpers (renderer/components/terminal, main/terminal).

fn ansi_color_to_rgb(color: alacritty_terminal::vte::ansi::Color, dark: bool) -> Option<u32> {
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

fn snapshot_term_rows(term: &Term<TermEventProxy>, dark: bool) -> Vec<TerminalRow> {
    let grid = term.grid();
    let cursor = grid.cursor.point;
    let cursor_line = cursor.line.0;
    let spacer = CellFlags::WIDE_CHAR_SPACER | CellFlags::LEADING_WIDE_CHAR_SPACER;
    let mut rows: Vec<TerminalRow> = Vec::new();
    let mut cur_line: Option<i32> = None;
    for indexed in grid.display_iter() {
        let line = indexed.point.line.0;
        if cur_line != Some(line) {
            rows.push(TerminalRow {
                runs: Vec::new(),
                cursor_col: None,
            });
            cur_line = Some(line);
        }
        let col = indexed.point.column.0;
        let cell = indexed.cell;
        if cell.flags.intersects(spacer) {
            continue;
        }
        let mut ch = String::new();
        ch.push(cell.c);
        if let Some(zw) = cell.zerowidth() {
            for c in zw {
                ch.push(*c);
            }
        }
        let is_cursor = line == cursor_line && col == cursor.column.0;
        let fg = ansi_color_to_rgb(cell.fg, dark);
        let bg = ansi_color_to_rgb(cell.bg, dark);
        let bold = cell.flags.contains(CellFlags::BOLD);
        let inverse = cell.flags.contains(CellFlags::INVERSE);
        let dim = cell.flags.contains(CellFlags::DIM);
        let row = rows.last_mut().expect("row present");
        if is_cursor {
            row.cursor_col = Some(col);
        }
        let need_new = match row.runs.last() {
            Some(last) => {
                last.fg != fg
                    || last.bg != bg
                    || last.bold != bold
                    || last.cursor != is_cursor
                    || last.inverse != inverse
                    || last.dim != dim
            }
            None => true,
        };
        if need_new {
            row.runs.push(TermRun {
                text: String::new(),
                fg,
                bg,
                bold,
                cursor: is_cursor,
                inverse,
                dim,
            });
        }
        row.runs.last_mut().expect("run present").text.push_str(&ch);
    }
    for row in rows.iter_mut() {
        while let Some(last) = row.runs.last_mut() {
            let trimmed_len = last.text.trim_end().len();
            if trimmed_len == 0 && !last.cursor {
                row.runs.pop();
            } else {
                last.text.truncate(trimmed_len);
                break;
            }
        }
        if row.runs.is_empty() {
            row.runs.push(TermRun {
                text: " ".to_string(),
                fg: None,
                bg: None,
                bold: false,
                cursor: false,
                inverse: false,
                dim: false,
            });
        }
    }
    rows
}

fn keystroke_to_pty_bytes(ks: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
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

fn shell_candidates() -> Vec<String> {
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

fn terminal_home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "/".to_string())
}

fn normalize_terminal_ssh_target(host: &str, identity_file: Option<&str>) -> Option<TermSshTarget> {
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

fn resolve_ssh_executable() -> String {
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

fn sh_quote_terminal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn build_ssh_terminal_args(ssh: &TermSshTarget, cwd: Option<&str>) -> Vec<String> {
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

fn terminal_binary_name(value: &str) -> String {
    let trimmed = value.trim();
    let inner = if trimmed.len() >= 3 && trimmed.starts_with('(') && trimmed.ends_with(')') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let replaced = inner.replace('\\', "/");
    let last = replaced.rsplit('/').next().unwrap_or(&replaced);
    let stripped = last.strip_prefix('-').unwrap_or(last);
    if stripped.len() >= 4 && stripped[stripped.len() - 4..].eq_ignore_ascii_case(".exe") {
        stripped[..stripped.len() - 4].to_string()
    } else {
        stripped.to_string()
    }
}

fn parse_unix_terminal_processes(output: &str) -> Vec<TermProcessEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let (Some(pid_s), Some(ppid_s), Some(pgid_s), Some(tpgid_s), Some(stat)) =
            (fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if stat.contains('Z') {
            continue;
        }
        let (Ok(pid), Ok(ppid), Ok(pgid), Ok(tpgid)) = (
            pid_s.parse::<u32>(),
            ppid_s.parse::<u32>(),
            pgid_s.parse::<i64>(),
            tpgid_s.parse::<i64>(),
        ) else {
            continue;
        };
        let comm: Vec<&str> = fields.collect();
        if comm.is_empty() {
            continue;
        }
        out.push(TermProcessEntry {
            pid,
            ppid,
            pgid: Some(pgid),
            foreground_group: Some(tpgid),
            binary: terminal_binary_name(&comm.join(" ")),
        });
    }
    out
}

fn parse_windows_terminal_processes(output: &str) -> Vec<TermProcessEntry> {
    let Ok(data) = serde_json::from_str::<Value>(output) else {
        return Vec::new();
    };
    let items: Vec<Value> = match data {
        Value::Array(a) => a,
        other => vec![other],
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(pid), Some(ppid), Some(name)) = (
            obj.get("ProcessId").and_then(Value::as_i64),
            obj.get("ParentProcessId").and_then(Value::as_i64),
            obj.get("Name").and_then(Value::as_str),
        ) else {
            continue;
        };
        if pid < 0 || ppid < 0 {
            continue;
        }
        out.push(TermProcessEntry {
            pid: pid as u32,
            ppid: ppid as u32,
            pgid: None,
            foreground_group: None,
            binary: terminal_binary_name(name),
        });
    }
    out
}

fn run_capture_with_timeout(
    mut cmd: std::process::Command,
    timeout: Duration,
) -> Option<String> {
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = String::new();
        let _ = stdout.read_to_string(&mut buf);
        let _ = tx.send(buf);
    });
    match rx.recv_timeout(timeout) {
        Ok(out) => {
            let _ = child.wait();
            Some(out)
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

fn read_terminal_processes() -> Option<Vec<TermProcessEntry>> {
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

fn terminal_descendants<'a>(
    entries: &'a [TermProcessEntry],
    root_pid: u32,
) -> Vec<&'a TermProcessEntry> {
    let mut children: std::collections::HashMap<u32, Vec<&TermProcessEntry>> =
        std::collections::HashMap::new();
    for entry in entries {
        children.entry(entry.ppid).or_default().push(entry);
    }
    let mut out: Vec<&TermProcessEntry> = Vec::new();
    let mut visited: std::collections::HashSet<u32> = std::collections::HashSet::new();
    visited.insert(root_pid);
    let mut queue: Vec<&TermProcessEntry> = children
        .get(&root_pid)
        .map(|v| v.iter().copied().collect())
        .unwrap_or_default();
    let mut index = 0;
    while index < queue.len() {
        let entry = queue[index];
        index += 1;
        if !visited.insert(entry.pid) {
            continue;
        }
        out.push(entry);
        if let Some(kids) = children.get(&entry.pid) {
            for kid in kids {
                queue.push(kid);
            }
        }
    }
    out
}

fn terminal_activity_of(
    req: &TermInspectRequest,
    entries: Option<&[TermProcessEntry]>,
) -> TermActivityInfo {
    let unknown = TermActivityInfo {
        tab_id: req.tab_id,
        state: "unknown",
        binary: req.shell.clone(),
        cwd: req.cwd.clone(),
        processes: Vec::new(),
    };
    let Some(entries) = entries else {
        return unknown;
    };
    let Some(pid) = req.pid else {
        return unknown;
    };
    let Some(root) = entries.iter().find(|e| e.pid == pid) else {
        return unknown;
    };
    let mut processes: Vec<&TermProcessEntry> = terminal_descendants(entries, root.pid)
        .into_iter()
        .filter(|e| e.binary != "conhost" && e.binary != "OpenConsole")
        .collect();
    if root.binary != req.shell {
        processes.insert(0, root);
    }
    let foreground: Vec<&TermProcessEntry> = match root.foreground_group {
        Some(fg) => processes
            .iter()
            .copied()
            .filter(|e| e.pgid == Some(fg))
            .collect(),
        None => Vec::new(),
    };
    let active: Option<&TermProcessEntry> = foreground.last().copied().or_else(|| {
        if root.foreground_group.is_none() {
            processes.last().copied()
        } else {
            Some(root)
        }
    });
    TermActivityInfo {
        tab_id: req.tab_id,
        state: if processes.is_empty() {
            "idle"
        } else {
            "busy"
        },
        binary: active
            .map(|e| e.binary.clone())
            .unwrap_or_else(|| root.binary.clone()),
        cwd: req.cwd.clone(),
        processes: processes
            .iter()
            .map(|e| (e.pid, e.binary.clone()))
            .collect(),
    }
}

fn inspect_terminal_activity(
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

fn terminal_inspect_ids_valid(ids: &[String]) -> bool {
    ids.len() <= 512
        && ids
            .iter()
            .all(|id| !id.is_empty() && id.len() <= 128)
}
fn ansi_color_to_rgb(color: alacritty_terminal::vte::ansi::Color, dark: bool) -> Option<u32> {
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

fn snapshot_term_rows(term: &Term<TermEventProxy>, dark: bool) -> Vec<TerminalRow> {
    let grid = term.grid();
    let cursor = grid.cursor.point;
    let cursor_line = cursor.line.0;
    let spacer = CellFlags::WIDE_CHAR_SPACER | CellFlags::LEADING_WIDE_CHAR_SPACER;
    let mut rows: Vec<TerminalRow> = Vec::new();
    let mut cur_line: Option<i32> = None;
    for indexed in grid.display_iter() {
        let line = indexed.point.line.0;
        if cur_line != Some(line) {
            rows.push(TerminalRow {
                runs: Vec::new(),
                cursor_col: None,
            });
            cur_line = Some(line);
        }
        let col = indexed.point.column.0;
        let cell = indexed.cell;
        if cell.flags.intersects(spacer) {
            continue;
        }
        let mut ch = String::new();
        ch.push(cell.c);
        if let Some(zw) = cell.zerowidth() {
            for c in zw {
                ch.push(*c);
            }
        }
        let is_cursor = line == cursor_line && col == cursor.column.0;
        let fg = ansi_color_to_rgb(cell.fg, dark);
        let bg = ansi_color_to_rgb(cell.bg, dark);
        let bold = cell.flags.contains(CellFlags::BOLD);
        let inverse = cell.flags.contains(CellFlags::INVERSE);
        let dim = cell.flags.contains(CellFlags::DIM);
        let row = rows.last_mut().expect("row present");
        if is_cursor {
            row.cursor_col = Some(col);
        }
        let need_new = match row.runs.last() {
            Some(last) => {
                last.fg != fg
                    || last.bg != bg
                    || last.bold != bold
                    || last.cursor != is_cursor
                    || last.inverse != inverse
                    || last.dim != dim
            }
            None => true,
        };
        if need_new {
            row.runs.push(TermRun {
                text: String::new(),
                fg,
                bg,
                bold,
                cursor: is_cursor,
                inverse,
                dim,
            });
        }
        row.runs.last_mut().expect("run present").text.push_str(&ch);
    }
    for row in rows.iter_mut() {
        while let Some(last) = row.runs.last_mut() {
            let trimmed_len = last.text.trim_end().len();
            if trimmed_len == 0 && !last.cursor {
                row.runs.pop();
            } else {
                last.text.truncate(trimmed_len);
                break;
            }
        }
        if row.runs.is_empty() {
            row.runs.push(TermRun {
                text: " ".to_string(),
                fg: None,
                bg: None,
                bold: false,
                cursor: false,
                inverse: false,
                dim: false,
            });
        }
    }
    rows
}

fn keystroke_to_pty_bytes(ks: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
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

fn shell_candidates() -> Vec<String> {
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

fn terminal_home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "/".to_string())
}

fn normalize_terminal_ssh_target(host: &str, identity_file: Option<&str>) -> Option<TermSshTarget> {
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

fn resolve_ssh_executable() -> String {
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

fn sh_quote_terminal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn build_ssh_terminal_args(ssh: &TermSshTarget, cwd: Option<&str>) -> Vec<String> {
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

fn terminal_binary_name(value: &str) -> String {
    let trimmed = value.trim();
    let inner = if trimmed.len() >= 3 && trimmed.starts_with('(') && trimmed.ends_with(')') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let replaced = inner.replace('\\', "/");
    let last = replaced.rsplit('/').next().unwrap_or(&replaced);
    let stripped = last.strip_prefix('-').unwrap_or(last);
    if stripped.len() >= 4 && stripped[stripped.len() - 4..].eq_ignore_ascii_case(".exe") {
        stripped[..stripped.len() - 4].to_string()
    } else {
        stripped.to_string()
    }
}

fn parse_unix_terminal_processes(output: &str) -> Vec<TermProcessEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let (Some(pid_s), Some(ppid_s), Some(pgid_s), Some(tpgid_s), Some(stat)) =
            (fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if stat.contains('Z') {
            continue;
        }
        let (Ok(pid), Ok(ppid), Ok(pgid), Ok(tpgid)) = (
            pid_s.parse::<u32>(),
            ppid_s.parse::<u32>(),
            pgid_s.parse::<i64>(),
            tpgid_s.parse::<i64>(),
        ) else {
            continue;
        };
        let comm: Vec<&str> = fields.collect();
        if comm.is_empty() {
            continue;
        }
        out.push(TermProcessEntry {
            pid,
            ppid,
            pgid: Some(pgid),
            foreground_group: Some(tpgid),
            binary: terminal_binary_name(&comm.join(" ")),
        });
    }
    out
}

fn parse_windows_terminal_processes(output: &str) -> Vec<TermProcessEntry> {
    let Ok(data) = serde_json::from_str::<Value>(output) else {
        return Vec::new();
    };
    let items: Vec<Value> = match data {
        Value::Array(a) => a,
        other => vec![other],
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(pid), Some(ppid), Some(name)) = (
            obj.get("ProcessId").and_then(Value::as_i64),
            obj.get("ParentProcessId").and_then(Value::as_i64),
            obj.get("Name").and_then(Value::as_str),
        ) else {
            continue;
        };
        if pid < 0 || ppid < 0 {
            continue;
        }
        out.push(TermProcessEntry {
            pid: pid as u32,
            ppid: ppid as u32,
            pgid: None,
            foreground_group: None,
            binary: terminal_binary_name(name),
        });
    }
    out
}

fn run_capture_with_timeout(
    mut cmd: std::process::Command,
    timeout: Duration,
) -> Option<String> {
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = String::new();
        let _ = stdout.read_to_string(&mut buf);
        let _ = tx.send(buf);
    });
    match rx.recv_timeout(timeout) {
        Ok(out) => {
            let _ = child.wait();
            Some(out)
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

fn read_terminal_processes() -> Option<Vec<TermProcessEntry>> {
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

fn terminal_descendants<'a>(
    entries: &'a [TermProcessEntry],
    root_pid: u32,
) -> Vec<&'a TermProcessEntry> {
    let mut children: std::collections::HashMap<u32, Vec<&TermProcessEntry>> =
        std::collections::HashMap::new();
    for entry in entries {
        children.entry(entry.ppid).or_default().push(entry);
    }
    let mut out: Vec<&TermProcessEntry> = Vec::new();
    let mut visited: std::collections::HashSet<u32> = std::collections::HashSet::new();
    visited.insert(root_pid);
    let mut queue: Vec<&TermProcessEntry> = children
        .get(&root_pid)
        .map(|v| v.iter().copied().collect())
        .unwrap_or_default();
    let mut index = 0;
    while index < queue.len() {
        let entry = queue[index];
        index += 1;
        if !visited.insert(entry.pid) {
            continue;
        }
        out.push(entry);
        if let Some(kids) = children.get(&entry.pid) {
            for kid in kids {
                queue.push(kid);
            }
        }
    }
    out
}

fn terminal_activity_of(
    req: &TermInspectRequest,
    entries: Option<&[TermProcessEntry]>,
) -> TermActivityInfo {
    let unknown = TermActivityInfo {
        tab_id: req.tab_id,
        state: "unknown",
        binary: req.shell.clone(),
        cwd: req.cwd.clone(),
        processes: Vec::new(),
    };
    let Some(entries) = entries else {
        return unknown;
    };
    let Some(pid) = req.pid else {
        return unknown;
    };
    let Some(root) = entries.iter().find(|e| e.pid == pid) else {
        return unknown;
    };
    let mut processes: Vec<&TermProcessEntry> = terminal_descendants(entries, root.pid)
        .into_iter()
        .filter(|e| e.binary != "conhost" && e.binary != "OpenConsole")
        .collect();
    if root.binary != req.shell {
        processes.insert(0, root);
    }
    let foreground: Vec<&TermProcessEntry> = match root.foreground_group {
        Some(fg) => processes
            .iter()
            .copied()
            .filter(|e| e.pgid == Some(fg))
            .collect(),
        None => Vec::new(),
    };
    let active: Option<&TermProcessEntry> = foreground.last().copied().or_else(|| {
        if root.foreground_group.is_none() {
            processes.last().copied()
        } else {
            Some(root)
        }
    });
    TermActivityInfo {
        tab_id: req.tab_id,
        state: if processes.is_empty() {
            "idle"
        } else {
            "busy"
        },
        binary: active
            .map(|e| e.binary.clone())
            .unwrap_or_else(|| root.binary.clone()),
        cwd: req.cwd.clone(),
        processes: processes
            .iter()
            .map(|e| (e.pid, e.binary.clone()))
            .collect(),
    }
}

fn inspect_terminal_activity(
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

fn terminal_inspect_ids_valid(ids: &[String]) -> bool {
    ids.len() <= 512
        && ids
            .iter()
            .all(|id| !id.is_empty() && id.len() <= 128)
}
