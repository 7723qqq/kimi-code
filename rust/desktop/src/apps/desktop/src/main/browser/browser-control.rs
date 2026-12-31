//! Ported from apps/desktop/src/main/browser/browser-control.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;










pub const BRIDGE_SEMANTICS_JS: &str = r#"function __semantics(tokens){function isSensitive(el){var ac=(el.getAttribute('autocomplete')||'').trim().toLowerCase().split(/\s+/);if(ac.some(function(t){return tokens.indexOf(t)>=0;}))return true;return el.tagName==='INPUT'&&(el.getAttribute('type')||'text').trim().toLowerCase()==='password';}function textOf(el){return ((el.innerText||el.textContent||'').replace(/\s+/g,' ').trim());}function roleOf(el){var ex=el.getAttribute('role');if(ex)return ex;var tag=el.tagName.toLowerCase();if(tag==='a')return 'link';if(tag==='button')return 'button';if(tag==='select')return 'combobox';if(tag==='textarea')return 'textbox';if(/^h[1-6]$/.test(tag))return 'heading';if(tag==='input'){var ty=(el.getAttribute('type')||'text').toLowerCase();if(ty==='checkbox'||ty==='radio')return ty;if(ty==='button'||ty==='submit'||ty==='reset')return 'button';if(ty==='range')return 'slider';if(ty==='search')return el.list?'combobox':'searchbox';if(ty==='number')return 'spinbutton';return 'textbox';}return el.isContentEditable?'textbox':'generic';}function nameOf(el){var lb=el.getAttribute('aria-labelledby');if(lb){var lab=lb.split(/\s+/).map(function(id){var n=document.getElementById(id);return n?n.textContent||'':'';}).join(' ').replace(/\s+/g,' ').trim();if(lab)return lab;}var direct=el.getAttribute('aria-label')||el.getAttribute('alt')||el.getAttribute('title');if(direct)return direct.trim();var labels=el.labels;if(labels&&labels.length){var lt=[].slice.call(labels).map(textOf).join(' ').trim();if(lt)return lt;}return (el.getAttribute('placeholder')||(isSensitive(el)?'':textOf(el))).trim();}return {isSensitive:isSensitive,textOf:textOf,roleOf:roleOf,nameOf:nameOf};}"#;

pub const BRIDGE_SENSITIVE_TOKENS_JSON: &str = r#"["current-password","new-password","one-time-code","cc-number","cc-csc"]"#;

pub const BRIDGE_COLLECT_TEXT_JS: &str = r#"function __collectText(scope){
var root=scope.selector?document.querySelector(scope.selector):document.body;
if(!root||!root.isConnected)throw new Error((scope.kind==='element'?'STALE_ELEMENT':'PAGE_NOT_READY')+': text scope is no longer available.');
var tokens=["current-password","new-password","one-time-code","cc-number","cc-csc"];
var groups=[];var scanned=0;var characters=0;var scanTruncated=false;
function parentOf(node){return node.assignedSlot||node.parentElement||((node.getRootNode()||{}).host||null);}
function ownerOf(node){var fallback=null;for(var parent=parentOf(node);parent;parent=parentOf(parent)){var tag=parent.tagName.toLowerCase();if(tag==='tr')return {element:parent,kind:'table-row'};if(tag==='li')return {element:parent,kind:'list-item'};if(/^h[1-6]$/.test(tag))return {element:parent,kind:'heading'};if(!fallback&&/^(p|pre|blockquote|div|section|article)$/.test(tag))fallback=parent;if(parent===root)break;}return {element:fallback||root,kind:'paragraph'};}
var stack=[root];
while(stack.length){
if(++scanned>10000||characters>=256000){scanTruncated=true;break;}
var node=stack.pop();
if(node.nodeType===1){
var element=node;
if(/^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|INPUT|TEXTAREA|SELECT)$/.test(element.tagName))continue;
var autocomplete=(element.getAttribute('autocomplete')||'').toLowerCase().split(/\s+/);
if(autocomplete.some(function(t){return tokens.indexOf(t)>=0;}))continue;
var style=getComputedStyle(element);
if(style.display==='none'||style.visibility==='hidden'||style.visibility==='collapse'||Number(style.opacity)===0)continue;
var children=element.tagName==='SLOT'?(element.assignedNodes({flatten:true})):(element.shadowRoot?element.shadowRoot.childNodes:element.childNodes);
for(var i=children.length-1;i>=0;i--)stack.push(children[i]);
}else if(node.nodeType===3&&node.nodeValue){
var parent=parentOf(node);if(!parent)continue;
var range=document.createRange();range.selectNodeContents(node);
if(range.getClientRects().length===0)continue;
var rect=range.getBoundingClientRect();
if(scope.kind==='viewport'){if(rect.bottom<=0||rect.right<=0||rect.top>=innerHeight||rect.left>=innerWidth)continue;}
var owner=ownerOf(node);
var group=groups[groups.length-1];
if(!group||group.element!==owner.element){group={element:owner.element,kind:owner.kind,pieces:[],lastRect:null};groups.push(group);}
var remaining=256000-characters;
var value=node.nodeValue.slice(0,remaining);
var previous=group.lastRect;
if(previous&&(rect.top>=previous.bottom-0.5||rect.left>previous.right+1))group.pieces.push(' ');
group.pieces.push(value);group.lastRect=rect;characters+=value.length;
if(value.length<node.nodeValue.length){scanTruncated=true;break;}
}}
var blocks=[];var index=0;
for(var gi=0;gi<groups.length;gi++){
var g=groups[gi];var text=g.pieces.join('').replace(/\s+/g,' ').trim();if(!text)continue;
var id='b'+(++index);var offset=0;var part=0;
while(offset<text.length){
if(blocks.length>=2000){scanTruncated=true;break;}
var end=Math.min(offset+512,text.length);
if(end<text.length&&/[\uD800-\uDBFF]/.test(text[end-1]))end--;
blocks.push({id:id,kind:g.kind,text:text.slice(offset,end),part:++part,continued:end<text.length});
offset=end;
}
if(blocks.length>=2000){scanTruncated=scanTruncated||index<groups.length||offset<text.length;break;}
}
return {blocks:blocks,scanTruncated:scanTruncated};
}"#;


// ---------------------------------------------------------------------------
// `browser-control.ts`: the control surface, ownership takeover, input gates,
// activity publishing and pointer feedback.
// ---------------------------------------------------------------------------

use std::rc::Rc;
use std::sync::Arc;

use crate::apps::desktop::src::main::app::protocol::renderer_dev_base;
use crate::apps::desktop::src::main::browser::activity::{BrowserActivity, BrowserControlActivityKind};
use crate::apps::desktop::src::main::browser::browser_control_ownership::{
    browser_control_ownership, BrowserControlError, BrowserControlErrorCode, BrowserControlOwnershipState,
};
use crate::apps::desktop::src::main::window::window_corners::{
    window_border_width, window_corner_radius, window_edge_geometry, WindowCornerState,
};
use crate::apps::desktop::src::shared::browser_control::{
    browser_control_ownership_to_value, browser_control_pointer_to_value,
    browser_control_surface_to_value, is_browser_control_config, is_browser_control_takeover,
    parse_browser_control_download_action, BrowserControlPointer, BrowserControlPresentation,
    BrowserControlSurface,
};
use crate::apps::desktop::src::shared::browser_run::{
    as_browser_controller, browser_controller_label, same_browser_subagent_run, BrowserSubagentRun,
};
use url::Url;

pub const BROWSER_CONTROL_RENDERER_URL: &str = "app://renderer/browser-control.html";
pub const BROWSER_CONTROL_PRELOAD_FILE: &str = "browser-control-preload.cjs";

const TARGET_WAIT_MS: f64 = 250.0;
const FOCUS_SCRIPT: &str = r#"(() => {
        let element = document.activeElement;
        while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
        if (!element || element === document.body || element === document.documentElement) return null;
        const rect = element.getBoundingClientRect(), viewport = visualViewport;
        if (rect.width <= 0 || rect.height <= 0) return null;
        return { x: (rect.x + rect.width / 2 - (viewport?.offsetLeft || 0)) * (viewport?.scale || 1), y: (rect.y + rect.height / 2 - (viewport?.offsetTop || 0)) * (viewport?.scale || 1) };
      })()"#;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlConfigData {
    pub controls: Vec<BrowserControlPresentation>,
    pub labels: Value,
    pub color_scheme: String,
    pub reduced_motion: bool,
}

fn parse_control_presentation(value: &Value) -> Option<BrowserControlPresentation> {
    let object = value.as_object()?;
    let browser_id = object.get("browserId")?.as_str()?.to_string();
    let session_id = object.get("sessionId")?.as_str()?.to_string();
    let turn_id = match object.get("turnId") {
        Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        _ => return None,
    };
    let status = object.get("status")?.as_str()?.to_string();
    let controller = match object.get("controller") {
        None => None,
        Some(value) => Some(as_browser_controller(value)?),
    };
    Some(BrowserControlPresentation { browser_id, session_id, turn_id, status, controller })
}

/// Parse a validated `BrowserControlConfig` JSON value.
pub fn parse_browser_control_config(value: &Value) -> Option<BrowserControlConfigData> {
    if !is_browser_control_config(value) {
        return None;
    }
    let object = value.as_object()?;
    let controls = object
        .get("controls")?
        .as_array()?
        .iter()
        .map(parse_control_presentation)
        .collect::<Option<Vec<_>>>()?;
    Some(BrowserControlConfigData {
        controls,
        labels: object.get("labels")?.clone(),
        color_scheme: object.get("colorScheme")?.as_str()?.to_string(),
        reduced_motion: object.get("reducedMotion")?.as_bool()?,
    })
}

fn control_overlay_url(is_packaged: bool, dev_url: Option<&str>) -> String {
    let dev_base = if is_packaged { None } else { renderer_dev_base(dev_url) };
    match dev_base {
        None => BROWSER_CONTROL_RENDERER_URL.to_string(),
        Some(base) => match Url::parse(&base).and_then(|base| base.join("browser-control.html")) {
            Ok(url) => url.to_string(),
            Err(_) => BROWSER_CONTROL_RENDERER_URL.to_string(),
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlPageGeometry {
    pub visible: bool,
    pub bounds: BrowserBounds,
    pub feedback_scale: f64,
    pub focus_scale: f64,
}

pub type BrowserControlGeometryFn = Rc<dyn Fn() -> BrowserControlPageGeometry>;

pub struct BrowserControlPage {
    pub browser_id: String,
    pub contents: u64,
    pub geometry: BrowserControlGeometryFn,
    pub pointer: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlInputScope {
    pub run: Option<BrowserSubagentRun>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserActivityRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserActivityTarget {
    pub label: Option<String>,
    pub rect: Option<BrowserActivityRect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserActivityHandle {
    pub id: u64,
}

#[derive(Clone, Debug)]
struct ActiveBrowserActivity {
    id: u64,
    activity: BrowserControlActivityKind,
    scan: bool,
    target: Option<String>,
    rect: Option<BrowserActivityRect>,
    pending_present: bool,
    pending_resolved: bool,
    ending: bool,
    ended: bool,
}

type BrowserDownloadActionFn = Rc<dyn Fn(&str, &str, Option<&str>)>;

/// The Electron and host effects `browser-control.ts` performs.
pub trait BrowserControlHost {
    fn now_ms(&self) -> f64;
    fn host_alive(&self) -> bool;
    fn host_focused(&self) -> bool;
    fn host_fullscreen(&self) -> bool;
    fn host_maximized(&self) -> bool;
    fn host_content_size(&self) -> (f64, f64);
    fn host_send(&mut self, channel: &str, payload: Value);
    fn host_focus_contents(&mut self);
    fn host_child_index_of_contents(&self, contents: u64) -> isize;
    fn host_add_child_view(&mut self, view: u64, index: Option<usize>);
    fn host_remove_child_view(&mut self, view: u64);
    fn contents_focused(&self, contents: u64) -> bool;
    fn ensure_overlay(&mut self, preload: &str, url: &str) -> Option<u64>;
    fn overlay_view(&self) -> Option<u64>;
    fn overlay_contents(&self) -> Option<u64>;
    fn overlay_alive(&self) -> bool;
    fn overlay_set_bounds(&mut self, bounds: BrowserBounds);
    fn overlay_set_visible(&mut self, visible: bool);
    fn overlay_focus(&mut self);
    fn overlay_focused(&self) -> bool;
    fn overlay_send(&mut self, channel: &str, payload: Value);
    fn destroy_overlay(&mut self);
    fn is_browser_input_active(&mut self, contents: u64) -> bool;
    fn focus_point(&mut self, contents: u64, script: &str) -> Option<(f64, f64)>;
    fn sleep_ms(&mut self, ms: f64);
    fn try_send_desktop_event(&mut self, name: &str, props: Value);
    fn dialog_history(&self, browser_id: &str) -> Vec<BrowserDialogRecord>;
    fn dialog_record(&self, browser_id: &str, record_id: &str) -> Option<BrowserDialogRecord>;
    fn platform(&self) -> String;
    fn os_release(&self) -> String;
    fn control_preload_path(&self) -> String;
    fn is_packaged(&self) -> bool;
    fn renderer_dev_url(&self) -> Option<String>;
}

#[derive(Default)]
pub struct DesktopBrowserControlHost {
    pub alive: bool,
    pub focused: bool,
    pub fullscreen: bool,
    pub maximized: bool,
    pub size: (f64, f64),
    pub overlay_visible: bool,
    pub overlay_focused: bool,
    pub overlay_bounds: Option<BrowserBounds>,
    pub host_messages: Vec<(String, Value)>,
    pub overlay_messages: Vec<(String, Value)>,
}

impl BrowserControlHost for DesktopBrowserControlHost {
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    fn host_alive(&self) -> bool { self.alive }
    fn host_focused(&self) -> bool { self.focused }
    fn host_fullscreen(&self) -> bool { self.fullscreen }
    fn host_maximized(&self) -> bool { self.maximized }
    fn host_content_size(&self) -> (f64, f64) { self.size }
    fn host_send(&mut self, channel: &str, payload: Value) {
        self.host_messages.push((channel.to_string(), payload));
    }
    fn host_focus_contents(&mut self) { self.focused = true; }
    fn host_child_index_of_contents(&self, _contents: u64) -> isize { -1 }
    fn host_add_child_view(&mut self, _view: u64, _index: Option<usize>) {}
    fn host_remove_child_view(&mut self, _view: u64) {}
    fn contents_focused(&self, _contents: u64) -> bool { false }
    fn ensure_overlay(&mut self, _preload: &str, _url: &str) -> Option<u64> { None }
    fn overlay_view(&self) -> Option<u64> { None }
    fn overlay_contents(&self) -> Option<u64> { None }
    fn overlay_alive(&self) -> bool { false }
    fn overlay_set_bounds(&mut self, bounds: BrowserBounds) { self.overlay_bounds = Some(bounds); }
    fn overlay_set_visible(&mut self, visible: bool) { self.overlay_visible = visible; }
    fn overlay_focus(&mut self) { self.overlay_focused = true; }
    fn overlay_focused(&self) -> bool { self.overlay_focused }
    fn overlay_send(&mut self, channel: &str, payload: Value) {
        self.overlay_messages.push((channel.to_string(), payload));
    }
    fn destroy_overlay(&mut self) {
        self.overlay_visible = false;
        self.overlay_focused = false;
    }
    fn is_browser_input_active(&mut self, _contents: u64) -> bool { false }
    fn focus_point(&mut self, _contents: u64, _script: &str) -> Option<(f64, f64)> { None }
    fn sleep_ms(&mut self, ms: f64) {
        if ms > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(ms / 1000.0));
        }
    }
    fn try_send_desktop_event(&mut self, name: &str, props: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(name, props);
    }
    fn dialog_history(&self, _browser_id: &str) -> Vec<BrowserDialogRecord> { Vec::new() }
    fn dialog_record(&self, _browser_id: &str, _record_id: &str) -> Option<BrowserDialogRecord> { None }
    fn platform(&self) -> String { std::env::consts::OS.to_string() }
    fn os_release(&self) -> String { String::new() }
    fn control_preload_path(&self) -> String { String::new() }
    fn is_packaged(&self) -> bool { !cfg!(debug_assertions) }
    fn renderer_dev_url(&self) -> Option<String> {
        std::env::var("KIMI_RENDERER_URL").ok().filter(|s| !s.is_empty())
    }
}

fn same_input_controller(a: Option<&BrowserSubagentRun>, b: Option<&BrowserSubagentRun>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same_browser_subagent_run(a, b),
        _ => false,
    }
}

fn clip_utf16_prefix(value: &str, max: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() <= max {
        value.to_string()
    } else {
        String::from_utf16_lossy(&units[..max])
    }
}

pub struct BrowserControl<H: BrowserControlHost> {
    pub host: H,
    pub ownership: Arc<BrowserControlOwnershipState>,
    pages: Vec<BrowserControlPage>,
    config: Option<BrowserControlConfigData>,
    window_attached: bool,
    ready: bool,
    current: Option<BrowserControlSurface>,
    revision: i64,
    ownership_snapshot: Option<String>,
    replay_activity: bool,
    activities: Vec<(String, Vec<ActiveBrowserActivity>)>,
    activity_sequence: u64,
    control_listeners: Vec<(u64, Rc<dyn Fn()>)>,
    user_action_listeners: Vec<(u64, Rc<dyn Fn(&str)>)>,
    agent_action_listeners: Vec<(u64, Rc<dyn Fn(&str)>)>,
    download_action: BrowserDownloadActionFn,
    next_listener_id: u64,
    user_input_attached: Vec<(u64, String)>,
    run_dialog: Vec<(u64, String, bool)>,
}

impl<H: BrowserControlHost> BrowserControl<H> {
    pub fn new(host: H) -> Self {
        Self::with_ownership(host, browser_control_ownership())
    }

    pub fn with_ownership(host: H, ownership: Arc<BrowserControlOwnershipState>) -> Self {
        Self {
            host,
            ownership,
            pages: Vec::new(),
            config: None,
            window_attached: false,
            ready: false,
            current: None,
            revision: 0,
            ownership_snapshot: None,
            replay_activity: false,
            activities: Vec::new(),
            activity_sequence: 0,
            control_listeners: Vec::new(),
            user_action_listeners: Vec::new(),
            agent_action_listeners: Vec::new(),
            download_action: Rc::new(|_, _, _| {}),
            next_listener_id: 1,
            user_input_attached: Vec::new(),
            run_dialog: Vec::new(),
        }
    }

    pub fn on_browser_control_download_action(
        &mut self,
        handler: impl Fn(&str, &str, Option<&str>) + 'static,
    ) {
        self.download_action = Rc::new(handler);
    }

    pub fn browser_control_session_key(&self, browser_id: &str) -> Option<String> {
        self.ownership.control_key(browser_id)
    }

    fn publish_dialog_history(&mut self) {
        let Some(current) = self.current.clone() else {
            return;
        };
        if !self.ready || !self.host.overlay_alive() {
            return;
        }
        let records: Vec<Value> = self
            .host
            .dialog_history(&current.browser_id)
            .iter()
            .map(browser_dialog_record_to_value)
            .collect();
        self.host.overlay_send(
            BROWSERCONTROLDIALOGS,
            json!({
                "browserId": current.browser_id,
                "revision": current.revision,
                "records": records,
            }),
        );
    }

    pub fn on_browser_dialog_history(&mut self, browser_id: &str) {
        if self
            .current
            .as_ref()
            .map(|current| current.browser_id == browser_id)
            .unwrap_or(false)
        {
            self.publish_dialog_history();
        }
    }

    pub fn handle_browser_control_download(&mut self, sender: u64, payload: &Value) {
        if self.host.overlay_contents() != Some(sender) || self.current.is_none() {
            return;
        }
        let Some(action) = parse_browser_control_download_action(payload) else {
            return;
        };
        let current = self.current.clone().unwrap();
        if action.browser_id != current.browser_id || action.revision != current.revision {
            return;
        }
        self.perform_browser_control_download_action(
            &action.browser_id,
            &action.record_id,
            &action.action,
        );
    }

    pub fn perform_browser_control_download_action(
        &mut self,
        browser_id: &str,
        record_id: &str,
        action: &str,
    ) -> bool {
        let Some(record) = self.host.dialog_record(browser_id, record_id) else {
            return false;
        };
        let Some(download_id) = record.download_id else {
            return false;
        };
        if record.outcome != "saved" {
            return false;
        }
        let path = record.files.as_ref().and_then(|files| files.first().map(String::as_str));
        (self.download_action)(action, &download_id, path);
        true
    }

    pub fn observe_browser_controls(&mut self, listener: impl Fn() + 'static) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.control_listeners.push((id, Rc::new(listener)));
        id
    }

    pub fn remove_browser_control_listener(&mut self, id: u64) -> bool {
        let before = self.control_listeners.len();
        self.control_listeners.retain(|(listener_id, _)| *listener_id != id);
        self.control_listeners.len() != before
    }

    pub fn on_browser_user_action(&mut self, listener: impl Fn(&str) + 'static) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.user_action_listeners.push((id, Rc::new(listener)));
        id
    }

    pub fn remove_browser_user_action_listener(&mut self, id: u64) -> bool {
        let before = self.user_action_listeners.len();
        self.user_action_listeners.retain(|(listener_id, _)| *listener_id != id);
        self.user_action_listeners.len() != before
    }

    pub fn on_browser_agent_action(&mut self, listener: impl Fn(&str) + 'static) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.agent_action_listeners.push((id, Rc::new(listener)));
        id
    }

    pub fn remove_browser_agent_action_listener(&mut self, id: u64) -> bool {
        let before = self.agent_action_listeners.len();
        self.agent_action_listeners.retain(|(listener_id, _)| *listener_id != id);
        self.agent_action_listeners.len() != before
    }

    pub fn notify_browser_agent_action(&self, browser_id: &str) {
        let listeners: Vec<Rc<dyn Fn(&str)>> = self
            .agent_action_listeners
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener(browser_id);
        }
    }

    fn notify_user_action(&self, browser_id: &str) {
        let listeners: Vec<Rc<dyn Fn(&str)>> = self
            .user_action_listeners
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener(browser_id);
        }
    }

    fn notify_controls(&self) {
        let listeners: Vec<Rc<dyn Fn()>> = self
            .control_listeners
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener();
        }
    }

    pub fn is_browser_agent_controlled(&self, browser_id: &str) -> bool {
        let Some(config) = &self.config else {
            return false;
        };
        config
            .controls
            .iter()
            .find(|candidate| candidate.browser_id == browser_id && candidate.status == "running")
            .map(|control| {
                !self
                    .ownership
                    .is_blocked(Some(&control.session_id), control.controller.as_ref().map(|c| &c.run))
            })
            .unwrap_or(false)
    }

    fn control_for(&self, browser_id: &str) -> Option<&BrowserControlPresentation> {
        self.config.as_ref().and_then(|config| {
            config
                .controls
                .iter()
                .find(|control| control.browser_id == browser_id && control.status != "idle")
        })
    }

    fn publish_ownership(&mut self) {
        if !self.window_attached || !self.host.host_alive() {
            return;
        }
        let snapshot = self.ownership.snapshot();
        let value = browser_control_ownership_to_value(&snapshot);
        let key = serde_json::to_string(&value).unwrap_or_default();
        if self.ownership_snapshot.as_deref() == Some(key.as_str()) {
            return;
        }
        self.ownership_snapshot = Some(key);
        self.host.host_send(BROWSERCONTROLOWNERSHIP, value);
    }

    fn take_over_controls(&mut self, controls: Vec<BrowserControlPresentation>, trigger: &str) {
        let mut changed = false;
        for control in controls {
            if control.status == "idle" || !self.ownership.take_over(&control.browser_id) {
                continue;
            }
            changed = true;
            let session_id = self.ownership.session_for(&control.browser_id);
            let mut props = serde_json::Map::new();
            props.insert(
                "action".into(),
                json!(if trigger == "overlay_failure" { "auto_takeover" } else { "user_takeover" }),
            );
            props.insert("trigger".into(), json!(trigger));
            if let Some(session_id) = session_id {
                props.insert("session_id".into(), json!(session_id));
            }
            self.host
                .try_send_desktop_event("browser_control_changed", Value::Object(props));
        }
        if changed {
            self.refresh_browser_control_surface();
            self.publish_ownership();
            self.notify_controls();
        }
    }

    pub fn take_over_browser(&mut self, browser_id: &str) {
        self.take_over_browser_with_trigger(browser_id, "ipc");
    }

    pub fn take_over_browser_with_trigger(&mut self, browser_id: &str, trigger: &str) {
        self.notify_user_action(browser_id);
        let controls: Vec<BrowserControlPresentation> = self
            .config
            .as_ref()
            .map(|config| {
                config
                    .controls
                    .iter()
                    .filter(|control| control.browser_id == browser_id)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.take_over_controls(controls, trigger);
    }

    pub fn take_over_closed_browser(&mut self, browser_id: &str) {
        if !self.ownership.is_agent_closing(browser_id) {
            self.take_over_browser(browser_id);
        }
    }

    pub fn take_over_all_browsers(&mut self) {
        let controls = self
            .config
            .as_ref()
            .map(|config| config.controls.clone())
            .unwrap_or_default();
        self.take_over_controls(controls, "ipc");
    }

    pub fn revoke_browser_subagent_run(
        &mut self,
        session_id: &str,
        run: &BrowserSubagentRun,
        trigger: Option<&str>,
    ) {
        if !self.ownership.revoke(session_id, Some(run)) {
            return;
        }
        if let Some(trigger) = trigger {
            self.host.try_send_desktop_event(
                "browser_control_changed",
                json!({
                    "action": "subagent_revoked",
                    "trigger": trigger,
                    "session_id": session_id,
                }),
            );
        }
        self.refresh_browser_control_surface();
        self.publish_ownership();
        self.notify_controls();
    }

    pub fn restore_browser_subagent_runs(&mut self) {
        if !self.ownership.restore_revoked_runs() {
            return;
        }
        self.host.try_send_desktop_event(
            "browser_control_changed",
            json!({ "action": "subagent_restored", "trigger": "ipc" }),
        );
        self.refresh_browser_control_surface();
        self.publish_ownership();
        self.notify_controls();
    }

    pub fn observe_browser_main_turn(&mut self, session_id: &str, turn_id: u64) {
        self.ownership
            .observe_turn(session_id, Some(&turn_id.to_string()));
        self.publish_ownership();
    }

    pub fn assert_browser_input_allowed(
        &mut self,
        contents: u64,
        scope: Option<&BrowserControlInputScope>,
    ) -> Result<(), BrowserControlError> {
        let Some(page) = self.pages.iter().find(|page| page.contents == contents) else {
            return Ok(());
        };
        let browser_id = page.browser_id.clone();
        let session_id = self.ownership.session_for(&browser_id);
        let control = self.control_for(&browser_id).cloned();
        let run = control
            .as_ref()
            .and_then(|control| control.controller.as_ref())
            .map(|controller| controller.run.clone());
        let allowed_run: Option<BrowserSubagentRun> = match scope {
            None => run.clone(),
            Some(scope) => scope.run.clone(),
        };
        self.ownership.assert_allowed(
            session_id.as_deref(),
            scope.map(|scope| scope.revision),
            allowed_run.as_ref(),
            false,
        )?;
        let running = control.as_ref().map(|control| control.status == "running").unwrap_or(false);
        if !running {
            return Err(BrowserControlError::new(
                BrowserControlErrorCode::PageNotReady,
                "Browser control is no longer running. Wait for the current interaction to finish before controlling the browser.",
            ));
        }
        if let Some(scope) = scope {
            if !same_input_controller(run.as_ref(), scope.run.as_ref()) {
                return Err(BrowserControlError::new(
                    BrowserControlErrorCode::TabNotActive,
                    "Browser control changed; request a new operation under the current control.",
                ));
            }
        }
        Ok(())
    }

    pub fn browser_input_scope(&self, contents: u64) -> Option<BrowserControlInputScope> {
        let page = self.pages.iter().find(|page| page.contents == contents)?;
        let run = self
            .control_for(&page.browser_id)
            .and_then(|control| control.controller.as_ref())
            .map(|controller| controller.run.clone());
        let session_id = self.ownership.session_for(&page.browser_id);
        let revision = self.ownership.revision(session_id.as_deref(), run.as_ref());
        Some(BrowserControlInputScope { run, revision })
    }

    pub fn is_browser_input_scope_current(
        &self,
        contents: u64,
        scope: Option<&BrowserControlInputScope>,
    ) -> bool {
        let current = self.browser_input_scope(contents);
        match (current, scope) {
            (None, None) => true,
            (Some(current), Some(scope)) => {
                current.revision == scope.revision
                    && same_input_controller(current.run.as_ref(), scope.run.as_ref())
            }
            _ => false,
        }
    }

    fn ensure_overlay(&mut self) -> Option<u64> {
        if !self.window_attached || !self.host.host_alive() {
            return None;
        }
        if self.host.overlay_alive() {
            return self.host.overlay_view();
        }
        let preload = self.host.control_preload_path();
        let url = control_overlay_url(self.host.is_packaged(), self.host.renderer_dev_url().as_deref());
        let view = self.host.ensure_overlay(&preload, &url)?;
        self.ready = false;
        Some(view)
    }

    /// `ensureOverlay`'s `render-process-gone` / `loadURL` failure path.
    pub fn on_overlay_failed(&mut self, view: u64) {
        if self.host.overlay_view() != Some(view) {
            return;
        }
        if let Some(current) = self.current.clone() {
            self.take_over_browser_with_trigger(&current.browser_id, "overlay_failure");
        }
        self.destroy_overlay();
    }

    fn destroy_overlay(&mut self) {
        self.host.destroy_overlay();
        self.current = None;
        self.ready = false;
    }

    /// `attachBrowserControlWindow(win)`.
    pub fn attach_browser_control_window(&mut self) {
        if self.window_attached {
            return;
        }
        self.destroy_overlay();
        self.window_attached = true;
        self.ownership_snapshot = None;
        let _ = self.host.platform();
    }

    /// The window `focus` event body.
    pub fn on_control_window_focus(&mut self) {
        if !self.window_attached {
            return;
        }
        let Some(current) = self.current.clone() else {
            return;
        };
        let Some(page) = self.pages.iter().find(|page| page.browser_id == current.browser_id) else {
            return;
        };
        if self.host.contents_focused(page.contents) && self.ready {
            self.host.overlay_focus();
        }
    }

    /// The maximize/unmaximize/enter-full-screen/leave-full-screen listeners.
    pub fn on_control_window_geometry_changed(&mut self) {
        if self.window_attached {
            self.refresh_browser_control_surface();
        }
    }

    /// The window `resize` listener.
    pub fn on_control_window_resized(&mut self) {
        if self.window_attached
            && self.window_attached
            && self.current.is_some()
            && self.ready
            && self.host.overlay_alive()
        {
            self.host.overlay_send(BROWSERCONTROLRESIZING, Value::Null);
        }
    }

    /// The window `closed` listener.
    pub fn on_control_window_closed(&mut self) {
        if !self.window_attached {
            return;
        }
        self.destroy_overlay();
        self.window_attached = false;
        self.config = None;
        self.ownership.reset();
        self.notify_controls();
    }

    pub fn set_browser_controls(&mut self, next: Option<&Value>) {
        self.config = next.and_then(parse_browser_control_config);
        let now = self.host.now_ms();
        let controls: Vec<BrowserControlPresentation> = self
            .config
            .as_ref()
            .map(|config| config.controls.clone())
            .unwrap_or_default();
        self.ownership.sync(&controls, now);
        if self.config.is_some() {
            self.publish_ownership();
        } else {
            self.ownership_snapshot = None;
        }
        self.refresh_browser_control_surface();
        self.notify_controls();
    }

    pub fn refresh_browser_control_surface(&mut self) {
        let page_ix = self.pages.iter().position(|page| {
            let geometry = (page.geometry)();
            let Some(control) = self.control_for(&page.browser_id) else {
                return false;
            };
            if !geometry.visible || control.status != "running" {
                return false;
            }
            let session_id = self.ownership.session_for(&page.browser_id);
            !self
                .ownership
                .is_blocked(session_id.as_deref(), control.controller.as_ref().map(|c| &c.run))
        });
        let Some(page_ix) = page_ix else {
            self.current = None;
            if self.host.overlay_alive() {
                self.host.overlay_send(BROWSERCONTROLSURFACE, Value::Null);
                let was_focused = self.host.overlay_focused();
                self.host.overlay_set_visible(false);
                if was_focused && self.window_attached && self.host.host_focused() {
                    self.host.host_focus_contents();
                }
            }
            return;
        };
        if self.config.is_none() {
            self.current = None;
            return;
        }
        let Some(view) = self.ensure_overlay() else {
            return;
        };
        if !self.window_attached || !self.host.host_alive() {
            return;
        }
        let config = self.config.clone().unwrap();
        let browser_id = self.pages[page_ix].browser_id.clone();
        let contents = self.pages[page_ix].contents;
        let geometry = (self.pages[page_ix].geometry)();
        let Some(control) = config
            .controls
            .iter()
            .find(|control| control.browser_id == browser_id && control.status != "idle")
            .cloned()
        else {
            self.current = None;
            return;
        };
        let run = control.controller.as_ref().map(|controller| controller.run.clone());
        let controller = control.controller.as_ref().map(browser_controller_label);
        let started_at = self.ownership.started_at(&control.session_id, run.as_ref());
        let changed = self
            .current
            .as_ref()
            .map(|current| {
                current.browser_id != browser_id
                    || current.started_at != started_at
                    || current.controller != controller
            })
            .unwrap_or(true);
        if changed {
            self.revision += 1;
            self.pages[page_ix].pointer = None;
            let index = self.host.host_child_index_of_contents(contents);
            self.host
                .host_add_child_view(view, if index < 0 { None } else { Some(index as usize + 1) });
        }
        let bounds = geometry.bounds;
        let (width, height) = self.host.host_content_size();
        let platform = self.host.platform();
        let release = self.host.os_release();
        let state = WindowCornerState {
            full_screen: self.host.host_fullscreen(),
            maximized: self.host.host_maximized(),
        };
        let radius = window_corner_radius(&platform, &release, state);
        let border = window_border_width(&platform, state);
        let edge = window_edge_geometry(
            (
                bounds.x.round() as i32,
                bounds.y.round() as i32,
                bounds.width.round() as i32,
                bounds.height.round() as i32,
            ),
            (width.round() as i32, height.round() as i32),
            radius,
            border,
        );
        let surface = BrowserControlSurface {
            browser_id: browser_id.clone(),
            revision: self.revision,
            started_at,
            labels: config.labels.clone(),
            controller: controller.clone(),
            color_scheme: config.color_scheme.clone(),
            reduced_motion: config.reduced_motion,
            corners: [
                edge.corners[0] as f64,
                edge.corners[1] as f64,
                edge.corners[2] as f64,
                edge.corners[3] as f64,
            ],
            insets: [
                edge.insets[0] as f64,
                edge.insets[1] as f64,
                edge.insets[2] as f64,
                edge.insets[3] as f64,
            ],
        };
        self.current = Some(surface.clone());
        self.host.overlay_set_bounds(bounds);
        self.host.overlay_set_visible(true);
        if self.host.contents_focused(contents) && self.host.host_focused() {
            self.host.overlay_focus();
        }
        if !self.ready {
            return;
        }
        self.host
            .overlay_send(BROWSERCONTROLSURFACE, browser_control_surface_to_value(&surface));
        if changed || self.replay_activity {
            self.publish_dialog_history();
        }
        if (changed || self.replay_activity) && self.has_activities(&browser_id) {
            self.publish_browser_activity(&browser_id);
        }
        self.replay_activity = false;
    }

    pub fn mark_browser_control_ready(&mut self, sender: u64) {
        if self.host.overlay_contents() != Some(sender) {
            return;
        }
        self.ready = true;
        self.replay_activity = true;
        self.refresh_browser_control_surface();
    }

    pub fn handle_browser_control_takeover(&mut self, sender: u64, payload: &Value) {
        let Some(current) = self.current.clone() else {
            return;
        };
        if self.host.overlay_contents() != Some(sender) || !is_browser_control_takeover(payload) {
            return;
        }
        let Some(object) = payload.as_object() else {
            return;
        };
        let browser_id = object.get("browserId").and_then(Value::as_str);
        let revision = object.get("revision").and_then(Value::as_i64);
        if browser_id == Some(current.browser_id.as_str()) && revision == Some(current.revision) {
            self.take_over_browser_with_trigger(&current.browser_id, "control_ui");
        }
    }

    fn user_input_act(&mut self, browser_id: &str) {
        if self.is_browser_agent_controlled(browser_id) {
            self.take_over_browser_with_trigger(browser_id, "input");
        } else {
            self.notify_user_action(browser_id);
        }
    }

    pub fn attach_browser_user_input(&mut self, browser_id: &str, contents: u64) {
        if self
            .user_input_attached
            .iter()
            .any(|(registered, _)| *registered == contents)
        {
            return;
        }
        self.user_input_attached.push((contents, browser_id.to_string()));
        self.run_dialog.push((contents, browser_id.to_string(), false));
    }

    /// The `before-input-event` keyDown body of `attachBrowserUserInput`.
    pub fn browser_user_input_key_down(&mut self, contents: u64) {
        if !self.user_input_attached.iter().any(|(registered, _)| *registered == contents) {
            return;
        }
        if self.host.is_browser_input_active(contents) {
            return;
        }
        if let Some((_, browser_id)) = self
            .user_input_attached
            .iter()
            .find(|(registered, _)| *registered == contents)
            .map(|(registered, browser_id)| (*registered, browser_id.clone()))
        {
            self.user_input_act(&browser_id);
        }
    }

    /// The `before-mouse-event` body of `attachBrowserUserInput`.
    pub fn browser_user_input_mouse(&mut self, contents: u64, mouse_type: &str) {
        if mouse_type != "mouseDown" && mouse_type != "mouseWheel" {
            return;
        }
        self.browser_user_input_key_down(contents);
    }

    /// `-run-dialog` bookkeeping: after the native listeners ran.
    pub fn browser_user_input_run_dialog_shown(&mut self, contents: u64) {
        if let Some((_, _, shown)) = self
            .run_dialog
            .iter_mut()
            .find(|(registered, _, _)| *registered == contents)
        {
            *shown = true;
        }
    }

    /// `-run-dialog` bookkeeping: the settle callback ran.
    pub fn browser_user_input_run_dialog_settled(&mut self, contents: u64) {
        let Some((_, browser_id, shown)) = self
            .run_dialog
            .iter()
            .find(|(registered, _, _)| *registered == contents)
            .cloned()
        else {
            return;
        };
        if shown {
            self.user_input_act(&browser_id);
        }
    }

    pub fn attach_browser_control_page(
        &mut self,
        browser_id: &str,
        contents: u64,
        geometry: BrowserControlGeometryFn,
    ) {
        let page = BrowserControlPage {
            browser_id: browser_id.to_string(),
            contents,
            geometry,
            pointer: None,
        };
        if let Some(existing) = self.pages.iter_mut().find(|page| page.browser_id == browser_id) {
            *existing = page;
        } else {
            self.pages.push(page);
        }
    }

    fn page_index_for_contents(&self, contents: u64) -> Option<usize> {
        self.pages.iter().position(|page| page.contents == contents)
    }

    /// The page contents `dom-ready` listener.
    pub fn control_page_dom_ready(&mut self, contents: u64) {
        let Some(ix) = self.page_index_for_contents(contents) else {
            return;
        };
        self.pages[ix].pointer = None;
        let browser_id = self.pages[ix].browser_id.clone();
        if let Some(current) = self.current.clone() {
            if current.browser_id == browser_id && self.host.overlay_alive() {
                self.host.overlay_send(
                    BROWSERCONTROLPOINTER,
                    json!({ "browserId": browser_id, "revision": current.revision, "kind": "reset" }),
                );
            }
        }
        self.refresh_browser_control_surface();
    }

    /// The page contents `before-input-event` body for `keyDown`.
    pub fn control_page_key_down(&mut self, contents: u64, prevent_default: &mut bool) {
        let Some(ix) = self.page_index_for_contents(contents) else {
            return;
        };
        let browser_id = self.pages[ix].browser_id.clone();
        let status = self.control_for(&browser_id).map(|control| control.status.clone());
        let input_active = self.host.is_browser_input_active(contents);
        if !self.is_browser_agent_controlled(&browser_id) && !input_active {
            self.notify_user_action(&browser_id);
        }
        if matches!(status.as_deref(), Some("paused" | "unknown")) && !input_active {
            self.take_over_browser_with_trigger(&browser_id, "input");
        }
        let session_id = self.ownership.session_for(&browser_id);
        if status.as_deref() == Some("running")
            && !self.ownership.is_blocked(session_id.as_deref(), None)
            && !input_active
        {
            *prevent_default = true;
            if let Some(current) = self.current.clone() {
                if current.browser_id == browser_id && self.host.overlay_alive() {
                    self.host.overlay_send(
                        BROWSERCONTROLPOINTER,
                        json!({ "browserId": browser_id, "revision": current.revision, "kind": "blocked" }),
                    );
                }
            }
        }
    }

    /// The page contents `before-mouse-event` body.
    pub fn control_page_mouse(&mut self, contents: u64, mouse_type: &str) {
        let Some(ix) = self.page_index_for_contents(contents) else {
            return;
        };
        let browser_id = self.pages[ix].browser_id.clone();
        let status = self.control_for(&browser_id).map(|control| control.status.clone());
        let input_active = self.host.is_browser_input_active(contents);
        if (mouse_type == "mouseDown" || mouse_type == "mouseWheel")
            && !self.is_browser_agent_controlled(&browser_id)
            && !input_active
        {
            self.notify_user_action(&browser_id);
        }
        if (mouse_type == "mouseDown" || mouse_type == "mouseWheel")
            && matches!(status.as_deref(), Some("paused" | "unknown"))
            && !input_active
        {
            self.take_over_browser_with_trigger(&browser_id, "input");
        }
    }

    /// The page contents `destroyed` listener.
    pub fn control_page_destroyed(&mut self, contents: u64) {
        if let Some(ix) = self.page_index_for_contents(contents) {
            self.pages.remove(ix);
        }
        self.refresh_browser_control_surface();
    }

    fn has_activities(&self, browser_id: &str) -> bool {
        self.activities
            .iter()
            .find(|(id, _)| id == browser_id)
            .map(|(_, list)| !list.is_empty())
            .unwrap_or(false)
    }

    fn publish_browser_activity(&mut self, browser_id: &str) {
        let Some(current) = self.current.clone() else {
            return;
        };
        if current.browser_id != browser_id || !self.ready || !self.host.overlay_alive() {
            return;
        }
        let session_id = self.ownership.session_for(browser_id);
        if self.ownership.is_blocked(session_id.as_deref(), None) {
            return;
        }
        let top = self
            .activities
            .iter()
            .find(|(id, _)| id == browser_id)
            .and_then(|(_, list)| list.last().cloned());
        let scale = self
            .pages
            .iter()
            .find(|page| page.browser_id == browser_id)
            .map(|page| (page.geometry)().focus_scale)
            .unwrap_or(1.0);
        let payload = match top {
            None => json!({
                "browserId": browser_id,
                "revision": current.revision,
                "activity": Value::Null,
            }),
            Some(top) => {
                let mut object = serde_json::Map::new();
                object.insert("browserId".into(), json!(browser_id));
                object.insert("revision".into(), json!(current.revision));
                object.insert("id".into(), json!(top.id));
                object.insert("activity".into(), json!(top.activity.as_str()));
                object.insert("scan".into(), json!(top.scan));
                if let Some(target) = &top.target {
                    object.insert("target".into(), json!(target));
                }
                if let Some(rect) = &top.rect {
                    object.insert(
                        "rect".into(),
                        json!({
                            "x": rect.x * scale,
                            "y": rect.y * scale,
                            "width": rect.width * scale,
                            "height": rect.height * scale,
                        }),
                    );
                }
                Value::Object(object)
            }
        };
        self.host.overlay_send(BROWSERCONTROLACTIVITY, payload);
    }

    pub fn begin_browser_activity(&mut self, browser_id: &str, next: BrowserActivity) -> BrowserActivityHandle {
        self.activity_sequence += 1;
        let entry = ActiveBrowserActivity {
            id: self.activity_sequence,
            activity: next.activity,
            scan: next.scan,
            target: None,
            rect: None,
            pending_present: false,
            pending_resolved: false,
            ending: false,
            ended: false,
        };
        let handle = BrowserActivityHandle { id: entry.id };
        if let Some((_, list)) = self
            .activities
            .iter_mut()
            .find(|(id, _)| id == browser_id)
        {
            list.push(entry);
        } else {
            self.activities.push((browser_id.to_string(), vec![entry]));
        }
        self.publish_browser_activity(browser_id);
        handle
    }

    fn activity_entry_mut(&mut self, browser_id: &str, id: u64) -> Option<&mut ActiveBrowserActivity> {
        self.activities
            .iter_mut()
            .find(|(browser, _)| browser == browser_id)
            .and_then(|(_, list)| list.iter_mut().find(|entry| entry.id == id))
    }

    fn activity_is_top(&self, browser_id: &str, id: u64) -> bool {
        self.activities
            .iter()
            .find(|(browser, _)| browser == browser_id)
            .and_then(|(_, list)| list.last())
            .map(|entry| entry.id == id)
            .unwrap_or(false)
    }

    /// `handle.target(pending)` starts a pending target lookup.
    pub fn browser_activity_target_requested(&mut self, browser_id: &str, id: u64) {
        if let Some(entry) = self.activity_entry_mut(browser_id, id) {
            entry.pending_present = true;
        }
    }

    /// The pending target lookup resolved (or timed out) with `target`.
    pub fn complete_browser_activity_target(
        &mut self,
        browser_id: &str,
        id: u64,
        target: Option<BrowserActivityTarget>,
    ) {
        let mut finish = false;
        {
            let Some(entry) = self.activity_entry_mut(browser_id, id) else {
                return;
            };
            if !entry.pending_present {
                return;
            }
            entry.pending_resolved = true;
            if let Some(target) = target {
                entry.target = target
                    .label
                    .as_deref()
                    .map(|label| clip_utf16_prefix(label, 80))
                    .filter(|label| !label.is_empty());
                entry.rect = target.rect;
            }
            if entry.ending {
                finish = true;
            }
        }
        if self.activity_is_top(browser_id, id) {
            self.publish_browser_activity(browser_id);
        }
        if finish {
            self.finish_browser_activity(browser_id, id);
        }
    }

    /// The 250 ms target wait elapsed.
    pub fn browser_activity_target_timeout(&mut self, browser_id: &str, id: u64) {
        if let Some(entry) = self.activity_entry_mut(browser_id, id) {
            if entry.ending {
                self.finish_browser_activity(browser_id, id);
            }
        }
    }

    /// `handle.end()`.
    pub fn end_browser_activity(&mut self, browser_id: &str, id: u64) {
        let Some(entry) = self.activity_entry_mut(browser_id, id) else {
            return;
        };
        if entry.ended {
            return;
        }
        entry.ended = true;
        if !entry.pending_present || entry.pending_resolved {
            self.finish_browser_activity(browser_id, id);
        } else {
            entry.ending = true;
        }
    }

    fn finish_browser_activity(&mut self, browser_id: &str, id: u64) {
        if let Some(ix) = self.activities.iter().position(|(browser, _)| browser == browser_id) {
            self.activities[ix].1.retain(|entry| entry.id != id);
            if self.activities[ix].1.is_empty() {
                self.activities.remove(ix);
            }
        }
        self.publish_browser_activity(browser_id);
    }

    pub fn show_browser_input_feedback(
        &mut self,
        contents: u64,
        method: &str,
        params: Option<&Value>,
        before: bool,
    ) {
        let Some(ix) = self.page_index_for_contents(contents) else {
            return;
        };
        let Some(current) = self.current.clone() else {
            return;
        };
        let browser_id = self.pages[ix].browser_id.clone();
        if current.browser_id != browser_id || !self.ready || !self.host.overlay_alive() {
            return;
        }
        let session_id = self.ownership.session_for(&browser_id);
        if self.ownership.is_blocked(session_id.as_deref(), None) {
            return;
        }
        let mouse = method == "Input.dispatchMouseEvent";
        let params_type = params.and_then(|value| value.get("type")).and_then(Value::as_str);
        let down = mouse && params_type == Some("mousePressed");
        if before && !down {
            return;
        }
        if !mouse && method != "Input.insertText" && method != "Input.dispatchKeyEvent" {
            return;
        }
        if method == "Input.dispatchKeyEvent" && params_type == Some("keyUp") {
            return;
        }
        let geometry = (self.pages[ix].geometry)();
        let x = params.and_then(|value| value.get("x")).and_then(Value::as_f64);
        let y = params.and_then(|value| value.get("y")).and_then(Value::as_f64);
        let mut point = match (x, y) {
            (Some(x), Some(y)) => Some((x * geometry.feedback_scale, y * geometry.feedback_scale)),
            _ => None,
        };
        let active_surface = current.clone();
        if !mouse {
            let focus = self.host.focus_point(contents, FOCUS_SCRIPT);
            let now_blocked = self
                .ownership
                .is_blocked(session_id.as_deref(), None);
            if self.current.as_ref() != Some(&active_surface) || now_blocked {
                return;
            }
            if let Some((fx, fy)) = focus {
                point = Some((fx * geometry.focus_scale, fy * geometry.focus_scale));
            }
        }
        let moved = match (point, self.pages[ix].pointer) {
            (Some((x, y)), Some((px, py))) => x != px || y != py,
            _ => false,
        };
        let kind = if before {
            "move"
        } else if down {
            "down"
        } else if params_type == Some("mouseReleased") {
            "up"
        } else if params_type == Some("mouseWheel") {
            "scroll"
        } else if method == "Input.insertText" {
            "type"
        } else if method == "Input.dispatchKeyEvent" {
            "key"
        } else {
            "move"
        };
        let drag = params
            .and_then(|value| value.get("buttons"))
            .and_then(Value::as_f64)
            == Some(1.0);
        let pointer = BrowserControlPointer {
            browser_id: browser_id.clone(),
            revision: current.revision,
            kind: kind.to_string(),
            x: point.map(|(x, _)| x),
            y: point.map(|(_, y)| y),
            drag: Some(drag),
        };
        if let Some(point) = point {
            self.pages[ix].pointer = Some(point);
        }
        self.host
            .overlay_send(BROWSERCONTROLPOINTER, browser_control_pointer_to_value(&pointer));
        let reduced_motion = self.config.as_ref().map(|config| config.reduced_motion).unwrap_or(false);
        if before && moved && !reduced_motion {
            self.host.sleep_ms(160.0);
        }
    }
}

#[cfg(test)]
mod control_tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::Arc;

    const PAGE_CONTENTS: u64 = 2;
    const OVERLAY_VIEW: u64 = 10;
    const OVERLAY_CONTENTS: u64 = 11;

    struct FakeHost {
        now: f64,
        platform: String,
        os_release: String,
        window_attached: bool,
        host_focused: bool,
        page_focused: bool,
        fullscreen: bool,
        maximized: bool,
        children: Vec<u64>,
        overlay_view: Option<u64>,
        overlay_contents: Option<u64>,
        overlay_alive: bool,
        overlay_visible: bool,
        overlay_bounds: Option<BrowserBounds>,
        overlay_focused: bool,
        overlay_sent: Vec<(String, Value)>,
        host_sent: Vec<(String, Value)>,
        events: Vec<(String, Value)>,
        overlay_focus_calls: u32,
        host_focus_calls: u32,
        added_child_calls: Vec<(u64, Option<usize>)>,
        sleeps: Vec<f64>,
        input_active: bool,
        focus_point: Option<(f64, f64)>,
        dialog_records: Vec<BrowserDialogRecord>,
        history_calls: Vec<String>,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                now: 1000.0,
                platform: "win32".to_string(),
                os_release: "10.0.22631".to_string(),
                window_attached: true,
                host_focused: false,
                page_focused: true,
                fullscreen: false,
                maximized: false,
                children: vec![1, PAGE_CONTENTS, 3],
                overlay_view: None,
                overlay_contents: None,
                overlay_alive: false,
                overlay_visible: false,
                overlay_bounds: None,
                overlay_focused: false,
                overlay_sent: Vec::new(),
                host_sent: Vec::new(),
                events: Vec::new(),
                overlay_focus_calls: 0,
                host_focus_calls: 0,
                added_child_calls: Vec::new(),
                sleeps: Vec::new(),
                input_active: false,
                focus_point: None,
                dialog_records: Vec::new(),
                history_calls: Vec::new(),
            }
        }

        fn last_surface(&self) -> Value {
            self.overlay_sent
                .iter()
                .rev()
                .find(|(channel, _)| channel == BROWSERCONTROLSURFACE)
                .map(|(_, payload)| payload.clone())
                .unwrap_or(Value::Null)
        }
    }

    impl BrowserControlHost for FakeHost {
        fn now_ms(&self) -> f64 {
            self.now
        }
        fn host_alive(&self) -> bool {
            self.window_attached
        }
        fn host_focused(&self) -> bool {
            self.host_focused
        }
        fn host_fullscreen(&self) -> bool {
            self.fullscreen
        }
        fn host_maximized(&self) -> bool {
            self.maximized
        }
        fn host_content_size(&self) -> (f64, f64) {
            (900.0, 600.0)
        }
        fn host_send(&mut self, channel: &str, payload: Value) {
            self.host_sent.push((channel.to_string(), payload));
        }
        fn host_focus_contents(&mut self) {
            self.host_focus_calls += 1;
        }
        fn host_child_index_of_contents(&self, contents: u64) -> isize {
            self.children
                .iter()
                .position(|child| *child == contents)
                .map(|index| index as isize)
                .unwrap_or(-1)
        }
        fn host_add_child_view(&mut self, view: u64, index: Option<usize>) {
            self.added_child_calls.push((view, index));
            self.children.retain(|child| *child != view);
            match index {
                Some(index) => {
                    let at = index.min(self.children.len());
                    self.children.insert(at, view);
                }
                None => self.children.push(view),
            }
        }
        fn host_remove_child_view(&mut self, view: u64) {
            self.children.retain(|child| *child != view);
        }
        fn contents_focused(&self, contents: u64) -> bool {
            contents == PAGE_CONTENTS && self.page_focused
        }
        fn ensure_overlay(&mut self, _preload: &str, _url: &str) -> Option<u64> {
            if self.overlay_alive {
                return self.overlay_view;
            }
            self.overlay_view = Some(OVERLAY_VIEW);
            self.overlay_contents = Some(OVERLAY_CONTENTS);
            self.overlay_alive = true;
            self.overlay_visible = true;
            self.children.push(OVERLAY_VIEW);
            Some(OVERLAY_VIEW)
        }
        fn overlay_view(&self) -> Option<u64> {
            self.overlay_view
        }
        fn overlay_contents(&self) -> Option<u64> {
            self.overlay_contents
        }
        fn overlay_alive(&self) -> bool {
            self.overlay_alive
        }
        fn overlay_set_bounds(&mut self, bounds: BrowserBounds) {
            self.overlay_bounds = Some(bounds);
        }
        fn overlay_set_visible(&mut self, visible: bool) {
            self.overlay_visible = visible;
        }
        fn overlay_focus(&mut self) {
            self.overlay_focus_calls += 1;
            self.overlay_focused = true;
        }
        fn overlay_focused(&self) -> bool {
            self.overlay_focused
        }
        fn overlay_send(&mut self, channel: &str, payload: Value) {
            self.overlay_sent.push((channel.to_string(), payload));
        }
        fn destroy_overlay(&mut self) {
            if let Some(view) = self.overlay_view.take() {
                self.children.retain(|child| *child != view);
            }
            self.overlay_contents = None;
            self.overlay_alive = false;
            self.overlay_visible = false;
            self.overlay_focused = false;
        }
        fn is_browser_input_active(&mut self, _contents: u64) -> bool {
            self.input_active
        }
        fn focus_point(&mut self, _contents: u64, _script: &str) -> Option<(f64, f64)> {
            self.focus_point
        }
        fn sleep_ms(&mut self, ms: f64) {
            self.sleeps.push(ms);
        }
        fn try_send_desktop_event(&mut self, name: &str, props: Value) {
            self.events.push((name.to_string(), props));
        }
        fn dialog_history(&self, browser_id: &str) -> Vec<BrowserDialogRecord> {
            let _ = browser_id;
            self.dialog_records.clone()
        }
        fn dialog_record(&self, _browser_id: &str, record_id: &str) -> Option<BrowserDialogRecord> {
            self.dialog_records.iter().find(|record| record.id == record_id).cloned()
        }
        fn platform(&self) -> String {
            self.platform.clone()
        }
        fn os_release(&self) -> String {
            self.os_release.clone()
        }
        fn control_preload_path(&self) -> String {
            "/app/browser-control-preload.cjs".to_string()
        }
        fn is_packaged(&self) -> bool {
            true
        }
        fn renderer_dev_url(&self) -> Option<String> {
            None
        }
    }

    fn config_json(controls: Value) -> Value {
        let mut activities = serde_json::Map::new();
        for name in [
            "reading", "inspecting", "capturing", "clicking", "hovering", "typing", "pressing",
            "selecting", "checking", "scrolling", "dragging", "navigating", "waiting", "answering",
        ] {
            activities.insert(name.to_string(), json!("Label"));
        }
        json!({
            "controls": controls,
            "labels": {
                "running": "Running", "elapsed": "{time}", "takeover": "Take over",
                "takeoverHint": "Stop", "pointer": "Agent", "typing": "Typing", "key": "Keys",
                "scrolling": "Scrolling", "activityTarget": "Target",
                "activities": Value::Object(activities),
            },
            "colorScheme": "light",
            "reducedMotion": true,
        })
    }

    fn default_controls() -> Value {
        json!([{
            "browserId": "page",
            "sessionId": "session",
            "turnId": "turn",
            "status": "running",
        }])
    }

    struct Fixture {
        control: BrowserControl<FakeHost>,
        geometry: Rc<RefCell<BrowserControlPageGeometry>>,
        ownership: Arc<BrowserControlOwnershipState>,
    }

    fn setup() -> Fixture {
        let ownership = Arc::new(BrowserControlOwnershipState::new());
        let mut control = BrowserControl::with_ownership(FakeHost::new(), ownership.clone());
        let geometry = Rc::new(RefCell::new(BrowserControlPageGeometry {
            visible: true,
            bounds: BrowserBounds { x: 300.0, y: 100.0, width: 600.0, height: 500.0 },
            feedback_scale: 1.5,
            focus_scale: 1.5,
        }));
        let geometry_clone = geometry.clone();
        control.attach_browser_control_window();
        control.attach_browser_control_page(
            "page",
            PAGE_CONTENTS,
            Rc::new(move || geometry_clone.borrow().clone()),
        );
        control.set_browser_controls(Some(&config_json(default_controls())));
        control.mark_browser_control_ready(OVERLAY_CONTENTS);
        Fixture { control, geometry, ownership }
    }

    #[core::prelude::v1::test]
    fn follows_the_page_inside_the_window_and_hides_when_invisible() {
        let fixture = setup();
        let mut control = fixture.control;
        assert_eq!(control.host.overlay_bounds, Some(BrowserBounds { x: 300.0, y: 100.0, width: 600.0, height: 500.0 }));
        let overlay_ix = control.host.children.iter().position(|child| *child == OVERLAY_VIEW).unwrap();
        let menu_ix = control.host.children.iter().position(|child| *child == 3).unwrap();
        assert!(overlay_ix < menu_ix);
        assert_eq!(control.host.overlay_focus_calls, 0);
        assert_eq!(control.host.host_focus_calls, 0);

        fixture.geometry.borrow_mut().bounds.width = 400.0;
        control.refresh_browser_control_surface();
        assert_eq!(control.host.overlay_bounds.as_ref().unwrap().width, 400.0);

        fixture.geometry.borrow_mut().visible = false;
        control.refresh_browser_control_surface();
        assert!(!control.host.overlay_visible);
        assert!(control.current.is_none());
        control.on_control_window_closed();
        assert!(!control.window_attached);
        assert!(control.config.is_none());
        assert!(!control.host.overlay_alive);
    }

    #[core::prelude::v1::test]
    fn insets_and_rounds_only_window_edges_and_clears_in_full_screen() {
        let fixture = setup();
        let mut control = fixture.control;
        // Flush against the right and bottom edges (content 900x600, page 600x500 at 300x100).
        control.host.platform = "darwin".to_string();
        control.host.os_release = "26.0.0".to_string();
        control.refresh_browser_control_surface();
        let surface = control.host.last_surface();
        assert_eq!(surface["insets"], json!([0.0, 1.0, 1.0, 0.0]));
        assert_eq!(surface["corners"], json!([0.0, 0.0, 19.0, 0.0]));
        control.host.fullscreen = true;
        control.on_control_window_geometry_changed();
        let surface = control.host.last_surface();
        assert_eq!(surface["insets"], json!([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(surface["corners"], json!([0.0, 0.0, 0.0, 0.0]));
    }

    #[core::prelude::v1::test]
    fn tells_the_surface_when_the_window_resizes() {
        let fixture = setup();
        let mut control = fixture.control;
        control.host.overlay_sent.clear();
        control.on_control_window_resized();
        assert_eq!(control.host.overlay_sent[0].0, BROWSERCONTROLRESIZING);
    }

    #[core::prelude::v1::test]
    fn publishes_dialog_history_and_routes_download_actions_for_saved_records() {
        let fixture = setup();
        let mut control = fixture.control;
        let surface = control.host.last_surface();
        let revision = surface["revision"].as_i64().unwrap();
        let dialogs = control
            .host
            .overlay_sent
            .iter()
            .find(|(channel, _)| channel == BROWSERCONTROLSURFACE)
            .map(|(_, payload)| payload.clone())
            .unwrap();
        assert_eq!(dialogs["browserId"], json!("page"));
        assert_eq!(dialogs["revision"].as_i64().unwrap(), revision);
        assert!(control.host.overlay_sent.iter().any(|(channel, payload)| {
            channel == BROWSERCONTROLSURFACE && payload["browserId"] == json!("page")
        }));

        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_clone = seen.clone();
        control.on_browser_control_download_action(move |action, id, path| {
            seen_clone.borrow_mut().push((action.to_string(), id.to_string(), path.map(str::to_string)));
        });
        let mut record = BrowserDialogRecord {
            id: "record-1".to_string(),
            kind: "download".to_string(),
            origin: "https://a.test".to_string(),
            message: None,
            text: None,
            outcome: "saved".to_string(),
            answerer: "user".to_string(),
            opened_at: 0.0,
            settled_at: 1.0,
            files: Some(vec!["/d/a.zip".to_string()]),
            download_id: Some("download-1".to_string()),
        };
        control.host.dialog_records.push(record.clone());
        let payload = json!({ "browserId": "page", "revision": revision, "recordId": "record-1", "action": "show" });
        control.handle_browser_control_download(OVERLAY_CONTENTS, &payload);
        assert_eq!(seen.borrow().as_slice(), [("show".to_string(), "download-1".to_string(), Some("/d/a.zip".to_string()))]);
        record.outcome = "cancelled".to_string();
        control.host.dialog_records = vec![record];
        control.handle_browser_control_download(OVERLAY_CONTENTS, &payload);
        assert_eq!(seen.borrow().len(), 1);
        // A foreign sender is ignored.
        control.host.dialog_records = vec![BrowserDialogRecord {
            id: "record-1".to_string(),
            kind: "download".to_string(),
            origin: "https://a.test".to_string(),
            message: None,
            text: None,
            outcome: "saved".to_string(),
            answerer: "user".to_string(),
            opened_at: 0.0,
            settled_at: 1.0,
            files: None,
            download_id: Some("download-1".to_string()),
        }];
        control.handle_browser_control_download(999, &payload);
        assert_eq!(seen.borrow().len(), 1);
    }

    #[core::prelude::v1::test]
    fn accepts_takeover_only_from_the_current_surface_and_revision() {
        let fixture = setup();
        let mut control = fixture.control;
        let surface = control.host.last_surface();
        let revision = surface["revision"].as_i64().unwrap();
        let stale = json!({ "browserId": "page", "revision": revision - 1 });
        control.handle_browser_control_takeover(OVERLAY_CONTENTS, &stale);
        assert!(!control.ownership.snapshot().browser_ids.contains(&"page".to_string()));
        let fresh = json!({ "browserId": "page", "revision": revision });
        control.handle_browser_control_takeover(999, &fresh);
        assert!(control.ownership.snapshot().browser_ids.is_empty());
        control.handle_browser_control_takeover(OVERLAY_CONTENTS, &fresh);
        assert_eq!(control.ownership.snapshot().browser_ids, vec!["page".to_string()]);
        let events: Vec<(String, Value)> = control.host.events.clone();
        assert_eq!(events[0].0, "browser_control_changed");
        assert_eq!(events[0].1["action"], json!("user_takeover"));
        assert_eq!(events[0].1["trigger"], json!("control_ui"));
    }

    #[core::prelude::v1::test]
    fn reports_a_user_takeover_once_with_its_trigger() {
        let fixture = setup();
        let mut control = fixture.control;
        control.take_over_browser_with_trigger("page", "ipc");
        assert_eq!(control.host.events.len(), 1);
        assert_eq!(control.host.events[0].1["action"], json!("user_takeover"));
        control.take_over_browser_with_trigger("page", "ipc");
        assert_eq!(control.host.events.len(), 1);
        assert!(control.ownership.snapshot().browser_ids.contains(&"page".to_string()));
    }

    #[core::prelude::v1::test]
    fn input_scope_is_bound_to_the_controller_that_started_it() {
        let fixture = setup();
        let mut control = fixture.control;
        let scope = control.browser_input_scope(PAGE_CONTENTS).unwrap();
        assert!(control.is_browser_input_scope_current(PAGE_CONTENTS, Some(&scope)));
        assert!(control.assert_browser_input_allowed(PAGE_CONTENTS, Some(&scope)).is_ok());

        // The user takes over: input is rejected while a takeover is active.
        control.take_over_browser("page");
        let error = control.assert_browser_input_allowed(PAGE_CONTENTS, Some(&scope)).unwrap_err();
        assert_eq!(error.code, BrowserControlErrorCode::BrowserUserTakeover);
        // A new turn restores control with a new revision; the old scope is stale.
        control.observe_browser_main_turn("session", 2);
        control.set_browser_controls(Some(&config_json(json!([{
            "browserId": "page", "sessionId": "session", "turnId": "turn-2", "status": "running"
        }]))));
        let fresh = control.browser_input_scope(PAGE_CONTENTS).unwrap();
        assert!(!control.is_browser_input_scope_current(PAGE_CONTENTS, Some(&scope)));
        assert!(control.assert_browser_input_allowed(PAGE_CONTENTS, Some(&fresh)).is_ok());
    }

    #[core::prelude::v1::test]
    fn signals_blocked_user_keyboard_input_without_releasing_control() {
        let fixture = setup();
        let mut control = fixture.control;
        let mut prevented = false;
        control.control_page_key_down(PAGE_CONTENTS, &mut prevented);
        assert!(prevented);
        assert_eq!(control.host.overlay_sent.last().unwrap().0, BROWSERCONTROLPOINTER);
        assert_eq!(control.host.overlay_sent.last().unwrap().1["kind"], json!("blocked"));
        assert!(control.ownership.snapshot().browser_ids.is_empty());
    }

    #[core::prelude::v1::test]
    fn projects_pointer_feedback_at_page_zoom_and_skips_typed_content() {
        let fixture = setup();
        let mut control = fixture.control;
        let mut free_motion = config_json(default_controls());
        free_motion["reducedMotion"] = json!(false);
        control.set_browser_controls(Some(&free_motion));
        let hover = json!({ "type": "mouseMoved", "x": 10, "y": 20 });
        control.show_browser_input_feedback(PAGE_CONTENTS, "Input.dispatchMouseEvent", Some(&hover), true);
        // `before && !down` returns without sending anything.
        assert!(control.host.overlay_sent.iter().all(|(channel, _)| channel != BROWSERCONTROLPOINTER));
        let params = json!({ "type": "mousePressed", "x": 10, "y": 20 });
        control.show_browser_input_feedback(PAGE_CONTENTS, "Input.dispatchMouseEvent", Some(&params), false);
        let (channel, payload) = control
            .host
            .overlay_sent
            .iter()
            .rev()
            .find(|(channel, _)| channel == BROWSERCONTROLPOINTER)
            .unwrap();
        assert_eq!(channel, BROWSERCONTROLPOINTER);
        assert_eq!(payload["kind"], json!("down"));
        assert_eq!(payload["x"], json!(15.0));
        assert_eq!(payload["y"], json!(30.0));
        assert_eq!(payload["drag"], json!(false));

        let moved = json!({ "type": "mousePressed", "x": 20, "y": 30 });
        control.host.overlay_sent.clear();
        control.host.sleeps.clear();
        // Before a fresh press the surface gets a `move` pointer first; the
        // delay only applies when the point changed.
        control.show_browser_input_feedback(PAGE_CONTENTS, "Input.dispatchMouseEvent", Some(&moved), true);
        assert_eq!(control.host.overlay_sent[0].1["kind"], json!("move"));
        assert_eq!(control.host.overlay_sent[0].1["x"], json!(30.0));
        assert_eq!(control.host.sleeps, vec![160.0]);

        // Typed content is not forwarded as coordinates.
        let typed = json!({ "type": "keyDown", "text": "x" });
        control.host.overlay_sent.clear();
        control.show_browser_input_feedback(PAGE_CONTENTS, "Input.insertText", Some(&typed), false);
        let pointer = &control.host.overlay_sent[0].1;
        assert_eq!(pointer["kind"], json!("type"));
        assert!(pointer.get("x").is_none());

        // keyUp returns silently.
        control.host.overlay_sent.clear();
        let up = json!({ "type": "keyUp" });
        control.show_browser_input_feedback(PAGE_CONTENTS, "Input.dispatchKeyEvent", Some(&up), false);
        assert!(control.host.overlay_sent.is_empty());

        // Non-mouse key events use the focused element point scaled by focusScale.
        control.host.focus_point = Some((2.0, 4.0));
        control.host.overlay_sent.clear();
        let key = json!({ "type": "keyDown" });
        control.show_browser_input_feedback(PAGE_CONTENTS, "Input.dispatchKeyEvent", Some(&key), false);
        let pointer = &control.host.overlay_sent[0].1;
        assert_eq!(pointer["kind"], json!("key"));
        assert_eq!(pointer["x"], json!(3.0));
        assert_eq!(pointer["y"], json!(6.0));
    }

    #[core::prelude::v1::test]
    fn announces_activity_and_its_scaled_target_then_clears_it() {
        let fixture = setup();
        let mut control = fixture.control;
        control.host.overlay_sent.clear();
        let handle = control.begin_browser_activity(
            "page",
            BrowserActivity { activity: BrowserControlActivityKind::Clicking, scan: false },
        );
        let (channel, payload) = control.host.overlay_sent.last().unwrap();
        assert_eq!(channel, BROWSERCONTROLACTIVITY);
        assert_eq!(payload["id"], json!(handle.id));
        assert_eq!(payload["activity"], json!("clicking"));
        assert_eq!(payload["scan"], json!(false));
        control.browser_activity_target_requested("page", handle.id);
        control.complete_browser_activity_target(
            "page",
            handle.id,
            Some(BrowserActivityTarget {
                label: Some("Save".to_string()),
                rect: Some(BrowserActivityRect { x: 2.0, y: 4.0, width: 10.0, height: 20.0 }),
            }),
        );
        let payload = &control.host.overlay_sent.last().unwrap().1;
        assert_eq!(payload["target"], json!("Save"));
        assert_eq!(payload["rect"], json!({ "x": 3.0, "y": 6.0, "width": 15.0, "height": 30.0 }));
        control.end_browser_activity("page", handle.id);
        let payload = &control.host.overlay_sent.last().unwrap().1;
        assert_eq!(payload["activity"], Value::Null);
        assert!(payload.get("id").is_none());
    }

    #[core::prelude::v1::test]
    fn waits_for_a_pending_target_briefly_and_ignores_it_after_ending() {
        let fixture = setup();
        let mut control = fixture.control;
        control.host.overlay_sent.clear();
        let handle = control.begin_browser_activity(
            "page",
            BrowserActivity { activity: BrowserControlActivityKind::Reading, scan: true },
        );
        control.browser_activity_target_requested("page", handle.id);
        control.end_browser_activity("page", handle.id);
        // Still running while awaiting the pending target.
        let payload = &control.host.overlay_sent.last().unwrap().1;
        assert_eq!(payload["id"], json!(handle.id));
        control.browser_activity_target_timeout("page", handle.id);
        let payload = &control.host.overlay_sent.last().unwrap().1;
        assert_eq!(payload["activity"], Value::Null);

        // A quick operation that ends before its target resolves still shows it.
        let handle = control.begin_browser_activity(
            "page",
            BrowserActivity { activity: BrowserControlActivityKind::Hovering, scan: false },
        );
        control.browser_activity_target_requested("page", handle.id);
        control.end_browser_activity("page", handle.id);
        control.complete_browser_activity_target(
            "page",
            handle.id,
            Some(BrowserActivityTarget {
                label: Some("Menu".to_string()),
                rect: None,
            }),
        );
        let payload = &control.host.overlay_sent.last().unwrap().1;
        assert_eq!(payload["activity"], Value::Null);
    }

    #[core::prelude::v1::test]
    fn keeps_activity_ids_and_ignores_hidden_or_taken_over_pages() {
        let fixture = setup();
        let mut control = fixture.control;
        control.host.overlay_sent.clear();
        let first = control.begin_browser_activity(
            "page",
            BrowserActivity { activity: BrowserControlActivityKind::Clicking, scan: false },
        );
        let second = control.begin_browser_activity(
            "page",
            BrowserActivity { activity: BrowserControlActivityKind::Typing, scan: false },
        );
        assert_ne!(first.id, second.id);
        assert_eq!(control.host.overlay_sent.last().unwrap().1["id"], json!(second.id));
        control.end_browser_activity("page", second.id);
        assert_eq!(control.host.overlay_sent.last().unwrap().1["id"], json!(first.id));

        control.take_over_browser("page");
        control.host.overlay_sent.clear();
        control.end_browser_activity("page", first.id);
        // Taken over: no activity payloads are published.
        assert!(control
            .host
            .overlay_sent
            .iter()
            .all(|(channel, _)| channel != BROWSERCONTROLACTIVITY));
    }

    #[core::prelude::v1::test]
    fn user_input_outside_control_takes_over_or_notifies_user_actions() {
        let fixture = setup();
        let mut control = fixture.control;
        let user_actions = Rc::new(RefCell::new(Vec::new()));
        let user_clone = user_actions.clone();
        control.on_browser_user_action(move |browser_id| user_clone.borrow_mut().push(browser_id.to_string()));
        control.attach_browser_user_input("page", PAGE_CONTENTS);
        // Agent controlled and input active: no takeover.
        control.host.input_active = true;
        control.browser_user_input_key_down(PAGE_CONTENTS);
        assert!(control.ownership.snapshot().browser_ids.is_empty());
        assert!(user_actions.borrow().is_empty());
        // Input inactive: the user's key takes over.
        control.host.input_active = false;
        control.browser_user_input_key_down(PAGE_CONTENTS);
        assert!(control.ownership.snapshot().browser_ids.contains(&"page".to_string()));
        // `takeOverBrowser` also reports the user action once.
        assert_eq!(user_actions.borrow().as_slice(), ["page"]);

        // When not agent controlled, a user input is a plain user action.
        control.set_browser_controls(None);
        assert!(control.ownership.snapshot().browser_ids.is_empty());
        control.set_browser_controls(Some(&config_json(json!([]))));
        control.browser_user_input_mouse(PAGE_CONTENTS, "mouseWheel");
        assert_eq!(user_actions.borrow().as_slice(), ["page", "page"]);
        // Unregistered contents are ignored.
        control.browser_user_input_mouse(999, "mouseDown");
        assert_eq!(user_actions.borrow().len(), 2);
    }

    #[core::prelude::v1::test]
    fn run_dialog_only_takes_over_after_the_dialog_is_shown() {
        let fixture = setup();
        let mut control = fixture.control;
        control.attach_browser_user_input("page", PAGE_CONTENTS);
        // Settled synchronously before `shown` -> no takeover.
        control.browser_user_input_run_dialog_settled(PAGE_CONTENTS);
        assert!(control.ownership.snapshot().browser_ids.is_empty());
        control.browser_user_input_run_dialog_shown(PAGE_CONTENTS);
        control.browser_user_input_run_dialog_settled(PAGE_CONTENTS);
        assert!(control.ownership.snapshot().browser_ids.contains(&"page".to_string()));
    }

    #[core::prelude::v1::test]
    fn closing_a_controlled_tab_takes_over_unless_the_agent_closed_it() {
        let fixture = setup();
        let mut control = fixture.control;
        control.take_over_closed_browser("page");
        assert!(control.ownership.snapshot().browser_ids.contains(&"page".to_string()));
    }

    #[core::prelude::v1::test]
    fn replays_activity_once_the_surface_is_ready() {
        let fixture = setup();
        let mut control = fixture.control;
        control.set_browser_controls(None);
        control.host.destroy_overlay();
        control.set_browser_controls(Some(&config_json(default_controls())));
        control.host.overlay_sent.clear();
        control.begin_browser_activity(
            "page",
            BrowserActivity { activity: BrowserControlActivityKind::Waiting, scan: false },
        );
        // Not ready yet: no activity payload.
        assert!(control
            .host
            .overlay_sent
            .iter()
            .all(|(channel, _)| channel != BROWSERCONTROLACTIVITY));
        control.mark_browser_control_ready(OVERLAY_CONTENTS);
        assert!(control
            .host
            .overlay_sent
            .iter()
            .any(|(channel, _)| channel == BROWSERCONTROLACTIVITY));
    }
}
