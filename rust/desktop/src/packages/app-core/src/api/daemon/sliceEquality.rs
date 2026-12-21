//! Port of packages/app-core/src/api/daemon/sliceEquality.ts.

use std::collections::HashMap;

pub fn shallow_equal_record<T: PartialEq>(a: &HashMap<String, T>, b: &HashMap<String, T>) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().all(|(key, value)| match b.get(key) {
        Some(other) => value == other,
        None => false,
    })
}

pub fn shallow_equal_array<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).all(|(left, right)| left == right)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[core::prelude::v1::test]
    fn compares_records_shallowly() {
        let mut a = HashMap::new();
        a.insert("x".to_string(), 1);
        a.insert("y".to_string(), 2);
        let mut b = HashMap::new();
        b.insert("y".to_string(), 2);
        b.insert("x".to_string(), 1);
        assert!(shallow_equal_record(&a, &b));
        b.insert("x".to_string(), 3);
        assert!(!shallow_equal_record(&a, &b));
        b.remove("y");
        b.insert("x".to_string(), 1);
        assert!(!shallow_equal_record(&a, &b));
        assert!(shallow_equal_record(&HashMap::<String, i32>::new(), &HashMap::new()));
    }

    #[core::prelude::v1::test]
    fn compares_arrays_shallowly() {
        assert!(shallow_equal_array(&[1, 2, 3], &[1, 2, 3]));
        assert!(!shallow_equal_array(&[1, 2], &[1, 2, 3]));
        assert!(!shallow_equal_array(&[1, 2], &[2, 1]));
        let nan = f64::NAN;
        assert!(!shallow_equal_array(&[nan], &[nan]));
    }
}