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
pub fn resolve_slash_menu_token(text: &str, caret: usize, run_end: Option<usize>) -> Option<SlashMenuToken> {
    let len = text.len();
    let end = caret.min(len);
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
    let limit = end.max(run_end.unwrap_or(len).min(len));
    let mut word_end = end;
    while word_end < limit && !is_space(text[word_end..].chars().next()) {
        word_end += text[word_end..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    let has_non_space_after = text[word_end..].chars().any(|ch| !ch.is_whitespace());
    let inline = start > 0 || has_non_space_after;
    if inline && trigger != '/' {
        return None;
    }
    Some(SlashMenuToken {
        query: text[start + trigger.len_utf8()..end].to_string(),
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
