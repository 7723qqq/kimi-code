//! Ported from apps/desktop/src/main/diagnostics/system-metrics.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::*;

// --- system-metrics (diagnostics/system-metrics.ts) ---
// Rust-obtainable fields only. Windows FFI by hand (no new dependency):
// rss via GetProcessMemoryInfo, CPU times via GetProcessTimes,
// physmem via GlobalMemoryStatusEx.

#[cfg(windows)]
#[repr(C)]
pub struct ProcessMemoryCounters {
    pub cb: u32,
    pub page_fault_count: u32,
    pub peak_working_set_size: usize,
    pub working_set_size: usize,
    pub quota_peak_paged_pool_usage: usize,
    pub quota_paged_pool_usage: usize,
    pub quota_peak_non_paged_pool_usage: usize,
    pub quota_non_paged_pool_usage: usize,
    pub pagefile_usage: usize,
    pub peak_pagefile_usage: usize,
}



#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FileTime {
    pub low: u32,
    pub high: u32,
}

// Returns (user_us, system_us) cumulative since process start.


#[cfg(windows)]
#[repr(C)]
pub struct MemoryStatusEx {
    pub dw_length: u32,
    pub dw_memory_load: u32,
    pub ull_total_phys: u64,
    pub ull_avail_phys: u64,
    pub ull_total_page_file: u64,
    pub ull_avail_page_file: u64,
    pub ull_total_virtual: u64,
    pub ull_avail_virtual: u64,
    pub ull_avail_extended_virtual: u64,
}

pub const SYSTEM_METRICS_INTERVAL: Duration = Duration::from_secs(300);

pub const SYSTEM_METRICS_WARMUP: Duration = Duration::from_millis(1_500);

#[cfg(windows)]
pub fn process_rss_bytes() -> Option<u64> {
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessMemoryInfo(process: isize, counters: *mut ProcessMemoryCounters, cb: u32) -> i32;
    }
    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
    };
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            counters.cb,
        ) != 0
    };
    if ok {
        Some(counters.working_set_size as u64)
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn process_rss_bytes() -> Option<u64> {
    None
}

#[cfg(windows)]
pub fn process_cpu_times_us() -> Option<(u64, u64)> {
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(
            process: isize,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let zero = FileTime { low: 0, high: 0 };
    let (mut creation, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
    let ok = unsafe {
        GetProcessTimes(GetCurrentProcess(), &mut creation, &mut exit, &mut kernel, &mut user) != 0
    };
    if !ok {
        return None;
    }
    let to_us = |t: FileTime| ((t.high as u64) << 32 | t.low as u64) / 10;
    Some((to_us(user), to_us(kernel)))
}

#[cfg(not(windows))]
pub fn process_cpu_times_us() -> Option<(u64, u64)> {
    None
}

#[cfg(windows)]
pub fn phys_memory_bytes() -> Option<(u64, u64)> {
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
    }
    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) != 0 } {
        Some((status.ull_avail_phys, status.ull_total_phys))
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn phys_memory_bytes() -> Option<(u64, u64)> {
    None
}

pub fn system_metrics_prev() -> &'static std::sync::Mutex<Option<(u64, u64, std::time::Instant)>> {
    static PREV: OnceLock<std::sync::Mutex<Option<(u64, u64, std::time::Instant)>>> =
        OnceLock::new();
    PREV.get_or_init(|| std::sync::Mutex::new(None))
}

// diagnostics/system-metrics.ts:177-220 sample(): delta CPU since the
// previous sample, plus the Rust-obtainable fields. Fields with no Rust
// carrier (heap/external/array buffers, Electron app metrics, renderer JS
// heap, constrained memory, descendant processes -- the TS reader throws
// on win32 anyway, session/window counts) are omitted.

pub fn sample_system_metrics() -> Value {
    let mut props = serde_json::Map::new();
    let start = telemetry_process_start();
    let uptime_ms = start.elapsed().as_millis() as i64;
    let now_ms = telemetry_now_ms();
    props.insert(
        "process_started_at".to_string(),
        json!(now_ms / 1000 - uptime_ms / 1000),
    );
    props.insert("process_uptime_ms".to_string(), json!(uptime_ms));
    if let Some(rss) = process_rss_bytes() {
        props.insert("rss_bytes".to_string(), json!(rss));
    }
    let (user_us, system_us) = process_cpu_times_us().unwrap_or((0, 0));
    let mut prev = system_metrics_prev()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (prev_user, prev_system, prev_at) = prev.unwrap_or((user_us, system_us, start));
    props.insert(
        "cpu_user_us".to_string(),
        json!(user_us.saturating_sub(prev_user)),
    );
    props.insert(
        "cpu_system_us".to_string(),
        json!(system_us.saturating_sub(prev_system)),
    );
    let sampled_at = std::time::Instant::now();
    props.insert(
        "cpu_elapsed_us".to_string(),
        json!(sampled_at.duration_since(prev_at).as_micros() as u64),
    );
    *prev = Some((user_us, system_us, sampled_at));
    drop(prev);
    // node:os loadavg() is all-zero on Windows.
    #[cfg(windows)]
    props.insert("load_avg_1m".to_string(), json!(0.0));
    if let Some((free, total)) = phys_memory_bytes() {
        props.insert("free_mem_bytes".to_string(), json!(free));
        props.insert("total_mem_bytes".to_string(), json!(total));
    }
    if let Ok(n) = std::thread::available_parallelism() {
        props.insert("cpu_count".to_string(), json!(n.get()));
    }
    Value::Object(props)
}

// diagnostics/system-metrics.ts:134-149: warmup sample after 1.5s, then
// every 300s; sampleSafely drops overlapping samples (163-175).

pub fn start_system_metrics() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    {
        let (user_us, system_us) = process_cpu_times_us().unwrap_or((0, 0));
        let mut prev = system_metrics_prev()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *prev = Some((user_us, system_us, std::time::Instant::now()));
    }
    std::thread::spawn(move || {
        std::thread::sleep(SYSTEM_METRICS_WARMUP);
        loop {
            track_desktop_event("system_metrics", sample_system_metrics());
            std::thread::sleep(SYSTEM_METRICS_INTERVAL);
        }
    });
}
