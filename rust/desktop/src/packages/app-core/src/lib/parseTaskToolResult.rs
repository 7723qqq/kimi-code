//! Port of packages/app-core/src/lib/parseTaskToolResult.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::BTreeMap;

pub type TaskFields = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct TaskListResult {
    pub active_only: bool,
    pub count: f64,
    pub tasks: Vec<TaskFields>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskOutputResult {
    pub fields: TaskFields,
    pub truncated: bool,
    pub output: Vec<String>,
}

fn field_key(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = line.split_once(": ")?;
    let mut chars = key.chars();
    let first = chars.next()?;
    if !first.is_ascii_lowercase() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return None;
    }
    Some((key, rest))
}

pub fn parseTaskFields(lines: &[String]) -> TaskFields {
    let mut fields = BTreeMap::new();
    let mut last: Option<String> = None;
    for line in lines {
        if let Some((key, value)) = field_key(line) {
            last = Some(key.to_string());
            fields.insert(key.to_string(), value.to_string());
        } else if let Some(key) = &last {
            let entry = fields.entry(key.clone()).or_default();
            entry.push('\n');
            entry.push_str(line);
        }
    }
    fields
}

fn split_lines(output: Option<&[String]>) -> Vec<String> {
    output
        .unwrap_or(&[])
        .iter()
        .flat_map(|chunk| chunk.split('\n').map(str::to_string))
        .collect()
}

fn parse_list_header(line: &str) -> Option<(bool, f64)> {
    let (active_only, rest) = if let Some(r) = line.strip_prefix("active_background_tasks: ") {
        (true, r)
    } else if let Some(r) = line.strip_prefix("background_tasks: ") {
        (false, r)
    } else {
        return None;
    };
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((active_only, rest.parse::<f64>().ok()?))
}

pub fn parseTaskListResult(output: Option<&[String]>) -> Option<TaskListResult> {
    let lines = split_lines(output);
    let (active_only, count) = parse_list_header(lines.first().map(String::as_str).unwrap_or(""))?;
    let mut tasks = Vec::new();
    let mut block: Vec<String> = Vec::new();
    let flush = |block: &mut Vec<String>, tasks: &mut Vec<TaskFields>| {
        let fields = parseTaskFields(block);
        if fields.contains_key("task_id") {
            tasks.push(fields);
        }
        block.clear();
    };
    for line in lines.iter().skip(1) {
        if line == "---" {
            flush(&mut block, &mut tasks);
        } else {
            block.push(line.clone());
        }
    }
    flush(&mut block, &mut tasks);
    Some(TaskListResult {
        active_only,
        count,
        tasks,
    })
}

pub fn parseTaskOutputResult(output: Option<&[String]>) -> Option<TaskOutputResult> {
    let lines = split_lines(output);
    let marker = lines.iter().position(|l| l == "[output]")? as i64;
    let blank = lines.iter().position(|l| l.is_empty()).map(|i| i as i64).unwrap_or(-1);
    let field_end = if blank >= 0 && blank < marker { blank as usize } else { marker as usize };
    let fields = parseTaskFields(&lines[..field_end.min(lines.len())]);
    if !fields.contains_key("task_id") || !fields.contains_key("status") {
        return None;
    }
    let truncated = lines[..marker as usize]
        .iter()
        .any(|line| line.starts_with("[Truncated."));
    let mut body: Vec<String> = lines[marker as usize + 1..].to_vec();
    while body.last().is_some_and(|l| l.is_empty()) {
        body.pop();
    }
    let preview = if body.len() == 1 && body[0] == "[no output available]" {
        Vec::new()
    } else {
        body
    };
    Some(TaskOutputResult {
        fields,
        truncated,
        output: preview,
    })
}

pub fn parseTaskStopResult(output: Option<&[String]>) -> Option<TaskFields> {
    let fields = parseTaskFields(&split_lines(output));
    if fields.contains_key("task_id") && fields.contains_key("status") {
        Some(fields)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[core::prelude::v1::test]
    fn parses_list_output_and_stop() {
        let out = lines(&["active_background_tasks: 1", "task_id: t1", "status: running", "desc: hello", "---"]);
        let r = parseTaskListResult(Some(&out)).unwrap();
        assert!(r.active_only);
        assert_eq!(r.count, 1.0);
        assert_eq!(r.tasks.len(), 1);
        assert_eq!(r.tasks[0]["task_id"], "t1");
        assert_eq!(r.tasks[0]["desc"], "hello");

        let stopped = parseTaskStopResult(Some(&lines(&["task_id: t1", "status: stopped"]))).unwrap();
        assert_eq!(stopped["status"], "stopped");
        assert!(parseTaskStopResult(Some(&lines(&["task_id: t1"]))).is_none());
    }

    #[core::prelude::v1::test]
    fn parses_output_result() {
        let out = lines(&["task_id: t1", "status: completed", "[Truncated. 10 lines]", "[output]", "a", "b", ""]);
        let r = parseTaskOutputResult(Some(&out)).unwrap();
        assert!(r.truncated);
        assert_eq!(r.output, vec!["a".to_string(), "b".to_string()]);
        let empty = parseTaskOutputResult(Some(&lines(&["task_id: t1", "status: completed", "[output]", "[no output available]"]))).unwrap();
        assert!(empty.output.is_empty());
    }
}