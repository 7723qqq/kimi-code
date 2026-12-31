#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ViewportDismissRegistry {
    installed: bool,
    subscribers: Vec<u64>,
    next_id: u64,
}

impl ViewportDismissRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn install(&mut self) {
        if self.installed {
            return;
        }
        self.installed = true;
    }

    fn uninstall(&mut self) {
        if !self.installed {
            return;
        }
        self.installed = false;
    }

    pub fn notify(&self) -> usize {
        self.notify_count()
    }

    pub fn subscribe_viewport_change(&mut self) -> u64 {
        let id = self.subscribe();
        self.install();
        id
    }

    pub fn subscribe(&mut self) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.subscribers.push(id);
        if !self.installed {
            self.installed = true;
        }
        id
    }

    pub fn unsubscribe(&mut self, id: u64) {
        if let Some(index) = self.subscribers.iter().position(|subscriber| *subscriber == id) {
            self.subscribers.remove(index);
        }
        if self.subscribers.is_empty() {
            self.installed = false;
        }
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    pub fn subscriber_count(&self) -> usize {
        self.subscribers.len()
    }

    pub fn notify_count(&self) -> usize {
        if self.installed { self.subscribers.len() } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::ViewportDismissRegistry;

    #[core::prelude::v1::test]
    fn installs_on_first_subscriber_and_uninstalls_when_empty() {
        let mut registry = ViewportDismissRegistry::new();
        assert!(!registry.is_installed());
        let a = registry.subscribe();
        let b = registry.subscribe();
        assert!(registry.is_installed());
        assert_eq!(registry.notify_count(), 2);
        registry.unsubscribe(a);
        assert!(registry.is_installed());
        assert_eq!(registry.subscriber_count(), 1);
        registry.unsubscribe(b);
        assert!(!registry.is_installed());
        assert_eq!(registry.notify_count(), 0);
        registry.unsubscribe(999);
        assert_eq!(registry.subscriber_count(), 0);
    }
}