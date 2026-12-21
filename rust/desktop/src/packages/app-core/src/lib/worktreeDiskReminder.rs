pub const WORKTREE_DISK_REMINDER_STEP_BYTES: f64 = 1024.0 * 1024.0 * 1024.0;
pub const WORKTREE_DISK_REMINDER_THRESHOLD_BYTES: f64 = 5.0 * WORKTREE_DISK_REMINDER_STEP_BYTES;

pub fn worktree_disk_reminder_level(total_size_bytes: Option<f64>) -> Option<i64> {
    let total_size_bytes = total_size_bytes?;
    if !total_size_bytes.is_finite() {
        return None;
    }
    if total_size_bytes < WORKTREE_DISK_REMINDER_THRESHOLD_BYTES {
        return Some(0);
    }
    Some((total_size_bytes / WORKTREE_DISK_REMINDER_STEP_BYTES).floor() as i64)
}

pub fn should_remind_worktree_disk(total_size_bytes: Option<f64>, last_reminded_level: i64) -> bool {
    match worktree_disk_reminder_level(total_size_bytes) {
        Some(level) => level > 0 && level > last_reminded_level,
        None => false,
    }
}

pub fn next_worktree_disk_reminded_level(
    total_size_bytes: Option<f64>,
    last_reminded_level: i64,
    reminded: bool,
) -> i64 {
    let Some(level) = worktree_disk_reminder_level(total_size_bytes) else {
        return last_reminded_level;
    };
    if level == 0 {
        return 0;
    }
    if reminded {
        level.max(last_reminded_level)
    } else {
        last_reminded_level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_threshold_levels_in_gib() {
        assert_eq!(worktree_disk_reminder_level(None), None);
        assert_eq!(worktree_disk_reminder_level(Some(f64::NAN)), None);
        assert_eq!(worktree_disk_reminder_level(Some(0.0)), Some(0));
        assert_eq!(worktree_disk_reminder_level(Some(WORKTREE_DISK_REMINDER_THRESHOLD_BYTES)), Some(5));
        assert_eq!(worktree_disk_reminder_level(Some(WORKTREE_DISK_REMINDER_STEP_BYTES * 7.9)), Some(7));
    }

    #[core::prelude::v1::test]
    fn reminds_only_when_level_advances() {
        let eight_gib = Some(WORKTREE_DISK_REMINDER_STEP_BYTES * 8.0);
        assert!(!should_remind_worktree_disk(Some(100.0), 0));
        assert!(should_remind_worktree_disk(eight_gib, 6));
        assert!(!should_remind_worktree_disk(eight_gib, 8));
        assert_eq!(next_worktree_disk_reminded_level(eight_gib, 6, true), 8);
        assert_eq!(next_worktree_disk_reminded_level(eight_gib, 6, false), 6);
        assert_eq!(next_worktree_disk_reminded_level(Some(1.0), 8, true), 0);
        assert_eq!(next_worktree_disk_reminded_level(None, 8, true), 8);
    }
}