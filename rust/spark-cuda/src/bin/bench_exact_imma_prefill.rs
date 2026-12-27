use std::ffi::c_void;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{
    EPS, FFN, H, N_HEADS, SLIDING_WINDOW, SparkTargetEngine, VOCAB,
};
use tokenizers::Tokenizer;

const EXACT_IMMA_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

struct __align__(8) BlockQ8_1 {
    float d;
    float s;
    int qs[8];
};

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ void get_scale_min_k4(int j, const uint8_t* q, uint8_t* d, uint8_t* m) {
    if (j < 4) { *d = q[j] & 63; *m = q[j + 4] & 63; }
    else { *d = (q[j + 4] & 0x0F) | ((q[j - 4] >> 6) << 4); *m = (q[j + 4] >> 4) | ((q[j] >> 6) << 4); }
}
__device__ __forceinline__ void mma_k32_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%10,%11,%12,%13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0), "r"(0), "r"(0), "r"(0)
    );
}
__device__ __forceinline__ void mma_k16_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1,
    uint32_t b0
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5}, {%6}, {%7,%8,%9,%10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0),
          "r"(0), "r"(0), "r"(0), "r"(0)
    );
}
__device__ __forceinline__ void cp_async_8b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.ca.shared.global [%0], [%1], 8;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// Generic exact Q4_K IMMA tiled kernel:
//   W is operand A (m16 = N-dim), X is operand B (n8 = M-dim)!
//   Uses existing W_qs/W_hdr layout verbatim (ZERO extra VRAM, ZERO repack!).
//   BK = 128 (4 K32 sub-blocks = 2 g-groups = half a Q4_K super-block).
//   smX stride = 36 uint32 (= 144 B, 16B-aligned AND zero bank conflict for gid=0..7, t=0..3!).
template<int BM, int BN, int WN, int WM, int MIN_BLOCKS, bool HAS_MIN>
__device__ __forceinline__ void q4k_imma_tiled_impl(
    const uint4* __restrict__ W_qs,
    const uint4* __restrict__ W_hdr,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NTILES_W = (BN / 16) / WN;
    constexpr int MTILES_W = (BM / 8) / WM;
    constexpr int STRIDE_U32 = 36; // 32 data + 4 pad (16B aligned, bank-conflict-free)
    constexpr int BK_BLKS = 4;     // 4 x K32 = 128
    const int nsb = K >> 8, nb = K >> 5;
    const int k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint32_t* smX = (uint32_t*)dyn;                         // [2][BM][36]
    float* smXd = (float*)(smX + 2 * BM * STRIDE_U32);      // [2][BK_BLKS][BM]
    float* smXs = smXd + 2 * BK_BLKS * BM;                  // [2][BK_BLKS][BM]

    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        // BlockQ8_1 is 40B (8B-aligned, NOT 16B-aligned!), so use 8B cp.async.ca (4 x uint2 per block).
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS * 4; idx += NTHR) {
            int rm = idx >> 4;          // 0..BM-1
            int c8 = idx & 15;          // 0..15 (4 blocks * 4 uint2)
            int bk = c8 >> 2;           // 0..3
            int q2 = c8 & 3;            // 0..3
            int mg = m0 + rm;
            uint32_t* dst = &smX[(buf * BM + rm) * STRIDE_U32 + bk * 8 + q2 * 2];
            if (mg < M) {
                const BlockQ8_1* xb = &X[(size_t)mg * nb + b0 + bk];
                cp_async_8b(dst, &xb->qs[q2 * 2]);
            } else {
                *(uint2*)dst = make_uint2(0, 0);
            }
        }
        // Load d & s (small: BM * 4 floats each)
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1);
            int bk = idx / BM;
            int mg = m0 + rm;
            float xd = 0.0f, xs = 0.0f;
            if (mg < M) {
                const BlockQ8_1* xb = &X[(size_t)mg * nb + b0 + bk];
                xd = __ldg(&xb->d);
                xs = __ldg(&xb->s);
            }
            smXd[(buf * BK_BLKS + bk) * BM + rm] = xd;
            smXs[(buf * BK_BLKS + bk) * BM + rm] = xs;
        }
        cp_async_commit();
    };

    float acc[NTILES_W][MTILES_W][4] = {};

    load_x(0, 0);
    cp_async_wait<0>();
    __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);

        int sb = st >> 1;
        int g_base = (st & 1) << 1;

        // Preload headers for the warp's NTILES_W m16-tiles (only once per 128 K!)
        uint4 h0[NTILES_W], h1[NTILES_W];
        float d0[NTILES_W], dm0[NTILES_W], d1[NTILES_W], dm1[NTILES_W];
        #pragma unroll
        for (int ni = 0; ni < NTILES_W; ++ni) {
            int tile = (n0 >> 4) + wx * NTILES_W + ni;
            size_t t_sb = (size_t)tile * nsb + sb;
            h0[ni] = __ldg(&W_hdr[t_sb * 16 + gid]);
            h1[ni] = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
            d0[ni] = fp16_to_f32((uint16_t)(h0[ni].x & 0xffffu));
            dm0[ni] = fp16_to_f32((uint16_t)(h0[ni].x >> 16));
            d1[ni] = fp16_to_f32((uint16_t)(h1[ni].x & 0xffffu));
            dm1[ni] = fp16_to_f32((uint16_t)(h1[ni].x >> 16));
        }

        #pragma unroll
        for (int gg = 0; gg < 2; ++gg) {
            int g = g_base + gg;
            int j_lo = g * 2, j_hi = j_lo + 1;
            int bk_lo = gg * 2, bk_hi = bk_lo + 1;

            // Load W_qs once and reuse across all MTILES_W M-tiles!
            uint4 wq[NTILES_W];
            float d0l[NTILES_W], m0l[NTILES_W], d0h[NTILES_W], m0h[NTILES_W];
            float d1l[NTILES_W], m1l[NTILES_W], d1h[NTILES_W], m1h[NTILES_W];
            #pragma unroll
            for (int ni = 0; ni < NTILES_W; ++ni) {
                int tile = (n0 >> 4) + wx * NTILES_W + ni;
                size_t t_sb = (size_t)tile * nsb + sb;
                wq[ni] = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
                uint8_t sc0l, mn0l, sc0h, mn0h, sc1l, mn1l, sc1h, mn1h;
                get_scale_min_k4(j_lo, (const uint8_t*)&h0[ni] + 4, &sc0l, &mn0l);
                get_scale_min_k4(j_hi, (const uint8_t*)&h0[ni] + 4, &sc0h, &mn0h);
                get_scale_min_k4(j_lo, (const uint8_t*)&h1[ni] + 4, &sc1l, &mn1l);
                get_scale_min_k4(j_hi, (const uint8_t*)&h1[ni] + 4, &sc1h, &mn1h);
                d0l[ni] = d0[ni] * (float)sc0l; m0l[ni] = dm0[ni] * (float)mn0l;
                d0h[ni] = d0[ni] * (float)sc0h; m0h[ni] = dm0[ni] * (float)mn0h;
                d1l[ni] = d1[ni] * (float)sc1l; m1l[ni] = dm1[ni] * (float)mn1l;
                d1h[ni] = d1[ni] * (float)sc1h; m1h[ni] = dm1[ni] * (float)mn1h;
            }

            // Load X fragments + scales from smem ONCE and reuse across all NTILES_W N-tiles!
            uint32_t bl0[MTILES_W], bl1[MTILES_W], bh0[MTILES_W], bh1[MTILES_W];
            float xdl0[MTILES_W], xdl1[MTILES_W], xsl0[MTILES_W], xsl1[MTILES_W];
            float xdh0[MTILES_W], xdh1[MTILES_W], xsh0[MTILES_W], xsh1[MTILES_W];
            #pragma unroll
            for (int mi = 0; mi < MTILES_W; ++mi) {
                int mr_base = wy * (MTILES_W * 8) + mi * 8;
                int mr = mr_base + gid;
                const uint32_t* xp = &smX[(cur * BM + mr) * STRIDE_U32];
                bl0[mi] = xp[bk_lo * 8 + t];
                bl1[mi] = xp[bk_lo * 8 + t + 4];
                bh0[mi] = xp[bk_hi * 8 + t];
                bh1[mi] = xp[bk_hi * 8 + t + 4];
                xdl0[mi] = smXd[(cur * BK_BLKS + bk_lo) * BM + mr_base + col0];
                xdl1[mi] = smXd[(cur * BK_BLKS + bk_lo) * BM + mr_base + col1];
                xsl0[mi] = smXs[(cur * BK_BLKS + bk_lo) * BM + mr_base + col0];
                xsl1[mi] = smXs[(cur * BK_BLKS + bk_lo) * BM + mr_base + col1];
                xdh0[mi] = smXd[(cur * BK_BLKS + bk_hi) * BM + mr_base + col0];
                xdh1[mi] = smXd[(cur * BK_BLKS + bk_hi) * BM + mr_base + col1];
                xsh0[mi] = smXs[(cur * BK_BLKS + bk_hi) * BM + mr_base + col0];
                xsh1[mi] = smXs[(cur * BK_BLKS + bk_hi) * BM + mr_base + col1];
            }

            #pragma unroll
            for (int ni = 0; ni < NTILES_W; ++ni) {
                uint32_t wl0 = wq[ni].x & 0x0f0f0f0fu, wl1 = wq[ni].y & 0x0f0f0f0fu;
                uint32_t wl2 = wq[ni].z & 0x0f0f0f0fu, wl3 = wq[ni].w & 0x0f0f0f0fu;
                uint32_t wh0 = (wq[ni].x >> 4) & 0x0f0f0f0fu, wh1 = (wq[ni].y >> 4) & 0x0f0f0f0fu;
                uint32_t wh2 = (wq[ni].z >> 4) & 0x0f0f0f0fu, wh3 = (wq[ni].w >> 4) & 0x0f0f0f0fu;
                #pragma unroll
                for (int mi = 0; mi < MTILES_W; ++mi) {
                    int dl0, dl1, dl2, dl3, dh0, dh1, dh2, dh3;
                    mma_k32_s8(dl0, dl1, dl2, dl3, wl0, wl1, wl2, wl3, bl0[mi], bl1[mi]);
                    mma_k32_s8(dh0, dh1, dh2, dh3, wh0, wh1, wh2, wh3, bh0[mi], bh1[mi]);
                    acc[ni][mi][0] += (d0l[ni]*xdl0[mi]*(float)dl0 - m0l[ni]*xsl0[mi]) + (d0h[ni]*xdh0[mi]*(float)dh0 - m0h[ni]*xsh0[mi]);
                    acc[ni][mi][1] += (d0l[ni]*xdl1[mi]*(float)dl1 - m0l[ni]*xsl1[mi]) + (d0h[ni]*xdh1[mi]*(float)dh1 - m0h[ni]*xsh1[mi]);
                    acc[ni][mi][2] += (d1l[ni]*xdl0[mi]*(float)dl2 - m1l[ni]*xsl0[mi]) + (d1h[ni]*xdh0[mi]*(float)dh2 - m1h[ni]*xsh0[mi]);
                    acc[ni][mi][3] += (d1l[ni]*xdl1[mi]*(float)dl3 - m1l[ni]*xsl1[mi]) + (d1h[ni]*xdh1[mi]*(float)dh3 - m1h[ni]*xsh1[mi]);
                }
            }
        }

        if (st + 1 < k_stages) {
            cp_async_wait<0>();
            __syncthreads();
        }
    }

    #pragma unroll
    for (int ni = 0; ni < NTILES_W; ++ni) {
        int r0 = n0 + (wx * NTILES_W + ni) * 16 + gid;
        int r1 = r0 + 8;
        if (r0 >= N) continue;
        #pragma unroll
        for (int mi = 0; mi < MTILES_W; ++mi) {
            int mc0 = m0 + wy * (MTILES_W * 8) + mi * 8 + col0;
            int mc1 = mc0 + 1;
            if (mc0 < M) { Y[(size_t)mc0 * N + r0] = acc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = acc[ni][mi][2]; }
            if (mc1 < M) { Y[(size_t)mc1 * N + r0] = acc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = acc[ni][mi][3]; }
        }
    }
}

// Q4_K instantiations
extern "C" __global__ __launch_bounds__(128, 3) void q4k_imma_64x64_w4(
    const uint4* W_qs, const uint4* W_hdr, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q4k_imma_tiled_impl<64, 64, 2, 2, 3, true>(W_qs, W_hdr, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256, 2) void q4k_imma_64x64_w8(
    const uint4* W_qs, const uint4* W_hdr, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q4k_imma_tiled_impl<64, 64, 2, 4, 2, true>(W_qs, W_hdr, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256, 2) void q4k_imma_128x64_w8(
    const uint4* W_qs, const uint4* W_hdr, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q4k_imma_tiled_impl<128, 64, 2, 4, 2, true>(W_qs, W_hdr, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256, 2) void q4k_imma_64x128_w8(
    const uint4* W_qs, const uint4* W_hdr, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q4k_imma_tiled_impl<64, 128, 4, 2, 2, true>(W_qs, W_hdr, X, Y, N, K, M); }

// =========================================================================
// EXACT Q6_K IMMA TILED (USES m16n8k16.s8 — ELIMINATES 50% ZERO-WASTE!)
// =========================================================================
template<int BM, int BN, int WN, int WM>
__device__ __forceinline__ void q6k_imma_tiled_impl(
    const uint4* __restrict__ W_qs,
    const float* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NTILES_W = (BN / 16) / WN;
    constexpr int MTILES_W = (BM / 8) / WM;
    constexpr int STRIDE_U32 = 36;
    constexpr int BK_BLKS = 4;
    const int nb = K >> 5;
    const int k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint32_t* smX = (uint32_t*)dyn;
    float* smXd = (float*)(smX + 2 * BM * STRIDE_U32);

    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS * 4; idx += NTHR) {
            int rm = idx >> 4, c8 = idx & 15, bk = c8 >> 2, q2 = c8 & 3;
            int mg = m0 + rm;
            uint32_t* dst = &smX[(buf * BM + rm) * STRIDE_U32 + bk * 8 + q2 * 2];
            if (mg < M) cp_async_8b(dst, &X[(size_t)mg * nb + b0 + bk].qs[q2 * 2]);
            else *(uint2*)dst = make_uint2(0, 0);
        }
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM, mg = m0 + rm;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = (mg < M) ? __ldg(&X[(size_t)mg * nb + b0 + bk].d) : 0.0f;
        }
        cp_async_commit();
    };

    float acc[NTILES_W][MTILES_W][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS;

        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            int b = b0 + bk;
            uint4 wq[NTILES_W];
            float d0l[NTILES_W], d1l[NTILES_W], d0h[NTILES_W], d1h[NTILES_W];
            #pragma unroll
            for (int ni = 0; ni < NTILES_W; ++ni) {
                int tile = (n0 >> 4) + wx * NTILES_W + ni;
                size_t t_b = (size_t)tile * nb + b;
                wq[ni] = __ldg(&W_qs[t_b * 32 + lane]);
                d0l[ni] = __ldg(&W_d[t_b * 32 + gid]);
                d1l[ni] = __ldg(&W_d[t_b * 32 + gid + 8]);
                d0h[ni] = __ldg(&W_d[t_b * 32 + 16 + gid]);
                d1h[ni] = __ldg(&W_d[t_b * 32 + 24 + gid]);
            }
            uint32_t xb0[MTILES_W], xb1[MTILES_W];
            float xd0[MTILES_W], xd1[MTILES_W];
            #pragma unroll
            for (int mi = 0; mi < MTILES_W; ++mi) {
                int mr_base = wy * (MTILES_W * 8) + mi * 8;
                const uint32_t* xp = &smX[(cur * BM + mr_base + gid) * STRIDE_U32 + bk * 8];
                xb0[mi] = xp[t];
                xb1[mi] = xp[t + 4];
                xd0[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col0];
                xd1[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col1];
            }
            #pragma unroll
            for (int ni = 0; ni < NTILES_W; ++ni) {
                #pragma unroll
                for (int mi = 0; mi < MTILES_W; ++mi) {
                    int l0, l1, l2, l3, h0, h1, h2, h3;
                    mma_k16_s8(l0, l1, l2, l3, wq[ni].x, wq[ni].y, xb0[mi]);
                    mma_k16_s8(h0, h1, h2, h3, wq[ni].z, wq[ni].w, xb1[mi]);
                    acc[ni][mi][0] += xd0[mi] * (d0l[ni] * (float)l0 + d0h[ni] * (float)h0);
                    acc[ni][mi][1] += xd1[mi] * (d0l[ni] * (float)l1 + d0h[ni] * (float)h1);
                    acc[ni][mi][2] += xd0[mi] * (d1l[ni] * (float)l2 + d1h[ni] * (float)h2);
                    acc[ni][mi][3] += xd1[mi] * (d1l[ni] * (float)l3 + d1h[ni] * (float)h3);
                }
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }

    #pragma unroll
    for (int ni = 0; ni < NTILES_W; ++ni) {
        int r0 = n0 + (wx * NTILES_W + ni) * 16 + gid, r1 = r0 + 8;
        if (r0 >= N) continue;
        #pragma unroll
        for (int mi = 0; mi < MTILES_W; ++mi) {
            int mc0 = m0 + wy * (MTILES_W * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            if (mc0 < M) { Y[(size_t)mc0 * N + r0] = acc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = acc[ni][mi][2]; }
            if (mc1 < M) { Y[(size_t)mc1 * N + r0] = acc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = acc[ni][mi][3]; }
        }
    }
}

extern "C" __global__ __launch_bounds__(128, 3) void q6k_imma_64x64_w4(
    const uint4* W_qs, const float* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q6k_imma_tiled_impl<64, 64, 2, 2>(W_qs, W_d, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256, 2) void q6k_imma_128x64_w8(
    const uint4* W_qs, const float* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q6k_imma_tiled_impl<128, 64, 2, 4>(W_qs, W_d, X, Y, N, K, M); }

// =========================================================================
// EXACT Q8_0 IMMA TILED (m16n8k32.s8, ZERO UNPACK, ZERO MIN!)
// =========================================================================
template<int BM, int BN, int WN, int WM>
__device__ __forceinline__ void q80_imma_tiled_impl(
    const uint4* __restrict__ W_qs,
    const uint16_t* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NTILES_W = (BN / 16) / WN;
    constexpr int MTILES_W = (BM / 8) / WM;
    constexpr int STRIDE_U32 = 36;
    constexpr int BK_BLKS = 4;
    const int nb = K >> 5;
    const int k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint32_t* smX = (uint32_t*)dyn;
    float* smXd = (float*)(smX + 2 * BM * STRIDE_U32);

    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS * 4; idx += NTHR) {
            int rm = idx >> 4, c8 = idx & 15, bk = c8 >> 2, q2 = c8 & 3;
            int mg = m0 + rm;
            uint32_t* dst = &smX[(buf * BM + rm) * STRIDE_U32 + bk * 8 + q2 * 2];
            if (mg < M) cp_async_8b(dst, &X[(size_t)mg * nb + b0 + bk].qs[q2 * 2]);
            else *(uint2*)dst = make_uint2(0, 0);
        }
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM, mg = m0 + rm;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = (mg < M) ? __ldg(&X[(size_t)mg * nb + b0 + bk].d) : 0.0f;
        }
        cp_async_commit();
    };

    float acc[NTILES_W][MTILES_W][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS;

        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            int b = b0 + bk;
            uint4 wq[NTILES_W];
            float dw0[NTILES_W], dw1[NTILES_W];
            #pragma unroll
            for (int ni = 0; ni < NTILES_W; ++ni) {
                int tile = (n0 >> 4) + wx * NTILES_W + ni;
                size_t t_b = (size_t)tile * nb + b;
                wq[ni] = __ldg(&W_qs[t_b * 32 + lane]);
                dw0[ni] = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid]));
                dw1[ni] = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid + 8]));
            }
            uint32_t xb0[MTILES_W], xb1[MTILES_W];
            float xd0[MTILES_W], xd1[MTILES_W];
            #pragma unroll
            for (int mi = 0; mi < MTILES_W; ++mi) {
                int mr_base = wy * (MTILES_W * 8) + mi * 8;
                const uint32_t* xp = &smX[(cur * BM + mr_base + gid) * STRIDE_U32 + bk * 8];
                xb0[mi] = xp[t]; xb1[mi] = xp[t + 4];
                xd0[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col0];
                xd1[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col1];
            }
            #pragma unroll
            for (int ni = 0; ni < NTILES_W; ++ni) {
                #pragma unroll
                for (int mi = 0; mi < MTILES_W; ++mi) {
                    int d0, d1, d2, d3;
                    mma_k32_s8(d0, d1, d2, d3, wq[ni].x, wq[ni].y, wq[ni].z, wq[ni].w, xb0[mi], xb1[mi]);
                    acc[ni][mi][0] += dw0[ni] * xd0[mi] * (float)d0;
                    acc[ni][mi][1] += dw0[ni] * xd1[mi] * (float)d1;
                    acc[ni][mi][2] += dw1[ni] * xd0[mi] * (float)d2;
                    acc[ni][mi][3] += dw1[ni] * xd1[mi] * (float)d3;
                }
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }

    #pragma unroll
    for (int ni = 0; ni < NTILES_W; ++ni) {
        int r0 = n0 + (wx * NTILES_W + ni) * 16 + gid, r1 = r0 + 8;
        if (r0 >= N) continue;
        #pragma unroll
        for (int mi = 0; mi < MTILES_W; ++mi) {
            int mc0 = m0 + wy * (MTILES_W * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            if (mc0 < M) { Y[(size_t)mc0 * N + r0] = acc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = acc[ni][mi][2]; }
            if (mc1 < M) { Y[(size_t)mc1 * N + r0] = acc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = acc[ni][mi][3]; }
        }
    }
}

extern "C" __global__ __launch_bounds__(128, 3) void q80_imma_64x64_w4(
    const uint4* W_qs, const uint16_t* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q80_imma_tiled_impl<64, 64, 2, 2>(W_qs, W_d, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256, 2) void q80_imma_128x64_w8(
    const uint4* W_qs, const uint16_t* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { q80_imma_tiled_impl<128, 64, 2, 4>(W_qs, W_d, X, Y, N, K, M); }
"#;

fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4];
    ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn max_diff(a: &[f32], b: &[f32]) -> (f32, f64) {
    let (mut ma, mut a2, mut d2) = (0.0f32, 0.0f64, 0.0f64);
    for (&x, &y) in a.iter().zip(b.iter()) {
        let d = (x - y).abs();
        if d > ma { ma = d; }
        a2 += (x as f64) * (x as f64);
        d2 += (d as f64) * (d as f64);
    }
    (ma, d2.sqrt() / a2.sqrt().max(1e-30))
}

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(EXACT_IMMA_CU, "exact_imma.cu", &arch)?;

    let f_q4_64x64_w4  = eng.ctx.get_fn(m_mod, "q4k_imma_64x64_w4")?;
    let f_q4_64x64_w8  = eng.ctx.get_fn(m_mod, "q4k_imma_64x64_w8")?;
    let f_q4_128x64_w8 = eng.ctx.get_fn(m_mod, "q4k_imma_128x64_w8")?;
    let f_q4_64x128_w8 = eng.ctx.get_fn(m_mod, "q4k_imma_64x128_w8")?;
    let f_q6_64x64_w4  = eng.ctx.get_fn(m_mod, "q6k_imma_64x64_w4")?;
    let f_q6_128x64_w8 = eng.ctx.get_fn(m_mod, "q6k_imma_128x64_w8")?;
    let f_q8_64x64_w4  = eng.ctx.get_fn(m_mod, "q80_imma_64x64_w4")?;
    let f_q8_128x64_w8 = eng.ctx.get_fn(m_mod, "q80_imma_128x64_w8")?;

    let sm_q4_64  = (2 * 64 * 36 * 4 + 2 * 4 * 64 * 4 * 2) as u32;  // 22528 B
    let sm_q4_128 = (2 * 128 * 36 * 4 + 2 * 4 * 128 * 4 * 2) as u32;// 45056 B
    let sm_q6_64  = (2 * 64 * 36 * 4 + 2 * 4 * 64 * 4) as u32;      // 20480 B
    let sm_q6_128 = (2 * 128 * 36 * 4 + 2 * 4 * 128 * 4) as u32;    // 40960 B
    eng.ctx.set_max_dynamic_smem(f_q4_64x64_w4,  sm_q4_64 as i32)?;
    eng.ctx.set_max_dynamic_smem(f_q4_64x64_w8,  sm_q4_64 as i32)?;
    eng.ctx.set_max_dynamic_smem(f_q4_128x64_w8, sm_q4_128 as i32)?;
    eng.ctx.set_max_dynamic_smem(f_q4_64x128_w8, sm_q4_64 as i32)?;
    eng.ctx.set_max_dynamic_smem(f_q6_64x64_w4,  sm_q6_64 as i32)?;
    eng.ctx.set_max_dynamic_smem(f_q6_128x64_w8, sm_q6_128 as i32)?;
    eng.ctx.set_max_dynamic_smem(f_q8_64x64_w4,  sm_q6_64 as i32)?;
    eng.ctx.set_max_dynamic_smem(f_q8_128x64_w8, sm_q6_128 as i32)?;

    let ev_s = eng.ctx.create_event()?; let ev_e = eng.ctx.create_event()?;
    let bench = |name: &str, f_ref: CuFunction, f_cand: CuFunction, qt: &spark_cuda::model::QuantTensor, dx: u64, dref: u64, dgot: u64, bm: usize, bn: usize, thr: u32, sm: u32, m: usize| -> Result<f64, String> {
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let g_ref = ((m as u32).div_ceil(32), (qt.n_out / 16) as u32, 1);
        let g_new = ((qt.n_out as u32).div_ceil(bn as u32), (m as u32).div_ceil(bm as u32), 1);
        eng.ctx.launch(f_ref, g_ref, (128, 1, 1), 0, &mut [
            (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
            (&dx as *const u64) as *mut c_void, (&dref as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.launch(f_cand, g_new, (thr, 1, 1), sm, &mut [
            (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
            (&dx as *const u64) as *mut c_void, (&dgot as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.sync()?;
        let r = read_f32(&eng.ctx, dref, m * qt.n_out)?;
        let g = read_f32(&eng.ctx, dgot, m * qt.n_out)?;
        let (ma, rl2) = max_diff(&r, &g);

        let iters = 30;
        for _ in 0..5 {
            eng.ctx.launch(f_cand, g_new, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&dx as *const u64) as *mut c_void, (&dgot as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?;
        eng.ctx.record_event(ev_s)?;
        for _ in 0..iters {
            eng.ctx.launch(f_cand, g_new, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&dx as *const u64) as *mut c_void, (&dgot as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / iters as f64;
        let ops = 2.0 * (m as f64) * (qt.n_out as f64) * (qt.k_in as f64);
        println!("  {name:30}: {ms:.4} ms | {:5.1} TOPS | max_abs={ma:.3e} rel_l2={rl2:.3e}", ops / (ms * 1e9));
        Ok(ms)
    };

    // Prepare random real-ish Q8_1 inputs via Spark norm+quant on 256 real tokens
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
    let d_ref = eng.ctx.alloc(m * FFN * 4)?;
    let d_got = eng.ctx.alloc(m * FFN * 4)?;
    let d_xq8_f = eng.ctx.alloc(m * (FFN / 32) * 40)?;
    eng.clear_kv()?; eng.set_pos(0)?;
    eng.forward_prefill_with_loras(&ids, 0, false, true, &[])?;
    eng.ctx.sync()?;

    println!("=== Single-Matrix Exact IMMA Microbenchmarks (M=256, real Spark weights) ===");
    let time_prod = |name: &str, f_ref: CuFunction, qt: &spark_cuda::model::QuantTensor, dx: u64| -> Result<(), String> {
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let g = ((m as u32).div_ceil(32), (qt.n_out / 16) as u32, 1);
        for _ in 0..5 {
            eng.ctx.launch(f_ref, g, (128, 1, 1), 0, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&dx as *const u64) as *mut c_void, (&d_ref as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?;
        eng.ctx.record_event(ev_s)?;
        for _ in 0..30 {
            eng.ctx.launch(f_ref, g, (128, 1, 1), 0, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&dx as *const u64) as *mut c_void, (&d_ref as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 30.0;
        let ops = 2.0 * (m as f64) * (qt.n_out as f64) * (qt.k_in as f64);
        println!("  {name:30}: {ms:.4} ms | {:5.1} TOPS (prod untiled)", ops / (ms * 1e9));
        Ok(())
    };

    // 1. Q4_K ffn_gate [10240, 2560]
    let q4_fg = &eng.layers[0].ffn_gate;
    println!("\n[Q4_K ffn_gate N=10240 K=2560]");
    time_prod("prod q4k_batch_mma", eng.k.q4k_batch_mma, q4_fg, eng.d_p_xq8)?;
    bench("q4k_imma_64x64_w4",  eng.k.q4k_batch_mma, f_q4_64x64_w4,  q4_fg, eng.d_p_xq8, d_ref, d_got, 64, 64, 128, sm_q4_64, m)?;
    bench("q4k_imma_64x64_w8",  eng.k.q4k_batch_mma, f_q4_64x64_w8,  q4_fg, eng.d_p_xq8, d_ref, d_got, 64, 64, 256, sm_q4_64, m)?;
    bench("q4k_imma_128x64_w8", eng.k.q4k_batch_mma, f_q4_128x64_w8, q4_fg, eng.d_p_xq8, d_ref, d_got, 128, 64, 256, sm_q4_128, m)?;
    bench("q4k_imma_64x128_w8", eng.k.q4k_batch_mma, f_q4_64x128_w8, q4_fg, eng.d_p_xq8, d_ref, d_got, 64, 128, 256, sm_q4_64, m)?;

    // 2. Q6_K ffn_down [2560, 10240]
    let q6_fd = &eng.layers[0].ffn_down;
    println!("\n[Q6_K ffn_down N=2560 K=10240]");
    time_prod("prod q6k_batch_mma", eng.k.q6k_batch_mma, q6_fd, eng.d_p_fq8)?;
    bench("q6k_imma_64x64_w4 (k16!)",  eng.k.q6k_batch_mma, f_q6_64x64_w4,  q6_fd, eng.d_p_fq8, d_ref, d_got, 64, 64, 128, sm_q6_64, m)?;
    bench("q6k_imma_128x64_w8 (k16!)", eng.k.q6k_batch_mma, f_q6_128x64_w8, q6_fd, eng.d_p_fq8, d_ref, d_got, 128, 64, 256, sm_q6_128, m)?;

    // 3. Q8_0 attn_out [2560, 4096]
    let q8_ao = &eng.layers[0].attn_out;
    println!("\n[Q8_0 attn_out N=2560 K=4096]");
    time_prod("prod q80_batch_mma", eng.k.q80_batch_mma, q8_ao, eng.d_p_ao_q8)?;
    bench("q80_imma_64x64_w4",  eng.k.q80_batch_mma, f_q8_64x64_w4,  q8_ao, eng.d_p_ao_q8, d_ref, d_got, 64, 64, 128, sm_q6_64, m)?;
    bench("q80_imma_128x64_w8", eng.k.q80_batch_mma, f_q8_128x64_w8, q8_ao, eng.d_p_ao_q8, d_ref, d_got, 128, 64, 256, sm_q6_128, m)?;

    // 4. Full 36-layer end-to-end pp256 comparison (prod vs exact tiled IMMA)
    let d_all_h = eng.ctx.alloc(m * H * 4)?;
    let d_all_xq8 = eng.ctx.alloc(m * (H / 32) * 40)?;
    let d_logits_ref = eng.ctx.alloc(m * VOCAB * 4)?;
    let d_logits_new = eng.ctx.alloc(m * VOCAB * 4)?;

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
        let launch_gemm = |qt: &spark_cuda::model::QuantTensor, dx: u64, dy: u64| -> Result<(), String> {
            let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
            if !use_new {
                let kf = match qt.ggml_type { GgmlType::Q4K => eng.k.q4k_batch_mma, GgmlType::Q6K => eng.k.q6k_batch_mma, _ => eng.k.q80_batch_mma };
                return eng.ctx.launch(kf, ((m as u32).div_ceil(32), (qt.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                    (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ]);
            }
            let (kf, bm, bn, thr, sm) = match qt.ggml_type {
                GgmlType::Q4K => if qt.n_out >= 6144 { (f_q4_64x64_w4, 64u32, 64u32, 128u32, sm_q4_64) } else { (f_q4_64x64_w4, 64, 64, 128, sm_q4_64) },
                GgmlType::Q6K => (f_q6_64x64_w4, 64, 64, 128, sm_q6_64),
                _             => (f_q8_64x64_w4, 64, 64, 128, sm_q6_64),
            };
            eng.ctx.launch(kf, ((qt.n_out as u32).div_ceil(bn), (m as u32).div_ceil(bm), 1), (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])
        };
        let mut prev_res: u64 = 0;
        for lw in &eng.layers {
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            launch_gemm(&lw.attn_qkv, eng.d_p_xq8, eng.d_p_qkv)?;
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
            launch_gemm(&lw.attn_out, eng.d_p_ao_q8, eng.d_p_ao)?;
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            launch_gemm(&lw.ffn_gate, eng.d_p_xq8, eng.d_p_fg)?;
            launch_gemm(&lw.ffn_up, eng.d_p_xq8, eng.d_p_fu)?;
            eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                (&eng.d_p_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            launch_gemm(&lw.ffn_down, eng.d_p_fq8, eng.d_p_fd)?;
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
    for _ in 0..2 { run_36(false, d_logits_ref, false)?; }
    eng.ctx.sync()?;
    eng.ctx.record_event(ev_s)?;
    for _ in 0..10 { run_36(false, d_logits_ref, false)?; }
    eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
    let ms_prod = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;

    for _ in 0..2 { run_36(true, d_logits_new, false)?; }
    eng.ctx.sync()?;
    eng.ctx.record_event(ev_s)?;
    for _ in 0..10 { run_36(true, d_logits_new, false)?; }
    eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
    let ms_new = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;

    println!("  PROD  gemm_batch_mma (Q4K/Q6K/Q80): {ms_prod:.2} ms | {:.1} t/s", 256.0 / (ms_prod / 1000.0));
    println!("  EXACT tiled 64x64 w4 IMMA         : {ms_new:.2} ms | {:.1} t/s  (speedup = {:.2}x!)", 256.0 / (ms_new / 1000.0), ms_prod / ms_new);

    // Exact 255-position logit parity check
    run_36(false, d_logits_ref, true)?;
    run_36(true, d_logits_new, true)?;
    eng.ctx.sync()?;
    let lr = read_f32(&eng.ctx, d_logits_ref, m * VOCAB)?;
    let ln = read_f32(&eng.ctx, d_logits_new, m * VOCAB)?;
    let (ma, rl2) = max_diff(&lr, &ln);
    let (mut nll_r, mut nll_n, mut agree) = (0.0f64, 0.0f64, 0usize);
    for p in 0..(m - 1) {
        let rr = &lr[p*VOCAB..(p+1)*VOCAB]; let nn = &ln[p*VOCAB..(p+1)*VOCAB];
        let (mut mr, mut mn, mut ar, mut an) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0, 0);
        for i in 0..VOCAB { if rr[i] > mr { mr = rr[i]; ar = i; } if nn[i] > mn { mn = nn[i]; an = i; } }
        if ar == an { agree += 1; }
        let zr = rr.iter().map(|&v| ((v - mr) as f64).exp()).sum::<f64>().ln();
        let zn = nn.iter().map(|&v| ((v - mn) as f64).exp()).sum::<f64>().ln();
        nll_r += -((rr[ids[p+1] as usize] - mr) as f64 - zr);
        nll_n += -((nn[ids[p+1] as usize] - mn) as f64 - zn);
    }
    println!("  PARITY (all 255 pos): max_abs={ma:.3e} rel_l2={rl2:.3e} top1={agree}/255 | PPL prod={:.3} vs new={:.3}",
             (nll_r / 255.0).exp(), (nll_n / 255.0).exp());

    eng.ctx.free(d_ref); eng.ctx.free(d_got); eng.ctx.free(d_xq8_f);
    eng.ctx.free(d_all_h); eng.ctx.free(d_all_xq8); eng.ctx.free(d_logits_ref); eng.ctx.free(d_logits_new);
    eng.ctx.destroy_event(ev_s); eng.ctx.destroy_event(ev_e);
    Ok(())
}
