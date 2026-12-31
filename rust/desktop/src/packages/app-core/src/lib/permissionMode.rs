use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionMode {
    Manual,
    Auto,
    Yolo,
}

impl PermissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Auto => "auto",
            Self::Yolo => "yolo",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "auto" => Some(Self::Auto),
            "yolo" => Some(Self::Yolo),
            _ => None,
        }
    }
}

pub fn permission_mode_from_config(value: &serde_json::Value) -> Option<PermissionMode> {
    value.as_str().and_then(PermissionMode::parse)
}

pub fn load_sticky_permission(raw: Option<&str>) -> PermissionMode {
    raw.and_then(PermissionMode::parse).unwrap_or(PermissionMode::Manual)
}

pub fn save_sticky_permission(mode: PermissionMode) -> &'static str {
    mode.as_str()
}

pub fn load_sticky_permission_at(raw_at: Option<&str>, raw_permission: Option<&str>) -> f64 {
    if let Some(raw) = raw_at {
        if let Ok(n) = raw.trim().parse::<f64>() {
            if n.is_finite() && n > 0.0 {
                return n;
            }
        }
    }
    if raw_at.is_none() && raw_permission.is_some() {
        return 1.0;
    }
    0.0
}

pub fn save_sticky_permission_at(at: f64) -> String {
    at.to_string()
}

fn load_permission_map(raw: Option<&str>) -> BTreeMap<String, PermissionMode> {
    load_permission_by_session(raw)
}

fn save_permission_map(map: &BTreeMap<String, PermissionMode>) -> String {
    save_permission_by_session(map)
}

pub fn load_permission_by_session(raw: Option<&str>) -> BTreeMap<String, PermissionMode> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return BTreeMap::new();
    };
    let Some(object) = value.as_object() else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (id, value) in object {
        if let Some(mode) = permission_mode_from_config(value) {
            out.insert(id.clone(), mode);
        }
    }
    out
}

pub fn save_permission_by_session(map: &BTreeMap<String, PermissionMode>) -> String {
    let mut object = serde_json::Map::new();
    for (id, mode) in map {
        object.insert(id.clone(), serde_json::Value::String(mode.as_str().to_string()));
    }
    serde_json::Value::Object(object).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[core::prelude::v1::test]
    fn parses_modes_and_sticky_values() {
        assert_eq!(permission_mode_from_config(&serde_json::json!("yolo")), Some(PermissionMode::Yolo));
        assert_eq!(permission_mode_from_config(&serde_json::json!("bad")), None);
        assert_eq!(load_sticky_permission(None), PermissionMode::Manual);
        assert_eq!(load_sticky_permission(Some("auto")), PermissionMode::Auto);
        assert_eq!(load_sticky_permission_at(Some("123.5"), None), 123.5);
        assert_eq!(load_sticky_permission_at(Some("-1"), Some("auto")), 0.0);
        assert_eq!(load_sticky_permission_at(None, Some("auto")), 1.0);
        assert_eq!(load_sticky_permission_at(None, None), 0.0);
    }

    #[core::prelude::v1::test]
    fn round_trips_session_permission_map() {
        let mut map = BTreeMap::new();
        map.insert("s1".to_string(), PermissionMode::Auto);
        map.insert("s2".to_string(), PermissionMode::Yolo);
        let raw = save_permission_by_session(&map);
        assert_eq!(load_permission_by_session(Some(&raw)), map);
        let parsed = load_permission_by_session(Some(r#"{"a":"manual","b":"nope","c":1}"#));
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed.get("a"), Some(&PermissionMode::Manual));
        assert!(load_permission_by_session(Some("[]")).is_empty());
        assert!(load_permission_by_session(None).is_empty());
    }
}