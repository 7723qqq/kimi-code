fn js_round(value: f64) -> f64 {
    let rounded = (value + 0.5).floor();
    if rounded == 0.0 { 0.0 } else { rounded }
}

pub fn download_time_left_ms(
    received_bytes: f64,
    total_bytes: f64,
    bytes_per_second: Option<f64>,
) -> Option<f64> {
    let Some(speed) = bytes_per_second else { return None };
    if total_bytes <= 0.0 || !(speed > 0.0) || received_bytes > total_bytes {
        return None;
    }
    Some(((total_bytes - received_bytes) * 1000.0) / speed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTimeUnit {
    Seconds,
    Minutes,
    Hours,
    Days,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DownloadTimeLeftParts {
    pub unit: DownloadTimeUnit,
    pub count: f64,
}

pub fn download_time_left_parts(ms: f64) -> DownloadTimeLeftParts {
    let seconds = ms.max(0.0) / 1000.0;
    if js_round(seconds) < 60.0 {
        return DownloadTimeLeftParts { unit: DownloadTimeUnit::Seconds, count: js_round(seconds) };
    }
    let minutes = seconds / 60.0;
    if js_round(minutes) < 60.0 {
        return DownloadTimeLeftParts { unit: DownloadTimeUnit::Minutes, count: js_round(minutes) };
    }
    let hours = minutes / 60.0;
    if js_round(hours) < 24.0 {
        return DownloadTimeLeftParts { unit: DownloadTimeUnit::Hours, count: js_round(hours) };
    }
    DownloadTimeLeftParts { unit: DownloadTimeUnit::Days, count: js_round(hours / 24.0) }
}

const BYTE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

pub fn format_download_bytes(value: f64) -> String {
    let mut amount = value.max(0.0);
    let mut unit = 0usize;
    while amount >= 1024.0 && unit < BYTE_UNITS.len() - 1 {
        amount /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{} B", js_round(amount) as i64);
    }
    let digits = if amount < 100.0 { 1usize } else { 0usize };
    let rounded = crate::packages::app_core::src::lib::formatTokens::toFixed(amount, digits);
    format!("{} {}", rounded, BYTE_UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_remaining_time_guarding_invalid_inputs() {
        assert_eq!(download_time_left_ms(500.0, 1000.0, Some(100.0)), Some(5000.0));
        assert_eq!(download_time_left_ms(500.0, 1000.0, None), None);
        assert_eq!(download_time_left_ms(500.0, 1000.0, Some(0.0)), None);
        assert_eq!(download_time_left_ms(1200.0, 1000.0, Some(100.0)), None);
        assert_eq!(download_time_left_ms(0.0, 0.0, Some(100.0)), None);
    }

    #[core::prelude::v1::test]
    fn rounds_time_left_into_readable_units() {
        assert_eq!(download_time_left_parts(0.0), super::DownloadTimeLeftParts { unit: DownloadTimeUnit::Seconds, count: 0.0 });
        assert_eq!(download_time_left_parts(59_600.0).unit, DownloadTimeUnit::Minutes);
        assert_eq!(download_time_left_parts(60_000.0).count, 1.0);
        assert_eq!(download_time_left_parts(3_600_000.0).unit, DownloadTimeUnit::Hours);
        assert_eq!(download_time_left_parts(86_400_000.0).unit, DownloadTimeUnit::Days);
        assert_eq!(download_time_left_parts(-50.0).count, 0.0);
    }

    #[core::prelude::v1::test]
    fn formats_byte_sizes_with_js_rounding() {
        assert_eq!(format_download_bytes(0.0), "0 B");
        assert_eq!(format_download_bytes(1023.6), "1024 B");
        assert_eq!(format_download_bytes(1024.0), "1.0 KB");
        assert_eq!(format_download_bytes(150.0 * 1024.0), "150 KB");
        assert_eq!(format_download_bytes(1024.0 * 1024.0), "1.0 MB");
        assert_eq!(format_download_bytes(5.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0), "5.0 TB");
    }
}