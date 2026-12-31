use std::cell::Cell;
use std::ffi::c_void;
use std::path::Path;

use super::*;

use crate::safetensors::{SafetensorDtype, SafetensorsStore};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NvMode {
    W4A8,
    W4A4ExactK16,
    W4A4FastK64,
}

impl NvMode {
    pub fn label(self) -> &'static str {
        match self {
            NvMode::W4A8 => "NVFP4 W4xA8 HYBRID (Q8_1+k32_k10)",
            NvMode::W4A4ExactK16 => "NVFP4 W4xA4 STRICT EXACT (K=16, RNE)",
            NvMode::W4A4FastK64 => "NVFP4 W4xA4 APPROX (k64_k10)",
        }
    }
}

pub struct NvTensor {
    pub fp4_rm: CuDevicePtr,
    pub e4_rm: CuDevicePtr,
    pub mma_qs: CuDevicePtr,
    pub mma_e4: CuDevicePtr,
    pub g_w: f32,
    pub n_out: usize,
    pub k_in: usize,
}

pub struct NvLayer {
    pub qkv: NvTensor,
    pub gate: NvTensor,
    pub ao: NvTensor,
    pub fg: NvTensor,
    pub fu: NvTensor,
    pub fd: NvTensor,
    pub k_fp4: CuDevicePtr,
    pub k_e4: CuDevicePtr,
    pub k_gs: CuDevicePtr,
    pub v_fp4: CuDevicePtr,
    pub v_e4: CuDevicePtr,
    pub v_gs: CuDevicePtr,
    pub kv_fp4_bytes: usize,
    pub kv_e4_bytes: usize,
    pub kv_gs_bytes: usize,
}

pub struct NvKernels {
    pub amax_bf16: CuFunction,
    pub amax_bf16_rht: CuFunction,
    pub bf16_to_nvfp4_rm: CuFunction,
    pub bf16_to_nvfp4_search: CuFunction,
    pub bf16_search_factors: CuFunction,
    pub amax_q80: CuFunction,
    pub q80_to_nvfp4_rm: CuFunction,
    pub q80_to_nvfp4_search: CuFunction,
    pub pack_nvfp4_to_mma: CuFunction,
    pub gate_proj_sigmoid_w4a4: CuFunction,
    pub embd_lookup: CuFunction,
    pub copy_embd_next: CuFunction,
    pub embd_lookup_mma: CuFunction,
    pub copy_embd_next_mma: CuFunction,
    pub m1_r4_6op: CuFunction,
    pub m2_r4_6op: CuFunction,
    pub m4_r4_6op: CuFunction,
    pub m7_r4_6op: CuFunction,
    pub m8_r4_6op: CuFunction,
    pub m_gen_6op: CuFunction,
    pub fused_ffn_m1_6op: CuFunction,
    pub res_add_rmsnorm_q81_512: CuFunction,
    pub precompute_rope_inv_freq: CuFunction,
    pub rope_kv_and_gate_q80_fused: CuFunction,
    pub rope_kv_write_opt: CuFunction,
    pub gate_proj_sigmoid_q80_dp4a: CuFunction,
    pub gate_proj_sigmoid_q80_soa: CuFunction,
    pub attn_smem_8w_u4: CuFunction,
    pub attn_smem_16w_u4: CuFunction,
    pub argmax_s1_f4: CuFunction,
    pub res_add_rmsnorm_q81_soa: CuFunction,
    pub geglu_exact_q81_soa: CuFunction,
    pub q81_aos_to_soa: CuFunction,
    pub zero_f32_u4: CuFunction,
    pub w4x8_k32_n2: CuFunction,
    pub w4x8_k32_n3: CuFunction,
    pub w4x8_k32_n2_sk: CuFunction,
    pub w4x8_k32_n3_sk: CuFunction,
    // True dual-quantized W4 x A4 kernels
    pub res_rmsnorm_nvfp4_fast: CuFunction,
    pub geglu_nvfp4_fast: CuFunction,
    pub f32_to_nvfp4_soa_fast: CuFunction,
    pub attn_smem_8w_f32_u4: CuFunction,
    pub attn_smem_16w_f32_u4: CuFunction,
    pub attn_prefill_gqa16_f32: CuFunction,
    pub gate_proj_sigmoid_q80_f32: CuFunction,
    pub w4a4_m1: CuFunction,
    pub w4a4_m2: CuFunction,
    pub w4a4_m4: CuFunction,
    pub w4a4_m7: CuFunction,
    pub w4a4_m8: CuFunction,
    pub w4a4_m7_smem: CuFunction,
    pub w4a4_m8_smem: CuFunction,
    pub w4a4_m1_mma_8w: CuFunction,
    pub w4a4_m2_mma_8w: CuFunction,
    pub w4a4_m4_mma_8w: CuFunction,
    pub w4a4_m7_mma_8w: CuFunction,
    pub w4a4_m8_mma_8w: CuFunction,
    pub w4a4_m1_fp8_mma_8w: CuFunction,
    pub w4a4_m2_fp8_mma_8w: CuFunction,
    pub w4a4_m4_fp8_mma_8w: CuFunction,
    pub w4a4_m7_fp8_mma_8w: CuFunction,
    pub w4a4_m8_fp8_mma_8w: CuFunction,
    pub w4a4_m1_mma_8w_pipe: CuFunction,
    pub w4a4_m2_mma_8w_pipe: CuFunction,
    pub w4a4_m4_mma_8w_pipe: CuFunction,
    pub w4a4_m7_mma_8w_pipe: CuFunction,
    pub w4a4_m8_mma_8w_pipe: CuFunction,
    pub w4a4_m_gen_mma: CuFunction,
    pub w4a4_m_gen: CuFunction,
    pub w4a4_k16: CuFunction,
    pub w4a4_k16_sk: CuFunction,
    pub w4a4_k64: CuFunction,
    pub w4a4_k64_sk: CuFunction,
    pub res_rmsnorm_nvfp4_fast_clr: CuFunction,
    pub gate_proj_sigmoid_q80_f32_fast: CuFunction,
    pub f32_to_nvfp4_soa_4096_fast: CuFunction,
    pub fused_ffn_w4a4_m1_pass1: CuFunction,
    pub fused_ffn_w4a4_m1_mma: CuFunction,
    pub geglu_f32_amax: CuFunction,
    pub f32_to_nvfp4_with_amax: CuFunction,
    // Canonical NVFP4 KV cache kernels
    pub rope_kv_write_nvfp4: CuFunction,
    pub attn_smem_8w_f32_nvfp4: CuFunction,
    pub attn_smem_16w_f32_nvfp4: CuFunction,
    pub attn_prefill_gqa16_nvfp4: CuFunction,
    pub attn_prefill_gqa8_hmma_nvfp4: CuFunction,
    pub attn_prefill_gqa8_hmma_f16acc_nvfp4: CuFunction,
    pub attn_gqa4_sk_nvfp4: CuFunction,
    pub attn_gqa4_sk_m1_nvfp4: CuFunction,
    pub attn_gqa32_sk_hmma_nvfp4: CuFunction,
    pub attn_gqa4_merge_nvfp4: CuFunction,
    pub kv_f16_to_nvfp4: CuFunction,
    pub kv_nvfp4_to_f16: CuFunction,
    // SM100 NVFP4 operator suite
    pub w4a4_k16_sk_det: CuFunction,
    pub splitk_reduce_f32: CuFunction,
    pub sf_pack_128x4: CuFunction,
    pub sf_unpack_128x4: CuFunction,
    pub bf16_to_nvfp4_sr: CuFunction,
    pub f32_to_nvfp4_sr: CuFunction,
    pub bf16_to_nvfp4_2d: CuFunction,
    pub dequant_nvfp4_2d: CuFunction,
    pub wht16_bf16_rows: CuFunction,
    pub w4a4_dual_scale_m: CuFunction,
    pub epilogue_bias_act_nvfp4: CuFunction,
    pub amax_q40: CuFunction,
    pub q40_to_nvfp4_rm: CuFunction,
    pub dspark_rope_pack_kv_nvfp4: CuFunction,
    pub dspark_attn_bidir_nvfp4: CuFunction,
    pub dspark_fc_norm_f32: CuFunction,
}

pub struct NvBackend {
    pub k: NvKernels,
    pub mode: NvMode,
    pub x_ceil: bool,
    pub use_nvfp4_kv: bool,
    pub use_wht: bool,
    pub embd: NvTensor,
    pub layers: Vec<NvLayer>,
    pub d_inv_s: CuDevicePtr,
    pub d_inv_f: CuDevicePtr,
    pub d_p_xq8_s: CuDevicePtr,
    pub d_p_xd8: CuDevicePtr,
    // Dual-quantized NVFP4 activation scratch (small M<=8)
    pub d_xf4: CuDevicePtr,
    pub d_xe4: CuDevicePtr,
    pub d_xgs: CuDevicePtr,
    pub d_ao_f32: CuDevicePtr,
    pub d_ffn_amax: CuDevicePtr,
    // Dual-quantized NVFP4 activation scratch (prefill M<=MAX_PREFILL_M)
    pub d_p_xf4: CuDevicePtr,
    pub d_p_xe4: CuDevicePtr,
    pub d_p_xgs: CuDevicePtr,
    pub d_p_ao_f32: CuDevicePtr,
    pub d_p_sk_part: CuDevicePtr,
    pub nv_weight_bytes: usize,
    pub nv_mma_bytes: usize,
    pub use_fused_m1_ffn: bool,
    pub use_fast_non_gemm: bool,
    pub use_fp8_sim: bool,
}

impl NvBackend {
    pub fn free_all(&self, ctx: &CudaContext) {
        let free_t = |t: &NvTensor| {
            ctx.free(t.fp4_rm);
            ctx.free(t.e4_rm);
            ctx.free(t.mma_qs);
            ctx.free(t.mma_e4);
        };
        free_t(&self.embd);
        for lw in &self.layers {
            free_t(&lw.qkv);
            free_t(&lw.gate);
            free_t(&lw.ao);
            free_t(&lw.fg);
            free_t(&lw.fu);
            free_t(&lw.fd);
            ctx.free(lw.k_fp4);
            ctx.free(lw.k_e4);
            ctx.free(lw.k_gs);
            ctx.free(lw.v_fp4);
            ctx.free(lw.v_e4);
            ctx.free(lw.v_gs);
        }
        ctx.free(self.d_inv_s);
        ctx.free(self.d_inv_f);
        ctx.free(self.d_p_xq8_s);
        ctx.free(self.d_p_xd8);
        ctx.free(self.d_xf4);
        ctx.free(self.d_xe4);
        ctx.free(self.d_xgs);
        ctx.free(self.d_ao_f32);
        ctx.free(self.d_ffn_amax);
        ctx.free(self.d_p_xf4);
        ctx.free(self.d_p_xe4);
        ctx.free(self.d_p_xgs);
        ctx.free(self.d_p_ao_f32);
        ctx.free(self.d_p_sk_part);
    }
}

fn sm_q8(bm: usize, nbuf: usize) -> u32 {
    (nbuf * bm * 128 + nbuf * 4 * bm * 4) as u32
}

fn sm_w4a4_k16(bm: usize) -> u32 {
    (2 * bm * 128 + 2 * 8 * bm * 4) as u32
}

fn sm_w4a4_k64(bm: usize) -> u32 {
    (2 * bm * 128 + 2 * 2 * bm * 4) as u32
}

fn empty_qt(ggml_type: GgmlType, n_out: usize, k_in: usize) -> QuantTensor {
    QuantTensor { ptr: 0, mma_qs: 0, mma_hdr: 0, ggml_type, n_out, k_in }
}

impl SparkTargetEngine {
    pub fn load_nvfp4<P: AsRef<Path>>(path: P, max_ctx: usize) -> Result<Self, String> {
        Self::load_nvfp4_full(path, max_ctx, NvMode::W4A4ExactK16, false, true, false)
    }

    pub fn load_nvfp4_mode<P: AsRef<Path>>(
        path: P,
        max_ctx: usize,
        mode: NvMode,
    ) -> Result<Self, String> {
        Self::load_nvfp4_full(path, max_ctx, mode, false, mode != NvMode::W4A8, false)
    }

    pub fn load_nvfp4_mode_opts<P: AsRef<Path>>(
        path: P,
        max_ctx: usize,
        mode: NvMode,
        use_ceil: bool,
    ) -> Result<Self, String> {
        Self::load_nvfp4_full(path, max_ctx, mode, use_ceil, mode != NvMode::W4A8, false)
    }

    pub fn load_nvfp4_full<P: AsRef<Path>>(
        path: P,
        max_ctx: usize,
        mode: NvMode,
        use_ceil: bool,
        use_nvfp4_kv: bool,
        use_wht: bool,
    ) -> Result<Self, String> {
        Self::load_nvfp4_full_opts(path, max_ctx, mode, use_ceil, use_nvfp4_kv, use_wht, false, false)
    }

    pub fn load_nvfp4_full_opts<P: AsRef<Path>>(
        path: P,
        max_ctx: usize,
        mode: NvMode,
        use_ceil: bool,
        use_nvfp4_kv: bool,
        use_wht: bool,
        weight_scale_search: bool,
        global_scale_search: bool,
    ) -> Result<Self, String> {
        Self::load_nvfp4_full_opts_with_assets(
            path,
            max_ctx,
            mode,
            use_ceil,
            use_nvfp4_kv,
            use_wht,
            weight_scale_search,
            global_scale_search,
            None,
            None,
        )
    }

    pub fn load_nvfp4_full_opts_with_assets<P: AsRef<Path>>(
        path: P,
        max_ctx: usize,
        mode: NvMode,
        use_ceil: bool,
        use_nvfp4_kv: bool,
        use_wht: bool,
        weight_scale_search: bool,
        global_scale_search: bool,
        merge_lora_arg: Option<(&Path, f32)>,
        imp_path_arg: Option<&Path>,
    ) -> Result<Self, String> {
        let gpu_lock = GpuLease::acquire(0, "spark-target-nvfp4")?;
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
        let nvk = NvKernels {
            amax_bf16: ctx.get_fn(module, "nv_amax_bf16")?,
            amax_bf16_rht: ctx.get_fn(module, "nv_amax_bf16_rht")?,
            bf16_to_nvfp4_rm: ctx.get_fn(module, "nv_bf16_to_nvfp4_rm")?,
            bf16_to_nvfp4_search: ctx.get_fn(module, "nv_bf16_to_nvfp4_search")?,
            bf16_search_factors: ctx.get_fn(module, "nv_bf16_search_factors")?,
            amax_q80: ctx.get_fn(module, "nv_amax_q80")?,
            q80_to_nvfp4_rm: ctx.get_fn(module, "nv_q80_to_nvfp4_rm")?,
            q80_to_nvfp4_search: ctx.get_fn(module, "nv_q80_to_nvfp4_search")?,
            pack_nvfp4_to_mma: ctx.get_fn(module, "nv_pack_nvfp4_to_mma")?,
            gate_proj_sigmoid_w4a4: ctx.get_fn(module, "nv_gate_proj_sigmoid_w4a4")?,
            embd_lookup: ctx.get_fn(module, "nv_embd_lookup")?,
            copy_embd_next: ctx.get_fn(module, "nv_copy_embd_next")?,
            embd_lookup_mma: ctx.get_fn(module, "nv_embd_lookup_mma")?,
            copy_embd_next_mma: ctx.get_fn(module, "nv_copy_embd_next_mma")?,
            m1_r4_6op: ctx.get_fn(module, "nv_m1_r4_6op")?,
            m2_r4_6op: ctx.get_fn(module, "nv_m2_r4_6op")?,
            m4_r4_6op: ctx.get_fn(module, "nv_m4_r4_6op")?,
            m7_r4_6op: ctx.get_fn(module, "nv_m7_r4_6op")?,
            m8_r4_6op: ctx.get_fn(module, "nv_m8_r4_6op")?,
            m_gen_6op: ctx.get_fn(module, "nv_m_gen_6op")?,
            fused_ffn_m1_6op: ctx.get_fn(module, "nv_fused_ffn_m1_6op")?,
            res_add_rmsnorm_q81_512: ctx.get_fn(module, "nv_res_add_rmsnorm_q81_512")?,
            precompute_rope_inv_freq: ctx.get_fn(module, "nv_precompute_rope_inv_freq")?,
            rope_kv_and_gate_q80_fused: ctx.get_fn(module, "nv_rope_kv_and_gate_q80_fused")?,
            rope_kv_write_opt: ctx.get_fn(module, "nv_rope_kv_write_opt")?,
            gate_proj_sigmoid_q80_dp4a: ctx.get_fn(module, "nv_gate_proj_sigmoid_q80_dp4a")?,
            gate_proj_sigmoid_q80_soa: ctx.get_fn(module, "nv_gate_proj_sigmoid_q80_soa")?,
            attn_smem_8w_u4: ctx.get_fn(module, "nv_attn_smem_8w_u4")?,
            attn_smem_16w_u4: ctx.get_fn(module, "nv_attn_smem_16w_u4")?,
            argmax_s1_f4: ctx.get_fn(module, "nv_argmax_s1_f4")?,
            res_add_rmsnorm_q81_soa: ctx.get_fn(module, "nv_res_add_rmsnorm_q81_soa")?,
            geglu_exact_q81_soa: ctx.get_fn(module, "nv_geglu_exact_q81_soa")?,
            q81_aos_to_soa: ctx.get_fn(module, "nv_q81_aos_to_soa")?,
            zero_f32_u4: ctx.get_fn(module, "nv_zero_f32_u4")?,
            w4x8_k32_n2: ctx.get_fn(module, "nv_w4x8_k32_n2")?,
            w4x8_k32_n3: ctx.get_fn(module, "nv_w4x8_k32_n3")?,
            w4x8_k32_n2_sk: ctx.get_fn(module, "nv_w4x8_k32_n2_sk")?,
            w4x8_k32_n3_sk: ctx.get_fn(module, "nv_w4x8_k32_n3_sk")?,
            res_rmsnorm_nvfp4_fast: ctx.get_fn(module, "nv_res_rmsnorm_nvfp4_fast")?,
            geglu_nvfp4_fast: ctx.get_fn(module, "nv_geglu_nvfp4_fast")?,
            f32_to_nvfp4_soa_fast: ctx.get_fn(module, "nv_f32_to_nvfp4_soa_fast")?,
            attn_smem_8w_f32_u4: ctx.get_fn(module, "nv_attn_smem_8w_f32_u4")?,
            attn_smem_16w_f32_u4: ctx.get_fn(module, "nv_attn_smem_16w_f32_u4")?,
            attn_prefill_gqa16_f32: ctx.get_fn(module, "nv_attn_prefill_gqa16_f32")?,
            gate_proj_sigmoid_q80_f32: ctx.get_fn(module, "nv_gate_proj_sigmoid_q80_f32")?,
            w4a4_m1: ctx.get_fn(module, "nv_w4a4_m1")?,
            w4a4_m2: ctx.get_fn(module, "nv_w4a4_m2")?,
            w4a4_m4: ctx.get_fn(module, "nv_w4a4_m4")?,
            w4a4_m7: ctx.get_fn(module, "nv_w4a4_m7")?,
            w4a4_m8: ctx.get_fn(module, "nv_w4a4_m8")?,
            w4a4_m7_smem: ctx.get_fn(module, "nv_w4a4_m7_smem")?,
            w4a4_m8_smem: ctx.get_fn(module, "nv_w4a4_m8_smem")?,
            w4a4_m1_mma_8w: ctx.get_fn(module, "nv_w4a4_m1_mma_8w")?,
            w4a4_m2_mma_8w: ctx.get_fn(module, "nv_w4a4_m2_mma_8w")?,
            w4a4_m4_mma_8w: ctx.get_fn(module, "nv_w4a4_m4_mma_8w")?,
            w4a4_m7_mma_8w: ctx.get_fn(module, "nv_w4a4_m7_mma_8w")?,
            w4a4_m8_mma_8w: ctx.get_fn(module, "nv_w4a4_m8_mma_8w")?,
            w4a4_m1_fp8_mma_8w: ctx.get_fn(module, "nv_w4a4_m1_fp8_mma_8w")?,
            w4a4_m2_fp8_mma_8w: ctx.get_fn(module, "nv_w4a4_m2_fp8_mma_8w")?,
            w4a4_m4_fp8_mma_8w: ctx.get_fn(module, "nv_w4a4_m4_fp8_mma_8w")?,
            w4a4_m7_fp8_mma_8w: ctx.get_fn(module, "nv_w4a4_m7_fp8_mma_8w")?,
            w4a4_m8_fp8_mma_8w: ctx.get_fn(module, "nv_w4a4_m8_fp8_mma_8w")?,
            w4a4_m1_mma_8w_pipe: ctx.get_fn(module, "nv_w4a4_m1_mma_8w_pipe")?,
            w4a4_m2_mma_8w_pipe: ctx.get_fn(module, "nv_w4a4_m2_mma_8w_pipe")?,
            w4a4_m4_mma_8w_pipe: ctx.get_fn(module, "nv_w4a4_m4_mma_8w_pipe")?,
            w4a4_m7_mma_8w_pipe: ctx.get_fn(module, "nv_w4a4_m7_mma_8w_pipe")?,
            w4a4_m8_mma_8w_pipe: ctx.get_fn(module, "nv_w4a4_m8_mma_8w_pipe")?,
            w4a4_m_gen_mma: ctx.get_fn(module, "nv_w4a4_m_gen_mma")?,
            w4a4_m_gen: ctx.get_fn(module, "nv_w4a4_m_gen")?,
            w4a4_k16: ctx.get_fn(module, "nv_w4a4_k16")?,
            w4a4_k16_sk: ctx.get_fn(module, "nv_w4a4_k16_sk")?,
            w4a4_k64: ctx.get_fn(module, "nv_w4a4_k64")?,
            w4a4_k64_sk: ctx.get_fn(module, "nv_w4a4_k64_sk")?,
            res_rmsnorm_nvfp4_fast_clr: ctx.get_fn(module, "nv_res_rmsnorm_nvfp4_fast_clr")?,
            gate_proj_sigmoid_q80_f32_fast: ctx.get_fn(module, "nv_gate_proj_sigmoid_q80_f32_fast")?,
            f32_to_nvfp4_soa_4096_fast: ctx.get_fn(module, "nv_f32_to_nvfp4_soa_4096_fast")?,
            fused_ffn_w4a4_m1_pass1: ctx.get_fn(module, "nv_fused_ffn_w4a4_m1_pass1")?,
            fused_ffn_w4a4_m1_mma: ctx.get_fn(module, "nv_fused_ffn_w4a4_m1_mma")?,
            geglu_f32_amax: ctx.get_fn(module, "nv_geglu_f32_amax")?,
            f32_to_nvfp4_with_amax: ctx.get_fn(module, "nv_f32_to_nvfp4_with_amax")?,
            rope_kv_write_nvfp4: ctx.get_fn(module, "nv_rope_kv_write_nvfp4")?,
            attn_smem_8w_f32_nvfp4: ctx.get_fn(module, "nv_attn_smem_8w_f32_nvfp4")?,
            attn_smem_16w_f32_nvfp4: ctx.get_fn(module, "nv_attn_smem_16w_f32_nvfp4")?,
            attn_prefill_gqa16_nvfp4: ctx.get_fn(module, "nv_attn_prefill_gqa16_nvfp4")?,
            attn_prefill_gqa8_hmma_nvfp4: ctx.get_fn(module, "nv_attn_prefill_gqa8_hmma_nvfp4")?,
            attn_prefill_gqa8_hmma_f16acc_nvfp4: ctx.get_fn(module, "nv_attn_prefill_gqa8_hmma_f16acc_nvfp4")?,
            attn_gqa4_sk_nvfp4: ctx.get_fn(module, "nv_attn_gqa4_sk_nvfp4")?,
            attn_gqa4_sk_m1_nvfp4: ctx.get_fn(module, "nv_attn_gqa4_sk_m1_nvfp4")?,
            attn_gqa32_sk_hmma_nvfp4: ctx.get_fn(module, "nv_attn_gqa32_sk_hmma_nvfp4")?,
            attn_gqa4_merge_nvfp4: ctx.get_fn(module, "nv_attn_gqa4_merge_nvfp4")?,
            kv_f16_to_nvfp4: ctx.get_fn(module, "nv_kv_f16_to_nvfp4")?,
            kv_nvfp4_to_f16: ctx.get_fn(module, "nv_kv_nvfp4_to_f16")?,
            w4a4_k16_sk_det: ctx.get_fn(module, "nv_w4a4_k16_sk_det")?,
            splitk_reduce_f32: ctx.get_fn(module, "nv_splitk_reduce_f32")?,
            sf_pack_128x4: ctx.get_fn(module, "nv_sf_pack_128x4")?,
            sf_unpack_128x4: ctx.get_fn(module, "nv_sf_unpack_128x4")?,
            bf16_to_nvfp4_sr: ctx.get_fn(module, "nv_bf16_to_nvfp4_sr")?,
            f32_to_nvfp4_sr: ctx.get_fn(module, "nv_f32_to_nvfp4_sr")?,
            bf16_to_nvfp4_2d: ctx.get_fn(module, "nv_bf16_to_nvfp4_2d")?,
            dequant_nvfp4_2d: ctx.get_fn(module, "nv_dequant_nvfp4_2d")?,
            wht16_bf16_rows: ctx.get_fn(module, "nv_wht16_bf16_rows")?,
            w4a4_dual_scale_m: ctx.get_fn(module, "nv_w4a4_dual_scale_m")?,
            epilogue_bias_act_nvfp4: ctx.get_fn(module, "nv_epilogue_bias_act_nvfp4")?,
            amax_q40: ctx.get_fn(module, "nv_amax_q40")?,
            q40_to_nvfp4_rm: ctx.get_fn(module, "nv_q40_to_nvfp4_rm")?,
            dspark_rope_pack_kv_nvfp4: ctx.get_fn(module, "nv_dspark_rope_pack_kv_nvfp4")?,
            dspark_attn_bidir_nvfp4: ctx.get_fn(module, "nv_dspark_attn_bidir_nvfp4")?,
            dspark_fc_norm_f32: ctx.get_fn(module, "nv_dspark_fc_norm_f32")?,
        };
        ctx.set_max_dynamic_smem(nvk.w4x8_k32_n2, sm_q8(64, 2) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4x8_k32_n3, sm_q8(64, 3) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4x8_k32_n2_sk, sm_q8(64, 2) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4x8_k32_n3_sk, sm_q8(64, 3) as i32)?;
        ctx.set_max_dynamic_smem(nvk.geglu_nvfp4_fast, (FFN * 4) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4a4_k16, sm_w4a4_k16(64) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4a4_k16_sk, sm_w4a4_k16(64) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4a4_k16_sk_det, sm_w4a4_k16(64) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4a4_k64, sm_w4a4_k64(64) as i32)?;
        ctx.set_max_dynamic_smem(nvk.w4a4_k64_sk, sm_w4a4_k64(64) as i32)?;

        let src_path = path.as_ref();
        let from_hf_bf16 = src_path.is_dir();
        if !from_hf_bf16 && global_scale_search {
            return Err("NVFP4 global scale search requires a BF16 safetensors directory".to_string());
        }
        let d_am = ctx.alloc(4)?;
        const NV_SEARCH_FACTORS: [f32; 8] = [0.80, 0.90, 0.95, 1.0, 1.05, 1.10, 1.20, 1.3333334];
        let search_global = from_hf_bf16 && weight_scale_search && global_scale_search;
        let search_radius_opt: i32 = std::env::var("SPARK_NVFP4_SEARCH_RADIUS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(if imp_path_arg.is_some() { 2 } else { 1 })
            .clamp(0, 4);
        let d_search_factors = if search_global { ctx.alloc(8 * 4)? } else { 0 };
        let d_search_err = if search_global { ctx.alloc(8 * 4)? } else { 0 };
        if search_global {
            let fb: Vec<u8> = NV_SEARCH_FACTORS.iter().flat_map(|v| v.to_le_bytes()).collect();
            ctx.htod_sync(d_search_factors, &fb)?;
        }
        let bf16_search_fn = nvk.bf16_to_nvfp4_search;
        let bf16_factors_fn = nvk.bf16_search_factors;
        let merge_lora: Option<(crate::lora::LoraAdapter, CuFunction, f32)> =
            if from_hf_bf16 {
                if let Ok(p) = std::env::var("SPARK_NVFP4_MERGE_LORA")
                    && !p.trim().is_empty()
                {
                    let adapter = crate::lora::LoraAdapter::load(&ctx, "merge", p.trim())?;
                    let lfn = ctx.get_fn(module, "nv_merge_lora_bf16")?;
                    let lscale: f32 = std::env::var("SPARK_NVFP4_MERGE_LORA_SCALE")
                        .ok()
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(1.0f32);
                    println!("[nvfp4] merging LoRA from {} (alpha={} max_rank={} scale={lscale})", p.trim(), adapter.alpha, adapter.max_rank);
                    Some((adapter, lfn, lscale))
                } else if let Some((lp, lscale)) = merge_lora_arg {
                    let adapter = crate::lora::LoraAdapter::load(&ctx, "merge", lp)?;
                    let lfn = ctx.get_fn(module, "nv_merge_lora_bf16")?;
                    println!("[nvfp4] merging LoRA from {} (alpha={} max_rank={} scale={lscale})", lp.display(), adapter.alpha, adapter.max_rank);
                    Some((adapter, lfn, lscale))
                } else {
                    None
                }
            } else {
                None
            };
        let imp_path_resolved: Option<std::path::PathBuf> =
            if from_hf_bf16 && weight_scale_search {
                match std::env::var("SPARK_NVFP4_IMP_PATH") {
                    Ok(p) if !p.trim().is_empty() => Some(std::path::PathBuf::from(p.trim())),
                    _ => imp_path_arg.map(|p| p.to_path_buf()),
                }
            } else {
                None
            };
        let imp_tables: Option<Vec<[Vec<f32>; 4]>> = match imp_path_resolved {
            Some(p) => {
                let bytes = std::fs::read(&p).map_err(|e| format!("read SPARK_NVFP4_IMP_PATH {}: {e}", p.display()))?;
                let hdr = 24usize;
                let per_layer_f32 = H + Q_DIM + H + FFN;
                let expect = hdr + N_LAYERS * per_layer_f32 * 4;
                if bytes.len() != expect || &bytes[0..4] != b"NVIM" {
                    return Err(format!("invalid NVIM file {}: len={} (expect {expect})", p.display(), bytes.len()));
                }
                let imp_pow: f32 = std::env::var("SPARK_NVFP4_IMP_POWER")
                    .ok()
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.5f32)
                    .clamp(0.0, 2.0);
                let mut tables = Vec::with_capacity(N_LAYERS);
                let mut off = hdr;
                let mut take = |n: usize| -> Vec<f32> {
                    let raw: Vec<f32> = bytes[off..off + n * 4]
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]).max(1e-6).powf(imp_pow))
                        .collect();
                    off += n * 4;
                    let mean = raw.iter().copied().sum::<f32>() / (raw.len().max(1) as f32);
                    let inv = if mean > 0.0 { 1.0 / mean } else { 1.0 };
                    raw.into_iter().map(|v| v * inv).collect()
                };
                for _ in 0..N_LAYERS {
                    tables.push([take(H), take(Q_DIM), take(H), take(FFN)]);
                }
                Some(tables)
            }
            _ => None,
        };
        let mut nv_weight_bytes = 0usize;
        let mut nv_mma_bytes = 0usize;
        let mut total_w = 0usize;
        let amax_bf16_fn = nvk.amax_bf16;
        let amax_bf16_rht_fn = nvk.amax_bf16_rht;
        let bf16_to_nv_fn = nvk.bf16_to_nvfp4_rm;
        let amax_fn = nvk.amax_q80;
        let to_nv_fn = nvk.q80_to_nvfp4_rm;
        let q80_search_fn = nvk.q80_to_nvfp4_search;
        let pack_nv_fn = nvk.pack_nvfp4_to_mma;
        let ci_val = if use_ceil { 1i32 } else { 0i32 };
        let use_nvfp4_kv = use_nvfp4_kv && mode != NvMode::W4A8;
        let alloc_nv_kv = |cap: usize| -> Result<(u64, u64, u64, u64, u64, u64, u64, u64, usize, usize, usize, usize), String> {
            if use_nvfp4_kv {
                let fp4_b = cap * N_KV_HEADS * (HEAD_DIM / 2);
                let e4_b = cap * N_KV_HEADS * (HEAD_DIM / 16);
                let gs_b = cap * N_KV_HEADS * 4;
                let k_fp4 = ctx.alloc(fp4_b)?;
                let k_e4 = ctx.alloc(e4_b)?;
                let k_gs = ctx.alloc(gs_b)?;
                let v_fp4 = ctx.alloc(fp4_b)?;
                let v_e4 = ctx.alloc(e4_b)?;
                let v_gs = ctx.alloc(gs_b)?;
                ctx.zero_async(k_fp4, fp4_b)?;
                ctx.zero_async(k_e4, e4_b)?;
                ctx.zero_async(k_gs, gs_b)?;
                ctx.zero_async(v_fp4, fp4_b)?;
                ctx.zero_async(v_e4, e4_b)?;
                ctx.zero_async(v_gs, gs_b)?;
                Ok((0, 0, k_fp4, k_e4, k_gs, v_fp4, v_e4, v_gs, fp4_b, e4_b, gs_b, (fp4_b + e4_b + gs_b) * 2))
            } else {
                let kv_bytes = cap * KV_DIM * 2;
                let k_cache = ctx.alloc(kv_bytes)?;
                let v_cache = ctx.alloc(kv_bytes)?;
                ctx.zero_async(k_cache, kv_bytes)?;
                ctx.zero_async(v_cache, kv_bytes)?;
                Ok((k_cache, v_cache, 0, 0, 0, 0, 0, 0, 0, 0, 0, kv_bytes * 2))
            }
        };

        let mut layers = Vec::with_capacity(N_LAYERS);
        let mut nv_layers = Vec::with_capacity(N_LAYERS);
        let mut total_kv = 0usize;
        let (embd, output_norm) = if from_hf_bf16 {
            let mut convert_nv_bf16 = |raw: u64, n_out: usize, k_in: usize, pack_mma: bool, apply_wht: bool, imp_slice: Option<&[f32]>, name: &str| -> Result<NvTensor, String> {
                if k_in % 64 != 0 || (pack_mma && n_out % 16 != 0) {
                    ctx.free(raw);
                    return Err(format!("NVFP4 shape mismatch for {name}: [{n_out}, {k_in}]"));
                }
                let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, ci_val);
                let mut rht_i = if apply_wht { 1i32 } else { 0i32 };
                let nb16 = k_in / 16;
                let total_elems = (n_out * k_in) as u64;
                ctx.zero_async(d_am, 4)?;
                if apply_wht {
                    ctx.launch(amax_bf16_rht_fn, (256, 1, 1), (256, 1, 1), 0, &mut [
                        (&raw as *const u64) as *mut c_void,
                        (&d_am as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                    ])?;
                } else {
                    ctx.launch(amax_bf16_fn, (256, 1, 1), (256, 1, 1), 0, &mut [
                        (&raw as *const u64) as *mut c_void,
                        (&d_am as *const u64) as *mut c_void,
                        (&total_elems as *const u64) as *mut c_void,
                    ])?;
                }
                let mut am_b = [0u8; 4];
                ctx.dtoh_sync(&mut am_b, d_am)?;
                let am = f32::from_le_bytes(am_b);
                let mut g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
                let fp4_bytes = n_out * (k_in / 2);
                let e4_bytes = n_out * nb16;
                let fp4_rm = ctx.alloc(fp4_bytes)?;
                let e4_rm = ctx.alloc(e4_bytes)?;
                let d_imp = if let Some(imp_v) = imp_slice {
                    if imp_v.len() != k_in {
                        ctx.free(fp4_rm);
                        ctx.free(e4_rm);
                        ctx.free(raw);
                        return Err(format!("imp len mismatch for {name}: {} != {k_in}", imp_v.len()));
                    }
                    let ptr = ctx.alloc(imp_v.len() * 4)?;
                    let bytes: Vec<u8> = imp_v.iter().flat_map(|x| x.to_le_bytes()).collect();
                    ctx.htod_sync(ptr, &bytes)?;
                    ptr
                } else {
                    0u64
                };
                let mut search_radius = if search_global { 1i32 } else { 0i32 };
                if search_global && am > 0.0 {
                    ctx.zero_async(d_search_err, 8 * 4)?;
                    let mut nf_i = NV_SEARCH_FACTORS.len() as i32;
                    ctx.launch(bf16_factors_fn, (256, 1, 1), (256, 1, 1), 0, &mut [
                        (&raw as *const u64) as *mut c_void,
                        (&d_imp as *const u64) as *mut c_void,
                        (&d_search_err as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                        (&d_search_factors as *const u64) as *mut c_void,
                        (&mut nf_i as *mut i32) as *mut c_void,
                        (&g_w as *const f32) as *mut c_void,
                        (&mut ci as *mut i32) as *mut c_void,
                        (&mut search_radius as *mut i32) as *mut c_void,
                        (&mut rht_i as *mut i32) as *mut c_void,
                    ])?;
                    let mut eb = [0u8; 32];
                    ctx.dtoh_sync(&mut eb, d_search_err)?;
                    let mut best_i = 3usize;
                    let mut best_v = f32::INFINITY;
                    for j in 0..NV_SEARCH_FACTORS.len() {
                        let v = f32::from_le_bytes(eb[j * 4..j * 4 + 4].try_into().unwrap());
                        if v.is_finite() && v < best_v {
                            best_v = v;
                            best_i = j;
                        }
                    }
                    g_w *= NV_SEARCH_FACTORS[best_i];
                }
                search_radius = if weight_scale_search { search_radius_opt } else { 0i32 };
                if weight_scale_search || apply_wht {
                    ctx.launch(bf16_search_fn, (((n_out * nb16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&raw as *const u64) as *mut c_void,
                        (&fp4_rm as *const u64) as *mut c_void,
                        (&e4_rm as *const u64) as *mut c_void,
                        (&d_imp as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                        (&g_w as *const f32) as *mut c_void,
                        (&mut ci as *mut i32) as *mut c_void,
                        (&mut search_radius as *mut i32) as *mut c_void,
                        (&mut rht_i as *mut i32) as *mut c_void,
                    ])?;
                } else {
                    ctx.launch(bf16_to_nv_fn, (((n_out * nb16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&raw as *const u64) as *mut c_void,
                        (&fp4_rm as *const u64) as *mut c_void,
                        (&e4_rm as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                        (&g_w as *const f32) as *mut c_void,
                        (&mut ci as *mut i32) as *mut c_void,
                    ])?;
                }
                if d_imp != 0 {
                    ctx.sync()?;
                    ctx.free(d_imp);
                }
                let (mut fp4_out, mut e4_out) = (fp4_rm, e4_rm);
                let (mut mma_qs, mut mma_e4) = (0u64, 0u64);
                if pack_mma {
                    let n_tiles = n_out / 16;
                    let n_pairs = k_in / 64;
                    let qs_b = n_tiles * n_pairs * 32 * 16;
                    let e4t_b = n_out.div_ceil(128) * n_pairs * 512;
                    mma_qs = ctx.alloc(qs_b)?;
                    mma_e4 = ctx.alloc(e4t_b)?;
                    ctx.launch(pack_nv_fn, (((n_tiles * n_pairs * 32) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&fp4_rm as *const u64) as *mut c_void,
                        (&e4_rm as *const u64) as *mut c_void,
                        (&mma_qs as *const u64) as *mut c_void,
                        (&mma_e4 as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                    ])?;
                    nv_mma_bytes += qs_b + e4t_b;
                    if mode != NvMode::W4A8 {
                        // Single-copy unified storage: drop row-major duplicate after packing to SM100 128x4 MMA layout!
                        ctx.sync()?;
                        ctx.free(fp4_rm);
                        ctx.free(e4_rm);
                        fp4_out = 0;
                        e4_out = 0;
                    }
                }
                ctx.sync()?;
                ctx.free(raw);
                if fp4_out != 0 {
                    nv_weight_bytes += fp4_bytes + e4_bytes;
                }
                Ok(NvTensor { fp4_rm: fp4_out, e4_rm: e4_out, mma_qs, mma_e4, g_w, n_out, k_in })
            };
            let store = SafetensorsStore::open_dir(src_path)?;
            let load_hf_bf16_gpu = |name: &str| -> Result<(u64, usize, usize), String> {
                let (meta, bytes) = store.read_raw(name)?;
                if meta.dtype != SafetensorDtype::BF16 || meta.shape.len() != 2 {
                    return Err(format!("expected 2D BF16 safetensor for {name}, got {:?} {:?}", meta.dtype, meta.shape));
                }
                let ptr = ctx.alloc(bytes.len())?;
                ctx.htod_async(ptr, &bytes)?;
                ctx.sync()?;
                Ok((ptr, meta.shape[0], meta.shape[1]))
            };
            let load_hf_norm_f32 = |name: &str| -> Result<(u64, usize), String> {
                let (meta, bytes) = store.read_raw(name)?;
                let f32_bytes: Vec<u8> = match meta.dtype {
                    SafetensorDtype::F32 => bytes,
                    SafetensorDtype::BF16 => bytes
                        .chunks_exact(2)
                        .flat_map(|c| {
                            let u = u16::from_le_bytes([c[0], c[1]]);
                            ((u as u32) << 16).to_le_bytes()
                        })
                        .collect(),
                    other => return Err(format!("unsupported norm dtype {other:?} for {name}")),
                };
                let ptr = ctx.alloc(f32_bytes.len())?;
                ctx.htod_async(ptr, &f32_bytes)?;
                ctx.sync()?;
                Ok((ptr, f32_bytes.len()))
            };
            let (ep, en, ek) = load_hf_bf16_gpu("model.embedding.weight")?;
            let embd = convert_nv_bf16(ep, en, ek, true, false, None, "model.embedding.weight")?;
            let (output_norm, on_b) = load_hf_norm_f32("model.norm.weight")?;
            total_w += on_b;
            for l in 0..N_LAYERS {
                let (attn_norm, an_b) = load_hf_norm_f32(&format!("model.layers.{l}.input_layernorm.weight"))?;
                let (qp, qn, qk) = load_hf_bf16_gpu(&format!("model.layers.{l}.self_attn.q_k_v_proj.weight"))?;
                let (gp, gn, gk) = load_hf_bf16_gpu(&format!("model.layers.{l}.self_attn.g_proj.weight"))?;
                let (ap, an, ak) = load_hf_bf16_gpu(&format!("model.layers.{l}.self_attn.out_proj.weight"))?;
                let (ffn_norm, fn_b) = load_hf_norm_f32(&format!("model.layers.{l}.post_attention_layernorm.weight"))?;
                let (fp, fn_, fk) = load_hf_bf16_gpu(&format!("model.layers.{l}.mlp.gate_proj.weight"))?;
                let (up, un, uk) = load_hf_bf16_gpu(&format!("model.layers.{l}.mlp.up_proj.weight"))?;
                let (dp, dn, dk) = load_hf_bf16_gpu(&format!("model.layers.{l}.mlp.down_proj.weight"))?;
                if let Some((ref adapter, lfn, lscale)) = merge_lora {
                    let ll = &adapter.layers[l];
                    let merge_one = |w_ptr: u64, proj_opt: &Option<crate::lora::LoraProjection>, n_out: usize, k_in: usize| -> Result<(), String> {
                        if let Some(p) = proj_opt {
                            let mut ni = n_out as i32;
                            let mut ki = k_in as i32;
                            let mut ri = p.rank as i32;
                            let mut sc = adapter.effective_scale(lscale, p.rank);
                            let tot = (n_out * k_in) as u32;
                            ctx.launch(lfn, (tot.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                                (&w_ptr as *const u64) as *mut c_void,
                                (&p.a_f16 as *const u64) as *mut c_void,
                                (&p.b_f16 as *const u64) as *mut c_void,
                                (&mut ni as *mut i32) as *mut c_void,
                                (&mut ki as *mut i32) as *mut c_void,
                                (&mut ri as *mut i32) as *mut c_void,
                                (&mut sc as *mut f32) as *mut c_void,
                            ])?;
                        }
                        Ok(())
                    };
                    merge_one(qp, &ll.attn_qkv, qn, qk)?;
                    merge_one(ap, &ll.attn_output, an, ak)?;
                    merge_one(fp, &ll.ffn_gate, fn_, fk)?;
                    merge_one(up, &ll.ffn_up, un, uk)?;
                    merge_one(dp, &ll.ffn_down, dn, dk)?;
                    ctx.sync()?;
                }
                let imp_l = imp_tables.as_ref().map(|t| &t[l]);
                let qkv = convert_nv_bf16(qp, qn, qk, true, use_wht, imp_l.map(|t| t[0].as_slice()), &format!("blk.{l}.q_k_v_proj"))?;
                let gate = convert_nv_bf16(gp, gn, gk, false, use_wht, imp_l.map(|t| t[0].as_slice()), &format!("blk.{l}.g_proj"))?;
                let ao = convert_nv_bf16(ap, an, ak, true, use_wht, imp_l.map(|t| t[1].as_slice()), &format!("blk.{l}.out_proj"))?;
                let fg = convert_nv_bf16(fp, fn_, fk, true, use_wht, imp_l.map(|t| t[2].as_slice()), &format!("blk.{l}.gate_proj"))?;
                let fu = convert_nv_bf16(up, un, uk, true, use_wht, imp_l.map(|t| t[2].as_slice()), &format!("blk.{l}.up_proj"))?;
                let fd = convert_nv_bf16(dp, dn, dk, true, use_wht, imp_l.map(|t| t[3].as_slice()), &format!("blk.{l}.down_proj"))?;
                if mode == NvMode::W4A8 {
                    ctx.free(gate.fp4_rm);
                    ctx.free(gate.e4_rm);
                    return Err("NvMode::W4A8 requires Q8_0 GGUF (hybrid gate); use NvMode::W4A4ExactK16 for BF16 safetensors".to_string());
                }
                total_w += an_b + fn_b;
                let is_sliding = (l % 4) != 3;
                let cache_cap = if is_sliding { 1024 } else { max_ctx };
                let (k_cache, v_cache, k_fp4, k_e4, k_gs, v_fp4, v_e4, v_gs, kv_fp4_bytes, kv_e4_bytes, kv_gs_bytes, layer_kv_b) = alloc_nv_kv(cache_cap)?;
                total_kv += layer_kv_b;
                nv_layers.push(NvLayer { qkv, gate, ao, fg, fu, fd, k_fp4, k_e4, k_gs, v_fp4, v_e4, v_gs, kv_fp4_bytes, kv_e4_bytes, kv_gs_bytes });
                layers.push(LayerWeights {
                    attn_norm,
                    attn_qkv: empty_qt(GgmlType::Q8_0, qn, qk),
                    attn_gate: empty_qt(GgmlType::Q8_0, gn, gk),
                    attn_out: empty_qt(GgmlType::Q8_0, an, ak),
                    ffn_norm,
                    ffn_gate: empty_qt(GgmlType::Q8_0, fn_, fk),
                    ffn_up: empty_qt(GgmlType::Q8_0, un, uk),
                    ffn_down: empty_qt(GgmlType::Q8_0, dn, dk),
                    is_sliding,
                    rope_dim: if is_sliding { 256 } else { 64 },
                    rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
                    k_cache,
                    v_cache,
                    cache_cap,
                });
            }
            if let Some((mut adapter, _, _)) = merge_lora {
                adapter.destroy(&ctx);
            }
            (embd, output_norm)
        } else {
            let mut convert_nv = |raw: u64, ty: GgmlType, n_out: usize, k_in: usize, pack_mma: bool, name: &str| -> Result<NvTensor, String> {
                if ty != GgmlType::Q8_0 {
                    ctx.free(raw);
                    return Err(format!("NVFP4 loader expects Q8_0 tensor for {name}, got {ty:?}"));
                }
                if k_in % 64 != 0 || (pack_mma && n_out % 16 != 0) {
                    ctx.free(raw);
                    return Err(format!("NVFP4 shape mismatch for {name}: [{n_out}, {k_in}]"));
                }
                let nb16 = k_in / 16;
                ctx.zero_async(d_am, 4)?;
                let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, ci_val);
                ctx.launch(amax_fn, (256, 1, 1), (256, 1, 1), 0, &mut [
                    (&raw as *const u64) as *mut c_void,
                    (&d_am as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void,
                    (&mut ki as *mut i32) as *mut c_void,
                ])?;
                let mut am_b = [0u8; 4];
                ctx.dtoh_sync(&mut am_b, d_am)?;
                let am = f32::from_le_bytes(am_b);
                let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
                let fp4_bytes = n_out * (k_in / 2);
                let e4_bytes = n_out * nb16;
                let fp4_rm = ctx.alloc(fp4_bytes)?;
                let e4_rm = ctx.alloc(e4_bytes)?;
                if weight_scale_search {
                    let mut qrad = search_radius_opt;
                    ctx.launch(q80_search_fn, (((n_out * nb16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&raw as *const u64) as *mut c_void,
                        (&fp4_rm as *const u64) as *mut c_void,
                        (&e4_rm as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                        (&g_w as *const f32) as *mut c_void,
                        (&mut ci as *mut i32) as *mut c_void,
                        (&mut qrad as *mut i32) as *mut c_void,
                    ])?;
                } else {
                    ctx.launch(to_nv_fn, (((n_out * nb16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&raw as *const u64) as *mut c_void,
                        (&fp4_rm as *const u64) as *mut c_void,
                        (&e4_rm as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                        (&g_w as *const f32) as *mut c_void,
                        (&mut ci as *mut i32) as *mut c_void,
                    ])?;
                }
                let (mut fp4_out, mut e4_out) = (fp4_rm, e4_rm);
                let (mut mma_qs, mut mma_e4) = (0u64, 0u64);
                if pack_mma {
                    let n_tiles = n_out / 16;
                    let n_pairs = k_in / 64;
                    let qs_b = n_tiles * n_pairs * 32 * 16;
                    let e4t_b = n_out.div_ceil(128) * n_pairs * 512;
                    mma_qs = ctx.alloc(qs_b)?;
                    mma_e4 = ctx.alloc(e4t_b)?;
                    ctx.launch(pack_nv_fn, (((n_tiles * n_pairs * 32) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&fp4_rm as *const u64) as *mut c_void,
                        (&e4_rm as *const u64) as *mut c_void,
                        (&mma_qs as *const u64) as *mut c_void,
                        (&mma_e4 as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                    ])?;
                    nv_mma_bytes += qs_b + e4t_b;
                    if mode != NvMode::W4A8 {
                        // Single-copy unified storage: drop row-major duplicate after packing to SM100 128x4 MMA layout!
                        ctx.sync()?;
                        ctx.free(fp4_rm);
                        ctx.free(e4_rm);
                        fp4_out = 0;
                        e4_out = 0;
                    }
                }
                ctx.sync()?;
                ctx.free(raw);
                if fp4_out != 0 {
                    nv_weight_bytes += fp4_bytes + e4_bytes;
                }
                Ok(NvTensor { fp4_rm: fp4_out, e4_rm: e4_out, mma_qs, mma_e4, g_w, n_out, k_in })
            };
            let mut gguf = GgufFile::open(src_path)?;
            let mut load_raw = |name: &str| -> Result<(u64, GgmlType, usize, usize, usize), String> {
                let (info, bytes) = gguf.read_tensor_bytes(name)?;
                let ptr = ctx.alloc(bytes.len())?;
                ctx.htod_async(ptr, &bytes)?;
                ctx.sync()?;
                let k_in = info.dims[0];
                let n_out = if info.dims.len() >= 2 { info.dims[1] } else { 1 };
                Ok((ptr, info.ggml_type, n_out, k_in, bytes.len()))
            };
            let (embd_raw, embd_ty, embd_n, embd_k, _) = load_raw("token_embd.weight")?;
            let embd = convert_nv(embd_raw, embd_ty, embd_n, embd_k, mode != NvMode::W4A8, "token_embd.weight")?;
            let (output_norm, on_ty, _, _, on_b) = load_raw("output_norm.weight")?;
            if on_ty != GgmlType::F32 {
                return Err(format!("unsupported output_norm dtype {on_ty:?} (expected F32)"));
            }
            total_w += on_b;
            for l in 0..N_LAYERS {
                let (attn_norm, an_ty, _, _, an_b) = load_raw(&format!("blk.{l}.attn_norm.weight"))?;
                if an_ty != GgmlType::F32 {
                    return Err(format!("unsupported blk.{l}.attn_norm dtype {an_ty:?}"));
                }
                let (qp, qty, qn, qk, _) = load_raw(&format!("blk.{l}.attn_qkv.weight"))?;
                let (gp, gty, gn, gk, gb) = load_raw(&format!("blk.{l}.attn_gate.weight"))?;
                if gty != GgmlType::Q8_0 {
                    return Err(format!("NVFP4 loader expects Q8_0 attn_gate at layer {l}, got {gty:?}"));
                }
                let (ap, aty, an, ak, _) = load_raw(&format!("blk.{l}.attn_output.weight"))?;
                let (ffn_norm, fn_ty, _, _, fn_b) = load_raw(&format!("blk.{l}.ffn_norm.weight"))?;
                if fn_ty != GgmlType::F32 {
                    return Err(format!("unsupported blk.{l}.ffn_norm dtype {fn_ty:?}"));
                }
                let (fp, fty, fn_, fk, _) = load_raw(&format!("blk.{l}.ffn_gate.weight"))?;
                let (up, uty, un, uk, _) = load_raw(&format!("blk.{l}.ffn_up.weight"))?;
                let (dp, dty, dn, dk, _) = load_raw(&format!("blk.{l}.ffn_down.weight"))?;
                let qkv = convert_nv(qp, qty, qn, qk, true, &format!("blk.{l}.attn_qkv.weight"))?;
                let gate = if mode == NvMode::W4A8 {
                    NvTensor { fp4_rm: 0, e4_rm: 0, mma_qs: 0, mma_e4: 0, g_w: 1.0, n_out: gn, k_in: gk }
                } else {
                    convert_nv(gp, gty, gn, gk, false, &format!("blk.{l}.attn_gate.weight"))?
                };
                let ao = convert_nv(ap, aty, an, ak, true, &format!("blk.{l}.attn_output.weight"))?;
                let fg = convert_nv(fp, fty, fn_, fk, true, &format!("blk.{l}.ffn_gate.weight"))?;
                let fu = convert_nv(up, uty, un, uk, true, &format!("blk.{l}.ffn_up.weight"))?;
                let fd = convert_nv(dp, dty, dn, dk, true, &format!("blk.{l}.ffn_down.weight"))?;
                total_w += an_b + fn_b + if mode == NvMode::W4A8 { gb } else { 0 };
                let is_sliding = (l % 4) != 3;
                let cache_cap = if is_sliding { 1024 } else { max_ctx };
                let (k_cache, v_cache, k_fp4, k_e4, k_gs, v_fp4, v_e4, v_gs, kv_fp4_bytes, kv_e4_bytes, kv_gs_bytes, layer_kv_b) = alloc_nv_kv(cache_cap)?;
                total_kv += layer_kv_b;
                nv_layers.push(NvLayer { qkv, gate, ao, fg, fu, fd, k_fp4, k_e4, k_gs, v_fp4, v_e4, v_gs, kv_fp4_bytes, kv_e4_bytes, kv_gs_bytes });
                layers.push(LayerWeights {
                    attn_norm,
                    attn_qkv: empty_qt(GgmlType::Q8_0, qn, qk),
                    attn_gate: QuantTensor {
                        ptr: if mode == NvMode::W4A8 { gp } else { 0 },
                        mma_qs: 0,
                        mma_hdr: 0,
                        ggml_type: gty,
                        n_out: gn,
                        k_in: gk,
                    },
                    attn_out: empty_qt(GgmlType::Q8_0, an, ak),
                    ffn_norm,
                    ffn_gate: empty_qt(GgmlType::Q8_0, fn_, fk),
                    ffn_up: empty_qt(GgmlType::Q8_0, un, uk),
                    ffn_down: empty_qt(GgmlType::Q8_0, dn, dk),
                    is_sliding,
                    rope_dim: if is_sliding { 256 } else { 64 },
                    rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
                    k_cache,
                    v_cache,
                    cache_cap,
                });
            }
            (embd, output_norm)
        };
        let embd_n = embd.n_out;
        let embd_k = embd.k_in;
        ctx.free(d_am);
        if d_search_factors != 0 { ctx.free(d_search_factors); }
        if d_search_err != 0 { ctx.free(d_search_err); }
        let total_w_final = total_w + nv_weight_bytes + nv_mma_bytes;

        let d_inv_s = ctx.alloc(128 * 4)?;
        let d_inv_f = ctx.alloc(32 * 4)?;
        ctx.launch(nvk.precompute_rope_inv_freq, (1, 1, 1), (128, 1, 1), 0, &mut [
            (&d_inv_s as *const u64) as *mut c_void,
            (&d_inv_f as *const u64) as *mut c_void,
        ])?;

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
        let d_xf4 = ctx.alloc(max_m * (FFN / 2))?;
        let d_xe4 = ctx.alloc(max_m * (FFN / 32) * 2)?;
        let d_xgs = ctx.alloc(max_m * 4)?;
        let d_ao_f32 = ctx.alloc(max_m * Q_DIM * 4)?;
        let d_ffn_amax = ctx.alloc(max_m * 4)?;
        ctx.zero_async(d_ffn_amax, max_m * 4)?;
        let lora_tmp_rank = MAX_LORA_RANK;
        let d_lora_tmp = ctx.alloc(max_m * lora_tmp_rank * 4)?;
        let pm = MAX_PREFILL_M;
        let d_p_ids = ctx.alloc(pm * 4)?;
        let d_p_x = ctx.alloc(pm * H * 4)?;
        let is_w4a8 = mode == NvMode::W4A8;
        let d_p_xq8 = if is_w4a8 { ctx.alloc(pm * (H / 32) * 40)? } else { 0 };
        let d_p_xq8_s = if is_w4a8 { ctx.alloc(pm * FFN)? } else { 0 };
        let d_p_xd8 = if is_w4a8 { ctx.alloc(pm * (FFN / 32) * 4)? } else { 0 };
        let d_p_xf4 = ctx.alloc(pm * (FFN / 2))?;
        let d_p_xe4 = ctx.alloc(pm * (FFN / 32) * 2)?;
        let d_p_xgs = ctx.alloc(pm * 4)?;
        let d_p_ao_f32 = ctx.alloc(pm * Q_DIM * 4)?;
        let d_p_sk_part = ctx.alloc(4 * pm * QKV_DIM * 4)?;
        let d_p_qkv = ctx.alloc(pm * QKV_DIM * 4)?;
        let d_p_gate = ctx.alloc(pm * N_HEADS * 4)?;
        let d_p_ao_q8 = if is_w4a8 { ctx.alloc(pm * (Q_DIM / 32) * 40)? } else { 0 };
        let d_p_ao = ctx.alloc(pm * H * 4)?;
        let d_p_fg = ctx.alloc(pm * FFN * 4)?;
        let d_p_fu = ctx.alloc(pm * FFN * 4)?;
        let d_p_fq8 = if is_w4a8 { ctx.alloc(pm * (FFN / 32) * 40)? } else { 0 };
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

        let use_fp8_sim = std::env::var("SPARK_NVFP8_SIM")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if use_fp8_sim {
            eprintln!("[nvfp4] SPARK_NVFP8_SIM=1: W4A4 small-M GEMMs use nv_w4a4_m*_fp8_mma_8w");
        }
        Ok(Self {
            ctx,
            module,
            k,
            token_embd: 0,
            output_norm,
            output_weight: empty_qt(GgmlType::Q8_0, embd_n, embd_k),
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
            total_weight_bytes: total_w_final,
            total_kv_bytes: total_kv,
            nv: Some(NvBackend {
                k: nvk,
                mode,
                x_ceil: use_ceil,
                use_nvfp4_kv,
                use_wht,
                embd,
                layers: nv_layers,
                d_inv_s,
                d_inv_f,
                d_p_xq8_s,
                d_p_xd8,
                d_xf4,
                d_xe4,
                d_xgs,
                d_ao_f32,
                d_ffn_amax,
                d_p_xf4,
                d_p_xe4,
                d_p_xgs,
                d_p_ao_f32,
                d_p_sk_part,
                nv_weight_bytes,
                nv_mma_bytes,
                use_fused_m1_ffn: !use_fp8_sim,
                use_fast_non_gemm: true,
                use_fp8_sim,
            }),
            _gpu_lock: gpu_lock,
        })
    }

    pub(super) fn launch_nv_gemm_small(&self, nv: &NvBackend, t: &NvTensor, x_q8: CuDevicePtr, y: CuDevicePtr, m: usize) -> Result<(), String> {
        let mut n_i = t.n_out as i32;
        let mut k_i = t.k_in as i32;
        let grid = ((t.n_out as u32).div_ceil(16), 1, 1);
        match m {
            1 => self.ctx.launch(nv.k.m1_r4_6op, grid, (128, 1, 1), 0, &mut [
                (&t.fp4_rm as *const u64) as *mut c_void,
                (&t.e4_rm as *const u64) as *mut c_void,
                (&x_q8 as *const u64) as *mut c_void,
                (&y as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&t.g_w as *const f32) as *mut c_void,
            ]),
            2 | 4 | 7 | 8 => {
                let func = match m {
                    2 => nv.k.m2_r4_6op,
                    4 => nv.k.m4_r4_6op,
                    7 => nv.k.m7_r4_6op,
                    _ => nv.k.m8_r4_6op,
                };
                self.ctx.launch(func, grid, (128, 1, 1), 0, &mut [
                    (&t.fp4_rm as *const u64) as *mut c_void,
                    (&t.e4_rm as *const u64) as *mut c_void,
                    (&x_q8 as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])
            }
            _ => {
                let mut m_i = m as i32;
                self.ctx.launch(nv.k.m_gen_6op, grid, (128, 1, 1), 0, &mut [
                    (&t.fp4_rm as *const u64) as *mut c_void,
                    (&t.e4_rm as *const u64) as *mut c_void,
                    (&x_q8 as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])
            }
        }
    }

    fn launch_nv_gemm_prefill(&self, nv: &NvBackend, t: &NvTensor, dxq: CuDevicePtr, dxd: CuDevicePtr, dy: CuDevicePtr, m: usize, gz: u32, n3: bool) -> Result<(), String> {
        if gz > 1 {
            let mut n4 = ((m * t.n_out) / 4) as i32;
            self.ctx.launch(nv.k.zero_f32_u4, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&dy as *const u64) as *mut c_void,
                (&mut n4 as *mut i32) as *mut c_void,
            ])?;
        }
        let func = match (n3, gz > 1) {
            (true, true) => nv.k.w4x8_k32_n3_sk,
            (false, true) => nv.k.w4x8_k32_n2_sk,
            (true, false) => nv.k.w4x8_k32_n3,
            (false, false) => nv.k.w4x8_k32_n2,
        };
        let sm = sm_q8(64, if n3 { 3 } else { 2 });
        let (mut ni, mut ki, mut mi) = (t.n_out as i32, t.k_in as i32, m as i32);
        self.ctx.launch(
            func,
            ((t.n_out as u32).div_ceil(128), (m as u32).div_ceil(64), gz),
            (256, 1, 1),
            sm,
            &mut [
                (&t.mma_qs as *const u64) as *mut c_void,
                (&t.mma_e4 as *const u64) as *mut c_void,
                (&dxq as *const u64) as *mut c_void,
                (&dxd as *const u64) as *mut c_void,
                (&dy as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&t.g_w as *const f32) as *mut c_void,
            ],
        )
    }

    fn launch_nv_w4a4_gemm_small(&self, nv: &NvBackend, t: &NvTensor, y: CuDevicePtr, m: usize) -> Result<(), String> {
        let mut n_i = t.n_out as i32;
        let mut k_i = t.k_in as i32;
        let grid = ((t.n_out as u32).div_ceil(16), 1, 1);
        match m {
            1 | 2 | 4 | 7 | 8 if t.mma_qs != 0 => {
                let func = if nv.use_fp8_sim {
                    match m {
                        1 => nv.k.w4a4_m1_fp8_mma_8w,
                        2 => nv.k.w4a4_m2_fp8_mma_8w,
                        4 => nv.k.w4a4_m4_fp8_mma_8w,
                        7 => nv.k.w4a4_m7_fp8_mma_8w,
                        _ => nv.k.w4a4_m8_fp8_mma_8w,
                    }
                } else {
                    match m {
                        1 => nv.k.w4a4_m1_mma_8w,
                        2 => nv.k.w4a4_m2_mma_8w,
                        4 => nv.k.w4a4_m4_mma_8w,
                        7 => nv.k.w4a4_m7_mma_8w,
                        _ => nv.k.w4a4_m8_mma_8w,
                    }
                };
                self.ctx.launch(func, grid, (256, 1, 1), 0, &mut [
                    (&t.mma_qs as *const u64) as *mut c_void,
                    (&t.mma_e4 as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])
            }
            _ if t.mma_qs != 0 => {
                let mut m_i = m as i32;
                self.ctx.launch(nv.k.w4a4_m_gen_mma, grid, (256, 1, 1), 0, &mut [
                    (&t.mma_qs as *const u64) as *mut c_void,
                    (&t.mma_e4 as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])
            }
            7 | 8 => {
                let func = if m == 7 { nv.k.w4a4_m7_smem } else { nv.k.w4a4_m8_smem };
                self.ctx.launch(func, grid, (256, 1, 1), 0, &mut [
                    (&t.fp4_rm as *const u64) as *mut c_void,
                    (&t.e4_rm as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])
            }
            1 | 2 | 4 => {
                let func = match m {
                    1 => nv.k.w4a4_m1,
                    2 => nv.k.w4a4_m2,
                    _ => nv.k.w4a4_m4,
                };
                self.ctx.launch(func, grid, (128, 1, 1), 0, &mut [
                    (&t.fp4_rm as *const u64) as *mut c_void,
                    (&t.e4_rm as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])
            }
            _ => {
                let mut m_i = m as i32;
                self.ctx.launch(nv.k.w4a4_m_gen, grid, (128, 1, 1), 0, &mut [
                    (&t.fp4_rm as *const u64) as *mut c_void,
                    (&t.e4_rm as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&y as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])
            }
        }
    }

    fn launch_nv_w4a4_gemm_prefill(&self, nv: &NvBackend, t: &NvTensor, dy: CuDevicePtr, m: usize, gz: u32) -> Result<(), String> {
        let fast_k64 = nv.mode == NvMode::W4A4FastK64;
        if gz > 1 && !fast_k64 {
            let gz = gz.min(4);
            let sm = sm_w4a4_k16(64);
            let (mut ni, mut ki, mut mi) = (t.n_out as i32, t.k_in as i32, m as i32);
            self.ctx.launch(
                nv.k.w4a4_k16_sk_det,
                ((t.n_out as u32).div_ceil(128), (m as u32).div_ceil(64), gz),
                (256, 1, 1),
                sm,
                &mut [
                    (&t.mma_qs as *const u64) as *mut c_void,
                    (&t.mma_e4 as *const u64) as *mut c_void,
                    (&nv.d_p_xf4 as *const u64) as *mut c_void,
                    (&nv.d_p_xe4 as *const u64) as *mut c_void,
                    (&nv.d_p_xgs as *const u64) as *mut c_void,
                    (&nv.d_p_sk_part as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void,
                    (&mut ki as *mut i32) as *mut c_void,
                    (&mut mi as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ],
            )?;
            let mut sk_i = gz as i32;
            let mut total_elems = (m * t.n_out) as u64;
            return self.ctx.launch(
                nv.k.splitk_reduce_f32,
                ((total_elems as u32).div_ceil(256), 1, 1),
                (256, 1, 1),
                0,
                &mut [
                    (&nv.d_p_sk_part as *const u64) as *mut c_void,
                    (&dy as *const u64) as *mut c_void,
                    (&mut sk_i as *mut i32) as *mut c_void,
                    (&mut total_elems as *mut u64) as *mut c_void,
                ],
            );
        }
        if gz > 1 {
            let mut n4 = ((m * t.n_out) / 4) as i32;
            self.ctx.launch(nv.k.zero_f32_u4, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&dy as *const u64) as *mut c_void,
                (&mut n4 as *mut i32) as *mut c_void,
            ])?;
        }
        let func = match (fast_k64, gz > 1) {
            (true, true) => nv.k.w4a4_k64_sk,
            (true, false) => nv.k.w4a4_k64,
            (false, true) => nv.k.w4a4_k16_sk,
            (false, false) => nv.k.w4a4_k16,
        };
        let sm = if fast_k64 { sm_w4a4_k64(64) } else { sm_w4a4_k16(64) };
        let (mut ni, mut ki, mut mi) = (t.n_out as i32, t.k_in as i32, m as i32);
        self.ctx.launch(
            func,
            ((t.n_out as u32).div_ceil(128), (m as u32).div_ceil(64), gz),
            (256, 1, 1),
            sm,
            &mut [
                (&t.mma_qs as *const u64) as *mut c_void,
                (&t.mma_e4 as *const u64) as *mut c_void,
                (&nv.d_p_xf4 as *const u64) as *mut c_void,
                (&nv.d_p_xe4 as *const u64) as *mut c_void,
                (&nv.d_p_xgs as *const u64) as *mut c_void,
                (&dy as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&t.g_w as *const f32) as *mut c_void,
            ],
        )
    }

    pub(super) fn forward_nv_graph_body(&self, m: usize, capture_dspark: bool, compute_logits: bool) -> Result<(), String> {
        let nv = self.nv.as_ref().ok_or("NVFP4 backend not initialized")?;
        if nv.mode != NvMode::W4A8 {
            return self.forward_nv_w4a4_graph_body(nv, m, capture_dspark, compute_logits);
        }
        let mut h_i = H as i32;
        let mut ffn_i = FFN as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let mut win_i = SLIDING_WINDOW as i32;
        let null_u64: u64 = 0;
        let mut prev_res: u64 = 0;
        let fast = nv.use_fast_non_gemm;
        let (f_res, res_blk) = if fast {
            (nv.k.res_add_rmsnorm_q81_512, 512u32)
        } else {
            (self.k.res_add_rmsnorm_quant_q8_1, 256u32)
        };
        let f_attn = if m == 1 { nv.k.attn_smem_16w_u4 } else { nv.k.attn_smem_8w_u4 };
        let attn_blk = if m == 1 { 512u32 } else { 256u32 };

        for (li, lw) in self.layers.iter().enumerate() {
            let nl = &nv.layers[li];
            self.ctx.launch(f_res, (m as u32, 1, 1), (res_blk, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            if capture_dspark && let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                let mut slot_i = slot as i32;
                self.ctx.launch(self.k.copy_layer_inp, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&self.d_layer_inp as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut slot_i as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_gemm_small(nv, &nl.qkv, self.d_xq8, self.d_qkv, m)?;
            let mut cap_i = lw.cache_cap as i32;
            let mut sl_i = if lw.is_sliding { 1i32 } else { 0i32 };
            let mut rdim_i = lw.rope_dim;
            let inv = if lw.is_sliding { nv.d_inv_s } else { nv.d_inv_f };
            if m == 1 && fast {
                self.ctx.launch(nv.k.rope_kv_and_gate_q80_fused, (24, 1, 1), (256, 1, 1), 0, &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&lw.attn_gate.ptr as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&inv as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                self.ctx.launch(nv.k.gate_proj_sigmoid_q80_dp4a, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.attn_gate.ptr as *const u64) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                self.ctx.launch(nv.k.rope_kv_write_opt, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&inv as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                ])?;
            }
            if fast {
                self.ctx.launch(f_attn, (N_HEADS as u32, m as u32, 1), (attn_blk, 1, 1), 0, &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&self.d_ao_q8 as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut win_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                let mut stride_i = QKV_DIM as i32;
                let mut causal_i = 1i32;
                self.ctx.launch(self.k.attn_splitk_part, (N_HEADS as u32, 8, m as u32), (32, 1, 1), 0, &mut [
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
                ])?;
                self.ctx.launch(self.k.attn_splitk_merge, (N_HEADS as u32, m as u32, 1), (32, 1, 1), 0, &mut [
                    (&self.d_attn_pacc as *const u64) as *mut c_void,
                    (&self.d_attn_pm as *const u64) as *mut c_void,
                    (&self.d_attn_pl as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&self.d_ao_q8 as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_gemm_small(nv, &nl.ao, self.d_ao_q8, self.d_ao, m)?;
            self.ctx.launch(f_res, (m as u32, 1, 1), (res_blk, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&self.d_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            if m == 1 && nv.use_fused_m1_ffn {
                self.ctx.launch(nv.k.fused_ffn_m1_6op, ((FFN / 32) as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&nl.fg.fp4_rm as *const u64) as *mut c_void,
                    (&nl.fg.e4_rm as *const u64) as *mut c_void,
                    (&nl.fg.g_w as *const f32) as *mut c_void,
                    (&nl.fu.fp4_rm as *const u64) as *mut c_void,
                    (&nl.fu.e4_rm as *const u64) as *mut c_void,
                    (&nl.fu.g_w as *const f32) as *mut c_void,
                    (&self.d_xq8 as *const u64) as *mut c_void,
                    (&self.d_fq8 as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                self.launch_nv_gemm_small(nv, &nl.fg, self.d_xq8, self.d_fg, m)?;
                self.launch_nv_gemm_small(nv, &nl.fu, self.d_xq8, self.d_fu, m)?;
                self.ctx.launch(self.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                    (&self.d_fg as *const u64) as *mut c_void,
                    (&self.d_fu as *const u64) as *mut c_void,
                    (&self.d_fq8 as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_gemm_small(nv, &nl.fd, self.d_fq8, self.d_fd, m)?;
            prev_res = self.d_fd;
        }

        if compute_logits {
            self.ctx.launch(f_res, (m as u32, 1, 1), (res_blk, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&self.output_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            self.launch_nv_gemm_small(nv, &nv.embd, self.d_xq8, self.d_logits, m)?;
            let mut v_i = VOCAB as i32;
            let mut nparts_i = 256i32;
            let fa1 = if fast { nv.k.argmax_s1_f4 } else { self.k.argmax_s1 };
            self.ctx.launch(fa1, (256, m as u32, 1), (256, 1, 1), 0, &mut [
                (&self.d_logits as *const u64) as *mut c_void,
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            self.ctx.launch(self.k.argmax_s2, (m as u32, 1, 1), (32, 1, 1), 0, &mut [
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&self.d_out_tok as *const u64) as *mut c_void,
                (&mut nparts_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
        }
        Ok(())
    }

    fn forward_nv_w4a4_graph_body(&self, nv: &NvBackend, m: usize, capture_dspark: bool, compute_logits: bool) -> Result<(), String> {
        let mut h_i = H as i32;
        let mut ffn_i = FFN as i32;
        let mut nh_i = N_HEADS as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let mut win_i = SLIDING_WINDOW as i32;
        let mut use_ceil = if nv.x_ceil { 1i32 } else { 0i32 };
        let mut use_wht = if nv.use_wht { 1i32 } else { 0i32 };
        let mut use_wht_zero = 0i32;
        let null_u64: u64 = 0;
        let mut prev_res: u64 = 0;
        let f_attn = if nv.use_nvfp4_kv {
            if m == 1 { nv.k.attn_smem_16w_f32_nvfp4 } else { nv.k.attn_smem_8w_f32_nvfp4 }
        } else {
            if m == 1 { nv.k.attn_smem_16w_f32_u4 } else { nv.k.attn_smem_8w_f32_u4 }
        };
        let attn_blk = if m == 1 { 512u32 } else { 256u32 };

        for (li, lw) in self.layers.iter().enumerate() {
            let nl = &nv.layers[li];
            self.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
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
            if capture_dspark && let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                let mut slot_i = slot as i32;
                self.ctx.launch(self.k.copy_layer_inp, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_x as *const u64) as *mut c_void,
                    (&self.d_layer_inp as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut slot_i as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_w4a4_gemm_small(nv, &nl.qkv, self.d_qkv, m)?;
            self.ctx.launch(nv.k.gate_proj_sigmoid_w4a4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                (&nl.gate.fp4_rm as *const u64) as *mut c_void,
                (&nl.gate.e4_rm as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void,
                (&self.d_gate as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&nl.gate.g_w as *const f32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim);
            let inv = if lw.is_sliding { nv.d_inv_s } else { nv.d_inv_f };
            if nv.use_nvfp4_kv {
                self.ctx.launch(nv.k.rope_kv_write_nvfp4, (20, m as u32, 1), (32, 1, 1), 0, &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&nl.k_fp4 as *const u64) as *mut c_void,
                    (&nl.k_e4 as *const u64) as *mut c_void,
                    (&nl.k_gs as *const u64) as *mut c_void,
                    (&nl.v_fp4 as *const u64) as *mut c_void,
                    (&nl.v_e4 as *const u64) as *mut c_void,
                    (&nl.v_gs as *const u64) as *mut c_void,
                    (&inv as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
                if lw.is_sliding && m == 1 {
                    self.ctx.launch(nv.k.attn_smem_8w_f32_nvfp4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                        (&self.d_qkv as *const u64) as *mut c_void,
                        (&nl.k_fp4 as *const u64) as *mut c_void,
                        (&nl.k_e4 as *const u64) as *mut c_void,
                        (&nl.k_gs as *const u64) as *mut c_void,
                        (&nl.v_fp4 as *const u64) as *mut c_void,
                        (&nl.v_e4 as *const u64) as *mut c_void,
                        (&nl.v_gs as *const u64) as *mut c_void,
                        (&self.d_gate as *const u64) as *mut c_void,
                        (&nv.d_ao_f32 as *const u64) as *mut c_void,
                        (&self.d_pos as *const u64) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut cap_i as *mut i32) as *mut c_void,
                        (&mut sl_i as *mut i32) as *mut c_void,
                        (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                } else {
                    let mut sk_i: i32 = if lw.is_sliding { 8 } else { 16 };
                    let f_sk = if m == 1 { nv.k.attn_gqa4_sk_m1_nvfp4 } else { nv.k.attn_gqa32_sk_hmma_nvfp4 };
                    if m == 1 {
                        self.ctx.launch(f_sk, (4, sk_i as u32, 1), (256, 1, 1), 0, &mut [
                            (&self.d_qkv as *const u64) as *mut c_void,
                            (&nl.k_fp4 as *const u64) as *mut c_void,
                            (&nl.k_e4 as *const u64) as *mut c_void,
                            (&nl.k_gs as *const u64) as *mut c_void,
                            (&nl.v_fp4 as *const u64) as *mut c_void,
                            (&nl.v_e4 as *const u64) as *mut c_void,
                            (&nl.v_gs as *const u64) as *mut c_void,
                            (&self.d_attn_pacc as *const u64) as *mut c_void,
                            (&self.d_attn_pm as *const u64) as *mut c_void,
                            (&self.d_attn_pl as *const u64) as *mut c_void,
                            (&self.d_pos as *const u64) as *mut c_void,
                            (&mut cap_i as *mut i32) as *mut c_void,
                            (&mut sl_i as *mut i32) as *mut c_void,
                            (&mut win_i as *mut i32) as *mut c_void,
                            (&mut sk_i as *mut i32) as *mut c_void,
                        ])?;
                    } else {
                        self.ctx.launch(f_sk, (4, sk_i as u32, 1), (256, 1, 1), 0, &mut [
                            (&self.d_qkv as *const u64) as *mut c_void,
                            (&nl.k_fp4 as *const u64) as *mut c_void,
                            (&nl.k_e4 as *const u64) as *mut c_void,
                            (&nl.k_gs as *const u64) as *mut c_void,
                            (&nl.v_fp4 as *const u64) as *mut c_void,
                            (&nl.v_e4 as *const u64) as *mut c_void,
                            (&nl.v_gs as *const u64) as *mut c_void,
                            (&self.d_attn_pacc as *const u64) as *mut c_void,
                            (&self.d_attn_pm as *const u64) as *mut c_void,
                            (&self.d_attn_pl as *const u64) as *mut c_void,
                            (&self.d_pos as *const u64) as *mut c_void,
                            (&mut m_i as *mut i32) as *mut c_void,
                            (&mut cap_i as *mut i32) as *mut c_void,
                            (&mut sl_i as *mut i32) as *mut c_void,
                            (&mut win_i as *mut i32) as *mut c_void,
                            (&mut sk_i as *mut i32) as *mut c_void,
                        ])?;
                    }
                    self.ctx.launch(nv.k.attn_gqa4_merge_nvfp4, (N_HEADS as u32, m as u32, 1), (32, 1, 1), 0, &mut [
                        (&self.d_attn_pacc as *const u64) as *mut c_void,
                        (&self.d_attn_pm as *const u64) as *mut c_void,
                        (&self.d_attn_pl as *const u64) as *mut c_void,
                        (&self.d_gate as *const u64) as *mut c_void,
                        (&nv.d_ao_f32 as *const u64) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut sk_i as *mut i32) as *mut c_void,
                    ])?;
                }
            } else {
                self.ctx.launch(nv.k.rope_kv_write_opt, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&inv as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                ])?;
                self.ctx.launch(f_attn, (N_HEADS as u32, m as u32, 1), (attn_blk, 1, 1), 0, &mut [
                    (&self.d_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&self.d_gate as *const u64) as *mut c_void,
                    (&nv.d_ao_f32 as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut win_i as *mut i32) as *mut c_void,
                ])?;
            }
            if nv.use_wht {
                let mut qdim_i = Q_DIM as i32;
                self.ctx.launch(nv.k.f32_to_nvfp4_soa_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                    (&nv.d_ao_f32 as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&mut qdim_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                    (&mut use_wht as *mut i32) as *mut c_void,
                ])?;
            } else {
                self.ctx.launch(nv.k.f32_to_nvfp4_soa_4096_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                    (&nv.d_ao_f32 as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_w4a4_gemm_small(nv, &nl.ao, self.d_ao, m)?;
            self.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast_clr, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&self.d_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void,
                (&nv.d_ffn_amax as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
            if !nv.use_wht && m == 1 && nv.use_fused_m1_ffn && !nv.use_fp8_sim {
                self.ctx.launch(nv.k.fused_ffn_w4a4_m1_mma, ((FFN as u32).div_ceil(16), 1, 1), (256, 1, 1), 0, &mut [
                    (&nl.fg.mma_qs as *const u64) as *mut c_void,
                    (&nl.fg.mma_e4 as *const u64) as *mut c_void,
                    (&nl.fg.g_w as *const f32) as *mut c_void,
                    (&nl.fu.mma_qs as *const u64) as *mut c_void,
                    (&nl.fu.mma_e4 as *const u64) as *mut c_void,
                    (&nl.fu.g_w as *const f32) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&self.d_fg as *const u64) as *mut c_void,
                    (&nv.d_ffn_amax as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                ])?;
                self.ctx.launch(nv.k.f32_to_nvfp4_with_amax, (((FFN / 32) as u32).div_ceil(8), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_fg as *const u64) as *mut c_void,
                    (&nv.d_ffn_amax as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void,
                    (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
            } else {
                self.launch_nv_w4a4_gemm_small(nv, &nl.fg, self.d_fg, m)?;
                self.launch_nv_w4a4_gemm_small(nv, &nl.fu, self.d_fu, m)?;
                self.ctx.launch(nv.k.geglu_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), (FFN * 4) as u32, &mut [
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
            }
            self.launch_nv_w4a4_gemm_small(nv, &nl.fd, self.d_fd, m)?;
            prev_res = self.d_fd;
        }

        if compute_logits {
            self.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&self.d_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&self.output_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht_zero as *mut i32) as *mut c_void,
            ])?;
            self.launch_nv_w4a4_gemm_small(nv, &nv.embd, self.d_logits, m)?;
            let mut v_i = VOCAB as i32;
            let mut nparts_i = 256i32;
            self.ctx.launch(nv.k.argmax_s1_f4, (256, m as u32, 1), (256, 1, 1), 0, &mut [
                (&self.d_logits as *const u64) as *mut c_void,
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            self.ctx.launch(self.k.argmax_s2, (m as u32, 1, 1), (32, 1, 1), 0, &mut [
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&self.d_out_tok as *const u64) as *mut c_void,
                (&mut nparts_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
        }
        Ok(())
    }

    pub(super) fn forward_nv_prefill(
        &self,
        ids: &[i32],
        pos: i32,
        capture_dspark: bool,
        compute_last_logits: bool,
    ) -> Result<(), String> {
        let nv = self.nv.as_ref().ok_or("NVFP4 backend not initialized")?;
        if nv.mode != NvMode::W4A8 {
            return self.forward_nv_w4a4_prefill(nv, ids, pos, capture_dspark, compute_last_logits);
        }
        let m = ids.len();
        if m == 0 || m > MAX_PREFILL_M {
            return Err(format!("invalid prefill batch size {m} (max {MAX_PREFILL_M})"));
        }
        self.set_pos(pos)?;
        let m_bytes = m * 4;
        if !self.h_io.is_null() {
            let slot = self.h_prefill_slot.get();
            self.h_prefill_slot.set((slot + 1) & (H_PREFILL_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(H_OFF_PREFILL_IDS + slot * MAX_PREFILL_M * 4);
                std::ptr::copy_nonoverlapping(ids.as_ptr().cast::<u8>(), dst, m_bytes);
                self.ctx.htod_async_raw(self.d_p_ids, dst, m_bytes)?;
            }
        } else {
            let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.ctx.htod_async(self.d_p_ids, &id_bytes)?;
        }
        let (mut h_i, mut ffn_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0;

        self.ctx.launch(nv.k.embd_lookup, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&nv.embd.fp4_rm as *const u64) as *mut c_void,
            (&nv.embd.e4_rm as *const u64) as *mut c_void,
            (&self.d_p_ids as *const u64) as *mut c_void,
            (&self.d_p_x as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
            (&nv.embd.g_w as *const f32) as *mut c_void,
        ])?;

        let mut prev_res: u64 = 0;
        for (li, lw) in self.layers.iter().enumerate() {
            let nl = &nv.layers[li];
            self.ctx.launch(nv.k.res_add_rmsnorm_q81_soa, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_p_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_p_xq8_s as *const u64) as *mut c_void,
                (&nv.d_p_xd8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            if capture_dspark && let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                let mut slot_i = slot as i32;
                self.ctx.launch(self.k.copy_layer_inp, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_p_x as *const u64) as *mut c_void,
                    (&self.d_p_layer_inp as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut slot_i as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_gemm_prefill(nv, &nl.qkv, nv.d_p_xq8_s, nv.d_p_xd8, self.d_p_qkv, m, 2, true)?;
            self.ctx.launch(nv.k.gate_proj_sigmoid_q80_soa, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_gate.ptr as *const u64) as *mut c_void,
                (&nv.d_p_xq8_s as *const u64) as *mut c_void,
                (&nv.d_p_xd8 as *const u64) as *mut c_void,
                (&self.d_p_gate as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim);
            let inv = if lw.is_sliding { nv.d_inv_s } else { nv.d_inv_f };
            self.ctx.launch(nv.k.rope_kv_write_opt, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&self.d_p_qkv as *const u64) as *mut c_void,
                (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void,
                (&inv as *const u64) as *mut c_void,
                (&self.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void,
                (&mut rdim_i as *mut i32) as *mut c_void,
            ])?;
            self.ctx.launch(nv.k.attn_smem_8w_u4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                (&self.d_p_qkv as *const u64) as *mut c_void,
                (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void,
                (&self.d_p_gate as *const u64) as *mut c_void,
                (&self.d_p_ao_q8 as *const u64) as *mut c_void,
                (&self.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void,
                (&mut win_i as *mut i32) as *mut c_void,
            ])?;
            let mut qdim_i = Q_DIM as i32;
            self.ctx.launch(nv.k.q81_aos_to_soa, (((m * (Q_DIM / 32)) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_p_ao_q8 as *const u64) as *mut c_void,
                (&nv.d_p_xq8_s as *const u64) as *mut c_void,
                (&nv.d_p_xd8 as *const u64) as *mut c_void,
                (&mut qdim_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            self.launch_nv_gemm_prefill(nv, &nl.ao, nv.d_p_xq8_s, nv.d_p_xd8, self.d_p_ao, m, 2, true)?;
            self.ctx.launch(nv.k.res_add_rmsnorm_q81_soa, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_p_x as *const u64) as *mut c_void,
                (&self.d_p_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_p_xq8_s as *const u64) as *mut c_void,
                (&nv.d_p_xd8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            self.launch_nv_gemm_prefill(nv, &nl.fg, nv.d_p_xq8_s, nv.d_p_xd8, self.d_p_fg, m, 1, true)?;
            self.launch_nv_gemm_prefill(nv, &nl.fu, nv.d_p_xq8_s, nv.d_p_xd8, self.d_p_fu, m, 1, true)?;
            self.ctx.launch(nv.k.geglu_exact_q81_soa, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                (&self.d_p_fg as *const u64) as *mut c_void,
                (&self.d_p_fu as *const u64) as *mut c_void,
                (&nv.d_p_xq8_s as *const u64) as *mut c_void,
                (&nv.d_p_xd8 as *const u64) as *mut c_void,
                (&mut ffn_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            self.launch_nv_gemm_prefill(nv, &nl.fd, nv.d_p_xq8_s, nv.d_p_xd8, self.d_p_fd, m, 4, true)?;
            prev_res = self.d_p_fd;
        }

        if compute_last_logits {
            let last_x = self.d_p_x + ((m - 1) * H * 4) as u64;
            let last_res = prev_res + ((m - 1) * H * 4) as u64;
            let mut one_i = 1i32;
            self.ctx.launch(nv.k.res_add_rmsnorm_q81_512, (1, 1, 1), (512, 1, 1), 0, &mut [
                (&last_x as *const u64) as *mut c_void,
                (&last_res as *const u64) as *mut c_void,
                (&self.output_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&self.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
            ])?;
            self.launch_nv_gemm_small(nv, &nv.embd, self.d_xq8, self.d_logits, 1)?;
            let mut v_i = VOCAB as i32;
            let mut nparts_i = 256i32;
            self.ctx.launch(nv.k.argmax_s1_f4, (256, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_logits as *const u64) as *mut c_void,
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
            ])?;
            self.ctx.launch(self.k.argmax_s2, (1, 1, 1), (32, 1, 1), 0, &mut [
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&self.d_out_tok as *const u64) as *mut c_void,
                (&mut nparts_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
            ])?;
        }
        Ok(())
    }

    fn forward_nv_w4a4_prefill(
        &self,
        nv: &NvBackend,
        ids: &[i32],
        pos: i32,
        capture_dspark: bool,
        compute_last_logits: bool,
    ) -> Result<(), String> {
        let m = ids.len();
        if m == 0 || m > MAX_PREFILL_M {
            return Err(format!("invalid prefill batch size {m} (max {MAX_PREFILL_M})"));
        }
        self.set_pos(pos)?;
        let m_bytes = m * 4;
        if !self.h_io.is_null() {
            let slot = self.h_prefill_slot.get();
            self.h_prefill_slot.set((slot + 1) & (H_PREFILL_SLOTS - 1));
            unsafe {
                let dst = self.h_io.add(H_OFF_PREFILL_IDS + slot * MAX_PREFILL_M * 4);
                std::ptr::copy_nonoverlapping(ids.as_ptr().cast::<u8>(), dst, m_bytes);
                self.ctx.htod_async_raw(self.d_p_ids, dst, m_bytes)?;
            }
        } else {
            let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.ctx.htod_async(self.d_p_ids, &id_bytes)?;
        }
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32);
        let (mut eps, mut win_i) = (EPS, SLIDING_WINDOW as i32);
        let (mut use_ceil, mut use_wht) = (if nv.x_ceil { 1i32 } else { 0i32 }, if nv.use_wht { 1i32 } else { 0i32 });
        let mut use_wht_zero = 0i32;
        let null_u64: u64 = 0;

        if nv.embd.mma_qs != 0 {
            self.ctx.launch(nv.k.embd_lookup_mma, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                (&nv.embd.mma_qs as *const u64) as *mut c_void,
                (&nv.embd.mma_e4 as *const u64) as *mut c_void,
                (&self.d_p_ids as *const u64) as *mut c_void,
                (&self.d_p_x as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&nv.embd.g_w as *const f32) as *mut c_void,
            ])?;
        } else {
            self.ctx.launch(nv.k.embd_lookup, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                (&nv.embd.fp4_rm as *const u64) as *mut c_void,
                (&nv.embd.e4_rm as *const u64) as *mut c_void,
                (&self.d_p_ids as *const u64) as *mut c_void,
                (&self.d_p_x as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&nv.embd.g_w as *const f32) as *mut c_void,
            ])?;
        }

        let mut prev_res: u64 = 0;
        for (li, lw) in self.layers.iter().enumerate() {
            let nl = &nv.layers[li];
            self.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&self.d_p_x as *const u64) as *mut c_void,
                (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_p_xf4 as *const u64) as *mut c_void,
                (&nv.d_p_xe4 as *const u64) as *mut c_void,
                (&nv.d_p_xgs as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
            if capture_dspark && let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                let mut slot_i = slot as i32;
                self.ctx.launch(self.k.copy_layer_inp, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_p_x as *const u64) as *mut c_void,
                    (&self.d_p_layer_inp as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut slot_i as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_w4a4_gemm_prefill(nv, &nl.qkv, self.d_p_qkv, m, 1)?;
            self.ctx.launch(nv.k.gate_proj_sigmoid_w4a4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                (&nl.gate.fp4_rm as *const u64) as *mut c_void,
                (&nl.gate.e4_rm as *const u64) as *mut c_void,
                (&nv.d_p_xf4 as *const u64) as *mut c_void,
                (&nv.d_p_xe4 as *const u64) as *mut c_void,
                (&nv.d_p_xgs as *const u64) as *mut c_void,
                (&self.d_p_gate as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&nl.gate.g_w as *const f32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim);
            let inv = if lw.is_sliding { nv.d_inv_s } else { nv.d_inv_f };
            if nv.use_nvfp4_kv {
                self.ctx.launch(nv.k.rope_kv_write_nvfp4, (20, m as u32, 1), (32, 1, 1), 0, &mut [
                    (&self.d_p_qkv as *const u64) as *mut c_void,
                    (&nl.k_fp4 as *const u64) as *mut c_void,
                    (&nl.k_e4 as *const u64) as *mut c_void,
                    (&nl.k_gs as *const u64) as *mut c_void,
                    (&nl.v_fp4 as *const u64) as *mut c_void,
                    (&nl.v_e4 as *const u64) as *mut c_void,
                    (&nl.v_gs as *const u64) as *mut c_void,
                    (&inv as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
                if m >= 16 {
                    self.ctx.launch(nv.k.attn_prefill_gqa8_hmma_nvfp4, (4, (m as u32).div_ceil(8), 1), (256, 1, 1), 0, &mut [
                        (&self.d_p_qkv as *const u64) as *mut c_void,
                        (&nl.k_fp4 as *const u64) as *mut c_void,
                        (&nl.k_e4 as *const u64) as *mut c_void,
                        (&nl.k_gs as *const u64) as *mut c_void,
                        (&nl.v_fp4 as *const u64) as *mut c_void,
                        (&nl.v_e4 as *const u64) as *mut c_void,
                        (&nl.v_gs as *const u64) as *mut c_void,
                        (&self.d_p_gate as *const u64) as *mut c_void,
                        (&nv.d_p_ao_f32 as *const u64) as *mut c_void,
                        (&self.d_pos as *const u64) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut cap_i as *mut i32) as *mut c_void,
                        (&mut sl_i as *mut i32) as *mut c_void,
                        (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                } else {
                    self.ctx.launch(nv.k.attn_smem_8w_f32_nvfp4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                        (&self.d_p_qkv as *const u64) as *mut c_void,
                        (&nl.k_fp4 as *const u64) as *mut c_void,
                        (&nl.k_e4 as *const u64) as *mut c_void,
                        (&nl.k_gs as *const u64) as *mut c_void,
                        (&nl.v_fp4 as *const u64) as *mut c_void,
                        (&nl.v_e4 as *const u64) as *mut c_void,
                        (&nl.v_gs as *const u64) as *mut c_void,
                        (&self.d_p_gate as *const u64) as *mut c_void,
                        (&nv.d_p_ao_f32 as *const u64) as *mut c_void,
                        (&self.d_pos as *const u64) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut cap_i as *mut i32) as *mut c_void,
                        (&mut sl_i as *mut i32) as *mut c_void,
                        (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                }
            } else {
                self.ctx.launch(nv.k.rope_kv_write_opt, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                    (&self.d_p_qkv as *const u64) as *mut c_void,
                    (&lw.k_cache as *const u64) as *mut c_void,
                    (&lw.v_cache as *const u64) as *mut c_void,
                    (&inv as *const u64) as *mut c_void,
                    (&self.d_pos as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut cap_i as *mut i32) as *mut c_void,
                    (&mut sl_i as *mut i32) as *mut c_void,
                    (&mut rdim_i as *mut i32) as *mut c_void,
                ])?;
                if m >= 16 {
                    self.ctx.launch(nv.k.attn_prefill_gqa16_f32, (4, (m as u32).div_ceil(16), 1), (512, 1, 1), 0, &mut [
                        (&self.d_p_qkv as *const u64) as *mut c_void,
                        (&lw.k_cache as *const u64) as *mut c_void,
                        (&lw.v_cache as *const u64) as *mut c_void,
                        (&self.d_p_gate as *const u64) as *mut c_void,
                        (&nv.d_p_ao_f32 as *const u64) as *mut c_void,
                        (&self.d_pos as *const u64) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut cap_i as *mut i32) as *mut c_void,
                        (&mut sl_i as *mut i32) as *mut c_void,
                        (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                } else {
                    self.ctx.launch(nv.k.attn_smem_8w_f32_u4, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                        (&self.d_p_qkv as *const u64) as *mut c_void,
                        (&lw.k_cache as *const u64) as *mut c_void,
                        (&lw.v_cache as *const u64) as *mut c_void,
                        (&self.d_p_gate as *const u64) as *mut c_void,
                        (&nv.d_p_ao_f32 as *const u64) as *mut c_void,
                        (&self.d_pos as *const u64) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                        (&mut cap_i as *mut i32) as *mut c_void,
                        (&mut sl_i as *mut i32) as *mut c_void,
                        (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                }
            }
            if nv.use_wht {
                let mut qdim_i = Q_DIM as i32;
                self.ctx.launch(nv.k.f32_to_nvfp4_soa_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                    (&nv.d_p_ao_f32 as *const u64) as *mut c_void,
                    (&nv.d_p_xf4 as *const u64) as *mut c_void,
                    (&nv.d_p_xe4 as *const u64) as *mut c_void,
                    (&nv.d_p_xgs as *const u64) as *mut c_void,
                    (&mut qdim_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                    (&mut use_wht as *mut i32) as *mut c_void,
                ])?;
            } else {
                self.ctx.launch(nv.k.f32_to_nvfp4_soa_4096_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                    (&nv.d_p_ao_f32 as *const u64) as *mut c_void,
                    (&nv.d_p_xf4 as *const u64) as *mut c_void,
                    (&nv.d_p_xe4 as *const u64) as *mut c_void,
                    (&nv.d_p_xgs as *const u64) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                    (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
            }
            self.launch_nv_w4a4_gemm_prefill(nv, &nl.ao, self.d_p_ao, m, 1)?;
            self.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&self.d_p_x as *const u64) as *mut c_void,
                (&self.d_p_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_p_xf4 as *const u64) as *mut c_void,
                (&nv.d_p_xe4 as *const u64) as *mut c_void,
                (&nv.d_p_xgs as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
            self.launch_nv_w4a4_gemm_prefill(nv, &nl.fg, self.d_p_fg, m, 1)?;
            self.launch_nv_w4a4_gemm_prefill(nv, &nl.fu, self.d_p_fu, m, 1)?;
            self.ctx.launch(nv.k.geglu_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), (FFN * 4) as u32, &mut [
                (&self.d_p_fg as *const u64) as *mut c_void,
                (&self.d_p_fu as *const u64) as *mut c_void,
                (&nv.d_p_xf4 as *const u64) as *mut c_void,
                (&nv.d_p_xe4 as *const u64) as *mut c_void,
                (&nv.d_p_xgs as *const u64) as *mut c_void,
                (&mut ffn_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
            self.launch_nv_w4a4_gemm_prefill(nv, &nl.fd, self.d_p_fd, m, 1)?;
            prev_res = self.d_p_fd;
        }

        if compute_last_logits {
            let last_x = self.d_p_x + ((m - 1) * H * 4) as u64;
            let last_res = prev_res + ((m - 1) * H * 4) as u64;
            let mut one_i = 1i32;
            self.ctx.launch(nv.k.res_rmsnorm_nvfp4_fast, (1, 1, 1), (512, 1, 1), 0, &mut [
                (&last_x as *const u64) as *mut c_void,
                (&last_res as *const u64) as *mut c_void,
                (&self.output_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht_zero as *mut i32) as *mut c_void,
            ])?;
            self.launch_nv_w4a4_gemm_small(nv, &nv.embd, self.d_logits, 1)?;
            let mut v_i = VOCAB as i32;
            let mut nparts_i = 256i32;
            self.ctx.launch(nv.k.argmax_s1_f4, (256, 1, 1), (256, 1, 1), 0, &mut [
                (&self.d_logits as *const u64) as *mut c_void,
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
            ])?;
            self.ctx.launch(self.k.argmax_s2, (1, 1, 1), (32, 1, 1), 0, &mut [
                (&self.d_part_val as *const u64) as *mut c_void,
                (&self.d_part_idx as *const u64) as *mut c_void,
                (&self.d_out_tok as *const u64) as *mut c_void,
                (&mut nparts_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void,
            ])?;
        }
        Ok(())
    }
}
