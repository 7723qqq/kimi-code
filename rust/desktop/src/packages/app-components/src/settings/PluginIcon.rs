//! Port of `packages/app-components/src/extensions/plugins/PluginIcon.vue` (57 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginIcon.vue";
pub const TS_LINES: usize = 57;

pub const TS_FUNCTIONS: &[&str] = &["shouldShowImage", "fallbackIconSize"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn should_show_image(src: Option<&str>, failed: bool) -> bool {
    src.is_some_and(|s| !s.is_empty()) && !failed
}

pub fn fallback_icon_size(size: &str) -> &'static str {
    if size == "lg" {
        "lg"
    } else {
        "md"
    }
}

pub fn plugin_icon_el(size: &str, glyph: &str, th: Theme) -> Div {
    let dim = if fallback_icon_size(size) == "lg" { 40.0 } else { 28.0 };
    div()
        .w(px(dim))
        .h(px(dim))
        .flex_none()
        .rounded(px(8.))
        .bg(th.sunken)
        .border(px(1.))
        .border_color(th.line)
        .flex()
        .items_center()
        .justify_center()
        .text_color(th.muted)
        .child(glyph.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginIconState {
    pub src: Option<String>,
    pub size: String,
    pub failed: bool,
}

impl Default for PluginIconState {
    fn default() -> Self {
        Self {
            src: None,
            size: "md".to_string(),
            failed: false,
        }
    }
}

impl PluginIconState {
    pub fn new(src: Option<&str>, size: &str) -> Self {
        Self {
            src: src.map(str::to_string),
            size: if size == "lg" { "lg".to_string() } else { "md".to_string() },
            failed: false,
        }
    }

    pub fn sync_src(&mut self, src: Option<&str>) {
        let next = src.map(str::to_string);
        if next != self.src {
            self.src = next;
            self.failed = false;
        }
    }

    pub fn show_image(&self) -> bool {
        should_show_image(self.src.as_deref(), self.failed)
    }

    pub fn on_error(&mut self) {
        self.failed = true;
    }

    pub fn fallback_size(&self) -> &'static str {
        fallback_icon_size(&self.size)
    }
}

#[derive(IntoElement)]
pub struct NativePluginIcon { id: ElementId, source: Option<String>, size: String, glyph: String }
impl NativePluginIcon {
    pub fn new(id: impl Into<ElementId>, source: Option<String>, size: &str, glyph: &str) -> Self {
        Self { id: id.into(), source, size: size.into(), glyph: glyph.into() }
    }
}
struct NativePluginIconState { model: PluginIconState, image: Option<Arc<RenderImage>>, task: Option<Task<()>>, generation: u64 }
impl RenderOnce for NativePluginIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| NativePluginIconState { model: PluginIconState::default(), image: None, task: None, generation: 0 });
        state.update(cx, |state, cx| {
            state.model.size = self.size.clone();
            if state.model.src == self.source { return; }
            state.model.sync_src(self.source.as_deref()); state.image = None; state.task = None; state.generation = state.generation.wrapping_add(1);
            let Some(source) = self.source.filter(|source| !source.is_empty()) else { return; };
            let generation = state.generation;
            let renderer = cx.svg_renderer();
            let http = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().ok();
            state.task = Some(cx.spawn(async move |weak, cx| {
                let result = cx.background_executor().spawn(async move {
                    let bytes = if source.starts_with("/api/") {
                        http.as_ref().ok_or("plugin icon requires a daemon connection")?.request_bytes(&source)?
                    } else { crate::packages::app_markdown::src::MarkdownImage::native_image_bytes(&source, None, "", None, http.as_ref())? };
                    if bytes.len() > 50 * 1024 * 1024 { return Err("plugin icon exceeds the 50 MiB limit".into()); }
                    let format = Desktop::media_image_format(&bytes).ok_or("unsupported plugin icon format")?;
                    Image::from_bytes(format, bytes).to_image_data(renderer).map_err(|error| error.to_string())
                }).await;
                let _ = weak.update(cx, |state, cx| {
                    if generation != state.generation { return; }
                    match result { Ok(image) => state.image = Some(image), Err(_) => state.model.on_error() }
                    state.task = None; cx.notify();
                });
            }));
        });
        let native = state.read(cx);
        let size = if self.size == "lg" { 40. } else { 28. };
        let mut root = div().id(self.id).size(px(size)).flex_none().rounded(px(8.)).overflow_hidden().bg(theme().sunken).flex().items_center().justify_center();
        if native.model.show_image() {
            if let Some(image) = &native.image { root = root.child(img(image.clone()).size_full().object_fit(ObjectFit::Contain)); }
            else { root = root.child(crate::packages::app_ui::src::components::ui::Spinner::Props { size: "sm".into(), ..Default::default() }.spinner_el(initial_locale())); }
        } else { root = root.child(plugin_icon_el(&self.size, &self.glyph, theme())); }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn falls_back_from_failed_plugin_icon_image() {
        assert!(should_show_image(Some("https://x/i.png"), false));
        assert!(!should_show_image(Some("https://x/i.png"), true));
        assert!(!should_show_image(Some(""), false));
        assert!(!should_show_image(None, false));
        assert_eq!(fallback_icon_size("lg"), "lg");
        assert_eq!(fallback_icon_size("md"), "md");
    }

    #[core::prelude::v1::test]
    fn tracks_failed_image_and_resets_when_source_changes() {
        let mut state = PluginIconState::new(Some("https://x/i.png"), "lg");
        assert!(state.show_image());
        assert_eq!(state.fallback_size(), "lg");
        state.on_error();
        assert!(state.failed);
        assert!(!state.show_image());
        state.sync_src(Some("https://x/other.png"));
        assert!(!state.failed);
        assert!(state.show_image());
        state.sync_src(Some("https://x/other.png"));
        assert!(state.show_image());
        state.sync_src(None);
        assert!(!state.show_image());
        assert_eq!(state.fallback_size(), "lg");
    }
}
