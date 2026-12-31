//! Port of `apps/desktop/src/main/shell/context-menu.ts` (263 lines).
//!
//! Electron-side menu plumbing (`Menu.buildFromTemplate().popup()`,
//! `WebContents` events, `BaseWindow.getFocusedWindow()`, `clipboard`) is
//! modelled as injectable hosts: the templates are pure data builders and the
//! installers keep their guards, revision counter and visibility checks.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/shell/context-menu.ts";
pub const TS_LINES: usize = 263;

pub const TS_FUNCTIONS: &[&str] = &["effectiveContextMenuLocale", "setContextMenuLocale", "selectionPreview", "browserMenuTemplate", "editableMenuTemplate", "selectionMenuTemplate", "showSelectionContextMenu", "installEditableContextMenu", "installBrowserContextMenu"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("EditableContextInfo", "interface"),
    ("BrowserContextInfo", "interface"),
    ("effectiveContextMenuLocale", "function"),
    ("setContextMenuLocale", "function"),
    ("selectionPreview", "function"),
    ("browserMenuTemplate", "function"),
    ("editableMenuTemplate", "function"),
    ("selectionMenuTemplate", "function"),
    ("showSelectionContextMenu", "function"),
    ("installEditableContextMenu", "function"),
    ("installBrowserContextMenu", "function"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextMenuStrings {
    pub lookUp: String,
    pub undo: String,
    pub redo: String,
    pub cut: String,
    pub copy: String,
    pub paste: String,
    pub pasteAndMatchStyle: String,
    pub selectAll: String,
    pub inspectElement: String,
    pub annotateElement: String,
    pub openLinkTab: String,
    pub openLinkWindow: String,
    pub copyLink: String,
    pub copyHighlight: String,
    pub services: String,
}

impl ContextMenuStrings {
    fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        let get = |key: &str| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string()).unwrap_or_default();
        Self {
            lookUp: get("lookUp"),
            undo: get("undo"),
            redo: get("redo"),
            cut: get("cut"),
            copy: get("copy"),
            paste: get("paste"),
            pasteAndMatchStyle: get("pasteAndMatchStyle"),
            selectAll: get("selectAll"),
            inspectElement: get("inspectElement"),
            annotateElement: get("annotateElement"),
            openLinkTab: get("openLinkTab"),
            openLinkWindow: get("openLinkWindow"),
            copyLink: get("copyLink"),
            copyHighlight: get("copyHighlight"),
            services: get("services"),
        }
    }
}

pub const ZH_CONTEXT_MENU_STRINGS: &[(&str, &str)] = &[
    ("lookUp", "查找“{selection}”"),
    ("undo", "撤销"),
    ("redo", "重做"),
    ("cut", "剪切"),
    ("copy", "拷贝"),
    ("paste", "粘贴"),
    ("pasteAndMatchStyle", "粘贴并匹配样式"),
    ("selectAll", "全选"),
    ("inspectElement", "检查元素"),
    ("annotateElement", "标注"),
    ("openLinkTab", "在新标签页打开"),
    ("openLinkWindow", "在新窗口打开"),
    ("copyLink", "复制链接"),
    ("copyHighlight", "复制选中文字的链接"),
    ("services", "服务"),
];

pub const EN_CONTEXT_MENU_STRINGS: &[(&str, &str)] = &[
    ("lookUp", "Look Up “{selection}”"),
    ("undo", "Undo"),
    ("redo", "Redo"),
    ("cut", "Cut"),
    ("copy", "Copy"),
    ("paste", "Paste"),
    ("pasteAndMatchStyle", "Paste and Match Style"),
    ("selectAll", "Select All"),
    ("inspectElement", "Inspect element"),
    ("annotateElement", "Annotate element"),
    ("openLinkTab", "Open Link in New Tab"),
    ("openLinkWindow", "Open Link in New Window"),
    ("copyLink", "Copy Link Address"),
    ("copyHighlight", "Copy Link to Highlight"),
    ("services", "Services"),
];

/// `CONTEXT_MENU_STRINGS: Record<TrayLocale, ContextMenuStrings>`.
pub fn context_menu_strings(locale: Locale) -> ContextMenuStrings {
    match locale {
        Locale::Zh => ContextMenuStrings::from_pairs(ZH_CONTEXT_MENU_STRINGS),
        Locale::En => ContextMenuStrings::from_pairs(EN_CONTEXT_MENU_STRINGS),
    }
}

fn context_menu_locale_cell() -> &'static std::sync::Mutex<Option<Locale>> {
    static CELL: OnceLock<std::sync::Mutex<Option<Locale>>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(None))
}

/// What `effectiveContextMenuLocale` reads from the host: the Electron
/// `app.getLocale()` result, or `None` when the call throws.
pub trait AppLocaleSource {
    fn app_locale(&self) -> Option<String>;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopAppLocaleSource {
    pub override_locale: Option<String>,
}

impl AppLocaleSource for DesktopAppLocaleSource {
    fn app_locale(&self) -> Option<String> {
        self.override_locale.clone().or_else(|| {
            Some(crate::apps::desktop::src::main::app::ui_state::initial_locale().as_str().to_string())
        })
    }
}

/// `app.getLocale().toLowerCase().startsWith('zh') ? 'zh' : 'en'`; an explicit
/// override wins and a throwing `getLocale` falls back to `en`.
pub fn resolve_context_menu_locale(override_locale: Option<Locale>, app_locale: Option<&str>) -> Locale {
    if let Some(locale) = override_locale {
        return locale;
    }
    match app_locale {
        Some(raw) if raw.to_lowercase().starts_with("zh") => Locale::Zh,
        _ => Locale::En,
    }
}

pub fn effective_context_menu_locale(source: Option<&dyn AppLocaleSource>) -> Locale {
    let override_locale = *context_menu_locale_cell().lock().unwrap_or_else(|e| e.into_inner());
    let app_locale = source.and_then(|source| source.app_locale());
    resolve_context_menu_locale(override_locale, app_locale.as_deref())
}

pub fn set_context_menu_locale(locale: Locale) {
    *context_menu_locale_cell().lock().unwrap_or_else(|e| e.into_inner()) = Some(locale);
}

pub const SELECTION_PREVIEW_MAX: usize = 48;

/// JS `String.prototype.trim` / regex `\s` whitespace set.
fn is_js_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

fn trim_js_whitespace(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `text.replaceAll(/\s+/g, ' ')`.
fn collapse_js_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    for ch in text.chars() {
        if is_js_whitespace(ch) {
            if !in_run {
                out.push(' ');
                in_run = true;
            }
        } else {
            out.push(ch);
            in_run = false;
        }
    }
    out
}

/// JS `String.prototype.replace` with a string pattern: the first match is
/// replaced, with `$$`, `$&`, `` $` `` and `$'` expanded in the replacement.
fn replace_first(text: &str, needle: &str, replacement: &str) -> String {
    let Some(index) = text.find(needle) else {
        return text.to_string();
    };
    let before = &text[..index];
    let matched = &text[index..index + needle.len()];
    let after = &text[index + needle.len()..];
    let mut expanded = String::with_capacity(replacement.len());
    let mut chars = replacement.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            expanded.push(ch);
            continue;
        }
        match chars.peek() {
            Some('$') => {
                chars.next();
                expanded.push('$');
            }
            Some('&') => {
                chars.next();
                expanded.push_str(matched);
            }
            Some('`') => {
                chars.next();
                expanded.push_str(before);
            }
            Some('\'') => {
                chars.next();
                expanded.push_str(after);
            }
            _ => expanded.push('$'),
        }
    }
    format!("{before}{expanded}{after}")
}

/// Collapses whitespace, then keeps at most 48 graphemes, appending `…` when
/// the text was cut. `Intl.Segmenter` grapheme iteration maps to the ported
/// `split_graphemes`.
pub fn selection_preview(text: &str) -> String {
    let collapsed = trim_js_whitespace(&collapse_js_whitespace(text)).to_string();
    let graphemes = split_graphemes(&collapsed);
    if graphemes.len() <= SELECTION_PREVIEW_MAX {
        return collapsed;
    }
    let mut out: String = graphemes.into_iter().take(SELECTION_PREVIEW_MAX).collect();
    out.push('…');
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditableEditFlags {
    pub canUndo: bool,
    pub canRedo: bool,
    pub canCut: bool,
    pub canCopy: bool,
    pub canPaste: bool,
    pub canSelectAll: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BrowserEditFlags {
    pub canCopy: bool,
    pub canPaste: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditableContextInfo {
    pub isEditable: bool,
    pub selectionText: String,
    pub editFlags: EditableEditFlags,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserContextInfo {
    pub linkURL: Option<String>,
    pub pageURL: Option<String>,
    pub isEditable: bool,
    pub selectionText: String,
    pub x: i64,
    pub y: i64,
    pub editFlags: BrowserEditFlags,
}

/// Electron menu roles used by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuRole {
    Copy,
    Paste,
    Cut,
    PasteAndMatchStyle,
    SelectAll,
    Services,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Tab,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditCommand {
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuEntry {
    Item,
    Separator,
}

pub type ContextMenuClick = Rc<dyn Fn()>;

/// One `MenuItemConstructorOptions` entry: `{ label, enabled, click }`,
/// `{ role, label, enabled }`, `{ type: 'separator' }` or
/// `{ role: 'services', label, submenu: [] }`.
#[derive(Clone)]
pub struct ContextMenuItem {
    pub entry: ContextMenuEntry,
    pub role: Option<ContextMenuRole>,
    pub label: Option<String>,
    pub enabled: Option<bool>,
    pub click: Option<ContextMenuClick>,
    pub submenu: Option<Vec<ContextMenuItem>>,
}

impl std::fmt::Debug for ContextMenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextMenuItem")
            .field("entry", &self.entry)
            .field("role", &self.role)
            .field("label", &self.label)
            .field("enabled", &self.enabled)
            .field("has_click", &self.click.is_some())
            .field("submenu", &self.submenu)
            .finish()
    }
}

impl PartialEq for ContextMenuItem {
    fn eq(&self, other: &Self) -> bool {
        self.entry == other.entry
            && self.role == other.role
            && self.label == other.label
            && self.enabled == other.enabled
            && self.submenu == other.submenu
            && match (&self.click, &other.click) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl ContextMenuItem {
    pub fn separator() -> Self {
        Self { entry: ContextMenuEntry::Separator, role: None, label: None, enabled: None, click: None, submenu: None }
    }

    pub fn item(label: impl Into<String>, enabled: bool, click: ContextMenuClick) -> Self {
        Self {
            entry: ContextMenuEntry::Item,
            role: None,
            label: Some(label.into()),
            enabled: Some(enabled),
            click: Some(click),
            submenu: None,
        }
    }

    /// `{ label, click }` with no `enabled` key (Electron's default applies).
    pub fn plain(label: impl Into<String>, click: ContextMenuClick) -> Self {
        Self {
            entry: ContextMenuEntry::Item,
            role: None,
            label: Some(label.into()),
            enabled: None,
            click: Some(click),
            submenu: None,
        }
    }

    /// `{ label: strings.annotateElement, enabled: annotateElement !== undefined,
    /// click: annotateElement }`.
    pub fn annotate(label: impl Into<String>, annotate: Option<ContextMenuClick>) -> Self {
        Self {
            entry: ContextMenuEntry::Item,
            role: None,
            label: Some(label.into()),
            enabled: Some(annotate.is_some()),
            click: annotate,
            submenu: None,
        }
    }

    pub fn role(role: ContextMenuRole, label: impl Into<String>, enabled: Option<bool>) -> Self {
        Self {
            entry: ContextMenuEntry::Item,
            role: Some(role),
            label: Some(label.into()),
            enabled,
            click: None,
            submenu: None,
        }
    }

    pub fn services(label: impl Into<String>) -> Self {
        Self {
            entry: ContextMenuEntry::Item,
            role: Some(ContextMenuRole::Services),
            label: Some(label.into()),
            enabled: None,
            click: None,
            submenu: Some(Vec::new()),
        }
    }

    /// Invokes the click handler when this entry has one.
    pub fn invoke(&self) {
        if let Some(click) = &self.click {
            let click: &dyn Fn() = &**click;
            click();
        }
    }
}

pub fn noop_click() -> ContextMenuClick {
    Rc::new(|| {})
}

/// RegExp `^https?:\/\//i`.
fn has_http_scheme(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// RegExp `^file:/i`.
fn has_file_scheme(url: &str) -> bool {
    url.to_ascii_lowercase().starts_with("file:")
}

/// RegExp `^(https?:\/\/|file:)/i` over the page URL.
fn page_url_supports_highlight(page_url: &str) -> bool {
    has_http_scheme(page_url) || has_file_scheme(page_url)
}

/// The `copyHighlight` click body: sets `#:~:text=<encoded>` on a copy of the
/// page URL and returns the resulting href for the clipboard writer.
/// `new URL` throwing on a malformed URL yields `None` (the entry does nothing).
pub fn copy_highlight_url(page_url: &str, highlight: &str) -> Option<String> {
    let mut url = url::Url::parse(page_url).ok()?;
    let collapsed = collapse_js_whitespace(highlight);
    let encoded = encode_uri_component(&collapsed).replace('-', "%2D");
    url.set_fragment(Some(&format!(":~:text={encoded}")));
    Some(url.as_str().to_string())
}

/// `writeClipboardText`: `clipboard.writeText` and a `.catch` that logs the
/// failure (`log.warn('[kimi-desktop] clipboard write failed: …')`).
pub fn write_clipboard_text(clipboard: &dyn ClipboardWriter, text: &str) {
    if let Err(error) = clipboard.write_text(text) {
        clipboard.warn(&format!("[kimi-desktop] clipboard write failed: {error}"));
    }
}

pub fn browser_menu_template(
    info: &BrowserContextInfo,
    locale: Locale,
    clipboard: Rc<dyn ClipboardWriter>,
    inspect_element: ContextMenuClick,
    annotate_element: Option<ContextMenuClick>,
    open_link: Option<Rc<dyn Fn(&str, LinkTarget)>>,
) -> Vec<ContextMenuItem> {
    browser_menu_template_for_platform(info, locale, clipboard, inspect_element, annotate_element, open_link, cfg!(target_os = "macos"))
}

/// `browserMenuTemplate` with the `process.platform === 'darwin'` check made
/// injectable so the Services entry is testable off macOS.
pub fn browser_menu_template_for_platform(
    info: &BrowserContextInfo,
    locale: Locale,
    clipboard: Rc<dyn ClipboardWriter>,
    inspect_element: ContextMenuClick,
    annotate_element: Option<ContextMenuClick>,
    open_link: Option<Rc<dyn Fn(&str, LinkTarget)>>,
    is_mac: bool,
) -> Vec<ContextMenuItem> {
    let strings = context_menu_strings(locale);
    let link = info.linkURL.as_deref().filter(|link| !link.is_empty());
    let web = link.is_some_and(has_http_scheme);
    let local_file_link = link.is_some_and(has_file_scheme) && info.pageURL.as_deref().is_some_and(has_file_scheme);
    let highlight = trim_js_whitespace(&info.selectionText).to_string();
    let mut items: Vec<ContextMenuItem> = Vec::new();
    if let Some(link) = link {
        let tab_click: ContextMenuClick = match open_link.clone() {
            Some(open) => {
                let link = link.to_string();
                Rc::new(move || {
                    let open: &dyn Fn(&str, LinkTarget) = &*open;
                    open(&link, LinkTarget::Tab)
                })
            }
            None => noop_click(),
        };
        items.push(ContextMenuItem::item(strings.openLinkTab.clone(), (web || local_file_link) && open_link.is_some(), tab_click));
        let window_click: ContextMenuClick = match open_link.clone() {
            Some(open) => {
                let link = link.to_string();
                Rc::new(move || {
                    let open: &dyn Fn(&str, LinkTarget) = &*open;
                    open(&link, LinkTarget::Window)
                })
            }
            None => noop_click(),
        };
        items.push(ContextMenuItem::item(strings.openLinkWindow.clone(), web && open_link.is_some(), window_click));
        let copy_link_click: ContextMenuClick = {
            let clipboard = clipboard.clone();
            let link = link.to_string();
            Rc::new(move || write_clipboard_text(&*clipboard, &link))
        };
        items.push(ContextMenuItem::plain(strings.copyLink.clone(), copy_link_click));
        items.push(ContextMenuItem::separator());
    }
    items.push(ContextMenuItem::role(
        ContextMenuRole::Copy,
        if locale == Locale::Zh { "复制".to_string() } else { strings.copy.clone() },
        Some(info.editFlags.canCopy || !info.selectionText.is_empty()),
    ));
    items.push(ContextMenuItem::role(
        ContextMenuRole::Paste,
        strings.paste.clone(),
        Some(info.isEditable && info.editFlags.canPaste),
    ));
    items.push(ContextMenuItem::separator());
    items.push(ContextMenuItem::annotate(strings.annotateElement.clone(), annotate_element));
    items.push(ContextMenuItem::plain(strings.inspectElement.clone(), inspect_element));
    if !highlight.is_empty() {
        if let Some(page_url) = info.pageURL.as_deref().filter(|url| page_url_supports_highlight(url)) {
            let page_url = page_url.to_string();
            let click: ContextMenuClick = {
                let clipboard = clipboard.clone();
                Rc::new(move || {
                    if let Some(href) = copy_highlight_url(&page_url, &highlight) {
                        write_clipboard_text(&*clipboard, &href);
                    }
                })
            };
            items.push(ContextMenuItem::plain(strings.copyHighlight.clone(), click));
        }
    }
    if is_mac {
        items.push(ContextMenuItem::separator());
        items.push(ContextMenuItem::services(strings.services.clone()));
    }
    items
}

/// `[{ role: 'copy', label: strings.copy }]` and the macOS Look Up entry.
pub fn selection_menu_template(
    selection_text: &str,
    locale: Locale,
    is_mac: bool,
    show_definition: ContextMenuClick,
) -> Vec<ContextMenuItem> {
    let strings = context_menu_strings(locale);
    let mut items = vec![ContextMenuItem::role(ContextMenuRole::Copy, strings.copy.clone(), None)];
    if is_mac {
        items.push(ContextMenuItem::separator());
        items.push(ContextMenuItem::plain(
            replace_first(&strings.lookUp, "{selection}", &selection_preview(selection_text)),
            show_definition,
        ));
    }
    items
}

pub fn editable_menu_template(
    info: &EditableContextInfo,
    locale: Locale,
    is_mac: bool,
    show_definition: ContextMenuClick,
    forward_edit: Rc<dyn Fn(EditCommand)>,
) -> Vec<ContextMenuItem> {
    let strings = context_menu_strings(locale);
    let has_selection = !trim_js_whitespace(&info.selectionText).is_empty();
    let mut items: Vec<ContextMenuItem> = Vec::new();
    if is_mac {
        items.push(ContextMenuItem::item(
            replace_first(&strings.lookUp, "{selection}", &selection_preview(&info.selectionText)),
            has_selection,
            show_definition,
        ));
        items.push(ContextMenuItem::separator());
    }
    let undo_click: ContextMenuClick = {
        let forward_edit = forward_edit.clone();
        Rc::new(move || {
            let forward_edit: &dyn Fn(EditCommand) = &*forward_edit;
            forward_edit(EditCommand::Undo)
        })
    };
    let redo_click: ContextMenuClick = {
        let forward_edit = forward_edit.clone();
        Rc::new(move || {
            let forward_edit: &dyn Fn(EditCommand) = &*forward_edit;
            forward_edit(EditCommand::Redo)
        })
    };
    items.push(ContextMenuItem::item(strings.undo.clone(), true, undo_click));
    items.push(ContextMenuItem::item(strings.redo.clone(), true, redo_click));
    items.push(ContextMenuItem::separator());
    items.push(ContextMenuItem::role(ContextMenuRole::Cut, strings.cut.clone(), Some(info.editFlags.canCut)));
    items.push(ContextMenuItem::role(ContextMenuRole::Copy, strings.copy.clone(), Some(info.editFlags.canCopy)));
    items.push(ContextMenuItem::role(ContextMenuRole::Paste, strings.paste.clone(), Some(info.editFlags.canPaste)));
    if is_mac {
        items.push(ContextMenuItem::role(
            ContextMenuRole::PasteAndMatchStyle,
            strings.pasteAndMatchStyle.clone(),
            Some(info.editFlags.canPaste),
        ));
    }
    items.push(ContextMenuItem::separator());
    items.push(ContextMenuItem::role(ContextMenuRole::SelectAll, strings.selectAll.clone(), Some(info.editFlags.canSelectAll)));
    items
}

/// The slice of a `WebContents` the installers use.
pub trait ContextMenuContents {
    fn is_destroyed(&self) -> bool;
    fn show_definition_for_selection(&self);
    /// `contents.send(IPC.menuAction, payload)`.
    fn send(&self, channel: &str, payload: &str);
    fn inspect_element(&self, x: i64, y: i64);
}

/// The window-level host: `BaseWindow.getFocusedWindow() !== null` and the
/// popup of a built template.
pub trait ContextMenuHost {
    fn focused_window_present(&self) -> bool;
    fn popup(&self, template: Vec<ContextMenuItem>);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopContextMenuHost {
    pub focused: bool,
    pub last_template: std::sync::Arc<std::sync::Mutex<Vec<ContextMenuItem>>>,
}

impl ContextMenuHost for DesktopContextMenuHost {
    fn focused_window_present(&self) -> bool { self.focused }
    fn popup(&self, template: Vec<ContextMenuItem>) {
        if let Ok(mut slot) = self.last_template.lock() {
            *slot = template;
        }
    }
}

/// `clipboard` plus the module-level `log.warn` used by `writeClipboardText`.
pub trait ClipboardWriter {
    fn write_text(&self, text: &str) -> Result<(), String>;
    fn warn(&self, message: &str);
}

/// `showSelectionContextMenu(contents, selectionText)`: only a non-blank
/// string selection on a live contents pops the menu.
pub fn show_selection_context_menu(
    contents: Rc<dyn ContextMenuContents>,
    selection_text: Option<&Value>,
    locale_source: Option<&dyn AppLocaleSource>,
    is_mac: bool,
    host: &dyn ContextMenuHost,
) {
    let Some(selection_text) = selection_text.and_then(Value::as_str) else {
        return;
    };
    if trim_js_whitespace(selection_text).is_empty() || contents.is_destroyed() {
        return;
    }
    let show_definition: ContextMenuClick = {
        let contents = contents.clone();
        Rc::new(move || {
            if !contents.is_destroyed() {
                contents.show_definition_for_selection();
            }
        })
    };
    let template = selection_menu_template(
        selection_text,
        effective_context_menu_locale(locale_source),
        is_mac,
        show_definition,
    );
    host.popup(template);
}

/// `installEditableContextMenu(contents)`: the `context-menu` listener shows
/// the editable template only for editable, live contents.
pub fn install_editable_context_menu(
    contents: Rc<dyn ContextMenuContents>,
    locale_source: Option<Rc<dyn AppLocaleSource>>,
    is_mac: bool,
    host: Rc<dyn ContextMenuHost>,
) -> Rc<dyn Fn(&EditableContextInfo)> {
    Rc::new(move |params: &EditableContextInfo| {
        if !params.isEditable || contents.is_destroyed() {
            return;
        }
        let show_definition: ContextMenuClick = {
            let contents = contents.clone();
            Rc::new(move || {
                if !contents.is_destroyed() {
                    contents.show_definition_for_selection();
                }
            })
        };
        let forward_edit: Rc<dyn Fn(EditCommand)> = {
            let contents = contents.clone();
            Rc::new(move |command: EditCommand| {
                if !contents.is_destroyed() {
                    let command = match command {
                        EditCommand::Undo => "undo",
                        EditCommand::Redo => "redo",
                    };
                    contents.send(MENUACTION, command);
                }
            })
        };
        let template = editable_menu_template(
            params,
            effective_context_menu_locale(locale_source.as_deref()),
            is_mac,
            show_definition,
            forward_edit,
        );
        host.popup(template);
    })
}

/// `installBrowserContextMenu(contents, isVisible = () => true,
/// prepareAnnotation?, openLink?)`.
///
/// Each event bumps the revision; a stale result no longer pops the menu and a
/// `prepareAnnotation` rejection falls back to showing it without the
/// annotation entry. `prepareAnnotation` is modelled synchronously: the
/// revision re-check keeps the stale-result decision of the async TS flow.
pub fn install_browser_context_menu(
    contents: Rc<dyn ContextMenuContents>,
    is_visible: Option<Rc<dyn Fn() -> bool>>,
    prepare_annotation: Option<Rc<dyn Fn() -> Result<Option<ContextMenuClick>, String>>>,
    open_link: Option<Rc<dyn Fn(&str, LinkTarget)>>,
    locale_source: Option<Rc<dyn AppLocaleSource>>,
    clipboard: Rc<dyn ClipboardWriter>,
    host: Rc<dyn ContextMenuHost>,
) -> Rc<dyn Fn(&BrowserContextInfo)> {
    let is_visible: Rc<dyn Fn() -> bool> = is_visible.unwrap_or_else(|| Rc::new(|| true));
    let revision = Rc::new(RefCell::new(0u64));
    Rc::new(move |params: &BrowserContextInfo| {
        if contents.is_destroyed() || !is_visible() || !host.focused_window_present() {
            return;
        }
        let current = {
            let mut revision = revision.borrow_mut();
            *revision += 1;
            *revision
        };
        let show = |annotate: Option<ContextMenuClick>| {
            if current != *revision.borrow() || contents.is_destroyed() || !is_visible() || !host.focused_window_present() {
                return;
            }
            let inspect_element: ContextMenuClick = {
                let contents = contents.clone();
                let x = params.x;
                let y = params.y;
                Rc::new(move || {
                    if !contents.is_destroyed() {
                        contents.inspect_element(x, y);
                    }
                })
            };
            let template = browser_menu_template(
                params,
                effective_context_menu_locale(locale_source.as_deref()),
                clipboard.clone(),
                inspect_element,
                annotate,
                open_link.clone(),
            );
            host.popup(template);
        };
        match &prepare_annotation {
            None => show(None),
            Some(prepare) => match prepare() {
                Ok(annotate) => show(annotate),
                Err(_) => show(None),
            },
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct FakeContents {
        destroyed: Cell<bool>,
        definition_calls: Cell<u32>,
        sent: RefCell<Vec<(String, String)>>,
        inspected: RefCell<Vec<(i64, i64)>>,
    }

    impl ContextMenuContents for FakeContents {
        fn is_destroyed(&self) -> bool {
            self.destroyed.get()
        }
        fn show_definition_for_selection(&self) {
            self.definition_calls.set(self.definition_calls.get() + 1);
        }
        fn send(&self, channel: &str, payload: &str) {
            self.sent.borrow_mut().push((channel.to_string(), payload.to_string()));
        }
        fn inspect_element(&self, x: i64, y: i64) {
            self.inspected.borrow_mut().push((x, y));
        }
    }

    struct FakeHost {
        focused: Cell<bool>,
        popups: RefCell<Vec<Vec<ContextMenuItem>>>,
    }

    impl Default for FakeHost {
        fn default() -> Self {
            Self { focused: Cell::new(true), popups: RefCell::new(Vec::new()) }
        }
    }

    impl ContextMenuHost for FakeHost {
        fn focused_window_present(&self) -> bool {
            self.focused.get()
        }
        fn popup(&self, template: Vec<ContextMenuItem>) {
            self.popups.borrow_mut().push(template);
        }
    }

    #[derive(Default)]
    struct FakeClipboard {
        written: RefCell<Vec<String>>,
        warnings: RefCell<Vec<String>>,
        fail: bool,
    }

    impl ClipboardWriter for FakeClipboard {
        fn write_text(&self, text: &str) -> Result<(), String> {
            if self.fail {
                Err("denied".into())
            } else {
                self.written.borrow_mut().push(text.to_string());
                Ok(())
            }
        }
        fn warn(&self, message: &str) {
            self.warnings.borrow_mut().push(message.to_string());
        }
    }

    struct FixedLocale(Option<String>);

    impl AppLocaleSource for FixedLocale {
        fn app_locale(&self) -> Option<String> {
            self.0.clone()
        }
    }

    fn base_browser() -> BrowserContextInfo {
        BrowserContextInfo {
            linkURL: None,
            pageURL: Some("https://example.test/page".into()),
            isEditable: false,
            selectionText: String::new(),
            x: 10,
            y: 20,
            editFlags: BrowserEditFlags { canCopy: false, canPaste: false },
        }
    }

    fn labels(items: &[ContextMenuItem]) -> Vec<Option<String>> {
        items.iter().map(|item| item.label.clone()).collect()
    }

    fn find<'a>(items: &'a [ContextMenuItem], label: &str) -> &'a ContextMenuItem {
        items.iter().find(|item| item.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("missing {label}"))
    }

    #[core::prelude::v1::test]
    fn resolves_effective_locale() {
        assert_eq!(resolve_context_menu_locale(None, Some("zh-CN")), Locale::Zh);
        assert_eq!(resolve_context_menu_locale(None, Some("ZH-hant")), Locale::Zh);
        assert_eq!(resolve_context_menu_locale(None, Some("en-US")), Locale::En);
        assert_eq!(resolve_context_menu_locale(None, None), Locale::En);
        assert_eq!(resolve_context_menu_locale(Some(Locale::En), Some("zh-CN")), Locale::En);
        assert_eq!(resolve_context_menu_locale(Some(Locale::Zh), None), Locale::Zh);
        let source = FixedLocale(Some("zh".into()));
        assert_eq!(effective_context_menu_locale(Some(&source)), Locale::Zh);
        assert_eq!(effective_context_menu_locale(None), Locale::En);
    }

    #[core::prelude::v1::test]
    fn previews_selection_by_grapheme_count() {
        assert_eq!(selection_preview("  a \n\t b  "), "a b");
        let short = "x".repeat(SELECTION_PREVIEW_MAX);
        assert_eq!(selection_preview(&short), short);
        let long = "y".repeat(SELECTION_PREVIEW_MAX + 1);
        assert_eq!(selection_preview(&long), format!("{}…", "y".repeat(SELECTION_PREVIEW_MAX)));
        let combining = "e\u{0301}".repeat(SELECTION_PREVIEW_MAX + 1);
        assert_eq!(selection_preview(&combining), format!("{}…", "e\u{0301}".repeat(SELECTION_PREVIEW_MAX)));
        assert_eq!(selection_preview("\u{a0}\u{feff}"), "");
    }

    #[core::prelude::v1::test]
    fn builds_highlight_url() {
        assert_eq!(
            copy_highlight_url("https://a.test/page?q=1", "two  words"),
            Some("https://a.test/page?q=1#:~:text=two%20words".to_string())
        );
        assert_eq!(copy_highlight_url("https://a.test/", "a-b"), Some("https://a.test/#:~:text=a%2Db".to_string()));
        assert_eq!(copy_highlight_url("not a url", "x"), None);
    }

    #[core::prelude::v1::test]
    fn browser_menu_orders_entries() {
        let info = BrowserContextInfo { selectionText: "hello".into(), ..base_browser() };
        let clipboard = Rc::new(FakeClipboard::default());
        let inspected = Rc::new(Cell::new(false));
        let inspect_click = {
            let inspected = inspected.clone();
            Rc::new(move || inspected.set(true))
        };
        let strings = context_menu_strings(Locale::En);
        let items = browser_menu_template(&info, Locale::En, clipboard.clone(), inspect_click, None, None);
        assert_eq!(
            labels(&items),
            vec![
                Some(strings.copy.clone()),
                Some(strings.paste.clone()),
                None,
                Some(strings.annotateElement.clone()),
                Some(strings.inspectElement.clone()),
                Some(strings.copyHighlight.clone()),
            ]
        );
        assert_eq!(find(&items, &strings.annotateElement).enabled, Some(false));
        assert_eq!(items[0].enabled, Some(true));
        assert_eq!(items[1].enabled, Some(false));
        find(&items, &strings.inspectElement).invoke();
        assert!(inspected.get());
        find(&items, &strings.copyHighlight).invoke();
        assert_eq!(*clipboard.written.borrow(), vec!["https://example.test/page#:~:text=hello".to_string()]);
    }

    #[core::prelude::v1::test]
    fn browser_menu_link_entries_follow_url_kind() {
        let web = BrowserContextInfo { linkURL: Some("HTTPS://a.test/x".into()), ..base_browser() };
        let opened: Rc<RefCell<Vec<(String, LinkTarget)>>> = Rc::new(RefCell::new(Vec::new()));
        let opened_sink = opened.clone();
        let open_link: Rc<dyn Fn(&str, LinkTarget)> = Rc::new(move |url: &str, target: LinkTarget| {
            opened_sink.borrow_mut().push((url.to_string(), target));
        });
        let strings = context_menu_strings(Locale::En);
        let clipboard = Rc::new(FakeClipboard::default());
        let items = browser_menu_template(&web, Locale::En, clipboard.clone(), noop_click(), None, Some(open_link.clone()));
        assert_eq!(items[1].label, Some(strings.openLinkWindow.clone()));
        find(&items, &strings.openLinkTab).invoke();
        find(&items, &strings.openLinkWindow).invoke();
        find(&items, &strings.copyLink).invoke();
        assert_eq!(
            *opened.borrow(),
            vec![
                ("HTTPS://a.test/x".to_string(), LinkTarget::Tab),
                ("HTTPS://a.test/x".to_string(), LinkTarget::Window),
            ]
        );
        assert_eq!(*clipboard.written.borrow(), vec!["HTTPS://a.test/x".to_string()]);

        // No opener: both link entries are disabled but still present.
        let items = browser_menu_template(&web, Locale::En, clipboard.clone(), noop_click(), None, None);
        assert_eq!(find(&items, &strings.openLinkTab).enabled, Some(false));
        assert_eq!(find(&items, &strings.openLinkWindow).enabled, Some(false));

        // A file link opens in a tab only, and only from a file page.
        let file_link = BrowserContextInfo {
            linkURL: Some("file:///tmp/a".into()),
            pageURL: Some("FILE:///tmp/b".into()),
            ..base_browser()
        };
        let items = browser_menu_template(&file_link, Locale::En, clipboard.clone(), noop_click(), None, Some(open_link.clone()));
        assert_eq!(find(&items, &strings.openLinkTab).enabled, Some(true));
        assert_eq!(find(&items, &strings.openLinkWindow).enabled, Some(false));
        let file_link_on_web = BrowserContextInfo { pageURL: Some("https://a.test".into()), ..file_link };
        let items = browser_menu_template(&file_link_on_web, Locale::En, clipboard, noop_click(), None, Some(open_link));
        assert_eq!(find(&items, &strings.openLinkTab).enabled, Some(false));
    }

    #[core::prelude::v1::test]
    fn browser_menu_reports_clipboard_failures() {
        let info = BrowserContextInfo { linkURL: Some("https://a.test/link".into()), ..base_browser() };
        let clipboard: Rc<FakeClipboard> = Rc::new(FakeClipboard { fail: true, ..Default::default() });
        let strings = context_menu_strings(Locale::En);
        let items = browser_menu_template(&info, Locale::En, clipboard.clone(), noop_click(), None, None);
        find(&items, &strings.copyLink).invoke();
        assert_eq!(*clipboard.warnings.borrow(), vec!["[kimi-desktop] clipboard write failed: denied".to_string()]);
    }

    #[core::prelude::v1::test]
    fn browser_menu_platform_entries() {
        let strings = context_menu_strings(Locale::En);
        let clipboard = Rc::new(FakeClipboard::default());
        let mac = browser_menu_template_for_platform(&base_browser(), Locale::En, clipboard.clone(), noop_click(), None, None, true);
        assert_eq!(mac.last().unwrap().role, Some(ContextMenuRole::Services));
        assert_eq!(mac.last().unwrap().submenu, Some(Vec::new()));
        let windows = browser_menu_template_for_platform(&base_browser(), Locale::En, clipboard, noop_click(), None, None, false);
        assert!(!windows.iter().any(|item| item.role == Some(ContextMenuRole::Services)));

        // about:blank has no copy-highlight entry even with a selection.
        let blank = BrowserContextInfo { pageURL: Some("about:blank".into()), selectionText: "x".into(), ..base_browser() };
        let items = browser_menu_template_for_platform(&blank, Locale::En, Rc::new(FakeClipboard::default()), noop_click(), None, None, false);
        assert!(!items.iter().any(|item| item.label.as_deref() == Some(strings.copyHighlight.as_str())));
    }

    #[core::prelude::v1::test]
    fn browser_menu_copy_enabled_and_zh_label() {
        let info = BrowserContextInfo { selectionText: "x".into(), ..base_browser() };
        let items = browser_menu_template(&info, Locale::Zh, Rc::new(FakeClipboard::default()), noop_click(), None, None);
        let copy = items.iter().find(|item| item.role == Some(ContextMenuRole::Copy)).unwrap();
        assert_eq!(copy.label.as_deref(), Some("复制"));
        assert_eq!(copy.enabled, Some(true));
        let editable = BrowserContextInfo {
            isEditable: true,
            editFlags: BrowserEditFlags { canPaste: true, ..Default::default() },
            ..base_browser()
        };
        let items = browser_menu_template(&editable, Locale::En, Rc::new(FakeClipboard::default()), noop_click(), None, None);
        let paste = items.iter().find(|item| item.role == Some(ContextMenuRole::Paste)).unwrap();
        assert_eq!(paste.enabled, Some(true));
    }

    #[core::prelude::v1::test]
    fn editable_menu_shapes() {
        let info = EditableContextInfo {
            isEditable: true,
            selectionText: "selected text".into(),
            editFlags: EditableEditFlags { canUndo: true, canCut: true, canCopy: true, canPaste: true, canSelectAll: true, ..Default::default() },
        };
        let forwarded = Rc::new(RefCell::new(Vec::new()));
        let forwarded_sink = forwarded.clone();
        let forward_edit: Rc<dyn Fn(EditCommand)> = Rc::new(move |command| forwarded_sink.borrow_mut().push(command));
        let strings = context_menu_strings(Locale::En);
        let mac = editable_menu_template(&info, Locale::En, true, noop_click(), forward_edit.clone());
        assert_eq!(mac[0].label, Some(strings.lookUp.replace("{selection}", "selected text")));
        assert_eq!(mac[0].enabled, Some(true));
        assert!(mac.iter().any(|item| item.role == Some(ContextMenuRole::PasteAndMatchStyle)));
        find(&mac, &strings.undo).invoke();
        find(&mac, &strings.redo).invoke();
        assert_eq!(*forwarded.borrow(), vec![EditCommand::Undo, EditCommand::Redo]);

        let windows = editable_menu_template(&info, Locale::En, false, noop_click(), forward_edit);
        assert_eq!(windows[0].label, Some(strings.undo.clone()));
        assert!(!windows.iter().any(|item| item.role == Some(ContextMenuRole::PasteAndMatchStyle)));

        let empty = EditableContextInfo::default();
        let mac = editable_menu_template(&empty, Locale::En, true, noop_click(), Rc::new(|_: EditCommand| {}) as Rc<dyn Fn(EditCommand)>);
        assert_eq!(mac[0].enabled, Some(false));
    }

    #[core::prelude::v1::test]
    fn selection_menu_shapes() {
        let strings = context_menu_strings(Locale::En);
        let mac = selection_menu_template("pick me", Locale::En, true, noop_click());
        assert_eq!(mac.len(), 3);
        assert_eq!(mac[0].role, Some(ContextMenuRole::Copy));
        assert_eq!(mac[2].label, Some(strings.lookUp.replace("{selection}", "pick me")));
        let windows = selection_menu_template("pick me", Locale::Zh, false, noop_click());
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].label.as_deref(), Some("拷贝"));
    }

    #[core::prelude::v1::test]
    fn selection_context_menu_guards_and_definition() {
        let host = FakeHost::default();
        let contents = Rc::new(FakeContents::default());
        show_selection_context_menu(contents.clone(), None, None, true, &host);
        show_selection_context_menu(contents.clone(), Some(&Value::Number(1.into())), None, true, &host);
        show_selection_context_menu(contents.clone(), Some(&Value::String(" \n ".into())), None, true, &host);
        contents.destroyed.set(true);
        show_selection_context_menu(contents.clone(), Some(&Value::String("x".into())), None, true, &host);
        assert!(host.popups.borrow().is_empty());
        contents.destroyed.set(false);
        show_selection_context_menu(contents.clone(), Some(&Value::String("x".into())), None, true, &host);
        assert_eq!(host.popups.borrow().len(), 1);
        let template = host.popups.borrow()[0].clone();
        template[2].invoke();
        assert_eq!(contents.definition_calls.get(), 1);
        contents.destroyed.set(true);
        template[2].invoke();
        assert_eq!(contents.definition_calls.get(), 1);
    }

    #[core::prelude::v1::test]
    fn editable_installer_guards_and_actions() {
        let contents = Rc::new(FakeContents::default());
        let host = Rc::new(FakeHost::default());
        let listener = install_editable_context_menu(contents.clone(), None, false, host.clone());
        listener(&EditableContextInfo { isEditable: false, ..Default::default() });
        assert!(host.popups.borrow().is_empty());
        listener(&EditableContextInfo { isEditable: true, ..Default::default() });
        assert_eq!(host.popups.borrow().len(), 1);
        let template = host.popups.borrow()[0].clone();
        find(&template, "Undo").invoke();
        find(&template, "Redo").invoke();
        assert_eq!(
            *contents.sent.borrow(),
            vec![(MENUACTION.to_string(), "undo".to_string()), (MENUACTION.to_string(), "redo".to_string())]
        );
        contents.destroyed.set(true);
        listener(&EditableContextInfo { isEditable: true, ..Default::default() });
        assert_eq!(host.popups.borrow().len(), 1);
        find(&template, "Undo").invoke();
        assert_eq!(contents.sent.borrow().len(), 2);
    }

    #[core::prelude::v1::test]
    fn browser_installer_guards_and_inspect() {
        let contents = Rc::new(FakeContents::default());
        let host = Rc::new(FakeHost::default());
        let visible = Rc::new(Cell::new(true));
        let visible_fn = visible.clone();
        let is_visible: Rc<dyn Fn() -> bool> = Rc::new(move || visible_fn.get());
        let prepare_calls = Rc::new(Cell::new(0));
        let prepare_calls_sink = prepare_calls.clone();
        let prepare: Rc<dyn Fn() -> Result<Option<ContextMenuClick>, String>> = Rc::new(move || {
            prepare_calls_sink.set(prepare_calls_sink.get() + 1);
            Ok(None)
        });
        let clipboard = Rc::new(FakeClipboard::default());
        let handler = install_browser_context_menu(contents.clone(), Some(is_visible), Some(prepare), None, None, clipboard, host.clone());
        handler(&base_browser());
        assert_eq!(prepare_calls.get(), 1);
        assert_eq!(host.popups.borrow().len(), 1);

        // Hidden, unfocused or destroyed contents skip the prepare and popup.
        visible.set(false);
        handler(&base_browser());
        assert_eq!(prepare_calls.get(), 1);
        visible.set(true);
        host.focused.set(false);
        handler(&base_browser());
        assert_eq!(prepare_calls.get(), 1);
        host.focused.set(true);
        contents.destroyed.set(true);
        handler(&base_browser());
        assert_eq!(prepare_calls.get(), 1);
        assert_eq!(host.popups.borrow().len(), 1);

        // Inspect keeps the event coordinates and re-checks destruction.
        contents.destroyed.set(false);
        handler(&base_browser());
        let template = host.popups.borrow().last().unwrap().clone();
        find(&template, &context_menu_strings(Locale::En).inspectElement).invoke();
        assert_eq!(*contents.inspected.borrow(), vec![(10, 20)]);
    }

    #[core::prelude::v1::test]
    fn browser_installer_annotation_result_and_fallback() {
        let contents = Rc::new(FakeContents::default());
        let visible: Rc<dyn Fn() -> bool> = Rc::new(|| true);
        let strings = context_menu_strings(Locale::En);
        let clipboard = Rc::new(FakeClipboard::default());

        let host = Rc::new(FakeHost::default());
        let annotate: ContextMenuClick = Rc::new(|| {});
        let prepare: Rc<dyn Fn() -> Result<Option<ContextMenuClick>, String>> = Rc::new(move || Ok(Some(annotate.clone())));
        let handler = install_browser_context_menu(contents.clone(), Some(visible.clone()), Some(prepare), None, None, clipboard.clone(), host.clone());
        handler(&base_browser());
        assert_eq!(find(&host.popups.borrow()[0], &strings.annotateElement).enabled, Some(true));

        let host = Rc::new(FakeHost::default());
        let prepare: Rc<dyn Fn() -> Result<Option<ContextMenuClick>, String>> = Rc::new(|| Err("boom".into()));
        let handler = install_browser_context_menu(contents, Some(visible), Some(prepare), None, None, clipboard, host.clone());
        handler(&base_browser());
        assert_eq!(find(&host.popups.borrow()[0], &strings.annotateElement).enabled, Some(false));
    }

    #[core::prelude::v1::test]
    fn browser_installer_drops_stale_async_result() {
        let contents = Rc::new(FakeContents::default());
        let host = Rc::new(FakeHost::default());
        let visible: Rc<dyn Fn() -> bool> = Rc::new(|| true);
        let clipboard = Rc::new(FakeClipboard::default());
        let slot: Rc<RefCell<Option<Rc<dyn Fn(&BrowserContextInfo)>>>> = Rc::new(RefCell::new(None));
        let slot_in_prepare = slot.clone();
        // A second event arrives while the first one's annotation is pending.
        let prepare: Rc<dyn Fn() -> Result<Option<ContextMenuClick>, String>> = Rc::new(move || {
            let inner = slot_in_prepare.borrow().clone();
            if let Some(inner) = inner {
                *slot_in_prepare.borrow_mut() = None;
                inner(&base_browser());
            }
            Ok(None)
        });
        let handler = install_browser_context_menu(contents, Some(visible), Some(prepare), None, None, clipboard, host.clone());
        *slot.borrow_mut() = Some(handler.clone());
        handler(&base_browser());
        // Only the newer event pops; the stale one is dropped by the revision guard.
        assert_eq!(host.popups.borrow().len(), 1);
    }
}
