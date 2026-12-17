// Thinking-level picker (renderer/components + app-core/lib/modelThinking.ts).

fn thinking_availability(caps: &[String], adaptive: bool, has_model: bool) -> &'static str {
    if !has_model {
        return "toggle";
    }
    if caps.iter().any(|c| c == "always_thinking") {
        return "always-on";
    }
    if caps.iter().any(|c| c == "thinking") || adaptive {
        return "toggle";
    }
    "unsupported"
}

fn thinking_segments(efforts: &[String], availability: &str) -> Vec<String> {
    if !efforts.is_empty() {
        if availability == "always-on" {
            return efforts.to_vec();
        }
        let mut out = vec!["off".to_string()];
        out.extend(efforts.iter().cloned());
        return out;
    }
    match availability {
        "always-on" => vec!["on".to_string()],
        "unsupported" => vec!["off".to_string()],
        _ => vec!["on".to_string(), "off".to_string()],
    }
}

fn thinking_default_level(
    efforts: &[String],
    default_effort: Option<&str>,
    availability: &str,
) -> String {
    if availability == "unsupported" {
        return "off".to_string();
    }
    if !efforts.is_empty() {
        if let Some(d) = default_effort {
            return d.to_string();
        }
        return efforts[efforts.len() / 2].clone();
    }
    "on".to_string()
}

fn effort_label(effort: &str) -> String {
    let mut chars = effort.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => effort.to_string(),
    }
}

fn commit_thinking_level(draft: &str, default_level: &str) -> String {
    if draft == "off" {
        "off".to_string()
    } else if draft == "on" {
        default_level.to_string()
    } else {
        draft.to_string()
    }
}
fn thinking_availability(caps: &[String], adaptive: bool, has_model: bool) -> &'static str {
    if !has_model {
        return "toggle";
    }
    if caps.iter().any(|c| c == "always_thinking") {
        return "always-on";
    }
    if caps.iter().any(|c| c == "thinking") || adaptive {
        return "toggle";
    }
    "unsupported"
}

fn thinking_segments(efforts: &[String], availability: &str) -> Vec<String> {
    if !efforts.is_empty() {
        if availability == "always-on" {
            return efforts.to_vec();
        }
        let mut out = vec!["off".to_string()];
        out.extend(efforts.iter().cloned());
        return out;
    }
    match availability {
        "always-on" => vec!["on".to_string()],
        "unsupported" => vec!["off".to_string()],
        _ => vec!["on".to_string(), "off".to_string()],
    }
}

fn thinking_default_level(
    efforts: &[String],
    default_effort: Option<&str>,
    availability: &str,
) -> String {
    if availability == "unsupported" {
        return "off".to_string();
    }
    if !efforts.is_empty() {
        if let Some(d) = default_effort {
            return d.to_string();
        }
        return efforts[efforts.len() / 2].clone();
    }
    "on".to_string()
}

fn effort_label(effort: &str) -> String {
    let mut chars = effort.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => effort.to_string(),
    }
}

fn commit_thinking_level(draft: &str, default_level: &str) -> String {
    if draft == "off" {
        "off".to_string()
    } else if draft == "on" {
        default_level.to_string()
    } else {
        draft.to_string()
    }
}
