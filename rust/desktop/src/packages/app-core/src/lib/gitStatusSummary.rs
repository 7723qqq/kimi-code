//! Git status/diff helpers (renderer/lib/git.ts).

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;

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

