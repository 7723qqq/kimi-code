//! Port of packages/app-core/src/lib/parseWaitForResult.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq)]
pub struct WaitForResult {
    pub status: String,
    pub waited_ms: f64,
    pub timeout_ms: Option<f64>,
    pub task_id: Option<String>,
    pub finished_status: Option<String>,
    pub finished_description: Option<String>,
    pub output_preview: Option<String>,
    pub extra_count: usize,
    pub running_count: f64,
    pub running_samples: Vec<String>,
    pub warning: Option<String>,
}

const RUNNING_SAMPLES: usize = 3;
const EXTRAS_HINT_LINE: &str = "Use TaskOutput with one of the task_id values above to read the full output.";

fn field(text: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}: ");
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix(&prefix) {
            return Some(rest.to_string());
        }
    }
    None
}

fn parse_number(s: Option<String>) -> Option<f64> {
    let s = s?;
    let t = s.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn count_field(text: &str, name: &str) -> f64 {
    parse_number(field(text, name)).unwrap_or(0.0)
}

fn line_start_offsets(text: &str) -> Vec<usize> {
    let mut offsets = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            offsets.push(i + 1);
        }
    }
    offsets
}

fn line_text<'a>(text: &'a str, offset: usize) -> &'a str {
    let rest = &text[offset..];
    let end = rest.find('\n').unwrap_or(rest.len());
    rest[..end].trim_end_matches('\r')
}

fn first_marker(text: &str) -> Option<usize> {
    line_start_offsets(text)
        .into_iter()
        .find(|off| *off < text.len() && text[*off..].starts_with('['))
}

fn marker_offsets(text: &str, name: &str, from: usize) -> Vec<usize> {
    let marker = format!("[{name}]");
    line_start_offsets(text)
        .into_iter()
        .filter(|off| *off >= from && line_text(text, *off) == marker)
        .collect()
}

fn has_blank_line_before(text: &str, marker_offset: usize) -> bool {
    marker_offset >= 2 && text.as_bytes()[marker_offset - 1] == b'\n' && text.as_bytes()[marker_offset - 2] == b'\n'
}

fn section_body(text: &str, marker_offset: usize, name: &str) -> String {
    let start = (marker_offset + name.len() + 2).min(text.len());
    let rest = &text[start..];
    let next = line_start_offsets(rest)
        .into_iter()
        .find(|off| *off < rest.len() && rest[*off..].starts_with('['));
    let body = match next {
        None => rest,
        Some(end) => &rest[..end],
    };
    body.trim().to_string()
}

fn count_task_id_lines(body: &str) -> usize {
    body.split('\n')
        .filter(|line| line.trim_end_matches('\r').starts_with("task_id: "))
        .count()
}

fn is_valid_extras(body: &str) -> bool {
    body.ends_with(EXTRAS_HINT_LINE)
}

fn is_valid_still_running(body: &str) -> bool {
    let Some(raw) = field(body, "active_background_tasks") else {
        return false;
    };
    let Some(count) = parse_number(Some(raw)) else {
        return false;
    };
    count_task_id_lines(body) as f64 == count
}

fn sample_descriptions(still_running: &str, running_count: f64) -> Vec<String> {
    let limit = if running_count <= 0.0 {
        0
    } else {
        RUNNING_SAMPLES.min(running_count as usize)
    };
    still_running
        .split('\n')
        .filter_map(|line| line.trim_end_matches('\r').strip_prefix("description: "))
        .take(limit)
        .map(str::to_string)
        .collect()
}

fn parse_number_field(text: &str, name: &str) -> Option<f64> {
    let raw = field(text, name)?;
    raw.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn parseWaitForResultText(joined: &str) -> Option<WaitForResult> {
    let mut warning: Option<String> = None;
    let mut text = joined;
    if let Some(pos) = joined.rfind("\n\n[wait_warning]\n") {
        let marker_len = "\n\n[wait_warning]\n".len();
        let tail = &joined[pos + marker_len..];
        let tail = tail.strip_suffix('\n').unwrap_or(tail);
        if !tail.is_empty() && !tail.contains('\n') && !tail.starts_with('[') {
            warning = Some(tail.to_string());
            text = &joined[..pos];
        }
    }

    let first = first_marker(text);
    let header = match first {
        None => text,
        Some(idx) => &text[..idx],
    };
    let status = field(header, "wait_status")?;
    if !matches!(status.as_str(), "completed" | "timed_out" | "interrupted" | "no_tasks") {
        return None;
    }

    let waited_ms = parse_number(field(header, "waited_ms")).unwrap_or(0.0);
    let timeout_ms = parse_number_field(header, "timeout_ms");

    let mut finished: Option<String> = None;
    let mut sections_from = first.unwrap_or(text.len());
    if status == "completed" {
        if let Some(idx) = first {
            if text[idx..].starts_with("[finished]") {
                finished = Some(section_body(text, idx, "finished"));
                sections_from = idx + "[finished]".len();
            }
        }
    }

    let mut extra_count = 0usize;
    let mut extras_offset: i64 = -1;
    for offset in marker_offsets(text, "completed_during_wait", sections_from) {
        if !has_blank_line_before(text, offset) {
            continue;
        }
        let body = section_body(text, offset, "completed_during_wait");
        if !is_valid_extras(&body) {
            continue;
        }
        extra_count = count_task_id_lines(&body);
        extras_offset = offset as i64;
    }

    let mut running_count = 0.0f64;
    let mut running_samples: Vec<String> = Vec::new();
    let mut running_offset: i64 = -1;
    for offset in marker_offsets(text, "still_running", sections_from) {
        if extras_offset >= 0 && (offset as i64) < extras_offset {
            continue;
        }
        if !has_blank_line_before(text, offset) {
            continue;
        }
        let marker_len = "[still_running]".len();
        let rest = &text[(offset + marker_len).min(text.len())..];
        if line_start_offsets(rest)
            .into_iter()
            .any(|off| off < rest.len() && rest[off..].starts_with('['))
        {
            continue;
        }
        let body = rest.trim();
        if !is_valid_still_running(body) {
            continue;
        }
        running_count = count_field(body, "active_background_tasks");
        running_samples = sample_descriptions(body, running_count);
        running_offset = offset as i64;
    }

    let mut output_preview: Option<String> = None;
    if finished.is_some() {
        let marker = "\n\n[output]\n";
        if let Some(rel) = text[sections_from.min(text.len())..].find(marker) {
            let output_marker = sections_from + rel;
            let ends: Vec<i64> = [extras_offset, running_offset]
                .into_iter()
                .filter(|off| *off > output_marker as i64)
                .collect();
            let end = ends.into_iter().min().map(|v| v as usize).unwrap_or(text.len());
            let body_start = output_marker + marker.len();
            let body = &text[body_start.min(end)..end.min(text.len())];
            let trimmed = body.trim_end();
            if !trimmed.is_empty() {
                output_preview = Some(trimmed.to_string());
            }
        }
    }

    let finished_status = finished.as_ref().and_then(|f| field(f, "status"));
    let finished_description = finished.as_ref().and_then(|f| field(f, "description"));
    Some(WaitForResult {
        status,
        waited_ms: if waited_ms.is_finite() { waited_ms } else { 0.0 },
        timeout_ms,
        task_id: field(header, "task_id"),
        finished_status,
        finished_description,
        output_preview,
        extra_count,
        running_count,
        running_samples,
        warning,
    })
}

pub fn parseWaitForResult(output: Option<&[String]>) -> Option<WaitForResult> {
    let output = output?;
    parseWaitForResultText(&output.join("\n"))
}

fn count_occurrences(text: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    text.matches(needle).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_completed_with_finished_and_output() {
        let text = "wait_status: completed\nwaited_ms: 1200\n\n[finished]\nstatus: ok\ndescription: did work\n\n[output]\nhello\nworld\n";
        let r = parseWaitForResultText(text).unwrap();
        assert_eq!(r.status, "completed");
        assert_eq!(r.waited_ms, 1200.0);
        assert_eq!(r.finished_status.as_deref(), Some("ok"));
        assert_eq!(r.finished_description.as_deref(), Some("did work"));
        assert_eq!(r.output_preview.as_deref(), Some("hello\nworld"));
    }

    #[core::prelude::v1::test]
    fn parses_extras_running_and_warning() {
        let text = "wait_status: timed_out\nwaited_ms: 50\ntimeout_ms: 100\n\n[completed_during_wait]\ntask_id: t1\n\nUse TaskOutput with one of the task_id values above to read the full output.\n\n[still_running]\nactive_background_tasks: 2\ntask_id: a\ndescription: one\ntask_id: b\ndescription: two\n\n[wait_warning]\nbe careful\n";
        let r = parseWaitForResultText(text).unwrap();
        assert_eq!(r.extra_count, 1);
        assert_eq!(r.running_count, 2.0);
        assert_eq!(r.running_samples, vec!["one".to_string(), "two".to_string()]);
        assert_eq!(r.warning.as_deref(), Some("be careful"));
        assert_eq!(parseWaitForResultText("wait_status: nope"), None);
    }
}