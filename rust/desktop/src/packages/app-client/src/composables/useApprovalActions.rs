use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;

pub fn browser_text_value(v: Option<&Value>) -> String {
    match v.and_then(Value::as_str) {
        Some(s) => s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect(),
        None => String::new(),
    }
}

pub fn browser_point_of(v: &Value, kx: &str, ky: &str) -> String {
    let x = v.get(kx).and_then(Value::as_f64).filter(|n| n.is_finite());
    let y = v.get(ky).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (x, y) {
        (Some(x), Some(y)) => format!("({}, {})", x.round() as i64, y.round() as i64),
        _ => String::new(),
    }
}

pub fn browser_approval_label(action: &str, locale: Locale) -> String {
    if locale == Locale::En {
        return match action {
            "waitCondition" => "Wait for page condition",
            "crop" => "View screenshot detail",
            "readText" => "Read page text",
            "guardedClick" => "Inspect and click control",
            "listHistory" => "Read browsing history",
            "listDownloads" => "Read download records",
            "listDevices" => "List device presets",
            "setDevice" => "Change device mode",
            "inspectBrowser" => "Inspect browser state",
            "showBrowser" => "Show browser panel",
            "createTab" => "Open a new tab",
            "switchTab" => "Show tab",
            "activateTab" => "Take control of tab",
            "releaseTab" => "Release tab control",
            "closeTab" => "Close tab",
            "inspectPage" => "Inspect page state",
            "navigate" => "Open page",
            "search" => "Search the web",
            "back" => "Go back",
            "forward" => "Go forward",
            "reload" => "Reload page",
            "stop" => "Stop loading page",
            "wait" => "Wait for page to load",
            "screenshot" => "Capture page screenshot",
            "click" => "Click page element",
            "doubleClick" => "Double-click page element",
            "rightClick" => "Right-click page element",
            "hover" => "Hover over page element",
            "scroll" => "Scroll page",
            "drag" => "Drag page element",
            "fill" => "Fill page field",
            "type" => "Type text",
            "press" => "Send keystrokes",
            "elements" => "Inspect page elements",
            "select" => "Select option",
            "check" => "Check option",
            "uncheck" => "Uncheck option",
            "reveal" => "Scroll to page element",
            _ => "Use browser",
        }
        .to_string();
    }
    match action {
        "waitCondition" => "等待页面满足条件",
        "crop" => "查看截图细节",
        "readText" => "读取页面文字",
        "guardedClick" => "检查并点击页面控件",
        "listHistory" => "查看浏览历史",
        "listDownloads" => "查看下载记录",
        "listDevices" => "查看设备预设",
        "setDevice" => "更改设备模式",
        "inspectBrowser" => "查看浏览器状态",
        "showBrowser" => "打开浏览器面板",
        "createTab" => "新建标签页",
        "switchTab" => "显示标签页",
        "activateTab" => "接管标签页",
        "releaseTab" => "释放标签页控制权",
        "closeTab" => "关闭标签页",
        "inspectPage" => "查看页面状态",
        "navigate" => "打开页面",
        "search" => "搜索网页",
        "back" => "返回上一页",
        "forward" => "前往下一页",
        "reload" => "刷新页面",
        "stop" => "停止加载页面",
        "wait" => "等待页面加载",
        "screenshot" => "截取页面截图",
        "click" => "点击页面元素",
        "doubleClick" => "双击页面元素",
        "rightClick" => "右键点击页面元素",
        "hover" => "悬停在页面元素上",
        "scroll" => "滚动页面",
        "drag" => "拖拽页面元素",
        "fill" => "填写页面字段",
        "type" => "输入文本",
        "press" => "发送按键",
        "elements" => "查看页面元素",
        "select" => "选择选项",
        "check" => "勾选选项",
        "uncheck" => "取消勾选选项",
        "reveal" => "滚动至页面元素",
        _ => "使用浏览器",
    }
    .to_string()
}

const ALREADY_RESOLVED_CODE: i64 = 40902;

fn is_already_resolved_error(code: Option<i64>) -> bool {
    code == Some(ALREADY_RESOLVED_CODE)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalActionResult {
    pub removed: bool,
    pub clear_answered: bool,
    pub report_failure: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ApprovalActions;

impl ApprovalActions {
    pub fn respond_approval(
        &self,
        has_active_session: bool,
        began: bool,
        succeeded: bool,
        error_code: Option<i64>,
        same_generation: bool,
    ) -> ApprovalActionResult {
        if !has_active_session || !began {
            return ApprovalActionResult::default();
        }
        if succeeded || is_already_resolved_error(error_code) {
            ApprovalActionResult {
                removed: true,
                clear_answered: false,
                report_failure: false,
            }
        } else {
            ApprovalActionResult {
                removed: false,
                clear_answered: same_generation,
                report_failure: true,
            }
        }
    }

    pub fn respond_question(
        &self,
        has_active_session: bool,
        began: bool,
        succeeded: bool,
        error_code: Option<i64>,
    ) -> ApprovalActionResult {
        if !has_active_session || !began {
            return ApprovalActionResult::default();
        }
        if succeeded || is_already_resolved_error(error_code) {
            ApprovalActionResult {
                removed: true,
                clear_answered: false,
                report_failure: false,
            }
        } else {
            ApprovalActionResult {
                removed: false,
                clear_answered: false,
                report_failure: true,
            }
        }
    }

    pub fn dismiss_question(
        &self,
        has_active_session: bool,
        began: bool,
        succeeded: bool,
        error_code: Option<i64>,
    ) -> ApprovalActionResult {
        self.respond_question(has_active_session, began, succeeded, error_code)
    }
}

pub fn use_approval_actions() -> ApprovalActions {
    ApprovalActions
}



