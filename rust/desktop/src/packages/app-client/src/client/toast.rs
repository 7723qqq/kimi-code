#[derive(Debug, Clone, PartialEq)]
pub struct ToastOptionsLite {
    pub mode: Option<String>,
    pub position: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToastEvent {
    pub kind: String,
    pub options: Option<ToastOptionsLite>,
    pub key: Option<u64>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ToastHubState {
    replace_revisions: std::collections::HashMap<String, u64>,
    next_replace_revision: u64,
    last_toast_key: u64,
}

impl ToastHubState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn next_toast_key(&mut self) -> u64 {
        self.last_toast_key += 1;
        self.last_toast_key
    }

    pub fn toast_replace_revision(&self, position: &str) -> u64 {
        self.replace_revisions.get(position).copied().unwrap_or(0)
    }

    pub fn toast(&mut self, options: ToastOptionsLite, key: Option<u64>) -> ToastEvent {
        let mode = options.mode.as_deref().unwrap_or("stack");
        if mode == "replace" {
            let position = options.position.clone().unwrap_or_else(|| "top-center".to_string());
            self.next_replace_revision += 1;
            self.replace_revisions.insert(position, self.next_replace_revision);
        }
        ToastEvent { kind: "show".to_string(), options: Some(options), key }
    }

    pub fn dismiss_toast_by_key(&self, key: u64) -> ToastEvent {
        ToastEvent { kind: "dismiss".to_string(), options: None, key: Some(key) }
    }
}

pub struct KimiToastHost {
    pub state: ToastHubState,
    pub mounted: bool,
    listeners: Vec<Box<dyn Fn(&ToastEvent)>>,
}

impl Default for KimiToastHost {
    fn default() -> Self {
        Self::new()
    }
}

impl KimiToastHost {
    pub fn new() -> Self {
        Self {
            state: ToastHubState::new(),
            mounted: false,
            listeners: Vec::new(),
        }
    }

    pub fn mount_host(&mut self) -> bool {
        if self.mounted {
            return false;
        }
        self.mounted = true;
        true
    }

    pub fn on_toast(&mut self, listener: impl Fn(&ToastEvent) + 'static) {
        self.listeners.push(Box::new(listener));
    }

    pub fn emit(&mut self, event: &ToastEvent) {
        let _ = self.mount_host();
        for listener in &self.listeners {
            listener(event);
        }
    }
}

pub fn create_kimi_toast() -> KimiToastHost {
    let mut host = KimiToastHost::new();
    let _ = host.mount_host();
    host
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn increments_keys_and_replace_revisions_only_for_replace_mode() {
        let mut hub = ToastHubState::new();
        assert_eq!(hub.next_toast_key(), 1);
        assert_eq!(hub.next_toast_key(), 2);
        let stacked = hub.toast(ToastOptionsLite { mode: None, position: None }, Some(1));
        assert_eq!(stacked.kind, "show");
        assert_eq!(hub.toast_replace_revision("top-center"), 0);
        hub.toast(
            ToastOptionsLite { mode: Some("replace".to_string()), position: None },
            Some(2),
        );
        assert_eq!(hub.toast_replace_revision("top-center"), 1);
        hub.toast(
            ToastOptionsLite { mode: Some("replace".to_string()), position: Some("bottom".to_string()) },
            Some(3),
        );
        assert_eq!(hub.toast_replace_revision("top-center"), 1);
        assert_eq!(hub.toast_replace_revision("bottom"), 2);
        assert_eq!(hub.dismiss_toast_by_key(2).kind, "dismiss");
    }
}