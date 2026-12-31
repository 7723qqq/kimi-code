//! Browser webview tab state (renderer/components/browser/PanelBrowserTab.vue).

use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;

#[derive(Default)]
pub struct BrowserLiveTab {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub favicon: Option<String>,
    pub favicon_url: String,
}

pub fn browser_live_state() -> &'static std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, BrowserLiveTab>>> {
    static LIVE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, BrowserLiveTab>>>> = std::sync::OnceLock::new();
    LIVE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())))
}

pub fn browser_live_forget(tab_id: &str) {
    browser_control_input_tokens().lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(tab_id);
    super::native_downloads::native_download_forget_tab(tab_id);
    super::native_find::native_browser_find_forget(tab_id);
    super::native_local_pages::forget_local_page(tab_id);
    if let Ok(mut live) = browser_live_state().lock() {
        live.remove(tab_id);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlInputEvent {
    pub tab_id: String,
    pub kind: String,
    pub pointer_kind: String,
    pub input_type: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub drag: Option<bool>,
}

pub fn browser_control_input_inbox() -> &'static std::sync::Arc<std::sync::Mutex<Vec<BrowserControlInputEvent>>> {
    static INBOX: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<Vec<BrowserControlInputEvent>>>> =
        std::sync::OnceLock::new();
    INBOX.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(Vec::new())))
}

fn browser_control_input_tokens() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    static TOKENS: OnceLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();
    TOKENS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn browser_control_events_script(tab_id: &str) -> String {
    let tab_json = serde_json::to_string(tab_id).unwrap_or_else(|_| "\"\"".to_string());
    let mut bytes = [0u8; 32];
    let token = match getrandom::fill(&mut bytes) {
        Ok(()) => Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>()),
        Err(error) => { crate::apps::desktop::src::main::diagnostics::log::warn(&format!("Browser input channel initialization failed: {error}")); None }
    };
    let mut tokens = browser_control_input_tokens().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(token) = &token { tokens.insert(tab_id.to_string(), token.clone()); } else { tokens.remove(tab_id); }
    drop(tokens);
    let token_json = serde_json::to_string(&token).unwrap_or_else(|_| "null".to_string());
    r#"(function(){
if (window.top !== window) return;
var tabId = __TAB__;
var inputToken = __INPUT_TOKEN__;
var lastMove = 0;
var stringify = JSON.stringify;
var postMessage = window.ipc.postMessage.bind(window.ipc);
var nowMs = Date.now;
function mode(){ try { return window.__kimiBrowserControlMode || ""; } catch(e) { return ""; } }
function send(obj){
  try {
    var payload = { __proto__: null, kimiControl: true, tabId: tabId, inputToken: inputToken,
      type: obj.type, pointerKind: obj.pointerKind, inputType: obj.inputType, x: obj.x, y: obj.y, drag: obj.drag };
    postMessage(stringify(payload));
  } catch(e) {}
}
function block(e){ if (mode() === "running") { try { e.preventDefault(); e.stopPropagation(); } catch(_) {} } }
function sendPointer(kind, x, y, drag){
  var obj = { __proto__: null, type: "pointer", pointerKind: kind };
  if (typeof x === "number" && typeof y === "number") { obj.x = x; obj.y = y; }
  if (drag) obj.drag = true;
  send(obj);
}
function sendInput(inputType){ send({ __proto__: null, type: "input", inputType: inputType }); }
window.addEventListener("mousemove", function(e){
  if (!e.isTrusted) return;
  if (!mode()) return;
  var now = nowMs();
  if (now - lastMove < 50) return;
  lastMove = now;
  sendPointer("move", e.clientX, e.clientY, false);
}, true);
window.addEventListener("mousedown", function(e){
  if (!e.isTrusted) return;
  block(e);
  sendPointer("down", e.clientX, e.clientY, (e.buttons & 1) === 1);
  sendInput("mouseDown");
}, true);
window.addEventListener("mouseup", function(e){
  if (!e.isTrusted) return;
  block(e);
  sendPointer("up", e.clientX, e.clientY, false);
}, true);
window.addEventListener("wheel", function(e){
  if (!e.isTrusted) return;
  block(e);
  sendPointer("scroll", e.clientX, e.clientY, false);
  sendInput("mouseWheel");
}, { capture: true, passive: false });
window.addEventListener("keydown", function(e){
  if (!e.isTrusted) return;
  block(e);
  sendPointer("key", undefined, undefined, false);
  sendInput("keyDown");
}, true);
window.addEventListener("input", function(e){
  if (!e.isTrusted) return;
  sendPointer("type", undefined, undefined, false);
}, true);
window.addEventListener("resize", function(e){
  if (!e.isTrusted) return;
  if (mode()) send({ __proto__: null, type: "resize" });
}, true);
})()"#
        .replace("__TAB__", &tab_json)
        .replace("__INPUT_TOKEN__", &token_json)
}

pub fn browser_control_record_input(value: &Value, fallback_tab_id: &str) -> Option<BrowserControlInputEvent> {
    if value.get("kimiControl").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let tab_id = value
        .get("tabId")
        .and_then(Value::as_str)
        .unwrap_or(fallback_tab_id)
        .to_string();
    if tab_id != fallback_tab_id { return None; }
    let token = value.get("inputToken").and_then(Value::as_str)?;
    if !browser_control_input_tokens().lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(fallback_tab_id).is_some_and(|expected| expected == token) { return None; }
    let kind = value.get("type").and_then(Value::as_str)?.to_string();
    if !matches!(kind.as_str(), "pointer" | "input" | "resize") {
        return None;
    }
    let pointer_kind = value
        .get("pointerKind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if kind == "pointer"
        && !matches!(
            pointer_kind.as_str(),
            "move" | "down" | "up" | "type" | "key" | "scroll"
        )
    {
        return None;
    }
    let input_type = value
        .get("inputType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let x = value.get("x").and_then(Value::as_f64).filter(|value| value.is_finite());
    let y = value.get("y").and_then(Value::as_f64).filter(|value| value.is_finite());
    let drag = value.get("drag").and_then(Value::as_bool);
    Some(BrowserControlInputEvent {
        tab_id,
        kind,
        pointer_kind,
        input_type,
        x,
        y,
        drag,
    })
}

pub fn browser_webview_builder(tab_id: &str) -> wry::WebViewBuilder<'static> {
    browser_webview_builder_with_context(tab_id, None)
}

pub fn browser_webview_builder_with_context<'a>(tab_id: &str, context: Option<&'a mut wry::WebContext>) -> wry::WebViewBuilder<'a> {
    let control_script = browser_control_events_script(tab_id);
    let title_live = browser_live_state().clone();
    let title_tab = tab_id.to_string();
    let load_live = browser_live_state().clone();
    let load_tab = tab_id.to_string();
    let builder = match context {
        Some(context) => wry::WebViewBuilder::new_with_web_context(context),
        None => wry::WebViewBuilder::new(),
    };
    let builder = super::native_local_pages::configure_local_pages(builder, tab_id);
    builder.with_document_title_changed_handler(move |title: String| {
            if let Ok(mut live) = title_live.lock() {
                live.entry(title_tab.clone()).or_default().title = title;
            }
        })
        .with_on_page_load_handler(move |event: wry::PageLoadEvent, url: String| {
            if let Ok(mut live) = load_live.lock() {
                let entry = live.entry(load_tab.clone()).or_default();
                if url != "about:blank" { entry.url = url; }
                match event {
                    wry::PageLoadEvent::Started => {
                        super::native_find::native_browser_find_forget(&load_tab);
                        entry.loading = true;
                        entry.title.clear();
                    }
                    wry::PageLoadEvent::Finished => entry.loading = false,
                }
            }
        })
        .with_initialization_script(BROWSER_PAGE_DIALOG_INIT_SCRIPT)
        .with_initialization_script(&control_script)
        .with_url("about:blank")
        .with_navigation_handler({
            let nav_tab = tab_id.to_string();
            move |url: String| {
                if url.trim().to_ascii_lowercase().starts_with("file:") || !super::native_local_pages::local_page_navigation(&nav_tab, &url) {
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
                    super::native_local_pages::local_page_navigation_accepted(&nav_tab, &url);
                    return true;
                }
                let armed = browser_beforeunload_armed()
                    .lock()
                    .map(|s| s.contains(&nav_tab))
                    .unwrap_or(false);
                if !armed {
                    super::native_local_pages::local_page_navigation_accepted(&nav_tab, &url);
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
                if let Some(event) = browser_control_record_input(&v, &ipc_tab) {
                    if let Ok(mut inbox) = browser_control_input_inbox().lock() {
                        if inbox.len() < 256 {
                            inbox.push(event);
                        }
                    }
                    return;
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn control_events_script_embeds_tab_and_gates_on_control_mode() {
        let script = browser_control_events_script("tab-\"1\"");
        assert!(script.contains("var tabId = \"tab-\\\"1\\\"\";"));
        assert!(script.contains("__kimiBrowserControlMode"));
        assert!(script.contains("window.ipc.postMessage"));
        assert!(script.contains("mousedown"));
        assert!(script.contains("keydown"));
        assert!(script.contains("wheel"));
        assert!(script.contains("resize"));
        assert_eq!(script.matches("if (!e.isTrusted) return;").count(), 7);
        assert!(!script.contains("function sendInput(inputType){ if (mode())"));
        assert!(script.contains("function sendPointer(kind, x, y, drag){\n  var obj"));
    }

    #[core::prelude::v1::test]
    fn input_bootstrap_resists_page_monkey_patching_and_synthetic_events() {
        let script = browser_control_events_script("adversarial-input-tab");
        let harness = include_str!("native-input-adversarial.js").replace("__BOOTSTRAP__", &serde_json::to_string(&script).unwrap());
        let output = std::process::Command::new("bun").args(["--eval", &harness]).output().expect("Bun is required by the repository test toolchain");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        browser_control_input_tokens().lock().unwrap().remove("adversarial-input-tab");
    }

    fn input_token(tab_id: &str) -> String {
        browser_control_events_script(tab_id);
        browser_control_input_tokens().lock().unwrap().get(tab_id).unwrap().clone()
    }

    #[core::prelude::v1::test]
    fn input_channel_rejects_page_forgery_cross_tab_and_old_view_messages() {
        let first = input_token("input-auth-source");
        input_token("input-auth-other");
        let event = json!({ "kimiControl": true, "tabId": "input-auth-source", "type": "input", "inputType": "keyDown", "inputToken": first });
        assert!(browser_control_record_input(&event, "input-auth-source").is_some());
        assert!(browser_control_record_input(&event, "input-auth-other").is_none());
        let mut forged = event.clone();
        forged["inputToken"] = json!("page-supplied-token");
        assert!(browser_control_record_input(&forged, "input-auth-source").is_none());
        forged.as_object_mut().unwrap().remove("inputToken");
        assert!(browser_control_record_input(&forged, "input-auth-source").is_none());
        input_token("input-auth-source");
        assert!(browser_control_record_input(&event, "input-auth-source").is_none());
        let mut tokens = browser_control_input_tokens().lock().unwrap();
        tokens.remove("input-auth-source");
        tokens.remove("input-auth-other");
    }

    #[core::prelude::v1::test]
    fn parses_valid_control_input_payloads_and_rejects_bad_ones() {
        let token2 = input_token("tab-2");
        let token3 = input_token("tab-3");
        let token4 = input_token("tab-4");
        let pointer = browser_control_record_input(
            &json!({
                "kimiControl": true,
                "tabId": "tab-2",
                "inputToken": token2,
                "type": "pointer",
                "pointerKind": "down",
                "x": 12.5,
                "y": 30,
                "drag": true
            }),
            "tab-2",
        )
        .unwrap();
        assert_eq!(pointer.tab_id, "tab-2");
        assert_eq!(pointer.kind, "pointer");
        assert_eq!(pointer.pointer_kind, "down");
        assert_eq!(pointer.x, Some(12.5));
        assert_eq!(pointer.y, Some(30.0));
        assert_eq!(pointer.drag, Some(true));
        let input = browser_control_record_input(
            &json!({ "kimiControl": true, "type": "input", "inputType": "keyDown", "inputToken": token3 }),
            "tab-3",
        )
        .unwrap();
        assert_eq!(input.tab_id, "tab-3");
        assert_eq!(input.input_type, "keyDown");
        assert!(browser_control_record_input(&json!({ "type": "pointer" }), "tab").is_none());
        assert!(browser_control_record_input(
            &json!({ "kimiControl": true, "type": "pointer", "pointerKind": "bad", "inputToken": token3 }),
            "tab-3"
        )
        .is_none());
        assert!(browser_control_record_input(
            &json!({ "kimiControl": true, "type": "other", "inputToken": token3 }),
            "tab-3"
        )
        .is_none());
        let resize = browser_control_record_input(
            &json!({ "kimiControl": true, "type": "resize", "inputToken": token4 }),
            "tab-4",
        )
        .unwrap();
        assert_eq!(resize.kind, "resize");
        let mut tokens = browser_control_input_tokens().lock().unwrap();
        for id in ["tab-2", "tab-3", "tab-4"] { tokens.remove(id); }
    }
}
