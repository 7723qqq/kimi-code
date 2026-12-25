use std::ffi::c_void;
use half::f16;
use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::{GgmlType, GgufFile};
use spark_cuda::KERNELS_CU;

fn get_scale_min_k4(j: usize, q: &[u8]) -> (u8, u8) {
    if j < 4 {
        (q[j] & 63, q[j + 4] & 63)
    } else {
        (
            (q[j + 4] & 0x0f) | ((q[j - 4] >> 6) << 4),
            (q[j + 4] >> 4) | ((q[j] >> 6) << 4),
        )
    }
}

fn dequant_row(data: &[u8], t: GgmlType, cols: usize, out: &mut [f32]) {
    match t {
        GgmlType::Q4_0 => {
            let nb = cols / 32;
            for b in 0..nb {
                let bp = &data[b * 18..(b + 1) * 18];
                let d = f16::from_le_bytes([bp[0], bp[1]]).to_f32();
                for j in 0..16 {
                    let v = bp[2 + j];
                    out[b * 32 + j] = ((v & 0x0f) as i32 - 8) as f32 * d;
                    out[b * 32 + j + 16] = ((v >> 4) as i32 - 8) as f32 * d;
                }
            }
        }
        GgmlType::Q8_0 => {
            let nb = cols / 32;
            for b in 0..nb {
                let bp = &data[b * 34..(b + 1) * 34];
                let d = f16::from_le_bytes([bp[0], bp[1]]).to_f32();
                for j in 0..32 {
                    out[b * 32 + j] = (bp[2 + j] as i8) as f32 * d;
                }
            }
        }
        GgmlType::Q4K => {
            let nsb = cols / 256;
            for sb in 0..nsb {
                let bp = &data[sb * 144..(sb + 1) * 144];
                let d = f16::from_le_bytes([bp[0], bp[1]]).to_f32();
                let dmin = f16::from_le_bytes([bp[2], bp[3]]).to_f32();
                let scales = &bp[4..16];
                let qs = &bp[16..144];
                let mut is = 0usize;
                for g in 0..4 {
                    let (sc1, m1) = get_scale_min_k4(is, scales);
                    let d1 = d * sc1 as f32;
                    let dm1 = dmin * m1 as f32;
                    let (sc2, m2) = get_scale_min_k4(is + 1, scales);
                    let d2 = d * sc2 as f32;
                    let dm2 = dmin * m2 as f32;
                    for l in 0..32 {
                        out[sb * 256 + g * 64 + l] = d1 * (qs[g * 32 + l] & 0x0f) as f32 - dm1;
                        out[sb * 256 + g * 64 + 32 + l] = d2 * (qs[g * 32 + l] >> 4) as f32 - dm2;
                    }
                    is += 2;
                }
            }
        }
        GgmlType::Q6K => {
            let nsb = cols / 256;
            for sb in 0..nsb {
                let bp = &data[sb * 210..(sb + 1) * 210];
                let ql = &bp[0..128];
                let qh = &bp[128..192];
                let sc = &bp[192..208];
                let d = f16::from_le_bytes([bp[208], bp[209]]).to_f32();
                for n in 0..2 {
                    let qlp = &ql[n * 64..n * 64 + 64];
                    let qhp = &qh[n * 32..n * 32 + 32];
                    let scp = &sc[n * 8..n * 8 + 8];
                    let outp = &mut out[sb * 256 + n * 128..sb * 256 + n * 128 + 128];
                    for l in 0..32 {
                        let is = l / 16;
                        let q1 = ((qlp[l] & 0x0f) | (((qhp[l] >> 0) & 3) << 4)) as i8 - 32;
                        let q2 = ((qlp[l + 32] & 0x0f) | (((qhp[l] >> 2) & 3) << 4)) as i8 - 32;
                        let q3 = ((qlp[l] >> 4) | (((qhp[l] >> 4) & 3) << 4)) as i8 - 32;
                        let q4 = ((qlp[l + 32] >> 4) | (((qhp[l] >> 6) & 3) << 4)) as i8 - 32;
                        outp[l] = d * (scp[is] as i8) as f32 * q1 as f32;
                        outp[l + 32] = d * (scp[is + 2] as i8) as f32 * q2 as f32;
                        outp[l + 64] = d * (scp[is + 4] as i8) as f32 * q3 as f32;
                        outp[l + 96] = d * (scp[is + 6] as i8) as f32 * q4 as f32;
                    }
                }
            }
        }
        _ => panic!("unsupported dequant"),
    }
}

fn main() -> Result<(), String> {
    let ctx = CudaContext::new(0)?;
    let (free, total) = ctx.mem_info()?;
    println!("CUDA ready! free={:.1} MiB / total={:.1} MiB", free as f64 / 1048576.0, total as f64 / 1048576.0);

    let t0 = std::time::Instant::now();
    let module = ctx.compile_module(KERNELS_CU, "kernels.cu", "sm_89")?;
    println!("NVRTC compiled kernels.cu -> sm_89 in {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);

    let f_quant = ctx.get_fn(module, "quant_q8_1_f32")?;

    let mut tgt = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf")?;
    let mut dft = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf")?;

    let cases = [
        ("target ffn_gate (Q4_K)", true, "blk.0.ffn_gate.weight", "gemm_q4_k"),
        ("target attn_qkv (Q6_K)", true, "blk.0.attn_qkv.weight", "gemm_q6_k"),
        ("target attn_out (Q8_0)", true, "blk.0.attn_output.weight", "gemm_q8_0"),
        ("target lm_head  (Q8_0)", true, "output.weight", "gemm_q8_0"),
        ("draft  ffn_gate (Q4_0)", false, "blk.0.ffn_gate.weight", "gemm_q4_0"),
    ];

    let ev_s = ctx.create_event()?;
    let ev_e = ctx.create_event()?;

    // 96 MiB L2 flush buffer (2x RTX 4070 Ti SUPER's 48 MiB L2)
    let f_flush = ctx.get_fn(module, "flush_l2_u4")?;
    let flush_u4 = (96usize * 1024 * 1024) / 16;
    let flush_dev = ctx.alloc(flush_u4 * 16)?;
    let flush_l2 = || -> Result<(), String> {
        let mut n_u4 = flush_u4 as i32;
        ctx.launch(f_flush, ((flush_u4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&flush_dev as *const u64) as *mut c_void,
            (&mut n_u4 as *mut i32) as *mut c_void,
        ])
    };

    for (label, is_tgt, tname, kprefix) in cases {
        let (info, wbytes) = if is_tgt { tgt.read_tensor_bytes(tname)? } else { dft.read_tensor_bytes(tname)? };
        let k_dim = info.dims[0];
        let n_dim = info.dims[1];
        let w_dev = ctx.alloc(wbytes.len())?;
        ctx.htod_sync(w_dev, &wbytes)?;
        let row_bytes = info.ggml_type.row_bytes(k_dim);

        // Build deterministic F32 activations for M=8
        let m_max = 8usize;
        let mut x_host = vec![0f32; m_max * k_dim];
        let mut seed = 0x9e3779b9u64;
        for v in &mut x_host {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *v = (((seed >> 40) as f32) / (1u32 << 24) as f32 - 0.5) * 0.5;
        }
        let x_bytes: Vec<u8> = x_host.iter().flat_map(|f| f.to_le_bytes()).collect();
        let x_dev = ctx.alloc(x_bytes.len())?;
        ctx.htod_sync(x_dev, &x_bytes)?;
        let x_q8_dev = ctx.alloc(m_max * (k_dim / 32) * 40)?;
        let y_dev = ctx.alloc(m_max * n_dim * 4)?;

        // Check accuracy on first 64 rows vs F32 ref (M=1)
        {
            let mut k_i = k_dim as i32;
            let mut m_i = 1i32;
            let mut n_i = n_dim as i32;
            let nb = k_dim / 32;
            let grid_q = ((nb + 3) / 4) as u32;
            ctx.launch(f_quant, (grid_q, 1, 1), (128, 1, 1), 0, &mut [
                (&x_dev as *const u64) as *mut c_void,
                (&x_q8_dev as *const u64) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let f_m1 = ctx.get_fn(module, &format!("{kprefix}_m1"))?;
            let warps_per_cta = 4u32;
            let rows_per_warp = 2u32;
            let grid_g = (n_dim as u32).div_ceil(warps_per_cta * rows_per_warp);
            ctx.launch(f_m1, (grid_g, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
                (&w_dev as *const u64) as *mut c_void,
                (&x_q8_dev as *const u64) as *mut c_void,
                (&y_dev as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
                (&mut k_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let mut y_bytes = vec![0u8; n_dim * 4];
            ctx.dtoh_sync(&mut y_bytes, y_dev)?;
            let mut max_rel = 0f32;
            let mut max_abs = 0f32;
            let mut row_f32 = vec![0f32; k_dim];
            for r in 0..64.min(n_dim) {
                dequant_row(&wbytes[r * row_bytes..(r + 1) * row_bytes], info.ggml_type, k_dim, &mut row_f32);
                let mut ref_v = 0f32;
                for c in 0..k_dim { ref_v += row_f32[c] * x_host[c]; }
                let got_v = f32::from_le_bytes(y_bytes[r * 4..r * 4 + 4].try_into().unwrap());
                let diff = (got_v - ref_v).abs();
                max_abs = max_abs.max(diff);
                max_rel = max_rel.max(diff / ref_v.abs().max(1e-3));
            }
            println!("\n=== {label} [{n_dim} x {k_dim}] ({:.1} MB) | parity max_abs={max_abs:.5} max_rel={:.2}% ===",
                wbytes.len() as f64 / 1e6, max_rel * 100.0);
        }

        // Speed sweep M = 1, 2, 4, 8
        for m in [1usize, 2, 4, 8] {
            let f_m = ctx.get_fn(module, &format!("{kprefix}_m{m}"))?;
            let rows_per_warp: u32 = if m <= 2 { 2 } else { 1 };
            let warps_per_cta = 4u32;
            let grid_g = (n_dim as u32).div_ceil(warps_per_cta * rows_per_warp);
            let nb = k_dim / 32;
            let grid_q = ((m * nb + 3) / 4) as u32;
            let mut k_i = k_dim as i32;
            let mut m_i = m as i32;
            let mut n_i = n_dim as i32;

            // warmup
            for _ in 0..5 {
                ctx.launch(f_quant, (grid_q, 1, 1), (128, 1, 1), 0, &mut [
                    (&x_dev as *const u64) as *mut c_void,
                    (&x_q8_dev as *const u64) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                ctx.launch(f_m, (grid_g, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
                    (&w_dev as *const u64) as *mut c_void,
                    (&x_q8_dev as *const u64) as *mut c_void,
                    (&y_dev as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            ctx.sync()?;
            let iters = if n_dim > 20000 { 20 } else { 100 };
            ctx.record_event(ev_s)?;
            for _ in 0..iters {
                ctx.launch(f_m, (grid_g, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
                    (&w_dev as *const u64) as *mut c_void,
                    (&x_q8_dev as *const u64) as *mut c_void,
                    (&y_dev as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            ctx.record_event(ev_e)?;
            ctx.sync()?;
            let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / iters as f64;
            let gb_s = (wbytes.len() as f64 / 1e9) / (ms / 1e3);
            println!("  M={m}: {ms:.4} ms | {gb_s:.1} GB/s ({:.1}% of 672 GB/s)", gb_s / 672.0 * 100.0);
        }

        // Test M=8 candidate kernels (cold VRAM with bubble-free L2 flush + parity check!)
        // (name, rows_per_cta, warps_per_cta)
        let candidates: Vec<(&str, u32, u32)> = match kprefix {
            "gemm_q8_0" => vec![
                ("gemm_q8_0_m8_smem", 4, 4),
                ("gemm_q8_0_m8_2t", 4, 4),
            ],
            "gemm_q4_0" => vec![
                ("gemm_q4_0_m8_fast", 4, 4),
            ],
            "gemm_q4_k" => vec![
                ("gemm_q4_k_m8", 4, 4),
            ],
            "gemm_q6_k" => vec![
                ("gemm_q6_k_m8", 4, 4),
                ("gemm_q6_k_m8_16t_opt", 4, 4),
            ],
            _ => vec![],
        };
        if !candidates.is_empty() {
            // Compute M=8 ref on rows 0..32 of m=0 and m=7 for strict parity check
            let mut ref_m0 = [0f32; 32];
            let mut ref_m7 = [0f32; 32];
            let mut row_f32 = vec![0f32; k_dim];
            for r in 0..32.min(n_dim) {
                dequant_row(&wbytes[r * row_bytes..(r + 1) * row_bytes], info.ggml_type, k_dim, &mut row_f32);
                let mut s0 = 0f32;
                let mut s7 = 0f32;
                for c in 0..k_dim {
                    s0 += row_f32[c] * x_host[c];
                    s7 += row_f32[c] * x_host[7 * k_dim + c];
                }
                ref_m0[r] = s0;
                ref_m7[r] = s7;
            }
            for (cname, rows_per_cta, warps_per_cta) in candidates {
                let f_c = ctx.get_fn(module, cname)?;
                let grid_g = (n_dim as u32).div_ceil(rows_per_cta);
                let mut k_i = k_dim as i32;
                let mut m_i = 8i32;
                let mut n_i = n_dim as i32;
                ctx.zero_async(y_dev, m_max * n_dim * 4)?;
                ctx.launch(f_c, (grid_g, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
                    (&w_dev as *const u64) as *mut c_void,
                    (&x_q8_dev as *const u64) as *mut c_void,
                    (&y_dev as *const u64) as *mut c_void,
                    (&mut n_i as *mut i32) as *mut c_void,
                    (&mut k_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                let mut yb = vec![0u8; 8 * n_dim * 4];
                ctx.dtoh_sync(&mut yb, y_dev)?;
                let mut max_rel = 0f32;
                for r in 0..32.min(n_dim) {
                    let g0 = f32::from_le_bytes(yb[r * 4..r * 4 + 4].try_into().unwrap());
                    let g7 = f32::from_le_bytes(yb[(7 * n_dim + r) * 4..(7 * n_dim + r) * 4 + 4].try_into().unwrap());
                    max_rel = max_rel.max((g0 - ref_m0[r]).abs() / ref_m0[r].abs().max(1e-3));
                    max_rel = max_rel.max((g7 - ref_m7[r]).abs() / ref_m7[r].abs().max(1e-3));
                }

                // Cold-VRAM timing: bubble-free GPU-queued L2 flush before every launch!
                let iters = if n_dim > 20000 { 12 } else { 40 };
                flush_l2()?;
                ctx.sync()?;
                let mut sum_ms = 0.0f64;
                for _ in 0..iters {
                    flush_l2()?;
                    ctx.record_event(ev_s)?;
                    ctx.launch(f_c, (grid_g, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
                        (&w_dev as *const u64) as *mut c_void,
                        (&x_q8_dev as *const u64) as *mut c_void,
                        (&y_dev as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void,
                    ])?;
                    ctx.record_event(ev_e)?;
                    ctx.sync()?;
                    sum_ms += ctx.elapsed_ms(ev_s, ev_e)? as f64;
                }
                let ms = sum_ms / iters as f64;
                let gb_s = (wbytes.len() as f64 / 1e9) / (ms / 1e3);
                println!(
                    "  COLD {cname:22}: {ms:.4} ms | {gb_s:5.1} GB/s ({:4.1}%) | max_rel={:.2}%",
                    gb_s / 672.0 * 100.0,
                    max_rel * 100.0
                );
            }
        }

        ctx.free(w_dev);
        ctx.free(x_dev);
        ctx.free(x_q8_dev);
        ctx.free(y_dev);
    }

    ctx.free(flush_dev);
    ctx.destroy_event(ev_s);
    ctx.destroy_event(ev_e);
    ctx.unload_module(module);
    Ok(())
}
