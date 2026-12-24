use std::{
    ffi::{CString, c_char},
    path::Path,
    ptr::NonNull,
};

use libloading::Library;

use crate::npu::NpuResult;

type Model = std::ffi::c_void;
type Context = std::ffi::c_void;
type Vocab = std::ffi::c_void;
type Memory = std::ffi::c_void;

#[repr(C)]
struct ModelParams {
    devices: *mut *mut std::ffi::c_void,
    tensor_buft_overrides: *const std::ffi::c_void,
    n_gpu_layers: i32,
    split_mode: i32,
    load_mode: i32,
    lazy_mode: i32,
    main_gpu: i32,
    tensor_split: *const f32,
    progress_callback: Option<unsafe extern "C" fn(f32, *mut std::ffi::c_void) -> bool>,
    progress_callback_user_data: *mut std::ffi::c_void,
    kv_overrides: *const std::ffi::c_void,
    vocab_only: bool,
    check_tensors: bool,
    use_extra_bufts: bool,
    no_host: bool,
    no_alloc: bool,
    load_mtp: bool,
}

#[repr(C)]
struct ContextParams {
    n_ctx: u32,
    n_batch: u32,
    n_ubatch: u32,
    n_seq_max: u32,
    n_rs_seq: u32,
    n_outputs_max: u32,
    n_outputs_max_per_seq: u32,
    n_threads: i32,
    n_threads_batch: i32,
    ctx_type: i32,
    rope_scaling_type: i32,
    pooling_type: i32,
    attention_type: i32,
    flash_attn_type: i32,
    rope_freq_base: f32,
    rope_freq_scale: f32,
    yarn_ext_factor: f32,
    yarn_attn_factor: f32,
    yarn_beta_fast: f32,
    yarn_beta_slow: f32,
    yarn_orig_ctx: u32,
    cb_eval:
        Option<unsafe extern "C" fn(*mut std::ffi::c_void, bool, *mut std::ffi::c_void) -> bool>,
    cb_eval_user_data: *mut std::ffi::c_void,
    type_k: i32,
    type_v: i32,
    moe_cache_size: usize,
    moe_cache_cpu_share: f32,
    kv_offload_dir: *const c_char,
    abort_callback: Option<unsafe extern "C" fn(*mut std::ffi::c_void) -> bool>,
    abort_callback_data: *mut std::ffi::c_void,
    embeddings: bool,
    offload_kqv: bool,
    no_perf: bool,
    op_offload: bool,
    swa_full: bool,
    kv_unified: bool,
    samplers: *mut std::ffi::c_void,
    n_samplers: usize,
    ctx_other: *mut Context,
}

struct Api {
    _library: Library,
    _backend_library: Library,
    backend_init: unsafe extern "C" fn(),
    backend_load_all: unsafe extern "C" fn(*const c_char),
    model_default_params: unsafe extern "C" fn() -> ModelParams,
    model_load: unsafe extern "C" fn(*const c_char, ModelParams) -> *mut Model,
    model_free: unsafe extern "C" fn(*mut Model),
    context_default_params: unsafe extern "C" fn() -> ContextParams,
    init_context: unsafe extern "C" fn(*mut Model, ContextParams) -> *mut Context,
    context_free: unsafe extern "C" fn(*mut Context),
    model_vocab: unsafe extern "C" fn(*const Model) -> *const Vocab,
    get_memory: unsafe extern "C" fn(*const Context) -> *mut Memory,
    memory_clear: unsafe extern "C" fn(*mut Memory, bool),
    tokenize:
        unsafe extern "C" fn(*const Vocab, *const c_char, i32, *mut i32, i32, bool, bool) -> i32,
    batch_get_one: unsafe extern "C" fn(*mut i32, i32) -> Batch,
    decode: unsafe extern "C" fn(*mut Context, Batch) -> i32,
    get_logits: unsafe extern "C" fn(*mut Context, i32) -> *mut f32,
    vocab_tokens: unsafe extern "C" fn(*const Vocab) -> i32,
}

#[repr(C)]
struct Batch {
    n_tokens: i32,
    token: *mut i32,
    embd: *mut f32,
    pos: *mut i32,
    n_seq_id: *mut i32,
    seq_id: *mut *mut i32,
    logits: *mut i8,
}

pub struct Gpu {
    api: Api,
    model: NonNull<Model>,
    context: NonNull<Context>,
    vocab: NonNull<Vocab>,
    pub calls: u64,
}

unsafe impl Send for Gpu {}

impl Api {
    unsafe fn load(path: &Path) -> NpuResult<Self> {
        let library = unsafe { Library::new(path)? };
        let backend_library = unsafe { Library::new(path.with_file_name("ggml.dll"))? };
        let backend_load_all = *unsafe {
            backend_library
                .get::<unsafe extern "C" fn(*const c_char)>(b"ggml_backend_load_all_from_path\0")?
        };
        macro_rules! symbol {
            ($name:literal, $ty:ty) => {{ *unsafe { library.get::<$ty>(concat!($name, "\0").as_bytes())? } }};
        }
        Ok(Self {
            backend_init: symbol!("llama_backend_init", unsafe extern "C" fn()),
            backend_load_all,
            _backend_library: backend_library,
            model_default_params: symbol!(
                "llama_model_default_params",
                unsafe extern "C" fn() -> ModelParams
            ),
            model_load: symbol!(
                "llama_model_load_from_file",
                unsafe extern "C" fn(*const c_char, ModelParams) -> *mut Model
            ),
            model_free: symbol!("llama_model_free", unsafe extern "C" fn(*mut Model)),
            context_default_params: symbol!(
                "llama_context_default_params",
                unsafe extern "C" fn() -> ContextParams
            ),
            init_context: symbol!(
                "llama_init_from_model",
                unsafe extern "C" fn(*mut Model, ContextParams) -> *mut Context
            ),
            context_free: symbol!("llama_free", unsafe extern "C" fn(*mut Context)),
            model_vocab: symbol!(
                "llama_model_get_vocab",
                unsafe extern "C" fn(*const Model) -> *const Vocab
            ),
            get_memory: symbol!(
                "llama_get_memory",
                unsafe extern "C" fn(*const Context) -> *mut Memory
            ),
            memory_clear: symbol!(
                "llama_memory_clear",
                unsafe extern "C" fn(*mut Memory, bool)
            ),
            tokenize: symbol!(
                "llama_tokenize",
                unsafe extern "C" fn(
                    *const Vocab,
                    *const c_char,
                    i32,
                    *mut i32,
                    i32,
                    bool,
                    bool,
                ) -> i32
            ),
            batch_get_one: symbol!(
                "llama_batch_get_one",
                unsafe extern "C" fn(*mut i32, i32) -> Batch
            ),
            decode: symbol!(
                "llama_decode",
                unsafe extern "C" fn(*mut Context, Batch) -> i32
            ),
            get_logits: symbol!(
                "llama_get_logits_ith",
                unsafe extern "C" fn(*mut Context, i32) -> *mut f32
            ),
            vocab_tokens: symbol!(
                "llama_vocab_n_tokens",
                unsafe extern "C" fn(*const Vocab) -> i32
            ),
            _library: library,
        })
    }
}

impl Gpu {
    pub fn load(runtime: &Path, model_path: &Path, context_size: u32) -> NpuResult<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn SetDllDirectoryW(path: *const u16) -> i32;
            }
            let dir = runtime
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            if unsafe { SetDllDirectoryW(dir.as_ptr()) } == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        let api = unsafe { Api::load(&runtime.join("llama.dll"))? };
        let runtime_dir = CString::new(runtime.to_string_lossy().as_bytes())?;
        unsafe {
            (api.backend_load_all)(runtime_dir.as_ptr());
            (api.backend_init)();
        }
        let model_name = CString::new(model_path.to_string_lossy().as_bytes())?;
        let mut model_params = unsafe { (api.model_default_params)() };
        model_params.n_gpu_layers = -1;
        let model = NonNull::new(unsafe { (api.model_load)(model_name.as_ptr(), model_params) })
            .ok_or("llama.cpp failed to load the GPU model")?;
        let mut context_params = unsafe { (api.context_default_params)() };
        context_params.n_ctx = context_size;
        context_params.n_batch = context_size.min(2048);
        context_params.n_ubatch = context_size.min(512);
        let context =
            match NonNull::new(unsafe { (api.init_context)(model.as_ptr(), context_params) }) {
                Some(context) => context,
                None => {
                    unsafe { (api.model_free)(model.as_ptr()) };
                    return Err("llama.cpp failed to create a GPU context".into());
                }
            };
        let vocab = match NonNull::new(unsafe { (api.model_vocab)(model.as_ptr()) as *mut Vocab }) {
            Some(vocab) => vocab,
            None => {
                unsafe {
                    (api.context_free)(context.as_ptr());
                    (api.model_free)(model.as_ptr());
                }
                return Err("llama.cpp model has no vocabulary".into());
            }
        };
        Ok(Self {
            api,
            model,
            context,
            vocab,
            calls: 0,
        })
    }

    pub fn logits(&mut self, prompt: &str) -> NpuResult<Vec<f32>> {
        let prompt = CString::new(prompt)?;
        let memory = unsafe { (self.api.get_memory)(self.context.as_ptr()) };
        if memory.is_null() {
            return Err("llama.cpp returned no context memory".into());
        }
        unsafe { (self.api.memory_clear)(memory, true) };
        let mut tokens = vec![0_i32; 16_384];
        let count = unsafe {
            (self.api.tokenize)(
                self.vocab.as_ptr(),
                prompt.as_ptr(),
                prompt.as_bytes().len() as i32,
                tokens.as_mut_ptr(),
                tokens.len() as i32,
                true,
                true,
            )
        };
        if count <= 0 {
            return Err(format!("llama.cpp tokenization failed: {count}").into());
        }
        if count as usize > tokens.len() {
            return Err("llama.cpp prompt exceeds the token buffer".into());
        }
        tokens.truncate(count as usize);
        let batch = unsafe { (self.api.batch_get_one)(tokens.as_mut_ptr(), count) };
        let result = unsafe { (self.api.decode)(self.context.as_ptr(), batch) };
        if result != 0 {
            return Err(format!("llama.cpp decode failed: {result}").into());
        }
        let logits = unsafe { (self.api.get_logits)(self.context.as_ptr(), -1) };
        if logits.is_null() {
            return Err("llama.cpp returned no logits".into());
        }
        let count = unsafe { (self.api.vocab_tokens)(self.vocab.as_ptr()) };
        if count <= 0 {
            return Err("llama.cpp returned an invalid vocabulary size".into());
        }
        self.calls = self.calls.saturating_add(1);
        Ok(unsafe { std::slice::from_raw_parts(logits, count as usize) }.to_vec())
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            (self.api.context_free)(self.context.as_ptr());
            (self.api.model_free)(self.model.as_ptr());
        }
    }
}
