use std::cell::Cell;

use crate::cuda::{CuDevicePtr, CuFunction, CuGraphExec, CuModule, CudaContext};
use crate::gguf::{GgmlType, GgufFile};
use crate::gpu_lock::GpuLease;
use crate::lora::{LoraAdapter, LoraProjection};
use crate::KERNELS_CU;

pub const MAX_LORA_RANK: usize = 128;
pub const MAX_PREFILL_M: usize = 256;

const H_POS_SLOTS: usize = 64;
const H_EMBED_SLOTS: usize = 16;
const H_EMBED_MAX_TOK: usize = 8;
const H_READ_TOK_MAX: usize = 16;
const H_PREFILL_SLOTS: usize = 64;
const H_OFF_POS: usize = 0;
const H_OFF_EMBED: usize = H_OFF_POS + H_POS_SLOTS * 4;
const H_OFF_READ_TOK: usize = H_OFF_EMBED + H_EMBED_SLOTS * H_EMBED_MAX_TOK * 4;
const H_OFF_PREFILL_IDS: usize = H_OFF_READ_TOK + H_READ_TOK_MAX * 4 + 192;
const H_OFF_TOK_LANG: usize = H_OFF_PREFILL_IDS + H_PREFILL_SLOTS * MAX_PREFILL_M * 4;
const H_OFF_P_TOK_LANG: usize = H_OFF_TOK_LANG + H_EMBED_SLOTS * H_EMBED_MAX_TOK * 4;
const H_IO_BYTES: usize = H_OFF_P_TOK_LANG + H_PREFILL_SLOTS * MAX_PREFILL_M * 4;

pub const N_LAYERS: usize = 36;
pub const H: usize = 2560;
pub const FFN: usize = 10240;
pub const N_HEADS: usize = 16;
pub const N_KV_HEADS: usize = 4;
pub const HEAD_DIM: usize = 256;
pub const Q_DIM: usize = N_HEADS * HEAD_DIM;       // 4096
pub const KV_DIM: usize = N_KV_HEADS * HEAD_DIM;   // 1024
pub const QKV_DIM: usize = Q_DIM + 2 * KV_DIM;     // 6144
pub const VOCAB: usize = 131072;
pub const SLIDING_WINDOW: usize = 512;
pub const EPS: f32 = 1e-6;
pub const TARGET_DSPARK_LAYERS: [usize; 5] = [3, 11, 19, 26, 34];
pub const LANG_EARLY_END: usize = 12;
pub const CORE_END: usize = 20;

pub struct QuantTensor {
    pub ptr: CuDevicePtr,
    pub mma_qs: CuDevicePtr,
    pub mma_hdr: CuDevicePtr,
    pub ggml_type: GgmlType,
    pub n_out: usize,
    pub k_in: usize,
}

pub struct LayerWeights {
    pub attn_norm: CuDevicePtr,
    pub attn_qkv: QuantTensor,
    pub attn_gate: QuantTensor, // BF16 or quantized [16, 2560]
    pub attn_out: QuantTensor,
    pub ffn_norm: CuDevicePtr,
    pub ffn_gate: QuantTensor,
    pub ffn_up: QuantTensor,
    pub ffn_down: QuantTensor,
    pub is_sliding: bool,
    pub rope_dim: i32,
    pub rope_theta: f32,
    pub k_cache: CuDevicePtr,
    pub v_cache: CuDevicePtr,
    pub cache_cap: usize,
}

pub struct Kernels {
    pub embd_lookup_bf16: CuFunction,
    pub copy_embd_next_bf16: CuFunction,
    pub rmsnorm_quant_q8_1: CuFunction,
    pub res_add_rmsnorm_quant_q8_1: CuFunction,
    pub gate_proj_sigmoid_bf16: CuFunction,
    pub sigmoid_inplace_f32: CuFunction,
    pub rope_kv_write_f16: CuFunction,
    pub attn_gqa_gated_quant_q8_1: CuFunction,
    pub attn_splitk_part: CuFunction,
    pub attn_splitk_merge: CuFunction,
    pub fused_ffn_q4k_m1: CuFunction,
    pub fused_ffn_q4k_m4: CuFunction,
    pub fused_ffn_q4k_m8: CuFunction,
    pub geglu_tanh_quant_q8_1: CuFunction,
    pub residual_add_f32: CuFunction,
    pub copy_layer_inp: CuFunction,
    pub argmax_s1: CuFunction,
    pub argmax_s1_mapped: CuFunction,
    pub argmax_s2: CuFunction,
    pub inc_pos: CuFunction,
    pub q4k_m1: CuFunction,
    pub q4k_m2: CuFunction,
    pub q4k_m4: CuFunction,
    pub q4k_m8: CuFunction,
    pub q4k_mma_2t2w: CuFunction,
    pub q4k_mma_sk4: CuFunction,
    pub q4k_mma_sk8: CuFunction,
    pub q4k_batch_mma: CuFunction,
    pub repack_q4k_mma: CuFunction,
    pub q6k_m1: CuFunction,
    pub q6k_m2: CuFunction,
    pub q6k_m4: CuFunction,
    pub q6k_m8: CuFunction,
    pub q6k_batch_mma: CuFunction,
    pub repack_q6k_mma: CuFunction,
    pub q80_m1: CuFunction,
    pub q80_m2: CuFunction,
    pub q80_m4: CuFunction,
    pub q80_m8: CuFunction,
    pub q80_m8_subset_2t: CuFunction,
    pub q80_mma_sk8: CuFunction,
    pub q80_batch_mma: CuFunction,
    pub repack_q80_mma: CuFunction,
    pub q40_m1: CuFunction,
    pub q40_m2: CuFunction,
    pub q40_m4: CuFunction,
    pub q40_m8: CuFunction,
    pub q40_mma_sk8: CuFunction,
    pub repack_q40_mma: CuFunction,
    pub lora_a_f32: CuFunction,
    pub lora_a_q81: CuFunction,
    pub lora_b_add: CuFunction,
    pub lora_b_add_routed: CuFunction,
}

pub struct SparkTargetEngine {
    pub ctx: CudaContext,
    pub module: CuModule,
    pub k: Kernels,
    pub token_embd: CuDevicePtr,
    pub output_norm: CuDevicePtr,
    pub output_weight: QuantTensor,
    pub layers: Vec<LayerWeights>,
    pub max_ctx: usize,
    pub max_m: usize,
    // scratch buffers
    pub d_ids: CuDevicePtr,
    pub d_pos: CuDevicePtr,
    pub d_x: CuDevicePtr,
    pub d_xq8: CuDevicePtr,
    pub d_qkv: CuDevicePtr,
    pub d_gate: CuDevicePtr,
    pub d_ao_q8: CuDevicePtr,
    pub d_ao: CuDevicePtr,
    pub d_fg: CuDevicePtr,
    pub d_fu: CuDevicePtr,
    pub d_fq8: CuDevicePtr,
    pub d_fd: CuDevicePtr,
    pub d_logits: CuDevicePtr,
    pub d_part_val: CuDevicePtr,
    pub d_part_idx: CuDevicePtr,
    pub d_out_tok: CuDevicePtr,
    pub d_layer_inp: CuDevicePtr, // [max_m, 5 * H]
    pub d_attn_pacc: CuDevicePtr, // [max_m, 16, 8, 256]
    pub d_attn_pm: CuDevicePtr,   // [max_m, 16, 8]
    pub d_attn_pl: CuDevicePtr,   // [max_m, 16, 8]
    pub d_norm_f32: CuDevicePtr,  // [max_m, H]
    pub d_lora_tmp: CuDevicePtr,  // [max_m, lora_tmp_rank]
    pub lora_tmp_rank: usize,
    // big-M prefill scratch ([MAX_PREFILL_M, ...])
    pub d_p_ids: CuDevicePtr,
    pub d_p_x: CuDevicePtr,
    pub d_p_xq8: CuDevicePtr,
    pub d_p_qkv: CuDevicePtr,
    pub d_p_gate: CuDevicePtr,
    pub d_p_ao_q8: CuDevicePtr,
    pub d_p_ao: CuDevicePtr,
    pub d_p_fg: CuDevicePtr,
    pub d_p_fu: CuDevicePtr,
    pub d_p_fq8: CuDevicePtr,
    pub d_p_fd: CuDevicePtr,
    pub d_p_norm: CuDevicePtr,
    pub d_p_layer_inp: CuDevicePtr,
    pub d_p_lora_tmp: CuDevicePtr,
    pub p_lora_tmp_rank: usize,
    pub d_tok_lang: CuDevicePtr,
    pub d_p_tok_lang: CuDevicePtr,
    h_io: *mut u8,
    h_pos_slot: Cell<usize>,
    h_embed_slot: Cell<usize>,
    h_prefill_slot: Cell<usize>,
    h_lang_slot: Cell<usize>,
    h_p_lang_slot: Cell<usize>,
    pub graph_m1: Option<CuGraphExec>,
    pub graph_m1_cap: Option<CuGraphExec>,
    pub graph_m2: Option<CuGraphExec>,
    pub graph_m4: Option<CuGraphExec>,
    pub graph_m8: Option<CuGraphExec>,
    pub total_weight_bytes: usize,
    pub total_kv_bytes: usize,
    pub nv: Option<NvBackend>,
    _gpu_lock: GpuLease,
}

mod dispatch;
mod graph;
mod loader;
mod nvfp4;
mod pinned_io;
mod prefill;
mod probe;

pub use nvfp4::{NvBackend, NvKernels, NvLayer, NvMode, NvTensor};

impl Drop for SparkTargetEngine {
    fn drop(&mut self) {
        if let Some(g) = self.graph_m1.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m1_cap.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m2.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m4.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m8.take() { self.ctx.destroy_graph(g); }
        self.ctx.free_pinned(self.h_io);
        self.h_io = std::ptr::null_mut();
        self.ctx.free(self.token_embd);
        self.ctx.free(self.output_norm);
        self.ctx.free(self.output_weight.ptr);
        self.ctx.free(self.output_weight.mma_qs);
        self.ctx.free(self.output_weight.mma_hdr);
        if let Some(nv) = self.nv.take() {
            nv.free_all(&self.ctx);
        }
        for lw in &self.layers {
            self.ctx.free(lw.attn_norm);
            self.ctx.free(lw.attn_qkv.ptr);
            self.ctx.free(lw.attn_qkv.mma_qs);
            self.ctx.free(lw.attn_qkv.mma_hdr);
            self.ctx.free(lw.attn_gate.ptr);
            self.ctx.free(lw.attn_gate.mma_qs);
            self.ctx.free(lw.attn_gate.mma_hdr);
            self.ctx.free(lw.attn_out.ptr);
            self.ctx.free(lw.attn_out.mma_qs);
            self.ctx.free(lw.attn_out.mma_hdr);
            self.ctx.free(lw.ffn_norm);
            self.ctx.free(lw.ffn_gate.ptr);
            self.ctx.free(lw.ffn_gate.mma_qs);
            self.ctx.free(lw.ffn_gate.mma_hdr);
            self.ctx.free(lw.ffn_up.ptr);
            self.ctx.free(lw.ffn_up.mma_qs);
            self.ctx.free(lw.ffn_up.mma_hdr);
            self.ctx.free(lw.ffn_down.ptr);
            self.ctx.free(lw.ffn_down.mma_qs);
            self.ctx.free(lw.ffn_down.mma_hdr);
            self.ctx.free(lw.k_cache);
            self.ctx.free(lw.v_cache);
        }
        for p in [
            self.d_ids, self.d_pos, self.d_x, self.d_xq8, self.d_qkv, self.d_gate,
            self.d_ao_q8, self.d_ao, self.d_fg, self.d_fu, self.d_fq8, self.d_fd,
            self.d_logits, self.d_part_val, self.d_part_idx, self.d_out_tok, self.d_layer_inp,
            self.d_attn_pacc, self.d_attn_pm, self.d_attn_pl,
            self.d_norm_f32, self.d_lora_tmp,
            self.d_p_ids, self.d_p_x, self.d_p_xq8, self.d_p_qkv, self.d_p_gate,
            self.d_p_ao_q8, self.d_p_ao, self.d_p_fg, self.d_p_fu, self.d_p_fq8,
            self.d_p_fd, self.d_p_norm, self.d_p_layer_inp, self.d_p_lora_tmp,
            self.d_tok_lang, self.d_p_tok_lang,
        ] {
            self.ctx.free(p);
        }
        self.ctx.unload_module(self.module);
    }
}
