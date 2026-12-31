//! Mirror of `apps/desktop/src/renderer/components/DesktopAnnouncementDialog.vue` (151 lines).
//!
//! Declarative Vue template (Dialog + image/video media + title/maintext +
//! buttons). The interactive behaviour lives in
//! `renderer::composables::useDesktopAnnouncement` and
//! `renderer::lib::desktopAnnouncement`; this file adds the GPUI renderer and
//! the Desktop host bridge that fetches/shows/dismisses the announcement.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::diagnostics::track::track_desktop_event;
use crate::apps::desktop::src::renderer::composables::useDesktopAnnouncement::{
    DesktopAnnouncementController, DesktopAnnouncementHost, RESOURCE_CONFIG_NAME,
};
use crate::apps::desktop::src::renderer::internal_page::internal_page::{
    new_session_composer_text, parse_internal_page, InternalPage,
};
use crate::apps::desktop::src::renderer::lib::desktopAnnouncement::{
    announcement_text, visible_announcement_buttons,
};
use crate::packages::product::src::resource_configs::common::desktop_announcement::{
    DesktopAnnouncement, DesktopAnnouncementButton, DesktopAnnouncementMedia,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/DesktopAnnouncementDialog.vue";
pub const TS_LINES: usize = 151;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub announcement: Value,
}

pub fn announcement_can_open_internal(link: &str, signed_in: bool) -> bool {
    match parse_internal_page(link) {
        Some(InternalPage::Login) => !signed_in,
        Some(_) => true,
        None => false,
    }
}

struct GpuiAnnouncementHost {
    business: Option<bool>,
    item: Option<Value>,
    signed_in: bool,
    marked: Option<(String, String)>,
    external: Option<String>,
    internal: Option<String>,
    events: Vec<(String, Value)>,
}

impl DesktopAnnouncementHost for GpuiAnnouncementHost {
    fn in_business_workspace(&mut self) -> Option<bool> {
        self.business
    }

    fn fetch_resource_config_item(
        &mut self,
        _name: &str,
        _client_version: &str,
    ) -> Result<Option<Value>, String> {
        Ok(self.item.clone())
    }

    fn preload_media(&mut self, media: &DesktopAnnouncementMedia) -> bool {
        !media.url.trim().is_empty()
    }

    fn mark_resource_config_item_shown(&mut self, name: &str, id: &str) {
        self.marked = Some((name.to_string(), id.to_string()));
    }

    fn open_external(&mut self, url: &str) {
        self.external = Some(url.to_string());
    }

    fn open_internal_page(&mut self, link: &str) -> bool {
        if announcement_can_open_internal(link, self.signed_in) {
            self.internal = Some(link.to_string());
            true
        } else {
            false
        }
    }

    fn track(&mut self, event: &str, properties: &Value) {
        self.events.push((event.to_string(), properties.clone()));
    }
}

impl Desktop {
    pub fn announcement_business_workspace(&self) -> Option<bool> {
        match self.auth_signed_in {
            None => None,
            Some(false) => Some(false),
            Some(true) => {
                if self.managed_workspaces_loaded {
                    if let Some(current) =
                        self.managed_workspaces.iter().find(|workspace| workspace.current)
                    {
                        return Some(current.kind == "business");
                    }
                    if !self.auth_workspace_name.is_empty() {
                        return Some(true);
                    }
                    return Some(false);
                }
                if !self.auth_workspace_name.is_empty() {
                    Some(true)
                } else if self.managed_workspaces_error.is_some() {
                    Some(false)
                } else {
                    None
                }
            }
        }
    }

    fn announcement_host(&self, item: Option<Value>) -> GpuiAnnouncementHost {
        GpuiAnnouncementHost {
            business: self.announcement_business_workspace(),
            item,
            signed_in: self.auth_signed_in == Some(true),
            marked: None,
            external: None,
            internal: None,
            events: Vec::new(),
        }
    }

    fn announcement_apply_host(
        &mut self,
        host: GpuiAnnouncementHost,
        cx: &mut Context<Self>,
    ) {
        if let Some((name, id)) = host.marked {
            let _ = self.cmd_tx.send(UiCmd::ResourceConfigShown(name, id));
        }
        for (event, properties) in host.events {
            track_desktop_event(&event, properties);
        }
        if let Some(url) = host.external {
            open_url(&url);
        }
        if let Some(link) = host.internal {
            self.announcement_open_internal(&link, cx);
        }
    }

    pub fn announcement_maybe_evaluate(&mut self) {
        if self.announcement_evaluated || !self.onboarded {
            return;
        }
        if self.meta_info.is_none() || self.auth_signed_in.is_none() {
            return;
        }
        if self.managed_workspaces_loading || self.ui_pref_loading {
            return;
        }
        if self.auth_signed_in == Some(true)
            && !self.managed_workspaces_loaded
            && self.managed_workspaces_error.is_none()
        {
            return;
        }
        self.announcement_evaluated = true;
        self.announcement_fetch_pending = true;
        let _ = self.cmd_tx.send(UiCmd::ResourceConfigFetch(
            RESOURCE_CONFIG_NAME.to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
        ));
    }

    pub fn announcement_on_resource_item(
        &mut self,
        name: &str,
        item: Option<Value>,
        cx: &mut Context<Self>,
    ) {
        if name != RESOURCE_CONFIG_NAME {
            return;
        }
        self.announcement_fetch_pending = false;
        let Some(item) = item else {
            return;
        };
        let mut host = self.announcement_host(Some(item));
        let version = env!("CARGO_PKG_VERSION");
        if self.announcement.evaluate(true, version, &mut host) {
            self.announcement.show(&mut host);
        }
        self.announcement_apply_host(host, cx);
        cx.notify();
    }

    pub fn announcement_on_shown_result(
        &mut self,
        _name: &str,
        _id: &str,
        _ok: bool,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
    }

    pub fn announcement_click_button(
        &mut self,
        button: &DesktopAnnouncementButton,
        cx: &mut Context<Self>,
    ) {
        let mut host = self.announcement_host(None);
        self.announcement.click_button(button, &mut host);
        self.announcement_apply_host(host, cx);
        cx.notify();
    }

    pub fn announcement_dismiss(&mut self, cx: &mut Context<Self>) {
        let mut host = self.announcement_host(None);
        self.announcement.dismiss(&mut host);
        self.announcement_apply_host(host, cx);
        cx.notify();
    }

    pub fn announcement_open_internal(&mut self, link: &str, cx: &mut Context<Self>) -> bool {
        let Some(page) = parse_internal_page(link) else {
            return false;
        };
        match page {
            InternalPage::Login => {
                if self.auth_signed_in != Some(true) {
                    self.start_login_flow(None, cx);
                }
            }
            InternalPage::Settings { tab } => {
                self.open_settings_section(&tab, cx);
            }
            InternalPage::Plugins { view } => {
                self.open_settings_section("plugins", cx);
                let _ = view;
            }
            InternalPage::PluginDetail { plugin_id } => {
                self.open_settings_section("plugins", cx);
                let _ = self.cmd_tx.send(UiCmd::PluginInfoFetch(plugin_id));
            }
            InternalPage::NewSession(options) => {
                if let Some(model_id) = options.model_id.as_deref() {
                    self.cc_default_model = model_id.to_string();
                }
                let skill = options
                    .skill_id
                    .as_deref()
                    .map(|id| (id, id));
                let text = new_session_composer_text(options.prompt.as_deref(), skill);
                if text.is_empty() {
                    let _ = self.cmd_tx.send(UiCmd::NewSession(
                        self.swarm_on,
                        self.tower_on,
                        self.new_session_worktree_request(),
                    ));
                } else {
                    let _ = self.cmd_tx.send(UiCmd::NewSessionWithText(
                        text,
                        Vec::new(),
                        Vec::new(),
                        self.swarm_on,
                        self.tower_on,
                        self.new_session_worktree_request(),
                    ));
                }
            }
        }
        true
    }

    pub fn announcement_dialog_el(
        &mut self,
        th: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let announcement: DesktopAnnouncement = self.announcement.current()?.clone();
        let locale = self.locale();
        let signed_in = self.auth_signed_in == Some(true);
        let buttons = visible_announcement_buttons(&announcement, |link| {
            announcement_can_open_internal(link, signed_in)
        });
        let title = announcement_text(&announcement.title, locale.as_str());
        let body = announcement_text(&announcement.maintext, locale.as_str());
        let panel_w = if announcement.size == "large" { 560.0 } else { 360.0 };
        let media_h = if announcement.size == "large" { 300.0 } else { 200.0 };
        let pad = if announcement.size == "large" { 24.0 } else { 16.0 };
        let mut media = div()
            .relative()
            .w_full()
            .h(px(media_h))
            .overflow_hidden()
            .bg(th.scrim)
            .flex()
            .items_center()
            .justify_center();
        if announcement.media.r#type == "image" {
            media = media.child(
                img(announcement.media.url.clone())
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Cover),
            );
        } else {
            media = media.child(
                div()
                    .text_size(px(28.))
                    .text_color(th.muted)
                    .child("▶"),
            );
            let muted = self.announcement_muted;
            let mute_label = if muted {
                t(locale, "mediaPreview.unmute")
            } else {
                t(locale, "mediaPreview.mute")
            };
            media = media.child(
                div()
                    .id("announcement-mute")
                    .absolute()
                    .left(px(16.))
                    .bottom(px(16.))
                    .w(px(32.))
                    .h(px(32.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(th.scrim)
                    .text_size(px(12.))
                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                    .child(if muted { "🔇" } else { "🔊" })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            cx.stop_propagation();
                            this.announcement_muted = !this.announcement_muted;
                            cx.notify();
                        }),
                    ),
            );
            let _ = mute_label;
        }
        let mut panel = div()
            .id("desktop-announcement-panel")
            .w(px(panel_w))
            .max_w(relative(0.92))
            .max_h(relative(0.92))
            .overflow_y_scroll()
            .rounded(px(18.))
            .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                cx.stop_propagation();
            })
            .child(media)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px(px(pad))
                    .pt(px(pad))
                    .pb(px(16.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(24.))
                            .text_color(th.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .text_color(th.muted)
                            .child(body),
                    ),
            );
        if !buttons.is_empty() {
            let mut footer = div()
                .flex()
                .flex_row()
                .justify_end()
                .gap_2()
                .px(px(pad))
                .pb(px(pad));
            for (ix, button) in buttons.into_iter().enumerate() {
                let label = announcement_text(&button.text, locale.as_str());
                let primary = button.role == "primary";
                let button_owned = button.clone();
                footer = footer.child(
                    div()
                        .id(("desktop-announcement-button", ix))
                        .h(px(32.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .border(px(1.))
                        .border_color(if primary { th.accent } else { th.line })
                        .bg(if primary { th.accent } else { th.bg })
                        .text_size(px(13.))
                        .font_weight(if primary {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if primary { th.bg } else { th.text })
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                this.announcement_click_button(&button_owned, cx);
                            }),
                        ),
                );
            }
            panel = panel.child(footer);
        }
        Some(
            div()
                .id("desktop-announcement-overlay")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(th.scrim)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        cx.stop_propagation();
                        this.announcement_dismiss(cx);
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn internal_announcement_links_validate_signed_in_state() {
        assert!(announcement_can_open_internal("settings/account", false));
        assert!(announcement_can_open_internal("plugins/marketplace", false));
        assert!(announcement_can_open_internal("auth/login", false));
        assert!(!announcement_can_open_internal("auth/login", true));
        assert!(!announcement_can_open_internal("nope", false));
    }
}
