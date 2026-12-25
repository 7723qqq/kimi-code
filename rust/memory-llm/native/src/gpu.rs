use std::{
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

const BOS: &str = "<｜start▁of▁sentence｜>";
const EOS: &str = "<｜end▁of▁sentence｜>";

unsafe extern "C" fn silent_log(_level: i32, _text: *const c_char, _user_data: *mut c_void) {}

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
    sampler_free: unsafe extern "C" fn(*mut Sampler),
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
    n_batch: usize,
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
            sampler_free: symbol!("llama_sampler_free", unsafe extern "C" fn(*mut Sampler)),
            _library: library,
        })
    }
}

impl Gpu {
    pub fn load(runtime: &Path, model_path: &Path, context_size: u32) -> NpuResult<Self> {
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
        context_params.n_batch = n_batch;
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
            n_batch: n_batch as usize,
            n_ctx: context_size as usize,
            model_path: model_path.to_string_lossy().into_owned(),
            calls: 0,
            last_used: Instant::now(),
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
            let start = tokens.len() - max_in;
            tokens = tokens.split_off(start);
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
        let fmt_prompt = |t1: &str, t2: &str| {
            format!(
                "{BOS}<|System|>\nyou are a helpful assistant.\n\nBinary classifier. Output {t1} or {t2} only.{EOS}{BOS}<|User|>{state}\n{question}\nAnswer {t1} or {t2}.{EOS}{BOS}<|Bot|></think>"
            )
        };
        let p_fwd = fmt_prompt(true_label, false_label);
        let (_, probs_fwd, _, _) =
            self.decide_candidates(&p_fwd, &[false_label.to_string(), true_label.to_string()], temp_scale)?;
        if !debias {
            let sel = if probs_fwd[1] >= probs_fwd[0] { 1 } else { 0 };
            let conf = probs_fwd[sel];
            return Ok((probs_fwd, sel, conf));
        }
        let p_rev = fmt_prompt(false_label, true_label);
        let (_, probs_rev, _, _) =
            self.decide_candidates(&p_rev, &[false_label.to_string(), true_label.to_string()], temp_scale)?;
        let p_false = 0.5 * (probs_fwd[0] + probs_rev[0]);
        let p_true = 0.5 * (probs_fwd[1] + probs_rev[1]);
        let sel = if p_true >= p_false { 1 } else { 0 };
        let conf = if sel == 1 { p_true } else { p_false };
        Ok((vec![p_false, p_true], sel, conf))
    }

    pub fn generate(
        &mut self,
        prompt: &str,
        max_tokens: u32,
        grammar: Option<&str>,
        grammar_root: Option<&str>,
    ) -> NpuResult<(String, u32)> {
        let budget = max_tokens.max(1).min(1024);
        let n_in = self.prefill(prompt, budget as usize + 1)?;
        let max_gen = budget.min(self.n_ctx.saturating_sub(n_in) as u32).max(1);

        let chain_params = unsafe { (self.api.sampler_chain_default_params)() };
        let chain = unsafe { (self.api.sampler_chain_init)(chain_params) };
        if chain.is_null() {
            return Err("llama.cpp failed to initialize sampler chain".into());
        }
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
            unsafe { (self.api.sampler_chain_add)(chain, g_smpl) };
        }
        let greedy = unsafe { (self.api.sampler_init_greedy)() };
        if greedy.is_null() {
            unsafe { (self.api.sampler_free)(chain) };
            return Err("llama.cpp failed to initialize greedy sampler".into());
        }
        unsafe { (self.api.sampler_chain_add)(chain, greedy) };

        let mut bytes: Vec<u8> = Vec::with_capacity(256);
        let mut buf = vec![0_u8; 256];
        let mut produced = 0_u32;
        for _ in 0..max_gen {
            let tok = unsafe { (self.api.sampler_sample)(chain, self.context.as_ptr(), -1) };
            if unsafe { (self.api.vocab_is_eog)(self.vocab.as_ptr(), tok) } {
                break;
            }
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
            produced += 1;
            let mut single = [tok];
            let batch = unsafe { (self.api.batch_get_one)(single.as_mut_ptr(), 1) };
            let rc = unsafe { (self.api.decode)(self.context.as_ptr(), batch) };
            if rc != 0 {
                unsafe { (self.api.sampler_free)(chain) };
                return Err(format!("llama.cpp decode failed during generation: {rc}").into());
            }
        }
        unsafe { (self.api.sampler_free)(chain) };
        self.calls = self.calls.saturating_add(1);
        self.last_used = Instant::now();
        Ok((String::from_utf8_lossy(&bytes).into_owned(), produced))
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
