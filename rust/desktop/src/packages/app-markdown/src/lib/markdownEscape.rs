//! Port of the former `packages/app-markdown/src/lib/markdownEscape.ts` (no longer present in the TS tree).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn escape_link_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => out.push_str("%25"),
            '&' => out.push_str("%26"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            _ => out.push(c),
        }
    }
    out
}

pub fn escape_link_dest(value: &str) -> String {
    let parts: Vec<&str> = value.split('/').collect();
    let mut encoded: Vec<String> = Vec::with_capacity(parts.len());
    for (index, part) in parts.iter().enumerate() {
        if index != 0 {
            encoded.push(encode_wire_component(part));
            continue;
        }
        let drive = if part.len() >= 2
            && part.as_bytes()[0].is_ascii_alphabetic()
            && part.as_bytes()[1] == b':'
        {
            Some((&part[..2], &part[2..]))
        } else {
            None
        };
        match drive {
            Some((prefix, rest)) if !(rest.is_empty() && parts.len() == 1) => {
                encoded.push(format!("{}{}", prefix, encode_wire_component(rest)));
            }
            _ => encoded.push(encode_wire_component(part)),
        }
    }
    let dest = encoded.join("/");
    if let Some(rest) = dest.strip_prefix("//") {
        format!("/%2F{rest}")
    } else {
        dest
    }
}

pub fn unescape_link_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                Some('[') | Some(']') => {
                    out.push(chars.next().unwrap());
                }
                _ => out.push(c),
            }
        } else if c == '%' {
            let h1 = chars.next();
            let h2 = chars.next();
            let hex = |o: Option<char>| o.and_then(|x| x.to_digit(16));
            match (hex(h1), hex(h2)) {
                (Some(a), Some(b)) => {
                    let byte = (a * 16 + b) as u8;
                    match byte {
                        0x0A => out.push('\n'),
                        0x0D => out.push('\r'),
                        0x26 => out.push('&'),
                        0x3C => out.push('<'),
                        0x3E => out.push('>'),
                        0x25 => out.push('%'),
                        _ => {
                            out.push('%');
                            if let Some(x) = h1 {
                                out.push(x);
                            }
                            if let Some(x) = h2 {
                                out.push(x);
                            }
                        }
                    }
                }
                _ => {
                    out.push('%');
                    if let Some(x) = h1 {
                        out.push(x);
                    }
                    if let Some(x) = h2 {
                        out.push(x);
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape_markdown_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '!' | '#') {
            out.push('\\');
        }
        out.push(c);
    }
    if out.starts_with(['-', '+', '>']) {
        out.insert(0, '\\');
    } else {
        let digits: usize = out.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            if let Some(c) = out.chars().nth(digits) {
                if c == '.' || c == ')' {
                    out.insert(digits, '\\');
                }
            }
        }
    }
    out
}
