//! Git status/diff helpers (renderer/lib/git.ts).

use crate::api::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::packages::app_core::src::api::types::GitStatusEntry;

pub const PULL_REQUEST_DISPLAY_SHOWN: &str = "shown";
pub const PULL_REQUEST_DISPLAY_HIDDEN: &str = "hidden";
pub const PULL_REQUEST_DISPLAY_FAILED: &str = "failed";
pub type PullRequestDisplay = String;

#[derive(Clone, Debug, PartialEq)]
pub struct GitStatusSummary {
    pub branch: String,
    pub detached: bool,
    pub short_head: Option<String>,
    pub upstream: Option<String>,
    pub not_pushed: bool,
    pub ahead: f64,
    pub behind: f64,
    pub additions: f64,
    pub deletions: f64,
    pub has_changes: bool,
    pub stats_error: Option<String>,
    pub pull_request: Value,
    pub pull_request_display: PullRequestDisplay,
    pub pull_request_error: Option<String>,
}

pub fn pull_request_display(
    entry: &GitStatusEntry,
) -> PullRequestDisplay {
    if entry.pullRequestStatus == "failed" {
        return PULL_REQUEST_DISPLAY_FAILED.to_string();
    }
    if entry.pullRequestStatus == "none" || entry.pullRequestStatus == "unavailable" {
        return PULL_REQUEST_DISPLAY_HIDDEN.to_string();
    }
    if entry.pullRequest.is_null() {
        PULL_REQUEST_DISPLAY_HIDDEN.to_string()
    } else {
        PULL_REQUEST_DISPLAY_SHOWN.to_string()
    }
}

fn entries_has_changes(entries: &Value) -> bool {
    match entries {
        Value::Object(map) => !map.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::String(text) => !text.is_empty(),
        _ => false,
    }
}

pub fn summarize_git_status(entry: &GitStatusEntry) -> GitStatusSummary {
    let detached = entry.detached;
    let display = pull_request_display(entry);
    let short_head = if entry.head.is_empty() {
        None
    } else {
        Some(entry.head.clone())
    };
    let upstream = if entry.upstream.is_empty() {
        None
    } else {
        Some(entry.upstream.clone())
    };
    let stats_error = if entry.statsError.is_empty() {
        None
    } else {
        Some(entry.statsError.clone())
    };
    let pull_request = if display == PULL_REQUEST_DISPLAY_SHOWN {
        entry.pullRequest.clone()
    } else {
        Value::Null
    };
    let pull_request_error = if display == PULL_REQUEST_DISPLAY_FAILED {
        Some(entry.pullRequestError.clone())
    } else {
        None
    };
    GitStatusSummary {
        branch: entry.branch.clone(),
        detached,
        short_head,
        upstream: upstream.clone(),
        not_pushed: !detached && upstream.is_none(),
        ahead: entry.ahead,
        behind: entry.behind,
        additions: entry.additions,
        deletions: entry.deletions,
        has_changes: entry.additions > 0.0
            || entry.deletions > 0.0
            || entries_has_changes(&entry.entries),
        stats_error,
        pull_request,
        pull_request_display: display,
        pull_request_error,
    }
}

pub fn run_git(root: &str, args: &[&str]) -> Result<String, String> {
    if root.is_empty() || !Path::new(root).is_dir() {
        return Err(tr_fmt_named(initial_locale(), "git 工作区目录不存在: {root}", &[("root", (root).to_string())]));
    }
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(root);
    cmd.env_remove("GIT_DIR");
    cmd.env_remove("GIT_WORK_TREE");
    cmd.env_remove("GIT_INDEX_FILE");
    let (success, stdout, stderr) = run_command_capped(cmd, Duration::from_secs(15), 8 * 1024 * 1024)
        .map_err(|e| tr_fmt_named(initial_locale(), "git {} 失败: {e}", &[("e", (e).to_string()), ("", (args.join(" ")).to_string())]))?;
    if success {
        return Ok(stdout);
    }
    let stderr = stderr.trim().to_string();
    Err(if stderr.is_empty() {
        tr_fmt(initial_locale(), "git {} 失败", &[(args.join(" ")).to_string()])
    } else {
        stderr
    })
}

pub fn git_status_rows(root: &str) -> Result<Vec<ChangeRow>, String> {
    let out = run_git(root, &["status", "--porcelain=v1", "-z"])?;
    let mut rows = Vec::new();
    let mut entries = out.split('\0');
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        let status = entry[..2].trim().to_string();
        let path = entry[3..].trim().to_string();
        if status.contains('R') || status.contains('C') {
            if let Some(orig) = entries.next() {
                let _ = orig;
            }
        }
        if status.is_empty() || path.is_empty() {
            continue;
        }
        rows.push(ChangeRow { status, path });
    }
    Ok(rows)
}

pub fn git_file_diff(root: &str, path: &str) -> Result<String, String> {
    let staged = run_git(root, &["diff", "--cached", "--", path])?;
    if !staged.trim().is_empty() {
        return Ok(staged);
    }
    let unstaged = run_git(root, &["diff", "--", path])?;
    if !unstaged.trim().is_empty() {
        return Ok(unstaged);
    }
    let root_canon = std::fs::canonicalize(root).map_err(|e| tr_fmt_named(initial_locale(), "工作区无法解析: {e}", &[("e", (e).to_string())]))?;
    let candidate = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        root_canon.join(path)
    };
    let full = std::fs::canonicalize(&candidate)
        .map_err(|e| tr_fmt_named(initial_locale(), "无 diff 且无法读取文件: {e}", &[("e", (e).to_string())]))?;
    if !full.starts_with(&root_canon) {
        return Err("文件不在工作区内，已拒绝读取".to_string());
    }
    let file = std::fs::File::open(&full).map_err(|e| tr_fmt_named(initial_locale(), "读取文件失败: {e}", &[("e", (e).to_string())]))?;
    let mut reader = BufReader::new(file);
    let mut lines: Vec<String> = Vec::new();
    for _ in 0..300 {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => lines.push(line.trim_end_matches(['\n', '\r']).to_string()),
            Err(e) => return Err(tr_fmt_named(initial_locale(), "读取文件失败: {e}", &[("e", (e).to_string())])),
        }
    }
    Ok(lines.join("\n"))
}


#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> GitStatusEntry {
        GitStatusEntry {
            branch: "main".to_string(),
            ..Default::default()
        }
    }

    fn found_pr() -> Value {
        json!({ "number": 7, "state": "open", "url": "https://example.test/7" })
    }

    #[core::prelude::v1::test]
    fn reports_not_pushed_and_upstream_ahead_behind() {
        let summary = summarize_git_status(&entry());
        assert_eq!(summary.branch, "main");
        assert!(summary.not_pushed);
        assert_eq!(summary.upstream, None);
        assert!(!summary.detached);

        let with_upstream = GitStatusEntry {
            upstream: "origin/main".to_string(),
            ahead: 2.0,
            behind: 1.0,
            ..entry()
        };
        let summary = summarize_git_status(&with_upstream);
        assert!(!summary.not_pushed);
        assert_eq!(summary.upstream.as_deref(), Some("origin/main"));
        assert_eq!(summary.ahead, 2.0);
        assert_eq!(summary.behind, 1.0);
    }

    #[core::prelude::v1::test]
    fn reports_detached_short_head_without_push_state() {
        let detached = GitStatusEntry {
            detached: true,
            head: "0123456789".to_string(),
            ..entry()
        };
        let summary = summarize_git_status(&detached);
        assert!(summary.detached);
        assert_eq!(summary.short_head.as_deref(), Some("0123456789"));
        assert!(!summary.not_pushed);
        assert_eq!(summarize_git_status(&entry()).short_head, None);
    }

    #[core::prelude::v1::test]
    fn counts_entries_and_line_counts_as_changes() {
        assert!(!summarize_git_status(&entry()).has_changes);
        let added = GitStatusEntry {
            additions: 3.0,
            ..entry()
        };
        assert!(summarize_git_status(&added).has_changes);
        let untracked = GitStatusEntry {
            entries: json!({ "logo.png": "untracked" }),
            ..entry()
        };
        assert!(summarize_git_status(&untracked).has_changes);
    }

    #[core::prelude::v1::test]
    fn preserves_stats_error_output() {
        assert_eq!(summarize_git_status(&entry()).stats_error, None);
        let failed = GitStatusEntry {
            statsError: "fatal: bad object".to_string(),
            ..entry()
        };
        assert_eq!(
            summarize_git_status(&failed).stats_error.as_deref(),
            Some("fatal: bad object")
        );
    }

    #[core::prelude::v1::test]
    fn shows_found_pull_request_and_hides_none_or_unavailable() {
        let pull_request = found_pr();
        let found = GitStatusEntry {
            pullRequest: pull_request.clone(),
            pullRequestStatus: "found".to_string(),
            ..entry()
        };
        let summary = summarize_git_status(&found);
        assert_eq!(summary.pull_request, pull_request);
        assert_eq!(summary.pull_request_display, "shown");
        assert_eq!(summary.pull_request_error, None);

        let no_status = GitStatusEntry {
            pullRequest: pull_request.clone(),
            ..entry()
        };
        assert_eq!(pull_request_display(&no_status), "shown");
        assert_eq!(pull_request_display(&entry()), "hidden");
        let none = GitStatusEntry {
            pullRequestStatus: "none".to_string(),
            ..entry()
        };
        assert_eq!(pull_request_display(&none), "hidden");
        let unavailable = GitStatusEntry {
            pullRequest: pull_request,
            pullRequestStatus: "unavailable".to_string(),
            ..entry()
        };
        let summary = summarize_git_status(&unavailable);
        assert_eq!(summary.pull_request, Value::Null);
        assert_eq!(summary.pull_request_display, "hidden");
    }

    #[core::prelude::v1::test]
    fn reports_failed_pull_request_read_with_raw_output() {
        let failed = GitStatusEntry {
            pullRequest: found_pr(),
            pullRequestStatus: "failed".to_string(),
            pullRequestError: "gh: timeout".to_string(),
            ..entry()
        };
        let summary = summarize_git_status(&failed);
        assert_eq!(summary.pull_request, Value::Null);
        assert_eq!(summary.pull_request_display, "failed");
        assert_eq!(summary.pull_request_error.as_deref(), Some("gh: timeout"));
    }
}
