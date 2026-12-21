//! Port of `packages/app-components/src/chatTurnRendering.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chatTurnRendering.ts";
pub const TS_LINES: usize = 445;

pub const TS_FUNCTIONS: &[&str] = &["userTurnDisplayText", "canCopyUserTurn", "estimateUserTurnHeight", "turnBlocks", "streamingTailIndex", "turnInteractionParked", "activityRunTailIndex", "turnHasOutput", "continuationChains", "latestSettledDaemonTurnIds", "mergeChainFileChanges", "rendersProgressRow", "latestNotifyToolCallId", "assistantRenderBlocks", "splitAssistantFold", "flattenAssistantFold", "turnActivitySeedMs", "isoMs", "turnWorkMs", "turnFinalText", "turnVisibleFinalText", "turnToMarkdown", "turnTocTitle", "toolStackKey", "renderBlockKey", "normalizePathKey"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AssistantFold", "interface"),
    ("ToolStackItem", "type"),
    ("RequestDebugs", "type"),
    ("ActivityItem", "type"),
    ("AssistantRenderBlock", "type"),
    ("TurnWorkState", "type"),
    ("userTurnDisplayText", "function"),
    ("canCopyUserTurn", "function"),
    ("estimateUserTurnHeight", "function"),
    ("turnBlocks", "function"),
    ("streamingTailIndex", "function"),
    ("turnInteractionParked", "function"),
    ("activityRunTailIndex", "function"),
    ("turnHasOutput", "function"),
    ("continuationChains", "function"),
    ("latestSettledDaemonTurnIds", "function"),
    ("mergeChainFileChanges", "function"),
    ("rendersProgressRow", "function"),
    ("latestNotifyToolCallId", "function"),
    ("assistantRenderBlocks", "function"),
    ("splitAssistantFold", "function"),
    ("flattenAssistantFold", "function"),
    ("turnActivitySeedMs", "function"),
    ("isoMs", "function"),
    ("turnWorkMs", "function"),
    ("turnFinalText", "function"),
    ("turnVisibleFinalText", "function"),
    ("turnToMarkdown", "function"),
    ("turnTocTitle", "function"),
    ("toolStackKey", "function"),
    ("renderBlockKey", "function"),
    ("normalizePathKey", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssistantFold {
    pub folded: Vec<AssistantRenderBlock>,
    pub visible: Vec<AssistantRenderBlock>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolStackItem {
    pub tool: crate::packages::app_core::src::client::types::ToolCall,
    pub source_index: i64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RequestDebugs {
    pub debug: Option<Vec<Value>>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum ActivityItem {
    Thinking {
        thinking: String,
        started_at: Option<String>,
        duration_ms: Option<f64>,
        source_index: i64,
        debug: Option<Vec<Value>>,
    },
    Tool {
        tool: crate::packages::app_core::src::client::types::ToolCall,
        source_index: i64,
        debug: Option<Vec<Value>>,
    },
}
impl Default for ActivityItem {
    fn default() -> Self {
        ActivityItem::Tool {
            tool: Default::default(),
            source_index: 0,
            debug: None,
        }
    }
}
impl ActivityItem {
    pub fn kind(&self) -> &'static str {
        match self {
            ActivityItem::Thinking { .. } => "thinking",
            ActivityItem::Tool { .. } => "tool",
        }
    }
    pub fn source_index(&self) -> i64 {
        match self {
            ActivityItem::Thinking { source_index, .. } => *source_index,
            ActivityItem::Tool { source_index, .. } => *source_index,
        }
    }
}
pub type AssistantRenderBlock = Value;
pub type TurnWorkState = Value;

pub fn normalizePathKey(path: &str) -> String {
    let posix_absolute = path.starts_with('/') && !path.starts_with("//");
    let norm = if posix_absolute { path.to_string() } else { path.replace('\\', "/") };
    let mut root = String::new();
    let mut rest = norm.clone();
    let mut windows = false;
    if norm.starts_with("//") {
        let after = &norm[2..];
        if let Some(first_slash) = after.find('/') {
            let host = &after[..first_slash];
            let tail = &after[first_slash + 1..];
            if !host.is_empty() {
                let share_end = tail.find('/').unwrap_or(tail.len());
                let share = &tail[..share_end];
                if !share.is_empty() {
                    root = format!("//{}/{}/", host.to_lowercase(), share.to_lowercase());
                    let consumed_in_tail = share_end;
                    let consumed = 2 + first_slash + 1 + consumed_in_tail;
                    rest = norm[consumed..].to_string();
                    windows = true;
                }
            }
        }
    }
    if root.is_empty() {
        let b = norm.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/' {
            root = format!("{}:/", (b[0] as char).to_ascii_lowercase());
            rest = norm[3..].to_string();
            windows = true;
        } else if norm.starts_with('/') {
            root = "/".to_string();
            rest = norm[1..].to_string();
        }
    }
    let is_abs = !root.is_empty();
    let mut out: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if let Some(last) = out.last() {
                if *last != ".." {
                    out.pop();
                    continue;
                }
            }
            if !is_abs {
                out.push(part);
            }
            continue;
        }
        out.push(part);
    }
    let key = format!("{}{}", root, out.join("/"));
    if windows { key.to_lowercase() } else { key }
}

pub fn normalize_path_key(path: &str) -> String {
    normalizePathKey(path)
}

#[cfg(test)]
mod normalize_path_key_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_posix_windows_unc_and_relative_paths() {
        assert_eq!(normalizePathKey("/a/b/../c/./d/"), "/a/c/d");
        assert_eq!(normalizePathKey("C:\\Users\\Me\\..\\Other\\File.TS"), "c:/users/other/file.ts");
        assert_eq!(normalizePathKey("//Server/Share/Dir/File"), "//server/share/dir/file");
        assert_eq!(normalizePathKey("//Server/Share"), "//server/share/");
        assert_eq!(normalizePathKey("a/./b/../c"), "a/c");
        assert_eq!(normalizePathKey("../../a/b"), "../../a/b");
        assert_eq!(normalizePathKey("a/../../../b"), "../../b");
        assert_eq!(normalizePathKey("//Server/Share/Dir/../File"), "//server/share/file");
    }
}
