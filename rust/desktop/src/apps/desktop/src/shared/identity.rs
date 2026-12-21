//! Port of apps/desktop/src/shared/identity.ts.

pub const DESKTOP_PRODUCT_NAME: &str = "kimi-code-desktop";
pub const DESKTOP_MSH_PLATFORM: &str = "kimi_code_desktop";
pub const DESKTOP_CLIENT_KIND: &str = "desktop";
pub const DESKTOP_UI_MODE: &str = "desktop";
pub const DESKTOP_WINDOWS_APP_ID: &str = "com.kimi.code.desktop";
pub const DESKTOP_WINDOWS_DEV_APP_ID: &str = "com.kimi.code.desktop.dev";
pub const DESKTOP_DISPLAY_NAME: &str = "Kimi Code";
pub const DESKTOP_REPLY_STYLE_GUIDE: &str = "Your text replies render as Markdown in the Kimi Code desktop app's chat interface — full Markdown is supported, including headings, tables, and math. Use Markdown that reads well there: short paragraphs, `-` bullets for lists, backticks for code, commands, paths, and identifiers, and fenced blocks for multi-line code; a table is fine when the content is genuinely tabular. Do not use emoji unless the user does first or asks for it. Default to prose; reach for a list only when the content is genuinely a set of items or steps. File paths render as clickable links that open a preview at the given line — when you point to a specific code location, cite it as a full workspace-relative path with a line number, like `path/to/file.ts:42`. When you refer to a file outside the current workspace — another repository, a clone under `/tmp`, or any other location — cite its absolute path (like `/tmp/proj-b/package.json`) instead of a relative one, because relative links always resolve against the workspace and would open the wrong file or nothing at all.";

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn identity_constants_match_desktop_contract() {
        assert_eq!(DESKTOP_PRODUCT_NAME, "kimi-code-desktop");
        assert_eq!(DESKTOP_DISPLAY_NAME, "Kimi Code");
        assert_eq!(DESKTOP_WINDOWS_DEV_APP_ID, "com.kimi.code.desktop.dev");
        assert!(DESKTOP_REPLY_STYLE_GUIDE.contains("path/to/file.ts:42"));
    }
}