use std::ffi::c_void;

use super::*;

pub(super) const MAX_BATCH: usize = 6;
const SNAP_ROWS: usize = 3;
const MAXE: usize = MAX_BATCH * 8;
const NBLK: usize = 128;

struct EntryLayout {
    slot: usize,
    token: usize,
    gate: usize,
    up: usize,
    down: usize,
    topk: usize,
}
const ENT: EntryLayout = EntryLayout {
    slot: 0,
    token: MAXE * 4,
    gate: MAXE * 8,
    up: MAXE * 12,
    down: MAXE * 16,
    topk: MAXE * 20,
};
const ENT_BYTES: usize = MAXE * 24;

struct BatchGraphs {
    pre: Vec<Option<CuGraphExec>>,
    moe: Vec<Option<CuGraphExec>>,
    fin: Option<CuGraphExec>,
}

pub(super) struct BatchRuntime {
    pub(super) hidden_a: CuDevicePtr,
    pub(super) hidden_b: CuDevicePtr,
    hyper_norm: CuDevicePtr,
    hc_down: CuDevicePtr,
    inj_w: CuDevicePtr,
    mixed: CuDevicePtr,
    q_raw: CuDevicePtr,
    k_raw: CuDevicePtr,
    v_raw: CuDevicePtr,
    q_rope: CuDevicePtr,
    gate: CuDevicePtr,
    k_rope: CuDevicePtr,
    attn16: CuDevicePtr,
    lin_qkv_raw: CuDevicePtr,
    lin_z: CuDevicePtr,
    lin_b: CuDevicePtr,
    lin_a: CuDevicePtr,
    lin_qkv: CuDevicePtr,
    lin_norm: CuDevicePtr,
    router_logits: CuDevicePtr,
    shared_gate_logit: CuDevicePtr,
    shared_act: CuDevicePtr,
    shared_down: CuDevicePtr,
    entries_dev: CuDevicePtr,
    exp_act: CuDevicePtr,
    sample_hidden: CuDevicePtr,
    logits: CuDevicePtr,
    argmax_buf: CuDevicePtr,
    h_batch: *mut u8,
    h_argmax: *mut u8,
    h_pos: *mut u8,
    pos_dev: CuDevicePtr,
    replay_qkv: CuDevicePtr,
    replay_b: CuDevicePtr,
    replay_a: CuDevicePtr,
    conv_backup: CuDevicePtr,
    delta_backup: CuDevicePtr,
    conv_snap: CuDevicePtr,
    delta_snap: CuDevicePtr,
    ple_backup: CuDevicePtr,
    saved_prev: RefCell<[i32; 2]>,
    graphs: RefCell<Vec<Option<BatchGraphs>>>,
}

impl BatchRuntime {
    pub(super) fn release(&self, ctx: &CudaContext) {
        for slot in self.graphs.borrow_mut().iter_mut() {
            if let Some(g) = slot.take() {
                for e in g.pre.into_iter().flatten() { ctx.destroy_graph(e); }
                for e in g.moe.into_iter().flatten() { ctx.destroy_graph(e); }
                if let Some(e) = g.fin { ctx.destroy_graph(e); }
            }
        }
        ctx.free_pinned(self.h_batch);
        ctx.free_pinned(self.h_argmax);
        ctx.free_pinned(self.h_pos);
    }
}

pub(super) fn load_batch(
    ctx: &CudaContext,
    allocs: &mut Vec<CuDevicePtr>,
    cfg: &Qwen4Config,
    _max_ctx: usize,
) -> Result<BatchRuntime, String> {
    let hc_hidden = cfg.hc_hidden();
    let hidden = cfg.hidden_size;
    let vocab = cfg.vocab_size;
    let n_linear = cfg.layer_kinds.iter().filter(|k| **k == LayerKind::LinearAttention).count();
    let n_ple = cfg.layer_kinds.iter().enumerate().filter(|(i, _)| cfg.ple_layer_index(*i).is_some()).count();
    let ab_n = cfg.linear_num_value_heads;
    let mut alloc = |bytes: usize| -> Result<CuDevicePtr, String> { alloc_buf(ctx, allocs, bytes) };
    let r = BatchRuntime {
        hidden_a: alloc(MAX_BATCH * hc_hidden * 2)?,
        hidden_b: alloc(MAX_BATCH * hc_hidden * 2)?,
        hyper_norm: alloc(MAX_BATCH * hc_hidden * 2)?,
        hc_down: alloc(MAX_BATCH * cfg.hc_lowrank * 2)?,
        inj_w: alloc(MAX_BATCH * cfg.hc_count * 4)?,
        mixed: alloc(MAX_BATCH * hidden * 2)?,
        q_raw: alloc(MAX_BATCH * cfg.num_attention_heads * cfg.head_dim * 2 * 2)?,
        k_raw: alloc(MAX_BATCH * cfg.num_key_value_heads * cfg.head_dim * 2)?,
        v_raw: alloc(MAX_BATCH * cfg.num_key_value_heads * cfg.head_dim * 2)?,
        q_rope: alloc(MAX_BATCH * cfg.num_attention_heads * cfg.head_dim * 2)?,
        gate: alloc(MAX_BATCH * cfg.num_attention_heads * cfg.head_dim * 2)?,
        k_rope: alloc(MAX_BATCH * cfg.num_key_value_heads * cfg.head_dim * 2)?,
        attn16: alloc(MAX_BATCH * cfg.num_attention_heads * cfg.head_dim * 2)?,
        lin_qkv_raw: alloc(MAX_BATCH * 8192 * 2)?,
        lin_z: alloc(MAX_BATCH * 4096 * 2)?,
        lin_b: alloc(MAX_BATCH * ab_n * 2)?,
        lin_a: alloc(MAX_BATCH * ab_n * 2)?,
        lin_qkv: alloc(MAX_BATCH * 8192 * 2)?,
        lin_norm: alloc(MAX_BATCH * 4096 * 2)?,
        router_logits: alloc(MAX_BATCH * cfg.num_experts * 2)?,
        shared_gate_logit: alloc(MAX_BATCH * 2)?,
        shared_act: alloc(MAX_BATCH * cfg.shared_expert_intermediate_size * 2)?,
        shared_down: alloc(MAX_BATCH * hidden * 2)?,
        entries_dev: alloc(ENT_BYTES.max(256))?,
        exp_act: alloc(MAXE * 512 * 2)?,
        sample_hidden: alloc(MAX_BATCH * hidden * 2)?,
        logits: alloc(MAX_BATCH * vocab * 2)?,
        argmax_buf: alloc(MAX_BATCH * NBLK * 8)?,
        h_batch: ctx.alloc_pinned(ENT_BYTES.max(256))?,
        h_argmax: ctx.alloc_pinned(MAX_BATCH * NBLK * 8)?,
        h_pos: ctx.alloc_pinned(MAX_BATCH * 4)?,
        pos_dev: alloc(MAX_BATCH * 4)?,
        replay_qkv: alloc(n_linear * MAX_BATCH * 8192 * 2)?,
        replay_b: alloc(n_linear * MAX_BATCH * ab_n * 2)?,
        replay_a: alloc(n_linear * MAX_BATCH * ab_n * 2)?,
        conv_backup: alloc(n_linear * 3 * 8192 * 2)?,
        delta_backup: alloc(n_linear * cfg.linear_num_value_heads * cfg.linear_key_head_dim * cfg.linear_value_head_dim * 4)?,
        conv_snap: alloc(n_linear * SNAP_ROWS * 3 * 8192 * 2)?,
        delta_snap: alloc(n_linear * SNAP_ROWS * cfg.linear_num_value_heads * cfg.linear_key_head_dim * cfg.linear_value_head_dim * 4)?,
        ple_backup: alloc(n_ple.max(1) * (MAX_BATCH + 1) * 9 * hc_hidden * 2)?,
        saved_prev: RefCell::new([0, 0]),
        graphs: RefCell::new((0..=MAX_BATCH).map(|_| None).collect()),
    };
    unsafe {
        std::ptr::write_bytes(r.h_batch, 0, ENT_BYTES.max(256));
        std::ptr::write_bytes(r.h_argmax, 0, MAX_BATCH * NBLK * 8);
        std::ptr::write_bytes(r.h_pos, 0, MAX_BATCH * 4);
    }
    Ok(r)
}



impl Qwen4Engine {

    fn batch_gemv_rows(
        &self,
        x: CuDevicePtr,
        w: &Q4Matrix,
        y: CuDevicePtr,
        m: usize,
    ) -> Result<(), String> {
        let wq = w.qw;
        let ws = w.sc;
        let mut gs = w.gscale;
        let mut n_i = w.n as i32;
        let mut k_i = w.k as i32;
        let mut m_i = m as i32;
        let grid = ((w.n as u32) + 7) / 8;
        let mut args = [
            (&wq as *const u64) as *mut c_void,
            (&ws as *const u64) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&y as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ];
        if w.n <= 512 && m > 1 {
            self.launch(self.k.gemv_rows_batch_tok, (grid.max(1), m as u32, 1), (256, 1, 1), 0, &mut args)
        } else {
            self.launch(self.k.gemv_rows_batch, (grid.max(1), 1, 1), (256, 1, 1), 0, &mut args)
        }
    }

    fn batch_gemv_multi4(
        &self,
        x: CuDevicePtr,
        mats: [(&Q4Matrix, CuDevicePtr); 4],
        k: usize,
        m: usize,
    ) -> Result<(), String> {
        let m0 = mats[0];
        let m1 = mats[1];
        let m2 = mats[2];
        let m3 = mats[3];
        let total: usize = [m0, m1, m2, m3].iter().map(|(w, _)| w.n).sum();
        if total == 0 {
            return Ok(());
        }
        let (w0, s0, y0, mut g0, mut n0) = (m0.0.qw, m0.0.sc, m0.1, m0.0.gscale, m0.0.n as i32);
        let (w1, s1, y1, mut g1, mut n1) = (m1.0.qw, m1.0.sc, m1.1, m1.0.gscale, m1.0.n as i32);
        let (w2, s2, y2, mut g2, mut n2) = (m2.0.qw, m2.0.sc, m2.1, m2.0.gscale, m2.0.n as i32);
        let (w3, s3, y3, mut g3, mut n3) = (m3.0.qw, m3.0.sc, m3.1, m3.0.gscale, m3.0.n as i32);
        let mut k_i = k as i32;
        let mut m_i = m as i32;
        let grid = ((total as u32) + 7) / 8;
        let mut args = [
            (&w0 as *const u64) as *mut c_void,
            (&s0 as *const u64) as *mut c_void,
            (&mut g0 as *mut f32) as *mut c_void,
            (&y0 as *const u64) as *mut c_void,
            (&mut n0 as *mut i32) as *mut c_void,
            (&w1 as *const u64) as *mut c_void,
            (&s1 as *const u64) as *mut c_void,
            (&mut g1 as *mut f32) as *mut c_void,
            (&y1 as *const u64) as *mut c_void,
            (&mut n1 as *mut i32) as *mut c_void,
            (&w2 as *const u64) as *mut c_void,
            (&s2 as *const u64) as *mut c_void,
            (&mut g2 as *mut f32) as *mut c_void,
            (&y2 as *const u64) as *mut c_void,
            (&mut n2 as *mut i32) as *mut c_void,
            (&w3 as *const u64) as *mut c_void,
            (&s3 as *const u64) as *mut c_void,
            (&mut g3 as *mut f32) as *mut c_void,
            (&y3 as *const u64) as *mut c_void,
            (&mut n3 as *mut i32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gemv_multi4_batch, (grid.max(1), 1, 1), (256, 1, 1), 0, &mut args)
    }

    fn batch_gemv_inject(
        &self,
        x: CuDevicePtr,
        w: &Q4Matrix,
        hyper_in: CuDevicePtr,
        inj_w: CuDevicePtr,
        out: CuDevicePtr,
        m: usize,
    ) -> Result<(), String> {
        let wq = w.qw;
        let ws = w.sc;
        let mut gs = w.gscale;
        let mut n_i = w.n as i32;
        let mut k_i = w.k as i32;
        let mut m_i = m as i32;
        let mut hc_i = self.cfg.hc_count as i32;
        let mut h_i = self.cfg.hidden_size as i32;
        let grid = ((w.n as u32) + 7) / 8;
        let mut args = [
            (&wq as *const u64) as *mut c_void,
            (&ws as *const u64) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void,
            (&x as *const u64) as *mut c_void,
            (&hyper_in as *const u64) as *mut c_void,
            (&inj_w as *const u64) as *mut c_void,
            (&out as *const u64) as *mut c_void,
            (&mut n_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
            (&mut hc_i as *mut i32) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gemv_inject_batch, (grid.max(1), 1, 1), (256, 1, 1), 0, &mut args)
    }

    fn batch_hc_mix(
        &self,
        hc: &HcWeights,
        cur: CuDevicePtr,
        mixed: CuDevicePtr,
        want_inject: bool,
        m: usize,
    ) -> Result<(), String> {
        let hc_count = self.cfg.hc_count;
        let hidden = self.cfg.hidden_size;
        let hc_hidden = self.cfg.hc_hidden();
        let b = &self.batch;
        let mut m_n = m as i32;
        let mut hcc_n = hc_count as i32;
        let mut h_n = hidden as i32;
        let mut k_n = hc_hidden as i32;
        let mut n_n = hc.down.n as i32;
        let mut eps_n = self.cfg.rms_norm_eps;
        let wq = hc.down.qw;
        let ws = hc.down.sc;
        let mut gs = hc.down.gscale;
        let mut nd_args = [
            (&cur as *const u64) as *mut c_void,
            (&hc.norm as *const u64) as *mut c_void,
            (&b.hyper_norm as *const u64) as *mut c_void,
            (&wq as *const u64) as *mut c_void,
            (&ws as *const u64) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void,
            (&b.hc_down as *const u64) as *mut c_void,
            (&mut hcc_n as *mut i32) as *mut c_void,
            (&mut h_n as *mut i32) as *mut c_void,
            (&mut k_n as *mut i32) as *mut c_void,
            (&mut n_n as *mut i32) as *mut c_void,
            (&mut eps_n as *mut f32) as *mut c_void,
            (&mut m_n as *mut i32) as *mut c_void,
        ];
        self.launch(
            self.k.hc_norm_down_batch,
            (((hc.down.n as u32) + 7) / 8, m as u32, 1),
            (256, 1, 1),
            0,
            &mut nd_args,
        )?;
        let wu = hc.up.qw;
        let su = hc.up.sc;
        let mut gu = hc.up.gscale;
        let mut div = hc_count as f32;
        let mut hcc = hc_count as i32;
        let mut h_i = hidden as i32;
        let mut k_i = self.cfg.hc_lowrank as i32;
        let mut m_i = m as i32;
        let iw = hc.inject.qw;
        let is = hc.inject.sc;
        let mut ig = hc.inject.gscale;
        let mut do_inj = if want_inject { 1i32 } else { 0i32 };
        let mut inj_div = hc_count as f32;
        let mut inj_mul = 2.0f32;
        let mut comb_args = [
            (&wu as *const u64) as *mut c_void,
            (&su as *const u64) as *mut c_void,
            (&mut gu as *mut f32) as *mut c_void,
            (&b.hc_down as *const u64) as *mut c_void,
            (&mut div as *mut f32) as *mut c_void,
            (&b.hyper_norm as *const u64) as *mut c_void,
            (&mixed as *const u64) as *mut c_void,
            (&mut hcc as *mut i32) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void,
            (&mut k_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
            (&iw as *const u64) as *mut c_void,
            (&is as *const u64) as *mut c_void,
            (&mut ig as *mut f32) as *mut c_void,
            (&b.inj_w as *const u64) as *mut c_void,
            (&mut do_inj as *mut i32) as *mut c_void,
            (&mut inj_div as *mut f32) as *mut c_void,
            (&mut inj_mul as *mut f32) as *mut c_void,
        ];
        self.launch(
            self.k.hc_up_combine_batch,
            (((hidden as u32) + 7) / 8, m as u32, 1),
            (256, 1, 1),
            0,
            &mut comb_args,
        )?;
        Ok(())
    }


    fn batch_linear_pre_body(
        &self,
        li: usize,
        layer: &LayerWeights,
        lin_ord: usize,
        input: CuDevicePtr,
        other: CuDevicePtr,
        m: usize,
    ) -> Result<(), String> {
        let b = &self.batch;
        let cfg = &self.cfg;
        let ab_n = cfg.linear_num_value_heads;
        let la = layer.linear.as_ref().ok_or("missing linear weights")?;
        let cache = self.linear_cache[li].as_ref().ok_or("missing linear cache")?;
        self.batch_hc_mix(&layer.attn_hc, input, b.mixed, true, m)?;
        let zero = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.batch_gemv_multi4(
            b.mixed,
            [
                (&la.qkv, b.lin_qkv_raw),
                (&la.z, b.lin_z),
                (&la.b, b.lin_b),
                (&la.a, b.lin_a),
            ],
            2048,
            m,
        )?;
        let _ = zero;
        let qkv_dst = b.replay_qkv + (lin_ord * MAX_BATCH * 8192 * 2) as u64;
        let ab_dst = b.replay_b + (lin_ord * MAX_BATCH * ab_n * 2) as u64;
        let aa_dst = b.replay_a + (lin_ord * MAX_BATCH * ab_n * 2) as u64;
        let nv = cfg.linear_num_value_heads;
        let nk = cfg.linear_num_key_heads;
        let dim = cfg.linear_key_head_dim;
        let state_bytes = nv * dim * cfg.linear_value_head_dim * 4;
        let conv_snap_base = b.conv_snap + (lin_ord * SNAP_ROWS * 3 * 8192 * 2) as u64;
        let delta_snap_base = b.delta_snap + (lin_ord * SNAP_ROWS * state_bytes) as u64;
        let mut c_i = 8192i32;
        let mut m_c = m as i32;
        let mut snap_rows_i = SNAP_ROWS as i32;
        let mut conv_args = [
            (&b.lin_qkv_raw as *const u64) as *mut c_void,
            (&la.conv_w as *const u64) as *mut c_void,
            (&cache.conv_state as *const u64) as *mut c_void,
            (&b.lin_qkv as *const u64) as *mut c_void,
            (&conv_snap_base as *const u64) as *mut c_void,
            (&qkv_dst as *const u64) as *mut c_void,
            (&mut c_i as *mut i32) as *mut c_void,
            (&mut m_c as *mut i32) as *mut c_void,
            (&mut snap_rows_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gdn_conv_batch, (32, 1, 1), (256, 1, 1), 0, &mut conv_args)?;
        let mut nk_i = nk as i32;
        let mut nv_i = nv as i32;
        let mut dim_i = dim as i32;
        let mut eps = cfg.rms_norm_eps;
        let mut m_s = m as i32;
        let mut qkv_stride = 8192i32;
        let mut ab_stride = ab_n as i32;
        let mut z_stride = 4096i32;
        let mut out_stride = 4096i32;
        let mut step_args = [
            (&b.lin_qkv as *const u64) as *mut c_void,
            (&b.lin_a as *const u64) as *mut c_void,
            (&b.lin_b as *const u64) as *mut c_void,
            (&la.a_log as *const u64) as *mut c_void,
            (&la.dt_bias as *const u64) as *mut c_void,
            (&b.lin_z as *const u64) as *mut c_void,
            (&la.norm_w as *const u64) as *mut c_void,
            (&cache.delta_state as *const u64) as *mut c_void,
            (&b.lin_norm as *const u64) as *mut c_void,
            (&delta_snap_base as *const u64) as *mut c_void,
            (&aa_dst as *const u64) as *mut c_void,
            (&ab_dst as *const u64) as *mut c_void,
            (&mut nk_i as *mut i32) as *mut c_void,
            (&mut nv_i as *mut i32) as *mut c_void,
            (&mut dim_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
            (&mut m_s as *mut i32) as *mut c_void,
            (&mut qkv_stride as *mut i32) as *mut c_void,
            (&mut ab_stride as *mut i32) as *mut c_void,
            (&mut z_stride as *mut i32) as *mut c_void,
            (&mut out_stride as *mut i32) as *mut c_void,
            (&mut snap_rows_i as *mut i32) as *mut c_void,
        ];
        self.launch(
            self.k.gdn_step_batch,
            (nv as u32, 1, 1),
            (dim as u32, 1, 1),
            0,
            &mut step_args,
        )?;
        self.batch_gemv_inject(b.lin_norm, &la.out_proj, input, b.inj_w, other, m)?;
        self.batch_hc_mix(&layer.mlp_hc, other, b.mixed, true, m)?;
        let zero = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.batch_gemv_multi4(
            b.mixed,
            [
                (&layer.router_w, b.router_logits),
                (&layer.shared.gate_scalar, b.shared_gate_logit),
                (&zero, b.shared_gate_logit),
                (&zero, b.shared_gate_logit),
            ],
            2048,
            m,
        )?;
        let flags_dev = self.route_dev;
        let ids_dev = self.route_dev + 64;
        let w_dev = self.route_dev + 256;
        let mut n_exp_i = cfg.num_experts as i32;
        let mut topk_i = cfg.num_experts_per_tok as i32;
        let mut norm_i = if cfg.norm_topk_prob { 1i32 } else { 0i32 };
        let mut m_i = m as i32;
        let gs_base = self.router_gscales_dev + (li * 256 * 3 * 4) as u64;
        let sm_base = self.slot_map_dev + (li * 256 * 4) as u64;
        let ent_dev = b.entries_dev;
        let mut rt_args = [
            (&b.router_logits as *const u64) as *mut c_void,
            (&gs_base as *const u64) as *mut c_void,
            (&sm_base as *const u64) as *mut c_void,
            (&ent_dev as *const u64) as *mut c_void,
            (&flags_dev as *const u64) as *mut c_void,
            (&ids_dev as *const u64) as *mut c_void,
            (&w_dev as *const u64) as *mut c_void,
            (&mut n_exp_i as *mut i32) as *mut c_void,
            (&mut topk_i as *mut i32) as *mut c_void,
            (&mut norm_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.batch_route_meta, (m as u32, 1, 1), (256, 1, 1), 0, &mut rt_args)
    }

    fn batch_full_pre_body(
        &self,
        li: usize,
        layer: &LayerWeights,
        input: CuDevicePtr,
        other: CuDevicePtr,
        m: usize,
    ) -> Result<(), String> {
        let b = &self.batch;
        let cfg = &self.cfg;
        let f = layer.full.as_ref().ok_or("missing full weights")?;
        let cache = self.full_cache[li].as_ref().ok_or("missing full cache")?;
        self.batch_hc_mix(&layer.attn_hc, input, b.mixed, true, m)?;
        let zero = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
        self.batch_gemv_multi4(
            b.mixed,
            [
                (&f.q, b.q_raw),
                (&f.k, b.k_raw),
                (&f.v, b.v_raw),
                (&zero, b.attn16),
            ],
            2048,
            m,
        )?;
        let n_heads = cfg.num_attention_heads;
        let n_kv = cfg.num_key_value_heads;
        let head_dim = cfg.head_dim;
        let rope_dim = cfg.rope_dim();
        let half = rope_dim / 2;
        let scale = 1.0f32 / (head_dim as f32).sqrt();
        let mut nh_i = n_heads as i32;
        let mut nkv_i = n_kv as i32;
        let mut hd_i = head_dim as i32;
        let mut half_i = half as i32;
        let mut eps = cfg.rms_norm_eps;
        let mut max_ctx_i = self.max_ctx as i32;
        let mut m_i = m as i32;
        let mut q_raw_stride = (n_heads * head_dim * 2) as i32;
        let mut k_raw_stride = (n_kv * head_dim) as i32;
        let mut v_raw_stride = (n_kv * head_dim) as i32;
        let mut q_out_stride = (n_heads * head_dim) as i32;
        let mut gate_stride = (n_heads * head_dim) as i32;
        let mut k_out_stride = (n_kv * head_dim) as i32;
        let zeros = 0i32;
        let mut qk_args = [
            (&b.q_raw as *const u64) as *mut c_void,
            (&b.k_raw as *const u64) as *mut c_void,
            (&b.v_raw as *const u64) as *mut c_void,
            (&f.q_norm as *const u64) as *mut c_void,
            (&f.k_norm as *const u64) as *mut c_void,
            (&self.d_cos_sin as *const u64) as *mut c_void,
            (&b.q_rope as *const u64) as *mut c_void,
            (&b.gate as *const u64) as *mut c_void,
            (&b.k_rope as *const u64) as *mut c_void,
            (&cache.k as *const u64) as *mut c_void,
            (&cache.v as *const u64) as *mut c_void,
            (&b.pos_dev as *const u64) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut nkv_i as *mut i32) as *mut c_void,
            (&mut hd_i as *mut i32) as *mut c_void,
            (&mut max_ctx_i as *mut i32) as *mut c_void,
            (&mut half_i as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
            (&mut q_raw_stride as *mut i32) as *mut c_void,
            (&mut k_raw_stride as *mut i32) as *mut c_void,
            (&mut v_raw_stride as *mut i32) as *mut c_void,
            (&mut q_out_stride as *mut i32) as *mut c_void,
            (&mut gate_stride as *mut i32) as *mut c_void,
            (&mut k_out_stride as *mut i32) as *mut c_void,
        ];
        let _ = zeros;
        self.launch(
            self.k.attn_qk_prep_batch,
            ((n_heads + 2 * n_kv) as u32, 1, 1),
            (head_dim as u32, 1, 1),
            0,
            &mut qk_args,
        )?;
        let mut scale_v = scale;
        let mut q_stride = (n_heads * head_dim) as i32;
        let mut g_stride = (n_heads * head_dim) as i32;
        let mut o_stride = (n_heads * head_dim) as i32;
        let mut m_d = m as i32;
        let mut attn_args = [
            (&b.q_rope as *const u64) as *mut c_void,
            (&b.gate as *const u64) as *mut c_void,
            (&cache.k as *const u64) as *mut c_void,
            (&cache.v as *const u64) as *mut c_void,
            (&b.attn16 as *const u64) as *mut c_void,
            (&b.pos_dev as *const u64) as *mut c_void,
            (&mut max_ctx_i as *mut i32) as *mut c_void,
            (&mut nh_i as *mut i32) as *mut c_void,
            (&mut nkv_i as *mut i32) as *mut c_void,
            (&mut hd_i as *mut i32) as *mut c_void,
            (&mut scale_v as *mut f32) as *mut c_void,
            (&mut m_d as *mut i32) as *mut c_void,
            (&mut q_stride as *mut i32) as *mut c_void,
            (&mut g_stride as *mut i32) as *mut c_void,
            (&mut o_stride as *mut i32) as *mut c_void,
        ];
        self.launch(
            self.k.attn_decode_batch,
            (n_heads as u32, 1, 1),
            (head_dim as u32, 1, 1),
            (self.max_ctx * 4) as u32,
            &mut attn_args,
        )?;
        self.batch_gemv_inject(b.attn16, &f.o, input, b.inj_w, other, m)?;
        self.batch_hc_mix(&layer.mlp_hc, other, b.mixed, true, m)?;
        self.batch_gemv_multi4(
            b.mixed,
            [
                (&layer.router_w, b.router_logits),
                (&layer.shared.gate_scalar, b.shared_gate_logit),
                (&zero, b.shared_gate_logit),
                (&zero, b.shared_gate_logit),
            ],
            2048,
            m,
        )?;
        let flags_dev = self.route_dev;
        let ids_dev = self.route_dev + 64;
        let w_dev = self.route_dev + 256;
        let mut n_exp_i = cfg.num_experts as i32;
        let mut topk_i = cfg.num_experts_per_tok as i32;
        let mut norm_i = if cfg.norm_topk_prob { 1i32 } else { 0i32 };
        let mut m_i = m as i32;
        let gs_base = self.router_gscales_dev + (li * 256 * 3 * 4) as u64;
        let sm_base = self.slot_map_dev + (li * 256 * 4) as u64;
        let ent_dev = b.entries_dev;
        let mut rt_args = [
            (&b.router_logits as *const u64) as *mut c_void,
            (&gs_base as *const u64) as *mut c_void,
            (&sm_base as *const u64) as *mut c_void,
            (&ent_dev as *const u64) as *mut c_void,
            (&flags_dev as *const u64) as *mut c_void,
            (&ids_dev as *const u64) as *mut c_void,
            (&w_dev as *const u64) as *mut c_void,
            (&mut n_exp_i as *mut i32) as *mut c_void,
            (&mut topk_i as *mut i32) as *mut c_void,
            (&mut norm_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.batch_route_meta, (m as u32, 1, 1), (256, 1, 1), 0, &mut rt_args)
    }

    fn batch_moe_body(
        &self,
        layer: &LayerWeights,
        hyper_in: CuDevicePtr,
        hidden_out: CuDevicePtr,
        m: usize,
    ) -> Result<(), String> {
        let b = &self.batch;
        let cfg = &self.cfg;
        let hidden = cfg.hidden_size;
        let hc_count = cfg.hc_count;
        let topk = cfg.num_experts_per_tok;
        let wg = layer.shared.gate.qw;
        let sg = layer.shared.gate.sc;
        let mut gg = layer.shared.gate.gscale;
        let wu_s = layer.shared.up.qw;
        let su_s = layer.shared.up.sc;
        let mut gu_s = layer.shared.up.gscale;
        let mut n_inter = cfg.shared_expert_intermediate_size as i32;
        let mut k_h = hidden as i32;
        let mut m_i = m as i32;
        let mut gu_args = [
            (&wg as *const u64) as *mut c_void, (&sg as *const u64) as *mut c_void,
            (&mut gg as *mut f32) as *mut c_void, (&wu_s as *const u64) as *mut c_void,
            (&su_s as *const u64) as *mut c_void, (&mut gu_s as *mut f32) as *mut c_void,
            (&b.mixed as *const u64) as *mut c_void, (&b.shared_act as *const u64) as *mut c_void,
            (&mut n_inter as *mut i32) as *mut c_void, (&mut k_h as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_shared_batch, (((cfg.shared_expert_intermediate_size as u32) + 7) / 8, m as u32, 1), (256, 1, 1), 0, &mut gu_args)?;
        let ecount = m * topk;
        let slot_ptr = b.entries_dev + ENT.slot as u64;
        let token_ptr = b.entries_dev + ENT.token as u64;
        let gate_scale = b.entries_dev + ENT.gate as u64;
        let up_scale = b.entries_dev + ENT.up as u64;
        let down_scale = b.entries_dev + ENT.down as u64;
        let topk_ptr = b.entries_dev + ENT.topk as u64;
        let mut w_stride = 524288i32;
        let mut s_stride = 65536i32;
        let mut n512 = 512i32;
        let mut k2048 = 2048i32;
        let mut x_row_stride = hidden as i32;
        let mut act_stride = 512i32;
        let mut eg_args = [
            (&self.cache_buf.gate_w as *const u64) as *mut c_void, (&self.cache_buf.gate_s as *const u64) as *mut c_void,
            (&gate_scale as *const u64) as *mut c_void, (&slot_ptr as *const u64) as *mut c_void,
            (&self.cache_buf.up_w as *const u64) as *mut c_void, (&self.cache_buf.up_s as *const u64) as *mut c_void,
            (&up_scale as *const u64) as *mut c_void, (&token_ptr as *const u64) as *mut c_void,
            (&b.mixed as *const u64) as *mut c_void, (&b.exp_act as *const u64) as *mut c_void,
            (&mut n512 as *mut i32) as *mut c_void, (&mut k2048 as *mut i32) as *mut c_void,
            (&mut w_stride as *mut i32) as *mut c_void, (&mut s_stride as *mut i32) as *mut c_void,
            (&mut x_row_stride as *mut i32) as *mut c_void, (&mut act_stride as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.gu_act_entries, (64, ecount as u32, 1), (256, 1, 1), 0, &mut eg_args)?;
        let mut nh_i = hidden as i32;
        let mut hc_i = hc_count as i32;
        let mut k512 = 512i32;
        let mut x_entry_stride = 512i32;
        let mut n_slots = topk as i32;
        let mut m_i2 = m as i32;
        let mut shared_gs = layer.shared.down.gscale;
        let mut da_args = [
            (&self.cache_buf.down_w as *const u64) as *mut c_void, (&self.cache_buf.down_s as *const u64) as *mut c_void,
            (&down_scale as *const u64) as *mut c_void, (&slot_ptr as *const u64) as *mut c_void,
            (&topk_ptr as *const u64) as *mut c_void, (&b.exp_act as *const u64) as *mut c_void,
            (&b.shared_down as *const u64) as *mut c_void, (&b.shared_gate_logit as *const u64) as *mut c_void,
            (&hidden_out as *const u64) as *mut c_void, (&hyper_in as *const u64) as *mut c_void,
            (&b.inj_w as *const u64) as *mut c_void,
            (&mut hc_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void,
            (&mut k512 as *mut i32) as *mut c_void, (&mut w_stride as *mut i32) as *mut c_void,
            (&mut s_stride as *mut i32) as *mut c_void, (&mut x_entry_stride as *mut i32) as *mut c_void,
            (&mut n_slots as *mut i32) as *mut c_void, (&mut m_i2 as *mut i32) as *mut c_void,
            (&layer.shared.down.qw as *const u64) as *mut c_void,
            (&layer.shared.down.sc as *const u64) as *mut c_void,
            (&mut shared_gs as *mut f32) as *mut c_void,
            (&b.shared_act as *const u64) as *mut c_void,
        ];
        self.launch(self.k.moe_down_shared_batch, (((hidden as u32) + 7) / 8, m as u32, 1), (256, 1, 1), 0, &mut da_args)
    }

    fn batch_final_body(&self, cur: CuDevicePtr, m: usize) -> Result<(), String> {
        let b = &self.batch;
        let cfg = &self.cfg;
        self.batch_hc_mix(&self.mixer, cur, b.sample_hidden, false, m)?;
        self.batch_gemv_rows(b.sample_hidden, &self.lm_head, b.logits, m)?;
        let mut vocab_i = cfg.vocab_size as i32;
        let mut nblk_i = NBLK as i32;
        let mut m_i = m as i32;
        let val_ptr = b.argmax_buf;
        let idx_ptr = b.argmax_buf + (MAX_BATCH * NBLK * 4) as u64;
        let mut am_args = [
            (&b.logits as *const u64) as *mut c_void,
            (&val_ptr as *const u64) as *mut c_void,
            (&idx_ptr as *const u64) as *mut c_void,
            (&mut vocab_i as *mut i32) as *mut c_void,
            (&mut nblk_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void,
        ];
        self.launch(self.k.argmax_rows, (NBLK as u32, m as u32, 1), (256, 1, 1), 0, &mut am_args)
    }

    fn ensure_batch_graphs(&self, m: usize) -> Result<(), String> {
        if self.batch.graphs.borrow().get(m).and_then(|x| x.as_ref()).is_some() {
            return Ok(());
        }
        self.ctx.sync()?;
        let b = &self.batch;
        let n_layers = self.layers.len();
        let mut pre: Vec<Option<CuGraphExec>> = Vec::with_capacity(n_layers);
        let mut moe: Vec<Option<CuGraphExec>> = Vec::with_capacity(n_layers);
        let mut cur = b.hidden_a;
        let mut other = b.hidden_b;
        let mut lin_ord = 0usize;
        for li in 0..n_layers {
            let layer = &self.layers[li];
            if layer.ple.is_some() {
                std::mem::swap(&mut cur, &mut other);
            }
            if layer.linear.is_some() {
                let inp = cur;
                let oth = other;
                let lo = lin_ord;
                let g = self.ctx.capture_graph(|| {
                    self.batch_linear_pre_body(li, layer, lo, inp, oth, m)?;
                    Ok(())
                })?;
                pre.push(Some(g));
                lin_ord += 1;
            } else {
                let inp = cur;
                let oth = other;
                let g = self.ctx.capture_graph(|| {
                    self.batch_full_pre_body(li, layer, inp, oth, m)?;
                    Ok(())
                })?;
                pre.push(Some(g));
            }
            let hi = other;
            let ho = cur;
            let gm = self.ctx.capture_graph(|| {
                self.batch_moe_body(layer, hi, ho, m)?;
                Ok(())
            })?;
            moe.push(Some(gm));
        }
        let hid_final = cur;
        let fin = self.ctx.capture_graph(|| {
            self.batch_final_body(hid_final, m)?;
            Ok(())
        })?;
        self.batch.graphs.borrow_mut()[m] = Some(BatchGraphs { pre, moe, fin: Some(fin) });
        Ok(())
    }

    pub(super) fn target_verify_batch(&self, tokens: &[i32], pos0: usize) -> Result<Vec<i32>, String> {
        let m = tokens.len();
        if m == 0 || m > MAX_BATCH {
            return Err(format!("invalid batch size {m}"));
        }
        if pos0 + m > self.max_ctx {
            return Err("batch verify exceeds max_ctx".to_string());
        }
        let b = &self.batch;
        let cfg = &self.cfg;
        let hc_count = cfg.hc_count;
        let hidden = cfg.hidden_size;
        let hc_hidden = cfg.hc_hidden();
        let linear_state_bytes = cfg.linear_num_value_heads * cfg.linear_key_head_dim * cfg.linear_value_head_dim * 4;
        *b.saved_prev.borrow_mut() = *self.ple_prev.borrow();
        unsafe {
            let hp = b.h_pos as *mut i32;
            for mi in 0..m {
                std::ptr::write_volatile(hp.add(mi), (pos0 + mi) as i32);
            }
            self.ctx.htod_async_raw(b.pos_dev, b.h_pos, m * 4)?;
        }
        self.ensure_batch_graphs(m)?;
        let (pre_graphs, moe_graphs, fin_graph) = {
            let g = self.batch.graphs.borrow();
            match g.get(m).and_then(|x| x.as_ref()) {
                Some(gs) => (gs.pre.clone(), gs.moe.clone(), gs.fin),
                None => (Vec::new(), Vec::new(), None),
            }
        };

        // Snapshot linear recurrent states only when a verify can exceed row snapshots.
        if m > SNAP_ROWS {
            let mut lin_ord = 0usize;
            for (i, layer) in self.layers.iter().enumerate() {
                if layer.kind != LayerKind::LinearAttention {
                    continue;
                }
                let cache = self.linear_cache[i].as_ref().ok_or("missing linear cache")?;
                self.ctx.dtod_async(
                    b.conv_backup + (lin_ord * 3 * 8192 * 2) as u64,
                    cache.conv_state,
                    3 * 8192 * 2,
                )?;
                self.ctx.dtod_async(
                    b.delta_backup + (lin_ord * linear_state_bytes) as u64,
                    cache.delta_state,
                    linear_state_bytes,
                )?;
                lin_ord += 1;
            }
        }

        // Embed all input tokens into HC streams.
        for (mi, &tok) in tokens.iter().enumerate() {
            let emb_w = self.embed.qw;
            let emb_s = self.embed.sc;
            let mut emb_gs = self.embed.gscale;
            let mut id_i = tok;
            let mut h_i = hidden as i32;
            let mut rep_i = hc_count as i32;
            let out = b.hidden_a + (mi * hc_hidden * 2) as u64;
            let mut emb_args = [
                (&emb_w as *const u64) as *mut c_void,
                (&emb_s as *const u64) as *mut c_void,
                (&mut emb_gs as *mut f32) as *mut c_void,
                (&out as *const u64) as *mut c_void,
                (&mut id_i as *mut i32) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void,
                (&mut rep_i as *mut i32) as *mut c_void,
            ];
            self.launch(
                self.k.emb_lookup_nvfp4,
                (((hidden as u32) + 255) / 256, 1, 1),
                (256, 1, 1),
                0,
                &mut emb_args,
            )?;
        }

        let mut cur = b.hidden_a;
        let mut other = b.hidden_b;
        let mut lin_ord = 0usize;
        let mut ple_ord = 0usize;
        let mut slot_map_dirty = false;
        let ab_n = cfg.linear_num_value_heads;
        for (li, layer) in self.layers.iter().enumerate() {
            if let Some(ple) = layer.ple.as_ref() {
                let state = self.ple_states[li].ok_or("missing ple state")?;
                let state_bytes = 9 * hc_hidden * 2;
                let backup_base = b.ple_backup + (ple_ord * (MAX_BATCH + 1) * state_bytes) as u64;
                self.ctx.dtod_async(backup_base, state, state_bytes)?;
                for mi in 0..m {
                    let cur_row = cur + (mi * hc_hidden * 2) as u64;
                    let next_row = other + (mi * hc_hidden * 2) as u64;
                    self.ple_forward(li, layer, tokens[mi], cur_row, next_row, (pos0 + mi) & 63)?;
                    self.ctx.dtod_async(
                        backup_base + ((mi + 1) * state_bytes) as u64,
                        state,
                        state_bytes,
                    )?;
                    let mut prev = self.ple_prev.borrow_mut();
                    *prev = [prev[1], tokens[mi]];
                }
                std::mem::swap(&mut cur, &mut other);
                ple_ord += 1;
                let _ = ple;
            }
            let pre_g = pre_graphs.get(li).and_then(|g| *g);
            let used_pre_graph = pre_g.is_some();
            if let Some(g) = pre_g {
                let flags = self.route_host as *mut i32;
                unsafe {
                    for mi in 0..m {
                        std::ptr::write_volatile(flags.add(mi), 0);
                    }
                }
                self.ctx.launch_graph(g)?;
            } else {
            self.batch_hc_mix(&layer.attn_hc, cur, b.mixed, true, m)?;
            match layer.kind {
                LayerKind::LinearAttention => {
                    let la = layer.linear.as_ref().ok_or("missing linear weights")?;
                    let cache = self.linear_cache[li].as_ref().ok_or("missing linear cache")?;
                    let zero = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
                    self.batch_gemv_multi4(
                        b.mixed,
                        [
                            (&la.qkv, b.lin_qkv_raw),
                            (&la.z, b.lin_z),
                            (&la.b, b.lin_b),
                            (&la.a, b.lin_a),
                        ],
                        2048,
                        m,
                    )?;
                    let _ = zero;
                    let qkv_off = (lin_ord * MAX_BATCH * 8192 * 2) as u64;
                    self.ctx.dtod_async(
                        b.replay_qkv + qkv_off,
                        b.lin_qkv_raw,
                        m * 8192 * 2,
                    )?;
                    let ab_off = (lin_ord * MAX_BATCH * ab_n * 2) as u64;
                    self.ctx.dtod_async(b.replay_b + ab_off, b.lin_b, m * ab_n * 2)?;
                    self.ctx.dtod_async(b.replay_a + ab_off, b.lin_a, m * ab_n * 2)?;
                    let nv = cfg.linear_num_value_heads;
                    let nk = cfg.linear_num_key_heads;
                    let dim = cfg.linear_key_head_dim;
                    for mi in 0..m {
                        let raw = b.lin_qkv_raw + (mi * 8192 * 2) as u64;
                        let out_qkv = b.lin_qkv + (mi * 8192 * 2) as u64;
                        let mut c_i = 8192i32;
                        let mut conv_args = [
                            (&raw as *const u64) as *mut c_void,
                            (&la.conv_w as *const u64) as *mut c_void,
                            (&cache.conv_state as *const u64) as *mut c_void,
                            (&out_qkv as *const u64) as *mut c_void,
                            (&mut c_i as *mut i32) as *mut c_void,
                        ];
                        self.launch(self.k.gdn_conv_step, (32, 1, 1), (256, 1, 1), 0, &mut conv_args)?;
                        let a_ptr = b.lin_a + (mi * ab_n * 2) as u64;
                        let b_ptr = b.lin_b + (mi * ab_n * 2) as u64;
                        let z_ptr = b.lin_z + (mi * 4096 * 2) as u64;
                        let out_norm = b.lin_norm + (mi * 4096 * 2) as u64;
                        let mut nk_i = nk as i32;
                        let mut nv_i = nv as i32;
                        let mut dim_i = dim as i32;
                        let mut eps = cfg.rms_norm_eps;
                        let mut step_args = [
                            (&out_qkv as *const u64) as *mut c_void,
                            (&a_ptr as *const u64) as *mut c_void,
                            (&b_ptr as *const u64) as *mut c_void,
                            (&la.a_log as *const u64) as *mut c_void,
                            (&la.dt_bias as *const u64) as *mut c_void,
                            (&z_ptr as *const u64) as *mut c_void,
                            (&la.norm_w as *const u64) as *mut c_void,
                            (&cache.delta_state as *const u64) as *mut c_void,
                            (&out_norm as *const u64) as *mut c_void,
                            (&mut nk_i as *mut i32) as *mut c_void,
                            (&mut nv_i as *mut i32) as *mut c_void,
                            (&mut dim_i as *mut i32) as *mut c_void,
                            (&mut eps as *mut f32) as *mut c_void,
                        ];
                        self.launch(
                            self.k.gdn_step,
                            (nv as u32, 1, 1),
                            (dim as u32, 1, 1),
                            0,
                            &mut step_args,
                        )?;
                        if mi < SNAP_ROWS {
                            let state_bytes = cfg.linear_num_value_heads * cfg.linear_key_head_dim * cfg.linear_value_head_dim * 4;
                            let cs = b.conv_snap + ((lin_ord * SNAP_ROWS + mi) * 3 * 8192 * 2) as u64;
                            self.ctx.dtod_async(cs, cache.conv_state, 3 * 8192 * 2)?;
                            let ds = b.delta_snap + ((lin_ord * SNAP_ROWS + mi) * state_bytes) as u64;
                            self.ctx.dtod_async(ds, cache.delta_state, state_bytes)?;
                        }
                    }
                    self.batch_gemv_inject(b.lin_norm, &la.out_proj, cur, b.inj_w, other, m)?;
                    lin_ord += 1;
                }
                LayerKind::FullAttention => {
                    let f = layer.full.as_ref().ok_or("missing full weights")?;
                    let cache = self.full_cache[li].as_ref().ok_or("missing full cache")?;
                    let zero = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
                    self.batch_gemv_multi4(
                        b.mixed,
                        [
                            (&f.q, b.q_raw),
                            (&f.k, b.k_raw),
                            (&f.v, b.v_raw),
                            (&zero, b.attn16),
                        ],
                        2048,
                        m,
                    )?;
                    let n_heads = cfg.num_attention_heads;
                    let n_kv = cfg.num_key_value_heads;
                    let head_dim = cfg.head_dim;
                    let rope_dim = cfg.rope_dim();
                    let half = rope_dim / 2;
                    let scale = 1.0f32 / (head_dim as f32).sqrt();
                    for mi in 0..m {
                        let pos = pos0 + mi;
                        let q_raw = b.q_raw + (mi * n_heads * head_dim * 2 * 2) as u64;
                        let k_raw = b.k_raw + (mi * n_kv * head_dim * 2) as u64;
                        let v_raw = b.v_raw + (mi * n_kv * head_dim * 2) as u64;
                        let q_rope = b.q_rope + (mi * n_heads * head_dim * 2) as u64;
                        let gate_p = b.gate + (mi * n_heads * head_dim * 2) as u64;
                        let k_rope = b.k_rope + (mi * n_kv * head_dim * 2) as u64;
                        let attn_out = b.attn16 + (mi * n_heads * head_dim * 2) as u64;
                        let cos_ptr = self.d_cos_sin + (pos * rope_dim * 4) as u64;
                        let sin_ptr = cos_ptr + (half * 4) as u64;
                        let mut nh_i = n_heads as i32;
                        let mut nkv_i = n_kv as i32;
                        let mut hd_i = head_dim as i32;
                        let mut half_i = half as i32;
                        let mut eps = cfg.rms_norm_eps;
                        let mut pos_i = pos as i32;
                        let mut max_ctx_i = self.max_ctx as i32;
                        let mut qk_args = [
                            (&q_raw as *const u64) as *mut c_void,
                            (&k_raw as *const u64) as *mut c_void,
                            (&v_raw as *const u64) as *mut c_void,
                            (&f.q_norm as *const u64) as *mut c_void,
                            (&f.k_norm as *const u64) as *mut c_void,
                            (&cos_ptr as *const u64) as *mut c_void,
                            (&sin_ptr as *const u64) as *mut c_void,
                            (&q_rope as *const u64) as *mut c_void,
                            (&gate_p as *const u64) as *mut c_void,
                            (&k_rope as *const u64) as *mut c_void,
                            (&cache.k as *const u64) as *mut c_void,
                            (&cache.v as *const u64) as *mut c_void,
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
                        )?;
                        let len = pos + 1;
                        let mut len_i = len as i32;
                        let mut scale_v = scale;
                        let mut attn_args = [
                            (&q_rope as *const u64) as *mut c_void,
                            (&gate_p as *const u64) as *mut c_void,
                            (&cache.k as *const u64) as *mut c_void,
                            (&cache.v as *const u64) as *mut c_void,
                            (&attn_out as *const u64) as *mut c_void,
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
                    }
                    self.batch_gemv_inject(b.attn16, &f.o, cur, b.inj_w, other, m)?;
                }
            }
            std::mem::swap(&mut cur, &mut other);

            self.batch_hc_mix(&layer.mlp_hc, cur, b.mixed, true, m)?;
            // MoE batch.
            let zero = Q4Matrix { qw: 0, sc: 0, gscale: 1.0, n: 0, k: 0 };
            self.batch_gemv_multi4(
                b.mixed,
                [
                    (&layer.router_w, b.router_logits),
                    (&layer.shared.gate_scalar, b.shared_gate_logit),
                    (&zero, b.shared_gate_logit),
                    (&zero, b.shared_gate_logit),
                ],
                2048,
                m,
            )?;
            }
            let topk = cfg.num_experts_per_tok;
            let n_exp = cfg.num_experts;
            let flags = self.route_host as *mut i32;
            if !used_pre_graph {
                unsafe {
                    for mi in 0..m {
                        std::ptr::write_volatile(flags.add(mi), 0);
                    }
                }
                let flags_dev = self.route_dev;
                let ids_dev = self.route_dev + 64;
                let w_dev = self.route_dev + 256;
                let mut n_exp_i = n_exp as i32;
                let mut topk_i = topk as i32;
                let mut norm_i = if cfg.norm_topk_prob { 1i32 } else { 0i32 };
                let mut m_i_r = m as i32;
                let gs_base = self.router_gscales_dev + (li * 256 * 3 * 4) as u64;
                let sm_base = self.slot_map_dev + (li * 256 * 4) as u64;
                let ent_dev = b.entries_dev;
                let mut rt_args = [
                    (&b.router_logits as *const u64) as *mut c_void,
                    (&gs_base as *const u64) as *mut c_void,
                    (&sm_base as *const u64) as *mut c_void,
                    (&ent_dev as *const u64) as *mut c_void,
                    (&flags_dev as *const u64) as *mut c_void,
                    (&ids_dev as *const u64) as *mut c_void,
                    (&w_dev as *const u64) as *mut c_void,
                    (&mut n_exp_i as *mut i32) as *mut c_void,
                    (&mut topk_i as *mut i32) as *mut c_void,
                    (&mut norm_i as *mut i32) as *mut c_void,
                    (&mut m_i_r as *mut i32) as *mut c_void,
                ];
                self.launch(
                    self.k.batch_route_meta,
                    (m as u32, 1, 1),
                    (256, 1, 1),
                    0,
                    &mut rt_args,
                )?;
            }
            let spin_start = std::time::Instant::now();
            let mut spins = 0u32;
            loop {
                let mut ok = true;
                for mi in 0..m {
                    if unsafe { std::ptr::read_volatile(flags.add(mi)) } == 0 {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    break;
                }
                spins = spins.wrapping_add(1);
                if (spins & 0xFFFF) == 0 && spin_start.elapsed().as_millis() > 10000 {
                    return Err("batch route timeout".to_string());
                }
                std::hint::spin_loop();
            }
            let mut all_hit = true;
            for mi in 0..m {
                if unsafe { std::ptr::read_volatile(flags.add(mi)) } != 1 {
                    all_hit = false;
                    break;
                }
            }
            if all_hit {
                let ids_ptr = unsafe { self.route_host.add(64) as *const i32 };
                let mut st = self.cache_state.borrow_mut();
                for mi in 0..m {
                    for s in 0..topk {
                        let id = unsafe { std::ptr::read_volatile(ids_ptr.add(mi * 8 + s)) } as usize;
                        if id < n_exp {
                            st.touch(li as u8, id as u16);
                        }
                    }
                }
            } else {
            let ids_ptr = unsafe { self.route_host.add(64) as *const i32 };
            let w_ptr = unsafe { self.route_host.add(256) as *const f32 };
            let mut ent = vec![0u8; ENT_BYTES.max(256)];
            let mut misses: Vec<(usize, usize, usize, ExpertSpec)> = Vec::new();
            let mut dirty: Vec<usize> = Vec::with_capacity(m * topk * 2);
            {
                let mut st = self.cache_state.borrow_mut();
                let map = self.h_slot_map as *mut i32;
                let mut is_row_miss = vec![false; m * topk];
                for mi in 0..m {
                    for s in 0..topk {
                        let e = mi * topk + s;
                        let id = unsafe { std::ptr::read_volatile(ids_ptr.add(mi * 8 + s)) } as usize;
                        let idx_key = li * 256 + id;
                        let cur_slot = unsafe { std::ptr::read_volatile(map.add(idx_key)) };
                        if cur_slot >= 0 {
                            st.touch(li as u8, id as u16);
                        } else {
                            is_row_miss[e] = true;
                        }
                    }
                }
                for mi in 0..m {
                    for s in 0..topk {
                        let e = mi * topk + s;
                        let id = unsafe { std::ptr::read_volatile(ids_ptr.add(mi * 8 + s)) } as usize;
                        let weight = unsafe { std::ptr::read_volatile(w_ptr.add(mi * 8 + s)) };
                        let slot = if !is_row_miss[e] {
                            unsafe { std::ptr::read_volatile(map.add(li * 256 + id)) as usize }
                        } else {
                            let (slot, is_miss, ev) = st.acquire_full(li as u8, id as u16);
                            if let Some((ol, oe)) = ev {
                                let eidx = ol as usize * 256 + oe as usize;
                                unsafe { std::ptr::write_volatile(map.add(eidx), -1) };
                                dirty.push(eidx);
                                slot_map_dirty = true;
                            }
                            if is_miss {
                                let nidx = li * 256 + id;
                                unsafe { std::ptr::write_volatile(map.add(nidx), slot as i32) };
                                dirty.push(nidx);
                                slot_map_dirty = true;
                                misses.push((slot, li, id, layer.experts[id]));
                            }
                            slot
                        };
                        let g = layer.expert_gscales[id];
                        ent[ENT.slot + e * 4..ENT.slot + e * 4 + 4].copy_from_slice(&(slot as i32).to_le_bytes());
                        ent[ENT.token + e * 4..ENT.token + e * 4 + 4].copy_from_slice(&(mi as i32).to_le_bytes());
                        ent[ENT.gate + e * 4..ENT.gate + e * 4 + 4].copy_from_slice(&g[0].to_le_bytes());
                        ent[ENT.up + e * 4..ENT.up + e * 4 + 4].copy_from_slice(&g[1].to_le_bytes());
                        ent[ENT.down + e * 4..ENT.down + e * 4 + 4].copy_from_slice(&g[2].to_le_bytes());
                        ent[ENT.topk + e * 4..ENT.topk + e * 4 + 4].copy_from_slice(&weight.to_le_bytes());
                    }
                }
            }
            unsafe {
                std::ptr::copy_nonoverlapping(ent.as_ptr(), b.h_batch, ent.len());
                self.ctx.htod_async_raw(b.entries_dev, b.h_batch, ent.len())?;
            }
            if slot_map_dirty {
                self.patch_slot_map_entries(&dirty)?;
            }
            slot_map_dirty = false;
            if !misses.is_empty() {
                self.load_expert_batch_cached(&self.cache_buf, &misses)?;
            }
            }
            if let Some(g) = moe_graphs.get(li).and_then(|x| *x) {
                self.ctx.launch_graph(g)?;
            } else {
            // Shared expert batch.
            let wg = layer.shared.gate.qw;
            let sg = layer.shared.gate.sc;
            let mut gg = layer.shared.gate.gscale;
            let wu_s = layer.shared.up.qw;
            let su_s = layer.shared.up.sc;
            let mut gu_s = layer.shared.up.gscale;
            let mut n_inter = cfg.shared_expert_intermediate_size as i32;
            let mut k_h = hidden as i32;
            let mut m_i = m as i32;
            let mut gu_args = [
                (&wg as *const u64) as *mut c_void,
                (&sg as *const u64) as *mut c_void,
                (&mut gg as *mut f32) as *mut c_void,
                (&wu_s as *const u64) as *mut c_void,
                (&su_s as *const u64) as *mut c_void,
                (&mut gu_s as *mut f32) as *mut c_void,
                (&b.mixed as *const u64) as *mut c_void,
                (&b.shared_act as *const u64) as *mut c_void,
                (&mut n_inter as *mut i32) as *mut c_void,
                (&mut k_h as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ];
            self.launch(
                self.k.gu_act_shared_batch,
                (((cfg.shared_expert_intermediate_size as u32) + 7) / 8, m as u32, 1),
                (256, 1, 1),
                0,
                &mut gu_args,
            )?;
            self.batch_gemv_rows(b.shared_act, &layer.shared.down, b.shared_down, m)?;
            let ecount = m * topk;
            let slot_ptr = b.entries_dev + ENT.slot as u64;
            let token_ptr = b.entries_dev + ENT.token as u64;
            let gate_scale = b.entries_dev + ENT.gate as u64;
            let up_scale = b.entries_dev + ENT.up as u64;
            let down_scale = b.entries_dev + ENT.down as u64;
            let topk_ptr = b.entries_dev + ENT.topk as u64;
            let mut w_stride = 524288i32;
            let mut s_stride = 65536i32;
            let mut n512 = 512i32;
            let mut k2048 = 2048i32;
            let mut x_row_stride = hidden as i32;
            let mut act_stride = 512i32;
            let mut eg_args = [
                (&self.cache_buf.gate_w as *const u64) as *mut c_void,
                (&self.cache_buf.gate_s as *const u64) as *mut c_void,
                (&gate_scale as *const u64) as *mut c_void,
                (&slot_ptr as *const u64) as *mut c_void,
                (&self.cache_buf.up_w as *const u64) as *mut c_void,
                (&self.cache_buf.up_s as *const u64) as *mut c_void,
                (&up_scale as *const u64) as *mut c_void,
                (&token_ptr as *const u64) as *mut c_void,
                (&b.mixed as *const u64) as *mut c_void,
                (&b.exp_act as *const u64) as *mut c_void,
                (&mut n512 as *mut i32) as *mut c_void,
                (&mut k2048 as *mut i32) as *mut c_void,
                (&mut w_stride as *mut i32) as *mut c_void,
                (&mut s_stride as *mut i32) as *mut c_void,
                (&mut x_row_stride as *mut i32) as *mut c_void,
                (&mut act_stride as *mut i32) as *mut c_void,
            ];
            self.launch(
                self.k.gu_act_entries,
                (64, ecount as u32, 1),
                (256, 1, 1),
                0,
                &mut eg_args,
            )?;
            let mut nh_i = hidden as i32;
            let mut hc_i = hc_count as i32;
            let mut k512 = 512i32;
            let mut x_entry_stride = 512i32;
            let mut n_slots = topk as i32;
            let mut m_i2 = m as i32;
            let mut da_args = [
                (&self.cache_buf.down_w as *const u64) as *mut c_void,
                (&self.cache_buf.down_s as *const u64) as *mut c_void,
                (&down_scale as *const u64) as *mut c_void,
                (&slot_ptr as *const u64) as *mut c_void,
                (&topk_ptr as *const u64) as *mut c_void,
                (&b.exp_act as *const u64) as *mut c_void,
                (&b.shared_down as *const u64) as *mut c_void,
                (&b.shared_gate_logit as *const u64) as *mut c_void,
                (&other as *const u64) as *mut c_void,
                (&cur as *const u64) as *mut c_void,
                (&b.inj_w as *const u64) as *mut c_void,
                (&mut hc_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void,
                (&mut k512 as *mut i32) as *mut c_void,
                (&mut w_stride as *mut i32) as *mut c_void,
                (&mut s_stride as *mut i32) as *mut c_void,
                (&mut x_entry_stride as *mut i32) as *mut c_void,
                (&mut n_slots as *mut i32) as *mut c_void,
                (&mut m_i2 as *mut i32) as *mut c_void,
            ];
            self.launch(
                self.k.down_accum_batch,
                (((hidden as u32) + 7) / 8, m as u32, 1),
                (256, 1, 1),
                0,
                &mut da_args,
            )?;
            }
            if !used_pre_graph {
                std::mem::swap(&mut cur, &mut other);
            }
        }
        // Save HC hidden rows to aux_hist for all batch positions.
        self.ctx.dtod_async(
            self.aux_hist + (pos0 * hc_hidden * 2) as u64,
            cur,
            m * hc_hidden * 2,
        )?;
        // Final mixer reduce and lm_head batch.
        if let Some(g) = fin_graph {
            self.ctx.launch_graph(g)?;
        } else {
            self.batch_hc_mix(&self.mixer, cur, b.sample_hidden, false, m)?;
            self.batch_gemv_rows(b.sample_hidden, &self.lm_head, b.logits, m)?;
            let mut vocab_i = cfg.vocab_size as i32;
            let mut nblk_i = NBLK as i32;
            let mut m_i = m as i32;
            let val_ptr = b.argmax_buf;
            let idx_ptr = b.argmax_buf + (MAX_BATCH * NBLK * 4) as u64;
            let mut am_args = [
                (&b.logits as *const u64) as *mut c_void,
                (&val_ptr as *const u64) as *mut c_void,
                (&idx_ptr as *const u64) as *mut c_void,
                (&mut vocab_i as *mut i32) as *mut c_void,
                (&mut nblk_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ];
            self.launch(
                self.k.argmax_rows,
                (NBLK as u32, m as u32, 1),
                (256, 1, 1),
                0,
                &mut am_args,
            )?;
        }
        let total_am = MAX_BATCH * NBLK * 8;
        let out = unsafe { std::slice::from_raw_parts_mut(b.h_argmax, total_am) };
        self.ctx.dtoh_sync(out, b.argmax_buf)?;
        let vals_off = 0usize;
        let idxs_off = MAX_BATCH * NBLK * 4;
        let mut argmax = Vec::with_capacity(m);
        for mi in 0..m {
            let mut best_v = f32::NEG_INFINITY;
            let mut best = 0usize;
            for k in 0..NBLK {
                let vp = mi * NBLK + k;
                let v = f32::from_le_bytes([
                    out[vals_off + vp * 4],
                    out[vals_off + vp * 4 + 1],
                    out[vals_off + vp * 4 + 2],
                    out[vals_off + vp * 4 + 3],
                ]);
                let idx = i32::from_le_bytes([
                    out[idxs_off + vp * 4],
                    out[idxs_off + vp * 4 + 1],
                    out[idxs_off + vp * 4 + 2],
                    out[idxs_off + vp * 4 + 3],
                ]) as usize;
                if v > best_v || (v == best_v && idx < best) {
                    best_v = v;
                    best = idx;
                }
            }
            argmax.push(best as i32);
        }
        Ok(argmax)
    }

    pub(super) fn target_commit(&self, pos0: usize, accepted_rows: usize, accepted_tokens: &[i32]) -> Result<(), String> {
        let b = &self.batch;
        let cfg = &self.cfg;
        let hc_hidden = cfg.hc_hidden();
        let state_bytes = cfg.linear_num_value_heads * cfg.linear_key_head_dim * cfg.linear_value_head_dim * 4;
        let ab_n = cfg.linear_num_value_heads;
        let mut lin_ord = 0usize;
        for (li, layer) in self.layers.iter().enumerate() {
            if layer.kind != LayerKind::LinearAttention {
                continue;
            }
            let la = layer.linear.as_ref().ok_or("missing linear weights")?;
            let cache = self.linear_cache[li].as_ref().ok_or("missing linear cache")?;
            if accepted_rows >= 1 && accepted_rows <= SNAP_ROWS {
                let row = accepted_rows - 1;
                self.ctx.dtod_async(
                    cache.conv_state,
                    b.conv_snap + ((lin_ord * SNAP_ROWS + row) * 3 * 8192 * 2) as u64,
                    3 * 8192 * 2,
                )?;
                self.ctx.dtod_async(
                    cache.delta_state,
                    b.delta_snap + ((lin_ord * SNAP_ROWS + row) * state_bytes) as u64,
                    state_bytes,
                )?;
                lin_ord += 1;
                continue;
            }
            self.ctx.dtod_async(
                cache.conv_state,
                b.conv_backup + (lin_ord * 3 * 8192 * 2) as u64,
                3 * 8192 * 2,
            )?;
            self.ctx.dtod_async(
                cache.delta_state,
                b.delta_backup + (lin_ord * state_bytes) as u64,
                state_bytes,
            )?;
            let nv = cfg.linear_num_value_heads;
            let nk = cfg.linear_num_key_heads;
            let dim = cfg.linear_key_head_dim;
            for mi in 0..accepted_rows {
                let raw = b.replay_qkv + ((lin_ord * MAX_BATCH + mi) * 8192 * 2) as u64;
                let mut c_i = 8192i32;
                let mut conv_args = [
                    (&raw as *const u64) as *mut c_void,
                    (&la.conv_w as *const u64) as *mut c_void,
                    (&cache.conv_state as *const u64) as *mut c_void,
                    (&self.sc.lin_qkv as *const u64) as *mut c_void,
                    (&mut c_i as *mut i32) as *mut c_void,
                ];
                self.launch(self.k.gdn_conv_step, (32, 1, 1), (256, 1, 1), 0, &mut conv_args)?;
                let a_ptr = b.replay_a + ((lin_ord * MAX_BATCH + mi) * ab_n * 2) as u64;
                let b_ptr = b.replay_b + ((lin_ord * MAX_BATCH + mi) * ab_n * 2) as u64;
                let mut nk_i = nk as i32;
                let mut nv_i = nv as i32;
                let mut dim_i = dim as i32;
                let mut eps = cfg.rms_norm_eps;
                let mut step_args = [
                    (&self.sc.lin_qkv as *const u64) as *mut c_void,
                    (&a_ptr as *const u64) as *mut c_void,
                    (&b_ptr as *const u64) as *mut c_void,
                    (&la.a_log as *const u64) as *mut c_void,
                    (&la.dt_bias as *const u64) as *mut c_void,
                    (&self.sc.lin_z as *const u64) as *mut c_void,
                    (&la.norm_w as *const u64) as *mut c_void,
                    (&cache.delta_state as *const u64) as *mut c_void,
                    (&self.sc.lin_norm as *const u64) as *mut c_void,
                    (&mut nk_i as *mut i32) as *mut c_void,
                    (&mut nv_i as *mut i32) as *mut c_void,
                    (&mut dim_i as *mut i32) as *mut c_void,
                    (&mut eps as *mut f32) as *mut c_void,
                ];
                self.launch(self.k.gdn_step, (nv as u32, 1, 1), (dim as u32, 1, 1), 0, &mut step_args)?;
            }
            lin_ord += 1;
        }
        // Restore PLE state snapshot for accepted rows and token history.
        let mut ple_ord = 0usize;
        for (li, layer) in self.layers.iter().enumerate() {
            if layer.ple.is_none() {
                continue;
            }
            let state = self.ple_states[li].ok_or("missing ple state")?;
            let sbytes = 9 * hc_hidden * 2;
            let backup_base = b.ple_backup + (ple_ord * (MAX_BATCH + 1) * sbytes) as u64;
            self.ctx.dtod_async(
                state,
                backup_base + (accepted_rows * sbytes) as u64,
                sbytes,
            )?;
            ple_ord += 1;
        }
        let mut prev = *b.saved_prev.borrow();
        for &tok in accepted_tokens.iter().take(accepted_rows) {
            prev = [prev[1], tok];
        }
        *self.ple_prev.borrow_mut() = prev;
        self.pos.set(pos0 + accepted_rows);
        Ok(())
    }
}
