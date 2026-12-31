//! Mirror of `packages/app-i18n/src/locales/zh/screenshot.ts` (locale data, 75 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/screenshot.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "overlay": {
    "windowTitle": "截图",
    "writeComment": "写评论",
    "close": "退出截图",
    "move": "移动选区",
    "comment": "补充希望 Kimi 关注的内容（可选）",
    "add": "添加到对话",
    "addHint": "Enter 添加 · Shift+Enter 换行",
    "copy": "复制",
    "save": "保存",
    "pin": "贴图",
    "reselectConfirm": "再次右键可重新框选，当前标注将被删除",
    "undo": "撤销",
    "redo": "重做",
    "deleteSelected": "删除选中标注",
    "clearAnnotations": "清空全部标注",
    "imageOnly": "本次操作仅生成图片，再点一次继续",
    "failed": "截图处理失败，请重试",
    "select": "选择",
    "rect": "矩形",
    "ellipse": "椭圆",
    "line": "直线",
    "arrow": "箭头",
    "pen": "画笔",
    "text": "文字",
    "number": "标号",
    "mosaic": "马赛克",
    "pixelSize": "色块大小",
    "fill": "填充",
    "width": "线宽",
    "fontSize": "字号"
  },
  "loupe": {
    "info": "像素信息",
    "position": "坐标",
    "copy": "复制颜色",
    "copied": "已复制颜色",
    "copyHint": "按 C 复制颜色值",
    "switchHint": "按 Shift 切换 RGBA/HEX"
  },
  "pin": {
    "windowTitle": "贴图",
    "imageDescription": "已贴图的截图",
    "close": "关闭"
  },
  "guidance": {
    "permissionTitle": "开启截屏权限",
    "captureTitle": "恢复屏幕访问",
    "readyTitle": "继续截图",
    "helpTitle": "解决截屏问题",
    "permissionBefore": "在系统设置中，允许",
    "requestBefore": "允许",
    "permissionAfter": "录制屏幕",
    "captureDescription": "暂时无法读取屏幕，重新检查后继续截图",
    "restricted": "屏幕录制受设备策略限制，请联系设备管理员",
    "settingsPath": "系统设置 → 隐私与安全性 → 屏幕与系统音频录制",
    "olderSettings": "旧版系统中此项叫“屏幕录制”",
    "addApp": "列表没有应用时，用“＋”添加当前应用",
    "reveal": "在 Finder 中显示应用",
    "macRecovery": "已开启仍无效时，关闭再打开开关。若系统要求重启，先保存工作",
    "windowsRecovery": "暂时无法读取屏幕，返回已解锁的桌面后重试",
    "windowsFallback": "也可按 Win + Shift + S 截图，再粘贴到会话",
    "windowsHelp": "安全桌面、受保护内容或设备策略可能限制截图",
    "linuxRecovery": "检查系统屏幕共享提示后重试，或用系统截图工具截图后粘贴",
    "checking": "正在检查…",
    "ready": "屏幕访问已开启，可以继续截图",
    "blocked": "权限尚未生效，请开启对应应用的开关后重试",
    "unavailable": "仍无法读取屏幕，可在“遇到问题”中查看详情",
    "settingsFailed": "无法打开设置，可在“遇到问题”中查看设置路径",
    "actionFailed": "操作未完成，请重试",
    "settings": "打开系统设置",
    "request": "开启权限",
    "check": "检查权限",
    "retry": "重试",
    "continue": "继续截图",
    "close": "关闭",
    "help": "遇到问题",
    "restart": "重启应用",
    "restartTitle": "保存工作后再重启",
    "restartDescription": "重启会中断正在运行的任务和终端，并取消本次截图",
    "restartConfirm": "重启应用",
    "back": "返回"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("overlay.windowTitle", "截图"),
        ("overlay.writeComment", "写评论"),
        ("overlay.close", "退出截图"),
        ("overlay.move", "移动选区"),
        ("overlay.comment", "补充希望 Kimi 关注的内容（可选）"),
        ("overlay.add", "添加到对话"),
        ("overlay.addHint", "Enter 添加 · Shift+Enter 换行"),
        ("overlay.copy", "复制"),
        ("overlay.save", "保存"),
        ("overlay.pin", "贴图"),
        ("overlay.reselectConfirm", "再次右键可重新框选，当前标注将被删除"),
        ("overlay.undo", "撤销"),
        ("overlay.redo", "重做"),
        ("overlay.deleteSelected", "删除选中标注"),
        ("overlay.clearAnnotations", "清空全部标注"),
        ("overlay.imageOnly", "本次操作仅生成图片，再点一次继续"),
        ("overlay.failed", "截图处理失败，请重试"),
        ("overlay.select", "选择"),
        ("overlay.rect", "矩形"),
        ("overlay.ellipse", "椭圆"),
        ("overlay.line", "直线"),
        ("overlay.arrow", "箭头"),
        ("overlay.pen", "画笔"),
        ("overlay.text", "文字"),
        ("overlay.number", "标号"),
        ("overlay.mosaic", "马赛克"),
        ("overlay.pixelSize", "色块大小"),
        ("overlay.fill", "填充"),
        ("overlay.width", "线宽"),
        ("overlay.fontSize", "字号"),
        ("loupe.info", "像素信息"),
        ("loupe.position", "坐标"),
        ("loupe.copy", "复制颜色"),
        ("loupe.copied", "已复制颜色"),
        ("loupe.copyHint", "按 C 复制颜色值"),
        ("loupe.switchHint", "按 Shift 切换 RGBA/HEX"),
        ("pin.windowTitle", "贴图"),
        ("pin.imageDescription", "已贴图的截图"),
        ("pin.close", "关闭"),
        ("guidance.permissionTitle", "开启截屏权限"),
        ("guidance.captureTitle", "恢复屏幕访问"),
        ("guidance.readyTitle", "继续截图"),
        ("guidance.helpTitle", "解决截屏问题"),
        ("guidance.permissionBefore", "在系统设置中，允许"),
        ("guidance.requestBefore", "允许"),
        ("guidance.permissionAfter", "录制屏幕"),
        ("guidance.captureDescription", "暂时无法读取屏幕，重新检查后继续截图"),
        ("guidance.restricted", "屏幕录制受设备策略限制，请联系设备管理员"),
        ("guidance.settingsPath", "系统设置 → 隐私与安全性 → 屏幕与系统音频录制"),
        ("guidance.olderSettings", "旧版系统中此项叫“屏幕录制”"),
        ("guidance.addApp", "列表没有应用时，用“＋”添加当前应用"),
        ("guidance.reveal", "在 Finder 中显示应用"),
        ("guidance.macRecovery", "已开启仍无效时，关闭再打开开关。若系统要求重启，先保存工作"),
        ("guidance.windowsRecovery", "暂时无法读取屏幕，返回已解锁的桌面后重试"),
        ("guidance.windowsFallback", "也可按 Win + Shift + S 截图，再粘贴到会话"),
        ("guidance.windowsHelp", "安全桌面、受保护内容或设备策略可能限制截图"),
        ("guidance.linuxRecovery", "检查系统屏幕共享提示后重试，或用系统截图工具截图后粘贴"),
        ("guidance.checking", "正在检查…"),
        ("guidance.ready", "屏幕访问已开启，可以继续截图"),
        ("guidance.blocked", "权限尚未生效，请开启对应应用的开关后重试"),
        ("guidance.unavailable", "仍无法读取屏幕，可在“遇到问题”中查看详情"),
        ("guidance.settingsFailed", "无法打开设置，可在“遇到问题”中查看设置路径"),
        ("guidance.actionFailed", "操作未完成，请重试"),
        ("guidance.settings", "打开系统设置"),
        ("guidance.request", "开启权限"),
        ("guidance.check", "检查权限"),
        ("guidance.retry", "重试"),
        ("guidance.continue", "继续截图"),
        ("guidance.close", "关闭"),
        ("guidance.help", "遇到问题"),
        ("guidance.restart", "重启应用"),
        ("guidance.restartTitle", "保存工作后再重启"),
        ("guidance.restartDescription", "重启会中断正在运行的任务和终端，并取消本次截图"),
        ("guidance.restartConfirm", "重启应用"),
        ("guidance.back", "返回"),
    ]
}

#[cfg(test)]
mod tests {
    use super::{locale_entries, locale_tree};

    #[core::prelude::v1::test]
    fn exposes_nested_and_flattened_locale_data() {
        let tree = locale_tree();
        assert!(tree.get("overlay").is_some());
        assert!(tree.get("loupe").is_some());
        assert!(tree.get("pin").is_some());
        assert!(tree.get("guidance").is_some());
        assert!(!locale_entries().is_empty());
        for (key, value) in locale_entries() {
            let mut node = &tree;
            for part in key.split('.') {
                node = node.get(part).expect("locale key exists");
            }
            assert_eq!(node.as_str(), Some(value));
        }
    }
}
