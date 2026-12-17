// Diff rendering (packages/app-core/src/client/diffLines.ts, parseDiff.ts).

fn parse_diff_hunk_header(rest: &str) -> Option<(i64, i64)> {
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

fn diff_line_row(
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

fn git_status_code(status: &str) -> String {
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

fn diff_lines(before: &str, after: &str) -> Vec<(u8, String)> {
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

fn run_git(root: &str, args: &[&str]) -> Result<String, String> {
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

fn git_status_rows(root: &str) -> Result<Vec<ChangeRow>, String> {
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

fn git_file_diff(root: &str, path: &str) -> Result<String, String> {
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

fn whole_file_diff_text(before: &str, after: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in before.lines() {
        out.push(format!("- {line}"));
    }
    for line in after.lines() {
        out.push(format!("+ {line}"));
    }
    out.join("\n")
}

fn approval_split_lines(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    let t = s.strip_suffix('\n').unwrap_or(s);
    t.split('\n').map(|l| l.to_string()).collect()
}

fn approval_verbatim_diff_rows(old: &[String], new: &[String]) -> Vec<(Option<i64>, Option<i64>, char, String)> {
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

fn approval_diff_rows(before: &str, after: &str, whole_file: bool) -> Vec<(Option<i64>, Option<i64>, char, String)> {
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
fn parse_diff_hunk_header(rest: &str) -> Option<(i64, i64)> {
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

fn diff_line_row(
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

fn git_status_code(status: &str) -> String {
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

fn diff_lines(before: &str, after: &str) -> Vec<(u8, String)> {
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

fn run_git(root: &str, args: &[&str]) -> Result<String, String> {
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

fn git_status_rows(root: &str) -> Result<Vec<ChangeRow>, String> {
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

fn git_file_diff(root: &str, path: &str) -> Result<String, String> {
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

fn whole_file_diff_text(before: &str, after: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in before.lines() {
        out.push(format!("- {line}"));
    }
    for line in after.lines() {
        out.push(format!("+ {line}"));
    }
    out.join("\n")
}

fn approval_split_lines(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    let t = s.strip_suffix('\n').unwrap_or(s);
    t.split('\n').map(|l| l.to_string()).collect()
}

fn approval_verbatim_diff_rows(old: &[String], new: &[String]) -> Vec<(Option<i64>, Option<i64>, char, String)> {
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

fn approval_diff_rows(before: &str, after: &str, whole_file: bool) -> Vec<(Option<i64>, Option<i64>, char, String)> {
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
