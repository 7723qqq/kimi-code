//! Mention menu component (renderer/composer/MentionMenu.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

impl Desktop {
    pub fn composer_mention_menu_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu_shadow = vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.08),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(-6.0),
            inset: false,
        }];
        let mut mention_menu: Option<AnyElement> = None;
        let mention_session_cands: Vec<(String, String)> = self
            .mention_query
            .as_deref()
            .map(|q| self.mention_session_candidates(q))
            .unwrap_or_default();
        if self.mention_query.is_some()
            && (!self.mention_results.is_empty() || !mention_session_cands.is_empty())
        {
            let mut menu = div()
                .id("mention-menu")
                .w(px(320.))
                .max_w(relative(0.9))
                .rounded(px(10.))
                .bg(th.raised)
                .border(px(0.5))
                .border_color(th.line)
                .shadow(menu_shadow.clone())
                .flex()
                .flex_col()
                .py(px(4.));
            for (mix, rel) in self.mention_results.iter().enumerate() {
                let rel_owned = rel.clone();
                let (file_name, file_dir) = match rel.rsplit_once('/') {
                    Some((d, n)) if !n.is_empty() => (n.to_string(), d.to_string()),
                    _ => (rel.clone(), String::new()),
                };
                let file_is_sel = mix == self.mention_selected;
                menu = menu.child(
                    div()
                        .id(("mention-item", mix))
                        .px(px(12.))
                        .py(px(5.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .when(file_is_sel, |d| d.bg(th.selected_soft))
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(file_name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(file_dir),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let value = this.input.read(cx).value().to_string();
                                if let Some(at) = value.rfind('@') {
                                    let pill = serialize_path_mention(&rel_owned, false);
                                    let new_text = format!("{}{pill} ", &value[..at]);
                                    this.input_refill_pending = Some(new_text);
                                }
                                this.mention_query = None;
                                this.mention_results.clear();
                                this.mention_for.clear();
                                cx.notify();
                            }),
                        ),
                );
            }
            if !mention_session_cands.is_empty() {
                menu = menu.child(
                    div()
                        .px(px(12.))
                        .pt(px(6.))
                        .pb(px(2.))
                        .text_size(px(11.))
                        .text_color(th.faint)
                        .child(t(self.locale(), "composer.sessions_group")),
                );
                let files_len = self.mention_results.len();
                for (six, (sid, stitle)) in mention_session_cands.iter().enumerate() {
                    let sid_owned = sid.clone();
                    let title_owned = stitle.clone();
                    let is_sel = self.mention_selected == files_len + six;
                    let when_text = self
                        .sessions
                        .iter()
                        .find(|s| &s.id == sid)
                        .map(|s| fmt_relative(&s.updated_at, self.locale()))
                        .unwrap_or_default();
                    menu = menu.child(
                        div()
                            .id(("mention-session", six))
                            .px(px(12.))
                            .py(px(5.))
                            .flex()
                            .flex_1()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .when(is_sel, |d| d.bg(th.selected_soft))
                            .hover(|d| d.bg(th.hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .child(format!("@{stitle}")),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(th.faint)
                                    .child(when_text),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    let value = this.input.read(cx).value().to_string();
                                    if let Some(at) = value.rfind('@') {
                                        let pill = format!(
                                            "[{}](kimi-code://sessions/{})",
                                            escape_link_text(&title_owned),
                                            encode_wire_component(&sid_owned)
                                        );
                                        let new_text =
                                            format!("{}{pill} ", &value[..at]);
                                        this.input_refill_pending = Some(new_text);
                                    }
                                    this.mention_query = None;
                                    this.mention_results.clear();
                                    this.mention_for.clear();
                                    cx.notify();
                                }),
                            ),
                    );
                }
            }
            mention_menu = Some(menu.into_any_element());
        }
        mention_menu
    }
}
