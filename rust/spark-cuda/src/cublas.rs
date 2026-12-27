use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::PathBuf;
use std::ptr;

use libloading::Library;

use crate::cuda::{CuDevicePtr, CuStream};

pub type CublasHandleRaw = *mut c_void;
pub type CublasStatus = c_int;

pub const CUBLAS_OP_N: c_int = 0;
pub const CUBLAS_OP_T: c_int = 1;

pub const CUDA_R_32F: c_int = 0;
pub const CUDA_R_16F: c_int = 2;
pub const CUDA_R_16BF: c_int = 14;

pub const CUBLAS_COMPUTE_32F: c_int = 68;
pub const CUBLAS_GEMM_DEFAULT: c_int = -1;

pub struct Cublas {
    _lib: Library,
    _lt_lib: Option<Library>,
    handle: CublasHandleRaw,
    destroy_fn: unsafe extern "C" fn(CublasHandleRaw) -> CublasStatus,
    set_stream_fn: unsafe extern "C" fn(CublasHandleRaw, CuStream) -> CublasStatus,
    gemm_ex_fn: unsafe extern "C" fn(
        CublasHandleRaw,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        *const c_void,
        *const c_void,
        c_int,
        c_int,
        *const c_void,
        c_int,
        c_int,
        *const c_void,
        *mut c_void,
        c_int,
        c_int,
        c_int,
        c_int,
    ) -> CublasStatus,
    get_status_str_fn: Option<unsafe extern "C" fn(CublasStatus) -> *const c_char>,
}

unsafe impl Send for Cublas {}

fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(p) = std::env::var("SPARK_CUDA_CUBLAS_PATH")
        && !p.trim().is_empty()
    {
        out.push(PathBuf::from(p));
    }
    out.push(PathBuf::from(r"D:\kimi\spark-bench\llama-b13689\cublas64_13.dll"));
    out.push(PathBuf::from("cublas64_13.dll"));
    out.push(PathBuf::from(
        r"D:\kimi\spark-bench\train-venv\Lib\site-packages\torch\lib\cublas64_12.dll",
    ));
    out.push(PathBuf::from("cublas64_12.dll"));
    out
}

impl Cublas {
    pub fn new(stream: CuStream) -> Result<Self, String> {
        let mut last_err = String::new();
        let mut loaded: Option<(PathBuf, Library, Option<Library>)> = None;
        for path in candidate_paths() {
            let lt_candidate = path.parent().and_then(|dir| {
                let fname = path.file_name()?.to_string_lossy();
                let lt_name = fname.replace("cublas64_", "cublasLt64_");
                let p = dir.join(lt_name);
                if p.exists() { Some(p) } else { None }
            });
            let lt_lib = lt_candidate.and_then(|p| unsafe { Library::new(&p).ok() });
            match unsafe { Library::new(&path) } {
                Ok(lib) => {
                    loaded = Some((path, lib, lt_lib));
                    break;
                }
                Err(e) => {
                    last_err = format!("{}: {e}", path.display());
                }
            }
        }
        let (path, lib, lt_lib) =
            loaded.ok_or_else(|| format!("failed to load cuBLAS library (last: {last_err})"))?;

        unsafe {
            type CreateFn = unsafe extern "C" fn(*mut CublasHandleRaw) -> CublasStatus;
            type DestroyFn = unsafe extern "C" fn(CublasHandleRaw) -> CublasStatus;
            type SetStreamFn = unsafe extern "C" fn(CublasHandleRaw, CuStream) -> CublasStatus;
            type GetStatusFn = unsafe extern "C" fn(CublasStatus) -> *const c_char;
            type GemmExFn = unsafe extern "C" fn(
                CublasHandleRaw,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                *const c_void,
                *const c_void,
                c_int,
                c_int,
                *const c_void,
                c_int,
                c_int,
                *const c_void,
                *mut c_void,
                c_int,
                c_int,
                c_int,
                c_int,
            ) -> CublasStatus;

            let create_fn: CreateFn = *lib
                .get(b"cublasCreate_v2\0")
                .map_err(|e| format!("missing cublasCreate_v2 in {}: {e}", path.display()))?;
            let destroy_fn: DestroyFn = *lib
                .get(b"cublasDestroy_v2\0")
                .map_err(|e| format!("missing cublasDestroy_v2: {e}"))?;
            let set_stream_fn: SetStreamFn = *lib
                .get(b"cublasSetStream_v2\0")
                .map_err(|e| format!("missing cublasSetStream_v2: {e}"))?;
            let gemm_ex_fn: GemmExFn = *lib
                .get(b"cublasGemmEx\0")
                .map_err(|e| format!("missing cublasGemmEx: {e}"))?;
            let get_status_str_fn: Option<GetStatusFn> =
                lib.get(b"cublasGetStatusString\0").ok().map(|s| *s);

            let mut handle: CublasHandleRaw = ptr::null_mut();
            let rc = create_fn(&mut handle);
            if rc != 0 {
                return Err(format!("cublasCreate_v2 failed on {}: code {rc}", path.display()));
            }
            let rc_s = set_stream_fn(handle, stream);
            if rc_s != 0 {
                let _ = destroy_fn(handle);
                return Err(format!("cublasSetStream_v2 failed: code {rc_s}"));
            }
            Ok(Self {
                _lib: lib,
                _lt_lib: lt_lib,
                handle,
                destroy_fn,
                set_stream_fn,
                gemm_ex_fn,
                get_status_str_fn,
            })
        }
    }

    pub fn set_stream(&self, stream: CuStream) -> Result<(), String> {
        let rc = unsafe { (self.set_stream_fn)(self.handle, stream) };
        self.check(rc, "cublasSetStream_v2")
    }

    fn check(&self, rc: CublasStatus, what: &str) -> Result<(), String> {
        if rc == 0 {
            return Ok(());
        }
        let msg = if let Some(f) = self.get_status_str_fn {
            unsafe {
                let p = f(rc);
                if p.is_null() {
                    format!("code {rc}")
                } else {
                    CStr::from_ptr(p).to_string_lossy().into_owned()
                }
            }
        } else {
            format!("code {rc}")
        };
        Err(format!("cuBLAS error in {what}: {msg}"))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gemm_row_major_bf16_to_bf16(
        &self,
        m: usize,
        n: usize,
        k: usize,
        a_bf16: CuDevicePtr,
        b_bf16: CuDevicePtr,
        b_transposed: bool,
        c_bf16: CuDevicePtr,
        alpha: f32,
        beta: f32,
    ) -> Result<(), String> {
        if m == 0 || n == 0 || k == 0 {
            return Ok(());
        }
        let (trans_b, ldb) = if b_transposed {
            (CUBLAS_OP_T, k as c_int)
        } else {
            (CUBLAS_OP_N, n as c_int)
        };
        let rc = unsafe {
            (self.gemm_ex_fn)(
                self.handle,
                trans_b,
                CUBLAS_OP_N,
                n as c_int,
                m as c_int,
                k as c_int,
                (&alpha as *const f32).cast(),
                b_bf16 as *const c_void,
                CUDA_R_16BF,
                ldb,
                a_bf16 as *const c_void,
                CUDA_R_16BF,
                k as c_int,
                (&beta as *const f32).cast(),
                c_bf16 as *mut c_void,
                CUDA_R_16BF,
                n as c_int,
                CUBLAS_COMPUTE_32F,
                CUBLAS_GEMM_DEFAULT,
            )
        };
        self.check(rc, "gemm_row_major_bf16_to_bf16")
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gemm_row_major_bf16_to_f32(
        &self,
        m: usize,
        n: usize,
        k: usize,
        a_bf16: CuDevicePtr,
        b_bf16: CuDevicePtr,
        b_transposed: bool,
        c_f32: CuDevicePtr,
        alpha: f32,
        beta: f32,
    ) -> Result<(), String> {
        if m == 0 || n == 0 || k == 0 {
            return Ok(());
        }
        let (trans_b, ldb) = if b_transposed {
            (CUBLAS_OP_T, k as c_int)
        } else {
            (CUBLAS_OP_N, n as c_int)
        };
        let rc = unsafe {
            (self.gemm_ex_fn)(
                self.handle,
                trans_b,
                CUBLAS_OP_N,
                n as c_int,
                m as c_int,
                k as c_int,
                (&alpha as *const f32).cast(),
                b_bf16 as *const c_void,
                CUDA_R_16BF,
                ldb,
                a_bf16 as *const c_void,
                CUDA_R_16BF,
                k as c_int,
                (&beta as *const f32).cast(),
                c_f32 as *mut c_void,
                CUDA_R_32F,
                n as c_int,
                CUBLAS_COMPUTE_32F,
                CUBLAS_GEMM_DEFAULT,
            )
        };
        self.check(rc, "gemm_row_major_bf16_to_f32")
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gemm_row_major_at_b_bf16_to_f32(
        &self,
        n_out: usize,
        k_in: usize,
        m_batch: usize,
        a_m_n: CuDevicePtr,
        b_m_k: CuDevicePtr,
        c_n_k_f32: CuDevicePtr,
        alpha: f32,
        beta: f32,
    ) -> Result<(), String> {
        if n_out == 0 || k_in == 0 || m_batch == 0 {
            return Ok(());
        }
        let rc = unsafe {
            (self.gemm_ex_fn)(
                self.handle,
                CUBLAS_OP_N,
                CUBLAS_OP_T,
                k_in as c_int,
                n_out as c_int,
                m_batch as c_int,
                (&alpha as *const f32).cast(),
                b_m_k as *const c_void,
                CUDA_R_16BF,
                k_in as c_int,
                a_m_n as *const c_void,
                CUDA_R_16BF,
                n_out as c_int,
                (&beta as *const f32).cast(),
                c_n_k_f32 as *mut c_void,
                CUDA_R_32F,
                k_in as c_int,
                CUBLAS_COMPUTE_32F,
                CUBLAS_GEMM_DEFAULT,
            )
        };
        self.check(rc, "gemm_row_major_at_b_bf16_to_f32")
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gemm_row_major_f32(
        &self,
        m: usize,
        n: usize,
        k: usize,
        a_f32: CuDevicePtr,
        a_transposed: bool,
        b_f32: CuDevicePtr,
        b_transposed: bool,
        c_f32: CuDevicePtr,
        alpha: f32,
        beta: f32,
    ) -> Result<(), String> {
        if m == 0 || n == 0 || k == 0 {
            return Ok(());
        }
        let (op_b, ldb) = if b_transposed {
            (CUBLAS_OP_T, k as c_int)
        } else {
            (CUBLAS_OP_N, n as c_int)
        };
        let (op_a, lda) = if a_transposed {
            (CUBLAS_OP_T, m as c_int)
        } else {
            (CUBLAS_OP_N, k as c_int)
        };
        let rc = unsafe {
            (self.gemm_ex_fn)(
                self.handle,
                op_b,
                op_a,
                n as c_int,
                m as c_int,
                k as c_int,
                (&alpha as *const f32).cast(),
                b_f32 as *const c_void,
                CUDA_R_32F,
                ldb,
                a_f32 as *const c_void,
                CUDA_R_32F,
                lda,
                (&beta as *const f32).cast(),
                c_f32 as *mut c_void,
                CUDA_R_32F,
                n as c_int,
                CUBLAS_COMPUTE_32F,
                CUBLAS_GEMM_DEFAULT,
            )
        };
        self.check(rc, "gemm_row_major_f32")
    }
}

impl Drop for Cublas {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                let _ = (self.destroy_fn)(self.handle);
            }
        }
    }
}
