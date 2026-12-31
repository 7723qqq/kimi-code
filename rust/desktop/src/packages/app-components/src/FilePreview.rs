//! Port of `packages/app-components/src/FilePreview.vue` (969 lines).
//!
//! Full state and interaction model: content-kind classification, base64/text
//! decoding, JSON formatting, CSV parsing, markdown link/image resolution,
//! HTML srcdoc sandboxing, image and PDF source resolution, view-mode toggles,
//! line scrolling geometry, menu lifecycle and copied-path feedback.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::{
    FileData, FilePreviewRequest,
};
use crate::packages::app_components::src::lib::display_path::strip_leading_slash;
use crate::packages::app_core::src::lib::file_type_icon::fileTypeIcon;
use crate::packages::app_core::src::lib::path_dirname::path_dirname;
use crate::packages::app_core::src::lib::pure_preview::is_office_document_path;
use crate::packages::app_core::src::lib::resolve_relative_path::resolve_relative_path;
use crate::packages::app_core::src::lib::session_route::encode_uri_component;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/FilePreview.vue";
pub const TS_LINES: usize = 969;

pub const TS_FUNCTIONS: &[&str] = &[
    "resolveImageSrc",
    "resolveMarkdownImage",
    "resolveMarkdownLinkDir",
    "resolveMarkdownFileTarget",
    "handleMarkdownOpenFile",
    "contentKind",
    "decodeBase64Utf8",
    "decodedContent",
    "prettyJson",
    "lines",
    "sourceText",
    "jsonReformatted",
    "virtualizeCode",
    "highlightPath",
    "scrollToLine",
    "lineClass",
    "formatSize",
    "copyPath",
    "showWrapToggle",
    "setHtmlMode",
    "setMarkdownMode",
    "setImageFit",
    "imageSrc",
    "imageVisible",
    "revokePdfObjectUrl",
    "base64ToBlob",
    "appendParams",
    "htmlSrcdoc",
    "parseCsvDocument",
    "csvRows",
    "fileTitle",
    "openTargetPath",
    "canOpenInDefaultApp",
    "unsupportedFileIsImage",
    "openInDefaultApp",
    "hasMenuItems",
    "onMenuDocClick",
    "onMenuScrollResize",
    "onMenuDocKeydown",
    "openMenu",
    "closeMenu",
    "menuOpenExternal",
    "menuCopyContent",
    "menuDownload",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn file_preview_el(title: &str, content: &str, th: Theme) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(th.bg)
        .child(
            div()
                .border_b(px(1.))
                .border_color(th.line)
                .px(px(12.))
                .py(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .truncate()
                .child(title.to_string()),
        )
        .child(
            div()
                .flex_1()
                .p(px(12.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(content.to_string()),
        )
}

pub const CSV_MAX_ROWS: usize = 200;
pub const PDF_VIEWER_PARAMS: &str = "#toolbar=0&navpanes=0";
pub const PDF_DATA_URI_MAX_LENGTH: usize = 1_500_000;
pub const COPIED_PATH_DURATION_MS: f64 = 1400.0;
pub const MENU_GAP_PX: f64 = 4.0;
pub const MENU_MARGIN_PX: f64 = 8.0;
pub const HTML_CSP: &str = "default-src 'none'; img-src data: blob:; style-src 'unsafe-inline'; font-src data:;";

pub fn content_kind(path: &str, mime: &str, lang: &str, is_binary: bool) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if mime == "text/markdown" || lang == "markdown" || lang == "md" || lower.ends_with(".mdx") {
        return "markdown";
    }
    if mime == "application/json" || lang == "json" {
        return "json";
    }
    if mime == "text/html"
        || lang == "html"
        || lower.ends_with(".html")
        || lower.ends_with(".htm")
    {
        return "html";
    }
    if mime == "application/pdf" || lower.ends_with(".pdf") {
        return "pdf";
    }
    if mime == "text/csv" || lang == "csv" || lower.ends_with(".csv") {
        return "csv";
    }
    if mime.starts_with("image/") {
        return "image";
    }
    if is_binary {
        return "binary";
    }
    if mime.starts_with("text/") || !lang.is_empty() {
        "text"
    } else {
        "binary"
    }
}

pub fn file_content_kind(file: Option<&FileData>) -> &'static str {
    match file {
        Some(file) => content_kind(&file.path, &file.mime, &file.languageId, file.isBinary),
        None => "binary",
    }
}

pub fn is_absolute_image_src(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || src.starts_with('/')
        || src.starts_with("\\\\")
        || is_windows_drive_path(src)
}

fn is_windows_drive_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

fn is_protocol_image_src(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
}

pub fn resolve_image_src(src: &str, file_path: &str) -> String {
    if is_protocol_image_src(src) || is_absolute_image_src(src) {
        return src.to_string();
    }
    let base = path_dirname(file_path);
    if base.is_empty() {
        return src.to_string();
    }
    resolve_relative_path(src, &base)
}

pub fn resolve_markdown_image(src: &str, file_path: &str) -> String {
    resolve_image_src(src, file_path)
}

pub fn resolve_markdown_image_with_parent(
    src: &str,
    file_path: &str,
    parent_resolve: Option<&dyn Fn(&str) -> String>,
) -> String {
    let resolved = resolve_image_src(src, file_path);
    match parent_resolve {
        Some(parent) => parent(&resolved),
        None => resolved,
    }
}

pub fn resolve_markdown_link_dir(href: &str, file_path: &str) -> String {
    if href == "~"
        || href.starts_with("~/")
        || href.starts_with('/')
        || is_windows_drive_path(href)
        || href.starts_with("\\\\")
    {
        return href.to_string();
    }
    let base = path_dirname(file_path);
    resolve_relative_path(href, &base)
}

pub fn resolve_markdown_file_target(
    path: &str,
    line: Option<f64>,
    file_path: &str,
) -> FilePreviewRequest {
    let resolved = resolve_markdown_link_dir(path, file_path);
    FilePreviewRequest {
        path: resolved,
        line: line.unwrap_or(0.0),
        content: String::new(),
        urlSuffix: String::new(),
        assumed: false,
    }
}

pub fn decode_base64_bytes(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    let mut padding = 0usize;
    for byte in input.bytes() {
        if byte == b'=' {
            padding += 1;
            if padding > 2 {
                return None;
            }
            continue;
        }
        if padding > 0 {
            return None;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    if bits >= 6 {
        return None;
    }
    Some(out)
}

pub fn decode_base64_utf8(input: &str) -> Option<String> {
    let bytes = decode_base64_bytes(input)?;
    Some(String::from_utf8_lossy(&bytes).to_string())
}

pub fn decoded_content(file: Option<&FileData>) -> String {
    let Some(file) = file else {
        return String::new();
    };
    if file.encoding == "base64" {
        decode_base64_utf8(&file.content).unwrap_or_else(|| file.content.clone())
    } else {
        file.content.clone()
    }
}

pub fn pretty_json(kind: &str, decoded: &str) -> String {
    if kind != "json" {
        return String::new();
    }
    match serde_json::from_str::<Value>(decoded) {
        Ok(value) => serde_json::to_string_pretty(&value).unwrap_or_else(|_| decoded.to_string()),
        Err(_) => decoded.to_string(),
    }
}

pub fn source_text_for(file: Option<&FileData>, kind: &str, decoded: &str, pretty: &str) -> String {
    if file.is_none() {
        return String::new();
    }
    if kind == "json" {
        pretty.to_string()
    } else {
        decoded.to_string()
    }
}

pub fn split_preview_lines(source: &str) -> Vec<String> {
    source.split('\n').map(str::to_string).collect()
}

pub fn virtualize_code(source_len_chars: usize, max_highlight_chars: usize) -> bool {
    source_len_chars > max_highlight_chars
}

pub fn highlight_path_for(
    file: Option<&FileData>,
    source_len_chars: usize,
    max_highlight_chars: usize,
) -> Option<String> {
    file.filter(|_| source_len_chars <= max_highlight_chars)
        .map(|file| file.path.clone())
}

pub fn format_size(bytes: f64) -> String {
    if bytes < 1024.0 {
        format!("{} B", bytes.trunc() as i64)
    } else if bytes < 1024.0 * 1024.0 {
        format!("{:.1} KB", bytes / 1024.0)
    } else {
        format!("{:.1} MB", bytes / (1024.0 * 1024.0))
    }
}

pub fn html_srcdoc(file: Option<&FileData>) -> String {
    let Some(_) = file else {
        return String::new();
    };
    [
        "<!doctype html>",
        "<meta charset=\"utf-8\">",
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data: blob:; style-src 'unsafe-inline'; font-src data:;\">",
        decoded_content(file).as_str(),
    ]
    .concat()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CsvParseResult {
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub truncated: bool,
}

pub fn parse_csv_document(text: &str, max_rows: usize) -> CsvParseResult {
    let chars: Vec<char> = text.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut total_rows = 0usize;

    let push_row = |rows: &mut Vec<Vec<String>>, row: &mut Vec<String>, total: &mut usize| {
        *total += 1;
        if rows.len() < max_rows {
            rows.push(std::mem::take(row));
        } else {
            row.clear();
        }
    };

    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if quoted {
            if ch == '"' && chars.get(i + 1) == Some(&'"') {
                cell.push('"');
                i += 1;
            } else if ch == '"' {
                quoted = false;
            } else {
                cell.push(ch);
            }
            i += 1;
            continue;
        }
        if ch == '"' && cell.is_empty() {
            quoted = true;
        } else if ch == ',' {
            row.push(std::mem::take(&mut cell));
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.get(i + 1) == Some(&'\n') {
                i += 1;
            }
            row.push(std::mem::take(&mut cell));
            push_row(&mut rows, &mut row, &mut total_rows);
        } else {
            cell.push(ch);
        }
        i += 1;
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        push_row(&mut rows, &mut row, &mut total_rows);
    }
    CsvParseResult {
        rows,
        total_rows,
        truncated: total_rows > max_rows,
    }
}

pub fn file_title(display_path: Option<&str>, file: Option<&FileData>) -> String {
    let path = display_path
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| file.map(|f| f.path.clone()))
        .unwrap_or_default();
    strip_leading_slash(&path)
}

pub fn open_target_path(display_path: Option<&str>, file: Option<&FileData>) -> String {
    display_path
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| file.map(|f| f.path.clone()))
        .unwrap_or_default()
}

pub fn can_open_in_default_app(
    has_open_with_default_app: bool,
    target_path: &str,
) -> bool {
    has_open_with_default_app && is_office_document_path(target_path)
}

pub fn unsupported_file_is_image(target_path: &str) -> bool {
    fileTypeIcon(target_path) == "ft-image"
}

pub fn image_src_for(
    file: Option<&FileData>,
    media_url: Option<&str>,
    kind: &str,
) -> Option<String> {
    let file = file?;
    if kind != "image" {
        return None;
    }
    if let Some(media) = media_url.filter(|url| !url.is_empty()) {
        return Some(media.to_string());
    }
    if file.encoding == "base64" && !file.content.is_empty() {
        return Some(format!("data:{};base64,{}", file.mime, file.content));
    }
    if file.mime == "image/svg+xml" && file.encoding != "base64" {
        return Some(format!(
            "data:{};charset=utf-8,{}",
            file.mime,
            encode_uri_component(&file.content)
        ));
    }
    None
}

pub fn append_pdf_viewer_params(url: &str) -> String {
    if url.contains('#') {
        url.to_string()
    } else {
        format!("{url}{PDF_VIEWER_PARAMS}")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfSourceResolution {
    pub src: Option<String>,
    pub creates_object_url: bool,
}

pub fn resolve_pdf_source(
    file: Option<&FileData>,
    kind: &str,
    media_url: Option<&str>,
    download_url: Option<&str>,
) -> PdfSourceResolution {
    let Some(file) = file else {
        return PdfSourceResolution::default();
    };
    if kind != "pdf" {
        return PdfSourceResolution::default();
    }
    if let Some(media) = media_url.filter(|url| !url.is_empty()) {
        return PdfSourceResolution {
            src: Some(append_pdf_viewer_params(media)),
            creates_object_url: false,
        };
    }
    if file.encoding == "base64" && !file.content.is_empty() {
        if decode_base64_bytes(&file.content).is_some() {
            return PdfSourceResolution {
                src: Some(append_pdf_viewer_params("blob:preview")),
                creates_object_url: true,
            };
        }
        if file.content.encode_utf16().count() <= PDF_DATA_URI_MAX_LENGTH {
            return PdfSourceResolution {
                src: Some(format!(
                    "data:application/pdf;base64,{}{}",
                    file.content, PDF_VIEWER_PARAMS
                )),
                creates_object_url: false,
            };
        }
        return PdfSourceResolution {
            src: download_url
                .filter(|url| !url.is_empty())
                .map(append_pdf_viewer_params),
            creates_object_url: false,
        };
    }
    PdfSourceResolution {
        src: download_url
            .filter(|url| !url.is_empty())
            .map(append_pdf_viewer_params),
        creates_object_url: false,
    }
}

pub fn has_menu_items(
    host_actions: bool,
    has_file: bool,
    file_is_binary: bool,
    kind: &str,
    has_download_url: bool,
) -> bool {
    host_actions
        || (has_file && !file_is_binary && kind != "image")
        || has_download_url
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilePreviewMenuPosition {
    pub top: i64,
    pub left: i64,
}

pub fn position_file_preview_menu(
    trigger: (f64, f64, f64, f64),
    menu_width: f64,
    menu_height: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> FilePreviewMenuPosition {
    let (_, trigger_top, trigger_right, trigger_bottom) = trigger;
    let mut top = trigger_bottom + MENU_GAP_PX;
    if top + menu_height > viewport_height - MENU_MARGIN_PX {
        top = MENU_MARGIN_PX.max(trigger_top - menu_height - MENU_GAP_PX);
    }
    let mut left = trigger_right - menu_width;
    if left < MENU_MARGIN_PX {
        left = MENU_MARGIN_PX;
    }
    FilePreviewMenuPosition {
        top: top.round() as i64,
        left: left.round() as i64,
    }
}

pub fn scroll_top_for_line(
    reset: bool,
    line_index_zero_based: usize,
    row_top: f64,
    body_top: f64,
    mut body_scroll_top: f64,
    body_client_height: f64,
    row_height: f64,
) -> f64 {
    if reset {
        body_scroll_top = 0.0;
    }
    let relative_top = row_top - body_top + body_scroll_top;
    relative_top - body_client_height / 2.0 + row_height / 2.0
}

pub fn resolve_markdown_image_payload(
    src: &str,
    file_path: &str,
    parent_resolve: Option<&dyn Fn(&str) -> String>,
) -> String {
    resolve_markdown_image_with_parent(src, file_path, parent_resolve)
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilePreviewEvent {
    Close,
    OpenExternal,
    Reveal,
    Refresh,
    ToggleTree,
    OpenFile(FilePreviewRequest),
    CopyPath(String),
    CopyContent(String),
    Download,
    OpenDefaultApp(String),
    OpenInService(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewMode {
    Preview,
    Source,
}

impl Default for PreviewMode {
    fn default() -> Self {
        Self::Preview
    }
}

impl PreviewMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Source => "source",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageFit {
    Fit,
    Actual,
}

impl Default for ImageFit {
    fn default() -> Self {
        Self::Fit
    }
}

#[derive(Clone, Debug)]
pub struct FilePreviewState {
    pub file: Option<FileData>,
    pub loading: bool,
    pub error: Option<String>,
    pub line: Option<f64>,
    pub download_url: Option<String>,
    pub media_url: Option<String>,
    pub display_path: Option<String>,
    pub closable: bool,
    pub external_actions: bool,
    pub assumed: bool,
    pub stale: bool,
    pub refreshing: bool,
    pub tree_available: bool,
    pub tree_open: bool,
    pub tree_position: Option<String>,
    pub html_mode: PreviewMode,
    pub markdown_mode: PreviewMode,
    pub image_fit: ImageFit,
    pub code_wrap: bool,
    pub copied_path: bool,
    pub copied_path_deadline: Option<f64>,
    pub image_failed: bool,
    pub last_image_src: Option<String>,
    pub last_content_kind: Option<&'static str>,
    pub menu_open: bool,
    pub menu_position: Option<FilePreviewMenuPosition>,
    pub pdf_object_url: bool,
    pub pdf_src: Option<String>,
    pub local_files: bool,
    pub has_open_with_default_app: bool,
    pub events: Vec<FilePreviewEvent>,
    pub warnings: Vec<String>,
    pub locale: Locale,
}

impl Default for FilePreviewState {
    fn default() -> Self {
        Self {
            file: None,
            loading: false,
            error: None,
            line: None,
            download_url: None,
            media_url: None,
            display_path: None,
            closable: false,
            external_actions: false,
            assumed: false,
            stale: false,
            refreshing: false,
            tree_available: false,
            tree_open: false,
            tree_position: None,
            html_mode: PreviewMode::Preview,
            markdown_mode: PreviewMode::Preview,
            image_fit: ImageFit::Fit,
            code_wrap: false,
            copied_path: false,
            copied_path_deadline: None,
            image_failed: false,
            last_image_src: None,
            last_content_kind: None,
            menu_open: false,
            menu_position: None,
            pdf_object_url: false,
            pdf_src: None,
            local_files: true,
            has_open_with_default_app: false,
            events: Vec::new(),
            warnings: Vec::new(),
            locale: Locale::En,
        }
    }
}

impl FilePreviewState {
    pub fn new(locale: Locale) -> Self {
        Self { locale, ..Self::default() }
    }

    pub fn sync_content_kind(&mut self) {
        let kind = file_content_kind(self.file.as_ref());
        if self.last_content_kind == Some(kind) {
            return;
        }
        self.last_content_kind = Some(kind);
        self.html_mode = if kind == "html" {
            PreviewMode::Preview
        } else {
            PreviewMode::Source
        };
        self.markdown_mode = PreviewMode::Preview;
        self.image_fit = ImageFit::Fit;
        self.code_wrap = false;
        self.sync_pdf_source();
    }

    pub fn content_kind(&self) -> &'static str {
        file_content_kind(self.file.as_ref())
    }

    pub fn decoded_content(&self) -> String {
        decoded_content(self.file.as_ref())
    }

    pub fn pretty_json(&self) -> String {
        if self.content_kind() != "json" {
            return String::new();
        }
        pretty_json("json", &self.decoded_content())
    }

    pub fn lines(&self) -> Vec<String> {
        if self.file.is_none() {
            return Vec::new();
        }
        let source = if self.content_kind() == "json" {
            self.pretty_json()
        } else {
            self.decoded_content()
        };
        split_preview_lines(&source)
    }

    pub fn source_text(&self) -> String {
        let decoded = self.decoded_content();
        source_text_for(
            self.file.as_ref(),
            self.content_kind(),
            &decoded,
            &self.pretty_json(),
        )
    }

    pub fn json_reformatted(&self) -> bool {
        self.content_kind() == "json" && self.pretty_json() != self.decoded_content()
    }

    pub fn virtualize_code(&self, max_highlight_chars: usize) -> bool {
        virtualize_code(
            self.source_text().encode_utf16().count(),
            max_highlight_chars,
        )
    }

    pub fn highlight_path(&self, max_highlight_chars: usize) -> Option<String> {
        highlight_path_for(
            self.file.as_ref(),
            self.source_text().encode_utf16().count(),
            max_highlight_chars,
        )
    }

    pub fn line_class(&self, line_no: f64) -> bool {
        self.line == Some(line_no)
    }

    pub fn show_wrap_toggle(&self) -> bool {
        match self.content_kind() {
            "text" | "json" => true,
            "html" => self.html_mode == PreviewMode::Source,
            "markdown" => self.markdown_mode == PreviewMode::Source,
            _ => false,
        }
    }

    pub fn set_html_mode(&mut self, mode: PreviewMode) {
        self.html_mode = mode;
    }

    pub fn set_markdown_mode(&mut self, mode: PreviewMode) {
        self.markdown_mode = mode;
    }

    pub fn set_image_fit(&mut self, fit: ImageFit) {
        self.image_fit = fit;
    }

    pub fn image_src(&mut self) -> Option<String> {
        let kind = self.content_kind();
        let next = image_src_for(
            self.file.as_ref(),
            self.media_url.as_deref(),
            kind,
        );
        if self.last_image_src != next {
            self.last_image_src = next.clone();
            self.image_failed = false;
        }
        next
    }

    pub fn main_image_src(&self) -> Option<String> {
        image_src_for(
            self.file.as_ref(),
            self.media_url.as_deref(),
            self.content_kind(),
        )
    }

    pub fn mark_image_failed(&mut self) {
        self.image_failed = true;
    }

    pub fn image_visible(&mut self) -> bool {
        self.image_src().is_some() && !self.image_failed
    }

    pub fn revoke_pdf_object_url(&mut self) {
        self.pdf_object_url = false;
    }

    pub fn sync_pdf_source(&mut self) {
        self.revoke_pdf_object_url();
        let kind = self.content_kind();
        let file = self.file.as_ref();
        let resolution = resolve_pdf_source(
            file,
            kind,
            self.media_url.as_deref(),
            self.download_url.as_deref(),
        );
        self.pdf_src = resolution.src;
        self.pdf_object_url = resolution.creates_object_url;
        if self.pdf_object_url {
            self.pdf_src = Some(format!("blob:preview{}", PDF_VIEWER_PARAMS));
        }
    }

    pub fn html_srcdoc(&self) -> String {
        html_srcdoc(self.file.as_ref())
    }

    pub fn csv_parsed(&self) -> CsvParseResult {
        if self.content_kind() == "csv" {
            parse_csv_document(&self.decoded_content(), CSV_MAX_ROWS)
        } else {
            CsvParseResult::default()
        }
    }

    pub fn csv_rows(&self) -> Vec<Vec<String>> {
        self.csv_parsed().rows
    }

    pub fn file_title(&self) -> String {
        file_title(self.display_path.as_deref(), self.file.as_ref())
    }

    pub fn open_target_path(&self) -> String {
        open_target_path(self.display_path.as_deref(), self.file.as_ref())
    }

    pub fn host_actions(&self) -> bool {
        self.external_actions && self.local_files
    }

    pub fn can_open_in_default_app(&self) -> bool {
        can_open_in_default_app(self.has_open_with_default_app, &self.open_target_path())
    }

    pub fn unsupported_file_is_image(&self) -> bool {
        unsupported_file_is_image(&self.open_target_path())
    }

    pub fn open_in_default_app(&mut self, result: Result<bool, ()>) -> bool {
        if !self.can_open_in_default_app() {
            return false;
        }
        self.events
            .push(FilePreviewEvent::OpenDefaultApp(self.open_target_path()));
        match result {
            Ok(true) => true,
            Ok(false) | Err(()) => {
                self.warnings.push(
                    t(self.locale, "filePreview.openFailed").to_string(),
                );
                false
            }
        }
    }

    pub fn has_menu_items(&self) -> bool {
        has_menu_items(
            self.host_actions(),
            self.file.is_some(),
            self.file.as_ref().is_some_and(|file| file.isBinary),
            self.content_kind(),
            self.download_url.as_ref().is_some_and(|url| !url.is_empty()),
        )
    }

    pub fn open_menu(
        &mut self,
        trigger: (f64, f64, f64, f64),
        menu_width: f64,
        menu_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> Option<FilePreviewMenuPosition> {
        if self.menu_open {
            self.close_menu();
            return None;
        }
        self.menu_open = true;
        let position = position_file_preview_menu(
            trigger,
            menu_width,
            menu_height,
            viewport_width,
            viewport_height,
        );
        self.menu_position = Some(position.clone());
        Some(position)
    }

    pub fn close_menu(&mut self) -> bool {
        if !self.menu_open {
            return false;
        }
        self.menu_open = false;
        self.menu_position = None;
        true
    }

    pub fn menu_doc_click(&mut self, inside_menu: bool, inside_trigger: bool) -> bool {
        if inside_menu || inside_trigger {
            return false;
        }
        self.close_menu()
    }

    pub fn menu_scroll_resize(&mut self) -> bool {
        self.close_menu()
    }

    pub fn menu_doc_keydown(&mut self, key: &str) -> bool {
        if key != "Escape" {
            return false;
        }
        self.close_menu()
    }

    pub fn menu_open_external(&mut self) -> bool {
        let changed = self.close_menu();
        self.events.push(FilePreviewEvent::OpenExternal);
        changed
    }

    pub fn menu_copy_content(&mut self) -> bool {
        let changed = self.close_menu();
        if self.file.is_some() {
            self.events
                .push(FilePreviewEvent::CopyContent(self.source_text()));
        }
        changed
    }

    pub fn menu_download(&mut self) -> bool {
        let changed = self.close_menu();
        self.events.push(FilePreviewEvent::Download);
        changed
    }

    pub fn copy_path(&mut self, ok: bool, now_ms: f64) -> bool {
        let path = self.open_target_path();
        if path.is_empty() {
            return false;
        }
        self.events.push(FilePreviewEvent::CopyPath(path));
        if !ok {
            return false;
        }
        self.copied_path = true;
        self.copied_path_deadline = Some(now_ms + COPIED_PATH_DURATION_MS);
        true
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self
            .copied_path_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.copied_path = false;
            self.copied_path_deadline = None;
            return true;
        }
        false
    }

    pub fn handle_markdown_open_file(&mut self, path: &str, line: Option<f64>) -> bool {
        let Some(file) = self.file.as_ref() else {
            return false;
        };
        let target = resolve_markdown_file_target(path, line, &file.path);
        self.events.push(FilePreviewEvent::OpenFile(target));
        true
    }

    pub fn resolve_markdown_image(&self, src: &str) -> String {
        match self.file.as_ref() {
            Some(file) => resolve_markdown_image(src, &file.path),
            None => src.to_string(),
        }
    }

    pub fn emit_close(&mut self) {
        self.events.push(FilePreviewEvent::Close);
    }

    pub fn emit_reveal(&mut self) {
        self.events.push(FilePreviewEvent::Reveal);
    }

    pub fn emit_refresh(&mut self) {
        self.events.push(FilePreviewEvent::Refresh);
    }

    pub fn emit_toggle_tree(&mut self) {
        self.events.push(FilePreviewEvent::ToggleTree);
    }

    pub fn on_unmount(&mut self) {
        self.revoke_pdf_object_url();
        self.copied_path_deadline = None;
        self.copied_path = false;
        self.close_menu();
    }

    /// `scrollToLine(line)`: clamps target line to 1..=line_count and computes zero-based offset.
    pub fn scroll_to_line(&self, line: usize, total_lines: usize) -> usize {
        if total_lines == 0 {
            return 0;
        }
        line.clamp(1, total_lines).saturating_sub(1)
    }

    /// `onMenuDocClick(inside)`: closes the action menu when clicking outside.
    pub fn on_menu_doc_click(&mut self, inside_menu: bool) -> bool {
        if inside_menu {
            return false;
        }
        self.close_menu()
    }

    /// `onMenuScrollResize()`: closes the floating menu on scroll or viewport resize.
    pub fn on_menu_scroll_resize(&mut self) -> bool {
        self.close_menu()
    }

    /// `onMenuDocKeydown(key)`: closes the menu on Escape.
    pub fn on_menu_doc_keydown(&mut self, key: &str) -> bool {
        if key == "Escape" {
            self.close_menu()
        } else {
            false
        }
    }
}

/// `base64ToBlob(b64, mime)`: decodes base64 bytes paired with the MIME type.
pub fn base64_to_blob(b64: &str, mime: &str) -> Option<(Vec<u8>, String)> {
    decode_base64_bytes(b64).map(|bytes| (bytes, mime.to_string()))
}

/// `appendParams(url, params)`: appends URL query parameters preserving an existing `?` or hash.
pub fn append_params(url: &str, params: &[(&str, &str)]) -> String {
    if params.is_empty() {
        return url.to_string();
    }
    let (base, hash) = match url.find('#') {
        Some(idx) => (&url[..idx], &url[idx..]),
        None => (url, ""),
    };
    let sep = if base.contains('?') { "&" } else { "?" };
    let encoded: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    format!("{base}{sep}{}{hash}", encoded.join("&"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, content: &str, mime: &str, encoding: &str) -> FileData {
        FileData {
            path: path.into(),
            content: content.into(),
            mime: mime.into(),
            encoding: encoding.into(),
            ..FileData::default()
        }
    }

    #[core::prelude::v1::test]
    fn classifies_preview_content_kinds_and_absolute_image_sources() {
        assert_eq!(content_kind("README.mdx", "", "", false), "markdown");
        assert_eq!(content_kind("page.htm", "", "", false), "html");
        assert_eq!(content_kind("doc.pdf", "", "", true), "pdf");
        assert_eq!(content_kind("img.png", "image/png", "", true), "image");
        assert_eq!(content_kind("app.bin", "", "", true), "binary");
        assert_eq!(content_kind("main.rs", "text/plain", "rust", false), "text");
        assert!(is_absolute_image_src("https://example.com/a.png"));
        assert!(is_absolute_image_src("C:\\img\\a.png"));
        assert!(!is_absolute_image_src("./a.png"));
    }

    #[core::prelude::v1::test]
    fn resolves_markdown_links_and_images_against_file_dir() {
        assert_eq!(
            resolve_image_src("img/a.png", "/repo/docs/readme.md"),
            "/repo/docs/img/a.png"
        );
        assert_eq!(
            resolve_image_src("https://x.test/a.png", "/repo/docs/readme.md"),
            "https://x.test/a.png"
        );
        assert_eq!(resolve_markdown_link_dir("~/notes.md", "/repo/a.md"), "~/notes.md");
        assert_eq!(resolve_markdown_link_dir("../lib.rs", "/repo/src/a.md"), "/repo/lib.rs");
        let target = resolve_markdown_file_target("b.md", Some(12.0), "/repo/docs/a.md");
        assert_eq!(target.path, "/repo/docs/b.md");
        assert_eq!(target.line, 12.0);
    }

    #[core::prelude::v1::test]
    fn decodes_base64_formats_json_and_parses_csv() {
        assert_eq!(decode_base64_utf8("aGVsbG8=").as_deref(), Some("hello"));
        assert!(decode_base64_utf8("***").is_none());
        let mut json = FilePreviewState::new(Locale::En);
        json.file = Some(file("/a.json", "{\"a\":1}", "application/json", "utf-8"));
        assert_eq!(json.source_text(), "{\n  \"a\": 1\n}");
        assert!(json.json_reformatted());
        assert_eq!(json.lines(), vec!["{", "  \"a\": 1", "}"]);

        let csv = file("/a.csv", "a,\"b,c\"\n1,2\n", "text/csv", "utf-8");
        let parsed = parse_csv_document(&csv.content, CSV_MAX_ROWS);
        assert_eq!(parsed.rows, vec![vec!["a", "b,c"], vec!["1", "2"]]);
        assert_eq!(parsed.total_rows, 2);
        assert!(!parsed.truncated);

        let limited = parse_csv_document("a\nb\nc\n", 2);
        assert_eq!(limited.rows.len(), 2);
        assert_eq!(limited.total_rows, 3);
        assert!(limited.truncated);
    }

    #[core::prelude::v1::test]
    fn resolves_image_pdf_sources_and_menu_positions() {
        let mut state = FilePreviewState::new(Locale::En);
        state.file = Some(file("/img/a.svg", "<svg/>", "image/svg+xml", "utf-8"));
        assert!(state
            .image_src()
            .unwrap()
            .starts_with("data:image/svg+xml;charset=utf-8,"));
        state.mark_image_failed();
        assert!(!state.image_visible());
        state.media_url = Some("/media/a.svg".into());
        assert_eq!(state.image_src().as_deref(), Some("/media/a.svg"));
        assert!(!state.image_failed);

        let mut pdf = FilePreviewState::new(Locale::En);
        pdf.file = Some(file("/a.pdf", "JVBERg==", "application/pdf", "base64"));
        pdf.sync_content_kind();
        assert!(pdf.pdf_object_url);
        assert_eq!(pdf.pdf_src.as_deref(), Some("blob:preview#toolbar=0&navpanes=0"));
        pdf.download_url = Some("/dl/a.pdf".into());
        pdf.media_url = Some("/media/a.pdf#page=2".into());
        pdf.sync_pdf_source();
        assert_eq!(pdf.pdf_src.as_deref(), Some("/media/a.pdf#page=2"));
        assert!(!pdf.pdf_object_url);

        let pos = position_file_preview_menu((100.0, 10.0, 140.0, 40.0), 180.0, 200.0, 400.0, 300.0);
        assert_eq!(pos.top, 44);
        assert_eq!(pos.left, 8);
        let flipped = position_file_preview_menu((100.0, 220.0, 140.0, 250.0), 180.0, 200.0, 400.0, 300.0);
        assert_eq!(flipped.top, 16);
    }

    #[core::prelude::v1::test]
    fn handles_modes_menu_copy_and_line_scroll() {
        let mut state = FilePreviewState::new(Locale::En);
        let mut html = file("/a.html", "<p>x</p>", "text/html", "utf-8");
        html.isBinary = false;
        state.file = Some(html);
        state.sync_content_kind();
        assert_eq!(state.html_mode, PreviewMode::Preview);
        assert!(!state.show_wrap_toggle());
        state.set_html_mode(PreviewMode::Source);
        assert!(state.show_wrap_toggle());
        state.code_wrap = true;
        state.file = Some(file("/a.txt", "x", "text/plain", "utf-8"));
        state.sync_content_kind();
        assert!(!state.code_wrap);
        assert!(state.show_wrap_toggle());

        assert_eq!(
            position_file_preview_menu((10.0, 10.0, 50.0, 40.0), 100.0, 80.0, 200.0, 200.0),
            FilePreviewMenuPosition { top: 44, left: 8 }
        );
        let opened = state
            .open_menu((10.0, 10.0, 50.0, 40.0), 100.0, 80.0, 200.0, 200.0)
            .unwrap();
        assert_eq!(opened.top, 44);
        assert!(state.menu_open);
        assert!(state.menu_copy_content());
        assert!(matches!(state.events.last(), Some(FilePreviewEvent::CopyContent(_))));

        state.file = Some(file("/a.txt", "x", "text/plain", "utf-8"));
        assert!(state.copy_path(true, 100.0));
        assert!(state.copied_path);
        assert!(!state.tick(1000.0));
        assert!(state.tick(1500.0));
        assert!(!state.copied_path);

        assert_eq!(scroll_top_for_line(true, 9, 500.0, 100.0, 200.0, 100.0, 20.0), 360.0);
    }

    #[core::prelude::v1::test]
    fn gates_default_app_open_and_builds_sandboxed_srcdoc() {
        let mut state = FilePreviewState::new(Locale::En);
        state.file = Some(file("/a.docx", "", "", "utf-8"));
        state.has_open_with_default_app = true;
        assert!(state.can_open_in_default_app());
        assert!(!state.open_in_default_app(Ok(false)));
        assert_eq!(state.warnings.len(), 1);
        state.open_in_default_app(Ok(true));
        assert_eq!(
            state.events.last(),
            Some(&FilePreviewEvent::OpenDefaultApp("/a.docx".into()))
        );

        state.file = Some(file("/a.html", "<p>x</p>", "text/html", "utf-8"));
        let doc = state.html_srcdoc();
        assert!(doc.starts_with("<!doctype html><meta charset=\"utf-8\">"));
        assert!(doc.contains(HTML_CSP));
        assert!(doc.ends_with("<p>x</p>"));
        assert_eq!(format_size(1536.0), "1.5 KB");
        assert_eq!(file_title(Some("/repo/a.txt"), None), "repo/a.txt");
    }
}
