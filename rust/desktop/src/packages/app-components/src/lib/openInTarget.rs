//! Port of `packages/app-components/src/lib/openInTarget.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn open_app_label(id: &str) -> &'static str {
    match id {
        "typora" => "Typora",
        "vscode" => "VS Code",
        "vscode-insiders" => "VS Code Insiders",
        "cursor" => "Cursor",
        "zed" => "Zed",
        "finder" => "Finder",
        "terminal" => "Terminal",
        "iterm" => "iTerm2",
        "ghostty" => "Ghostty",
        "warp" => "Warp",
        "kitty" => "kitty",
        "xcode" => "Xcode",
        "explorer" => "File Explorer",
        "windows-terminal" => "Terminal",
        "git-bash" => "Git Bash",
        "safari" => "Safari",
        "chrome" => "Chrome",
        "arc" => "Arc",
        "edge" => "Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "preview" => "Preview",
        _ => "打开方式",
    }
}
