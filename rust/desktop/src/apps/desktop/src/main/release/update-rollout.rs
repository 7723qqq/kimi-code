//! Port of `apps/desktop/src/main/release/update-rollout.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;
use sha2::{Digest, Sha256};

pub const TS_SOURCE: &str = "apps/desktop/src/main/release/update-rollout.ts";
pub const TS_LINES: usize = 63;

pub const UNCOVERED_ROLLOUT_DELAY_SECONDS: i64 = 86_400;

#[derive(Clone, Debug, PartialEq)]
pub struct RolloutBatch {
    pub percent: f64,
    pub delay_seconds: f64,
}

#[derive(Clone, Debug)]
pub struct UpdateRolloutInfo {
    pub version: String,
    pub published_at: Option<Value>,
    pub rollout: Option<Value>,
}

pub fn rollout_bucket(device_id: &str, version: &str) -> u32 {
    let mut hasher = Sha256::new();
    hasher.update(format!("{device_id}:{version}").as_bytes());
    let digest = hasher.finalize();
    let value = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    value % 100
}

pub fn rollout_delay_for_bucket(rollout: &[RolloutBatch], bucket: u32) -> f64 {
    let mut cumulative = 0.0;
    let mut longest: f64 = 0.0;
    for batch in rollout {
        cumulative += batch.percent;
        longest = longest.max(batch.delay_seconds);
        if (bucket as f64) < cumulative {
            return batch.delay_seconds.max(0.0);
        }
    }
    if rollout.is_empty() { 0.0 } else { longest.max(UNCOVERED_ROLLOUT_DELAY_SECONDS as f64) }
}

fn parse_rollout(value: Option<&Value>) -> Option<Vec<RolloutBatch>> {
    let items = value?.as_array()?;
    let mut rollout = Vec::new();
    for item in items {
        let obj = item.as_object()?;
        let percent = obj.get("percent")?.as_f64()?;
        let delay = obj.get("delaySeconds")?.as_f64()?;
        if percent.fract() != 0.0 || percent < 0.0 || percent > 100.0 || delay.fract() != 0.0 || delay < 0.0 {
            return None;
        }
        rollout.push(RolloutBatch { percent, delay_seconds: delay });
    }
    Some(rollout)
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    let date = s.get(0..10)?;
    let mut parts = date.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    let y0 = y - if m <= 2 { 1 } else { 0 };
    let era = y0.div_euclid(400);
    let yoe = y0 - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let mut ms = days * 86_400_000;
    let rest = s.get(10..).unwrap_or("");
    let rest = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' ')).unwrap_or("");
    if rest.len() >= 5 {
        let hh: i64 = rest.get(0..2).and_then(|v| v.parse().ok()).unwrap_or(0);
        let mm: i64 = rest.get(3..5).and_then(|v| v.parse().ok()).unwrap_or(0);
        ms += (hh * 3600 + mm * 60) * 1000;
        if rest.len() >= 8 {
            let ss: f64 = rest.get(6..8).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            ms += (ss * 1000.0) as i64;
        }
        if let Some(pos) = rest.find('+').or_else(|| rest.rfind('-').filter(|p| *p > 0)) {
            let sign = if rest.as_bytes()[pos] == b'+' { -1 } else { 1 };
            let tz = &rest[pos + 1..];
            let th: i64 = tz.get(0..2).and_then(|v| v.parse().ok()).unwrap_or(0);
            let tm: i64 = tz.get(3..5).and_then(|v| v.parse().ok()).unwrap_or(0);
            ms += sign * (th * 60 + tm) * 60 * 1000;
        }
    }
    Some(ms)
}

pub fn is_update_rollout_eligible_at(info: &UpdateRolloutInfo, device_id: &str, now_ms: i64) -> bool {
    let rollout = match parse_rollout(info.rollout.as_ref()) {
        Some(r) if !r.is_empty() => r,
        _ => return true,
    };
    let published = match info.published_at.as_ref().and_then(Value::as_str).and_then(parse_iso_ms) {
        Some(p) => p,
        None => return true,
    };
    let delay = rollout_delay_for_bucket(&rollout, rollout_bucket(device_id, &info.version));
    now_ms >= published + (delay * 1000.0) as i64
}

pub fn is_update_rollout_eligible(info: &UpdateRolloutInfo, device_id: &str, now_ms: i64) -> bool {
    is_update_rollout_eligible_at(info, device_id, now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn bucket_and_delay() {
        let b = rollout_bucket("device", "1.0.0");
        assert!(b < 100);
        let rollout = vec![
            RolloutBatch { percent: 10.0, delay_seconds: 0.0 },
            RolloutBatch { percent: 30.0, delay_seconds: 120.0 },
        ];
        assert_eq!(rollout_delay_for_bucket(&rollout, 0), 0.0);
        assert_eq!(rollout_delay_for_bucket(&rollout, 10), 120.0);
        assert_eq!(rollout_delay_for_bucket(&rollout, 39), 120.0);
        assert_eq!(rollout_delay_for_bucket(&rollout, 40), 86400.0);
        assert_eq!(rollout_delay_for_bucket(&[], 0), 0.0);
    }

    #[core::prelude::v1::test]
    fn eligibility() {
        let info = UpdateRolloutInfo { version: "1.0.0".into(), published_at: Some(json!("1970-01-01T00:00:00Z")), rollout: Some(json!([{"percent":100,"delaySeconds":10}])) };
        assert!(is_update_rollout_eligible(&info, "d", 20_000));
        assert!(!is_update_rollout_eligible(&info, "d", 5_000));
        let bad = UpdateRolloutInfo { rollout: Some(json!([{"percent":101,"delaySeconds":0}])), ..info.clone() };
        assert!(is_update_rollout_eligible(&bad, "d", 0));
    }
}