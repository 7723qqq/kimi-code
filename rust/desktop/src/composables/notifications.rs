// OS notifications (renderer/lib/desktopFailureToasts.ts, completion toasts).

fn notify_first_text(values: &[&str]) -> String {
    for value in values {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

fn completion_notification_copy(locale: Locale, session_title: &str) -> (String, String) {
    (
        t(locale, "settings.notifyTitle").to_string(),
        notify_first_text(&[session_title, t(locale, "settings.notifyFallback")]),
    )
}

fn question_notification_copy(
    locale: Locale,
    session_title: &str,
    question_preview: &str,
) -> (String, String) {
    (
        t(locale, "settings.notifyQuestionTitle").to_string(),
        notify_first_text(&[
            question_preview,
            session_title,
            t(locale, "settings.notifyQuestionFallback"),
        ]),
    )
}

fn approval_notification_copy(
    locale: Locale,
    session_title: &str,
    tool_name: &str,
) -> (String, String) {
    (
        t(locale, "settings.notifyApprovalTitle").to_string(),
        notify_first_text(&[
            tool_name,
            session_title,
            t(locale, "settings.notifyApprovalFallback"),
        ]),
    )
}

fn notify_toast(title: &str, text: &str) {
    let script_path = kimi_home().join("toast-notify.ps1");
    let body = "param([string]$Title, [string]$Message, [string]$Sound)
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] | Out-Null
$template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$texts = $template.GetElementsByTagName('text')
$texts.Item(0).AppendChild($template.CreateTextNode($Title)) | Out-Null
$texts.Item(1).AppendChild($template.CreateTextNode($Message)) | Out-Null
$toast = [Windows.UI.Notifications.ToastNotification]::new($template)
$manager = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('1AC14E77-02E7-4E5D-B744-2EB1AE5198B7')
$manager.Show($toast)
if ($Sound -eq '1') { [System.Media.SystemSounds]::Exclamation.Play() }
";
    let needs_write = std::fs::read_to_string(&script_path)
        .map(|cur| cur != body)
        .unwrap_or(true);
    if needs_write {
        let _ = std::fs::write(&script_path, body);
    }
    let trimmed: String = text.chars().take(140).collect();
    let script_owned = script_path.to_string_lossy().to_string();
    let sound_on = read_local_json_for_init()
        .get("notifySound")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let title_owned = title.to_string();
    std::thread::spawn(move || {
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_owned,
            &title_owned,
            &trimmed,
            if sound_on { "1" } else { "0" },
        ]);
        let _ = run_command_capped(cmd, Duration::from_secs(10), 64 * 1024);
    });
}

fn format_duration_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s < 60 {
        if s == 0 {
            String::new()
        } else {
            format!("{s}s")
        }
    } else if s < 3600 {
        let m = s / 60;
        let rest = s % 60;
        if rest == 0 {
            format!("{m}m")
        } else {
            format!("{m}m{rest}s")
        }
    } else {
        let h = s / 3600;
        let m = (s % 3600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h{m}m")
        }
    }
}

fn item_duration_ms(item: &Value) -> Option<u64> {
    if let Some(ms) = item.get("duration_ms").and_then(Value::as_u64) {
        return Some(ms);
    }
    let started = parse_iso_secs(item.get("started_at").and_then(Value::as_str).unwrap_or(""))?;
    let ended = parse_iso_secs(item.get("ended_at").and_then(Value::as_str).unwrap_or(""))?;
    if ended > started {
        Some(((ended - started) * 1000) as u64)
    } else {
        None
    }
}

fn notif_status_of(item: &Value) -> &'static str {
    let ty = item
        .get("notification_type")
        .and_then(Value::as_str)
        .unwrap_or("");
    for s in ["completed", "failed", "timed_out", "killed", "lost"] {
        if ty.ends_with(&format!(".{s}")) {
            return match s {
                "completed" => "completed",
                "failed" => "failed",
                "timed_out" => "timed_out",
                "killed" => "killed",
                _ => "lost",
            };
        }
    }
    match item.get("status").and_then(Value::as_str).unwrap_or("") {
        "completed" => "completed",
        "failed" => "failed",
        "timed_out" | "timed out" => "timed_out",
        "killed" => "killed",
        "lost" => "lost",
        _ => "info",
    }
}

fn notif_status_zh(status: &str) -> &'static str {
    match status {
        "completed" => "已完成",
        "failed" => "失败",
        "timed_out" => "超时",
        "killed" => "已终止",
        "lost" => "丢失",
        _ => "通知",
    }
}

fn notif_duration_text(ms: u64) -> String {
    if ms == 0 {
        "0s".to_string()
    } else if ms < 1000 {
        "<1s".to_string()
    } else {
        format_duration_ms(ms)
    }
}

fn split_notif_wall_time(body: &str) -> (Option<u64>, &str) {
    let nl = body.find('\n');
    let first = (match nl {
        Some(i) => &body[..i],
        None => body,
    })
    .trim();
    let lower = first.to_lowercase();
    let Some(rest) = lower.strip_prefix("wall time:") else {
        return (None, body);
    };
    let num = rest
        .trim()
        .trim_end_matches("seconds")
        .trim_end_matches("second")
        .trim();
    let Ok(secs) = num.parse::<f64>() else {
        return (None, body);
    };
    let ms = (secs * 1000.0).round();
    if !ms.is_finite() || ms < 0.0 {
        return (None, body);
    }
    (
        Some(ms as u64),
        match nl {
            Some(i) => &body[i + 1..],
            None => "",
        },
    )
}

fn notif_is_stock_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    let rest = t
        .strip_prefix("background process ")
        .or_else(|| t.strip_prefix("background agent "));
    matches!(
        rest,
        Some("completed" | "failed" | "timed_out" | "timed out" | "killed" | "lost")
    )
}

struct StockNotif {
    description: String,
    user_stopped: bool,
    wall_ms: Option<u64>,
}

fn parse_stock_notif(title: &str, body: &str, status: &str) -> Option<StockNotif> {
    if !notif_is_stock_title(title) {
        return None;
    }
    let (wall_ms, content) = split_notif_wall_time(body);
    if wall_ms.is_some() && content.trim().is_empty() {
        return None;
    }
    let first = content.lines().next().unwrap_or("").trim();
    let (head, _reason) = match first.split_once(". Reason: ") {
        Some((h, r)) => (h, Some(r.to_string())),
        None => (first.strip_suffix('.').unwrap_or(first), None),
    };
    let (mut description, parsed_status, user_stopped) =
        if let Some(w) = ["timed out", "completed", "failed", "lost"]
            .iter()
            .find(|w| head.ends_with(&format!(" {w}")))
        {
            let d = &head[..head.len() - w.len() - 1];
            if d.is_empty() {
                return None;
            }
            (
                d.to_string(),
                if *w == "timed out" { "timed_out" } else { w },
                false,
            )
        } else if let Some(idx) = head.rfind(" was stopped by user") {
            (head[..idx].to_string(), "killed", true)
        } else if let Some(idx) = head.rfind(" was stopped") {
            (head[..idx].to_string(), "killed", false)
        } else if first.ends_with('.') {
            let trimmed = first.strip_suffix('.').unwrap_or(first);
            let mut found: Option<(String, &'static str)> = None;
            for w in ["was killed", "timed out", "completed", "failed", "lost"] {
                let pat = format!(" {w}: ");
                if let Some(idx) = trimmed.find(&pat) {
                    if idx > 0 {
                        found = Some((
                            trimmed[..idx].to_string(),
                            match w {
                                "was killed" => "killed",
                                "timed out" => "timed_out",
                                other => match other {
                                    "completed" => "completed",
                                    "failed" => "failed",
                                    _ => "lost",
                                },
                            },
                        ));
                        break;
                    }
                }
            }
            match found {
                Some((d, s)) => (d, s, false),
                None => return None,
            }
        } else {
            return None;
        };
    if parsed_status != status {
        return None;
    }
    if description == "Background process" || description == "Background agent" {
        description = String::new();
    }
    Some(StockNotif {
        description,
        user_stopped,
        wall_ms,
    })
}

fn cron_field_int(s: &str, min: u64, max: u64) -> Option<u64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let v: u64 = s.parse().ok()?;
    if (min..=max).contains(&v) {
        Some(v)
    } else {
        None
    }
}

fn humanize_cron_schedule(cron: &str, recurring: bool) -> Option<String> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    if fields.len() != 5 {
        return None;
    }
    let (min_f, hour_f, dom_f, month_f, dow_f) = (fields[0], fields[1], fields[2], fields[3], fields[4]);
    let (hour_wild, dom_wild, month_wild, dow_wild) = (hour_f == "*", dom_f == "*", month_f == "*", dow_f == "*");
    if !recurring && (dom_wild || month_wild || !dow_wild) {
        return None;
    }
    if hour_wild && dom_wild && month_wild && dow_wild {
        if min_f == "*" {
            return Some(tr_fmt(initial_locale(), "每分钟", &[]));
        }
        if let Some(step) = min_f.strip_prefix("*/") {
            let n: u64 = step.parse().ok()?;
            if n == 1 {
                return Some(tr_fmt(initial_locale(), "每分钟", &[]));
            }
            return if n > 1 && n <= 59 && 60 % n == 0 {
                Some(tr_fmt_named(initial_locale(), "每 {n} 分钟", &[("n", (n).to_string())]))
            } else {
                None
            };
        }
        let minute = cron_field_int(min_f, 0, 59)?;
        return Some(tr_fmt_named(initial_locale(), "每小时第 {minute} 分钟", &[("minute", (minute).to_string())]));
    }
    let minute = cron_field_int(min_f, 0, 59)?;
    let hour = cron_field_int(hour_f, 0, 23)?;
    let time = format!("{hour:02}:{minute:02}");
    if dom_wild && month_wild {
        if dow_wild {
            return Some(tr_fmt_named(initial_locale(), "每天 {time}", &[("time", (time).to_string())]));
        }
        if dow_f == "1-5" {
            return Some(tr_fmt_named(initial_locale(), "工作日 {time}", &[("time", (time).to_string())]));
        }
        let dow = cron_field_int(dow_f, 0, 7)?;
        let dow_idx = (if dow == 7 { 0 } else { dow }) as usize;
        let day_name = match initial_locale() {
            Locale::En => ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][dow_idx],
            Locale::Zh => ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][dow_idx],
        };
        return Some(tr_fmt_named(initial_locale(), "每{day_name} {time}", &[("day_name", (day_name).to_string()), ("time", (time).to_string())]));
    }
    if dow_wild {
        let dom = cron_field_int(dom_f, 1, 31)?;
        if month_wild {
            return Some(tr_fmt_named(initial_locale(), "每月 {dom} 日 {time}", &[("dom", (dom).to_string()), ("time", (time).to_string())]));
        }
        let month = cron_field_int(month_f, 1, 12)?;
        let date = tr_fmt_named(initial_locale(), "{month}月{dom}日", &[("month", (month).to_string()), ("dom", (dom).to_string())]);
        return Some(if recurring {
            tr_fmt_named(initial_locale(), "每年 {date} {time}", &[("date", (date).to_string()), ("time", (time).to_string())])
        } else {
            format!("{date} {time}")
        });
    }
    None
}
fn notify_first_text(values: &[&str]) -> String {
    for value in values {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

fn completion_notification_copy(locale: Locale, session_title: &str) -> (String, String) {
    (
        t(locale, "settings.notifyTitle").to_string(),
        notify_first_text(&[session_title, t(locale, "settings.notifyFallback")]),
    )
}

fn question_notification_copy(
    locale: Locale,
    session_title: &str,
    question_preview: &str,
) -> (String, String) {
    (
        t(locale, "settings.notifyQuestionTitle").to_string(),
        notify_first_text(&[
            question_preview,
            session_title,
            t(locale, "settings.notifyQuestionFallback"),
        ]),
    )
}

fn approval_notification_copy(
    locale: Locale,
    session_title: &str,
    tool_name: &str,
) -> (String, String) {
    (
        t(locale, "settings.notifyApprovalTitle").to_string(),
        notify_first_text(&[
            tool_name,
            session_title,
            t(locale, "settings.notifyApprovalFallback"),
        ]),
    )
}

fn notify_toast(title: &str, text: &str) {
    let script_path = kimi_home().join("toast-notify.ps1");
    let body = "param([string]$Title, [string]$Message, [string]$Sound)
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] | Out-Null
$template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$texts = $template.GetElementsByTagName('text')
$texts.Item(0).AppendChild($template.CreateTextNode($Title)) | Out-Null
$texts.Item(1).AppendChild($template.CreateTextNode($Message)) | Out-Null
$toast = [Windows.UI.Notifications.ToastNotification]::new($template)
$manager = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('1AC14E77-02E7-4E5D-B744-2EB1AE5198B7')
$manager.Show($toast)
if ($Sound -eq '1') { [System.Media.SystemSounds]::Exclamation.Play() }
";
    let needs_write = std::fs::read_to_string(&script_path)
        .map(|cur| cur != body)
        .unwrap_or(true);
    if needs_write {
        let _ = std::fs::write(&script_path, body);
    }
    let trimmed: String = text.chars().take(140).collect();
    let script_owned = script_path.to_string_lossy().to_string();
    let sound_on = read_local_json_for_init()
        .get("notifySound")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let title_owned = title.to_string();
    std::thread::spawn(move || {
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_owned,
            &title_owned,
            &trimmed,
            if sound_on { "1" } else { "0" },
        ]);
        let _ = run_command_capped(cmd, Duration::from_secs(10), 64 * 1024);
    });
}

fn format_duration_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s < 60 {
        if s == 0 {
            String::new()
        } else {
            format!("{s}s")
        }
    } else if s < 3600 {
        let m = s / 60;
        let rest = s % 60;
        if rest == 0 {
            format!("{m}m")
        } else {
            format!("{m}m{rest}s")
        }
    } else {
        let h = s / 3600;
        let m = (s % 3600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h{m}m")
        }
    }
}

fn item_duration_ms(item: &Value) -> Option<u64> {
    if let Some(ms) = item.get("duration_ms").and_then(Value::as_u64) {
        return Some(ms);
    }
    let started = parse_iso_secs(item.get("started_at").and_then(Value::as_str).unwrap_or(""))?;
    let ended = parse_iso_secs(item.get("ended_at").and_then(Value::as_str).unwrap_or(""))?;
    if ended > started {
        Some(((ended - started) * 1000) as u64)
    } else {
        None
    }
}

fn notif_status_of(item: &Value) -> &'static str {
    let ty = item
        .get("notification_type")
        .and_then(Value::as_str)
        .unwrap_or("");
    for s in ["completed", "failed", "timed_out", "killed", "lost"] {
        if ty.ends_with(&format!(".{s}")) {
            return match s {
                "completed" => "completed",
                "failed" => "failed",
                "timed_out" => "timed_out",
                "killed" => "killed",
                _ => "lost",
            };
        }
    }
    match item.get("status").and_then(Value::as_str).unwrap_or("") {
        "completed" => "completed",
        "failed" => "failed",
        "timed_out" | "timed out" => "timed_out",
        "killed" => "killed",
        "lost" => "lost",
        _ => "info",
    }
}

fn notif_status_zh(status: &str) -> &'static str {
    match status {
        "completed" => "已完成",
        "failed" => "失败",
        "timed_out" => "超时",
        "killed" => "已终止",
        "lost" => "丢失",
        _ => "通知",
    }
}

fn notif_duration_text(ms: u64) -> String {
    if ms == 0 {
        "0s".to_string()
    } else if ms < 1000 {
        "<1s".to_string()
    } else {
        format_duration_ms(ms)
    }
}

fn split_notif_wall_time(body: &str) -> (Option<u64>, &str) {
    let nl = body.find('\n');
    let first = (match nl {
        Some(i) => &body[..i],
        None => body,
    })
    .trim();
    let lower = first.to_lowercase();
    let Some(rest) = lower.strip_prefix("wall time:") else {
        return (None, body);
    };
    let num = rest
        .trim()
        .trim_end_matches("seconds")
        .trim_end_matches("second")
        .trim();
    let Ok(secs) = num.parse::<f64>() else {
        return (None, body);
    };
    let ms = (secs * 1000.0).round();
    if !ms.is_finite() || ms < 0.0 {
        return (None, body);
    }
    (
        Some(ms as u64),
        match nl {
            Some(i) => &body[i + 1..],
            None => "",
        },
    )
}

fn notif_is_stock_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    let rest = t
        .strip_prefix("background process ")
        .or_else(|| t.strip_prefix("background agent "));
    matches!(
        rest,
        Some("completed" | "failed" | "timed_out" | "timed out" | "killed" | "lost")
    )
}

struct StockNotif {
    description: String,
    user_stopped: bool,
    wall_ms: Option<u64>,
}

fn parse_stock_notif(title: &str, body: &str, status: &str) -> Option<StockNotif> {
    if !notif_is_stock_title(title) {
        return None;
    }
    let (wall_ms, content) = split_notif_wall_time(body);
    if wall_ms.is_some() && content.trim().is_empty() {
        return None;
    }
    let first = content.lines().next().unwrap_or("").trim();
    let (head, _reason) = match first.split_once(". Reason: ") {
        Some((h, r)) => (h, Some(r.to_string())),
        None => (first.strip_suffix('.').unwrap_or(first), None),
    };
    let (mut description, parsed_status, user_stopped) =
        if let Some(w) = ["timed out", "completed", "failed", "lost"]
            .iter()
            .find(|w| head.ends_with(&format!(" {w}")))
        {
            let d = &head[..head.len() - w.len() - 1];
            if d.is_empty() {
                return None;
            }
            (
                d.to_string(),
                if *w == "timed out" { "timed_out" } else { w },
                false,
            )
        } else if let Some(idx) = head.rfind(" was stopped by user") {
            (head[..idx].to_string(), "killed", true)
        } else if let Some(idx) = head.rfind(" was stopped") {
            (head[..idx].to_string(), "killed", false)
        } else if first.ends_with('.') {
            let trimmed = first.strip_suffix('.').unwrap_or(first);
            let mut found: Option<(String, &'static str)> = None;
            for w in ["was killed", "timed out", "completed", "failed", "lost"] {
                let pat = format!(" {w}: ");
                if let Some(idx) = trimmed.find(&pat) {
                    if idx > 0 {
                        found = Some((
                            trimmed[..idx].to_string(),
                            match w {
                                "was killed" => "killed",
                                "timed out" => "timed_out",
                                other => match other {
                                    "completed" => "completed",
                                    "failed" => "failed",
                                    _ => "lost",
                                },
                            },
                        ));
                        break;
                    }
                }
            }
            match found {
                Some((d, s)) => (d, s, false),
                None => return None,
            }
        } else {
            return None;
        };
    if parsed_status != status {
        return None;
    }
    if description == "Background process" || description == "Background agent" {
        description = String::new();
    }
    Some(StockNotif {
        description,
        user_stopped,
        wall_ms,
    })
}

fn cron_field_int(s: &str, min: u64, max: u64) -> Option<u64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let v: u64 = s.parse().ok()?;
    if (min..=max).contains(&v) {
        Some(v)
    } else {
        None
    }
}

fn humanize_cron_schedule(cron: &str, recurring: bool) -> Option<String> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    if fields.len() != 5 {
        return None;
    }
    let (min_f, hour_f, dom_f, month_f, dow_f) = (fields[0], fields[1], fields[2], fields[3], fields[4]);
    let (hour_wild, dom_wild, month_wild, dow_wild) = (hour_f == "*", dom_f == "*", month_f == "*", dow_f == "*");
    if !recurring && (dom_wild || month_wild || !dow_wild) {
        return None;
    }
    if hour_wild && dom_wild && month_wild && dow_wild {
        if min_f == "*" {
            return Some(tr_fmt(initial_locale(), "每分钟", &[]));
        }
        if let Some(step) = min_f.strip_prefix("*/") {
            let n: u64 = step.parse().ok()?;
            if n == 1 {
                return Some(tr_fmt(initial_locale(), "每分钟", &[]));
            }
            return if n > 1 && n <= 59 && 60 % n == 0 {
                Some(tr_fmt_named(initial_locale(), "每 {n} 分钟", &[("n", (n).to_string())]))
            } else {
                None
            };
        }
        let minute = cron_field_int(min_f, 0, 59)?;
        return Some(tr_fmt_named(initial_locale(), "每小时第 {minute} 分钟", &[("minute", (minute).to_string())]));
    }
    let minute = cron_field_int(min_f, 0, 59)?;
    let hour = cron_field_int(hour_f, 0, 23)?;
    let time = format!("{hour:02}:{minute:02}");
    if dom_wild && month_wild {
        if dow_wild {
            return Some(tr_fmt_named(initial_locale(), "每天 {time}", &[("time", (time).to_string())]));
        }
        if dow_f == "1-5" {
            return Some(tr_fmt_named(initial_locale(), "工作日 {time}", &[("time", (time).to_string())]));
        }
        let dow = cron_field_int(dow_f, 0, 7)?;
        let dow_idx = (if dow == 7 { 0 } else { dow }) as usize;
        let day_name = match initial_locale() {
            Locale::En => ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][dow_idx],
            Locale::Zh => ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][dow_idx],
        };
        return Some(tr_fmt_named(initial_locale(), "每{day_name} {time}", &[("day_name", (day_name).to_string()), ("time", (time).to_string())]));
    }
    if dow_wild {
        let dom = cron_field_int(dom_f, 1, 31)?;
        if month_wild {
            return Some(tr_fmt_named(initial_locale(), "每月 {dom} 日 {time}", &[("dom", (dom).to_string()), ("time", (time).to_string())]));
        }
        let month = cron_field_int(month_f, 1, 12)?;
        let date = tr_fmt_named(initial_locale(), "{month}月{dom}日", &[("month", (month).to_string()), ("dom", (dom).to_string())]);
        return Some(if recurring {
            tr_fmt_named(initial_locale(), "每年 {date} {time}", &[("date", (date).to_string()), ("time", (time).to_string())])
        } else {
            format!("{date} {time}")
        });
    }
    None
}
