//! Desktop methods ported from FilePreviewPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn panel_file_page(&mut self, th: Theme, base: &TextStyle, cx: &mut Context<Self>) -> AnyElement {
        let Some(path) = self.preview_path.clone() else {
            return div()
                .px(px(16.))
                .py(px(16.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.no_file")),
                )
                .into_any_element();
        };
        let path_str = path.to_string_lossy().to_string();
        let sid = self.selected.clone().unwrap_or_default();
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(10.))
            .py(px(8.))
            .border_b(px(0.5))
            .border_color(th.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(path_str.clone()),
            );
        if !sid.is_empty() {
            let open_path = path_str.clone();
            let open_sid = sid.clone();
            header = header.child(
                div()
                    .id("file-open-external")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child("打开")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let _ = this.cmd_tx.send(UiCmd::FsOpen(open_sid.clone(), open_path.clone()));
                            cx.notify();
                        }),
                    ),
            );
            let reveal_path = path_str.clone();
            let reveal_sid = sid.clone();
            header = header.child(
                div()
                    .id("file-reveal")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child("定位")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let _ = this.cmd_tx.send(UiCmd::FsReveal(reveal_sid.clone(), reveal_path.clone()));
                            cx.notify();
                        }),
                    ),
            );
        }
        let mut body_col = div()
            .id("file-preview-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.preview_scroll)
            .flex()
            .flex_col()
            .gap_3()
            .px(px(12.))
            .py(px(10.));
        if let Some((shown, total)) = self.preview_truncated {
            body_col = body_col.child(
                div()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(tr_fmt_named(self.locale(), "已显示 {shown} / 共 {total} 字节", &[("shown", (shown).to_string()), ("total", (total).to_string())])),
            );
        }
        match &self.preview_kind {
            Some(PreviewKind::Markdown(text)) => {
                for block in markdown_blocks(text, th, base) {
                    body_col = body_col.child(block);
                }
            }
            Some(PreviewKind::Text(text)) => {
                for (lix, lline) in text.lines().take(2000).enumerate() {
                    body_col = body_col.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .font_family(code_font_name())
                            .child(
                                div()
                                    .w(px(36.))
                                    .flex_none()
                                    .text_color(th.faint)
                                    .child(format!("{}", lix + 1)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .text_color(th.text)
                                    .child(lline.to_string()),
                            ),
                    );
                }
            }
            Some(PreviewKind::Binary) => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.binary")),
                );
            }
            Some(PreviewKind::Image(size)) => {
                body_col = body_col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            img(path.clone())
                                .max_w(px(600.))
                                .max_h(px(600.))
                                .rounded(px(8.)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(tr_fmt_named(self.locale(), "图片文件 · {size} 字节", &[("size", (size).to_string())])),
                        ),
                );
            }
            Some(PreviewKind::Json(text)) => {
                body_col = body_col.child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .font_family(code_font_name())
                        .text_color(th.text)
                        .child(text.clone()),
                );
            }
            Some(PreviewKind::Csv(text)) => {
                for (rix, cline) in text.lines().take(200).enumerate() {
                    let mut crow = div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .when(rix == 0, |d| d.font_weight(FontWeight::BOLD));
                    for cell in cline.split(',') {
                        crow = crow.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(th.text)
                                .child(cell.to_string()),
                        );
                    }
                    body_col = body_col.child(crow);
                }
            }
            Some(PreviewKind::Html(text)) => {
                body_col = body_col
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child("HTML 源码（用「打开」在外部浏览器预览渲染）"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .font_family(code_font_name())
                            .text_color(th.text)
                            .child(text.clone()),
                    );
            }
            Some(PreviewKind::Pdf) => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.pdf")),
                );
            }
            Some(PreviewKind::ImageFile(p)) => {
                body_col = body_col.child(
                    div()
                        .child(img(p.clone()).max_w(px(600.)).max_h(px(600.)).rounded(px(8.))),
                );
            }
            Some(PreviewKind::Error(e)) => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.danger)
                        .child(e.clone()),
                );
            }
            None => {
                body_col = body_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.loading")),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(body_col)
            .into_any_element()
    }
}
