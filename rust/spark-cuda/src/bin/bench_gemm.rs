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
    let _gpu_lock = spark_cuda::gpu_lock::GpuLease::acquire(0, "bench-gemm")?;
    let ctx = CudaContext::new(0)?;
    let (free, total) = ctx.mem_info()?;
    println!("CUDA ready! free={:.1} MiB / total={:.1} MiB", free as f64 / 1048576.0, total as f64 / 1048576.0);

    let arch = ctx.arch_string()?;
    let t0 = std::time::Instant::now();
    let module = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    println!("NVRTC compiled kernels.cu -> {arch} in {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);

    let f_quant = ctx.get_fn(module, "quant_q8_1_f32")?;

    let mut tgt = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf")?;
    let mut dft = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark-Q4_0.gguf")?;

    let cases = [
        ("target ffn_gate (Q4_K)", true, "blk.0.ffn_gate.weight", "gemm_q4_k"),
        ("target ffn_down (Q4_K)", true, "blk.4.ffn_down.weight", "gemm_q4_k"),
        ("target attn_qkv (Q4_K)", true, "blk.4.attn_qkv.weight", "gemm_q4_k"),
        ("target attn_out (Q8_0)", true, "blk.0.attn_output.weight", "gemm_q8_0"),
        ("target lm_head  (Q8_0)", true, "output.weight", "gemm_q8_0"),
        ("draft  ffn_gate (Q4_0)", false, "blk.0.ffn_gate.weight", "gemm_q4_0"),
        ("draft  ffn_down (Q4_0)", false, "blk.0.ffn_down.weight", "gemm_q4_0"),
        ("draft  attn_q   (Q4_0)", false, "blk.0.attn_q.weight", "gemm_q4_0"),
    ];

    let ev_s = ctx.create_event()?;
    let ev_e = ctx.create_event()?;

    // 96 MiB L2 flush buffer (2x RTX 4070 Ti SUPER's 48 MiB L2)
    let f_flush = ctx.get_fn(module, "flush_l2_u4")?;
    let f_read = ctx.get_fn(module, "bench_read_u4")?;
    let f_repack_q4k = ctx.get_fn(module, "repack_q4_k_to_mma")?;
    let f_repack_q80 = ctx.get_fn(module, "repack_q8_0_to_mma")?;
    let f_repack_q40 = ctx.get_fn(module, "repack_q4_0_to_mma")?;
    let flush_u4 = (96usize * 1024 * 1024) / 16;
    let flush_dev = ctx.alloc(flush_u4 * 16)?;
    let dummy_out = ctx.alloc(256)?;
    let flush_l2 = || -> Result<(), String> {
        let mut n_u4 = flush_u4 as i32;
        ctx.launch(f_flush, ((flush_u4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&flush_dev as *const u64) as *mut c_void,
            (&mut n_u4 as *mut i32) as *mut c_void,
        ])
    };

    // Measure pure DRAM read ceiling (cold L2) across buffer sizes
    println!("\n=== Pure uint4 streaming read ceiling (cold L2) ===");
    for sz_bytes in [8_847_360usize, 11_141_120, 14_745_600, 21_504_000, 356_515_840] {
        let buf = ctx.alloc(sz_bytes)?;
        ctx.zero_async(buf, sz_bytes)?;
        ctx.sync()?;
        let n_u4 = (sz_bytes / 16) as i32;
        let grid = ((sz_bytes / 16) as u32).div_ceil(256 * 4).min(2048);
        let iters = if sz_bytes > 100_000_000 { 12 } else { 40 };
        let mut sum_ms = 0.0f64;
        for _ in 0..iters {
            flush_l2()?;
            ctx.record_event(ev_s)?;
            let mut n_i = n_u4;
            ctx.launch(f_read, (grid, 1, 1), (256, 1, 1), 0, &mut [
                (&buf as *const u64) as *mut c_void,
                (&dummy_out as *const u64) as *mut c_void,
                (&mut n_i as *mut i32) as *mut c_void,
            ])?;
            ctx.record_event(ev_e)?;
            ctx.sync()?;
            sum_ms += ctx.elapsed_ms(ev_s, ev_e)? as f64;
        }
        let ms = sum_ms / iters as f64;
        let gb_s = (sz_bytes as f64 / 1e9) / (ms / 1e3);
        println!("  READ {:6.2} MB: {ms:.4} ms | {gb_s:5.1} GB/s ({:4.1}% of 672)", sz_bytes as f64 / 1e6, gb_s / 672.0 * 100.0);
        ctx.free(buf);
    }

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
                ("gemm_q8_0_m8_2t", 4, 4),
                ("gemm_q8_0_m8_mma_sk4", 16, 4),
                ("gemm_q8_0_m8_mma_sk8", 16, 8),
            ],
            "gemm_q4_0" => vec![
                ("gemm_q4_0_m8_fast", 4, 4),
                ("gemm_q4_0_m8_mma_2t2w", 32, 4),
                ("gemm_q4_0_m8_mma_sk4", 16, 4),
                ("gemm_q4_0_m8_mma_sk8", 16, 8),
            ],
            "gemm_q4_k" => vec![
                ("gemm_q4_k_m8", 4, 4),
                ("gemm_q4_k_m8_mma_2t2w", 32, 4),
                ("gemm_q4_k_m8_mma_sk4", 16, 4),
                ("gemm_q4_k_m8_mma_sk8", 16, 8),
            ],
            "gemm_q6_k" => vec![
                ("gemm_q6_k_m8_16t_opt", 4, 4),
            ],
            _ => vec![],
        };
        if !candidates.is_empty() {
            // Allocate ring strictly > 96 MiB (2x 48 MiB L2) for bubble-free true DRAM streaming!
            let ring_n = if wbytes.len() > 100_000_000 {
                1usize
            } else {
                (96usize * 1024 * 1024).div_ceil(wbytes.len()).max(2).min(12)
            };
            let mut w_ring = vec![w_dev];
            for _ in 1..ring_n {
                let wr = ctx.alloc(wbytes.len())?;
                ctx.dtod_async(wr, w_dev, wbytes.len())?;
                w_ring.push(wr);
            }
            ctx.sync()?;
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
            // Allocate repacked MMA buffers (exact same total bytes: 0% extra VRAM!)
            let mut w_qs_ring: Vec<u64> = Vec::new();
            let mut w_hdr_ring: Vec<u64> = Vec::new();
            if kprefix == "gemm_q4_k" {
                let nsb = k_dim / 256;
                let n_tiles = n_dim / 16;
                let qs_bytes = n_tiles * nsb * 128 * 16;
                let hdr_bytes = n_tiles * nsb * 16 * 16;
                let total_u4 = (n_tiles * nsb * 128) as u32;
                let mut n_i = n_dim as i32;
                let mut k_i = k_dim as i32;
                for r in 0..ring_n {
                    let qd = ctx.alloc(qs_bytes)?;
                    let hd = ctx.alloc(hdr_bytes)?;
                    let src = w_ring[r];
                    ctx.launch(f_repack_q4k, (total_u4.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&src as *const u64) as *mut c_void,
                        (&qd as *const u64) as *mut c_void,
                        (&hd as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                    ])?;
                    w_qs_ring.push(qd);
                    w_hdr_ring.push(hd);
                }
                ctx.sync()?;
            } else if kprefix == "gemm_q8_0" && n_dim < 50000 {
                let nb = k_dim / 32;
                let n_tiles = n_dim / 16;
                let qs_bytes = n_tiles * nb * 32 * 16;
                let d_bytes = n_tiles * nb * 16 * 2;
                let total = (n_tiles * nb * 32) as u32;
                let mut n_i = n_dim as i32;
                let mut k_i = k_dim as i32;
                for r in 0..ring_n {
                    let qd = ctx.alloc(qs_bytes)?;
                    let hd = ctx.alloc(d_bytes)?;
                    let src = w_ring[r];
                    ctx.launch(f_repack_q80, (total.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&src as *const u64) as *mut c_void,
                        (&qd as *const u64) as *mut c_void,
                        (&hd as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                    ])?;
                    w_qs_ring.push(qd);
                    w_hdr_ring.push(hd);
                }
                ctx.sync()?;
            } else if kprefix == "gemm_q4_0" {
                let nb = k_dim / 32;
                let n_tiles = n_dim / 16;
                let qs_bytes = n_tiles * nb * 32 * 8;
                let d_bytes = n_tiles * nb * 16 * 2;
                let total = (n_tiles * nb * 32) as u32;
                let mut n_i = n_dim as i32;
                let mut k_i = k_dim as i32;
                for r in 0..ring_n {
                    let qd = ctx.alloc(qs_bytes)?;
                    let hd = ctx.alloc(d_bytes)?;
                    let src = w_ring[r];
                    ctx.launch(f_repack_q40, (total.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                        (&src as *const u64) as *mut c_void,
                        (&qd as *const u64) as *mut c_void,
                        (&hd as *const u64) as *mut c_void,
                        (&mut n_i as *mut i32) as *mut c_void,
                        (&mut k_i as *mut i32) as *mut c_void,
                    ])?;
                    w_qs_ring.push(qd);
                    w_hdr_ring.push(hd);
                }
                ctx.sync()?;
            }
            for (cname, rows_per_cta, warps_per_cta) in candidates {
                let f_c = ctx.get_fn(module, cname)?;
                let is_mma = cname.contains("_mma_");
                if is_mma && w_qs_ring.is_empty() { continue; }
                let grid_g = (n_dim as u32).div_ceil(rows_per_cta);
                let k_i = k_dim as i32;
                let n_i = n_dim as i32;
                let launch_c = |r_idx: usize, m_val: i32| -> Result<(), String> {
                    let mut nv = n_i;
                    let mut kv = k_i;
                    let mut mv = m_val;
                    if is_mma {
                        let qd = w_qs_ring[r_idx];
                        let hd = w_hdr_ring[r_idx];
                        ctx.launch(f_c, (grid_g, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
                            (&qd as *const u64) as *mut c_void,
                            (&hd as *const u64) as *mut c_void,
                            (&x_q8_dev as *const u64) as *mut c_void,
                            (&y_dev as *const u64) as *mut c_void,
                            (&mut nv as *mut i32) as *mut c_void,
                            (&mut kv as *mut i32) as *mut c_void,
                            (&mut mv as *mut i32) as *mut c_void,
                        ])
                    } else {
                        let wp = w_ring[r_idx];
                        ctx.launch(f_c, (grid_g, 1, 1), (warps_per_cta * 32, 1, 1), 0, &mut [
                            (&wp as *const u64) as *mut c_void,
                            (&x_q8_dev as *const u64) as *mut c_void,
                            (&y_dev as *const u64) as *mut c_void,
                            (&mut nv as *mut i32) as *mut c_void,
                            (&mut kv as *mut i32) as *mut c_void,
                            (&mut mv as *mut i32) as *mut c_void,
                        ])
                    }
                };
                ctx.zero_async(y_dev, m_max * n_dim * 4)?;
                launch_c(0, 8)?;
                let mut yb = vec![0u8; 8 * n_dim * 4];
                ctx.dtoh_sync(&mut yb, y_dev)?;
                let mut max_rel = 0f32;
                for r in 0..32.min(n_dim) {
                    let g0 = f32::from_le_bytes(yb[r * 4..r * 4 + 4].try_into().unwrap());
                    let g7 = f32::from_le_bytes(yb[(7 * n_dim + r) * 4..(7 * n_dim + r) * 4 + 4].try_into().unwrap());
                    max_rel = max_rel.max((g0 - ref_m0[r]).abs() / ref_m0[r].abs().max(1e-3));
                    max_rel = max_rel.max((g7 - ref_m7[r]).abs() / ref_m7[r].abs().max(1e-3));
                }
                // Full-matrix parity vs baseline m8 across ALL (m, r) for M=4 and M=8!
                if is_mma {
                    let ref_name = format!("{kprefix}_m8");
                    let f_ref = ctx.get_fn(module, &ref_name)?;
                    let y_ref = ctx.alloc(m_max * n_dim * 4)?;
                    for m_chk in [4i32, 8i32] {
                        let wp0 = w_ring[0];
                        let mut nv = n_i;
                        let mut kv = k_i;
                        let mut mv = m_chk;
                        ctx.zero_async(y_ref, m_max * n_dim * 4)?;
                        ctx.zero_async(y_dev, m_max * n_dim * 4)?;
                        ctx.launch(f_ref, ((n_dim as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                            (&wp0 as *const u64) as *mut c_void,
                            (&x_q8_dev as *const u64) as *mut c_void,
                            (&y_ref as *const u64) as *mut c_void,
                            (&mut nv as *mut i32) as *mut c_void,
                            (&mut kv as *mut i32) as *mut c_void,
                            (&mut mv as *mut i32) as *mut c_void,
                        ])?;
                        launch_c(0, m_chk)?;
                        let mut rb = vec![0u8; (m_chk as usize) * n_dim * 4];
                        let mut gb = vec![0u8; (m_chk as usize) * n_dim * 4];
                        ctx.dtoh_sync(&mut rb, y_ref)?;
                        ctx.dtoh_sync(&mut gb, y_dev)?;
                        let mut fmax = 0f32;
                        for mm in 0..(m_chk as usize) {
                            for rr in 0..n_dim {
                                let off = (mm * n_dim + rr) * 4;
                                let rv = f32::from_le_bytes(rb[off..off + 4].try_into().unwrap());
                                let gv = f32::from_le_bytes(gb[off..off + 4].try_into().unwrap());
                                fmax = fmax.max((rv - gv).abs());
                            }
                        }
                        if fmax > 1e-4 {
                            println!("    [PARITY FAIL] {cname} M={m_chk}: max_abs_vs_{ref_name}={fmax:.6}");
                        }
                    }
                    ctx.free(y_ref);
                }

                // Cold-VRAM timing + STREAM ring timing
                let iters = if n_dim > 20000 { 12 } else { 40 };
                flush_l2()?;
                ctx.sync()?;
                let mut sum_ms = 0.0f64;
                for _ in 0..iters {
                    flush_l2()?;
                    ctx.record_event(ev_s)?;
                    launch_c(0, 8)?;
                    ctx.record_event(ev_e)?;
                    ctx.sync()?;
                    sum_ms += ctx.elapsed_ms(ev_s, ev_e)? as f64;
                }
                let ms = sum_ms / iters as f64;
                let gb_s = (wbytes.len() as f64 / 1e9) / (ms / 1e3);
                let mut stream_ms = ms;
                if ring_n > 1 {
                    let s_iters = 40usize;
                    for r in 0..ring_n {
                        launch_c(r, 8)?;
                    }
                    ctx.sync()?;
                    ctx.record_event(ev_s)?;
                    for it in 0..s_iters {
                        launch_c(it % ring_n, 8)?;
                    }
                    ctx.record_event(ev_e)?;
                    ctx.sync()?;
                    stream_ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / s_iters as f64;
                }
                let s_gbs = (wbytes.len() as f64 / 1e9) / (stream_ms / 1e3);
                let (regs, _lmem, smem) = ctx.func_stats(f_c).unwrap_or((-1, -1, -1));
                println!(
                    "  COLD {cname:28}: {ms:.4} ms ({gb_s:5.1}) | STREAM: {stream_ms:.4} ms ({s_gbs:5.1} GB/s, {:4.1}%) | regs={regs:3} smem={smem:5} | rel={:.2}%",
                    s_gbs / 672.0 * 100.0,
                    max_rel * 100.0
                );
            }
            for qd in w_qs_ring { ctx.free(qd); }
            for hd in w_hdr_ring { ctx.free(hd); }
            for wr in w_ring.into_iter().skip(1) {
                ctx.free(wr);
            }
        }

        ctx.free(w_dev);
        ctx.free(x_dev);
        ctx.free(x_q8_dev);
        ctx.free(y_dev);
    }

    ctx.free(dummy_out);
    ctx.free(flush_dev);
    ctx.destroy_event(ev_s);
    ctx.destroy_event(ev_e);
    ctx.unload_module(module);
    Ok(())
}
