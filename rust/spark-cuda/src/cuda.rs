use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use libloading::Library;

static NVRTC_LOADED: AtomicBool = AtomicBool::new(false);

pub fn nvrtc_was_loaded() -> bool {
    NVRTC_LOADED.load(Ordering::Relaxed)
}

pub type CuResult = c_int;
pub type CuDevice = c_int;
pub type CuContext = *mut c_void;
pub type CuModule = *mut c_void;
pub type CuFunction = *mut c_void;
pub type CuStream = *mut c_void;
pub type CuEvent = *mut c_void;
pub type CuGraph = *mut c_void;
pub type CuGraphExec = *mut c_void;
pub type CuDevicePtr = u64;
pub type NvrtcProgram = *mut c_void;

pub const CU_STREAM_CAPTURE_MODE_GLOBAL: c_int = 0;

struct NvrtcApi {
    _nvrtc: Library,
    _nvrtc_builtins: Option<Library>,
    nvrtc_create_program: unsafe extern "C" fn(
        *mut NvrtcProgram,
        *const c_char,
        *const c_char,
        c_int,
        *const *const c_char,
        *const *const c_char,
    ) -> c_int,
    nvrtc_destroy_program: unsafe extern "C" fn(*mut NvrtcProgram) -> c_int,
    nvrtc_compile_program: unsafe extern "C" fn(NvrtcProgram, c_int, *const *const c_char) -> c_int,
    nvrtc_get_ptx_size: unsafe extern "C" fn(NvrtcProgram, *mut usize) -> c_int,
    nvrtc_get_ptx: unsafe extern "C" fn(NvrtcProgram, *mut c_char) -> c_int,
    nvrtc_get_program_log_size: unsafe extern "C" fn(NvrtcProgram, *mut usize) -> c_int,
    nvrtc_get_program_log: unsafe extern "C" fn(NvrtcProgram, *mut c_char) -> c_int,
    nvrtc_get_cubin_size: Option<unsafe extern "C" fn(NvrtcProgram, *mut usize) -> c_int>,
    nvrtc_get_cubin: Option<unsafe extern "C" fn(NvrtcProgram, *mut c_char) -> c_int>,
}

const DEFAULT_NVRTC_DIR: &str = r"D:\kimi\spark-bench\train-venv\Lib\site-packages\torch\lib";

fn nvrtc_candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(env_dir) = std::env::var("SPARK_CUDA_NVRTC_DIR")
        && !env_dir.trim().is_empty()
    {
        dirs.push(PathBuf::from(env_dir));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.to_path_buf());
    }
    if let Ok(cuda_path) = std::env::var("CUDA_PATH")
        && !cuda_path.trim().is_empty()
    {
        dirs.push(PathBuf::from(cuda_path).join("bin"));
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for p in std::env::split_paths(&path_var) {
            if !p.as_os_str().is_empty() {
                dirs.push(p);
            }
        }
    }
    dirs.push(PathBuf::from(DEFAULT_NVRTC_DIR));
    dirs
}

fn cache_dir() -> Option<PathBuf> {
    if std::env::var("SPARK_CUDA_NO_CACHE")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
    {
        return None;
    }
    if let Ok(dir) = std::env::var("SPARK_CUDA_CACHE_DIR")
        && !dir.trim().is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        return Some(PathBuf::from(local).join("kimi-code").join("spark-cuda-cache"));
    }
    Some(std::env::temp_dir().join("kimi-code-spark-cuda-cache"))
}

fn module_cache_key(src: &str, name: &str, arch: &str, fast_math: bool) -> String {
    let fnv = |seed: u64| -> u64 {
        let mut h = seed;
        for b in [arch.as_bytes(), b"\0", name.as_bytes(), b"\0", &[u8::from(fast_math)], b"\0", src.as_bytes()]
            .into_iter()
            .flatten()
        {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    };
    let h1 = fnv(0xcbf29ce484222325);
    let h2 = fnv(0x84222325cbf29ce4);
    let clean_name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    let fm = if fast_math { "fm1" } else { "fm0" };
    format!("{clean_name}_{arch}_{fm}_{h1:016x}{h2:016x}.bin")
}

impl NvrtcApi {
    fn load() -> Result<Self, String> {
        let mut tried = Vec::new();
        for dir in nvrtc_candidate_dirs() {
            let nvrtc_path = dir.join("nvrtc64_120_0.dll");
            if !nvrtc_path.exists() {
                continue;
            }
            let builtins_path = dir.join("nvrtc-builtins64_128.dll");
            unsafe {
                let nvrtc_builtins = if builtins_path.exists() {
                    Library::new(&builtins_path).ok()
                } else {
                    None
                };
                match Library::new(&nvrtc_path) {
                    Ok(nvrtc) => {
                        NVRTC_LOADED.store(true, Ordering::Relaxed);
                        macro_rules! sym {
                            ($lib:expr, $name:literal, $ty:ty) => {
                                *$lib.get::<$ty>($name).map_err(|e| format!("missing symbol {}: {e}", std::str::from_utf8($name).unwrap_or("?")))?
                            };
                        }
                        let nvrtc_get_cubin_size = nvrtc.get(b"nvrtcGetCUBINSize\0").ok().map(|s| *s);
                        let nvrtc_get_cubin = nvrtc.get(b"nvrtcGetCUBIN\0").ok().map(|s| *s);
                        return Ok(Self {
                            nvrtc_create_program: sym!(nvrtc, b"nvrtcCreateProgram\0", _),
                            nvrtc_destroy_program: sym!(nvrtc, b"nvrtcDestroyProgram\0", _),
                            nvrtc_compile_program: sym!(nvrtc, b"nvrtcCompileProgram\0", _),
                            nvrtc_get_ptx_size: sym!(nvrtc, b"nvrtcGetPTXSize\0", _),
                            nvrtc_get_ptx: sym!(nvrtc, b"nvrtcGetPTX\0", _),
                            nvrtc_get_program_log_size: sym!(nvrtc, b"nvrtcGetProgramLogSize\0", _),
                            nvrtc_get_program_log: sym!(nvrtc, b"nvrtcGetProgramLog\0", _),
                            nvrtc_get_cubin_size,
                            nvrtc_get_cubin,
                            _nvrtc: nvrtc,
                            _nvrtc_builtins: nvrtc_builtins,
                        });
                    }
                    Err(e) => tried.push(format!("{}: {e}", nvrtc_path.display())),
                }
            }
        }
        Err(format!(
            "nvrtc64_120_0.dll not found in SPARK_CUDA_NVRTC_DIR/exe/CUDA_PATH/PATH/default (set SPARK_CUDA_NVRTC_DIR or populate kernel cache); load errors: {tried:?}"
        ))
    }
}

pub struct CudaApi {
    _nvcuda: Library,
    nvrtc: Mutex<Option<NvrtcApi>>,
    cu_init: unsafe extern "C" fn(c_uint) -> CuResult,
    cu_device_get: unsafe extern "C" fn(*mut CuDevice, c_int) -> CuResult,
    cu_device_get_attribute: unsafe extern "C" fn(*mut c_int, c_int, CuDevice) -> CuResult,
    cu_ctx_create: unsafe extern "C" fn(*mut CuContext, c_uint, CuDevice) -> CuResult,
    cu_ctx_set_current: unsafe extern "C" fn(CuContext) -> CuResult,
    cu_ctx_destroy: unsafe extern "C" fn(CuContext) -> CuResult,
    cu_ctx_synchronize: unsafe extern "C" fn() -> CuResult,
    cu_mem_alloc: unsafe extern "C" fn(*mut CuDevicePtr, usize) -> CuResult,
    cu_mem_free: unsafe extern "C" fn(CuDevicePtr) -> CuResult,
    cu_mem_alloc_host: unsafe extern "C" fn(*mut *mut c_void, usize) -> CuResult,
    cu_mem_alloc_host_mapped: unsafe extern "C" fn(*mut *mut c_void, usize, c_uint) -> CuResult,
    cu_mem_host_get_device_pointer: unsafe extern "C" fn(*mut CuDevicePtr, *mut c_void, c_uint) -> CuResult,
    cu_mem_free_host: unsafe extern "C" fn(*mut c_void) -> CuResult,
    cu_memcpy_htod_async: unsafe extern "C" fn(CuDevicePtr, *const c_void, usize, CuStream) -> CuResult,
    cu_memcpy_dtoh_async: unsafe extern "C" fn(*mut c_void, CuDevicePtr, usize, CuStream) -> CuResult,
    cu_memcpy_dtoh: unsafe extern "C" fn(*mut c_void, CuDevicePtr, usize) -> CuResult,
    cu_memcpy_dtod_async: unsafe extern "C" fn(CuDevicePtr, CuDevicePtr, usize, CuStream) -> CuResult,
    cu_memset_d8_async: unsafe extern "C" fn(CuDevicePtr, u8, usize, CuStream) -> CuResult,
    cu_module_load_data: unsafe extern "C" fn(*mut CuModule, *const c_void) -> CuResult,
    cu_module_load_data_ex: unsafe extern "C" fn(*mut CuModule, *const c_void, c_uint, *const c_int, *const *const c_void) -> CuResult,
    cu_module_unload: unsafe extern "C" fn(CuModule) -> CuResult,
    cu_module_get_function: unsafe extern "C" fn(*mut CuFunction, CuModule, *const c_char) -> CuResult,
    cu_launch_kernel: unsafe extern "C" fn(
        CuFunction,
        c_uint, c_uint, c_uint,
        c_uint, c_uint, c_uint,
        c_uint,
        CuStream,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> CuResult,
    cu_stream_create: unsafe extern "C" fn(*mut CuStream, c_uint) -> CuResult,
    cu_stream_destroy: unsafe extern "C" fn(CuStream) -> CuResult,
    cu_stream_synchronize: unsafe extern "C" fn(CuStream) -> CuResult,
    cu_event_create: unsafe extern "C" fn(*mut CuEvent, c_uint) -> CuResult,
    cu_event_destroy: unsafe extern "C" fn(CuEvent) -> CuResult,
    cu_event_record: unsafe extern "C" fn(CuEvent, CuStream) -> CuResult,
    cu_event_elapsed_time: unsafe extern "C" fn(*mut f32, CuEvent, CuEvent) -> CuResult,
    cu_event_query: unsafe extern "C" fn(CuEvent) -> CuResult,
    cu_stream_begin_capture: unsafe extern "C" fn(CuStream, c_int) -> CuResult,
    cu_stream_end_capture: unsafe extern "C" fn(CuStream, *mut CuGraph) -> CuResult,
    cu_graph_instantiate: unsafe extern "C" fn(*mut CuGraphExec, CuGraph, u64) -> CuResult,
    cu_graph_launch: unsafe extern "C" fn(CuGraphExec, CuStream) -> CuResult,
    cu_graph_destroy: unsafe extern "C" fn(CuGraph) -> CuResult,
    cu_graph_exec_destroy: unsafe extern "C" fn(CuGraphExec) -> CuResult,
    cu_get_error_string: unsafe extern "C" fn(CuResult, *mut *const c_char) -> CuResult,
    cu_mem_get_info: unsafe extern "C" fn(*mut usize, *mut usize) -> CuResult,
    cu_func_set_attribute: unsafe extern "C" fn(CuFunction, c_int, c_int) -> CuResult,
    cu_func_get_attribute: unsafe extern "C" fn(*mut c_int, c_int, CuFunction) -> CuResult,
}

impl CudaApi {
    pub fn load() -> Result<Self, String> {
        let nvcuda_path = Path::new(r"C:\Windows\System32\nvcuda.dll");
        unsafe {
            let nvcuda = Library::new(nvcuda_path).map_err(|e| format!("load nvcuda failed: {e}"))?;
            macro_rules! sym {
                ($lib:expr, $name:literal, $ty:ty) => {
                    *$lib.get::<$ty>($name).map_err(|e| format!("missing symbol {}: {e}", std::str::from_utf8($name).unwrap_or("?")))?
                };
            }
            Ok(Self {
                cu_init: sym!(nvcuda, b"cuInit\0", _),
                cu_device_get: sym!(nvcuda, b"cuDeviceGet\0", _),
                cu_device_get_attribute: sym!(nvcuda, b"cuDeviceGetAttribute\0", _),
                cu_ctx_create: sym!(nvcuda, b"cuCtxCreate_v2\0", _),
                cu_ctx_set_current: sym!(nvcuda, b"cuCtxSetCurrent\0", _),
                cu_ctx_destroy: sym!(nvcuda, b"cuCtxDestroy_v2\0", _),
                cu_ctx_synchronize: sym!(nvcuda, b"cuCtxSynchronize\0", _),
                cu_mem_alloc: sym!(nvcuda, b"cuMemAlloc_v2\0", _),
                cu_mem_free: sym!(nvcuda, b"cuMemFree_v2\0", _),
                cu_mem_alloc_host: sym!(nvcuda, b"cuMemAllocHost_v2\0", _),
                cu_mem_alloc_host_mapped: sym!(nvcuda, b"cuMemHostAlloc\0", _),
                cu_mem_host_get_device_pointer: sym!(nvcuda, b"cuMemHostGetDevicePointer_v2\0", _),
                cu_mem_free_host: sym!(nvcuda, b"cuMemFreeHost\0", _),
                cu_memcpy_htod_async: sym!(nvcuda, b"cuMemcpyHtoDAsync_v2\0", _),
                cu_memcpy_dtoh_async: sym!(nvcuda, b"cuMemcpyDtoHAsync_v2\0", _),
                cu_memcpy_dtoh: sym!(nvcuda, b"cuMemcpyDtoH_v2\0", _),
                cu_memcpy_dtod_async: sym!(nvcuda, b"cuMemcpyDtoDAsync_v2\0", _),
                cu_memset_d8_async: sym!(nvcuda, b"cuMemsetD8Async\0", _),
                cu_module_load_data: sym!(nvcuda, b"cuModuleLoadData\0", _),
                cu_module_load_data_ex: sym!(nvcuda, b"cuModuleLoadDataEx\0", _),
                cu_module_unload: sym!(nvcuda, b"cuModuleUnload\0", _),
                cu_module_get_function: sym!(nvcuda, b"cuModuleGetFunction\0", _),
                cu_launch_kernel: sym!(nvcuda, b"cuLaunchKernel\0", _),
                cu_stream_create: sym!(nvcuda, b"cuStreamCreate\0", _),
                cu_stream_destroy: sym!(nvcuda, b"cuStreamDestroy_v2\0", _),
                cu_stream_synchronize: sym!(nvcuda, b"cuStreamSynchronize\0", _),
                cu_event_create: sym!(nvcuda, b"cuEventCreate\0", _),
                cu_event_destroy: sym!(nvcuda, b"cuEventDestroy_v2\0", _),
                cu_event_record: sym!(nvcuda, b"cuEventRecord\0", _),
                cu_event_elapsed_time: sym!(nvcuda, b"cuEventElapsedTime\0", _),
                cu_event_query: sym!(nvcuda, b"cuEventQuery\0", _),
                cu_stream_begin_capture: sym!(nvcuda, b"cuStreamBeginCapture_v2\0", _),
                cu_stream_end_capture: sym!(nvcuda, b"cuStreamEndCapture\0", _),
                cu_graph_instantiate: sym!(nvcuda, b"cuGraphInstantiateWithFlags\0", _),
                cu_graph_launch: sym!(nvcuda, b"cuGraphLaunch\0", _),
                cu_graph_destroy: sym!(nvcuda, b"cuGraphDestroy\0", _),
                cu_graph_exec_destroy: sym!(nvcuda, b"cuGraphExecDestroy\0", _),
                cu_get_error_string: sym!(nvcuda, b"cuGetErrorString\0", _),
                cu_mem_get_info: sym!(nvcuda, b"cuMemGetInfo_v2\0", _),
                cu_func_set_attribute: sym!(nvcuda, b"cuFuncSetAttribute\0", _),
                cu_func_get_attribute: sym!(nvcuda, b"cuFuncGetAttribute\0", _),
                _nvcuda: nvcuda,
                nvrtc: Mutex::new(None),
            })
        }
    }

    pub fn check(&self, rc: CuResult, what: &str) -> Result<(), String> {
        if rc == 0 {
            return Ok(());
        }
        let mut s: *const c_char = ptr::null();
        let msg = unsafe {
            let _ = (self.cu_get_error_string)(rc, &mut s);
            if s.is_null() {
                format!("code {rc}")
            } else {
                CStr::from_ptr(s).to_string_lossy().into_owned()
            }
        };
        Err(format!("CUDA error in {what}: {msg}"))
    }
}

pub struct CudaContext {
    pub api: CudaApi,
    pub device: CuDevice,
    pub ctx: CuContext,
    pub stream: CuStream,
}

unsafe impl Send for CudaContext {}

impl CudaContext {
    pub fn new(device_idx: i32) -> Result<Self, String> {
        let api = CudaApi::load()?;
        unsafe {
            api.check((api.cu_init)(0), "cuInit")?;
            let mut dev: CuDevice = 0;
            api.check((api.cu_device_get)(&mut dev, device_idx), "cuDeviceGet")?;
            let mut ctx: CuContext = ptr::null_mut();
            api.check((api.cu_ctx_create)(&mut ctx, 0, dev), "cuCtxCreate")?;
            let mut stream: CuStream = ptr::null_mut();
            api.check((api.cu_stream_create)(&mut stream, 0), "cuStreamCreate")?;
            Ok(Self { api, device: dev, ctx, stream })
        }
    }

    pub fn compute_capability(&self) -> Result<(i32, i32), String> {
        const CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR: c_int = 75;
        const CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR: c_int = 76;
        let mut major: c_int = 0;
        let mut minor: c_int = 0;
        unsafe {
            self.api.check(
                (self.api.cu_device_get_attribute)(&mut major, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, self.device),
                "cuDeviceGetAttribute(COMPUTE_CAPABILITY_MAJOR)",
            )?;
            self.api.check(
                (self.api.cu_device_get_attribute)(&mut minor, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR, self.device),
                "cuDeviceGetAttribute(COMPUTE_CAPABILITY_MINOR)",
            )?;
        }
        Ok((major, minor))
    }

    pub fn arch_string(&self) -> Result<String, String> {
        if let Ok(explicit) = std::env::var("SPARK_CUDA_ARCH") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
        let (major, minor) = self.compute_capability()?;
        format_sm_arch(major, minor)
    }

    pub fn check_vram_budget(
        &self,
        needed_bytes: usize,
        margin_bytes: usize,
        label: &str,
    ) -> Result<(usize, usize), String> {
        let (free, total) = self.mem_info()?;
        validate_vram_budget(free, total, needed_bytes, margin_bytes, label)?;
        Ok((free, total))
    }

    pub fn set_current(&self) -> Result<(), String> {
        unsafe { self.api.check((self.api.cu_ctx_set_current)(self.ctx), "cuCtxSetCurrent") }
    }

    pub fn mem_info(&self) -> Result<(usize, usize), String> {
        let mut free = 0usize;
        let mut total = 0usize;
        unsafe { self.api.check((self.api.cu_mem_get_info)(&mut free, &mut total), "cuMemGetInfo")? };
        Ok((free, total))
    }

    pub fn alloc(&self, bytes: usize) -> Result<CuDevicePtr, String> {
        let aligned = bytes.max(256);
        let mut ptr: CuDevicePtr = 0;
        unsafe { self.api.check((self.api.cu_mem_alloc)(&mut ptr, aligned), "cuMemAlloc")? };
        Ok(ptr)
    }

    pub fn free(&self, ptr: CuDevicePtr) {
        if ptr != 0 {
            unsafe { let _ = (self.api.cu_mem_free)(ptr); }
        }
    }

    pub fn alloc_pinned(&self, bytes: usize) -> Result<*mut u8, String> {
        let aligned = bytes.max(256);
        let mut ptr: *mut c_void = ptr::null_mut();
        unsafe {
            self.api.check((self.api.cu_mem_alloc_host)(&mut ptr, aligned), "cuMemAllocHost")?;
        }
        Ok(ptr.cast())
    }

    pub fn free_pinned(&self, ptr: *mut u8) {
        if !ptr.is_null() {
            unsafe { let _ = (self.api.cu_mem_free_host)(ptr.cast()); }
        }
    }

    pub fn alloc_host_mapped(&self, bytes: usize) -> Result<(*mut u8, CuDevicePtr), String> {
        let aligned = bytes.max(256);
        let mut ptr: *mut c_void = ptr::null_mut();
        unsafe {
            self.api.check(
                (self.api.cu_mem_alloc_host_mapped)(&mut ptr, aligned, 3),
                "cuMemHostAlloc",
            )?;
            let mut dev: CuDevicePtr = 0;
            let rc = (self.api.cu_mem_host_get_device_pointer)(&mut dev, ptr, 0);
            if rc != 0 {
                let _ = (self.api.cu_mem_free_host)(ptr);
                self.api.check(rc, "cuMemHostGetDevicePointer")?;
            }
            std::ptr::write_bytes(ptr as *mut u8, 0, aligned);
            Ok((ptr.cast::<u8>(), dev))
        }
    }

    pub unsafe fn htod_async_raw(&self, dst: CuDevicePtr, src: *const u8, bytes: usize) -> Result<(), String> {
        if bytes == 0 { return Ok(()); }
        unsafe {
            self.api.check(
                (self.api.cu_memcpy_htod_async)(dst, src.cast(), bytes, self.stream),
                "cuMemcpyHtoDAsync",
            )
        }
    }

    pub unsafe fn dtoh_async_raw(&self, dst: *mut u8, src: CuDevicePtr, bytes: usize) -> Result<(), String> {
        if bytes == 0 { return Ok(()); }
        unsafe {
            self.api.check(
                (self.api.cu_memcpy_dtoh_async)(dst.cast(), src, bytes, self.stream),
                "cuMemcpyDtoHAsync",
            )
        }
    }

    pub fn htod_async(&self, dst: CuDevicePtr, src: &[u8]) -> Result<(), String> {
        if src.is_empty() { return Ok(()); }
        unsafe {
            self.api.check(
                (self.api.cu_memcpy_htod_async)(dst, src.as_ptr().cast(), src.len(), self.stream),
                "cuMemcpyHtoDAsync",
            )
        }
    }

    pub fn htod_sync(&self, dst: CuDevicePtr, src: &[u8]) -> Result<(), String> {
        self.htod_async(dst, src)?;
        self.sync()
    }

    pub fn dtoh_blocking(&self, dst: &mut [u8], src: CuDevicePtr) -> Result<(), String> {
        if dst.is_empty() {
            return Ok(());
        }
        unsafe {
            self.api.check(
                (self.api.cu_memcpy_dtoh)(dst.as_mut_ptr().cast(), src, dst.len()),
                "cuMemcpyDtoH_v2",
            )
        }
    }

    pub fn dtoh_sync(&self, dst: &mut [u8], src: CuDevicePtr) -> Result<(), String> {
        if dst.is_empty() { return Ok(()); }
        unsafe {
            self.api.check(
                (self.api.cu_memcpy_dtoh_async)(dst.as_mut_ptr().cast(), src, dst.len(), self.stream),
                "cuMemcpyDtoHAsync",
            )?;
        }
        self.sync()
    }

    pub fn dtod_async(&self, dst: CuDevicePtr, src: CuDevicePtr, bytes: usize) -> Result<(), String> {
        if bytes == 0 { return Ok(()); }
        unsafe {
            self.api.check(
                (self.api.cu_memcpy_dtod_async)(dst, src, bytes, self.stream),
                "cuMemcpyDtoDAsync",
            )
        }
    }

    pub fn zero_async(&self, dst: CuDevicePtr, bytes: usize) -> Result<(), String> {
        if bytes == 0 { return Ok(()); }
        unsafe {
            self.api.check((self.api.cu_memset_d8_async)(dst, 0, bytes, self.stream), "cuMemsetD8Async")
        }
    }

    pub fn sync(&self) -> Result<(), String> {
        unsafe { self.api.check((self.api.cu_stream_synchronize)(self.stream), "cuStreamSynchronize") }
    }

    pub fn ctx_sync(&self) -> Result<(), String> {
        unsafe { self.api.check((self.api.cu_ctx_synchronize)(), "cuCtxSynchronize") }
    }

    pub fn compile_module(&self, src: &str, name: &str, arch: &str) -> Result<CuModule, String> {
        self.compile_module_opts(src, name, arch, true)
    }

    pub fn compile_module_precise(&self, src: &str, name: &str, arch: &str) -> Result<CuModule, String> {
        self.compile_module_opts(src, name, arch, false)
    }

    fn load_module_image(&self, img: &[u8]) -> Result<CuModule, String> {
        unsafe {
            let mut module: CuModule = ptr::null_mut();
            let rc_load = (self.api.cu_module_load_data_ex)(&mut module, img.as_ptr().cast(), 0, ptr::null(), ptr::null());
            if rc_load != 0 {
                let rc_load2 = (self.api.cu_module_load_data)(&mut module, img.as_ptr().cast());
                self.api.check(rc_load2, "cuModuleLoadData")?;
            }
            Ok(module)
        }
    }

    fn compile_module_opts(&self, src: &str, name: &str, arch: &str, fast_math: bool) -> Result<CuModule, String> {
        let cache_path = cache_dir().map(|dir| dir.join(module_cache_key(src, name, arch, fast_math)));
        if let Some(ref cp) = cache_path
            && let Ok(cached) = fs::read(cp)
            && !cached.is_empty()
            && let Ok(module) = self.load_module_image(&cached)
        {
            return Ok(module);
        }

        let mut nvrtc_guard = self.api.nvrtc.lock().map_err(|_| "nvrtc lock poisoned".to_string())?;
        if nvrtc_guard.is_none() {
            *nvrtc_guard = Some(NvrtcApi::load()?);
        }
        let nvrtc = nvrtc_guard.as_ref().unwrap();

        let c_src = CString::new(src).map_err(|_| "null byte in CUDA source")?;
        let c_name = CString::new(name).map_err(|_| "null byte in module name")?;
        let arch_opt = format!("--gpu-architecture={arch}");
        let mut opts_str = vec![arch_opt.as_str()];
        if fast_math {
            opts_str.push("--use_fast_math");
            opts_str.push("--extra-device-vectorization");
        }
        let c_opts: Vec<CString> = opts_str.iter().map(|s| CString::new(*s).unwrap()).collect();
        let opt_ptrs: Vec<*const c_char> = c_opts.iter().map(|s| s.as_ptr()).collect();

        let final_img: Vec<u8> = unsafe {
            let mut prog: NvrtcProgram = ptr::null_mut();
            let rc = (nvrtc.nvrtc_create_program)(&mut prog, c_src.as_ptr(), c_name.as_ptr(), 0, ptr::null(), ptr::null());
            if rc != 0 {
                return Err(format!("nvrtcCreateProgram failed: {rc}"));
            }
            let comp_rc = (nvrtc.nvrtc_compile_program)(prog, opt_ptrs.len() as c_int, opt_ptrs.as_ptr());
            let mut log_sz = 0usize;
            let _ = (nvrtc.nvrtc_get_program_log_size)(prog, &mut log_sz);
            let mut log = vec![0u8; log_sz.max(1)];
            if log_sz > 1 {
                let _ = (nvrtc.nvrtc_get_program_log)(prog, log.as_mut_ptr().cast());
            }
            if comp_rc != 0 {
                let _ = (nvrtc.nvrtc_destroy_program)(&mut prog);
                let msg = String::from_utf8_lossy(&log);
                return Err(format!("nvrtcCompileProgram failed ({comp_rc}):\n{msg}"));
            }
            let image: Vec<u8> = if let (Some(get_sz), Some(get_bin)) = (nvrtc.nvrtc_get_cubin_size, nvrtc.nvrtc_get_cubin) {
                let mut sz = 0usize;
                let r1 = get_sz(prog, &mut sz);
                if r1 == 0 && sz > 0 {
                    let mut buf = vec![0u8; sz];
                    let r2 = get_bin(prog, buf.as_mut_ptr().cast());
                    if r2 == 0 { buf } else { Vec::new() }
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            let out_img = if !image.is_empty() {
                image
            } else {
                let mut ptx_sz = 0usize;
                let r1 = (nvrtc.nvrtc_get_ptx_size)(prog, &mut ptx_sz);
                if r1 != 0 {
                    let _ = (nvrtc.nvrtc_destroy_program)(&mut prog);
                    return Err(format!("nvrtcGetPTXSize failed: {r1}"));
                }
                let mut ptx = vec![0u8; ptx_sz];
                let r2 = (nvrtc.nvrtc_get_ptx)(prog, ptx.as_mut_ptr().cast());
                if r2 != 0 {
                    let _ = (nvrtc.nvrtc_destroy_program)(&mut prog);
                    return Err(format!("nvrtcGetPTX failed: {r2}"));
                }
                ptx
            };
            let _ = (nvrtc.nvrtc_destroy_program)(&mut prog);
            out_img
        };
        drop(nvrtc_guard);

        let module = self.load_module_image(&final_img)?;
        if let Some(ref cp) = cache_path
            && let Some(parent) = cp.parent()
            && fs::create_dir_all(parent).is_ok()
        {
            let tmp = cp.with_extension(format!("tmp.{}", std::process::id()));
            if fs::write(&tmp, &final_img).is_ok() {
                let _ = fs::rename(&tmp, cp);
            }
        }
        Ok(module)
    }

    pub fn get_fn(&self, module: CuModule, name: &str) -> Result<CuFunction, String> {
        let c_name = CString::new(name).map_err(|_| "null byte in fn name")?;
        let mut func: CuFunction = ptr::null_mut();
        unsafe {
            self.api.check((self.api.cu_module_get_function)(&mut func, module, c_name.as_ptr()), name)?;
        }
        Ok(func)
    }

    pub fn set_max_dynamic_smem(&self, func: CuFunction, bytes: i32) -> Result<(), String> {
        const CU_FUNC_ATTRIBUTE_MAX_DYNAMIC_SHARED_SIZE_BYTES: c_int = 8;
        unsafe {
            self.api.check(
                (self.api.cu_func_set_attribute)(func, CU_FUNC_ATTRIBUTE_MAX_DYNAMIC_SHARED_SIZE_BYTES, bytes),
                "cuFuncSetAttribute(MAX_DYNAMIC_SHARED_SIZE_BYTES)",
            )
        }
    }

    pub fn func_attr(&self, func: CuFunction, attr: c_int) -> Result<i32, String> {
        let mut val: c_int = 0;
        unsafe {
            self.api.check((self.api.cu_func_get_attribute)(&mut val, attr, func), "cuFuncGetAttribute")?;
        }
        Ok(val)
    }

    pub fn func_stats(&self, func: CuFunction) -> Result<(i32, i32, i32), String> {
        // (num_regs, local_bytes_per_thread, static_smem_bytes)
        let regs = self.func_attr(func, 4)?;
        let local = self.func_attr(func, 2)?;
        let smem = self.func_attr(func, 1)?;
        Ok((regs, local, smem))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn launch(
        &self,
        func: CuFunction,
        grid: (u32, u32, u32),
        block: (u32, u32, u32),
        smem: u32,
        args: &mut [*mut c_void],
    ) -> Result<(), String> {
        unsafe {
            self.api.check(
                (self.api.cu_launch_kernel)(
                    func,
                    grid.0, grid.1, grid.2,
                    block.0, block.1, block.2,
                    smem,
                    self.stream,
                    args.as_mut_ptr(),
                    ptr::null_mut(),
                ),
                "cuLaunchKernel",
            )
        }
    }

    pub fn create_event(&self) -> Result<CuEvent, String> {
        let mut ev: CuEvent = ptr::null_mut();
        unsafe { self.api.check((self.api.cu_event_create)(&mut ev, 0), "cuEventCreate")? };
        Ok(ev)
    }

    pub fn destroy_event(&self, ev: CuEvent) {
        if !ev.is_null() {
            unsafe { let _ = (self.api.cu_event_destroy)(ev); }
        }
    }

    pub fn record_event(&self, ev: CuEvent) -> Result<(), String> {
        unsafe { self.api.check((self.api.cu_event_record)(ev, self.stream), "cuEventRecord") }
    }

    pub fn event_query(&self, ev: CuEvent) -> Result<bool, String> {
        let rc = unsafe { (self.api.cu_event_query)(ev) };
        if rc == 0 {
            Ok(true)
        } else if rc == 600 {
            Ok(false)
        } else {
            self.api.check(rc, "cuEventQuery")?;
            Ok(true)
        }
    }

    pub fn elapsed_ms(&self, start: CuEvent, end: CuEvent) -> Result<f32, String> {
        let mut ms = 0f32;
        unsafe { self.api.check((self.api.cu_event_elapsed_time)(&mut ms, start, end), "cuEventElapsedTime")? };
        Ok(ms)
    }

    pub fn capture_graph<F: FnOnce() -> Result<(), String>>(&self, f: F) -> Result<CuGraphExec, String> {
        unsafe {
            self.api.check((self.api.cu_stream_begin_capture)(self.stream, CU_STREAM_CAPTURE_MODE_GLOBAL), "cuStreamBeginCapture")?;
        }
        let body_res = f();
        let mut graph: CuGraph = ptr::null_mut();
        let end_rc = unsafe { (self.api.cu_stream_end_capture)(self.stream, &mut graph) };
        body_res?;
        self.api.check(end_rc, "cuStreamEndCapture")?;
        let mut exec: CuGraphExec = ptr::null_mut();
        let inst_rc = unsafe { (self.api.cu_graph_instantiate)(&mut exec, graph, 0) };
        unsafe { let _ = (self.api.cu_graph_destroy)(graph); }
        self.api.check(inst_rc, "cuGraphInstantiate")?;
        Ok(exec)
    }

    pub fn launch_graph(&self, exec: CuGraphExec) -> Result<(), String> {
        unsafe { self.api.check((self.api.cu_graph_launch)(exec, self.stream), "cuGraphLaunch") }
    }

    pub fn destroy_graph(&self, exec: CuGraphExec) {
        if !exec.is_null() {
            unsafe { let _ = (self.api.cu_graph_exec_destroy)(exec); }
        }
    }

    pub fn unload_module(&self, module: CuModule) {
        if !module.is_null() {
            unsafe { let _ = (self.api.cu_module_unload)(module); }
        }
    }
}

impl Drop for CudaContext {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.api.cu_stream_destroy)(self.stream);
            let _ = (self.api.cu_ctx_destroy)(self.ctx);
        }
    }
}

fn format_sm_arch(major: i32, minor: i32) -> Result<String, String> {
    if major < 8 || minor < 0 {
        return Err(format!(
            "spark-cuda requires CUDA compute capability >= 8.0 (sm_80+), detected sm_{major}{minor}"
        ));
    }
    Ok(format!("sm_{major}{minor}"))
}

fn validate_vram_budget(
    free: usize,
    total: usize,
    needed_bytes: usize,
    margin_bytes: usize,
    label: &str,
) -> Result<(), String> {
    let required = needed_bytes.saturating_add(margin_bytes);
    if free < required {
        let mib = |b: usize| b as f64 / 1048576.0;
        return Err(format!(
            "insufficient VRAM for {label}: need {:.0} MiB ({:.0} MiB model/state + {:.0} MiB margin), free {:.0} MiB / total {:.0} MiB",
            mib(required),
            mib(needed_bytes),
            mib(margin_bytes),
            mib(free),
            mib(total),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{format_sm_arch, module_cache_key, validate_vram_budget};

    #[test]
    fn cache_key_changes_with_source_arch_and_fast_math() {
        let k1 = module_cache_key("kernel a", "spark.cu", "sm_89", true);
        let k2 = module_cache_key("kernel b", "spark.cu", "sm_89", true);
        let k3 = module_cache_key("kernel a", "spark.cu", "sm_86", true);
        let k4 = module_cache_key("kernel a", "spark.cu", "sm_89", false);
        assert_ne!(k1, k2);
        assert_ne!(k1, k3);
        assert_ne!(k1, k4);
        assert!(k1.ends_with(".bin"));
    }

    #[test]
    fn format_sm_arch_supports_ampere_plus_and_rejects_older() {
        assert_eq!(format_sm_arch(8, 9).unwrap(), "sm_89");
        assert_eq!(format_sm_arch(8, 6).unwrap(), "sm_86");
        assert_eq!(format_sm_arch(9, 0).unwrap(), "sm_90");
        assert_eq!(format_sm_arch(12, 0).unwrap(), "sm_120");
        assert!(format_sm_arch(7, 5).unwrap_err().contains("sm_80+"));
    }

    #[test]
    fn validate_vram_budget_reports_shortfall_in_mib() {
        let mib = 1024 * 1024;
        assert!(validate_vram_budget(10_000 * mib, 16_000 * mib, 8_000 * mib, 512 * mib, "test").is_ok());
        let err = validate_vram_budget(6_000 * mib, 16_000 * mib, 8_000 * mib, 512 * mib, "test")
            .unwrap_err();
        assert!(err.contains("insufficient VRAM for test"), "unexpected err: {err}");
        assert!(err.contains("8512 MiB"), "unexpected err: {err}");
    }
}
