//! Desktop methods ported from chat/TurnDiffPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn panel_turndiff_page(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let (turn_number, path) = self.turn_diff.clone().unwrap_or((0, String::new()));
        let mut col = div()
            .id("turndiff-scroll")
            .overflow_y_scroll()
            .track_scroll(&self.preview_scroll)
            .flex()
            .flex_col()
            .gap_1()
            .px(px(10.))
            .py(px(8.));
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.text)
                .child(tr_fmt_named(self.locale(), "回合 {turn_number} · {path}", &[("turn_number", (turn_number).to_string()), ("path", (path).to_string())])),
        );
        if !self.turn_diff_ready {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child("加载中…"),
            );
            return col.into_any_element();
        }
        for (kind, line) in &self.turn_diff_rows {
            let (prefix, color) = match *kind {
                1 => ("−", th.danger),
                2 => ("+", th.success),
                _ => (" ", th.text),
            };
            col = col.child(
                div()
                    .flex()
                    .gap_2()
                    .text_size(px(12.))
                    .font_family(code_font_name())
                    .child(div().flex_none().text_color(color).child(prefix))
                    .child(div().flex_1().min_w_0().text_color(color).child(line.clone())),
            );
        }
        col.into_any_element()
    }
}
