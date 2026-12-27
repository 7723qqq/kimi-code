use std::{
    collections::BTreeMap,
    ffi::{CString, c_char, c_void},
    path::Path,
    ptr::NonNull,
    time::Instant,
};

use libloading::Library;

use crate::npu::NpuResult;

type Model = c_void;
type Context = c_void;
type Vocab = c_void;
type Memory = c_void;
type Sampler = c_void;
type BatchExt = c_void;
type AdapterLora = c_void;

const LLAMA_PROCESS_TYPE_DECODE: i32 = 1;

const BOS: &str = "<｜start▁of▁sentence｜>";
const EOS: &str = "<｜end▁of▁sentence｜>";

const SPARK_BOUNDARY_REPLACEMENTS: &[(&str, &str)] = &[
    ("<｜start▁of▁sentence｜>", ""),
    ("<｜end▁of▁sentence｜>", ""),
    ("<|System|>", "[System]"),
    ("<|User|>", "[User]"),
    ("<|Bot|>", "[Bot]"),
    ("<|Tool|>", "[Tool]"),
    ("<think>", "[think]"),
    ("</think>", "[/think]"),
    ("<tool_call>", "[tool_call]"),
    ("</tool_call>", "[/tool_call]"),
    ("<tool_response>", "[tool_response]"),
    ("</tool_response>", "[/tool_response]"),
];

fn truncate_preserving_system(
    tokens: &[i32],
    max_in: usize,
    is_eos: impl Fn(i32) -> bool,
) -> Vec<i32> {
    if max_in == 0 || tokens.len() <= max_in {
        return tokens.to_vec();
    }
    let half = max_in / 2;
    let sys_end = tokens
        .iter()
        .take(half)
        .position(|&t| is_eos(t))
        .map(|pos| pos + 1);
    let head_len = sys_end.unwrap_or_else(|| (max_in / 4).max(1)).min(max_in.saturating_sub(1));
    let tail_len = max_in.saturating_sub(head_len);
    let mut out = Vec::with_capacity(max_in);
    out.extend_from_slice(&tokens[..head_len]);
    if tail_len > 0 {
        out.extend_from_slice(&tokens[tokens.len() - tail_len..]);
    }
    out
}

fn sanitize_boundary_tags(input: &str) -> String {
    let mut out = input.to_string();
    for (needle, replacement) in SPARK_BOUNDARY_REPLACEMENTS {
        if out.contains(needle) {
            out = out.replace(needle, replacement);
        }
    }
    out
}

fn softmax_scaled_f64(logits: &[f64], temp_scale: f64) -> Vec<f64> {
    let scale = if temp_scale > 0.0 && temp_scale.is_finite() {
        temp_scale
    } else {
        1.0
    };
    let max_l = logits
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max)
        / scale;
    let exps: Vec<f64> = logits.iter().map(|v| ((*v / scale) - max_l).exp()).collect();
    let sum: f64 = exps.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        let u = 1.0 / (logits.len().max(1) as f64);
        return vec![u; logits.len()];
    }
    exps.into_iter().map(|e| e / sum).collect()
}

unsafe extern "C" fn silent_log(_level: i32, _text: *const c_char, _user_data: *mut c_void) {}

#[repr(C)]
struct TokenData {
    id: i32,
    logit: f32,
    p: f32,
}

#[repr(C)]
struct TokenDataArray {
    data: *mut TokenData,
    size: usize,
    selected: i64,
    sorted: bool,
}

#[repr(C)]
struct SamplerChainParams {
    no_perf: bool,
}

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
    log_set: unsafe extern "C" fn(
        Option<unsafe extern "C" fn(i32, *const c_char, *mut c_void)>,
        *mut c_void,
    ),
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
    token_to_piece:
        unsafe extern "C" fn(*const Vocab, i32, *mut c_char, i32, i32, bool) -> i32,
    vocab_is_eog: unsafe extern "C" fn(*const Vocab, i32) -> bool,
    batch_get_one: unsafe extern "C" fn(*mut i32, i32) -> Batch,
    decode: unsafe extern "C" fn(*mut Context, Batch) -> i32,
    get_logits: unsafe extern "C" fn(*mut Context, i32) -> *mut f32,
    vocab_tokens: unsafe extern "C" fn(*const Vocab) -> i32,
    sampler_chain_default_params: unsafe extern "C" fn() -> SamplerChainParams,
    sampler_chain_init: unsafe extern "C" fn(SamplerChainParams) -> *mut Sampler,
    sampler_chain_add: unsafe extern "C" fn(*mut Sampler, *mut Sampler),
    sampler_init_grammar:
        unsafe extern "C" fn(*const Vocab, *const c_char, *const c_char) -> *mut Sampler,
    sampler_init_greedy: unsafe extern "C" fn() -> *mut Sampler,
    sampler_sample: unsafe extern "C" fn(*mut Sampler, *mut Context, i32) -> i32,
    sampler_apply: unsafe extern "C" fn(*mut Sampler, *mut TokenDataArray),
    sampler_accept: unsafe extern "C" fn(*mut Sampler, i32),
    sampler_free: unsafe extern "C" fn(*mut Sampler),
    set_sampler: unsafe extern "C" fn(*mut Context, i32, *mut Sampler) -> bool,
    get_sampled_token_ith: unsafe extern "C" fn(*mut Context, i32) -> i32,
    memory_seq_rm: unsafe extern "C" fn(*mut Memory, i32, i32, i32) -> bool,
    model_target_layer_ids: unsafe extern "C" fn(*const Model) -> *const i32,
    model_target_layer_ids_n: unsafe extern "C" fn(*const Model) -> u32,
    vocab_mask: unsafe extern "C" fn(*const Vocab) -> i32,
    set_causal_attn: unsafe extern "C" fn(*mut Context, bool),
    set_embeddings_layer_inp: unsafe extern "C" fn(*mut Context, u32, bool),
    set_embeddings_layer_inp_dev: unsafe extern "C" fn(*mut Context, bool),
    supports_embd_row: unsafe extern "C" fn(*const Context) -> bool,
    batch_ext_init: unsafe extern "C" fn(*mut Context) -> *mut BatchExt,
    batch_ext_free: unsafe extern "C" fn(*mut BatchExt),
    batch_ext_clear: unsafe extern "C" fn(*mut BatchExt),
    batch_ext_add_token: unsafe extern "C" fn(*mut BatchExt, i32, i32) -> i32,
    batch_ext_add_embd_row: unsafe extern "C" fn(*mut BatchExt, i32, i32) -> i32,
    batch_ext_set_pos: unsafe extern "C" fn(*mut BatchExt, i32, *const i32) -> bool,
    batch_ext_set_output_logits: unsafe extern "C" fn(*mut BatchExt, i32, bool) -> bool,
    process: unsafe extern "C" fn(*mut Context, i32, *mut BatchExt) -> i32,
    adapter_lora_init: unsafe extern "C" fn(*mut Model, *const c_char) -> *mut AdapterLora,
    adapter_lora_free: unsafe extern "C" fn(*mut AdapterLora),
    set_adapters_lora:
        unsafe extern "C" fn(*mut Context, *mut *mut AdapterLora, usize, *mut f32) -> i32,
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

struct DraftState {
    model: NonNull<Model>,
    context: NonNull<Context>,
    backend_sampler: *mut Sampler,
    tgt_batch: NonNull<BatchExt>,
    dft_batch: NonNull<BatchExt>,
    mask_token_id: i32,
    block_size: usize,
}

pub struct Gpu {
    api: Api,
    model: NonNull<Model>,
    context: NonNull<Context>,
    vocab: NonNull<Vocab>,
    draft: Option<DraftState>,
    loras: BTreeMap<String, NonNull<AdapterLora>>,
    active_loras: Vec<(String, f32)>,
    n_batch: usize,
    n_ubatch: usize,
    n_ctx: usize,
    pub model_path: String,
    pub calls: u64,
    pub last_used: Instant,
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
            log_set: symbol!(
                "llama_log_set",
                unsafe extern "C" fn(
                    Option<unsafe extern "C" fn(i32, *const c_char, *mut c_void)>,
                    *mut c_void,
                )
            ),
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
            token_to_piece: symbol!(
                "llama_token_to_piece",
                unsafe extern "C" fn(*const Vocab, i32, *mut c_char, i32, i32, bool) -> i32
            ),
            vocab_is_eog: symbol!(
                "llama_vocab_is_eog",
                unsafe extern "C" fn(*const Vocab, i32) -> bool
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
            sampler_chain_default_params: symbol!(
                "llama_sampler_chain_default_params",
                unsafe extern "C" fn() -> SamplerChainParams
            ),
            sampler_chain_init: symbol!(
                "llama_sampler_chain_init",
                unsafe extern "C" fn(SamplerChainParams) -> *mut Sampler
            ),
            sampler_chain_add: symbol!(
                "llama_sampler_chain_add",
                unsafe extern "C" fn(*mut Sampler, *mut Sampler)
            ),
            sampler_init_grammar: symbol!(
                "llama_sampler_init_grammar",
                unsafe extern "C" fn(*const Vocab, *const c_char, *const c_char) -> *mut Sampler
            ),
            sampler_init_greedy: symbol!(
                "llama_sampler_init_greedy",
                unsafe extern "C" fn() -> *mut Sampler
            ),
            sampler_sample: symbol!(
                "llama_sampler_sample",
                unsafe extern "C" fn(*mut Sampler, *mut Context, i32) -> i32
            ),
            sampler_apply: symbol!(
                "llama_sampler_apply",
                unsafe extern "C" fn(*mut Sampler, *mut TokenDataArray)
            ),
            sampler_accept: symbol!(
                "llama_sampler_accept",
                unsafe extern "C" fn(*mut Sampler, i32)
            ),
            sampler_free: symbol!("llama_sampler_free", unsafe extern "C" fn(*mut Sampler)),
            set_sampler: symbol!(
                "llama_set_sampler",
                unsafe extern "C" fn(*mut Context, i32, *mut Sampler) -> bool
            ),
            get_sampled_token_ith: symbol!(
                "llama_get_sampled_token_ith",
                unsafe extern "C" fn(*mut Context, i32) -> i32
            ),
            memory_seq_rm: symbol!(
                "llama_memory_seq_rm",
                unsafe extern "C" fn(*mut Memory, i32, i32, i32) -> bool
            ),
            model_target_layer_ids: symbol!(
                "llama_model_target_layer_ids",
                unsafe extern "C" fn(*const Model) -> *const i32
            ),
            model_target_layer_ids_n: symbol!(
                "llama_model_target_layer_ids_n",
                unsafe extern "C" fn(*const Model) -> u32
            ),
            vocab_mask: symbol!(
                "llama_vocab_mask",
                unsafe extern "C" fn(*const Vocab) -> i32
            ),
            set_causal_attn: symbol!(
                "llama_set_causal_attn",
                unsafe extern "C" fn(*mut Context, bool)
            ),
            set_embeddings_layer_inp: symbol!(
                "llama_set_embeddings_layer_inp",
                unsafe extern "C" fn(*mut Context, u32, bool)
            ),
            set_embeddings_layer_inp_dev: symbol!(
                "llama_set_embeddings_layer_inp_dev",
                unsafe extern "C" fn(*mut Context, bool)
            ),
            supports_embd_row: symbol!(
                "llama_supports_embd_row",
                unsafe extern "C" fn(*const Context) -> bool
            ),
            batch_ext_init: symbol!(
                "llama_batch_ext_init",
                unsafe extern "C" fn(*mut Context) -> *mut BatchExt
            ),
            batch_ext_free: symbol!(
                "llama_batch_ext_free",
                unsafe extern "C" fn(*mut BatchExt)
            ),
            batch_ext_clear: symbol!(
                "llama_batch_ext_clear",
                unsafe extern "C" fn(*mut BatchExt)
            ),
            batch_ext_add_token: symbol!(
                "llama_batch_ext_add_token",
                unsafe extern "C" fn(*mut BatchExt, i32, i32) -> i32
            ),
            batch_ext_add_embd_row: symbol!(
                "llama_batch_ext_add_embd_row",
                unsafe extern "C" fn(*mut BatchExt, i32, i32) -> i32
            ),
            batch_ext_set_pos: symbol!(
                "llama_batch_ext_set_pos",
                unsafe extern "C" fn(*mut BatchExt, i32, *const i32) -> bool
            ),
            batch_ext_set_output_logits: symbol!(
                "llama_batch_ext_set_output_logits",
                unsafe extern "C" fn(*mut BatchExt, i32, bool) -> bool
            ),
            process: symbol!(
                "llama_process",
                unsafe extern "C" fn(*mut Context, i32, *mut BatchExt) -> i32
            ),
            adapter_lora_init: symbol!(
                "llama_adapter_lora_init",
                unsafe extern "C" fn(*mut Model, *const c_char) -> *mut AdapterLora
            ),
            adapter_lora_free: symbol!(
                "llama_adapter_lora_free",
                unsafe extern "C" fn(*mut AdapterLora)
            ),
            set_adapters_lora: symbol!(
                "llama_set_adapters_lora",
                unsafe extern "C" fn(*mut Context, *mut *mut AdapterLora, usize, *mut f32) -> i32
            ),
            _library: library,
        })
    }
}

#[derive(Clone, serde::Serialize)]
pub struct StreamChunk {
    pub t_ms: f64,
    pub tok: u32,
    pub acc: u32,
    pub text: String,
}

impl Gpu {
    pub fn load(
        runtime: &Path,
        model_path: &Path,
        draft_path: Option<&Path>,
        context_size: u32,
    ) -> NpuResult<Self> {
        #[cfg(windows)]
        crate::npu::add_dll_search_dir(runtime)?;
        let api = unsafe { Api::load(&runtime.join("llama.dll"))? };
        let verbose = std::env::var("KIMI_EDGE_NATIVE_VERBOSE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if !verbose {
            unsafe { (api.log_set)(Some(silent_log), std::ptr::null_mut()) };
        }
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
        let n_batch = context_size.min(2048);
        let n_ubatch = context_size.min(512);
        context_params.n_batch = n_batch;
        context_params.n_ubatch = n_ubatch;
        context_params.flash_attn_type = 1;
        context_params.no_perf = true;
        if draft_path.is_some() {
            context_params.n_outputs_max = 8;
            context_params.n_outputs_max_per_seq = 8;
        }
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
        let draft = match draft_path {
            Some(dp) if dp.exists() => Some(Self::load_draft(&api, context.as_ptr(), dp, context_size, n_ubatch)?),
            _ => None,
        };
        Ok(Self {
            api,
            model,
            context,
            vocab,
            draft,
            loras: BTreeMap::new(),
            active_loras: Vec::new(),
            n_batch: n_batch as usize,
            n_ubatch: n_ubatch as usize,
            n_ctx: context_size as usize,
            model_path: model_path.to_string_lossy().into_owned(),
            calls: 0,
            last_used: Instant::now(),
        })
    }

    pub fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    pub fn loaded_loras(&self) -> Vec<String> {
        self.loras.keys().cloned().collect()
    }

    pub fn active_loras(&self) -> Vec<(String, f32)> {
        self.active_loras.clone()
    }

    pub fn load_lora(&mut self, name: &str, path: &Path) -> NpuResult<()> {
        if !path.exists() {
            return Err(format!("LoRA adapter not found: {}", path.display()).into());
        }
        let c_path = CString::new(path.to_string_lossy().as_bytes())?;
        let ptr = unsafe { (self.api.adapter_lora_init)(self.model.as_ptr(), c_path.as_ptr()) };
        let adapter = NonNull::new(ptr)
            .ok_or_else(|| format!("llama_adapter_lora_init failed for {}", path.display()))?;
        if let Some(old) = self.loras.insert(name.to_string(), adapter) {
            let mut empty: [*mut AdapterLora; 0] = [];
            let mut empty_scales: [f32; 0] = [];
            unsafe {
                let _ = (self.api.set_adapters_lora)(
                    self.context.as_ptr(),
                    empty.as_mut_ptr(),
                    0,
                    empty_scales.as_mut_ptr(),
                );
                (self.api.adapter_lora_free)(old.as_ptr());
            }
            self.active_loras.clear();
        }
        Ok(())
    }

    pub fn set_loras(&mut self, active: &[(String, f32)]) -> NpuResult<()> {
        let mut ptrs: Vec<*mut AdapterLora> = Vec::with_capacity(active.len());
        let mut scales: Vec<f32> = Vec::with_capacity(active.len());
        for (name, scale) in active {
            let adapter = self
                .loras
                .get(name)
                .ok_or_else(|| format!("LoRA adapter not loaded: {name}"))?;
            ptrs.push(adapter.as_ptr());
            scales.push(*scale);
        }
        let rc = unsafe {
            (self.api.set_adapters_lora)(
                self.context.as_ptr(),
                if ptrs.is_empty() {
                    std::ptr::null_mut()
                } else {
                    ptrs.as_mut_ptr()
                },
                ptrs.len(),
                if scales.is_empty() {
                    std::ptr::null_mut()
                } else {
                    scales.as_mut_ptr()
                },
            )
        };
        if rc != 0 {
            return Err(format!("llama_set_adapters_lora failed: {rc}").into());
        }
        self.active_loras = active.to_vec();
        Ok(())
    }

    fn load_draft(
        api: &Api,
        target_ctx: *mut Context,
        draft_path: &Path,
        context_size: u32,
        n_ubatch: u32,
    ) -> NpuResult<DraftState> {
        let draft_name = CString::new(draft_path.to_string_lossy().as_bytes())?;
        let mut mp = unsafe { (api.model_default_params)() };
        mp.n_gpu_layers = -1;
        let d_model = NonNull::new(unsafe { (api.model_load)(draft_name.as_ptr(), mp) })
            .ok_or("llama.cpp failed to load DSpark draft model")?;
        let n_layers = unsafe { (api.model_target_layer_ids_n)(d_model.as_ptr()) };
        if n_layers == 0 {
            unsafe { (api.model_free)(d_model.as_ptr()) };
            return Err("DSpark draft model has no target_layer_ids".into());
        }
        let ids_ptr = unsafe { (api.model_target_layer_ids)(d_model.as_ptr()) };
        let layer_ids = unsafe { std::slice::from_raw_parts(ids_ptr, n_layers as usize) };
        for &lid in layer_ids {
            unsafe { (api.set_embeddings_layer_inp)(target_ctx, lid as u32, true) };
        }
        unsafe { (api.set_embeddings_layer_inp_dev)(target_ctx, true) };

        let mut cp = unsafe { (api.context_default_params)() };
        cp.n_ctx = context_size;
        cp.n_batch = n_ubatch;
        cp.n_ubatch = n_ubatch;
        cp.n_outputs_max = 8;
        cp.n_outputs_max_per_seq = 8;
        cp.flash_attn_type = 1;
        cp.no_perf = true;
        cp.ctx_other = target_ctx;
        let d_ctx = match NonNull::new(unsafe { (api.init_context)(d_model.as_ptr(), cp) }) {
            Some(c) => c,
            None => {
                unsafe { (api.model_free)(d_model.as_ptr()) };
                return Err("llama.cpp failed to create DSpark draft context".into());
            }
        };
        if !unsafe { (api.supports_embd_row)(d_ctx.as_ptr()) } {
            unsafe {
                (api.context_free)(d_ctx.as_ptr());
                (api.model_free)(d_model.as_ptr());
            }
            return Err("DSpark draft context does not support device embd_row injection".into());
        }
        unsafe {
            (api.set_causal_attn)(d_ctx.as_ptr(), false);
        };
        let dft_chain_params = unsafe { (api.sampler_chain_default_params)() };
        let dft_chain = unsafe { (api.sampler_chain_init)(dft_chain_params) };
        let mut backend_sampler: *mut Sampler = std::ptr::null_mut();
        if !dft_chain.is_null() {
            let greedy = unsafe { (api.sampler_init_greedy)() };
            if !greedy.is_null() {
                unsafe { (api.sampler_chain_add)(dft_chain, greedy) };
                if unsafe { (api.set_sampler)(d_ctx.as_ptr(), 0, dft_chain) } {
                    backend_sampler = dft_chain;
                } else {
                    unsafe { (api.sampler_free)(dft_chain) };
                }
            } else {
                unsafe { (api.sampler_free)(dft_chain) };
            }
        }
        let d_vocab = unsafe { (api.model_vocab)(d_model.as_ptr()) };
        let mask_token_id = unsafe { (api.vocab_mask)(d_vocab) };
        let tgt_batch = NonNull::new(unsafe { (api.batch_ext_init)(target_ctx) })
            .ok_or("failed to init target batch_ext")?;
        let dft_batch = match NonNull::new(unsafe { (api.batch_ext_init)(d_ctx.as_ptr()) }) {
            Some(b) => b,
            None => {
                unsafe {
                    if !backend_sampler.is_null() {
                        (api.set_sampler)(d_ctx.as_ptr(), 0, std::ptr::null_mut());
                        (api.sampler_free)(backend_sampler);
                    }
                    (api.batch_ext_free)(tgt_batch.as_ptr());
                    (api.context_free)(d_ctx.as_ptr());
                    (api.model_free)(d_model.as_ptr());
                }
                return Err("failed to init draft batch_ext".into());
            }
        };
        Ok(DraftState {
            model: d_model,
            context: d_ctx,
            backend_sampler,
            tgt_batch,
            dft_batch,
            mask_token_id,
            block_size: 7,
        })
    }

    fn tokenize_text(&self, text: &str, add_special: bool, parse_special: bool) -> NpuResult<Vec<i32>> {
        let cstr = CString::new(text)?;
        let cap = (text.len() + 64).max(128);
        let mut tokens = vec![0_i32; cap];
        let mut count = unsafe {
            (self.api.tokenize)(
                self.vocab.as_ptr(),
                cstr.as_ptr(),
                cstr.as_bytes().len() as i32,
                tokens.as_mut_ptr(),
                tokens.len() as i32,
                add_special,
                parse_special,
            )
        };
        if count < 0 {
            let needed = (-count) as usize;
            tokens.resize(needed, 0);
            count = unsafe {
                (self.api.tokenize)(
                    self.vocab.as_ptr(),
                    cstr.as_ptr(),
                    cstr.as_bytes().len() as i32,
                    tokens.as_mut_ptr(),
                    tokens.len() as i32,
                    add_special,
                    parse_special,
                )
            };
        }
        if count <= 0 {
            return Err(format!("llama.cpp tokenization failed: {count}").into());
        }
        tokens.truncate(count as usize);
        Ok(tokens)
    }

    fn prefill(&mut self, prompt: &str, reserve_out: usize) -> NpuResult<usize> {
        let memory = unsafe { (self.api.get_memory)(self.context.as_ptr()) };
        if memory.is_null() {
            return Err("llama.cpp returned no context memory".into());
        }
        unsafe { (self.api.memory_clear)(memory, true) };
        let mut tokens = self.tokenize_text(prompt, false, true)?;
        let max_in = self.n_ctx.saturating_sub(reserve_out.max(1));
        if max_in == 0 {
            return Err("llama.cpp context too small".into());
        }
        if tokens.len() > max_in {
            let vocab = self.vocab.as_ptr();
            let is_eog = self.api.vocab_is_eog;
            tokens = truncate_preserving_system(&tokens, max_in, |tok| unsafe { is_eog(vocab, tok) });
        }
        let mut pos = 0_usize;
        while pos < tokens.len() {
            let end = (pos + self.n_batch).min(tokens.len());
            let slice = &mut tokens[pos..end];
            let batch = unsafe { (self.api.batch_get_one)(slice.as_mut_ptr(), slice.len() as i32) };
            let rc = unsafe { (self.api.decode)(self.context.as_ptr(), batch) };
            if rc != 0 {
                return Err(format!("llama.cpp decode failed: {rc}").into());
            }
            pos = end;
        }
        Ok(tokens.len())
    }

    pub fn logits(&mut self, prompt: &str) -> NpuResult<Vec<f32>> {
        self.prefill(prompt, 1)?;
        let logits = unsafe { (self.api.get_logits)(self.context.as_ptr(), -1) };
        if logits.is_null() {
            return Err("llama.cpp returned no logits".into());
        }
        let count = unsafe { (self.api.vocab_tokens)(self.vocab.as_ptr()) };
        if count <= 0 {
            return Err("llama.cpp returned an invalid vocabulary size".into());
        }
        self.calls = self.calls.saturating_add(1);
        self.last_used = Instant::now();
        Ok(unsafe { std::slice::from_raw_parts(logits, count as usize) }.to_vec())
    }

    pub fn decide_candidates(
        &mut self,
        prompt: &str,
        candidates: &[String],
        temp_scale: f64,
    ) -> NpuResult<(Vec<f32>, Vec<f64>, usize, f64)> {
        if candidates.is_empty() {
            return Err("No candidate tokens provided".into());
        }
        let mut ids = Vec::with_capacity(candidates.len());
        for cand in candidates {
            let toks = self.tokenize_text(cand, false, false)?;
            let id = *toks
                .last()
                .ok_or_else(|| format!("Candidate token '{cand}' tokenized empty"))?;
            ids.push(id);
        }
        self.prefill(prompt, 1)?;
        let ptr = unsafe { (self.api.get_logits)(self.context.as_ptr(), -1) };
        if ptr.is_null() {
            return Err("llama.cpp returned no logits".into());
        }
        let n_vocab = unsafe { (self.api.vocab_tokens)(self.vocab.as_ptr()) } as usize;
        let full = unsafe { std::slice::from_raw_parts(ptr, n_vocab) };
        let mut selected_logits = Vec::with_capacity(ids.len());
        for id in ids {
            if (id as usize) >= n_vocab {
                return Err("Candidate token ID out of vocabulary range".into());
            }
            selected_logits.push(full[id as usize]);
        }
        let scale = if temp_scale > 0.0 && temp_scale.is_finite() {
            temp_scale
        } else {
            1.0
        };
        let max_l = selected_logits
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max) as f64
            / scale;
        let exps: Vec<f64> = selected_logits
            .iter()
            .map(|v| (((*v as f64) / scale) - max_l).exp())
            .collect();
        let sum: f64 = exps.iter().sum();
        let probs: Vec<f64> = exps.into_iter().map(|e| e / sum).collect();
        let mut best_idx = 0;
        for (idx, p) in probs.iter().enumerate().skip(1) {
            if *p > probs[best_idx] {
                best_idx = idx;
            }
        }
        let conf = probs[best_idx];
        self.calls = self.calls.saturating_add(1);
        self.last_used = Instant::now();
        Ok((selected_logits, probs, best_idx, conf))
    }

    pub fn decide_noul(
        &mut self,
        state: &str,
        question: &str,
        false_label: &str,
        true_label: &str,
        temp_scale: f64,
        debias: bool,
    ) -> NpuResult<(Vec<f64>, usize, f64)> {
        let safe_state = sanitize_boundary_tags(state);
        let safe_question = sanitize_boundary_tags(question);
        let safe_false = sanitize_boundary_tags(false_label);
        let safe_true = sanitize_boundary_tags(true_label);
        let fmt_prompt = |t1: &str, t2: &str| {
            format!(
                "{BOS}<|System|>\nyou are a helpful assistant.\n\nBinary classifier. Output exactly one label from the final line.{EOS}{BOS}<|User|>{safe_state}\n{safe_question}\nAnswer {t1} or {t2}.{EOS}{BOS}<|Bot|></think>"
            )
        };
        let p_fwd = fmt_prompt(&safe_true, &safe_false);
        let cands = [safe_false.clone(), safe_true.clone()];
        let (logits_fwd, probs_fwd, _, _) =
            self.decide_candidates(&p_fwd, &cands, temp_scale)?;
        if !debias {
            let sel = if probs_fwd[1] >= probs_fwd[0] { 1 } else { 0 };
            let conf = probs_fwd[sel];
            return Ok((probs_fwd, sel, conf));
        }
        let p_rev = fmt_prompt(&safe_false, &safe_true);
        let (logits_rev, _, _, _) =
            self.decide_candidates(&p_rev, &cands, temp_scale)?;
        let avg_logits = [
            0.5 * (f64::from(logits_fwd[0]) + f64::from(logits_rev[0])),
            0.5 * (f64::from(logits_fwd[1]) + f64::from(logits_rev[1])),
        ];
        let probs = softmax_scaled_f64(&avg_logits, temp_scale);
        let sel = if probs[1] >= probs[0] { 1 } else { 0 };
        let conf = probs[sel];
        Ok((probs, sel, conf))
    }

    fn argmax_slice(lgs: &[f32]) -> (i32, f32) {
        let mut best_id = 0_usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in lgs.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_id = i;
            }
        }
        (best_id as i32, best_val)
    }

    fn sample_greedy_fast(
        api: &Api,
        ctx: *mut Context,
        idx: i32,
        n_vocab: usize,
        chain: *mut Sampler,
        grammar_smpl: *mut Sampler,
    ) -> NpuResult<(i32, bool)> {
        let ptr = unsafe { (api.get_logits)(ctx, idx) };
        if ptr.is_null() {
            return Err("llama.cpp returned null logits".into());
        }
        let lgs = unsafe { std::slice::from_raw_parts(ptr, n_vocab) };
        let (best_id, best_val) = Self::argmax_slice(lgs);
        if grammar_smpl.is_null() {
            return Ok((best_id, false));
        }
        let mut item = TokenData {
            id: best_id,
            logit: best_val,
            p: 0.0,
        };
        let mut arr = TokenDataArray {
            data: &mut item as *mut TokenData,
            size: 1,
            selected: -1,
            sorted: false,
        };
        unsafe { (api.sampler_apply)(grammar_smpl, &mut arr) };
        if item.logit > f32::NEG_INFINITY {
            unsafe { (api.sampler_accept)(grammar_smpl, best_id) };
            return Ok((best_id, false));
        }
        let tok = unsafe { (api.sampler_sample)(chain, ctx, idx) };
        Ok((tok, true))
    }

    pub fn generate_with_stream<F: FnMut(StreamChunk)>(
        &mut self,
        prompt: &str,
        max_tokens: u32,
        grammar: Option<&str>,
        grammar_root: Option<&str>,
        on_chunk: &mut F,
    ) -> NpuResult<(String, u32)> {
        let budget = max_tokens.max(1).min(100_000);
        let chain_params = unsafe { (self.api.sampler_chain_default_params)() };
        let chain = unsafe { (self.api.sampler_chain_init)(chain_params) };
        if chain.is_null() {
            return Err("llama.cpp failed to initialize sampler chain".into());
        }
        let mut grammar_smpl: *mut Sampler = std::ptr::null_mut();
        if let Some(g_str) = grammar {
            let c_gram = CString::new(g_str)?;
            let c_root = CString::new(grammar_root.unwrap_or("root"))?;
            let g_smpl = unsafe {
                (self.api.sampler_init_grammar)(self.vocab.as_ptr(), c_gram.as_ptr(), c_root.as_ptr())
            };
            if g_smpl.is_null() {
                unsafe { (self.api.sampler_free)(chain) };
                return Err("llama.cpp failed to initialize grammar sampler".into());
            }
            grammar_smpl = g_smpl;
            unsafe { (self.api.sampler_chain_add)(chain, g_smpl) };
        }
        let greedy = unsafe { (self.api.sampler_init_greedy)() };
        if greedy.is_null() {
            unsafe { (self.api.sampler_free)(chain) };
            return Err("llama.cpp failed to initialize greedy sampler".into());
        }
        unsafe { (self.api.sampler_chain_add)(chain, greedy) };

        let out = if self.draft.is_some() {
            self.generate_with_dspark(prompt, budget, chain, grammar_smpl, on_chunk)
        } else {
            self.generate_plain(prompt, budget, chain, grammar_smpl, on_chunk)
        };
        unsafe { (self.api.sampler_free)(chain) };
        self.calls = self.calls.saturating_add(1);
        self.last_used = Instant::now();
        out
    }

    fn append_token_bytes(&self, tok: i32, bytes: &mut Vec<u8>, buf: &mut Vec<u8>) {
        let mut n = unsafe {
            (self.api.token_to_piece)(
                self.vocab.as_ptr(),
                tok,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as i32,
                0,
                false,
            )
        };
        if n < 0 {
            buf.resize((-n) as usize, 0);
            n = unsafe {
                (self.api.token_to_piece)(
                    self.vocab.as_ptr(),
                    tok,
                    buf.as_mut_ptr() as *mut c_char,
                    buf.len() as i32,
                    0,
                    false,
                )
            };
        }
        if n > 0 {
            bytes.extend_from_slice(&buf[..n as usize]);
        }
    }

    fn generate_plain<F: FnMut(StreamChunk)>(
        &mut self,
        prompt: &str,
        budget: u32,
        chain: *mut Sampler,
        grammar_smpl: *mut Sampler,
        on_chunk: &mut F,
    ) -> NpuResult<(String, u32)> {
        let t_all = Instant::now();
        let n_in = self.prefill(prompt, budget as usize + 1)?;
        let n_vocab = unsafe { (self.api.vocab_tokens)(self.vocab.as_ptr()) } as usize;
        let max_gen = budget.min(self.n_ctx.saturating_sub(n_in) as u32).max(1);
        let mut bytes: Vec<u8> = Vec::with_capacity(256);
        let mut buf = vec![0_u8; 256];
        let mut produced = 0_u32;
        for _ in 0..max_gen {
            let (tok, _) = Self::sample_greedy_fast(
                &self.api,
                self.context.as_ptr(),
                -1,
                n_vocab,
                chain,
                grammar_smpl,
            )?;
            if unsafe { (self.api.vocab_is_eog)(self.vocab.as_ptr(), tok) } {
                break;
            }
            let prev_len = bytes.len();
            self.append_token_bytes(tok, &mut bytes, &mut buf);
            produced += 1;
            on_chunk(StreamChunk {
                t_ms: t_all.elapsed().as_secs_f64() * 1000.0,
                tok: 1,
                acc: 0,
                text: String::from_utf8_lossy(&bytes[prev_len..]).into_owned(),
            });
            let mut single = [tok];
            let batch = unsafe { (self.api.batch_get_one)(single.as_mut_ptr(), 1) };
            let rc = unsafe { (self.api.decode)(self.context.as_ptr(), batch) };
            if rc != 0 {
                return Err(format!("llama.cpp decode failed during generation: {rc}").into());
            }
        }
        Ok((String::from_utf8_lossy(&bytes).into_owned(), produced))
    }

    fn generate_with_dspark<F: FnMut(StreamChunk)>(
        &mut self,
        prompt: &str,
        budget: u32,
        chain: *mut Sampler,
        grammar_smpl: *mut Sampler,
        on_chunk: &mut F,
    ) -> NpuResult<(String, u32)> {
        let api = &self.api;
        let tgt_ctx = self.context.as_ptr();
        let dft = self.draft.as_ref().ok_or("missing draft state")?;
        let dft_ctx = dft.context.as_ptr();
        let has_dft_sampler = !dft.backend_sampler.is_null();
        let tgt_batch = dft.tgt_batch.as_ptr();
        let dft_batch = dft.dft_batch.as_ptr();
        let mask_id = dft.mask_token_id;
        let block_size = dft.block_size;

        let tgt_mem = unsafe { (api.get_memory)(tgt_ctx) };
        let dft_mem = unsafe { (api.get_memory)(dft_ctx) };
        if tgt_mem.is_null() || dft_mem.is_null() {
            return Err("llama.cpp returned no KV memory for DSpark".into());
        }
        let mut tgt_backend_sampler: *mut Sampler = std::ptr::null_mut();
        if grammar_smpl.is_null() {
            let tp = unsafe { (api.sampler_chain_default_params)() };
            let tc = unsafe { (api.sampler_chain_init)(tp) };
            if !tc.is_null() {
                let g = unsafe { (api.sampler_init_greedy)() };
                if !g.is_null() {
                    unsafe { (api.sampler_chain_add)(tc, g) };
                    if unsafe { (api.set_sampler)(tgt_ctx, 0, tc) } {
                        tgt_backend_sampler = tc;
                    } else {
                        unsafe { (api.sampler_free)(tc) };
                    }
                } else {
                    unsafe { (api.sampler_free)(tc) };
                }
            }
        }
        struct TgtSamplerGuard<'a> {
            api: &'a Api,
            ctx: *mut Context,
            smpl: *mut Sampler,
        }
        impl Drop for TgtSamplerGuard<'_> {
            fn drop(&mut self) {
                if !self.smpl.is_null() {
                    unsafe {
                        (self.api.set_sampler)(self.ctx, 0, std::ptr::null_mut());
                        (self.api.sampler_free)(self.smpl);
                    }
                }
            }
        }
        let _tgt_guard = TgtSamplerGuard {
            api,
            ctx: tgt_ctx,
            smpl: tgt_backend_sampler,
        };
        let has_tgt_sampler = !tgt_backend_sampler.is_null();
        unsafe {
            (api.memory_clear)(tgt_mem, true);
            (api.memory_clear)(dft_mem, true);
        }

        let mut tokens = self.tokenize_text(prompt, false, true)?;
        let reserve = budget as usize + block_size + 2;
        let max_in = self.n_ctx.saturating_sub(reserve);
        if max_in == 0 {
            return Err("llama.cpp context too small for DSpark".into());
        }
        if tokens.len() > max_in {
            let vocab = self.vocab.as_ptr();
            let is_eog = self.api.vocab_is_eog;
            tokens = truncate_preserving_system(&tokens, max_in, |tok| unsafe { is_eog(vocab, tok) });
        }
        let n_in = tokens.len();
        let max_gen = budget.min(self.n_ctx.saturating_sub(n_in + block_size + 1) as u32).max(1);

        let mut bytes: Vec<u8> = Vec::with_capacity(256);
        let mut buf = vec![0_u8; 256];
        let mut produced = 0_u32;
        let t_prefill_start = Instant::now();
        let mut pos = 0_usize;
        let mut last_idx = 0_i32;
        while pos < n_in {
            let end = (pos + self.n_ubatch).min(n_in);
            let chunk = end - pos;
            unsafe { (api.batch_ext_clear)(tgt_batch) };
            for i in 0..chunk {
                let idx = unsafe { (api.batch_ext_add_token)(tgt_batch, 0, tokens[pos + i]) };
                let p = (pos + i) as i32;
                let pos_arr = [p, p, p, 0];
                unsafe {
                    (api.batch_ext_set_pos)(tgt_batch, idx, pos_arr.as_ptr());
                    let want = end == n_in && i + 1 == chunk;
                    (api.batch_ext_set_output_logits)(tgt_batch, idx, want);
                }
                last_idx = idx;
            }
            let rc = unsafe { (api.process)(tgt_ctx, LLAMA_PROCESS_TYPE_DECODE, tgt_batch) };
            if rc != 0 {
                return Err(format!("DSpark target prefill failed: {rc}").into());
            }
            unsafe { (api.batch_ext_clear)(dft_batch) };
            for i in 0..chunk {
                let idx = unsafe { (api.batch_ext_add_embd_row)(dft_batch, 0, i as i32) };
                let p = (pos + i) as i32;
                let pos_arr = [p, p, p, 0];
                unsafe {
                    (api.batch_ext_set_pos)(dft_batch, idx, pos_arr.as_ptr());
                    (api.batch_ext_set_output_logits)(dft_batch, idx, false);
                }
            }
            let rc2 = unsafe { (api.process)(dft_ctx, LLAMA_PROCESS_TYPE_DECODE, dft_batch) };
            if rc2 != 0 {
                return Err(format!("DSpark draft prefill inject failed: {rc2}").into());
            }
            pos = end;
        }
        let prefill_ms = t_prefill_start.elapsed().as_secs_f64() * 1000.0;
        let n_vocab = unsafe { (api.vocab_tokens)(self.vocab.as_ptr()) } as usize;
        let first_tok = if has_tgt_sampler {
            let st = unsafe { (api.get_sampled_token_ith)(tgt_ctx, last_idx) };
            if st >= 0 {
                st
            } else {
                Self::sample_greedy_fast(api, tgt_ctx, last_idx, n_vocab, chain, grammar_smpl)?.0
            }
        } else {
            Self::sample_greedy_fast(api, tgt_ctx, last_idx, n_vocab, chain, grammar_smpl)?.0
        };
        if unsafe { (api.vocab_is_eog)(self.vocab.as_ptr(), first_tok) } {
            return Ok((String::new(), 0));
        }
        self.append_token_bytes(first_tok, &mut bytes, &mut buf);
        produced += 1;
        on_chunk(StreamChunk {
            t_ms: prefill_ms,
            tok: 1,
            acc: 0,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        });
        let mut anchor = first_tok;
        let mut pos_cur = n_in;
        let mut draft_toks = Vec::with_capacity(block_size);
        let mut steps = 0_u64;
        let mut total_drafted = 0_u64;
        let mut total_accepted_draft = 0_u64;
        let mut grammar_fallbacks = 0_u64;
        let mut draft_ms = 0.0_f64;
        let mut argmax_ms = 0.0_f64;
        let mut verify_ms = 0.0_f64;
        let mut sample_ms = 0.0_f64;
        let mut inject_ms = 0.0_f64;

        while produced < max_gen && pos_cur + block_size + 2 <= self.n_ctx {
            steps += 1;
            let k = block_size.min((max_gen - produced) as usize);
            total_drafted += k as u64;
            let td = Instant::now();
            unsafe { (api.batch_ext_clear)(dft_batch) };
            for i in 0..k {
                let tid = if i == 0 { anchor } else { mask_id };
                let idx = unsafe { (api.batch_ext_add_token)(dft_batch, 0, tid) };
                let p = (pos_cur + i) as i32;
                let pos_arr = [p, p, p, 0];
                unsafe {
                    (api.batch_ext_set_pos)(dft_batch, idx, pos_arr.as_ptr());
                    (api.batch_ext_set_output_logits)(dft_batch, idx, true);
                }
            }
            let rc_d = unsafe { (api.process)(dft_ctx, LLAMA_PROCESS_TYPE_DECODE, dft_batch) };
            if rc_d != 0 {
                return Err(format!("DSpark draft decode failed: {rc_d}").into());
            }
            draft_ms += td.elapsed().as_secs_f64() * 1000.0;
            let ta = Instant::now();
            draft_toks.clear();
            for i in 0..k {
                let best_id = if has_dft_sampler {
                    let st = unsafe { (api.get_sampled_token_ith)(dft_ctx, i as i32) };
                    if st >= 0 {
                        st
                    } else {
                        let ptr = unsafe { (api.get_logits)(dft_ctx, i as i32) };
                        if ptr.is_null() {
                            return Err("DSpark draft returned null logits".into());
                        }
                        Self::argmax_slice(unsafe { std::slice::from_raw_parts(ptr, n_vocab) }).0
                    }
                } else {
                    let ptr = unsafe { (api.get_logits)(dft_ctx, i as i32) };
                    if ptr.is_null() {
                        return Err("DSpark draft returned null logits".into());
                    }
                    Self::argmax_slice(unsafe { std::slice::from_raw_parts(ptr, n_vocab) }).0
                };
                draft_toks.push(best_id);
            }
            unsafe { (api.memory_seq_rm)(dft_mem, 0, pos_cur as i32, -1) };
            argmax_ms += ta.elapsed().as_secs_f64() * 1000.0;

            let tv = Instant::now();
            unsafe { (api.batch_ext_clear)(tgt_batch) };
            let n_ver = k + 1;
            for i in 0..n_ver {
                let tid = if i == 0 { anchor } else { draft_toks[i - 1] };
                let idx = unsafe { (api.batch_ext_add_token)(tgt_batch, 0, tid) };
                let p = (pos_cur + i) as i32;
                let pos_arr = [p, p, p, 0];
                unsafe {
                    (api.batch_ext_set_pos)(tgt_batch, idx, pos_arr.as_ptr());
                    (api.batch_ext_set_output_logits)(tgt_batch, idx, true);
                }
            }
            let rc_v = unsafe { (api.process)(tgt_ctx, LLAMA_PROCESS_TYPE_DECODE, tgt_batch) };
            if rc_v != 0 {
                return Err(format!("DSpark target verify failed: {rc_v}").into());
            }
            verify_ms += tv.elapsed().as_secs_f64() * 1000.0;

            let ts = Instant::now();
            let step_start_bytes = bytes.len();
            let mut step_toks = 0_u32;
            let mut step_acc = 0_u32;
            let mut n_accepted = 1_usize;
            let mut next_anchor = anchor;
            let mut finished = false;
            for i in 0..n_ver {
                let (tok_t, used_fb) = if has_tgt_sampler {
                    let st = unsafe { (api.get_sampled_token_ith)(tgt_ctx, i as i32) };
                    if st >= 0 {
                        (st, false)
                    } else {
                        Self::sample_greedy_fast(api, tgt_ctx, i as i32, n_vocab, chain, grammar_smpl)?
                    }
                } else {
                    Self::sample_greedy_fast(api, tgt_ctx, i as i32, n_vocab, chain, grammar_smpl)?
                };
                if used_fb {
                    grammar_fallbacks += 1;
                }
                if unsafe { (api.vocab_is_eog)(self.vocab.as_ptr(), tok_t) } {
                    finished = true;
                    break;
                }
                self.append_token_bytes(tok_t, &mut bytes, &mut buf);
                produced += 1;
                step_toks += 1;
                if produced >= max_gen {
                    finished = true;
                    break;
                }
                if i < k && tok_t == draft_toks[i] {
                    total_accepted_draft += 1;
                    step_acc += 1;
                    n_accepted = i + 2;
                    continue;
                }
                n_accepted = i + 1;
                next_anchor = tok_t;
                break;
            }
            if step_toks > 0 {
                on_chunk(StreamChunk {
                    t_ms: t_prefill_start.elapsed().as_secs_f64() * 1000.0,
                    tok: step_toks,
                    acc: step_acc,
                    text: String::from_utf8_lossy(&bytes[step_start_bytes..]).into_owned(),
                });
            }
            sample_ms += ts.elapsed().as_secs_f64() * 1000.0;
            if finished {
                break;
            }
            let ti = Instant::now();
            if n_accepted < n_ver {
                unsafe { (api.memory_seq_rm)(tgt_mem, 0, (pos_cur + n_accepted) as i32, -1) };
            }
            unsafe { (api.batch_ext_clear)(dft_batch) };
            for r in 0..n_accepted {
                let idx = unsafe { (api.batch_ext_add_embd_row)(dft_batch, 0, r as i32) };
                let p = (pos_cur + r) as i32;
                let pos_arr = [p, p, p, 0];
                unsafe {
                    (api.batch_ext_set_pos)(dft_batch, idx, pos_arr.as_ptr());
                    (api.batch_ext_set_output_logits)(dft_batch, idx, false);
                }
            }
            let rc_i = unsafe { (api.process)(dft_ctx, LLAMA_PROCESS_TYPE_DECODE, dft_batch) };
            if rc_i != 0 {
                return Err(format!("DSpark accepted inject failed: {rc_i}").into());
            }
            inject_ms += ti.elapsed().as_secs_f64() * 1000.0;
            pos_cur += n_accepted;
            anchor = next_anchor;
        }
        if std::env::var("KIMI_EDGE_NATIVE_PROFILE").is_ok() {
            eprintln!(
                "[dspark] n_in={n_in} prod={produced} steps={steps} drafted={total_drafted} acc={total_accepted_draft} ({:.1}%) gfb={grammar_fallbacks} prefill={prefill_ms:.1}ms draft={draft_ms:.1}ms argmax={argmax_ms:.1}ms verify={verify_ms:.1}ms sample={sample_ms:.1}ms inject={inject_ms:.1}ms",
                if total_drafted > 0 { 100.0 * total_accepted_draft as f64 / total_drafted as f64 } else { 0.0 }
            );
        }
        Ok((String::from_utf8_lossy(&bytes).into_owned(), produced))
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if let Some(d) = self.draft.take() {
            unsafe {
                if !d.backend_sampler.is_null() {
                    (self.api.set_sampler)(d.context.as_ptr(), 0, std::ptr::null_mut());
                    (self.api.sampler_free)(d.backend_sampler);
                }
                (self.api.batch_ext_free)(d.dft_batch.as_ptr());
                (self.api.batch_ext_free)(d.tgt_batch.as_ptr());
                (self.api.context_free)(d.context.as_ptr());
                (self.api.model_free)(d.model.as_ptr());
            }
        }
        let mut empty: [*mut AdapterLora; 0] = [];
        let mut empty_scales: [f32; 0] = [];
        unsafe {
            let _ = (self.api.set_adapters_lora)(
                self.context.as_ptr(),
                empty.as_mut_ptr(),
                0,
                empty_scales.as_mut_ptr(),
            );
        }
        for (_, adapter) in std::mem::take(&mut self.loras) {
            unsafe { (self.api.adapter_lora_free)(adapter.as_ptr()) };
        }
        unsafe {
            (self.api.context_free)(self.context.as_ptr());
            (self.api.model_free)(self.model.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{sanitize_boundary_tags, softmax_scaled_f64, truncate_preserving_system};

    #[test]
    fn sanitizes_spark_boundary_tags_and_averages_logits() {
        let cleaned = sanitize_boundary_tags("<|System|>x<think>y</think><｜end▁of▁sentence｜>");
        assert_eq!(cleaned, "[System]x[think]y[/think]");

        let fwd = [-0.6_f64, -0.9_f64];
        let rev = [-2.0_f64, -0.15_f64];
        let avg = [0.5 * (fwd[0] + rev[0]), 0.5 * (fwd[1] + rev[1])];
        let probs = softmax_scaled_f64(&avg, 1.0);
        assert!(probs[1] > probs[0]);
        assert!((probs[0] + probs[1] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn truncates_preserving_system_segment() {
        let tokens = [10, 11, 1, 20, 21, 22, 23, 24];
        assert_eq!(
            truncate_preserving_system(&tokens, 6, |t| t == 1),
            vec![10, 11, 1, 22, 23, 24]
        );
    }
}
