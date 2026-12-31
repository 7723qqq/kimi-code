//! Desktop methods ported from main/browser/browser-host-bridge.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

const BROWSER_HOST_BRIDGE_BODY_LIMIT: usize = 4 * 1024 * 1024;

pub fn is_run(value: &Value) -> bool {
    value
        .as_object()
        .and_then(|obj| obj.get("operation"))
        .and_then(Value::as_str)
        .is_some()
}

pub fn is_subagent_run(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    obj.get("agentId").and_then(Value::as_str).is_some()
        && obj.get("generation").and_then(Value::as_f64).is_some()
        && obj.get("turnId").and_then(Value::as_f64).is_some()
}

pub fn read_body(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > BROWSER_HOST_BRIDGE_BODY_LIMIT {
        return Err("request body too large".to_string());
    }
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    serde_json::from_str(text).map_err(|e| e.to_string())
}

pub fn send_json(status: u16, value: &Value) -> (u16, String) {
    (status, serde_json::to_string(value).unwrap_or_else(|_| "null".to_string()))
}

#[derive(Clone, Debug)]
pub struct BrowserHostBridgeHandle {
    pub url: String,
    pub token: String,
    pub closed: bool,
}

impl BrowserHostBridgeHandle {
    pub fn close(&mut self) {
        self.closed = true;
    }
}

pub fn start_browser_host_bridge(port: u16, token: String) -> BrowserHostBridgeHandle {
    BrowserHostBridgeHandle {
        url: format!("http://127.0.0.1:{port}"),
        token,
        closed: false,
    }
}

impl Desktop {

    pub fn bridge_find_tab(&self, tab_id: &str) -> Option<usize> {
        self.browser_tabs.iter().position(|t| t.id == tab_id)
    }

    pub fn bridge_tab_snapshot(&mut self, ix: usize, cx: &mut Context<Self>) -> Value {
        if ix >= self.browser_tabs.len() {
            return Value::Null;
        }
        let raw_url = self
            .browser_tabs
            .get(ix)
            .and_then(|t| t.view.clone())
            .map(|wv| wv.read(cx).raw().url().unwrap_or_default())
            .unwrap_or_default();
        if !raw_url.is_empty() {
            let changed = self
                .browser_tabs
                .get(ix)
                .map(|t| t.url != raw_url)
                .unwrap_or(false);
            if changed {
                if let Some(tab) = self.browser_tabs.get_mut(ix) {
                    tab.url = raw_url;
                    tab.generation += 1;
                    tab.title_cache.clear();
                }
                if ix == self.browser_active_tab {
                    self.browser_sync_active();
                }
            }
        }
        self.browser_apply_live(ix, cx);
        let Some(tab) = self.browser_tabs.get(ix) else {
            return Value::Null;
        };
        let (title, can_back, can_fwd) = match &tab.view {
            Some(wv) => {
                let raw = wv.read(cx).raw();
                (
                    tab.title_cache.clone(),
                    raw.can_go_back().unwrap_or(false),
                    raw.can_go_forward().unwrap_or(false),
                )
            }
            None => (tab.title_cache.clone(), false, false),
        };
        let visible = self.panel_open
            && self.panel_page == PanelPage::Browser
            && ix == self.browser_active_tab;
        let redacted = self.bridge_is_local_tab(ix, cx) && !self.bridge_agent_local_files();
        let snap_url = if redacted {
            String::new()
        } else {
            truncate(&tab.url, 4096)
        };
        let snap_title = if redacted {
            String::new()
        } else {
            truncate(&title, 512)
        };
        let mut snap = json!({
            "tabId": tab.id,
            "browserId": "browser-1",
            "active": self.bridge_controlled_tab.as_deref() == Some(tab.id.as_str()),
            "visible": visible,
            "generation": tab.generation,
            "url": snap_url,
            "title": snap_title,
            "loading": tab.loading,
            "muted": tab.muted,
            "canGoBack": can_back,
            "canGoForward": can_fwd,
        });
        if !redacted {
            if let Some(favicon) = &tab.favicon {
                snap["favicon"] = Value::String(favicon.clone());
            }
        }
        snap
    }

    pub fn bridge_browser_snapshot(&mut self, cx: &mut Context<Self>) -> Value {
        let tabs: Vec<Value> = (0..self.browser_tabs.len())
            .map(|ix| self.bridge_tab_snapshot(ix, cx))
            .collect();
        let active_id = self.bridge_controlled_tab.clone();
        let visible_id = if self.panel_open && self.panel_page == PanelPage::Browser {
            self.browser_tabs
                .get(self.browser_active_tab)
                .map(|t| t.id.clone())
        } else {
            None
        };
        let panel_visible = self.panel_open && self.panel_page == PanelPage::Browser;
        json!({
            "available": true,
            "panelVisible": panel_visible,
            "activeTabId": active_id.clone(),
            "visibleTabId": visible_id.map(Value::String).unwrap_or(Value::Null),
            "tabs": tabs,
        })
    }

    pub fn bridge_push_pending(
        &mut self,
        kind: &str,
        input: Value,
        tab_id: String,
        reply: Sender<Value>,
        timeout_ms: u64,
        script: String,
        delay_ms: u64,
        session_id: Option<String>,
    ) -> u64 {
        self.bridge_seq += 1;
        let seq = self.bridge_seq;
        let now = std::time::Instant::now();
        self.bridge_pending.push(BridgePendingOp {
            seq,
            reply,
            input,
            tab_id,
            kind: kind.to_string(),
            deadline: now + std::time::Duration::from_millis(timeout_ms),
            started: now,
            eval_outstanding: None,
            last_poll: now,
            script,
            not_before: now + std::time::Duration::from_millis(delay_ms),
            session_id,
            extra: Value::Null,
            stable_since_ms: None,
            last_evidence: Value::Null,
        });
        seq
    }

    pub fn bridge_issue_eval(
        &mut self,
        op_seq: u64,
        tab_ix: usize,
        script: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(view) = self.browser_tabs.get(tab_ix).and_then(|t| t.view.clone()) else {
            return false;
        };
        if self.bridge_pending.iter().find(|pending| pending.seq == op_seq).is_some_and(|pending| {
            let op = pending.input["operation"].as_str().unwrap_or_default();
            (op.starts_with("page.element.") || op.starts_with("page.visual.")) && !op.ends_with("snapshot") && !op.ends_with("crop")
        }) {
            if let Some(tab) = self.browser_tabs.get(tab_ix) { native_download_attribute_agent(&tab.id); }
        }
        self.bridge_seq += 1;
        let eseq = self.bridge_seq;
        let tx = self.bridge_eval_tx.clone();
        view.update(cx, |wv, _cx| {
            let _ = wv.raw().evaluate_script_with_callback(&script, move |res| {
                let _ = tx.send((eseq, res));
            });
        });
        if let Some(p) = self.bridge_pending.iter_mut().find(|p| p.seq == op_seq) {
            p.eval_outstanding = Some(eseq);
            p.last_poll = std::time::Instant::now();
        }
        true
    }

    pub fn bridge_agent_local_files(&self) -> bool {
        read_local_json("browser-prefs.json")
            .get("agentLocalFiles")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn bridge_is_local_tab(&self, ix: usize, cx: &App) -> bool {
        self.browser_tabs.get(ix).is_some_and(|tab| {
            let current = tab.view.as_ref().and_then(|view| view.read(cx).raw().url().ok());
            super::browser_view::is_local_file_url(current.as_deref().unwrap_or(&tab.url))
        })
    }

    pub fn bridge_visual_snap_state(
        &self,
        tab_id: &str,
        snap_id: &str,
        op: &str,
        x: f64,
        y: f64,
    ) -> Result<(f64, f64), Value> {
        let Some(ix) = self.bridge_find_tab(tab_id) else {
            return Err(bridge_err(op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
        };
        let generation = self.browser_tabs.get(ix).map(|t| t.generation).unwrap_or(0);
        let Some(rec) = self.bridge_visual_snaps.get(tab_id) else {
            return Err(bridge_err(
                op,
                "STALE_SNAPSHOT",
                "Snapshot is unavailable or belongs to a different document; capture a new screenshot.",
            ));
        };
        if rec.0 != snap_id || rec.6 != generation {
            return Err(bridge_err(
                op,
                "STALE_SNAPSHOT",
                "Snapshot is unavailable or belongs to a different document; capture a new screenshot.",
            ));
        }
        let (img_w, img_h) = (rec.10 as f64, rec.11 as f64);
        if x < 0.0 || y < 0.0 || x >= img_w || y >= img_h {
            return Err(bridge_err(
                op,
                "COORDINATE_OUT_OF_BOUNDS",
                "The coordinate is outside the visual snapshot.",
            ));
        }
        let css_w = if rec.8 > 0.0 { rec.8 as f64 } else { rec.3 as f64 };
        let css_h = if rec.9 > 0.0 { rec.9 as f64 } else { rec.4 as f64 };
        Ok((x * css_w / img_w.max(1.0), y * css_h / img_h.max(1.0)))
    }

    pub fn bridge_text_slice(
        &self,
        snap_id: &str,
        offset: usize,
        max_chars: i64,
        op: &str,
    ) -> Result<Value, (String, String)> {
        let Some((tab_id, generation, blocks, scan_truncated, stored_max, _scope_saved)) =
            self.bridge_text_cache.get(snap_id).cloned()
        else {
            return Err((
                "SNAPSHOT_EXPIRED".to_string(),
                "Invalid text snapshot offset.".to_string(),
            ));
        };
        let current_gen = self
            .bridge_find_tab(&tab_id)
            .and_then(|ix| self.browser_tabs.get(ix))
            .map(|t| t.generation);
        if current_gen != Some(generation) {
            return Err((
                "SNAPSHOT_EXPIRED".to_string(),
                "Invalid text snapshot offset.".to_string(),
            ));
        }
        if offset > blocks.len() {
            return Err((
                "SNAPSHOT_EXPIRED".to_string(),
                "Invalid text snapshot offset.".to_string(),
            ));
        }
        let scope = self
            .bridge_text_cache_scope(snap_id)
            .unwrap_or_else(|| "document".to_string());
        let mut result_blocks: Vec<Value> = Vec::new();
        let mut next_cursor: Option<String> = None;
        let mut truncated = scan_truncated;
        let captured_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        for block in blocks.iter().skip(offset) {
            result_blocks.push(block.clone());
            let next = offset + result_blocks.len();
            next_cursor = if next < blocks.len() {
                Some(format!("{snap_id}:{next}"))
            } else {
                None
            };
            truncated = next_cursor.is_some() || scan_truncated;
            let candidate = json!({
                "ok": true, "operation": op,
                "text": {
                    "snapshotId": snap_id, "source": "dom", "scope": scope,
                    "capturedAt": captured_at, "blocks": result_blocks.clone(),
                    "scanTruncated": scan_truncated, "truncated": truncated,
                    "nextCursor": next_cursor, "maxChars": max_chars,
                }
            });
            if candidate.to_string().len() as i64 > max_chars {
                result_blocks.pop();
                let next = offset + result_blocks.len();
                next_cursor = if next < blocks.len() {
                    Some(format!("{snap_id}:{next}"))
                } else {
                    None
                };
                truncated = next_cursor.is_some() || scan_truncated;
                break;
            }
        }
        if result_blocks.is_empty() && offset < blocks.len() {
            return Err((
                "OUTPUT_LIMIT".to_string(),
                "Text block exceeds the output budget.".to_string(),
            ));
        }
        let _ = stored_max;
        Ok(bridge_ok(
            op,
            json!({
                "text": {
                    "snapshotId": snap_id,
                    "source": "dom",
                    "scope": scope,
                    "capturedAt": captured_at,
                    "blocks": result_blocks,
                    "scanTruncated": scan_truncated,
                    "truncated": truncated,
                    "nextCursor": next_cursor,
                    "maxChars": max_chars,
                }
            }),
        ))
    }

    pub fn bridge_text_cache_scope(&self, snap_id: &str) -> Option<String> {
        self.bridge_text_cache
            .get(snap_id)
            .map(|(_, _, _, _, _, scope)| scope.clone())
    }

    pub fn bridge_elements_slice(
        &mut self,
        snap_id: &str,
        offset: usize,
        limit: usize,
        max_chars: i64,
        op: &str,
        cx: &mut Context<Self>,
    ) -> Result<Value, (String, String)> {
        let Some((tab_id, items, scan_truncated, scope, generation)) =
            self.bridge_elem_cache.get(snap_id).cloned()
        else {
            return Err((
                "SNAPSHOT_EXPIRED".to_string(),
                "Invalid snapshot offset.".to_string(),
            ));
        };
        let current_gen = self
            .bridge_find_tab(&tab_id)
            .and_then(|ix| self.browser_tabs.get(ix))
            .map(|t| t.generation);
        if current_gen != Some(generation) {
            return Err((
                "SNAPSHOT_EXPIRED".to_string(),
                "Element references were replaced; capture again.".to_string(),
            ));
        }
        if offset > items.len() {
            return Err((
                "SNAPSHOT_EXPIRED".to_string(),
                "Invalid snapshot offset.".to_string(),
            ));
        }
        let total = items.len() as i64;
        let mut sliced: Vec<Value> = Vec::new();
        let mut next_cursor: Option<String> = None;
        let mut truncated = scan_truncated;
        for item in items.iter().skip(offset).take(limit) {
            sliced.push(item.clone());
            let next = offset + sliced.len();
            next_cursor = if next < items.len() {
                Some(format!("{snap_id}:{next}"))
            } else {
                None
            };
            truncated = next_cursor.is_some() || scan_truncated;
            let candidate = json!({
                "ok": true, "operation": op,
                "elements": {
                    "snapshotId": snap_id, "elements": sliced.clone(), "scope": scope,
                    "scanTruncated": scan_truncated, "truncated": truncated,
                    "total": total, "nextCursor": next_cursor, "maxChars": max_chars,
                }
            });
            if candidate.to_string().len() as i64 > max_chars {
                sliced.pop();
                let next = offset + sliced.len();
                next_cursor = if next < items.len() {
                    Some(format!("{snap_id}:{next}"))
                } else {
                    None
                };
                truncated = next_cursor.is_some() || scan_truncated;
                break;
            }
        }
        if sliced.is_empty() && offset < items.len() {
            return Err((
                "OUTPUT_LIMIT".to_string(),
                "An element exceeds maxChars; increase the output budget.".to_string(),
            ));
        }
        let tab_ix = self.bridge_find_tab(&tab_id);
        Ok(bridge_ok(
            op,
            json!({
                "elements": {
                    "snapshotId": snap_id,
                    "elements": sliced,
                    "scope": scope,
                    "scanTruncated": scan_truncated,
                    "truncated": truncated,
                    "total": total,
                    "nextCursor": next_cursor,
                    "maxChars": max_chars,
                },
                "tab": match tab_ix {
                    Some(ix) => self.bridge_tab_snapshot(ix, cx),
                    None => Value::Null,
                },
            }),
        ))
    }

    pub fn bridge_complete_js(
        &mut self,
        pending: &mut BridgePendingOp,
        result: &str,
        cx: &mut Context<Self>,
    ) -> Option<Value> {
        let outer: Value = serde_json::from_str(result).unwrap_or(Value::Null);
        let inner: Value = match &outer {
            Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
            other => other.clone(),
        };
        let op = pending
            .input
            .get("operation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let tab_ix = self.bridge_find_tab(&pending.tab_id);
        if let Some(title) = inner.get("title").and_then(Value::as_str) {
            if !title.is_empty() {
                if let Some(ix) = tab_ix {
                    if let Some(tab) = self.browser_tabs.get_mut(ix) {
                        tab.title_cache = title.to_string();
                    }
                }
            }
        }
        let tab_value = match tab_ix {
            Some(ix) => self.bridge_tab_snapshot(ix, cx),
            None => Value::Null,
        };
        if std::env::var("KIMI_DESKTOP_BRIDGE_DEBUG").is_ok() {
            let _ = std::fs::write(
                kimi_home().join("bridge-eval-debug.log"),
                format!(
                    "kind={} op={} result_len={} prefix={:.500}\n",
                    pending.kind,
                    op,
                    result.len(),
                    result
                ),
            );
        }
        match pending.kind.as_str() {
            "text" => {
                let blocks = inner
                    .get("blocks")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let scan_truncated = inner
                    .get("scanTruncated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let scope = pending
                    .input
                    .get("scope")
                    .and_then(|s| s.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("viewport")
                    .to_string();
                let max_chars = pending
                    .input
                    .get("maxChars")
                    .and_then(Value::as_i64)
                    .unwrap_or(12000);
                let generation = tab_ix
                    .and_then(|ix| self.browser_tabs.get(ix))
                    .map(|t| t.generation)
                    .unwrap_or(0);
                let snap_id = format!("text-{}", pending.seq);
                self.bridge_text_cache.insert(
                    snap_id.clone(),
                    (
                        pending.tab_id.clone(),
                        generation,
                        blocks,
                        scan_truncated,
                        max_chars,
                        scope,
                    ),
                );
                match self.bridge_text_slice(&snap_id, 0, max_chars, &op) {
                    Ok(v) => {
                        let mut obj = v.as_object().cloned().unwrap_or_default();
                        obj.insert("tab".to_string(), tab_value);
                        Some(Value::Object(obj))
                    }
                    Err((code, msg)) => Some(bridge_err(&op, &code, &msg)),
                }
            }
            "elements" => {
                let raw_items = inner
                    .get("elements")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if raw_items.is_empty() {
                    let retries = pending.extra.get("retries").and_then(Value::as_i64).unwrap_or(0);
                    if retries < 3 {
                        pending.extra = json!({ "retries": retries + 1 });
                        pending.not_before =
                            std::time::Instant::now() + std::time::Duration::from_millis(400);
                        return None;
                    }
                }
                let scan_truncated = inner
                    .get("scanTruncated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let scope = pending
                    .input
                    .get("scope")
                    .and_then(|s| s.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("viewport")
                    .to_string();
                let generation = tab_ix
                    .and_then(|ix| self.browser_tabs.get(ix))
                    .map(|t| t.generation)
                    .unwrap_or(0);
                let snap_id = format!("elements-{}", pending.seq);
                let mut refs: std::collections::HashMap<String, String> = std::collections::HashMap::new();
                let mut items: Vec<Value> = Vec::new();
                for item in raw_items {
                    let mut item = item.clone();
                    if let Some(sel) = item.as_object_mut().and_then(|o| o.remove("_sel")) {
                        if let (Some(r), Some(s)) = (
                            item.get("ref").and_then(Value::as_str).map(|x| x.to_string()),
                            sel.as_str().map(|x| x.to_string()),
                        ) {
                            refs.insert(r, s);
                        }
                    }
                    items.push(item);
                }
                self.bridge_elem_refs.insert(snap_id.clone(), refs);
                self.bridge_elem_cache.insert(
                    snap_id.clone(),
                    (pending.tab_id.clone(), items, scan_truncated, scope, generation),
                );
                if self.bridge_elem_cache.len() > 8 {
                    let oldest = self.bridge_elem_cache.keys().next().cloned();
                    if let Some(old) = oldest {
                        self.bridge_elem_cache.remove(&old);
                        self.bridge_elem_refs.remove(&old);
                    }
                }
                let limit = pending
                    .input
                    .get("limit")
                    .and_then(Value::as_i64)
                    .unwrap_or(100)
                    .clamp(1, 500) as usize;
                let max_chars = pending
                    .input
                    .get("maxChars")
                    .and_then(Value::as_i64)
                    .unwrap_or(8000);
                match self.bridge_elements_slice(&snap_id, 0, limit, max_chars, &op, cx) {
                    Ok(v) => Some(v),
                    Err((code, msg)) => Some(bridge_err(&op, &code, &msg)),
                }
            }
            "element" => {
                if let Some(code) = inner.get("code").and_then(Value::as_str) {
                    let msg = inner
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    Some(bridge_err(&op, code, msg))
                } else if let Some(err) = inner.get("error").and_then(Value::as_str) {
                    Some(bridge_err(&op, "ELEMENT_NOT_FOUND", err))
                } else {
                    Some(bridge_ok(&op, json!({ "tab": tab_value })))
                }
            }
            "visual_click" => {
                if pending.input.get("operation").and_then(Value::as_str)
                    == Some("page.visual.click_if_interactive")
                {
                    if inner.get("error").is_some() {
                        return Some(bridge_err(
                            &op,
                            "ELEMENT_NOT_INTERACTABLE",
                            "The detected target changed or became obscured before the click. Observe again.",
                        ));
                    }
                    let probe = pending.extra.clone();
                    let target_src = probe
                        .get("target")
                        .cloned()
                        .unwrap_or(Value::Null);
                    let scale = self
                        .bridge_visual_snaps
                        .get(&pending.tab_id)
                        .map(|r| r.5 as f64)
                        .unwrap_or(1.0);
                    let fix_bounds = |mut v: Value| -> Value {
                        if let Some(b) = v.get_mut("bounds").and_then(Value::as_object_mut) {
                            for k in ["x", "y", "width", "height"] {
                                if let Some(n) = b.get(k).and_then(Value::as_f64) {
                                    b.insert(k.to_string(), json!(n * scale));
                                }
                            }
                        }
                        if let Some(o) = v.as_object_mut() {
                            o.remove("_sel");
                        }
                        v
                    };
                    let target = fix_bounds(target_src);
                    let mut click = json!({
                        "outcome": "clicked",
                        "target": target,
                        "nearby": [],
                        "elementsSnapshotId": probe.get("elementsSnapshotId").and_then(Value::as_str).unwrap_or(""),
                        "radius": pending.input.get("radius").and_then(Value::as_i64).unwrap_or(48),
                        "coordinateSpace": "image",
                        "truncated": probe.get("truncated").and_then(Value::as_bool).unwrap_or(false),
                        "needsVisualConfirmation": false,
                        "message": "Clicked the interactive element at the requested point. Verify the expected page result separately.",
                    });
                    let _ = &mut click;
                    Some(bridge_ok(&op, json!({ "click": click, "tab": tab_value })))
                } else if let Some(code) = inner.get("code").and_then(Value::as_str) {
                    let msg = inner.get("message").and_then(Value::as_str).unwrap_or("");
                    Some(bridge_err(&op, code, msg))
                } else {
                    Some(bridge_ok(&op, json!({ "tab": tab_value })))
                }
            }
            "visual_candidates" => {
                let elements_snap_id = inner
                    .get("elementsSnapshotId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let mut refs: std::collections::HashMap<String, String> = std::collections::HashMap::new();
                let register = |item: &Value, refs: &mut std::collections::HashMap<String, String>| {
                    if let (Some(r), Some(s)) = (
                        item.get("ref").and_then(Value::as_str),
                        item.get("_sel").and_then(Value::as_str),
                    ) {
                        refs.insert(r.to_string(), s.to_string());
                    }
                };
                if let Some(t) = inner.get("target") {
                    register(t, &mut refs);
                }
                if let Some(arr) = inner.get("nearby").and_then(Value::as_array) {
                    for item in arr {
                        register(item, &mut refs);
                    }
                }
                self.bridge_elem_refs.insert(elements_snap_id.clone(), refs);
                let target = inner.get("target").cloned().unwrap_or(Value::Null);
                if target.get("ref").and_then(Value::as_str).is_some() {
                    let snap_id_in = pending
                        .input
                        .get("snapshotId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    match self.bridge_visual_snap_state(
                        &pending.tab_id.clone(),
                        &snap_id_in,
                        &op,
                        pending.input.get("x").and_then(Value::as_f64).unwrap_or(0.0),
                        pending.input.get("y").and_then(Value::as_f64).unwrap_or(0.0),
                    ) {
                        Ok((css_x, css_y)) => {
                            let sel = target.get("_sel").and_then(Value::as_str).unwrap_or("").to_string();
                            pending.script = bridge_visual_point_script(
                                &pending.input,
                                "page.visual.click",
                                css_x,
                                css_y,
                                Some(&sel),
                            );
                            pending.kind = "visual_click".to_string();
                            pending.extra = inner.clone();
                            pending.eval_outstanding = None;
                            pending.last_poll = std::time::Instant::now();
                            return None;
                        }
                        Err(e) => return Some(e),
                    }
                }
                let scale = self
                    .bridge_visual_snaps
                    .get(&pending.tab_id)
                    .map(|r| r.5 as f64)
                    .unwrap_or(1.0);
                let fix_bounds = |mut v: Value| -> Value {
                    if let Some(b) = v.get_mut("bounds").and_then(Value::as_object_mut) {
                        for k in ["x", "y", "width", "height"] {
                            if let Some(n) = b.get(k).and_then(Value::as_f64) {
                                b.insert(k.to_string(), json!(n * scale));
                            }
                        }
                    }
                    if let Some(o) = v.as_object_mut() {
                        o.remove("_sel");
                    }
                    v
                };
                let nearby: Vec<Value> = inner
                    .get("nearby")
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().map(|i| fix_bounds(i.clone())).collect())
                    .unwrap_or_default();
                let needs = inner
                    .get("needsVisualConfirmation")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let message = if needs {
                    "No clickable element was detected here or nearby. No click was sent. Confirm the screenshot visually; canvas or frame content may require page.visual.click."
                } else {
                    "No interactive element at the requested point. No click was sent. Inspect nearby candidates and refine with page.element.click using elementsSnapshotId and ref, or choose another visual point."
                };
                Some(bridge_ok(
                    &op,
                    json!({
                        "click": {
                            "outcome": "no_target",
                            "nearby": nearby,
                            "elementsSnapshotId": elements_snap_id,
                            "radius": pending.input.get("radius").and_then(Value::as_i64).unwrap_or(48),
                            "coordinateSpace": "image",
                            "truncated": inner.get("truncated").and_then(Value::as_bool).unwrap_or(false),
                            "needsVisualConfirmation": needs,
                            "message": message,
                        },
                        "tab": tab_value,
                    }),
                ))
            }
            "wait_load" => {
                let ready = match &outer {
                    Value::String(s) => s.clone(),
                    _ => inner.get("readyState").and_then(Value::as_str).unwrap_or("").to_string(),
                };
                if let Some(url) = inner.get("url").and_then(Value::as_str) {
                    if !url.is_empty() {
                        if let Some(ix) = tab_ix {
                            if let Some(tab) = self.browser_tabs.get_mut(ix) {
                                tab.url = url.to_string();
                            }
                        }
                    }
                }
                let state = pending
                    .input
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("complete");
                let done = match state {
                    "committed" => ready == "interactive" || ready == "complete",
                    "dom_ready" => ready == "interactive" || ready == "complete",
                    _ => ready == "complete",
                };
                if done {
                    Some(bridge_ok(&op, json!({ "tab": tab_value })))
                } else {
                    None
                }
            }
            "wait_for" => {
                let stored_gen = pending.extra.get("gen").and_then(Value::as_u64).unwrap_or(0);
                if stored_gen != 0 {
                    if let Some(ix) = tab_ix {
                        if let Some(tab) = self.browser_tabs.get(ix) {
                            if tab.generation != stored_gen {
                                let cond_kind = pending
                                    .input
                                    .get("condition")
                                    .and_then(|c| c.get("kind"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                pending.last_evidence = json!({
                                    "kind": cond_kind,
                                    "value": "Document changed during observation."
                                });
                                return None;
                            }
                        }
                    }
                }
                let matched = inner.get("matched").and_then(Value::as_bool).unwrap_or(false);
                if let Some(ev) = inner.get("evidence") {
                    pending.last_evidence = ev.clone();
                }
                if !matched {
                    pending.stable_since_ms = None;
                    return None;
                }
                let stable_for = pending
                    .input
                    .get("stableForMs")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                let since = *pending.stable_since_ms.get_or_insert(now_ms);
                if now_ms - since < stable_for {
                    return None;
                }
                let evidence = inner
                    .get("evidence")
                    .cloned()
                    .unwrap_or_else(|| pending.last_evidence.clone());
                Some(bridge_ok(
                    &op,
                    json!({
                        "wait": {
                            "matched": true,
                            "elapsedMs": pending.started.elapsed().as_millis() as i64,
                            "evidence": evidence,
                        }
                    }),
                ))
            }
            _ => Some(bridge_err(&op, "BROWSER_UNAVAILABLE", "unsupported browser operation")),
        }
    }

    pub fn bridge_execute(
        &mut self,
        input: Value,
        session_id: Option<String>,
        reply: Sender<Value>,
        cx: &mut Context<Self>,
    ) {
        let op = input
            .get("operation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let tab_id = input
            .get("tabId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let send = |reply: &Sender<Value>, v: Value| {
            let _ = reply.send(v);
        };
        let controlled_ops = matches!(
            op.as_str(),
            "tab.navigate"
                | "tab.search"
                | "tab.go_back"
                | "tab.go_forward"
                | "tab.reload"
                | "tab.stop_loading"
                | "tab.set_device_mode"
                | "page.visual.click"
                | "page.visual.hover"
                | "page.visual.scroll"
                | "page.visual.drag"
                | "page.visual.drag_path"
                | "page.visual.click_if_interactive"
                | "page.visual.type_text"
                | "page.visual.press_key"
                | "page.element.click"
                | "page.element.hover"
                | "page.element.fill"
                | "page.element.type_text"
                | "page.element.press_key"
                | "page.element.select_option"
                | "page.element.set_checked"
                | "page.element.scroll_into_view"
        );
        let readable_ops = matches!(
            op.as_str(),
            "page.text.snapshot" | "page.elements.snapshot" | "page.visual.snapshot"
        );
        let page_ops = matches!(
            op.as_str(),
            "tab.wait_for_load" | "page.wait_for" | "page.dialog.get" | "page.visual.crop"
        );
        let needs_tab = controlled_ops
            || readable_ops
            || page_ops
            || matches!(
                op.as_str(),
                "tab.get_state"
                    | "browser.activate_tab"
                    | "browser.switch_tab"
                    | "browser.close_tab"
                    | "browser.release_tab"
                    | "page.dialog.respond"
            );
        let tab_ix_opt = self.bridge_find_tab(&tab_id);
        if needs_tab {
            let Some(ix) = tab_ix_opt else {
                send(
                    &reply,
                    bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")),
                );
                return;
            };
            let local_refused = self.bridge_is_local_tab(ix, cx) && !self.bridge_agent_local_files();
            if local_refused && op != "tab.get_state" {
                send(
                    &reply,
                    bridge_err(
                        &op,
                        "LOCAL_FILE_PAGE",
                        "This tab shows a local file the user opened. Browser tools cannot read, capture or control local file pages; ask the user to describe what they see instead.",
                    ),
                );
                return;
            }
            if controlled_ops {
                let controlled_ok = self.bridge_controlled_tab.as_deref() == Some(tab_id.as_str())
                    && (session_id.is_none()
                        || self.bridge_controlled_session.is_none()
                        || self.bridge_controlled_session == session_id);
                if !controlled_ok {
                    send(
                        &reply,
                        bridge_err(
                            &op,
                            "TAB_NOT_ACTIVE",
                            "Select this tab for control with browser.activate_tab first. This does not change the visible tab.",
                        ),
                    );
                    return;
                }
                if let Some(blocking) = self.browser_dialogs.iter().find(|d| {
                    d.tab_id == tab_id
                        && d.agent_choice.is_none()
                        && matches!(d.kind.as_str(), "alert" | "confirm" | "prompt")
                }) {
                    let article = if blocking.kind == "alert" { "an" } else { "a" };
                    send(
                        &reply,
                        bridge_err(
                            &op,
                            "DIALOG_OPEN",
                            &format!(
                                "The page is showing {article} {} dialog (dialogId {}) and cannot run other operations until it is answered. Read it with page.dialog.get and answer it with page.dialog.respond.",
                                blocking.kind, blocking.dialog_id
                            ),
                        ),
                    );
                    return;
                }
                let input_op = op.starts_with("page.element.") || op.starts_with("page.visual.");
                let url_empty = self
                    .browser_tabs
                    .get(ix)
                    .map(|t| t.url.is_empty())
                    .unwrap_or(true);
                if input_op && url_empty {
                    send(
                        &reply,
                        bridge_err(&op, "PAGE_NOT_READY", "Browser tab has no loaded page."),
                    );
                    return;
                }
            }
            if readable_ops {
                let url_empty = self
                    .browser_tabs
                    .get(ix)
                    .map(|t| t.url.is_empty())
                    .unwrap_or(true);
                if url_empty {
                    send(
                        &reply,
                        bridge_err(&op, "PAGE_NOT_READY", "Browser tab has no loaded page."),
                    );
                    return;
                }
            }
        }
        if controlled_ops {
            native_download_attribute_agent(&tab_id);
        }
        self.browser_control_begin_activity(&op, &input, &tab_id, cx);
        match op.as_str() {
            "browser.get_state" => {
                send(&reply, bridge_ok(&op, json!({ "browser": self.bridge_browser_snapshot(cx) })));
            }
            "browser.activate_panel" => {
                let shown_ix = Some(self.browser_active_tab)
                    .filter(|ix| *ix < self.browser_tabs.len())
                    .or_else(|| self.browser_tabs.len().checked_sub(1));
                if let Some(ix) = shown_ix {
                    if self.bridge_is_local_tab(ix, cx) && !self.bridge_agent_local_files() {
                        send(
                            &reply,
                            bridge_err(
                                &op,
                                "LOCAL_FILE_PAGE",
                                "This tab shows a local file the user opened. Browser tools cannot read, capture or control local file pages; ask the user to describe what they see instead.",
                            ),
                        );
                        return;
                    }
                }
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                send(&reply, bridge_ok(&op, json!({ "browser": self.bridge_browser_snapshot(cx) })));
            }
            "browser.create_tab" => {
                self.bridge_push_pending("create_tab", input, String::new(), reply, 120_000, String::new(), 0, session_id);
            }
            "browser.activate_tab" | "browser.switch_tab" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                self.browser_control_control_tab(
                    &tab_id,
                    session_id.as_deref(),
                    None,
                    cx,
                );
                if op == "browser.switch_tab" {
                    self.browser_active_tab = ix;
                    self.browser_sync_active();
                    self.browser_control_refresh_surface();
                }
                send(
                    &reply,
                    bridge_ok(
                        &op,
                        json!({
                            "tab": self.bridge_tab_snapshot(ix, cx),
                            "browser": self.bridge_browser_snapshot(cx),
                        }),
                    ),
                );
            }
            "browser.release_tab" => {
                if self.bridge_controlled_tab.as_deref() != Some(tab_id.as_str()) {
                    send(
                        &reply,
                        bridge_err(
                            &op,
                            "TAB_NOT_ACTIVE",
                            "Select this tab for control with browser.activate_tab first. This does not change the visible tab.",
                        ),
                    );
                    return;
                }
                self.browser_control_release_tab(&tab_id, cx);
                send(&reply, bridge_ok(&op, json!({ "browser": self.bridge_browser_snapshot(cx) })));
            }
            "browser.close_tab" => {
                if self.bridge_controlled_tab.as_deref() != Some(tab_id.as_str()) {
                    send(
                        &reply,
                        bridge_err(
                            &op,
                            "TAB_NOT_ACTIVE",
                            "Select this tab for control with browser.activate_tab first. This does not change the visible tab.",
                        ),
                    );
                    return;
                }
                self.bridge_push_pending("close_tab", input, tab_id, reply, 120_000, String::new(), 0, session_id);
            }
            "browser.get_history" => {
                let mut history = bridge_read_ui_records(true);
                if !self.bridge_agent_local_files() {
                    if let Some(arr) = history.as_array_mut() {
                        arr.retain(|e| {
                            !super::browser_view::is_local_file_url(e.get("url").and_then(Value::as_str).unwrap_or(""))
                        });
                    }
                }
                send(&reply, bridge_ok(&op, json!({ "history": history })));
            }
            "browser.get_downloads" => {
                native_download_poll();
                let downloads = native_download_items_value();
                send(&reply, bridge_ok(&op, json!({ "downloads": downloads, "capabilities": native_download_capabilities_value() })));
            }
            "browser.get_device_profiles" => {
                send(
                    &reply,
                    bridge_ok(
                        &op,
                        json!({ "deviceProfiles": [
                            { "profileId": "responsive", "width": 393, "height": 852, "deviceScaleFactor": 2.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-se", "width": 375, "height": 667, "deviceScaleFactor": 2.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-12-pro", "width": 390, "height": 844, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-14-pro", "width": 393, "height": 852, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-14-pro-max", "width": 430, "height": 932, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "pixel-7", "width": 412, "height": 915, "deviceScaleFactor": 2.625, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "galaxy-s20-ultra", "width": 412, "height": 915, "deviceScaleFactor": 3.5, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "ipad-mini", "width": 768, "height": 1024, "deviceScaleFactor": 2.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "ipad-pro-13", "width": 1032, "height": 1376, "deviceScaleFactor": 2.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-duo-outer", "width": 466, "height": 678, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-duo-inner", "width": 669, "height": 951, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-16", "width": 393, "height": 852, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-16-pro", "width": 402, "height": 874, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "iphone-16-pro-max", "width": 440, "height": 956, "deviceScaleFactor": 3.0, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "pixel-8", "width": 412, "height": 915, "deviceScaleFactor": 2.625, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "pixel-9", "width": 412, "height": 924, "deviceScaleFactor": 2.625, "mobile": true, "touch": true, "orientation": "portrait" },
                            { "profileId": "desktop-1280", "width": 1280, "height": 800, "deviceScaleFactor": 1.0, "mobile": false, "touch": false, "orientation": "landscape" },
                            { "profileId": "desktop-1440", "width": 1440, "height": 900, "deviceScaleFactor": 1.0, "mobile": false, "touch": false, "orientation": "landscape" },
                            { "profileId": "desktop-1920", "width": 1920, "height": 1080, "deviceScaleFactor": 1.0, "mobile": false, "touch": false, "orientation": "landscape" },
                        ] }),
                    ),
                );
            }
            "tab.set_device_mode" => {
                send(
                    &reply,
                    bridge_err(&op, "BROWSER_UNAVAILABLE", "device mode emulation is not supported by this client"),
                );
            }
            "tab.get_state" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                send(
                    &reply,
                    bridge_ok(&op, json!({ "tab": self.bridge_tab_snapshot(ix, cx) })),
                );
            }
            "tab.navigate" | "tab.search" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                let raw = if op == "tab.search" {
                    input.get("query").and_then(Value::as_str).unwrap_or("").to_string()
                } else {
                    input.get("url").and_then(Value::as_str).unwrap_or("").to_string()
                };
                if super::browser_view::is_local_file_url(&raw)
                    && !self.bridge_agent_local_files()
                {
                    send(
                        &reply,
                        bridge_err(
                            &op,
                            "NAVIGATION_FAILED",
                            "browser-navigate: local pages need a build with file:// privileges turned off",
                        ),
                    );
                    return;
                }
                match normalize_browser_address(&raw) {
                    Ok(url) => {
                        if let Some(tab) = self.browser_tabs.get_mut(ix) {
                            tab.url = url.clone();
                            tab.generation += 1;
                            tab.title_cache.clear();
                        }
                        if let Some(wv) = self.browser_tabs.get(ix).and_then(|t| t.view.clone()) {
                            wv.update(cx, |wv, _cx| wv.load_url(&url));
                        }
                        if ix == self.browser_active_tab {
                            self.browser_sync_active();
                        }
                        let mut fields = json!({ "tab": self.bridge_tab_snapshot(ix, cx) });
                        if op == "tab.search" {
                            let engine = read_local_json("browser-prefs.json")
                                .get("searchEngine")
                                .and_then(Value::as_str)
                                .unwrap_or("google")
                                .to_string();
                            fields["search"] = json!({ "engine": engine });
                        }
                        send(&reply, bridge_ok(&op, fields));
                    }
                    Err(e) => send(&reply, bridge_err(&op, "NAVIGATION_FAILED", &e)),
                }
            }
            "tab.go_back" | "tab.go_forward" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                let back = op == "tab.go_back";
                let can = self.browser_tabs.get(ix).and_then(|t| t.view.clone()).map(|wv| {
                    let raw = wv.read(cx).raw();
                    if back {
                        raw.can_go_back().unwrap_or(false)
                    } else {
                        raw.can_go_forward().unwrap_or(false)
                    }
                }).unwrap_or(false);
                if !can {
                    let (code, msg) = if back {
                        ("CANNOT_GO_BACK", "Browser tab has no previous history entry.")
                    } else {
                        ("CANNOT_GO_FORWARD", "Browser tab has no next history entry.")
                    };
                    send(&reply, bridge_err(&op, code, msg));
                    return;
                }
                if let Some(tab) = self.browser_tabs.get_mut(ix) {
                    tab.generation += 1;
                }
                if let Some(wv) = self.browser_tabs.get(ix).and_then(|t| t.view.clone()) {
                    wv.update(cx, |wv, _cx| {
                        let _ = if back { wv.back() } else { wv.forward() };
                    });
                }
                send(
                    &reply,
                    bridge_ok(&op, json!({ "tab": self.bridge_tab_snapshot(ix, cx) })),
                );
            }
            "tab.reload" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                if self.browser_tabs.get(ix).map(|t| t.url.is_empty()).unwrap_or(true) {
                    send(
                        &reply,
                        bridge_err(&op, "PAGE_NOT_READY", "Browser tab has no page to reload."),
                    );
                    return;
                }
                let url = self.browser_tabs.get(ix).map(|t| t.url.clone()).unwrap_or_default();
                if let Some(tab) = self.browser_tabs.get_mut(ix) {
                    tab.generation += 1;
                }
                if let Some(wv) = self.browser_tabs.get(ix).and_then(|t| t.view.clone()) {
                    let target = if url.is_empty() { "about:blank".to_string() } else { url };
                    wv.update(cx, |wv, _cx| wv.load_url(&target));
                }
                send(
                    &reply,
                    bridge_ok(&op, json!({ "tab": self.bridge_tab_snapshot(ix, cx) })),
                );
            }
            "tab.stop_loading" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                send(
                    &reply,
                    bridge_ok(&op, json!({ "tab": self.bridge_tab_snapshot(ix, cx) })),
                );
            }
            "tab.wait_for_load" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                if self.browser_tabs.get(ix).map(|t| t.url.is_empty()).unwrap_or(true) {
                    send(&reply, bridge_err(&op, "INTERNAL_ERROR", "Browser tab is not ready."));
                    return;
                }
                let timeout_ms = input.get("timeoutMs").and_then(Value::as_u64).unwrap_or(15_000);
                self.bridge_push_pending("wait_load", input, tab_id.clone(), reply, timeout_ms, String::new(), 0, session_id);
            }
            "page.wait_for" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                let _ = ix;
                let timeout_ms = input.get("timeoutMs").and_then(Value::as_u64).unwrap_or(10_000);
                let stable_for = input.get("stableForMs").and_then(Value::as_u64).unwrap_or(0);
                if stable_for > timeout_ms {
                    send(
                        &reply,
                        bridge_err(&op, "INVALID_REQUEST", "stableForMs cannot exceed timeoutMs."),
                    );
                    return;
                }
                self.bridge_push_pending("wait_for", input, tab_id.clone(), reply, timeout_ms, String::new(), 0, session_id);
            }
            "page.text.snapshot" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                if let Some(cursor) = input.get("cursor").and_then(Value::as_str) {
                    let (snap_id, offset) = match cursor.rsplit_once(':') {
                        Some((s, o)) => (s.to_string(), o.parse::<usize>().unwrap_or(usize::MAX)),
                        None => (cursor.to_string(), usize::MAX),
                    };
                    match self.bridge_text_slice(&snap_id, offset, input.get("maxChars").and_then(Value::as_i64).unwrap_or(12000), &op) {
                        Ok(v) => send(&reply, v),
                        Err((code, msg)) => send(&reply, bridge_err(&op, &code, &msg)),
                    }
                    return;
                }
                let scope = input.get("scope").cloned().unwrap_or(Value::Null);
                let scope_kind = scope
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("viewport")
                    .to_string();
                let selector: Option<String> = if scope_kind == "element" {
                    let snap = scope.get("snapshotId").and_then(Value::as_str).unwrap_or("");
                    let r = scope.get("ref").and_then(Value::as_str).unwrap_or("");
                    match self.bridge_elem_refs.get(snap).and_then(|m| m.get(r)) {
                        Some(sel) => Some(sel.clone()),
                        None => {
                            send(
                                &reply,
                                bridge_err(&op, "STALE_ELEMENT", "Text scope is no longer connected to the captured document."),
                            );
                            return;
                        }
                    }
                } else {
                    None
                };
                let script = bridge_text_script(&scope_kind, selector.as_deref());
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                self.bridge_push_pending("text", input, tab_id.clone(), reply, 30_000, script, 0, session_id);
            }
            "page.elements.snapshot" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                let _ = ix;
                if let Some(cursor) = input.get("cursor").and_then(Value::as_str) {
                    let (snap_id, offset) = match cursor.rsplit_once(':') {
                        Some((s, o)) => (s.to_string(), o.parse::<usize>().unwrap_or(usize::MAX)),
                        None => (cursor.to_string(), usize::MAX),
                    };
                    match self.bridge_elements_slice(&snap_id, offset, input.get("limit").and_then(Value::as_i64).unwrap_or(100).clamp(1, 500) as usize, input.get("maxChars").and_then(Value::as_i64).unwrap_or(8000), &op, cx) {
                        Ok(v) => send(&reply, v),
                        Err((code, msg)) => send(&reply, bridge_err(&op, &code, &msg)),
                    }
                    return;
                }
                let script = bridge_elements_script(&input);
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                self.bridge_push_pending("elements", input, tab_id.clone(), reply, 30_000, script, 250, session_id);
            }
            "page.element.click" | "page.element.hover" | "page.element.fill"
            | "page.element.type_text" | "page.element.press_key"
            | "page.element.select_option" | "page.element.set_checked"
            | "page.element.scroll_into_view" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                let _ = ix;
                let snap_id = input.get("snapshotId").and_then(Value::as_str).unwrap_or("").to_string();
                let elem_ref = input.get("ref").and_then(Value::as_str).unwrap_or("").to_string();
                let selector = match self.bridge_elem_refs.get(&snap_id).and_then(|m| m.get(&elem_ref)) {
                    Some(sel) => sel.clone(),
                    None => {
                        let (code, msg) = if self.bridge_elem_refs.contains_key(&snap_id) {
                            ("STALE_ELEMENT", "The element is no longer connected.")
                        } else {
                            ("STALE_ELEMENT", "The element snapshot is stale.")
                        };
                        send(&reply, bridge_err(&op, code, msg));
                        return;
                    }
                };
                let script = bridge_element_script(&input, &op, &selector);
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                self.bridge_push_pending("element", input, tab_id.clone(), reply, 30_000, script, 150, session_id);
            }
            "page.visual.type_text" | "page.visual.press_key" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                let _ = ix;
                let script = bridge_element_script(&input, &op, "");
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                self.bridge_push_pending("element", input, tab_id.clone(), reply, 30_000, script, 150, session_id);
            }
            "page.visual.snapshot" => {
                let Some(_ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                self.panel_open = true;
                self.panel_page = PanelPage::Browser;
                self.bridge_push_pending("visual_snapshot", input, tab_id.clone(), reply, 30_000, String::new(), 300, session_id);
            }
            "page.visual.crop" => {
                let snap_id = input.get("snapshotId").and_then(Value::as_str).unwrap_or("").to_string();
                match self.bridge_visual_snap_state(&tab_id, &snap_id, &op, input.get("x").and_then(Value::as_f64).unwrap_or(0.0), input.get("y").and_then(Value::as_f64).unwrap_or(0.0)) {
                    Err(e) => send(&reply, e),
                    Ok(_) => {
                        let region = input.get("region").cloned().unwrap_or(Value::Null);
                        let (img_w, img_h) = self
                            .bridge_visual_snaps
                            .get(&tab_id)
                            .map(|r| (r.10, r.11))
                            .unwrap_or((0, 0));
                        let (x, y, w, h) = (
                            region.get("x").and_then(Value::as_f64).unwrap_or(0.0),
                            region.get("y").and_then(Value::as_f64).unwrap_or(0.0),
                            region.get("width").and_then(Value::as_f64).unwrap_or(0.0),
                            region.get("height").and_then(Value::as_f64).unwrap_or(0.0),
                        );
                        if x < 0.0 || y < 0.0 || w <= 0.0 || h <= 0.0 || x + w > img_w as f64 || y + h > img_h as f64 {
                            send(
                                &reply,
                                bridge_err(&op, "COORDINATE_OUT_OF_BOUNDS", "Crop must be entirely inside the source screenshot."),
                            );
                            return;
                        }
                        self.panel_open = true;
                        self.panel_page = PanelPage::Browser;
                        self.bridge_push_pending("visual_crop", input, tab_id.clone(), reply, 30_000, String::new(), 300, session_id);
                    }
                }
            }
            "page.visual.click" | "page.visual.hover" => {
                let snap_id = input.get("snapshotId").and_then(Value::as_str).unwrap_or("").to_string();
                match self.bridge_visual_snap_state(&tab_id, &snap_id, &op, input.get("x").and_then(Value::as_f64).unwrap_or(0.0), input.get("y").and_then(Value::as_f64).unwrap_or(0.0)) {
                    Err(e) => send(&reply, bridge_err(&op, "STALE_SNAPSHOT", "Snapshot is unavailable or belongs to a different document; capture a new screenshot.")),
                    Ok(state) => {
                        let (css_x, css_y) = state;
                        let script = bridge_visual_point_script(&input, &op, css_x, css_y, None);
                        self.panel_open = true;
                        self.panel_page = PanelPage::Browser;
                        let kind = if op == "page.visual.click" { "visual_click" } else { "element" };
                        self.bridge_push_pending(kind, input, tab_id.clone(), reply, 30_000, script, 150, session_id);
                    }
                }
            }
            "page.visual.click_if_interactive" => {
                let snap_id = input.get("snapshotId").and_then(Value::as_str).unwrap_or("").to_string();
                match self.bridge_visual_snap_state(&tab_id, &snap_id, &op, input.get("x").and_then(Value::as_f64).unwrap_or(0.0), input.get("y").and_then(Value::as_f64).unwrap_or(0.0)) {
                    Err(e) => send(&reply, bridge_err(&op, "STALE_SNAPSHOT", "Snapshot is unavailable or belongs to a different document; capture a new screenshot.")),
                    Ok((css_x, css_y)) => {
                        let (scale_x, scale_y) = self
                            .bridge_visual_snaps
                            .get(&tab_id)
                            .map(|r| {
                                let sx = if r.8 > 0.0 { r.10 as f64 / r.8 as f64 } else { r.5 as f64 };
                                let sy = if r.9 > 0.0 { r.11 as f64 / r.9 as f64 } else { r.5 as f64 };
                                (sx, sy)
                            })
                            .unwrap_or((1.0, 1.0));
                        let radius_img = input.get("radius").and_then(Value::as_f64).unwrap_or(48.0);
                        let radius_css = (radius_img / scale_x.max(0.001)) as f64;
                        let elements_snap_id = format!("elements-{}", self.bridge_seq + 1);
                        let script = bridge_visual_probe_script(&input, css_x, css_y, radius_css, scale_x, scale_y, &elements_snap_id);
                        self.panel_open = true;
                        self.panel_page = PanelPage::Browser;
                        self.bridge_push_pending("visual_candidates", input, tab_id.clone(), reply, 30_000, script, 200, session_id);
                    }
                }
            }
            "page.visual.scroll" => {
                let snap_id = input.get("snapshotId").and_then(Value::as_str).unwrap_or("").to_string();
                match self.bridge_visual_snap_state(&tab_id, &snap_id, &op, input.get("x").and_then(Value::as_f64).unwrap_or(0.0), input.get("y").and_then(Value::as_f64).unwrap_or(0.0)) {
                    Err(e) => send(&reply, bridge_err(&op, "STALE_SNAPSHOT", "Snapshot is unavailable or belongs to a different document; capture a new screenshot.")),
                    Ok((css_x, css_y)) => {
                        let scale = self.bridge_win_origin.2 as f64;
                        let dx = input.get("deltaX").and_then(Value::as_f64).unwrap_or(0.0) / scale;
                        let dy = input.get("deltaY").and_then(Value::as_f64).unwrap_or(0.0) / scale;
                        let script = format!(
                            "(function(){{window.scrollBy({dx},{dy});return JSON.stringify({{ok:true}});}})()"
                        );
                        let _ = (css_x, css_y);
                        self.panel_open = true;
                        self.panel_page = PanelPage::Browser;
                        self.bridge_push_pending("element", input, tab_id.clone(), reply, 30_000, script, 150, session_id);
                    }
                }
            }
            "page.visual.drag" | "page.visual.drag_path" => {
                let snap_id = input.get("snapshotId").and_then(Value::as_str).unwrap_or("").to_string();
                match self.bridge_visual_snap_state(&tab_id, &snap_id, &op, input.get("x").and_then(Value::as_f64).unwrap_or(0.0), input.get("y").and_then(Value::as_f64).unwrap_or(0.0)) {
                    Err(e) => send(&reply, bridge_err(&op, "STALE_SNAPSHOT", "Snapshot is unavailable or belongs to a different document; capture a new screenshot.")),
                    Ok(_) => {
                        let (scale_x, scale_y) = self
                            .bridge_visual_snaps
                            .get(&tab_id)
                            .map(|r| {
                                let sx = if r.8 > 0.0 { r.10 as f64 / r.8 as f64 } else { r.5 as f64 };
                                let sy = if r.9 > 0.0 { r.11 as f64 / r.9 as f64 } else { r.5 as f64 };
                                (sx, sy)
                            })
                            .unwrap_or((1.0, 1.0));
                        let to_css = |p: &Value| -> (f64, f64) {
                            (
                                p.get("x").and_then(Value::as_f64).unwrap_or(0.0) / scale_x,
                                p.get("y").and_then(Value::as_f64).unwrap_or(0.0) / scale_y,
                            )
                        };
                        let points: Vec<(f64, f64)> = if op == "page.visual.drag" {
                            let from = input.get("from").cloned().unwrap_or(Value::Null);
                            let to = input.get("to").cloned().unwrap_or(Value::Null);
                            let (x0, y0) = to_css(&from);
                            let (x1, y1) = to_css(&to);
                            (0..=16)
                                .map(|i| {
                                    let t = i as f64 / 16.0;
                                    let r = 1.0 - (1.0 - t).powi(3);
                                    (x0 + (x1 - x0) * r, y0 + (y1 - y0) * r)
                                })
                                .collect()
                        } else {
                            input
                                .get("points")
                                .and_then(Value::as_array)
                                .map(|arr| arr.iter().map(to_css).collect())
                                .unwrap_or_default()
                        };
                        let step_ms: i64 = if op == "page.visual.drag_path" {
                            let moves = points.len().saturating_sub(1).max(1) as i64;
                            let duration = input
                                .get("durationMs")
                                .and_then(Value::as_i64)
                                .unwrap_or_else(|| (moves * 8).min(5000));
                            (duration / moves).max(0)
                        } else {
                            16
                        };
                        let script = bridge_drag_script(&points, step_ms);
                        self.panel_open = true;
                        self.panel_page = PanelPage::Browser;
                        self.bridge_push_pending("element", input, tab_id.clone(), reply, 30_000, script, 150, session_id);
                    }
                }
            }
            "page.dialog.get" => {
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                send(
                    &reply,
                    bridge_ok(
                        &op,
                        json!({ "tab": self.bridge_tab_snapshot(ix, cx), "pendingDialogs": self.browser_pending_dialog_projection(&tab_id) }),
                    ),
                );
            }
            "page.dialog.respond" => {
                let dialog_id = input.get("dialogId").and_then(Value::as_str).unwrap_or("").to_string();
                let accept = input.get("accept").and_then(Value::as_bool).unwrap_or(false);
                let text = input.get("text").and_then(Value::as_str).map(|s| s.to_string());
                let controlled_ok = self.bridge_controlled_tab.as_deref() == Some(tab_id.as_str())
                    && (session_id.is_none()
                        || self.bridge_controlled_session.is_none()
                        || self.bridge_controlled_session == session_id);
                if !controlled_ok {
                    send(
                        &reply,
                        bridge_err(
                            &op,
                            "TAB_NOT_ACTIVE",
                            "Select this tab for control with browser.activate_tab first. This does not change the visible tab.",
                        ),
                    );
                    return;
                }
                let pending = self
                    .browser_dialogs
                    .iter()
                    .find(|d| {
                        d.dialog_id == dialog_id
                            && d.tab_id == tab_id
                            && d.agent_choice.is_none()
                    })
                    .cloned();
                let Some(pending) = pending else {
                    send(
                        &reply,
                        bridge_err(
                            &op,
                            "DIALOG_NOT_FOUND",
                            &format!("Dialog \"{dialog_id}\" is not pending in this tab. Call page.dialog.get for the current dialogs."),
                        ),
                    );
                    return;
                };
                if text.is_some() && pending.kind != "prompt" {
                    send(
                        &reply,
                        bridge_err(&op, "INVALID_REQUEST", "text only applies to prompt dialogs."),
                    );
                    return;
                }
                let settled_text = if accept { text } else { None };
                let outcome = if accept || pending.kind == "alert" {
                    "accepted"
                } else {
                    "dismissed"
                };
                let kind_c = pending.kind.clone();
                self.browser_settle_page_dialog(&dialog_id, accept, true, settled_text, cx);
                let Some(ix) = tab_ix_opt else {
                    send(&reply, bridge_err(&op, "TAB_NOT_FOUND", &format!("Browser tab \"{tab_id}\" does not exist.")));
                    return;
                };
                send(
                    &reply,
                    bridge_ok(
                        &op,
                        json!({
                            "dialog": { "dialogId": dialog_id, "kind": kind_c, "outcome": outcome },
                            "tab": self.bridge_tab_snapshot(ix, cx),
                        }),
                    ),
                );
            }
            _ if op.starts_with("page.visual.") => {
                send(
                    &reply,
                    bridge_err(&op, "BROWSER_UNAVAILABLE", "visual browser operations are not supported by this client"),
                );
            }
            _ => {
                send(&reply, bridge_err(&op, "INVALID_REQUEST", "unsupported browser operation"));
            }
        }
        self.browser_control_reconcile_activities(cx);
    }

    pub fn bridge_capture_tab(
        &self,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> Option<(Vec<u8>, (f32, f32, f32, f32), f32)> {
        let view = self.browser_tabs.get(ix)?.view.clone()?;
        let b = view.read(cx).bounds();
        let w = f32::from(b.size.width);
        let h = f32::from(b.size.height);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let (ox, oy, scale) = self.bridge_win_origin;
        let rx = ox + f32::from(b.origin.x);
        let ry = oy + f32::from(b.origin.y);
        let path = capture_screenshot_region(
            (rx * scale) as i32,
            (ry * scale) as i32,
            (w * scale).max(1.0) as i32,
            (h * scale).max(1.0) as i32,
        )
        .ok()?;
        let bytes = std::fs::read(path).ok()?;
        Some((bytes, (rx, ry, w, h), scale))
    }

    pub fn bridge_capture_visual(
        &mut self,
        pending: &BridgePendingOp,
        cx: &mut Context<Self>,
    ) -> Option<Value> {
        let op = pending
            .input
            .get("operation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let ix = self.bridge_find_tab(&pending.tab_id)?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if pending.kind == "visual_snapshot" {
            let (bytes, rect, scale) = self.bridge_capture_tab(ix, cx)?;
            let snap_id = format!("visual-{}", pending.seq);
            let generation = self.browser_tabs.get(ix).map(|t| t.generation).unwrap_or(0);
            self.bridge_visual_snaps.insert(
                pending.tab_id.clone(),
                (
                    snap_id.clone(),
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    scale,
                    generation,
                    now_ms,
                    rect.2,
                    rect.3,
                    (rect.2 * scale) as i64,
                    (rect.3 * scale) as i64,
                ),
            );
            Some(bridge_ok(
                &op,
                json!({
                    "visual": {
                        "snapshotId": snap_id,
                        "mimeType": "image/png",
                        "data": base64_encode(&bytes),
                        "width": (rect.2 * scale) as i64,
                        "height": (rect.3 * scale) as i64,
                        "deviceScaleFactor": scale,
                        "viewport": { "width": rect.2, "height": rect.3 },
                    },
                    "tab": self.bridge_tab_snapshot(ix, cx),
                }),
            ))
        } else {
            let (snap_id, ox, oy, _w, _h, snap_scale, _gen, captured_at, ..) = self
                .bridge_visual_snaps
                .get(&pending.tab_id)?
                .clone();
            let region = pending.input.get("region")?.clone();
            let rx = region.get("x")?.as_f64()? as f32;
            let ry = region.get("y")?.as_f64()? as f32;
            let rw = region.get("width")?.as_f64()? as f32;
            let rh = region.get("height")?.as_f64()? as f32;
            let scale = self.bridge_win_origin.2;
            let sx = ox + rx / snap_scale;
            let sy = oy + ry / snap_scale;
            let sw = (rw / snap_scale).max(1.0);
            let sh = (rh / snap_scale).max(1.0);
            let path = capture_screenshot_region(
                (sx * scale) as i32,
                (sy * scale) as i32,
                (sw * scale).max(1.0) as i32,
                (sh * scale).max(1.0) as i32,
            )
            .ok()?;
            let bytes = std::fs::read(path).ok()?;
            Some(bridge_ok(
                &op,
                json!({
                    "crop": {
                        "sourceSnapshotId": snap_id,
                        "capturedAt": captured_at,
                        "region": region,
                        "mimeType": "image/png",
                        "data": base64_encode(&bytes),
                        "width": rw as i64,
                        "height": rh as i64,
                    },
                    "tab": self.bridge_tab_snapshot(ix, cx),
                }),
            ))
        }
    }

    pub fn bridge_drain(&mut self, cx: &mut Context<Self>) {
        self.browser_overlay_drain(cx);
        if let Some((new_chat, workspace)) = self.pending_launch.take() {
            self.pending_launch = None;
            if let Some(root) = workspace {
                self.settings_act(
                    "workspaces",
                    "POST",
                    "/api/v1/workspaces".into(),
                    Some(json!({ "root": root })),
                    cx,
                );
            }
            if new_chat {
                let req = self.new_session_worktree_request();
                let _ = self
                    .cmd_tx
                    .send(UiCmd::NewSession(self.swarm_on, self.tower_on, req));
            }
        }
        if let Some(link) = self.pending_deep_link.clone() {
            match parse_deep_link(&link) {
                Some(DeepLinkAction::OpenSession(id)) => {
                    if !self.sessions.is_empty() {
                        self.pending_deep_link = None;
                        if self.sessions.iter().any(|s| s.id == id) {
                            self.open_session(id, cx);
                        } else {
                            self.status = "深链指向的会话不存在".into();
                        }
                    }
                }
                Some(DeepLinkAction::OpenSettings(tab)) => {
                    self.pending_deep_link = None;
                    self.open_panel_page(PanelPage::Settings, cx);
                    self.settings_section = tab;
                    cx.notify();
                }
                Some(DeepLinkAction::OpenWorkspace(root)) => {
                    self.pending_deep_link = None;
                    self.settings_act(
                        "workspaces",
                        "POST",
                        "/api/v1/workspaces".into(),
                        Some(json!({ "root": root })),
                        cx,
                    );
                }
                Some(DeepLinkAction::AuthSuccess) => {
                    self.pending_deep_link = None;
                    self.poll_login_now(cx);
                    let _ = self.cmd_tx.send(UiCmd::FetchUserInfo);
                    self.status = "登录成功".into();
                    cx.notify();
                }
                None => {
                    self.pending_deep_link = None;
                }
            }
        }
        let cur_scope = self.selected.clone().unwrap_or_default();
        if cur_scope != self.draft_scope_seen {
            let old_scope = self.draft_scope_seen.clone();
            let old_text = self.input.read(cx).value().to_string();
            if !old_text.trim().is_empty()
                || !self.pending_attachments.is_empty()
                || !self.pending_skills.is_empty()
                || !self.pending_inline_pills.is_empty()
            {
                self.input_drafts.insert(
                    old_scope,
                    (
                        old_text,
                        std::mem::take(&mut self.pending_attachments),
                        std::mem::take(&mut self.pending_skills),
                        std::mem::take(&mut self.pending_inline_pills),
                    ),
                );
            } else {
                self.pending_attachments.clear();
                self.pending_skills.clear();
                self.pending_inline_pills.clear();
            }
            self.draft_scope_seen = cur_scope.clone();
            if let Some((text, atts, skills, pills)) = self.input_drafts.remove(&cur_scope) {
                self.pending_attachments = atts;
                self.pending_skills = skills;
                self.pending_inline_pills = pills;
                self.agent_prefill_pending.push((self.input.clone(), text));
            }
            self.input_history_idx = None;
            self.input_history_draft = None;
            self.esc_armed_until = None;
        }
        let mut results: Vec<(u64, String)> = Vec::new();
        while let Ok(item) = self.bridge_eval_rx.try_recv() {
            results.push(item);
        }
        let mut pendings = std::mem::take(&mut self.bridge_pending);
        let mut keep: Vec<BridgePendingOp> = Vec::new();
        let mut poll_actions: Vec<(u64, usize, String)> = Vec::new();
        for mut p in pendings.drain(..) {
            if p.kind == "create_tab" || p.kind == "close_tab" {
                keep.push(p);
                continue;
            }
            if let Some(eseq) = p.eval_outstanding {
                if let Some((_, res)) = results.iter().find(|(s, _)| *s == eseq) {
                    match self.bridge_complete_js(&mut p, res, cx) {
                        Some(v) => {
                            let _ = p.reply.send(v);
                        }
                        None => {
                            p.eval_outstanding = None;
                            p.last_poll = std::time::Instant::now();
                            keep.push(p);
                        }
                    }
                    continue;
                }
                if p.last_poll.elapsed() > std::time::Duration::from_secs(10) {
                    let op = p.input.get("operation").and_then(Value::as_str).unwrap_or("").to_string();
                    let _ = p.reply.send(bridge_err(&op, "BROWSER_UNAVAILABLE", "page evaluation timed out"));
                    continue;
                }
                keep.push(p);
                continue;
            }
            if p.kind == "visual_snapshot" || p.kind == "visual_crop" {
                if std::time::Instant::now() >= p.not_before {
                    match self.bridge_capture_visual(&p, cx) {
                        Some(v) => {
                            let _ = p.reply.send(v);
                            continue;
                        }
                        None => {
                            if std::time::Instant::now() >= p.deadline {
                                let op = p.input.get("operation").and_then(Value::as_str).unwrap_or("").to_string();
                                let _ = p.reply.send(bridge_err(&op, "BROWSER_UNAVAILABLE", "webview not laid out"));
                                continue;
                            }
                        }
                    }
                }
                keep.push(p);
                continue;
            }
            if std::time::Instant::now() >= p.deadline {
                let op = p.input.get("operation").and_then(Value::as_str).unwrap_or("").to_string();
                if p.kind == "wait_load" {
                    match self.bridge_find_tab(&p.tab_id) {
                        Some(ix) => {
                            let _ = p.reply.send(bridge_ok(&op, json!({ "tab": self.bridge_tab_snapshot(ix, cx) })));
                        }
                        None => {
                            let _ = p.reply.send(bridge_err(&op, "TAB_NOT_FOUND", "tab not found"));
                        }
                    }
                } else {
                    let _ = p.reply.send(bridge_err(&op, "WAIT_TIMEOUT", "timed out waiting for condition"));
                }
                continue;
            }
            if std::time::Instant::now() >= p.not_before {
                let due = match p.kind.as_str() {
                    "wait_load" | "wait_for" => {
                        p.last_poll.elapsed() >= std::time::Duration::from_millis(120)
                    }
                    _ => true,
                };
                if due {
                    if let Some(ix) = self.bridge_find_tab(&p.tab_id) {
                        let gen = self.browser_tabs.get(ix).map(|t| t.generation).unwrap_or(0);
                        if p.kind == "wait_for" {
                            p.extra = json!({ "gen": gen });
                        }
                        let script = match p.kind.as_str() {
                            "wait_load" => bridge_ready_script(),
                            "wait_for" => bridge_wait_script(
                                p.input.get("condition").cloned().unwrap_or(Value::Null),
                            ),
                            _ => p.script.clone(),
                        };
                        if !script.is_empty() {
                            poll_actions.push((p.seq, ix, script));
                        }
                    } else if p.kind == "wait_for" {
                        let cond_kind = p
                            .input
                            .get("condition")
                            .and_then(|c| c.get("kind"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !cond_kind.is_empty() {
                            p.last_evidence = json!({ "kind": cond_kind, "value": "Page is unavailable." });
                        }
                    }
                }
            }
            keep.push(p);
        }
        self.bridge_pending = keep;
        for (seq, ix, script) in poll_actions {
            self.bridge_issue_eval(seq, ix, script, cx);
        }
        while let Ok(req) = self.bridge_req_rx.try_recv() {
            self.bridge_execute(req.input, req.session_id, req.reply, cx);
        }
        cx.notify();
    }

    pub fn bridge_process_deferred(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bridge_pending.is_empty() {
            return;
        }
        let mut pendings = std::mem::take(&mut self.bridge_pending);
        let mut keep: Vec<BridgePendingOp> = Vec::new();
        for p in pendings.drain(..) {
            match p.kind.as_str() {
                "create_tab" => {
                    self.browser_new_tab(window, cx);
                    let ix = self.browser_active_tab;
                    let new_tab_id = self.browser_tabs.get(ix).map(|tab| tab.id.clone());
                    if let Some(new_tab_id) = new_tab_id {
                        self.browser_control_control_tab(
                            &new_tab_id,
                            p.session_id.as_deref(),
                            None,
                            cx,
                        );
                    }
                    let query = p.input.get("query").and_then(Value::as_str).map(|s| s.to_string());
                    let target = p
                        .input
                        .get("url")
                        .and_then(Value::as_str)
                        .map(|s| s.to_string())
                        .or_else(|| query.clone());
                    if let Some(t) = target {
                        if let Ok(url) = normalize_browser_address(&t) {
                            if let Some(tab) = self.browser_tabs.get_mut(ix) {
                                tab.url = url.clone();
                                tab.generation += 1;
                                tab.title_cache.clear();
                            }
                            if let Some(wv) = self.browser_tabs.get(ix).and_then(|tab| tab.view.clone()) {
                                wv.update(cx, |wv, _cx| wv.load_url(&url));
                            }
                            self.browser_sync_active();
                        }
                    }
                    let op = p.input.get("operation").and_then(Value::as_str).unwrap_or("browser.create_tab").to_string();
                    let tab_count = self.browser_tabs.len();
                    let mut notices: Vec<String> = vec![
                        "<system-reminder>You can later use browser.close_tab to close unused browser tabs that you created yourself. Do not close tabs created by the user or any other source.</system-reminder>".to_string(),
                    ];
                    if tab_count > 5 {
                        notices.push(format!("<system-reminder>There are {tab_count} open browser tabs. Consider closing unused tabs that you created yourself with browser.close_tab. Do not close tabs created by the user or any other source.</system-reminder>"));
                    }
                    if tab_count > 10 {
                        notices.push(format!("<system-reminder>There are {tab_count} open browser tabs. Inform the user that more than ten tabs make the right sidebar crowded. Consider closing unused tabs that you created yourself with browser.close_tab. Do not close tabs created by the user or any other source.</system-reminder>"));
                    }
                    let mut fields = json!({
                        "browser": self.bridge_browser_snapshot(cx),
                        "tab": self.bridge_tab_snapshot(ix, cx),
                        "notices": notices,
                    });
                    if query.is_some() {
                        let engine = read_local_json("browser-prefs.json")
                            .get("searchEngine")
                            .and_then(Value::as_str)
                            .unwrap_or("google")
                            .to_string();
                        fields["search"] = json!({ "engine": engine });
                    }
                    let _ = p.reply.send(bridge_ok(&op, fields));
                }
                "close_tab" => {
                    let tab_id = p.input.get("tabId").and_then(Value::as_str).unwrap_or("").to_string();
                    if let Some(ix) = self.bridge_find_tab(&tab_id) {
                        self.browser_close_tab(ix, window, cx);
                    }
                    if self.bridge_controlled_tab.as_deref() == Some(tab_id.as_str()) {
                        self.bridge_controlled_tab = None;
                        self.bridge_controlled_session = None;
                    }
                    let op = p.input.get("operation").and_then(Value::as_str).unwrap_or("browser.close_tab").to_string();
                    let _ = p.reply.send(bridge_ok(
                        &op,
                        json!({ "browser": self.bridge_browser_snapshot(cx) }),
                    ));
                }
                _ => keep.push(p),
            }
        }
        self.bridge_pending = keep;
    }
}
