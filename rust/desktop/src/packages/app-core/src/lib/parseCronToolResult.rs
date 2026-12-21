//! Port of packages/app-core/src/lib/parseCronToolResult.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::BTreeMap;

pub type CronJobFields = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct CronListResult {
    pub count: f64,
    pub jobs: Vec<CronJobFields>,
}

const LIST_REQUIRED: [&str; 4] = ["id", "cron", "prompt", "recurring"];

fn field_key(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = line.split_once(": ")?;
    let mut chars = key.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some((key, rest))
}

fn split_lines(output: Option<&[String]>) -> Vec<String> {
    output
        .unwrap_or(&[])
        .iter()
        .flat_map(|chunk| chunk.split('\n').map(str::to_string))
        .collect()
}

fn parse_cron_fields(lines: &[String]) -> CronJobFields {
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

pub fn parseCronCreateResult(output: Option<&[String]>) -> Option<CronJobFields> {
    let fields = parse_cron_fields(&split_lines(output));
    if fields.keys().any(|k| k == "id") && fields.keys().any(|k| k == "cron") {
        Some(fields)
    } else {
        None
    }
}

pub fn parseCronDeleteResult(output: Option<&[String]>) -> Option<CronJobFields> {
    let joined = split_lines(output).join("\n");
    let trimmed = joined.trim();
    let rest = trimmed.strip_prefix("Deleted cron job ")?;
    let id = rest.strip_suffix('.')?;
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return None;
    }
    let mut fields = CronJobFields::new();
    fields.insert("id".to_string(), id.to_string());
    Some(fields)
}

pub fn parseCronListResult(output: Option<&[String]>) -> Option<CronListResult> {
    let lines = split_lines(output);
    let header = lines.first()?.strip_prefix("cron_jobs: ")?;
    if header.is_empty() || !header.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let count = header.parse::<f64>().ok()?;
    let mut jobs = Vec::new();
    let mut block: Vec<String> = Vec::new();
    let flush = |block: &mut Vec<String>, jobs: &mut Vec<CronJobFields>| {
        let fields = parse_cron_fields(block);
        block.clear();
        if LIST_REQUIRED.iter().all(|key| fields.contains_key(*key)) {
            jobs.push(fields);
        }
    };
    for line in lines.iter().skip(1) {
        if line == "---" {
            flush(&mut block, &mut jobs);
        } else {
            block.push(line.clone());
        }
    }
    flush(&mut block, &mut jobs);
    if jobs.len() as f64 == count {
        Some(CronListResult { count, jobs })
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
    fn parses_cron_results() {
        let create = parseCronCreateResult(Some(&lines(&["id: j1", "cron: * * * * *", "prompt: hi", "recurring: true"]))).unwrap();
        assert_eq!(create["id"], "j1");
        let del = parseCronDeleteResult(Some(&lines(&["Deleted cron job j1."]))).unwrap();
        assert_eq!(del["id"], "j1");
        let list = parseCronListResult(Some(&lines(&[
            "cron_jobs: 1", "id: j1", "cron: * * * * *", "prompt: hi", "recurring: true", "---",
        ]))).unwrap();
        assert_eq!(list.count, 1.0);
        assert_eq!(list.jobs.len(), 1);
    }
}