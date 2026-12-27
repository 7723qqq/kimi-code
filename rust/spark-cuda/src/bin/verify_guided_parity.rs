use std::env;
use std::ffi::c_void;
use std::path::Path;

use spark_cuda::TRAIN_KERNELS_CU;
use spark_cuda::cuda::CudaContext;
use spark_cuda::train::{GuidedLossOptions, KlMode, LoraTrainConfig, SparkLoraTrainer};

fn lcg(state: &mut u64) -> f32 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let u = ((*state >> 40) as f32) / (16777216.0f32);
    (u * 2.0 - 1.0) * 3.0
}

fn cpu_guided_ref(
    logits: &[f32],
    ref_logits: &[f32],
    target: usize,
    forbs: &[i32],
    ce_s: f64,
    kl_s: f64,
    ul_s: f64,
    kl_mode: i32,
) -> (f64, f64, f64, Vec<f64>) {
    let v = logits.len();
    let max_p = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let sum_p: f64 = logits.iter().map(|&z| ((z as f64) - max_p).exp()).sum();
    let lse_p = max_p + sum_p.ln();
    let probs: Vec<f64> = logits.iter().map(|&z| ((z as f64) - lse_p).exp()).collect();

    let max_q = ref_logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let sum_q: f64 = ref_logits.iter().map(|&z| ((z as f64) - max_q).exp()).sum();
    let lse_q = max_q + sum_q.ln();
    let qprobs: Vec<f64> = ref_logits.iter().map(|&z| ((z as f64) - lse_q).exp()).collect();

    let ce = lse_p - (logits[target] as f64);
    let mut kl = 0.0f64;
    if kl_mode == 1 {
        for i in 0..v {
            if qprobs[i] > 0.0 {
                kl += qprobs[i] * (((ref_logits[i] as f64) - lse_q) - ((logits[i] as f64) - lse_p));
            }
        }
    } else if kl_mode == 2 {
        for i in 0..v {
            if probs[i] > 0.0 {
                kl += probs[i] * (((logits[i] as f64) - lse_p) - ((ref_logits[i] as f64) - lse_q));
            }
        }
    }

    let mut uniq = Vec::new();
    for &b in forbs {
        if b >= 0 && (b as usize) < v && (b as usize) != target && !uniq.contains(&(b as usize)) {
            uniq.push(b as usize);
        }
    }
    let mut ul = 0.0f64;
    let mut ul_sum = 0.0f64;
    for &b in &uniq {
        let denom = (1.0 - probs[b]).max(1e-5);
        ul += -denom.ln();
        ul_sum += probs[b] / denom;
    }

    let mut grad = vec![0.0f64; v];
    for i in 0..v {
        let ind = if i == target { 1.0 } else { 0.0 };
        let mut g = (probs[i] - ind) * ce_s;
        if kl_mode == 1 {
            g += kl_s * (probs[i] - qprobs[i]);
        } else if kl_mode == 2 && probs[i] > 0.0 {
            let lr = ((logits[i] as f64) - lse_p) - ((ref_logits[i] as f64) - lse_q);
            g += kl_s * probs[i] * (lr - kl);
        }
        g -= ul_s * ul_sum * probs[i];
        grad[i] = g;
    }
    for &b in &uniq {
        let denom = (1.0 - probs[b]).max(1e-5);
        grad[b] += ul_s * (probs[b] / denom);
    }
    (ce, kl, ul, grad)
}

fn cos_sim(a: &[f32], b: &[f32]) -> f64 {
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        dot += (x as f64) * (y as f64);
        na += (x as f64) * (x as f64);
        nb += (y as f64) * (y as f64);
    }
    if na == 0.0 || nb == 0.0 { 0.0 } else { dot / (na.sqrt() * nb.sqrt()) }
}

fn verify_kernel_parity() -> Result<(), String> {
    let _gpu_lock = spark_cuda::gpu_lock::GpuLease::acquire(0, "verify-guided-parity")?;
    let ctx = CudaContext::new(0)?;
    ctx.set_current()?;
    let arch = ctx.arch_string()?;
    let module = ctx.compile_module_precise(TRAIN_KERNELS_CU, "spark_train.cu", &arch)?;
    let func = ctx.get_fn(module, "ce_guided_fwd_bwd_f32")?;

    let v = 131072usize;
    let c = 4usize;
    let max_forb = 16usize;
    let mut rng = 0x123456789abcdefu64;
    let mut logits_host = vec![0f32; c * v];
    let mut ref_host = vec![0f32; c * v];
    for i in 0..(c * v) {
        logits_host[i] = lcg(&mut rng);
        ref_host[i] = lcg(&mut rng);
    }
    // Elevate a few forbidden tokens so unlikelihood signal is non-trivial.
    let targets = [17i32, 2048, 65535, 131000];
    let mut forbs_flat = vec![-1i32; c * max_forb];
    // Row 0: two valid forbidden + dup + target (must dedup and skip target).
    forbs_flat[0] = 42;
    forbs_flat[1] = 42;
    forbs_flat[2] = targets[0];
    forbs_flat[3] = 999;
    logits_host[42] = 6.0;
    logits_host[999] = 5.5;
    // Row 1: no forbidden tokens.
    // Row 2: one high-prob forbidden token.
    forbs_flat[2 * max_forb] = 12345;
    logits_host[2 * v + 12345] = 6.5;
    // Row 3: multiple forbidden tokens.
    forbs_flat[3 * max_forb] = 5;
    forbs_flat[3 * max_forb + 1] = 100;
    forbs_flat[3 * max_forb + 2] = 50000;
    logits_host[3 * v + 5] = 5.2;
    logits_host[3 * v + 100] = 5.8;

    // Finite-difference sanity check of CPU analytical gradient on row 0 (small slice).
    {
        let small_logits = vec![0.4f32, -0.7, 1.5, 0.2, 1.9, -0.3];
        let small_ref = vec![0.1f32, 0.5, 0.8, -0.4, 1.1, 0.3];
        let f_val = |ls: &[f64], km: i32| -> f64 {
            let mp = ls.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let sp: f64 = ls.iter().map(|z| (z - mp).exp()).sum();
            let lse_p = mp + sp.ln();
            let p: Vec<f64> = ls.iter().map(|z| (z - lse_p).exp()).collect();
            let mq = small_ref.iter().map(|&x| x as f64).fold(f64::NEG_INFINITY, f64::max);
            let sq: f64 = small_ref.iter().map(|&x| ((x as f64) - mq).exp()).sum();
            let lse_q = mq + sq.ln();
            let q: Vec<f64> = small_ref.iter().map(|&x| ((x as f64) - lse_q).exp()).collect();
            let ce = lse_p - ls[2];
            let kl: f64 = if km == 1 {
                (0..6).map(|i| q[i] * (((small_ref[i] as f64) - lse_q) - (ls[i] - lse_p))).sum()
            } else {
                (0..6).map(|i| p[i] * ((ls[i] - lse_p) - ((small_ref[i] as f64) - lse_q))).sum()
            };
            let ul = -(1.0 - p[4]).ln() - (1.0 - p[0]).ln();
            0.7 * ce + 0.3 * kl + 0.5 * ul
        };
        for km in [1, 2] {
            let (_, _, _, ana) = cpu_guided_ref(&small_logits, &small_ref, 2, &[4, 0], 0.7, 0.3, 0.5, km);
            let eps = 1e-6;
            for i in 0..6 {
                let mut lp: Vec<f64> = small_logits.iter().map(|&x| x as f64).collect();
                let mut lm = lp.clone();
                lp[i] += eps;
                lm[i] -= eps;
                let num = (f_val(&lp, km) - f_val(&lm, km)) / (2.0 * eps);
                let diff = (num - ana[i]).abs();
                if diff > 1e-7 {
                    return Err(format!("CPU FD check failed km={km} i={i}: ana={} num={num} diff={diff}", ana[i]));
                }
            }
        }
        println!("KERNEL_FD_CPU_OK");
    }

    let d_logits = ctx.alloc(c * v * 4)?;
    let d_ref = ctx.alloc(c * v * 4)?;
    let d_targets = ctx.alloc(c * 4)?;
    let d_forb = ctx.alloc(c * max_forb * 4)?;
    let d_ce_s = ctx.alloc(c * 4)?;
    let d_kl_s = ctx.alloc(c * 4)?;
    let d_ul_s = ctx.alloc(c * 4)?;
    let d_ce_l = ctx.alloc(c * 4)?;
    let d_kl_l = ctx.alloc(c * 4)?;
    let d_ul_l = ctx.alloc(c * 4)?;

    let to_bytes = |s: &[f32]| -> Vec<u8> { s.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let to_ibytes = |s: &[i32]| -> Vec<u8> { s.iter().flat_map(|x| x.to_le_bytes()).collect() };
    ctx.htod_async(d_ref, &to_bytes(&ref_host))?;
    ctx.htod_async(d_targets, &to_ibytes(&targets))?;
    ctx.htod_async(d_forb, &to_ibytes(&forbs_flat))?;

    let cases: [(&str, i32, [f32; 4], [f32; 4], [f32; 4]); 4] = [
        ("ce_only", 0, [0.25, 0.5, 0.0, 0.75], [0.0; 4], [0.0; 4]),
        ("forward_kl_ul", 1, [0.3, 0.0, 0.5, 0.2], [0.15, 0.2, 0.1, 0.25], [0.4, 0.0, 0.8, 0.3]),
        ("reverse_kl_ul", 2, [0.3, 0.2, 0.5, 0.0], [0.15, 0.2, 0.1, 0.25], [0.4, 0.0, 0.8, 0.3]),
        ("pure_reverse_kl", 2, [0.0; 4], [0.25; 4], [0.0; 4]),
    ];

    for (label, km, ce_s, kl_s, ul_s) in cases {
        ctx.htod_async(d_logits, &to_bytes(&logits_host))?;
        ctx.htod_async(d_ce_s, &to_bytes(&ce_s))?;
        ctx.htod_async(d_kl_s, &to_bytes(&kl_s))?;
        ctx.htod_async(d_ul_s, &to_bytes(&ul_s))?;
        let mut mf_i = max_forb as i32;
        let mut v_i = v as i32;
        let mut c_i = c as i32;
        let mut km_i = km;
        ctx.launch(func, (c as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_logits as *const u64) as *mut c_void,
            (&d_ref as *const u64) as *mut c_void,
            (&d_targets as *const u64) as *mut c_void,
            (&d_forb as *const u64) as *mut c_void,
            (&mut mf_i as *mut i32) as *mut c_void,
            (&d_ce_s as *const u64) as *mut c_void,
            (&d_kl_s as *const u64) as *mut c_void,
            (&d_ul_s as *const u64) as *mut c_void,
            (&d_ce_l as *const u64) as *mut c_void,
            (&d_kl_l as *const u64) as *mut c_void,
            (&d_ul_l as *const u64) as *mut c_void,
            (&mut v_i as *mut i32) as *mut c_void,
            (&mut c_i as *mut i32) as *mut c_void,
            (&mut km_i as *mut i32) as *mut c_void,
        ])?;
        let mut g_b = vec![0u8; c * v * 4];
        let mut ce_b = vec![0u8; c * 4];
        let mut kl_b = vec![0u8; c * 4];
        let mut ul_b = vec![0u8; c * 4];
        ctx.dtoh_sync(&mut g_b, d_logits)?;
        ctx.dtoh_sync(&mut ce_b, d_ce_l)?;
        ctx.dtoh_sync(&mut kl_b, d_kl_l)?;
        ctx.dtoh_sync(&mut ul_b, d_ul_l)?;

        let mut max_loss_err = 0.0f64;
        let mut max_grad_err = 0.0f64;
        let mut all_gpu_g = Vec::with_capacity(c * v);
        let mut all_ref_g = Vec::with_capacity(c * v);
        for row in 0..c {
            let gpu_ce = f32::from_le_bytes(ce_b[row * 4..row * 4 + 4].try_into().unwrap()) as f64;
            let gpu_kl = f32::from_le_bytes(kl_b[row * 4..row * 4 + 4].try_into().unwrap()) as f64;
            let gpu_ul = f32::from_le_bytes(ul_b[row * 4..row * 4 + 4].try_into().unwrap()) as f64;
            let (ref_ce, ref_kl, ref_ul, ref_g) = cpu_guided_ref(
                &logits_host[row * v..(row + 1) * v],
                &ref_host[row * v..(row + 1) * v],
                targets[row] as usize,
                &forbs_flat[row * max_forb..(row + 1) * max_forb],
                ce_s[row] as f64,
                kl_s[row] as f64,
                ul_s[row] as f64,
                km,
            );
            max_loss_err = max_loss_err
                .max((gpu_ce - ref_ce).abs())
                .max((gpu_kl - ref_kl).abs())
                .max((gpu_ul - ref_ul).abs());
            for i in 0..v {
                let off = (row * v + i) * 4;
                let gv = f32::from_le_bytes(g_b[off..off + 4].try_into().unwrap());
                let rv = ref_g[i] as f32;
                max_grad_err = max_grad_err.max(((gv as f64) - ref_g[i]).abs());
                all_gpu_g.push(gv);
                all_ref_g.push(rv);
            }
        }
        let cs = cos_sim(&all_gpu_g, &all_ref_g);
        println!("KERNEL_PARITY {label}: max_loss_err={max_loss_err:.3e} max_grad_err={max_grad_err:.3e} cos={cs:.8}");
        if max_loss_err > 1e-4 || max_grad_err > 1e-4 || cs < 0.999999 {
            return Err(format!("kernel parity failed for {label}"));
        }
    }

    for ptr in [d_logits, d_ref, d_targets, d_forb, d_ce_s, d_kl_s, d_ul_s, d_ce_l, d_kl_l, d_ul_l] {
        ctx.free(ptr);
    }
    ctx.unload_module(module);
    Ok(())
}

fn verify_model_parity(model_dir: &str) -> Result<(), String> {
    let cfg = LoraTrainConfig {
        rank: 16,
        alpha: 32.0,
        dropout: 0.0,
        max_seq_len: 64,
        seed: 42,
    };
    let trainer = SparkLoraTrainer::new(Path::new(model_dir), cfg)?;

    let ids = vec![1i32, 42, 128, 256, 512, 1024, 2048, 4096, 8192, 16384];
    let labels = vec![-100i32, -100, -100, -100, 512, 1024, 2048, 4096, 8192, 16384];
    let rej_ids = vec![1i32, 42, 128, 256, 999, 1111, 2222, 3333, 4444, 5555];
    let rej_labels = vec![-100i32, -100, -100, -100, 999, 1111, 2222, 3333, 4444, 5555];

    // 1. Fresh LoRA (B == 0): guided KL against frozen base must be ~0 and match forward_backward_sample.
    trainer.zero_grads()?;
    let (base_ce, base_nv) = trainer.forward_backward_sample(&ids, &labels, 1.0, true, 0)?;
    let (base_da, base_db) = trainer.read_lora_grad(0, "qkv")?;
    let (base_down_da, base_down_db) = trainer.read_lora_grad(35, "down")?;

    trainer.zero_grads()?;
    let g_zero = trainer.forward_backward_guided(
        &ids, &labels, None, None, 1.0, true, 0,
        GuidedLossOptions {
            kl_mode: KlMode::Forward,
            kl_beta: 0.5,
            ul_weight: 0.0,
            normalize_by_weight: true,
            include_kl_in_eval: true,
        },
    )?;
    let (g_da, g_db) = trainer.read_lora_grad(0, "qkv")?;
    let (g_down_da, g_down_db) = trainer.read_lora_grad(35, "down")?;
    let ce_diff = (g_zero.ce_loss - base_ce).abs();
    let cos_l0_a = cos_sim(&base_da, &g_da);
    let cos_l0_b = cos_sim(&base_db, &g_db);
    let cos_l35_b = cos_sim(&base_down_db, &g_down_db);
    println!(
        "MODEL_ZERO_LORA_KL_FWD: base_ce={base_ce:.6} guided_ce={:.6} ce_diff={ce_diff:.3e} kl={:.3e} nv={base_nv}/{} cos_l0_a={cos_l0_a:.6} cos_l0_b={cos_l0_b:.6} cos_l35_b={cos_l35_b:.6}",
        g_zero.ce_loss, g_zero.kl_loss, g_zero.n_valid,
    );
    if ce_diff > 1e-4 || g_zero.kl_loss > 1e-5 || cos_l0_b < 0.9995 || cos_l35_b < 0.99999 {
        return Err("zero-lora KL parity failed".into());
    }
    let _ = base_down_da;
    let _ = g_down_da;

    // 2. Non-zero LoRA perturbation: check KL > 0, UL reduces forbidden prob, and RPO gradient directional derivative!
    let mut snap = trainer.snapshot_loras_cpu()?;
    let mut rng = 0xdeadbeefu64;
    for (_, b) in &mut snap {
        for v in b.iter_mut() {
            *v = lcg(&mut rng) * 0.002;
        }
    }
    trainer.restore_loras_cpu(&snap)?;

    let st_fwd = trainer.forward_backward_guided(
        &ids, &labels, None, None, 0.0, false, 0,
        GuidedLossOptions {
            kl_mode: KlMode::Forward,
            kl_beta: 0.2,
            ul_weight: 0.0,
            normalize_by_weight: true,
            include_kl_in_eval: true,
        },
    )?;
    let st_rev = trainer.forward_backward_guided(
        &ids, &labels, None, None, 0.0, false, 0,
        GuidedLossOptions {
            kl_mode: KlMode::Reverse,
            kl_beta: 0.2,
            ul_weight: 0.0,
            normalize_by_weight: true,
            include_kl_in_eval: true,
        },
    )?;
    println!(
        "MODEL_NONZERO_KL: fwd_kl={:.6} rev_kl={:.6} ce={:.6}",
        st_fwd.kl_loss, st_rev.kl_loss, st_fwd.ce_loss
    );
    if st_fwd.kl_loss <= 1e-5 || st_rev.kl_loss <= 1e-5 {
        return Err("expected positive KL with non-zero LoRA".into());
    }

    // 3. Weighted CE parity: all-zero weights must produce EXACT zero gradient;
    //    weight=0 on first 3 valid tokens must match masking labels=-100 on them (within BF16 M=3 vs M=6 GEMM rounding).
    let zero_all = vec![0.0f32; ids.len()];
    trainer.zero_grads()?;
    let _ = trainer.forward_backward_guided(&ids, &labels, Some(&zero_all), None, 1.0, true, 0, GuidedLossOptions::default())?;
    let (_, db_z35) = trainer.read_lora_grad(35, "down")?;
    let z35_max = db_z35.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if z35_max != 0.0 {
        return Err(format!("all-zero weights leaked gradient: max={z35_max}"));
    }
    println!("MODEL_ZERO_WEIGHT_EXACT_ZERO_OK (max={z35_max})");

    let masked_labels = vec![-100i32, -100, -100, -100, -100, -100, -100, 4096, 8192, 16384];
    let weights_zero = vec![0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0, 2.0];
    trainer.zero_grads()?;
    let st_mask = trainer.forward_backward_guided(&ids, &masked_labels, None, None, 1.0, true, 0, GuidedLossOptions::default())?;
    let (_, db_mask_35) = trainer.read_lora_grad(35, "down")?;
    let (_, db_mask) = trainer.read_lora_grad(17, "down")?;
    trainer.zero_grads()?;
    let _ = trainer.forward_backward_guided(&ids, &masked_labels, None, None, 1.0, true, 0, GuidedLossOptions::default())?;
    let (_, db_mask_rep) = trainer.read_lora_grad(17, "down")?;
    trainer.zero_grads()?;
    let st_w = trainer.forward_backward_guided(&ids, &labels, Some(&weights_zero), None, 1.0, true, 0, GuidedLossOptions::default())?;
    let (_, db_w_35) = trainer.read_lora_grad(35, "down")?;
    let (_, db_w) = trainer.read_lora_grad(17, "down")?;
    let w_ce_diff = (st_mask.ce_loss - st_w.ce_loss).abs();
    let w_cos_35 = cos_sim(&db_mask_35, &db_w_35);
    let rep_cos_17 = cos_sim(&db_mask, &db_mask_rep);
    let w_cos = cos_sim(&db_mask, &db_w);
    let max_d35 = db_mask_35.iter().zip(db_w_35.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    let max_a35 = db_mask_35.iter().map(|a| a.abs()).fold(0.0f32, f32::max);
    println!(
        "MODEL_WEIGHT_MASK_PARITY: mask_ce={:.6} w_ce={:.6} diff={w_ce_diff:.3e} cos_l35_down_b={w_cos_35:.7} (max_diff={max_d35:.3e}/max={max_a35:.3e}) rep_cos_l17={rep_cos_17:.7} cos_l17_down_b={w_cos:.7}",
        st_mask.ce_loss, st_w.ce_loss
    );
    if w_ce_diff > 1e-4 || w_cos_35 < 0.999 || w_cos < 0.998 {
        return Err("weighted CE mask parity failed".into());
    }

    // 4. RPO/DPO directional derivative check vs finite difference of forward_sum_logp!
    let beta = 0.25f32;
    let rpo_alpha = 0.4f32;
    trainer.zero_grads()?;
    let rpo_st = trainer.step_rpo_pair(
        &ids, &labels, &rej_ids, &rej_labels, beta, rpo_alpha, false, 1.0, true, 0, 0,
    )?;
    // Build a deterministic perturbation ONLY on layer 35 down.B (fast & high-leverage).
    let (da35, db35) = trainer.read_lora_grad(35, "down")?;
    let _ = da35;
    let mut dir = vec![0f32; db35.len()];
    let mut norm2 = 0.0f64;
    for (i, d) in dir.iter_mut().enumerate() {
        *d = db35[i];
        norm2 += (*d as f64) * (*d as f64);
    }
    let dir_norm = norm2.sqrt();
    if dir_norm == 0.0 {
        return Err("RPO grad on layer 35 down.B is zero".into());
    }
    for d in &mut dir {
        *d = (*d as f64 / dir_norm) as f32;
    }
    let ana_dir_deriv = dir_norm; // <grad, grad/||grad||> = ||grad||

    let (ref_w, nw) = trainer.forward_sum_logp(&ids, &labels, false, 0.0, 0)?;
    let (ref_l, _) = trainer.forward_sum_logp(&rej_ids, &rej_labels, false, 0.0, 0)?;
    let eval_obj = |tr: &SparkLoraTrainer| -> Result<f64, String> {
        let (cw, _) = tr.forward_sum_logp(&ids, &labels, true, 0.0, 0)?;
        let (cl, _) = tr.forward_sum_logp(&rej_ids, &rej_labels, true, 0.0, 0)?;
        let m = (beta as f64) * ((cw - ref_w) - (cl - ref_l));
        let dpo = if m >= 0.0 { (-m).exp().ln_1p() } else { -m + m.exp().ln_1p() };
        Ok(dpo + (rpo_alpha as f64) * (-cw / (nw as f64)))
    };
    let eps = 1e-2f32; // BF16-visible perturbation
    let down_idx = 35 * 5 + 4;
    let mut snap_p = snap.clone();
    let mut snap_m = snap.clone();
    for i in 0..dir.len() {
        snap_p[down_idx].1[i] += eps * dir[i];
        snap_m[down_idx].1[i] -= eps * dir[i];
    }
    trainer.restore_loras_cpu(&snap_p)?;
    let lp = eval_obj(&trainer)?;
    trainer.restore_loras_cpu(&snap_m)?;
    let lm = eval_obj(&trainer)?;
    let num_dir_deriv = (lp - lm) / (2.0 * (eps as f64));
    let rel_err = (num_dir_deriv - ana_dir_deriv).abs() / ana_dir_deriv.max(1e-6);
    println!(
        "MODEL_RPO_FD: total={:.5} margin={:.5} ana_dd={ana_dir_deriv:.5} num_dd={num_dir_deriv:.5} rel_err={rel_err:.4}",
        rpo_st.total_loss, rpo_st.margin
    );
    if rel_err > 0.15 || ana_dir_deriv * num_dir_deriv <= 0.0 {
        return Err(format!("RPO finite-diff mismatch: ana={ana_dir_deriv} num={num_dir_deriv} rel_err={rel_err}"));
    }

    // 5. Unlikelihood-only step strictly decreases forbidden token probability (increases -log(1-p_b) drop)!
    trainer.restore_loras_cpu(&snap)?;
    let mut forb_vec = vec![Vec::new(); ids.len()];
    let forb_tok = 2000i32;
    forb_vec[4] = vec![forb_tok];
    let zero_w = vec![0.0f32; ids.len()];
    let ul_opts = GuidedLossOptions {
        kl_mode: KlMode::None,
        kl_beta: 0.0,
        ul_weight: 50.0,
        normalize_by_weight: true,
        include_kl_in_eval: false,
    };
    let mut mut_trainer = trainer;
    mut_trainer.zero_grads()?;
    let before_ul = mut_trainer.forward_backward_guided(&ids, &labels, Some(&zero_w), Some(&forb_vec), 1.0, true, 0, ul_opts)?;
    let _ = mut_trainer.step_adamw(5e-3, 0.0, 5.0)?;
    let after_ul = mut_trainer.forward_backward_guided(&ids, &labels, Some(&zero_w), Some(&forb_vec), 0.0, false, 0, ul_opts)?;
    println!("MODEL_UL_STEP: ul_before={:.6e} ul_after={:.6e}", before_ul.ul_loss, after_ul.ul_loss);
    if after_ul.ul_loss >= before_ul.ul_loss {
        return Err(format!("expected UL loss to decrease: {} -> {}", before_ul.ul_loss, after_ul.ul_loss));
    }
    Ok(())
}

fn main() -> Result<(), String> {
    verify_kernel_parity()?;
    if let Some(model_dir) = env::args().nth(1) {
        verify_model_parity(&model_dir)?;
    }
    println!("ALL_GUIDED_PARITY_OK");
    Ok(())
}
