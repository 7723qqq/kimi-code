use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use tokenizers::Tokenizer;
use serde::Serialize;

use crate::cuda::{CuDevicePtr, CuFunction, CuGraphExec};
use crate::dspark::{BLOCK_SIZE, DSparkDraftEngine};
use crate::grammar::Grammar;
use crate::lora::LoraAdapter;
use crate::model::{H, MAX_PREFILL_M, NvMode, SLIDING_WINDOW, SparkTargetEngine, VOCAB};
use crate::pointer_head::{PointerHead, encode_pointer_prompt};

pub const DEFAULT_EOS_ID: i32 = 1;
const RING_CACHE_CAP: usize = 1024;
const SPARK_BOS: &str = "<｜start▁of▁sentence｜>";
const SPARK_EOS: &str = "<｜end▁of▁sentence｜>";

mod decide;
mod generate;
mod graph_cache;
mod lang_route;
mod prefill;
mod sampling;
mod token_boundary;
#[cfg(test)]
mod tests;

pub use self::decide::softmax_scaled_f64;
pub use self::token_boundary::{PromptSegment, build_added_token_guards, encode_segments_with_tokenizer, sanitize_boundary_tags, truncate_preserving_system};
use self::lang_route::{build_token_bytes, build_token_lang_routes};
use self::sampling::detect_loop;
use self::token_boundary::common_prefix_len;

#[derive(Clone, Debug, Serialize)]
pub struct StreamChunk {
    pub t_ms: f64,
    pub tok: u32,
    pub acc: u32,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct GenerateOptions {
    pub max_tokens: usize,
    pub temperature: f32,
    pub top_p: f32,
    pub conf_thresh: f32,
    pub loop_escape: bool,
    pub escape_temp: f32,
    pub escape_burst: usize,
    pub repeat_penalty: f32,
    pub stop_strings: Vec<String>,
    pub grammar: Option<String>,
    pub grammar_root: Option<String>,
    pub lang_vocab: Option<String>,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            max_tokens: 16384,
            temperature: 0.0,
            top_p: 0.95,
            conf_thresh: 0.40,
            loop_escape: true,
            escape_temp: 0.85,
            escape_burst: 64,
            repeat_penalty: 1.08,
            stop_strings: vec!["<｜end▁of▁sentence｜>".to_string()],
            grammar: None,
            grammar_root: None,
            lang_vocab: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GenerateResult {
    pub text: String,
    pub tokens: usize,
    pub wall_ms: f64,
    pub tps: f64,
    pub stop_reason: String,
    pub steps: usize,
    pub drafted: usize,
    pub accepted: usize,
    pub m4_steps: usize,
    pub loop_escapes: usize,
    pub draft_ms: f64,
    pub verify_ms: f64,
    pub inject_ms: f64,
    pub prefill_ms: f64,
    pub prefix_reused_tokens: usize,
    pub prefix_cache_hit: bool,
}


const MAX_COMPACT: usize = 2048;
const MAX_LORA_GRAPH_CACHE: usize = 4;
const EH_OFF_LSE: usize = 0;
const EH_OFF_CNT: usize = 32;
const EH_OFF_IDS: usize = 64;
const EH_OFF_PR: usize = EH_OFF_IDS + 8 * MAX_COMPACT * 4;
const EH_IO_BYTES: usize = EH_OFF_PR + 8 * MAX_COMPACT * 4;

struct LoraGraphs {
    sig: Vec<(String, u32)>,
    vocab_key: String,
    m1_cap: CuGraphExec,
    m4: CuGraphExec,
    m8: CuGraphExec,
}

pub struct SparkEngine {
    pub tgt: SparkTargetEngine,
    pub dft: DSparkDraftEngine,
    tokenizer: Tokenizer,
    token_bytes: Vec<Vec<u8>>,
    token_lang_route: Vec<i32>,
    added_tokens_sorted: Vec<String>,
    added_token_ids: HashSet<i32>,
    h_io: *mut u8,
    loras: BTreeMap<String, LoraAdapter>,
    merged_lora_path: Option<String>,
    merged_loras: Vec<String>,
    lang_vocabs: BTreeMap<String, (CuDevicePtr, usize)>,
    active_loras: Vec<(String, f32)>,
    pointer_heads: BTreeMap<String, PointerHead>,
    lora_graphs: Vec<LoraGraphs>,
    cached_ids: Vec<i32>,
    cached_dft_len: usize,
    cached_max_written: usize,
    cached_lora_sig: Vec<(String, u32)>,
    f_sample_gumbel: CuFunction,
    f_repeat_pen: CuFunction,
    f_lse_s1: CuFunction,
    f_lse_s2: CuFunction,
    f_compact_gt: CuFunction,
    d_recent: CuDevicePtr,
    d_t_pm: CuDevicePtr,
    d_t_pl: CuDevicePtr,
    d_t_lse: CuDevicePtr,
    d_comp_ids: CuDevicePtr,
    d_comp_pr: CuDevicePtr,
    d_comp_cnt: CuDevicePtr,
    rng_state: u64,
    pub max_ctx: usize,
    pub calls: u64,
    pub prefix_hits: u64,
}

unsafe impl Send for SparkEngine {}


impl SparkEngine {
    pub fn load<P: AsRef<Path>>(
        target_gguf: P,
        draft_gguf: P,
        tokenizer_json: P,
        max_ctx: usize,
    ) -> Result<Self, String> {
        let tgt = SparkTargetEngine::load(target_gguf, max_ctx)?;
        Self::init_from_target(tgt, draft_gguf.as_ref(), tokenizer_json.as_ref(), max_ctx, None)
    }

    pub fn load_nvfp4<P: AsRef<Path>>(
        hf_dir: P,
        draft_gguf: P,
        tokenizer_json: P,
        max_ctx: usize,
        merge_lora: Option<(&Path, f32)>,
        imp_path: Option<&Path>,
    ) -> Result<Self, String> {
        let merged_lora_path = merge_lora.map(|(p, _)| normalize_lora_path(p));
        let tgt = SparkTargetEngine::load_nvfp4_full_opts_with_assets(
            hf_dir,
            max_ctx,
            NvMode::W4A4ExactK16,
            false,
            true,
            false,
            true,
            false,
            merge_lora,
            imp_path,
        )?;
        Self::init_from_target(
            tgt,
            draft_gguf.as_ref(),
            tokenizer_json.as_ref(),
            max_ctx,
            merged_lora_path,
        )
    }

    fn init_from_target(
        mut tgt: SparkTargetEngine,
        draft_gguf: &Path,
        tokenizer_json: &Path,
        max_ctx: usize,
        merged_lora_path: Option<String>,
    ) -> Result<Self, String> {
        let tokenizer = Tokenizer::from_file(tokenizer_json)
            .map_err(|e| format!("failed to load tokenizer: {e}"))?;
        let token_bytes = build_token_bytes(&tokenizer, VOCAB);
        let token_lang_route = build_token_lang_routes(&tokenizer, VOCAB);
        let (added_tokens_sorted, added_token_ids) = build_added_token_guards(&tokenizer);
        let mut dft = DSparkDraftEngine::load(&tgt, draft_gguf)?;
        let f_sample_gumbel = tgt.ctx.get_fn(tgt.module, "sample_gumbel_stage1")?;
        let f_repeat_pen = tgt.ctx.get_fn(tgt.module, "repeat_penalty_f32")?;
        let f_lse_s1 = tgt.ctx.get_fn(tgt.module, "logits_lse_s1")?;
        let f_lse_s2 = tgt.ctx.get_fn(tgt.module, "logits_lse_s2")?;
        let f_compact_gt = tgt.ctx.get_fn(tgt.module, "logits_compact_prob_gt")?;
        let d_recent = tgt.ctx.alloc(512 * 4)?;
        let d_t_pm = tgt.ctx.alloc(8 * 256 * 4)?;
        let d_t_pl = tgt.ctx.alloc(8 * 256 * 4)?;
        let d_t_lse = tgt.ctx.alloc(8 * 4)?;
        let d_comp_ids = tgt.ctx.alloc(8 * MAX_COMPACT * 4)?;
        let d_comp_pr = tgt.ctx.alloc(8 * MAX_COMPACT * 4)?;
        let d_comp_cnt = tgt.ctx.alloc(8 * 4)?;
        let h_io = tgt.ctx.alloc_pinned(EH_IO_BYTES)?;

        tgt.clear_kv()?;
        dft.clear_kv(&tgt)?;
        tgt.embed_tokens(&[0])?;
        tgt.capture_m1_self_loop_graph()?;
        tgt.capture_m1_cap_graph()?;
        tgt.embed_tokens(&[0, 1, 2, 3])?;
        tgt.capture_m4_verify_graph()?;
        tgt.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?;
        tgt.capture_m8_verify_graph()?;
        dft.set_draft_inputs(&tgt, 0, 0)?;
        dft.capture_draft_graph(&tgt)?;
        dft.capture_draft_sample_graph(&tgt)?;
        tgt.clear_kv()?;
        dft.clear_kv(&tgt)?;

        Ok(Self {
            tgt,
            dft,
            tokenizer,
            token_bytes,
            token_lang_route,
            added_tokens_sorted,
            added_token_ids,
            h_io,
            loras: BTreeMap::new(),
            merged_lora_path,
            merged_loras: Vec::new(),
            lang_vocabs: BTreeMap::new(),
            active_loras: Vec::new(),
            pointer_heads: BTreeMap::new(),
            lora_graphs: Vec::new(),
            cached_ids: Vec::new(),
            cached_dft_len: 0,
            cached_max_written: 0,
            cached_lora_sig: Vec::new(),
            f_sample_gumbel,
            f_repeat_pen,
            f_lse_s1,
            f_lse_s2,
            f_compact_gt,
            d_recent,
            d_t_pm,
            d_t_pl,
            d_t_lse,
            d_comp_ids,
            d_comp_pr,
            d_comp_cnt,
            rng_state: 0x517cc1b727220a95u64,
            max_ctx,
            calls: 0,
            prefix_hits: 0,
        })
    }

    pub fn loaded_loras(&self) -> Vec<String> {
        let mut out: Vec<String> = self.loras.keys().cloned().collect();
        for name in &self.merged_loras {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        out
    }

    pub fn loaded_pointer_heads(&self) -> Vec<String> {
        self.pointer_heads.keys().cloned().collect()
    }

    pub fn load_pointer_head<P: AsRef<Path>>(&mut self, name: &str, path: P) -> Result<Vec<String>, String> {
        if !path.as_ref().exists() {
            return Err(format!("Pointer head not found: {}", path.as_ref().display()));
        }
        let head = PointerHead::load(path, H)?;
        self.pointer_heads.insert(name.to_string(), head);
        Ok(self.loaded_pointer_heads())
    }

    pub fn active_loras(&self) -> Vec<(String, f32)> {
        self.active_loras.clone()
    }

    pub fn cached_tokens(&self) -> usize {
        self.cached_ids.len()
    }


    pub fn encode(&self, text: &str) -> Result<Vec<i32>, String> {
        let enc = self
            .tokenizer
            .encode(text, false)
            .map_err(|e| format!("tokenize failed: {e}"))?;
        Ok(enc.get_ids().iter().map(|&x| x as i32).collect())
    }

    pub fn encode_segments(&self, segments: &[PromptSegment<'_>]) -> Result<Vec<i32>, String> {
        encode_segments_with_tokenizer(
            &self.tokenizer,
            &self.added_tokens_sorted,
            &self.added_token_ids,
            segments,
        )
    }

    pub fn decode(&self, ids: &[i32]) -> Result<String, String> {
        let u: Vec<u32> = ids.iter().filter(|&&x| x >= 0).map(|&x| x as u32).collect();
        self.tokenizer
            .decode(&u, false)
            .map_err(|e| format!("detokenize failed: {e}"))
    }

}

fn normalize_lora_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    resolved.to_string_lossy().replace('\\', "/").to_ascii_lowercase()
}

impl Drop for SparkEngine {
    fn drop(&mut self) {
        let _ = self.tgt.ctx.set_current();
        self.destroy_lora_graphs();
        for adapter in self.loras.values_mut() {
            adapter.destroy(&self.tgt.ctx);
        }
        self.loras.clear();
        for &(ptr, _) in self.lang_vocabs.values() {
            self.tgt.ctx.free(ptr);
        }
        self.lang_vocabs.clear();
        for p in [
            self.d_recent,
            self.d_t_pm,
            self.d_t_pl,
            self.d_t_lse,
            self.d_comp_ids,
            self.d_comp_pr,
            self.d_comp_cnt,
        ] {
            self.tgt.ctx.free(p);
        }
        self.tgt.ctx.free_pinned(self.h_io);
        self.h_io = std::ptr::null_mut();
        self.dft.destroy(&self.tgt);
    }
}

