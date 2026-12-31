//! Port of `apps/desktop/src/renderer/composables/terminalInstances.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/terminalInstances.ts";
pub const TS_LINES: usize = 48;

pub type Owner = u64;

pub trait TerminalOps: Send {
    fn element_contains(&self, target: &str) -> bool;
    fn select_all(&mut self);
}

pub type SharedTerminalInstance = Arc<Mutex<Box<dyn TerminalOps + Send>>>;

struct Entry {
    instance: SharedTerminalInstance,
    owner: Option<Owner>,
}

struct Registry {
    instances: HashMap<String, Entry>,
    moving: HashSet<String>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Registry { instances: HashMap::new(), moving: HashSet::new() }))
}

pub fn select_all_terminal_in(target: &str) -> bool {
    let instances: Vec<SharedTerminalInstance> = {
        let reg = registry().lock().unwrap();
        reg.instances.values().map(|e| e.instance.clone()).collect()
    };
    for instance in instances {
        let mut guard = instance.lock().unwrap();
        if guard.element_contains(target) {
            guard.select_all();
            return true;
        }
    }
    false
}

pub fn prepare_terminal_instance(id: &str, instance: SharedTerminalInstance, owner: Owner) {
    register_terminal_instance(id, instance, owner);
    mark_terminal_instance_moving(id);
}

pub fn take_prepared_terminal(id: &str, owner: Owner) -> Option<SharedTerminalInstance> {
    adopt_terminal_instance(id, owner)
}

pub fn register_terminal_instance(id: &str, instance: SharedTerminalInstance, owner: Owner) {
    registry().lock().unwrap().instances.insert(id.to_string(), Entry { instance, owner: Some(owner) });
}

pub fn mark_terminal_instance_moving(id: &str) {
    registry().lock().unwrap().moving.insert(id.to_string());
}

pub fn adopt_terminal_instance(id: &str, owner: Owner) -> Option<SharedTerminalInstance> {
    let mut reg = registry().lock().unwrap();
    if !reg.moving.remove(id) {
        return None;
    }
    let entry = reg.instances.get_mut(id)?;
    entry.owner = Some(owner);
    Some(entry.instance.clone())
}

pub fn release_terminal_instance(id: &str, owner: Owner) -> bool {
    let mut reg = registry().lock().unwrap();
    let moving = reg.moving.contains(id);
    let Some(entry) = reg.instances.get_mut(id) else { return false };
    if entry.owner != Some(owner) {
        return false;
    }
    if moving {
        entry.owner = None;
        return false;
    }
    reg.instances.remove(id);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mock {
        selected: Arc<Mutex<usize>>,
    }
    impl TerminalOps for Mock {
        fn element_contains(&self, target: &str) -> bool { target == "el" }
        fn select_all(&mut self) { *self.selected.lock().unwrap() += 1; }
    }

    #[core::prelude::v1::test]
    fn registers_adopts_releases_and_selects() {
        let selected = Arc::new(Mutex::new(0));
        let inst: SharedTerminalInstance = Arc::new(Mutex::new(Box::new(Mock { selected: selected.clone() })));
        register_terminal_instance("t1", inst.clone(), 1);
        assert!(select_all_terminal_in("el"));
        assert!(!select_all_terminal_in("other"));
        assert_eq!(*selected.lock().unwrap(), 1);
        assert!(adopt_terminal_instance("t1", 2).is_none());
        mark_terminal_instance_moving("t1");
        assert!(adopt_terminal_instance("t1", 2).is_some());
        assert!(!release_terminal_instance("t1", 1));
        assert!(release_terminal_instance("t1", 2));
        assert!(adopt_terminal_instance("t1", 2).is_none());
    }
}