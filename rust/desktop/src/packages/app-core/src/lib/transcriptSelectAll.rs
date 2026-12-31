#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectAllKeyEventLike {
    pub key: String,
    pub code: Option<String>,
    pub meta_key: bool,
    pub ctrl_key: bool,
    pub alt_key: bool,
    pub shift_key: bool,
    pub default_prevented: bool,
}

fn closest_region(in_region: bool) -> bool {
    in_region
}

fn is_editable_target(tag: &str, content_editable: bool) -> bool {
    content_editable || matches!(tag.to_ascii_lowercase().as_str(), "input" | "textarea" | "select")
}

fn select_contents_of(text: &str) -> (usize, usize) {
    (0, text.encode_utf16().count())
}

pub fn is_select_all_key_event(event: &SelectAllKeyEventLike, apple: bool) -> bool {
    let select_all_modifier = if apple {
        event.meta_key && !event.ctrl_key
    } else {
        event.ctrl_key && !event.meta_key
    };
    select_all_modifier
        && !event.alt_key
        && !event.shift_key
        && (event.code.as_deref() == Some("KeyA") || event.key.to_lowercase() == "a")
        && !event.default_prevented
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(key: &str, code: Option<&str>, meta: bool, ctrl: bool) -> SelectAllKeyEventLike {
        SelectAllKeyEventLike {
            key: key.to_string(),
            code: code.map(str::to_string),
            meta_key: meta,
            ctrl_key: ctrl,
            alt_key: false,
            shift_key: false,
            default_prevented: false,
        }
    }

    #[core::prelude::v1::test]
    fn matches_platform_specific_select_all_shortcut() {
        assert!(is_select_all_key_event(&event("a", None, true, false), true));
        assert!(!is_select_all_key_event(&event("a", None, true, true), true));
        assert!(is_select_all_key_event(&event("A", Some("KeyA"), false, true), false));
        assert!(!is_select_all_key_event(&event("a", None, true, false), false));
        let mut prevented = event("a", None, true, false);
        prevented.default_prevented = true;
        assert!(!is_select_all_key_event(&prevented, true));
        let mut shifted = event("a", None, true, false);
        shifted.shift_key = true;
        assert!(!is_select_all_key_event(&shifted, true));
    }
}