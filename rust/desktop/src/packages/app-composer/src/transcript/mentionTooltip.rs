//! Port of `packages/app-composer/src/transcript/mentionTooltip.ts` (1350 lines).
//!
//! The TS module builds the mention/attachment/quote tooltip DOM and runs its
//! hover/focus/keyboard state machine. Here the DOM and the `MentionTooltipHost`
//! callbacks are an injectable [`MentionTooltipDom`] surface, tooltip content
//! is a [`MentionTooltipNode`] tree, and [`MentionTooltipController`] owns the
//! state machine (timers, pinning, probes, link editing, media popover) over
//! shared state so timer and listener callbacks can re-enter it, as they do in
//! the TS. Effects that the TS performs inside closures without a host
//! (link-card callbacks, a skill open, pasted-text view) are queued as
//! [`PendingAction`]s and applied by [`MentionTooltipController::flush_pending`].
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::packages::app_composer::src::features::attachment::pill::{attachment_icon_svg, attachment_kind_icon_svg};
use crate::packages::app_composer::src::features::attachment::tooltip_resolver::AttachmentTooltipInfo;
use crate::packages::app_composer::src::features::link::url::{is_link_kind, parse_http_url, LinkAttrs, MAX_LINK_LABEL_LENGTH};
use crate::packages::app_composer::src::model::wire_codec::{pasted_text_line_count, pasted_text_pill_label};
use crate::packages::app_composer::src::shared::icons::icon_svg;
use crate::packages::app_composer::src::transcript::mention_tooltip_utils::{
    is_point_in_tooltip_hover_region, media_progress_ring_dash, pill_attachment_from_fields, pill_mention_from_fields,
    format_attachment_size, TooltipAttachmentPill, TooltipHoverRect, TooltipMention,
};
use crate::packages::app_core::src::lib::formatTokens::toFixed;
use crate::packages::app_core::src::lib::pointer_movement::PointerTracker;
use crate::packages::app_i18n::src::createKimiI18n::{create_default_kimi_i18n, KimiI18n};

pub const TS_SOURCE: &str = "packages/app-composer/src/transcript/mentionTooltip.ts";
pub const TS_LINES: usize = 1350;

pub const TS_FUNCTIONS: &[&str] = &[
    "buildMentionPathTooltip",
    "buildAttachmentTooltip",
    "buildAttachmentMediaPopover",
    "buildQuoteTooltip",
    "buildPastedTextTooltip",
    "buildMentionSkillTooltip",
    "startMentionTooltip",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("MentionTooltipSkillInfo", "interface"),
    ("AttachmentOpenTarget", "interface"),
    ("LinkCardMount", "interface"),
    ("MentionTooltipHost", "interface"),
    ("MediaUploadState", "type"),
    ("buildMentionPathTooltip", "function"),
    ("buildAttachmentTooltip", "function"),
    ("buildAttachmentMediaPopover", "function"),
    ("buildQuoteTooltip", "function"),
    ("buildPastedTextTooltip", "function"),
    ("buildMentionSkillTooltip", "function"),
    ("startMentionTooltip", "function"),
];

pub const PROBE_CACHE_TTL_MS: f64 = 30_000.0;
pub const PROBE_CACHE_MAX: usize = 256;
pub const GAP_FALLBACK: f64 = 6.0;
pub const VIEWPORT_MARGIN_FALLBACK: f64 = 12.0;
pub const SHOW_DELAY_FALLBACK: f64 = 150.0;
pub const HIDE_GRACE_FALLBACK: f64 = 120.0;
pub const HOVER_SLOP_FALLBACK: f64 = 4.0;
pub const COPY_FEEDBACK_MS_FALLBACK: f64 = 1000.0;
pub const TOOLTIP_ID: &str = "mention-tip";
pub const MEDIA_CLASS: &str = "mention-tip--media";
pub const ACTIONS_CLASS: &str = "mention-tip--actions";
pub const CARD_CLASS: &str = "mention-tip--card";
pub const POSITIONED_CLASS: &str = "positioned";
pub const CARET_MIN_INSET: f64 = 10.0;

/// `video.controlslist`, `muted`, `controls`, `playsInline`, `preload` and the
/// two playback-disabling properties, in the order the TS applies them.
pub const MEDIA_PLAYER_ATTRS: &[(&str, &str)] = &[
    ("muted", ""),
    ("controls", ""),
    ("controlslist", "nofullscreen nodownload noremoteplayback"),
    ("disablepictureinpicture", ""),
    ("disableremoteplayback", ""),
    ("playsinline", ""),
    ("preload", "metadata"),
];

// ---------------------------------------------------------------------------
// Tooltip-facing types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionTooltipSkillInfo {
    pub name: String,
    pub description: String,
    pub path: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentOpenTarget {
    pub url: String,
    pub file_id: Option<String>,
    pub name: String,
    pub media_type: Option<String>,
    pub kind: Option<String>,
    pub session_id: Option<String>,
}

pub type LinkCardSetEditing = Box<dyn FnMut(bool)>;
pub type LinkCardSave = Box<dyn FnMut(LinkAttrs)>;
pub type LinkCardVoid = Box<dyn FnMut()>;

/// The `LinkCardMount` payload (`container` is the mount node).
pub struct LinkCardMount {
    pub container: MentionTooltipNode,
    pub attrs: LinkAttrs,
    pub editable: bool,
    pub initial_mode: LinkCardMode,
    pub set_editing: LinkCardSetEditing,
    pub save: LinkCardSave,
    pub remove: LinkCardVoid,
    pub close: LinkCardVoid,
}

impl std::fmt::Debug for LinkCardMount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkCardMount")
            .field("container", &self.container)
            .field("attrs", &self.attrs)
            .field("editable", &self.editable)
            .field("initial_mode", &self.initial_mode)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkCardMode {
    #[default]
    View,
    Edit,
}

impl LinkCardMode {
    pub fn as_str(self) -> &'static str {
        match self {
            LinkCardMode::View => "view",
            LinkCardMode::Edit => "edit",
        }
    }
}

/// `MediaUploadState = { kind: 'uploading'; progress?: number } | { kind: 'uploaded' } | { kind: 'failed' }`.
#[derive(Clone, Debug, PartialEq)]
pub enum MediaUploadState {
    Uploading { progress: Option<f64> },
    Uploaded,
    Failed,
}

impl MediaUploadState {
    pub fn kind(&self) -> &'static str {
        match self {
            MediaUploadState::Uploading { .. } => "uploading",
            MediaUploadState::Uploaded => "uploaded",
            MediaUploadState::Failed => "failed",
        }
    }

    pub fn progress(&self) -> Option<f64> {
        match self {
            MediaUploadState::Uploading { progress } => *progress,
            _ => None,
        }
    }
}

/// `mediaUploadStateFor`: an unresolved attachment has no state; an error is
/// failed, an in-flight upload keeps its progress, otherwise uploaded.
pub fn media_upload_state_for(info: Option<&AttachmentTooltipInfo>) -> Option<MediaUploadState> {
    let info = info?;
    if info.error.is_some() {
        return Some(MediaUploadState::Failed);
    }
    if info.uploading == Some(true) {
        return Some(MediaUploadState::Uploading { progress: info.upload_progress });
    }
    Some(MediaUploadState::Uploaded)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaPlaceholder {
    #[default]
    Icon,
    Loading,
    Uploading,
    Unavailable,
}

impl MediaPlaceholder {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaPlaceholder::Icon => "icon",
            MediaPlaceholder::Loading => "loading",
            MediaPlaceholder::Uploading => "uploading",
            MediaPlaceholder::Unavailable => "unavailable",
        }
    }
}

/// The `AttachmentTooltipInfo` subset the media popover is built from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaPopoverInfo {
    pub kind: String,
    pub name: String,
    pub size: Option<f64>,
    pub error: Option<String>,
    pub copy_value: Option<String>,
}

pub type MediaStringCallback = Box<dyn FnMut(&str) -> String>;
pub type MediaOptionStringCallback = Box<dyn FnMut(&str) -> Option<String>>;
pub type MediaVoidCallback = Box<dyn FnMut()>;

/// Labels are injected host callbacks; `None` means the callback was absent.
#[derive(Default)]
pub struct MediaPopoverOptions {
    pub upload_state: Option<MediaUploadState>,
    pub upload_state_label: Option<MediaStringCallback>,
    pub copy_label: Option<String>,
    pub fullscreen_label: Option<String>,
    pub error_label: Option<String>,
    pub state_label: Option<MediaOptionStringCallback>,
    pub on_copy: Option<MediaVoidCallback>,
    pub on_fullscreen: Option<MediaVoidCallback>,
}

impl std::fmt::Debug for MediaPopoverOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaPopoverOptions")
            .field("upload_state", &self.upload_state)
            .field("copy_label", &self.copy_label)
            .field("fullscreen_label", &self.fullscreen_label)
            .field("error_label", &self.error_label)
            .finish()
    }
}

/// A media popover with its live setters (`setPreview`, `setPlaceholder`,
/// `setUploadState`) applied to the preview and state elements under `root`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaPopover {
    pub root: MentionTooltipNode,
    pub kind: String,
    pub placeholder: MediaPlaceholder,
    pub placeholder_hint: Option<String>,
    pub upload_state: Option<MediaUploadState>,
    pub upload_state_text: Option<String>,
}

impl MediaPopover {
    /// The `mention-tip-media-preview` wrapper (root's first child).
    pub fn preview(&self) -> Option<&MentionTooltipNode> {
        self.root.children.first()
    }

    fn preview_mut(&mut self) -> Option<&mut MentionTooltipNode> {
        self.root.children.first_mut()
    }

    /// `setPlaceholder(state)`: the kind icon, plus a hint for non-icon states.
    pub fn set_placeholder(&mut self, state: MediaPlaceholder, state_label: Option<&mut MediaOptionStringCallback>) {
        self.placeholder = state;
        let icon = MentionTooltipNode::span("mention-tip-media-placeholder")
            .attr("aria-hidden", "true")
            .html(attachment_kind_icon_svg(&self.kind));
        let mut children = vec![icon];
        if state != MediaPlaceholder::Icon {
            let hint = state_label
                .and_then(|label| label(state.as_str()))
                .unwrap_or_else(|| state.as_str().to_string());
            children.push(MentionTooltipNode::div("mention-tip-media-hint").text(hint.clone()));
            self.placeholder_hint = Some(hint);
        } else {
            self.placeholder_hint = None;
        }
        if let Some(preview) = self.preview_mut() {
            preview.children = children;
        }
    }

    /// `setPreview(url)`: an image or, for video kinds, a muted inline player
    /// that falls back to the unavailable placeholder on error.
    pub fn set_preview(&mut self, url: &str) {
        let element = if self.kind == "video" {
            let mut video = MentionTooltipNode::new(ViewTag::Video, "mention-tip-media-el").attr("src", url);
            for (name, value) in MEDIA_PLAYER_ATTRS {
                video.attributes.insert((*name).to_string(), (*value).to_string());
            }
            video
        } else {
            MentionTooltipNode::new(ViewTag::Img, "mention-tip-media-el").attr("src", url).attr("alt", "")
        };
        if let Some(preview) = self.preview_mut() {
            preview.children = vec![element];
        }
        self.placeholder = MediaPlaceholder::Icon;
        self.placeholder_hint = None;
    }

    /// `setUploadState(state)` into the foot's state element.
    pub fn set_upload_state(&mut self, state: MediaUploadState, opts: &mut MediaPopoverOptions) {
        let (rendered, text) = render_upload_state(&state, opts);
        self.upload_state_text = Some(text);
        if let Some(state_node) = find_state_node_mut(&mut self.root) {
            state_node.class_name = if rendered.failed {
                "mention-tip-media-state is-danger".to_string()
            } else {
                "mention-tip-media-state".to_string()
            };
            state_node.children = rendered.children;
        }
        self.upload_state = Some(state);
    }
}

pub fn build_attachment_media_popover(info: &MediaPopoverInfo, mut opts: MediaPopoverOptions) -> MediaPopover {
    let mut root = MentionTooltipNode::div("mention-tip-media");
    root.children.push(MentionTooltipNode::div("mention-tip-media-preview"));
    let mut popover = MediaPopover { root, kind: info.kind.clone(), ..Default::default() };
    popover.set_placeholder(MediaPlaceholder::Icon, opts.state_label.as_mut());

    let mut meta = MentionTooltipNode::div("mention-tip-media-meta").child(
        MentionTooltipNode::span("mention-tip-att-icon")
            .attr("aria-hidden", "true")
            .html(attachment_kind_icon_svg(&info.kind)),
    );
    meta.children
        .push(MentionTooltipNode::span("mention-tip-media-name").text(truncate_mention_name(&info.name)));
    if let Some(size) = info.size {
        meta.children
            .push(MentionTooltipNode::span("mention-tip-att-size").text(format!(" · {}", format_attachment_size(size))));
    }
    popover.root.children.push(meta);

    if let Some(error) = info.error.as_ref() {
        popover.root.children.push(
            MentionTooltipNode::div("mention-tip-media-error")
                .text(opts.error_label.clone().unwrap_or_else(|| error.clone())),
        );
    }

    let mut foot = MentionTooltipNode::div("mention-tip-media-foot");
    foot.children.push(MentionTooltipNode::span("mention-tip-media-state"));
    let mut actions = MentionTooltipNode::div("mention-tip-media-actions");
    if let Some(copy_value) = info.copy_value.as_ref().filter(|value| !value.is_empty()) {
        let _ = copy_value;
        let copy_label = opts.copy_label.clone().unwrap_or_else(fallback_copy_path);
        let copy_icon = icon_svg("copy", "sm");
        actions.children.push(
            MentionTooltipNode::new(ViewTag::Button, "mention-tip-media-open")
                .attr("type", "button")
                .attr("aria-label", copy_label.clone())
                .html(format!("{copy_icon}<span></span>"))
                .child(MentionTooltipNode::span("").text(copy_label)),
        );
    }
    if opts.on_fullscreen.is_some() {
        let label = opts.fullscreen_label.clone().unwrap_or_else(fallback_view_fullscreen);
        actions.children.push(
            MentionTooltipNode::new(ViewTag::Button, "mention-tip-media-open")
                .html(format!("{}<span></span>", icon_svg("fullscreen", "sm")))
                .child(MentionTooltipNode::span("").text(label)),
        );
    }
    foot.children.push(actions);
    popover.root.children.push(foot);
    if let Some(state) = opts.upload_state.take() {
        popover.set_upload_state(state, &mut opts);
    }
    popover
}

#[derive(Debug, Default, PartialEq)]
pub struct RenderedUploadState {
    pub children: Vec<MentionTooltipNode>,
    pub failed: bool,
}

/// The `setUploadState` body: a dash ring for a known progress, a spinner
/// while uploading, then the label with an optional rounded percentage.
pub fn render_upload_state(state: &MediaUploadState, opts: &mut MediaPopoverOptions) -> (RenderedUploadState, String) {
    let mut rendered = RenderedUploadState { failed: state.kind() == "failed", ..Default::default() };
    match state {
        MediaUploadState::Uploading { progress: Some(progress) } => {
            let dash = media_progress_ring_dash(*progress);
            rendered.children.push(
                MentionTooltipNode::span("mention-tip-media-ring").attr("aria-hidden", "true").html(format!(
                    "<svg viewBox=\"0 0 16 16\"><circle cx=\"8\" cy=\"8\" r=\"6.5\" fill=\"none\" class=\"mention-tip-media-ring-track\" stroke-width=\"2\"/>\
<circle cx=\"8\" cy=\"8\" r=\"6.5\" fill=\"none\" class=\"mention-tip-media-ring-arc\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-dasharray=\"{dash}\" transform=\"rotate(-90 8 8)\"/></svg>"
                )),
            );
        }
        MediaUploadState::Uploading { progress: None } => {
            rendered
                .children
                .push(MentionTooltipNode::span("mention-tip-media-spin").attr("aria-hidden", "true"));
        }
        _ => {}
    }
    let base = match opts.upload_state_label.as_mut() {
        Some(label) => label(state.kind()),
        None => state.kind().to_string(),
    };
    let text = match state.progress() {
        Some(progress) => format!("{base} {}%", js_math_round(progress * 100.0) as i64),
        None => base,
    };
    rendered.children.push(MentionTooltipNode::span("").text(text.clone()));
    (rendered, text)
}

fn find_state_node_mut(root: &mut MentionTooltipNode) -> Option<&mut MentionTooltipNode> {
    if root.has_class("mention-tip-media-state") {
        return Some(root);
    }
    root.children.iter_mut().find_map(find_state_node_mut)
}

fn find_state_node(root: &MentionTooltipNode) -> Option<&MentionTooltipNode> {
    if root.has_class("mention-tip-media-state") {
        return Some(root);
    }
    root.children.iter().find_map(find_state_node)
}

/// `Math.round`: nearest integer, halves towards +∞ (`-0.5` becomes `-0`).
pub fn js_math_round(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

// ---------------------------------------------------------------------------
// Content view tree (what the DOM builders append)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewTag {
    #[default]
    Div,
    Span,
    Button,
    Wbr,
    Img,
    Video,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MentionTooltipNode {
    pub tag: ViewTag,
    pub class_name: String,
    pub attributes: std::collections::BTreeMap<String, String>,
    pub text: Option<String>,
    pub inner_html: Option<String>,
    pub children: Vec<MentionTooltipNode>,
}

impl MentionTooltipNode {
    pub fn new(tag: ViewTag, class_name: &str) -> Self {
        Self { tag, class_name: class_name.to_string(), ..Default::default() }
    }

    pub fn div(class_name: &str) -> Self {
        Self::new(ViewTag::Div, class_name)
    }

    pub fn span(class_name: &str) -> Self {
        Self::new(ViewTag::Span, class_name)
    }

    pub fn text(mut self, value: impl Into<String>) -> Self {
        self.text = Some(value.into());
        self
    }

    pub fn html(mut self, value: impl Into<String>) -> Self {
        self.inner_html = Some(value.into());
        self
    }

    pub fn attr(mut self, name: &str, value: impl Into<String>) -> Self {
        self.attributes.insert(name.to_string(), value.into());
        self
    }

    pub fn child(mut self, node: MentionTooltipNode) -> Self {
        self.children.push(node);
        self
    }

    pub fn has_class(&self, class_name: &str) -> bool {
        self.class_name.split_whitespace().any(|c| c == class_name)
    }
}

/// Depth-first search by class name, like `querySelector('.x')`.
pub fn find_by_class<'a>(node: &'a MentionTooltipNode, class_name: &str) -> Option<&'a MentionTooltipNode> {
    if node.has_class(class_name) {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_by_class(child, class_name))
}

/// The tooltip root with its caret sibling, like `bubble` holding `content` +
/// `caret`, plus the class toggles and role `show()` derives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionTooltipView {
    pub content: Option<MentionTooltipNode>,
    pub caret: Option<MentionTooltipNode>,
    pub media: bool,
    pub actions: bool,
    pub card: bool,
    pub role: String,
}

pub fn finish_view(content: MentionTooltipNode) -> MentionTooltipView {
    let media = find_by_class(&content, "mention-tip-media").is_some();
    let actions = find_by_class(&content, "mention-tip-pasted-text")
        .is_some_and(|pasted| find_by_class(pasted, "mention-tip-media-actions").is_some());
    let card = find_by_class(&content, "link-card-mount").is_some();
    MentionTooltipView {
        content: Some(content),
        caret: Some(MentionTooltipNode::span("mention-tip-caret").attr("aria-hidden", "true")),
        media,
        actions,
        card,
        role: if card { "dialog".to_string() } else { "tooltip".to_string() },
    }
}

// ---------------------------------------------------------------------------
// Path text and copy buttons
// ---------------------------------------------------------------------------

/// `path.split(/([/\\])/)`: keeps separators as their own pieces.
pub fn split_path_parts(path: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    for ch in path.chars() {
        if ch == '/' || ch == '\\' {
            parts.push(current);
            parts.push(ch.to_string());
            current = String::new();
        } else {
            current.push(ch);
        }
    }
    parts.push(current);
    parts
}

/// `buildPathText`: split on separators, mark separators with `wbr`, and tag the
/// basename piece with `mention-tip-base`.
pub fn build_path_text(path: &str) -> MentionTooltipNode {
    let mut text = MentionTooltipNode::div("mention-tip-path-text");
    let parts = split_path_parts(path);
    let mut base_index = parts.len() as isize - 1;
    while base_index > 0 {
        let piece = parts[base_index as usize].as_str();
        if piece.is_empty() || piece == "/" || piece == "\\" {
            base_index -= 1;
        } else {
            break;
        }
    }
    for (index, piece) in parts.iter().enumerate() {
        if piece.is_empty() {
            continue;
        }
        let mut span = MentionTooltipNode::span("");
        if piece == "/" || piece == "\\" {
            span.class_name = "mention-tip-sep".to_string();
            span.text = Some(piece.clone());
            text.children.push(span);
            text.children.push(MentionTooltipNode::new(ViewTag::Wbr, ""));
            continue;
        }
        if index as isize == base_index {
            span.class_name = "mention-tip-base".to_string();
        }
        span.text = Some(piece.clone());
        text.children.push(span);
    }
    text
}

#[derive(Clone, Default)]
pub struct CopyButtonOptions {
    pub label: Option<String>,
    pub feedback_ms: Option<f64>,
}

/// `buildCopyButton` state: the rendered icon plus the feedback timer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CopyButton {
    pub element: MentionTooltipNode,
    pub icon: String,
    pub feedback_timer: Option<u64>,
}

impl CopyButton {
    /// The click handler: copy, and on success swap to the check icon and arm
    /// the feedback timer.
    pub fn on_click(&mut self, value: &str, feedback_ms: f64, host: &mut dyn MentionTooltipDom) -> Option<u64> {
        if !host.copy_to_clipboard(value) {
            return None;
        }
        Some(self.on_copied(feedback_ms))
    }

    pub fn on_copied(&mut self, feedback_ms: f64) -> u64 {
        self.element.inner_html = Some(icon_svg("check", "sm"));
        let timer = js_math_round(feedback_ms.max(0.0)) as u64;
        self.feedback_timer = Some(timer);
        timer
    }

    /// The feedback timeout: reset the icon.
    pub fn on_feedback_timeout(&mut self) {
        self.feedback_timer = None;
        self.element.inner_html = Some(self.icon.clone());
    }
}

pub fn build_copy_button(value: &str, opts: &CopyButtonOptions) -> CopyButton {
    let _ = value;
    let label = opts.label.clone().unwrap_or_else(fallback_copy_path);
    let icon = icon_svg("copy", "sm");
    let element = MentionTooltipNode::new(ViewTag::Button, "mention-tip-copy")
        .attr("type", "button")
        .attr("aria-label", label)
        .html(icon.clone());
    CopyButton { element, icon, feedback_timer: None }
}

pub fn build_mention_path_tooltip(path: &str, opts: &CopyButtonOptions) -> MentionTooltipNode {
    MentionTooltipNode::div("mention-tip-path")
        .child(build_path_text(path))
        .child(build_copy_button(path, opts).element)
}

pub fn build_attachment_tooltip(info: &AttachmentTooltipInfo, opts: &CopyButtonOptions, error_label: Option<&str>) -> MentionTooltipNode {
    let el = MentionTooltipNode::div("mention-tip-path").child(
        MentionTooltipNode::span("mention-tip-att-icon")
            .attr("aria-hidden", "true")
            .html(attachment_icon_svg()),
    );
    let el = match &info.path {
        Some(path) => el.child(build_path_text(path)),
        None => {
            let mut text = MentionTooltipNode::div("mention-tip-path-text")
                .child(MentionTooltipNode::span("mention-tip-base").text(info.name.clone()));
            if let Some(size) = info.size {
                text.children.push(
                    MentionTooltipNode::span("mention-tip-att-size").text(format!(" · {}", format_attachment_size(size))),
                );
            }
            el.child(text)
        }
    };
    let copy_value = info.path.clone().unwrap_or_else(|| info.name.clone());
    let el = el.child(build_copy_button(&copy_value, opts).element);
    let Some(error) = info.error.as_ref() else {
        return el;
    };
    MentionTooltipNode::div("")
        .child(el)
        .child(MentionTooltipNode::div("mention-tip-att-error").text(error_label.unwrap_or(error).to_string()))
}

#[derive(Default)]
pub struct QuoteTooltipOptions {
    pub source: Option<String>,
    pub comment: Option<String>,
    pub copy_label: Option<String>,
    pub copy_comment_label: Option<String>,
    pub quote_label: Option<String>,
    pub comment_label: Option<String>,
}

/// `appendCommentBlock`: no block for a blank comment; the head carries the
/// optional label and the copy button.
pub fn append_comment_block(card: &mut MentionTooltipNode, comment: Option<&str>, opts: &QuoteTooltipOptions) {
    let Some(comment) = comment.filter(|value| !value.trim().is_empty()) else {
        return;
    };
    let mut head = MentionTooltipNode::div("mention-tip-quote-block-head");
    if let Some(label) = opts.comment_label.as_ref().filter(|value| !value.is_empty()) {
        head.children
            .push(MentionTooltipNode::div("mention-tip-quote-block-label").text(label.clone()));
    }
    let copy_opts = CopyButtonOptions {
        label: opts.copy_comment_label.clone().or_else(|| opts.copy_label.clone()),
        feedback_ms: None,
    };
    head.children.push(build_copy_button(comment, &copy_opts).element);
    card.children.push(
        MentionTooltipNode::div("mention-tip-quote-block")
            .child(head)
            .child(MentionTooltipNode::div("mention-tip-quote-comment").text(comment)),
    );
}

pub fn build_quote_tooltip(text: &str, opts: &QuoteTooltipOptions) -> MentionTooltipNode {
    let mut card = MentionTooltipNode::div("mention-tip-quote-card");
    let source = opts.source.clone().unwrap_or_default();
    if !source.trim().is_empty() {
        card.children
            .push(MentionTooltipNode::div("mention-tip-quote-source").text(source));
    }
    let mut quote_head = MentionTooltipNode::div("mention-tip-quote-block-head");
    if let Some(label) = opts.quote_label.as_ref().filter(|value| !value.is_empty()) {
        quote_head
            .children
            .push(MentionTooltipNode::div("mention-tip-quote-block-label").text(label.clone()));
    }
    let copy_opts = CopyButtonOptions { label: opts.copy_label.clone(), feedback_ms: None };
    quote_head.children.push(build_copy_button(text, &copy_opts).element);
    card.children.push(
        MentionTooltipNode::div("mention-tip-quote-block")
            .child(quote_head)
            .child(MentionTooltipNode::div("mention-tip-quote-text").text(text)),
    );
    append_comment_block(&mut card, opts.comment.as_deref(), opts);
    card
}

/// `buildTipAction`: a labelled action button.
pub fn build_tip_action(label: &str, icon: &str) -> MentionTooltipNode {
    MentionTooltipNode::new(ViewTag::Button, "mention-tip-media-open")
        .attr("type", "button")
        .html(format!("{icon}<span></span>"))
        .child(MentionTooltipNode::span("").text(label))
}

#[derive(Default)]
pub struct PastedTextTooltipOptions {
    pub meta: Option<String>,
    pub view_label: Option<String>,
    pub on_view: Option<Box<dyn FnMut()>>,
}

pub fn build_pasted_text_tooltip(text: &str, opts: PastedTextTooltipOptions) -> MentionTooltipNode {
    let mut card = MentionTooltipNode::div("mention-tip-pasted-text");
    card.children
        .push(MentionTooltipNode::div("mention-tip-name").text(pasted_text_pill_label(text)));
    if let Some(meta) = opts.meta.as_ref().filter(|value| !value.is_empty()) {
        card.children
            .push(MentionTooltipNode::div("mention-tip-pasted-text-meta").text(meta.clone()));
    }
    let mut actions = MentionTooltipNode::div("mention-tip-media-actions");
    if opts.on_view.is_some() {
        let label = opts.view_label.clone().unwrap_or_else(fallback_view_text);
        actions.children.push(build_tip_action(&label, &icon_svg("text", "sm")));
    }
    if !actions.children.is_empty() {
        card.children.push(actions);
    }
    card
}

#[derive(Default)]
pub struct SkillTooltipOptions {
    pub open_label: Option<String>,
    pub on_open: Option<Box<dyn FnMut(&str)>>,
}

pub fn build_mention_skill_tooltip(skill: &MentionTooltipSkillInfo, opts: SkillTooltipOptions) -> MentionTooltipNode {
    let mut card = MentionTooltipNode::div("mention-tip-skill");
    let mut head = MentionTooltipNode::div("mention-tip-head")
        .child(MentionTooltipNode::span("mention-tip-name").text(skill.name.clone()));
    if skill.path.as_ref().is_some_and(|value| !value.is_empty()) && opts.on_open.is_some() {
        let label = opts.open_label.clone().unwrap_or_else(fallback_open_skill);
        head.children.push(
            MentionTooltipNode::new(ViewTag::Button, "mention-tip-open")
                .attr("type", "button")
                .attr("aria-label", label)
                .html(icon_svg("external-link", "sm")),
        );
    }
    card.children.push(head);
    if !skill.description.is_empty() {
        card.children
            .push(MentionTooltipNode::div("mention-tip-desc").text(skill.description.clone()));
    }
    card
}

// ---------------------------------------------------------------------------
// Pure fallbacks
// ---------------------------------------------------------------------------

/// `createKimiI18n()` once, then `fallbackI18n.global.t(key)` per label.
pub fn fallback_i18n() -> &'static KimiI18n {
    static FALLBACK: OnceLock<KimiI18n> = OnceLock::new();
    FALLBACK.get_or_init(|| create_default_kimi_i18n(None))
}

/// `pastedTextCharCount`: counts UTF-16 code units, skipping low surrogates.
pub fn pasted_text_char_count(text: &str) -> usize {
    text.encode_utf16().filter(|unit| !(0xdc00..=0xdfff).contains(unit)).count()
}

pub fn fallback_copy_path() -> String {
    fallback_i18n().t("mention.copyPath", None)
}

pub fn fallback_view_fullscreen() -> String {
    fallback_i18n().t("mention.viewFullscreen", None)
}

pub fn fallback_open_skill() -> String {
    fallback_i18n().t("mention.openSkill", None)
}

pub fn fallback_view_text() -> String {
    fallback_i18n().t("composer.viewPastedText", None)
}

// ---------------------------------------------------------------------------
// Pure pill / link / selection decisions
// ---------------------------------------------------------------------------

/// `pillMention`.
pub fn pill_mention(
    mention_kind: Option<&str>,
    has_skill_class: bool,
    has_folder_class: bool,
    mention_name: Option<&str>,
    name_child_text: Option<&str>,
    mention_path: Option<&str>,
) -> TooltipMention {
    pill_mention_from_fields(
        mention_kind,
        has_skill_class,
        has_folder_class,
        mention_name.or(name_child_text),
        "",
        mention_path,
    )
}

/// `pillAttachment`.
pub fn pill_attachment(
    att_id: Option<&str>,
    raw_kind: Option<&str>,
    name: Option<&str>,
    name_child_text: Option<&str>,
    raw_size: Option<&str>,
) -> TooltipAttachmentPill {
    pill_attachment_from_fields(
        att_id.unwrap_or("").to_string(),
        raw_kind,
        name.or(name_child_text).unwrap_or("").to_string(),
        raw_size,
    )
}

/// `linkAttrsFromElement`: the dataset must carry a parseable http(s) href, a
/// bounded label and a known link kind.
pub fn link_attrs_from_fields(href: Option<&str>, label: Option<&str>, kind: Option<&str>, custom_label: Option<&str>) -> Option<LinkAttrs> {
    let href = href.filter(|value| !value.is_empty())?;
    if parse_http_url(href).is_none() {
        return None;
    }
    let label = label.filter(|value| !value.is_empty())?;
    if label.encode_utf16().count() > MAX_LINK_LABEL_LENGTH || !is_link_kind(kind) {
        return None;
    }
    Some(LinkAttrs {
        href: href.to_string(),
        label: label.to_string(),
        kind: kind.unwrap_or("").to_string(),
        custom_label: if custom_label == Some("true") { Some(true) } else { None },
    })
}

/// The pill facts `tooltipPillIdentity` and the content builders read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionTarget {
    pub pill: u64,
    pub is_attachment: bool,
    pub att_id: Option<String>,
    pub attachment_file_id: Option<String>,
    pub attachment_session_id: Option<String>,
    pub turn_id: Option<String>,
    pub owner_id: Option<u64>,
    pub attachment_kind: Option<String>,
    pub attachment_name: Option<String>,
}

/// `tooltipPillIdentity`: a JSON array of the owning editor (or message
/// coordinates) and the pill's attachment dataset; only attachment pills have
/// an identity.
pub fn pill_identity(target: &SelectionTarget) -> Option<String> {
    if !target.is_attachment {
        return None;
    }
    let owner = match target.owner_id {
        Some(id) => format!("composer:{id}"),
        None => {
            let turn_id = target.turn_id.clone().unwrap_or_default();
            let file_id = target.attachment_file_id.clone().unwrap_or_default();
            if turn_id.is_empty() && file_id.is_empty() {
                return None;
            }
            format!("message:{}:{}:{}", turn_id, target.attachment_session_id.clone().unwrap_or_default(), file_id)
        }
    };
    let quoted = |value: Option<&str>| serde_json::to_string(value.unwrap_or("")).unwrap_or_else(|_| "\"\"".to_string());
    Some(format!(
        "[{}, {}, {}, {}]",
        quoted(Some(&owner)),
        quoted(target.att_id.as_deref()),
        quoted(target.attachment_kind.as_deref()),
        quoted(target.attachment_name.as_deref()),
    ))
}

/// `consumeSelectedMediaEscape`: dismiss the editor selection and swallow the
/// Escape when a media pill is selected.
pub fn consume_selected_media_escape(selected: Option<&SelectionTarget>, mut dismiss_selection: impl FnMut(u64) -> bool) -> bool {
    let Some(selected) = selected else {
        return false;
    };
    if let Some(editor) = selected.owner_id {
        dismiss_selection(editor);
    }
    true
}

/// The `degradeSkillPill` attribute work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillPillAttributes {
    pub tab_index: Option<i64>,
    pub role: Option<String>,
    pub mention_href: Option<String>,
    pub remove_href: bool,
}

/// When skills are not known to be still loading, the pill becomes inert and
/// its href moves into the dataset.
pub fn degrade_skill_pill_attributes(skills_loaded: Option<bool>, tab_index: Option<i64>, role: Option<&str>, href: Option<&str>) -> SkillPillAttributes {
    if skills_loaded == Some(false) {
        return SkillPillAttributes { tab_index, role: role.map(str::to_string), mention_href: None, remove_href: false };
    }
    SkillPillAttributes {
        tab_index: Some(-1),
        role: None,
        mention_href: href.map(str::to_string),
        remove_href: href.is_some(),
    }
}

/// The restore work for an inert skill pill outside a quote body.
pub fn restore_skill_pill_attributes(is_inert: bool, in_quote_body: bool, mention_href: Option<&str>) -> Option<(i64, &'static str, Option<String>)> {
    if !is_inert || in_quote_body {
        return None;
    }
    Some((0, "button", mention_href.map(str::to_string)))
}

// ---------------------------------------------------------------------------
// Pure placement
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TooltipSide {
    #[default]
    Top,
    Bottom,
}

impl TooltipSide {
    pub fn as_str(self) -> &'static str {
        match self {
            TooltipSide::Top => "top",
            TooltipSide::Bottom => "bottom",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TooltipPlacement {
    pub top: f64,
    pub left: f64,
    pub side: TooltipSide,
    pub caret_x: f64,
}

/// `position`: prefer above the pill, flip below when it does not fit, clamp
/// into the viewport margins, and keep the caret 10px from each edge.
pub fn compute_tooltip_placement(
    anchor: &TooltipHoverRect,
    bubble_width: f64,
    bubble_height: f64,
    viewport_width: f64,
    viewport_height: f64,
    gap: f64,
    margin: f64,
) -> TooltipPlacement {
    let mut top = anchor.top - gap - bubble_height;
    let mut side = TooltipSide::Top;
    if top < margin {
        top = anchor.bottom + gap;
        side = TooltipSide::Bottom;
    }
    top = top.max(margin).min((viewport_height - margin - bubble_height).max(margin));
    let anchor_center_x = anchor.left + (anchor.right - anchor.left) / 2.0;
    let left = (anchor_center_x - bubble_width / 2.0)
        .max(margin)
        .min((viewport_width - margin - bubble_width).max(margin));
    let caret_x = (anchor_center_x - left).max(CARET_MIN_INSET).min(bubble_width - CARET_MIN_INSET);
    TooltipPlacement {
        top: js_math_round(top),
        left: js_math_round(left),
        side,
        caret_x: js_math_round(caret_x),
    }
}

/// The pointer-hover test with the live slop/gap tokens.
pub fn pointer_within_hover_region(
    pointer: (f64, f64),
    anchor: Option<&TooltipHoverRect>,
    bubble: Option<&TooltipHoverRect>,
    positioned: bool,
    anchor_connected: bool,
    hover_slop: f64,
    gap: f64,
) -> bool {
    let (x, y) = pointer;
    if x < 0.0 || y < 0.0 || !anchor_connected || !positioned {
        return false;
    }
    let (Some(anchor), Some(bubble)) = (anchor, bubble) else {
        return false;
    };
    is_point_in_tooltip_hover_region(x, y, anchor, bubble, Some(hover_slop), Some(gap))
}

// ---------------------------------------------------------------------------
// Probe cache
// ---------------------------------------------------------------------------

/// `probeCache` with `probeCacheFresh` / `rememberProbe`: insertion-ordered,
/// TTL-bound, capped at `PROBE_CACHE_MAX` entries.
#[derive(Debug, Default)]
pub struct ProbeCache {
    entries: Vec<(String, f64)>,
}

impl ProbeCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(key, _)| key.as_str())
    }

    pub fn fresh(&self, key: &str, now_ms: f64) -> bool {
        self.entries
            .iter()
            .find(|(cached, _)| cached == key)
            .is_some_and(|(_, at)| now_ms - at < PROBE_CACHE_TTL_MS)
    }

    /// Re-insert at the end, evict expired entries, then trim to the cap.
    pub fn remember(&mut self, key: &str, now_ms: f64) {
        self.entries.retain(|(cached, _)| cached != key);
        self.entries.push((key.to_string(), now_ms));
        self.entries.retain(|(_, at)| now_ms - at < PROBE_CACHE_TTL_MS);
        while self.entries.len() > PROBE_CACHE_MAX {
            self.entries.remove(0);
        }
    }

    pub fn probe_cache_fresh(&self, key: &str, now_ms: f64) -> bool {
        self.fresh(key, now_ms)
    }

    pub fn remember_probe(&mut self, key: &str, now_ms: f64) {
        self.remember(key, now_ms);
    }
}

/// The structural comparison that decides whether an attachment tooltip must
/// be rebuilt on an inventory update.
pub fn attachment_tooltip_structural_change(info: Option<&AttachmentTooltipInfo>, shown: Option<&AttachmentTooltipInfo>) -> bool {
    let error = |value: Option<&AttachmentTooltipInfo>| value.and_then(|v| v.error.clone());
    let preview = |value: Option<&AttachmentTooltipInfo>| value.and_then(|v| v.preview_url.clone());
    error(info) != error(shown) || preview(info) != preview(shown) || info.is_none() != shown.is_none()
}

// ---------------------------------------------------------------------------
// Host surface
// ---------------------------------------------------------------------------

pub type ProbeStrike = Box<dyn FnMut(&mut dyn MentionTooltipDom, bool)>;
pub type TooltipCallback = Box<dyn FnMut(&mut dyn MentionTooltipDom)>;
pub type TooltipListenerCallback = Box<dyn FnMut(&mut dyn MentionTooltipDom, MentionTooltipEvent)>;
pub type TooltipWatcher = Box<dyn FnMut(&mut dyn MentionTooltipDom)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MentionTooltipListener {
    PointerMove,
    MouseOut,
    FocusIn,
    FocusOut,
    KeyDown,
    PointerDown,
    ClickCapture,
    Resize,
    WindowBlur,
    DocumentPointerLeave,
}

impl MentionTooltipListener {
    /// The listeners `startMentionTooltip` registers.
    pub const ALL: [MentionTooltipListener; 10] = [
        MentionTooltipListener::PointerMove,
        MentionTooltipListener::MouseOut,
        MentionTooltipListener::FocusIn,
        MentionTooltipListener::FocusOut,
        MentionTooltipListener::KeyDown,
        MentionTooltipListener::PointerDown,
        MentionTooltipListener::ClickCapture,
        MentionTooltipListener::Resize,
        MentionTooltipListener::WindowBlur,
        MentionTooltipListener::DocumentPointerLeave,
    ];
}

/// A DOM event reduced to the facts the handlers read.
#[derive(Clone, Debug, PartialEq)]
pub enum MentionTooltipEvent {
    PointerMove { target: Option<u64>, synthetic: bool },
    MouseOut { target: Option<u64>, related: Option<u64> },
    FocusIn { target: Option<u64>, focus_visible: bool },
    FocusOut { target: Option<u64>, related: Option<u64> },
    KeyDown { target: Option<u64>, key: String, shift: bool, composing: bool },
    PointerDown { target: Option<u64> },
    ClickCapture { target: Option<u64> },
    Resize,
    WindowBlur,
    DocumentPointerLeave,
    Mutation,
}

/// The tooltip DOM plus the `MentionTooltipHost` callbacks. The desktop
/// renderer implements it on DOM nodes; tests use an in-memory host.
pub trait MentionTooltipDom {
    // Elements -------------------------------------------------------------
    fn create_node(&mut self, node: &MentionTooltipNode) -> u64;
    fn append(&mut self, parent: u64, child: u64);
    fn replace_children(&mut self, parent: u64, children: Vec<u64>);
    fn remove_node(&mut self, node: u64);
    fn remove_attribute(&mut self, node: u64, name: &str);
    fn set_attribute(&mut self, node: u64, name: &str, value: &str);
    fn has_attribute(&mut self, node: u64, name: &str) -> bool;
    fn attribute(&mut self, node: u64, name: &str) -> Option<String>;
    fn set_tab_index(&mut self, node: u64, value: Option<i64>);
    fn add_class(&mut self, node: u64, class_name: &str);
    fn remove_class(&mut self, node: u64, class_name: &str);
    fn toggle_class(&mut self, node: u64, class_name: &str, force: bool);
    fn has_class(&mut self, node: u64, class_name: &str) -> bool;
    fn set_inner_html(&mut self, node: u64, html: &str);
    fn set_style_property(&mut self, node: u64, property: &str, value: &str);
    fn append_to_body(&mut self, node: u64);
    fn contains(&mut self, ancestor: u64, node: u64) -> bool;
    fn closest(&mut self, node: u64, selector: &str) -> Option<u64>;
    fn query_selector(&mut self, root: u64, selector: &str) -> Option<u64>;
    fn query_all(&mut self, root: u64, selector: &str) -> Vec<u64>;
    fn bounding_rect(&mut self, node: u64) -> TooltipHoverRect;
    fn offset_size(&mut self, node: u64) -> (f64, f64);
    fn viewport_size(&mut self) -> (f64, f64);
    fn element_from_point(&mut self, x: f64, y: f64) -> Option<u64>;
    fn connected(&mut self, node: u64) -> bool;
    /// The focused element reduced to the facts `activeSelectedMediaPill` reads
    /// (`activeElement.closest('.ProseMirror')`).
    fn active_pill(&mut self) -> Option<SelectionTarget>;
    /// The dataset/class facts of a pill element.
    fn pill_target(&mut self, node: u64) -> SelectionTarget;
    /// `.attachment-pill.ProseMirror-selectednode.attachment-image/-video`
    /// inside the editor.
    fn selected_media_pills(&mut self, editor: u64) -> Vec<u64>;
    /// `editor.classList.contains('ProseMirror-focused')`.
    fn is_focused_editor(&mut self, editor: u64) -> bool;
    fn focus(&mut self, node: u64);
    fn set_link_pill(&mut self, pill: u64, next: Option<LinkAttrs>);
    fn set_pasted_text_pill(&mut self, pill: u64, text: &str);
    fn dismiss_node_selection(&mut self, editor: u64) -> bool;
    fn mount_link_card(&mut self, mount: LinkCardMount) -> Box<dyn Fn()>;
    fn browser_reference_tooltip(&mut self, pill: u64) -> MentionTooltipNode;
    fn resolve_attachment(&mut self, att_id: &str) -> Option<AttachmentTooltipInfo>;
    fn attachment_resolver_present(&mut self) -> bool;
    /// `resolveAttachmentPreviewUrl`: the (possibly minted) URL for a stored
    /// file, or `None` when unavailable.
    fn resolve_attachment_preview_url(&mut self, file_id: &str, session_id: Option<&str>, kind: &str) -> Option<String>;
    /// `host.resolveAttachmentPreviewUrl !== undefined`.
    fn preview_resolver_available(&mut self) -> bool {
        false
    }

    // Timers / observers ---------------------------------------------------
    fn now_ms(&mut self) -> f64;
    fn set_timeout(&mut self, delay_ms: u64, callback: TooltipCallback) -> u64;
    fn clear_timeout(&mut self, timer: u64);
    fn observe_resize(&mut self, node: u64);
    fn unobserve_resize(&mut self, node: u64);
    fn disconnect_resize(&mut self);
    fn observe_mutations(&mut self);
    fn disconnect_mutations(&mut self);

    // Pointer / focus ------------------------------------------------------
    fn pointer(&mut self) -> PointerTracker;
    fn ensure_pointer_tracking(&mut self);
    fn focus_visible(&mut self, node: u64) -> bool;
    fn focused_node(&mut self) -> Option<u64>;

    // Listeners ------------------------------------------------------------
    fn add_listener(&mut self, kind: MentionTooltipListener, callback: TooltipListenerCallback);
    fn remove_listeners(&mut self);
    fn watch_attachment_entries(&mut self, watcher: TooltipWatcher);
    fn watch_composer_selections(&mut self, watcher: TooltipWatcher);
    fn unwatch_attachment_entries(&mut self);
    fn unwatch_composer_selections(&mut self);

    // Host callbacks -------------------------------------------------------
    fn prevent_default(&mut self) {}
    fn stop_propagation(&mut self) {}
    fn stop_immediate_propagation(&mut self) {}

    /// `getComputedStyle(document.documentElement)` value of a custom property.
    fn token_px(&mut self, name: &str) -> Option<f64> {
        let _ = name;
        None
    }
    fn resolve_skill(&mut self, name: &str, path: Option<&str>) -> Option<MentionTooltipSkillInfo> {
        let _ = (name, path);
        None
    }
    fn open_path(&mut self, path: &str) {
        let _ = path;
    }
    fn open_attachment(&mut self, target: AttachmentOpenTarget) {
        let _ = target;
    }
    /// `host.openPath !== undefined`.
    fn open_path_available(&mut self) -> bool {
        false
    }
    /// `host.openAttachment !== undefined`.
    fn open_attachment_available(&mut self) -> bool {
        false
    }
    /// `host.mountLinkCard !== undefined`.
    fn link_card_available(&mut self) -> bool {
        false
    }
    fn skills_loaded(&mut self) -> Option<bool> {
        None
    }
    fn probe_path(&mut self, path: &str, kind: &str) -> Option<bool> {
        let _ = (path, kind);
        None
    }
    /// `host.probePath !== undefined`.
    fn probe_path_available(&mut self) -> bool {
        false
    }
    fn probe_scope(&mut self) -> Option<String> {
        None
    }
    fn copy_to_clipboard(&mut self, text: &str) -> bool {
        let _ = text;
        false
    }
    fn copy_path_label(&mut self) -> Option<String> {
        None
    }
    fn open_skill_label(&mut self) -> Option<String> {
        None
    }
    fn media_fullscreen_label(&mut self) -> Option<String> {
        None
    }
    fn media_preview_state_label(&mut self) -> Option<MediaOptionStringCallback> {
        None
    }
    fn media_upload_state_label(&mut self) -> Option<MediaStringCallback> {
        None
    }
    fn copy_quote_label(&mut self) -> Option<String> {
        None
    }
    fn copy_comment_label(&mut self) -> Option<String> {
        None
    }
    fn quote_block_label(&mut self) -> Option<String> {
        None
    }
    fn comment_block_label(&mut self) -> Option<String> {
        None
    }
    fn attachment_error_label(&mut self, error: &str) -> Option<String> {
        let _ = error;
        None
    }
    fn pasted_text_stats(&mut self, line_count: usize, char_count: usize) -> Option<String> {
        let _ = (line_count, char_count);
        None
    }
    fn view_pasted_text_label(&mut self) -> Option<String> {
        None
    }
    /// `host.openPastedText !== undefined`.
    fn has_open_pasted_text(&mut self) -> bool {
        false
    }
    fn open_pasted_text(&mut self, text: &str) {
        let _ = text;
    }
    /// `openPastedText(text, (next) => updateComposerPastedText(pill, next))`.
    fn open_pasted_text_with_save(&mut self, text: &str, pill: u64) {
        let _ = (text, pill);
        self.open_pasted_text(text);
    }
}

#[derive(Default)]
pub struct DesktopMentionTooltipDom {
    pub next_id: u64,
    pub active_timers: std::collections::BTreeSet<u64>,
    pub pointer_tracker: PointerTracker,
}

impl MentionTooltipDom for DesktopMentionTooltipDom {
    fn create_node(&mut self, _node: &MentionTooltipNode) -> u64 { self.next_id += 1; self.next_id }
    fn append(&mut self, _parent: u64, _child: u64) {}
    fn replace_children(&mut self, _parent: u64, _children: Vec<u64>) {}
    fn remove_node(&mut self, _node: u64) {}
    fn remove_attribute(&mut self, _node: u64, _name: &str) {}
    fn set_attribute(&mut self, _node: u64, _name: &str, _value: &str) {}
    fn has_attribute(&mut self, _node: u64, _name: &str) -> bool { false }
    fn attribute(&mut self, _node: u64, _name: &str) -> Option<String> { None }
    fn set_tab_index(&mut self, _node: u64, _value: Option<i64>) {}
    fn add_class(&mut self, _node: u64, _class_name: &str) {}
    fn remove_class(&mut self, _node: u64, _class_name: &str) {}
    fn toggle_class(&mut self, _node: u64, _class_name: &str, _force: bool) {}
    fn has_class(&mut self, _node: u64, _class_name: &str) -> bool { false }
    fn set_inner_html(&mut self, _node: u64, _html: &str) {}
    fn set_style_property(&mut self, _node: u64, _property: &str, _value: &str) {}
    fn append_to_body(&mut self, _node: u64) {}
    fn contains(&mut self, _ancestor: u64, _node: u64) -> bool { false }
    fn closest(&mut self, _node: u64, _selector: &str) -> Option<u64> { None }
    fn query_selector(&mut self, _root: u64, _selector: &str) -> Option<u64> { None }
    fn query_all(&mut self, _root: u64, _selector: &str) -> Vec<u64> { Vec::new() }
    fn bounding_rect(&mut self, _node: u64) -> TooltipHoverRect {
        TooltipHoverRect { left: 0.0, right: 0.0, top: 0.0, bottom: 0.0 }
    }
    fn offset_size(&mut self, _node: u64) -> (f64, f64) { (0.0, 0.0) }
    fn viewport_size(&mut self) -> (f64, f64) { (0.0, 0.0) }
    fn element_from_point(&mut self, _x: f64, _y: f64) -> Option<u64> { None }
    fn connected(&mut self, _node: u64) -> bool { false }
    fn active_pill(&mut self) -> Option<SelectionTarget> { None }
    fn pill_target(&mut self, _node: u64) -> SelectionTarget { SelectionTarget::default() }
    fn selected_media_pills(&mut self, _editor: u64) -> Vec<u64> { Vec::new() }
    fn is_focused_editor(&mut self, _editor: u64) -> bool { false }
    fn focus(&mut self, _node: u64) {}
    fn set_link_pill(&mut self, _pill: u64, _next: Option<LinkAttrs>) {}
    fn set_pasted_text_pill(&mut self, _pill: u64, _text: &str) {}
    fn dismiss_node_selection(&mut self, _editor: u64) -> bool { false }
    fn mount_link_card(&mut self, _mount: LinkCardMount) -> Box<dyn Fn()> { Box::new(|| {}) }
    fn browser_reference_tooltip(&mut self, _pill: u64) -> MentionTooltipNode { MentionTooltipNode::default() }
    fn resolve_attachment(&mut self, _att_id: &str) -> Option<AttachmentTooltipInfo> { None }
    fn attachment_resolver_present(&mut self) -> bool { false }
    fn resolve_attachment_preview_url(&mut self, _file_id: &str, _session_id: Option<&str>, _kind: &str) -> Option<String> { None }
    fn now_ms(&mut self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    fn set_timeout(&mut self, _delay_ms: u64, _callback: TooltipCallback) -> u64 {
        self.next_id += 1;
        self.active_timers.insert(self.next_id);
        self.next_id
    }
    fn clear_timeout(&mut self, timer: u64) { self.active_timers.remove(&timer); }
    fn observe_resize(&mut self, _node: u64) {}
    fn unobserve_resize(&mut self, _node: u64) {}
    fn disconnect_resize(&mut self) {}
    fn observe_mutations(&mut self) {}
    fn disconnect_mutations(&mut self) {}
    fn pointer(&mut self) -> PointerTracker { self.pointer_tracker.clone() }
    fn ensure_pointer_tracking(&mut self) {}
    fn focus_visible(&mut self, _node: u64) -> bool { false }
    fn focused_node(&mut self) -> Option<u64> { None }
    fn add_listener(&mut self, _kind: MentionTooltipListener, _callback: TooltipListenerCallback) {}
    fn remove_listeners(&mut self) {}
    fn watch_attachment_entries(&mut self, _watcher: TooltipWatcher) {}
    fn watch_composer_selections(&mut self, _watcher: TooltipWatcher) {}
    fn unwatch_attachment_entries(&mut self) {}
    fn unwatch_composer_selections(&mut self) {}
}

// ---------------------------------------------------------------------------
// Controller state
// ---------------------------------------------------------------------------

pub struct MediaControl {
    pub placeholder: MediaPlaceholder,
    pub minted_url: Option<String>,
    pub generation: u64,
}

/// An effect queued from a closure that has no host, applied in order by
/// [`MentionTooltipController::flush_pending`].
#[derive(Clone, Debug, PartialEq)]
pub enum PendingAction {
    SetLinkEditing(bool),
    Hide(bool),
    UpdateLink { pill: u64, next: Option<LinkAttrs> },
    FocusPill(u64),
    OpenPath(String),
    OpenAttachment(AttachmentOpenTarget),
    OpenPastedText { pill: u64, text: String, in_composer: bool },
}

#[derive(Default)]
pub struct MentionTooltipState {
    pub bubble: Option<u64>,
    pub caret: Option<u64>,
    pub anchor: Option<u64>,
    pub anchor_identity: Option<String>,
    pub shown_path: Option<String>,
    pub shown_probe_key: Option<String>,
    pub show_timer: Option<u64>,
    pub hide_timer: Option<u64>,
    pub media_ctl: Option<MediaControl>,
    pub shown_media_info: Option<Option<AttachmentTooltipInfo>>,
    pub hover_pill: Option<u64>,
    pub pinned_by_selection: bool,
    pub pinned_by_click: bool,
    pub link_editing: bool,
    pub pending_link_edit: bool,
    pub dispose_content: Option<Box<dyn Fn()>>,
    pub probe_cache: ProbeCache,
    pub probe_inflight: Vec<String>,
    pub tokens: HashMap<String, f64>,
    pub next_media_generation: u64,
    pub live_popover: Option<MediaPopover>,
    pub pending: Vec<PendingAction>,
    pub revoked_urls: Vec<String>,
}

#[derive(Clone, Default)]
pub struct MentionTooltipController {
    state: Rc<RefCell<MentionTooltipState>>,
}

impl MentionTooltipController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> std::cell::Ref<'_, MentionTooltipState> {
        self.state.borrow()
    }

    pub fn bubble(&self) -> Option<u64> {
        self.state.borrow().bubble
    }

    pub fn anchor(&self) -> Option<u64> {
        self.state.borrow().anchor
    }

    pub fn hover_pill(&self) -> Option<u64> {
        self.state.borrow().hover_pill
    }

    pub fn pinned_by_click(&self) -> bool {
        self.state.borrow().pinned_by_click
    }

    pub fn pinned_by_selection(&self) -> bool {
        self.state.borrow().pinned_by_selection
    }

    pub fn link_editing(&self) -> bool {
        self.state.borrow().link_editing
    }

    pub fn shown_probe_key(&self) -> Option<String> {
        self.state.borrow().shown_probe_key.clone()
    }

    pub fn probe_cache(&self) -> std::cell::Ref<'_, ProbeCache> {
        std::cell::Ref::map(self.state.borrow(), |state| &state.probe_cache)
    }

    /// `tokenPx(name, fallback)`: read once from the document root, then cached.
    pub fn token_px(&self, host: &mut dyn MentionTooltipDom, name: &str, fallback: f64) -> f64 {
        if let Some(value) = self.state.borrow().tokens.get(name) {
            return *value;
        }
        let value = host.token_px(name).filter(|value| value.is_finite()).unwrap_or(fallback);
        self.state.borrow_mut().tokens.insert(name.to_string(), value);
        value
    }

    pub fn gap(&self, host: &mut dyn MentionTooltipDom) -> f64 {
        self.token_px(host, "--space-1-5", GAP_FALLBACK)
    }

    pub fn viewport_margin(&self, host: &mut dyn MentionTooltipDom) -> f64 {
        self.token_px(host, "--p-mention-tip-vmargin", VIEWPORT_MARGIN_FALLBACK)
    }

    pub fn show_delay(&self, host: &mut dyn MentionTooltipDom) -> f64 {
        self.token_px(host, "--duration-tooltip", SHOW_DELAY_FALLBACK)
    }

    pub fn hide_grace(&self, host: &mut dyn MentionTooltipDom) -> f64 {
        self.token_px(host, "--duration-fast", HIDE_GRACE_FALLBACK)
    }

    pub fn hover_slop(&self, host: &mut dyn MentionTooltipDom) -> f64 {
        self.token_px(host, "--space-1", HOVER_SLOP_FALLBACK)
    }

    pub fn copy_feedback_ms(&self, host: &mut dyn MentionTooltipDom) -> f64 {
        self.token_px(host, "--duration-flash", COPY_FEEDBACK_MS_FALLBACK)
    }

    /// `buildCopyButton`'s click: copy through the host, then show feedback for
    /// the live `--duration-flash` duration.
    pub fn click_copy_button(&self, host: &mut dyn MentionTooltipDom, button: &mut CopyButton, value: &str) -> Option<u64> {
        let feedback_ms = self.copy_feedback_ms(host);
        button.on_click(value, feedback_ms, host)
    }

    fn clear_show_timer(&self, host: &mut dyn MentionTooltipDom) {
        if let Some(timer) = self.state.borrow_mut().show_timer.take() {
            host.clear_timeout(timer);
        }
    }

    fn clear_hide_timer(&self, host: &mut dyn MentionTooltipDom) {
        if let Some(timer) = self.state.borrow_mut().hide_timer.take() {
            host.clear_timeout(timer);
        }
    }

    fn release_content(&self) {
        let dispose = self.state.borrow_mut().dispose_content.take();
        self.state.borrow_mut().link_editing = false;
        if let Some(dispose) = dispose {
            dispose();
        }
    }

    /// `if (mediaPopoverCtl?.mintedUrl != null) URL.revokeObjectURL(...); mediaPopoverCtl = null`.
    fn revoke_media_url(&self) {
        let taken = self.state.borrow_mut().media_ctl.take();
        if let Some(url) = taken.and_then(|ctl| ctl.minted_url) {
            self.state.borrow_mut().revoked_urls.push(url);
        }
    }

    fn bubble_positioned(&self, host: &mut dyn MentionTooltipDom) -> bool {
        self.state
            .borrow()
            .bubble
            .is_some_and(|bubble| host.has_class(bubble, POSITIONED_CLASS))
    }

    /// `position(pill)`: write `top`/`left`, `data-side` and `--tip-caret-x`.
    pub fn position(&self, host: &mut dyn MentionTooltipDom, pill: u64) {
        let Some(bubble) = self.state.borrow().bubble else { return };
        let rect = host.bounding_rect(pill);
        let (bubble_width, bubble_height) = host.offset_size(bubble);
        let (viewport_width, viewport_height) = host.viewport_size();
        let gap = self.gap(host);
        let margin = self.viewport_margin(host);
        let placement = compute_tooltip_placement(&rect, bubble_width, bubble_height, viewport_width, viewport_height, gap, margin);
        host.set_attribute(bubble, "data-side", placement.side.as_str());
        host.set_style_property(bubble, "--tip-caret-x", &format!("{}px", js_number_text(placement.caret_x)));
        host.set_style_property(bubble, "top", &format!("{}px", js_number_text(placement.top)));
        host.set_style_property(bubble, "left", &format!("{}px", js_number_text(placement.left)));
    }

    fn pointer_within_hover_region(&self, host: &mut dyn MentionTooltipDom) -> bool {
        let pointer = host.pointer().last_pointer_position();
        let (anchor, bubble) = (self.state.borrow().anchor, self.state.borrow().bubble);
        let (Some(anchor), Some(bubble)) = (anchor, bubble) else { return false };
        let anchor_connected = host.connected(anchor);
        let anchor_rect = host.bounding_rect(anchor);
        let bubble_rect = host.bounding_rect(bubble);
        let positioned = host.has_class(bubble, POSITIONED_CLASS);
        let slop = self.hover_slop(host);
        let gap = self.gap(host);
        pointer_within_hover_region(pointer, Some(&anchor_rect), Some(&bubble_rect), positioned, anchor_connected, slop, gap)
    }

    /// `activeSelectedMediaPill`: exactly one selected image/video pill inside
    /// the focused editor.
    pub fn active_selected_media_pill(&self, host: &mut dyn MentionTooltipDom) -> Option<u64> {
        let active = host.active_pill()?;
        let editor = active.owner_id?;
        if !host.is_focused_editor(editor) {
            return None;
        }
        let selected = host.selected_media_pills(editor);
        if selected.len() == 1 {
            Some(selected[0])
        } else {
            None
        }
    }

    fn settle_selected(&self, host: &mut dyn MentionTooltipDom, selected: u64) {
        self.state.borrow_mut().pinned_by_selection = true;
        self.clear_show_timer(host);
        self.clear_hide_timer(host);
        if self.state.borrow().anchor != Some(selected) || !self.bubble_positioned(host) {
            self.show(host, selected);
        } else {
            self.position(host, selected);
        }
    }

    /// `syncSelectedMediaPopover`: pin while the selection exists, otherwise
    /// release and hide unless focus or the pointer keeps it.
    pub fn sync_selected_media_popover(&self, host: &mut dyn MentionTooltipDom) {
        if let Some(selected) = self.active_selected_media_pill(host) {
            self.settle_selected(host, selected);
            return;
        }
        if !self.state.borrow().pinned_by_selection {
            return;
        }
        self.state.borrow_mut().pinned_by_selection = false;
        let (bubble, focused) = (self.state.borrow().bubble, host.focused_node());
        if let (Some(bubble), Some(focused)) = (bubble, focused) {
            if host.contains(bubble, focused) {
                return;
            }
        }
        if !self.pointer_within_hover_region(host) {
            self.schedule_hide(host, true);
        }
    }

    /// `contentFor`: choose the tooltip body for a pill.
    pub fn build_content(&self, host: &mut dyn MentionTooltipDom, pill: u64) -> MentionTooltipNode {
        self.release_content();
        self.revoke_media_url();
        if host.has_class(pill, "browser-reference-pill") {
            return host.browser_reference_tooltip(pill);
        }
        if host.has_class(pill, "pasted-text-pill") {
            return self.pasted_text_content(host, pill);
        }
        if host.has_class(pill, "quote-pill") {
            return build_quote_tooltip(
                &host.attribute(pill, "data-quote-text").unwrap_or_default(),
                &QuoteTooltipOptions {
                    source: host.attribute(pill, "data-quote-source"),
                    comment: host.attribute(pill, "data-quote-comment"),
                    copy_label: host.copy_quote_label(),
                    copy_comment_label: host.copy_comment_label(),
                    quote_label: host.quote_block_label(),
                    comment_label: host.comment_block_label(),
                },
            );
        }
        if host.has_class(pill, "attachment-pill") {
            return self.attachment_content(host, pill);
        }
        if host.has_class(pill, "link-pill") {
            let attrs = link_attrs_from_fields(
                host.attribute(pill, "data-link-href").as_deref(),
                host.attribute(pill, "data-link-label").as_deref(),
                host.attribute(pill, "data-link-kind").as_deref(),
                host.attribute(pill, "data-link-custom-label").as_deref(),
            );
            if let Some(attrs) = attrs {
                return self.link_card_for(host, pill, attrs);
            }
        }
        let mention = mention_target(host, pill);
        if mention.kind == "skill" {
            return self.skill_content(host, pill, &mention);
        }
        let path = if mention.path != "" { mention.path.clone() } else { mention.name.clone() };
        build_mention_path_tooltip(&path, &CopyButtonOptions { label: host.copy_path_label(), feedback_ms: None })
    }

    fn pasted_text_content(&self, host: &mut dyn MentionTooltipDom, pill: u64) -> MentionTooltipNode {
        let text = host.attribute(pill, "data-pasted-text").unwrap_or_default();
        let stats = host.pasted_text_stats(pasted_text_line_count(&text), pasted_text_char_count(&text));
        let view_label = host.view_pasted_text_label();
        let in_composer = host.closest(pill, ".ProseMirror").is_some();
        let has_open = host.has_open_pasted_text();
        let on_view: Option<Box<dyn FnMut()>> = if has_open {
            let controller = self.clone();
            let text = text.clone();
            Some(Box::new(move || controller.request_pasted_text_view(pill, &text, in_composer)))
        } else {
            None
        };
        build_pasted_text_tooltip(&text, PastedTextTooltipOptions { meta: stats, view_label, on_view })
    }

    fn attachment_content(&self, host: &mut dyn MentionTooltipDom, pill: u64) -> MentionTooltipNode {
        let att = attachment_target(host, pill);
        let in_composer = host.closest(pill, ".ProseMirror").is_some();
        let info = if in_composer { host.resolve_attachment(&att.att_id) } else { None };
        if att.kind == "image" || att.kind == "video" {
            return self.media_content(host, pill, &att, info);
        }
        let error_label = info
            .as_ref()
            .and_then(|info| info.error.as_deref())
            .map(|error| host.attachment_error_label(error).unwrap_or_else(|| error.to_string()));
        let mut resolved = info.clone().unwrap_or_else(|| AttachmentTooltipInfo {
            name: att.name.clone(),
            path: None,
            size: None,
            error: None,
            uploading: None,
            upload_progress: None,
            file_id: None,
            session_id: None,
            preview_url: None,
        });
        resolved.size = resolved.size.or(att.size);
        build_attachment_tooltip(
            &resolved,
            &CopyButtonOptions { label: host.copy_path_label(), feedback_ms: None },
            error_label.as_deref(),
        )
    }

    fn media_content(
        &self,
        host: &mut dyn MentionTooltipDom,
        pill: u64,
        att: &TooltipAttachmentPill,
        info: Option<AttachmentTooltipInfo>,
    ) -> MentionTooltipNode {
        let kind = att.kind.clone();
        let open_url = info
            .as_ref()
            .and_then(|info| info.preview_url.clone())
            .or_else(|| host.attribute(pill, "data-attachment-url"))
            .unwrap_or_default();
        let file_id = info
            .as_ref()
            .and_then(|info| info.file_id.clone())
            .or_else(|| host.attribute(pill, "data-attachment-file-id").filter(|value| !value.is_empty()));
        let session_id = info
            .as_ref()
            .and_then(|info| info.session_id.clone())
            .or_else(|| host.attribute(pill, "data-attachment-session-id").filter(|value| !value.is_empty()));
        let can_open = host.open_attachment_available() && (!open_url.is_empty() || file_id.is_some());
        {
            let mut state = self.state.borrow_mut();
            state.shown_media_info = Some(info.clone());
            state.next_media_generation += 1;
            let generation = state.next_media_generation;
            state.media_ctl = Some(MediaControl { placeholder: MediaPlaceholder::Icon, minted_url: None, generation });
        }
        let name = info.as_ref().map(|info| info.name.clone()).unwrap_or(att.name.clone());
        let error_label = info
            .as_ref()
            .and_then(|info| info.error.as_deref())
            .map(|error| host.attachment_error_label(error).unwrap_or_else(|| error.to_string()));
        let on_fullscreen: Option<MediaVoidCallback> = if can_open {
            let controller = self.clone();
            let target = AttachmentOpenTarget {
                url: open_url.clone(),
                file_id: file_id.clone(),
                name: name.clone(),
                media_type: host.attribute(pill, "data-attachment-media-type").filter(|value| !value.is_empty()),
                kind: Some(kind.clone()),
                session_id: session_id.clone(),
            };
            Some(Box::new(move || controller.request_open_attachment(target.clone())))
        } else {
            None
        };
        let mut popover = build_attachment_media_popover(
            &MediaPopoverInfo {
                kind: kind.clone(),
                name: name.clone(),
                size: info.as_ref().and_then(|info| info.size).or(att.size),
                error: info.as_ref().and_then(|info| info.error.clone()),
                copy_value: Some(info.as_ref().and_then(|info| info.path.clone()).unwrap_or(att.name.clone())),
            },
            MediaPopoverOptions {
                upload_state: media_upload_state_for(info.as_ref()),
                upload_state_label: host.media_upload_state_label(),
                copy_label: host.copy_path_label(),
                fullscreen_label: host.media_fullscreen_label(),
                error_label,
                state_label: host.media_preview_state_label(),
                on_copy: None,
                on_fullscreen,
            },
        );
        let generation = self.state.borrow().media_ctl.as_ref().map(|ctl| ctl.generation).unwrap_or(0);
        if let Some(url) = info.as_ref().and_then(|info| info.preview_url.clone()) {
            popover.set_preview(&url);
            self.set_media_placeholder(MediaPlaceholder::Icon);
        } else if info.as_ref().and_then(|info| info.uploading) == Some(true) {
            popover.set_placeholder(MediaPlaceholder::Uploading, None);
            self.set_media_placeholder(MediaPlaceholder::Uploading);
        } else if file_id.is_some() && host.preview_resolver_available() {
            let file_id = file_id.unwrap_or_default();
            popover.set_placeholder(MediaPlaceholder::Loading, None);
            self.set_media_placeholder(MediaPlaceholder::Loading);
            match host.resolve_attachment_preview_url(&file_id, session_id.as_deref(), &kind) {
                Some(url) => self.apply_resolved_preview(&mut popover, url, generation),
                None => {
                    popover.set_placeholder(MediaPlaceholder::Unavailable, None);
                    self.set_media_placeholder(MediaPlaceholder::Unavailable);
                }
            }
        } else if !open_url.is_empty() {
            popover.set_preview(&open_url);
        } else {
            popover.set_placeholder(MediaPlaceholder::Unavailable, None);
            self.set_media_placeholder(MediaPlaceholder::Unavailable);
        }
        append_comment_block(
            &mut popover.root,
            host.attribute(pill, "data-attachment-comment").as_deref(),
            &QuoteTooltipOptions {
                comment_label: host.comment_block_label(),
                copy_comment_label: host.copy_comment_label(),
                copy_label: None,
                ..Default::default()
            },
        );
        // The controller keeps the live popover so inventory updates can call
        // its setters while the bubble is shown.
        self.state.borrow_mut().live_popover = Some(popover.clone());
        popover.root
    }

    /// The `.then((url) => ...)` body of `resolveAttachmentPreviewUrl`: a stale
    /// generation revokes the minted URL instead of applying it.
    fn apply_resolved_preview(&self, popover: &mut MediaPopover, url: String, generation: u64) {
        let current = self.state.borrow().media_ctl.as_ref().map(|ctl| ctl.generation);
        if current != Some(generation) {
            self.state.borrow_mut().revoked_urls.push(url);
            return;
        }
        popover.set_preview(&url);
        let mut state = self.state.borrow_mut();
        if let Some(ctl) = state.media_ctl.as_mut() {
            ctl.minted_url = Some(url);
        }
    }

    fn set_media_placeholder(&self, placeholder: MediaPlaceholder) {
        let mut state = self.state.borrow_mut();
        if let Some(ctl) = state.media_ctl.as_mut() {
            ctl.placeholder = placeholder;
        }
    }

    fn link_card_for(&self, host: &mut dyn MentionTooltipDom, pill: u64, attrs: LinkAttrs) -> MentionTooltipNode {
        if !host.link_card_available() {
            return build_mention_path_tooltip(&attrs.href, &CopyButtonOptions { label: host.copy_path_label(), feedback_ms: None });
        }
        let editable = host.closest(pill, ".ProseMirror").is_some();
        let initial_mode = if editable && self.state.borrow().pending_link_edit { LinkCardMode::Edit } else { LinkCardMode::View };
        let set_editing_controller = self.clone();
        let save_controller = self.clone();
        let remove_controller = self.clone();
        let close_controller = self.clone();
        let container = MentionTooltipNode::div("link-card-mount");
        let mount = LinkCardMount {
            container: container.clone(),
            attrs,
            editable,
            initial_mode,
            set_editing: Box::new(move |editing| {
                set_editing_controller.state.borrow_mut().pending.push(PendingAction::SetLinkEditing(editing))
            }),
            save: Box::new(move |next| {
                let mut state = save_controller.state.borrow_mut();
                state.pending.push(PendingAction::Hide(true));
                state.pending.push(PendingAction::UpdateLink { pill, next: Some(next) });
                state.pending.push(PendingAction::FocusPill(pill));
            }),
            remove: Box::new(move || {
                let mut state = remove_controller.state.borrow_mut();
                state.pending.push(PendingAction::Hide(true));
                state.pending.push(PendingAction::UpdateLink { pill, next: None });
            }),
            close: Box::new(move || {
                let mut state = close_controller.state.borrow_mut();
                state.pending.push(PendingAction::Hide(true));
                state.pending.push(PendingAction::FocusPill(pill));
            }),
        };
        let dispose = host.mount_link_card(mount);
        self.state.borrow_mut().dispose_content = Some(dispose);
        container
    }

    fn skill_content(&self, host: &mut dyn MentionTooltipDom, pill: u64, mention: &TooltipMention) -> MentionTooltipNode {
        let skill = host.resolve_skill(&mention.name, Some(mention.path.as_str()).filter(|path| !path.is_empty()));
        let skill_has_path = skill.as_ref().and_then(|skill| skill.path.as_ref()).is_some();
        let can_open = skill_has_path && host.open_path_available();
        if !skill_has_path || !host.open_path_available() {
            self.degrade_skill_pill(host, pill);
        } else if host.has_class(pill, "mention-inert") && host.closest(pill, ".q-body").is_none() {
            let restore =
                restore_skill_pill_attributes(true, false, host.attribute(pill, "data-mention-href").as_deref());
            if let Some((tab_index, role, mention_href)) = restore {
                host.set_tab_index(pill, Some(tab_index));
                host.set_attribute(pill, "role", role);
                if let Some(href) = mention_href {
                    host.set_attribute(pill, "href", &href);
                    host.remove_attribute(pill, "data-mention-href");
                }
            }
            host.remove_class(pill, "mention-inert");
        }
        let info = skill.unwrap_or(MentionTooltipSkillInfo {
            name: mention.name.clone(),
            description: String::new(),
            path: None,
        });
        let on_open = if can_open {
            let controller = self.clone();
            Some(Box::new(move |path: &str| controller.request_open_path(path)) as Box<dyn FnMut(&str)>)
        } else {
            None
        };
        build_mention_skill_tooltip(&info, SkillTooltipOptions { open_label: host.open_skill_label(), on_open })
    }

    fn degrade_skill_pill(&self, host: &mut dyn MentionTooltipDom, pill: u64) {
        let href = host.attribute(pill, "href");
        let attrs = degrade_skill_pill_attributes(
            host.skills_loaded(),
            None,
            host.attribute(pill, "role").as_deref(),
            href.as_deref(),
        );
        if let Some(value) = attrs.tab_index {
            host.set_tab_index(pill, Some(value));
        }
        match attrs.role {
            Some(role) => host.set_attribute(pill, "role", &role),
            None => host.remove_attribute(pill, "role"),
        }
        if let Some(href) = attrs.mention_href {
            host.set_attribute(pill, "data-mention-href", &href);
        }
        if attrs.remove_href {
            host.remove_attribute(pill, "href");
        }
        host.add_class(pill, "mention-inert");
    }

    // -- queued effects -----------------------------------------------------

    pub fn request_open_path(&self, path: &str) {
        let mut state = self.state.borrow_mut();
        state.pending.push(PendingAction::Hide(true));
        state.pending.push(PendingAction::OpenPath(path.to_string()));
    }

    pub fn request_open_attachment(&self, target: AttachmentOpenTarget) {
        let mut state = self.state.borrow_mut();
        state.pending.push(PendingAction::Hide(true));
        state.pending.push(PendingAction::OpenAttachment(target));
    }

    pub fn request_pasted_text_view(&self, pill: u64, text: &str, in_composer: bool) {
        let mut state = self.state.borrow_mut();
        state.pending.push(PendingAction::Hide(true));
        state.pending.push(PendingAction::OpenPastedText { pill, text: text.to_string(), in_composer });
    }

    /// Apply every queued action in order.
    pub fn flush_pending(&self, host: &mut dyn MentionTooltipDom) {
        loop {
            let action = {
                let mut state = self.state.borrow_mut();
                if state.pending.is_empty() {
                    break;
                }
                state.pending.remove(0)
            };
            match action {
                PendingAction::SetLinkEditing(editing) => {
                    self.state.borrow_mut().link_editing = editing;
                    if editing {
                        self.clear_show_timer(host);
                        self.clear_hide_timer(host);
                        self.state.borrow_mut().pinned_by_click = true;
                    }
                }
                PendingAction::Hide(force) => self.hide(host, force),
                PendingAction::UpdateLink { pill, next } => host.set_link_pill(pill, next),
                PendingAction::FocusPill(pill) => {
                    if let Some(editor) = host.closest(pill, ".ProseMirror") {
                        host.focus(editor);
                    }
                }
                PendingAction::OpenPath(path) => host.open_path(&path),
                PendingAction::OpenAttachment(target) => host.open_attachment(target),
                PendingAction::OpenPastedText { pill, text, in_composer } => {
                    if in_composer {
                        host.open_pasted_text_with_save(&text, pill);
                    } else {
                        host.open_pasted_text(&text);
                    }
                }
            }
        }
    }

    // -- core show/hide -----------------------------------------------------

    /// `show(pill)`: create the bubble once, fill it, position it, arm probes
    /// and the mutation observer.
    pub fn show(&self, host: &mut dyn MentionTooltipDom, pill: u64) {
        if self.state.borrow().bubble.is_none() {
            let bubble = host.create_node(
                &MentionTooltipNode::div("ui-tip-surface mention-tip")
                    .attr("id", TOOLTIP_ID)
                    .attr("role", "tooltip"),
            );
            host.append_to_body(bubble);
            let caret = host.create_node(&MentionTooltipNode::span("mention-tip-caret").attr("aria-hidden", "true"));
            let mut state = self.state.borrow_mut();
            state.bubble = Some(bubble);
            state.caret = Some(caret);
        }
        let bubble = self.state.borrow().bubble.expect("bubble");
        host.observe_resize(bubble);
        if let Some(anchor) = self.state.borrow().anchor {
            host.remove_attribute(anchor, "aria-describedby");
        }
        self.state.borrow_mut().anchor = Some(pill);
        let target = host.pill_target(pill);
        self.state.borrow_mut().anchor_identity = pill_identity(&target);
        host.set_attribute(pill, "aria-describedby", TOOLTIP_ID);
        self.state.borrow_mut().shown_probe_key = None;
        let probe_request = self.probe_request_for(host, pill);
        let content = self.build_content(host, pill);
        let view = finish_view(content);
        let mut children = Vec::new();
        if let Some(content) = view.content.as_ref() {
            children.push(host.create_node(content));
        }
        if let Some(caret) = self.state.borrow().caret {
            children.push(caret);
        }
        host.replace_children(bubble, children);
        host.toggle_class(bubble, MEDIA_CLASS, view.media);
        host.toggle_class(bubble, ACTIONS_CLASS, view.actions);
        host.toggle_class(bubble, CARD_CLASS, view.card);
        host.set_attribute(bubble, "role", &view.role);
        host.remove_class(bubble, POSITIONED_CLASS);
        self.position(host, pill);
        host.add_class(bubble, POSITIONED_CLASS);
        host.remove_attribute(bubble, "inert");
        if let Some((path, kind, action_path, strike)) = probe_request {
            if host.probe_path_available() {
                let scope = host.probe_scope().unwrap_or_default();
                let key = format!("{}|{}", scope, action_path.clone().unwrap_or_else(|| path.clone()));
                if !self.probe_cache().fresh(&key, host.now_ms()) {
                    let spinner =
                        host.create_node(&MentionTooltipNode::span("mention-tip-spinner").attr("aria-hidden", "true"));
                    let path_text = host.query_selector(bubble, ".mention-tip-path-text");
                    host.append(path_text.unwrap_or(bubble), spinner);
                    self.probe(host, &path, &kind, action_path.as_deref(), strike);
                }
            }
        }
        host.observe_mutations();
    }

    fn probe_request_for(
        &self,
        host: &mut dyn MentionTooltipDom,
        pill: u64,
    ) -> Option<(String, String, Option<String>, Option<ProbeStrike>)> {
        if host.has_class(pill, "attachment-pill") {
            self.state.borrow_mut().shown_path = None;
            let att = attachment_target(host, pill);
            let in_composer = host.closest(pill, ".ProseMirror").is_some();
            let resolver_present = host.attachment_resolver_present();
            let info = if in_composer { host.resolve_attachment(&att.att_id) } else { None };
            let requested = match info {
                None => {
                    if resolver_present && in_composer {
                        mark_attachment_missing(host, &att.att_id, true);
                    }
                    None
                }
                Some(info) => {
                    mark_attachment_missing(host, &att.att_id, false);
                    info.path.clone().filter(|_| att.kind == "file" || att.kind == "folder")
                }
            };
            if let Some(path) = requested {
                let att_id = att.att_id.clone();
                let strike: ProbeStrike = Box::new(move |host, missing| mark_attachment_missing(host, &att_id, missing));
                return Some((path, att.kind.clone(), None, Some(strike)));
            }
        } else if !host.has_class(pill, "quote-pill") {
            let mention = mention_target(host, pill);
            let shown_path = if mention.kind != "skill" && mention.path != "" { Some(mention.path.clone()) } else { None };
            self.state.borrow_mut().shown_path = shown_path.clone();
            if let Some(path) = shown_path {
                let kind = if mention.kind == "folder" { "folder".to_string() } else { "file".to_string() };
                return Some((path, kind, host.attribute(pill, "data-mention-action-path"), None));
            }
        }
        None
    }

    /// `probe`: share an in-flight probe per key, strike on a missing path and
    /// cache existing ones.
    pub fn probe(&self, host: &mut dyn MentionTooltipDom, path: &str, kind: &str, action_path: Option<&str>, strike: Option<ProbeStrike>) {
        if path.is_empty() || !host.probe_path_available() {
            return;
        }
        let scope = host.probe_scope().unwrap_or_default();
        let target = action_path.unwrap_or(path).to_string();
        let key = format!("{scope}|{target}");
        if self.probe_cache().fresh(&key, host.now_ms()) {
            return;
        }
        self.state.borrow_mut().shown_probe_key = Some(key.clone());
        if self.state.borrow().probe_inflight.contains(&key) {
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            state.probe_inflight.push(key.clone());
        }
        let exists = host.probe_path(&target, kind).unwrap_or(true);
        let scope_unchanged = host.probe_scope().unwrap_or_default() == scope;
        if scope_unchanged {
            if exists {
                let now = host.now_ms();
                self.state.borrow_mut().probe_cache.remember(&key, now);
            }
            match strike {
                Some(mut callback) => callback(host, !exists),
                None => mark_missing(host, &target, !exists),
            }
        }
        self.state.borrow_mut().probe_inflight.retain(|inflight| inflight != &key);
        // The spinner is removed only for a probe that applied its result.
        if scope_unchanged && self.state.borrow().shown_probe_key.as_deref() == Some(key.as_str()) {
            let bubble = self.state.borrow().bubble;
            if let Some(bubble) = bubble {
                if let Some(spinner) = host.query_selector(bubble, ".mention-tip-spinner") {
                    host.remove_node(spinner);
                }
            }
        }
    }

    /// `hide(force)`: the selection keeps the popover alive unless forced.
    pub fn hide(&self, host: &mut dyn MentionTooltipDom, force: bool) {
        if !force {
            if let Some(selected) = self.active_selected_media_pill(host) {
                self.settle_selected(host, selected);
                return;
            }
        }
        {
            let mut state = self.state.borrow_mut();
            state.pinned_by_selection = false;
            state.pinned_by_click = false;
        }
        self.release_content();
        self.clear_show_timer(host);
        self.clear_hide_timer(host);
        if let Some(anchor) = self.state.borrow().anchor {
            host.remove_attribute(anchor, "aria-describedby");
        }
        {
            let mut state = self.state.borrow_mut();
            state.anchor = None;
            state.anchor_identity = None;
            state.shown_path = None;
            state.shown_probe_key = None;
            state.shown_media_info = None;
            state.hover_pill = None;
        }
        self.revoke_media_url();
        host.disconnect_mutations();
        if let Some(bubble) = self.state.borrow().bubble {
            host.unobserve_resize(bubble);
            host.remove_class(bubble, POSITIONED_CLASS);
            host.set_attribute(bubble, "inert", "");
        }
    }

    pub fn schedule_show(&self, host: &mut dyn MentionTooltipDom, pill: u64) {
        self.clear_show_timer(host);
        self.clear_hide_timer(host);
        let delay = if self.bubble_positioned(host) { 0.0 } else { self.show_delay(host) };
        let shared = self.clone();
        let timer = host.set_timeout(delay.max(0.0) as u64, Box::new(move |host| {
            shared.state.borrow_mut().show_timer = None;
            if host.connected(pill) {
                shared.show(host, pill);
            }
        }));
        self.state.borrow_mut().show_timer = Some(timer);
    }

    pub fn schedule_hide(&self, host: &mut dyn MentionTooltipDom, respect_pointer: bool) {
        if self.state.borrow().pinned_by_click {
            return;
        }
        self.clear_show_timer(host);
        self.clear_hide_timer(host);
        let grace = self.hide_grace(host);
        let shared = self.clone();
        let timer = host.set_timeout(grace.max(0.0) as u64, Box::new(move |host| {
            shared.state.borrow_mut().hide_timer = None;
            if respect_pointer && shared.pointer_within_hover_region(host) {
                return;
            }
            shared.hide(host, false);
        }));
        self.state.borrow_mut().hide_timer = Some(timer);
    }

    // -- pointer / focus / keyboard -----------------------------------------

    /// `onPointerMove`.
    pub fn on_pointer_move(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>, synthetic: bool) {
        if synthetic {
            return;
        }
        if let Some(selected) = self.active_selected_media_pill(host) {
            self.state.borrow_mut().pinned_by_selection = true;
            self.clear_hide_timer(host);
            if self.state.borrow().anchor != Some(selected) || !self.bubble_positioned(host) {
                self.show(host, selected);
            }
            return;
        }
        self.state.borrow_mut().pinned_by_selection = false;
        if self.state.borrow().pinned_by_click {
            return;
        }
        let pill = target.and_then(|target| closest_pill(host, target));
        let Some(pill) = pill else {
            self.state.borrow_mut().hover_pill = None;
            let (bubble, target) = (self.state.borrow().bubble, target);
            if let (Some(bubble), Some(target)) = (bubble, target) {
                if host.contains(bubble, target) {
                    self.clear_hide_timer(host);
                    return;
                }
            }
            if self.pointer_within_hover_region(host) {
                self.clear_hide_timer(host);
            } else if self.state.borrow().anchor.is_some()
                && self.bubble_positioned(host)
                && self.state.borrow().hide_timer.is_none()
            {
                self.schedule_hide(host, true);
            }
            return;
        };
        if self.state.borrow().hover_pill == Some(pill) {
            return;
        }
        self.state.borrow_mut().hover_pill = Some(pill);
        if self.state.borrow().anchor == Some(pill) {
            self.clear_hide_timer(host);
            return;
        }
        self.schedule_show(host, pill);
    }

    /// `onMouseOut`.
    pub fn on_mouse_out(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>, related: Option<u64>) {
        let Some(target) = target else { return };
        let Some(pill) = closest_pill(host, target) else { return };
        if let Some(to) = related {
            if host.contains(pill, to) || self.state.borrow().bubble.is_some_and(|bubble| host.contains(bubble, to)) {
                return;
            }
        }
        self.state.borrow_mut().hover_pill = None;
        self.schedule_hide(host, true);
    }

    /// `onFocusIn`.
    pub fn on_focus_in(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>, focus_visible: bool) {
        let Some(target) = target else { return };
        if !focus_visible || !host.focus_visible(target) {
            return;
        }
        let Some(pill) = closest_pill(host, target) else { return };
        if self.state.borrow().anchor == Some(pill) {
            self.clear_hide_timer(host);
            return;
        }
        self.schedule_show(host, pill);
    }

    /// `onFocusOut`.
    pub fn on_focus_out(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>, related: Option<u64>) {
        let Some(target) = target else { return };
        if closest_pill(host, target).is_none() {
            return;
        }
        if let (Some(bubble), Some(to)) = (self.state.borrow().bubble, related) {
            if host.contains(bubble, to) {
                return;
            }
        }
        self.schedule_hide(host, false);
    }

    /// `pinComposerActionPill`.
    pub fn pin_composer_action_pill(&self, host: &mut dyn MentionTooltipDom, pill: u64) -> bool {
        let pinnable = host.has_class(pill, "pasted-text-pill")
            || (host.has_class(pill, "link-pill") && host.closest(pill, ".ProseMirror").is_some());
        if !pinnable {
            return false;
        }
        self.clear_show_timer(host);
        self.clear_hide_timer(host);
        if self.state.borrow().anchor != Some(pill) || !self.bubble_positioned(host) {
            self.show(host, pill);
        }
        self.state.borrow_mut().pinned_by_click = true;
        true
    }

    /// `startLinkEdit`.
    pub fn start_link_edit(&self, host: &mut dyn MentionTooltipDom, pill: u64) {
        self.clear_show_timer(host);
        self.clear_hide_timer(host);
        self.state.borrow_mut().pending_link_edit = true;
        self.show(host, pill);
        self.state.borrow_mut().pending_link_edit = false;
        self.state.borrow_mut().pinned_by_click = true;
    }

    /// `activateSkillPill` (keyboard or click): outside the composer and quote
    /// body, opens the skill path, degrading when it has none.
    pub fn activate_skill_pill(&self, host: &mut dyn MentionTooltipDom, pill: u64) -> bool {
        if host.closest(pill, ".ProseMirror").is_some() || host.closest(pill, ".q-body").is_some() {
            return false;
        }
        let mention = mention_target(host, pill);
        if mention.kind != "skill" {
            return false;
        }
        let skill = host.resolve_skill(&mention.name, Some(mention.path.as_str()).filter(|path| !path.is_empty()));
        let Some(path) = skill.as_ref().and_then(|skill| skill.path.clone()) else {
            self.degrade_skill_pill(host, pill);
            return false;
        };
        if !host.open_path_available() {
            return false;
        }
        host.prevent_default();
        host.stop_propagation();
        self.hide(host, true);
        host.open_path(&path);
        true
    }

    /// `activateAttachmentPill`.
    pub fn activate_attachment_pill(&self, host: &mut dyn MentionTooltipDom, pill: u64) -> bool {
        if !host.has_class(pill, "attachment-pill") {
            return false;
        }
        if host.closest(pill, ".ProseMirror").is_some() || host.closest(pill, ".q-body").is_some() {
            return false;
        }
        let url = host.attribute(pill, "data-attachment-url").unwrap_or_default();
        if url.is_empty() || !host.open_attachment_available() {
            return false;
        }
        let att = attachment_target(host, pill);
        host.prevent_default();
        host.stop_propagation();
        self.hide(host, true);
        let file_id = host.attribute(pill, "data-attachment-file-id").filter(|value| !value.is_empty());
        let media_type = host.attribute(pill, "data-attachment-media-type").filter(|value| !value.is_empty());
        let kind = host.attribute(pill, "data-attachment-kind").filter(|value| !value.is_empty());
        let session_id = host.attribute(pill, "data-attachment-session-id").filter(|value| !value.is_empty());
        host.open_attachment(AttachmentOpenTarget {
            url,
            file_id,
            name: att.name,
            media_type,
            kind,
            session_id,
        });
        true
    }

    /// `onClickCapture`.
    pub fn on_click_capture(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>) {
        let Some(target) = target else { return };
        let Some(pill) = closest_pill(host, target) else { return };
        if self.pin_composer_action_pill(host, pill) {
            return;
        }
        if self.activate_skill_pill(host, pill) {
            return;
        }
        self.activate_attachment_pill(host, pill);
    }

    /// `onResize`: keep the link card anchored while editing, otherwise hide.
    pub fn on_resize(&self, host: &mut dyn MentionTooltipDom) {
        if self.state.borrow().link_editing {
            if let Some(anchor) = self.state.borrow().anchor {
                self.position(host, anchor);
                return;
            }
        }
        self.hide(host, false);
    }

    /// `onPointerDown`: clicking outside the bubble hides, except for the
    /// pasted-text/link anchors that own the click.
    pub fn on_pointer_down(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>) {
        let (bubble, anchor) = (self.state.borrow().bubble, self.state.borrow().anchor);
        if let (Some(bubble), Some(target)) = (bubble, target) {
            if host.contains(bubble, target) {
                return;
            }
        }
        if let (Some(anchor), Some(target)) = (anchor, target) {
            if host.contains(anchor, target)
                && (host.has_class(anchor, "pasted-text-pill") || host.has_class(anchor, "link-pill"))
            {
                return;
            }
        }
        self.hide(host, false);
    }

    pub fn content_for(&self, host: &mut dyn MentionTooltipDom, pill: u64) -> MentionTooltipNode {
        self.build_content(host, pill)
    }

    /// `onWindowBlur` / `onDocumentPointerLeave`.
    pub fn on_pointer_leave(&self, host: &mut dyn MentionTooltipDom) {
        self.state.borrow_mut().hover_pill = None;
        self.hide(host, false);
    }

    pub fn on_window_blur(&self, host: &mut dyn MentionTooltipDom) {
        self.on_pointer_leave(host);
    }

    pub fn on_document_pointer_leave(&self, host: &mut dyn MentionTooltipDom) {
        self.on_pointer_leave(host);
    }

    pub fn on_key_down(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>, key: &str, shift: bool, composing: bool) {
        if key == "Enter" || key == " " {
            self.on_activate_key(host, target, key == "Enter", shift, composing);
        } else if key == "Escape" {
            self.on_escape(host, target);
        } else if key == "Tab" {
            self.on_tab(host, target, shift);
        } else {
            self.on_other_key(host, target);
        }
    }

    /// `onKeyDown` for `Enter`/` `: returns true when the event was consumed.
    pub fn on_activate_key(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>, enter: bool, shift: bool, composing: bool) -> bool {
        let Some(target) = target else { return false };
        let Some(pill) = closest_pill(host, target) else { return false };
        if self.activate_skill_pill(host, pill) || self.activate_attachment_pill(host, pill) {
            return true;
        }
        if host.closest(pill, ".ProseMirror").is_none() && self.pin_composer_action_pill(host, pill) {
            host.prevent_default();
            return true;
        }
        if enter && !shift && !composing {
            if let Some(editor) = host.closest(target, ".ProseMirror") {
                if let Some(selected_link) = host.query_selector(editor, ".link-pill.ProseMirror-selectednode") {
                    let attrs = link_attrs_from_fields(
                        host.attribute(selected_link, "data-link-href").as_deref(),
                        host.attribute(selected_link, "data-link-label").as_deref(),
                        host.attribute(selected_link, "data-link-kind").as_deref(),
                        host.attribute(selected_link, "data-link-custom-label").as_deref(),
                    );
                    if attrs.is_some() {
                        host.prevent_default();
                        host.stop_immediate_propagation();
                        self.start_link_edit(host, selected_link);
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `onKeyDown` Escape handling: returns whether the event was consumed.
    pub fn on_escape(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>) -> bool {
        {
            let state = self.state.borrow();
            if state.link_editing {
                if let (Some(bubble), Some(target)) = (state.bubble, target) {
                    if host.contains(bubble, target) {
                        return false;
                    }
                }
            }
        }
        if let Some(selected) = self.active_selected_media_pill(host) {
            let owner = host.active_pill().and_then(|active| active.owner_id);
            let selected_target = SelectionTarget { pill: selected, owner_id: owner, ..Default::default() };
            if consume_selected_media_escape(Some(&selected_target), |editor| host.dismiss_node_selection(editor)) {
                host.prevent_default();
                host.stop_immediate_propagation();
                self.hide(host, true);
                return true;
            }
        }
        if self.bubble_positioned(host) {
            let (anchor, bubble) = (self.state.borrow().anchor, self.state.borrow().bubble);
            if let (Some(anchor), Some(bubble), Some(target)) = (anchor, bubble, target) {
                if host.contains(bubble, target) {
                    host.focus(anchor);
                }
            }
            self.hide(host, false);
            host.prevent_default();
            host.stop_immediate_propagation();
            return true;
        }
        false
    }

    /// `onKeyDown` Tab handling: returns true when the event was consumed.
    pub fn on_tab(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>, shift: bool) -> bool {
        let bubble = self.state.borrow().bubble;
        if let (Some(bubble), Some(target)) = (bubble, target) {
            if host.has_class(bubble, POSITIONED_CLASS) && host.contains(bubble, target) {
                let buttons = host.query_all(bubble, "input, button:not(:disabled)");
                let first = buttons.first().copied();
                let last = buttons.last().copied();
                if (!shift && Some(target) == last) || (shift && Some(target) == first) {
                    host.prevent_default();
                    if let Some(anchor) = self.state.borrow().anchor {
                        host.focus(anchor);
                    }
                    self.hide(host, false);
                }
                return true;
            }
        }
        if shift {
            return false;
        }
        let pill = target.and_then(|target| closest_pill(host, target));
        if pill.is_some() && pill == self.state.borrow().anchor && self.bubble_positioned(host) {
            let bubble = self.state.borrow().bubble;
            if let Some(bubble) = bubble {
                if let Some(first_button) = host.query_selector(bubble, "button") {
                    host.prevent_default();
                    host.focus(first_button);
                }
            }
        }
        false
    }

    /// The tail of `onKeyDown`: any other key hides unless the event or focus
    /// stays inside the bubble.
    pub fn on_other_key(&self, host: &mut dyn MentionTooltipDom, target: Option<u64>) {
        let bubble = self.state.borrow().bubble;
        if let (Some(bubble), Some(target)) = (bubble, target) {
            if host.contains(bubble, target) {
                return;
            }
        }
        if let (Some(bubble), Some(focused)) = (bubble, host.focused_node()) {
            if host.contains(bubble, focused) {
                return;
            }
        }
        self.hide(host, false);
    }

    // -- observers ----------------------------------------------------------

    /// `reanchorDetachedMediaPill`: when the anchored media pill was detached,
    /// rebind to the replacement under the pointer with the same identity.
    pub fn reanchor_detached_media_pill(&self, host: &mut dyn MentionTooltipDom) -> bool {
        let Some(previous) = self.state.borrow().anchor else { return false };
        let (x, y) = host.pointer().last_pointer_position();
        if !host.has_class(previous, "attachment-pill")
            || !matches!(host.attribute(previous, "data-attachment-kind").as_deref(), Some("image") | Some("video"))
            || x < 0.0
            || y < 0.0
        {
            return false;
        }
        let Some(element) = host.element_from_point(x, y) else { return false };
        let Some(replacement) = closest_pill(host, element) else { return false };
        let Some(identity) = self.state.borrow().anchor_identity.clone() else { return false };
        let replacement_target = host.pill_target(replacement);
        if pill_identity(&replacement_target) != Some(identity) {
            return false;
        }
        host.remove_attribute(previous, "aria-describedby");
        self.state.borrow_mut().anchor = Some(replacement);
        self.state.borrow_mut().hover_pill = Some(replacement);
        if self.state.borrow().bubble.is_some() {
            host.set_attribute(replacement, "aria-describedby", TOOLTIP_ID);
        }
        let content = self.build_content(host, replacement);
        self.set_bubble_content(host, content);
        if let Some(bubble) = self.state.borrow().bubble {
            host.toggle_class(bubble, MEDIA_CLASS, true);
        }
        self.position(host, replacement);
        true
    }

    fn set_bubble_content(&self, host: &mut dyn MentionTooltipDom, content: MentionTooltipNode) {
        let (bubble, caret) = (self.state.borrow().bubble, self.state.borrow().caret);
        let (Some(bubble), Some(caret)) = (bubble, caret) else { return };
        let node = host.create_node(&content);
        host.replace_children(bubble, vec![node, caret]);
    }

    /// The mutation observer's body: hide when the anchor detached and no
    /// media replacement was found under the pointer.
    pub fn on_mutation(&self, host: &mut dyn MentionTooltipDom) {
        let anchor = self.state.borrow().anchor;
        let Some(anchor) = anchor else { return };
        if host.connected(anchor) {
            return;
        }
        if !self.reanchor_detached_media_pill(host) {
            self.hide(host, false);
        }
    }

    /// `watchAttachmentEntries`: rebuild on structural changes, otherwise push
    /// the upload state into the live media control.
    pub fn on_attachment_entries_changed(&self, host: &mut dyn MentionTooltipDom) {
        let (has_media_ctl, anchor) = (self.state.borrow().media_ctl.is_some(), self.state.borrow().anchor);
        if !has_media_ctl || anchor.is_none() || !self.bubble_positioned(host) {
            return;
        }
        let anchor = anchor.expect("anchor");
        if !host.has_class(anchor, "attachment-pill") || host.closest(anchor, ".ProseMirror").is_none() {
            return;
        }
        let att = attachment_target(host, anchor);
        let info = host.resolve_attachment(&att.att_id);
        let shown = self.state.borrow().shown_media_info.clone().flatten();
        if attachment_tooltip_structural_change(info.as_ref(), shown.as_ref()) {
            let content = self.build_content(host, anchor);
            self.set_bubble_content(host, content);
            self.position(host, anchor);
            return;
        }
        if let Some(state_value) = media_upload_state_for(info.as_ref()) {
            {
                let mut state = self.state.borrow_mut();
                state.shown_media_info = Some(info);
                if let Some(ctl) = state.media_ctl.as_mut() {
                    ctl.placeholder = match state_value.kind() {
                        "uploading" => MediaPlaceholder::Uploading,
                        "failed" => MediaPlaceholder::Unavailable,
                        _ => MediaPlaceholder::Icon,
                    };
                }
            }
            // `mediaPopoverCtl.setUploadState(state)` on the live popover.
            let live_popover = self.state.borrow_mut().live_popover.take();
            if let Some(mut popover) = live_popover {
                popover.set_upload_state(state_value, &mut MediaPopoverOptions::default());
                self.state.borrow_mut().live_popover = Some(popover);
            }
        }
    }

    // -- event dispatch / lifecycle ----------------------------------------

    pub fn handle_event(&self, host: &mut dyn MentionTooltipDom, event: MentionTooltipEvent) {
        match event {
            MentionTooltipEvent::PointerMove { target, synthetic } => self.on_pointer_move(host, target, synthetic),
            MentionTooltipEvent::MouseOut { target, related } => self.on_mouse_out(host, target, related),
            MentionTooltipEvent::FocusIn { target, focus_visible } => self.on_focus_in(host, target, focus_visible),
            MentionTooltipEvent::FocusOut { target, related } => self.on_focus_out(host, target, related),
            MentionTooltipEvent::KeyDown { target, key, shift, composing } => {
                self.on_key_down(host, target, &key, shift, composing);
            }
            MentionTooltipEvent::PointerDown { target } => self.on_pointer_down(host, target),
            MentionTooltipEvent::ClickCapture { target } => self.on_click_capture(host, target),
            MentionTooltipEvent::Resize => self.on_resize(host),
            MentionTooltipEvent::WindowBlur | MentionTooltipEvent::DocumentPointerLeave => self.on_pointer_leave(host),
            MentionTooltipEvent::Mutation => self.on_mutation(host),
        }
    }

    /// The teardown part of the stop function: disconnect the resize observer,
    /// hide, and remove the bubble.
    pub fn teardown(&self, host: &mut dyn MentionTooltipDom) {
        host.disconnect_resize();
        self.hide(host, true);
        let bubble = self.state.borrow().bubble;
        if let Some(bubble) = bubble {
            host.remove_node(bubble);
        }
        self.state.borrow_mut().bubble = None;
        self.state.borrow_mut().caret = None;
    }
}

/// `startMentionTooltip(host)`: register the listeners and watchers and return
/// the stop function.
pub fn start_mention_tooltip(host: &mut dyn MentionTooltipDom) -> Box<dyn FnMut(&mut dyn MentionTooltipDom)> {
    let controller = MentionTooltipController::new();
    host.ensure_pointer_tracking();
    for kind in MentionTooltipListener::ALL {
        let controller = controller.clone();
        host.add_listener(
            kind,
            Box::new(move |host, event| controller.handle_event(host, event)),
        );
    }
    let entries = controller.clone();
    host.watch_attachment_entries(Box::new(move |host| entries.on_attachment_entries_changed(host)));
    let selections = controller.clone();
    host.watch_composer_selections(Box::new(move |host| selections.sync_selected_media_popover(host)));
    let teardown = controller.clone();
    Box::new(move |host: &mut dyn MentionTooltipDom| {
        host.unwatch_attachment_entries();
        host.unwatch_composer_selections();
        teardown.teardown(host);
        host.remove_listeners();
    })
}

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

fn closest_pill(host: &mut dyn MentionTooltipDom, target: u64) -> Option<u64> {
    host.closest(target, ".mention-pill, .attachment-pill, .quote-pill")
}

fn mark_missing(host: &mut dyn MentionTooltipDom, target: &str, missing: bool) {
    for pill in host.query_all(0, ".mention-pill") {
        let action_for = host
            .attribute(pill, "data-mention-action-path")
            .or_else(|| host.attribute(pill, "data-mention-path"))
            .unwrap_or_default();
        if action_for == target {
            host.toggle_class(pill, "mention-missing", missing);
        }
    }
}

fn mark_attachment_missing(host: &mut dyn MentionTooltipDom, att_id: &str, missing: bool) {
    for pill in host.query_all(0, ".ProseMirror .attachment-pill") {
        if host.attribute(pill, "data-attachment-id").as_deref() == Some(att_id) {
            host.toggle_class(pill, "attachment-missing", missing);
        }
    }
}

fn mention_target(host: &mut dyn MentionTooltipDom, pill: u64) -> TooltipMention {
    let name_child_text = host
        .query_selector(pill, ".mention-pill-name")
        .and_then(|child| host.attribute(child, "textContent"));
    pill_mention(
        host.attribute(pill, "data-mention-kind").as_deref(),
        host.has_class(pill, "mention-skill"),
        host.has_class(pill, "mention-folder"),
        host.attribute(pill, "data-mention-name").as_deref(),
        name_child_text.as_deref(),
        host.attribute(pill, "data-mention-path").as_deref(),
    )
}

fn attachment_target(host: &mut dyn MentionTooltipDom, pill: u64) -> TooltipAttachmentPill {
    let name_child_text = host
        .query_selector(pill, ".attachment-pill-name")
        .and_then(|child| host.attribute(child, "textContent"));
    pill_attachment(
        host.attribute(pill, "data-attachment-id").as_deref(),
        host.attribute(pill, "data-attachment-kind").as_deref(),
        host.attribute(pill, "data-attachment-name").as_deref(),
        name_child_text.as_deref(),
        host.attribute(pill, "data-attachment-size").as_deref(),
    )
}

fn js_number_text(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn attachment_info(name: &str) -> AttachmentTooltipInfo {
        AttachmentTooltipInfo {
            name: name.to_string(),
            path: None,
            size: None,
            error: None,
            uploading: None,
            upload_progress: None,
            file_id: None,
            session_id: None,
            preview_url: None,
        }
    }

    fn anchor_rect() -> TooltipHoverRect {
        TooltipHoverRect { left: 100.0, right: 140.0, top: 100.0, bottom: 120.0 }
    }

    #[core::prelude::v1::test]
    fn splits_paths_and_marks_the_basename() {
        assert_eq!(split_path_parts("a/b\\c"), vec!["a", "/", "b", "\\", "c"]);
        assert_eq!(split_path_parts("/"), vec!["", "/", ""]);
        assert_eq!(split_path_parts(""), vec![""]);
        let text = build_path_text("/src/lib.rs");
        assert_eq!(text.class_name, "mention-tip-path-text");
        let base = text.children.iter().find(|child| child.class_name == "mention-tip-base").unwrap();
        assert_eq!(base.text.as_deref(), Some("lib.rs"));
        assert_eq!(text.children.iter().filter(|child| child.tag == ViewTag::Wbr).count(), 2);
        let trailing = build_path_text("src/");
        let base = trailing.children.iter().find(|child| child.class_name == "mention-tip-base").unwrap();
        assert_eq!(base.text.as_deref(), Some("src"));
        assert!(build_path_text("").children.is_empty());
    }

    #[core::prelude::v1::test]
    fn counts_pasted_text_char_units() {
        assert_eq!(pasted_text_char_count("abc"), 3);
        assert_eq!(pasted_text_char_count("😀"), 1);
        assert_eq!(pasted_text_char_count("a😀b"), 3);
        assert_eq!(pasted_text_char_count(""), 0);
    }

    #[core::prelude::v1::test]
    fn builds_copy_buttons_and_mention_paths() {
        let button = build_copy_button("/a", &CopyButtonOptions::default());
        assert_eq!(button.element.tag, ViewTag::Button);
        assert_eq!(button.element.attributes.get("type").map(String::as_str), Some("button"));
        assert!(button.element.inner_html.as_deref().unwrap().contains("kw-icon"));
        let labelled = build_copy_button("x", &CopyButtonOptions { label: Some("Copy it".into()), feedback_ms: None });
        assert_eq!(labelled.element.attributes.get("aria-label").map(String::as_str), Some("Copy it"));
        let mut feedback = build_copy_button("x", &CopyButtonOptions::default());
        let icon = feedback.icon.clone();
        assert_eq!(feedback.on_copied(1000.4), 1000);
        assert_eq!(feedback.feedback_timer, Some(1000));
        assert_ne!(feedback.element.inner_html.as_deref(), Some(icon.as_str()));
        feedback.on_feedback_timeout();
        assert_eq!(feedback.feedback_timer, None);
        assert_eq!(feedback.element.inner_html, Some(icon));
        let tip = build_mention_path_tooltip("/src/lib.rs", &CopyButtonOptions::default());
        assert_eq!(tip.class_name, "mention-tip-path");
        assert_eq!(tip.children.len(), 2);
    }

    #[core::prelude::v1::test]
    fn builds_attachment_tooltip_with_path_size_and_error() {
        let mut info = attachment_info("photo.png");
        info.path = Some("/tmp/photo.png".into());
        let tip = build_attachment_tooltip(&info, &CopyButtonOptions::default(), None);
        assert_eq!(tip.class_name, "mention-tip-path");
        assert_eq!(tip.children.len(), 3);
        let mut sized = attachment_info("a.bin");
        sized.size = Some(2048.0);
        let tip = build_attachment_tooltip(&sized, &CopyButtonOptions::default(), None);
        assert_eq!(tip.children[1].children[1].text.as_deref(), Some(" · 2 KB"));
        let mut failed = attachment_info("a.bin");
        failed.error = Some("boom".into());
        let wrapped = build_attachment_tooltip(&failed, &CopyButtonOptions::default(), Some("Failed!"));
        assert_eq!(wrapped.children[1].class_name, "mention-tip-att-error");
        assert_eq!(wrapped.children[1].text.as_deref(), Some("Failed!"));
        let unwrapped = build_attachment_tooltip(&failed, &CopyButtonOptions::default(), None);
        assert_eq!(unwrapped.children[1].text.as_deref(), Some("boom"));
    }

    #[core::prelude::v1::test]
    fn media_popover_renders_state_and_actions() {
        let info = MediaPopoverInfo {
            kind: "image".into(),
            name: "a.png".into(),
            size: Some(10.0),
            error: Some("bad".into()),
            copy_value: Some("/a.png".into()),
        };
        let popover = build_attachment_media_popover(&info, MediaPopoverOptions::default());
        assert_eq!(find_by_class(&popover.root, "mention-tip-media-error").unwrap().text.as_deref(), Some("bad"));
        assert_eq!(popover.placeholder, MediaPlaceholder::Icon);
        assert_eq!(popover.placeholder_hint, None);
        let actions = find_by_class(&popover.root, "mention-tip-media-actions").unwrap();
        assert_eq!(actions.children.len(), 1);
        assert_eq!(
            actions.children[0].attributes.get("aria-label").map(String::as_str),
            Some(fallback_copy_path().as_str())
        );

        let opts = MediaPopoverOptions {
            upload_state: Some(MediaUploadState::Uploading { progress: Some(0.5) }),
            upload_state_label: Some(Box::new(|kind| format!("[{kind}]"))),
            on_fullscreen: Some(Box::new(|| {})),
            ..Default::default()
        };
        let popover = build_attachment_media_popover(&MediaPopoverInfo { copy_value: None, ..Default::default() }, opts);
        assert_eq!(popover.upload_state_text.as_deref(), Some("[uploading] 50%"));
        let state = find_state_node(&popover.root).unwrap();
        assert_eq!(state.class_name, "mention-tip-media-state");
        assert!(find_by_class(state, "mention-tip-media-ring").is_some());
        let actions = find_by_class(&popover.root, "mention-tip-media-actions").unwrap();
        assert_eq!(actions.children.len(), 1);
        assert_eq!(
            actions.children[0].children[0].text.as_deref(),
            Some(fallback_view_fullscreen().as_str())
        );

        let (rendered, text) =
            render_upload_state(&MediaUploadState::Uploading { progress: None }, &mut MediaPopoverOptions::default());
        assert_eq!(text, "uploading");
        assert_eq!(rendered.children[0].class_name, "mention-tip-media-spin");
        let (rendered, text) = render_upload_state(&MediaUploadState::Failed, &mut MediaPopoverOptions::default());
        assert!(rendered.failed);
        assert_eq!(text, "failed");
        let (rendered, text) = render_upload_state(&MediaUploadState::Uploaded, &mut MediaPopoverOptions::default());
        assert!(!rendered.failed);
        assert_eq!(text, "uploaded");
        assert_eq!(rendered.children.len(), 1);
    }

    #[core::prelude::v1::test]
    fn popover_placeholders_and_previews_swap_the_preview() {
        let mut popover =
            build_attachment_media_popover(&MediaPopoverInfo { kind: "video".into(), ..Default::default() }, MediaPopoverOptions::default());
        let mut state_label: MediaOptionStringCallback = Box::new(|state: &str| Some(format!("state:{state}")));
        popover.set_placeholder(MediaPlaceholder::Loading, Some(&mut state_label));
        assert_eq!(popover.placeholder, MediaPlaceholder::Loading);
        assert_eq!(popover.placeholder_hint.as_deref(), Some("state:loading"));
        assert!(find_by_class(popover.preview().unwrap(), "mention-tip-media-hint").is_some());
        popover.set_placeholder(MediaPlaceholder::Icon, None);
        assert_eq!(popover.placeholder_hint, None);
        popover.set_preview("blob:v");
        let video = find_by_class(popover.preview().unwrap(), "mention-tip-media-el").unwrap();
        assert_eq!(video.tag, ViewTag::Video);
        assert_eq!(video.attributes.get("controlslist").map(String::as_str), Some("nofullscreen nodownload noremoteplayback"));
        assert_eq!(video.attributes.get("preload").map(String::as_str), Some("metadata"));
        assert_eq!(video.attributes.get("controls").map(String::as_str), Some(""));
        popover.kind = "image".to_string();
        popover.set_preview("blob:i");
        let image = find_by_class(popover.preview().unwrap(), "mention-tip-media-el").unwrap();
        assert_eq!(image.tag, ViewTag::Img);
        assert_eq!(image.attributes.get("src").map(String::as_str), Some("blob:i"));
        assert_eq!(image.attributes.get("alt").map(String::as_str), Some(""));
    }

    #[core::prelude::v1::test]
    fn maps_media_upload_state_for() {
        assert_eq!(media_upload_state_for(None), None);
        let mut info = attachment_info("a");
        assert_eq!(media_upload_state_for(Some(&info)), Some(MediaUploadState::Uploaded));
        info.uploading = Some(true);
        info.upload_progress = Some(0.25);
        assert_eq!(media_upload_state_for(Some(&info)), Some(MediaUploadState::Uploading { progress: Some(0.25) }));
        info.error = Some("x".into());
        assert_eq!(media_upload_state_for(Some(&info)), Some(MediaUploadState::Failed));
    }

    #[core::prelude::v1::test]
    fn builds_quote_and_comment_blocks() {
        let card = build_quote_tooltip(
            "hello",
            &QuoteTooltipOptions {
                source: Some("  chat  ".into()),
                comment: Some("note".into()),
                quote_label: Some("Quote".into()),
                comment_label: Some("Comment".into()),
                copy_label: Some("Copy".into()),
                copy_comment_label: None,
            },
        );
        assert_eq!(card.class_name, "mention-tip-quote-card");
        assert_eq!(card.children[0].class_name, "mention-tip-quote-source");
        assert_eq!(card.children[1].class_name, "mention-tip-quote-block");
        let quote_head = &card.children[1].children[0];
        assert_eq!(quote_head.children[0].class_name, "mention-tip-quote-block-label");
        assert_eq!(quote_head.children[1].class_name, "mention-tip-copy");
        let comment = &card.children[2];
        assert_eq!(comment.class_name, "mention-tip-quote-block");
        assert_eq!(comment.children[0].children[0].text.as_deref(), Some("Comment"));
        assert_eq!(comment.children[1].text.as_deref(), Some("note"));
        let blank = build_quote_tooltip(
            "x",
            &QuoteTooltipOptions { source: Some("   ".into()), comment: Some("  ".into()), ..Default::default() },
        );
        assert_eq!(blank.children.len(), 1);
    }

    #[core::prelude::v1::test]
    fn builds_pasted_text_and_skill_cards() {
        let card = build_pasted_text_tooltip(
            "line one\nline two",
            PastedTextTooltipOptions { meta: Some("2 lines".into()), view_label: Some("View".into()), on_view: Some(Box::new(|| {})) },
        );
        assert_eq!(card.children[0].class_name, "mention-tip-name");
        assert_eq!(card.children[1].text.as_deref(), Some("2 lines"));
        assert_eq!(card.children[2].children[0].class_name, "mention-tip-media-open");
        assert_eq!(card.children[2].children[0].children[0].text.as_deref(), Some("View"));
        let no_actions = build_pasted_text_tooltip("x", PastedTextTooltipOptions::default());
        assert_eq!(no_actions.children.len(), 1);
        let empty_meta = build_pasted_text_tooltip("x", PastedTextTooltipOptions { meta: Some(String::new()), ..Default::default() });
        assert_eq!(empty_meta.children.len(), 1);

        let skill = MentionTooltipSkillInfo { name: "pdf".into(), description: "Reads PDFs".into(), path: Some("/skills/pdf.md".into()) };
        let card = build_mention_skill_tooltip(
            &skill,
            SkillTooltipOptions { open_label: Some("Open".into()), on_open: Some(Box::new(|_: &str| {})) },
        );
        assert_eq!(card.class_name, "mention-tip-skill");
        assert_eq!(card.children[0].children[1].class_name, "mention-tip-open");
        assert_eq!(card.children[0].children[1].attributes.get("aria-label").map(String::as_str), Some("Open"));
        assert_eq!(card.children[1].class_name, "mention-tip-desc");
        let no_open = build_mention_skill_tooltip(&skill, SkillTooltipOptions::default());
        assert_eq!(no_open.children[0].children.len(), 1);
        let no_desc = build_mention_skill_tooltip(&MentionTooltipSkillInfo { name: "x".into(), ..Default::default() }, SkillTooltipOptions::default());
        assert_eq!(no_desc.children.len(), 1);
        let action = build_tip_action("Go", "<svg/>");
        assert_eq!(action.tag, ViewTag::Button);
        assert_eq!(action.children[0].text.as_deref(), Some("Go"));
    }

    #[core::prelude::v1::test]
    fn parses_link_attrs_from_dataset() {
        let attrs = link_attrs_from_fields(Some("https://a.com/x"), Some("label"), Some("web"), Some("true")).unwrap();
        assert_eq!(attrs.href, "https://a.com/x");
        assert_eq!(attrs.custom_label, Some(true));
        assert!(link_attrs_from_fields(Some("nope"), Some("l"), Some("web"), None).is_none());
        assert!(link_attrs_from_fields(Some("https://a.com"), None, Some("web"), None).is_none());
        assert!(link_attrs_from_fields(Some("https://a.com"), Some(""), Some("web"), None).is_none());
        assert!(link_attrs_from_fields(Some("https://a.com"), Some("l"), Some("bad"), None).is_none());
        assert!(link_attrs_from_fields(Some("https://a.com"), Some("l"), None, None).is_none());
        let long = "x".repeat(MAX_LINK_LABEL_LENGTH + 1);
        assert!(link_attrs_from_fields(Some("https://a.com"), Some(&long), Some("web"), None).is_none());
        assert_eq!(link_attrs_from_fields(Some("https://a.com"), Some("l"), Some("web"), None).unwrap().custom_label, None);
    }

    #[core::prelude::v1::test]
    fn parses_pills_with_fallbacks() {
        let mention = pill_mention(Some("folder"), false, true, None, Some("src"), Some("/p"));
        assert_eq!(mention.kind, "folder");
        assert_eq!(mention.name, "src");
        assert_eq!(mention.path, "/p");
        let fallback = pill_mention(None, true, false, Some("named"), None, None);
        assert_eq!(fallback.kind, "skill");
        assert_eq!(fallback.name, "named");
        assert_eq!(fallback.path, "");
        let file = pill_mention(None, false, false, None, None, None);
        assert_eq!(file.kind, "file");
        assert_eq!(file.name, "");

        let att = pill_attachment(Some("a1"), Some("video"), None, Some("clip"), Some("1024"));
        assert_eq!(att.att_id, "a1");
        assert_eq!(att.kind, "video");
        assert_eq!(att.name, "clip");
        assert_eq!(att.size, Some(1024.0));
        let att = pill_attachment(None, None, Some("file.bin"), None, None);
        assert_eq!(att.att_id, "");
        assert_eq!(att.kind, "file");
        assert_eq!(att.size, None);
    }

    #[core::prelude::v1::test]
    fn identities_follow_owner_or_message_coordinates() {
        let target = SelectionTarget {
            att_id: Some("a1".into()),
            owner_id: Some(7),
            is_attachment: true,
            attachment_kind: Some("image".into()),
            attachment_name: Some("p.png".into()),
            ..Default::default()
        };
        assert_eq!(pill_identity(&target).as_deref(), Some("[\"composer:7\", \"a1\", \"image\", \"p.png\"]"));
        let message = SelectionTarget {
            turn_id: Some("t1".into()),
            attachment_file_id: Some("f1".into()),
            attachment_session_id: Some("s1".into()),
            is_attachment: true,
            ..Default::default()
        };
        assert_eq!(pill_identity(&message).as_deref(), Some("[\"message:t1:s1:f1\", \"\", \"\", \"\"]"));
        assert_eq!(pill_identity(&SelectionTarget { is_attachment: true, ..Default::default() }), None);
        assert_eq!(pill_identity(&SelectionTarget::default()), None);
        assert_eq!(pill_identity(&SelectionTarget { is_attachment: false, owner_id: Some(1), ..Default::default() }), None);
        let mut quoted = target.clone();
        quoted.att_id = Some("a\"b".into());
        assert_eq!(pill_identity(&quoted).as_deref(), Some("[\"composer:7\", \"a\\\"b\", \"image\", \"p.png\"]"));
        assert!(!consume_selected_media_escape(None, |_| true));
        let mut dismissed = Vec::new();
        assert!(consume_selected_media_escape(Some(&target), |editor| {
            dismissed.push(editor);
            true
        }));
        assert_eq!(dismissed, vec![7]);
    }

    #[core::prelude::v1::test]
    fn degrades_and_restores_skill_pills() {
        assert_eq!(
            degrade_skill_pill_attributes(None, Some(0), Some("button"), Some("/x")),
            SkillPillAttributes { tab_index: Some(-1), role: None, mention_href: Some("/x".into()), remove_href: true }
        );
        assert_eq!(
            degrade_skill_pill_attributes(Some(false), Some(3), Some("button"), Some("/x")),
            SkillPillAttributes { tab_index: Some(3), role: Some("button".into()), mention_href: None, remove_href: false }
        );
        assert_eq!(degrade_skill_pill_attributes(Some(true), None, None, None).tab_index, Some(-1));
        assert!(!degrade_skill_pill_attributes(Some(true), None, None, None).remove_href);
        assert_eq!(restore_skill_pill_attributes(true, false, Some("h")), Some((0, "button", Some("h".to_string()))));
        assert_eq!(restore_skill_pill_attributes(true, true, None), None);
        assert_eq!(restore_skill_pill_attributes(false, false, None), None);
    }

    #[core::prelude::v1::test]
    fn places_the_tooltip_above_below_and_clamped() {
        let anchor = anchor_rect();
        let above = compute_tooltip_placement(&anchor, 80.0, 20.0, 800.0, 600.0, 6.0, 12.0);
        assert_eq!(above.side, TooltipSide::Top);
        assert_eq!(above.top, 74.0);
        assert_eq!(above.left, 80.0);
        assert_eq!(above.caret_x, 40.0);
        let low = TooltipHoverRect { left: 100.0, right: 140.0, top: 10.0, bottom: 30.0 };
        let below = compute_tooltip_placement(&low, 80.0, 40.0, 800.0, 600.0, 6.0, 12.0);
        assert_eq!(below.side, TooltipSide::Bottom);
        assert_eq!(below.top, 36.0);
        let edge = TooltipHoverRect { left: 0.0, right: 10.0, top: 300.0, bottom: 320.0 };
        let clamped = compute_tooltip_placement(&edge, 400.0, 20.0, 300.0, 600.0, 6.0, 12.0);
        assert_eq!(clamped.left, 12.0);
        assert_eq!(clamped.caret_x, 10.0);
        let tiny = TooltipHoverRect { left: 0.0, right: 10.0, top: 0.0, bottom: 10.0 };
        let squeezed = compute_tooltip_placement(&tiny, 10.0, 10.0, 20.0, 20.0, 6.0, 12.0);
        assert_eq!(squeezed.top, 12.0);
        assert_eq!(squeezed.left, 12.0);
        assert_eq!(squeezed.caret_x, 0.0);
    }

    #[core::prelude::v1::test]
    fn hover_region_requires_positioned_connected_anchor() {
        let anchor = TooltipHoverRect { left: 0.0, right: 10.0, top: 0.0, bottom: 10.0 };
        let bubble = TooltipHoverRect { left: 20.0, right: 30.0, top: 20.0, bottom: 30.0 };
        assert!(pointer_within_hover_region((5.0, 5.0), Some(&anchor), Some(&bubble), true, true, 4.0, 6.0));
        assert!(!pointer_within_hover_region((5.0, 5.0), Some(&anchor), Some(&bubble), false, true, 4.0, 6.0));
        assert!(!pointer_within_hover_region((-1.0, 5.0), Some(&anchor), Some(&bubble), true, true, 4.0, 6.0));
        assert!(!pointer_within_hover_region((5.0, 5.0), None, Some(&bubble), true, true, 4.0, 6.0));
        assert!(!pointer_within_hover_region((5.0, 5.0), Some(&anchor), Some(&bubble), true, false, 4.0, 6.0));
    }

    #[core::prelude::v1::test]
    fn probe_cache_evicts_expired_and_over_cap() {
        let mut cache = ProbeCache::new();
        assert!(!cache.fresh("a", 0.0));
        cache.remember("a", 0.0);
        assert!(cache.fresh("a", 1000.0));
        assert!(!cache.fresh("a", 30_000.0));
        cache.remember("a", 30_000.0);
        assert_eq!(cache.len(), 1);
        for index in 0..PROBE_CACHE_MAX + 10 {
            cache.remember(&format!("k{index}"), 30_000.0);
        }
        assert_eq!(cache.len(), PROBE_CACHE_MAX);
        assert_eq!(cache.keys().next(), Some("k10"));
        cache.remember("k10", 30_000.0);
        assert_eq!(cache.keys().last(), Some("k10"));
        assert!(!cache.is_empty());
    }

    #[core::prelude::v1::test]
    fn compares_attachment_tooltip_structure() {
        let base = attachment_info("a");
        assert!(!attachment_tooltip_structural_change(Some(&base), Some(&base)));
        assert!(attachment_tooltip_structural_change(None, Some(&base)));
        let mut errored = base.clone();
        errored.error = Some("x".into());
        assert!(attachment_tooltip_structural_change(Some(&errored), Some(&base)));
        let mut previewed = base.clone();
        previewed.preview_url = Some("blob:1".into());
        assert!(attachment_tooltip_structural_change(Some(&previewed), Some(&base)));
        let mut upload = base.clone();
        upload.uploading = Some(true);
        assert!(!attachment_tooltip_structural_change(Some(&upload), Some(&base)));
    }

    #[core::prelude::v1::test]
    fn views_classify_media_actions_and_cards() {
        let media = finish_view(MentionTooltipNode::div("mention-tip-media").child(MentionTooltipNode::div("mention-tip-media-preview")));
        assert!(media.media);
        assert!(!media.actions);
        assert_eq!(media.role, "tooltip");
        assert_eq!(media.caret.unwrap().class_name, "mention-tip-caret");
        let pasted =
            finish_view(MentionTooltipNode::div("mention-tip-pasted-text").child(MentionTooltipNode::div("mention-tip-media-actions")));
        assert!(pasted.actions);
        assert!(!pasted.media);
        let card = finish_view(MentionTooltipNode::div("link-card-mount"));
        assert!(card.card);
        assert_eq!(card.role, "dialog");
        let plain = finish_view(MentionTooltipNode::div("mention-tip-path"));
        assert!(!plain.card && !plain.media && !plain.actions);
        assert!(find_by_class(&plain.content.unwrap(), "missing").is_none());
    }

    #[core::prelude::v1::test]
    fn rounds_like_math_round() {
        assert_eq!(js_math_round(0.5), 1.0);
        assert_eq!(js_math_round(1.49), 1.0);
        assert_eq!(js_math_round(-0.5), 0.0);
        assert_eq!(js_math_round(-1.5), -1.0);
        assert_eq!(js_math_round(49.5), 50.0);
        assert_eq!(js_math_round(f64::NAN).is_nan(), true);
        assert_eq!(toFixed(1.25, 1), "1.3");
        assert_eq!(toFixed(0.04, 1), "0.0");
        assert_eq!(toFixed(40.84, 1), "40.8");
    }

    #[core::prelude::v1::test]
    fn click_copy_button_uses_the_live_feedback_duration() {
        let mut host = TestHost::default();
        host.tokens.insert("--duration-flash".into(), 700.0);
        let controller = MentionTooltipController::new();
        let mut button = build_copy_button("/a", &CopyButtonOptions::default());
        let icon = button.icon.clone();
        let timer = controller.click_copy_button(&mut host, &mut button, "/a");
        assert_eq!(timer, Some(700));
        assert_eq!(button.feedback_timer, Some(700));
        assert_ne!(button.element.inner_html.as_deref(), Some(icon.as_str()));
        // The token is cached after the first read.
        host.tokens.insert("--duration-flash".into(), 10.0);
        assert_eq!(controller.copy_feedback_ms(&mut host), 700.0);
        button.on_feedback_timeout();
        assert_eq!(button.element.inner_html, Some(icon));
    }

    #[core::prelude::v1::test]
    fn fallback_labels_come_from_the_default_i18n() {
        let en = create_default_kimi_i18n(Some("en"));
        assert_eq!(en.t("mention.copyPath", None), "Copy path");
        assert_eq!(en.t("mention.viewFullscreen", None), "View fullscreen");
        assert_eq!(en.t("mention.openSkill", None), "Open skill file");
        assert_eq!(en.t("composer.viewPastedText", None), "View text");
        // The shared fallback instance is the same default i18n.
        let default = create_default_kimi_i18n(None);
        assert_eq!(fallback_copy_path(), default.t("mention.copyPath", None));
        assert_eq!(fallback_view_fullscreen(), default.t("mention.viewFullscreen", None));
        assert_eq!(fallback_open_skill(), default.t("mention.openSkill", None));
        assert_eq!(fallback_view_text(), default.t("composer.viewPastedText", None));
    }

    // -----------------------------------------------------------------------
    // In-memory host
    // -----------------------------------------------------------------------

    #[derive(Clone, Default)]
    struct TestNode {
        tag: String,
        class_name: String,
        attrs: BTreeMap<String, String>,
        children: Vec<u64>,
        text: String,
        html: Option<String>,
        tab_index: Option<i64>,
        connected: bool,
    }

    impl TestNode {
        fn class_contains(&self, class_name: &str) -> bool {
            self.class_name.split_whitespace().any(|c| c == class_name)
        }

        fn matches(&self, token: &str) -> bool {
            let token = token.trim().split(':').next().unwrap_or("");
            if let Some(class_name) = token.strip_prefix('.') {
                self.class_contains(class_name)
            } else {
                !token.is_empty() && self.tag == token
            }
        }
    }

    fn matches_selector(node: &TestNode, selector: &str) -> bool {
        selector.split(',').map(str::trim).filter(|part| !part.is_empty()).any(|part| {
            let last = part.split_whitespace().last().unwrap_or("");
            node.matches(last)
        })
    }

    struct TestHost {
        next_id: u64,
        nodes: HashMap<u64, TestNode>,
        parents: HashMap<u64, u64>,
        body: Vec<u64>,
        rects: HashMap<u64, TooltipHoverRect>,
        now: f64,
        timers: Vec<(u64, f64, TooltipCallback)>,
        next_timer: u64,
        cleared: Vec<u64>,
        resized: Vec<(u64, bool)>,
        mutations: usize,
        mutation_disconnects: usize,
        pointer: PointerTracker,
        pointer_tracking: usize,
        tokens: HashMap<String, f64>,
        skills: HashMap<String, MentionTooltipSkillInfo>,
        opened_paths: Vec<String>,
        opened_attachments: Vec<AttachmentOpenTarget>,
        opened_pasted: Vec<(String, Option<u64>)>,
        probe_enabled: bool,
        probe_exists: HashMap<String, bool>,
        probe_scope: String,
        focused: Option<u64>,
        focus_visible: bool,
        focused_editor: Option<u64>,
        selected_media: Vec<u64>,
        dismissed: Vec<u64>,
        link_updates: Vec<(u64, Option<LinkAttrs>)>,
        mounted_cards: Vec<LinkCardMount>,
        resolved_previews: HashMap<String, Option<String>>,
        info_by_att: HashMap<String, AttachmentTooltipInfo>,
        resolver_present: bool,
        skills_loaded: Option<bool>,
        open_path_available: bool,
        open_attachment_available: bool,
        link_card_available: bool,
        point_target: Option<u64>,
        prevent_default_count: usize,
        stop_propagation_count: usize,
        stop_immediate_count: usize,
        listeners: Vec<(MentionTooltipListener, TooltipListenerCallback)>,
        attachment_watchers: Vec<TooltipWatcher>,
        selection_watchers: Vec<TooltipWatcher>,
    }

    impl Default for TestHost {
        fn default() -> Self {
            Self {
                next_id: 0,
                nodes: HashMap::new(),
                parents: HashMap::new(),
                body: Vec::new(),
                rects: HashMap::new(),
                now: 0.0,
                timers: Vec::new(),
                next_timer: 0,
                cleared: Vec::new(),
                resized: Vec::new(),
                mutations: 0,
                mutation_disconnects: 0,
                pointer: PointerTracker::new(),
                pointer_tracking: 0,
                tokens: HashMap::new(),
                skills: HashMap::new(),
                opened_paths: Vec::new(),
                opened_attachments: Vec::new(),
                opened_pasted: Vec::new(),
                probe_enabled: false,
                probe_exists: HashMap::new(),
                probe_scope: "scope".to_string(),
                focused: None,
                focus_visible: true,
                focused_editor: None,
                selected_media: Vec::new(),
                dismissed: Vec::new(),
                link_updates: Vec::new(),
                mounted_cards: Vec::new(),
                resolved_previews: HashMap::new(),
                info_by_att: HashMap::new(),
                resolver_present: false,
                skills_loaded: Some(true),
                open_path_available: false,
                open_attachment_available: false,
                link_card_available: false,
                point_target: None,
                prevent_default_count: 0,
                stop_propagation_count: 0,
                stop_immediate_count: 0,
                listeners: Vec::new(),
                attachment_watchers: Vec::new(),
                selection_watchers: Vec::new(),
            }
        }
    }

    impl TestHost {
        fn add_node(&mut self, tag: &str, class_name: &str) -> u64 {
            self.next_id += 1;
            let id = self.next_id;
            self.nodes.insert(
                id,
                TestNode {
                    tag: tag.to_string(),
                    class_name: class_name.to_string(),
                    connected: true,
                    ..Default::default()
                },
            );
            id
        }

        fn add_pill(&mut self, class_name: &str) -> u64 {
            self.add_node("span", class_name)
        }

        fn add_button(&mut self) -> u64 {
            self.add_node("button", "")
        }

        fn node(&self, id: u64) -> &TestNode {
            self.nodes.get(&id).unwrap()
        }

        fn node_mut(&mut self, id: u64) -> &mut TestNode {
            self.nodes.get_mut(&id).unwrap()
        }

        fn class_of(&self, id: u64) -> &str {
            &self.node(id).class_name
        }

        fn attach(&mut self, child: u64, parent: u64) {
            self.parents.insert(child, parent);
        }

        fn advance_time(&mut self, delta_ms: f64) {
            self.now += delta_ms;
            loop {
                let index = self.timers.iter().position(|(_, due, _)| *due <= self.now);
                let Some(index) = index else { break };
                let (_, _, mut callback) = self.timers.remove(index);
                callback(self);
            }
        }

        fn leave_pill(&mut self) -> u64 {
            let pill = self.add_pill("mention-pill mention-file");
            self.node_mut(pill).attrs.insert("data-mention-kind".into(), "file".into());
            self.node_mut(pill).attrs.insert("data-mention-name".into(), "main.rs".into());
            self.node_mut(pill).attrs.insert("data-mention-path".into(), "/src/main.rs".into());
            self.rects.insert(pill, anchor_rect());
            pill
        }

        fn dispatch(&mut self, kind: MentionTooltipListener, event: MentionTooltipEvent) {
            let mut list = std::mem::take(&mut self.listeners);
            for (registered, callback) in list.iter_mut() {
                if *registered == kind {
                    callback(self, event.clone());
                }
            }
            self.listeners = list;
        }

        fn fire_attachment_entries(&mut self) {
            let mut list = std::mem::take(&mut self.attachment_watchers);
            for watcher in list.iter_mut() {
                watcher(self);
            }
            self.attachment_watchers = list;
        }

        fn fire_composer_selections(&mut self) {
            let mut list = std::mem::take(&mut self.selection_watchers);
            for watcher in list.iter_mut() {
                watcher(self);
            }
            self.selection_watchers = list;
        }
    }

    impl MentionTooltipDom for TestHost {
        fn create_node(&mut self, node: &MentionTooltipNode) -> u64 {
            let tag = match node.tag {
                ViewTag::Div => "div",
                ViewTag::Span => "span",
                ViewTag::Button => "button",
                ViewTag::Wbr => "wbr",
                ViewTag::Img => "img",
                ViewTag::Video => "video",
            };
            let id = self.add_node(tag, &node.class_name);
            {
                let stored = self.node_mut(id);
                stored.attrs = node.attributes.clone();
                stored.text = node.text.clone().unwrap_or_default();
                stored.html = node.inner_html.clone();
                if !node.class_name.is_empty() {
                    stored.attrs.insert("class".into(), node.class_name.clone());
                }
            }
            for child in &node.children {
                let child_id = self.create_node(child);
                self.append(id, child_id);
            }
            id
        }

        fn append(&mut self, parent: u64, child: u64) {
            self.node_mut(parent).children.push(child);
            self.attach(child, parent);
        }

        fn replace_children(&mut self, parent: u64, children: Vec<u64>) {
            self.node_mut(parent).children = children.clone();
            for child in children {
                self.attach(child, parent);
            }
        }

        fn remove_node(&mut self, node: u64) {
            self.nodes.remove(&node);
            self.body.retain(|id| *id != node);
            if let Some(parent) = self.parents.remove(&node) {
                if let Some(parent_node) = self.nodes.get_mut(&parent) {
                    parent_node.children.retain(|id| *id != node);
                }
            }
        }

        fn remove_attribute(&mut self, node: u64, name: &str) {
            self.node_mut(node).attrs.remove(name);
        }

        fn set_attribute(&mut self, node: u64, name: &str, value: &str) {
            self.node_mut(node).attrs.insert(name.to_string(), value.to_string());
        }

        fn has_attribute(&mut self, node: u64, name: &str) -> bool {
            self.node(node).attrs.contains_key(name)
        }

        fn attribute(&mut self, node: u64, name: &str) -> Option<String> {
            self.node(node).attrs.get(name).cloned()
        }

        fn set_tab_index(&mut self, node: u64, value: Option<i64>) {
            self.node_mut(node).tab_index = value;
        }

        fn add_class(&mut self, node: u64, class_name: &str) {
            let current = self.node(node).class_name.clone();
            if !current.split_whitespace().any(|c| c == class_name) {
                let next = if current.is_empty() { class_name.to_string() } else { format!("{current} {class_name}") };
                self.node_mut(node).class_name = next;
            }
        }

        fn remove_class(&mut self, node: u64, class_name: &str) {
            let kept: Vec<&str> = self.node(node).class_name.split_whitespace().filter(|c| *c != class_name).collect();
            self.node_mut(node).class_name = kept.join(" ");
        }

        fn toggle_class(&mut self, node: u64, class_name: &str, force: bool) {
            if force {
                self.add_class(node, class_name);
            } else {
                self.remove_class(node, class_name);
            }
        }

        fn has_class(&mut self, node: u64, class_name: &str) -> bool {
            self.nodes.get(&node).map(|n| n.class_contains(class_name)).unwrap_or(false)
        }

        fn set_inner_html(&mut self, node: u64, html: &str) {
            self.node_mut(node).html = Some(html.to_string());
        }

        fn set_style_property(&mut self, node: u64, property: &str, value: &str) {
            self.node_mut(node).attrs.insert(format!("style:{property}"), value.to_string());
        }

        fn append_to_body(&mut self, node: u64) {
            self.body.push(node);
        }

        fn contains(&mut self, ancestor: u64, node: u64) -> bool {
            if ancestor == node {
                return true;
            }
            let children = self.nodes.get(&ancestor).map(|n| n.children.clone()).unwrap_or_default();
            children.into_iter().any(|child| self.contains(child, node))
        }

        fn closest(&mut self, node: u64, selector: &str) -> Option<u64> {
            let mut current = Some(node);
            while let Some(id) = current {
                let Some(stored) = self.nodes.get(&id) else { return None };
                if matches_selector(stored, selector) {
                    return Some(id);
                }
                current = self.parents.get(&id).copied();
            }
            None
        }

        fn query_selector(&mut self, root: u64, selector: &str) -> Option<u64> {
            let children = self.nodes.get(&root).map(|n| n.children.clone()).unwrap_or_default();
            for child in children {
                let matched = self.nodes.get(&child).map(|n| matches_selector(n, selector)).unwrap_or(false);
                if matched {
                    return Some(child);
                }
                if let Some(found) = self.query_selector(child, selector) {
                    return Some(found);
                }
            }
            None
        }

        fn query_all(&mut self, root: u64, selector: &str) -> Vec<u64> {
            if root == 0 {
                let mut ids: Vec<u64> = self.nodes.keys().copied().collect();
                ids.sort_unstable();
                return ids
                    .into_iter()
                    .filter(|id| matches_selector(&self.nodes[id], selector))
                    .collect();
            }
            let mut out = Vec::new();
            let children = self.nodes.get(&root).map(|n| n.children.clone()).unwrap_or_default();
            for child in children {
                if self.nodes.get(&child).map(|n| matches_selector(n, selector)).unwrap_or(false) {
                    out.push(child);
                }
                out.extend(self.query_all(child, selector));
            }
            out
        }

        fn bounding_rect(&mut self, node: u64) -> TooltipHoverRect {
            self.rects
                .get(&node)
                .copied()
                .unwrap_or(TooltipHoverRect { left: 0.0, right: 0.0, top: 0.0, bottom: 0.0 })
        }

        fn offset_size(&mut self, _node: u64) -> (f64, f64) {
            (80.0, 20.0)
        }

        fn viewport_size(&mut self) -> (f64, f64) {
            (800.0, 600.0)
        }

        fn element_from_point(&mut self, _x: f64, _y: f64) -> Option<u64> {
            self.point_target
        }

        fn connected(&mut self, node: u64) -> bool {
            self.nodes.get(&node).map(|n| n.connected).unwrap_or(false)
        }

        fn active_pill(&mut self) -> Option<SelectionTarget> {
            self.focused_editor
                .map(|editor| SelectionTarget { pill: editor, owner_id: Some(editor), ..Default::default() })
        }

        fn pill_target(&mut self, node: u64) -> SelectionTarget {
            let stored = self.node(node).clone();
            let owner = self.closest(node, ".ProseMirror");
            SelectionTarget {
                pill: node,
                is_attachment: stored.class_contains("attachment-pill"),
                att_id: stored.attrs.get("data-attachment-id").cloned(),
                attachment_kind: stored.attrs.get("data-attachment-kind").cloned(),
                attachment_name: stored.attrs.get("data-attachment-name").cloned(),
                attachment_file_id: stored.attrs.get("data-attachment-file-id").cloned(),
                attachment_session_id: stored.attrs.get("data-attachment-session-id").cloned(),
                owner_id: owner,
                ..Default::default()
            }
        }

        fn selected_media_pills(&mut self, _editor: u64) -> Vec<u64> {
            self.selected_media.clone()
        }

        fn is_focused_editor(&mut self, editor: u64) -> bool {
            self.focused_editor == Some(editor)
        }

        fn focus(&mut self, node: u64) {
            self.focused = Some(node);
        }

        fn set_link_pill(&mut self, pill: u64, next: Option<LinkAttrs>) {
            self.link_updates.push((pill, next));
        }

        fn set_pasted_text_pill(&mut self, pill: u64, text: &str) {
            let _ = (pill, text);
        }

        fn dismiss_node_selection(&mut self, editor: u64) -> bool {
            self.dismissed.push(editor);
            true
        }

        fn mount_link_card(&mut self, mount: LinkCardMount) -> Box<dyn Fn()> {
            self.mounted_cards.push(mount);
            Box::new(|| {})
        }

        fn browser_reference_tooltip(&mut self, _pill: u64) -> MentionTooltipNode {
            MentionTooltipNode::div("mention-tip-browser")
        }

        fn resolve_attachment(&mut self, att_id: &str) -> Option<AttachmentTooltipInfo> {
            self.info_by_att.get(att_id).cloned()
        }

        fn attachment_resolver_present(&mut self) -> bool {
            self.resolver_present
        }

        fn resolve_attachment_preview_url(&mut self, file_id: &str, _session_id: Option<&str>, _kind: &str) -> Option<String> {
            self.resolved_previews.get(file_id).cloned().flatten()
        }

        fn preview_resolver_available(&mut self) -> bool {
            !self.resolved_previews.is_empty()
        }

        fn now_ms(&mut self) -> f64 {
            self.now
        }

        fn set_timeout(&mut self, delay_ms: u64, callback: TooltipCallback) -> u64 {
            self.next_timer += 1;
            let id = self.next_timer;
            self.timers.push((id, self.now + delay_ms as f64, callback));
            id
        }

        fn clear_timeout(&mut self, timer: u64) {
            self.cleared.push(timer);
            self.timers.retain(|(id, _, _)| *id != timer);
        }

        fn observe_resize(&mut self, node: u64) {
            self.resized.push((node, true));
        }

        fn unobserve_resize(&mut self, node: u64) {
            self.resized.push((node, false));
        }

        fn disconnect_resize(&mut self) {}

        fn observe_mutations(&mut self) {
            self.mutations += 1;
        }

        fn disconnect_mutations(&mut self) {
            self.mutation_disconnects += 1;
        }

        fn pointer(&mut self) -> PointerTracker {
            self.pointer.clone()
        }

        fn ensure_pointer_tracking(&mut self) {
            self.pointer_tracking += 1;
        }

        fn focus_visible(&mut self, _node: u64) -> bool {
            self.focus_visible
        }

        fn focused_node(&mut self) -> Option<u64> {
            self.focused
        }

        fn add_listener(&mut self, kind: MentionTooltipListener, callback: TooltipListenerCallback) {
            self.listeners.push((kind, callback));
        }

        fn remove_listeners(&mut self) {
            self.listeners.clear();
        }

        fn watch_attachment_entries(&mut self, watcher: TooltipWatcher) {
            self.attachment_watchers.push(watcher);
        }

        fn watch_composer_selections(&mut self, watcher: TooltipWatcher) {
            self.selection_watchers.push(watcher);
        }

        fn unwatch_attachment_entries(&mut self) {
            self.attachment_watchers.clear();
        }

        fn unwatch_composer_selections(&mut self) {
            self.selection_watchers.clear();
        }

        fn prevent_default(&mut self) {
            self.prevent_default_count += 1;
        }

        fn stop_propagation(&mut self) {
            self.stop_propagation_count += 1;
        }

        fn stop_immediate_propagation(&mut self) {
            self.stop_immediate_count += 1;
        }

        fn token_px(&mut self, name: &str) -> Option<f64> {
            self.tokens.get(name).copied()
        }

        fn resolve_skill(&mut self, name: &str, _path: Option<&str>) -> Option<MentionTooltipSkillInfo> {
            self.skills.get(name).cloned()
        }

        fn open_path(&mut self, path: &str) {
            self.opened_paths.push(path.to_string());
        }

        fn open_attachment(&mut self, target: AttachmentOpenTarget) {
            self.opened_attachments.push(target);
        }

        fn open_path_available(&mut self) -> bool {
            self.open_path_available
        }

        fn open_attachment_available(&mut self) -> bool {
            self.open_attachment_available
        }

        fn link_card_available(&mut self) -> bool {
            self.link_card_available
        }

        fn skills_loaded(&mut self) -> Option<bool> {
            self.skills_loaded
        }

        fn probe_path(&mut self, path: &str, _kind: &str) -> Option<bool> {
            if !self.probe_enabled {
                return None;
            }
            Some(self.probe_exists.get(path).copied().unwrap_or(false))
        }

        fn probe_path_available(&mut self) -> bool {
            self.probe_enabled
        }

        fn probe_scope(&mut self) -> Option<String> {
            Some(self.probe_scope.clone())
        }

        fn copy_to_clipboard(&mut self, _text: &str) -> bool {
            true
        }

        fn open_pasted_text(&mut self, text: &str) {
            self.opened_pasted.push((text.to_string(), None));
        }

        fn open_pasted_text_with_save(&mut self, text: &str, pill: u64) {
            self.opened_pasted.push((text.to_string(), Some(pill)));
        }

        fn has_open_pasted_text(&mut self) -> bool {
            true
        }
    }

    #[core::prelude::v1::test]
    fn start_wires_listeners_and_stop_tears_down() {
        let mut host = TestHost::default();
        let pill = host.leave_pill();
        let mut stop = start_mention_tooltip(&mut host);
        assert_eq!(host.pointer_tracking, 1);
        assert_eq!(host.listeners.len(), MentionTooltipListener::ALL.len());
        assert_eq!(host.attachment_watchers.len(), 1);
        assert_eq!(host.selection_watchers.len(), 1);
        host.dispatch(
            MentionTooltipListener::PointerMove,
            MentionTooltipEvent::PointerMove { target: Some(pill), synthetic: false },
        );
        host.advance_time(150.0);
        assert_eq!(host.body.len(), 1);
        let bubble = host.body[0];
        assert!(host.node(bubble).class_contains(POSITIONED_CLASS));
        host.dispatch(
            MentionTooltipListener::KeyDown,
            MentionTooltipEvent::KeyDown { target: None, key: "x".into(), shift: false, composing: false },
        );
        assert!(!host.node(bubble).class_contains(POSITIONED_CLASS));
        stop(&mut host);
        assert!(host.listeners.is_empty());
        assert!(host.attachment_watchers.is_empty());
        assert!(host.selection_watchers.is_empty());
        assert!(!host.nodes.contains_key(&bubble));
        assert!(host.body.is_empty());
    }

    #[core::prelude::v1::test]
    fn hover_shows_after_delay_and_hide_closes() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.leave_pill();
        controller.on_pointer_move(&mut host, Some(pill), false);
        assert_eq!(host.timers.len(), 1);
        host.advance_time(150.0);
        let bubble = controller.bubble().unwrap();
        assert_eq!(host.body, vec![bubble]);
        assert_eq!(host.node(bubble).attrs.get("role").map(String::as_str), Some("tooltip"));
        assert!(host.node(bubble).class_contains(POSITIONED_CLASS));
        assert_eq!(host.node(bubble).attrs.get("data-side").map(String::as_str), Some("top"));
        assert_eq!(host.node(bubble).attrs.get("style:top").map(String::as_str), Some("74px"));
        assert_eq!(host.node(bubble).attrs.get("style:left").map(String::as_str), Some("80px"));
        assert_eq!(host.node(bubble).attrs.get("style:--tip-caret-x").map(String::as_str), Some("40px"));
        let content = host.node(bubble).children[0];
        assert!(host.node(content).class_contains("mention-tip-path"));
        assert_eq!(host.node(pill).attrs.get("aria-describedby").map(String::as_str), Some(TOOLTIP_ID));

        controller.on_mouse_out(&mut host, Some(pill), None);
        assert!(controller.state().hide_timer.is_some());
        host.advance_time(120.0);
        assert!(controller.anchor().is_none());
        assert!(!host.node(bubble).class_contains(POSITIONED_CLASS));
        assert_eq!(host.node(bubble).attrs.get("inert").map(String::as_str), Some(""));
        assert!(!host.node(pill).attrs.contains_key("aria-describedby"));
        assert!(host.mutation_disconnects >= 1);
    }

    #[core::prelude::v1::test]
    fn show_delay_is_zero_while_positioned_and_pointer_keeps_it_open() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let first = host.leave_pill();
        let second = host.add_pill("mention-pill mention-file");
        host.rects.insert(second, anchor_rect());
        controller.on_pointer_move(&mut host, Some(first), false);
        host.advance_time(150.0);
        controller.on_pointer_move(&mut host, Some(second), false);
        let delay = host.timers.first().map(|(_, due, _)| *due - host.now);
        assert_eq!(delay, Some(0.0));
        host.advance_time(0.0);
        assert_eq!(controller.anchor(), Some(second));
        host.pointer.on_move(120.0, 110.0);
        controller.on_mouse_out(&mut host, Some(second), None);
        host.advance_time(120.0);
        assert_eq!(controller.anchor(), Some(second));
    }

    #[core::prelude::v1::test]
    fn selected_media_pins_and_escape_dismisses() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let editor = host.add_node("div", "ProseMirror");
        let media = host.add_pill("attachment-pill attachment-image");
        host.node_mut(media).attrs.insert("data-attachment-kind".into(), "image".into());
        host.focused_editor = Some(editor);
        host.selected_media = vec![media];
        controller.on_pointer_move(&mut host, None, false);
        assert!(controller.pinned_by_selection());
        let bubble = controller.bubble().unwrap();
        assert!(host.node(bubble).class_contains(MEDIA_CLASS));
        assert!(controller.on_escape(&mut host, None));
        assert_eq!(host.dismissed, vec![editor]);
        assert!(controller.anchor().is_none());
        assert!(host.prevent_default_count >= 1);
    }

    #[core::prelude::v1::test]
    fn pasted_text_click_pins_and_pointer_down_releases() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.add_pill("mention-pill pasted-text-pill");
        host.node_mut(pill).attrs.insert("data-pasted-text".into(), "a\nb".into());
        controller.on_click_capture(&mut host, Some(pill));
        assert!(controller.pinned_by_click());
        assert_eq!(controller.anchor(), Some(pill));
        let bubble = controller.bubble().unwrap();
        assert!(host.node(bubble).class_contains(ACTIONS_CLASS));
        controller.on_pointer_down(&mut host, Some(pill));
        assert!(controller.anchor().is_some());
        controller.on_pointer_down(&mut host, None);
        assert!(controller.anchor().is_none());
    }

    #[core::prelude::v1::test]
    fn pasted_text_view_queues_and_flushes_the_open() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.add_pill("mention-pill pasted-text-pill");
        host.node_mut(pill).attrs.insert("data-pasted-text".into(), "hello".into());
        controller.on_click_capture(&mut host, Some(pill));
        controller.request_pasted_text_view(pill, "hello", false);
        controller.flush_pending(&mut host);
        assert_eq!(host.opened_pasted, vec![("hello".to_string(), None)]);
        assert!(controller.anchor().is_none());
        controller.on_click_capture(&mut host, Some(pill));
        controller.request_pasted_text_view(pill, "hello", true);
        controller.flush_pending(&mut host);
        assert_eq!(host.opened_pasted.last(), Some(&("hello".to_string(), Some(pill))));
    }

    #[core::prelude::v1::test]
    fn attachment_pill_opens_and_skill_pill_degrades() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        host.open_attachment_available = true;
        let attachment = host.add_pill("attachment-pill attachment-file");
        host.node_mut(attachment).attrs.insert("data-attachment-url".into(), "https://f.test/a".into());
        host.node_mut(attachment).attrs.insert("data-attachment-id".into(), "a1".into());
        assert!(controller.activate_attachment_pill(&mut host, attachment));
        assert_eq!(host.opened_attachments.len(), 1);
        assert_eq!(host.opened_attachments[0].url, "https://f.test/a");
        assert_eq!(host.prevent_default_count, 1);
        assert_eq!(host.stop_propagation_count, 1);

        let skill = host.add_pill("mention-pill mention-skill");
        host.node_mut(skill).attrs.insert("data-mention-kind".into(), "skill".into());
        host.node_mut(skill).attrs.insert("data-mention-name".into(), "pdf".into());
        assert!(!controller.activate_skill_pill(&mut host, skill));
        assert!(host.node(skill).class_contains("mention-inert"));
        host.open_path_available = true;
        host.skills.insert(
            "pdf".into(),
            MentionTooltipSkillInfo { name: "pdf".into(), description: String::new(), path: Some("/skills/pdf.md".into()) },
        );
        assert!(controller.activate_skill_pill(&mut host, skill));
        assert_eq!(host.opened_paths, vec!["/skills/pdf.md".to_string()]);
    }

    #[core::prelude::v1::test]
    fn skill_tooltip_content_restores_inert_pills() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        host.open_path_available = true;
        host.skills.insert(
            "pdf".into(),
            MentionTooltipSkillInfo { name: "pdf".into(), description: "Reads".into(), path: Some("/s/pdf.md".into()) },
        );
        let skill = host.add_pill("mention-pill mention-skill mention-inert");
        host.node_mut(skill).attrs.insert("data-mention-kind".into(), "skill".into());
        host.node_mut(skill).attrs.insert("data-mention-name".into(), "pdf".into());
        host.node_mut(skill).attrs.insert("data-mention-href".into(), "/h".into());
        host.node_mut(skill).attrs.insert("role".into(), "button".into());
        let content = controller.build_content(&mut host, skill);
        assert_eq!(find_by_class(&content, "mention-tip-open").is_some(), true);
        assert_eq!(host.node(skill).tab_index, Some(0));
        assert_eq!(host.node(skill).attrs.get("href").map(String::as_str), Some("/h"));
        assert!(!host.node(skill).attrs.contains_key("data-mention-href"));
        assert!(!host.node(skill).class_contains("mention-inert"));
    }

    #[core::prelude::v1::test]
    fn probe_caches_existing_paths_and_strikes_missing_ones() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        host.probe_enabled = true;
        host.probe_exists.insert("/found".into(), true);
        controller.probe(&mut host, "/found", "file", None, None);
        assert!(controller.probe_cache().fresh("scope|/found", 0.0));
        host.probe_exists.insert("/gone".into(), false);
        let pill = host.add_pill("mention-pill");
        host.node_mut(pill).attrs.insert("data-mention-path".into(), "/gone".into());
        controller.probe(&mut host, "/gone", "file", None, None);
        assert!(host.node(pill).class_contains("mention-missing"));
        assert!(!controller.probe_cache().fresh("scope|/gone", 0.0));
        let struck = Rc::new(RefCell::new(Vec::new()));
        let strike = struck.clone();
        controller.probe(
            &mut host,
            "/gone",
            "file",
            Some("/action"),
            Some(Box::new(move |_, missing| strike.borrow_mut().push(missing))),
        );
        assert_eq!(*struck.borrow(), vec![true]);
        controller.probe(&mut host, "/found", "file", None, None);
        assert_eq!(controller.probe_cache().len(), 1);
    }

    #[core::prelude::v1::test]
    fn link_card_mounts_and_flushes_save() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        host.link_card_available = true;
        let pill = host.add_pill("mention-pill link-pill");
        host.node_mut(pill).attrs.insert("data-link-href".into(), "https://a.test/x".into());
        host.node_mut(pill).attrs.insert("data-link-label".into(), "A".into());
        host.node_mut(pill).attrs.insert("data-link-kind".into(), "web".into());
        controller.show(&mut host, pill);
        assert_eq!(host.mounted_cards.len(), 1);
        let bubble = controller.bubble().unwrap();
        assert!(host.node(bubble).class_contains(CARD_CLASS));
        assert_eq!(host.node(bubble).attrs.get("role").map(String::as_str), Some("dialog"));
        assert_eq!(host.mounted_cards[0].initial_mode, LinkCardMode::View);
        (host.mounted_cards[0].save)(LinkAttrs {
            href: "https://b.test".into(),
            label: "B".into(),
            kind: "web".into(),
            custom_label: None,
        });
        controller.flush_pending(&mut host);
        assert_eq!(host.link_updates.len(), 1);
        assert_eq!(host.link_updates[0].0, pill);
        assert_eq!(host.link_updates[0].1.as_ref().unwrap().href, "https://b.test");
        assert!(controller.anchor().is_none());
    }

    #[core::prelude::v1::test]
    fn link_card_editing_pins_and_remove_updates() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        host.link_card_available = true;
        let pill = host.add_pill("mention-pill link-pill");
        host.node_mut(pill).attrs.insert("data-link-href".into(), "https://a.test/x".into());
        host.node_mut(pill).attrs.insert("data-link-label".into(), "A".into());
        host.node_mut(pill).attrs.insert("data-link-kind".into(), "web".into());
        controller.show(&mut host, pill);
        let editing = &mut host.mounted_cards[0].set_editing;
        editing(true);
        controller.flush_pending(&mut host);
        assert!(controller.link_editing());
        assert!(controller.pinned_by_click());
        let editing = &mut host.mounted_cards[0].set_editing;
        editing(false);
        controller.flush_pending(&mut host);
        assert!(!controller.link_editing());
        let remove = &mut host.mounted_cards[0].remove;
        remove();
        controller.flush_pending(&mut host);
        assert_eq!(host.link_updates.last().unwrap().1, None);
    }

    #[core::prelude::v1::test]
    fn media_popover_resolves_preview_urls() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let editor = host.add_node("div", "ProseMirror");
        let pill = host.add_pill("attachment-pill attachment-image");
        host.attach(pill, editor);
        host.node_mut(pill).attrs.insert("data-attachment-id".into(), "a1".into());
        host.node_mut(pill).attrs.insert("data-attachment-kind".into(), "image".into());
        let mut info = attachment_info("shot.png");
        info.file_id = Some("f1".into());
        host.info_by_att.insert("a1".into(), info);
        host.resolved_previews.insert("f1".into(), Some("blob:preview".into()));
        controller.show(&mut host, pill);
        let bubble = controller.bubble().unwrap();
        let content = host.node(bubble).children[0];
        assert!(host.node(content).class_contains("mention-tip-media"));
        assert_eq!(controller.state().media_ctl.as_ref().unwrap().minted_url.as_deref(), Some("blob:preview"));
        controller.hide(&mut host, true);
        assert_eq!(controller.state().revoked_urls, vec!["blob:preview".to_string()]);
    }

    #[core::prelude::v1::test]
    fn media_popover_shows_unavailable_without_any_url() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.add_pill("attachment-pill attachment-video");
        host.node_mut(pill).attrs.insert("data-attachment-id".into(), "a1".into());
        host.node_mut(pill).attrs.insert("data-attachment-kind".into(), "video".into());
        controller.show(&mut host, pill);
        assert_eq!(controller.state().media_ctl.as_ref().unwrap().placeholder, MediaPlaceholder::Unavailable);
    }

    #[core::prelude::v1::test]
    fn attachment_entry_updates_rebuild_on_structural_change() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let editor = host.add_node("div", "ProseMirror");
        let pill = host.add_pill("attachment-pill attachment-image");
        host.attach(pill, editor);
        host.node_mut(pill).attrs.insert("data-attachment-id".into(), "a1".into());
        host.node_mut(pill).attrs.insert("data-attachment-kind".into(), "image".into());
        host.info_by_att.insert("a1".into(), attachment_info("a.png"));
        controller.show(&mut host, pill);
        assert!(controller.state().shown_media_info.is_some());
        let mut changed = attachment_info("a.png");
        changed.error = Some("broken".into());
        host.info_by_att.insert("a1".into(), changed);
        controller.on_attachment_entries_changed(&mut host);
        assert_eq!(
            controller.state().shown_media_info.as_ref().unwrap().as_ref().unwrap().error.as_deref(),
            Some("broken")
        );
        let mut uploading = attachment_info("a.png");
        uploading.uploading = Some(true);
        uploading.upload_progress = Some(0.4);
        host.info_by_att.insert("a1".into(), uploading);
        controller.on_attachment_entries_changed(&mut host);
        assert_eq!(controller.state().media_ctl.as_ref().unwrap().placeholder, MediaPlaceholder::Uploading);
    }

    #[core::prelude::v1::test]
    fn mutation_reanchors_detached_media_pill_by_identity() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let editor = host.add_node("div", "ProseMirror");
        let media = host.add_pill("attachment-pill attachment-image");
        host.attach(media, editor);
        host.node_mut(media).attrs.insert("data-attachment-id".into(), "a1".into());
        host.node_mut(media).attrs.insert("data-attachment-kind".into(), "image".into());
        controller.show(&mut host, media);
        assert!(controller.state().anchor_identity.is_some());
        let replacement = host.add_pill("attachment-pill attachment-image");
        host.attach(replacement, editor);
        host.node_mut(replacement).attrs.insert("data-attachment-id".into(), "a1".into());
        host.node_mut(replacement).attrs.insert("data-attachment-kind".into(), "image".into());
        let bubble = controller.bubble().unwrap();
        host.rects.insert(replacement, anchor_rect());
        host.rects.insert(bubble, TooltipHoverRect { left: 0.0, right: 10.0, top: 0.0, bottom: 10.0 });
        host.point_target = Some(replacement);
        host.pointer.on_move(5.0, 5.0);
        host.node_mut(media).connected = false;
        controller.on_mutation(&mut host);
        assert_eq!(controller.anchor(), Some(replacement));
        assert_eq!(host.node(replacement).attrs.get("aria-describedby").map(String::as_str), Some(TOOLTIP_ID));
        host.node_mut(replacement).connected = false;
        host.point_target = None;
        controller.on_mutation(&mut host);
        assert!(controller.anchor().is_none());
    }

    #[core::prelude::v1::test]
    fn tab_cycles_out_of_the_bubble_ends() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.leave_pill();
        controller.show(&mut host, pill);
        let bubble = controller.bubble().unwrap();
        let first = host.add_button();
        let last = host.add_button();
        host.append(bubble, first);
        host.append(bubble, last);
        assert!(controller.on_tab(&mut host, Some(last), false));
        assert_eq!(host.focused, Some(pill));
        assert!(controller.anchor().is_none());
        assert_eq!(host.prevent_default_count, 1);

        controller.show(&mut host, pill);
        let bubble = controller.bubble().unwrap();
        let first_button = host.query_all(bubble, "input, button:not(:disabled)")[0];
        assert!(controller.on_tab(&mut host, Some(first_button), true));
        assert_eq!(host.focused, Some(pill));
        assert!(controller.anchor().is_none());

        // Tabbing forward from the last button also leaves.
        controller.show(&mut host, pill);
        let bubble = controller.bubble().unwrap();
        let last = host.add_button();
        host.append(bubble, last);
        assert!(controller.on_tab(&mut host, Some(last), false));
        assert!(controller.anchor().is_none());

        // A middle button keeps the tooltip.
        controller.show(&mut host, pill);
        let bubble = controller.bubble().unwrap();
        let middle = host.add_button();
        let last = host.add_button();
        host.append(bubble, middle);
        host.append(bubble, last);
        assert!(controller.on_tab(&mut host, Some(middle), false));
        assert!(controller.anchor().is_some());

        // Shift+Tab from the first button leaves too.
        let bubble = controller.bubble().unwrap();
        let first = host.query_all(bubble, "input, button:not(:disabled)")[0];
        assert!(controller.on_tab(&mut host, Some(first), true));
        assert!(controller.anchor().is_none());

        // Tabbing forward from the anchor moves focus into the bubble.
        controller.show(&mut host, pill);
        let bubble = controller.bubble().unwrap();
        let button = host.query_all(bubble, "input, button:not(:disabled)")[0];
        assert!(!controller.on_tab(&mut host, Some(pill), false));
        assert_eq!(host.focused, Some(button));
    }

    #[core::prelude::v1::test]
    fn focus_in_schedules_and_focus_out_schedules_hide() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.leave_pill();
        controller.on_focus_in(&mut host, Some(pill), false);
        assert!(host.timers.is_empty());
        controller.on_focus_in(&mut host, Some(pill), true);
        assert_eq!(host.timers.len(), 1);
        host.advance_time(150.0);
        assert_eq!(controller.anchor(), Some(pill));
        controller.on_focus_out(&mut host, Some(pill), None);
        assert!(controller.state().hide_timer.is_some());
        host.advance_time(120.0);
        assert!(controller.anchor().is_none());
    }

    #[core::prelude::v1::test]
    fn blur_and_pointer_leave_hide_immediately() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.leave_pill();
        controller.show(&mut host, pill);
        controller.on_pointer_leave(&mut host);
        assert!(controller.anchor().is_none());
        assert!(controller.hover_pill().is_none());
    }

    #[core::prelude::v1::test]
    fn on_resize_keeps_editing_link_card_anchored() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        host.link_card_available = true;
        let pill = host.add_pill("mention-pill link-pill");
        host.node_mut(pill).attrs.insert("data-link-href".into(), "https://a.test/x".into());
        host.node_mut(pill).attrs.insert("data-link-label".into(), "A".into());
        host.node_mut(pill).attrs.insert("data-link-kind".into(), "web".into());
        controller.show(&mut host, pill);
        let editing = &mut host.mounted_cards[0].set_editing;
        editing(true);
        controller.flush_pending(&mut host);
        controller.on_resize(&mut host);
        assert_eq!(controller.anchor(), Some(pill));
        let editing = &mut host.mounted_cards[0].set_editing;
        editing(false);
        controller.flush_pending(&mut host);
        controller.on_resize(&mut host);
        assert!(controller.anchor().is_none());
    }

    #[core::prelude::v1::test]
    fn selection_sync_releases_without_focus_or_pointer() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let editor = host.add_node("div", "ProseMirror");
        let media = host.add_pill("attachment-pill attachment-image");
        host.node_mut(media).attrs.insert("data-attachment-kind".into(), "image".into());
        host.focused_editor = Some(editor);
        host.selected_media = vec![media];
        controller.sync_selected_media_popover(&mut host);
        assert!(controller.pinned_by_selection());
        host.selected_media.clear();
        controller.sync_selected_media_popover(&mut host);
        assert!(!controller.pinned_by_selection());
        assert!(controller.state().hide_timer.is_some());
        host.advance_time(120.0);
        assert!(controller.anchor().is_none());
    }

    #[core::prelude::v1::test]
    fn media_popover_without_resolver_falls_back_to_the_open_url() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.add_pill("attachment-pill attachment-image");
        host.node_mut(pill).attrs.insert("data-attachment-id".into(), "a1".into());
        host.node_mut(pill).attrs.insert("data-attachment-kind".into(), "image".into());
        host.node_mut(pill).attrs.insert("data-attachment-url".into(), "https://f.test/a.png".into());
        let mut info = attachment_info("shot.png");
        info.file_id = Some("f1".into());
        host.info_by_att.insert("a1".into(), info);
        controller.show(&mut host, pill);
        // No preview resolver: the stored file id is ignored, the open URL is used.
        assert_eq!(controller.state().media_ctl.as_ref().unwrap().placeholder, MediaPlaceholder::Icon);
        assert!(!host.resolved_previews.keys().any(|key| key == "f1"));
        assert!(controller.state().revoked_urls.is_empty());
    }

    #[core::prelude::v1::test]
    fn attachment_entry_updates_push_the_upload_state_into_the_live_popover() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let editor = host.add_node("div", "ProseMirror");
        let pill = host.add_pill("attachment-pill attachment-image");
        host.attach(pill, editor);
        host.node_mut(pill).attrs.insert("data-attachment-id".into(), "a1".into());
        host.node_mut(pill).attrs.insert("data-attachment-kind".into(), "image".into());
        host.info_by_att.insert("a1".into(), attachment_info("a.png"));
        controller.show(&mut host, pill);
        let mut uploading = attachment_info("a.png");
        uploading.uploading = Some(true);
        uploading.upload_progress = Some(0.4);
        host.info_by_att.insert("a1".into(), uploading);
        controller.on_attachment_entries_changed(&mut host);
        let popover = controller.state().live_popover.clone().unwrap();
        assert_eq!(popover.upload_state, Some(MediaUploadState::Uploading { progress: Some(0.4) }));
        assert_eq!(popover.upload_state_text.as_deref(), Some("uploading 40%"));
    }

    #[core::prelude::v1::test]
    fn teardown_removes_the_bubble() {
        let mut host = TestHost::default();
        let controller = MentionTooltipController::new();
        let pill = host.leave_pill();
        controller.show(&mut host, pill);
        let bubble = controller.bubble().unwrap();
        controller.teardown(&mut host);
        assert!(controller.bubble().is_none());
        assert!(!host.nodes.contains_key(&bubble));
        assert!(host.resized.iter().any(|(node, observe)| *node == bubble && !*observe));
    }
}
