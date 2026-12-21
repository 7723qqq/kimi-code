//! Desktop methods ported from renderer/components/terminal/TerminalPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn term_is_dark(&self) -> bool {
        match self.theme_scheme.as_str() {
            "dark" => true,
            "light" => false,
            _ => !read_system_light(),
        }
    }

    pub fn terminal_cwd(&self) -> String {
        if let Some(sel) = &self.selected {
            if let Some(row) = self.sessions.iter().find(|s| &s.id == sel) {
                if !row.workspace_root.is_empty() {
                    return row.workspace_root.clone();
                }
                if !row.cwd.is_empty() {
                    return row.cwd.clone();
                }
            }
        }
        workspace_root()
    }

    pub fn terminal_owner_key(&self) -> String {
        self.selected
            .clone()
            .unwrap_or_else(|| format!("cwd:{}", self.terminal_cwd()))
    }

    pub fn kill_terminal(&mut self) {
        self.term_live.store(false, Ordering::Relaxed);
        self.term_writer = None;
        if let Some(mut child) = self.term_child.take() {
            let _ = child.kill();
        }
        self.term_master = None;
        self.term_grid = None;
        self.term_owner = None;
        self.term_pid = None;
        self.term_dims = (0, 0);
        self.term_lines.clear();
        self.terminal_focused = false;
    }

    pub fn term_scroll_by(&mut self, delta: i32) {
        if let Some(grid) = self.term_grid.clone() {
            if let Ok(mut term) = grid.lock() {
                term.scroll_display(alacritty_terminal::grid::Scroll::Delta(delta));
                self.term_lines = snapshot_term_rows(&term, self.term_is_dark());
            }
        }
    }

    pub fn term_resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.clamp(1, 500);
        let rows = rows.clamp(1, 500);
        if (cols, rows) == self.term_dims {
            return;
        }
        if let Some(master) = &self.term_master {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        if let Some(grid) = &self.term_grid {
            if let Ok(mut term) = grid.lock() {
                term.resize(TermDims {
                    cols: cols as usize,
                    rows: rows as usize,
                });
            }
        }
        self.term_dims = (cols, rows);
        if let Ok(mut shared) = self.term_dims_shared.lock() {
            *shared = (cols, rows);
        }
        if let Some(grid) = self.term_grid.clone() {
            if let Ok(term) = grid.lock() {
                self.term_lines = snapshot_term_rows(&term, self.term_is_dark());
            }
        }
    }

    pub fn write_terminal(&self, bytes: &[u8]) {
        const MAX_INPUT_BYTES: usize = 1_000_000;
        let bytes = if bytes.len() > MAX_INPUT_BYTES {
            let mut end = MAX_INPUT_BYTES;
            while end < bytes.len() && (bytes[end] & 0xC0) == 0x80 {
                end += 1;
            }
            if end > MAX_INPUT_BYTES {
                end = MAX_INPUT_BYTES;
                while end > 0 && (bytes[end] & 0xC0) == 0x80 {
                    end -= 1;
                }
            }
            &bytes[..end]
        } else {
            bytes
        };
        if let Some(writer) = &self.term_writer {
            if let Ok(mut locked) = writer.lock() {
                let _ = locked.write_all(bytes);
                let _ = locked.flush();
            }
        }
    }

    pub fn active_term_owner(&self) -> String {
        format!("{}#{}", self.terminal_owner_key(), self.term_active_tab_id)
    }

    pub fn term_stash_active(&mut self) {
        if self.term_active_tab_id == 0 || !self.term_tabs.contains(&self.term_active_tab_id) {
            self.term_clear_fields();
            return;
        }
        self.term_live.store(false, Ordering::Relaxed);
        let snap = TermTabSnapshot {
            grid: self.term_grid.take(),
            writer: self.term_writer.take(),
            child: self.term_child.take(),
            live: std::mem::replace(&mut self.term_live, Arc::new(AtomicBool::new(false))),
            master: self.term_master.take(),
            dims_shared: self.term_dims_shared.clone(),
            dims: self.term_dims,
            lines: std::mem::take(&mut self.term_lines),
            exited: self.term_exited.clone(),
            owner: self.term_owner.clone().unwrap_or_default(),
            pid: self.term_pid,
        };
        self.term_tab_store.insert(self.term_active_tab_id, snap);
    }

    pub fn term_load_snapshot(&mut self, snap: TermTabSnapshot) {
        self.term_grid = snap.grid;
        self.term_writer = snap.writer;
        self.term_child = snap.child;
        self.term_live = snap.live;
        self.term_live.store(true, Ordering::Relaxed);
        self.term_master = snap.master;
        self.term_dims_shared = snap.dims_shared;
        self.term_dims = snap.dims;
        self.term_lines = snap.lines;
        self.term_exited = snap.exited;
        self.term_owner = Some(snap.owner);
        self.term_pid = snap.pid;
        if let Some(grid) = self.term_grid.clone() {
            if let Ok(term) = grid.lock() {
                self.term_lines = snapshot_term_rows(&term, self.term_is_dark());
            }
        }
    }

    pub fn term_clear_fields(&mut self) {
        self.term_live = Arc::new(AtomicBool::new(false));
        self.term_grid = None;
        self.term_writer = None;
        self.term_child = None;
        self.term_master = None;
        self.term_dims_shared = Arc::new(std::sync::Mutex::new((0, 0)));
        self.term_dims = (0, 0);
        self.term_lines = Vec::new();
        self.term_exited = None;
        self.term_owner = None;
        self.term_pid = None;
    }

    pub fn term_load_tab(&mut self, id: u64) {
        self.term_stash_active();
        self.term_active_tab_id = id;
        match self.term_tab_store.remove(&id) {
            Some(snap) => self.term_load_snapshot(snap),
            None => self.term_clear_fields(),
        }
    }

    pub fn term_new_tab(&mut self, cx: &mut Context<Self>) {
        const MAX_TERMINALS: usize = 32;
        let total = self.term_tabs.len()
            + self
                .term_buckets
                .values()
                .map(|(tabs, _, _)| tabs.len())
                .sum::<usize>();
        if total >= MAX_TERMINALS {
            self.status = "终端数量已达上限（32）".to_string();
            cx.notify();
            return;
        }
        let id = self.term_next_tab_id;
        self.term_next_tab_id += 1;
        self.term_tabs.push(id);
        self.term_load_tab(id);
        self.terminal_focused = true;
        cx.notify();
    }

    pub fn term_close_tab_now(&mut self, id: u64, cx: &mut Context<Self>) {
        let index = self.term_tabs.iter().position(|t| *t == id);
        let Some(index) = index else {
            cx.notify();
            return;
        };
        self.term_tabs.remove(index);
        self.term_tab_shells.remove(&id);
        self.term_tab_cwds.remove(&id);
        self.term_tab_pids.remove(&id);
        self.term_tab_ssh.remove(&id);
        if id == self.term_active_tab_id {
            self.kill_terminal();
            self.term_tab_store.remove(&id);
            if self.term_tabs.is_empty() {
                self.term_active_tab_id = 0;
                self.term_exited = None;
            } else {
                let next_id = self.term_tabs[index.min(self.term_tabs.len() - 1)];
                self.term_active_tab_id = next_id;
                match self.term_tab_store.remove(&next_id) {
                    Some(snap) => self.term_load_snapshot(snap),
                    None => self.term_clear_fields(),
                }
            }
        } else if let Some(mut snap) = self.term_tab_store.remove(&id) {
            if let Some(mut child) = snap.child.take() {
                let _ = child.kill();
            }
        }
        self.terminal_focused = !self.term_tabs.is_empty();
        cx.notify();
    }

    pub fn term_tab_exited(&self, id: u64) -> bool {
        (id == self.term_active_tab_id && self.term_exited.is_some())
            || self
                .term_tab_store
                .get(&id)
                .map(|s| s.exited.is_some())
                .unwrap_or(false)
    }

    pub fn term_shell_label_for(&self, id: u64) -> String {
        if let Some(label) = self.term_tab_shells.get(&id) {
            return label.clone();
        }
        shell_candidates()
            .first()
            .map(|s| {
                let base = s.rsplit(['\\', '/']).next().unwrap_or(s.as_str());
                base.strip_suffix(".exe").unwrap_or(base).to_string()
            })
            .unwrap_or_else(|| "pwsh".to_string())
    }

    pub fn term_inspect_requested(&self, ids: &[u64]) -> Vec<TermInspectRequest> {
        let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut out = Vec::new();
        for id in ids {
            if !seen.insert(*id) {
                continue;
            }
            let known = self.term_tabs.contains(id) && !self.term_tab_exited(*id);
            let pid = if *id == self.term_active_tab_id {
                self.term_pid.or_else(|| self.term_tab_pids.get(id).copied())
            } else {
                self.term_tab_pids.get(id).copied()
            };
            out.push(TermInspectRequest {
                tab_id: *id,
                shell: self.term_shell_label_for(*id),
                cwd: self
                    .term_tab_cwds
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| self.terminal_cwd()),
                pid,
                known,
            });
        }
        out
    }

    pub fn term_spawn_inspect(&mut self, ids: Vec<u64>) {
        let id_strings: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        if !terminal_inspect_ids_valid(&id_strings) {
            self.term_close_pending = None;
            return;
        }
        let requested = self.term_inspect_requested(&ids);
        self.term_inspect_inflight = true;
        self.term_activity_last = Some(std::time::Instant::now());
        let tx = self.term_tx.clone();
        std::thread::spawn(move || {
            let entries = if requested.iter().any(|r| r.known) {
                read_terminal_processes()
            } else {
                None
            };
            let results = inspect_terminal_activity(&requested, entries.as_deref());
            let _ = tx.send(BackendMsg::TerminalActivity(results));
        });
    }

    pub fn term_close_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.term_close_pending.is_some() {
            return;
        }
        if self.term_tab_exited(id) {
            self.term_close_confirm = None;
            self.term_close_tab_now(id, cx);
            return;
        }
        self.term_close_pending = Some(id);
        if !self.term_inspect_inflight {
            self.term_spawn_inspect(vec![id]);
        }
        cx.notify();
    }

    pub fn term_apply_activity(&mut self, results: Vec<TermActivityInfo>, cx: &mut Context<Self>) {
        for item in &results {
            if item.state != "unknown"
                && !item.binary.is_empty()
                && self.term_tabs.contains(&item.tab_id)
            {
                self.term_tab_shells.insert(item.tab_id, item.binary.clone());
            }
        }
        let Some(pending_id) = self.term_close_pending.take() else {
            return;
        };
        let Some(item) = results.iter().find(|r| r.tab_id == pending_id) else {
            return;
        };
        if item.state == "idle" || item.state == "exited" {
            self.term_close_confirm = None;
            self.term_close_tab_now(pending_id, cx);
            return;
        }
        let title = self.term_shell_label_for(pending_id);
        let processes = if item.state == "busy" {
            item.processes
                .iter()
                .map(|(pid, binary)| format!("{binary} (PID {pid})"))
                .collect::<Vec<String>>()
                .join(", ")
        } else {
            self.tr("terminal.closeUnknown").to_string()
        };
        let mut line = format!("{title}\n{processes}");
        if !item.cwd.is_empty() {
            line.push_str(&format!("\n{}", item.cwd));
        }
        let message = format!(
            "{}\n\n{}",
            self.tr("terminal.closeRunningMessage"),
            line
        );
        self.term_close_confirm = Some((pending_id, message));
        cx.notify();
    }

    pub fn term_maybe_poll_activity(&mut self) {
        if !self.panel_open || self.panel_page != PanelPage::Terminal {
            return;
        }
        if self.term_inspect_inflight || self.term_close_pending.is_some() {
            return;
        }
        let interval = if cfg!(windows) {
            Duration::from_millis(10_000)
        } else {
            Duration::from_millis(1_500)
        };
        if let Some(last) = self.term_activity_last {
            if last.elapsed() < interval {
                return;
            }
        }
        let ids: Vec<u64> = self
            .term_tabs
            .iter()
            .copied()
            .filter(|id| !self.term_tab_exited(*id))
            .collect();
        if !ids.is_empty() {
            self.term_spawn_inspect(ids);
        }
    }

    pub fn term_new_ssh_tab(&mut self, target: TermSshTarget, cx: &mut Context<Self>) {
        const MAX_TERMINALS: usize = 32;
        let total = self.term_tabs.len()
            + self
                .term_buckets
                .values()
                .map(|(tabs, _, _)| tabs.len())
                .sum::<usize>();
        if total >= MAX_TERMINALS {
            self.status = "终端数量已达上限（32）".to_string();
            cx.notify();
            return;
        }
        let id = self.term_next_tab_id;
        self.term_next_tab_id += 1;
        self.term_tab_ssh.insert(id, target);
        self.term_tabs.push(id);
        self.term_load_tab(id);
        self.terminal_focused = true;
        self.open_panel_page(PanelPage::Terminal, cx);
        cx.notify();
    }

    pub fn term_current_bucket_key(&self) -> String {
        self.selected
            .clone()
            .unwrap_or_else(|| "__draft__".to_string())
    }

    pub fn term_sync_bucket(&mut self) {
        let key = self.term_current_bucket_key();
        if key == self.term_bucket_key {
            return;
        }
        self.term_stash_active();
        let old_tabs = std::mem::take(&mut self.term_tabs);
        let old_active = self.term_active_tab_id;
        let adopt_draft = self.term_bucket_key.starts_with("__draft__")
            && !old_tabs.is_empty()
            && !self.term_buckets.contains_key(&key);
        if !old_tabs.is_empty() && !adopt_draft {
            self.term_bucket_clock += 1;
            let tick = self.term_bucket_clock;
            self.term_buckets.insert(
                self.term_bucket_key.clone(),
                (old_tabs.clone(), old_active, tick),
            );
        }
        self.term_bucket_key = key.clone();
        match self.term_buckets.remove(&key) {
            Some((tabs, active, _)) => {
                self.term_tabs = tabs;
                self.term_active_tab_id = active;
                match self.term_tab_store.remove(&active) {
                    Some(snap) => self.term_load_snapshot(snap),
                    None => self.term_clear_fields(),
                }
            }
            None => {
                if adopt_draft {
                    self.term_tabs = old_tabs;
                    self.term_active_tab_id = old_active;
                    match self.term_tab_store.remove(&old_active) {
                        Some(snap) => self.term_load_snapshot(snap),
                        None => self.term_clear_fields(),
                    }
                } else {
                    let id = self.term_next_tab_id;
                    self.term_next_tab_id += 1;
                    self.term_tabs = vec![id];
                    self.term_active_tab_id = id;
                    self.term_clear_fields();
                }
            }
        }
        const MAX_TERM_BUCKETS: usize = 10;
        while self.term_buckets.len() >= MAX_TERM_BUCKETS {
            let oldest = self
                .term_buckets
                .iter()
                .min_by_key(|(_, (_, _, tick))| *tick)
                .map(|(key, _)| key.clone());
            let Some(key) = oldest else { break };
            if key == self.term_bucket_key {
                break;
            }
            if let Some((tabs, _, _)) = self.term_buckets.remove(&key) {
                for tid in tabs {
                    self.term_tab_shells.remove(&tid);
                    self.term_tab_cwds.remove(&tid);
                    self.term_tab_pids.remove(&tid);
                    self.term_tab_ssh.remove(&tid);
                    if let Some(mut snap) = self.term_tab_store.remove(&tid) {
                        if let Some(mut child) = snap.child.take() {
                            let _ = child.kill();
                        }
                    }
                }
            }
        }
    }

    pub fn ensure_terminal(&mut self, cols: u16, rows: u16) {
        let cols = cols.clamp(1, 500);
        let rows = rows.clamp(1, 500);
        self.term_sync_bucket();
        if self.term_tabs.is_empty() || self.term_active_tab_id == 0 {
            return;
        }
        if self.term_exited.is_some() {
            return;
        }
        let owner = self.active_term_owner();
        if self.term_grid.is_some() && self.term_owner.as_deref() == Some(owner.as_str()) {
            self.term_resize(cols, rows);
            return;
        }
        self.kill_terminal();
        let pty_system = native_pty_system();
        let pair = match pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        }) {
            Ok(pair) => pair,
            Err(e) => {
                self.term_exited = Some(tr_fmt_named(self.locale(), "终端打开失败: {e}", &[("e", (e).to_string())]));
                self.status = tr_fmt_named(self.locale(), "终端打开失败: {e}", &[("e", (e).to_string())]);
                return;
            }
        };
        let home_dir = terminal_home_dir();
        let ssh_target = self.term_tab_ssh.get(&self.term_active_tab_id).cloned();
        let (cwd, reported_cwd): (String, String) = match &ssh_target {
            Some(ssh) => (
                home_dir.clone(),
                ssh.cwd
                    .clone()
                    .filter(|c| !c.is_empty())
                    .unwrap_or_else(|| "~".to_string()),
            ),
            None => {
                let local = self.terminal_cwd();
                let resolved = if std::path::Path::new(&local).is_dir() {
                    local
                } else {
                    home_dir.clone()
                };
                let reported = resolved.clone();
                (resolved, reported)
            }
        };
        let candidates: Vec<(String, Vec<String>)> = match &ssh_target {
            Some(ssh) => vec![(
                resolve_ssh_executable(),
                build_ssh_terminal_args(ssh, ssh.cwd.as_deref()),
            )],
            None => shell_candidates()
                .into_iter()
                .map(|shell| (shell, Vec::new()))
                .collect(),
        };
        let mut child: Option<Box<dyn portable_pty::Child + Send + Sync>> = None;
        let mut used_shell = String::new();
        let mut used_pid: Option<u32> = None;
        let mut last_err = String::new();
        for (shell, args) in candidates {
            let mut cmd = CommandBuilder::new(&shell);
            for arg in &args {
                cmd.arg(arg);
            }
            cmd.cwd(&cwd);
            cmd.env("TERM", "xterm-256color");
            cmd.env_remove("KIMI_CODE_REGION_MARKER");
            #[cfg(not(windows))]
            {
                if std::env::var_os("LANG").is_none() && std::env::var_os("LC_ALL").is_none() {
                    cmd.env(
                        "LANG",
                        if self.ui_locale.to_lowercase().starts_with("zh") {
                            "zh_CN.UTF-8"
                        } else {
                            "en_US.UTF-8"
                        },
                    );
                }
            }
            match pair.slave.spawn_command(cmd) {
                Ok(c) => {
                    used_pid = c.process_id();
                    used_shell = shell.clone();
                    child = Some(c);
                    break;
                }
                Err(e) => {
                    last_err = format!("{shell}: {e}");
                }
            }
        }
        let Some(mut child) = child else {
            self.status = tr_fmt_named(self.locale(), "终端启动失败: {last_err}", &[("last_err", (last_err).to_string())]);
            self.term_exited = Some(self.status.clone());
            return;
        };
        let mut reader = match pair.master.try_clone_reader() {
            Ok(r) => r,
            Err(e) => {
                let _ = child.kill();
                self.status = tr_fmt_named(self.locale(), "终端启动失败: {e}", &[("e", (e).to_string())]);
                self.term_exited = Some(self.status.clone());
                return;
            }
        };
        let writer = match pair.master.take_writer() {
            Ok(w) => w,
            Err(e) => {
                let _ = child.kill();
                self.status = tr_fmt_named(self.locale(), "终端启动失败: {e}", &[("e", (e).to_string())]);
                self.term_exited = Some(self.status.clone());
                return;
            }
        };
        let dims = TermDims {
            cols: cols as usize,
            rows: rows as usize,
        };
        if let Ok(mut shared) = self.term_dims_shared.lock() {
            *shared = (cols, rows);
        }
        let writer_arc: TermWriter = Arc::new(std::sync::Mutex::new(writer));
        let proxy = TermEventProxy {
            writer: writer_arc.clone(),
            dims: self.term_dims_shared.clone(),
        };
        let grid_arc: Arc<std::sync::Mutex<Term<TermEventProxy>>> =
            Arc::new(std::sync::Mutex::new(Term::new(
                TermConfig {
                    scrolling_history: 4000,
                    ..TermConfig::default()
                },
                &dims,
                proxy,
            )));
        let thread_grid = grid_arc.clone();
        let exit_owner = owner.clone();
        let tx = self.term_tx.clone();
        let killer = child.clone_killer();
        let live_flag = Arc::new(AtomicBool::new(true));
        let thread_live = live_flag.clone();
        let truncated_text = self.tr_text("[后台较早的输出已截断，以下为最新输出]");
        std::thread::spawn(move || {
            let mut child = child;
            let mut parser: AnsiProcessor = AnsiProcessor::new();
            let mut buf = [0u8; 8192];
            let mut bg_bytes: usize = 0;
            let mut bg_marked = false;
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let inject_marker = if thread_live.load(Ordering::Relaxed) {
                            bg_bytes = 0;
                            bg_marked = false;
                            false
                        } else {
                            bg_bytes += n;
                            if bg_bytes > 256 * 1024 && !bg_marked {
                                bg_marked = true;
                                true
                            } else {
                                false
                            }
                        };
                        match thread_grid.lock() {
                            Ok(mut term) => {
                                parser.advance(&mut *term, &buf[..n]);
                                if inject_marker {
                                    parser.advance(
                                        &mut *term,
                                        format!("\r\n{truncated_text}\r\n").as_bytes(),
                                    );
                                }
                            }
                            Err(poisoned) => {
                                let mut term = poisoned.into_inner();
                                parser.advance(&mut *term, &buf[..n]);
                                if inject_marker {
                                    parser.advance(
                                        &mut *term,
                                        format!("\r\n{truncated_text}\r\n").as_bytes(),
                                    );
                                }
                            }
                        }
                        let _ = tx.send(BackendMsg::TerminalDirty);
                    }
                    Err(_) => break,
                }
            }
            let exit_text = match child.wait() {
                Ok(status) => format!("[进程已退出，退出码 {}]", status.exit_code()),
                Err(_) => "[进程已退出]".to_string(),
            };
            let _ = tx.send(BackendMsg::TerminalExited(exit_owner.clone(), exit_text));
        });
        drop(pair.slave);
        self.term_master = Some(pair.master);
        self.term_writer = Some(writer_arc);
        self.term_child = Some(killer);
        self.term_live = live_flag;
        self.term_exited = None;
        self.term_grid = Some(grid_arc.clone());
        self.term_owner = Some(owner);
        if !used_shell.is_empty() {
            let label = used_shell
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(&used_shell)
                .strip_suffix(".exe")
                .unwrap_or(used_shell.rsplit(['\\', '/']).next().unwrap_or(&used_shell))
                .to_string();
            let active_id = self.term_active_tab_id;
            self.term_tab_shells.insert(active_id, label);
            self.term_tab_cwds.insert(active_id, reported_cwd);
            if let Some(pid) = used_pid {
                self.term_tab_pids.insert(active_id, pid);
            }
            self.term_pid = used_pid;
        }
        self.term_dims = (cols, rows);
        if let Ok(term) = grid_arc.lock() {
            self.term_lines = snapshot_term_rows(&term, self.term_is_dark());
        }
        if self.fixture_terminal && !self.fixture_echo_done {
            self.fixture_echo_done = true;
            if let Some(writer) = self.term_writer.clone() {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1000));
                    if let Ok(mut locked) = writer.lock() {
                        let _ = locked.write_all(b"echo gpui-terminal-ok\r");
                        let _ = locked.flush();
                    }
                });
            }
        }
    }

    pub fn terminal_bottom_open(&self) -> bool {
        self.panel_open && self.panel_page == PanelPage::Terminal && !self.panel_expanded
    }

    pub fn terminal_height_max(&self, vh: f32) -> f32 {
        (vh * 0.6).max(120.0)
    }

    pub fn clamp_terminal_height(&self, vh: f32, height: f32) -> f32 {
        height.clamp(120.0, self.terminal_height_max(vh))
    }

    pub fn panel_terminal_page(&self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let tfont = terminal_font_name();
        let tsize = terminal_font_size();
        let row_h = tsize * 1.1;
        let fallback_label = shell_candidates()
            .first()
            .map(|s| {
                s.rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(s.as_str())
                    .strip_suffix(".exe")
                    .unwrap_or(s.rsplit(['\\', '/']).next().unwrap_or(s.as_str()))
                    .to_string()
            })
            .unwrap_or_else(|| "pwsh".to_string());
        let mut col = div().flex().flex_col().w_full().h_full();
        {
            let mut tabs_row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .px(px(8.))
                .py(px(4.))
                .border_b(px(0.5))
                .border_color(th.line);
            for tid in self.term_tabs.clone() {
                let active = tid == self.term_active_tab_id;
                let exited = (active && self.term_exited.is_some())
                    || self.term_tab_store.get(&tid).map(|s| s.exited.is_some()).unwrap_or(false);
                let label = self
                    .term_tab_shells
                    .get(&tid)
                    .cloned()
                    .unwrap_or_else(|| fallback_label.clone());
                let cwd_tip = self
                    .term_tab_cwds
                    .get(&tid)
                    .cloned()
                    .unwrap_or_else(|| self.terminal_cwd());
                let cwd_tip = if cfg!(windows) {
                    cwd_tip.replace('/', "\\")
                } else {
                    cwd_tip
                };
                let tip_bg = th.text;
                let tip_fg = th.bg;
                let icon_color = if exited && !active {
                    th.faint
                } else if active {
                    th.text
                } else {
                    th.muted
                };
                tabs_row = tabs_row.child(
                    div()
                        .id(("terminal-tab-chip", tid as usize))
                        .tooltip(move |_, cx| {
                            cx.new(|_| TermCwdTip {
                                text: cwd_tip.clone(),
                                bg: tip_bg,
                                fg: tip_fg,
                            })
                            .into()
                        })
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .when(active, |d| d.bg(th.selected_soft))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(icon_color)
                                .child("❯_"),
                        )
                        .child(
                            div()
                                .max_w(px(160.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(if active { th.text } else { icon_color })
                                .child(label),
                        )
                        .child(
                            div()
                                .id(("terminal-tab-close", tid as usize))
                                .flex_none()
                                .px(px(2.))
                                .rounded(px(4.))
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .hover(|d| d.bg(th.hover).text_color(th.text))
                                .child("×")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        this.term_close_tab(tid, cx);
                                    }),
                                ),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if this.term_active_tab_id != tid {
                                    this.term_load_tab(tid);
                                }
                                this.terminal_focused = true;
                                cx.notify();
                            }),
                        ),
                );
            }
            tabs_row = tabs_row.child(
                div()
                    .id("terminal-tab-new")
                    .w(px(24.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .child("+")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.term_new_tab(cx);
                        }),
                    ),
            );
            tabs_row = tabs_row.child(div().flex_1());
            if self.term_exited.is_some() {
                tabs_row = tabs_row.child(
                    div()
                        .id("terminal-restart")
                        .w(px(24.))
                        .h(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .hover(|d| d.bg(th.hover).text_color(th.text))
                        .child("↩")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.kill_terminal();
                                this.term_exited = None;
                                this.terminal_focused = true;
                                cx.notify();
                            }),
                        ),
                );
            }
            tabs_row = tabs_row.child(
                div()
                    .id("terminal-collapse")
                    .w(px(24.))
                    .h(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover).text_color(th.text))
                    .child("⌄")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.panel_open = false;
                            this.terminal_focused = false;
                            cx.notify();
                        }),
                    ),
            );
            col = col.child(tabs_row);
        }
        if let Some((confirm_id, message)) = self.term_close_confirm.clone() {
            let title = self.tr("terminal.closeRunningTitle").to_string();
            let confirm_label = self.tr("terminal.closeRunningConfirm").to_string();
            let cancel_label = self.tr("common.cancel").to_string();
            col = col.child(
                div()
                    .mx(px(8.))
                    .mt(px(6.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .border(px(0.5))
                    .border_color(th.danger)
                    .bg(th.danger_soft)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(format!("{title}\n{message}")),
                    )
                    .child(
                        div()
                            .id("terminal-close-confirm")
                            .flex_none()
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child(confirm_label)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.term_close_confirm = None;
                                    this.term_close_tab_now(confirm_id, cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("terminal-close-cancel")
                            .flex_none()
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(cancel_label)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.term_close_confirm = None;
                                    cx.notify();
                                }),
                            ),
                    ),
            );
        }
        if self.term_tabs.is_empty() {
            col = col.child(
                div()
                    .id("terminal-empty")
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(th.faint)
                            .hover(|d| d.text_color(th.muted))
                            .child(self.tr_text("还没有终端，点击新建一个")),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.term_new_tab(cx);
                        }),
                    ),
            );
        } else if self.term_lines.is_empty() && self.term_grid.is_none() && self.term_exited.is_none() {
            col = col.child(
                div()
                    .h(px(row_h))
                    .flex_none()
                    .text_size(px(tsize))
                    .line_height(px(row_h))
                    .font_family(tfont.clone())
                    .text_color(th.muted)
                    .whitespace_nowrap()
                    .child(self.tr_text("终端启动中…")),
            );
        }
        if let Some(exit_text) = &self.term_exited {
            let is_exit_notice = exit_text.starts_with('[');
            let exit_display = match exit_text
                .strip_prefix("[进程已退出，退出码 ")
                .and_then(|rest| rest.strip_suffix(']'))
            {
                Some(code) => tr_fmt_named(
                    self.locale(),
                    "[进程已退出，退出码 {code}]",
                    &[("code", code.to_string())],
                ),
                None => self.tr_text(exit_text),
            };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(4.))
                    .py(px(2.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if is_exit_notice { th.muted } else { th.danger })
                            .child(exit_display),
                    ),
            );
        }
        for row in &self.term_lines {
            let mut r = div()
                .h(px(row_h))
                .flex()
                .flex_row()
                .items_center()
                .flex_none()
                .text_size(px(tsize))
                .line_height(px(row_h))
                .font_family(tfont.clone())
                .text_color(th.text);
            if row.runs.is_empty() {
                r = r.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(" "),
                );
            }
            for run in &row.runs {
                let (cur_bg, cur_fg) = (th.accent, th.bg);
                let fg_color = run.fg.map(|c| Hsla::from(rgb(c))).unwrap_or(th.text);
                let bg_color = run.bg.map(|c| Hsla::from(rgb(c)));
                let (fg_color, bg_color) = if run.inverse {
                    (
                        bg_color.unwrap_or(th.bg),
                        Some(fg_color),
                    )
                } else {
                    (fg_color, bg_color)
                };
                let fg_color = if run.dim {
                    let mut c = fg_color;
                    c.a *= 0.6;
                    c
                } else {
                    fg_color
                };
                let mut run_div = div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(if run.cursor { cur_fg } else { fg_color })
                    .child(run.text.clone());
                if run.cursor {
                    run_div = run_div.bg(cur_bg);
                } else if let Some(bg) = bg_color {
                    run_div = run_div.bg(bg);
                }
                if run.bold {
                    run_div = run_div.font_weight(FontWeight::BOLD);
                }
                r = r.child(run_div);
            }
            col = col.child(r);
        }
        div()
            .id("terminal-page")
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(th.bg)
            .px(px(12.))
            .py(px(10.))
            .overflow_hidden()
            .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _w, cx| {
                let lines = match ev.delta {
                    ScrollDelta::Lines(p) => p.y as i32,
                    ScrollDelta::Pixels(p) => (p.y / px(row_h)) as i32,
                };
                if lines != 0 {
                    this.term_scroll_by(lines);
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, window, cx| {
                    this.terminal_focused = true;
                    window.blur(cx);
                    cx.notify();
                }),
            )
            .child(col)
            .into_any_element()
    }
}
