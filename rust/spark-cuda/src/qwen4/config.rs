use std::path::Path;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    LinearAttention,
    FullAttention,
}

pub struct Qwen4Config {
    pub hidden_size: usize,
    pub hc_count: usize,
    pub hc_lowrank: usize,
    pub num_hidden_layers: usize,
    pub layer_kinds: Vec<LayerKind>,
    pub vocab_size: usize,
    pub head_dim: usize,
    pub num_attention_heads: usize,
    pub num_key_value_heads: usize,
    pub rope_theta: f32,
    pub partial_rotary_factor: f32,
    pub rms_norm_eps: f32,
    pub linear_num_key_heads: usize,
    pub linear_num_value_heads: usize,
    pub linear_key_head_dim: usize,
    pub linear_value_head_dim: usize,
    pub linear_conv_kernel_dim: usize,
    pub moe_intermediate_size: usize,
    pub num_experts: usize,
    pub num_experts_per_tok: usize,
    pub shared_expert_intermediate_size: usize,
    pub norm_topk_prob: bool,
    pub indexer_budget: usize,
    pub indexer_compress_ratio: usize,
    pub indexer_head_dim: usize,
    pub indexer_kv_heads: usize,
    pub indexer_n_heads: usize,
    pub ngram_size: usize,
    pub heads_per_ngram: usize,
    pub ple_embed_dim: usize,
    pub ngram_vocab_size_base: usize,
    pub split_ngram_parts: usize,
    pub ple_conv_kernel_size: usize,
    pub ple_layer_ids: Vec<usize>,
    pub seed: u64,
    pub bos_token_id: i32,
    pub eos_token: i32,
    pub eos_token_ids: Vec<i32>,
}

fn get_usize(v: &Value, key: &str) -> Result<usize, String> {
    v.get(key)
        .and_then(|x| x.as_u64())
        .map(|x| x as usize)
        .ok_or_else(|| format!("config missing integer field {key}"))
}

fn get_f32(v: &Value, key: &str) -> Result<f32, String> {
    v.get(key)
        .and_then(|x| x.as_f64())
        .map(|x| x as f32)
        .ok_or_else(|| format!("config missing float field {key}"))
}

impl Qwen4Config {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(dir.join("config.json"))
            .map_err(|e| format!("read config.json: {e}"))?;
        let root: Value = serde_json::from_str(&raw).map_err(|e| format!("parse config.json: {e}"))?;
        let t = root.get("text_config").ok_or("config.json missing text_config")?;

        let hidden_size = get_usize(t, "hidden_size")?;
        let hc_count = get_usize(t, "hc_count")?;
        let hc_lowrank = get_usize(t, "hc_lowrank")?;
        let num_hidden_layers = get_usize(t, "num_hidden_layers")?;
        let vocab_size = get_usize(t, "vocab_size")?;
        let head_dim = get_usize(t, "head_dim")?;
        let num_attention_heads = get_usize(t, "num_attention_heads")?;
        let num_key_value_heads = get_usize(t, "num_key_value_heads")?;
        let rms_norm_eps = get_f32(t, "rms_norm_eps")?;

        let layer_types = t
            .get("layer_types")
            .and_then(|x| x.as_array())
            .ok_or("config missing layer_types")?;
        if layer_types.len() != num_hidden_layers {
            return Err(format!(
                "layer_types len {} != num_hidden_layers {}",
                layer_types.len(),
                num_hidden_layers
            ));
        }
        let mut layer_kinds = Vec::with_capacity(num_hidden_layers);
        for lt in layer_types {
            match lt.as_str() {
                Some("linear_attention") => layer_kinds.push(LayerKind::LinearAttention),
                Some("full_attention") => layer_kinds.push(LayerKind::FullAttention),
                other => return Err(format!("unsupported layer type: {other:?}")),
            }
        }

        let rope = t.get("rope_parameters").ok_or("config missing rope_parameters")?;
        let rope_theta = rope
            .get("rope_theta")
            .and_then(|x| x.as_f64())
            .ok_or("rope_parameters missing rope_theta")? as f32;
        let partial_rotary_factor = rope
            .get("partial_rotary_factor")
            .or_else(|| t.get("partial_rotary_factor"))
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0) as f32;

        let ple_layer_ids = t
            .get("ple_layer_ids")
            .and_then(|x| x.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as usize)).collect())
            .unwrap_or_default();

        let mut eos_token_ids = Vec::new();
        if let Ok(gen_txt) = std::fs::read_to_string(dir.join("generation_config.json"))
            && let Ok(gen_cfg) = serde_json::from_str::<Value>(&gen_txt)
            && let Some(eos) = gen_cfg.get("eos_token_id")
        {
            if let Some(a) = eos.as_array() {
                for x in a {
                    if let Some(n) = x.as_i64() {
                        eos_token_ids.push(n as i32);
                    }
                }
            } else if let Some(n) = eos.as_i64() {
                eos_token_ids.push(n as i32);
            }
        }
        if eos_token_ids.is_empty() {
            let eos = t.get("eos_token_id");
            if let Some(a) = eos.and_then(|x| x.as_array()) {
                for x in a {
                    if let Some(n) = x.as_i64() {
                        eos_token_ids.push(n as i32);
                    }
                }
            } else if let Some(n) = eos.and_then(|x| x.as_i64()) {
                eos_token_ids.push(n as i32);
            }
        }
        let bos_token_id = t
            .get("bos_token_id")
            .and_then(|x| x.as_i64())
            .map(|x| x as i32)
            .unwrap_or(248044);
        let eos_token = t
            .get("eos_token_id")
            .and_then(|x| {
                x.as_i64()
                    .or_else(|| x.as_array().and_then(|a| a.first().and_then(|v| v.as_i64())))
            })
            .map(|x| x as i32)
            .unwrap_or(248044);

        let cfg = Self {
            hidden_size,
            hc_count,
            hc_lowrank,
            num_hidden_layers,
            layer_kinds,
            vocab_size,
            head_dim,
            num_attention_heads,
            num_key_value_heads,
            rope_theta,
            partial_rotary_factor,
            rms_norm_eps,
            linear_num_key_heads: get_usize(t, "linear_num_key_heads")?,
            linear_num_value_heads: get_usize(t, "linear_num_value_heads")?,
            linear_key_head_dim: get_usize(t, "linear_key_head_dim")?,
            linear_value_head_dim: get_usize(t, "linear_value_head_dim")?,
            linear_conv_kernel_dim: get_usize(t, "linear_conv_kernel_dim")?,
            moe_intermediate_size: get_usize(t, "moe_intermediate_size")?,
            num_experts: get_usize(t, "num_experts")?,
            num_experts_per_tok: get_usize(t, "num_experts_per_tok")?,
            shared_expert_intermediate_size: get_usize(t, "shared_expert_intermediate_size")?,
            norm_topk_prob: t.get("norm_topk_prob").and_then(|x| x.as_bool()).unwrap_or(true),
            indexer_budget: get_usize(t, "indexer_budget")?,
            indexer_compress_ratio: get_usize(t, "indexer_compress_ratio")?,
            indexer_head_dim: get_usize(t, "indexer_head_dim")?,
            indexer_kv_heads: get_usize(t, "indexer_kv_heads")?,
            indexer_n_heads: get_usize(t, "indexer_n_heads")?,
            ngram_size: get_usize(t, "ngram_size")?,
            heads_per_ngram: get_usize(t, "heads_per_ngram")?,
            ple_embed_dim: get_usize(t, "ple_embed_dim")?,
            ngram_vocab_size_base: get_usize(t, "ngram_vocab_size_base")?,
            split_ngram_parts: get_usize(t, "split_ngram_parts")?,
            ple_conv_kernel_size: get_usize(t, "ple_conv_kernel_size")?,
            ple_layer_ids,
            seed: t.get("seed").and_then(|x| x.as_u64()).unwrap_or(1234),
            bos_token_id,
            eos_token,
            eos_token_ids,
        };

        cfg.validate()?;
        Ok(cfg)
    }

    pub fn ple_layer_index(&self, layer_idx: usize) -> Option<usize> {
        self.ple_layer_ids.iter().position(|&id| id == layer_idx + 1)
    }

    pub fn hc_hidden(&self) -> usize {
        self.hc_count * self.hidden_size
    }

    pub fn rope_dim(&self) -> usize {
        ((self.head_dim as f32) * self.partial_rotary_factor).round() as usize
    }

    pub fn ngram_heads(&self) -> usize {
        (self.ngram_size - 1) * self.heads_per_ngram
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.hidden_size != 2048
            || self.hc_count != 4
            || self.num_hidden_layers != 40
            || self.num_experts != 256
            || self.num_experts_per_tok != 8
        {
            return Err(format!(
                "unexpected Qwen4 shape: hidden={} hc={} layers={} experts={} topk={}",
                self.hidden_size,
                self.hc_count,
                self.num_hidden_layers,
                self.num_experts,
                self.num_experts_per_tok
            ));
        }
        if self.rope_dim() != 64 {
            return Err(format!("unsupported rope_dim {}", self.rope_dim()));
        }
        if self.hc_lowrank != 256
            || self.head_dim != 256
            || self.num_attention_heads != 16
            || self.num_key_value_heads != 2
            || self.linear_num_key_heads != 16
            || self.linear_num_value_heads != 32
            || self.linear_key_head_dim != 128
            || self.linear_value_head_dim != 128
            || self.linear_conv_kernel_dim != 4
            || self.moe_intermediate_size != 512
            || self.shared_expert_intermediate_size != 512
            || self.ple_conv_kernel_size != 4
            || self.ple_embed_dim != 2048
        {
            return Err("unsupported Qwen4 config dimensions for native kernels".to_string());
        }
        Ok(())
    }
}
