//! Cron schedule humanizer (renderer/lib/cron.ts).

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;

pub fn cron_field_int(s: &str, min: u64, max: u64) -> Option<u64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let v: u64 = s.parse().ok()?;
    if (min..=max).contains(&v) {
        Some(v)
    } else {
        None
    }
}


