use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use super::*;
use super::batch::MAX_BATCH;

pub(super) struct MtpRuntime {
    pre_fc_norm_embedding: CuDevicePtr,
    pre_fc_norm_hidden: CuDevicePtr,
    fc_embedding: Q4Matrix,
    fc_hidden: Q4Matrix,
    mixer: HcWeights,
    layer: LayerWeights,
    cache: FullCache,
    cache_buf: ExpertCacheBuffers,
    cache_state: RefCell<ExpertCacheState>,
    gscales_dev: CuDevicePtr,
    slot_id_dev: CuDevicePtr,
    meta_dev: CuDevicePtr,
    emb_row: CuDevicePtr,
    emb_norm: CuDevicePtr,
    emb_proj: CuDevicePtr,
    hid_norm: CuDevicePtr,
    backbone_a: CuDevicePtr,
    backbone_b: CuDevicePtr,
    in_hidden: CuDevicePtr,
    in_params_dev: CuDevicePtr,
    pub(super) h_params: *mut u8,
    h_params_slot: Cell<usize>,
    pub(super) draft_graph: RefCell<Option<CuGraphExec>>,
    pub(super) draft2_graph: RefCell<Option<CuGraphExec>>,
}

pub(super) fn reset_mtp_cache(mtp: &MtpRuntime) {
    *mtp.cache_state.borrow_mut() = ExpertCacheState::new(256);
}

fn upload_bf16_as_f32(loader: &mut Loader, name: &str) -> Result<CuDevicePtr, String> {
    let bytes = loader.store.slice(name)?;
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for c in bytes.chunks_exact(2) {
        let b = u16::from_le_bytes([c[0], c[1]]);
        out.extend_from_slice(&bf16_bits_to_f32(b).to_le_bytes());
    }
    let p = loader.alloc(out.len())?;
    loader.ctx.htod_sync(p, &out)?;
    Ok(p)
}

pub(super) fn load_mtp(loader: &mut Loader, cfg: &Qwen4Config, max_ctx: usize) -> Result<MtpRuntime, String> {
    let pre_fc_norm_embedding = upload_bf16_as_f32(loader, "mtp.pre_fc_norm_embedding.weight")?;
    let pre_fc_norm_hidden = upload_bf16_as_f32(loader, "mtp.pre_fc_norm_hidden.weight")?;
    let fc_embedding = loader.quantize_bf16("mtp.fc_embedding.weight")?;
    let fc_hidden = loader.quantize_bf16("mtp.fc_hidden.weight")?;
    let zero = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
    let mixer = HcWeights {
        norm: upload_bf16_as_f32(loader, "mtp.hyper_connection_mixer.hc_norm.weight")?,
        down: loader.quantize_bf16("mtp.hyper_connection_mixer.input_mix_weight_down.weight")?,
        up: loader.quantize_bf16("mtp.hyper_connection_mixer.input_mix_weight_up.weight")?,
        inject: zero,
    };
    let pfx = "mtp.layers.0";
    let attn_hc = HcWeights {
        norm: upload_bf16_as_f32(loader, &format!("{pfx}.attn_hyper_connection.hc_norm.weight"))?,
        down: loader.quantize_bf16(&format!("{pfx}.attn_hyper_connection.input_mix_weight_down.weight"))?,
        up: loader.quantize_bf16(&format!("{pfx}.attn_hyper_connection.input_mix_weight_up.weight"))?,
        inject: loader.quantize_bf16(&format!("{pfx}.attn_hyper_connection.block_inject_weight.weight"))?,
    };
    let mlp_hc = HcWeights {
        norm: upload_bf16_as_f32(loader, &format!("{pfx}.mlp_hyper_connection.hc_norm.weight"))?,
        down: loader.quantize_bf16(&format!("{pfx}.mlp_hyper_connection.input_mix_weight_down.weight"))?,
        up: loader.quantize_bf16(&format!("{pfx}.mlp_hyper_connection.input_mix_weight_up.weight"))?,
        inject: loader.quantize_bf16(&format!("{pfx}.mlp_hyper_connection.block_inject_weight.weight"))?,
    };
    let shared = SharedWeights {
        gate: loader.quantize_bf16(&format!("{pfx}.mlp.shared_expert.gate_proj.weight"))?,
        up: loader.quantize_bf16(&format!("{pfx}.mlp.shared_expert.up_proj.weight"))?,
        down: loader.quantize_bf16(&format!("{pfx}.mlp.shared_expert.down_proj.weight"))?,
        gate_scalar: loader.quantize_bf16(&format!("{pfx}.mlp.shared_expert_gate.weight"))?,
    };
    let router_w = loader.quantize_bf16(&format!("{pfx}.mlp.gate.weight"))?;
    let full = Some(FullAttnWeights {
        q: loader.quantize_bf16(&format!("{pfx}.self_attn.q_proj.weight"))?,
        k: loader.quantize_bf16(&format!("{pfx}.self_attn.k_proj.weight"))?,
        v: loader.quantize_bf16(&format!("{pfx}.self_attn.v_proj.weight"))?,
        o: loader.quantize_bf16(&format!("{pfx}.self_attn.o_proj.weight"))?,
        q_norm: loader.upload_bf16(&format!("{pfx}.self_attn.q_norm.weight"))?,
        k_norm: loader.upload_bf16(&format!("{pfx}.self_attn.k_norm.weight"))?,
        idx_qk: zero,
        idx_q_norm: 0,
        idx_k_norm: 0,
    });
    let mut experts = Vec::with_capacity(cfg.num_experts);
    let mut expert_gscales = Vec::with_capacity(cfg.num_experts);
    for e in 0..cfg.num_experts {
        let ep = format!("{pfx}.mlp.experts.{e}");
        let gate = find_proj_spec(loader.store, &format!("{ep}.gate_proj.weight"))?;
        let up = find_proj_spec(loader.store, &format!("{ep}.up_proj.weight"))?;
        let down = find_proj_spec(loader.store, &format!("{ep}.down_proj.weight"))?;
        if gate.n != 512 || gate.k != 2048 || up.n != 512 || up.k != 2048 || down.n != 2048 || down.k != 512 {
            return Err(format!("unexpected MTP expert shapes at {e}"));
        }
        let gs = |p: &ProjSpec| -> f32 {
            loader
                .store
                .slice_at(p.ws2_file as usize, p.ws2_off, 4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .unwrap_or(0.0)
        };
        expert_gscales.push([gs(&gate), gs(&up), gs(&down)]);
        experts.push(ExpertSpec { gate, up, down });
    }
    let layer = LayerWeights {
        kind: LayerKind::FullAttention,
        attn_hc,
        mlp_hc,
        shared,
        router_w,
        linear: None,
        full,
        ple: None,
        experts,
        expert_gscales,
    };
    let kv_bytes = cfg.num_key_value_heads * max_ctx * cfg.head_dim * 2;
    let kbuf = loader.alloc(kv_bytes)?;
    let vbuf = loader.alloc(kv_bytes)?;
    let cache = FullCache { k: kbuf, v: vbuf, comp_k: 0, pending_k: 0 };
    let n_slots = 256usize;
    let cache_buf = ExpertCacheBuffers {
        gate_w: loader.alloc(n_slots * 524288)?,
        gate_s: loader.alloc(n_slots * 65536)?,
        up_w: loader.alloc(n_slots * 524288)?,
        up_s: loader.alloc(n_slots * 65536)?,
        down_w: loader.alloc(n_slots * 524288)?,
        down_s: loader.alloc(n_slots * 65536)?,
    };
    let cache_state = RefCell::new(ExpertCacheState::new(n_slots));
    let mut gs_host = vec![0f32; 256 * 3];
    for e in 0..256 {
        let g = layer.expert_gscales[e];
        gs_host[e * 3] = g[0];
        gs_host[e * 3 + 1] = g[1];
        gs_host[e * 3 + 2] = g[2];
    }
    let gs_bytes = unsafe { std::slice::from_raw_parts(gs_host.as_ptr() as *const u8, gs_host.len() * 4) };
    let gscales_dev = loader.alloc(gs_bytes.len())?;
    loader.ctx.htod_sync(gscales_dev, gs_bytes)?;
    let mut id_host = Vec::with_capacity(256);
    for e in 0..256 { id_host.push(e as i32); }
    let id_bytes = unsafe { std::slice::from_raw_parts(id_host.as_ptr() as *const u8, id_host.len() * 4) };
    let slot_id_dev = loader.alloc(id_bytes.len())?;
    loader.ctx.htod_sync(slot_id_dev, id_bytes)?;
    let meta_dev = loader.alloc(160)?;
    let hidden = cfg.hidden_size;
    let hc_hidden = cfg.hc_hidden();
    let emb_row = loader.alloc(hidden * 2)?;
    let emb_norm = loader.alloc(hidden * 2)?;
    let emb_proj = loader.alloc(hidden * 2)?;
    let hid_norm = loader.alloc(hc_hidden * 2)?;
    let backbone_a = loader.alloc(hc_hidden * 2)?;
    let backbone_b = loader.alloc(hc_hidden * 2)?;
    let in_hidden = loader.alloc(hc_hidden * 2)?;
    let in_params_dev = loader.alloc(16)?;
    let h_params = loader.ctx.alloc_pinned(128)?;
    let mut init = [0u8; 16];
    init[0..4].copy_from_slice(&1i32.to_le_bytes());
    loader.ctx.htod_sync(in_params_dev, &init)?;
    Ok(MtpRuntime {
        pre_fc_norm_embedding,
        pre_fc_norm_hidden,
        fc_embedding,
        fc_hidden,
        mixer,
        layer,
        cache,
        cache_buf,
        cache_state,
        gscales_dev,
        slot_id_dev,
        meta_dev,
        emb_row,
        emb_norm,
        emb_proj,
        hid_norm,
        backbone_a,
        backbone_b,
        in_hidden,
        in_params_dev,
        h_params,
        h_params_slot: Cell::new(0),
        draft_graph: RefCell::new(None),
        draft2_graph: RefCell::new(None),
    })
}

impl Qwen4Engine {
    pub fn has_mtp(&self) -> bool {
        self.mtp.is_some()
    }

    fn mtp_draft_body(&self, mtp: &MtpRuntime) -> Result<(), String> {
        self.mtp_draft_layer(mtp, mtp.in_params_dev, mtp.in_params_dev + 4, 0, 512, 1024, None)
    }

    fn mtp_draft2_body(&self, mtp: &MtpRuntime) -> Result<(), String> {
        let token1 = self.sample_dev + 3584;
        self.mtp_draft_layer(mtp, mtp.in_params_dev, mtp.in_params_dev + 4, 2048, 2560, 3072, Some(token1))?;
        self.mtp_draft_layer(mtp, token1, mtp.in_params_dev + 8, 0, 512, 1024, None)
    }

    fn mtp_draft_layer(
        &self,
        mtp: &MtpRuntime,
        id_ptr: CuDevicePtr,
        pos_ptr: CuDevicePtr,
        flags_off: u64,
        vals_off: u64,
        idxs_off: u64,
        reduce_to: Option<CuDevicePtr>,
    ) -> Result<(), String> {
        let h = self.cfg.hidden_size;
        let hc = self.cfg.hc_count;
        let hc_hidden = self.cfg.hc_hidden();
        let emb_w = self.embed.qw;
        let emb_s = self.embed.sc;
        let mut emb_gs = self.embed.gscale;
        let mut h_i = h as i32;
        let mut rep_i = 1i32;
        let mut emb_args = [
            (&emb_w as *const u64) as *mut c_void,
            (&emb_s as *const u64) as *mut c_void,
            (&mut emb_gs as *mut f32) as *mut c_void,
            (&mtp.emb_row as *const u64) as *mut c_void,
            (&id_ptr as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut rep_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.emb_lookup_nvfp4_dev, (((h as u32) + 255) / 256, 1, 1), (256, 1, 1), 0, &mut emb_args)?;
        self.norm_group(mtp.emb_row, mtp.pre_fc_norm_embedding, mtp.emb_norm, 1, h)?;
        self.gemv(mtp.emb_norm, &mtp.fc_embedding, mtp.emb_proj)?;
        self.norm_group(mtp.in_hidden, mtp.pre_fc_norm_hidden, mtp.hid_norm, hc, h)?;
        for s in 0..hc {
            let off = (s * h * 2) as u64;
            self.gemv(mtp.hid_norm + off, &mtp.fc_hidden, mtp.backbone_a + off)?;
        }
        for s in 0..hc {
            let off = (s * h * 2) as u64;
            let mut n_i = h as i32;
            let xp = mtp.backbone_a + off;
            let yp = mtp.emb_proj;
            let op = xp;
            let mut add_args = [
                (&xp as *const u64) as *mut c_void,
                (&yp as *const u64) as *mut c_void,
                (&op as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
            ];
            self.launch(self.k.add_bf16, (((h as u32) + 255) / 256, 1, 1), (256, 1, 1), 0, &mut add_args)?;
        }
        let f = mtp.layer.full.as_ref().ok_or("missing mtp full attn")?;
        self.hc_mix_forward(&mtp.layer.attn_hc, mtp.backbone_a, self.sc.mixed, true)?;
        let zero_mat = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.gemv_multi4(
            self.sc.mixed,
            [
                (&f.q, self.sc.q_raw),
                (&f.k, self.sc.k_raw),
                (&f.v, self.sc.v_raw),
                (&zero_mat, self.sc.idx_qk),
            ],
            2048,
        )?;
        let n_heads = self.cfg.num_attention_heads;
        let n_kv = self.cfg.num_key_value_heads;
        let head_dim = self.cfg.head_dim;
        let rope_dim = self.cfg.rope_dim();
        let half = rope_dim / 2;
        let cos_ptr = self.d_cos_sin;
        let mut nh_i = n_heads as i32;
        let mut nkv_i = n_kv as i32;
        let mut hd_i = head_dim as i32;
        let mut half_i = half as i32;
        let mut eps = self.cfg.rms_norm_eps;
        let mut max_ctx_i = self.max_ctx as i32;
        let mut qk_args = [
            (&self.sc.q_raw as *const u64) as *mut c_void,
            (&self.sc.k_raw as *const u64) as *mut c_void,
            (&self.sc.v_raw as *const u64) as *mut c_void,
            (&f.q_norm as *const u64) as *mut c_void,
            (&f.k_norm as *const u64) as *mut c_void,
            (&cos_ptr as *const u64) as *mut c_void,
            (&self.sc.q_rope as *const u64) as *mut c_void,
            (&self.sc.gate as *const u64) as *mut c_void,
            (&self.sc.k_rope as *const u64) as *mut c_void,
            (&mtp.cache.k as *const u64) as *mut c_void,
            (&mtp.cache.v as *const u64) as *mut c_void,
            (&pos_ptr as *const u64) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut nkv_i as *mut i32) as *mut c_void,
            (&mut hd_i as *mut i32) as *mut c_void,
            (&mut max_ctx_i as *mut i32) as *mut c_void,
            (&mut half_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ];
        self.launch(
            self.k.attn_qk_prep_dyn,
            ((n_heads + 2 * n_kv) as u32, 1, 1),
            (head_dim as u32, 1, 1),
            0,
            &mut qk_args,
        )?;
        let mut scale_v = 1.0f32 / (head_dim as f32).sqrt();
        let mut attn_args = [
            (&self.sc.q_rope as *const u64) as *mut c_void,
            (&self.sc.gate as *const u64) as *mut c_void,
            (&mtp.cache.k as *const u64) as *mut c_void,
            (&mtp.cache.v as *const u64) as *mut c_void,
            (&self.sc.attn16 as *const u64) as *mut c_void,
            (&pos_ptr as *const u64) as *mut c_void,
            (&mut max_ctx_i as *mut i32) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut nkv_i as *mut i32) as *mut c_void,
            (&mut hd_i as *mut i32) as *mut c_void,
            (&mut scale_v as *mut f32) as *mut c_void,
        ];
        self.launch(
            self.k.attn_decode_dyn,
            (n_heads as u32, 1, 1),
            (head_dim as u32, 1, 1),
            (self.max_ctx * 4) as u32,
            &mut attn_args,
        )?;
        self.gemv_inject(
            self.sc.attn16,
            &f.o,
            mtp.backbone_a,
            self.sc.inj_w,
            mtp.backbone_b,
            hc,
            h,
        )?;
        self.hc_mix_forward(&mtp.layer.mlp_hc, mtp.backbone_b, self.sc.mixed, true)?;
        self.mtp_moe_forward(mtp, mtp.backbone_b, mtp.backbone_a)?;
        self.hc_mix_forward(&mtp.mixer, mtp.backbone_a, self.sc.final_h, false)?;
        self.gemv(self.sc.final_h, &self.lm_head, self.sc.logits)?;
        let flags_dev = self.sample_dev + flags_off;
        let vals_dev = self.sample_dev + vals_off;
        let idx_dev = self.sample_dev + idxs_off;
        let mut vocab_i = self.cfg.vocab_size as i32;
        let mut nb_i = 128i32;
        let mut am_args = [
            (&self.sc.logits as *const u64) as *mut c_void,
            (&vals_dev as *const u64) as *mut c_void,
            (&idx_dev as *const u64) as *mut c_void,
            (&flags_dev as *const u64) as *mut c_void,
            (&mut vocab_i as *mut i32) as *mut c_void,
            (&mut nb_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.argmax_mapped, (128, 1, 1), (256, 1, 1), 0, &mut am_args)?;
        if let Some(out_id) = reduce_to {
            let vals_ptr = self.sample_dev + vals_off;
            let idx_ptr = self.sample_dev + idxs_off;
            let mut nb_i = 128i32;
            let mut rd_args = [
                (&vals_ptr as *const u64) as *mut c_void,
                (&idx_ptr as *const u64) as *mut c_void,
                (&out_id as *const u64) as *mut c_void,
                (&mut nb_i as *mut i32) as *mut c_void,
            ];
            self.launch(self.k.argmax_reduce_idx, (1, 1, 1), (1, 1, 1), 0, &mut rd_args)?;
        }
        let src = mtp.backbone_a;
        let dst = mtp.in_hidden;
        let mut ncopy = hc_hidden as i32;
        let mut cp_args = [
            (&src as *const u64) as *mut c_void,
            (&dst as *const u64) as *mut c_void,
            (&mut ncopy as *mut i32) as *mut c_void,
        ];
        self.launch(
            self.k.copy_u16,
            (((hc_hidden as u32) + 255) / 256, 1, 1),
            (256, 1, 1),
            0,
            &mut cp_args,
        )?;
        Ok(())
    }

    pub(super) fn capture_mtp_graph(&self) -> Result<(), String> {
        let Some(mtp) = self.mtp.as_ref() else { return Ok(()); };
        if mtp.draft_graph.borrow().is_some() {
            return Ok(());
        }
        let g = self.ctx.capture_graph(|| self.mtp_draft_body(mtp))?;
        let g2 = self.ctx.capture_graph(|| self.mtp_draft2_body(mtp))?;
        *mtp.draft_graph.borrow_mut() = Some(g);
        *mtp.draft2_graph.borrow_mut() = Some(g2);
        Ok(())
    }

    pub(super) fn mtp_draft2_step(&self, token: i32, first_hidden: CuDevicePtr, pos: usize) -> Result<(i32, i32), String> {
        let mtp = self.mtp.as_ref().ok_or("missing MTP runtime")?;
        let g = mtp.draft2_graph.borrow().ok_or("missing MTP pair graph")?;
        let hc_hidden = self.cfg.hc_hidden();
        self.ctx.dtod_async(mtp.in_hidden, first_hidden, hc_hidden * 2)?;
        let slot = mtp.h_params_slot.get();
        mtp.h_params_slot.set((slot + 1) & 7);
        let hp = unsafe { mtp.h_params.add(slot * 16) };
        unsafe {
            std::ptr::write_unaligned(hp as *mut i32, token);
            std::ptr::write_unaligned((hp as *mut i32).add(1), pos as i32);
            std::ptr::write_unaligned((hp as *mut i32).add(2), (pos + 1) as i32);
        }
        unsafe { self.ctx.htod_async_raw(mtp.in_params_dev, hp as *const u8, 16)?; }
        let flags = self.sample_host as *mut i32;
        unsafe {
            for i in 0..128 { std::ptr::write_volatile(flags.add(i), 0); }
        }
        self.ctx.launch_graph(g)?;
        let start = std::time::Instant::now();
        let mut spins = 0u32;
        loop {
            let mut ok = true;
            for i in 0..128 {
                if unsafe { std::ptr::read_volatile(flags.add(i)) } == 0 {
                    ok = false;
                    break;
                }
            }
            if ok { break; }
            spins = spins.wrapping_add(1);
            if (spins & 0xFFFF) == 0 && start.elapsed().as_millis() > 10000 {
                return Err("mtp pair draft graph timeout".to_string());
            }
            std::hint::spin_loop();
        }
        let tok1 = unsafe { std::ptr::read_volatile(self.sample_host.add(3584) as *const i32) };
        let vals = unsafe { self.sample_host.add(512) as *const f32 };
        let idxs = unsafe { self.sample_host.add(1024) as *const i32 };
        let mut best_v = f32::NEG_INFINITY;
        let mut best = 0usize;
        for i in 0..128 {
            let v = unsafe { std::ptr::read_volatile(vals.add(i)) };
            let idx = unsafe { std::ptr::read_volatile(idxs.add(i)) };
            if v > best_v || (v == best_v && (idx as usize) < best) {
                best_v = v;
                best = idx as usize;
            }
        }
        Ok((tok1, best as i32))
    }

    pub(super) fn mtp_draft_graph_step(&self, token: i32, first_hidden: Option<CuDevicePtr>, pos: usize) -> Result<i32, String> {
        let mtp = self.mtp.as_ref().ok_or("missing MTP runtime")?;
        let g = mtp.draft_graph.borrow().ok_or("missing MTP draft graph")?;
        let hc_hidden = self.cfg.hc_hidden();
        if let Some(hid) = first_hidden {
            self.ctx.dtod_async(mtp.in_hidden, hid, hc_hidden * 2)?;
        }
        let slot = mtp.h_params_slot.get();
        mtp.h_params_slot.set((slot + 1) & 7);
        let hp = unsafe { mtp.h_params.add(slot * 16) };
        unsafe {
            std::ptr::write_unaligned(hp as *mut i32, token);
            std::ptr::write_unaligned((hp as *mut i32).add(1), pos as i32);
        }
        unsafe { self.ctx.htod_async_raw(mtp.in_params_dev, hp as *const u8, 16)?; }
        let flags = self.sample_host as *mut i32;
        unsafe {
            for i in 0..128 { std::ptr::write_volatile(flags.add(i), 0); }
        }
        self.ctx.launch_graph(g)?;
        let start = std::time::Instant::now();
        let mut spins = 0u32;
        loop {
            let mut ok = true;
            for i in 0..128 {
                if unsafe { std::ptr::read_volatile(flags.add(i)) } == 0 {
                    ok = false;
                    break;
                }
            }
            if ok { break; }
            spins = spins.wrapping_add(1);
            if (spins & 0xFFFF) == 0 && start.elapsed().as_millis() > 10000 {
                return Err("mtp draft graph timeout".to_string());
            }
            std::hint::spin_loop();
        }
        let vals = unsafe { self.sample_host.add(512) as *const f32 };
        let idxs = unsafe { self.sample_host.add(1024) as *const i32 };
        let mut best_v = f32::NEG_INFINITY;
        let mut best = 0usize;
        for i in 0..128 {
            let v = unsafe { std::ptr::read_volatile(vals.add(i)) };
            let idx = unsafe { std::ptr::read_volatile(idxs.add(i)) };
            if v > best_v || (v == best_v && (idx as usize) < best) {
                best_v = v;
                best = idx as usize;
            }
        }
        Ok(best as i32)
    }

    fn mtp_input_prep(&self, mtp: &MtpRuntime, token: i32, hidden: CuDevicePtr) -> Result<(), String> {
        let h = self.cfg.hidden_size;
        let hc = self.cfg.hc_count;
        let emb_w = self.embed.qw;
        let emb_s = self.embed.sc;
        let mut emb_gs = self.embed.gscale;
        let mut id_i = token;
        let mut h_i = h as i32;
        let mut rep_i = 1i32;
        let mut emb_args = [
            (&emb_w as *const u64) as *mut c_void,
            (&emb_s as *const u64) as *mut c_void,
            (&mut emb_gs as *mut f32) as *mut c_void,
            (&mtp.emb_row as *const u64) as *mut c_void,
            (&mut id_i as *mut i32) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut rep_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.emb_lookup_nvfp4, (((h as u32) + 255) / 256, 1, 1), (256, 1, 1), 0, &mut emb_args)?;
        self.norm_group(mtp.emb_row, mtp.pre_fc_norm_embedding, mtp.emb_norm, 1, h)?;
        self.gemv(mtp.emb_norm, &mtp.fc_embedding, mtp.emb_proj)?;
        self.norm_group(hidden, mtp.pre_fc_norm_hidden, mtp.hid_norm, hc, h)?;
        for s in 0..hc {
            let off = (s * h * 2) as u64;
            self.gemv(mtp.hid_norm + off, &mtp.fc_hidden, mtp.backbone_a + off)?;
        }
        for s in 0..hc {
            let off = (s * h * 2) as u64;
            let mut n_i = h as i32;
            let xp = mtp.backbone_a + off;
            let yp = mtp.emb_proj;
            let op = xp;
            let mut add_args = [
                (&xp as *const u64) as *mut c_void,
                (&yp as *const u64) as *mut c_void,
                (&op as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
            ];
            self.launch(self.k.add_bf16, (((h as u32) + 255) / 256, 1, 1), (256, 1, 1), 0, &mut add_args)?;
        }
        Ok(())
    }

    fn mtp_qkv_prep(&self, mtp: &MtpRuntime, pos: usize) -> Result<(), String> {
        let f = mtp.layer.full.as_ref().ok_or("missing mtp full attn")?;
        let x = self.sc.mixed;
        let zero_mat = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.gemv_multi4(
            x,
            [
                (&f.q, self.sc.q_raw),
                (&f.k, self.sc.k_raw),
                (&f.v, self.sc.v_raw),
                (&zero_mat, self.sc.idx_qk),
            ],
            2048,
        )?;
        let n_heads = self.cfg.num_attention_heads;
        let n_kv = self.cfg.num_key_value_heads;
        let head_dim = self.cfg.head_dim;
        let rope_dim = self.cfg.rope_dim();
        let half = rope_dim / 2;
        let cos_ptr = self.d_cos_sin + (pos * rope_dim * 4) as u64;
        let sin_ptr = cos_ptr + (half * 4) as u64;
        let mut nh_i = n_heads as i32;
        let mut nkv_i = n_kv as i32;
        let mut hd_i = head_dim as i32;
        let mut half_i = half as i32;
        let mut eps = self.cfg.rms_norm_eps;
        let mut pos_i = pos as i32;
        let mut max_ctx_i = self.max_ctx as i32;
        let mut qk_args = [
            (&self.sc.q_raw as *const u64) as *mut c_void,
            (&self.sc.k_raw as *const u64) as *mut c_void,
            (&self.sc.v_raw as *const u64) as *mut c_void,
            (&f.q_norm as *const u64) as *mut c_void,
            (&f.k_norm as *const u64) as *mut c_void,
            (&cos_ptr as *const u64) as *mut c_void,
            (&sin_ptr as *const u64) as *mut c_void,
            (&self.sc.q_rope as *const u64) as *mut c_void,
            (&self.sc.gate as *const u64) as *mut c_void,
            (&self.sc.k_rope as *const u64) as *mut c_void,
            (&mtp.cache.k as *const u64) as *mut c_void,
            (&mtp.cache.v as *const u64) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut nkv_i as *mut i32) as *mut c_void,
            (&mut hd_i as *mut i32) as *mut c_void,
            (&mut pos_i as *mut i32) as *mut c_void,
            (&mut max_ctx_i as *mut i32) as *mut c_void,
            (&mut half_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
        ];
        self.launch(
            self.k.attn_qk_prep,
            ((n_heads + 2 * n_kv) as u32, 1, 1),
            (head_dim as u32, 1, 1),
            0,
            &mut qk_args,
        )
    }

    fn mtp_write_kv_step(&self, mtp: &MtpRuntime, token: i32, hidden: CuDevicePtr, pos: usize) -> Result<(), String> {
        self.mtp_input_prep(mtp, token, hidden)?;
        self.hc_mix_forward(&mtp.layer.attn_hc, mtp.backbone_a, self.sc.mixed, true)?;
        self.mtp_qkv_prep(mtp, pos)
    }

    fn mtp_full_step(&self, mtp: &MtpRuntime, token: i32, hidden: CuDevicePtr, pos: usize) -> Result<CuDevicePtr, String> {
        self.mtp_input_prep(mtp, token, hidden)?;
        let mut cur = mtp.backbone_a;
        let mut other = mtp.backbone_b;
        self.hc_mix_forward(&mtp.layer.attn_hc, cur, self.sc.mixed, true)?;
        self.mtp_qkv_prep(mtp, pos)?;
        let f = mtp.layer.full.as_ref().ok_or("missing mtp full attn")?;
        let n_heads = self.cfg.num_attention_heads;
        let n_kv = self.cfg.num_key_value_heads;
        let head_dim = self.cfg.head_dim;
        let len = pos + 1;
        let scale = 1.0f32 / (head_dim as f32).sqrt();
        let mut len_i = len as i32;
        let mut max_ctx_i = self.max_ctx as i32;
        let mut nh_i = n_heads as i32;
        let mut nkv_i = n_kv as i32;
        let mut hd_i = head_dim as i32;
        let mut scale_v = scale;
        let mut attn_args = [
            (&self.sc.q_rope as *const u64) as *mut c_void,
            (&self.sc.gate as *const u64) as *mut c_void,
            (&mtp.cache.k as *const u64) as *mut c_void,
            (&mtp.cache.v as *const u64) as *mut c_void,
            (&self.sc.attn16 as *const u64) as *mut c_void,
            (&mut len_i as *mut i32) as *mut c_void,
            (&mut max_ctx_i as *mut i32) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut nkv_i as *mut i32) as *mut c_void,
            (&mut hd_i as *mut i32) as *mut c_void,
            (&mut scale_v as *mut f32) as *mut c_void,
        ];
        self.launch(
            self.k.attn_decode,
            (n_heads as u32, 1, 1),
            (head_dim as u32, 1, 1),
            (len * 4) as u32,
            &mut attn_args,
        )?;
        self.gemv_inject(
            self.sc.attn16,
            &f.o,
            cur,
            self.sc.inj_w,
            other,
            self.cfg.hc_count,
            self.cfg.hidden_size,
        )?;
        std::mem::swap(&mut cur, &mut other);
        self.hc_mix_forward(&mtp.layer.mlp_hc, cur, self.sc.mixed, true)?;
        self.mtp_moe_forward(mtp, cur, other)?;
        std::mem::swap(&mut cur, &mut other);
        self.hc_mix_forward(&mtp.mixer, cur, self.sc.final_h, false)?;
        Ok(cur)
    }

    fn mtp_moe_forward(&self, mtp: &MtpRuntime, hyper_in: CuDevicePtr, hidden_out: CuDevicePtr) -> Result<(), String> {
        let layer = &mtp.layer;
        let x = self.sc.mixed;
        let hidden = self.cfg.hidden_size;
        let topk = self.cfg.num_experts_per_tok;
        let inter = self.cfg.shared_expert_intermediate_size;
        let zero_mat = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.gemv_multi4(
            x,
            [
                (&layer.router_w, self.sc.router_logits),
                (&layer.shared.gate_scalar, self.sc.shared_gate_logit),
                (&zero_mat, self.sc.shared_gate_logit),
                (&zero_mat, self.sc.shared_gate_logit),
            ],
            2048,
        )?;
        let mut n_exp_i = self.cfg.num_experts as i32;
        let mut topk_i = topk as i32;
        let mut norm_i = if self.cfg.norm_topk_prob { 1i32 } else { 0i32 };
        let mut rt_args = [
            (&self.sc.router_logits as *const u64) as *mut c_void,
            (&mtp.gscales_dev as *const u64) as *mut c_void,
            (&mtp.slot_id_dev as *const u64) as *mut c_void,
            (&mtp.meta_dev as *const u64) as *mut c_void,
            (&self.route_dev as *const u64) as *mut c_void,
            (&mut n_exp_i as *mut i32) as *mut c_void,
            (&mut topk_i as *mut i32) as *mut c_void,
            (&mut norm_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.router_topk, (1, 1, 1), (256, 1, 1), 0, &mut rt_args)?;
        let wg = layer.shared.gate.qw;
        let sg = layer.shared.gate.sc;
        let mut gg = layer.shared.gate.gscale;
        let wu_s = layer.shared.up.qw;
        let su_s = layer.shared.up.sc;
        let mut gu_s = layer.shared.up.gscale;
        let mut n_inter = inter as i32;
        let mut k_h = hidden as i32;
        let mut gu_args = [
            (&wg as *const u64) as *mut c_void,
            (&sg as *const u64) as *mut c_void,
            (&mut gg as *mut f32) as *mut c_void,
            (&wu_s as *const u64) as *mut c_void,
            (&su_s as *const u64) as *mut c_void,
            (&mut gu_s as *mut f32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&self.sc.shared_act as *const u64) as *mut c_void,
            (&mut n_inter as *mut i32) as *mut c_void,
            (&mut k_h as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_shared, (((inter as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut gu_args)?;
        self.gemv(self.sc.shared_act, &layer.shared.down, self.sc.shared_down)?;
        let meta = mtp.meta_dev;
        let slot_ptr = meta;
        let gate_scale = meta + 32;
        let up_scale = meta + 64;
        let down_scale = meta + 96;
        let topk_ptr = meta + 128;
        let mut w_stride = 524288i32;
        let mut s_stride = 65536i32;
        let mut n512 = 512i32;
        let mut k2048 = 2048i32;
        let mut ys512 = 512i32;
        let mut xs0 = 0i32;
        let mut n_slots = topk as i32;
        let mut gu = [
            (&mtp.cache_buf.gate_w as *const u64) as *mut c_void,
            (&mtp.cache_buf.gate_s as *const u64) as *mut c_void,
            (&gate_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&mtp.cache_buf.up_w as *const u64) as *mut c_void,
            (&mtp.cache_buf.up_s as *const u64) as *mut c_void,
            (&up_scale as *const u64) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&mut n512 as *mut i32) as *mut c_void,
            (&mut k2048 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut ys512 as *mut i32) as *mut c_void,
            (&mut xs0 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_slots, (64, topk as u32, 1), (256, 1, 1), 0, &mut gu)?;
        let mut nh_i = hidden as i32;
        let mut hc_i = self.cfg.hc_count as i32;
        let mut k512 = 512i32;
        let mut xs512 = 512i32;
        let mut da_args = [
            (&mtp.cache_buf.down_w as *const u64) as *mut c_void,
            (&mtp.cache_buf.down_s as *const u64) as *mut c_void,
            (&down_scale as *const u64) as *mut c_void,
            (&slot_ptr as *const u64) as *mut c_void,
            (&topk_ptr as *const u64) as *mut c_void,
            (&self.sc.exp_act as *const u64) as *mut c_void,
            (&self.sc.shared_down as *const u64) as *mut c_void,
            (&self.sc.shared_gate_logit as *const u64) as *mut c_void,
            (&hidden_out as *const u64) as *mut c_void,
            (&hyper_in as *const u64) as *mut c_void,
            (&self.sc.inj_w as *const u64) as *mut c_void,
            (&mut hc_i as *mut i32) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut k512 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void,
            (&mut xs512 as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.moe_down_accum, (((hidden as u32) + 7) / 8, 1, 1), (256, 1, 1), 0, &mut da_args)
    }

    pub fn mtp_prepare_prompt(&self, prompt_ids: &[i32]) -> Result<(), String> {
        let mtp = self.mtp.as_ref().ok_or("missing MTP runtime")?;
        let hc_hidden = self.cfg.hc_hidden();
        for s in 0..prompt_ids.len().saturating_sub(1) {
            let hidden = self.aux_hist + (s * hc_hidden * 2) as u64;
            self.mtp_write_kv_step(mtp, prompt_ids[s + 1], hidden, s)?;
        }
        Ok(())
    }

    pub fn sample_argmax_mapped(&self, logits: CuDevicePtr) -> Result<i32, String> {
        const NB: usize = 128;
        let flags = self.sample_host as *mut i32;
        unsafe {
            for i in 0..NB { std::ptr::write_volatile(flags.add(i), 0); }
        }
        let flags_dev = self.sample_dev;
        let vals_dev = self.sample_dev + 512;
        let idx_dev = self.sample_dev + 1024;
        let mut vocab_i = self.cfg.vocab_size as i32;
        let mut nb_i = NB as i32;
        let mut args = [
            (&logits as *const u64) as *mut c_void,
            (&vals_dev as *const u64) as *mut c_void,
            (&idx_dev as *const u64) as *mut c_void,
            (&flags_dev as *const u64) as *mut c_void,
            (&mut vocab_i as *mut i32) as *mut c_void,
            (&mut nb_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.argmax_mapped, (NB as u32, 1, 1), (256, 1, 1), 0, &mut args)?;
        let start = std::time::Instant::now();
        let mut spins = 0u32;
        loop {
            let mut ok = true;
            for i in 0..NB {
                if unsafe { std::ptr::read_volatile(flags.add(i)) } == 0 {
                    ok = false;
                    break;
                }
            }
            if ok {
                break;
            }
            spins = spins.wrapping_add(1);
            if (spins & 0xFFFF) == 0 && start.elapsed().as_millis() > 10000 {
                return Err("argmax mapped timeout".to_string());
            }
            std::hint::spin_loop();
        }
        let vals = unsafe { self.sample_host.add(512) as *const f32 };
        let idxs = unsafe { self.sample_host.add(1024) as *const i32 };
        let mut best_v = f32::NEG_INFINITY;
        let mut best = 0usize;
        for i in 0..NB {
            let v = unsafe { std::ptr::read_volatile(vals.add(i)) };
            let idx = unsafe { std::ptr::read_volatile(idxs.add(i)) };
            if v > best_v || (v == best_v && (idx as usize) < best) {
                best_v = v;
                best = idx as usize;
            }
        }
        Ok(best as i32)
    }

    pub fn mtp_draft_forward(&self, token: i32, hidden: CuDevicePtr, pos: usize) -> Result<(CuDevicePtr, i32), String> {
        let mtp = self.mtp.as_ref().ok_or("missing MTP runtime")?;
        let aux = self.mtp_full_step(mtp, token, hidden, pos)?;
        self.gemv(self.sc.final_h, &self.lm_head, self.sc.logits)?;
        let tok = self.sample_argmax_mapped(self.sc.logits)?;
        Ok((aux, tok))
    }

    pub fn aux_hidden_at(&self, pos: usize) -> CuDevicePtr {
        self.aux_hist + (pos * self.cfg.hc_hidden() * 2) as u64
    }

    pub fn speculative_step(&self, cur: i32, max_draft: usize) -> Result<(Vec<i32>, i32), String> {
        let mtp = self.mtp.as_ref().ok_or("missing MTP runtime")?;
        let pos = self.pos.get();
        let room = self.max_ctx.saturating_sub(pos);
        if room < 2 || max_draft == 0 {
            self.forward_step_opts(cur, true)?;
            let next = self.sample_next(0.0, 0, 1.0)?;
            return Ok((Vec::new(), next));
        }
        let k = max_draft.min(MAX_BATCH - 1).min(room - 1);
        let hc_hidden = self.cfg.hc_hidden();
        let hprev0 = self.aux_hist + ((pos - 1) * hc_hidden * 2) as u64;
        let mut hprev = hprev0;
        let mut token = cur;
        let mut drafts = Vec::with_capacity(k);
        if mtp.draft_graph.borrow().is_some() {
            let mut done = 0usize;
            if k >= 2 && mtp.draft2_graph.borrow().is_some() {
                let (t1, t2) = self.mtp_draft2_step(token, hprev0, pos - 1)?;
                drafts.push(t1);
                drafts.push(t2);
                token = t2;
                done = 2;
            }
            for i in done..k {
                let first = if i == 0 { Some(hprev0) } else { None };
                let tok = self.mtp_draft_graph_step(token, first, pos - 1 + i)?;
                drafts.push(tok);
                token = tok;
            }
            let _ = hprev;
        } else {
            for i in 0..k {
                let (aux, tok) = self.mtp_draft_forward(token, hprev, pos - 1 + i)?;
                drafts.push(tok);
                hprev = aux;
                token = tok;
            }
        }
        let mut input_ids = Vec::with_capacity(k + 1);
        input_ids.push(cur);
        input_ids.extend_from_slice(&drafts);
        let target = self.target_verify_batch(&input_ids, pos)?;
        let mut a = 0usize;
        while a < k && target[a] == drafts[a] {
            a += 1;
        }
        let next_tok = target[a];
        let emitted = drafts[..a].to_vec();
        let mut committed = Vec::with_capacity(a + 1);
        committed.push(cur);
        committed.extend_from_slice(&drafts[..a]);
        self.target_commit(pos, a + 1, &committed)?;
        for j in 0..a {
            let hidden = self.aux_hidden_at(pos + j);
            self.mtp_write_kv_step(mtp, drafts[j], hidden, pos + j)?;
        }
        Ok((emitted, next_tok))
    }





    pub(super) fn preload_mtp_experts(&self) -> Result<(), String> {
        let Some(mtp) = self.mtp.as_ref() else { return Ok(()); };
        let mut start = 0usize;
        while start < 256 {
            let end = (start + 48).min(256);
            let mut misses = Vec::with_capacity(end - start);
            for e in start..end {
                misses.push((e, mtp.layer.experts[e]));
            }
            self.load_expert_batch_into(&mtp.cache_buf, &misses)?;
            self.ctx.sync()?;
            start = end;
        }
        Ok(())
    }

}
