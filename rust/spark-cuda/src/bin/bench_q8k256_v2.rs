use std::ffi::c_void;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{
    EPS, FFN, H, N_HEADS, SLIDING_WINDOW, SparkTargetEngine, VOCAB,
};
use tokenizers::Tokenizer;

const Q8K256_V2_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ uint16_t rd_u16_ua(const uint8_t* p) {
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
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
__device__ __forceinline__ int warp_isum(int v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
    return v;
}

// Compact coalesced Q6_K super-block header: [N/16, K/256, 16] of (d_f16+pad, int8 sc[16]) = 20B/row? Use uint4+float = 20B, pad to 32B? No, 16B sc + 2B d -> two arrays:
//   sc16: [N/16, K/256, 16] uint4 (16 bytes of int8 sc[16], 100% coalesced!)
//   ds:   [N/16, K/256, 16] uint16_t (fp16 d_super!)
extern "C" __global__ void pack_q6k_hdr(
    const uint8_t* __restrict__ W_raw, uint4* __restrict__ sc16, uint16_t* __restrict__ ds, int N, int K
) {
    int nsb = K >> 8, n_tiles = N >> 4;
    size_t row_bytes = (size_t)nsb * 210;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t total = (size_t)n_tiles * nsb * 16;
    if (idx >= total) return;
    int r_in = (int)(idx & 15);
    size_t t_sb = idx >> 4;
    int sb = (int)(t_sb % nsb), tile = (int)(t_sb / nsb);
    int r = tile * 16 + r_in;
    const uint8_t* bp = W_raw + (size_t)r * row_bytes + (size_t)sb * 210 + 192;
    uint32_t w0, w1, w2, w3;
    w0 = (uint32_t)bp[0]|((uint32_t)bp[1]<<8)|((uint32_t)bp[2]<<16)|((uint32_t)bp[3]<<24);
    w1 = (uint32_t)bp[4]|((uint32_t)bp[5]<<8)|((uint32_t)bp[6]<<16)|((uint32_t)bp[7]<<24);
    w2 = (uint32_t)bp[8]|((uint32_t)bp[9]<<8)|((uint32_t)bp[10]<<16)|((uint32_t)bp[11]<<24);
    w3 = (uint32_t)bp[12]|((uint32_t)bp[13]<<8)|((uint32_t)bp[14]<<16)|((uint32_t)bp[15]<<24);
    sc16[idx] = make_uint4(w0, w1, w2, w3);
    ds[idx] = rd_u16_ua(bp + 16);
}

extern "C" __global__ void res_add_rmsnorm_q8k256(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_q, float* __restrict__ X_d, int* __restrict__ X_sum,
    int K, int M, float eps
) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    int nsb = K >> 8, nb = K >> 5;
    float* xr = x + (size_t)m * K;
    const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += 256) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss);
    __shared__ float sm[32];
    if (lane == 0) sm[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v);
        if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps);
    }
    __syncthreads();
    float rs = sm[0];
    for (int sb = wid; sb < nsb; sb += 8) {
        float v[8], amax = 0.0f;
        #pragma unroll
        for (int j = 0; j < 8; ++j) {
            int col = sb * 256 + j * 32 + lane;
            float val = xr[col] * rs * w[col];
            if (y_f32) y_f32[(size_t)m * K + col] = val;
            v[j] = val; amax = fmaxf(amax, fabsf(val));
        }
        amax = __shfl_sync(0xffffffffu, warp_max(amax), 0);
        float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        if (lane == 0) X_d[(size_t)sb * M + m] = d;
        #pragma unroll
        for (int j = 0; j < 8; ++j) {
            int q = __float2int_rn(v[j] * id); if (q > 127) q = 127; if (q < -127) q = -127;
            int sq = warp_isum(q);
            if (lane == 0) X_sum[(size_t)(sb * 8 + j) * M + m] = sq;
            uint8_t qb = (uint8_t)(int8_t)q;
            uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                        | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                        | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                        | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
            if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + sb * 8 + j) * 8)[lane >> 2] = pk;
        }
    }
}

extern "C" __global__ void geglu_exact_q8k256(
    const float* __restrict__ gate, const float* __restrict__ up,
    uint4* __restrict__ X_q, float* __restrict__ X_d, int* __restrict__ X_sum, int K, int M
) {
    int nsb = K >> 8, nb = K >> 5;
    int wg = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    if (wg >= M * nsb) return;
    int m = wg / nsb, sb = wg - m * nsb, lane = threadIdx.x & 31;
    const float* gr = gate + (size_t)m * K + sb * 256;
    const float* ur = up + (size_t)m * K + sb * 256;
    float v[8], amax = 0.0f;
    #pragma unroll
    for (int j = 0; j < 8; ++j) {
        int i = j * 32 + lane; float g = gr[i], u = ur[i];
        float val = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
        v[j] = val; amax = fmaxf(amax, fabsf(val));
    }
    amax = __shfl_sync(0xffffffffu, warp_max(amax), 0);
    float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    if (lane == 0) X_d[(size_t)sb * M + m] = d;
    #pragma unroll
    for (int j = 0; j < 8; ++j) {
        int q = __float2int_rn(v[j] * id); if (q > 127) q = 127; if (q < -127) q = -127;
        int sq = warp_isum(q);
        if (lane == 0) X_sum[(size_t)(sb * 8 + j) * M + m] = sq;
        uint8_t qb = (uint8_t)(int8_t)q;
        uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + sb * 8 + j) * 8)[lane >> 2] = pk;
    }
}

extern "C" __global__ void q81_aos_to_soa(
    const BlockQ8_1* __restrict__ X, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M
) {
    int nb = K >> 5, idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb;
    const BlockQ8_1* xb = &X[idx];
    X_q[((size_t)m * nb + b) * 2 + 0] = make_uint4(xb->qs[0], xb->qs[1], xb->qs[2], xb->qs[3]);
    X_q[((size_t)m * nb + b) * 2 + 1] = make_uint4(xb->qs[4], xb->qs[5], xb->qs[6], xb->qs[7]);
    X_d[(size_t)b * M + m] = xb->d;
}

extern "C" __global__ void zero_f32_u4(float4* __restrict__ p, int n4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n4) p[i] = make_float4(0, 0, 0, 0);
}

__device__ __forceinline__ void decode_k4_pair(int g, uint32_t w1, uint32_t w2, uint32_t w3,
    int& sc_l, int& mn_l, int& sc_h, int& mn_h) {
    if (g < 2) {
        int s0 = (g == 0) ? (w1 & 0xFFu) : ((w1 >> 16) & 0xFFu);
        int s1 = (g == 0) ? ((w1 >> 8) & 0xFFu) : ((w1 >> 24) & 0xFFu);
        int m0 = (g == 0) ? (w2 & 0xFFu) : ((w2 >> 16) & 0xFFu);
        int m1 = (g == 0) ? ((w2 >> 8) & 0xFFu) : ((w2 >> 24) & 0xFFu);
        sc_l = s0 & 63; mn_l = m0 & 63; sc_h = s1 & 63; mn_h = m1 & 63;
    } else {
        int sh = (g == 2) ? 0 : 16;
        int d_lo = (w3 >> sh) & 0xFFu, d_hi = (w3 >> (sh + 8)) & 0xFFu;
        int hi_s = (w1 >> sh), hi_m = (w2 >> sh);
        sc_l = (d_lo & 0x0F) | (((hi_s >> 6) & 3) << 4);
        mn_l = (d_lo >> 4)   | (((hi_m >> 6) & 3) << 4);
        sc_h = (d_hi & 0x0F) | (((hi_s >> 14) & 3) << 4);
        mn_h = (d_hi >> 4)   | (((hi_m >> 14) & 3) << 4);
    }
}
__device__ __forceinline__ void mma_k32_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1
) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%10,%11,%12,%13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0), "r"(0), "r"(0), "r"(0));
}
__device__ __forceinline__ void mma_k16_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t b0
) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5}, {%6}, {%7,%8,%9,%10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0), "r"(0), "r"(0), "r"(0), "r"(0));
}
__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// =========================================================================
// LEAN PURE INT32 Q4_K x Q8_K256!
//   NO am[MT][4] persistent array! (saves 32 regs on MT=8, 16 on MT=4!)
//   Streams W_qs 1 uint4 at a time! (saves 12 regs!)
//   Subtracts -dmin * sum(mn_j * xsum_j) right inside epilogue (ZERO IMMA dep)!
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void q4k_lean_impl(
    const uint4* __restrict__ W_qs, const uint4* __restrict__ W_hdr,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d, const int* __restrict__ X_sum,
    float* __restrict__ Y, int N, int K, int M
) {
    static_assert(BN == WN * 16, "BN must equal WN * 16 (NT=1)");
    static_assert(BM == WM * 8 * ((BM / 8) / WM), "BM mismatch");
    constexpr int NTHR = WN * WM * 32;
    constexpr int MT = (BM / 8) / WM;
    constexpr int ROW_U4 = 16;
    const int nsb = K >> 8;
    const int st_per_z = SPLIT_K ? (nsb / gridDim.z) : nsb;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : nsb;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn;
    uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + NBUF * BM * ROW_U4);
    int* smXs = (int*)(smXd + NBUF * BM);

    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 15); };
    auto load_x = [&](int sb, int buf) {
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & 15, rm = idx >> 4;
            cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)],
                         &X_q[(size_t)(m0 + rm) * (nsb * ROW_U4) + sb * ROW_U4 + c4]);
        }
        for (int idx = tid; idx < BM; idx += NTHR) smXd[buf * BM + idx] = __ldg(&X_d[(size_t)sb * M + m0 + idx]);
        #pragma unroll
        for (int idx = tid; idx < BM * 8; idx += NTHR) {
            int rm = idx & (BM - 1), j = idx / BM;
            smXs[(buf * 8 + j) * BM + rm] = __ldg(&X_sum[(size_t)(sb * 8 + j) * M + m0 + rm]);
        }
        cp_async_commit();
    };

    float acc[MT][4] = {};
    #pragma unroll
    for (int i = 0; i < NBUF - 1; ++i) { if (st0 + i < st1) load_x(st0 + i, i); }
    if constexpr (NBUF == 2) cp_async_wait<0>(); else cp_async_wait<NBUF - 2>();
    __syncthreads();

    for (int sb = st0; sb < st1; ++sb) {
        int iter = sb - st0, cur = iter % NBUF, ld_sb = sb + (NBUF - 1);
        if (ld_sb < st1) load_x(ld_sb, (iter + NBUF - 1) % NBUF);

        size_t t_sb = (size_t)tile * nsb + sb;
        uint4 h0 = __ldg(&W_hdr[t_sb * 16 + gid]);
        uint4 h1 = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
        int ad[MT][4] = {};

        // 1) Pure IMMA + IMAD(sc, d) loop — ZERO am[] regs, ZERO float!
        #pragma unroll
        for (int g = 0; g < 4; ++g) {
            uint4 wq = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
            int s0l, m0l, s0h, m0h, s1l, m1l, s1h, m1h;
            decode_k4_pair(g, h0.y, h0.z, h0.w, s0l, m0l, s0h, m0h);
            decode_k4_pair(g, h1.y, h1.z, h1.w, s1l, m1l, s1h, m1h);
            uint32_t wl0 = wq.x & 0x0f0f0f0fu, wl1 = wq.y & 0x0f0f0f0fu, wl2 = wq.z & 0x0f0f0f0fu, wl3 = wq.w & 0x0f0f0f0fu;
            uint32_t wh0 = (wq.x >> 4) & 0x0f0f0f0fu, wh1 = (wq.y >> 4) & 0x0f0f0f0fu, wh2 = (wq.z >> 4) & 0x0f0f0f0fu, wh3 = (wq.w >> 4) & 0x0f0f0f0fu;
            int jl = g * 2, jh = jl + 1;
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * (ROW_U4 * 4)];
                int dl0, dl1, dl2, dl3, dh0, dh1, dh2, dh3;
                mma_k32_s8(dl0, dl1, dl2, dl3, wl0, wl1, wl2, wl3,
                           rp[x_col(mr, jl * 2 + 0) * 4 + t], rp[x_col(mr, jl * 2 + 1) * 4 + t]);
                mma_k32_s8(dh0, dh1, dh2, dh3, wh0, wh1, wh2, wh3,
                           rp[x_col(mr, jh * 2 + 0) * 4 + t], rp[x_col(mr, jh * 2 + 1) * 4 + t]);
                ad[mi][0] += s0l * dl0 + s0h * dh0;
                ad[mi][1] += s0l * dl1 + s0h * dh1;
                ad[mi][2] += s1l * dl2 + s1h * dh2;
                ad[mi][3] += s1l * dl3 + s1h * dh3;
            }
        }
        // 2) Epilogue: single float flush per 256 elements + scalar am computation (ZERO persistent am regs!)
        float d0b = fp16_to_f32((uint16_t)(h0.x & 0xffffu));
        float dm0b = fp16_to_f32((uint16_t)(h0.x >> 16));
        float d1b = fp16_to_f32((uint16_t)(h1.x & 0xffffu));
        float dm1b = fp16_to_f32((uint16_t)(h1.x >> 16));
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mr_b = wy * (MT * 8) + mi * 8;
            int am0 = 0, am1 = 0, am2 = 0, am3 = 0;
            #pragma unroll
            for (int g = 0; g < 4; ++g) {
                int s0l, m0l, s0h, m0h, s1l, m1l, s1h, m1h;
                decode_k4_pair(g, h0.y, h0.z, h0.w, s0l, m0l, s0h, m0h);
                decode_k4_pair(g, h1.y, h1.z, h1.w, s1l, m1l, s1h, m1h);
                int jl = g * 2, jh = jl + 1;
                int xsl0 = smXs[(cur * 8 + jl) * BM + mr_b + col0], xsl1 = smXs[(cur * 8 + jl) * BM + mr_b + col1];
                int xsh0 = smXs[(cur * 8 + jh) * BM + mr_b + col0], xsh1 = smXs[(cur * 8 + jh) * BM + mr_b + col1];
                am0 += m0l * xsl0 + m0h * xsh0;
                am1 += m0l * xsl1 + m0h * xsh1;
                am2 += m1l * xsl0 + m1h * xsh0;
                am3 += m1l * xsl1 + m1h * xsh1;
            }
            float xd0 = smXd[cur * BM + mr_b + col0], xd1 = smXd[cur * BM + mr_b + col1];
            acc[mi][0] = fmaf(xd0, fmaf(d0b, (float)ad[mi][0], -dm0b * (float)am0), acc[mi][0]);
            acc[mi][1] = fmaf(xd1, fmaf(d0b, (float)ad[mi][1], -dm0b * (float)am1), acc[mi][1]);
            acc[mi][2] = fmaf(xd0, fmaf(d1b, (float)ad[mi][2], -dm1b * (float)am2), acc[mi][2]);
            acc[mi][3] = fmaf(xd1, fmaf(d1b, (float)ad[mi][3], -dm1b * (float)am3), acc[mi][3]);
        }

        if (sb + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>();
            else if (ld_sb < st1) cp_async_wait<NBUF - 2>();
            else cp_async_wait<0>();
            __syncthreads();
        }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0 * N + r0], acc[mi][0]); atomicAdd(&Y[(size_t)mc0 * N + r1], acc[mi][2]);
            atomicAdd(&Y[(size_t)mc1 * N + r0], acc[mi][1]); atomicAdd(&Y[(size_t)mc1 * N + r1], acc[mi][3]);
        } else {
            Y[(size_t)mc0 * N + r0] = acc[mi][0]; Y[(size_t)mc0 * N + r1] = acc[mi][2];
            Y[(size_t)mc1 * N + r0] = acc[mi][1]; Y[(size_t)mc1 * N + r1] = acc[mi][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void q4k_l_64x128(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<64,128,8,1,2,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_l_64x128_sk(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<64,128,8,1,2,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_l_32x128_lb3(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<32,128,8,1,2,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_l_32x128_sk(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<32,128,8,1,2,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_l_64x64_w42(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<64,64,4,2,2,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q4k_l_32x64_w42(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<32,64,4,2,2,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q4k_l_32x64_sk(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<32,64,4,2,2,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_l_64x64_sk(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<64,64,4,2,2,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q4k_l_32x64_w41(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<32,64,4,1,2,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_l_64x128_w42(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<64,128,8,1,2,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 2) void q4k_l_64x256(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<64,256,16,1,2,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 2) void q4k_l_32x256(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const int* xs, float* y, int N, int K, int M) { q4k_lean_impl<32,256,16,1,2,false>(a,b,xq,xd,xs,y,N,K,M); }

// =========================================================================
// COALESCED PURE INT32 Q6_K x Q8_K256! (reads uint4 sc16 + fp16 ds, 16x fewer floats!)
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void q6k_hdr_impl(
    const uint4* __restrict__ W_qs, const uint4* __restrict__ W_sc16, const uint16_t* __restrict__ W_ds,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    static_assert(BN == WN * 16, "BN must equal WN * 16");
    constexpr int NTHR = WN * WM * 32, MT = (BM / 8) / WM, ROW_U4 = 16;
    const int nsb = K >> 8, nb = K >> 5;
    const int st_per_z = SPLIT_K ? (nsb / gridDim.z) : nsb;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : nsb;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + NBUF * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 15); };
    auto load_x = [&](int sb, int buf) {
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & 15, rm = idx >> 4;
            cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)],
                         &X_q[(size_t)(m0 + rm) * (nsb * ROW_U4) + sb * ROW_U4 + c4]);
        }
        for (int idx = tid; idx < BM; idx += NTHR) smXd[buf * BM + idx] = __ldg(&X_d[(size_t)sb * M + m0 + idx]);
        cp_async_commit();
    };

    float acc[MT][4] = {};
    #pragma unroll
    for (int i = 0; i < NBUF - 1; ++i) { if (st0 + i < st1) load_x(st0 + i, i); }
    if constexpr (NBUF == 2) cp_async_wait<0>(); else cp_async_wait<NBUF - 2>();
    __syncthreads();

    for (int sb = st0; sb < st1; ++sb) {
        int iter = sb - st0, cur = iter % NBUF, ld_sb = sb + (NBUF - 1);
        if (ld_sb < st1) load_x(ld_sb, (iter + NBUF - 1) % NBUF);

        size_t t_sb = (size_t)tile * nsb + sb;
        uint4 sc0 = __ldg(&W_sc16[t_sb * 16 + gid]);
        uint4 sc1 = __ldg(&W_sc16[t_sb * 16 + gid + 8]);
        const int8_t* p0 = (const int8_t*)&sc0;
        const int8_t* p1 = (const int8_t*)&sc1;
        int ad[MT][4] = {};

        #pragma unroll
        for (int sub = 0; sub < 8; ++sub) {
            uint4 wq = __ldg(&W_qs[((size_t)tile * nb + sb * 8 + sub) * 32 + lane]);
            int s0l = (int)p0[sub * 2], s0h = (int)p0[sub * 2 + 1];
            int s1l = (int)p1[sub * 2], s1h = (int)p1[sub * 2 + 1];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * (ROW_U4 * 4)];
                int l0, l1, l2, l3, h0, h1, h2, h3;
                mma_k16_s8(l0, l1, l2, l3, wq.x, wq.y, rp[x_col(mr, sub * 2 + 0) * 4 + t]);
                mma_k16_s8(h0, h1, h2, h3, wq.z, wq.w, rp[x_col(mr, sub * 2 + 1) * 4 + t]);
                ad[mi][0] += s0l * l0 + s0h * h0;
                ad[mi][1] += s0l * l1 + s0h * h1;
                ad[mi][2] += s1l * l2 + s1h * h2;
                ad[mi][3] += s1l * l3 + s1h * h3;
            }
        }
        float d0b = fp16_to_f32(__ldg(&W_ds[t_sb * 16 + gid]));
        float d1b = fp16_to_f32(__ldg(&W_ds[t_sb * 16 + gid + 8]));
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mr_b = wy * (MT * 8) + mi * 8;
            float xd0 = smXd[cur * BM + mr_b + col0], xd1 = smXd[cur * BM + mr_b + col1];
            acc[mi][0] = fmaf(d0b * xd0, (float)ad[mi][0], acc[mi][0]);
            acc[mi][1] = fmaf(d0b * xd1, (float)ad[mi][1], acc[mi][1]);
            acc[mi][2] = fmaf(d1b * xd0, (float)ad[mi][2], acc[mi][2]);
            acc[mi][3] = fmaf(d1b * xd1, (float)ad[mi][3], acc[mi][3]);
        }
        if (sb + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>();
            else if (ld_sb < st1) cp_async_wait<NBUF - 2>();
            else cp_async_wait<0>();
            __syncthreads();
        }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]; Y[(size_t)mc0*N+r1]=acc[mi][2];
            Y[(size_t)mc1*N+r0]=acc[mi][1]; Y[(size_t)mc1*N+r1]=acc[mi][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void q6k_h_64x128(const uint4* a, const uint4* s, const uint16_t* d, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_hdr_impl<64,128,8,1,2,false>(a,s,d,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q6k_h_32x128(const uint4* a, const uint4* s, const uint16_t* d, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_hdr_impl<32,128,8,1,2,false>(a,s,d,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q6k_h_32x128_sk(const uint4* a, const uint4* s, const uint16_t* d, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_hdr_impl<32,128,8,1,2,true>(a,s,d,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q6k_h_64x64_w42(const uint4* a, const uint4* s, const uint16_t* d, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_hdr_impl<64,64,4,2,2,false>(a,s,d,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q6k_h_32x64_w42(const uint4* a, const uint4* s, const uint16_t* d, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_hdr_impl<32,64,4,2,2,false>(a,s,d,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q6k_h_32x64_sk(const uint4* a, const uint4* s, const uint16_t* d, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_hdr_impl<32,64,4,2,2,true>(a,s,d,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q6k_h_64x64_sk(const uint4* a, const uint4* s, const uint16_t* d, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_hdr_impl<64,64,4,2,2,true>(a,s,d,xq,xd,y,N,K,M); }

// Winning Q8_0 64x128 n3 sk=4 from V6!
template<int BM, int BN, int WN, int WM, int BK_BLKS, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void q80_nbuf_impl(
    const uint4* __restrict__ W_qs, const uint16_t* __restrict__ W_d,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32, MT = (BM / 8) / WM, ROW_U4 = BK_BLKS * 2;
    const int nb = K >> 5, total_stages = nb / BK_BLKS;
    const int st_per_z = SPLIT_K ? (total_stages / gridDim.z) : total_stages;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : total_stages;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + NBUF * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & (ROW_U4 - 1)); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & (ROW_U4 - 1), rm = idx / ROW_U4;
            cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)], &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]);
        }
        cp_async_commit();
    };
    float acc[MT][4] = {};
    #pragma unroll
    for (int i = 0; i < NBUF - 1; ++i) { if (st0 + i < st1) load_x(st0 + i, i); }
    if constexpr (NBUF == 2) cp_async_wait<0>(); else cp_async_wait<NBUF - 2>();
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int iter = st - st0, cur = iter % NBUF, ld_st = st + (NBUF - 1);
        if (ld_st < st1) load_x(ld_st, (iter + NBUF - 1) % NBUF);
        int b0 = st * BK_BLKS;
        uint4 wqb[BK_BLKS]; float dw0b[BK_BLKS], dw1b[BK_BLKS];
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            size_t t_b = (size_t)tile * nb + b0 + bk;
            wqb[bk] = __ldg(&W_qs[t_b * 32 + lane]);
            dw0b[bk] = fp16_to_f32(__ldg(&W_d[t_b*16+gid])); dw1b[bk] = fp16_to_f32(__ldg(&W_d[t_b*16+gid+8]));
        }
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            uint4 wq = wqb[bk]; float dw0 = dw0b[bk], dw1 = dw1b[bk];
            int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * (ROW_U4 * 4)];
                mma_k32_s8(d[mi][0], d[mi][1], d[mi][2], d[mi][3], wq.x, wq.y, wq.z, wq.w,
                           rp[x_col(mr, bk * 2 + 0) * 4 + t], rp[x_col(mr, bk * 2 + 1) * 4 + t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xd0 = smXd[(cur * BK_BLKS + bk) * BM + mb + col0], xd1 = smXd[(cur * BK_BLKS + bk) * BM + mb + col1];
                acc[mi][0] = fmaf(dw0 * xd0, (float)d[mi][0], acc[mi][0]);
                acc[mi][1] = fmaf(dw0 * xd1, (float)d[mi][1], acc[mi][1]);
                acc[mi][2] = fmaf(dw1 * xd0, (float)d[mi][2], acc[mi][2]);
                acc[mi][3] = fmaf(dw1 * xd1, (float)d[mi][3], acc[mi][3]);
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>();
            else if (ld_st < st1) cp_async_wait<NBUF - 2>();
            else cp_async_wait<0>();
            __syncthreads();
        }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]; Y[(size_t)mc0*N+r1]=acc[mi][2];
            Y[(size_t)mc1*N+r0]=acc[mi][1]; Y[(size_t)mc1*N+r1]=acc[mi][3];
        }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_n3_sk(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_nbuf_impl<64,128,8,1,4,3,true>(a,b,xq,xd,y,N,K,M); }
"#;

struct Q6Hdr { sc16: u64, ds: u64 }

fn sm_q4(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 256 + nbuf * bm * 4 + nbuf * 8 * bm * 4) as u32 }
fn sm_q6(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 256 + nbuf * bm * 4) as u32 }
fn sm_q8(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 128 + nbuf * 4 * bm * 4) as u32 }
fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(Q8K256_V2_CU, "q8k256_v2.cu", &arch)?;
    let f_pack6 = eng.ctx.get_fn(m_mod, "pack_q6k_hdr")?;
    let f_norm_q = eng.ctx.get_fn(m_mod, "res_add_rmsnorm_q8k256")?;
    let f_geglu_q = eng.ctx.get_fn(m_mod, "geglu_exact_q8k256")?;
    let f_soa8 = eng.ctx.get_fn(m_mod, "q81_aos_to_soa")?;
    let f_zero = eng.ctx.get_fn(m_mod, "zero_f32_u4")?;

    // Pack compact Q6_K headers (tiny: only 18B/256 instead of 64B/256!)
    let mut q6_qkv: Vec<Option<Q6Hdr>> = Vec::new();
    let mut q6_fd: Vec<Option<Q6Hdr>> = Vec::new();
    let pack_one = |qt: &spark_cuda::model::QuantTensor| -> Result<Option<Q6Hdr>, String> {
        if qt.ggml_type != GgmlType::Q6K { return Ok(None); }
        let n_entries = (qt.n_out / 16) * (qt.k_in / 256) * 16;
        let sc16 = eng.ctx.alloc(n_entries * 16)?;
        let ds = eng.ctx.alloc(n_entries * 2)?;
        let (mut ni, mut ki) = (qt.n_out as i32, qt.k_in as i32);
        eng.ctx.launch(f_pack6, ((n_entries as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&qt.ptr as *const u64) as *mut c_void, (&sc16 as *const u64) as *mut c_void,
            (&ds as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        Ok(Some(Q6Hdr { sc16, ds }))
    };
    for lw in &eng.layers { q6_qkv.push(pack_one(&lw.attn_qkv)?); q6_fd.push(pack_one(&lw.ffn_down)?); }
    eng.ctx.sync()?;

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

    let max_m = 1024usize;
    let d_xq = eng.ctx.alloc(max_m * FFN)?;
    let d_xd = eng.ctx.alloc(max_m * (FFN / 32) * 4)?;
    let d_xs = eng.ctx.alloc(max_m * (FFN / 32) * 4)?;
    let d_out = eng.ctx.alloc(max_m * FFN * 4)?;
    let ev_s = eng.ctx.create_event()?; let ev_e = eng.ctx.create_event()?;

    let bench_q4 = |name: &str, sym: &str, qt: &spark_cuda::model::QuantTensor, m: usize, bm: usize, bn: usize, thr: u32, gz: u32| -> Result<CuFunction, String> {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        let sm = sm_q4(bm, 2);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let g = ((qt.n_out as u32) / (bn as u32), (m as u32) / (bm as u32), gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * qt.n_out) / 4) as i32; eng.ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])
        };
        for _ in 0..5 { run1()?; }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        let it = if m == 256 { 40 } else { 20 };
        for _ in 0..it { run1()?; }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / it as f64;
        println!("  {name:26}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B g=({},{},{})", 2.0 * m as f64 * qt.n_out as f64 * qt.k_in as f64 / (ms * 1e9), g.0, g.1, g.2);
        Ok(f)
    };

    let bench_q6 = |name: &str, sym: &str, qt: &spark_cuda::model::QuantTensor, hdr: &Q6Hdr, m: usize, bm: usize, bn: usize, gz: u32| -> Result<CuFunction, String> {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        let sm = sm_q6(bm, 2);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let g = ((qt.n_out as u32) / (bn as u32), (m as u32) / (bm as u32), gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * qt.n_out) / 4) as i32; eng.ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            eng.ctx.launch(f, g, (256, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&hdr.sc16 as *const u64) as *mut c_void, (&hdr.ds as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])
        };
        for _ in 0..5 { run1()?; }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        let it = if m == 256 { 40 } else { 20 };
        for _ in 0..it { run1()?; }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / it as f64;
        println!("  {name:26}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B g=({},{},{})", 2.0 * m as f64 * qt.n_out as f64 * qt.k_in as f64 / (ms * 1e9), g.0, g.1, g.2);
        Ok(f)
    };

    let q4_fg = &eng.layers[0].ffn_gate;
    let fd_i = (0..eng.layers.len()).find(|&i| eng.layers[i].ffn_down.ggml_type == GgmlType::Q4K).unwrap();
    let q4_fd = &eng.layers[fd_i].ffn_down;
    let q6_qv_h = q6_qkv[0].as_ref().unwrap();
    let q6_fd_h = q6_fd[0].as_ref().unwrap();

    println!("=== LEAN INT32 Q4_K x Q8_K256 ffn_gate [10240, 2560] ===");
    let f_q4_64x128 = bench_q4("l 64x128",        "q4k_l_64x128",    q4_fg, 256, 64, 128, 256, 1)?;
    let _           = bench_q4("l 32x128 lb3",    "q4k_l_32x128_lb3",q4_fg, 256, 32, 128, 256, 1)?;
    let f_q4_64x64  = bench_q4("l 64x64 w42",     "q4k_l_64x64_w42", q4_fg, 256, 64, 64,  256, 1)?;
    let _           = bench_q4("l 32x64 w42",     "q4k_l_32x64_w42", q4_fg, 256, 32, 64,  256, 1)?;
    let _           = bench_q4("l 32x64 w41",     "q4k_l_32x64_w41", q4_fg, 256, 32, 64,  128, 1)?;
    let f_q4_64x256 = bench_q4("l 64x256 (512t)", "q4k_l_64x256",    q4_fg, 256, 64, 256, 512, 1)?;
    let _           = bench_q4("l 32x256 (512t)", "q4k_l_32x256",    q4_fg, 256, 32, 256, 512, 1)?;
    let _           = bench_q4("l 64x128 M=512",  "q4k_l_64x128",    q4_fg, 512, 64, 128, 256, 1)?;
    let _           = bench_q4("l 64x128 M=1024", "q4k_l_64x128",    q4_fg,1024, 64, 128, 256, 1)?;
    let _           = bench_q4("l 32x128 M=1024", "q4k_l_32x128_lb3",q4_fg,1024, 32, 128, 256, 1)?;
    let _           = bench_q4("l 64x64 M=1024",  "q4k_l_64x64_w42", q4_fg,1024, 64, 64,  256, 1)?;
    let _ = f_q4_64x256;

    println!("\n=== LEAN INT32 Q4_K x Q8_K256 ffn_down [2560, 10240, M=256] ===");
    let _         = bench_q4("fd 64x128 sk=4", "q4k_l_64x128_sk", q4_fd, 256, 64, 128, 256, 4)?;
    let f_q4_fd   = bench_q4("fd 32x128 sk=4", "q4k_l_32x128_sk", q4_fd, 256, 32, 128, 256, 4)?;
    let _         = bench_q4("fd 64x64 sk=4",  "q4k_l_64x64_sk",  q4_fd, 256, 64, 64,  256, 4)?;
    let _         = bench_q4("fd 32x64 sk=2",  "q4k_l_32x64_sk",  q4_fd, 256, 32, 64,  256, 2)?;
    let _         = bench_q4("fd 32x64 sk=4",  "q4k_l_32x64_sk",  q4_fd, 256, 32, 64,  256, 4)?;

    println!("\n=== COALESCED INT32 Q6_K x Q8_K256 ===");
    let f_q6_qv   = bench_q6("q6 qkv 64x128",    "q6k_h_64x128",    &eng.layers[0].attn_qkv, q6_qv_h, 256, 64, 128, 1)?;
    let _         = bench_q6("q6 qkv 32x128",    "q6k_h_32x128",    &eng.layers[0].attn_qkv, q6_qv_h, 256, 32, 128, 1)?;
    let _         = bench_q6("q6 qkv 64x64",     "q6k_h_64x64_w42", &eng.layers[0].attn_qkv, q6_qv_h, 256, 64, 64,  1)?;
    let _         = bench_q6("q6 qkv 32x64",     "q6k_h_32x64_w42", &eng.layers[0].attn_qkv, q6_qv_h, 256, 32, 64,  1)?;
    let f_q6_fd   = bench_q6("q6 fd 32x128 sk=4","q6k_h_32x128_sk", &eng.layers[0].ffn_down, q6_fd_h, 256, 32, 128, 4)?;
    let _         = bench_q6("q6 fd 64x64 sk=4", "q6k_h_64x64_sk",  &eng.layers[0].ffn_down, q6_fd_h, 256, 64, 64,  4)?;
    let _         = bench_q6("q6 fd 32x64 sk=2", "q6k_h_32x64_sk",  &eng.layers[0].ffn_down, q6_fd_h, 256, 32, 64,  2)?;
    let _         = bench_q6("q6 fd 32x128 M1024","q6k_h_32x128",   &eng.layers[0].ffn_down, q6_fd_h,1024, 32, 128, 1)?;
    let _         = bench_q6("q6 fd 64x64 M1024","q6k_h_64x64_w42", &eng.layers[0].ffn_down, q6_fd_h,1024, 64, 64,  1)?;
    let _ = f_q4_64x64;

    let f_q8_ao = eng.ctx.get_fn(m_mod, "q80_64x128_n3_sk")?;
    eng.ctx.set_max_dynamic_smem(f_q8_ao, sm_q8(64, 3) as i32)?;

    let m = 256usize;
    let d_all_h = eng.ctx.alloc(m * H * 4)?;
    let d_all_xq8 = eng.ctx.alloc(m * (H / 32) * 40)?;
    let d_lr = eng.ctx.alloc(m * VOCAB * 4)?;
    let d_ln = eng.ctx.alloc(m * VOCAB * 4)?;

    let run_36 = |use_new: bool, out_logits: u64, with_lm: bool| -> Result<(), String> {
        eng.clear_kv()?; eng.set_pos(0)?;
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        eng.ctx.htod_async(eng.d_p_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0;
        eng.ctx.launch(eng.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&eng.token_embd as *const u64) as *mut c_void, (&eng.d_p_ids as *const u64) as *mut c_void,
            (&eng.d_p_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let launch_q4 = |f: CuFunction, qt: &spark_cuda::model::QuantTensor, dy: u64, bm: usize, bn: usize, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
            if gz > 1 { let mut n4 = ((m * qt.n_out) / 4) as i32; eng.ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            eng.ctx.launch(f, ((qt.n_out as u32) / (bn as u32), (m as u32) / (bm as u32), gz), (256, 1, 1), sm_q4(bm, 2), &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])
        };
        let launch_q6 = |f: CuFunction, qt: &spark_cuda::model::QuantTensor, hdr: &Q6Hdr, dy: u64, bm: usize, bn: usize, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
            if gz > 1 { let mut n4 = ((m * qt.n_out) / 4) as i32; eng.ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            eng.ctx.launch(f, ((qt.n_out as u32) / (bn as u32), (m as u32) / (bm as u32), gz), (256, 1, 1), sm_q6(bm, 2), &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&hdr.sc16 as *const u64) as *mut c_void, (&hdr.ds as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void,
                (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])
        };
        let mut prev_res: u64 = 0;
        for (li, lw) in eng.layers.iter().enumerate() {
            if !use_new {
                eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                    (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
                let (mut ni, mut ki) = (lw.attn_qkv.n_out as i32, lw.attn_qkv.k_in as i32);
                let kf = if lw.attn_qkv.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, ((m as u32).div_ceil(32), (lw.attn_qkv.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.attn_qkv.mma_qs as *const u64) as *mut c_void, (&lw.attn_qkv.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_xq8 as *const u64) as *mut c_void, (&eng.d_p_qkv as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                eng.ctx.launch(f_norm_q, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
                if lw.attn_qkv.ggml_type == GgmlType::Q4K { launch_q4(f_q4_64x128, &lw.attn_qkv, eng.d_p_qkv, 64, 128, 1)?; }
                else { launch_q6(f_q6_qv, &lw.attn_qkv, q6_qkv[li].as_ref().unwrap(), eng.d_p_qkv, 64, 128, 1)?; }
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
            if !use_new {
                let (mut ni, mut ki) = (lw.attn_out.n_out as i32, lw.attn_out.k_in as i32);
                eng.ctx.launch(eng.k.q80_batch_mma, ((m as u32).div_ceil(32), (lw.attn_out.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.attn_out.mma_qs as *const u64) as *mut c_void, (&lw.attn_out.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                let (mut ki, mut mi) = (lw.attn_out.k_in as i32, m as i32);
                let nblk = (m * (lw.attn_out.k_in / 32)) as u32;
                eng.ctx.launch(f_soa8, (nblk.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_ao_q8 as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void,
                    (&d_xd as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ])?;
                let mut n4 = ((m * lw.attn_out.n_out) / 4) as i32;
                eng.ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&eng.d_p_ao as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?;
                let mut ni = lw.attn_out.n_out as i32;
                eng.ctx.launch(f_q8_ao, ((lw.attn_out.n_out as u32) / 128, (m as u32) / 64, 4), (256, 1, 1), sm_q8(64, 3), &mut [
                    (&lw.attn_out.mma_qs as *const u64) as *mut c_void, (&lw.attn_out.mma_hdr as *const u64) as *mut c_void,
                    (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void,
                    (&eng.d_p_ao as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ])?;
            }
            if !use_new {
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
                eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                    (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                let (mut ni, mut ki) = (lw.ffn_down.n_out as i32, lw.ffn_down.k_in as i32);
                let kf = if lw.ffn_down.ggml_type == GgmlType::Q4K { eng.k.q4k_batch_mma } else { eng.k.q6k_batch_mma };
                eng.ctx.launch(kf, ((m as u32).div_ceil(32), (lw.ffn_down.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&lw.ffn_down.mma_qs as *const u64) as *mut c_void, (&lw.ffn_down.mma_hdr as *const u64) as *mut c_void,
                    (&eng.d_p_fq8 as *const u64) as *mut c_void, (&eng.d_p_fd as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                eng.ctx.launch(f_norm_q, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
                    (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
                launch_q4(f_q4_64x128, &lw.ffn_gate, eng.d_p_fg, 64, 128, 1)?;
                launch_q4(f_q4_64x128, &lw.ffn_up, eng.d_p_fu, 64, 128, 1)?;
                let n_w = (m * (FFN / 256)) as u32;
                eng.ctx.launch(f_geglu_q, (n_w.div_ceil(8), 1, 1), (256, 1, 1), 0, &mut [
                    (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
                if lw.ffn_down.ggml_type == GgmlType::Q4K { launch_q4(f_q4_fd, &lw.ffn_down, eng.d_p_fd, 32, 128, 4)?; }
                else { launch_q6(f_q6_fd, &lw.ffn_down, q6_fd[li].as_ref().unwrap(), eng.d_p_fd, 32, 128, 4)?; }
            }
            prev_res = eng.d_p_fd;
        }
        if with_lm {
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
        }
        Ok(())
    };

    println!("\n=== End-to-End 36-Layer pp256 (excl lm_head, 10-run back-to-back) ===");
    let mut t_prod = 0.0f64;
    for (label, flag) in [("PROD gemm_batch_mma", false), ("Q8_K256 V2 LEAN INT32", true)] {
        for _ in 0..2 { run_36(flag, d_lr, false)?; }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        for _ in 0..10 { run_36(flag, d_lr, false)?; }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
        if !flag { t_prod = ms; }
        println!("  {label:28}: {ms:.2} ms | {:7.1} t/s  (speedup = {:.2}x!)", 256.0 / (ms / 1000.0), t_prod / ms);
    }

    run_36(false, d_lr, true)?;
    run_36(true, d_ln, true)?;
    eng.ctx.sync()?;
    let lr = read_f32(&eng.ctx, d_lr, m * VOCAB)?;
    let ln = read_f32(&eng.ctx, d_ln, m * VOCAB)?;
    let (mut nll_r, mut nll_n, mut agree, mut kl_s, mut sc) = (0.0f64, 0.0f64, 0usize, 0.0f64, 0.0f64);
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
        nll_r += -((rr[ids[p+1] as usize] - mr) as f64 - zr);
        nll_n += -((nn[ids[p+1] as usize] - mn) as f64 - zn);
    }
    println!("  PARITY (255 pos): cos={:.5} KL={:.5} top1={agree}/255 ({:4.1}%) | PPL prod={:.3} vs Q8_K256={:.3}",
             sc / 255.0, kl_s / 255.0, agree as f64 / 255.0 * 100.0, (nll_r / 255.0).exp(), (nll_n / 255.0).exp());
    Ok(())
}
