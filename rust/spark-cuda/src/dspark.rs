use std::cell::Cell;
use std::ffi::c_void;
use std::path::Path;

use crate::cuda::{CuDevicePtr, CuFunction, CuGraphExec};
use crate::gguf::{GgmlType, GgufFile};
use crate::model::{
    EPS, FFN, H, HEAD_DIM, KV_DIM, N_HEADS, N_KV_HEADS, NvBackend, NvMode, NvTensor, Q_DIM,
    QuantTensor, SLIDING_WINDOW, SparkTargetEngine, VOCAB,
};

pub const D_LAYERS: usize = 5;
pub const BLOCK_SIZE: usize = 7;
pub const MARKOV_RANK: usize = 256;
pub const MASK_TOKEN_ID: i32 = 2;

const DH_POS_SLOTS: usize = 64;
const DH_IDS_SLOTS: usize = 16;
const DH_SAMPLE_SLOTS: usize = 8;
const DH_OFF_POS: usize = 0;
const DH_OFF_IDS: usize = DH_OFF_POS + DH_POS_SLOTS * 4;
const DH_OFF_SAMPLE: usize = DH_OFF_IDS + DH_IDS_SLOTS * 32;
const DH_OFF_OUT: usize = DH_OFF_SAMPLE + DH_SAMPLE_SLOTS * 16;
const DH_IO_BYTES: usize = DH_OFF_OUT + 4 * BLOCK_SIZE * 4 + 16;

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
    pub k_fp4: CuDevicePtr,
    pub k_e4: CuDevicePtr,
    pub k_gs: CuDevicePtr,
    pub v_fp4: CuDevicePtr,
    pub v_e4: CuDevicePtr,
    pub v_gs: CuDevicePtr,
    pub nv_q: Option<NvTensor>,
    pub nv_k: Option<NvTensor>,
    pub nv_v: Option<NvTensor>,
    pub nv_gate: Option<NvTensor>,
    pub nv_out: Option<NvTensor>,
    pub nv_fg: Option<NvTensor>,
    pub nv_fu: Option<NvTensor>,
    pub nv_fd: Option<NvTensor>,
}

pub struct DSparkDraftEngine {
    pub use_nvfp4: bool,
    pub fc_norm: CuDevicePtr,
    pub fc: QuantTensor,
    pub nv_fc: Option<NvTensor>,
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
    f_markov_sample_s1: CuFunction,
    f_sample_s2: CuFunction,
    f_eval_markov_ids: CuFunction,
    f_conf_score: CuFunction,
    // scratch buffers
    pub d_fc_q8: CuDevicePtr,
    pub d_fc_f32: CuDevicePtr,
    pub d_fc_xf4: CuDevicePtr,
    pub d_fc_xe4: CuDevicePtr,
    pub d_fc_xgs: CuDevicePtr,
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
    pub d_w1_q8_all: CuDevicePtr,    // [BLOCK_SIZE, MARKOV_RANK/32] BlockQ8_1
    pub d_sample_params: CuDevicePtr, // DraftSampleParams (16B)
    pub d_part_val: CuDevicePtr,
    pub d_part_idx: CuDevicePtr,
    pub d_part_lv: CuDevicePtr,
    pub d_part_m: CuDevicePtr,
    pub d_part_l: CuDevicePtr,
    pub d_draft_toks: CuDevicePtr,    // [BLOCK_SIZE]
    pub d_draft_lse: CuDevicePtr,     // [BLOCK_SIZE]
    pub d_draft_logit_x: CuDevicePtr, // [BLOCK_SIZE]
    pub d_confs: CuDevicePtr,         // [BLOCK_SIZE]
    pub d_ids: CuDevicePtr,           // [BLOCK_SIZE]
    pub d_pos: CuDevicePtr,
    pub d_cand_ids: CuDevicePtr,      // [4096]
    pub d_cand_logits: CuDevicePtr,   // [4096]
    h_io: *mut u8,
    h_pos_slot: Cell<usize>,
    h_ids_slot: Cell<usize>,
    h_sample_slot: Cell<usize>,
    pub graph_draft: Option<CuGraphExec>,
    pub graph_draft_sample: Option<CuGraphExec>,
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
        let f_markov_sample_s1 = ctx.get_fn(m, "dspark_markov_bias_sample_s1_q4_0")?;
        let f_sample_s2 = ctx.get_fn(m, "dspark_sample_s2")?;
        let f_eval_markov_ids = ctx.get_fn(m, "dspark_eval_markov_at_ids_q4_0")?;
        let f_conf_score = ctx.get_fn(m, "dspark_conf_score_bf16")?;

        let mut gguf = GgufFile::open(gguf_path)?;
        let mut total_w = 0usize;
        let repack_q40_fn = tgt.k.repack_q40_mma;
        let mut upload_qt = |name: &str, do_repack: bool| -> Result<QuantTensor, String> {
            let (info, bytes) = gguf.read_tensor_bytes(name)?;
            let ptr = ctx.alloc(bytes.len())?;
            ctx.htod_async(ptr, &bytes)?;
            ctx.sync()?;
            total_w += bytes.len();
            let k_in = info.dims[0];
            let n_out = if info.dims.len() >= 2 { info.dims[1] } else { 1 };
            let (mut mma_qs, mut mma_hdr) = (0u64, 0u64);
            if do_repack && info.ggml_type == GgmlType::Q4_0 && n_out >= 1024 && n_out % 16 == 0 && k_in % 32 == 0 {
                let nb = k_in / 32;
                let n_tiles = n_out / 16;
                mma_qs = ctx.alloc(n_tiles * nb * 32 * 8)?;
                mma_hdr = ctx.alloc(n_tiles * nb * 16 * 2)?;
                let total = (n_tiles * nb * 32) as u32;
                let mut n_i = n_out as i32;
                let mut k_i = k_in as i32;
                ctx.launch(
                    repack_q40_fn,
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
                total_w += n_tiles * nb * (32 * 8 + 16 * 2);
            }
            Ok(QuantTensor { ptr, mma_qs, mma_hdr, ggml_type: info.ggml_type, n_out, k_in })
        };

        let assert_q40 = |name: &str, qt: &QuantTensor| -> Result<(), String> {
            if qt.ggml_type != GgmlType::Q4_0 {
                return Err(format!(
                    "DSpark tensor {name} must be Q4_0 (got {:?}); pass Spark-X2.6-4B-DSpark-Q4_0.gguf",
                    qt.ggml_type
                ));
            }
            Ok(())
        };
        let use_nvfp4 = tgt.nv.as_ref().is_some_and(|nv| nv.mode != NvMode::W4A8);
        let d_am_nv = if use_nvfp4 { ctx.alloc(4)? } else { 0 };
        let mut nv_w_delta: isize = 0;
        let mut convert_q40_to_nv = |qt: QuantTensor, name: &str| -> Result<(QuantTensor, Option<NvTensor>), String> {
            if !use_nvfp4 {
                return Ok((qt, None));
            }
            let nv = tgt.nv.as_ref().unwrap();
            let (n_out, k_in) = (qt.n_out, qt.k_in);
            let nb16 = k_in / 16;
            let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, if nv.x_ceil { 1i32 } else { 0i32 });
            ctx.zero_async(d_am_nv, 4)?;
            ctx.launch(nv.k.amax_q40, (256, 1, 1), (256, 1, 1), 0, &mut [
                (&qt.ptr as *const u64) as *mut c_void,
                (&d_am_nv as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
            ])?;
            let mut am_b = [0u8; 4];
            ctx.dtoh_sync(&mut am_b, d_am_nv)?;
            let am = f32::from_le_bytes(am_b);
            let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
            let fp4_b = n_out * (k_in / 2);
            let e4_b = n_out * nb16;
            let fp4_rm = ctx.alloc(fp4_b)?;
            let e4_rm = ctx.alloc(e4_b)?;
            ctx.launch(nv.k.q40_to_nvfp4_rm, (((n_out * nb16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&qt.ptr as *const u64) as *mut c_void,
                (&fp4_rm as *const u64) as *mut c_void,
                (&e4_rm as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
                (&g_w as *const f32) as *mut c_void,
                (&mut ci as *mut i32) as *mut c_void,
            ])?;
            let pack_mma = name != "attn_gate" && n_out % 16 == 0 && k_in % 64 == 0;
            let (mut fp4_out, mut e4_out) = (fp4_rm, e4_rm);
            let (mut mma_qs, mut mma_e4, mut nv_bytes) = (0u64, 0u64, fp4_b + e4_b);
            if pack_mma {
                let n_tiles = n_out / 16;
                let n_pairs = k_in / 64;
                let qs_b = n_tiles * n_pairs * 32 * 16;
                let e4t_b = n_out.div_ceil(128) * n_pairs * 512;
                mma_qs = ctx.alloc(qs_b)?;
                mma_e4 = ctx.alloc(e4t_b)?;
                let (mut n2, mut k2) = (n_out as i32, k_in as i32);
                ctx.launch(nv.k.pack_nvfp4_to_mma, (((n_tiles * n_pairs * 32) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                    (&fp4_rm as *const u64) as *mut c_void,
                    (&e4_rm as *const u64) as *mut c_void,
                    (&mma_qs as *const u64) as *mut c_void,
                    (&mma_e4 as *const u64) as *mut c_void,
                    (&mut n2 as *mut i32) as *mut c_void,
                    (&mut k2 as *mut i32) as *mut c_void,
                ])?;
                ctx.sync()?;
                ctx.free(fp4_rm);
                ctx.free(e4_rm);
                fp4_out = 0;
                e4_out = 0;
                nv_bytes = qs_b + e4t_b;
            }
            ctx.sync()?;
            ctx.free(qt.ptr);
            ctx.free(qt.mma_qs);
            ctx.free(qt.mma_hdr);
            nv_w_delta += nv_bytes as isize - (n_out * (k_in / 32) * 18) as isize;
            let empty = QuantTensor { ptr: 0, mma_qs: 0, mma_hdr: 0, ggml_type: GgmlType::Q4_0, n_out, k_in };
            Ok((empty, Some(NvTensor { fp4_rm: fp4_out, e4_rm: e4_out, mma_qs, mma_e4, g_w, n_out, k_in })))
        };

        let fc_norm = upload_qt("fc_norm.weight", false)?.ptr;
        let fc_raw = upload_qt("fc.weight", !use_nvfp4)?;
        assert_q40("fc.weight", &fc_raw)?;
        let (fc, nv_fc) = convert_q40_to_nv(fc_raw, "fc.weight")?;
        let enc_output_norm = upload_qt("enc.output_norm.weight", false)?.ptr;
        let output_norm = upload_qt("output_norm.weight", false)?.ptr;
        let markov_w1_qt = upload_qt("markov_w1.weight", false)?;
        assert_q40("markov_w1.weight", &markov_w1_qt)?;
        let markov_w1 = markov_w1_qt.ptr;
        let markov_w2_qt = upload_qt("markov_w2.weight", false)?;
        assert_q40("markov_w2.weight", &markov_w2_qt)?;
        let markov_w2 = markov_w2_qt.ptr;
        let conf_w = upload_qt("conf_proj.weight", false)?.ptr;
        let conf_b = upload_qt("conf_proj.bias", false)?.ptr;

        let mut layers = Vec::with_capacity(D_LAYERS);
        for l in 0..D_LAYERS {
            let attn_norm = upload_qt(&format!("blk.{l}.attn_norm.weight"), false)?.ptr;
            let attn_q_r = upload_qt(&format!("blk.{l}.attn_q.weight"), !use_nvfp4)?;
            let attn_k_r = upload_qt(&format!("blk.{l}.attn_k.weight"), !use_nvfp4)?;
            let attn_v_r = upload_qt(&format!("blk.{l}.attn_v.weight"), !use_nvfp4)?;
            let attn_gate_r = upload_qt(&format!("blk.{l}.attn_gate.weight"), false)?;
            let attn_out_r = upload_qt(&format!("blk.{l}.attn_output.weight"), !use_nvfp4)?;
            let ffn_norm = upload_qt(&format!("blk.{l}.ffn_norm.weight"), false)?.ptr;
            let ffn_gate_r = upload_qt(&format!("blk.{l}.ffn_gate.weight"), !use_nvfp4)?;
            let ffn_up_r = upload_qt(&format!("blk.{l}.ffn_up.weight"), !use_nvfp4)?;
            let ffn_down_r = upload_qt(&format!("blk.{l}.ffn_down.weight"), !use_nvfp4)?;
            for (tag, qt) in [
                ("attn_q", &attn_q_r),
                ("attn_k", &attn_k_r),
                ("attn_v", &attn_v_r),
                ("attn_gate", &attn_gate_r),
                ("attn_output", &attn_out_r),
                ("ffn_gate", &ffn_gate_r),
                ("ffn_up", &ffn_up_r),
                ("ffn_down", &ffn_down_r),
            ] {
                assert_q40(&format!("blk.{l}.{tag}.weight"), qt)?;
            }
            let (attn_q, nv_q) = convert_q40_to_nv(attn_q_r, "attn_q")?;
            let (attn_k, nv_k) = convert_q40_to_nv(attn_k_r, "attn_k")?;
            let (attn_v, nv_v) = convert_q40_to_nv(attn_v_r, "attn_v")?;
            let (attn_gate, nv_gate) = convert_q40_to_nv(attn_gate_r, "attn_gate")?;
            let (attn_out, nv_out) = convert_q40_to_nv(attn_out_r, "attn_output")?;
            let (ffn_gate, nv_fg) = convert_q40_to_nv(ffn_gate_r, "ffn_gate")?;
            let (ffn_up, nv_fu) = convert_q40_to_nv(ffn_up_r, "ffn_up")?;
            let (ffn_down, nv_fd) = convert_q40_to_nv(ffn_down_r, "ffn_down")?;
            let (k_cache, v_cache, k_fp4, k_e4, k_gs, v_fp4, v_e4, v_gs) = if use_nvfp4 {
                let fp4_b = 1024 * N_KV_HEADS * (HEAD_DIM / 2);
                let e4_b = 1024 * N_KV_HEADS * (HEAD_DIM / 16);
                let gs_b = 1024 * N_KV_HEADS * 4;
                let (kf, ke, kg) = (ctx.alloc(fp4_b)?, ctx.alloc(e4_b)?, ctx.alloc(gs_b)?);
                let (vf, ve, vg) = (ctx.alloc(fp4_b)?, ctx.alloc(e4_b)?, ctx.alloc(gs_b)?);
                ctx.zero_async(kf, fp4_b)?; ctx.zero_async(ke, e4_b)?; ctx.zero_async(kg, gs_b)?;
                ctx.zero_async(vf, fp4_b)?; ctx.zero_async(ve, e4_b)?; ctx.zero_async(vg, gs_b)?;
                (0, 0, kf, ke, kg, vf, ve, vg)
            } else {
                let kv_bytes = 1024 * KV_DIM * 2;
                let kc = ctx.alloc(kv_bytes)?;
                let vc = ctx.alloc(kv_bytes)?;
                ctx.zero_async(kc, kv_bytes)?;
                ctx.zero_async(vc, kv_bytes)?;
                (kc, vc, 0, 0, 0, 0, 0, 0)
            };
            layers.push(DraftLayer {
                attn_norm,
                attn_q,
                attn_k,
                attn_v,
                attn_gate,
                attn_out,
                ffn_norm,
                ffn_gate,
                ffn_up,
                ffn_down,
                k_cache,
                v_cache,
                k_fp4,
                k_e4,
                k_gs,
                v_fp4,
                v_e4,
                v_gs,
                nv_q,
                nv_k,
                nv_v,
                nv_gate,
                nv_out,
                nv_fg,
                nv_fu,
                nv_fd,
            });
        }
        if d_am_nv != 0 { ctx.free(d_am_nv); }
        let total_w = (total_w as isize + nv_w_delta).max(0) as usize;

        let max_m = 8usize;
        let d_fc_q8 = ctx.alloc(max_m * (5 * H / 32) * 40)?;
        let d_fc_f32 = if use_nvfp4 { ctx.alloc(max_m * 5 * H * 4)? } else { 0 };
        let d_fc_xf4 = if use_nvfp4 { ctx.alloc(max_m * (5 * H / 2))? } else { 0 };
        let d_fc_xe4 = if use_nvfp4 { ctx.alloc(max_m * (5 * H / 32) * 2)? } else { 0 };
        let d_fc_xgs = if use_nvfp4 { ctx.alloc(max_m * 4)? } else { 0 };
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
        let d_w1_q8_all = ctx.alloc(BLOCK_SIZE * (MARKOV_RANK / 32) * 40)?;
        let d_sample_params = ctx.alloc(16)?;
        let d_part_val = ctx.alloc(256 * 4)?;
        let d_part_idx = ctx.alloc(256 * 4)?;
        let d_part_lv = ctx.alloc(256 * 4)?;
        let d_part_m = ctx.alloc(256 * 4)?;
        let d_part_l = ctx.alloc(256 * 4)?;
        let d_draft_toks = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_draft_lse = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_draft_logit_x = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_confs = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_ids = ctx.alloc(BLOCK_SIZE * 4)?;
        let d_pos = ctx.alloc(4)?;
        let d_cand_ids = ctx.alloc(4096 * 4)?;
        let d_cand_logits = ctx.alloc(4096 * 4)?;
        let h_io = ctx.alloc_pinned(DH_IO_BYTES)?;
        ctx.sync()?;

        Ok(Self {
            use_nvfp4,
            fc_norm, fc, nv_fc, enc_output_norm, output_norm, markov_w1, markov_w2, conf_w, conf_b, layers,
            f_fc_norm_q8, f_rope_pack_kv, f_gate_q40, f_markov_lookup, f_markov_fused_s1,
            f_markov_sample_s1, f_sample_s2, f_eval_markov_ids, f_conf_score,
            d_fc_q8, d_fc_f32, d_fc_xf4, d_fc_xe4, d_fc_xgs, d_ctx_x, d_ctx_q8, d_x, d_xq8, d_q, d_q_rot, d_k, d_v, d_gate, d_ao_q8, d_ao,
            d_fg, d_fu, d_fq8, d_fd, d_hidden, d_logits, d_m_logits, d_w1_f32, d_w1_q8, d_w1_q8_all,
            d_sample_params, d_part_val, d_part_idx, d_part_lv, d_part_m, d_part_l,
            d_draft_toks, d_draft_lse, d_draft_logit_x, d_confs, d_ids, d_pos,
            d_cand_ids, d_cand_logits,
            h_io,
            h_pos_slot: Cell::new(0),
            h_ids_slot: Cell::new(0),
            h_sample_slot: Cell::new(0),
            graph_draft: None, graph_draft_sample: None, total_weight_bytes: total_w,
        })
    }

    fn nv_mm(&self, tgt: &SparkTargetEngine, nv: &NvBackend, w: &NvTensor, xf4: u64, xe4: u64, xgs: u64, y: u64, m: usize) -> Result<(), String> {
        let mut n_i = w.n_out as i32;
        let mut k_i = w.k_in as i32;
        let grid = ((w.n_out as u32).div_ceil(16), 1, 1);
        if w.mma_qs != 0 {
            return match m {
                1 | 2 | 4 | 7 | 8 => {
                    let func = match m {
                        1 => nv.k.w4a4_m1_mma_8w,
                        2 => nv.k.w4a4_m2_mma_8w,
                        4 => nv.k.w4a4_m4_mma_8w,
                        7 => nv.k.w4a4_m7_mma_8w,
                        _ => nv.k.w4a4_m8_mma_8w,
                    };
                    tgt.ctx.launch(func, grid, (256, 1, 1), 0, &mut [
                        (&w.mma_qs as *const u64) as *mut c_void,
                        (&w.mma_e4 as *const u64) as *mut c_void,
                        (&xf4 as *const u64) as *mut c_void,
                        (&xe4 as *const u64) as *mut c_void,
                        (&xgs as *const u64) as *mut c_void,
                        (&y as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                        (&w.g_w as *const f32) as *mut c_void,
                    ])
                }
                _ => {
                    let mut m_i = m as i32;
                    tgt.ctx.launch(nv.k.w4a4_m_gen_mma, grid, (256, 1, 1), 0, &mut [
                        (&w.mma_qs as *const u64) as *mut c_void,
                        (&w.mma_e4 as *const u64) as *mut c_void,
                        (&xf4 as *const u64) as *mut c_void,
                        (&xe4 as *const u64) as *mut c_void,
                        (&xgs as *const u64) as *mut c_void,
                        (&y as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&w.g_w as *const f32) as *mut c_void,
                    ])
                }
            };
        }
        match m {
            1 | 2 | 4 => {
                let func = match m { 1 => nv.k.w4a4_m1, 2 => nv.k.w4a4_m2, _ => nv.k.w4a4_m4 };
                tgt.ctx.launch(func, grid, (128, 1, 1), 0, &mut [
                    (&w.fp4_rm as *const u64) as *mut c_void,
                    (&w.e4_rm as *const u64) as *mut c_void,
                    (&xf4 as *const u64) as *mut c_void,
                    (&xe4 as *const u64) as *mut c_void,
                    (&xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&w.g_w as *const f32) as *mut c_void,
                ])
            }
            7 | 8 => {
                let func = if m == 7 { nv.k.w4a4_m7_smem } else { nv.k.w4a4_m8_smem };
                tgt.ctx.launch(func, grid, (256, 1, 1), 0, &mut [
                    (&w.fp4_rm as *const u64) as *mut c_void,
                    (&w.e4_rm as *const u64) as *mut c_void,
                    (&xf4 as *const u64) as *mut c_void,
                    (&xe4 as *const u64) as *mut c_void,
                    (&xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&w.g_w as *const f32) as *mut c_void,
                ])
            }
            _ => {
                let mut m_i = m as i32;
                tgt.ctx.launch(nv.k.w4a4_m_gen, grid, (128, 1, 1), 0, &mut [
                    (&w.fp4_rm as *const u64) as *mut c_void,
                    (&w.e4_rm as *const u64) as *mut c_void,
                    (&xf4 as *const u64) as *mut c_void,
                    (&xe4 as *const u64) as *mut c_void,
                    (&xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&w.g_w as *const f32) as *mut c_void,
                ])
            }
        }
    }

    fn q40(&self, tgt: &SparkTargetEngine, w: &QuantTensor, x_q8: CuDevicePtr, y: CuDevicePtr, m: usize) -> Result<(), String> {
        if m >= 3 && w.mma_qs != 0 {
            let n_tiles = (w.n_out / 16) as u32;
            let mut n_i = w.n_out as i32;
            let mut k_i = w.k_in as i32;
            let mut m_i = m as i32;
            return tgt.ctx.launch(tgt.k.q40_mma_sk8, (n_tiles, 1, 1), (256, 1, 1), 0, &mut [
                (&w.mma_qs as *const u64) as *mut c_void,
                (&w.mma_hdr as *const u64) as *mut c_void,
                (&x_q8 as *const u64) as *mut c_void,
                (&y as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ]);
        }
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
        self.inject_ctx_from(tgt, tgt.d_layer_inp, pos, m)
    }

    fn write_pos_async(&self, tgt: &SparkTargetEngine, pos: i32) -> Result<(), String> {
        if !self.h_io.is_null() {
            let slot = self.h_pos_slot.get();
            self.h_pos_slot.set((slot + 1) & (DH_POS_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(DH_OFF_POS + slot * 4);
                std::ptr::copy_nonoverlapping(pos.to_le_bytes().as_ptr(), dst, 4);
                return tgt.ctx.htod_async_raw(self.d_pos, dst, 4);
            }
        }
        tgt.ctx.htod_async(self.d_pos, &pos.to_le_bytes())
    }

    pub fn inject_ctx_from(
        &self,
        tgt: &SparkTargetEngine,
        layer_inp_ptr: CuDevicePtr,
        pos: i32,
        m: usize,
    ) -> Result<(), String> {
        self.write_pos_async(tgt, pos)?;
        let mut h_i = H as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let mut cap_i = 1024i32;
        let mut rdim_i = 256i32;
        let mut rtheta = 10_000.0f32;
        let null_u64: u64 = 0;
        if self.use_nvfp4
            && let Some(nv) = &tgt.nv
            && let Some(nv_fc) = &self.nv_fc
        {
            let mut k5_i = (5 * H) as i32;
            let mut use_ceil = if nv.x_ceil { 1i32 } else { 0i32 };
            let mut use_wht = 0i32;
            tgt.ctx.launch(nv.k.dspark_fc_norm_f32, (5, m as u32, 1), (256, 1, 1), 0, &mut [
                (&layer_inp_ptr as *const u64) as *mut c_void,
                (&self.fc_norm as *const u64) as *mut c_void,
                (&self.d_fc_f32 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            tgt.ctx.launch(nv.k.f32_to_nvfp4_soa_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&self.d_fc_f32 as *const u64) as *mut c_void,
                (&self.d_fc_xf4 as *const u64) as *mut c_void,
                (&self.d_fc_xe4 as *const u64) as *mut c_void,
                (&self.d_fc_xgs as *const u64) as *mut c_void,
                (&mut k5_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
            self.nv_mm(tgt, nv, nv_fc, self.d_fc_xf4, self.d_fc_xe4, self.d_fc_xgs, self.d_ctx_x, m)?;
            tgt.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&self.d_ctx_x as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.enc_output_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
            for lw in &self.layers {
                self.nv_mm(tgt, nv, lw.nv_k.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_k, m)?;
                self.nv_mm(tgt, nv, lw.nv_v.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_v, m)?;
                tgt.ctx.launch(nv.k.dspark_rope_pack_kv_nvfp4, (20, m as u32, 1), (32, 1, 1), 0, &mut [
                    (&null_u64 as *const u64) as *mut c_void,
                    (&self.d_k as *const u64) as *mut c_void,
                    (&self.d_v as *const u64) as *mut c_void,
                    (&null_u64 as *const u64) as *mut c_void,
                    (&lw.k_fp4 as *const u64) as *mut c_void,
                    (&lw.k_e4 as *const u64) as *mut c_void,
                    (&lw.k_gs as *const u64) as *mut c_void,
                    (&lw.v_fp4 as *const u64) as *mut c_void,
                    (&lw.v_e4 as *const u64) as *mut c_void,
                    (&lw.v_gs as *const u64) as *mut c_void,
                    (&nv.d_inv_s as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
            }
            return Ok(());
        }
        tgt.ctx.launch(self.f_fc_norm_q8, (5, m as u32, 1), (256, 1, 1), 0, &mut [
            (&layer_inp_ptr as *const u64) as *mut c_void,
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
        self.draft_block_graph_body_mode(tgt, false)
    }

    pub fn draft_block_graph_body_mode(&self, tgt: &SparkTargetEngine, sample_mode: bool) -> Result<(), String> {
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

        // 1. Lookup embeddings [anchor, MASK, ...] using target's table (BF16 or opt-in NVFP4)
        if let Some(nv) = &tgt.nv {
            if nv.embd.mma_qs != 0 {
                tgt.ctx.launch(nv.k.embd_lookup_mma, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&nv.embd.mma_qs as *const u64) as *mut c_void,
                    (&nv.embd.mma_e4 as *const u64) as *mut c_void,
                    (&self.d_ids as *const u64) as *mut c_void,
                    (&self.d_x as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&nv.embd.g_w as *const f32) as *mut c_void,
                ])?;
            } else {
                tgt.ctx.launch(nv.k.embd_lookup, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&nv.embd.fp4_rm as *const u64) as *mut c_void,
                    (&nv.embd.e4_rm as *const u64) as *mut c_void,
                    (&self.d_ids as *const u64) as *mut c_void,
                    (&self.d_x as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&nv.embd.g_w as *const f32) as *mut c_void,
                ])?;
            }
        } else {
            tgt.ctx.launch(tgt.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                (&tgt.token_embd as *const u64) as *mut c_void,
                (&self.d_ids as *const u64) as *mut c_void,
                (&self.d_x as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
        }

        // 2. 5 bidirectional sliding-window layers
        let mut prev_res: u64 = 0;
        if self.use_nvfp4
            && let Some(nv) = &tgt.nv
        {
            let mut use_ceil = if nv.x_ceil { 1i32 } else { 0i32 };
            let mut use_wht = 0i32;
            let mut qdim_i = Q_DIM as i32;
            for lw in &self.layers {
                tgt.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void,
                    (&null_u64 as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                    (&mut use_wht as *mut i32) as *mut c_void,
                ])?;
                self.nv_mm(tgt, nv, lw.nv_q.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_q, m)?;
                self.nv_mm(tgt, nv, lw.nv_k.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_k, m)?;
                self.nv_mm(tgt, nv, lw.nv_v.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_v, m)?;
                let ng = lw.nv_gate.as_ref().unwrap();
                tgt.ctx.launch(nv.k.gate_proj_sigmoid_w4a4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                    (&ng.fp4_rm as *const u64) as *mut c_void,
                    (&ng.e4_rm as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut nh_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&ng.g_w as *const f32) as *mut c_void,
                ])?;
                tgt.ctx.launch(nv.k.dspark_rope_pack_kv_nvfp4, (20, m as u32, 1), (32, 1, 1), 0, &mut [
                    (&self.d_q as *const u64) as *mut c_void,
                    (&self.d_k as *const u64) as *mut c_void,
                    (&self.d_v as *const u64) as *mut c_void,
                    (&self.d_q_rot as *const u64) as *mut c_void,
                    (&lw.k_fp4 as *const u64) as *mut c_void,
                    (&lw.k_e4 as *const u64) as *mut c_void,
                    (&lw.k_gs as *const u64) as *mut c_void,
                    (&lw.v_fp4 as *const u64) as *mut c_void,
                    (&lw.v_e4 as *const u64) as *mut c_void,
                    (&lw.v_gs as *const u64) as *mut c_void,
                    (&nv.d_inv_s as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
                tgt.ctx.launch(nv.k.dspark_attn_bidir_nvfp4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_q_rot as *const u64) as *mut c_void,
                    (&lw.k_fp4 as *const u64) as *mut c_void,
                    (&lw.k_e4 as *const u64) as *mut c_void,
                    (&lw.k_gs as *const u64) as *mut c_void,
                    (&lw.v_fp4 as *const u64) as *mut c_void,
                    (&lw.v_e4 as *const u64) as *mut c_void,
                    (&lw.v_gs as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&nv.d_ao_f32 as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut win_i as *mut i32) as *mut c_void,
                ])?;
                tgt.ctx.launch(nv.k.f32_to_nvfp4_soa_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                    (&nv.d_ao_f32 as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&mut qdim_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                    (&mut use_wht as *mut i32) as *mut c_void,
                ])?;
                self.nv_mm(tgt, nv, lw.nv_out.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_ao, m)?;
                tgt.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&self.d_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void,
                    (&null_u64 as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                    (&mut use_wht as *mut i32) as *mut c_void,
                ])?;
                self.nv_mm(tgt, nv, lw.nv_fg.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_fg, m)?;
                self.nv_mm(tgt, nv, lw.nv_fu.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_fu, m)?;
                tgt.ctx.launch(nv.k.geglu_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), (FFN * 4) as u32, &mut [
                    (&self.d_fg as *const u64) as *mut c_void,
                    (&self.d_fu as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                    (&mut use_wht as *mut i32) as *mut c_void,
                ])?;
                self.nv_mm(tgt, nv, lw.nv_fd.as_ref().unwrap(), nv.d_xf4, nv.d_xe4, nv.d_xgs, self.d_fd, m)?;
                prev_res = self.d_fd;
            }
        } else {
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
        }

        // 3. Final norm + shared target lm_head (Q8_0 [131072, 2560]) -> d_logits [7, VOCAB]
        if self.use_nvfp4
            && let Some(nv) = &tgt.nv
        {
            let mut use_ceil = if nv.x_ceil { 1i32 } else { 0i32 };
            let mut use_wht = 0i32;
            tgt.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&self.output_norm as *const u64) as *mut c_void,
                (&self.d_hidden as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
        } else {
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
        }
        let mut n_voc = VOCAB as i32;
        let mut k_h = H as i32;
        if let Some(nv) = &tgt.nv {
            if nv.mode != NvMode::W4A8 {
                if !self.use_nvfp4 {
                    let mut use_ceil = if nv.x_ceil { 1i32 } else { 0i32 };
                    let mut use_wht = 0i32;
                    tgt.ctx.launch(nv.k.f32_to_nvfp4_soa_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                        (&self.d_hidden as *const u64) as *mut c_void,
                        (&nv.d_xf4 as *const u64) as *mut c_void,
                        (&nv.d_xe4 as *const u64) as *mut c_void,
                        (&nv.d_xgs as *const u64) as *mut c_void,
                        (&mut k_h as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut use_ceil as *mut i32) as *mut c_void,
                        (&mut use_wht as *mut i32) as *mut c_void,
                    ])?;
                }
                if nv.embd.mma_qs != 0 {
                    tgt.ctx.launch(nv.k.w4a4_m7_mma_8w, ((VOCAB as u32).div_ceil(16), 1, 1), (256, 1, 1), 0, &mut [
                        (&nv.embd.mma_qs as *const u64) as *mut c_void,
                        (&nv.embd.mma_e4 as *const u64) as *mut c_void,
                        (&nv.d_xf4 as *const u64) as *mut c_void,
                        (&nv.d_xe4 as *const u64) as *mut c_void,
                        (&nv.d_xgs as *const u64) as *mut c_void,
                        (&self.d_logits as *const u64) as *mut c_void,
                        (&mut n_voc as *mut i32) as *mut c_void,
                        (&mut k_h as *mut i32) as *mut c_void,
                        (&nv.embd.g_w as *const f32) as *mut c_void,
                    ])?;
                } else {
                    tgt.ctx.launch(nv.k.w4a4_m7_smem, ((VOCAB as u32).div_ceil(16), 1, 1), (256, 1, 1), 0, &mut [
                        (&nv.embd.fp4_rm as *const u64) as *mut c_void,
                        (&nv.embd.e4_rm as *const u64) as *mut c_void,
                        (&nv.d_xf4 as *const u64) as *mut c_void,
                        (&nv.d_xe4 as *const u64) as *mut c_void,
                        (&nv.d_xgs as *const u64) as *mut c_void,
                        (&self.d_logits as *const u64) as *mut c_void,
                        (&mut n_voc as *mut i32) as *mut c_void,
                        (&mut k_h as *mut i32) as *mut c_void,
                        (&nv.embd.g_w as *const f32) as *mut c_void,
                    ])?;
                }
            } else {
                tgt.ctx.launch(nv.k.m7_r4_6op, ((VOCAB as u32).div_ceil(16), 1, 1), (128, 1, 1), 0, &mut [
                    (&nv.embd.fp4_rm as *const u64) as *mut c_void,
                    (&nv.embd.e4_rm as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&self.d_logits as *const u64) as *mut c_void,
                    (&mut n_voc as *mut i32) as *mut c_void,
                    (&mut k_h as *mut i32) as *mut c_void,
                    (&nv.embd.g_w as *const f32) as *mut c_void,
                ])?;
            }
        } else {
            tgt.ctx.launch(tgt.k.q80_m8, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&tgt.output_weight.ptr as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&self.d_logits as *const u64) as *mut c_void,
                (&mut n_voc as *mut i32) as *mut c_void,
                (&mut k_h as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
        }

        // 4. Sequential in-graph Markov chain + confidence head across all 7 slots!
        let use_markov = std::env::var("NO_MARKOV").is_err();
        for i in 0..BLOCK_SIZE {
            let prev_ptr: u64 = if i == 0 { self.d_ids } else { self.d_draft_toks + ((i - 1) * 4) as u64 };
            let out_tok_ptr: u64 = self.d_draft_toks + (i * 4) as u64;
            let out_lse_ptr: u64 = self.d_draft_lse + (i * 4) as u64;
            let out_lx_ptr: u64 = self.d_draft_logit_x + (i * 4) as u64;
            let base_l: u64 = self.d_logits + (i * VOCAB * 4) as u64;
            let hid_i: u64 = self.d_hidden + (i * H * 4) as u64;
            let conf_i: u64 = self.d_confs + (i * 4) as u64;
            let w1_q8_slot: u64 = if sample_mode {
                self.d_w1_q8_all + (i * (MARKOV_RANK / 32) * 40) as u64
            } else {
                self.d_w1_q8
            };
            if sample_mode {
                let mut slot_i = i as i32;
                tgt.ctx.launch(self.f_markov_lookup, (1, 1, 1), (256, 1, 1), 0, &mut [
                    (&self.markov_w1 as *const u64) as *mut c_void,
                    (&prev_ptr as *const u64) as *mut c_void,
                    (&self.d_w1_f32 as *const u64) as *mut c_void,
                    (&w1_q8_slot as *const u64) as *mut c_void,
                    (&mut r_i as *mut i32) as *mut c_void,
                ])?;
                tgt.ctx.launch(self.f_markov_sample_s1, (256, 1, 1), (256, 1, 1), 0, &mut [
                    (&self.markov_w2 as *const u64) as *mut c_void,
                    (&w1_q8_slot as *const u64) as *mut c_void,
                    (&base_l as *const u64) as *mut c_void,
                    (&self.d_sample_params as *const u64) as *mut c_void,
                    (&mut slot_i as *mut i32) as *mut c_void,
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&self.d_part_lv as *const u64) as *mut c_void,
                    (&self.d_part_m as *const u64) as *mut c_void,
                    (&self.d_part_l as *const u64) as *mut c_void,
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
                tgt.ctx.launch(self.f_sample_s2, (1, 1, 1), (32, 1, 1), 0, &mut [
                    (&self.d_part_val as *const u64) as *mut c_void,
                    (&self.d_part_idx as *const u64) as *mut c_void,
                    (&self.d_part_lv as *const u64) as *mut c_void,
                    (&self.d_part_m as *const u64) as *mut c_void,
                    (&self.d_part_l as *const u64) as *mut c_void,
                    (&out_tok_ptr as *const u64) as *mut c_void,
                    (&out_lse_ptr as *const u64) as *mut c_void,
                    (&out_lx_ptr as *const u64) as *mut c_void,
                    (&mut np_i as *mut i32) as *mut c_void,
                ])?;
                continue;
            }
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
        let exec = tgt.ctx.capture_graph(|| self.draft_block_graph_body_mode(tgt, false))?;
        self.graph_draft = Some(exec);
        Ok(())
    }

    pub fn capture_draft_sample_graph(&mut self, tgt: &SparkTargetEngine) -> Result<(), String> {
        self.set_sample_params(tgt, 1.0, 0x123456789abcdefu64)?;
        let exec = tgt.ctx.capture_graph(|| self.draft_block_graph_body_mode(tgt, true))?;
        self.graph_draft_sample = Some(exec);
        Ok(())
    }

    pub fn set_sample_params(&self, tgt: &SparkTargetEngine, inv_temp: f32, seed: u64) -> Result<(), String> {
        if !self.h_io.is_null() {
            let slot = self.h_sample_slot.get();
            self.h_sample_slot.set((slot + 1) & (DH_SAMPLE_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(DH_OFF_SAMPLE + slot * 16);
                std::ptr::copy_nonoverlapping(inv_temp.to_le_bytes().as_ptr(), dst, 4);
                std::ptr::write_bytes(dst.add(4), 0, 4);
                std::ptr::copy_nonoverlapping(seed.to_le_bytes().as_ptr(), dst.add(8), 8);
                return tgt.ctx.htod_async_raw(self.d_sample_params, dst, 16);
            }
        }
        let mut buf = [0u8; 16];
        buf[0..4].copy_from_slice(&inv_temp.to_le_bytes());
        buf[8..16].copy_from_slice(&seed.to_le_bytes());
        tgt.ctx.htod_async(self.d_sample_params, &buf)
    }

    pub fn read_draft_sample_outputs(
        &self,
        tgt: &SparkTargetEngine,
    ) -> Result<([i32; BLOCK_SIZE], [f32; BLOCK_SIZE], [f32; BLOCK_SIZE], [f32; BLOCK_SIZE]), String> {
        let mut toks = [0i32; BLOCK_SIZE];
        let mut confs = [0f32; BLOCK_SIZE];
        let mut lses = [0f32; BLOCK_SIZE];
        let mut lx = [0f32; BLOCK_SIZE];
        const SZ: usize = BLOCK_SIZE * 4;
        if !self.h_io.is_null() {
            unsafe {
                let base = self.h_io.add(DH_OFF_OUT);
                tgt.ctx.dtoh_async_raw(base, self.d_draft_toks, SZ)?;
                tgt.ctx.dtoh_async_raw(base.add(SZ), self.d_confs, SZ)?;
                tgt.ctx.dtoh_async_raw(base.add(SZ * 2), self.d_draft_lse, SZ)?;
                tgt.ctx.dtoh_async_raw(base.add(SZ * 3), self.d_draft_logit_x, SZ)?;
                tgt.ctx.sync()?;
                std::ptr::copy_nonoverlapping(base, toks.as_mut_ptr().cast::<u8>(), SZ);
                std::ptr::copy_nonoverlapping(base.add(SZ), confs.as_mut_ptr().cast::<u8>(), SZ);
                std::ptr::copy_nonoverlapping(base.add(SZ * 2), lses.as_mut_ptr().cast::<u8>(), SZ);
                std::ptr::copy_nonoverlapping(base.add(SZ * 3), lx.as_mut_ptr().cast::<u8>(), SZ);
                return Ok((toks, confs, lses, lx));
            }
        }
        let mut tb = [0u8; SZ];
        let mut cb = [0u8; SZ];
        let mut lb = [0u8; SZ];
        let mut xb = [0u8; SZ];
        tgt.ctx.dtoh_sync(&mut tb, self.d_draft_toks)?;
        tgt.ctx.dtoh_sync(&mut cb, self.d_confs)?;
        tgt.ctx.dtoh_sync(&mut lb, self.d_draft_lse)?;
        tgt.ctx.dtoh_sync(&mut xb, self.d_draft_logit_x)?;
        for i in 0..BLOCK_SIZE {
            toks[i] = i32::from_le_bytes(tb[i * 4..i * 4 + 4].try_into().unwrap());
            confs[i] = f32::from_le_bytes(cb[i * 4..i * 4 + 4].try_into().unwrap());
            lses[i] = f32::from_le_bytes(lb[i * 4..i * 4 + 4].try_into().unwrap());
            lx[i] = f32::from_le_bytes(xb[i * 4..i * 4 + 4].try_into().unwrap());
        }
        Ok((toks, confs, lses, lx))
    }

    pub fn eval_markov_at_ids(&self, tgt: &SparkTargetEngine, slot: usize, cand_ids: &[i32]) -> Result<Vec<f32>, String> {
        let n = cand_ids.len().min(4096);
        if n == 0 { return Ok(Vec::new()); }
        let bytes: Vec<u8> = cand_ids[..n].iter().flat_map(|x| x.to_le_bytes()).collect();
        tgt.ctx.htod_async(self.d_cand_ids, &bytes)?;
        let w1_q8_slot = self.d_w1_q8_all + (slot * (MARKOV_RANK / 32) * 40) as u64;
        let base_l = self.d_logits + (slot * VOCAB * 4) as u64;
        let mut n_i = n as i32;
        let mut r_i = MARKOV_RANK as i32;
        tgt.ctx.launch(
            self.f_eval_markov_ids,
            ((n as u32).div_ceil(4), 1, 1),
            (128, 1, 1),
            0,
            &mut [
                (&self.markov_w2 as *const u64) as *mut c_void,
                (&w1_q8_slot as *const u64) as *mut c_void,
                (&base_l as *const u64) as *mut c_void,
                (&self.d_cand_ids as *const u64) as *mut c_void,
                (&self.d_cand_logits as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut r_i as *mut i32) as *mut c_void,
            ],
        )?;
        let mut out_b = vec![0u8; n * 4];
        tgt.ctx.dtoh_sync(&mut out_b, self.d_cand_logits)?;
        Ok(out_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
    }

    pub fn clear_kv(&self, tgt: &SparkTargetEngine) -> Result<(), String> {
        if self.use_nvfp4 {
            let fp4_b = 1024 * N_KV_HEADS * (HEAD_DIM / 2);
            let e4_b = 1024 * N_KV_HEADS * (HEAD_DIM / 16);
            let gs_b = 1024 * N_KV_HEADS * 4;
            for lw in &self.layers {
                tgt.ctx.zero_async(lw.k_fp4, fp4_b)?;
                tgt.ctx.zero_async(lw.k_e4, e4_b)?;
                tgt.ctx.zero_async(lw.k_gs, gs_b)?;
                tgt.ctx.zero_async(lw.v_fp4, fp4_b)?;
                tgt.ctx.zero_async(lw.v_e4, e4_b)?;
                tgt.ctx.zero_async(lw.v_gs, gs_b)?;
            }
            return Ok(());
        }
        for lw in &self.layers {
            let b = 1024 * KV_DIM * 2;
            tgt.ctx.zero_async(lw.k_cache, b)?;
            tgt.ctx.zero_async(lw.v_cache, b)?;
        }
        Ok(())
    }

    pub fn set_draft_inputs(&self, tgt: &SparkTargetEngine, pos: i32, anchor: i32) -> Result<(), String> {
        let ids = [anchor, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID, MASK_TOKEN_ID];
        if !self.h_io.is_null() {
            let slot = self.h_ids_slot.get();
            self.h_ids_slot.set((slot + 1) & (DH_IDS_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(DH_OFF_IDS + slot * 32);
                std::ptr::copy_nonoverlapping(ids.as_ptr().cast::<u8>(), dst, BLOCK_SIZE * 4);
                tgt.ctx.htod_async_raw(self.d_ids, dst, BLOCK_SIZE * 4)?;
            }
            return self.write_pos_async(tgt, pos);
        }
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        tgt.ctx.htod_async(self.d_ids, &id_bytes)?;
        tgt.ctx.htod_async(self.d_pos, &pos.to_le_bytes())
    }

    pub fn read_draft_toks_and_confs(&self, tgt: &SparkTargetEngine) -> Result<([i32; BLOCK_SIZE], [f32; BLOCK_SIZE]), String> {
        let mut toks = [0i32; BLOCK_SIZE];
        let mut confs = [0f32; BLOCK_SIZE];
        const SZ: usize = BLOCK_SIZE * 4;
        if !self.h_io.is_null() {
            unsafe {
                let base = self.h_io.add(DH_OFF_OUT);
                tgt.ctx.dtoh_async_raw(base, self.d_draft_toks, SZ)?;
                tgt.ctx.dtoh_async_raw(base.add(SZ), self.d_confs, SZ)?;
                tgt.ctx.sync()?;
                std::ptr::copy_nonoverlapping(base, toks.as_mut_ptr().cast::<u8>(), SZ);
                std::ptr::copy_nonoverlapping(base.add(SZ), confs.as_mut_ptr().cast::<u8>(), SZ);
                return Ok((toks, confs));
            }
        }
        let mut tb = [0u8; SZ];
        let mut cb = [0u8; SZ];
        tgt.ctx.dtoh_sync(&mut tb, self.d_draft_toks)?;
        tgt.ctx.dtoh_sync(&mut cb, self.d_confs)?;
        for i in 0..BLOCK_SIZE {
            toks[i] = i32::from_le_bytes(tb[i * 4..i * 4 + 4].try_into().unwrap());
            confs[i] = f32::from_le_bytes(cb[i * 4..i * 4 + 4].try_into().unwrap());
        }
        Ok((toks, confs))
    }

    pub fn destroy(&mut self, tgt: &SparkTargetEngine) {
        if let Some(g) = self.graph_draft.take() { tgt.ctx.destroy_graph(g); }
        if let Some(g) = self.graph_draft_sample.take() { tgt.ctx.destroy_graph(g); }
        let c = &tgt.ctx;
        c.free_pinned(self.h_io);
        self.h_io = std::ptr::null_mut();
        for p in [
            self.fc_norm, self.fc.ptr, self.fc.mma_qs, self.fc.mma_hdr, self.enc_output_norm, self.output_norm,
            self.markov_w1, self.markov_w2, self.conf_w, self.conf_b,
            self.d_fc_q8, self.d_fc_f32, self.d_fc_xf4, self.d_fc_xe4, self.d_fc_xgs,
            self.d_ctx_x, self.d_ctx_q8, self.d_x, self.d_xq8,
            self.d_q, self.d_q_rot, self.d_k, self.d_v, self.d_gate, self.d_ao_q8, self.d_ao,
            self.d_fg, self.d_fu, self.d_fq8, self.d_fd, self.d_hidden, self.d_logits, self.d_m_logits,
            self.d_w1_f32, self.d_w1_q8, self.d_w1_q8_all, self.d_sample_params,
            self.d_part_val, self.d_part_idx, self.d_part_lv, self.d_part_m, self.d_part_l,
            self.d_draft_toks, self.d_draft_lse, self.d_draft_logit_x, self.d_confs, self.d_ids, self.d_pos,
            self.d_cand_ids, self.d_cand_logits,
        ] {
            c.free(p);
        }
        for lw in &self.layers {
            for p in [
                lw.attn_norm,
                lw.attn_q.ptr, lw.attn_q.mma_qs, lw.attn_q.mma_hdr,
                lw.attn_k.ptr, lw.attn_k.mma_qs, lw.attn_k.mma_hdr,
                lw.attn_v.ptr, lw.attn_v.mma_qs, lw.attn_v.mma_hdr,
                lw.attn_gate.ptr,
                lw.attn_out.ptr, lw.attn_out.mma_qs, lw.attn_out.mma_hdr,
                lw.ffn_norm,
                lw.ffn_gate.ptr, lw.ffn_gate.mma_qs, lw.ffn_gate.mma_hdr,
                lw.ffn_up.ptr, lw.ffn_up.mma_qs, lw.ffn_up.mma_hdr,
                lw.ffn_down.ptr, lw.ffn_down.mma_qs, lw.ffn_down.mma_hdr,
                lw.k_cache, lw.v_cache,
                lw.k_fp4, lw.k_e4, lw.k_gs, lw.v_fp4, lw.v_e4, lw.v_gs,
            ] {
                c.free(p);
            }
            for opt in [&lw.nv_q, &lw.nv_k, &lw.nv_v, &lw.nv_gate, &lw.nv_out, &lw.nv_fg, &lw.nv_fu, &lw.nv_fd] {
                if let Some(t) = opt {
                    c.free(t.fp4_rm);
                    c.free(t.e4_rm);
                    c.free(t.mma_qs);
                    c.free(t.mma_e4);
                }
            }
        }
        if let Some(t) = &self.nv_fc {
            c.free(t.fp4_rm);
            c.free(t.e4_rm);
            c.free(t.mma_qs);
            c.free(t.mma_e4);
        }
    }
}
