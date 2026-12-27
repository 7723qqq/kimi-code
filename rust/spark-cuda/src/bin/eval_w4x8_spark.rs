use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{
    EPS, FFN, H, N_HEADS, N_LAYERS, SLIDING_WINDOW, SparkTargetEngine, VOCAB,
};
use tokenizers::Tokenizer;

const W4X8_EVAL_CU: &str = r#"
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
__device__ __forceinline__ uint8_t f32_to_e5m2_rn(float x) {
    uint16_t pair;
    asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(pair) : "f"(0.0f), "f"(x));
    return (uint8_t)(pair & 0xFFu);
}
__device__ __forceinline__ uint32_t sign80_from_nib4(uint32_t nib) {
    uint32_t t0 = ((nib & 0x0088u) * 0x00000110u) & 0x00008080u;
    uint32_t t1 = ((nib & 0x8800u) * 0x00011000u) & 0x80800000u;
    return t0 | t1;
}
__device__ __forceinline__ void make_e5m2_luts(int de, uint32_t& lut_lo, uint32_t& lut_hi) {
    uint32_t s = (uint32_t)(de << 2);
    lut_lo = 0x3E3C3800u + s * 0x01010100u;
    lut_hi = 0x46444240u + s * 0x01010101u;
}
__device__ __forceinline__ uint32_t fp4x4_to_e5m2x4_scaled(uint32_t nib, uint32_t lut_lo, uint32_t lut_hi) {
    return __byte_perm(lut_lo, lut_hi, nib & 0x7777u) ^ sign80_from_nib4(nib);
}
__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
}
__device__ __forceinline__ void mma_k32_e5m2_f16_acc(
    uint32_t& d0, uint32_t& d1,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1,
    uint32_t c0, uint32_t c1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f16.e5m2.e5m2.f16 "
        "{%0, %1}, {%2, %3, %4, %5}, {%6, %7}, {%8, %9};\n"
        : "=r"(d0), "=r"(d1)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(c0), "r"(c1)
    );
}
__device__ __forceinline__ void ldmatrix_x4(uint32_t& r0, uint32_t& r1, uint32_t& r2, uint32_t& r3, const void* p) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(p);
    asm volatile("ldmatrix.sync.aligned.m8n8.x4.shared.b16 {%0,%1,%2,%3}, [%4];\n"
                 : "=r"(r0), "=r"(r1), "=r"(r2), "=r"(r3) : "r"(addr));
}
__device__ __forceinline__ void ldmatrix_x2(uint32_t& r0, uint32_t& r1, const void* p) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(p);
    asm volatile("ldmatrix.sync.aligned.m8n8.x2.shared.b16 {%0,%1}, [%2];\n"
                 : "=r"(r0), "=r"(r1) : "r"(addr));
}
__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// =========================================================================
// GPU Q4_K -> MXFP4 (E2M1 + UE8M0, block=32) exact converter
//   Matches Spark Q4_K dequantization identically!
//   use_mse=0: OCP ceil(log2(amax/6)) (zero clipping)
//   use_mse=1: choose best of {eb-1, eb, eb+1} minimizing L2 error per 32-blk!
// =========================================================================
__device__ __forceinline__ void get_scale_min_k4_dev(int j, const uint8_t* q, uint8_t& d, uint8_t& m) {
    if (j < 4) { d = q[j] & 63; m = q[j + 4] & 63; }
    else { d = (q[j + 4] & 0x0F) | ((q[j - 4] >> 6) << 4); m = (q[j + 4] >> 4) | ((q[j] >> 6) << 4); }
}

extern "C" __global__ void convert_q4k_to_mxfp4(
    const uint8_t* __restrict__ W_q4k,
    uint8_t* __restrict__ W_fp4,
    uint8_t* __restrict__ W_exp,
    int N, int K, int use_mse
) {
    // 1 thread per 32-element block
    const int nb = K >> 5;
    const int nsb = K >> 8;
    const size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    const size_t total = (size_t)N * nb;
    if (idx >= total) return;
    int r = (int)(idx / nb);
    int b = (int)(idx - (size_t)r * nb);
    int sb = b >> 3;
    int sub = b & 7;
    int g = sub >> 1;
    int is_hi = sub & 1;

    const uint8_t* bp = W_q4k + ((size_t)r * nsb + sb) * 144;
    uint16_t d_u16 = (uint16_t)bp[0] | ((uint16_t)bp[1] << 8);
    uint16_t dm_u16 = (uint16_t)bp[2] | ((uint16_t)bp[3] << 8);
    float d = fp16_to_f32(d_u16);
    float dmin = fp16_to_f32(dm_u16);
    uint8_t sc, mn;
    get_scale_min_k4_dev(sub, bp + 4, sc, mn);
    float d1 = d * (float)sc;
    float dm1 = dmin * (float)mn;
    const uint8_t* qs = bp + 16 + g * 32;

    float vals[32];
    float amax = 0.0f;
    #pragma unroll
    for (int l = 0; l < 32; ++l) {
        int q = is_hi ? (qs[l] >> 4) : (qs[l] & 0x0F);
        float v = d1 * (float)q - dm1;
        vals[l] = v;
        amax = fmaxf(amax, fabsf(v));
    }

    const float e2m1_pos[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
    int eb_base = 127;
    if (amax > 0.0f) {
        int e = (int)ceilf(log2f(amax / 6.0f)) + 127;
        if (e < 1) e = 1;
        if (e > 254) e = 254;
        eb_base = e;
    }

    int best_eb = eb_base;
    if (use_mse && amax > 0.0f) {
        float best_err = 1e38f;
        for (int delta = -2; delta <= 0; ++delta) {
            int cand = eb_base + delta;
            if (cand < 1 || cand > 254) continue;
            float sc_c = pow2_exp_f32(cand);
            float inv_s = pow2_exp_f32(254 - cand);
            float err = 0.0f;
            #pragma unroll
            for (int l = 0; l < 32; ++l) {
                float a = fabsf(vals[l]) * inv_s;
                float best_q = 0.0f, best_d = 1e38f;
                #pragma unroll
                for (int c = 0; c < 8; ++c) {
                    float dd = fabsf(a - e2m1_pos[c]);
                    if (dd < best_d) { best_d = dd; best_q = e2m1_pos[c]; }
                }
                float diff = fabsf(vals[l]) - best_q * sc_c;
                err += diff * diff;
            }
            if (err < best_err) { best_err = err; best_eb = cand; }
        }
    }

    float inv_s = pow2_exp_f32(254 - best_eb);
    W_exp[idx] = (uint8_t)best_eb;
    uint8_t* dst = W_fp4 + idx * 16;
    #pragma unroll
    for (int l = 0; l < 16; ++l) {
        float v0 = vals[l * 2], v1 = vals[l * 2 + 1];
        float a0 = fabsf(v0) * inv_s, a1 = fabsf(v1) * inv_s;
        int c0 = 0, c1 = 0;
        float bd0 = 1e38f, bd1 = 1e38f;
        #pragma unroll
        for (int c = 0; c < 8; ++c) {
            float d0 = fabsf(a0 - e2m1_pos[c]); if (d0 < bd0) { bd0 = d0; c0 = c; }
            float d1 = fabsf(a1 - e2m1_pos[c]); if (d1 < bd1) { bd1 = d1; c1 = c; }
        }
        if (v0 < 0.0f && c0 != 0) c0 |= 8;
        if (v1 < 0.0f && c1 != 0) c1 |= 8;
        dst[l] = (uint8_t)(c0 | (c1 << 4));
    }
}

// =========================================================================
// Fused ResAdd + RMSNorm + Overflow-Proof Per-Row Pow2 E5M2 Quantizer!
//   Guarantees |x_e5m2| <= 32.0 -> 128 * 32 * 6 = 24,576 < 65,504 FP16 max!
// =========================================================================
__device__ __forceinline__ float safe_row_pow2_scale(float amax) {
    if (amax <= 0.0f) return 1.0f;
    // Choose s = 2^(floor(log2(amax)) - 4) so amax / s in [16, 32).
    // If amax is small (< 16), we still scale UP so E5M2 normal range is fully utilized!
    int e = (int)floorf(log2f(amax)) - 4 + 127;
    if (e < 100) e = 100;
    if (e > 155) e = 155;
    return pow2_exp_f32(e);
}

extern "C" __global__ void res_add_rmsnorm_quant_e5m2(
    float* __restrict__ x,
    const float* __restrict__ res,
    const float* __restrict__ w,
    uint8_t* __restrict__ y_e5,
    float* __restrict__ y_scale,
    int K, int M, float eps
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * K;
    const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) {
        float v = xr[i] + (rr ? rr[i] : 0.0f);
        xr[i] = v;
        ss += v * v;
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
    float rstd = sm[0];
    float amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) {
        float y = xr[i] * rstd * w[i];
        amax = fmaxf(amax, fabsf(y));
    }
    amax = warp_max(amax);
    if (lane == 0) sm[wid] = amax;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float sc = safe_row_pow2_scale(v);
            sm[1] = sc;
            sm[2] = 1.0f / sc;
            y_scale[m] = sc;
        }
    }
    __syncthreads();
    float inv_s = sm[2];
    uint8_t* dst = y_e5 + (size_t)m * K;
    for (int i = tid * 2; i < K; i += blockDim.x * 2) {
        float y0 = xr[i] * rstd * w[i] * inv_s;
        float y1 = xr[i + 1] * rstd * w[i + 1] * inv_s;
        uint16_t p;
        asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(y1), "f"(y0));
        *(uint16_t*)(dst + i) = p;
    }
}

extern "C" __global__ void geglu_exact_quant_e5m2(
    const float* __restrict__ gate,
    const float* __restrict__ up,
    uint8_t* __restrict__ out_e5,
    float* __restrict__ out_scale,
    float* __restrict__ out_amax_dbg,
    int K, int M
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    const float* gr = gate + (size_t)m * K;
    const float* ur = up + (size_t)m * K;
    float amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) {
        float g = gr[i], u = ur[i];
        float v = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
        amax = fmaxf(amax, fabsf(v));
    }
    amax = warp_max(amax);
    __shared__ float sm[32];
    if (lane == 0) sm[wid] = amax;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float sc = safe_row_pow2_scale(v);
            sm[1] = sc;
            sm[2] = 1.0f / sc;
            out_scale[m] = sc;
            if (out_amax_dbg && m == 0) out_amax_dbg[0] = v;
        }
    }
    __syncthreads();
    float inv_s = sm[2];
    uint8_t* dst = out_e5 + (size_t)m * K;
    for (int i = tid * 2; i < K; i += blockDim.x * 2) {
        float g0 = gr[i], u0 = ur[i], g1 = gr[i + 1], u1 = ur[i + 1];
        float v0 = 0.5f * g0 * (1.0f + erff(g0 * 0.7071067811865476f)) * u0 * inv_s;
        float v1 = 0.5f * g1 * (1.0f + erff(g1 * 0.7071067811865476f)) * u1 * inv_s;
        uint16_t p;
        asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(v1), "f"(v0));
        *(uint16_t*)(dst + i) = p;
    }
}

extern "C" __global__ void quant_f32_to_e5m2_row(
    const float* __restrict__ x, uint8_t* __restrict__ y_e5, float* __restrict__ y_scale, int K, int M
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    const float* xr = x + (size_t)m * K;
    float amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) amax = fmaxf(amax, fabsf(xr[i]));
    amax = warp_max(amax);
    __shared__ float sm[32];
    if (lane == 0) sm[wid] = amax;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float sc = safe_row_pow2_scale(v);
            sm[1] = 1.0f / sc;
            y_scale[m] = sc;
        }
    }
    __syncthreads();
    float inv_s = sm[1];
    uint8_t* dst = y_e5 + (size_t)m * K;
    for (int i = tid * 2; i < K; i += blockDim.x * 2) {
        uint16_t p;
        asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(xr[i + 1] * inv_s), "f"(xr[i] * inv_s));
        *(uint16_t*)(dst + i) = p;
    }
}

// =========================================================================
// SAFE w4x8_128x64_pipe_d2 (overflow-proof + !fast fallback + row_scale!)
// =========================================================================
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_128x64_pipe_d2_safe(
    const uint4* __restrict__ A_e5m2,
    const float* __restrict__ A_scale,
    const uint4* __restrict__ B_fp4,
    const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int BM = 128, BN = 64, BK_BLKS = 4, ROW_U4 = 8;
    const int k_u4_b = K >> 5, k_u4_a = K >> 4, k_stages = k_u4_b / BK_BLKS;
    const int m0 = blockIdx.y * BM, n0 = blockIdx.x * BN;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid >> 1, wx = wid & 1, gid = lane >> 2, t = lane & 3;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smA = (uint4*)dyn;                         // [2][128][8] = 32 KiB
    uint4* smB_raw = smA + 2 * BM * ROW_U4;           // [2][64][4]  = 8 KiB
    uint4* smB_dec = smB_raw + 2 * BN * BK_BLKS;      // [1][64][8]  = 8 KiB
    uint8_t* smEB = (uint8_t*)(smB_dec + BN * ROW_U4);// [2][64]     = 128 B
    uint8_t* smSB = smEB + 2 * BN;                    // [2][64][4]  = 512 B

    auto a_ptr  = [&](int buf, int r, int c) -> uint4* { return &smA[(buf * BM + r) * ROW_U4 + (c ^ (r & 7))]; };
    auto br_ptr = [&](int buf, int r, int c) -> uint4* { return &smB_raw[(buf * BN + r) * BK_BLKS + c]; };
    auto bd_ptr = [&](int r, int c) -> uint4* { return &smB_dec[r * ROW_U4 + (c ^ (r & 7))]; };

    float acc[2][4][4] = {};

    auto issue_stage = [&](int st, int buf) {
        int kb0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += 256) {
            int r = idx / ROW_U4, c = idx % ROW_U4;
            cp_async_16b(a_ptr(buf, r, c), &A_e5m2[(size_t)(m0 + r) * k_u4_a + kb0 * 2 + c]);
        }
        int r = tid >> 2, c = tid & 3;
        cp_async_16b(br_ptr(buf, r, c), &B_fp4[(size_t)(n0 + r) * k_u4_b + kb0 + c]);
        cp_async_commit();
    };
    auto check_exp = [&](int st, int buf) -> int {
        int kb0 = st * BK_BLKS, bad = 0;
        if (tid < BN) {
            int emax = 0, emin = 255;
            #pragma unroll
            for (int b = 0; b < BK_BLKS; ++b) {
                int e = (int)__ldg(&B_exp[(size_t)(n0 + tid) * k_u4_b + kb0 + b]);
                smSB[(buf * BN + tid) * BK_BLKS + b] = (uint8_t)e;
                if (e > emax) emax = e;
                if (e < emin) emin = e;
            }
            smEB[buf * BN + tid] = (uint8_t)emax;
            if (emax - emin > 13) bad = 1;
        }
        return !__syncthreads_or(bad);
    };
    auto decode_b = [&](int buf, int fast) {
        int r = tid >> 2, c = tid & 3;
        uint32_t lo = 0x3E3C3800u, hi = 0x46444240u;
        if (fast) make_e5m2_luts((int)smSB[(buf * BN + r) * BK_BLKS + c] - (int)smEB[buf * BN + r], lo, hi);
        uint4 v = *br_ptr(buf, r, c);
        *bd_ptr(r, c * 2 + 0) = make_uint4(
            fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
            fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
        *bd_ptr(r, c * 2 + 1) = make_uint4(
            fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
            fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
    };

    issue_stage(0, 0);
    int fast_cur = check_exp(0, 0);
    cp_async_wait<0>();
    __syncthreads();
    decode_b(0, fast_cur);
    __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        int fast_nxt = 1;
        if (st + 1 < k_stages) issue_stage(st + 1, nxt);

        if (fast_cur) {
            uint32_t hacc[2][4][2] = {};
            #pragma unroll
            for (int kb = 0; kb < BK_BLKS; ++kb) {
                uint32_t af[2][4], bf[4][2];
                #pragma unroll
                for (int i = 0; i < 2; ++i)
                    ldmatrix_x4(af[i][0], af[i][1], af[i][2], af[i][3], a_ptr(cur, wy * 32 + i * 16 + (lane & 15), kb * 2 + (lane >> 4)));
                #pragma unroll
                for (int j = 0; j < 4; ++j)
                    ldmatrix_x2(bf[j][0], bf[j][1], bd_ptr(wx * 32 + j * 8 + (lane & 7), kb * 2 + ((lane >> 3) & 1)));
                #pragma unroll
                for (int i = 0; i < 2; ++i)
                    #pragma unroll
                    for (int j = 0; j < 4; ++j)
                        mma_k32_e5m2_f16_acc(hacc[i][j][0], hacc[i][j][1], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1], hacc[i][j][0], hacc[i][j][1]);
            }
            float sb[4][2];
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                int eb = (int)smEB[cur * BN + wx * 32 + j * 8 + gid];
                sb[j][0] = pow2_exp_f32(__shfl_sync(0xffffffffu, eb, (2 * t) * 4));
                sb[j][1] = pow2_exp_f32(__shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4));
            }
            #pragma unroll
            for (int i = 0; i < 2; ++i)
                #pragma unroll
                for (int j = 0; j < 4; ++j) {
                    acc[i][j][0] = fmaf(fp16_to_f32((uint16_t)hacc[i][j][0]), sb[j][0], acc[i][j][0]);
                    acc[i][j][1] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][0]>>16)), sb[j][1], acc[i][j][1]);
                    acc[i][j][2] = fmaf(fp16_to_f32((uint16_t)hacc[i][j][1]), sb[j][0], acc[i][j][2]);
                    acc[i][j][3] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][1]>>16)), sb[j][1], acc[i][j][3]);
                }
        } else {
            #pragma unroll
            for (int kb = 0; kb < BK_BLKS; ++kb) {
                uint32_t af[2][4], bf[4][2];
                #pragma unroll
                for (int i = 0; i < 2; ++i)
                    ldmatrix_x4(af[i][0], af[i][1], af[i][2], af[i][3], a_ptr(cur, wy * 32 + i * 16 + (lane & 15), kb * 2 + (lane >> 4)));
                #pragma unroll
                for (int j = 0; j < 4; ++j)
                    ldmatrix_x2(bf[j][0], bf[j][1], bd_ptr(wx * 32 + j * 8 + (lane & 7), kb * 2 + ((lane >> 3) & 1)));
                float sb[4][2];
                #pragma unroll
                for (int j = 0; j < 4; ++j) {
                    int eb = (int)smSB[(cur * BN + wx * 32 + j * 8 + gid) * BK_BLKS + kb];
                    sb[j][0] = pow2_exp_f32(__shfl_sync(0xffffffffu, eb, (2 * t) * 4));
                    sb[j][1] = pow2_exp_f32(__shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4));
                }
                #pragma unroll
                for (int i = 0; i < 2; ++i)
                    #pragma unroll
                    for (int j = 0; j < 4; ++j) {
                        uint32_t d0, d1;
                        mma_k32_e5m2_f16_acc(d0, d1, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1], 0u, 0u);
                        acc[i][j][0] = fmaf(fp16_to_f32((uint16_t)d0), sb[j][0], acc[i][j][0]);
                        acc[i][j][1] = fmaf(fp16_to_f32((uint16_t)(d0>>16)), sb[j][1], acc[i][j][1]);
                        acc[i][j][2] = fmaf(fp16_to_f32((uint16_t)d1), sb[j][0], acc[i][j][2]);
                        acc[i][j][3] = fmaf(fp16_to_f32((uint16_t)(d1>>16)), sb[j][1], acc[i][j][3]);
                    }
            }
        }

        if (st + 1 < k_stages) {
            fast_nxt = check_exp(st + 1, nxt);
            cp_async_wait<0>();
            __syncthreads();
            decode_b(nxt, fast_nxt);
            __syncthreads();
            fast_cur = fast_nxt;
        }
    }

    #pragma unroll
    for (int i = 0; i < 2; ++i) {
        int r0 = m0 + wy * 32 + i * 16 + gid, r1 = r0 + 8;
        float s0 = A_scale ? A_scale[r0] : 1.0f;
        float s1 = A_scale ? A_scale[r1] : 1.0f;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int c0 = n0 + wx * 32 + j * 8 + 2 * t;
            C[(size_t)r0*N+c0]   = acc[i][j][0] * s0;
            C[(size_t)r0*N+c0+1] = acc[i][j][1] * s0;
            C[(size_t)r1*N+c0]   = acc[i][j][2] * s1;
            C[(size_t)r1*N+c0+1] = acc[i][j][3] * s1;
        }
    }
}
"#;

struct MxWeight {
    fp4: u64,
    exp: u64,
    n: usize,
    k: usize,
}

fn log_softmax_and_stats(q4: &[f32], w4: &[f32], next_tok: usize) -> (f64, f64, f64, bool, f64, f64) {
    let mut max_q = f32::NEG_INFINITY; let mut max_w = f32::NEG_INFINITY;
    let mut arg_q = 0usize; let mut arg_w = 0usize;
    let (mut dot, mut q2, mut w2) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..q4.len() {
        let a = q4[i]; let b = w4[i];
        if a > max_q { max_q = a; arg_q = i; }
        if b > max_w { max_w = b; arg_w = i; }
        dot += (a as f64) * (b as f64); q2 += (a as f64) * (a as f64); w2 += (b as f64) * (b as f64);
    }
    let cos = dot / (q2.sqrt() * w2.sqrt()).max(1e-30);
    let mut sq = 0.0f64; let mut sw = 0.0f64;
    for i in 0..q4.len() {
        sq += ((q4[i] - max_q) as f64).exp();
        sw += ((w4[i] - max_w) as f64).exp();
    }
    let log_zq = sq.ln(); let log_zw = sw.ln();
    let mut kl = 0.0f64;
    for i in 0..q4.len() {
        let lq = (q4[i] - max_q) as f64 - log_zq;
        let lw = (w4[i] - max_w) as f64 - log_zw;
        let p = lq.exp();
        kl += p * (lq - lw);
    }
    let nll_q = -((q4[next_tok] - max_q) as f64 - log_zq);
    let nll_w = -((w4[next_tok] - max_w) as f64 - log_zw);
    (cos, kl, 0.0, arg_q == arg_w, nll_q, nll_w)
}

fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4];
    ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn main() -> Result<(), String> {
    let model_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf";
    let tok_path = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json";
    let t0 = Instant::now();
    let eng = SparkTargetEngine::load(model_path, 4096)?;
    let (free, total) = eng.ctx.mem_info()?;
    println!("Loaded Spark-X2.6-4B in {:.0} ms | VRAM free={:.0}/{:.0} MiB", t0.elapsed().as_secs_f64() * 1000.0, free as f64 / 1048576.0, total as f64 / 1048576.0);

    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(W4X8_EVAL_CU, "w4x8_eval.cu", &arch)?;
    let f_conv = eng.ctx.get_fn(m_mod, "convert_q4k_to_mxfp4")?;
    let f_norm_e5 = eng.ctx.get_fn(m_mod, "res_add_rmsnorm_quant_e5m2")?;
    let f_geglu_e5 = eng.ctx.get_fn(m_mod, "geglu_exact_quant_e5m2")?;
    let f_q_e5 = eng.ctx.get_fn(m_mod, "quant_f32_to_e5m2_row")?;
    let f_w4x8 = eng.ctx.get_fn(m_mod, "w4x8_128x64_pipe_d2_safe")?;
    let sm_w4x8 = 50_176u32;
    eng.ctx.set_max_dynamic_smem(f_w4x8, sm_w4x8 as i32)?;

    println!("Layer 0 types: qkv={:?} gate={:?} out={:?} ffn_gate={:?} ffn_up={:?} ffn_down={:?} lm_head={:?}",
             eng.layers[0].attn_qkv.ggml_type, eng.layers[0].attn_gate.ggml_type, eng.layers[0].attn_out.ggml_type,
             eng.layers[0].ffn_gate.ggml_type, eng.layers[0].ffn_up.ggml_type, eng.layers[0].ffn_down.ggml_type,
             eng.output_weight.ggml_type);

    // Build real 256-token prompt (mixed English, code, Chinese technical content)
    let tokenizer = Tokenizer::from_file(tok_path).map_err(|e| format!("tokenizer load: {e}"))?;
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
    let enc = tokenizer.encode(text, true).map_err(|e| format!("encode: {e}"))?;
    let mut ids: Vec<i32> = enc.get_ids().iter().map(|&x| x as i32).collect();
    while ids.len() < 256 { let extra = ids.clone(); ids.extend(extra); }
    ids.truncate(256);
    println!("Prompt ready: 256 real tokens (first 8 = {:?})", &ids[..8]);

    let m = 256usize;
    let d_e5_h = eng.ctx.alloc(m * H)?;
    let d_e5_f = eng.ctx.alloc(m * FFN)?;
    let d_sc_h = eng.ctx.alloc(m * 4)?;
    let d_sc_f = eng.ctx.alloc(m * 4)?;
    let d_amax_dbg = eng.ctx.alloc(16)?;
    let d_all_logits = eng.ctx.alloc(m * VOCAB * 4)?;
    let d_all_xq8 = eng.ctx.alloc(m * (H / 32) * 40)?;
    let d_all_h = eng.ctx.alloc(m * H * 4)?;

    // Helper: run full 36-layer prefill either in Q4_K or W4xX8 mode, then compute logits for ALL 256 positions
    let run_prefill = |use_w4x8: bool, mx_qkv: &[Option<MxWeight>], mx_fg: &[Option<MxWeight>], mx_fu: &[Option<MxWeight>], mx_fd: &[Option<MxWeight>], out_logits: u64, capture_last: bool| -> Result<(), String> {
        eng.clear_kv()?;
        eng.set_pos(0)?;
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        eng.ctx.htod_async(eng.d_p_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0;

        eng.ctx.launch(eng.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&eng.token_embd as *const u64) as *mut c_void, (&eng.d_p_ids as *const u64) as *mut c_void,
            (&eng.d_p_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;

        let launch_w4 = |w: &MxWeight, da: u64, dsc: u64, dc: u64| -> Result<(), String> {
            let (mut mi, mut ni, mut ki) = (m as i32, w.n as i32, w.k as i32);
            eng.ctx.launch(f_w4x8, ((w.n / 64) as u32, (m / 128) as u32, 1), (256, 1, 1), sm_w4x8, &mut [
                (&da as *const u64) as *mut c_void, (&dsc as *const u64) as *mut c_void,
                (&w.fp4 as *const u64) as *mut c_void, (&w.exp as *const u64) as *mut c_void,
                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])
        };

        let mut prev_res: u64 = 0;
        for (li, lw) in eng.layers.iter().enumerate() {
            if use_w4x8 && mx_qkv[li].is_some() {
                eng.ctx.launch(f_norm_e5, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void, (&d_e5_h as *const u64) as *mut c_void,
                    (&d_sc_h as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
                launch_w4(mx_qkv[li].as_ref().unwrap(), d_e5_h, d_sc_h, eng.d_p_qkv)?;
            } else {
                eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
                if use_w4x8 {
                    eng.ctx.launch(f_q_e5, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                        (&eng.d_p_ao as *const u64) as *mut c_void, (&d_e5_h as *const u64) as *mut c_void,
                        (&d_sc_h as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                    ])?;
                }
                let grid = ((m as u32).div_ceil(32), (lw.attn_qkv.n_out / 16) as u32, 1);
                let (mut ni, mut ki) = (lw.attn_qkv.n_out as i32, lw.attn_qkv.k_in as i32);
                let kf = if lw.attn_qkv.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, grid, (128, 1, 1), 0, &mut [
                    (&lw.attn_qkv.mma_qs as *const u64) as *mut c_void, (&lw.attn_qkv.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&eng.d_p_qkv as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            if lw.attn_gate.ggml_type == GgmlType::BF16 {
                // Need F32 ao for gate_proj_sigmoid_bf16 when attn_qkv used W4xX8: run quick norm_f32 into d_p_ao!
                if use_w4x8 && mx_qkv[li].is_some() {
                    let null_q: u64 = 0;
                    eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                        (&eng.d_p_x as *const u64) as *mut c_void, (&null_q as *const u64) as *mut c_void,
                        (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                        (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                        (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                    ])?;
                }
                eng.ctx.launch(eng.k.gate_proj_sigmoid_bf16, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.attn_gate.ptr as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&eng.d_p_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                    (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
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
            // attn_out (Q8_0) stays production
            {
                let grid = ((m as u32).div_ceil(32), (lw.attn_out.n_out / 16) as u32, 1);
                let (mut ni, mut ki) = (lw.attn_out.n_out as i32, lw.attn_out.k_in as i32);
                eng.ctx.launch(eng.k.q80_batch_mma, grid, (128, 1, 1), 0, &mut [
                    (&lw.attn_out.mma_qs as *const u64) as *mut c_void, (&lw.attn_out.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            if use_w4x8 && mx_fg[li].is_some() && mx_fu[li].is_some() {
                eng.ctx.launch(f_norm_e5, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void, (&d_e5_h as *const u64) as *mut c_void,
                    (&d_sc_h as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
                launch_w4(mx_fg[li].as_ref().unwrap(), d_e5_h, d_sc_h, eng.d_p_fg)?;
                launch_w4(mx_fu[li].as_ref().unwrap(), d_e5_h, d_sc_h, eng.d_p_fu)?;
            } else {
                eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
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
            if use_w4x8 && mx_fd[li].is_some() {
                eng.ctx.launch(f_geglu_e5, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&d_e5_f as *const u64) as *mut c_void, (&d_sc_f as *const u64) as *mut c_void,
                    (&d_amax_dbg as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                launch_w4(mx_fd[li].as_ref().unwrap(), d_e5_f, d_sc_f, eng.d_p_fd)?;
            } else {
                eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                    (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                let (mut ni, mut ki) = (lw.ffn_down.n_out as i32, lw.ffn_down.k_in as i32);
                let g2 = ((m as u32).div_ceil(32), (lw.ffn_down.n_out / 16) as u32, 1);
                let kf = if lw.ffn_down.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, g2, (128, 1, 1), 0, &mut [
                    (&lw.ffn_down.mma_qs as *const u64) as *mut c_void, (&lw.ffn_down.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void, (&eng.d_p_fd as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            prev_res = eng.d_p_fd;
        }
        if capture_last {
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&eng.output_norm as *const u64) as *mut c_void, (&d_all_h as *const u64) as *mut c_void,
                (&d_all_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            let mut off = 0usize;
            let k_blocks = H / 32;
            while off < m {
                let sub = (m - off).min(8);
                let x_sub = d_all_xq8 + (off * k_blocks * 40) as u64;
                let y_sub = out_logits + (off * VOCAB * 4) as u64;
                let (mut ni, mut ki, mut si) = (VOCAB as i32, H as i32, sub as i32);
                eng.ctx.launch(eng.k.q80_m8, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                    (&eng.output_weight.ptr as *const u64) as *mut c_void,
                    (&x_sub as *const u64) as *mut c_void,
                    (&y_sub as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void,
                ])?;
                off += sub;
            }
        }
        Ok(())
    };

    // First verify our standalone Q4_K loop matches SparkTargetEngine::forward_prefill_with_loras EXACTLY!
    let empty: Vec<Option<MxWeight>> = (0..N_LAYERS).map(|_| None).collect();
    eng.clear_kv()?;
    eng.ctx.sync().map_err(|e| format!("after clear_kv: {e}"))?;
    eng.forward_prefill_with_loras(&ids, 0, false, true, &[])?;
    eng.ctx.sync().map_err(|e| format!("after fwd_prefill: {e}"))?;
    let ref_last = read_f32(&eng.ctx, eng.d_logits, VOCAB)?;
    println!("Reference forward_prefill_with_loras OK!");

    run_prefill(false, &empty, &empty, &empty, &empty, d_all_logits, true)?;
    eng.ctx.sync().map_err(|e| format!("after custom run_prefill(false): {e}"))?;
    let q4_logits = read_f32(&eng.ctx, d_all_logits, m * VOCAB)?;
    let last_diff = (0..VOCAB).map(|i| (ref_last[i] - q4_logits[(m - 1) * VOCAB + i]).abs()).fold(0.0f32, f32::max);
    println!("Harness parity check (custom Q4_K loop vs SparkTargetEngine): last_logit_max_diff = {last_diff:.6e}");

    // Benchmark Q4_K baseline prefill (36 layers, NO lm_head!)
    let ev_s = eng.ctx.create_event()?; let ev_e = eng.ctx.create_event()?;
    for _ in 0..2 { run_prefill(false, &empty, &empty, &empty, &empty, d_all_logits, false)?; }
    eng.ctx.sync()?;
    eng.ctx.record_event(ev_s)?;
    for _ in 0..10 { run_prefill(false, &empty, &empty, &empty, &empty, d_all_logits, false)?; }
    eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
    let ms_q4 = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
    println!("\n[SPEED] Q4_K Baseline pp256 (36 layers, excl lm_head): {ms_q4:.2} ms | {:.1} t/s", 256.0 / (ms_q4 / 1000.0));

    // Evaluate BOTH OCP MXFP4 (use_mse=0) and MSE-optimal MXFP4 (use_mse=1)!
    for (mode_name, use_mse) in [("OCP MXFP4 (ceil, zero-clip)", 0i32), ("MSE-Optimal MXFP4 (best of eb-2..eb)", 1i32)] {
        let tc = Instant::now();
        let mut mx_qkv = Vec::with_capacity(N_LAYERS);
        let mut mx_fg  = Vec::with_capacity(N_LAYERS);
        let mut mx_fu  = Vec::with_capacity(N_LAYERS);
        let mut mx_fd  = Vec::with_capacity(N_LAYERS);
        let mut converted = 0usize;
        let conv_one = |qt: &spark_cuda::model::QuantTensor| -> Result<Option<MxWeight>, String> {
            if qt.ggml_type != GgmlType::Q4K { return Ok(None); }
            let n_blks = qt.n_out * (qt.k_in / 32);
            let fp4 = eng.ctx.alloc(n_blks * 16)?;
            let exp = eng.ctx.alloc(n_blks)?;
            let (mut ni, mut ki, mut um) = (qt.n_out as i32, qt.k_in as i32, use_mse);
            eng.ctx.launch(f_conv, ((n_blks as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&qt.ptr as *const u64) as *mut c_void, (&fp4 as *const u64) as *mut c_void,
                (&exp as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void, (&mut um as *mut i32) as *mut c_void,
            ])?;
            Ok(Some(MxWeight { fp4, exp, n: qt.n_out, k: qt.k_in }))
        };
        for lw in &eng.layers {
            let a = conv_one(&lw.attn_qkv)?; if a.is_some() { converted += 1; }
            let b = conv_one(&lw.ffn_gate)?; if b.is_some() { converted += 1; }
            let c = conv_one(&lw.ffn_up)?;   if c.is_some() { converted += 1; }
            let d = conv_one(&lw.ffn_down)?; if d.is_some() { converted += 1; }
            mx_qkv.push(a); mx_fg.push(b); mx_fu.push(c); mx_fd.push(d);
        }
        eng.ctx.sync()?;
        println!("\n=== {mode_name} (converted {converted} Q4_K tensors on GPU in {:.0} ms) ===", tc.elapsed().as_secs_f64() * 1000.0);

        // Speed test
        for _ in 0..2 { run_prefill(true, &mx_qkv, &mx_fg, &mx_fu, &mx_fd, d_all_logits, false)?; }
        eng.ctx.sync()?;
        eng.ctx.record_event(ev_s)?;
        for _ in 0..10 { run_prefill(true, &mx_qkv, &mx_fg, &mx_fu, &mx_fd, d_all_logits, false)?; }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms_w4 = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
        println!("  [SPEED] W4xX8 pp256 (36 layers, excl lm_head): {ms_w4:.2} ms | {:.1} t/s  (speedup vs Q4_K = {:.2}x!)",
                 256.0 / (ms_w4 / 1000.0), ms_q4 / ms_w4);

        // Accuracy test across all 255 next-token predictions
        let d_w4_logits = eng.ctx.alloc(m * VOCAB * 4)?;
        run_prefill(true, &mx_qkv, &mx_fg, &mx_fu, &mx_fd, d_w4_logits, true)?;
        eng.ctx.sync()?;
        let w4_logits = read_f32(&eng.ctx, d_w4_logits, m * VOCAB)?;
        let dbg_amax = read_f32(&eng.ctx, d_amax_dbg, 1)?[0];
        eng.ctx.free(d_w4_logits);

        let (mut sum_cos, mut min_cos, mut sum_kl, mut max_kl, mut agree, mut nll_q_s, mut nll_w_s) = (0.0f64, 1.0f64, 0.0f64, 0.0f64, 0usize, 0.0f64, 0.0f64);
        for p in 0..(m - 1) {
            let (cos, kl, _, ok, nq, nw) = log_softmax_and_stats(&q4_logits[p*VOCAB..(p+1)*VOCAB], &w4_logits[p*VOCAB..(p+1)*VOCAB], ids[p + 1] as usize);
            sum_cos += cos; if cos < min_cos { min_cos = cos; }
            sum_kl += kl; if kl > max_kl { max_kl = kl; }
            if ok { agree += 1; }
            nll_q_s += nq; nll_w_s += nw;
        }
        let n_pos = (m - 1) as f64;
        println!("  [ACC]   Last-layer GeGLU row0 amax={dbg_amax:.3}");
        println!("  [ACC]   Logit cosine: mean={:.5} min={:.5} | KL(Q4K||W4xX8): mean={:.4} max={:.4}", sum_cos / n_pos, min_cos, sum_kl / n_pos, max_kl);
        println!("  [ACC]   Top-1 agree: {agree}/{} ({:.1}%) | PPL: Q4_K={:.3} vs W4xX8={:.3}", m - 1, agree as f64 / n_pos * 100.0, (nll_q_s / n_pos).exp(), (nll_w_s / n_pos).exp());

        for vec_w in [mx_qkv, mx_fg, mx_fu, mx_fd] {
            for opt in vec_w { if let Some(w) = opt { eng.ctx.free(w.fp4); eng.ctx.free(w.exp); } }
        }
    }

    eng.ctx.free(d_e5_h); eng.ctx.free(d_e5_f); eng.ctx.free(d_sc_h); eng.ctx.free(d_sc_f);
    eng.ctx.free(d_amax_dbg); eng.ctx.free(d_all_logits); eng.ctx.free(d_all_xq8); eng.ctx.free(d_all_h);
    eng.ctx.destroy_event(ev_s); eng.ctx.destroy_event(ev_e);
    Ok(())
}
