//! Port of `packages/app-composer/src/runtime/createEditor.ts` (1019 lines).
//!
//! `createComposerEditor` is DOM-bound: it constructs a ProseMirror
//! `EditorView`, node views, DOM event handlers and the composer chrome
//! overlay. Rust keeps every decision it makes:
//!
//! * the node-view refresh/update guards and the clipboard-link parsing as
//!   plain functions over the composer model,
//! * [`ComposerEditorState`] with [`ComposerEditorHost`] for the view,
//!   [`ComposerOptionsHost`] for the option callbacks and
//!   [`ComposerBrowserHost`] for the pill/tooltip side effects,
//! * [`update_composer_chrome`] for the placeholder overlay logic, reusing the
//!   existing placeholder and work-mode layout ports.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use crate::prelude::*;

use crate::apps::desktop::src::main::diagnostics::track::uuid_v4_string;
use crate::packages::app_composer::src::features::attachment::clipboard::{
    parse_composer_clipboard_payload, resolve_composer_clipboard_mime,
};
use crate::packages::app_composer::src::features::attachment::entry::AttachmentEntry;
use crate::packages::app_composer::src::features::attachment::inventory::{
    AttachmentInventoryOperation, AttachmentInventoryState,
};
use crate::packages::app_composer::src::features::attachment::pill::{
    build_attachment_pill, AttachmentAttrs,
};
use crate::packages::app_composer::src::features::attachment::tooltip_resolver::{
    AttachmentTooltipInfo, AttachmentTooltipResolver, AttachmentTooltipResolverRegistry,
};
use crate::packages::app_composer::src::features::browser_reference::inventory::active_browser_reference_ids;
use crate::packages::app_composer::src::features::browser_reference::pill::{
    render_browser_reference_pill, BrowserReferenceAttrs,
};
use crate::packages::app_composer::src::features::browser_reference::tooltip::BrowserReferenceTooltipInfo;
use crate::packages::app_composer::src::features::link::url::{
    bound_link_label, parse_http_url, parse_single_http_url, LinkAttrs,
};
use crate::packages::app_composer::src::features::mention::pill::{
    build_mention_pill, truncate_mention_name, MentionAttrs,
};
use crate::packages::app_composer::src::features::pasted_text::pill::{
    build_pasted_text_pill, PastedTextAttrs, PastedTextMeta,
};
use crate::packages::app_composer::src::features::quote::pill::{
    build_quote_pill, PillSpec, QuoteAttrs,
};
use crate::packages::app_composer::src::model::command_text::may_start_with_slash_command;
use crate::packages::app_composer::src::model::documentCodec::{
    doc_to_text, text_to_doc_with, ComposerDocNode, InlineLinksCodecHost, TextToDocOptions,
};
use crate::packages::app_composer::src::model::inlineLinks::{
    degrade_foreign_attachment_links, link_bare_session_urls, submit_normalized_text,
    AttachmentKindSource,
};
use crate::packages::app_composer::src::model::positionMapping::{
    collect_skill_mentions, inline_run_end_offset, inline_run_start_offset, pos_to_text_offset,
    text_offset_to_pos, EditorState, PmDoc, PmInline, Selection, SkillMentionRef, Transaction,
};
use crate::packages::app_composer::src::model::schema::browser_reference_node;
use crate::packages::app_composer::src::model::snapshot::{
    composer_snapshot_document, create_composer_snapshot, parse_composer_snapshot,
    ComposerBrowserInput, ComposerDocumentSnapshot, ComposerNodeJson,
};
use crate::packages::app_composer::src::model::transactions::{
    build_attachment_insertion, build_attachment_with_text_insertion, build_mention_insertion,
    build_quote_insertion, build_text_range_replacement, pm_doc_text, replace_range_with,
};
use crate::packages::app_composer::src::model::wire_codec::{is_long_pasted_text, SESSION_LINK_PREFIX};
use crate::packages::app_composer::src::runtime::composer_placeholder::{
    command_argument_placeholder_anchor, composer_placeholder_anchor, composer_placeholder_layout,
    is_empty_composer_doc, ComposerPlaceholderBox, ComposerPlaceholderLayout,
    ComposerPlaceholderRect, PlaceholderLane, PlaceholderPrefixStyle,
};
use crate::packages::app_composer::src::runtime::editor_state_cache::EditorStateCache;
use crate::packages::app_composer::src::runtime::work_mode_pill::{
    work_mode_pill_layout, WorkModePillBox, WorkModePillLane, WorkModePillLayout, WorkModePillMetrics,
    WorkModePillRect,
};
use crate::packages::app_core::src::lib::browserReference::{
    parse_browser_capture, parse_browser_reference, BrowserCapture, BrowserReference,
};
use crate::packages::app_core::src::lib::slash_commands::{mode_command_for, normalize_slash_alias, SlashCommand};
use crate::packages::app_core::src::lib::source_mapped_text::{
    replace_with_source_map, source_offset_after, source_offset_at, trim_spans,
};

pub const TS_SOURCE: &str = "packages/app-composer/src/runtime/createEditor.ts";
pub const TS_LINES: usize = 1019;

pub const TS_FUNCTIONS: &[&str] = &["createComposerEditor"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("createComposerEditor", "function"),
];

/// `attributes` of the `EditorView` (role combobox and friends).
pub const EDITOR_ATTRIBUTES: &[(&str, &str)] = &[
    ("role", "combobox"),
    ("aria-autocomplete", "list"),
    ("aria-haspopup", "listbox"),
    ("aria-disabled", "false"),
    ("spellcheck", "false"),
    ("autocomplete", "off"),
];

pub fn editor_attributes() -> BTreeMap<&'static str, &'static str> {
    EDITOR_ATTRIBUTES.iter().copied().collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipboardLink {
    pub href: String,
    pub label: String,
}

// ---------------------------------------------------------------------------
// JS string helpers
// ---------------------------------------------------------------------------

fn is_js_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n'
            | '\u{0b}'
            | '\u{0c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// JS `String.prototype.trim`.
pub fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

/// JS `String.prototype.trimStart`.
pub fn js_trim_start(value: &str) -> &str {
    value.trim_start_matches(is_js_whitespace)
}

/// JS `String.prototype.trimEnd`.
pub fn js_trim_end(value: &str) -> &str {
    value.trim_end_matches(is_js_whitespace)
}

/// JS `.replace(/\s+/g, ' ')`: every whitespace run collapses to one space.
pub fn collapse_ws(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut pending_space = false;
    let mut started = false;
    for ch in value.chars() {
        if is_js_whitespace(ch) {
            if started {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
        started = true;
    }
    out
}

/// JS `text.replace(/\\r\\n?/g, '\\n')`.
pub fn normalize_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

/// UTF-16 length, the unit every JS offset uses.
pub fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

// ---------------------------------------------------------------------------
// Leading slash command analysis (app-core `analyzeLeadingSlashCommand`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommandRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeadingSlashCommandMatch {
    pub item: SlashCommand,
    pub command_range: CommandRange,
    pub argument_range: CommandRange,
    pub needs_argument_separator: bool,
}

/// `findLeadingCommand`: a whole-input mode command wins, otherwise the
/// `/cmd` prefix up to the first space. The start is a UTF-16 offset into the
/// text (JS string indices), so it is converted from the byte slice.
pub fn find_leading_command(text: &str) -> Option<(String, String, usize)> {
    let byte_start = text.len() - js_trim_start(text).len();
    let byte_end = js_trim_end(text).len();
    let start = utf16_len(&text[..byte_start]);
    let trimmed = &text[byte_start..byte_end];
    if mode_command_for(trimmed).is_some() {
        return Some((trimmed.to_string(), String::new(), start));
    }
    if !text.starts_with('/') {
        return None;
    }
    match text.find(' ') {
        None => Some((text.to_string(), String::new(), 0)),
        Some(space) => Some((text[..space].to_string(), text[space + 1..].to_string(), 0)),
    }
}

/// `analyzeLeadingSlashCommand(input, items)` over UTF-16 offsets.
pub fn analyze_leading_slash_command(
    input: &str,
    items: &[SlashCommand],
) -> Option<LeadingSlashCommandMatch> {
    let mapped = replace_with_source_map(input, &trim_spans(input));
    let (cmd, arg, found_start) = find_leading_command(&mapped.text)?;
    let canonical = normalize_slash_alias(&cmd);
    let item = items
        .iter()
        .find(|candidate| !candidate.is_skill && candidate.name == canonical)?
        .clone();
    if item.no_args && !js_trim(&arg).is_empty() {
        return None;
    }
    let command_start = source_offset_at(&mapped, found_start);
    let command_end = source_offset_after(&mapped, found_start + utf16_len(&cmd));
    let source_units: Vec<u16> = mapped.source.encode_utf16().collect();
    let mut argument_start = command_end;
    while source_units.get(argument_start) == Some(&(' ' as u16)) {
        argument_start += 1;
    }
    Some(LeadingSlashCommandMatch {
        item,
        command_range: CommandRange { start: command_start, end: command_end },
        argument_range: CommandRange { start: argument_start, end: source_units.len() },
        needs_argument_separator: argument_start == command_end,
    })
}

/// The argument text `docText(doc).slice(start, end)` selects.
pub fn command_argument_text(doc: &PmDoc, range: CommandRange) -> String {
    let text = pm_doc_text(doc);
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = range.start.min(units.len());
    let end = range.end.clamp(start, units.len());
    String::from_utf16_lossy(&units[start..end])
}

/// `leadingSlashCommand(state)`: disabled recognition or a doc that cannot
/// start a command yields null.
pub fn leading_slash_command(
    state: &EditorState,
    recognize_slash_commands: bool,
    slash_commands: &[SlashCommand],
) -> Option<LeadingSlashCommandMatch> {
    if !recognize_slash_commands || !may_start_with_slash_command(&pm_doc_text(&state.doc)) {
        return None;
    }
    let normalized = submit_normalized_text(&pm_doc_text(&state.doc));
    analyze_leading_slash_command(&normalized.text, slash_commands)
}

/// `hasCommandArgumentPlaceholder`: a matching command with an arg hint and
/// an empty argument.
pub fn has_command_argument_placeholder(
    state: &EditorState,
    recognize_slash_commands: bool,
    slash_commands: &[SlashCommand],
) -> bool {
    let Some(matched) = leading_slash_command(state, recognize_slash_commands, slash_commands) else {
        return false;
    };
    if !command_has_arg_hint(&matched.item) {
        return false;
    }
    js_trim(&command_argument_text(&state.doc, matched.argument_range)).is_empty()
}

/// `argHint` truthiness: the hint is a non-empty string.
fn command_has_arg_hint(item: &SlashCommand) -> bool {
    item.arg_hint.as_deref().is_some_and(|hint| !hint.is_empty())
}

// ---------------------------------------------------------------------------
// Clipboard link parsing
// ---------------------------------------------------------------------------

/// `parseUriListUrl`: exactly one non-comment line that is an http(s) URL.
pub fn parse_uri_list_url(raw: &str) -> Option<String> {
    let lines: Vec<&str> = raw
        .split('\n')
        .map(|line| js_trim(line.strip_suffix('\r').unwrap_or(line)))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    match lines.as_slice() {
        [line] if parse_http_url(line).is_some() => Some((*line).to_string()),
        _ => None,
    }
}

/// One text run of a parsed HTML fragment (the `DOMParser` result the TS reads).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HtmlNode {
    pub tag: String,
    pub href: Option<String>,
    pub text: String,
}

/// `parseHtmlLink` over an already parsed fragment: exactly one anchor with an
/// href, and the body's whole text equals the anchor's text.
pub fn parse_html_link(body: &[HtmlNode]) -> Option<ClipboardLink> {
    let anchors: Vec<&HtmlNode> = body.iter().filter(|node| node.tag == "a" && node.href.is_some()).collect();
    if anchors.len() != 1 {
        return None;
    }
    let anchor = anchors[0];
    let text = collapse_ws(&anchor.text);
    let body_text = collapse_ws(&body.iter().map(|node| node.text.as_str()).collect::<Vec<_>>().join(""));
    if body_text != text {
        return None;
    }
    let href = anchor.href.clone().unwrap_or_default();
    if parse_http_url(&href).is_none() {
        return None;
    }
    let label = if text.is_empty() || text == href { String::new() } else { text };
    Some(ClipboardLink { href, label })
}

/// `sameHttpHref`: equal strings, or both non-empty with equal parsed URLs.
/// `parseHttpUrl` keeps the raw href, so the comparison uses the normalized
/// components (`new URL(...).href` equality), with `/` as the default path.
pub fn same_http_href(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.is_empty() || b.is_empty() {
        return false;
    }
    match (parse_http_url(a), parse_http_url(b)) {
        (Some(left), Some(right)) => {
            left.protocol == right.protocol
                && left.hostname == right.hostname
                && left.port == right.port
                && left.pathname == right.pathname
                && left.search == right.search
                && left.hash == right.hash
        }
        _ => false,
    }
}

/// The `DataTransfer` reads `clipboardLinkData` performs.
#[derive(Clone, Copy)]
pub struct ClipboardData<'a> {
    pub plain: &'a str,
    pub uri_list: &'a str,
    pub html: &'a str,
    pub html_body: Option<&'a [HtmlNode]>,
}

/// `clipboardLinkData`: an HTML link wins when the plain text agrees, then a
/// single plain-text URL, then the URI list.
pub fn clipboard_link_data(data: Option<&ClipboardData<'_>>) -> Option<ClipboardLink> {
    let data = data?;
    let plain_trimmed = js_trim(data.plain);
    let plain_normalized = collapse_ws(data.plain);
    let uri_list = parse_uri_list_url(data.uri_list);
    let html_link = if data.html.is_empty() {
        None
    } else {
        data.html_body.and_then(parse_html_link)
    };
    if let Some(html_link) = &html_link {
        let plain_ok = plain_normalized.is_empty()
            || plain_normalized == html_link.label
            || same_http_href(plain_trimmed, &html_link.href);
        let uri_ok = uri_list
            .as_deref()
            .map(|uri| same_http_href(uri, &html_link.href))
            .unwrap_or(true);
        if plain_ok && uri_ok {
            return Some(html_link.clone());
        }
    }
    if parse_single_http_url(data.plain).is_some() {
        return Some(ClipboardLink { href: plain_trimmed.to_string(), label: String::new() });
    }
    uri_list.map(|href| ClipboardLink { href, label: String::new() })
}

// ---------------------------------------------------------------------------
// Node views
// ---------------------------------------------------------------------------

/// `BrowserReferenceNodeView`: Enter and Space open the reference.
pub fn browser_reference_opens_on_key(key: &str) -> bool {
    key == "Enter" || key == " "
}

/// `BrowserReferenceNodeView.update`: only the same node type updates.
pub fn browser_reference_update_allowed(current_type: &str, next_type: &str) -> bool {
    current_type == next_type
}

/// `BrowserReferenceNodeView.refresh` pill: the reference is looked up by id.
pub fn browser_reference_pill(
    attrs: &BrowserReferenceAttrs,
    lookup: &dyn Fn(&str) -> BrowserReferenceTooltipInfo,
) -> PillSpec {
    let info = lookup(&attrs.ref_id);
    let reference = info
        .reference
        .as_ref()
        .map(|reference| crate::packages::app_composer::src::features::browser_reference::pill::BrowserReference {
            comment: reference.comment.clone().filter(|comment| !comment.is_empty()),
        });
    render_browser_reference_pill(attrs, reference.as_ref())
}

/// `BrowserReferenceNodeView.refresh` tooltip: `{ label: attrs.label, ...lookup(id) }`.
pub fn browser_reference_tooltip_info(
    attrs: &BrowserReferenceAttrs,
    lookup: &dyn Fn(&str) -> BrowserReferenceTooltipInfo,
) -> BrowserReferenceTooltipInfo {
    let mut info = lookup(&attrs.ref_id);
    info.label = attrs.label.clone();
    info
}

/// `MentionNodeView`.
pub fn mention_pill(attrs: &MentionAttrs) -> PillSpec {
    build_mention_pill(attrs)
}

/// `QuoteNodeView`.
pub fn quote_pill(attrs: &QuoteAttrs) -> PillSpec {
    build_quote_pill(attrs)
}

/// `PastedTextNodeView`.
pub fn pasted_text_pill(attrs: &PastedTextAttrs, meta: Option<&PastedTextMeta>) -> PillSpec {
    build_pasted_text_pill(attrs, meta)
}

/// `AttachmentNodeView` pill.
pub fn attachment_pill(attrs: &AttachmentAttrs) -> PillSpec {
    build_attachment_pill(attrs)
}

/// `AttachmentNodeView.refresh` aria label: only a comment sets it.
pub fn attachment_aria_label(comment: &str, display_name: &str) -> Option<String> {
    if comment.is_empty() {
        return None;
    }
    Some(format!("{}\n{}", display_name, comment))
}

/// `AttachmentNodeView.refresh` name label.
pub fn attachment_name_label(display_name: &str) -> String {
    truncate_mention_name(display_name)
}

/// `AttachmentNodeView.update`: type, attId and kind must match, and the
/// comment must be unchanged.
pub fn attachment_update_allowed(
    current_type: &str,
    next_type: &str,
    current_att_id: &str,
    next_att_id: &str,
    current_kind: &str,
    next_kind: &str,
    current_comment: &str,
    next_comment: &str,
) -> bool {
    current_type == next_type
        && current_att_id == next_att_id
        && current_kind == next_kind
        && current_comment == next_comment
}

/// `AttachmentNodeView.ignoreMutation`: everything but selection events.
pub fn attachment_ignores_mutation(mutation_type: &str) -> bool {
    mutation_type != "selection"
}

/// `LinkNodeView.update`: only the same node type updates.
pub fn link_update_allowed(current_type: &str, next_type: &str) -> bool {
    current_type == next_type
}

/// `LinkNodeView.ignoreMutation` always ignores.
pub fn link_ignores_mutation() -> bool {
    true
}

// ---------------------------------------------------------------------------
// Chrome (placeholder + work-mode pill overlay)
// ---------------------------------------------------------------------------

/// The `WorkModePillSpec` the chrome lays out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkModePillSpec {
    pub mode: String,
    pub label: String,
    pub dismiss_label: String,
}

/// Measured geometry of the host, the first paragraph and the work-mode pill.
#[derive(Clone, Debug, PartialEq)]
pub struct ChromeMetrics {
    pub host: ComposerPlaceholderRect,
    pub paragraph: Option<ComposerPlaceholderRect>,
    pub scroll: ComposerPlaceholderRect,
    pub client_width: f64,
    pub pill_box: Option<WorkModePillBox>,
    pub pill_margin_left: f64,
    pub pill_margin_right: f64,
    pub pill_margin_top: f64,
    pub pill_margin_bottom: f64,
    pub pill_lane: WorkModePillLane,
    /// `view.coordsAtPos(textOffsetToPos(doc, argumentRange.end))`.
    pub caret: ComposerPlaceholderBox,
    /// `parseFloat(getComputedStyle(paragraph).lineHeight)`.
    pub line_height: f64,
}

/// Explicit `Default` because the placeholder rect/box and lane types do not
/// derive it.
impl Default for ChromeMetrics {
    fn default() -> Self {
        Self {
            host: ComposerPlaceholderRect { left: 0.0, top: 0.0 },
            paragraph: None,
            scroll: ComposerPlaceholderRect { left: 0.0, top: 0.0 },
            client_width: 0.0,
            pill_box: None,
            pill_margin_left: 0.0,
            pill_margin_right: 0.0,
            pill_margin_top: 0.0,
            pill_margin_bottom: 0.0,
            pill_lane: WorkModePillLane::Inline,
            caret: ComposerPlaceholderBox { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 },
            line_height: 0.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChromeResult {
    pub pill_layout: Option<WorkModePillLayout>,
    pub clear_work_mode_reserves: bool,
    pub placeholder: Option<ComposerPlaceholderLayout>,
    pub placeholder_hidden: bool,
    pub placeholder_text: Option<String>,
    pub command_argument: bool,
    pub needs_separator: bool,
}

fn empty_doc(state: &EditorState) -> bool {
    is_empty_composer_doc(
        state.doc.paragraphs.len(),
        state.doc.paragraphs.first().map(|paragraph| paragraph.content_size() as usize).unwrap_or(0),
    )
}

/// `updateComposerChrome`: lays out the work-mode pill and the placeholder
/// overlay from measured geometry.
pub fn update_composer_chrome(
    state: &EditorState,
    recognize_slash_commands: bool,
    slash_commands: &[SlashCommand],
    has_placeholder_element: bool,
    placeholder_text: &str,
    placeholder_allow_whitespace: bool,
    has_work_mode_pill: bool,
    metrics: &ChromeMetrics,
) -> ChromeResult {
    let command_match = leading_slash_command(state, recognize_slash_commands, slash_commands);
    let doc_text = pm_doc_text(&state.doc);
    let command_has_argument = command_match
        .as_ref()
        .map(|matched| !js_trim(&command_argument_text(&state.doc, matched.argument_range)).is_empty())
        .unwrap_or(false);
    let command_hint = match &command_match {
        Some(matched) if command_has_arg_hint(&matched.item) && !command_has_argument => placeholder_text.to_string(),
        _ => String::new(),
    };
    let command_placeholder_visible = has_placeholder_element && !command_hint.is_empty();
    let empty_document = empty_doc(state)
        || (placeholder_allow_whitespace && js_trim(&doc_text).is_empty());
    let empty_placeholder_visible =
        has_placeholder_element && !placeholder_text.is_empty() && empty_document;
    let placeholder_visible = command_placeholder_visible || empty_placeholder_visible;

    let nothing_visible = ChromeResult {
        pill_layout: None,
        clear_work_mode_reserves: true,
        placeholder: None,
        placeholder_hidden: true,
        placeholder_text: None,
        command_argument: false,
        needs_separator: false,
    };
    if !has_work_mode_pill && !placeholder_visible {
        return nothing_visible;
    }
    let Some(paragraph) = metrics.paragraph else {
        return nothing_visible;
    };

    let pill_layout = match (has_work_mode_pill, &metrics.pill_box) {
        (true, Some(pill_box)) => Some(work_mode_pill_layout(
            WorkModePillRect { left: paragraph.left, top: paragraph.top },
            WorkModePillRect { left: metrics.host.left, top: metrics.host.top },
            WorkModePillRect { left: metrics.scroll.left, top: metrics.scroll.top },
            WorkModePillMetrics {
                width: pill_box.right - pill_box.left,
                height: pill_box.bottom - pill_box.top,
                margin_left: metrics.pill_margin_left,
                margin_right: metrics.pill_margin_right,
                margin_top: metrics.pill_margin_top,
                margin_bottom: metrics.pill_margin_bottom,
                lane: metrics.pill_lane,
            },
        )),
        _ => None,
    };

    let placeholder_anchor = if command_placeholder_visible {
        if command_match.is_some() {
            command_argument_placeholder_anchor(metrics.caret, metrics.line_height)
        } else {
            composer_placeholder_anchor(paragraph, None, None)
        }
    } else {
        composer_placeholder_anchor(
            paragraph,
            pill_layout.as_ref().map(|layout| ComposerPlaceholderBox {
                left: layout.bounds.left,
                top: layout.bounds.top,
                right: layout.bounds.right,
                bottom: layout.bounds.bottom,
            }),
            pill_layout.as_ref().map(|_| PlaceholderPrefixStyle {
                lane: match metrics.pill_lane {
                    WorkModePillLane::Inline => PlaceholderLane::Inline,
                    WorkModePillLane::Block => PlaceholderLane::Block,
                },
                margin_right: metrics.pill_margin_right,
                margin_bottom: metrics.pill_margin_bottom,
            }),
        )
    };
    let placeholder = if placeholder_visible {
        Some(composer_placeholder_layout(
            placeholder_anchor,
            metrics.host,
            metrics.scroll,
            metrics.client_width,
        ))
    } else {
        None
    };

    ChromeResult {
        clear_work_mode_reserves: pill_layout.is_none(),
        pill_layout,
        placeholder_hidden: !placeholder_visible,
        placeholder_text: if placeholder.is_some() {
            Some(if command_placeholder_visible { command_hint } else { placeholder_text.to_string() })
        } else {
            None
        },
        command_argument: placeholder.is_some() && command_placeholder_visible,
        needs_separator: placeholder.is_some()
            && command_placeholder_visible
            && command_match.as_ref().map(|matched| matched.needs_argument_separator).unwrap_or(false),
        placeholder,
    }
}

// ---------------------------------------------------------------------------
// Attachment inventory helpers used by the editor API
// ---------------------------------------------------------------------------

/// Inventory facts the attachment API reads from the plugin state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachmentInventoryView {
    pub ordered_ids: Vec<String>,
    pub active_ids: BTreeSet<String>,
    pub ref_counts: BTreeMap<String, usize>,
}

impl AttachmentInventoryView {
    pub fn from_state(state: &AttachmentInventoryState) -> Self {
        Self {
            ordered_ids: state.ordered_ids.clone(),
            active_ids: state.active_ids.clone(),
            ref_counts: state.ref_counts.clone(),
        }
    }

    /// The `activate` operation applied by the inventory plugin.
    fn activate(&mut self, att_id: &str) {
        if self.active_ids.insert(att_id.to_string()) {
            self.ordered_ids.push(att_id.to_string());
        }
    }
}

/// `activateAttachmentStep`: an explicit index clamps to `[0, len]`
/// (`Math.max(0, Math.trunc(index))`; the inventory insert clamps to len); the
/// default index is the end of the list.
pub fn activate_attachment_index(requested: Option<i64>, ordered_len: usize) -> usize {
    match requested {
        None => ordered_len,
        Some(index) => (index.max(0) as usize).min(ordered_len),
    }
}

/// `reorderAttachmentStep`: null when the item is absent or the destination
/// equals its current index; the destination clamps to `[0, len - 1]`.
pub fn reorder_attachment_target(ordered_ids: &[String], att_id: &str, to: i64) -> Option<(usize, usize)> {
    let from = ordered_ids.iter().position(|id| id == att_id)?;
    // TS `clampIndex(index, length)` = max(0, min(trunc(index), length)).
    let length = ordered_ids.len();
    let destination = to.min(length.saturating_sub(1) as i64).max(0) as usize;
    if from == destination {
        return None;
    }
    Some((from, destination))
}

/// `insertAttachmentsTransaction` duplicate-image guard.
pub fn duplicate_image_reference(reference: bool, kind: &str, ref_count: usize) -> bool {
    reference && kind == "image" && ref_count > 0
}

/// `attachmentReferencePositions`: every attachment node with the attId, as
/// `{ from, to }` ProseMirror ranges in document order.
pub fn attachment_reference_positions(doc: &PmDoc, att_id: &str) -> Vec<(i64, i64)> {
    let mut positions = Vec::new();
    let mut para_start = 0i64;
    for paragraph in &doc.paragraphs {
        let mut child_start = para_start + 1;
        for child in &paragraph.children {
            if let PmInline::Attachment { att_id: id, .. } = child {
                if id == att_id {
                    positions.push((child_start, child_start + child.node_size()));
                }
            }
            child_start += child.node_size();
        }
        para_start += paragraph.node_size();
    }
    positions
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentInsertItem {
    pub attrs: Value,
    pub pos: Option<i64>,
    pub range: Option<CommandRange>,
    pub reference: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachmentInsertAction {
    /// `buildAttachmentInsertion` replaced the range (plus an activation).
    Insert { transaction: Transaction, activate: Option<AttachmentInventoryOperation> },
    /// A duplicate image reference: the selected range is deleted instead.
    DeleteDuplicate { from: i64, to: i64, activate: Option<AttachmentInventoryOperation> },
    /// Only the inventory activation ran.
    Activate(AttachmentInventoryOperation),
    /// `tr.steps.length === 0`: nothing for this item.
    Skip,
}

impl AttachmentInsertAction {
    /// The document after this action is applied to `base`.
    pub fn applied_doc(&self, base: &PmDoc) -> PmDoc {
        match self {
            Self::Insert { transaction, .. } => transaction.doc.clone(),
            Self::DeleteDuplicate { from, to, .. } => replace_range_with(base, *from, *to, Vec::new()).0,
            Self::Activate(_) | Self::Skip => base.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentInsertPlan {
    pub actions: Vec<AttachmentInsertAction>,
    pub selection: Option<Selection>,
    pub scroll_into_view: bool,
}

/// Attachment ref counts of a document, as the inventory plugin recomputes
/// them from the doc after each transaction.
pub fn doc_attachment_ref_counts(doc: &PmDoc) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for paragraph in &doc.paragraphs {
        for child in &paragraph.children {
            if let PmInline::Attachment { att_id, .. } = child {
                *counts.entry(att_id.clone()).or_insert(0) += 1;
            }
        }
    }
    counts
}

/// `insertAttachmentsTransaction` decision loop: each item inserts (or
/// deletes a duplicate image), activates a new attachment and updates the
/// working state; None when nothing applies.
pub fn plan_insert_attachments(
    state: &EditorState,
    items: &[AttachmentInsertItem],
    inventory: &mut dyn FnMut(&EditorState) -> AttachmentInventoryView,
) -> Option<AttachmentInsertPlan> {
    if items.is_empty() {
        return None;
    }
    let mut working = state.clone();
    let mut inventory_state = inventory(&working);
    let mut plan = AttachmentInsertPlan::default();
    for item in items {
        let range = item.range.or_else(|| item.pos.map(|pos| CommandRange { start: pos.max(0) as usize, end: pos.max(0) as usize }));
        let att_id = item.attrs.get("attId").and_then(Value::as_str).unwrap_or("").to_string();
        let kind = item.attrs.get("kind").and_then(Value::as_str).unwrap_or("");
        let ref_count = inventory_state.ref_counts.get(&att_id).copied().unwrap_or(0);
        let duplicate = duplicate_image_reference(item.reference, kind, ref_count);
        let activation = if inventory_state.active_ids.contains(&att_id) {
            None
        } else {
            Some(AttachmentInventoryOperation::Activate {
                att_id: att_id.clone(),
                index: inventory_state.ordered_ids.len(),
            })
        };

        let mut transaction = if item.reference && !duplicate {
            Some(build_attachment_insertion(&working, &item.attrs, range.map(|range| (range.start as i64, range.end as i64))))
        } else {
            None
        };
        let mut deletion: Option<(i64, i64)> = None;
        if duplicate {
            if let Some(range) = range {
                if range.end > range.start {
                    let from = text_offset_to_pos(&working.doc, range.start as i64);
                    let to = text_offset_to_pos(&working.doc, range.end as i64);
                    deletion = Some((from, to));
                    if let Some(transaction) = transaction.as_mut() {
                        let (doc, _) = replace_range_with(&transaction.doc, from, to, Vec::new());
                        transaction.doc = doc;
                    }
                }
            }
        }

        let action = match transaction {
            Some(transaction) => {
                working.doc = transaction.doc.clone();
                working.selection = transaction.selection.clone();
                if let Some(AttachmentInventoryOperation::Activate { att_id, .. }) = &activation {
                    inventory_state.active_ids.insert(att_id.clone());
                    inventory_state.ordered_ids.push(att_id.clone());
                }
                inventory_state.ref_counts = doc_attachment_ref_counts(&working.doc);
                plan.selection = Some(transaction.selection.clone());
                AttachmentInsertAction::Insert { transaction, activate: activation }
            }
            None => match deletion {
                Some((from, to)) => {
                    let (doc, caret) = replace_range_with(&working.doc, from, to, Vec::new());
                    working.doc = doc;
                    working.selection = Selection { anchor: caret, head: caret };
                    if let Some(AttachmentInventoryOperation::Activate { att_id, .. }) = &activation {
                        inventory_state.active_ids.insert(att_id.clone());
                        inventory_state.ordered_ids.push(att_id.clone());
                    }
                    inventory_state.ref_counts = doc_attachment_ref_counts(&working.doc);
                    plan.selection = Some(working.selection.clone());
                    AttachmentInsertAction::DeleteDuplicate { from, to, activate: activation }
                }
                None => match activation {
                    Some(operation) => {
                        if let AttachmentInventoryOperation::Activate { att_id, .. } = &operation {
                            inventory_state.active_ids.insert(att_id.clone());
                            inventory_state.ordered_ids.push(att_id.clone());
                        }
                        plan.selection = Some(working.selection.clone());
                        AttachmentInsertAction::Activate(operation)
                    }
                    None => AttachmentInsertAction::Skip,
                },
            },
        };
        plan.actions.push(action);
    }
    if plan.selection.is_none() {
        return None;
    }
    plan.scroll_into_view = true;
    Some(plan)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeactivateAttachmentPlan {
    pub operation: AttachmentInventoryOperation,
    pub deletions: Vec<(i64, i64)>,
    pub scroll_into_view: bool,
}

/// `deactivateAttachmentTransaction`: the deactivation step plus reverse
/// reference deletions.
pub fn plan_deactivate_attachment(
    doc: &PmDoc,
    inventory: &AttachmentInventoryView,
    att_id: &str,
) -> Option<DeactivateAttachmentPlan> {
    let index = inventory.ordered_ids.iter().position(|id| id == att_id)?;
    let mut deletions = attachment_reference_positions(doc, att_id);
    deletions.reverse();
    Some(DeactivateAttachmentPlan {
        operation: AttachmentInventoryOperation::Deactivate { att_id: att_id.to_string(), index },
        deletions,
        scroll_into_view: true,
    })
}

/// `removeAttachmentReferencesTransaction`: None when no reference exists.
pub fn plan_remove_attachment_references(doc: &PmDoc, att_id: &str) -> Option<Vec<(i64, i64)>> {
    let mut deletions = attachment_reference_positions(doc, att_id);
    if deletions.is_empty() {
        return None;
    }
    deletions.reverse();
    Some(deletions)
}

// ---------------------------------------------------------------------------
// Browser reference JSON inventory
// ---------------------------------------------------------------------------

/// `Map` semantics for a list of records keyed by their `id` field: insertion
/// order, replacement keeps the original position.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserInventoryJson {
    pub references: Vec<Value>,
    pub captures: Vec<Value>,
}

fn record_id(value: &Value) -> &str {
    value.get("id").and_then(Value::as_str).unwrap_or("")
}

fn map_get<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter().find(|value| record_id(value) == id)
}

fn map_upsert(list: &mut Vec<Value>, value: Value) {
    let id = record_id(&value).to_string();
    if let Some(existing) = list.iter_mut().find(|existing| record_id(existing) == id) {
        *existing = value;
        return;
    }
    list.push(value);
}

impl BrowserInventoryJson {
    pub fn reference(&self, id: &str) -> Option<&Value> {
        map_get(&self.references, id)
    }

    pub fn capture(&self, id: &str) -> Option<&Value> {
        map_get(&self.captures, id)
    }

    pub fn upsert_reference(&mut self, value: Value) {
        map_upsert(&mut self.references, value);
    }

    pub fn upsert_capture(&mut self, value: Value) {
        map_upsert(&mut self.captures, value);
    }

    pub fn remove_reference(&mut self, id: &str) {
        self.references.retain(|value| record_id(value) != id);
    }

    pub fn remove_capture(&mut self, id: &str) {
        self.captures.retain(|value| record_id(value) != id);
    }
}

/// `referenceData(state)`: every reference and capture of the inventory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReferenceData {
    pub references: Vec<Value>,
    pub captures: Vec<Value>,
}

pub fn reference_data(inventory: &BrowserInventoryJson) -> ReferenceData {
    ReferenceData { references: inventory.references.clone(), captures: inventory.captures.clone() }
}

/// `JSON.stringify(capture)` for the normalized record: the fields
/// `parseBrowserCapture` returns, in its declaration order.
fn capture_record_json(capture: &BrowserCapture) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("version".into(), json!(1));
    out.insert("id".into(), json!(capture.id));
    if let Some(binding) = &capture.binding_id {
        out.insert("bindingId".into(), json!(binding));
    }
    out.insert("ordinal".into(), json!(capture.ordinal));
    out.insert("label".into(), json!(capture.label));
    out.insert("capturedAt".into(), json!(capture.captured_at));
    out.insert("page".into(), json!({ "url": capture.page.url, "title": capture.page.title }));
    out.insert("target".into(), capture_target_json(&capture.target));
    out.insert(
        "viewport".into(),
        json!({
            "width": capture.viewport.width,
            "height": capture.viewport.height,
            "scrollX": capture.viewport.scroll_x,
            "scrollY": capture.viewport.scroll_y,
            "zoomFactor": capture.viewport.zoom_factor,
            "devicePixelRatio": capture.viewport.device_pixel_ratio,
        }),
    );
    if let Some(screenshot) = &capture.screenshot {
        out.insert(
            "screenshot".into(),
            json!({
                "attachmentId": screenshot.attachment_id,
                "crop": rect_json(&screenshot.crop),
                "pixelWidth": screenshot.pixel_width,
                "pixelHeight": screenshot.pixel_height,
            }),
        );
    }
    Value::Object(out)
}

fn rect_json(rect: &crate::packages::app_core::src::lib::browserReference::BrowserCaptureRect) -> Value {
    json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
}

fn capture_target_json(target: &crate::packages::app_core::src::lib::browserReference::BrowserCaptureTarget) -> Value {
    use crate::packages::app_core::src::lib::browserReference::BrowserCaptureTarget;
    match target {
        BrowserCaptureTarget::Region { bounds } => json!({ "kind": "region", "bounds": rect_json(bounds) }),
        BrowserCaptureTarget::Element {
            tag_name,
            attributes,
            attributes_truncated,
            role,
            accessible_name,
            text,
            locator,
            bounds,
        } => {
            let mut out = serde_json::Map::new();
            out.insert("kind".into(), json!("element"));
            if let Some(attributes) = attributes {
                out.insert("attributes".into(), Value::Object(attributes.clone()));
            }
            if let Some(truncated) = attributes_truncated {
                out.insert("attributesTruncated".into(), json!(truncated));
            }
            out.insert("tagName".into(), json!(tag_name));
            if let Some(role) = role {
                out.insert("role".into(), json!(role));
            }
            if let Some(accessible_name) = accessible_name {
                out.insert("accessibleName".into(), json!(accessible_name));
            }
            if let Some(text) = text {
                out.insert("text".into(), json!(text));
            }
            if let Some(locator) = locator {
                let mut locator_json = serde_json::Map::new();
                if let Some(xpath) = &locator.xpath {
                    locator_json.insert("xpath".into(), json!(xpath));
                }
                if let Some(selector) = &locator.selector {
                    locator_json.insert("selector".into(), json!(selector));
                }
                if let Some(frame_path) = &locator.frame_path {
                    locator_json.insert("framePath".into(), json!(frame_path));
                }
                out.insert("locator".into(), Value::Object(locator_json));
            }
            out.insert("bounds".into(), rect_json(bounds));
            Value::Object(out)
        }
    }
}

/// `{ id, captureId, comment, includeScreenshot }`: JSON.stringify omits
/// undefined fields.
fn browser_reference_json(reference: &BrowserReference) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("id".into(), Value::String(reference.id.clone()));
    out.insert("captureId".into(), Value::String(reference.capture_id.clone()));
    if let Some(comment) = &reference.comment {
        out.insert("comment".into(), Value::String(comment.clone()));
    }
    if let Some(include) = reference.include_screenshot {
        out.insert("includeScreenshot".into(), Value::Bool(include));
    }
    Value::Object(out)
}

/// A snapshot-port reference converted to the lib port's record.
fn browser_reference_from_snapshot(
    reference: &crate::packages::app_core::src::browserReference::BrowserReference,
) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("id".into(), Value::String(reference.id.clone()));
    out.insert("captureId".into(), Value::String(reference.captureId.clone()));
    if !reference.comment.is_empty() {
        out.insert("comment".into(), Value::String(reference.comment.clone()));
    }
    out.insert("includeScreenshot".into(), Value::Bool(reference.includeScreenshot));
    Value::Object(out)
}

/// A snapshot-port capture converted to the lib port's record.
fn capture_from_snapshot(capture: &crate::packages::app_core::src::browserReference::BrowserCapture) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("version".into(), json!(1));
    out.insert("id".into(), json!(capture.id));
    if !capture.bindingId.is_empty() {
        out.insert("bindingId".into(), json!(capture.bindingId));
    }
    out.insert("ordinal".into(), json!(capture.ordinal));
    out.insert("label".into(), json!(capture.label));
    out.insert("capturedAt".into(), json!(capture.capturedAt));
    out.insert("page".into(), capture.page.clone());
    out.insert("target".into(), capture.target.clone());
    out.insert(
        "viewport".into(),
        json!({
            "width": capture.width,
            "height": capture.height,
            "scrollX": capture.scrollX,
            "scrollY": capture.scrollY,
            "zoomFactor": capture.zoomFactor,
            "devicePixelRatio": capture.devicePixelRatio,
        }),
    );
    if capture.screenshot.is_object() {
        out.insert("screenshot".into(), capture.screenshot.clone());
    }
    Value::Object(out)
}

/// `JSON.stringify` of an object, with sorted keys so equal records compare equal.
fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let entries: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", Value::String(key.clone()), canonical_json(&map[key])))
                .collect();
            format!("{{{}}}", entries.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(canonical_json).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserInsertPlan {
    pub from: i64,
    pub to: i64,
    pub ref_id: String,
    pub label: String,
    pub reference: Value,
    pub capture: Option<Value>,
    pub caret: i64,
    pub scroll_into_view: bool,
    pub add_to_history: bool,
}

/// `insertBrowserReferenceTransaction` up to the dispatch: identity guards,
/// normalized records, mapped range, pill + trailing space and the caret.
pub fn plan_insert_browser_reference(
    state: &EditorState,
    inventory: &BrowserInventoryJson,
    capture_json: &Value,
    reference_json: &Value,
    range: Option<CommandRange>,
) -> Result<BrowserInsertPlan, &'static str> {
    let capture = parse_browser_capture(capture_json).ok_or("Invalid browser reference data")?;
    let reference = parse_browser_reference(reference_json).ok_or("Invalid browser reference data")?;
    let capture_id = capture.id.as_str();
    let reference_id = reference.id.as_str();
    if reference.capture_id != capture_id || inventory.reference(reference_id).is_some() {
        return Err("Invalid browser reference identity");
    }
    let existing = inventory.capture(capture_id);
    if let Some(existing) = existing {
        let existing_normalized = parse_browser_capture(existing).map(|parsed| canonical_json(&capture_record_json(&parsed)));
        if existing_normalized != Some(canonical_json(&capture_record_json(&capture))) {
            return Err("Browser capture is immutable");
        }
    }
    let (from, to) = match range {
        None => (state.selection.from(), state.selection.to()),
        Some(range) => (
            text_offset_to_pos(&state.doc, range.start as i64),
            text_offset_to_pos(&state.doc, range.end as i64),
        ),
    };
    Ok(BrowserInsertPlan {
        from,
        to,
        ref_id: reference_id.to_string(),
        label: capture.label.clone(),
        reference: browser_reference_json(&reference),
        // The pill node's `nodeSize` is 1 and the trailing text adds 1.
        caret: from + 2,
        capture: if existing.is_none() { Some(capture_record_json(&capture)) } else { None },
        scroll_into_view: true,
        add_to_history: false,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReferenceUpdate {
    pub before: Value,
    pub after: Value,
}

/// `updateBrowserReferenceTransaction`: None when missing/inactive or when
/// nothing changes; Err for an over-long comment.
pub fn plan_update_browser_reference(
    inventory: &BrowserInventoryJson,
    doc: &PmDoc,
    id: &str,
    comment: &str,
    include_screenshot: Option<bool>,
) -> Result<Option<BrowserReferenceUpdate>, &'static str> {
    let Some(before) = inventory.reference(id) else {
        return Ok(None);
    };
    if !active_browser_reference_ids(doc).contains(id) {
        return Ok(None);
    }
    let capture_id = before.get("captureId").and_then(Value::as_str).unwrap_or("");
    let is_region = inventory
        .capture(capture_id)
        .map(|capture| capture.get("target").and_then(|target| target.get("kind")).and_then(Value::as_str) == Some("region"))
        .unwrap_or(false);
    // `includeScreenshot ?? before.includeScreenshot` is boolean-or-undefined.
    let before_include = before.get("includeScreenshot").and_then(Value::as_bool);
    let include = if is_region { true } else { include_screenshot.or(before_include).unwrap_or(true) };
    let before_comment = before.get("comment").and_then(Value::as_str).unwrap_or("");
    // `(before.includeScreenshot !== false) === (include !== false)`.
    if before_comment == comment && (before_include != Some(false)) == (include != false) {
        return Ok(None);
    }
    if utf16_len(comment) > 10_000 {
        return Err("Browser reference comment is too long");
    }
    let mut after = before.clone();
    if let Some(record) = after.as_object_mut() {
        if comment.is_empty() {
            record.remove("comment");
        } else {
            record.insert("comment".into(), Value::String(comment.to_string()));
        }
        record.insert("includeScreenshot".into(), Value::Bool(include));
    }
    Ok(Some(BrowserReferenceUpdate { before: before.clone(), after }))
}

// ---------------------------------------------------------------------------
// Hosts
// ---------------------------------------------------------------------------

/// The `EditorView` side of the editor.
pub trait ComposerEditorHost {
    fn state(&self) -> EditorState;
    fn update_state(&mut self, state: EditorState);
    fn dispatch(&mut self, transaction: Transaction);
    /// `state.tr` from the current state.
    fn transaction(&mut self) -> Transaction;
    /// `state.reconfigure({ plugins: view.state.plugins })`.
    fn reconfigure(&mut self, state: EditorState) -> EditorState;
    fn focus(&mut self);
    fn set_editable(&mut self, editable: bool);
    fn set_aria_disabled(&mut self, disabled: bool);
    /// `view.coordsAtPos(pos)`.
    fn coords_at_pos(&mut self, pos: i64) -> Option<ComposerPlaceholderBox>;
    /// `view.posAtCoords(coords)`.
    fn pos_at_coords(&mut self, left: f64, top: f64) -> Option<i64>;
    fn add_composition_listeners(&mut self);
    fn remove_composition_listeners(&mut self);
    fn destroy(&mut self);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopComposerHistoryState {
    pub state: EditorState,
    pub inventory: AttachmentInventoryState,
    pub browser_inventory: BrowserInventoryJson,
}

#[derive(Default)]
pub struct DesktopComposerEditorHost {
    pub state: EditorState,
    pub inventory: AttachmentInventoryState,
    pub browser_inventory: BrowserInventoryJson,
    pub editable: bool,
    pub aria_disabled: bool,
    pub focused: bool,
    pub destroyed: bool,
    pub composition_listeners: bool,
    pub history: Vec<DesktopComposerHistoryState>,
    pub redo_history: Vec<DesktopComposerHistoryState>,
    pub position_boxes: Vec<(i64, ComposerPlaceholderBox)>,
}

impl DesktopComposerEditorHost {
    pub fn history_state(&self) -> DesktopComposerHistoryState {
        DesktopComposerHistoryState { state: self.state.clone(), inventory: self.inventory.clone(), browser_inventory: self.browser_inventory.clone() }
    }

    pub fn restore_history_state(&mut self, state: DesktopComposerHistoryState) {
        self.state = state.state;
        self.inventory = state.inventory;
        self.browser_inventory = state.browser_inventory;
    }

    pub fn apply_transaction(&mut self, transaction: Transaction, operations: &[AttachmentInventoryOperation], resource_revision: bool) {
        use crate::packages::app_composer::src::features::attachment::inventory::{
            AttachmentDocNode, apply_attachment_inventory_update, removed_non_media_attachments,
        };
        if self.destroyed { return; }
        let old_doc = AttachmentDocNode::from_document(&self.state.doc);
        let new_doc = AttachmentDocNode::from_document(&transaction.doc);
        let mut inventory = apply_attachment_inventory_update(&self.inventory, operations, resource_revision, &new_doc);
        let appended = removed_non_media_attachments(&inventory, &old_doc, &new_doc);
        inventory = apply_attachment_inventory_update(&inventory, &appended, false, &new_doc);
        if self.state.doc != transaction.doc || inventory.ordered_ids != self.inventory.ordered_ids {
            self.history.push(self.history_state());
            if self.history.len() > 100 { self.history.remove(0); }
            self.redo_history.clear();
        }
        self.state = EditorState { doc: transaction.doc, selection: transaction.selection };
        self.inventory = inventory;
    }

    pub fn run_history(&mut self, command: &str) -> bool {
        if self.destroyed { return false; }
        let previous = match command {
            "undo" => self.history.pop(),
            "redo" => self.redo_history.pop(),
            _ => return false,
        };
        let Some(previous) = previous else { return false; };
        let current = self.history_state();
        if command == "undo" { self.redo_history.push(current); } else { self.history.push(current); }
        self.restore_history_state(previous);
        true
    }
}

impl ComposerEditorHost for DesktopComposerEditorHost {
    fn state(&self) -> EditorState { self.state.clone() }
    fn update_state(&mut self, state: EditorState) { self.state = state; }
    fn dispatch(&mut self, transaction: Transaction) {
        self.apply_transaction(transaction, &[], false);
    }
    fn transaction(&mut self) -> Transaction {
        Transaction {
            doc: self.state.doc.clone(),
            selection: self.state.selection.clone(),
            scroll_into_view: false,
        }
    }
    fn reconfigure(&mut self, state: EditorState) -> EditorState { state }
    fn focus(&mut self) { self.focused = true; }
    fn set_editable(&mut self, editable: bool) { self.editable = editable; }
    fn set_aria_disabled(&mut self, disabled: bool) { self.aria_disabled = disabled; }
    fn coords_at_pos(&mut self, pos: i64) -> Option<ComposerPlaceholderBox> {
        self.position_boxes.iter().find(|(position, _)| *position == pos).map(|(_, bounds)| bounds.clone())
    }
    fn pos_at_coords(&mut self, left: f64, top: f64) -> Option<i64> {
        self.position_boxes.iter().filter(|(_, bounds)| top >= bounds.top && top <= bounds.bottom)
            .min_by(|(_, a), (_, b)| (left - a.left).abs().total_cmp(&(left - b.left).abs())).map(|(position, _)| *position)
    }
    fn add_composition_listeners(&mut self) { self.composition_listeners = true; }
    fn remove_composition_listeners(&mut self) { self.composition_listeners = false; }
    fn destroy(&mut self) {
        self.destroyed = true;
        self.composition_listeners = false;
        self.history.clear();
        self.redo_history.clear();
        self.position_boxes.clear();
    }
}

/// `ComposerEditorOptions` callbacks and services.
pub trait ComposerOptionsHost {
    fn on_change(&mut self, text: &str);
    fn on_snapshot_change(&mut self);
    fn on_browser_references_change(&mut self);
    fn on_browser_reference_open(&mut self, ref_id: &str, anchor: u64);
    fn handle_key_down(&mut self, key: &str) -> bool;
    fn on_blur(&mut self);
    fn on_work_mode_dismiss(&mut self);
    fn on_composition_start(&mut self);
    fn on_composition_end(&mut self);
    fn resolve_link_title(&mut self, href: &str) -> Option<String>;
    /// `sessionLinks.enabled?.() !== false`.
    fn session_links_enabled(&mut self) -> bool;
    fn session_link_title(&mut self, session_id: &str) -> Option<String>;
    fn load_session_link_title(&mut self, session_id: &str) -> Option<String>;
    /// `options.attachments.onInventoryChange`; the host owns the plugin state
    /// the TS passes as the argument.
    fn on_inventory_change(&mut self);
    fn reference_name(&mut self, entry: &AttachmentEntry) -> Option<String> {
        let _ = entry;
        None
    }
    fn upsert_entry(&mut self, entry: AttachmentEntry) {
        let _ = entry;
    }
    fn patch_entry(&mut self, att_id: &str, patch: &mut dyn FnMut(&mut AttachmentEntry)) {
        let _ = (att_id, patch);
    }
    fn subscribe_inventory(&mut self) -> Option<Box<dyn Fn()>> {
        None
    }
}

/// Pill/tooltip side effects of the node views.
pub trait ComposerBrowserHost {
    fn render_browser_pill(&mut self, attrs: &BrowserReferenceAttrs, pill: &PillSpec);
    fn set_browser_tooltip(&mut self, attrs: &BrowserReferenceAttrs, info: BrowserReferenceTooltipInfo);
}

#[derive(Default)]
pub struct DesktopComposerBrowserHost {
    pub rendered_count: u64,
    pub tooltip_count: u64,
}

impl ComposerBrowserHost for DesktopComposerBrowserHost {
    fn render_browser_pill(&mut self, _attrs: &BrowserReferenceAttrs, _pill: &PillSpec) {
        self.rendered_count += 1;
    }
    fn set_browser_tooltip(&mut self, _attrs: &BrowserReferenceAttrs, _info: BrowserReferenceTooltipInfo) {
        self.tooltip_count += 1;
    }
}

/// The DOM element bookkeeping the chrome performs.
pub trait ComposerChromeHost {
    fn set_pill_transform(&mut self, left: f64, top: f64);
    fn show_pill(&mut self);
    fn hide_pill(&mut self);
    fn set_inline_reserve(&mut self, value: f64);
    fn set_block_reserve(&mut self, value: f64);
    fn clear_reserves(&mut self);
    fn set_placeholder_hidden(&mut self, hidden: bool);
    fn set_placeholder_text(&mut self, text: &str);
    fn set_placeholder_transform(&mut self, left: f64, top: f64);
    fn set_placeholder_max_width(&mut self, max_width: f64);
    fn set_placeholder_dataset(&mut self, key: &str, value: Option<&str>);
    fn append_pill(&mut self, spec: &WorkModePillSpec);
    fn remove_pill(&mut self);
    fn remove_placeholder(&mut self);
    fn observe_pill(&mut self, present: bool);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopComposerChromeHost {
    pub pill_visible: bool,
    pub pill_pos: (f64, f64),
    pub inline_reserve: f64,
    pub block_reserve: f64,
    pub placeholder_hidden: bool,
    pub placeholder_text: String,
    pub pill_present: bool,
    pub placeholder_pos: (f64, f64),
    pub placeholder_max_width: f64,
    pub placeholder_dataset: BTreeMap<String, String>,
}

impl ComposerChromeHost for DesktopComposerChromeHost {
    fn set_pill_transform(&mut self, left: f64, top: f64) { self.pill_pos = (left, top); }
    fn show_pill(&mut self) { self.pill_visible = true; }
    fn hide_pill(&mut self) { self.pill_visible = false; }
    fn set_inline_reserve(&mut self, value: f64) { self.inline_reserve = value; }
    fn set_block_reserve(&mut self, value: f64) { self.block_reserve = value; }
    fn clear_reserves(&mut self) { self.inline_reserve = 0.0; self.block_reserve = 0.0; }
    fn set_placeholder_hidden(&mut self, hidden: bool) { self.placeholder_hidden = hidden; }
    fn set_placeholder_text(&mut self, text: &str) { self.placeholder_text = text.to_string(); }
    fn set_placeholder_transform(&mut self, left: f64, top: f64) { self.placeholder_pos = (left, top); }
    fn set_placeholder_max_width(&mut self, max_width: f64) { self.placeholder_max_width = max_width; }
    fn set_placeholder_dataset(&mut self, key: &str, value: Option<&str>) {
        match value {
            Some(value) => { self.placeholder_dataset.insert(key.into(), value.into()); }
            None => { self.placeholder_dataset.remove(key); }
        }
    }
    fn append_pill(&mut self, _spec: &WorkModePillSpec) { self.pill_present = true; }
    fn remove_pill(&mut self) { self.pill_present = false; }
    fn remove_placeholder(&mut self) { self.placeholder_text.clear(); }
    fn observe_pill(&mut self, present: bool) { self.pill_present = present; }
}

/// Frame and observer scheduling of the chrome.
pub trait ComposerFrameHost {
    fn request_frame(&mut self) -> u64;
    fn cancel_frame(&mut self, frame: u64);
    fn disconnect_resize_observer(&mut self);
    fn remove_lane_listener(&mut self);
}

#[derive(Default)]
pub struct DesktopComposerFrameHost {
    pub next_frame: u64,
    pub active_frames: std::collections::BTreeSet<u64>,
}

impl ComposerFrameHost for DesktopComposerFrameHost {
    fn request_frame(&mut self) -> u64 {
        self.next_frame += 1;
        self.active_frames.insert(self.next_frame);
        self.next_frame
    }
    fn cancel_frame(&mut self, frame: u64) { self.active_frames.remove(&frame); }
    fn disconnect_resize_observer(&mut self) {}
    fn remove_lane_listener(&mut self) {}
}

// ---------------------------------------------------------------------------
// View state bookkeeping
// ---------------------------------------------------------------------------

/// The plugin-key identity comparison `notifyViewStateChange` performs. The
/// keys live in the host plugins; the caller reports whether each state
/// object changed (JS compares them by reference).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewStateKeys {
    pub attachment_inventory_changed: bool,
    pub browser_references_changed: bool,
}

impl ViewStateKeys {
    /// A brand-new `EditorState` re-initializes every plugin state, so both
    /// keys compare unequal (`setText` / `setSnapshot` / `restoreState`).
    pub fn fresh_state() -> Self {
        Self { attachment_inventory_changed: true, browser_references_changed: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchOutcome {
    None,
    ScheduleChrome,
    FlushChrome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EscapeOutcome {
    pub prevent_default: bool,
    pub stop: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomEventOutcome {
    pub handled: bool,
    pub notify_selection_later: bool,
}

/// `handleDOMEvents.keydown`: Escape is consumed, after the option handler
/// had the chance to prevent the default.
pub fn escape_keydown(options: &mut dyn ComposerOptionsHost) -> EscapeOutcome {
    let handled = options.handle_key_down("Escape");
    EscapeOutcome { prevent_default: handled, stop: true }
}

/// `handleKeyDown` prop: every key goes to the option handler.
pub fn editor_keydown(options: &mut dyn ComposerOptionsHost, key: &str) -> bool {
    options.handle_key_down(key)
}

/// `handleDOMEvents.keydown` for a non-Escape key: the prop handler's result.
pub fn dom_keydown(options: &mut dyn ComposerOptionsHost, key: &str) -> bool {
    if key == "Escape" {
        return escape_keydown(options).stop;
    }
    editor_keydown(options, key)
}

/// `handleDOMEvents.focus`: notify selection watchers in a microtask.
pub fn focus_dom_event() -> DomEventOutcome {
    DomEventOutcome { handled: false, notify_selection_later: true }
}

/// `handleDOMEvents.blur`: report the blur, then notify selection watchers.
pub fn blur_dom_event(options: &mut dyn ComposerOptionsHost) -> DomEventOutcome {
    options.on_blur();
    DomEventOutcome { handled: false, notify_selection_later: true }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CutPlan {
    pub write: crate::packages::app_composer::src::runtime::plugins::ClipboardWrite,
    pub delete_selection: bool,
    pub scroll_into_view: bool,
}

/// `handleDOMEvents.copy`: the clipboard write result is the handled flag.
pub fn copy_plan(
    write: Option<crate::packages::app_composer::src::runtime::plugins::ClipboardWrite>,
) -> (bool, Option<crate::packages::app_composer::src::runtime::plugins::ClipboardWrite>) {
    let handled = write.is_some();
    (handled, write)
}

/// `handleDOMEvents.cut`: a successful clipboard write is followed by
/// deleting the selection; otherwise the event is not handled.
pub fn cut_plan(
    write: Option<crate::packages::app_composer::src::runtime::plugins::ClipboardWrite>,
) -> Option<CutPlan> {
    write.map(|write| CutPlan { write, delete_selection: true, scroll_into_view: true })
}

// ---------------------------------------------------------------------------
// Editor state machine
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentViewState {
    pub att_id: String,
    pub kind: String,
    pub comment: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentViewRefresh {
    pub att_id: String,
    pub aria_label: Option<String>,
    pub label_text: String,
}

pub struct ComposerEditorState {
    pub editable: bool,
    pub snapshot_dirty: bool,
    pub cached_snapshot: Option<ComposerDocumentSnapshot>,
    pub recognize_slash_commands: bool,
    pub slash_commands: Vec<SlashCommand>,
    pub bookmarks: BTreeMap<String, Selection>,
    pub fallback_entries: Vec<AttachmentEntry>,
    pub external_entries: Option<Vec<AttachmentEntry>>,
    pub attachment_views: Vec<AttachmentViewState>,
    pub browser_reference_views: Vec<BrowserReferenceAttrs>,
    pub browser_inventory: BrowserInventoryJson,
    pub work_mode_pill: Option<WorkModePillSpec>,
    pub placeholder_text: String,
    pub placeholder_allow_whitespace: bool,
    pub observed_work_mode_pill: bool,
    pub composer_chrome_frame: u64,
    pub destroyed: bool,
    pub tooltip_registry: AttachmentTooltipResolverRegistry,
    pub tooltip_token: Option<u64>,
    pub release_resource_subscription: Option<Box<dyn Fn()>>,
}

impl Default for ComposerEditorState {
    fn default() -> Self {
        Self {
            editable: true,
            snapshot_dirty: true,
            cached_snapshot: None,
            recognize_slash_commands: true,
            slash_commands: Vec::new(),
            bookmarks: BTreeMap::new(),
            fallback_entries: Vec::new(),
            external_entries: None,
            attachment_views: Vec::new(),
            browser_reference_views: Vec::new(),
            browser_inventory: BrowserInventoryJson::default(),
            work_mode_pill: None,
            placeholder_text: String::new(),
            placeholder_allow_whitespace: false,
            observed_work_mode_pill: false,
            composer_chrome_frame: 0,
            destroyed: false,
            tooltip_registry: AttachmentTooltipResolverRegistry::new(),
            tooltip_token: None,
            release_resource_subscription: None,
        }
    }
}

impl ComposerEditorState {
    /// `createComposerEditor` option defaults.
    pub fn new(
        recognize_slash_commands: Option<bool>,
        slash_commands: Option<Vec<SlashCommand>>,
        initial_entries: Option<Vec<AttachmentEntry>>,
    ) -> Self {
        let mut state = Self::default();
        state.recognize_slash_commands = recognize_slash_commands.unwrap_or(true);
        state.slash_commands = slash_commands.unwrap_or_default();
        state.fallback_entries = initial_entries.unwrap_or_default();
        state
    }

    pub fn current_slash_commands(&self) -> &[SlashCommand] {
        &self.slash_commands
    }

    /// `resourceEntries()`: the external source wins over the fallback map.
    pub fn resource_entries(&self) -> Vec<AttachmentEntry> {
        self.external_entries.clone().unwrap_or_else(|| self.fallback_entries.clone())
    }

    /// `resourceEntry(attId)`.
    pub fn resource_entry(&self, att_id: &str) -> Option<AttachmentEntry> {
        self.resource_entries()
            .into_iter()
            .find(|entry| entry.att_id == att_id)
    }

    /// `upsertResourceEntry`: marks the snapshot dirty and forwards to the
    /// option callback when one exists, else to the fallback map.
    pub fn upsert_resource_entry(&mut self, entry: AttachmentEntry, options: Option<&mut dyn ComposerOptionsHost>) {
        self.snapshot_dirty = true;
        match options {
            Some(options) => options.upsert_entry(entry),
            None => upsert_entry_in(&mut self.fallback_entries, entry),
        }
    }

    /// `patchResourceEntry`: unknown attIds are ignored.
    pub fn patch_resource_entry(
        &mut self,
        att_id: &str,
        patch: &mut dyn FnMut(&mut AttachmentEntry),
        options: Option<&mut dyn ComposerOptionsHost>,
    ) {
        self.snapshot_dirty = true;
        match options {
            Some(options) => options.patch_entry(att_id, patch),
            None => {
                if let Some(entry) = self.fallback_entries.iter_mut().find(|entry| entry.att_id == att_id) {
                    patch(entry);
                }
            }
        }
    }

    /// `getAttachmentEntries`: resource entries with their live ref counts.
    pub fn get_attachment_entries(&self, inventory: &AttachmentInventoryView) -> Vec<AttachmentEntry> {
        self.resource_entries()
            .into_iter()
            .map(|mut entry| {
                entry.ref_count = inventory.ref_counts.get(&entry.att_id).copied().unwrap_or(0) as f64;
                entry
            })
            .collect()
    }

    /// `displayAttachmentName`: media entries may use a reference name.
    pub fn display_attachment_name(
        &mut self,
        attrs: &AttachmentAttrs,
        options: &mut dyn ComposerOptionsHost,
    ) -> String {
        let entry = self.resource_entry(&attrs.att_id);
        match entry {
            Some(entry) if attrs.kind == "image" || attrs.kind == "video" => options
                .reference_name(&entry)
                .unwrap_or_else(|| attrs.name.clone()),
            _ => attrs.name.clone(),
        }
    }

    /// `referenceData(state)`.
    pub fn reference_data(&self) -> ReferenceData {
        reference_data(&self.browser_inventory)
    }

    /// `snapshotForState(state)`.
    pub fn snapshot_for_state(
        &self,
        doc: &ComposerNodeJson,
        ordered_ids: &[String],
    ) -> ComposerDocumentSnapshot {
        // The snapshot model keeps its own browser record port; the inventory
        // here holds the lib port's records, so only ids are shared.
        let mut browser = ComposerBrowserInput::default();
        for value in &self.browser_inventory.references {
            if let (Some(reference), Some(parsed)) = (
                parse_browser_reference(value),
                crate::packages::app_core::src::browserReference::parseBrowserReference(value),
            ) {
                let _ = reference;
                browser.references.push(parsed);
            }
        }
        for value in &self.browser_inventory.captures {
            if let (Some(capture), Some(parsed)) = (
                parse_browser_capture(value),
                crate::packages::app_core::src::browserReference::parseBrowserCapture(value),
            ) {
                let _ = capture;
                browser.captures.push(parsed);
            }
        }
        create_composer_snapshot(doc, &self.resource_entries(), ordered_ids, Some(&browser))
    }

    /// `currentSnapshot()` with its memoization flags.
    pub fn current_snapshot(
        &mut self,
        doc: &ComposerNodeJson,
        ordered_ids: &[String],
    ) -> ComposerDocumentSnapshot {
        if self.cached_snapshot.is_none() || self.snapshot_dirty {
            self.cached_snapshot = Some(self.snapshot_for_state(doc, ordered_ids));
            self.snapshot_dirty = false;
        }
        self.cached_snapshot.clone().unwrap_or_default()
    }

    /// `notifyViewStateChange`: inventory, browser reference and snapshot
    /// notifications plus selection watchers.
    pub fn notify_view_state_change(
        &mut self,
        before: &EditorState,
        after: &EditorState,
        keys: ViewStateKeys,
        options: &mut dyn ComposerOptionsHost,
        browser_host: Option<&mut dyn ComposerBrowserHost>,
        lookup: Option<&dyn Fn(&str) -> BrowserReferenceTooltipInfo>,
    ) {
        if keys.attachment_inventory_changed {
            options.on_inventory_change();
        }
        let references_changed = keys.browser_references_changed;
        let doc_changed = before.doc != after.doc;
        if references_changed || doc_changed {
            if let (Some(host), Some(lookup)) = (browser_host, lookup) {
                self.refresh_browser_reference_views(host, lookup);
            }
            options.on_browser_references_change();
        }
        if doc_changed || references_changed || keys.attachment_inventory_changed {
            self.snapshot_dirty = true;
            options.on_snapshot_change();
        }
        if before.selection != after.selection {
            crate::packages::app_composer::src::runtime::editorRegistry::notify_composer_selection_watchers();
        }
    }

    /// `dispatchTransaction`: maps bookmarks, updates the view, reports the doc
    /// change and decides whether the chrome is flushed or scheduled.
    pub fn dispatch_transaction(
        &mut self,
        transaction: &Transaction,
        mapping: &dyn Fn(i64) -> i64,
        keys: ViewStateKeys,
        host: &mut dyn ComposerEditorHost,
        options: &mut dyn ComposerOptionsHost,
        browser_host: Option<&mut dyn ComposerBrowserHost>,
        lookup: Option<&dyn Fn(&str) -> BrowserReferenceTooltipInfo>,
    ) -> DispatchOutcome {
        let before = host.state();
        // `before.applyTransaction(tr).state`: the transaction's document and
        // selection become the next editor state.
        let new_state = EditorState { doc: transaction.doc.clone(), selection: transaction.selection.clone() };
        for bookmark in self.bookmarks.values_mut() {
            *bookmark = Selection { anchor: mapping(bookmark.anchor), head: mapping(bookmark.head) };
        }
        let chrome_visibility_changed = empty_doc(&before) != empty_doc(&new_state);
        let command_placeholder_visibility_changed = has_command_argument_placeholder(
            &before,
            self.recognize_slash_commands,
            &self.slash_commands,
        ) != has_command_argument_placeholder(&new_state, self.recognize_slash_commands, &self.slash_commands);
        host.update_state(new_state.clone());
        // `tr.docChanged`: the inline model compares by structure.
        if before.doc != new_state.doc {
            options.on_change(&pm_doc_text(&new_state.doc));
        }
        self.notify_view_state_change(&before, &new_state, keys, options, browser_host, lookup);
        if command_placeholder_visibility_changed {
            DispatchOutcome::FlushChrome
        } else if before.doc != new_state.doc || chrome_visibility_changed {
            DispatchOutcome::ScheduleChrome
        } else {
            DispatchOutcome::None
        }
    }

    /// `saveSelectionBookmark`: a bookmark at the selection end, keyed by a v4 id.
    pub fn save_selection_bookmark(&mut self, state: &EditorState) -> String {
        let id = uuid_v4_string();
        self.bookmarks.insert(id.clone(), Selection { anchor: state.selection.to(), head: state.selection.to() });
        id
    }

    /// `restoreSelectionBookmark`: one-shot, resolves the selection.
    pub fn restore_selection_bookmark(
        &mut self,
        host: &mut dyn ComposerEditorHost,
        id: &str,
    ) -> bool {
        let Some(bookmark) = self.bookmarks.remove(id) else {
            return false;
        };
        let mut transaction = host.transaction();
        transaction.selection = bookmark;
        host.dispatch(transaction);
        true
    }

    /// `discardSelectionBookmark`.
    pub fn discard_selection_bookmark(&mut self, id: &str) {
        self.bookmarks.remove(id);
    }

    /// `setSnapshot`: replaces the doc and entries; Err is the TS throw.
    pub fn set_snapshot(
        &mut self,
        snapshot: &Value,
        host: &mut dyn ComposerEditorHost,
        options: &mut dyn ComposerOptionsHost,
    ) -> Result<(), &'static str> {
        let Some(parsed) = parse_composer_snapshot(snapshot) else {
            return Err("Invalid composer snapshot");
        };
        self.bookmarks.clear();
        if self.external_entries.is_none() {
            self.fallback_entries = parsed.attachments.clone();
        } else {
            for entry in &parsed.attachments {
                self.upsert_resource_entry(entry.clone(), Some(&mut *options));
            }
        }
        self.browser_inventory.references = parsed.browserReferences.iter().map(browser_reference_from_snapshot).collect();
        self.browser_inventory.captures = parsed.browserCaptures.iter().map(capture_from_snapshot).collect();
        let document = composer_snapshot_document(&parsed);
        let before = host.state();
        let next = hydrate_state(&document);
        host.update_state(next.clone());
        options.on_change(&doc_node_to_text(&document));        self.notify_view_state_change(&before, &next, ViewStateKeys::fresh_state(), options, None, None);
        Ok(())
    }

    /// `setText`: replaces the doc with the parsed text.
    pub fn set_text(
        &mut self,
        text: &str,
        entries: Option<Vec<AttachmentEntry>>,
        host: &mut dyn ComposerEditorHost,
        options: &mut dyn ComposerOptionsHost,
    ) {
        self.bookmarks.clear();
        let before = host.state();
        let entries = entries.unwrap_or_else(|| self.resource_entries());
        if self.external_entries.is_none() {
            self.fallback_entries = entries.clone();
        }
        let document = text_to_doc_node(text, &entries);
        let next = hydrate_state(&document);
        host.update_state(next.clone());
        // `setText` reports the whole document text, then the view-state diff.
        options.on_change(&pm_doc_text(&next.doc));
        self.notify_view_state_change(&before, &next, ViewStateKeys::fresh_state(), options, None, None);
    }

    /// `setSlashCommands`: identical arrays are a no-op, and the view is only
    /// refreshed when commands are recognized.
    pub fn set_slash_commands(&mut self, commands: Vec<SlashCommand>, host: &mut dyn ComposerEditorHost) {
        // TS compares array identity; the module-level command tables are stable
        // constants, so equal contents mean the same list and are a no-op here.
        if commands == self.slash_commands {
            return;
        }
        self.slash_commands = commands;
        if !self.recognize_slash_commands {
            return;
        }
        let state = host.state();
        host.update_state(state);
    }

    /// `setPlaceholder`: the overlay text updates immediately.
    pub fn set_placeholder(
        &mut self,
        text: &str,
        allow_whitespace: Option<bool>,
        chrome: &mut dyn ComposerChromeHost,
        frames: &mut dyn ComposerFrameHost,
    ) {
        self.placeholder_text = text.to_string();
        self.placeholder_allow_whitespace = allow_whitespace == Some(true);
        chrome.set_placeholder_text(text);
        self.schedule_chrome_update(frames);
    }

    /// `setWorkMode`: replaces the pill element and its observation.
    pub fn set_work_mode(
        &mut self,
        spec: Option<WorkModePillSpec>,
        chrome: &mut dyn ComposerChromeHost,
        frames: &mut dyn ComposerFrameHost,
    ) {
        chrome.observe_pill(false);
        self.observed_work_mode_pill = false;
        chrome.remove_pill();
        self.work_mode_pill = spec;
        match &self.work_mode_pill {
            Some(spec) => {
                chrome.hide_pill();
                chrome.append_pill(spec);
                chrome.observe_pill(true);
                self.observed_work_mode_pill = true;
            }
            None => chrome.clear_reserves(),
        }
        self.schedule_chrome_update(frames);
    }

    /// `setEditable`.
    pub fn set_editable(&mut self, next: bool, host: &mut dyn ComposerEditorHost) {
        self.editable = next;
        host.set_editable(next);
        host.set_aria_disabled(!next);
    }

    /// `stashState(sessionId)`.
    pub fn stash_state(&self, cache: &mut EditorStateCache<EditorState>, session_id: &str, state: EditorState) {
        cache.stash(session_id, state);
    }

    /// `restoreState(sessionId)`.
    pub fn restore_state(
        &mut self,
        cache: &mut EditorStateCache<EditorState>,
        session_id: &str,
        host: &mut dyn ComposerEditorHost,
        options: &mut dyn ComposerOptionsHost,
    ) -> bool {
        let Some(state) = cache.take(session_id) else {
            return false;
        };
        self.bookmarks.clear();
        let before = host.state();
        let next = host.reconfigure(state);
        host.update_state(next.clone());
        self.notify_view_state_change(&before, &next, ViewStateKeys::fresh_state(), options, None, None);
        true
    }

    /// `attachmentViews` bookkeeping.
    pub fn add_attachment_view(&mut self, view: AttachmentViewState) {
        if !self.attachment_views.contains(&view) {
            self.attachment_views.push(view);
        }
    }

    pub fn remove_attachment_view(&mut self, att_id: &str) {
        self.attachment_views.retain(|view| view.att_id != att_id);
    }

    /// `refreshAttachmentLabels`: recompute every live attachment view's label
    /// and aria label for the host to apply.
    pub fn refresh_attachment_labels(
        &mut self,
        mut display_name: impl FnMut(&AttachmentViewState) -> String,
    ) -> Vec<AttachmentViewRefresh> {
        let views = self.attachment_views.clone();
        views
            .iter()
            .map(|view| {
                let name = display_name(view);
                AttachmentViewRefresh {
                    att_id: view.att_id.clone(),
                    aria_label: attachment_aria_label(&view.comment, &name),
                    label_text: attachment_name_label(&name),
                }
            })
            .collect()
    }

    /// `browserReferenceViews` bookkeeping.
    pub fn add_browser_reference_view(&mut self, attrs: BrowserReferenceAttrs) {
        if !self.browser_reference_views.contains(&attrs) {
            self.browser_reference_views.push(attrs);
        }
    }

    pub fn remove_browser_reference_view(&mut self, ref_id: &str) {
        self.browser_reference_views.retain(|attrs| attrs.ref_id != ref_id);
    }

    /// `nodeView.refresh()` for every browser reference view.
    pub fn refresh_browser_reference_views(
        &mut self,
        host: &mut dyn ComposerBrowserHost,
        lookup: &dyn Fn(&str) -> BrowserReferenceTooltipInfo,
    ) {
        let views = self.browser_reference_views.clone();
        for attrs in &views {
            host.render_browser_pill(attrs, &browser_reference_pill(attrs, lookup));
            host.set_browser_tooltip(attrs, browser_reference_tooltip_info(attrs, lookup));
        }
    }

    /// `setAttachmentTooltipResolver`: installs the resolver and returns its token.
    pub fn install_attachment_tooltip_resolver(&mut self, resolver: AttachmentTooltipResolver) -> u64 {
        let token = self.tooltip_registry.set(resolver);
        self.tooltip_token = Some(token);
        token
    }

    /// `upsertAttachmentEntry` / `updateAttachmentEntry` share this notify
    /// step: a resource-revision meta transaction without history.
    pub fn notify_resource_revision(&mut self, host: &mut dyn ComposerEditorHost) {
        let mut transaction = host.transaction();
        transaction.scroll_into_view = false;
        host.dispatch(transaction);
    }

    /// `scheduleComposerChromeUpdate`: one pending animation frame.
    pub fn schedule_chrome_update(&mut self, frames: &mut dyn ComposerFrameHost) {
        if self.destroyed || self.composer_chrome_frame != 0 {
            return;
        }
        self.composer_chrome_frame = frames.request_frame();
    }

    /// `flushComposerChromeUpdate`: cancel the pending frame and run now.
    pub fn flush_chrome_update(&mut self, frames: &mut dyn ComposerFrameHost) {
        if self.composer_chrome_frame != 0 {
            frames.cancel_frame(self.composer_chrome_frame);
        }
        self.composer_chrome_frame = 0;
    }

    /// The frame callback: recompute the chrome and apply it to the DOM host.
    pub fn run_chrome_update(
        &mut self,
        state: &EditorState,
        metrics: &ChromeMetrics,
        chrome: &mut dyn ComposerChromeHost,
    ) -> Option<ChromeResult> {
        self.composer_chrome_frame = 0;
        if self.destroyed {
            return None;
        }
        let result = update_composer_chrome(
            state,
            self.recognize_slash_commands,
            &self.slash_commands,
            true,
            &self.placeholder_text,
            self.placeholder_allow_whitespace,
            self.work_mode_pill.is_some(),
            metrics,
        );
        if result.clear_work_mode_reserves {
            chrome.clear_reserves();
        }
        if let Some(pill) = &result.pill_layout {
            chrome.set_pill_transform(pill.left, pill.top);
            chrome.show_pill();
            chrome.set_inline_reserve(pill.inline_reserve);
            chrome.set_block_reserve(pill.block_reserve);
        }
        chrome.set_placeholder_hidden(result.placeholder_hidden);
        match &result.placeholder {
            Some(layout) => {
                if let Some(text) = &result.placeholder_text {
                    chrome.set_placeholder_text(text);
                }
                chrome.set_placeholder_dataset("commandArgument", if result.command_argument { Some("true") } else { None });
                chrome.set_placeholder_dataset("needsSeparator", if result.needs_separator { Some("true") } else { None });
                chrome.set_placeholder_transform(layout.left, layout.top);
                chrome.set_placeholder_max_width(layout.max_width);
            }
            None => {
                chrome.set_placeholder_dataset("commandArgument", None);
                chrome.set_placeholder_dataset("needsSeparator", None);
            }
        }
        Some(result)
    }

    /// `destroy`: releases the frame, observers, elements, listeners and the
    /// tooltip resolver before destroying the view.
    pub fn destroy(
        &mut self,
        host: &mut dyn ComposerEditorHost,
        chrome: &mut dyn ComposerChromeHost,
        frames: &mut dyn ComposerFrameHost,
    ) {
        self.destroyed = true;
        self.bookmarks.clear();
        if self.composer_chrome_frame != 0 {
            frames.cancel_frame(self.composer_chrome_frame);
        }
        self.composer_chrome_frame = 0;
        self.observed_work_mode_pill = false;
        frames.disconnect_resize_observer();
        frames.remove_lane_listener();
        chrome.remove_pill();
        self.work_mode_pill = None;
        chrome.remove_placeholder();
        host.remove_composition_listeners();
        if let Some(token) = self.tooltip_token.take() {
            self.tooltip_registry.undo(token);
        }
        if let Some(release) = self.release_resource_subscription.take() {
            release();
        }
        host.destroy();
    }
}

fn upsert_entry_in(entries: &mut Vec<AttachmentEntry>, entry: AttachmentEntry) {
    match entries.iter_mut().find(|existing| existing.att_id == entry.att_id) {
        Some(existing) => *existing = entry,
        None => entries.push(entry),
    }
}

/// `makeAttachmentTooltipResolver`: looks the entry up and reports its fields.
pub fn attachment_tooltip_info(entry: &AttachmentEntry) -> AttachmentTooltipInfo {
    AttachmentTooltipInfo {
        name: entry.name.clone(),
        path: entry.path.clone(),
        size: entry.size,
        error: entry.error.clone(),
        uploading: Some(entry.uploading),
        upload_progress: entry.upload_progress,
        file_id: entry.file_id.clone(),
        session_id: entry.session_id.clone(),
        preview_url: entry.preview_url.clone(),
    }
}

pub fn make_attachment_tooltip_resolver(entries: Vec<AttachmentEntry>) -> AttachmentTooltipResolver {
    Box::new(move |att_id: &str| {
        entries
            .iter()
            .find(|entry| entry.att_id == att_id)
            .map(attachment_tooltip_info)
    })
}

// ---------------------------------------------------------------------------
// Editor operations
// ---------------------------------------------------------------------------

/// `setSelectionRange`: a text selection between the two mapped offsets.
pub fn set_selection_range(host: &mut dyn ComposerEditorHost, start: i64, end: i64) {
    let doc = host.state().doc;
    let mut transaction = host.transaction();
    transaction.selection = Selection {
        anchor: text_offset_to_pos(&doc, start),
        head: text_offset_to_pos(&doc, end),
    };
    transaction.scroll_into_view = true;
    host.dispatch(transaction);
}

/// `getText`.
pub fn editor_text(host: &dyn ComposerEditorHost) -> String {
    pm_doc_text(&host.state().doc)
}

/// `selectionStart` / `selectionEnd` getters.
pub fn selection_offsets(host: &dyn ComposerEditorHost) -> (i64, i64) {
    let state = host.state();
    (
        pos_to_text_offset(&state.doc, state.selection.from()),
        pos_to_text_offset(&state.doc, state.selection.to()),
    )
}

/// `inlineTextRunStart` / `inlineTextRunEnd` at the selection start.
pub fn inline_text_run(host: &dyn ComposerEditorHost) -> (i64, i64) {
    let state = host.state();
    let resolved = state.doc.resolved_at(state.selection.from());
    (inline_run_start_offset(&state.doc, &resolved), inline_run_end_offset(&state.doc, &resolved))
}

/// `getSkillMentions`.
pub fn editor_skill_mentions(host: &dyn ComposerEditorHost) -> Vec<SkillMentionRef> {
    collect_skill_mentions(&host.state().doc)
}

/// Inserts a parsed text document at a ProseMirror position the way
/// `replaceSelection(Slice.maxOpen(...))` does: the first line goes into the
/// paragraph at the caret, each further line starts a new paragraph.
pub fn insert_doc_at(doc: &PmDoc, pos: i64, node: &ComposerDocNode) -> (PmDoc, i64) {
    let lines = composer_paragraphs(node);
    let mut current = doc.clone();
    let mut caret = pos;
    let mut index = doc.paragraph_at(pos).map(|(index, _)| index).unwrap_or(0);
    for (line_index, children) in lines.into_iter().enumerate() {
        if line_index > 0 {
            current = split_block_at(&current, caret);
            index += 1;
            let before: i64 = current.paragraphs[..index].iter().map(|paragraph| paragraph.node_size()).sum();
            caret = before + 1;
        }
        let (next, next_caret) = replace_range_with(&current, caret, caret, children);
        current = next;
        caret = next_caret;
    }
    (current, caret)
}

/// `insertTextAt`: select the mapped position and replace it with the parsed
/// text.
pub fn insert_text_at(
    host: &mut dyn ComposerEditorHost,
    offset: i64,
    text: &str,
    revive_mentions: Option<bool>,
) -> Transaction {
    let state = host.state();
    let pos = text_offset_to_pos(&state.doc, offset);
    let parsed = text_to_doc_with(
        &normalize_crlf(text),
        &TextToDocOptions { revive_mentions: revive_mentions.unwrap_or(true) },
        &InlineLinksCodecHost::new(),
    );
    let (doc, caret) = insert_doc_at(&state.doc, pos, &parsed);
    let transaction = Transaction {
        doc,
        selection: Selection { anchor: caret, head: caret },
        scroll_into_view: true,
    };
    host.dispatch(transaction.clone());
    transaction
}

/// `replaceTextRange`: replace the range, close the history group, focus.
pub fn replace_text_range(
    host: &mut dyn ComposerEditorHost,
    range: CommandRange,
    text: &str,
    focus: Option<bool>,
) {
    let state = host.state();
    let transaction = build_text_range_replacement(&state, text, (range.start as i64, range.end as i64));
    host.dispatch(transaction);
    let mut close = host.transaction();
    close.scroll_into_view = false;
    host.dispatch(close);
    if focus != Some(false) {
        host.focus();
    }
}

/// `insertMention`.
pub fn insert_mention(host: &mut dyn ComposerEditorHost, attrs: &Value, range: CommandRange) {
    let state = host.state();
    let transaction = build_mention_insertion(&state, attrs, (range.start as i64, range.end as i64));
    host.dispatch(transaction);
    host.focus();
}

/// `insertQuote`.
pub fn insert_quote(host: &mut dyn ComposerEditorHost, attrs: &Value, comment: Option<&str>) {
    let state = host.state();
    let transaction = build_quote_insertion(&state, attrs, comment);
    host.dispatch(transaction);
    host.focus();
}

/// `insertAttachmentWithText`, returning the transaction it dispatched.
pub fn insert_attachment_with_text(
    host: &mut dyn ComposerEditorHost,
    editor: &mut ComposerEditorState,
    attrs: &Value,
    text: &str,
    pos: Option<i64>,
    entry: Option<AttachmentEntry>,
) -> Transaction {
    if let Some(entry) = entry {
        editor.upsert_resource_entry(entry, None);
    }
    let state = host.state();
    let transaction = build_attachment_with_text_insertion(&state, attrs, text, pos);
    host.dispatch(transaction.clone());
    host.focus();
    transaction
}

/// `insertNewlineAtCaret` plan (`splitBlock` on the composer's single block).
#[derive(Clone, Debug, PartialEq)]
pub struct SplitBlockPlan {
    pub split_pos: i64,
    pub delete_selection: bool,
    pub dispatch: bool,
    pub scroll_into_view: bool,
}

/// `splitBlock(state, dispatch)`: the plan for a caret inside a paragraph, or
/// None when the selection is not in a textblock.
pub fn plan_split_block(state: &EditorState) -> Option<SplitBlockPlan> {
    let pos = state.selection.from();
    let (_, para_start) = state.doc.paragraph_at(pos)?;
    let paragraph = &state.doc.paragraphs[state.doc.paragraph_at(pos)?.0];
    let content_start = para_start + 1;
    let content_end = content_start + paragraph.content_size();
    if pos < content_start || pos > content_end {
        return None;
    }
    Some(SplitBlockPlan {
        split_pos: pos,
        delete_selection: state.selection.from() != state.selection.to(),
        dispatch: true,
        scroll_into_view: true,
    })
}

/// Splits the paragraph at `caret` into two paragraphs.
pub fn split_block_at(doc: &PmDoc, caret: i64) -> PmDoc {
    let Some((index, para_start)) = doc.paragraph_at(caret) else {
        return doc.clone();
    };
    let paragraph = &doc.paragraphs[index];
    let offset = (caret - (para_start + 1)).max(0);
    let mut head: Vec<PmInline> = Vec::new();
    let mut tail: Vec<PmInline> = Vec::new();
    let mut consumed = 0i64;
    for child in &paragraph.children {
        let size = child.node_size();
        if consumed + size <= offset {
            head.push(child.clone());
        } else if consumed >= offset {
            tail.push(child.clone());
        } else {
            let within = (offset - consumed) as usize;
            match child {
                PmInline::Text(value) => {
                    let units: Vec<u16> = value.encode_utf16().collect();
                    let cut = within.min(units.len());
                    head.push(PmInline::Text(String::from_utf16_lossy(&units[..cut])));
                    tail.push(PmInline::Text(String::from_utf16_lossy(&units[cut..])));
                }
                atom => head.push(atom.clone()),
            }
        }
        consumed += size;
    }
    let mut paragraphs = Vec::with_capacity(doc.paragraphs.len() + 1);
    paragraphs.extend(doc.paragraphs[..index].iter().cloned());
    paragraphs.push(crate::packages::app_composer::src::model::positionMapping::PmParagraph { children: head });
    paragraphs.push(crate::packages::app_composer::src::model::positionMapping::PmParagraph { children: tail });
    paragraphs.extend(doc.paragraphs[index + 1..].iter().cloned());
    PmDoc::from_paragraphs(paragraphs)
}

/// The selection `splitBlock` leaves after splitting at `pos`: the start of
/// the new paragraph's content.
pub fn split_block_caret(doc: &PmDoc, pos: i64) -> i64 {
    let Some((index, _)) = doc.paragraph_at(pos) else {
        return pos;
    };
    let next = split_block_at(doc, pos);
    let before: i64 = next.paragraphs[..=index].iter().map(|paragraph| paragraph.node_size()).sum();
    before + 1
}

/// `insertBrowserReference`: the dispatch is wrapped in `closeHistory`.
pub fn insert_browser_reference(
    editor: &mut ComposerEditorState,
    plan: &BrowserInsertPlan,
    host: &mut dyn ComposerEditorHost,
) {
    let state = host.state();
    let pill = browser_reference_node(&plan.ref_id, &plan.label);
    let (doc, _) = replace_range_with(
        &state.doc,
        plan.from,
        plan.to,
        vec![pill, PmInline::Text(" ".to_string())],
    );
    editor.browser_inventory.upsert_reference(plan.reference.clone());
    if let Some(capture) = &plan.capture {
        editor.browser_inventory.upsert_capture(capture.clone());
    }
    host.dispatch(Transaction {
        doc,
        selection: Selection { anchor: plan.caret, head: plan.caret },
        scroll_into_view: plan.scroll_into_view,
    });
}

/// `updateBrowserReference`: applies the reference step when one is planned.
pub fn update_browser_reference(
    editor: &mut ComposerEditorState,
    update: &BrowserReferenceUpdate,
) -> bool {
    editor.browser_inventory.upsert_reference(update.after.clone());
    true
}

/// `resolveLinkLabels` positions: every non-custom link with the same href
/// and initial label.
pub fn link_label_positions(doc: &ComposerNodeJson, href: &str, initial_label: &str) -> Vec<i64> {
    let mut positions = Vec::new();
    let mut para_start = 0i64;
    for paragraph in doc.content.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let mut child_start = para_start + 1;
        for child in paragraph.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            if child.get("type").and_then(Value::as_str) == Some("link") {
                let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
                let same_href = attrs.get("href").and_then(Value::as_str) == Some(href);
                let same_label = attrs.get("label").and_then(Value::as_str) == Some(initial_label);
                let custom = attrs.get("customLabel").and_then(Value::as_bool) == Some(true);
                if same_href && same_label && !custom {
                    positions.push(child_start);
                }
            }
            child_start += node_json_size(child);
        }
        para_start += paragraph_json_size(paragraph);
    }
    positions
}

fn node_json_size(node: &Value) -> i64 {
    match node.get("type").and_then(Value::as_str) {
        Some("text") => node.get("text").and_then(Value::as_str).map(|text| utf16_len(text) as i64).unwrap_or(0),
        _ => 1,
    }
}

fn paragraph_json_size(paragraph: &Value) -> i64 {
    paragraph
        .get("content")
        .and_then(Value::as_array)
        .map(|inline| inline.iter().map(node_json_size).sum::<i64>())
        .unwrap_or(0)
        + 2
}

/// Sets `attrs.label` on the link nodes at the given positions.
pub fn relabel_link_nodes(doc: &ComposerNodeJson, positions: &[i64], label: &str) -> ComposerNodeJson {
    let mut next = doc.clone();
    let mut para_start = 0i64;
    if let Some(paragraphs) = next.content.as_array_mut() {
        for paragraph in paragraphs {
            let mut child_start = para_start + 1;
            if let Some(inline) = paragraph.get_mut("content").and_then(Value::as_array_mut) {
                for child in inline {
                    if positions.contains(&child_start) && child.get("type").and_then(Value::as_str) == Some("link") {
                        if let Some(attrs) = child.get_mut("attrs").and_then(Value::as_object_mut) {
                            attrs.insert("label".into(), Value::String(label.to_string()));
                        }
                    }
                    child_start += node_json_size(child);
                }
            }
            para_start += paragraph_json_size(paragraph);
        }
    }
    next
}

/// The label a resolved title produces: collapsed, trimmed, non-empty and
/// bounded; None when it equals the initial label.
pub fn resolved_link_label(raw_label: Option<&str>, initial_label: &str) -> Option<String> {
    let raw = raw_label?;
    let trimmed = js_trim(&collapse_ws(raw)).to_string();
    if trimmed.is_empty() {
        return None;
    }
    let label = bound_link_label(&trimmed);
    if label == initial_label {
        return None;
    }
    Some(label)
}

/// `insertClipboardLink` decision: build the link insertion at the offset.
pub fn insert_clipboard_link(
    state: &EditorState,
    link: &ClipboardLink,
    at: Option<i64>,
) -> Option<(Transaction, LinkAttrs)> {
    let label = if link.label.is_empty() { None } else { Some(link.label.clone()) };
    crate::packages::app_composer::src::model::transactions::build_link_insertion(
        state,
        &link.href,
        Some(&(label, at, at)),
    )
}

// ---------------------------------------------------------------------------
// Session links
// ---------------------------------------------------------------------------

/// `linkPastedSessionUrls`: bare session URLs become mentions; untitled
/// sessions are reported so their titles can be loaded and renamed later.
pub fn link_pasted_session_urls(
    text: &str,
    enabled: bool,
    title: impl FnMut(&str) -> Option<String>,
) -> (String, Vec<String>) {
    if !enabled {
        return (text.to_string(), Vec::new());
    }
    let title = std::cell::RefCell::new(title);
    let untitled = std::cell::RefCell::new(Vec::new());
    let linked = link_bare_session_urls(text, |session_id| match (title.borrow_mut())(session_id) {
        Some(title) => title,
        None => {
            let mut list = untitled.borrow_mut();
            if !list.iter().any(|id| id == session_id) {
                list.push(session_id.to_string());
            }
            session_id.to_string()
        }
    });
    (linked, untitled.into_inner())
}

/// `renameUntitledSessionPills`: session mentions whose name still equals the
/// id get the loaded title.
pub fn rename_untitled_session_pills(doc: &mut PmDoc, session_id: &str, title: &str) -> bool {
    let mut changed = false;
    for paragraph in &mut doc.paragraphs {
        for child in &mut paragraph.children {
            if let PmInline::Mention { kind, path, name, .. } = child {
                if kind == "session" && path == session_id && name == session_id {
                    *name = title.to_string();
                    changed = true;
                }
            }
        }
    }
    changed
}

// ---------------------------------------------------------------------------
// Paste / drop routing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipboardDataOwned {
    pub plain: String,
    pub uri_list: String,
    pub html: String,
    pub html_body: Option<Vec<HtmlNode>>,
}

impl ClipboardDataOwned {
    fn borrowed(&self) -> ClipboardData<'_> {
        ClipboardData {
            plain: &self.plain,
            uri_list: &self.uri_list,
            html: &self.html,
            html_body: self.html_body.as_deref(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PasteInput {
    pub composer_mime: Option<String>,
    pub has_files: bool,
    pub clipboard: Option<ClipboardDataOwned>,
    pub plain: String,
}

/// Plain text after the composer's own link degradation and session linking.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkedPlainText {
    pub text: String,
    pub untitled_sessions: Vec<String>,
}

pub fn link_and_degrade(
    text: &str,
    known_att_ids: &HashSet<String>,
    session_enabled: bool,
    title: impl FnMut(&str) -> Option<String>,
) -> LinkedPlainText {
    let degraded = degrade_foreign_attachment_links(text, known_att_ids);
    let title = std::cell::RefCell::new(title);
    let (linked, untitled_sessions) =
        link_pasted_session_urls(&degraded, session_enabled, |session_id| (title.borrow_mut())(session_id));
    LinkedPlainText { text: linked, untitled_sessions }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PasteAction {
    /// Insert the attachment clipboard payload.
    AttachmentPayload(String),
    /// Files are on the clipboard: consumed, nothing inserted.
    Consumed,
    /// Insert the parsed link at the caret.
    InsertLink(ClipboardLink),
    /// Insert the stashed flavor payload.
    StashedFlavor(String),
    /// Replace the selection with a pasted-text pill.
    PastedTextPill(String),
    /// Replace the selection with parsed clipboard text.
    PlainText(LinkedPlainText),
    /// Not handled: the browser default applies.
    Unhandled,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PasteInfo {
    /// `plain.replaceAll(/\r\n?/g, '\n')`.
    pub normalized: String,
    /// `isLongPastedText(normalized)`.
    pub long: bool,
}

/// The plain-text facts `handlePaste` computes once.
pub fn paste_info(plain: &str) -> PasteInfo {
    let normalized = normalize_crlf(plain);
    let long = is_long_pasted_text(&normalized);
    PasteInfo { normalized, long }
}

/// `handlePaste`: decides the paste branch in TS order.
pub fn paste_action(
    input: &PasteInput,
    known_att_ids: &HashSet<String>,
    stashed_flavor: Option<String>,
    link_insertable: bool,
    session_enabled: bool,
    title: impl FnMut(&str) -> Option<String>,
) -> PasteAction {
    if let Some(mime) = input.composer_mime.as_deref() {
        if !mime.is_empty() {
            if let Some(payload) = resolve_composer_clipboard_mime(mime) {
                if parse_composer_clipboard_payload(&payload).is_some() {
                    return PasteAction::AttachmentPayload(payload);
                }
            }
        }
    }
    if input.has_files {
        return PasteAction::Consumed;
    }
    if let Some(link) = clipboard_link_data(input.clipboard.as_ref().map(ClipboardDataOwned::borrowed).as_ref()) {
        if link_insertable {
            return PasteAction::InsertLink(link);
        }
    }
    if input.plain.is_empty() {
        return PasteAction::Unhandled;
    }
    if let Some(flavor) = stashed_flavor {
        return PasteAction::StashedFlavor(flavor);
    }
    let info = paste_info(&input.plain);
    if info.long {
        return PasteAction::PastedTextPill(info.normalized);
    }
    PasteAction::PlainText(link_and_degrade(&input.plain, known_att_ids, session_enabled, title))
}

#[derive(Clone, Debug, PartialEq)]
pub enum DropAction {
    Consumed,
    Unhandled,
    /// Move the selection to the drop position, then insert the link.
    Link { at: Option<i64>, link: ClipboardLink },
    /// Move the selection to the drop position, then insert the text.
    Text { at: Option<i64>, text: LinkedPlainText },
}

/// `handleDrop`: files are consumed, moved slices are left alone, then a
/// clipboard link or plain text is inserted at the drop position.
pub fn drop_action(
    input: &PasteInput,
    moved: bool,
    drop_pos: Option<i64>,
    known_att_ids: &HashSet<String>,
    link_insertable: bool,
    session_enabled: bool,
    title: impl FnMut(&str) -> Option<String>,
) -> DropAction {
    if input.has_files {
        return DropAction::Consumed;
    }
    if moved {
        return DropAction::Unhandled;
    }
    if let Some(link) = clipboard_link_data(input.clipboard.as_ref().map(ClipboardDataOwned::borrowed).as_ref()) {
        if link_insertable {
            // `insertClipboardLink(linkData, dropPos.pos)` only runs when a
            // drop position was resolved.
            if let Some(at) = drop_pos {
                return DropAction::Link { at: Some(at), link };
            }
        }
    }
    if !input.plain.is_empty() {
        return DropAction::Text {
            at: drop_pos,
            text: link_and_degrade(&input.plain, known_att_ids, session_enabled, title),
        };
    }
    DropAction::Unhandled
}

// ---------------------------------------------------------------------------
// Initial document
// ---------------------------------------------------------------------------

/// `textToDoc(text, { reviveMentions: true, attachmentKindFor })`.
pub fn text_to_doc_node(text: &str, entries: &[AttachmentEntry]) -> ComposerNodeJson {
    let kinds: AttachmentKindSource = entries
        .iter()
        .map(|entry| (entry.att_id.clone(), entry.kind.as_str().to_string()))
        .collect();
    let host = InlineLinksCodecHost { attachment_kinds: Some(kinds) };
    let doc = text_to_doc_with(text, &TextToDocOptions { revive_mentions: true }, &host);
    doc_node_from_composer(&doc)
}

/// `ComposerDocNode` → the snapshot node JSON.
pub fn doc_node_from_composer(doc: &ComposerDocNode) -> ComposerNodeJson {
    match doc {
        ComposerDocNode::Doc { content } => ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: Value::Array(content.iter().map(composer_child_json).collect()),
            text: String::new(),
        },
        ComposerDocNode::Paragraph { content } => ComposerNodeJson {
            r#type: "paragraph".to_string(),
            attrs: Value::Null,
            content: Value::Array(content.iter().map(composer_child_json).collect()),
            text: String::new(),
        },
        ComposerDocNode::Text(text) => ComposerNodeJson {
            r#type: "text".to_string(),
            attrs: Value::Null,
            content: Value::Null,
            text: text.clone(),
        },
        other => ComposerNodeJson {
            r#type: atom_type(other).to_string(),
            attrs: atom_attrs(other),
            content: Value::Null,
            text: String::new(),
        },
    }
}

fn composer_child_json(node: &ComposerDocNode) -> Value {
    doc_node_from_composer(node).to_json()
}

fn atom_type(node: &ComposerDocNode) -> &'static str {
    match node {
        ComposerDocNode::Mention { .. } => "mention",
        ComposerDocNode::Attachment(_) => "attachment",
        ComposerDocNode::Quote(_) => "quote",
        ComposerDocNode::BrowserReference(_) => "browser_reference",
        ComposerDocNode::PastedText(_) => "pasted_text",
        ComposerDocNode::Link(_) => "link",
        _ => "unknown",
    }
}

fn atom_attrs(node: &ComposerDocNode) -> Value {
    match node {
        ComposerDocNode::Mention { attrs, raw_dest } => {
            let mut attrs = attrs.clone();
            if let (Some(record), Some(raw)) = (attrs.as_object_mut(), raw_dest) {
                record.insert("rawDest".into(), Value::String(raw.clone()));
            }
            attrs
        }
        ComposerDocNode::Attachment(attrs)
        | ComposerDocNode::Quote(attrs)
        | ComposerDocNode::BrowserReference(attrs)
        | ComposerDocNode::PastedText(attrs)
        | ComposerDocNode::Link(attrs) => attrs.clone(),
        _ => Value::Null,
    }
}

/// The paragraphs of a parsed text document.
pub fn composer_paragraphs(node: &ComposerDocNode) -> Vec<Vec<PmInline>> {
    let ComposerDocNode::Doc { content } = node else {
        return Vec::new();
    };
    content
        .iter()
        .filter_map(|paragraph| match paragraph {
            ComposerDocNode::Paragraph { content } => {
                let children: Vec<PmInline> = content.iter().flat_map(composer_inline_to_pm).collect();
                Some(children)
            }
            _ => None,
        })
        .collect()
}

fn composer_inline_to_pm(node: &ComposerDocNode) -> Vec<PmInline> {
    match node {
        ComposerDocNode::Text(text) => vec![PmInline::Text(text.clone())],
        ComposerDocNode::Mention { attrs, raw_dest } => vec![PmInline::Mention {
            kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
            name: attrs.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            path: attrs.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
            raw_dest: raw_dest.clone(),
        }],
        ComposerDocNode::Attachment(attrs) => vec![PmInline::Attachment {
            att_id: attrs.get("attId").and_then(Value::as_str).unwrap_or("").to_string(),
            name: attrs.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("file").to_string(),
            comment: attrs.get("comment").and_then(Value::as_str).map(str::to_string),
        }],
        ComposerDocNode::Quote(attrs) => vec![PmInline::Quote {
            text: attrs.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            comment: attrs.get("comment").and_then(Value::as_str).map(str::to_string),
            source: attrs.get("source").and_then(Value::as_str).map(str::to_string),
        }],
        ComposerDocNode::BrowserReference(attrs) => vec![PmInline::BrowserReference {
            label: attrs.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
            ref_id: attrs.get("refId").and_then(Value::as_str).unwrap_or("").to_string(),
        }],
        ComposerDocNode::PastedText(attrs) => vec![PmInline::PastedText(
            attrs.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
        )],
        ComposerDocNode::Link(attrs) => vec![PmInline::Link {
            href: attrs.get("href").and_then(Value::as_str).unwrap_or("").to_string(),
            label: attrs.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
            kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("web").to_string(),
            custom_label: attrs.get("customLabel").and_then(Value::as_bool),
        }],
        ComposerDocNode::Doc { .. } | ComposerDocNode::Paragraph { .. } => Vec::new(),
    }
}

/// `composerSnapshotDocument(snapshot)` converted to the inline model.
pub fn composer_doc_from_node(node: &ComposerNodeJson) -> ComposerDocNode {
    let mut paragraphs = Vec::new();
    for paragraph in node.content.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let mut content = Vec::new();
        for child in paragraph.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
            let segment = match child.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" => ComposerDocNode::Text(child.get("text").and_then(Value::as_str).unwrap_or("").to_string()),
                "mention" => ComposerDocNode::Mention {
                    raw_dest: attrs.get("rawDest").and_then(Value::as_str).map(str::to_string),
                    attrs,
                },
                "attachment" => ComposerDocNode::Attachment(attrs),
                "quote" => ComposerDocNode::Quote(attrs),
                "browser_reference" => ComposerDocNode::BrowserReference(attrs),
                "pasted_text" => ComposerDocNode::PastedText(attrs),
                "link" => ComposerDocNode::Link(attrs),
                _ => continue,
            };
            content.push(segment);
        }
        paragraphs.push(ComposerDocNode::Paragraph { content });
    }
    ComposerDocNode::Doc { content: paragraphs }
}

/// `EditorState.create` over a node JSON: doc from the content, selection at
/// the end. `TextSelection.atEnd` resolves to `doc.content.size - 1`, which
/// for the composer schema is the last paragraph's inline end.
pub fn hydrate_state(node: &ComposerNodeJson) -> EditorState {
    let mut paragraphs = Vec::new();
    for paragraph in node.content.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let children = paragraph
            .get("content")
            .and_then(Value::as_array)
            .map(|inline| inline.iter().filter_map(inline_from_json).collect())
            .unwrap_or_default();
        paragraphs.push(crate::packages::app_composer::src::model::positionMapping::PmParagraph { children });
    }
    let doc = PmDoc::from_paragraphs(paragraphs);
    let end = (doc.content_size() - 1).max(1);
    EditorState { doc, selection: Selection { anchor: end, head: end } }
}

/// `docToText(doc)` for a snapshot node: paragraphs joined by a newline,
/// inline atoms contributing their wire text (`textBetween(0, size, '\n')`).
pub fn doc_node_to_text(node: &ComposerNodeJson) -> String {
    let mut out = String::new();
    let mut first = true;
    for paragraph in node.content.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        if !first {
            out.push('\n');
        }
        first = false;
        for child in paragraph.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            match child.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" => out.push_str(child.get("text").and_then(Value::as_str).unwrap_or("")),
                "mention" => {
                    let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
                    out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_mention(
                        attrs.get("kind").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("name").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("path").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("rawDest").and_then(Value::as_str),
                    ));
                }
                "attachment" => {
                    let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
                    out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_attachment(
                        attrs.get("attId").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("name").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("comment").and_then(Value::as_str),
                    ));
                }
                "quote" => {
                    let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
                    out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_quote(
                        attrs.get("text").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("comment").and_then(Value::as_str),
                        attrs.get("source").and_then(Value::as_str),
                    ));
                }
                "browser_reference" => {
                    let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
                    out.push_str(&crate::packages::app_composer::src::model::wire_codec::serialize_browser_reference_wire(
                        attrs.get("label").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("refId").and_then(Value::as_str).unwrap_or(""),
                    ));
                }
                "pasted_text" => {
                    let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
                    out.push_str(&crate::packages::app_composer::src::model::wire_codec::serialize_pasted_text(
                        attrs.get("text").and_then(Value::as_str).unwrap_or(""),
                    ));
                }
                "link" => {
                    let attrs = child.get("attrs").cloned().unwrap_or(Value::Null);
                    out.push_str(&crate::packages::app_composer::src::model::positionMapping::serialize_link(
                        attrs.get("href").and_then(Value::as_str).unwrap_or(""),
                        attrs.get("label").and_then(Value::as_str).unwrap_or(""),
                    ));
                }
                _ => {}
            }
        }
    }
    out
}

fn inline_from_json(value: &Value) -> Option<PmInline> {
    let node_type = value.get("type").and_then(Value::as_str)?;
    let attrs = value.get("attrs");
    match node_type {
        "text" => Some(PmInline::Text(value.get("text").and_then(Value::as_str).unwrap_or("").to_string())),
        "mention" => {
            let attrs = attrs?;
            Some(PmInline::Mention {
                kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                name: attrs.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                path: attrs.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                raw_dest: attrs.get("rawDest").and_then(Value::as_str).map(str::to_string),
            })
        }
        "attachment" => {
            let attrs = attrs?;
            Some(PmInline::Attachment {
                att_id: attrs.get("attId").and_then(Value::as_str).unwrap_or("").to_string(),
                name: attrs.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("file").to_string(),
                comment: attrs.get("comment").and_then(Value::as_str).map(str::to_string),
            })
        }
        "quote" => {
            let attrs = attrs?;
            Some(PmInline::Quote {
                text: attrs.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                comment: attrs.get("comment").and_then(Value::as_str).map(str::to_string),
                source: attrs.get("source").and_then(Value::as_str).map(str::to_string),
            })
        }
        "browser_reference" => {
            let attrs = attrs?;
            Some(PmInline::BrowserReference {
                label: attrs.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                ref_id: attrs.get("refId").and_then(Value::as_str).unwrap_or("").to_string(),
            })
        }
        "pasted_text" => {
            let attrs = attrs?;
            Some(PmInline::PastedText(attrs.get("text").and_then(Value::as_str).unwrap_or("").to_string()))
        }
        "link" => {
            let attrs = attrs?;
            Some(PmInline::Link {
                href: attrs.get("href").and_then(Value::as_str).unwrap_or("").to_string(),
                label: attrs.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("web").to_string(),
                custom_label: attrs.get("customLabel").and_then(Value::as_bool),
            })
        }
        _ => None,
    }
}

/// The constructor's initial document: a parsed snapshot or `textToDoc`.
pub fn initial_editor_state(
    text: &str,
    snapshot: Option<&Value>,
    entries: &[AttachmentEntry],
) -> Result<EditorState, &'static str> {
    match snapshot {
        Some(value) => {
            let parsed = parse_composer_snapshot(value).ok_or("Invalid composer snapshot")?;
            Ok(hydrate_state(&composer_snapshot_document(&parsed)))
        }
        None => Ok(hydrate_state(&text_to_doc_node(text, entries))),
    }
}

pub fn document_node_json(doc: &PmDoc) -> ComposerNodeJson {
    let content = doc.paragraphs.iter().map(|paragraph| {
        let children: Vec<Value> = paragraph.children.iter().filter_map(|child| {
            let (node_type, mut attrs) = match child {
                PmInline::Text(text) => return if text.is_empty() { None } else { Some(json!({ "type": "text", "text": text })) },
                PmInline::Attachment { att_id, name, kind, comment } => ("attachment", json!({ "attId": att_id, "name": name, "kind": kind, "comment": comment })),
                PmInline::Mention { kind, name, path, raw_dest } => {
                    let mut attrs = json!({ "kind": kind, "name": name, "path": path });
                    if let Some(raw) = raw_dest { attrs["rawDest"] = json!(raw); }
                    ("mention", attrs)
                }
                PmInline::Quote { text, comment, source } => ("quote", json!({ "text": text, "comment": comment, "source": source })),
                PmInline::PastedText(text) => ("pasted_text", json!({ "text": text })),
                PmInline::BrowserReference { ref_id, label } => ("browser_reference", json!({ "refId": ref_id, "label": label })),
                PmInline::Link { href, label, kind, custom_label } => {
                    let mut attrs = json!({ "href": href, "label": label, "kind": kind });
                    if let Some(custom) = custom_label { attrs["customLabel"] = json!(custom); }
                    ("link", attrs)
                }
            };
            if let Some(record) = attrs.as_object_mut() { record.retain(|_, value| !value.is_null()); }
            Some(json!({ "type": node_type, "attrs": attrs }))
        }).collect();
        json!({ "type": "paragraph", "content": children })
    }).collect();
    ComposerNodeJson { r#type: "doc".into(), content: Value::Array(content), ..Default::default() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopComposerCachedState {
    pub current: DesktopComposerHistoryState,
    pub history: Vec<DesktopComposerHistoryState>,
    pub redo_history: Vec<DesktopComposerHistoryState>,
    pub entries: Vec<AttachmentEntry>,
}

thread_local! {
    static DESKTOP_EDITOR_STATES: std::cell::RefCell<EditorStateCache<DesktopComposerCachedState>> = std::cell::RefCell::new(EditorStateCache::default());
}

pub struct DesktopComposerEditor {
    pub dom: u64,
    pub host: DesktopComposerEditorHost,
    pub state: ComposerEditorState,
    pub chrome: DesktopComposerChromeHost,
    pub frames: DesktopComposerFrameHost,
    options: crate::packages::app_composer::src::runtime::contracts::ComposerEditorOptions,
    resource_dirty: std::rc::Rc<std::cell::Cell<bool>>,
    pub attachment_labels: Vec<AttachmentViewRefresh>,
}

impl DesktopComposerEditor {
    pub fn new(dom: u64, options: crate::packages::app_composer::src::runtime::contracts::ComposerEditorOptions) -> Result<Self, &'static str> {
        let mut state = ComposerEditorState::new(options.recognize_slash_commands, Some(options.slash_commands.clone()), Some(options.attachments.initial_entries.clone()));
        let mut entries = options.attachments.get_entries.as_ref().map(|get| get()).unwrap_or_else(|| state.fallback_entries.clone());
        let parsed = options.initial_snapshot.as_ref().map(|snapshot| parse_composer_snapshot(&snapshot.to_json()).ok_or("Invalid composer snapshot")).transpose()?;
        if let Some(snapshot) = &parsed {
            for entry in &snapshot.attachments {
                if let Some(upsert) = &options.attachments.upsert_entry { upsert(entry.clone()); }
                upsert_entry_in(&mut entries, entry.clone());
            }
        }
        state.fallback_entries = entries.clone();
        let document = parsed.as_ref().map(composer_snapshot_document).unwrap_or_else(|| text_to_doc_node(&options.initial_text, &entries));
        let editor_state = hydrate_state(&document);
        let initial_ids = parsed.as_ref().map(|snapshot| snapshot.attachmentOrder.clone()).unwrap_or_else(|| entries.iter().map(|entry| entry.att_id.clone()).collect());
        let inventory = crate::packages::app_composer::src::features::attachment::inventory::init_attachment_inventory(&initial_ids, &crate::packages::app_composer::src::features::attachment::inventory::AttachmentDocNode::from_document(&editor_state.doc));
        let browser_inventory = parsed.as_ref().map(|snapshot| BrowserInventoryJson {
            references: snapshot.browserReferences.iter().map(browser_reference_from_snapshot).collect(),
            captures: snapshot.browserCaptures.iter().map(capture_from_snapshot).collect(),
        }).unwrap_or_default();
        state.browser_inventory = browser_inventory.clone();
        let resource_dirty = std::rc::Rc::new(std::cell::Cell::new(false));
        if let Some(subscribe) = &options.attachments.subscribe {
            let dirty = resource_dirty.clone();
            state.release_resource_subscription = Some(subscribe(std::rc::Rc::new(move || dirty.set(true))));
        }
        let mut editor = Self {
            dom,
            host: DesktopComposerEditorHost { state: editor_state, inventory, browser_inventory, editable: true, composition_listeners: true, ..Default::default() },
            state, chrome: DesktopComposerChromeHost::default(), frames: DesktopComposerFrameHost::default(), options,
            resource_dirty, attachment_labels: Vec::new(),
        };
        editor.refresh_attachment_labels();
        Ok(editor)
    }

    pub fn empty(dom: u64) -> Self {
        Self::new(dom, Default::default()).expect("empty composer document is valid")
    }

    pub fn is_destroyed(&self) -> bool { self.state.destroyed }
    pub fn get_text(&self) -> String { pm_doc_text(&self.host.state.doc) }

    fn entries(&self) -> Vec<AttachmentEntry> {
        self.options.attachments.get_entries.as_ref().map(|get| get()).unwrap_or_else(|| self.state.fallback_entries.clone())
    }

    fn refresh_resources(&mut self) {
        self.state.external_entries = self.options.attachments.get_entries.as_ref().map(|get| get());
        if self.resource_dirty.replace(false) && !self.state.destroyed {
            let transaction = self.host.transaction();
            self.dispatch(transaction, &[], true, None, &[]);
            crate::packages::app_composer::src::runtime::editorRegistry::notify_attachment_entry_watchers();
        }
    }

    pub fn get_snapshot(&mut self) -> ComposerDocumentSnapshot {
        self.refresh_resources();
        let doc = document_node_json(&self.host.state.doc);
        self.state.current_snapshot(&doc, &self.host.inventory.ordered_ids)
    }

    fn notify_change(&mut self, before: &DesktopComposerHistoryState, report_text: bool) {
        self.state.browser_inventory = self.host.browser_inventory.clone();
        let doc_changed = before.state.doc != self.host.state.doc;
        let inventory_changed = before.inventory != self.host.inventory;
        let references_changed = before.browser_inventory != self.host.browser_inventory;
        if report_text && doc_changed {
            if let Some(callback) = &self.options.on_change { callback(&self.get_text()); }
        }
        if inventory_changed {
            if let Some(callback) = &self.options.attachments.on_inventory_change { callback(&self.host.inventory); }
        }
        if doc_changed || references_changed {
            if let Some(callback) = &self.options.on_browser_references_change { callback(); }
        }
        if doc_changed || inventory_changed || references_changed {
            self.state.snapshot_dirty = true;
            if let Some(callback) = &self.options.on_snapshot_change { callback(); }
            self.state.schedule_chrome_update(&mut self.frames);
        }
        if before.state.selection != self.host.state.selection {
            crate::packages::app_composer::src::runtime::editorRegistry::notify_composer_selection_watchers();
        }
    }

    fn dispatch(&mut self, transaction: Transaction, operations: &[AttachmentInventoryOperation], resource_revision: bool, browser: Option<BrowserInventoryJson>, edits: &[(i64, i64, i64)]) {
        if self.state.destroyed { return; }
        let before = self.host.history_state();
        let browser_changed = browser.as_ref().is_some_and(|next| *next != before.browser_inventory);
        self.host.apply_transaction(transaction, operations, resource_revision);
        if browser_changed && self.host.history.last() != Some(&before) {
            self.host.history.push(before.clone());
            self.host.redo_history.clear();
        }
        if let Some(browser) = browser { self.host.browser_inventory = browser; }
        let active = active_browser_reference_ids(&self.host.state.doc);
        let all_captures = self.host.browser_inventory.captures.clone();
        let mut wanted = HashSet::new();
        for reference in &self.host.browser_inventory.references {
            if !active.contains(record_id(reference)) { continue; }
            let capture_id = reference.get("captureId").and_then(Value::as_str).unwrap_or("");
            if let Some(capture) = self.host.browser_inventory.capture(capture_id) {
                if capture.get("target").and_then(|target| target.get("kind")).and_then(Value::as_str) == Some("region") || reference.get("includeScreenshot").and_then(Value::as_bool) != Some(false) {
                    if let Some(id) = capture.get("screenshot").and_then(|screenshot| screenshot.get("attachmentId")).and_then(Value::as_str) { wanted.insert(id.to_string()); }
                }
            }
        }
        for id in &wanted {
            let operation = crate::packages::app_composer::src::features::attachment::inventory::activate_attachment_step(&self.host.inventory, id, None);
            self.host.inventory = crate::packages::app_composer::src::features::attachment::inventory::apply_attachment_inventory_operation(&self.host.inventory, &operation);
        }
        for capture in &all_captures {
            if let Some(id) = capture.get("screenshot").and_then(|screenshot| screenshot.get("attachmentId")).and_then(Value::as_str) {
                if wanted.contains(id) || self.host.inventory.ref_counts.get(id).copied().unwrap_or(0) > 0 { continue; }
                if let Some(operation) = crate::packages::app_composer::src::features::attachment::inventory::deactivate_attachment_step(&self.host.inventory, id) {
                    self.host.inventory = crate::packages::app_composer::src::features::attachment::inventory::apply_attachment_inventory_operation(&self.host.inventory, &operation);
                }
            }
        }
        self.host.browser_inventory.references.retain(|reference| active.contains(record_id(reference)));
        let capture_ids: HashSet<String> = self.host.browser_inventory.references.iter().filter_map(|reference| reference.get("captureId").and_then(Value::as_str).map(str::to_string)).collect();
        self.host.browser_inventory.captures.retain(|capture| capture_ids.contains(record_id(capture)));
        let max_pos = (self.host.state.doc.content_size() - 1).max(1);
        for bookmark in self.state.bookmarks.values_mut() {
            for (from, to, size) in edits {
                let map = |pos: i64| if pos < *from { pos } else if pos > *to { pos + size - (to - from) } else { from + size };
                bookmark.anchor = map(bookmark.anchor).clamp(1, max_pos);
                bookmark.head = map(bookmark.head).clamp(1, max_pos);
            }
        }
        self.notify_change(&before, true);
        self.refresh_attachment_labels();
    }

    fn dispatch_replacement(&mut self, transaction: Transaction, from: i64, to: i64, operations: &[AttachmentInventoryOperation], browser: Option<BrowserInventoryJson>) {
        let size = transaction.doc.content_size() - self.host.state.doc.content_size() + to - from;
        self.dispatch(transaction, operations, false, browser, &[(from, to, size)]);
    }

    pub fn synchronize_native_snapshot(&mut self, snapshot: &ComposerDocumentSnapshot) -> Result<(), &'static str> {
        if self.state.destroyed { return Err("Composer editor is destroyed"); }
        let parsed = parse_composer_snapshot(&snapshot.to_json()).ok_or("Invalid composer snapshot")?;
        let next = hydrate_state(&composer_snapshot_document(&parsed));
        let before = self.host.state.clone();
        let mut operations = Vec::new();
        let mut inventory = self.host.inventory.clone();
        for id in self.host.inventory.ordered_ids.clone() {
            if !snapshot.attachmentOrder.contains(&id) {
                if let Some(operation) = crate::packages::app_composer::src::features::attachment::inventory::deactivate_attachment_step(&inventory, &id) {
                    inventory = crate::packages::app_composer::src::features::attachment::inventory::apply_attachment_inventory_operation(&inventory, &operation);
                    operations.push(operation);
                }
            }
        }
        for (index, id) in snapshot.attachmentOrder.iter().enumerate() {
            let operation = if inventory.active_ids.contains(id) {
                crate::packages::app_composer::src::features::attachment::inventory::reorder_attachment_step(&inventory, id, index)
            } else { Some(crate::packages::app_composer::src::features::attachment::inventory::activate_attachment_step(&inventory, id, Some(index))) };
            if let Some(operation) = operation {
                inventory = crate::packages::app_composer::src::features::attachment::inventory::apply_attachment_inventory_operation(&inventory, &operation);
                operations.push(operation);
            }
        }
        let old_text = self.get_text();
        let new_text = doc_node_to_text(&parsed.doc);
        let old_units: Vec<u16> = old_text.encode_utf16().collect();
        let new_units: Vec<u16> = new_text.encode_utf16().collect();
        let prefix = old_units.iter().zip(&new_units).take_while(|(left, right)| left == right).count();
        let suffix = old_units[prefix..].iter().rev().zip(new_units[prefix..].iter().rev()).take_while(|(left, right)| left == right).count();
        let from = text_offset_to_pos(&before.doc, prefix as i64);
        let to = text_offset_to_pos(&before.doc, old_units.len().saturating_sub(suffix) as i64);
        let inserted = text_offset_to_pos(&next.doc, new_units.len().saturating_sub(suffix) as i64) - text_offset_to_pos(&next.doc, prefix as i64);
        let resource_revision = self.entries() != snapshot.attachments;
        self.state.fallback_entries = snapshot.attachments.clone();
        let browser = BrowserInventoryJson { references: parsed.browserReferences.iter().map(browser_reference_from_snapshot).collect(), captures: parsed.browserCaptures.iter().map(capture_from_snapshot).collect() };
        self.state.snapshot_dirty = true;
        self.dispatch(Transaction { doc: next.doc, selection: next.selection, scroll_into_view: false }, &operations, resource_revision, Some(browser), &[(from, to, inserted)]);
        Ok(())
    }

    pub fn set_snapshot(&mut self, snapshot: &ComposerDocumentSnapshot) -> Result<(), &'static str> {
        let parsed = parse_composer_snapshot(&snapshot.to_json()).ok_or("Invalid composer snapshot")?;
        if self.state.destroyed { return Err("Composer editor is destroyed"); }
        let before = self.host.history_state();
        self.state.bookmarks.clear();
        if self.options.attachments.get_entries.is_none() { self.state.fallback_entries = parsed.attachments.clone(); }
        else {
            for entry in &parsed.attachments { self.upsert_resource(entry.clone()); }
        }
        self.host.state = hydrate_state(&composer_snapshot_document(&parsed));
        self.host.inventory = crate::packages::app_composer::src::features::attachment::inventory::init_attachment_inventory(&parsed.attachmentOrder, &crate::packages::app_composer::src::features::attachment::inventory::AttachmentDocNode::from_document(&self.host.state.doc));
        self.host.browser_inventory = BrowserInventoryJson { references: parsed.browserReferences.iter().map(browser_reference_from_snapshot).collect(), captures: parsed.browserCaptures.iter().map(capture_from_snapshot).collect() };
        self.host.history.clear();
        self.host.redo_history.clear();
        self.state.external_entries = self.options.attachments.get_entries.as_ref().map(|get| get());
        self.state.snapshot_dirty = true;
        self.notify_change(&before, false);
        if let Some(callback) = &self.options.on_change { callback(&self.get_text()); }
        self.refresh_attachment_labels();
        Ok(())
    }

    pub fn set_text(&mut self, text: &str, entries: Option<Vec<AttachmentEntry>>) {
        if self.state.destroyed { return; }
        let entries = entries.unwrap_or_else(|| self.entries());
        let document = text_to_doc_node(text, &entries);
        let before = self.host.history_state();
        self.state.bookmarks.clear();
        if self.options.attachments.get_entries.is_none() { self.state.fallback_entries = entries.clone(); }
        self.host.state = hydrate_state(&document);
        let ids: Vec<_> = entries.iter().map(|entry| entry.att_id.clone()).collect();
        self.host.inventory = crate::packages::app_composer::src::features::attachment::inventory::init_attachment_inventory(&ids, &crate::packages::app_composer::src::features::attachment::inventory::AttachmentDocNode::from_document(&self.host.state.doc));
        self.host.browser_inventory = BrowserInventoryJson::default();
        self.host.history.clear();
        self.host.redo_history.clear();
        self.state.snapshot_dirty = true;
        self.notify_change(&before, false);
        self.refresh_attachment_labels();
    }

    pub fn save_selection_bookmark(&mut self) -> String { self.state.save_selection_bookmark(&self.host.state) }
    pub fn restore_selection_bookmark(&mut self, id: &str) -> bool {
        let Some(selection) = self.state.bookmarks.remove(id) else { return false; };
        let mut transaction = self.host.transaction();
        transaction.selection = selection;
        self.dispatch(transaction, &[], false, None, &[]);
        true
    }
    pub fn discard_selection_bookmark(&mut self, id: &str) { self.state.discard_selection_bookmark(id); }
    pub fn get_browser_reference_data(&self) -> ReferenceData { reference_data(&self.host.browser_inventory) }

    pub fn insert_browser_reference(&mut self, capture: &Value, reference: &Value, range: Option<CommandRange>) -> Result<(), &'static str> {
        let plan = plan_insert_browser_reference(&self.host.state, &self.host.browser_inventory, capture, reference, range)?;
        let mut browser = self.host.browser_inventory.clone();
        browser.upsert_reference(plan.reference);
        if let Some(capture) = plan.capture { browser.upsert_capture(capture); }
        let (doc, caret) = replace_range_with(&self.host.state.doc, plan.from, plan.to, vec![browser_reference_node(&plan.ref_id, &plan.label), PmInline::Text(" ".into())]);
        self.dispatch_replacement(Transaction { doc, selection: Selection { anchor: caret, head: caret }, scroll_into_view: true }, plan.from, plan.to, &[], Some(browser));
        Ok(())
    }

    pub fn update_browser_reference(&mut self, id: &str, comment: &str, include_screenshot: Option<bool>) -> Result<(), &'static str> {
        if let Some(update) = plan_update_browser_reference(&self.host.browser_inventory, &self.host.state.doc, id, comment, include_screenshot)? {
            let mut browser = self.host.browser_inventory.clone();
            browser.upsert_reference(update.after);
            let transaction = self.host.transaction();
            self.dispatch(transaction, &[], false, Some(browser), &[]);
        }
        Ok(())
    }

    pub fn insert_text_at(&mut self, offset: i64, text: &str, revive_mentions: Option<bool>) {
        let pos = text_offset_to_pos(&self.host.state.doc, offset);
        let kinds = self.entries().into_iter().map(|entry| (entry.att_id, entry.kind.as_str().to_string())).collect();
        let parsed = text_to_doc_with(&normalize_crlf(text), &TextToDocOptions { revive_mentions: revive_mentions.unwrap_or(true) }, &InlineLinksCodecHost { attachment_kinds: Some(kinds) });
        let (doc, caret) = insert_doc_at(&self.host.state.doc, pos, &parsed);
        self.dispatch_replacement(Transaction { doc, selection: Selection { anchor: caret, head: caret }, scroll_into_view: true }, pos, pos, &[], None);
    }

    pub fn replace_text_range(&mut self, range: CommandRange, text: &str, focus: Option<bool>) {
        let from = text_offset_to_pos(&self.host.state.doc, range.start as i64);
        let to = text_offset_to_pos(&self.host.state.doc, range.end as i64);
        let transaction = build_text_range_replacement(&self.host.state, text, (range.start as i64, range.end as i64));
        self.dispatch_replacement(transaction, from, to, &[], None);
        if focus != Some(false) { self.host.focus(); }
    }

    pub fn insert_mention(&mut self, attrs: &Value, range: CommandRange) {
        let from = text_offset_to_pos(&self.host.state.doc, range.start as i64);
        let to = text_offset_to_pos(&self.host.state.doc, range.end as i64);
        let transaction = build_mention_insertion(&self.host.state, attrs, (range.start as i64, range.end as i64));
        self.dispatch_replacement(transaction, from, to, &[], None);
        self.host.focus();
    }

    pub fn get_skill_mentions(&self) -> Vec<SkillMentionRef> { collect_skill_mentions(&self.host.state.doc) }

    pub fn insert_attachment(&mut self, attrs: &Value, target: Option<crate::packages::app_composer::src::runtime::contracts::AttachmentTarget>) {
        let range = crate::packages::app_composer::src::runtime::contracts::attachment_target_range(target).map(|range| CommandRange { start: range.start, end: range.end });
        self.insert_attachments(&[AttachmentInsertItem { attrs: attrs.clone(), range, pos: None, reference: true }]);
    }

    pub fn insert_attachments(&mut self, items: &[AttachmentInsertItem]) {
        let initial = AttachmentInventoryView::from_state(&self.host.inventory);
        let Some(plan) = plan_insert_attachments(&self.host.state, items, &mut |_| initial.clone()) else { return; };
        let mut transaction = self.host.transaction();
        let mut operations = Vec::new();
        let mut edits = Vec::new();
        for (item, action) in items.iter().zip(plan.actions) {
            match action {
                AttachmentInsertAction::Insert { transaction: next, activate } => {
                    let range = item.range.or_else(|| item.pos.map(|pos| CommandRange { start: pos.max(0) as usize, end: pos.max(0) as usize }));
                    let (from, to) = range.map(|range| (text_offset_to_pos(&transaction.doc, range.start as i64), text_offset_to_pos(&transaction.doc, range.end as i64))).unwrap_or((transaction.selection.from(), transaction.selection.to()));
                    edits.push((from, to, next.doc.content_size() - transaction.doc.content_size() + to - from));
                    transaction = next;
                    operations.extend(activate);
                }
                AttachmentInsertAction::DeleteDuplicate { from, to, activate } => {
                    let (doc, caret) = replace_range_with(&transaction.doc, from, to, Vec::new());
                    transaction.doc = doc;
                    transaction.selection = Selection { anchor: caret, head: caret };
                    edits.push((from, to, 0));
                    operations.extend(activate);
                }
                AttachmentInsertAction::Activate(operation) => operations.push(operation),
                AttachmentInsertAction::Skip => {}
            }
        }
        if let Some(selection) = plan.selection { transaction.selection = selection; }
        transaction.scroll_into_view = true;
        self.dispatch(transaction, &operations, false, None, &edits);
        self.host.focus();
    }

    pub fn activate_attachment(&mut self, att_id: &str, index: Option<usize>) {
        if self.host.inventory.active_ids.contains(att_id) { return; }
        let operation = crate::packages::app_composer::src::features::attachment::inventory::activate_attachment_step(&self.host.inventory, att_id, index);
        let transaction = self.host.transaction();
        self.dispatch(transaction, &[operation], false, None, &[]);
    }

    pub fn reorder_attachment(&mut self, att_id: &str, to: usize) {
        if let Some(operation) = crate::packages::app_composer::src::features::attachment::inventory::reorder_attachment_step(&self.host.inventory, att_id, to) {
            let transaction = self.host.transaction();
            self.dispatch(transaction, &[operation], false, None, &[]);
        }
    }

    fn remove_references(&mut self, att_id: &str, operation: Option<AttachmentInventoryOperation>) {
        let deletions = plan_remove_attachment_references(&self.host.state.doc, att_id).unwrap_or_default();
        if deletions.is_empty() && operation.is_none() { return; }
        let mut transaction = self.host.transaction();
        let mut edits = Vec::new();
        for (from, to) in deletions {
            let (doc, caret) = replace_range_with(&transaction.doc, from, to, Vec::new());
            transaction.doc = doc;
            let map = |pos: i64| if pos < from { pos } else if pos > to { pos - (to - from) } else { caret };
            transaction.selection = Selection { anchor: map(transaction.selection.anchor), head: map(transaction.selection.head) };
            edits.push((from, to, 0));
        }
        transaction.scroll_into_view = true;
        self.dispatch(transaction, &operation.into_iter().collect::<Vec<_>>(), false, None, &edits);
        self.host.focus();
    }
    pub fn deactivate_attachment(&mut self, att_id: &str) {
        let operation = crate::packages::app_composer::src::features::attachment::inventory::deactivate_attachment_step(&self.host.inventory, att_id);
        if operation.is_some() { self.remove_references(att_id, operation); }
    }
    pub fn remove_attachment_references(&mut self, att_id: &str) { self.remove_references(att_id, None); }

    pub fn insert_attachment_with_text(&mut self, attrs: &Value, text: &str, pos: Option<i64>, entry: Option<AttachmentEntry>) {
        if let Some(entry) = entry { self.upsert_resource(entry); }
        let from = pos.map(|pos| text_offset_to_pos(&self.host.state.doc, pos)).unwrap_or(self.host.state.selection.from());
        let to = if pos.is_some() { from } else { self.host.state.selection.to() };
        let transaction = build_attachment_with_text_insertion(&self.host.state, attrs, text, pos);
        let id = attrs.get("attId").and_then(Value::as_str).unwrap_or("");
        let operations = if self.host.inventory.active_ids.contains(id) { Vec::new() } else { vec![crate::packages::app_composer::src::features::attachment::inventory::activate_attachment_step(&self.host.inventory, id, None)] };
        self.dispatch_replacement(transaction, from, to, &operations, None);
        self.host.focus();
    }

    pub fn insert_quote(&mut self, attrs: &Value, comment: Option<&str>) {
        let from = self.host.state.selection.from();
        let to = self.host.state.selection.to();
        let transaction = build_quote_insertion(&self.host.state, attrs, comment);
        self.dispatch_replacement(transaction, from, to, &[], None);
        self.host.focus();
    }

    fn upsert_resource(&mut self, entry: AttachmentEntry) {
        if let Some(upsert) = &self.options.attachments.upsert_entry { upsert(entry); }
        else { upsert_entry_in(&mut self.state.fallback_entries, entry); }
        self.state.snapshot_dirty = true;
    }

    pub fn upsert_attachment_entry(&mut self, entry: AttachmentEntry) {
        self.upsert_resource(entry);
        self.resource_dirty.set(false);
        let transaction = self.host.transaction();
        self.dispatch(transaction, &[], true, None, &[]);
        crate::packages::app_composer::src::runtime::editorRegistry::notify_attachment_entry_watchers();
    }
    pub fn update_attachment_entry(&mut self, att_id: &str, patch: crate::packages::app_composer::src::features::attachment::entry::AttachmentEntryPatch) {
        if let Some(patch_entry) = &self.options.attachments.patch_entry { patch_entry(att_id, patch); }
        else if let Some(entry) = self.state.fallback_entries.iter_mut().find(|entry| entry.att_id == att_id) { patch.apply_to(entry); }
        self.state.snapshot_dirty = true;
        self.resource_dirty.set(false);
        let transaction = self.host.transaction();
        self.dispatch(transaction, &[], true, None, &[]);
        crate::packages::app_composer::src::runtime::editorRegistry::notify_attachment_entry_watchers();
    }
    pub fn get_attachment_entries(&self) -> Vec<AttachmentEntry> {
        self.entries().into_iter().map(|mut entry| { entry.ref_count = self.host.inventory.ref_counts.get(&entry.att_id).copied().unwrap_or(0) as f64; entry }).collect()
    }
    pub fn get_attachment_inventory(&mut self) -> AttachmentInventoryState { self.refresh_resources(); self.host.inventory.clone() }
    pub fn get_ordered_attachment_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for paragraph in &self.host.state.doc.paragraphs {
            for child in &paragraph.children {
                if let PmInline::Attachment { att_id, .. } = child { if !ids.contains(att_id) { ids.push(att_id.clone()); } }
            }
        }
        ids
    }
    pub fn refresh_attachment_labels(&mut self) {
        self.attachment_labels.clear();
        for paragraph in &self.host.state.doc.paragraphs {
            for child in &paragraph.children {
                if let PmInline::Attachment { att_id, name, kind, comment } = child {
                    let display_name = if matches!(kind.as_str(), "image" | "video") {
                        self.entries().iter().find(|entry| entry.att_id == *att_id).and_then(|entry| self.options.attachments.reference_name.as_ref().map(|reference_name| reference_name(entry))).unwrap_or_else(|| name.clone())
                    } else { name.clone() };
                    self.attachment_labels.push(AttachmentViewRefresh { att_id: att_id.clone(), aria_label: attachment_aria_label(comment.as_deref().unwrap_or(""), &display_name), label_text: attachment_name_label(&display_name) });
                }
            }
        }
    }

    pub fn insert_newline_at_caret(&mut self) {
        let Some(plan) = plan_split_block(&self.host.state) else { return; };
        let from = self.host.state.selection.from();
        let to = self.host.state.selection.to();
        let (doc, caret) = replace_range_with(&self.host.state.doc, from, to, Vec::new());
        let next_caret = split_block_caret(&doc, caret);
        let doc = split_block_at(&doc, caret);
        self.dispatch_replacement(Transaction { doc, selection: Selection { anchor: next_caret, head: next_caret }, scroll_into_view: true }, from, to, &[], None);
    }
    pub fn set_work_mode(&mut self, spec: Option<WorkModePillSpec>) { self.state.set_work_mode(spec, &mut self.chrome, &mut self.frames); }
    pub fn set_placeholder(&mut self, text: &str, allow_whitespace: Option<bool>) { self.state.set_placeholder(text, allow_whitespace, &mut self.chrome, &mut self.frames); }
    pub fn set_slash_commands(&mut self, commands: Vec<SlashCommand>) { self.state.set_slash_commands(commands, &mut self.host); self.state.schedule_chrome_update(&mut self.frames); }
    pub fn text_offset_at_coords(&mut self, left: f64, top: f64) -> Option<i64> { self.host.pos_at_coords(left, top).map(|pos| pos_to_text_offset(&self.host.state.doc, pos)) }
    pub fn set_editable(&mut self, editable: bool) { self.state.set_editable(editable, &mut self.host); }
    pub fn selection_start(&self) -> Option<i64> { Some(pos_to_text_offset(&self.host.state.doc, self.host.state.selection.from())) }
    pub fn selection_end(&self) -> Option<i64> { Some(pos_to_text_offset(&self.host.state.doc, self.host.state.selection.to())) }
    pub fn set_selection_range(&mut self, start: i64, end: i64) {
        let mut transaction = self.host.transaction();
        transaction.selection = Selection { anchor: text_offset_to_pos(&transaction.doc, start), head: text_offset_to_pos(&transaction.doc, end) };
        transaction.scroll_into_view = true;
        self.dispatch(transaction, &[], false, None, &[]);
    }
    pub fn focus(&mut self) { if !self.state.destroyed { self.host.focus(); } }
    pub fn handle_key_down(&self, key: &str) -> bool { self.options.handle_key_down.as_ref().is_some_and(|handler| handler(key)) }
    pub fn blur(&mut self) { self.host.focused = false; if let Some(callback) = &self.options.on_blur { callback(); } }
    pub fn dismiss_work_mode(&self) { if let Some(callback) = &self.options.on_work_mode_dismiss { callback(); } }
    pub fn composition_start(&self) { if let Some(callback) = &self.options.on_composition_start { callback(); } }
    pub fn composition_end(&self) { if let Some(callback) = &self.options.on_composition_end { callback(); } }
    pub fn open_browser_reference(&self, id: &str, anchor: u64) { if let Some(callback) = &self.options.on_browser_reference_open { callback(id, anchor); } }
    pub fn run_history(&mut self, command: &str) -> bool {
        let before = self.host.history_state();
        if !self.host.run_history(command) { return false; }
        self.state.bookmarks.clear();
        self.notify_change(&before, true);
        self.refresh_attachment_labels();
        true
    }
    pub fn stash_state(&self, session_id: &str) {
        let state = DesktopComposerCachedState { current: self.host.history_state(), history: self.host.history.clone(), redo_history: self.host.redo_history.clone(), entries: self.entries() };
        DESKTOP_EDITOR_STATES.with(|cache| { cache.borrow_mut().stash(session_id, state); });
    }
    pub fn restore_state(&mut self, session_id: &str) -> bool {
        let Some(state) = DESKTOP_EDITOR_STATES.with(|cache| cache.borrow_mut().take(session_id)) else { return false; };
        let before = self.host.history_state();
        self.state.bookmarks.clear();
        self.host.restore_history_state(state.current);
        self.host.history = state.history;
        self.host.redo_history = state.redo_history;
        if self.options.attachments.get_entries.is_none() { self.state.fallback_entries = state.entries; }
        self.state.snapshot_dirty = true;
        self.notify_change(&before, false);
        self.refresh_attachment_labels();
        true
    }
    pub fn discard_stashed_state(session_id: &str) { DESKTOP_EDITOR_STATES.with(|cache| cache.borrow_mut().discard(session_id)); }
    pub fn clear_stashed_states() { DESKTOP_EDITOR_STATES.with(|cache| { cache.borrow_mut().clear(); }); }
    pub fn destroy(&mut self) {
        if self.state.destroyed { return; }
        self.state.destroy(&mut self.host, &mut self.chrome, &mut self.frames);
    }
}

impl crate::packages::app_composer::src::runtime::textField::TextFieldLike for DesktopComposerEditor {
    fn selection_start(&self) -> Option<i64> { DesktopComposerEditor::selection_start(self) }
    fn selection_end(&self) -> Option<i64> { DesktopComposerEditor::selection_end(self) }
    fn set_selection_range(&mut self, start: i64, end: i64) { DesktopComposerEditor::set_selection_range(self, start, end); }
    fn focus(&mut self) { DesktopComposerEditor::focus(self); }
    fn inline_text_run_start(&self) -> Option<i64> { let resolved = self.host.state.doc.resolved_at(self.host.state.selection.from()); Some(inline_run_start_offset(&self.host.state.doc, &resolved)) }
    fn inline_text_run_end(&self) -> Option<i64> { let resolved = self.host.state.doc.resolved_at(self.host.state.selection.from()); Some(inline_run_end_offset(&self.host.state.doc, &resolved)) }
}

impl Drop for DesktopComposerEditor {
    fn drop(&mut self) { self.destroy(); }
}

pub fn create_composer_editor(dom: u64, options: crate::packages::app_composer::src::runtime::contracts::ComposerEditorOptions) -> Result<DesktopComposerEditor, &'static str> {
    DesktopComposerEditor::new(dom, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::features::attachment::entry::AttachmentKind;
    use crate::packages::app_composer::src::model::positionMapping::PmParagraph;

    fn para(children: Vec<PmInline>) -> PmParagraph {
        PmParagraph { children }
    }

    fn text_state(text: &str) -> EditorState {
        let doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text(text.to_string())])]);
        let end = (doc.content_size() - 1).max(1);
        EditorState { doc, selection: Selection { anchor: end, head: end } }
    }

    fn command(name: &str) -> SlashCommand {
        SlashCommand::new(name, "desc")
    }

    fn command_with_hint(name: &str) -> SlashCommand {
        let mut item = SlashCommand::new(name, "desc");
        item.arg_hint = Some("commands.model.argHint".to_string());
        item
    }

    #[core::prelude::v1::test]
    fn concrete_editor_preserves_rich_attributes_through_snapshot_and_history() {
        let document = ComposerNodeJson { r#type: "doc".into(), content: json!([{ "type": "paragraph", "content": [
            { "type": "mention", "attrs": { "kind": "file", "name": "Read me", "path": "a b.rs", "rawDest": "file:a%20b.rs" } },
            { "type": "text", "text": " " },
            { "type": "link", "attrs": { "kind": "web", "href": "https://example.test/sessions/s1", "label": "Custom", "customLabel": true } },
            { "type": "attachment", "attrs": { "attId": "f1", "name": "src", "kind": "folder" } }
        ] }]), ..Default::default() };
        let entry = AttachmentEntry::new("f1", "path:src", AttachmentKind::Folder, "src");
        let snapshot = ComposerDocumentSnapshot::new(document.clone(), vec![entry], vec!["f1".into()], Vec::new(), Vec::new());
        let mut editor = DesktopComposerEditor::empty(7001);
        editor.set_snapshot(&snapshot).unwrap();
        assert_eq!(editor.get_snapshot().doc, document);
        assert_eq!(editor.get_attachment_inventory().ref_counts.get("f1"), Some(&1));
        let before = editor.get_text();
        editor.insert_text_at(0, "hello ", Some(false));
        assert!(editor.get_text().starts_with("hello "));
        assert!(editor.run_history("undo"));
        assert_eq!(editor.get_text(), before);
        assert!(editor.run_history("redo"));
        assert!(editor.get_text().starts_with("hello "));
        editor.destroy();
        assert!(editor.is_destroyed());
    }

    #[core::prelude::v1::test]
    fn concrete_editor_cache_restores_scoped_history_and_set_snapshot_resets_it() {
        let mut editor = DesktopComposerEditor::empty(7002);
        editor.set_text("A", None);
        editor.insert_text_at(1, "1", Some(false));
        editor.stash_state("editor-scoped-history-a");
        editor.set_text("B", None);
        assert!(!editor.run_history("undo"));
        editor.insert_text_at(1, "2", Some(false));
        editor.stash_state("editor-scoped-history-b");
        assert!(editor.restore_state("editor-scoped-history-a"));
        assert_eq!(editor.get_text(), "A1");
        assert!(editor.run_history("undo"));
        assert_eq!(editor.get_text(), "A");
        assert!(!editor.run_history("undo"));
        assert!(editor.restore_state("editor-scoped-history-b"));
        assert_eq!(editor.get_text(), "B2");
        let snapshot = editor.get_snapshot();
        editor.set_snapshot(&snapshot).unwrap();
        assert!(!editor.run_history("undo"));
        assert!(!editor.restore_state("editor-scoped-history-a"));
    }

    #[core::prelude::v1::test]
    fn concrete_editor_browser_screenshot_and_reference_history_are_atomic() {
        let mut editor = DesktopComposerEditor::empty(7003);
        let mut screenshot = AttachmentEntry::new("shot", "shot-key", AttachmentKind::Image, "shot.png");
        screenshot.purpose = Some("browser-screenshot".into());
        screenshot.file_id = Some("shot".into());
        editor.upsert_attachment_entry(screenshot);
        let mut capture = capture_json("cap-editor", "Region");
        capture["screenshot"] = json!({ "attachmentId": "shot" });
        editor.insert_browser_reference(&capture, &json!({ "id": "ref-editor", "captureId": "cap-editor" }), None).unwrap();
        assert!(editor.get_attachment_inventory().active_ids.contains("shot"));
        assert_eq!(editor.get_browser_reference_data().references.len(), 1);
        assert!(editor.run_history("undo"));
        assert!(!editor.get_attachment_inventory().active_ids.contains("shot"));
        assert!(editor.get_browser_reference_data().references.is_empty());
        assert!(editor.run_history("redo"));
        assert!(editor.get_attachment_inventory().active_ids.contains("shot"));
        assert_eq!(editor.get_browser_reference_data().references.len(), 1);
    }

    #[core::prelude::v1::test]
    fn concrete_editor_maps_selection_bookmark_in_utf16_offsets() {
        let mut editor = DesktopComposerEditor::empty(7004);
        editor.set_text("a😀b", None);
        editor.set_selection_range(3, 3);
        let bookmark = editor.save_selection_bookmark();
        editor.insert_text_at(0, "😀", Some(false));
        assert!(editor.restore_selection_bookmark(&bookmark));
        assert_eq!(editor.selection_start(), Some(5));
        assert_eq!(editor.selection_end(), Some(5));
        assert!(!editor.restore_selection_bookmark(&bookmark));
    }

    #[core::prelude::v1::test]
    fn collapses_and_trims_like_js() {
        assert_eq!(js_trim("  hello \n"), "hello");
        assert_eq!(js_trim_start("\u{a0}x"), "x");
        assert_eq!(js_trim_end("x\u{feff}"), "x");
        assert_eq!(collapse_ws("  a \n\t b  "), "a b");
        assert_eq!(collapse_ws("   "), "");
        assert_eq!(normalize_crlf("a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert_eq!(utf16_len("a😀"), 3);
    }

    #[core::prelude::v1::test]
    fn finds_leading_commands() {
        assert_eq!(find_leading_command("/plan"), Some(("/plan".to_string(), String::new(), 0)));
        assert_eq!(find_leading_command("  /plan  "), Some(("/plan".to_string(), String::new(), 2)));
        assert_eq!(find_leading_command("/help me"), Some(("/help".to_string(), "me".to_string(), 0)));
        assert_eq!(find_leading_command("/help"), Some(("/help".to_string(), String::new(), 0)));
        assert_eq!(find_leading_command("no slash"), None);
    }

    #[core::prelude::v1::test]
    fn analyzes_leading_slash_commands() {
        let mut no_args = command("/new");
        no_args.no_args = true;
        let items = vec![command("/help"), command_with_hint("/model"), no_args];

        let matched = analyze_leading_slash_command("/model", &items).unwrap();
        assert_eq!(matched.item.name, "/model");
        assert_eq!(matched.command_range, CommandRange { start: 0, end: 6 });
        assert_eq!(matched.argument_range, CommandRange { start: 6, end: 6 });
        assert!(matched.needs_argument_separator);

        let with_arg = analyze_leading_slash_command("  /model  gpt  ", &items).unwrap();
        assert_eq!(with_arg.command_range, CommandRange { start: 2, end: 8 });
        assert_eq!(with_arg.argument_range, CommandRange { start: 10, end: 15 });
        assert!(!with_arg.needs_argument_separator);

        assert!(analyze_leading_slash_command("/new now", &items).is_none());
        assert!(analyze_leading_slash_command("/new   ", &items).is_some());
        assert!(analyze_leading_slash_command("/unknown", &items).is_none());
        assert!(analyze_leading_slash_command("plain", &items).is_none());
        // Aliases resolve to the canonical command.
        let aliased = analyze_leading_slash_command("/reset", &[command("/clear")]).unwrap();
        assert_eq!(aliased.item.name, "/clear");
        // Mode commands match the whole trimmed input.
        let mode = analyze_leading_slash_command(" /plan ", &[command("/plan")]).unwrap();
        assert_eq!(mode.item.name, "/plan");
    }

    #[core::prelude::v1::test]
    fn gates_command_placeholder_on_arg_hint_and_empty_argument() {
        let doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("/model ".into())])]);
        let state = EditorState { doc, selection: Selection { anchor: 8, head: 8 } };
        assert!(has_command_argument_placeholder(&state, true, &[command_with_hint("/model")]));
        assert!(!has_command_argument_placeholder(&state, false, &[command_with_hint("/model")]));
        assert!(!has_command_argument_placeholder(&state, true, &[command("/model")]));
        let filled = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("/model gpt".into())])]);
        let state = EditorState { doc: filled, selection: Selection { anchor: 10, head: 10 } };
        assert!(!has_command_argument_placeholder(&state, true, &[command_with_hint("/model")]));
    }

    #[core::prelude::v1::test]
    fn parses_uri_lists_and_html_links() {
        assert_eq!(parse_uri_list_url("https://a.com/x\n"), Some("https://a.com/x".to_string()));
        assert_eq!(parse_uri_list_url("# comment\r\nhttps://a.com\n"), Some("https://a.com".to_string()));
        assert_eq!(parse_uri_list_url("https://a.com\nhttps://b.com"), None);
        assert_eq!(parse_uri_list_url("not a url"), None);

        let body = vec![HtmlNode { tag: "a".into(), href: Some("https://a.com".into()), text: "Example".into() }];
        let link = parse_html_link(&body).unwrap();
        assert_eq!(link.href, "https://a.com");
        assert_eq!(link.label, "Example");
        let bare = vec![HtmlNode { tag: "a".into(), href: Some("https://a.com".into()), text: "https://a.com".into() }];
        assert_eq!(parse_html_link(&bare).unwrap().label, "");
        let noisy = vec![
            HtmlNode { tag: "a".into(), href: Some("https://a.com".into()), text: "Example".into() },
            HtmlNode { tag: "span".into(), href: None, text: "extra".into() },
        ];
        assert!(parse_html_link(&noisy).is_none());
        let two = vec![
            HtmlNode { tag: "a".into(), href: Some("https://a.com".into()), text: "a".into() },
            HtmlNode { tag: "a".into(), href: Some("https://b.com".into()), text: "b".into() },
        ];
        assert!(parse_html_link(&two).is_none());
        let bad_href = vec![HtmlNode { tag: "a".into(), href: Some("mailto:x@y".into()), text: "x".into() }];
        assert!(parse_html_link(&bad_href).is_none());
    }

    #[core::prelude::v1::test]
    fn picks_clipboard_link_data_in_ts_order() {
        let html_body = vec![HtmlNode { tag: "a".into(), href: Some("https://a.com/x".into()), text: "A".into() }];
        let data = ClipboardData { plain: "A", uri_list: "", html: "<a href=\"https://a.com/x\">A</a>", html_body: Some(&html_body) };
        assert_eq!(clipboard_link_data(Some(&data)).unwrap().href, "https://a.com/x");
        // Plain text disagreement falls through to the plain URL branch.
        let disagreeing = ClipboardData { plain: "https://b.com", uri_list: "", html: "<a/>", html_body: Some(&html_body) };
        assert_eq!(clipboard_link_data(Some(&disagreeing)).unwrap().href, "https://b.com");
        // The plain URL is trimmed.
        let spaced = ClipboardData { plain: "  https://c.com  ", uri_list: "", html: "", html_body: None };
        assert_eq!(clipboard_link_data(Some(&spaced)).unwrap().href, "https://c.com");
        // URI list only when there is no plain URL.
        let uri = ClipboardData { plain: "no url", uri_list: "https://d.com", html: "", html_body: None };
        assert_eq!(clipboard_link_data(Some(&uri)).unwrap().href, "https://d.com");
        let none = ClipboardData { plain: "no url", uri_list: "", html: "", html_body: None };
        assert!(clipboard_link_data(Some(&none)).is_none());
        assert!(clipboard_link_data(None).is_none());
        assert!(same_http_href("https://a.com", "https://a.com/"));
        assert!(!same_http_href("", "https://a.com"));
        assert!(!same_http_href("https://a.com", "https://b.com"));
    }

    #[core::prelude::v1::test]
    fn node_view_guards_match_ts() {
        assert!(browser_reference_opens_on_key("Enter"));
        assert!(browser_reference_opens_on_key(" "));
        assert!(!browser_reference_opens_on_key("a"));
        assert!(browser_reference_update_allowed("browser_reference", "browser_reference"));
        assert!(!browser_reference_update_allowed("browser_reference", "mention"));

        let attrs = BrowserReferenceAttrs { ref_id: "r1".into(), label: "Page".into() };
        let pill = browser_reference_pill(&attrs, &|_| BrowserReferenceTooltipInfo::default());
        assert_eq!(pill.class_name, "quote-pill browser-reference-pill");
        let info = browser_reference_tooltip_info(&attrs, &|_| BrowserReferenceTooltipInfo::default());
        assert_eq!(info.label, "Page");

        assert_eq!(attachment_aria_label("why", "shown"), Some("shown\nwhy".to_string()));
        assert_eq!(attachment_aria_label("", "shown"), None);
        assert_eq!(attachment_name_label("a.rs"), "a.rs");
        let long = "x".repeat(40) + ".ext";
        assert!(attachment_name_label(&long).contains('…'));
        assert!(attachment_update_allowed("attachment", "attachment", "a1", "a1", "file", "file", "c", "c"));
        assert!(!attachment_update_allowed("attachment", "attachment", "a1", "a2", "file", "file", "c", "c"));
        assert!(!attachment_update_allowed("attachment", "attachment", "a1", "a1", "file", "image", "c", "c"));
        assert!(!attachment_update_allowed("attachment", "attachment", "a1", "a1", "file", "file", "c", "d"));
        assert!(attachment_ignores_mutation("attributes"));
        assert!(!attachment_ignores_mutation("selection"));
        assert!(link_update_allowed("link", "link"));
        assert!(!link_update_allowed("link", "quote"));
        assert!(link_ignores_mutation());

        let mention = mention_pill(&MentionAttrs { kind: "file".into(), name: "n".into(), path: String::new() });
        assert_eq!(mention.class_name, "mention-pill mention-file");
        let quote = quote_pill(&QuoteAttrs { text: "q".into(), ..Default::default() });
        assert_eq!(quote.class_name, "quote-pill");
        let pasted = pasted_text_pill(&PastedTextAttrs { text: "p".into() }, None);
        assert_eq!(pasted.class_name, "quote-pill pasted-text-pill");
        let attachment = attachment_pill(&AttachmentAttrs { att_id: "a1".into(), kind: "file".into(), name: "n".into(), comment: String::new() });
        assert_eq!(attachment.class_name, "attachment-pill attachment-file");
        assert_eq!(editor_attributes().get("role"), Some(&"combobox"));
    }

    #[core::prelude::v1::test]
    fn lays_out_chrome_for_empty_doc() {
        let doc = PmDoc::from_paragraphs(vec![para(vec![])]);
        let state = EditorState { doc, selection: Selection { anchor: 1, head: 1 } };
        let metrics = ChromeMetrics {
            host: ComposerPlaceholderRect { left: 0.0, top: 0.0 },
            paragraph: Some(ComposerPlaceholderRect { left: 10.0, top: 20.0 }),
            scroll: ComposerPlaceholderRect { left: 0.0, top: 0.0 },
            client_width: 100.0,
            ..Default::default()
        };
        let result = update_composer_chrome(&state, true, &[], true, "Ask anything", false, false, &metrics);
        assert!(result.placeholder.is_some());
        assert!(!result.placeholder_hidden);
        assert_eq!(result.placeholder_text.as_deref(), Some("Ask anything"));
        let layout = result.placeholder.unwrap();
        assert_eq!(layout.left, 10.0);
        assert_eq!(layout.max_width, 90.0);
        assert!(result.clear_work_mode_reserves);

        // Whitespace-only placeholders need allowWhitespace when the doc holds
        // whitespace text (an empty doc already counts as empty).
        let whitespace_doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text(" ".into())])]);
        let whitespace_state = EditorState { doc: whitespace_doc, selection: Selection { anchor: 1, head: 1 } };
        let result = update_composer_chrome(&whitespace_state, true, &[], true, "   ", false, false, &metrics);
        assert!(result.placeholder.is_none());
        assert!(result.placeholder_hidden);
        let result = update_composer_chrome(&whitespace_state, true, &[], true, "   ", true, false, &metrics);
        assert!(result.placeholder.is_some());
        // An empty doc shows any non-empty placeholder text.
        let empty_state = EditorState { doc: PmDoc::from_paragraphs(vec![para(vec![])]), selection: Selection { anchor: 1, head: 1 } };
        assert!(update_composer_chrome(&empty_state, true, &[], true, "   ", false, false, &metrics).placeholder.is_some());

        // Non-empty doc hides the placeholder.
        let filled = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("x".into())])]);
        let state = EditorState { doc: filled, selection: Selection { anchor: 1, head: 1 } };
        let result = update_composer_chrome(&state, true, &[], true, "Ask", false, false, &metrics);
        assert!(result.placeholder_hidden);

        // No paragraph in the DOM hides everything.
        let empty_state = EditorState { doc: PmDoc::from_paragraphs(vec![para(vec![])]), selection: Selection { anchor: 1, head: 1 } };
        let no_paragraph = ChromeMetrics { paragraph: None, ..metrics };
        let result = update_composer_chrome(&empty_state, true, &[], true, "Ask", false, true, &no_paragraph);
        assert!(result.placeholder_hidden);
        assert!(result.pill_layout.is_none());
        assert!(result.clear_work_mode_reserves);
    }

    #[core::prelude::v1::test]
    fn lays_out_chrome_with_work_mode_pill_and_command_hint() {
        let doc = PmDoc::from_paragraphs(vec![para(vec![])]);
        let state = EditorState { doc, selection: Selection { anchor: 1, head: 1 } };
        let metrics = ChromeMetrics {
            host: ComposerPlaceholderRect { left: 0.0, top: 0.0 },
            paragraph: Some(ComposerPlaceholderRect { left: 100.0, top: 50.0 }),
            scroll: ComposerPlaceholderRect { left: 10.0, top: 5.0 },
            client_width: 300.0,
            pill_box: Some(WorkModePillBox { left: 104.0, top: 58.0, right: 164.0, bottom: 78.0 }),
            pill_margin_left: 4.0,
            pill_margin_right: 6.0,
            pill_margin_top: 8.0,
            pill_margin_bottom: 2.0,
            pill_lane: WorkModePillLane::Inline,
            ..Default::default()
        };
        let result = update_composer_chrome(&state, true, &[], true, "Ask", false, true, &metrics);
        let pill = result.pill_layout.unwrap();
        assert_eq!(pill.left, 110.0);
        assert_eq!(pill.top, 55.0);
        assert!(!result.clear_work_mode_reserves);
        // The placeholder anchor starts after the pill for the inline lane.
        // Anchor after the pill (164 + 6), shifted by the scroll offset (10).
        assert_eq!(result.placeholder.unwrap().left, 164.0 + 6.0 + 10.0);

        // A command with an arg hint uses the command hint text.
        let command_doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("/model ".into())])]);
        let state = EditorState { doc: command_doc, selection: Selection { anchor: 8, head: 8 } };
        let metrics = ChromeMetrics {
            caret: ComposerPlaceholderBox { left: 5.0, top: 10.0, right: 6.0, bottom: 30.0 },
            line_height: 24.0,
            ..metrics
        };
        let result = update_composer_chrome(&state, true, &[command_with_hint("/model")], true, "hint text", false, false, &metrics);
        assert!(result.command_argument);
        assert!(result.needs_separator);
        assert_eq!(result.placeholder_text.as_deref(), Some("hint text"));
        // Caret top 10 centered in a 24px line (8), plus the scroll offset (5).
        assert_eq!(result.placeholder.unwrap().top, 13.0);
    }

    #[core::prelude::v1::test]
    fn attachment_inventory_helpers() {
        assert_eq!(activate_attachment_index(None, 3), 3);
        assert_eq!(activate_attachment_index(Some(1), 3), 1);
        assert_eq!(activate_attachment_index(Some(-4), 3), 0);
        assert_eq!(activate_attachment_index(Some(99), 3), 3);
        let ids: Vec<String> = ["a".to_string(), "b".to_string(), "c".to_string()].into();
        assert_eq!(reorder_attachment_target(&ids, "a", 2), Some((0, 2)));
        assert_eq!(reorder_attachment_target(&ids, "a", 99), Some((0, 2)));
        // A negative index clamps to 0, which equals the source position.
        assert_eq!(reorder_attachment_target(&ids, "a", -1), None);
        assert_eq!(reorder_attachment_target(&ids, "a", 0), None);
        assert_eq!(reorder_attachment_target(&ids, "zz", 1), None);
        assert!(duplicate_image_reference(true, "image", 1));
        assert!(!duplicate_image_reference(true, "image", 0));
        assert!(!duplicate_image_reference(false, "image", 2));
        assert!(!duplicate_image_reference(true, "file", 2));
    }

    fn attachment_atom(att_id: &str) -> PmInline {
        PmInline::Attachment { att_id: att_id.to_string(), name: att_id.to_string(), kind: "file".into(), comment: None }
    }

    #[core::prelude::v1::test]
    fn plans_attachment_insertions() {
        let state = text_state("hello");
        assert!(plan_insert_attachments(&state, &[], &mut |_| AttachmentInventoryView::default()).is_none());

        let items = vec![AttachmentInsertItem {
            attrs: json!({ "attId": "a1", "name": "n", "kind": "file" }),
            pos: Some(1),
            range: None,
            reference: true,
        }];
        let plan = plan_insert_attachments(&state, &items, &mut |_| AttachmentInventoryView::default()).unwrap();
        assert!(plan.scroll_into_view);
        match &plan.actions[0] {
            AttachmentInsertAction::Insert { activate, .. } => {
                assert_eq!(activate, &Some(AttachmentInventoryOperation::Activate { att_id: "a1".into(), index: 0 }));
            }
            other => panic!("unexpected {other:?}"),
        }

        // An active image reference with an existing reference count is a duplicate delete.
        // `replace(1, 2)` deletes the character at pos 1..2 ("h").
        let mut inventory = AttachmentInventoryView::default();
        inventory.active_ids.insert("a1".to_string());
        inventory.ordered_ids.push("a1".to_string());
        inventory.ref_counts.insert("a1".to_string(), 1);
        let items = vec![AttachmentInsertItem {
            attrs: json!({ "attId": "a1", "name": "n", "kind": "image" }),
            pos: None,
            range: Some(CommandRange { start: 1, end: 2 }),
            reference: true,
        }];
        let plan = plan_insert_attachments(&state, &items, &mut |_| inventory.clone()).unwrap();
        match &plan.actions[0] {
            AttachmentInsertAction::DeleteDuplicate { from, to, activate } => {
                // Document positions, not text offsets, for "hello" at 1..2.
                assert_eq!((*from, *to), (2, 3));
                assert!(activate.is_none());
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(pm_doc_text(&plan.actions[0].applied_doc(&state.doc)), "hllo");

        // A non-reference item only activates a new attachment.
        let items = vec![AttachmentInsertItem {
            attrs: json!({ "attId": "b2", "name": "n", "kind": "file" }),
            pos: None,
            range: None,
            reference: false,
        }];
        let plan = plan_insert_attachments(&state, &items, &mut |_| AttachmentInventoryView::default()).unwrap();
        assert_eq!(
            plan.actions[0],
            AttachmentInsertAction::Activate(AttachmentInventoryOperation::Activate {
                att_id: "b2".into(),
                index: 0,
            })
        );

        // Already active and not a reference: nothing applies.
        let mut inventory = AttachmentInventoryView::default();
        inventory.active_ids.insert("b2".to_string());
        inventory.ordered_ids.push("b2".to_string());
        assert!(plan_insert_attachments(&state, &items, &mut |_| inventory.clone()).is_none());
    }

    #[core::prelude::v1::test]
    fn plans_attachment_deactivation_and_reference_removal() {
        let doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("x".into()), attachment_atom("a1"), attachment_atom("a1")])]);
        // "x" occupies 1..2, so the atoms sit at 2..3 and 3..4.
        assert_eq!(attachment_reference_positions(&doc, "a1"), vec![(2, 3), (3, 4)]);
        let mut inventory = AttachmentInventoryView::default();
        inventory.ordered_ids.push("a1".to_string());
        inventory.active_ids.insert("a1".to_string());
        let plan = plan_deactivate_attachment(&doc, &inventory, "a1").unwrap();
        assert_eq!(plan.operation, AttachmentInventoryOperation::Deactivate { att_id: "a1".into(), index: 0 });
        // Deletions run in reverse document order.
        assert_eq!(plan.deletions, vec![(3, 4), (2, 3)]);
        assert!(plan.scroll_into_view);
        assert!(plan_deactivate_attachment(&doc, &inventory, "zz").is_none());
        assert_eq!(plan_remove_attachment_references(&doc, "a1"), Some(vec![(3, 4), (2, 3)]));
        assert!(plan_remove_attachment_references(&doc, "zz").is_none());
    }

    #[core::prelude::v1::test]
    fn browser_inventory_json_keeps_map_semantics() {
        let mut inventory = BrowserInventoryJson::default();
        inventory.upsert_reference(json!({ "id": "r1", "captureId": "c1", "comment": "one" }));
        inventory.upsert_reference(json!({ "id": "r2", "captureId": "c2" }));
        inventory.upsert_reference(json!({ "id": "r1", "captureId": "c1", "comment": "two" }));
        assert_eq!(inventory.references.len(), 2);
        assert_eq!(inventory.reference("r1").unwrap()["comment"], json!("two"));
        assert_eq!(inventory.references[0]["id"], json!("r1"));
        inventory.remove_reference("r1");
        assert!(inventory.reference("r1").is_none());
        inventory.upsert_capture(json!({ "id": "c1", "label": "Shot" }));
        assert_eq!(inventory.capture("c1").unwrap()["label"], json!("Shot"));
        let data = reference_data(&inventory);
        assert_eq!(data.captures.len(), 1);
        assert_eq!(data.references.len(), 1);
    }

    fn capture_json(id: &str, label: &str) -> Value {
        json!({
            "version": 1,
            "id": id,
            "ordinal": 1,
            "label": label,
            "capturedAt": "2024-02-29T12:34:56.789Z",
            "page": { "url": "https://example.test/", "title": "Example" },
            "target": { "kind": "region", "bounds": { "x": 0, "y": 0, "width": 5, "height": 5 } },
            "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1 }
        })
    }

    #[core::prelude::v1::test]
    fn plans_browser_reference_insertion_and_update() {
        let state = text_state("abcd");
        let mut inventory = BrowserInventoryJson::default();
        let reference = json!({ "id": "r1", "captureId": "c1" });
        let plan = plan_insert_browser_reference(&state, &inventory, &capture_json("c1", "Page"), &reference, Some(CommandRange { start: 1, end: 2 })).unwrap();
        assert_eq!((plan.from, plan.to), (2, 3));
        assert_eq!(plan.label, "Page");
        assert_eq!(plan.caret, 4);
        assert!(plan.capture.is_some());
        assert!(!plan.add_to_history);

        // Same capture id with a different capture is refused.
        inventory.upsert_capture(capture_json("c1", "Other"));
        assert_eq!(
            plan_insert_browser_reference(&state, &inventory, &capture_json("c1", "Page"), &reference, None),
            Err("Browser capture is immutable")
        );
        // An already registered reference id is refused.
        let mut occupied = BrowserInventoryJson::default();
        occupied.upsert_reference(reference.clone());
        assert_eq!(
            plan_insert_browser_reference(&state, &occupied, &capture_json("c1", "Page"), &reference, None),
            Err("Invalid browser reference identity")
        );
        // A reference pointing at another capture is refused.
        let mismatched = json!({ "id": "r9", "captureId": "other" });
        assert_eq!(
            plan_insert_browser_reference(&state, &BrowserInventoryJson::default(), &capture_json("c1", "Page"), &mismatched, None),
            Err("Invalid browser reference identity")
        );
        // Invalid capture data.
        assert_eq!(
            plan_insert_browser_reference(&state, &BrowserInventoryJson::default(), &json!({ "version": 1 }), &reference, None),
            Err("Invalid browser reference data")
        );

        let doc = PmDoc::from_paragraphs(vec![para(vec![
            PmInline::BrowserReference { label: "Page".into(), ref_id: "r1".into() },
        ])]);
        let mut inventory = BrowserInventoryJson::default();
        inventory.upsert_reference(json!({ "id": "r1", "captureId": "c1", "includeScreenshot": true }));
        inventory.upsert_capture(capture_json("c1", "Page"));
        assert_eq!(plan_update_browser_reference(&inventory, &doc, "missing", "x", None), Ok(None));
        assert_eq!(plan_update_browser_reference(&inventory, &doc, "r1", "", None), Ok(None));
        // A region capture always keeps the screenshot.
        let update = plan_update_browser_reference(&inventory, &doc, "r1", "why", Some(false)).unwrap().unwrap();
        assert_eq!(update.after["comment"], json!("why"));
        assert_eq!(update.after["includeScreenshot"], json!(true));
        // An element capture honors the requested flag.
        let mut element_inventory = inventory.clone();
        element_inventory.upsert_capture(json!({
            "version": 1,
            "id": "c1",
            "ordinal": 1,
            "label": "Page",
            "capturedAt": "2024-02-29T12:34:56.789Z",
            "page": { "url": "https://example.test/", "title": "Example" },
            "target": { "kind": "element", "tagName": "button", "bounds": { "x": 0, "y": 0, "width": 5, "height": 5 } },
            "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1 }
        }));
        let update = plan_update_browser_reference(&element_inventory, &doc, "r1", "why", Some(false)).unwrap().unwrap();
        assert_eq!(update.after["includeScreenshot"], json!(false));
        // Inactive reference: nothing to update.
        assert_eq!(plan_update_browser_reference(&inventory, &PmDoc::from_paragraphs(vec![para(vec![])]), "r1", "why", None), Ok(None));
        // Over-long comments are rejected only after the no-op check.
        let long = "x".repeat(10_001);
        assert_eq!(
            plan_update_browser_reference(&inventory, &doc, "r1", &long, None),
            Err("Browser reference comment is too long")
        );
    }

    struct RecordingHost {
        state: EditorState,
        dispatched: Vec<Transaction>,
        state_updates: usize,
        focused: usize,
        editable: Option<bool>,
        aria_disabled: Option<bool>,
        destroyed: bool,
    }

    impl RecordingHost {
        fn new(state: EditorState) -> Self {
            Self { state, dispatched: Vec::new(), state_updates: 0, focused: 0, editable: None, aria_disabled: None, destroyed: false }
        }
    }

    impl ComposerEditorHost for RecordingHost {
        fn state(&self) -> EditorState {
            self.state.clone()
        }
        fn update_state(&mut self, state: EditorState) {
            self.state = state;
            self.state_updates += 1;
        }
        fn dispatch(&mut self, transaction: Transaction) {
            self.state.doc = transaction.doc.clone();
            self.state.selection = transaction.selection.clone();
            self.dispatched.push(transaction);
        }
        fn transaction(&mut self) -> Transaction {
            Transaction { doc: self.state.doc.clone(), selection: self.state.selection.clone(), scroll_into_view: false }
        }
        fn reconfigure(&mut self, state: EditorState) -> EditorState {
            state
        }
        fn focus(&mut self) {
            self.focused += 1;
        }
        fn set_editable(&mut self, editable: bool) {
            self.editable = Some(editable);
        }
        fn set_aria_disabled(&mut self, disabled: bool) {
            self.aria_disabled = Some(disabled);
        }
        fn coords_at_pos(&mut self, _pos: i64) -> Option<ComposerPlaceholderBox> {
            None
        }
        fn pos_at_coords(&mut self, _left: f64, _top: f64) -> Option<i64> {
            None
        }
        fn add_composition_listeners(&mut self) {}
        fn remove_composition_listeners(&mut self) {}
        fn destroy(&mut self) {
            self.destroyed = true;
        }
    }

    #[derive(Default)]
    struct RecordingOptions {
        changes: Vec<String>,
        snapshot_changes: usize,
        reference_changes: usize,
        inventory_changes: usize,
        keys: Vec<String>,
        handle_escape: bool,
    }

    impl ComposerOptionsHost for RecordingOptions {
        fn on_change(&mut self, text: &str) {
            self.changes.push(text.to_string());
        }
        fn on_snapshot_change(&mut self) {
            self.snapshot_changes += 1;
        }
        fn on_browser_references_change(&mut self) {
            self.reference_changes += 1;
        }
        fn on_browser_reference_open(&mut self, _ref_id: &str, _anchor: u64) {}
        fn handle_key_down(&mut self, key: &str) -> bool {
            self.keys.push(key.to_string());
            self.handle_escape
        }
        fn on_blur(&mut self) {}
        fn on_work_mode_dismiss(&mut self) {}
        fn on_composition_start(&mut self) {}
        fn on_composition_end(&mut self) {}
        fn resolve_link_title(&mut self, _href: &str) -> Option<String> {
            None
        }
        fn session_links_enabled(&mut self) -> bool {
            false
        }
        fn session_link_title(&mut self, _session_id: &str) -> Option<String> {
            None
        }
        fn load_session_link_title(&mut self, _session_id: &str) -> Option<String> {
            None
        }
        fn on_inventory_change(&mut self) {
            self.inventory_changes += 1;
        }
    }

    #[derive(Default)]
    struct RecordingFrames {
        requested: usize,
        cancelled: Vec<u64>,
        disconnected: bool,
        lane_removed: bool,
    }

    impl ComposerFrameHost for RecordingFrames {
        fn request_frame(&mut self) -> u64 {
            self.requested += 1;
            self.requested as u64
        }
        fn cancel_frame(&mut self, frame: u64) {
            self.cancelled.push(frame);
        }
        fn disconnect_resize_observer(&mut self) {
            self.disconnected = true;
        }
        fn remove_lane_listener(&mut self) {
            self.lane_removed = true;
        }
    }

    #[derive(Default)]
    struct RecordingChrome {
        pill: Option<WorkModePillSpec>,
        pill_removed: usize,
        placeholder_removed: usize,
        placeholder_text: Option<String>,
        reserves_cleared: usize,
    }

    impl ComposerChromeHost for RecordingChrome {
        fn set_pill_transform(&mut self, _left: f64, _top: f64) {}
        fn show_pill(&mut self) {}
        fn hide_pill(&mut self) {}
        fn set_inline_reserve(&mut self, _value: f64) {}
        fn set_block_reserve(&mut self, _value: f64) {}
        fn clear_reserves(&mut self) {
            self.reserves_cleared += 1;
        }
        fn set_placeholder_hidden(&mut self, _hidden: bool) {}
        fn set_placeholder_text(&mut self, text: &str) {
            self.placeholder_text = Some(text.to_string());
        }
        fn set_placeholder_transform(&mut self, _left: f64, _top: f64) {}
        fn set_placeholder_max_width(&mut self, _max_width: f64) {}
        fn set_placeholder_dataset(&mut self, _key: &str, _value: Option<&str>) {}
        fn append_pill(&mut self, spec: &WorkModePillSpec) {
            self.pill = Some(spec.clone());
        }
        fn remove_pill(&mut self) {
            self.pill = None;
            self.pill_removed += 1;
        }
        fn remove_placeholder(&mut self) {
            self.placeholder_removed += 1;
        }
        fn observe_pill(&mut self, _present: bool) {}
    }

    #[core::prelude::v1::test]
    fn editor_state_tracks_bookmarks_and_settings() {
        let mut editor = ComposerEditorState::new(None, Some(vec![command("/help")]), None);
        assert!(editor.recognize_slash_commands);
        assert_eq!(editor.current_slash_commands().len(), 1);
        let mut host = RecordingHost::new(text_state("hello"));
        let first = editor.save_selection_bookmark(&host.state());
        let second = editor.save_selection_bookmark(&host.state());
        assert_ne!(first, second);
        assert_eq!(first.len(), 36);
        assert!(editor.restore_selection_bookmark(&mut host, &first));
        assert!(!editor.restore_selection_bookmark(&mut host, &first));
        editor.discard_selection_bookmark(&second);
        assert!(editor.bookmarks.is_empty());

        editor.set_editable(false, &mut host);
        assert_eq!(host.editable, Some(false));
        assert_eq!(host.aria_disabled, Some(true));

        // Identical commands are a no-op; a new list refreshes the view.
        let updates_before_dispatched = host.dispatched.len();
        editor.set_slash_commands(vec![command("/help")], &mut host);
        assert_eq!(host.dispatched.len(), updates_before_dispatched);
        // `setSlashCommands` calls `view.updateState`, not a dispatch.
        let updates_before = host.state_updates;
        editor.set_slash_commands(vec![command("/help"), command("/model")], &mut host);
        assert_eq!(editor.current_slash_commands().len(), 2);
        assert_eq!(host.dispatched.len(), updates_before_dispatched);
        assert_eq!(host.state_updates, updates_before + 1);

        let mut chrome = RecordingChrome::default();
        let mut frames = RecordingFrames::default();
        editor.set_placeholder("Ask", None, &mut chrome, &mut frames);
        assert_eq!(editor.placeholder_text, "Ask");
        assert_eq!(chrome.placeholder_text.as_deref(), Some("Ask"));
        assert_eq!(frames.requested, 1);
        editor.set_placeholder("   ", Some(true), &mut chrome, &mut frames);
        assert!(editor.placeholder_allow_whitespace);
        // A pending frame is not requested twice.
        assert_eq!(frames.requested, 1);

        editor.set_work_mode(
            Some(WorkModePillSpec { mode: "plan".into(), label: "Plan".into(), dismiss_label: "Dismiss".into() }),
            &mut chrome,
            &mut frames,
        );
        assert!(editor.work_mode_pill.is_some());
        assert!(chrome.pill.is_some());
        editor.set_work_mode(None, &mut chrome, &mut frames);
        assert!(editor.work_mode_pill.is_none());
        assert!(chrome.pill.is_none());
    }

    #[core::prelude::v1::test]
    fn sets_text_and_snapshots() {
        let mut editor = ComposerEditorState::new(None, None, None);
        let mut host = RecordingHost::new(text_state("old"));
        let mut options = RecordingOptions::default();
        editor.set_text("hello\nworld", None, &mut host, &mut options);
        assert_eq!(host.state().doc.paragraphs.len(), 2);
        assert_eq!(options.changes, vec!["hello\nworld".to_string()]);
        assert!(options.snapshot_changes > 0);
        assert_eq!(host.state().selection.head, host.state().doc.content_size() - 1);

        assert_eq!(editor.set_snapshot(&json!({ "version": 2 }), &mut host, &mut options), Err("Invalid composer snapshot"));
        let snapshot = json!({
            "version": 1,
            "doc": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "hi" }] }] },
            "attachments": [{ "attId": "a1", "key": "blob:a1", "kind": "file", "name": "n" }],
            "attachmentOrder": ["a1"]
        });
        assert_eq!(editor.set_snapshot(&snapshot, &mut host, &mut options), Ok(()));
        assert_eq!(editor.resource_entries().len(), 1);
        assert_eq!(options.changes.last().map(String::as_str), Some("hi"));
    }

    #[core::prelude::v1::test]
    fn dispatch_maps_bookmarks_and_reports_changes() {
        let mut editor = ComposerEditorState::new(None, None, None);
        let mut host = RecordingHost::new(text_state("abc"));
        let mut options = RecordingOptions::default();
        let bookmark = editor.save_selection_bookmark(&host.state());
        let mut next = host.state();
        next.doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("abcd".into())])]);
        let outcome = editor.dispatch_transaction(
            &Transaction { doc: next.doc, selection: next.selection, scroll_into_view: false },
            &|pos| pos + 1,
            ViewStateKeys::default(),
            &mut host,
            &mut options,
            None,
            None,
        );
        assert_eq!(outcome, DispatchOutcome::ScheduleChrome);
        assert_eq!(options.changes, vec!["abcd".to_string()]);
        assert_eq!(editor.bookmarks[&bookmark], Selection { anchor: 5, head: 5 });

        let unchanged = Transaction { doc: host.state().doc, selection: host.state().selection, scroll_into_view: false };
        assert_eq!(
            editor.dispatch_transaction(&unchanged, &|pos| pos, ViewStateKeys::default(), &mut host, &mut options, None, None),
            DispatchOutcome::None
        );

        options.handle_escape = true;
        assert_eq!(escape_keydown(&mut options), EscapeOutcome { prevent_default: true, stop: true });
        assert_eq!(options.keys, vec!["Escape".to_string()]);
        options.handle_escape = false;
        assert!(!escape_keydown(&mut options).prevent_default);
        assert!(focus_dom_event().notify_selection_later);
        assert!(blur_dom_event(&mut options).notify_selection_later);
    }

    #[core::prelude::v1::test]
    fn schedules_and_flushes_one_frame() {
        let mut editor = ComposerEditorState::new(None, None, None);
        let mut frames = RecordingFrames::default();
        editor.schedule_chrome_update(&mut frames);
        editor.schedule_chrome_update(&mut frames);
        assert_eq!(frames.requested, 1);
        assert_eq!(editor.composer_chrome_frame, 1);
        editor.flush_chrome_update(&mut frames);
        assert_eq!(frames.cancelled, vec![1]);
        assert_eq!(editor.composer_chrome_frame, 0);
        editor.destroyed = true;
        editor.schedule_chrome_update(&mut frames);
        assert_eq!(frames.requested, 1);
    }

    #[core::prelude::v1::test]
    fn destroy_releases_everything() {
        let mut editor = ComposerEditorState::new(None, None, None);
        editor.work_mode_pill = Some(WorkModePillSpec::default());
        editor.composer_chrome_frame = 7;
        let mut host = RecordingHost::new(text_state(""));
        let mut chrome = RecordingChrome::default();
        let mut frames = RecordingFrames::default();
        editor.destroy(&mut host, &mut chrome, &mut frames);
        assert!(editor.destroyed);
        assert!(host.destroyed);
        assert_eq!(frames.cancelled, vec![7]);
        assert!(frames.disconnected && frames.lane_removed);
        assert_eq!(chrome.pill_removed, 1);
        assert_eq!(chrome.placeholder_removed, 1);
        assert!(editor.work_mode_pill.is_none());
    }

    #[core::prelude::v1::test]
    fn splits_blocks_at_the_caret() {
        let doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("abcd".into())])]);
        let state = EditorState { doc: doc.clone(), selection: Selection { anchor: 3, head: 3 } };
        let plan = plan_split_block(&state).unwrap();
        assert_eq!(plan.split_pos, 3);
        assert!(!plan.delete_selection);
        assert!(plan.dispatch && plan.scroll_into_view);
        let next = split_block_at(&doc, 3);
        assert_eq!(next.paragraphs.len(), 2);
        assert_eq!(next.paragraphs[0].children, vec![PmInline::Text("ab".into())]);
        assert_eq!(next.paragraphs[1].children, vec![PmInline::Text("cd".into())]);
        // The caret lands at the start of the second paragraph content.
        assert_eq!(split_block_caret(&doc, 3), 5);
        let selection = EditorState { doc: doc.clone(), selection: Selection { anchor: 1, head: 3 } };
        assert!(plan_split_block(&selection).unwrap().delete_selection);
    }

    #[core::prelude::v1::test]
    fn inserts_text_documents_across_paragraphs() {
        let doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Text("abcd".into())])]);
        // The caret sits after "ab" (pos 3); the inserted lines start one offset
        // further (pos 4) and each new paragraph adds its own break.
        let parsed = text_to_doc_with("X\nY", &TextToDocOptions { revive_mentions: true }, &InlineLinksCodecHost::new());
        let (next, caret) = insert_doc_at(&doc, 3, &parsed);
        assert_eq!(next.paragraphs.len(), 2);
        assert_eq!(pm_doc_text(&next), "abX\nYcd");
        // Second paragraph starts at 5 with "Y" at 6; the caret lands after it.
        assert_eq!(caret, 7);
    }

    #[core::prelude::v1::test]
    fn links_pasted_session_urls_and_renames_pills() {
        let text = "see kimi-code://sessions/s1 ok";
        let (linked, untitled) = link_pasted_session_urls(text, true, |_| None);
        assert!(linked.contains("[s1](kimi-code://sessions/s1)"));
        assert_eq!(untitled, vec!["s1".to_string()]);
        let (linked, untitled) = link_pasted_session_urls(text, true, |_| Some("My session".to_string()));
        assert!(linked.contains("My session"));
        assert!(untitled.is_empty());
        let (unchanged, untitled) = link_pasted_session_urls(text, false, |_| None);
        assert_eq!(unchanged, text);
        assert!(untitled.is_empty());

        let mut doc = PmDoc::from_paragraphs(vec![para(vec![PmInline::Mention {
            kind: "session".into(),
            name: "s1".into(),
            path: "s1".into(),
            raw_dest: None,
        }])]);
        assert!(rename_untitled_session_pills(&mut doc, "s1", "Title"));
        assert!(matches!(&doc.paragraphs[0].children[0], PmInline::Mention { name, .. } if name == "Title"));
        assert!(!rename_untitled_session_pills(&mut doc, "s1", "Other"));
    }

    #[core::prelude::v1::test]
    fn routes_paste_branches_in_order() {
        let known: HashSet<String> = HashSet::new();
        let mut input = PasteInput::default();
        assert_eq!(paste_action(&input, &known, None, true, false, |_| None), PasteAction::Unhandled);
        // A valid composer payload is `{ v: 1, slice }`.
        let payload = "{\"v\":1,\"slice\":{}}";
        input.composer_mime = Some(payload.to_string());
        assert_eq!(paste_action(&input, &known, None, true, false, |_| None), PasteAction::AttachmentPayload(payload.to_string()));
        let files = PasteInput { has_files: true, ..Default::default() };
        assert_eq!(paste_action(&files, &known, None, true, false, |_| None), PasteAction::Consumed);
        let link_clipboard = ClipboardDataOwned { plain: "https://a.com".into(), ..Default::default() };
        let link_input = PasteInput { clipboard: Some(link_clipboard.clone()), plain: String::new(), ..Default::default() };
        assert_eq!(
            paste_action(&link_input, &known, None, true, false, |_| None),
            PasteAction::InsertLink(ClipboardLink { href: "https://a.com".into(), label: String::new() })
        );
        // Not insertable and no plain text: the paste is left to the browser.
        assert_eq!(
            paste_action(&link_input, &known, None, false, false, |_| None),
            PasteAction::Unhandled
        );
        let stashed = PasteInput { plain: "text".to_string(), ..Default::default() };
        assert_eq!(paste_action(&stashed, &known, Some("flavor".to_string()), true, false, |_| None), PasteAction::StashedFlavor("flavor".to_string()));
        let long = "x".repeat(2_000);
        let long_input = PasteInput { plain: format!("a\r\n{}", long), ..Default::default() };
        match paste_action(&long_input, &known, None, true, false, |_| None) {
            PasteAction::PastedTextPill(text) => assert!(text.starts_with("a\n")),
            other => panic!("unexpected {other:?}"),
        }
        let plain_input = PasteInput { plain: "hello kimi-code://sessions/s1".to_string(), ..Default::default() };
        match paste_action(&plain_input, &known, None, true, true, |_| None) {
            PasteAction::PlainText(linked) => {
                assert!(linked.text.contains("[s1](kimi-code://sessions/s1)"));
                assert_eq!(linked.untitled_sessions, vec!["s1".to_string()]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn routes_drop_branches_in_order() {
        let known: HashSet<String> = HashSet::new();
        let files = PasteInput { has_files: true, ..Default::default() };
        assert_eq!(drop_action(&files, false, Some(1), &known, true, false, |_| None), DropAction::Consumed);
        let text = PasteInput { plain: "hello".to_string(), ..Default::default() };
        assert_eq!(drop_action(&text, true, Some(1), &known, true, false, |_| None), DropAction::Unhandled);
        match drop_action(&text, false, Some(4), &known, true, false, |_| None) {
            DropAction::Text { at, text } => {
                assert_eq!(at, Some(4));
                assert_eq!(text.text, "hello");
            }
            other => panic!("unexpected {other:?}"),
        }
        let link_clipboard = ClipboardDataOwned { plain: "https://a.com".into(), ..Default::default() };
        let link = PasteInput { clipboard: Some(link_clipboard), plain: String::new(), ..Default::default() };
        assert_eq!(
            drop_action(&link, false, Some(2), &known, true, false, |_| None),
            DropAction::Link { at: Some(2), link: ClipboardLink { href: "https://a.com".into(), label: String::new() } }
        );
        // A link needs a resolved drop position; without one the drop is unhandled.
        assert_eq!(drop_action(&link, false, None, &known, true, false, |_| None), DropAction::Unhandled);        assert_eq!(drop_action(&PasteInput::default(), false, None, &known, true, false, |_| None), DropAction::Unhandled);
    }

    #[core::prelude::v1::test]
    fn resolves_link_labels() {
        let doc = ComposerNodeJson {
            r#type: "doc".into(),
            attrs: Value::Null,
            content: json!([
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "x " },
                    { "type": "link", "attrs": { "href": "https://a.com", "label": "https://a.com", "kind": "web" } },
                    { "type": "link", "attrs": { "href": "https://a.com", "label": "custom", "kind": "web", "customLabel": true } },
                    { "type": "link", "attrs": { "href": "https://b.com", "label": "https://a.com", "kind": "web" } }
                ] }
            ]),
            text: String::new(),
        };
        assert_eq!(link_label_positions(&doc, "https://a.com", "https://a.com"), vec![3]);
        let relabeled = relabel_link_nodes(&doc, &[3], "Example");
        assert_eq!(relabeled.content[0]["content"][1]["attrs"]["label"], json!("Example"));
        assert_eq!(relabeled.content[0]["content"][2]["attrs"]["label"], json!("custom"));
        assert_eq!(resolved_link_label(Some("  Example   Page "), "https://a.com"), Some("Example Page".to_string()));
        assert_eq!(resolved_link_label(Some("   "), "https://a.com"), None);
        assert_eq!(resolved_link_label(Some("https://a.com"), "https://a.com"), None);
        assert_eq!(resolved_link_label(None, "https://a.com"), None);
        let state = text_state("hello");
        let (transaction, attrs) = insert_clipboard_link(&state, &ClipboardLink { href: "https://a.com".into(), label: "Example".into() }, Some(1)).unwrap();
        assert_eq!(attrs.label, "Example");
        assert_eq!(attrs.custom_label, Some(true));
        assert!(transaction.scroll_into_view);
        assert!(insert_clipboard_link(&state, &ClipboardLink { href: "nope".into(), label: String::new() }, None).is_none());
    }

    #[core::prelude::v1::test]
    fn converts_docs_between_models() {
        let entries = vec![AttachmentEntry::new("a1", "blob:a1", AttachmentKind::File, "a.rs")];
        let node = text_to_doc_node("hi [a.rs](kimi-code-composer://attachments/a1)", &entries);
        let composer = composer_doc_from_node(&node);
        let ComposerDocNode::Doc { content } = &composer else {
            panic!("unexpected");
        };
        assert_eq!(content.len(), 1);
        assert_eq!(doc_to_text(&composer), "hi ");
        let back = doc_node_from_composer(&composer);
        assert_eq!(back.r#type, "doc");

        let state = hydrate_state(&node);
        assert_eq!(state.doc.paragraphs.len(), 1);
        assert_eq!(state.selection.head, state.doc.content_size() - 1);
        assert_eq!(initial_editor_state("hi", None, &[]).unwrap().doc.paragraphs.len(), 1);
        assert_eq!(initial_editor_state("hi", Some(&json!({ "version": 2 })), &[]), Err("Invalid composer snapshot"));
    }

    #[core::prelude::v1::test]
    fn inserts_texts_mentions_and_quotes() {
        let mut host = RecordingHost::new(text_state("hello world"));
        insert_text_at(&mut host, 5, " there", None);
        assert_eq!(pm_doc_text(&host.state().doc), "hello there world");

        let mut host = RecordingHost::new(text_state("ab"));
        insert_mention(&mut host, &json!({ "kind": "file", "name": "n", "path": "p" }), CommandRange { start: 1, end: 1 });
        assert_eq!(host.focused, 1);
        assert!(matches!(&host.state().doc.paragraphs[0].children[1], PmInline::Mention { .. }));

        let mut host = RecordingHost::new(text_state("x"));
        insert_quote(&mut host, &json!({ "text": "q" }), Some("why"));
        assert!(host.state().doc.paragraphs[0]
            .children
            .iter()
            .any(|child| matches!(child, PmInline::Quote { comment: Some(comment), .. } if comment == "why")));
        assert_eq!(host.focused, 1);

        let mut host = RecordingHost::new(text_state("x"));
        let mut editor = ComposerEditorState::new(None, None, None);
        insert_attachment_with_text(&mut host, &mut editor, &json!({ "attId": "a1", "name": "n" }), "note", Some(1), None);
        assert_eq!(host.focused, 1);
        assert!(matches!(&host.state().doc.paragraphs[0].children[1], PmInline::Attachment { comment: Some(comment), .. } if comment == "note"));

        let mut host = RecordingHost::new(text_state("hello"));
        replace_text_range(&mut host, CommandRange { start: 0, end: 5 }, "hi", None);
        assert_eq!(pm_doc_text(&host.state().doc), "hi");
        assert_eq!(host.focused, 1);
        set_selection_range(&mut host, 0, 1);
        assert_eq!(selection_offsets(&host), (0, 1));
    }
}
