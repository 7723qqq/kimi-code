use std::ffi::c_void;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{EPS, FFN, H, N_HEADS, N_LAYERS, SLIDING_WINDOW, SparkTargetEngine, VOCAB};
use tokenizers::Tokenizer;

const GAP_CU: &str = r#"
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
__device__ __forceinline__ float e5m2_to_f32(uint8_t e) {
    uint32_t h2; asm volatile("cvt.rn.f16x2.e5m2x2 %0, %1;" : "=r"(h2) : "h"((uint16_t)e));
    return fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
}
__device__ __forceinline__ uint8_t f32_to_e5m2(float x) {
    uint16_t p; asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x));
    return (uint8_t)(p & 0xFFu);
}
__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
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
__device__ __forceinline__ void mma_k32_e5m2_f16_acc(
    uint32_t& d0, uint32_t& d1,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1, uint32_t c0, uint32_t c1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f16.e5m2.e5m2.f16 "
        "{%0, %1}, {%2, %3, %4, %5}, {%6, %7}, {%8, %9};\n"
        : "=r"(d0), "=r"(d1) : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1), "r"(c0), "r"(c1)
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
__device__ __forceinline__ void get_scale_min_k4_dev(int j, const uint8_t* q, uint8_t& d, uint8_t& m) {
    if (j < 4) { d = q[j] & 63; m = q[j + 4] & 63; }
    else { d = (q[j + 4] & 0x0F) | ((q[j - 4] >> 6) << 4); m = (q[j + 4] >> 4) | ((q[j] >> 6) << 4); }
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

extern "C" __global__ void convert_q4k_to_mxfp4_and_f32(
    const uint8_t* __restrict__ W_q4k, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_exp,
    float* __restrict__ W_f32, int N, int K
) {
    const int nb = K >> 5, nsb = K >> 8;
    const size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)N * nb) return;
    int r = (int)(idx / nb), b = (int)(idx - (size_t)r * nb);
    int sb = b >> 3, sub = b & 7, g = sub >> 1, is_hi = sub & 1;
    const uint8_t* bp = W_q4k + ((size_t)r * nsb + sb) * 144;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    float dmin = fp16_to_f32((uint16_t)bp[2] | ((uint16_t)bp[3] << 8));
    uint8_t sc, mn; get_scale_min_k4_dev(sub, bp + 4, sc, mn);
    float d1 = d * (float)sc, dm1 = dmin * (float)mn;
    const uint8_t* qs = bp + 16 + g * 32;
    float vals[32], amax = 0.0f;
    #pragma unroll
    for (int l = 0; l < 32; ++l) {
        vals[l] = d1 * (float)(is_hi ? (qs[l] >> 4) : (qs[l] & 0x0F)) - dm1;
        amax = fmaxf(amax, fabsf(vals[l]));
    }
    const float e2m1_pos[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
    int eb0 = 127;
    if (amax > 0.0f) {
        eb0 = (int)ceilf(log2f(amax / 6.0f)) + 127;
        if (eb0 < 1) eb0 = 1;
        if (eb0 > 254) eb0 = 254;
    }
    int best_eb = eb0;
    if (amax > 0.0f) {
        float best_err = 1e38f;
        for (int delta = -2; delta <= 0; ++delta) {
            int cand = eb0 + delta; if (cand < 1 || cand > 254) continue;
            float sc_c = pow2_exp_f32(cand), inv_s = pow2_exp_f32(254 - cand), err = 0.0f;
            #pragma unroll
            for (int l = 0; l < 32; ++l) {
                float a = fabsf(vals[l]) * inv_s, bq = 0.0f, bd = 1e38f;
                #pragma unroll
                for (int c = 0; c < 8; ++c) { float dd = fabsf(a - e2m1_pos[c]); if (dd < bd) { bd = dd; bq = e2m1_pos[c]; } }
                float diff = fabsf(vals[l]) - bq * sc_c; err += diff * diff;
            }
            if (err < best_err) { best_err = err; best_eb = cand; }
        }
    }
    float sc_c = pow2_exp_f32(best_eb), inv_s = pow2_exp_f32(254 - best_eb);
    W_exp[idx] = (uint8_t)best_eb;
    uint8_t* dst = W_fp4 + idx * 16;
    float* df = W_f32 + idx * 32;
    #pragma unroll
    for (int l = 0; l < 16; ++l) {
        float v0 = vals[l * 2], v1 = vals[l * 2 + 1];
        float a0 = fabsf(v0) * inv_s, a1 = fabsf(v1) * inv_s;
        int c0 = 0, c1 = 0; float bd0 = 1e38f, bd1 = 1e38f;
        #pragma unroll
        for (int c = 0; c < 8; ++c) {
            float d0 = fabsf(a0 - e2m1_pos[c]); if (d0 < bd0) { bd0 = d0; c0 = c; }
            float d1 = fabsf(a1 - e2m1_pos[c]); if (d1 < bd1) { bd1 = d1; c1 = c; }
        }
        float q0 = e2m1_pos[c0], q1 = e2m1_pos[c1];
        if (v0 < 0.0f && c0 != 0) { c0 |= 8; q0 = -q0; }
        if (v1 < 0.0f && c1 != 0) { c1 |= 8; q1 = -q1; }
        dst[l] = (uint8_t)(c0 | (c1 << 4));
        df[l * 2] = q0 * sc_c; df[l * 2 + 1] = q1 * sc_c;
    }
}

extern "C" __global__ void quant_x_pair(const float* __restrict__ x, uint8_t* __restrict__ y_e5, float* __restrict__ y_sc, float* __restrict__ y_f32, int K, int M) {
    int m = blockIdx.x; if (m >= M) return;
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
        if (lane == 0) { float sc = safe_row_pow2_scale(v); sm[1] = sc; sm[2] = 1.0f / sc; y_sc[m] = sc; }
    }
    __syncthreads();
    float sc = sm[1], inv_s = sm[2];
    uint8_t* dst = y_e5 + (size_t)m * K;
    for (int i = tid * 2; i < K; i += blockDim.x * 2) {
        uint16_t p;
        asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(xr[i + 1] * inv_s), "f"(xr[i] * inv_s));
        *(uint16_t*)(dst + i) = p;
        y_f32[(size_t)m * K + i] = e5m2_to_f32((uint8_t)(p & 0xFFu)) * sc;
        y_f32[(size_t)m * K + i + 1] = e5m2_to_f32((uint8_t)(p >> 8)) * sc;
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void w4x8_128x64_pipe_d2_safe(
    const uint4* __restrict__ A_e5m2, const float* __restrict__ A_scale,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int BM = 128, BN = 64, BK_BLKS = 4, ROW_U4 = 8;
    const int k_u4_b = K >> 5, k_u4_a = K >> 4, k_stages = k_u4_b / BK_BLKS;
    const int m0 = blockIdx.y * BM, n0 = blockIdx.x * BN;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid >> 1, wx = wid & 1, gid = lane >> 2, t = lane & 3;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smA = (uint4*)dyn;
    uint4* smB_raw = smA + 2 * BM * ROW_U4;
    uint4* smB_dec = smB_raw + 2 * BN * BK_BLKS;
    uint8_t* smEB = (uint8_t*)(smB_dec + BN * ROW_U4);
    uint8_t* smSB = smEB + 2 * BN;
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
                if (e > emax) emax = e; if (e < emin) emin = e;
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
    cp_async_wait<0>(); __syncthreads();
    decode_b(0, fast_cur); __syncthreads();
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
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
        }
        if (st + 1 < k_stages) {
            int fast_nxt = check_exp(st + 1, nxt);
            cp_async_wait<0>(); __syncthreads();
            decode_b(nxt, fast_nxt); __syncthreads();
            fast_cur = fast_nxt;
        }
    }
    #pragma unroll
    for (int i = 0; i < 2; ++i) {
        int r0 = m0 + wy * 32 + i * 16 + gid, r1 = r0 + 8;
        float s0 = A_scale[r0], s1 = A_scale[r1];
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

extern "C" __global__ void res_add_rmsnorm_e5_f32(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    uint8_t* __restrict__ y_e5, float* __restrict__ y_sc, float* __restrict__ y_f32,
    int K, int M, float eps
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    for (int off = 16; off > 0; off >>= 1) ss += __shfl_down_sync(0xffffffffu, ss, off);
    __shared__ float sm[32];
    if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f;
        for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
        if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps);
    }
    __syncthreads();
    float rs = sm[0], amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) amax = fmaxf(amax, fabsf(xr[i] * rs * w[i]));
    amax = warp_max(amax); if (lane == 0) sm[wid] = amax; __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f; v = warp_max(v);
        if (lane == 0) { float sc = safe_row_pow2_scale(v); sm[1] = sc; sm[2] = 1.0f / sc; y_sc[m] = sc; }
    }
    __syncthreads();
    float sc = sm[1], inv_s = sm[2]; uint8_t* dst = y_e5 + (size_t)m * K;
    for (int i = tid * 2; i < K; i += blockDim.x * 2) {
        float y0 = xr[i] * rs * w[i] * inv_s, y1 = xr[i + 1] * rs * w[i + 1] * inv_s;
        uint16_t p; asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(y1), "f"(y0));
        *(uint16_t*)(dst + i) = p;
        y_f32[(size_t)m * K + i] = e5m2_to_f32((uint8_t)(p & 0xFFu)) * sc;
        y_f32[(size_t)m * K + i + 1] = e5m2_to_f32((uint8_t)(p >> 8)) * sc;
    }
}

extern "C" __global__ void geglu_e5_f32(
    const float* __restrict__ gate, const float* __restrict__ up,
    uint8_t* __restrict__ out_e5, float* __restrict__ out_sc, float* __restrict__ out_f32, int K, int M
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    const float* gr = gate + (size_t)m * K; const float* ur = up + (size_t)m * K;
    float amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) {
        float g = gr[i], u = ur[i];
        amax = fmaxf(amax, fabsf(0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u));
    }
    amax = warp_max(amax); __shared__ float sm[32];
    if (lane == 0) sm[wid] = amax; __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? sm[lane] : 0.0f; v = warp_max(v);
        if (lane == 0) { float sc = safe_row_pow2_scale(v); sm[1] = sc; sm[2] = 1.0f / sc; out_sc[m] = sc; }
    }
    __syncthreads();
    float sc = sm[1], inv_s = sm[2]; uint8_t* dst = out_e5 + (size_t)m * K;
    for (int i = tid * 2; i < K; i += blockDim.x * 2) {
        float g0 = gr[i], u0 = ur[i], g1 = gr[i + 1], u1 = ur[i + 1];
        float v0 = 0.5f * g0 * (1.0f + erff(g0 * 0.7071067811865476f)) * u0 * inv_s;
        float v1 = 0.5f * g1 * (1.0f + erff(g1 * 0.7071067811865476f)) * u1 * inv_s;
        uint16_t p; asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(v1), "f"(v0));
        *(uint16_t*)(dst + i) = p;
        out_f32[(size_t)m * K + i] = e5m2_to_f32((uint8_t)(p & 0xFFu)) * sc;
        out_f32[(size_t)m * K + i + 1] = e5m2_to_f32((uint8_t)(p >> 8)) * sc;
    }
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

fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn cmp(a: &[f32], b: &[f32]) -> (f64, f64, f32, f64) {
    let (mut dot, mut a2, mut b2, mut d2, mut ma, mut sum_d) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f32, 0.0f64);
    for (&x, &y) in a.iter().zip(b.iter()) {
        dot += (x as f64) * (y as f64); a2 += (x as f64).powi(2); b2 += (y as f64).powi(2);
        let diff = (y - x) as f64; sum_d += diff;
        let d = (x - y).abs(); d2 += (d as f64).powi(2); if d > ma { ma = d; }
    }
    (dot / (a2.sqrt() * b2.sqrt()).max(1e-30), d2.sqrt() / a2.sqrt().max(1e-30), ma, sum_d / a.len() as f64)
}

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(GAP_CU, "gap.cu", &arch)?;
    let f_conv = eng.ctx.get_fn(m_mod, "convert_q4k_to_mxfp4_and_f32")?;
    let f_qx = eng.ctx.get_fn(m_mod, "quant_x_pair")?;
    let f_w4 = eng.ctx.get_fn(m_mod, "w4x8_128x64_pipe_d2_safe")?;
    let f_fg = eng.ctx.get_fn(m_mod, "gemm_f32_nt")?;
    eng.ctx.set_max_dynamic_smem(f_w4, 50_176)?;

    let m = 256usize;
    let d_fp4 = eng.ctx.alloc(FFN * H / 2)?;
    let d_exp = eng.ctx.alloc(FFN * H / 32)?;
    let d_wf = eng.ctx.alloc(FFN * H * 4)?;
    let d_x_raw = eng.ctx.alloc(m * FFN * 4)?;
    let d_xe5 = eng.ctx.alloc(m * FFN)?;
    let d_xsc = eng.ctx.alloc(m * 4)?;
    let d_xf = eng.ctx.alloc(m * FFN * 4)?;
    let d_c1 = eng.ctx.alloc(m * FFN * 4)?;
    let d_c2 = eng.ctx.alloc(m * FFN * 4)?;

    // Test deterministic synthetic gaussian-ish input (with realistic outliers x8!)
    let mut x_host = vec![0f32; m * FFN];
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    for i in 0..x_host.len() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let u = ((seed >> 33) as f32) / (u32::MAX as f32 / 2.0) - 1.0;
        let spike = if i % 257 == 0 { 8.0 } else { 1.0 };
        x_host[i] = u * spike;
    }
    let xb: Vec<u8> = x_host.iter().flat_map(|v| v.to_le_bytes()).collect();
    eng.ctx.htod_async(d_x_raw, &xb)?;

    // Test 1st Q4_K qkv, blk.0.ffn_up, blk.17.ffn_up, 1st Q4_K ffn_down
    let qkv_idx = (0..N_LAYERS).find(|&i| eng.layers[i].attn_qkv.ggml_type == GgmlType::Q4K).unwrap();
    let fd_idx = (0..N_LAYERS).find(|&i| eng.layers[i].ffn_down.ggml_type == GgmlType::Q4K).unwrap();
    for (name, qt) in [
        (format!("blk.{qkv_idx}.attn_qkv"), &eng.layers[qkv_idx].attn_qkv),
        ("blk.0.ffn_up".to_string(), &eng.layers[0].ffn_up),
        ("blk.17.ffn_up".to_string(), &eng.layers[17].ffn_up),
        (format!("blk.{fd_idx}.ffn_down"), &eng.layers[fd_idx].ffn_down),
    ] {
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let n_blks = qt.n_out * (qt.k_in / 32);
        eng.ctx.launch(f_conv, ((n_blks as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&qt.ptr as *const u64) as *mut c_void, (&d_fp4 as *const u64) as *mut c_void,
            (&d_exp as *const u64) as *mut c_void, (&d_wf as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.launch(f_qx, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_x_raw as *const u64) as *mut c_void, (&d_xe5 as *const u64) as *mut c_void,
            (&d_xsc as *const u64) as *mut c_void, (&d_xf as *const u64) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.launch(f_w4, ((qt.n_out / 64) as u32, (m / 128) as u32, 1), (256, 1, 1), 50_176, &mut [
            (&d_xe5 as *const u64) as *mut c_void, (&d_xsc as *const u64) as *mut c_void,
            (&d_fp4 as *const u64) as *mut c_void, (&d_exp as *const u64) as *mut c_void,
            (&d_c1 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.launch(f_fg, ((qt.n_out / 64) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
            (&d_xf as *const u64) as *mut c_void, (&d_wf as *const u64) as *mut c_void,
            (&d_c2 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.sync()?;
        let c1 = read_f32(&eng.ctx, d_c1, m * qt.n_out)?;
        let c2 = read_f32(&eng.ctx, d_c2, m * qt.n_out)?;
        let (cos, rl2, ma, bias) = cmp(&c2, &c1);
        println!("  {name:20} [N={:5} K={:5}]: cos={cos:.8} rel_l2={rl2:.4e} max_abs={ma:.4e} mean_bias={bias:+.4e}", qt.n_out, qt.k_in);
    }

    // Now trace real 256-token prompt layer-by-layer: W4xX8 kernel vs exact F32 GEMM on the EXACT SAME E5M2/MXFP4 tensors!
    let f_ne5 = eng.ctx.get_fn(m_mod, "res_add_rmsnorm_e5_f32")?;
    let f_ge5 = eng.ctx.get_fn(m_mod, "geglu_e5_f32")?;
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

    eng.clear_kv()?; eng.set_pos(0)?;
    let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
    eng.ctx.htod_async(eng.d_p_ids, &id_bytes)?;
    let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
    eng.ctx.launch(eng.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
        (&eng.token_embd as *const u64) as *mut c_void, (&eng.d_p_ids as *const u64) as *mut c_void,
        (&eng.d_p_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
    ])?;
    let mut prev_res: u64 = 0;
    let check_pair = |tag: &str, qt: &spark_cuda::model::QuantTensor, de5: u64, dsc: u64, dxf: u64| -> Result<(), String> {
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let n_blks = qt.n_out * (qt.k_in / 32);
        eng.ctx.launch(f_conv, ((n_blks as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&qt.ptr as *const u64) as *mut c_void, (&d_fp4 as *const u64) as *mut c_void,
            (&d_exp as *const u64) as *mut c_void, (&d_wf as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.launch(f_w4, ((qt.n_out / 64) as u32, (m / 128) as u32, 1), (256, 1, 1), 50_176, &mut [
            (&de5 as *const u64) as *mut c_void, (&dsc as *const u64) as *mut c_void,
            (&d_fp4 as *const u64) as *mut c_void, (&d_exp as *const u64) as *mut c_void,
            (&d_c1 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.launch(f_fg, ((qt.n_out / 64) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
            (&dxf as *const u64) as *mut c_void, (&d_wf as *const u64) as *mut c_void,
            (&d_c2 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.sync()?;
        let c1 = read_f32(&eng.ctx, d_c1, m * qt.n_out)?;
        let c2 = read_f32(&eng.ctx, d_c2, m * qt.n_out)?;
        let (cos, rl2, ma, bias) = cmp(&c2, &c1);
        if rl2 > 1e-3 || cos < 0.99999 || bias.abs() > 1e-4 {
            println!("  [DIFF!] {tag:22}: cos={cos:.6} rel_l2={rl2:.4e} max_abs={ma:.4e} bias={bias:+.4e}");
        }
        Ok(())
    };
    println!("\nTracing REAL activations across all 36 layers (printing rl2 > 1e-3)...");
    for (li, lw) in eng.layers.iter().enumerate() {
        let null_q: u64 = 0;
        if lw.attn_qkv.ggml_type == GgmlType::Q4K {
            eng.ctx.launch(f_ne5, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&d_xe5 as *const u64) as *mut c_void,
                (&d_xsc as *const u64) as *mut c_void, (&d_xf as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            check_pair(&format!("L{li}.qkv"), &lw.attn_qkv, d_xe5, d_xsc, d_xf)?;
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&null_q as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            eng.ctx.launch(f_fg, ((lw.attn_qkv.n_out / 64) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_xf as *const u64) as *mut c_void, (&d_wf as *const u64) as *mut c_void,
                (&eng.d_p_qkv as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                (&mut (lw.attn_qkv.n_out as i32) as *mut i32) as *mut c_void, (&mut (lw.attn_qkv.k_in as i32) as *mut i32) as *mut c_void,
            ])?;
        } else {
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            let (mut ni, mut ki) = (lw.attn_qkv.n_out as i32, lw.attn_qkv.k_in as i32);
            eng.ctx.launch(eng.k.q6k_batch_mma, ((m as u32).div_ceil(32), (lw.attn_qkv.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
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
            let (mut ni, mut ki) = (lw.attn_out.n_out as i32, lw.attn_out.k_in as i32);
            eng.ctx.launch(eng.k.q80_batch_mma, ((m as u32).div_ceil(32), (lw.attn_out.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.attn_out.mma_qs as *const u64) as *mut c_void, (&lw.attn_out.mma_hdr as *const u64) as *mut c_void,
                (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.launch(f_ne5, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
            (&lw.ffn_norm as *const u64) as *mut c_void, (&d_xe5 as *const u64) as *mut c_void,
            (&d_xsc as *const u64) as *mut c_void, (&d_xf as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
        ])?;
        check_pair(&format!("L{li}.ffn_gate"), &lw.ffn_gate, d_xe5, d_xsc, d_xf)?;
        eng.ctx.dtod_async(eng.d_p_fg, d_c2, m * FFN * 4)?;
        check_pair(&format!("L{li}.ffn_up"), &lw.ffn_up, d_xe5, d_xsc, d_xf)?;
        eng.ctx.dtod_async(eng.d_p_fu, d_c2, m * FFN * 4)?;
        if lw.ffn_down.ggml_type == GgmlType::Q4K {
            eng.ctx.launch(f_ge5, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                (&d_xe5 as *const u64) as *mut c_void, (&d_xsc as *const u64) as *mut c_void,
                (&d_xf as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            check_pair(&format!("L{li}.ffn_down"), &lw.ffn_down, d_xe5, d_xsc, d_xf)?;
            eng.ctx.dtod_async(eng.d_p_fd, d_c2, m * H * 4)?;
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
    let d_all_h = eng.ctx.alloc(m * H * 4)?;
    let d_all_xq8 = eng.ctx.alloc(m * (H / 32) * 40)?;
    let d_logits = eng.ctx.alloc(m * VOCAB * 4)?;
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
    let logits = read_f32(&eng.ctx, d_logits, m * VOCAB)?;
    let mut nll = 0.0f64;
    for p in 0..(m - 1) {
        let row = &logits[p*VOCAB..(p+1)*VOCAB];
        let mx = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let lz = row.iter().map(|&v| ((v - mx) as f64).exp()).sum::<f64>().ln();
        nll += -((row[ids[p + 1] as usize] - mx) as f64 - lz);
    }
    println!("Done! diag_w4x8_gap W4xX8 PPL = {:.3}", (nll / (m - 1) as f64).exp());
    Ok(())
}
