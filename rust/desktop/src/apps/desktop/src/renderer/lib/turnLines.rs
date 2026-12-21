//! Port of the former `apps/desktop/src/renderer/lib/turnLines.ts` (no longer present in the TS tree).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn turns_fingerprint(turns: &[Value]) -> u64 {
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

pub fn format_turn_lines(turns: &[Value]) -> Vec<TurnLine> {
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

pub fn fetch_turn_lines(http: &Http, session_id: &str) -> Result<Vec<TurnLine>, String> {
    let data = fetch_turns_page(http, session_id)?;
    let turns = data.get("turns").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(format_turn_lines(&turns))
}

pub fn toc_title_for_line(line: &TurnLine) -> String {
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

pub fn turn_file_display_path(path: &str, cwd: &str) -> String {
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

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct TurnLine {
    pub kind: u8, // 0 user, 1 assistant, 2 reasoning, 3 tool, 5 system, 6 failure
    pub text: String,
    pub err: bool,
    pub id: String,
    pub created_at: String,
    pub item_status: String,
    pub tool_name: String,
    pub tool_summary: String,
    pub tool_chip: String,
    pub tool_status: String,
    pub tool_input_text: String,
    pub tool_input_json: String,
    pub tool_output: String,
    pub reasoning_ms: Option<u64>,
    pub system_kind: String,
    pub system_text: String,
    pub origin_kind: String,
    pub media_ids: Vec<String>,
    pub file_attachments: Vec<(String, String)>,
    pub turn_number: i64,
    pub is_compaction_error: bool,
    pub trigger: String,
    pub turn_id: String,
    pub origin_text: String,
    pub steer_phase: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ApprovalInfo {
    pub iid: String,
    pub kind: String,
    pub summary: String,
    pub agent_id: String,
    pub request: Value,
}

#[derive(Clone, Debug)]
pub struct PendingQuestionOption {
    pub id: String,
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct PendingQuestionItem {
    pub id: String,
    pub question: String,
    pub body: String,
    pub options: Vec<PendingQuestionOption>,
    pub multi_select: bool,
    pub allow_other: bool,
    pub other_label: String,
    pub other_description: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
    pub task_id: String,
    pub kind: String,
    pub state: String,
    pub phase: String,
    pub detached: bool,
    pub description: String,
    pub child_agent_id: String,
    pub parent_tool_call_id: String,
    pub swarm_index: Option<i64>,
    pub command: String,
    pub started_at: String,
    pub ended_at: String,
    pub result_summary: String,
    pub error: String,
    pub state_reason: String,
    pub model: String,
    pub thinking: String,
    pub subagent_type: String,
    pub prompt: String,
    pub text: String,
    pub output_lines: Vec<String>,
    pub output_loading: bool,
    pub output_unavailable: bool,
    pub suspended_reason: String,
}

pub fn parse_task_row(v: &Value) -> Option<TaskRow> {
    let get = |field: &str| {
        v.get(field)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let task_id = get("task_id");
    if task_id.is_empty() {
        return None;
    }
    let status = get("status");
    let state = if status == "running" {
        "running".to_string()
    } else {
        let outcome = get("outcome");
        if outcome.is_empty() {
            "lost".to_string()
        } else {
            outcome
        }
    };
    Some(TaskRow {
        task_id,
        kind: get("kind"),
        state,
        phase: get("phase"),
        detached: v.get("detached").and_then(Value::as_bool).unwrap_or(false),
        description: get("description"),
        child_agent_id: get("child_agent_id"),
        parent_tool_call_id: get("parent_tool_call_id"),
        swarm_index: v.get("swarm_index").and_then(Value::as_i64),
        command: get("command"),
        started_at: get("started_at"),
        ended_at: get("ended_at"),
        result_summary: get("result_summary"),
        error: get("error"),
        state_reason: get("state_reason"),
        model: get("model"),
        thinking: get("thinking"),
        subagent_type: {
            let s = get("subagent_type");
            if !s.is_empty() { s } else { get("subagentType") }
        },
        prompt: get("prompt"),
        text: get("text"),
        output_lines: v
            .get("output_lines")
            .or_else(|| v.get("outputLines"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default(),
        output_loading: v
            .get("output_loading")
            .or_else(|| v.get("outputLoading"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        output_unavailable: v
            .get("output_unavailable")
            .or_else(|| v.get("outputUnavailable"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        suspended_reason: {
            let s = get("suspended_reason");
            if !s.is_empty() { s } else { get("suspendedReason") }
        },
    })
}

#[derive(Clone, Debug)]
pub enum TaskOutputEntry {
    Loading,
    Failed,
    Ready { text: String, end_offset: i64 },
}

pub const TASK_OUTPUT_STREAM_MAX_CHARS: usize = 256 * 1024;

pub fn apply_task_output_chunk(
    prev: Option<&TaskOutputEntry>,
    offset: i64,
    text: &str,
) -> TaskOutputEntry {
    let end_offset = offset + text.len() as i64;
    let merged = match prev {
        Some(TaskOutputEntry::Ready {
            text: prev_text,
            end_offset: prev_end,
        }) if *prev_end == offset => format!("{prev_text}{text}"),
        _ => text.to_string(),
    };
    TaskOutputEntry::Ready {
        text: trim_task_output(merged),
        end_offset,
    }
}

pub fn parse_pending_questions(request: &Value) -> Vec<PendingQuestionItem> {
    let Some(items) = request.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let get = |field: &str| {
                item.get(field)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            PendingQuestionItem {
                id: get("id"),
                question: get("question"),
                body: get("body"),
                options: item
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|opts| {
                        opts.iter()
                            .map(|opt| PendingQuestionOption {
                                id: opt
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                label: opt
                                    .get("label")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                description: opt
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                multi_select: item.get("multi_select").and_then(Value::as_bool).unwrap_or(false),
                allow_other: item.get("allow_other").and_then(Value::as_bool).unwrap_or(false),
                other_label: get("other_label"),
                other_description: get("other_description"),
            }
        })
        .collect()
}

pub fn question_answer_is_recommended(label: &str) -> bool {
    let trimmed = label.trim_end();
    let Some(inner) = trimmed
        .strip_suffix(')')
        .or_else(|| trimmed.strip_suffix('）'))
    else {
        return false;
    };
    let inner = inner.trim_end();
    let Some(open_at) = inner.rfind(['(', '（']) else {
        return false;
    };
    let word = inner[open_at + inner[open_at..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)..].trim();
    word.eq_ignore_ascii_case("recommended") || word == "推荐"
}

pub fn tool_summary_for(name: &str, item: &Value, input_obj: &Value) -> String {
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
