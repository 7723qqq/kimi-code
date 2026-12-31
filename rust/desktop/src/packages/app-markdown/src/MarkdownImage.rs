//! Port of `packages/app-markdown/src/MarkdownImage.vue` (118 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-markdown/src/MarkdownImage.vue";
pub const TS_LINES: usize = 118;

pub const TS_FUNCTIONS: &[&str] = &[
    "displaySrc",
    "imageAlt",
    "sizeStyle",
    "isPending",
    "isActivationKey",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[("MarkdownImageUrlsKey", "const")];

pub const MARKDOWN_IMAGE_URLS_KEY: &str = "markdown-image-urls";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub src: String,
    pub alt: Option<String>,
    pub title: Option<String>,
}

pub fn display_src<'a>(direct_src: Option<&'a str>, node_src: &'a str) -> &'a str {
    direct_src.filter(|s| !s.is_empty()).unwrap_or(node_src)
}

pub fn image_alt<'a>(alt: Option<&'a str>, title: Option<&'a str>) -> Option<&'a str> {
    alt.filter(|s| !s.is_empty())
        .or_else(|| title.filter(|s| !s.is_empty()))
}

pub fn size_style(size: Option<(f64, f64)>) -> Option<(String, String)> {
    let (w, h) = size?;
    Some((format!("{w}px"), format!("{w} / {h}")))
}

pub fn is_pending(
    has_sizes: bool,
    has_known_size: bool,
    info_pending: bool,
    loaded_src: Option<&str>,
    display_src: &str,
) -> bool {
    has_sizes && !has_known_size && (info_pending || loaded_src != Some(display_src))
}

pub fn is_activation_key(key: &str) -> bool {
    key == "Enter" || key == " "
}

pub fn image_element<'a>(direct_img: Option<&'a str>, nested_img: Option<&'a str>) -> Option<&'a str> {
    direct_img.or(nested_img)
}

pub fn remember(
    src: &str,
    img_src: &str,
    display_src: &str,
    complete: bool,
    natural_width: u32,
    natural_height: u32,
    loaded_src: &mut Option<String>,
) -> Option<(u32, u32)> {
    if src.is_empty() || img_src != display_src || !complete || natural_width == 0 {
        return None;
    }
    *loaded_src = Some(display_src.to_string());
    Some((natural_width, natural_height))
}

pub fn on_load(
    src: &str,
    img_src: &str,
    display_src: &str,
    complete: bool,
    natural_width: u32,
    natural_height: u32,
    loaded_src: &mut Option<String>,
) -> Option<(u32, u32)> {
    remember(
        src,
        img_src,
        display_src,
        complete,
        natural_width,
        natural_height,
        loaded_src,
    )
}

pub fn on_click(
    has_open_handler: bool,
    src: &str,
    path: Option<&str>,
    alt: Option<&str>,
    title: Option<&str>,
) -> Option<(String, Option<String>, Option<String>)> {
    if !has_open_handler {
        return None;
    }
    Some((
        src.to_string(),
        path.map(str::to_string),
        image_alt(alt, title).map(str::to_string),
    ))
}

pub fn on_keydown(
    has_open_handler: bool,
    key: &str,
    current_src: &str,
    path: Option<&str>,
    alt: Option<&str>,
    title: Option<&str>,
) -> Option<(String, Option<String>, Option<String>)> {
    if !has_open_handler || !is_activation_key(key) || current_src.is_empty() {
        return None;
    }
    on_click(has_open_handler, current_src, path, alt, title)
}

#[derive(Default)]
struct NativeMarkdownImages {
    history: crate::packages::app_markdown::src::lib::history_images::HistoryImageCache,
    sizes: crate::packages::app_markdown::src::lib::image_sizes::MarkdownImageSizes,
}
impl Global for NativeMarkdownImages {}

type NativeImageOpen = std::rc::Rc<dyn Fn(&str, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativeMarkdownImage {
    id: ElementId,
    props: Props,
    scope: String,
    history_text: String,
    session: Option<String>,
    root: String,
    origin: Option<AttachmentOrigin>,
    open: Option<NativeImageOpen>,
}

impl NativeMarkdownImage {
    pub fn new(id: impl Into<ElementId>, props: Props, scope: impl Into<String>, history_text: impl Into<String>, session: Option<String>, root: impl Into<String>) -> Self {
        Self { id: id.into(), props, scope: scope.into(), history_text: history_text.into(), session, root: root.into(), origin: None, open: None }
    }
    pub fn origin(mut self, origin: Option<AttachmentOrigin>) -> Self { self.origin = origin; self }
    pub fn on_open(mut self, callback: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self { self.open = Some(std::rc::Rc::new(callback)); self }
}

struct NativeImageState {
    source: String,
    request_key: String,
    pending: bool,
    path: Option<String>,
    image: Option<std::sync::Arc<RenderImage>>,
    error: Option<String>,
    task: Option<Task<()>>,
    focus: FocusHandle,
    available_width: f32,
}

const MAX_IMAGE_BYTES: usize = 50 * 1024 * 1024;

fn bounded_image(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_IMAGE_BYTES { Err("image exceeds the 50 MiB limit".into()) } else { Ok(bytes) }
}

fn read_image_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("read image {}: {error}", path.display()))?;
    let mut bytes = Vec::new(); file.take(MAX_IMAGE_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    bounded_image(bytes)
}

fn data_image_bytes(source: &str) -> Result<Vec<u8>, String> {
    let (header, content) = source.split_once(',').ok_or("invalid image data URL")?;
    if header.ends_with(";base64") {
        if content.len() > (MAX_IMAGE_BYTES + 2) / 3 * 4 { return Err("image exceeds the 50 MiB limit".into()); }
        return bounded_image(crate::packages::app_components::src::FilePreview::decode_base64_bytes(content).ok_or("invalid base64 image data")?);
    }
    if content.len() > MAX_IMAGE_BYTES * 3 { return Err("image exceeds the 50 MiB limit".into()); }
    let mut bytes = Vec::with_capacity(content.len().min(MAX_IMAGE_BYTES));
    let mut cursor = 0;
    while cursor < content.len() {
        if bytes.len() >= MAX_IMAGE_BYTES { return Err("image exceeds the 50 MiB limit".into()); }
        let raw = content.as_bytes();
        if raw[cursor] == b'%' && cursor + 2 < raw.len() {
            if let (Some(high), Some(low)) = ((raw[cursor + 1] as char).to_digit(16), (raw[cursor + 2] as char).to_digit(16)) {
                bytes.push((high * 16 + low) as u8); cursor += 3; continue;
            }
        }
        bytes.push(raw[cursor]); cursor += 1;
    }
    bounded_image(bytes)
}

pub(crate) fn native_image_bytes(source: &str, session: Option<&str>, root: &str, origin: Option<&AttachmentOrigin>,
    http: Option<&crate::packages::app_core::src::api::daemon::http::Http>) -> Result<Vec<u8>, String> {
    use crate::packages::app_core::src::api::daemon::client::{attachment_media_path, get_file_download_path, resolve_attachment_origin};
    if source.starts_with("data:") { return data_image_bytes(source); }
    if source.starts_with("https://") || source.starts_with("http://") {
        let response = reqwest::blocking::Client::builder().timeout(Duration::from_secs(30)).build().map_err(|error| error.to_string())?
            .get(source).send().and_then(reqwest::blocking::Response::error_for_status).map_err(|error| error.to_string())?;
        if response.content_length().is_some_and(|length| length > MAX_IMAGE_BYTES as u64) { return Err("image exceeds the 50 MiB limit".into()); }
        let mut bytes = Vec::new(); response.take(MAX_IMAGE_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        return bounded_image(bytes);
    }
    let mut path = if source.starts_with("file:") { url::Url::parse(source).map_err(|error| error.to_string())?.to_file_path().map_err(|_| "invalid file image URL")?.to_string_lossy().to_string() }
        else { crate::packages::app_markdown::src::markdown::MarkdownViewController::decode_image_src(source) };
    if let Some(http) = http {
        let fallback = AttachmentOrigin { session_id: session.map(str::to_string), workspace_root: root.into(), ..Default::default() };
        let origin = resolve_attachment_origin(http, origin.unwrap_or(&fallback))?;
        let route = if source.starts_with("s:") { attachment_media_path(http, &origin, source)? }
        else {
            if path == "~" || path.starts_with("~/") {
                let home = http.request("GET", &origin.route("/api/v1/fs:home"), None)?;
                let home = home.get("home").and_then(Value::as_str).ok_or("filesystem home response requires home")?;
                path = format!("{}{}", home.trim_end_matches(['/', '\\']), path.strip_prefix('~').unwrap_or_default());
            }
            if let Some(session) = origin.session_id.as_deref() { origin.route(&get_file_download_path(session, &path, true)) }
            else {
                let path = if std::path::Path::new(&path).is_absolute() { path } else { std::path::Path::new(root).join(path).to_string_lossy().to_string() };
                origin.route(&format!("/api/v1/fs:content?path={}", crate::packages::app_core::src::api::pathEncoding::url_escape_segment(&path)))
            }
        };
        return bounded_image(http.request_bytes(&route)?);
    }
    if session.is_some() || origin.is_some_and(|origin| origin.host_id.is_some()) { return Err("image daemon connection is unavailable".into()); }
    let path = std::path::Path::new(&path);
    read_image_file(&if path.is_absolute() { path.to_path_buf() } else { std::path::Path::new(root).join(path) })
}

fn cache_image(bytes: &[u8], extension: &str) -> Result<String, String> {
    use sha2::Digest;
    let hash = format!("{:x}", sha2::Sha256::digest(bytes));
    let directory = kimi_home().join("media-cache"); std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let mut path = directory.join(format!("markdown-{hash}.{extension}"));
    if read_image_file(&path).is_ok_and(|existing| existing == bytes) { return Ok(path.to_string_lossy().into()); }
    if path.exists() { path = directory.join(format!("markdown-{hash}-{}.{extension}", crate::packages::app_core::src::api::daemon::client::random_hex16())); }
    let pending = directory.join(format!("markdown-{hash}-{}.pending", crate::packages::app_core::src::api::daemon::client::random_hex16()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&pending).map_err(|error| error.to_string())?;
        file.write_all(bytes).and_then(|_| file.sync_all()).map_err(|error| error.to_string())?;
        drop(file);
        match std::fs::rename(&pending, &path) {
            Ok(()) => Ok(path.to_string_lossy().to_string()),
            Err(error) if read_image_file(&path).is_ok_and(|existing| existing == bytes) => Ok(path.to_string_lossy().to_string()),
            Err(error) => Err(format!("publish image cache: {error}")),
        }
    })();
    if pending.exists() { if let Err(error) = std::fs::remove_file(&pending) { crate::apps::desktop::src::main::diagnostics::log::warn(&format!("clear image cache staging: {error}")); } }
    result
}

impl RenderOnce for NativeMarkdownImage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Dialog, Spinner};
        use sha2::Digest;
        if !cx.has_global::<NativeMarkdownImages>() { cx.set_global(NativeMarkdownImages::default()); }
        let scope = json!([self.scope, self.session, self.root, self.origin.as_ref().map(AttachmentOrigin::scope_key)]).to_string();
        let history_text = self.history_text.clone();
        let image_size_key = format!("{scope}:{}", self.props.src);
        let restored = cx.global_mut::<NativeMarkdownImages>().history.get(&scope, &history_text).and_then(|entries| entries.get(&self.props.src).cloned());
        let request_key = json!([scope, self.history_text, self.props.src, self.origin.as_ref().map(|origin| origin.generation)]).to_string();
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| NativeImageState { source: String::new(), request_key: String::new(), pending: false, path: None, image: None,
            error: None, task: None, focus: cx.focus_handle(), available_width: f32::from(window.viewport_size().width) });
        state.update(cx, |state, cx| {
            if state.request_key == request_key { return; }
            state.request_key = request_key.clone(); state.source = self.props.src.clone(); state.pending = true; state.path = None; state.image = None; state.error = None;
            let source = self.props.src.clone(); let session = self.session.clone(); let root = self.root; let origin = self.origin.clone();
            let http = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().ok();
            let renderer = cx.svg_renderer();
            state.task = Some(cx.spawn(async move |weak, cx| {
                let work_source = source.clone();
                let result = cx.background_executor().spawn(async move {
                    let load = || native_image_bytes(&work_source, session.as_deref(), &root, origin.as_ref(), http.as_ref());
                    let decode = |bytes: Vec<u8>| {
                        let format = Desktop::media_image_format(&bytes).ok_or("unsupported image format")?;
                        let image = Image::from_bytes(format, bytes.clone()).to_image_data(renderer.clone()).map_err(|error| error.to_string())?;
                        let path = cache_image(&bytes, format.extension())?;
                        Ok::<_, String>((path, image))
                    };
                    if let Some(path) = restored {
                        if let Ok(bytes) = read_image_file(std::path::Path::new(&path)) {
                            let hash = format!("{:x}", sha2::Sha256::digest(&bytes));
                            let valid = std::path::Path::new(&path).file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&format!("markdown-{hash}")));
                            if valid { if let Ok(image) = decode(bytes) { return Ok(image); } }
                        }
                    }
                    decode(load()?)
                }).await;
                let _ = weak.update(cx, |state, cx| {
                    if state.request_key != request_key { return; }
                    state.pending = false;
                    match result {
                        Ok((path, image)) => {
                            let dimensions = image.size(0);
                            let sizes = &mut cx.global_mut::<NativeMarkdownImages>().sizes;
                            sizes.remember(&format!("{scope}:{source}"), dimensions.width.0 as u32, dimensions.height.0 as u32, &|source| (source.into(), false));
                            let history = &mut cx.global_mut::<NativeMarkdownImages>().history;
                            let mut images = history.get(&scope, &history_text).unwrap_or_default(); images.insert(source, path.clone());
                            history.set(&scope, &history_text, &images.into_iter().collect::<Vec<_>>());
                            state.path = Some(path); state.image = Some(image);
                        }
                        Err(error) => state.error = Some(error),
                    }
                    cx.notify();
                });
            }));
        });
        let native = state.read(cx);
        let focus = native.focus.clone();
        let alt = image_alt(self.props.alt.as_deref(), self.props.title.as_deref()).unwrap_or("").to_string();
        let measured = state.downgrade();
        let mut root = div().id(self.id).relative().w_full().max_w_full().rounded(px(6.)).overflow_hidden()
            .child(canvas(move |bounds, _, cx| { let _ = measured.update(cx, |state, cx| {
                let width = f32::from(bounds.size.width).max(1.);
                if (state.available_width - width).abs() > 0.5 { state.available_width = width; cx.notify(); }
            }); }, |_, (), _, _| {}).absolute().size_full());
        let known = cx.global::<NativeMarkdownImages>().sizes.lookup(&image_size_key, &|source| (source.into(), false)).size;
        if let Some(image) = native.image.clone() {
            let dimensions = image.size(0);
            let width = (dimensions.width.0 as f32).min(native.available_width).max(1.);
            let height = width * dimensions.height.0 as f32 / (dimensions.width.0 as f32).max(1.);
            root = root.child(img(image).w(px(width)).h(px(height)).max_w_full().object_fit(ObjectFit::Contain));
        } else if native.pending {
            let (width, height) = known.unwrap_or((240, 120));
            root = root.child(div().w(px(width as f32)).max_w_full().h(px(height as f32)).bg(theme().sunken).flex().items_center().justify_center().child(Spinner::Props::default().spinner_el(initial_locale())));
        } else if let Some(error) = &native.error {
            let retry = state.downgrade();
            root = root.child(Button::NativeButton::new("retry", Button::Props { variant: "ghost".into(), ..Default::default() }, format!("{alt}: {error}"))
                .on_click(move |_, cx| { let _ = retry.update(cx, |state, cx| { state.request_key.clear(); cx.notify(); }); }));
        }
        if let (Some(path), Some(open)) = (native.path.clone(), self.open) {
            let mouse_open = open.clone(); let mouse_path = path.clone();
            root = root.track_focus(&focus).tab_index(0).role(Role::Button).aria_label(alt).cursor_pointer()
                .child(Dialog::NativeFocusRegistration::new("image-focus", &focus, true).selectors(["img".to_string(), "[tabindex]".to_string()]))
                .on_click(move |_, window, cx| mouse_open(&mouse_path, window, cx))
                .on_key_down(move |event, window, cx| { if matches!(event.keystroke.key.as_str(), "enter" | "space") && !event.is_held {
                    open(&path, window, cx); window.prevent_default(); cx.stop_propagation();
                } });
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn decodes_binary_data_images_without_utf8_conversion() {
        assert_eq!(data_image_bytes("data:image/png,%89PNG%0D%0A%FF").unwrap(), b"\x89PNG\r\n\xff");
        assert_eq!(data_image_bytes("data:image/png;base64,iVBORw0K/w==").unwrap(), b"\x89PNG\r\n\xff");
        assert_eq!(data_image_bytes("data:image/svg+xml,%3Csvg%3E%2B%3C/svg%3E").unwrap(), b"<svg>+</svg>");
        assert!(data_image_bytes("data:image/png;base64,!").is_err());
        assert!(data_image_bytes("data:image/png").is_err());
    }

    #[core::prelude::v1::test]
    fn resolves_markdown_image_display_alt_size_and_pending() {
        assert_eq!(display_src(Some("blob:1"), "raw.png"), "blob:1");
        assert_eq!(display_src(None, "raw.png"), "raw.png");
        assert_eq!(image_alt(Some("Alt"), Some("Title")), Some("Alt"));
        assert_eq!(image_alt(Some(""), Some("Title")), Some("Title"));
        assert_eq!(image_alt(None, None), None);
        assert_eq!(size_style(Some((640.0, 480.0))), Some(("640px".into(), "640 / 480".into())));
        assert!(is_pending(true, false, false, None, "blob:1"));
        assert!(!is_pending(true, true, true, None, "blob:1"));
        assert!(!is_pending(true, false, false, Some("blob:1"), "blob:1"));
        assert!(is_activation_key("Enter"));
        assert!(is_activation_key(" "));
        assert!(!is_activation_key("Tab"));
    }
}
