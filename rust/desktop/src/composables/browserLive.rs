// Browser webview tab registry (apps/desktop/src/main/window + browser-view).

#[derive(Default)]
struct BrowserLiveTab {
    title: String,
    loading: bool,
    favicon: Option<String>,
    favicon_url: String,
}

fn browser_live_state() -> &'static std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, BrowserLiveTab>>> {
    static LIVE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, BrowserLiveTab>>>> = std::sync::OnceLock::new();
    LIVE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())))
}

fn browser_live_forget(tab_id: &str) {
    if let Ok(mut live) = browser_live_state().lock() {
        live.remove(tab_id);
    }
}

fn browser_webview_builder(tab_id: &str) -> wry::WebViewBuilder<'static> {
    let title_live = browser_live_state().clone();
    let title_tab = tab_id.to_string();
    let load_live = browser_live_state().clone();
    let load_tab = tab_id.to_string();
    wry::WebViewBuilder::new()
        .with_document_title_changed_handler(move |title: String| {
            if let Ok(mut live) = title_live.lock() {
                live.entry(title_tab.clone()).or_default().title = title;
            }
        })
        .with_on_page_load_handler(move |event: wry::PageLoadEvent, _url: String| {
            if let Ok(mut live) = load_live.lock() {
                let entry = live.entry(load_tab.clone()).or_default();
                match event {
                    wry::PageLoadEvent::Started => {
                        entry.loading = true;
                        entry.title.clear();
                    }
                    wry::PageLoadEvent::Finished => entry.loading = false,
                }
            }
        })
        .with_initialization_script(BROWSER_PAGE_DIALOG_INIT_SCRIPT)
        .with_url("about:blank")
        .with_navigation_handler({
            let nav_tab = tab_id.to_string();
            move |url: String| {
                if url.trim().to_ascii_lowercase().starts_with("file:") {
                    return false;
                }
                let now = browser_now_ms();
                let granted = browser_unload_grants()
                    .lock()
                    .map(|g| {
                        g.get(&nav_tab)
                            .map(|at| at.elapsed() < Duration::from_secs(10))
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if granted {
                    return true;
                }
                let armed = browser_beforeunload_armed()
                    .lock()
                    .map(|s| s.contains(&nav_tab))
                    .unwrap_or(false);
                if !armed {
                    return true;
                }
                let mut already = false;
                if let Ok(mut s) = browser_unload_pending_tabs().lock() {
                    already = !s.insert(nav_tab.clone());
                }
                if !already {
                    let pending = PendingPageDialog {
                        dialog_id: browser_next_dialog_id(),
                        tab_id: nav_tab.clone(),
                        kind: "beforeunload".to_string(),
                        origin: String::new(),
                        message: String::new(),
                        default_value: None,
                        target: Some(url.clone()),
                        accept: None,
                        multiple: None,
                        files: None,
                        repeat: None,
                        opened_at_ms: now,
                        user_only: false,
                        agent_choice: None,
                        linger_until: None,
                    };
                    if let Ok(mut q) = browser_dialog_inbox().lock() {
                        if q.len() < 64 {
                            q.push(pending);
                        }
                    }
                }
                false
            }
        })
        .with_ipc_handler({
            let ipc_tab = tab_id.to_string();
            move |req| {
                let body = req.body().clone();
                let Ok(v) = serde_json::from_str::<Value>(&body) else {
                    return;
                };
                if v.get("kimiAnnotation").and_then(Value::as_bool) == Some(true) {
                    let ann_id = v
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let ann_kind = v
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if browser_ref_id_valid(&ann_id) {
                        let msg = BrowserAnnotationPickMsg {
                            tab_id: ipc_tab.clone(),
                            id: ann_id,
                            cancelled: ann_kind != "picked",
                            capture: if ann_kind == "picked" {
                                v.get("capture").cloned()
                            } else {
                                None
                            },
                        };
                        if let Ok(mut q) = browser_annotation_inbox().lock() {
                            if q.len() < 16 {
                                q.push(msg);
                            }
                        }
                    }
                    return;
                }
                if v.get("kimiPageDialog").and_then(Value::as_bool) != Some(true) {
                    return;
                }
                let kind = v
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                match kind.as_str() {
                    "beforeunload-armed" => {
                        if let Ok(mut s) = browser_beforeunload_armed().lock() {
                            s.insert(ipc_tab.clone());
                        }
                    }
                    "alert" | "confirm" | "prompt" => {
                        let pending = PendingPageDialog {
                            dialog_id: browser_next_dialog_id(),
                            tab_id: ipc_tab.clone(),
                            kind,
                            origin: v
                                .get("origin")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            message: browser_clip_text(
                                v.get("message").and_then(Value::as_str).unwrap_or(""),
                                4096,
                            ),
                            default_value: v
                                .get("defaultValue")
                                .and_then(Value::as_str)
                                .map(|s| browser_clip_text(s, 10000)),
                            target: None,
                            accept: None,
                            multiple: None,
                            files: None,
                            repeat: None,
                            opened_at_ms: browser_now_ms(),
                            user_only: false,
                            agent_choice: None,
                            linger_until: None,
                        };
                        if let Ok(mut q) = browser_dialog_inbox().lock() {
                            if q.len() < 64 {
                                q.push(pending);
                            }
                        }
                    }
                    _ => {}
                }
            }
        })
        .with_new_window_req_handler(|url: String, _features| {
            let target = url.trim();
            if (target.to_ascii_lowercase().starts_with("http://")
                || target.to_ascii_lowercase().starts_with("https://"))
                && !target.starts_with('-')
                && !target.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                let _ = try_open_url(target);
            }
            wry::NewWindowResponse::Deny
        })
}
#[derive(Default)]
struct BrowserLiveTab {
    title: String,
    loading: bool,
    favicon: Option<String>,
    favicon_url: String,
}

fn browser_live_state() -> &'static std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, BrowserLiveTab>>> {
    static LIVE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, BrowserLiveTab>>>> = std::sync::OnceLock::new();
    LIVE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())))
}

fn browser_live_forget(tab_id: &str) {
    if let Ok(mut live) = browser_live_state().lock() {
        live.remove(tab_id);
    }
}

fn browser_webview_builder(tab_id: &str) -> wry::WebViewBuilder<'static> {
    let title_live = browser_live_state().clone();
    let title_tab = tab_id.to_string();
    let load_live = browser_live_state().clone();
    let load_tab = tab_id.to_string();
    wry::WebViewBuilder::new()
        .with_document_title_changed_handler(move |title: String| {
            if let Ok(mut live) = title_live.lock() {
                live.entry(title_tab.clone()).or_default().title = title;
            }
        })
        .with_on_page_load_handler(move |event: wry::PageLoadEvent, _url: String| {
            if let Ok(mut live) = load_live.lock() {
                let entry = live.entry(load_tab.clone()).or_default();
                match event {
                    wry::PageLoadEvent::Started => {
                        entry.loading = true;
                        entry.title.clear();
                    }
                    wry::PageLoadEvent::Finished => entry.loading = false,
                }
            }
        })
        .with_initialization_script(BROWSER_PAGE_DIALOG_INIT_SCRIPT)
        .with_url("about:blank")
        .with_navigation_handler({
            let nav_tab = tab_id.to_string();
            move |url: String| {
                if url.trim().to_ascii_lowercase().starts_with("file:") {
                    return false;
                }
                let now = browser_now_ms();
                let granted = browser_unload_grants()
                    .lock()
                    .map(|g| {
                        g.get(&nav_tab)
                            .map(|at| at.elapsed() < Duration::from_secs(10))
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if granted {
                    return true;
                }
                let armed = browser_beforeunload_armed()
                    .lock()
                    .map(|s| s.contains(&nav_tab))
                    .unwrap_or(false);
                if !armed {
                    return true;
                }
                let mut already = false;
                if let Ok(mut s) = browser_unload_pending_tabs().lock() {
                    already = !s.insert(nav_tab.clone());
                }
                if !already {
                    let pending = PendingPageDialog {
                        dialog_id: browser_next_dialog_id(),
                        tab_id: nav_tab.clone(),
                        kind: "beforeunload".to_string(),
                        origin: String::new(),
                        message: String::new(),
                        default_value: None,
                        target: Some(url.clone()),
                        accept: None,
                        multiple: None,
                        files: None,
                        repeat: None,
                        opened_at_ms: now,
                        user_only: false,
                        agent_choice: None,
                        linger_until: None,
                    };
                    if let Ok(mut q) = browser_dialog_inbox().lock() {
                        if q.len() < 64 {
                            q.push(pending);
                        }
                    }
                }
                false
            }
        })
        .with_ipc_handler({
            let ipc_tab = tab_id.to_string();
            move |req| {
                let body = req.body().clone();
                let Ok(v) = serde_json::from_str::<Value>(&body) else {
                    return;
                };
                if v.get("kimiAnnotation").and_then(Value::as_bool) == Some(true) {
                    let ann_id = v
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let ann_kind = v
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if browser_ref_id_valid(&ann_id) {
                        let msg = BrowserAnnotationPickMsg {
                            tab_id: ipc_tab.clone(),
                            id: ann_id,
                            cancelled: ann_kind != "picked",
                            capture: if ann_kind == "picked" {
                                v.get("capture").cloned()
                            } else {
                                None
                            },
                        };
                        if let Ok(mut q) = browser_annotation_inbox().lock() {
                            if q.len() < 16 {
                                q.push(msg);
                            }
                        }
                    }
                    return;
                }
                if v.get("kimiPageDialog").and_then(Value::as_bool) != Some(true) {
                    return;
                }
                let kind = v
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                match kind.as_str() {
                    "beforeunload-armed" => {
                        if let Ok(mut s) = browser_beforeunload_armed().lock() {
                            s.insert(ipc_tab.clone());
                        }
                    }
                    "alert" | "confirm" | "prompt" => {
                        let pending = PendingPageDialog {
                            dialog_id: browser_next_dialog_id(),
                            tab_id: ipc_tab.clone(),
                            kind,
                            origin: v
                                .get("origin")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            message: browser_clip_text(
                                v.get("message").and_then(Value::as_str).unwrap_or(""),
                                4096,
                            ),
                            default_value: v
                                .get("defaultValue")
                                .and_then(Value::as_str)
                                .map(|s| browser_clip_text(s, 10000)),
                            target: None,
                            accept: None,
                            multiple: None,
                            files: None,
                            repeat: None,
                            opened_at_ms: browser_now_ms(),
                            user_only: false,
                            agent_choice: None,
                            linger_until: None,
                        };
                        if let Ok(mut q) = browser_dialog_inbox().lock() {
                            if q.len() < 64 {
                                q.push(pending);
                            }
                        }
                    }
                    _ => {}
                }
            }
        })
        .with_new_window_req_handler(|url: String, _features| {
            let target = url.trim();
            if (target.to_ascii_lowercase().starts_with("http://")
                || target.to_ascii_lowercase().starts_with("https://"))
                && !target.starts_with('-')
                && !target.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                let _ = try_open_url(target);
            }
            wry::NewWindowResponse::Deny
        })
}
