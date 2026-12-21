pub fn menu_navigation_index(key: &str, shift_key: bool, index: isize, count: isize) -> Option<isize> {
    if !matches!(key, "ArrowDown" | "ArrowUp" | "Home" | "End" | "Tab") {
        return None;
    }
    if count == 0 {
        return Some(-1);
    }
    if key == "Home" {
        return Some(0);
    }
    if key == "End" {
        return Some(count - 1);
    }
    let direction: isize = if key == "ArrowUp" || (key == "Tab" && shift_key) { -1 } else { 1 };
    if index < 0 {
        return Some(if direction == -1 { count - 1 } else { 0 });
    }
    Some((index + direction + count).rem_euclid(count))
}

pub trait MenuFocusableContainer {
    fn active_item_index(&self) -> isize;
    fn item_count(&self) -> isize;
    fn focus_item(&self, index: usize);
}

pub fn focus_menu_container_item(
    container: Option<&dyn MenuFocusableContainer>,
    key: &str,
    shift_key: bool,
) -> bool {
    let Some(container) = container else {
        return false;
    };
    let next = menu_navigation_index(key, shift_key, container.active_item_index(), container.item_count());
    match next {
        Some(index) if index >= 0 => {
            container.focus_item(index as usize);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn wraps_arrow_and_tab_navigation() {
        assert_eq!(menu_navigation_index("ArrowDown", false, 2, 3), Some(0));
        assert_eq!(menu_navigation_index("ArrowUp", false, 0, 3), Some(2));
        assert_eq!(menu_navigation_index("Tab", true, 0, 3), Some(2));
        assert_eq!(menu_navigation_index("Tab", false, 2, 3), Some(0));
        assert_eq!(menu_navigation_index("Home", false, 2, 3), Some(0));
        assert_eq!(menu_navigation_index("End", false, 0, 3), Some(2));
        assert_eq!(menu_navigation_index("ArrowDown", false, -1, 3), Some(0));
        assert_eq!(menu_navigation_index("ArrowUp", false, -1, 3), Some(2));
        assert_eq!(menu_navigation_index("ArrowDown", false, 0, 0), Some(-1));
        assert_eq!(menu_navigation_index("Escape", false, 0, 3), None);
    }

    struct FakeMenu {
        active: isize,
        count: isize,
        focused: std::cell::Cell<isize>,
    }

    impl MenuFocusableContainer for FakeMenu {
        fn active_item_index(&self) -> isize {
            self.active
        }
        fn item_count(&self) -> isize {
            self.count
        }
        fn focus_item(&self, index: usize) {
            self.focused.set(index as isize);
        }
    }

    #[core::prelude::v1::test]
    fn focuses_next_item_or_returns_false() {
        let menu = FakeMenu { active: 0, count: 2, focused: std::cell::Cell::new(-1) };
        assert!(focus_menu_container_item(Some(&menu), "ArrowDown", false));
        assert_eq!(menu.focused.get(), 1);
        assert!(!focus_menu_container_item(Some(&menu), "Escape", false));
        assert!(!focus_menu_container_item(None, "ArrowDown", false));
        let empty = FakeMenu { active: 0, count: 0, focused: std::cell::Cell::new(-1) };
        assert!(!focus_menu_container_item(Some(&empty), "ArrowDown", false));
    }
}