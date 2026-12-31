//! Mirror of `packages/app-i18n/src/locales/zh/filePreview.ts` (locale data, 35 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/filePreview.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "empty": "选择左侧文件预览",
  "loading": "加载中…",
  "copy": "复制",
  "copied": "已复制",
  "copyPath": "复制路径",
  "openInEditor": "打开",
  "openInSystemBrowser": "在系统浏览器打开",
  "openInPanelBrowser": "在侧边面板浏览器打开",
  "openFailed": "无法打开文件",
  "reveal": "显示",
  "download": "下载",
  "close": "关闭",
  "moreActions": "更多操作",
  "refresh": "刷新",
  "assumedResolution": "此链接按当前项目解析：{path}",
  "truncatedNotice": "文件过大，仅显示前 {shown}（完整大小 {total}），可下载后查看全文",
  "csvTruncatedNotice": "表格行数过多，仅显示前 {shown} 行（共 {total} 行）",
  "metadata": "元数据",
  "markdownCode": "代码",
  "preview": "预览",
  "source": "源码",
  "fit": "适应",
  "actual": "原始",
  "pdfNoPreview": "无法内嵌预览此 PDF，可以下载后查看",
  "unsupportedFormat": "暂不支持预览该格式文件",
  "copyCode": "复制代码",
  "goToLine": "行号",
  "errors": {
    "emptyPath": "文件路径为空",
    "unsupportedPath": "不支持预览 URL 或远程路径",
    "outsideWorkspace": "只能预览当前项目内的文件",
    "isDirectory": "请选择具体文件，而不是目录",
    "notFound": "文件不存在或已被移动",
    "notFoundInWorkspace": "当前项目中找不到 {path}，它可能属于其他目录",
    "tooLarge": "文件过大，暂不支持预览",
    "loadFailed": "无法读取这个文件"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("empty", "选择左侧文件预览"),
        ("loading", "加载中…"),
        ("copy", "复制"),
        ("copied", "已复制"),
        ("copyPath", "复制路径"),
        ("openInEditor", "打开"),
        ("openInSystemBrowser", "在系统浏览器打开"),
        ("openInPanelBrowser", "在侧边面板浏览器打开"),
        ("openFailed", "无法打开文件"),
        ("reveal", "显示"),
        ("download", "下载"),
        ("close", "关闭"),
        ("moreActions", "更多操作"),
        ("refresh", "刷新"),
        ("assumedResolution", "此链接按当前项目解析：{path}"),
        ("truncatedNotice", "文件过大，仅显示前 {shown}（完整大小 {total}），可下载后查看全文"),
        ("csvTruncatedNotice", "表格行数过多，仅显示前 {shown} 行（共 {total} 行）"),
        ("metadata", "元数据"),
        ("markdownCode", "代码"),
        ("preview", "预览"),
        ("source", "源码"),
        ("fit", "适应"),
        ("actual", "原始"),
        ("pdfNoPreview", "无法内嵌预览此 PDF，可以下载后查看"),
        ("unsupportedFormat", "暂不支持预览该格式文件"),
        ("copyCode", "复制代码"),
        ("goToLine", "行号"),
        ("errors.emptyPath", "文件路径为空"),
        ("errors.unsupportedPath", "不支持预览 URL 或远程路径"),
        ("errors.outsideWorkspace", "只能预览当前项目内的文件"),
        ("errors.isDirectory", "请选择具体文件，而不是目录"),
        ("errors.notFound", "文件不存在或已被移动"),
        ("errors.notFoundInWorkspace", "当前项目中找不到 {path}，它可能属于其他目录"),
        ("errors.tooLarge", "文件过大，暂不支持预览"),
        ("errors.loadFailed", "无法读取这个文件"),
    ]
}
