#[derive(Debug, Default)]
pub struct DialogStack<Id: Eq + Clone> {
    stack: Vec<Id>,
    topmost: Vec<Id>,
    open_dialog_count: usize,
}

impl<Id: Eq + Clone> DialogStack<Id> {
    pub fn new() -> Self {
        Self { stack: Vec::new(), topmost: Vec::new(), open_dialog_count: 0 }
    }

    pub fn push_dialog(&mut self, id: Id) {
        self.push_dialog_with_priority(id, false);
    }

    pub fn push_dialog_with_priority(&mut self, id: Id, topmost: bool) {
        if topmost {
            if !self.topmost.contains(&id) { self.topmost.push(id.clone()); }
            self.stack.push(id);
        } else {
            let index = self.stack.iter().position(|entry| self.topmost.contains(entry)).unwrap_or(self.stack.len());
            self.stack.insert(index, id);
        }
        self.open_dialog_count += 1;
    }

    pub fn remove_dialog(&mut self, id: &Id) {
        let Some(index) = self.stack.iter().rposition(|entry| entry == id) else {
            return;
        };
        self.stack.remove(index);
        if !self.stack.contains(id) { self.topmost.retain(|entry| entry != id); }
        self.open_dialog_count = self.open_dialog_count.saturating_sub(1);
    }

    pub fn top_dialog_id(&self) -> Option<&Id> {
        self.stack.last()
    }

    pub fn open_dialog_count(&self) -> usize {
        self.open_dialog_count
    }
}

#[cfg(test)]
mod tests {
    use super::DialogStack;

    #[core::prelude::v1::test]
    fn tracks_lifo_top_and_removes_last_matching_dialog() {
        let mut stack = DialogStack::new();
        stack.push_dialog("a");
        stack.push_dialog("b");
        stack.push_dialog("a");
        assert_eq!(stack.top_dialog_id(), Some(&"a"));
        assert_eq!(stack.open_dialog_count(), 3);
        stack.remove_dialog(&"a");
        assert_eq!(stack.top_dialog_id(), Some(&"b"));
        assert_eq!(stack.open_dialog_count(), 2);
        stack.remove_dialog(&"missing");
        assert_eq!(stack.open_dialog_count(), 2);
        stack.remove_dialog(&"b");
        stack.remove_dialog(&"a");
        assert_eq!(stack.top_dialog_id(), None);
        assert_eq!(stack.open_dialog_count(), 0);
    }
}