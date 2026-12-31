//! Port of apps/desktop/src/shared/browser-device.ts.

use serde_json::{json, Map, Value};

use super::browser_schema::is_browser_schema_id;

pub const BROWSER_DEVICE_DIMENSION_MIN: i64 = 50;
pub const BROWSER_DEVICE_DIMENSION_MAX: i64 = 9_999;
pub const BROWSER_DEVICE_SCALE_OPTIONS: [f64; 4] = [0.25, 0.5, 0.75, 1.0];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDeviceUserAgentMetadata {
    pub platform: &'static str,
    pub platform_version: &'static str,
    pub architecture: &'static str,
    pub model: &'static str,
    pub mobile: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDeviceProfile {
    pub id: &'static str,
    pub width: u32,
    pub height: u32,
    pub device_scale_factor: f64,
    pub mobile: bool,
    pub touch: bool,
    pub user_agent_template: &'static str,
    pub user_agent_metadata: BrowserDeviceUserAgentMetadata,
}

const IOS_USER_AGENT: &str =
    "Mozilla/5.0 (%s) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1";
const ANDROID_USER_AGENT: &str =
    "Mozilla/5.0 (Linux; Android 13; %s) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/%c Mobile Safari/537.36";

const ANDROID_13_PIXEL_7: &str =
    "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/%c Mobile Safari/537.36";
const IOS_18_5_IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1";
const IOS_18_5_IPAD: &str = "Mozilla/5.0 (iPad; CPU OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1";
const IPAD_PRO_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15";
const IOS_27_IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 27_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 Mobile/15E148 Safari/604.1";
const ANDROID_13_SM_G981B: &str =
    "Mozilla/5.0 (Linux; Android 13; SM-G981B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/%c Mobile Safari/537.36";
const ANDROID_14_PIXEL_8: &str =
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/%c Mobile Safari/537.36";
const ANDROID_14_PIXEL_9: &str =
    "Mozilla/5.0 (Linux; Android 14; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/%c Mobile Safari/537.36";
const WINDOWS_CHROME: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/%c Safari/537.36";

const META_ANDROID_13_PIXEL_7: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "Android",
    platform_version: "13",
    architecture: "",
    model: "Pixel 7",
    mobile: true,
};
const META_IOS_18_5_IPHONE: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "iOS",
    platform_version: "18.5",
    architecture: "",
    model: "iPhone",
    mobile: true,
};
const META_IOS_18_5_IPAD: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "iOS",
    platform_version: "18.5",
    architecture: "",
    model: "iPad",
    mobile: true,
};
const META_IOS_27_IPHONE: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "iOS",
    platform_version: "27.0",
    architecture: "",
    model: "iPhone",
    mobile: true,
};
const META_ANDROID_13_SM_G981B: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "Android",
    platform_version: "13",
    architecture: "",
    model: "SM-G981B",
    mobile: true,
};
const META_ANDROID_14_PIXEL_8: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "Android",
    platform_version: "14",
    architecture: "",
    model: "Pixel 8",
    mobile: true,
};
const META_ANDROID_14_PIXEL_9: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "Android",
    platform_version: "14",
    architecture: "",
    model: "Pixel 9",
    mobile: true,
};
const META_WINDOWS: BrowserDeviceUserAgentMetadata = BrowserDeviceUserAgentMetadata {
    platform: "Windows",
    platform_version: "10",
    architecture: "x86",
    model: "",
    mobile: false,
};

const fn mobile_profile(
    id: &'static str,
    width: u32,
    height: u32,
    scale: f64,
    user_agent_template: &'static str,
    metadata: BrowserDeviceUserAgentMetadata,
) -> BrowserDeviceProfile {
    BrowserDeviceProfile {
        id,
        width,
        height,
        device_scale_factor: scale,
        mobile: true,
        touch: true,
        user_agent_template,
        user_agent_metadata: metadata,
    }
}

const fn desktop_profile(id: &'static str, width: u32, height: u32) -> BrowserDeviceProfile {
    BrowserDeviceProfile {
        id,
        width,
        height,
        device_scale_factor: 1.0,
        mobile: false,
        touch: false,
        user_agent_template: WINDOWS_CHROME,
        user_agent_metadata: META_WINDOWS,
    }
}

pub const BROWSER_DEVICE_PROFILES: &[BrowserDeviceProfile] = &[
    mobile_profile("responsive", 393, 852, 2.0, ANDROID_13_PIXEL_7, META_ANDROID_13_PIXEL_7),
    mobile_profile("iphone-se", 375, 667, 2.0, IOS_18_5_IPHONE, META_IOS_18_5_IPHONE),
    mobile_profile("iphone-12-pro", 390, 844, 3.0, IOS_18_5_IPHONE, META_IOS_18_5_IPHONE),
    mobile_profile("iphone-14-pro", 393, 852, 3.0, IOS_18_5_IPHONE, META_IOS_18_5_IPHONE),
    mobile_profile("iphone-14-pro-max", 430, 932, 3.0, IOS_18_5_IPHONE, META_IOS_18_5_IPHONE),
    mobile_profile("pixel-7", 412, 915, 2.625, ANDROID_13_PIXEL_7, META_ANDROID_13_PIXEL_7),
    mobile_profile("galaxy-s20-ultra", 412, 915, 3.5, ANDROID_13_SM_G981B, META_ANDROID_13_SM_G981B),
    mobile_profile("ipad-mini", 768, 1_024, 2.0, IOS_18_5_IPAD, META_IOS_18_5_IPAD),
    mobile_profile("ipad-pro-13", 1_032, 1_376, 2.0, IPAD_PRO_AGENT, META_IOS_18_5_IPAD),
    mobile_profile("iphone-duo-outer", 466, 678, 3.0, IOS_27_IPHONE, META_IOS_27_IPHONE),
    mobile_profile("iphone-duo-inner", 669, 951, 3.0, IOS_27_IPHONE, META_IOS_27_IPHONE),
    mobile_profile("iphone-16", 393, 852, 3.0, IOS_18_5_IPHONE, META_IOS_18_5_IPHONE),
    mobile_profile("iphone-16-pro", 402, 874, 3.0, IOS_18_5_IPHONE, META_IOS_18_5_IPHONE),
    mobile_profile("iphone-16-pro-max", 440, 956, 3.0, IOS_18_5_IPHONE, META_IOS_18_5_IPHONE),
    mobile_profile("pixel-8", 412, 915, 2.625, ANDROID_14_PIXEL_8, META_ANDROID_14_PIXEL_8),
    mobile_profile("pixel-9", 412, 924, 2.625, ANDROID_14_PIXEL_9, META_ANDROID_14_PIXEL_9),
    desktop_profile("desktop-1280", 800, 1280),
    desktop_profile("desktop-1440", 900, 1440),
    desktop_profile("desktop-1920", 1080, 1920),
];

pub fn get_browser_device_profile(id: &str) -> Option<&'static BrowserDeviceProfile> {
    BROWSER_DEVICE_PROFILES.iter().find(|profile| profile.id == id)
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDeviceState {
    pub profile_id: String,
    pub orientation: String,
    pub width: i64,
    pub height: i64,
    pub device_scale_factor: f64,
    pub mobile: bool,
    pub touch: bool,
    pub scale_mode: String,
    pub requested_scale: f64,
    pub display_scale: f64,
    pub max_display_scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserDeviceViewRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn browser_device_view_bounds(
    bounds: BrowserDeviceViewRect,
    device: Option<&BrowserDeviceState>,
) -> BrowserDeviceViewRect {
    let Some(device) = device else {
        return bounds;
    };
    let width = bounds.width.min((device.width as f64 * device.display_scale).round());
    let height = bounds.height.min((device.height as f64 * device.display_scale).round());
    BrowserDeviceViewRect {
        x: bounds.x + ((bounds.width - width) / 2.0).floor().max(0.0),
        y: bounds.y + ((bounds.height - height) / 2.0).floor().max(0.0),
        width,
        height,
    }
}

pub fn is_browser_device_mode_request(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    if object.get("enabled") == Some(&Value::Bool(false)) {
        return object.len() == 1;
    }
    if object.get("enabled") != Some(&Value::Bool(true)) {
        return false;
    }
    let Some(profile_id) = object.get("profileId").and_then(Value::as_str) else {
        return false;
    };
    if get_browser_device_profile(profile_id).is_none() {
        return false;
    }
    if !matches!(
        object.get("orientation").and_then(Value::as_str),
        Some("portrait" | "landscape")
    ) {
        return false;
    }
    let is_responsive = profile_id == "responsive";
    let scale_mode = object.get("scaleMode").and_then(Value::as_str);
    match scale_mode {
        Some("fit") => {
            if object.contains_key("scale") {
                return false;
            }
        }
        Some("fixed") => match object.get("scale").and_then(Value::as_f64) {
            Some(scale) if value_in_range(scale, 0.01, 1.0) => {}
            _ => return false,
        },
        _ => return false,
    }
    let mut allowed: Vec<&str> = vec!["enabled", "orientation", "profileId", "scaleMode"];
    if scale_mode == Some("fixed") {
        allowed.push("scale");
    }
    if is_responsive {
        allowed.push("width");
        allowed.push("height");
        for key in ["width", "height"] {
            let Some(number) = object.get(key).and_then(Value::as_i64) else {
                return false;
            };
            if !(BROWSER_DEVICE_DIMENSION_MIN..=BROWSER_DEVICE_DIMENSION_MAX).contains(&number) {
                return false;
            }
        }
    } else if object.contains_key("width") || object.contains_key("height") {
        return false;
    }
    object.keys().all(|key| allowed.contains(&key.as_str()))
}

fn value_in_range(value: f64, min: f64, max: f64) -> bool {
    value.is_finite() && value >= min && value <= max
}

/// `BrowserDeviceStateSchema.Check`.
pub fn is_browser_device_state(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(profile_id) = object.get("profileId").and_then(Value::as_str) else {
        return false;
    };
    if get_browser_device_profile(profile_id).is_none() {
        return false;
    }
    if !matches!(
        object.get("orientation").and_then(Value::as_str),
        Some("portrait" | "landscape")
    ) {
        return false;
    }
    for key in ["width", "height"] {
        let Some(number) = object.get(key).and_then(Value::as_f64) else {
            return false;
        };
        if number.fract() != 0.0
            || !(BROWSER_DEVICE_DIMENSION_MIN as f64..=BROWSER_DEVICE_DIMENSION_MAX as f64)
                .contains(&number)
        {
            return false;
        }
    }
    let Some(scale_factor) = object.get("deviceScaleFactor").and_then(Value::as_f64) else {
        return false;
    };
    if !scale_factor.is_finite() || scale_factor <= 0.0 || scale_factor > 10.0 {
        return false;
    }
    for key in ["mobile", "touch"] {
        if object.get(key).and_then(Value::as_bool).is_none() {
            return false;
        }
    }
    if !matches!(
        object.get("scaleMode").and_then(Value::as_str),
        Some("fit" | "fixed")
    ) {
        return false;
    }
    for key in ["requestedScale", "displayScale", "maxDisplayScale"] {
        let Some(scale) = object.get(key).and_then(Value::as_f64) else {
            return false;
        };
        if !value_in_range(scale, 0.01, 1.0) {
            return false;
        }
    }
    true
}

pub fn as_browser_device_mode_request(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let enabled = object.get("enabled")?.as_bool()?;
    if !enabled {
        return Some(json!({"enabled": false}));
    }
    let mut candidate = Map::new();
    for key in [
        "enabled",
        "profileId",
        "orientation",
        "scaleMode",
        "scale",
        "width",
        "height",
    ] {
        if let Some(field) = object.get(key) {
            if !field.is_null() {
                candidate.insert(key.to_string(), field.clone());
            }
        }
    }
    let candidate = Value::Object(candidate);
    is_browser_device_mode_request(&candidate).then_some(candidate)
}

pub fn as_browser_device_mode_update(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let browser_id = object.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let request = as_browser_device_mode_request(object.get("request")?)?;
    Some(json!({
        "browserId": browser_id,
        "request": request,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn profiles_include_all_entries_and_metadata() {
        assert_eq!(BROWSER_DEVICE_PROFILES.len(), 19);
        let pixel = get_browser_device_profile("pixel-8").unwrap();
        assert_eq!(pixel.width, 412);
        assert_eq!(pixel.user_agent_metadata.platform_version, "14");
        assert!(pixel.user_agent_template.contains("Pixel 8"));
        assert!(get_browser_device_profile("iphone-duo-inner").unwrap().user_agent_template.contains("Version/27.0"));
        assert!(get_browser_device_profile("missing").is_none());
    }

    #[core::prelude::v1::test]
    fn computes_device_view_bounds() {
        let bounds = BrowserDeviceViewRect { x: 10.0, y: 20.0, width: 500.0, height: 400.0 };
        assert_eq!(browser_device_view_bounds(bounds, None), bounds);
        let device = BrowserDeviceState {
            profile_id: "responsive".to_string(),
            orientation: "portrait".to_string(),
            width: 393,
            height: 852,
            device_scale_factor: 2.0,
            mobile: true,
            touch: true,
            scale_mode: "fit".to_string(),
            requested_scale: 0.5,
            display_scale: 0.5,
            max_display_scale: 0.5,
        };
        let view = browser_device_view_bounds(bounds, Some(&device));
        assert_eq!(view.width, 197.0);
        assert_eq!(view.height, 400.0);
        assert_eq!(view.x, 10.0_f64 + ((500.0_f64 - 197.0_f64) / 2.0_f64).floor());
        assert_eq!(view.y, 20.0);
    }

    #[core::prelude::v1::test]
    fn validates_device_mode_requests() {
        assert_eq!(as_browser_device_mode_request(&json!({"enabled": false, "extra": 1})), Some(json!({"enabled": false})));
        assert!(as_browser_device_mode_request(&json!({"enabled": true})).is_none());
        let preset = json!({"enabled": true, "profileId": "iphone-se", "orientation": "portrait", "scaleMode": "fit"});
        assert_eq!(as_browser_device_mode_request(&preset), Some(preset.clone()));
        assert!(as_browser_device_mode_request(&json!({
            "enabled": true, "profileId": "iphone-se", "orientation": "portrait", "scaleMode": "fit", "width": 400
        })).is_none());
        let responsive = json!({
            "enabled": true, "profileId": "responsive", "orientation": "landscape",
            "scaleMode": "fixed", "scale": 0.5, "width": 400, "height": 900
        });
        assert_eq!(as_browser_device_mode_request(&responsive), Some(responsive.clone()));
        assert!(as_browser_device_mode_request(&json!({
            "enabled": true, "profileId": "responsive", "orientation": "landscape",
            "scaleMode": "fixed", "scale": 1.5, "width": 400, "height": 900
        })).is_none());
        assert!(as_browser_device_mode_request(&json!({
            "enabled": true, "profileId": "responsive", "orientation": "landscape",
            "scaleMode": "fit", "scale": 0.5, "width": 400, "height": 900
        })).is_none());
    }

    #[core::prelude::v1::test]
    fn validates_device_mode_updates() {
        let update = json!({
            "browserId": "browser:1",
            "request": {"enabled": false}
        });
        assert_eq!(as_browser_device_mode_update(&update), Some(update));
        assert!(as_browser_device_mode_update(&json!({"browserId": "", "request": {"enabled": false}})).is_none());
    }
}