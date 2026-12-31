//! Port of `packages/app-client/src/composables/useSlashMenu.ts`.
//!
//! The TS composable keeps Vue refs and menu state. Rust keeps the token
//! resolution (caret -> trigger/query/word end/inline) plus the pure menu
//! decisions: dismissal bookkeeping, visibility and the select/complete rules.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSlashMenu.ts";
pub const TS_LINES: usize = 337;

pub const TS_FUNCTIONS: &[&str] = &["resolveSlashMenuToken", "useSlashMenu"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SlashMenuDeps", "interface"),
    ("SlashMenuToken", "interface"),
    ("resolveSlashMenuToken", "function"),
    ("useSlashMenu", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlashMenuToken {
    pub query: String,
    pub trigger: char,
    pub start: usize,
    pub end: usize,
    pub word_end: usize,
    pub inline: bool,
}

fn is_space(ch: Option<char>) -> bool {
    ch.map(char::is_whitespace).unwrap_or(false)
}

/// Port of `resolveSlashMenuToken`. All indices are byte offsets into `text`.
fn char_index_to_byte(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map(|(byte, _)| byte).unwrap_or(text.len())
}

pub fn resolve_slash_menu_token(text: &str, caret: usize, run_end: Option<usize>) -> Option<SlashMenuToken> {
    let len = text.len();
    let end = char_index_to_byte(text, caret);
    let mut start = end;
    while start > 0 {
        let previous = text[..start].chars().next_back();
        if is_space(previous) {
            break;
        }
        start -= previous.map(char::len_utf8).unwrap_or(1);
    }
    if start == end {
        return None;
    }
    let trigger = text[start..].chars().next()?;
    if trigger != '/' && trigger != '、' {
        return None;
    }
    let run_end_byte = run_end.map(|index| char_index_to_byte(text, index)).unwrap_or(len);
    let limit = end.max(run_end_byte.min(len));
    let mut word_end = end;
    while word_end < limit && !is_space(text[word_end..].chars().next()) {
        word_end += text[word_end..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    let has_non_space_after = text[word_end..].chars().any(|ch| !ch.is_whitespace());
    let inline = start > 0 || has_non_space_after;
    if inline && trigger != '/' {
        return None;
    }
    let query = text[start + trigger.len_utf8()..end].to_string();
    if trigger != '/' && !query.is_empty() {
        return None;
    }
    Some(SlashMenuToken {
        query,
        trigger,
        start,
        end,
        word_end,
        inline,
    })
}

/// The `dismissedStart` / `completed` invalidation on every text change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlashMenuState {
    pub dismissed_start: Option<usize>,
    pub completed_text: Option<String>,
    pub last_caret: Option<usize>,
    pub last_text: Option<String>,
    pub token_start: Option<usize>,
    pub typed_word_end: Option<usize>,
    pub explicit_inline_start: Option<usize>,
    pub explicit_inline_pending: bool,
    pub open: bool,
    pub query: String,
}

impl SlashMenuState {
    pub fn on_text_changed(&mut self, text: &str) {
        if let Some(start) = self.dismissed_start {
            let at = text[start..].chars().next();
            if at != Some('/') && at != Some('、') {
                self.dismissed_start = None;
            }
        }
        if let Some(completed) = &self.completed_text {
            if text != completed {
                self.completed_text = None;
            }
        }
    }

    /// `update` bookkeeping for `typedWordEnd` before resolving the token.
    pub fn note_typed_word_end(&mut self, text: &str, token: Option<&SlashMenuToken>) {
        if self.last_text.is_none() {
            self.typed_word_end = token.map(|token| token.word_end);
        } else if token.is_none() || token.map(|token| token.start) != self.token_start {
            self.typed_word_end = token.map(|token| token.end);
        } else if self.last_text.as_deref() != Some(text) {
            if let (Some(typed), Some(last)) = (self.typed_word_end, &self.last_text) {
                let end = token.map(|token| token.end).unwrap_or(0);
                self.typed_word_end = Some(end.max(typed + text.len() - last.len()));
            }
        }
        self.last_text = Some(text.to_string());
        self.token_start = token.map(|token| token.start);
    }

    /// `update` explicit inline start handling.
    pub fn note_explicit_inline(&mut self, token: &SlashMenuToken) {
        let pending = self.explicit_inline_pending;
        self.explicit_inline_pending = false;
        if pending && token.inline && token.trigger == '/' {
            self.explicit_inline_start = Some(token.start);
        } else if self.explicit_inline_start != Some(token.start) {
            self.explicit_inline_start = None;
        }
    }

    /// `update`: whether an inline token is suppressed by the disabled switch
    /// unless explicitly primed.
    pub fn inline_suppressed(&self, token: &SlashMenuToken, inline_slash_enabled: bool) -> bool {
        token.inline && !inline_slash_enabled && self.explicit_inline_start != Some(token.start)
    }

    /// `update`: menu visibility after matches are known.
    pub fn visible(&self, token: &SlashMenuToken, match_count: usize) -> bool {
        if token.inline || token.trigger != '/' {
            match_count > 0
        } else {
            true
        }
    }

    pub fn dismiss(&mut self, token: Option<&SlashMenuToken>) {
        self.explicit_inline_pending = false;
        self.explicit_inline_start = None;
        self.dismissed_start = token.map(|token| token.start);
        self.open = false;
    }

    pub fn close(&mut self) {
        self.explicit_inline_pending = false;
        self.explicit_inline_start = None;
        self.dismissed_start = None;
        self.last_caret = None;
        self.last_text = None;
        self.token_start = None;
        self.typed_word_end = None;
        self.open = false;
    }

    pub fn prime_inline(&mut self) {
        self.explicit_inline_pending = true;
    }
}

/// `complete` range end: the typed word end never exceeds the current word end.
pub fn completion_end(token: &SlashMenuToken, typed_word_end: Option<usize>) -> usize {
    token.word_end.min(typed_word_end.unwrap_or(token.word_end))
}

/// `select` range: inline replaces only the token, otherwise through the word end.
pub fn selection_range(token: &SlashMenuToken) -> (usize, usize) {
    (token.start, if token.inline { token.end } else { token.word_end })
}

/// `complete`: names with whitespace go straight to `select`.
pub fn complete_selects_directly(item_name: &str) -> bool {
    item_name.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_bare_and_inline_slash_tokens() {
        let bare = resolve_slash_menu_token("/comp", 5, None).unwrap();
        assert_eq!(bare.trigger, '/');
        assert_eq!(bare.query, "comp");
        assert_eq!((bare.start, bare.end, bare.word_end), (0, 5, 5));
        assert!(!bare.inline);
        // Space after the caret ends the word.
        let mid = resolve_slash_menu_token("/comp now", 5, None).unwrap();
        assert_eq!(mid.word_end, 5);
        assert!(mid.inline, "there is non-space text after the word");
        // CJK trigger is only valid at the line start.
        assert_eq!(resolve_slash_menu_token("、x", 2, None), None);
        assert_eq!(resolve_slash_menu_token("a 、x", 4, None), None);
        let cjk = resolve_slash_menu_token("、x", 1, None).unwrap();
        assert_eq!(cjk.trigger, '、');
        assert_eq!(cjk.query, "");
        // Caret right after whitespace or at 0 has no token.
        assert_eq!(resolve_slash_menu_token("abc ", 4, None), None);
        assert_eq!(resolve_slash_menu_token("", 0, None), None);
        // Not a trigger.
        assert_eq!(resolve_slash_menu_token("abc", 3, None), None);
        // Caret clamps to the text length.
        let clamped = resolve_slash_menu_token("/a", 99, None).unwrap();
        assert_eq!(clamped.end, 2);
        // runEnd limits the scanned word end.
        let limited = resolve_slash_menu_token("/abcdef", 2, Some(3)).unwrap();
        assert_eq!(limited.word_end, 3);
        // Multi-byte query text.
        let wide = resolve_slash_menu_token("/技能", 7, None).unwrap();
        assert_eq!((wide.start, wide.end), (0, 7));
        assert_eq!(wide.query, "技能");
    }

    #[core::prelude::v1::test]
    fn tracks_dismissal_and_completion_invalidation() {
        let mut state = SlashMenuState::default();
        state.dismissed_start = Some(0);
        state.on_text_changed("x");
        assert_eq!(state.dismissed_start, None);
        state.dismissed_start = Some(0);
        state.on_text_changed("/");
        assert_eq!(state.dismissed_start, Some(0));
        state.completed_text = Some("/compact".to_string());
        state.on_text_changed("/compactx");
        assert_eq!(state.completed_text, None);
    }

    #[core::prelude::v1::test]
    fn tracks_typed_word_end() {
        let mut state = SlashMenuState::default();
        let token = resolve_slash_menu_token("/abc", 4, None).unwrap();
        state.note_typed_word_end("/abc", Some(&token));
        assert_eq!(state.typed_word_end, Some(4));
        // Typing one more char extends the word end by the text delta.
        let token = resolve_slash_menu_token("/abcd", 5, None).unwrap();
        state.note_typed_word_end("/abcd", Some(&token));
        assert_eq!(state.typed_word_end, Some(5));
        // A new token start resets it to the token end.
        let token = resolve_slash_menu_token("x /ab", 5, None).unwrap();
        state.note_typed_word_end("x /ab", Some(&token));
        assert_eq!(state.typed_word_end, Some(5));
    }

    #[core::prelude::v1::test]
    fn decides_inline_visibility_dismiss_and_ranges() {
        let inline = SlashMenuToken { trigger: '/', start: 2, inline: true, ..Default::default() };
        let mut state = SlashMenuState::default();
        assert!(state.inline_suppressed(&inline, false));
        assert!(!state.inline_suppressed(&inline, true));
        state.prime_inline();
        state.note_explicit_inline(&inline);
        assert_eq!(state.explicit_inline_start, Some(2));
        assert!(!state.inline_suppressed(&inline, false));
        assert!(state.visible(&inline, 1));
        assert!(!state.visible(&inline, 0));
        let bare = SlashMenuToken { trigger: '/', start: 0, inline: false, ..Default::default() };
        assert!(state.visible(&bare, 0));

        state.dismiss(Some(&bare));
        assert_eq!(state.dismissed_start, Some(0));
        assert!(!state.open);
        state.prime_inline();
        state.close();
        assert!(!state.explicit_inline_pending);
        assert_eq!(state.dismissed_start, None);

        let token = SlashMenuToken { start: 3, end: 6, word_end: 9, inline: false, ..Default::default() };
        assert_eq!(completion_end(&token, Some(5)), 5);
        assert_eq!(completion_end(&token, Some(50)), 9);
        assert_eq!(completion_end(&token, None), 9);
        assert_eq!(selection_range(&token), (3, 9));
        let inline = SlashMenuToken { inline: true, ..token };
        assert_eq!(selection_range(&inline), (3, 6));
        assert!(complete_selects_directly("multi word"));
        assert!(!complete_selects_directly("/compact"));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlashCommandItem {
    pub name: String,
    pub desc: String,
    pub is_skill: bool,
    pub accepts_input: bool,
    pub skill_path: Option<String>,
}

pub trait SlashMenuHost {
    fn text(&self) -> String;
    fn set_text(&mut self, next: String);
    fn selection_start(&self) -> Option<usize>;
    fn inline_text_run_start(&self) -> Option<usize>;
    fn inline_text_run_end(&self) -> Option<usize>;
    fn inline_slash_enabled(&self) -> bool;
    fn build_candidates(&self, query: &str) -> Vec<SlashCommandItem>;
    fn has_custom_replace_text(&self) -> bool;
    fn replace_text(&mut self, value: &str, start: usize, end: usize);
    fn set_caret_and_focus(&mut self, pos: usize);
    fn has_insert_skill_mention(&self) -> bool;
    fn insert_skill_mention(&mut self, name: &str, path: &str, start: usize, end: usize);
    fn before_execute(&mut self, cmd: &str) -> bool;
    fn preserve_draft_on_command(&self, cmd: &str) -> bool;
    fn clear_draft(&mut self);
    fn history_push(&mut self, entry: &str);
    fn emit_command(&mut self, cmd: &str);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlashMenuController {
    pub state: SlashMenuState,
    pub items: Vec<SlashCommandItem>,
    pub active: usize,
    pub completed_item: Option<SlashCommandItem>,
    pub completed_start: Option<usize>,
}

impl SlashMenuController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_caret(&self, host: &dyn SlashMenuHost) -> usize {
        host.selection_start()
            .unwrap_or_else(|| host.text().chars().count())
    }

    pub fn get_token(&self, host: &dyn SlashMenuHost) -> Option<SlashMenuToken> {
        let val = host.text();
        let caret = self.current_caret(host);
        let run_end = host.inline_text_run_end();
        resolve_slash_menu_token(&val, caret, run_end)
    }

    pub fn sync_caret(&mut self, host: &mut dyn SlashMenuHost) {
        if !self.state.open || Some(self.current_caret(host)) == self.state.last_caret {
            return;
        }
        self.update(host);
    }

    pub fn update(&mut self, host: &mut dyn SlashMenuHost) {
        self.state.last_caret = Some(self.current_caret(host));
        let val = host.text();
        let token = self.get_token(host);
        self.state.note_typed_word_end(&val, token.as_ref());
        let Some(token) = token else {
            self.state.explicit_inline_pending = false;
            self.state.explicit_inline_start = None;
            self.state.dismissed_start = None;
            self.state.completed_text = None;
            self.completed_item = None;
            self.completed_start = None;
            self.state.query.clear();
            self.items.clear();
            self.active = 0;
            self.state.open = false;
            return;
        };
        self.state.note_explicit_inline(&token);
        if self.state.inline_suppressed(&token, host.inline_slash_enabled()) {
            self.state.dismissed_start = None;
            self.state.completed_text = None;
            self.completed_item = None;
            self.completed_start = None;
            self.state.query.clear();
            self.items.clear();
            self.active = 0;
            self.state.open = false;
            return;
        }
        if self.state.dismissed_start == Some(token.start) {
            self.state.open = false;
            return;
        }
        self.state.dismissed_start = None;
        self.state.query = token.query.clone();
        let lower_query = token.query.to_lowercase();
        let mut candidates: Vec<SlashCommandItem> = host
            .build_candidates(&token.query)
            .into_iter()
            .filter(|item| !token.inline || item.is_skill)
            .collect();
        if token.query.contains('/') {
            let prefix = format!("/{lower_query}");
            let has_match = candidates.iter().any(|item| {
                let lower_name = item.name.to_lowercase();
                lower_name.starts_with(&prefix)
                    || (item.is_skill
                        && lower_name
                            .strip_prefix('/')
                            .unwrap_or(&lower_name)
                            .starts_with(&lower_query))
            });
            if !has_match {
                self.items.clear();
                self.active = 0;
                self.state.open = false;
                return;
            }
        }
        if !lower_query.is_empty() {
            candidates.retain(|item| {
                item.name.to_lowercase().contains(&lower_query)
                    || item.desc.to_lowercase().contains(&lower_query)
            });
        }
        self.items = candidates;
        if let (Some(kept), Some(start)) = (&self.completed_item, self.completed_start) {
            if start == token.start {
                self.active = self
                    .items
                    .iter()
                    .position(|item| item.name == kept.name && item.skill_path == kept.skill_path)
                    .unwrap_or(0);
            } else {
                self.active = 0;
            }
        } else {
            self.active = 0;
        }
        self.state.open = self.state.visible(&token, self.items.len());
    }

    pub fn replace_range(
        &self,
        host: &mut dyn SlashMenuHost,
        value: &str,
        start: usize,
        end: usize,
    ) {
        if host.has_custom_replace_text() {
            host.replace_text(value, start, end);
            return;
        }
        let val = host.text();
        let s = start.min(val.len());
        let e = end.max(s).min(val.len());
        let next = format!("{}{}{}", &val[..s], value, &val[e..]);
        host.set_text(next);
        let pos = s + value.chars().count();
        host.set_caret_and_focus(pos);
    }

    pub fn select(&mut self, host: &mut dyn SlashMenuHost, item: &SlashCommandItem) {
        self.state.open = false;
        let Some(token) = self.get_token(host) else {
            return;
        };
        if token.inline && !item.is_skill {
            return;
        }
        let (start, end) = selection_range(&token);
        if item.is_skill && host.has_insert_skill_mention() {
            let name = item.name.strip_prefix('/').unwrap_or(&item.name);
            host.insert_skill_mention(name, item.skill_path.as_deref().unwrap_or(""), start, end);
            return;
        }
        if item.accepts_input {
            self.replace_range(host, &format!("{} ", item.name), start, end);
            return;
        }
        if !host.before_execute(&item.name) {
            return;
        }
        if !host.preserve_draft_on_command(&item.name) {
            host.set_text(String::new());
            host.clear_draft();
        }
        host.history_push(&item.name);
        host.emit_command(&item.name);
    }

    pub fn complete(&mut self, host: &mut dyn SlashMenuHost, item: &SlashCommandItem) {
        if complete_selects_directly(&item.name) {
            self.select(host, item);
            return;
        }
        let Some(token) = self.get_token(host) else {
            return;
        };
        let end = completion_end(&token, self.state.typed_word_end);
        let val = host.text();
        let s = token.start.min(val.len());
        let e = end.max(s).min(val.len());
        let next_text = format!("{}{}{}", &val[..s], item.name, &val[e..]);
        self.state.completed_text = Some(next_text.clone());
        self.completed_item = Some(item.clone());
        self.completed_start = Some(token.start);
        if val == next_text {
            return;
        }
        if host.has_custom_replace_text() {
            host.replace_text(&item.name, s, e);
            return;
        }
        host.set_text(next_text);
        self.update(host);
        let pos = s + item.name.chars().count();
        host.set_caret_and_focus(pos);
    }
}

pub fn use_slash_menu() -> SlashMenuController {
    SlashMenuController::new()
}
