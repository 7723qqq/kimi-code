#![windows_subsystem = "windows"]

use gpui_kit::*;
use gpui_webview::WebView;

struct BrowserSpike {
    webview: Entity<WebView>,
}

impl Render for BrowserSpike {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x1b1b28))
            .text_color(rgb(0xe6e6f0))
            .child(
                div()
                    .h(px(44.))
                    .flex()
                    .items_center()
                    .px_4()
                    .border_b_1()
                    .border_color(rgb(0x33334a))
                    .child(div().text_sm().child("GPUI header bar (native, always visible) — https://example.com")),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .child(self.webview.clone())
                    .child(
                        div()
                            .absolute()
                            .top_4()
                            .right_4()
                            .px_4()
                            .py_3()
                            .rounded_md()
                            .bg(rgb(0xcc2222))
                            .text_color(rgb(0xffffff))
                            .child("OVERLAY-ON-TOP?"),
                    ),
            )
            .child(
                div()
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .px_4()
                    .border_t_1()
                    .border_color(rgb(0x33334a))
                    .child(div().text_sm().child("GPUI footer bar")),
            )
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let _window_task = gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("Kimi Code — WebView Spike".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Point::default(),
                        size: size(px(1100.), px(760.)),
                    })),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let webview = cx.new(|cx| {
                        WebView::build(
                            wry::WebViewBuilder::new().with_url("https://example.com"),
                            window,
                            cx,
                        )
                        .unwrap_or_else(|e| {
                            let log_path =
                                std::env::temp_dir().join("kimi-webview-spike.log");
                            let _ = std::fs::write(
                                &log_path,
                                format!("webview build failed: {e}\n"),
                            );
                            WebView::build(
                                wry::WebViewBuilder::new().with_url("about:blank"),
                                window,
                                cx,
                            )
                            .expect("fallback webview build failed (see kimi-webview-spike.log)")
                        })
                    });
                    cx.new(|_| BrowserSpike { webview })
                },
            );
        });
}
