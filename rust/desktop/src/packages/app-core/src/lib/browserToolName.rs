//! Port of packages/app-core/src/lib/browserToolName.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const BROWSER_TOOL_NAME: &str = "mcp__desktop_browser__run";

#[cfg(test)]
mod tests {
    use super::BROWSER_TOOL_NAME;

    #[core::prelude::v1::test]
    fn tool_name_matches_desktop_browser_mcp() {
        assert_eq!(BROWSER_TOOL_NAME, "mcp__desktop_browser__run");
    }
}