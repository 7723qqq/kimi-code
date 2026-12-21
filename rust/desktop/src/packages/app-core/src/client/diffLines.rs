//! Port of packages/app-core/src/client/diffLines.ts.

use serde_json::Value;

pub const MAX_DIFF_CELLS: usize = 1_000_000;
pub const MAX_DIFF_ROWS: usize = 5000;
pub const MAX_TURN_DIFF_CHARS: usize = 1024 * 1024;
pub const MAX_WHOLE_FILE_DIFF_MS: u64 = 200;
const MAX_VERBATIM_SIDE_ROWS: usize = 500;
const NO_TRAILING_NEWLINE: char = '\0';

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffViewLineKind {
    Add,
    Del,
    Context,
    Hunk,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffViewLine {
    pub kind: DiffViewLineKind,
    pub text: String,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
}

impl DiffViewLine {
    pub fn add(text: impl Into<String>, new_no: Option<u32>) -> Self {
        Self { kind: DiffViewLineKind::Add, text: text.into(), old_no: None, new_no }
    }

    pub fn del(text: impl Into<String>, old_no: Option<u32>) -> Self {
        Self { kind: DiffViewLineKind::Del, text: text.into(), old_no, new_no: None }
    }

    pub fn context(text: impl Into<String>, old_no: Option<u32>, new_no: Option<u32>) -> Self {
        Self { kind: DiffViewLineKind::Context, text: text.into(), old_no, new_no }
    }

    pub fn hunk(text: impl Into<String>) -> Self {
        Self { kind: DiffViewLineKind::Hunk, text: text.into(), old_no: None, new_no: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WholeFileDiffUnavailable {
    LineLimit { old_lines: usize, new_lines: usize, max_lines: usize },
    Timeout { old_lines: usize, new_lines: usize, timeout_ms: u64 },
}

pub fn split_lines(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    let trimmed = s.strip_suffix('\n').unwrap_or(s);
    trimmed.split('\n').map(|line| line.to_string()).collect()
}

fn append_no_eol_sentinel(s: &str) -> String {
    if s.is_empty() || s.ends_with('\n') {
        s.to_string()
    } else {
        format!("{}{}", s, NO_TRAILING_NEWLINE)
    }
}

#[derive(Clone, Debug)]
enum Op {
    Context(String),
    Add(String),
    Del(String),
}

const WORK_BUDGET: usize = 2_000_000;

fn myers_diff(old_lines: &[String], new_lines: &[String]) -> Option<Vec<Op>> {
    let n = old_lines.len() as isize;
    let m = new_lines.len() as isize;
    let max = (n + m) as usize;
    let offset = max as isize;
    let mut v = vec![0isize; 2 * max + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut work: usize = 0;
    let mut final_d: isize = -1;
    'outer: for d in 0..=max as isize {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            work += 1;
            if work > WORK_BUDGET {
                return None;
            }
            let mut x = if k == -d
                || (k != d && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize])
            {
                v[(k + 1 + offset) as usize]
            } else {
                v[(k - 1 + offset) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && old_lines[x as usize] == new_lines[y as usize] {
                x += 1;
                y += 1;
            }
            v[(k + offset) as usize] = x;
            if x >= n && y >= m {
                final_d = d;
                break 'outer;
            }
            k += 2;
        }
    }
    if final_d < 0 {
        return None;
    }
    let mut ops: Vec<Op> = Vec::new();
    let mut x = n;
    let mut y = m;
    let mut d = final_d;
    while d > 0 {
        let prev_v = &trace[d as usize];
        let k = x - y;
        let prev_k = if k == -d
            || (k != d
                && prev_v[(k - 1 + offset) as usize] < prev_v[(k + 1 + offset) as usize])
        {
            k + 1
        } else {
            k - 1
        };
        let prev_x = prev_v[(prev_k + offset) as usize];
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            ops.push(Op::Context(old_lines[(x - 1) as usize].clone()));
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            ops.push(Op::Add(new_lines[(y - 1) as usize].clone()));
            y -= 1;
        } else {
            ops.push(Op::Del(old_lines[(x - 1) as usize].clone()));
            x -= 1;
        }
        d -= 1;
    }
    while x > 0 && y > 0 {
        ops.push(Op::Context(old_lines[(x - 1) as usize].clone()));
        x -= 1;
        y -= 1;
    }
    ops.reverse();
    Some(ops)
}

pub fn build_whole_file_diff_lines(
    before: &str,
    after: &str,
    mut on_unavailable: Option<&mut dyn FnMut(WholeFileDiffUnavailable)>,
    max_lines: Option<usize>,
) -> Option<Vec<DiffViewLine>> {
    let max_lines = max_lines.unwrap_or(MAX_DIFF_ROWS);
    let old_lines = split_lines(&append_no_eol_sentinel(before));
    let new_lines = split_lines(&append_no_eol_sentinel(after));
    if old_lines.len() > max_lines || new_lines.len() > max_lines {
        if let Some(cb) = on_unavailable.as_mut() {
            cb(WholeFileDiffUnavailable::LineLimit {
                old_lines: old_lines.len(),
                new_lines: new_lines.len(),
                max_lines,
            });
        }
        return None;
    }
    let Some(ops) = myers_diff(&old_lines, &new_lines) else {
        if let Some(cb) = on_unavailable.as_mut() {
            cb(WholeFileDiffUnavailable::Timeout {
                old_lines: old_lines.len(),
                new_lines: new_lines.len(),
                timeout_ms: MAX_WHOLE_FILE_DIFF_MS,
            });
        }
        return None;
    };
    let strip = |line: &str| {
        line.strip_suffix(NO_TRAILING_NEWLINE).unwrap_or(line).to_string()
    };
    let mut rows = Vec::new();
    let mut old_no = 1u32;
    let mut new_no = 1u32;
    for op in ops {
        match op {
            Op::Add(line) => {
                rows.push(DiffViewLine::add(strip(&line), Some(new_no)));
                new_no += 1;
            }
            Op::Del(line) => {
                rows.push(DiffViewLine::del(strip(&line), Some(old_no)));
                old_no += 1;
            }
            Op::Context(line) => {
                rows.push(DiffViewLine::context(strip(&line), Some(old_no), Some(new_no)));
                old_no += 1;
                new_no += 1;
            }
        }
    }
    Some(rows)
}

pub fn build_diff_lines(before: &str, after: &str) -> Option<Vec<DiffViewLine>> {
    let old_lines = split_lines(before);
    let new_lines = split_lines(after);
    let n = old_lines.len();
    let m = new_lines.len();
    if n == 0 && m == 0 {
        return Some(Vec::new());
    }
    if n > MAX_DIFF_ROWS || m > MAX_DIFF_ROWS {
        return None;
    }
    if (n + 1).saturating_mul(m + 1) > MAX_DIFF_CELLS {
        return None;
    }
    let width = m + 1;
    let mut dp = vec![0u32; (n + 1) * width];
    for i in 1..=n {
        for j in 1..=m {
            dp[i * width + j] = if old_lines[i - 1] == new_lines[j - 1] {
                dp[(i - 1) * width + (j - 1)] + 1
            } else {
                dp[(i - 1) * width + j].max(dp[i * width + (j - 1)])
            };
        }
    }
    let mut ops: Vec<Op> = Vec::new();
    let mut i = n;
    let mut j = m;
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && old_lines[i - 1] == new_lines[j - 1] {
            ops.push(Op::Context(old_lines[i - 1].clone()));
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i * width + (j - 1)] >= dp[(i - 1) * width + j]) {
            ops.push(Op::Add(new_lines[j - 1].clone()));
            j -= 1;
        } else {
            ops.push(Op::Del(old_lines[i - 1].clone()));
            i -= 1;
        }
    }
    ops.reverse();
    let mut result = Vec::new();
    let mut old_no = 1u32;
    let mut new_no = 1u32;
    for op in ops {
        match op {
            Op::Context(text) => {
                result.push(DiffViewLine::context(text, Some(old_no), Some(new_no)));
                old_no += 1;
                new_no += 1;
            }
            Op::Add(text) => {
                result.push(DiffViewLine::add(text, Some(new_no)));
                new_no += 1;
            }
            Op::Del(text) => {
                result.push(DiffViewLine::del(text, Some(old_no)));
                old_no += 1;
            }
        }
    }
    Some(result)
}

pub fn build_verbatim_diff_lines(before: &str, after: &str) -> Vec<DiffViewLine> {
    let mut result = Vec::new();
    let old_lines = split_lines(before);
    let new_lines = split_lines(after);
    let old_kept = old_lines.len().min(MAX_VERBATIM_SIDE_ROWS);
    let new_kept = new_lines.len().min(MAX_VERBATIM_SIDE_ROWS);
    for no in 1..=old_kept {
        result.push(DiffViewLine::del(old_lines[no - 1].clone(), Some(no as u32)));
    }
    if old_lines.len() > old_kept {
        result.push(DiffViewLine::context(
            format!("… {} more lines …", old_lines.len() - old_kept),
            None,
            None,
        ));
    }
    for no in 1..=new_kept {
        result.push(DiffViewLine::add(new_lines[no - 1].clone(), Some(no as u32)));
    }
    if new_lines.len() > new_kept {
        result.push(DiffViewLine::context(
            format!("… {} more lines …", new_lines.len() - new_kept),
            None,
            None,
        ));
    }
    result
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
}

pub fn diff_stats(lines: &[DiffViewLine]) -> DiffStats {
    let mut stats = DiffStats { added: 0, removed: 0 };
    for line in lines {
        match line.kind {
            DiffViewLineKind::Add => stats.added += 1,
            DiffViewLineKind::Del => stats.removed += 1,
            _ => {}
        }
    }
    stats
}

#[allow(dead_code)]
pub fn _unused_value_marker(_: &Value) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn split_lines_matches_js_trailing_newline_handling() {
        assert!(split_lines("").is_empty());
        assert_eq!(split_lines("a\n"), vec!["a"]);
        assert_eq!(split_lines("\n"), vec![""]);
        assert_eq!(split_lines("a\nb"), vec!["a", "b"]);
    }

    #[core::prelude::v1::test]
    fn builds_lcs_diff_with_line_numbers() {
        let lines = build_diff_lines("a\nb\nc", "a\nx\nc").unwrap();
        let kinds: Vec<_> = lines.iter().map(|l| l.kind.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                DiffViewLineKind::Context,
                DiffViewLineKind::Del,
                DiffViewLineKind::Add,
                DiffViewLineKind::Context
            ]
        );
        assert_eq!(lines[0].old_no, Some(1));
        assert_eq!(lines[1].old_no, Some(2));
        assert_eq!(lines[2].new_no, Some(2));
        assert_eq!(lines[3].old_no, Some(3));
        assert_eq!(diff_stats(&lines), super::DiffStats { added: 1, removed: 1 });
        assert_eq!(build_diff_lines("", "").unwrap().len(), 0);
    }

    #[core::prelude::v1::test]
    fn whole_file_diff_keeps_no_eol_sentinel_out_of_text_and_reports_limits() {
        let lines = build_whole_file_diff_lines("a\nb\n", "a\nb\nc\n", None, None).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "a");
        assert_eq!(lines[2].kind, DiffViewLineKind::Add);
        assert_eq!(lines[2].text, "c");
        let no_eol = build_whole_file_diff_lines("a\nb", "a\nb\nc", None, None).unwrap();
        assert_eq!(no_eol.len(), 4);
        assert_eq!(no_eol[1].kind, DiffViewLineKind::Del);
        assert_eq!(no_eol[1].text, "b");
        let mut reported = None;
        let mut cb = |detail| reported = Some(detail);
        assert!(build_whole_file_diff_lines("1\n2\n3", "1", Some(&mut cb), Some(2)).is_none());
        assert_eq!(
            reported,
            Some(WholeFileDiffUnavailable::LineLimit { old_lines: 3, new_lines: 1, max_lines: 2 })
        );
    }

    #[core::prelude::v1::test]
    fn verbatim_diff_caps_each_side_at_500_rows() {
        let before: String = (0..501).map(|i| format!("o{i}\n")).collect();
        let after: String = (0..502).map(|i| format!("n{i}\n")).collect();
        let lines = build_verbatim_diff_lines(&before, &after);
        assert_eq!(lines.iter().filter(|l| l.kind == DiffViewLineKind::Del).count(), 500);
        assert_eq!(lines.iter().filter(|l| l.kind == DiffViewLineKind::Add).count(), 500);
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.kind == DiffViewLineKind::Context)
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>(),
            vec!["… 1 more lines …", "… 2 more lines …"]
        );
    }
}