//! Port of `packages/app-components/src/chat/ToolCall.vue` (68 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::historyState::HistoryStateStore;
use crate::packages::app_components::src::chat::tool_calls::toolRegistry::{
    resolve_tool_renderer, ToolRenderer,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/ToolCall.vue";
pub const TS_LINES: usize = 68;

pub const TS_FUNCTIONS: &[&str] = &["scrollSurfaces", "onMounted", "onBeforeUnmount"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SCROLL_SURFACE_SELECTOR: &str = ".op, .hl-code, .tp-body.scroll";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
    pub resolveFilePath: Value,
    pub resolveImage: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCallViewState {
    pub renderer: ToolRenderer,
    pub forwards_resolver: bool,
    pub scroll_key: String,
    pub anchor_id: String,
}

pub fn scroll_key(tool: &ToolCall) -> String {
    format!("tool:{}:scroll", tool.id)
}

pub fn forwards_resolver(renderer: ToolRenderer) -> bool {
    matches!(renderer, ToolRenderer::NotifyUser | ToolRenderer::Plan)
}

pub fn tool_call_el(
    tool: &ToolCall,
    open: bool,
    notify_user_enabled: bool,
    locale: crate::packages::app_i18n::src::i18n::Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    crate::packages::app_components::src::chat::tool_calls::toolRegistry::render_tool_call_el(
        tool,
        open,
        Some(notify_user_enabled),
        locale,
        th,
        toggle_btn,
    )
}

pub fn resolve_tool_call_view(tool: &ToolCall, notify_user_enabled: bool) -> ToolCallViewState {
    let renderer = resolve_tool_renderer(tool, Some(notify_user_enabled));
    ToolCallViewState {
        renderer,
        forwards_resolver: forwards_resolver(renderer),
        scroll_key: scroll_key(tool),
        anchor_id: tool.id.clone(),
    }
}

pub fn load_saved_scroll_positions(
    tool: &ToolCall,
    history_state: Option<&dyn HistoryStateStore>,
) -> Option<Vec<(f64, f64)>> {
    let store = history_state?;
    let key = scroll_key(tool);
    if !store.has(&key) {
        return None;
    }
    let val = store.get(&key);
    let arr = val.as_array()?;
    let positions: Vec<(f64, f64)> = arr
        .iter()
        .filter_map(|pair| {
            let p = pair.as_array()?;
            if p.len() >= 2 {
                Some((p[0].as_f64()?, p[1].as_f64()?))
            } else {
                None
            }
        })
        .collect();
    Some(positions)
}

pub fn save_scroll_positions(
    tool: &ToolCall,
    surfaces: &[(f64, f64)],
    history_state: Option<&mut dyn HistoryStateStore>,
) {
    let Some(store) = history_state else {
        return;
    };
    if surfaces.is_empty() {
        return;
    }
    let payload: Value = surfaces
        .iter()
        .map(|(top, left)| Value::Array(vec![Value::from(*top), Value::from(*left)]))
        .collect::<Vec<_>>()
        .into();
    store.set(&scroll_key(tool), &payload);
}

pub fn scroll_surfaces(payload: &Value) -> Vec<(f64, f64)> {
    payload
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|pair| {
                    let arr = pair.as_array()?;
                    Some((arr.first()?.as_f64()?, arr.get(1)?.as_f64()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MemStore(HashMap<String, Value>);

    impl HistoryStateStore for MemStore {
        fn has(&self, key: &str) -> bool {
            self.0.contains_key(key)
        }
        fn get(&self, key: &str) -> Value {
            self.0.get(key).cloned().unwrap_or(Value::Null)
        }
        fn set(&mut self, key: &str, next: &Value) {
            self.0.insert(key.to_string(), next.clone());
        }
    }

    #[core::prelude::v1::test]
    fn resolves_renderer_resolver_forwarding_and_scroll_state() {
        let mut notify = ToolCall::default();
        notify.id = "tc-1".into();
        notify.name = "notifyuser".into();
        let view = resolve_tool_call_view(&notify, true);
        assert_eq!(view.renderer, ToolRenderer::NotifyUser);
        assert!(view.forwards_resolver);
        assert_eq!(view.scroll_key, "tool:tc-1:scroll");

        let mut store = MemStore::default();
        save_scroll_positions(&notify, &[(12.0, 4.0), (0.0, 8.0)], Some(&mut store));
        assert_eq!(
            load_saved_scroll_positions(&notify, Some(&store)),
            Some(vec![(12.0, 4.0), (0.0, 8.0)])
        );

        let disabled = resolve_tool_call_view(&notify, false);
        assert_eq!(disabled.renderer, ToolRenderer::Generic);
        assert!(!disabled.forwards_resolver);
    }
}
