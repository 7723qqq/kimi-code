use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{
    EPS, FFN, H, N_HEADS, N_LAYERS, SLIDING_WINDOW, SparkTargetEngine, VOCAB,
};
use tokenizers::Tokenizer;

const DIAG_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ float e4m3_to_f32(uint8_t e) {
    uint32_t h2; asm volatile("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"((uint16_t)e));
    return fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
}
__device__ __forceinline__ float e5m2_to_f32(uint8_t e) {
    uint32_t h2; asm volatile("cvt.rn.f16x2.e5m2x2 %0, %1;" : "=r"(h2) : "h"((uint16_t)e));
    return fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
}
__device__ __forceinline__ uint8_t f32_to_e4m3(float x) {
    uint16_t p; asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x));
    return (uint8_t)(p & 0xFFu);
}
__device__ __forceinline__ uint8_t f32_to_e5m2(float x) {
    uint16_t p; asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x));
    return (uint8_t)(p & 0xFFu);
}
__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
}
__device__ __forceinline__ void get_scale_min_k4_dev(int j, const uint8_t* q, uint8_t& d, uint8_t& m) {
    if (j < 4) { d = q[j] & 63; m = q[j + 4] & 63; }
    else { d = (q[j + 4] & 0x0F) | ((q[j - 4] >> 6) << 4); m = (q[j + 4] >> 4) | ((q[j] >> 6) << 4); }
}
__device__ __forceinline__ float warp_sum(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
    return v;
}
__device__ __forceinline__ float warp_max(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v = fmaxf(v, __shfl_down_sync(0xffffffffu, v, off));
    return v;
}
__device__ __forceinline__ float safe_row_pow2_scale(float amax) {
    if (amax <= 0.0f) return 1.0f;
    int e = (int)floorf(log2f(amax)) - 4 + 127;
    if (e < 100) e = 100;
    if (e > 155) e = 155;
    return pow2_exp_f32(e);
}

// Re-quantize a Q4_K tensor IN-PLACE? No, write to a scratch F32 or Q4_K-friendly? Even simpler:
// write a simulated quantized F32 matrix [N, K] (Wait: 10240*2560*4 = 100 MB, 108 tensors = 10 GB, too big!).
// Instead: do in-kernel fake-quant inside a fast fp16/f32 GEMM OR simulate per-block right in-place on 1 scratch mat per call!
// Wait: dequantize Q4_K -> BF16/F16/F32 scratch buffer (~100 MB max!) -> apply fake-quant (MXFP4 / NVFP4 / E4M3) -> run cuBLAS-style tiled?
// Even simpler: write a 16x16 tiled? No, warp-per-row dot product for 10240x2560 at M=256 is 6.7B ops -> 5ms/layer -> 180ms total = super fast!
// 1. Dequantize Q4_K -> F32 buffer (and optionally quantize/dequantize MXFP4 or NVFP4 with MSE scale!)
//    mode: 0=exact Q4_K, 1=MXFP4 (bs=32, UE8M0, mse), 2=NVFP4 (bs=16, E4M3, mse), 3=E4M3 (per-block 32 scaled), 4=Q4_K-grid-exact-E2M1
extern "C" __global__ void dequant_q4k_fakeq(
    const uint8_t* __restrict__ W_q4k,
    float* __restrict__ W_out, // [N, K] float (actually half? use float for zero extra err!)
    int N, int K, int mode
) {
    // 1 thread per 32-element block
    const int nb = K >> 5, nsb = K >> 8;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)N * nb) return;
    int r = (int)(idx / nb), b = (int)(idx - (size_t)r * nb);
    int sb = b >> 3, sub = b & 7, g = sub >> 1, is_hi = sub & 1;
    const uint8_t* bp = W_q4k + ((size_t)r * nsb + sb) * 144;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    float dmin = fp16_to_f32((uint16_t)bp[2] | ((uint16_t)bp[3] << 8));
    uint8_t sc, mn; get_scale_min_k4_dev(sub, bp + 4, sc, mn);
    float d1 = d * (float)sc, dm1 = dmin * (float)mn;
    const uint8_t* qs = bp + 16 + g * 32;
    float v[32];
    float amax = 0.0f;
    #pragma unroll
    for (int l = 0; l < 32; ++l) {
        v[l] = d1 * (float)(is_hi ? (qs[l] >> 4) : (qs[l] & 0x0F)) - dm1;
        amax = fmaxf(amax, fabsf(v[l]));
    }
    const float e2m1_pos[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
    if (mode == 1 && amax > 0.0f) {
        // MXFP4 bs=32 UE8M0 MSE-optimal
        int eb0 = (int)ceilf(log2f(amax / 6.0f)) + 127;
        int best_eb = eb0; float best_err = 1e38f;
        for (int delta = -2; delta <= 0; ++delta) {
            int cand = eb0 + delta; if (cand < 1 || cand > 254) continue;
            float sc_c = pow2_exp_f32(cand), inv_s = pow2_exp_f32(254 - cand), err = 0.0f;
            #pragma unroll
            for (int l = 0; l < 32; ++l) {
                float a = fabsf(v[l]) * inv_s, bq = 0.0f, bd = 1e38f;
                #pragma unroll
                for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
                float diff = fabsf(v[l]) - bq * sc_c; err += diff * diff;
            }
            if (err < best_err) { best_err = err; best_eb = cand; }
        }
        float sc_c = pow2_exp_f32(best_eb), inv_s = pow2_exp_f32(254 - best_eb);
        #pragma unroll
        for (int l = 0; l < 32; ++l) {
            float a = fabsf(v[l]) * inv_s, bq = 0.0f, bd = 1e38f;
            #pragma unroll
            for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
            v[l] = (v[l] < 0.0f ? -bq : bq) * sc_c;
        }
    } else if (mode == 2 && amax > 0.0f) {
        // NVFP4 bs=16 E4M3 scale (simulated exact, tensor global scale = 1.0 scaled to mid E4M3 range!)
        #pragma unroll
        for (int h = 0; h < 2; ++h) {
            float am = 0.0f;
            #pragma unroll
            for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[h * 16 + l]));
            if (am > 0.0f) {
                float raw_s = am / 6.0f;
                // Shift into exact E4M3 normal/subnormal range (down to ~3e-5, up to amax=42.0)
                float sc_e4 = e4m3_to_f32(f32_to_e4m3(raw_s * 64.0f)) * (1.0f / 64.0f);
                if (sc_e4 <= 0.0f) sc_e4 = raw_s;
                float best_s = sc_e4, best_err = 1e38f;
                for (int m = 0; m < 4; ++m) {
                    float mult = (m == 0) ? 1.0f : (m == 1 ? 0.875f : (m == 2 ? 0.75f : 0.625f));
                    float cand_s = e4m3_to_f32(f32_to_e4m3(raw_s * mult * 64.0f)) * (1.0f / 64.0f);
                    if (cand_s <= 0.0f) continue;
                    float inv_s = 1.0f / cand_s, err = 0.0f;
                    #pragma unroll
                    for (int l = 0; l < 16; ++l) {
                        float a = fabsf(v[h * 16 + l]) * inv_s, bq = 0.0f, bd = 1e38f;
                        #pragma unroll
                        for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
                        float diff = fabsf(v[h * 16 + l]) - bq * cand_s; err += diff * diff;
                    }
                    if (err < best_err) { best_err = err; best_s = cand_s; }
                }
                float inv_s = 1.0f / best_s;
                #pragma unroll
                for (int l = 0; l < 16; ++l) {
                    float x = v[h * 16 + l]; float a = fabsf(x) * inv_s, bq = 0.0f, bd = 1e38f;
                    #pragma unroll
                    for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
                    v[h * 16 + l] = (x < 0.0f ? -bq : bq) * best_s;
                }
            }
        }
    } else if (mode == 3 && amax > 0.0f) {
        // E4M3 FP8 block=32 (with pow2 exponent scale into E4M3 normal range)
        int e = (int)ceilf(log2f(amax / 240.0f)) + 127;
        float sc_c = pow2_exp_f32(e), inv_s = pow2_exp_f32(254 - e);
        #pragma unroll
        for (int l = 0; l < 32; ++l) v[l] = e4m3_to_f32(f32_to_e4m3(v[l] * inv_s)) * sc_c;
    } else if (mode == 4 && amax > 0.0f) {
        // INT4 symmetric bs=32 with FP16/pow2 scale (tests E2M1 log vs uniform INT4!)
        float sc_c = amax / 7.0f, inv_s = 7.0f / amax;
        #pragma unroll
        for (int l = 0; l < 32; ++l) {
            float q = rintf(v[l] * inv_s);
            if (q > 7.0f) q = 7.0f; if (q < -7.0f) q = -7.0f;
            v[l] = q * sc_c;
        }
    }
    float* dst = W_out + idx * 32;
    #pragma unroll
    for (int l = 0; l < 32; ++l) dst[l] = v[l];
}

// Fast activation fake-quant: E5M2 per-row pow2 (matches eval_w4x8_spark EXACTLY)
extern "C" __global__ void fakeq_x_e5m2_row(const float* __restrict__ x, float* __restrict__ y, int K, int M) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    const float* xr = x + (size_t)m * K;
    float* yr = y + (size_t)m * K;
    float amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) amax = fmaxf(amax, fabsf(xr[i]));
    amax = warp_max(amax);
    __shared__ float sm[32];
    if (lane == 0) sm[wid] = amax;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) { float sc = safe_row_pow2_scale(v); sm[1] = sc; sm[2] = 1.0f / sc; }
    }
    __syncthreads();
    float sc = sm[1], inv_s = sm[2];
    for (int i = tid; i < K; i += blockDim.x) yr[i] = e5m2_to_f32(f32_to_e5m2(xr[i] * inv_s)) * sc;
}

extern "C" __global__ void geglu_exact_f32(
    const float* __restrict__ gate, const float* __restrict__ up, float* __restrict__ out, int K, int M, int x_e5m2
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    const float* gr = gate + (size_t)m * K; const float* ur = up + (size_t)m * K;
    float* yr = out + (size_t)m * K;
    float amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) {
        float g = gr[i], u = ur[i];
        float v = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
        yr[i] = v;
        if (x_e5m2) amax = fmaxf(amax, fabsf(v));
    }
    if (x_e5m2) {
        amax = warp_max(amax);
        __shared__ float sm[32];
        if (lane == 0) sm[wid] = amax;
        __syncthreads();
        if (wid == 0) {
            float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
            v = warp_max(v);
            if (lane == 0) { float sc = safe_row_pow2_scale(v); sm[1] = sc; sm[2] = 1.0f / sc; }
        }
        __syncthreads();
        float sc = sm[1], inv_s = sm[2];
        for (int i = tid; i < K; i += blockDim.x) yr[i] = e5m2_to_f32(f32_to_e5m2(yr[i] * inv_s)) * sc;
    }
}

// Fast Tensor-Core FP32->TF32/F16? Use clean tiled FP32 GEMM (16x16? 32x32 shared mem BM=32,BN=64,BK=32, 256 thr!)
// Actually 256*10240*2560 = 6.7B MACs = 13.4 GFLOPs -> on 4070 Ti SUPER (44 TFLOPS FP32),
// even a 4x4 register-tiled F32 GEMM runs at ~25 TFLOPS -> 0.5 ms/matrix -> 54 ms total!
extern "C" __global__ __launch_bounds__(256) void gemm_f32_nt(
    const float* __restrict__ A, // [M, K]
    const float* __restrict__ B, // [N, K]
    float* __restrict__ C,       // [M, N]
    int M, int N, int K
) {
    // Tile BM=64, BN=64, BK=16, 16x16=256 threads, each computes 4x4 output!
    constexpr int BM = 64, BN = 64, BK = 16;
    __shared__ float sA[BK][BM + 1];
    __shared__ float sB[BK][BN + 1];
    int tx = threadIdx.x & 15, ty = threadIdx.x >> 4;
    int m0 = blockIdx.y * BM, n0 = blockIdx.x * BN;
    float acc[4][4] = {};
    for (int k0 = 0; k0 < K; k0 += BK) {
        #pragma unroll
        for (int i = threadIdx.x; i < BM * BK; i += 256) {
            int r = i / BK, c = i % BK;
            sA[c][r] = __ldg(&A[(size_t)(m0 + r) * K + k0 + c]);
        }
        #pragma unroll
        for (int i = threadIdx.x; i < BN * BK; i += 256) {
            int r = i / BK, c = i % BK;
            sB[c][r] = __ldg(&B[(size_t)(n0 + r) * K + k0 + c]);
        }
        __syncthreads();
        #pragma unroll
        for (int kk = 0; kk < BK; ++kk) {
            float a[4], b[4];
            #pragma unroll
            for (int u = 0; u < 4; ++u) { a[u] = sA[kk][ty * 4 + u]; b[u] = sB[kk][tx * 4 + u]; }
            #pragma unroll
            for (int i = 0; i < 4; ++i)
                #pragma unroll
                for (int j = 0; j < 4; ++j) acc[i][j] = fmaf(a[i], b[j], acc[i][j]);
        }
        __syncthreads();
    }
    #pragma unroll
    for (int i = 0; i < 4; ++i)
        #pragma unroll
        for (int j = 0; j < 4; ++j)
            C[(size_t)(m0 + ty * 4 + i) * N + n0 + tx * 4 + j] = acc[i][j];
}

// Compute residual add + RMSNorm -> y_f32 (also writes x += res)
extern "C" __global__ void res_add_rmsnorm_f32(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y, int K, int M, float eps
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * K;
    const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) {
        float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v;
    }
    ss = warp_sum(ss);
    __shared__ float sm[32];
    if (lane == 0) sm[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps);
    }
    __syncthreads();
    float rs = sm[0];
    for (int i = tid; i < K; i += blockDim.x) y[(size_t)m * K + i] = xr[i] * rs * w[i];
}
"#;

fn stats(q4: &[f32], w4: &[f32], next_tok: usize) -> (f64, f64, bool, f64, f64) {
    let (mut mq, mut mw, mut aq, mut aw) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0usize, 0usize);
    let (mut dot, mut q2, mut w2) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..q4.len() {
        if q4[i] > mq { mq = q4[i]; aq = i; }
        if w4[i] > mw { mw = w4[i]; aw = i; }
        dot += (q4[i] as f64) * (w4[i] as f64); q2 += (q4[i] as f64).powi(2); w2 += (w4[i] as f64).powi(2);
    }
    let cos = dot / (q2.sqrt() * w2.sqrt()).max(1e-30);
    let (mut sq, mut sw) = (0.0f64, 0.0f64);
    for i in 0..q4.len() { sq += ((q4[i] - mq) as f64).exp(); sw += ((w4[i] - mw) as f64).exp(); }
    let (lzq, lzw) = (sq.ln(), sw.ln());
    let mut kl = 0.0f64;
    for i in 0..q4.len() {
        let lq = (q4[i] - mq) as f64 - lzq; let lw = (w4[i] - mw) as f64 - lzw;
        kl += lq.exp() * (lq - lw);
    }
    (cos, kl, aq == aw, -((q4[next_tok] - mq) as f64 - lzq), -((w4[next_tok] - mw) as f64 - lzw))
}

fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(DIAG_CU, "diag.cu", &arch)?;
    let f_dq = eng.ctx.get_fn(m_mod, "dequant_q4k_fakeq")?;
    let f_fq_x = eng.ctx.get_fn(m_mod, "fakeq_x_e5m2_row")?;
    let f_geglu = eng.ctx.get_fn(m_mod, "geglu_exact_f32")?;
    let f_gemm = eng.ctx.get_fn(m_mod, "gemm_f32_nt")?;
    let f_norm = eng.ctx.get_fn(m_mod, "res_add_rmsnorm_f32")?;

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
    let d_w_tmp = eng.ctx.alloc(FFN * H * 4)?;
    let d_x_tmp = eng.ctx.alloc(m * H * 4)?;
    let d_xf_tmp = eng.ctx.alloc(m * FFN * 4)?;
    let d_all_xq8 = eng.ctx.alloc(m * (H / 32) * 40)?;
    let d_all_h = eng.ctx.alloc(m * H * 4)?;
    let d_logits = eng.ctx.alloc(m * VOCAB * 4)?;

    let (mut c_qkv, mut c_fg, mut c_fu, mut c_fd) = (0usize, 0usize, 0usize, 0usize);
    for lw in &eng.layers {
        if lw.attn_qkv.ggml_type == GgmlType::Q4K { c_qkv += 1; assert!(lw.attn_qkv.n_out * lw.attn_qkv.k_in <= FFN * H); }
        if lw.ffn_gate.ggml_type == GgmlType::Q4K { c_fg += 1; }
        if lw.ffn_up.ggml_type == GgmlType::Q4K { c_fu += 1; }
        if lw.ffn_down.ggml_type == GgmlType::Q4K { c_fd += 1; }
    }
    println!("Q4_K counts across {N_LAYERS} layers: qkv={c_qkv} ffn_gate={c_fg} ffn_up={c_fu} ffn_down={c_fd}");

    let run_mode = |w_mode: i32, x_e5m2: i32, skip_ends: bool, role_mask: u8| -> Result<Vec<f32>, String> {
        eng.clear_kv()?; eng.set_pos(0)?;
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        eng.ctx.htod_async(eng.d_p_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        eng.ctx.launch(eng.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&eng.token_embd as *const u64) as *mut c_void, (&eng.d_p_ids as *const u64) as *mut c_void,
            (&eng.d_p_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let mut prev_res: u64 = 0;
        for (li, lw) in eng.layers.iter().enumerate() {
            let eff_wm = if skip_ends && (li < 4 || li >= N_LAYERS - 4) { 0 } else { w_mode };
            let eff_xe = if skip_ends && (li < 4 || li >= N_LAYERS - 4) { 0 } else { x_e5m2 };
            let wm_qkv = if (role_mask & 1) != 0 { eff_wm } else { 0 };
            let xe_qkv = if (role_mask & 1) != 0 { eff_xe } else { 0 };
            let wm_fg  = if (role_mask & 2) != 0 { eff_wm } else { 0 };
            let wm_fu  = if (role_mask & 4) != 0 { eff_wm } else { 0 };
            let xe_ffn = if (role_mask & 6) != 0 { eff_xe } else { 0 };
            let wm_fd  = if (role_mask & 8) != 0 { eff_wm } else { 0 };
            let xe_fd  = if (role_mask & 8) != 0 { eff_xe } else { 0 };
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            // qkv (fake-quant if Q4K, else Q6K exact production)
            if lw.attn_qkv.ggml_type == GgmlType::Q4K {
                let mut src_x = eng.d_p_ao;
                if xe_qkv != 0 {
                    eng.ctx.launch(f_fq_x, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                        (&eng.d_p_ao as *const u64) as *mut c_void, (&d_x_tmp as *const u64) as *mut c_void,
                        (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                    ])?;
                    src_x = d_x_tmp;
                }
                let (mut ni, mut ki, mut md) = (lw.attn_qkv.n_out as i32, lw.attn_qkv.k_in as i32, wm_qkv);
                eng.ctx.launch(f_dq, (((lw.attn_qkv.n_out * (lw.attn_qkv.k_in / 32)) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                    (&lw.attn_qkv.ptr as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut md as *mut i32) as *mut c_void,
                ])?;
                eng.ctx.launch(f_gemm, ((lw.attn_qkv.n_out / 64) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
                    (&src_x as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                    (&eng.d_p_qkv as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                ])?;
            } else {
                let grid = ((m as u32).div_ceil(32), (lw.attn_qkv.n_out / 16) as u32, 1);
                let (mut ni, mut ki) = (lw.attn_qkv.n_out as i32, lw.attn_qkv.k_in as i32);
                eng.ctx.launch(eng.k.q6k_batch_mma, grid, (128, 1, 1), 0, &mut [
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
            {
                let grid = ((m as u32).div_ceil(32), (lw.attn_out.n_out / 16) as u32, 1);
                let (mut ni, mut ki) = (lw.attn_out.n_out as i32, lw.attn_out.k_in as i32);
                eng.ctx.launch(eng.k.q80_batch_mma, grid, (128, 1, 1), 0, &mut [
                    (&lw.attn_out.mma_qs as *const u64) as *mut c_void, (&lw.attn_out.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            // ffn_norm -> ffn_gate & ffn_up
            eng.ctx.launch(f_norm, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void, (&d_x_tmp as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            if xe_ffn != 0 {
                eng.ctx.launch(f_fq_x, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&d_x_tmp as *const u64) as *mut c_void, (&d_x_tmp as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            for (qt, dst, wm_r) in [(&lw.ffn_gate, eng.d_p_fg, wm_fg), (&lw.ffn_up, eng.d_p_fu, wm_fu)] {
                let (mut ni, mut ki, mut md) = (qt.n_out as i32, qt.k_in as i32, wm_r);
                eng.ctx.launch(f_dq, (((qt.n_out * (qt.k_in / 32)) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                    (&qt.ptr as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut md as *mut i32) as *mut c_void,
                ])?;
                eng.ctx.launch(f_gemm, ((qt.n_out / 64) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
                    (&d_x_tmp as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                    (&dst as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                ])?;
            }
            // geglu -> ffn_down
            if lw.ffn_down.ggml_type == GgmlType::Q4K {
                let mut xef = xe_fd;
                eng.ctx.launch(f_geglu, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&d_xf_tmp as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void, (&mut xef as *mut i32) as *mut c_void,
                ])?;
                let (mut ni, mut ki, mut md) = (lw.ffn_down.n_out as i32, lw.ffn_down.k_in as i32, wm_fd);
                eng.ctx.launch(f_dq, (((lw.ffn_down.n_out * (lw.ffn_down.k_in / 32)) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                    (&lw.ffn_down.ptr as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut md as *mut i32) as *mut c_void,
                ])?;
                eng.ctx.launch(f_gemm, ((lw.ffn_down.n_out / 64) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
                    (&d_xf_tmp as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                    (&eng.d_p_fd as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                ])?;
            } else {
                eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                    (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                let (mut ni, mut ki) = (lw.ffn_down.n_out as i32, lw.ffn_down.k_in as i32);
                eng.ctx.launch(eng.k.q6k_batch_mma, ((m as u32).div_ceil(32), (lw.ffn_down.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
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
            let y_sub = d_logits + (off * VOCAB * 4) as u64;
            let (mut ni, mut ki, mut si) = (VOCAB as i32, H as i32, sub as i32);
            eng.ctx.launch(eng.k.q80_m8, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&eng.output_weight.ptr as *const u64) as *mut c_void, (&x_sub as *const u64) as *mut c_void,
                (&y_sub as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void,
            ])?;
            off += sub;
        }
        eng.ctx.sync()?;
        read_f32(&eng.ctx, d_logits, m * VOCAB)
    };

    println!("Running PPL/KL Root-Cause Ablation (all Q4_K tensors incl qkv, 256 real tokens)...");
    let ref_logits = run_mode(0, 0, false, 15)?; // EXACT Q4_K x FP32!
    let n_pos = (m - 1) as f64;
    let ref_ppl = {
        let mut nll = 0.0f64;
        for p in 0..(m - 1) { let (_, _, _, nq, _) = stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &ref_logits[p*VOCAB..(p+1)*VOCAB], ids[p+1] as usize); nll += nq; }
        (nll / n_pos).exp()
    };
    println!("  [REF] Q4_K exact x FP32         : PPL={ref_ppl:.3} (baseline)");

    for (label, wm, xe, skip, mask) in [
        ("Q4_K exact x E5M2_row (act)",       0, 1, false, 15u8),
        ("E4M3_b32   x FP32   (W8)",          3, 0, false, 15u8),
        ("E4M3_b32   x E5M2_row (W8X8)",      3, 1, false, 15u8),
        ("INT4_sym32 x FP32   (W4u)",         4, 0, false, 15u8),
        ("NVFP4_b16  x FP32   (E4M3)",        2, 0, false, 15u8),
        ("NVFP4_b16  x E5M2_row",             2, 1, false, 15u8),
        ("MXFP4_b32  x FP32   (MSE)",         1, 0, false, 15u8),
        ("MXFP4_b32  x E5M2_row (MSE)",       1, 1, false, 15u8),
        ("MXFP4_b32  x E5M2 (skip 0-3,32-35)",1, 1, true,  15u8),
        ("MXFP4_b32  x FP32 (only qkv)",      1, 0, false, 1u8),
        ("MXFP4_b32  x FP32 (only ffn_gate)", 1, 0, false, 2u8),
        ("MXFP4_b32  x FP32 (only ffn_up)",   1, 0, false, 4u8),
        ("MXFP4_b32  x FP32 (only ffn_down)", 1, 0, false, 8u8),
    ] {
        let t0 = Instant::now();
        let got = run_mode(wm, xe, skip, mask)?;
        let (mut sc, mut sk, mut ok, mut nw) = (0.0f64, 0.0f64, 0usize, 0.0f64);
        for p in 0..(m - 1) {
            let (cos, kl, ag, _, n2) = stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &got[p*VOCAB..(p+1)*VOCAB], ids[p+1] as usize);
            sc += cos; sk += kl; if ag { ok += 1; } nw += n2;
        }
        println!("  {:34}: cos={:.5} KL={:.4} top1={:3}/255 ({:4.1}%) PPL={:6.3} ({:.1}s)",
                 label, sc / n_pos, sk / n_pos, ok, ok as f64 / n_pos * 100.0, (nw / n_pos).exp(), t0.elapsed().as_secs_f64());
    }

    eng.ctx.free(d_w_tmp); eng.ctx.free(d_x_tmp); eng.ctx.free(d_xf_tmp);
    eng.ctx.free(d_all_xq8); eng.ctx.free(d_all_h); eng.ctx.free(d_logits);
    Ok(())
}
