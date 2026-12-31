use std::cell::RefCell;
use std::rc::Rc;

pub const MAX_STASHED_STATES: usize = 50;

pub type StashedStateDroppedListener = Rc<dyn Fn(&str, &dyn std::any::Any)>;

thread_local! {
    static STASHED_STATE_DROPPED_LISTENERS: RefCell<Vec<StashedStateDroppedListener>> = const { RefCell::new(Vec::new()) };
}

fn notify_stashed_state_dropped(session_id: &str, state: &dyn std::any::Any) {
    let listeners = STASHED_STATE_DROPPED_LISTENERS.with(|cell| cell.borrow().clone());
    for listener in listeners {
        listener(session_id, state);
    }
}

pub fn on_stashed_state_dropped(listener: StashedStateDroppedListener) -> Box<dyn Fn()> {
    STASHED_STATE_DROPPED_LISTENERS.with(|cell| cell.borrow_mut().push(listener.clone()));
    Box::new(move || {
        let index = STASHED_STATE_DROPPED_LISTENERS.with(|cell| {
            cell.borrow().iter().position(|item| Rc::ptr_eq(item, &listener))
        });
        if let Some(index) = index {
            STASHED_STATE_DROPPED_LISTENERS.with(|cell| {
                cell.borrow_mut().remove(index);
            });
        }
    })
}

#[derive(Debug)]
pub struct EditorStateCache<T> {
    entries: Vec<(String, T)>,
    max_states: usize,
}

impl<T: 'static> Default for EditorStateCache<T> {
    fn default() -> Self {
        Self::new(MAX_STASHED_STATES)
    }
}

impl<T: 'static> EditorStateCache<T> {
    pub fn new(max_states: usize) -> Self {
        Self { entries: Vec::new(), max_states }
    }

    pub fn stash(&mut self, session_id: &str, state: T) -> Option<(String, T)> {
        if let Some(index) = self.entries.iter().position(|(id, _)| id == session_id) {
            self.entries.remove(index);
        }
        self.entries.push((session_id.to_string(), state));
        if self.entries.len() > self.max_states {
            let evicted = self.entries.remove(0);
            notify_stashed_state_dropped(&evicted.0, &evicted.1);
            Some(evicted)
        } else {
            None
        }
    }

    pub fn take(&mut self, session_id: &str) -> Option<T> {
        let index = self.entries.iter().position(|(id, _)| id == session_id)?;
        Some(self.entries.remove(index).1)
    }

    pub fn discard(&mut self, session_id: &str) {
        let _ = self.take(session_id);
    }

    pub fn clear(&mut self) -> Vec<(String, T)> {
        let entries = std::mem::take(&mut self.entries);
        for (session_id, state) in &entries {
            notify_stashed_state_dropped(session_id, state);
        }
        entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub fn notify_state_dropped(session_id: &str, state: &dyn std::any::Any) {
    notify_stashed_state_dropped(session_id, state);
}

pub fn stash_editor_state<T: 'static>(
    cache: &mut EditorStateCache<T>,
    session_id: &str,
    state: T,
) -> Option<(String, T)> {
    cache.stash(session_id, state)
}

pub fn take_editor_state<T: 'static>(cache: &mut EditorStateCache<T>, session_id: &str) -> Option<T> {
    cache.take(session_id)
}

pub fn discard_stashed_editor_state<T: 'static>(cache: &mut EditorStateCache<T>, session_id: &str) {
    cache.discard(session_id);
}

pub fn clear_stashed_editor_states<T: 'static>(cache: &mut EditorStateCache<T>) -> Vec<(String, T)> {
    cache.clear()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reinserting_moves_session_to_newest_and_evicts_oldest() {
        let mut cache = EditorStateCache::new(2);
        assert!(cache.stash("a", 1).is_none());
        assert!(cache.stash("b", 2).is_none());
        assert!(cache.stash("a", 3).is_none());
        let evicted = cache.stash("c", 4);
        assert_eq!(evicted, Some(("b".to_string(), 2)));
        assert_eq!(cache.take("a"), Some(3));
        assert_eq!(cache.take("a"), None);
        assert_eq!(cache.take("c"), Some(4));
        assert!(cache.is_empty());
    }

    #[core::prelude::v1::test]
    fn clear_returns_all_states_in_fifo_order() {
        let mut cache = EditorStateCache::default();
        cache.stash("a", "one");
        cache.stash("b", "two");
        cache.discard("a");
        cache.stash("c", "three");
        assert_eq!(
            cache.clear(),
            vec![("b".to_string(), "two"), ("c".to_string(), "three")]
        );
        assert_eq!(MAX_STASHED_STATES, 50);
    }
}