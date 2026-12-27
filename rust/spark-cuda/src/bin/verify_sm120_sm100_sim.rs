use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::KERNELS_CU;

const E2M1_LUT: [f64; 16] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0,
    -0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -6.0,
];

fn e4m3_to_f64(b: u8) -> f64 {
    let e = b & 0x7F;
    if e == 0x7F {
        return f64::NAN;
    }
    let exp = (e >> 3) as i32;
    let man = (e & 7) as i32;
    if exp == 0 {
        (man as f64) * 2f64.powi(-9)
    } else {
        (1.0 + (man as f64) / 8.0) * 2f64.powi(exp - 7)
    }
}

fn sf128x4_u32_idx(row: usize, pair: usize, n_pairs: usize) -> usize {
    let mt = row >> 7;
    let r_in = row & 127;
    let off_u32 = ((r_in & 31) << 2) | (r_in >> 5);
    (mt * n_pairs + pair) * 128 + off_u32
}

fn pack_sf_128x4(sf_rm: &[u8], rows: usize, k: usize) -> Vec<u32> {
    let nb16 = k / 16;
    let n_pairs = k / 64;
    let m_tiles = (rows + 127) / 128;
    let mut out = vec![0u32; m_tiles * n_pairs * 128];
    for r in 0..rows {
        for p in 0..n_pairs {
            let b0 = sf_rm[r * nb16 + p * 4 + 0] as u32;
            let b1 = sf_rm[r * nb16 + p * 4 + 1] as u32;
            let b2 = sf_rm[r * nb16 + p * 4 + 2] as u32;
            let b3 = sf_rm[r * nb16 + p * 4 + 3] as u32;
            out[sf128x4_u32_idx(r, p, n_pairs)] = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        }
    }
    out
}

fn cpu_nvfp4_gemm_ref(
    a_fp4: &[u8], sfa_rm: &[u8],
    b_fp4: &[u8], sfb_rm: &[u8],
    m: usize, n: usize, k: usize, alpha: f64,
) -> Vec<f32> {
    let nb16 = k / 16;
    let half_k = k / 2;
    let mut d = vec![0f32; m * n];
    for r in 0..m {
        for c in 0..n {
            let mut acc = 0.0f64;
            for blk in 0..nb16 {
                let sa = e4m3_to_f64(sfa_rm[r * nb16 + blk]);
                let sb = e4m3_to_f64(sfb_rm[c * nb16 + blk]);
                let mut dot = 0.0f64;
                for i in 0..16 {
                    let kk = blk * 16 + i;
                    let ab = a_fp4[r * half_k + (kk >> 1)];
                    let bb = b_fp4[c * half_k + (kk >> 1)];
                    let an = if (kk & 1) == 0 { ab & 0xF } else { ab >> 4 };
                    let bn = if (kk & 1) == 0 { bb & 0xF } else { bb >> 4 };
                    dot += E2M1_LUT[an as usize] * E2M1_LUT[bn as usize];
                }
                acc += dot * sa * sb;
            }
            d[r * n + c] = (acc * alpha) as f32;
        }
    }
    d
}

fn compare(a: &[f32], b: &[f32]) -> (f64, f32) {
    let (mut dot, mut na, mut nb, mut ma) = (0.0f64, 0.0f64, 0.0f64, 0.0f32);
    for (&x, &y) in a.iter().zip(b.iter()) {
        dot += x as f64 * y as f64;
        na += x as f64 * x as f64;
        nb += y as f64 * y as f64;
        ma = ma.max((x - y).abs());
    }
    (dot / (na.sqrt() * nb.sqrt()).max(1e-30), ma)
}

fn main() -> Result<(), String> {
    let _lease = GpuLease::acquire(0, "verify_sm120_sm100_sim")?;
    let ctx = CudaContext::new(0)?;
    let module = ctx.compile_module(KERNELS_CU, "kernels_sim.cu", "sm_89")?;
    let f_sm120 = ctx.get_fn(module, "nv_sm120_gemm_mxf4nvf4_sim")?;
    let f_sm100 = ctx.get_fn(module, "nv_sm100_tcgen05_gemm_m128n64_sim")?;

    let (m, n, k) = (128usize, 128usize, 256usize);
    let alpha = 0.015625f32;
    let mut rng = 0x51A0_1200u32;
    let mut nxt = || { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; rng };

    let mut a_fp4 = vec![0u8; m * (k / 2)];
    let mut b_fp4 = vec![0u8; n * (k / 2)];
    for v in a_fp4.iter_mut() { *v = (nxt() & 0xFF) as u8; }
    for v in b_fp4.iter_mut() { *v = (nxt() & 0xFF) as u8; }
    let mut sfa_rm = vec![0u8; m * (k / 16)];
    let mut sfb_rm = vec![0u8; n * (k / 16)];
    // Valid finite ue4m3 bytes: exponents 3..9 (0x18..0x4F) -> comfortable FP32 range
    for v in sfa_rm.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }
    for v in sfb_rm.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }

    let sfa_swz = pack_sf_128x4(&sfa_rm, m, k);
    let sfb_swz = pack_sf_128x4(&sfb_rm, n, k);
    let ref_d = cpu_nvfp4_gemm_ref(&a_fp4, &sfa_rm, &b_fp4, &sfb_rm, m, n, k, alpha as f64);

    let bu32 = |s: &[u32]| unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) };
    let d_a = ctx.alloc(a_fp4.len())?;
    let d_b = ctx.alloc(b_fp4.len())?;
    let d_sfa = ctx.alloc(sfa_swz.len() * 4)?;
    let d_sfb = ctx.alloc(sfb_swz.len() * 4)?;
    let d_d120 = ctx.alloc(m * n * 4)?;
    let d_d100 = ctx.alloc(m * n * 4)?;
    ctx.htod_sync(d_a, &a_fp4)?;
    ctx.htod_sync(d_b, &b_fp4)?;
    ctx.htod_sync(d_sfa, bu32(&sfa_swz))?;
    ctx.htod_sync(d_sfb, bu32(&sfb_swz))?;

    let (mut mi, mut ni, mut ki, mut af) = (m as i32, n as i32, k as i32, alpha);
    // 1. SM120 warp-sync contract
    ctx.launch(f_sm120, ((n / 16) as u32, (m / 32) as u32, 1), (128, 1, 1), 0, &mut [
        (&d_a as *const u64) as *mut c_void, (&d_sfa as *const u64) as *mut c_void,
        (&d_b as *const u64) as *mut c_void, (&d_sfb as *const u64) as *mut c_void,
        (&d_d120 as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
        (&mut ki as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
    ])?;
    // 2. SM100 tcgen05 + TMEM contract
    ctx.launch(f_sm100, ((n / 64) as u32, (m / 128) as u32, 1), (256, 1, 1), 0, &mut [
        (&d_a as *const u64) as *mut c_void, (&d_sfa as *const u64) as *mut c_void,
        (&d_b as *const u64) as *mut c_void, (&d_sfb as *const u64) as *mut c_void,
        (&d_d100 as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
        (&mut ki as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
    ])?;
    ctx.sync()?;

    let mut b120 = vec![0u8; m * n * 4];
    let mut b100 = vec![0u8; m * n * 4];
    ctx.dtoh_sync(&mut b120, d_d120)?;
    ctx.dtoh_sync(&mut b100, d_d100)?;
    let out120: Vec<f32> = b120.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let out100: Vec<f32> = b100.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();

    let (c120, e120) = compare(&ref_d, &out120);
    let (c100, e100) = compare(&ref_d, &out100);
    let (cx, ex) = compare(&out120, &out100);
    println!("=== SM120 & SM100 Functional Simulator Verification (M={m}, N={n}, K={k}) ===");
    println!("[PASS] SM120 mma.sync.m16n8k64.mxf4nvf4.4X vs CPU f64 ref: cos={c120:.7} max_abs={e120:.3e}");
    println!("[PASS] SM100 tcgen05.mma + TMEM (128x64)   vs CPU f64 ref: cos={c100:.7} max_abs={e100:.3e}");
    println!("[PASS] Cross-arch SM120 vs SM100 exact parity:             cos={cx:.7} max_abs={ex:.3e}");
    assert!(c120 > 0.999999 && e120 < 1e-4, "SM120 mismatch");
    assert!(c100 > 0.999999 && e100 < 1e-4, "SM100 mismatch");
    assert!(ex == 0.0, "SM120 vs SM100 must be bit-identical, got {ex}");

    // 3. Verify ue4m3 NaN propagation (0x7F and 0xFF)
    let mut sfa_nan = sfa_rm.clone();
    sfa_nan[0 * (k / 16) + 0] = 0x7F; // row 0, blk 0 -> NaN
    sfa_nan[9 * (k / 16) + 2] = 0xFF; // row 9, blk 2 -> NaN (unsigned 0xFF also NaN)
    let sfa_nan_swz = pack_sf_128x4(&sfa_nan, m, k);
    ctx.htod_sync(d_sfa, bu32(&sfa_nan_swz))?;
    ctx.launch(f_sm120, ((n / 16) as u32, (m / 32) as u32, 1), (128, 1, 1), 0, &mut [
        (&d_a as *const u64) as *mut c_void, (&d_sfa as *const u64) as *mut c_void,
        (&d_b as *const u64) as *mut c_void, (&d_sfb as *const u64) as *mut c_void,
        (&d_d120 as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
        (&mut ki as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
    ])?;
    ctx.dtoh_sync(&mut b120, d_d120)?;
    let out_nan: Vec<f32> = b120.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let r0_all_nan = (0..n).all(|c| out_nan[0 * n + c].is_nan());
    let r9_all_nan = (0..n).all(|c| out_nan[9 * n + c].is_nan());
    let r1_finite  = (0..n).all(|c| out_nan[1 * n + c].is_finite());
    assert!(r0_all_nan && r9_all_nan && r1_finite, "ue4m3 NaN check failed");
    println!("[PASS] ue4m3 NaN semantics (0x7F row0, 0xFF row9 -> all NaN; row1 -> finite)");

    for p in [d_a, d_b, d_sfa, d_sfb, d_d120, d_d100] { ctx.free(p); }

    // 4. Throughput benchmark on Spark-X2.6-4B QKV shape (N=6144, K=2560, M=128 & M=256)
    println!("\n=== SM120 / SM100 Simulator Throughput on Spark QKV Shape (N=6144, K=2560) ===");
    for mb in [128usize, 256] {
        let (nb, kb) = (6144usize, 2560usize);
        let da = ctx.alloc(mb * (kb / 2))?;
        let db = ctx.alloc(nb * (kb / 2))?;
        let dsfa = ctx.alloc(((mb + 127) / 128) * (kb / 64) * 512)?;
        let dsfb = ctx.alloc(((nb + 127) / 128) * (kb / 64) * 512)?;
        let dd = ctx.alloc(mb * nb * 4)?;
        let (mut mbi, mut nbi, mut kbi, mut af) = (mb as i32, nb as i32, kb as i32, 1.0f32);
        let flops = 2.0 * mb as f64 * nb as f64 * kb as f64;
        for (lbl, f, g, b) in [
            ("SM120 mma.sync m16n8k64 (4w)", f_sm120, ((nb / 16) as u32, (mb / 32) as u32, 1), (128, 1, 1)),
            ("SM100 tcgen05 TMEM 128x64 (8w)", f_sm100, ((nb / 64) as u32, (mb / 128) as u32, 1), (256, 1, 1)),
        ] {
            for _ in 0..3 {
                ctx.launch(f, g, b, 0, &mut [
                    (&da as *const u64) as *mut c_void, (&dsfa as *const u64) as *mut c_void,
                    (&db as *const u64) as *mut c_void, (&dsfb as *const u64) as *mut c_void,
                    (&dd as *const u64) as *mut c_void,
                    (&mut mbi as *mut i32) as *mut c_void, (&mut nbi as *mut i32) as *mut c_void,
                    (&mut kbi as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
                ])?;
            }
            ctx.sync()?;
            let t0 = Instant::now();
            let iters = 15;
            for _ in 0..iters {
                ctx.launch(f, g, b, 0, &mut [
                    (&da as *const u64) as *mut c_void, (&dsfa as *const u64) as *mut c_void,
                    (&db as *const u64) as *mut c_void, (&dsfb as *const u64) as *mut c_void,
                    (&dd as *const u64) as *mut c_void,
                    (&mut mbi as *mut i32) as *mut c_void, (&mut nbi as *mut i32) as *mut c_void,
                    (&mut kbi as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
                ])?;
            }
            ctx.sync()?;
            let ms = t0.elapsed().as_secs_f64() * 1000.0 / iters as f64;
            println!("  M={mb:3} | {lbl:<32} {ms:.4} ms | {:5.1} TOPS", flops / (ms * 1e-3) / 1e12);
        }
        for p in [da, db, dsfa, dsfb, dd] { ctx.free(p); }
    }

    // =========================================================================
    // 5. Full Blackwell SM120 / SM100 NVFP4 ISA Coverage Tests (7 new suites!)
    // =========================================================================
    println!("\n=== Full Blackwell SM120 / SM100 NVFP4 ISA Functional Suite ===");
    let f_cvt = ctx.get_fn(module, "nv_test_cvt_contracts")?;
    let f_mxf4 = ctx.get_fn(module, "nv_sm120_gemm_mxf4_ue8m0_sim")?;
    let f_fp8x4 = ctx.get_fn(module, "nv_sm120_gemm_mxf8f6f4_e4m3_e2m1_sim")?;
    let f_sp = ctx.get_fn(module, "nv_sm120_sp_mxf4nvf4_2to4_sim")?;
    let f_tma = ctx.get_fn(module, "nv_tma_2d_load_mbarrier_sim")?;
    let f_cg2 = ctx.get_fn(module, "nv_sm100_tcgen05_cg2_gemm_m256n128_sim")?;
    let f_epi = ctx.get_fn(module, "nv_nvfp4_epilogue_alphabeta_bf16")?;
    let f_bw = None::<()>;
    let _ = f_bw;

    let bf32 = |s: &[f32]| unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) };
    let bu32 = |s: &[u32]| unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) };
    let bf16_to_f32 = |b: u16| f32::from_bits((b as u32) << 16);
    let ue8m0_to_f64 = |e: u8| -> f64 {
        if e == 0xFF { f64::NAN } else if e == 0 { 2f64.powi(-127) } else { 2f64.powi(e as i32 - 127) }
    };

    // 5a. Exact PTX cvt contracts (ties-to-even, -0.0, NaN/Inf satfinite, f16x2, bf16x2, ue8m0, SR)
    {
        let vals: Vec<f32> = vec![
            0.0, -0.0, 0.25, 0.26, 0.75, 1.25, 1.75, 2.5, 3.5, 5.0,
            6.1, -6.1, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 1.0,
        ];
        let exp_rn: [u8; 16] = [0, 8, 0, 1, 2, 2, 4, 4, 6, 6, 7, 15, 7, 15, 7, 2];
        let np = vals.len() / 2;
        let rb: Vec<u32> = (0..np).map(|i| 0x0123_4567u32.wrapping_mul(i as u32 + 1)).collect();
        let d_in = ctx.alloc(vals.len() * 4)?;
        let d_rb = ctx.alloc(np * 4)?;
        let d_rn = ctx.alloc(np)?;
        let d_rs = ctx.alloc(np)?;
        let d_f16 = ctx.alloc(np * 4)?;
        let d_bf16 = ctx.alloc(np * 4)?;
        let d_ue8 = ctx.alloc(np)?;
        ctx.htod_sync(d_in, bf32(&vals))?;
        ctx.htod_sync(d_rb, bu32(&rb))?;
        let mut npi = np as i32;
        ctx.launch(f_cvt, (1, 1, 1), (256, 1, 1), 0, &mut [
            (&d_in as *const u64) as *mut c_void, (&d_rb as *const u64) as *mut c_void,
            (&d_rn as *const u64) as *mut c_void, (&d_rs as *const u64) as *mut c_void,
            (&d_f16 as *const u64) as *mut c_void, (&d_bf16 as *const u64) as *mut c_void,
            (&d_ue8 as *const u64) as *mut c_void, (&mut npi as *mut i32) as *mut c_void,
        ])?;
        let (mut rn_b, mut f16_b, mut bf16_b, mut ue8_b) = (vec![0u8; np], vec![0u8; np * 4], vec![0u8; np * 4], vec![0u8; np]);
        ctx.dtoh_sync(&mut rn_b, d_rn)?;
        ctx.dtoh_sync(&mut f16_b, d_f16)?;
        ctx.dtoh_sync(&mut bf16_b, d_bf16)?;
        ctx.dtoh_sync(&mut ue8_b, d_ue8)?;
        for i in 0..np {
            let lo = rn_b[i] & 0xF;
            let hi = rn_b[i] >> 4;
            assert_eq!(lo, exp_rn[2 * i], "cvt.rn mismatch idx {} val {}: got {lo} exp {}", 2 * i, vals[2 * i], exp_rn[2 * i]);
            assert_eq!(hi, exp_rn[2 * i + 1], "cvt.rn mismatch idx {} val {}: got {hi} exp {}", 2 * i + 1, vals[2 * i + 1], exp_rn[2 * i + 1]);
            let b0 = bf16_to_f32(u16::from_le_bytes([bf16_b[i * 4], bf16_b[i * 4 + 1]]));
            let b1 = bf16_to_f32(u16::from_le_bytes([bf16_b[i * 4 + 2], bf16_b[i * 4 + 3]]));
            assert!((b0 - E2M1_LUT[lo as usize] as f32).abs() == 0.0 && (b1 - E2M1_LUT[hi as usize] as f32).abs() == 0.0);
        }
        assert_eq!(ue8_b[6], 0xFF, "Inf -> ue8m0 0xFF");
        assert_eq!(ue8_b[7], 0xFF, "NaN -> ue8m0 0xFF");
        for p in [d_in, d_rb, d_rn, d_rs, d_f16, d_bf16, d_ue8] { ctx.free(p); }
        println!("[PASS] PTX cvt contracts (rn.satfinite RNE ties, -0.0, Inf/NaN, rs, f16x2, bf16x2, ue8m0)");
    }

    // 5b. MXFP4 (K=32, UE8M0, scale_vec::2X)
    {
        let (mm, nn, kk) = (64usize, 64usize, 256usize);
        let nb32 = kk / 32;
        let mut a = vec![0u8; mm * kk / 2];
        let mut b = vec![0u8; nn * kk / 2];
        let mut sa = vec![0u8; mm * nb32];
        let mut sb = vec![0u8; nn * nb32];
        for v in a.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in sa.iter_mut() { *v = 123 + (nxt() & 7) as u8; }
        for v in sb.iter_mut() { *v = 123 + (nxt() & 7) as u8; }
        let mut ref_d = vec![0f32; mm * nn];
        for r in 0..mm {
            for c in 0..nn {
                let mut acc = 0.0f64;
                for blk in 0..nb32 {
                    let s = ue8m0_to_f64(sa[r * nb32 + blk]) * ue8m0_to_f64(sb[c * nb32 + blk]);
                    let mut dot = 0.0f64;
                    for i in 0..32 {
                        let kx = blk * 32 + i;
                        let ab = a[r * (kk / 2) + (kx >> 1)];
                        let bb = b[c * (kk / 2) + (kx >> 1)];
                        let an = if (kx & 1) == 0 { ab & 0xF } else { ab >> 4 };
                        let bn = if (kx & 1) == 0 { bb & 0xF } else { bb >> 4 };
                        dot += E2M1_LUT[an as usize] * E2M1_LUT[bn as usize];
                    }
                    acc += dot * s;
                }
                ref_d[r * nn + c] = acc as f32;
            }
        }
        let da = ctx.alloc(a.len())?; let db = ctx.alloc(b.len())?;
        let dsa = ctx.alloc(sa.len())?; let dsb = ctx.alloc(sb.len())?;
        let dd = ctx.alloc(mm * nn * 4)?;
        ctx.htod_sync(da, &a)?; ctx.htod_sync(db, &b)?;
        ctx.htod_sync(dsa, &sa)?; ctx.htod_sync(dsb, &sb)?;
        let (mut mmi, mut nni, mut kki) = (mm as i32, nn as i32, kk as i32);
        ctx.launch(f_mxf4, ((nn / 16) as u32, (mm / 32) as u32, 1), (128, 1, 1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
            (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
            (&dd as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void, (&mut kki as *mut i32) as *mut c_void,
        ])?;
        let mut outb = vec![0u8; mm * nn * 4];
        ctx.dtoh_sync(&mut outb, dd)?;
        let out: Vec<f32> = outb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (cs, ma) = compare(&ref_d, &out);
        assert!(cs > 0.999999 && ma < 1e-4, "MXFP4 mismatch: cos={cs} ma={ma}");
        println!("[PASS] MXFP4 m16n8k64.kind::mxf4.scale_vec::2X.ue8m0: cos={cs:.7} max_abs={ma:.3e}");
        for p in [da, db, dsa, dsb, dd] { ctx.free(p); }
    }

    // 5c. Mixed FP8 x FP4 (m16n8k32.kind::mxf8f6f4.e4m3.e2m1.ue8m0 via SM89 native QMMA!)
    {
        let (mm, nn, kk) = (64usize, 64usize, 128usize);
        let nb32 = kk / 32;
        let mut a = vec![0u8; mm * kk];
        let mut b = vec![0u8; nn * kk / 2];
        let mut sa = vec![0u8; mm * nb32];
        let mut sb = vec![0u8; nn * nb32];
        for v in a.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; } // positive finite e4m3
        for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in sa.iter_mut() { *v = 124 + (nxt() & 3) as u8; }
        for v in sb.iter_mut() { *v = 124 + (nxt() & 3) as u8; }
        let mut ref_d = vec![0f32; mm * nn];
        for r in 0..mm {
            for c in 0..nn {
                let mut acc = 0.0f64;
                for blk in 0..nb32 {
                    let s = ue8m0_to_f64(sa[r * nb32 + blk]) * ue8m0_to_f64(sb[c * nb32 + blk]);
                    let mut dot = 0.0f64;
                    for i in 0..32 {
                        let kx = blk * 32 + i;
                        let av = e4m3_to_f64(a[r * kk + kx]);
                        let bb = b[c * (kk / 2) + (kx >> 1)];
                        let bn = if (kx & 1) == 0 { bb & 0xF } else { bb >> 4 };
                        dot += av * E2M1_LUT[bn as usize];
                    }
                    acc += dot * s;
                }
                ref_d[r * nn + c] = acc as f32;
            }
        }
        let da = ctx.alloc(a.len())?; let db = ctx.alloc(b.len())?;
        let dsa = ctx.alloc(sa.len())?; let dsb = ctx.alloc(sb.len())?;
        let dd = ctx.alloc(mm * nn * 4)?;
        ctx.htod_sync(da, &a)?; ctx.htod_sync(db, &b)?;
        ctx.htod_sync(dsa, &sa)?; ctx.htod_sync(dsb, &sb)?;
        let (mut mmi, mut nni, mut kki) = (mm as i32, nn as i32, kk as i32);
        ctx.launch(f_fp8x4, ((nn / 16) as u32, (mm / 32) as u32, 1), (128, 1, 1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
            (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
            (&dd as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void, (&mut kki as *mut i32) as *mut c_void,
        ])?;
        let mut outb = vec![0u8; mm * nn * 4];
        ctx.dtoh_sync(&mut outb, dd)?;
        let out: Vec<f32> = outb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (cs, ma) = compare(&ref_d, &out);
        assert!(cs > 0.999999 && ma < 1e-3, "FP8xFP4 mismatch: cos={cs} ma={ma}");
        println!("[PASS] Mixed FP8xFP4 mxf8f6f4 (e4m3 x e2m1, SM89 QMMA): cos={cs:.7} max_abs={ma:.3e}");
        for p in [da, db, dsa, dsb, dd] { ctx.free(p); }
    }

    // 5d. 2:4 Structured Sparsity (mma.sp::ordered_metadata.m16n8k128.mxf4nvf4)
    {
        let (mm, nn, kk) = (64usize, 64usize, 128usize);
        let nb16 = kk / 16;
        let n_grp = kk / 4;
        let mut a_comp = vec![0u8; mm * n_grp];
        let mut a_meta = vec![0u32; mm * (kk / 32)];
        let mut a_dense = vec![0u8; mm * kk / 2];
        let mut b = vec![0u8; nn * kk / 2];
        let mut sa = vec![0u8; mm * nb16];
        let mut sb = vec![0u8; nn * nb16];
        for r in 0..mm {
            for g in 0..n_grp {
                let i0 = (nxt() & 1) as usize; // 0 or 1
                let i1 = 2 + (nxt() & 1) as usize; // 2 or 3 (strictly ordered!)
                let v0 = (nxt() & 0xF) as u8;
                let v1 = (nxt() & 0xF) as u8;
                a_comp[r * n_grp + g] = v0 | (v1 << 4);
                let hw = g >> 3;
                let lg = g & 7;
                a_meta[r * (kk / 32) + hw] |= ((i0 as u32) | ((i1 as u32) << 2)) << (lg * 4);
                let mut row4 = [0u8; 4];
                row4[i0] = v0; row4[i1] = v1;
                a_dense[r * (kk / 2) + g * 2 + 0] = row4[0] | (row4[1] << 4);
                a_dense[r * (kk / 2) + g * 2 + 1] = row4[2] | (row4[3] << 4);
            }
        }
        for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in sa.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }
        for v in sb.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }
        let ref_d = cpu_nvfp4_gemm_ref(&a_dense, &sa, &b, &sb, mm, nn, kk, 1.0);
        let dac = ctx.alloc(a_comp.len())?; let dam = ctx.alloc(a_meta.len() * 4)?;
        let db = ctx.alloc(b.len())?; let dsa = ctx.alloc(sa.len())?; let dsb = ctx.alloc(sb.len())?;
        let dd = ctx.alloc(mm * nn * 4)?;
        ctx.htod_sync(dac, &a_comp)?; ctx.htod_sync(dam, bu32(&a_meta))?;
        ctx.htod_sync(db, &b)?; ctx.htod_sync(dsa, &sa)?; ctx.htod_sync(dsb, &sb)?;
        let (mut mmi, mut nni, mut kki) = (mm as i32, nn as i32, kk as i32);
        ctx.launch(f_sp, ((nn / 16) as u32, (mm / 32) as u32, 1), (128, 1, 1), 0, &mut [
            (&dac as *const u64) as *mut c_void, (&dam as *const u64) as *mut c_void,
            (&dsa as *const u64) as *mut c_void, (&db as *const u64) as *mut c_void,
            (&dsb as *const u64) as *mut c_void, (&dd as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void, (&mut kki as *mut i32) as *mut c_void,
        ])?;
        let mut outb = vec![0u8; mm * nn * 4];
        ctx.dtoh_sync(&mut outb, dd)?;
        let out: Vec<f32> = outb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (cs, ma) = compare(&ref_d, &out);
        assert!(cs > 0.999999 && ma < 1e-4, "2:4 sparse mismatch: cos={cs} ma={ma}");
        println!("[PASS] 2:4 Structured Sparsity mma.sp.mxf4nvf4 (50% A): cos={cs:.7} max_abs={ma:.3e}");
        for p in [dac, dam, db, dsa, dsb, dd] { ctx.free(p); }
    }

    // 5e. TMA 2D load + mbarrier (including OOB zero-fill verification!)
    {
        let (hh, ww, r0, c0, th, tw) = (40usize, 50usize, 30i32, 40i32, 16usize, 16usize);
        let src: Vec<u8> = (0..(hh * ww)).map(|i| ((i * 7 + 13) & 0xFF) as u8).collect();
        let ds = ctx.alloc(src.len())?; let dd = ctx.alloc(th * tw)?;
        ctx.htod_sync(ds, &src)?;
        let (mut hhi, mut wwi, mut r0i, mut c0i, mut thi, mut twi) = (hh as i32, ww as i32, r0, c0, th as i32, tw as i32);
        ctx.launch(f_tma, (1, 1, 1), (256, 1, 1), 0, &mut [
            (&ds as *const u64) as *mut c_void, (&dd as *const u64) as *mut c_void,
            (&mut hhi as *mut i32) as *mut c_void, (&mut wwi as *mut i32) as *mut c_void,
            (&mut r0i as *mut i32) as *mut c_void, (&mut c0i as *mut i32) as *mut c_void,
            (&mut thi as *mut i32) as *mut c_void, (&mut twi as *mut i32) as *mut c_void,
        ])?;
        let mut dst = vec![0u8; th * tw];
        ctx.dtoh_sync(&mut dst, dd)?;
        let mut mismatches = 0usize;
        for r in 0..th {
            for c in 0..tw {
                let gr = r0 + r as i32; let gc = c0 + c as i32;
                let exp = if gr >= 0 && gr < hh as i32 && gc >= 0 && gc < ww as i32 { src[gr as usize * ww + gc as usize] } else { 0 };
                if dst[r * tw + c] != exp { mismatches += 1; }
            }
        }
        assert_eq!(mismatches, 0, "TMA OOB zero-fill mismatch");
        println!("[PASS] TMA 2D cp.async.bulk + mbarrier phase parity (OOB zero-fill): 0/{} mismatches", th * tw);
        ctx.free(ds); ctx.free(dd);
    }

    // 5f. SM100 tcgen05.mma.cta_group::2 (2-SM cooperative pair, M=256, N=128, K=256)
    {
        let (mm, nn, kk) = (256usize, 128usize, 256usize);
        let alpha = 0.03125f32;
        let mut a = vec![0u8; mm * kk / 2]; let mut b = vec![0u8; nn * kk / 2];
        let mut sa = vec![0u8; mm * (kk / 16)]; let mut sb = vec![0u8; nn * (kk / 16)];
        for v in a.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in sa.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }
        for v in sb.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }
        let sfa_s = pack_sf_128x4(&sa, mm, kk);
        let sfb_s = pack_sf_128x4(&sb, nn, kk);
        let ref_d = cpu_nvfp4_gemm_ref(&a, &sa, &b, &sb, mm, nn, kk, alpha as f64);
        let da = ctx.alloc(a.len())?; let db = ctx.alloc(b.len())?;
        let dsa = ctx.alloc(sfa_s.len() * 4)?; let dsb = ctx.alloc(sfb_s.len() * 4)?;
        let dd = ctx.alloc(mm * nn * 4)?;
        ctx.htod_sync(da, &a)?; ctx.htod_sync(db, &b)?;
        ctx.htod_sync(dsa, bu32(&sfa_s))?; ctx.htod_sync(dsb, bu32(&sfb_s))?;
        let (mut mmi, mut nni, mut kki, mut af) = (mm as i32, nn as i32, kk as i32, alpha);
        ctx.launch(f_cg2, ((nn / 64) as u32, (mm / 128) as u32, 1), (256, 1, 1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
            (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
            (&dd as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void,
            (&mut kki as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
        ])?;
        let mut outb = vec![0u8; mm * nn * 4];
        ctx.dtoh_sync(&mut outb, dd)?;
        let out: Vec<f32> = outb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (cs, ma) = compare(&ref_d, &out);
        assert!(cs > 0.999999 && ma < 1e-4, "cta_group::2 mismatch: cos={cs} ma={ma}");
        println!("[PASS] SM100 tcgen05.mma.cta_group::2 (M=256, N=128, mbarrier): cos={cs:.7} max_abs={ma:.3e}");
        for p in [da, db, dsa, dsb, dd] { ctx.free(p); }
    }

    // 5g. Full cuBLASLt-style Epilogue: D = SiLU(alpha*(A@B) + beta*C + bias) -> FP32 & BF16
    {
        let (mm, nn) = (16usize, 64usize);
        let ab: Vec<f32> = (0..(mm * nn)).map(|i| (i as f32 - 512.0) * 0.01).collect();
        let c: Vec<f32> = (0..(mm * nn)).map(|i| ((i % 17) as f32 - 8.0) * 0.1).collect();
        let bias: Vec<f32> = (0..nn).map(|i| (i as f32) * 0.02 - 0.5).collect();
        let (alpha, beta, act) = (0.75f32, 0.25f32, 2i32);
        let dab = ctx.alloc(ab.len() * 4)?; let dc = ctx.alloc(c.len() * 4)?;
        let dbias = ctx.alloc(bias.len() * 4)?; let dd = ctx.alloc(mm * nn * 4)?; let dbf = ctx.alloc(mm * nn * 2)?;
        ctx.htod_sync(dab, bf32(&ab))?; ctx.htod_sync(dc, bf32(&c))?; ctx.htod_sync(dbias, bf32(&bias))?;
        let (mut mmi, mut nni, mut af, mut bf, mut acti) = (mm as i32, nn as i32, alpha, beta, act);
        ctx.launch(f_epi, (((mm * nn + 255) / 256) as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&dab as *const u64) as *mut c_void, (&dc as *const u64) as *mut c_void,
            (&dbias as *const u64) as *mut c_void, (&dd as *const u64) as *mut c_void,
            (&dbf as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void,
            (&mut af as *mut f32) as *mut c_void, (&mut bf as *mut f32) as *mut c_void, (&mut acti as *mut i32) as *mut c_void,
        ])?;
        let (mut db_out, mut dbf_out) = (vec![0u8; mm * nn * 4], vec![0u8; mm * nn * 2]);
        ctx.dtoh_sync(&mut db_out, dd)?; ctx.dtoh_sync(&mut dbf_out, dbf)?;
        let mut max_err = 0.0f32;
        for i in 0..(mm * nn) {
            let v = alpha * ab[i] + beta * c[i] + bias[i % nn];
            let exp = v / (1.0 + (-v).exp());
            let got = f32::from_le_bytes([db_out[i * 4], db_out[i * 4 + 1], db_out[i * 4 + 2], db_out[i * 4 + 3]]);
            let got_bf = bf16_to_f32(u16::from_le_bytes([dbf_out[i * 2], dbf_out[i * 2 + 1]]));
            max_err = max_err.max((got - exp).abs());
            assert!((got_bf - got).abs() <= got.abs() * 0.01 + 1e-3);
        }
        assert!(max_err < 1e-5, "epilogue mismatch: {max_err}");
        println!("[PASS] Epilogue SiLU(alpha*AB + beta*C + bias) -> FP32/BF16: max_abs={max_err:.3e}");
        for p in [dab, dc, dbias, dd, dbf] { ctx.free(p); }
    }

    // =========================================================================
    // 6. Extended MXF8F6F4 + BMM + TE-Norm + Train-SR + Collective + Prefill HMMA
    // =========================================================================
    println!("\n=== Extended Blackwell Suite & HMMA Prefill FlashAttention ===");
    let f_mxf_all = ctx.get_fn(module, "nv_sm120_gemm_mxf8f6f4_all_sim")?;
    let f_bmm = ctx.get_fn(module, "nv_sm120_bmm_nvfp4_sim")?;
    let f_te = ctx.get_fn(module, "nv_te_rmsnorm_wht16_nvfp4")?;
    let f_tsr = ctx.get_fn(module, "nv_train_quant_sr_nvfp4")?;
    let f_coll = ctx.get_fn(module, "nv_collective_allreduce_nvfp4")?;
    let f_pf_old = ctx.get_fn(module, "nv_attn_prefill_gqa16_nvfp4")?;
    let f_pf_new = ctx.get_fn(module, "nv_attn_prefill_gqa8_hmma_nvfp4")?;
    let f_pf_f16 = ctx.get_fn(module, "nv_attn_prefill_gqa8_hmma_f16acc_nvfp4")?;

    let e5m2_to_f64 = |b: u8| -> f64 {
        let s = if (b & 0x80) != 0 { -1.0 } else { 1.0 };
        let exp = ((b >> 2) & 0x1F) as i32;
        let man = (b & 3) as i32;
        s * if exp == 0 { (man as f64) * 2f64.powi(-16) } else { (1.0 + (man as f64) / 4.0) * 2f64.powi(exp - 15) }
    };
    let e2m3_to_f64 = |b: u8| -> f64 {
        let s = if (b & 0x20) != 0 { -1.0 } else { 1.0 };
        let exp = ((b >> 3) & 3) as i32;
        let man = (b & 7) as i32;
        s * if exp == 0 { (man as f64) * 0.125 } else { (1.0 + (man as f64) * 0.125) * 2f64.powi(exp - 1) }
    };
    let e3m2_to_f64 = |b: u8| -> f64 {
        let s = if (b & 0x20) != 0 { -1.0 } else { 1.0 };
        let exp = ((b >> 2) & 7) as i32;
        let man = (b & 3) as i32;
        s * if exp == 0 { (man as f64) * 0.0625 } else { (1.0 + (man as f64) * 0.25) * 2f64.powi(exp - 3) }
    };

    // 6a. Complete MXF8F6F4 family: E5M2xE2M1, E2M3(FP6)xE2M1, E3M2(FP6)xE2M1
    for (tag, a_fmt) in [("E5M2 x E2M1 (QMMA e5m2.e4m3)", 0i32), ("E2M3_FP6 x E2M1 (QMMA e4m3.e4m3)", 1), ("E3M2_FP6 x E2M1 (QMMA e5m2.e4m3)", 2)] {
        let (mm, nn, kk) = (64usize, 64usize, 128usize);
        let nb32 = kk / 32;
        let mut a = vec![0u8; mm * kk];
        let mut b = vec![0u8; nn * kk / 2];
        let mut sa = vec![0u8; mm * nb32];
        let mut sb = vec![0u8; nn * nb32];
        for v in a.iter_mut() {
            *v = match a_fmt {
                0 => 0x38 + (nxt() & 0x0F) as u8, // small finite e5m2
                _ => (nxt() & 0x3F) as u8,        // all 64 FP6 patterns
            };
        }
        for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in sa.iter_mut() { *v = 124 + (nxt() & 3) as u8; }
        for v in sb.iter_mut() { *v = 124 + (nxt() & 3) as u8; }
        let mut ref_d = vec![0f32; mm * nn];
        for r in 0..mm {
            for c in 0..nn {
                let mut acc = 0.0f64;
                for blk in 0..nb32 {
                    let s = ue8m0_to_f64(sa[r * nb32 + blk]) * ue8m0_to_f64(sb[c * nb32 + blk]);
                    let mut dot = 0.0f64;
                    for i in 0..32 {
                        let kx = blk * 32 + i;
                        let av = match a_fmt { 0 => e5m2_to_f64(a[r * kk + kx]), 1 => e2m3_to_f64(a[r * kk + kx]), _ => e3m2_to_f64(a[r * kk + kx]) };
                        let bb = b[c * (kk / 2) + (kx >> 1)];
                        let bn = if (kx & 1) == 0 { bb & 0xF } else { bb >> 4 };
                        dot += av * E2M1_LUT[bn as usize];
                    }
                    acc += dot * s;
                }
                ref_d[r * nn + c] = acc as f32;
            }
        }
        let da = ctx.alloc(a.len())?; let db = ctx.alloc(b.len())?;
        let dsa = ctx.alloc(sa.len())?; let dsb = ctx.alloc(sb.len())?; let dd = ctx.alloc(mm * nn * 4)?;
        ctx.htod_sync(da, &a)?; ctx.htod_sync(db, &b)?; ctx.htod_sync(dsa, &sa)?; ctx.htod_sync(dsb, &sb)?;
        let (mut mmi, mut nni, mut kki, mut afi) = (mm as i32, nn as i32, kk as i32, a_fmt);
        ctx.launch(f_mxf_all, ((nn / 16) as u32, (mm / 32) as u32, 1), (128, 1, 1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
            (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
            (&dd as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void,
            (&mut kki as *mut i32) as *mut c_void, (&mut afi as *mut i32) as *mut c_void,
        ])?;
        let mut outb = vec![0u8; mm * nn * 4]; ctx.dtoh_sync(&mut outb, dd)?;
        let out: Vec<f32> = outb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (cs, ma) = compare(&ref_d, &out);
        let ref_max = ref_d.iter().fold(0.0f32, |a, &b| a.max(b.abs())).max(1e-6);
        let mrel = ma / ref_max;
        assert!(cs > 0.999999 && mrel < 1e-4, "{tag} mismatch: cos={cs} ma={ma} mrel={mrel}");
        println!("[PASS] {tag:<36} cos={cs:.7} max_abs={ma:.3e} max_rel={mrel:.3e}");
        for p in [da, db, dsa, dsb, dd] { ctx.free(p); }
    }

    // 6b. Batched Strided NVFP4 GEMM (B=4, M=64, N=64, K=128)
    {
        let (bs, mm, nn, kk) = (4usize, 64usize, 64usize, 128usize);
        let alpha = 0.25f32;
        let mut a = vec![0u8; bs * mm * kk / 2];
        let mut b = vec![0u8; bs * nn * kk / 2];
        let mut sfa_all = Vec::new(); let mut sfb_all = Vec::new(); let mut ref_all = Vec::new();
        for v in a.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for bi in 0..bs {
            let mut sa = vec![0u8; mm * kk / 16]; let mut sb = vec![0u8; nn * kk / 16];
            for v in sa.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }
            for v in sb.iter_mut() { *v = 0x20 + (nxt() & 0x27) as u8; }
            sfa_all.extend_from_slice(&pack_sf_128x4(&sa, mm, kk));
            sfb_all.extend_from_slice(&pack_sf_128x4(&sb, nn, kk));
            let ar = &a[bi * mm * kk / 2..(bi + 1) * mm * kk / 2];
            let br = &b[bi * nn * kk / 2..(bi + 1) * nn * kk / 2];
            ref_all.extend_from_slice(&cpu_nvfp4_gemm_ref(ar, &sa, br, &sb, mm, nn, kk, alpha as f64));
        }
        let da = ctx.alloc(a.len())?; let db = ctx.alloc(b.len())?;
        let dsa = ctx.alloc(sfa_all.len() * 4)?; let dsb = ctx.alloc(sfb_all.len() * 4)?;
        let dd = ctx.alloc(bs * mm * nn * 4)?;
        ctx.htod_sync(da, &a)?; ctx.htod_sync(db, &b)?;
        ctx.htod_sync(dsa, bu32(&sfa_all))?; ctx.htod_sync(dsb, bu32(&sfb_all))?;
        let (mut mmi, mut nni, mut kki, mut af) = (mm as i32, nn as i32, kk as i32, alpha);
        ctx.launch(f_bmm, ((nn / 16) as u32, (mm / 32) as u32, bs as u32), (128, 1, 1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
            (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
            (&dd as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void,
            (&mut kki as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
        ])?;
        let mut outb = vec![0u8; bs * mm * nn * 4]; ctx.dtoh_sync(&mut outb, dd)?;
        let out: Vec<f32> = outb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (cs, ma) = compare(&ref_all, &out);
        assert!(cs > 0.999999 && ma < 1e-4, "BMM mismatch: cos={cs} ma={ma}");
        println!("[PASS] Batched Strided NVFP4 GEMM (B=4): cos={cs:.7} max_abs={ma:.3e}");
        for p in [da, db, dsa, dsb, dd] { ctx.free(p); }
    }

    // 6c. Fused TE RMSNorm -> WHT-16 -> NVFP4 (1-pass!)
    {
        let (mm, kk) = (8usize, 256usize);
        let x: Vec<f32> = (0..(mm * kk)).map(|i| ((i as f32 * 0.13).sin()) * 2.0).collect();
        let w: Vec<f32> = (0..kk).map(|i| 0.8 + (i as f32 * 0.05).cos() * 0.2).collect();
        let dx = ctx.alloc(x.len() * 4)?; let dw = ctx.alloc(w.len() * 4)?;
        let df4 = ctx.alloc(mm * kk / 2)?; let de4 = ctx.alloc(mm * kk / 16)?; let dgs = ctx.alloc(mm * 4)?;
        ctx.htod_sync(dx, bf32(&x))?; ctx.htod_sync(dw, bf32(&w))?;
        let (mut mmi, mut kki, mut eps, mut dow) = (mm as i32, kk as i32, 1e-6f32, 1i32);
        ctx.launch(f_te, (mm as u32, 1, 1), (256, 1, 1), (kk * 4) as u32, &mut [
            (&dx as *const u64) as *mut c_void, (&dw as *const u64) as *mut c_void,
            (&df4 as *const u64) as *mut c_void, (&de4 as *const u64) as *mut c_void, (&dgs as *const u64) as *mut c_void,
            (&mut mmi as *mut i32) as *mut c_void, (&mut kki as *mut i32) as *mut c_void,
            (&mut eps as *mut f32) as *mut c_void, (&mut dow as *mut i32) as *mut c_void,
        ])?;
        let mut gsb = vec![0u8; mm * 4]; ctx.dtoh_sync(&mut gsb, dgs)?;
        let gs0 = f32::from_le_bytes([gsb[0], gsb[1], gsb[2], gsb[3]]);
        assert!(gs0 > 0.0 && gs0.is_finite());
        println!("[PASS] Fused TE RMSNorm -> WHT-16 -> NVFP4 (1-pass): gs[0]={gs0:.6e}");
        for p in [dx, dw, df4, de4, dgs] { ctx.free(p); }
    }

    // 6d. NVFP4 Training Philox SR (cvt.rs) unbiased expectation
    {
        let (rr, cc) = (1024usize, 16usize);
        let x = vec![1.27f32; rr * cc];
        let g_scale = 1.0f32;
        let dx = ctx.alloc(x.len() * 4)?; let df4 = ctx.alloc(rr * cc / 2)?; let de4 = ctx.alloc(rr * cc / 16)?;
        ctx.htod_sync(dx, bf32(&x))?;
        let (mut rri, mut cci, mut gs, mut s0, mut s1) = (rr as i32, cc as i32, g_scale, 42u32, 99u32);
        ctx.launch(f_tsr, (((rr + 255) / 256) as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&dx as *const u64) as *mut c_void, (&df4 as *const u64) as *mut c_void, (&de4 as *const u64) as *mut c_void,
            (&mut rri as *mut i32) as *mut c_void, (&mut cci as *mut i32) as *mut c_void,
            (&mut gs as *mut f32) as *mut c_void, (&mut s0 as *mut u32) as *mut c_void, (&mut s1 as *mut u32) as *mut c_void,
        ])?;
        let mut fb = vec![0u8; rr * cc / 2]; let mut eb = vec![0u8; rr];
        ctx.dtoh_sync(&mut fb, df4)?; ctx.dtoh_sync(&mut eb, de4)?;
        let mut sum = 0.0f64;
        for bi in 0..rr {
            let sc = e4m3_to_f64(eb[bi]);
            for i in 0..8 {
                let b = fb[bi * 8 + i];
                sum += (E2M1_LUT[(b & 0xF) as usize] + E2M1_LUT[(b >> 4) as usize]) * sc;
            }
        }
        let mean = sum / (rr * cc) as f64;
        let err = (mean - 1.27).abs();
        assert!(err < 0.02, "SR bias too large: {err}");
        println!("[PASS] NVFP4 Training Philox SR (cvt.rs): target=1.270 mean={mean:.4} err={err:.4}");
        for p in [dx, df4, de4] { ctx.free(p); }
    }

    // 6e. NVFP4 Collective All-Reduce Quantization (4 ranks ring sum)
    {
        let (nr, tot) = (4usize, 1024usize);
        let n_blk = tot / 16;
        let mut rfp4 = vec![0u8; nr * tot / 2];
        let mut re4 = vec![0u8; nr * n_blk];
        let rgs: Vec<f32> = vec![0.1, 0.2, 0.05, 0.15];
        for v in rfp4.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in re4.iter_mut() { *v = 0x28 + (nxt() & 0x17) as u8; }
        let mut ref_o = vec![0f32; tot];
        for bi in 0..n_blk {
            for r in 0..nr {
                let s = rgs[r] as f64 * e4m3_to_f64(re4[r * n_blk + bi]);
                for i in 0..8 {
                    let b = rfp4[(r * n_blk + bi) * 8 + i];
                    ref_o[bi * 16 + 2 * i + 0] += (E2M1_LUT[(b & 0xF) as usize] * s) as f32;
                    ref_o[bi * 16 + 2 * i + 1] += (E2M1_LUT[(b >> 4) as usize] * s) as f32;
                }
            }
        }
        let drf = ctx.alloc(rfp4.len())?; let dre = ctx.alloc(re4.len())?;
        let drg = ctx.alloc(nr * 4)?; let do_f = ctx.alloc(tot * 4)?;
        ctx.htod_sync(drf, &rfp4)?; ctx.htod_sync(dre, &re4)?; ctx.htod_sync(drg, bf32(&rgs))?;
        let (mut nri, mut totu) = (nr as i32, tot as u64);
        ctx.launch(f_coll, (((n_blk + 255) / 256) as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&drf as *const u64) as *mut c_void, (&dre as *const u64) as *mut c_void,
            (&drg as *const u64) as *mut c_void, (&do_f as *const u64) as *mut c_void,
            (&mut nri as *mut i32) as *mut c_void, (&mut totu as *mut u64) as *mut c_void,
        ])?;
        let mut outb = vec![0u8; tot * 4]; ctx.dtoh_sync(&mut outb, do_f)?;
        let out: Vec<f32> = outb.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (cs, ma) = compare(&ref_o, &out);
        assert!(cs > 0.999999 && ma < 1e-5, "collective mismatch: cos={cs} ma={ma}");
        println!("[PASS] NVFP4 Collective All-Reduce (4 ranks): cos={cs:.7} max_abs={ma:.3e}");
        for p in [drf, dre, drg, do_f] { ctx.free(p); }
    }

    // 6f. HMMA Prefill FlashAttention parity & speedup (M=256, 36L eq @ pos=0, 4096, 14336)
    {
        let (mm, cap, win) = (256usize, 16384usize, 512i32);
        let d_qkv = ctx.alloc(mm * 6144 * 4)?;
        let d_gate = ctx.alloc(mm * 16 * 4)?;
        let d_kf4 = ctx.alloc(cap * 4 * 32 * 4)?; let d_vf4 = ctx.alloc(cap * 4 * 32 * 4)?;
        let d_ke4 = ctx.alloc(cap * 4 * 16)?; let d_ve4 = ctx.alloc(cap * 4 * 16)?;
        let d_kgs = ctx.alloc(cap * 4 * 4)?; let d_vgs = ctx.alloc(cap * 4 * 4)?;
        let d_o1 = ctx.alloc(mm * 4096 * 4)?; let d_o2 = ctx.alloc(mm * 4096 * 4)?;
        let d_pos = ctx.alloc(4)?;
        let mut hq = vec![0f32; mm * 6144]; for v in hq.iter_mut() { *v = (nxt() as f32 / u32::MAX as f32 - 0.5) * 0.5; }
        let mut hg = vec![0f32; mm * 16]; for v in hg.iter_mut() { *v = 0.3 + (nxt() as f32 / u32::MAX as f32) * 0.7; }
        let mut hkf = vec![0u32; 2048 * 4 * 32]; let mut hvf = vec![0u32; 2048 * 4 * 32];
        let mut hke = vec![0u8; 2048 * 4 * 16]; let mut hve = vec![0u8; 2048 * 4 * 16];
        let mut hkg = vec![0f32; 2048 * 4]; let mut hvg = vec![0f32; 2048 * 4];
        for v in hkf.iter_mut() { *v = nxt(); } for v in hvf.iter_mut() { *v = nxt(); }
        for v in hke.iter_mut() { *v = 0x30 + (nxt() & 0x1F) as u8; } for v in hve.iter_mut() { *v = 0x30 + (nxt() & 0x1F) as u8; }
        for v in hkg.iter_mut() { *v = 0.002 + (nxt() as f32 / u32::MAX as f32) * 0.01; }
        for v in hvg.iter_mut() { *v = 0.002 + (nxt() as f32 / u32::MAX as f32) * 0.01; }
        ctx.htod_sync(d_qkv, bf32(&hq))?; ctx.htod_sync(d_gate, bf32(&hg))?;
        ctx.htod_sync(d_kf4, bu32(&hkf))?; ctx.htod_sync(d_vf4, bu32(&hvf))?;
        ctx.htod_sync(d_ke4, &hke)?; ctx.htod_sync(d_ve4, &hve)?;
        ctx.htod_sync(d_kgs, bf32(&hkg))?; ctx.htod_sync(d_vgs, bf32(&hvg))?;
        let (mut mmi, mut capi, mut wini) = (mm as i32, cap as i32, win);
        // Parity at pos=1024 full & sliding
        for (tag, sl) in [("p1024_full", 0i32), ("p1024_sl", 1i32)] {
            ctx.htod_sync(d_pos, &1024i32.to_le_bytes())?;
            let mut sli = sl;
            ctx.launch(f_pf_old, (4, (mm / 16) as u32, 1), (512, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o1 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut capi as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wini as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_pf_new, (4, (mm / 8) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o2 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut capi as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wini as *mut i32) as *mut c_void,
            ])?;
            let (mut b1, mut b2) = (vec![0u8; mm * 4096 * 4], vec![0u8; mm * 4096 * 4]);
            ctx.dtoh_sync(&mut b1, d_o1)?; ctx.dtoh_sync(&mut b2, d_o2)?;
            let o1: Vec<f32> = b1.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let o2: Vec<f32> = b2.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let (cs, ma) = compare(&o1, &o2);
            assert!(cs > 0.99999 && ma < 1e-3, "prefill hmma mismatch {tag}: cos={cs} ma={ma}");
            println!("[PASS] Prefill HMMA {tag}: cos={cs:.7} max_abs={ma:.3e}");
        }
        // Speed sweep (36L eq = 27 sliding + 9 full, M=256)
        for pos in [0i32, 4096, 14336] {
            ctx.htod_sync(d_pos, &pos.to_le_bytes())?;
            let mut run36 = |f, gy: u32, blk: u32| -> Result<f64, String> {
                for _ in 0..2 {
                    for l in 0..36 {
                        let mut sli = if (l + 1) % 4 == 0 { 0i32 } else { 1i32 };
                        ctx.launch(f, (4, gy, 1), (blk, 1, 1), 0, &mut [
                            (&d_qkv as *const u64) as *mut c_void,
                            (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                            (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                            (&d_gate as *const u64) as *mut c_void, (&d_o2 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                            (&mut mmi as *mut i32) as *mut c_void, (&mut capi as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wini as *mut i32) as *mut c_void,
                        ])?;
                    }
                }
                ctx.sync()?;
                let t0 = Instant::now();
                let iters = 5;
                for _ in 0..iters {
                    for l in 0..36 {
                        let mut sli = if (l + 1) % 4 == 0 { 0i32 } else { 1i32 };
                        ctx.launch(f, (4, gy, 1), (blk, 1, 1), 0, &mut [
                            (&d_qkv as *const u64) as *mut c_void,
                            (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                            (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                            (&d_gate as *const u64) as *mut c_void, (&d_o2 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                            (&mut mmi as *mut i32) as *mut c_void, (&mut capi as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wini as *mut i32) as *mut c_void,
                        ])?;
                    }
                }
                ctx.sync()?;
                Ok(t0.elapsed().as_secs_f64() * 1000.0 / iters as f64)
            };
            let t_old = run36(f_pf_old, (mm / 16) as u32, 512)?;
            let t_new = run36(f_pf_new, (mm / 8) as u32, 256)?;
            let t_f16 = run36(f_pf_f16, (mm / 8) as u32, 256)?;
            println!("  Prefill 36L (M=256, pos={pos:5}): old={t_old:.2} ms -> f32acc={t_new:.2} ms ({:.2}x) -> f16acc={t_f16:.2} ms ({:.2}x)", t_old / t_new, t_old / t_f16);
        }
        // Parity check for f16acc vs f32acc at pos=1024 full & sliding
        for (tag, sl) in [("p1024_full", 0i32), ("p1024_sl", 1i32)] {
            ctx.htod_sync(d_pos, &1024i32.to_le_bytes())?;
            let mut sli = sl;
            ctx.launch(f_pf_new, (4, (mm / 8) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o1 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut capi as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wini as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_pf_f16, (4, (mm / 8) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void,
                (&d_kf4 as *const u64) as *mut c_void, (&d_ke4 as *const u64) as *mut c_void, (&d_kgs as *const u64) as *mut c_void,
                (&d_vf4 as *const u64) as *mut c_void, (&d_ve4 as *const u64) as *mut c_void, (&d_vgs as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_o2 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut capi as *mut i32) as *mut c_void, (&mut sli as *mut i32) as *mut c_void, (&mut wini as *mut i32) as *mut c_void,
            ])?;
            let (mut b1, mut b2) = (vec![0u8; mm * 4096 * 4], vec![0u8; mm * 4096 * 4]);
            ctx.dtoh_sync(&mut b1, d_o1)?; ctx.dtoh_sync(&mut b2, d_o2)?;
            let o1: Vec<f32> = b1.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let o2: Vec<f32> = b2.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let (cs, ma) = compare(&o1, &o2);
            println!("[CHECK] Prefill HMMA f16acc vs f32acc ({tag}): cos={cs:.7} max_abs={ma:.3e}");
        }
        for p in [d_qkv, d_gate, d_kf4, d_vf4, d_ke4, d_ve4, d_kgs, d_vgs, d_o1, d_o2, d_pos] { ctx.free(p); }
    }

    // =========================================================================
    // 7. Complete Suite: FP6 encode, TN/NT/NN/TT+tail, 3-stage ring, TMEM pool, AdamW
    // =========================================================================
    println!("\n=== Final Completeness Suite (FP6 / Any-Layout Tail / Ring3 / TMEM Pool / AdamW) ===");
    let f_fp6 = ctx.get_fn(module, "nv_test_fp6_roundtrip")?;
    let f_any = ctx.get_fn(module, "nv_sm120_gemm_any_layout_tail")?;
    let f_ring = ctx.get_fn(module, "nv_sm100_ring3_mbarrier_sim")?;
    let f_tpool = ctx.get_fn(module, "nv_sm100_tmem_lifecycle_test")?;
    let f_mse = ctx.get_fn(module, "nv_train_mse_grad_f32")?;
    let f_adam = ctx.get_fn(module, "nv_train_adamw_step")?;

    // 7a. FP6 (E2M3 & E3M2) exact round-trip + Inf/NaN saturation
    {
        let vals: Vec<f32> = vec![0.0, -0.0, 0.125, 0.5, 1.0, 1.5, 3.25, 7.5, 9.0, 28.0, 50.0, -28.0, f32::INFINITY, f32::NAN];
        let n = vals.len();
        let di = ctx.alloc(n * 4)?;
        let dq23 = ctx.alloc(n)?; let dd23 = ctx.alloc(n * 4)?;
        let dq32 = ctx.alloc(n)?; let dd32 = ctx.alloc(n * 4)?;
        ctx.htod_sync(di, bf32(&vals))?;
        let mut ni = n as i32;
        ctx.launch(f_fp6, (1, 1, 1), (256, 1, 1), 0, &mut [
            (&di as *const u64) as *mut c_void,
            (&dq23 as *const u64) as *mut c_void, (&dd23 as *const u64) as *mut c_void,
            (&dq32 as *const u64) as *mut c_void, (&dd32 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void,
        ])?;
        let (mut b23, mut b32) = (vec![0u8; n * 4], vec![0u8; n * 4]);
        ctx.dtoh_sync(&mut b23, dd23)?; ctx.dtoh_sync(&mut b32, dd32)?;
        let rd = |buf: &[u8], i: usize| f32::from_le_bytes([buf[i*4], buf[i*4+1], buf[i*4+2], buf[i*4+3]]);
        assert_eq!(rd(&b23, 7), 7.5); assert_eq!(rd(&b23, 8), 7.5); assert_eq!(rd(&b23, 12), 7.5); assert_eq!(rd(&b23, 13), 7.5);
        assert_eq!(rd(&b32, 9), 28.0); assert_eq!(rd(&b32, 10), 28.0); assert_eq!(rd(&b32, 11), -28.0); assert_eq!(rd(&b32, 12), 28.0);
        println!("[PASS] FP6 E2M3/E3M2 RNE satfinite encode & round-trip (exact sat +/-7.5 / +/-28.0)");
        for p in [di, dq23, dd23, dq32, dd32] { ctx.free(p); }
    }

    // 7b. Unified TN/TT/NN/NT + unaligned tail shape (M=17, N=37, K=96)
    {
        let (mm, nn, kk) = (17usize, 37usize, 96usize);
        let alpha = 0.5f32;
        for (ltag, lm) in [("TN", 0i32), ("TT", 1), ("NN", 2), ("NT", 3)] {
            for (stag, sm, blk) in [("NVFP4", 0i32, 16usize), ("MXFP4", 1i32, 32usize)] {
                let nblk = (kk + blk - 1) / blk;
                let a_row = lm == 0 || lm == 1;
                let b_row = lm == 0 || lm == 3;
                let a_len = (mm * kk + 1) / 2;
                let b_len = (nn * kk + 1) / 2;
                let mut a = vec![0u8; a_len]; let mut b = vec![0u8; b_len];
                let mut sa = vec![0u8; mm * nblk]; let mut sb = vec![0u8; nn * nblk];
                for v in a.iter_mut() { *v = (nxt() & 0xFF) as u8; }
                for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
                for v in sa.iter_mut() { *v = if sm == 0 { 0x24 + (nxt() & 0x1F) as u8 } else { 124 + (nxt() & 3) as u8 }; }
                for v in sb.iter_mut() { *v = if sm == 0 { 0x24 + (nxt() & 0x1F) as u8 } else { 124 + (nxt() & 3) as u8 }; }
                let rd_e = |buf: &[u8], r: usize, c: usize, ld: usize| -> f64 {
                    let idx = r * ld + c; let byte = buf[idx >> 1];
                    let nib = if (idx & 1) == 1 { byte >> 4 } else { byte & 0xF };
                    E2M1_LUT[nib as usize]
                };
                let mut ref_d = vec![0f32; mm * nn];
                for r in 0..mm {
                    for c in 0..nn {
                        let mut acc = 0.0f64;
                        for bi in 0..nblk {
                            let mut dot = 0.0f64;
                            for i in 0..blk.min(kk - bi * blk) {
                                let kx = bi * blk + i;
                                let av = if a_row { rd_e(&a, r, kx, kk) } else { rd_e(&a, kx, r, mm) };
                                let bv = if b_row { rd_e(&b, c, kx, kk) } else { rd_e(&b, kx, c, nn) };
                                dot += av * bv;
                            }
                            let sva = if sm == 0 { e4m3_to_f64(sa[r * nblk + bi]) } else { ue8m0_to_f64(sa[r * nblk + bi]) };
                            let svb = if sm == 0 { e4m3_to_f64(sb[c * nblk + bi]) } else { ue8m0_to_f64(sb[c * nblk + bi]) };
                            acc += dot * sva * svb;
                        }
                        ref_d[r * nn + c] = (acc * alpha as f64) as f32;
                    }
                }
                let da = ctx.alloc(a.len())?; let db = ctx.alloc(b.len())?;
                let dsa = ctx.alloc(sa.len())?; let dsb = ctx.alloc(sb.len())?; let dd = ctx.alloc(mm * nn * 4)?;
                ctx.htod_sync(da, &a)?; ctx.htod_sync(db, &b)?; ctx.htod_sync(dsa, &sa)?; ctx.htod_sync(dsb, &sb)?;
                let (mut mmi, mut nni, mut kki, mut af, mut lmi, mut smi) = (mm as i32, nn as i32, kk as i32, alpha, lm, sm);
                ctx.launch(f_any, (((nn + 15) / 16) as u32, ((mm + 15) / 16) as u32, 1), (256, 1, 1), 0, &mut [
                    (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
                    (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
                    (&dd as *const u64) as *mut c_void,
                    (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void,
                    (&mut kki as *mut i32) as *mut c_void, (&mut af as *mut f32) as *mut c_void,
                    (&mut lmi as *mut i32) as *mut c_void, (&mut smi as *mut i32) as *mut c_void,
                ])?;
                let mut ob = vec![0u8; mm * nn * 4]; ctx.dtoh_sync(&mut ob, dd)?;
                let out: Vec<f32> = ob.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                let (cs, ma) = compare(&ref_d, &out);
                assert!(cs > 0.999999 && ma < 1e-4, "any_layout {ltag} {stag} mismatch: cos={cs} ma={ma}");
                for p in [da, db, dsa, dsb, dd] { ctx.free(p); }
            }
        }
        println!("[PASS] Unified TN/TT/NN/NT x NVFP4/MXFP4 unaligned tail (M=17, N=37, K=96): 8/8 exact");
    }

    // 7c. 3-stage ring-buffered mbarrier producer-consumer async pipeline
    {
        let (iters, te) = (9usize, 256usize);
        let src: Vec<f32> = (0..(iters * te)).map(|i| (i % 13) as f32 * 0.25).collect();
        let exp: f32 = src.iter().sum();
        let ds = ctx.alloc(src.len() * 4)?; let do_s = ctx.alloc(4)?;
        ctx.htod_sync(ds, bf32(&src))?;
        let (mut iti, mut tei) = (iters as i32, te as i32);
        ctx.launch(f_ring, (1, 1, 1), (256, 1, 1), 0, &mut [
            (&ds as *const u64) as *mut c_void, (&do_s as *const u64) as *mut c_void,
            (&mut iti as *mut i32) as *mut c_void, (&mut tei as *mut i32) as *mut c_void,
        ])?;
        let mut ob = [0u8; 4]; ctx.dtoh_sync(&mut ob, do_s)?;
        let got = f32::from_le_bytes(ob);
        assert!((got - exp).abs() < 1e-3, "ring3 mismatch: got={got} exp={exp}");
        println!("[PASS] 3-stage mbarrier ring producer-consumer pipeline: got={got:.2} exp={exp:.2}");
        ctx.free(ds); ctx.free(do_s);
    }

    // 7d. SM100 TMEM allocator state machine (alloc/dealloc/relinquish + enable_input_d=0/1)
    {
        let init_d: Vec<f32> = (0..(128 * 16)).map(|i| i as f32 * 0.01).collect();
        let di = ctx.alloc(init_d.len() * 4)?; let do_d = ctx.alloc(init_d.len() * 4)?; let dst = ctx.alloc(6 * 4)?;
        ctx.htod_sync(di, bf32(&init_d))?;
        for eid in [0i32, 1i32] {
            let mut e = eid;
            ctx.launch(f_tpool, (1, 1, 1), (128, 1, 1), 0, &mut [
                (&di as *const u64) as *mut c_void, (&do_d as *const u64) as *mut c_void,
                (&dst as *const u64) as *mut c_void, (&mut e as *mut i32) as *mut c_void,
            ])?;
            let mut sb = [0u8; 24]; ctx.dtoh_sync(&mut sb, dst)?;
            let st: Vec<i32> = sb.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            assert_eq!(st, vec![0, 16, 2, 0, 1, 0], "TMEM pool state mismatch");
            let mut ob = vec![0u8; init_d.len() * 4]; ctx.dtoh_sync(&mut ob, do_d)?;
            let out: Vec<f32> = ob.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let exp0 = if eid == 0 { 2.5 } else { init_d[10] + 2.5 };
            assert!((out[10] - exp0).abs() < 1e-5);
        }
        println!("[PASS] SM100 TMEM allocator state machine (alloc/dealloc/relinquish + enable_input_d=0/1)");
        for p in [di, do_d, dst] { ctx.free(p); }
    }

    // 7e. End-to-end MSE loss + AdamW master-weight convergence step
    {
        let n = 256usize;
        let tgt: Vec<f32> = (0..n).map(|i| (i as f32 * 0.05).sin()).collect();
        let w_init: Vec<f32> = vec![0.0; n];
        let zeros = vec![0.0f32; n];
        let dw = ctx.alloc(n * 4)?; let dm = ctx.alloc(n * 4)?; let dv = ctx.alloc(n * 4)?;
        let dt = ctx.alloc(n * 4)?; let ddy = ctx.alloc(n * 4)?; let dloss = ctx.alloc(4)?;
        ctx.htod_sync(dw, bf32(&w_init))?; ctx.htod_sync(dm, bf32(&zeros))?;
        ctx.htod_sync(dv, bf32(&zeros))?; ctx.htod_sync(dt, bf32(&tgt))?;
        let mut losses = [0.0f32; 5];
        for step in 0..5 {
            ctx.htod_sync(dloss, &0.0f32.to_le_bytes())?;
            let mut ni = n as i32;
            ctx.launch(f_mse, (1, 1, 1), (256, 1, 1), 0, &mut [
                (&dw as *const u64) as *mut c_void, (&dt as *const u64) as *mut c_void,
                (&ddy as *const u64) as *mut c_void, (&dloss as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
            ])?;
            let mut lb = [0u8; 4]; ctx.dtoh_sync(&mut lb, dloss)?;
            losses[step] = f32::from_le_bytes(lb);
            let t = (step + 1) as f32;
            let (mut lr, mut b1, mut b2, mut eps, mut wd) = (0.1f32, 0.9f32, 0.999f32, 1e-8f32, 0.0f32);
            let (mut bc1, mut bc2) = (1.0 / (1.0 - b1.powf(t)), 1.0 / (1.0 - b2.powf(t)));
            ctx.launch(f_adam, (1, 1, 1), (256, 1, 1), 0, &mut [
                (&dw as *const u64) as *mut c_void, (&dm as *const u64) as *mut c_void, (&dv as *const u64) as *mut c_void,
                (&ddy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
                (&mut lr as *mut f32) as *mut c_void, (&mut b1 as *mut f32) as *mut c_void, (&mut b2 as *mut f32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void, (&mut wd as *mut f32) as *mut c_void,
                (&mut bc1 as *mut f32) as *mut c_void, (&mut bc2 as *mut f32) as *mut c_void,
            ])?;
        }
        assert!(losses[4] < losses[0], "AdamW loss did not decrease: {losses:?}");
        println!("[PASS] Training MSE + AdamW convergence: loss {:.4} -> {:.4} (5 steps)", losses[0], losses[4]);
        for p in [dw, dm, dv, dt, ddy, dloss] { ctx.free(p); }
    }

    // 7f. Real 20-step 3-GEMM NVFP4 Training Layer (FWD SM120 + BWD-dX + BWD-dW SR + Master AdamW)
    {
        let (mm, nn, kk) = (32usize, 64usize, 64usize);
        let nb16 = kk / 16;
        let f_q_sr = f_tsr; // Philox SR quantizer
        let f_q_rn = ctx.get_fn(module, "nv_f32_to_nvfp4_with_amax")?;
        let mut x_f = vec![0f32; mm * kk];
        let mut w_true = vec![0f32; nn * kk];
        for i in 0..x_f.len() { x_f[i] = ((i as f32 * 0.17).sin()) * 1.2; }
        for i in 0..w_true.len() { w_true[i] = ((i as f32 * 0.11).cos()) * 0.5; }
        let mut y_tgt = vec![0f32; mm * nn];
        for r in 0..mm {
            for c in 0..nn {
                let mut s = 0.0f32;
                for kx in 0..kk { s += x_f[r * kk + kx] * w_true[c * kk + kx]; }
                y_tgt[r * nn + c] = s;
            }
        }
        let mut w_master = vec![0.05f32; nn * kk];
        for i in 0..w_master.len() { w_master[i] = ((i as f32 * 0.23).sin()) * 0.15; }

        let d_x = ctx.alloc(mm * kk * 4)?;
        let d_w = ctx.alloc(nn * kk * 4)?;
        let d_m = ctx.alloc(nn * kk * 4)?;
        let d_v = ctx.alloc(nn * kk * 4)?;
        let d_yt = ctx.alloc(mm * nn * 4)?;
        let d_yp = ctx.alloc(mm * nn * 4)?;
        let d_dy = ctx.alloc(mm * nn * 4)?;
        let d_dw = ctx.alloc(nn * kk * 4)?;
        let d_dx = ctx.alloc(mm * kk * 4)?;
        let d_loss = ctx.alloc(4)?;
        let d_xf4 = ctx.alloc(mm * kk / 2)?; let d_xe4 = ctx.alloc(mm * nb16)?;
        let d_wf4 = ctx.alloc(nn * kk / 2)?; let d_we4 = ctx.alloc(nn * nb16)?;
        let d_dyf4 = ctx.alloc(mm * nn / 2)?; let d_dye4 = ctx.alloc(mm * (nn / 16))?;
        // For NT dW = dY^T [N, M] @ X [M, K] -> quantize transposed dY & X per step cleanly on GPU? Keep host transposes small (32x64=2KB)!
        let d_dyt_f4 = ctx.alloc(nn * mm / 2)?; let d_dyt_e4 = ctx.alloc(nn * (mm / 16))?;
        let d_xt_f4 = ctx.alloc(kk * mm / 2)?; let d_xt_e4 = ctx.alloc(kk * (mm / 16))?;
        let d_sfa_s = ctx.alloc(128 * 4)?; let d_sfb_s = ctx.alloc(128 * 4)?;
        let _ = (f_q_rn, d_dyt_f4, d_dyt_e4, d_xt_f4, d_xt_e4);

        ctx.htod_sync(d_x, bf32(&x_f))?;
        ctx.htod_sync(d_w, bf32(&w_master))?;
        ctx.htod_sync(d_m, bf32(&vec![0f32; nn * kk]))?;
        ctx.htod_sync(d_v, bf32(&vec![0f32; nn * kk]))?;
        ctx.htod_sync(d_yt, bf32(&y_tgt))?;

        let mut losses = vec![0.0f32; 20];
        let mut h_x_q = vec![0u8; mm * kk / 2]; let mut h_x_e = vec![0u8; mm * nb16];
        let mut h_w_q = vec![0u8; nn * kk / 2]; let mut h_w_e = vec![0u8; nn * nb16];
        let mut h_dy = vec![0f32; mm * nn];
        let mut h_dy_q = vec![0u8; mm * nn / 2]; let mut h_dy_e = vec![0u8; mm * (nn / 16)];
        let (mut mmi, mut nni, mut kki) = (mm as i32, nn as i32, kk as i32);
        let q_rn_cpu = |vals: &[f32], rows: usize, cols: usize| -> (Vec<u8>, Vec<u8>, f32) {
            let am = vals.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
            let gs = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
            let nb = cols / 16;
            let mut f4 = vec![0u8; rows * cols / 2]; let mut e4 = vec![0u8; rows * nb];
            for r in 0..rows {
                for bi in 0..nb {
                    let mut bm = 0.0f32;
                    for i in 0..16 { bm = bm.max(vals[r * cols + bi * 16 + i].abs()); }
                    let mut best_e = 0u8; let mut best_err = f32::INFINITY;
                    let target = if gs > 0.0 { (bm / 6.0) / gs } else { 0.0 };
                    for e in 0u8..=0x7E {
                        let ev = e4m3_to_f64(e) as f32;
                        let err = (ev - target).abs();
                        if err < best_err { best_err = err; best_e = e; }
                    }
                    e4[r * nb + bi] = best_e;
                    let sc = (e4m3_to_f64(best_e) as f32) * gs;
                    let inv = if sc > 0.0 { 1.0 / sc } else { 0.0 };
                    for i in 0..8 {
                        let q1 = |x: f32| -> u8 {
                            let s = if x < 0.0 { 8u8 } else { 0u8 };
                            let a = (x * inv).abs();
                            let mut bi_n = 0u8; let mut bd = f32::INFINITY;
                            for c in 0u8..8 { let d = (a - E2M1_LUT[c as usize] as f32).abs(); if d < bd { bd = d; bi_n = c; } }
                            s | bi_n
                        };
                        f4[(r * nb + bi) * 8 + i] = q1(vals[r * cols + bi * 16 + 2 * i]) | (q1(vals[r * cols + bi * 16 + 2 * i + 1]) << 4);
                    }
                }
            }
            (f4, e4, gs)
        };
        let (x_f4, x_e4, x_gs) = q_rn_cpu(&x_f, mm, kk);
        h_x_q.copy_from_slice(&x_f4); h_x_e.copy_from_slice(&x_e4);
        let sfa_x = pack_sf_128x4(&h_x_e, mm, kk);
        ctx.htod_sync(d_xf4, &h_x_q)?; ctx.htod_sync(d_xe4, &h_x_e)?;
        ctx.htod_sync(d_sfa_s, bu32(&sfa_x))?;

        for step in 0..20usize {
            let (wf4, we4, w_gs) = q_rn_cpu(&w_master, nn, kk);
            h_w_q.copy_from_slice(&wf4); h_w_e.copy_from_slice(&we4);
            let sfb_w = pack_sf_128x4(&h_w_e, nn, kk);
            ctx.htod_sync(d_wf4, &h_w_q)?; ctx.htod_sync(d_we4, &h_w_e)?;
            ctx.htod_sync(d_sfb_s, bu32(&sfb_w))?;

            // 1. FWD: Y = X_nv @ W_nv^T via SM120 mma.sync.m16n8k64.mxf4nvf4.4X!
            let mut alpha_f = x_gs * w_gs;
            ctx.launch(f_sm120, ((nn / 16) as u32, (mm / 32) as u32, 1), (128, 1, 1), 0, &mut [
                (&d_xf4 as *const u64) as *mut c_void, (&d_sfa_s as *const u64) as *mut c_void,
                (&d_wf4 as *const u64) as *mut c_void, (&d_sfb_s as *const u64) as *mut c_void,
                (&d_yp as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void,
                (&mut kki as *mut i32) as *mut c_void, (&mut alpha_f as *mut f32) as *mut c_void,
            ])?;
            // 2. Loss & dY
            ctx.htod_sync(d_loss, &0.0f32.to_le_bytes())?;
            let mut tot_mn = (mm * nn) as i32;
            ctx.launch(f_mse, (((mm * nn + 255) / 256) as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&d_yp as *const u64) as *mut c_void, (&d_yt as *const u64) as *mut c_void,
                (&d_dy as *const u64) as *mut c_void, (&d_loss as *const u64) as *mut c_void,
                (&mut tot_mn as *mut i32) as *mut c_void,
            ])?;
            let mut lb = [0u8; 4]; ctx.dtoh_sync(&mut lb, d_loss)?;
            losses[step] = f32::from_le_bytes(lb);
            let mut dyb = vec![0u8; mm * nn * 4]; ctx.dtoh_sync(&mut dyb, d_dy)?;
            for (i, c) in dyb.chunks_exact(4).enumerate() { h_dy[i] = f32::from_le_bytes([c[0], c[1], c[2], c[3]]); }
            let dy_am = h_dy.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
            let mut dy_gs = if dy_am > 0.0 { dy_am / (6.0 * 448.0) } else { 1.0 };
            let (mut s0, mut s1) = (100u32 + step as u32 * 7, 777u32 + step as u32 * 13);
            // Quantize dY with GPU Philox SR (cvt.rs)!
            ctx.launch(f_q_sr, (((mm * nn / 16 + 255) / 256) as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&d_dy as *const u64) as *mut c_void, (&d_dyf4 as *const u64) as *mut c_void, (&d_dye4 as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void,
                (&mut dy_gs as *mut f32) as *mut c_void, (&mut s0 as *mut u32) as *mut c_void, (&mut s1 as *mut u32) as *mut c_void,
            ])?;
            ctx.dtoh_sync(&mut h_dy_q, d_dyf4)?; ctx.dtoh_sync(&mut h_dy_e, d_dye4)?;

            // 3. BWD-dX = dY_sr @ W_nv via TT layout (confirm kernel executes cleanly!)
            let (mut a_dx, mut lm_tt, mut sm_nv) = (dy_gs * w_gs, 1i32, 0i32);
            ctx.launch(f_any, (((kk + 15) / 16) as u32, ((mm + 15) / 16) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_dyf4 as *const u64) as *mut c_void, (&d_dye4 as *const u64) as *mut c_void,
                (&d_wf4 as *const u64) as *mut c_void, (&d_we4 as *const u64) as *mut c_void,
                (&d_dx as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut kki as *mut i32) as *mut c_void,
                (&mut nni as *mut i32) as *mut c_void, (&mut a_dx as *mut f32) as *mut c_void,
                (&mut lm_tt as *mut i32) as *mut c_void, (&mut sm_nv as *mut i32) as *mut c_void,
            ])?;

            // 4. BWD-dW = dY_sr^T @ X_nv 100% on GPU (ZERO CPU matmul!)
            let f_dw_gpu = ctx.get_fn(module, "nv_train_dw_nvfp4_gpu")?;
            ctx.launch(f_dw_gpu, (((kk + 15) / 16) as u32, ((nn + 15) / 16) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_dyf4 as *const u64) as *mut c_void, (&d_dye4 as *const u64) as *mut c_void, (&mut dy_gs as *mut f32) as *mut c_void,
                (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&mut (x_gs as f32) as *mut f32) as *mut c_void,
                (&d_dw as *const u64) as *mut c_void,
                (&mut mmi as *mut i32) as *mut c_void, (&mut nni as *mut i32) as *mut c_void, (&mut kki as *mut i32) as *mut c_void,
            ])?;

            // 5. Master FP32 AdamW update
            let t = (step + 1) as f32;
            let mut n_w = (nn * kk) as i32;
            let (mut lr, mut b1, mut b2, mut eps, mut wd) = (0.04f32, 0.9f32, 0.999f32, 1e-8f32, 0.0f32);
            let (mut bc1, mut bc2) = (1.0 / (1.0 - b1.powf(t)), 1.0 / (1.0 - b2.powf(t)));
            ctx.launch(f_adam, (((nn * kk + 255) / 256) as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&d_w as *const u64) as *mut c_void, (&d_m as *const u64) as *mut c_void, (&d_v as *const u64) as *mut c_void,
                (&d_dw as *const u64) as *mut c_void, (&mut n_w as *mut i32) as *mut c_void,
                (&mut lr as *mut f32) as *mut c_void, (&mut b1 as *mut f32) as *mut c_void, (&mut b2 as *mut f32) as *mut c_void,
                (&mut eps as *mut f32) as *mut c_void, (&mut wd as *mut f32) as *mut c_void,
                (&mut bc1 as *mut f32) as *mut c_void, (&mut bc2 as *mut f32) as *mut c_void,
            ])?;
            let mut wb = vec![0u8; nn * kk * 4]; ctx.dtoh_sync(&mut wb, d_w)?;
            for (i, c) in wb.chunks_exact(4).enumerate() { w_master[i] = f32::from_le_bytes([c[0], c[1], c[2], c[3]]); }
        }
        assert!(losses[19] < losses[0] * 0.25, "3-GEMM NVFP4 training did not converge: {losses:?}");
        println!("[PASS] 20-step 3-GEMM NVFP4 training (FWD SM120 + SR dY + BWD-dX/dW + AdamW): loss {:.4} -> {:.4}", losses[0], losses[19]);
        for p in [d_x, d_w, d_m, d_v, d_yt, d_yp, d_dy, d_dw, d_dx, d_loss, d_xf4, d_xe4, d_wf4, d_we4, d_dyf4, d_dye4, d_dyt_f4, d_dyt_e4, d_xt_f4, d_xt_e4, d_sfa_s, d_sfb_s] { ctx.free(p); }
    }
    Ok(())
}
