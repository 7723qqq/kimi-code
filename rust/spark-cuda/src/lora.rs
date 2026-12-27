use std::path::Path;

use half::{bf16, f16};

use crate::cuda::{CuDevicePtr, CudaContext};
use crate::gguf::{GgmlType, GgufFile, GgufValue};
use crate::model::{FFN, H, N_LAYERS, Q_DIM, QKV_DIM};

pub struct LoraProjection {
    pub a_f16: CuDevicePtr,
    pub b_f16: CuDevicePtr,
    pub k_in: usize,
    pub n_out: usize,
    pub rank: usize,
}

pub struct LoraLayer {
    pub attn_qkv: Option<LoraProjection>,
    pub attn_output: Option<LoraProjection>,
    pub ffn_gate: Option<LoraProjection>,
    pub ffn_up: Option<LoraProjection>,
    pub ffn_down: Option<LoraProjection>,
}

pub struct LoraAdapter {
    pub name: String,
    pub alpha: f32,
    pub max_rank: usize,
    pub route_early_id: i32,
    pub layers: Vec<LoraLayer>,
}

fn to_f16_bytes(ggml_type: GgmlType, raw: &[u8]) -> Result<Vec<u8>, String> {
    match ggml_type {
        GgmlType::F16 => Ok(raw.to_vec()),
        GgmlType::F32 => {
            let mut out = Vec::with_capacity(raw.len() / 2);
            for chunk in raw.chunks_exact(4) {
                let v = f32::from_le_bytes(chunk.try_into().unwrap());
                out.extend_from_slice(&f16::from_f32(v).to_le_bytes());
            }
            Ok(out)
        }
        GgmlType::BF16 => {
            let mut out = Vec::with_capacity(raw.len());
            for chunk in raw.chunks_exact(2) {
                let b = u16::from_le_bytes(chunk.try_into().unwrap());
                let v = bf16::from_bits(b).to_f32();
                out.extend_from_slice(&f16::from_f32(v).to_le_bytes());
            }
            Ok(out)
        }
        other => Err(format!("unsupported LoRA tensor dtype: {other:?}")),
    }
}

fn read_alpha(gguf: &GgufFile) -> Option<f32> {
    match gguf.kv.get("adapter.lora.alpha") {
        Some(GgufValue::F64(v)) => Some(*v as f32),
        Some(GgufValue::U64(v)) => Some(*v as f32),
        Some(GgufValue::I64(v)) => Some(*v as f32),
        _ => None,
    }
}

fn load_proj(
    ctx: &CudaContext,
    gguf: &mut GgufFile,
    layer_idx: usize,
    proj_name: &str,
    expected_k: usize,
    expected_n: usize,
) -> Result<Option<LoraProjection>, String> {
    let candidates = [
        (
            format!("blk.{layer_idx}.{proj_name}.weight.lora_a"),
            format!("blk.{layer_idx}.{proj_name}.weight.lora_b"),
        ),
        (
            format!("blk.{layer_idx}.{proj_name}.lora_a"),
            format!("blk.{layer_idx}.{proj_name}.lora_b"),
        ),
    ];
    let Some((name_a, name_b)) = candidates
        .iter()
        .find(|(a, b)| gguf.tensors.contains_key(a) && gguf.tensors.contains_key(b))
        .cloned()
    else {
        return Ok(None);
    };
    let (info_a, raw_a) = gguf.read_tensor_bytes(&name_a)?;
    let (info_b, raw_b) = gguf.read_tensor_bytes(&name_b)?;
    if info_a.dims.len() != 2 || info_b.dims.len() != 2 {
        return Err(format!("LoRA tensor {name_a}/{name_b} must be 2D"));
    }
    let k_in = info_a.dims[0];
    let r_a = info_a.dims[1];
    let r_b = info_b.dims[0];
    let n_out = info_b.dims[1];
    if k_in != expected_k || n_out != expected_n || r_a != r_b || r_a == 0 {
        return Err(format!(
            "LoRA shape mismatch for {name_a}/{name_b}: got [{k_in}, {r_a}] and [{r_b}, {n_out}], expected [{expected_k}, r] and [r, {expected_n}]"
        ));
    }
    let a_bytes = to_f16_bytes(info_a.ggml_type, &raw_a)?;
    let b_bytes = to_f16_bytes(info_b.ggml_type, &raw_b)?;
    let a_f16 = ctx.alloc(a_bytes.len())?;
    let b_f16 = match ctx.alloc(b_bytes.len()) {
        Ok(p) => p,
        Err(e) => {
            ctx.free(a_f16);
            return Err(e);
        }
    };
    if let Err(e) = ctx.htod_async(a_f16, &a_bytes).and_then(|_| ctx.htod_async(b_f16, &b_bytes)) {
        ctx.free(a_f16);
        ctx.free(b_f16);
        return Err(e);
    }
    Ok(Some(LoraProjection {
        a_f16,
        b_f16,
        k_in,
        n_out,
        rank: r_a,
    }))
}

impl LoraAdapter {
    pub fn load<P: AsRef<Path>>(ctx: &CudaContext, name: &str, path: P) -> Result<Self, String> {
        let mut gguf = GgufFile::open(path)?;
        let alpha_opt = read_alpha(&gguf);
        let mut layers = Vec::with_capacity(N_LAYERS);
        let mut max_rank = 0usize;
        let mut loaded_any = false;
        for l in 0..N_LAYERS {
            let attn_qkv = load_proj(ctx, &mut gguf, l, "attn_qkv", H, QKV_DIM)?;
            let attn_output = load_proj(ctx, &mut gguf, l, "attn_output", Q_DIM, H)?;
            let ffn_gate = load_proj(ctx, &mut gguf, l, "ffn_gate", H, FFN)?;
            let ffn_up = load_proj(ctx, &mut gguf, l, "ffn_up", H, FFN)?;
            let ffn_down = load_proj(ctx, &mut gguf, l, "ffn_down", FFN, H)?;
            for p in [&attn_qkv, &attn_output, &ffn_gate, &ffn_up, &ffn_down]
                .into_iter()
                .flatten()
            {
                loaded_any = true;
                max_rank = max_rank.max(p.rank);
            }
            layers.push(LoraLayer {
                attn_qkv,
                attn_output,
                ffn_gate,
                ffn_up,
                ffn_down,
            });
        }
        ctx.sync()?;
        if !loaded_any {
            return Err("GGUF LoRA file contains no recognized Spark projection pairs".into());
        }
        let alpha = alpha_opt.unwrap_or(max_rank as f32);
        Ok(Self {
            name: name.to_string(),
            alpha,
            max_rank,
            route_early_id: 0,
            layers,
        })
    }

    pub fn effective_scale(&self, user_scale: f32, rank: usize) -> f32 {
        user_scale * (self.alpha / (rank.max(1) as f32))
    }

    pub fn destroy(&mut self, ctx: &CudaContext) {
        for layer in &mut self.layers {
            for slot in [
                &mut layer.attn_qkv,
                &mut layer.attn_output,
                &mut layer.ffn_gate,
                &mut layer.ffn_up,
                &mut layer.ffn_down,
            ] {
                if let Some(p) = slot.take() {
                    ctx.free(p.a_f16);
                    ctx.free(p.b_f16);
                }
            }
        }
    }
}
