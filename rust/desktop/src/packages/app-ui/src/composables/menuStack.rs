//! Port of packages/app-ui/src/composables/menuStack.ts (registry state).

use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuSurfaceEntry<T> {
    pub token: u64,
    pub surface: T,
}

#[derive(Clone, Debug)]
pub struct MenuStack<T> {
    open_menu_count: u32,
    surfaces: Vec<MenuSurfaceEntry<T>>,
    external_tokens: HashSet<u64>,
    next_token: u64,
}

impl<T> Default for MenuStack<T> {
    fn default() -> Self {
        Self {
            open_menu_count: 0,
            surfaces: Vec::new(),
            external_tokens: HashSet::new(),
            next_token: 0,
        }
    }
}

pub fn is_menu_surface_element<T: PartialEq>(
    stack: &MenuStack<T>,
    target: Option<&T>,
    contains: impl Fn(&T, &T) -> bool,
) -> bool {
    stack.is_target_in_open_surface(target, contains)
}

pub fn track_menu_surface<T>(stack: &mut MenuStack<T>, surface: T) -> u64 {
    stack.register_menu_surface(surface)
}

impl<T> MenuStack<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_menu_count(&self) -> u32 {
        self.open_menu_count
    }

    pub fn any_menu_open(&self) -> bool {
        self.open_menu_count > 0
    }

    pub fn register_menu_surface(&mut self, surface: T) -> u64 {
        self.next_token += 1;
        let token = self.next_token;
        self.surfaces.push(MenuSurfaceEntry { token, surface });
        self.open_menu_count += 1;
        token
    }

    pub fn register_external_menu_surface(&mut self) -> u64 {
        self.next_token += 1;
        let token = self.next_token;
        self.external_tokens.insert(token);
        self.open_menu_count += 1;
        token
    }

    pub fn release_menu_surface(&mut self, token: u64) -> bool {
        if let Some(index) = self.surfaces.iter().position(|entry| entry.token == token) {
            self.surfaces.remove(index);
            self.open_menu_count = self.open_menu_count.saturating_sub(1);
            true
        } else {
            false
        }
    }

    pub fn release_external_menu_surface(&mut self, token: u64) -> bool {
        if self.external_tokens.remove(&token) {
            self.open_menu_count = self.open_menu_count.saturating_sub(1);
            true
        } else {
            false
        }
    }

    pub fn is_in_open_menu_surface(
        &self,
        target: Option<&T>,
        contains: impl Fn(&T, &T) -> bool,
    ) -> bool {
        let Some(target) = target else {
            return false;
        };
        self.surfaces
            .iter()
            .any(|entry| std::ptr::eq(&entry.surface, target) || contains(&entry.surface, target))
    }
}

impl<T: PartialEq> MenuStack<T> {
    pub fn release_token(&mut self, token: u64) -> bool {
        self.release_menu_surface(token) || self.release_external_menu_surface(token)
    }

    pub fn is_target_in_open_surface(
        &self,
        target: Option<&T>,
        contains: impl Fn(&T, &T) -> bool,
    ) -> bool {
        let Some(target) = target else {
            return false;
        };
        self.surfaces
            .iter()
            .any(|entry| &entry.surface == target || contains(&entry.surface, target))
    }
}

#[cfg(test)]
mod tests {
    use super::MenuStack;

    #[core::prelude::v1::test]
    fn tracks_open_count_and_containment() {
        let mut stack: MenuStack<&str> = MenuStack::new();
        assert!(!stack.any_menu_open());
        let token = stack.register_menu_surface("menu");
        assert_eq!(stack.open_menu_count(), 1);
        assert!(stack.is_in_open_menu_surface(Some(&"item"), |surface, target| {
            *surface == "menu" && *target == "item"
        }));
        assert!(stack.release_menu_surface(token));
        assert!(!stack.release_menu_surface(token));
        assert!(!stack.any_menu_open());
    }

    #[core::prelude::v1::test]
    fn external_surfaces_release_once_and_do_not_leak_negative_count() {
        let mut stack: MenuStack<u8> = MenuStack::new();
        let a = stack.register_external_menu_surface();
        let b = stack.register_external_menu_surface();
        assert_eq!(stack.open_menu_count(), 2);
        assert!(stack.release_token(a));
        assert!(!stack.release_token(a));
        assert!(stack.release_token(b));
        assert_eq!(stack.open_menu_count(), 0);
        assert!(!stack.release_external_menu_surface(999));
    }

    #[core::prelude::v1::test]
    fn checks_surface_identity_and_contains_callback() {
        let mut stack: MenuStack<u8> = MenuStack::new();
        let token = stack.register_menu_surface(1);
        assert!(stack.is_target_in_open_surface(Some(&1), |_, _| false));
        assert!(stack.is_target_in_open_surface(Some(&2), |surface, target| {
            *surface == 1 && *target == 2
        }));
        assert!(!stack.is_target_in_open_surface(Some(&3), |_, _| false));
        assert!(!stack.is_target_in_open_surface(None, |_, _| true));
        stack.release_token(token);
        assert!(!stack.is_target_in_open_surface(Some(&2), |_, _| true));
    }
}