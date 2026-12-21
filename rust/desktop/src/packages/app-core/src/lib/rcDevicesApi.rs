//! Port of packages/app-core/src/lib/rcDevicesApi.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/lib/rcDevicesApi.ts";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RcDevice {
    pub device_id: String,
    pub alias: String,
    pub status: String,
    pub platform: String,
    pub client_version: String,
    pub local_base_url: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_remote_access_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RcDeviceList {
    pub devices: Vec<RcDevice>,
    pub max_devices: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RcDevicesFetchError {
    pub status: u16,
}

impl std::fmt::Display for RcDevicesFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "rc devices fetch failed: {}", self.status)
    }
}

impl std::error::Error for RcDevicesFetchError {}

fn device_from_value(value: &Value) -> Option<RcDevice> {
    let s = |key: &str| value.get(key).and_then(|v| v.as_str()).map(|v| v.to_string());
    Some(RcDevice {
        device_id: s("device_id")?,
        alias: s("alias")?,
        status: s("status")?,
        platform: s("platform")?,
        client_version: s("client_version")?,
        local_base_url: s("local_base_url")?,
        created_at: s("created_at")?,
        updated_at: s("updated_at")?,
        last_remote_access_at: s("last_remote_access_at")?,
    })
}

/// Parse the `/v1/remote/devices` response body exactly like the TS mapper.
pub fn parse_rc_device_list(body: &Value) -> RcDeviceList {
    let devices = match body.get("devices") {
        Some(Value::Array(items)) => items.iter().filter_map(device_from_value).collect(),
        _ => Vec::new(),
    };
    let max_devices = body.get("max_devices").and_then(|v| v.as_f64());
    RcDeviceList {
        devices,
        max_devices,
    }
}

/// `fetchRcDevices` with the HTTP transport injected.
pub fn fetch_rc_devices(
    transport: impl Fn(&str) -> Result<(u16, String), String>,
) -> Result<RcDeviceList, RcDevicesFetchError> {
    let (status, body) = transport("/v1/remote/devices").map_err(|_| RcDevicesFetchError { status: 0 })?;
    if !(200..300).contains(&status) {
        return Err(RcDevicesFetchError { status });
    }
    let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    Ok(parse_rc_device_list(&parsed))
}

#[cfg(test)]
mod tests {
    use crate::prelude::json;
    use super::{TS_SOURCE, RcDevice, RcDeviceList, RcDevicesFetchError, parse_rc_device_list, fetch_rc_devices};

    #[core::prelude::v1::test]
    fn parses_devices_and_max() {
        let body = json!({
            "devices": [{
                "device_id": "d1", "alias": "a", "status": "online", "platform": "mac",
                "client_version": "1", "local_base_url": "http://x", "created_at": "c",
                "updated_at": "u", "last_remote_access_at": "l"
            }],
            "max_devices": 3
        });
        let list = parse_rc_device_list(&body);
        assert_eq!(list.devices.len(), 1);
        assert_eq!(list.devices[0].device_id, "d1");
        assert_eq!(list.max_devices, Some(3.0));
        let list = parse_rc_device_list(&json!({"devices": "bad", "max_devices": "x"}));
        assert!(list.devices.is_empty());
        assert_eq!(list.max_devices, None);
    }

    #[core::prelude::v1::test]
    fn fetch_reports_status() {
        let err = fetch_rc_devices(|_| Ok((401, "{}".into()))).unwrap_err();
        assert_eq!(err.status, 401);
        assert_eq!(err.to_string(), "rc devices fetch failed: 401");
    }
}