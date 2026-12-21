//! Port of `apps/desktop/src/main/terminal/processes.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn sh_quote_terminal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn terminal_binary_name(value: &str) -> String {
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

pub fn parse_unix_terminal_processes(output: &str) -> Vec<TermProcessEntry> {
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

pub fn parse_windows_terminal_processes(output: &str) -> Vec<TermProcessEntry> {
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

pub fn run_capture_with_timeout(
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

pub fn terminal_descendants<'a>(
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

pub fn terminal_activity_of(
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
