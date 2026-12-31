//! Desktop methods ported from lib/slashCommands.rs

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

pub fn pieces(text: &str, ranges: &[(usize, usize)]) -> Vec<(String, bool)> {
    if ranges.is_empty() {
        return vec![(text.to_string(), false)];
    }
    let mut sorted = ranges.to_vec();
    sorted.sort_by_key(|(start, _)| *start);
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut pos = 0usize;
    for (s, e) in sorted {
        let s = s.min(chars.len());
        let e = e.min(chars.len());
        if s > pos {
            out.push((chars[pos..s].iter().collect(), false));
        }
        if e > s {
            out.push((chars[s..e].iter().collect(), true));
        }
        pos = pos.max(e);
    }
    if pos < chars.len() {
        out.push((chars[pos..].iter().collect(), false));
    }
    out
}

pub fn shift_ranges(ranges: &[(usize, usize)], offset: usize) -> Vec<(usize, usize)> {
    ranges
        .iter()
        .filter_map(|(s, e)| {
            let start = s.saturating_sub(offset);
            let end = e.saturating_sub(offset);
            (end > start).then_some((start, end))
        })
        .collect()
}

pub fn desc_text(desc: &str, is_skill_or_plugin: bool, t: &impl Fn(&str) -> String) -> String {
    if is_skill_or_plugin {
        desc.to_string()
    } else {
        t(desc)
    }
}

impl Desktop {

    pub fn slash_matches(&self, cx: &mut Context<Self>) -> Vec<String> {
        let value = self.input.read(cx).value().to_string();
        let token_start = value
            .rfind(|c: char| c.is_whitespace())
            .map(|i| i + value[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1))
            .unwrap_or(0);
        let token = &value[token_start..];
        let query = if token_start == 0 && token.starts_with('、') {
            format!("/{}", token['、'.len_utf8()..].to_lowercase())
        } else {
            token.to_lowercase()
        };
        let inline = token_start > 0;
        let mut out: Vec<String> = Vec::new();
        if !inline {
            for (cmd, _, _, _, _) in SLASH_DEFS {
                if query.len() > 1 && !cmd.starts_with(query.as_str()) {
                    continue;
                }
                out.push(cmd.to_string());
            }
        }
        let skill_query = token.trim_start_matches('/').trim_start_matches('、').to_lowercase();
        for (sname, _) in &self.composer_skills {
            if !skill_query.is_empty() && !sname.to_lowercase().starts_with(&skill_query) {
                continue;
            }
            out.push(format!("/{sname}"));
        }
        for (pid, pname, _) in if inline { &[][..] } else { &self.plugin_commands[..] } {
            let full = format!("/{pid}:{pname}");
            if query.len() > 1 && !full.to_lowercase().starts_with(query.as_str()) {
                continue;
            }
            out.push(full);
        }
        out
    }

    pub fn cycle_slash_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.slash_matches(cx).len();
        if count == 0 {
            return;
        }
        self.slash_selected = if down {
            (self.slash_selected + 1) % count
        } else if self.slash_selected == 0 {
            count - 1
        } else {
            self.slash_selected - 1
        };
    }

    pub fn slash_selected_text(&self, cx: &mut Context<Self>) -> Option<String> {
        self.slash_matches(cx).into_iter().nth(self.slash_selected)
    }

    pub fn gate_mode_start(&mut self, kind: ModeConfirm, cx: &mut Context<Self>) -> bool {
        if self.mode_confirm.is_some() {
            self.status = t(self.locale(), "slash.mode_confirm_pending").to_string();
            cx.notify();
            return true;
        }
        let triggered = match &kind {
            ModeConfirm::Goal(..) => matches!(self.perm_mode.as_str(), "manual" | "yolo"),
            _ => self.perm_mode == "manual",
        };
        if triggered {
            self.mode_confirm = Some(kind);
            self.status = t(self.locale(), "slash.mode_confirm_needed").to_string();
            cx.notify();
            true
        } else {
            false
        }
    }

    pub fn execute_slash(&mut self, raw: &str, cx: &mut Context<Self>) -> bool {
        let text = raw.trim();
        let (cmd_raw, rest) = match text.find(char::is_whitespace) {
            Some(i) => (&text[..i], text[i..].trim()),
            None => (text, ""),
        };
        let cmd: &str = match cmd_raw {
            "/reset" => "/clear",
            "/yes" => "/yolo",
            "/config" => "/settings",
            "/subagent-model" => "/secondary-model",
            "/thinking" => "/effort",
            "/providers" => "/provider",
            "/h" | "/?" => "/help",
            "/resume" => "/sessions",
            "/task" => "/tasks",
            "/experimental" => "/experiments",
            "/rename" => "/title",
            "/bug" => "/feedback",
            "/disconnect" => "/logout",
            "/rc" => "/remote-control",
            "/clipboard" => "/copy",
            other => other,
        };
        if cmd != "/logout" {
            self.logout_pending = false;
        }
        // noArgs validation against the command table (mode commands accept subcommands).
        let no_args = SLASH_DEFS.iter().find(|(n, _, _, _, _)| *n == cmd).map(|d| d.3).unwrap_or(false);
        let mode_cmd = matches!(
            cmd,
            "/plan" | "/spec" | "/swarm" | "/tower" | "/goal" | "/hello-world" | "/effort"
                | "/permission" | "/theme" | "/advisor"
        );
        if no_args && !rest.is_empty() && !mode_cmd {
            self.status = t(self.locale(), "composer.noArgCommand").replace("{cmd}", cmd);
            self.slash_keep_draft = true;
            cx.notify();
            return true;
        }
        let trust_exempt = matches!(
            cmd,
            "/help" | "/sessions" | "/status" | "/settings" | "/providers" | "/mcp" | "/logout"
                | "/theme"
        ) || (cmd == "/plugins" && rest.is_empty());
        if !trust_exempt && !self.gate_submit_for_trust(cx) {
            self.slash_keep_draft = true;
            return true;
        }
        let sid = self.selected.clone();
        match cmd {
            "/new" | "/clear" => {
                let _ = self.cmd_tx.send(UiCmd::NewSession(
                    self.swarm_on,
                    self.tower_on,
                    self.new_session_worktree_request(),
                ));
                true
            }
            "/sessions" => {
                self.search_open = true;
                cx.notify();
                true
            }
            "/status" => {
                self.open_context_panel(cx);
                true
            }
            "/cron" | "/tasks" | "/import-sessions" | "/feedback" => {
                self.open_context_panel(cx);
                true
            }
            "/mcp" => {
                self.open_settings_section("mcp", cx);
                true
            }
            "/plugins" => {
                let (sub, sub_rest) = match rest.find(char::is_whitespace) {
                    Some(i) => (rest[..i].to_lowercase(), rest[i..].trim().to_string()),
                    None => (rest.to_lowercase(), String::new()),
                };
                match sub.as_str() {
                    "reload" => {
                        self.settings_act(
                            "plugins",
                            "POST",
                            "/api/v1/plugins:reload".into(),
                            Some(json!({})),
                            cx,
                        );
                    }
                    "update" | "check" | "check-updates" => {
                        if !self.plugin_updates_busy {
                            self.plugin_updates_busy = true;
                            let _ = self.cmd_tx.send(UiCmd::PluginUpdatesCheck);
                        }
                        cx.notify();
                    }
                    "install" if !sub_rest.is_empty() => {
                        self.plugin_custom_install_pending = true;
                        self.settings_act(
                            "plugins",
                            "POST",
                            "/api/v1/plugins".into(),
                            Some(json!({ "source": sub_rest })),
                            cx,
                        );
                    }
                    "enable" | "disable" if !sub_rest.is_empty() => {
                        let verb = sub.as_str();
                        let target = sub_rest.split_whitespace().next().unwrap_or("").to_string();
                        self.plugin_slash_toggle_pending =
                            Some((target.clone(), verb == "enable"));
                        self.settings_act(
                            "plugins",
                            "POST",
                            format!("/api/v1/plugins/{}:{verb}", url_escape_segment(&target)),
                            Some(json!({})),
                            cx,
                        );
                    }
                    "marketplace" | "market" => {
                        self.plugin_market_source =
                            if sub_rest.is_empty() { None } else { Some(sub_rest) };
                        let _ = self
                            .cmd_tx
                            .send(UiCmd::PluginMarketFetch(self.plugin_market_source.clone()));
                        self.open_settings_section("plugins", cx);
                    }
                    _ => {
                        self.open_settings_section("plugins", cx);
                    }
                }
                true
            }
            "/skills" => {
                self.open_settings_section("skills", cx);
                true
            }
            "/remote-control" => {
                self.open_settings_section("remote", cx);
                true
            }
            "/provider" => {
                self.open_settings_section("providers", cx);
                true
            }
            "/superagent" => {
                self.open_settings_section("superagent", cx);
                true
            }
            "/settings" => {
                self.open_settings_section("general", cx);
                true
            }
            "/experiments" => {
                self.open_settings_section("lab", cx);
                true
            }
            "/secondary-model" => {
                self.open_settings_section("agent", cx);
                true
            }
            "/usage" => {
                self.open_settings_section("account", cx);
                true
            }
            "/login" => {
                self.open_settings_section("account", cx);
                self.start_login_flow(None, cx);
                true
            }
            "/logout" => {
                if !self.logout_pending {
                    self.logout_pending = true;
                    self.status = t(self.locale(), "slash.logout_confirm_prompt").to_string();
                    cx.notify();
                    return true;
                }
                self.logout_pending = false;
                self.logout_slash_pending = true;
                self.open_settings_section("account", cx);
                self.settings_act(
                    "account",
                    "POST",
                    "/api/v1/oauth/logout".into(),
                    Some(json!({})),
                    cx,
                );
                true
            }
            "/worktree" => {
                if !rest.is_empty() {
                    self.status = t(self.locale(), "commands.worktree.usage").to_string();
                    cx.notify();
                } else {
                    self.open_settings_section("worktrees", cx);
                }
                true
            }
            "/fork" => {
                if let Some(id) = sid.clone() {
                    let _ = self.cmd_tx.send(UiCmd::ForkSession(id));
                } else {
                    self.status = t(self.locale(), "status.select_session").to_string();
                    cx.notify();
                }
                true
            }
            "/stop" => {
                if let Some(id) = sid {
                    let pid = if self.last_prompt_session.as_deref() == Some(id.as_str()) {
                        self.last_prompt_id.clone()
                    } else {
                        None
                    };
                    let wt_setting_up = self
                        .sessions
                        .iter()
                        .find(|s| &s.id == &id)
                        .map(|s| s.wt_setting_up())
                        .unwrap_or(false);
                    if wt_setting_up {
                        let _ = self.cmd_tx.send(UiCmd::SessionWorktreeAction(
                            id,
                            "cancel".to_string(),
                            json!({}),
                        ));
                    } else if let Some(pid) = pid {
                        let _ = self.cmd_tx.send(UiCmd::AbortPrompt(id, pid));
                    } else if self.is_running {
                        let _ = self.cmd_tx.send(UiCmd::CancelSession(id));
                    }
                }
                true
            }
            "/title" => {
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify();
                    return true;
                };
                if rest.is_empty() {
                    let title = self
                        .sessions
                        .iter()
                        .find(|s| s.id == id)
                        .map(|s| s.title.clone())
                        .unwrap_or_default();
                    self.status = t(self.locale(), "commands.title.current").replace("{title}", &title);
                } else {
                    let _ = self.cmd_tx.send(UiCmd::ProfileTitle(id, rest.to_string(), true));
                }
                cx.notify();
                true
            }
            "/reload" => {
                if let Some(id) = sid {
                    let _ = self.cmd_tx.send(UiCmd::ReloadSession(id));
                } else {
                    self.status = t(self.locale(), "status.select_session").to_string();
                    cx.notify();
                }
                true
            }
            "/export" => {
                if let Some(id) = sid {
                    self.status = t(self.locale(), "commands.export.started").to_string();
                    cx.notify();
                    let _ = self.cmd_tx.send(UiCmd::ExportZip(id));
                } else {
                    self.status = t(self.locale(), "status.select_session").to_string();
                    cx.notify();
                }
                true
            }
            "/export-md" => {
                if let Some(id) = sid {
                    let _ = self.cmd_tx.send(UiCmd::ExportSession(id));
                } else {
                    self.status = t(self.locale(), "status.select_session").to_string();
                    cx.notify();
                }
                true
            }
            "/compact" => {
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify();
                    return true;
                };
                if self.is_running {
                    if self.pending_compact.is_some() {
                        self.status = t(self.locale(), "commands.compactQueue.alreadyQueued").to_string();
                    } else {
                        self.pending_compact = Some(PendingCompact {
                            instruction: rest.to_string(),
                            enqueued_at: std::time::Instant::now(),
                            retries: 0,
                            retry_at: None,
                        });
                        self.status = t(self.locale(), "slash.compact_queued").to_string();
                    }
                    cx.notify();
                } else {
                    self.occupied_backup = Some(OccupiedDraftBackup {
                        text: raw.to_string(),
                        attachments: Vec::new(),
                        skills: Vec::new(),
                        pills: Vec::new(),
                        opt_line: None,
                    });
                    let _ = self.cmd_tx.send(UiCmd::CompactSession(id, rest.to_string()));
                }
                true
            }
            "/undo" => {
                if self.is_running {
                    self.status = t(self.locale(), "commands.undo.cannotWhileStreaming").to_string();
                    cx.notify();
                    return true;
                }
                if self.undoable_openers().is_empty() {
                    self.status = t(self.locale(), "undo.nothing").to_string();
                    cx.notify();
                    return true;
                }
                self.undo_selector_open = true;
                self.undo_query = String::new();
                self.agent_prefill_pending
                    .push((self.undo_query_in.clone(), String::new()));
                self.undo_cursor = self.undoable_openers().len().saturating_sub(1);
                cx.notify();
                true
            }
            "/init" => {
                if let Some(id) = sid {
                    self.status = t(self.locale(), "commands.init.started").to_string();
                    let _ = self.cmd_tx.send(UiCmd::InitSession(id));
                    cx.notify();
                }
                true
            }
            "/plan" => {
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify();
                    return true;
                };
                match rest {
                    "clear" => {
                        let _ = self.cmd_tx.send(UiCmd::ClearPlan(id));
                    }
                    "on" => {
                        self.tower_on = false;
                        self.persist_modes();
                        let _ = self.cmd_tx.send(UiCmd::SetPlanMode(id, true));
                    }
                    "off" => {
                        let _ = self.cmd_tx.send(UiCmd::SetPlanMode(id, false));
                    }
                    "" => {
                        let on = self.current_plan_mode();
                        if !on {
                            self.tower_on = false;
                            self.persist_modes();
                        }
                        let _ = self.cmd_tx.send(UiCmd::SetPlanMode(id, !on));
                    }
                    other => {
                        self.status = t(self.locale(), "commands.plan.unknownSubcommand").replace("{subcmd}", other);
                        cx.notify();
                    }
                }
                true
            }
            "/permission" => {
                let cycle_next = match self.perm_mode.as_str() {
                    "manual" => "yolo",
                    "yolo" => "auto",
                    _ => "manual",
                }
                .to_string();
                if !rest.is_empty() && !["manual", "auto", "yolo"].contains(&rest) {
                    self.status =
                        t(self.locale(), "slash.permission_unknown").replace("{rest}", rest);
                    cx.notify();
                    return true;
                }
                let next = if ["manual", "auto", "yolo"].contains(&rest) {
                    rest.to_string()
                } else {
                    cycle_next
                };
                self.set_permission(&next);
                self.status = t(self.locale(), "commands.permission.updated").replace("{mode}", &next);
                true
            }
            "/yolo" => {
                let next = if self.perm_mode == "yolo" { "manual" } else { "yolo" };
                self.set_permission(next);
                self.status = t(self.locale(), "commands.permission.updated").replace("{mode}", next);
                true
            }
            "/auto" => {
                let next = if self.perm_mode == "auto" { "manual" } else { "auto" };
                self.set_permission(next);
                self.status = t(self.locale(), "commands.permission.updated").replace("{mode}", next);
                true
            }
            "/effort" => {
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify();
                    return true;
                };
                let row = self
                    .selected
                    .as_ref()
                    .and_then(|sid2| self.sessions.iter().find(|s| &s.id == sid2));
                let model_id = row.map(|r| r.model.clone()).unwrap_or_default();
                let efforts: Vec<String> = self
                    .models
                    .iter()
                    .find(|m| m.id == model_id)
                    .map(|m| m.efforts.clone())
                    .unwrap_or_default();
                let mut levels: Vec<String> = vec!["off".to_string()];
                if efforts.is_empty() {
                    levels.push("on".to_string());
                } else {
                    levels.extend(efforts.iter().cloned());
                }
                let current = row
                    .map(|r| {
                        if !r.thinking_enabled {
                            "off".to_string()
                        } else if !r.thinking_effort.is_empty() {
                            r.thinking_effort.clone()
                        } else {
                            "on".to_string()
                        }
                    })
                    .unwrap_or_else(|| "on".to_string());
                let next = if rest.is_empty() {
                    let idx = levels.iter().position(|l| *l == current).unwrap_or(usize::MAX);
                    if idx == usize::MAX {
                        if current == "on" {
                            levels.get(1).cloned().unwrap_or_else(|| levels[0].clone())
                        } else {
                            levels[0].clone()
                        }
                    } else {
                        levels[(idx + 1) % levels.len()].clone()
                    }
                } else if levels.iter().any(|l| l == rest) {
                    rest.to_string()
                } else {
                    self.status =
                        t(self.locale(), "commands.effort.unsupported").replace("{level}", rest).replace("{levels}", &levels.join(", "));
                    cx.notify();
                    return true;
                };
                let _ = self.cmd_tx.send(UiCmd::SetThinking(id, next.clone()));
                self.status = t(self.locale(), "commands.effort.updated").replace("{level}", &next);
                cx.notify();
                true
            }
            "/theme" => {
                let cycle_next = {
                    let order = ["system", "light", "dark"];
                    let idx = order.iter().position(|x| *x == self.theme_scheme).unwrap_or(0);
                    order[(idx + 1) % order.len()].to_string()
                };
                let next = match rest {
                    "light" => "light".to_string(),
                    "dark" => "dark".to_string(),
                    "system" => "system".to_string(),
                    "" => cycle_next,
                    _ => {
                        self.status =
                            t(self.locale(), "slash.theme_unknown").replace("{rest}", rest);
                        cx.notify();
                        return true;
                    }
                };
                self.status = t(self.locale(), "commands.theme.updated").replace("{theme}", &next);
                self.theme_scheme = next;
                self.save_ui_state();
                cx.notify();
                true
            }
            "/model" => {
                self.show_model_menu = true;
                cx.notify();
                true
            }
            "/copy" => {
                let mut parts: Vec<String> = Vec::new();
                for line in self.lines.iter().rev() {
                    if line.kind == 0 {
                        break;
                    }
                    if line.kind == 1 && !line.text.trim().is_empty() {
                        parts.push(line.text.clone());
                    }
                }
                if parts.is_empty() {
                    self.status = t(self.locale(), "commands.copy.empty").to_string();
                } else {
                    parts.reverse();
                    cx.write_to_clipboard(ClipboardItem::new_string(parts.join("\n\n")));
                    self.status = t(self.locale(), "commands.copy.done").to_string();
                }
                cx.notify();
                true
            }
            "/btw" => {
                if sid.is_none() {
                    self.status = t(self.locale(), "status.select_session").to_string();
                    self.slash_keep_draft = true;
                    cx.notify();
                    return true;
                }
                if rest.is_empty() {
                    if self.panel_open && self.panel_page == PanelPage::SideChat {
                        self.panel_open = false;
                    } else {
                        let side_key = self.panel_keyed_current_key(PanelPage::SideChat);
                        self.open_panel_keyed(PanelPage::SideChat, side_key, cx);
                        self.side_user_closed = None;
                    }
                    cx.notify();
                } else {
                    self.side_pending_text = Some(rest.to_string());
                    let side_key = self.panel_keyed_current_key(PanelPage::SideChat);
                    self.open_panel_keyed(PanelPage::SideChat, side_key, cx);
                    if self.side_agent.is_none() {
                        if let Some(id) = sid.clone() {
                            self.side_session = Some(id.clone());
                            self.side_opening_for = Some(id.clone());
                            let _ = self.cmd_tx.send(UiCmd::SideChatOpen(id));
                        } else {
                            let _ = self
                                .cmd_tx
                                .send(UiCmd::NewSession(
                                    self.swarm_on,
                                    self.tower_on,
                                    self.new_session_worktree_request(),
                                ));
                        }
                    } else if let (Some(s), Some(a)) =
                        (self.side_session.clone(), self.side_agent.clone())
                    {
                        if let Some(pending) = self.side_pending_text.take() {
                            self.dispatch_side_send(s, a, pending, cx);
                        }
                    }
                    cx.notify();
                }
                true
            }
            "/operation" | "/op" => {
                match rest {
                    "" | "list" => {
                        self.open_context_panel(cx);
                    }
                    "undo" => {
                        if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::OperationUndo(id));
                        }
                    }
                    "redo" => {
                        if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::OperationRedo(id));
                        }
                    }
                    _ if rest == "restore" || rest.starts_with("restore ") => {
                        let target = rest
                            .strip_prefix("restore")
                            .map(|x| x.trim().to_string())
                            .unwrap_or_default();
                        if target.is_empty() {
                            self.status = t(self.locale(), "slash.operation_restore_usage").to_string();
                            cx.notify();
                        } else if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::OperationRestore(id, target));
                        }
                    }
                    other => {
                        self.status = t(self.locale(), "slash.operation_unknown").replace("{other}", other);
                        cx.notify();
                    }
                }
                true
            }
            "/add-dir" => {
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify();
                    return true;
                };
                let ws_id = self
                    .sessions
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| s.workspace_id.clone())
                    .unwrap_or_default();
                if rest.is_empty() {
                    self.open_settings_section("workspaces", cx);
                    let _ = self.cmd_tx.send(UiCmd::FsBrowse(None));
                    return true;
                }
                if rest.eq_ignore_ascii_case("list") {
                    let dirs = self
                        .settings_data
                        .get("workspaces")
                        .and_then(|d| d.get("items"))
                        .and_then(Value::as_array)
                        .and_then(|arr| {
                            arr.iter()
                                .find(|w| w.get("id").and_then(Value::as_str) == Some(ws_id.as_str()))
                        })
                        .and_then(|w| w.get("additional_dirs"))
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                .collect::<Vec<_>>()
                                .join("、")
                        })
                        .unwrap_or_default();
                    self.status = if dirs.is_empty() {
                        t(self.locale(), "commands.addDir.listEmpty").to_string()
                    } else {
                        t(self.locale(), "slash.add_dir_list_with_dirs").replace("{dirs}", &dirs)
                    };
                    cx.notify();
                    return true;
                }
                if ws_id.is_empty() {
                    self.status = t(self.locale(), "slash.add_dir_no_workspace").to_string();
                    cx.notify();
                    return true;
                }
                let _ = self.cmd_tx.send(UiCmd::AddWorkspaceDir(ws_id, rest.to_string()));
                true
            }
            "/optimize" => {
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify();
                    return true;
                };
                let text = rest.to_string();
                if text.is_empty() {
                    self.status = t(self.locale(), "commands.optimize.empty").to_string();
                    cx.notify();
                    return true;
                }
                self.optimize_draft(id, text, cx);
                true
            }
            "/advisor" => {
                match rest {
                    "off" | "disable" => {
                        self.settings_act(
                            "config",
                            "POST",
                            "/api/v1/config".into(),
                            Some(json!({ "advisor": { "enabled": false } })),
                            cx,
                        );
                    }
                    "on" | "enable" => {
                        let model = self
                            .settings_data
                            .get("config")
                            .and_then(|c| c.get("advisor"))
                            .and_then(|a| a.get("model"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_string())
                            .or_else(|| {
                                self.selected.as_ref().and_then(|sid2| {
                                    self.sessions
                                        .iter()
                                        .find(|s| &s.id == sid2)
                                        .map(|s| s.model.clone())
                                })
                            });
                        match model {
                            Some(m) if !m.is_empty() => {
                                self.settings_act(
                                    "config",
                                    "POST",
                                    "/api/v1/config".into(),
                                    Some(json!({ "advisor": { "enabled": true, "model": m } })),
                                    cx,
                                );
                            }
                            _ => {
                                self.open_settings_section("agent", cx);
                                self.status = t(self.locale(), "commands.advisor.chooseModel").to_string();
                            }
                        }
                    }
                    "status" => {
                        let advisor = self
                            .settings_data
                            .get("config")
                            .and_then(|c| c.get("advisor"))
                            .cloned()
                            .unwrap_or(Value::Null);
                        let enabled = advisor.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                        if enabled {
                            let model_id = advisor
                                .get("model")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let model = if model_id.is_empty() {
                                t(self.locale(), "commands.advisor.none")
                            } else {
                                self.models
                                    .iter()
                                    .find(|m| m.id == model_id)
                                    .map(|m| m.label.as_str())
                                    .unwrap_or(model_id)
                            };
                            let effort = advisor
                                .get("effort")
                                .and_then(Value::as_str)
                                .unwrap_or("off");
                            self.status =
                                t(self.locale(), "commands.advisor.statusOn").replace("{model}", model).replace("{effort}", effort);
                        } else {
                            self.status = t(self.locale(), "commands.advisor.statusOff").to_string();
                        }
                        cx.notify();
                    }
                    "" => {
                        self.open_settings_section("agent", cx);
                    }
                    other => {
                        if self.models.iter().any(|m| m.id == other) {
                            self.open_settings_section("agent", cx);
                            self.status = t(self.locale(), "slash.advisor_opened_confirm").replace("{other}", other);
                        } else {
                            self.status = t(self.locale(), "commands.advisor.unknownModel").replace("{model}", other);
                            cx.notify();
                        }
                    }
                }
                true
            }
            "/spec" => {
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify();
                    return true;
                };
                match rest {
                    "status" => {
                        self.open_context_panel(cx);
                    }
                    "resume" => {
                        let _ = self.cmd_tx.send(UiCmd::SpecResume(id));
                    }
                    "on" => {
                        let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                            id.clone(),
                            json!({ "spec_mode": true }),
                        ));
                        self.spec_on = true;
                        self.tower_on = false;
                        self.swarm_on = false;
                        self.hello_on = false;
                        if let Some(row) = self.sessions.iter_mut().find(|s| s.id == id) {
                            row.plan_mode = false;
                        }
                        self.status = t(self.locale(), "commands.spec.enabled").to_string();
                        cx.notify();
                    }
                    "off" => {
                        let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                            id,
                            json!({ "spec_mode": false }),
                        ));
                        self.spec_on = false;
                        self.status = t(self.locale(), "commands.spec.disabled").to_string();
                        cx.notify();
                    }
                    "" => {
                        let on = self.spec_on;
                        let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                            id.clone(),
                            json!({ "spec_mode": !on }),
                        ));
                        self.spec_on = !on;
                        if !on {
                            self.tower_on = false;
                            self.swarm_on = false;
                            self.hello_on = false;
                            if let Some(row) = self.sessions.iter_mut().find(|s| s.id == id) {
                                row.plan_mode = false;
                            }
                        }
                        self.status = if on { t(self.locale(), "commands.spec.disabled").to_string() } else { t(self.locale(), "commands.spec.enabled").to_string() };
                        cx.notify();
                    }
                    other => {
                        self.status = t(self.locale(), "commands.spec.unknownSubcommand").replace("{subcmd}", other);
                        cx.notify();
                    }
                }
                true
            }
            "/swarm" => {
                match rest {
                    "" => {
                        let next = !self.swarm_on;
                        if next
                            && self.gate_mode_start(ModeConfirm::Swarm(String::new()), cx)
                        {
                            return true;
                        }
                        self.swarm_on = next;
                        if next {
                            self.tower_on = false;
                            self.spec_on = false;
                            self.hello_on = false;
                        }
                        self.persist_modes();
                        cx.notify();
                    }
                    "on" => {
                        if !self.swarm_on
                            && self.gate_mode_start(ModeConfirm::Swarm(String::new()), cx)
                        {
                            return true;
                        }
                        self.swarm_on = true;
                        self.tower_on = false;
                        self.spec_on = false;
                        self.hello_on = false;
                        self.persist_modes();
                        cx.notify();
                    }
                    "off" => {
                        self.swarm_on = false;
                        self.persist_modes();
                        cx.notify();
                    }
                    task => {
                        if self.gate_mode_start(ModeConfirm::Swarm(task.to_string()), cx) {
                            return true;
                        }
                        self.swarm_on = true;
                        self.tower_on = false;
                        self.spec_on = false;
                        self.hello_on = false;
                        self.persist_modes();
                        self.send_task_text(task.to_string(), cx);
                    }
                }
                true
            }
            "/tower" => {
                match rest {
                    "" | "on" => {
                        self.tower_on = true;
                        self.swarm_on = false;
                        self.spec_on = false;
                        self.hello_on = false;
                        if let Some(sid_ref) = &sid {
                            if let Some(row) =
                                self.sessions.iter_mut().find(|s| &s.id == sid_ref)
                            {
                                row.plan_mode = false;
                            }
                        }
                        self.persist_modes();
                        cx.notify();
                    }
                    "off" => {
                        self.tower_on = false;
                        self.persist_modes();
                        cx.notify();
                    }
                    "status" => {
                        self.tower_status_pending = true;
                        if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::FetchTower(id));
                        }
                        cx.notify();
                    }
                    "teardown" => {
                        self.send_task_text(
                            "Tear down the tower: call TowerTeardown and report what it did. It refuses to destroy dirty worktrees unless forced.".to_string(),
                            cx,
                        );
                    }
                    base => {
                        self.tower_on = true;
                        self.swarm_on = false;
                        self.spec_on = false;
                        self.hello_on = false;
                        if let Some(id) = sid {
                            if let Some(row) =
                                self.sessions.iter_mut().find(|s| s.id == id)
                            {
                                row.plan_mode = false;
                            }
                            let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                                id,
                                json!({ "tower_mode": true, "tower_base": base, "swarm_mode": false, "plan_mode": false }),
                            ));
                        }
                        self.status = t(self.locale(), "slash.tower_enabled_base").replace("{base}", base);
                        cx.notify();
                    }
                }
                true
            }
            "/hello-world" => {
                let lower_rest = rest.to_lowercase();
                match lower_rest.as_str() {
                    "status" => {
                        self.open_context_panel(cx);
                    }
                    "next" => self.send_hello_stage("next", cx),
                    _ if lower_rest == "stage"
                        || lower_rest == "phase"
                        || lower_rest.starts_with("stage ")
                        || lower_rest.starts_with("phase ") =>
                    {
                        let stage = rest[5..].trim();
                        self.send_hello_stage(if stage.is_empty() { "next" } else { stage }, cx)
                    }
                    _ if lower_rest == "waive"
                        || lower_rest == "skip"
                        || lower_rest.starts_with("waive ")
                        || lower_rest.starts_with("skip ") =>
                    {
                        let item = rest[5..].trim().to_string();
                        if item.is_empty() {
                            self.status = t(self.locale(), "commands.helloWorld.usage").to_string();
                            cx.notify();
                        } else if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::HelloWorldWaive(id, item));
                        }
                    }
                    "on" => {
                        if !self.hello_on
                            && self.gate_mode_start(ModeConfirm::Hello(String::new()), cx)
                        {
                            return true;
                        }
                        self.hello_on = true;
                        self.tower_on = false;
                        self.swarm_on = false;
                        self.spec_on = false;
                        if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                                id,
                                json!({ "hello_world_mode": true }),
                            ));
                        }
                        self.status = t(self.locale(), "commands.helloWorld.enabled").to_string();
                        cx.notify();
                    }
                    "off" => {
                        self.hello_on = false;
                        if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                                id,
                                json!({ "hello_world_mode": false }),
                            ));
                        }
                        self.status = t(self.locale(), "commands.helloWorld.disabled").to_string();
                        cx.notify();
                    }
                    "" => {
                        let next = !self.hello_on;
                        if next
                            && self.gate_mode_start(ModeConfirm::Hello(String::new()), cx)
                        {
                            return true;
                        }
                        self.hello_on = next;
                        if next {
                            self.tower_on = false;
                            self.swarm_on = false;
                            self.spec_on = false;
                        }
                        if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                                id,
                                json!({ "hello_world_mode": next }),
                            ));
                        }
                        self.status = if next {
                            t(self.locale(), "commands.helloWorld.enabled").to_string()
                        } else {
                            t(self.locale(), "commands.helloWorld.disabled").to_string()
                        };
                        cx.notify();
                    }
                    _ => {
                        let task = rest.to_string();
                        if self.gate_mode_start(ModeConfirm::Hello(task.clone()), cx) {
                            return true;
                        }
                        self.hello_on = true;
                        self.tower_on = false;
                        self.swarm_on = false;
                        self.spec_on = false;
                        if let Some(id) = sid.clone() {
                            let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                                id,
                                json!({ "hello_world_mode": { "enabled": true, "trigger": "task", "task": task } }),
                            ));
                        }
                        self.send_task_text(task, cx);
                    }
                }
                true
            }
            "/goal" => {
                if rest.is_empty() {
                    self.goal_armed = !self.goal_armed;
                    self.status = if self.goal_armed {
                        t(self.locale(), "slash.goal_armed_on").to_string()
                    } else {
                        t(self.locale(), "slash.goal_armed_off").to_string()
                    };
                    cx.notify();
                    return true;
                }
                let Some(id) = sid.clone() else { self.status = t(self.locale(), "status.select_session").to_string(); cx.notify(); return true; };
                let (goal_objective_part, goal_criterion): (String, Option<String>) =
                    match rest.find(" --done ") {
                        Some(idx) => {
                            let crit = rest[idx + " --done ".len()..].trim().to_string();
                            (
                                rest[..idx].trim().to_string(),
                                if crit.is_empty() { None } else { Some(crit) },
                            )
                        }
                        None => (rest.to_string(), None),
                    };
                let lower_rest = rest.to_lowercase();
                match lower_rest.as_str() {
                    "status" => {
                        match &self.goal_text {
                            Some(g) => {
                                self.status = match &self.goal_status {
                                    Some(st) => t(self.locale(), "commands.goal.statusSummary").replace("{status}", st).replace("{objective}", g),
                                    None => t(self.locale(), "slash.goal_current").replace("{g}", g),
                                };
                            }
                            None => {
                                self.status = t(self.locale(), "commands.goal.noActiveGoal").to_string();
                            }
                        }
                        cx.notify();
                    }
                    "pause" => {
                        let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                            id,
                            json!({ "goal_control": "pause" }),
                        ));
                    }
                    "resume" => {
                        let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                            id,
                            json!({ "goal_control": "resume" }),
                        ));
                    }
                    "cancel" => {
                        let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                            id,
                            json!({ "goal_control": "cancel" }),
                        ));
                    }
                    _ if lower_rest == "replace" || lower_rest.starts_with("replace ") => {
                        let objective = goal_objective_part[7..].trim();
                        if objective.is_empty() {
                            self.status = t(self.locale(), "commands.goal.replaceUsage").to_string();
                            cx.notify();
                        } else {
                            let _ = self.cmd_tx.send(UiCmd::SetAgentConfig(
                                id,
                                json!({ "goal_control": "edit", "goal_objective": objective }),
                            ));
                        }
                    }
                    _ if lower_rest == "next" || lower_rest.starts_with("next ") => {
                        let arg = goal_objective_part[4..].trim();
                        if arg.is_empty() {
                            self.status = t(self.locale(), "commands.goal.nextUsage").to_string();
                            cx.notify();
                        } else if arg.eq_ignore_ascii_case("manage") {
                            self.open_context_panel(cx);
                        } else {
                            let starts_now = (self.goal_status.is_none()
                                || self.goal_status.as_deref() == Some("complete"))
                                && !self.is_running
                                && self.queued_prompts.is_empty()
                                && !self.has_local_queue_for_selected();
                            if starts_now {
                                // TS queueNext: request promotion once the
                                // append lands when no goal is active.
                                self.goal_promotion_requested = true;
                            }
                            let _ = self.cmd_tx.send(UiCmd::GoalQueueAdd(
                                id,
                                arg.to_string(),
                                goal_criterion.clone(),
                            ));
                            self.status = if starts_now {
                                t(self.locale(), "commands.goal.nextStartingNow").replace("{objective}", arg)
                            } else {
                                t(self.locale(), "commands.goal.nextQueued").replace("{objective}", arg)
                            };
                            cx.notify();
                        }
                    }
                    _task => {
                        let task = goal_objective_part.clone();
                        if task.is_empty() {
                            self.status = t(self.locale(), "slash.goal_empty_objective").to_string();
                            cx.notify();
                            return true;
                        }
                        if self.gate_mode_start(
                            ModeConfirm::Goal(task.clone(), goal_criterion.clone()),
                            cx,
                        ) {
                            return true;
                        }
                        let verdict = self.chat_gate_verdict();
                        if verdict != "ok" {
                            self.gate_dialog = Some(verdict);
                            self.slash_keep_draft = true;
                            cx.notify();
                            return true;
                        }
                        let task = expand_inline_pills(&task, &self.pending_inline_pills);
                        self.pending_inline_pills.clear();
                        let attachments = std::mem::take(&mut self.pending_attachments);
                        let skills = std::mem::take(&mut self.pending_skills);
                        let _ = self.cmd_tx.send(UiCmd::GoalAndPrompt(
                            id,
                            task,
                            attachments,
                            skills,
                            self.swarm_on,
                            self.tower_on,
                            goal_criterion.clone(),
                        ));
                        self.is_running = true;
                    }
                }
                true
            }
            "/workflow" => {
                let trimmed = rest.trim();
                if trimmed.is_empty() {
                    self.status = [
                        t(self.locale(), "commands.workflow.usage"),
                        t(self.locale(), "commands.workflow.usageList"),
                        t(self.locale(), "commands.workflow.usageRun"),
                        t(self.locale(), "commands.workflow.usageStatus"),
                        t(self.locale(), "commands.workflow.usageCancel"),
                        "",
                        t(self.locale(), "commands.workflow.usageExample"),
                        t(self.locale(), "commands.workflow.usageExampleCommand"),
                    ]
                    .join("\n");
                    cx.notify();
                    return true;
                }
                let lower = trimmed.to_lowercase();
                let has_word = |word: &str| -> bool {
                    trimmed.len() > word.len()
                        && trimmed.is_char_boundary(word.len())
                        && trimmed[..word.len()].eq_ignore_ascii_case(word)
                        && trimmed.as_bytes()[word.len()] == b' '
                };
                if lower == "list" {
                    self.send_task_text(
                        t(self.locale(), "commands.workflow.listHint").to_string(),
                        cx,
                    );
                } else if has_word("status") {
                    let run_id = trimmed["status".len()..].trim();
                    if run_id.is_empty() {
                        self.status = t(self.locale(), "commands.workflow.statusUsage").to_string();
                        cx.notify();
                    } else {
                        self.send_task_text(
                            t(self.locale(), "commands.workflow.statusHint").replace("{runId}", run_id),
                            cx,
                        );
                    }
                } else if has_word("cancel") {
                    let run_id = trimmed["cancel".len()..].trim();
                    if run_id.is_empty() {
                        self.status = t(self.locale(), "commands.workflow.cancelUsage").to_string();
                        cx.notify();
                    } else {
                        self.send_task_text(
                            t(self.locale(), "commands.workflow.cancelHint").replace("{runId}", run_id),
                            cx,
                        );
                    }
                } else {
                    let (name, args) = match trimmed.find(' ') {
                        Some(i) => (&trimmed[..i], trimmed[i..].trim()),
                        None => (trimmed, ""),
                    };
                    let mut prompt =
                        t(self.locale(), "commands.workflow.runHint").replace("{name}", name);
                    if !args.is_empty() {
                        prompt.push(' ');
                        prompt.push_str(args);
                    }
                    self.send_task_text(prompt, cx);
                }
                true
            }
            "/version" => {
                self.meta_show_version = true;
                let _ = self.cmd_tx.send(UiCmd::FetchMeta);
                true
            }
            "/help" => {
                self.help_open = true;
                self.slash_open = false;
                self.help_reset_pending = true;
                cx.notify();
                true
            }
            _ => {
                // Plugin commands: /{pluginId}:{name} [args]
                let plugin_body = cmd.trim_start_matches('/');
                if let Some((pid, pname)) = plugin_body.split_once(':') {
                    if self
                        .plugin_commands
                        .iter()
                        .any(|(p, n, _)| p == pid && n == pname)
                    {
                        if let Some(id) = sid {
                            let _ = self.cmd_tx.send(UiCmd::ActivatePluginCommand(
                                id,
                                pid.to_string(),
                                pname.to_string(),
                                if rest.is_empty() {
                                    None
                                } else {
                                    Some(rest.to_string())
                                },
                            ));
                        }
                        return true;
                    }
                }
                // Skill activation: /skill:<name> [args] or bare /<name> matching a session skill.
                let skill_name = cmd
                    .trim_start_matches("/skill:")
                    .trim_start_matches('/');
                if let Some((sname, spath)) = self
                    .composer_skills
                    .iter()
                    .find(|(n, _)| n == skill_name)
                    .cloned()
                {
                    let skill_args = if rest.is_empty() {
                        None
                    } else {
                        Some(rest.to_string())
                    };
                    if let Some(id) = sid {
                        let opt_text = format!(
                            "/{}{}",
                            sname,
                            skill_args
                                .as_deref()
                                .map(|a| format!(" {a}"))
                                .unwrap_or_default()
                        );
                        let opt_ix = self.lines.len();
                        self.lines.push(TurnLine {
                            kind: 0,
                            text: opt_text.clone(),
                            err: false,
                            id: "local".into(),
                            created_at: String::new(),
                            item_status: String::new(),
                            tool_name: String::new(),
                            tool_summary: String::new(),
                            tool_chip: String::new(),
                            tool_status: String::new(),
                            tool_input_text: String::new(),
                            tool_input_json: String::new(),
                            tool_output: String::new(),
                            reasoning_ms: None,
                            system_kind: String::new(),
                            system_text: String::new(),
                            origin_kind: "skill".into(),
                            media_ids: Vec::new(),
                            file_attachments: Vec::new(),
                            turn_number: 0,
                            is_compaction_error: false,
                            trigger: String::new(),
                            turn_id: String::new(),
                            origin_text: String::new(),
                            steer_phase: None,
                        });
                        self.occupied_backup = Some(OccupiedDraftBackup {
                            text: raw.to_string(),
                            attachments: Vec::new(),
                            skills: Vec::new(),
                            pills: Vec::new(),
                            opt_line: Some((opt_ix, opt_text)),
                        });
                        let _ = self.cmd_tx.send(UiCmd::ActivateSkill(
                            id, sname, spath, skill_args,
                        ));
                    } else {
                        let _ = self.cmd_tx.send(UiCmd::NewSessionWithSkill(
                            sname,
                            spath,
                            skill_args,
                            self.swarm_on,
                            self.tower_on,
                            self.new_session_worktree_request(),
                        ));
                    }
                    return true;
                }
                if cmd.starts_with("/skill:") {
                    self.status = t(self.locale(), "slash.skill_not_found").replace("{skill_name}", skill_name);
                    self.slash_keep_draft = true;
                    cx.notify();
                    return true;
                }
                false
            }
        }
    }

    pub fn send_hello_stage(&mut self, stage: &str, _cx: &mut Context<Self>) {
        if let Some(id) = self.selected.clone() {
            let _ = self.cmd_tx.send(UiCmd::HelloWorldStage(id, stage.to_string()));
        }
    }
    pub fn composer_slash_menu_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu_shadow = vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.08),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(-6.0),
            inset: false,
        }];
        let mut slash_menu: Option<AnyElement> = None;
        if self.slash_open {
            let raw_value = self.input.read(cx).value().to_string();
            let tok_start = raw_value
                .rfind(|c: char| c.is_whitespace())
                .map(|i| i + raw_value[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1))
                .unwrap_or(0);
            let token = &raw_value[tok_start..];
            let inline_slash = tok_start > 0;
            let query = if tok_start == 0 && token.starts_with('、') {
                format!("/{}", token['、'.len_utf8()..].to_lowercase())
            } else {
                token.to_lowercase()
            };
            let mut menu = div()
                .id("slash-menu")
                .w(px(300.))
                .max_w(relative(0.92))
                .rounded(px(10.))
                .bg(th.bg)
                .border(px(1.))
                .border_color(th.line)
                .shadow(menu_shadow.clone())
                .flex()
                .flex_col()
                .py(px(4.));
            let mut any = false;
            let mut mix2 = 0usize;
            for (cmd, desc, accepts_input, _no_args, arg_hint) in SLASH_DEFS {
                if inline_slash || (query.len() > 1 && !cmd.starts_with(query.as_str())) {
                    continue;
                }
                if mix2 == 0 {
                    menu = menu.child(
                        crate::packages::app_components::src::composer::ComposerMenuSectionLabel::composer_menu_section_label_el(
                            t(self.locale(), "composer.slash_group"),
                            false,
                            th,
                        ),
                    );
                }
                any = true;
                let cmd_owned = cmd.to_string();
                let accepts = *accepts_input;
                let arg_hint_text = arg_hint.map(|key| t(self.locale(), key).to_string());
                menu = menu.child(
                    div()
                        .id(("slash-item", mix2))
                        .min_h(px(32.))
                        .px(px(12.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .when(mix2 == self.slash_selected, |d| d.bg(th.accent_soft))
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(*cmd),
                        )
                        .when(arg_hint_text.is_some(), |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(th.faint)
                                    .child(arg_hint_text.clone().unwrap_or_default()),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(t(self.locale(), desc)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.slash_open = false;
                                if accepts {
                                    this.input_refill_pending = Some(format!("{cmd_owned} "));
                                } else if this.execute_slash(&cmd_owned, cx) {
                                    this.clear_input_pending = true;
                                    this.has_input_text = false;
                                }
                                cx.notify();
                            }),
                        ),
                );
                mix2 += 1;
            }
            let skills_start = mix2;
            let skill_query = query.trim_start_matches('/').to_string();
            for (sname, spath) in self.composer_skills.clone() {
                if !skill_query.is_empty()
                    && !sname.to_lowercase().starts_with(&skill_query.to_lowercase())
                {
                    continue;
                }
                if mix2 == skills_start {
                    menu = menu.child(
                        div()
                            .px(px(12.))
                            .pt(px(6.))
                            .pb(px(2.))
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(t(self.locale(), "composer.skills_group")),
                    );
                }
                any = true;
                let sname_owned = sname.clone();
                let spath_owned = spath.clone();
                menu = menu.child(
                    div()
                        .id(("slash-skill", mix2))
                        .min_h(px(32.))
                        .px(px(12.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .when(mix2 == self.slash_selected, |d| d.bg(th.accent_soft))
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(th.accent)
                                .child(format!("/{sname_owned}")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(spath_owned.clone()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.slash_open = false;
                                let cur = this.input.read(cx).value().to_string();
                                let needle = format!("/{sname_owned}");
                                let mut click_args = String::new();
                                for (cand, _) in cur.match_indices(&needle) {
                                    if cand == 0
                                        || cur[..cand].ends_with(|c: char| c.is_whitespace())
                                    {
                                        click_args =
                                            cur[cand + needle.len()..].trim().to_string();
                                    }
                                }
                                this.pending_skills.push((
                                    sname_owned.clone(),
                                    spath_owned.clone(),
                                    click_args,
                                ));
                                this.clear_input_pending = true;
                                this.has_input_text = false;
                                cx.notify();
                            }),
                        ),
                );
                mix2 += 1;
            }
            for (pid, pname, pdesc) in self.plugin_commands.clone() {
                if inline_slash {
                    continue;
                }
                let full = format!("/{pid}:{pname}");
                if query.len() > 1 && !full.to_lowercase().starts_with(query.as_str()) {
                    continue;
                }
                any = true;
                let full_owned = full.clone();
                menu = menu.child(
                    div()
                        .id(("slash-plugin", mix2))
                        .min_h(px(32.))
                        .px(px(12.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .when(mix2 == self.slash_selected, |d| d.bg(th.accent_soft))
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(th.accent)
                                .child(full_owned.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(pdesc),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.slash_open = false;
                                this.input_refill_pending = Some(format!("{full_owned} "));
                                cx.notify();
                            }),
                        ),
                );
                mix2 += 1;
            }
            if !any {
                menu = menu.child(
                    div()
                        .px(px(12.))
                        .py(px(6.))
                        .text_size(px(12.))
                        .text_color(th.faint)
                        .child(t(self.locale(), "composer.no_commands")),
                );
            } else {
                menu = menu.child(
                    crate::packages::app_components::src::composer::ComposerMenuHints::composer_menu_hints_el(
                        self.locale(),
                        th,
                    ),
                );
            }
            slash_menu = Some(menu.into_any_element());
        }
        slash_menu
    }

}
