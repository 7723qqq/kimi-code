//! Port of `apps/desktop/src/renderer/lib/remoteControlQr.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/remoteControlQr.ts";
pub const TS_LINES: usize = 14;
pub const TS_FUNCTIONS: &[&str] = &["createRemoteControlQrDataUrl"];
#[derive(Clone, Debug, PartialEq)]
pub struct QrOptions {
    pub error_correction_level: &'static str,
    pub margin: u32,
    pub width: u32,
}
pub fn create_remote_control_qr_data_url(
    url: &str,
    encode: &dyn Fn(&str, &QrOptions) -> Result<String, String>,
) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    let options = QrOptions { error_correction_level: "M", margin: 2, width: 136 };
    encode(url, &options).ok()
}
#[cfg(test)]
mod tests {
    use super::{create_remote_control_qr_data_url, QrOptions};
    #[test]
    fn encodes_url_and_swallows_failure() {
        let ok = create_remote_control_qr_data_url("https://x", &|u, o| {
            assert_eq!(o.width, 136);
            assert_eq!(o.error_correction_level, "M");
            Ok(format!("data:image/png;{u}"))
        });
        assert_eq!(ok.as_deref(), Some("data:image/png;https://x"));
        assert!(create_remote_control_qr_data_url("https://x", &|_, _| Err("bad".into())).is_none());
        assert!(create_remote_control_qr_data_url("", &|_, _: &QrOptions| Ok("x".into())).is_none());
    }
}