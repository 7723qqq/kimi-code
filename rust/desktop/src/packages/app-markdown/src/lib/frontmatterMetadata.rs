//! Port of packages/app-markdown/src/lib/frontmatterMetadata.ts.
//!
//! The TS module delegates YAML parsing to the `yaml` package. This Rust port
//! implements the safe core subset used by frontmatter metadata: a mapping of
//! string keys to scalar values or scalar lists, with a 64 KiB size guard.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontmatterEntry {
    pub key: String,
    pub value: String,
    pub tags: Option<Vec<String>>,
}

pub fn frontmatter_metadata(source: &str) -> Option<Vec<FrontmatterEntry>> {
    if source.len() > 65_536 {
        return None;
    }
    let mut entries: Vec<FrontmatterEntry> = Vec::new();
    let mut current_list: Option<(String, Vec<String>)> = None;

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("- ") {
            let (key, items) = current_list.as_mut()?;
            let _ = key;
            items.push(display_value(parse_scalar(rest.trim())?));
            continue;
        }
        if let Some((key, items)) = current_list.take() {
            entries.push(FrontmatterEntry {
                key,
                value: display_list(&items),
                tags: Some(items),
            });
        }
        let (key_raw, value_raw) = line.split_once(':')?;
        let key = unquote_key(key_raw.trim())?;
        let value_raw = value_raw.trim();
        if value_raw.is_empty() {
            current_list = Some((key, Vec::new()));
            continue;
        }
        if value_raw.starts_with('[') && value_raw.ends_with(']') {
            let inner = value_raw[1..value_raw.len() - 1].trim();
            let mut tags = Vec::new();
            if !inner.is_empty() {
                for part in inner.split(',') {
                    tags.push(display_value(parse_scalar(part.trim())?));
                }
            }
            entries.push(FrontmatterEntry { key, value: display_list(&tags), tags: Some(tags) });
            continue;
        }
        let parsed = parse_scalar(value_raw)?;
        entries.push(FrontmatterEntry { key, value: display_value(parsed), tags: None });
    }
    if let Some((key, items)) = current_list.take() {
        entries.push(FrontmatterEntry { key, value: display_list(&items), tags: Some(items) });
    }
    if entries.is_empty() {
        None
    } else {
        Some(entries)
    }
}

fn unquote_key(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    if (raw.starts_with('"') && raw.ends_with('"')) || (raw.starts_with('\'') && raw.ends_with('\'')) {
        return Some(raw[1..raw.len() - 1].to_string());
    }
    Some(raw.to_string())
}

#[derive(Clone, Debug, PartialEq)]
enum YamlScalar {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
}

fn parse_scalar(raw: &str) -> Option<YamlScalar> {
    let value = raw.trim();
    if value.is_empty() || value == "~" || value == "null" || value == "Null" || value == "NULL" {
        return Some(YamlScalar::Null);
    }
    if value == "true" || value == "True" || value == "TRUE" {
        return Some(YamlScalar::Bool(true));
    }
    if value == "false" || value == "False" || value == "FALSE" {
        return Some(YamlScalar::Bool(false));
    }
    if (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
        || (value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2)
    {
        let inner = &value[1..value.len() - 1];
        let unescaped = if value.starts_with('"') {
            inner.replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\")
        } else {
            inner.replace("''", "'")
        };
        return Some(YamlScalar::Text(unescaped));
    }
    if value.starts_with('[') && value.ends_with(']') {
        return Some(YamlScalar::Text(value.to_string()));
    }
    if value.parse::<f64>().is_ok() {
        return Some(YamlScalar::Number(value.to_string()));
    }
    if value.starts_with('{') || value.starts_with('[') || value.starts_with('&') || value.starts_with('*') {
        return None;
    }
    Some(YamlScalar::Text(value.to_string()))
}

fn display_list(items: &[String]) -> String {
    items.iter().map(|item| format!("- {}", item)).collect::<Vec<_>>().join("\n")
}

fn display_value(scalar: YamlScalar) -> String {
    match scalar {
        YamlScalar::Null => "—".to_string(),
        YamlScalar::Bool(value) => value.to_string(),
        YamlScalar::Number(value) => value,
        YamlScalar::Text(value) => {
            if value.is_empty() {
                "—".to_string()
            } else {
                value
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_scalar_and_list_fields() {
        let entries = frontmatter_metadata("title: Hello\ntags:\n  - rust\n  - 'desktop'\ndraft: false\nwhen: null\n").unwrap();
        assert_eq!(
            entries,
            vec![
                FrontmatterEntry { key: "title".to_string(), value: "Hello".to_string(), tags: None },
                FrontmatterEntry {
                    key: "tags".to_string(),
                    value: "- rust\n- desktop".to_string(),
                    tags: Some(vec!["rust".to_string(), "desktop".to_string()]),
                },
                FrontmatterEntry { key: "draft".to_string(), value: "false".to_string(), tags: None },
                FrontmatterEntry { key: "when".to_string(), value: "—".to_string(), tags: None },
            ]
        );
    }

    #[core::prelude::v1::test]
    fn rejects_oversized_or_non_mapping_sources() {
        assert!(frontmatter_metadata("just text").is_none());
        assert!(frontmatter_metadata("").is_none());
        let huge = format!("title: {}", "x".repeat(70_000));
        assert!(frontmatter_metadata(&huge).is_none());
    }
}