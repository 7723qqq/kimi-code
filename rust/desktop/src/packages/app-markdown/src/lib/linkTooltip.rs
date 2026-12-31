//! Port of `packages/app-markdown/src/lib/linkTooltip.ts` (441 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/linkTooltip.ts";
pub const TS_LINES: usize = 441;

pub const TS_FUNCTIONS: &[&str] = &["linkTooltipAnchorOf", "syncLinkTooltipWithAnchor", "hideLinkTooltipIfAnchorWithin", "ensureLinkTooltip"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("LinkTooltipHost", "interface"),
    ("linkTooltipAnchorOf", "function"),
    ("syncLinkTooltipWithAnchor", "function"),
    ("hideLinkTooltipIfAnchorWithin", "function"),
    ("ensureLinkTooltip", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkTooltipHost {
    pub openExternalLabel: Value,
    pub openInSidebarLabel: Value,
    pub resolveOpenInSidebar: Value,
}

/// Pure parts of the link tooltip: anchor eligibility, bubble placement and
/// keyboard routing. DOM event wiring stays with the GPUI webview host.
pub mod link_tooltip_logic {
    use crate::packages::app_composer::src::transcript::mention_tooltip_utils::{
        is_point_in_tooltip_hover_region, TooltipHoverRect,
    };

    pub const SHOW_DELAY_FALLBACK: f64 = 150.0;
    pub const HIDE_GRACE_FALLBACK: f64 = 120.0;
    pub const GAP_FALLBACK: f64 = 6.0;
    pub const MARGIN_FALLBACK: f64 = 8.0;
    pub const HOVER_SLOP_FALLBACK: f64 = 4.0;

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Rect {
        pub left: f64,
        pub top: f64,
        pub width: f64,
        pub height: f64,
    }

    impl Rect {
        pub fn right(&self) -> f64 {
            self.left + self.width
        }
        pub fn bottom(&self) -> f64 {
            self.top + self.height
        }
        pub fn hover(&self) -> TooltipHoverRect {
            TooltipHoverRect { left: self.left, right: self.right(), top: self.top, bottom: self.bottom() }
        }
    }

    /// What the anchor predicate inspects from the DOM.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct AnchorCandidate {
        pub is_element: bool,
        /// href of the closest `a[href]`, if any.
        pub href: Option<String>,
        pub md_link_handled: bool,
        pub inside_svg: bool,
        pub inside_md: bool,
    }

    /// `linkTooltipAnchorOf`: an element inside `.md`, not inside an svg, not an
    /// already-handled link, with an http(s) href.
    pub fn is_tooltip_anchor(candidate: &AnchorCandidate) -> bool {
        if !candidate.is_element {
            return false;
        }
        let Some(href) = &candidate.href else {
            return false;
        };
        if candidate.md_link_handled {
            return false;
        }
        if candidate.inside_svg {
            return false;
        }
        if !candidate.inside_md {
            return false;
        }
        is_http_url(href)
    }

    pub fn is_http_url(href: &str) -> bool {
        let lower = href.to_ascii_lowercase();
        (lower.starts_with("http://") || lower.starts_with("https://")) && href.len() > "https://".len()
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Placement {
        pub top: f64,
        pub left: f64,
    }

    /// `position`: above the anchor, else below; both axes clamp into the
    /// viewport with the margin.
    pub fn tooltip_placement(anchor: Rect, bubble: (f64, f64), viewport: (f64, f64), gap: f64, margin: f64) -> Placement {
        let (bubble_w, bubble_h) = bubble;
        let (vw, vh) = viewport;
        let mut top = anchor.top - gap - bubble_h;
        if anchor.top - gap - bubble_h < margin {
            top = anchor.bottom() + gap;
        }
        let left = anchor.left + anchor.width / 2.0 - bubble_w / 2.0;
        let left = left.max(margin).min((vw - margin - bubble_w).max(margin));
        let top = top.max(margin).min((vh - margin - bubble_h).max(margin));
        Placement { top: top.round(), left: left.round() }
    }

    /// `pointerWithinHoverRegion`.
    pub fn pointer_within_hover_region(
        pointer: (f64, f64),
        anchor: Option<Rect>,
        bubble: Option<Rect>,
        visible: bool,
        hover_slop: f64,
        gap: f64,
    ) -> bool {
        let (x, y) = pointer;
        if x < 0.0 || y < 0.0 || !visible {
            return false;
        }
        let (Some(anchor), Some(bubble)) = (anchor, bubble) else {
            return false;
        };
        is_point_in_tooltip_hover_region(x, y, &anchor.hover(), &bubble.hover(), Some(hover_slop), Some(gap))
    }

    /// `scheduleHide` guard: focus inside the bubble or pointer in the region
    /// keeps it open.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum HideDecision {
        Keep,
        Hide,
    }

    pub fn hide_after_grace(focus_in_bubble: bool, respect_pointer: bool, pointer_in_region: bool) -> HideDecision {
        if focus_in_bubble || (respect_pointer && pointer_in_region) {
            HideDecision::Keep
        } else {
            HideDecision::Hide
        }
    }

    /// `onFocusout`: related focus inside the bubble keeps it open.
    pub fn focus_out_should_schedule(related_in_bubble: bool) -> bool {
        !related_in_bubble
    }

    /// `onMouseout`: moving into the anchor or bubble keeps it open.
    pub fn mouse_out_should_schedule(target_in_anchor: bool, related_in_anchor: bool, related_in_bubble: bool) -> bool {
        target_in_anchor && !related_in_anchor && !related_in_bubble
    }

    /// `syncLinkTooltipWithAnchor` decision.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SyncAction {
        Nothing,
        Hide,
        Rebuild,
        Reposition,
    }

    pub fn sync_action(has_anchor: bool, anchor_connected: bool, anchor_still_valid: bool, visible: bool, href_changed: bool) -> SyncAction {
        if !has_anchor {
            return SyncAction::Nothing;
        }
        if !anchor_connected || !anchor_still_valid {
            return SyncAction::Hide;
        }
        if !visible {
            return SyncAction::Nothing;
        }
        if href_changed {
            return SyncAction::Rebuild;
        }
        SyncAction::Reposition
    }

    /// `onKeyDown` routing while the bubble is visible.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KeyAction {
        Ignore,
        /// Tab from the anchor reveals immediately and focuses the first button.
        RevealAndFocus,
        /// Escape hides and refocuses the anchor; handled when inside the bubble or on it.
        Escape { from_bubble: bool, handled: bool },
        FocusFirst,
        /// Tab past the last (or shift-Tab before the first) button returns focus.
        ReturnToAnchor,
        /// Tabbing between buttons is left to the browser.
        Native,
        /// No buttons to traverse.
        NoButtons,
    }

    pub fn key_action(
        key: &str,
        ime: bool,
        target_is_anchor: bool,
        shift: bool,
        visible: bool,
        target_in_bubble: bool,
        target_is_first_button: bool,
        target_is_last_button: bool,
        button_count: usize,
        show_timer_pending: bool,
    ) -> KeyAction {
        if ime {
            return KeyAction::Ignore;
        }
        if key == "Tab" && target_is_anchor && !shift && !visible && show_timer_pending {
            return KeyAction::RevealAndFocus;
        }
        if !visible {
            return KeyAction::Ignore;
        }
        if key == "Escape" {
            let from_bubble = target_in_bubble;
            let handled = from_bubble || target_is_anchor;
            return KeyAction::Escape { from_bubble, handled };
        }
        if key != "Tab" {
            return KeyAction::Ignore;
        }
        if button_count == 0 {
            return KeyAction::NoButtons;
        }
        if target_is_anchor && !shift {
            return KeyAction::FocusFirst;
        }
        if !target_in_bubble {
            return KeyAction::Ignore;
        }
        if (!shift && target_is_last_button) || (shift && target_is_first_button) {
            return KeyAction::ReturnToAnchor;
        }
        KeyAction::Native
    }

    /// `tokenPx`: parse a CSS token, falling back when not finite.
    pub fn token_px(raw: &str, fallback: f64) -> f64 {
        let trimmed = raw.trim();
        let numeric: String = trimmed.chars().take_while(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+')).collect();
        match numeric.parse::<f64>() {
            Ok(value) if value.is_finite() => value,
            _ => fallback,
        }
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct TooltipActionItem {
        pub id: &'static str,
        pub label: String,
        pub icon: &'static str,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct TooltipContent {
        pub href: String,
        pub leading: String,
        pub domain: Option<String>,
        pub trailing: String,
        pub actions: Vec<TooltipActionItem>,
    }

    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct LinkTooltipState {
        pub started: bool,
        pub visible: bool,
        pub show_timer_pending: bool,
        pub hide_timer_pending: bool,
        pub anchor_id: Option<String>,
        pub hover_owner_id: Option<String>,
        pub shown_href: Option<String>,
        pub content: Option<TooltipContent>,
        pub placement: Option<Placement>,
        pub focused_button: Option<usize>,
    }

    impl LinkTooltipState {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn clear_show_timer(&mut self) {
            self.show_timer_pending = false;
        }

        pub fn clear_hide_timer(&mut self) {
            self.hide_timer_pending = false;
        }

        pub fn build_content(
            &mut self,
            href: &str,
            open_external_label: &str,
            open_in_sidebar_label: Option<&str>,
        ) -> TooltipContent {
            let parts = crate::packages::app_markdown::src::lib::link_url::link_url_parts(href);
            let (leading, domain, trailing) = match parts {
                Some(p) => (p.leading, Some(p.domain), p.trailing),
                None => (href.to_string(), None, String::new()),
            };
            let mut actions = vec![TooltipActionItem {
                id: "open-external",
                label: open_external_label.to_string(),
                icon: "external-link",
            }];
            if let Some(sidebar_label) = open_in_sidebar_label {
                actions.push(TooltipActionItem {
                    id: "open-in-sidebar",
                    label: sidebar_label.to_string(),
                    icon: "browser",
                });
            }
            let content = TooltipContent {
                href: href.to_string(),
                leading,
                domain,
                trailing,
                actions,
            };
            self.content = Some(content.clone());
            content
        }

        pub fn reveal(
            &mut self,
            anchor_id: &str,
            href: &str,
            anchor_connected: bool,
            suppressed: bool,
            anchor_rect: Rect,
            bubble_size: (f64, f64),
            viewport: (f64, f64),
            open_external_label: &str,
            open_in_sidebar_label: Option<&str>,
        ) -> bool {
            if self.anchor_id.as_deref() != Some(anchor_id) || !anchor_connected || suppressed {
                return false;
            }
            self.shown_href = Some(href.to_string());
            self.build_content(href, open_external_label, open_in_sidebar_label);
            self.placement = Some(tooltip_placement(anchor_rect, bubble_size, viewport, GAP_FALLBACK, MARGIN_FALLBACK));
            self.visible = true;
            true
        }

        pub fn show(&mut self, anchor_id: &str, suppressed: bool) {
            self.clear_hide_timer();
            if self.anchor_id.as_deref() != Some(anchor_id) {
                self.hide();
            }
            self.anchor_id = Some(anchor_id.to_string());
            if suppressed {
                return;
            }
            self.show_timer_pending = true;
        }

        pub fn hide(&mut self) {
            self.clear_show_timer();
            self.clear_hide_timer();
            self.anchor_id = None;
            self.hover_owner_id = None;
            self.shown_href = None;
            self.content = None;
            self.placement = None;
            self.visible = false;
            self.focused_button = None;
        }

        pub fn schedule_hide(&mut self) {
            self.clear_show_timer();
            self.hide_timer_pending = true;
        }

        pub fn fire_hide_timer(&mut self, focus_in_bubble: bool, respect_pointer: bool, pointer_in_region: bool) -> HideDecision {
            self.hide_timer_pending = false;
            let decision = hide_after_grace(focus_in_bubble, respect_pointer, pointer_in_region);
            if matches!(decision, HideDecision::Hide) {
                self.hide();
            }
            decision
        }

        pub fn sync_with_anchor(
            &mut self,
            anchor_connected: bool,
            anchor_still_valid: bool,
            href: &str,
            anchor_rect: Rect,
            bubble_size: (f64, f64),
            viewport: (f64, f64),
            open_external_label: &str,
            open_in_sidebar_label: Option<&str>,
        ) -> SyncAction {
            let href_changed = self.shown_href.as_deref() != Some(href);
            let action = sync_action(self.anchor_id.is_some(), anchor_connected, anchor_still_valid, self.visible, href_changed);
            match action {
                SyncAction::Nothing => {}
                SyncAction::Hide => self.hide(),
                SyncAction::Rebuild => {
                    self.shown_href = Some(href.to_string());
                    self.build_content(href, open_external_label, open_in_sidebar_label);
                    self.placement = Some(tooltip_placement(anchor_rect, bubble_size, viewport, GAP_FALLBACK, MARGIN_FALLBACK));
                }
                SyncAction::Reposition => {
                    self.placement = Some(tooltip_placement(anchor_rect, bubble_size, viewport, GAP_FALLBACK, MARGIN_FALLBACK));
                }
            }
            action
        }

        pub fn hide_if_anchor_within(&mut self, is_within: bool) -> bool {
            if self.anchor_id.is_some() && is_within {
                self.hide();
                return true;
            }
            false
        }

        pub fn on_pointer_move(
            &mut self,
            owner_id: Option<&str>,
            target_in_bubble: bool,
            pointer_in_region: bool,
            focus_in_bubble: bool,
            suppressed: bool,
        ) {
            let Some(owner) = owner_id else {
                self.hover_owner_id = None;
                if target_in_bubble || pointer_in_region {
                    self.clear_hide_timer();
                } else if self.anchor_id.is_some() && self.visible && !self.hide_timer_pending {
                    self.schedule_hide();
                }
                return;
            };
            if self.hover_owner_id.as_deref() == Some(owner) {
                return;
            }
            self.hover_owner_id = Some(owner.to_string());
            if self.anchor_id.as_deref() == Some(owner) && (self.visible || self.show_timer_pending) {
                self.clear_hide_timer();
                return;
            }
            if focus_in_bubble {
                return;
            }
            self.clear_hide_timer();
            self.hide();
            self.show(owner, suppressed);
        }

        pub fn on_click_capture(&mut self, inside_bubble: bool) {
            if !inside_bubble {
                self.hide();
            }
        }

        pub fn ensure_started(&mut self) -> bool {
            if self.started {
                return false;
            }
            self.started = true;
            true
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn anchor() -> Rect {
            Rect { left: 100.0, top: 100.0, width: 40.0, height: 20.0 }
        }

        #[core::prelude::v1::test]
        fn gates_anchor_candidates() {
            let base = AnchorCandidate { is_element: true, href: Some("https://x.com/a".into()), inside_md: true, ..Default::default() };
            assert!(is_tooltip_anchor(&base));
            assert!(!is_tooltip_anchor(&AnchorCandidate { is_element: false, ..base.clone() }));
            assert!(!is_tooltip_anchor(&AnchorCandidate { href: None, ..base.clone() }));
            assert!(!is_tooltip_anchor(&AnchorCandidate { md_link_handled: true, ..base.clone() }));
            assert!(!is_tooltip_anchor(&AnchorCandidate { inside_svg: true, ..base.clone() }));
            assert!(!is_tooltip_anchor(&AnchorCandidate { inside_md: false, ..base.clone() }));
            assert!(!is_tooltip_anchor(&AnchorCandidate { href: Some("mailto:a@b".into()), ..base.clone() }));
            assert!(is_http_url("HTTP://x.com"));
            assert!(!is_http_url("https://"));
        }

        #[core::prelude::v1::test]
        fn positions_above_then_below_and_clamps() {
            let placed = tooltip_placement(anchor(), (120.0, 40.0), (800.0, 600.0), 6.0, 8.0);
            assert_eq!(placed.top, 54.0);
            assert_eq!(placed.left, 60.0);
            // Near the top: flips below the anchor.
            let near_top = Rect { top: 5.0, ..anchor() };
            let placed = tooltip_placement(near_top, (120.0, 40.0), (800.0, 600.0), 6.0, 8.0);
            assert_eq!(placed.top, 31.0);
            // Clamps on the right edge.
            let right = Rect { left: 790.0, ..anchor() };
            let placed = tooltip_placement(right, (120.0, 40.0), (800.0, 600.0), 6.0, 8.0);
            assert_eq!(placed.left, 672.0);
            // A bubble wider than the viewport pins to the margin.
            let placed = tooltip_placement(anchor(), (900.0, 40.0), (800.0, 600.0), 6.0, 8.0);
            assert_eq!(placed.left, 8.0);
        }

        #[core::prelude::v1::test]
        fn checks_hover_region_and_hide_guards() {
            let bubble = Rect { left: 60.0, top: 54.0, width: 120.0, height: 40.0 };
            assert!(pointer_within_hover_region((110.0, 90.0), Some(anchor()), Some(bubble), true, 4.0, 6.0));
            assert!(!pointer_within_hover_region((-1.0, 0.0), Some(anchor()), Some(bubble), true, 4.0, 6.0));
            assert!(!pointer_within_hover_region((110.0, 400.0), Some(anchor()), Some(bubble), true, 4.0, 6.0));
            assert!(!pointer_within_hover_region((110.0, 90.0), Some(anchor()), Some(bubble), false, 4.0, 6.0));
            assert!(!pointer_within_hover_region((110.0, 90.0), None, Some(bubble), true, 4.0, 6.0));

            assert_eq!(hide_after_grace(true, true, true), HideDecision::Keep);
            assert_eq!(hide_after_grace(false, true, true), HideDecision::Keep);
            assert_eq!(hide_after_grace(false, false, true), HideDecision::Hide);
            assert_eq!(hide_after_grace(false, true, false), HideDecision::Hide);
            assert!(!focus_out_should_schedule(true));
            assert!(focus_out_should_schedule(false));
            assert!(mouse_out_should_schedule(true, false, false));
            assert!(!mouse_out_should_schedule(true, true, false));
            assert!(!mouse_out_should_schedule(true, false, true));
            assert!(!mouse_out_should_schedule(false, false, false));
        }

        #[core::prelude::v1::test]
        fn decides_sync_and_keyboard_actions() {
            assert_eq!(sync_action(false, false, false, false, false), SyncAction::Nothing);
            assert_eq!(sync_action(true, false, true, true, false), SyncAction::Hide);
            assert_eq!(sync_action(true, true, false, true, false), SyncAction::Hide);
            assert_eq!(sync_action(true, true, true, false, true), SyncAction::Nothing);
            assert_eq!(sync_action(true, true, true, true, true), SyncAction::Rebuild);
            assert_eq!(sync_action(true, true, true, true, false), SyncAction::Reposition);

            assert_eq!(key_action("Tab", true, true, false, false, false, false, false, 2, true), KeyAction::Ignore);
            assert_eq!(key_action("Tab", false, true, false, false, false, false, false, 2, true), KeyAction::RevealAndFocus);
            assert_eq!(key_action("Escape", false, false, false, true, true, false, false, 2, false), KeyAction::Escape { from_bubble: true, handled: true });
            assert_eq!(key_action("Escape", false, true, false, true, false, false, false, 2, false), KeyAction::Escape { from_bubble: false, handled: true });
            assert_eq!(key_action("Escape", false, false, false, true, false, false, false, 2, false), KeyAction::Escape { from_bubble: false, handled: false });
            assert_eq!(key_action("Tab", false, true, false, true, false, false, false, 2, false), KeyAction::FocusFirst);
            assert_eq!(key_action("Tab", false, false, false, true, false, false, false, 0, false), KeyAction::NoButtons);
            assert_eq!(key_action("Tab", false, false, false, true, true, false, true, 2, false), KeyAction::ReturnToAnchor);
            assert_eq!(key_action("Tab", false, false, true, true, true, true, false, 2, false), KeyAction::ReturnToAnchor);
            assert_eq!(key_action("Tab", false, false, false, true, true, false, false, 2, false), KeyAction::Native);
            assert_eq!(key_action("Tab", false, false, false, true, false, false, false, 2, false), KeyAction::Ignore);
            assert_eq!(key_action("ArrowDown", false, true, false, true, true, false, false, 2, false), KeyAction::Ignore);
        }

        #[core::prelude::v1::test]
        fn parses_css_token_pixels() {
            assert_eq!(token_px("150", 99.0), 150.0);
            assert_eq!(token_px(" 12.5px ", 99.0), 12.5);
            assert_eq!(token_px("var(--x)", 99.0), 99.0);
            assert_eq!(token_px("", 99.0), 99.0);
            assert_eq!(token_px("-2", 99.0), -2.0);
        }
    }
}

pub fn link_tooltip_anchor_of(candidate: &link_tooltip_logic::AnchorCandidate) -> Option<&str> {
    if link_tooltip_logic::is_tooltip_anchor(candidate) {
        candidate.href.as_deref()
    } else {
        None
    }
}

pub fn position(
    anchor: link_tooltip_logic::Rect,
    bubble_size: (f64, f64),
    viewport: (f64, f64),
) -> link_tooltip_logic::Placement {
    link_tooltip_logic::tooltip_placement(
        anchor,
        bubble_size,
        viewport,
        link_tooltip_logic::GAP_FALLBACK,
        link_tooltip_logic::MARGIN_FALLBACK,
    )
}

pub fn suppressed(any_menu_open: bool) -> bool {
    any_menu_open
}

pub fn build_action(id: &'static str, label: &str, icon: &'static str) -> link_tooltip_logic::TooltipActionItem {
    link_tooltip_logic::TooltipActionItem {
        id,
        label: label.to_string(),
        icon,
    }
}

pub fn on_mouseout(
    state: &mut link_tooltip_logic::LinkTooltipState,
    target_in_anchor: bool,
    related_in_anchor: bool,
    related_in_bubble: bool,
) {
    if state.anchor_id.is_none() {
        return;
    }
    if link_tooltip_logic::mouse_out_should_schedule(target_in_anchor, related_in_anchor, related_in_bubble) {
        state.schedule_hide();
    }
}

pub fn on_focusin(
    state: &mut link_tooltip_logic::LinkTooltipState,
    focus_visible: bool,
    anchor_id: Option<&str>,
    is_suppressed: bool,
) {
    if !focus_visible {
        return;
    }
    if let Some(id) = anchor_id {
        state.show(id, is_suppressed);
    }
}

pub fn on_focusout(
    state: &mut link_tooltip_logic::LinkTooltipState,
    target_is_anchor: bool,
    related_in_bubble: bool,
) {
    if !target_is_anchor {
        return;
    }
    if link_tooltip_logic::focus_out_should_schedule(related_in_bubble) {
        state.schedule_hide();
    }
}

pub fn on_key_down(
    state: &mut link_tooltip_logic::LinkTooltipState,
    key: &str,
    ime: bool,
    target_is_anchor: bool,
    shift: bool,
    target_in_bubble: bool,
    target_is_first_button: bool,
    target_is_last_button: bool,
    button_count: usize,
) -> link_tooltip_logic::KeyAction {
    let action = link_tooltip_logic::key_action(
        key,
        ime,
        target_is_anchor,
        shift,
        state.visible,
        target_in_bubble,
        target_is_first_button,
        target_is_last_button,
        button_count,
        state.show_timer_pending,
    );
    match action {
        link_tooltip_logic::KeyAction::Escape { .. } | link_tooltip_logic::KeyAction::ReturnToAnchor => {
            state.hide();
        }
        link_tooltip_logic::KeyAction::FocusFirst | link_tooltip_logic::KeyAction::RevealAndFocus => {
            state.clear_show_timer();
            state.focused_button = Some(0);
        }
        _ => {}
    }
    action
}

pub fn on_click_capture(state: &mut link_tooltip_logic::LinkTooltipState, inside_bubble: bool) {
    state.on_click_capture(inside_bubble);
}

pub fn hide_link_tooltip_if_anchor_within(
    state: &mut link_tooltip_logic::LinkTooltipState,
    is_within: bool,
) -> bool {
    state.hide_if_anchor_within(is_within)
}

pub fn ensure_link_tooltip(
    state: &mut link_tooltip_logic::LinkTooltipState,
) -> bool {
    state.ensure_started()
}
