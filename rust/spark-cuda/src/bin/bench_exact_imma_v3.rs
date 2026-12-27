use std::ffi::c_void;

use spark_cuda::cuda::CuFunction;
use spark_cuda::model::{FFN, H, SparkTargetEngine};

const EXACT_V3_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

// Convert AoS BlockQ8_1 [M, K/32] -> SoA (16B-aligned X_q [M, K], X_d [K/32, M], X_s [K/32, M])
// Note: K/32 * M layout for d/s makes CTA reads of BM contiguous floats 100% coalesced!
extern "C" __global__ void q81_aos_to_soa(
    const BlockQ8_1* __restrict__ X,
    uint4* __restrict__ X_q, // [M, K/16]
    float* __restrict__ X_d, // [K/32, M]
    float* __restrict__ X_s, // [K/32, M]
    int K, int M
) {
    int nb = K >> 5;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb;
    const BlockQ8_1* xb = &X[idx];
    uint4 lo = make_uint4(xb->qs[0], xb->qs[1], xb->qs[2], xb->qs[3]);
    uint4 hi = make_uint4(xb->qs[4], xb->qs[5], xb->qs[6], xb->qs[7]);
    X_q[((size_t)m * nb + b) * 2 + 0] = lo;
    X_q[((size_t)m * nb + b) * 2 + 1] = hi;
    X_d[(size_t)b * M + m] = xb->d;
    X_s[(size_t)b * M + m] = xb->s;
}

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ void decode_k4_pair(int g, uint32_t w1, uint32_t w2, uint32_t w3,
    int& sc_l, int& mn_l, int& sc_h, int& mn_h) {
    // Bytes 0..11 packed in w1,w2,w3 (h0.y, h0.z, h0.w)
    if (g < 2) {
        int s0 = (g == 0) ? (w1 & 0xFFu) : ((w1 >> 16) & 0xFFu);
        int s1 = (g == 0) ? ((w1 >> 8) & 0xFFu) : ((w1 >> 24) & 0xFFu);
        int m0 = (g == 0) ? (w2 & 0xFFu) : ((w2 >> 16) & 0xFFu);
        int m1 = (g == 0) ? ((w2 >> 8) & 0xFFu) : ((w2 >> 24) & 0xFFu);
        sc_l = s0 & 63; mn_l = m0 & 63;
        sc_h = s1 & 63; mn_h = m1 & 63;
    } else {
        int sh = (g == 2) ? 0 : 16;
        int d_lo = (w3 >> sh) & 0xFFu;
        int d_hi = (w3 >> (sh + 8)) & 0xFFu;
        int hi_s = (w1 >> sh);
        int hi_m = (w2 >> sh);
        sc_l = (d_lo & 0x0F) | (((hi_s >> 6) & 3) << 4);
        mn_l = (d_lo >> 4)   | (((hi_m >> 6) & 3) << 4);
        sc_h = (d_hi & 0x0F) | (((hi_s >> 14) & 3) << 4);
        mn_h = (d_hi >> 4)   | (((hi_m >> 14) & 3) << 4);
    }
}
__device__ __forceinline__ void mma_k32_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%10,%11,%12,%13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0), "r"(0), "r"(0), "r"(0)
    );
}
__device__ __forceinline__ void mma_k32_s8_acc(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1, int c0, int c1, int c2, int c3
) {
    asm(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%10,%11,%12,%13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(c0), "r"(c1), "r"(c2), "r"(c3)
    );
}
__device__ __forceinline__ void mma_k16_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t b0
) {
    asm(
        "mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5}, {%6}, {%7,%8,%9,%10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0), "r"(0), "r"(0), "r"(0), "r"(0)
    );
}
__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// =========================================================================
// SoA Q4_K IMMA V3: 16B cp.async.cg + software-pipelined W + unblocked MMA!
//   STAGE: 0=IMMA-only, 1=+cp.async X(16B), 2=+load W, 3=FULL
//   DUAL_OUT: when true, treats grid N as [0..N) -> W_qs/W_hdr and [N..2N) -> W2_qs/W2_hdr (ffn_gate+up!)
//   No extra X reads if warp computes BOTH gate & up! (Separate template q4k_gu_fused below!)
// =========================================================================
template<int BM, int BN, int WN, int WM, int BK_BLKS, int STAGE, bool PREFETCH_W, bool SWIZZLE_X>
__device__ __forceinline__ void q4k_soa_impl(
    const uint4* __restrict__ W_qs, const uint4* __restrict__ W_hdr,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d, const float* __restrict__ X_s,
    float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NT = (BN / 16) / WN;
    constexpr int MT = (BM / 8) / WM;
    constexpr int ROW_U4 = BK_BLKS * 2;
    constexpr int STRIDE_U4 = SWIZZLE_X ? ROW_U4 : (ROW_U4 + 1); // +16B pad or XOR swizzle!
    constexpr int STRIDE_U32 = STRIDE_U4 * 4;
    const int nsb = K >> 8, nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn;                                     // [2][BM][STRIDE_U4]
    uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + 2 * BM * STRIDE_U4);             // [2][BK_BLKS][BM]
    float* smXs = smXd + 2 * BK_BLKS * BM;

    auto x_col = [&](int r, int c4) -> int { return SWIZZLE_X ? (c4 ^ (r & (ROW_U4 - 1))) : c4; };

    auto load_x = [&](int st, int buf) {
        if constexpr (STAGE >= 1) {
            int b0 = st * BK_BLKS;
            #pragma unroll
            for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
                int c4 = idx & (ROW_U4 - 1), rm = idx / ROW_U4;
                cp_async_16b(&smX4[(buf * BM + rm) * STRIDE_U4 + x_col(rm, c4)],
                             &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]);
            }
            if constexpr (STAGE >= 3) {
                #pragma unroll
                for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
                    int rm = idx & (BM - 1), bk = idx / BM;
                    cp_async_16b_dummy:;
                    smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]);
                    smXs[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_s[(size_t)(b0 + bk) * M + m0 + rm]);
                }
            }
            cp_async_commit();
        }
    };

    float acc[NT][MT][4] = {};
    int iacc[NT][MT][4] = {};
    if constexpr (STAGE >= 1) { load_x(0, 0); cp_async_wait<0>(); __syncthreads(); }

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if constexpr (STAGE >= 1) { if (st + 1 < k_stages) load_x(st + 1, nxt); }
        int b0 = st * BK_BLKS, sb = b0 >> 3;

        // Preload W_hdr for all NT tiles once per stage (only 1 load per 128/64 K!)
        uint4 h0[NT], h1[NT];
        float d0b[NT], dm0b[NT], d1b[NT], dm1b[NT];
        if constexpr (STAGE >= 2) {
            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                int tile = (n0 >> 4) + wx * NT + ni;
                size_t t_sb = (size_t)tile * nsb + sb;
                h0[ni] = __ldg(&W_hdr[t_sb * 16 + gid]);
                h1[ni] = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
                if constexpr (STAGE >= 3) {
                    d0b[ni] = fp16_to_f32((uint16_t)(h0[ni].x & 0xffffu));
                    dm0b[ni] = fp16_to_f32((uint16_t)(h0[ni].x >> 16));
                    d1b[ni] = fp16_to_f32((uint16_t)(h1[ni].x & 0xffffu));
                    dm1b[ni] = fp16_to_f32((uint16_t)(h1[ni].x >> 16));
                }
            }
        }

        // Prefetch W_qs for gp=0..BK_BLKS/2-1 upfront when PREFETCH_W
        uint4 wq_buf[BK_BLKS / 2][NT];
        if constexpr (STAGE >= 2 && PREFETCH_W) {
            #pragma unroll
            for (int gp = 0; gp < BK_BLKS / 2; ++gp) {
                int g = ((b0 + gp * 2) & 7) >> 1;
                #pragma unroll
                for (int ni = 0; ni < NT; ++ni) {
                    int tile = (n0 >> 4) + wx * NT + ni;
                    wq_buf[gp][ni] = __ldg(&W_qs[(((size_t)tile * nsb + sb) * 4 + g) * 32 + lane]);
                }
            }
        }

        #pragma unroll
        for (int gp = 0; gp < BK_BLKS / 2; ++gp) {
            int bk_l = gp * 2, bk_h = bk_l + 1;
            int g = ((b0 + bk_l) & 7) >> 1;

            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                uint4 wq;
                if constexpr (STAGE >= 2) {
                    if constexpr (PREFETCH_W) wq = wq_buf[gp][ni];
                    else {
                        int tile = (n0 >> 4) + wx * NT + ni;
                        wq = __ldg(&W_qs[(((size_t)tile * nsb + sb) * 4 + g) * 32 + lane]);
                    }
                } else {
                    wq = make_uint4(st, gp, lane, ni);
                }

                int s0l, m0l, s0h, m0h, s1l, m1l, s1h, m1h;
                float d0l, mw0l, d0h, mw0h, d1l, mw1l, d1h, mw1h;
                if constexpr (STAGE >= 3) {
                    decode_k4_pair(g, h0[ni].y, h0[ni].z, h0[ni].w, s0l, m0l, s0h, m0h);
                    decode_k4_pair(g, h1[ni].y, h1[ni].z, h1[ni].w, s1l, m1l, s1h, m1h);
                    d0l = d0b[ni]*(float)s0l; mw0l = dm0b[ni]*(float)m0l;
                    d0h = d0b[ni]*(float)s0h; mw0h = dm0b[ni]*(float)m0h;
                    d1l = d1b[ni]*(float)s1l; mw1l = dm1b[ni]*(float)m1l;
                    d1h = d1b[ni]*(float)s1h; mw1h = dm1b[ni]*(float)m1h;
                }

                // Issue ALL MT LO+HI IMMAs back-to-back first, then scale+FFMA!
                uint32_t wl0 = wq.x & 0x0f0f0f0fu, wl1 = wq.y & 0x0f0f0f0fu;
                uint32_t wl2 = wq.z & 0x0f0f0f0fu, wl3 = wq.w & 0x0f0f0f0fu;
                uint32_t wh0 = (wq.x >> 4) & 0x0f0f0f0fu, wh1 = (wq.y >> 4) & 0x0f0f0f0fu;
                uint32_t wh2 = (wq.z >> 4) & 0x0f0f0f0fu, wh3 = (wq.w >> 4) & 0x0f0f0f0fu;

                int dl[MT][4], dh[MT][4];
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int mr = wy * (MT * 8) + mi * 8 + gid;
                    const uint32_t* rowp = &smX[(cur * BM + mr) * STRIDE_U32];
                    uint32_t b0l = rowp[x_col(mr, bk_l * 2 + 0) * 4 + t];
                    uint32_t b1l = rowp[x_col(mr, bk_l * 2 + 1) * 4 + t];
                    uint32_t b0h = rowp[x_col(mr, bk_h * 2 + 0) * 4 + t];
                    uint32_t b1h = rowp[x_col(mr, bk_h * 2 + 1) * 4 + t];
                    if constexpr (STAGE < 3) {
                        mma_k32_s8_acc(iacc[ni][mi][0], iacc[ni][mi][1], iacc[ni][mi][2], iacc[ni][mi][3],
                                       wl0, wl1, wl2, wl3, b0l, b1l, iacc[ni][mi][0], iacc[ni][mi][1], iacc[ni][mi][2], iacc[ni][mi][3]);
                        mma_k32_s8_acc(iacc[ni][mi][0], iacc[ni][mi][1], iacc[ni][mi][2], iacc[ni][mi][3],
                                       wh0, wh1, wh2, wh3, b0h, b1h, iacc[ni][mi][0], iacc[ni][mi][1], iacc[ni][mi][2], iacc[ni][mi][3]);
                    } else {
                        mma_k32_s8(dl[mi][0], dl[mi][1], dl[mi][2], dl[mi][3], wl0, wl1, wl2, wl3, b0l, b1l);
                        mma_k32_s8(dh[mi][0], dh[mi][1], dh[mi][2], dh[mi][3], wh0, wh1, wh2, wh3, b0h, b1h);
                    }
                }
                if constexpr (STAGE >= 3) {
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mr_base = wy * (MT * 8) + mi * 8;
                        float xdl0 = smXd[(cur * BK_BLKS + bk_l) * BM + mr_base + col0];
                        float xdl1 = smXd[(cur * BK_BLKS + bk_l) * BM + mr_base + col1];
                        float xsl0 = smXs[(cur * BK_BLKS + bk_l) * BM + mr_base + col0];
                        float xsl1 = smXs[(cur * BK_BLKS + bk_l) * BM + mr_base + col1];
                        float xdh0 = smXd[(cur * BK_BLKS + bk_h) * BM + mr_base + col0];
                        float xdh1 = smXd[(cur * BK_BLKS + bk_h) * BM + mr_base + col1];
                        float xsh0 = smXs[(cur * BK_BLKS + bk_h) * BM + mr_base + col0];
                        float xsh1 = smXs[(cur * BK_BLKS + bk_h) * BM + mr_base + col1];
                        acc[ni][mi][0] = fmaf(d0l*xdl0, (float)dl[mi][0], fmaf(-mw0l, xsl0, fmaf(d0h*xdh0, (float)dh[mi][0], fmaf(-mw0h, xsh0, acc[ni][mi][0]))));
                        acc[ni][mi][1] = fmaf(d0l*xdl1, (float)dl[mi][1], fmaf(-mw0l, xsl1, fmaf(d0h*xdh1, (float)dh[mi][1], fmaf(-mw0h, xsh1, acc[ni][mi][1]))));
                        acc[ni][mi][2] = fmaf(d1l*xdl0, (float)dl[mi][2], fmaf(-mw1l, xsl0, fmaf(d1h*xdh0, (float)dh[mi][2], fmaf(-mw1h, xsh0, acc[ni][mi][2]))));
                        acc[ni][mi][3] = fmaf(d1l*xdl1, (float)dl[mi][3], fmaf(-mw1l, xsl1, fmaf(d1h*xdh1, (float)dh[mi][3], fmaf(-mw1h, xsh1, acc[ni][mi][3]))));
                    }
                }
            }
        }
        if constexpr (STAGE >= 1) { if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); } }
    }

    #pragma unroll
    for (int ni = 0; ni < NT; ++ni) {
        int r0 = n0 + (wx * NT + ni) * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            if constexpr (STAGE < 3) {
                Y[(size_t)mc0 * N + r0] = (float)iacc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = (float)iacc[ni][mi][2];
                Y[(size_t)mc1 * N + r0] = (float)iacc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = (float)iacc[ni][mi][3];
            } else {
                Y[(size_t)mc0 * N + r0] = acc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = acc[ni][mi][2];
                Y[(size_t)mc1 * N + r0] = acc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = acc[ni][mi][3];
            }
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 3) void q4k_wf_s0(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,4,0,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_wf_s1(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,4,1,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_wf_s2(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,4,2,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_wf_s3(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,4,3,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_soa_pf_64x64_w42(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,4,3,true,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_soa_sw_64x64_w42(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,4,3,true,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_soa_128x64_lb2(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<128,64,2,4,4,3,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_soa_64x128_lb2(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,128,4,2,4,3,false,true>(a,b,xq,xd,xs,y,N,K,M); }
// ALSO: BM=64, BN=64, WN=4, WM=2 WITH NO min-reg crunch (lb2!), and BM=128, BN=64, WN=4, WM=2 (NT=1, MT=8?!)!
extern "C" __global__ __launch_bounds__(256, 2) void q4k_soa_64x64_lb2(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,4,3,true,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_soa_128x64_nt1(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<128,64,4,2,4,3,true,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q4k_soa_64x64_bk2(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,2,2,3,false,true>(a,b,xq,xd,xs,y,N,K,M); }
// ALSO: BM=128, BN=128? 512 thr (WN=8, WM=2 -> NT=1, MT=8)? Try BM=64, BN=128, WN=8, WM=1 (NT=1, MT=8)!
extern "C" __global__ __launch_bounds__(256, 2) void q4k_soa_64x128_nt1(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,128,8,1,4,3,true,true>(a,b,xq,xd,xs,y,N,K,M); }
// ALSO: BM=32, BN=128, WN=4, WM=1 (128 thr -> NT=2, MT=4)? NO, try BM=64, BN=64, WN=2, WM=4? No, WN=4, WM=1 (128 thr, NT=1, MT=8)!
extern "C" __global__ __launch_bounds__(128, 4) void q4k_soa_64x64_w41(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,4,1,4,3,true,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 3) void q4k_soa_64x64_w22(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_soa_impl<64,64,2,2,4,3,true,true>(a,b,xq,xd,xs,y,N,K,M); }
// FUSED Q4_K gate + up (loads X ONCE, computes BOTH gate and up tiles inside the same CTA!)
extern "C" __global__ __launch_bounds__(256, 2) void q4k_gu_fused_64x64(
    const uint4* __restrict__ Wg_qs, const uint4* __restrict__ Wg_hdr,
    const uint4* __restrict__ Wu_qs, const uint4* __restrict__ Wu_hdr,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d, const float* __restrict__ X_s,
    float* __restrict__ Yg, float* __restrict__ Yu, int N, int K, int M
) {
    // 8 warps: WN=4, WM=2 -> each warp handles 1 m16 of GATE + 1 m16 of UP (BN=64 each, shared BM=64 X!)
    constexpr int BM = 64, BN = 64, WN = 4, WM = 2, BK_BLKS = 4, NTHR = 256, MT = 4, ROW_U4 = 8;
    const int nsb = K >> 8, nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + 2 * BM * ROW_U4);
    float* smXs = smXd + 2 * BK_BLKS * BM;
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & (ROW_U4 - 1)); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & 7, rm = idx >> 3;
            cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)],
                         &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]);
            smXs[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_s[(size_t)(b0 + bk) * M + m0 + rm]);
        }
        cp_async_commit();
    };
    float accg[MT][4] = {}, accu[MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();
    int tile = (n0 >> 4) + wx;
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS, sb = b0 >> 3;
        size_t t_sb = (size_t)tile * nsb + sb;
        uint4 hg0 = __ldg(&Wg_hdr[t_sb*16+gid]), hg1 = __ldg(&Wg_hdr[t_sb*16+gid+8]);
        uint4 hu0 = __ldg(&Wu_hdr[t_sb*16+gid]), hu1 = __ldg(&Wu_hdr[t_sb*16+gid+8]);
        float dg0b=fp16_to_f32((uint16_t)hg0.x), dmg0b=fp16_to_f32((uint16_t)(hg0.x>>16));
        float dg1b=fp16_to_f32((uint16_t)hg1.x), dmg1b=fp16_to_f32((uint16_t)(hg1.x>>16));
        float du0b=fp16_to_f32((uint16_t)hu0.x), dmu0b=fp16_to_f32((uint16_t)(hu0.x>>16));
        float du1b=fp16_to_f32((uint16_t)hu1.x), dmu1b=fp16_to_f32((uint16_t)(hu1.x>>16));
        #pragma unroll
        for (int gp = 0; gp < 2; ++gp) {
            int bk_l = gp * 2, bk_h = bk_l + 1;
            int g = ((b0 + bk_l) & 7) >> 1;
            uint4 wg = __ldg(&Wg_qs[(t_sb * 4 + g) * 32 + lane]);
            uint4 wu = __ldg(&Wu_qs[(t_sb * 4 + g) * 32 + lane]);
            uint32_t xb0l[MT], xb1l[MT], xb0h[MT], xb1h[MT];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * 32 + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                xb0l[mi] = rp[x_col(mr, bk_l*2+0)*4+t]; xb1l[mi] = rp[x_col(mr, bk_l*2+1)*4+t];
                xb0h[mi] = rp[x_col(mr, bk_h*2+0)*4+t]; xb1h[mi] = rp[x_col(mr, bk_h*2+1)*4+t];
            }
            // GATE
            {
                int s0l,m0l,s0h,m0h,s1l,m1l,s1h,m1h;
                decode_k4_pair(g, hg0.y,hg0.z,hg0.w, s0l,m0l,s0h,m0h);
                decode_k4_pair(g, hg1.y,hg1.z,hg1.w, s1l,m1l,s1h,m1h);
                float d0l=dg0b*s0l, mw0l=dmg0b*m0l, d0h=dg0b*s0h, mw0h=dmg0b*m0h;
                float d1l=dg1b*s1l, mw1l=dmg1b*m1l, d1h=dg1b*s1h, mw1h=dmg1b*m1h;
                uint32_t wl0=wg.x&0x0f0f0f0fu,wl1=wg.y&0x0f0f0f0fu,wl2=wg.z&0x0f0f0f0fu,wl3=wg.w&0x0f0f0f0fu;
                uint32_t wh0=(wg.x>>4)&0x0f0f0f0fu,wh1=(wg.y>>4)&0x0f0f0f0fu,wh2=(wg.z>>4)&0x0f0f0f0fu,wh3=(wg.w>>4)&0x0f0f0f0fu;
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int dl0,dl1,dl2,dl3,dh0,dh1,dh2,dh3;
                    mma_k32_s8(dl0,dl1,dl2,dl3,wl0,wl1,wl2,wl3,xb0l[mi],xb1l[mi]);
                    mma_k32_s8(dh0,dh1,dh2,dh3,wh0,wh1,wh2,wh3,xb0h[mi],xb1h[mi]);
                    int mb = wy * 32 + mi * 8;
                    float xdl0=smXd[(cur*4+bk_l)*BM+mb+col0], xdl1=smXd[(cur*4+bk_l)*BM+mb+col1];
                    float xsl0=smXs[(cur*4+bk_l)*BM+mb+col0], xsl1=smXs[(cur*4+bk_l)*BM+mb+col1];
                    float xdh0=smXd[(cur*4+bk_h)*BM+mb+col0], xdh1=smXd[(cur*4+bk_h)*BM+mb+col1];
                    float xsh0=smXs[(cur*4+bk_h)*BM+mb+col0], xsh1=smXs[(cur*4+bk_h)*BM+mb+col1];
                    accg[mi][0]=fmaf(d0l*xdl0,(float)dl0,fmaf(-mw0l,xsl0,fmaf(d0h*xdh0,(float)dh0,fmaf(-mw0h,xsh0,accg[mi][0]))));
                    accg[mi][1]=fmaf(d0l*xdl1,(float)dl1,fmaf(-mw0l,xsl1,fmaf(d0h*xdh1,(float)dh1,fmaf(-mw0h,xsh1,accg[mi][1]))));
                    accg[mi][2]=fmaf(d1l*xdl0,(float)dl2,fmaf(-mw1l,xsl0,fmaf(d1h*xdh0,(float)dh2,fmaf(-mw1h,xsh0,accg[mi][2]))));
                    accg[mi][3]=fmaf(d1l*xdl1,(float)dl3,fmaf(-mw1l,xsl1,fmaf(d1h*xdh1,(float)dh3,fmaf(-mw1h,xsh1,accg[mi][3]))));
                }
            }
            // UP
            {
                int s0l,m0l,s0h,m0h,s1l,m1l,s1h,m1h;
                decode_k4_pair(g, hu0.y,hu0.z,hu0.w, s0l,m0l,s0h,m0h);
                decode_k4_pair(g, hu1.y,hu1.z,hu1.w, s1l,m1l,s1h,m1h);
                float d0l=du0b*s0l, mw0l=dmu0b*m0l, d0h=du0b*s0h, mw0h=dmu0b*m0h;
                float d1l=du1b*s1l, mw1l=dmu1b*m1l, d1h=du1b*s1h, mw1h=dmu1b*m1h;
                uint32_t wl0=wu.x&0x0f0f0f0fu,wl1=wu.y&0x0f0f0f0fu,wl2=wu.z&0x0f0f0f0fu,wl3=wu.w&0x0f0f0f0fu;
                uint32_t wh0=(wu.x>>4)&0x0f0f0f0fu,wh1=(wu.y>>4)&0x0f0f0f0fu,wh2=(wu.z>>4)&0x0f0f0f0fu,wh3=(wu.w>>4)&0x0f0f0f0fu;
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int dl0,dl1,dl2,dl3,dh0,dh1,dh2,dh3;
                    mma_k32_s8(dl0,dl1,dl2,dl3,wl0,wl1,wl2,wl3,xb0l[mi],xb1l[mi]);
                    mma_k32_s8(dh0,dh1,dh2,dh3,wh0,wh1,wh2,wh3,xb0h[mi],xb1h[mi]);
                    int mb = wy * 32 + mi * 8;
                    float xdl0=smXd[(cur*4+bk_l)*BM+mb+col0], xdl1=smXd[(cur*4+bk_l)*BM+mb+col1];
                    float xsl0=smXs[(cur*4+bk_l)*BM+mb+col0], xsl1=smXs[(cur*4+bk_l)*BM+mb+col1];
                    float xdh0=smXd[(cur*4+bk_h)*BM+mb+col0], xdh1=smXd[(cur*4+bk_h)*BM+mb+col1];
                    float xsh0=smXs[(cur*4+bk_h)*BM+mb+col0], xsh1=smXs[(cur*4+bk_h)*BM+mb+col1];
                    accu[mi][0]=fmaf(d0l*xdl0,(float)dl0,fmaf(-mw0l,xsl0,fmaf(d0h*xdh0,(float)dh0,fmaf(-mw0h,xsh0,accu[mi][0]))));
                    accu[mi][1]=fmaf(d0l*xdl1,(float)dl1,fmaf(-mw0l,xsl1,fmaf(d0h*xdh1,(float)dh1,fmaf(-mw0h,xsh1,accu[mi][1]))));
                    accu[mi][2]=fmaf(d1l*xdl0,(float)dl2,fmaf(-mw1l,xsl0,fmaf(d1h*xdh0,(float)dh2,fmaf(-mw1h,xsh0,accu[mi][2]))));
                    accu[mi][3]=fmaf(d1l*xdl1,(float)dl3,fmaf(-mw1l,xsl1,fmaf(d1h*xdh1,(float)dh3,fmaf(-mw1h,xsh1,accu[mi][3]))));
                }
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * 32 + mi * 8 + col0, mc1 = mc0 + 1;
        Yg[(size_t)mc0*N+r0]=accg[mi][0]; Yg[(size_t)mc0*N+r1]=accg[mi][2];
        Yg[(size_t)mc1*N+r0]=accg[mi][1]; Yg[(size_t)mc1*N+r1]=accg[mi][3];
        Yu[(size_t)mc0*N+r0]=accu[mi][0]; Yu[(size_t)mc0*N+r1]=accu[mi][2];
        Yu[(size_t)mc1*N+r0]=accu[mi][1]; Yu[(size_t)mc1*N+r1]=accu[mi][3];
    }
}

// SoA Q8_0 (16B cp.async.cg + swizzle!) and SoA Q6_K (16B cp.async.cg + swizzle!)
template<int BM, int BN, int WN, int WM, int BK_BLKS>
__device__ __forceinline__ void q80_soa_impl(
    const uint4* __restrict__ W_qs, const uint16_t* __restrict__ W_d,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32, NT = (BN / 16) / WN, MT = (BM / 8) / WM, ROW_U4 = BK_BLKS * 2;
    const int nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + 2 * BM * ROW_U4);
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
    float acc[NT][MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            int b = b0 + bk;
            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                int tile = (n0 >> 4) + wx * NT + ni;
                size_t t_b = (size_t)tile * nb + b;
                uint4 wq = __ldg(&W_qs[t_b * 32 + lane]);
                float dw0 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid]));
                float dw1 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid + 8]));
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
                    float xd0 = smXd[(cur * BK_BLKS + bk) * BM + mb + col0];
                    float xd1 = smXd[(cur * BK_BLKS + bk) * BM + mb + col1];
                    acc[ni][mi][0] = fmaf(dw0 * xd0, (float)d[mi][0], acc[ni][mi][0]);
                    acc[ni][mi][1] = fmaf(dw0 * xd1, (float)d[mi][1], acc[ni][mi][1]);
                    acc[ni][mi][2] = fmaf(dw1 * xd0, (float)d[mi][2], acc[ni][mi][2]);
                    acc[ni][mi][3] = fmaf(dw1 * xd1, (float)d[mi][3], acc[ni][mi][3]);
                }
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }
    #pragma unroll
    for (int ni = 0; ni < NT; ++ni) {
        int r0 = n0 + (wx * NT + ni) * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            Y[(size_t)mc0*N+r0]=acc[ni][mi][0]; Y[(size_t)mc0*N+r1]=acc[ni][mi][2];
            Y[(size_t)mc1*N+r0]=acc[ni][mi][1]; Y[(size_t)mc1*N+r1]=acc[ni][mi][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(128, 4) void q80_soa_64x64_w4(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_soa_impl<64,64,2,2,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q80_soa_64x64_w42(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_soa_impl<64,64,4,2,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q80_soa_64x128_w42(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_soa_impl<64,128,4,2,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q80_soa_128x64_w24(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_soa_impl<128,64,2,4,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q80_soa_64x64_w41(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_soa_impl<64,64,4,1,4>(a,b,xq,xd,y,N,K,M); }

template<int BM, int BN, int WN, int WM, int BK_BLKS>
__device__ __forceinline__ void q6k_soa_impl(
    const uint4* __restrict__ W_qs, const float* __restrict__ W_d,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32, NT = (BN / 16) / WN, MT = (BM / 8) / WM, ROW_U4 = BK_BLKS * 2;
    const int nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + 2 * BM * ROW_U4);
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
    float acc[NT][MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            int b = b0 + bk;
            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                int tile = (n0 >> 4) + wx * NT + ni;
                size_t t_b = (size_t)tile * nb + b;
                uint4 wq = __ldg(&W_qs[t_b * 32 + lane]);
                float d0l = __ldg(&W_d[t_b*32+gid]), d1l = __ldg(&W_d[t_b*32+gid+8]);
                float d0h = __ldg(&W_d[t_b*32+16+gid]), d1h = __ldg(&W_d[t_b*32+24+gid]);
                int l[MT][4], h[MT][4];
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int mr = wy * (MT * 8) + mi * 8 + gid;
                    const uint32_t* rp = &smX[(cur * BM + mr) * (ROW_U4 * 4)];
                    mma_k16_s8(l[mi][0], l[mi][1], l[mi][2], l[mi][3], wq.x, wq.y, rp[x_col(mr, bk * 2 + 0) * 4 + t]);
                    mma_k16_s8(h[mi][0], h[mi][1], h[mi][2], h[mi][3], wq.z, wq.w, rp[x_col(mr, bk * 2 + 1) * 4 + t]);
                }
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int mb = wy * (MT * 8) + mi * 8;
                    float xd0 = smXd[(cur * BK_BLKS + bk) * BM + mb + col0];
                    float xd1 = smXd[(cur * BK_BLKS + bk) * BM + mb + col1];
                    acc[ni][mi][0] = fmaf(xd0, fmaf(d0l, (float)l[mi][0], d0h * (float)h[mi][0]), acc[ni][mi][0]);
                    acc[ni][mi][1] = fmaf(xd1, fmaf(d0l, (float)l[mi][1], d0h * (float)h[mi][1]), acc[ni][mi][1]);
                    acc[ni][mi][2] = fmaf(xd0, fmaf(d1l, (float)l[mi][2], d1h * (float)h[mi][2]), acc[ni][mi][2]);
                    acc[ni][mi][3] = fmaf(xd1, fmaf(d1l, (float)l[mi][3], d1h * (float)h[mi][3]), acc[ni][mi][3]);
                }
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }
    #pragma unroll
    for (int ni = 0; ni < NT; ++ni) {
        int r0 = n0 + (wx * NT + ni) * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            Y[(size_t)mc0*N+r0]=acc[ni][mi][0]; Y[(size_t)mc0*N+r1]=acc[ni][mi][2];
            Y[(size_t)mc1*N+r0]=acc[ni][mi][1]; Y[(size_t)mc1*N+r1]=acc[ni][mi][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 3) void q6k_soa_64x64_w42(const uint4* a, const float* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_soa_impl<64,64,4,2,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q6k_soa_64x64_w41(const uint4* a, const float* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_soa_impl<64,64,4,1,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q6k_soa_64x64_w4(const uint4* a, const float* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_soa_impl<64,64,2,2,4>(a,b,xq,xd,y,N,K,M); }
"#;

fn sm_soa(bm: usize, bk: usize, swizzle: bool, has_s: bool) -> u32 {
    let row_u4 = bk * 2;
    let st_u4 = if swizzle { row_u4 } else { row_u4 + 1 };
    (2 * bm * st_u4 * 16 + 2 * bk * bm * 4 * (if has_s { 2 } else { 1 })) as u32
}

fn read_f32(ctx: &spark_cuda::cuda::CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn rl2_max(a: &[f32], b: &[f32]) -> (f32, f64) {
    let (mut ma, mut a2, mut d2) = (0.0f32, 0.0f64, 0.0f64);
    for (&x, &y) in a.iter().zip(b.iter()) {
        let d = (x - y).abs(); if d > ma { ma = d; }
        a2 += (x as f64).powi(2); d2 += (d as f64).powi(2);
    }
    (ma, d2.sqrt() / a2.sqrt().max(1e-30))
}

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(EXACT_V3_CU, "exact_v3.cu", &arch)?;
    let f_soa = eng.ctx.get_fn(m_mod, "q81_aos_to_soa")?;

    let m = 256usize;
    let ids: Vec<i32> = (0..m).map(|i| (i * 7 + 3) as i32).collect();
    eng.clear_kv()?; eng.set_pos(0)?;
    eng.forward_prefill_with_loras(&ids, 0, false, true, &[])?;
    eng.ctx.sync()?;

    let d_xq = eng.ctx.alloc(m * FFN)?;
    let d_xd = eng.ctx.alloc(m * (FFN / 32) * 4)?;
    let d_xs = eng.ctx.alloc(m * (FFN / 32) * 4)?;
    let d_ref = eng.ctx.alloc(m * FFN * 4)?;
    let d_ref2 = eng.ctx.alloc(m * FFN * 4)?;
    let d_out = eng.ctx.alloc(m * FFN * 4)?;
    let d_out2 = eng.ctx.alloc(m * FFN * 4)?;

    let to_soa = |dx: u64, k: usize| -> Result<(), String> {
        let (mut ki, mut mi) = (k as i32, m as i32);
        let n = (m * (k / 32)) as u32;
        eng.ctx.launch(f_soa, (n.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&dx as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void,
            (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])
    };

    let ev_s = eng.ctx.create_event()?; let ev_e = eng.ctx.create_event()?;

    // Q4_K ffn_gate reference
    let q4 = &eng.layers[0].ffn_gate;
    let q4u = &eng.layers[0].ffn_up;
    to_soa(eng.d_p_xq8, H)?;
    {
        let (mut ni, mut ki, mut mi) = (q4.n_out as i32, q4.k_in as i32, m as i32);
        let g = ((m as u32).div_ceil(32), (q4.n_out / 16) as u32, 1);
        eng.ctx.launch(eng.k.q4k_batch_mma, g, (128, 1, 1), 0, &mut [
            (&q4.mma_qs as *const u64) as *mut c_void, (&q4.mma_hdr as *const u64) as *mut c_void,
            (&eng.d_p_xq8 as *const u64) as *mut c_void, (&d_ref as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.launch(eng.k.q4k_batch_mma, g, (128, 1, 1), 0, &mut [
            (&q4u.mma_qs as *const u64) as *mut c_void, (&q4u.mma_hdr as *const u64) as *mut c_void,
            (&eng.d_p_xq8 as *const u64) as *mut c_void, (&d_ref2 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])?;
        eng.ctx.sync()?;
    }
    let ref_fg = read_f32(&eng.ctx, d_ref, m * q4.n_out)?;
    let ref_fu = read_f32(&eng.ctx, d_ref2, m * q4u.n_out)?;

    let bench_q4 = |name: &str, sym: &str, bm: usize, bn: usize, thr: u32, bk: usize, sw: bool, chk: bool| -> Result<(), String> {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        let sm = sm_soa(bm, bk, sw, true);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (q4.n_out as i32, q4.k_in as i32, m as i32);
        let g = ((q4.n_out as u32).div_ceil(bn as u32), (m as u32).div_ceil(bm as u32), 1);
        for _ in 0..5 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&q4.mma_qs as *const u64) as *mut c_void, (&q4.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?;
        let tag = if chk {
            let got = read_f32(&eng.ctx, d_out, m * q4.n_out)?;
            let (ma, rl) = rl2_max(&ref_fg, &got);
            format!("rl2={rl:.2e} ma={ma:.2e}")
        } else { "wf".to_string() };
        eng.ctx.record_event(ev_s)?;
        for _ in 0..40 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&q4.mma_qs as *const u64) as *mut c_void, (&q4.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let ops = 2.0 * (m as f64) * (q4.n_out as f64) * (q4.k_in as f64);
        println!("  {name:24}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B | {tag}", ops / (ms * 1e9));
        Ok(())
    };

    println!("=== Q4_K ffn_gate [10240, 2560, M=256] SoA 16B Waterfall & Sweep ===");
    for (n, s, bm, bn, thr, bk, sw, c) in [
        ("wf S0 IMMA-only",        "q4k_wf_s0",            64, 64, 256, 4, false, false),
        ("wf S1 +cp.async 16B",    "q4k_wf_s1",            64, 64, 256, 4, false, false),
        ("wf S2 +load W",          "q4k_wf_s2",            64, 64, 256, 4, false, false),
        ("wf S3 FULL pad 64x64",   "q4k_wf_s3",            64, 64, 256, 4, false, true),
        ("SoA pf pad 64x64 w42",   "q4k_soa_pf_64x64_w42", 64, 64, 256, 4, false, true),
        ("SoA pf swz 64x64 w42",   "q4k_soa_sw_64x64_w42", 64, 64, 256, 4, true,  true),
        ("SoA pf swz 64x64 lb2",   "q4k_soa_64x64_lb2",    64, 64, 256, 4, true,  true),
        ("SoA swz 64x64 bk2",      "q4k_soa_64x64_bk2",    64, 64, 256, 2, true,  true),
        ("SoA swz 64x64 w41(128)", "q4k_soa_64x64_w41",    64, 64, 128, 4, true,  true),
        ("SoA swz 64x64 w22(128)", "q4k_soa_64x64_w22",    64, 64, 128, 4, true,  true),
        ("SoA swz 128x64 lb2",     "q4k_soa_128x64_lb2",   128,64, 256, 4, true,  true),
        ("SoA swz 64x128 lb2",     "q4k_soa_64x128_lb2",   64,128, 256, 4, true,  true),
        ("SoA swz 128x64 nt1",     "q4k_soa_128x64_nt1",   128,64, 256, 4, true,  true),
        ("SoA swz 64x128 nt1",     "q4k_soa_64x128_nt1",   64,128, 256, 4, true,  true),
    ] { bench_q4(n, s, bm, bn, thr, bk, sw, c)?; }

    // Fused gate+up!
    {
        let f = eng.ctx.get_fn(m_mod, "q4k_gu_fused_64x64")?;
        let sm = sm_soa(64, 4, true, true);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (q4.n_out as i32, q4.k_in as i32, m as i32);
        let g = ((q4.n_out as u32) / 64, (m as u32) / 64, 1);
        for _ in 0..5 {
            eng.ctx.launch(f, g, (256, 1, 1), sm, &mut [
                (&q4.mma_qs as *const u64) as *mut c_void, (&q4.mma_hdr as *const u64) as *mut c_void,
                (&q4u.mma_qs as *const u64) as *mut c_void, (&q4u.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&d_out2 as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?;
        let gg = read_f32(&eng.ctx, d_out, m * q4.n_out)?;
        let gu = read_f32(&eng.ctx, d_out2, m * q4u.n_out)?;
        let (_, rlg) = rl2_max(&ref_fg, &gg);
        let (_, rlu) = rl2_max(&ref_fu, &gu);
        eng.ctx.record_event(ev_s)?;
        for _ in 0..40 {
            eng.ctx.launch(f, g, (256, 1, 1), sm, &mut [
                (&q4.mma_qs as *const u64) as *mut c_void, (&q4.mma_hdr as *const u64) as *mut c_void,
                (&q4u.mma_qs as *const u64) as *mut c_void, (&q4u.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&d_out2 as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let ops = 4.0 * (m as f64) * (q4.n_out as f64) * (q4.k_in as f64);
        println!("  FUSED gate+up 64x64     : {ms:.4} ms ({:.4}/mat) | {:5.1} TOPS | r={r:3} sp={sp:3}B | rl2={rlg:.2e}/{rlu:.2e}",
                 ms * 0.5, ops / (ms * 1e9));
    }

    // Q8_0 SoA
    println!("\n=== Q8_0 attn_out [2560, 4096, M=256] SoA 16B ===");
    let q8 = &eng.layers[0].attn_out;
    to_soa(eng.d_p_ao_q8, q8.k_in)?;
    for (n, s, bm, bn, thr) in [
        ("q80 soa 64x64 w4",   "q80_soa_64x64_w4",   64, 64, 128),
        ("q80 soa 64x64 w42",  "q80_soa_64x64_w42",  64, 64, 256),
        ("q80 soa 64x64 w41",  "q80_soa_64x64_w41",  64, 64, 128),
        ("q80 soa 64x128 w42", "q80_soa_64x128_w42", 64,128, 256),
        ("q80 soa 128x64 w24", "q80_soa_128x64_w24", 128,64, 256),
    ] {
        let f: CuFunction = eng.ctx.get_fn(m_mod, s)?;
        let sm = sm_soa(bm, 4, true, false);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (q8.n_out as i32, q8.k_in as i32, m as i32);
        let g = ((q8.n_out as u32).div_ceil(bn as u32), (m as u32).div_ceil(bm as u32), 1);
        for _ in 0..5 { eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [(&q8.mma_qs as *const u64) as *mut c_void, (&q8.mma_hdr as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        for _ in 0..40 { eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [(&q8.mma_qs as *const u64) as *mut c_void, (&q8.mma_hdr as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let ops = 2.0 * (m as f64) * (q8.n_out as f64) * (q8.k_in as f64);
        println!("  {n:24}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B", ops / (ms * 1e9));
    }

    // Q6_K SoA
    println!("\n=== Q6_K ffn_down [2560, 10240, M=256] SoA 16B ===");
    let q6 = &eng.layers[0].ffn_down;
    to_soa(eng.d_p_fq8, q6.k_in)?;
    for (n, s, bm, bn, thr) in [
        ("q6k soa 64x64 w4",  "q6k_soa_64x64_w4",  64, 64, 128),
        ("q6k soa 64x64 w42", "q6k_soa_64x64_w42", 64, 64, 256),
        ("q6k soa 64x64 w41", "q6k_soa_64x64_w41", 64, 64, 128),
    ] {
        let f: CuFunction = eng.ctx.get_fn(m_mod, s)?;
        let sm = sm_soa(bm, 4, true, false);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (q6.n_out as i32, q6.k_in as i32, m as i32);
        let g = ((q6.n_out as u32).div_ceil(bn as u32), (m as u32).div_ceil(bm as u32), 1);
        for _ in 0..5 { eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [(&q6.mma_qs as *const u64) as *mut c_void, (&q6.mma_hdr as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        for _ in 0..40 { eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [(&q6.mma_qs as *const u64) as *mut c_void, (&q6.mma_hdr as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let ops = 2.0 * (m as f64) * (q6.n_out as f64) * (q6.k_in as f64);
        println!("  {n:24}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B", ops / (ms * 1e9));
    }

    Ok(())
}
