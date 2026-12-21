pub fn encode_wire_component(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        let code = ch as u32;
        if code > 0x7f || ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", code));
        }
    }
    out
}

fn drive_prefix(part: &str) -> Option<(&str, Option<&str>)> {
    let bytes = part.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let head = &part[..2];
        let rest = &part[2..];
        match rest.chars().next() {
            None => Some((head, None)),
            Some('\\') => Some((head, Some(rest))),
            _ => None,
        }
    } else {
        None
    }
}

pub fn escape_link_dest(value: &str) -> String {
    let parts: Vec<&str> = value.split('/').collect();
    let dest = parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            if index != 0 {
                return encode_wire_component(part);
            }
            match drive_prefix(part) {
                Some((head, rest)) => {
                    if rest.is_none() && parts.len() == 1 {
                        encode_wire_component(part)
                    } else {
                        format!("{}{}", head, encode_wire_component(rest.unwrap_or("")))
                    }
                }
                None => encode_wire_component(part),
            }
        })
        .collect::<Vec<_>>()
        .join("/");
    if let Some(stripped) = dest.strip_prefix("//") {
        format!("/%2F{}", stripped)
    } else {
        dest
    }
}

pub fn escape_link_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '&' => out.push_str("%26"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '\\' | '[' | ']' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_link_text_step(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && matches!(chars[i + 1], '\\' | '[' | ']') {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if chars[i] == '%' && i + 2 < chars.len() {
            let seq: String = chars[i + 1..i + 3].iter().collect();
            let replacement = match seq.as_str() {
                "0A" => Some('\n'),
                "0D" => Some('\r'),
                "26" => Some('&'),
                "3C" => Some('<'),
                "3E" => Some('>'),
                "25" => Some('%'),
                _ => None,
            };
            if let Some(ch) = replacement {
                out.push(ch);
                i += 3;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn unescape_link_text(value: &str) -> String {
    unescape_link_text_step(value)
}

pub fn unescape_rendered_link_text(value: &str) -> String {
    let mut out = unescape_link_text_step(value);
    out = out.replace("\\[", "[").replace("\\]", "]").replace("\\\\", "\\");
    out
}

pub fn decode_uri_component_or_raw(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
            return value.to_string();
        }
        out.push(bytes[i]);
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(decoded) => decoded,
        Err(_) => value.to_string(),
    }
}

pub fn unescape_link_dest(value: &str, angle: bool) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            let next = chars[i + 1];
            let escapable = if angle { matches!(next, '\\' | '<' | '>') } else { matches!(next, '\\' | '(' | ')') };
            if escapable {
                out.push(next);
                i += 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    decode_uri_component_or_raw(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn encodes_wire_components_like_ts() {
        assert_eq!(encode_wire_component("a b/c"), "a%20b%2Fc");
        assert_eq!(encode_wire_component("中文"), "中文");
        assert_eq!(encode_wire_component("x#y"), "x%23y");
    }

    #[core::prelude::v1::test]
    fn escapes_windows_and_unc_destinations() {
        assert_eq!(escape_link_dest("C:\\repo\\a b"), "C:%5Crepo%5Ca%20b");
        assert_eq!(escape_link_dest("C:/repo/a"), "C:/repo/a");
        assert_eq!(escape_link_dest("//server/share"), "/%2Fserver/share");
        assert_eq!(escape_link_dest("a/b c"), "a/b%20c");
    }

    #[core::prelude::v1::test]
    fn escapes_and_unescapes_link_text() {
        let raw = "50% & <a> [x]\\y\nz";
        let escaped = escape_link_text(raw);
        assert_eq!(escaped, "50%25 %26 %3Ca%3E \\[x\\]\\\\y%0Az");
        assert_eq!(unescape_link_text(&escaped), raw);
    }

    #[core::prelude::v1::test]
    fn unescapes_rendered_text_and_dests() {
        assert_eq!(unescape_rendered_link_text("a%0Ab%26c%25"), "a\nb&c%");
        assert_eq!(decode_uri_component_or_raw("a%20b"), "a b");
        assert_eq!(decode_uri_component_or_raw("bad%ZZ"), "bad%ZZ");
        assert_eq!(unescape_link_dest("a\\(b\\)", false), "a(b)");
        assert_eq!(unescape_link_dest("a\\<b\\>", true), "a<b>");
    }
}