use std::path::Path;

use super::*;

impl SparkEngine {
    pub fn clear_kv_cache(&mut self) -> Result<(), String> {
        self.tgt.ctx.set_current()?;
        self.tgt.clear_kv()?;
        self.dft.clear_kv(&self.tgt)?;
        self.cached_ids.clear();
        self.cached_dft_len = 0;
        self.cached_max_written = 0;
        self.cached_lora_sig = self.current_lora_sig();
        Ok(())
    }

    pub(super) fn destroy_lora_graphs(&mut self) {
        for lg in self.lora_graphs.drain(..) {
            self.tgt.ctx.destroy_graph(lg.m1_cap);
            self.tgt.ctx.destroy_graph(lg.m4);
            self.tgt.ctx.destroy_graph(lg.m8);
        }
    }


    pub(super) fn ensure_lora_graphs_for(&mut self, vocab_name: Option<&str>) -> Result<(CuGraphExec, CuGraphExec, CuGraphExec), String> {
        let cur_sig = self.current_lora_sig();
        let v_key = vocab_name.unwrap_or("all").to_string();
        if let Some(pos) = self.lora_graphs.iter().position(|lg| lg.sig == cur_sig && lg.vocab_key == v_key) {
            let hit = self.lora_graphs.remove(pos);
            let out = (hit.m1_cap, hit.m4, hit.m8);
            self.lora_graphs.push(hit);
            return Ok(out);
        }
        let active_vocab = if let Some(vn) = vocab_name {
            Some(self.ensure_lang_vocab(vn)?)
        } else {
            None
        };
        while self.lora_graphs.len() >= MAX_LORA_GRAPH_CACHE {
            let evicted = self.lora_graphs.remove(0);
            self.tgt.ctx.destroy_graph(evicted.m1_cap);
            self.tgt.ctx.destroy_graph(evicted.m4);
            self.tgt.ctx.destroy_graph(evicted.m8);
        }
        self.tgt.ctx.set_current()?;
        let lora_refs: Vec<(&LoraAdapter, f32)> = self
            .active_loras
            .iter()
            .filter_map(|(n, s)| self.loras.get(n).map(|a| (a, *s)))
            .collect();
        self.tgt.set_pos(0)?;
        self.tgt.embed_tokens(&[0])?;
        let m1_cap = self.tgt.ctx.capture_graph(|| {
            self.tgt.forward_graph_body_modular(1, true, true, &lora_refs, None)
        })?;
        if let Err(e) = self.tgt.embed_tokens(&[0, 1, 2, 3]) {
            self.tgt.ctx.destroy_graph(m1_cap);
            return Err(e);
        }
        let m4 = match self.tgt.ctx.capture_graph(|| {
            self.tgt.forward_graph_body_modular(4, true, true, &lora_refs, active_vocab)
        }) {
            Ok(g) => g,
            Err(e) => {
                self.tgt.ctx.destroy_graph(m1_cap);
                return Err(e);
            }
        };
        if let Err(e) = self.tgt.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7]) {
            self.tgt.ctx.destroy_graph(m1_cap);
            self.tgt.ctx.destroy_graph(m4);
            return Err(e);
        }
        let m8 = match self.tgt.ctx.capture_graph(|| {
            self.tgt.forward_graph_body_modular(8, true, true, &lora_refs, active_vocab)
        }) {
            Ok(g) => g,
            Err(e) => {
                self.tgt.ctx.destroy_graph(m1_cap);
                self.tgt.ctx.destroy_graph(m4);
                return Err(e);
            }
        };
        self.lora_graphs.push(LoraGraphs {
            sig: cur_sig,
            vocab_key: v_key,
            m1_cap,
            m4,
            m8,
        });
        Ok((m1_cap, m4, m8))
    }

    pub fn load_lora<P: AsRef<Path>>(&mut self, name: &str, path: P) -> Result<Vec<String>, String> {
        self.tgt.ctx.set_current()?;
        if !path.as_ref().exists() {
            return Err(format!("LoRA adapter not found: {}", path.as_ref().display()));
        }
        if self.tgt.nv.is_some() {
            let norm = normalize_lora_path(path.as_ref());
            if self.merged_lora_path.as_deref() == Some(norm.as_str()) {
                if !self.merged_loras.iter().any(|n| n == name) {
                    self.merged_loras.push(name.to_string());
                }
                return Ok(self.loaded_loras());
            }
            return Err(format!(
                "Dynamic LoRA '{}' is not supported on the NVFP4 backend; only the statically merged LoRA is active",
                name
            ));
        }
        self.destroy_lora_graphs();
        let adapter = LoraAdapter::load(&self.tgt.ctx, name, path)?;
        self.tgt.ensure_lora_tmp_capacity(adapter.max_rank)?;
        if let Some(mut old) = self.loras.insert(name.to_string(), adapter) {
            old.destroy(&self.tgt.ctx);
            self.active_loras.retain(|(n, _)| n != name);
            self.clear_kv_cache()?;
        }
        Ok(self.loaded_loras())
    }

    pub fn set_loras(&mut self, active: &[(String, f32)]) -> Result<(), String> {
        if self.tgt.nv.is_some() {
            for (name, scale) in active {
                if scale.abs() <= 1e-12 {
                    continue;
                }
                if !self.merged_loras.iter().any(|n| n == name) {
                    return Err(format!("LoRA adapter not loaded on NVFP4 backend: {name}"));
                }
            }
            return Ok(());
        }
        for (name, _) in active {
            if !self.loras.contains_key(name) {
                return Err(format!("LoRA adapter not loaded: {name}"));
            }
        }
        let filtered: Vec<(String, f32)> = active
            .iter()
            .filter(|(_, s)| s.abs() > 1e-12)
            .cloned()
            .collect();
        let new_sig = Self::sig_for(&filtered);
        if new_sig != self.cached_lora_sig {
            self.cached_ids.clear();
            self.cached_dft_len = 0;
            self.cached_max_written = 0;
        }
        self.active_loras = filtered;
        Ok(())
    }

    pub(super) fn sig_for(active: &[(String, f32)]) -> Vec<(String, u32)> {
        active.iter().map(|(n, s)| (n.clone(), s.to_bits())).collect()
    }

    pub(super) fn current_lora_sig(&self) -> Vec<(String, u32)> {
        Self::sig_for(&self.active_loras)
    }

}
