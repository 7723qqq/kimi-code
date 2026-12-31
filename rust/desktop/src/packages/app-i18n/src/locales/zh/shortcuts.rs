//! Mirror of `packages/app-i18n/src/locales/zh/shortcuts.ts` (locale data, 81 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/shortcuts.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "actions": {
    "nextPanelTab": {
      "label": "下一个标签页",
      "desc": "切换到下一个面板标签页"
    },
    "previousPanelTab": {
      "label": "上一个标签页",
      "desc": "切换到上一个面板标签页"
    },
    "summonApp": {
      "label": "显示应用窗口",
      "desc": "从任意位置将应用窗口唤起到前台"
    },
    "captureScreenshot": {
      "label": "截屏",
      "desc": "从任意位置框选屏幕并评论"
    },
    "newSession": {
      "label": "新建会话",
      "desc": "在当前项目开始一个新会话"
    },
    "closeSessionView": {
      "label": "关闭页面",
      "desc": "关闭当前会话并回到新建会话页；在新建会话页再按一次关闭窗口"
    },
    "searchSessions": {
      "label": "搜索会话",
      "desc": "打开会话搜索弹窗"
    },
    "archiveSession": {
      "label": "完成任务",
      "desc": "立即完成当前会话（可在已完成列表找回）"
    },
    "toggleSideChat": {
      "label": "侧边聊天",
      "desc": "打开或关闭 /btw 侧边聊天"
    },
    "toggleSidebar": {
      "label": "展开/收起侧边栏",
      "desc": "收起或展开会话侧边栏"
    },
    "toggleRightPanel": {
      "label": "展开/收起右侧面板",
      "desc": "显示或隐藏右侧面板"
    },
    "openFolder": {
      "label": "打开文件夹",
      "desc": "通过系统原生选择器添加工作目录"
    },
    "openInDefaultApp": {
      "label": "在默认应用中打开",
      "desc": "在默认编辑器或终端中打开当前工作目录"
    },
    "openSettings": {
      "label": "打开设置",
      "desc": "显示或隐藏设置窗口"
    },
    "toggleTerminal": {
      "label": "切换终端",
      "desc": "显示或隐藏底部终端面板"
    },
    "openDiffTab": {
      "label": "打开改动",
      "desc": "打开或激活项目改动标签页"
    },
    "toggleFilesPanel": {
      "label": "文件树",
      "desc": "打开或激活文件树标签页，已激活时收起右侧面板"
    },
    "sidebarTabOpen": {
      "label": "进行中标签页",
      "desc": "切换到侧栏的进行中列表"
    },
    "sidebarTabDone": {
      "label": "已完成标签页",
      "desc": "切换到侧栏的已完成列表"
    },
    "sidebarTabWorkspaces": {
      "label": "项目标签页",
      "desc": "切换到侧栏的项目目录"
    },
    "selectPrevSibling": {
      "label": "上一条",
      "desc": "在当前标签页中选中上一条会话 / 上一个项目"
    },
    "selectNextSibling": {
      "label": "下一条",
      "desc": "在当前标签页中选中下一条会话 / 下一个项目"
    },
    "navigateBack": {
      "label": "后退",
      "desc": "回到上一个查看的会话"
    },
    "navigateForward": {
      "label": "前进",
      "desc": "前往浏览历史中的下一个会话"
    },
    "toggleDebugContext": {
      "label": "显示/隐藏调试上下文",
      "desc": "在调试模式下切换对话流中隐藏模型上下文的显示与隐藏"
    },
    "send": {
      "label": "发送消息",
      "desc": "发送输入框中的内容"
    },
    "newline": {
      "label": "换行",
      "desc": "在输入框中插入换行"
    }
  },
  "searchPlaceholder": "搜索快捷键",
  "unassigned": "未分配",
  "unassign": "取消分配",
  "edit": "编辑快捷键",
  "reset": "恢复默认",
  "resetAll": "全部恢复默认",
  "recording": "按下新的快捷键…",
  "invalid": "该按键组合不能用作快捷键",
  "notGlobal": "该按键组合无法注册为系统级快捷键",
  "globalTaken": "该快捷键已被系统或其他应用占用",
  "channelDisabled": "当前版本不启用系统级截图快捷键",
  "reserved": "系统菜单已占用该快捷键",
  "reservedSteer": "steer 固定快捷键（Ctrl/Cmd+S），不可占用",
  "reservedFind": "对话搜索固定快捷键（Ctrl/Cmd+F），不可占用",
  "conflict": "已被「{action}」占用",
  "keys": {
    "shift": "Shift",
    "command": "Command",
    "option": "Option",
    "control": "Control",
    "enter": "Enter",
    "backspace": "Backspace",
    "tab": "Tab",
    "plus": "Plus",
    "arrowUp": "上箭头",
    "arrowDown": "下箭头",
    "arrowLeft": "左箭头",
    "arrowRight": "右箭头"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("actions.nextPanelTab.label", "下一个标签页"),
        ("actions.nextPanelTab.desc", "切换到下一个面板标签页"),
        ("actions.previousPanelTab.label", "上一个标签页"),
        ("actions.previousPanelTab.desc", "切换到上一个面板标签页"),
        ("actions.summonApp.label", "显示应用窗口"),
        ("actions.summonApp.desc", "从任意位置将应用窗口唤起到前台"),
        ("actions.captureScreenshot.label", "截屏"),
        ("actions.captureScreenshot.desc", "从任意位置框选屏幕并评论"),
        ("actions.newSession.label", "新建会话"),
        ("actions.newSession.desc", "在当前项目开始一个新会话"),
        ("actions.closeSessionView.label", "关闭页面"),
        ("actions.closeSessionView.desc", "关闭当前会话并回到新建会话页；在新建会话页再按一次关闭窗口"),
        ("actions.searchSessions.label", "搜索会话"),
        ("actions.searchSessions.desc", "打开会话搜索弹窗"),
        ("actions.archiveSession.label", "完成任务"),
        ("actions.archiveSession.desc", "立即完成当前会话（可在已完成列表找回）"),
        ("actions.toggleSideChat.label", "侧边聊天"),
        ("actions.toggleSideChat.desc", "打开或关闭 /btw 侧边聊天"),
        ("actions.toggleSidebar.label", "展开/收起侧边栏"),
        ("actions.toggleSidebar.desc", "收起或展开会话侧边栏"),
        ("actions.toggleRightPanel.label", "展开/收起右侧面板"),
        ("actions.toggleRightPanel.desc", "显示或隐藏右侧面板"),
        ("actions.openFolder.label", "打开文件夹"),
        ("actions.openFolder.desc", "通过系统原生选择器添加工作目录"),
        ("actions.openInDefaultApp.label", "在默认应用中打开"),
        ("actions.openInDefaultApp.desc", "在默认编辑器或终端中打开当前工作目录"),
        ("actions.openSettings.label", "打开设置"),
        ("actions.openSettings.desc", "显示或隐藏设置窗口"),
        ("actions.toggleTerminal.label", "切换终端"),
        ("actions.toggleTerminal.desc", "显示或隐藏底部终端面板"),
        ("actions.openDiffTab.label", "打开改动"),
        ("actions.openDiffTab.desc", "打开或激活项目改动标签页"),
        ("actions.toggleFilesPanel.label", "文件树"),
        ("actions.toggleFilesPanel.desc", "打开或激活文件树标签页，已激活时收起右侧面板"),
        ("actions.sidebarTabOpen.label", "进行中标签页"),
        ("actions.sidebarTabOpen.desc", "切换到侧栏的进行中列表"),
        ("actions.sidebarTabDone.label", "已完成标签页"),
        ("actions.sidebarTabDone.desc", "切换到侧栏的已完成列表"),
        ("actions.sidebarTabWorkspaces.label", "项目标签页"),
        ("actions.sidebarTabWorkspaces.desc", "切换到侧栏的项目目录"),
        ("actions.selectPrevSibling.label", "上一条"),
        ("actions.selectPrevSibling.desc", "在当前标签页中选中上一条会话 / 上一个项目"),
        ("actions.selectNextSibling.label", "下一条"),
        ("actions.selectNextSibling.desc", "在当前标签页中选中下一条会话 / 下一个项目"),
        ("actions.navigateBack.label", "后退"),
        ("actions.navigateBack.desc", "回到上一个查看的会话"),
        ("actions.navigateForward.label", "前进"),
        ("actions.navigateForward.desc", "前往浏览历史中的下一个会话"),
        ("actions.toggleDebugContext.label", "显示/隐藏调试上下文"),
        ("actions.toggleDebugContext.desc", "在调试模式下切换对话流中隐藏模型上下文的显示与隐藏"),
        ("actions.send.label", "发送消息"),
        ("actions.send.desc", "发送输入框中的内容"),
        ("actions.newline.label", "换行"),
        ("actions.newline.desc", "在输入框中插入换行"),
        ("searchPlaceholder", "搜索快捷键"),
        ("unassigned", "未分配"),
        ("unassign", "取消分配"),
        ("edit", "编辑快捷键"),
        ("reset", "恢复默认"),
        ("resetAll", "全部恢复默认"),
        ("recording", "按下新的快捷键…"),
        ("invalid", "该按键组合不能用作快捷键"),
        ("notGlobal", "该按键组合无法注册为系统级快捷键"),
        ("globalTaken", "该快捷键已被系统或其他应用占用"),
        ("channelDisabled", "当前版本不启用系统级截图快捷键"),
        ("reserved", "系统菜单已占用该快捷键"),
        ("reservedSteer", "steer 固定快捷键（Ctrl/Cmd+S），不可占用"),
        ("reservedFind", "对话搜索固定快捷键（Ctrl/Cmd+F），不可占用"),
        ("conflict", "已被「{action}」占用"),
        ("keys.shift", "Shift"),
        ("keys.command", "Command"),
        ("keys.option", "Option"),
        ("keys.control", "Control"),
        ("keys.enter", "Enter"),
        ("keys.backspace", "Backspace"),
        ("keys.tab", "Tab"),
        ("keys.plus", "Plus"),
        ("keys.arrowUp", "上箭头"),
        ("keys.arrowDown", "下箭头"),
        ("keys.arrowLeft", "左箭头"),
        ("keys.arrowRight", "右箭头"),
    ]
}
