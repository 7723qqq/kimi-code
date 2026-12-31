//! Port of `apps/desktop/src/renderer/components/browser-overlay/AnnotationDetails.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/AnnotationDetails.vue";
pub const TS_LINES: usize = 109;

pub const TS_FUNCTIONS: &[&str] = &["classGroups", "semantics", "data", "relativeTime", "rounded"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub details: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassGroup {
    pub label: String,
    pub values: Vec<String>,
}

pub fn annotation_detail_label(labels: &Value, key: &str) -> String {
    labels.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn annotation_class_groups(labels: &Value, class_attr: &str) -> Vec<ClassGroup> {
    let classes: Vec<&str> = class_attr.split_whitespace().filter(|value| !value.is_empty()).collect();
    let mut groups: Vec<ClassGroup> = Vec::new();
    for name in classes {
        let prefix = name
            .rfind(':')
            .map(|index| &name[..index])
            .unwrap_or("");
        let tokens: Vec<&str> = prefix.split(':').filter(|part| !part.is_empty()).collect();
        let category = if tokens.iter().any(|token| ["sm", "md", "lg", "xl", "2xl"].contains(token)) {
            annotation_detail_label(labels, "responsive")
        } else if tokens.iter().any(|token| ["dark", "light"].contains(token)) {
            annotation_detail_label(labels, "theme")
        } else if tokens.iter().any(|token| {
            [
                "hover",
                "focus",
                "focus-visible",
                "active",
                "disabled",
                "group-hover",
                "peer-checked",
            ]
            .contains(token)
        }) {
            annotation_detail_label(labels, "interaction")
        } else {
            annotation_detail_label(labels, "base")
        };
        if let Some(group) = groups.iter_mut().find(|group| group.label == category) {
            group.values.push(name.to_string());
        } else {
            groups.push(ClassGroup {
                label: category,
                values: vec![name.to_string()],
            });
        }
    }
    groups
}

pub fn annotation_data_attributes(attributes: &Value) -> Vec<(String, String)> {
    let Some(object) = attributes.as_object() else {
        return Vec::new();
    };
    object
        .iter()
        .filter(|(key, _)| key.starts_with("data-"))
        .filter_map(|(key, value)| value.as_str().map(|text| (key.clone(), text.to_string())))
        .collect()
}

pub fn annotation_semantics(
    attributes: &Value,
    role: Option<&str>,
    accessible_name: Option<&str>,
    text: Option<&str>,
) -> Vec<(String, String, bool)> {
    let mut rows = Vec::new();
    if let Some(role) = role.filter(|value| !value.is_empty()) {
        rows.push(("role".to_string(), role.to_string(), true));
    }
    if let Some(name) = accessible_name.filter(|value| !value.is_empty()) {
        rows.push(("name".to_string(), name.to_string(), false));
    }
    if let Some(text) = text.filter(|value| !value.is_empty()) {
        rows.push(("text".to_string(), text.to_string(), false));
    }
    if let Some(object) = attributes.as_object() {
        for (key, value) in object {
            if ["id", "class"].contains(&key.as_str()) || key.starts_with("data-") {
                continue;
            }
            let text = value.as_str().unwrap_or("");
            let stored = if ["disabled", "readonly"].contains(&key.as_str()) {
                "true".to_string()
            } else {
                text.to_string()
            };
            if stored.is_empty() {
                continue;
            }
            rows.push((key.clone(), stored, !["alt", "placeholder"].contains(&key.as_str())));
        }
    }
    rows
}

pub fn annotation_relative_time(now_ms: f64, captured_at: &str) -> String {
    let captured_ms = parse_capture_time_ms(captured_at);
    let seconds = ((now_ms - captured_ms) / 1000.0).round().max(0.0);
    if !seconds.is_finite() {
        return String::new();
    }
    if seconds < 60.0 {
        format!("{}s", seconds as i64)
    } else if seconds < 3600.0 {
        format!("{}m", (seconds / 60.0).floor() as i64)
    } else if seconds < 86400.0 {
        format!("{}h", (seconds / 3600.0).floor() as i64)
    } else {
        format!("{}d", (seconds / 86400.0).floor() as i64)
    }
}

fn parse_capture_time_ms(value: &str) -> f64 {
    let trimmed = value.trim();
    if let Ok(ms) = trimmed.parse::<f64>() {
        return ms;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 20 && bytes[4] == b'-' && bytes[7] == b'-' && bytes[10] == b'T' {
        let year: i64 = trimmed[0..4].parse().unwrap_or(1970);
        let month: i64 = trimmed[5..7].parse().unwrap_or(1);
        let day: i64 = trimmed[8..10].parse().unwrap_or(1);
        let hour: i64 = trimmed[11..13].parse().unwrap_or(0);
        let minute: i64 = trimmed[14..16].parse().unwrap_or(0);
        let second: i64 = trimmed[17..19].parse().unwrap_or(0);
        let millis: i64 = if trimmed.len() > 20 && trimmed.as_bytes()[19] == b'.' {
            let rest = &trimmed[20..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            let padded = format!("{:0<3}", digits.chars().take(3).collect::<String>());
            padded.parse().unwrap_or(0)
        } else {
            0
        };
        // Howard Hinnant's days_from_civil.
        let y = if month <= 2 { year - 1 } else { year };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = if month > 2 { month - 3 } else { month + 9 };
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146097 + doe - 719468;
        let seconds = days * 86400 + hour * 3600 + minute * 60 + second;
        return (seconds * 1000 + millis) as f64;
    }
    f64::NAN
}

pub fn annotation_rounded(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded.fract() == 0.0 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded}")
    }
}

pub fn annotation_details_el(th: Theme, details: &Value, read_only: bool, cx: &mut Context<Desktop>) -> AnyElement {
    let labels = details.get("labels").cloned().unwrap_or(Value::Null);
    let capture = details.get("capture").cloned().unwrap_or(Value::Null);
    let target = capture.get("target").cloned().unwrap_or(Value::Null);
    let is_element = target.get("kind").and_then(Value::as_str) == Some("element");
    let attributes = target.get("attributes").cloned().unwrap_or(Value::Null);
    let mut col = div().id("annotation-details").flex().flex_col().gap_1();
    if let Some(id) = attributes.get("id").and_then(Value::as_str).filter(|v| !v.is_empty()) {
        col = col.child(property_row(th, "ID", id, true));
    }
    let class_attr = attributes.get("class").and_then(Value::as_str).unwrap_or("");
    let class_groups = annotation_class_groups(&labels, class_attr);
    if !class_groups.is_empty() {
        let mut class_box = div().flex().flex_col().gap_1().py(px(4.));
        class_box = class_box.child(
            div()
                .text_size(px(11.))
                .text_color(th.muted)
                .child(annotation_detail_label(&labels, "classes")),
        );
        let mut shown = 0usize;
        for group in &class_groups {
            for name in &group.values {
                if shown >= 6 {
                    break;
                }
                shown += 1;
                let copy_name = name.clone();
                let mut pill = div()
                    .id(format!("annotation-class-{shown}"))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .px(px(4.))
                    .rounded(px(4.))
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.sunken)
                    .text_size(px(11.))
                    .text_color(th.text)
                    .child(name.clone())
                    .child(
                        div()
                            .id(format!("annotation-class-copy-{shown}"))
                            .cursor_pointer()
                            .text_color(th.muted)
                            .child("⧉")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |_this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy_name.clone()));
                                }),
                            ),
                    );
                if !read_only {
                    let insert_name = name.clone();
                    pill = pill.child(
                        div()
                            .id(format!("annotation-class-insert-{shown}"))
                            .cursor_pointer()
                            .text_color(th.muted)
                            .child("+")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, w, cx| {
                                    cx.stop_propagation();
                                    let input = this.input.clone();
                                    let current = input.read(cx).value().to_string();
                                    let next = format!("{current}{insert_name}");
                                    input.update(cx, |state, cx| state.set_value(&next, w, cx));
                                }),
                            ),
                    );
                }
                class_box = class_box.child(pill);
            }
        }
        col = col.child(class_box);
    }
    if is_element {
        let geometry = target.get("locator").cloned().unwrap_or(Value::Null);
        let definition = annotation_detail_label(&labels, "geometry");
        col = col.child(
            div()
                .border_t(px(1.))
                .border_color(th.line)
                .py(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.muted)
                .child(definition),
        );
        for (key, label) in [("selector", "Selector"), ("xpath", "XPath")] {
            if let Some(value) = geometry.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()) {
                col = col.child(property_row(th, label, value, true));
            }
        }
    }
    let bounds = target.get("bounds").cloned().unwrap_or(Value::Null);
    let size = annotation_detail_label(&labels, "size");
    let position = annotation_detail_label(&labels, "position");
    let width = bounds.get("width").and_then(Value::as_f64).unwrap_or(0.0);
    let height = bounds.get("height").and_then(Value::as_f64).unwrap_or(0.0);
    let x = bounds.get("x").and_then(Value::as_f64).unwrap_or(0.0);
    let y = bounds.get("y").and_then(Value::as_f64).unwrap_or(0.0);
    col = col.child(property_row(
        th,
        &size,
        &format!("{} × {}", annotation_rounded(width), annotation_rounded(height)),
        false,
    ));
    col = col.child(property_row(
        th,
        &position,
        &format!("X {} Y {}", annotation_rounded(x), annotation_rounded(y)),
        false,
    ));
    let role = target.get("role").and_then(Value::as_str);
    let accessible_name = target.get("accessibleName").and_then(Value::as_str);
    let text = target.get("text").and_then(Value::as_str);
    let semantics = annotation_semantics(&attributes, role, accessible_name, text);
    if !semantics.is_empty() {
        col = col.child(
            div()
                .border_t(px(1.))
                .border_color(th.line)
                .py(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.muted)
                .child(annotation_detail_label(&labels, "semantics")),
        );
        for (key, value, _code) in semantics {
            col = col.child(property_row(th, &key, &value, true));
        }
    }
    let data = annotation_data_attributes(&attributes);
    if !data.is_empty() {
        let title = annotation_detail_label(&labels, "data");
        let count = data.len();
        let item_label = if count == 1 {
            annotation_detail_label(&labels, "item")
        } else {
            annotation_detail_label(&labels, "items")
        };
        col = col.child(
            div()
                .border_t(px(1.))
                .border_color(th.line)
                .py(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.muted)
                .child(format!("{title} · {count} {item_label}")),
        );
        for (key, value) in data {
            col = col.child(property_row(th, &key, &value, true));
        }
    }
    if let Some(captured_at) = capture.get("capturedAt").and_then(Value::as_str) {
        let source = annotation_detail_label(&labels, "source");
        let relative = annotation_relative_time(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as f64)
                .unwrap_or(0.0),
            captured_at,
        );
        col = col.child(
            div()
                .border_t(px(1.))
                .border_color(th.line)
                .py(px(4.))
                .flex()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.muted)
                .child(source)
                .child(relative),
        );
    }
    col.into_any_element()
}

fn property_row(th: Theme, key: &str, value: &str, code: bool) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .gap_3()
        .py(px(2.))
        .items_baseline()
        .child(
            div()
                .w(px(72.))
                .flex_none()
                .text_size(px(11.))
                .text_color(th.muted)
                .child(key.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(th.text)
                .when(code, |d| d.font_family("monospace"))
                .child(value.to_string()),
        )
        .into_any_element()
}

fn copy(value: &str, copied_label: &str, failed_label: &str, write: &mut dyn FnMut(&str) -> bool) -> String {
    if write(value) { copied_label.to_string() } else { failed_label.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn groups_classes_and_extracts_semantics() {
        let labels = json!({
            "base": "Base",
            "responsive": "Responsive",
            "theme": "Theme",
            "interaction": "Interaction"
        });
        let groups = annotation_class_groups(
            &labels,
            "btn text-sm md:text-lg dark:bg-black hover:opacity-50",
        );
        assert!(groups.iter().any(|g| g.label == "Responsive" && g.values.contains(&"md:text-lg".to_string())));
        assert!(groups.iter().any(|g| g.label == "Theme" && g.values.contains(&"dark:bg-black".to_string())));
        assert!(groups.iter().any(|g| g.label == "Interaction" && g.values.contains(&"hover:opacity-50".to_string())));
        assert!(groups.iter().any(|g| g.label == "Base" && g.values.contains(&"btn".to_string())));

        let attrs = json!({
            "id": "button-1",
            "class": "btn",
            "data-testid": "go",
            "placeholder": "Search",
            "disabled": ""
        });
        let rows = annotation_semantics(&attrs, Some("button"), Some("Go"), Some("Go now"));
        assert!(rows.iter().any(|(k, v, code)| k == "role" && v == "button" && *code));
        assert!(rows.iter().any(|(k, v, _)| k == "placeholder" && v == "Search"));
        assert!(rows.iter().any(|(k, v, code)| k == "disabled" && v == "true" && *code));
        assert!(!rows.iter().any(|(k, _, _)| k == "id" || k == "class" || k == "data-testid"));
        let data = annotation_data_attributes(&attrs);
        assert_eq!(data, vec![("data-testid".to_string(), "go".to_string())]);
    }

    #[core::prelude::v1::test]
    fn formats_relative_time_and_rounded_numbers() {
        assert_eq!(annotation_rounded(2.005), "2.01");
        assert_eq!(annotation_rounded(3.0), "3");
        let base = parse_capture_time_ms("2026-01-01T00:00:00.000Z");
        assert!(base.is_finite());
        let later = annotation_relative_time(base + 90_000.0, "2026-01-01T00:00:00.000Z");
        assert_eq!(later, "1m");
    }
}
