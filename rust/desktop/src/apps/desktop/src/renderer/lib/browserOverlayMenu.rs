//! Port of `apps/desktop/src/renderer/lib/browserOverlayMenu.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::modelSelectMenu::{ModelSelectMenuAction, ModelSelectMenuPayload};
use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserOverlayMenu.ts";
pub const TS_LINES: usize = 338;

pub const TS_FUNCTIONS: &[&str] = &["toPlainModelMenuPayload", "registerBrowserOverlayMenu"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserOverlayMenuRegistration", "interface"),
    ("BrowserOverlayMenuHandle", "interface"),
    ("toPlainModelMenuPayload", "function"),
    ("registerBrowserOverlayMenu", "function"),
];

pub const DEFAULT_MENU_WIDTH: f64 = 220.0;
pub const DEFAULT_MENU_OFFSET: f64 = 4.0;
pub const DEFAULT_MENU_PLACEMENT: &str = "bottom-end";
pub const MAX_HIGHLIGHT_QUERY: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayHostBridge {
    pub browserOverlaySupported: bool,
    pub browserOverlayOpenMenu: Value,
    pub browserOverlayCloseMenu: Value,
    pub onBrowserOverlayAction: Value,
    pub onBrowserOverlayClosed: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayMenuRegistration {
    pub id: String,
    pub items: Value,
    pub modelMenu: Value,
    pub footerStart: Value,
    pub highlightQuery: Value,
    pub onSelect: Value,
    pub onModelAction: Value,
    pub onClose: Value,
    pub onDismiss: Value,
    pub width: f64,
    pub maxHeight: f64,
    pub autoWidth: bool,
    pub preserveFocus: bool,
    pub submitOnCtrlEnter: bool,
    pub placement: Value,
    pub offset: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayShowOptions {
    pub placement: Value,
    pub offset: f64,
    pub initialFocus: Value,
    pub preserveFocus: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayAnchorOptions {
    pub focusReturn: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayMenuHandle {
    pub available: bool,
    pub request: Value,
    pub open: Value,
    pub closing: Value,
    pub show: Value,
    pub showAt: Value,
    pub toggle: Value,
    pub refresh: Value,
    pub close: Value,
    pub dispose: Value,
}

fn copy_model(model: &Value) -> Value {
    let mut out = Map::new();
    for key in ["id", "provider", "model", "displayName", "maxContextSize", "capabilities", "supportEfforts", "defaultEffort"] {
        if let Some(value) = model.get(key) {
            if !value.is_null() {
                out.insert(key.to_string(), value.clone());
            }
        }
    }
    Value::Object(out)
}

/// TS `toPlainModelMenuPayload`: deep-copies every array/record so callers
/// cannot mutate the live store payload through the overlay request.
pub fn to_plain_model_menu_payload(payload: &ModelSelectMenuPayload) -> Value {
    let mut out = Map::new();
    out.insert("models".into(), Value::Array(payload.models.iter().map(copy_model).collect()));
    out.insert("recentModels".into(), Value::Array(payload.recent_models.iter().map(copy_model).collect()));
    out.insert("providerModels".into(), Value::Array(payload.provider_models.iter().map(copy_model).collect()));
    out.insert(
        "providers".into(),
        Value::Array(
            payload
                .providers
                .iter()
                .map(|provider| json!({ "id": provider.id, "label": provider.label }))
                .collect(),
        ),
    );
    out.insert("activeProvider".into(), json!(payload.active_provider));
    out.insert("activeProviderLabel".into(), json!(payload.active_provider_label));
    if let Some(current) = &payload.current_model_id {
        out.insert("currentModelId".into(), json!(current));
    }
    if let Some(effort) = &payload.current_effort {
        out.insert("currentEffort".into(), json!(effort));
    }
    if let Some(default) = &payload.default_model_id {
        out.insert("defaultModelId".into(), json!(default));
    }
    if !payload.effort_descriptions.is_empty() {
        out.insert("effortDescriptions".into(), Value::Object(payload.effort_descriptions.clone()));
    }
    if !payload.options.is_empty() {
        let options: Vec<Value> = payload
            .options
            .iter()
            .map(|option| {
                let mut item = Map::new();
                item.insert("id".into(), json!(option.id));
                item.insert("label".into(), json!(option.label));
                if let Some(description) = &option.description {
                    item.insert("description".into(), json!(description));
                }
                if let Some(value) = &option.value {
                    item.insert("value".into(), json!(value));
                }
                if option.selected {
                    item.insert("selected".into(), json!(true));
                }
                if option.disabled {
                    item.insert("disabled".into(), json!(true));
                }
                item.insert("placement".into(), json!(option.placement));
                Value::Object(item)
            })
            .collect();
        out.insert("options".into(), Value::Array(options));
    }
    Value::Object(out)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayOpenInput {
    pub anchor: Value,
    pub refreshing: bool,
    pub placement: Option<String>,
    pub offset: Option<f64>,
    pub initial_focus: Option<String>,
    pub preserve_focus: Option<bool>,
    pub items: Vec<Value>,
    pub model_menu: Option<Value>,
    pub footer_start: Option<f64>,
    pub highlight_query: Option<String>,
    pub width: Option<f64>,
    pub max_height: Option<f64>,
    pub auto_width: bool,
    pub submit_on_ctrl_enter: bool,
}

/// TS `browserOverlayOpenMenu` request body: options fall back to the
/// registration, then to the shared defaults; the query is capped at 1024.
pub fn build_open_menu_request(menu_id: &str, input: &OverlayOpenInput) -> Value {
    let mut out = Map::new();
    out.insert("menuId".into(), json!(menu_id));
    if input.refreshing {
        out.insert("refresh".into(), json!(true));
    }
    out.insert("anchor".into(), input.anchor.clone());
    out.insert("placement".into(), json!(input.placement.as_deref().unwrap_or(DEFAULT_MENU_PLACEMENT)));
    out.insert("offset".into(), json!(input.offset.unwrap_or(DEFAULT_MENU_OFFSET)));
    out.insert("width".into(), json!(input.width.unwrap_or(DEFAULT_MENU_WIDTH)));
    if let Some(max_height) = input.max_height {
        out.insert("maxHeight".into(), json!(max_height));
    }
    if input.auto_width {
        out.insert("autoWidth".into(), json!(true));
    }
    out.insert("initialFocus".into(), json!(input.initial_focus.as_deref().unwrap_or("none")));
    if let Some(preserve) = input.preserve_focus {
        out.insert("preserveFocus".into(), json!(preserve));
    }
    if input.submit_on_ctrl_enter {
        out.insert("submitOnCtrlEnter".into(), json!(true));
    }
    out.insert("items".into(), Value::Array(input.items.clone()));
    if let Some(model_menu) = &input.model_menu {
        out.insert("modelMenu".into(), model_menu.clone());
    }
    if let Some(footer_start) = input.footer_start {
        out.insert("footerStart".into(), json!(footer_start));
    }
    if let Some(query) = &input.highlight_query {
        let mut units = 0usize;
        let mut end = 0usize;
        for ch in query.chars() {
            let next = units + ch.len_utf16();
            if next > MAX_HIGHLIGHT_QUERY {
                break;
            }
            units = next;
            end += ch.len_utf8();
        }
        out.insert("query".into(), json!(&query[..end]));
    }
    Value::Object(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayAction {
    pub menu_id: String,
    pub item_id: String,
    pub keep_open: bool,
    pub model_action: Option<ModelSelectMenuAction>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OverlayActionEffect {
    Ignored,
    Model { action: ModelSelectMenuAction, finish: bool },
    Select { item_id: String, finish: bool },
}

/// TS `onBrowserOverlayAction`: ignores foreign menus, duplicates, and
/// dispatches model actions over item selection; the menu finishes unless
/// `keepOpen` is true.
pub fn route_overlay_action(action: &OverlayAction, native_menu_id: &str, disposed: bool, action_consumed: bool) -> OverlayActionEffect {
    if action.menu_id != native_menu_id || disposed || action_consumed {
        return OverlayActionEffect::Ignored;
    }
    let finish = !action.keep_open;
    match &action.model_action {
        Some(model_action) => OverlayActionEffect::Model { action: model_action.clone(), finish },
        None => OverlayActionEffect::Select { item_id: action.item_id.clone(), finish },
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayClosed {
    pub menu_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayClosedEffect {
    pub consumed: bool,
    pub refocus: bool,
    pub finish: bool,
    pub notify_close: bool,
    pub notify_dismiss: bool,
}

/// TS `onBrowserOverlayClosed`: a non-`action` close consumes the next action,
/// Escape (or a pending refocus) returns focus, and `dismiss` also notifies.
pub fn route_overlay_closed(closed: &OverlayClosed, native_menu_id: &str, disposed: bool, pending_refocus: bool) -> OverlayClosedEffect {
    if closed.menu_id != native_menu_id || disposed {
        return OverlayClosedEffect::default();
    }
    let refocus = pending_refocus || closed.reason == "escape";
    OverlayClosedEffect {
        consumed: closed.reason != "action",
        refocus,
        finish: true,
        notify_close: true,
        notify_dismiss: closed.reason == "dismiss",
    }
}

/// TS `refresh`: only while open, not closing, and anchored.
pub fn can_refresh(open: bool, close_pending: bool, has_anchor: bool) -> bool {
    open && !close_pending && has_anchor
}

/// TS `watch(openDialogCount)`: a newly opened dialog closes the menu.
pub fn should_close_for_dialog(count: i64, previous: i64) -> bool {
    count > previous
}

/// The bridge is usable only when supported and all four methods exist.
pub fn overlay_bridge_available(supported: bool, has_open: bool, has_close: bool, has_action: bool, has_closed: bool) -> bool {
    supported && has_open && has_close && has_action && has_closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn copies_model_payload_defensively() {
        let payload = ModelSelectMenuPayload {
            models: vec![json!({ "id": "m1", "provider": "p", "model": "k", "maxContextSize": 100, "displayName": null })],
            recent_models: vec![json!({ "id": "m2", "provider": "p", "model": "k2", "maxContextSize": 50 })],
            provider_models: vec![],
            providers: vec![crate::packages::app_core::src::lib::modelSelectMenu::ModelSelectMenuProvider {
                id: "p".into(),
                label: "P".into(),
            }],
            active_provider: "p".into(),
            active_provider_label: "P".into(),
            current_model_id: Some("m1".into()),
            ..Default::default()
        };
        let plain = to_plain_model_menu_payload(&payload);
        assert_eq!(plain["models"][0]["id"], json!("m1"));
        assert!(plain["models"][0].get("displayName").is_none());
        assert_eq!(plain["recentModels"][0]["id"], json!("m2"));
        assert_eq!(plain["providers"][0], json!({ "id": "p", "label": "P" }));
        assert_eq!(plain["currentModelId"], json!("m1"));
        assert!(plain.get("currentEffort").is_none());
        assert!(plain.get("options").is_none());
        assert!(plain.get("effortDescriptions").is_none());
    }

    #[core::prelude::v1::test]
    fn builds_open_request_with_defaults_and_cap() {
        let input = OverlayOpenInput {
            anchor: json!({ "x": 1, "y": 2, "width": 3, "height": 4 }),
            items: vec![json!({ "id": "i1" })],
            highlight_query: Some("q".repeat(2000)),
            ..Default::default()
        };
        let request = build_open_menu_request("menu-1", &input);
        assert_eq!(request["menuId"], json!("menu-1"));
        assert_eq!(request["placement"], json!("bottom-end"));
        assert_eq!(request["offset"], json!(4.0));
        assert_eq!(request["width"], json!(220.0));
        assert_eq!(request["initialFocus"], json!("none"));
        assert_eq!(request["query"].as_str().unwrap().chars().count(), MAX_HIGHLIGHT_QUERY);
        assert!(request.get("refresh").is_none());
        assert!(request.get("maxHeight").is_none());
        assert!(request.get("preserveFocus").is_none());

        let refreshing = OverlayOpenInput {
            refreshing: true,
            placement: Some("top".into()),
            offset: Some(10.0),
            preserve_focus: Some(true),
            submit_on_ctrl_enter: true,
            auto_width: true,
            max_height: Some(300.0),
            footer_start: Some(2.0),
            model_menu: Some(json!({ "models": [] })),
            ..Default::default()
        };
        let request = build_open_menu_request("menu-2", &refreshing);
        assert_eq!(request["refresh"], json!(true));
        assert_eq!(request["placement"], json!("top"));
        assert_eq!(request["offset"], json!(10.0));
        assert_eq!(request["preserveFocus"], json!(true));
        assert_eq!(request["submitOnCtrlEnter"], json!(true));
        assert_eq!(request["autoWidth"], json!(true));
        assert_eq!(request["maxHeight"], json!(300.0));
        assert_eq!(request["footerStart"], json!(2.0));
        assert_eq!(request["modelMenu"], json!({ "models": [] }));
    }

    #[core::prelude::v1::test]
    fn routes_actions_and_closed_events() {
        let action = OverlayAction {
            menu_id: "m".into(),
            item_id: "i".into(),
            keep_open: false,
            model_action: None,
        };
        assert_eq!(
            route_overlay_action(&action, "m", false, false),
            OverlayActionEffect::Select { item_id: "i".into(), finish: true }
        );
        assert_eq!(route_overlay_action(&action, "other", false, false), OverlayActionEffect::Ignored);
        assert_eq!(route_overlay_action(&action, "m", true, false), OverlayActionEffect::Ignored);
        assert_eq!(route_overlay_action(&action, "m", false, true), OverlayActionEffect::Ignored);
        let keeping = OverlayAction { keep_open: true, ..action.clone() };
        assert_eq!(
            route_overlay_action(&keeping, "m", false, false),
            OverlayActionEffect::Select { item_id: "i".into(), finish: false }
        );
        let model = OverlayAction {
            model_action: Some(ModelSelectMenuAction::SelectEffort { effort: "high".into() }),
            ..action.clone()
        };
        assert!(matches!(route_overlay_action(&model, "m", false, false), OverlayActionEffect::Model { finish: true, .. }));

        let escape = route_overlay_closed(&OverlayClosed { menu_id: "m".into(), reason: "escape".into() }, "m", false, false);
        assert_eq!(escape, OverlayClosedEffect { consumed: true, refocus: true, finish: true, notify_close: true, notify_dismiss: false });
        let action_close = route_overlay_closed(&OverlayClosed { menu_id: "m".into(), reason: "action".into() }, "m", false, true);
        assert!(!action_close.consumed);
        assert!(action_close.refocus);
        let dismiss = route_overlay_closed(&OverlayClosed { menu_id: "m".into(), reason: "dismiss".into() }, "m", false, false);
        assert!(dismiss.notify_dismiss);
        let foreign = route_overlay_closed(&OverlayClosed { menu_id: "x".into(), reason: "dismiss".into() }, "m", false, false);
        assert_eq!(foreign, OverlayClosedEffect::default());
    }

    #[core::prelude::v1::test]
    fn gates_refresh_dialog_and_bridge() {
        assert!(can_refresh(true, false, true));
        assert!(!can_refresh(false, false, true));
        assert!(!can_refresh(true, true, true));
        assert!(!can_refresh(true, false, false));
        assert!(should_close_for_dialog(2, 1));
        assert!(!should_close_for_dialog(1, 1));
        assert!(!should_close_for_dialog(0, 1));
        assert!(overlay_bridge_available(true, true, true, true, true));
        assert!(!overlay_bridge_available(false, true, true, true, true));
        assert!(!overlay_bridge_available(true, true, false, true, true));
    }
}

pub trait BrowserOverlayMenuBridge {
    fn browser_overlay_supported(&self) -> bool;
    fn has_open_menu(&self) -> bool;
    fn has_close_menu(&self) -> bool;
    fn has_on_action(&self) -> bool;
    fn has_on_closed(&self) -> bool;
    fn browser_overlay_open_menu(&mut self, request: &Value);
    fn browser_overlay_close_menu(&mut self, menu_id: &str);
    fn register_external_menu_surface(&mut self) -> u64;
    fn release_external_menu_surface(&mut self, token: u64);
    fn document_has_focus(&self) -> bool;
    fn focus_trigger(&mut self, trigger_id: &str);
    fn on_select(&mut self, item_id: &str);
    fn on_model_action(&mut self, action: &ModelSelectMenuAction);
    fn on_close(&mut self, closed: &OverlayClosed);
    fn on_dismiss(&mut self);
    fn current_items(&self) -> Vec<Value>;
    fn next_menu_id(&mut self) -> String;
}

pub fn bridge_candidate(
    supported: bool,
    has_open: bool,
    has_close: bool,
    has_action: bool,
    has_closed: bool,
) -> Option<(bool, bool, bool, bool, bool)> {
    Some((supported, has_open, has_close, has_action, has_closed))
}

pub fn browser_overlay_bridge(bridge: &dyn BrowserOverlayMenuBridge) -> bool {
    overlay_bridge_available(
        bridge.browser_overlay_supported(),
        bridge.has_open_menu(),
        bridge.has_close_menu(),
        bridge.has_on_action(),
        bridge.has_on_closed(),
    )
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserOverlayMenuState {
    pub id: String,
    pub available: bool,
    pub open: bool,
    pub closing: bool,
    pub disposed: bool,
    pub native_menu_id: String,
    pub action_consumed: bool,
    pub pending_refocus: bool,
    pub surface_token: Option<u64>,
    pub trigger_id: Option<String>,
    pub toggle_trigger_id: Option<String>,
    pub current_anchor: Option<Value>,
    pub current_placement: Option<String>,
    pub current_offset: Option<f64>,
    pub width: f64,
    pub max_height: Option<f64>,
    pub auto_width: bool,
    pub preserve_focus: Option<bool>,
    pub submit_on_ctrl_enter: bool,
}

impl BrowserOverlayMenuState {
    pub fn request<T>(
        &self,
        bridge: &dyn BrowserOverlayMenuBridge,
        cancelled: bool,
        load: impl FnOnce() -> T,
    ) -> Option<T> {
        if self.disposed || cancelled {
            return None;
        }
        let result = load();
        if cancelled || self.disposed || !bridge.document_has_focus() {
            None
        } else {
            Some(result)
        }
    }

    pub fn finish(&mut self, bridge: &mut dyn BrowserOverlayMenuBridge, refocus: bool) {
        if !self.open && self.surface_token.is_none() {
            return;
        }
        self.open = false;
        self.closing = false;
        if let Some(tok) = self.surface_token.take() {
            bridge.release_external_menu_surface(tok);
        }
        self.toggle_trigger_id = None;
        self.current_anchor = None;
        if refocus {
            if let Some(target) = self.trigger_id.clone() {
                if !self.disposed && !self.open {
                    bridge.focus_trigger(&target);
                }
            }
        }
    }

    pub fn on_document_mousedown(
        &mut self,
        bridge: &mut dyn BrowserOverlayMenuBridge,
        inside_toggle_trigger: bool,
    ) {
        if inside_toggle_trigger {
            return;
        }
        self.close(bridge, false);
    }

    pub fn handle_action(
        &mut self,
        bridge: &mut dyn BrowserOverlayMenuBridge,
        action: &OverlayAction,
    ) {
        match route_overlay_action(action, &self.native_menu_id, self.disposed, self.action_consumed) {
            OverlayActionEffect::Ignored => {}
            OverlayActionEffect::Model { action, finish } => {
                if finish {
                    self.action_consumed = true;
                    self.finish(bridge, false);
                }
                bridge.on_model_action(&action);
            }
            OverlayActionEffect::Select { item_id, finish } => {
                if finish {
                    self.action_consumed = true;
                    self.finish(bridge, false);
                }
                bridge.on_select(&item_id);
            }
        }
    }

    pub fn handle_closed(
        &mut self,
        bridge: &mut dyn BrowserOverlayMenuBridge,
        closed: &OverlayClosed,
    ) {
        let eff = route_overlay_closed(closed, &self.native_menu_id, self.disposed, self.pending_refocus);
        if !eff.finish {
            return;
        }
        if eff.consumed {
            self.action_consumed = true;
        }
        self.pending_refocus = false;
        self.finish(bridge, eff.refocus);
        if eff.notify_close {
            bridge.on_close(closed);
        }
        if eff.notify_dismiss {
            bridge.on_dismiss();
        }
    }

    pub fn show_at(
        &mut self,
        bridge: &mut dyn BrowserOverlayMenuBridge,
        anchor: Value,
        placement: Option<&str>,
        offset: Option<f64>,
        focus_return: Option<&str>,
        refresh_opening: bool,
    ) {
        if !browser_overlay_bridge(bridge) || self.disposed {
            return;
        }
        let refreshing = refresh_opening && self.open && !self.closing;
        if !refreshing {
            self.native_menu_id = bridge.next_menu_id();
            self.action_consumed = false;
        }
        self.closing = false;
        self.current_anchor = Some(anchor.clone());
        self.current_placement = placement.map(str::to_string);
        self.current_offset = offset;
        self.trigger_id = focus_return.map(str::to_string);
        self.toggle_trigger_id = None;
        self.pending_refocus = false;
        if !self.open {
            self.open = true;
            self.surface_token = Some(bridge.register_external_menu_surface());
        }
        let req = build_open_menu_request(
            &self.native_menu_id,
            &OverlayOpenInput {
                refreshing,
                anchor,
                placement: self.current_placement.clone(),
                offset: self.current_offset,
                width: Some(self.width),
                max_height: self.max_height,
                auto_width: self.auto_width,
                preserve_focus: self.preserve_focus,
                submit_on_ctrl_enter: self.submit_on_ctrl_enter,
                items: bridge.current_items(),
                ..OverlayOpenInput::default()
            },
        );
        bridge.browser_overlay_open_menu(&req);
    }

    pub fn show(
        &mut self,
        bridge: &mut dyn BrowserOverlayMenuBridge,
        trigger_id: &str,
        anchor: Value,
        placement: Option<&str>,
        offset: Option<f64>,
    ) {
        self.show_at(bridge, anchor, placement, offset, Some(trigger_id), false);
        self.toggle_trigger_id = Some(trigger_id.to_string());
    }

    pub fn close(&mut self, bridge: &mut dyn BrowserOverlayMenuBridge, refocus: bool) {
        if !self.open {
            return;
        }
        self.pending_refocus = self.pending_refocus || refocus;
        if !browser_overlay_bridge(bridge) {
            let do_refocus = self.pending_refocus;
            self.pending_refocus = false;
            self.finish(bridge, do_refocus);
            return;
        }
        self.closing = true;
        bridge.browser_overlay_close_menu(&self.native_menu_id);
    }

    pub fn refresh(&mut self, bridge: &mut dyn BrowserOverlayMenuBridge) {
        if !can_refresh(self.open, self.closing, self.current_anchor.is_some()) {
            return;
        }
        let Some(anchor) = self.current_anchor.clone() else {
            return;
        };
        let trigger = self.toggle_trigger_id.clone();
        let placement = self.current_placement.clone();
        let offset = self.current_offset;
        let focus_return = self.trigger_id.clone();
        self.show_at(
            bridge,
            anchor,
            placement.as_deref(),
            offset,
            focus_return.as_deref(),
            true,
        );
        self.toggle_trigger_id = trigger;
    }

    pub fn toggle(
        &mut self,
        bridge: &mut dyn BrowserOverlayMenuBridge,
        trigger_id: &str,
        anchor: Value,
        placement: Option<&str>,
        offset: Option<f64>,
    ) {
        if self.open {
            self.close(bridge, true);
        } else {
            self.show(bridge, trigger_id, anchor, placement, offset);
        }
    }

    pub fn dispose(&mut self, bridge: &mut dyn BrowserOverlayMenuBridge) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        if self.open {
            bridge.browser_overlay_close_menu(&self.native_menu_id);
        }
        self.finish(bridge, false);
    }
}

pub fn register_browser_overlay_menu(
    id: &str,
    bridge: &dyn BrowserOverlayMenuBridge,
) -> BrowserOverlayMenuState {
    BrowserOverlayMenuState {
        id: id.to_string(),
        available: browser_overlay_bridge(bridge),
        width: 220.0,
        ..BrowserOverlayMenuState::default()
    }
}
