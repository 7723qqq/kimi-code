//! Desktop methods ported from renderer/lib/keymap.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutScope {
    Global,
    Composer,
    Conversation,
}

impl ShortcutScope {
    pub fn as_str(self) -> &'static str {
        match self {
            ShortcutScope::Global => "global",
            ShortcutScope::Composer => "composer",
            ShortcutScope::Conversation => "conversation",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutAction {
    pub id: &'static str,
    pub scope: ShortcutScope,
    pub labelKey: &'static str,
    pub descKey: &'static str,
    pub defaultBinding: Option<&'static str>,
    pub extraBindings: &'static [&'static str],
    pub requiresSession: bool,
}

pub fn shortcut_actions(is_apple: bool) -> Vec<ShortcutAction> {
    vec![
        ShortcutAction { id: "summonApp", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.summonApp.label", descKey: "shortcuts.actions.summonApp.desc", defaultBinding: Some("shift+mod+space"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "captureScreenshot", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.captureScreenshot.label", descKey: "shortcuts.actions.captureScreenshot.desc", defaultBinding: Some("shift+mod+s"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "newSession", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.newSession.label", descKey: "shortcuts.actions.newSession.desc", defaultBinding: Some("mod+n"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "closeSessionView", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.closeSessionView.label", descKey: "shortcuts.actions.closeSessionView.desc", defaultBinding: Some("mod+w"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "searchSessions", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.searchSessions.label", descKey: "shortcuts.actions.searchSessions.desc", defaultBinding: Some("mod+k"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "archiveSession", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.archiveSession.label", descKey: "shortcuts.actions.archiveSession.desc", defaultBinding: Some("alt+mod+a"), extraBindings: &[], requiresSession: true },
        ShortcutAction { id: "toggleSideChat", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.toggleSideChat.label", descKey: "shortcuts.actions.toggleSideChat.desc", defaultBinding: Some("alt+mod+b"), extraBindings: &[], requiresSession: true },
        ShortcutAction { id: "toggleSidebar", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.toggleSidebar.label", descKey: "shortcuts.actions.toggleSidebar.desc", defaultBinding: Some("mod+b"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "toggleRightPanel", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.toggleRightPanel.label", descKey: "shortcuts.actions.toggleRightPanel.desc", defaultBinding: Some("shift+mod+b"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "openFolder", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.openFolder.label", descKey: "shortcuts.actions.openFolder.desc", defaultBinding: Some("mod+o"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "openInDefaultApp", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.openInDefaultApp.label", descKey: "shortcuts.actions.openInDefaultApp.desc", defaultBinding: Some("alt+mod+o"), extraBindings: &[], requiresSession: true },
        ShortcutAction { id: "openSettings", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.openSettings.label", descKey: "shortcuts.actions.openSettings.desc", defaultBinding: Some("mod+,"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "toggleTerminal", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.toggleTerminal.label", descKey: "shortcuts.actions.toggleTerminal.desc", defaultBinding: Some("ctrl+`"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "nextPanelTab", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.nextPanelTab.label", descKey: "shortcuts.actions.nextPanelTab.desc", defaultBinding: Some("ctrl+tab"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "previousPanelTab", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.previousPanelTab.label", descKey: "shortcuts.actions.previousPanelTab.desc", defaultBinding: Some("ctrl+shift+tab"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "openDiffTab", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.openDiffTab.label", descKey: "shortcuts.actions.openDiffTab.desc", defaultBinding: Some("ctrl+shift+g"), extraBindings: &[], requiresSession: true },
        ShortcutAction { id: "toggleFilesPanel", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.toggleFilesPanel.label", descKey: "shortcuts.actions.toggleFilesPanel.desc", defaultBinding: Some("shift+mod+e"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "sidebarTabOpen", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.sidebarTabOpen.label", descKey: "shortcuts.actions.sidebarTabOpen.desc", defaultBinding: Some("shift+mod+o"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "sidebarTabDone", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.sidebarTabDone.label", descKey: "shortcuts.actions.sidebarTabDone.desc", defaultBinding: Some("shift+mod+d"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "sidebarTabWorkspaces", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.sidebarTabWorkspaces.label", descKey: "shortcuts.actions.sidebarTabWorkspaces.desc", defaultBinding: Some("shift+mod+w"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "selectPrevSibling", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.selectPrevSibling.label", descKey: "shortcuts.actions.selectPrevSibling.desc", defaultBinding: Some("shift+mod+["), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "selectNextSibling", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.selectNextSibling.label", descKey: "shortcuts.actions.selectNextSibling.desc", defaultBinding: Some("shift+mod+]"), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "navigateBack", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.navigateBack.label", descKey: "shortcuts.actions.navigateBack.desc", defaultBinding: Some(if is_apple { "mod+[" } else { "alt+arrowleft" }), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "navigateForward", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.navigateForward.label", descKey: "shortcuts.actions.navigateForward.desc", defaultBinding: Some(if is_apple { "mod+]" } else { "alt+arrowright" }), extraBindings: &[], requiresSession: false },
        ShortcutAction { id: "toggleDebugContext", scope: ShortcutScope::Global, labelKey: "shortcuts.actions.toggleDebugContext.label", descKey: "shortcuts.actions.toggleDebugContext.desc", defaultBinding: Some("shift+mod+m"), extraBindings: &[], requiresSession: true },
        ShortcutAction { id: "composer.send", scope: ShortcutScope::Composer, labelKey: "shortcuts.actions.send.label", descKey: "shortcuts.actions.send.desc", defaultBinding: Some("enter"), extraBindings: &["mod+enter", "ctrl+enter"], requiresSession: false },
        ShortcutAction { id: "composer.newline", scope: ShortcutScope::Composer, labelKey: "shortcuts.actions.newline.label", descKey: "shortcuts.actions.newline.desc", defaultBinding: Some("shift+enter"), extraBindings: &[], requiresSession: false },
    ]
}

pub fn shortcut_action_by_id(id: &str, is_apple: bool) -> Option<ShortcutAction> {
    shortcut_actions(is_apple).into_iter().find(|action| action.id == id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutKeyEvent<'a> {
    pub key: &'a str,
    pub code: Option<&'a str>,
    pub meta_key: bool,
    pub ctrl_key: bool,
    pub alt_key: bool,
    pub shift_key: bool,
    pub alt_graph: bool,
}

fn key_name_from_event(e: &ShortcutKeyEvent<'_>) -> Option<String> {
    if let Some(code) = e.code {
        if !code.is_empty() {
            if let Some(from_code) = key_name_from_code(code) {
                return Some(from_code);
            }
        }
    }
    normalize_event_key(e.key)
}

pub fn match_binding(e: &ShortcutKeyEvent<'_>, binding: &str, is_apple: bool) -> bool {
    if e.alt_graph {
        return false;
    }
    let Some(parsed) = parse_binding(binding) else {
        return false;
    };
    let code_key = e
        .code
        .filter(|code| !code.is_empty())
        .and_then(key_name_from_code);
    let key = code_key.clone().or_else(|| normalize_event_key(e.key));
    let Some(key) = key else {
        return false;
    };
    if key != parsed.key {
        return false;
    }
    if is_apple
        && parsed.alt
        && !parsed.r#mod
        && !parsed.ctrl
        && e.alt_key
        && !e.meta_key
        && !e.ctrl_key
    {
        if let Some(ref ck) = code_key {
            if normalize_event_key(e.key).as_deref() != Some(ck.as_str()) {
                return false;
            }
        }
    }
    let need_meta = if is_apple { parsed.r#mod } else { false };
    let need_ctrl = if is_apple { parsed.ctrl } else { parsed.r#mod || parsed.ctrl };
    e.meta_key == need_meta
        && e.ctrl_key == need_ctrl
        && e.alt_key == parsed.alt
        && e.shift_key == parsed.shift
}

pub fn binding_from_event(e: &ShortcutKeyEvent<'_>, is_apple: bool) -> Option<String> {
    let key = key_name_from_event(e)?;
    Some(serialize_binding(&ParsedBinding {
        r#mod: if is_apple { e.meta_key } else { e.ctrl_key },
        ctrl: if is_apple { e.ctrl_key } else { false },
        alt: e.alt_key,
        shift: e.shift_key,
        key,
    }))
}

pub const BARE_ALLOWED_KEYS: &[&str] = &[
    "enter", "escape", "tab", "space", "backspace", "delete", "insert", "home", "end",
    "pageup", "pagedown", "arrowup", "arrowdown", "arrowleft", "arrowright",
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
];

pub const F_KEYS: &[&str] = &[
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
];

pub fn is_valid_binding(binding: &str, scope: ShortcutScope, is_apple: bool) -> bool {
    let Some(parsed) = parse_binding(binding) else {
        return false;
    };
    if parsed.r#mod || parsed.ctrl {
        return true;
    }
    if parsed.alt {
        if is_apple && !BARE_ALLOWED_KEYS.contains(&parsed.key.as_str()) {
            return false;
        }
        return true;
    }
    match scope {
        ShortcutScope::Global => F_KEYS.contains(&parsed.key.as_str()),
        ShortcutScope::Composer => parsed.key == "enter",
        ShortcutScope::Conversation => BARE_ALLOWED_KEYS.contains(&parsed.key.as_str()),
    }
}

pub const MENU_SYNCED_ACTIONS: &[&str] = &[
    "openSettings",
    "newSession",
    "closeSessionView",
    "openFolder",
    "toggleTerminal",
];

pub const OS_GLOBAL_ACTIONS: &[&str] = &["summonApp", "captureScreenshot"];

pub fn is_history_navigation_action(id: &str) -> bool {
    id == "navigateBack" || id == "navigateForward"
}

fn is_native_wide_action(id: &str) -> bool {
    MENU_SYNCED_ACTIONS.contains(&id) || OS_GLOBAL_ACTIONS.contains(&id)
}

pub fn is_alt_gr_shaped_binding(binding: &str, is_apple: bool) -> bool {
    if is_apple {
        return false;
    }
    let Some(parsed) = parse_binding(binding) else {
        return false;
    };
    parsed.alt && (parsed.r#mod || parsed.ctrl)
}

pub fn is_valid_menu_binding(binding: &str, is_apple: bool) -> bool {
    let Some(parsed) = parse_binding(binding) else {
        return false;
    };
    if !(parsed.r#mod || parsed.ctrl || parsed.alt) {
        return false;
    }
    !is_alt_gr_shaped_binding(binding, is_apple)
}

const ACCELERATOR_EXPRESSIBLE_PUNCT: &[char] = &[',', '.', '/', '\\', ';', '[', ']', '-', '=', '`'];

pub fn is_accelerator_expressible(binding: &str) -> bool {
    let Some(parsed) = parse_binding(binding) else {
        return false;
    };
    if parsed.key.chars().count() != 1 {
        return true;
    }
    let ch = parsed.key.chars().next().unwrap();
    ch.is_ascii_lowercase() || ch.is_ascii_digit() || ACCELERATOR_EXPRESSIBLE_PUNCT.contains(&ch)
}

pub const RESERVED_NATIVE_BINDINGS_APPLE: &[&str] = &[
    "mod+z", "shift+mod+z", "mod+x", "mod+c", "mod+v", "mod+a", "mod+r", "mod+t", "mod+l",
    "shift+mod+r", "mod+0", "mod+-", "mod+=", "shift+mod+=", "mod+plus", "shift+mod+plus", "mod+w",
    "mod+m", "alt+mod+i", "ctrl+mod+f", "mod+q", "mod+h", "alt+mod+h", "alt+shift+mod+v",
];

pub const RESERVED_NATIVE_BINDINGS_OTHER: &[&str] = &[
    "mod+z", "shift+mod+z", "mod+x", "mod+c", "mod+v", "mod+a", "mod+r", "mod+t", "mod+l",
    "shift+mod+r", "mod+0", "mod+-", "mod+=", "shift+mod+=", "mod+plus", "shift+mod+plus", "mod+w",
    "shift+ctrl+i", "f11", "alt+f4", "shift+mod+v", "mod+y", "mod+m",
];

pub const RESERVED_NATIVE_BINDINGS_WINDOWS: &[&str] = &[
    "mod+z", "shift+mod+z", "mod+x", "mod+c", "mod+v", "mod+a", "mod+r", "mod+t", "mod+l",
    "shift+mod+r", "mod+0", "mod+-", "mod+=", "shift+mod+=", "mod+plus", "shift+mod+plus", "mod+w",
    "shift+ctrl+i", "f11", "alt+f4", "shift+mod+v", "mod+y", "alt+f", "alt+e", "alt+v", "alt+h",
];

pub fn bindings_equivalent(a: &str, b: &str, is_apple: bool) -> bool {
    let (Some(pa), Some(pb)) = (parse_binding(a), parse_binding(b)) else {
        return a == b;
    };
    if pa.key != pb.key || pa.alt != pb.alt || pa.shift != pb.shift {
        return false;
    }
    if is_apple {
        pa.r#mod == pb.r#mod && pa.ctrl == pb.ctrl
    } else {
        (pa.r#mod || pa.ctrl) == (pb.r#mod || pb.ctrl)
    }
}

pub fn is_reserved_binding(binding: &str, action_id: Option<&str>, is_apple: bool, is_windows: bool) -> bool {
    let list = if is_apple {
        RESERVED_NATIVE_BINDINGS_APPLE
    } else if is_windows {
        RESERVED_NATIVE_BINDINGS_WINDOWS
    } else {
        RESERVED_NATIVE_BINDINGS_OTHER
    };
    let reserved = list.iter().any(|entry| bindings_equivalent(entry, binding, is_apple));
    if !reserved {
        return false;
    }
    let Some(id) = action_id else {
        return true;
    };
    if id == "closeSessionView" && bindings_equivalent("mod+w", binding, is_apple) {
        return false;
    }
    true
}

pub const RESERVED_BROWSER_BINDINGS_APPLE: &[&str] = &[
    "mod+n", "mod+w", "shift+mod+w", "mod+o", "shift+mod+d",
    "shift+mod+[", "shift+mod+]", "ctrl+tab", "ctrl+shift+tab",
    "alt+mod+b", "mod+,",
];

pub const RESERVED_BROWSER_BINDINGS_OTHER: &[&str] = &[
    "mod+n", "mod+w", "shift+mod+w", "mod+o", "shift+mod+d",
    "shift+mod+[", "shift+mod+]", "ctrl+tab", "ctrl+shift+tab",
    "mod+k", "shift+mod+o", "shift+mod+b",
];

pub fn is_browser_reserved_binding(binding: &str, is_apple: bool) -> bool {
    let list = if is_apple {
        RESERVED_BROWSER_BINDINGS_APPLE
    } else {
        RESERVED_BROWSER_BINDINGS_OTHER
    };
    list.iter().any(|entry| bindings_equivalent(entry, binding, is_apple))
}

pub const HARDCODED_BINDINGS: &[&str] = &["ctrl+s", "mod+s", "ctrl+enter", "mod+enter"];

pub fn is_hardcoded_binding(binding: &str, is_apple: bool) -> bool {
    HARDCODED_BINDINGS
        .iter()
        .any(|hardcoded| bindings_equivalent(hardcoded, binding, is_apple))
}

pub const HARDCODED_FIND_BINDINGS: &[&str] = &["mod+f"];

pub fn is_hardcoded_find_binding(binding: &str, is_apple: bool) -> bool {
    HARDCODED_FIND_BINDINGS
        .iter()
        .any(|hardcoded| bindings_equivalent(hardcoded, binding, is_apple))
}

pub fn effective_binding(
    action: &ShortcutAction,
    overrides: &std::collections::HashMap<String, Option<String>>,
    is_apple: bool,
) -> Option<String> {
    if let Some(ov) = overrides.get(action.id) {
        return ov.clone();
    }
    let default = action.defaultBinding?;
    for other in shortcut_actions(is_apple) {
        if other.id == action.id {
            continue;
        }
        let Some(Some(other_ov)) = overrides.get(other.id) else {
            continue;
        };
        let competes = other.scope == action.scope
            || is_native_wide_action(other.id)
            || is_native_wide_action(action.id);
        if competes && bindings_equivalent(other_ov, default, is_apple) {
            return None;
        }
    }
    Some(default.to_string())
}

pub fn find_conflict(
    overrides: &std::collections::HashMap<String, Option<String>>,
    scope: ShortcutScope,
    binding: &str,
    exclude_id: &str,
    is_apple: bool,
) -> Option<&'static str> {
    let exclude_is_native_wide = is_native_wide_action(exclude_id);
    for action in shortcut_actions(is_apple) {
        if action.id == exclude_id {
            continue;
        }
        let crosses_scopes = exclude_is_native_wide || is_native_wide_action(action.id);
        if !crosses_scopes && action.scope != scope {
            continue;
        }
        let eff = effective_binding(&action, overrides, is_apple);
        let mut owned: Vec<String> = Vec::new();
        if let Some(ref e) = eff {
            owned.push(e.clone());
            if action.defaultBinding == Some(e.as_str()) {
                for extra in action.extraBindings {
                    owned.push((*extra).to_string());
                }
            }
        }
        for candidate in &owned {
            if bindings_equivalent(candidate, binding, is_apple) {
                return Some(action.id);
            }
        }
    }
    None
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

    #[core::prelude::v1::test]
    fn validates_matches_and_detects_conflicts() {
        assert_eq!(shortcut_actions(true).len(), 27);
        assert_eq!(
            shortcut_action_by_id("navigateBack", true).unwrap().defaultBinding,
            Some("mod+[")
        );
        assert_eq!(
            shortcut_action_by_id("navigateBack", false).unwrap().defaultBinding,
            Some("alt+arrowleft")
        );

        let evt = ShortcutKeyEvent {
            key: "k",
            code: Some("KeyK"),
            meta_key: false,
            ctrl_key: true,
            alt_key: false,
            shift_key: false,
            alt_graph: false,
        };
        assert!(match_binding(&evt, "mod+k", false));
        assert!(!match_binding(&evt, "mod+k", true));
        assert_eq!(binding_from_event(&evt, false).as_deref(), Some("mod+k"));

        assert!(is_valid_binding("f5", ShortcutScope::Global, false));
        assert!(!is_valid_binding("a", ShortcutScope::Global, false));
        assert!(is_valid_binding("enter", ShortcutScope::Composer, false));
        assert!(!is_valid_binding("tab", ShortcutScope::Composer, false));
        assert!(is_alt_gr_shaped_binding("ctrl+alt+e", false));
        assert!(!is_alt_gr_shaped_binding("ctrl+alt+e", true));
        assert!(is_valid_menu_binding("mod+n", false));
        assert!(!is_valid_menu_binding("ctrl+alt+n", false));
        assert!(is_accelerator_expressible("mod+,"));

        assert!(is_reserved_binding("mod+w", None, false, true));
        assert!(!is_reserved_binding("mod+w", Some("closeSessionView"), false, true));
        assert!(is_reserved_binding("alt+f", None, false, true));
        assert!(!is_reserved_binding("alt+f", None, false, false));
        assert!(is_browser_reserved_binding("mod+k", false));
        assert!(is_browser_reserved_binding("mod+,", true));
        assert!(is_hardcoded_binding("ctrl+s", false));
        assert!(is_hardcoded_find_binding("mod+f", true));

        let mut overrides = std::collections::HashMap::new();
        assert_eq!(
            find_conflict(&overrides, ShortcutScope::Global, "ctrl+n", "other", false),
            Some("newSession")
        );
        overrides.insert("searchSessions".to_string(), Some("mod+n".to_string()));
        let new_session = shortcut_action_by_id("newSession", false).unwrap();
        assert_eq!(effective_binding(&new_session, &overrides, false), None);
    }
}
