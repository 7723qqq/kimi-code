use crate::prelude::*;
use std::sync::{Mutex, OnceLock};

#[path = "nativeSyntaxAssets.rs"]
mod syntax_assets;

pub struct NativeEvents<T>(Arc<Mutex<(std::collections::VecDeque<T>, Option<std::task::Waker>)>>);
impl<T> Default for NativeEvents<T> { fn default() -> Self { Self(Arc::new(Mutex::new((Default::default(), None)))) } }
impl<T> Clone for NativeEvents<T> { fn clone(&self) -> Self { Self(self.0.clone()) } }
impl<T> NativeEvents<T> {
    pub fn send(&self, value: T) {
        let wake = { let mut inner = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()); inner.0.push_back(value); inner.1.take() };
        if let Some(wake) = wake { wake.wake(); }
    }
    pub async fn next(&self) -> T {
        std::future::poll_fn(|cx| {
            let mut inner = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(value) = inner.0.pop_front() { std::task::Poll::Ready(value) }
            else { inner.1 = Some(cx.waker().clone()); std::task::Poll::Pending }
        }).await
    }
}

enum NativeSyntaxEvent {
    Request(Value, std::sync::mpsc::Sender<Result<Value, String>>),
    Response(Value),
    Cancel(u64),
}
static SYNTAX_EVENTS: OnceLock<NativeEvents<NativeSyntaxEvent>> = OnceLock::new();
static SYNTAX_REQUEST_ID: AtomicU64 = AtomicU64::new(1);
struct NativeSyntaxService {
    view: Option<Entity<gpui_webview::WebView>>,
    ready: bool,
    failure: Option<String>,
    pending: std::collections::HashMap<u64, std::sync::mpsc::Sender<Result<Value, String>>>,
    queued: Vec<Value>,
    pump: Option<Task<()>>,
}
impl Drop for NativeSyntaxService {
    fn drop(&mut self) { for (_, response) in self.pending.drain() { let _ = response.send(Err("syntax runtime closed".into())); } }
}
struct NativeSyntaxRuntime(Entity<NativeSyntaxService>);
impl Global for NativeSyntaxRuntime {}

pub fn initialize_syntax_runtime(window: &mut Window, cx: &mut App) -> Result<(), String> {
    if cx.has_global::<NativeSyntaxRuntime>() { return cx.global::<NativeSyntaxRuntime>().0.read(cx).failure.clone().map_or(Ok(()), Err); }
    let events = SYNTAX_EVENTS.get_or_init(Default::default).clone();
    let ipc = events.clone();
    let html = format!("<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval' {origin}; connect-src {origin}\"><script type=\"importmap\">{imports}</script><script>window.onerror=(message)=>window.ipc.postMessage(JSON.stringify({{failed:String(message)}}));window.onunhandledrejection=(event)=>window.ipc.postMessage(JSON.stringify({{failed:String(event.reason)}}));</script><script type=\"module\">{script}</script>",
        origin = syntax_assets::origin(), imports = syntax_assets::import_map(), script = include_str!("nativeRuntime.mjs"));
    let builder = wry::WebViewBuilder::new().with_html(html).with_visible(false).with_focused(false)
        .with_navigation_handler(|url| url == "about:blank")
        .with_custom_protocol("kimi-syntax".into(), |_, request| {
            let asset = if request.uri().path() == "/ansi.mjs" { Some(syntax_assets::ansi_module()) } else { syntax_assets::asset(request.uri().path()) };
            let mut response = wry::http::Response::new(std::borrow::Cow::Borrowed(asset.unwrap_or_default()));
            *response.status_mut() = if asset.is_some() { wry::http::StatusCode::OK } else { wry::http::StatusCode::NOT_FOUND };
            response.headers_mut().insert("Content-Type", wry::http::HeaderValue::from_static("text/javascript; charset=utf-8"));
            response.headers_mut().insert("Access-Control-Allow-Origin", wry::http::HeaderValue::from_static("*"));
            response
        }).with_ipc_handler(move |request| { if let Ok(value) = serde_json::from_str::<Value>(request.body()) { ipc.send(NativeSyntaxEvent::Response(value)); } });
    let view = gpui_webview::WebView::build(builder, window, cx).map_err(|error| format!("initialize Shiki runtime: {error}"))?;
    let view = cx.new(|_| view);
    let service = cx.new(|cx| {
        let pump = cx.spawn(async move |weak, cx| {
            loop {
                let event = events.next().await;
                if weak.update(cx, |state: &mut NativeSyntaxService, cx| {
                    match event {
                        NativeSyntaxEvent::Request(value, response) => {
                            if let Some(error) = &state.failure { let _ = response.send(Err(error.clone())); return; }
                            let id = value["id"].as_u64().unwrap_or_default();
                            state.pending.insert(id, response);
                            state.queued.push(value);
                        }
                        NativeSyntaxEvent::Cancel(id) => { state.pending.remove(&id); state.queued.retain(|request| request["id"].as_u64() != Some(id)); }
                        NativeSyntaxEvent::Response(value) => {
                            if let Some(error) = value.get("failed").and_then(Value::as_str) {
                                state.failure = Some(error.into());
                                state.queued.clear();
                                for (_, response) in state.pending.drain() { let _ = response.send(Err(error.into())); }
                            } else if value.get("ready").and_then(Value::as_bool) == Some(true) { state.ready = true; }
                            else if let Some(response) = value.get("id").and_then(Value::as_u64).and_then(|id| state.pending.remove(&id)) { let _ = response.send(Ok(value)); }
                        }
                    }
                    if state.ready && state.failure.is_none() {
                        for request in std::mem::take(&mut state.queued) {
                            let result = state.view.as_ref().ok_or_else(|| "syntax WebView is unavailable".to_string()).and_then(|view| {
                                view.update(cx, |view, _| view.raw().evaluate_script(&format!("window.kimiHighlight({request})")).map_err(|error| error.to_string()))
                            });
                            if let Err(error) = result {
                                if let Some(response) = request.get("id").and_then(Value::as_u64).and_then(|id| state.pending.remove(&id)) { let _ = response.send(Err(error)); }
                            }
                        }
                    }
                }).is_err() { break; }
            }
        });
        NativeSyntaxService { view: Some(view), ready: false, failure: None, pending: Default::default(), queued: Vec::new(), pump: Some(pump) }
    });
    cx.set_global(NativeSyntaxRuntime(service));
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeSyntaxToken {
    pub content: String,
    pub color: Option<String>,
    pub background_color: Option<String>,
    pub font_style: u8,
}

struct SyntaxCacheEntry { key: String, tokens: Vec<Vec<NativeSyntaxToken>>, bytes: usize }
static SYNTAX_CACHE: OnceLock<Mutex<std::collections::VecDeque<SyntaxCacheEntry>>> = OnceLock::new();

pub fn syntax_tokens(text: &str, language: &str, theme: &str) -> Result<Vec<Vec<NativeSyntaxToken>>, String> {
    let request = json!({ "text": text, "language": language, "theme": theme }).to_string();
    let cache = SYNTAX_CACHE.get_or_init(Default::default);
    if let Ok(mut entries) = cache.lock() {
        if let Some(index) = entries.iter().position(|entry| entry.key == request) {
            if let Some(entry) = entries.remove(index) { let tokens = entry.tokens.clone(); entries.push_back(entry); return Ok(tokens); }
        }
    }
    let events = SYNTAX_EVENTS.get().ok_or("Shiki runtime has not been initialized for this window")?;
    let (response, receive) = std::sync::mpsc::channel();
    let id = SYNTAX_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
    events.send(NativeSyntaxEvent::Request(json!({ "id": id, "text": text, "language": language, "theme": theme }), response));
    let value = match receive.recv_timeout(Duration::from_secs(15)) {
        Ok(value) => value?,
        Err(error) => { events.send(NativeSyntaxEvent::Cancel(id)); return Err(format!("Shiki runtime response: {error}")); }
    };
    if value.get("error").is_some() { return Err(value.get("error").and_then(Value::as_str).unwrap_or("Shiki runtime failed").into()); }
    let rows = value.get("tokens").and_then(Value::as_array).ok_or("Shiki response requires tokens")?;
    let tokens: Vec<Vec<NativeSyntaxToken>> = rows.iter().map(|row| {
        row.as_array().ok_or_else(|| "Shiki row must be an array".to_string())?.iter().map(|token| Ok(NativeSyntaxToken {
            content: token.get("content").and_then(Value::as_str).ok_or("Shiki token requires content")?.into(),
            color: token.get("color").and_then(Value::as_str).map(str::to_string),
            background_color: token.get("bgColor").and_then(Value::as_str).map(str::to_string), font_style: token.get("fontStyle").and_then(Value::as_u64).unwrap_or(0) as u8,
        })).collect::<Result<Vec<_>, String>>()
    }).collect::<Result<_, _>>()?;
    if language != "ansi" && tokens.iter().map(|line| line.iter().map(|token| token.content.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n") != text.replace("\r\n", "\n") {
        return Err("Shiki output does not preserve the input text".into());
    }
    let bytes = request.len() + value.to_string().len();
    if bytes <= 16 * 1024 * 1024 {
        if let Ok(mut entries) = cache.lock() {
            entries.push_back(SyntaxCacheEntry { key: request, tokens: tokens.clone(), bytes });
            while entries.len() > 128 || entries.iter().map(|entry| entry.bytes).sum::<usize>() > 16 * 1024 * 1024 { entries.pop_front(); }
        }
    }
    Ok(tokens)
}

fn syntax_color(color: &str) -> Option<Hsla> {
    let hex = color.strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    let (red, green, blue, alpha) = match hex.len() {
        3 => (((value >> 8) & 15) * 17, ((value >> 4) & 15) * 17, (value & 15) * 17, 255),
        4 => (((value >> 12) & 15) * 17, ((value >> 8) & 15) * 17, ((value >> 4) & 15) * 17, (value & 15) * 17),
        6 => ((value >> 16) & 255, (value >> 8) & 255, value & 255, 255),
        8 => ((value >> 24) & 255, (value >> 16) & 255, (value >> 8) & 255, value & 255),
        _ => return None,
    };
    let mut color: Hsla = rgb((red << 16) | (green << 8) | blue).into(); color.a = alpha as f32 / 255.; Some(color)
}

pub fn syntax_highlights(tokens: &[NativeSyntaxToken]) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut offset = 0;
    tokens.iter().map(|token| {
        let range = offset..offset + token.content.len(); offset = range.end;
        (range, HighlightStyle { color: token.color.as_deref().and_then(syntax_color), background_color: token.background_color.as_deref().and_then(syntax_color),
            font_weight: (token.font_style & 2 != 0).then_some(FontWeight::BOLD), font_style: (token.font_style & 1 != 0).then_some(FontStyle::Italic),
            underline: (token.font_style & 4 != 0).then_some(UnderlineStyle::default()),
            strikethrough: (token.font_style & 8 != 0).then_some(gpui::StrikethroughStyle { thickness: px(1.), color: None }), ..Default::default() })
    }).collect()
}

fn katex_font(name: &str) -> Option<&'static [u8]> {
    macro_rules! font { ($name:literal) => { include_bytes!(concat!("../../../../../../node_modules/katex/dist/fonts/", $name, ".woff2")) as &'static [u8] }; }
    Some(match name {
        "KaTeX_AMS-Regular.woff2" => font!("KaTeX_AMS-Regular"),
        "KaTeX_Caligraphic-Bold.woff2" => font!("KaTeX_Caligraphic-Bold"),
        "KaTeX_Caligraphic-Regular.woff2" => font!("KaTeX_Caligraphic-Regular"),
        "KaTeX_Fraktur-Bold.woff2" => font!("KaTeX_Fraktur-Bold"),
        "KaTeX_Fraktur-Regular.woff2" => font!("KaTeX_Fraktur-Regular"),
        "KaTeX_Main-Bold.woff2" => font!("KaTeX_Main-Bold"),
        "KaTeX_Main-BoldItalic.woff2" => font!("KaTeX_Main-BoldItalic"),
        "KaTeX_Main-Italic.woff2" => font!("KaTeX_Main-Italic"),
        "KaTeX_Main-Regular.woff2" => font!("KaTeX_Main-Regular"),
        "KaTeX_Math-BoldItalic.woff2" => font!("KaTeX_Math-BoldItalic"),
        "KaTeX_Math-Italic.woff2" => font!("KaTeX_Math-Italic"),
        "KaTeX_SansSerif-Bold.woff2" => font!("KaTeX_SansSerif-Bold"),
        "KaTeX_SansSerif-Italic.woff2" => font!("KaTeX_SansSerif-Italic"),
        "KaTeX_SansSerif-Regular.woff2" => font!("KaTeX_SansSerif-Regular"),
        "KaTeX_Script-Regular.woff2" => font!("KaTeX_Script-Regular"),
        "KaTeX_Size1-Regular.woff2" => font!("KaTeX_Size1-Regular"),
        "KaTeX_Size2-Regular.woff2" => font!("KaTeX_Size2-Regular"),
        "KaTeX_Size3-Regular.woff2" => font!("KaTeX_Size3-Regular"),
        "KaTeX_Size4-Regular.woff2" => font!("KaTeX_Size4-Regular"),
        "KaTeX_Typewriter-Regular.woff2" => font!("KaTeX_Typewriter-Regular"),
        _ => return None,
    })
}

fn math_document(source: &str, display: bool, size: f32, dark: bool, revision: u64) -> String {
    let origin = if cfg!(target_os = "windows") { "http://katex.localhost" } else { "katex://localhost" };
    let css = include_str!("../../../../../../node_modules/katex/dist/katex.min.css").replace("url(fonts/", &format!("url({origin}/fonts/"));
    let formula = json!(source).to_string().replace('<', "\\u003c");
    format!(r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; font-src katex: http://katex.localhost https://katex.localhost"><style>{css}
html,body{{margin:0;padding:0;background:transparent;color:{color};font-size:{size}px}}body{{width:max-content;max-width:100vw}}.katex-display{{margin:4px 0}}#math{{display:inline-block;max-width:100%;overflow-x:auto}}</style><span id="math"></span><script>{script}</script><script>
const source={formula}; const node=document.getElementById('math');katex.render(source,node,{{displayMode:{display},throwOnError:false,trust:false,strict:'ignore',maxExpand:1000,output:'htmlAndMathml'}});
const send=()=>{{const box=node.getBoundingClientRect();window.ipc.postMessage(JSON.stringify({{revision:{revision},width:Math.ceil(box.width),height:Math.ceil(box.height)}}));}};
new ResizeObserver(send).observe(node); document.fonts.ready.then(send); send();</script>"#,
        color = if dark { "#ededed" } else { "#202020" }, script = include_str!("../../../../../../node_modules/katex/dist/katex.min.js"))
}

#[derive(IntoElement)]
pub struct NativeMath { id: ElementId, source: String, display: bool, size: f32, dark: bool }
impl NativeMath {
    pub fn new(id: impl Into<ElementId>, source: impl Into<String>, display: bool, size: f32, dark: bool) -> Self { Self { id: id.into(), source: source.into(), display, size, dark } }
}

struct NativeMathState {
    source: String,
    display: bool,
    size: f32,
    dark: bool,
    revision: u64,
    width: f32,
    height: f32,
    view: Option<Entity<gpui_webview::WebView>>,
    error: Option<String>,
    pump: Task<()>,
}

impl RenderOnce for NativeMath {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let receive = NativeEvents::<Value>::default();
            let send = receive.clone();
            let builder = wry::WebViewBuilder::new().with_html(math_document(&self.source, self.display, self.size, self.dark, 0))
                .with_transparent(true).with_focused(false)
                .with_navigation_handler(|url| url == "about:blank")
                .with_custom_protocol("katex".into(), |_, request| {
                    let font = request.uri().path().strip_prefix("/fonts/").and_then(katex_font);
                    let mut response = wry::http::Response::new(std::borrow::Cow::Borrowed(font.unwrap_or_default()));
                    *response.status_mut() = if font.is_some() { wry::http::StatusCode::OK } else { wry::http::StatusCode::NOT_FOUND };
                    response.headers_mut().insert("Content-Type", wry::http::HeaderValue::from_static("font/woff2"));
                    response.headers_mut().insert("Access-Control-Allow-Origin", wry::http::HeaderValue::from_static("*"));
                    response
                }).with_ipc_handler(move |request| { if let Ok(value) = serde_json::from_str(request.body()) { send.send(value); } });
            let (view, error) = match gpui_webview::WebView::build(builder, window, cx) { Ok(view) => (Some(cx.new(|_| view)), None), Err(error) => (None, Some(error.to_string())) };
            let pump = cx.spawn(async move |weak, cx| {
                loop {
                    let value = receive.next().await;
                    if weak.update(cx, |state: &mut NativeMathState, cx| {
                        if value.get("revision").and_then(Value::as_u64) != Some(state.revision) { return; }
                        let width = value.get("width").and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(0.).clamp(1., 10000.) as f32;
                        let height = value.get("height").and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(0.).clamp(1., 10000.) as f32;
                        if state.width != width || state.height != height { state.width = width; state.height = height; cx.notify(); }
                    }).is_err() { break; }
                }
            });
            NativeMathState { source: self.source.clone(), display: self.display, size: self.size, dark: self.dark, revision: 0,
                width: self.size.max(1.), height: self.size * 1.5, view, error, pump }
        });
        state.update(cx, |state, cx| {
            if state.source != self.source || state.display != self.display || state.size != self.size || state.dark != self.dark {
                state.source = self.source; state.display = self.display; state.size = self.size; state.dark = self.dark; state.revision = state.revision.wrapping_add(1);
                if let Some(view) = &state.view {
                    if let Err(error) = view.read(cx).load_html(&math_document(&state.source, state.display, state.size, state.dark, state.revision)) { state.error = Some(error.to_string()); }
                }
            }
        });
        let state = state.read(cx);
        let mut root = div().id(self.id).w(px(state.width)).max_w_full().h(px(state.height)).flex_none();
        if let Some(error) = &state.error { root = root.child(div().text_color(theme().danger).child(error.clone())); }
        else { root = root.children(state.view.clone()); }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn syntax_styles_preserve_utf8_ranges_background_and_ansi_flags() {
        let tokens = [NativeSyntaxToken { content: "😀".into(), color: Some("#abc".into()), background_color: Some("#1234".into()), font_style: 15 },
            NativeSyntaxToken { content: "字".into(), color: Some("bad".into()), background_color: None, font_style: 0 }];
        let highlights = syntax_highlights(&tokens);
        assert_eq!(highlights[0].0, 0..4);
        assert_eq!(highlights[1].0, 4..7);
        assert!(highlights[0].1.font_weight.is_some());
        assert!(highlights[0].1.font_style.is_some());
        assert!(highlights[0].1.underline.is_some());
        assert!(highlights[0].1.strikethrough.is_some());
        assert_eq!(highlights[0].1.background_color.unwrap().a, 68. / 255.);
        assert!(highlights[1].1.color.is_none());
        assert!(syntax_color("#11223344").is_some());
        assert!(syntax_color("#12345").is_none());
    }

    #[core::prelude::v1::test]
    fn embeds_math_assets_and_escapes_formula_scripts() {
        let document = math_document("x</script><script>alert(1)</script>", true, 16., true, 9);
        assert!(document.contains("katex.render(source,node"));
        assert!(document.contains("revision:9"));
        assert!(!document.contains("const source=\"x</script>"));
        assert!(document.contains("\\u003c/script>"));
        assert!(document.contains(if cfg!(target_os = "windows") { "http://katex.localhost/fonts/" } else { "katex://localhost/fonts/" }));
        assert!(katex_font("KaTeX_Main-Regular.woff2").is_some());
        assert!(katex_font("../private.woff2").is_none());
    }
}
