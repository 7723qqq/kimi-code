use std::cell::Cell;
use std::ffi::c_void;
use std::path::Path;

use super::*;

impl SparkTargetEngine {
    pub fn load<P: AsRef<Path>>(gguf_path: P, max_ctx: usize) -> Result<Self, String> {
        let gpu_lock = GpuLease::acquire(0, "spark-target")?;
        let ctx = CudaContext::new(0)?;
        let arch = ctx.arch_string()?;
        let module = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
        let k = Kernels {
            embd_lookup_bf16: ctx.get_fn(module, "embd_lookup_bf16")?,
            copy_embd_next_bf16: ctx.get_fn(module, "copy_embd_next_bf16")?,
            rmsnorm_quant_q8_1: ctx.get_fn(module, "rmsnorm_quant_q8_1")?,
            res_add_rmsnorm_quant_q8_1: ctx.get_fn(module, "res_add_rmsnorm_quant_q8_1")?,
            gate_proj_sigmoid_bf16: ctx.get_fn(module, "gate_proj_sigmoid_bf16")?,
            sigmoid_inplace_f32: ctx.get_fn(module, "sigmoid_inplace_f32")?,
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
            argmax_s1_mapped: ctx.get_fn(module, "argmax_f32_stage1_mapped")?,
            argmax_s2: ctx.get_fn(module, "argmax_f32_stage2")?,
            inc_pos: ctx.get_fn(module, "inc_pos_scalar")?,
            q4k_m1: ctx.get_fn(module, "gemm_q4_k_m1")?,
            q4k_m2: ctx.get_fn(module, "gemm_q4_k_m2")?,
            q4k_m4: ctx.get_fn(module, "gemm_q4_k_m4")?,
            q4k_m8: ctx.get_fn(module, "gemm_q4_k_m8")?,
            q4k_mma_2t2w: ctx.get_fn(module, "gemm_q4_k_m8_mma_2t2w")?,
            q4k_mma_sk4: ctx.get_fn(module, "gemm_q4_k_m8_mma_sk4")?,
            q4k_mma_sk8: ctx.get_fn(module, "gemm_q4_k_m8_mma_sk8")?,
            q4k_batch_mma: ctx.get_fn(module, "gemm_q4_k_batch_mma")?,
            repack_q4k_mma: ctx.get_fn(module, "repack_q4_k_to_mma")?,
            q6k_m1: ctx.get_fn(module, "gemm_q6_k_m1")?,
            q6k_m2: ctx.get_fn(module, "gemm_q6_k_m2")?,
            q6k_m4: ctx.get_fn(module, "gemm_q6_k_m4")?,
            q6k_m8: ctx.get_fn(module, "gemm_q6_k_m8_16t_opt")?,
            q6k_batch_mma: ctx.get_fn(module, "gemm_q6_k_batch_mma")?,
            repack_q6k_mma: ctx.get_fn(module, "repack_q6_k_to_mma")?,
            q80_m1: ctx.get_fn(module, "gemm_q8_0_m1")?,
            q80_m2: ctx.get_fn(module, "gemm_q8_0_m2")?,
            q80_m4: ctx.get_fn(module, "gemm_q8_0_m4")?,
            q80_m8: ctx.get_fn(module, "gemm_q8_0_m8_2t")?,
            q80_m8_subset_2t: ctx.get_fn(module, "gemm_q8_0_m8_subset_2t")?,
            q80_mma_sk8: ctx.get_fn(module, "gemm_q8_0_m8_mma_sk8")?,
            q80_batch_mma: ctx.get_fn(module, "gemm_q8_0_batch_mma")?,
            repack_q80_mma: ctx.get_fn(module, "repack_q8_0_to_mma")?,
            q40_m1: ctx.get_fn(module, "gemm_q4_0_m1")?,
            q40_m2: ctx.get_fn(module, "gemm_q4_0_m2")?,
            q40_m4: ctx.get_fn(module, "gemm_q4_0_m4")?,
            q40_m8: ctx.get_fn(module, "gemm_q4_0_m8_fast")?,
            q40_mma_sk8: ctx.get_fn(module, "gemm_q4_0_m8_mma_sk8")?,
            repack_q40_mma: ctx.get_fn(module, "repack_q4_0_to_mma")?,
            lora_a_f32: ctx.get_fn(module, "lora_a_f16_from_f32")?,
            lora_a_q81: ctx.get_fn(module, "lora_a_f16_from_q81")?,
            lora_b_add: ctx.get_fn(module, "lora_b_add_f16")?,
            lora_b_add_routed: ctx.get_fn(module, "lora_b_add_routed_f16")?,
        };

        let mut gguf = GgufFile::open(gguf_path)?;
        let est_weights: usize = gguf.tensors.values().map(|info| {
            let k_in = info.dims[0];
            let n_out = if info.dims.len() >= 2 { info.dims[1] } else { 1 };
            let repack = if info.name == "token_embd.weight" {
                0
            } else if info.ggml_type == GgmlType::Q4K && n_out % 16 == 0 && k_in % 256 == 0 {
                (n_out / 16) * (k_in / 256) * (128 + 16) * 16
            } else if info.ggml_type == GgmlType::Q6K && n_out < 50000 && n_out % 16 == 0 && k_in % 256 == 0 {
                (n_out / 16) * (k_in / 32) * (32 * 16 + 32 * 4)
            } else if info.ggml_type == GgmlType::Q8_0 && n_out < 50000 && n_out % 16 == 0 && k_in % 32 == 0 {
                (n_out / 16) * (k_in / 32) * (32 * 16 + 16 * 2)
            } else {
                0
            };
            info.nbytes.saturating_add(repack)
        }).sum();
        let est_kv: usize = (0..N_LAYERS)
            .map(|l| (if (l % 4) != 3 { 1024 } else { max_ctx }) * KV_DIM * 4)
            .sum();
        let est_scratch: usize = 256 * 1024 * 1024;
        ctx.check_vram_budget(
            est_weights.saturating_add(est_kv).saturating_add(est_scratch),
            256 * 1024 * 1024,
            "SparkTargetEngine",
        )?;
        let mut total_w = 0usize;
        let repack_q4k_fn = k.repack_q4k_mma;
        let repack_q6k_fn = k.repack_q6k_mma;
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
            } else if do_repack && info.ggml_type == GgmlType::Q6K && n_out < 50000 && n_out % 16 == 0 && k_in % 256 == 0 {
                let nb = k_in / 32;
                let n_tiles = n_out / 16;
                mma_qs = ctx.alloc(n_tiles * nb * 32 * 16)?;
                mma_hdr = ctx.alloc(n_tiles * nb * 32 * 4)?;
                let total = (n_tiles * nb * 32) as u32;
                let mut n_i = n_out as i32;
                let mut k_i = k_in as i32;
                ctx.launch(
                    repack_q6k_fn,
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
                total_w += n_tiles * nb * (32 * 16 + 32 * 4);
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

        let token_embd_qt = upload_qt("token_embd.weight", false)?;
        if token_embd_qt.ggml_type != GgmlType::BF16 {
            return Err(format!("unsupported token_embd dtype {:?} (expected BF16)", token_embd_qt.ggml_type));
        }
        let token_embd = token_embd_qt.ptr;
        let output_norm_qt = upload_qt("output_norm.weight", false)?;
        if output_norm_qt.ggml_type != GgmlType::F32 {
            return Err(format!("unsupported output_norm dtype {:?} (expected F32)", output_norm_qt.ggml_type));
        }
        let output_norm = output_norm_qt.ptr;
        let output_weight = upload_qt("output.weight", true)?;

        let mut layers = Vec::with_capacity(N_LAYERS);
        let mut total_kv = 0usize;
        for l in 0..N_LAYERS {
            let attn_norm_qt = upload_qt(&format!("blk.{l}.attn_norm.weight"), false)?;
            if attn_norm_qt.ggml_type != GgmlType::F32 {
                return Err(format!("unsupported blk.{l}.attn_norm dtype {:?} (expected F32)", attn_norm_qt.ggml_type));
            }
            let attn_norm = attn_norm_qt.ptr;
            let attn_qkv = upload_qt(&format!("blk.{l}.attn_qkv.weight"), true)?;
            let attn_gate = upload_qt(&format!("blk.{l}.attn_gate.weight"), true)?;
            let attn_out = upload_qt(&format!("blk.{l}.attn_output.weight"), true)?;
            let ffn_norm_qt = upload_qt(&format!("blk.{l}.ffn_norm.weight"), false)?;
            if ffn_norm_qt.ggml_type != GgmlType::F32 {
                return Err(format!("unsupported blk.{l}.ffn_norm dtype {:?} (expected F32)", ffn_norm_qt.ggml_type));
            }
            let ffn_norm = ffn_norm_qt.ptr;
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
        let d_norm_f32 = ctx.alloc(max_m * H * 4)?;
        let lora_tmp_rank = MAX_LORA_RANK;
        let d_lora_tmp = ctx.alloc(max_m * lora_tmp_rank * 4)?;
        let pm = MAX_PREFILL_M;
        let d_p_ids = ctx.alloc(pm * 4)?;
        let d_p_x = ctx.alloc(pm * H * 4)?;
        let d_p_xq8 = ctx.alloc(pm * (H / 32) * 40)?;
        let d_p_qkv = ctx.alloc(pm * QKV_DIM * 4)?;
        let d_p_gate = ctx.alloc(pm * N_HEADS * 4)?;
        let d_p_ao_q8 = ctx.alloc(pm * (Q_DIM / 32) * 40)?;
        let d_p_ao = ctx.alloc(pm * H * 4)?;
        let d_p_fg = ctx.alloc(pm * FFN * 4)?;
        let d_p_fu = ctx.alloc(pm * FFN * 4)?;
        let d_p_fq8 = ctx.alloc(pm * (FFN / 32) * 40)?;
        let d_p_fd = ctx.alloc(pm * H * 4)?;
        let d_p_norm = ctx.alloc(pm * H * 4)?;
        let d_p_layer_inp = ctx.alloc(pm * 5 * H * 4)?;
        let p_lora_tmp_rank = MAX_LORA_RANK;
        let d_p_lora_tmp = ctx.alloc(pm * p_lora_tmp_rank * 4)?;
        let d_tok_lang = ctx.alloc(max_m * 4)?;
        let d_p_tok_lang = ctx.alloc(pm * 4)?;
        ctx.zero_async(d_tok_lang, max_m * 4)?;
        ctx.zero_async(d_p_tok_lang, pm * 4)?;
        let h_io = ctx.alloc_pinned(H_IO_BYTES)?;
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
            d_norm_f32,
            d_lora_tmp,
            lora_tmp_rank,
            d_p_ids,
            d_p_x,
            d_p_xq8,
            d_p_qkv,
            d_p_gate,
            d_p_ao_q8,
            d_p_ao,
            d_p_fg,
            d_p_fu,
            d_p_fq8,
            d_p_fd,
            d_p_norm,
            d_p_layer_inp,
            d_p_lora_tmp,
            p_lora_tmp_rank,
            d_tok_lang,
            d_p_tok_lang,
            h_io,
            h_pos_slot: Cell::new(0),
            h_embed_slot: Cell::new(0),
            h_prefill_slot: Cell::new(0),
            h_lang_slot: Cell::new(0),
            h_p_lang_slot: Cell::new(0),
            graph_m1: None,
            graph_m1_cap: None,
            graph_m2: None,
            graph_m4: None,
            graph_m8: None,
            total_weight_bytes: total_w,
            total_kv_bytes: total_kv,
            nv: None,
            _gpu_lock: gpu_lock,
        })
    }

}
