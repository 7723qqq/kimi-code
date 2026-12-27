use std::collections::HashMap;

use tokenizers::Tokenizer;

use super::*;

pub(super) fn build_gpt2_byte_decoder() -> HashMap<char, u8> {
    let mut bs: Vec<u8> = (b'!'..=b'~').collect();
    bs.extend(0xA1u8..=0xACu8);
    bs.extend(0xAEu8..=0xFFu8);
    let mut cs: Vec<u32> = bs.iter().map(|&b| b as u32).collect();
    let mut n = 0u32;
    for b in 0u8..=255u8 {
        if !bs.contains(&b) {
            bs.push(b);
            cs.push(256 + n);
            n += 1;
        }
    }
    let mut map = HashMap::with_capacity(256);
    for (b, c) in bs.into_iter().zip(cs.into_iter()) {
        if let Some(ch) = char::from_u32(c) {
            map.insert(ch, b);
        }
    }
    map
}

pub(super) fn build_token_lang_routes(tokenizer: &Tokenizer, vocab_size: usize) -> Vec<i32> {
    let byte_dec = build_gpt2_byte_decoder();
    let added = tokenizer.get_added_tokens_decoder();
    let mut routes = vec![0i32; vocab_size];
    for id in 0..vocab_size {
        if added.contains_key(&(id as u32)) {
            routes[id] = 0;
            continue;
        }
        let Some(tok_str) = tokenizer.id_to_token(id as u32) else {
            continue;
        };
        let mut raw = Vec::with_capacity(tok_str.len());
        let mut all_byte = true;
        for ch in tok_str.chars() {
            if let Some(&b) = byte_dec.get(&ch) {
                raw.push(b);
            } else {
                all_byte = false;
                break;
            }
        }
        if !all_byte {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&raw) else {
            continue;
        };
        if text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3000}'..='\u{303f}').contains(&c)) {
            routes[id] = 1;
        } else if text.bytes().all(|b| b < 0x80) && text.chars().any(|c| c.is_ascii_alphabetic()) {
            routes[id] = 2;
        }
    }
    routes
}

pub(super) fn build_token_bytes(tokenizer: &Tokenizer, vocab_size: usize) -> Vec<Vec<u8>> {
    let byte_dec = build_gpt2_byte_decoder();
    let added = tokenizer.get_added_tokens_decoder();
    let mut table = Vec::with_capacity(vocab_size);
    for id in 0..vocab_size {
        if id == DEFAULT_EOS_ID as usize {
            table.push(Vec::new());
            continue;
        }
        if let Some(info) = added.get(&(id as u32))
            && info.special
        {
            table.push(Vec::new());
            continue;
        }
        let Some(tok_str) = tokenizer.id_to_token(id as u32) else {
            table.push(Vec::new());
            continue;
        };
        let mut raw = Vec::with_capacity(tok_str.len());
        let mut all_byte_level = true;
        for ch in tok_str.chars() {
            if let Some(&b) = byte_dec.get(&ch) {
                raw.push(b);
            } else {
                all_byte_level = false;
                break;
            }
        }
        if all_byte_level {
            table.push(raw);
        } else {
            table.push(tok_str.into_bytes());
        }
    }
    table
}


impl SparkEngine {
    pub fn set_lora_route(&mut self, name: &str, route_early_id: i32) -> Result<(), String> {
        let Some(adapter) = self.loras.get_mut(name) else {
            return Err(format!("LoRA adapter not loaded: {name}"));
        };
        if adapter.route_early_id != route_early_id {
            adapter.route_early_id = route_early_id;
            self.destroy_lora_graphs();
            self.cached_ids.clear();
            self.cached_dft_len = 0;
            self.cached_max_written = 0;
        }
        Ok(())
    }

    pub fn token_lang_route(&self, id: i32) -> i32 {
        self.token_lang_route.get(id.max(0) as usize).copied().unwrap_or(0)
    }

    pub(super) fn has_early_token_routing(&self) -> bool {
        self.active_loras.iter().any(|(n, s)| {
            s.abs() > 1e-12 && self.loras.get(n).is_some_and(|a| a.route_early_id != 0)
        })
    }

    pub(super) fn ensure_lang_vocab(&mut self, name: &str) -> Result<(CuDevicePtr, usize), String> {
        if let Some(&entry) = self.lang_vocabs.get(name) {
            return Ok(entry);
        }
        let ids = self.build_lang_vocab_ids(name);
        if ids.is_empty() || ids.len() >= VOCAB {
            return Err(format!("invalid lang_vocab subset '{name}' (len={})", ids.len()));
        }
        let bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        let d_ids = self.tgt.ctx.alloc(bytes.len())?;
        if let Err(e) = self.tgt.ctx.htod_sync(d_ids, &bytes) {
            self.tgt.ctx.free(d_ids);
            return Err(e);
        }
        let entry = (d_ids, ids.len());
        self.lang_vocabs.insert(name.to_string(), entry);
        Ok(entry)
    }


    pub fn build_lang_vocab_ids(&self, lang: &str) -> Vec<i32> {
        let is_cjk = |c: char| {
            ('\u{4e00}'..='\u{9fff}').contains(&c)
                || ('\u{3000}'..='\u{303f}').contains(&c)
                || ('\u{ff00}'..='\u{ffef}').contains(&c)
        };
        let is_shared_symbol = |c: char| {
            ('\u{00a0}'..='\u{00bf}').contains(&c)
                || matches!(c, '\u{00d7}' | '\u{00f7}')
                || ('\u{2000}'..='\u{20cf}').contains(&c)
                || ('\u{2100}'..='\u{23ff}').contains(&c)
                || ('\u{2500}'..='\u{25ff}').contains(&c)
                || ('\u{03b1}'..='\u{03c9}').contains(&c)
                || ('\u{0391}'..='\u{03a9}').contains(&c)
        };
        let added = self.tokenizer.get_added_tokens_decoder();
        let byte_dec = build_gpt2_byte_decoder();
        let mut ids = Vec::with_capacity(VOCAB / 2);
        for id in 0..VOCAB {
            if added.contains_key(&(id as u32)) {
                ids.push(id as i32);
                continue;
            }
            let Some(tok_str) = self.tokenizer.id_to_token(id as u32) else {
                continue;
            };
            let mut raw = Vec::with_capacity(tok_str.len());
            let mut all_byte = true;
            for ch in tok_str.chars() {
                if let Some(&b) = byte_dec.get(&ch) {
                    raw.push(b);
                } else {
                    all_byte = false;
                    break;
                }
            }
            if !all_byte {
                ids.push(id as i32);
                continue;
            }
            let Ok(text) = std::str::from_utf8(&raw) else {
                if lang == "all" {
                    ids.push(id as i32);
                }
                continue;
            };
            let keep = match lang {
                "zh" => {
                    text.chars().all(|c| {
                        is_cjk(c) || is_shared_symbol(c) || (c.is_ascii() && !c.is_ascii_alphabetic())
                    }) || (raw.len() == 1 && raw[0] < 128)
                }
                "en" => text.chars().all(|c| c.is_ascii() || is_shared_symbol(c)),
                "zh+en" => text.chars().all(|c| c.is_ascii() || is_cjk(c) || is_shared_symbol(c)),
                _ => true,
            };
            if keep {
                ids.push(id as i32);
            }
        }
        ids
    }

}
