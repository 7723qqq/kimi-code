//! Port of `apps/desktop/src/renderer/components/mobile/devicePlatform.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/devicePlatform.ts";
pub const TS_LINES: usize = 7;

pub const TS_FUNCTIONS: &[&str] = &["formatDevicePlatform"];

pub fn format_device_platform(raw: &str) -> String {
    let value = raw.trim().to_lowercase();
    if value == "darwin" || value.contains("mac") {
        return "macOS".to_string();
    }
    if value.contains("win") {
        return "Windows".to_string();
    }
    if value.contains("linux") || value.contains("ubuntu") || value.contains("debian") {
        return "Linux".to_string();
    }
    if raw.trim().is_empty() {
        "—".to_string()
    } else {
        raw.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_platform_names() {
        assert_eq!(format_device_platform("darwin"), "macOS");
        assert_eq!(format_device_platform("Macintosh"), "macOS");
        assert_eq!(format_device_platform("win32"), "Windows");
        assert_eq!(format_device_platform("Windows 11"), "Windows");
        assert_eq!(format_device_platform("linux"), "Linux");
        assert_eq!(format_device_platform("Ubuntu 24"), "Linux");
        assert_eq!(format_device_platform("Debian"), "Linux");
        assert_eq!(format_device_platform("  FreeBSD  "), "FreeBSD");
        assert_eq!(format_device_platform("   "), "—");
    }
}
