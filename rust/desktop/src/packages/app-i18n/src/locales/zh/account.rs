//! Mirror of `packages/app-i18n/src/locales/zh/account.ts` (locale data, 25 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/account.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "我的",
  "subtitle": "管理当前登录账号",
  "devices": "设备",
  "navigation": "账户导航",
  "signOut": "退出登录",
  "signOutFailed": "退出失败，请检查网络后重试",
  "workspaceSection": "工作空间",
  "personalWorkspace": "个人空间",
  "businessWorkspace": "企业空间",
  "unnamedWorkspace": "未设置",
  "moreWorkspaces": "更多工作空间",
  "searchWorkspaces": "搜索工作空间",
  "noMatchingWorkspaces": "没有找到匹配的工作空间",
  "clearSearch": "清空搜索",
  "loadingWorkspaces": "正在加载工作空间…",
  "loadWorkspacesFailed": "暂时无法加载工作空间",
  "retryWorkspaces": "重试",
  "switchSuccessToast": "当前身份已切换为「{name}」，后续用量计入对应空间",
  "switchFailedTitle": "切换工作空间失败",
  "switchBusyMessage": "请先等待或停止当前正在进行的对话，再切换工作空间",
  "workspaceDisabledTitle": "企业空间已停用",
  "workspaceDisabledHint": "请联系企业管理员恢复使用",
  "membershipRevokedTitle": "已被移出企业空间",
  "membershipRevokedBody": "你已被移出该企业空间，当前账号将无法访问该空间，请重新登录。如有疑问，请联系企业管理员。",
  "membershipRevokedConfirm": "确认"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "我的"),
        ("subtitle", "管理当前登录账号"),
        ("devices", "设备"),
        ("navigation", "账户导航"),
        ("signOut", "退出登录"),
        ("signOutFailed", "退出失败，请检查网络后重试"),
        ("workspaceSection", "工作空间"),
        ("personalWorkspace", "个人空间"),
        ("businessWorkspace", "企业空间"),
        ("unnamedWorkspace", "未设置"),
        ("moreWorkspaces", "更多工作空间"),
        ("searchWorkspaces", "搜索工作空间"),
        ("noMatchingWorkspaces", "没有找到匹配的工作空间"),
        ("clearSearch", "清空搜索"),
        ("loadingWorkspaces", "正在加载工作空间…"),
        ("loadWorkspacesFailed", "暂时无法加载工作空间"),
        ("retryWorkspaces", "重试"),
        ("switchSuccessToast", "当前身份已切换为「{name}」，后续用量计入对应空间"),
        ("switchFailedTitle", "切换工作空间失败"),
        ("switchBusyMessage", "请先等待或停止当前正在进行的对话，再切换工作空间"),
        ("workspaceDisabledTitle", "企业空间已停用"),
        ("workspaceDisabledHint", "请联系企业管理员恢复使用"),
        ("membershipRevokedTitle", "已被移出企业空间"),
        ("membershipRevokedBody", "你已被移出该企业空间，当前账号将无法访问该空间，请重新登录。如有疑问，请联系企业管理员。"),
        ("membershipRevokedConfirm", "确认"),
    ]
}
