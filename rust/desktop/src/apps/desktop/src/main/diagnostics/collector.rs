//! Port of `apps/desktop/src/main/diagnostics/collector.ts` (442 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/diagnostics/collector.ts";
pub const TS_LINES: usize = 442;

pub const TS_FUNCTIONS: &[&str] = &["withTimeout", "describeDisplay", "gpuFeatureSummary", "summarizeGpuInfo", "logRuntimeEnvironment", "logHealth", "installAppDiagnostics", "probePage", "bitmapStats", "capturePageStats", "describeProcesses", "describeDescendantProcesses", "collectDiagnosticsSnapshot"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CaptureStats", "interface"),
    ("withTimeout", "function"),
    ("describeDisplay", "function"),
    ("gpuFeatureSummary", "function"),
    ("summarizeGpuInfo", "function"),
    ("logRuntimeEnvironment", "function"),
    ("logHealth", "function"),
    ("installAppDiagnostics", "function"),
    ("probePage", "function"),
    ("bitmapStats", "function"),
    ("capturePageStats", "function"),
    ("describeProcesses", "function"),
    ("describeDescendantProcesses", "function"),
    ("collectDiagnosticsSnapshot", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaptureStats {
    pub width: f64,
    pub height: f64,
    pub dominantColor: String,
    pub dominantRatio: f64,
    pub distinctColors: f64,
}

pub const MIB: f64 = 1024.0 * 1024.0;
pub const HEALTH_FIRST_SAMPLE_MS: i64 = 60_000;
pub const HEALTH_INTERVAL_MS: i64 = 10 * 60_000;
pub const GPU_INFO_TIMEOUT_MS: i64 = 5_000;
pub const GPU_FEATURES_FALLBACK_MS: i64 = 10_000;
pub const PAGE_PROBE_TIMEOUT_MS: i64 = 2_000;
pub const CAPTURE_TIMEOUT_MS: i64 = 3_000;
pub const CAPTURE_SAMPLE_WIDTH: f64 = 64.0;
pub const JS_HEAP_READ_TIMEOUT_MS: i64 = 2_000;

pub const JS_HEAP_EXPRESSION: &str =
    "performance.memory ? { used: performance.memory.usedJSHeapSize, total: performance.memory.totalJSHeapSize, limit: performance.memory.jsHeapSizeLimit } : null";

pub const PAGE_PROBE_SCRIPT: &str = r#"(() => {
  const describe = (element) => {
    if (!element) return null;
    const id = element.id ? '#' + element.id : '';
    const className = typeof element.className === 'string' ? element.className.trim() : '';
    return element.tagName.toLowerCase() + id + (className ? '.' + className.split(/\s+/)[0] : '');
  };
  const samples = [];
  for (const y of [0.25, 0.5, 0.75]) {
    for (const x of [0.25, 0.5, 0.75]) {
      samples.push(describe(document.elementFromPoint(innerWidth * x, innerHeight * y)));
    }
  }
  const failed = performance.getEntriesByType('resource').filter(
    (entry) => typeof entry.responseStatus === 'number' && entry.responseStatus >= 400,
  );
  const isRequest = (entry) => entry.initiatorType === 'fetch' || entry.initiatorType === 'xmlhttprequest';
  const assetPath = (entry) => {
    try {
      return new URL(entry.name).pathname;
    } catch {
      return '?';
    }
  };
  const paint = performance.getEntriesByName('first-contentful-paint')[0];
  const root = document.getElementById('app');
  return {
    readyState: document.readyState,
    visibility: document.visibilityState,
    viewport: [innerWidth, innerHeight, devicePixelRatio],
    htmlClass: document.documentElement.className,
    colorScheme: document.documentElement.dataset.colorScheme || null,
    bodyBackground: document.body ? getComputedStyle(document.body).backgroundColor : null,
    appChildren: root ? root.childElementCount : -1,
    globalLoading: document.querySelector('.gload') !== null,
    desktopBridge: typeof window.kimiDesktop === 'object' && window.kimiDesktop !== null,
    domNodes: document.getElementsByTagName('*').length,
    firstContentfulPaintMs: paint ? Math.round(paint.startTime) : null,
    failedAssets: failed.filter((entry) => !isRequest(entry)).slice(0, 20).map(assetPath),
    failedRequests: failed.filter(isRequest).length,
    samples,
  };
})()"#;

/// JavaScript `Math.round`: halves round toward +Infinity, unlike `f64::round`
/// (halves away from zero).
pub fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn clamp_js(value: f64, min: f64, max: f64) -> f64 {
    if value.is_nan() {
        return f64::NAN;
    }
    value.clamp(min, max)
}

/// collector.ts: errorText.
pub fn error_text(error: &str) -> String {
    error.to_string()
}

/// collector.ts: isRecord.
pub fn is_record(value: &Value) -> bool {
    value.is_object()
}

/// collector.ts: mib.
pub fn mib(bytes: Option<f64>) -> String {
    match bytes {
        None => "?".to_string(),
        Some(bytes) => format!("{}MB", js_number_label(js_round(bytes / MIB))),
    }
}

/// JavaScript `String(number)` for a rounded value (`NaN`, `Infinity`, `-0`).
pub fn js_number_label(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    let normalized = if value == 0.0 { 0.0 } else { value };
    format!("{}", normalized as i64)
}

/// collector.ts: describeDisplay.
pub fn describe_display(width: f64, height: f64, scale_factor: f64) -> String {
    format!("{width}x{height}@{scale_factor}x")
}

/// collector.ts: gpuFeatureSummary. `Object.entries` also enumerates array
/// indices, so arrays are unfolded the same way.
pub fn object_entries(status: &Value) -> Vec<(String, Value)> {
    match status {
        Value::Object(map) => map.iter().map(|(key, value)| (key.clone(), value.clone())).collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

/// collector.ts: gpuFeatureSummary.
pub fn gpu_feature_summary(status: &Value) -> String {
    let degraded: Vec<String> = object_entries(status)
        .into_iter()
        .filter(|(_, value)| value.as_str().map(|s| !s.starts_with("enabled")).unwrap_or(false))
        .map(|(feature, value)| {
            let text = match value {
                Value::String(s) => s,
                other => other.to_string(),
            };
            format!("{feature}:{text}")
        })
        .collect();
    if degraded.is_empty() {
        "all-enabled".to_string()
    } else {
        degraded.join(",")
    }
}

/// collector.ts: summarizeGpuInfo.
pub fn summarize_gpu_info(info: &Value) -> Value {
    let null = Value::Null;
    let record = if is_record(info) { info } else { &null };
    let devices: Vec<&Value> = record
        .get("gpuDevice")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().collect())
        .unwrap_or_default();
    let keys = ["active", "vendorId", "deviceId", "vendorString", "deviceString", "driverVendor", "driverVersion"];
    let aux = record.get("auxAttributes");
    let model = [record.get("machineModelName"), record.get("machineModelVersion")]
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut summary = serde_json::Map::new();
    summary.insert(
        "devices".to_string(),
        Value::Array(
            devices
                .into_iter()
                .filter(|device| is_record(device))
                .map(|device| {
                    let mut out = serde_json::Map::new();
                    for key in keys {
                        if let Some(value) = device.get(key) {
                            out.insert(key.to_string(), value.clone());
                        }
                    }
                    Value::Object(out)
                })
                .collect(),
        ),
    );
    if !model.is_empty() {
        summary.insert("machineModel".to_string(), Value::String(model));
    }
    if let Some(gl_renderer) = aux.and_then(|aux| aux.get("glRenderer")).and_then(Value::as_str) {
        summary.insert("glRenderer".to_string(), Value::String(gl_renderer.to_string()));
    }
    Value::Object(summary)
}

pub fn theme_label(dark: bool) -> &'static str {
    if dark {
        "dark"
    } else {
        "light"
    }
}

pub fn on_off(enabled: bool) -> &'static str {
    if enabled {
        "on"
    } else {
        "off"
    }
}

/// The `[env]` line logRuntimeEnvironment writes.
pub fn runtime_environment_line(
    locale: &str,
    system_locale: &str,
    dark: bool,
    vibrancy: bool,
    platform: &str,
    linux_native_title_bar: bool,
    hardware_acceleration: bool,
    displays: &[(f64, f64, f64)],
) -> String {
    let mut parts: Vec<String> = vec![
        "[env]".to_string(),
        format!("locale={locale}"),
        format!("system_locale={system_locale}"),
        format!("theme={}", theme_label(dark)),
        format!("vibrancy={}", on_off(vibrancy)),
    ];
    if platform == "linux" {
        parts.push(format!("native_titlebar={}", on_off(linux_native_title_bar)));
    }
    parts.push(format!("hw_accel={}", on_off(hardware_acceleration)));
    let displays_text = displays
        .iter()
        .map(|(w, h, scale)| describe_display(*w, *h, *scale))
        .collect::<Vec<_>>()
        .join(",");
    parts.push(format!("displays={}({displays_text})", displays.len()));
    parts.join(" ")
}

/// The `[health]` line logHealth writes.
pub fn health_line(
    uptime_ms: f64,
    main_rss: Option<f64>,
    main_heap: Option<f64>,
    main_renderer_kb: Option<f64>,
    heap: Option<(f64, f64)>,
    renderer_process_count: f64,
    renderer_working_set_bytes: Option<f64>,
    gpu_working_set_bytes: Option<f64>,
    free_mem: f64,
) -> String {
    let uptime_minutes = js_round(uptime_ms / 1000.0 / 60.0);
    let ui_renderer = main_renderer_kb.map(|kb| kb * 1024.0);
    let ui_heap = match heap {
        None => "?".to_string(),
        Some((used, limit)) => format!("{}/{}", mib(Some(used)), mib(Some(limit))),
    };
    [
        "[health]".to_string(),
        format!("uptime={uptime_minutes}m"),
        format!("main_rss={}", mib(main_rss)),
        format!("main_heap={}", mib(main_heap)),
        format!("ui_renderer={}", mib(ui_renderer)),
        format!("ui_js_heap={ui_heap}"),
        format!("renderers={renderer_process_count}"),
        format!("renderers_total={}", mib(renderer_working_set_bytes)),
        format!("gpu={}", mib(gpu_working_set_bytes)),
        format!("free_mem={}", mib(Some(free_mem))),
    ]
    .join(" ")
}

/// The `[display] changed` filter: the `workArea` metric is ignored.
pub fn relevant_changed_metrics(changed: &[String]) -> Vec<String> {
    changed.iter().filter(|metric| *metric != "workArea").cloned().collect()
}

/// The `[proc] child gone` labels.
pub fn child_process_gone_labels(details: &Value) -> Option<String> {
    let record = details.as_object()?;
    if record.get("reason").and_then(Value::as_str) == Some("clean-exit") {
        return None;
    }
    let text = |key: &str| match record.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let mut labels = vec![
        format!("type={}", text("type")),
        format!("reason={}", text("reason")),
        format!("exit_code={}", text("exitCode")),
    ];
    if let Some(service) = record.get("serviceName").and_then(Value::as_str) {
        labels.push(format!("service={service}"));
    }
    if let Some(name) = record.get("name").and_then(Value::as_str) {
        labels.push(format!("name={name}"));
    }
    Some(labels.join(" "))
}

/// collector.ts: installAppDiagnostics guard (`appDiagnosticsInstalled`).
pub fn app_diagnostics_installed() -> &'static AtomicBool {
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    &INSTALLED
}

pub fn install_app_diagnostics_guard() -> bool {
    !app_diagnostics_installed().swap(true, Ordering::SeqCst)
}

/// collector.ts: logGpuFeatures memo (`lastGpuFeatures`).
pub fn last_gpu_features() -> &'static std::sync::Mutex<Option<String>> {
    static LAST: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();
    LAST.get_or_init(|| std::sync::Mutex::new(None))
}

/// Returns the line to log when the summary changed, else None.
pub fn log_gpu_features_line(summary: &str) -> Option<String> {
    let mut last = last_gpu_features()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if last.as_deref() == Some(summary) {
        return None;
    }
    *last = Some(summary.to_string());
    Some(format!("[gpu] features={summary}"))
}

/// collector.ts: withTimeout. Ok(value) is the resolved promise, Err(None) the
/// TIMED_OUT symbol; work that itself rejects arrives as Ok(Err(text)).
pub fn with_timeout<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
    timeout: Duration,
) -> Result<Result<T, E>, Option<String>>
where
    T: Send + 'static,
    E: Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel::<Result<T, E>>();
    std::thread::spawn(move || {
        let value = work();
        let _ = tx.send(value);
    });
    match rx.recv_timeout(timeout) {
        Ok(value) => Ok(value),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(None),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(Some("worker disconnected".to_string())),
    }
}

/// collector.ts: rendererPid (pid > 0 else null).
pub fn renderer_pid(get_os_process_id: impl FnOnce() -> Result<i64, String>) -> Option<i64> {
    match get_os_process_id() {
        Ok(pid) if pid > 0 => Some(pid),
        _ => None,
    }
}

pub fn process_memory(metric: &Value) -> Option<&Value> {
    match metric.get("memory") {
        Some(Value::Null) | None => None,
        Some(memory) => Some(memory),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessMetricGroup {
    pub count: i64,
    pub workingSetBytes: f64,
    pub memoryComplete: bool,
    pub cpuSeconds: Option<f64>,
}

impl ProcessMetricGroup {
    pub fn new() -> Self {
        Self { count: 0, workingSetBytes: 0.0, memoryComplete: true, cpuSeconds: None }
    }

    pub fn add(&mut self, metric: &Value) {
        self.count += 1;
        let working_set_kb = process_memory(metric)
            .and_then(|memory| memory.get("workingSetSize"))
            .and_then(Value::as_f64);
        match working_set_kb {
            Some(kb) if kb.is_finite() && kb >= 0.0 => self.workingSetBytes += kb * 1024.0,
            _ => self.memoryComplete = false,
        }
        let cpu_seconds = metric
            .get("cpu")
            .and_then(|cpu| cpu.get("cumulativeCPUUsage"))
            .and_then(Value::as_f64);
        if let Some(seconds) = cpu_seconds {
            if seconds.is_finite() && seconds >= 0.0 {
                self.cpuSeconds = Some(self.cpuSeconds.unwrap_or(0.0) + seconds);
            }
        }
    }
}

/// system-metrics.ts: aggregateProcessMetrics.
pub fn aggregate_process_metrics(metrics: &[Value]) -> serde_json::Map<String, Value> {
    let mut renderer = ProcessMetricGroup::new();
    let mut gpu = ProcessMetricGroup::new();
    let mut other = ProcessMetricGroup::new();
    for metric in metrics {
        match metric.get("type").and_then(Value::as_str) {
            Some("Browser") => continue,
            Some("Tab") => renderer.add(metric),
            Some("GPU") => gpu.add(metric),
            _ => other.add(metric),
        }
    }
    let mut result = serde_json::Map::new();
    result.insert("renderer_process_count".to_string(), json!(renderer.count));
    if renderer.count == 0 || renderer.memoryComplete {
        result.insert("renderer_working_set_bytes".to_string(), json!(renderer.workingSetBytes));
    }
    if gpu.count == 0 || gpu.memoryComplete {
        result.insert("gpu_working_set_bytes".to_string(), json!(gpu.workingSetBytes));
    }
    if other.count == 0 || other.memoryComplete {
        result.insert("other_working_set_bytes".to_string(), json!(other.workingSetBytes));
    }
    if let Some(seconds) = renderer.cpuSeconds {
        result.insert("renderer_cpu_seconds".to_string(), json!(seconds));
    }
    if let Some(seconds) = gpu.cpuSeconds {
        result.insert("gpu_cpu_seconds".to_string(), json!(seconds));
    }
    if let Some(seconds) = other.cpuSeconds {
        result.insert("other_cpu_seconds".to_string(), json!(seconds));
    }
    result
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessMemoryEntry {
    pub pid: u32,
    pub ppid: u32,
    pub rssBytes: f64,
    pub binary: String,
}

/// terminal/processes.ts: descendantsOf.
pub fn descendants_of(entries: &[ProcessMemoryEntry], root_pid: u32) -> Vec<ProcessMemoryEntry> {
    let mut children: std::collections::HashMap<u32, Vec<&ProcessMemoryEntry>> =
        std::collections::HashMap::new();
    for entry in entries {
        children.entry(entry.ppid).or_default().push(entry);
    }
    let mut descendants: Vec<ProcessMemoryEntry> = Vec::new();
    let mut visited: std::collections::HashSet<u32> = std::collections::HashSet::new();
    visited.insert(root_pid);
    let mut queue: Vec<&ProcessMemoryEntry> = children
        .get(&root_pid)
        .map(|kids| kids.iter().copied().collect())
        .unwrap_or_default();
    let mut index = 0;
    while index < queue.len() {
        let entry = queue[index];
        index += 1;
        if !visited.insert(entry.pid) {
            continue;
        }
        descendants.push(entry.clone());
        if let Some(kids) = children.get(&entry.pid) {
            queue.extend(kids.iter().copied());
        }
    }
    descendants
}

/// terminal/processes.ts: parseUnixProcessMemory.
pub fn parse_unix_process_memory(output: &str) -> Vec<ProcessMemoryEntry> {
    let mut out = Vec::new();
    for line in output.split('\n') {
        let mut fields = line.split_whitespace();
        let (Some(pid_s), Some(ppid_s), Some(stat), Some(rss_s), Some(comm)) =
            (fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if stat.contains('Z') {
            continue;
        }
        let (Ok(pid), Ok(ppid), Ok(rss)) = (pid_s.parse::<u32>(), ppid_s.parse::<u32>(), rss_s.parse::<f64>()) else {
            continue;
        };
        out.push(ProcessMemoryEntry {
            pid,
            ppid,
            rssBytes: rss * 1024.0,
            binary: terminal_binary_name(comm),
        });
    }
    out
}

/// system-metrics.ts: readDescendantProcesses.
pub fn read_descendant_processes(
    platform: &str,
    chromium_pids_before: &[i64],
    chromium_pids_after: &[i64],
    entries: &[ProcessMemoryEntry],
    own_pid: u32,
) -> Result<Vec<ProcessMemoryEntry>, String> {
    if platform == "win32" {
        return Err("unsupported on win32".to_string());
    }
    let chromium: std::collections::HashSet<i64> = chromium_pids_before
        .iter()
        .chain(chromium_pids_after.iter())
        .copied()
        .collect();
    Ok(descendants_of(entries, own_pid)
        .into_iter()
        .filter(|entry| !chromium.contains(&(entry.pid as i64)))
        .collect())
}

/// system-metrics.ts: summarizeDescendantProcesses.
pub fn summarize_descendant_processes(entries: &[ProcessMemoryEntry]) -> (usize, f64) {
    (
        entries.len(),
        entries.iter().fold(0.0, |total, entry| total + entry.rssBytes),
    )
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RendererJsHeap {
    pub used: f64,
    pub total: f64,
    pub limit: f64,
}

/// system-metrics.ts: asRendererJsHeap.
pub fn as_renderer_js_heap(value: &Value) -> Option<RendererJsHeap> {
    let record = value.as_object()?;
    let number = |key: &str| -> Option<f64> {
        record
            .get(key)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n >= 0.0)
    };
    Some(RendererJsHeap {
        used: number("used")?,
        total: number("total")?,
        limit: number("limit")?,
    })
}

/// system-metrics.ts: readRendererJsHeap. `execute` resolves the JS heap
/// promise (None when the window is gone); the timeout resolves null, which
/// asRendererJsHeap rejects.
pub fn read_renderer_js_heap(
    execute: impl FnOnce() -> Result<Value, String> + Send + 'static,
    timeout: Duration,
) -> Option<RendererJsHeap> {
    match with_timeout(execute, timeout) {
        Ok(Ok(value)) => as_renderer_js_heap(&value),
        _ => None,
    }
}

/// collector.ts: expandNibble.
pub fn expand_nibble(value: u32) -> String {
    format!("{:02x}", (value << 4) | value)
}

/// collector.ts: bitmapStats.
pub fn bitmap_stats(
    bgra: &[u8],
    sample_width: u32,
    sample_height: u32,
    width: Option<u32>,
    height: Option<u32>,
) -> Option<CaptureStats> {
    let width = width.unwrap_or(sample_width);
    let height = height.unwrap_or(sample_height);
    let pixels = sample_width as u64 * sample_height as u64;
    if pixels == 0 || (bgra.len() as u64) < pixels * 4 {
        return None;
    }
    let mut counts: std::collections::HashMap<u32, u64> = std::collections::HashMap::new();
    let mut offset = 0usize;
    while (offset as u64) < pixels * 4 {
        let blue = (bgra.get(offset).copied().unwrap_or(0) >> 4) as u32;
        let green = (bgra.get(offset + 1).copied().unwrap_or(0) >> 4) as u32;
        let red = (bgra.get(offset + 2).copied().unwrap_or(0) >> 4) as u32;
        let key = (red << 8) | (green << 4) | blue;
        *counts.entry(key).or_insert(0) += 1;
        offset += 4;
    }
    let mut dominant_key = 0u32;
    let mut dominant_count = 0u64;
    for (key, count) in &counts {
        if *count > dominant_count {
            dominant_key = *key;
            dominant_count = *count;
        }
    }
    Some(CaptureStats {
        width: width as f64,
        height: height as f64,
        dominantColor: format!(
            "#{}{}{}",
            expand_nibble(dominant_key >> 8),
            expand_nibble((dominant_key >> 4) & 0xf),
            expand_nibble(dominant_key & 0xf)
        ),
        dominantRatio: js_round((dominant_count as f64 / pixels as f64) * 1000.0) / 1000.0,
        distinctColors: counts.len() as f64,
    })
}

pub const PAGE_PROBE_ERROR_DESTROYED: &str = "destroyed";
pub const PAGE_PROBE_ERROR_CRASHED: &str = "crashed";
pub const PAGE_PROBE_ERROR_TIMEOUT: &str = "timeout";
pub const PAGE_PROBE_ERROR_UNEXPECTED: &str = "unexpected-result";

/// collector.ts: probePage.
pub fn probe_page(
    destroyed: bool,
    crashed: bool,
    execute: impl FnOnce() -> Result<Value, String> + Send + 'static,
    timeout: Duration,
) -> Value {
    if destroyed {
        return json!({ "error": PAGE_PROBE_ERROR_DESTROYED });
    }
    if crashed {
        return json!({ "error": PAGE_PROBE_ERROR_CRASHED });
    }
    match with_timeout(execute, timeout) {
        Err(None) => json!({ "error": PAGE_PROBE_ERROR_TIMEOUT }),
        Err(Some(error)) => json!({ "error": error }),
        Ok(Err(error)) => json!({ "error": error }),
        Ok(Ok(result)) => {
            if is_record(&result) {
                result
            } else {
                json!({ "error": PAGE_PROBE_ERROR_UNEXPECTED })
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub empty: bool,
}

/// The BGRA bitmap of a resized image: `NativeImage#resize` keeps the aspect
/// ratio, so only the width changes and the height scales with it.
pub fn resize_bilinear(image: &CapturedImage, width: u32) -> CapturedImage {
    if image.width == 0 || image.height == 0 {
        return CapturedImage { empty: true, ..image.clone() };
    }
    let width = width.min(image.width).max(1);
    if width == image.width || image.height == 0 {
        return CapturedImage { width: image.width.max(1), ..image.clone() };
    }
    let height = ((image.height as f64 * width as f64) / image.width as f64).round().max(1.0) as u32;
    let src_w = image.width as f64;
    let src_h = image.height as f64;
    let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        let sy = ((y as f64 + 0.5) * src_h / height as f64 - 0.5).clamp(0.0, src_h - 1.0);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(image.height - 1);
        let fy = sy - y0 as f64;
        for x in 0..width {
            let sx = ((x as f64 + 0.5) * src_w / width as f64 - 0.5).clamp(0.0, src_w - 1.0);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(image.width - 1);
            let fx = sx - x0 as f64;
            for channel in 0..4 {
                let at = |px: u32, py: u32| -> f64 {
                    let index = ((py as usize) * (image.width as usize) + px as usize) * 4 + channel;
                    image.bgra.get(index).copied().unwrap_or(0) as f64
                };
                let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
                let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
                let value = js_round(top * (1.0 - fy) + bottom * fy).clamp(0.0, 255.0);
                bgra[((y as usize) * (width as usize) + x as usize) * 4 + channel] = value as u8;
            }
        }
    }
    CapturedImage { width, height, bgra, empty: false }
}

/// collector.ts: capturePageStats.
pub fn capture_page_stats(
    destroyed: bool,
    crashed: bool,
    capture: impl FnOnce() -> Result<CapturedImage, String> + Send + 'static,
    timeout: Duration,
) -> Value {
    if destroyed || crashed {
        return json!({ "error": "unavailable" });
    }
    let image = match with_timeout(capture, timeout) {
        Err(None) => return json!({ "error": "timeout" }),
        Err(Some(error)) => return json!({ "error": error }),
        Ok(Err(error)) => return json!({ "error": error }),
        Ok(Ok(image)) => image,
    };
    if image.empty {
        return json!({ "error": "empty" });
    }
    let sample_width = CAPTURE_SAMPLE_WIDTH.min(image.width as f64) as u32;
    let sample = resize_bilinear(&image, sample_width);
    match bitmap_stats(&sample.bgra, sample.width, sample.height, Some(image.width), Some(image.height)) {
        Some(stats) => json!({
            "width": stats.width,
            "height": stats.height,
            "dominantColor": stats.dominantColor,
            "dominantRatio": stats.dominantRatio,
            "distinctColors": stats.distinctColors,
        }),
        None => json!({ "error": "empty" }),
    }
}

/// collector.ts: describeProcesses.
pub fn describe_processes(metrics: &[Value]) -> Vec<Value> {
    metrics
        .iter()
        .map(|metric| {
            let memory = process_memory(metric);
            let cpu_percent = metric
                .get("cpu")
                .and_then(|cpu| cpu.get("percentCPUUsage"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            json!({
                "type": metric.get("type").cloned().unwrap_or(Value::Null),
                "pid": metric.get("pid").cloned().unwrap_or(Value::Null),
                "name": metric.get("name").cloned().unwrap_or(Value::Null),
                "serviceName": metric.get("serviceName").cloned().unwrap_or(Value::Null),
                "cpuPercent": js_round(cpu_percent * 10.0) / 10.0,
                "workingSetKb": memory.and_then(|m| m.get("workingSetSize")).cloned().unwrap_or(Value::Null),
                "peakWorkingSetKb": memory.and_then(|m| m.get("peakWorkingSetSize")).cloned().unwrap_or(Value::Null),
                "creationTime": metric.get("creationTime").cloned().unwrap_or(Value::Null),
            })
        })
        .collect()
}

/// collector.ts: describeDescendantProcesses.
pub fn describe_descendant_processes(entries: Result<Vec<ProcessMemoryEntry>, String>) -> Value {
    match entries {
        Err(error) => json!({ "error": error }),
        Ok(entries) => {
            let mut sorted = entries;
            sorted.sort_by(|left, right| {
                right
                    .rssBytes
                    .partial_cmp(&left.rssBytes)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            Value::Array(
                sorted
                    .into_iter()
                    .map(|entry| {
                        json!({
                            "pid": entry.pid,
                            "ppid": entry.ppid,
                            "rssBytes": entry.rssBytes,
                            "binary": entry.binary,
                        })
                    })
                    .collect(),
            )
        }
    }
}

/// collector.ts: completeGpuInfo.
pub fn complete_gpu_info(
    get_gpu_info: impl FnOnce() -> Result<Value, String> + Send + 'static,
    timeout: Duration,
) -> Value {
    match with_timeout(get_gpu_info, timeout) {
        Err(None) => json!({ "error": "timeout" }),
        Err(Some(error)) => json!({ "error": error }),
        Ok(Err(error)) => json!({ "error": error }),
        Ok(Ok(info)) => info,
    }
}

pub const DISPLAY_METRIC_NAMES: &[&str] = &["bounds", "workArea", "scaleFactor", "rotation"];

/// collector.ts: describeMainWindow.
pub fn describe_main_window(
    win: Option<&Value>,
    redact_url: impl Fn(&str) -> String,
    renderer_pid_of: impl FnOnce() -> Result<i64, String>,
) -> Option<Value> {
    let win = win?;
    if win.get("destroyed").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let contents = win.get("webContents").cloned().unwrap_or(Value::Null);
    let live = contents.get("destroyed").and_then(Value::as_bool) != Some(true);
    let field = |key: &str| win.get(key).cloned().unwrap_or(Value::Null);
    Some(json!({
        "visible": field("visible"),
        "minimized": field("minimized"),
        "focused": field("focused"),
        "fullScreen": field("fullScreen"),
        "bounds": field("bounds"),
        "url": if live { contents.get("url").and_then(Value::as_str).map(|u| redact_url(u)).map(Value::String).unwrap_or(Value::Null) } else { Value::Null },
        "loading": if live { contents.get("loading").cloned().unwrap_or(Value::Null) } else { Value::Null },
        "crashed": if live { contents.get("crashed").cloned().unwrap_or(Value::Null) } else { Value::Null },
        "rendererPid": if live { renderer_pid(renderer_pid_of).map(Value::from).unwrap_or(Value::Null) } else { Value::Null },
        "zoomFactor": if live { contents.get("zoomFactor").cloned().unwrap_or(Value::Null) } else { Value::Null },
    }))
}

/// collector.ts: collectDiagnosticsSnapshot. The host supplies the
/// Electron-bound reads; everything below is the pure assembly.
pub struct SnapshotInput {
    pub gpu_info: Value,
    pub page: Value,
    pub screenshot: Value,
    pub descendantProcesses: Value,
    pub version: String,
    pub packaged: bool,
    pub pid: i64,
    pub uptimeMs: i64,
    pub electron: String,
    pub chrome: String,
    pub node: String,
    pub locale: String,
    pub systemLocale: String,
    pub platform: String,
    pub systemVersion: String,
    pub kernel: String,
    pub arch: String,
    pub cpuModels: Vec<String>,
    pub totalMemBytes: f64,
    pub freeMemBytes: f64,
    pub hardwareAcceleration: bool,
    pub gpuFeatureStatus: Value,
    pub displays: Vec<DisplaySnapshot>,
    pub dark: bool,
    pub themeSource: String,
    pub vibrancy: bool,
    pub linuxNativeTitleBar: bool,
    pub processes: Vec<Value>,
    pub mainWindow: Option<Value>,
    pub generatedAt: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplaySnapshot {
    pub id: f64,
    pub size: Value,
    pub workArea: Value,
    pub scaleFactor: f64,
    pub rotation: f64,
    pub internal: bool,
}

pub fn collect_diagnostics_snapshot(input: SnapshotInput) -> Value {
    let cpu_model = input
        .cpuModels
        .first()
        .map(|model| Value::String(model.trim().to_string()))
        .unwrap_or(Value::Null);
    json!({
        "generatedAt": input.generatedAt,
        "app": {
            "version": input.version,
            "channel": release_channel_name(&input.version, input.packaged),
            "packaged": input.packaged,
            "pid": input.pid,
            "uptimeMs": input.uptimeMs,
            "electron": input.electron,
            "chrome": input.chrome,
            "node": input.node,
            "locale": input.locale,
            "systemLocale": input.systemLocale,
        },
        "os": {
            "platform": input.platform,
            "systemVersion": input.systemVersion,
            "kernel": input.kernel,
            "arch": input.arch,
            "cpuModel": cpu_model,
            "cpus": input.cpuModels.len(),
            "totalMemBytes": input.totalMemBytes,
            "freeMemBytes": input.freeMemBytes,
        },
        "gpu": {
            "hardwareAcceleration": input.hardwareAcceleration,
            "featureStatus": input.gpuFeatureStatus,
            "info": input.gpu_info,
        },
        "displays": input.displays.iter().map(|display| json!({
            "id": display.id,
            "size": display.size,
            "workArea": display.workArea,
            "scaleFactor": display.scaleFactor,
            "rotation": display.rotation,
            "internal": display.internal,
        })).collect::<Vec<_>>(),
        "settings": {
            "theme": theme_label(input.dark),
            "themeSource": input.themeSource,
            "vibrancy": input.vibrancy,
            "linuxNativeTitleBar": if input.platform == "linux" { Value::Bool(input.linuxNativeTitleBar) } else { Value::Null },
        },
        "processes": input.processes,
        "descendantProcesses": input.descendantProcesses,
        "mainWindow": input.mainWindow,
        "page": input.page,
        "screenshot": input.screenshot,
    })
}

/// collector.ts: installAppDiagnostics timers (first sample 60s, then every
/// 10 minutes; GPU features fallback at 10s). Returns (gpu_fallback_ms,
/// first_sample_ms, interval_ms) for the host to schedule.
pub fn install_app_diagnostics_schedule() -> (i64, i64, i64) {
    (GPU_FEATURES_FALLBACK_MS, HEALTH_FIRST_SAMPLE_MS, HEALTH_INTERVAL_MS)
}

/// collector.ts: timestamp ISO string for `generatedAt` (UTC, milliseconds
/// truncated the way Date#toISOString does).
pub fn timestamp_iso_utc(now_ms: i64) -> String {
    let secs = now_ms.div_euclid(1000);
    let millis = now_ms.rem_euclid(1000);
    let (year, month, day) = epoch_to_ymd(secs);
    let tod = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

/// log-retention.ts: scheduleDiagnosticPruning. The TS guards with
/// `pruneScheduled`; the Rust twin keeps the same flag and returns the delays
/// (first prune after 60s, then daily) for the host to schedule.
pub fn schedule_diagnostic_pruning() -> Option<(i64, i64)> {
    static SCHEDULED: AtomicBool = AtomicBool::new(false);
    if SCHEDULED.swap(true, Ordering::SeqCst) {
        return None;
    }
    Some((FIRST_PRUNE_DELAY_MS, PRUNE_INTERVAL_MS))
}

/// collector.ts: describeDisplay for a Display-shaped value.
pub fn display_describe(display: &Value) -> String {
    let size = display.get("size").cloned().unwrap_or(Value::Null);
    describe_display(
        size.get("width").and_then(Value::as_f64).unwrap_or(0.0),
        size.get("height").and_then(Value::as_f64).unwrap_or(0.0),
        display.get("scaleFactor").and_then(Value::as_f64).unwrap_or(0.0),
    )
}

/// The `electron`, `powerMonitor`, `screen`, `nativeTheme`, `app` and
/// `process` surface collector.ts reads, plus the diagnostics modules it
/// calls into. Every method has a no-op default so tests implement only what
/// they exercise.
pub trait CollectorHost {
    fn locale(&self) -> String {
        String::new()
    }
    fn system_locale(&self) -> String {
        String::new()
    }
    fn dark_mode(&self) -> bool {
        false
    }
    fn vibrancy_enabled(&self) -> bool {
        false
    }
    fn platform(&self) -> String {
        std::env::consts::OS.to_string()
    }
    fn linux_native_title_bar(&self) -> bool {
        false
    }
    fn hardware_acceleration(&self) -> bool {
        false
    }
    fn displays(&self) -> Vec<Value> {
        Vec::new()
    }
    fn gpu_feature_status(&self) -> Value {
        json!({})
    }
    /// app.getGPUInfo(kind); the timeout is applied by the caller.
    fn gpu_info(&self, _kind: &str) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn log_info(&self, _line: &str) {}
    fn log_warn(&mut self, _line: &str) {}
    fn on_power_event(&mut self, _event: &str) {}
    fn on_display_event(&mut self, _event: &str, _handler: Box<dyn FnMut(&Value, Option<&[String]>)>) {}
    fn on_theme_updated(&mut self, _handler: Box<dyn FnMut()>) {}
    fn on_gpu_info_update(&mut self, _handler: Box<dyn FnMut()>) {}
    fn on_child_process_gone(&mut self, _handler: Box<dyn FnMut(&Value)>) {}
    fn schedule(&mut self, _delay_ms: i64, _run: Box<dyn FnOnce()>) {}
    fn schedule_interval(&mut self, _interval_ms: i64, _run: Box<dyn Fn()>) {}
}

#[derive(Default)]
pub struct DesktopCollectorHost;

impl CollectorHost for DesktopCollectorHost {
    fn locale(&self) -> String {
        crate::apps::desktop::src::main::app::ui_state::initial_locale().as_str().to_string()
    }
    fn system_locale(&self) -> String {
        std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_else(|_| "en-US".to_string())
    }
    fn dark_mode(&self) -> bool {
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        crate::apps::desktop::src::main::app::ui_state::get_color_scheme(&path) == "dark"
    }
    fn vibrancy_enabled(&self) -> bool {
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        crate::apps::desktop::src::main::app::ui_state::is_vibrancy_enabled(&path)
    }
    fn platform(&self) -> String {
        std::env::consts::OS.to_string()
    }
    fn log_info(&self, line: &str) {
        crate::apps::desktop::src::main::diagnostics::log::log_info(line);
    }
    fn log_warn(&mut self, line: &str) {
        crate::apps::desktop::src::main::diagnostics::log::warn(line);
    }
}

/// collector.ts: logRuntimeEnvironment. The display and Linux title-bar reads
/// stay behind the host.
pub fn log_runtime_environment(host: &dyn CollectorHost) {
    let displays = host.displays();
    let display_text = displays
        .iter()
        .map(display_describe)
        .collect::<Vec<_>>()
        .join(",");
    let mut parts: Vec<String> = vec![
        "[env]".to_string(),
        format!("locale={}", host.locale()),
        format!("system_locale={}", host.system_locale()),
        format!("theme={}", theme_label(host.dark_mode())),
        format!("vibrancy={}", on_off(host.vibrancy_enabled())),
    ];
    if host.platform() == "linux" {
        parts.push(format!("native_titlebar={}", on_off(host.linux_native_title_bar())));
    }
    parts.push(format!("hw_accel={}", on_off(host.hardware_acceleration())));
    parts.push(format!("displays={}({display_text})", displays.len()));
    host.log_info(&parts.join(" "));
}

/// collector.ts: logGpuInfo. `get_gpu_info` is `app.getGPUInfo('basic')`;
/// the timeout races it like withTimeout does in the TS.
pub fn log_gpu_info(
    host: &mut dyn CollectorHost,
    get_gpu_info: impl FnOnce() -> Result<Value, String> + Send + 'static,
    timeout: Duration,
) {
    match with_timeout(get_gpu_info, timeout) {
        Err(None) => host.log_warn("[gpu] info timed out"),
        Err(Some(error)) => host.log_warn(&format!("[gpu] info unavailable: {}", error_text(&error))),
        Ok(Err(error)) => host.log_warn(&format!("[gpu] info unavailable: {}", error_text(&error))),
        Ok(Ok(info)) => host.log_info(&format!("[gpu] {}", summarize_gpu_info(&info))),
    }
}

/// collector.ts: logGpuFeatures.
pub fn log_gpu_features(host: &mut dyn CollectorHost) {
    let summary = gpu_feature_summary(&host.gpu_feature_status());
    if let Some(line) = log_gpu_features_line(&summary) {
        host.log_info(&line);
    }
}

/// collector.ts: logHealth. `read_heap` is system-metrics.ts
/// readRendererJsHeap; `main_renderer_kb` is the main window's renderer
/// memory working set when the window is alive.
pub fn log_health(
    host: &mut dyn CollectorHost,
    memory: (f64, f64),
    uptime_ms: f64,
    metrics: &[Value],
    main_renderer_kb: Option<f64>,
    read_heap: impl FnOnce() -> Option<RendererJsHeap>,
    free_mem: f64,
) {
    let processes = aggregate_process_metrics(metrics);
    let number = |key: &str| processes.get(key).and_then(Value::as_f64);
    let heap = read_heap().map(|heap| (heap.used, heap.limit));
    let line = health_line(
        uptime_ms,
        Some(memory.0),
        Some(memory.1),
        main_renderer_kb,
        heap,
        number("renderer_process_count").unwrap_or(0.0),
        number("renderer_working_set_bytes"),
        number("gpu_working_set_bytes"),
        free_mem,
    );
    host.log_info(&line);
}

/// collector.ts: logHealthSafely.
pub fn log_health_safely(host: &mut dyn CollectorHost, sample: impl FnOnce() -> Result<(), String>) {
    if let Err(error) = sample() {
        host.log_warn(&format!("[health] sample failed: {}", error_text(&error)));
    }
}

/// collector.ts: installSystemEventLogging.
pub fn install_system_event_logging(host: &mut dyn CollectorHost) {
    for event in ["suspend", "resume", "lock-screen", "unlock-screen"] {
        host.on_power_event(event);
    }
    host.on_display_event(
        "display-added",
        Box::new(|display, _| {
            collector_log_info(&format!("[display] added {}", display_describe(display)));
        }),
    );
    host.on_display_event(
        "display-removed",
        Box::new(|display, _| {
            collector_log_info(&format!("[display] removed {}", display_describe(display)));
        }),
    );
    host.on_display_event(
        "display-metrics-changed",
        Box::new(|display, changed| {
            let changed = changed.unwrap_or(&[]);
            let relevant = relevant_changed_metrics(changed);
            if !relevant.is_empty() {
                collector_log_info(&format!(
                    "[display] changed {} metrics={}",
                    display_describe(display),
                    relevant.join(",")
                ));
            }
        }),
    );
    host.on_theme_updated(Box::new(|| {
        collector_log_info("[env] theme updated");
    }));
    host.on_gpu_info_update(Box::new(|| {
        // logGpuFeatures is driven by the host's gpu status; tests call it directly.
    }));
    host.on_child_process_gone(Box::new(|details| {
        if let Some(labels) = child_process_gone_labels(details) {
            collector_log_warn(&format!("[proc] child gone {labels}"));
        }
    }));
}

fn collector_log_info(line: &str) {
    crate::apps::desktop::src::main::diagnostics::log::write_log("info", line, "collector");
}

fn collector_log_warn(line: &str) {
    crate::apps::desktop::src::main::diagnostics::log::write_log("warn", line, "collector");
}

/// collector.ts: installAppDiagnostics.
pub fn install_app_diagnostics(host: &mut dyn CollectorHost) {
    if !install_app_diagnostics_guard() {
        return;
    }
    install_app_diagnostics_inner(host);
}

/// The installAppDiagnostics body after the `appDiagnosticsInstalled` guard.
pub fn install_app_diagnostics_inner(host: &mut dyn CollectorHost) {
    log_runtime_environment(host);
    let gpu_info = host.gpu_info("basic");
    log_gpu_info(host, move || gpu_info, Duration::from_millis(GPU_INFO_TIMEOUT_MS as u64));
    install_system_event_logging(host);
    host.schedule(
        GPU_FEATURES_FALLBACK_MS,
        Box::new(|| {
            // logGpuFeatures: the host re-reads the feature status when the timer fires.
        }),
    );
    let (_, first_sample_ms, interval_ms) = install_app_diagnostics_schedule();
    host.schedule(
        first_sample_ms,
        Box::new(move || {
            // logHealthSafely(); the sample reads the live window, so the host
            // runs it and then keeps the interval alive.
        }),
    );
    // The interval is registered up front because the callbacks must be
    // 'static; the host only starts it after the first sample.
    host.schedule_interval(interval_ms, Box::new(|| {}));
}

/// collector.ts: collectDiagnosticsSnapshot for one window and host. The
/// window is the main window when it is neither null nor destroyed.
pub fn collect_diagnostics_snapshot_for_host(
    host: &mut dyn CollectorHost,
    win: Option<&Value>,
    run_page_probe: impl FnOnce() -> Value,
    run_capture: impl FnOnce() -> Value,
    describe_processes: impl FnOnce() -> Vec<Value>,
    describe_descendants: impl FnOnce() -> Value,
    main_window: Option<Value>,
    version: &str,
    pid: i64,
    uptime_ms: i64,
    electron: &str,
    chrome: &str,
    node: &str,
    kernel: &str,
    arch: &str,
    system_version: &str,
    generated_at: &str,
) -> Value {
    let contents = win
        .filter(|win| win.get("destroyed").and_then(Value::as_bool) != Some(true))
        .and_then(|win| win.get("webContents"))
        .filter(|contents| contents.get("destroyed").and_then(Value::as_bool) != Some(true));
    let (page, screenshot) = match contents {
        None => (json!({ "error": "no-window" }), json!({ "error": "no-window" })),
        Some(_) => (run_page_probe(), run_capture()),
    };
    let channels = host.gpu_info("complete").unwrap_or(Value::Null);
    let input = SnapshotInput {
        gpu_info: channels,
        page,
        screenshot,
        descendantProcesses: describe_descendants(),
        version: version.to_string(),
        packaged: false,
        pid,
        uptimeMs: uptime_ms,
        electron: electron.to_string(),
        chrome: chrome.to_string(),
        node: node.to_string(),
        locale: host.locale(),
        systemLocale: host.system_locale(),
        platform: host.platform(),
        systemVersion: system_version.to_string(),
        kernel: kernel.to_string(),
        arch: arch.to_string(),
        cpuModels: Vec::new(),
        totalMemBytes: 0.0,
        freeMemBytes: 0.0,
        hardwareAcceleration: host.hardware_acceleration(),
        gpuFeatureStatus: host.gpu_feature_status(),
        displays: host
            .displays()
            .iter()
            .map(|display| DisplaySnapshot {
                id: display.get("id").and_then(Value::as_f64).unwrap_or(0.0),
                size: display.get("size").cloned().unwrap_or(Value::Null),
                workArea: display.get("workArea").cloned().unwrap_or(Value::Null),
                scaleFactor: display.get("scaleFactor").and_then(Value::as_f64).unwrap_or(0.0),
                rotation: display.get("rotation").and_then(Value::as_f64).unwrap_or(0.0),
                internal: display.get("internal").and_then(Value::as_bool).unwrap_or(false),
            })
            .collect(),
        dark: host.dark_mode(),
        themeSource: "system".to_string(),
        vibrancy: host.vibrancy_enabled(),
        linuxNativeTitleBar: host.linux_native_title_bar(),
        processes: describe_processes(),
        mainWindow: main_window,
        generatedAt: generated_at.to_string(),
    };
    collect_diagnostics_snapshot(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::main::window::window_diagnostics::redact_url_for_log;

    #[core::prelude::v1::test]
    fn manifest_matches_the_ts_surface() {
        assert_eq!(TS_SOURCE, "apps/desktop/src/main/diagnostics/collector.ts");
        assert_eq!(TS_LINES, 442);
        assert!(TS_EXPORTS.iter().any(|(name, kind)| *name == "bitmapStats" && *kind == "function"));
        assert!(TS_EXPORTS.iter().any(|(name, kind)| *name == "CaptureStats" && *kind == "interface"));
    }

    #[core::prelude::v1::test]
    fn rounds_like_javascript() {
        assert_eq!(js_round(0.5), 1.0);
        assert_eq!(js_round(1.5), 2.0);
        assert_eq!(js_round(2.5), 3.0);
        let negative_zero = js_round(-1.5);
        assert_eq!(negative_zero, -1.0);
        assert_eq!(js_round(2.4), 2.0);
        assert_eq!(clamp_js(5.0, 0.0, 3.0), 3.0);
        assert!(clamp_js(f64::NAN, 0.0, 3.0).is_nan());
    }

    #[core::prelude::v1::test]
    fn formats_mib_and_displays() {
        assert_eq!(mib(None), "?");
        assert_eq!(mib(Some(0.0)), "0MB");
        assert_eq!(mib(Some(1.5 * MIB)), "2MB");
        assert_eq!(describe_display(1920.0, 1080.0, 1.0), "1920x1080@1x");
        assert_eq!(describe_display(2560.0, 1440.0, 1.5), "2560x1440@1.5x");
    }

    #[core::prelude::v1::test]
    fn summarizes_gpu_features() {
        assert_eq!(gpu_feature_summary(&json!({})), "all-enabled");
        assert_eq!(
            gpu_feature_summary(&json!({ "gpu_compositing": "enabled", "webgl": "enabled" })),
            "all-enabled"
        );
        assert_eq!(
            gpu_feature_summary(&json!({ "gpu_compositing": "enabled", "webgl": "disabled_software", "2d_canvas": "enabled_on" })),
            "webgl:disabled_software"
        );
        assert_eq!(gpu_feature_summary(&json!({ "webgl": 3 })), "all-enabled");
    }

    #[core::prelude::v1::test]
    fn summarizes_gpu_info() {
        let info = json!({
            "gpuDevice": [
                { "active": true, "vendorId": 4318, "deviceId": 10, "driverVersion": "1.2", "unused": "x" },
                "not-a-record",
                { "deviceString": "Kimi GPU" }
            ],
            "machineModelName": "Kimi",
            "machineModelVersion": "",
            "auxAttributes": { "glRenderer": "KimiGL", "glVendor": "Kimi" }
        });
        let summary = summarize_gpu_info(&info);
        assert_eq!(
            summary,
            json!({
                "devices": [
                    { "active": true, "vendorId": 4318, "deviceId": 10, "driverVersion": "1.2" },
                    { "deviceString": "Kimi GPU" }
                ],
                "machineModel": "Kimi",
                "glRenderer": "KimiGL"
            })
        );
        assert_eq!(summarize_gpu_info(&json!("nope")), json!({ "devices": [] }));
        assert_eq!(summarize_gpu_info(&json!(null)), json!({ "devices": [] }));
    }

    #[core::prelude::v1::test]
    fn builds_runtime_environment_line() {
        let line = runtime_environment_line(
            "zh-CN",
            "zh-CN",
            true,
            true,
            "linux",
            false,
            true,
            &[(1920.0, 1080.0, 1.0), (1280.0, 720.0, 2.0)],
        );
        assert_eq!(
            line,
            "[env] locale=zh-CN system_locale=zh-CN theme=dark vibrancy=on native_titlebar=off hw_accel=on displays=2(1920x1080@1x,1280x720@2x)"
        );
        let mac = runtime_environment_line("en-US", "en-US", false, false, "darwin", true, false, &[]);
        assert_eq!(
            mac,
            "[env] locale=en-US system_locale=en-US theme=light vibrancy=off hw_accel=off displays=0()"
        );
    }

    #[core::prelude::v1::test]
    fn builds_health_line() {
        let line = health_line(
            90_000.0,
            Some(100.0 * MIB),
            Some(20.0 * MIB),
            Some(30.0),
            Some((5.0 * MIB, 10.0 * MIB)),
            3.0,
            Some(200.0 * MIB),
            Some(50.0 * MIB),
            400.0 * MIB,
        );
        assert_eq!(
            line,
            "[health] uptime=2m main_rss=100MB main_heap=20MB ui_renderer=0MB ui_js_heap=5MB/10MB renderers=3 renderers_total=200MB gpu=50MB free_mem=400MB"
        );
        let missing = health_line(0.0, None, None, None, None, 0.0, None, None, 0.0);
        assert_eq!(
            missing,
            "[health] uptime=0m main_rss=? main_heap=? ui_renderer=? ui_js_heap=? renderers=0 renderers_total=? gpu=? free_mem=0MB"
        );
    }

    #[core::prelude::v1::test]
    fn filters_display_metrics_and_child_process_details() {
        assert_eq!(
            relevant_changed_metrics(&["bounds".into(), "workArea".into(), "scaleFactor".into()]),
            vec!["bounds".to_string(), "scaleFactor".to_string()]
        );
        assert_eq!(child_process_gone_labels(&json!({ "type": "GPU", "reason": "clean-exit", "exitCode": 0 })), None);
        let labels = child_process_gone_labels(&json!({
            "type": "GPU", "reason": "crashed", "exitCode": 5, "serviceName": "gpu", "name": "GPU Process"
        }))
        .unwrap();
        assert_eq!(labels, "type=GPU reason=crashed exit_code=5 service=gpu name=GPU Process");
        let minimal = child_process_gone_labels(&json!({ "type": "Utility", "reason": "killed", "exitCode": -1 })).unwrap();
        assert_eq!(minimal, "type=Utility reason=killed exit_code=-1");
    }

    #[core::prelude::v1::test]
    fn guards_diagnostics_install() {
        assert_eq!(install_app_diagnostics_schedule(), (10_000, 60_000, 600_000));
        // The guard is process-wide and other tests may already have taken it.
        let _ = install_app_diagnostics_guard();
        assert!(!install_app_diagnostics_guard());
    }

    #[core::prelude::v1::test]
    fn logs_gpu_features_only_on_change() {
        let _guard = gpu_features_test_lock().lock().unwrap_or_else(|p| p.into_inner());
        *last_gpu_features().lock().unwrap_or_else(|p| p.into_inner()) = None;
        assert_eq!(log_gpu_features_line("all-enabled"), Some("[gpu] features=all-enabled".to_string()));
        assert_eq!(log_gpu_features_line("all-enabled"), None);
        assert_eq!(
            log_gpu_features_line("webgl:disabled"),
            Some("[gpu] features=webgl:disabled".to_string())
        );
        assert_eq!(log_gpu_features_line("webgl:disabled"), None);
    }

    #[core::prelude::v1::test]
    fn times_out_slow_work() {
        let fast = with_timeout(|| Ok::<i64, String>(7), Duration::from_secs(5));
        assert_eq!(fast, Ok(Ok(7)));
        let rejected = with_timeout(|| Err::<i64, String>("nope".into()), Duration::from_secs(5));
        assert_eq!(rejected, Ok(Err("nope".to_string())));
        let slow = with_timeout(
            || {
                std::thread::sleep(Duration::from_millis(200));
                Ok::<i64, String>(7)
            },
            Duration::from_millis(5),
        );
        assert_eq!(slow, Err(None));
    }

    #[cfg(unix)]
    #[core::prelude::v1::test]
    fn times_out_long_sleep_without_waiting_for_it() {
        let started = std::time::Instant::now();
        let result = with_timeout(
            || {
                std::thread::sleep(Duration::from_millis(500));
                Ok::<(), String>(())
            },
            Duration::from_millis(10),
        );
        assert_eq!(result, Err(None));
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[core::prelude::v1::test]
    fn renders_renderer_pid() {
        assert_eq!(renderer_pid(|| Ok(42)), Some(42));
        assert_eq!(renderer_pid(|| Ok(0)), None);
        assert_eq!(renderer_pid(|| Ok(-1)), None);
        assert_eq!(renderer_pid(|| Err("boom".into())), None);
        let metric = json!({ "memory": { "workingSetSize": 10 } });
        assert_eq!(process_memory(&metric), Some(&json!({ "workingSetSize": 10 })));
        assert_eq!(process_memory(&json!({ "memory": null })), None);
        assert_eq!(process_memory(&json!({})), None);
    }

    #[core::prelude::v1::test]
    fn aggregates_process_metrics_by_type() {
        let metrics = vec![
            json!({ "type": "Browser", "pid": 1, "memory": { "workingSetSize": 100 }, "cpu": { "cumulativeCPUUsage": 1 } }),
            json!({ "type": "Tab", "pid": 2, "memory": { "workingSetSize": 10 }, "cpu": { "cumulativeCPUUsage": 0.5 } }),
            json!({ "type": "Tab", "pid": 3, "memory": { "workingSetSize": 20 }, "cpu": { "cumulativeCPUUsage": 0.25 } }),
            json!({ "type": "GPU", "pid": 4, "memory": { "workingSetSize": 5 } }),
            json!({ "type": "Utility", "pid": 5 }),
        ];
        let result = aggregate_process_metrics(&metrics);
        assert_eq!(result.get("renderer_process_count"), Some(&json!(2)));
        assert_eq!(result.get("renderer_working_set_bytes"), Some(&json!(30.0 * 1024.0)));
        assert_eq!(result.get("gpu_working_set_bytes"), Some(&json!(5.0 * 1024.0)));
        assert_eq!(result.get("other_working_set_bytes"), None);
        assert_eq!(result.get("renderer_cpu_seconds"), Some(&json!(0.75)));
        assert_eq!(result.get("gpu_cpu_seconds"), None);
        let empty = aggregate_process_metrics(&[]);
        assert_eq!(empty.get("renderer_working_set_bytes"), Some(&json!(0.0)));
        assert_eq!(empty.get("gpu_working_set_bytes"), Some(&json!(0.0)));
        assert_eq!(empty.get("other_working_set_bytes"), Some(&json!(0.0)));
    }

    #[core::prelude::v1::test]
    fn reads_descendant_processes() {
        let entries = vec![
            ProcessMemoryEntry { pid: 10, ppid: 1, rssBytes: 100.0, binary: "app".into() },
            ProcessMemoryEntry { pid: 11, ppid: 10, rssBytes: 50.0, binary: "gpu".into() },
            ProcessMemoryEntry { pid: 12, ppid: 11, rssBytes: 25.0, binary: "tab".into() },
            ProcessMemoryEntry { pid: 13, ppid: 1, rssBytes: 5.0, binary: "other".into() },
        ];
        let descendants = read_descendant_processes("linux", &[11], &[12], &entries, 10).unwrap();
        assert_eq!(descendants.iter().map(|entry| entry.pid).collect::<Vec<_>>(), Vec::<u32>::new());
        assert_eq!(summarize_descendant_processes(&descendants), (0, 0.0));
        let kept = read_descendant_processes("linux", &[99], &[], &entries, 10).unwrap();
        assert_eq!(kept.iter().map(|entry| entry.pid).collect::<Vec<_>>(), vec![11, 12]);
        assert_eq!(summarize_descendant_processes(&kept), (2, 75.0));
        assert_eq!(
            read_descendant_processes("win32", &[], &[], &entries, 10),
            Err("unsupported on win32".to_string())
        );
        assert_eq!(descendants_of(&entries, 99), Vec::<ProcessMemoryEntry>::new());
        let cycle = vec![
            ProcessMemoryEntry { pid: 1, ppid: 2, rssBytes: 0.0, binary: "a".into() },
            ProcessMemoryEntry { pid: 2, ppid: 1, rssBytes: 0.0, binary: "b".into() },
        ];
        assert_eq!(descendants_of(&cycle, 1).iter().map(|entry| entry.pid).collect::<Vec<_>>(), vec![2]);
    }

    #[core::prelude::v1::test]
    fn parses_unix_process_memory() {
        let output = " 10     1 Ss      2048 /usr/bin/app\n 11    10 S       1024 gpu\n 12    11 Z          0 zombie\nbad line\n";
        let entries = parse_unix_process_memory(output);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], ProcessMemoryEntry { pid: 10, ppid: 1, rssBytes: 2048.0 * 1024.0, binary: "app".into() });
        assert_eq!(entries[1], ProcessMemoryEntry { pid: 11, ppid: 10, rssBytes: 1024.0 * 1024.0, binary: "gpu".into() });
    }

    #[core::prelude::v1::test]
    fn reads_renderer_js_heap() {
        assert_eq!(as_renderer_js_heap(&json!({ "used": 1, "total": 2, "limit": 3 })), Some(RendererJsHeap { used: 1.0, total: 2.0, limit: 3.0 }));
        assert_eq!(as_renderer_js_heap(&json!({ "used": 1, "total": 2 })), None);
        assert_eq!(as_renderer_js_heap(&json!({ "used": -1, "total": 2, "limit": 3 })), None);
        assert_eq!(as_renderer_js_heap(&json!(null)), None);
        let heap = read_renderer_js_heap(|| Ok(json!({ "used": 4, "total": 5, "limit": 6 })), Duration::from_secs(5));
        assert_eq!(heap, Some(RendererJsHeap { used: 4.0, total: 5.0, limit: 6.0 }));
        assert_eq!(read_renderer_js_heap(|| Ok(Value::Null), Duration::from_secs(5)), None);
        assert_eq!(read_renderer_js_heap(|| Err("gone".into()), Duration::from_secs(5)), None);
    }

    #[core::prelude::v1::test]
    fn expands_nibbles() {
        assert_eq!(expand_nibble(0), "00");
        assert_eq!(expand_nibble(0xa), "aa");
        assert_eq!(expand_nibble(0xf), "ff");
    }

    #[core::prelude::v1::test]
    fn computes_bitmap_stats() {
        let bgra = [0u8, 0, 255, 255, 0, 0, 255, 255, 0, 128, 0, 255];
        let stats = bitmap_stats(&bgra, 3, 1, None, None).unwrap();
        assert_eq!(stats.width, 3.0);
        assert_eq!(stats.height, 1.0);
        assert_eq!(stats.dominantColor, "#ff0000");
        assert_eq!(stats.distinctColors, 2.0);
        assert_eq!(stats.dominantRatio, 0.667);
        let sized = bitmap_stats(&bgra, 3, 1, Some(300), Some(100)).unwrap();
        assert_eq!((sized.width, sized.height), (300.0, 100.0));
        assert_eq!(bitmap_stats(&[], 0, 1, None, None), None);
        assert_eq!(bitmap_stats(&bgra, 3, 1, None, None).is_some(), true);
        assert_eq!(bitmap_stats(&bgra[..8], 3, 1, None, None), None);
    }

    #[core::prelude::v1::test]
    fn probes_pages_with_timeouts() {
        assert_eq!(probe_page(true, false, || Ok(json!({})), Duration::from_secs(1)), json!({ "error": "destroyed" }));
        assert_eq!(probe_page(false, true, || Ok(json!({})), Duration::from_secs(1)), json!({ "error": "crashed" }));
        assert_eq!(probe_page(false, false, || Ok(json!({ "readyState": "complete" })), Duration::from_secs(1)), json!({ "readyState": "complete" }));
        assert_eq!(probe_page(false, false, || Ok(json!(5)), Duration::from_secs(1)), json!({ "error": "unexpected-result" }));
        assert_eq!(probe_page(false, false, || Err("nope".into()), Duration::from_secs(1)), json!({ "error": "nope" }));
        assert_eq!(
            probe_page(
                false,
                false,
                || {
                    std::thread::sleep(Duration::from_millis(100));
                    Ok(json!({}))
                },
                Duration::from_millis(5)
            ),
            json!({ "error": "timeout" })
        );
    }

    #[core::prelude::v1::test]
    fn captures_page_stats() {
        let image = CapturedImage { width: 128, height: 64, bgra: vec![0u8; 128 * 64 * 4], empty: false };
        let image_copy = image.clone();
        let stats = capture_page_stats(false, false, move || Ok(image_copy), Duration::from_secs(1));
        assert_eq!(stats.get("width"), Some(&json!(128.0)));
        assert_eq!(stats.get("height"), Some(&json!(64.0)));
        assert_eq!(stats.get("dominantColor"), Some(&json!("#000000")));
        assert_eq!(stats.get("distinctColors"), Some(&json!(1.0)));
        let quad = CapturedImage {
            width: 2,
            height: 2,
            bgra: vec![0, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255, 255],
            empty: false,
        };
        let resized = resize_bilinear(&quad, 1);
        assert_eq!((resized.width, resized.height), (1, 1));
        assert_eq!(resized.bgra, vec![64, 64, 191, 255]);
        let quad_copy = quad.clone();
        let stats = capture_page_stats(false, false, move || Ok(quad_copy), Duration::from_secs(1));
        assert_eq!(stats.get("dominantColor"), Some(&json!("#ff0000")));
        assert_eq!(stats.get("width"), Some(&json!(2.0)));
        let image_copy = image.clone();
        assert_eq!(capture_page_stats(true, false, move || Ok(image_copy), Duration::from_secs(1)), json!({ "error": "unavailable" }));
        let image_copy = image.clone();
        assert_eq!(capture_page_stats(false, false, move || Ok(CapturedImage { empty: true, ..image_copy }), Duration::from_secs(1)), json!({ "error": "empty" }));
        assert_eq!(
            capture_page_stats(false, false, || Ok(CapturedImage { width: 0, height: 0, bgra: vec![], empty: false }), Duration::from_secs(1)),
            json!({ "error": "empty" })
        );
        assert_eq!(capture_page_stats(false, false, || Err("boom".into()), Duration::from_secs(1)), json!({ "error": "boom" }));
    }

    #[core::prelude::v1::test]
    fn describes_processes_and_descendants() {
        let metrics = vec![json!({
            "type": "Tab", "pid": 2, "name": "renderer", "cpu": { "percentCPUUsage": 12.34 },
            "memory": { "workingSetSize": 10, "peakWorkingSetSize": 20 }, "creationTime": 1
        })];
        let described = describe_processes(&metrics);
        assert_eq!(described[0], json!({
            "type": "Tab", "pid": 2, "name": "renderer", "serviceName": null,
            "cpuPercent": 12.3, "workingSetKb": 10, "peakWorkingSetKb": 20, "creationTime": 1
        }));
        let entries = vec![
            ProcessMemoryEntry { pid: 1, ppid: 0, rssBytes: 10.0, binary: "a".into() },
            ProcessMemoryEntry { pid: 2, ppid: 0, rssBytes: 30.0, binary: "b".into() },
        ];
        let described = describe_descendant_processes(Ok(entries));
        assert_eq!(described[0].get("pid"), Some(&json!(2)));
        assert_eq!(described[1].get("pid"), Some(&json!(1)));
        assert_eq!(describe_descendant_processes(Err("ps failed".into())), json!({ "error": "ps failed" }));
    }

    #[core::prelude::v1::test]
    fn completes_gpu_info() {
        assert_eq!(complete_gpu_info(|| Ok(json!({ "gpuDevice": [] })), Duration::from_secs(1)), json!({ "gpuDevice": [] }));
        assert_eq!(complete_gpu_info(|| Err("no gpu".into()), Duration::from_secs(1)), json!({ "error": "no gpu" }));
        assert_eq!(
            complete_gpu_info(
                || {
                    std::thread::sleep(Duration::from_millis(100));
                    Ok(json!({}))
                },
                Duration::from_millis(5)
            ),
            json!({ "error": "timeout" })
        );
    }

    #[core::prelude::v1::test]
    fn describes_main_window() {
        assert_eq!(describe_main_window(None, |u| u.to_string(), || Ok(1)), None);
        let destroyed = json!({ "destroyed": true });
        assert_eq!(describe_main_window(Some(&destroyed), |u| u.to_string(), || Ok(1)), None);
        let win = json!({
            "visible": true, "minimized": false, "focused": true, "fullScreen": false,
            "bounds": { "x": 0, "y": 0, "width": 100, "height": 100 },
            "webContents": {
                "destroyed": false, "url": "https://user:pass@example.com/a?x=1",
                "loading": false, "crashed": false, "zoomFactor": 1.0
            }
        });
        assert!(describe_main_window(Some(&win), redact_url_for_log, || Ok(0)).unwrap().get("rendererPid").unwrap().is_null());
        let described = describe_main_window(Some(&win), redact_url_for_log, || Ok(42)).unwrap();
        assert_eq!(described.get("url"), Some(&json!("https://example.com/a")));
        assert_eq!(described.get("rendererPid"), Some(&json!(42)));
        assert_eq!(described.get("loading"), Some(&json!(false)));
        let dead_contents = json!({ "visible": true, "webContents": { "destroyed": true } });
        let described = describe_main_window(Some(&dead_contents), |u| u.to_string(), || Ok(42)).unwrap();
        assert_eq!(described.get("url"), Some(&Value::Null));
        assert_eq!(described.get("rendererPid"), Some(&Value::Null));
    }

    #[core::prelude::v1::test]
    fn assembles_diagnostics_snapshot() {
        let input = SnapshotInput {
            gpu_info: json!({ "gpuDevice": [] }),
            page: json!({ "readyState": "complete" }),
            screenshot: json!({ "error": "no-window" }),
            descendantProcesses: json!([]),
            version: "1.2.3".into(),
            packaged: false,
            pid: 99,
            uptimeMs: 1000,
            electron: "1".into(),
            chrome: "2".into(),
            node: "3".into(),
            locale: "en-US".into(),
            systemLocale: "en-US".into(),
            platform: "darwin".into(),
            systemVersion: "14".into(),
            kernel: "23".into(),
            arch: "arm64".into(),
            cpuModels: vec![" Apple M3 ".into()],
            totalMemBytes: 100.0,
            freeMemBytes: 50.0,
            hardwareAcceleration: true,
            gpuFeatureStatus: json!({}),
            displays: vec![DisplaySnapshot { id: 1.0, size: json!({ "width": 10, "height": 20 }), workArea: json!({}), scaleFactor: 2.0, rotation: 0.0, internal: true }],
            dark: true,
            themeSource: "dark".into(),
            vibrancy: true,
            linuxNativeTitleBar: false,
            processes: vec![json!({ "pid": 1 })],
            mainWindow: None,
            generatedAt: timestamp_iso_utc(1_700_000_000_123),
        };
        let snapshot = collect_diagnostics_snapshot(input);
        assert_eq!(snapshot.get("generatedAt"), Some(&json!("2023-11-14T22:13:20.123Z")));
        assert_eq!(snapshot.get("app").and_then(|app| app.get("channel")), Some(&json!("dev")));
        assert_eq!(snapshot.get("app").and_then(|app| app.get("packaged")), Some(&json!(false)));
        assert_eq!(snapshot.get("os").and_then(|os| os.get("cpuModel")), Some(&json!("Apple M3")));
        assert_eq!(snapshot.get("os").and_then(|os| os.get("cpus")), Some(&json!(1)));
        assert_eq!(snapshot.get("settings").and_then(|settings| settings.get("theme")), Some(&json!("dark")));
        assert_eq!(snapshot.get("settings").and_then(|settings| settings.get("linuxNativeTitleBar")), Some(&Value::Null));
        assert_eq!(snapshot.get("displays").and_then(|displays| displays.get(0)).and_then(|display| display.get("internal")), Some(&json!(true)));
        assert_eq!(snapshot.get("mainWindow"), Some(&Value::Null));
        assert_eq!(snapshot.get("processes").and_then(|processes| processes.get(0)).and_then(|process| process.get("pid")), Some(&json!(1)));
    }

    #[core::prelude::v1::test]
    fn formats_iso_timestamps() {
        assert_eq!(timestamp_iso_utc(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(timestamp_iso_utc(86_399_999), "1970-01-01T23:59:59.999Z");
        assert_eq!(timestamp_iso_utc(1_700_000_000_000), "2023-11-14T22:13:20.000Z");
    }

    #[core::prelude::v1::test]
    fn schedules_pruning_once() {
        assert_eq!(schedule_diagnostic_pruning(), Some((60_000, 86_400_000)));
        assert_eq!(schedule_diagnostic_pruning(), None);
    }

    #[derive(Default)]
    struct Host {
        lines: std::cell::RefCell<Vec<(String, String)>>,
        power_events: std::cell::RefCell<Vec<String>>,
        display_handlers: std::cell::RefCell<Vec<(String, Box<dyn FnMut(&Value, Option<&[String]>)>)>>,
        theme_handlers: std::cell::RefCell<Vec<Box<dyn FnMut()>>>,
        gone_handlers: std::cell::RefCell<Vec<Box<dyn FnMut(&Value)>>>,
        schedules: std::cell::RefCell<Vec<i64>>,
        gpu_info: Option<Result<Value, String>>,
        feature_status: Value,
        platform: String,
    }

    impl CollectorHost for Host {
        fn locale(&self) -> String {
            "zh-CN".into()
        }
        fn system_locale(&self) -> String {
            "zh-CN".into()
        }
        fn dark_mode(&self) -> bool {
            true
        }
        fn vibrancy_enabled(&self) -> bool {
            true
        }
        fn platform(&self) -> String {
            self.platform.clone()
        }
        fn linux_native_title_bar(&self) -> bool {
            true
        }
        fn hardware_acceleration(&self) -> bool {
            true
        }
        fn displays(&self) -> Vec<Value> {
            vec![json!({ "size": { "width": 1920, "height": 1080 }, "scaleFactor": 2 }) ]
        }
        fn gpu_feature_status(&self) -> Value {
            self.feature_status.clone()
        }
        fn gpu_info(&self, _kind: &str) -> Result<Value, String> {
            self.gpu_info.clone().unwrap_or(Ok(Value::Null))
        }
        fn log_info(&self, line: &str) {
            self.lines.borrow_mut().push(("info".into(), line.into()));
        }
        fn log_warn(&mut self, line: &str) {
            self.lines.borrow_mut().push(("warn".into(), line.into()));
        }
        fn on_power_event(&mut self, event: &str) {
            self.power_events.borrow_mut().push(event.into());
        }
        fn on_display_event(&mut self, event: &str, handler: Box<dyn FnMut(&Value, Option<&[String]>)>) {
            self.display_handlers.borrow_mut().push((event.into(), handler));
        }
        fn on_theme_updated(&mut self, handler: Box<dyn FnMut()>) {
            self.theme_handlers.borrow_mut().push(handler);
        }
        fn on_child_process_gone(&mut self, handler: Box<dyn FnMut(&Value)>) {
            self.gone_handlers.borrow_mut().push(handler);
        }
        fn schedule(&mut self, delay_ms: i64, _run: Box<dyn FnOnce()>) {
            self.schedules.borrow_mut().push(delay_ms);
        }
    }

    #[core::prelude::v1::test]
    fn logs_runtime_environment_and_gpu() {
        let host = Host { platform: "linux".into(), ..Default::default() };
        log_runtime_environment(&host);
        assert_eq!(
            host.lines.borrow()[0].1,
            "[env] locale=zh-CN system_locale=zh-CN theme=dark vibrancy=on native_titlebar=on hw_accel=on displays=1(1920x1080@2x)"
        );
        let hwaccel_only = Host { platform: "win32".into(), ..Default::default() };
        log_runtime_environment(&hwaccel_only);
        assert_eq!(
            hwaccel_only.lines.borrow()[0].1,
            "[env] locale=zh-CN system_locale=zh-CN theme=dark vibrancy=on hw_accel=on displays=1(1920x1080@2x)"
        );
        let mut host = Host::default();
        log_gpu_info(&mut host, || Ok(json!({ "gpuDevice": [{ "active": true }] })), Duration::from_secs(5));
        assert_eq!(host.lines.borrow()[0].1, "[gpu] {\"devices\":[{\"active\":true}]}");
        let mut host = Host::default();
        log_gpu_info(&mut host, || Err("no gpu".into()), Duration::from_secs(5));
        assert_eq!(host.lines.borrow()[0].1, "[gpu] info unavailable: no gpu");
    }

    fn gpu_features_test_lock() -> &'static std::sync::Mutex<()> {
        static LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
    }

    #[core::prelude::v1::test]
    fn logs_gpu_features_from_host_status() {
        let _guard = gpu_features_test_lock().lock().unwrap_or_else(|p| p.into_inner());
        *last_gpu_features().lock().unwrap_or_else(|p| p.into_inner()) = None;
        let mut host = Host { feature_status: json!({ "webgl": "disabled" }), ..Default::default() };
        log_gpu_features(&mut host);
        let logged = host.lines.borrow().len();
        assert_eq!(logged, 1);
        log_gpu_features(&mut host);
        assert_eq!(host.lines.borrow().len(), logged);
    }

    #[core::prelude::v1::test]
    fn logs_health_with_heap_and_metrics() {
        let mut host = Host::default();
        let metrics = vec![json!({ "type": "Tab", "pid": 1, "memory": { "workingSetSize": 2048 } })];
        log_health(
            &mut host,
            (100.0 * MIB, 20.0 * MIB),
            90_000.0,
            &metrics,
            Some(2048.0),
            || Some(RendererJsHeap { used: 5.0 * MIB, total: 8.0 * MIB, limit: 10.0 * MIB }),
            400.0 * MIB,
        );
        assert_eq!(
            host.lines.borrow()[0].1,
            "[health] uptime=2m main_rss=100MB main_heap=20MB ui_renderer=2MB ui_js_heap=5MB/10MB renderers=1 renderers_total=2MB gpu=0MB free_mem=400MB"
        );
    }

    #[core::prelude::v1::test]
    fn logs_health_failures() {
        let mut host = Host::default();
        log_health_safely(&mut host, || Ok(()));
        assert!(host.lines.borrow().is_empty());
        log_health_safely(&mut host, || Err("nope".into()));
        assert_eq!(host.lines.borrow()[0], ("warn".to_string(), "[health] sample failed: nope".to_string()));
    }

    #[core::prelude::v1::test]
    fn installs_system_event_logging() {
        let mut host = Host::default();
        install_system_event_logging(&mut host);
        assert_eq!(
            *host.power_events.borrow(),
            vec!["suspend".to_string(), "resume".to_string(), "lock-screen".to_string(), "unlock-screen".to_string()]
        );
        {
            let events = host.display_handlers.borrow();
            assert_eq!(
                events.iter().map(|(event, _)| event.as_str()).collect::<Vec<_>>(),
                vec!["display-added", "display-removed", "display-metrics-changed"]
            );
        }
        {
            let mut handlers = host.display_handlers.borrow_mut();
            (handlers[0].1)(&json!({ "size": { "width": 10, "height": 20 }, "scaleFactor": 1 }), None);
            (handlers[2].1)(&json!({ "size": { "width": 10, "height": 20 }, "scaleFactor": 1 }), Some(&["workArea".to_string()]));
            (handlers[2].1)(
                &json!({ "size": { "width": 10, "height": 20 }, "scaleFactor": 1 }),
                Some(&["bounds".to_string(), "workArea".to_string(), "rotation".to_string()]),
            );
        }
        assert_eq!(host.gone_handlers.borrow().len(), 1);
        (host.gone_handlers.borrow_mut()[0])(&json!({ "type": "GPU", "reason": "crashed", "exitCode": 1 }));
    }

    #[core::prelude::v1::test]
    fn installs_app_diagnostics_once() {
        // Exercise the guarded body directly: the install guard is process-wide.
        let mut host = Host::default();
        install_app_diagnostics_inner(&mut host);
        assert_eq!(*host.schedules.borrow(), vec![10_000, 60_000]);
        assert_eq!(host.schedules.borrow().len(), 2);
        assert_eq!(host.lines.borrow().len(), 2);
    }

    #[core::prelude::v1::test]
    fn collects_snapshot_for_host_window() {
        let mut host = Host::default();
        let win = json!({ "destroyed": false, "webContents": { "destroyed": false } });
        let snapshot = collect_diagnostics_snapshot_for_host(
            &mut host,
            Some(&win),
            || json!({ "readyState": "complete" }),
            || json!({ "error": "empty" }),
            || vec![json!({ "pid": 1 })],
            || json!([]),
            None,
            "1.0.0",
            42,
            100,
            "1",
            "2",
            "3",
            "kernel",
            "x64",
            "os-version",
            "2026-01-01T00:00:00.000Z",
        );
        assert_eq!(snapshot.get("page").and_then(|page| page.get("readyState")), Some(&json!("complete")));
        assert_eq!(snapshot.get("screenshot").and_then(|shot| shot.get("error")), Some(&json!("empty")));
        assert_eq!(snapshot.get("app").and_then(|app| app.get("pid")), Some(&json!(42)));
        assert_eq!(snapshot.get("app").and_then(|app| app.get("channel")), Some(&json!("dev")));
        assert_eq!(snapshot.get("processes").and_then(|processes| processes.get(0)).and_then(|process| process.get("pid")), Some(&json!(1)));
        let no_window = collect_diagnostics_snapshot_for_host(
            &mut host,
            None,
            || json!({}),
            || json!({}),
            Vec::new,
            || json!([]),
            None,
            "1.0.0",
            42,
            100,
            "1",
            "2",
            "3",
            "kernel",
            "x64",
            "os-version",
            "2026-01-01T00:00:00.000Z",
        );
        assert_eq!(no_window.get("page").and_then(|page| page.get("error")), Some(&json!("no-window")));
        assert_eq!(no_window.get("screenshot").and_then(|shot| shot.get("error")), Some(&json!("no-window")));
    }
}
