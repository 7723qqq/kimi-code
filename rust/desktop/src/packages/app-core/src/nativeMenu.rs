//! Port of packages/app-core/src/nativeMenu.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/app-core/src/nativeMenu.ts";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMenuItemChoice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
        icon: Option<String>,
        id: String,
        label: String,
        value: String,
        options: Vec<NativeMenuItemChoice>,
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
        decrease_disabled: Option<bool>,
        increase_disabled: Option<bool>,
        reset_disabled: Option<bool>,
    },
    Item {
        favicon: Option<String>,
        id: String,
        label: String,
        icon: Option<String>,
        description: Option<String>,
        detail: Option<String>,
        tone: Option<String>,
        starred: Option<bool>,
        shortcut: Option<Vec<String>>,
        disabled: Option<bool>,
        selected: Option<bool>,
        danger: Option<bool>,
        keep_open: Option<bool>,
    },
}

impl NativeMenuItem {
    pub fn kind(&self) -> &'static str {
        match self {
            NativeMenuItem::Separator => "separator",
            NativeMenuItem::Section { .. } => "section",
            NativeMenuItem::Note { .. } => "note",
            NativeMenuItem::Choices { .. } => "choices",
            NativeMenuItem::Zoom { .. } => "zoom",
            NativeMenuItem::Item { .. } => "item",
        }
    }
}