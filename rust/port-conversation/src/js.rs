//! JS values that JSON cannot express, and the JSON transport of the bindings.

#![forbid(unsafe_code)]

const MARKER_KEYS: [&str; 10] = [
    "$undefined",
    "$utf16",
    "$num",
    "$bigint",
    "$date",
    "$bytes",
    "$buffer",
    "$map",
    "$set",
    "$object",
];

pub fn is_marker_object_value(v: &serde_json::Value) -> bool {
    v.as_object().is_some_and(|o| is_marker_object(o))
}

fn is_marker_object(o: &serde_json::Map<String, serde_json::Value>) -> bool {
    o.len() == 1
        && o.keys()
            .next()
            .is_some_and(|k| MARKER_KEYS.contains(&k.as_str()))
}

fn parse_json_value(text: &str) -> Result<serde_json::Value, String> {
    let mut de = serde_json::Deserializer::from_str(text);
    let value = <serde_json::Value as serde::Deserialize>::deserialize(&mut de)
        .map_err(|e| format!("TypeError: {e}"))?;
    de.end().map_err(|e| format!("TypeError: {e}"))?;
    Ok(value)
}

fn unwrap_object_markers(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(unwrap_object_markers).collect())
        }
        serde_json::Value::Object(mut o) => {
            if o.len() == 1
                && o.get("$object")
                    .and_then(serde_json::Value::as_object)
                    .is_some_and(is_marker_object)
                && let Some(serde_json::Value::Object(inner)) = o.remove("$object")
            {
                return serde_json::Value::Object(
                    inner
                        .into_iter()
                        .map(|(k, v)| (k, unwrap_object_markers(v)))
                        .collect(),
                );
            }
            serde_json::Value::Object(
                o.into_iter()
                    .map(|(k, v)| (k, unwrap_object_markers(v)))
                    .collect(),
            )
        }
        other => other,
    }
}

fn is_json_marker_key_token(key_token: &str) -> bool {
    if let Some(inner) = key_token
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        && !inner.contains('\\')
    {
        return MARKER_KEYS.contains(&inner);
    }
    serde_json::from_str::<String>(key_token)
        .ok()
        .is_some_and(|k| MARKER_KEYS.contains(&k.as_str()))
}

struct JsonMarkerEscaper<'a> {
    bytes: &'a [u8],
    pos: usize,
    /// Output offsets of the objects to wrap under `$object`, spliced in at the end.
    wraps: Vec<usize>,
}

impl<'a> JsonMarkerEscaper<'a> {
    fn skip_ws(&mut self) {
        while matches!(self.bytes.get(self.pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn scan_string(&mut self) -> &'a str {
        let start = self.pos;
        self.pos += 1;
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            if b == b'\\' {
                if self.pos < self.bytes.len() {
                    self.pos += 1;
                }
            } else if b == b'"' {
                break;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("")
    }

    fn write_escaped(&mut self, out: &mut String) {
        self.skip_ws();
        match self.bytes.get(self.pos) {
            Some(b'{') => self.write_object(out),
            Some(b'[') => self.write_array(out),
            Some(b'"') => out.push_str(self.scan_string()),
            Some(_) => {
                let start = self.pos;
                while let Some(&b) = self.bytes.get(self.pos) {
                    if matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r') {
                        break;
                    }
                    self.pos += 1;
                }
                if let Ok(tok) = std::str::from_utf8(&self.bytes[start..self.pos]) {
                    out.push_str(tok);
                }
            }
            None => {}
        }
    }

    fn write_array(&mut self, out: &mut String) {
        self.pos += 1;
        out.push('[');
        let mut first = true;
        loop {
            self.skip_ws();
            if self.bytes.get(self.pos) == Some(&b']') {
                self.pos += 1;
                break;
            }
            if !first {
                out.push(',');
            }
            first = false;
            self.write_escaped(out);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => break,
            }
        }
        out.push(']');
    }

    fn write_object(&mut self, out: &mut String) {
        self.pos += 1;
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            out.push_str("{}");
            return;
        }
        let obj_start = out.len();
        out.push('{');
        let mut entry_count = 0usize;
        let mut first_key: Option<&'a str> = None;
        loop {
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b'"') {
                break;
            }
            if entry_count > 0 {
                out.push(',');
            }
            let key = self.scan_string();
            if entry_count == 0 {
                first_key = Some(key);
            }
            entry_count += 1;
            out.push_str(key);
            out.push(':');
            self.skip_ws();
            if self.bytes.get(self.pos) == Some(&b':') {
                self.pos += 1;
            }
            self.write_escaped(out);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => break,
            }
        }
        out.push('}');
        if entry_count == 1 && first_key.is_some_and(is_json_marker_key_token) {
            self.wraps.push(obj_start);
            out.push('}');
        }
    }
}

fn escape_json_markers(text: &str) -> String {
    let mut escaper = JsonMarkerEscaper {
        bytes: text.as_bytes(),
        pos: 0,
        wraps: Vec::new(),
    };
    let mut out = String::with_capacity(text.len());
    escaper.write_escaped(&mut out);
    if escaper.wraps.is_empty() {
        return out;
    }
    escaper.wraps.sort_unstable();
    let prefix = "{\"$object\":";
    let mut wrapped = String::with_capacity(out.len() + escaper.wraps.len() * prefix.len());
    let mut done = 0;
    for at in escaper.wraps {
        wrapped.push_str(&out[done..at]);
        wrapped.push_str(prefix);
        done = at;
    }
    wrapped.push_str(&out[done..]);
    wrapped
}

/// Reads a structured argument sent by `index.cjs`.
pub fn from_json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    if text == "{\"$undefined\":true}" {
        if let Ok(value) = serde_json::from_str::<T>(text) {
            return Ok(value);
        }
        return serde_json::from_str::<T>("null").map_err(|e| format!("TypeError: {e}"));
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let value =
        <T as serde::Deserialize>::deserialize(&mut de).map_err(|e| format!("TypeError: {e}"))?;
    de.end().map_err(|e| format!("TypeError: {e}"))?;
    Ok(value)
}

/// Reads a typed structured argument sent by `index.cjs`, unwrapping `$object` marker escapes.
pub fn from_plain_json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    if text == "{\"$undefined\":true}" {
        return serde_json::from_str::<T>("null").map_err(|e| format!("TypeError: {e}"));
    }
    if !text.contains("\"$object\"") {
        return from_json(text);
    }
    let value = unwrap_object_markers(parse_json_value(text)?);
    serde_json::from_value(value).map_err(|e| format!("TypeError: {e}"))
}

/// Writes a structured result for `index.cjs`.
pub fn to_json<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| e.to_string())
}

/// Writes a typed structured result for `index.cjs`, escaping marker-shaped objects under `$object`.
pub fn to_plain_json<T: serde::Serialize>(value: &T) -> Result<String, String> {
    let text = serde_json::to_string(value).map_err(|e| e.to_string())?;
    if !text.contains("\"$") && !text.contains("\\u0024") {
        return Ok(text);
    }
    Ok(escape_json_markers(&text))
}

/// JS `undefined` inside a structured value: `{ a: undefined }` is not `{ a: null }`.
pub fn undefined() -> serde_json::Value {
    serde_json::json!({ "$undefined": true })
}

/// Whether a structured value received from JS was `undefined`.
pub fn is_undefined(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|o| {
        o.len() == 1 && o.get("$undefined") == Some(&serde_json::Value::Bool(true))
    })
}

/// A JS string from UTF-16 code units: a plain string when well-formed, else a marker that
/// `index.cjs` turns into the exact JS string, lone surrogates included.
pub fn utf16_string(units: &[u16]) -> serde_json::Value {
    match String::from_utf16(units) {
        Ok(s) => serde_json::Value::String(s),
        Err(_) => serde_json::json!({ "$utf16": units }),
    }
}

/// The UTF-16 code units of a string received from JS, plain or marked.
pub fn string_units(value: &serde_json::Value) -> Option<Vec<u16>> {
    match value {
        serde_json::Value::String(s) => Some(s.encode_utf16().collect()),
        serde_json::Value::Object(o) if o.len() == 1 => o
            .get("$utf16")?
            .as_array()?
            .iter()
            .map(|u| u.as_u64().and_then(|u| u16::try_from(u).ok()))
            .collect(),
        _ => None,
    }
}

/// A JS number inside a structured value. JSON has no NaN, Infinity or -0: those cross as
/// `{"$num": "NaN"}` and friends, which `index.cjs` turns back into numbers.
pub fn number(n: f64) -> serde_json::Value {
    if n.is_nan() {
        serde_json::json!({ "$num": "NaN" })
    } else if n.is_infinite() {
        serde_json::json!({ "$num": if n > 0.0 { "Infinity" } else { "-Infinity" } })
    } else if n == 0.0 && n.is_sign_negative() {
        serde_json::json!({ "$num": "-0" })
    } else if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        serde_json::Value::from(n as i64)
    } else {
        serde_json::Value::from(n)
    }
}

/// JS `Array.prototype.sort(compare)`, as V8 runs it.
///
/// With a consistent comparator any stable sort agrees with JS. With one that returns NaN or
/// contradicts itself, the order depends on the algorithm: under 64 elements this reproduces
/// V8's TimSort exactly (one run, then binary insertion); longer arrays use Rust's stable sort.
pub fn sort<T>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> f64) {
    let n = items.len();
    if n < 2 {
        return;
    }
    if n >= 64 {
        items.sort_by(|a, b| {
            compare(a, b)
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        return;
    }
    // CountAndMakeRun: the leading ascending run, or strictly descending run (reversed).
    let mut run = 2;
    let descending = compare(&items[1], &items[0]) < 0.0;
    while run < n {
        let order = compare(&items[run], &items[run - 1]);
        if (descending && order >= 0.0) || (!descending && order < 0.0) {
            break;
        }
        run += 1;
    }
    if descending {
        items[..run].reverse();
    }
    // BinaryInsertionSort of the rest.
    for start in run..n {
        let (mut left, mut right) = (0, start);
        while left < right {
            let mid = left + ((right - left) >> 1);
            if compare(&items[start], &items[mid]) < 0.0 {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        items[left..=start].rotate_right(1);
    }
}

/// A number received from JS inside a structured value, plain or marked.
pub fn as_number(value: &serde_json::Value) -> Option<f64> {
    match value {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::Object(o) if o.len() == 1 => match o.get("$num")?.as_str()? {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            "-0" => Some(-0.0),
            _ => None,
        },
        _ => None,
    }
}
/// JS `Number.prototype.toString()` (what `${n}` and `String(n)` print): `1e+21`, `5e-324`,
/// `0` for `-0`, `NaN`, `Infinity`, and the shortest digits that read back as the same number
/// (the closest of them on a tie, as V8 picks). The digits come from serde_json's printer, several
/// times faster than `format!`.
#[allow(dead_code)]
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.fract() == 0.0 && x.abs() < 9007199254740992.0 {
        return (x as i64).to_string();
    }
    let json = serde_json::to_string(&x).unwrap_or_default();
    let (sign, json) = match json.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", json.as_str()),
    };
    let (mantissa, exponent) = match json.find(['e', 'E']) {
        Some(i) => (&json[..i], json[i + 1..].parse::<i64>().unwrap_or(0)),
        None => (json, 0),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let all = format!("{int}{frac}");
    let lead = all.len() - all.trim_start_matches('0').len();
    let digits = all[lead..].trim_end_matches('0');
    let k = digits.len() as i64;
    let n = int.len() as i64 - lead as i64 + exponent;
    let mut out = String::with_capacity(digits.len() + 8);
    out.push_str(sign);
    if k <= n && n <= 21 {
        out.push_str(digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(digits);
    } else {
        let e = n - 1;
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&e.abs().to_string());
    }
    out
}

/// JS `Math.round`: the nearest integer, halves toward positive infinity (`-2.5` gives `-2`,
/// where Rust's `round` gives `-3`), and `-0` for negatives that round to zero.
#[allow(dead_code)]
pub fn math_round(x: f64) -> f64 {
    if !x.is_finite() || x == x.trunc() {
        return x;
    }
    let floor = x.floor();
    let r = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    if r == 0.0 && x < 0.0 { -0.0 } else { r }
}

/// JS White_Space + line terminators + U+FEFF (the `String.prototype.trim` set).
pub fn is_js_ws(u: u16) -> bool {
    matches!(u,
        0x0009 | 0x000A | 0x000B | 0x000C | 0x000D | 0x0020 | 0x00A0 | 0x1680
        | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF)
}

pub fn js_trim_units(units: &[u16]) -> &[u16] {
    let mut start = 0;
    let mut end = units.len();
    while start < end && is_js_ws(units[start]) {
        start += 1;
    }
    while end > start && is_js_ws(units[end - 1]) {
        end -= 1;
    }
    &units[start..end]
}

pub fn js_trim_end_units(units: &[u16]) -> &[u16] {
    let mut end = units.len();
    while end > 0 && is_js_ws(units[end - 1]) {
        end -= 1;
    }
    &units[..end]
}

/// JS `String.prototype.toLowerCase` over UTF-16 units (per-scalar mapping;
/// the contextual final-sigma rule is not applied, which only differs on
/// Greek text — tool names and MIME types are ASCII in practice).
pub fn js_to_lowercase_units(units: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xD800..0xDC00).contains(&u)
            && i + 1 < units.len()
            && (0xDC00..0xE000).contains(&units[i + 1])
        {
            let cp = 0x10000 + (((u as u32 - 0xD800) << 10) | (units[i + 1] as u32 - 0xDC00));
            if let Some(ch) = char::from_u32(cp) {
                for lower in ch.to_lowercase() {
                    let mut buf = [0u16; 2];
                    out.extend_from_slice(lower.encode_utf16(&mut buf));
                }
                i += 2;
                continue;
            }
        }
        if let Some(ch) = char::from_u32(u as u32) {
            for lower in ch.to_lowercase() {
                let mut buf = [0u16; 2];
                out.extend_from_slice(lower.encode_utf16(&mut buf));
            }
        } else {
            out.push(u);
        }
        i += 1;
    }
    out
}

pub(crate) fn single_marker<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    v.as_object()
        .filter(|o| o.len() == 1)
        .and_then(|o| o.get(key))
}

fn escape_json_string_units(units: &[u16], out: &mut String) {
    out.push('"');
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xD800..0xDC00).contains(&u)
            && i + 1 < units.len()
            && (0xDC00..0xE000).contains(&units[i + 1])
        {
            let cp = 0x10000 + (((u as u32 - 0xD800) << 10) | (units[i + 1] as u32 - 0xDC00));
            if let Some(ch) = char::from_u32(cp) {
                out.push(ch);
                i += 2;
                continue;
            }
        }
        match u {
            0x22 => out.push_str("\\\""),
            0x5C => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0C => out.push_str("\\f"),
            0x0A => out.push_str("\\n"),
            0x0D => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            0x00..=0x1F | 0xD800..=0xDFFF => out.push_str(&format!("\\u{u:04x}")),
            _ => {
                if let Some(ch) = char::from_u32(u as u32) {
                    out.push(ch);
                }
            }
        }
        i += 1;
    }
    out.push('"');
}

fn array_index_key(key: &str) -> Option<u32> {
    if key.is_empty() || key.len() > 10 || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }
    key.parse::<u32>().ok().filter(|n| *n < 4_294_967_295)
}

/// `JSON.stringify` with the marker semantics of this crate's transport:
/// undefined-valued object keys are omitted, array undefined becomes null,
/// NaN/Infinity become null, -$num markers decode to JS numbers, $utf16
/// markers encode as JSON strings (lone surrogates as \\uXXXX escapes), and
/// `$bigint` throws like V8. `indent` is the pretty-print width in spaces.
pub fn js_stringify(
    v: &serde_json::Value,
    indent: Option<usize>,
) -> Result<Option<String>, String> {
    fn write_value(
        v: &serde_json::Value,
        indent: Option<usize>,
        level: usize,
        out: &mut String,
    ) -> Result<Option<()>, String> {
        use serde_json::Value;
        if is_undefined(v) {
            return Ok(None);
        }
        if let Some(units) = string_units(v) {
            escape_json_string_units(&units, out);
            return Ok(Some(()));
        }
        if single_marker(v, "$num").is_some() {
            match as_number(v) {
                Some(x) if x.is_nan() || x.is_infinite() => out.push_str("null"),
                Some(x) if x == 0.0 && x.is_sign_negative() => out.push_str("0"),
                Some(x) => out.push_str(&number_to_string(x)),
                None => out.push_str("null"),
            }
            return Ok(Some(()));
        }
        if single_marker(v, "$bigint").is_some() {
            return Err("TypeError: Do not know how to serialize a BigInt".to_string());
        }
        if let Some(date) = single_marker(v, "$date") {
            if date.as_str() == Some("Invalid") {
                out.push_str("null");
            } else {
                write_value(date, indent, level, out)?;
            }
            return Ok(Some(()));
        }
        if let Some(bytes) = single_marker(v, "$bytes").and_then(Value::as_array) {
            let obj: serde_json::Map<String, Value> = bytes
                .iter()
                .enumerate()
                .map(|(i, b)| (i.to_string(), b.clone()))
                .collect();
            return write_value(&Value::Object(obj), indent, level, out);
        }
        if let Some(bytes) = single_marker(v, "$buffer").and_then(Value::as_array) {
            let obj = serde_json::json!({"type": "Buffer", "data": bytes});
            return write_value(&obj, indent, level, out);
        }
        if single_marker(v, "$map").is_some() || single_marker(v, "$set").is_some() {
            out.push_str("{}");
            return Ok(Some(()));
        }
        if let Some(inner) = single_marker(v, "$object") {
            return write_value(inner, indent, level, out);
        }
        match v {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => {
                let x = n.as_f64().unwrap_or(f64::NAN);
                if x.is_nan() || x.is_infinite() {
                    out.push_str("null");
                } else {
                    out.push_str(&number_to_string(x));
                }
            }
            Value::String(s) => escape_json_string_units(&s.encode_utf16().collect::<Vec<_>>(), out),
            Value::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return Ok(Some(()));
                }
                let pretty = indent.is_some();
                out.push('[');
                for (i, el) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if pretty {
                        out.push('\n');
                        for _ in 0..(level + 1) {
                            for _ in 0..indent.unwrap() {
                                out.push(' ');
                            }
                        }
                    }
                    match write_value(el, indent, level + 1, out)? {
                        Some(()) => {}
                        None => out.push_str("null"),
                    }
                }
                if pretty {
                    out.push('\n');
                    for _ in 0..level {
                        for _ in 0..indent.unwrap() {
                            out.push(' ');
                        }
                    }
                }
                out.push(']');
            }
            Value::Object(o) => {
                let mut entries: Vec<(&String, &Value)> =
                    o.iter().filter(|(_, val)| !is_undefined(val)).collect();
                let mut indexed: Vec<(u32, usize, &String, &Value)> = Vec::new();
                let mut rest_count = 0usize;
                let mut keyed: Vec<Option<(u32, usize, &String, &Value)>> =
                    Vec::with_capacity(entries.len());
                for (i, (k, val)) in entries.drain(..).enumerate() {
                    match array_index_key(k) {
                        Some(idx) => keyed.push(Some((idx, i, k, val))),
                        None => {
                            keyed.push(None);
                            indexed.push((0, i, k, val));
                            rest_count += 1;
                        }
                    }
                }
                let _ = rest_count;
                let mut sorted: Vec<(&String, &Value)> = Vec::with_capacity(keyed.len());
                let mut indexed_only: Vec<(u32, &String, &Value)> = keyed
                    .iter()
                    .filter_map(|e| e.map(|(idx, _, k, v)| (idx, k, v)))
                    .collect();
                indexed_only.sort_by_key(|(idx, _, _)| *idx);
                sorted.extend(indexed_only.iter().map(|(_, k, v)| (*k, *v)));
                sorted.extend(
                    keyed
                        .iter()
                        .filter(|e| e.is_none())
                        .zip(indexed.iter())
                        .map(|(_, e)| (e.2, e.3)),
                );
                if sorted.is_empty() {
                    out.push_str("{}");
                    return Ok(Some(()));
                }
                let pretty = indent.is_some();
                out.push('{');
                for (i, (k, val)) in sorted.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if pretty {
                        out.push('\n');
                        for _ in 0..(level + 1) {
                            for _ in 0..indent.unwrap() {
                                out.push(' ');
                            }
                        }
                    }
                    escape_json_string_units(&k.encode_utf16().collect::<Vec<_>>(), out);
                    out.push(':');
                    if pretty {
                        out.push(' ');
                    }
                    write_value(val, indent, level + 1, out)?;
                }
                if pretty {
                    out.push('\n');
                    for _ in 0..level {
                        for _ in 0..indent.unwrap() {
                            out.push(' ');
                        }
                    }
                }
                out.push('}');
            }
        }
        Ok(Some(()))
    }
    let mut out = String::new();
    match write_value(v, indent, 0, &mut out)? {
        Some(()) => Ok(Some(out)),
        None => Ok(None),
    }
}

/// JS `String(value)` over the transport domain, as UTF-16 units.
pub fn js_to_string(v: &serde_json::Value) -> Vec<u16> {
    use serde_json::Value;
    if is_undefined(v) {
        return "undefined".encode_utf16().collect();
    }
    if let Some(units) = string_units(v) {
        return units;
    }
    if let Some(x) = as_number(v) {
        return number_to_string(x).encode_utf16().collect();
    }
    if let Some(b) = single_marker(v, "$bigint") {
        if let Some(s) = b.as_str() {
            return s.encode_utf16().collect();
        }
    }
    if let Some(d) = single_marker(v, "$date") {
        if let Some(s) = d.as_str() {
            if s == "Invalid" {
                return "Invalid Date".encode_utf16().collect();
            }
            return s.encode_utf16().collect();
        }
    }
    if let Some(bytes) = single_marker(v, "$bytes").and_then(Value::as_array) {
        let parts: Vec<String> = bytes.iter().map(|b| b.as_u64().map(|n| n.to_string()).unwrap_or_default()).collect();
        return parts.join(",").encode_utf16().collect();
    }
    if let Some(bytes) = single_marker(v, "$buffer").and_then(Value::as_array) {
        let raw: Vec<u8> = bytes.iter().filter_map(Value::as_u64).map(|n| n as u8).collect();
        return String::from_utf8_lossy(&raw).encode_utf16().collect();
    }
    match v {
        Value::Null => "null".encode_utf16().collect(),
        Value::Bool(b) => (if *b { "true" } else { "false" }).encode_utf16().collect(),
        Value::Number(n) => number_to_string(n.as_f64().unwrap_or(f64::NAN))
            .encode_utf16()
            .collect(),
        Value::Array(items) => items
            .iter()
            .map(|el| {
                if el.is_null() || is_undefined(el) {
                    Vec::new()
                } else {
                    js_to_string(el)
                }
            })
            .collect::<Vec<Vec<u16>>>()
            .join(&0x2C),
        Value::Object(_) => "[object Object]".encode_utf16().collect(),
        Value::String(_) => unreachable!("string handled by string_units above"),
    }
}

pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9).rem_euclid(12);
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `Date.parse` for the ISO-8601 subset engines emit (`toISOString` output and
/// server timestamps). Non-ISO formats that V8 accepts fall back to NaN here.
/// A missing offset is treated as UTC (JS would use local time).
pub fn date_parse_ms(units: &[u16]) -> f64 {
    let s: Vec<u8> = match units.iter().map(|&u| u8::try_from(u).ok()).collect::<Option<Vec<u8>>>() {
        Some(b) => b,
        None => return f64::NAN,
    };
    let text = match std::str::from_utf8(&s) {
        Ok(t) => t.trim_matches(|c: char| c.is_ascii_whitespace()),
        Err(_) => return f64::NAN,
    };
    let (date_part, time_part) = match text.find(|c| c == 'T' || c == 't' || c == ' ') {
        Some(i) => (&text[..i], Some(text[i + 1..].trim_start())),
        None => (text, None),
    };
    let date_fields: Vec<&str> = date_part.split('-').collect();
    let (year, month, day) = match date_fields.as_slice() {
        [y] => {
            let y: i64 = match y.parse() {
                Ok(v) => v,
                Err(_) => return f64::NAN,
            };
            (y, 1, 1)
        }
        [y, m] => {
            let (Ok(y), Ok(m)) = (y.parse::<i64>(), m.parse::<i64>()) else {
                return f64::NAN;
            };
            (y, m, 1)
        }
        [y, m, d] => {
            let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i64>(), m.parse::<i64>(), d.parse::<i64>()) else {
                return f64::NAN;
            };
            (y, m, d)
        }
        _ => return f64::NAN,
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return f64::NAN;
    }
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month, day) {
        return f64::NAN;
    }
    let mut secs = days * 86400;
    let mut frac_ms: i64 = 0;
    if let Some(time) = time_part {
        if time.is_empty() {
            return f64::NAN;
        }
        let (hms, offset) = split_offset(time);
        let mut it = hms.split(':');
        let hour: i64 = match it.next().and_then(|v| v.parse().ok()) {
            Some(v) => v,
            None => return f64::NAN,
        };
        let minute: i64 = match it.next().and_then(|v| v.parse().ok()) {
            Some(v) => v,
            None => return f64::NAN,
        };
        let sec_part = it.next().unwrap_or("0");
        let (sec_str, frac_str) = match sec_part.split_once('.') {
            Some((a, b)) => (a, b),
            None => (sec_part, ""),
        };
        let second: i64 = match sec_str.parse() {
            Ok(v) => v,
            Err(_) => return f64::NAN,
        };
        if it.next().is_some()
            || hour > 24
            || minute > 59
            || second > 60
            || (hour == 24 && (minute != 0 || second != 0 || !frac_str.is_empty() && frac_str.bytes().any(|b| b != b'0')))
        {
            return f64::NAN;
        }
        if !frac_str.bytes().all(|b| b.is_ascii_digit()) {
            return f64::NAN;
        }
        let mut frac_digits = frac_str.to_string();
        while frac_digits.len() < 3 {
            frac_digits.push('0');
        }
        frac_ms = frac_digits[..3].parse().unwrap_or(0);
        secs += hour * 3600 + minute * 60 + second;
        if hour == 24 {
            secs += 0; // 24:00 already counted as +86400 via hour*3600
        }
        secs -= offset;
    }
    (secs * 1000 + frac_ms) as f64
}

fn split_offset(time: &str) -> (&str, i64) {
    if let Some(t) = time.strip_suffix('Z').or_else(|| time.strip_suffix('z')) {
        return (t, 0);
    }
    if let Some(pos) = time.rfind(|c| c == '+' || c == '-') {
        if pos == 0 {
            return (time, 0);
        }
        if let Some(off) = parse_zone_offset(&time[pos..]) {
            return (&time[..pos], off);
        }
    }
    (time, 0)
}

fn parse_zone_offset(s: &str) -> Option<i64> {
    let (sign, digits_part) = match s.strip_prefix('+') {
        Some(r) => (1i64, r),
        None => (-1i64, s.strip_prefix('-')?),
    };
    let digits: String = digits_part.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 2 && digits.len() != 4 {
        return None;
    }
    if digits_part.contains(':') && digits.len() != 4 {
        return None;
    }
    let oh: i64 = digits[..2].parse().ok()?;
    let om: i64 = if digits.len() == 4 { digits[2..].parse().ok()? } else { 0 };
    if oh > 23 || om > 59 {
        return None;
    }
    Some(sign * (oh * 3600 + om * 60))
}


#[cfg(test)]
mod js_number_tests {
    use super::*;

    #[test]
    fn prints_numbers_as_js_does() {
        for (x, js) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-7.5, "-7.5"),
            (0.1, "0.1"),
            (0.30000000000000004, "0.30000000000000004"),
            (1e21, "1e+21"),
            (123456789012345680000.0, "123456789012345680000"),
            (1e-7, "1e-7"),
            (0.000001, "0.000001"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (2.5e-7, "2.5e-7"),
            (9007199254740993.0, "9007199254740992"),
            (-123456789.0, "-123456789"),
            (1e300, "1e+300"),
            (153596401214599.62, "153596401214599.62"),
            (-25.728225708007812, "-25.728225708007812"),
            (f64::NAN, "NaN"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            assert_eq!(number_to_string(x), js, "{x:?}");
        }
    }

    #[test]
    fn rounds_as_math_round() {
        for (x, js) in [
            (2.5, 3.0),
            (-2.5, -2.0),
            (-2.6, -3.0),
            (0.49999999999999994, 0.0),
            (1.5, 2.0),
            (-0.4, -0.0),
            (4503599627370495.5, 4503599627370496.0),
            (-7.0, -7.0),
        ] {
            let r = math_round(x);
            assert_eq!(r.to_bits(), f64::to_bits(js), "{x}: {r}");
        }
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;

    #[test]
    fn deep_nesting_errors_instead_of_aborting() {
        let text = "[".repeat(500) + &"]".repeat(500);
        assert!(from_json::<serde_json::Value>(&text).is_err());
    }
}
