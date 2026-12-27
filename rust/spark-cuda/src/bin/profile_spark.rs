use std::ffi::c_void;
use spark_cuda::model::{
    SparkTargetEngine, H, FFN, N_HEADS, SLIDING_WINDOW, EPS, VOCAB,
};

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let ev_s = eng.ctx.create_event()?;
    let ev_e = eng.ctx.create_event()?;

    for m in [1usize, 8usize] {
        eng.clear_kv()?;
        eng.set_pos(0)?;
        let ids: Vec<i32> = (0..m as i32).collect();
        eng.embed_tokens(&ids)?;
        // Also populate 128 KV tokens for realistic decode timing
        let lw = &eng.layers[0];
        let mut h_i = H as i32;
        let mut ffn_i = FFN as i32;
        let mut nh_i = N_HEADS as i32;
        let mut m_i = m as i32;
        let mut eps = EPS;
        let mut mh_i = (m * H) as i32;
        let mut win_i = SLIDING_WINDOW as i32;
        let mut cap_i = lw.cache_cap as i32;
        let mut sl_i = 1i32;
        let mut rdim_i = lw.rope_dim;
        let mut rtheta = lw.rope_theta;
        let null_f32: u64 = 0;

        let time_op = |name: &str, iters: usize, f: &mut dyn FnMut() -> Result<(), String>| -> Result<f64, String> {
            for _ in 0..5 { f()?; }
            eng.ctx.sync()?;
            eng.ctx.record_event(ev_s)?;
            for _ in 0..iters { f()?; }
            eng.ctx.record_event(ev_e)?;
            eng.ctx.sync()?;
            let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / iters as f64;
            let mult = if name.starts_with("lm_head") || name.starts_with("argmax") { 1.0 } else { 36.0 };
            println!("  {name:22}: {ms:.4} ms  (x{mult:2.0} = {:6.3} ms)", ms * mult);
            Ok(ms * mult)
        };

        println!("\n=== M={m} per-op breakdown (36 layers + lm_head) ===");
        let mut sum = 0.0;
        eng.set_pos(64)?;
        sum += time_op("rmsnorm_q8_1 (x2=72)", 50, &mut || {
            eng.ctx.launch(eng.k.rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_x as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void,
                (&null_f32 as *const u64) as *mut c_void, (&eng.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            eng.ctx.launch(eng.k.rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_x as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void,
                (&null_f32 as *const u64) as *mut c_void, (&eng.d_xq8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])
        })?;
        sum += time_op("qkv_gemm (Q6_K)", 50, &mut || {
            let (fn_, rpw) = if m == 1 { (eng.k.q6k_m1, 2u32) } else { (eng.k.q6k_m8, 1u32) };
            let mut n = lw.attn_qkv.n_out as i32; let mut k = lw.attn_qkv.k_in as i32;
            eng.ctx.launch(fn_, ((n as u32).div_ceil(4 * rpw), 1, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_qkv.ptr as *const u64) as *mut c_void, (&eng.d_xq8 as *const u64) as *mut c_void,
                (&eng.d_qkv as *const u64) as *mut c_void, (&mut n as *mut i32) as *mut c_void,
                (&mut k as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("gate_bf16", 50, &mut || {
            eng.ctx.launch(eng.k.gate_proj_sigmoid_bf16, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_gate.ptr as *const u64) as *mut c_void, (&eng.d_ao as *const u64) as *mut c_void,
                (&eng.d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("rope_kv_write", 50, &mut || {
            eng.ctx.launch(eng.k.rope_kv_write_f16, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&eng.d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&eng.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void,
                (&mut rtheta as *mut f32) as *mut c_void,
            ])
        })?;
        sum += time_op("attn_gqa_pos64", 50, &mut || {
            eng.ctx.launch(eng.k.attn_gqa_gated_quant_q8_1, (N_HEADS as u32, m as u32, 1), (256, 1, 1), 0, &mut [
                (&eng.d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&eng.d_gate as *const u64) as *mut c_void,
                (&eng.d_ao_q8 as *const u64) as *mut c_void, (&eng.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("attn_out (Q8_0)", 50, &mut || {
            let (fn_, rpw) = if m == 1 { (eng.k.q80_m1, 2u32) } else { (eng.k.q80_m8, 1u32) };
            let mut n = lw.attn_out.n_out as i32; let mut k = lw.attn_out.k_in as i32;
            eng.ctx.launch(fn_, ((n as u32).div_ceil(4 * rpw), 1, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_out.ptr as *const u64) as *mut c_void, (&eng.d_ao_q8 as *const u64) as *mut c_void,
                (&eng.d_ao as *const u64) as *mut c_void, (&mut n as *mut i32) as *mut c_void,
                (&mut k as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("ffn_gate (Q4_K)", 50, &mut || {
            let (fn_, rpw) = if m == 1 { (eng.k.q4k_m1, 2u32) } else { (eng.k.q4k_m8, 1u32) };
            let mut n = lw.ffn_gate.n_out as i32; let mut k = lw.ffn_gate.k_in as i32;
            eng.ctx.launch(fn_, ((n as u32).div_ceil(4 * rpw), 1, 1), (128, 1, 1), 0, &mut [
                (&lw.ffn_gate.ptr as *const u64) as *mut c_void, (&eng.d_xq8 as *const u64) as *mut c_void,
                (&eng.d_fg as *const u64) as *mut c_void, (&mut n as *mut i32) as *mut c_void,
                (&mut k as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("ffn_up   (Q4_K)", 50, &mut || {
            let (fn_, rpw) = if m == 1 { (eng.k.q4k_m1, 2u32) } else { (eng.k.q4k_m8, 1u32) };
            let mut n = lw.ffn_up.n_out as i32; let mut k = lw.ffn_up.k_in as i32;
            eng.ctx.launch(fn_, ((n as u32).div_ceil(4 * rpw), 1, 1), (128, 1, 1), 0, &mut [
                (&lw.ffn_up.ptr as *const u64) as *mut c_void, (&eng.d_xq8 as *const u64) as *mut c_void,
                (&eng.d_fu as *const u64) as *mut c_void, (&mut n as *mut i32) as *mut c_void,
                (&mut k as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("geglu_q8_1", 50, &mut || {
            eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                (&eng.d_fg as *const u64) as *mut c_void, (&eng.d_fu as *const u64) as *mut c_void,
                (&eng.d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("ffn_down (Q4_K)", 50, &mut || {
            let (fn_, rpw) = if m == 1 { (eng.k.q4k_m1, 2u32) } else { (eng.k.q4k_m8, 1u32) };
            let mut n = lw.ffn_down.n_out as i32; let mut k = lw.ffn_down.k_in as i32;
            eng.ctx.launch(fn_, ((n as u32).div_ceil(4 * rpw), 1, 1), (128, 1, 1), 0, &mut [
                (&lw.ffn_down.ptr as *const u64) as *mut c_void, (&eng.d_fq8 as *const u64) as *mut c_void,
                (&eng.d_fd as *const u64) as *mut c_void, (&mut n as *mut i32) as *mut c_void,
                (&mut k as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("res_add (x2=72)", 50, &mut || {
            eng.ctx.launch(eng.k.residual_add_f32, (((m * H) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_x as *const u64) as *mut c_void, (&eng.d_ao as *const u64) as *mut c_void, (&mut mh_i as *mut i32) as *mut c_void,
            ])?;
            eng.ctx.launch(eng.k.residual_add_f32, (((m * H) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_x as *const u64) as *mut c_void, (&eng.d_fd as *const u64) as *mut c_void, (&mut mh_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("lm_head (Q8_0, x1)", 20, &mut || {
            let (fn_, rpw) = if m == 1 { (eng.k.q80_m1, 2u32) } else { (eng.k.q80_m8, 1u32) };
            let mut n = VOCAB as i32; let mut k = H as i32;
            eng.ctx.launch(fn_, ((n as u32).div_ceil(4 * rpw), 1, 1), (128, 1, 1), 0, &mut [
                (&eng.output_weight.ptr as *const u64) as *mut c_void, (&eng.d_xq8 as *const u64) as *mut c_void,
                (&eng.d_logits as *const u64) as *mut c_void, (&mut n as *mut i32) as *mut c_void,
                (&mut k as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        sum += time_op("argmax (x1)", 50, &mut || {
            let mut v_i = VOCAB as i32; let mut np = 256i32;
            eng.ctx.launch(eng.k.argmax_s1, (256, m as u32, 1), (256, 1, 1), 0, &mut [
                (&eng.d_logits as *const u64) as *mut c_void, (&eng.d_part_val as *const u64) as *mut c_void,
                (&eng.d_part_idx as *const u64) as *mut c_void, (&mut v_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            eng.ctx.launch(eng.k.argmax_s2, (m as u32, 1, 1), (32, 1, 1), 0, &mut [
                (&eng.d_part_val as *const u64) as *mut c_void, (&eng.d_part_idx as *const u64) as *mut c_void,
                (&eng.d_out_tok as *const u64) as *mut c_void, (&mut np as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])
        })?;
        println!("  TOTAL (L2-warm sum)   : {sum:.3} ms");
    }

    eng.ctx.destroy_event(ev_s);
    eng.ctx.destroy_event(ev_e);
    Ok(())
}
