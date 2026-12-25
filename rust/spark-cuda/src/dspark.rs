use std::ffi::c_void;
use std::path::Path;

use crate::cuda::{CuDevicePtr, CuFunction, CuGraphExec};
use crate::gguf::{GgmlType, GgufFile};
use crate::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, Q_DIM, SLIDING_WINDOW, SparkTargetEngine, VOCAB, QuantTensor,
};

pub const D_LAYERS: usize = 5;
pub const BLOCK_SIZE: usize = 7;
pub const MARKOV_RANK: usize = 256;
pub const MASK_TOKEN_ID: i32 = 2;

pub struct DraftLayer {
    pub attn_norm: CuDevicePtr,
    pub attn_q: QuantTensor,
    pub attn_k: QuantTensor,
    pub attn_v: QuantTensor,
    pub attn_gate: QuantTensor,
    pub attn_out: QuantTensor,
    pub ffn_norm: CuDevicePtr,
    pub ffn_gate: QuantTensor,
    pub ffn_up: QuantTensor,
    pub ffn_down: QuantTensor,
    pub k_cache: CuDevicePtr,
    pub v_cache: CuDevicePtr,
}

pub struct DSparkDraftEngine {
    pub fc_norm: CuDevicePtr,
    pub fc: QuantTensor,
    pub enc_output_norm: CuDevicePtr,
    pub output_norm: CuDevicePtr,
    pub markov_w1: CuDevicePtr,
    pub markov_w2: CuDevicePtr,
    pub conf_w: CuDevicePtr,
    pub conf_b: CuDevicePtr,
    pub layers: Vec<DraftLayer>,
    // functions
    f_fc_norm_q8: CuFunction,
    f_rope_pack_kv: CuFunction,
    f_gate_q40: CuFunction,
    f_markov_lookup: CuFunction,
    f_markov_fused_s1: CuFunction,
    f_conf_score: CuFunction,
    // scratch buffers
    pub d_fc_q8: CuDevicePtr,
    pub d_ctx_x: CuDevicePtr,
    pub d_ctx_q8: CuDevicePtr,
    pub d_x: CuDevicePtr,
    pub d_xq8: CuDevicePtr,
    pub d_q: CuDevicePtr,
    pub d_q_rot: CuDevicePtr,
    pub d_k: CuDevicePtr,
    pub d_v: CuDevicePtr,
    pub d_gate: CuDevicePtr,
    pub d_ao_q8: CuDevicePtr,
    pub d_ao: CuDevicePtr,
    pub d_fg: CuDevicePtr,
    pub d_fu: CuDevicePtr,
    pub d_fq8: CuDevicePtr,
    pub d_fd: CuDevicePtr,
    pub d_hidden: CuDevicePtr,   // [BLOCK_SIZE, H]
    pub d_logits: CuDevicePtr,   // [BLOCK_SIZE, VOCAB]
    pub d_m_logits: CuDevicePtr, // [VOCAB]
    pub d_w1_f32: CuDevicePtr,
    pub d_w1_q8: CuDevicePtr,
    pub d_part_val: CuDevicePtr,
    pub d_part_idx: CuDevicePtr,
    pub d_draft_toks: CuDevicePtr, // [BLOCK_SIZE]
    pub d_confs: CuDevicePtr,      // [BLOCK_SIZE]
    pub d_ids: CuDevicePtr,        // [BLOCK_SIZE]
    pub d_pos: CuDevicePtr,
    pub graph_draft: Option<CuGraphExec>,
    pub total_weight_bytes: usize,
}

impl DSparkDraftEngine {
    pub fn load<P: AsRef<Path>>(tgt: &SparkTargetEngine, gguf_path: P) -> Result<Self, String> {
        let ctx = &tgt.ctx;
        let m = tgt.module;
        let f_fc_norm_q8 = ctx.get_fn(m, "dspark_fc_norm_quant_q8_1")?;
        let f_rope_pack_kv = ctx.get_fn(m, "dspark_rope_pack_kv_f16")?;
        let f_gate_q40 = ctx.get_fn(m, "gate_proj_sigmoid_q4_0")?;
        let f_markov_lookup = ctx.get_fn(m, "dspark_markov_lookup_q4_0")?;
        let f_markov_fused_s1 = ctx.get_fn(m, "dspark_markov_bias_argmax_s1_q4_0")?;
        let f_conf_score = ctx.get_fn(m, "dspark_conf_score_bf16")?;

        let mut gguf = GgufFile::open(gguf_path)?;
        let mut total_w = 0usize;
        let mut upload = |name: &str| -> Result<(CuDevicePtr, GgmlType, usize, usize), String> {
            let (info, bytes) = gguf.read_tensor_bytes(name)?;
            let ptr = ctx.alloc(bytes.len())?;
            ctx.htod_sync(ptr, &bytes)?;
            total_w += bytes.len();
            let k_in = info.dims[0];
            let n_out = if info.dims.len() >= 2 { info.dims[1] } else { 1 };
            Ok((ptr, info.ggml_type, n_out, k_in))
        };

        let (fc_norm, _, _, _) = upload("fc_norm.weight")?;
        let (fc_p, fc_t, fc_n, fc_k) = upload("fc.weight")?;
        let fc = QuantTensor { ptr: fc_p, ggml_type: fc_t, n_out: fc_n, k_in: fc_k };
        let (enc_output_norm, _, _, _) = upload("enc.output_norm.weight")?;
        let (output_norm, _, _, _) = upload("output_norm.weight")?;
        let (markov_w1, _, _, _) = upload("markov_w1.weight")?;
        let (markov_w2, _, _, _) = upload("markov_w2.weight")?;
        let (conf_w, _, _, _) = upload("conf_proj.weight")?;
        let (conf_b, _, _, _) = upload("conf_proj.bias")?;

        let mut layers = Vec::with_capacity(D_LAYERS);
        for l in 0..D_LAYERS {
            let (attn_norm, _, _, _) = upload(&format!("blk.{l}.attn_norm.weight"))?;
            let (qp, qt, qn, qk) = upload(&format!("blk.{l}.attn_q.weight"))?;
            let (kp, kt, kn, kk) = upload(&format!("blk.{l}.attn_k.weight"))?;
            let (vp, vt, vn, vk) = upload(&format!("blk.{l}.attn_v.weight"))?;
            let (gp, gt, gn, gk) = upload(&format!("blk.{l}.attn_gate.weight"))?;
            let (op, ot, on, ok) = upload(&format!("blk.{l}.attn_output.weight"))?;
            let (ffn_norm, _, _, _) = upload(&format!("blk.{l}.ffn_norm.weight"))?;
            let (fgp, fgt, fgn, fgk) = upload(&format!("blk.{l}.ffn_gate.weight"))?;
            let (fup, fut, fun, fuk) = upload(&format!("blk.{l}.ffn_up.weight"))?;
            let (fdp, fdt, fdn, fdk) = upload(&format!("blk.{l}.ffn_down.weight"))?;
            let kv_bytes = 1024 * KV_DIM * 2;
            let k_cache = ctx.alloc(kv_bytes)?;
            let v_cache = ctx.alloc(kv_bytes)?;
            ctx.zero_async(k_cache, kv_bytes)?;
            ctx.zero_async(v_cache, kv_bytes)?;
            layers.push(DraftLayer {
                attn_norm,
                attn_q: QuantTensor { ptr: qp, ggml_type: qt, n_out: qn, k_in: qk },
                attn_k: QuantTensor { ptr: kp, ggml_type: kt, n_out: kn, k_in: kk },
                attn_v: QuantTensor { ptr: vp, ggml_type: vt, n_out: vn, k_in: vk },
                attn_gate: QuantTensor { ptr: gp, ggml_type: gt, n_out: gn, k_in: gk },
                attn_out: QuantTensor { ptr: op, ggml_type: ot, n_out: on, k_in: ok },
                ffn_norm,
                ffn_gate: QuantTensor { ptr: fgp, ggml_type: fgt, n_out: fgn, k_in: fgk },
                ffn_up: QuantTensor { ptr: fup, ggml_type: fut, n_out: fun, k_in: fuk },
                ffn_down: QuantTensor { ptr: fdp, ggml_type: fdt, n_out: fdn, k_in: fdk },
                k_cache,
                v_cache,
            });
        }

        let max_m = 8usize;
        let d_fc_q8 = ctx.alloc(max_m * (5 * H / 32) * 40)?;
        let d_ctx_x = ctx.alloc(max_m * H * 4)?;
        let d_ctx_q8 = ctx.alloc(max_m * (H / 32) * 40)?;
        let d_x = ctx.alloc(BLOCK_SIZE * H * 4)?;
        let d_xq8 = ctx.alloc(BLOCK_SIZE * (H / 32) * 40)?;
        let d_q = ctx.alloc(BLOCK_SIZE * Q_DIM * 4)?;
        let d_q_rot = ctx.alloc(BLOCK_SIZE * Q_DIM * 4)?;
        let d_k = ctx.alloc(max_m * KV_DIM * 4)?;
        let d_v = ctx.alloc(max_m * KV_DIM * 4)?;
        let d_gate = ctx.alloc(BLOCK_SIZE * N_HEADS * 4)?;
        let d_ao_q8 = ctx.alloc(BLOCK_SIZE * (Q_DIM / 32) * 40)?;
        let d_ao = ctx.alloc(BLOCK_SIZE * H * 4)?;
        let d_fg = ctx.alloc(BLOCK_SIZE * FFN * 4)?;
        let d_fu = ctx.alloc(BLOCK_SIZE * FFN * 4)?;
        let d_fq8 = ctx.alloc(BLOCK_SIZE * (FFN / 32) * 40)?;
        let d_fd = ctx.alloc(BLOCK_SIZE * H * 4)?;
        let d_hidden = ctx.alloc(BLOCK_SIZE * H * 4)?;
        let d_logits = ctx.alloc(BLOCK_SIZE * VOCAB * 4)?;
        let d_m_logits = ctx.alloc(VOCAB * 4)?;
        let d_w1_f32 = ctx.alloc(MARKOV_RANK * 4)?;
        let d_w1_q8 = ctx.alloc((MARKOV_RANK / 32) * 40)?;
        let d_part_val = ctx.alloc(256 * 4)?;
        let d_part_idx = ctx.alloc(256 * 4)?;
        let d_draft_toks = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_confs = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_ids = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_pos = ctx.alloc(4)?;
        ctx.sync()?;

        Ok(Self {
            fc_norm, fc, enc_output_norm, output_norm, markov_w1, markov_w2, conf_w, conf_b, layers,
            f_fc_norm_q8, f_rope_pack_kv, f_gate_q40, f_markov_lookup, f_markov_fused_s1, f_conf_score,
            d_fc_q8, d_ctx_x, d_ctx_q8, d_x, d_xq8, d_q, d_q_rot, d_k, d_v, d_gate, d_ao_q8, d_ao,
            d_fg, d_fu, d_fq8, d_fd, d_hidden, d_logits, d_m_logits, d_w1_f32, d_w1_q8,
            d_part_val, d_part_idx, d_draft_toks, d_confs, d_ids, d_pos,
            graph_draft: None, total_weight_bytes: total_w,
        })
    }

    fn q40(&self, tgt: &SparkTargetEngine, w: &QuantTensor, x_q8: CuDevicePtr, y: CuDevicePtr, m: usize) -> Result<(), String> {
        let (f, rpw) = match m {
            1 => (tgt.k.q40_m1, 2u32),
            2 => (tgt.k.q40_m2, 2u32),
            3..=4 => (tgt.k.q40_m4, 1u32),
            _ => (tgt.k.q40_m8, 1u32),
        };
        let grid = (w.n_out as u32).div_ceil(4 * rpw);
        let mut n_i = w.n_out as i32;
        let mut k_i = w.k_in as i32;
        let mut m_i = m as i32;
        tgt.ctx.launch(f, (grid, 1, 1), (128, 1, 1), 0, &mut [
            (&w.ptr as *const u64) as *mut c_void,
            (&x_q8 as *const u64) as *mut c_void,
            (&y as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])
    }

    pub fn inject_ctx(&self, tgt: &SparkTargetEngine, pos: i32, m: usize) -> Result<(), String> {
        tgt.ctx.htod_async(self.d_pos, &pos.to_le_bytes())?;
        let mut h_i = H as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let mut cap_i = 1024i32;
        let mut rdim_i = 256i32;
        let mut rtheta = 10_000.0f32;
        let null_u64: u64 = 0;
        tgt.ctx.launch(self.f_fc_norm_q8, (5, m as u32, 1), (256, 1, 1), 0, &mut [
            (&tgt.d_layer_inp as *const u64) as *mut c_void,
            (&self.fc_norm as *const u64) as *mut c_void,
            (&self.d_fc_q8 as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ])?;
        self.q40(tgt, &self.fc, self.d_fc_q8, self.d_ctx_x, m)?;
        tgt.ctx.launch(tgt.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&self.d_ctx_x as *const u64) as *mut c_void,
            (&null_u64 as *const u64) as *mut c_void,
            (&self.enc_output_norm as *const u64) as *mut c_void,
            (&null_u64 as *const u64) as *mut c_void,
            (&self.d_ctx_q8 as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ])?;
        for lw in &self.layers {
            self.q40(tgt, &lw.attn_k, self.d_ctx_q8, self.d_k, m)?;
            self.q40(tgt, &lw.attn_v, self.d_ctx_q8, self.d_v, m)?;
            // Write K/V only (Q_out = null)
            tgt.ctx.launch(self.f_rope_pack_kv, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_k as *const u64) as *mut c_void,
                (&self.d_v as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void,
                (&self.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut cap_i as *mut i32) as *mut c_void,
                (&mut rdim_i as *mut i32) as *mut c_void,
                (&mut rtheta as *mut f32) as *mut c_void,
            ])?;
        }
        Ok(())
    }

    pub fn draft_block_graph_body(&self, tgt: &SparkTargetEngine) -> Result<(), String> {
        let m = BLOCK_SIZE;
        let mut h_i = H as i32;
        let mut ffn_i = FFN as i32;
        let mut nh_i = N_HEADS as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let mut cap_i = 1024i32;
        let mut win_i = SLIDING_WINDOW as i32;
        let mut rdim_i = 256i32;
        let mut rtheta = 10_000.0f32;
        let mut r_i = MARKOV_RANK as i32;
        let mut v_i = VOCAB as i32;
        let mut np_i = 256i32;
        let mut one_i = 1i32;
        let null_u64: u64 = 0;

        // 1. Lookup embeddings [anchor, MASK, MASK, MASK, MASK, MASK, MASK] using target's BF16 table
        tgt.ctx.launch(tgt.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&tgt.token_embd as *const u64) as *mut c_void,
            (&self.d_ids as *const u64) as *mut c_void,
            (&self.d_x as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])?;

        // 2. 5 bidirectional sliding-window layers
        let mut prev_res: u64 = 0;
        for lw in &self.layers {
            tgt.ctx.launch(tgt.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            self.q40(tgt, &lw.attn_q, self.d_xq8, self.d_q, m)?;
            self.q40(tgt, &lw.attn_k, self.d_xq8, self.d_k, m)?;
            self.q40(tgt, &lw.attn_v, self.d_xq8, self.d_v, m)?;
            tgt.ctx.launch(self.f_gate_q40, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_gate.ptr as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&self.d_gate as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            tgt.ctx.launch(self.f_rope_pack_kv, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&self.d_q as *const u64) as *mut c_void,
                (&self.d_k as *const u64) as *mut c_void,
                (&self.d_v as *const u64) as *mut c_void,
                (&self.d_q_rot as *const u64) as *mut c_void,
                (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void,
                (&self.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut cap_i as *mut i32) as *mut c_void,
                (&mut rdim_i as *mut i32) as *mut c_void,
                (&mut rtheta as *mut f32) as *mut c_void,
            ])?;
            let mut q_stride_i = Q_DIM as i32;
            let mut causal_zero = 0i32;
            tgt.ctx.launch(tgt.k.attn_splitk_part, (N_HEADS as u32, 8, m as u32), (32, 1, 1), 0, &mut [
                (&self.d_q_rot as *const u64) as *mut c_void,
                (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void,
                (&tgt.d_attn_pacc as *const u64) as *mut c_void,
                (&tgt.d_attn_pm as *const u64) as *mut c_void,
                (&tgt.d_attn_pl as *const u64) as *mut c_void,
                (&self.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut cap_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
                (&mut win_i as *mut i32) as *mut c_void,
                (&mut q_stride_i as *mut i32) as *mut c_void,
                (&mut causal_zero as *mut i32) as *mut c_void,
            ])?;
            tgt.ctx.launch(tgt.k.attn_splitk_merge, (N_HEADS as u32, m as u32, 1), (32, 1, 1), 0, &mut [
                (&tgt.d_attn_pacc as *const u64) as *mut c_void,
                (&tgt.d_attn_pm as *const u64) as *mut c_void,
                (&tgt.d_attn_pl as *const u64) as *mut c_void,
                (&self.d_gate as *const u64) as *mut c_void,
                (&self.d_ao_q8 as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            self.q40(tgt, &lw.attn_out, self.d_ao_q8, self.d_ao, m)?;
            tgt.ctx.launch(tgt.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&self.d_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            self.q40(tgt, &lw.ffn_gate, self.d_xq8, self.d_fg, m)?;
            self.q40(tgt, &lw.ffn_up, self.d_xq8, self.d_fu, m)?;
            tgt.ctx.launch(tgt.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                (&self.d_fg as *const u64) as *mut c_void,
                (&self.d_fu as *const u64) as *mut c_void,
                (&self.d_fq8 as *const u64) as *mut c_void,
                (&mut ffn_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            self.q40(tgt, &lw.ffn_down, self.d_fq8, self.d_fd, m)?;
            prev_res = self.d_fd;
        }

        // 3. Final norm + shared target lm_head (Q8_0 [131072, 2560]) -> d_logits [7, VOCAB]
        tgt.ctx.launch(tgt.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&self.d_x as *const u64) as *mut c_void,
            (&prev_res as *const u64) as *mut c_void,
            (&self.output_norm as *const u64) as *mut c_void,
            (&self.d_hidden as *const u64) as *mut c_void,
            (&self.d_xq8 as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ])?;
        let mut n_voc = VOCAB as i32;
        let mut k_h = H as i32;
        tgt.ctx.launch(tgt.k.q80_m8, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
            (&tgt.output_weight.ptr as *const u64) as *mut c_void,
            (&self.d_xq8 as *const u64) as *mut c_void,
            (&self.d_logits as *const u64) as *mut c_void,
            (&mut n_voc as *mut i32) as *mut c_void,
            (&mut k_h as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ])?;

        // 4. Sequential in-graph Markov chain + confidence head across all 7 slots!
        let use_markov = std::env::var("NO_MARKOV").is_err();
        for i in 0..BLOCK_SIZE {
            let prev_ptr: u64 = if i == 0 { self.d_ids } else { self.d_draft_toks + ((i - 1) * 4) as u64 };
            let out_tok_ptr: u64 = self.d_draft_toks + (i * 4) as u64;
            let base_l: u64 = self.d_logits + (i * VOCAB * 4) as u64;
            let hid_i: u64 = self.d_hidden + (i * H * 4) as u64;
            let conf_i: u64 = self.d_confs + (i * 4) as u64;
            if use_markov {
                tgt.ctx.launch(self.f_markov_lookup, (1, 1, 1), (256, 1, 1), 0, &mut [
                    (&self.markov_w1 as *const u64) as *mut c_void,
                    (&prev_ptr as *const u64) as *mut c_void,
                    (&self.d_w1_f32 as *const u64) as *mut c_void,
                    (&self.d_w1_q8 as *const u64) as *mut c_void,
                    (&mut r_i as *mut i32) as *mut c_void,
                ])?;
                tgt.ctx.launch(self.f_markov_fused_s1, (256, 1, 1), (256, 1, 1), 0, &mut [
                    (&self.markov_w2 as *const u64) as *mut c_void,
                    (&self.d_w1_q8 as *const u64) as *mut c_void,
                    (&base_l as *const u64) as *mut c_void,
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&mut v_i as *mut i32) as *mut c_void,
                    (&mut r_i as *mut i32) as *mut c_void,
                ])?;
                tgt.ctx.launch(self.f_conf_score, (1, 1, 1), (256, 1, 1), 0, &mut [
                    (&self.conf_w as *const u64) as *mut c_void,
                    (&self.conf_b as *const u64) as *mut c_void,
                    (&hid_i as *const u64) as *mut c_void,
                    (&self.d_w1_f32 as *const u64) as *mut c_void,
                    (&conf_i as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut r_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                tgt.ctx.launch(tgt.k.argmax_s1, (256, 1, 1), (256, 1, 1), 0, &mut [
                    (&base_l as *const u64) as *mut c_void,
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&mut v_i as *mut i32) as *mut c_void,
                    (&mut one_i as *mut i32) as *mut c_void,
                ])?;
            }
            tgt.ctx.launch(tgt.k.argmax_s2, (1, 1, 1), (32, 1, 1), 0, &mut [
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&out_tok_ptr as *const u64) as *mut c_void,
                (&mut np_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
            ])?;
        }
        Ok(())
    }

    pub fn capture_draft_graph(&mut self, tgt: &SparkTargetEngine) -> Result<(), String> {
        let exec = tgt.ctx.capture_graph(|| self.draft_block_graph_body(tgt))?;
        self.graph_draft = Some(exec);
        Ok(())
    }

    pub fn clear_kv(&self, tgt: &SparkTargetEngine) -> Result<(), String> {
        for lw in &self.layers {
            let b = 1024 * KV_DIM * 2;
            tgt.ctx.zero_async(lw.k_cache, b)?;
            tgt.ctx.zero_async(lw.v_cache, b)?;
        }
        Ok(())
    }

    pub fn set_draft_inputs(&self, tgt: &SparkTargetEngine, pos: i32, anchor: i32) -> Result<(), String> {
        let ids = [anchor, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID];
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        tgt.ctx.htod_async(self.d_ids, &id_bytes)?;
        tgt.ctx.htod_async(self.d_pos, &pos.to_le_bytes())
    }

    pub fn read_draft_toks_and_confs(&self, tgt: &SparkTargetEngine) -> Result<([i32; BLOCK_SIZE], [f32; BLOCK_SIZE]), String> {
        let mut tb = [0u8; BLOCK_SIZE * 4];
        let mut cb = [0u8; BLOCK_SIZE * 4];
        tgt.ctx.dtoh_sync(&mut tb, self.d_draft_toks)?;
        tgt.ctx.dtoh_sync(&mut cb, self.d_confs)?;
        let mut toks = [0i32; BLOCK_SIZE];
        let mut confs = [0f32; BLOCK_SIZE];
        for i in 0..BLOCK_SIZE {
            toks[i] = i32::from_le_bytes(tb[i * 4..i * 4 + 4].try_into().unwrap());
            confs[i] = f32::from_le_bytes(cb[i * 4..i * 4 + 4].try_into().unwrap());
        }
        Ok((toks, confs))
    }

    pub fn destroy(&mut self, tgt: &SparkTargetEngine) {
        if let Some(g) = self.graph_draft.take() { tgt.ctx.destroy_graph(g); }
        let c = &tgt.ctx;
        for p in [
            self.fc_norm, self.fc.ptr, self.enc_output_norm, self.output_norm,
            self.markov_w1, self.markov_w2, self.conf_w, self.conf_b,
            self.d_fc_q8, self.d_ctx_x, self.d_ctx_q8, self.d_x, self.d_xq8,
            self.d_q, self.d_q_rot, self.d_k, self.d_v, self.d_gate, self.d_ao_q8, self.d_ao,
            self.d_fg, self.d_fu, self.d_fq8, self.d_fd, self.d_hidden, self.d_logits, self.d_m_logits,
            self.d_w1_f32, self.d_w1_q8, self.d_part_val, self.d_part_idx,
            self.d_draft_toks, self.d_confs, self.d_ids, self.d_pos,
        ] {
            c.free(p);
        }
        for lw in &self.layers {
            for p in [
                lw.attn_norm, lw.attn_q.ptr, lw.attn_k.ptr, lw.attn_v.ptr, lw.attn_gate.ptr,
                lw.attn_out.ptr, lw.ffn_norm, lw.ffn_gate.ptr, lw.ffn_up.ptr, lw.ffn_down.ptr,
                lw.k_cache, lw.v_cache,
            ] {
                c.free(p);
            }
        }
    }
}
