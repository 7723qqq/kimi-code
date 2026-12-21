pub fn shallow_equal_array<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x == y)
}

pub fn commit_pinned_order(current: &[String], next_order: Vec<String>) -> Option<Vec<String>> {
    if shallow_equal_array(current, &next_order) {
        return None;
    }
    Some(next_order)
}

pub fn remove_pinned_keys(current: &[String], keys: impl IntoIterator<Item = String>) -> Option<Vec<String>> {
    let stale: std::collections::HashSet<String> = keys.into_iter().collect();
    if stale.is_empty() {
        return None;
    }
    let next: Vec<String> = current
        .iter()
        .filter(|existing| !stale.contains(*existing))
        .cloned()
        .collect();
    commit_pinned_order(current, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn commits_only_changed_orders() {
        let current = vec!["a".to_string(), "b".to_string()];
        assert_eq!(commit_pinned_order(&current, vec!["a".to_string(), "b".to_string()]), None);
        assert_eq!(
            commit_pinned_order(&current, vec!["b".to_string(), "a".to_string()]),
            Some(vec!["b".to_string(), "a".to_string()])
        );
        assert!(shallow_equal_array(&[1, 2], &[1, 2]));
        assert!(!shallow_equal_array(&[1, 2], &[1, 3]));
    }

    #[core::prelude::v1::test]
    fn removes_stale_keys_and_skips_empty_or_unchanged() {
        let current = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(remove_pinned_keys(&current, Vec::<String>::new()), None);
        assert_eq!(remove_pinned_keys(&current, vec!["x".to_string()]), None);
        assert_eq!(
            remove_pinned_keys(&current, vec!["a".to_string(), "c".to_string()]),
            Some(vec!["b".to_string()])
        );
    }
}