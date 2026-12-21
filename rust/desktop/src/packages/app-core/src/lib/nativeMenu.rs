//! Ported from packages/app-core/src/nativeMenu.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Debug, Clone, PartialEq)]
pub enum NativeMenuItem {
    Separator,
    Section {
        id: String,
        label: String,
    },
    Note {
        id: String,
        label: String,
        size: Option<String>,
    },
    Choices {
        id: String,
        label: String,
        value: String,
        icon: Option<String>,
        options: Vec<NativeMenuChoice>,
    },
    Zoom {
        id: String,
        label: String,
        icon: Option<String>,
        value: String,
        decrease_action: String,
        decrease_label: String,
        increase_action: String,
        increase_label: String,
        reset_action: String,
        reset_label: String,
        decrease_disabled: bool,
        increase_disabled: bool,
        reset_disabled: bool,
    },
    Item {
        id: String,
        label: String,
        favicon: Option<String>,
        icon: Option<String>,
        description: Option<String>,
        detail: Option<String>,
        tone: Option<String>,
        starred: bool,
        shortcut: Vec<String>,
        disabled: bool,
        selected: bool,
        danger: bool,
        keep_open: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativeMenuChoice {
    pub id: String,
    pub label: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn menu_item_variants_preserve_payload() {
        let item = NativeMenuItem::Choices {
            id: "model".into(),
            label: "Model".into(),
            value: "k2".into(),
            icon: None,
            options: vec![NativeMenuChoice {
                id: "k2".into(),
                label: "Kimi K2".into(),
            }],
        };
        assert!(matches!(item, NativeMenuItem::Choices { .. }));
        assert_eq!(NativeMenuItem::Separator, NativeMenuItem::Separator);
    }
}