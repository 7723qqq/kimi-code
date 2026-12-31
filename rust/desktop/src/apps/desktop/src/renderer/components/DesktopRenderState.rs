#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

fn browser_surface_should_be_visible(active: bool, panel_visible: bool, has_page: bool, occluded: bool) -> bool {
    active && panel_visible && has_page && !occluded
}

impl Desktop {
    pub(crate) fn render_sync_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_native_browser_tabs(window, cx);
        self.bridge_process_deferred(window, cx);
        self.sync_native_side_chat_focus(window, cx);
        if self.auth_signed_in == Some(false) || self.managed_switching_key.is_some() {
            self.cancel_quota_reset_requests(cx);
            if let Ok(http) = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http() {
                crate::apps::desktop::src::renderer::lib::feedbackReceipt::clear_native_feedback_accounts(&http);
            }
        }
        if !self.panel_open || self.panel_page != PanelPage::Files || !window.is_window_active() {
            self.files_tree_resize_finish(cx);
        }
        let panel_visible = self.onboarded && self.panel_open && self.panel_page == PanelPage::Browser
            && f32::from(window.viewport_size().width) > MOBILE_MAX_W;
        let occluded = self.panel_add_open || self.panel_ctx_menu.is_some()
            || self.pr_preview_modal.props.open || self.runtime_env_open || self.quit_confirm_pending || self.screenshot_active
            || self.media_viewer.is_some() || self.search_open || self.help_open || self.goal_optimize.open
            || self.browser_annotation_discard_pending.is_some()
            || crate::apps::desktop::src::renderer::components::feedback::GlobalFeedbackDialog::native_global_feedback_open()
            || crate::apps::desktop::src::renderer::components::feedback::FeedbackLogin::login_open()
            || crate::apps::desktop::src::renderer::lib::browserOverlayDialog::browser_overlay_app_dialog_open();
        for (index, tab) in self.browser_tabs.iter().enumerate() {
            let Some(view) = &tab.view else { continue; };
            let view = view.read(cx);
            let visible = browser_surface_should_be_visible(index == self.browser_active_tab, panel_visible, !tab.url.is_empty(), occluded);
            if view.visible() != visible {
                if let Err(error) = view.set_visible(visible) {
                    crate::apps::desktop::src::main::diagnostics::log::warn(&format!("Browser native visibility update failed: {error}"));
                }
            }
        }
        if self.panel_open && self.panel_page == PanelPage::Browser {
            self.browser_sync_active();
            let input = self.browser_input.clone();
            if !input.read(cx).focus_handle(cx).is_focused(window) {
                let address = self.browser_display_address();
                if input.read(cx).value().as_ref() != address.as_str() { input.update(cx, |input, cx| input.set_value(address, window, cx)); }
            }
        }
        {
            let wb = window.window_bounds();
            let wb_bounds = match wb {
                gpui_kit::WindowBounds::Windowed(b)
                | gpui_kit::WindowBounds::Maximized(b)
                | gpui_kit::WindowBounds::Fullscreen(b) => b,
            };
            self.bridge_win_origin = (
                f32::from(wb_bounds.origin.x),
                f32::from(wb_bounds.origin.y),
                window.scale_factor(),
            );
        }
        self.settings_btn_counter.set(0);
    }

    pub(crate) fn render_apply_window_mode(&mut self, window: &mut Window) {
        if self.window_mode_applied.as_deref() != Some(self.window_mode_pref.as_str()) {
            let want_full = self.window_mode_pref == "fullscreen";
            if want_full != window.is_fullscreen() {
                window.toggle_fullscreen();
            }
            self.window_mode_applied = Some(self.window_mode_pref.clone());
        }
    }

    pub(crate) fn render_reset_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clear_input_pending {
            self.clear_input_pending = false;
            self.has_input_text = false;
            let input = self.input.clone();
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        }
        if let Some((text, cursor)) = self.input_paste_rewrite_pending.take() {
            self.pasted_rewrite_guard = true;
            self.input_last_value = text.clone();
            let input = self.input.clone();
            input.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
                state.set_selected_range(cursor..cursor, cx);
            });
        }
        if let Some(text) = self.input_refill_pending.take() {
            self.has_input_text = !text.is_empty();
            let input = self.input.clone();
            input.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        if self.side_clear_pending {
            self.side_clear_pending = false;
            let input = self.side_input.clone();
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        }
        if self.goal_clear_pending {
            self.goal_clear_pending = false;
            let input = self.goal_input.clone();
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        }
        if self.cron_clear_pending {
            self.cron_clear_pending = false;
            let cron_in = self.cron_in.clone();
            cron_in.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            let cron_prompt = self.cron_prompt_in.clone();
            cron_prompt.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        }
        for (input_ent, text) in std::mem::take(&mut self.agent_prefill_pending) {
            input_ent.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        if let Some(text) = self.host_fill_pending.take() {
            let input = self.host_target_in.clone();
            input.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        if let Some(text) = self.workspace_root_pending.take() {
            let input = self.workspace_root_in.clone();
            input.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        if let Some(text) = self.config_prefill_pending.take() {
            let input = self.config_json_in.clone();
            input.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        if let Some((pid, pname, ptype, purl, pmodels)) = self.provider_prefill_pending.take() {
            let v = (self.provider_id_in.clone(), pid);
            v.0.update(cx, |state, cx| state.set_value(&v.1, window, cx));
            let v = (self.provider_name_in.clone(), pname);
            v.0.update(cx, |state, cx| state.set_value(&v.1, window, cx));
            let v = (self.provider_type_in.clone(), ptype);
            v.0.update(cx, |state, cx| state.set_value(&v.1, window, cx));
            let v = (self.provider_url_in.clone(), purl);
            v.0.update(cx, |state, cx| state.set_value(&v.1, window, cx));
            let v = (self.provider_models_in.clone(), pmodels);
            v.0.update(cx, |state, cx| state.set_value(&v.1, window, cx));
        }
        for (input_ent, text) in std::mem::take(&mut self.provider_extra_prefill) {
            input_ent.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        if self.provider_clear_pending {
            self.provider_clear_pending = false;
            for input in [
                self.provider_id_in.clone(),
                self.provider_name_in.clone(),
                self.provider_type_in.clone(),
                self.provider_url_in.clone(),
                self.provider_key_in.clone(),
                self.provider_models_in.clone(),
                self.provider_key_env_in.clone(),
                self.provider_default_model_in.clone(),
                self.provider_headers_in.clone(),
                self.provider_env_in.clone(),
                self.provider_models_json_in.clone(),
                self.provider_maxctx_in.clone(),
                self.registry_url_in.clone(),
                self.registry_key_in.clone(),
                self.catalog_base_url_in.clone(),
            ] {
                input.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                });
            }
        }
    }
}

#[cfg(test)]
mod native_browser_visibility_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn browser_surface_requires_an_active_rendered_page_without_a_covering_dialog() {
        for active in [false, true] {
            for panel in [false, true] {
                for page in [false, true] {
                    for dialog in [false, true] {
                        assert_eq!(browser_surface_should_be_visible(active, panel, page, dialog), active && panel && page && !dialog);
                    }
                }
            }
        }
    }

    #[core::prelude::v1::test]
    fn browser_surface_hides_background_tabs_and_restores_the_same_selected_page() {
        let visibility = |selected, panel, dialog| (0..3).map(|index| browser_surface_should_be_visible(index == selected, panel, true, dialog)).collect::<Vec<_>>();
        assert_eq!(visibility(1, true, false), vec![false, true, false]);
        assert_eq!(visibility(1, false, false), vec![false, false, false]);
        assert_eq!(visibility(1, true, true), vec![false, false, false]);
        assert_eq!(visibility(2, true, false), vec![false, false, true]);
    }
}
