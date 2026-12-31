//! Port of `packages/app-core/src/lib/upgrade.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::packages::app_core::src::api::types::OAuthRegion;

pub const PROBE_TIMEOUT_MS: u64 = 5_000;
pub type UpgradeProbe = Box<dyn Fn() -> Option<OAuthRegion> + Send + Sync>;

fn cached_region_cell() -> &'static std::sync::Mutex<Option<OAuthRegion>> {
    static CACHE: OnceLock<std::sync::Mutex<Option<OAuthRegion>>> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

fn refresh_seq() -> &'static AtomicU64 {
    static SEQ: OnceLock<AtomicU64> = OnceLock::new();
    SEQ.get_or_init(|| AtomicU64::new(0))
}

fn region_probe_cell() -> &'static std::sync::Mutex<Option<std::sync::Arc<UpgradeProbe>>> {
    static PROBE: OnceLock<std::sync::Mutex<Option<std::sync::Arc<UpgradeProbe>>>> = OnceLock::new();
    PROBE.get_or_init(|| std::sync::Mutex::new(None))
}

fn opener_cell() -> &'static std::sync::Mutex<Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>>> {
    static OPENER: OnceLock<std::sync::Mutex<Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>>>> =
        OnceLock::new();
    OPENER.get_or_init(|| std::sync::Mutex::new(None))
}

fn current_region() -> Option<OAuthRegion> {
    cached_region_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

pub fn set_upgrade_region(region: Option<OAuthRegion>) {
    if region.is_none() {
        return;
    }
    if let Some(region) = region {
        *cached_region_cell()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(region);
    }
}

pub fn resolve_upgrade_region<F>(probe: F)
where
    F: FnOnce() -> Option<OAuthRegion>,
{
    let seq = refresh_seq().fetch_add(1, Ordering::SeqCst) + 1;
    let region = probe();
    if region.is_none() {
        return;
    }
    if seq == refresh_seq().load(Ordering::SeqCst) {
        set_upgrade_region(region);
    }
}

pub fn set_upgrade_region_probe(probe: Option<UpgradeProbe>) {
    let next = probe.map(std::sync::Arc::new);
    *region_probe_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = next;
}

pub fn set_upgrade_opener(opener: Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>>) {
    *opener_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = opener;
}

fn probe_with_timeout(probe: std::sync::Arc<UpgradeProbe>, timeout_ms: u64) -> Option<OAuthRegion> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let result = probe();
        let _ = tx.send(result);
    });
    rx.recv_timeout(Duration::from_millis(timeout_ms))
        .ok()
        .flatten()
}

pub fn get_upgrade_url_for(is_desktop: bool) -> String {
    let site_base = if current_region().as_deref() == Some("global") {
        "https://www.kimi.ai"
    } else {
        "https://www.kimi.com"
    };
    let from = if is_desktop {
        "kimi_code_desktop"
    } else {
        "kimi_code_web"
    };
    format!("{site_base}/code?from={from}")
}

pub fn get_upgrade_url() -> String {
    get_upgrade_url_for(true)
}

pub fn resolve_open_url_from_probe() -> String {
    let registered = region_probe_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(probe) = registered {
        resolve_upgrade_region(|| probe_with_timeout(probe, PROBE_TIMEOUT_MS));
    }
    get_upgrade_url()
}

pub fn open_upgrade_with<F>(mut open: F)
where
    F: FnMut(&str),
{
    let url = resolve_open_url_from_probe();
    open(&url);
}

pub fn open_upgrade() {
    let url = resolve_open_url_from_probe();
    let opener = opener_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(opener) = opener {
        opener(&url);
    }
}

pub fn semver_valid(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().trim_start_matches('v').split('-').next().unwrap_or("");
    let core = core.split('+').next().unwrap_or("");
    if core.is_empty() {
        return None;
    }
    let mut parts: Vec<u64> = Vec::new();
    for p in core.split('.') {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        parts.push(p.parse::<u64>().ok()?);
    }
    Some(parts)
}

pub fn semver_lt(a: &str, b: &str) -> Option<bool> {
    let (pa, pb) = (semver_valid(a)?, semver_valid(b)?);
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return Some(x < y);
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_lock() -> &'static std::sync::Mutex<()> {
        static LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
    }

    #[core::prelude::v1::test]
    fn upgrade_url_tracks_region_and_probe() {
        let _guard = test_lock().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        set_upgrade_region(Some("mainland-cn".to_string()));
        assert!(get_upgrade_url().contains("https://www.kimi.com/code"));
        assert!(get_upgrade_url_for(false).contains("from=kimi_code_web"));
        assert!(get_upgrade_url_for(true).contains("from=kimi_code_desktop"));

        resolve_upgrade_region(|| Some("global".to_string()));
        assert!(get_upgrade_url().contains("https://www.kimi.ai/code"));

        resolve_upgrade_region(|| None);
        assert!(get_upgrade_url().contains("https://www.kimi.ai/code"));
        set_upgrade_region(Some("mainland-cn".to_string()));
    }

    #[core::prelude::v1::test]
    fn stale_probe_does_not_overwrite_cache() {
        let _guard = test_lock().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        set_upgrade_region(Some("mainland-cn".to_string()));
        resolve_upgrade_region(|| {
            refresh_seq().fetch_add(1, Ordering::SeqCst);
            Some("global".to_string())
        });
        assert!(get_upgrade_url().contains("https://www.kimi.com/code"));
        set_upgrade_region(Some("mainland-cn".to_string()));
    }

    #[core::prelude::v1::test]
    fn open_upgrade_uses_registered_probe_and_opener() {
        let _guard = test_lock().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        set_upgrade_region(Some("mainland-cn".to_string()));
        set_upgrade_region_probe(Some(Box::new(|| Some("global".to_string()))));
        let opened = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = opened.clone();
        open_upgrade_with(move |url| {
            captured.lock().unwrap().push(url.to_string());
        });
        let urls = opened.lock().unwrap();
        assert_eq!(urls.len(), 1);
        assert!(urls[0].contains("https://www.kimi.ai/code"));
        assert!(urls[0].contains("from=kimi_code_desktop"));
        set_upgrade_region_probe(None);
        set_upgrade_region(Some("mainland-cn".to_string()));
    }

    #[core::prelude::v1::test]
    fn semver_comparison_is_unchanged() {
        assert_eq!(semver_valid("v1.2.3-beta"), Some(vec![1, 2, 3]));
        assert_eq!(semver_lt("1.2.3", "1.10.0"), Some(true));
    }
}
