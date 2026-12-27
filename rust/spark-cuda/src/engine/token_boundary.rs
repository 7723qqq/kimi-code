use std::borrow::Cow;
use std::collections::HashSet;

use tokenizers::Tokenizer;

const SPARK_BOUNDARY_REPLACEMENTS: &[(&str, &str)] = &[
    ("<｜start▁of▁sentence｜>", ""),
    ("<｜end▁of▁sentence｜>", ""),
    ("<|System|>", "[System]"),
    ("<|User|>", "[User]"),
    ("<|Bot|>", "[Bot]"),
    ("<|Tool|>", "[Tool]"),
    ("<think>", "[think]"),
    ("</think>", "[/think]"),
    ("<tool_call>", "[tool_call]"),
    ("</tool_call>", "[/tool_call]"),
    ("<tool_response>", "[tool_response]"),
    ("</tool_response>", "[/tool_response]"),
];

pub fn sanitize_boundary_tags(input: &str) -> String {
    let mut out = input.to_string();
    for (needle, replacement) in SPARK_BOUNDARY_REPLACEMENTS {
        if out.contains(needle) {
            out = out.replace(needle, replacement);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptSegment<'a> {
    Control(&'a str),
    Literal(&'a str),
}

pub fn build_added_token_guards(tokenizer: &Tokenizer) -> (Vec<String>, HashSet<i32>) {
    let added = tokenizer.get_added_tokens_decoder();
    let mut ids = HashSet::with_capacity(added.len());
    let mut strs: Vec<String> = Vec::with_capacity(added.len());
    for (id, info) in added {
        ids.insert(id as i32);
        if !info.content.is_empty() {
            strs.push(info.content);
        }
    }
    strs.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    strs.dedup();
    (strs, ids)
}

pub(super) fn find_earliest_guard(text: &str, guards: &[String]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for g in guards {
        if let Some(pos) = text.find(g.as_str()) {
            let len = g.len();
            match best {
                None => best = Some((pos, len)),
                Some((bp, bl)) if pos < bp || (pos == bp && len > bl) => best = Some((pos, len)),
                _ => {}
            }
        }
    }
    best
}

pub(super) fn encode_chunk_no_guards(
    tokenizer: &Tokenizer,
    guard_ids: &HashSet<i32>,
    chunk: &str,
    out: &mut Vec<i32>,
) -> Result<(), String> {
    if chunk.is_empty() {
        return Ok(());
    }
    let enc = tokenizer
        .encode(chunk, false)
        .map_err(|e| format!("tokenize failed: {e}"))?;
    let ids = enc.get_ids();
    if ids.iter().all(|&id| !guard_ids.contains(&(id as i32))) {
        out.extend(ids.iter().map(|&id| id as i32));
        return Ok(());
    }
    let mut chars = chunk.char_indices();
    if let Some((_, first)) = chars.next() {
        let split = first.len_utf8();
        if split < chunk.len() {
            encode_chunk_no_guards(tokenizer, guard_ids, &chunk[..split], out)?;
            encode_chunk_no_guards(tokenizer, guard_ids, &chunk[split..], out)?;
            return Ok(());
        }
    }
    Err(format!("literal segment contains unbreakable added token: {chunk:?}"))
}

pub(super) fn encode_literal_safe(
    tokenizer: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    text: &str,
    out: &mut Vec<i32>,
) -> Result<(), String> {
    let mut rest = text;
    while !rest.is_empty() {
        if let Some((pos, _len)) = find_earliest_guard(rest, guards) {
            if pos > 0 {
                encode_chunk_no_guards(tokenizer, guard_ids, &rest[..pos], out)?;
            }
            let matched = &rest[pos..];
            let split = matched
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
            encode_chunk_no_guards(tokenizer, guard_ids, &matched[..split], out)?;
            rest = &matched[split..];
        } else {
            encode_chunk_no_guards(tokenizer, guard_ids, rest, out)?;
            break;
        }
    }
    Ok(())
}

pub fn encode_segments_with_tokenizer(
    tokenizer: &Tokenizer,
    guards: &[String],
    guard_ids: &HashSet<i32>,
    segments: &[PromptSegment<'_>],
) -> Result<Vec<i32>, String> {
    let mut out = Vec::new();
    for seg in segments {
        match *seg {
            PromptSegment::Control(tag) => {
                if let Some(id) = tokenizer.token_to_id(tag) {
                    out.push(id as i32);
                } else {
                    let enc = tokenizer
                        .encode(tag, false)
                        .map_err(|e| format!("tokenize control failed: {e}"))?;
                    out.extend(enc.get_ids().iter().map(|&id| id as i32));
                }
            }
            PromptSegment::Literal(text) => {
                encode_literal_safe(tokenizer, guards, guard_ids, text, &mut out)?;
            }
        }
    }
    Ok(out)
}


pub(super) fn common_prefix_len(a: &[i32], b: &[i32]) -> usize {
    let mut i = 0usize;
    let lim = a.len().min(b.len());
    while i < lim && a[i] == b[i] {
        i += 1;
    }
    i
}

pub fn truncate_preserving_system(ids: &[i32], max_in: usize, eos_id: i32) -> Cow<'_, [i32]> {
    if max_in == 0 || ids.len() <= max_in {
        return Cow::Borrowed(ids);
    }
    let half = max_in / 2;
    let sys_end = ids
        .iter()
        .take(half)
        .position(|&t| t == eos_id)
        .map(|pos| pos + 1);
    let head_len = sys_end.unwrap_or_else(|| (max_in / 4).max(1)).min(max_in.saturating_sub(1));
    let tail_len = max_in.saturating_sub(head_len);
    let mut out = Vec::with_capacity(max_in);
    out.extend_from_slice(&ids[..head_len]);
    if tail_len > 0 {
        out.extend_from_slice(&ids[ids.len() - tail_len..]);
    }
    Cow::Owned(out)
}
