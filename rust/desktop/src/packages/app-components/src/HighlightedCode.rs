//! Port of `packages/app-components/src/HighlightedCode.vue` (487 lines).
//!
//! Full state and interaction model: language detection, plain/diff row
//! projection, token highlighting lifecycle with throttling and stale-ticket
//! rejection, gutter sizing, virtual-row measurement and scrolling, token
//! style derivation, and clipboard plain/HTML formatting.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::diff_lines::split_lines;
use crate::packages::app_core::src::client::types::DiffViewLine;
use crate::packages::app_core::src::lib::code_language::codeLanguageFromPath;
use std::collections::HashMap;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/HighlightedCode.vue";
pub const TS_LINES: usize = 487;

pub const TS_FUNCTIONS: &[&str] = &[
    "highlight",
    "scheduleHighlight",
    "gutterCh",
    "lineNumberAt",
    "measureVirtualRow",
    "scrollToTargetLine",
    "rowTokens",
    "tokenStyle",
    "sign",
    "comparePoints",
    "escapeHtml",
    "lineEols",
    "onCopy",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const HIGHLIGHT_INTERVAL_MS: u64 = 200;
pub const DEFAULT_VIRTUAL_ROW_HEIGHT: f64 = 22.0;

#[derive(Clone, Debug, PartialEq)]
pub struct ThemedToken {
    pub content: String,
    pub color: Option<String>,
    pub font_style: u8,
}

impl ThemedToken {
    pub fn plain(content: impl Into<String>) -> Self {
        Self { content: content.into(), color: None, font_style: 0 }
    }
}

pub fn virtual_enabled(virtualize: bool, is_diff: bool, wrap: bool) -> bool {
    virtualize && !is_diff && !wrap
}

pub fn show_diff_gutter(line_numbers_bool: bool, is_diff: bool) -> bool {
    line_numbers_bool && is_diff
}

pub fn highlighted_code_el(lines: &[String], th: Theme) -> Div {
    let mut box_el = div()
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .text_size(px(12.))
        .text_color(th.text);
    for line in lines {
        box_el = box_el.child(line.clone());
    }
    box_el
}

pub fn highlight_theme(is_dark: bool) -> &'static str {
    if is_dark {
        "github-dark"
    } else {
        "github-light"
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum CodeInput {
    #[default]
    Empty,
    Text(String),
    Rows(Vec<String>),
}

impl CodeInput {
    pub fn rows(&self) -> Vec<String> {
        match self {
            CodeInput::Empty => split_lines(""),
            CodeInput::Text(text) => split_lines(text),
            CodeInput::Rows(rows) => rows.clone(),
        }
    }

    pub fn is_string(&self) -> bool {
        matches!(self, CodeInput::Text(_))
    }

    pub fn raw_string(&self) -> Option<&str> {
        match self {
            CodeInput::Text(text) => Some(text),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LineNumbersProp {
    #[default]
    Hidden,
    All,
    Custom(Vec<usize>),
}

impl LineNumbersProp {
    pub fn is_true(&self) -> bool {
        matches!(self, LineNumbersProp::All)
    }

    pub fn custom(&self) -> Option<&[usize]> {
        match self {
            LineNumbersProp::Custom(values) => Some(values),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> bool {
        self.is_true()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffFullTexts {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GutterState {
    pub show_diff_gutter: bool,
    pub show_old_gutter: bool,
    pub show_new_gutter: bool,
    pub plain_gutter: Option<Vec<usize>>,
    pub show_plain_gutter: bool,
    pub gutter_ch: usize,
}

pub fn compute_gutter(
    line_numbers: &LineNumbersProp,
    is_diff: bool,
    lines: Option<&[DiffViewLine]>,
    plain_rows_len: usize,
) -> GutterState {
    let show_diff_gutter = show_diff_gutter(line_numbers.is_true(), is_diff);
    let show_old = lines
        .map(|rows| rows.iter().any(|line| line.old_no().is_some()))
        .unwrap_or(false);
    let show_new = lines
        .map(|rows| rows.iter().any(|line| line.new_no().is_some()))
        .unwrap_or(false);
    let plain_gutter = line_numbers.custom().map(|v| v.to_vec());
    let show_plain_gutter = line_numbers.is_true() || plain_gutter.is_some();
    let mut max_no: usize = 0;
    if let Some(custom) = &plain_gutter {
        for &n in custom {
            if n > max_no {
                max_no = n;
            }
        }
    } else if line_numbers.is_true() && !is_diff {
        max_no = plain_rows_len;
    } else if let Some(rows) = lines {
        for line in rows {
            if let Some(old) = line.old_no() {
                let old = old.max(0.0) as usize;
                if old > max_no {
                    max_no = old;
                }
            }
            if let Some(new) = line.new_no() {
                let new = new.max(0.0) as usize;
                if new > max_no {
                    max_no = new;
                }
            }
        }
    }
    let digits = max_no.to_string().len();
    GutterState {
        show_diff_gutter,
        show_old_gutter: show_old,
        show_new_gutter: show_new,
        plain_gutter,
        show_plain_gutter,
        gutter_ch: 4usize.max(digits),
    }
}

pub fn line_number_at(plain_gutter: Option<&[usize]>, index: usize) -> usize {
    plain_gutter
        .and_then(|values| values.get(index).copied())
        .unwrap_or(index + 1)
}

pub fn old_token_row(lines: &[DiffViewLine]) -> HashMap<u64, usize> {
    let mut map = HashMap::new();
    let mut i = 0usize;
    for line in lines {
        if let Some(old) = line.old_no() {
            map.insert(old as u64, i);
            i += 1;
        }
    }
    map
}

pub fn new_token_row(lines: &[DiffViewLine]) -> HashMap<u64, usize> {
    let mut map = HashMap::new();
    let mut i = 0usize;
    for line in lines {
        if let Some(new) = line.new_no() {
            map.insert(new as u64, i);
            i += 1;
        }
    }
    map
}

pub fn row_tokens<'a>(
    line: &DiffViewLine,
    full_texts: Option<&DiffFullTexts>,
    before_tokens: Option<&'a [Vec<ThemedToken>]>,
    after_tokens: Option<&'a [Vec<ThemedToken>]>,
    old_rows: &HashMap<u64, usize>,
    new_rows: &HashMap<u64, usize>,
) -> Option<&'a Vec<ThemedToken>> {
    if line.r#type == "del" {
        let old_no = line.old_no()? as u64;
        let row = match full_texts {
            Some(_) => old_no.checked_sub(1)? as usize,
            None => *old_rows.get(&old_no)?,
        };
        before_tokens?.get(row)
    } else {
        let new_no = line.new_no()? as u64;
        let row = match full_texts {
            Some(_) => new_no.checked_sub(1)? as usize,
            None => *new_rows.get(&new_no)?,
        };
        after_tokens?.get(row)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenStyle {
    pub color: Option<String>,
    pub font_style: Option<&'static str>,
    pub font_weight: Option<&'static str>,
    pub text_decoration: Option<&'static str>,
}

pub fn token_style(token: &ThemedToken, bold_words: &[String]) -> TokenStyle {
    let mut style = TokenStyle::default();
    if let Some(color) = token.color.as_ref().filter(|c| !c.is_empty()) {
        style.color = Some(color.clone());
    }
    if token.font_style & 1 != 0 {
        style.font_style = Some("italic");
    }
    if token.font_style & 2 != 0 || bold_words.iter().any(|w| w == token.content.trim()) {
        style.font_weight = Some("var(--weight-semibold)");
    }
    if token.font_style & 4 != 0 {
        style.text_decoration = Some("underline");
    }
    style
}

pub fn diff_sign(line: &DiffViewLine) -> &'static str {
    match line.r#type.as_str() {
        "add" => "+",
        "del" => "-",
        _ => " ",
    }
}

pub fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn line_eols(code: &str) -> Option<Vec<String>> {
    let bytes = code.as_bytes();
    let mut eols = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            eols.push("\r\n".to_string());
            i += 2;
        } else if bytes[i] == b'\n' {
            eols.push("\n".to_string());
            i += 1;
        } else {
            i += 1;
        }
    }
    if !code.is_empty() && !code.ends_with('\n') {
        eols.push(String::new());
    }
    Some(eols)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyPayload {
    pub text_plain: String,
    pub text_html: String,
}

pub fn virtual_copy_payload(plain_rows: &[String]) -> CopyPayload {
    let text_plain = plain_rows.join("\n");
    let text_html = plain_rows
        .iter()
        .map(|row| {
            format!(
                "<div class=\"hl-row\"><span class=\"hl-text\">{}</span></div>",
                escape_html(row)
            )
        })
        .collect::<Vec<_>>()
        .join("");
    CopyPayload { text_plain, text_html }
}

#[allow(clippy::too_many_arguments)]
pub fn build_copy_plain(
    parts: &[String],
    part_eols: &[String],
    total_text_elements: usize,
    start_clamped: bool,
    end_clamped: bool,
    eols: Option<&[String]>,
) -> String {
    let mut plain = parts.join("\n");
    if let Some(eols) = eols {
        let covers_all = parts.len() == total_text_elements && !start_clamped && !end_clamped;
        plain.clear();
        for (k, part) in parts.iter().enumerate() {
            plain.push_str(part);
            if k + 1 < parts.len() || covers_all {
                if let Some(eol) = part_eols.get(k) {
                    plain.push_str(eol);
                }
            }
        }
    }
    plain
}

#[derive(Clone, Debug, PartialEq)]
pub struct HighlightRequest {
    pub ticket: u64,
    pub lang: String,
    pub path: Option<String>,
    pub theme: &'static str,
    pub diff: bool,
    pub before: String,
    pub after: String,
    pub plain_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HighlightResult {
    pub plain_tokens: Option<Vec<Vec<ThemedToken>>>,
    pub before_tokens: Option<Vec<Vec<ThemedToken>>>,
    pub after_tokens: Option<Vec<Vec<ThemedToken>>>,
}

pub trait HighlightHost {
    fn code_to_tokens(
        &mut self,
        text: &str,
        lang: &str,
        theme: &str,
    ) -> Option<Vec<Vec<ThemedToken>>>;
    fn log_warn(&mut self, message: &str, lang: &str, path: Option<&str>);
}

#[derive(Default)]
pub struct DesktopHighlightHost;

impl HighlightHost for DesktopHighlightHost {
    fn code_to_tokens(&mut self, text: &str, lang: &str, theme: &str) -> Option<Vec<Vec<ThemedToken>>> {
        match crate::packages::app_markdown::src::markdown::native_runtime::syntax_tokens(text, lang, theme) {
            Ok(rows) => Some(rows.into_iter().map(|row| row.into_iter().map(|token| ThemedToken { content: token.content, color: token.color, font_style: token.font_style }).collect()).collect()),
            Err(error) => { self.log_warn(&error, lang, None); None }
        }
    }
    fn log_warn(&mut self, message: &str, lang: &str, path: Option<&str>) {
        crate::apps::desktop::src::main::diagnostics::log::warn(&format!("{message} ({lang}, {path:?})"));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HighlightedCodeState {
    pub code: CodeInput,
    pub lines: Option<Vec<DiffViewLine>>,
    pub path: Option<String>,
    pub line_numbers: LineNumbersProp,
    pub framed: bool,
    pub full_texts: Option<DiffFullTexts>,
    pub wrap: bool,
    pub bold_words: Vec<String>,
    pub virtualize: bool,
    pub target_line: Option<f64>,
    pub is_dark: bool,
    pub virtual_row_height: f64,
    pub contrast_big: bool,
    pub plain_tokens: Option<Vec<Vec<ThemedToken>>>,
    pub before_tokens: Option<Vec<Vec<ThemedToken>>>,
    pub after_tokens: Option<Vec<Vec<ThemedToken>>>,
    pub ticket: u64,
    pub last_highlight_at: f64,
    pub throttle_deadline: Option<f64>,
    pub unmounted: bool,
}

impl Default for HighlightedCodeState {
    fn default() -> Self {
        Self {
            code: CodeInput::Empty,
            lines: None,
            path: None,
            line_numbers: LineNumbersProp::Hidden,
            framed: true,
            full_texts: None,
            wrap: false,
            bold_words: Vec::new(),
            virtualize: false,
            target_line: None,
            is_dark: false,
            virtual_row_height: DEFAULT_VIRTUAL_ROW_HEIGHT,
            contrast_big: false,
            plain_tokens: None,
            before_tokens: None,
            after_tokens: None,
            ticket: 0,
            last_highlight_at: 0.0,
            throttle_deadline: None,
            unmounted: false,
        }
    }
}

impl HighlightedCodeState {
    pub fn language(&self) -> Option<String> {
        codeLanguageFromPath(self.path.as_deref())
    }

    pub fn is_diff(&self) -> bool {
        self.lines.is_some()
    }

    pub fn virtual_enabled(&self) -> bool {
        virtual_enabled(self.virtualize, self.is_diff(), self.wrap)
    }

    pub fn plain_rows(&self) -> Vec<String> {
        self.code.rows()
    }

    pub fn plain_text(&self) -> String {
        self.plain_rows().join("\n")
    }

    pub fn diff_texts(&self) -> Option<DiffFullTexts> {
        let lines = self.lines.as_ref()?;
        if let Some(full) = &self.full_texts {
            return Some(full.clone());
        }
        let before = lines
            .iter()
            .filter(|line| line.old_no().is_some())
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let after = lines
            .iter()
            .filter(|line| line.new_no().is_some())
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
            .join("\n");
        Some(DiffFullTexts { before, after })
    }

    pub fn diff_before(&self) -> Option<String> {
        self.diff_texts().map(|texts| texts.before)
    }

    pub fn diff_after(&self) -> Option<String> {
        self.diff_texts().map(|texts| texts.after)
    }

    pub fn clear_tokens(&mut self) {
        self.plain_tokens = None;
        self.before_tokens = None;
        self.after_tokens = None;
    }

    pub fn gutter(&self) -> GutterState {
        let rows_len = self.plain_rows().len();
        compute_gutter(
            &self.line_numbers,
            self.is_diff(),
            self.lines.as_deref(),
            rows_len,
        )
    }

    pub fn line_number_at(&self, index: usize) -> usize {
        let gutter = self.gutter();
        line_number_at(gutter.plain_gutter.as_deref(), index)
    }

    pub fn measure_virtual_row(&mut self, height: f64) -> bool {
        if !self.virtual_enabled() {
            return false;
        }
        if height > 0.0 && height != self.virtual_row_height {
            self.virtual_row_height = height;
            return true;
        }
        false
    }

    pub fn scroll_to_target_line(&self, client_height: f64) -> Option<f64> {
        if !self.virtual_enabled() {
            return None;
        }
        let target = self.target_line?;
        Some(((target - 1.0) * self.virtual_row_height - client_height / 2.0).max(0.0))
    }

    pub fn row_tokens(&self, line: &DiffViewLine) -> Option<&Vec<ThemedToken>> {
        let old_rows = old_token_row(self.lines.as_deref().unwrap_or(&[]));
        let new_rows = new_token_row(self.lines.as_deref().unwrap_or(&[]));
        row_tokens(
            line,
            self.full_texts.as_ref(),
            self.before_tokens.as_deref(),
            self.after_tokens.as_deref(),
            &old_rows,
            &new_rows,
        )
    }

    pub fn token_style(&self, token: &ThemedToken) -> TokenStyle {
        token_style(token, &self.bold_words)
    }

    pub fn line_eols(&self) -> Option<Vec<String>> {
        match &self.code {
            CodeInput::Text(text) => line_eols(text),
            _ => None,
        }
    }

    pub fn schedule_highlight(&mut self, now_ms: f64) -> Option<f64> {
        if self.throttle_deadline.is_some() {
            return None;
        }
        let wait = (HIGHLIGHT_INTERVAL_MS as f64 - (now_ms - self.last_highlight_at)).max(0.0);
        self.throttle_deadline = Some(now_ms + wait);
        Some(wait)
    }

    pub fn trigger_scheduled_highlight(&mut self, now_ms: f64) -> bool {
        match self.throttle_deadline {
            Some(deadline) if deadline <= now_ms => {
                self.throttle_deadline = None;
                true
            }
            _ => false,
        }
    }

    pub fn start_highlight(&mut self, now_ms: f64) -> Option<HighlightRequest> {
        self.ticket += 1;
        let ticket = self.ticket;
        self.last_highlight_at = now_ms;
        let lang = self.language()?;
        let theme = highlight_theme(self.is_dark);
        match self.diff_texts() {
            Some(texts) => Some(HighlightRequest {
                ticket,
                lang,
                path: self.path.clone(),
                theme,
                diff: true,
                before: texts.before,
                after: texts.after,
                plain_text: String::new(),
            }),
            None => {
                let rows = self.plain_rows();
                Some(HighlightRequest {
                    ticket,
                    lang,
                    path: self.path.clone(),
                    theme,
                    diff: false,
                    before: String::new(),
                    after: String::new(),
                    plain_text: if rows.is_empty() {
                        String::new()
                    } else {
                        rows.join("\n")
                    },
                })
            }
        }
    }

    pub fn apply_highlight_result(
        &mut self,
        ticket: u64,
        result: Option<HighlightResult>,
    ) -> bool {
        if ticket != self.ticket {
            return false;
        }
        let Some(result) = result else {
            self.clear_tokens();
            return true;
        };
        if self.diff_texts().is_some() {
            self.before_tokens = result.before_tokens;
            self.after_tokens = result.after_tokens;
            self.plain_tokens = None;
        } else {
            self.plain_tokens = result.plain_tokens;
            self.before_tokens = None;
            self.after_tokens = None;
        }
        true
    }

    pub fn highlight_failed(&mut self, ticket: u64, host: &mut dyn HighlightHost) -> bool {
        if ticket != self.ticket {
            return false;
        }
        self.clear_tokens();
        host.log_warn(
            "code highlight failed",
            self.language().as_deref().unwrap_or(""),
            self.path.as_deref(),
        );
        true
    }

    fn sign(line: &DiffViewLine) -> &'static str {
        if line.r#type == "add" {
            "+"
        } else if line.r#type == "del" {
            "-"
        } else {
            " "
        }
    }

    pub fn highlight(&mut self, now_ms: f64, host: &mut dyn HighlightHost) -> bool {
        self.highlight_with_host(now_ms, host)
    }

    pub fn highlight_with_host(
        &mut self,
        now_ms: f64,
        host: &mut dyn HighlightHost,
    ) -> bool {
        let Some(request) = self.start_highlight(now_ms) else {
            return false;
        };
        let result = if request.diff {
            let before = if request.before.is_empty() {
                None
            } else {
                host.code_to_tokens(&request.before, &request.lang, request.theme)
            };
            let after = if request.after.is_empty() {
                None
            } else {
                host.code_to_tokens(&request.after, &request.lang, request.theme)
            };
            Some(HighlightResult {
                plain_tokens: None,
                before_tokens: before,
                after_tokens: after,
            })
        } else  {
            let plain = if request.plain_text.is_empty() {
                None
            } else {
                host.code_to_tokens(&request.plain_text, &request.lang, request.theme)
            };
            Some(HighlightResult {
                plain_tokens: plain,
                before_tokens: None,
                after_tokens: None,
            })
        };
        self.apply_highlight_result(request.ticket, result)
    }

    pub fn invalidate_and_schedule(&mut self, now_ms: f64) -> Option<f64> {
        self.ticket += 1;
        self.schedule_highlight(now_ms)
    }

    pub fn on_mounted(&mut self, now_ms: f64, host: &mut dyn HighlightHost) -> bool {
        self.highlight_with_host(now_ms, host)
    }

    pub fn on_unmounted(&mut self) {
        self.ticket += 1;
        self.throttle_deadline = None;
        self.unmounted = true;
    }

    pub fn compare_points(&self, a: (usize, usize), b: (usize, usize)) -> std::cmp::Ordering {
        a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1))
    }

    pub fn on_copy(&self, text: &str, write_clipboard: &mut dyn FnMut(&str) -> bool) -> bool {
        if text.is_empty() {
            return false;
        }
        write_clipboard(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeHost {
        token_calls: usize,
        warnings: Vec<String>,
    }

    impl HighlightHost for FakeHost {
        fn code_to_tokens(
            &mut self,
            text: &str,
            lang: &str,
            _theme: &str,
        ) -> Option<Vec<Vec<ThemedToken>>> {
            self.token_calls += 1;
            Some(
                text.split('\n')
                    .map(|line| vec![ThemedToken {
                        content: line.to_string(),
                        color: Some(lang.to_string()),
                        font_style: 0,
                    }])
                    .collect(),
            )
        }

        fn log_warn(&mut self, message: &str, _lang: &str, _path: Option<&str>) {
            self.warnings.push(message.to_string());
        }
    }

    #[core::prelude::v1::test]
    fn gates_virtualization_and_selects_shiki_theme() {
        assert!(virtual_enabled(true, false, false));
        assert!(!virtual_enabled(true, true, false));
        assert!(!virtual_enabled(true, false, true));
        assert_eq!(highlight_theme(true), "github-dark");
        assert_eq!(highlight_theme(false), "github-light");
    }

    #[core::prelude::v1::test]
    fn computes_gutter_numbers_and_line_number_lookup() {
        let mut state = HighlightedCodeState::default();
        state.code = CodeInput::Text("a\nb\nc".into());
        state.line_numbers = LineNumbersProp::All;
        let gutter = state.gutter();
        assert_eq!(gutter.gutter_ch, 4);
        assert!(gutter.show_plain_gutter);
        assert_eq!(state.line_number_at(1), 2);

        state.lines = Some(vec![
            DiffViewLine { r#type: "context".into(), text: "x".into(), oldNo: 12.0, newNo: 13.0 },
            DiffViewLine { r#type: "add".into(), text: "y".into(), oldNo: 0.0, newNo: 14.0 },
        ]);
        state.line_numbers = LineNumbersProp::Custom(vec![7, 99]);
        let gutter = state.gutter();
        assert_eq!(gutter.gutter_ch, 4);
        assert!(gutter.show_old_gutter);
        assert!(gutter.show_new_gutter);
        assert!(gutter.show_diff_gutter == false);
        assert_eq!(line_number_at(Some(&[5, 8]), 1), 8);
        assert_eq!(line_number_at(None, 3), 4);
    }

    #[core::prelude::v1::test]
    fn highlights_plain_and_diff_with_ticket_guards() {
        let mut state = HighlightedCodeState {
            code: CodeInput::Text("one\ntwo".into()),
            path: Some("a.ts".into()),
            is_dark: true,
            virtualize: true,
            target_line: Some(3.0),
            ..HighlightedCodeState::default()
        };
        let mut host = FakeHost { token_calls: 0, warnings: Vec::new() };
        assert!(state.highlight_with_host(100.0, &mut host));
        assert_eq!(host.token_calls, 1);
        assert_eq!(state.plain_tokens.as_ref().unwrap().len(), 2);
        assert_eq!(state.plain_tokens.as_ref().unwrap()[0][0].color.as_deref(), Some("ts"));
        assert_eq!(state.scroll_to_target_line(100.0), Some(0.0));
        state.target_line = Some(10.0);
        assert_eq!(state.scroll_to_target_line(100.0), Some(148.0));
        assert!(state.measure_virtual_row(24.0));
        assert_eq!(state.virtual_row_height, 24.0);
        assert_eq!(state.scroll_to_target_line(100.0), Some(166.0));
        state.target_line = Some(3.0);

        state.lines = Some(vec![
            DiffViewLine { r#type: "del".into(), text: "old".into(), oldNo: 1.0, newNo: 0.0 },
            DiffViewLine { r#type: "add".into(), text: "new".into(), oldNo: 0.0, newNo: 1.0 },
        ]);
        state.full_texts = None;
        assert!(state.highlight_with_host(300.0, &mut host));
        assert_eq!(host.token_calls, 3);
        let row = state.row_tokens(&state.lines.as_ref().unwrap()[0]).unwrap();
        assert_eq!(row[0].content, "old");
        assert_eq!(diff_sign(&state.lines.as_ref().unwrap()[1]), "+");

        let old_ticket = state.ticket;
        let request = state.start_highlight(400.0).unwrap();
        assert_ne!(old_ticket, request.ticket);
        assert!(!state.apply_highlight_result(old_ticket, Some(HighlightResult {
            plain_tokens: None,
            before_tokens: Some(vec![]),
            after_tokens: Some(vec![]),
        })));
        assert!(state.highlight_failed(request.ticket, &mut host));
        assert_eq!(host.warnings.len(), 1);
        assert!(state.plain_tokens.is_none() && state.before_tokens.is_none());
    }

    #[core::prelude::v1::test]
    fn derives_token_style_line_eols_and_copy_payloads() {
        let token = ThemedToken {
            content: " bold ".into(),
            color: Some("#fff".into()),
            font_style: 1 | 2 | 4,
        };
        let style = token_style(&token, &["bold".to_string()]);
        assert_eq!(style.color.as_deref(), Some("#fff"));
        assert_eq!(style.font_style, Some("italic"));
        assert_eq!(style.font_weight, Some("var(--weight-semibold)"));
        assert_eq!(style.text_decoration, Some("underline"));

        assert_eq!(line_eols("a\nb"), Some(vec!["\n".into(), "".into()]));
        assert_eq!(line_eols("a\r\nb\r\n"), Some(vec!["\r\n".into(), "\r\n".into()]));
        assert_eq!(line_eols(""), Some(vec![]));

        let payload = virtual_copy_payload(&["<a>".into(), "b".into()]);
        assert_eq!(payload.text_plain, "<a>\nb");
        assert!(payload.text_html.contains("&lt;a&gt;"));
        assert_eq!(escape_html("\"&<>"), "&quot;&amp;&lt;&gt;");

        assert_eq!(
            build_copy_plain(
                &["a".into(), "b".into()],
                &["\n".into(), "\n".into()],
                2,
                false,
                false,
                Some(&["\n".into(), "\n".into()]),
            ),
            "a\nb\n"
        );
        assert_eq!(
            build_copy_plain(
                &["a".into(), "b".into()],
                &["\n".into(), "\n".into()],
                2,
                false,
                true,
                Some(&["\n".into(), "\n".into()]),
            ),
            "a\nb"
        );
    }

    #[core::prelude::v1::test]
    fn schedules_highlights_and_expires_throttle() {
        let mut state = HighlightedCodeState {
            code: CodeInput::Text("x".into()),
            path: Some("a.rs".into()),
            ..HighlightedCodeState::default()
        };
        assert_eq!(state.schedule_highlight(100.0), Some(100.0));
        assert_eq!(state.schedule_highlight(120.0), None);
        assert!(!state.trigger_scheduled_highlight(199.0));
        assert!(state.trigger_scheduled_highlight(200.0));
        assert_eq!(state.invalidate_and_schedule(500.0), Some(0.0));
        assert_eq!(state.schedule_highlight(520.0), None);
        let ticket = state.ticket;
        state.on_unmounted();
        assert!(state.unmounted);
        assert_ne!(ticket, state.ticket);
        assert_eq!(state.throttle_deadline, None);
    }
}
