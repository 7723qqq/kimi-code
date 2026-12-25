use std::ffi::c_void;
use std::path::Path;

use crate::cuda::{CuDevicePtr, CuFunction, CuGraphExec, CuModule, CudaContext};
use crate::gguf::{GgmlType, GgufFile};
use crate::KERNELS_CU;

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
    pub attn_gate: CuDevicePtr, // BF16 [16, 2560]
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
    pub argmax_s2: CuFunction,
    pub inc_pos: CuFunction,
    pub q4k_m1: CuFunction,
    pub q4k_m2: CuFunction,
    pub q4k_m4: CuFunction,
    pub q4k_m8: CuFunction,
    pub q4k_mma_2t2w: CuFunction,
    pub q4k_mma_sk4: CuFunction,
    pub q4k_mma_sk8: CuFunction,
    pub repack_q4k_mma: CuFunction,
    pub q6k_m1: CuFunction,
    pub q6k_m2: CuFunction,
    pub q6k_m4: CuFunction,
    pub q6k_m8: CuFunction,
    pub q80_m1: CuFunction,
    pub q80_m2: CuFunction,
    pub q80_m4: CuFunction,
    pub q80_m8: CuFunction,
    pub q80_mma_sk8: CuFunction,
    pub repack_q80_mma: CuFunction,
    pub q40_m1: CuFunction,
    pub q40_m2: CuFunction,
    pub q40_m4: CuFunction,
    pub q40_m8: CuFunction,
    pub q40_mma_sk8: CuFunction,
    pub repack_q40_mma: CuFunction,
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
    pub graph_m1: Option<CuGraphExec>,
    pub graph_m1_cap: Option<CuGraphExec>,
    pub graph_m2: Option<CuGraphExec>,
    pub graph_m4: Option<CuGraphExec>,
    pub graph_m8: Option<CuGraphExec>,
    pub total_weight_bytes: usize,
    pub total_kv_bytes: usize,
}

impl SparkTargetEngine {
    pub fn load<P: AsRef<Path>>(gguf_path: P, max_ctx: usize) -> Result<Self, String> {
        let ctx = CudaContext::new(0)?;
        let module = ctx.compile_module(KERNELS_CU, "kernels.cu", "sm_89")?;
        let k = Kernels {
            embd_lookup_bf16: ctx.get_fn(module, "embd_lookup_bf16")?,
            copy_embd_next_bf16: ctx.get_fn(module, "copy_embd_next_bf16")?,
            rmsnorm_quant_q8_1: ctx.get_fn(module, "rmsnorm_quant_q8_1")?,
            res_add_rmsnorm_quant_q8_1: ctx.get_fn(module, "res_add_rmsnorm_quant_q8_1")?,
            gate_proj_sigmoid_bf16: ctx.get_fn(module, "gate_proj_sigmoid_bf16")?,
            rope_kv_write_f16: ctx.get_fn(module, "rope_kv_write_f16")?,
            attn_gqa_gated_quant_q8_1: ctx.get_fn(module, "attn_gqa_warp_gated_q8_1")?,
            attn_splitk_part: ctx.get_fn(module, "attn_gqa_splitk_part")?,
            attn_splitk_merge: ctx.get_fn(module, "attn_gqa_splitk_merge_q8_1")?,
            fused_ffn_q4k_m1: ctx.get_fn(module, "fused_ffn_q4k_m1")?,
            fused_ffn_q4k_m4: ctx.get_fn(module, "fused_ffn_q4k_m4")?,
            fused_ffn_q4k_m8: ctx.get_fn(module, "fused_ffn_q4k_m8")?,
            geglu_tanh_quant_q8_1: ctx.get_fn(module, "geglu_tanh_quant_q8_1")?,
            residual_add_f32: ctx.get_fn(module, "residual_add_f32")?,
            copy_layer_inp: ctx.get_fn(module, "copy_layer_inp")?,
            argmax_s1: ctx.get_fn(module, "argmax_f32_stage1")?,
            argmax_s2: ctx.get_fn(module, "argmax_f32_stage2")?,
            inc_pos: ctx.get_fn(module, "inc_pos_scalar")?,
            q4k_m1: ctx.get_fn(module, "gemm_q4_k_m1")?,
            q4k_m2: ctx.get_fn(module, "gemm_q4_k_m2")?,
            q4k_m4: ctx.get_fn(module, "gemm_q4_k_m4")?,
            q4k_m8: ctx.get_fn(module, "gemm_q4_k_m8")?,
            q4k_mma_2t2w: ctx.get_fn(module, "gemm_q4_k_m8_mma_2t2w")?,
            q4k_mma_sk4: ctx.get_fn(module, "gemm_q4_k_m8_mma_sk4")?,
            q4k_mma_sk8: ctx.get_fn(module, "gemm_q4_k_m8_mma_sk8")?,
            repack_q4k_mma: ctx.get_fn(module, "repack_q4_k_to_mma")?,
            q6k_m1: ctx.get_fn(module, "gemm_q6_k_m1")?,
            q6k_m2: ctx.get_fn(module, "gemm_q6_k_m2")?,
            q6k_m4: ctx.get_fn(module, "gemm_q6_k_m4")?,
            q6k_m8: ctx.get_fn(module, "gemm_q6_k_m8_16t_opt")?,
            q80_m1: ctx.get_fn(module, "gemm_q8_0_m1")?,
            q80_m2: ctx.get_fn(module, "gemm_q8_0_m2")?,
            q80_m4: ctx.get_fn(module, "gemm_q8_0_m4")?,
            q80_m8: ctx.get_fn(module, "gemm_q8_0_m8_2t")?,
            q80_mma_sk8: ctx.get_fn(module, "gemm_q8_0_m8_mma_sk8")?,
            repack_q80_mma: ctx.get_fn(module, "repack_q8_0_to_mma")?,
            q40_m1: ctx.get_fn(module, "gemm_q4_0_m1")?,
            q40_m2: ctx.get_fn(module, "gemm_q4_0_m2")?,
            q40_m4: ctx.get_fn(module, "gemm_q4_0_m4")?,
            q40_m8: ctx.get_fn(module, "gemm_q4_0_m8_fast")?,
            q40_mma_sk8: ctx.get_fn(module, "gemm_q4_0_m8_mma_sk8")?,
            repack_q40_mma: ctx.get_fn(module, "repack_q4_0_to_mma")?,
        };

        let mut gguf = GgufFile::open(gguf_path)?;
        let mut total_w = 0usize;
        let repack_q4k_fn = k.repack_q4k_mma;
        let repack_q80_fn = k.repack_q80_mma;
        let mut upload_qt = |name: &str, do_repack: bool| -> Result<QuantTensor, String> {
            let (info, bytes) = gguf.read_tensor_bytes(name)?;
            let ptr = ctx.alloc(bytes.len())?;
            ctx.htod_async(ptr, &bytes)?;
            ctx.sync()?;
            total_w += bytes.len();
            let k_in = info.dims[0];
            let n_out = if info.dims.len() >= 2 { info.dims[1] } else { 1 };
            let (mut mma_qs, mut mma_hdr) = (0u64, 0u64);
            if do_repack && info.ggml_type == GgmlType::Q4K && n_out % 16 == 0 && k_in % 256 == 0 {
                let nsb = k_in / 256;
                let n_tiles = n_out / 16;
                mma_qs = ctx.alloc(n_tiles * nsb * 128 * 16)?;
                mma_hdr = ctx.alloc(n_tiles * nsb * 16 * 16)?;
                let total_u4 = (n_tiles * nsb * 128) as u32;
                let mut n_i = n_out as i32;
                let mut k_i = k_in as i32;
                ctx.launch(
                    repack_q4k_fn,
                    (total_u4.div_ceil(256), 1, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&ptr as *const u64) as *mut c_void,
                        (&mma_qs as *const u64) as *mut c_void,
                        (&mma_hdr as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                    ],
                )?;
                total_w += n_tiles * nsb * (128 + 16) * 16;
            } else if do_repack && info.ggml_type == GgmlType::Q8_0 && n_out < 50000 && n_out % 16 == 0 && k_in % 32 == 0 {
                let nb = k_in / 32;
                let n_tiles = n_out / 16;
                mma_qs = ctx.alloc(n_tiles * nb * 32 * 16)?;
                mma_hdr = ctx.alloc(n_tiles * nb * 16 * 2)?;
                let total = (n_tiles * nb * 32) as u32;
                let mut n_i = n_out as i32;
                let mut k_i = k_in as i32;
                ctx.launch(
                    repack_q80_fn,
                    (total.div_ceil(256), 1, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&ptr as *const u64) as *mut c_void,
                        (&mma_qs as *const u64) as *mut c_void,
                        (&mma_hdr as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                    ],
                )?;
                total_w += n_tiles * nb * (32 * 16 + 16 * 2);
            }
            Ok(QuantTensor { ptr, mma_qs, mma_hdr, ggml_type: info.ggml_type, n_out, k_in })
        };

        let token_embd = upload_qt("token_embd.weight", false)?.ptr;
        let output_norm = upload_qt("output_norm.weight", false)?.ptr;
        let output_weight = upload_qt("output.weight", true)?;

        let mut layers = Vec::with_capacity(N_LAYERS);
        let mut total_kv = 0usize;
        for l in 0..N_LAYERS {
            let attn_norm = upload_qt(&format!("blk.{l}.attn_norm.weight"), false)?.ptr;
            let attn_qkv = upload_qt(&format!("blk.{l}.attn_qkv.weight"), true)?;
            let attn_gate = upload_qt(&format!("blk.{l}.attn_gate.weight"), false)?.ptr;
            let attn_out = upload_qt(&format!("blk.{l}.attn_output.weight"), true)?;
            let ffn_norm = upload_qt(&format!("blk.{l}.ffn_norm.weight"), false)?.ptr;
            let ffn_gate = upload_qt(&format!("blk.{l}.ffn_gate.weight"), true)?;
            let ffn_up = upload_qt(&format!("blk.{l}.ffn_up.weight"), true)?;
            let ffn_down = upload_qt(&format!("blk.{l}.ffn_down.weight"), true)?;

            let is_sliding = (l % 4) != 3;
            let cache_cap = if is_sliding { 1024 } else { max_ctx };
            let kv_bytes = cache_cap * KV_DIM * 2;
            let k_cache = ctx.alloc(kv_bytes)?;
            let v_cache = ctx.alloc(kv_bytes)?;
            ctx.zero_async(k_cache, kv_bytes)?;
            ctx.zero_async(v_cache, kv_bytes)?;
            total_kv += kv_bytes * 2;

            layers.push(LayerWeights {
                attn_norm,
                attn_qkv,
                attn_gate,
                attn_out,
                ffn_norm,
                ffn_gate,
                ffn_up,
                ffn_down,
                is_sliding,
                rope_dim: if is_sliding { 256 } else { 64 },
                rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
                k_cache,
                v_cache,
                cache_cap,
            });
        }
        let max_m = 8usize;
        let d_ids = ctx.alloc(max_m * 4)?;
        let d_pos = ctx.alloc(4)?;
        let d_x = ctx.alloc(max_m * H * 4)?;
        let d_xq8 = ctx.alloc(max_m * (H / 32) * 40)?;
        let d_qkv = ctx.alloc(max_m * QKV_DIM * 4)?;
        let d_gate = ctx.alloc(max_m * N_HEADS * 4)?;
        let d_ao_q8 = ctx.alloc(max_m * (Q_DIM / 32) * 40)?;
        let d_ao = ctx.alloc(max_m * H * 4)?;
        let d_fg = ctx.alloc(max_m * FFN * 4)?;
        let d_fu = ctx.alloc(max_m * FFN * 4)?;
        let d_fq8 = ctx.alloc(max_m * (FFN / 32) * 40)?;
        let d_fd = ctx.alloc(max_m * H * 4)?;
        let d_logits = ctx.alloc(max_m * VOCAB * 4)?;
        let d_part_val = ctx.alloc(max_m * 256 * 4)?;
        let d_part_idx = ctx.alloc(max_m * 256 * 4)?;
        let d_out_tok = ctx.alloc(max_m * 4)?;
        let d_layer_inp = ctx.alloc(max_m * 5 * H * 4)?;
        let d_attn_pacc = ctx.alloc(max_m * 16 * 16 * 256 * 4)?;
        let d_attn_pm = ctx.alloc(max_m * 16 * 16 * 4)?;
        let d_attn_pl = ctx.alloc(max_m * 16 * 16 * 4)?;
        ctx.sync()?;

        Ok(Self {
            ctx,
            module,
            k,
            token_embd,
            output_norm,
            output_weight,
            layers,
            max_ctx,
            max_m,
            d_ids,
            d_pos,
            d_x,
            d_xq8,
            d_qkv,
            d_gate,
            d_ao_q8,
            d_ao,
            d_fg,
            d_fu,
            d_fq8,
            d_fd,
            d_logits,
            d_part_val,
            d_part_idx,
            d_out_tok,
            d_layer_inp,
            d_attn_pacc,
            d_attn_pm,
            d_attn_pl,
            graph_m1: None,
            graph_m1_cap: None,
            graph_m2: None,
            graph_m4: None,
            graph_m8: None,
            total_weight_bytes: total_w,
            total_kv_bytes: total_kv,
        })
    }

    fn launch_gemm(&self, w: &QuantTensor, x_q8: CuDevicePtr, y: CuDevicePtr, m: usize) -> Result<(), String> {
        if w.ggml_type == GgmlType::Q4K && m >= 3 && w.mma_qs != 0 {
            let n_tiles = (w.n_out / 16) as u32;
            let (func, grid, block) = if w.n_out >= 10240 {
                (self.k.q4k_mma_2t2w, (n_tiles.div_ceil(2), 1, 1), (128, 1, 1))
            } else if w.k_in >= 10240 {
                (self.k.q4k_mma_sk8, (n_tiles, 1, 1), (256, 1, 1))
            } else {
                (self.k.q4k_mma_sk4, (n_tiles, 1, 1), (128, 1, 1))
            };
            let mut n_i = w.n_out as i32;
            let mut k_i = w.k_in as i32;
            let mut m_i = m as i32;
            return self.ctx.launch(func, grid, block, 0, &mut [
                (&w.mma_qs as *const u64) as *mut c_void,
                (&w.mma_hdr as *const u64) as *mut c_void,
                (&x_q8 as *const u64) as *mut c_void,
                (&y as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ]);
        }
        if w.ggml_type == GgmlType::Q8_0 && m >= 3 && w.mma_qs != 0 {
            let n_tiles = (w.n_out / 16) as u32;
            let mut n_i = w.n_out as i32;
            let mut k_i = w.k_in as i32;
            let mut m_i = m as i32;
            return self.ctx.launch(self.k.q80_mma_sk8, (n_tiles, 1, 1), (256, 1, 1), 0, &mut [
                (&w.mma_qs as *const u64) as *mut c_void,
                (&w.mma_hdr as *const u64) as *mut c_void,
                (&x_q8 as *const u64) as *mut c_void,
                (&y as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ]);
        }
        let (func, rpw) = match (w.ggml_type, m) {
            (GgmlType::Q4K, 1) => (self.k.q4k_m1, 2u32),
            (GgmlType::Q4K, 2) => (self.k.q4k_m2, 2u32),
            (GgmlType::Q4K, 3..=4) => (self.k.q4k_m4, 1u32),
            (GgmlType::Q4K, _) => (self.k.q4k_m8, 1u32),
            (GgmlType::Q6K, 1) => (self.k.q6k_m1, 2u32),
            (GgmlType::Q6K, 2) => (self.k.q6k_m2, 2u32),
            (GgmlType::Q6K, 3..=4) => (self.k.q6k_m4, 1u32),
            (GgmlType::Q6K, _) => (self.k.q6k_m8, 1u32),
            (GgmlType::Q8_0, 1) => (self.k.q80_m1, 2u32),
            (GgmlType::Q8_0, 2) => (self.k.q80_m2, 2u32),
            (GgmlType::Q8_0, 3..=4) => (self.k.q80_m4, 1u32),
            (GgmlType::Q8_0, _) => (self.k.q80_m8, 1u32),
            (GgmlType::Q4_0, 1) => (self.k.q40_m1, 2u32),
            (GgmlType::Q4_0, 2) => (self.k.q40_m2, 2u32),
            (GgmlType::Q4_0, 3..=4) => (self.k.q40_m4, 1u32),
            (GgmlType::Q4_0, _) => (self.k.q40_m8, 1u32),
            _ => return Err(format!("unsupported gemm type {:?}", w.ggml_type)),
        };
        let warps_per_cta: u32 = 4;
        let grid = (w.n_out as u32).div_ceil(warps_per_cta * rpw);
        let mut n_i = w.n_out as i32;
        let mut k_i = w.k_in as i32;
        let mut m_i = m as i32;
        self.ctx.launch(func, (grid, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
            (&w.ptr as *const u64) as *mut c_void,
            (&x_q8 as *const u64) as *mut c_void,
            (&y as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])
    }

    pub fn forward_graph_body(&self, m: usize, capture_dspark: bool, compute_logits: bool) -> Result<(), String> {
        let mut h_i = H as i32;
        let mut ffn_i = FFN as i32;
        let mut nh_i = N_HEADS as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let _mh_i = (m * H) as i32;
        let mut win_i = SLIDING_WINDOW as i32;

        let null_u64: u64 = 0;
        let mut prev_res: u64 = 0;
        // Caller already placed embeddings into d_x
        for (li, lw) in self.layers.iter().enumerate() {
            // Fused previous FFN residual + this layer's attn RMSNorm + Q8_1!
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void,
                    (&self.d_ao as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            if capture_dspark {
                if let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                    let mut slot_i = slot as i32;
                    self.ctx.launch(
                        self.k.copy_layer_inp,
                        ((H as u32).div_ceil(256), m as u32, 1),
                        (256, 1, 1),
                        0,
                        &mut [
                            (&self.d_x as *const u64) as *mut c_void,
                            (&self.d_layer_inp as *const u64) as *mut c_void,
                            (&mut h_i as *mut i32) as *mut c_void,
                            (&mut m_i as *mut i32) as *mut c_void,
                            (&mut slot_i as *mut i32) as *mut c_void,
                        ],
                    )?;
                }
            }
            // QKV [M, 6144] + tiny gate [M, 16]
            self.launch_gemm(&lw.attn_qkv, self.d_xq8, self.d_qkv, m)?;
            self.ctx.launch(
                self.k.gate_proj_sigmoid_bf16,
                (4, m as u32, 1),
                (128, 1, 1),
                0,
                &mut [
                    (&lw.attn_gate as *const u64) as *mut c_void,
                    (&self.d_ao as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut nh_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            )?;
            // Partial RoPE + KV write
            let mut cap_i = lw.cache_cap as i32;
            let mut sl_i = if lw.is_sliding { 1i32 } else { 0i32 };
            let mut rdim_i = lw.rope_dim;
            let mut rtheta = lw.rope_theta;
            self.ctx.launch(
                self.k.rope_kv_write_f16,
                (20, m as u32, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                    (&mut rtheta as *mut f32) as *mut c_void,
                ],
            )?;
            // Split-K FlashDecoding GQA (8 splits x 16 heads x M CTAs — saturates ALL 66 SMs!)
            let mut stride_i = QKV_DIM as i32;
            let mut causal_i = 1i32;
            self.ctx.launch(
                self.k.attn_splitk_part,
                (N_HEADS as u32, 8, m as u32),
                (32, 1, 1),
                0,
                &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&self.d_attn_pacc as *const u64) as *mut c_void,
                    (&self.d_attn_pm as *const u64) as *mut c_void,
                    (&self.d_attn_pl as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut win_i as *mut i32) as *mut c_void,
                    (&mut stride_i as *mut i32) as *mut c_void,
                    (&mut causal_i as *mut i32) as *mut c_void,
                ],
            )?;
            self.ctx.launch(
                self.k.attn_splitk_merge,
                (N_HEADS as u32, m as u32, 1),
                (32, 1, 1),
                0,
                &mut [
                    (&self.d_attn_pacc as *const u64) as *mut c_void,
                    (&self.d_attn_pm as *const u64) as *mut c_void,
                    (&self.d_attn_pl as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&self.d_ao_q8 as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            )?;
            // Out proj -> fused attn residual + FFN RMSNorm + Q8_1!
            self.launch_gemm(&lw.attn_out, self.d_ao_q8, self.d_ao, m)?;
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&self.d_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void,
                    (&null_u64 as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            if m == 1 {
                // Fused FFN gate + up + exact GELU + Q8_1 (wins on M=1 -> 153.55 t/s!)
                self.ctx.launch(
                    self.k.fused_ffn_q4k_m1,
                    ((FFN / 32) as u32, 1, 1),
                    (256, 1, 1),
                    0,
                    &mut [
                        (&lw.ffn_gate.ptr as *const u64) as *mut c_void,
                        (&lw.ffn_up.ptr as *const u64) as *mut c_void,
                        (&self.d_xq8 as *const u64) as *mut c_void,
                        (&self.d_fq8 as *const u64) as *mut c_void,
                        (&mut ffn_i as *mut i32) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            } else {
                // Unfused FFN wins on M=4/8 (half the live registers -> 7.64 ms verify!)
                self.launch_gemm(&lw.ffn_gate, self.d_xq8, self.d_fg, m)?;
                self.launch_gemm(&lw.ffn_up, self.d_xq8, self.d_fu, m)?;
                self.ctx.launch(
                    self.k.geglu_tanh_quant_q8_1,
                    ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1),
                    (128, 1, 1),
                    0,
                    &mut [
                        (&self.d_fg as *const u64) as *mut c_void,
                        (&self.d_fu as *const u64) as *mut c_void,
                        (&self.d_fq8 as *const u64) as *mut c_void,
                        (&mut ffn_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ],
                )?;
            }
            self.launch_gemm(&lw.ffn_down, self.d_fq8, self.d_fd, m)?;
            prev_res = self.d_fd;
        }

        if compute_logits {
            self.ctx.launch(
                self.k.res_add_rmsnorm_quant_q8_1,
                (m as u32, 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&prev_res as *const u64) as *mut c_void,
                    (&self.output_norm as *const u64) as *mut c_void,
                    (&null_u64 as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ],
            )?;
            self.launch_gemm(&self.output_weight, self.d_xq8, self.d_logits, m)?;
            let mut v_i = VOCAB as i32;
            let mut nparts_i = 256i32;
            self.ctx.launch(
                self.k.argmax_s1,
                (256, m as u32, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.d_logits as *const u64) as *mut c_void,
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&mut v_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            )?;
            self.ctx.launch(
                self.k.argmax_s2,
                (m as u32, 1, 1),
                (32, 1, 1),
                0,
                &mut [
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&self.d_out_tok as *const u64) as *mut c_void,
                    (&mut nparts_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ],
            )?;
        }
        Ok(())
    }

    pub fn set_pos(&self, pos: i32) -> Result<(), String> {
        self.ctx.htod_sync(self.d_pos, &pos.to_le_bytes())
    }

    pub fn clear_kv(&self) -> Result<(), String> {
        for lw in &self.layers {
            let b = lw.cache_cap * KV_DIM * 2;
            self.ctx.zero_async(lw.k_cache, b)?;
            self.ctx.zero_async(lw.v_cache, b)?;
        }
        self.set_pos(0)
    }

    pub fn embed_tokens(&self, ids: &[i32]) -> Result<(), String> {
        let m = ids.len();
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.ctx.htod_async(self.d_ids, &id_bytes)?;
        let mut h_i = H as i32;
        let mut m_i = m as i32;
        self.ctx.launch(
            self.k.embd_lookup_bf16,
            ((H as u32).div_ceil(256), m as u32, 1),
            (256, 1, 1),
            0,
            &mut [
                (&self.token_embd as *const u64) as *mut c_void,
                (&self.d_ids as *const u64) as *mut c_void,
                (&self.d_x as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ],
        )
    }

    pub fn read_tokens(&self, m: usize) -> Result<Vec<i32>, String> {
        let mut buf = vec![0u8; m * 4];
        self.ctx.dtoh_sync(&mut buf, self.d_out_tok)?;
        Ok(buf.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect())
    }

    pub fn capture_m1_self_loop_graph(&mut self) -> Result<(), String> {
        let mut h_i = H as i32;
        let mut delta = 1i32;
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(1, false, true)?;
            self.ctx.launch(
                self.k.inc_pos,
                (1, 1, 1),
                (1, 1, 1),
                0,
                &mut [
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut delta as *mut i32) as *mut c_void,
                ],
            )?;
            self.ctx.launch(
                self.k.copy_embd_next_bf16,
                ((H as u32).div_ceil(256), 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&self.token_embd as *const u64) as *mut c_void,
                    (&self.d_out_tok as *const u64) as *mut c_void,
                    (&self.d_x as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                ],
            )
        })?;
        self.graph_m1 = Some(exec);
        Ok(())
    }

    pub fn capture_m1_cap_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(1, true, true)
        })?;
        self.graph_m1_cap = Some(exec);
        Ok(())
    }

    pub fn capture_m2_verify_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(2, true, true)
        })?;
        self.graph_m2 = Some(exec);
        Ok(())
    }

    pub fn capture_m4_verify_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(4, true, true)
        })?;
        self.graph_m4 = Some(exec);
        Ok(())
    }

    pub fn capture_m8_verify_graph(&mut self) -> Result<(), String> {
        let exec = self.ctx.capture_graph(|| {
            self.forward_graph_body(8, true, true)
        })?;
        self.graph_m8 = Some(exec);
        Ok(())
    }
}

impl Drop for SparkTargetEngine {
    fn drop(&mut self) {
        if let Some(g) = self.graph_m1.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m1_cap.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m2.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m4.take() { self.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_m8.take() { self.ctx.destroy_graph(g); }
        self.ctx.free(self.token_embd);
        self.ctx.free(self.output_norm);
        self.ctx.free(self.output_weight.ptr);
        self.ctx.free(self.output_weight.mma_qs);
        self.ctx.free(self.output_weight.mma_hdr);
        for lw in &self.layers {
            self.ctx.free(lw.attn_norm);
            self.ctx.free(lw.attn_qkv.ptr);
            self.ctx.free(lw.attn_qkv.mma_qs);
            self.ctx.free(lw.attn_qkv.mma_hdr);
            self.ctx.free(lw.attn_gate);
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
        ] {
            self.ctx.free(p);
        }
        self.ctx.unload_module(self.module);
    }
}
