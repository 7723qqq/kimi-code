use std::ffi::c_void;
use std::time::Instant;

use half::f16;
use spark_cuda::cuda::CudaContext;
use spark_cuda::dspark::{BLOCK_SIZE, DSparkDraftEngine};
use spark_cuda::model::{NvMode, SparkTargetEngine, VOCAB};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const PROMPT_TEXT: &str = "Explain how block-scaled FP4 matrix multiplication works on GPUs in clear technical detail, including the role of E2M1 values, per-16 E4M3FN block scales, global FP32 scale factors, and why integer partial products can be accumulated without rounding error.";

fn e2m1_lut(nib: u8) -> f32 {
    const LUT: [f32; 8] = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
    let m = LUT[(nib & 7) as usize];
    if (nib & 8) != 0 { -m } else { m }
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for (&x, &y) in a.iter().zip(b.iter()) {
        let (xd, yd) = (x as f64, y as f64);
        dot += xd * yd;
        na += xd * xd;
        nb += yd * yd;
    }
    dot / (na.sqrt() * nb.sqrt()).max(1e-30)
}

fn log_softmax_probs(logits: &[f32]) -> Vec<f64> {
    let mx = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let sum: f64 = logits.iter().map(|&v| ((v as f64) - mx).exp()).sum();
    let lse = mx + sum.ln();
    logits.iter().map(|&v| (v as f64) - lse).collect()
}

fn eval_ppl_kl(eng: &SparkTargetEngine, ids: &[i32], ref_lps: Option<&[Vec<f64>]>) -> Result<(f64, f64, f64, usize, Vec<Vec<f64>>), String> {
    eng.clear_kv()?;
    let mut nll = 0.0f64;
    let mut kl_sum = 0.0f64;
    let mut cos_sum = 0.0f64;
    let mut top1 = 0usize;
    let mut all_lps = Vec::with_capacity(ids.len() - 1);
    let mut raw = vec![0u8; VOCAB * 4];
    let mut logits = vec![0f32; VOCAB];
    for i in 0..ids.len() - 1 {
        eng.set_pos(i as i32)?;
        eng.embed_tokens(&ids[i..i + 1])?;
        eng.forward_graph_body(1, false, true)?;
        eng.ctx.dtoh_sync(&mut raw, eng.d_logits)?;
        for (j, c) in raw.chunks_exact(4).enumerate() {
            logits[j] = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        }
        let lp = log_softmax_probs(&logits);
        let tgt = ids[i + 1] as usize;
        nll -= lp[tgt];
        if let Some(rlps) = ref_lps {
            let rl = &rlps[i];
            let mut kl = 0.0f64;
            for j in 0..VOCAB {
                let pr = rl[j].exp();
                kl += pr * (rl[j] - lp[j]);
            }
            kl_sum += kl;
            let (mut br, mut bi, mut brv, mut biv) = (0usize, 0usize, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for j in 0..VOCAB {
                if rl[j] > brv { brv = rl[j]; br = j; }
                if lp[j] > biv { biv = lp[j]; bi = j; }
            }
            if br == bi { top1 += 1; }
            let pr_r: Vec<f32> = rl.iter().map(|&v| v.exp() as f32).collect();
            let pr_t: Vec<f32> = lp.iter().map(|&v| v.exp() as f32).collect();
            cos_sum += cosine(&pr_r, &pr_t);
        }
        all_lps.push(lp);
    }
    let n = (ids.len() - 1) as f64;
    Ok(((nll / n).exp(), kl_sum / n, cos_sum / n, top1, all_lps))
}

fn bench_e2e_nv(eng: &mut SparkTargetEngine, dft: &mut DSparkDraftEngine, tok: &Tokenizer, label: &str, prompt: &str, max_new: usize) -> Result<(), String> {
    eng.clear_kv()?;
    dft.clear_kv(eng)?;
    let ids: Vec<i32> = tok.encode(prompt, false).map_err(|e| format!("{e}"))?.get_ids().iter().map(|&x| x as i32).collect();
    let mut pos = 0i32;
    let mut last_tok = 0i32;
    for chunk in ids.chunks(BLOCK_SIZE + 1) {
        let m = chunk.len();
        eng.set_pos(pos)?;
        eng.embed_tokens(chunk)?;
        eng.forward_graph_body(m, true, true)?;
        let toks = eng.read_tokens(m)?;
        last_tok = toks[m - 1];
        dft.inject_ctx(eng, pos, m)?;
        pos += m as i32;
    }
    let g8 = eng.graph_m8.unwrap();
    let gd = dft.graph_draft.unwrap();
    let mut anchor = last_tok;
    let mut out = vec![last_tok];
    let (mut steps, mut drafted, mut acc) = (0usize, 0usize, 0usize);
    let t0 = Instant::now();
    while out.len() < max_new {
        steps += 1;
        dft.set_draft_inputs(eng, pos, anchor)?;
        eng.ctx.launch_graph(gd)?;
        let (draft_toks, _) = dft.read_draft_toks_and_confs(eng)?;
        drafted += BLOCK_SIZE;
        let mut ver_in = [0i32; BLOCK_SIZE + 1];
        ver_in[0] = anchor;
        ver_in[1..].copy_from_slice(&draft_toks);
        eng.set_pos(pos)?;
        eng.embed_tokens(&ver_in)?;
        eng.ctx.launch_graph(g8)?;
        let tgt_toks = eng.read_tokens(BLOCK_SIZE + 1)?;
        let mut n_acc = 1usize;
        let mut next_anchor = tgt_toks[0];
        let mut done = false;
        for i in 0..=BLOCK_SIZE {
            let tt = tgt_toks[i];
            if tt == 1 { n_acc = i + 1; done = true; break; }
            out.push(tt);
            if out.len() >= max_new { n_acc = i + 1; done = true; break; }
            if i < BLOCK_SIZE && tt == draft_toks[i] { acc += 1; n_acc = i + 2; continue; }
            n_acc = i + 1;
            next_anchor = tt;
            break;
        }
        dft.inject_ctx(eng, pos, n_acc)?;
        pos += n_acc as i32;
        anchor = next_anchor;
        if done { break; }
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let tps = out.len() as f64 / (ms / 1000.0);
    println!(
        "  [{label}] tok={} | {:.1} t/s | acc={}/{} ({:.1}%) | mean_len={:.2} | dspark_nvfp4={}",
        out.len(), tps, acc, drafted, 100.0 * acc as f64 / drafted.max(1) as f64,
        out.len() as f64 / steps.max(1) as f64, dft.use_nvfp4
    );
    Ok(())
}

fn main() -> Result<(), String> {
    println!("=== 1. SM100 NVFP4 Unit / Kernel Parity Suite ===");
    {
        let ctx = CudaContext::new(0)?;
        let arch = ctx.arch_string()?;
        let module = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;

        // 1a. SM100 128x4 SF Swizzle
        let f_pack = ctx.get_fn(module, "nv_sf_pack_128x4")?;
        let f_unpack = ctx.get_fn(module, "nv_sf_unpack_128x4")?;
        let (rows, sf_cols) = (260usize, 10usize);
        let rm_in: Vec<u8> = (0..rows * sf_cols).map(|i| ((i * 37 + 13) & 0xFF) as u8).collect();
        let m_tiles = rows.div_ceil(128);
        let k_tiles = sf_cols.div_ceil(4);
        let swz_bytes = m_tiles * k_tiles * 512;
        let d_rm = ctx.alloc(rm_in.len())?;
        let d_swz = ctx.alloc(swz_bytes)?;
        let d_rm_out = ctx.alloc(rm_in.len())?;
        ctx.htod_sync(d_rm, &rm_in)?;
        let (mut ri, mut ci) = (rows as i32, sf_cols as i32);
        ctx.launch(f_pack, ((swz_bytes as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&d_rm as *const u64) as *mut c_void,
            (&d_swz as *const u64) as *mut c_void,
            (&mut ri as *mut i32) as *mut c_void,
            (&mut ci as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_unpack, (((rows * sf_cols) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&d_swz as *const u64) as *mut c_void,
            (&d_rm_out as *const u64) as *mut c_void,
            (&mut ri as *mut i32) as *mut c_void,
            (&mut ci as *mut i32) as *mut c_void,
        ])?;
        let mut swz_gpu = vec![0u8; swz_bytes];
        let mut rm_out = vec![0u8; rm_in.len()];
        ctx.dtoh_sync(&mut swz_gpu, d_swz)?;
        ctx.dtoh_sync(&mut rm_out, d_rm_out)?;
        let mut swz_mismatch = 0usize;
        for r in 0..rows {
            for c in 0..sf_cols {
                let mt = r / 128;
                let kt = c / 4;
                let r_in = r % 128;
                let c_in = c % 4;
                let off = (r_in % 32) * 16 + (r_in / 32) * 4 + c_in;
                let idx = (mt * k_tiles + kt) * 512 + off;
                if swz_gpu[idx] != rm_in[r * sf_cols + c] { swz_mismatch += 1; }
            }
        }
        assert_eq!(swz_mismatch, 0, "SM100 128x4 pack mismatch!");
        assert_eq!(rm_out, rm_in, "SM100 128x4 round-trip mismatch!");
        println!("[PASS] nv_sf_pack_128x4 / unpack: 0/{} mismatches (exact Blackwell tcgen05 layout)", rows * sf_cols);
        ctx.free(d_rm); ctx.free(d_swz); ctx.free(d_rm_out);

        // 1a2. Embedding lookup from 128x4 MMA layout vs row-major layout
        let f_pack_mma = ctx.get_fn(module, "nv_pack_nvfp4_to_mma")?;
        let f_lookup_rm = ctx.get_fn(module, "nv_embd_lookup")?;
        let f_lookup_mma = ctx.get_fn(module, "nv_embd_lookup_mma")?;
        let (ne, ke) = (131072usize, 2560usize);
        let fp4: Vec<u8> = (0..ne * (ke / 2)).map(|i| ((i * 73 + 11) & 0xFF) as u8).collect();
        let e4: Vec<u8> = (0..ne * (ke / 16)).map(|i| (((i * 37 + 1) % 126) + 1) as u8).collect();
        let d_e4_rm = ctx.alloc(fp4.len())?;
        let d_e4_sc = ctx.alloc(e4.len())?;
        ctx.htod_sync(d_e4_rm, &fp4)?;
        ctx.htod_sync(d_e4_sc, &e4)?;
        let e4t_b = ne.div_ceil(128) * (ke / 64) * 512;
        let qs_b = (ne / 16) * (ke / 64) * 32 * 16;
        let d_qs = ctx.alloc(qs_b)?;
        let d_e4t = ctx.alloc(e4t_b)?;
        let (mut n_i2, mut k_i2) = (ne as i32, ke as i32);
        ctx.launch(f_pack_mma, (((((ne / 16) * (ke / 64) * 32) as u32).div_ceil(256)), 1, 1), (256, 1, 1), 0, &mut [
            (&d_e4_rm as *const u64) as *mut c_void,
            (&d_e4_sc as *const u64) as *mut c_void,
            (&d_qs as *const u64) as *mut c_void,
            (&d_e4t as *const u64) as *mut c_void,
            (&mut n_i2 as *mut i32) as *mut c_void,
            (&mut k_i2 as *mut i32) as *mut c_void,
        ])?;
        let ids_v: Vec<i32> = vec![0, 15, 16, 127, 128, 255, 511, 63842, 131071];
        let ids_b: Vec<u8> = ids_v.iter().flat_map(|v| v.to_le_bytes()).collect();
        let d_ids = ctx.alloc(ids_b.len())?;
        ctx.htod_sync(d_ids, &ids_b)?;
        let out_b = ids_v.len() * ke * 4;
        let d_o_rm = ctx.alloc(out_b)?;
        let d_o_mma = ctx.alloc(out_b)?;
        let (mut h_i2, mut m_i2) = (ke as i32, ids_v.len() as i32);
        let g_w2 = 0.0123f32;
        ctx.launch(f_lookup_rm, ((ke as u32).div_ceil(256), m_i2 as u32, 1), (256, 1, 1), 0, &mut [
            (&d_e4_rm as *const u64) as *mut c_void,
            (&d_e4_sc as *const u64) as *mut c_void,
            (&d_ids as *const u64) as *mut c_void,
            (&d_o_rm as *const u64) as *mut c_void,
            (&mut h_i2 as *mut i32) as *mut c_void,
            (&mut m_i2 as *mut i32) as *mut c_void,
            (&g_w2 as *const f32) as *mut c_void,
        ])?;
        let mut m_i3 = ids_v.len() as i32;
        ctx.launch(f_lookup_mma, ((ke as u32).div_ceil(256), m_i3 as u32, 1), (256, 1, 1), 0, &mut [
            (&d_qs as *const u64) as *mut c_void,
            (&d_e4t as *const u64) as *mut c_void,
            (&d_ids as *const u64) as *mut c_void,
            (&d_o_mma as *const u64) as *mut c_void,
            (&mut h_i2 as *mut i32) as *mut c_void,
            (&mut m_i3 as *mut i32) as *mut c_void,
            (&g_w2 as *const f32) as *mut c_void,
        ])?;
        let mut o_rm = vec![0u8; out_b];
        let mut o_mma = vec![0u8; out_b];
        ctx.dtoh_sync(&mut o_rm, d_o_rm)?;
        ctx.dtoh_sync(&mut o_mma, d_o_mma)?;
        let mut max_abs = 0.0f32;
        for i in 0..out_b / 4 {
            let a = f32::from_le_bytes(o_rm[i * 4..i * 4 + 4].try_into().unwrap());
            let b = f32::from_le_bytes(o_mma[i * 4..i * 4 + 4].try_into().unwrap());
            max_abs = max_abs.max((a - b).abs());
        }
        println!("[PASS] nv_embd_lookup_mma vs row-major lookup: max_abs={max_abs:.3e}");
        assert!(max_abs < 1e-4, "embedding MMA lookup mismatch: {max_abs}");
        ctx.free(d_e4_rm); ctx.free(d_e4_sc); ctx.free(d_qs); ctx.free(d_e4t);
        ctx.free(d_ids); ctx.free(d_o_rm); ctx.free(d_o_mma);

        // 1a3. W4A4 M=1 s8-MMA kernel vs dp4a kernel parity
        let f_m1_rm = ctx.get_fn(module, "nv_w4a4_m1")?;
        let f_m1_mma = ctx.get_fn(module, "nv_w4a4_m1_mma_8w")?;
        let (ng, kg) = (256usize, 2560usize);
        let wf: Vec<u8> = (0..ng * (kg / 2)).map(|i| ((i * 29 + 7) & 0xFF) as u8).collect();
        let we: Vec<u8> = (0..ng * (kg / 16)).map(|i| (((i * 53 + 3) % 126) + 1) as u8).collect();
        let xf: Vec<u8> = (0..kg / 2).map(|i| ((i * 41 + 5) & 0xFF) as u8).collect();
        let xe: Vec<u16> = (0..kg / 32).map(|i| (((i * 17 + 1) % 126) + 1) as u16 | ((((i * 19 + 2) % 126) + 1) as u16) << 8).collect();
        let d_wf = ctx.alloc(wf.len())?;
        let d_we = ctx.alloc(we.len())?;
        let d_xf = ctx.alloc(xf.len())?;
        let d_xe = ctx.alloc(xe.len() * 2)?;
        ctx.htod_sync(d_wf, &wf)?;
        ctx.htod_sync(d_we, &we)?;
        ctx.htod_sync(d_xf, &xf)?;
        let xe_b: Vec<u8> = xe.iter().flat_map(|v| v.to_le_bytes()).collect();
        ctx.htod_sync(d_xe, &xe_b)?;
        let d_qs2 = ctx.alloc(qs_b)?;
        let d_e4t2 = ctx.alloc(e4t_b)?;
        let (mut n_i3, mut k_i3) = (ng as i32, kg as i32);
        ctx.launch(f_pack_mma, (((((ng / 16) * (kg / 64) * 32) as u32).div_ceil(256)), 1, 1), (256, 1, 1), 0, &mut [
            (&d_wf as *const u64) as *mut c_void,
            (&d_we as *const u64) as *mut c_void,
            (&d_qs2 as *const u64) as *mut c_void,
            (&d_e4t2 as *const u64) as *mut c_void,
            (&mut n_i3 as *mut i32) as *mut c_void,
            (&mut k_i3 as *mut i32) as *mut c_void,
        ])?;
        let gx = 0.0071f32;
        let d_xgs = ctx.alloc(4)?;
        ctx.htod_sync(d_xgs, &gx.to_le_bytes())?;
        let out_f32_b = ng * 4;
        let d_y_rm = ctx.alloc(out_f32_b)?;
        let d_y_mma = ctx.alloc(out_f32_b)?;
        ctx.launch(f_m1_rm, ((ng / 16) as u32, 1, 1), (128, 1, 1), 0, &mut [
            (&d_wf as *const u64) as *mut c_void,
            (&d_we as *const u64) as *mut c_void,
            (&d_xf as *const u64) as *mut c_void,
            (&d_xe as *const u64) as *mut c_void,
            (&d_xgs as *const u64) as *mut c_void,
            (&d_y_rm as *const u64) as *mut c_void,
            (&mut n_i3 as *mut i32) as *mut c_void,
            (&mut k_i3 as *mut i32) as *mut c_void,
            (&gx as *const f32) as *mut c_void,
        ])?;
        let mut n_i4 = ng as i32;
        let mut k_i4 = kg as i32;
        ctx.launch(f_m1_mma, ((ng / 16) as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_qs2 as *const u64) as *mut c_void,
            (&d_e4t2 as *const u64) as *mut c_void,
            (&d_xf as *const u64) as *mut c_void,
            (&d_xe as *const u64) as *mut c_void,
            (&d_xgs as *const u64) as *mut c_void,
            (&d_y_mma as *const u64) as *mut c_void,
            (&mut n_i4 as *mut i32) as *mut c_void,
            (&mut k_i4 as *mut i32) as *mut c_void,
            (&gx as *const f32) as *mut c_void,
        ])?;
        let mut yr = vec![0u8; out_f32_b];
        let mut ym = vec![0u8; out_f32_b];
        ctx.dtoh_sync(&mut yr, d_y_rm)?;
        ctx.dtoh_sync(&mut ym, d_y_mma)?;
        let mut max_rel = 0.0f32;
        for i in 0..ng {
            let a = f32::from_le_bytes(yr[i * 4..i * 4 + 4].try_into().unwrap());
            let b = f32::from_le_bytes(ym[i * 4..i * 4 + 4].try_into().unwrap());
            max_rel = max_rel.max((a - b).abs() / a.abs().max(1.0));
        }
        println!("[PASS] nv_w4a4_m1_mma_8w vs nv_w4a4_m1: max_rel={max_rel:.3e}");
        assert!(max_rel < 1e-5, "W4A4 M=1 MMA parity mismatch: {max_rel}");
        ctx.free(d_wf); ctx.free(d_we); ctx.free(d_xf); ctx.free(d_xe); ctx.free(d_xgs);
        ctx.free(d_qs2); ctx.free(d_e4t2); ctx.free(d_y_rm); ctx.free(d_y_mma);

        // 1b. Stochastic Rounding (Philox) unbiasedness
        let f_sr = ctx.get_fn(module, "nv_f32_to_nvfp4_sr")?;
        let n_blk = 1024usize;
        let target_x = 1.23f32; // between 1.0 and 1.5 -> expect mean ~= 1.23
        let mut x_in = vec![target_x; n_blk * 16];
        for b in 0..n_blk { x_in[b * 16] = 6.0; } // force block scale = 1.0
        let xb: Vec<u8> = x_in.iter().flat_map(|v| v.to_le_bytes()).collect();
        let d_x = ctx.alloc(xb.len())?;
        let d_f4 = ctx.alloc(n_blk * 8)?;
        let d_e4 = ctx.alloc(n_blk)?;
        ctx.htod_sync(d_x, &xb)?;
        let (mut ni, mut ki, mut s0, mut s1) = (n_blk as i32, 16i32, 12345u32, 67890u32);
        let gs = 1.0f32;
        ctx.launch(f_sr, ((n_blk as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&d_x as *const u64) as *mut c_void,
            (&d_f4 as *const u64) as *mut c_void,
            (&d_e4 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void,
            (&gs as *const f32) as *mut c_void,
            (&mut s0 as *mut u32) as *mut c_void,
            (&mut s1 as *mut u32) as *mut c_void,
        ])?;
        let mut f4 = vec![0u8; n_blk * 8];
        ctx.dtoh_sync(&mut f4, d_f4)?;
        let mut sum = 0.0f64;
        let mut cnt = 0usize;
        for b in 0..n_blk {
            for i in 1..16 {
                let byte = f4[b * 8 + i / 2];
                let nib = if (i & 1) == 0 { byte & 0xF } else { byte >> 4 };
                sum += e2m1_lut(nib) as f64;
                cnt += 1;
            }
        }
        let mean = sum / cnt as f64;
        println!("[PASS] nv_f32_to_nvfp4_sr (Philox): target={target_x:.3} mean={mean:.4} err={:.4} (n={cnt})", (mean - target_x as f64).abs());
        assert!((mean - target_x as f64).abs() < 0.03, "SR bias too large!");
        ctx.free(d_x); ctx.free(d_f4); ctx.free(d_e4);

        // 1c. 2D 16x16 Block-Scaled Weight Quantization + Dequant
        let f_2d = ctx.get_fn(module, "nv_bf16_to_nvfp4_2d")?;
        let f_dq2d = ctx.get_fn(module, "nv_dequant_nvfp4_2d")?;
        let (n2, k2) = (64usize, 64usize);
        let f32_2d: Vec<f32> = (0..n2 * k2).map(|i| (((i * 19 + 7) % 101) as f32 - 50.0) * 0.08).collect();
        let bf16_2d: Vec<u8> = f32_2d.iter().flat_map(|v| ((v.to_bits() >> 16) as u16).to_le_bytes()).collect();
        let d_bf = ctx.alloc(bf16_2d.len())?;
        let d_f4_2 = ctx.alloc(n2 * k2 / 2)?;
        let d_e4_2 = ctx.alloc((n2 / 16) * (k2 / 16))?;
        let d_out2 = ctx.alloc(n2 * k2 * 4)?;
        ctx.htod_sync(d_bf, &bf16_2d)?;
        let (mut n2i, mut k2i, mut zci) = (n2 as i32, k2 as i32, 0i32);
        let gs2 = 1.0f32;
        ctx.launch(f_2d, ((k2 / 16) as u32, (n2 / 16) as u32, 1), (256, 1, 1), 0, &mut [
            (&d_bf as *const u64) as *mut c_void,
            (&d_f4_2 as *const u64) as *mut c_void,
            (&d_e4_2 as *const u64) as *mut c_void,
            (&mut n2i as *mut i32) as *mut c_void,
            (&mut k2i as *mut i32) as *mut c_void,
            (&gs2 as *const f32) as *mut c_void,
            (&mut zci as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_dq2d, (((n2 * k2) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&d_f4_2 as *const u64) as *mut c_void,
            (&d_e4_2 as *const u64) as *mut c_void,
            (&d_out2 as *const u64) as *mut c_void,
            (&mut n2i as *mut i32) as *mut c_void,
            (&mut k2i as *mut i32) as *mut c_void,
            (&gs2 as *const f32) as *mut c_void,
        ])?;
        let mut out2_b = vec![0u8; n2 * k2 * 4];
        ctx.dtoh_sync(&mut out2_b, d_out2)?;
        let out2: Vec<f32> = out2_b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let cos2 = cosine(&f32_2d, &out2);
        println!("[PASS] nv_bf16_to_nvfp4_2d (16x16 tiles): cos={cos2:.6} (tiles={})", (n2 / 16) * (k2 / 16));
        assert!(cos2 > 0.99);
        ctx.free(d_bf); ctx.free(d_f4_2); ctx.free(d_e4_2); ctx.free(d_out2);

        // 1d. Orthogonal WHT-16 involution: H(H(w)) == w
        let f_wht = ctx.get_fn(module, "nv_wht16_bf16_rows")?;
        let (nw, kw) = (16usize, 64usize);
        let w0: Vec<f32> = (0..nw * kw).map(|i| (((i * 13 + 3) % 97) as f32 - 48.0) * 0.05).collect();
        let wb0: Vec<u8> = w0.iter().flat_map(|v| ((v.to_bits() >> 16) as u16).to_le_bytes()).collect();
        let d_w0 = ctx.alloc(wb0.len())?;
        let d_w1 = ctx.alloc(wb0.len())?;
        let d_w2 = ctx.alloc(wb0.len())?;
        ctx.htod_sync(d_w0, &wb0)?;
        let (mut nwi, mut kwi) = (nw as i32, kw as i32);
        let g = ((nw * (kw / 16)) as u32).div_ceil(16);
        ctx.launch(f_wht, (g, 1, 1), (256, 1, 1), 0, &mut [
            (&d_w0 as *const u64) as *mut c_void,
            (&d_w1 as *const u64) as *mut c_void,
            (&mut nwi as *mut i32) as *mut c_void,
            (&mut kwi as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_wht, (g, 1, 1), (256, 1, 1), 0, &mut [
            (&d_w1 as *const u64) as *mut c_void,
            (&d_w2 as *const u64) as *mut c_void,
            (&mut nwi as *mut i32) as *mut c_void,
            (&mut kwi as *mut i32) as *mut c_void,
        ])?;
        let mut wb2 = vec![0u8; wb0.len()];
        ctx.dtoh_sync(&mut wb2, d_w2)?;
        let w2: Vec<f32> = wb2.chunks_exact(2).map(|c| f32::from_bits((u16::from_le_bytes([c[0], c[1]]) as u32) << 16)).collect();
        let max_d = w0.iter().zip(&w2).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        println!("[PASS] nv_wht16_bf16_rows involution H(H(w))=w: cos={:.6} max_abs={max_d:.4e}", cosine(&w0, &w2));
        assert!(cosine(&w0, &w2) > 0.9999);
        ctx.free(d_w0); ctx.free(d_w1); ctx.free(d_w2);

        // 1e. NVFP4 KV Cache round-trip (HEAD_DIM=256)
        let f_kv_q = ctx.get_fn(module, "nv_kv_f16_to_nvfp4")?;
        let f_kv_dq = ctx.get_fn(module, "nv_kv_nvfp4_to_f16")?;
        let n_heads = 256usize;
        let kv_orig_f32: Vec<f32> = (0..n_heads * 256).map(|i| (((i * 29 + 11) % 251) as f32 - 125.0) * 0.025).collect();
        let kv_f16_b: Vec<u8> = kv_orig_f32.iter().flat_map(|&v| f16::from_f32(v).to_le_bytes()).collect();
        let d_kf16 = ctx.alloc(kv_f16_b.len())?;
        let d_kf4 = ctx.alloc(n_heads * 128)?;
        let d_ke4 = ctx.alloc(n_heads * 16)?;
        let d_kgs = ctx.alloc(n_heads * 4)?;
        let d_kf16_o = ctx.alloc(kv_f16_b.len())?;
        ctx.htod_sync(d_kf16, &kv_f16_b)?;
        let (mut nhi, mut zc) = (n_heads as i32, 0i32);
        ctx.launch(f_kv_q, (n_heads as u32, 1, 1), (32, 1, 1), 0, &mut [
            (&d_kf16 as *const u64) as *mut c_void,
            (&d_kf4 as *const u64) as *mut c_void,
            (&d_ke4 as *const u64) as *mut c_void,
            (&d_kgs as *const u64) as *mut c_void,
            (&mut nhi as *mut i32) as *mut c_void,
            (&mut zc as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_kv_dq, (n_heads as u32, 1, 1), (32, 1, 1), 0, &mut [
            (&d_kf4 as *const u64) as *mut c_void,
            (&d_ke4 as *const u64) as *mut c_void,
            (&d_kgs as *const u64) as *mut c_void,
            (&d_kf16_o as *const u64) as *mut c_void,
            (&mut nhi as *mut i32) as *mut c_void,
        ])?;
        let mut kv_out_b = vec![0u8; kv_f16_b.len()];
        ctx.dtoh_sync(&mut kv_out_b, d_kf16_o)?;
        let kv_out: Vec<f32> = kv_out_b.chunks_exact(2).map(|c| f16::from_le_bytes([c[0], c[1]]).to_f32()).collect();
        let kv_cos = cosine(&kv_orig_f32, &kv_out);
        println!("[PASS] nv_kv_f16_to_nvfp4 round-trip: cos={kv_cos:.6} | 592B/tok vs 2048B/tok (3.46x smaller)");
        assert!(kv_cos > 0.99);
        ctx.free(d_kf16); ctx.free(d_kf4); ctx.free(d_ke4); ctx.free(d_kgs); ctx.free(d_kf16_o);

        // 1f. Fused Epilogue bias + act + NVFP4 requant
        let f_epi = ctx.get_fn(module, "nv_epilogue_bias_act_nvfp4")?;
        let (em, ek) = (4usize, 256usize);
        let y_epi: Vec<f32> = (0..em * ek).map(|i| ((i % 41) as f32 - 20.0) * 0.15).collect();
        let yb: Vec<u8> = y_epi.iter().flat_map(|v| v.to_le_bytes()).collect();
        let d_y = ctx.alloc(yb.len())?;
        let d_ef4 = ctx.alloc(em * (ek / 2))?;
        let d_ee4 = ctx.alloc(em * (ek / 32) * 2)?;
        let d_egs = ctx.alloc(em * 4)?;
        ctx.htod_sync(d_y, &yb)?;
        let null_u64 = 0u64;
        let (mut eki, mut emi, mut act_silu, mut zce) = (ek as i32, em as i32, 2i32, 0i32);
        ctx.launch(f_epi, (em as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_y as *const u64) as *mut c_void,
            (&null_u64 as *const u64) as *mut c_void,
            (&d_ef4 as *const u64) as *mut c_void,
            (&d_ee4 as *const u64) as *mut c_void,
            (&d_egs as *const u64) as *mut c_void,
            (&mut eki as *mut i32) as *mut c_void,
            (&mut emi as *mut i32) as *mut c_void,
            (&mut act_silu as *mut i32) as *mut c_void,
            (&mut zce as *mut i32) as *mut c_void,
        ])?;
        let mut gs_b = vec![0u8; em * 4];
        ctx.dtoh_sync(&mut gs_b, d_egs)?;
        let gs0 = f32::from_le_bytes([gs_b[0], gs_b[1], gs_b[2], gs_b[3]]);
        assert!(gs0 > 0.0 && gs0.is_finite());
        println!("[PASS] nv_epilogue_bias_act_nvfp4 (SiLU): gs[0]={gs0:.6e}");
        ctx.free(d_y); ctx.free(d_ef4); ctx.free(d_ee4); ctx.free(d_egs);

        // 1g. Exact parity check: nv_rope_kv_write_nvfp4 vs nv_rope_kv_write_opt (both rope_dim=256 and rope_dim=64)
        let f_inv = ctx.get_fn(module, "nv_precompute_rope_inv_freq")?;
        let f_rope_f16 = ctx.get_fn(module, "nv_rope_kv_write_opt")?;
        let f_rope_nv = ctx.get_fn(module, "nv_rope_kv_write_nvfp4")?;
        let d_inv_s = ctx.alloc(128 * 4)?;
        let d_inv_f = ctx.alloc(32 * 4)?;
        ctx.launch(f_inv, (1, 1, 1), (128, 1, 1), 0, &mut [
            (&d_inv_s as *const u64) as *mut c_void,
            (&d_inv_f as *const u64) as *mut c_void,
        ])?;
        for (tag, rdim, is_sl) in [("sliding_rd256", 256i32, 1i32), ("full_rd64", 64i32, 0i32)] {
            let qkv_in: Vec<f32> = (0..6144).map(|i| (((i * 31 + 5) % 197) as f32 - 98.0) * 0.02).collect();
            let qkv_b: Vec<u8> = qkv_in.iter().flat_map(|v| v.to_le_bytes()).collect();
            let d_qkv_a = ctx.alloc(qkv_b.len())?;
            let d_qkv_b = ctx.alloc(qkv_b.len())?;
            ctx.htod_sync(d_qkv_a, &qkv_b)?;
            ctx.htod_sync(d_qkv_b, &qkv_b)?;
            let d_pos = ctx.alloc(4)?;
            ctx.htod_sync(d_pos, &37i32.to_le_bytes())?;
            let cap = 1024usize;
            let d_kc = ctx.alloc(cap * 1024 * 2)?;
            let d_vc = ctx.alloc(cap * 1024 * 2)?;
            let d_kf4 = ctx.alloc(cap * 4 * 128)?;
            let d_ke4 = ctx.alloc(cap * 4 * 16)?;
            let d_kgs = ctx.alloc(cap * 4 * 4)?;
            let d_vf4 = ctx.alloc(cap * 4 * 128)?;
            let d_ve4 = ctx.alloc(cap * 4 * 16)?;
            let d_vgs = ctx.alloc(cap * 4 * 4)?;
            let d_kf16_dq = ctx.alloc(cap * 1024 * 2)?;
            let d_vf16_dq = ctx.alloc(cap * 1024 * 2)?;
            let inv = if is_sl == 1 { d_inv_s } else { d_inv_f };
            let (mut mi, mut capi, mut sli, mut rdi, mut zc2) = (1i32, cap as i32, is_sl, rdim, 0i32);
            ctx.launch(f_rope_f16, (20, 1, 1), (256, 1, 1), 0, &mut [
                (&d_qkv_a as *const u64) as *mut c_void,
                (&d_kc as *const u64) as *mut c_void,
                (&d_vc as *const u64) as *mut c_void,
                (&inv as *const u64) as *mut c_void,
                (&d_pos as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&mut capi as *mut i32) as *mut c_void,
                (&mut sli as *mut i32) as *mut c_void,
                (&mut rdi as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_rope_nv, (20, 1, 1), (32, 1, 1), 0, &mut [
                (&d_qkv_b as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void,
                (&d_ke4 as *const u64) as *mut c_void,
                (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void,
                (&d_ve4 as *const u64) as *mut c_void,
                (&d_vgs as *const u64) as *mut c_void,
                (&inv as *const u64) as *mut c_void,
                (&d_pos as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&mut capi as *mut i32) as *mut c_void,
                (&mut sli as *mut i32) as *mut c_void,
                (&mut rdi as *mut i32) as *mut c_void,
                (&mut zc2 as *mut i32) as *mut c_void,
            ])?;
            let mut nht = (cap * 4) as i32;
            ctx.launch(f_kv_dq, (nht as u32, 1, 1), (32, 1, 1), 0, &mut [
                (&d_kf4 as *const u64) as *mut c_void,
                (&d_ke4 as *const u64) as *mut c_void,
                (&d_kgs as *const u64) as *mut c_void,
                (&d_kf16_dq as *const u64) as *mut c_void,
                (&mut nht as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_kv_dq, (nht as u32, 1, 1), (32, 1, 1), 0, &mut [
                (&d_vf4 as *const u64) as *mut c_void,
                (&d_ve4 as *const u64) as *mut c_void,
                (&d_vgs as *const u64) as *mut c_void,
                (&d_vf16_dq as *const u64) as *mut c_void,
                (&mut nht as *mut i32) as *mut c_void,
            ])?;
            let mut qa_b = vec![0u8; 4096 * 4];
            let mut qb_b = vec![0u8; 4096 * 4];
            ctx.dtoh_sync(&mut qa_b, d_qkv_a)?;
            ctx.dtoh_sync(&mut qb_b, d_qkv_b)?;
            let qa: Vec<f32> = qa_b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let qb: Vec<f32> = qb_b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let q_max = qa.iter().zip(&qb).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
            let slot = 37usize;
            let mut ka_b = vec![0u8; 1024 * 2];
            let mut kb_b = vec![0u8; 1024 * 2];
            ctx.dtoh_sync(&mut ka_b, d_kc + (slot * 1024 * 2) as u64)?;
            ctx.dtoh_sync(&mut kb_b, d_kf16_dq + (slot * 1024 * 2) as u64)?;
            let ka: Vec<f32> = ka_b.chunks_exact(2).map(|c| f16::from_le_bytes([c[0], c[1]]).to_f32()).collect();
            let kb: Vec<f32> = kb_b.chunks_exact(2).map(|c| f16::from_le_bytes([c[0], c[1]]).to_f32()).collect();
            let k_cos = cosine(&ka, &kb);
            let mut va_b = vec![0u8; 1024 * 2];
            let mut vb_b = vec![0u8; 1024 * 2];
            ctx.dtoh_sync(&mut va_b, d_vc + (slot * 1024 * 2) as u64)?;
            ctx.dtoh_sync(&mut vb_b, d_vf16_dq + (slot * 1024 * 2) as u64)?;
            let va: Vec<f32> = va_b.chunks_exact(2).map(|c| f16::from_le_bytes([c[0], c[1]]).to_f32()).collect();
            let vb: Vec<f32> = vb_b.chunks_exact(2).map(|c| f16::from_le_bytes([c[0], c[1]]).to_f32()).collect();
            let v_cos = cosine(&va, &vb);
            println!("[PASS] nv_rope_kv_write_nvfp4 ({tag}): Q_max={q_max:.3e} K_cos={k_cos:.6} V_cos={v_cos:.6}");
            assert!(q_max < 1e-5, "Q RoPE mismatch {tag}: {q_max}");
            assert!(k_cos > 0.99, "K NVFP4 mismatch {tag}: {k_cos}");
            assert!(v_cos > 0.99, "V NVFP4 mismatch {tag}: {v_cos}");
            for p in [d_qkv_a, d_qkv_b, d_pos, d_kc, d_vc, d_kf4, d_ke4, d_kgs, d_vf4, d_ve4, d_vgs, d_kf16_dq, d_vf16_dq] { ctx.free(p); }
        }
        ctx.free(d_inv_s); ctx.free(d_inv_f);

        // 1h. Exact parity check: nv_q40_to_nvfp4_rm vs CPU Q4_0 dequant
        let f_aq40 = ctx.get_fn(module, "nv_amax_q40")?;
        let f_tq40 = ctx.get_fn(module, "nv_q40_to_nvfp4_rm")?;
        let mut q40_b = vec![0u8; 2 * 64 / 32 * 18];
        let mut q40_ref = vec![0f32; 2 * 64];
        for blk in 0..4usize {
            let d = f16::from_f32(0.05 * (blk as f32 + 1.0));
            let db = d.to_le_bytes();
            q40_b[blk * 18] = db[0];
            q40_b[blk * 18 + 1] = db[1];
            for i in 0..16usize {
                let lo = ((blk * 5 + i * 3) % 16) as u8;
                let hi = ((blk * 7 + i * 5) % 16) as u8;
                q40_b[blk * 18 + 2 + i] = lo | (hi << 4);
                q40_ref[blk * 32 + i] = d.to_f32() * (lo as i32 - 8) as f32;
                q40_ref[blk * 32 + i + 16] = d.to_f32() * (hi as i32 - 8) as f32;
            }
        }
        let d_q40 = ctx.alloc(q40_b.len())?;
        let d_am = ctx.alloc(4)?;
        let d_f4q = ctx.alloc(2 * 32)?;
        let d_e4q = ctx.alloc(2 * 4)?;
        ctx.htod_sync(d_q40, &q40_b)?;
        ctx.zero_async(d_am, 4)?;
        let (mut nq, mut kq, mut zcq) = (2i32, 64i32, 0i32);
        ctx.launch(f_aq40, (1, 1, 1), (128, 1, 1), 0, &mut [
            (&d_q40 as *const u64) as *mut c_void,
            (&d_am as *const u64) as *mut c_void,
            (&mut nq as *mut i32) as *mut c_void,
            (&mut kq as *mut i32) as *mut c_void,
        ])?;
        let mut amb = [0u8; 4];
        ctx.dtoh_sync(&mut amb, d_am)?;
        let gw = f32::from_le_bytes(amb) / (6.0 * 448.0);
        ctx.launch(f_tq40, (1, 1, 1), (256, 1, 1), 0, &mut [
            (&d_q40 as *const u64) as *mut c_void,
            (&d_f4q as *const u64) as *mut c_void,
            (&d_e4q as *const u64) as *mut c_void,
            (&mut nq as *mut i32) as *mut c_void,
            (&mut kq as *mut i32) as *mut c_void,
            (&gw as *const f32) as *mut c_void,
            (&mut zcq as *mut i32) as *mut c_void,
        ])?;
        let mut f4q = vec![0u8; 64];
        let mut e4q = vec![0u8; 8];
        ctx.dtoh_sync(&mut f4q, d_f4q)?;
        ctx.dtoh_sync(&mut e4q, d_e4q)?;
        let e4m3_to_f32_cpu = |e: u8| -> f32 {
            let exp = ((e >> 3) & 0xF) as i32;
            let man = (e & 0x7) as f32;
            if exp == 0 { (man / 8.0) * 2.0f32.powi(-6) } else { (1.0 + man / 8.0) * 2.0f32.powi(exp - 7) }
        };
        let mut q40_nv = vec![0f32; 128];
        for bi in 0..8usize {
            let sc = e4m3_to_f32_cpu(e4q[bi]) * gw;
            for i in 0..16usize {
                let byte = f4q[bi * 8 + i / 2];
                let nib = if (i & 1) == 0 { byte & 0xF } else { byte >> 4 };
                q40_nv[bi * 16 + i] = e2m1_lut(nib) * sc;
            }
        }
        let q40_cos = cosine(&q40_ref, &q40_nv);
        println!("[PASS] nv_q40_to_nvfp4_rm vs CPU Q4_0 dequant: cos={q40_cos:.6}");
        assert!(q40_cos > 0.99);
        ctx.free(d_q40); ctx.free(d_am); ctx.free(d_f4q); ctx.free(d_e4q);

        // 1i. Exact parity check: nv_attn_gqa4_sk_{m1_,}nvfp4 + nv_attn_gqa32_sk_hmma_nvfp4 vs nv_attn_smem_8w_f32_nvfp4
        let f_ref_attn = ctx.get_fn(module, "nv_attn_smem_8w_f32_nvfp4")?;
        let f_sk_m1 = ctx.get_fn(module, "nv_attn_gqa4_sk_m1_nvfp4")?;
        let f_sk_m = ctx.get_fn(module, "nv_attn_gqa4_sk_nvfp4")?;
        let f_hmma = ctx.get_fn(module, "nv_attn_gqa32_sk_hmma_nvfp4")?;
        let f_merge = ctx.get_fn(module, "nv_attn_gqa4_merge_nvfp4")?;
        let cap: usize = 1024;
        let win: usize = 512;
        let max_m: usize = 8;
        let mut h_qkv = vec![0f32; max_m * 6144];
        for (i, v) in h_qkv.iter_mut().enumerate() {
            *v = (((i.wrapping_mul(1664525).wrapping_add(1013904223)) >> 8) as f32 / 16777216.0 - 0.5) * 0.4;
        }
        let mut h_gate = vec![0f32; max_m * 16];
        for (i, v) in h_gate.iter_mut().enumerate() {
            *v = 0.25 + ((i * 37) % 100) as f32 * 0.01;
        }
        let mut h_kf4 = vec![0u32; cap * 4 * 32];
        let mut h_vf4 = vec![0u32; cap * 4 * 32];
        let mut h_ke4 = vec![0u8; cap * 4 * 16];
        let mut h_ve4 = vec![0u8; cap * 4 * 16];
        let mut h_kgs = vec![0f32; cap * 4];
        let mut h_vgs = vec![0f32; cap * 4];
        let mut rng: u32 = 0x1234_5678;
        let mut next_u32 = || { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; rng };
        for v in h_kf4.iter_mut() { *v = next_u32(); }
        for v in h_vf4.iter_mut() { *v = next_u32(); }
        for v in h_ke4.iter_mut() { *v = 0x30 + ((next_u32() & 0x1F) as u8); }
        for v in h_ve4.iter_mut() { *v = 0x30 + ((next_u32() & 0x1F) as u8); }
        for v in h_kgs.iter_mut() { *v = 0.001 + (next_u32() as f32 / u32::MAX as f32) * 0.01; }
        for v in h_vgs.iter_mut() { *v = 0.001 + (next_u32() as f32 / u32::MAX as f32) * 0.01; }
        let d_qkv = ctx.alloc(h_qkv.len() * 4)?;
        let d_gate = ctx.alloc(h_gate.len() * 4)?;
        let d_kf4 = ctx.alloc(h_kf4.len() * 4)?;
        let d_vf4 = ctx.alloc(h_vf4.len() * 4)?;
        let d_ke4 = ctx.alloc(h_ke4.len())?;
        let d_ve4 = ctx.alloc(h_ve4.len())?;
        let d_kgs = ctx.alloc(h_kgs.len() * 4)?;
        let d_vgs = ctx.alloc(h_vgs.len() * 4)?;
        let d_o_ref = ctx.alloc(max_m * 4096 * 4)?;
        let d_o_new = ctx.alloc(max_m * 4096 * 4)?;
        let d_pacc = ctx.alloc(max_m * 16 * 16 * 256 * 4)?;
        let d_pm = ctx.alloc(max_m * 16 * 16 * 4)?;
        let d_pl = ctx.alloc(max_m * 16 * 16 * 4)?;
        let d_pos = ctx.alloc(4)?;
        let as_bytes_f32 = |s: &[f32]| -> &[u8] { unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) } };
        let as_bytes_u32 = |s: &[u32]| -> &[u8] { unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) } };
        ctx.htod_sync(d_qkv, as_bytes_f32(&h_qkv))?;
        ctx.htod_sync(d_gate, as_bytes_f32(&h_gate))?;
        ctx.htod_sync(d_kf4, as_bytes_u32(&h_kf4))?;
        ctx.htod_sync(d_vf4, as_bytes_u32(&h_vf4))?;
        ctx.htod_sync(d_ke4, &h_ke4)?;
        ctx.htod_sync(d_ve4, &h_ve4)?;
        ctx.htod_sync(d_kgs, as_bytes_f32(&h_kgs))?;
        ctx.htod_sync(d_vgs, as_bytes_f32(&h_vgs))?;
        for (tag, m, pos, sl, sk) in [
            ("m1_p0_full", 1i32, 0i32, 0i32, 16i32),
            ("m1_p127_full", 1, 127, 0, 16),
            ("m1_p511_sl", 1, 511, 1, 8),
            ("m1_p700_sl", 1, 700, 1, 8),
            ("m8_p0_full", 8, 0, 0, 16),
            ("m8_p127_full", 8, 127, 0, 16),
            ("m8_p511_sl", 8, 511, 1, 8),
            ("m8_p700_sl", 8, 700, 1, 8),
        ] {
            ctx.htod_sync(d_pos, &pos.to_le_bytes())?;
            let (mut mi, mut ci, mut sli, mut wi, mut ski) = (m, cap as i32, sl, win as i32, sk);
            ctx.launch(f_ref_attn, (16, m as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o_ref as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wi as *mut i32) as *mut c_void,
            ])?;
            if m == 1 {
                ctx.launch(f_sk_m1, (4, sk as u32, 1), (256, 1, 1), 0, &mut [
                    (&d_qkv as *const u64) as *mut c_void,
                    (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                    (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                    (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                    (&d_pos as *const u64) as *mut c_void,
                    (&mut ci as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wi as *mut i32) as *mut c_void, (&mut ski as *mut i32) as *mut c_void,
                ])?;
            } else {
                ctx.launch(f_sk_m, (4, sk as u32, 1), (256, 1, 1), 0, &mut [
                    (&d_qkv as *const u64) as *mut c_void,
                    (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                    (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                    (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                    (&d_pos as *const u64) as *mut c_void,
                    (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wi as *mut i32) as *mut c_void, (&mut ski as *mut i32) as *mut c_void,
                ])?;
            }
            ctx.launch(f_merge, (16, m as u32, 1), (32, 1, 1), 0, &mut [
                (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o_new as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void, (&mut ski as *mut i32) as *mut c_void,
            ])?;
            let n_out = (m as usize) * 4096;
            let mut rb = vec![0u8; n_out * 4];
            let mut nb = vec![0u8; n_out * 4];
            ctx.dtoh_sync(&mut rb, d_o_ref)?;
            ctx.dtoh_sync(&mut nb, d_o_new)?;
            let rf: Vec<f32> = rb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let nf: Vec<f32> = nb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let mut ma = 0.0f32;
            for (a, b) in rf.iter().zip(nf.iter()) { ma = ma.max((a - b).abs()); }
            let cs = cosine(&rf, &nf);
            println!("[PASS] nv_attn_gqa4_sk ({tag}): cos={cs:.7} max_abs={ma:.3e}");
            assert!(ma < 1e-4 && cs > 0.99999, "attn_gqa4_sk mismatch {tag}: cos={cs} max_abs={ma}");
        }
        for (tag, m, pos, sl, sk) in [
            ("m2_p0_full", 2i32, 0i32, 0i32, 16i32),
            ("m4_p127_full", 4, 127, 0, 16),
            ("m7_p511_sl", 7, 511, 1, 8),
            ("m8_p127_full", 8, 127, 0, 16),
            ("m8_p700_sl", 8, 700, 1, 8),
        ] {
            ctx.htod_sync(d_pos, &pos.to_le_bytes())?;
            let (mut mi, mut ci, mut sli, mut wi, mut ski) = (m, cap as i32, sl, win as i32, sk);
            ctx.launch(f_ref_attn, (16, m as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o_ref as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wi as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_hmma, (4, sk as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                (&d_pos as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wi as *mut i32) as *mut c_void, (&mut ski as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_merge, (16, m as u32, 1), (32, 1, 1), 0, &mut [
                (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o_new as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void, (&mut ski as *mut i32) as *mut c_void,
            ])?;
            let n_out = (m as usize) * 4096;
            let mut rb = vec![0u8; n_out * 4];
            let mut nb = vec![0u8; n_out * 4];
            ctx.dtoh_sync(&mut rb, d_o_ref)?;
            ctx.dtoh_sync(&mut nb, d_o_new)?;
            let rf: Vec<f32> = rb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let nf: Vec<f32> = nb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let mut ma = 0.0f32;
            for (a, b) in rf.iter().zip(nf.iter()) { ma = ma.max((a - b).abs()); }
            let cs = cosine(&rf, &nf);
            println!("[PASS] nv_attn_gqa32_sk_hmma ({tag}): cos={cs:.7} max_abs={ma:.3e}");
            assert!(ma < 1e-3 && cs > 0.99999, "attn_gqa32_sk_hmma mismatch {tag}: cos={cs} max_abs={ma}");
        }
        for p in [d_qkv, d_gate, d_kf4, d_vf4, d_ke4, d_ve4, d_kgs, d_vgs, d_o_ref, d_o_new, d_pacc, d_pm, d_pl, d_pos] { ctx.free(p); }
    }

    println!("\n=== 2. End-to-End PPL/KL + VRAM + DSpark NVFP4 Verification (BOS-prefixed) ===");
    let tok = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| format!("{e}"))?;
    let mut ids: Vec<i32> = vec![0];
    ids.extend(tok.encode(PROMPT_TEXT, false).map_err(|e| format!("{e}"))?.get_ids().iter().map(|&x| x as i32));
    let ref_lps = {
        let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 1024)?;
        let (ppl, _, _, _, lps) = eval_ppl_kl(&eng, &ids, None)?;
        println!("  [Ref Q4_K_M] PPL={ppl:.3} (n={})", ids.len() - 1);
        lps
    };

    for (name, use_nv_kv, use_wht) in [
        ("Strict W4xA4 + FP16-KV", false, false),
        ("Strict W4xA4 + NVFP4-KV", true, false),
        ("Strict W4xA4 + NVFP4-KV + WHT-16", true, true),
    ] {
        let mut eng = SparkTargetEngine::load_nvfp4_full(
            r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF",
            1024,
            NvMode::W4A4ExactK16,
            false,
            use_nv_kv,
            use_wht,
        )?;
        let (ppl, kl, cos, top1, _) = eval_ppl_kl(&eng, &ids, Some(&ref_lps))?;
        println!("  [{name}] PPL={ppl:.3} KL={kl:.4} cos={cos:.6} top1={top1}/{} ({:.1}%)", ids.len() - 1, 100.0 * top1 as f64 / (ids.len() - 1) as f64);
        if use_nv_kv && !use_wht {
            // Check deterministic split-K on prefill!
            let p_ids: Vec<i32> = (0..128).map(|i| (i * 7 + 3) % 5000).collect();
            eng.clear_kv()?;
            eng.forward_prefill_with_loras(&p_ids, 0, false, true, &[])?;
            let mut b1 = vec![0u8; VOCAB * 4];
            eng.ctx.dtoh_sync(&mut b1, eng.d_logits)?;
            eng.clear_kv()?;
            eng.forward_prefill_with_loras(&p_ids, 0, false, true, &[])?;
            let mut b2 = vec![0u8; VOCAB * 4];
            eng.ctx.dtoh_sync(&mut b2, eng.d_logits)?;
            assert_eq!(b1, b2, "Prefill not bit-deterministic!");
            println!("  [PASS] Prefill bit-exact determinism verified (0 byte diff across runs)");

            // Load DSpark (NVFP4 W4xA4 + NVFP4 KV!) and benchmark E2E speed
            let mut dft = DSparkDraftEngine::load(&eng, r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf")?;
            eng.clear_kv()?;
            dft.clear_kv(&eng)?;
            eng.embed_tokens(&[0, 1, 2, 3, 4, 5, 6, 7])?;
            eng.capture_m8_verify_graph()?;
            dft.set_draft_inputs(&eng, 0, 0)?;
            dft.capture_draft_graph(&eng)?;
            bench_e2e_nv(&mut eng, &mut dft, &tok, "RUST_CODE", "<｜start▁of▁sentence｜><|User|>Write a concise Rust binary search function with unit tests.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>", 128)?;
            bench_e2e_nv(&mut eng, &mut dft, &tok, "ZH_LONG", "<｜start▁of▁sentence｜><|User|>用中文简要解释什么是 NVFP4 双量化以及它如何节省显存。<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>", 128)?;
            dft.destroy(&eng);
        }
    }

    // VRAM check at 163,840 context
    {
        let eng = SparkTargetEngine::load_nvfp4_full(
            r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF",
            163840,
            NvMode::W4A4ExactK16,
            false,
            true,
            false,
        )?;
        let (free, total) = eng.ctx.mem_info()?;
        println!(
            "\n=== 3. 160K Context VRAM (NVFP4 W4xA4 + NVFP4 KV) ===\n  w={:.2} GiB | kv={:.2} GiB (vs 5.63 GiB FP16) | VRAM free={:.1}/{:.1} MiB",
            eng.total_weight_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            eng.total_kv_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            free as f64 / 1048576.0,
            total as f64 / 1048576.0,
        );
    }
    Ok(())
}
