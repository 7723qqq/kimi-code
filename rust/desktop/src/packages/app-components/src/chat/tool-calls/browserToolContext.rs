//! Port of `packages/app-components/src/chat/tool-calls/browserToolContext.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserToolContext.ts";
pub const TS_LINES: usize = 6;
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserToolContext {
    pub tool_call_id: String,
}
pub const BROWSER_TOOL_CONTEXT_KEY: &str = "BrowserToolContext";