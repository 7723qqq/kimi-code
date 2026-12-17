// Approval presentation (renderer/components/chat/ApprovalCard.vue).

fn browser_approval_label(action: &str, locale: Locale) -> String {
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

fn browser_approval_presentation(detail: &Value, locale: Locale) -> (String, String) {
    let empty_args = Value::Null;
    let args: &Value = if detail.get("protocol").and_then(Value::as_str) == Some("kimi.browser/1.0.0") {
        detail
    } else {
        &empty_args
    };
    let operation = args.get("operation").and_then(Value::as_str).unwrap_or("");
    let mut action = match operation {
        "page.wait_for" => "waitCondition",
        "page.visual.crop" => "crop",
        "page.text.snapshot" => "readText",
        "browser.get_history" => "listHistory",
        "browser.get_downloads" => "listDownloads",
        "browser.get_device_profiles" => "listDevices",
        "tab.set_device_mode" => "setDevice",
        "browser.get_state" => "inspectBrowser",
        "browser.activate_panel" => "showBrowser",
        "browser.create_tab" => "createTab",
        "browser.activate_tab" => "activateTab",
        "browser.switch_tab" => "switchTab",
        "browser.release_tab" => "releaseTab",
        "browser.close_tab" => "closeTab",
        "tab.get_state" => "inspectPage",
        "tab.navigate" => "navigate",
        "tab.search" => "search",
        "tab.go_back" => "back",
        "tab.go_forward" => "forward",
        "tab.reload" => "reload",
        "tab.stop_loading" => "stop",
        "tab.wait_for_load" => "wait",
        "page.visual.snapshot" => "screenshot",
        "page.visual.click" => "click",
        "page.visual.click_if_interactive" => "guardedClick",
        "page.visual.hover" => "hover",
        "page.visual.scroll" => "scroll",
        "page.visual.drag" => "drag",
        "page.visual.type_text" => "type",
        "page.visual.press_key" => "press",
        "page.elements.snapshot" => "elements",
        "page.element.click" => "click",
        "page.element.hover" => "hover",
        "page.element.fill" => "fill",
        "page.element.type_text" => "type",
        "page.element.press_key" => "press",
        "page.element.select_option" => "select",
        "page.element.set_checked" => "check",
        "page.element.scroll_into_view" => "reveal",
        _ => "other",
    };
    if operation == "browser.create_tab" && args.get("query").and_then(Value::as_str).is_some() {
        action = "search";
    }
    if operation == "page.element.set_checked" && args.get("checked") == Some(&Value::Bool(false)) {
        action = "uncheck";
    }
    if operation == "page.visual.click" && args.get("clickCount").and_then(Value::as_i64) == Some(2) {
        action = "doubleClick";
    } else if operation == "page.visual.click" && args.get("button").and_then(Value::as_str) == Some("right") {
        action = "rightClick";
    }
    let target = translate_text(locale, "页面元素");
    let mut detail_text = if operation.starts_with("page.element.") {
        target.clone()
    } else {
        String::new()
    };
    if action == "search" {
        detail_text = args
            .get("query")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
    } else if action == "navigate" || action == "createTab" {
        detail_text = args.get("url").and_then(Value::as_str).unwrap_or("").to_string();
    } else if action == "type" || action == "fill" {
        let entered = browser_text_value(args.get("text"));
        detail_text = if operation.starts_with("page.element.") {
            tr_fmt_named(locale, "“{text}” · {target}", &[("text", entered), ("target", target.clone())])
        } else {
            tr_fmt_named(locale, "“{text}”", &[("text", entered)])
        };
    } else if action == "press" {
        detail_text = args
            .get("keys")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|k| k.as_str().map(|_| browser_text_value(Some(k))))
                    .filter(|s| !s.is_empty() || true)
                    .collect::<Vec<_>>()
                    .join(" + ")
            })
            .unwrap_or_default();
    } else if action == "select" {
        let mut option = browser_text_value(args.get("label"));
        if option.is_empty() {
            option = browser_text_value(args.get("value"));
        }
        if option.is_empty() {
            if let Some(ix) = args.get("index").and_then(Value::as_f64).filter(|n| n.is_finite()) {
                option = tr_fmt_named(locale, "第 {index} 项", &[("index", format!("{}", ix as i64 + 1))]);
            }
        }
        detail_text = if option.is_empty() {
            target.clone()
        } else {
            tr_fmt_named(locale, "{option} · {target}", &[("option", option), ("target", target.clone())])
        };
    } else if operation == "page.visual.click_if_interactive" {
        detail_text = browser_point_of(args, "x", "y");
    } else if operation == "page.visual.click" || operation == "page.visual.hover" {
        detail_text = browser_point_of(args, "x", "y");
    } else if action == "drag" {
        let from = args.get("from").cloned().unwrap_or(Value::Null);
        let to = args.get("to").cloned().unwrap_or(Value::Null);
        let p1 = browser_point_of(&from, "x", "y");
        let p2 = browser_point_of(&to, "x", "y");
        detail_text = [p1, p2].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" → ");
    } else if action == "scroll" {
        let dx = args.get("deltaX").and_then(Value::as_f64).unwrap_or(0.0);
        let dy = args.get("deltaY").and_then(Value::as_f64).unwrap_or(0.0);
        detail_text = if dy.abs() >= dx.abs() {
            translate_text(locale, if dy < 0.0 { "向上" } else { "向下" })
        } else {
            translate_text(locale, if dx < 0.0 { "向左" } else { "向右" })
        };
    }
    (browser_approval_label(action, locale), detail_text)
}

fn approval_summary(request: Option<&Value>) -> String {
    let Some(req) = request else { return String::new() };
    let pick = |obj: &Value| -> Option<String> {
        for field in ["command", "path", "title", "message"] {
            if let Some(s) = obj.get(field).and_then(Value::as_str) {
                if !s.trim().is_empty() {
                    return Some(truncate(s, 200));
                }
            }
        }
        None
    };
    if let Some(s) = pick(req) {
        return s;
    }
    if let Some(inner) = req.get("input").or_else(|| req.get("args")) {
        if let Some(s) = pick(inner) {
            return s;
        }
    }
    for field in ["summary", "description", "detail"] {
        if let Some(s) = req.get(field).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return truncate(s, 200);
            }
        }
    }
    String::new()
}
fn browser_approval_label(action: &str, locale: Locale) -> String {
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

fn browser_approval_presentation(detail: &Value, locale: Locale) -> (String, String) {
    let empty_args = Value::Null;
    let args: &Value = if detail.get("protocol").and_then(Value::as_str) == Some("kimi.browser/1.0.0") {
        detail
    } else {
        &empty_args
    };
    let operation = args.get("operation").and_then(Value::as_str).unwrap_or("");
    let mut action = match operation {
        "page.wait_for" => "waitCondition",
        "page.visual.crop" => "crop",
        "page.text.snapshot" => "readText",
        "browser.get_history" => "listHistory",
        "browser.get_downloads" => "listDownloads",
        "browser.get_device_profiles" => "listDevices",
        "tab.set_device_mode" => "setDevice",
        "browser.get_state" => "inspectBrowser",
        "browser.activate_panel" => "showBrowser",
        "browser.create_tab" => "createTab",
        "browser.activate_tab" => "activateTab",
        "browser.switch_tab" => "switchTab",
        "browser.release_tab" => "releaseTab",
        "browser.close_tab" => "closeTab",
        "tab.get_state" => "inspectPage",
        "tab.navigate" => "navigate",
        "tab.search" => "search",
        "tab.go_back" => "back",
        "tab.go_forward" => "forward",
        "tab.reload" => "reload",
        "tab.stop_loading" => "stop",
        "tab.wait_for_load" => "wait",
        "page.visual.snapshot" => "screenshot",
        "page.visual.click" => "click",
        "page.visual.click_if_interactive" => "guardedClick",
        "page.visual.hover" => "hover",
        "page.visual.scroll" => "scroll",
        "page.visual.drag" => "drag",
        "page.visual.type_text" => "type",
        "page.visual.press_key" => "press",
        "page.elements.snapshot" => "elements",
        "page.element.click" => "click",
        "page.element.hover" => "hover",
        "page.element.fill" => "fill",
        "page.element.type_text" => "type",
        "page.element.press_key" => "press",
        "page.element.select_option" => "select",
        "page.element.set_checked" => "check",
        "page.element.scroll_into_view" => "reveal",
        _ => "other",
    };
    if operation == "browser.create_tab" && args.get("query").and_then(Value::as_str).is_some() {
        action = "search";
    }
    if operation == "page.element.set_checked" && args.get("checked") == Some(&Value::Bool(false)) {
        action = "uncheck";
    }
    if operation == "page.visual.click" && args.get("clickCount").and_then(Value::as_i64) == Some(2) {
        action = "doubleClick";
    } else if operation == "page.visual.click" && args.get("button").and_then(Value::as_str) == Some("right") {
        action = "rightClick";
    }
    let target = translate_text(locale, "页面元素");
    let mut detail_text = if operation.starts_with("page.element.") {
        target.clone()
    } else {
        String::new()
    };
    if action == "search" {
        detail_text = args
            .get("query")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
    } else if action == "navigate" || action == "createTab" {
        detail_text = args.get("url").and_then(Value::as_str).unwrap_or("").to_string();
    } else if action == "type" || action == "fill" {
        let entered = browser_text_value(args.get("text"));
        detail_text = if operation.starts_with("page.element.") {
            tr_fmt_named(locale, "“{text}” · {target}", &[("text", entered), ("target", target.clone())])
        } else {
            tr_fmt_named(locale, "“{text}”", &[("text", entered)])
        };
    } else if action == "press" {
        detail_text = args
            .get("keys")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|k| k.as_str().map(|_| browser_text_value(Some(k))))
                    .filter(|s| !s.is_empty() || true)
                    .collect::<Vec<_>>()
                    .join(" + ")
            })
            .unwrap_or_default();
    } else if action == "select" {
        let mut option = browser_text_value(args.get("label"));
        if option.is_empty() {
            option = browser_text_value(args.get("value"));
        }
        if option.is_empty() {
            if let Some(ix) = args.get("index").and_then(Value::as_f64).filter(|n| n.is_finite()) {
                option = tr_fmt_named(locale, "第 {index} 项", &[("index", format!("{}", ix as i64 + 1))]);
            }
        }
        detail_text = if option.is_empty() {
            target.clone()
        } else {
            tr_fmt_named(locale, "{option} · {target}", &[("option", option), ("target", target.clone())])
        };
    } else if operation == "page.visual.click_if_interactive" {
        detail_text = browser_point_of(args, "x", "y");
    } else if operation == "page.visual.click" || operation == "page.visual.hover" {
        detail_text = browser_point_of(args, "x", "y");
    } else if action == "drag" {
        let from = args.get("from").cloned().unwrap_or(Value::Null);
        let to = args.get("to").cloned().unwrap_or(Value::Null);
        let p1 = browser_point_of(&from, "x", "y");
        let p2 = browser_point_of(&to, "x", "y");
        detail_text = [p1, p2].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" → ");
    } else if action == "scroll" {
        let dx = args.get("deltaX").and_then(Value::as_f64).unwrap_or(0.0);
        let dy = args.get("deltaY").and_then(Value::as_f64).unwrap_or(0.0);
        detail_text = if dy.abs() >= dx.abs() {
            translate_text(locale, if dy < 0.0 { "向上" } else { "向下" })
        } else {
            translate_text(locale, if dx < 0.0 { "向左" } else { "向右" })
        };
    }
    (browser_approval_label(action, locale), detail_text)
}

fn approval_summary(request: Option<&Value>) -> String {
    let Some(req) = request else { return String::new() };
    let pick = |obj: &Value| -> Option<String> {
        for field in ["command", "path", "title", "message"] {
            if let Some(s) = obj.get(field).and_then(Value::as_str) {
                if !s.trim().is_empty() {
                    return Some(truncate(s, 200));
                }
            }
        }
        None
    };
    if let Some(s) = pick(req) {
        return s;
    }
    if let Some(inner) = req.get("input").or_else(|| req.get("args")) {
        if let Some(s) = pick(inner) {
            return s;
        }
    }
    for field in ["summary", "description", "detail"] {
        if let Some(s) = req.get(field).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return truncate(s, 200);
            }
        }
    }
    String::new()
}
