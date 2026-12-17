

fn trailing_mention(value: &str) -> Option<(usize, String)> {
    let mut at: Option<(usize, usize)> = None;
    for (idx, ch) in value.char_indices() {
        if ch == '@' || ch == '＠' {
            let before_ok = idx == 0
                || value[..idx].chars().last().map(|c| {
                    c.is_whitespace()
                        || ('\u{FF00}'..='\u{FFEF}').contains(&c)
                        || ('\u{3040}'..='\u{30FF}').contains(&c)
                        || ('\u{31F0}'..='\u{31FF}').contains(&c)
                        || ('\u{3400}'..='\u{4DBF}').contains(&c)
                        || ('\u{4E00}'..='\u{9FFF}').contains(&c)
                        || ('\u{F900}'..='\u{FAFF}').contains(&c)
                        || ('\u{1100}'..='\u{11FF}').contains(&c)
                        || ('\u{3130}'..='\u{318F}').contains(&c)
                        || ('\u{AC00}'..='\u{D7A3}').contains(&c)
                        || ('\u{20000}'..='\u{2A6DF}').contains(&c)
                        || ('\u{2A700}'..='\u{2B81F}').contains(&c)
                }).unwrap_or(false);
            if before_ok {
                at = Some((idx, ch.len_utf8()));
            }
        }
    }
    let (idx, clen) = at?;
    let tail = &value[idx + clen..];
    if tail.chars().any(|c| c.is_whitespace()) || tail.chars().count() > 64 {
        return None;
    }
    Some((idx, tail.to_string()))
}

fn local_file_suggest(root: &str, query: &str) -> Vec<String> {
    let root_path = Path::new(root);
    let q = query.to_lowercase();
    let mut hits: Vec<String> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root_path.to_path_buf(), 0)];
    let mut scanned: usize = 0;
    'scan: while let Some((dir, depth)) = stack.pop() {
        if depth > 5 {
            continue;
        }
        if scanned > 6000 || hits.len() > 4096 {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            scanned += 1;
            if scanned > 6000 {
                break 'scan;
            }
            let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
            if is_symlink {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !matches!(name.as_str(), ".git" | "target" | "node_modules" | "dist" | ".turbo") {
                    stack.push((path, depth + 1));
                }
            } else if q.is_empty()
                || name.to_lowercase().contains(&q)
                || path.to_string_lossy().to_lowercase().contains(&q)
            {
                if let Ok(rel) = path.strip_prefix(root_path) {
                    hits.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    hits.sort_by_key(|h| (h.len(), h.clone()));
    hits.truncate(8);
    hits
}

fn shell_word_at(text: &str, start: usize, word: &str) -> bool {
    if !text[start..].starts_with(word) {
        return false;
    }
    let before_ok = start == 0
        || !text.as_bytes()[start - 1].is_ascii_alphanumeric()
            && text.as_bytes()[start - 1] != b'_';
    let end = start + word.len();
    let after_ok = end >= text.len()
        || !text.as_bytes()[end].is_ascii_alphanumeric() && text.as_bytes()[end] != b'_';
    before_ok && after_ok
}

fn shell_find_word(text: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while from < text.len() {
        match text[from..].find(word) {
            Some(off) => {
                let at = from + off;
                if shell_word_at(text, at, word) {
                    return Some(at);
                }
                from = at + 1;
            }
            None => return None,
        }
    }
    None
}

fn detect_shell_danger(command: &str) -> Option<&'static str> {
    let mut bare = String::with_capacity(command.len());
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\'' => {
                for n in chars.by_ref() {
                    if n == c {
                        break;
                    }
                }
                bare.push(' ');
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    bare.push(n);
                }
            }
            _ => bare.push(c),
        }
    }
    if shell_find_word(&bare, "sudo").is_some() {
        return Some("sudo");
    }
    if bare.contains(":()") && bare.split(":()").nth(1).map(|s| s.trim_start().starts_with('{')).unwrap_or(false) {
        return Some("fork bomb");
    }
    let mut search_from = 0usize;
    while let Some(rel) = bare[search_from..].find("/dev/") {
        let dev = search_from + rel;
        if bare[..dev].trim_end().ends_with('>') {
            let after = &bare[dev + 5..];
            if after.starts_with("sd") || after.starts_with("nvme") || after.starts_with("disk") || after.starts_with("hd") {
                return Some("> /dev/…");
            }
        }
        search_from = dev + 5;
    }
    let cmd_basename = |tok: &str| -> String {
        let tok = tok.trim_matches(|c| c == '"' || c == '\'');
        let base = tok.rsplit(['/', '\\']).next().unwrap_or(tok);
        base.to_lowercase()
    };
    let segments: Vec<&str> = bare.split([';', '|', '&', '\n']).collect();
    for seg in &segments {
        let toks: Vec<&str> = seg.split_whitespace().collect();
        let mut i = 0usize;
        while i < toks.len() {
            let t = toks[i];
            if t.contains('=') && !t.starts_with('-') && !t.starts_with('/') {
                i += 1;
                continue;
            }
            let lower = t.to_lowercase();
            if lower == "sudo" || lower == "env" {
                i += 1;
                continue;
            }
            break;
        }
        if i >= toks.len() {
            continue;
        }
        let cmd = cmd_basename(toks[i]);
        let args = &toks[i + 1..];
        match cmd.as_str() {
            "rm" => {
                for tok in args {
                    if *tok == "--" {
                        break;
                    }
                    let lower = tok.to_lowercase();
                    if lower.starts_with("--") {
                        if lower.starts_with("--recursive") || lower.starts_with("--force") {
                            return Some("rm -rf");
                        }
                        continue;
                    }
                    if let Some(flags) = lower.strip_prefix('-') {
                        if flags.contains('r') || flags.contains('f') {
                            return Some("rm -rf");
                        }
                    }
                }
            }
            "remove-item" => {
                let has_recurse = args.iter().any(|t| t.to_lowercase() == "-recurse");
                let has_force = args.iter().any(|t| t.to_lowercase() == "-force");
                if has_recurse && has_force {
                    return Some("Remove-Item -Recurse -Force");
                }
            }
            "del" | "rd" | "rmdir" => {
                if args.iter().any(|t| {
                    let l = t.to_lowercase();
                    l == "/s" || l == "/q" || l == "-recurse" || l == "-force"
                }) {
                    return Some("del /s /q");
                }
            }
            "format" => return Some("format"),
            "diskpart" => return Some("diskpart"),
            "vssadmin" => {
                if args.iter().any(|t| t.to_lowercase().starts_with("delete")) {
                    return Some("vssadmin delete");
                }
            }
            "mkfs" => return Some("mkfs"),
            _ => {
                if cmd.starts_with("mkfs.") {
                    return Some("mkfs");
                }
            }
        }
        if cmd == "dd" && args.iter().any(|t| t.starts_with("of=")) {
            return Some("dd of=…");
        }
        if cmd == "chmod" {
            for tok in args {
                if tok.starts_with('-') {
                    continue;
                }
                let octal_writable = (tok.len() == 3 || tok.len() == 4)
                    && tok.chars().all(|c| ('0'..='7').contains(&c))
                    && tok.parse::<u32>().map(|v| v & 0o022 != 0).unwrap_or(false);
                let symbolic_writable = tok.split(',').any(|clause| {
                    (clause.contains('+') || clause.contains('='))
                        && clause.chars().rev().take_while(|c| c.is_alphabetic()).any(|c| c == 'w')
                });
                if octal_writable || symbolic_writable {
                    return Some("chmod ... (world/group-writable)");
                }
                break;
            }
        }
        if cmd == "git" {
            let mut j = 0usize;
            while j < args.len() {
                let t = args[j];
                if t == "-C" || t == "-c" || t == "--git-dir" || t == "--work-tree" || t == "--namespace" {
                    j += 2;
                    continue;
                }
                if t.starts_with("-") {
                    j += 1;
                    continue;
                }
                break;
            }
            if args.get(j) == Some(&"push") {
                let rest = &args[j + 1..];
                if rest.iter().any(|t| {
                    *t == "--force"
                        || t.starts_with("--force-with-lease")
                        || *t == "-f"
                        || (t.starts_with('+') && t.contains(':'))
                }) {
                    return Some("git push --force");
                }
            }
        }
        if cmd == "shutdown" || cmd == "reboot" || cmd == "poweroff" || cmd == "halt" {
            return Some("shutdown / reboot");
        }
    }
    let pipe_segments: Vec<&str> = bare.split('|').collect();
    for w in pipe_segments.windows(2) {
        let left_first = w[0].split_whitespace().next().unwrap_or("");
        let left_cmd = cmd_basename(left_first);
        if left_cmd == "curl" || left_cmd == "wget" {
            let right_toks: Vec<&str> = w[1].split_whitespace().collect();
            let mut k = 0usize;
            while k < right_toks.len() {
                let l = right_toks[k].to_lowercase();
                if l == "sudo" || l == "env" || right_toks[k].contains('=') {
                    k += 1;
                    continue;
                }
                break;
            }
            if let Some(first) = right_toks.get(k) {
                let rc = cmd_basename(first);
                if ["bash", "sh", "zsh", "fish", "powershell", "pwsh", "python", "python3", "perl", "node"].contains(&rc.as_str()) {
                    return Some("curl | sh");
                }
            }
        }
    }
    None
}
fn trailing_mention(value: &str) -> Option<(usize, String)> {
    let mut at: Option<(usize, usize)> = None;
    for (idx, ch) in value.char_indices() {
        if ch == '@' || ch == '＠' {
            let before_ok = idx == 0
                || value[..idx].chars().last().map(|c| {
                    c.is_whitespace()
                        || ('\u{FF00}'..='\u{FFEF}').contains(&c)
                        || ('\u{3040}'..='\u{30FF}').contains(&c)
                        || ('\u{31F0}'..='\u{31FF}').contains(&c)
                        || ('\u{3400}'..='\u{4DBF}').contains(&c)
                        || ('\u{4E00}'..='\u{9FFF}').contains(&c)
                        || ('\u{F900}'..='\u{FAFF}').contains(&c)
                        || ('\u{1100}'..='\u{11FF}').contains(&c)
                        || ('\u{3130}'..='\u{318F}').contains(&c)
                        || ('\u{AC00}'..='\u{D7A3}').contains(&c)
                        || ('\u{20000}'..='\u{2A6DF}').contains(&c)
                        || ('\u{2A700}'..='\u{2B81F}').contains(&c)
                }).unwrap_or(false);
            if before_ok {
                at = Some((idx, ch.len_utf8()));
            }
        }
    }
    let (idx, clen) = at?;
    let tail = &value[idx + clen..];
    if tail.chars().any(|c| c.is_whitespace()) || tail.chars().count() > 64 {
        return None;
    }
    Some((idx, tail.to_string()))
}

fn local_file_suggest(root: &str, query: &str) -> Vec<String> {
    let root_path = Path::new(root);
    let q = query.to_lowercase();
    let mut hits: Vec<String> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root_path.to_path_buf(), 0)];
    let mut scanned: usize = 0;
    'scan: while let Some((dir, depth)) = stack.pop() {
        if depth > 5 {
            continue;
        }
        if scanned > 6000 || hits.len() > 4096 {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            scanned += 1;
            if scanned > 6000 {
                break 'scan;
            }
            let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
            if is_symlink {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !matches!(name.as_str(), ".git" | "target" | "node_modules" | "dist" | ".turbo") {
                    stack.push((path, depth + 1));
                }
            } else if q.is_empty()
                || name.to_lowercase().contains(&q)
                || path.to_string_lossy().to_lowercase().contains(&q)
            {
                if let Ok(rel) = path.strip_prefix(root_path) {
                    hits.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    hits.sort_by_key(|h| (h.len(), h.clone()));
    hits.truncate(8);
    hits
}

fn shell_word_at(text: &str, start: usize, word: &str) -> bool {
    if !text[start..].starts_with(word) {
        return false;
    }
    let before_ok = start == 0
        || !text.as_bytes()[start - 1].is_ascii_alphanumeric()
            && text.as_bytes()[start - 1] != b'_';
    let end = start + word.len();
    let after_ok = end >= text.len()
        || !text.as_bytes()[end].is_ascii_alphanumeric() && text.as_bytes()[end] != b'_';
    before_ok && after_ok
}

fn shell_find_word(text: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while from < text.len() {
        match text[from..].find(word) {
            Some(off) => {
                let at = from + off;
                if shell_word_at(text, at, word) {
                    return Some(at);
                }
                from = at + 1;
            }
            None => return None,
        }
    }
    None
}

fn detect_shell_danger(command: &str) -> Option<&'static str> {
    let mut bare = String::with_capacity(command.len());
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\'' => {
                for n in chars.by_ref() {
                    if n == c {
                        break;
                    }
                }
                bare.push(' ');
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    bare.push(n);
                }
            }
            _ => bare.push(c),
        }
    }
    if shell_find_word(&bare, "sudo").is_some() {
        return Some("sudo");
    }
    if bare.contains(":()") && bare.split(":()").nth(1).map(|s| s.trim_start().starts_with('{')).unwrap_or(false) {
        return Some("fork bomb");
    }
    let mut search_from = 0usize;
    while let Some(rel) = bare[search_from..].find("/dev/") {
        let dev = search_from + rel;
        if bare[..dev].trim_end().ends_with('>') {
            let after = &bare[dev + 5..];
            if after.starts_with("sd") || after.starts_with("nvme") || after.starts_with("disk") || after.starts_with("hd") {
                return Some("> /dev/…");
            }
        }
        search_from = dev + 5;
    }
    let cmd_basename = |tok: &str| -> String {
        let tok = tok.trim_matches(|c| c == '"' || c == '\'');
        let base = tok.rsplit(['/', '\\']).next().unwrap_or(tok);
        base.to_lowercase()
    };
    let segments: Vec<&str> = bare.split([';', '|', '&', '\n']).collect();
    for seg in &segments {
        let toks: Vec<&str> = seg.split_whitespace().collect();
        let mut i = 0usize;
        while i < toks.len() {
            let t = toks[i];
            if t.contains('=') && !t.starts_with('-') && !t.starts_with('/') {
                i += 1;
                continue;
            }
            let lower = t.to_lowercase();
            if lower == "sudo" || lower == "env" {
                i += 1;
                continue;
            }
            break;
        }
        if i >= toks.len() {
            continue;
        }
        let cmd = cmd_basename(toks[i]);
        let args = &toks[i + 1..];
        match cmd.as_str() {
            "rm" => {
                for tok in args {
                    if *tok == "--" {
                        break;
                    }
                    let lower = tok.to_lowercase();
                    if lower.starts_with("--") {
                        if lower.starts_with("--recursive") || lower.starts_with("--force") {
                            return Some("rm -rf");
                        }
                        continue;
                    }
                    if let Some(flags) = lower.strip_prefix('-') {
                        if flags.contains('r') || flags.contains('f') {
                            return Some("rm -rf");
                        }
                    }
                }
            }
            "remove-item" => {
                let has_recurse = args.iter().any(|t| t.to_lowercase() == "-recurse");
                let has_force = args.iter().any(|t| t.to_lowercase() == "-force");
                if has_recurse && has_force {
                    return Some("Remove-Item -Recurse -Force");
                }
            }
            "del" | "rd" | "rmdir" => {
                if args.iter().any(|t| {
                    let l = t.to_lowercase();
                    l == "/s" || l == "/q" || l == "-recurse" || l == "-force"
                }) {
                    return Some("del /s /q");
                }
            }
            "format" => return Some("format"),
            "diskpart" => return Some("diskpart"),
            "vssadmin" => {
                if args.iter().any(|t| t.to_lowercase().starts_with("delete")) {
                    return Some("vssadmin delete");
                }
            }
            "mkfs" => return Some("mkfs"),
            _ => {
                if cmd.starts_with("mkfs.") {
                    return Some("mkfs");
                }
            }
        }
        if cmd == "dd" && args.iter().any(|t| t.starts_with("of=")) {
            return Some("dd of=…");
        }
        if cmd == "chmod" {
            for tok in args {
                if tok.starts_with('-') {
                    continue;
                }
                let octal_writable = (tok.len() == 3 || tok.len() == 4)
                    && tok.chars().all(|c| ('0'..='7').contains(&c))
                    && tok.parse::<u32>().map(|v| v & 0o022 != 0).unwrap_or(false);
                let symbolic_writable = tok.split(',').any(|clause| {
                    (clause.contains('+') || clause.contains('='))
                        && clause.chars().rev().take_while(|c| c.is_alphabetic()).any(|c| c == 'w')
                });
                if octal_writable || symbolic_writable {
                    return Some("chmod ... (world/group-writable)");
                }
                break;
            }
        }
        if cmd == "git" {
            let mut j = 0usize;
            while j < args.len() {
                let t = args[j];
                if t == "-C" || t == "-c" || t == "--git-dir" || t == "--work-tree" || t == "--namespace" {
                    j += 2;
                    continue;
                }
                if t.starts_with("-") {
                    j += 1;
                    continue;
                }
                break;
            }
            if args.get(j) == Some(&"push") {
                let rest = &args[j + 1..];
                if rest.iter().any(|t| {
                    *t == "--force"
                        || t.starts_with("--force-with-lease")
                        || *t == "-f"
                        || (t.starts_with('+') && t.contains(':'))
                }) {
                    return Some("git push --force");
                }
            }
        }
        if cmd == "shutdown" || cmd == "reboot" || cmd == "poweroff" || cmd == "halt" {
            return Some("shutdown / reboot");
        }
    }
    let pipe_segments: Vec<&str> = bare.split('|').collect();
    for w in pipe_segments.windows(2) {
        let left_first = w[0].split_whitespace().next().unwrap_or("");
        let left_cmd = cmd_basename(left_first);
        if left_cmd == "curl" || left_cmd == "wget" {
            let right_toks: Vec<&str> = w[1].split_whitespace().collect();
            let mut k = 0usize;
            while k < right_toks.len() {
                let l = right_toks[k].to_lowercase();
                if l == "sudo" || l == "env" || right_toks[k].contains('=') {
                    k += 1;
                    continue;
                }
                break;
            }
            if let Some(first) = right_toks.get(k) {
                let rc = cmd_basename(first);
                if ["bash", "sh", "zsh", "fish", "powershell", "pwsh", "python", "python3", "perl", "node"].contains(&rc.as_str()) {
                    return Some("curl | sh");
                }
            }
        }
    }
    None
}
