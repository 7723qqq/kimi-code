// Turn -> transcript line projection (packages/app-core/src/client/conversationToTurns.ts).

fn strip_attachment_link_labels(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close) = text[i..].find("](") {
                let label_start = i + 1;
                let label_end = i + close;
                if let Some(paren) = text[label_end..].find(')') {
                    out.push_str(&text[label_start..label_end]);
                    i = label_end + paren + 1;
                    continue;
                }
            }
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn toc_title_for_line(line: &TurnLine) -> String {
    if line.origin_kind == "skill" {
        let raw = line
            .origin_text
            .strip_prefix("技能：")
            .or_else(|| line.origin_text.strip_prefix("Skill: "))
            .unwrap_or(line.origin_text.trim())
            .trim();
        if !raw.is_empty() {
            return format!("/{raw}");
        }
    }
    if line.origin_kind == "plugin" {
        let raw = line
            .origin_text
            .strip_prefix("▶ ")
            .unwrap_or(line.origin_text.trim())
            .trim();
        if !raw.is_empty() {
            return raw.to_string();
        }
    }
    let collapsed = strip_attachment_link_labels(&line.text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() {
        "user".to_string()
    } else {
        collapsed
    }
}

fn turn_file_display_path(path: &str, cwd: &str) -> String {
    if !cwd.is_empty() {
        let prefix = format!("{}/", cwd.trim_end_matches(['/', '\\']));
        if let Some(rel) = path.strip_prefix(&prefix) {
            if !rel.is_empty() {
                return rel.replace('\\', "/");
            }
        }
    }
    path.replace('\\', "/")
}

fn structured_rows(value: &Value) -> String {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| {
                let rendered = match v {
                    Value::String(s) => truncate(s, 120),
                    Value::Array(arr) => tr_fmt(initial_locale(), "[{} 项]", &[(arr.len()).to_string()]),
                    Value::Object(inner) => tr_fmt(initial_locale(), "{{{} 项}}", &[(inner.len()).to_string()]),
                    Value::Null => "—".to_string(),
                    other => other.to_string(),
                };
                format!("{k}: {rendered}")
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::String(s) => truncate(s, 2000),
        Value::Array(arr) => tr_fmt(initial_locale(), "[{} 项]", &[(arr.len()).to_string()]),
        Value::Null => String::new(),
        other => truncate(&other.to_string(), 200),
    }
}

fn pick_str(obj: &Value, fields: &[&str]) -> String {
    for f in fields {
        if let Some(s) = obj.get(*f).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

fn tool_summary_for(name: &str, item: &Value, input_obj: &Value) -> String {
    let key: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    let from_input = |fields: &[&str]| -> String {
        let s = pick_str(input_obj, fields);
        if !s.is_empty() {
            return s;
        }
        pick_str(item.get("display").unwrap_or(&Value::Null), fields)
    };
    let raw = match key.as_str() {
        "bash" => from_input(&["command", "cmd", "script"]),
        "read" | "edit" | "write" => from_input(&["path", "file_path", "filePath", "filename"]),
        "ls" => from_input(&["path", "dir", "directory", "cwd"]),
        "grep" | "search" => from_input(&["pattern", "query", "regex"]),
        "glob" => from_input(&["pattern", "glob", "query"]),
        "webfetch" => from_input(&["url", "uri"]),
        _ => {
            let s = from_input(&["command", "path", "pattern", "query", "url", "title"]);
            if !s.is_empty() {
                s
            } else {
                item.get("input_text")
                    .and_then(Value::as_str)
                    .map(|t| t.lines().next().unwrap_or("").to_string())
                    .unwrap_or_default()
            }
        }
    };
    let trimmed = raw.trim();
    if trimmed.chars().count() > 80 {
        format!("{}…", trimmed.chars().take(79).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

fn turns_fingerprint(turns: &[Value]) -> u64 {
    fn mix(h: u64, v: u64) -> u64 {
        let h = h ^ v;
        let h = h.wrapping_mul(0x100_0000_01b3);
        h ^ (h >> 29)
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (turns.len() as u64).wrapping_mul(0x100_0000_01b3);
    for turn in turns {
        if let Some(tid) = turn.get("turn_id").and_then(Value::as_str) {
            for b in tid.bytes() {
                h = mix(h, b as u64);
            }
        }
        if let Some(items) = turn.get("items").and_then(Value::as_array) {
            h = mix(h, items.len() as u64);
            for item in items {
                if let Some(id) = item.get("item_id").and_then(Value::as_str) {
                    h = mix(h, id.len() as u64);
                }
                for key in ["text", "delta", "content"] {
                    if let Some(s) = item.get(key).and_then(Value::as_str) {
                        h = mix(h, s.len() as u64);
                        for b in s.bytes().take(48) {
                            h = mix(h, b as u64);
                        }
                        for b in s.bytes().skip(s.len().saturating_sub(48)) {
                            h = mix(h, b as u64);
                        }
                    }
                }
            }
        }
    }
    h
}

fn format_turn_lines(turns: &[Value]) -> Vec<TurnLine> {
    let mut lines: Vec<TurnLine> = Vec::new();
    for (turn_ix, turn) in turns.iter().enumerate() {
        let turn_number = turn
            .get("ordinal")
            .and_then(Value::as_i64)
            .unwrap_or(turn_ix as i64 + 1);
        let turn_start = lines.len();
        if let Some(items) = turn.get("items").and_then(Value::as_array) {
            for item in items {
                let kind_name = item.get("type").and_then(Value::as_str).unwrap_or("");
                let text = item
                    .get("text")
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let item_status = item
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let base = |kind: u8, body: String, err: bool| TurnLine {
                    kind,
                    text: body,
                    err,
                    id: item
                        .get("item_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    created_at: item
                        .get("created_at")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    item_status: item_status.clone(),
                    tool_name: String::new(),
                    tool_summary: String::new(),
                    tool_chip: String::new(),
                    tool_status: String::new(),
                    tool_input_text: String::new(),
                tool_input_json: String::new(),
                    tool_output: String::new(),
                    reasoning_ms: None,
                    system_kind: String::new(),
                    system_text: String::new(),
                    origin_kind: String::new(),
                    media_ids: Vec::new(),
    file_attachments: Vec::new(),
    turn_number: 0,
    is_compaction_error: false,
    trigger: String::new(),
                    turn_id: String::new(),
                    origin_text: String::new(),
                    steer_phase: None,
                };
                match kind_name {
                    "user_message" => {
                        let origin = item.get("origin").cloned().unwrap_or(Value::Null);
                        let okind = origin
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let mut line = base(0, text.clone(), false);
                        line.origin_kind = okind.clone();
                        line.origin_text = match okind.as_str() {
                            "goal" => text.clone(),
                            "cron" => {
                                // CronNotice.vue:19,44 + conversationToTurns.ts:313:
                                // the projector maps only job_id/schedule/recurring/
                                // coalesced_count/stale; missedCount is never set on
                                // this path, so the missed title never fires and
                                // stale alone only appends the final-delivery detail.
                                let stale =
                                    origin.get("stale").and_then(Value::as_bool) == Some(true);
                                let mut parts: Vec<String> = vec![
                                    tr_fmt_named(initial_locale(), "定时任务已触发", &[]),
                                ];
                                let recurring =
                                    origin.get("recurring").and_then(Value::as_bool);
                                let sched =
                                    origin.get("schedule").and_then(Value::as_str).unwrap_or("");
                                if !sched.trim().is_empty() {
                                    match recurring {
                                        Some(true) => parts.push(
                                            humanize_cron_schedule(sched, true)
                                                .unwrap_or_else(|| sched.to_string()),
                                        ),
                                        Some(false) => {}
                                        None => parts.push(
                                            humanize_cron_schedule(sched, true)
                                                .unwrap_or_else(|| sched.to_string()),
                                        ),
                                    }
                                }
                                if recurring == Some(false) {
                                    parts.push(tr_fmt_named(initial_locale(), "单次", &[]));
                                }
                                let coalesced = origin
                                    .get("coalesced_count")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0);
                                if coalesced > 1 {
                                    parts.push(tr_fmt_named(initial_locale(), "已合并 {coalesced} 次触发", &[("coalesced", (coalesced).to_string())]));
                                }
                                if stale {
                                    parts.push(tr_fmt_named(initial_locale(), "最后一次投递", &[]));
                                }
                                parts.join(" · ")
                            }
                            _ => String::new(),
                        };
                        line.media_ids = item
                            .get("attachments")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|att| {
                                        let origin = att.get("origin")?;
                                        let media_type = att
                                            .get("media_type")
                                            .and_then(Value::as_str)
                                            .or_else(|| origin.get("media_type").and_then(Value::as_str))
                                            .unwrap_or("");
                                        let is_video = media_type.starts_with("video/");
                                        if !is_video && !media_type.starts_with("image/") {
                                            return None;
                                        }
                                        let fid = origin.get("file_id")?.as_str()?;
                                        let encoded =
                                            if origin.get("kind").and_then(Value::as_str) == Some("session_media") {
                                                format!("s:{fid}")
                                            } else if origin.get("kind").and_then(Value::as_str) == Some("file") {
                                                fid.to_string()
                                            } else {
                                                return None;
                                            };
                                        if is_video {
                                            Some(format!("v:{encoded}"))
                                        } else {
                                            Some(encoded)
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        line.file_attachments = item
                            .get("attachments")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|att| {
                                        let origin = att.get("origin")?;
                                        let media_type = att
                                            .get("media_type")
                                            .and_then(Value::as_str)
                                            .or_else(|| origin.get("media_type").and_then(Value::as_str))
                                            .unwrap_or("");
                                        if media_type.starts_with("image/")
                                            || media_type.starts_with("video/")
                                        {
                                            return None;
                                        }
                                        let fname = origin
                                            .get("name")
                                            .and_then(Value::as_str)
                                            .or_else(|| att.get("name").and_then(Value::as_str))
                                            .unwrap_or("附件")
                                            .to_string();
                                        let fpath = origin
                                            .get("path")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        if fpath.is_empty() {
                                            return None;
                                        }
                                        Some((fname, fpath))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if let Some(sa) = item
                            .get("skillActivation")
                            .or_else(|| item.get("skill_activation"))
                        {
                            let sname = sa
                                .get("name")
                                .or_else(|| sa.get("skill"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            if !sname.is_empty() {
                                line.origin_kind = "skill".to_string();
                                line.origin_text = tr_fmt_named(initial_locale(), "技能：{sname}", &[("sname", (sname).to_string())]);
                            }
                        }
                        if let Some(pc) = item
                            .get("pluginCommand")
                            .or_else(|| item.get("plugin_command"))
                        {
                            let pid = pc
                                .get("pluginId")
                                .or_else(|| pc.get("plugin_id"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let cname = pc
                                .get("commandName")
                                .or_else(|| pc.get("command_name"))
                                .or_else(|| pc.get("name"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            if !pid.is_empty() || !cname.is_empty() {
                                line.origin_kind = "plugin".to_string();
                                line.origin_text = format!("▶ /{pid}:{cname}");
                            }
                        }
                        if okind != "goal"
                            && okind != "cron"
                            && text.trim().is_empty()
                            && line.media_ids.is_empty()
                            && line.file_attachments.is_empty()
                        {
                            continue;
                        }
                        lines.push(line);
                    }
                    "assistant_message" => {
                        if text.trim().is_empty() {
                            continue;
                        }
                        lines.push(base(1, text, false));
                    }
                    "reasoning" => {
                        if text.trim().is_empty() {
                            continue;
                        }
                        let mut line = base(2, text, false);
                        line.reasoning_ms = item_duration_ms(item);
                        lines.push(line);
                    }
                    "tool_call" => {
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .to_string();
                        let error_text = match item.get("error") {
                            Some(Value::String(s)) => s.clone(),
                            Some(v) if !v.is_null() => v
                                .get("message")
                                .and_then(Value::as_str)
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| v.to_string()),
                            _ => String::new(),
                        };
                        let stage = item.get("stage").and_then(Value::as_str).unwrap_or("");
                        let outcome = item.get("outcome").and_then(Value::as_str).unwrap_or("");
                        let ended =
                            item.get("ended_at").is_some() || !outcome.is_empty();
                        let tool_status = if stage == "awaiting_approval" {
                            "suspended"
                        } else if !ended {
                            "running"
                        } else if outcome == "failed"
                            || outcome == "error"
                            || !error_text.is_empty()
                        {
                            "error"
                        } else if outcome == "cancelled"
                            || outcome == "interrupted"
                            || outcome == "aborted"
                        {
                            "cancelled"
                        } else {
                            "ok"
                        }
                        .to_string();
                        let input_obj = item.get("input").cloned().unwrap_or(Value::Null);
                        let input_text = item
                            .get("input_text")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| {
                                if input_obj.is_null() {
                                    match item.get("display") {
                                        Some(Value::String(s)) => s.clone(),
                                        Some(v) if !v.is_null() => structured_rows(v),
                                        _ => String::new(),
                                    }
                                } else if let Some(s) = input_obj.as_str() {
                                    s.to_string()
                                } else {
                                    structured_rows(&input_obj)
                                }
                            });
                        let output_text = item
                            .get("output")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                            .unwrap_or_default();
                        let output_text = if output_text.trim().is_empty() {
                            error_text.clone()
                        } else {
                            output_text
                        };
                        let chip = match item_duration_ms(item).map(|ms| format_duration_ms(ms))
                        {
                            Some(s) if !s.is_empty() => format!("· {s}"),
                            _ => String::new(),
                        };
                        let mut line = base(3, name.clone(), tool_status == "error");
                        line.tool_name = name.clone();
                        line.tool_summary = tool_summary_for(&name, item, &input_obj);
                        line.tool_chip = chip;
                        line.tool_status = tool_status;
                        line.tool_input_text = truncate(&input_text, 2000);
                        line.tool_input_json = truncate(&input_obj.to_string(), 12000);
                        line.tool_output = truncate(&output_text, 4000);
                        line.media_ids = item
                            .get("media")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|m| {
                                        let mkind = m.get("kind").and_then(Value::as_str).unwrap_or("");
                                        if mkind != "image" && mkind != "video" {
                                            return None;
                                        }
                                        m.get("file_id").and_then(Value::as_str).map(|s| {
                                            if mkind == "video" {
                                                format!("v:{s}")
                                            } else {
                                                s.to_string()
                                            }
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        lines.push(line);
                    }
                    "system" => {
                        let skind = item.get("kind").and_then(Value::as_str).unwrap_or("");
                        let mut line = base(5, String::new(), false);
                        line.system_kind = skind.to_string();
                        line.system_text = match skind {
                            "compaction" => {
                                let err_msg =
                                    item.get("error").and_then(|e| match e {
                                        Value::String(s) => Some(s.clone()),
                                        v if v.is_null() => None,
                                        v => v
                                            .get("message")
                                            .and_then(Value::as_str)
                                            .map(|x| x.to_string())
                                            .or_else(|| Some(v.to_string())),
                                    });
                                let summary_val = item
                                    .get("summary")
                                    .and_then(Value::as_str)
                                    .filter(|x| !x.trim().is_empty())
                                    .map(|x| x.to_string());
                                let is_err = summary_val.is_none() && err_msg.is_some();
                                line.is_compaction_error = is_err;
                                line.trigger = item
                                    .get("trigger")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let mut t = if is_err {
                                    tr_fmt(initial_locale(), "上下文压缩失败：{}", &[(err_msg.clone().unwrap_or_default()).to_string()])
                                } else {
                                    summary_val.unwrap_or_else(|| "上下文已压缩".to_string())
                                };
                                let before = item.get("tokens_before").and_then(Value::as_u64);
                                let after = item.get("tokens_after").and_then(Value::as_u64);
                                if let (Some(b), Some(a)) = (before, after) {
                                    if a < b {
                                        t = format!(
                                            "{t}（{} → {}，省 {}）",
                                            formatTokens(b as i64),
                                            formatTokens(a as i64),
                                            formatTokens((b - a) as i64)
                                        );
                                    } else {
                                        t = format!(
                                            "{t}（{} → {}）",
                                            formatTokens(b as i64),
                                            formatTokens(a as i64)
                                        );
                                    }
                                }
                                t
                            }
                            "fork_boundary" => continue,
                            _ => continue,
                        };
                        lines.push(line);
                    }
                    "notification" => {
                        let title = item
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let body = item
                            .get("body")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let status = notif_status_of(item);
                        // NotificationCard.isQuestionReceipt + kap
                        // taskAnswerOf: an answer whose entries are not all
                        // string|true is dropped upstream, so mirror that
                        // filter before treating the item as a receipt.
                        let question_answers = item
                            .get("answer")
                            .and_then(|a| a.get("answers"))
                            .and_then(Value::as_object)
                            .filter(|answers| {
                                answers.values().all(|v| {
                                    matches!(v, Value::String(_)) || *v == Value::Bool(true)
                                })
                            });
                        let source_id = item
                            .get("source")
                            .and_then(|s| s.get("id"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let question_receipt = question_answers.is_some()
                            || (source_id.starts_with("question-") && status == "killed");
                        if title.is_empty() && body.is_empty() && !question_receipt {
                            continue;
                        }
                        let mut line = base(5, String::new(), false);
                        line.system_kind = "notification".to_string();
                        // NotificationCard.vue subject/status/durationText:
                        // stock description or title · first line, localized
                        // status title, wall-time duration chip.
                        let (wall_ms, content) = split_notif_wall_time(&body);
                        let stock = parse_stock_notif(&title, &body, status);
                        let subject = if let Some(s) = &stock {
                            if s.description.is_empty() {
                                content.lines().next().unwrap_or("").trim().to_string()
                            } else {
                                s.description.clone()
                            }
                        } else {
                            let first_line = content.lines().next().unwrap_or("").trim();
                            let visible_title =
                                if notif_is_stock_title(&title) { "" } else { title.trim() };
                            if !visible_title.is_empty()
                                && !first_line.is_empty()
                                && visible_title != first_line
                            {
                                format!("{visible_title} · {first_line}")
                            } else if !visible_title.is_empty() {
                                visible_title.to_string()
                            } else {
                                first_line.to_string()
                            }
                        };
                        let status_label = if stock.as_ref().map(|s| s.user_stopped).unwrap_or(false) {
                            translate_text(initial_locale(), "已被用户终止")
                        } else {
                            translate_text(initial_locale(), notif_status_zh(status))
                        };
                        let mut composed = if subject.is_empty() {
                            status_label.clone()
                        } else {
                            format!("{subject}（{status_label}）")
                        };
                        let dur_ms = stock
                            .as_ref()
                            .and_then(|s| s.wall_ms)
                            .or(wall_ms)
                            .or_else(|| {
                                item.get("duration_ms")
                                    .and_then(Value::as_i64)
                                    .filter(|d| *d >= 0)
                                    .map(|d| d as u64)
                            });
                        if let Some(d) = dur_ms
                            .map(notif_duration_text)
                            .filter(|s| !s.is_empty())
                        {
                            composed = format!("{composed} · {d}");
                        }
                        let preview_text = item
                            .get("output")
                            .and_then(|o| o.get("preview"))
                            .and_then(Value::as_str)
                            .or_else(|| item.get("outputPreview").and_then(Value::as_str))
                            .or_else(|| {
                                item.get("outputPreview")
                                    .and_then(|p| p.get("text"))
                                    .and_then(Value::as_str)
                            })
                            .or_else(|| item.get("output_preview").and_then(Value::as_str));
                        if let Some(preview) = preview_text {
                            if !preview.trim().is_empty() {
                                composed =
                                    format!("{composed} — {}", truncate(preview.trim(), 500));
                            }
                        }
                        if question_receipt {
                            // QuestionNotificationCard.vue state order:
                            // killed -> cancelled (TS spelling, double l),
                            // else non-empty answers -> answered Q&A rows,
                            // else dismissed. AskAnswerReceipt header is
                            // tools.ask.collected; true -> answered, blank
                            // string -> unanswered, else the value verbatim.
                            composed = if status == "killed" {
                                t(initial_locale(), "conversation.notification.question.cancelled")
                                    .to_string()
                            } else if let Some(answers) =
                                question_answers.filter(|m| !m.is_empty())
                            {
                                let rows: Vec<String> = answers
                                    .iter()
                                    .map(|(question, answer)| {
                                        let answer_text = match answer {
                                            Value::Bool(true) => {
                                                t(initial_locale(), "tools.ask.answered").to_string()
                                            }
                                            Value::String(s) if s.trim().is_empty() => {
                                                t(initial_locale(), "tools.ask.unanswered")
                                                    .to_string()
                                            }
                                            Value::String(s) => s.clone(),
                                            other => other.to_string(),
                                        };
                                        format!("{question} → {answer_text}")
                                    })
                                    .collect();
                                format!(
                                    "{}: {}",
                                    t(initial_locale(), "tools.ask.collected"),
                                    rows.join("; ")
                                )
                            } else {
                                t(initial_locale(), "conversation.notification.question.dismissed")
                                    .to_string()
                            };
                        }
                        line.system_text = composed;
                        lines.push(line);
                    }
                    _ => {
                        let itype = item
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        let detail = structured_rows(item);
                        let mut line = base(5, String::new(), false);
                        line.system_kind = itype.to_string();
                        line.system_text = if detail.is_empty() {
                            tr_fmt_named(initial_locale(), "（未知条目类型：{itype}）", &[("itype", (itype).to_string())])
                        } else {
                            format!("{itype}: {detail}")
                        };
                        lines.push(line);
                    }
                }
            }
        }
        for l in &mut lines[turn_start..] {
            if l.turn_number == 0 {
                l.turn_number = turn_number;
            }
        }
        let turn_outcome = turn.get("outcome").and_then(Value::as_str).unwrap_or("");
        let turn_status = turn.get("status").and_then(Value::as_str).unwrap_or("");
        if turn_outcome == "interrupted" || turn_status == "interrupted" {
            lines.push(TurnLine {
                kind: 5,
                text: String::new(),
                err: false,
                id: turn
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                created_at: turn
                    .get("started_at")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                item_status: String::new(),
                tool_name: String::new(),
                tool_summary: String::new(),
                tool_chip: String::new(),
                tool_status: String::new(),
                tool_input_text: String::new(),
                tool_input_json: String::new(),
                tool_output: String::new(),
                reasoning_ms: None,
                system_kind: "interrupted".to_string(),
                system_text: "—— 已中断 ——".to_string(),
                origin_kind: String::new(),
                media_ids: Vec::new(),
                file_attachments: Vec::new(),
                turn_number,
                is_compaction_error: false,
                trigger: String::new(),
                turn_id: String::new(),
                origin_text: String::new(),
                steer_phase: None,
            });
        }
        let header_error = turn.get("error").filter(|v| !v.is_null());
        let failed = matches!(conversation::turn_result(turn.clone()), Ok(r) if r == "failed");
        if header_error.is_some() || failed {
            let mut msg = header_error
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .map(|s| s.to_string())
                .unwrap_or_default();
            if let Some(e) = header_error {
                let code_s = match e.get("code") {
                    Some(Value::String(x)) => x.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let status_s = e
                    .get("status")
                    .and_then(Value::as_i64)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let req_id = e
                    .get("request_id")
                    .or_else(|| e.get("requestId"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut meta: Vec<String> = Vec::new();
                if !code_s.is_empty() {
                    meta.push(code_s);
                }
                if !status_s.is_empty() {
                    meta.push(format!("HTTP {status_s}"));
                }
                if !req_id.is_empty() {
                    meta.push(req_id.to_string());
                }
                if !meta.is_empty() {
                    msg = format!("{msg}（{}）", meta.join(" · "));
                }
            }
            lines.push(TurnLine {
                kind: 6,
                text: "模型请求失败，本轮对话已中断".to_string(),
                err: true,
                id: turn
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                created_at: turn
                    .get("started_at")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                item_status: String::new(),
                tool_name: String::new(),
                tool_summary: String::new(),
                tool_chip: String::new(),
                tool_status: String::new(),
                tool_input_text: String::new(),
                tool_input_json: String::new(),
                tool_output: String::new(),
                reasoning_ms: None,
                system_kind: String::new(),
                system_text: msg,
                origin_kind: String::new(),
                    media_ids: Vec::new(),
    file_attachments: Vec::new(),
    turn_number,
    is_compaction_error: false,
    trigger: String::new(),
                    turn_id: String::new(),
                origin_text: String::new(),
                steer_phase: None,
            });
        }
    }
    lines
}
fn strip_attachment_link_labels(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close) = text[i..].find("](") {
                let label_start = i + 1;
                let label_end = i + close;
                if let Some(paren) = text[label_end..].find(')') {
                    out.push_str(&text[label_start..label_end]);
                    i = label_end + paren + 1;
                    continue;
                }
            }
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn toc_title_for_line(line: &TurnLine) -> String {
    if line.origin_kind == "skill" {
        let raw = line
            .origin_text
            .strip_prefix("技能：")
            .or_else(|| line.origin_text.strip_prefix("Skill: "))
            .unwrap_or(line.origin_text.trim())
            .trim();
        if !raw.is_empty() {
            return format!("/{raw}");
        }
    }
    if line.origin_kind == "plugin" {
        let raw = line
            .origin_text
            .strip_prefix("▶ ")
            .unwrap_or(line.origin_text.trim())
            .trim();
        if !raw.is_empty() {
            return raw.to_string();
        }
    }
    let collapsed = strip_attachment_link_labels(&line.text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() {
        "user".to_string()
    } else {
        collapsed
    }
}

fn turn_file_display_path(path: &str, cwd: &str) -> String {
    if !cwd.is_empty() {
        let prefix = format!("{}/", cwd.trim_end_matches(['/', '\\']));
        if let Some(rel) = path.strip_prefix(&prefix) {
            if !rel.is_empty() {
                return rel.replace('\\', "/");
            }
        }
    }
    path.replace('\\', "/")
}

fn structured_rows(value: &Value) -> String {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| {
                let rendered = match v {
                    Value::String(s) => truncate(s, 120),
                    Value::Array(arr) => tr_fmt(initial_locale(), "[{} 项]", &[(arr.len()).to_string()]),
                    Value::Object(inner) => tr_fmt(initial_locale(), "{{{} 项}}", &[(inner.len()).to_string()]),
                    Value::Null => "—".to_string(),
                    other => other.to_string(),
                };
                format!("{k}: {rendered}")
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::String(s) => truncate(s, 2000),
        Value::Array(arr) => tr_fmt(initial_locale(), "[{} 项]", &[(arr.len()).to_string()]),
        Value::Null => String::new(),
        other => truncate(&other.to_string(), 200),
    }
}

fn pick_str(obj: &Value, fields: &[&str]) -> String {
    for f in fields {
        if let Some(s) = obj.get(*f).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

fn tool_summary_for(name: &str, item: &Value, input_obj: &Value) -> String {
    let key: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    let from_input = |fields: &[&str]| -> String {
        let s = pick_str(input_obj, fields);
        if !s.is_empty() {
            return s;
        }
        pick_str(item.get("display").unwrap_or(&Value::Null), fields)
    };
    let raw = match key.as_str() {
        "bash" => from_input(&["command", "cmd", "script"]),
        "read" | "edit" | "write" => from_input(&["path", "file_path", "filePath", "filename"]),
        "ls" => from_input(&["path", "dir", "directory", "cwd"]),
        "grep" | "search" => from_input(&["pattern", "query", "regex"]),
        "glob" => from_input(&["pattern", "glob", "query"]),
        "webfetch" => from_input(&["url", "uri"]),
        _ => {
            let s = from_input(&["command", "path", "pattern", "query", "url", "title"]);
            if !s.is_empty() {
                s
            } else {
                item.get("input_text")
                    .and_then(Value::as_str)
                    .map(|t| t.lines().next().unwrap_or("").to_string())
                    .unwrap_or_default()
            }
        }
    };
    let trimmed = raw.trim();
    if trimmed.chars().count() > 80 {
        format!("{}…", trimmed.chars().take(79).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

fn turns_fingerprint(turns: &[Value]) -> u64 {
    fn mix(h: u64, v: u64) -> u64 {
        let h = h ^ v;
        let h = h.wrapping_mul(0x100_0000_01b3);
        h ^ (h >> 29)
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (turns.len() as u64).wrapping_mul(0x100_0000_01b3);
    for turn in turns {
        if let Some(tid) = turn.get("turn_id").and_then(Value::as_str) {
            for b in tid.bytes() {
                h = mix(h, b as u64);
            }
        }
        if let Some(items) = turn.get("items").and_then(Value::as_array) {
            h = mix(h, items.len() as u64);
            for item in items {
                if let Some(id) = item.get("item_id").and_then(Value::as_str) {
                    h = mix(h, id.len() as u64);
                }
                for key in ["text", "delta", "content"] {
                    if let Some(s) = item.get(key).and_then(Value::as_str) {
                        h = mix(h, s.len() as u64);
                        for b in s.bytes().take(48) {
                            h = mix(h, b as u64);
                        }
                        for b in s.bytes().skip(s.len().saturating_sub(48)) {
                            h = mix(h, b as u64);
                        }
                    }
                }
            }
        }
    }
    h
}

fn format_turn_lines(turns: &[Value]) -> Vec<TurnLine> {
    let mut lines: Vec<TurnLine> = Vec::new();
    for (turn_ix, turn) in turns.iter().enumerate() {
        let turn_number = turn
            .get("ordinal")
            .and_then(Value::as_i64)
            .unwrap_or(turn_ix as i64 + 1);
        let turn_start = lines.len();
        if let Some(items) = turn.get("items").and_then(Value::as_array) {
            for item in items {
                let kind_name = item.get("type").and_then(Value::as_str).unwrap_or("");
                let text = item
                    .get("text")
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let item_status = item
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let base = |kind: u8, body: String, err: bool| TurnLine {
                    kind,
                    text: body,
                    err,
                    id: item
                        .get("item_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    created_at: item
                        .get("created_at")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    item_status: item_status.clone(),
                    tool_name: String::new(),
                    tool_summary: String::new(),
                    tool_chip: String::new(),
                    tool_status: String::new(),
                    tool_input_text: String::new(),
                tool_input_json: String::new(),
                    tool_output: String::new(),
                    reasoning_ms: None,
                    system_kind: String::new(),
                    system_text: String::new(),
                    origin_kind: String::new(),
                    media_ids: Vec::new(),
    file_attachments: Vec::new(),
    turn_number: 0,
    is_compaction_error: false,
    trigger: String::new(),
                    turn_id: String::new(),
                    origin_text: String::new(),
                    steer_phase: None,
                };
                match kind_name {
                    "user_message" => {
                        let origin = item.get("origin").cloned().unwrap_or(Value::Null);
                        let okind = origin
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let mut line = base(0, text.clone(), false);
                        line.origin_kind = okind.clone();
                        line.origin_text = match okind.as_str() {
                            "goal" => text.clone(),
                            "cron" => {
                                // CronNotice.vue:19,44 + conversationToTurns.ts:313:
                                // the projector maps only job_id/schedule/recurring/
                                // coalesced_count/stale; missedCount is never set on
                                // this path, so the missed title never fires and
                                // stale alone only appends the final-delivery detail.
                                let stale =
                                    origin.get("stale").and_then(Value::as_bool) == Some(true);
                                let mut parts: Vec<String> = vec![
                                    tr_fmt_named(initial_locale(), "定时任务已触发", &[]),
                                ];
                                let recurring =
                                    origin.get("recurring").and_then(Value::as_bool);
                                let sched =
                                    origin.get("schedule").and_then(Value::as_str).unwrap_or("");
                                if !sched.trim().is_empty() {
                                    match recurring {
                                        Some(true) => parts.push(
                                            humanize_cron_schedule(sched, true)
                                                .unwrap_or_else(|| sched.to_string()),
                                        ),
                                        Some(false) => {}
                                        None => parts.push(
                                            humanize_cron_schedule(sched, true)
                                                .unwrap_or_else(|| sched.to_string()),
                                        ),
                                    }
                                }
                                if recurring == Some(false) {
                                    parts.push(tr_fmt_named(initial_locale(), "单次", &[]));
                                }
                                let coalesced = origin
                                    .get("coalesced_count")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0);
                                if coalesced > 1 {
                                    parts.push(tr_fmt_named(initial_locale(), "已合并 {coalesced} 次触发", &[("coalesced", (coalesced).to_string())]));
                                }
                                if stale {
                                    parts.push(tr_fmt_named(initial_locale(), "最后一次投递", &[]));
                                }
                                parts.join(" · ")
                            }
                            _ => String::new(),
                        };
                        line.media_ids = item
                            .get("attachments")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|att| {
                                        let origin = att.get("origin")?;
                                        let media_type = att
                                            .get("media_type")
                                            .and_then(Value::as_str)
                                            .or_else(|| origin.get("media_type").and_then(Value::as_str))
                                            .unwrap_or("");
                                        let is_video = media_type.starts_with("video/");
                                        if !is_video && !media_type.starts_with("image/") {
                                            return None;
                                        }
                                        let fid = origin.get("file_id")?.as_str()?;
                                        let encoded =
                                            if origin.get("kind").and_then(Value::as_str) == Some("session_media") {
                                                format!("s:{fid}")
                                            } else if origin.get("kind").and_then(Value::as_str) == Some("file") {
                                                fid.to_string()
                                            } else {
                                                return None;
                                            };
                                        if is_video {
                                            Some(format!("v:{encoded}"))
                                        } else {
                                            Some(encoded)
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        line.file_attachments = item
                            .get("attachments")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|att| {
                                        let origin = att.get("origin")?;
                                        let media_type = att
                                            .get("media_type")
                                            .and_then(Value::as_str)
                                            .or_else(|| origin.get("media_type").and_then(Value::as_str))
                                            .unwrap_or("");
                                        if media_type.starts_with("image/")
                                            || media_type.starts_with("video/")
                                        {
                                            return None;
                                        }
                                        let fname = origin
                                            .get("name")
                                            .and_then(Value::as_str)
                                            .or_else(|| att.get("name").and_then(Value::as_str))
                                            .unwrap_or("附件")
                                            .to_string();
                                        let fpath = origin
                                            .get("path")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        if fpath.is_empty() {
                                            return None;
                                        }
                                        Some((fname, fpath))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if let Some(sa) = item
                            .get("skillActivation")
                            .or_else(|| item.get("skill_activation"))
                        {
                            let sname = sa
                                .get("name")
                                .or_else(|| sa.get("skill"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            if !sname.is_empty() {
                                line.origin_kind = "skill".to_string();
                                line.origin_text = tr_fmt_named(initial_locale(), "技能：{sname}", &[("sname", (sname).to_string())]);
                            }
                        }
                        if let Some(pc) = item
                            .get("pluginCommand")
                            .or_else(|| item.get("plugin_command"))
                        {
                            let pid = pc
                                .get("pluginId")
                                .or_else(|| pc.get("plugin_id"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let cname = pc
                                .get("commandName")
                                .or_else(|| pc.get("command_name"))
                                .or_else(|| pc.get("name"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            if !pid.is_empty() || !cname.is_empty() {
                                line.origin_kind = "plugin".to_string();
                                line.origin_text = format!("▶ /{pid}:{cname}");
                            }
                        }
                        if okind != "goal"
                            && okind != "cron"
                            && text.trim().is_empty()
                            && line.media_ids.is_empty()
                            && line.file_attachments.is_empty()
                        {
                            continue;
                        }
                        lines.push(line);
                    }
                    "assistant_message" => {
                        if text.trim().is_empty() {
                            continue;
                        }
                        lines.push(base(1, text, false));
                    }
                    "reasoning" => {
                        if text.trim().is_empty() {
                            continue;
                        }
                        let mut line = base(2, text, false);
                        line.reasoning_ms = item_duration_ms(item);
                        lines.push(line);
                    }
                    "tool_call" => {
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .to_string();
                        let error_text = match item.get("error") {
                            Some(Value::String(s)) => s.clone(),
                            Some(v) if !v.is_null() => v
                                .get("message")
                                .and_then(Value::as_str)
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| v.to_string()),
                            _ => String::new(),
                        };
                        let stage = item.get("stage").and_then(Value::as_str).unwrap_or("");
                        let outcome = item.get("outcome").and_then(Value::as_str).unwrap_or("");
                        let ended =
                            item.get("ended_at").is_some() || !outcome.is_empty();
                        let tool_status = if stage == "awaiting_approval" {
                            "suspended"
                        } else if !ended {
                            "running"
                        } else if outcome == "failed"
                            || outcome == "error"
                            || !error_text.is_empty()
                        {
                            "error"
                        } else if outcome == "cancelled"
                            || outcome == "interrupted"
                            || outcome == "aborted"
                        {
                            "cancelled"
                        } else {
                            "ok"
                        }
                        .to_string();
                        let input_obj = item.get("input").cloned().unwrap_or(Value::Null);
                        let input_text = item
                            .get("input_text")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| {
                                if input_obj.is_null() {
                                    match item.get("display") {
                                        Some(Value::String(s)) => s.clone(),
                                        Some(v) if !v.is_null() => structured_rows(v),
                                        _ => String::new(),
                                    }
                                } else if let Some(s) = input_obj.as_str() {
                                    s.to_string()
                                } else {
                                    structured_rows(&input_obj)
                                }
                            });
                        let output_text = item
                            .get("output")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                            .unwrap_or_default();
                        let output_text = if output_text.trim().is_empty() {
                            error_text.clone()
                        } else {
                            output_text
                        };
                        let chip = match item_duration_ms(item).map(|ms| format_duration_ms(ms))
                        {
                            Some(s) if !s.is_empty() => format!("· {s}"),
                            _ => String::new(),
                        };
                        let mut line = base(3, name.clone(), tool_status == "error");
                        line.tool_name = name.clone();
                        line.tool_summary = tool_summary_for(&name, item, &input_obj);
                        line.tool_chip = chip;
                        line.tool_status = tool_status;
                        line.tool_input_text = truncate(&input_text, 2000);
                        line.tool_input_json = truncate(&input_obj.to_string(), 12000);
                        line.tool_output = truncate(&output_text, 4000);
                        line.media_ids = item
                            .get("media")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|m| {
                                        let mkind = m.get("kind").and_then(Value::as_str).unwrap_or("");
                                        if mkind != "image" && mkind != "video" {
                                            return None;
                                        }
                                        m.get("file_id").and_then(Value::as_str).map(|s| {
                                            if mkind == "video" {
                                                format!("v:{s}")
                                            } else {
                                                s.to_string()
                                            }
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        lines.push(line);
                    }
                    "system" => {
                        let skind = item.get("kind").and_then(Value::as_str).unwrap_or("");
                        let mut line = base(5, String::new(), false);
                        line.system_kind = skind.to_string();
                        line.system_text = match skind {
                            "compaction" => {
                                let err_msg =
                                    item.get("error").and_then(|e| match e {
                                        Value::String(s) => Some(s.clone()),
                                        v if v.is_null() => None,
                                        v => v
                                            .get("message")
                                            .and_then(Value::as_str)
                                            .map(|x| x.to_string())
                                            .or_else(|| Some(v.to_string())),
                                    });
                                let summary_val = item
                                    .get("summary")
                                    .and_then(Value::as_str)
                                    .filter(|x| !x.trim().is_empty())
                                    .map(|x| x.to_string());
                                let is_err = summary_val.is_none() && err_msg.is_some();
                                line.is_compaction_error = is_err;
                                line.trigger = item
                                    .get("trigger")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let mut t = if is_err {
                                    tr_fmt(initial_locale(), "上下文压缩失败：{}", &[(err_msg.clone().unwrap_or_default()).to_string()])
                                } else {
                                    summary_val.unwrap_or_else(|| "上下文已压缩".to_string())
                                };
                                let before = item.get("tokens_before").and_then(Value::as_u64);
                                let after = item.get("tokens_after").and_then(Value::as_u64);
                                if let (Some(b), Some(a)) = (before, after) {
                                    if a < b {
                                        t = format!(
                                            "{t}（{} → {}，省 {}）",
                                            formatTokens::formatTokens(b as i64),
                                            formatTokens::formatTokens(a as i64),
                                            formatTokens::formatTokens((b - a) as i64)
                                        );
                                    } else {
                                        t = format!(
                                            "{t}（{} → {}）",
                                            formatTokens::formatTokens(b as i64),
                                            formatTokens::formatTokens(a as i64)
                                        );
                                    }
                                }
                                t
                            }
                            "fork_boundary" => continue,
                            _ => continue,
                        };
                        lines.push(line);
                    }
                    "notification" => {
                        let title = item
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let body = item
                            .get("body")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let status = notif_status_of(item);
                        // NotificationCard.isQuestionReceipt + kap
                        // taskAnswerOf: an answer whose entries are not all
                        // string|true is dropped upstream, so mirror that
                        // filter before treating the item as a receipt.
                        let question_answers = item
                            .get("answer")
                            .and_then(|a| a.get("answers"))
                            .and_then(Value::as_object)
                            .filter(|answers| {
                                answers.values().all(|v| {
                                    matches!(v, Value::String(_)) || *v == Value::Bool(true)
                                })
                            });
                        let source_id = item
                            .get("source")
                            .and_then(|s| s.get("id"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let question_receipt = question_answers.is_some()
                            || (source_id.starts_with("question-") && status == "killed");
                        if title.is_empty() && body.is_empty() && !question_receipt {
                            continue;
                        }
                        let mut line = base(5, String::new(), false);
                        line.system_kind = "notification".to_string();
                        // NotificationCard.vue subject/status/durationText:
                        // stock description or title · first line, localized
                        // status title, wall-time duration chip.
                        let (wall_ms, content) = split_notif_wall_time(&body);
                        let stock = parse_stock_notif(&title, &body, status);
                        let subject = if let Some(s) = &stock {
                            if s.description.is_empty() {
                                content.lines().next().unwrap_or("").trim().to_string()
                            } else {
                                s.description.clone()
                            }
                        } else {
                            let first_line = content.lines().next().unwrap_or("").trim();
                            let visible_title =
                                if notif_is_stock_title(&title) { "" } else { title.trim() };
                            if !visible_title.is_empty()
                                && !first_line.is_empty()
                                && visible_title != first_line
                            {
                                format!("{visible_title} · {first_line}")
                            } else if !visible_title.is_empty() {
                                visible_title.to_string()
                            } else {
                                first_line.to_string()
                            }
                        };
                        let status_label = if stock.as_ref().map(|s| s.user_stopped).unwrap_or(false) {
                            translate_text(initial_locale(), "已被用户终止")
                        } else {
                            translate_text(initial_locale(), notif_status_zh(status))
                        };
                        let mut composed = if subject.is_empty() {
                            status_label.clone()
                        } else {
                            format!("{subject}（{status_label}）")
                        };
                        let dur_ms = stock
                            .as_ref()
                            .and_then(|s| s.wall_ms)
                            .or(wall_ms)
                            .or_else(|| {
                                item.get("duration_ms")
                                    .and_then(Value::as_i64)
                                    .filter(|d| *d >= 0)
                                    .map(|d| d as u64)
                            });
                        if let Some(d) = dur_ms
                            .map(notif_duration_text)
                            .filter(|s| !s.is_empty())
                        {
                            composed = format!("{composed} · {d}");
                        }
                        let preview_text = item
                            .get("output")
                            .and_then(|o| o.get("preview"))
                            .and_then(Value::as_str)
                            .or_else(|| item.get("outputPreview").and_then(Value::as_str))
                            .or_else(|| {
                                item.get("outputPreview")
                                    .and_then(|p| p.get("text"))
                                    .and_then(Value::as_str)
                            })
                            .or_else(|| item.get("output_preview").and_then(Value::as_str));
                        if let Some(preview) = preview_text {
                            if !preview.trim().is_empty() {
                                composed =
                                    format!("{composed} — {}", truncate(preview.trim(), 500));
                            }
                        }
                        if question_receipt {
                            // QuestionNotificationCard.vue state order:
                            // killed -> cancelled (TS spelling, double l),
                            // else non-empty answers -> answered Q&A rows,
                            // else dismissed. AskAnswerReceipt header is
                            // tools.ask.collected; true -> answered, blank
                            // string -> unanswered, else the value verbatim.
                            composed = if status == "killed" {
                                t(initial_locale(), "conversation.notification.question.cancelled")
                                    .to_string()
                            } else if let Some(answers) =
                                question_answers.filter(|m| !m.is_empty())
                            {
                                let rows: Vec<String> = answers
                                    .iter()
                                    .map(|(question, answer)| {
                                        let answer_text = match answer {
                                            Value::Bool(true) => {
                                                t(initial_locale(), "tools.ask.answered").to_string()
                                            }
                                            Value::String(s) if s.trim().is_empty() => {
                                                t(initial_locale(), "tools.ask.unanswered")
                                                    .to_string()
                                            }
                                            Value::String(s) => s.clone(),
                                            other => other.to_string(),
                                        };
                                        format!("{question} → {answer_text}")
                                    })
                                    .collect();
                                format!(
                                    "{}: {}",
                                    t(initial_locale(), "tools.ask.collected"),
                                    rows.join("; ")
                                )
                            } else {
                                t(initial_locale(), "conversation.notification.question.dismissed")
                                    .to_string()
                            };
                        }
                        line.system_text = composed;
                        lines.push(line);
                    }
                    _ => {
                        let itype = item
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        let detail = structured_rows(item);
                        let mut line = base(5, String::new(), false);
                        line.system_kind = itype.to_string();
                        line.system_text = if detail.is_empty() {
                            tr_fmt_named(initial_locale(), "（未知条目类型：{itype}）", &[("itype", (itype).to_string())])
                        } else {
                            format!("{itype}: {detail}")
                        };
                        lines.push(line);
                    }
                }
            }
        }
        for l in &mut lines[turn_start..] {
            if l.turn_number == 0 {
                l.turn_number = turn_number;
            }
        }
        let turn_outcome = turn.get("outcome").and_then(Value::as_str).unwrap_or("");
        let turn_status = turn.get("status").and_then(Value::as_str).unwrap_or("");
        if turn_outcome == "interrupted" || turn_status == "interrupted" {
            lines.push(TurnLine {
                kind: 5,
                text: String::new(),
                err: false,
                id: turn
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                created_at: turn
                    .get("started_at")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                item_status: String::new(),
                tool_name: String::new(),
                tool_summary: String::new(),
                tool_chip: String::new(),
                tool_status: String::new(),
                tool_input_text: String::new(),
                tool_input_json: String::new(),
                tool_output: String::new(),
                reasoning_ms: None,
                system_kind: "interrupted".to_string(),
                system_text: "—— 已中断 ——".to_string(),
                origin_kind: String::new(),
                media_ids: Vec::new(),
                file_attachments: Vec::new(),
                turn_number,
                is_compaction_error: false,
                trigger: String::new(),
                turn_id: String::new(),
                origin_text: String::new(),
                steer_phase: None,
            });
        }
        let header_error = turn.get("error").filter(|v| !v.is_null());
        let failed = matches!(conversation::turn_result(turn.clone()), Ok(r) if r == "failed");
        if header_error.is_some() || failed {
            let mut msg = header_error
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .map(|s| s.to_string())
                .unwrap_or_default();
            if let Some(e) = header_error {
                let code_s = match e.get("code") {
                    Some(Value::String(x)) => x.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let status_s = e
                    .get("status")
                    .and_then(Value::as_i64)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let req_id = e
                    .get("request_id")
                    .or_else(|| e.get("requestId"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut meta: Vec<String> = Vec::new();
                if !code_s.is_empty() {
                    meta.push(code_s);
                }
                if !status_s.is_empty() {
                    meta.push(format!("HTTP {status_s}"));
                }
                if !req_id.is_empty() {
                    meta.push(req_id.to_string());
                }
                if !meta.is_empty() {
                    msg = format!("{msg}（{}）", meta.join(" · "));
                }
            }
            lines.push(TurnLine {
                kind: 6,
                text: "模型请求失败，本轮对话已中断".to_string(),
                err: true,
                id: turn
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                created_at: turn
                    .get("started_at")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                item_status: String::new(),
                tool_name: String::new(),
                tool_summary: String::new(),
                tool_chip: String::new(),
                tool_status: String::new(),
                tool_input_text: String::new(),
                tool_input_json: String::new(),
                tool_output: String::new(),
                reasoning_ms: None,
                system_kind: String::new(),
                system_text: msg,
                origin_kind: String::new(),
                    media_ids: Vec::new(),
    file_attachments: Vec::new(),
    turn_number,
    is_compaction_error: false,
    trigger: String::new(),
                    turn_id: String::new(),
                origin_text: String::new(),
                steer_phase: None,
            });
        }
    }
    lines
}
