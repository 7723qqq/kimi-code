//! Port of packages/app-core/src/lib/activitySummary.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::json;
use std::collections::HashMap;

use super::super::contracts::{translate, Translator};
use super::format_duration::format_duration_ms;
use super::normalize_tool_name::{normalizeToolName, BROWSER_TOOL_NAME};
use super::tool_text::activityToolSummary;

#[derive(Clone, Debug)]
pub struct ActivitySummaryTool {
    pub name: String,
    pub arg: String,
    pub status: String,
    pub id: Option<String>,
    pub output: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub enum ActivitySummaryItem {
    Thinking,
    Tool(ActivitySummaryTool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryFragment {
    pub text: String,
    pub tone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryClause {
    pub fragments: Vec<SummaryFragment>,
    pub title: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ActivitySummary {
    pub clauses: Vec<SummaryClause>,
    pub plain: String,
    pub has_error: bool,
    pub detail: Option<String>,
}

#[derive(Clone, Debug)]
pub struct LiveSummary {
    pub current: Option<SummaryClause>,
    pub done: Vec<SummaryClause>,
    pub plain: String,
    pub detail: Option<String>,
}

pub trait ActivityClauseProvider {
    fn kind(&self) -> &str;
    fn done(&self, _tools: &[ActivitySummaryTool], _live: bool) -> Option<Vec<SummaryClause>> {
        None
    }
    fn doing(&self, _tool: &ActivitySummaryTool, _finished: &[ActivitySummaryTool]) -> Option<String> {
        None
    }
    fn tail(&self, _tools: &[ActivitySummaryTool], _live: bool) -> Option<SummaryClause> {
        None
    }
    fn detail(&self, _tools: &[ActivitySummaryTool]) -> Option<String> {
        None
    }
}

const OTHER_KIND: &str = "other";
const TYPED_KINDS: &[&str] = &[
    "read", "bash", "grep", "search", "glob", "ls", "web_fetch", "edit", "write", "browser",
];

fn clause_kind(name: &str) -> String {
    if name == BROWSER_TOOL_NAME {
        return "browser".to_string();
    }
    let kind = normalizeToolName(name);
    if kind == "multi_edit" {
        "edit".to_string()
    } else {
        kind
    }
}

struct KindAcc {
    count: i64,
    errors: i64,
    tools: Vec<ActivitySummaryTool>,
}

fn provider_for<'a>(
    providers: &'a [&'a dyn ActivityClauseProvider],
    kind: &str,
) -> Option<&'a dyn ActivityClauseProvider> {
    providers.iter().copied().find(|p| p.kind() == kind)
}

fn aggregate(
    items: &[ActivitySummaryItem],
    providers: &[&dyn ActivityClauseProvider],
) -> (Vec<String>, HashMap<String, KindAcc>) {
    let mut order: Vec<String> = Vec::new();
    let mut by_kind: HashMap<String, KindAcc> = HashMap::new();
    for item in items {
        let ActivitySummaryItem::Tool(tool) = item else {
            continue;
        };
        let tool_kind = clause_kind(&tool.name);
        let kind = if TYPED_KINDS.contains(&tool_kind.as_str()) || provider_for(providers, &tool_kind).is_some() {
            tool_kind
        } else {
            OTHER_KIND.to_string()
        };
        if !by_kind.contains_key(&kind) {
            order.push(kind.clone());
            by_kind.insert(
                kind.clone(),
                KindAcc {
                    count: 0,
                    errors: 0,
                    tools: Vec::new(),
                },
            );
        }
        let acc = by_kind.get_mut(&kind).unwrap();
        acc.count += 1;
        acc.tools.push(tool.clone());
        if tool.status == "error" {
            acc.errors += 1;
        }
    }
    (order, by_kind)
}

fn detail_text(
    providers: &[&dyn ActivityClauseProvider],
    order: &[String],
    by_kind: &HashMap<String, KindAcc>,
) -> Option<String> {
    let mut lines: Vec<String> = Vec::new();
    for kind in order {
        let tools = by_kind.get(kind).map(|a| a.tools.as_slice()).unwrap_or(&[]);
        if let Some(line) = provider_for(providers, kind).and_then(|p| p.detail(tools)) {
            if !line.is_empty() {
                lines.push(line);
            }
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

fn done_clause_text(t: &Translator<'_>, kind: &str, count: i64) -> String {
    if TYPED_KINDS.contains(&kind) {
        return translate(t, &format!("tools.group.typed.{kind}.done"), &[("count", json!(count))]);
    }
    translate(t, "tools.group.countOther", &[("count", json!(count))])
}

fn plain_text(clauses: &[SummaryClause]) -> String {
    clauses
        .iter()
        .map(|c| match &c.title {
            Some(title) => title.clone(),
            None => c.fragments.iter().map(|f| f.text.as_str()).collect::<String>(),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn failed_fragment(t: &Translator<'_>, count: i64, tone: &str) -> SummaryFragment {
    SummaryFragment {
        text: translate(t, "tools.activity.failedClause", &[("count", json!(count))]),
        tone: tone.to_string(),
    }
}

pub fn summarizeActivity(
    t: &Translator<'_>,
    items: &[ActivitySummaryItem],
    duration_ms: Option<u64>,
    providers: &[&dyn ActivityClauseProvider],
) -> ActivitySummary {
    let (order, by_kind) = aggregate(items, providers);
    let mut clauses: Vec<SummaryClause> = Vec::new();
    let mut has_error = false;
    for kind in &order {
        let Some(acc) = by_kind.get(kind) else {
            continue;
        };
        if acc.errors > 0 {
            has_error = true;
        }
        if let Some(provided) = provider_for(providers, kind).and_then(|p| p.done(&acc.tools, false)) {
            clauses.extend(provided);
            continue;
        }
        let mut fragments = vec![SummaryFragment {
            text: done_clause_text(t, kind, acc.count),
            tone: "normal".to_string(),
        }];
        if acc.errors > 0 {
            fragments.push(failed_fragment(t, acc.errors, "normal"));
        }
        clauses.push(SummaryClause {
            fragments,
            title: None,
        });
    }
    for kind in &order {
        let tools = by_kind.get(kind).map(|a| a.tools.as_slice()).unwrap_or(&[]);
        if let Some(tail) = provider_for(providers, kind).and_then(|p| p.tail(tools, false)) {
            clauses.push(tail);
        }
    }
    if let Some(ms) = duration_ms {
        let span = format_duration_ms(ms);
        if !span.is_empty() {
            clauses.push(SummaryClause {
                fragments: vec![SummaryFragment {
                    text: span,
                    tone: "faint".to_string(),
                }],
                title: None,
            });
        }
    }
    ActivitySummary {
        plain: plain_text(&clauses),
        clauses,
        has_error,
        detail: detail_text(providers, &order, &by_kind),
    }
}

fn current_clause(
    t: &Translator<'_>,
    current: &ActivitySummaryItem,
    providers: &[&dyn ActivityClauseProvider],
    finished: &HashMap<String, KindAcc>,
) -> SummaryClause {
    let ActivitySummaryItem::Tool(tool) = current else {
        return SummaryClause {
            fragments: vec![SummaryFragment {
                text: t("thinking.streaming", None),
                tone: "normal".to_string(),
            }],
            title: None,
        };
    };
    let kind = clause_kind(&tool.name);
    let finished_tools = finished.get(&kind).map(|a| a.tools.as_slice()).unwrap_or(&[]);
    if let Some(provided) = provider_for(providers, &kind).and_then(|p| p.doing(tool, finished_tools)) {
        return SummaryClause {
            fragments: vec![SummaryFragment {
                text: provided,
                tone: "normal".to_string(),
            }],
            title: None,
        };
    }
    if kind == "browser" {
        return SummaryClause {
            fragments: vec![SummaryFragment {
                text: t("tools.activity.doing.browser", None),
                tone: "normal".to_string(),
            }],
            title: None,
        };
    }
    if kind == "bash" {
        return SummaryClause {
            fragments: vec![SummaryFragment {
                text: t("tools.activity.doing.bash", None),
                tone: "normal".to_string(),
            }],
            title: None,
        };
    }
    let strip_created_chip = |value: String| -> String {
        if kind != "write" {
            return value;
        }
        let chip = t("tools.chip.created", None);
        if !chip.is_empty() && value.ends_with(&chip) {
            return value[..value.len() - chip.len()].trim_end().to_string();
        }
        value
    };
    let subject = strip_created_chip(activityToolSummary(t, &tool.name, &tool.arg, false));
    if !TYPED_KINDS.contains(&kind.as_str()) {
        return SummaryClause {
            fragments: vec![SummaryFragment {
                text: t("tools.activity.busy", None),
                tone: "normal".to_string(),
            }],
            title: None,
        };
    }
    if subject.is_empty() {
        return SummaryClause {
            fragments: vec![SummaryFragment {
                text: t(&format!("tools.activity.doingBare.{kind}"), None),
                tone: "normal".to_string(),
            }],
            title: None,
        };
    }
    let title_subject = strip_created_chip(activityToolSummary(t, &tool.name, &tool.arg, true));
    let text = translate(
        t,
        &format!("tools.activity.doing.{kind}"),
        &[("subject", json!(subject))],
    );
    let title = if !title_subject.is_empty() && title_subject != subject {
        Some(translate(
            t,
            &format!("tools.activity.doing.{kind}"),
            &[("subject", json!(title_subject))],
        ))
    } else {
        None
    };
    SummaryClause {
        fragments: vec![SummaryFragment {
            text,
            tone: "normal".to_string(),
        }],
        title,
    }
}

pub fn summarizeLive(
    t: &Translator<'_>,
    items: &[ActivitySummaryItem],
    current: Option<&ActivitySummaryItem>,
    providers: &[&dyn ActivityClauseProvider],
) -> LiveSummary {
    let rest: Vec<ActivitySummaryItem> = items
        .iter()
        .filter(|item| {
            if let Some(cur) = current {
                if std::ptr::eq(*item, cur) {
                    return false;
                }
            }
            if let ActivitySummaryItem::Tool(tool) = item {
                if tool.status == "running" {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect();
    let (order, by_kind) = aggregate(&rest, providers);
    let prefix = t("tools.activity.liveDonePrefix", None);
    let mut done: Vec<SummaryClause> = Vec::new();
    for kind in &order {
        let Some(acc) = by_kind.get(kind) else {
            continue;
        };
        if let Some(provided) = provider_for(providers, kind).and_then(|p| p.done(&acc.tools, true)) {
            done.extend(provided);
            continue;
        }
        let mut fragments = vec![SummaryFragment {
            text: format!("{prefix}{}", done_clause_text(t, kind, acc.count)),
            tone: "faint".to_string(),
        }];
        if acc.errors > 0 {
            fragments.push(failed_fragment(t, acc.errors, "faint"));
        }
        done.push(SummaryClause {
            fragments,
            title: None,
        });
    }
    for kind in &order {
        let tools = by_kind.get(kind).map(|a| a.tools.as_slice()).unwrap_or(&[]);
        if let Some(tail) = provider_for(providers, kind).and_then(|p| p.tail(tools, true)) {
            done.push(tail);
        }
    }
    let current_clause = current.map(|cur| current_clause(t, cur, providers, &by_kind));
    let mut all: Vec<SummaryClause> = Vec::new();
    if let Some(c) = &current_clause {
        all.push(c.clone());
    }
    all.extend(done.iter().cloned());
    let (everything_order, everything_by_kind) = aggregate(items, providers);
    LiveSummary {
        current: current_clause,
        plain: plain_text(&all),
        done,
        detail: detail_text(providers, &everything_order, &everything_by_kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::contracts::noop_translator;

    fn tool(name: &str, status: &str) -> ActivitySummaryItem {
        ActivitySummaryItem::Tool(ActivitySummaryTool {
            name: name.to_string(),
            arg: "{}".to_string(),
            status: status.to_string(),
            id: None,
            output: None,
        })
    }

    #[core::prelude::v1::test]
    fn summarizes_done_and_live_activity() {
        let t = &noop_translator;
        let items = vec![
            tool("read", "ok"),
            tool("read", "error"),
            tool("bash", "ok"),
            tool("mystery", "ok"),
            ActivitySummaryItem::Thinking,
        ];
        let summary = summarizeActivity(t, &items, Some(65_000), &[]);
        assert!(summary.has_error);
        assert_eq!(summary.clauses.len(), 4);
        assert_eq!(summary.clauses[0].fragments.len(), 2);
        assert_eq!(summary.plain, "tools.group.typed.read.donetools.activity.failedClause · tools.group.typed.bash.done · tools.group.countOther · 1m5s");

        let current = tool("read", "running");
        let live_items = vec![tool("read", "ok"), current.clone()];
        let live = summarizeLive(t, &live_items, Some(&live_items[1]), &[]);
        assert!(live.current.is_some());
        assert_eq!(live.done.len(), 1);
    }
}