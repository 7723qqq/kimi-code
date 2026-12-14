//! The Rust port of `src/conversation/`.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

pub(crate) fn obj(v: &Value) -> Result<&Map<String, Value>, String> {
    v.as_object()
        .ok_or_else(|| "TypeError: expected object".to_string())
}

pub(crate) fn obj_mut(v: &mut Value) -> Result<&mut Map<String, Value>, String> {
    v.as_object_mut()
        .ok_or_else(|| "TypeError: expected object".to_string())
}

pub(crate) fn marker_units(v: &Value) -> Option<Vec<u16>> {
    crate::js::string_units(v).filter(|_| {
        v.as_object().is_some_and(|o| o.len() == 1 && o.contains_key("$utf16"))
    })
}

pub(crate) fn marker_utf16_string(v: &Value) -> Option<String> {
    marker_units(v).and_then(|u| String::from_utf16(&u).ok())
}

pub(crate) fn field_str(v: &Value, key: &str) -> Option<String> {
    match v.as_object()?.get(key)? {
        Value::String(s) => Some(s.clone()),
        other => marker_utf16_string(other),
    }
}

/// A JS identifier value (`turn_id`/`item_id`) as compared by `===`: strings by
/// UTF-16 code units (lone surrogates included), numbers by value, absence and
/// explicit `undefined` as one thing, everything else never equal.
#[derive(Clone, Debug)]
pub(crate) enum JsId {
    Undefined,
    Str(Vec<u16>),
    Num(f64),
    Other,
}

pub(crate) fn js_id_of_value(v: &Value) -> JsId {
    match v {
        Value::String(s) => JsId::Str(s.encode_utf16().collect()),
        Value::Number(n) => n.as_f64().map_or(JsId::Other, JsId::Num),
        Value::Object(_) if crate::js::is_undefined(v) => JsId::Undefined,
        Value::Object(_) => match crate::js::string_units(v) {
            Some(units) => JsId::Str(units),
            None => crate::js::as_number(v).map_or(JsId::Other, JsId::Num),
        },
        _ => JsId::Other,
    }
}

pub(crate) fn js_id_field(v: &Value, key: &str) -> JsId {
    match v.as_object().and_then(|m| m.get(key)) {
        None => JsId::Undefined,
        Some(val) => js_id_of_value(val),
    }
}

pub(crate) fn cannot_read(v: &Value, prop: &str) -> String {
    if v.is_null() {
        format!("TypeError: Cannot read properties of null (reading '{prop}')")
    } else {
        format!("TypeError: Cannot read properties of undefined (reading '{prop}')")
    }
}

/// Property read that throws on null/undefined receivers, like JS.
pub(crate) fn js_id_of_obj(v: &Value, key: &str) -> Result<JsId, String> {
    if v.is_null() || crate::js::is_undefined(v) {
        return Err(cannot_read(v, key));
    }
    Ok(js_id_field(v, key))
}

pub(crate) fn js_id_eq(a: &JsId, b: &JsId) -> bool {
    match (a, b) {
        (JsId::Undefined, JsId::Undefined) => true,
        (JsId::Str(x), JsId::Str(y)) => x == y,
        (JsId::Num(x), JsId::Num(y)) => x == y,
        _ => false,
    }
}

/// SameValueZero (Set semantics): like `===` except NaN matches NaN.
pub(crate) fn js_id_svz_eq(a: &JsId, b: &JsId) -> bool {
    js_id_eq(a, b)
        || matches!((a, b), (JsId::Num(x), JsId::Num(y)) if x.is_nan() && y.is_nan())
}

pub(crate) fn turns_of(view: &Value) -> Result<&Vec<Value>, String> {
    obj(view)?
        .get("turns")
        .and_then(Value::as_array)
        .ok_or_else(|| "TypeError: view.turns is not an array".to_string())
}

pub(crate) fn items_of(turn: &Value) -> Result<&Vec<Value>, String> {
    obj(turn)?
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| "TypeError: turn.items is not an array".to_string())
}

pub(crate) fn str_field(v: &Value, key: &str) -> Result<String, String> {
    match obj(v)?.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(other) => marker_utf16_string(other)
            .ok_or_else(|| format!("TypeError: {key} is not a string")),
        None => Err(format!("TypeError: {key} is not a string")),
    }
}

/// A string field as UTF-16 code units (lone surrogates preserved). Missing or
/// explicit-undefined reads as the string "undefined", matching JS string
/// concatenation with an undefined operand.
pub(crate) fn str_units_field(v: &Value, key: &str) -> Result<Vec<u16>, String> {
    match obj(v)?.get(key) {
        None => Ok("undefined".encode_utf16().collect()),
        Some(other) if crate::js::is_undefined(other) => {
            Ok("undefined".encode_utf16().collect())
        }
        Some(Value::String(s)) => Ok(s.encode_utf16().collect()),
        Some(other) => crate::js::string_units(other)
            .ok_or_else(|| format!("TypeError: {key} is not a string")),
    }
}

pub(crate) fn num_field(v: &Value, key: &str) -> Option<f64> {
    obj(v).ok()?.get(key).and_then(crate::js::as_number)
}

fn upsert_turn_header(view: Value, header: &Value) -> Result<Value, String> {
    let header_id = js_id_field(header, "turn_id");
    let (index, existing_items) = {
        let turns = turns_of(&view)?;
        let mut found = None;
        for (i, t) in turns.iter().enumerate() {
            if js_id_eq(&js_id_of_obj(t, "turn_id")?, &header_id) {
                found = Some(i);
                break;
            }
        }
        let items = found.map(|i| {
            obj(&turns[i])
                .ok()
                .and_then(|m| m.get("items").cloned())
                .unwrap_or_else(crate::js::undefined)
        });
        (found, items)
    };
    let mut out = view;
    let ordinal = num_field(header, "ordinal");
    match index {
        Some(ix) => {
            let mut merged = header.clone();
            obj_mut(&mut merged)?.insert("items".into(), existing_items.unwrap_or_else(crate::js::undefined));
            let out_turns = obj_mut(&mut out)?
                .get_mut("turns")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "TypeError: view.turns is not an array".to_string())?;
            out_turns[ix] = merged;
        }
        None => {
            let mut turn = header.clone();
            obj_mut(&mut turn)?.insert("items".into(), Value::Array(vec![]));
            let out_turns = obj_mut(&mut out)?
                .get_mut("turns")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "TypeError: view.turns is not an array".to_string())?;
            let insert_at = out_turns.iter().position(|candidate| {
                match (num_field(candidate, "ordinal"), ordinal) {
                    (Some(cand), Some(head)) => cand > head,
                    _ => false,
                }
            });
            match insert_at {
                Some(at) => out_turns.insert(at, turn),
                None => out_turns.push(turn),
            }
        }
    }
    Ok(out)
}

fn update_turn(
    view: Value,
    turn_id: &JsId,
    update: impl FnOnce(Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let mut view = view;
    let index = {
        let turns = turns_of(&view)?;
        let mut found = None;
        for (i, t) in turns.iter().enumerate().rev() {
            if js_id_eq(&js_id_of_obj(t, "turn_id")?, turn_id) {
                found = Some(i);
                break;
            }
        }
        found
    };
    let Some(index) = index else {
        return Ok(view);
    };
    let current = {
        let turns = obj_mut(&mut view)?
            .get_mut("turns")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "TypeError: view.turns is not an array".to_string())?;
        std::mem::replace(&mut turns[index], Value::Null)
    };
    let next = update(current)?;
    let turns = obj_mut(&mut view)?
        .get_mut("turns")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "TypeError: view.turns is not an array".to_string())?;
    turns[index] = next;
    Ok(view)
}

fn upsert_item(mut items: Vec<Value>, item: &Value) -> Result<Vec<Value>, String> {
    let item_id = js_id_of_obj(item, "item_id")?;
    let mut found = None;
    for (i, existing) in items.iter().enumerate() {
        if js_id_eq(&js_id_of_obj(existing, "item_id")?, &item_id) {
            found = Some(i);
            break;
        }
    }
    match found {
        Some(ix) => items[ix] = item.clone(),
        None => items.push(item.clone()),
    }
    Ok(items)
}

#[derive(Clone, Debug)]
enum IdxKey {
    Missing,
    Num(f64),
    Other,
}

fn idx_key(v: &Value) -> IdxKey {
    match v.as_object().and_then(|m| m.get("index")) {
        None => IdxKey::Missing,
        Some(val) if crate::js::is_undefined(val) => IdxKey::Missing,
        Some(val) => crate::js::as_number(val).map_or(IdxKey::Other, IdxKey::Num),
    }
}

fn upsert_step(mut steps: Vec<Value>, step: &Value) -> Vec<Value> {
    let step_key = idx_key(step);
    let idx_eq = |cand: &IdxKey| match (&step_key, cand) {
        (IdxKey::Missing, IdxKey::Missing) => true,
        (IdxKey::Num(a), IdxKey::Num(b)) => a == b,
        _ => false,
    };
    if let Some(ix) = steps.iter().position(|c| idx_eq(&idx_key(c))) {
        steps[ix] = step.clone();
        return steps;
    }
    let insert_at = if let IdxKey::Num(s) = step_key {
        steps
            .iter()
            .position(|c| matches!(idx_key(c), IdxKey::Num(cand) if cand > s))
    } else {
        None
    };
    match insert_at {
        Some(at) => steps.insert(at, step.clone()),
        None => steps.push(step.clone()),
    }
    steps
}

fn append_delta(item: Value, field: &str, delta_units: &[u16]) -> Result<Value, String> {
    let mut out = item;
    let current = obj(&out)?.get(field).cloned();
    match current {
        Some(Value::String(s)) => {
            let mut units: Vec<u16> = s.encode_utf16().collect();
            units.extend_from_slice(delta_units);
            obj_mut(&mut out)?.insert(field.into(), crate::js::utf16_string(&units));
        }
        Some(other) if crate::js::is_undefined(&other) => {
            obj_mut(&mut out)?.insert(field.into(), crate::js::utf16_string(delta_units));
        }
        Some(other) => {
            if let Some(mut units) = crate::js::string_units(&other) {
                units.extend_from_slice(delta_units);
                obj_mut(&mut out)?.insert(field.into(), crate::js::utf16_string(&units));
            }
        }
        None => {
            obj_mut(&mut out)?.insert(
                field.into(),
                crate::js::utf16_string(delta_units),
            );
        }
    }
    Ok(out)
}

fn update_item(
    view: Value,
    turn_id: &JsId,
    item_id: &JsId,
    update: impl FnOnce(Value) -> Result<Value, String>,
) -> Result<Value, String> {
    update_turn(view, turn_id, |turn| {
        let mut turn = turn;
        let index = {
            let items = items_of(&turn)?;
            let mut found = None;
            for (i, item) in items.iter().enumerate() {
                if js_id_eq(&js_id_of_obj(item, "item_id")?, item_id) {
                    found = Some(i);
                    break;
                }
            }
            found
        };
        let Some(index) = index else {
            return Ok(turn);
        };
        let current = {
            let items = obj_mut(&mut turn)?
                .get_mut("items")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "TypeError: turn.items is not an array".to_string())?;
            std::mem::replace(&mut items[index], Value::Null)
        };
        let next_item = update(current)?;
        let items = obj_mut(&mut turn)?
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "TypeError: turn.items is not an array".to_string())?;
        items[index] = next_item;
        Ok(turn)
    })
}

pub fn empty_conversation() -> Value {
    serde_json::json!({ "turns": [], "hasMore": false })
}

/// `CONVERSATION_FRAME_TYPES` from `types.ts`, in declaration order.
pub const CONVERSATION_FRAME_TYPES: [&str; 12] = [
    "turns",
    "turns.removed",
    "turns.failed",
    "turn.started",
    "turn.updated",
    "turn.ended",
    "item.started",
    "item.updated",
    "item.ended",
    "item.delta",
    "item.removed",
    "notice",
];

pub fn apply_conversation_frame(view: Value, frame: Value) -> Result<Value, String> {
    if frame.is_null() || crate::js::is_undefined(&frame) {
        return Err(cannot_read(&frame, "type"));
    }
    let frame_type = field_str(&frame, "type").unwrap_or_default();
    match frame_type.as_str() {
        "turn.started" | "turn.ended" => {
            match obj(&frame)?.get("turn").cloned() {
                Some(header) if !header.is_null() && !crate::js::is_undefined(&header) => {
                    upsert_turn_header(view, &header)
                }
                header_val => {
                    if turns_of(&view)?.is_empty() {
                        let mut view = view;
                        let turns = obj_mut(&mut view)?
                            .get_mut("turns")
                            .and_then(Value::as_array_mut)
                            .ok_or_else(|| {
                                "TypeError: view.turns is not an array".to_string()
                            })?;
                        turns.push(serde_json::json!({ "items": [] }));
                        Ok(view)
                    } else {
                        let probe = header_val.unwrap_or(Value::Null);
                        Err(cannot_read(&probe, "turn_id"))
                    }
                }
            }
        }
        "turn.updated" => {
            let turn_id = js_id_field(&frame, "turn_id");
            let step = obj(&frame)?.get("step").cloned();
            let retry = obj(&frame)?.get("retry").cloned();
            update_turn(view, &turn_id, |turn| {
                let mut next = turn;
                match step.filter(|v| !crate::js::is_undefined(v)) {
                    Some(step_value) => {
                        let steps_arr = obj_mut(&mut next)?
                            .get_mut("steps")
                            .and_then(Value::as_array_mut)
                            .ok_or_else(|| {
                                "TypeError: turn.steps is not an array".to_string()
                            })?;
                        let taken = std::mem::take(steps_arr);
                        let new_steps = upsert_step(taken, &step_value);
                        *steps_arr = new_steps;
                    }
                    None => {
                        let has_steps = obj(&next)?.contains_key("steps");
                        if !has_steps {
                            obj_mut(&mut next)?
                                .insert("steps".into(), crate::js::undefined());
                        }
                    }
                }
                match retry {
                    Some(value) => {
                        obj_mut(&mut next)?.insert("retry".into(), value);
                    }
                    None => {
                        obj_mut(&mut next)?.insert("retry".into(), crate::js::undefined());
                    }
                }
                Ok(next)
            })
        }
        "item.started" | "item.ended" => {
            let turn_id = js_id_field(&frame, "turn_id");
            let item_val = obj(&frame)?.get("item").cloned();
            update_turn(view, &turn_id, |turn| {
                let mut next = turn;
                let mut items = {
                    let arr = obj_mut(&mut next)?
                        .get_mut("items")
                        .and_then(Value::as_array_mut)
                        .ok_or_else(|| "TypeError: turn.items is not an array".to_string())?;
                    std::mem::take(arr)
                };
                match &item_val {
                    None => {
                        if items.is_empty() {
                            items.push(crate::js::undefined());
                        } else {
                            return Err("TypeError: Cannot read properties of undefined (reading 'item_id')".into());
                        }
                    }
                    Some(v) if crate::js::is_undefined(v) => {
                        if items.is_empty() {
                            items.push(crate::js::undefined());
                        } else {
                            return Err(cannot_read(v, "item_id"));
                        }
                    }
                    Some(v) if v.is_null() => {
                        if items.is_empty() {
                            items.push(Value::Null);
                        } else {
                            return Err(cannot_read(v, "item_id"));
                        }
                    }
                    Some(v) => {
                        items = upsert_item(items, v)?;
                    }
                }
                {
                    let arr = obj_mut(&mut next)?
                        .get_mut("items")
                        .and_then(Value::as_array_mut)
                        .ok_or_else(|| "TypeError: turn.items is not an array".to_string())?;
                    *arr = items;
                }
                Ok(next)
            })
        }
        "item.updated" => {
            let turn_id = js_id_field(&frame, "turn_id");
            let item_id = js_id_field(&frame, "item_id");
            let set_val = obj(&frame)?.get("set").cloned();
            update_item(view, &turn_id, &item_id, |item| {
                let mut next = item;
                match &set_val {
                    None => {}
                    Some(v) if crate::js::is_undefined(v) || v.is_null() => {}
                    Some(Value::Object(o)) => {
                        for (key, value) in o {
                            obj_mut(&mut next)?.insert(key.clone(), value.clone());
                        }
                    }
                    Some(Value::String(s)) => {
                        for (i, ch) in s.chars().enumerate() {
                            obj_mut(&mut next)?
                                .insert(i.to_string(), Value::String(ch.to_string()));
                        }
                    }
                    Some(Value::Array(arr)) => {
                        for (i, el) in arr.iter().enumerate() {
                            obj_mut(&mut next)?.insert(i.to_string(), el.clone());
                        }
                    }
                    Some(other) => {
                        if let Some(units) = crate::js::string_units(other) {
                            for (i, u) in units.iter().enumerate() {
                                obj_mut(&mut next)?
                                    .insert(i.to_string(), crate::js::utf16_string(&[*u]));
                            }
                        }
                    }
                }
                Ok(next)
            })
        }
        "item.delta" => {
            let turn_id = js_id_field(&frame, "turn_id");
            let item_id = js_id_field(&frame, "item_id");
            let field = str_field(&frame, "field")?;
            let delta_units = str_units_field(&frame, "delta")?;
            update_item(view, &turn_id, &item_id, |item| {
                append_delta(item, &field, &delta_units)
            })
        }
        "item.removed" => {
            let turn_id = js_id_field(&frame, "turn_id");
            let item_id = js_id_field(&frame, "item_id");
            update_turn(view, &turn_id, |turn| {
                let mut next = turn;
                let mut ids: Vec<JsId> = Vec::new();
                for it in items_of(&next)? {
                    ids.push(js_id_of_obj(it, "item_id")?);
                }
                let items = obj_mut(&mut next)?
                    .get_mut("items")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| "TypeError: turn.items is not an array".to_string())?;
                let mut ix = 0usize;
                items.retain(|_| {
                    let keep = !js_id_eq(&ids[ix], &item_id);
                    ix += 1;
                    keep
                });
                Ok(next)
            })
        }
        "turns.removed" => {
            let mut removed: Vec<JsId> = Vec::new();
            match obj(&frame)?.get("turn_ids").cloned() {
                None => {}
                Some(Value::Null) => {}
                Some(Value::Array(arr)) => {
                    for el in &arr {
                        removed.push(js_id_of_value(el));
                    }
                }
                Some(Value::String(s)) => {
                    for ch in s.chars() {
                        let mut buf = [0u16; 2];
                        removed.push(JsId::Str(ch.encode_utf16(&mut buf).iter().copied().collect()));
                    }
                }
                Some(other) => match crate::js::string_units(&other) {
                    Some(units) => {
                        for u in units {
                            removed.push(JsId::Str(vec![u]));
                        }
                    }
                    None => {
                        return Err(
                            "TypeError: frame.turn_ids is not iterable".to_string()
                        );
                    }
                },
            }
            let mut view = view;
            for t in turns_of(&view)? {
                js_id_of_obj(t, "turn_id")?;
            }
            {
                let turns = obj_mut(&mut view)?
                    .get_mut("turns")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| "TypeError: view.turns is not an array".to_string())?;
                turns.retain(|turn| {
                    let id = js_id_of_obj(turn, "turn_id").unwrap_or(JsId::Other);
                    !removed.iter().any(|r| js_id_svz_eq(r, &id))
                });
            }
            Ok(view)
        }
                _ => Ok(crate::js::undefined()),
    }
}

pub fn merge_latest_page(mut view: Value, mut page: Value) -> Result<Value, String> {
    let page_turns = obj_mut(&mut page)?
        .remove("turns")
        .and_then(|v| match v {
            Value::Array(a) => Some(a),
            _ => None,
        })
        .ok_or_else(|| "TypeError: page.turns is not an array".to_string())?;
    let first_is_undefined = match page_turns.first() {
        None => true,
        Some(f) => crate::js::is_undefined(f),
    };
    let anchor: Option<usize> = if first_is_undefined {
        None
    } else {
        let first = &page_turns[0];
        if first.is_null() {
            if turns_of(&view)?.is_empty() {
                None
            } else {
                return Err(cannot_read(first, "turn_id"));
            }
        } else {
            let first_id = js_id_of_obj(first, "turn_id")?;
            let mut found = None;
            for (i, t) in turns_of(&view)?.iter().enumerate() {
                if js_id_eq(&js_id_of_obj(t, "turn_id")?, &first_id) {
                    found = Some(i);
                    break;
                }
            }
            found
        }
    };
    let mut out = Map::new();
    match anchor {
        Some(ix) => {
            let mut view_turns = obj_mut(&mut view)?
                .remove("turns")
                .and_then(|v| match v {
                    Value::Array(a) => Some(a),
                    _ => None,
                })
                .ok_or_else(|| "TypeError: view.turns is not an array".to_string())?;
            let mut turns: Vec<Value> = view_turns.drain(..ix).collect();
            turns.extend(page_turns);
            out.insert("turns".into(), Value::Array(turns));
            let has_more = obj(&view)?
                .get("hasMore")
                .cloned()
                .unwrap_or_else(crate::js::undefined);
            out.insert("hasMore".into(), has_more);
        }
        None => {
            out.insert("turns".into(), Value::Array(page_turns));
            let has_more = obj(&page)?
                .get("has_more")
                .cloned()
                .unwrap_or_else(crate::js::undefined);
            out.insert("hasMore".into(), has_more);
        }
    }
    Ok(Value::Object(out))
}

pub fn prepend_older_page(mut view: Value, mut page: Value) -> Result<Value, String> {
    let page_turns = obj_mut(&mut page)?
        .remove("turns")
        .and_then(|v| match v {
            Value::Array(a) => Some(a),
            _ => None,
        })
        .ok_or_else(|| "TypeError: page.turns is not an array".to_string())?;
    let view_turns = obj_mut(&mut view)?
        .remove("turns")
        .and_then(|v| match v {
            Value::Array(a) => Some(a),
            _ => None,
        })
        .ok_or_else(|| "TypeError: view.turns is not an array".to_string())?;
    let mut turns = page_turns;
    turns.extend(view_turns);
    let has_more = obj(&page)?
        .get("has_more")
        .cloned()
        .unwrap_or_else(crate::js::undefined);
    let mut out = Map::new();
    out.insert("turns".into(), Value::Array(turns));
    out.insert("hasMore".into(), has_more);
    Ok(Value::Object(out))
}

pub(crate) fn undoable_opener_index(turn: &Value) -> Result<Option<usize>, String> {
    if turn.is_null() || crate::js::is_undefined(turn) {
        return Err(cannot_read(turn, "kind"));
    }
    if field_str(turn, "kind").as_deref() != Some("agent") {
        return Ok(None);
    }
    let items = items_of(turn)?;
    let mut opener_idx: Option<usize> = None;
    for (idx, item) in items.iter().enumerate() {
        if item.is_null() || crate::js::is_undefined(item) {
            return Err(cannot_read(item, "type"));
        }
        if field_str(item, "type").as_deref() == Some("user_message")
            && field_str(item, "placement").as_deref() == Some("opener")
        {
            opener_idx = Some(idx);
            break;
        }
    }
    let Some(idx) = opener_idx else {
        return Ok(None);
    };
    let origin = obj(&items[idx])?.get("origin").ok_or_else(|| {
        "TypeError: Cannot read properties of undefined (reading 'kind')".to_string()
    })?;
    if origin.is_null() || crate::js::is_undefined(origin) {
        return Err(cannot_read(origin, "kind"));
    }
    let origin_kind = field_str(origin, "kind");
    match origin_kind.as_deref() {
        Some("user") | Some("skill") | Some("plugin_command") => Ok(Some(idx)),
        _ => Ok(None),
    }
}

pub fn undoable_opener(turn: Value) -> Result<Option<Value>, String> {
    let idx = undoable_opener_index(&turn)?;
    match idx {
        Some(i) => Ok(Some(items_of(&turn)?[i].clone())),
        None => Ok(None),
    }
}

pub fn turn_result(turn: Value) -> Result<String, String> {
    if turn.is_null() || crate::js::is_undefined(&turn) {
        return Err(cannot_read(&turn, "status"));
    }
    if field_str(&turn, "status").as_deref() == Some("running") {
        return Ok("running".into());
    }
    match field_str(&turn, "outcome").as_deref() {
        Some("failed") => Ok("failed".into()),
        Some("interrupted") => Ok("cancelled".into()),
        _ => Ok("completed".into()),
    }
}

pub fn find_prompt_message(turns: Value, prompt_id: String) -> Result<Option<Value>, String> {
    let units: Vec<u16> = prompt_id.encode_utf16().collect();
    find_prompt_message_units(turns, &units)
}

pub fn find_prompt_message_units(
    turns: Value,
    prompt_units: &[u16],
) -> Result<Option<Value>, String> {
    if turns.is_null() || crate::js::is_undefined(&turns) {
        return Err(cannot_read(&turns, "length"));
    }
    // Collect candidate turns by reference where possible; array-like objects
    // are materialized (malformed input only).
    let mut materialized: Vec<Value> = Vec::new();
    let turn_refs: Vec<&Value> = match &turns {
        Value::Array(arr) => arr.iter().collect(),
        Value::String(s) => {
            if s.is_empty() {
                return Ok(None);
            }
            return Err("TypeError: turn.items is not iterable".into());
        }
        Value::Object(o) => {
            if let Some(units) = crate::js::string_units(&turns) {
                if units.is_empty() {
                    return Ok(None);
                }
                return Err("TypeError: turn.items is not iterable".into());
            }
            let len = o.get("length").and_then(crate::js::as_number);
            let Some(len) = len else {
                return Ok(None);
            };
            let n = if len.is_nan() || len <= 0.0 {
                0usize
            } else {
                (len.min(1_000_000.0)) as usize
            };
            for i in 0..n {
                match o.get(&i.to_string()) {
                    Some(v) => materialized.push(v.clone()),
                    None => materialized.push(crate::js::undefined()),
                }
            }
            materialized.iter().collect()
        }
        _ => return Ok(None),
    };
    for turn in turn_refs.iter().rev() {
        if turn.is_null() || crate::js::is_undefined(turn) {
            return Err(cannot_read(turn, "items"));
        }
        let items_val = match turn.as_object().and_then(|m| m.get("items")) {
            Some(v) => v,
            None => {
                return Err("TypeError: turn.items is not iterable".into());
            }
        };
        // String items iterate code points in JS; every char's `.type` is
        // undefined, so no item in a string-items turn can match.
        let mut char_items: Vec<Value> = Vec::new();
        let items: &[Value] = match items_val {
            Value::Array(arr) => arr.as_slice(),
            Value::String(_) => {
                char_items.push(Value::Null);
                &[]
            }
            other if crate::js::string_units(other).is_some() => &[],
            _ => return Err("TypeError: turn.items is not iterable".into()),
        };
        for item in items {
            if item.is_null() || crate::js::is_undefined(item) {
                return Err(cannot_read(item, "type"));
            }
            if field_str(item, "type").as_deref() != Some("user_message") {
                continue;
            }
            let prompt_ids = match item.as_object().and_then(|m| m.get("prompt_ids")) {
                Some(v) => v,
                None => {
                    return Err(
                        "TypeError: Cannot read properties of undefined (reading 'includes')"
                            .into(),
                    );
                }
            };
            if prompt_ids.is_null() {
                return Err(cannot_read(prompt_ids, "includes"));
            }
            if crate::js::is_undefined(prompt_ids) {
                return Err(cannot_read(prompt_ids, "includes"));
            }
            let matched = match prompt_ids {
                Value::Array(values) => values.iter().any(|v| match v {
                    Value::String(s) => {
                        s.encode_utf16().eq(prompt_units.iter().copied())
                    }
                    other => crate::js::string_units(other)
                        .is_some_and(|u| u.as_slice() == prompt_units),
                }),
                Value::String(s) => {
                    let hay: Vec<u16> = s.encode_utf16().collect();
                    units_contains(&hay, prompt_units)
                }
                other => match crate::js::string_units(other) {
                    Some(units) => units_contains(&units, prompt_units),
                    None => {
                        return Err(
                            "TypeError: item.prompt_ids.includes is not a function".into()
                        );
                    }
                },
            };
            if matched {
                let mut out = Map::new();
                out.insert("turn".into(), (*turn).clone());
                out.insert("item".into(), item.clone());
                return Ok(Some(Value::Object(out)));
            }
        }
    }
    Ok(None)
}

fn units_contains(haystack: &[u16], needle: &[u16]) -> bool {
    if needle.is_empty() {
        return true;
    }
    needle.len() <= haystack.len()
        && haystack
            .windows(needle.len())
            .any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn append_delta_treats_undefined_field_as_missing() {
        let item = json!({"item_id":"i1","text":{"$undefined":true}});
        let out = append_delta(item, "text", &"hello".encode_utf16().collect::<Vec<_>>()).unwrap();
        assert_eq!(out["text"], json!("hello"));
    }

    #[test]
    fn append_delta_appends_to_utf16_marker() {
        let item = json!({"item_id":"i1","text":{"$utf16":[0xD83D,0xDE00]}});
        let out = append_delta(item, "text", &"!".encode_utf16().collect::<Vec<_>>()).unwrap();
        assert_eq!(out["text"], json!("\u{1F600}!"));
    }

    #[test]
    fn append_delta_keeps_lone_surrogate_as_marker() {
        let item = json!({"item_id":"i1","text":{"$utf16":[0xD83D]}});
        let out = append_delta(item, "text", &"x".encode_utf16().collect::<Vec<_>>()).unwrap();
        assert_eq!(out["text"], json!({"$utf16":[0xD83D, 120]}));
    }

    #[test]
    fn turn_updated_with_undefined_step_preserves_steps() {
        let view = json!({"turns":[{"turn_id":"t1","steps":[{"index":0,"label":"a"}]}],"hasMore":false});
        let frame = json!({"type":"turn.updated","turn_id":"t1","step":{"$undefined":true}});
        let out = apply_conversation_frame(view, frame).unwrap();
        assert_eq!(out["turns"][0]["steps"], json!([{"index":0,"label":"a"}]));
    }

    #[test]
    fn str_field_resolves_utf16_marker() {
        let frame = json!({"type":"item.delta","turn_id":"t1","item_id":{"$utf16":[105,49]},"field":"text","delta":"hi"});
        assert_eq!(str_field(&frame, "item_id").unwrap(), "i1");
    }
}

#[cfg(test)]
mod ts_parity_tests {
    use super::*;
    use serde_json::json;

    const AT: &str = "2026-01-01T00:00:00.000Z";

    fn hdr(ordinal: i64) -> Value {
        json!({
            "turn_id": format!("t{ordinal}"),
            "ordinal": ordinal,
            "turn_number": ordinal + 1,
            "kind": "agent",
            "status": "ended",
            "outcome": "completed",
            "started_at": AT,
            "steps": []
        })
    }

    fn hdr_running(ordinal: i64) -> Value {
        let mut h = hdr(ordinal);
        h["status"] = json!("running");
        h["outcome"] = json!({"$undefined": true});
        h
    }

    fn turn(ordinal: i64, items: Vec<Value>) -> Value {
        let mut t = hdr(ordinal);
        t["items"] = json!(items);
        t
    }

    fn opener(id: &str, text: &str) -> Value {
        json!({
            "type": "user_message",
            "item_id": id,
            "status": "ended",
            "outcome": "completed",
            "created_at": AT,
            "prompt_ids": [id],
            "placement": "opener",
            "origin": {"kind": "user"},
            "text": text,
            "attachments": [],
            "skills": []
        })
    }

    fn answer(id: &str, text: &str, status: &str) -> Value {
        json!({
            "type": "assistant_message",
            "item_id": id,
            "status": status,
            "outcome": if status == "ended" { json!("completed") } else { json!({"$undefined": true}) },
            "step_index": 1,
            "created_at": AT,
            "text": text
        })
    }

    fn tool(id: &str, extra: Value) -> Value {
        let mut t = json!({
            "type": "tool_call",
            "item_id": id,
            "status": "ended",
            "outcome": "completed",
            "step_index": 1,
            "created_at": AT,
            "started_at": AT,
            "name": "Bash",
            "input": {"command": "pnpm build"},
            "output": "ok"
        });
        if let (Some(dst), Some(src)) = (t.as_object_mut(), extra.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        t
    }

    fn frame(v: Value) -> Value {
        v
    }

    // TS conversation.test.ts:205 (identity assertion dropped: Value clone semantics)
    #[test]
    fn ts_applies_turn_and_item_frames() {
        let first = turn(0, vec![opener("p0", "hello"), answer("s0:0", "hi", "ended")]);
        let mut view = json!({"turns": [first.clone()], "hasMore": false});
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "turn.started", "turn": hdr_running(1)})),
        )
        .unwrap();
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.ended", "turn_id": "t1", "item": opener("p1", "next")})),
        )
        .unwrap();
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.started", "turn_id": "t1", "item": answer("a1", "Hel", "running")})),
        )
        .unwrap();
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.delta", "turn_id": "t1", "item_id": "a1", "field": "text", "delta": "lo"})),
        )
        .unwrap();
        assert_eq!(view["turns"][0], first);
        let last = &view["turns"][1]["items"][1];
        assert_eq!(last["text"], "Hello");
        assert_eq!(last["status"], "running");

        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.ended", "turn_id": "t1", "item": answer("a1", "Hello!", "ended")})),
        )
        .unwrap();
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "turn.ended", "turn": hdr(1)})),
        )
        .unwrap();
        assert_eq!(view["turns"][1]["status"], "ended");
        assert_eq!(view["turns"][1]["outcome"], "completed");
        let ids: Vec<&str> = view["turns"][1]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["item_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["p1", "a1"]);
        assert_eq!(view["turns"][1]["items"][1]["text"], "Hello!");
        assert_eq!(view["turns"][1]["items"][1]["status"], "ended");

        view["hasMore"] = json!(true);
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "turns.removed", "turn_ids": ["t1"]})),
        )
        .unwrap();
        assert_eq!(view, json!({"turns": [first], "hasMore": true}));
    }

    // TS conversation.test.ts:226
    #[test]
    fn ts_shallow_merges_and_appends_named_field() {
        let mut start_turn = turn(0, vec![opener("p0", "build it")]);
        start_turn["status"] = json!("running");
        start_turn["outcome"] = json!({"$undefined": true});
        let mut view = json!({"turns": [start_turn], "hasMore": false});
        let mut started = tool(
            "call-1",
            json!({"status": "running", "outcome": {"$undefined": true}, "stage": "input", "input": {"$undefined": true}, "output": {"$undefined": true}}),
        );
        started["status"] = json!("running");
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.started", "turn_id": "t0", "item": started})),
        )
        .unwrap();
        for (field, delta) in [
            ("input_text", "{\"command\":"),
            ("input_text", "\"pnpm build\"}"),
        ] {
            view = apply_conversation_frame(
                view,
                frame(json!({"type": "item.delta", "turn_id": "t0", "item_id": "call-1", "field": field, "delta": delta})),
            )
            .unwrap();
        }
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.updated", "turn_id": "t0", "item_id": "call-1", "set": {"stage": "executing", "input": {"command": "pnpm build"}}})),
        )
        .unwrap();
        for delta in ["compiling\n", "linking\n"] {
            view = apply_conversation_frame(
                view,
                frame(json!({"type": "item.delta", "turn_id": "t0", "item_id": "call-1", "field": "output", "delta": delta})),
            )
            .unwrap();
        }
        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.updated", "turn_id": "t0", "item_id": "call-1", "set": {"progress": {"percent": 50, "status": "halfway"}}})),
        )
        .unwrap();
        let item = &view["turns"][0]["items"][1];
        assert_eq!(item["status"], "running");
        assert_eq!(item["stage"], "executing");
        assert_eq!(item["name"], "Bash");
        assert_eq!(item["input_text"], "{\"command\":\"pnpm build\"}");
        assert_eq!(item["input"], json!({"command": "pnpm build"}));
        assert_eq!(item["output"], "compiling\nlinking\n");
        assert_eq!(item["progress"], json!({"percent": 50, "status": "halfway"}));

        view = apply_conversation_frame(
            view,
            frame(json!({"type": "item.ended", "turn_id": "t0", "item": tool("call-1", json!({"output": "built"}))})),
        )
        .unwrap();
        assert_eq!(
            view["turns"][0]["items"][1],
            tool("call-1", json!({"output": "built"}))
        );
    }

    // TS conversation.test.ts:264 (identity assertions dropped)
    #[test]
    fn ts_merge_latest_page_keeps_older_local_turns() {
        let local = json!({"turns": [turn(0, vec![]), turn(1, vec![]), turn(2, vec![]), turn(3, vec![])], "hasMore": true});
        let page = json!({"turns": [turn(2, vec![answer("x", "fresh", "ended")]), turn(4, vec![])], "has_more": true});
        let merged = merge_latest_page(local.clone(), page.clone()).unwrap();
        let ids: Vec<&str> = merged["turns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["turn_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["t0", "t1", "t2", "t4"]);
        assert_eq!(merged["hasMore"], true);
        let mut local2 = local;
        local2["hasMore"] = json!(false);
        assert_eq!(
            merge_latest_page(local2, page).unwrap()["hasMore"],
            false
        );
    }

    // TS conversation.test.ts:277
    #[test]
    fn ts_prepend_older_page_puts_page_first() {
        let view = prepend_older_page(
            json!({"turns": [turn(2, vec![]), turn(3, vec![])], "hasMore": true}),
            json!({"turns": [turn(0, vec![]), turn(1, vec![])], "has_more": false}),
        )
        .unwrap();
        let ids: Vec<&str> = view["turns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["turn_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["t0", "t1", "t2", "t3"]);
        assert_eq!(view["hasMore"], false);
        let view2 = prepend_older_page(
            empty_conversation(),
            json!({"turns": [turn(0, vec![])], "has_more": true}),
        )
        .unwrap();
        assert_eq!(view2["hasMore"], true);
    }

    #[test]
    fn regression_num_marker_step_index() {
        // step.index = -0 replaces index 0 (TS === semantics); Infinity appends.
        let steps = vec![json!({"index": 0, "label": "old"})];
        let out = upsert_step(
            steps.clone(),
            &json!({"index": {"$num": "-0"}, "label": "new"}),
        );
        assert_eq!(out, vec![json!({"index": {"$num": "-0"}, "label": "new"})]);
        let out2 = upsert_step(
            steps,
            &json!({"index": {"$num": "Infinity"}, "label": "inf"}),
        );
        assert_eq!(out2.len(), 2);
        assert_eq!(out2[1]["label"], "inf");
    }

    #[test]
    fn regression_lone_surrogate_delta() {
        let view = json!({"turns": [{"turn_id": "t0", "ordinal": 0, "items": [{"item_id": "a1", "type": "assistant_message", "text": "a"}]}], "hasMore": false});
        let frame = json!({"type": "item.delta", "turn_id": "t0", "item_id": "a1", "field": "text", "delta": {"$utf16": [0xD83D]}});
        let out = apply_conversation_frame(view, frame).unwrap();
        assert_eq!(
            out["turns"][0]["items"][0]["text"],
            json!({"$utf16": [97, 0xD83D]})
        );
    }

    #[test]
    fn regression_turns_removed_undefined_element() {
        let view = json!({"turns": [{"turn_id": "keep", "ordinal": 0, "items": []}, {"ordinal": 1, "items": []}], "hasMore": false});
        let frame = json!({"type": "turns.removed", "turn_ids": [{"$undefined": true}]});
        let out = apply_conversation_frame(view, frame).unwrap();
        assert_eq!(out["turns"].as_array().unwrap().len(), 1);
        assert_eq!(out["turns"][0]["turn_id"], "keep");
    }

    #[test]
    fn regression_upsert_header_missing_items_key() {
        let view = json!({"turns": [{"turn_id": "t1", "ordinal": 0}], "hasMore": false});
        let frame = json!({"type": "turn.ended", "turn": {"turn_id": "t1", "ordinal": 0, "kind": "agent", "status": "ended", "started_at": AT, "steps": []}});
        let out = apply_conversation_frame(view, frame).unwrap();
        assert_eq!(out["turns"][0]["items"], json!({"$undefined": true}));
    }

    #[test]
    fn regression_merge_first_undefined_takes_page() {
        let view = json!({"turns": [turn(0, vec![])], "hasMore": true});
        let page = json!({"turns": [{"$undefined": true}], "has_more": false});
        let out = merge_latest_page(view, page).unwrap();
        assert_eq!(out["turns"], json!([{"$undefined": true}]));
        assert_eq!(out["hasMore"], false);
    }

    #[test]
    fn regression_unknown_frame_type_is_undefined_marker() {
        let view = empty_conversation();
        for ty in ["notice", "turns", "turns.failed", "something.else"] {
            let out = apply_conversation_frame(
                view.clone(),
                json!({"type": ty}),
            )
            .unwrap();
            assert_eq!(out, json!({"$undefined": true}), "frame type {ty}");
        }
    }

    #[test]
    fn regression_wrapped_undefined_turn_id_is_not_undefined() {
        // A user object {"$object":{"$undefined":true}} arriving via wire read
        // must not be mistaken for the undefined marker when matching ids.
        let view = json!({"turns": [{"ordinal": 0, "items": []}], "hasMore": false});
        let frame = json!({"type": "turn.updated", "turn_id": {"$object": {"$undefined": true}}, "retry": {"attempt": 1}});
        let out = apply_conversation_frame(view.clone(), frame).unwrap();
        assert_eq!(out, view);
    }

    #[test]
    fn frame_types_and_empty_conversation_match_ts() {
        assert_eq!(
            CONVERSATION_FRAME_TYPES,
            [
                "turns",
                "turns.removed",
                "turns.failed",
                "turn.started",
                "turn.updated",
                "turn.ended",
                "item.started",
                "item.updated",
                "item.ended",
                "item.delta",
                "item.removed",
                "notice",
            ]
        );
        assert_eq!(
            empty_conversation(),
            json!({"turns": [], "hasMore": false})
        );
    }

    #[test]
    fn regression_wire_marker_shaped_user_object_roundtrips() {
        fn encode_plain(w: &mut crate::wire::Writer, v: &Value) {
            match v {
                Value::Null => w.tag(1),
                Value::Bool(b) => w.tag(if *b { 3 } else { 2 }),
                Value::Number(n) => {
                    w.tag(4);
                    w.f64(n.as_f64().unwrap());
                }
                Value::String(s) => {
                    w.tag(5);
                    let units: Vec<u16> = s.encode_utf16().collect();
                    w.count(units.len());
                    for u in units {
                        w.0.extend_from_slice(&u.to_le_bytes());
                    }
                }
                Value::Array(a) => {
                    w.tag(6);
                    w.count(a.len());
                    for x in a {
                        encode_plain(w, x);
                    }
                }
                Value::Object(o) => {
                    w.tag(7);
                    w.count(o.len());
                    for (k, x) in o {
                        let units: Vec<u16> = k.encode_utf16().collect();
                        w.count(units.len());
                        for u in units {
                            w.0.extend_from_slice(&u.to_le_bytes());
                        }
                        encode_plain(w, x);
                    }
                }
            }
        }
        for (original, port_visible) in [
            (
                json!({"meta": {"$num": "NaN"}}),
                json!({"meta": {"$object": {"$num": "NaN"}}}),
            ),
            (
                json!({"meta": {"$undefined": true}}),
                json!({"meta": {"$object": {"$undefined": true}}}),
            ),
            (
                json!({"meta": {"$utf16": [104, 105]}}),
                json!({"meta": {"$object": {"$utf16": [104, 105]}}}),
            ),
        ] {
            let mut w1 = crate::wire::Writer::default();
            encode_plain(&mut w1, &original);
            let mut r1 = crate::wire::Reader::new(&w1.0);
            let port_value = crate::wire::read_dyn(&mut r1).unwrap();
            assert_eq!(port_value, port_visible, "port-visible form of {original}");
            let mut w2 = crate::wire::Writer::default();
            crate::wire::write_dyn(&mut w2, &port_value);
            assert_eq!(w2.0, w1.0, "wire roundtrip of {original}");
        }
    }
}
