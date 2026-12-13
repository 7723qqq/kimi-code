#![windows_subsystem = "windows"]

use gpui_kit::{
    component::input::{Input, InputState},
    prelude::FluentBuilder,
    *,
};

struct Spike {
    sessions: Vec<&'static str>,
    selected: usize,
    turns: Vec<(bool, String)>,
    streamed: String,
    input: Entity<InputState>,
    scroll: ScrollHandle,
}

const STREAM_SNIPPET: &str = "流式输出测试：这段文字由后台任务逐字追加，验证 gpui 的 notify 重渲染循环与中文文本整形。";

impl Spike {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut turns: Vec<(bool, String)> = Vec::new();
        for i in 0..240 {
            if i % 2 == 0 {
                turns.push((true, format!("用户第 {i} 轮问题：请解释这段历史记录的第 {i} 行在说什么，并给出代码示例。")));
            } else {
                turns.push((
                    false,
                    format!(
                        "助手回答 {i}：这是一个多行回复，包含 `inline code` 与足够长的正文，\
用于压测变高行虚拟列表与滚动定位。fn example_{i}() {{ println!(\"hi\"); }}"
                    ),
                ));
            }
        }
        Spike {
            sessions: vec!["当前会话", "修复登录页闪退", "重构 transcript 列表", "调研 GPUI"],
            selected: 0,
            turns,
            streamed: String::new(),
            input: cx.new(|cx| InputState::new(window, cx).placeholder("输入消息后点击发送（测试中文 IME）…")),
            scroll: ScrollHandle::default(),
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.turns.push((true, text.clone()));
        self.turns.push((false, format!("已收到：{text}")));
        let input = self.input.clone();
        input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.scroll.scroll_to_bottom();
        cx.notify();
    }
}

impl Render for Spike {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session_rows = self
            .sessions
            .iter()
            .enumerate()
            .map(|(ix, name)| {
                let selected = ix == self.selected;
                div()
                    .id(("session", ix))
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |this| this.bg(rgb(0x35354a)))
                    .child(div().text_sm().child(name.to_string()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _window, cx| {
                            this.selected = ix;
                            cx.notify();
                        }),
                    )
            })
            .collect::<Vec<_>>();

        let mut turn_rows: Vec<AnyElement> = self
            .turns
            .iter()
            .map(|(is_user, text)| {
                div()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .when(*is_user, |this| this.bg(rgb(0x2c2c40)))
                    .child(div().text_sm().child(text.clone()))
                    .into_any_element()
            })
            .collect();
        if !self.streamed.is_empty() {
            turn_rows.push(
                div()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(0x243024))
                    .child(div().text_sm().child(format!("streaming… {}", self.streamed)))
                    .into_any_element(),
            );
        }

        div()
            .flex()
            .flex_row()
            .size_full()
            .bg(rgb(0x1b1b28))
            .text_color(rgb(0xe6e6f0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(220.))
                    .h_full()
                    .p_2()
                    .gap_1()
                    .border_r_1()
                    .border_color(rgb(0x33334a))
                    .child(div().text_base().px_2().py_2().child("Kimi Code · GPUI spike"))
                    .children(session_rows),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .child(
                        div()
                            .id("transcript-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_4()
                            .children(turn_rows),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .p_3()
                            .border_t_1()
                            .border_color(rgb(0x33334a))
                            .child(Input::new(&self.input).flex_1())
                            .child(
                                div()
                                    .id("send-btn")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0x4a6cf7))
                                    .cursor_pointer()
                                    .child("发送")
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev, _w, cx| this.send(_w, cx))),
                            ),
                    ),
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
                        title: Some("Kimi Code — GPUI Spike".into()),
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
                    let view = cx.new(|cx| Spike::new(window, cx));
                    let weak = view.downgrade();
                    let text: Vec<char> = STREAM_SNIPPET.chars().collect();
                    cx.spawn(async move |cx: &mut AsyncApp| {
                        for (i, ch) in text.iter().enumerate() {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(if i == 0 { 600 } else { 40 }))
                                .await;
                            let weak = weak.clone();
                            let ch = *ch;
                            let updated = weak.update(cx, |this, cx| {
                                this.streamed.push(ch);
                                this.scroll.scroll_to_bottom();
                                cx.notify();
                            });
                            if updated.is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                    view
                },
            );
        });
}
