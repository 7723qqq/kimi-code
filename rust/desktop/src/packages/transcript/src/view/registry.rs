//! Port of `packages/transcript/src/view/registry.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::transcript::src::model::frame::{ToolCallFrame, ToolFrameState};
use crate::packages::transcript::src::model::turn::TurnOrigin;
use std::collections::HashMap;
use std::hash::Hash;

pub const TS_SOURCE: &str = "packages/transcript/src/view/registry.ts";
pub const TS_LINES: usize = 61;

#[derive(Clone, Debug)]
pub struct ToolViewContext {
    pub frame: ToolCallFrame,
}

#[derive(Clone, Debug)]
pub struct InputViewContext {
    pub origin: TurnOrigin,
    pub prompt: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkerViewContext {
    pub marker: String,
    pub payload: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewRegistryOptions<C> {
    pub fallback_tool: Option<C>,
}

impl<C> Default for ViewRegistryOptions<C> {
    fn default() -> Self { Self { fallback_tool: None } }
}

#[derive(Clone, Debug, Default)]
pub struct ViewRegistry<C> {
    tool_renderers: HashMap<String, C>,
    input_renderers: HashMap<String, C>,
    marker_renderers: HashMap<String, C>,
    fallback_tool: Option<C>,
}

impl<C> ViewRegistry<C> {
    pub fn new(options: ViewRegistryOptions<C>) -> Self {
        Self { tool_renderers: HashMap::new(), input_renderers: HashMap::new(), marker_renderers: HashMap::new(), fallback_tool: options.fallback_tool }
    }
    pub fn register_tool(&mut self, key: &str, renderer: C) -> &mut Self {
        self.tool_renderers.insert(key.to_lowercase(), renderer);
        self
    }
    pub fn register_input(&mut self, origin_kind: &str, renderer: C) -> &mut Self {
        self.input_renderers.insert(origin_kind.to_string(), renderer);
        self
    }
    pub fn register_marker(&mut self, marker: &str, renderer: C) -> &mut Self {
        self.marker_renderers.insert(marker.to_string(), renderer);
        self
    }
    pub fn resolve_tool(&self, frame: &ToolCallFrame) -> Option<&C> {
        let key = frame.view.as_deref().unwrap_or(&frame.name).to_lowercase();
        self.tool_renderers.get(&key).or(self.fallback_tool.as_ref())
    }
    pub fn resolve_input(&self, origin: &TurnOrigin) -> Option<&C> {
        let kind = match origin {
            TurnOrigin::User { .. } => "user",
            TurnOrigin::Cron { .. } => "cron",
            TurnOrigin::Task { .. } => "task",
            TurnOrigin::Hook { .. } => "hook",
            TurnOrigin::Compaction { .. } => "compaction",
            TurnOrigin::Side { .. } => "side",
            TurnOrigin::Other { .. } => "other",
        };
        self.input_renderers.get(kind)
    }
    pub fn resolve_marker(&self, marker: &str) -> Option<&C> {
        self.marker_renderers.get(marker)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn registers_and_resolves_renderers() {
        let mut reg = ViewRegistry::<&'static str>::new(ViewRegistryOptions { fallback_tool: Some("fallback") });
        reg.register_tool("Read_File", "read").register_input("user", "input").register_marker("m1", "marker");
        let mut frame = ToolCallFrame {
            kind: "tool_call", frame_id: "f1".into(), tool_call_id: "t1".into(), name: "other".into(), view: None,
            state: ToolFrameState::Running, input: None, output: None, display: None, error: None, input_text: None,
            progress: None, task_id: None, approval_id: None, agent_refs: None,
        };
        assert_eq!(reg.resolve_tool(&frame), Some(&"fallback"));
        frame.view = Some("read_file".into());
        assert_eq!(reg.resolve_tool(&frame), Some(&"read"));
        let origin = TurnOrigin::User { payload: None };
        assert_eq!(reg.resolve_input(&origin), Some(&"input"));
        assert_eq!(reg.resolve_marker("m1"), Some(&"marker"));
        assert_eq!(reg.resolve_marker("nope"), None);
    }
}