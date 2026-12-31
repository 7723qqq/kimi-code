//! Ported from apps/desktop/src/main/shell/jump-list.ts (158 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const MAX_WORKSPACES: usize = 9;
pub const MAX_DESCRIPTION_LENGTH: usize = 260;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpListWorkspace {
    pub name: String,
    pub root: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchAction {
    pub new_chat: bool,
    pub workspace: Option<String>,
}

/// jump-list.ts: asJumpListWorkspaces — any malformed entry rejects the whole
/// list; at most 9 entries are kept.
pub fn as_jump_list_workspaces(value: &Value) -> Option<Vec<JumpListWorkspace>> {
    let items = value.as_array()?;
    let mut workspaces = Vec::new();
    for raw in items.iter().take(MAX_WORKSPACES) {
        let obj = raw.as_object()?;
        let name = obj.get("name")?.as_str()?;
        let root = obj.get("root")?.as_str()?;
        if root.is_empty() {
            return None;
        }
        workspaces.push(JumpListWorkspace { name: name.to_string(), root: root.to_string() });
    }
    Some(workspaces)
}

/// jump-list.ts: quoteWindowsCommandLineArg — double the backslashes before a
/// quote, then double any trailing backslashes, and wrap in quotes.
pub fn quote_windows_command_line_arg(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut escaped = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' {
            let mut run = 0usize;
            while i < chars.len() && chars[i] == '\\' {
                run += 1;
                i += 1;
            }
            if i < chars.len() && chars[i] == '"' {
                for _ in 0..run * 2 {
                    escaped.push('\\');
                }
                escaped.push('\\');
                escaped.push('"');
                i += 1;
            } else {
                let trailing = i == chars.len();
                let count = if trailing { run * 2 } else { run };
                for _ in 0..count {
                    escaped.push('\\');
                }
            }
            continue;
        }
        escaped.push(chars[i]);
        i += 1;
    }
    format!("\"{escaped}\"")
}

fn workspace_args(root: &str) -> String {
    format!("--workspace={}", quote_windows_command_line_arg(root))
}

/// jump-list.ts: filterRemovedJumpListWorkspaces
pub fn filter_removed_jump_list_workspaces(
    workspaces: &[JumpListWorkspace],
    removed_args: &[String],
) -> Vec<JumpListWorkspace> {
    workspaces
        .iter()
        .filter(|workspace| !removed_args.contains(&workspace_args(&workspace.root)))
        .cloned()
        .collect()
}

fn jump_list_description(root: &str) -> String {
    let chars: Vec<char> = root.chars().collect();
    if chars.len() <= MAX_DESCRIPTION_LENGTH {
        root.to_string()
    } else {
        let mut out: String = chars[..MAX_DESCRIPTION_LENGTH - 1].iter().collect();
        out.push('…');
        out
    }
}


#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpListTask {
    pub program: String,
    pub args: String,
    pub title: String,
    pub description: Option<String>,
    pub icon_path: String,
    pub icon_index: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpListCategory {
    pub kind: String,
    pub name: Option<String>,
    pub items: Vec<JumpListTask>,
}

/// jump-list.ts: buildJumpListCategories
pub fn build_jump_list_categories(
    workspaces: &[JumpListWorkspace],
    locale: crate::app::quit_confirm::QuitLocale,
    exec_path: &str,
) -> Vec<JumpListCategory> {
    let (new_chat, recent) = match locale {
        crate::app::quit_confirm::QuitLocale::Zh => ("新建会话", "最近"),
        crate::app::quit_confirm::QuitLocale::En => ("New Session", "Recent"),
    };
    let mut categories = Vec::new();
    if !workspaces.is_empty() {
        categories.push(JumpListCategory {
            kind: "custom".into(),
            name: Some(recent.into()),
            items: workspaces
                .iter()
                .map(|workspace| JumpListTask {
                    program: exec_path.into(),
                    args: workspace_args(&workspace.root),
                    title: workspace.name.clone(),
                    description: Some(jump_list_description(&workspace.root)),
                    icon_path: exec_path.into(),
                    icon_index: 0,
                })
                .collect(),
        });
    }
    categories.push(JumpListCategory {
        kind: "tasks".into(),
        name: None,
        items: vec![JumpListTask {
            program: exec_path.into(),
            args: "--new-chat".into(),
            title: new_chat.into(),
            description: None,
            icon_path: exec_path.into(),
            icon_index: 0,
        }],
    });
    categories
}

pub fn apply_jump_list(
    workspaces: &[JumpListWorkspace],
    removed_args: &[String],
    locale: crate::app::quit_confirm::QuitLocale,
    exec_path: &str,
) -> Vec<JumpListCategory> {
    let filtered = filter_removed_jump_list_workspaces(workspaces, removed_args);
    build_jump_list_categories(&filtered, locale, exec_path)
}

pub fn update_jump_list(
    last_workspaces: &mut Vec<JumpListWorkspace>,
    workspaces: Vec<JumpListWorkspace>,
    removed_args: &[String],
    locale: crate::app::quit_confirm::QuitLocale,
    exec_path: &str,
) -> Vec<JumpListCategory> {
    *last_workspaces = workspaces;
    apply_jump_list(last_workspaces, removed_args, locale, exec_path)
}

pub fn set_jump_list_locale(
    current: &mut Option<crate::app::quit_confirm::QuitLocale>,
    locale: crate::app::quit_confirm::QuitLocale,
    workspaces: &[JumpListWorkspace],
    removed_args: &[String],
    exec_path: &str,
) -> Option<Vec<JumpListCategory>> {
    if *current == Some(locale) {
        return None;
    }
    *current = Some(locale);
    Some(apply_jump_list(workspaces, removed_args, locale, exec_path))
}

pub fn jump_list_self_checks() -> Result<(), String> {
    if as_jump_list_workspaces(&json!([{"name":"a","root":"C:\\a"}])).map(|w| w.len()) != Some(1) {
        return Err("parse".into());
    }
    for bad in [
        json!(null),
        json!({}),
        json!([{"name":"a"}]),
        json!([{"name":"a","root":""}]),
        json!([{"name":1,"root":"x"}]),
        json!(["x"]),
    ] {
        if as_jump_list_workspaces(&bad).is_some() {
            return Err(format!("should reject {bad}"));
        }
    }
    let many = json!((0..12).map(|i| json!({"name": format!("w{i}"), "root": format!("C:\\{i}")})).collect::<Vec<_>>());
    if as_jump_list_workspaces(&many).map(|w| w.len()) != Some(MAX_WORKSPACES) {
        return Err("cap".into());
    }
    if quote_windows_command_line_arg("plain") != "\"plain\"" {
        return Err("plain quote".into());
    }
    if quote_windows_command_line_arg("a\\b") != "\"a\\b\"" {
        return Err("path".into());
    }
    if quote_windows_command_line_arg("a\"b") != "\"a\\\"b\"" {
        return Err(format!("quote: {}", quote_windows_command_line_arg("a\"b")));
    }
    if quote_windows_command_line_arg("a\\") != "\"a\\\\\"" {
        return Err(format!("trailing: {}", quote_windows_command_line_arg("a\\")));
    }
    let workspaces = vec![
        JumpListWorkspace { name: "a".into(), root: "C:\\a".into() },
        JumpListWorkspace { name: "b".into(), root: "C:\\b".into() },
    ];
    let removed = vec![workspace_args("C:\\a")];
    let filtered = filter_removed_jump_list_workspaces(&workspaces, &removed);
    if filtered.len() != 1 || filtered[0].root != "C:\\b" {
        return Err(format!("filtered: {filtered:?}"));
    }
    let argv = vec!["app".to_string(), "--new-chat".into(), "--workspace=\"C:\\w\"".into()];
    let (new_chat, workspace) = parse_launch_args(&argv);
    if !new_chat || workspace.as_deref() != Some("C:\\w") {
        return Err(format!("launch args: {new_chat:?} {workspace:?}"));
    }
    if parse_launch_args(&["--workspace=".into()]).1.is_some() {
        return Err("empty workspace".into());
    }
    if parse_launch_args(&["--new-chat".into()]).1.is_some() {
        return Err("no workspace".into());
    }
    let categories = build_jump_list_categories(&workspaces, crate::app::quit_confirm::QuitLocale::En, "C:\\app.exe");
    if categories.len() != 2 || categories[0].kind != "custom" || categories[0].name.as_deref() != Some("Recent") {
        return Err("custom category".into());
    }
    if categories[0].items[0].args != "--workspace=\"C:\\a\"" || categories[0].items[0].description.as_deref() != Some("C:\\a") {
        return Err(format!("task: {:?}", categories[0].items[0]));
    }
    if categories[1].kind != "tasks" || categories[1].items[0].title != "New Session" || categories[1].items[0].args != "--new-chat" {
        return Err("tasks category".into());
    }
    let zh = build_jump_list_categories(&[], crate::app::quit_confirm::QuitLocale::Zh, "C:\\app.exe");
    if zh.len() != 1 || zh[0].items[0].title != "新建会话" {
        return Err("zh category".into());
    }
    let long = "x".repeat(MAX_DESCRIPTION_LENGTH + 5);
    let long_workspaces = vec![JumpListWorkspace { name: "l".into(), root: long.clone() }];
    let description = build_jump_list_categories(&long_workspaces, crate::app::quit_confirm::QuitLocale::En, "e").remove(0).items.remove(0).description.unwrap();
    if description.chars().count() != MAX_DESCRIPTION_LENGTH || !description.ends_with('…') {
        return Err("description truncation".into());
    }
    Ok(())
}
