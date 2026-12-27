use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::{GgmlType, GgufFile};
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, Q_DIM, SLIDING_WINDOW, VOCAB,
};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const NVFP4_DIAG_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef unsigned int uint32_t;
typedef int int32_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ float bf16_to_f32(uint16_t b) {
    return __uint_as_float(((uint32_t)b) << 16);
}
__device__ __forceinline__ float e4m3_to_f32(uint8_t e) {
    uint32_t h2; asm("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"((uint16_t)e));
    return fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
}
__device__ __forceinline__ uint8_t f32_to_e4m3(float x) {
    uint16_t p; asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x));
    return (uint8_t)(p & 0xFFu);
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

// Exact NVIDIA NVFP4: E2M1 + per-16 E4M3FN scale + global FP32 scale s_g = amax / (6 * 448).
__device__ __forceinline__ void quant_dequant_nvfp4_16(float v[16], float g_scale, int use_mse) {
    const float e2m1_pos[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
    float am = 0.0f;
    #pragma unroll
    for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    if (am <= 0.0f || g_scale <= 0.0f) return;
    float raw_s = (am / 6.0f) / g_scale;
    float best_s = e4m3_to_f32(f32_to_e4m3(raw_s));
    if (best_s <= 0.0f) best_s = 0.0f;
    if (use_mse) {
        float best_err = 1e38f;
        float base = best_s;
        for (int m = 0; m < 7; ++m) {
            const float mults[7] = {1.0f, 0.92f, 0.84f, 0.76f, 0.68f, 0.60f, 0.52f};
            float cand_e = e4m3_to_f32(f32_to_e4m3(raw_s * mults[m]));
            float sc = cand_e * g_scale;
            float err = 0.0f;
            if (sc <= 0.0f) {
                #pragma unroll
                for (int l = 0; l < 16; ++l) err += v[l] * v[l];
            } else {
                float inv_s = 1.0f / sc;
                #pragma unroll
                for (int l = 0; l < 16; ++l) {
                    float a = fabsf(v[l]) * inv_s, bq = 0.0f, bd = 1e38f;
                    #pragma unroll
                    for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
                    float d = fabsf(v[l]) - bq * sc;
                    err += d * d;
                }
            }
            if (err < best_err) { best_err = err; base = cand_e; }
        }
        best_s = base;
    }
    float sc = best_s * g_scale;
    if (sc <= 0.0f) {
        #pragma unroll
        for (int l = 0; l < 16; ++l) v[l] = 0.0f;
        return;
    }
    float inv_s = 1.0f / sc;
    #pragma unroll
    for (int l = 0; l < 16; ++l) {
        float a = fabsf(v[l]) * inv_s, bq = 0.0f, bd = 1e38f;
        #pragma unroll
        for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
        v[l] = (v[l] < 0.0f ? -bq : bq) * sc;
    }
}

// Fast 16-point normalized Walsh-Hadamard Transform (self-inverse orthogonal: H_16^T H_16 = I).
__device__ __forceinline__ void wht16(float v[16]) {
    #pragma unroll
    for (int len = 1; len < 16; len <<= 1) {
        #pragma unroll
        for (int i = 0; i < 16; i += len * 2) {
            #pragma unroll
            for (int j = 0; j < len; ++j) {
                float a = v[i + j], b = v[i + j + len];
                v[i + j] = a + b;
                v[i + j + len] = a - b;
            }
        }
    }
    #pragma unroll
    for (int i = 0; i < 16; ++i) v[i] *= 0.25f;
}

extern "C" __global__ void embd_lookup_q80(
    const uint8_t* __restrict__ table, const int* __restrict__ ids, float* __restrict__ out, int H, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int nb32 = H >> 5;
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (tid >= nb32 * 32) return;
    int b = tid >> 5, l = tid & 31;
    int tok = ids[m];
    const uint8_t* bp = table + ((size_t)tok * nb32 + b) * 34;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    out[(size_t)m * H + tid] = (float)((const int8_t*)(bp + 2))[l] * d;
}

extern "C" __global__ void embd_lookup_bf16_diag(
    const uint16_t* __restrict__ table, const int* __restrict__ ids, float* __restrict__ out, int H, int M
) {
    int m = blockIdx.y;
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (m >= M || tid >= H) return;
    out[(size_t)m * H + tid] = bf16_to_f32(table[(size_t)ids[m] * H + tid]);
}

extern "C" __global__ void gate_proj_sigmoid_q80(
    const uint8_t* __restrict__ W_q80, const float* __restrict__ x, float* __restrict__ out, int H, int NH, int M
) {
    int m = blockIdx.y;
    int h = blockIdx.x * 4 + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    if (m >= M || h >= NH) return;
    int nb32 = H >> 5;
    float sum = 0.0f;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)h * nb32 + b) * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2);
        const float* xr = x + (size_t)m * H + b * 32;
        float bs = 0.0f;
        #pragma unroll
        for (int l = 0; l < 32; ++l) bs += (float)qs[l] * xr[l];
        sum += bs * d;
    }
    sum = warp_sum(sum);
    if (lane == 0) out[(size_t)m * NH + h] = 1.0f / (1.0f + expf(-sum));
}

extern "C" __global__ void gate_proj_sigmoid_bf16_diag(
    const uint16_t* __restrict__ W_bf16, const float* __restrict__ x, float* __restrict__ out, int H, int NH, int M
) {
    int m = blockIdx.y;
    int h = blockIdx.x * 4 + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    if (m >= M || h >= NH) return;
    float sum = 0.0f;
    for (int i = lane; i < H; i += 32) sum += bf16_to_f32(W_bf16[(size_t)h * H + i]) * x[(size_t)m * H + i];
    sum = warp_sum(sum);
    if (lane == 0) out[(size_t)m * NH + h] = 1.0f / (1.0f + expf(-sum));
}

extern "C" __global__ void dequant_q81_to_f32(
    const BlockQ8_1* __restrict__ src, float* __restrict__ dst, int K, int M
) {
    int nb = K >> 5;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= M * nb) return;
    const BlockQ8_1* b = &src[idx];
    float d = b->d;
    const int8_t* q = (const int8_t*)b->qs;
    float* out = dst + (size_t)idx * 32;
    #pragma unroll
    for (int l = 0; l < 32; ++l) out[l] = (float)q[l] * d;
}

extern "C" __global__ void amax_q80(const uint8_t* __restrict__ W_q80, float* __restrict__ out, int N, int K, int use_wht) {
    int nb32 = K >> 5, nb16 = K >> 4;
    size_t total = (size_t)N * nb16;
    size_t tid = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    float am = 0.0f;
    for (size_t idx = tid; idx < total; idx += (size_t)gridDim.x * blockDim.x) {
        int r = (int)(idx / nb16), b16 = (int)(idx - (size_t)r * nb16);
        const uint8_t* bp = W_q80 + ((size_t)r * nb32 + (b16 >> 1)) * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2 + (b16 & 1) * 16);
        float v[16];
        #pragma unroll
        for (int l = 0; l < 16; ++l) v[l] = (float)qs[l] * d;
        if (use_wht) wht16(v);
        #pragma unroll
        for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    }
    am = warp_max(am);
    __shared__ float sm[8];
    int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) atomicMax((int*)out, __float_as_int(v));
    }
}

// mode: 0=exact Q8_0, 1=NVFP4 (rn), 2=NVFP4 (MSE), 3=NVFP4 (WHT16 + MSE), 4=NVFP4 (WHT16 + rn), 5=NVFP4 (rn, E4M3 ceil/no-clip)
extern "C" __global__ void dequant_q80_nvfp4(
    const uint8_t* __restrict__ W_q80, float* __restrict__ W_out,
    int N, int K, int mode, float g_scale
) {
    int nb32 = K >> 5, nb16 = K >> 4;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)N * nb16) return;
    int r = (int)(idx / nb16), b16 = (int)(idx - (size_t)r * nb16);
    const uint8_t* bp = W_q80 + ((size_t)r * nb32 + (b16 >> 1)) * 34;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    const int8_t* qs = (const int8_t*)(bp + 2 + (b16 & 1) * 16);
    float v[16];
    #pragma unroll
    for (int l = 0; l < 16; ++l) v[l] = (float)qs[l] * d;
    if (mode == 3 || mode == 4) wht16(v);
    if (mode == 1 || mode == 4) quant_dequant_nvfp4_16(v, g_scale, 0);
    else if (mode == 2 || mode == 3) quant_dequant_nvfp4_16(v, g_scale, 1);
    else if (mode == 5) {
        const float e2m1_pos[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
        float am = 0.0f;
        #pragma unroll
        for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
        if (am > 0.0f && g_scale > 0.0f) {
            float raw_s = (am / 6.0f) / g_scale;
            uint8_t e = f32_to_e4m3(raw_s);
            float sc = e4m3_to_f32(e) * g_scale;
            if (sc < am / 6.0f && e < 0x7Eu) sc = e4m3_to_f32((uint8_t)(e + 1)) * g_scale;
            float inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
            #pragma unroll
            for (int l = 0; l < 16; ++l) {
                float a = fabsf(v[l]) * inv_s, bq = 0.0f, bd = 1e38f;
                #pragma unroll
                for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
                v[l] = (v[l] < 0.0f ? -bq : bq) * sc;
            }
        }
    }
    if (mode == 3 || mode == 4) wht16(v);
    float* dst = W_out + idx * 16;
    #pragma unroll
    for (int l = 0; l < 16; ++l) dst[l] = v[l];
}

// Compute exact per-row activation global scale: 1 CTA per row, 256 threads.
// x_mode: 0=FP32, 1=NVFP4(rn), 2=NVFP4(MSE), 3=NVFP4(WHT16+MSE), 4=INT8(b16), 5=E4M3(row), 6=Q8_1(b32), 7=NVFP4(WHT16+rn)
extern "C" __global__ void fakeq_x(
    const float* __restrict__ x, float* __restrict__ y, int K, int M, int x_mode
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    const float* xr = x + (size_t)m * K;
    float* yr = y + (size_t)m * K;
    if (x_mode == 0) {
        for (int i = tid; i < K; i += blockDim.x) yr[i] = xr[i];
        return;
    }
    if (x_mode == 5) {
        float am = 0.0f;
        for (int i = tid; i < K; i += blockDim.x) am = fmaxf(am, fabsf(xr[i]));
        am = warp_max(am);
        __shared__ float sm[8]; if (lane == 0) sm[wid] = am; __syncthreads();
        if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { sm[0] = v / 448.0f; sm[1] = (v > 0.0f) ? (448.0f / v) : 0.0f; } }
        __syncthreads();
        float sc = sm[0], inv = sm[1];
        for (int i = tid; i < K; i += blockDim.x) yr[i] = e4m3_to_f32(f32_to_e4m3(xr[i] * inv)) * sc;
        return;
    }
    if (x_mode == 6) {
        // INT8 per-32 (matches Q8_1 block size)
        int nb32 = K >> 5;
        for (int b = tid; b < nb32; b += blockDim.x) {
            float am = 0.0f;
            const float* xp = xr + b * 32; float* yp = yr + b * 32;
            #pragma unroll
            for (int l = 0; l < 32; ++l) am = fmaxf(am, fabsf(xp[l]));
            float sc = am / 127.0f, inv = (am > 0.0f) ? (127.0f / am) : 0.0f;
            #pragma unroll
            for (int l = 0; l < 32; ++l) {
                float q = rintf(xp[l] * inv); if (q > 127.0f) q = 127.0f; if (q < -127.0f) q = -127.0f;
                yp[l] = q * sc;
            }
        }
        return;
    }
    if (x_mode == 4) {
        // INT8 per-16
        int nb16 = K >> 4;
        for (int b = tid; b < nb16; b += blockDim.x) {
            float am = 0.0f;
            const float* xp = xr + b * 16; float* yp = yr + b * 16;
            #pragma unroll
            for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(xp[l]));
            float sc = am / 127.0f, inv = (am > 0.0f) ? (127.0f / am) : 0.0f;
            #pragma unroll
            for (int l = 0; l < 16; ++l) {
                float q = rintf(xp[l] * inv); if (q > 127.0f) q = 127.0f; if (q < -127.0f) q = -127.0f;
                yp[l] = q * sc;
            }
        }
        return;
    }
    // True NVFP4 activation: compute true per-row global scale amax_row / (6 * 448) in target domain!
    int nb16 = K >> 4;
    float am_row = 0.0f;
    for (int b = tid; b < nb16; b += blockDim.x) {
        float v[16];
        #pragma unroll
        for (int l = 0; l < 16; ++l) v[l] = xr[b * 16 + l];
        if (x_mode == 3 || x_mode == 7) wht16(v);
        #pragma unroll
        for (int l = 0; l < 16; ++l) am_row = fmaxf(am_row, fabsf(v[l]));
    }
    am_row = warp_max(am_row);
    __shared__ float sm[8];
    if (lane == 0) sm[wid] = am_row;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) sm[0] = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f;
    }
    __syncthreads();
    float g_s = sm[0];
    int use_mse = (x_mode == 2 || x_mode == 3) ? 1 : 0;
    for (int b = tid; b < nb16; b += blockDim.x) {
        float v[16];
        #pragma unroll
        for (int l = 0; l < 16; ++l) v[l] = xr[b * 16 + l];
        if (x_mode == 3 || x_mode == 7) wht16(v);
        quant_dequant_nvfp4_16(v, g_s, use_mse);
        if (x_mode == 3 || x_mode == 7) wht16(v);
        #pragma unroll
        for (int l = 0; l < 16; ++l) yr[b * 16 + l] = v[l];
    }
}

extern "C" __global__ void res_add_rmsnorm_f32(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y, int K, int M, float eps
) {
    int m = blockIdx.x, tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss); __shared__ float sm[8]; if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps); }
    __syncthreads();
    float rs = sm[0];
    for (int i = tid; i < K; i += blockDim.x) y[(size_t)m * K + i] = xr[i] * rs * w[i];
}

extern "C" __global__ void geglu_f32(const float* __restrict__ g, const float* __restrict__ u, float* __restrict__ y, int K, int M) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= M * K) return;
    float gv = g[i]; y[i] = 0.5f * gv * (1.0f + erff(gv * 0.7071067811865476f)) * u[i];
}

extern "C" __global__ __launch_bounds__(256) void gemm_f32_nt(
    const float* __restrict__ A, const float* __restrict__ B, float* __restrict__ C, int M, int N, int K
) {
    constexpr int BM = 64, BN = 64, BK = 16;
    __shared__ float sA[BK][BM + 1]; __shared__ float sB[BK][BN + 1];
    int tx = threadIdx.x & 15, ty = threadIdx.x >> 4;
    int m0 = blockIdx.y * BM, n0 = blockIdx.x * BN;
    float acc[4][4] = {};
    for (int k0 = 0; k0 < K; k0 += BK) {
        #pragma unroll
        for (int i = threadIdx.x; i < BM * BK; i += 256) { int r = i / BK, c = i % BK; sA[c][r] = __ldg(&A[(size_t)(m0 + r) * K + k0 + c]); }
        #pragma unroll
        for (int i = threadIdx.x; i < BN * BK; i += 256) { int r = i / BK, c = i % BK; sB[c][r] = __ldg(&B[(size_t)(n0 + r) * K + k0 + c]); }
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
        for (int j = 0; j < 4; ++j) C[(size_t)(m0 + ty * 4 + i) * N + n0 + tx * 4 + j] = acc[i][j];
}
"#;

struct RawTensor {
    ptr: u64,
    ggml_type: GgmlType,
    n_out: usize,
    k_in: usize,
}

struct RawLayer {
    attn_norm: u64,
    attn_qkv: RawTensor,
    attn_gate: RawTensor,
    attn_out: RawTensor,
    ffn_norm: u64,
    ffn_gate: RawTensor,
    ffn_up: RawTensor,
    ffn_down: RawTensor,
    is_sliding: bool,
    rope_dim: i32,
    rope_theta: f32,
    k_cache: u64,
    v_cache: u64,
    cache_cap: usize,
}

fn stats(q4: &[f32], w4: &[f32], next_tok: usize) -> (f64, f64, bool, f64, f64) {
    let (mut mq, mut mw, mut aq, mut aw) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0usize, 0usize);
    let (mut dot, mut q2, mut w2) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..q4.len() {
        if q4[i] > mq { mq = q4[i]; aq = i; } if w4[i] > mw { mw = w4[i]; aw = i; }
        dot += (q4[i] as f64) * (w4[i] as f64); q2 += (q4[i] as f64).powi(2); w2 += (w4[i] as f64).powi(2);
    }
    let cos = dot / (q2.sqrt() * w2.sqrt()).max(1e-30);
    let (mut sq, mut sw) = (0.0f64, 0.0f64);
    for i in 0..q4.len() { sq += ((q4[i] - mq) as f64).exp(); sw += ((w4[i] - mw) as f64).exp(); }
    let (lzq, lzw) = (sq.ln(), sw.ln());
    let mut kl = 0.0f64;
    for i in 0..q4.len() { let lq = (q4[i] - mq) as f64 - lzq; let lw = (w4[i] - mw) as f64 - lzw; kl += lq.exp() * (lq - lw); }
    (cos, kl, aq == aw, -((q4[next_tok] - mq) as f64 - lzq), -((w4[next_tok] - mw) as f64 - lzw))
}
fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "diag-nvfp4-real")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_rope_kv = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_attn = ctx.get_fn(m_base, "attn_gqa_warp_gated_q8_1")?;
    let f_res_q81 = ctx.get_fn(m_base, "res_add_rmsnorm_quant_q8_1")?;
    let f_q80_m8 = ctx.get_fn(m_base, "gemm_q8_0_m8_2t")?;

    let m_mod = ctx.compile_module(NVFP4_DIAG_CU, "nvfp4_diag.cu", &arch)?;
    let f_embd_q80 = ctx.get_fn(m_mod, "embd_lookup_q80")?;
    let f_embd_bf16 = ctx.get_fn(m_mod, "embd_lookup_bf16_diag")?;
    let f_gate_q80 = ctx.get_fn(m_mod, "gate_proj_sigmoid_q80")?;
    let f_gate_bf16 = ctx.get_fn(m_mod, "gate_proj_sigmoid_bf16_diag")?;
    let f_dq_q81 = ctx.get_fn(m_mod, "dequant_q81_to_f32")?;
    let f_dq = ctx.get_fn(m_mod, "dequant_q80_nvfp4")?;
    let f_amax = ctx.get_fn(m_mod, "amax_q80")?;
    let f_fq_x = ctx.get_fn(m_mod, "fakeq_x")?;
    let f_norm = ctx.get_fn(m_mod, "res_add_rmsnorm_f32")?;
    let f_geglu = ctx.get_fn(m_mod, "geglu_f32")?;
    let f_gemm = ctx.get_fn(m_mod, "gemm_f32_nt")?;

    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let has_output_weight = gguf.tensors.contains_key("output.weight");
    let mut upload = |name: &str| -> Result<RawTensor, String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?;
        ctx.htod_async(ptr, &bytes)?;
        ctx.sync()?;
        let k_in = info.dims[0];
        let n_out = if info.dims.len() >= 2 { info.dims[1] } else { 1 };
        Ok(RawTensor { ptr, ggml_type: info.ggml_type, n_out, k_in })
    };

    let token_embd = upload("token_embd.weight")?;
    let output_norm = upload("output_norm.weight")?;
    let output_weight = if has_output_weight {
        upload("output.weight")?
    } else {
        println!("  (tied output.weight -> token_embd.weight)");
        RawTensor { ptr: token_embd.ptr, ggml_type: token_embd.ggml_type, n_out: token_embd.n_out, k_in: token_embd.k_in }
    };
    let mut layers = Vec::with_capacity(N_LAYERS);
    let max_ctx = 512usize;
    let mut dtype_counts: HashMap<(String, String), usize> = HashMap::new();
    for l in 0..N_LAYERS {
        let attn_norm = upload(&format!("blk.{l}.attn_norm.weight"))?.ptr;
        let attn_qkv = upload(&format!("blk.{l}.attn_qkv.weight"))?;
        let attn_gate = upload(&format!("blk.{l}.attn_gate.weight"))?;
        let attn_out = upload(&format!("blk.{l}.attn_output.weight"))?;
        let ffn_norm = upload(&format!("blk.{l}.ffn_norm.weight"))?.ptr;
        let ffn_gate = upload(&format!("blk.{l}.ffn_gate.weight"))?;
        let ffn_up = upload(&format!("blk.{l}.ffn_up.weight"))?;
        let ffn_down = upload(&format!("blk.{l}.ffn_down.weight"))?;
        *dtype_counts.entry(("qkv".into(), format!("{:?}", attn_qkv.ggml_type))).or_insert(0) += 1;
        *dtype_counts.entry(("gate".into(), format!("{:?}", attn_gate.ggml_type))).or_insert(0) += 1;
        *dtype_counts.entry(("out".into(), format!("{:?}", attn_out.ggml_type))).or_insert(0) += 1;
        *dtype_counts.entry(("fg".into(), format!("{:?}", ffn_gate.ggml_type))).or_insert(0) += 1;
        *dtype_counts.entry(("fu".into(), format!("{:?}", ffn_up.ggml_type))).or_insert(0) += 1;
        *dtype_counts.entry(("fd".into(), format!("{:?}", ffn_down.ggml_type))).or_insert(0) += 1;
        let is_sliding = (l % 4) != 3;
        let cache_cap = if is_sliding { 1024 } else { max_ctx };
        let kv_bytes = cache_cap * KV_DIM * 2;
        let k_cache = ctx.alloc(kv_bytes)?;
        let v_cache = ctx.alloc(kv_bytes)?;
        ctx.zero_async(k_cache, kv_bytes)?;
        ctx.zero_async(v_cache, kv_bytes)?;
        layers.push(RawLayer {
            attn_norm, attn_qkv, attn_gate, attn_out, ffn_norm, ffn_gate, ffn_up, ffn_down,
            is_sliding, rope_dim: if is_sliding { 256 } else { 64 },
            rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
            k_cache, v_cache, cache_cap,
        });
    }
    println!("Loaded Spark-X2.6-4B-Q8_0.gguf (raw, zero repack)!");
    println!("  embd={:?} norm={:?} lm={:?}", token_embd.ggml_type, output_norm.ggml_type, output_weight.ggml_type);
    let mut keys: Vec<_> = dtype_counts.into_iter().collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    for ((r, t), c) in keys { println!("  {:4}: {} x {}", r, t, c); }

    let d_am = ctx.alloc(4)?;
    let mut gs = vec![[1.0f32; 5]; N_LAYERS];
    let mut gs_wht = vec![[1.0f32; 5]; N_LAYERS];
    for (li, lw) in layers.iter().enumerate() {
        for (ri, qt) in [&lw.attn_qkv, &lw.attn_out, &lw.ffn_gate, &lw.ffn_up, &lw.ffn_down].into_iter().enumerate() {
            if qt.ggml_type != GgmlType::Q8_0 { continue; }
            for wht_flag in [0i32, 1i32] {
                ctx.zero_async(d_am, 4)?;
                let (mut ni, mut ki, mut wf) = (qt.n_out as i32, qt.k_in as i32, wht_flag);
                ctx.launch(f_amax, (256, 1, 1), (256, 1, 1), 0, &mut [
                    (&qt.ptr as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                    (&mut wf as *mut i32) as *mut c_void,
                ])?;
                let am = read_f32(&ctx, d_am, 1)?[0];
                let s = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
                if wht_flag == 0 { gs[li][ri] = s; } else { gs_wht[li][ri] = s; }
            }
        }
    }
    ctx.free(d_am);
    println!("Global NVFP4 scales L0 fg: orig g_s={:.3e} (amax={:.3}), wht16 g_s={:.3e} (amax={:.3})",
             gs[0][2], gs[0][2] * 6.0 * 448.0, gs_wht[0][2], gs_wht[0][2] * 6.0 * 448.0);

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
    let d_ids = ctx.alloc(m * 4)?;
    let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(m * H * 4)?;
    let d_norm = ctx.alloc(m * H * 4)?;
    let d_qkv = ctx.alloc(m * QKV_DIM * 4)?;
    let d_gate = ctx.alloc(m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(m * (Q_DIM / 32) * 40)?;
    let d_ao_f32 = ctx.alloc(m * Q_DIM * 4)?;
    let d_ao = ctx.alloc(m * H * 4)?;
    let d_fg = ctx.alloc(m * FFN * 4)?;
    let d_fu = ctx.alloc(m * FFN * 4)?;
    let d_fd = ctx.alloc(m * H * 4)?;
    let d_w_tmp = ctx.alloc(FFN * H * 4)?;
    let d_x_tmp = ctx.alloc(m * FFN * 4)?;
    let d_xq_tmp = ctx.alloc(m * FFN * 4)?;
    let d_all_h = ctx.alloc(m * H * 4)?;
    let d_all_xq8 = ctx.alloc(m * (H / 32) * 40)?;
    let d_logits = ctx.alloc(m * VOCAB * 4)?;

    let run_mode = |w_mode: i32, x_mode: i32, skip_n: usize, role_mask: u8| -> Result<Vec<f32>, String> {
        for lw in &layers {
            ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?;
            ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?;
        }
        ctx.zero_async(d_pos, 4)?;
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        ctx.htod_async(d_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) =
            (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let f_embd = if token_embd.ggml_type == GgmlType::Q8_0 { f_embd_q80 } else { f_embd_bf16 };
        ctx.launch(f_embd, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&token_embd.ptr as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void,
            (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let run_lin = |qt: &RawTensor, dx: u64, dy: u64, wm: i32, xm: i32, g_s: f32| -> Result<(), String> {
            let (mut ni, mut ki, mut mi, mut wmi, mut xmi, mut gsi) = (qt.n_out as i32, qt.k_in as i32, m as i32, wm, xm, g_s);
            ctx.launch(f_fq_x, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&dx as *const u64) as *mut c_void, (&d_xq_tmp as *const u64) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut xmi as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_dq, (((qt.n_out * (qt.k_in / 16)) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&qt.ptr as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                (&mut wmi as *mut i32) as *mut c_void, (&mut gsi as *mut f32) as *mut c_void,
            ])?;
            ctx.launch(f_gemm, ((qt.n_out / 64) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_xq_tmp as *const u64) as *mut c_void, (&d_w_tmp as *const u64) as *mut c_void,
                (&dy as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])
        };
        let mut prev_res: u64 = 0;
        for (li, lw) in layers.iter().enumerate() {
            let eff_w = if skip_n > 0 && (li < skip_n || li >= N_LAYERS - skip_n) { 0 } else { w_mode };
            let eff_x = if skip_n > 0 && (li < skip_n || li >= N_LAYERS - skip_n) { 0 } else { x_mode };
            let wm = |bit: u8| if (role_mask & bit) != 0 { eff_w } else { 0 };
            let xm = |bit: u8| if (role_mask & bit) != 0 { eff_x } else { 0 };
            let gsel = |ri: usize, wm_val: i32| if wm_val == 3 || wm_val == 4 { gs_wht[li][ri] } else { gs[li][ri] };

            ctx.launch(f_norm, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            let w0 = wm(1);
            run_lin(&lw.attn_qkv, d_norm, d_qkv, w0, xm(1), gsel(0, w0))?;
            let f_gate = if lw.attn_gate.ggml_type == GgmlType::Q8_0 { f_gate_q80 } else { f_gate_bf16 };
            ctx.launch(f_gate, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_gate.ptr as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) =
                (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            ctx.launch(f_rope_kv, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void,
            ])?;
            ctx.launch(f_attn, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void,
                (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
            ])?;
            let mut qdim_i = Q_DIM as i32;
            ctx.launch(f_dq_q81, (((m * (Q_DIM / 32)) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&d_ao_q8 as *const u64) as *mut c_void, (&d_ao_f32 as *const u64) as *mut c_void,
                (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let w1 = wm(2);
            run_lin(&lw.attn_out, d_ao_f32, d_ao, w1, xm(2), gsel(1, w1))?;
            ctx.launch(f_norm, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void, (&d_x_tmp as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            let (w2, w3, w4) = (wm(4), wm(8), wm(16));
            run_lin(&lw.ffn_gate, d_x_tmp, d_fg, w2, xm(4), gsel(2, w2))?;
            run_lin(&lw.ffn_up,   d_x_tmp, d_fu, w3, xm(8), gsel(3, w3))?;
            let n_el = (m * FFN) as u32;
            ctx.launch(f_geglu, (n_el.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void,
                (&d_x_tmp as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            run_lin(&lw.ffn_down, d_x_tmp, d_fd, w4, xm(16), gsel(4, w4))?;
            prev_res = d_fd;
        }
        ctx.launch(f_res_q81, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
            (&output_norm.ptr as *const u64) as *mut c_void, (&d_all_h as *const u64) as *mut c_void,
            (&d_all_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
            (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
        ])?;
        let mut off = 0usize;
        while off < m {
            let sub = (m - off).min(8);
            let x_sub = d_all_xq8 + (off * (H / 32) * 40) as u64;
            let y_sub = d_logits + (off * VOCAB * 4) as u64;
            let (mut ni, mut ki, mut si) = (VOCAB as i32, H as i32, sub as i32);
            ctx.launch(f_q80_m8, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&output_weight.ptr as *const u64) as *mut c_void, (&x_sub as *const u64) as *mut c_void,
                (&y_sub as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void,
            ])?;
            off += sub;
        }
        ctx.sync()?;
        read_f32(&ctx, d_logits, m * VOCAB)
    };

    println!("\n=== TRUE NVFP4 Ablation directly from Spark-X2.6-4B-Q8_0.gguf (NO Q4_K double-quant!) ===");
    println!("  Spec: E2M1 + per-16 E4M3FN scale + true global FP32 scale s_g = amax / (6*448)");
    let ref_logits = run_mode(0, 0, 0, 31)?;
    let n_pos = (m - 1) as f64;
    let ref_ppl = (0..(m - 1)).map(|p| stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &ref_logits[p*VOCAB..(p+1)*VOCAB], ids[p+1] as usize).3).sum::<f64>() / n_pos;
    println!("  [REF] Q8_0 exact x FP32 (all 180)    : PPL={:.3}", ref_ppl.exp());

    for (label, wm, xm, skip_n, mask) in [
        ("NVFP4(rn) x FP32 (all 180)",           1, 0, 0usize, 31u8),
        ("NVFP4(ceil) x FP32 (all 180)",         5, 0, 0,      31u8),
        ("NVFP4(WHT16+rn) x FP32 (all 180)",     4, 0, 0,      31u8),
        ("NVFP4(rn) x X_Q8_1(b32) (all 180)",    1, 6, 0,      31u8),
        ("NVFP4(rn) x X_Q8_1 skip 1+1",          1, 6, 1,      31u8),
        ("NVFP4(rn) x X_Q8_1 skip 2+2",          1, 6, 2,      31u8),
        ("NVFP4(rn) x X_Q8_1 skip 4+4",          1, 6, 4,      31u8),
        ("NVFP4(ceil) x X_Q8_1 (all 180)",       5, 6, 0,      31u8),
        ("NVFP4(ceil) x X_Q8_1 skip 2+2",        5, 6, 2,      31u8),
        ("NVFP4(WHT16+rn) x X_Q8_1 (all 180)",   4, 6, 0,      31u8),
        ("NVFP4(WHT16+rn) x X_Q8_1 skip 2+2",    4, 6, 2,      31u8),
        ("NVFP4(WHT16+rn) x X_Q8_1 skip 4+4",    4, 6, 4,      31u8),
        ("NVFP4(rn) x X_NVFP4(rn) skip 2+2",     1, 1, 2,      31u8),
        ("NVFP4(rn) x X_NVFP4(rn) skip 4+4",     1, 1, 4,      31u8),
        ("NVFP4(WHT16+rn) x WHT16+rn (all)",     4, 7, 0,      31u8),
        ("NVFP4(WHT16+rn) x WHT16+rn skip 2+2",  4, 7, 2,      31u8),
        ("NVFP4(WHT16+rn) x WHT16+rn skip 4+4",  4, 7, 4,      31u8),
        ("NVFP4(rn) x X_Q8_1 skip ffn_up",       1, 6, 0,      23u8),
        ("NVFP4(WHT16+rn) x X_Q8_1 skip fu",     4, 6, 0,      23u8),
    ] {
        let t0 = Instant::now();
        let got = run_mode(wm, xm, skip_n, mask)?;
        let (mut sc, mut sk, mut ok, mut nw) = (0.0f64, 0.0f64, 0usize, 0.0f64);
        for p in 0..(m - 1) {
            let (cos, kl, ag, _, n2) = stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &got[p*VOCAB..(p+1)*VOCAB], ids[p+1] as usize);
            sc += cos; sk += kl; if ag { ok += 1; } nw += n2;
        }
        println!("  {:36}: cos={:.5} KL={:.4} top1={:3}/255 ({:4.1}%) PPL={:6.3} ({:.1}s)",
                 label, sc / n_pos, sk / n_pos, ok, ok as f64 / n_pos * 100.0, (nw / n_pos).exp(), t0.elapsed().as_secs_f64());
    }
    Ok(())
}
