//! Mirror of `packages/app-i18n/src/locales/zh/mobile.ts` (locale data, 20 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/mobile.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "openSwitcher": "切换会话 / 项目",
  "openSettings": "会话设置",
  "settingsTitle": "设置",
  "groupSession": "当前会话",
  "groupApp": "应用偏好",
  "groupAccount": "账号",
  "sheetLabel": "面板",
  "closeSheet": "关闭",
  "back": "返回",
  "clearSearch": "清空搜索",
  "permManualSub": "仅自动读取，其余操作逐一向你确认",
  "permAutoSub": "所有操作和判断自动完成；只有计划模式下的计划仍会等你审阅",
  "permYoloSub": "自动完成常规修改和命令；高危操作、提问和计划仍会问你",
  "permUnrestrictedSub": "挂起道德/安全条款；危险 shell 命令仍可能要求确认",
  "planModeSub": "计划模式",
  "goalModeSub": "目标模式",
  "swarmModeSub": "Swarm 模式",
  "towerModeSub": "Tower 模式",
  "viewFlat": "平铺",
  "viewGrouped": "按项目"
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("openSwitcher", "切换会话 / 项目"),
        ("openSettings", "会话设置"),
        ("settingsTitle", "设置"),
        ("groupSession", "当前会话"),
        ("groupApp", "应用偏好"),
        ("groupAccount", "账号"),
        ("sheetLabel", "面板"),
        ("closeSheet", "关闭"),
        ("back", "返回"),
        ("clearSearch", "清空搜索"),
        ("permManualSub", "仅自动读取，其余操作逐一向你确认"),
        ("permAutoSub", "所有操作和判断自动完成；只有计划模式下的计划仍会等你审阅"),
        ("permYoloSub", "自动完成常规修改和命令；高危操作、提问和计划仍会问你"),
        ("permUnrestrictedSub", "挂起道德/安全条款；危险 shell 命令仍可能要求确认"),
        ("planModeSub", "计划模式"),
        ("goalModeSub", "目标模式"),
        ("swarmModeSub", "Swarm 模式"),
        ("towerModeSub", "Tower 模式"),
        ("viewFlat", "平铺"),
        ("viewGrouped", "按项目"),
    ]
}
