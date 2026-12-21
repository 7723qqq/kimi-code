#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastVariant {
    Info,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLayout {
    Card,
    Bar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastMode {
    Stack,
    Replace,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToastAction {
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToastOptions {
    pub layout: Option<ToastLayout>,
    pub variant: Option<ToastVariant>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub details: Vec<serde_json::Value>,
    pub copy_link: Option<serde_json::Value>,
    pub actions: Vec<ToastAction>,
    pub duration: Option<f64>,
    pub position: Option<String>,
    pub mode: Option<ToastMode>,
    pub running: Option<bool>,
    pub dismiss_label: Option<String>,
}

impl Default for ToastOptions {
    fn default() -> Self {
        Self {
            layout: None,
            variant: None,
            title: None,
            message: None,
            details: Vec::new(),
            copy_link: None,
            actions: Vec::new(),
            duration: None,
            position: None,
            mode: None,
            running: None,
            dismiss_label: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_default_and_custom_toast_options() {
        let options = ToastOptions::default();
        assert!(options.title.is_none());
        assert!(options.actions.is_empty());
        let custom = ToastOptions {
            layout: Some(ToastLayout::Bar),
            variant: Some(ToastVariant::Danger),
            title: Some("Failed".to_string()),
            mode: Some(ToastMode::Replace),
            actions: vec![ToastAction { label: "Retry".to_string() }],
            ..ToastOptions::default()
        };
        assert_eq!(custom.variant, Some(ToastVariant::Danger));
        assert_eq!(custom.actions[0].label, "Retry");
    }
}