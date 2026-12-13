mod client;
pub mod js;
pub mod port;
mod utf16;
mod wire;

use napi_derive::napi;
use serde_json::Value;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

#[allow(dead_code)]
fn run<T>(f: impl FnOnce() -> Result<T, String>) -> napi::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

/// `applyConversationFrame`.
#[napi(js_name = "applyConversationFrame")]
pub fn apply_conversation_frame(view: String, frame: String) -> napi::Result<String> {
    run(move || {
        let view = crate::js::from_json(&view)?;
        let frame = crate::js::from_json(&frame)?;
        let out = port::apply_conversation_frame(view, frame)?;
        crate::js::to_json(&out)
    })
}

/// `mergeLatestPage`.
#[napi(js_name = "mergeLatestPage")]
pub fn merge_latest_page(view: String, page: String) -> napi::Result<String> {
    run(move || {
        let view = crate::js::from_json(&view)?;
        let page = crate::js::from_json(&page)?;
        let out = port::merge_latest_page(view, page)?;
        crate::js::to_json(&out)
    })
}

/// `prependOlderPage`.
#[napi(js_name = "prependOlderPage")]
pub fn prepend_older_page(view: String, page: String) -> napi::Result<String> {
    run(move || {
        let view = crate::js::from_json(&view)?;
        let page = crate::js::from_json(&page)?;
        let out = port::prepend_older_page(view, page)?;
        crate::js::to_json(&out)
    })
}

/// `undoableOpener`.
#[napi(js_name = "undoableOpener")]
pub fn undoable_opener(turn: String) -> napi::Result<String> {
    run(move || {
        let turn = crate::js::from_json(&turn)?;
        let out = port::undoable_opener(turn)?;
        crate::js::to_json(&out)
    })
}

/// `turnResult`.
#[napi(js_name = "turnResult")]
pub fn turn_result(turn: String) -> napi::Result<String> {
    run(move || {
        let turn = crate::js::from_json(&turn)?;
        let out = port::turn_result(turn)?;
        Ok(out)
    })
}

/// `findPromptMessage`.
#[napi(js_name = "findPromptMessage")]
pub fn find_prompt_message(turns: String, prompt_id: String) -> napi::Result<String> {
    run(move || {
        let turns = crate::js::from_json(&turns)?;
        let out = port::find_prompt_message(turns, prompt_id)?;
        crate::js::to_json(&out)
    })
}

// ---- the binary wire ------------------------------------------------------------------------

type WireBuffers = (
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint32Array,
);

thread_local! {
    static WIRE: std::cell::RefCell<Option<WireBuffers>> = const { std::cell::RefCell::new(None) };
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers the argument, result and argument-length buffers `index.cjs` uses.
///
/// Contract for the `unsafe` slice access below: the generated `index.cjs` keeps the registered
/// buffers alive for the module's lifetime, never detaches/transfers/resizes their ArrayBuffers,
/// and every native call is synchronous, so no JS can run (and relocate/detach a buffer) between
/// registering a buffer and using the cached slice.
#[allow(unsafe_code)]
#[napi(js_name = "rustAnythingWireInit")]
pub fn rust_anything_wire_init(
    input: napi::bindgen_prelude::Uint8Array,
    output: napi::bindgen_prelude::Uint8Array,
    mut len: napi::bindgen_prelude::Uint32Array,
) {
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        if let Some((_, _, old)) = w.as_mut() {
            // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
            let old = unsafe { old.as_mut() };
            if let Some(owner) = old.get_mut(1) {
                *owner = 0;
            }
        }
        // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
        if let Some(owner) = unsafe { len.as_mut() }.get_mut(1) {
            *owner = 1;
        }
        *w = Some((input, output, len));
    });
}

/// Copies a result that did not fit into the (now larger) result buffer.
/// If it still does not fit, the pending bytes are kept and the negated needed
/// size is returned instead of silently truncating.
#[allow(unsafe_code)]
#[napi(js_name = "rustAnythingWireFlush")]
pub fn rust_anything_wire_flush() -> f64 {
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((_, output, _)) = w.as_mut() else {
            return -1.0;
        };
        let pending_len = PENDING.with(|p| p.borrow().len());
        if pending_len > output.len() {
            return -(pending_len as f64);
        }
        let bytes = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
        // SAFETY: synchronous call; see the contract on `rust_anything_wire_init`.
        let out = unsafe { output.as_mut() };
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        n as f64
    })
}

/// Reads the argument bytes (`wLen[0]` of them), runs `f`, and writes its result; a negative
/// return is the size of a result that did not fit, kept for `rustAnythingWireFlush`.
#[allow(unsafe_code)]
fn wire_io(
    f: impl FnOnce(&mut wire::Reader, &mut wire::Writer) -> Result<(), String>,
) -> napi::Result<f64> {
    WIRE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some((input, output, len)) = guard.as_mut() else {
            return Err(napi::Error::from_reason(
                "rust-anything: the wire buffers are not registered",
            ));
        };
        let len = (len.first().copied().unwrap_or(0) as usize).min(input.len());
        let mut w = wire::Writer(SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut())));
        w.0.clear();
        let result = run(|| f(&mut wire::Reader::new(&input[..len]), &mut w));
        let keep = |w: wire::Writer| SCRATCH.with(|s| *s.borrow_mut() = w.0);
        match result {
            // A result of another shape than the TS type: JS runs the call through JSON.
            Err(e) if e.reason.starts_with(wire::MISMATCH) => {
                keep(w);
                return Ok(f64::NAN);
            }
            Err(e) => {
                keep(w);
                let mut m = wire::Writer::default();
                m.string16(&e.reason);
                // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
                let out = unsafe { output.as_mut() };
                if m.0.len() > out.len() {
                    return Err(e);
                }
                out[..m.0.len()].copy_from_slice(&m.0);
                return Ok(f64::INFINITY);
            }
            Ok(()) => {}
        }
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = w.0.len();
        if n > out.len() {
            PENDING.with(|p| *p.borrow_mut() = w.0);
            return Ok(-(n as f64));
        }
        out[..n].copy_from_slice(&w.0);
        keep(w);
        Ok(n as f64)
    })
}

static S_APPLY_CONVERSATION_FRAME_0: wire::Schema = wire::Schema::Dyn;
static S_APPLY_CONVERSATION_FRAME_1: wire::Schema = wire::Schema::Dyn;
static S_APPLY_CONVERSATION_FRAME_OUT: wire::Schema = wire::Schema::OptJs(&wire::Schema::Obj(&[
    (
        "turns",
        wire::Schema::List(&wire::Schema::Obj(&[(
            "items",
            wire::Schema::List(&wire::Schema::Dyn),
        )])),
    ),
    ("hasMore", wire::Schema::Bool),
]));

/// `applyConversationFrame` over the binary wire.
#[napi(js_name = "applyConversationFrameWire")]
pub fn apply_conversation_frame_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let view: serde_json::Value = wire::read_value(r, &S_APPLY_CONVERSATION_FRAME_0)?;
        let frame: serde_json::Value = wire::read_value(r, &S_APPLY_CONVERSATION_FRAME_1)?;
        let out = &port::apply_conversation_frame(view, frame)?;
        wire::write_value(w, out, &S_APPLY_CONVERSATION_FRAME_OUT)?;
        Ok(())
    })
}

static S_MERGE_LATEST_PAGE_0: wire::Schema = wire::Schema::Dyn;
static S_MERGE_LATEST_PAGE_1: wire::Schema = wire::Schema::Dyn;
static S_MERGE_LATEST_PAGE_OUT: wire::Schema = wire::Schema::Obj(&[
    (
        "turns",
        wire::Schema::List(&wire::Schema::Obj(&[(
            "items",
            wire::Schema::List(&wire::Schema::Dyn),
        )])),
    ),
    ("hasMore", wire::Schema::Bool),
]);

/// `mergeLatestPage` over the binary wire.
#[napi(js_name = "mergeLatestPageWire")]
pub fn merge_latest_page_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let view: serde_json::Value = wire::read_value(r, &S_MERGE_LATEST_PAGE_0)?;
        let page: serde_json::Value = wire::read_value(r, &S_MERGE_LATEST_PAGE_1)?;
        let out = &port::merge_latest_page(view, page)?;
        wire::write_value(w, out, &S_MERGE_LATEST_PAGE_OUT)?;
        Ok(())
    })
}

static S_PREPEND_OLDER_PAGE_0: wire::Schema = wire::Schema::Dyn;
static S_PREPEND_OLDER_PAGE_1: wire::Schema = wire::Schema::Dyn;
static S_PREPEND_OLDER_PAGE_OUT: wire::Schema = wire::Schema::Obj(&[
    (
        "turns",
        wire::Schema::List(&wire::Schema::Obj(&[(
            "items",
            wire::Schema::List(&wire::Schema::Dyn),
        )])),
    ),
    ("hasMore", wire::Schema::Bool),
]);

/// `prependOlderPage` over the binary wire.
#[napi(js_name = "prependOlderPageWire")]
pub fn prepend_older_page_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let view: serde_json::Value = wire::read_value(r, &S_PREPEND_OLDER_PAGE_0)?;
        let page: serde_json::Value = wire::read_value(r, &S_PREPEND_OLDER_PAGE_1)?;
        let out = &port::prepend_older_page(view, page)?;
        wire::write_value(w, out, &S_PREPEND_OLDER_PAGE_OUT)?;
        Ok(())
    })
}

static S_UNDOABLE_OPENER_0: wire::Schema = wire::Schema::Dyn;
static S_UNDOABLE_OPENER_OUT: wire::Schema = wire::Schema::OptJs(&wire::Schema::Obj(&[
    ("type", wire::Schema::Str16),
    ("prompt_ids", wire::Schema::List(&wire::Schema::Str16)),
    ("placement", wire::Schema::Str16),
    ("origin", wire::Schema::Dyn),
    ("text", wire::Schema::Str16),
    (
        "attachments",
        wire::Schema::List(&wire::Schema::Obj(&[
            ("kind", wire::Schema::Str16),
            ("file_id", wire::Schema::OptJs(&wire::Schema::Str16)),
            ("url", wire::Schema::OptJs(&wire::Schema::Str16)),
            ("name", wire::Schema::OptJs(&wire::Schema::Str16)),
            ("media_type", wire::Schema::OptJs(&wire::Schema::Str16)),
            ("size", wire::Schema::OptJs(&wire::Schema::Num)),
            ("ordinal", wire::Schema::Num),
        ])),
    ),
    (
        "skills",
        wire::Schema::List(&wire::Schema::Obj(&[
            ("name", wire::Schema::Str16),
            ("path", wire::Schema::OptJs(&wire::Schema::Str16)),
            ("args", wire::Schema::OptJs(&wire::Schema::Str16)),
        ])),
    ),
    ("metadata", wire::Schema::Dyn),
]));

/// `undoableOpener` over the binary wire.
#[napi(js_name = "undoableOpenerWire")]
pub fn undoable_opener_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let turn: serde_json::Value = wire::read_value(r, &S_UNDOABLE_OPENER_0)?;
        let out = &port::undoable_opener(turn)?;
        match out {
            Some(x0) => {
                w.tag(1);
                wire::write_value(w, x0, S_UNDOABLE_OPENER_OUT.inner())?;
            }
            None => w.tag(0),
        }
        Ok(())
    })
}

static S_TURN_RESULT_0: wire::Schema = wire::Schema::Dyn;

/// `turnResult` over the binary wire.
#[napi(js_name = "turnResultWire")]
pub fn turn_result_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let turn: serde_json::Value = wire::read_value(r, &S_TURN_RESULT_0)?;
        let out = &port::turn_result(turn)?;
        w.string16(out);
        Ok(())
    })
}

static S_FIND_PROMPT_MESSAGE_0: wire::Schema = wire::Schema::Dyn;
static S_FIND_PROMPT_MESSAGE_OUT: wire::Schema = wire::Schema::OptJs(&wire::Schema::Obj(&[
    (
        "turn",
        wire::Schema::Obj(&[("items", wire::Schema::List(&wire::Schema::Dyn))]),
    ),
    (
        "item",
        wire::Schema::Obj(&[
            ("type", wire::Schema::Str16),
            ("prompt_ids", wire::Schema::List(&wire::Schema::Str16)),
            ("placement", wire::Schema::Str16),
            ("origin", wire::Schema::Dyn),
            ("text", wire::Schema::Str16),
            (
                "attachments",
                wire::Schema::List(&wire::Schema::Obj(&[
                    ("kind", wire::Schema::Dyn),
                    ("file_id", wire::Schema::Dyn),
                    ("url", wire::Schema::Dyn),
                    ("name", wire::Schema::Dyn),
                    ("media_type", wire::Schema::Dyn),
                    ("size", wire::Schema::Dyn),
                    ("ordinal", wire::Schema::Dyn),
                ])),
            ),
            (
                "skills",
                wire::Schema::List(&wire::Schema::Obj(&[
                    ("name", wire::Schema::Dyn),
                    ("path", wire::Schema::Dyn),
                    ("args", wire::Schema::Dyn),
                ])),
            ),
            ("metadata", wire::Schema::Dyn),
        ]),
    ),
]));

/// `findPromptMessage` over the binary wire.
#[napi(js_name = "findPromptMessageWire")]
pub fn find_prompt_message_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let turns: serde_json::Value = wire::read_value(r, &S_FIND_PROMPT_MESSAGE_0)?;
        let prompt_units = r.units()?;
        let out = &port::find_prompt_message_units(turns, &prompt_units)?;
        match out {
            Some(x0) => {
                w.tag(1);
                wire::write_value(w, x0, S_FIND_PROMPT_MESSAGE_OUT.inner())?;
            }
            None => w.tag(0),
        }
        Ok(())
    })
}

/// `EMPTY_CONVERSATION`.
#[napi(js_name = "emptyConversation")]
pub fn empty_conversation() -> napi::Result<String> {
    run(|| crate::js::to_json(&port::empty_conversation()))
}

/// `CONVERSATION_FRAME_TYPES` as a plain list (JS wraps it in a Set).
#[napi(js_name = "conversationFrameTypes")]
pub fn conversation_frame_types() -> Vec<String> {
    port::CONVERSATION_FRAME_TYPES
        .iter()
        .map(|s| s.to_string())
        .collect()
}

// ---- client projection bindings (hand-written; see PORTING.md) ------------

fn client_options(text: &str) -> Result<client::ProjectionOptions, String> {
    let v: Value = crate::js::from_json(text)?;
    let obj = v
        .as_object()
        .ok_or_else(|| "TypeError: options is not an object".to_string())?;
    let session_id = obj
        .get("sessionId")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    let mut file_urls = std::collections::HashMap::new();
    if let Some(map) = obj.get("fileUrls").and_then(Value::as_object) {
        for (k, val) in map {
            file_urls.insert(k.encode_utf16().collect::<Vec<u16>>(), val.clone());
        }
    }
    let mut session_media_urls = std::collections::HashMap::new();
    if let Some(map) = obj.get("sessionMediaUrls").and_then(Value::as_object) {
        for (k, val) in map {
            if let Some((sid, fid)) = k.split_once('\u{0}') {
                session_media_urls.insert(
                    (
                        sid.encode_utf16().collect::<Vec<u16>>(),
                        fid.encode_utf16().collect::<Vec<u16>>(),
                    ),
                    val.clone(),
                );
            }
        }
    }
    Ok(client::ProjectionOptions {
        session_id,
        file_urls,
        session_media_urls,
        file_url_token: obj
            .get("fileUrlToken")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        session_media_token: obj
            .get("sessionMediaToken")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        has_file_url: obj
            .get("hasFileUrl")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        has_session_media_url: obj
            .get("hasSessionMediaUrl")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn opt_to_json(out: Option<Value>) -> Result<String, String> {
    match out {
        Some(v) => crate::js::to_json(&v),
        None => Ok("{\"$undefined\":true}".to_string()),
    }
}

fn array_of<'a>(v: &'a Value, what: &str) -> Result<&'a Vec<Value>, String> {
    v.as_array()
        .ok_or_else(|| format!("TypeError: {what} is not an array"))
}

fn opt_value(v: Value) -> Option<Value> {
    if crate::js::is_undefined(&v) {
        None
    } else {
        Some(v)
    }
}

fn string_lines(v: &Value) -> Result<Option<Vec<Vec<u16>>>, String> {
    if crate::js::is_undefined(v) || v.is_null() {
        return Ok(None);
    }
    let arr = array_of(v, "output")?;
    let mut out = Vec::with_capacity(arr.len());
    for el in arr {
        out.push(
            crate::js::string_units(el)
                .ok_or_else(|| "TypeError: output line is not a string".to_string())?,
        );
    }
    Ok(Some(out))
}

/// Drains.
#[napi(js_name = "conversationToTurns")]
pub fn conversation_to_turns(
    turns: String,
    options: String,
    now_iso: String,
) -> napi::Result<String> {
    run(move || {
        let turns_v: Value = crate::js::from_json(&turns)?;
        let opts = client_options(&options)?;
        let out = client::conversation_to_turns(array_of(&turns_v, "turns")?, &opts, &now_iso)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "pendingPromptTurn")]
pub fn pending_prompt_turn(
    message: String,
    no: f64,
    options: String,
) -> napi::Result<String> {
    run(move || {
        let message_v: Value = crate::js::from_json(&message)?;
        let opts = client_options(&options)?;
        let out = client::pending_prompt_turn(&message_v, no as i64, &opts)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "conversationTurnError")]
pub fn conversation_turn_error(turn: String) -> napi::Result<String> {
    run(move || {
        let turn_v: Value = crate::js::from_json(&turn)?;
        opt_to_json(client::conversation_turn_error(opt_value(turn_v).as_ref())?)
    })
}

/// Drains.
#[napi(js_name = "conversationTurnRetry")]
pub fn conversation_turn_retry(turn: String) -> napi::Result<String> {
    run(move || {
        let turn_v: Value = crate::js::from_json(&turn)?;
        opt_to_json(client::conversation_turn_retry(opt_value(turn_v).as_ref())?)
    })
}

/// Drains.
#[napi(js_name = "sessionPlansOf")]
pub fn session_plans_of(turns: String) -> napi::Result<String> {
    run(move || {
        let turns_v: Value = crate::js::from_json(&turns)?;
        let out = client::session_plans_of(array_of(&turns_v, "turns")?)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "normalizeToolMedia")]
pub fn normalize_tool_media(
    tool_name: String,
    output: String,
    session_id: String,
    options: String,
) -> napi::Result<String> {
    run(move || {
        let name_v: Value = crate::js::from_json(&tool_name)?;
        let output_v: Value = crate::js::from_json(&output)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let opts = client_options(&options)?;
        opt_to_json(client::normalize_tool_media(
            &name_v,
            &output_v,
            opt_value(sid_v).as_ref(),
            &opts,
        ))
    })
}

/// Drains.
#[napi(js_name = "withReadMediaDetails")]
pub fn with_read_media_details(
    tool_name: String,
    media: String,
    output: String,
    note: String,
) -> napi::Result<String> {
    run(move || {
        let name_v: Value = crate::js::from_json(&tool_name)?;
        let media_v: Value = crate::js::from_json(&media)?;
        let output_v: Value = crate::js::from_json(&output)?;
        let note_v: Value = crate::js::from_json(&note)?;
        let note_owned = opt_value(note_v);
        opt_to_json(client::with_read_media_details(
            &name_v,
            opt_value(media_v),
            &output_v,
            note_owned.as_ref(),
        ))
    })
}

/// Drains.
#[napi(js_name = "toolResultText")]
pub fn tool_result_text(output: String) -> napi::Result<String> {
    run(move || {
        let output_v: Value = crate::js::from_json(&output)?;
        opt_to_json(client::tool_result_text(&output_v))
    })
}

/// Drains.
#[napi(js_name = "normalizeToolOutput")]
pub fn normalize_tool_output(output: String) -> napi::Result<String> {
    run(move || {
        let output_v: Value = crate::js::from_json(&output)?;
        let owned = opt_value(output_v);
        opt_to_json(client::normalize_tool_output(owned.as_ref())?)
    })
}

/// Drains.
#[napi(js_name = "agentIdFromOutput")]
pub fn agent_id_from_output(tool_name: String, output: String) -> napi::Result<String> {
    run(move || {
        let name_v: Value = crate::js::from_json(&tool_name)?;
        let output_v: Value = crate::js::from_json(&output)?;
        let lines = string_lines(&output_v)?;
        opt_to_json(client::agent_id_from_output(&name_v, lines.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "toAgentMember")]
pub fn to_agent_member(task: String, recovered_command: String) -> napi::Result<String> {
    run(move || {
        let task_v: Value = crate::js::from_json(&task)?;
        let recovered_v: Value = crate::js::from_json(&recovered_command)?;
        let recovered = opt_value(recovered_v);
        let out = client::to_agent_member(&task_v, recovered.as_ref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "buildApprovalBlock")]
pub fn build_approval_block(a: String) -> napi::Result<String> {
    run(move || {
        let a_v: Value = crate::js::from_json(&a)?;
        let out = client::build_approval_block(&a_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "parsePlanSavedPath")]
pub fn parse_plan_saved_path(output: String) -> napi::Result<String> {
    run(move || {
        let output_v: Value = crate::js::from_json(&output)?;
        let lines = string_lines(&output_v)?;
        opt_to_json(client::parse_plan_saved_path(lines.as_deref()))
    })
}

/// Drains.
#[napi(js_name = "mcpAuthCardOf")]
pub fn mcp_auth_card_of(item: String) -> napi::Result<String> {
    run(move || {
        let item_v: Value = crate::js::from_json(&item)?;
        opt_to_json(client::mcp_auth_card_of(&item_v)?)
    })
}

/// Drains.
#[napi(js_name = "isMcpAuthorizationUrl")]
pub fn is_mcp_authorization_url(value: String) -> bool {
    let units: Vec<u16> = value.encode_utf16().collect();
    client::is_mcp_authorization_url(&units)
}

/// Drains.
#[napi(js_name = "normalizeToolName")]
pub fn normalize_tool_name(name: String) -> String {
    client::normalize_tool_name(&name)
}

/// Drains.
#[napi(js_name = "parseNotifyUserArgs")]
pub fn parse_notify_user_args(arg: String) -> napi::Result<String> {
    run(move || {
        let (title, message) = client::parse_notify_user_args(&arg);
        let mut m = serde_json::Map::new();
        m.insert("title".to_string(), Value::String(title));
        m.insert("message".to_string(), Value::String(message));
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "detectShellDanger")]
pub fn detect_shell_danger(command: String) -> Option<String> {
    let units: Vec<u16> = command.encode_utf16().collect();
    client::detect_shell_danger(&units).map(|s| s.to_string())
}

/// Drains.
#[napi(js_name = "isModelSupportedImageMime")]
pub fn is_model_supported_image_mime(mime: String) -> bool {
    let units: Vec<u16> = mime.encode_utf16().collect();
    client::is_model_supported_image_mime(&units)
}

/// Drains.
#[napi(js_name = "inlineReferencedIndexes")]
pub fn inline_referenced_indexes(text: String) -> napi::Result<String> {
    run(move || {
        let units: Vec<u16> = text.encode_utf16().collect();
        let (files, media) = client::inline_referenced_indexes(&units);
        let to_arr = |xs: &[f64]| -> Value {
            Value::Array(xs.iter().map(|x| crate::js::number(*x)).collect())
        };
        let mut m = serde_json::Map::new();
        m.insert("files".to_string(), to_arr(&files));
        m.insert("media".to_string(), to_arr(&media));
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "splitLines")]
pub fn split_lines(s: String) -> napi::Result<String> {
    run(move || {
        let units: Vec<u16> = s.encode_utf16().collect();
        let lines = client::split_lines_units(&units);
        crate::js::to_json(&Value::Array(
            lines.iter().map(|l| crate::js::utf16_string(l)).collect(),
        ))
    })
}

/// Drains.
#[napi(js_name = "buildDiffLines")]
pub fn build_diff_lines(before: String, after: String) -> napi::Result<String> {
    run(move || {
        let b: Vec<u16> = before.encode_utf16().collect();
        let a: Vec<u16> = after.encode_utf16().collect();
        opt_to_json(client::build_diff_lines(&b, &a).map(Value::Array))
    })
}

/// Drains.
#[napi(js_name = "buildVerbatimDiffLines")]
pub fn build_verbatim_diff_lines(before: String, after: String) -> napi::Result<String> {
    run(move || {
        let b: Vec<u16> = before.encode_utf16().collect();
        let a: Vec<u16> = after.encode_utf16().collect();
        crate::js::to_json(&Value::Array(client::build_verbatim_diff_lines(&b, &a)))
    })
}

/// Drains.
#[napi(js_name = "buildWholeFileDiffLines")]
pub fn build_whole_file_diff_lines(
    before: String,
    after: String,
    max_lines: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let b: Vec<u16> = before.encode_utf16().collect();
        let a: Vec<u16> = after.encode_utf16().collect();
        let mut m = serde_json::Map::new();
        match client::build_whole_file_diff_lines(&b, &a, max_lines) {
            client::WholeFileDiffOutcome::Rows(rows) => {
                m.insert("lines".to_string(), Value::Array(rows));
                m.insert("unavailable".to_string(), Value::Null);
            }
            client::WholeFileDiffOutcome::Unavailable(detail) => {
                m.insert("lines".to_string(), Value::Null);
                m.insert("unavailable".to_string(), detail);
            }
        }
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "diffStats")]
pub fn diff_stats(lines: String) -> napi::Result<String> {
    run(move || {
        let lines_v: Value = crate::js::from_json(&lines)?;
        let out = client::diff_stats(array_of(&lines_v, "lines")?)?;
        crate::js::to_json(&out)
    })
}

/// Stateful conversation projector (napi class).
#[napi(js_name = "ConversationProjectorNative")]
pub struct ProjectorNative {
    inner: std::sync::Mutex<client::ConversationProjector>,
}

#[napi]
impl ProjectorNative {
    #[napi(constructor)]
    pub fn new() -> Self {
        ProjectorNative {
            inner: std::sync::Mutex::new(client::ConversationProjector::new()),
        }
    }

    #[napi]
    pub fn project(
        &self,
        turns: String,
        options: String,
        now_iso: String,
    ) -> napi::Result<String> {
        run(move || {
            let turns_v: Value = crate::js::from_json(&turns)?;
            let opts = client_options(&options)?;
            let arr = array_of(&turns_v, "turns")?.clone();
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: projector lock poisoned".to_string())?;
            let out = guard.project(&arr, &opts, &now_iso)?;
            crate::js::to_json(&Value::Array(out))
        })
    }

    #[napi]
    pub fn forget(&self, session_id: String) -> napi::Result<()> {
        run(move || {
            let sid_v: Value = crate::js::from_json(&session_id)?;
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: projector lock poisoned".to_string())?;
            guard.forget(&sid_v);
            Ok(())
        })
    }
}

// ---- client part-2 bindings (hand-written; see PORTING.md) -----------------

fn opt_to_json_text(out: Option<Value>) -> Result<String, String> {
    match out {
        Some(v) => crate::js::to_json(&v),
        None => Ok("{\"$undefined\":true}".to_string()),
    }
}

/// Drains.
#[napi(js_name = "applyRecordDiff")]
pub fn apply_record_diff(target: String, next: String) -> napi::Result<String> {
    run(move || {
        let mut target_v: Value = crate::js::from_json(&target)?;
        let next_v: Value = crate::js::from_json(&next)?;
        client::apply_record_diff(&mut target_v, &next_v)?;
        crate::js::to_json(&target_v)
    })
}

/// Drains.
#[napi(js_name = "shallowEqualRecord")]
pub fn shallow_equal_record(a: String, b: String) -> napi::Result<bool> {
    run(move || {
        let a_v: Value = crate::js::from_json(&a)?;
        let b_v: Value = crate::js::from_json(&b)?;
        client::shallow_equal_record(&a_v, &b_v)
    })
}

/// Drains.
#[napi(js_name = "shallowEqualArray")]
pub fn shallow_equal_array(a: String, b: String) -> napi::Result<bool> {
    run(move || {
        let a_v: Value = crate::js::from_json(&a)?;
        let b_v: Value = crate::js::from_json(&b)?;
        client::shallow_equal_array(&a_v, &b_v)
    })
}

/// Drains.
#[napi(js_name = "formatDurationLib")]
pub fn format_duration_lib(ms: f64, units: String) -> napi::Result<String> {
    run(move || {
        let units_v: Value = crate::js::from_json(&units)?;
        let parsed: Option<(Vec<u16>, Vec<u16>, Vec<u16>)> =
            if crate::js::is_undefined(&units_v) || units_v.is_null() {
                None
            } else { match units_v.as_object() {
                Some(o) => {
                    let get = |k: &str| -> Vec<u16> {
                        crate::js::js_to_string(&o.get(k).cloned().unwrap_or_else(|| crate::js::undefined()))
                    };
                    Some((get("h"), get("m"), get("s")))
                }
                None => None,
            } };
        let out = client::format_duration_lib_units(ms, parsed);
        crate::js::to_json(&crate::js::utf16_string(&out))
    })
}

/// Drains.
#[napi(js_name = "formatDetailValue")]
pub fn format_detail_value(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        let out = client::format_detail_value(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "formatProviderErrorMessage")]
pub fn format_provider_error_message(message: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&message)?;
        let units = match crate::js::string_units(&v) {
            Some(u) => u,
            None => {
                if v.is_null() || crate::js::is_undefined(&v) {
                    return Err(crate::port::cannot_read(&v, "trim"));
                }
                return Err("TypeError: message.trim is not a function".to_string());
            }
        };
        let out = client::format_provider_error_message(&units);
        crate::js::to_json(&crate::js::utf16_string(&out))
    })
}

/// Drains.
#[napi(js_name = "errorInfo")]
pub fn error_info(err: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        crate::js::to_json(&client::error_info(&v))
    })
}

/// Drains.
#[napi(js_name = "formatTimestamp")]
pub fn format_timestamp(ms: f64) -> napi::Result<String> {
    run(move || opt_to_json_text(client::format_timestamp(Some(ms))?))
}

/// Drains.
#[napi(js_name = "workspaceFolders")]
pub fn workspace_folders(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let out = client::workspace_folders(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "collectTurnImages")]
pub fn collect_turn_images(turns: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&turns)?;
        let out = client::collect_turn_images(array_of(&v, "turns")?)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "turnAttachmentToMedia")]
pub fn turn_attachment_to_media(attachment: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&attachment)?;
        let out = client::turn_attachment_to_media(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "collectTurnAttachmentImages")]
pub fn collect_turn_attachment_images_fn(
    turns: String,
    hidden: String,
) -> napi::Result<String> {
    run(move || {
        let turns_v: Value = crate::js::from_json(&turns)?;
        let hidden_v: Value = crate::js::from_json(&hidden)?;
        let hidden_parsed: Option<Vec<Option<Vec<Vec<u16>>>>> =
            if crate::js::is_undefined(&hidden_v) || hidden_v.is_null() {
                None
            } else {
                let arr = array_of(&hidden_v, "hiddenKeys")?;
                let mut rows: Vec<Option<Vec<Vec<u16>>>> = Vec::with_capacity(arr.len());
                for el in arr {
                    if el.is_null() || crate::js::is_undefined(el) {
                        rows.push(None);
                    } else {
                        let keys_arr = array_of(el, "hiddenKeys")?;
                        let mut keys: Vec<Vec<u16>> = Vec::with_capacity(keys_arr.len());
                        for k in keys_arr {
                            keys.push(
                                crate::js::string_units(k).ok_or_else(|| {
                                    "TypeError: hidden key is not a string".to_string()
                                })?,
                            );
                        }
                        rows.push(Some(keys));
                    }
                }
                Some(rows)
            };
        let out = client::collect_turn_attachment_images(
            array_of(&turns_v, "turns")?,
            hidden_parsed.as_deref(),
        )?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "reconstructOldText")]
pub fn reconstruct_old_text(rows: String, new_text: String) -> napi::Result<String> {
    run(move || {
        let rows_v: Value = crate::js::from_json(&rows)?;
        let units: Vec<u16> = new_text.encode_utf16().collect();
        match client::reconstruct_old_text(array_of(&rows_v, "rows")?, &units)? {
            Some(v) => crate::js::to_json(&v),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "buildFullDiffTexts")]
pub fn build_full_diff_texts(rows: String, after: String) -> napi::Result<String> {
    run(move || {
        let rows_v: Value = crate::js::from_json(&rows)?;
        let units: Vec<u16> = after.encode_utf16().collect();
        match client::build_full_diff_texts(array_of(&rows_v, "rows")?, &units)? {
            Some(v) => crate::js::to_json(&v),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseDiff")]
pub fn parse_diff(diff: String) -> napi::Result<String> {
    run(move || {
        let units: Vec<u16> = diff.encode_utf16().collect();
        crate::js::to_json(&Value::Array(client::parse_diff(&units)))
    })
}

/// Drains.
#[napi(js_name = "buildEditDiffLines")]
pub fn build_edit_diff_lines(tool: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&tool)?;
        opt_to_json_text(client::build_edit_diff_lines(&v)?)
    })
}

/// Drains.
#[napi(js_name = "buildWriteContent")]
pub fn build_write_content(tool: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&tool)?;
        opt_to_json_text(client::build_write_content(&v)?)
    })
}

/// Drains.
#[napi(js_name = "toolFilePath")]
pub fn tool_file_path(tool: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&tool)?;
        opt_to_json_text(client::tool_file_path(&v)?)
    })
}

/// Drains.
#[napi(js_name = "sessionTasksToAppTasks")]
pub fn session_tasks_to_app_tasks(tasks: String, session_id: String) -> napi::Result<String> {
    run(move || {
        let tasks_v: Value = crate::js::from_json(&tasks)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let out = client::session_tasks_to_app_tasks(array_of(&tasks_v, "tasks")?, &sid_v)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "subagentDisplayName")]
pub fn subagent_display_name(tasks: String, agent_id: String) -> napi::Result<String> {
    run(move || {
        let tasks_v: Value = crate::js::from_json(&tasks)?;
        let aid_v: Value = crate::js::from_json(&agent_id)?;
        let out = client::subagent_display_name(array_of(&tasks_v, "tasks")?, &aid_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "phaseForTask")]
pub fn phase_for_task(task: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&task)?;
        let out = client::phase_for_task(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "buildSwarmGroups")]
pub fn build_swarm_groups(tasks: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&tasks)?;
        let out = client::build_swarm_groups(array_of(&v, "tasks")?)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "countSwarmMembers")]
pub fn count_swarm_members(groups: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&groups)?;
        let out = client::count_swarm_members(array_of(&v, "groups")?)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "swarmMembersByToolCall")]
pub fn swarm_members_by_tool_call(tasks: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&tasks)?;
        let out = client::swarm_members_by_tool_call(array_of(&v, "tasks")?)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "swarmMemberActivity")]
pub fn swarm_member_activity(member: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&member)?;
        let out = client::swarm_member_activity(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "swarmMemberDetail")]
pub fn swarm_member_detail(member: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&member)?;
        let out = client::swarm_member_detail(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "buildSwarmCardRows")]
pub fn build_swarm_card_rows(members: String, result: String) -> napi::Result<String> {
    run(move || {
        let members_v: Value = crate::js::from_json(&members)?;
        let result_v: Value = crate::js::from_json(&result)?;
        let result_opt = if result_v.is_null() || crate::js::is_undefined(&result_v) {
            None
        } else {
            Some(result_v)
        };
        let out = client::build_swarm_card_rows(
            array_of(&members_v, "members")?,
            result_opt.as_ref(),
        )?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "notificationStatus")]
pub fn notification_status(n: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&n)?;
        let out = client::notification_status(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "notificationVariant")]
pub fn notification_variant(n: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&n)?;
        let out = client::notification_variant(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "isStockNotificationTitle")]
pub fn is_stock_notification_title(title: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&title)?;
        client::is_stock_notification_title(&v)
    })
}

/// Drains.
#[napi(js_name = "splitNotificationWallTime")]
pub fn split_notification_wall_time(body: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&body)?;
        let out = client::split_notification_wall_time(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "formatNotificationDuration")]
pub fn format_notification_duration(ms: Option<f64>) -> String {
    String::from_utf16_lossy(&client::format_notification_duration(ms))
}

/// Drains.
#[napi(js_name = "compactNotificationOutputPath")]
pub fn compact_notification_output_path(path: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&path)?;
        let out = client::compact_notification_output_path(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "cleanNotificationRest")]
pub fn clean_notification_rest(rest: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&rest)?;
        let owned = opt_value(v);
        let out = client::clean_notification_rest(owned.as_ref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "parseStockNotificationBody")]
pub fn parse_stock_notification_body(body: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&body)?;
        opt_to_json_text(client::parse_stock_notification_body(&v)?)
    })
}

/// Drains.
#[napi(js_name = "stockNotificationDisplay")]
pub fn stock_notification_display(n: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&n)?;
        opt_to_json_text(client::stock_notification_display(&v)?)
    })
}

/// Stateful row memo (napi class).
#[napi(js_name = "RowMemoNative")]
pub struct RowMemoNative {
    inner: std::sync::Mutex<client::RowMemoState>,
}

#[napi]
impl RowMemoNative {
    #[napi(constructor)]
    pub fn new() -> Self {
        RowMemoNative {
            inner: std::sync::Mutex::new(client::RowMemoState::new()),
        }
    }

    #[napi]
    pub fn stabilize(
        &self,
        rows: String,
        keys: String,
        equal_flags: String,
    ) -> napi::Result<String> {
        run(move || {
            let rows_v: Value = crate::js::from_json(&rows)?;
            let keys_v: Value = crate::js::from_json(&keys)?;
            let flags_v: Value = crate::js::from_json(&equal_flags)?;
            let rows_arr = array_of(&rows_v, "rows")?.clone();
            let keys_arr = array_of(&keys_v, "keys")?.clone();
            let mut key_strs: Vec<String> = Vec::with_capacity(keys_arr.len());
            for k in &keys_arr {
                key_strs.push(String::from_utf16_lossy(
                    &crate::js::js_to_string(k),
                ));
            }
            let flags: Option<Vec<bool>> =
                if crate::js::is_undefined(&flags_v) || flags_v.is_null() {
                    None
                } else {
                    let arr = array_of(&flags_v, "equal_flags")?;
                    Some(
                        arr.iter()
                            .map(|f| f.as_bool().unwrap_or(false))
                            .collect(),
                    )
                };
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: row memo lock poisoned".to_string())?;
            let (out, _) = guard.stabilize(&rows_arr, &key_strs, flags.as_deref())?;
            crate::js::to_json(&Value::Array(out))
        })
    }
}

/// Stateful workspace-group memo (napi class).
#[napi(js_name = "WorkspaceGroupMemoNative")]
pub struct WorkspaceGroupMemoNative {
    inner: std::sync::Mutex<client::WorkspaceGroupMemoState>,
}

#[napi]
impl WorkspaceGroupMemoNative {
    #[napi(constructor)]
    pub fn new() -> Self {
        WorkspaceGroupMemoNative {
            inner: std::sync::Mutex::new(client::WorkspaceGroupMemoState::new()),
        }
    }

    #[napi]
    pub fn stabilize(&self, groups: String) -> napi::Result<String> {
        run(move || {
            let groups_v: Value = crate::js::from_json(&groups)?;
            let arr = array_of(&groups_v, "groups")?.clone();
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: workspace memo lock poisoned".to_string())?;
            let out = guard.stabilize(&arr)?;
            crate::js::to_json(&Value::Array(out))
        })
    }
}

// ---- client part-3 bindings (hand-written; see PORTING.md) -----------------

fn opt_array(v: &Value) -> Result<Option<Vec<Value>>, String> {
    if crate::js::is_undefined(v) || v.is_null() {
        return Ok(None);
    }
    Ok(Some(array_of(v, "output")?.clone()))
}

fn lines_of(v: &Value) -> Result<Option<Vec<Vec<u16>>>, String> {
    match opt_array(v)? {
        None => Ok(None),
        Some(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for el in &arr {
                out.push(
                    crate::js::string_units(el)
                        .ok_or_else(|| "TypeError: line is not a string".to_string())?,
                );
            }
            Ok(Some(out))
        }
    }
}

/// Drains.
#[napi(js_name = "textAttributes")]
pub fn text_attributes(raw: String, kind: String) -> napi::Result<String> {
    run(move || {
        let units: Vec<u16> = raw.encode_utf16().collect();
        let kind = if kind == "lowerUnderscore" {
            client::AttrNameChar::LowerUnderscore
        } else {
            client::AttrNameChar::WordHyphen
        };
        let mut m = serde_json::Map::new();
        for (k, v) in client::text_attributes_units(&units, kind) {
            m.insert(
                String::from_utf16_lossy(&k),
                crate::js::utf16_string(&v),
            );
        }
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "firstDelimitedText")]
pub fn first_delimited_text(text: String, opening: String, closing: String) -> napi::Result<String> {
    run(move || {
        let text_u: Vec<u16> = text.encode_utf16().collect();
        opt_to_json_text(
            client::first_delimited_text(&text_u, &opening, &closing)
                .map(|u| crate::js::utf16_string(&u)),
        )
    })
}

/// Drains.
#[napi(js_name = "parseSwarmResult")]
pub fn parse_swarm_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        opt_to_json_text(client::parse_swarm_result(opt_value(v).as_ref())?)
    })
}

/// Drains.
#[napi(js_name = "parseTaskFields")]
pub fn parse_task_fields(lines: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&lines)?;
        let arr = lines_of(&v)?.unwrap_or_default();
        let mut m = serde_json::Map::new();
        for (k, val) in client::parse_task_fields(&arr) {
            m.insert(String::from_utf16_lossy(&k), crate::js::utf16_string(&val));
        }
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "parseTaskListResult")]
pub fn parse_task_list_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        let arr = opt_array(&v)?;
        opt_to_json_text(client::parse_task_list_result(arr.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "parseTaskOutputResult")]
pub fn parse_task_output_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        let arr = opt_array(&v)?;
        opt_to_json_text(client::parse_task_output_result(arr.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "parseTaskStopResult")]
pub fn parse_task_stop_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        let arr = opt_array(&v)?;
        opt_to_json_text(client::parse_task_stop_result(arr.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "parseCronCreateResult")]
pub fn parse_cron_create_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        let arr = opt_array(&v)?;
        opt_to_json_text(client::parse_cron_create_result(arr.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "parseCronDeleteResult")]
pub fn parse_cron_delete_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        let arr = opt_array(&v)?;
        opt_to_json_text(client::parse_cron_delete_result(arr.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "parseCronListResult")]
pub fn parse_cron_list_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        let arr = opt_array(&v)?;
        opt_to_json_text(client::parse_cron_list_result(arr.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "parseWaitForResult")]
pub fn parse_wait_for_result(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        opt_to_json_text(client::parse_wait_for_result(opt_value(v).as_ref())?)
    })
}

fn interpolate_template(
    template: &[u16],
    params: &[(&str, Value)],
) -> Vec<u16> {
    // vue-i18n plural choices: "a | b" split, explicit "=N" forms first,
    // otherwise count==1 -> first, else second (third for 0/1/other).
    if let Some(count_val) = params.iter().find(|(k, _)| *k == "count").and_then(|(_, v)| crate::js::as_number(v)) {
        let sep: Vec<u16> = " | ".encode_utf16().collect();
        let mut choices: Vec<&[u16]> = Vec::new();
        let mut start = 0usize;
        let mut i = 0usize;
        while i + sep.len() <= template.len() {
            if template[i..i + sep.len()] == sep[..] {
                choices.push(&template[start..i]);
                i += sep.len();
                start = i;
            } else {
                i += 1;
            }
        }
        if !choices.is_empty() {
            choices.push(&template[start..]);
        }
        if choices.len() > 1 {
            let mut chosen: Option<Vec<u16>> = None;
            let mut plain: Vec<&[u16]> = Vec::new();
            for choice in &choices {
                if choice.first() == Some(&(b'=' as u16)) {
                    let mut j = 1;
                    while j < choice.len() && (0x30..=0x39).contains(&choice[j]) {
                        j += 1;
                    }
                    let num_text: String = choice[1..j]
                        .iter()
                        .map(|u| char::from_u32(*u as u32).unwrap_or('?'))
                        .collect();
                    if let Ok(n) = num_text.parse::<f64>() {
                        if n == count_val {
                            let mut skip = j;
                            while skip < choice.len() && choice[skip] == b' ' as u16 {
                                skip += 1;
                            }
                            chosen = Some(choice[skip..].to_vec());
                            break;
                        }
                        continue;
                    }
                }
                plain.push(choice);
            }
            if let Some(c_owned) = chosen {
                return interpolate_template(&c_owned, params);
            }
            if !plain.is_empty() {
                let idx = if plain.len() >= 3 {
                    if count_val == 0.0 { 0 } else if count_val == 1.0 { 1 } else { 2 }
                } else if count_val == 1.0 {
                    0
                } else {
                    1
                };
                let picked = plain[idx.min(plain.len() - 1)].to_vec();
                return interpolate_template(&picked, params);
            }
        }
    }
    let mut out: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < template.len() {
        if template[i] == b'{' as u16 {
            if let Some(rel) = template[i..].iter().position(|u| *u == b'}' as u16) {
                let name_units = &template[i + 1..i + rel];
                let name = String::from_utf16_lossy(name_units);
                match params.iter().find(|(k, _)| *k == name.as_str()) {
                    Some((_, v)) => {
                        out.extend(crate::js::js_to_string(v));
                        i += rel + 1;
                        continue;
                    }
                    None => {}
                }
            }
        }
        out.push(template[i]);
        i += 1;
    }
    out
}

/// Drains.
#[napi(js_name = "humanizeCronSchedule")]
pub fn humanize_cron_schedule(
    cron: String,
    recurring: bool,
    templates: String,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let mut map: std::collections::HashMap<String, Vec<u16>> =
            std::collections::HashMap::new();
        if let Some(obj) = templates_v.as_object() {
            for (k, v) in obj {
                if let Some(units) = crate::js::string_units(v) {
                    map.insert(k.clone(), units);
                }
            }
        }
        let t = |key: &str, params: &[(&str, Value)]| -> Vec<u16> {
            match map.get(key) {
                Some(tpl) => interpolate_template(tpl, params),
                None => key.encode_utf16().collect(),
            }
        };
        let cron_units: Vec<u16> = cron.encode_utf16().collect();
        opt_to_json_text(
            client::humanize_cron_schedule(&cron_units, recurring, &t)
                .map(|u| crate::js::utf16_string(&u)),
        )
    })
}

/// Drains.
#[napi(js_name = "isDaemonApiError")]
pub fn is_daemon_api_error(err: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        Ok(client::is_daemon_api_error(&v))
    })
}

/// Drains.
#[napi(js_name = "isDaemonNetworkError")]
pub fn is_daemon_network_error(err: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        Ok(client::is_daemon_network_error(&v))
    })
}

/// Drains.
#[napi(js_name = "isDaemonTimeoutError")]
pub fn is_daemon_timeout_error(err: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        Ok(client::is_daemon_timeout_error(&v))
    })
}

/// Drains.
#[napi(js_name = "isFileTooLargeError")]
pub fn is_file_too_large_error(err: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        Ok(client::is_file_too_large_error(&v))
    })
}

/// Drains.
#[napi(js_name = "isPageTokenMismatchError")]
pub fn is_page_token_mismatch_error(err: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        Ok(client::is_page_token_mismatch_error(&v))
    })
}

/// Drains.
#[napi(js_name = "isSessionStaleError")]
pub fn is_session_stale_error(err: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        Ok(client::is_session_stale_error(&v))
    })
}

/// Drains.
#[napi(js_name = "isSessionOccupiedError")]
pub fn is_session_occupied_error(err: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        Ok(client::is_session_occupied_error(&v))
    })
}

/// Drains.
#[napi(js_name = "worktreeRemoveFailure")]
pub fn worktree_remove_failure(err: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        opt_to_json_text(client::worktree_remove_failure(&v))
    })
}

/// Drains.
#[napi(js_name = "sessionOccupiedHolderClient")]
pub fn session_occupied_holder_client(err: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        opt_to_json_text(client::session_occupied_holder_client(&v))
    })
}

/// Drains.
#[napi(js_name = "sessionOccupiedHolderDisplayName")]
pub fn session_occupied_holder_display_name(err: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        opt_to_json_text(client::session_occupied_holder_display_name(&v))
    })
}

/// Drains.
#[napi(js_name = "daemonApiError")]
pub fn daemon_api_error(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let out = client::daemon_api_error(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "daemonNetworkError")]
pub fn daemon_network_error(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let out = client::daemon_network_error(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "fileTooLargeError")]
pub fn file_too_large_error(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let out = client::file_too_large_error(&v)?;
        crate::js::to_json(&out)
    })
}

// ---- client part-4 bindings (hand-written; see PORTING.md) -----------------

fn units_arg(v: &Value, prop: &str) -> Result<Vec<u16>, String> {
    match crate::js::string_units(v) {
        Some(u) => Ok(u),
        None => {
            if v.is_null() || crate::js::is_undefined(v) {
                Err(crate::port::cannot_read(v, prop))
            } else {
                Err(format!("TypeError: {prop} is not a function"))
            }
        }
    }
}

fn str_arg_json(text: &str, prop: &str) -> Result<Vec<u16>, String> {
    let v: Value = crate::js::from_json(text)?;
    units_arg(&v, prop)
}

/// Drains.
#[napi(js_name = "isWorkspacePathInput")]
pub fn is_workspace_path_input(raw: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&raw, "trim")?;
        Ok(client::is_workspace_path_input(&u))
    })
}

/// Drains.
#[napi(js_name = "expandWorkspacePathTilde")]
pub fn expand_workspace_path_tilde(raw: String, home: String) -> napi::Result<String> {
    run(move || {
        let r = str_arg_json(&raw, "startsWith")?;
        let h = str_arg_json(&home, "startsWith")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::expand_workspace_path_tilde(&r, &h),
        ))
    })
}

/// Drains.
#[napi(js_name = "isWindowsPath")]
pub fn is_windows_path(path: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&path, "startsWith")?;
        Ok(client::is_windows_path(&u))
    })
}

/// Drains.
#[napi(js_name = "parseWorkspacePathInput")]
pub fn parse_workspace_path_input(raw: String, home: String) -> napi::Result<String> {
    run(move || {
        let r = str_arg_json(&raw, "trim")?;
        let h = str_arg_json(&home, "startsWith")?;
        crate::js::to_json(&client::parse_workspace_path_input(&r, &h))
    })
}

/// Drains.
#[napi(js_name = "joinWorkspacePathCandidate")]
pub fn join_workspace_path_candidate(
    parent: String,
    name: String,
    separator: String,
) -> napi::Result<String> {
    run(move || {
        let p = str_arg_json(&parent, "endsWith")?;
        let n = str_arg_json(&name, "endsWith")?;
        let sep = separator.encode_utf16().next().unwrap_or(b'/' as u16);
        crate::js::to_json(&crate::js::utf16_string(
            &client::join_workspace_path_candidate(&p, &n, sep),
        ))
    })
}

/// Drains.
#[napi(js_name = "currentValidatedWorkspacePath")]
pub fn current_validated_workspace_path(
    raw: String,
    home: String,
    validated: String,
) -> napi::Result<String> {
    run(move || {
        let r = str_arg_json(&raw, "trim")?;
        let h = str_arg_json(&home, "startsWith")?;
        let v: Value = crate::js::from_json(&validated)?;
        let validated_ref = if v.is_null() { None } else { Some(&v) };
        opt_to_json_text(client::current_validated_workspace_path(&r, &h, validated_ref))
    })
}

/// Drains.
#[napi(js_name = "basename")]
pub fn basename(path: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&path, "replace")?;
        crate::js::to_json(&crate::js::utf16_string(&client::path_basename(&u)))
    })
}

/// Drains.
#[napi(js_name = "pathDirname")]
pub fn path_dirname(path: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&path, "lastIndexOf")?;
        crate::js::to_json(&crate::js::utf16_string(&client::path_dirname(&u)))
    })
}

/// Drains.
#[napi(js_name = "isAbsoluteLocalPath")]
pub fn is_absolute_local_path(path: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&path, "startsWith")?;
        Ok(client::is_absolute_local_path(&u))
    })
}

/// Drains.
#[napi(js_name = "pathRelativeTo")]
pub fn path_relative_to(path: String, root: String) -> napi::Result<String> {
    run(move || {
        let p_v: Value = crate::js::from_json(&path)?;
        let r_v: Value = crate::js::from_json(&root)?;
        opt_to_json_text(client::path_relative_to(&p_v, &r_v)?)
    })
}

/// Drains.
#[napi(js_name = "nativePath")]
pub fn native_path(path: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&path)?;
        let out = client::native_path(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "normalizeRelativePath")]
pub fn normalize_relative_path(path: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&path, "split")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::normalize_relative_path(&u),
        ))
    })
}

/// Drains.
#[napi(js_name = "resolveLocalPath")]
pub fn resolve_local_path(root: String, path: String) -> napi::Result<String> {
    run(move || {
        let r = str_arg_json(&root, "replace")?;
        let p = str_arg_json(&path, "startsWith")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::resolve_local_path(&r, &p),
        ))
    })
}

/// Drains.
#[napi(js_name = "resolveRelativePath")]
pub fn resolve_relative_path(src: String, base: String) -> napi::Result<String> {
    run(move || {
        let s = str_arg_json(&src, "split")?;
        let b = str_arg_json(&base, "startsWith")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::resolve_relative_path(&s, &b),
        ))
    })
}

/// Drains.
#[napi(js_name = "workspaceRootKey")]
pub fn workspace_root_key(root: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&root, "replaceAll")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::workspace_root_key(&u),
        ))
    })
}

/// Drains.
#[napi(js_name = "fileUrlPath")]
pub fn file_url_path(url: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&url, "trim")?;
        match client::file_url_path(&u) {
            Some(v) => crate::js::to_json(&v),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "stripSurroundingQuotes")]
pub fn strip_surrounding_quotes(input: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&input, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::strip_surrounding_quotes(&u),
        ))
    })
}

/// Drains.
#[napi(js_name = "agentResultBody")]
pub fn agent_result_body(output: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&output)?;
        let arr = opt_array(&v)?;
        let out = client::agent_result_body(arr.as_deref())?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "isPlaceholderSessionUsage")]
pub fn is_placeholder_session_usage(usage: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&usage)?;
        Ok(client::is_placeholder_session_usage(&v))
    })
}

/// Drains.
#[napi(js_name = "createInitialState")]
pub fn create_initial_state() -> napi::Result<String> {
    run(|| crate::js::to_json(&client::create_initial_state()))
}

/// Drains.
#[napi(js_name = "isModelTurnErrorNotice")]
pub fn is_model_turn_error_notice(notice: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&notice)?;
        Ok(client::is_model_turn_error_notice(&v))
    })
}

fn template_translator(
    templates_v: &Value,
) -> impl Fn(&str, &[(&str, Value)]) -> Vec<u16> + '_ {
    let map: std::collections::HashMap<String, Vec<u16>> =
        match templates_v.as_object() {
            Some(obj) => obj
                .iter()
                .filter_map(|(k, v)| {
                    crate::js::string_units(v).map(|u| (k.clone(), u))
                })
                .collect(),
            None => std::collections::HashMap::new(),
        };
    move |key: &str, params: &[(&str, Value)]| match map.get(key) {
        Some(tpl) => interpolate_template(tpl, params),
        None => {
            if templates_v_is_missing(templates_v) {
                key.encode_utf16().collect()
            } else {
                key.encode_utf16().collect()
            }
        }
    }
}

fn templates_v_is_missing(_v: &Value) -> bool {
    false
}

/// Drains.
#[napi(js_name = "buildAgentErrorNotice")]
pub fn build_agent_error_notice(notice: String, templates: String) -> napi::Result<String> {
    run(move || {
        let notice_v: Value = crate::js::from_json(&notice)?;
        let templates_v: Value = crate::js::from_json(&templates)?;
        let t = template_translator(&templates_v);
        let out = client::build_agent_error_notice(&notice_v, &t)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "reduceAppEvent")]
pub fn reduce_app_event(
    state: String,
    event: String,
    templates: String,
) -> napi::Result<String> {
    run(move || {
        let state_v: Value = crate::js::from_json(&state)?;
        let event_v: Value = crate::js::from_json(&event)?;
        let templates_v: Value = crate::js::from_json(&templates)?;
        let t = template_translator(&templates_v);
        let warn = |_: &str, _: &Value| {};
        let out = client::reduce_app_event(&state_v, &event_v, &t, &warn)?;
        crate::js::to_json(&out)
    })
}

// ---- client part-5 bindings (hand-written; see PORTING.md) -----------------

fn opt_units_arg(v: &Value) -> Result<Option<Vec<u16>>, String> {
    if crate::js::is_undefined(v) {
        return Ok(None);
    }
    match crate::js::string_units(v) {
        Some(u) => Ok(Some(u)),
        None => {
            if v.is_null() {
                Err(crate::port::cannot_read(v, "trim"))
            } else {
                Err("TypeError: arg.trim is not a function".to_string())
            }
        }
    }
}

/// Drains.
#[napi(js_name = "toolLabel")]
pub fn tool_label(
    templates: String,
    name: String,
    arg: String,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let name_v: Value = crate::js::from_json(&name)?;
        let arg_v: Value = crate::js::from_json(&arg)?;
        let t = template_translator(&templates_v);
        let arg_units = opt_units_arg(&arg_v)?;
        let out = client::tool_label(&t, &name_v, arg_units.as_deref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "toolSummary")]
pub fn tool_summary(
    templates: String,
    name: String,
    arg: String,
    full: bool,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let name_v: Value = crate::js::from_json(&name)?;
        let t = template_translator(&templates_v);
        let arg_units = str_arg_json(&arg, "trim")?;
        let out = client::tool_summary(&t, &name_v, &arg_units, full)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "activityToolSummary")]
pub fn activity_tool_summary(
    templates: String,
    name: String,
    arg: String,
    full: bool,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let name_v: Value = crate::js::from_json(&name)?;
        let t = template_translator(&templates_v);
        let arg_units = str_arg_json(&arg, "trim")?;
        let out = client::activity_tool_summary(&t, &name_v, &arg_units, full)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "toolChip")]
pub fn tool_chip(templates: String, tool: String) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let tool_v: Value = crate::js::from_json(&tool)?;
        let t = template_translator(&templates_v);
        let out = client::tool_chip(&t, &tool_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "computerUseArgFields")]
pub fn computer_use_arg_fields(
    templates: String,
    name: String,
    arg: String,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let name_v: Value = crate::js::from_json(&name)?;
        let t = template_translator(&templates_v);
        let arg_units = str_arg_json(&arg, "trim")?;
        let out = client::computer_use_arg_fields(&t, &name_v, &arg_units)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "parsePartialArg")]
pub fn parse_partial_arg(arg: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&arg)?;
        let units = match crate::js::string_units(&v) {
            Some(u) => u,
            None => {
                if v.is_null() || crate::js::is_undefined(&v) {
                    return Err(crate::port::cannot_read(&v, "trim"));
                }
                return Err("TypeError: arg.trim is not a function".to_string());
            }
        };
        opt_to_json_text(client::parse_partial_arg(&units))
    })
}

/// Drains.
#[napi(js_name = "computerUseToolName")]
pub fn computer_use_tool_name(name: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&name)?;
        opt_to_json_text(
            client::computer_use_tool_name(&v).map(|u| crate::js::utf16_string(&u)),
        )
    })
}

fn provider_kinds(v: &Value) -> Result<Vec<client::ClauseProvider<'static>>, String> {
    let mut out = Vec::new();
    if crate::js::is_undefined(v) || v.is_null() {
        return Ok(out);
    }
    for p in array_of(v, "providers")? {
        let kind = get_field_pub(p, "kind")
            .and_then(crate::js::string_units)
            .unwrap_or_default();
        out.push(client::ClauseProvider {
            kind,
            done: None,
            doing: None,
            tail: None,
            detail: None,
        });
    }
    Ok(out)
}

fn get_field_pub<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.as_object().and_then(|o| o.get(key))
}

/// Drains.
#[napi(js_name = "summarizeActivity")]
pub fn summarize_activity(
    templates: String,
    items: String,
    duration_ms: Option<f64>,
    providers: String,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let items_v: Value = crate::js::from_json(&items)?;
        let providers_v: Value = crate::js::from_json(&providers)?;
        let t = template_translator(&templates_v);
        let provider_list = provider_kinds(&providers_v)?;
        let out = client::summarize_activity(
            &t,
            array_of(&items_v, "items")?,
            duration_ms,
            &provider_list,
        )?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "summarizeLive")]
pub fn summarize_live(
    templates: String,
    items: String,
    current_index: Option<i64>,
    current: String,
    providers: String,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let items_v: Value = crate::js::from_json(&items)?;
        let current_v: Value = crate::js::from_json(&current)?;
        let providers_v: Value = crate::js::from_json(&providers)?;
        let t = template_translator(&templates_v);
        let provider_list = provider_kinds(&providers_v)?;
        let items_arr = array_of(&items_v, "items")?.clone();
        let current_owned = opt_value(current_v);
        let current_ref: Option<(usize, &Value)> =
            match (&current_owned, current_index) {
                (Some(cv), Some(idx)) if idx >= 0 && (idx as usize) < items_arr.len() => {
                    Some((idx as usize, &items_arr[idx as usize]))
                }
                (Some(cv), _) => Some((usize::MAX, cv)),
                (None, _) => None,
            };
        let out = client::summarize_live(
            &t,
            &items_arr,
            current_ref,
            &provider_list,
        )?;
        crate::js::to_json(&out)
    })
}

// ---- client part-6 bindings (hand-written; see PORTING.md) -----------------

fn opt_model(v: Value) -> Option<Value> {
    if crate::js::is_undefined(&v) || v.is_null() {
        None
    } else {
        Some(v)
    }
}

/// Drains.
#[napi(js_name = "isWorktreeSession")]
pub fn is_worktree_session(session: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        client::is_worktree_session(opt_model(v).as_ref())
    })
}

/// Drains.
#[napi(js_name = "isSessionWorktreeSettingUp")]
pub fn is_session_worktree_setting_up(session: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        client::is_session_worktree_setting_up(opt_model(v).as_ref())
    })
}

/// Drains.
#[napi(js_name = "isSessionWorktreeInvalid")]
pub fn is_session_worktree_invalid(session: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        client::is_session_worktree_invalid(opt_model(v).as_ref())
    })
}

/// Drains.
#[napi(js_name = "classifySessionEnvironment")]
pub fn classify_session_environment(session: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        let out = client::classify_session_environment(opt_model(v).as_ref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "sessionEnvironmentTag")]
pub fn session_environment_tag(session: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        opt_to_json_text(client::session_environment_tag(opt_model(v).as_ref())?)
    })
}

/// Drains.
#[napi(js_name = "sessionWorktreeHoldsPrompts")]
pub fn session_worktree_holds_prompts(session: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        Ok(client::session_worktree_holds_prompts(opt_model(v).as_ref()))
    })
}

/// Drains.
#[napi(js_name = "sessionWorktreeBlocksSend")]
pub fn session_worktree_blocks_send(session: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        client::session_worktree_blocks_send(opt_model(v).as_ref())
    })
}

/// Drains.
#[napi(js_name = "sessionWorktreeCard")]
pub fn session_worktree_card(worktree: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&worktree)?;
        match client::session_worktree_card(opt_value(v).as_ref())? {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "sessionWorkingDirectory")]
pub fn session_working_directory(session: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&session)?;
        let out = client::session_working_directory(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "defaultWorktreeSourceBranch")]
pub fn default_worktree_source_branch(info: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&info)?;
        match client::default_worktree_source_branch(&v)? {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "canIncludeLocalChanges")]
pub fn can_include_local_changes(info: String, branch: String) -> napi::Result<bool> {
    run(move || {
        let info_v: Value = crate::js::from_json(&info)?;
        let branch_v: Value = crate::js::from_json(&branch)?;
        Ok(client::can_include_local_changes(&info_v, &branch_v))
    })
}

/// Drains.
#[napi(js_name = "resolveWorktreeSource")]
pub fn resolve_worktree_source(info: String, remembered: String) -> napi::Result<String> {
    run(move || {
        let info_v: Value = crate::js::from_json(&info)?;
        let remembered_v: Value = crate::js::from_json(&remembered)?;
        let remembered_owned = opt_value(remembered_v);
        match client::resolve_worktree_source(
            opt_model(info_v).as_ref(),
            remembered_owned.as_ref(),
        )? {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "buildWorktreeSetupRequest")]
pub fn build_worktree_setup_request(
    selection: String,
    use_remote: bool,
) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&selection)?;
        let out = client::build_worktree_setup_request(&v, use_remote)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "effectiveNewSessionEnvironment")]
pub fn effective_new_session_environment(
    preferred: String,
    availability: String,
) -> napi::Result<String> {
    run(move || {
        let p_v: Value = crate::js::from_json(&preferred)?;
        let a_v: Value = crate::js::from_json(&availability)?;
        crate::js::to_json(&client::effective_new_session_environment(&p_v, &a_v))
    })
}

/// Drains.
#[napi(js_name = "groupWorktreesByProject")]
pub fn group_worktrees_by_project(items: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&items)?;
        let out = client::group_worktrees_by_project(array_of(&v, "items")?)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "mergeWorkspaces")]
pub fn merge_workspaces(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let out = client::merge_workspaces(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "pullRequestDisplay")]
pub fn pull_request_display(entry: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&entry)?;
        let out = client::pull_request_display(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "summarizeGitStatus")]
pub fn summarize_git_status(entry: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&entry)?;
        let out = client::summarize_git_status(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "sessionDisplayStatus")]
pub fn session_display_status(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let out = client::session_display_status(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "openTabAttention")]
pub fn open_tab_attention(rows: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&rows)?;
        let out = client::open_tab_attention(array_of(&v, "rows")?)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "splitSessionEmoji")]
pub fn split_session_emoji(title: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&title, "segment")?;
        crate::js::to_json(&client::split_session_emoji(&u))
    })
}

/// Drains.
#[napi(js_name = "applySessionEmoji")]
pub fn apply_session_emoji(title: String, emoji: String) -> napi::Result<String> {
    run(move || {
        let title_u = str_arg_json(&title, "segment")?;
        let emoji_v: Value = crate::js::from_json(&emoji)?;
        let emoji_owned = if emoji_v.is_null() { None } else { opt_value(emoji_v) };
        crate::js::to_json(&client::apply_session_emoji(
            &title_u,
            emoji_owned.as_ref(),
        ))
    })
}

/// Drains.
#[napi(js_name = "insertSessionByRecency")]
pub fn insert_session_by_recency(sessions: String, session: String) -> napi::Result<String> {
    run(move || {
        let sessions_v: Value = crate::js::from_json(&sessions)?;
        let session_v: Value = crate::js::from_json(&session)?;
        let out = client::insert_session_by_recency(array_of(&sessions_v, "sessions")?, &session_v)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "pinnedWorkspaceKey")]
pub fn pinned_workspace_key_fn(id: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&id, "slice")?;
        crate::js::to_json(&crate::js::utf16_string(&client::pinned_workspace_key(&u)))
    })
}

/// Drains.
#[napi(js_name = "pinnedSessionKey")]
pub fn pinned_session_key_fn(id: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&id, "slice")?;
        crate::js::to_json(&crate::js::utf16_string(&client::pinned_session_key(&u)))
    })
}

/// Drains.
#[napi(js_name = "parsePinnedEntryKey")]
pub fn parse_pinned_entry_key(key: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&key, "startsWith")?;
        match client::parse_pinned_entry_key(&u) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "reconcilePinnedOrder")]
pub fn reconcile_pinned_order(
    stored_order: String,
    workspace_ids: String,
    session_ids: String,
) -> napi::Result<String> {
    run(move || {
        let stored_v: Value = crate::js::from_json(&stored_order)?;
        let ws_v: Value = crate::js::from_json(&workspace_ids)?;
        let ss_v: Value = crate::js::from_json(&session_ids)?;
        let out = client::reconcile_pinned_order(
            array_of(&stored_v, "storedOrder")?,
            array_of(&ws_v, "workspaceIds")?,
            array_of(&ss_v, "sessionIds")?,
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "insertPinnedOrderKey")]
pub fn insert_pinned_order_key(
    order: String,
    key: String,
    target: String,
) -> napi::Result<String> {
    run(move || {
        let order_v: Value = crate::js::from_json(&order)?;
        let key_v: Value = crate::js::from_json(&key)?;
        let target_v: Value = crate::js::from_json(&target)?;
        let target_owned = opt_value(target_v);
        let out = client::insert_pinned_order_key(
            array_of(&order_v, "order")?,
            &key_v,
            target_owned.as_ref(),
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "splitPinnedOrder")]
pub fn split_pinned_order(order: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&order)?;
        crate::js::to_json(&client::split_pinned_order(array_of(&v, "order")?))
    })
}

/// Drains.
#[napi(js_name = "pinSessionId")]
pub fn pin_session_id(ids: String, id: String) -> napi::Result<String> {
    run(move || {
        let ids_v: Value = crate::js::from_json(&ids)?;
        let id_v: Value = crate::js::from_json(&id)?;
        let out = client::pin_session_id(array_of(&ids_v, "ids")?, &id_v);
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "unpinSessionId")]
pub fn unpin_session_id(ids: String, id: String) -> napi::Result<String> {
    run(move || {
        let ids_v: Value = crate::js::from_json(&ids)?;
        let id_v: Value = crate::js::from_json(&id)?;
        let out = client::unpin_session_id(array_of(&ids_v, "ids")?, &id_v);
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "partitionByPinned")]
pub fn partition_by_pinned(items: String, pinned_ids: String) -> napi::Result<String> {
    run(move || {
        let items_v: Value = crate::js::from_json(&items)?;
        let pinned_v: Value = crate::js::from_json(&pinned_ids)?;
        let out = client::partition_by_pinned(
            array_of(&items_v, "items")?,
            array_of(&pinned_v, "pinnedIds")?,
        );
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "modelThinkingAvailability")]
pub fn model_thinking_availability(model: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&model)?;
        crate::js::to_json(&client::model_thinking_availability(opt_model(v).as_ref()))
    })
}

/// Drains.
#[napi(js_name = "defaultThinkingLevelFor")]
pub fn default_thinking_level_for(model: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&model)?;
        crate::js::to_json(&client::default_thinking_level_for(opt_model(v).as_ref()))
    })
}

/// Drains.
#[napi(js_name = "segmentsFor")]
pub fn segments_for(model: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&model)?;
        crate::js::to_json(&Value::Array(client::segments_for(opt_model(v).as_ref())))
    })
}

/// Drains.
#[napi(js_name = "effortLabel")]
pub fn effort_label(effort: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&effort, "charAt")?;
        crate::js::to_json(&crate::js::utf16_string(&client::effort_label(&u)))
    })
}

/// Drains.
#[napi(js_name = "isThinkingOn")]
pub fn is_thinking_on(level: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&level)?;
        Ok(client::is_thinking_on(&v))
    })
}

/// Drains.
#[napi(js_name = "levelDeclaredBy")]
pub fn level_declared_by(model: String, level: String) -> napi::Result<bool> {
    run(move || {
        let model_v: Value = crate::js::from_json(&model)?;
        let level_v: Value = crate::js::from_json(&level)?;
        let level_units = str_arg_json(&level, "includes")?;
        let _ = level_v;
        Ok(client::level_declared_by(opt_model(model_v).as_ref(), &level_units))
    })
}

/// Drains.
#[napi(js_name = "commitLevel")]
pub fn commit_level(model: String, draft: String) -> napi::Result<String> {
    run(move || {
        let model_v: Value = crate::js::from_json(&model)?;
        let draft_v: Value = crate::js::from_json(&draft)?;
        crate::js::to_json(&client::commit_level(opt_model(model_v).as_ref(), &draft_v))
    })
}

/// Drains.
#[napi(js_name = "effectiveThinkingLevel")]
pub fn effective_thinking_level(model: String, level: String) -> napi::Result<String> {
    run(move || {
        let model_v: Value = crate::js::from_json(&model)?;
        let level_v: Value = crate::js::from_json(&level)?;
        let level_owned = opt_value(level_v);
        crate::js::to_json(&client::effective_thinking_level(
            opt_model(model_v).as_ref(),
            level_owned.as_ref(),
        ))
    })
}

/// Drains.
#[napi(js_name = "thinkingLevelToConfig")]
pub fn thinking_level_to_config(level: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&level)?;
        crate::js::to_json(&client::thinking_level_to_config(&v))
    })
}

/// Drains.
#[napi(js_name = "thinkingLevelFromConfig")]
pub fn thinking_level_from_config(thinking: String, model: String) -> napi::Result<String> {
    run(move || {
        let thinking_v: Value = crate::js::from_json(&thinking)?;
        let model_v: Value = crate::js::from_json(&model)?;
        opt_to_json_text(client::thinking_level_from_config(
            opt_model(thinking_v).as_ref(),
            opt_model(model_v).as_ref(),
        )?)
    })
}

/// Drains.
#[napi(js_name = "thinkingLevelForModelSwitch")]
pub fn thinking_level_for_model_switch(
    model: String,
    current_level: String,
    is_switch: bool,
) -> napi::Result<String> {
    run(move || {
        let model_v: Value = crate::js::from_json(&model)?;
        let current_v: Value = crate::js::from_json(&current_level)?;
        let current_owned = opt_value(current_v);
        crate::js::to_json(&client::thinking_level_for_model_switch(
            opt_model(model_v).as_ref(),
            current_owned.as_ref(),
            is_switch,
        ))
    })
}

/// Drains.
#[napi(js_name = "markThinkingPending")]
pub fn mark_thinking_pending(state: String, session_id: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let token = client::mark_thinking_pending(&mut state_v, &sid_v)?;
        let mut m = serde_json::Map::new();
        m.insert("token".to_string(), token);
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "ackThinkingPending")]
pub fn ack_thinking_pending(
    state: String,
    session_id: String,
    token: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let result = client::ack_thinking_pending(&mut state_v, &sid_v, token)?;
        let mut m = serde_json::Map::new();
        m.insert("result".to_string(), Value::Bool(result));
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "foldDaemonThinkingLevel")]
pub fn fold_daemon_thinking_level(
    state: String,
    session_id: String,
    daemon_level: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let level_v: Value = crate::js::from_json(&daemon_level)?;
        client::fold_daemon_thinking_level(&mut state_v, &sid_v, &level_v)?;
        crate::js::to_json(&state_v)
    })
}

/// Drains.
#[napi(js_name = "fileTypeIcon")]
pub fn file_type_icon(name: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&name, "split")?;
        crate::js::to_json(&Value::String(client::file_type_icon(&u).to_string()))
    })
}

// ---- client part-7 bindings (hand-written; see PORTING.md) -----------------

fn opt_str_units(v: &Value) -> Result<Option<Vec<u16>>, String> {
    if crate::js::is_undefined(v) {
        return Ok(None);
    }
    match crate::js::string_units(v) {
        Some(u) => Ok(Some(u)),
        None => {
            if v.is_null() {
                Err(crate::port::cannot_read(v, "trim"))
            } else {
                Err("TypeError: expected a string".to_string())
            }
        }
    }
}

/// Drains.
#[napi(js_name = "formatMessageTime")]
pub fn format_message_time(
    iso: String,
    yesterday_label: String,
    now_ms: f64,
    offset_ms: f64,
) -> napi::Result<String> {
    run(move || {
        let iso_u = str_arg_json(&iso, "trim")?;
        let label_u = str_arg_json(&yesterday_label, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::format_message_time(
            &iso_u,
            &label_u,
            now_ms,
            offset_ms,
        )))
    })
}

/// Drains.
#[napi(js_name = "formatTokens")]
pub fn format_tokens(n: f64) -> String {
    client::format_tokens(n)
}

/// Drains.
#[napi(js_name = "formatTokenEstimate")]
pub fn format_token_estimate(n: f64) -> String {
    client::format_token_estimate(n)
}

/// Drains.
#[napi(js_name = "formatTokenShare")]
pub fn format_token_share(tokens: f64, total: f64) -> String {
    client::format_token_share(tokens, total)
}

/// Drains.
#[napi(js_name = "modelDisplayName")]
pub fn model_display_name(alias: String, models: String) -> napi::Result<String> {
    run(move || {
        let alias_v: Value = crate::js::from_json(&alias)?;
        let models_v: Value = crate::js::from_json(&models)?;
        let models_arr = if crate::js::is_undefined(&models_v) || models_v.is_null() {
            None
        } else {
            Some(array_of(&models_v, "models")?.clone())
        };
        opt_to_json_text(client::model_display_name(
            opt_value(alias_v).as_ref(),
            models_arr.as_deref(),
        )?)
    })
}

/// Drains.
#[napi(js_name = "subagentEffortSuffix")]
pub fn subagent_effort_suffix(effort: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&effort)?;
        opt_to_json_text(client::subagent_effort_suffix(opt_value(v).as_ref())?)
    })
}

/// Drains.
#[napi(js_name = "providerDisplayName")]
pub fn provider_display_name(
    provider_id: String,
    templates: String,
    providers: String,
) -> napi::Result<String> {
    run(move || {
        let pid_v: Value = crate::js::from_json(&provider_id)?;
        let templates_v: Value = crate::js::from_json(&templates)?;
        let providers_v: Value = crate::js::from_json(&providers)?;
        let templates_map = templates_v.as_object().cloned().unwrap_or_default();
        let t = |key: &str| -> Vec<u16> {
            templates_map
                .get(key)
                .and_then(crate::js::string_units)
                .unwrap_or_else(|| key.encode_utf16().collect())
        };
        let providers_arr = if crate::js::is_undefined(&providers_v) || providers_v.is_null() {
            None
        } else {
            Some(array_of(&providers_v, "providers")?.clone())
        };
        let out = client::provider_display_name(&pid_v, &t, providers_arr.as_deref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "hostDisplayState")]
pub fn host_display_state(
    host_id: String,
    host: String,
    loaded: bool,
    connecting: bool,
) -> napi::Result<String> {
    run(move || {
        let hid_v: Value = crate::js::from_json(&host_id)?;
        let host_v: Value = crate::js::from_json(&host)?;
        let out = client::host_display_state(
            opt_value(hid_v).as_ref(),
            opt_value(host_v).as_ref(),
            loaded,
            connecting,
        );
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "isHostBlocked")]
pub fn is_host_blocked(state: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&state)?;
        Ok(client::is_host_blocked(&v))
    })
}

/// Drains.
#[napi(js_name = "hostDisplayName")]
pub fn host_display_name(host: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&host)?;
        crate::js::to_json(&client::host_display_name(&v))
    })
}

/// Drains.
#[napi(js_name = "parseReadOutput")]
pub fn parse_read_output(lines: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&lines)?;
        let arr = opt_array(&v)?;
        let lines_u = match arr {
            Some(a) => {
                let mut out = Vec::with_capacity(a.len());
                for el in &a {
                    out.push(
                        crate::js::string_units(el)
                            .ok_or_else(|| "TypeError: line is not a string".to_string())?,
                    );
                }
                out
            }
            None => Vec::new(),
        };
        match client::parse_read_output(&lines_u) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "utf8ByteLength")]
pub fn utf8_byte_length(text: String) -> napi::Result<f64> {
    run(move || {
        let u = str_arg_json(&text, "encode")?;
        Ok(client::utf8_byte_length(&u) as f64)
    })
}

/// Drains.
#[napi(js_name = "applyTaskOutputChunk")]
pub fn apply_task_output_chunk(
    buffer: String,
    offset: f64,
    text: String,
) -> napi::Result<String> {
    run(move || {
        let buffer_v: Value = crate::js::from_json(&buffer)?;
        let text_u = str_arg_json(&text, "trim")?;
        let buffer_owned = opt_value(buffer_v);
        crate::js::to_json(&client::apply_task_output_chunk(
            buffer_owned.as_ref(),
            offset,
            &text_u,
        ))
    })
}

/// Drains.
#[napi(js_name = "collapsePrompt")]
pub fn collapse_prompt(text: String, limit: Option<f64>) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "split")?;
        let limit_usize = match limit {
            None => 120usize,
            Some(n) => n.max(0.0) as usize,
        };
        crate::js::to_json(&client::collapse_prompt(&u, limit_usize))
    })
}

/// Drains.
#[napi(js_name = "requestInputTotal")]
pub fn request_input_total(usage: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&usage)?;
        crate::js::to_json(&crate::js::number(client::request_input_total(&v)))
    })
}

/// Drains.
#[napi(js_name = "requestCacheHitRate")]
pub fn request_cache_hit_rate(usage: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&usage)?;
        opt_to_json_text(client::request_cache_hit_rate(&v))
    })
}

/// Drains.
#[napi(js_name = "requestTps")]
pub fn request_tps(debug: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&debug)?;
        opt_to_json_text(client::request_tps(&v))
    })
}

/// Drains.
#[napi(js_name = "formatStepMs")]
pub fn format_step_ms(ms: f64) -> String {
    client::format_step_ms(ms)
}

/// Drains.
#[napi(js_name = "buildSecondaryModelPatch")]
pub fn build_secondary_model_patch(current: String, choice: String) -> napi::Result<String> {
    run(move || {
        let current_v: Value = crate::js::from_json(&current)?;
        let choice_v: Value = crate::js::from_json(&choice)?;
        let model = get_field_pub(&choice_v, "model")
            .cloned()
            .unwrap_or_else(crate::js::undefined);
        let effort = get_field_pub(&choice_v, "effort").cloned();
        let current_owned = opt_value(current_v);
        let out = client::build_secondary_model_patch(
            current_owned.as_ref(),
            &model,
            effort.as_ref(),
        )?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "quotaUsageRows")]
pub fn quota_usage_rows(quota: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&quota)?;
        crate::js::to_json(&Value::Array(client::quota_usage_rows(&v)?))
    })
}

/// Drains.
#[napi(js_name = "monthlyBreakdown")]
pub fn monthly_breakdown(quota: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&quota)?;
        match client::monthly_breakdown(&v)? {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "formatQuotaLabel")]
pub fn format_quota_label(key: String, templates: String) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let key_v: Value = crate::js::from_json(&key)?;
        let key_str = crate::js::string_units(&key_v)
            .map(|u| String::from_utf16_lossy(&u).chars().collect::<String>())
            .unwrap_or_default();
        let t = template_translator(&templates_v);
        crate::js::to_json(&crate::js::utf16_string(&client::format_quota_label(
            &key_str, &t,
        )))
    })
}

/// Drains.
#[napi(js_name = "formatResetAt")]
pub fn format_reset_at(
    reset_at: String,
    templates: String,
    now_ms: f64,
) -> napi::Result<String> {
    run(move || {
        let templates_v: Value = crate::js::from_json(&templates)?;
        let t = template_translator(&templates_v);
        let u = str_arg_json(&reset_at, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::format_reset_at(
            &u, &t, now_ms,
        )))
    })
}

/// Drains.
#[napi(js_name = "usageSeverity")]
pub fn usage_severity(ratio: f64) -> String {
    client::usage_severity(ratio)
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Drains.
#[napi(js_name = "usagePercent")]
pub fn usage_percent(ratio: f64) -> f64 {
    client::usage_percent(ratio)
}

/// Drains.
#[napi(js_name = "shouldShowUpgrade")]
pub fn should_show_upgrade(user_level: Option<f64>) -> bool {
    client::should_show_upgrade(user_level)
}

/// Drains.
#[napi(js_name = "isFreePlan")]
pub fn is_free_plan(user_level: f64, goods_version: Option<f64>) -> bool {
    client::is_free_plan(user_level, goods_version)
}

/// Drains.
#[napi(js_name = "moneyParts")]
pub fn money_parts(cents: f64, currency: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&currency, "toUpperCase")?;
        crate::js::to_json(&client::money_parts(cents, &u))
    })
}

/// Drains.
#[napi(js_name = "reconcileWorkspaceOrder")]
pub fn reconcile_workspace_order(
    current_ids: String,
    stored_order: String,
    initial_rank: String,
) -> napi::Result<String> {
    run(move || {
        let current_v: Value = crate::js::from_json(&current_ids)?;
        let stored_v: Value = crate::js::from_json(&stored_order)?;
        let rank_v: Value = crate::js::from_json(&initial_rank)?;
        let rank = if crate::js::is_undefined(&rank_v) || rank_v.is_null() {
            None
        } else {
            rank_v.as_object().cloned()
        };
        match client::reconcile_workspace_order(
            array_of(&current_v, "currentIds")?,
            array_of(&stored_v, "storedOrder")?,
            rank.as_ref(),
        ) {
            Some(out) => crate::js::to_json(&Value::Array(out)),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "sortByWorkspaceOrder")]
pub fn sort_by_workspace_order(items: String, order: String) -> napi::Result<String> {
    run(move || {
        let items_v: Value = crate::js::from_json(&items)?;
        let order_v: Value = crate::js::from_json(&order)?;
        let out = client::sort_by_workspace_order(
            array_of(&items_v, "items")?,
            array_of(&order_v, "order")?,
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "moveInOrder")]
pub fn move_in_order(
    order: String,
    from_id: String,
    to_id: String,
    position_before: bool,
) -> napi::Result<String> {
    run(move || {
        let order_v: Value = crate::js::from_json(&order)?;
        let from_v: Value = crate::js::from_json(&from_id)?;
        let to_v: Value = crate::js::from_json(&to_id)?;
        let out = client::move_in_order(
            array_of(&order_v, "order")?,
            &from_v,
            &to_v,
            position_before,
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "sortWorkspacesByRecent")]
pub fn sort_workspaces_by_recent(items: String, recency_key: String) -> napi::Result<String> {
    run(move || {
        let items_v: Value = crate::js::from_json(&items)?;
        let recency_v: Value = crate::js::from_json(&recency_key)?;
        let recency = recency_v.as_object().cloned().unwrap_or_default();
        let out = client::sort_workspaces_by_recent(array_of(&items_v, "items")?, &recency);
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "reconcileRecencyFloor")]
pub fn reconcile_recency_floor(floor: String, current_keys: String) -> napi::Result<String> {
    run(move || {
        let floor_v: Value = crate::js::from_json(&floor)?;
        let keys_v: Value = crate::js::from_json(&current_keys)?;
        let keys = keys_v.as_object().cloned().unwrap_or_default();
        let out = client::reconcile_recency_floor(&floor_v, &keys)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "currentActivityKeys")]
pub fn current_activity_keys(sessions: String, workspace_ids: String) -> napi::Result<String> {
    run(move || {
        let sessions_v: Value = crate::js::from_json(&sessions)?;
        let ids_v: Value = crate::js::from_json(&workspace_ids)?;
        let out = client::current_activity_keys(
            array_of(&sessions_v, "sessions")?,
            array_of(&ids_v, "workspaceIds")?,
        )?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "buildWorkspaceRecencyKeys")]
pub fn build_workspace_recency_keys(workspaces: String, floor: String) -> napi::Result<String> {
    run(move || {
        let workspaces_v: Value = crate::js::from_json(&workspaces)?;
        let floor_v: Value = crate::js::from_json(&floor)?;
        let out = client::build_workspace_recency_keys(
            array_of(&workspaces_v, "workspaces")?,
            &floor_v,
        )?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "pruneRecencyFloor")]
pub fn prune_recency_floor(floor: String, alive_ids: String) -> napi::Result<String> {
    run(move || {
        let floor_v: Value = crate::js::from_json(&floor)?;
        let alive_v: Value = crate::js::from_json(&alive_ids)?;
        let out = client::prune_recency_floor(&floor_v, array_of(&alive_v, "aliveIds")?)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "parseModelSwitchLocalizedString")]
pub fn parse_model_switch_localized_string(raw: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&raw)?;
        opt_to_json_text(client::parse_model_switch_localized_string(Some(&v)))
    })
}

/// Drains.
#[napi(js_name = "parseModelSwitchConfirmConfig")]
pub fn parse_model_switch_confirm_config(raw: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&raw)?;
        crate::js::to_json(&client::parse_model_switch_confirm_config(Some(&v)))
    })
}

/// Drains.
#[napi(js_name = "matchModelSwitchRule")]
pub fn match_model_switch_rule(
    config: String,
    from_model_id: String,
    to_model_id: String,
    session_type: String,
) -> napi::Result<String> {
    run(move || {
        let config_v: Value = crate::js::from_json(&config)?;
        let from_v: Value = crate::js::from_json(&from_model_id)?;
        let to_v: Value = crate::js::from_json(&to_model_id)?;
        let st_v: Value = crate::js::from_json(&session_type)?;
        let st_owned = opt_value(st_v);
        let config_owned = opt_value(config_v);
        opt_to_json_text(client::match_model_switch_rule(
            config_owned.as_ref(),
            &from_v,
            &to_v,
            st_owned.as_ref(),
        )?)
    })
}

/// Drains.
#[napi(js_name = "upstreamModelIdFromConfigModels")]
pub fn upstream_model_id_from_config_models(
    models: String,
    alias_id: String,
) -> napi::Result<String> {
    run(move || {
        let models_v: Value = crate::js::from_json(&models)?;
        let alias_v: Value = crate::js::from_json(&alias_id)?;
        let models_owned = opt_value(models_v);
        opt_to_json_text(client::upstream_model_id_from_config_models(
            models_owned.as_ref(),
            &alias_v,
        )?)
    })
}

/// Drains.
#[napi(js_name = "resolveModelSwitchHint")]
pub fn resolve_model_switch_hint(rule: String, locale: String) -> napi::Result<String> {
    run(move || {
        let rule_v: Value = crate::js::from_json(&rule)?;
        let locale_u = str_arg_json(&locale, "trim")?;
        opt_to_json_text(client::resolve_model_switch_hint(
            opt_value(rule_v).as_ref(),
            &locale_u,
        ))
    })
}

/// Drains.
#[napi(js_name = "resolveModelSwitchWarning")]
pub fn resolve_model_switch_warning(rule: String, locale: String) -> napi::Result<String> {
    run(move || {
        let rule_v: Value = crate::js::from_json(&rule)?;
        let locale_u = str_arg_json(&locale, "trim")?;
        opt_to_json_text(client::resolve_model_switch_warning(
            opt_value(rule_v).as_ref(),
            &locale_u,
        ))
    })
}

/// Drains.
#[napi(js_name = "parseEffortSwitchConfig")]
pub fn parse_effort_switch_config(raw: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&raw)?;
        crate::js::to_json(&client::parse_effort_switch_config(Some(&v)))
    })
}

/// Drains.
#[napi(js_name = "resolveEffortDescription")]
pub fn resolve_effort_description(
    config: String,
    effort: String,
    locale: String,
) -> napi::Result<String> {
    run(move || {
        let config_v: Value = crate::js::from_json(&config)?;
        let effort_u = str_arg_json(&effort, "trim")?;
        let locale_u = str_arg_json(&locale, "trim")?;
        opt_to_json_text(client::resolve_effort_description(
            opt_value(config_v).as_ref(),
            &effort_u,
            &locale_u,
        ))
    })
}

/// Drains.
#[napi(js_name = "isDefaultToolEnabled")]
pub fn is_default_tool_enabled(config: String, name: String) -> napi::Result<bool> {
    run(move || {
        let config_v: Value = crate::js::from_json(&config)?;
        let name_v: Value = crate::js::from_json(&name)?;
        let config_owned = opt_value(config_v);
        Ok(client::is_default_tool_enabled(config_owned.as_ref(), &name_v))
    })
}

/// Drains.
#[napi(js_name = "setDefaultToolEnabled")]
pub fn set_default_tool_enabled(
    config: String,
    name: String,
    enabled: bool,
) -> napi::Result<String> {
    run(move || {
        let config_v: Value = crate::js::from_json(&config)?;
        let name_v: Value = crate::js::from_json(&name)?;
        let config_owned = opt_value(config_v);
        crate::js::to_json(&client::set_default_tool_enabled(
            config_owned.as_ref(),
            &name_v,
            enabled,
        ))
    })
}

/// Drains.
#[napi(js_name = "rebaseDefaultToolsConfig")]
pub fn rebase_default_tools_config(
    base: String,
    draft: String,
    next: String,
) -> napi::Result<String> {
    run(move || {
        let base_v: Value = crate::js::from_json(&base)?;
        let draft_v: Value = crate::js::from_json(&draft)?;
        let next_v: Value = crate::js::from_json(&next)?;
        let base_owned = opt_value(base_v);
        let next_owned = opt_value(next_v);
        crate::js::to_json(&client::rebase_default_tools_config(
            base_owned.as_ref(),
            &draft_v,
            next_owned.as_ref(),
        ))
    })
}

/// Drains.
#[napi(js_name = "permissionModeFromConfig")]
pub fn permission_mode_from_config(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        opt_to_json_text(client::permission_mode_from_config(&v))
    })
}

/// Drains.
#[napi(js_name = "loadStickyPermission")]
pub fn load_sticky_permission(raw: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&raw)?;
        let owned = if v.is_null() { None } else { opt_value(v) };
        crate::js::to_json(&client::load_sticky_permission(owned.as_ref()))
    })
}

/// Drains.
#[napi(js_name = "loadStickyPermissionAt")]
pub fn load_sticky_permission_at(raw_at: String, raw_permission: String) -> napi::Result<f64> {
    run(move || {
        let at_v: Value = crate::js::from_json(&raw_at)?;
        let perm_v: Value = crate::js::from_json(&raw_permission)?;
        let at_owned = if at_v.is_null() { None } else { opt_value(at_v) };
        let perm_owned = if perm_v.is_null() { None } else { opt_value(perm_v) };
        Ok(client::load_sticky_permission_at(
            at_owned.as_ref(),
            perm_owned.as_ref(),
        ))
    })
}

/// Drains.
#[napi(js_name = "loadPermissionMap")]
pub fn load_permission_map(raw: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&raw)?;
        let owned = if v.is_null() { None } else { opt_value(v) };
        crate::js::to_json(&client::load_permission_map(owned.as_ref()))
    })
}

/// Drains.
#[napi(js_name = "escapeHtml")]
pub fn escape_html(s: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&s, "replace")?;
        crate::js::to_json(&crate::js::utf16_string(&client::escape_html(&u)))
    })
}

/// Drains.
#[napi(js_name = "escapeRegExp")]
pub fn escape_reg_exp(s: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&s, "replace")?;
        crate::js::to_json(&crate::js::utf16_string(&client::escape_reg_exp(&u)))
    })
}

/// Drains.
#[napi(js_name = "pathSearchKey")]
pub fn path_search_key(value: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&value, "replaceAll")?;
        crate::js::to_json(&crate::js::utf16_string(&client::path_search_key(&u)))
    })
}

/// Drains.
#[napi(js_name = "snippet")]
pub fn snippet(text: String, query: String, radius: Option<f64>) -> napi::Result<String> {
    run(move || {
        let text_u = str_arg_json(&text, "replace")?;
        let query_u = str_arg_json(&query, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::snippet(
            &text_u,
            &query_u,
            radius.unwrap_or(40.0),
        )))
    })
}

/// Drains.
#[napi(js_name = "highlightHtml")]
pub fn highlight_html(text: String, query: String) -> napi::Result<String> {
    run(move || {
        let text_u = str_arg_json(&text, "replace")?;
        let query_u = str_arg_json(&query, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::highlight_html(
            &text_u, &query_u,
        )))
    })
}

/// Drains.
#[napi(js_name = "replaceWithSourceMap")]
pub fn replace_with_source_map(source: String, replacements: String) -> napi::Result<String> {
    run(move || {
        let source_u = str_arg_json(&source, "slice")?;
        let reps_v: Value = crate::js::from_json(&replacements)?;
        let mut reps: Vec<(i64, i64, Option<Vec<u16>>)> = Vec::new();
        if let Some(arr) = reps_v.as_array() {
            for r in arr {
                let start = get_field_pub(r, "start").and_then(crate::js::as_number).unwrap_or(0.0) as i64;
                let end = get_field_pub(r, "end").and_then(crate::js::as_number).unwrap_or(0.0) as i64;
                let text = get_field_pub(r, "text")
                    .and_then(crate::js::string_units);
                reps.push((start, end, text));
            }
        }
        crate::js::to_json(&client::replace_with_source_map(&source_u, &reps))
    })
}

/// Drains.
#[napi(js_name = "trimSpans")]
pub fn trim_spans(source: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&source, "trimStart")?;
        crate::js::to_json(&Value::Array(client::trim_spans(&u)))
    })
}

/// Drains.
#[napi(js_name = "sourceOffsetAt")]
pub fn source_offset_at(mapped: String, offset: f64) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&mapped)?;
        let out = client::source_offset_at(&v, offset)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "sourceOffsetAfter")]
pub fn source_offset_after(mapped: String, offset: f64) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&mapped)?;
        let out = client::source_offset_after(&v, offset)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "isSessionAdminLocation")]
pub fn is_session_admin_location(pathname: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&pathname, "startsWith")?;
        Ok(client::is_session_admin_location(&u))
    })
}

/// Drains.
#[napi(js_name = "readSessionIdFromLocation")]
pub fn read_session_id_from_location(pathname: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&pathname, "startsWith")?;
        opt_to_json_text(client::read_session_id_from_location(&u))
    })
}

/// Drains.
#[napi(js_name = "sessionUrl")]
pub fn session_url(session_id: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&session_id)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&crate::js::utf16_string(&client::session_url(
            units.as_deref(),
        )?))
    })
}

/// Drains.
#[napi(js_name = "sessionLink")]
pub fn session_link(session_id: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&session_id, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::session_link(&u)?))
    })
}

/// Drains.
#[napi(js_name = "visibleOpenGroups")]
pub fn visible_open_groups(
    groups: String,
    active_workspace_id: String,
    status_tabs: bool,
) -> napi::Result<String> {
    run(move || {
        let groups_v: Value = crate::js::from_json(&groups)?;
        let active_v: Value = crate::js::from_json(&active_workspace_id)?;
        let active_owned = opt_value(active_v);
        let out = client::visible_open_groups(
            array_of(&groups_v, "groups")?,
            active_owned.as_ref(),
            status_tabs,
        )?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "panelRoots")]
pub fn panel_roots(session: String, workspace: String) -> napi::Result<String> {
    run(move || {
        let session_v: Value = crate::js::from_json(&session)?;
        let workspace_v: Value = crate::js::from_json(&workspace)?;
        let session_owned = opt_value(session_v);
        let workspace_owned = opt_value(workspace_v);
        crate::js::to_json(&client::panel_roots(
            session_owned.as_ref(),
            workspace_owned.as_ref(),
        ))
    })
}

/// Drains.
#[napi(js_name = "nextJumpPillVisible")]
pub fn next_jump_pill_visible(visible: bool, distance: f64, viewport_height: f64) -> bool {
    client::next_jump_pill_visible(visible, distance, viewport_height)
}

/// Drains.
#[napi(js_name = "scrollKeyDirection")]
pub fn scroll_key_direction(key: String, shift_key: bool) -> napi::Result<i32> {
    run(move || {
        let u = str_arg_json(&key, "trim")?;
        Ok(client::scroll_key_direction(&u, shift_key))
    })
}

/// Drains.
#[napi(js_name = "bindingKeyNames")]
pub fn binding_key_names(binding: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&binding, "split")?;
        crate::js::to_json(&Value::Array(
            client::binding_key_names(&u)
                .iter()
                .map(|x| crate::js::utf16_string(x))
                .collect(),
        ))
    })
}

/// Drains.
#[napi(js_name = "shortcutKeyNames")]
pub fn shortcut_key_names(keys: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&keys)?;
        crate::js::to_json(&Value::Array(client::shortcut_key_names(&v)))
    })
}

/// Drains.
#[napi(js_name = "formatShortcutKey")]
pub fn format_shortcut_key(name: String, apple: bool) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&name, "trim")?;
        crate::js::to_json(&client::format_shortcut_key(&u, apple))
    })
}

/// Drains.
#[napi(js_name = "formatShortcutKeys")]
pub fn format_shortcut_keys(keys: String, apple: bool) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&keys)?;
        crate::js::to_json(&Value::Array(client::format_shortcut_keys(&v, apple)))
    })
}

/// Drains.
#[napi(js_name = "formatShortcutText")]
pub fn format_shortcut_text(keys: String, apple: bool) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&keys)?;
        crate::js::to_json(&Value::Array(client::format_shortcut_text(&v, apple)))
    })
}

/// Drains.
#[napi(js_name = "isSessionSearchKeyEvent")]
pub fn is_session_search_key_event(event: String, apple: bool) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&event)?;
        Ok(client::is_session_search_key_event(&v, apple))
    })
}

/// Drains.
#[napi(js_name = "isFindKeyEvent")]
pub fn is_find_key_event(event: String, apple: bool) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&event)?;
        Ok(client::is_find_key_event(&v, apple))
    })
}

/// Drains.
#[napi(js_name = "isSelectAllKeyEvent")]
pub fn is_select_all_key_event(event: String, apple: bool) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&event)?;
        Ok(client::is_select_all_key_event(&v, apple))
    })
}

/// Drains.
#[napi(js_name = "pinnedRowsMinHeight")]
pub fn pinned_rows_min_height(heights: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&heights)?;
        let arr = opt_array(&v)?;
        crate::js::to_json(&crate::js::number(client::pinned_rows_min_height(arr.as_deref())))
    })
}

/// Drains.
#[napi(js_name = "measureSessionsListRows")]
pub fn measure_sessions_list_rows(
    rows: String,
    list_viewport_top: f64,
    list_scroll_top: f64,
) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&rows)?;
        crate::js::to_json(&client::measure_sessions_list_rows(
            array_of(&v, "rows")?,
            list_viewport_top,
            list_scroll_top,
        ))
    })
}

/// Drains.
#[napi(js_name = "sessionsListMinHeight")]
pub fn sessions_list_min_height(
    span_to_third_row: Option<f64>,
    sessions_padding_y: Option<f64>,
    session_row_height: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        crate::js::to_json(&crate::js::number(client::sessions_list_min_height(
            span_to_third_row,
            sessions_padding_y,
            session_row_height,
        )))
    })
}

/// Drains.
#[napi(js_name = "pinnedSectionResizable")]
pub fn pinned_section_resizable(pinned_count: f64) -> bool {
    client::pinned_section_resizable(pinned_count)
}

/// Drains.
#[napi(js_name = "pinnedRowsDefaultHeight")]
pub fn pinned_rows_default_height(viewport_height: f64) -> napi::Result<String> {
    run(move || {
        crate::js::to_json(&crate::js::number(client::pinned_rows_default_height(
            viewport_height,
        )))
    })
}

/// Drains.
#[napi(js_name = "pinnedRowsMaxHeight")]
pub fn pinned_rows_max_height(
    viewport_height: f64,
    split_budget: Option<f64>,
    min_height: Option<f64>,
    sessions_keep: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        crate::js::to_json(&crate::js::number(client::pinned_rows_max_height(
            viewport_height,
            split_budget,
            min_height,
            sessions_keep,
        )))
    })
}

/// Drains.
#[napi(js_name = "pinnedRowsResizeCeiling")]
pub fn pinned_rows_resize_ceiling(
    layout_cap: f64,
    content_height: Option<f64>,
    min_height: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        crate::js::to_json(&crate::js::number(client::pinned_rows_resize_ceiling(
            layout_cap,
            content_height,
            min_height,
        )))
    })
}

/// Drains.
#[napi(js_name = "pinnedRowsKeyboardTarget")]
pub fn pinned_rows_keyboard_target(
    base: f64,
    step: f64,
    ceiling: f64,
    min_height: f64,
) -> napi::Result<String> {
    run(move || {
        crate::js::to_json(&crate::js::number(client::pinned_rows_keyboard_target(
            base,
            step,
            ceiling,
            min_height,
        )))
    })
}

/// Drains.
#[napi(js_name = "isNoopGesture")]
pub fn is_noop_gesture(start_height: Option<f64>, live_height: Option<f64>) -> bool {
    client::is_noop_gesture(start_height, live_height)
}

/// Drains.
#[napi(js_name = "resolveOAuthLoginCards")]
pub fn resolve_oauth_login_cards(
    support: String,
    region_cards: String,
    fallback_title: String,
    fallback_hint: String,
) -> napi::Result<String> {
    run(move || {
        let support_v: Value = crate::js::from_json(&support)?;
        let cards_v: Value = crate::js::from_json(&region_cards)?;
        let title_v: Value = crate::js::from_json(&fallback_title)?;
        let hint_v: Value = crate::js::from_json(&fallback_hint)?;
        let out = client::resolve_oauth_login_cards(
            &support_v,
            array_of(&cards_v, "regionCards")?,
            &title_v,
            &hint_v,
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "classifyConnectIssue")]
pub fn classify_connect_issue(err: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        crate::js::to_json(&client::classify_connect_issue(&v))
    })
}

/// Drains.
#[napi(js_name = "markSwarmPending")]
pub fn mark_swarm_pending(state: String, session_id: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let token = client::mark_swarm_pending(&mut state_v, &sid_v)?;
        let mut m = serde_json::Map::new();
        m.insert("token".to_string(), token);
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "ackSwarmPending")]
pub fn ack_swarm_pending(
    state: String,
    session_id: String,
    token: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let result = client::ack_swarm_pending(&mut state_v, &sid_v, token)?;
        let mut m = serde_json::Map::new();
        m.insert("result".to_string(), Value::Bool(result));
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "foldDaemonSwarmMode")]
pub fn fold_daemon_swarm_mode(
    state: String,
    session_id: String,
    daemon_mode: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let mode_v: Value = crate::js::from_json(&daemon_mode)?;
        client::fold_daemon_swarm_mode(&mut state_v, &sid_v, &mode_v)?;
        crate::js::to_json(&state_v)
    })
}

/// Drains.
#[napi(js_name = "markTowerPending")]
pub fn mark_tower_pending(state: String, session_id: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let token = client::mark_tower_pending(&mut state_v, &sid_v)?;
        let mut m = serde_json::Map::new();
        m.insert("token".to_string(), token);
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "ackTowerPending")]
pub fn ack_tower_pending(
    state: String,
    session_id: String,
    token: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let result = client::ack_tower_pending(&mut state_v, &sid_v, token)?;
        let mut m = serde_json::Map::new();
        m.insert("result".to_string(), Value::Bool(result));
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "foldDaemonTowerMode")]
pub fn fold_daemon_tower_mode(
    state: String,
    session_id: String,
    daemon_mode: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let mode_v: Value = crate::js::from_json(&daemon_mode)?;
        client::fold_daemon_tower_mode(&mut state_v, &sid_v, &mode_v)?;
        crate::js::to_json(&state_v)
    })
}

/// Drains.
#[napi(js_name = "markPlanPending")]
pub fn mark_plan_pending(state: String, session_id: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let token = client::mark_plan_pending(&mut state_v, &sid_v)?;
        let mut m = serde_json::Map::new();
        m.insert("token".to_string(), token);
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "ackPlanPending")]
pub fn ack_plan_pending(
    state: String,
    session_id: String,
    token: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let result = client::ack_plan_pending(&mut state_v, &sid_v, token)?;
        let mut m = serde_json::Map::new();
        m.insert("result".to_string(), Value::Bool(result));
        m.insert("state".to_string(), state_v);
        crate::js::to_json(&Value::Object(m))
    })
}

/// Drains.
#[napi(js_name = "foldDaemonPlanMode")]
pub fn fold_daemon_plan_mode(
    state: String,
    session_id: String,
    daemon_mode: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sid_v: Value = crate::js::from_json(&session_id)?;
        let mode_v: Value = crate::js::from_json(&daemon_mode)?;
        client::fold_daemon_plan_mode(&mut state_v, &sid_v, &mode_v)?;
        crate::js::to_json(&state_v)
    })
}

/// Drains.
#[napi(js_name = "getUpgradeUrl")]
pub fn get_upgrade_url(region: String, is_desktop: bool) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&region)?;
        let owned = opt_value(v);
        crate::js::to_json(&crate::js::utf16_string(&client::get_upgrade_url(
            owned.as_ref(),
            is_desktop,
        )))
    })
}

/// Drains.
#[napi(js_name = "classifyFaviconPixels")]
pub fn classify_favicon_pixels(rgba: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&rgba)?;
        let arr = array_of(&v, "rgba")?.clone();
        let nums: Vec<f64> = arr
            .iter()
            .map(|el| crate::js::as_number(el).unwrap_or(f64::NAN))
            .collect();
        match client::classify_favicon_pixels(&nums) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "adaptsToColorScheme")]
pub fn adapts_to_color_scheme(src: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&src, "indexOf")?;
        Ok(client::adapts_to_color_scheme(&u))
    })
}

/// Drains.
#[napi(js_name = "parseFontNames")]
pub fn parse_font_names(bytes: Vec<u8>) -> napi::Result<String> {
    run(move || crate::js::to_json(&Value::Array(client::parse_font_names(&bytes))))
}

/// Drains.
#[napi(js_name = "fontMetadataText")]
pub fn font_metadata_text(
    metadata: String,
    locale: String,
    kind: String,
) -> napi::Result<String> {
    run(move || {
        let metadata_v: Value = crate::js::from_json(&metadata)?;
        let locale_u = str_arg_json(&locale, "toLowerCase")?;
        let kind_u = str_arg_json(&kind, "trim")?;
        let owned = opt_value(metadata_v);
        crate::js::to_json(&client::font_metadata_text(
            owned.as_ref(),
            &locale_u,
            &kind_u,
        ))
    })
}

/// Drains.
#[napi(js_name = "getBundledFont")]
pub fn get_bundled_font(family: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&family, "trim")?;
        opt_to_json_text(client::get_bundled_font(&u))
    })
}

/// Drains.
#[napi(js_name = "bundledFontsOfKind")]
pub fn bundled_fonts_of_kind(kind: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&kind, "trim")?;
        crate::js::to_json(&Value::Array(client::bundled_fonts_of_kind(&u)))
    })
}

/// Drains.
#[napi(js_name = "allBundledFonts")]
pub fn all_bundled_fonts() -> napi::Result<String> {
    run(|| crate::js::to_json(&Value::Array(client::all_bundled_fonts())))
}

/// Drains.
#[napi(js_name = "codeLanguageFromPath")]
pub fn code_language_from_path(path: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&path)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        opt_to_json_text(client::code_language_from_path(units.as_deref()))
    })
}

/// Drains.
#[napi(js_name = "providerPresets")]
pub fn provider_presets() -> napi::Result<String> {
    run(|| {
        crate::js::to_json(&Value::Array(
            client::PROVIDER_PRESETS
                .iter()
                .map(client::provider_preset_value)
                .collect(),
        ))
    })
}

/// Drains.
#[napi(js_name = "kimiCodingProviderFor")]
pub fn kimi_coding_provider_for(catalog_id: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&catalog_id, "trim")?;
        match client::kimi_coding_provider_for(&u) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "catalogNameToProviderId")]
pub fn catalog_name_to_provider_id(name: String, fallback: String) -> napi::Result<String> {
    run(move || {
        let n = str_arg_json(&name, "replace")?;
        let f = str_arg_json(&fallback, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::catalog_name_to_provider_id(&n, &f),
        ))
    })
}

/// Drains.
#[napi(js_name = "presetProviderId")]
pub fn preset_provider_id(preset_key: String, entry: String) -> napi::Result<String> {
    run(move || {
        let key_u = str_arg_json(&preset_key, "trim")?;
        let entry_v: Value = crate::js::from_json(&entry)?;
        let entry_owned = opt_value(entry_v);
        let entry_name = entry_owned
            .as_ref()
            .and_then(|e| get_field_pub(e, "name"))
            .and_then(crate::js::string_units);
        let out = client::preset_provider_id(&key_u, entry_name.as_deref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "presetDisplayName")]
pub fn preset_display_name(
    preset_key: String,
    entry: String,
    fallback: String,
) -> napi::Result<String> {
    run(move || {
        let key_u = str_arg_json(&preset_key, "trim")?;
        let entry_v: Value = crate::js::from_json(&entry)?;
        let fallback_v: Value = crate::js::from_json(&fallback)?;
        let entry_owned = opt_value(entry_v);
        let entry_name = entry_owned.as_ref().and_then(|e| get_field_pub(e, "name"));
        let out = client::preset_display_name(&key_u, entry_name, &fallback_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "presetCatalogEntry")]
pub fn preset_catalog_entry(preset_key: String, entries: String) -> napi::Result<String> {
    run(move || {
        let key_u = str_arg_json(&preset_key, "trim")?;
        let entries_v: Value = crate::js::from_json(&entries)?;
        opt_to_json_text(client::preset_catalog_entry(
            &key_u,
            array_of(&entries_v, "entries")?,
        )?)
    })
}

/// Drains.
#[napi(js_name = "presetCatalogId")]
pub fn preset_catalog_id(preset_key: String, entries: String) -> napi::Result<String> {
    run(move || {
        let key_u = str_arg_json(&preset_key, "trim")?;
        let entries_v: Value = crate::js::from_json(&entries)?;
        let out = client::preset_catalog_id(&key_u, array_of(&entries_v, "entries")?)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "matchProviderPreset")]
pub fn match_provider_preset(
    provider_id: String,
    catalog_entries: String,
) -> napi::Result<String> {
    run(move || {
        let pid_u = str_arg_json(&provider_id, "trim")?;
        let entries_v: Value = crate::js::from_json(&catalog_entries)?;
        let entries_owned = opt_value(entries_v);
        let entries_arr = match &entries_owned {
            Some(v) => Some(array_of(v, "catalogEntries")?.clone()),
            None => None,
        };
        match client::match_provider_preset(&pid_u, entries_arr.as_deref()) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "matchProviderPresetByBaseUrl")]
pub fn match_provider_preset_by_base_url(
    base_url: String,
    catalog_entries: String,
) -> napi::Result<String> {
    run(move || {
        let entries_v: Value = crate::js::from_json(&catalog_entries)?;
        let base_v: Value = crate::js::from_json(&base_url)?;
        let base_owned = opt_value(base_v);
        let base_units = base_owned
            .as_ref()
            .map(|b| crate::js::string_units(b).unwrap_or_default());
        match client::match_provider_preset_by_base_url(
            base_units.as_deref(),
            array_of(&entries_v, "catalogEntries")?,
        ) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "formatKeyValueLines")]
pub fn format_key_value_lines(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        let owned = opt_value(v);
        let out = client::format_key_value_lines(owned.as_ref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "parseKeyValueLines")]
pub fn parse_key_value_lines(text: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&text)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        opt_to_json_text(client::parse_key_value_lines(units.as_deref()))
    })
}

/// Drains.
#[napi(js_name = "emptyModelRow")]
pub fn empty_model_row() -> napi::Result<String> {
    run(|| crate::js::to_json(&client::empty_model_row()))
}

/// Drains.
#[napi(js_name = "providerModelRows")]
pub fn provider_model_rows(provider: String, config_models: String) -> napi::Result<String> {
    run(move || {
        let provider_v: Value = crate::js::from_json(&provider)?;
        let config_v: Value = crate::js::from_json(&config_models)?;
        let config_owned = opt_value(config_v);
        let out = client::provider_model_rows(&provider_v, config_owned.as_ref())?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "providerIdFromName")]
pub fn provider_id_from_name(name: String, taken_ids: String) -> napi::Result<String> {
    run(move || {
        let name_u = str_arg_json(&name, "trim")?;
        let taken_v: Value = crate::js::from_json(&taken_ids)?;
        crate::js::to_json(&crate::js::utf16_string(&client::provider_id_from_name(
            &name_u,
            array_of(&taken_v, "takenIds")?,
        )))
    })
}

/// Drains.
#[napi(js_name = "importedProviderDisplayName")]
pub fn imported_provider_display_name(
    name: String,
    id: String,
    existing: bool,
    name_edited: bool,
) -> napi::Result<String> {
    run(move || {
        let name_u = str_arg_json(&name, "trim")?;
        let id_u = str_arg_json(&id, "trim")?;
        opt_to_json_text(client::imported_provider_display_name(
            &name_u,
            &id_u,
            existing,
            name_edited,
        ))
    })
}

/// Drains.
#[napi(js_name = "adaptBaseUrlForType")]
pub fn adapt_base_url_for_type(base_url: String, type_: String) -> napi::Result<String> {
    run(move || {
        let b = str_arg_json(&base_url, "replace")?;
        let t = str_arg_json(&type_, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(
            &client::adapt_base_url_for_type(&b, &t),
        ))
    })
}

/// Drains.
#[napi(js_name = "catalogModelToRow")]
pub fn catalog_model_to_row(model: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&model)?;
        let out = client::catalog_model_to_row(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "validateProviderForm")]
pub fn validate_provider_form(
    state: String,
    require_api_key: bool,
    require_base_url: bool,
    editing: bool,
) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&state)?;
        match client::validate_provider_form(&v, require_api_key, require_base_url, editing)? {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "buildAddProviderInput")]
pub fn build_add_provider_input(state: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&state)?;
        let out = client::build_add_provider_input(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "buildUpdateProviderInput")]
pub fn build_update_provider_input(
    state: String,
    existing: String,
    include_blank_api_key: bool,
    existing_default_model: String,
) -> napi::Result<String> {
    run(move || {
        let state_v: Value = crate::js::from_json(&state)?;
        let existing_v: Value = crate::js::from_json(&existing)?;
        let existing_owned = opt_value(existing_v);
        let default_v: Value = crate::js::from_json(&existing_default_model)?;
        let default_units = match crate::js::string_units(&default_v) {
            Some(u) => Some(u),
            None => None,
        };
        let out = client::build_update_provider_input(
            &state_v,
            existing_owned.as_ref(),
            include_blank_api_key,
            default_units.as_deref(),
        )?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "isManagedOAuthProvider")]
pub fn is_managed_oauth_provider(provider: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&provider)?;
        Ok(client::is_managed_oauth_provider(&v))
    })
}

/// Drains.
#[napi(js_name = "whitespaceModeOf")]
pub fn whitespace_mode_of(computed: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&computed, "trim")?;
        crate::js::to_json(&client::whitespace_mode_of(&u))
    })
}

/// Drains.
#[napi(js_name = "collapseWhitespaceWithMap")]
pub fn collapse_whitespace_with_map(text: String, mode: String) -> napi::Result<String> {
    run(move || {
        let text_u = str_arg_json(&text, "test")?;
        let mode_u = str_arg_json(&mode, "trim")?;
        let mode_str = String::from_utf16_lossy(&mode_u).chars().collect::<String>();
        crate::js::to_json(&client::collapse_whitespace_with_map(&text_u, &mode_str))
    })
}

/// Drains.
#[napi(js_name = "foldCaseWithMap")]
pub fn fold_case_with_map(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "toLowerCase")?;
        crate::js::to_json(&client::fold_case_with_map(&u))
    })
}

/// Drains.
#[napi(js_name = "needlePattern")]
pub fn needle_pattern(folded_query: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&folded_query, "slice")?;
        match client::needle_pattern(&u) {
            Some(out) => crate::js::to_json(&crate::js::utf16_string(&out)),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "findMatchesInSegments")]
pub fn find_matches_in_segments(segments: String, query: String) -> napi::Result<String> {
    run(move || {
        let segments_v: Value = crate::js::from_json(&segments)?;
        let query_u = str_arg_json(&query, "trim")?;
        let out = client::find_matches_in_segments(array_of(&segments_v, "segments")?, &query_u)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "findOccurrences")]
pub fn find_occurrences(text: String, query: String) -> napi::Result<String> {
    run(move || {
        let text_u = str_arg_json(&text, "slice")?;
        let query_u = str_arg_json(&query, "trim")?;
        let out = client::find_occurrences(&text_u, &query_u)?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "searchEmojis")]
pub fn search_emojis(query: String, limit: Option<f64>) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&query, "trim")?;
        crate::js::to_json(&Value::Array(client::search_emojis(
            &u,
            limit.unwrap_or(24.0),
        )))
    })
}

/// Drains.
#[napi(js_name = "pushRecentEmoji")]
pub fn push_recent_emoji(
    list: String,
    emoji: String,
    max: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let list_v: Value = crate::js::from_json(&list)?;
        let emoji_v: Value = crate::js::from_json(&emoji)?;
        let out = client::push_recent_emoji(
            array_of(&list_v, "list")?,
            &emoji_v,
            max.unwrap_or(8.0),
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "emojiEntries")]
pub fn emoji_entries() -> napi::Result<String> {
    run(|| {
        crate::js::to_json(&Value::Array(
            client::EMOJI_ENTRIES
                .iter()
                .map(|e| {
                    let mut m = serde_json::Map::new();
                    m.insert("emoji".to_string(), Value::String(e.emoji.to_string()));
                    m.insert("group".to_string(), Value::String(e.group.to_string()));
                    m.insert(
                        "keywords".to_string(),
                        Value::String(e.keywords.to_string()),
                    );
                    Value::Object(m)
                })
                .collect(),
        ))
    })
}

/// Drains.
#[napi(js_name = "emojiGroups")]
pub fn emoji_groups() -> Vec<String> {
    ["faces", "nature", "food", "activity", "objects", "symbols"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

// ---- client part-8 bindings (hand-written; see PORTING.md) -----------------

/// Drains.
#[napi(js_name = "uiPreferenceDefinition")]
pub fn ui_preference_definition(key: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&key, "test")?;
        Ok(client::ui_preference_definition(&u).to_string())
    })
}

/// Drains.
#[napi(js_name = "isUiPreferenceKey")]
pub fn is_ui_preference_key(key: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&key, "test")?;
        Ok(client::is_ui_preference_key(&u))
    })
}

/// Drains.
#[napi(js_name = "isPlainPreferenceObject")]
pub fn is_plain_preference_object(value: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        Ok(client::is_plain_preference_object(&v))
    })
}

/// Drains.
#[napi(js_name = "sameUiPreferenceValue")]
pub fn same_ui_preference_value(a: String, b: String) -> napi::Result<bool> {
    run(move || {
        let a_v: Value = crate::js::from_json(&a)?;
        let b_v: Value = crate::js::from_json(&b)?;
        client::same_ui_preference_value(&a_v, &b_v)
    })
}

/// Drains.
#[napi(js_name = "applyUiPreferenceOp")]
pub fn apply_ui_preference_op(current: String, op: String) -> napi::Result<String> {
    run(move || {
        let current_v: Value = crate::js::from_json(&current)?;
        let op_v: Value = crate::js::from_json(&op)?;
        let current_owned = opt_value(current_v);
        let out = client::apply_ui_preference_op(current_owned.as_ref(), &op_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferenceWriteOps")]
pub fn ui_preference_write_ops(
    key: String,
    previous: String,
    next: String,
) -> napi::Result<String> {
    run(move || {
        let key_u = str_arg_json(&key, "test")?;
        let prev_v: Value = crate::js::from_json(&previous)?;
        let next_v: Value = crate::js::from_json(&next)?;
        let prev_owned = opt_value(prev_v);
        let next_owned = opt_value(next_v);
        let out = client::ui_preference_write_ops(
            &key_u,
            prev_owned.as_ref(),
            next_owned.as_ref(),
        )?;
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesCreateState")]
pub fn ui_preferences_create_state() -> napi::Result<String> {
    run(|| crate::js::to_json(&client::ui_preferences_create_state()))
}

/// Drains.
#[napi(js_name = "uiPreferencesBind")]
pub fn ui_preferences_bind(
    state: String,
    server_key: String,
    cached: String,
    outbox: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let sk_v: Value = crate::js::from_json(&server_key)?;
        let cached_v: Value = crate::js::from_json(&cached)?;
        let outbox_v: Value = crate::js::from_json(&outbox)?;
        let cached_owned = opt_value(cached_v);
        let outbox_owned = opt_value(outbox_v);
        let out = client::ui_preferences_bind(
            &mut state_v,
            &sk_v,
            cached_owned.as_ref(),
            outbox_owned.as_ref(),
        )?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesWrite")]
pub fn ui_preferences_write(
    state: String,
    key: String,
    next: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let key_v: Value = crate::js::from_json(&key)?;
        let next_v: Value = crate::js::from_json(&next)?;
        let next_owned = opt_value(next_v);
        let out = client::ui_preferences_write(&mut state_v, &key_v, next_owned.as_ref())?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesTakeQueued")]
pub fn ui_preferences_take_queued(state: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let out = client::ui_preferences_take_queued(&mut state_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesSettle")]
pub fn ui_preferences_settle(
    state: String,
    ops: String,
    result: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let ops_v: Value = crate::js::from_json(&ops)?;
        let result_v: Value = crate::js::from_json(&result)?;
        let result_owned = opt_value(result_v);
        let out = client::ui_preferences_settle(
            &mut state_v,
            array_of(&ops_v, "ops")?,
            result_owned.as_ref(),
        )?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesRequeue")]
pub fn ui_preferences_requeue(state: String, ops: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let ops_v: Value = crate::js::from_json(&ops)?;
        let out = client::ui_preferences_requeue(&mut state_v, array_of(&ops_v, "ops")?)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesApplySnapshot")]
pub fn ui_preferences_apply_snapshot(state: String, snapshot: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let snapshot_v: Value = crate::js::from_json(&snapshot)?;
        let out = client::ui_preferences_apply_snapshot(&mut state_v, &snapshot_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesApplyEvent")]
pub fn ui_preferences_apply_event(
    state: String,
    revision: f64,
    changed: String,
) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let changed_v: Value = crate::js::from_json(&changed)?;
        let out = client::ui_preferences_apply_event(&mut state_v, revision, &changed_v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "uiPreferencesFallBack")]
pub fn ui_preferences_fall_back(state: String) -> napi::Result<String> {
    run(move || {
        let mut state_v: Value = crate::js::from_json(&state)?;
        let out = client::ui_preferences_fall_back(&mut state_v)?;
        crate::js::to_json(&out)
    })
}

// ---- client part-9 bindings (hand-written; see PORTING.md) -----------------

/// Drains.
#[napi(js_name = "decodeStringList")]
pub fn decode_string_list(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        opt_to_json_text(client::decode_string_list(&v))
    })
}

/// Drains.
#[napi(js_name = "decodeBoolean")]
pub fn decode_boolean(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        opt_to_json_text(client::decode_boolean(&v))
    })
}

/// Drains.
#[napi(js_name = "decodeOneOf")]
pub fn decode_one_of(value: String, allowed: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        let allowed_v: Value = crate::js::from_json(&allowed)?;
        let allowed_strs: Vec<String> = match &allowed_v {
            Value::Array(a) => a
                .iter()
                .map(|e| String::from_utf16_lossy(&crate::js::js_to_string(e)).chars().collect::<String>())
                .collect(),
            _ => Vec::new(),
        };
        let allowed_refs: Vec<&str> = allowed_strs.iter().map(|s| s.as_str()).collect();
        opt_to_json_text(client::decode_one_of(&v, &allowed_refs))
    })
}

/// Drains.
#[napi(js_name = "decodeRecencyFloor")]
pub fn decode_recency_floor(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        opt_to_json_text(client::decode_recency_floor(&v))
    })
}

/// Drains.
#[napi(js_name = "decodePinnedOrder")]
pub fn decode_pinned_order(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        opt_to_json_text(client::decode_pinned_order(&v))
    })
}

/// Drains.
#[napi(js_name = "loadUnread")]
pub fn load_unread(raw: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&raw)?;
        let owned = if v.is_null() { None } else { opt_value(v) };
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&client::load_unread(units.as_deref()))
    })
}

/// Drains.
#[napi(js_name = "mergeUnread")]
pub fn merge_unread(current: String, changes: String) -> napi::Result<String> {
    run(move || {
        let current_v: Value = crate::js::from_json(&current)?;
        let changes_v: Value = crate::js::from_json(&changes)?;
        crate::js::to_json(&client::merge_unread(&current_v, &changes_v))
    })
}

/// Drains.
#[napi(js_name = "normalizeBrowserTabTitleSegments")]
pub fn normalize_browser_tab_title_segments(parsed: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&parsed)?;
        let owned = opt_value(v);
        crate::js::to_json(&Value::Array(client::normalize_browser_tab_title_segments(
            owned.as_ref(),
        )))
    })
}

/// Drains.
#[napi(js_name = "parseBrowserTabTitleSegments")]
pub fn parse_browser_tab_title_segments(raw: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&raw)?;
        let owned = if v.is_null() { None } else { opt_value(v) };
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&Value::Array(client::parse_browser_tab_title_segments(
            units.as_deref(),
        )))
    })
}

/// Drains.
#[napi(js_name = "formatBrowserTabTitleMode")]
pub fn format_browser_tab_title_mode(segments: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&segments)?;
        let out = client::format_browser_tab_title_mode(array_of(&v, "segments")?);
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "loadWorkspaceNameOverridesById")]
pub fn load_workspace_name_overrides_by_id(parsed: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&parsed)?;
        crate::js::to_json(&client::load_name_overrides_by_id(&v))
    })
}

/// Drains.
#[napi(js_name = "migrateWorkspaceLocalOverrides")]
pub fn migrate_workspace_local_overrides(
    workspaces: String,
    legacy_hidden: String,
    legacy_overrides: String,
    current_hidden: String,
    current_overrides: String,
) -> napi::Result<String> {
    run(move || {
        let workspaces_v: Value = crate::js::from_json(&workspaces)?;
        let legacy_hidden_v: Value = crate::js::from_json(&legacy_hidden)?;
        let legacy_overrides_v: Value = crate::js::from_json(&legacy_overrides)?;
        let current_hidden_v: Value = crate::js::from_json(&current_hidden)?;
        let current_overrides_v: Value = crate::js::from_json(&current_overrides)?;
        let legacy_hidden_owned = if legacy_hidden_v.is_null() {
            None
        } else {
            opt_value(legacy_hidden_v)
        };
        let legacy_overrides_owned = if legacy_overrides_v.is_null() {
            None
        } else {
            opt_value(legacy_overrides_v)
        };
        match client::migrate_workspace_local_overrides(
            array_of(&workspaces_v, "workspaces")?,
            legacy_hidden_owned.as_ref(),
            legacy_overrides_owned.as_ref(),
            array_of(&current_hidden_v, "currentHidden")?,
            &current_overrides_v,
        ) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "composerSessionScope")]
pub fn composer_session_scope(sid: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&sid)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&crate::js::utf16_string(&client::composer_session_scope(
            units.as_deref(),
        )))
    })
}

fn draft_key(prefix: &str, sid: &str) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(sid)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&crate::js::utf16_string(&client::draft_storage_key(
            prefix,
            units.as_deref(),
        )))
    })
}

/// Drains.
#[napi(js_name = "draftStorageKey")]
pub fn draft_storage_key_fn(sid: String) -> napi::Result<String> {
    draft_key("kimi-web.draft", &sid)
}

/// Drains.
#[napi(js_name = "attachmentDraftStorageKey")]
pub fn attachment_draft_storage_key_fn(sid: String) -> napi::Result<String> {
    draft_key("kimi-web.attachment-draft", &sid)
}

/// Drains.
#[napi(js_name = "draftAttachmentsStorageKey")]
pub fn draft_attachments_storage_key_fn(sid: String) -> napi::Result<String> {
    draft_key("kimi-web.draft-atts", &sid)
}

/// Drains.
#[napi(js_name = "draftSnapshotStorageKey")]
pub fn draft_snapshot_storage_key_fn(sid: String) -> napi::Result<String> {
    draft_key("kimi-web.draft-snapshot", &sid)
}

// ---- client part-10 bindings (hand-written; see PORTING.md) ----------------

fn map1(
    wire: &str,
    f: impl FnOnce(&Value) -> Result<Value, String>,
) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&wire)?;
        let out = f(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "toAppSession")]
pub fn to_app_session(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_session)
}

/// Drains.
#[napi(js_name = "toAppWorktreeSetupRequest")]
pub fn to_app_worktree_setup_request(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_worktree_setup_request)
}

/// Drains.
#[napi(js_name = "toWireWorktreeSetupRequest")]
pub fn to_wire_worktree_setup_request(app: String) -> napi::Result<String> {
    map1(&app, client::to_wire_worktree_setup_request)
}

/// Drains.
#[napi(js_name = "toAppSessionWorktree")]
pub fn to_app_session_worktree(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_session_worktree)
}

/// Drains.
#[napi(js_name = "sessionWorktreeActionSegment")]
pub fn session_worktree_action_segment(action: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&action)?;
        crate::js::to_json(&client::session_worktree_action_segment(&v))
    })
}

/// Drains.
#[napi(js_name = "toWireSessionWorktreeRetry")]
pub fn to_wire_session_worktree_retry(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let owned = opt_value(v);
        crate::js::to_json(&client::to_wire_session_worktree_retry(owned.as_ref()))
    })
}

/// Drains.
#[napi(js_name = "toAppWorktree")]
pub fn to_app_worktree(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_worktree)
}

/// Drains.
#[napi(js_name = "toWorktreeList")]
pub fn to_worktree_list(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_worktree_list)
}

/// Drains.
#[napi(js_name = "toAppWorktreeRisk")]
pub fn to_app_worktree_risk(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_worktree_risk)
}

/// Drains.
#[napi(js_name = "toWorktreeInspection")]
pub fn to_worktree_inspection(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_worktree_inspection)
}

/// Drains.
#[napi(js_name = "toWorktreeLookup")]
pub fn to_worktree_lookup(wire: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&wire)?;
        match client::to_worktree_lookup(&v)? {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "toWorkspaceGitBranches")]
pub fn to_workspace_git_branches(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_workspace_git_branches)
}

/// Drains.
#[napi(js_name = "toDeleteSessionResult")]
pub fn to_delete_session_result(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_delete_session_result)
}

/// Drains.
#[napi(js_name = "toGitStatusEntry")]
pub fn to_git_status_entry(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_git_status_entry)
}

/// Drains.
#[napi(js_name = "toGitStatusBatchResult")]
pub fn to_git_status_batch_result(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_git_status_batch_result)
}

/// Drains.
#[napi(js_name = "toPullRequestResult")]
pub fn to_pull_request_result(data: String, details: String) -> napi::Result<String> {
    run(move || {
        let data_v: Value = crate::js::from_json(&data)?;
        let details_v: Value = crate::js::from_json(&details)?;
        let data_owned = opt_value(data_v);
        crate::js::to_json(&client::to_pull_request_result(
            data_owned.as_ref(),
            &details_v,
        ))
    })
}

/// Drains.
#[napi(js_name = "toPullRequestBatchResult")]
pub fn to_pull_request_batch_result(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_pull_request_batch_result)
}

/// Drains.
#[napi(js_name = "toAppWorkspace")]
pub fn to_app_workspace(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_workspace)
}

/// Drains.
#[napi(js_name = "toAppWorktreeManaged")]
pub fn to_app_worktree_managed(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_worktree_managed)
}

/// Drains.
#[napi(js_name = "toAppWorktreeListing")]
pub fn to_app_worktree_listing(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_worktree_listing)
}

/// Drains.
#[napi(js_name = "toAppCreatedWorktree")]
pub fn to_app_created_worktree(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_created_worktree)
}

/// Drains.
#[napi(js_name = "toAppWorktreeRemovalCheck")]
pub fn to_app_worktree_removal_check(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_worktree_removal_check)
}

/// Drains.
#[napi(js_name = "toAppPromptContent")]
pub fn to_app_prompt_content(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_prompt_content)
}

/// Drains.
#[napi(js_name = "toAppWorktreeHeldPrompt")]
pub fn to_app_worktree_held_prompt(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_worktree_held_prompt)
}

/// Drains.
#[napi(js_name = "toWireMessageContent")]
pub fn to_wire_message_content(app: String) -> napi::Result<String> {
    map1(&app, client::to_wire_message_content)
}

/// Drains.
#[napi(js_name = "toWirePromptSubmission")]
pub fn to_wire_prompt_submission(input: String) -> napi::Result<String> {
    map1(&input, client::to_wire_prompt_submission)
}

/// Drains.
#[napi(js_name = "toWireApprovalResponse")]
pub fn to_wire_approval_response(input: String) -> napi::Result<String> {
    map1(&input, client::to_wire_approval_response)
}

/// Drains.
#[napi(js_name = "toAppInteractionEvent")]
pub fn to_app_interaction_event(interaction: String) -> napi::Result<String> {
    map1(&interaction, client::to_app_interaction_event)
}

/// Drains.
#[napi(js_name = "toWireQuestionResponse")]
pub fn to_wire_question_response(input: String) -> napi::Result<String> {
    map1(&input, client::to_wire_question_response)
}

/// Drains.
#[napi(js_name = "toSessionTask")]
pub fn to_session_task(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_session_task)
}

/// Drains.
#[napi(js_name = "toAppFsEntry")]
pub fn to_app_fs_entry(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_fs_entry)
}

/// Drains.
#[napi(js_name = "toAppSessionRatingOffer")]
pub fn to_app_session_rating_offer(result: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&result)?;
        match client::to_app_session_rating_offer(&v)? {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "toWireSessionRatingReport")]
pub fn to_wire_session_rating_report(report: String) -> napi::Result<String> {
    map1(&report, client::to_wire_session_rating_report)
}

/// Drains.
#[napi(js_name = "toAppAgentState")]
pub fn to_app_agent_state(frame: String) -> napi::Result<String> {
    map1(&frame, client::to_app_agent_state)
}

/// Drains.
#[napi(js_name = "toAppGoal")]
pub fn to_app_goal(snapshot: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&snapshot)?;
        let owned = opt_value(v);
        match client::to_app_goal(owned.as_ref()) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "toAppUpcomingGoals")]
pub fn to_app_upcoming_goals(queue: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&queue)?;
        let owned = opt_value(v);
        crate::js::to_json(&Value::Array(client::to_app_upcoming_goals(owned.as_ref())))
    })
}

/// Drains.
#[napi(js_name = "toAppCapabilityInstallProgress")]
pub fn to_app_capability_install_progress(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_capability_install_progress)
}

/// Drains.
#[napi(js_name = "toAppCapabilityStatus")]
pub fn to_app_capability_status(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_capability_status)
}

/// Drains.
#[napi(js_name = "toAppPluginSummary")]
pub fn to_app_plugin_summary(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_plugin_summary)
}

/// Drains.
#[napi(js_name = "toAppPluginCapabilities")]
pub fn to_app_plugin_capabilities(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_plugin_capabilities)
}

/// Drains.
#[napi(js_name = "toAppPluginInfo")]
pub fn to_app_plugin_info(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_plugin_info)
}

/// Drains.
#[napi(js_name = "toAppPluginMarketplaceEntry")]
pub fn to_app_plugin_marketplace_entry(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_plugin_marketplace_entry)
}

/// Drains.
#[napi(js_name = "toAppMcpAuthStatus")]
pub fn to_app_mcp_auth_status(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_mcp_auth_status)
}

/// Drains.
#[napi(js_name = "toWireMcpServerLocator")]
pub fn to_wire_mcp_server_locator(locator: String) -> napi::Result<String> {
    map1(&locator, client::to_wire_mcp_server_locator)
}

/// Drains.
#[napi(js_name = "toAppMcpAuthBeginResult")]
pub fn to_app_mcp_auth_begin_result(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_mcp_auth_begin_result)
}

/// Drains.
#[napi(js_name = "toAppEvent")]
pub fn to_app_event(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_event)
}

/// Drains.
#[napi(js_name = "toAppHost")]
pub fn to_app_host(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_host)
}

/// Drains.
#[napi(js_name = "toAppModel")]
pub fn to_app_model(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_model)
}

/// Drains.
#[napi(js_name = "toAppProvider")]
pub fn to_app_provider(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_provider)
}

/// Drains.
#[napi(js_name = "toAppCatalogProvider")]
pub fn to_app_catalog_provider(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_catalog_provider)
}

/// Drains.
#[napi(js_name = "toAppConfig")]
pub fn to_app_config(wire: String) -> napi::Result<String> {
    map1(&wire, client::to_app_config)
}

/// Drains.
#[napi(js_name = "wireEventSessionId")]
pub fn wire_event_session_id(wire: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&wire)?;
        let out = client::wire_event_session_id(&v)?;
        crate::js::to_json(&out)
    })
}

/// Drains.
#[napi(js_name = "routeForMethod")]
pub fn route_for_method(method: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&method, "trim")?;
        match client::route_for_method(&u) {
            Some(route) => crate::js::to_json(&Value::String(route.to_string())),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "isRoutedMethod")]
pub fn is_routed_method(method: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&method, "trim")?;
        Ok(client::is_routed_method(&u))
    })
}

/// Drains.
#[napi(js_name = "routeTable")]
pub fn route_table() -> napi::Result<String> {
    run(|| {
        crate::js::to_json(&Value::Array(
            client::ROUTES
                .iter()
                .map(|(name, route)| {
                    Value::Array(vec![
                        Value::String(name.to_string()),
                        Value::String(route.to_string()),
                    ])
                })
                .collect(),
        ))
    })
}

// ---- client part-11 bindings (hand-written; see PORTING.md) ----------------

/// Stateful Fenwick tree (napi class).
#[napi(js_name = "HistoryHeightsNative")]
pub struct HistoryHeightsNative {
    inner: std::sync::Mutex<client::HistoryHeights>,
}

#[napi]
impl HistoryHeightsNative {
    #[napi(constructor)]
    pub fn new() -> Self {
        HistoryHeightsNative {
            inner: std::sync::Mutex::new(client::HistoryHeights::new()),
        }
    }

    #[napi]
    pub fn reset(&self, sizes: Vec<f64>) -> napi::Result<()> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: heights lock poisoned".to_string())?;
            guard.reset(&sizes);
            Ok(())
        })
    }

    #[napi(getter)]
    pub fn length(&self) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: heights lock poisoned".to_string())?;
            Ok(guard.len() as f64)
        })
    }

    #[napi]
    pub fn get(&self, index: f64) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: heights lock poisoned".to_string())?;
            if index < 0.0 || index.fract() != 0.0 {
                return Ok(0.0);
            }
            Ok(guard.get(index as usize))
        })
    }

    #[napi]
    pub fn set(&self, index: f64, size: f64) -> napi::Result<()> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: heights lock poisoned".to_string())?;
            if index >= 0.0 && index.fract() == 0.0 {
                guard.set(index as usize, size);
            }
            Ok(())
        })
    }

    #[napi]
    pub fn top(&self, index: f64) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: heights lock poisoned".to_string())?;
            if index <= 0.0 {
                return Ok(0.0);
            }
            let idx = if index.fract() == 0.0 {
                index as usize
            } else {
                index.trunc() as usize
            };
            Ok(guard.top(idx))
        })
    }

    #[napi]
    pub fn at(&self, offset: f64) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: heights lock poisoned".to_string())?;
            Ok(guard.at(offset) as f64)
        })
    }
}

/// LRU row-height cache (napi class; Arc-shared with LayoutModel).
#[napi(js_name = "RowHeightCacheNative")]
#[derive(Clone)]
pub struct RowHeightCacheNative {
    inner: std::sync::Arc<std::sync::Mutex<client::RowHeightCache>>,
}

#[napi]
impl RowHeightCacheNative {
    #[napi(constructor)]
    pub fn new(limit: Option<f64>) -> Self {
        RowHeightCacheNative {
            inner: std::sync::Arc::new(std::sync::Mutex::new(client::RowHeightCache::new(
                limit
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .map(|n| n as usize)
                    .unwrap_or(client::ROW_CACHE_LIMIT),
            ))),
        }
    }

    #[napi(getter)]
    pub fn size(&self) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: cache lock poisoned".to_string())?;
            Ok(guard.size() as f64)
        })
    }

    #[napi(getter)]
    pub fn limit(&self) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: cache lock poisoned".to_string())?;
            Ok(guard.limit() as f64)
        })
    }

    #[napi]
    pub fn get(&self, key: String) -> napi::Result<String> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: cache lock poisoned".to_string())?;
            opt_to_json_text(guard.get(&key))
        })
    }

    #[napi]
    pub fn set(&self, key: String, record: String) -> napi::Result<()> {
        run(move || {
            let record_v: Value = crate::js::from_json(&record)?;
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: cache lock poisoned".to_string())?;
            guard.set(&key, record_v);
            Ok(())
        })
    }

    #[napi]
    pub fn delete(&self, key: String) -> napi::Result<()> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: cache lock poisoned".to_string())?;
            guard.delete(&key);
            Ok(())
        })
    }

    #[napi]
    pub fn clear(&self) -> napi::Result<()> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: cache lock poisoned".to_string())?;
            guard.clear();
            Ok(())
        })
    }
}

/// Layout model over the shared/separate row cache (napi class).
#[napi(js_name = "LayoutModelNative")]
pub struct LayoutModelNative {
    inner: std::sync::Mutex<client::LayoutModel>,
}

#[napi]
impl LayoutModelNative {
    #[napi(constructor)]
    pub fn new(
        scope: String,
        cache: Option<&RowHeightCacheNative>,
        env_width: Option<f64>,
        env_font_scale: Option<String>,
    ) -> Self {
        let cache_arc = match cache {
            Some(c) => c.inner.clone(),
            None => client::shared_row_height_cache(),
        };
        LayoutModelNative {
            inner: std::sync::Mutex::new(client::LayoutModel::new(
                &scope.encode_utf16().collect::<Vec<u16>>(),
                cache_arc,
                crate::client::js_round(env_width.unwrap_or(0.0)),
                &env_font_scale
                    .unwrap_or_else(|| "medium".to_string())
                    .encode_utf16()
                    .collect::<Vec<u16>>(),
            )),
        }
    }

    #[napi(getter)]
    pub fn scope(&self) -> napi::Result<String> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            Ok(String::from_utf16_lossy(guard.scope()))
        })
    }

    #[napi(getter)]
    pub fn length(&self) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            Ok(guard.len() as f64)
        })
    }

    #[napi(getter)]
    pub fn environment(&self) -> napi::Result<String> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            crate::js::to_json(&guard.environment())
        })
    }

    #[napi]
    pub fn set_scope(&self, scope: String) -> napi::Result<()> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            guard.set_scope(&scope.encode_utf16().collect::<Vec<u16>>());
            Ok(())
        })
    }

    #[napi]
    pub fn set_rows(&self, rows: String) -> napi::Result<()> {
        run(move || {
            let rows_v: Value = crate::js::from_json(&rows)?;
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            guard.set_rows(array_of(&rows_v, "rows")?);
            Ok(())
        })
    }

    #[napi]
    pub fn set_environment(
        &self,
        width: Option<f64>,
        font_scale: Option<String>,
    ) -> napi::Result<bool> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            let fs_units = font_scale.map(|s| s.encode_utf16().collect::<Vec<u16>>());
            Ok(guard.set_environment(width, fs_units.as_deref()))
        })
    }

    #[napi]
    pub fn measure(&self, key: String, height: f64) -> napi::Result<bool> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            Ok(guard.measure(&key.encode_utf16().collect::<Vec<u16>>(), height))
        })
    }

    #[napi]
    pub fn refresh_estimates(&self) -> napi::Result<bool> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            Ok(guard.refresh_estimates())
        })
    }

    #[napi]
    pub fn record(&self, key: String) -> napi::Result<String> {
        run(move || {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            opt_to_json_text(guard.record(&key.encode_utf16().collect::<Vec<u16>>()))
        })
    }

    #[napi]
    pub fn is_measured(&self, key: String) -> napi::Result<bool> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            Ok(guard.is_measured(&key.encode_utf16().collect::<Vec<u16>>()))
        })
    }

    #[napi]
    pub fn index_of(&self, key: String) -> napi::Result<String> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            match guard.index_of(&key.encode_utf16().collect::<Vec<u16>>()) {
                Some(i) => crate::js::to_json(&Value::from(i as i64)),
                None => Ok("{\"$undefined\":true}".to_string()),
            }
        })
    }

    #[napi]
    pub fn key_at(&self, index: f64) -> napi::Result<String> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            if index < 0.0 || index.fract() != 0.0 {
                return Ok("{\"$undefined\":true}".to_string());
            }
            opt_to_json_text(guard.key_at(index as usize))
        })
    }

    #[napi]
    pub fn height(&self, index: f64) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            if index < 0.0 || index.fract() != 0.0 {
                return Ok(0.0);
            }
            Ok(guard.height(index as usize))
        })
    }

    #[napi]
    pub fn top(&self, index: f64) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            let idx = if index.is_finite() && index > 0.0 {
                index.trunc() as usize
            } else {
                0
            };
            Ok(guard.top(idx))
        })
    }

    #[napi]
    pub fn index_at(&self, offset: f64) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            Ok(guard.index_at(offset) as f64)
        })
    }

    #[napi]
    pub fn total(&self) -> napi::Result<f64> {
        run(move || {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            Ok(guard.total())
        })
    }

    #[napi]
    pub fn range(
        &self,
        view_top: f64,
        view_bottom: f64,
        overscan_px: f64,
        tail: f64,
        protected_keys: String,
        render_all: bool,
    ) -> napi::Result<String> {
        run(move || {
            let protected_v: Value = crate::js::from_json(&protected_keys)?;
            let guard = self
                .inner
                .lock()
                .map_err(|_| "TypeError: layout lock poisoned".to_string())?;
            let out = guard.range(
                view_top,
                view_bottom,
                overscan_px,
                tail,
                array_of(&protected_v, "protected")?,
                render_all,
            );
            crate::js::to_json(&out)
        })
    }
}

/// Drains.
#[napi(js_name = "sameAnchorPath")]
pub fn same_anchor_path(a: String, b: String) -> napi::Result<bool> {
    run(move || {
        let a_v: Value = crate::js::from_json(&a)?;
        let b_v: Value = crate::js::from_json(&b)?;
        let a_owned = opt_value(a_v);
        let b_owned = opt_value(b_v);
        Ok(client::same_anchor_path(a_owned.as_ref(), b_owned.as_ref()))
    })
}

/// Drains.
#[napi(js_name = "isUnexpectedScroll")]
pub fn is_unexpected_scroll(top: f64, expected_top: f64) -> bool {
    client::is_unexpected_scroll(top, expected_top)
}

/// Drains.
#[napi(js_name = "buildRestUrl")]
pub fn build_rest_url(origin: String, path: String) -> napi::Result<String> {
    run(move || {
        let origin_u = str_arg_json(&origin, "startsWith")?;
        let path_u = str_arg_json(&path, "startsWith")?;
        crate::js::to_json(&crate::js::utf16_string(&client::build_rest_url(
            &origin_u, &path_u,
        )))
    })
}

/// Drains.
#[napi(js_name = "buildWsUrl")]
pub fn build_ws_url(origin: String) -> napi::Result<String> {
    run(move || {
        let origin_u = str_arg_json(&origin, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::build_ws_url_for(
            &origin_u, "/api/v1/ws",
        )?))
    })
}

/// Drains.
#[napi(js_name = "buildSuperAgentWsUrl")]
pub fn build_super_agent_ws_url(origin: String) -> napi::Result<String> {
    run(move || {
        let origin_u = str_arg_json(&origin, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::build_ws_url_for(
            &origin_u, "/api/v1/superagent/ws",
        )?))
    })
}

/// Drains.
#[napi(js_name = "isBusinessMembershipRevokedCode")]
pub fn is_business_membership_revoked_code(code: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&code)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        Ok(client::is_business_membership_revoked_code(units.as_deref()))
    })
}

// ---- client part-12 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "buildQueryString")]
pub fn build_query_string(query: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&query)?;
        client::build_query_string(&v)
    })
}

/// Drains.
#[napi(js_name = "isErrorEnvelope")]
pub fn is_error_envelope(value: String, request_id: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        let rid = str_arg_json(&request_id, "trim")?;
        Ok(client::is_error_envelope(&v, &rid))
    })
}

/// Drains.
#[napi(js_name = "traceRequestHeaders")]
pub fn trace_request_headers(headers: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&headers)?;
        crate::js::to_json(&client::trace_request_headers(&v))
    })
}

/// Drains.
#[napi(js_name = "createRequestId")]
pub fn create_request_id(now_ms: f64, random_bytes: Vec<u8>) -> String {
    client::create_request_id(now_ms, &random_bytes)
}

/// Drains.
#[napi(js_name = "responsePreviewText")]
pub fn response_preview_text(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "slice")?;
        opt_to_json_text(client::response_preview_text(&u))
    })
}

/// Drains.
#[napi(js_name = "checkAuthStatus")]
pub fn check_auth_status(status: f64, envelope_code: f64) -> bool {
    client::check_auth_status(status, envelope_code)
}

/// Drains.
#[napi(js_name = "subscribeRetryDelay")]
pub fn subscribe_retry_delay(attempts: f64) -> f64 {
    client::subscribe_retry_delay(attempts)
}

/// Drains.
#[napi(js_name = "isPermanentSubscribeFailure")]
pub fn is_permanent_subscribe_failure(code: f64) -> bool {
    client::is_permanent_subscribe_failure(code)
}

/// Drains.
#[napi(js_name = "reconnectDelay")]
pub fn reconnect_delay(attempts: f64, random01: f64) -> f64 {
    client::reconnect_delay(attempts, random01)
}

/// Drains.
#[napi(js_name = "taskOutputKey")]
pub fn task_output_key(
    session_id: String,
    agent_id: String,
    task_id: String,
) -> napi::Result<String> {
    run(move || {
        let s = str_arg_json(&session_id, "trim")?;
        let a = str_arg_json(&agent_id, "trim")?;
        let t = str_arg_json(&task_id, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::task_output_key(
            &s, &a, &t,
        )))
    })
}

/// Drains.
#[napi(js_name = "isConversationFrameType")]
pub fn is_conversation_frame_type(frame_type: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&frame_type, "trim")?;
        Ok(client::is_conversation_frame_type(&u))
    })
}

/// Drains.
#[napi(js_name = "fromWireManagedWorkspace")]
pub fn from_wire_managed_workspace(entry: String) -> napi::Result<String> {
    map1(&entry, client::from_wire_managed_workspace)
}

/// Drains.
#[napi(js_name = "fromWireManagedError")]
pub fn from_wire_managed_error(data: String) -> napi::Result<String> {
    map1(&data, client::from_wire_managed_error)
}

/// Drains.
#[napi(js_name = "safeExportFileName")]
pub fn safe_export_file_name(
    content_disposition: String,
    fallback: String,
) -> napi::Result<String> {
    run(move || {
        let cd_v: Value = crate::js::from_json(&content_disposition)?;
        let fb_u = str_arg_json(&fallback, "trim")?;
        let cd_owned = opt_value(cd_v);
        let cd_units = cd_owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&crate::js::utf16_string(
            &client::safe_export_file_name(cd_units.as_deref(), &fb_u),
        ))
    })
}

/// Drains.
#[napi(js_name = "errorTraceMetadata")]
pub fn error_trace_metadata(err: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&err)?;
        crate::js::to_json(&client::error_trace_metadata(&v))
    })
}

/// Drains.
#[napi(js_name = "toWireProviderFields")]
pub fn to_wire_provider_fields(input: String) -> napi::Result<String> {
    map1(&input, client::to_wire_provider_fields)
}

/// Drains.
#[napi(js_name = "toWireProviderModel")]
pub fn to_wire_provider_model(model: String) -> napi::Result<String> {
    map1(&model, client::to_wire_provider_model)
}

/// Drains.
#[napi(js_name = "toProviderRefreshResult")]
pub fn to_provider_refresh_result(data: String) -> napi::Result<String> {
    map1(&data, client::to_provider_refresh_result)
}

/// Drains.
#[napi(js_name = "isTextLikeMime")]
pub fn is_text_like_mime(mime: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&mime, "toLowerCase")?;
        Ok(client::is_text_like_mime(&u))
    })
}

/// Drains.
#[napi(js_name = "toWireHostDefinition")]
pub fn to_wire_host_definition(definition: String) -> napi::Result<String> {
    map1(&definition, client::to_wire_host_definition)
}

// ---- client part-14 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "filterWorkspaces")]
pub fn filter_workspaces(
    workspaces: String,
    query: String,
    host_texts: String,
) -> napi::Result<String> {
    run(move || {
        let ws_v: Value = crate::js::from_json(&workspaces)?;
        let q_u = str_arg_json(&query, "trim")?;
        let ht_v: Value = crate::js::from_json(&host_texts)?;
        let ht_arrays: Vec<Vec<Value>> = match &ht_v {
            Value::Array(items) => items
                .iter()
                .map(|item| match item {
                    Value::Array(a) => a.clone(),
                    _ => Vec::new(),
                })
                .collect(),
            _ => Vec::new(),
        };
        let out = client::filter_workspaces(array_of(&ws_v, "workspaces")?, &q_u, &ht_arrays);
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "resolveSubmenuPlacement")]
pub fn resolve_submenu_placement(
    natural_width: f64,
    parent_left: f64,
    parent_right: f64,
    viewport_width: f64,
    gap: f64,
    margin: f64,
) -> napi::Result<String> {
    run(move || {
        crate::js::to_json(&client::resolve_submenu_placement(
            natural_width,
            parent_left,
            parent_right,
            viewport_width,
            gap,
            margin,
        ))
    })
}

/// Drains.
#[napi(js_name = "defaultModelsBaseUrl")]
pub fn default_models_base_url(type_arg: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&type_arg, "trim")?;
        match client::default_models_base_url(&u) {
            Some(base) => crate::js::to_json(&Value::String(base.to_string())),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "buildModelsUrlCandidates")]
pub fn build_models_url_candidates(base_url: String, type_arg: String) -> napi::Result<String> {
    run(move || {
        let b = str_arg_json(&base_url, "trim")?;
        let t = str_arg_json(&type_arg, "trim")?;
        crate::js::to_json(&Value::Array(client::build_models_url_candidates(&b, &t)))
    })
}

/// Drains.
#[napi(js_name = "buildModelsRequestHeaders")]
pub fn build_models_request_headers(type_arg: String, api_key: String) -> napi::Result<String> {
    run(move || {
        let t = str_arg_json(&type_arg, "trim")?;
        let k = str_arg_json(&api_key, "trim")?;
        crate::js::to_json(&client::build_models_request_headers(&t, &k))
    })
}

/// Drains.
#[napi(js_name = "parseModelsResponseBody")]
pub fn parse_models_response_body(body: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&body, "trim")?;
        match client::parse_models_response_body(&u) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "isRcLocation")]
pub fn is_rc_location(search: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&search, "trim")?;
        Ok(client::is_rc_location(&u))
    })
}

/// Drains.
#[napi(js_name = "readDeviceIdFromLocation")]
pub fn read_device_id_from_location(pathname: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&pathname, "startsWith")?;
        match client::read_device_id_from_location(&u) {
            Some(id) => crate::js::to_json(&crate::js::utf16_string(&id)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "stripRcDevicePrefix")]
pub fn strip_rc_device_prefix(pathname: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&pathname, "startsWith")?;
        crate::js::to_json(&crate::js::utf16_string(&client::strip_rc_device_prefix(&u)))
    })
}

/// Drains.
#[napi(js_name = "deviceUrl")]
pub fn device_url(device_id: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&device_id, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::device_url(&u)))
    })
}

/// Drains.
#[napi(js_name = "withRcQuery")]
pub fn with_rc_query(path: String, search: String) -> napi::Result<String> {
    run(move || {
        let p = str_arg_json(&path, "trim")?;
        let s = str_arg_json(&search, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::with_rc_query(&p, &s)))
    })
}

/// Drains.
#[napi(js_name = "placeholderHtml")]
pub fn placeholder_html(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "matchAll")?;
        crate::js::to_json(&crate::js::utf16_string(&client::placeholder_html(&u)))
    })
}

/// Drains.
#[napi(js_name = "placeholderText")]
pub fn placeholder_text(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "replace")?;
        crate::js::to_json(&crate::js::utf16_string(&client::placeholder_text(&u)))
    })
}

/// Drains.
#[napi(js_name = "browserCaptureBindingId")]
pub fn browser_capture_binding_id(capture: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&capture)?;
        crate::js::to_json(&client::browser_capture_binding_id(&v))
    })
}

/// Drains.
#[napi(js_name = "isBrowserReferenceId")]
pub fn is_browser_reference_id(value: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        Ok(client::is_browser_reference_id(&v))
    })
}

/// Drains.
#[napi(js_name = "parseBrowserReference")]
pub fn parse_browser_reference(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::parse_browser_reference(&v) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseBrowserCapture")]
pub fn parse_browser_capture(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::parse_browser_capture(&v) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "removedBrowserCaptureBindings")]
pub fn removed_browser_capture_bindings(
    previous: String,
    current: String,
) -> napi::Result<String> {
    run(move || {
        let prev_v: Value = crate::js::from_json(&previous)?;
        let curr_v: Value = crate::js::from_json(&current)?;
        let out = client::removed_browser_capture_bindings(
            array_of(&prev_v, "previous")?,
            array_of(&curr_v, "current")?,
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "evaluateCacheHint")]
pub fn evaluate_cache_hint(input: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        crate::js::to_json(&client::evaluate_cache_hint(&v))
    })
}

/// Drains.
#[napi(js_name = "formatIdleDuration")]
pub fn format_idle_duration(idle_seconds: f64) -> String {
    client::format_idle_duration(idle_seconds)
}

/// Drains.
#[napi(js_name = "fontFamilyKind")]
pub fn font_family_kind(family: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&family, "toLowerCase")?;
        Ok(client::font_family_kind(&u).to_string())
    })
}

/// Drains.
#[napi(js_name = "parseFontFamilyList")]
pub fn parse_font_family_list(value: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&value, "split")?;
        crate::js::to_json(&Value::Array(client::parse_font_family_list(&u)))
    })
}

/// Drains.
#[napi(js_name = "resolvePrimaryFontFamilies")]
pub fn resolve_primary_font_families(
    stack: String,
    latin_flags: String,
    cjk_flags: String,
) -> napi::Result<String> {
    run(move || {
        let stack_v: Value = crate::js::from_json(&stack)?;
        let latin_v: Value = crate::js::from_json(&latin_flags)?;
        let cjk_v: Value = crate::js::from_json(&cjk_flags)?;
        let to_bools = |v: &Value| -> Vec<bool> {
            match v {
                Value::Array(a) => a.iter().map(|x| x == &Value::Bool(true)).collect(),
                _ => Vec::new(),
            }
        };
        let out = client::resolve_primary_font_families(
            array_of(&stack_v, "stack")?,
            &to_bools(&latin_v),
            &to_bools(&cjk_v),
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "fontModes")]
pub fn font_modes(target: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&target, "trim")?;
        crate::js::to_json(&Value::Array(client::font_modes(&u)))
    })
}

/// Drains.
#[napi(js_name = "defaultFontMode")]
pub fn default_font_mode(target: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&target, "trim")?;
        Ok(client::default_font_mode(&u).to_string())
    })
}

/// Drains.
#[napi(js_name = "defaultFontPrefs")]
pub fn default_font_prefs(target: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&target)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&client::default_font_prefs(units.as_deref()))
    })
}

/// Drains.
#[napi(js_name = "kimiCodeFontFamilies")]
pub fn kimi_code_font_families(target: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&target, "trim")?;
        crate::js::to_json(&Value::Array(client::kimi_code_font_families(&u)?))
    })
}

/// Drains.
#[napi(js_name = "systemFontKeyword")]
pub fn system_font_keyword(target: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&target, "trim")?;
        Ok(client::system_font_keyword(&u).to_string())
    })
}

/// Drains.
#[napi(js_name = "isGenericFontFamily")]
pub fn is_generic_font_family(family: String) -> napi::Result<bool> {
    run(move || {
        let u = str_arg_json(&family, "trim")?;
        Ok(client::is_generic_font_family(&u))
    })
}

/// Drains.
#[napi(js_name = "sanitizeFontPrefs")]
pub fn sanitize_font_prefs(input: String, target: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        let t_v: Value = crate::js::from_json(&target)?;
        let owned = opt_value(v);
        let t_owned = opt_value(t_v);
        let t_units = t_owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&client::sanitize_font_prefs(
            owned.as_ref(),
            t_units.as_deref(),
        ))
    })
}

/// Drains.
#[napi(js_name = "effectiveFontPrefs")]
pub fn effective_font_prefs(map: String, target: String) -> napi::Result<String> {
    run(move || {
        let map_v: Value = crate::js::from_json(&map)?;
        let t = str_arg_json(&target, "trim")?;
        crate::js::to_json(&client::effective_font_prefs(&map_v, &t)?)
    })
}

/// Drains.
#[napi(js_name = "quoteFontFamily")]
pub fn quote_font_family(family: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&family, "toLowerCase")?;
        crate::js::to_json(&crate::js::utf16_string(&client::quote_font_family(&u)))
    })
}

/// Drains.
#[napi(js_name = "fontCssVars")]
pub fn font_css_vars(target: String, prefs: String) -> napi::Result<String> {
    run(move || {
        let t = str_arg_json(&target, "trim")?;
        let prefs_v: Value = crate::js::from_json(&prefs)?;
        crate::js::to_json(&client::font_css_vars(&t, &prefs_v)?)
    })
}

/// Drains.
#[napi(js_name = "filterFontFamilies")]
pub fn filter_font_families(families: String, text: String) -> napi::Result<String> {
    run(move || {
        let fam_v: Value = crate::js::from_json(&families)?;
        let t = str_arg_json(&text, "trim")?;
        crate::js::to_json(&Value::Array(client::filter_font_families(
            array_of(&fam_v, "families")?,
            &t,
        )))
    })
}

// ---- client part-15 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "normalizeSlashAlias")]
pub fn normalize_slash_alias(cmd: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&cmd, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::normalize_slash_alias(&u)))
    })
}

/// Drains.
#[napi(js_name = "modeCommandFor")]
pub fn mode_command_for(bare: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&bare, "trim")?;
        match client::mode_command_for(&u) {
            Some(mode) => crate::js::to_json(&Value::String(mode.to_string())),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseSlash")]
pub fn parse_slash(input: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&input, "startsWith")?;
        match client::parse_slash(&u) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "matchSlashItem")]
pub fn match_slash_item(items: String, cmd: String) -> napi::Result<String> {
    run(move || {
        let items_v: Value = crate::js::from_json(&items)?;
        let cmd_u = str_arg_json(&cmd, "trim")?;
        match client::match_slash_item(array_of(&items_v, "items")?, &cmd_u) {
            Some(item) => crate::js::to_json(&item),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "stripSkillPrefix")]
pub fn strip_skill_prefix(name: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&name, "startsWith")?;
        crate::js::to_json(&crate::js::utf16_string(&client::strip_skill_prefix(&u)))
    })
}

/// Drains.
#[napi(js_name = "skillIdentity")]
pub fn skill_identity(skill: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&skill)?;
        crate::js::to_json(&crate::js::utf16_string(&client::skill_identity(&v)))
    })
}

/// Drains.
#[napi(js_name = "defaultSkillPath")]
pub fn default_skill_path(skills: String, name: String) -> napi::Result<String> {
    run(move || {
        let skills_v: Value = crate::js::from_json(&skills)?;
        let name_u = str_arg_json(&name, "toLowerCase")?;
        match client::default_skill_path(array_of(&skills_v, "skills")?, &name_u) {
            Some(path) => crate::js::to_json(&path),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "skillRefMatches")]
pub fn skill_ref_matches(skill: String, reference: String) -> napi::Result<bool> {
    run(move || {
        let a: Value = crate::js::from_json(&skill)?;
        let b: Value = crate::js::from_json(&reference)?;
        Ok(client::skill_ref_matches(&a, &b))
    })
}

/// Drains.
#[napi(js_name = "skillSourceKind")]
pub fn skill_source_kind(source: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&source)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        match client::skill_source_kind(units.as_deref()) {
            Some(kind) => crate::js::to_json(&Value::String(kind.to_string())),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "skillDirectoryName")]
pub fn skill_directory_name(workspace_dir: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&workspace_dir)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        match client::skill_directory_name(units.as_deref()) {
            Some(name) => crate::js::to_json(&crate::js::utf16_string(&name)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "skillCommandArgs")]
pub fn skill_command_args(
    cmd: String,
    skill_name: String,
    restore_text: String,
) -> napi::Result<String> {
    run(move || {
        let cmd_u = str_arg_json(&cmd, "trim")?;
        let name_u = str_arg_json(&skill_name, "trim")?;
        let restore_v: Value = crate::js::from_json(&restore_text)?;
        let restore_owned = opt_value(restore_v);
        let restore_units = restore_owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        match client::skill_command_args(&cmd_u, &name_u, restore_units.as_deref()) {
            Some(args) => crate::js::to_json(&crate::js::utf16_string(&args)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "buildSlashItems")]
pub fn build_slash_items(skills: String, opts: String) -> napi::Result<String> {
    run(move || {
        let skills_v: Value = crate::js::from_json(&skills)?;
        let opts_v: Value = crate::js::from_json(&opts)?;
        let skill_inputs: Vec<client::SlashSkillInput> = array_of(&skills_v, "skills")?
            .iter()
            .map(|s| client::SlashSkillInput {
                name: crate::js::string_units(&client::field_clone_or_undefined(s, "name"))
                    .unwrap_or_default(),
                description: crate::js::string_units(&client::field_clone_or_undefined(
                    s,
                    "description",
                ))
                .unwrap_or_default(),
                source: client::get_field(s, "source")
                    .and_then(crate::js::string_units),
                path: client::get_field(s, "path")
                    .filter(|v| !crate::js::is_undefined(v))
                    .cloned(),
                workspace_dir: client::get_field(s, "workspaceDir")
                    .and_then(crate::js::string_units),
            })
            .collect();
        let flag = |key: &str| client::get_field(&opts_v, key) == Some(&Value::Bool(true));
        let not_false = |key: &str| client::get_field(&opts_v, key) != Some(&Value::Bool(false));
        let plugin_commands = match client::get_field(&opts_v, "pluginCommands") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        let extra_builtins = match client::get_field(&opts_v, "extraBuiltins") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        let menu_opts = client::SlashMenuOpts {
            tower_enabled: flag("towerEnabled"),
            plan_enabled: not_false("planEnabled"),
            swarm_enabled: not_false("swarmEnabled"),
            goal_enabled: not_false("goalEnabled"),
            extra_builtins,
            plugin_commands,
        };
        let out = client::build_slash_items(&skill_inputs, &menu_opts);
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "formatSkillSourceLabel")]
pub fn format_skill_source_label(
    source_kind: String,
    workspace_label: String,
    template: String,
) -> napi::Result<String> {
    run(move || {
        let kind_v: Value = crate::js::from_json(&source_kind)?;
        let label_v: Value = crate::js::from_json(&workspace_label)?;
        let template_v: Value = crate::js::from_json(&template)?;
        let units_of = |v: Value| -> Option<Vec<u16>> {
            opt_value(v).and_then(|x| crate::js::string_units(&x))
        };
        match client::format_skill_source_label(
            units_of(kind_v).as_deref(),
            units_of(label_v).as_deref(),
            units_of(template_v).as_deref(),
        ) {
            Some(label) => crate::js::to_json(&label),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "sortSkillsForMenu")]
pub fn sort_skills_for_menu(
    items: String,
    entries: String,
    current_dir: String,
) -> napi::Result<String> {
    run(move || {
        let items_v: Value = crate::js::from_json(&items)?;
        let entries_v: Value = crate::js::from_json(&entries)?;
        let dir_v: Value = crate::js::from_json(&current_dir)?;
        let dir_owned = opt_value(dir_v);
        let dir_units = dir_owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        let out = client::sort_skills_for_menu(
            array_of(&items_v, "items")?,
            array_of(&entries_v, "entries")?,
            dir_units.as_deref(),
        );
        crate::js::to_json(&Value::Array(out))
    })
}

/// Drains.
#[napi(js_name = "worktreeDiskReminderLevel")]
pub fn worktree_disk_reminder_level(total: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&total)?;
        let owned = opt_value(v);
        let n = owned.as_ref().and_then(crate::js::as_number);
        match client::worktree_disk_reminder_level(n) {
            Some(level) => crate::js::to_json(&crate::js::number(level)),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "shouldRemindWorktreeDisk")]
pub fn should_remind_worktree_disk(total: String, last_level: f64) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&total)?;
        let owned = opt_value(v);
        let n = owned.as_ref().and_then(crate::js::as_number);
        Ok(client::should_remind_worktree_disk(n, last_level))
    })
}

/// Drains.
#[napi(js_name = "nextWorktreeDiskRemindedLevel")]
pub fn next_worktree_disk_reminded_level(
    total: String,
    last_level: f64,
    reminded: bool,
) -> f64 {
    let v: Value = match crate::js::from_json(&total) {
        Ok(v) => v,
        Err(_) => return last_level,
    };
    let owned = opt_value(v);
    let n = owned.as_ref().and_then(crate::js::as_number);
    client::next_worktree_disk_reminded_level(n, last_level, reminded)
}

/// Drains.
#[napi(js_name = "isPurePreviewFile")]
pub fn is_pure_preview_file(path: String, mime: String) -> napi::Result<bool> {
    run(move || {
        let p = str_arg_json(&path, "toLowerCase")?;
        let m = str_arg_json(&mime, "startsWith")?;
        Ok(client::is_pure_preview_file(&p, &m))
    })
}

/// Drains.
#[napi(js_name = "isOfficeDocumentPath")]
pub fn is_office_document_path(path: String) -> napi::Result<bool> {
    run(move || {
        let p = str_arg_json(&path, "test")?;
        Ok(client::is_office_document_path(&p))
    })
}

// ---- client part-16 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "evaluateSurveyGate")]
pub fn evaluate_survey_gate(input: String, roll: f64) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        crate::js::to_json(&client::evaluate_survey_gate(&v, roll))
    })
}

/// Drains.
#[napi(js_name = "evaluateLongContextArm")]
pub fn evaluate_long_context_arm(input: String, roll: f64) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        crate::js::to_json(&client::evaluate_long_context_arm(&v, roll))
    })
}

/// Drains.
#[napi(js_name = "longContextRollReachable")]
pub fn long_context_roll_reachable(input: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&input)?;
        Ok(client::long_context_roll_reachable(&v))
    })
}

/// Drains.
#[napi(js_name = "withDefaults")]
pub fn with_defaults(partial: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&partial)?;
        let owned = opt_value(v);
        crate::js::to_json(&client::with_defaults(owned.as_ref()))
    })
}

/// Drains.
#[napi(js_name = "resolveSurveyPopupConfig")]
pub fn resolve_survey_popup_config(payload: String, kfc_model_id: String) -> napi::Result<String> {
    run(move || {
        let payload_v: Value = crate::js::from_json(&payload)?;
        let kfc_v: Value = crate::js::from_json(&kfc_model_id)?;
        let owned = opt_value(kfc_v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&client::resolve_survey_popup_config(&payload_v, units.as_deref())?)
    })
}

/// Drains.
#[napi(js_name = "isSurveyTurnOrigin")]
pub fn is_survey_turn_origin(origin: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&origin)?;
        match client::is_survey_turn_origin(&v) {
            Some(b) => crate::js::to_json(&Value::Bool(b)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "buildSurveyEventProperties")]
pub fn build_survey_event_properties(
    core: String,
    environment: String,
    config: String,
) -> napi::Result<String> {
    run(move || {
        let core_v: Value = crate::js::from_json(&core)?;
        let env_v: Value = crate::js::from_json(&environment)?;
        let cfg_v: Value = crate::js::from_json(&config)?;
        crate::js::to_json(&client::build_survey_event_properties(&core_v, &env_v, &cfg_v))
    })
}

/// Drains.
#[napi(js_name = "minimumVersion")]
pub fn minimum_version(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::minimum_version(&v) {
            Some(s) => crate::js::to_json(&Value::String(s)),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "isUpgradeRequired")]
pub fn is_upgrade_required(current: String, minimum: String) -> napi::Result<bool> {
    run(move || {
        let c = str_arg_json(&current, "trim")?;
        let m_v: Value = crate::js::from_json(&minimum)?;
        let owned = opt_value(m_v);
        Ok(client::is_upgrade_required(&c, owned.as_ref()))
    })
}

/// Drains.
#[napi(js_name = "kimiRegionProfile")]
pub fn kimi_region_profile(region: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&region, "trim")?;
        match client::kimi_region_profile(&u) {
            Some(profile) => crate::js::to_json(&profile),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "isManagedKimiCodeBaseUrl")]
pub fn is_managed_kimi_code_base_url(base_url: String, env_override: String) -> napi::Result<bool> {
    run(move || {
        let b_v: Value = crate::js::from_json(&base_url)?;
        let e_v: Value = crate::js::from_json(&env_override)?;
        let b_owned = opt_value(b_v);
        let e_owned = opt_value(e_v);
        let b_units = b_owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        let has_env = e_owned.is_some();
        let e_units = e_owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        let env_arg = if has_env { e_units.as_deref() } else { None };
        Ok(client::is_managed_kimi_code_base_url(b_units.as_deref(), env_arg))
    })
}

// ---- client part-17 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "isRecord")]
pub fn is_record(value: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        Ok(client::is_record_value(&v))
    })
}

/// Drains.
#[napi(js_name = "redactString")]
pub fn redact_string(value: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&value, "replace")?;
        crate::js::to_json(&crate::js::utf16_string(&client::redact_string(&u)))
    })
}

/// Drains.
#[napi(js_name = "classifyToken")]
pub fn classify_token(token: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&token)?;
        let owned = opt_value(v);
        crate::js::to_json(&client::classify_token(owned.as_ref())?)
    })
}

/// Drains.
#[napi(js_name = "revokedTombstone")]
pub fn revoked_tombstone(prior: String, reason_code: String) -> napi::Result<String> {
    run(move || {
        let prior_v: Value = crate::js::from_json(&prior)?;
        let reason_v: Value = crate::js::from_json(&reason_code)?;
        let owned = opt_value(reason_v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        crate::js::to_json(&client::revoked_tombstone(&prior_v, units.as_deref()))
    })
}

/// Drains.
#[napi(js_name = "tokenToWire")]
pub fn token_to_wire(token: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&token)?;
        crate::js::to_json(&client::token_to_wire(&v))
    })
}

/// Drains.
#[napi(js_name = "tokenFromWire")]
pub fn token_from_wire(wire: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&wire)?;
        crate::js::to_json(&client::token_from_wire(&v))
    })
}

/// Drains.
#[napi(js_name = "extractApiErrorCode")]
pub fn extract_api_error_code(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::extract_api_error_code(&v) {
            Some(code) => crate::js::to_json(&crate::js::utf16_string(&code)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "extractApiErrorMessage")]
pub fn extract_api_error_message(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::extract_api_error_message(&v) {
            Some(message) => crate::js::to_json(&crate::js::utf16_string(&message)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "formatDuration")]
pub fn format_duration(total_seconds: f64) -> String {
    client::format_duration(total_seconds)
}

/// Drains.
#[napi(js_name = "isManagedKimiCode")]
pub fn is_managed_kimi_code(provider_key: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&provider_key)?;
        let owned = opt_value(v);
        let units = owned
            .as_ref()
            .map(|x| crate::js::string_units(x).unwrap_or_default());
        Ok(client::is_managed_kimi_code(units.as_deref()))
    })
}

/// Drains.
#[napi(js_name = "kimiCdnContentUrl")]
pub fn kimi_cdn_content_url(path: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&path, "replace")?;
        crate::js::to_json(&crate::js::utf16_string(&client::kimi_cdn_content_url(&u)))
    })
}

/// Drains.
#[napi(js_name = "resolveKimiRegionFromParts")]
pub fn resolve_kimi_region_from_parts(parts: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&parts)?;
        crate::js::to_json(&client::resolve_kimi_region_from_parts(&v))
    })
}

/// Drains.
#[napi(js_name = "detectKimiRegionFromLocalSignals")]
pub fn detect_kimi_region_from_local_signals(signals: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&signals)?;
        crate::js::to_json(&client::detect_kimi_region_from_local_signals(&v))
    })
}

/// Drains.
#[napi(js_name = "kimiCodeEnvOAuthHost")]
pub fn kimi_code_env_oauth_host(env: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&env)?;
        match client::kimi_code_env_oauth_host(&v) {
            Some(host) => crate::js::to_json(&crate::js::utf16_string(&host)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "kimiCodeEnvBaseUrl")]
pub fn kimi_code_env_base_url(env: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&env)?;
        match client::kimi_code_env_base_url(&v) {
            Some(url) => crate::js::to_json(&crate::js::utf16_string(&url)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseModelProtocol")]
pub fn parse_model_protocol(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::parse_model_protocol(&v) {
            Some(kind) => crate::js::to_json(&Value::String(kind.to_string())),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "cacheBreakpointMarks")]
pub fn cache_breakpoint_marks(contents: String, history_gap: f64) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&contents)?;
        let marks = client::cache_breakpoint_marks(array_of(&v, "contents")?, history_gap);
        crate::js::to_json(&Value::Array(
            marks.iter().map(|m| Value::Bool(*m)).collect(),
        ))
    })
}

// ---- client part-18 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "nonEmptyString")]
pub fn non_empty_string(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::non_empty_string(&v) {
            Some(s) => crate::js::to_json(&crate::js::utf16_string(&s)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "declaredProviderCredential")]
pub fn declared_provider_credential(provider: String, provider_name: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&provider)?;
        let n = str_arg_json(&provider_name, "trim")?;
        crate::js::to_json(&client::declared_provider_credential(&v, &n))
    })
}

/// Drains.
#[napi(js_name = "reconcileProviderCredentialUpdate")]
pub fn reconcile_provider_credential_update(
    existing: String,
    submitted: String,
    provider_name: String,
) -> napi::Result<String> {
    run(move || {
        let e: Value = crate::js::from_json(&existing)?;
        let s: Value = crate::js::from_json(&submitted)?;
        let n = str_arg_json(&provider_name, "trim")?;
        crate::js::to_json(&client::reconcile_provider_credential_update(&e, &s, &n))
    })
}

/// Drains.
#[napi(js_name = "mergeRefreshedModelAlias")]
pub fn merge_refreshed_model_alias(
    existing: String,
    remote: String,
    owned_fields: String,
) -> napi::Result<String> {
    run(move || {
        let e: Value = crate::js::from_json(&existing)?;
        let r: Value = crate::js::from_json(&remote)?;
        let f: Value = crate::js::from_json(&owned_fields)?;
        let fields: Vec<Vec<u16>> = match &f {
            Value::Array(items) => items
                .iter()
                .map(|item| crate::js::string_units(item).unwrap_or_default())
                .collect(),
            _ => Vec::new(),
        };
        crate::js::to_json(&client::merge_refreshed_model_alias(&e, &r, &fields))
    })
}

/// Drains.
#[napi(js_name = "parseManagedUsagePayload")]
pub fn parse_managed_usage_payload(payload: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&payload)?;
        crate::js::to_json(&client::parse_managed_usage_payload(&v))
    })
}

/// Drains.
#[napi(js_name = "parseManagedUserInfoPayload")]
pub fn parse_managed_user_info_payload(payload: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&payload)?;
        match client::parse_managed_user_info_payload(&v) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseManagedWorkspacesPayload")]
pub fn parse_managed_workspaces_payload(
    payload: String,
    fallback_nickname: String,
) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&payload)?;
        let fb = str_arg_json(&fallback_nickname, "trim")?;
        match client::parse_managed_workspaces_payload(&v, &fb) {
            Some(out) => crate::js::to_json(&Value::Array(out)),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "buildManagedAccountProfile")]
pub fn build_managed_account_profile(me_payload: String, workspaces: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&me_payload)?;
        let ws: Value = crate::js::from_json(&workspaces)?;
        match client::build_managed_account_profile(&v, array_of(&ws, "workspaces")?) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "activeBusinessWorkspaceName")]
pub fn active_business_workspace_name(profile: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&profile)?;
        match client::active_business_workspace_name(&v) {
            Some(name) => crate::js::to_json(&crate::js::utf16_string(&name)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseSupportsThinkingType")]
pub fn parse_supports_thinking_type(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::parse_supports_thinking_type(&v) {
            Some(kind) => crate::js::to_json(&Value::String(kind.to_string())),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseThinkEfforts")]
pub fn parse_think_efforts(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        crate::js::to_json(&client::parse_think_efforts(&v))
    })
}

/// Drains.
#[napi(js_name = "capabilitiesForModel")]
pub fn capabilities_for_model(model: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&model)?;
        match client::capabilities_for_model(&v) {
            Some(caps) => crate::js::to_json(&Value::Array(caps)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

// ---- client part-19 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "parseStringArray")]
pub fn parse_string_array(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        match client::parse_string_array_public(&v) {
            Some(arr) => crate::js::to_json(&Value::Array(arr)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "parseModelReasoning")]
pub fn parse_model_reasoning(value: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        crate::js::to_json(&client::parse_model_reasoning(&v))
    })
}

/// Drains.
#[napi(js_name = "capabilitiesForModelManaged")]
pub fn capabilities_for_model_managed(model: String) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&model)?;
        match client::capabilities_for_model_managed(&v) {
            Some(caps) => crate::js::to_json(&Value::Array(caps)),
            None => Ok("{\"$undefined\":true}".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "toManagedModelAlias")]
pub fn to_managed_model_alias(provider_id: String, model: String) -> napi::Result<String> {
    run(move || {
        let p = str_arg_json(&provider_id, "trim")?;
        let v: Value = crate::js::from_json(&model)?;
        crate::js::to_json(&client::to_managed_model_alias(&p, &v))
    })
}

// ---- client part-28 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "menuNavigationIndex")]
pub fn menu_navigation_index(
    key: String,
    shift_key: bool,
    index: f64,
    count: f64,
) -> napi::Result<String> {
    run(move || {
        let k = str_arg_json(&key, "trim")?;
        match client::menu_navigation_index(&k, shift_key, index as i64, count as i64) {
            Some(idx) => crate::js::to_json(&crate::js::number(idx as f64)),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "computeSelectMenuLayout")]
pub fn compute_select_menu_layout(
    anchor_top: f64,
    anchor_bottom: f64,
    anchor_left: f64,
    anchor_width: f64,
    menu_height: f64,
    viewport_width: f64,
    viewport_height: f64,
    gap: f64,
    margin: f64,
    min_width: f64,
) -> napi::Result<String> {
    run(move || {
        crate::js::to_json(&client::compute_select_menu_layout(
            anchor_top,
            anchor_bottom,
            anchor_left,
            anchor_width,
            menu_height,
            viewport_width,
            viewport_height,
            gap,
            margin,
            min_width,
        ))
    })
}

// ---- client part-29 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "isTelemetryPrimitive")]
pub fn is_telemetry_primitive(value: String) -> napi::Result<bool> {
    run(move || {
        let v: Value = crate::js::from_json(&value)?;
        Ok(client::is_telemetry_primitive(&v))
    })
}

/// Drains.
#[napi(js_name = "normalizeRemote")]
pub fn normalize_remote(url: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&url, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::normalize_remote(&u)))
    })
}

// ---- client part-34 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "codeFences")]
pub fn code_fences(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "trim")?;
        crate::js::to_json(&Value::Array(client::code_fences_values(&u)))
    })
}

/// Drains.
#[napi(js_name = "splitDiffFences")]
pub fn split_diff_fences(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "trim")?;
        crate::js::to_json(&Value::Array(client::split_diff_fences(&u)))
    })
}

/// Drains.
#[napi(js_name = "splitFrontmatter")]
pub fn split_frontmatter(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "trim")?;
        crate::js::to_json(&client::split_frontmatter(&u))
    })
}

/// Drains.
#[napi(js_name = "markdownRenderPlan")]
pub fn markdown_render_plan(text: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&text, "trim")?;
        crate::js::to_json(&client::markdown_render_plan(&u))
    })
}

/// Drains.
#[napi(js_name = "registeredDomain")]
pub fn registered_domain(hostname: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&hostname, "trim")?;
        crate::js::to_json(&crate::js::utf16_string(&client::registered_domain(&u)))
    })
}

/// Drains.
#[napi(js_name = "linkUrlParts")]
pub fn link_url_parts(href: String) -> napi::Result<String> {
    run(move || {
        let u = str_arg_json(&href, "trim")?;
        match client::link_url_parts(&u) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}

/// Drains.
#[napi(js_name = "listMarkerWidth")]
pub fn list_marker_width(start: f64, values: String, reversed: bool) -> napi::Result<String> {
    run(move || {
        let v: Value = crate::js::from_json(&values)?;
        Ok(client::list_marker_width(start, array_of(&v, "values")?, reversed))
    })
}

// ---- client part-35 bindings (hand-written; see PORTING.md) ----------------

/// Drains.
#[napi(js_name = "overlayScrollbarThumb")]
pub fn overlay_scrollbar_thumb(
    scroll_top: f64,
    scroll_height: f64,
    client_height: f64,
    track_inset: f64,
    thumb_min: f64,
) -> napi::Result<String> {
    run(move || {
        match client::overlay_scrollbar_thumb(scroll_top, scroll_height, client_height, track_inset, thumb_min) {
            Some(out) => crate::js::to_json(&out),
            None => Ok("null".to_string()),
        }
    })
}
