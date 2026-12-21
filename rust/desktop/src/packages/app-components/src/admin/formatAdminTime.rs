//! Port of packages/app-components/src/admin/formatAdminTime.ts.

use crate::packages::app_core::src::lib::format_zoned_date_time::local_civil_from_unix_secs;

pub fn format_admin_time(ms: f64) -> String {
    let secs = (ms / 1000.0).floor() as i64;
    let (year, month, day, hour, minute) = local_civil_from_unix_secs(secs);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

pub fn format_admin_time_compact(ms: f64) -> String {
    let secs = (ms / 1000.0).floor() as i64;
    let (_year, month, day, hour, minute) = local_civil_from_unix_secs(secs);
    format!("{month:02}-{day:02} {hour:02}:{minute:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_full_and_compact_local_times() {
        let full = format_admin_time(0.0);
        let compact = format_admin_time_compact(0.0);
        assert_eq!(full.len(), 16);
        assert_eq!(&full[4..5], "-");
        assert_eq!(&full[10..11], " ");
        assert_eq!(compact.len(), 11);
        assert_eq!(&compact[2..3], "-");
        assert_eq!(&compact[5..6], " ");
        assert_eq!(&compact[8..9], ":");
        assert_eq!(format_admin_time(1_700_000_000_000.0).len(), 16);
        assert!(format_admin_time_compact(1_700_000_000_000.0).starts_with(&format_admin_time(1_700_000_000_000.0)[5..7]));
    }
}