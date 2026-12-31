//! Ported from apps/desktop/src/main/diagnostics/system-metrics.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::*;

#[cfg(target_os = "macos")]
#[path = "system-metrics-macos.rs"]
mod macos;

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
    #[link(name = "kernel32")]
    extern "system" { fn GetCurrentProcess() -> isize; }
    #[link(name = "psapi")]
    extern "system" { fn GetProcessMemoryInfo(process: isize, counters: *mut ProcessMemoryCounters, cb: u32) -> i32; }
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

#[cfg(target_os = "linux")]
fn linux_sysconf(name: i32, fallback: u64) -> u64 {
    extern "C" {
        fn sysconf(name: i32) -> isize;
    }
    let val = unsafe { sysconf(name) };
    if val > 0 { val as u64 } else { fallback }
}

#[cfg(target_os = "linux")]
pub fn process_rss_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let rss_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    let page_size = linux_sysconf(30, 4096);
    Some(rss_pages.saturating_mul(page_size))
}

#[cfg(target_os = "macos")]
pub fn process_rss_bytes() -> Option<u64> { macos::rss_bytes() }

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

#[cfg(target_os = "linux")]
pub fn process_cpu_times_us() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let close = stat.rfind(')')?;
    let mut fields = stat[close + 1..].split_whitespace();
    let utime_ticks: u64 = fields.nth(11)?.parse().ok()?;
    let stime_ticks: u64 = fields.next()?.parse().ok()?;
    let clk_tck = linux_sysconf(2, 100);
    let to_us = |ticks: u64| ticks.saturating_mul(1_000_000) / clk_tck;
    Some((to_us(utime_ticks), to_us(stime_ticks)))
}

#[cfg(target_os = "macos")]
pub fn process_cpu_times_us() -> Option<(u64, u64)> { macos::cpu_times_us() }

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

#[cfg(target_os = "linux")]
pub fn phys_memory_bytes() -> Option<(u64, u64)> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        }
        if total_kb.is_some() && avail_kb.is_some() {
            break;
        }
    }
    Some((avail_kb?.saturating_mul(1024), total_kb?.saturating_mul(1024)))
}

#[cfg(target_os = "macos")]
pub fn phys_memory_bytes() -> Option<(u64, u64)> { macos::phys_memory_bytes() }

pub fn system_metrics_prev() -> &'static std::sync::Mutex<Option<(u64, u64, std::time::Instant)>> {
    static PREV: OnceLock<std::sync::Mutex<Option<(u64, u64, std::time::Instant)>>> =
        OnceLock::new();
    PREV.get_or_init(|| std::sync::Mutex::new(None))
}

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
    props.insert("window_count".into(), json!(crate::diagnostics::native_diagnostics::window_count()));
    if let Some(count) = crate::diagnostics::native_diagnostics::session_count() { props.insert("session_count".into(), json!(count)); }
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
    #[cfg(unix)]
    {
        extern "C" { fn getloadavg(values: *mut f64, count: i32) -> i32; }
        let mut load = 0.0;
        if unsafe { getloadavg(&mut load, 1) } == 1 { props.insert("load_avg_1m".into(), json!(load)); }
    }
    if let Some(memory) = get_constrained_memory_bytes() { props.insert("constrained_memory_bytes".into(), json!(memory)); }
    if let Some(descendants) = read_descendant_process_metrics() {
        props.insert("descendant_process_count".into(), json!(descendants.descendant_process_count));
        props.insert("descendant_rss_bytes".into(), json!(descendants.descendant_rss_bytes));
    }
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

struct MetricsWorker {
    stop: std::sync::mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

fn metrics_worker() -> &'static std::sync::Mutex<Option<MetricsWorker>> {
    static WORKER: OnceLock<std::sync::Mutex<Option<MetricsWorker>>> = OnceLock::new();
    WORKER.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn start_system_metrics() {
    let mut worker = metrics_worker().lock().unwrap_or_else(|error| error.into_inner());
    if worker.is_some() { return; }
    {
        let (user_us, system_us) = process_cpu_times_us().unwrap_or((0, 0));
        let mut prev = system_metrics_prev()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *prev = Some((user_us, system_us, std::time::Instant::now()));
    }
    let (stop, receiver) = std::sync::mpsc::channel();
    match std::thread::Builder::new().name("desktop-system-metrics".into()).spawn(move || {
        let mut delay = SYSTEM_METRICS_WARMUP;
        while matches!(receiver.recv_timeout(delay), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
            sample_safely();
            delay = SYSTEM_METRICS_INTERVAL;
        }
    }) {
        Ok(thread) => *worker = Some(MetricsWorker { stop, thread }),
        Err(error) => crate::diagnostics::log::warn(&format!("Could not start system metrics: {error}")),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeProcessMetric {
    pub kind: String,
    pub pid: u32,
    pub working_set_kb: Option<f64>,
    pub cumulative_cpu_seconds: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessMetricGroup {
    pub count: usize,
    pub working_set_bytes: f64,
    pub memory_complete: bool,
    pub cpu_seconds: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChromiumProcessMetrics {
    pub renderer_process_count: usize,
    pub renderer_working_set_bytes: Option<f64>,
    pub gpu_working_set_bytes: Option<f64>,
    pub other_working_set_bytes: Option<f64>,
    pub renderer_cpu_seconds: Option<f64>,
    pub gpu_cpu_seconds: Option<f64>,
    pub other_cpu_seconds: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DescendantProcessMetrics {
    pub descendant_process_count: usize,
    pub descendant_rss_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RendererJsHeap {
    pub used: f64,
    pub total: f64,
    pub limit: f64,
}

pub fn create_process_metric_group() -> ProcessMetricGroup {
    ProcessMetricGroup {
        count: 0,
        working_set_bytes: 0.0,
        memory_complete: true,
        cpu_seconds: None,
    }
}

pub fn add_process_metric(group: &mut ProcessMetricGroup, metric: &RuntimeProcessMetric) {
    group.count += 1;
    if let Some(kb) = metric.working_set_kb.filter(|v| v.is_finite() && *v >= 0.0) {
        group.working_set_bytes += kb * 1024.0;
    } else {
        group.memory_complete = false;
    }
    if let Some(cpu) = metric.cumulative_cpu_seconds.filter(|v| v.is_finite() && *v >= 0.0) {
        group.cpu_seconds = Some(group.cpu_seconds.unwrap_or(0.0) + cpu);
    }
}

pub fn aggregate_process_metrics(metrics: &[RuntimeProcessMetric]) -> ChromiumProcessMetrics {
    let mut renderer = create_process_metric_group();
    let mut gpu = create_process_metric_group();
    let mut other = create_process_metric_group();
    for metric in metrics {
        match metric.kind.as_str() {
            "Browser" => continue,
            "Tab" => add_process_metric(&mut renderer, metric),
            "GPU" => add_process_metric(&mut gpu, metric),
            _ => add_process_metric(&mut other, metric),
        }
    }
    ChromiumProcessMetrics {
        renderer_process_count: renderer.count,
        renderer_working_set_bytes: (renderer.count == 0 || renderer.memory_complete)
            .then_some(renderer.working_set_bytes),
        gpu_working_set_bytes: (gpu.count == 0 || gpu.memory_complete)
            .then_some(gpu.working_set_bytes),
        other_working_set_bytes: (other.count == 0 || other.memory_complete)
            .then_some(other.working_set_bytes),
        renderer_cpu_seconds: renderer.cpu_seconds,
        gpu_cpu_seconds: gpu.cpu_seconds,
        other_cpu_seconds: other.cpu_seconds,
    }
}

pub fn summarize_descendant_processes(rss_bytes: &[u64]) -> DescendantProcessMetrics {
    DescendantProcessMetrics {
        descendant_process_count: rss_bytes.len(),
        descendant_rss_bytes: rss_bytes.iter().copied().sum(),
    }
}

pub fn read_descendant_processes() -> Result<Vec<(u32, u64)>, String> {
    #[cfg(windows)]
    {
        Err("unsupported on win32".to_string())
    }
    #[cfg(unix)]
    {
        let mut command = std::process::Command::new("/bin/ps");
        command.args(["-axo", "pid=,ppid=,stat=,rss=,ucomm="]);
        let output = crate::system::command::capture(command, Duration::from_secs(3), 4 * 1024 * 1024)?;
        if !output.status.success() { return Err(format!("Process memory inventory failed: {}", String::from_utf8_lossy(&output.stderr).trim())); }
        let entries = crate::terminal::processes::parse_unix_process_memory(&String::from_utf8_lossy(&output.stdout));
        let topology = entries.iter().map(|entry| TermProcessEntry { pid: entry.pid, ppid: entry.ppid, pgid: None, foreground_group: None, binary: entry.binary.clone() }).collect::<Vec<_>>();
        let pids = crate::terminal::processes::terminal_descendants(&topology, std::process::id()).iter().map(|entry| entry.pid).collect::<std::collections::HashSet<_>>();
        Ok(entries.into_iter().filter(|entry| pids.contains(&entry.pid)).map(|entry| (entry.pid, entry.rss_bytes)).collect())
    }
}

pub fn read_descendant_process_metrics() -> Option<DescendantProcessMetrics> {
    read_descendant_processes()
        .ok()
        .map(|entries| summarize_descendant_processes(&entries.iter().map(|(_, r)| *r).collect::<Vec<_>>()))
}

pub fn as_renderer_js_heap(value: &Value) -> Option<RendererJsHeap> {
    let obj = value.as_object()?;
    let read = |k: &str| obj.get(k)?.as_f64().filter(|v| v.is_finite() && *v >= 0.0);
    Some(RendererJsHeap {
        used: read("used")?,
        total: read("total")?,
        limit: read("limit")?,
    })
}

pub fn read_renderer_js_heap(raw: Option<&Value>) -> Option<RendererJsHeap> {
    raw.and_then(as_renderer_js_heap)
}

pub fn read_session_count(count: Option<i64>) -> Option<u64> {
    count.filter(|v| *v >= 0).map(|v| v as u64)
}

pub fn get_constrained_memory_bytes() -> Option<u64> {
    #[cfg(windows)]
    { Some(0) }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct Limit { current: u64, maximum: u64 }
        extern "C" { fn getrlimit(resource: i32, limit: *mut Limit) -> i32; }
        #[cfg(target_os = "macos")]
        let resources = [2, 5];
        #[cfg(not(target_os = "macos"))]
        let resources = [2, 9];
        let mut limits = Vec::new();
        for resource in resources {
            let mut limit = Limit { current: 0, maximum: 0 };
            if unsafe { getrlimit(resource, &mut limit) } == 0 && limit.current < i64::MAX as u64 { limits.push(limit.current); }
        }
        #[cfg(target_os = "linux")]
        if let Ok(groups) = std::fs::read_to_string("/proc/self/cgroup") {
            for line in groups.lines() {
                let parts = line.splitn(3, ':').collect::<Vec<_>>();
                if parts.len() != 3 || parts[2].split('/').any(|part| part == "..") { continue; }
                let path = parts[2].trim_start_matches('/');
                let files = if parts[0] == "0" && parts[1].is_empty() {
                    vec![format!("/sys/fs/cgroup/{path}/memory.max"), format!("/sys/fs/cgroup/{path}/memory.high")]
                } else if parts[1].split(',').any(|controller| controller == "memory") {
                    vec![format!("/sys/fs/cgroup/memory/{path}/memory.limit_in_bytes"), "/sys/fs/cgroup/memory/memory.limit_in_bytes".into()]
                } else { continue; };
                for file in files {
                    if let Some(limit) = std::fs::read_to_string(file).ok().and_then(|text| text.trim().parse::<u64>().ok()).filter(|limit| *limit < 0x7fff_ffff_ffff_f000) { limits.push(limit); }
                }
            }
        }
        Some(limits.into_iter().min().unwrap_or(0))
    }
}

pub fn sample() -> Value {
    sample_system_metrics()
}

pub fn sample_safely() {
    static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    if IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    track_desktop_event("system_metrics", sample());
    IN_FLIGHT.store(false, Ordering::SeqCst);
}

pub fn start_desktop_system_metrics() {
    start_system_metrics();
}

pub fn stop_desktop_system_metrics() {
    let worker = metrics_worker().lock().unwrap_or_else(|error| error.into_inner()).take();
    if let Some(worker) = worker {
        let _ = worker.stop.send(());
        if worker.thread.join().is_err() { crate::diagnostics::log::warn("System metrics thread panicked"); }
    }
}
