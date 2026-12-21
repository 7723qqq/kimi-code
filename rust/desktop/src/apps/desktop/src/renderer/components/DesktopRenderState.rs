#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

impl Desktop {
    pub(crate) fn render_sync_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bridge_process_deferred(window, cx);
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
