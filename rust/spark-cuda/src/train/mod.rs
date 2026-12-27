use std::cell::Cell;
use std::path::Path;

use half::bf16;

use crate::cublas::Cublas;
use crate::cuda::{CuDevicePtr, CuFunction, CuModule, CudaContext};
use crate::gguf_writer::{GgufTensorF16, f32_slice_to_f16_bits, write_lora_gguf};
use crate::gpu_lock::GpuLease;
use crate::safetensors::{SafetensorDtype, SafetensorsStore};
use crate::TRAIN_KERNELS_CU;

pub const T_H: usize = 2560;
pub const T_FFN: usize = 10240;
pub const T_N_HEADS: usize = 16;
pub const T_N_KV_HEADS: usize = 4;
pub const T_HEAD_DIM: usize = 256;
pub const T_Q_DIM: usize = T_N_HEADS * T_HEAD_DIM;
pub const T_KV_DIM: usize = T_N_KV_HEADS * T_HEAD_DIM;
pub const T_QKV_DIM: usize = T_Q_DIM + 2 * T_KV_DIM;
pub const T_VOCAB: usize = 131072;
pub const T_N_LAYERS: usize = 36;
pub const T_SLIDING_WINDOW: i32 = 512;
pub const T_RMS_EPS: f32 = 1e-6;
pub const T_CE_CHUNK: usize = 256;
pub const T_MAX_FORBIDDEN: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KlMode {
    None = 0,
    Forward = 1,
    Reverse = 2,
}

#[derive(Clone, Copy, Debug)]
pub struct GuidedLossOptions {
    pub kl_mode: KlMode,
    pub kl_beta: f32,
    pub ul_weight: f32,
    pub normalize_by_weight: bool,
    pub include_kl_in_eval: bool,
}

impl Default for GuidedLossOptions {
    fn default() -> Self {
        Self {
            kl_mode: KlMode::None,
            kl_beta: 0.0,
            ul_weight: 0.0,
            normalize_by_weight: true,
            include_kl_in_eval: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GuidedLossStats {
    pub total_loss: f32,
    pub ce_loss: f32,
    pub kl_loss: f32,
    pub ul_loss: f32,
    pub sum_logp: f64,
    pub n_valid: usize,
    pub weight_sum: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RpoPairStats {
    pub total_loss: f32,
    pub dpo_loss: f32,
    pub nll_loss: f32,
    pub margin: f32,
    pub reward_chosen: f32,
    pub reward_rejected: f32,
    pub n_chosen: usize,
    pub n_rejected: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct LoraTrainConfig {
    pub rank: usize,
    pub alpha: f32,
    pub dropout: f32,
    pub max_seq_len: usize,
    pub seed: u64,
}

impl Default for LoraTrainConfig {
    fn default() -> Self {
        Self {
            rank: 16,
            alpha: 32.0,
            dropout: 0.05,
            max_seq_len: 5120,
            seed: 42,
        }
    }
}

struct TrainKernels {
    module: CuModule,
    f32_to_bf16: CuFunction,
    add_bf16_to_f32: CuFunction,
    add_f32_to_f32: CuFunction,
    add_f32_to_bf16: CuFunction,
    lora_dropout_bf16: CuFunction,
    lora_dropout_f32: CuFunction,
    embd_fwd: CuFunction,
    rmsnorm_fwd: CuFunction,
    rmsnorm_bwd: CuFunction,
    rope_qkv: CuFunction,
    attn_gate_fwd: CuFunction,
    attn_gate_bwd: CuFunction,
    geglu_fwd: CuFunction,
    geglu_bwd: CuFunction,
    flash_fwd: CuFunction,
    flash_bwd: CuFunction,
    gather_rows_bf16: CuFunction,
    scatter_rows_bf16_to_f32: CuFunction,
    ce_softmax_fwd_bwd: CuFunction,
    ce_guided_fwd_bwd: CuFunction,
    grad_norm_sq: CuFunction,
    adamw_step: CuFunction,
}

impl TrainKernels {
    fn load(ctx: &CudaContext) -> Result<Self, String> {
        let arch = ctx.arch_string()?;
        let module = ctx.compile_module_precise(TRAIN_KERNELS_CU, "spark_train.cu", &arch)?;
        Ok(Self {
            module,
            f32_to_bf16: ctx.get_fn(module, "f32_to_bf16_k")?,
            add_bf16_to_f32: ctx.get_fn(module, "add_bf16_to_f32_k")?,
            add_f32_to_f32: ctx.get_fn(module, "add_f32_to_f32_k")?,
            add_f32_to_bf16: ctx.get_fn(module, "add_f32_to_bf16_k")?,
            lora_dropout_bf16: ctx.get_fn(module, "lora_dropout_bf16_k")?,
            lora_dropout_f32: ctx.get_fn(module, "lora_dropout_f32_k")?,
            embd_fwd: ctx.get_fn(module, "embd_fwd_bf16_to_f32")?,
            rmsnorm_fwd: ctx.get_fn(module, "rmsnorm_fwd_f32_to_bf16")?,
            rmsnorm_bwd: ctx.get_fn(module, "rmsnorm_bwd_f32")?,
            rope_qkv: ctx.get_fn(module, "rope_partial_qkv_inplace_bf16")?,
            attn_gate_fwd: ctx.get_fn(module, "attn_gate_mul_fwd_bf16")?,
            attn_gate_bwd: ctx.get_fn(module, "attn_gate_mul_bwd_bf16")?,
            geglu_fwd: ctx.get_fn(module, "geglu_exact_fwd_bf16")?,
            geglu_bwd: ctx.get_fn(module, "geglu_exact_bwd_bf16")?,
            flash_fwd: ctx.get_fn(module, "flash_sdpa_gqa_fwd_bf16")?,
            flash_bwd: ctx.get_fn(module, "flash_sdpa_gqa_bwd_bf16")?,
            gather_rows_bf16: ctx.get_fn(module, "gather_rows_bf16")?,
            scatter_rows_bf16_to_f32: ctx.get_fn(module, "scatter_rows_bf16_to_f32")?,
            ce_softmax_fwd_bwd: ctx.get_fn(module, "ce_softmax_fwd_bwd_f32")?,
            ce_guided_fwd_bwd: ctx.get_fn(module, "ce_guided_fwd_bwd_f32")?,
            grad_norm_sq: ctx.get_fn(module, "grad_norm_sq_f32")?,
            adamw_step: ctx.get_fn(module, "adamw_step_f32_bf16")?,
        })
    }
}

struct TrainLayerWeights {
    input_norm: CuDevicePtr,
    post_attn_norm: CuDevicePtr,
    qkv: CuDevicePtr,
    g_proj: CuDevicePtr,
    out_proj: CuDevicePtr,
    gate_proj: CuDevicePtr,
    up_proj: CuDevicePtr,
    down_proj: CuDevicePtr,
    is_sliding: bool,
    rope_dim: i32,
    rope_theta: f32,
}

pub struct LoraParam {
    pub k_in: usize,
    pub n_out: usize,
    pub rank: usize,
    pub proj_id: u64,
    pub a_f32: CuDevicePtr,
    pub a_bf16: CuDevicePtr,
    pub da_f32: CuDevicePtr,
    pub ma_f32: CuDevicePtr,
    pub va_f32: CuDevicePtr,
    pub b_f32: CuDevicePtr,
    pub b_bf16: CuDevicePtr,
    pub db_f32: CuDevicePtr,
    pub mb_f32: CuDevicePtr,
    pub vb_f32: CuDevicePtr,
}

struct LayerLoraParams {
    qkv: LoraParam,
    out: LoraParam,
    gate: LoraParam,
    up: LoraParam,
    down: LoraParam,
}

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { state: seed.wrapping_add(0x9e3779b97f4a7c15) }
    }
    fn next_u64(&mut self) -> u64 {
        let mut z = self.state;
        self.state = z.wrapping_add(0x9e3779b97f4a7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn next_f32_sym(&mut self, bound: f32) -> f32 {
        let u = ((self.next_u64() >> 40) as f32) * (1.0 / 16777216.0);
        (u * 2.0 - 1.0) * bound
    }
}

fn upload_bf16(ctx: &CudaContext, store: &SafetensorsStore, name: &str, expected_elems: usize) -> Result<CuDevicePtr, String> {
    let (meta, raw) = store.read_raw(name)?;
    let nelem: usize = meta.shape.iter().product();
    if nelem != expected_elems {
        return Err(format!("tensor {name} shape {:?} has {nelem} elems, expected {expected_elems}", meta.shape));
    }
    let bytes = match meta.dtype {
        SafetensorDtype::BF16 => raw,
        SafetensorDtype::F32 => {
            let mut out = Vec::with_capacity(nelem * 2);
            for ch in raw.chunks_exact(4) {
                let v = f32::from_le_bytes(ch.try_into().unwrap());
                out.extend_from_slice(&bf16::from_f32(v).to_le_bytes());
            }
            out
        }
        SafetensorDtype::F16 => {
            let mut out = Vec::with_capacity(nelem * 2);
            for ch in raw.chunks_exact(2) {
                let v = half::f16::from_bits(u16::from_le_bytes(ch.try_into().unwrap())).to_f32();
                out.extend_from_slice(&bf16::from_f32(v).to_le_bytes());
            }
            out
        }
    };
    let ptr = ctx.alloc(bytes.len())?;
    ctx.htod_async(ptr, &bytes)?;
    Ok(ptr)
}

fn alloc_lora_param(
    ctx: &CudaContext,
    k_in: usize,
    n_out: usize,
    rank: usize,
    proj_id: u64,
    rng: &mut Rng,
) -> Result<LoraParam, String> {
    let a_n = rank * k_in;
    let b_n = n_out * rank;
    let bound = (1.0f32 / (k_in as f32)).sqrt();
    let mut a_host = vec![0f32; a_n];
    let mut a_b16_host = vec![0u16; a_n];
    for i in 0..a_n {
        let v = rng.next_f32_sym(bound);
        a_host[i] = v;
        a_b16_host[i] = bf16::from_f32(v).to_bits();
    }
    let a_f32 = ctx.alloc(a_n * 4)?;
    let a_bf16 = ctx.alloc(a_n * 2)?;
    let da_f32 = ctx.alloc(a_n * 4)?;
    let ma_f32 = ctx.alloc(a_n * 4)?;
    let va_f32 = ctx.alloc(a_n * 4)?;
    let b_f32 = ctx.alloc(b_n * 4)?;
    let b_bf16 = ctx.alloc(b_n * 2)?;
    let db_f32 = ctx.alloc(b_n * 4)?;
    let mb_f32 = ctx.alloc(b_n * 4)?;
    let vb_f32 = ctx.alloc(b_n * 4)?;

    let a_bytes: Vec<u8> = a_host.iter().flat_map(|v| v.to_le_bytes()).collect();
    let a_b16_bytes: Vec<u8> = a_b16_host.iter().flat_map(|v| v.to_le_bytes()).collect();
    ctx.htod_async(a_f32, &a_bytes)?;
    ctx.htod_async(a_bf16, &a_b16_bytes)?;
    ctx.zero_async(da_f32, a_n * 4)?;
    ctx.zero_async(ma_f32, a_n * 4)?;
    ctx.zero_async(va_f32, a_n * 4)?;
    ctx.zero_async(b_f32, b_n * 4)?;
    ctx.zero_async(b_bf16, b_n * 2)?;
    ctx.zero_async(db_f32, b_n * 4)?;
    ctx.zero_async(mb_f32, b_n * 4)?;
    ctx.zero_async(vb_f32, b_n * 4)?;

    Ok(LoraParam {
        k_in,
        n_out,
        rank,
        proj_id,
        a_f32,
        a_bf16,
        da_f32,
        ma_f32,
        va_f32,
        b_f32,
        b_bf16,
        db_f32,
        mb_f32,
        vb_f32,
    })
}

pub struct SparkLoraTrainer {
    pub ctx: CudaContext,
    cublas: Cublas,
    k: TrainKernels,
    pub cfg: LoraTrainConfig,
    pub lora_scale: f32,
    adam_step: u64,
    layer_active: [bool; T_N_LAYERS],

    // Frozen BF16 base weights
    embedding: CuDevicePtr,
    final_norm: CuDevicePtr,
    layers: Vec<TrainLayerWeights>,
    loras: Vec<LayerLoraParams>,

    // Per-layer checkpoint inputs [T, H] FP32
    d_ckpts: Vec<CuDevicePtr>,
    d_h_final_in: CuDevicePtr,
    d_h_final_bf16: CuDevicePtr,
    d_inv_rms_final: CuDevicePtr,
    d_ids: CuDevicePtr,

    // Single-layer recompute workspace
    d_inv_rms_attn: CuDevicePtr,
    d_inv_rms_ffn: CuDevicePtr,
    d_x_norm: CuDevicePtr,
    d_x_drop: CuDevicePtr,
    d_qkv: CuDevicePtr,
    d_g_f32: CuDevicePtr,
    d_attn_raw: CuDevicePtr,
    d_attn_gated: CuDevicePtr,
    d_lse: CuDevicePtr,
    d_h_mid: CuDevicePtr,
    d_ffn_norm: CuDevicePtr,
    d_fg: CuDevicePtr,
    d_fu: CuDevicePtr,
    d_fact: CuDevicePtr,
    d_proj_h: CuDevicePtr,

    // Backward workspace
    d_dh: CuDevicePtr,
    d_dh_branch: CuDevicePtr,
    d_d_attn_gated: CuDevicePtr,
    d_d_attn_raw: CuDevicePtr,
    d_dg_f32: CuDevicePtr,
    d_dqkv_f32: CuDevicePtr,
    d_dqkv_bf16: CuDevicePtr,
    d_d_fact: CuDevicePtr,
    d_d_fg: CuDevicePtr,
    d_d_fu: CuDevicePtr,
    d_lora_tmp_f32: CuDevicePtr,
    d_lora_tmp_bf16: CuDevicePtr,
    d_lora_dtmp_f32: CuDevicePtr,
    d_lora_dtmp_bf16: CuDevicePtr,
    d_lora_delta_f32: CuDevicePtr,
    d_lora_dx_f32: CuDevicePtr,

    // Chunked CE workspace
    d_row_idx: CuDevicePtr,
    d_targets: CuDevicePtr,
    d_h_chunk_bf16: CuDevicePtr,
    d_logits_f32: CuDevicePtr,
    d_dlogits_bf16: CuDevicePtr,
    d_d_h_chunk_bf16: CuDevicePtr,
    d_row_losses: CuDevicePtr,
    d_row_kl_losses: CuDevicePtr,
    d_row_ul_losses: CuDevicePtr,
    d_row_ce_scales: CuDevicePtr,
    d_row_kl_scales: CuDevicePtr,
    d_row_ul_scales: CuDevicePtr,
    d_forb_ids: CuDevicePtr,
    d_ref_h_final_bf16: Cell<CuDevicePtr>,
    d_ref_logits_f32: Cell<CuDevicePtr>,
    d_grad_norm_sq: CuDevicePtr,
    _gpu_lock: GpuLease,
}

mod boundary_align;
mod guided;
mod layers;
mod optim;
mod sft;

impl SparkLoraTrainer {
    pub fn new<P: AsRef<Path>>(hf_model_dir: P, cfg: LoraTrainConfig) -> Result<Self, String> {
        let gpu_lock = GpuLease::acquire(0, "spark-train")?;
        let ctx = CudaContext::new(0)?;
        ctx.set_current()?;
        let est_weights = ((T_VOCAB * T_H + T_H)
            + T_N_LAYERS
                * (2 * T_H
                    + T_QKV_DIM * T_H
                    + T_N_HEADS * T_H
                    + T_H * T_Q_DIM
                    + 3 * T_FFN * T_H))
            * 2;
        let est_ckpts = T_N_LAYERS * cfg.max_seq_len * T_H * 4;
        ctx.check_vram_budget(
            est_weights.saturating_add(est_ckpts),
            512 * 1024 * 1024,
            "SparkLoraTrainer",
        )?;
        let cublas = Cublas::new(ctx.stream)?;
        let k = TrainKernels::load(&ctx)?;
        let store = SafetensorsStore::open_dir(hf_model_dir)?;

        let embedding = upload_bf16(&ctx, &store, "model.embedding.weight", T_VOCAB * T_H)?;
        let final_norm = upload_bf16(&ctx, &store, "model.norm.weight", T_H)?;
        let mut layers = Vec::with_capacity(T_N_LAYERS);
        let mut loras = Vec::with_capacity(T_N_LAYERS);
        let mut rng = Rng::new(cfg.seed);

        for li in 0..T_N_LAYERS {
            let p = format!("model.layers.{li}");
            let is_sliding = (li + 1) % 4 != 0;
            let (rope_dim, rope_theta) = if is_sliding { (256, 10000.0f32) } else { (64, 5_000_000.0f32) };
            layers.push(TrainLayerWeights {
                input_norm: upload_bf16(&ctx, &store, &format!("{p}.input_layernorm.weight"), T_H)?,
                post_attn_norm: upload_bf16(&ctx, &store, &format!("{p}.post_attention_layernorm.weight"), T_H)?,
                qkv: upload_bf16(&ctx, &store, &format!("{p}.self_attn.q_k_v_proj.weight"), T_QKV_DIM * T_H)?,
                g_proj: upload_bf16(&ctx, &store, &format!("{p}.self_attn.g_proj.weight"), T_N_HEADS * T_H)?,
                out_proj: upload_bf16(&ctx, &store, &format!("{p}.self_attn.out_proj.weight"), T_H * T_Q_DIM)?,
                gate_proj: upload_bf16(&ctx, &store, &format!("{p}.mlp.gate_proj.weight"), T_FFN * T_H)?,
                up_proj: upload_bf16(&ctx, &store, &format!("{p}.mlp.up_proj.weight"), T_FFN * T_H)?,
                down_proj: upload_bf16(&ctx, &store, &format!("{p}.mlp.down_proj.weight"), T_H * T_FFN)?,
                is_sliding,
                rope_dim,
                rope_theta,
            });
            let base_id = (li as u64) * 16;
            loras.push(LayerLoraParams {
                qkv: alloc_lora_param(&ctx, T_H, T_QKV_DIM, cfg.rank, base_id + 1, &mut rng)?,
                out: alloc_lora_param(&ctx, T_Q_DIM, T_H, cfg.rank, base_id + 2, &mut rng)?,
                gate: alloc_lora_param(&ctx, T_H, T_FFN, cfg.rank, base_id + 3, &mut rng)?,
                up: alloc_lora_param(&ctx, T_H, T_FFN, cfg.rank, base_id + 4, &mut rng)?,
                down: alloc_lora_param(&ctx, T_FFN, T_H, cfg.rank, base_id + 5, &mut rng)?,
            });
        }

        let t = cfg.max_seq_len;
        let r = cfg.rank;
        let mut d_ckpts = Vec::with_capacity(T_N_LAYERS);
        for _ in 0..T_N_LAYERS {
            d_ckpts.push(ctx.alloc(t * T_H * 4)?);
        }
        let d_h_final_in = ctx.alloc(t * T_H * 4)?;
        let d_h_final_bf16 = ctx.alloc(t * T_H * 2)?;
        let d_inv_rms_final = ctx.alloc(t * 4)?;
        let d_ids = ctx.alloc(t * 4)?;

        let d_inv_rms_attn = ctx.alloc(t * 4)?;
        let d_inv_rms_ffn = ctx.alloc(t * 4)?;
        let d_x_norm = ctx.alloc(t * T_H * 2)?;
        let d_x_drop = ctx.alloc(t * T_FFN * 2)?;
        let d_qkv = ctx.alloc(t * T_QKV_DIM * 2)?;
        let d_g_f32 = ctx.alloc(t * T_N_HEADS * 4)?;
        let d_attn_raw = ctx.alloc(t * T_Q_DIM * 2)?;
        let d_attn_gated = ctx.alloc(t * T_Q_DIM * 2)?;
        let d_lse = ctx.alloc(T_N_HEADS * t * 4)?;
        let d_h_mid = ctx.alloc(t * T_H * 4)?;
        let d_ffn_norm = ctx.alloc(t * T_H * 2)?;
        let d_fg = ctx.alloc(t * T_FFN * 2)?;
        let d_fu = ctx.alloc(t * T_FFN * 2)?;
        let d_fact = ctx.alloc(t * T_FFN * 2)?;
        let d_proj_h = ctx.alloc(t * T_H * 2)?;

        let d_dh = ctx.alloc(t * T_H * 4)?;
        let d_dh_branch = ctx.alloc(t * T_H * 4)?;
        let d_d_attn_gated = ctx.alloc(t * T_Q_DIM * 2)?;
        let d_d_attn_raw = ctx.alloc(t * T_Q_DIM * 2)?;
        let d_dg_f32 = ctx.alloc(t * T_N_HEADS * 4)?;
        let d_dqkv_f32 = ctx.alloc(t * T_QKV_DIM * 4)?;
        let d_dqkv_bf16 = ctx.alloc(t * T_QKV_DIM * 2)?;
        let d_d_fact = ctx.alloc(t * T_FFN * 2)?;
        let d_d_fg = ctx.alloc(t * T_FFN * 2)?;
        let d_d_fu = ctx.alloc(t * T_FFN * 2)?;
        let d_lora_tmp_f32 = ctx.alloc(t * r * 4)?;
        let d_lora_tmp_bf16 = ctx.alloc(t * r * 2)?;
        let d_lora_dtmp_f32 = ctx.alloc(t * r * 4)?;
        let d_lora_dtmp_bf16 = ctx.alloc(t * r * 2)?;
        let d_lora_delta_f32 = ctx.alloc(t * T_FFN * 4)?;
        let d_lora_dx_f32 = ctx.alloc(t * T_FFN * 4)?;

        let d_row_idx = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_targets = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_h_chunk_bf16 = ctx.alloc(T_CE_CHUNK * T_H * 2)?;
        let d_logits_f32 = ctx.alloc(T_CE_CHUNK * T_VOCAB * 4)?;
        let d_dlogits_bf16 = ctx.alloc(T_CE_CHUNK * T_VOCAB * 2)?;
        let d_d_h_chunk_bf16 = ctx.alloc(T_CE_CHUNK * T_H * 2)?;
        let d_row_losses = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_row_kl_losses = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_row_ul_losses = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_row_ce_scales = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_row_kl_scales = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_row_ul_scales = ctx.alloc(T_CE_CHUNK * 4)?;
        let d_forb_ids = ctx.alloc(T_CE_CHUNK * T_MAX_FORBIDDEN * 4)?;
        let d_grad_norm_sq = ctx.alloc(4)?;

        ctx.sync()?;
        Ok(Self {
            ctx,
            cublas,
            k,
            lora_scale: cfg.alpha / (cfg.rank as f32),
            cfg,
            adam_step: 0,
            layer_active: [true; T_N_LAYERS],
            embedding,
            final_norm,
            layers,
            loras,
            d_ckpts,
            d_h_final_in,
            d_h_final_bf16,
            d_inv_rms_final,
            d_ids,
            d_inv_rms_attn,
            d_inv_rms_ffn,
            d_x_norm,
            d_x_drop,
            d_qkv,
            d_g_f32,
            d_attn_raw,
            d_attn_gated,
            d_lse,
            d_h_mid,
            d_ffn_norm,
            d_fg,
            d_fu,
            d_fact,
            d_proj_h,
            d_dh,
            d_dh_branch,
            d_d_attn_gated,
            d_d_attn_raw,
            d_dg_f32,
            d_dqkv_f32,
            d_dqkv_bf16,
            d_d_fact,
            d_d_fg,
            d_d_fu,
            d_lora_tmp_f32,
            d_lora_tmp_bf16,
            d_lora_dtmp_f32,
            d_lora_dtmp_bf16,
            d_lora_delta_f32,
            d_lora_dx_f32,
            d_row_idx,
            d_targets,
            d_h_chunk_bf16,
            d_logits_f32,
            d_dlogits_bf16,
            d_d_h_chunk_bf16,
            d_row_losses,
            d_row_kl_losses,
            d_row_ul_losses,
            d_row_ce_scales,
            d_row_kl_scales,
            d_row_ul_scales,
            d_forb_ids,
            d_ref_h_final_bf16: Cell::new(0),
            d_ref_logits_f32: Cell::new(0),
            d_grad_norm_sq,
            _gpu_lock: gpu_lock,
        })
    }

    pub fn set_active_layers(&mut self, mask: [bool; T_N_LAYERS]) {
        self.layer_active = mask;
    }

    pub fn active_layers(&self) -> [bool; T_N_LAYERS] {
        self.layer_active
    }

    pub fn num_trainable_params(&self) -> usize {
        self.loras.iter().enumerate().filter(|(li, _)| self.layer_active[*li]).map(|(_, l)| {
            [&l.qkv, &l.out, &l.gate, &l.up, &l.down]
                .iter()
                .map(|p| p.rank * (p.k_in + p.n_out))
                .sum::<usize>()
        }).sum()
    }

}

impl Drop for SparkLoraTrainer {
    fn drop(&mut self) {
        self.ctx.free(self.embedding);
        self.ctx.free(self.final_norm);
        for lw in &self.layers {
            for ptr in [
                lw.input_norm, lw.post_attn_norm, lw.qkv, lw.g_proj,
                lw.out_proj, lw.gate_proj, lw.up_proj, lw.down_proj,
            ] {
                self.ctx.free(ptr);
            }
        }
        for l in &self.loras {
            for p in [&l.qkv, &l.out, &l.gate, &l.up, &l.down] {
                for ptr in [
                    p.a_f32, p.a_bf16, p.da_f32, p.ma_f32, p.va_f32,
                    p.b_f32, p.b_bf16, p.db_f32, p.mb_f32, p.vb_f32,
                ] {
                    self.ctx.free(ptr);
                }
            }
        }
        for ptr in &self.d_ckpts {
            self.ctx.free(*ptr);
        }
        for ptr in [
            self.d_h_final_in, self.d_h_final_bf16, self.d_inv_rms_final, self.d_ids,
            self.d_inv_rms_attn, self.d_inv_rms_ffn, self.d_x_norm, self.d_x_drop,
            self.d_qkv, self.d_g_f32, self.d_attn_raw, self.d_attn_gated, self.d_lse,
            self.d_h_mid, self.d_ffn_norm, self.d_fg, self.d_fu, self.d_fact, self.d_proj_h,
            self.d_dh, self.d_dh_branch, self.d_d_attn_gated, self.d_d_attn_raw, self.d_dg_f32,
            self.d_dqkv_f32, self.d_dqkv_bf16, self.d_d_fact, self.d_d_fg, self.d_d_fu,
            self.d_lora_tmp_f32, self.d_lora_tmp_bf16, self.d_lora_dtmp_f32, self.d_lora_dtmp_bf16,
            self.d_lora_delta_f32, self.d_lora_dx_f32, self.d_row_idx, self.d_targets,
            self.d_h_chunk_bf16, self.d_logits_f32, self.d_dlogits_bf16, self.d_d_h_chunk_bf16,
            self.d_row_losses, self.d_row_kl_losses, self.d_row_ul_losses,
            self.d_row_ce_scales, self.d_row_kl_scales, self.d_row_ul_scales, self.d_forb_ids,
            self.d_ref_h_final_bf16.get(), self.d_ref_logits_f32.get(),
            self.d_grad_norm_sq,
        ] {
            self.ctx.free(ptr);
        }
        self.ctx.unload_module(self.k.module);
    }
}
