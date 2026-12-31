//! Brand logo element (renderer/components/onboarding/BrandLogo.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn brand_logo_el(id: &'static str, size: f32, dark: bool, th: Theme) -> AnyElement {
    let tile_bg: Hsla = if dark {
        Hsla::from(rgb(0x000000))
    } else {
        Hsla::from(rgb(0xffffff))
    };
    let face_bg: Hsla = Hsla::from(rgb(0x2389FF));
    let bar_bg: Hsla = Hsla::from(rgb(0x002E58));
    let corner_bg: Hsla = Hsla::from(rgb(0x1783FF));
    let white: Hsla = Hsla::from(rgb(0xffffff));
    div()
        .id(id)
        .relative()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .rounded(px(size * 0.225))
        .border(px(1.))
        .border_color(th.line)
        .bg(tile_bg)
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left(px(size * 0.152))
                .top(px(size * 0.183))
                .w(px(size * 0.628))
                .h(px(size * 0.628))
                .rounded_full()
                .bg(face_bg),
        )
        .child(
            div()
                .absolute()
                .left(px(size * 0.40))
                .top(px(size * 0.335))
                .w(px(size * 0.085))
                .h(px(size * 0.105))
                .rounded(px(size * 0.03))
                .bg(white),
        )
        .child(
            div()
                .absolute()
                .left(px(size * 0.565))
                .top(px(size * 0.315))
                .w(px(size * 0.085))
                .h(px(size * 0.105))
                .rounded(px(size * 0.03))
                .bg(white),
        )
        .child(
            div()
                .absolute()
                .left(px(size * 0.141))
                .top(px(size * 0.576))
                .w(px(size * 0.715))
                .h(px(size * 0.234))
                .rounded(px(size * 0.026))
                .bg(bar_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(size * 0.15))
                        .text_color(white)
                        .child("›_"),
                ),
        )
        .child(
            div()
                .absolute()
                .right(px(size * 0.158))
                .top(px(size * 0.178))
                .w(px(size * 0.102))
                .h(px(size * 0.102))
                .rounded(px(size * 0.02))
                .bg(corner_bg),
        )
        .into_any_element()
}

fn blink_once(blinking: &mut bool) {
    *blinking = true;
}
