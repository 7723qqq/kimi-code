//! Port of `packages/app-components/src/composer/linkCard.ts` and `LinkCard.vue`.
//!
//! (`LinkCard.vue` shares this stem on case-insensitive filesystems, so both
//! its mount state and its GPUI element builder live here.)
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::packages::app_composer::src::features::link::edit::parse_edited_link;
use crate::packages::app_composer::src::features::link::url::parse_http_url;
use crate::packages::app_composer::src::transcript::mentionTooltip::{LinkCardMode, LinkCardMount};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/linkCard.ts";
pub const VUE_SOURCE: &str = "packages/app-components/src/composer/LinkCard.vue";
pub const TS_LINES: usize = 18;
pub const VUE_LINES: usize = 182;

pub const TS_FUNCTIONS: &[&str] = &["mountLinkCard"];

pub const LINK_CARD_STATE_KEY: &str = "linkCardState";

pub struct LinkCardEntry {
    pub id: u64,
    pub mount: LinkCardMount,
}

thread_local! {
    static LINK_CARD_STATE: RefCell<Option<LinkCardEntry>> = const { RefCell::new(None) };
}

static NEXT_LINK_CARD_ID: AtomicU64 = AtomicU64::new(0);

pub fn link_card_state_id() -> Option<u64> {
    LINK_CARD_STATE.with(|state| state.borrow().as_ref().map(|entry| entry.id))
}

pub fn with_link_card<R>(f: impl FnOnce(&LinkCardEntry) -> R) -> Option<R> {
    LINK_CARD_STATE.with(|state| state.borrow().as_ref().map(f))
}

pub fn with_link_card_mut<R>(f: impl FnOnce(&mut LinkCardEntry) -> R) -> Option<R> {
    LINK_CARD_STATE.with(|state| state.borrow_mut().as_mut().map(f))
}

pub fn mount_link_card(mount: LinkCardMount) -> Box<dyn Fn()> {
    let id = NEXT_LINK_CARD_ID.fetch_add(1, Ordering::SeqCst) + 1;
    LINK_CARD_STATE.with(|state| *state.borrow_mut() = Some(LinkCardEntry { id, mount }));
    Box::new(move || {
        LINK_CARD_STATE.with(|state| {
            let mut guard = state.borrow_mut();
            if guard.as_ref().is_some_and(|entry| entry.id == id) {
                *guard = None;
            }
        });
    })
}

pub fn link_card_url_invalid(draft_href: &str) -> bool {
    let trimmed = draft_href.trim();
    !trimmed.is_empty() && parse_http_url(trimmed).is_none()
}

pub fn link_card_el(
    mode: LinkCardMode,
    label: &str,
    href: &str,
    editable: bool,
    locale: Locale,
    th: Theme,
    actions: Vec<AnyElement>,
) -> Div {
    let invalid = matches!(mode, LinkCardMode::Edit) && link_card_url_invalid(href);
    let mut rows = div().flex().flex_col().gap(px(8.));
    match mode {
        LinkCardMode::View => {
            rows = rows
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(12.))
                        .text_size(px(12.))
                        .child(div().flex_none().text_color(th.muted).child(t(locale, "composer.linkTextLabel").to_string()))
                        .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(label.to_string())),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(12.))
                        .text_size(px(12.))
                        .child(div().flex_none().text_color(th.muted).child(t(locale, "composer.linkUrlLabel").to_string()))
                        .child(div().flex_1().min_w_0().truncate().text_color(th.accent).child(href.to_string())),
                );
        }
        LinkCardMode::Edit => {
            rows = rows
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.))
                        .text_size(px(12.))
                        .child(div().flex_none().text_color(th.muted).child(t(locale, "composer.linkEditTextField").to_string()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(6.))
                                .border(px(1.))
                                .border_color(th.line)
                                .bg(th.sunken)
                                .px(px(8.))
                                .py(px(4.))
                                .text_color(th.text)
                                .child(label.to_string()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.))
                        .text_size(px(12.))
                        .child(div().flex_none().text_color(th.muted).child(t(locale, "composer.linkEditUrlField").to_string()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(6.))
                                .border(px(1.))
                                .border_color(if invalid { th.danger } else { th.line })
                                .bg(th.sunken)
                                .px(px(8.))
                                .py(px(4.))
                                .text_color(th.text)
                                .child(href.to_string()),
                        ),
                );
            if invalid {
                rows = rows.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.danger)
                        .child(t(locale, "composer.linkEditInvalidUrl").to_string()),
                );
            }
        }
    }
    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(12.))
        .child(rows);
    if (matches!(mode, LinkCardMode::Edit) || editable) && !actions.is_empty() {
        let mut foot = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .gap(px(if matches!(mode, LinkCardMode::Edit) { 8. } else { 4. }));
        for act in actions {
            foot = foot.child(act);
        }
        card = card.child(foot);
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_link_card_urls_like_vue() {
        assert!(!link_card_url_invalid(""));
        assert!(!link_card_url_invalid("https://example.com/path"));
        assert!(link_card_url_invalid("javascript:alert(1)"));
        assert!(parse_edited_link("https://example.com", "Example").is_some());
    }
    use crate::packages::app_composer::src::features::link::url::LinkAttrs;
    use crate::packages::app_composer::src::transcript::mentionTooltip::{
        LinkCardMode, MentionTooltipNode,
    };

    fn fake_mount(label: &str) -> LinkCardMount {
        LinkCardMount {
            container: MentionTooltipNode::div("link-card-mount"),
            attrs: LinkAttrs {
                href: "https://github.com/example-org/example-repo/pull/5501".into(),
                label: label.into(),
                kind: "github".into(),
                custom_label: None,
            },
            editable: true,
            initial_mode: LinkCardMode::View,
            set_editing: Box::new(|_| {}),
            save: Box::new(|_| {}),
            remove: Box::new(|| {}),
            close: Box::new(|| {}),
        }
    }

    #[core::prelude::v1::test]
    fn mounts_replaces_and_disposes_card_entry() {
        let first_dispose = mount_link_card(fake_mount("First"));
        let first_id = link_card_state_id().unwrap();
        assert_eq!(with_link_card(|entry| entry.mount.attrs.label.clone()), Some("First".to_string()));

        let second_dispose = mount_link_card(fake_mount("Second"));
        let second_id = link_card_state_id().unwrap();
        assert!(second_id > first_id);
        assert_eq!(with_link_card(|entry| entry.mount.attrs.label.clone()), Some("Second".to_string()));

        first_dispose();
        assert_eq!(link_card_state_id(), Some(second_id));
        second_dispose();
        assert_eq!(link_card_state_id(), None);
        first_dispose();
        assert_eq!(link_card_state_id(), None);
    }
}
