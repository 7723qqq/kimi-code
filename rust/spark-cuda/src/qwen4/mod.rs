use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::mpsc;
use std::thread::JoinHandle;

use crate::cuda::{CuDevicePtr, CuEvent, CuFunction, CuGraphExec, CuModule, CudaContext};
use crate::gpu_lock::GpuLease;

pub mod config;
pub mod store;
mod batch;
mod spec;

use config::{LayerKind, Qwen4Config};
use store::{Dtype, Store};

#[derive(Clone, Copy)]
struct Q4Matrix {
    qw: CuDevicePtr,
    sc: CuDevicePtr,
    gscale: f32,
    n: usize,
    k: usize,
}

pub const QWEN4_KERNELS_CU: &str = include_str!("../kernels/qwen4.cu");


struct IoJob {
    file_idx: usize,
    off: u64,
    dst: usize,
    len: usize,
    tag: usize,
}

struct IoPool {
    senders: Vec<mpsc::Sender<IoJob>>,
    done_rx: mpsc::Receiver<(usize, Result<(), String>)>,
    handles: Vec<JoinHandle<()>>,
    next: Cell<usize>,
}

impl IoPool {
    fn new(paths: &[std::path::PathBuf], workers: usize) -> Result<Self, String> {
        let (done_tx, done_rx) = mpsc::channel::<(usize, Result<(), String>)>();
        let mut senders = Vec::new();
        let mut handles = Vec::new();
        for w in 0..workers {
            let (tx, rx) = mpsc::channel::<IoJob>();
            let files: Vec<std::fs::File> = paths
                .iter()
                .map(|p| std::fs::File::open(p).map_err(|e| format!("open worker {w} {}: {e}", p.display())))
                .collect::<Result<_, _>>()?;
            let dtx = done_tx.clone();
            let handle = std::thread::Builder::new()
                .name(format!("qwen4-io-{w}"))
                .spawn(move || {
                    use std::os::windows::fs::FileExt;
                    while let Ok(job) = rx.recv() {
                        let res = (|| -> Result<(), String> {
                            let f = files.get(job.file_idx).ok_or("bad file idx")?;
                            let dst = unsafe { std::slice::from_raw_parts_mut(job.dst as *mut u8, job.len) };
                            let mut pos = job.off;
                            let mut done = 0usize;
                            while done < dst.len() {
                                let n = f.seek_read(&mut dst[done..], pos).map_err(|e| e.to_string())?;
                                if n == 0 {
                                    return Err(format!("unexpected EOF off {pos}"));
                                }
                                done += n;
                                pos += n as u64;
                            }
                            Ok(())
                        })();
                        let _ = dtx.send((job.tag, res));
                    }
                })
                .map_err(|e| format!("spawn io worker: {e}"))?;
            senders.push(tx);
            handles.push(handle);
        }
        Ok(Self { senders, done_rx, handles, next: Cell::new(0) })
    }

    fn read_batch_with<F>(&self, jobs: &[IoJob], mut on_done: F) -> Result<(), String>
    where
        F: FnMut(usize) -> Result<(), String>,
    {
        if jobs.is_empty() {
            return Ok(());
        }
        let nw = self.senders.len();
        let mut queued = 0usize;
        for job in jobs {
            let w = self.next.get() % nw;
            self.next.set(w + 1);
            if self.senders[w]
                .send(IoJob {
                    file_idx: job.file_idx,
                    off: job.off,
                    dst: job.dst,
                    len: job.len,
                    tag: job.tag,
                })
                .is_ok()
            {
                queued += 1;
            }
        }
        let mut first_err: Option<String> = None;
        for _ in 0..queued {
            match self.done_rx.recv() {
                Ok((tag, Ok(()))) => {
                    if first_err.is_none()
                        && let Err(e) = on_done(tag)
                    {
                        first_err = Some(e);
                    }
                }
                Ok((_tag, Err(e))) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(format!("io pool done channel: {e}"));
                    }
                    break;
                }
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.senders.clear();
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

struct Q4Kernels {
    norm_zero_group: CuFunction,
    ple_gate: CuFunction,
    ple_conv_step: CuFunction,
    add_bf16: CuFunction,
    gdn_conv_step: CuFunction,
    gdn_step: CuFunction,
    attn_qk_prep: CuFunction,
    attn_decode: CuFunction,
    attn_decode_sel: CuFunction,
    indexer_q_prep: CuFunction,
    indexer_group_compress: CuFunction,
    indexer_scores: CuFunction,
    max_abs_bf16: CuFunction,
    max_abs_mxfp8: CuFunction,
    quant_bf16: CuFunction,
    quant_mxfp8: CuFunction,
    nvfp4_gemv_rows: CuFunction,
    emb_lookup_nvfp4: CuFunction,
    hc_up_combine: CuFunction,
    hc_inject_w: CuFunction,
    gu_act_shared: CuFunction,
    gu_act_slots: CuFunction,
    moe_down_accum: CuFunction,
    gemv_multi4: CuFunction,
    gemv_inject: CuFunction,
    router_topk: CuFunction,
    argmax_partial: CuFunction,
    topk_sample: CuFunction,
    gemv_rows_batch: CuFunction,
    gemv_multi4_batch: CuFunction,
    gemv_inject_batch: CuFunction,
    gu_act_shared_batch: CuFunction,
    gu_act_entries: CuFunction,
    down_accum_batch: CuFunction,
    hc_up_combine_batch: CuFunction,
    argmax_rows: CuFunction,
    argmax_mapped: CuFunction,
    copy_u16: CuFunction,
    attn_qk_prep_dyn: CuFunction,
    attn_decode_dyn: CuFunction,
    emb_lookup_nvfp4_dev: CuFunction,
    argmax_reduce_idx: CuFunction,
    batch_route_meta: CuFunction,
    gdn_conv_batch: CuFunction,
    gdn_step_batch: CuFunction,
    gemv_rows_batch_tok: CuFunction,
    attn_qk_prep_batch: CuFunction,
    attn_decode_batch: CuFunction,
    moe_down_shared_batch: CuFunction,
    hc_norm_down_batch: CuFunction,
}

impl Q4Kernels {
    fn load(ctx: &CudaContext, module: CuModule) -> Result<Self, String> {
        Ok(Self {
            norm_zero_group: ctx.get_fn(module, "norm_zero_group_bf16")?,
            ple_gate: ctx.get_fn(module, "ple_gate_kernel")?,
            ple_conv_step: ctx.get_fn(module, "ple_conv_step")?,
            add_bf16: ctx.get_fn(module, "add_bf16")?,
            gdn_conv_step: ctx.get_fn(module, "gdn_conv_step")?,
            gdn_step: ctx.get_fn(module, "gdn_step")?,
            attn_qk_prep: ctx.get_fn(module, "attn_qk_prep")?,
            attn_decode: ctx.get_fn(module, "attn_decode")?,
            attn_decode_sel: ctx.get_fn(module, "attn_decode_sel")?,
            indexer_q_prep: ctx.get_fn(module, "indexer_q_prep")?,
            indexer_group_compress: ctx.get_fn(module, "indexer_group_compress")?,
            indexer_scores: ctx.get_fn(module, "indexer_scores")?,
            max_abs_bf16: ctx.get_fn(module, "max_abs_bf16_k")?,
            max_abs_mxfp8: ctx.get_fn(module, "max_abs_mxfp8_k")?,
            quant_bf16: ctx.get_fn(module, "quantize_bf16_to_nvfp4")?,
            quant_mxfp8: ctx.get_fn(module, "quantize_mxfp8_to_nvfp4")?,
            nvfp4_gemv_rows: ctx.get_fn(module, "nvfp4_gemv_rows")?,
            emb_lookup_nvfp4: ctx.get_fn(module, "emb_lookup_nvfp4_repeat")?,
            hc_up_combine: ctx.get_fn(module, "hc_up_combine")?,
            hc_inject_w: ctx.get_fn(module, "hc_inject_w")?,
            gu_act_shared: ctx.get_fn(module, "nvfp4_gate_up_act_shared")?,
            gu_act_slots: ctx.get_fn(module, "nvfp4_gate_up_act_slots")?,
            moe_down_accum: ctx.get_fn(module, "moe_down_accum")?,
            gemv_multi4: ctx.get_fn(module, "nvfp4_gemv_multi4")?,
            gemv_inject: ctx.get_fn(module, "nvfp4_gemv_inject_rows")?,
            router_topk: ctx.get_fn(module, "router_topk_meta")?,
            argmax_partial: ctx.get_fn(module, "argmax_bf16_partial")?,
            topk_sample: ctx.get_fn(module, "topk_bf16_sample")?,
            gemv_rows_batch: ctx.get_fn(module, "nvfp4_gemv_rows_batch")?,
            gemv_multi4_batch: ctx.get_fn(module, "nvfp4_gemv_multi4_batch")?,
            gemv_inject_batch: ctx.get_fn(module, "nvfp4_gemv_inject_batch")?,
            gu_act_shared_batch: ctx.get_fn(module, "nvfp4_gate_up_act_shared_batch")?,
            gu_act_entries: ctx.get_fn(module, "nvfp4_gate_up_act_entries")?,
            down_accum_batch: ctx.get_fn(module, "moe_down_accum_batch")?,
            hc_up_combine_batch: ctx.get_fn(module, "hc_up_combine_batch")?,
            argmax_rows: ctx.get_fn(module, "argmax_bf16_rows")?,
            argmax_mapped: ctx.get_fn(module, "argmax_bf16_mapped")?,
            copy_u16: ctx.get_fn(module, "copy_u16")?,
            attn_qk_prep_dyn: ctx.get_fn(module, "attn_qk_prep_dyn")?,
            attn_decode_dyn: ctx.get_fn(module, "attn_decode_dyn")?,
            emb_lookup_nvfp4_dev: ctx.get_fn(module, "emb_lookup_nvfp4_dev")?,
            argmax_reduce_idx: ctx.get_fn(module, "argmax_reduce_idx")?,
            batch_route_meta: ctx.get_fn(module, "batch_route_topk_meta")?,
            gdn_conv_batch: ctx.get_fn(module, "gdn_conv_step_batch")?,
            gdn_step_batch: ctx.get_fn(module, "gdn_step_batch")?,
            gemv_rows_batch_tok: ctx.get_fn(module, "nvfp4_gemv_rows_batch_tok")?,
            attn_qk_prep_batch: ctx.get_fn(module, "attn_qk_prep_dyn_batch")?,
            attn_decode_batch: ctx.get_fn(module, "attn_decode_dyn_batch")?,
            moe_down_shared_batch: ctx.get_fn(module, "moe_down_accum_shared_batch")?,
            hc_norm_down_batch: ctx.get_fn(module, "hc_norm_down_batch")?,
        })
    }
}

#[derive(Clone, Copy)]
struct HcWeights {
    norm: CuDevicePtr,
    down: Q4Matrix,
    up: Q4Matrix,
    inject: Q4Matrix,
}

#[derive(Clone, Copy)]
struct SharedWeights {
    gate: Q4Matrix,
    up: Q4Matrix,
    down: Q4Matrix,
    gate_scalar: Q4Matrix,
}

struct LinearAttnWeights {
    qkv: Q4Matrix,
    z: Q4Matrix,
    b: Q4Matrix,
    a: Q4Matrix,
    out_proj: Q4Matrix,
    conv_w: CuDevicePtr,
    a_log: CuDevicePtr,
    dt_bias: CuDevicePtr,
    norm_w: CuDevicePtr,
}

struct FullAttnWeights {
    q: Q4Matrix,
    k: Q4Matrix,
    v: Q4Matrix,
    o: Q4Matrix,
    q_norm: CuDevicePtr,
    k_norm: CuDevicePtr,
    idx_qk: Q4Matrix,
    idx_q_norm: CuDevicePtr,
    idx_k_norm: CuDevicePtr,
}

#[derive(Clone, Copy)]
struct ShardSpec {
    w_file: u16,
    w_off: u64,
    s_file: u16,
    s_off: u64,
}

struct PleWeights {
    key_proj: Q4Matrix,
    value_proj: Q4Matrix,
    conv_w: CuDevicePtr,
    norm_key: CuDevicePtr,
    norm_query: CuDevicePtr,
    norm_conv: CuDevicePtr,
    layer_multipliers: [i64; 3],
    head_vocab_sizes: [i64; 16],
    head_offsets: [i64; 16],
    gscale: f32,
    shards: Vec<ShardSpec>,
    shard_rows: usize,
}

#[derive(Clone, Copy)]
struct ProjSpec {
    w_file: u16,
    w_off: u64,
    w_len: usize,
    s_file: u16,
    s_off: u64,
    s_len: usize,
    ws2_file: u16,
    ws2_off: u64,
    n: usize,
    k: usize,
}

#[derive(Clone, Copy)]
struct ExpertSpec {
    gate: ProjSpec,
    up: ProjSpec,
    down: ProjSpec,
}

struct LayerWeights {
    kind: LayerKind,
    attn_hc: HcWeights,
    mlp_hc: HcWeights,
    shared: SharedWeights,
    router_w: Q4Matrix,
    linear: Option<LinearAttnWeights>,
    full: Option<FullAttnWeights>,
    ple: Option<PleWeights>,
    experts: Vec<ExpertSpec>,
    expert_gscales: Vec<[f32; 3]>,
}

struct LinearCache {
    conv_state: CuDevicePtr,
    delta_state: CuDevicePtr,
}

struct FullCache {
    k: CuDevicePtr,
    v: CuDevicePtr,
    comp_k: CuDevicePtr,
    pending_k: CuDevicePtr,
}

struct Scratch {
    hidden_a: CuDevicePtr,
    hidden_b: CuDevicePtr,
    mixed: CuDevicePtr,
    final_h: CuDevicePtr,
    logits: CuDevicePtr,
    hyper_norm: CuDevicePtr,
    hc_down: CuDevicePtr,
    inj_w: CuDevicePtr,
    ple_embed: CuDevicePtr,
    ple_key: CuDevicePtr,
    ple_value: CuDevicePtr,
    ple_key_norm: CuDevicePtr,
    ple_query_norm: CuDevicePtr,
    ple_gated: CuDevicePtr,
    ple_convnorm: CuDevicePtr,
    ple_out: CuDevicePtr,
    q_raw: CuDevicePtr,
    k_raw: CuDevicePtr,
    v_raw: CuDevicePtr,
    q_rope: CuDevicePtr,
    gate: CuDevicePtr,
    k_rope: CuDevicePtr,
    attn16: CuDevicePtr,
    idx_qk: CuDevicePtr,
    idx_q: CuDevicePtr,
    idx_kraw: CuDevicePtr,
    idx_scores: CuDevicePtr,
    sel_idx: CuDevicePtr,
    lin_qkv_raw: CuDevicePtr,
    lin_z: CuDevicePtr,
    lin_b: CuDevicePtr,
    lin_a: CuDevicePtr,
    lin_qkv: CuDevicePtr,
    lin_norm: CuDevicePtr,
    router_logits: CuDevicePtr,
    shared_act: CuDevicePtr,
    shared_down: CuDevicePtr,
    shared_gate_logit: CuDevicePtr,
    moe_meta: CuDevicePtr,
    exp_act: CuDevicePtr,
}

struct ExpertCacheBuffers {
    gate_w: CuDevicePtr,
    gate_s: CuDevicePtr,
    up_w: CuDevicePtr,
    up_s: CuDevicePtr,
    down_w: CuDevicePtr,
    down_s: CuDevicePtr,
}

const EXPERT_BYTES: usize = 1_769_472;
const LRU_NONE: usize = usize::MAX;

#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[cfg(windows)]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
}

fn available_system_ram_bytes() -> u64 {
    #[cfg(windows)]
    unsafe {
        let mut st: MemoryStatusEx = std::mem::zeroed();
        st.dw_length = std::mem::size_of::<MemoryStatusEx>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            return st.ull_avail_phys;
        }
    }
    0
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Qwen4Stats {
    pub vram_slots: usize,
    pub ram_slots_used: usize,
    pub ram_slots_cap: usize,
    pub vram_hits: u64,
    pub vram_misses: u64,
    pub ram_hits: u64,
    pub disk_reads: u64,
    pub ram_copy_ms: f64,
    pub io_ms: f64,
    pub htod_ms: f64,
    pub miss_events: u64,
}

struct RamExpertCache {
    entries: Vec<Option<Box<[u8]>>>,
    used: usize,
    cap: usize,
    hits: u64,
    disk_reads: u64,
    copy_ns: u64,
    io_ns: u64,
    htod_ns: u64,
    miss_events: u64,
}

impl RamExpertCache {
    fn new(n_layers: usize, n_experts: usize) -> Self {
        let total_possible = n_layers * n_experts;
        let cap = match std::env::var("QWEN4_RAM_CACHE_GB") {
            Ok(v) => {
                let gb = v.trim().parse::<f64>().unwrap_or(0.0).max(0.0);
                let bytes = (gb * 1024.0 * 1024.0 * 1024.0) as usize;
                (bytes / EXPERT_BYTES).min(total_possible)
            }
            Err(_) => {
                let avail = available_system_ram_bytes();
                let reserve = 5u64 * 1024 * 1024 * 1024;
                let usable = avail.saturating_sub(reserve) as usize;
                (usable / EXPERT_BYTES).min(total_possible)
            }
        };
        Self {
            entries: (0..total_possible).map(|_| None).collect(),
            used: 0,
            cap,
            hits: 0,
            disk_reads: 0,
            copy_ns: 0,
            io_ns: 0,
            htod_ns: 0,
            miss_events: 0,
        }
    }

    #[inline]
    fn get(&self, layer: usize, expert: usize) -> Option<&[u8]> {
        self.entries
            .get(layer * 256 + expert)
            .and_then(|x| x.as_deref())
    }

    fn insert(&mut self, layer: usize, expert: usize, src: &[u8]) {
        if self.cap == 0 || src.len() != EXPERT_BYTES {
            return;
        }
        let idx = layer * 256 + expert;
        if idx >= self.entries.len() || self.entries[idx].is_some() {
            return;
        }
        if self.used >= self.cap {
            return;
        }
        let mut buf = vec![0u8; EXPERT_BYTES].into_boxed_slice();
        buf.copy_from_slice(src);
        self.entries[idx] = Some(buf);
        self.used += 1;
    }
}

struct ExpertCacheState {
    n_slots: usize,
    next_free: usize,
    slots: Vec<Option<(u8, u16)>>,
    map: HashMap<(u8, u16), usize>,
    prev: Vec<usize>,
    next: Vec<usize>,
    head: usize,
    tail: usize,
    hits: u64,
    misses: u64,
}

impl ExpertCacheState {
    fn new(n_slots: usize) -> Self {
        Self {
            n_slots,
            next_free: 0,
            slots: vec![None; n_slots],
            map: HashMap::with_capacity(n_slots),
            prev: vec![LRU_NONE; n_slots],
            next: vec![LRU_NONE; n_slots],
            head: LRU_NONE,
            tail: LRU_NONE,
            hits: 0,
            misses: 0,
        }
    }

    #[inline]
    fn unlink(&mut self, slot: usize) {
        let p = self.prev[slot];
        let n = self.next[slot];
        if p != LRU_NONE {
            self.next[p] = n;
        } else if self.head == slot {
            self.head = n;
        }
        if n != LRU_NONE {
            self.prev[n] = p;
        } else if self.tail == slot {
            self.tail = p;
        }
        self.prev[slot] = LRU_NONE;
        self.next[slot] = LRU_NONE;
    }

    #[inline]
    fn push_tail(&mut self, slot: usize) {
        self.prev[slot] = self.tail;
        self.next[slot] = LRU_NONE;
        if self.tail != LRU_NONE {
            self.next[self.tail] = slot;
        } else {
            self.head = slot;
        }
        self.tail = slot;
    }

    #[inline]
    fn move_to_tail(&mut self, slot: usize) {
        if self.tail == slot {
            return;
        }
        self.unlink(slot);
        self.push_tail(slot);
    }

    fn acquire(&mut self, layer: u8, expert: u16) -> (usize, bool) {
        let (slot, miss, _) = self.acquire_full(layer, expert);
        (slot, miss)
    }

    fn acquire_full(&mut self, layer: u8, expert: u16) -> (usize, bool, Option<(u8, u16)>) {
        let key = (layer, expert);
        if let Some(&slot) = self.map.get(&key) {
            self.hits += 1;
            self.move_to_tail(slot);
            return (slot, false, None);
        }
        self.misses += 1;
        let mut evicted = None;
        let slot = if self.next_free < self.n_slots {
            let s = self.next_free;
            self.next_free += 1;
            self.push_tail(s);
            s
        } else {
            let victim = self.head;
            if let Some(old) = self.slots[victim].take() {
                self.map.remove(&old);
                evicted = Some(old);
            }
            self.move_to_tail(victim);
            victim
        };
        self.slots[slot] = Some(key);
        self.map.insert(key, slot);
        (slot, true, evicted)
    }

    fn touch(&mut self, layer: u8, expert: u16) {
        if let Some(&slot) = self.map.get(&(layer, expert)) {
            self.hits += 1;
            self.move_to_tail(slot);
        }
    }

    fn refresh(&mut self, layer: u8, expert: u16) {
        if let Some(&slot) = self.map.get(&(layer, expert)) {
            self.move_to_tail(slot);
        }
    }
}

pub struct Qwen4Engine {
    pub cfg: Qwen4Config,
    pub max_ctx: usize,
    ctx: CudaContext,
    module: CuModule,
    k: Q4Kernels,
    store: Store,
    allocs: Vec<CuDevicePtr>,
    _gpu_lock: GpuLease,
    embed: Q4Matrix,
    lm_head: Q4Matrix,
    layers: Vec<LayerWeights>,
    mixer: HcWeights,
    d_cos_sin: CuDevicePtr,
    sc: Scratch,
    linear_cache: Vec<Option<LinearCache>>,
    full_cache: Vec<Option<FullCache>>,
    ple_states: Vec<Option<CuDevicePtr>>,
    cache_buf: ExpertCacheBuffers,
    cache_state: RefCell<ExpertCacheState>,
    ram_cache: RefCell<RamExpertCache>,
    hc_attn_graphs: Vec<Option<CuGraphExec>>,
    hc_mlp_graphs: Vec<Option<CuGraphExec>>,
    linear_graphs: Vec<Option<CuGraphExec>>,
    linear_layer_graphs: Vec<Option<CuGraphExec>>,
    mixer_graph: Option<CuGraphExec>,
    moe_graphs: Vec<Option<CuGraphExec>>,
    slot_map_dev: CuDevicePtr,
    router_gscales_dev: CuDevicePtr,
    h_slot_map: *mut u8,
    moe_status_host: *mut u8,
    moe_status_dev: CuDevicePtr,
    argmax_buf: CuDevicePtr,
    h_argmax: *mut u8,
    h_logits: *mut u8,
    h_meta: *mut u8,
    h_ple_embed: *mut u8,
    h_exp_stage: *mut u8,
    router_event: CuEvent,
    io_pool: IoPool,
    mtp: Option<spec::MtpRuntime>,
    batch: batch::BatchRuntime,
    route_host: *mut u8,
    route_dev: CuDevicePtr,
    sample_host: *mut u8,
    sample_dev: CuDevicePtr,
    aux_hist: CuDevicePtr,
    pos: Cell<usize>,
    ple_prev: RefCell<[i32; 2]>,
    rng_state: Cell<u64>,
}

unsafe impl Send for Qwen4Engine {}

struct Loader<'a> {
    ctx: &'a CudaContext,
    store: &'a Store,
    k: &'a Q4Kernels,
    allocs: &'a mut Vec<CuDevicePtr>,
}

impl<'a> Loader<'a> {
    fn alloc(&mut self, bytes: usize) -> Result<CuDevicePtr, String> {
        let p = self.ctx.alloc(bytes)?;
        self.allocs.push(p);
        Ok(p)
    }

    fn upload_raw(&mut self, name: &str, dtype: Dtype) -> Result<CuDevicePtr, String> {
        let meta = self.store.meta(name)?.clone();
        if meta.dtype != dtype {
            return Err(format!("tensor {name}: expected {dtype:?}, got {:?}", meta.dtype));
        }
        let bytes = self.store.slice(name)?;
        let ptr = self.alloc(bytes.len())?;
        self.ctx.htod_sync(ptr, bytes)?;
        Ok(ptr)
    }

    fn upload_bf16(&mut self, name: &str) -> Result<CuDevicePtr, String> {
        self.upload_raw(name, Dtype::BF16)
    }

    fn upload_f32(&mut self, name: &str) -> Result<CuDevicePtr, String> {
        self.upload_raw(name, Dtype::F32)
    }

    fn quantize_bf16(&mut self, name: &str) -> Result<Q4Matrix, String> {
        let meta = self.store.meta(name)?.clone();
        if meta.dtype != Dtype::BF16 || meta.shape.len() != 2 {
            return Err(format!("tensor {name}: expected 2D BF16 for q4, got {:?} {:?}", meta.dtype, meta.shape));
        }
        let n = meta.shape[0];
        let k = meta.shape[1];
        if k % 16 != 0 {
            return Err(format!("tensor {name}: K={k} not divisible by 16"));
        }
        let bytes = self.store.slice(name)?;
        let src = self.ctx.alloc(bytes.len())?;
        self.ctx.htod_sync(src, bytes)?;
        let amax = self.ctx.alloc(4)?;
        self.ctx.zero_async(amax, 4)?;
        let mut total = (n * k) as i64;
        let mut args = [
            (&src as *const u64) as *mut c_void,
            (&amax as *const u64) as *mut c_void,
            (&mut total as *mut i64) as *mut c_void,
        ];
        self.ctx.launch(self.k.max_abs_bf16, (4096, 1, 1), (256, 1, 1), 0, &mut args)?;
        let mut ab = [0u8; 4];
        self.ctx.dtoh_sync(&mut ab, amax)?;
        let amax_f = f32::from_bits(u32::from_le_bytes(ab));
        let gscale = if amax_f > 0.0 { amax_f / (6.0 * 448.0) } else { 1.0 };
        let qw = self.alloc(n * k / 2)?;
        let qs = self.alloc(n * k / 16)?;
        let ngroups = (n as u64) * ((k / 16) as u64);
        let blocks = ((ngroups + 127) / 128).clamp(1, 65535) as u32;
        let mut n_rows = n as i64;
        let mut k_i = k as i32;
        let mut gs = gscale;
        let mut qargs = [
            (&src as *const u64) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void,
            (&qw as *const u64) as *mut c_void,
            (&qs as *const u64) as *mut c_void,
            (&mut n_rows as *mut i64) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
        ];
        self.ctx.launch(self.k.quant_bf16, (blocks, 1, 1), (128, 1, 1), 0, &mut qargs)?;
        self.ctx.sync()?;
        self.ctx.free(src);
        self.ctx.free(amax);
        Ok(Q4Matrix { qw, sc: qs, gscale, n, k })
    }

    fn quantize_mxfp8(&mut self, name: &str) -> Result<Q4Matrix, String> {
        let w_meta = self.store.meta(name)?.clone();
        if w_meta.dtype != Dtype::F8E4M3 || w_meta.shape.len() != 2 {
            return Err(format!("tensor {name}: expected 2D F8_E4M3 for q4, got {:?} {:?}", w_meta.dtype, w_meta.shape));
        }
        let n = w_meta.shape[0];
        let k = w_meta.shape[1];
        if k % 32 != 0 {
            return Err(format!("tensor {name}: K={k} not divisible by 32"));
        }
        let s_name = format!("{name}_scale");
        let s_meta = self.store.meta(&s_name)?.clone();
        if s_meta.shape != vec![n, k / 32] {
            return Err(format!("tensor {s_name}: unexpected scale shape {:?}", s_meta.shape));
        }
        let w_bytes = self.store.slice(name)?;
        let s_bytes = self.store.slice(&s_name)?;
        let tw = self.ctx.alloc(w_bytes.len())?;
        let ts = self.ctx.alloc(s_bytes.len())?;
        self.ctx.htod_sync(tw, w_bytes)?;
        self.ctx.htod_sync(ts, s_bytes)?;
        let amax = self.ctx.alloc(4)?;
        self.ctx.zero_async(amax, 4)?;
        let mut n_rows = n as i64;
        let mut k_i = k as i32;
        let mut margs = [
            (&tw as *const u64) as *mut c_void,
            (&ts as *const u64) as *mut c_void,
            (&amax as *const u64) as *mut c_void,
            (&mut n_rows as *mut i64) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
        ];
        self.ctx.launch(self.k.max_abs_mxfp8, (4096, 1, 1), (256, 1, 1), 0, &mut margs)?;
        let mut ab = [0u8; 4];
        self.ctx.dtoh_sync(&mut ab, amax)?;
        let amax_f = f32::from_bits(u32::from_le_bytes(ab));
        let gscale = if amax_f > 0.0 { amax_f / (6.0 * 448.0) } else { 1.0 };
        let qw = self.alloc(n * k / 2)?;
        let qs = self.alloc(n * k / 16)?;
        let ngroups = (n as u64) * ((k / 16) as u64);
        let blocks = ((ngroups + 127) / 128).clamp(1, 65535) as u32;
        let mut gs = gscale;
        let mut qargs = [
            (&tw as *const u64) as *mut c_void,
            (&ts as *const u64) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void,
            (&qw as *const u64) as *mut c_void,
            (&qs as *const u64) as *mut c_void,
            (&mut n_rows as *mut i64) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
        ];
        self.ctx.launch(self.k.quant_mxfp8, (blocks, 1, 1), (128, 1, 1), 0, &mut qargs)?;
        self.ctx.sync()?;
        self.ctx.free(tw);
        self.ctx.free(ts);
        self.ctx.free(amax);
        Ok(Q4Matrix { qw, sc: qs, gscale, n, k })
    }
}

fn alloc_buf(ctx: &CudaContext, allocs: &mut Vec<CuDevicePtr>, bytes: usize) -> Result<CuDevicePtr, String> {
    let p = ctx.alloc(bytes)?;
    allocs.push(p);
    Ok(p)
}

fn find_proj_spec(store: &Store, w_name: &str) -> Result<ProjSpec, String> {
    let wm = store.meta(w_name)?.clone();
    let s_name = format!("{w_name}_scale");
    let ws2_name = format!("{w_name}_scale_2");
    let sm = store.meta(&s_name)?.clone();
    let gm = store.meta(&ws2_name)?.clone();
    if wm.dtype != Dtype::U8 || wm.shape.len() != 2 {
        return Err(format!("bad expert weight {w_name}"));
    }
    let n = wm.shape[0];
    let k = wm.shape[1] * 2;
    if sm.shape != vec![n, k / 16] || gm.dtype != Dtype::F32 {
        return Err(format!("bad expert scales for {w_name}"));
    }
    Ok(ProjSpec {
        w_file: wm.file_idx as u16,
        w_off: wm.abs_start,
        w_len: wm.nbytes,
        s_file: sm.file_idx as u16,
        s_off: sm.abs_start,
        s_len: sm.nbytes,
        ws2_file: gm.file_idx as u16,
        ws2_off: gm.abs_start,
        n,
        k,
    })
}

fn bf16_bits_to_f32(b: u16) -> f32 {
    f32::from_bits((b as u32) << 16)
}

fn f32_to_bf16_bits(f: f32) -> u16 {
    if f.is_nan() {
        return ((f.to_bits() >> 16) as u16) | 0x0040;
    }
    let bits = f.to_bits();
    let round = 0x7fff + ((bits >> 16) & 1);
    ((bits + round) >> 16) as u16
}

fn e2m1_lut() -> [f32; 16] {
    let mut t = [0f32; 16];
    for (i, v) in t.iter_mut().enumerate() {
        let mag = match i & 7 {
            0 => 0.0,
            1 => 0.5,
            2 => 1.0,
            3 => 1.5,
            4 => 2.0,
            5 => 3.0,
            6 => 4.0,
            _ => 6.0,
        };
        *v = if i & 8 != 0 { -mag } else { mag };
    }
    t
}

fn e4m3_lut() -> [f32; 256] {
    let mut t = [0f32; 256];
    for (b, v) in t.iter_mut().enumerate() {
        let s = (b >> 7) & 1;
        let e = (b >> 3) & 15;
        let m = b & 7;
        let mag = if e == 0 {
            m as f32 / 512.0
        } else {
            (1.0 + m as f32 / 8.0) * 2f32.powi(e as i32 - 7)
        };
        *v = if s != 0 { -mag } else { mag };
    }
    t
}

fn ngram_head_ids(
    eos: i32,
    ngram_size: usize,
    heads_per_ngram: usize,
    prev: [i32; 2],
    cur: i32,
    mult: &[i64; 3],
    vocab_sizes: &[i64; 16],
    offsets: &[i64; 16],
) -> [usize; 16] {
    let hist = [prev[0], prev[1], cur];
    let mut shifted = [0i64; 3];
    shifted[0] = cur as i64;
    let mut prev_eos: i32 = -1;
    for (i, &t) in hist[..2].iter().enumerate() {
        if t == eos {
            prev_eos = i as i32;
        }
    }
    let seg_start = prev_eos + 1;
    for shift in 1..ngram_size {
        let pos = 2i32;
        let pos_in_seg = pos - seg_start;
        let src = pos - shift as i32;
        let valid = pos_in_seg >= shift as i32 && src >= 0;
        shifted[shift] = if valid { hist[src as usize] as i64 } else { eos as i64 };
    }
    let mut out = [0usize; 16];
    for ngram in 2..=ngram_size {
        let start = (ngram - 2) * heads_per_ngram;
        let mut mixed = shifted[0].wrapping_mul(mult[0]);
        for pos in 1..ngram {
            mixed ^= shifted[pos].wrapping_mul(mult[pos]);
        }
        for h in 0..heads_per_ngram {
            let hi = start + h;
            let rem = mixed.rem_euclid(vocab_sizes[hi]);
            out[hi] = (offsets[hi] + rem) as usize;
        }
    }
    out
}

impl Qwen4Engine {
    pub fn load<P: AsRef<Path>>(dir: P, max_ctx: usize) -> Result<Self, String> {
        Self::load_internal(dir.as_ref(), max_ctx, false)
    }

    pub fn load_spec<P: AsRef<Path>>(dir: P, max_ctx: usize, spec_enabled: bool) -> Result<Self, String> {
        Self::load_internal(dir.as_ref(), max_ctx, spec_enabled)
    }

    fn load_internal(dir: &Path, max_ctx: usize, spec_enabled: bool) -> Result<Self, String> {
        let cfg = Qwen4Config::load(dir)?;
        if max_ctx == 0 {
            return Err("max_ctx must be > 0".into());
        }
        if max_ctx > 65536 {
            return Err(format!("max_ctx {max_ctx} too large (limit 65536)"));
        }
        let gpu_lock = GpuLease::acquire(0, "qwen4-engine")?;
        let ctx = CudaContext::new(0)?;
        let arch = ctx.arch_string()?;
        let module = ctx.compile_module_precise(QWEN4_KERNELS_CU, "qwen4_kernels.cu", &arch)?;
        let k = Q4Kernels::load(&ctx, module)?;
        ctx.set_max_dynamic_smem(k.attn_decode, (max_ctx * 4) as i32)?;
        ctx.set_max_dynamic_smem(k.attn_decode_dyn, (max_ctx * 4) as i32)?;
        ctx.set_max_dynamic_smem(k.attn_decode_batch, (max_ctx * 4) as i32)?;
        ctx.set_max_dynamic_smem(k.attn_decode_sel, ((cfg.indexer_budget + cfg.indexer_compress_ratio) * 4) as i32)?;
        let store = Store::open_dir(dir)?;
        let mut allocs: Vec<CuDevicePtr> = Vec::new();
        let hc_hidden = cfg.hc_hidden();
        let hidden = cfg.hidden_size;
        let vocab = cfg.vocab_size;

        let mut loader = Loader { ctx: &ctx, store: &store, k: &k, allocs: &mut allocs };

        let embed = loader.quantize_bf16("model.language_model.embed_tokens.weight")?;
        let lm_head = loader.quantize_mxfp8("lm_head.weight")?;

        let mixer = HcWeights {
            norm: loader.upload_f32("model.language_model.hyper_connection_mixer.hc_norm.weight")?,
            down: loader.quantize_bf16("model.language_model.hyper_connection_mixer.input_mix_weight_down.weight")?,
            up: loader.quantize_bf16("model.language_model.hyper_connection_mixer.input_mix_weight_up.weight")?,
            inject: Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 },
        };

        let mut layers: Vec<LayerWeights> = Vec::with_capacity(cfg.num_hidden_layers);
        for i in 0..cfg.num_hidden_layers {
            let pfx = format!("model.language_model.layers.{i}");
            let attn_hc = HcWeights {
                norm: loader.upload_f32(&format!("{pfx}.attn_hyper_connection.hc_norm.weight"))?,
                down: loader.quantize_bf16(&format!("{pfx}.attn_hyper_connection.input_mix_weight_down.weight"))?,
                up: loader.quantize_bf16(&format!("{pfx}.attn_hyper_connection.input_mix_weight_up.weight"))?,
                inject: loader.quantize_bf16(&format!("{pfx}.attn_hyper_connection.block_inject_weight.weight"))?,
            };
            let mlp_hc = HcWeights {
                norm: loader.upload_f32(&format!("{pfx}.mlp_hyper_connection.hc_norm.weight"))?,
                down: loader.quantize_bf16(&format!("{pfx}.mlp_hyper_connection.input_mix_weight_down.weight"))?,
                up: loader.quantize_bf16(&format!("{pfx}.mlp_hyper_connection.input_mix_weight_up.weight"))?,
                inject: loader.quantize_bf16(&format!("{pfx}.mlp_hyper_connection.block_inject_weight.weight"))?,
            };
            let shared = SharedWeights {
                gate: loader.quantize_mxfp8(&format!("{pfx}.mlp.shared_expert.gate_proj.weight"))?,
                up: loader.quantize_mxfp8(&format!("{pfx}.mlp.shared_expert.up_proj.weight"))?,
                down: loader.quantize_mxfp8(&format!("{pfx}.mlp.shared_expert.down_proj.weight"))?,
                gate_scalar: loader.quantize_bf16(&format!("{pfx}.mlp.shared_expert_gate.weight"))?,
            };
            let router_w = loader.quantize_bf16(&format!("{pfx}.mlp.gate.weight"))?;

            let kind = cfg.layer_kinds[i];
            let linear = if kind == LayerKind::LinearAttention {
                Some(LinearAttnWeights {
                    qkv: loader.quantize_mxfp8(&format!("{pfx}.linear_attn.in_proj_qkv.weight"))?,
                    z: loader.quantize_mxfp8(&format!("{pfx}.linear_attn.in_proj_z.weight"))?,
                    b: loader.quantize_mxfp8(&format!("{pfx}.linear_attn.in_proj_b.weight"))?,
                    a: loader.quantize_mxfp8(&format!("{pfx}.linear_attn.in_proj_a.weight"))?,
                    out_proj: loader.quantize_mxfp8(&format!("{pfx}.linear_attn.out_proj.weight"))?,
                    conv_w: loader.upload_bf16(&format!("{pfx}.linear_attn.conv1d.weight"))?,
                    a_log: loader.upload_bf16(&format!("{pfx}.linear_attn.A_log"))?,
                    dt_bias: loader.upload_bf16(&format!("{pfx}.linear_attn.dt_bias"))?,
                    norm_w: loader.upload_bf16(&format!("{pfx}.linear_attn.norm.weight"))?,
                })
            } else {
                None
            };
            let full = if kind == LayerKind::FullAttention {
                Some(FullAttnWeights {
                    q: loader.quantize_mxfp8(&format!("{pfx}.self_attn.q_proj.weight"))?,
                    k: loader.quantize_mxfp8(&format!("{pfx}.self_attn.k_proj.weight"))?,
                    v: loader.quantize_mxfp8(&format!("{pfx}.self_attn.v_proj.weight"))?,
                    o: loader.quantize_mxfp8(&format!("{pfx}.self_attn.o_proj.weight"))?,
                    q_norm: loader.upload_bf16(&format!("{pfx}.self_attn.q_norm.weight"))?,
                    k_norm: loader.upload_bf16(&format!("{pfx}.self_attn.k_norm.weight"))?,
                    idx_qk: loader.quantize_mxfp8(&format!("{pfx}.self_attn.indexer.index_qk_proj.weight"))?,
                    idx_q_norm: loader.upload_bf16(&format!("{pfx}.self_attn.indexer.q_layernorm.weight"))?,
                    idx_k_norm: loader.upload_bf16(&format!("{pfx}.self_attn.indexer.k_layernorm.weight"))?,
                })
            } else {
                None
            };
            let ple = if cfg.ple_layer_index(i).is_some() {
                let emb_prefix = format!("{pfx}.ple.ple_embedding");
                let lm = store.read_i64_vec(&format!("{emb_prefix}.layer_multipliers"))?;
                let hs = store.read_i64_vec(&format!("{emb_prefix}.ngram_heads_vocab_sizes"))?;
                let ho = store.read_i64_vec(&format!("{emb_prefix}.ngram_heads_offsets"))?;
                if lm.len() != 3 || hs.len() != 16 || ho.len() != 16 {
                    return Err(format!("unexpected PLE metadata lengths: {}/{}/{}", lm.len(), hs.len(), ho.len()));
                }
                let mut shards = Vec::with_capacity(cfg.split_ngram_parts);
                let mut shard_rows = 0usize;
                for s in 0..cfg.split_ngram_parts {
                    let wn = format!("{emb_prefix}.ngram_embedding.shard_{s}.weight");
                    let sn = format!("{emb_prefix}.ngram_embedding.shard_{s}.weight_scale");
                    let wm = store.meta(&wn)?.clone();
                    let sm = store.meta(&sn)?.clone();
                    if wm.shape.len() != 2 || wm.shape[1] != 64 {
                        return Err(format!("unexpected PLE shard shape {:?}", wm.shape));
                    }
                    if sm.shape[0] != wm.shape[0] || sm.shape[1] != 8 {
                        return Err(format!("unexpected PLE shard scale shape {:?}", sm.shape));
                    }
                    if shard_rows == 0 {
                        shard_rows = wm.shape[0];
                    } else if shard_rows != wm.shape[0] {
                        return Err("inconsistent PLE shard rows".into());
                    }
                    shards.push(ShardSpec {
                        w_file: wm.file_idx as u16,
                        w_off: wm.abs_start,
                        s_file: sm.file_idx as u16,
                        s_off: sm.abs_start,
                    });
                }
                let gscale = store.read_f32_scalar(&format!("{emb_prefix}.ngram_embedding.weight_scale_2"))?;
                Some(PleWeights {
                    key_proj: loader.quantize_bf16(&format!("{pfx}.ple.key_proj.weight"))?,
                    value_proj: loader.quantize_bf16(&format!("{pfx}.ple.value_proj.weight"))?,
                    conv_w: loader.upload_bf16(&format!("{pfx}.ple.conv1d.weight"))?,
                    norm_key: loader.upload_f32(&format!("{pfx}.ple.norm_key.weight"))?,
                    norm_query: loader.upload_f32(&format!("{pfx}.ple.norm_query.weight"))?,
                    norm_conv: loader.upload_f32(&format!("{pfx}.ple.norm_conv.weight"))?,
                    layer_multipliers: [lm[0], lm[1], lm[2]],
                    head_vocab_sizes: hs.clone().try_into().unwrap(),
                    head_offsets: ho.clone().try_into().unwrap(),
                    gscale,
                    shards,
                    shard_rows,
                })
            } else {
                None
            };

            let mut experts = Vec::with_capacity(cfg.num_experts);
            let mut expert_gscales = Vec::with_capacity(cfg.num_experts);
            for e in 0..cfg.num_experts {
                let ep = format!("{pfx}.mlp.experts.{e}");
                let gate = find_proj_spec(&store, &format!("{ep}.gate_proj.weight"))?;
                let up = find_proj_spec(&store, &format!("{ep}.up_proj.weight"))?;
                let down = find_proj_spec(&store, &format!("{ep}.down_proj.weight"))?;
                if gate.n != 512 || gate.k != 2048 || up.n != 512 || up.k != 2048 || down.n != 2048 || down.k != 512 {
                    return Err(format!("unexpected expert shapes at layer {i} expert {e}"));
                }
                if gate.w_len != 524288 || gate.s_len != 65536 || down.w_len != 524288 || down.s_len != 65536 {
                    return Err(format!("unexpected expert byte sizes at layer {i} expert {e}"));
                }
                let gs_gate = {
                    let b = store.slice_at(gate.ws2_file as usize, gate.ws2_off, 4)?;
                    f32::from_le_bytes([b[0], b[1], b[2], b[3]])
                };
                let gs_up = {
                    let b = store.slice_at(up.ws2_file as usize, up.ws2_off, 4)?;
                    f32::from_le_bytes([b[0], b[1], b[2], b[3]])
                };
                let gs_down = {
                    let b = store.slice_at(down.ws2_file as usize, down.ws2_off, 4)?;
                    f32::from_le_bytes([b[0], b[1], b[2], b[3]])
                };
                expert_gscales.push([gs_gate, gs_up, gs_down]);
                experts.push(ExpertSpec { gate, up, down });
            }

            layers.push(LayerWeights {
                kind,
                attn_hc,
                mlp_hc,
                shared,
                router_w,
                linear,
                full,
                ple,
                experts,
                expert_gscales,
            });
        }

        let mtp = if spec_enabled {
            Some(spec::load_mtp(&mut loader, &cfg, max_ctx)?)
        } else {
            None
        };
        let n_layers = cfg.num_hidden_layers;
        let sc = Scratch {
            hidden_a: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            hidden_b: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            mixed: alloc_buf(&ctx, &mut allocs, hidden * 2)?,
            final_h: alloc_buf(&ctx, &mut allocs, hidden * 2)?,
            logits: alloc_buf(&ctx, &mut allocs, vocab * 2)?,
            hyper_norm: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            hc_down: alloc_buf(&ctx, &mut allocs, cfg.hc_lowrank * 2)?,
            inj_w: alloc_buf(&ctx, &mut allocs, cfg.hc_count * 4)?,
            ple_embed: alloc_buf(&ctx, &mut allocs, cfg.ple_embed_dim * 2)?,
            ple_key: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            ple_value: alloc_buf(&ctx, &mut allocs, hidden * 2)?,
            ple_key_norm: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            ple_query_norm: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            ple_gated: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            ple_convnorm: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            ple_out: alloc_buf(&ctx, &mut allocs, hc_hidden * 2)?,
            q_raw: alloc_buf(&ctx, &mut allocs, cfg.num_attention_heads * cfg.head_dim * 2 * 2)?,
            k_raw: alloc_buf(&ctx, &mut allocs, cfg.num_key_value_heads * cfg.head_dim * 2)?,
            v_raw: alloc_buf(&ctx, &mut allocs, cfg.num_key_value_heads * cfg.head_dim * 2)?,
            q_rope: alloc_buf(&ctx, &mut allocs, cfg.num_attention_heads * cfg.head_dim * 2)?,
            gate: alloc_buf(&ctx, &mut allocs, cfg.num_attention_heads * cfg.head_dim * 2)?,
            k_rope: alloc_buf(&ctx, &mut allocs, cfg.num_key_value_heads * cfg.head_dim * 2)?,
            attn16: alloc_buf(&ctx, &mut allocs, cfg.num_attention_heads * cfg.head_dim * 2)?,
            idx_qk: alloc_buf(&ctx, &mut allocs, (cfg.indexer_n_heads + cfg.indexer_kv_heads) * cfg.indexer_head_dim * 2)?,
            idx_q: alloc_buf(&ctx, &mut allocs, cfg.indexer_n_heads * cfg.indexer_head_dim * 2)?,
            idx_kraw: alloc_buf(&ctx, &mut allocs, cfg.indexer_kv_heads * cfg.indexer_head_dim * 2)?,
            idx_scores: alloc_buf(&ctx, &mut allocs, ((max_ctx + 3) / 4 + 1) * 4)?,
            sel_idx: alloc_buf(&ctx, &mut allocs, (cfg.indexer_budget + cfg.indexer_compress_ratio) * 4)?,
            lin_qkv_raw: alloc_buf(&ctx, &mut allocs, 8192 * 2)?,
            lin_z: alloc_buf(&ctx, &mut allocs, 4096 * 2)?,
            lin_b: alloc_buf(&ctx, &mut allocs, cfg.linear_num_value_heads * 2)?,
            lin_a: alloc_buf(&ctx, &mut allocs, cfg.linear_num_value_heads * 2)?,
            lin_qkv: alloc_buf(&ctx, &mut allocs, 8192 * 2)?,
            lin_norm: alloc_buf(&ctx, &mut allocs, 4096 * 2)?,
            router_logits: alloc_buf(&ctx, &mut allocs, cfg.num_experts * 2)?,
            shared_act: alloc_buf(&ctx, &mut allocs, cfg.shared_expert_intermediate_size * 2)?,
            shared_down: alloc_buf(&ctx, &mut allocs, hidden * 2)?,
            shared_gate_logit: alloc_buf(&ctx, &mut allocs, 2)?,
            moe_meta: alloc_buf(&ctx, &mut allocs, 160)?,
            exp_act: alloc_buf(&ctx, &mut allocs, 8 * 512 * 2)?,
        };

        let rope_dim = cfg.rope_dim();
        let half = rope_dim / 2;
        let cos_sin = alloc_buf(&ctx, &mut allocs, max_ctx * rope_dim * 4)?;
        let mut host_cs = vec![0f32; max_ctx * rope_dim];
        for pos in 0..max_ctx {
            for i in 0..half {
                let inv = 1.0f64 / (cfg.rope_theta as f64).powf((2.0 * i as f64) / rope_dim as f64);
                let ang = pos as f64 * inv;
                host_cs[pos * rope_dim + i] = ang.cos() as f32;
                host_cs[pos * rope_dim + half + i] = ang.sin() as f32;
            }
        }
        let mut cs_bytes = Vec::with_capacity(host_cs.len() * 4);
        for v in &host_cs {
            cs_bytes.extend_from_slice(&v.to_le_bytes());
        }
        ctx.htod_sync(cos_sin, &cs_bytes)?;

        let mut linear_cache = Vec::with_capacity(n_layers);
        let mut full_cache = Vec::with_capacity(n_layers);
        for i in 0..n_layers {
            if layers[i].kind == LayerKind::LinearAttention {
                let conv_state = alloc_buf(&ctx, &mut allocs, 3 * 8192 * 2)?;
                let delta_bytes =
                    cfg.linear_num_value_heads * cfg.linear_key_head_dim * cfg.linear_value_head_dim * 4;
                let delta_state = alloc_buf(&ctx, &mut allocs, delta_bytes)?;
                ctx.zero_async(conv_state, 3 * 8192 * 2)?;
                ctx.zero_async(delta_state, delta_bytes)?;
                linear_cache.push(Some(LinearCache { conv_state, delta_state }));
                full_cache.push(None);
            } else {
                let kv_bytes = cfg.num_key_value_heads * max_ctx * cfg.head_dim * 2;
                let kbuf = alloc_buf(&ctx, &mut allocs, kv_bytes)?;
                let vbuf = alloc_buf(&ctx, &mut allocs, kv_bytes)?;
                let max_groups = (max_ctx + cfg.indexer_compress_ratio - 1) / cfg.indexer_compress_ratio + 1;
                let comp_k = alloc_buf(&ctx, &mut allocs, max_groups * cfg.indexer_head_dim * 2)?;
                let pending_k = alloc_buf(&ctx, &mut allocs, cfg.indexer_compress_ratio * cfg.indexer_head_dim * 2)?;
                linear_cache.push(None);
                full_cache.push(Some(FullCache { k: kbuf, v: vbuf, comp_k, pending_k }));
            }
        }
        let mut ple_states = Vec::with_capacity(n_layers);
        for i in 0..n_layers {
            if layers[i].ple.is_some() {
                let ple_state = alloc_buf(&ctx, &mut allocs, 9 * hc_hidden * 2)?;
                ctx.zero_async(ple_state, 9 * hc_hidden * 2)?;
                ple_states.push(Some(ple_state));
            } else {
                ple_states.push(None);
            }
        }
        let batch = batch::load_batch(&ctx, &mut allocs, &cfg, max_ctx)?;
        let (route_host, route_dev) = ctx.alloc_host_mapped(2048)?;
        let (sample_host, sample_dev) = ctx.alloc_host_mapped(4096)?;
        let aux_hist = alloc_buf(&ctx, &mut allocs, max_ctx * hc_hidden * 2)?;
        ctx.sync()?;

        let (free_bytes, _total_bytes) = ctx.mem_info()?;
        let bytes_per_slot = 3usize * (524288 + 65536);
        let usable = free_bytes.saturating_sub(768 * 1024 * 1024);
        let n_slots = (usable / bytes_per_slot).clamp(8, 10240);
        let cache_buf = ExpertCacheBuffers {
            gate_w: alloc_buf(&ctx, &mut allocs, n_slots * 524288)?,
            gate_s: alloc_buf(&ctx, &mut allocs, n_slots * 65536)?,
            up_w: alloc_buf(&ctx, &mut allocs, n_slots * 524288)?,
            up_s: alloc_buf(&ctx, &mut allocs, n_slots * 65536)?,
            down_w: alloc_buf(&ctx, &mut allocs, n_slots * 524288)?,
            down_s: alloc_buf(&ctx, &mut allocs, n_slots * 65536)?,
        };
        let cache_state = ExpertCacheState::new(n_slots);
        let ram_cache = RamExpertCache::new(cfg.num_hidden_layers, cfg.num_experts);
        let n_layers_u = cfg.num_hidden_layers;
        let slot_map_bytes = vec![0xFFu8; n_layers_u * 256 * 4];
        let slot_map_dev = alloc_buf(&ctx, &mut allocs, slot_map_bytes.len())?;
        ctx.htod_sync(slot_map_dev, &slot_map_bytes)?;
        let h_slot_map = ctx.alloc_pinned(slot_map_bytes.len())?;
        unsafe { std::ptr::copy_nonoverlapping(slot_map_bytes.as_ptr(), h_slot_map, slot_map_bytes.len()); }
        let mut gs_host = vec![0f32; n_layers_u * 256 * 3];
        for (li, l) in layers.iter().enumerate() {
            for e in 0..256 {
                let g = l.expert_gscales[e];
                let o = (li * 256 + e) * 3;
                gs_host[o] = g[0];
                gs_host[o + 1] = g[1];
                gs_host[o + 2] = g[2];
            }
        }
        let router_gscales_dev = alloc_buf(&ctx, &mut allocs, gs_host.len() * 4)?;
        let gs_bytes = unsafe { std::slice::from_raw_parts(gs_host.as_ptr() as *const u8, gs_host.len() * 4) };
        ctx.htod_sync(router_gscales_dev, gs_bytes)?;
        let (moe_status_host, moe_status_dev) = ctx.alloc_host_mapped(256)?;
        let argmax_buf = alloc_buf(&ctx, &mut allocs, 1024)?;
        let h_argmax = ctx.alloc_pinned(1024)?;
        let h_logits = ctx.alloc_pinned(vocab * 2)?;
        let h_meta = ctx.alloc_pinned(160)?;
        let h_ple_embed = ctx.alloc_pinned(64 * cfg.ple_embed_dim * 2)?;
        let h_exp_stage = ctx.alloc_pinned(48 * 1769472)?;
        let router_event = ctx.create_event()?;
        let io_workers = std::env::var("QWEN4_IO_WORKERS")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(8)
            .clamp(1, 8);
        let io_pool = IoPool::new(store.shard_paths(), io_workers)?;
        let eos_primary = cfg.eos_token;

        let mut engine = Self {
            cfg,
            max_ctx,
            ctx,
            module,
            k,
            store,
            allocs,
            _gpu_lock: gpu_lock,
            embed,
            lm_head,
            layers,
            mixer,
            d_cos_sin: cos_sin,
            sc,
            linear_cache,
            full_cache,
            ple_states,
            cache_buf,
            cache_state: RefCell::new(cache_state),
            ram_cache: RefCell::new(ram_cache),
            hc_attn_graphs: (0..n_layers).map(|_| None).collect(),
            hc_mlp_graphs: (0..n_layers).map(|_| None).collect(),
            linear_graphs: (0..n_layers).map(|_| None).collect(),
            linear_layer_graphs: (0..n_layers).map(|_| None).collect(),
            mixer_graph: None,
            moe_graphs: (0..n_layers).map(|_| None).collect(),
            slot_map_dev,
            router_gscales_dev,
            h_slot_map,
            moe_status_host,
            moe_status_dev,
            argmax_buf,
            h_argmax,
            h_logits,
            h_meta,
            h_ple_embed,
            h_exp_stage,
            router_event,
            io_pool,
            mtp,
            batch,
            route_host,
            route_dev,
            sample_host,
            sample_dev,
            aux_hist,
            pos: Cell::new(0),
            ple_prev: RefCell::new([eos_primary, eos_primary]),
            rng_state: Cell::new(0x1234_5678_9abc_def0),
        };
        if spec_enabled {
            engine.preload_mtp_experts()?;
            engine.capture_mtp_graph()?;
        }
        engine.capture_static_graphs()?;
        Ok(engine)
    }

    fn capture_static_graphs(&mut self) -> Result<(), String> {
        self.ctx.sync()?;
        let mut cur = self.sc.hidden_a;
        let mut other = self.sc.hidden_b;
        for i in 0..self.cfg.num_hidden_layers {
            let layer = &self.layers[i];
            if layer.ple.is_some() {
                std::mem::swap(&mut cur, &mut other);
            }
            if let Some(la) = layer.linear.as_ref() {
                let hc_in = cur;
                let hidden_out = other;
                let g_layer = self.ctx.capture_graph(|| {
                    self.hc_mix_forward(&layer.attn_hc, hc_in, self.sc.mixed, true)?;
                    self.linear_attn_forward(i, la, hc_in, hidden_out)?;
                    self.hc_mix_forward(&layer.mlp_hc, hidden_out, self.sc.mixed, true)?;
                    Ok(())
                })?;
                self.linear_layer_graphs[i] = Some(g_layer);
                std::mem::swap(&mut cur, &mut other);
            } else {
                let hc_in = cur;
                let g_attn = {
                    let hc = &layer.attn_hc;
                    let mixed = self.sc.mixed;
                    self.ctx.capture_graph(|| {
                        self.hc_mix_forward(hc, hc_in, mixed, true)?;
                        Ok(())
                    })?
                };
                self.hc_attn_graphs[i] = Some(g_attn);
                std::mem::swap(&mut cur, &mut other);
                let hc_in2 = cur;
                let g_mlp = {
                    let hc = &layer.mlp_hc;
                    let mixed = self.sc.mixed;
                    self.ctx.capture_graph(|| {
                        self.hc_mix_forward(hc, hc_in2, mixed, true)?;
                        Ok(())
                    })?
                };
                self.hc_mlp_graphs[i] = Some(g_mlp);
            }
            let moe_in = cur;
            let moe_out = other;
            let g_moe = self.ctx.capture_graph(|| {
                self.moe_graph_launch(i, layer, moe_in, moe_out)?;
                Ok(())
            })?;
            self.moe_graphs[i] = Some(g_moe);
            std::mem::swap(&mut cur, &mut other);
        }
        let final_h = self.sc.final_h;
        let mixer = self.mixer;
        let g_mix = self.ctx.capture_graph(|| {
            self.hc_mix_forward(&mixer, cur, final_h, false)?;
            Ok(())
        })?;
        self.mixer_graph = Some(g_mix);
        self.ctx.sync()?;
        Ok(())
    }

    fn launch(&self, func: CuFunction, grid: (u32, u32, u32), block: (u32, u32, u32), smem: u32, args: &mut [*mut c_void]) -> Result<(), String> {
        self.ctx.launch(func, grid, block, smem, args)
    }

    fn gemv(&self, x: CuDevicePtr, w: &Q4Matrix, y: CuDevicePtr) -> Result<(), String> {
        if w.n == 0 || w.k == 0 {
            return Ok(());
        }
        if w.k > 8192 {
            return Err(format!("gemv K={} exceeds shared limit", w.k));
        }
        let grid = ((w.n as u32) + 7) / 8;
        let mut n_i = w.n as i32;
        let mut k_i = w.k as i32;
        let mut gs = w.gscale;
        let wq = w.qw;
        let ws = w.sc;
        let mut args = [
            (&wq as *const u64) as *mut c_void,
            (&ws as *const u64) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&y as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.nvfp4_gemv_rows, (grid.max(1), 1, 1), (256, 1, 1), 0, &mut args)
    }

    fn gemv_inject(
        &self,
        x: CuDevicePtr,
        w: &Q4Matrix,
        hyper_in: CuDevicePtr,
        inj_w: CuDevicePtr,
        hidden_out: CuDevicePtr,
        hc: usize,
        h: usize,
    ) -> Result<(), String> {
        if w.n == 0 || w.k == 0 {
            return Ok(());
        }
        let grid = ((w.n as u32) + 7) / 8;
        let wq = w.qw;
        let ws = w.sc;
        let mut gs = w.gscale;
        let mut n_i = w.n as i32;
        let mut k_i = w.k as i32;
        let mut hc_i = hc as i32;
        let mut h_i = h as i32;
        let mut args = [
            (&wq as *const u64) as *mut c_void,
            (&ws as *const u64) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&hyper_in as *const u64) as *mut c_void,
            (&inj_w as *const u64) as *mut c_void,
            (&hidden_out as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut hc_i as *mut i32) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gemv_inject, (grid.max(1), 1, 1), (256, 1, 1), 0, &mut args)
    }

    fn gemv_multi4(
        &self,
        x: CuDevicePtr,
        mats: [(&Q4Matrix, CuDevicePtr); 4],
        k: usize,
    ) -> Result<(), String> {
        let m0 = mats[0];
        let m1 = mats[1];
        let m2 = mats[2];
        let m3 = mats[3];
        let total: usize = [m0, m1, m2, m3].iter().map(|(w, _)| w.n).sum();
        if total == 0 {
            return Ok(());
        }
        if k > 8192 {
            return Err(format!("gemv_multi4 K={k} exceeds shared limit"));
        }
        let (w0, s0, y0, mut g0, mut n0) = (m0.0.qw, m0.0.sc, m0.1, m0.0.gscale, m0.0.n as i32);
        let (w1, s1, y1, mut g1, mut n1) = (m1.0.qw, m1.0.sc, m1.1, m1.0.gscale, m1.0.n as i32);
        let (w2, s2, y2, mut g2, mut n2) = (m2.0.qw, m2.0.sc, m2.1, m2.0.gscale, m2.0.n as i32);
        let (w3, s3, y3, mut g3, mut n3) = (m3.0.qw, m3.0.sc, m3.1, m3.0.gscale, m3.0.n as i32);
        let mut k_i = k as i32;
        let grid = ((total as u32) + 7) / 8;
        let mut args = [
            (&w0 as *const u64) as *mut c_void,
            (&s0 as *const u64) as *mut c_void,
            (&mut g0 as *mut f32) as *mut c_void,
            (&y0 as *const u64) as *mut c_void,
            (&mut n0 as *mut i32) as *mut c_void,
            (&w1 as *const u64) as *mut c_void,
            (&s1 as *const u64) as *mut c_void,
            (&mut g1 as *mut f32) as *mut c_void,
            (&y1 as *const u64) as *mut c_void,
            (&mut n1 as *mut i32) as *mut c_void,
            (&w2 as *const u64) as *mut c_void,
            (&s2 as *const u64) as *mut c_void,
            (&mut g2 as *mut f32) as *mut c_void,
            (&y2 as *const u64) as *mut c_void,
            (&mut n2 as *mut i32) as *mut c_void,
            (&w3 as *const u64) as *mut c_void,
            (&s3 as *const u64) as *mut c_void,
            (&mut g3 as *mut f32) as *mut c_void,
            (&y3 as *const u64) as *mut c_void,
            (&mut n3 as *mut i32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gemv_multi4, (grid.max(1), 1, 1), (256, 1, 1), 0, &mut args)
    }

    fn norm_group(&self, x: CuDevicePtr, w: CuDevicePtr, out: CuDevicePtr, groups: usize, gsize: usize) -> Result<(), String> {
        let mut m = 1i32;
        let mut g = groups as i32;
        let mut gs = gsize as i32;
        let mut eps = self.cfg.rms_norm_eps;
        let mut args = [
            (&x as *const u64) as *mut c_void,
            (&w as *const u64) as *mut c_void,
            (&out as *const u64) as *mut c_void,
            (&mut m as *mut i32) as *mut c_void,
            (&mut g as *mut i32) as *mut c_void,
            (&mut gs as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ];
        self.launch(self.k.norm_zero_group, (groups as u32, 1, 1), (256, 1, 1), 0, &mut args)
    }

    fn hc_mix_forward(&self, hc: &HcWeights, hyper_in: CuDevicePtr, mixed_out: CuDevicePtr, want_inject: bool) -> Result<(), String> {
        let hc_count = self.cfg.hc_count;
        let hidden = self.cfg.hidden_size;
        let hc_hidden = self.cfg.hc_hidden();
        self.norm_group(hyper_in, hc.norm, self.sc.hyper_norm, hc_count, hidden)?;
        self.gemv(self.sc.hyper_norm, &hc.down, self.sc.hc_down)?;
        let wu = hc.up.qw;
        let su = hc.up.sc;
        let mut gu = hc.up.gscale;
        let mut div = hc_count as f32;
        let mut hcc = hc_count as i32;
        let mut h_i = hidden as i32;
        let mut k_i = self.cfg.hc_lowrank as i32;
        let mut comb_args = [
            (&wu as *const u64) as *mut c_void,
            (&su as *const u64) as *mut c_void,
            (&mut gu as *mut f32) as *mut c_void,
            (&self.sc.hc_down as *const u64) as *mut c_void,
            (&mut div as *mut f32) as *mut c_void,
            (&self.sc.hyper_norm as *const u64) as *mut c_void,
            (&mixed_out as *const u64) as *mut c_void,
            (&mut hcc as *mut i32) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.hc_up_combine, (((hidden as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut comb_args)?;
        if want_inject {
            let iw = hc.inject.qw;
            let is = hc.inject.sc;
            let mut ig = hc.inject.gscale;
            let mut n_i = hc_count as i32;
            let mut k_h = hc_hidden as i32;
            let mut div2 = hc_count as f32;
            let mut mul = 2.0f32;
            let mut inj_args = [
                (&iw as *const u64) as *mut c_void,
                (&is as *const u64) as *mut c_void,
                (&mut ig as *mut f32) as *mut c_void,
                (&self.sc.hyper_norm as *const u64) as *mut c_void,
                (&self.sc.inj_w as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_h as *mut i32) as *mut c_void,
                (&mut div2 as *mut f32) as *mut c_void,
                (&mut mul as *mut f32) as *mut c_void,
            ];
            self.launch(self.k.hc_inject_w, (hc_count as u32, 1, 1), (256, 1, 1), 0, &mut inj_args)?;
        }
        Ok(())
    }

    fn ple_build_embedding(&self, ple: &PleWeights, prev: [i32; 2], cur: i32) -> Result<Vec<u8>, String> {
        let ids = ngram_head_ids(
            self.cfg.eos_token,
            self.cfg.ngram_size,
            self.cfg.heads_per_ngram,
            prev,
            cur,
            &ple.layer_multipliers,
            &ple.head_vocab_sizes,
            &ple.head_offsets,
        );
        let e2m1 = e2m1_lut();
        let e4m3 = e4m3_lut();
        let head_dim = self.cfg.ple_embed_dim / self.cfg.ngram_heads();
        let mut out_bits = vec![0u16; self.cfg.ple_embed_dim];
        for (hi, &id) in ids.iter().enumerate() {
            let shard = id / ple.shard_rows;
            let local = id - shard * ple.shard_rows;
            let sh = &ple.shards[shard];
            let w = self.store.slice_at(sh.w_file as usize, sh.w_off + (local * 64) as u64, 64)?;
            let s = self.store.slice_at(sh.s_file as usize, sh.s_off + (local * 8) as u64, 8)?;
            let base = hi * head_dim;
            for j in 0..head_dim {
                let byte = w[j / 2];
                let nib = if j & 1 == 0 { byte & 15 } else { byte >> 4 };
                let sc = e4m3[s[j / 16] as usize];
                let val = e2m1[nib as usize] * sc * ple.gscale;
                out_bits[base + j] = f32_to_bf16_bits(val);
            }
        }
        let mut bytes = Vec::with_capacity(out_bits.len() * 2);
        for b in out_bits {
            bytes.extend_from_slice(&b.to_le_bytes());
        }
        Ok(bytes)
    }

    fn ple_forward(&self, layer_idx: usize, layer: &LayerWeights, token_id: i32, cur_hidden: CuDevicePtr, next_hidden: CuDevicePtr, pin_slot: usize) -> Result<(), String> {
        let ple = layer.ple.as_ref().ok_or("missing PLE weights")?;
        let prev = *self.ple_prev.borrow();
        let emb = self.ple_build_embedding(ple, prev, token_id)?;
        unsafe {
            let pin = self.h_ple_embed.add(pin_slot * emb.len());
            std::ptr::copy_nonoverlapping(emb.as_ptr(), pin, emb.len());
            self.ctx.htod_async_raw(self.sc.ple_embed, pin, emb.len())?;
        }
        let hc_hidden = self.cfg.hc_hidden();
        let hidden = self.cfg.hidden_size;
        self.gemv(self.sc.ple_embed, &ple.key_proj, self.sc.ple_key)?;
        self.gemv(self.sc.ple_embed, &ple.value_proj, self.sc.ple_value)?;
        self.norm_group(self.sc.ple_key, ple.norm_key, self.sc.ple_key_norm, self.cfg.hc_count, hidden)?;
        self.norm_group(cur_hidden, ple.norm_query, self.sc.ple_query_norm, self.cfg.hc_count, hidden)?;
        let mut hcc = self.cfg.hc_count as i32;
        let mut h_i = hidden as i32;
        let mut inv_sqrt_h = 1.0f32 / (hidden as f32).sqrt();
        let mut gate_args = [
            (&self.sc.ple_key_norm as *const u64) as *mut c_void,
            (&self.sc.ple_query_norm as *const u64) as *mut c_void,
            (&self.sc.ple_value as *const u64) as *mut c_void,
            (&self.sc.ple_gated as *const u64) as *mut c_void,
            (&mut hcc as *mut i32) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut inv_sqrt_h as *mut f32) as *mut c_void,
        ];
        self.launch(self.k.ple_gate, (self.cfg.hc_count as u32, 1, 1), (256, 1, 1), 0, &mut gate_args)?;
        self.norm_group(self.sc.ple_gated, ple.norm_conv, self.sc.ple_convnorm, self.cfg.hc_count, hidden)?;
        let state = self.ple_states[layer_idx].ok_or("missing PLE conv state")?;
        let mut c_i = hc_hidden as i32;
        let mut conv_args = [
            (&self.sc.ple_convnorm as *const u64) as *mut c_void,
            (&ple.conv_w as *const u64) as *mut c_void,
            (&state as *const u64) as *mut c_void,
            (&self.sc.ple_gated as *const u64) as *mut c_void,
            (&self.sc.ple_out as *const u64) as *mut c_void,
            (&mut c_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.ple_conv_step, (((hc_hidden as u32) + 255) / 256, 1, 1), (256, 1, 1), 0, &mut conv_args)?;
        let mut n_i = hc_hidden as i32;
        let mut add_args = [
            (&cur_hidden as *const u64) as *mut c_void,
            (&self.sc.ple_out as *const u64) as *mut c_void,
            (&next_hidden as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.add_bf16, (((hc_hidden as u32) + 255) / 256, 1, 1), (256, 1, 1), 0, &mut add_args)
    }

    fn linear_attn_forward(&self, layer_idx: usize, la: &LinearAttnWeights, hyper_in: CuDevicePtr, hidden_out: CuDevicePtr) -> Result<(), String> {
        let cache = self.linear_cache[layer_idx].as_ref().ok_or("missing linear cache")?;
        let x = self.sc.mixed;
        let nv = self.cfg.linear_num_value_heads;
        let nk = self.cfg.linear_num_key_heads;
        let dim = self.cfg.linear_key_head_dim;
        self.gemv_multi4(
            x,
            [
                (&la.qkv, self.sc.lin_qkv_raw),
                (&la.z, self.sc.lin_z),
                (&la.b, self.sc.lin_b),
                (&la.a, self.sc.lin_a),
            ],
            2048,
        )?;
        let mut c_i = 8192i32;
        let mut conv_args = [
            (&self.sc.lin_qkv_raw as *const u64) as *mut c_void,
            (&la.conv_w as *const u64) as *mut c_void,
            (&cache.conv_state as *const u64) as *mut c_void,
            (&self.sc.lin_qkv as *const u64) as *mut c_void,
            (&mut c_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gdn_conv_step, (32, 1, 1), (256, 1, 1), 0, &mut conv_args)?;
        let mut nk_i = nk as i32;
        let mut nv_i = nv as i32;
        let mut dim_i = dim as i32;
        let mut eps = self.cfg.rms_norm_eps;
        let mut step_args = [
            (&self.sc.lin_qkv as *const u64) as *mut c_void,
            (&self.sc.lin_a as *const u64) as *mut c_void,
            (&self.sc.lin_b as *const u64) as *mut c_void,
            (&la.a_log as *const u64) as *mut c_void,
            (&la.dt_bias as *const u64) as *mut c_void,
            (&self.sc.lin_z as *const u64) as *mut c_void,
            (&la.norm_w as *const u64) as *mut c_void,
            (&cache.delta_state as *const u64) as *mut c_void,
            (&self.sc.lin_norm as *const u64) as *mut c_void,
            (&mut nk_i as *mut i32) as *mut c_void,
            (&mut nv_i as *mut i32) as *mut c_void,
            (&mut dim_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ];
        self.launch(self.k.gdn_step, (nv as u32, 1, 1), (dim as u32, 1, 1), 0, &mut step_args)?;
        self.gemv_inject(
            self.sc.lin_norm,
            &la.out_proj,
            hyper_in,
            self.sc.inj_w,
            hidden_out,
            self.cfg.hc_count,
            self.cfg.hidden_size,
        )
    }

    fn full_attn_forward(&self, layer_idx: usize, f: &FullAttnWeights, pos: usize, hyper_in: CuDevicePtr, hidden_out: CuDevicePtr) -> Result<(), String> {
        let cache = self.full_cache[layer_idx].as_ref().ok_or("missing full cache")?;
        let x = self.sc.mixed;
        let n_heads = self.cfg.num_attention_heads;
        let n_kv = self.cfg.num_key_value_heads;
        let head_dim = self.cfg.head_dim;
        let rope_dim = self.cfg.rope_dim();
        let half = rope_dim / 2;
        self.gemv_multi4(
            x,
            [
                (&f.q, self.sc.q_raw),
                (&f.k, self.sc.k_raw),
                (&f.v, self.sc.v_raw),
                (&f.idx_qk, self.sc.idx_qk),
            ],
            2048,
        )?;
        let cos_ptr = self.d_cos_sin + (pos * rope_dim * 4) as u64;
        let sin_ptr = cos_ptr + (half * 4) as u64;
        let mut nh_i = n_heads as i32;
        let mut nkv_i = n_kv as i32;
        let mut hd_i = head_dim as i32;
        let mut half_i = half as i32;
        let mut eps = self.cfg.rms_norm_eps;
        let mut pos_i = pos as i32;
        let mut max_ctx_i = self.max_ctx as i32;
        let mut qk_args = [
            (&self.sc.q_raw as *const u64) as *mut c_void,
            (&self.sc.k_raw as *const u64) as *mut c_void,
            (&self.sc.v_raw as *const u64) as *mut c_void,
            (&f.q_norm as *const u64) as *mut c_void,
            (&f.k_norm as *const u64) as *mut c_void,
            (&cos_ptr as *const u64) as *mut c_void,
            (&sin_ptr as *const u64) as *mut c_void,
            (&self.sc.q_rope as *const u64) as *mut c_void,
            (&self.sc.gate as *const u64) as *mut c_void,
            (&self.sc.k_rope as *const u64) as *mut c_void,
            (&cache.k as *const u64) as *mut c_void,
            (&cache.v as *const u64) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut nkv_i as *mut i32) as *mut c_void,
            (&mut hd_i as *mut i32) as *mut c_void,
            (&mut pos_i as *mut i32) as *mut c_void,
            (&mut max_ctx_i as *mut i32) as *mut c_void,
            (&mut half_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ];
        self.launch(self.k.attn_qk_prep, ((n_heads + 2 * n_kv) as u32, 1, 1), (head_dim as u32, 1, 1), 0, &mut qk_args)?;

        // indexer q/k preparation and compressed key cache
        let idx_heads = self.cfg.indexer_n_heads;
        // indexer kv heads are fixed by the config; prep uses the shared grid
        let idx_dim = self.cfg.indexer_head_dim;
        let group = self.cfg.indexer_compress_ratio;
        let slot = pos % group;
        let pend_dst = cache.pending_k + (slot * idx_dim * 2) as u64;
        let mut ih_i = idx_heads as i32;
        let mut idim_i = idx_dim as i32;
        let mut iq_args = [
            (&self.sc.idx_qk as *const u64) as *mut c_void,
            (&f.idx_q_norm as *const u64) as *mut c_void,
            (&cos_ptr as *const u64) as *mut c_void,
            (&sin_ptr as *const u64) as *mut c_void,
            (&self.sc.idx_q as *const u64) as *mut c_void,
            (&self.sc.idx_kraw as *const u64) as *mut c_void,
            (&pend_dst as *const u64) as *mut c_void,
            (&mut ih_i as *mut i32) as *mut c_void,
            (&mut idim_i as *mut i32) as *mut c_void,
            (&mut half_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ];
        self.launch(self.k.indexer_q_prep, (idx_heads as u32, 1, 1), (idx_dim as u32, 1, 1), 0, &mut iq_args)?;
        if pos % group == group - 1 {
            let g = pos / group;
            let gpos = pos + 1 - group;
            let gcos = self.d_cos_sin + (gpos * rope_dim * 4) as u64;
            let gsin = gcos + (half * 4) as u64;
            let out_block = cache.comp_k + (g * idx_dim * 2) as u64;
            let mut gs_i = group as i32;
            let mut comp_args = [
                (&cache.pending_k as *const u64) as *mut c_void,
                (&f.idx_k_norm as *const u64) as *mut c_void,
                (&gcos as *const u64) as *mut c_void,
                (&gsin as *const u64) as *mut c_void,
                (&out_block as *const u64) as *mut c_void,
                (&mut gs_i as *mut i32) as *mut c_void,
                (&mut idim_i as *mut i32) as *mut c_void,
                (&mut half_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ];
            self.launch(self.k.indexer_group_compress, (1, 1, 1), (idx_dim as u32, 1, 1), 0, &mut comp_args)?;
        }

        let query_counts = pos + 1;
        let scale = 1.0f32 / (head_dim as f32).sqrt();
        let complete_groups = query_counts / group;
        let group_budget = self.cfg.indexer_budget / group;
        if group_budget > 0 && complete_groups > group_budget {
            let mut ng_i = complete_groups as i32;
            let mut in_i = idx_heads as i32;
            let mut id_i = idx_dim as i32;
            let mut score_args = [
                (&self.sc.idx_q as *const u64) as *mut c_void,
                (&cache.comp_k as *const u64) as *mut c_void,
                (&self.sc.idx_scores as *const u64) as *mut c_void,
                (&mut ng_i as *mut i32) as *mut c_void,
                (&mut in_i as *mut i32) as *mut c_void,
                (&mut id_i as *mut i32) as *mut c_void,
            ];
            self.launch(self.k.indexer_scores, (complete_groups as u32, 1, 1), (32, 1, 1), 0, &mut score_args)?;
            let mut sbytes = vec![0u8; complete_groups * 4];
            self.ctx.dtoh_sync(&mut sbytes, self.sc.idx_scores)?;
            let scores: Vec<f32> = sbytes
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            let mut order: Vec<usize> = (0..complete_groups).collect();
            order.sort_by(|&a, &b| {
                scores[b]
                    .partial_cmp(&scores[a])
                    .unwrap_or(Ordering::Equal)
                    .then(a.cmp(&b))
            });
            let mut sel: Vec<i32> = Vec::with_capacity(group_budget * group + group);
            for &g in order.iter().take(group_budget) {
                for j in 0..group {
                    sel.push((g * group + j) as i32);
                }
            }
            for p in (complete_groups * group)..query_counts {
                sel.push(p as i32);
            }
            let mut sel_bytes = Vec::with_capacity(sel.len() * 4);
            for v in &sel {
                sel_bytes.extend_from_slice(&v.to_le_bytes());
            }
            self.ctx.htod_sync(self.sc.sel_idx, &sel_bytes)?;
            let mut nsel_i = sel.len() as i32;
            let mut scale_sel = scale;
            let mut sel_args = [
                (&self.sc.q_rope as *const u64) as *mut c_void,
                (&self.sc.gate as *const u64) as *mut c_void,
                (&cache.k as *const u64) as *mut c_void,
                (&cache.v as *const u64) as *mut c_void,
                (&self.sc.sel_idx as *const u64) as *mut c_void,
                (&mut nsel_i as *mut i32) as *mut c_void,
                (&self.sc.attn16 as *const u64) as *mut c_void,
                (&mut max_ctx_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void,
                (&mut nkv_i as *mut i32) as *mut c_void,
                (&mut hd_i as *mut i32) as *mut c_void,
                (&mut scale_sel as *mut f32) as *mut c_void,
            ];
            self.launch(
                self.k.attn_decode_sel,
                (n_heads as u32, 1, 1),
                (head_dim as u32, 1, 1),
                (sel.len() * 4) as u32,
                &mut sel_args,
            )?;
        } else {
            let mut len_i = query_counts as i32;
            let mut scale_v = scale;
            let mut attn_args = [
                (&self.sc.q_rope as *const u64) as *mut c_void,
                (&self.sc.gate as *const u64) as *mut c_void,
                (&cache.k as *const u64) as *mut c_void,
                (&cache.v as *const u64) as *mut c_void,
                (&self.sc.attn16 as *const u64) as *mut c_void,
                (&mut len_i as *mut i32) as *mut c_void,
                (&mut max_ctx_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void,
                (&mut nkv_i as *mut i32) as *mut c_void,
                (&mut hd_i as *mut i32) as *mut c_void,
                (&mut scale_v as *mut f32) as *mut c_void,
            ];
            self.launch(
                self.k.attn_decode,
                (n_heads as u32, 1, 1),
                (head_dim as u32, 1, 1),
                (query_counts * 4) as u32,
                &mut attn_args,
            )?;
        }
        self.gemv_inject(
            self.sc.attn16,
            &f.o,
            hyper_in,
            self.sc.inj_w,
            hidden_out,
            self.cfg.hc_count,
            self.cfg.hidden_size,
        )?;
        Ok(())
    }

    fn push_expert_jobs(jobs: &mut Vec<IoJob>, remaining: &mut [u8], mi: usize, base: usize, spec: &ExpertSpec) {
        let mut push = |file_idx: u16, off: u64, dst: usize, len: usize| {
            jobs.push(IoJob { file_idx: file_idx as usize, off, dst, len, tag: mi });
            remaining[mi] += 1;
        };
        let same_file = spec.down.w_file == spec.gate.w_file
            && spec.gate.w_file == spec.up.w_file
            && spec.down.s_file == spec.gate.s_file
            && spec.gate.s_file == spec.up.s_file;
        let contiguous = same_file
            && spec.gate.w_off == spec.down.w_off + 524288
            && spec.up.w_off == spec.gate.w_off + 524288
            && spec.gate.s_off == spec.down.s_off + 65536
            && spec.up.s_off == spec.gate.s_off + 65536;
        if contiguous {
            for i in 0..4usize {
                push(spec.down.w_file, spec.down.w_off + (i * 393216) as u64, base + i * 393216, 393216);
            }
            for i in 0..2usize {
                push(spec.down.s_file, spec.down.s_off + (i * 98304) as u64, base + 1572864 + i * 98304, 98304);
            }
        } else {
            push(spec.down.w_file, spec.down.w_off, base, 524288);
            push(spec.gate.w_file, spec.gate.w_off, base + 524288, 524288);
            push(spec.up.w_file, spec.up.w_off, base + 1048576, 524288);
            push(spec.down.s_file, spec.down.s_off, base + 1572864, 65536);
            push(spec.gate.s_file, spec.gate.s_off, base + 1638400, 65536);
            push(spec.up.s_file, spec.up.s_off, base + 1703936, 65536);
        }
    }

    fn upload_staged_expert(&self, cache: &ExpertCacheBuffers, slot: usize, base: *const u8) -> Result<(), String> {
        unsafe {
            let off = (slot * 524288) as u64;
            let soff = (slot * 65536) as u64;
            self.ctx.htod_async_raw(cache.down_w + off, base, 524288)?;
            self.ctx.htod_async_raw(cache.gate_w + off, base.add(524288), 524288)?;
            self.ctx.htod_async_raw(cache.up_w + off, base.add(1048576), 524288)?;
            self.ctx.htod_async_raw(cache.down_s + soff, base.add(1572864), 65536)?;
            self.ctx.htod_async_raw(cache.gate_s + soff, base.add(1638400), 65536)?;
            self.ctx.htod_async_raw(cache.up_s + soff, base.add(1703936), 65536)?;
        }
        Ok(())
    }

    fn patch_slot_map_entries(&self, dirty: &[usize]) -> Result<(), String> {
        if dirty.is_empty() {
            return Ok(());
        }
        if dirty.len() > 64 {
            unsafe {
                return self.ctx.htod_async_raw(
                    self.slot_map_dev,
                    self.h_slot_map,
                    self.cfg.num_hidden_layers * 256 * 4,
                );
            }
        }
        for &idx in dirty {
            unsafe {
                self.ctx.htod_async_raw(
                    self.slot_map_dev + (idx * 4) as u64,
                    self.h_slot_map.add(idx * 4),
                    4,
                )?;
            }
        }
        Ok(())
    }

    fn load_expert_batch_cached(
        &self,
        cache: &ExpertCacheBuffers,
        misses: &[(usize, usize, usize, ExpertSpec)],
    ) -> Result<(), String> {
        if misses.is_empty() {
            return Ok(());
        }
        let mut jobs = Vec::with_capacity(misses.len() * 6);
        let mut remaining = vec![0u8; misses.len()];
        let mut disk_indices = Vec::new();
        let mut copy_ns = 0u64;
        let mut htod_ns = 0u64;
        let mut ram_hits = 0u64;
        let mut disk_reads = 0u64;
        {
            let rc = self.ram_cache.borrow();
            for (mi, &(slot, layer_idx, expert_id, ref spec)) in misses.iter().enumerate() {
                let base = self.h_exp_stage.wrapping_add(mi * EXPERT_BYTES);
                if let Some(bytes) = rc.get(layer_idx, expert_id) {
                    let tc = std::time::Instant::now();
                    unsafe {
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), base, EXPERT_BYTES);
                    }
                    copy_ns += tc.elapsed().as_nanos() as u64;
                    let th = std::time::Instant::now();
                    self.upload_staged_expert(cache, slot, base)?;
                    htod_ns += th.elapsed().as_nanos() as u64;
                    ram_hits += 1;
                } else {
                    Self::push_expert_jobs(&mut jobs, &mut remaining, mi, base as usize, spec);
                    disk_indices.push(mi);
                    disk_reads += 1;
                }
            }
        }
        let mut io_ns = 0u64;
        if !jobs.is_empty() {
            let tio = std::time::Instant::now();
            self.io_pool.read_batch_with(&jobs, |mi| {
                remaining[mi] -= 1;
                if remaining[mi] == 0 {
                    let (slot, layer_idx, expert_id, _spec) = misses[mi];
                    let base = self.h_exp_stage.wrapping_add(mi * EXPERT_BYTES);
                    let th = std::time::Instant::now();
                    self.upload_staged_expert(cache, slot, base)?;
                    htod_ns += th.elapsed().as_nanos() as u64;
                    let slice = unsafe { std::slice::from_raw_parts(base, EXPERT_BYTES) };
                    self.ram_cache.borrow_mut().insert(layer_idx, expert_id, slice);
                }
                Ok(())
            })?;
            io_ns = tio.elapsed().as_nanos() as u64;
        }
        let _ = disk_indices;
        let mut rc = self.ram_cache.borrow_mut();
        rc.hits += ram_hits;
        rc.disk_reads += disk_reads;
        rc.copy_ns += copy_ns;
        rc.io_ns += io_ns;
        rc.htod_ns += htod_ns;
        rc.miss_events += 1;
        Ok(())
    }

    fn load_expert_batch_into(&self, cache: &ExpertCacheBuffers, misses: &[(usize, ExpertSpec)]) -> Result<(), String> {
        if misses.is_empty() {
            return Ok(());
        }
        let mut jobs = Vec::with_capacity(misses.len() * 6);
        let mut remaining = vec![0u8; misses.len()];
        for (mi, (_slot, spec)) in misses.iter().enumerate() {
            let base = self.h_exp_stage.wrapping_add(mi * EXPERT_BYTES) as usize;
            Self::push_expert_jobs(&mut jobs, &mut remaining, mi, base, spec);
        }
        self.io_pool.read_batch_with(&jobs, |mi| {
            remaining[mi] -= 1;
            if remaining[mi] == 0 {
                let (slot, _spec) = misses[mi];
                let base = self.h_exp_stage.wrapping_add(mi * EXPERT_BYTES);
                self.upload_staged_expert(cache, slot, base)?;
            }
            Ok(())
        })
    }

    fn moe_graph_launch(&self, layer_idx: usize, layer: &LayerWeights, hyper_in: CuDevicePtr, hidden_out: CuDevicePtr) -> Result<(), String> {
        let x = self.sc.mixed;
        let hidden = self.cfg.hidden_size;
        let topk = self.cfg.num_experts_per_tok;
        let inter = self.cfg.shared_expert_intermediate_size;
        let zero_mat = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.gemv_multi4(
            x,
            [
                (&layer.router_w, self.sc.router_logits),
                (&layer.shared.gate_scalar, self.sc.shared_gate_logit),
                (&zero_mat, self.sc.shared_gate_logit),
                (&zero_mat, self.sc.shared_gate_logit),
            ],
            2048,
        )?;
        let logits = self.sc.router_logits;
        let gs_base = self.router_gscales_dev + (layer_idx * 256 * 3 * 4) as u64;
        let sm_base = self.slot_map_dev + (layer_idx * 256 * 4) as u64;
        let meta_ptr = self.sc.moe_meta;
        let status_dev = self.moe_status_dev;
        let mut n_exp = self.cfg.num_experts as i32;
        let mut topk_i = topk as i32;
        let mut norm_flag = if self.cfg.norm_topk_prob { 1i32 } else { 0i32 };
        let mut rt_args = [
            (&logits as *const u64) as *mut c_void,
            (&gs_base as *const u64) as *mut c_void,
            (&sm_base as *const u64) as *mut c_void,
            (&meta_ptr as *const u64) as *mut c_void,
            (&status_dev as *const u64) as *mut c_void,
            (&mut n_exp as *mut i32) as *mut c_void,
            (&mut topk_i as *mut i32) as *mut c_void,
            (&mut norm_flag as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.router_topk, (1, 1, 1), (256, 1, 1), 0, &mut rt_args)?;

        let wg = layer.shared.gate.qw;
        let sg = layer.shared.gate.sc;
        let mut gg = layer.shared.gate.gscale;
        let wu_s = layer.shared.up.qw;
        let su_s = layer.shared.up.sc;
        let mut gu_s = layer.shared.up.gscale;
        let mut n_inter = inter as i32;
        let mut k_h = hidden as i32;
        let mut gu_args = [
            (&wg as *const u64) as *mut c_void,
            (&sg as *const u64) as *mut c_void,
            (&mut gg as *mut f32) as *mut c_void,
            (&wu_s as *const u64) as *mut c_void,
            (&su_s as *const u64) as *mut c_void,
            (&mut gu_s as *mut f32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&self.sc.shared_act as *const u64) as *mut c_void,
            (&mut n_inter as *mut i32) as *mut c_void,
            (&mut k_h as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_shared, (((inter as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut gu_args)?;
        self.gemv(self.sc.shared_act, &layer.shared.down, self.sc.shared_down)?;

        let slots_i = topk as i32;
        let meta = self.sc.moe_meta;
        let slot_ptr = meta;
        let gate_scale = meta + 32;
        let up_scale = meta + 64;
        let down_scale = meta + 96;
        let topk_ptr = meta + 128;
        let mut w_stride = 524288i32;
        let mut s_stride = 65536i32;
        let mut n512 = 512i32;
        let mut k2048 = 2048i32;
        let mut ys512 = 512i32;
        let mut xs0 = 0i32;
        let mut n_slots = slots_i;
        let mut gu = [
            (&self.cache_buf.gate_w as *const u64) as *mut c_void,
            (&self.cache_buf.gate_s as *const u64) as *mut c_void,
            (&gate_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&self.cache_buf.up_w as *const u64) as *mut c_void,
            (&self.cache_buf.up_s as *const u64) as *mut c_void,
            (&up_scale as *const u64) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&mut n512 as *mut i32) as *mut c_void,
            (&mut k2048 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut ys512 as *mut i32) as *mut c_void,
            (&mut xs0 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_slots, (64, topk as u32, 1), (256, 1, 1), 0, &mut gu)?;

        let mut nh_i = hidden as i32;
        let mut hc_i = self.cfg.hc_count as i32;
        let mut k512 = 512i32;
        let mut xs512 = 512i32;
        let mut da_args = [
            (&self.cache_buf.down_w as *const u64) as *mut c_void,
            (&self.cache_buf.down_s as *const u64) as *mut c_void,
            (&down_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&topk_ptr as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&self.sc.shared_down as *const u64) as *mut c_void,
            (&self.sc.shared_gate_logit as *const u64) as *mut c_void,
            (&hidden_out as *const u64) as *mut c_void,
            (&hyper_in as *const u64) as *mut c_void,
            (&self.sc.inj_w as *const u64) as *mut c_void,
            (&mut hc_i as *mut i32) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut k512 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut xs512 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.moe_down_accum, (((hidden as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut da_args)?;
        Ok(())
    }

    fn moe_forward_graph(&self, layer_idx: usize, layer: &LayerWeights, hyper_in: CuDevicePtr, hidden_out: CuDevicePtr) -> Result<(), String> {
        let topk = self.cfg.num_experts_per_tok;
        let graph = self.moe_graphs[layer_idx].ok_or_else(|| "missing moe graph".to_string())?;
        let status = self.moe_status_host as *mut i32;
        unsafe { std::ptr::write_volatile(status, 0) };
        self.ctx.launch_graph(graph)?;
        let started = std::time::Instant::now();
        let mut spins = 0u32;
        let st = loop {
            let v = unsafe { std::ptr::read_volatile(status) };
            if v != 0 {
                break v;
            }
            spins = spins.wrapping_add(1);
            if (spins & 0xFFFF) == 0 && started.elapsed().as_millis() > 30000 {
                let sync_err = self.ctx.sync().err();
                return Err(format!(
                    "moe router status timeout at layer={layer_idx} pos={} sync_err={sync_err:?}",
                    self.pos.get()
                ));
            }
            std::hint::spin_loop();
        };
        let miss_mask = unsafe { std::ptr::read_volatile(status.add(1)) } as u32;
        let mut ids = [0usize; 8];
        for s in 0..topk {
            ids[s] = unsafe { std::ptr::read_volatile(status.add(2 + s)) } as usize;
        }
        if st == 1 && miss_mask == 0 {
            let mut state = self.cache_state.borrow_mut();
            for s in 0..topk {
                let id = ids[s];
                if id < self.cfg.num_experts {
                    state.touch(layer_idx as u8, id as u16);
                }
            }
            return Ok(());
        }
        let mut resolved_slots = [0i32; 8];
        let mut misses: Vec<(usize, usize, usize, ExpertSpec)> = Vec::new();
        let mut dirty: Vec<usize> = Vec::with_capacity(16);
        {
            let mut state = self.cache_state.borrow_mut();
            let map = self.h_slot_map as *mut i32;
            for s in 0..topk {
                let id = ids[s];
                if id >= self.cfg.num_experts {
                    continue;
                }
                if (miss_mask & (1u32 << s)) == 0 {
                    state.touch(layer_idx as u8, id as u16);
                    resolved_slots[s] = unsafe { std::ptr::read_volatile(map.add(layer_idx * 256 + id)) };
                }
            }
            for s in 0..topk {
                let id = ids[s];
                if id >= self.cfg.num_experts || (miss_mask & (1u32 << s)) == 0 {
                    continue;
                }
                let (slot, is_miss, evicted) = state.acquire_full(layer_idx as u8, id as u16);
                resolved_slots[s] = slot as i32;
                if let Some((ol, oe)) = evicted {
                    let eidx = ol as usize * 256 + oe as usize;
                    unsafe { std::ptr::write_volatile(map.add(eidx), -1) };
                    dirty.push(eidx);
                }
                if is_miss {
                    let nidx = layer_idx * 256 + id;
                    unsafe { std::ptr::write_volatile(map.add(nidx), slot as i32) };
                    dirty.push(nidx);
                    misses.push((slot, layer_idx, id, layer.experts[id]));
                }
            }
        }
        self.patch_slot_map_entries(&dirty)?;
        self.load_expert_batch_cached(&self.cache_buf, &misses)?;
        unsafe {
            let slot_dst = self.h_meta as *mut i32;
            for s in 0..topk {
                std::ptr::write_volatile(slot_dst.add(s), resolved_slots[s]);
            }
            self.ctx.htod_async_raw(self.sc.moe_meta, self.h_meta, topk * 4)?;
        }
        let x = self.sc.mixed;
        let hidden = self.cfg.hidden_size;
        let meta = self.sc.moe_meta;
        let slot_ptr = meta;
        let gate_scale = meta + 32;
        let up_scale = meta + 64;
        let down_scale = meta + 96;
        let topk_ptr = meta + 128;
        let mut w_stride = 524288i32;
        let mut s_stride = 65536i32;
        let mut n512 = 512i32;
        let mut k2048 = 2048i32;
        let mut ys512 = 512i32;
        let mut xs0 = 0i32;
        let mut n_slots = topk as i32;
        let mut gu = [
            (&self.cache_buf.gate_w as *const u64) as *mut c_void,
            (&self.cache_buf.gate_s as *const u64) as *mut c_void,
            (&gate_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&self.cache_buf.up_w as *const u64) as *mut c_void,
            (&self.cache_buf.up_s as *const u64) as *mut c_void,
            (&up_scale as *const u64) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&mut n512 as *mut i32) as *mut c_void,
            (&mut k2048 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut ys512 as *mut i32) as *mut c_void,
            (&mut xs0 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_slots, (64, topk as u32, 1), (256, 1, 1), 0, &mut gu)?;
        let mut nh_i = hidden as i32;
        let mut hc_i = self.cfg.hc_count as i32;
        let mut k512 = 512i32;
        let mut xs512 = 512i32;
        let mut da_args = [
            (&self.cache_buf.down_w as *const u64) as *mut c_void,
            (&self.cache_buf.down_s as *const u64) as *mut c_void,
            (&down_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&topk_ptr as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&self.sc.shared_down as *const u64) as *mut c_void,
            (&self.sc.shared_gate_logit as *const u64) as *mut c_void,
            (&hidden_out as *const u64) as *mut c_void,
            (&hyper_in as *const u64) as *mut c_void,
            (&self.sc.inj_w as *const u64) as *mut c_void,
            (&mut hc_i as *mut i32) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut k512 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut xs512 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.moe_down_accum, (((hidden as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut da_args)?;
        Ok(())
    }

    fn moe_forward(&self, layer_idx: usize, layer: &LayerWeights, hyper_in: CuDevicePtr, hidden_out: CuDevicePtr) -> Result<(), String> {
        if self.moe_graphs.get(layer_idx).and_then(|g| *g).is_some() {
            return self.moe_forward_graph(layer_idx, layer, hyper_in, hidden_out);
        }
        let x = self.sc.mixed;
        let hidden = self.cfg.hidden_size;
        let topk = self.cfg.num_experts_per_tok;
        let inter = self.cfg.shared_expert_intermediate_size;

        let zero_mat = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.gemv_multi4(
            x,
            [
                (&layer.router_w, self.sc.router_logits),
                (&layer.shared.gate_scalar, self.sc.shared_gate_logit),
                (&zero_mat, self.sc.shared_gate_logit),
                (&zero_mat, self.sc.shared_gate_logit),
            ],
            2048,
        )?;
        self.ctx.record_event(self.router_event)?;
        // Queue shared-expert work before waiting for router logits so the GPU stays busy.
        let wg = layer.shared.gate.qw;
        let sg = layer.shared.gate.sc;
        let mut gg = layer.shared.gate.gscale;
        let wu_s = layer.shared.up.qw;
        let su_s = layer.shared.up.sc;
        let mut gu_s = layer.shared.up.gscale;
        let mut n_inter = inter as i32;
        let mut k_h = hidden as i32;
        let mut gu_args = [
            (&wg as *const u64) as *mut c_void,
            (&sg as *const u64) as *mut c_void,
            (&mut gg as *mut f32) as *mut c_void,
            (&wu_s as *const u64) as *mut c_void,
            (&su_s as *const u64) as *mut c_void,
            (&mut gu_s as *mut f32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&self.sc.shared_act as *const u64) as *mut c_void,
            (&mut n_inter as *mut i32) as *mut c_void,
            (&mut k_h as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_shared, (((inter as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut gu_args)?;
        self.gemv(self.sc.shared_act, &layer.shared.down, self.sc.shared_down)?;
        while !self.ctx.event_query(self.router_event)? {
            std::hint::spin_loop();
        }
        let mut rbuf = [0u8; 512];
        self.ctx.dtoh_sync(&mut rbuf, self.sc.router_logits)?;
        let n_exp = self.cfg.num_experts;
        let mut probs = [0f32; 256];
        let mut max_l = -f32::INFINITY;
        for i in 0..n_exp {
            let b = u16::from_le_bytes([rbuf[i * 2], rbuf[i * 2 + 1]]);
            let v = bf16_bits_to_f32(b);
            probs[i] = v;
            if v > max_l {
                max_l = v;
            }
        }
        let mut sum_e = 0f32;
        for p in probs.iter_mut().take(n_exp) {
            *p = (*p - max_l).exp();
            sum_e += *p;
        }
        for p in probs.iter_mut().take(n_exp) {
            *p /= sum_e;
        }
        let mut used = [false; 256];
        let mut ids = [0usize; 8];
        let mut weights = [0f32; 8];
        let mut wsum = 0f32;
        for s in 0..topk {
            let mut best = 0usize;
            let mut best_p = -1.0f32;
            for i in 0..n_exp {
                if !used[i] && probs[i] > best_p {
                    best_p = probs[i];
                    best = i;
                }
            }
            used[best] = true;
            ids[s] = best;
            weights[s] = best_p;
            wsum += best_p;
        }
        if self.cfg.norm_topk_prob {
            for w in weights.iter_mut().take(topk) {
                *w /= wsum;
            }
        }
        for w in weights.iter_mut().take(topk) {
            *w = bf16_bits_to_f32(f32_to_bf16_bits(*w));
        }

        let mut slots = [0i32; 8];
        let mut misses: Vec<(usize, ExpertSpec)> = Vec::new();
        {
            let mut state = self.cache_state.borrow_mut();
            for s in 0..topk {
                let e = layer.experts[ids[s]];
                let (slot, is_miss) = state.acquire(layer_idx as u8, ids[s] as u16);
                slots[s] = slot as i32;
                if is_miss {
                    misses.push((slot, e));
                }
            }
        }

        let mut gs = [0f32; 24];
        for s in 0..topk {
            let g = layer.expert_gscales[ids[s]];
            gs[s] = g[0];
            gs[8 + s] = g[1];
            gs[16 + s] = g[2];
        }
        let mut meta = [0u8; 160];
        for s in 0..topk {
            meta[s * 4..s * 4 + 4].copy_from_slice(&slots[s].to_le_bytes());
            meta[32 + s * 4..32 + s * 4 + 4].copy_from_slice(&gs[s].to_le_bytes());
            meta[64 + s * 4..64 + s * 4 + 4].copy_from_slice(&gs[8 + s].to_le_bytes());
            meta[96 + s * 4..96 + s * 4 + 4].copy_from_slice(&gs[16 + s].to_le_bytes());
            meta[128 + s * 4..128 + s * 4 + 4].copy_from_slice(&weights[s].to_le_bytes());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(meta.as_ptr(), self.h_meta, 160);
            self.ctx.htod_async_raw(self.sc.moe_meta, self.h_meta, 160)?;
        }


        self.load_expert_batch_into(&self.cache_buf, &misses)?;

        let slots_i = topk as i32;
        let meta = self.sc.moe_meta;
        let slot_ptr = meta;
        let gate_scale = meta + 32;
        let up_scale = meta + 64;
        let down_scale = meta + 96;
        let topk_ptr = meta + 128;
        let mut w_stride = 524288i32;
        let mut s_stride = 65536i32;
        let mut n512 = 512i32;
        let mut k2048 = 2048i32;
        let mut ys512 = 512i32;
        let mut xs0 = 0i32;
        let mut n_slots = slots_i;
        let mut gu = [
            (&self.cache_buf.gate_w as *const u64) as *mut c_void,
            (&self.cache_buf.gate_s as *const u64) as *mut c_void,
            (&gate_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&self.cache_buf.up_w as *const u64) as *mut c_void,
            (&self.cache_buf.up_s as *const u64) as *mut c_void,
            (&up_scale as *const u64) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&mut n512 as *mut i32) as *mut c_void,
            (&mut k2048 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut ys512 as *mut i32) as *mut c_void,
            (&mut xs0 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_slots, (64, topk as u32, 1), (256, 1, 1), 0, &mut gu)?;
        let mut nh_i = hidden as i32;
        let mut hc_i = self.cfg.hc_count as i32;
        let mut k512 = 512i32;
        let mut xs512 = 512i32;
        let mut da_args = [
            (&self.cache_buf.down_w as *const u64) as *mut c_void,
            (&self.cache_buf.down_s as *const u64) as *mut c_void,
            (&down_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&topk_ptr as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&self.sc.shared_down as *const u64) as *mut c_void,
            (&self.sc.shared_gate_logit as *const u64) as *mut c_void,
            (&hidden_out as *const u64) as *mut c_void,
            (&hyper_in as *const u64) as *mut c_void,
            (&self.sc.inj_w as *const u64) as *mut c_void,
            (&mut hc_i as *mut i32) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut k512 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut xs512 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.moe_down_accum, (((hidden as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut da_args)?;
        Ok(())
    }

    pub fn reset(&self) -> Result<(), String> {
        for c in &self.linear_cache {
            if let Some(c) = c {
                self.ctx.zero_async(c.conv_state, 3 * 8192 * 2)?;
                self.ctx.zero_async(
                    c.delta_state,
                    self.cfg.linear_num_value_heads
                        * self.cfg.linear_key_head_dim
                        * self.cfg.linear_value_head_dim
                        * 4,
                )?;
            }
        }
        for p in &self.ple_states {
            if let Some(p) = p {
                self.ctx.zero_async(*p, 9 * self.cfg.hc_hidden() * 2)?;
            }
        }
        self.ctx.sync()?;
        if let Some(mtp) = self.mtp.as_ref() {
            spec::reset_mtp_cache(mtp);
        }
        self.pos.set(0);
        let eos = self.cfg.eos_token;
        *self.ple_prev.borrow_mut() = [eos, eos];
        Ok(())
    }

    pub fn forward_step(&self, token_id: i32) -> Result<(), String> {
        self.forward_step_opts(token_id, true)
    }

    pub fn forward_step_opts(&self, token_id: i32, want_logits: bool) -> Result<(), String> {
        let pos = self.pos.get();
        if pos >= self.max_ctx {
            return Err(format!("context length {} exceeded max_ctx {}", pos, self.max_ctx));
        }
        let hidden = self.cfg.hidden_size;
        let mut id_i = token_id;
        let mut h_i = hidden as i32;
        let mut rep_i = self.cfg.hc_count as i32;
        let emb_w = self.embed.qw;
        let emb_s = self.embed.sc;
        let mut emb_gs = self.embed.gscale;
        let mut emb_args = [
            (&emb_w as *const u64) as *mut c_void,
            (&emb_s as *const u64) as *mut c_void,
            (&mut emb_gs as *mut f32) as *mut c_void,
            (&self.sc.hidden_a as *const u64) as *mut c_void,
            (&mut id_i as *mut i32) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut rep_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.emb_lookup_nvfp4, (((hidden as u32) + 255) / 256, 1, 1), (256, 1, 1), 0, &mut emb_args)?;

        let mut cur = self.sc.hidden_a;
        let mut other = self.sc.hidden_b;
        for i in 0..self.cfg.num_hidden_layers {
            let layer = &self.layers[i];
            if layer.ple.is_some() {
                self.ple_forward(i, layer, token_id, cur, other, pos & 63)?;
                std::mem::swap(&mut cur, &mut other);
            }
            let merged_linear = if layer.kind == LayerKind::LinearAttention {
                self.linear_layer_graphs.get(i).and_then(|g| *g)
            } else {
                None
            };
            if let Some(g) = merged_linear {
                self.ctx.launch_graph(g)?;
            } else {
                if let Some(g) = self.hc_attn_graphs[i] {
                    self.ctx.launch_graph(g)?;
                } else {
                    self.hc_mix_forward(&layer.attn_hc, cur, self.sc.mixed, true)?;
                }
                match layer.kind {
                    LayerKind::LinearAttention => {
                        if let Some(Some(g)) = self.linear_graphs.get(i) {
                            self.ctx.launch_graph(*g)?;
                        } else {
                            let la = layer.linear.as_ref().ok_or("missing linear attn weights")?;
                            self.linear_attn_forward(i, la, cur, other)?;
                        }
                    }
                    LayerKind::FullAttention => {
                        let fa = layer.full.as_ref().ok_or("missing full attn weights")?;
                        self.full_attn_forward(i, fa, pos, cur, other)?;
                    }
                }
            }
            std::mem::swap(&mut cur, &mut other);

            if merged_linear.is_none() {
                if let Some(g) = self.hc_mlp_graphs[i] {
                    self.ctx.launch_graph(g)?;
                } else {
                    self.hc_mix_forward(&layer.mlp_hc, cur, self.sc.mixed, true)?;
                }
            }
            self.moe_forward(i, layer, cur, other)?;
            std::mem::swap(&mut cur, &mut other);
        }
        self.ctx.dtod_async(
            self.aux_hist + (pos * self.cfg.hc_hidden() * 2) as u64,
            cur,
            self.cfg.hc_hidden() * 2,
        )?;
        if let Some(g) = self.mixer_graph {
            self.ctx.launch_graph(g)?;
        } else {
            self.hc_mix_forward(&self.mixer, cur, self.sc.final_h, false)?;
        }
        if want_logits {
            self.gemv(self.sc.final_h, &self.lm_head, self.sc.logits)?;
        }
        if self.layers.iter().any(|l| l.ple.is_some()) {
            let mut prev = self.ple_prev.borrow_mut();
            *prev = [prev[1], token_id];
        }
        self.pos.set(pos + 1);
        Ok(())
    }

    pub fn copy_logits_f32(&self) -> Result<Vec<f32>, String> {
        let vocab = self.cfg.vocab_size;
        let bytes = unsafe { std::slice::from_raw_parts_mut(self.h_logits, vocab * 2) };
        self.ctx.dtoh_sync(bytes, self.sc.logits)?;
        let mut out = Vec::with_capacity(vocab);
        for i in 0..vocab {
            let b = u16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]);
            out.push(bf16_bits_to_f32(b));
        }
        Ok(out)
    }

    pub fn sample_next(&self, temperature: f32, top_k: usize, top_p: f32) -> Result<i32, String> {
        let vocab = self.cfg.vocab_size;
        if vocab == 1 {
            return Ok(0);
        }
        if temperature <= 0.0 {
            let logits = self.sc.logits;
            let vptr = self.argmax_buf;
            let iptr = self.argmax_buf + 512;
            let mut nv = vocab as i32;
            let mut args = [
                (&logits as *const u64) as *mut c_void,
                (&vptr as *const u64) as *mut c_void,
                (&iptr as *const u64) as *mut c_void,
                (&mut nv as *mut i32) as *mut c_void,
            ];
            const NBLK: usize = 128;
            self.launch(self.k.argmax_partial, (NBLK as u32, 1, 1), (256, 1, 1), 0, &mut args)?;
            let out = unsafe { std::slice::from_raw_parts_mut(self.h_argmax, 1024) };
            self.ctx.dtoh_sync(out, self.argmax_buf)?;
            let mut best = 0usize;
            let mut best_v = f32::NEG_INFINITY;
            for i in 0..NBLK {
                let v = f32::from_le_bytes([out[i * 4], out[i * 4 + 1], out[i * 4 + 2], out[i * 4 + 3]]);
                let idx = i32::from_le_bytes([
                    out[512 + i * 4],
                    out[512 + i * 4 + 1],
                    out[512 + i * 4 + 2],
                    out[512 + i * 4 + 3],
                ]) as usize;
                if v > best_v || (v == best_v && idx < best) {
                    best_v = v;
                    best = idx;
                }
            }
            return Ok(best as i32);
        }
        if top_k > 0
            && top_k <= 64
            && vocab <= 262144
        {
            let nk = top_k.min(vocab);
            let logits = self.sc.logits;
            let vptr = self.argmax_buf;
            let iptr = self.argmax_buf + 256;
            let mut nv = vocab as i32;
            let mut nk_i = nk as i32;
            let mut temp = temperature;
            let mut args = [
                (&logits as *const u64) as *mut c_void,
                (&vptr as *const u64) as *mut c_void,
                (&iptr as *const u64) as *mut c_void,
                (&mut nv as *mut i32) as *mut c_void,
                (&mut nk_i as *mut i32) as *mut c_void,
                (&mut temp as *mut f32) as *mut c_void,
            ];
            self.launch(self.k.topk_sample, (1, 1, 1), (256, 1, 1), 0, &mut args)?;
            let out = unsafe { std::slice::from_raw_parts_mut(self.h_argmax, 512) };
            self.ctx.dtoh_sync(out, self.argmax_buf)?;
            let mut cand = Vec::with_capacity(nk);
            for i in 0..nk {
                let v = f32::from_le_bytes([out[i * 4], out[i * 4 + 1], out[i * 4 + 2], out[i * 4 + 3]]);
                let idx = i32::from_le_bytes([
                    out[256 + i * 4],
                    out[256 + i * 4 + 1],
                    out[256 + i * 4 + 2],
                    out[256 + i * 4 + 3],
                ]);
                if idx < 0 || idx as usize >= vocab {
                    break;
                }
                cand.push((v, idx as usize));
            }
            if !cand.is_empty() {
                return Ok(self.finish_sampling(cand, top_k, top_p));
            }
        }
        let bytes = unsafe { std::slice::from_raw_parts_mut(self.h_logits, vocab * 2) };
        self.ctx.dtoh_sync(bytes, self.sc.logits)?;
        let mut cand: Vec<(f32, usize)> = Vec::with_capacity(vocab);
        for i in 0..vocab {
            let b = u16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]);
            let v = bf16_bits_to_f32(b) / temperature;
            if v.is_finite() {
                cand.push((v, i));
            }
        }
        cand.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal).then(a.1.cmp(&b.1)));
        if top_k > 0 && top_k < cand.len() {
            cand.truncate(top_k);
        }
        if cand.is_empty() {
            return Ok(0);
        }
        Ok(self.finish_sampling(cand, top_k, top_p))
    }

    fn finish_sampling(&self, mut cand: Vec<(f32, usize)>, top_k: usize, top_p: f32) -> i32 {
        if top_k > 0 && top_k < cand.len() {
            cand.truncate(top_k);
        }
        let max_v = cand[0].0;
        let mut sum = 0f64;
        for c in cand.iter_mut() {
            c.0 = (c.0 - max_v).exp() as f32;
            sum += c.0 as f64;
        }
        let mut keep = cand.len();
        if top_p < 1.0 {
            let mut acc = 0f64;
            for (i, c) in cand.iter().enumerate() {
                acc += c.0 as f64 / sum;
                if acc >= top_p as f64 {
                    keep = i + 1;
                    break;
                }
            }
        }
        let mut total = 0f64;
        for c in cand.iter().take(keep) {
            total += c.0 as f64;
        }
        let mut r = self.rng_state.get();
        r ^= r >> 12;
        r ^= r << 25;
        r ^= r >> 27;
        self.rng_state.set(r);
        let u = ((r.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64) / ((1u64 << 53) as f64);
        let mut acc = 0f64;
        let target = u * total;
        let mut chosen = cand[0].1;
        for c in cand.iter().take(keep) {
            acc += c.0 as f64;
            if acc >= target {
                chosen = c.1;
                break;
            }
        }
        chosen as i32
    }

    pub fn is_eos(&self, tok: i32) -> bool {
        if self.cfg.eos_token_ids.contains(&tok) {
            return true;
        }
        tok == self.cfg.eos_token
    }

    pub fn pos(&self) -> usize {
        self.pos.get()
    }

    pub fn stats(&self) -> Qwen4Stats {
        let cs = self.cache_state.borrow();
        let rc = self.ram_cache.borrow();
        Qwen4Stats {
            vram_slots: cs.n_slots,
            ram_slots_used: rc.used,
            ram_slots_cap: rc.cap,
            vram_hits: cs.hits,
            vram_misses: cs.misses,
            ram_hits: rc.hits,
            disk_reads: rc.disk_reads,
            ram_copy_ms: rc.copy_ns as f64 / 1e6,
            io_ms: rc.io_ns as f64 / 1e6,
            htod_ms: rc.htod_ns as f64 / 1e6,
            miss_events: rc.miss_events,
        }
    }

    pub fn prewarm_ram_experts(&self) -> Result<(usize, f32), String> {
        let cap = self.ram_cache.borrow().cap;
        if cap == 0 {
            return Ok((0, 0.0));
        }
        let t0 = std::time::Instant::now();
        let mut loaded = 0usize;
        let mut pending: Vec<(usize, usize, ExpertSpec)> = Vec::with_capacity(48);
        let flush = |pending: &mut Vec<(usize, usize, ExpertSpec)>, loaded: &mut usize| -> Result<(), String> {
            if pending.is_empty() {
                return Ok(());
            }
            let mut jobs = Vec::with_capacity(pending.len() * 6);
            let mut remaining = vec![0u8; pending.len()];
            for (mi, (_li, _ei, spec)) in pending.iter().enumerate() {
                let base = self.h_exp_stage.wrapping_add(mi * EXPERT_BYTES) as usize;
                Self::push_expert_jobs(&mut jobs, &mut remaining, mi, base, spec);
            }
            self.io_pool.read_batch_with(&jobs, |mi| {
                remaining[mi] -= 1;
                if remaining[mi] == 0 {
                    let (li, ei, _spec) = pending[mi];
                    let base = self.h_exp_stage.wrapping_add(mi * EXPERT_BYTES);
                    let slice = unsafe { std::slice::from_raw_parts(base, EXPERT_BYTES) };
                    self.ram_cache.borrow_mut().insert(li, ei, slice);
                    *loaded += 1;
                }
                Ok(())
            })?;
            pending.clear();
            Ok(())
        };
        for (li, layer) in self.layers.iter().enumerate() {
            for (ei, spec) in layer.experts.iter().enumerate() {
                if self.ram_cache.borrow().used >= cap {
                    break;
                }
                if self.ram_cache.borrow().get(li, ei).is_some() {
                    continue;
                }
                pending.push((li, ei, *spec));
                if pending.len() == 48 {
                    flush(&mut pending, &mut loaded)?;
                }
            }
        }
        flush(&mut pending, &mut loaded)?;
        Ok((loaded, t0.elapsed().as_secs_f32()))
    }

    pub fn prefill_tokens(&self, ids: &[i32]) -> Result<(), String> {
        if ids.is_empty() {
            return Ok(());
        }
        let batch_max = batch::MAX_BATCH;
        let bulk_end = ids.len().saturating_sub(1);
        let mut i = 0usize;
        while i < bulk_end {
            let end = (i + batch_max).min(bulk_end);
            let chunk = &ids[i..end];
            let pos0 = self.pos.get();
            let _ = self.target_verify_batch(chunk, pos0)?;
            self.target_commit(pos0, chunk.len(), chunk)?;
            i = end;
        }
        self.forward_step_opts(ids[ids.len() - 1], true)?;
        Ok(())
    }
}

impl Drop for Qwen4Engine {
    fn drop(&mut self) {
        let _ = self.ctx.sync();
        for &p in &self.allocs {
            self.ctx.free(p);
        }
        self.ctx.free_pinned(self.h_logits);
        self.ctx.free_pinned(self.h_meta);
        self.ctx.free_pinned(self.h_argmax);
        self.batch.release(&self.ctx);
        if let Some(mtp) = self.mtp.as_ref() {
            if let Some(g) = mtp.draft_graph.borrow_mut().take() {
                self.ctx.destroy_graph(g);
            }
            if let Some(g) = mtp.draft2_graph.borrow_mut().take() {
                self.ctx.destroy_graph(g);
            }
            self.ctx.free_pinned(mtp.h_params);
        }
        self.ctx.free_pinned(self.route_host);
        self.ctx.free_pinned(self.sample_host);
        self.ctx.free_pinned(self.h_ple_embed);
        for g in self.hc_attn_graphs.iter().flatten() {
            self.ctx.destroy_graph(*g);
        }
        for g in self.hc_mlp_graphs.iter().flatten() {
            self.ctx.destroy_graph(*g);
        }
        for g in self.linear_graphs.iter().flatten() {
            self.ctx.destroy_graph(*g);
        }
        for g in self.linear_layer_graphs.iter().flatten() {
            self.ctx.destroy_graph(*g);
        }
        if let Some(g) = self.mixer_graph {
            self.ctx.destroy_graph(g);
        }
        for g in self.moe_graphs.iter().flatten() {
            self.ctx.destroy_graph(*g);
        }
        self.io_pool.stop();
        self.ctx.free_pinned(self.h_exp_stage);
        self.ctx.free_pinned(self.h_slot_map);
        self.ctx.free_pinned(self.moe_status_host);
        self.ctx.destroy_event(self.router_event);
        self.ctx.unload_module(self.module);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bf16_roundtrip_matches_truncation_rounding() {
        for v in [0.0f32, 1.0, -2.5, 0.1, 3.1415927] {
            let b = f32_to_bf16_bits(v);
            let r = bf16_bits_to_f32(b);
            assert!((r - v).abs() <= v.abs() * 0.01 + 1e-6);
            assert_eq!(f32_to_bf16_bits(r), b);
        }
    }

    #[test]
    fn expert_cache_lru_evicts_oldest() {
        let mut st = ExpertCacheState::new(2);
        let (s0, m0) = st.acquire(0, 1);
        assert!(m0);
        // touch (0,1) so (0,2) is oldest
        let (s1, m1) = st.acquire(0, 2);
        assert!(m1);
        let (s1b, m1b) = st.acquire(0, 1);
        assert!(!m1b);
        assert_eq!(s0, s1b);
        let (s2, m2) = st.acquire(0, 3);
        assert!(m2);
        assert_eq!(s2, s1);
        // (0,1) must still be cached; (0,2) evicted
        assert!(!st.acquire(0, 1).1);
        assert!(st.acquire(0, 2).1);
        assert_eq!(st.hits, 2);
        assert_eq!(st.misses, 4);
    }

    #[test]
    fn expert_cache_touch_refresh_and_eviction() {
        let mut st = ExpertCacheState::new(2);
        let (s0, m0, ev0) = st.acquire_full(0, 1);
        assert!(m0 && ev0.is_none());
        let (_s1, m1) = st.acquire(0, 2);
        assert!(m1);
        st.refresh(0, 1);
        assert_eq!((st.hits, st.misses), (0, 2));
        st.touch(0, 2);
        assert_eq!((st.hits, st.misses), (1, 2));
        let (s2, m2, ev2) = st.acquire_full(0, 3);
        assert!(m2);
        assert_eq!(s2, s0);
        assert_eq!(ev2, Some((0, 1)));
        assert_eq!((st.hits, st.misses), (1, 3));
    }

    #[test]
    fn ngram_ids_shift_and_eos_rules() {
        let eos = 248044i32;
        let mult = [3i64, 5, 7];
        let vocab = [11i64; 16];
        let offsets = [0i64, 11, 22, 33, 44, 55, 66, 77, 88, 99, 110, 121, 132, 143, 154, 165];
        // prev = [10, 20], cur = 30: no eos -> ngram2 uses (30,20), ngram3 uses (30,20,10)
        let ids = ngram_head_ids(eos, 3, 8, [10, 20], 30, &mult, &vocab, &offsets);
        let m2 = (30i64.wrapping_mul(3)) ^ (20i64.wrapping_mul(5));
        let m3 = m2 ^ (10i64.wrapping_mul(7));
        for h in 0..8 {
            assert_eq!(ids[h], (offsets[h] + m2.rem_euclid(11)) as usize);
            assert_eq!(ids[8 + h], (offsets[8 + h] + m3.rem_euclid(11)) as usize);
        }
        // prev[1] was eos: shift1 invalid -> shift1=eos, shift2 forced eos too (segment start 2)
        let ids_eos = ngram_head_ids(eos, 3, 8, [10, eos], 30, &mult, &vocab, &offsets);
        let m2e = (30i64.wrapping_mul(3)) ^ ((eos as i64).wrapping_mul(5));
        assert_eq!(ids_eos[0], (offsets[0] + m2e.rem_euclid(11)) as usize);
        // current token is eos: shift0 still cur, shift1/2 still see previous tokens (segment excludes current)
        let ids_cureos = ngram_head_ids(eos, 3, 8, [10, 20], eos, &mult, &vocab, &offsets);
        let m2c = ((eos as i64).wrapping_mul(3)) ^ (20i64.wrapping_mul(5));
        assert_eq!(ids_cureos[0], (offsets[0] + m2c.rem_euclid(11)) as usize);
    }
}
