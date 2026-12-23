//! Desktop methods ported from renderer/lib/keymap.rs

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

    pub fn matched_shortcut_action(
        &self,
        key: &str,
        control: bool,
        shift: bool,
        alt: bool,
        platform: bool,
    ) -> Option<String> {
        let defaults = shortcut_defaults();
        let obj = defaults.as_object()?;
        let override_entries: Vec<(String, String)> = self
            .shortcut_overrides
            .iter()
            .filter_map(|(k, b)| b.clone().map(|x| (k.clone(), x)))
            .collect();
        for (id, v) in obj {
            let effective: Option<String> = match self.shortcut_overrides.get(id) {
                Some(Some(b)) => Some(b.clone()),
                Some(None) => None,
                None => {
                    let def = v
                        .get("binding")
                        .and_then(|b| b.as_str())
                        .map(|x| x.to_string());
                    match def {
                        Some(d) => {
                            let norm = normalize_binding(&d);
                            let suppressed = override_entries
                                .iter()
                                .any(|(oid, ob)| oid != id && normalize_binding(ob) == norm);
                            if suppressed {
                                None
                            } else {
                                Some(d)
                            }
                        }
                        None => None,
                    }
                }
            };
            if let Some(binding) = effective {
                if binding_matches(&binding, key, control, shift, alt, platform) {
                    return Some(id.clone());
                }
            }
        }
        None
    }

    pub fn handle_shortcut(
        &mut self,
        key: &str,
        control: bool,
        shift: bool,
        alt: bool,
        platform: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(action) = self.matched_shortcut_action(key, control, shift, alt, platform) else {
            return false;
        };
        if self.search_open
            && !matches!(action.as_str(), "searchSessions" | "closeSessionView")
        {
            return false;
        }
        if matches!(action.as_str(), "composer.send" | "composer.newline") {
            return false;
        }
        if self.terminal_focused
            && self.panel_open
            && self.panel_page == PanelPage::Terminal
            && !matches!(
                action.as_str(),
                "toggleTerminal" | "toggleRightPanel" | "nextPanelTab" | "previousPanelTab"
            )
        {
            return false;
        }
        match action.as_str() {
            "summonApp" => {
                self.status = self.tr("status.summon_unavailable").into();
            }
            "newSession" => {
                let _ = self
                    .cmd_tx
                    .send(UiCmd::NewSession(
                        self.swarm_on,
                        self.tower_on,
                        self.new_session_worktree_request(),
                    ));
            }
            "closeSessionView" => {
                if self.panel_open
                    && matches!(
                        self.panel_page,
                        PanelPage::Files
                            | PanelPage::Terminal
                            | PanelPage::Browser
                            | PanelPage::Changes
                            | PanelPage::File
                            | PanelPage::TurnDiff
                    )
                {
                    self.panel_open = false;
                } else if self.selected.is_some() {
                    let _ = self.cmd_tx.send(UiCmd::NewSession(
                        self.swarm_on,
                        self.tower_on,
                        self.new_session_worktree_request(),
                    ));
                } else if let Some(handle) = &self.root_window {
                    let handle = *handle;
                    let _ = handle.update(cx, |_, window, _cx| {
                        window.minimize_window();
                    });
                }
            }
            "searchSessions" => {
                self.search_open = true;
            }
            "archiveSession" => {
                if let Some(id) = self.selected.clone() {
                    self.archive_session(id, cx);
                }
            }
            "toggleSideChat" => {
                if self.panel_open && self.panel_page == PanelPage::SideChat {
                    self.panel_open = false;
                } else {
                    self.open_panel_page(PanelPage::SideChat, cx);
                }
            }
            "toggleSidebar" => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
            }
            "toggleRightPanel" => {
                if self.panel_open {
                    self.panel_open = false;
                    self.panel_expanded = false;
                } else {
                    self.panel_open = true;
                }
            }
            "openFolder" => {
                self.open_panel_page(PanelPage::Settings, cx);
                self.settings_section = "workspaces".to_string();
                self.settings_error = None;
                let _ = self.cmd_tx.send(UiCmd::FsBrowse(None));
                cx.notify();
            }
            "openInDefaultApp" => {
                if let (Some(sid), Some(app)) = (self.selected.clone(), self.open_apps.first().cloned()) {
                    let path = self
                        .sessions
                        .iter()
                        .find(|r| r.id == sid)
                        .map(|r| {
                            if !r.cwd.is_empty() {
                                r.cwd.clone()
                            } else {
                                r.workspace_root.clone()
                            }
                        })
                        .unwrap_or_default();
                    let _ = self.cmd_tx.send(UiCmd::OpenInApp(sid, app, path));
                } else {
                    self.status = self.tr("status.select_session").into();
                }
            }
            "openSettings" => {
                if self.panel_open && self.panel_page == PanelPage::Settings {
                    self.panel_open = false;
                } else {
                    self.open_panel_page(PanelPage::Settings, cx);
                    self.settings_section = "general".to_string();
                    self.settings_error = None;
                }
                cx.notify();
            }
            "toggleTerminal" => {
                if self.panel_open && self.panel_page == PanelPage::Terminal {
                    self.panel_open = false;
                } else {
                    self.open_panel_page(PanelPage::Terminal, cx);
                }
            }
            "openDiffTab" => {
                self.open_panel_page(PanelPage::Changes, cx);
            }
            "toggleFilesPanel" => {
                if self.panel_open && self.panel_page == PanelPage::Files {
                    self.panel_open = false;
                } else {
                    self.open_panel_page(PanelPage::Files, cx);
                }
            }
            "nextPanelTab" | "previousPanelTab" if self.panel_open => {
                self.panel_reconcile_page();
                self.cycle_panel_tab(action == "nextPanelTab", cx);
            }
            "sidebarTabOpen" => {
                if self.sidebar_tabs_enabled() {
                    self.side_tab = SideTab::Running;
                }
            }
            "sidebarTabDone" => {
                if self.sidebar_tabs_enabled() {
                    self.side_tab = SideTab::Done;
                }
            }
            "sidebarTabWorkspaces" => {
                if self.sidebar_tabs_enabled() {
                    self.side_tab = SideTab::Projects;
                }
            }
            "selectPrevSibling" | "selectNextSibling" => {
                let forward = action == "selectNextSibling";
                let ws_key_of = |s: &SessionRow| -> String {
                    if s.workspace_root.is_empty() {
                        s.cwd.clone()
                    } else {
                        s.workspace_root.clone()
                    }
                };
                if self.side_tab == SideTab::Projects {
                    let mut groups: Vec<(String, Vec<&SessionRow>)> = Vec::new();
                    for s in &self.sessions {
                        let key = ws_key_of(s);
                        let norm = normalize_ws_key(&key);
                        match groups.iter_mut().find(|(k, _)| normalize_ws_key(k) == norm) {
                            Some((_, rows)) => rows.push(s),
                            None => groups.push((key, vec![s])),
                        }
                    }
                    for (_, grows) in &mut groups {
                        grows.sort_by(|a, b| {
                            parse_iso_secs(&b.updated_at).cmp(&parse_iso_secs(&a.updated_at))
                        });
                    }
                    groups.sort_by(|a, b| {
                        let ma = a.1.first().map(|r| parse_iso_secs(&r.updated_at)).unwrap_or(None);
                        let mb = b.1.first().map(|r| parse_iso_secs(&r.updated_at)).unwrap_or(None);
                        mb.cmp(&ma)
                    });
                    let keys: Vec<String> = groups.into_iter().map(|(k, _)| k).collect();
                    if !keys.is_empty() {
                        let cur_key = self
                            .selected
                            .as_ref()
                            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
                            .map(|s| ws_key_of(s))
                            .unwrap_or_default();
                        let cur_norm = normalize_ws_key(&cur_key);
                        let idx = keys.iter().position(|k| normalize_ws_key(k) == cur_norm);
                        let next_idx = match idx {
                            None => {
                                if forward {
                                    0
                                } else {
                                    keys.len() - 1
                                }
                            }
                            Some(i) if forward => (i + 1) % keys.len(),
                            Some(i) => (i + keys.len() - 1) % keys.len(),
                        };
                        let key = keys[next_idx].clone();
                        let _ = self.cmd_tx.send(UiCmd::NewSessionIn(
                            key.clone(),
                            self.swarm_on,
                            self.tower_on,
                            self.new_session_worktree_request_for(&key),
                        ));
                    }
                } else {
                    let mut ordered: Vec<String> = Vec::new();
                    if self.side_tab == SideTab::Running {
                        for s in &self.sessions {
                            if !s.archived && self.pinned.contains(&s.id) {
                                ordered.push(s.id.clone());
                            }
                        }
                    }
                    let base: Vec<&SessionRow> = self
                        .sessions
                        .iter()
                        .filter(|s| match self.side_tab {
                            SideTab::Running => !s.archived && !self.pinned.contains(&s.id),
                            SideTab::Done => s.archived,
                            SideTab::Projects => true,
                        })
                        .collect();
                    if self.list_mode_flat {
                        let mut flat = base;
                        flat.sort_by(|a, b| {
                            parse_iso_secs(&b.updated_at).cmp(&parse_iso_secs(&a.updated_at))
                        });
                        ordered.extend(flat.iter().map(|s| s.id.clone()));
                    } else {
                        let mut groups: Vec<(String, Vec<&SessionRow>)> = Vec::new();
                        for s in &base {
                            let key = ws_key_of(s);
                            let norm = normalize_ws_key(&key);
                            match groups.iter_mut().find(|(k, _)| normalize_ws_key(k) == norm) {
                                Some((_, rows)) => rows.push(*s),
                                None => groups.push((key, vec![*s])),
                            }
                        }
                        for (_, grows) in &mut groups {
                            grows.sort_by(|a, b| {
                                parse_iso_secs(&b.updated_at).cmp(&parse_iso_secs(&a.updated_at))
                            });
                        }
                        groups.sort_by(|a, b| {
                            let ma = a.1.first().map(|r| parse_iso_secs(&r.updated_at)).unwrap_or(None);
                            let mb = b.1.first().map(|r| parse_iso_secs(&r.updated_at)).unwrap_or(None);
                            mb.cmp(&ma)
                        });
                        for (_, rows) in &groups {
                            ordered.extend(rows.iter().map(|s| s.id.clone()));
                        }
                    }
                    if !ordered.is_empty() {
                        let cur = self.selected.clone().unwrap_or_default();
                        let idx = ordered.iter().position(|x| x == &cur);
                        let next_idx = match idx {
                            None => {
                                if forward {
                                    0
                                } else {
                                    ordered.len() - 1
                                }
                            }
                            Some(i) if forward => (i + 1) % ordered.len(),
                            Some(i) => (i + ordered.len() - 1) % ordered.len(),
                        };
                        if let Some(id) = ordered.get(next_idx).cloned() {
                            self.open_session(id, cx);
                        }
                    }
                }
            }
            "captureScreenshot" => {
                self.screenshot_active = true;
                self.status = self.tr("status.screenshot").into();
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub fn menu_accel_label(&self, id: &str, default: &str) -> String {
        match self.shortcut_overrides.get(id) {
            Some(Some(b)) => display_binding(b),
            Some(None) => String::new(),
            None => display_binding(default),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedBinding {
    pub r#mod: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

pub const MODIFIER_TOKENS: &[&str] = &["mod", "ctrl", "alt", "shift"];

pub fn key_aliases() -> &'static [(&'static str, &'static str)] {
    &[
        (" ", "space"),
        ("spacebar", "space"),
        ("space", "space"),
        ("+", "plus"),
        ("plus", "plus"),
        ("enter", "enter"),
        ("escape", "escape"),
        ("esc", "escape"),
        ("tab", "tab"),
        ("backspace", "backspace"),
        ("delete", "delete"),
        ("insert", "insert"),
        ("home", "home"),
        ("end", "end"),
        ("pageup", "pageup"),
        ("pagedown", "pagedown"),
        ("arrowup", "arrowup"),
        ("arrowdown", "arrowdown"),
        ("arrowleft", "arrowleft"),
        ("arrowright", "arrowright"),
    ]
}

pub fn code_punct(code: &str) -> Option<&'static str> {
    Some(match code {
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Minus" => "-",
        "Equal" => "=",
        "Backquote" => "`",
        "NumpadAdd" => "plus",
        _ => return None,
    })
}

/// `normalizeEventKey`: null for bare modifiers, aliases lowercased, single
/// characters and f1-f12 kept, everything else rejected.
pub fn normalize_event_key(key: &str) -> Option<String> {
    if matches!(key, "Meta" | "Control" | "Shift" | "Alt") {
        return None;
    }
    let lowered = key.to_lowercase();
    if let Some((_, alias)) = key_aliases().iter().find(|(token, _)| *token == lowered) {
        return Some((*alias).to_string());
    }
    if key.chars().count() == 1 {
        return Some(lowered);
    }
    if let Some(rest) = lowered.strip_prefix('f') {
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(n) = rest.parse::<u32>() {
                if (1..=12).contains(&n) && !rest.starts_with('0') {
                    return Some(lowered);
                }
            }
        }
    }
    None
}

/// `keyNameFromCode`: letters, digits, punctuation, then the key aliases.
pub fn key_name_from_code(code: &str) -> Option<String> {
    let bytes = code.as_bytes();
    if bytes.len() == 4 && code.starts_with("Key") && bytes[3].is_ascii_uppercase() {
        return Some((bytes[3] as char).to_lowercase().to_string());
    }
    if let Some(digit) = code.strip_prefix("Digit").or_else(|| code.strip_prefix("Numpad")) {
        if digit.len() == 1 && digit.bytes().all(|b| b.is_ascii_digit()) {
            return Some(digit.to_string());
        }
    }
    if let Some(punct) = code_punct(code) {
        return Some(punct.to_string());
    }
    normalize_event_key(code)
}

/// `parseBinding`: modifier flags plus exactly one key, or null.
pub fn parse_binding(binding: &str) -> Option<ParsedBinding> {
    let tokens: Vec<&str> = binding.split('+').filter(|token| !token.is_empty()).collect();
    if tokens.is_empty() {
        return None;
    }
    let mut parsed = ParsedBinding::default();
    for token in tokens {
        match token {
            "mod" => { if parsed.r#mod { return None; } parsed.r#mod = true; }
            "ctrl" => { if parsed.ctrl { return None; } parsed.ctrl = true; }
            "alt" => { if parsed.alt { return None; } parsed.alt = true; }
            "shift" => { if parsed.shift { return None; } parsed.shift = true; }
            _ => {
                if !parsed.key.is_empty() {
                    return None;
                }
                parsed.key = normalize_event_key(token)?;
            }
        }
    }
    if parsed.key.is_empty() { None } else { Some(parsed) }
}

/// `serializeBinding`: modifiers in ctrl, alt, shift, mod order.
pub fn serialize_binding(parsed: &ParsedBinding) -> String {
    let mut tokens: Vec<&str> = Vec::new();
    if parsed.ctrl { tokens.push("ctrl"); }
    if parsed.alt { tokens.push("alt"); }
    if parsed.shift { tokens.push("shift"); }
    if parsed.r#mod { tokens.push("mod"); }
    tokens.push(&parsed.key);
    tokens.join("+")
}

#[cfg(test)]
mod binding_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_and_serializes_bindings() {
        let parsed = parse_binding("shift+mod+e").unwrap();
        assert!(parsed.shift && parsed.r#mod && !parsed.ctrl && !parsed.alt);
        assert_eq!(parsed.key, "e");
        assert_eq!(serialize_binding(&parsed), "shift+mod+e");
        assert_eq!(parse_binding("ctrl+alt+shift+mod+f12").unwrap().key, "f12");
        assert_eq!(parse_binding("ctrl+c").unwrap().key, "c");
        assert!(parse_binding("").is_none());
        assert!(parse_binding("+++").is_none());
        assert!(parse_binding("mod+mod+a").is_none());
        assert!(parse_binding("a+b").is_none());
        assert!(parse_binding("mod+").is_none());
    }

    #[core::prelude::v1::test]
    fn normalizes_event_keys_and_codes() {
        assert_eq!(normalize_event_key("Escape"), Some("escape".to_string()));
        assert_eq!(normalize_event_key("Esc"), Some("escape".to_string()));
        assert_eq!(normalize_event_key(" "), Some("space".to_string()));
        assert_eq!(normalize_event_key("A"), Some("a".to_string()));
        assert_eq!(normalize_event_key("F5"), Some("f5".to_string()));
        assert_eq!(normalize_event_key("F13"), None);
        assert_eq!(normalize_event_key("Meta"), None);
        assert_eq!(normalize_event_key("ArrowDown"), Some("arrowdown".to_string()));
        assert_eq!(key_name_from_code("KeyQ"), Some("q".to_string()));
        assert_eq!(key_name_from_code("Digit7"), Some("7".to_string()));
        assert_eq!(key_name_from_code("NumpadAdd"), Some("plus".to_string()));
        assert_eq!(key_name_from_code("BracketLeft"), Some("[".to_string()));
        assert_eq!(key_name_from_code("Enter"), Some("enter".to_string()));
    }
}
