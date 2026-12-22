//! Port of `packages/app-core/src/client/parseDiff.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn parse_diff_hunk_header(rest: &str) -> Option<(i64, i64)> {
    let mut old_no: Option<i64> = None;
    let mut new_no: Option<i64> = None;
    for tok in rest.split_whitespace() {
        if let Some(num) = tok.strip_prefix('-') {
            old_no = num.split(',').next().and_then(|x| x.parse().ok());
        } else if let Some(num) = tok.strip_prefix('+') {
            new_no = num.split(',').next().and_then(|x| x.parse().ok());
        }
    }
    match (old_no, new_no) {
        (Some(o), Some(n)) => Some((o, n)),
        _ => None,
    }
}

pub fn diff_line_row(
    new_no: Option<i64>,
    old_no: Option<i64>,
    sign: char,
    text: &str,
    th: Theme,
    wrap: bool,
) -> gpui_kit::Div {
    let (num_text, color, bg) = match sign {
        '+' => (
            new_no.map(|n| n.to_string()).unwrap_or_default(),
            th.accent,
            th.accent_soft,
        ),
        '-' => (
            old_no.map(|n| n.to_string()).unwrap_or_default(),
            th.danger,
            th.danger_soft,
        ),
        _ => (
            new_no.map(|n| n.to_string()).unwrap_or_default(),
            th.text,
            th.bg,
        ),
    };
    let text_div = div()
        .flex_1()
        .min_w_0()
        .text_size(px(12.))
        .font_family(code_font_name())
        .text_color(color)
        .child(text.to_string());
    let text_div = if wrap {
        text_div.whitespace_normal()
    } else {
        text_div.whitespace_nowrap()
    };
    div()
        .flex()
        .flex_row()
        .gap_2()
        .px(px(4.))
        .bg(bg)
        .child(
            div()
                .w(px(36.))
                .flex_none()
                .text_size(px(11.))
                .font_family(code_font_name())
                .text_color(th.faint)
                .child(num_text),
        )
        .child(
            div()
                .w(px(14.))
                .flex_none()
                .text_size(px(12.))
                .font_family(code_font_name())
                .text_color(color)
                .child(sign.to_string()),
        )
        .child(text_div)
}

pub fn git_status_code(status: &str) -> String {
    match status {
        "modified" => "M".to_string(),
        "added" => "A".to_string(),
        "deleted" => "D".to_string(),
        "renamed" => "R".to_string(),
        "untracked" => "??".to_string(),
        "conflicted" => "C".to_string(),
        "ignored" => "!".to_string(),
        _ => status.to_string(),
    }
}

pub fn diff_lines(before: &str, after: &str) -> Vec<(u8, String)> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    if a.len().saturating_mul(b.len()) > 1_000_000 || a.len() > 2000 || b.len() > 2000 {
        let mut out: Vec<(u8, String)> = a
            .iter()
            .take(1000)
            .map(|l| (1u8, l.to_string()))
            .collect();
        out.extend(b.iter().take(1000).map(|l| (2u8, l.to_string())));
        out.push((0u8, "… diff 过大，已截断（仅显示前 1000 行/侧）".to_string()));
        return out;
    }
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out: Vec<(u8, String)> = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((0, a[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push((1, a[i].to_string()));
            i += 1;
        } else {
            out.push((2, b[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        out.push((1, a[i].to_string()));
        i += 1;
    }
    while j < m {
        out.push((2, b[j].to_string()));
        j += 1;
    }
    out
}

pub fn whole_file_diff_text(before: &str, after: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in before.lines() {
        out.push(format!("- {line}"));
    }
    for line in after.lines() {
        out.push(format!("+ {line}"));
    }
    out.join("\n")
}

pub fn approval_split_lines(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    let t = s.strip_suffix('\n').unwrap_or(s);
    t.split('\n').map(|l| l.to_string()).collect()
}

pub fn approval_verbatim_diff_rows(old: &[String], new: &[String]) -> Vec<(Option<i64>, Option<i64>, char, String)> {
    let mut out: Vec<(Option<i64>, Option<i64>, char, String)> = Vec::new();
    let old_kept = old.len().min(500);
    for (i, line) in old.iter().take(old_kept).enumerate() {
        out.push((None, Some(i as i64 + 1), '-', line.clone()));
    }
    if old.len() > old_kept {
        out.push((None, None, ' ', format!("… {} more lines …", old.len() - old_kept)));
    }
    let new_kept = new.len().min(500);
    for (i, line) in new.iter().take(new_kept).enumerate() {
        out.push((Some(i as i64 + 1), None, '+', line.clone()));
    }
    if new.len() > new_kept {
        out.push((None, None, ' ', format!("… {} more lines …", new.len() - new_kept)));
    }
    out
}

pub fn approval_diff_rows(before: &str, after: &str, whole_file: bool) -> Vec<(Option<i64>, Option<i64>, char, String)> {
    let sentinel = '\u{0}';
    let append_sentinel = |s: &str| -> String {
        if s.is_empty() || s.ends_with('\n') {
            s.to_string()
        } else {
            format!("{s}{sentinel}")
        }
    };
    let (b_owned, a_owned);
    let (b_ref, a_ref) = if whole_file {
        b_owned = append_sentinel(before);
        a_owned = append_sentinel(after);
        (b_owned.as_str(), a_owned.as_str())
    } else {
        (before, after)
    };
    let old = approval_split_lines(b_ref);
    let new = approval_split_lines(a_ref);
    let strip = |text: &str| -> String {
        if whole_file {
            text.strip_suffix(sentinel).unwrap_or(text).to_string()
        } else {
            text.to_string()
        }
    };
    if !whole_file && old.is_empty() && new.is_empty() {
        return Vec::new();
    }
    let n = old.len();
    let m = new.len();
    if n > 5000 || m > 5000 || (n + 1).saturating_mul(m + 1) > 1_000_000 {
        let mut rows = approval_verbatim_diff_rows(&old, &new);
        for r in &mut rows {
            r.3 = strip(&r.3.clone());
        }
        return rows;
    }
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in 1..=n {
        for j in 1..=m {
            dp[i][j] = if old[i - 1] == new[j - 1] {
                dp[i - 1][j - 1] + 1
            } else {
                dp[i - 1][j].max(dp[i][j - 1])
            };
        }
    }
    let mut ops: Vec<(char, String)> = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && old[i - 1] == new[j - 1] {
            ops.push((' ', old[i - 1].clone()));
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            ops.push(('+', new[j - 1].clone()));
            j -= 1;
        } else {
            ops.push(('-', old[i - 1].clone()));
            i -= 1;
        }
    }
    ops.reverse();
    let mut out: Vec<(Option<i64>, Option<i64>, char, String)> = Vec::new();
    let (mut old_no, mut new_no) = (0i64, 0i64);
    for (sign, text) in ops {
        let text = strip(&text);
        match sign {
            '+' => {
                new_no += 1;
                out.push((Some(new_no), None, sign, text));
            }
            '-' => {
                old_no += 1;
                out.push((None, Some(old_no), sign, text));
            }
            _ => {
                old_no += 1;
                new_no += 1;
                out.push((Some(new_no), Some(old_no), sign, text));
            }
        }
    }
    out
}

use crate::packages::app_core::src::client::types::DiffViewLine;

/// `isFileHeader`: git metadata lines that precede each file's hunks.
pub fn is_file_header(line: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "diff --git", "index ", "--- ", "+++ ", "new file mode", "deleted file mode", "old mode",
        "new mode", "similarity index", "dissimilarity index", "rename from", "rename to",
        "copy from", "copy to", "Binary files",
    ];
    PREFIXES.iter().any(|prefix| line.starts_with(prefix))
}

/// `parseDiff`: turns unified-diff text into typed rows with running line
/// numbers; hunk markers reset both counters and `\ No newline` notes are
/// skipped.
pub fn parse_diff(diff: &str) -> Vec<DiffViewLine> {
    let mut lines: Vec<DiffViewLine> = Vec::new();
    if diff.is_empty() {
        return lines;
    }
    let mut old_no = 0i64;
    let mut new_no = 0i64;
    let mut in_hunk = false;
    for raw in diff.split('\n') {
        if raw.starts_with("diff --git") {
            in_hunk = false;
            continue;
        }
        if !in_hunk && is_file_header(raw) {
            continue;
        }
        if raw.starts_with("@@") {
            if let Some((old_start, _, new_start, _)) = parse_hunk_numbers(raw) {
                old_no = old_start;
                new_no = new_start;
            }
            in_hunk = true;
            lines.push(DiffViewLine { r#type: "hunk".to_string(), text: raw.to_string(), oldNo: 0.0, newNo: 0.0 });
            continue;
        }
        if !in_hunk {
            continue;
        }
        if raw.starts_with('\\') {
            continue;
        }
        let mut chars = raw.chars();
        let Some(marker) = chars.next() else {
            continue;
        };
        let text: String = chars.collect();
        let push = |lines: &mut Vec<DiffViewLine>, kind: &str, text: &str, old_no: i64, new_no: i64| {
            lines.push(DiffViewLine { r#type: kind.to_string(), text: text.to_string(), oldNo: old_no as f64, newNo: new_no as f64 });
        };
        match marker {
            '+' => {
                push(&mut lines, "add", &text, old_no, new_no);
                new_no += 1;
            }
            '-' => {
                push(&mut lines, "del", &text, old_no, new_no);
                old_no += 1;
            }
            ' ' => {
                push(&mut lines, "context", &text, old_no, new_no);
                old_no += 1;
                new_no += 1;
            }
            _ => {}
        }
    }
    lines
}

/// The `@@ -a[,b] +c[,d] @@` numbers (only the starts are needed here).
fn parse_hunk_numbers(raw: &str) -> Option<(i64, i64, i64, i64)> {
    let rest = raw.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix('+')?;
    let (new, tail) = rest.split_once(' ')?;
    if !tail.starts_with("@@") {
        return None;
    }
    let pair = |value: &str| -> Option<(i64, i64)> {
        match value.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((value.parse().ok()?, 1)),
        }
    };
    let (old_start, old_count) = pair(old)?;
    let (new_start, new_count) = pair(new)?;
    Some((old_start, old_count, new_start, new_count))
}

#[cfg(test)]
mod parse_diff_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn recognizes_file_headers() {
        assert!(is_file_header("diff --git a/x b/x"));
        assert!(is_file_header("--- a/x"));
        assert!(is_file_header("Binary files a/x and b/x differ"));
        assert!(!is_file_header("@@ -1 +1 @@"));
        assert!(!is_file_header("+added"));
    }

    #[core::prelude::v1::test]
    fn parses_hunks_with_running_numbers() {
        let diff = "\
diff --git a/x b/x
index 111..222
--- a/x
+++ b/x
@@ -1,2 +1,3 @@ fn main
 context
-removed
+added
+added2
@@ -10 +11 @@
 tail
";
        let rows = parse_diff(diff);
        let kinds: Vec<&str> = rows.iter().map(|row| row.r#type.as_str()).collect();
        assert_eq!(kinds, vec!["hunk", "context", "del", "add", "add", "hunk", "context"]);
        assert_eq!((rows[1].oldNo, rows[1].newNo), (1.0, 1.0));
        assert_eq!((rows[2].oldNo, rows[2].newNo), (2.0, 2.0));
        assert_eq!((rows[3].oldNo, rows[3].newNo), (3.0, 2.0));
        assert_eq!((rows[4].oldNo, rows[4].newNo), (3.0, 3.0));
        assert_eq!((rows[6].oldNo, rows[6].newNo), (10.0, 11.0));
        assert_eq!(rows[3].text, "added");
    }

    #[core::prelude::v1::test]
    fn skips_metadata_and_no_newline_notes() {
        let rows = parse_diff("--- a/x\nnot in hunk\n@@ -1 +1 @@\n a\n\\ No newline at end of file\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].r#type, "context");
        assert!(parse_diff("").is_empty());
        // A malformed hunk header still opens the hunk.
        let rows = parse_diff("@@ bogus @@\n+x\n");
        assert_eq!(rows[0].r#type, "hunk");
        assert_eq!(rows[1].r#type, "add");
    }
}
