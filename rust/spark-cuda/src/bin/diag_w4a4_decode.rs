use std::ffi::c_void;

use spark_cuda::cuda::CuEvent;
use spark_cuda::model::{EPS, FFN, H, N_HEADS, NvMode, Q_DIM, SparkTargetEngine, VOCAB};

fn time_fn<F: FnMut() -> Result<(), String>>(
    tgt: &SparkTargetEngine,
    ev_s: CuEvent,
    ev_e: CuEvent,
    warm: usize,
    iters: usize,
    mut f: F,
) -> Result<f64, String> {
    let g = tgt.ctx.capture_graph(|| f())?;
    for _ in 0..warm {
        tgt.ctx.launch_graph(g)?;
    }
    tgt.ctx.sync()?;
    tgt.ctx.record_event(ev_s)?;
    for _ in 0..iters {
        tgt.ctx.launch_graph(g)?;
    }
    tgt.ctx.record_event(ev_e)?;
    tgt.ctx.sync()?;
    let ms = tgt.ctx.elapsed_ms(ev_s, ev_e)? as f64 / iters as f64;
    tgt.ctx.destroy_graph(g);
    Ok(ms)
}

fn read_f32(tgt: &SparkTargetEngine, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4];
    tgt.ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn read_bytes(tgt: &SparkTargetEngine, ptr: u64, n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; n];
    tgt.ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b)
}

fn max_abs(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max)
}

fn main() -> Result<(), String> {
    let tgt = SparkTargetEngine::load_nvfp4_mode(
        r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf",
        4096,
        NvMode::W4A4FastK64,
    )?;
    let nv = tgt.nv.as_ref().unwrap();
    let ev_s = tgt.ctx.create_event()?;
    let ev_e = tgt.ctx.create_event()?;
    let m_mod = tgt.module;

    let f_m7_sm = tgt.ctx.get_fn(m_mod, "nv_w4a4_m7_smem")?;
    let f_m8_sm = tgt.ctx.get_fn(m_mod, "nv_w4a4_m8_smem")?;
    let f_m7_r4 = tgt.ctx.get_fn(m_mod, "nv_w4a4_m7_smem_r4")?;
    let f_m8_r4 = tgt.ctx.get_fn(m_mod, "nv_w4a4_m8_smem_r4")?;
    let f_m8_4w = tgt.ctx.get_fn(m_mod, "nv_w4a4_m8_smem_4w")?;
    let f_gate_fast = tgt.ctx.get_fn(m_mod, "nv_gate_proj_sigmoid_q80_f32_fast")?;
    let f_aoq_fast = tgt.ctx.get_fn(m_mod, "nv_f32_to_nvfp4_soa_4096_fast")?;
    let f_ffn_p1 = tgt.ctx.get_fn(m_mod, "nv_fused_ffn_w4a4_m1_pass1")?;
    let f_geglu_p1 = tgt.ctx.get_fn(m_mod, "nv_geglu_f32_amax")?;
    let f_nv_amax = tgt.ctx.get_fn(m_mod, "nv_f32_to_nvfp4_with_amax")?;
    let f_res_clr = tgt.ctx.get_fn(m_mod, "nv_res_rmsnorm_nvfp4_fast_clr")?;

    println!("=== New Kernel Stats (regs, local_B, static_smem_B) ===");
    for (name, f) in [
        ("nv_w4a4_m7_smem (RPT=2,8w)", f_m7_sm),
        ("nv_w4a4_m8_smem (RPT=2,8w)", f_m8_sm),
        ("nv_w4a4_m7_smem_r4 (RPT=4,8w)", f_m7_r4),
        ("nv_w4a4_m8_smem_r4 (RPT=4,8w)", f_m8_r4),
        ("nv_w4a4_m8_smem_4w (RPT=4,4w)", f_m8_4w),
        ("nv_gate_proj_q80_f32_fast", f_gate_fast),
        ("nv_f32_to_nvfp4_soa_4096_fast", f_aoq_fast),
        ("nv_fused_ffn_w4a4_m1_pass1", f_ffn_p1),
        ("nv_geglu_f32_amax", f_geglu_p1),
        ("nv_f32_to_nvfp4_with_amax", f_nv_amax),
        ("nv_res_rmsnorm_nvfp4_fast_clr", f_res_clr),
    ] {
        let (r, l, s) = tgt.ctx.func_stats(f)?;
        println!("  {name:<32} regs={r:>3} local={l:>4}B smem={s:>5}B");
    }

    // Seed deterministic non-zero data for parity checks
    let d_amax = tgt.ctx.alloc(8 * 4)?;
    let d_ref_y = tgt.ctx.alloc(8 * FFN * 4)?;
    let d_ref_f4 = tgt.ctx.alloc(8 * (FFN / 2))?;
    let d_ref_e4 = tgt.ctx.alloc(8 * (FFN / 32) * 2)?;
    let d_ref_gs = tgt.ctx.alloc(8 * 4)?;
    let x_host: Vec<u8> = (0..(8 * H)).flat_map(|i| (((i * 37 % 200) as f32 - 100.0) * 0.015).to_le_bytes()).collect();
    tgt.ctx.htod_sync(tgt.d_x, &x_host)?;
    let ao_host: Vec<u8> = (0..(8 * Q_DIM)).flat_map(|i| (((i * 53 % 200) as f32 - 100.0) * 0.02).to_le_bytes()).collect();
    tgt.ctx.htod_sync(nv.d_ao_f32, &ao_host)?;
    let fg_host: Vec<u8> = (0..(8 * FFN)).flat_map(|i| (((i * 29 % 200) as f32 - 100.0) * 0.03).to_le_bytes()).collect();
    let fu_host: Vec<u8> = (0..(8 * FFN)).flat_map(|i| (((i * 19 % 200) as f32 - 100.0) * 0.03).to_le_bytes()).collect();
    tgt.ctx.htod_sync(tgt.d_fg, &fg_host)?;
    tgt.ctx.htod_sync(tgt.d_fu, &fu_host)?;

    let (mut h_i, mut ffn_i, mut qdim_i, mut nh_i, mut eps) = (H as i32, FFN as i32, Q_DIM as i32, N_HEADS as i32, EPS);
    let (mut use_ceil, mut use_wht, null_u64) = (1i32, 0i32, 0u64);
    let mut m8_i = 8i32;
    let lw0 = &tgt.layers[0];
    let nl0 = &nv.layers[0];

    println!("\n=== Parity Checks ===");
    // 1. res_rmsnorm_clr + quant
    tgt.ctx.launch(f_res_clr, (8, 1, 1), (512, 1, 1), 0, &mut [
        (&tgt.d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&lw0.attn_norm as *const u64) as *mut c_void, (&tgt.d_norm_f32 as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&mut h_i as *mut i32) as *mut c_void, (&mut m8_i as *mut i32) as *mut c_void,
        (&mut eps as *mut f32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
        (&mut use_wht as *mut i32) as *mut c_void,
    ])?;
    // 2. gate_proj_sigmoid_q80_f32_fast vs ref
    tgt.ctx.launch(nv.k.gate_proj_sigmoid_q80_f32, (4, 8, 1), (128, 1, 1), 0, &mut [
        (&lw0.attn_gate.ptr as *const u64) as *mut c_void, (&tgt.d_norm_f32 as *const u64) as *mut c_void,
        (&d_ref_y as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
        (&mut nh_i as *mut i32) as *mut c_void, (&mut m8_i as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.launch(f_gate_fast, (16, 8, 1), (256, 1, 1), 0, &mut [
        (&lw0.attn_gate.ptr as *const u64) as *mut c_void, (&tgt.d_norm_f32 as *const u64) as *mut c_void,
        (&tgt.d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
        (&mut nh_i as *mut i32) as *mut c_void, (&mut m8_i as *mut i32) as *mut c_void,
    ])?;
    println!("  gate_proj fast vs ref: max_abs={:.3e}", max_abs(&read_f32(&tgt, d_ref_y, 8 * 16)?, &read_f32(&tgt, tgt.d_gate, 8 * 16)?));

    // 3. f32_to_nvfp4_soa_4096_fast vs ref
    tgt.ctx.launch(nv.k.f32_to_nvfp4_soa_fast, (8, 1, 1), (512, 1, 1), 0, &mut [
        (&nv.d_ao_f32 as *const u64) as *mut c_void, (&d_ref_f4 as *const u64) as *mut c_void,
        (&d_ref_e4 as *const u64) as *mut c_void, (&d_ref_gs as *const u64) as *mut c_void,
        (&mut qdim_i as *mut i32) as *mut c_void, (&mut m8_i as *mut i32) as *mut c_void,
        (&mut use_ceil as *mut i32) as *mut c_void, (&mut use_wht as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.launch(f_aoq_fast, (8, 1, 1), (512, 1, 1), 0, &mut [
        (&nv.d_ao_f32 as *const u64) as *mut c_void, (&nv.d_xf4 as *const u64) as *mut c_void,
        (&nv.d_xe4 as *const u64) as *mut c_void, (&nv.d_xgs as *const u64) as *mut c_void,
        (&mut m8_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
    ])?;
    let f4_diff = read_bytes(&tgt, d_ref_f4, 8 * Q_DIM / 2)?.iter().zip(read_bytes(&tgt, nv.d_xf4, 8 * Q_DIM / 2)?).filter(|(a, b)| **a != *b).count();
    let e4_diff = read_bytes(&tgt, d_ref_e4, 8 * (Q_DIM / 32) * 2)?.iter().zip(read_bytes(&tgt, nv.d_xe4, 8 * (Q_DIM / 32) * 2)?).filter(|(a, b)| **a != *b).count();
    println!("  ao_quant 4096 fast vs ref: f4_diff={f4_diff} e4_diff={e4_diff} gs_diff={:.3e}", max_abs(&read_f32(&tgt, d_ref_gs, 8)?, &read_f32(&tgt, nv.d_xgs, 8)?));

    // 4. m8_smem variants vs nv_w4a4_m8 (on H=2560 -> fg)
    let mut n_fg = nl0.fg.n_out as i32;
    let mut k_fg = nl0.fg.k_in as i32;
    tgt.ctx.launch(f_res_clr, (8, 1, 1), (512, 1, 1), 0, &mut [
        (&tgt.d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&lw0.attn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&mut h_i as *mut i32) as *mut c_void, (&mut m8_i as *mut i32) as *mut c_void,
        (&mut eps as *mut f32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
        (&mut use_wht as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.launch(nv.k.w4a4_m8, ((nl0.fg.n_out as u32).div_ceil(16), 1, 1), (128, 1, 1), 0, &mut [
        (&nl0.fg.fp4_rm as *const u64) as *mut c_void, (&nl0.fg.e4_rm as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&d_ref_y as *const u64) as *mut c_void,
        (&mut n_fg as *mut i32) as *mut c_void, (&mut k_fg as *mut i32) as *mut c_void,
        (&nl0.fg.g_w as *const f32) as *mut c_void,
    ])?;
    let ref_fg = read_f32(&tgt, d_ref_y, 8 * FFN)?;
    for (name, f, blk, rpb) in [
        ("m8_smem (RPT=2,8w)", f_m8_sm, 256u32, 16u32),
        ("m8_smem_r4 (RPT=4,8w)", f_m8_r4, 256u32, 32u32),
        ("m8_smem_4w (RPT=4,4w)", f_m8_4w, 128u32, 16u32),
    ] {
        tgt.ctx.launch(f, ((nl0.fg.n_out as u32).div_ceil(rpb), 1, 1), (blk, 1, 1), 0, &mut [
            (&nl0.fg.fp4_rm as *const u64) as *mut c_void, (&nl0.fg.e4_rm as *const u64) as *mut c_void,
            (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
            (&nv.d_xgs as *const u64) as *mut c_void, (&tgt.d_fg as *const u64) as *mut c_void,
            (&mut n_fg as *mut i32) as *mut c_void, (&mut k_fg as *mut i32) as *mut c_void,
            (&nl0.fg.g_w as *const f32) as *mut c_void,
        ])?;
        println!("  {name:<24} vs m8: max_abs={:.3e}", max_abs(&ref_fg, &read_f32(&tgt, tgt.d_fg, 8 * FFN)?));
    }

    // 5. geglu_f32_amax + f32_to_nvfp4_with_amax vs geglu_nvfp4_fast
    tgt.ctx.htod_sync(tgt.d_fg, &fg_host)?;
    tgt.ctx.htod_sync(tgt.d_fu, &fu_host)?;
    tgt.ctx.launch(nv.k.geglu_nvfp4_fast, (8, 1, 1), (512, 1, 1), (FFN * 4) as u32, &mut [
        (&tgt.d_fg as *const u64) as *mut c_void, (&tgt.d_fu as *const u64) as *mut c_void,
        (&d_ref_f4 as *const u64) as *mut c_void, (&d_ref_e4 as *const u64) as *mut c_void,
        (&d_ref_gs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
        (&mut m8_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
        (&mut use_wht as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.zero_async(d_amax, 32)?;
    tgt.ctx.launch(f_geglu_p1, ((FFN as u32).div_ceil(256), 8, 1), (256, 1, 1), 0, &mut [
        (&tgt.d_fg as *const u64) as *mut c_void, (&tgt.d_fu as *const u64) as *mut c_void,
        (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&mut ffn_i as *mut i32) as *mut c_void, (&mut m8_i as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.launch(f_nv_amax, (((FFN / 32) as u32).div_ceil(8), 8, 1), (256, 1, 1), 0, &mut [
        (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
        (&mut m8_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
    ])?;
    let gf4_diff = read_bytes(&tgt, d_ref_f4, 8 * FFN / 2)?.iter().zip(read_bytes(&tgt, nv.d_xf4, 8 * FFN / 2)?).filter(|(a, b)| **a != *b).count();
    let ge4_diff = read_bytes(&tgt, d_ref_e4, 8 * (FFN / 32) * 2)?.iter().zip(read_bytes(&tgt, nv.d_xe4, 8 * (FFN / 32) * 2)?).filter(|(a, b)| **a != *b).count();
    println!("  geglu 2-pass vs ref: f4_diff={gf4_diff} e4_diff={ge4_diff} gs_diff={:.3e}", max_abs(&read_f32(&tgt, d_ref_gs, 8)?, &read_f32(&tgt, nv.d_xgs, 8)?));

    // 6. fused_ffn_w4a4_m1_pass1 + nv_f32_to_nvfp4_with_amax vs unfused
    let mut one_i = 1i32;
    tgt.ctx.launch(f_res_clr, (1, 1, 1), (512, 1, 1), 0, &mut [
        (&tgt.d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&lw0.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&mut h_i as *mut i32) as *mut c_void, (&mut one_i as *mut i32) as *mut c_void,
        (&mut eps as *mut f32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
        (&mut use_wht as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.launch(nv.k.w4a4_m1, ((FFN as u32).div_ceil(16), 1, 1), (128, 1, 1), 0, &mut [
        (&nl0.fg.fp4_rm as *const u64) as *mut c_void, (&nl0.fg.e4_rm as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&tgt.d_fg as *const u64) as *mut c_void,
        (&mut ffn_i as *mut i32) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
        (&nl0.fg.g_w as *const f32) as *mut c_void,
    ])?;
    tgt.ctx.launch(nv.k.w4a4_m1, ((FFN as u32).div_ceil(16), 1, 1), (128, 1, 1), 0, &mut [
        (&nl0.fu.fp4_rm as *const u64) as *mut c_void, (&nl0.fu.e4_rm as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&tgt.d_fu as *const u64) as *mut c_void,
        (&mut ffn_i as *mut i32) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
        (&nl0.fu.g_w as *const f32) as *mut c_void,
    ])?;
    tgt.ctx.launch(nv.k.geglu_nvfp4_fast, (1, 1, 1), (512, 1, 1), (FFN * 4) as u32, &mut [
        (&tgt.d_fg as *const u64) as *mut c_void, (&tgt.d_fu as *const u64) as *mut c_void,
        (&d_ref_f4 as *const u64) as *mut c_void, (&d_ref_e4 as *const u64) as *mut c_void,
        (&d_ref_gs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
        (&mut one_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
        (&mut use_wht as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.zero_async(d_amax, 4)?;
    tgt.ctx.launch(f_ffn_p1, ((FFN as u32).div_ceil(32), 1, 1), (256, 1, 1), 0, &mut [
        (&nl0.fg.fp4_rm as *const u64) as *mut c_void, (&nl0.fg.e4_rm as *const u64) as *mut c_void, (&nl0.fg.g_w as *const f32) as *mut c_void,
        (&nl0.fu.fp4_rm as *const u64) as *mut c_void, (&nl0.fu.e4_rm as *const u64) as *mut c_void, (&nl0.fu.g_w as *const f32) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void, (&nv.d_xgs as *const u64) as *mut c_void,
        (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&mut ffn_i as *mut i32) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
    ])?;
    tgt.ctx.launch(f_nv_amax, (((FFN / 32) as u32).div_ceil(8), 1, 1), (256, 1, 1), 0, &mut [
        (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
        (&mut one_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
    ])?;
    let ff4_diff = read_bytes(&tgt, d_ref_f4, FFN / 2)?.iter().zip(read_bytes(&tgt, nv.d_xf4, FFN / 2)?).filter(|(a, b)| **a != *b).count();
    let fe4_diff = read_bytes(&tgt, d_ref_e4, (FFN / 32) * 2)?.iter().zip(read_bytes(&tgt, nv.d_xe4, (FFN / 32) * 2)?).filter(|(a, b)| **a != *b).count();
    println!("  fused_ffn_m1 vs ref: f4_diff={ff4_diff} e4_diff={fe4_diff} gs_diff={:.3e}", max_abs(&read_f32(&tgt, d_ref_gs, 1)?, &read_f32(&tgt, nv.d_xgs, 1)?));

    println!("\n=== 36-Layer Speed Comparison ===");
    for m in [1usize, 8usize] {
        let mut m_i = m as i32;
        let t_gate_old = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for li in 0..36 { tgt.ctx.launch(nv.k.gate_proj_sigmoid_q80_f32, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&tgt.layers[li].attn_gate.ptr as *const u64) as *mut c_void, (&tgt.d_norm_f32 as *const u64) as *mut c_void,
                (&tgt.d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?; } Ok(())
        })?;
        let t_gate_new = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for li in 0..36 { tgt.ctx.launch(f_gate_fast, (16, m as u32, 1), (256, 1, 1), 0, &mut [
                (&tgt.layers[li].attn_gate.ptr as *const u64) as *mut c_void, (&tgt.d_norm_f32 as *const u64) as *mut c_void,
                (&tgt.d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?; } Ok(())
        })?;
        let t_aoq_old = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for _ in 0..36 { tgt.ctx.launch(nv.k.f32_to_nvfp4_soa_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&nv.d_ao_f32 as *const u64) as *mut c_void, (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void, (&nv.d_xgs as *const u64) as *mut c_void,
                (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                (&mut use_ceil as *mut i32) as *mut c_void, (&mut use_wht as *mut i32) as *mut c_void,
            ])?; } Ok(())
        })?;
        let t_aoq_new = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for _ in 0..36 { tgt.ctx.launch(f_aoq_fast, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
                (&nv.d_ao_f32 as *const u64) as *mut c_void, (&nv.d_xf4 as *const u64) as *mut c_void,
                (&nv.d_xe4 as *const u64) as *mut c_void, (&nv.d_xgs as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
            ])?; } Ok(())
        })?;
        let t_geglu_old = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for _ in 0..36 { tgt.ctx.launch(nv.k.geglu_nvfp4_fast, (m as u32, 1, 1), (512, 1, 1), (FFN * 4) as u32, &mut [
                (&tgt.d_fg as *const u64) as *mut c_void, (&tgt.d_fu as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?; } Ok(())
        })?;
        let t_geglu_new = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for _ in 0..36 {
                tgt.ctx.launch(f_geglu_p1, ((FFN as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&tgt.d_fg as *const u64) as *mut c_void, (&tgt.d_fu as *const u64) as *mut c_void,
                    (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                tgt.ctx.launch(f_nv_amax, (((FFN / 32) as u32).div_ceil(8), m as u32, 1), (256, 1, 1), 0, &mut [
                    (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
                ])?;
            } Ok(())
        })?;
        println!("  [M={m}] gate_proj: {t_gate_old:.4} -> {t_gate_new:.4} ms ({:.2}x)", t_gate_old / t_gate_new);
        println!("  [M={m}] ao_quant:  {t_aoq_old:.4} -> {t_aoq_new:.4} ms ({:.2}x)", t_aoq_old / t_aoq_new);
        println!("  [M={m}] geglu:     {t_geglu_old:.4} -> {t_geglu_new:.4} ms ({:.2}x)", t_geglu_old / t_geglu_new);
    }

    // M=1 FFN fused vs unfused
    let t_ffn_old = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
        for li in 0..36 {
            let nl = &nv.layers[li];
            for (t, y) in [(&nl.fg, tgt.d_fg), (&nl.fu, tgt.d_fu)] {
                let (mut ni, mut ki) = (t.n_out as i32, t.k_in as i32);
                tgt.ctx.launch(nv.k.w4a4_m1, ((t.n_out as u32).div_ceil(16), 1, 1), (128, 1, 1), 0, &mut [
                    (&t.fp4_rm as *const u64) as *mut c_void, (&t.e4_rm as *const u64) as *mut c_void,
                    (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                    (&nv.d_xgs as *const u64) as *mut c_void, (&y as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                    (&t.g_w as *const f32) as *mut c_void,
                ])?;
            }
            tgt.ctx.launch(nv.k.geglu_nvfp4_fast, (1, 1, 1), (512, 1, 1), (FFN * 4) as u32, &mut [
                (&tgt.d_fg as *const u64) as *mut c_void, (&tgt.d_fu as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
                (&mut use_wht as *mut i32) as *mut c_void,
            ])?;
        } Ok(())
    })?;
    let t_ffn_new = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
        for li in 0..36 {
            let nl = &nv.layers[li];
            tgt.ctx.launch(f_ffn_p1, ((FFN as u32).div_ceil(32), 1, 1), (256, 1, 1), 0, &mut [
                (&nl.fg.fp4_rm as *const u64) as *mut c_void, (&nl.fg.e4_rm as *const u64) as *mut c_void, (&nl.fg.g_w as *const f32) as *mut c_void,
                (&nl.fu.fp4_rm as *const u64) as *mut c_void, (&nl.fu.e4_rm as *const u64) as *mut c_void, (&nl.fu.g_w as *const f32) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void, (&nv.d_xgs as *const u64) as *mut c_void,
                (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
                (&mut ffn_i as *mut i32) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
            ])?;
            tgt.ctx.launch(f_nv_amax, (((FFN / 32) as u32).div_ceil(8), 1, 1), (256, 1, 1), 0, &mut [
                (&tgt.d_fg as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
                (&mut one_i as *mut i32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
            ])?;
        } Ok(())
    })?;
    println!("  [M=1] FFN fg+fu+geglu: {t_ffn_old:.4} -> {t_ffn_new:.4} ms ({:.2}x | saved {:.4} ms)", t_ffn_old / t_ffn_new, t_ffn_old - t_ffn_new);

    // M=8 36L GEMM + M=7 lm_head
    for (name, f, blk, rpb) in [
        ("nv_w4a4_m8 (old)", nv.k.w4a4_m8, 128u32, 16u32),
        ("nv_w4a4_m8_smem (RPT=2,8w)", f_m8_sm, 256u32, 16u32),
        ("nv_w4a4_m8_smem_r4 (RPT=4,8w)", f_m8_r4, 256u32, 32u32),
        ("nv_w4a4_m8_smem_4w (RPT=4,4w)", f_m8_4w, 128u32, 16u32),
    ] {
        let t_g = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for li in 0..36 {
                let nl = &nv.layers[li];
                for (t, y) in [(&nl.qkv, tgt.d_qkv), (&nl.ao, tgt.d_ao), (&nl.fg, tgt.d_fg), (&nl.fu, tgt.d_fu), (&nl.fd, tgt.d_fd)] {
                    let (mut ni, mut ki) = (t.n_out as i32, t.k_in as i32);
                    tgt.ctx.launch(f, ((t.n_out as u32).div_ceil(rpb), 1, 1), (blk, 1, 1), 0, &mut [
                        (&t.fp4_rm as *const u64) as *mut c_void, (&t.e4_rm as *const u64) as *mut c_void,
                        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                        (&nv.d_xgs as *const u64) as *mut c_void, (&y as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                        (&t.g_w as *const f32) as *mut c_void,
                    ])?;
                }
            } Ok(())
        })?;
        println!("  [M=8] 36L GEMM {name:<30} {t_g:.4} ms");
    }
    println!("\n=== [M=8] Tensor Core m16n8k16 W4xA4 (TRUE NVFP4xNVFP4!) ===");
    tgt.ctx.launch(f_res_clr, (8, 1, 1), (512, 1, 1), 0, &mut [
        (&tgt.d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&lw0.attn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
        (&nv.d_xgs as *const u64) as *mut c_void, (&d_amax as *const u64) as *mut c_void,
        (&mut h_i as *mut i32) as *mut c_void, (&mut m8_i as *mut i32) as *mut c_void,
        (&mut eps as *mut f32) as *mut c_void, (&mut use_ceil as *mut i32) as *mut c_void,
        (&mut use_wht as *mut i32) as *mut c_void,
    ])?;
    for (name, sym, blk, rpb) in [
        ("nv_w4a4_m8_mma_2w", "nv_w4a4_m8_mma_2w", 64u32, 16u32),
        ("nv_w4a4_m8_mma_4w", "nv_w4a4_m8_mma_4w", 128u32, 16u32),
        ("nv_w4a4_m8_mma_8w", "nv_w4a4_m8_mma_8w", 256u32, 16u32),
        ("nv_w4a4_m8_mma_16w", "nv_w4a4_m8_mma_16w", 512u32, 16u32),
        ("nv_w4a4_m1_mma_8w", "nv_w4a4_m1_mma_8w", 256u32, 16u32),
        ("nv_w4a4_m8_mma_1w4", "nv_w4a4_m8_mma_1w4", 128u32, 64u32),
        ("nv_w4a4_m8_mma_1w8", "nv_w4a4_m8_mma_1w8", 256u32, 128u32),
    ] {
        let f = tgt.ctx.get_fn(m_mod, sym)?;
        let (r, l, s) = tgt.ctx.func_stats(f)?;
        tgt.ctx.launch(f, ((nl0.fg.n_out as u32).div_ceil(rpb), 1, 1), (blk, 1, 1), 0, &mut [
            (&nl0.fg.mma_qs as *const u64) as *mut c_void, (&nl0.fg.mma_e4 as *const u64) as *mut c_void,
            (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
            (&nv.d_xgs as *const u64) as *mut c_void, (&tgt.d_fg as *const u64) as *mut c_void,
            (&mut n_fg as *mut i32) as *mut c_void, (&mut k_fg as *mut i32) as *mut c_void,
            (&nl0.fg.g_w as *const f32) as *mut c_void,
        ])?;
        let ma = max_abs(&ref_fg, &read_f32(&tgt, tgt.d_fg, 8 * FFN)?);
        let t_g = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            for li in 0..36 {
                let nl = &nv.layers[li];
                for (t, y) in [(&nl.qkv, tgt.d_qkv), (&nl.ao, tgt.d_ao), (&nl.fg, tgt.d_fg), (&nl.fu, tgt.d_fu), (&nl.fd, tgt.d_fd)] {
                    let (mut ni, mut ki) = (t.n_out as i32, t.k_in as i32);
                    tgt.ctx.launch(f, ((t.n_out as u32).div_ceil(rpb), 1, 1), (blk, 1, 1), 0, &mut [
                        (&t.mma_qs as *const u64) as *mut c_void, (&t.mma_e4 as *const u64) as *mut c_void,
                        (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                        (&nv.d_xgs as *const u64) as *mut c_void, (&y as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                        (&t.g_w as *const f32) as *mut c_void,
                    ])?;
                }
            } Ok(())
        })?;
        println!("  [M=8] 36L MMA {name:<22} regs={r:>3} loc={l:>2}B smem={s:>4}B | max_abs={ma:.3e} | {t_g:.4} ms");
    }
    for (name, f, blk, rpb) in [
        ("nv_w4a4_m7 (old)", nv.k.w4a4_m7, 128u32, 16u32),
        ("nv_w4a4_m7_smem (RPT=2,8w)", f_m7_sm, 256u32, 16u32),
        ("nv_w4a4_m7_smem_r4 (RPT=4,8w)", f_m7_r4, 256u32, 32u32),
    ] {
        let mut v_i = VOCAB as i32;
        let mut k_h = H as i32;
        let t_lm = time_fn(&tgt, ev_s, ev_e, 5, 30, || {
            tgt.ctx.launch(f, ((VOCAB as u32).div_ceil(rpb), 1, 1), (blk, 1, 1), 0, &mut [
                (&nv.embd.fp4_rm as *const u64) as *mut c_void, (&nv.embd.e4_rm as *const u64) as *mut c_void,
                (&nv.d_xf4 as *const u64) as *mut c_void, (&nv.d_xe4 as *const u64) as *mut c_void,
                (&nv.d_xgs as *const u64) as *mut c_void, (&tgt.d_logits as *const u64) as *mut c_void,
                (&mut v_i as *mut i32) as *mut c_void, (&mut k_h as *mut i32) as *mut c_void,
                (&nv.embd.g_w as *const f32) as *mut c_void,
            ])
        })?;
        println!("  [M=7] lm_head  {name:<30} {t_lm:.4} ms");
    }

    for p in [d_amax, d_ref_y, d_ref_f4, d_ref_e4, d_ref_gs] { tgt.ctx.free(p); }
    tgt.ctx.destroy_event(ev_s);
    tgt.ctx.destroy_event(ev_e);
    Ok(())
}
