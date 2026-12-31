use std::ffi::{c_char, c_void};

#[repr(C)]
#[derive(Default)]
struct TaskInfo { sizes_and_times: [u64; 6], counters: [i32; 12] }
#[repr(C)]
#[derive(Default)]
struct TimeValue { seconds: i64, microseconds: i32 }
#[repr(C)]
#[derive(Default)]
struct Usage { user: TimeValue, system: TimeValue, counters: [i64; 14] }

#[link(name = "proc")]
extern "C" { fn proc_pidinfo(pid: i32, flavor: i32, argument: u64, buffer: *mut c_void, size: i32) -> i32; }
#[link(name = "System")]
extern "C" {
    fn getrusage(who: i32, usage: *mut Usage) -> i32;
    fn mach_host_self() -> u32;
    fn host_statistics(host: u32, flavor: i32, output: *mut i32, count: *mut u32) -> i32;
    fn host_page_size(host: u32, size: *mut u32) -> i32;
    fn sysctlbyname(name: *const c_char, old: *mut c_void, length: *mut usize, new: *mut c_void, new_length: usize) -> i32;
}

pub fn rss_bytes() -> Option<u64> {
    let mut info = TaskInfo::default();
    let size = std::mem::size_of::<TaskInfo>() as i32;
    let read = unsafe { proc_pidinfo(std::process::id() as i32, 4, 0, (&mut info as *mut TaskInfo).cast(), size) };
    (read == size).then_some(info.sizes_and_times[1])
}

pub fn cpu_times_us() -> Option<(u64, u64)> {
    let mut usage = Usage::default();
    if unsafe { getrusage(0, &mut usage) } != 0 { return None; }
    fn micros(value: TimeValue) -> Option<u64> {
        u64::try_from(value.seconds).ok()?.checked_mul(1_000_000)?.checked_add(u64::try_from(value.microseconds).ok()?)
    }
    Some((micros(usage.user)?, micros(usage.system)?))
}

pub fn phys_memory_bytes() -> Option<(u64, u64)> {
    let mut total = 0_u64;
    let mut length = std::mem::size_of_val(&total);
    if unsafe { sysctlbyname(c"hw.memsize".as_ptr(), (&mut total as *mut u64).cast(), &mut length, std::ptr::null_mut(), 0) } != 0 || length != 8 { return None; }
    static HOST: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let host = *HOST.get_or_init(|| unsafe { mach_host_self() });
    let mut page_size = 0_u32;
    let mut statistics = [0_u32; 32];
    let mut count = statistics.len() as u32;
    if unsafe { host_page_size(host, &mut page_size) } != 0 || unsafe { host_statistics(host, 2, statistics.as_mut_ptr().cast(), &mut count) } != 0 || count == 0 { return None; }
    Some(((statistics[0] as u64).saturating_mul(page_size as u64), total))
}
