use std::ffi::c_void;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{
    EPS, FFN, H, N_HEADS, SLIDING_WINDOW, SparkTargetEngine, VOCAB,
};
use tokenizers::Tokenizer;

const Q8K_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef unsigned int uint32_t;
typedef int int32_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

// Re-quantize existing Q8_1 (K=32 blocks) into Q8_1 layout using a shared scale over GRP blocks (4=K128, 8=K256, 80+=row)!
// Strictly simulates exact Q8_K128 / Q8_K256 / Q8_row activation quantization without touching weights.
extern "C" __global__ void requant_q81_group(
    const BlockQ8_1* __restrict__ X_in,
    BlockQ8_1* __restrict__ X_out,
    int K, int M, int grp
) {
    int nb = K >> 5;
    int ng = (grp <= 0) ? 1 : (nb / grp);
    int gsize = (grp <= 0) ? nb : grp;
    int row = blockIdx.y, g = blockIdx.x;
    if (row >= M || g >= ng) return;
    int b0 = g * gsize, b1 = b0 + gsize;
    if (b1 > nb) b1 = nb;
    int tid = threadIdx.x;
    float amax = 0.0f;
    for (int b = b0 + tid; b < b1; b += blockDim.x) {
        const BlockQ8_1* xb = &X_in[(size_t)row * nb + b];
        float d = xb->d;
        for (int i = 0; i < 8; ++i) {
            int p = xb->qs[i];
            int8_t q0 = (int8_t)(p & 0xFF), q1 = (int8_t)((p >> 8) & 0xFF);
            int8_t q2 = (int8_t)((p >> 16) & 0xFF), q3 = (int8_t)(p >> 24);
            amax = fmaxf(amax, fmaxf(fmaxf(fabsf(q0*d), fabsf(q1*d)), fmaxf(fabsf(q2*d), fabsf(q3*d))));
        }
    }
    for (int off = 16; off > 0; off >>= 1) amax = fmaxf(amax, __shfl_down_sync(0xffffffffu, amax, off));
    __shared__ float sm[8];
    int wid = tid >> 5, lane = tid & 31;
    if (lane == 0) sm[wid] = amax;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
        for (int off = 4; off > 0; off >>= 1) v = fmaxf(v, __shfl_down_sync(0xffffffffu, v, off));
        if (lane == 0) { sm[0] = v / 127.0f; sm[1] = (v > 0.0f) ? (127.0f / v) : 0.0f; }
    }
    __syncthreads();
    float nd = sm[0], nid = sm[1];
    for (int b = b0 + tid; b < b1; b += blockDim.x) {
        const BlockQ8_1* xi = &X_in[(size_t)row * nb + b];
        BlockQ8_1* xo = &X_out[(size_t)row * nb + b];
        float od = xi->d;
        int sum_q = 0;
        for (int i = 0; i < 8; ++i) {
            int p = xi->qs[i];
            int out_p = 0;
            #pragma unroll
            for (int k = 0; k < 4; ++k) {
                int8_t old_q = (int8_t)((p >> (k * 8)) & 0xFF);
                int q = __float2int_rn((float)old_q * od * nid);
                if (q > 127) q = 127; if (q < -127) q = -127;
                sum_q += q;
                out_p |= ((int)(uint8_t)(int8_t)q) << (k * 8);
            }
            xo->qs[i] = out_p;
        }
        xo->d = nd;
        xo->s = nd * (float)sum_q;
    }
}
"#;

fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(Q8K_CU, "q8k.cu", &arch)?;
    let f_rq = eng.ctx.get_fn(m_mod, "requant_q81_group")?;

    let tokenizer = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| e.to_string())?;
    let text = concat!(
        "In Ada Lovelace (SM89), consumer GeForce GPUs throttle FP16/FP8 Tensor Core accumulation into FP32 ",
        "to half rate, while INT8 (m16n8k32.s8) and FP16-accumulated QMMA (m16n8k32.f16.e5m2.e5m2.f16) run at full rate. ",
        "在 Spark-X2.6-4B 的预填充阶段，我们把 Q4_K 权重离线转换为 OCP MXFP4 (E2M1 + UE8M0, block=32)，",
        "并在合作解码阶段通过 PRMT 查找表把 4 个 K=32 块对齐到同一指数最大值，直接喂入未限速的 E5M2 QMMA.F16 流水线。\n",
        "fn dot_mxfp4(a: &[u8], ae: &[u8], b: &[u8], be: &[u8]) -> f32 {\n",
        "    let mut acc = 0.0f32;\n",
        "    for blk in 0..ae.len() {\n",
        "        let scale = 2.0f32.powi(ae[blk] as i32 + be[blk] as i32 - 254);\n",
        "        let mut s = 0i32;\n",
        "        for i in 0..32 { s += decode(a, blk * 32 + i) * decode(b, blk * 32 + i); }\n",
        "        acc += (s as f32) * 0.25 * scale;\n",
        "    }\n",
        "    acc\n",
        "}\n",
        "To guarantee zero FP16 accumulator overflow on real Transformer outlier activations, every token row is scaled ",
        "by a power-of-two factor so its quantized E5M2 values stay bounded by 32.0, keeping the 128-element partial sum ",
        "strictly below 24576 << 65504. 这个方案是否可以在保持 4.25 bpw 权重体积的同时大幅提升 Prefill 吞吐？",
        "Let us run a full 36-layer end-to-end validation comparing cosine similarity, KL divergence, top-1 agreement, ",
        "teacher-forced perplexity, and cold prefill latency directly against the production Q4_K engine."
    );
    let enc = tokenizer.encode(text, true).map_err(|e| e.to_string())?;
    let mut ids: Vec<i32> = enc.get_ids().iter().map(|&x| x as i32).collect();
    while ids.len() < 256 { let e = ids.clone(); ids.extend(e); }
    ids.truncate(256);

    let m = 256usize;
    let d_all_h = eng.ctx.alloc(m * H * 4)?;
    let d_all_xq8 = eng.ctx.alloc(m * (H / 32) * 40)?;
    let d_lr = eng.ctx.alloc(m * VOCAB * 4)?;
    let d_ln = eng.ctx.alloc(m * VOCAB * 4)?;

    let rq = |dx: u64, k: usize, grp: i32| -> Result<(), String> {
        if grp == 1 { return Ok(()); }
        let nb = k / 32;
        let ng = if grp <= 0 { 1 } else { nb / grp as usize };
        let (mut ki, mut mi, mut gi) = (k as i32, m as i32, grp);
        eng.ctx.launch(f_rq, (ng as u32, m as u32, 1), (256, 1, 1), 0, &mut [
            (&dx as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut gi as *mut i32) as *mut c_void,
        ])
    };

    let run = |grp: i32, include_ao: bool, out_logits: u64| -> Result<(), String> {
        eng.clear_kv()?; eng.set_pos(0)?;
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        eng.ctx.htod_async(eng.d_p_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0;
        eng.ctx.launch(eng.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&eng.token_embd as *const u64) as *mut c_void, (&eng.d_p_ids as *const u64) as *mut c_void,
            (&eng.d_p_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let mut prev_res: u64 = 0;
        for lw in &eng.layers {
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            rq(eng.d_p_xq8, H, grp)?;
            {
                let (mut ni, mut ki) = (lw.attn_qkv.n_out as i32, lw.attn_qkv.k_in as i32);
                let kf = if lw.attn_qkv.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, ((m as u32).div_ceil(32), (lw.attn_qkv.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.attn_qkv.mma_qs as *const u64) as *mut c_void, (&lw.attn_qkv.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&eng.d_p_qkv as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            eng.ctx.launch(eng.k.gate_proj_sigmoid_bf16, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_gate.ptr as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            eng.ctx.launch(eng.k.rope_kv_write_f16, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&eng.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void,
            ])?;
            eng.ctx.launch(eng.k.attn_gqa_gated_quant_q8_1, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&eng.d_p_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&eng.d_p_gate as *const u64) as *mut c_void,
                (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
            ])?;
            if include_ao { rq(eng.d_p_ao_q8, lw.attn_out.k_in, grp)?; }
            {
                let (mut ni, mut ki) = (lw.attn_out.n_out as i32, lw.attn_out.k_in as i32);
                eng.ctx.launch(eng.k.q80_batch_mma, ((m as u32).div_ceil(32), (lw.attn_out.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.attn_out.mma_qs as *const u64) as *mut c_void, (&lw.attn_out.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            rq(eng.d_p_xq8, H, grp)?;
            {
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
                ])?;
            }
            eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                (&eng.d_p_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            rq(eng.d_p_fq8, FFN, grp)?;
            {
                let (mut ni, mut ki) = (lw.ffn_down.n_out as i32, lw.ffn_down.k_in as i32);
                let kf = if lw.ffn_down.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, ((m as u32).div_ceil(32), (lw.ffn_down.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.ffn_down.mma_qs as *const u64) as *mut c_void, (&lw.ffn_down.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void, (&eng.d_p_fd as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            prev_res = eng.d_p_fd;
        }
        eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
            (&eng.output_norm as *const u64) as *mut c_void, (&d_all_h as *const u64) as *mut c_void,
            (&d_all_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
        ])?;
        let mut off = 0usize;
        while off < m {
            let sub = (m - off).min(8);
            let x_sub = d_all_xq8 + (off * (H / 32) * 40) as u64;
            let y_sub = out_logits + (off * VOCAB * 4) as u64;
            let (mut ni, mut ki, mut si) = (VOCAB as i32, H as i32, sub as i32);
            eng.ctx.launch(eng.k.q80_m8, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&eng.output_weight.ptr as *const u64) as *mut c_void, (&x_sub as *const u64) as *mut c_void,
                (&y_sub as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void,
            ])?;
            off += sub;
        }
        eng.ctx.sync()?;
        Ok(())
    };

    println!("=== Exact Q4_K/Q6_K/Q8_0 Weights x Coarse Q8_K Activation Ablation (256 real tokens) ===");
    run(1, false, d_lr)?;
    let lr = read_f32(&eng.ctx, d_lr, m * VOCAB)?;
    let mut ref_nll = 0.0f64;
    for p in 0..(m - 1) {
        let rr = &lr[p*VOCAB..(p+1)*VOCAB];
        let mx = rr.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let zr = rr.iter().map(|&v| ((v - mx) as f64).exp()).sum::<f64>().ln();
        ref_nll += -((rr[ids[p+1] as usize] - mx) as f64 - zr);
    }
    println!("  [REF] Q8_K32 (prod)         : PPL={:.3}", (ref_nll / 255.0).exp());

    for (label, grp, inc_ao) in [
        ("Q8_K128 (qkv/fg/fu/fd)", 4, false),
        ("Q8_K256 (qkv/fg/fu/fd)", 8, false),
        ("Q8_row  (qkv/fg/fu/fd)", 0, false),
        ("Q8_K256 (ALL incl ao)",  8, true),
    ] {
        run(grp, inc_ao, d_ln)?;
        let ln = read_f32(&eng.ctx, d_ln, m * VOCAB)?;
        let (mut kl_s, mut nll, mut agree, mut sc) = (0.0f64, 0.0f64, 0usize, 0.0f64);
        for p in 0..(m - 1) {
            let rr = &lr[p*VOCAB..(p+1)*VOCAB]; let nn = &ln[p*VOCAB..(p+1)*VOCAB];
            let (mut mr, mut mn, mut ar, mut an, mut dot, mut r2, mut n2) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0, 0, 0.0f64, 0.0f64, 0.0f64);
            for i in 0..VOCAB {
                if rr[i] > mr { mr = rr[i]; ar = i; } if nn[i] > mn { mn = nn[i]; an = i; }
                dot += (rr[i] as f64) * (nn[i] as f64); r2 += (rr[i] as f64).powi(2); n2 += (nn[i] as f64).powi(2);
            }
            sc += dot / (r2.sqrt() * n2.sqrt()).max(1e-30);
            if ar == an { agree += 1; }
            let zr = rr.iter().map(|&v| ((v - mr) as f64).exp()).sum::<f64>().ln();
            let zn = nn.iter().map(|&v| ((v - mn) as f64).exp()).sum::<f64>().ln();
            for i in 0..VOCAB { let lq = (rr[i]-mr) as f64 - zr; let lw = (nn[i]-mn) as f64 - zn; kl_s += lq.exp() * (lq - lw); }
            nll += -((nn[ids[p+1] as usize] - mn) as f64 - zn);
        }
        println!("  {label:28}: cos={:.5} KL={:.5} top1={agree:3}/255 ({:4.1}%) PPL={:.3}",
                 sc / 255.0, kl_s / 255.0, agree as f64 / 255.0 * 100.0, (nll / 255.0).exp());
    }
    Ok(())
}
