use std::ffi::c_void;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{EPS, FFN, H, N_HEADS, N_LAYERS, SLIDING_WINDOW, SparkTargetEngine};

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let m = 256usize;
    let ids: Vec<i32> = (0..m).map(|i| (i * 13 + 7) as i32).collect();
    let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();

    let (mut t_emb, mut t_norm, mut t_qkv_q4, mut t_qkv_q6, mut t_gate, mut t_rope, mut t_attn, mut t_out_q8) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut t_fnorm, mut t_ffngu, mut t_geglu, mut t_fd_q4, mut t_fd_q6) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut evs = Vec::new();
    for _ in 0..2 { evs.push(eng.ctx.create_event()?); }
    let time = |ctx: &CudaContext, f: &mut dyn FnMut() -> Result<(), String>| -> Result<f64, String> {
        ctx.record_event(evs[0])?; f()?; ctx.record_event(evs[1])?; ctx.sync()?;
        Ok(ctx.elapsed_ms(evs[0], evs[1])? as f64)
    };

    // Warmup
    eng.clear_kv()?; eng.set_pos(0)?;
    eng.forward_prefill_with_loras(&ids, 0, false, true, &[])?;
    eng.ctx.sync()?;

    let runs = 5;
    for _ in 0..runs {
        eng.clear_kv()?; eng.set_pos(0)?;
        eng.ctx.htod_async(eng.d_p_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0;
        t_emb += time(&eng.ctx, &mut || eng.ctx.launch(eng.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&eng.token_embd as *const u64) as *mut c_void, (&eng.d_p_ids as *const u64) as *mut c_void,
            (&eng.d_p_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ]))?;
        let mut prev_res: u64 = 0;
        for lw in &eng.layers {
            t_norm += time(&eng.ctx, &mut || eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ]))?;
            let dt = time(&eng.ctx, &mut || {
                let grid = ((m as u32).div_ceil(32), (lw.attn_qkv.n_out / 16) as u32, 1);
                let (mut ni, mut ki) = (lw.attn_qkv.n_out as i32, lw.attn_qkv.k_in as i32);
                let kf = if lw.attn_qkv.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, grid, (128, 1, 1), 0, &mut [
                    (&lw.attn_qkv.mma_qs as *const u64) as *mut c_void, (&lw.attn_qkv.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&eng.d_p_qkv as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])
            })?;
            if lw.attn_qkv.ggml_type == GgmlType::Q4K { t_qkv_q4 += dt; } else { t_qkv_q6 += dt; }
            t_gate += time(&eng.ctx, &mut || eng.ctx.launch(eng.k.gate_proj_sigmoid_bf16, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_gate.ptr as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ]))?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            t_rope += time(&eng.ctx, &mut || eng.ctx.launch(eng.k.rope_kv_write_f16, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&eng.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void,
            ]))?;
            t_attn += time(&eng.ctx, &mut || eng.ctx.launch(eng.k.attn_gqa_gated_quant_q8_1, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&eng.d_p_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&eng.d_p_gate as *const u64) as *mut c_void,
                (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
            ]))?;
            t_out_q8 += time(&eng.ctx, &mut || {
                let grid = ((m as u32).div_ceil(32), (lw.attn_out.n_out / 16) as u32, 1);
                let (mut ni, mut ki) = (lw.attn_out.n_out as i32, lw.attn_out.k_in as i32);
                eng.ctx.launch(eng.k.q80_batch_mma, grid, (128, 1, 1), 0, &mut [
                    (&lw.attn_out.mma_qs as *const u64) as *mut c_void, (&lw.attn_out.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])
            })?;
            t_fnorm += time(&eng.ctx, &mut || eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ]))?;
            t_ffngu += time(&eng.ctx, &mut || {
                let (mut ni, mut ki) = (lw.ffn_gate.n_out as i32, lw.ffn_gate.k_in as i32);
                let g1 = ((m as u32).div_ceil(32), (lw.ffn_gate.n_out / 16) as u32, 1);
                eng.ctx.launch(eng.k.q4k_batch_mma, g1, (128, 1, 1), 0, &mut [
                    (&lw.ffn_gate.mma_qs as *const u64) as *mut c_void, (&lw.ffn_gate.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&eng.d_p_fg as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                eng.ctx.launch(eng.k.q4k_batch_mma, g1, (128, 1, 1), 0, &mut [
                    (&lw.ffn_up.mma_qs as *const u64) as *mut c_void, (&lw.ffn_up.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])
            })?;
            t_geglu += time(&eng.ctx, &mut || eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                (&eng.d_p_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ]))?;
            let df = time(&eng.ctx, &mut || {
                let (mut ni, mut ki) = (lw.ffn_down.n_out as i32, lw.ffn_down.k_in as i32);
                let g2 = ((m as u32).div_ceil(32), (lw.ffn_down.n_out / 16) as u32, 1);
                let kf = if lw.ffn_down.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, g2, (128, 1, 1), 0, &mut [
                    (&lw.ffn_down.mma_qs as *const u64) as *mut c_void, (&lw.ffn_down.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void, (&eng.d_p_fd as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])
            })?;
            if lw.ffn_down.ggml_type == GgmlType::Q4K { t_fd_q4 += df; } else { t_fd_q6 += df; }
            prev_res = eng.d_p_fd;
        }
    }
    let r = runs as f64;
    let total = (t_emb+t_norm+t_qkv_q4+t_qkv_q6+t_gate+t_rope+t_attn+t_out_q8+t_fnorm+t_ffngu+t_geglu+t_fd_q4+t_fd_q6) / r;
    println!("=== Spark-X2.6-4B-Q4_K_M pp256 Operator Breakdown (36 layers, excl lm_head) ===");
    for (name, v) in [
        ("embd_lookup_bf16", t_emb), ("attn_norm+q8_1", t_norm),
        ("attn_qkv Q4_K (18)", t_qkv_q4), ("attn_qkv Q6_K (18)", t_qkv_q6),
        ("attn_gate BF16 (36)", t_gate), ("rope_kv_write (36)", t_rope),
        ("attn_gqa_gated (36)", t_attn), ("attn_out Q8_0 (36)", t_out_q8),
        ("ffn_norm+q8_1 (36)", t_fnorm), ("ffn_gate+up Q4_K (72)", t_ffngu),
        ("geglu+q8_1 (36)", t_geglu), ("ffn_down Q4_K (18)", t_fd_q4), ("ffn_down Q6_K (18)", t_fd_q6),
    ] {
        let ms = v / r;
        println!("  {:24}: {:6.2} ms ({:5.1}%)", name, ms, ms / total * 100.0);
    }
    println!("  {:24}: {:6.2} ms (100.0%)", "SUM", total);
    println!("Shapes: qkv=[{},{}], gate=[{},{}], out=[{},{}], fg=[{},{}], fd=[{},{}]",
        eng.layers[0].attn_qkv.n_out, eng.layers[0].attn_qkv.k_in,
        eng.layers[0].attn_gate.n_out, eng.layers[0].attn_gate.k_in,
        eng.layers[0].attn_out.n_out, eng.layers[0].attn_out.k_in,
        eng.layers[0].ffn_gate.n_out, eng.layers[0].ffn_gate.k_in,
        eng.layers[0].ffn_down.n_out, eng.layers[0].ffn_down.k_in);
    Ok(())
}
