//! Port of packages/app-core/src/lib/computerUseToolName.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn computerUseToolName(name: &str) -> Option<String> {
    for prefix in [
        "mcp__kimi-cu__",
        "mcp__plugin-kimi-cu_mac__",
        "mcp__plugin-kimi-cu-win_win__",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extracts_computer_use_tool() {
        assert_eq!(computerUseToolName("mcp__kimi-cu__click").as_deref(), Some("click"));
        assert_eq!(computerUseToolName("mcp__plugin-kimi-cu_mac__scroll").as_deref(), Some("scroll"));
        assert_eq!(computerUseToolName("plain_tool"), None);
    }
}