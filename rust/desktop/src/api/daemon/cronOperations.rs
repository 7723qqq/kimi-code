

fn batch_result_status(data: &Value, verb: &str) -> String {
    let succeeded = data.get("succeeded").and_then(Value::as_i64).unwrap_or(0);
    let failed = data.get("failed").and_then(Value::as_i64).unwrap_or(0);
    if failed > 0 {
        let first_err = data
            .get("results")
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().find_map(|r| r.get("error")))
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        tr_fmt_named(initial_locale(), "{verb} {succeeded} 个，失败 {failed} 个: {first_err}", &[("verb", (verb).to_string()), ("succeeded", (succeeded).to_string()), ("failed", (failed).to_string()), ("first_err", (first_err).to_string())])
    } else {
        tr_fmt_named(initial_locale(), "已{verb} {succeeded} 个会话", &[("verb", (verb).to_string()), ("succeeded", (succeeded).to_string())])
    }
}

fn parse_operation_rows(data: &Value) -> Vec<OperationRow> {
    data.get("operations")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| OperationRow {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    kind: o.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                    description: o
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_cron_rows(data: &Value) -> Vec<CronRow> {
    data.get("tasks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|t| CronRow {
                    id: t.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    cron: t.get("cron").and_then(Value::as_str).unwrap_or("").to_string(),
                    human_schedule: t
                        .get("human_schedule")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    prompt: t.get("prompt").and_then(Value::as_str).unwrap_or("").to_string(),
                    next_fire_at: t
                        .get("next_fire_at")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn fetch_cron_rows(http: &Http, session_id: &str) -> Result<Vec<CronRow>, String> {
    let data = http.request(
        "GET",
        &format!("/api/v1/sessions/{session_id}/cron"),
        None,
    )?;
    Ok(parse_cron_rows(&data))
}

fn fetch_operation_rows(http: &Http, session_id: &str) -> Result<Vec<OperationRow>, String> {
    let data = http.request(
        "GET",
        &format!("/api/v1/sessions/{session_id}/operations?limit=20"),
        None,
    )?;
    Ok(parse_operation_rows(&data))
}
fn batch_result_status(data: &Value, verb: &str) -> String {
    let succeeded = data.get("succeeded").and_then(Value::as_i64).unwrap_or(0);
    let failed = data.get("failed").and_then(Value::as_i64).unwrap_or(0);
    if failed > 0 {
        let first_err = data
            .get("results")
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().find_map(|r| r.get("error")))
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        tr_fmt_named(initial_locale(), "{verb} {succeeded} 个，失败 {failed} 个: {first_err}", &[("verb", (verb).to_string()), ("succeeded", (succeeded).to_string()), ("failed", (failed).to_string()), ("first_err", (first_err).to_string())])
    } else {
        tr_fmt_named(initial_locale(), "已{verb} {succeeded} 个会话", &[("verb", (verb).to_string()), ("succeeded", (succeeded).to_string())])
    }
}

fn parse_operation_rows(data: &Value) -> Vec<OperationRow> {
    data.get("operations")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| OperationRow {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    kind: o.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                    description: o
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_cron_rows(data: &Value) -> Vec<CronRow> {
    data.get("tasks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|t| CronRow {
                    id: t.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    cron: t.get("cron").and_then(Value::as_str).unwrap_or("").to_string(),
                    human_schedule: t
                        .get("human_schedule")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    prompt: t.get("prompt").and_then(Value::as_str).unwrap_or("").to_string(),
                    next_fire_at: t
                        .get("next_fire_at")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn fetch_cron_rows(http: &Http, session_id: &str) -> Result<Vec<CronRow>, String> {
    let data = http.request(
        "GET",
        &format!("/api/v1/sessions/{session_id}/cron"),
        None,
    )?;
    Ok(parse_cron_rows(&data))
}

fn fetch_operation_rows(http: &Http, session_id: &str) -> Result<Vec<OperationRow>, String> {
    let data = http.request(
        "GET",
        &format!("/api/v1/sessions/{session_id}/operations?limit=20"),
        None,
    )?;
    Ok(parse_operation_rows(&data))
}
