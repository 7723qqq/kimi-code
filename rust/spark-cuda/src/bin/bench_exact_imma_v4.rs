use std::ffi::c_void;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::GgmlType;
use spark_cuda::model::{
    EPS, FFN, H, N_HEADS, SLIDING_WINDOW, SparkTargetEngine, VOCAB,
};
use tokenizers::Tokenizer;

const EXACT_V4_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

extern "C" __global__ void q81_aos_to_soa(
    const BlockQ8_1* __restrict__ X,
    uint4* __restrict__ X_q, float* __restrict__ X_d, float* __restrict__ X_s,
    int K, int M
) {
    int nb = K >> 5;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb;
    const BlockQ8_1* xb = &X[idx];
    X_q[((size_t)m * nb + b) * 2 + 0] = make_uint4(xb->qs[0], xb->qs[1], xb->qs[2], xb->qs[3]);
    X_q[((size_t)m * nb + b) * 2 + 1] = make_uint4(xb->qs[4], xb->qs[5], xb->qs[6], xb->qs[7]);
    X_d[(size_t)b * M + m] = xb->d;
    X_s[(size_t)b * M + m] = xb->s;
}

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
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
// Winning NT=1 Q4_K SoA kernel (each warp owns 1 m16 tile x MT n8 tiles!)
//   Options:
//     INT_SCALE: multiply sc*dl in INT32 pipe (unloads FP32 pipe!)
//     PREFETCH_W: prefetch all W_qs for the stage upfront
//     NBUF: 2 (double-buffered cp.async)
// =========================================================================
template<int BM, int BN, int WN, int WM, int BK_BLKS, bool INT_SCALE, bool PREFETCH_W>
__device__ __forceinline__ void q4k_nt1_impl(
    const uint4* __restrict__ W_qs, const uint4* __restrict__ W_hdr,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d, const float* __restrict__ X_s,
    float* __restrict__ Y, int N, int K, int M
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int NTHR = WN * WM * 32;
    constexpr int MT = (BM / 8) / WM;
    constexpr int ROW_U4 = BK_BLKS * 2;
    const int nsb = K >> 8, nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn;
    uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + 2 * BM * ROW_U4);
    float* smXs = smXd + 2 * BK_BLKS * BM;

    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & (ROW_U4 - 1)); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & (ROW_U4 - 1), rm = idx / ROW_U4;
            int mg = m0 + rm;
            uint4* dst = &smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)];
            if (mg < M) cp_async_16b(dst, &X_q[(size_t)mg * (nb * 2) + b0 * 2 + c4]);
            else *dst = make_uint4(0, 0, 0, 0);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            int mg = m0 + rm;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = (mg < M) ? __ldg(&X_d[(size_t)(b0 + bk) * M + mg]) : 0.0f;
            smXs[(buf * BK_BLKS + bk) * BM + rm] = (mg < M) ? __ldg(&X_s[(size_t)(b0 + bk) * M + mg]) : 0.0f;
        }
        cp_async_commit();
    };

    float acc[MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS, sb = b0 >> 3;
        size_t t_sb = (size_t)tile * nsb + sb;
        uint4 h0 = __ldg(&W_hdr[t_sb * 16 + gid]);
        uint4 h1 = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
        float d0b = fp16_to_f32((uint16_t)(h0.x & 0xffffu));
        float dm0b = fp16_to_f32((uint16_t)(h0.x >> 16));
        float d1b = fp16_to_f32((uint16_t)(h1.x & 0xffffu));
        float dm1b = fp16_to_f32((uint16_t)(h1.x >> 16));

        uint4 wq_buf[BK_BLKS / 2];
        if constexpr (PREFETCH_W) {
            #pragma unroll
            for (int gp = 0; gp < BK_BLKS / 2; ++gp) {
                int g = ((b0 + gp * 2) & 7) >> 1;
                wq_buf[gp] = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
            }
        }

        #pragma unroll
        for (int gp = 0; gp < BK_BLKS / 2; ++gp) {
            int bk_l = gp * 2, bk_h = bk_l + 1;
            int g = ((b0 + bk_l) & 7) >> 1;
            uint4 wq = PREFETCH_W ? wq_buf[gp] : __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
            int s0l, m0l, s0h, m0h, s1l, m1l, s1h, m1h;
            decode_k4_pair(g, h0.y, h0.z, h0.w, s0l, m0l, s0h, m0h);
            decode_k4_pair(g, h1.y, h1.z, h1.w, s1l, m1l, s1h, m1h);
            float d0l = d0b*(float)s0l, mw0l = dm0b*(float)m0l, d0h = d0b*(float)s0h, mw0h = dm0b*(float)m0h;
            float d1l = d1b*(float)s1l, mw1l = dm1b*(float)m1l, d1h = d1b*(float)s1h, mw1h = dm1b*(float)m1h;
            uint32_t wl0 = wq.x & 0x0f0f0f0fu, wl1 = wq.y & 0x0f0f0f0fu, wl2 = wq.z & 0x0f0f0f0fu, wl3 = wq.w & 0x0f0f0f0fu;
            uint32_t wh0 = (wq.x >> 4) & 0x0f0f0f0fu, wh1 = (wq.y >> 4) & 0x0f0f0f0fu, wh2 = (wq.z >> 4) & 0x0f0f0f0fu, wh3 = (wq.w >> 4) & 0x0f0f0f0fu;

            int dl[MT][4], dh[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * (ROW_U4 * 4)];
                mma_k32_s8(dl[mi][0], dl[mi][1], dl[mi][2], dl[mi][3], wl0, wl1, wl2, wl3,
                           rp[x_col(mr, bk_l * 2 + 0) * 4 + t], rp[x_col(mr, bk_l * 2 + 1) * 4 + t]);
                mma_k32_s8(dh[mi][0], dh[mi][1], dh[mi][2], dh[mi][3], wh0, wh1, wh2, wh3,
                           rp[x_col(mr, bk_h * 2 + 0) * 4 + t], rp[x_col(mr, bk_h * 2 + 1) * 4 + t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xdl0 = smXd[(cur * BK_BLKS + bk_l) * BM + mb + col0], xdl1 = smXd[(cur * BK_BLKS + bk_l) * BM + mb + col1];
                float xsl0 = smXs[(cur * BK_BLKS + bk_l) * BM + mb + col0], xsl1 = smXs[(cur * BK_BLKS + bk_l) * BM + mb + col1];
                float xdh0 = smXd[(cur * BK_BLKS + bk_h) * BM + mb + col0], xdh1 = smXd[(cur * BK_BLKS + bk_h) * BM + mb + col1];
                float xsh0 = smXs[(cur * BK_BLKS + bk_h) * BM + mb + col0], xsh1 = smXs[(cur * BK_BLKS + bk_h) * BM + mb + col1];
                if constexpr (INT_SCALE) {
                    acc[mi][0] = fmaf(d0b * xdl0, (float)(s0l * dl[mi][0]), fmaf(-mw0l, xsl0, fmaf(d0b * xdh0, (float)(s0h * dh[mi][0]), fmaf(-mw0h, xsh0, acc[mi][0]))));
                    acc[mi][1] = fmaf(d0b * xdl1, (float)(s0l * dl[mi][1]), fmaf(-mw0l, xsl1, fmaf(d0b * xdh1, (float)(s0h * dh[mi][1]), fmaf(-mw0h, xsh1, acc[mi][1]))));
                    acc[mi][2] = fmaf(d1b * xdl0, (float)(s1l * dl[mi][2]), fmaf(-mw1l, xsl0, fmaf(d1b * xdh0, (float)(s1h * dh[mi][2]), fmaf(-mw1h, xsh0, acc[mi][2]))));
                    acc[mi][3] = fmaf(d1b * xdl1, (float)(s1l * dl[mi][3]), fmaf(-mw1l, xsl1, fmaf(d1b * xdh1, (float)(s1h * dh[mi][3]), fmaf(-mw1h, xsh1, acc[mi][3]))));
                } else {
                    acc[mi][0] = fmaf(d0l * xdl0, (float)dl[mi][0], fmaf(-mw0l, xsl0, fmaf(d0h * xdh0, (float)dh[mi][0], fmaf(-mw0h, xsh0, acc[mi][0]))));
                    acc[mi][1] = fmaf(d0l * xdl1, (float)dl[mi][1], fmaf(-mw0l, xsl1, fmaf(d0h * xdh1, (float)dh[mi][1], fmaf(-mw0h, xsh1, acc[mi][1]))));
                    acc[mi][2] = fmaf(d1l * xdl0, (float)dl[mi][2], fmaf(-mw1l, xsl0, fmaf(d1h * xdh0, (float)dh[mi][2], fmaf(-mw1h, xsh0, acc[mi][2]))));
                    acc[mi][3] = fmaf(d1l * xdl1, (float)dl[mi][3], fmaf(-mw1l, xsl1, fmaf(d1h * xdh1, (float)dh[mi][3], fmaf(-mw1h, xsh1, acc[mi][3]))));
                }
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    if (r0 < N) {
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            if (mc0 < M) { Y[(size_t)mc0 * N + r0] = acc[mi][0]; Y[(size_t)mc0 * N + r1] = acc[mi][2]; }
            if (mc1 < M) { Y[(size_t)mc1 * N + r0] = acc[mi][1]; Y[(size_t)mc1 * N + r1] = acc[mi][3]; }
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void q4k_64x128_bk4_f(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,128,8,1,4,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_64x128_bk4_i(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,128,8,1,4,true,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_64x128_bk8_f(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,128,8,1,8,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_64x128_bk8_pf(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,128,8,1,8,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_64x128_bk8_i(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,128,8,1,8,true,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_32x128_bk4_f(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<32,128,8,1,4,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_32x128_bk4_lb3(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<32,128,8,1,4,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_32x128_bk8_f(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<32,128,8,1,8,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 1) void q4k_64x256_bk4_f(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,256,16,1,4,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 1) void q4k_64x256_bk8_f(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,256,16,1,8,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 1) void q4k_64x256_bk8_pf(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,256,16,1,8,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 2) void q4k_32x256_bk4_f(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<32,256,16,1,4,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 2) void q4k_128x64_w41(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<128,64,4,1,4,false,true>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_128x128_nt1(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<128,128,8,1,4,false,false>(a,b,xq,xd,xs,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 1) void q4k_64x128_lb1(const uint4* a, const uint4* b, const uint4* xq, const float* xd, const float* xs, float* y, int N, int K, int M) { q4k_nt1_impl<64,128,8,1,4,false,true>(a,b,xq,xd,xs,y,N,K,M); }

// Fused gate+up with NT=1 MT=8 (reads X once for 256 output rows across gate & up!)
// Wait: 8 warps = 64 gate + 64 up (BN=64 each, 256 thr, 160x4=640 CTAs), OR 16 warps (512 thr, 128 gate + 128 up = 80x4=320 CTAs)!
// Even simpler: 1 CTA of 512 thr (16 warps) where wx<8 does GATE and wx>=8 does UP (same 64 M-rows in smX -> 16x reuse of smX, zero extra regs!!)!
extern "C" __global__ __launch_bounds__(512, 1) void q4k_gu_64x128x2_bk4(
    const uint4* __restrict__ Wg_qs, const uint4* __restrict__ Wg_hdr,
    const uint4* __restrict__ Wu_qs, const uint4* __restrict__ Wu_hdr,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d, const float* __restrict__ X_s,
    float* __restrict__ Yg, float* __restrict__ Yu, int N, int K, int M
) {
    constexpr int BM = 64, BN = 128, BK_BLKS = 4, NTHR = 512, MT = 8, ROW_U4 = 8;
    const int nsb = K >> 8, nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int is_up = wid >> 3, wx = wid & 7;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    const uint4* W_qs = is_up ? Wu_qs : Wg_qs;
    const uint4* W_hdr = is_up ? Wu_hdr : Wg_hdr;
    float* Y = is_up ? Yu : Yg;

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
            cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)], &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]);
            smXs[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_s[(size_t)(b0 + bk) * M + m0 + rm]);
        }
        cp_async_commit();
    };
    float acc[MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS, sb = b0 >> 3;
        size_t t_sb = (size_t)tile * nsb + sb;
        uint4 h0 = __ldg(&W_hdr[t_sb*16+gid]), h1 = __ldg(&W_hdr[t_sb*16+gid+8]);
        float d0b=fp16_to_f32((uint16_t)h0.x), dm0b=fp16_to_f32((uint16_t)(h0.x>>16));
        float d1b=fp16_to_f32((uint16_t)h1.x), dm1b=fp16_to_f32((uint16_t)(h1.x>>16));
        uint4 wq0 = __ldg(&W_qs[(t_sb*4 + (((b0)&7)>>1))*32+lane]);
        uint4 wq1 = __ldg(&W_qs[(t_sb*4 + (((b0+2)&7)>>1))*32+lane]);
        #pragma unroll
        for (int gp = 0; gp < 2; ++gp) {
            int bk_l = gp * 2, bk_h = bk_l + 1;
            int g = ((b0 + bk_l) & 7) >> 1;
            uint4 wq = gp ? wq1 : wq0;
            int s0l,m0l,s0h,m0h,s1l,m1l,s1h,m1h;
            decode_k4_pair(g, h0.y,h0.z,h0.w, s0l,m0l,s0h,m0h);
            decode_k4_pair(g, h1.y,h1.z,h1.w, s1l,m1l,s1h,m1h);
            float d0l=d0b*s0l, mw0l=dm0b*m0l, d0h=d0b*s0h, mw0h=dm0b*m0h;
            float d1l=d1b*s1l, mw1l=dm1b*m1l, d1h=d1b*s1h, mw1h=dm1b*m1h;
            uint32_t wl0=wq.x&0x0f0f0f0fu,wl1=wq.y&0x0f0f0f0fu,wl2=wq.z&0x0f0f0f0fu,wl3=wq.w&0x0f0f0f0fu;
            uint32_t wh0=(wq.x>>4)&0x0f0f0f0fu,wh1=(wq.y>>4)&0x0f0f0f0fu,wh2=(wq.z>>4)&0x0f0f0f0fu,wh3=(wq.w>>4)&0x0f0f0f0fu;
            int dl[MT][4], dh[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                mma_k32_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3],wl0,wl1,wl2,wl3,rp[x_col(mr,bk_l*2)*4+t],rp[x_col(mr,bk_l*2+1)*4+t]);
                mma_k32_s8(dh[mi][0],dh[mi][1],dh[mi][2],dh[mi][3],wh0,wh1,wh2,wh3,rp[x_col(mr,bk_h*2)*4+t],rp[x_col(mr,bk_h*2+1)*4+t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = mi * 8;
                float xdl0=smXd[(cur*4+bk_l)*BM+mb+col0], xdl1=smXd[(cur*4+bk_l)*BM+mb+col1];
                float xsl0=smXs[(cur*4+bk_l)*BM+mb+col0], xsl1=smXs[(cur*4+bk_l)*BM+mb+col1];
                float xdh0=smXd[(cur*4+bk_h)*BM+mb+col0], xdh1=smXd[(cur*4+bk_h)*BM+mb+col1];
                float xsh0=smXs[(cur*4+bk_h)*BM+mb+col0], xsh1=smXs[(cur*4+bk_h)*BM+mb+col1];
                acc[mi][0]=fmaf(d0l*xdl0,(float)dl[mi][0],fmaf(-mw0l,xsl0,fmaf(d0h*xdh0,(float)dh[mi][0],fmaf(-mw0h,xsh0,acc[mi][0]))));
                acc[mi][1]=fmaf(d0l*xdl1,(float)dl[mi][1],fmaf(-mw0l,xsl1,fmaf(d0h*xdh1,(float)dh[mi][1],fmaf(-mw0h,xsh1,acc[mi][1]))));
                acc[mi][2]=fmaf(d1l*xdl0,(float)dl[mi][2],fmaf(-mw1l,xsl0,fmaf(d1h*xdh0,(float)dh[mi][2],fmaf(-mw1h,xsh0,acc[mi][2]))));
                acc[mi][3]=fmaf(d1l*xdl1,(float)dl[mi][3],fmaf(-mw1l,xsl1,fmaf(d1h*xdh1,(float)dh[mi][3],fmaf(-mw1h,xsh1,acc[mi][3]))));
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + mi * 8 + col0, mc1 = mc0 + 1;
        Y[(size_t)mc0*N+r0]=acc[mi][0]; Y[(size_t)mc0*N+r1]=acc[mi][2];
        Y[(size_t)mc1*N+r0]=acc[mi][1]; Y[(size_t)mc1*N+r1]=acc[mi][3];
    }
}

// =========================================================================
// Winning NT=1 Q6_K SoA kernel (dual m16n8k16.s8!)
// =========================================================================
template<int BM, int BN, int WN, int WM, int BK_BLKS>
__device__ __forceinline__ void q6k_nt1_impl(
    const uint4* __restrict__ W_qs, const float* __restrict__ W_d,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int NTHR = WN * WM * 32, MT = (BM / 8) / WM, ROW_U4 = BK_BLKS * 2;
    const int nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + 2 * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & (ROW_U4 - 1)); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & (ROW_U4 - 1), rm = idx / ROW_U4, mg = m0 + rm;
            uint4* dst = &smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)];
            if (mg < M) cp_async_16b(dst, &X_q[(size_t)mg * (nb * 2) + b0 * 2 + c4]);
            else *dst = make_uint4(0, 0, 0, 0);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM, mg = m0 + rm;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = (mg < M) ? __ldg(&X_d[(size_t)(b0 + bk) * M + mg]) : 0.0f;
        }
        cp_async_commit();
    };
    float acc[MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS;
        uint4 wqb[BK_BLKS];
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) wqb[bk] = __ldg(&W_qs[((size_t)tile * nb + b0 + bk) * 32 + lane]);
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            size_t t_b = (size_t)tile * nb + b0 + bk;
            uint4 wq = wqb[bk];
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
                float xd0 = smXd[(cur * BK_BLKS + bk) * BM + mb + col0], xd1 = smXd[(cur * BK_BLKS + bk) * BM + mb + col1];
                acc[mi][0] = fmaf(xd0, fmaf(d0l, (float)l[mi][0], d0h * (float)h[mi][0]), acc[mi][0]);
                acc[mi][1] = fmaf(xd1, fmaf(d0l, (float)l[mi][1], d0h * (float)h[mi][1]), acc[mi][1]);
                acc[mi][2] = fmaf(xd0, fmaf(d1l, (float)l[mi][2], d1h * (float)h[mi][2]), acc[mi][2]);
                acc[mi][3] = fmaf(xd1, fmaf(d1l, (float)l[mi][3], d1h * (float)h[mi][3]), acc[mi][3]);
            }
        }
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    if (r0 < N) {
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            if (mc0 < M) { Y[(size_t)mc0*N+r0]=acc[mi][0]; Y[(size_t)mc0*N+r1]=acc[mi][2]; }
            if (mc1 < M) { Y[(size_t)mc1*N+r0]=acc[mi][1]; Y[(size_t)mc1*N+r1]=acc[mi][3]; }
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void q6k_64x128_bk4(const uint4* a, const float* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_nt1_impl<64,128,8,1,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q6k_32x128_bk4(const uint4* a, const float* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_nt1_impl<32,128,8,1,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 1) void q6k_64x256_bk4(const uint4* a, const float* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_nt1_impl<64,256,16,1,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q6k_64x128_bk8(const uint4* a, const float* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q6k_nt1_impl<64,128,8,1,8>(a,b,xq,xd,y,N,K,M); }

// =========================================================================
// Winning NT=1 Q8_0 SoA kernel (ZERO unpack, ZERO min!)
// =========================================================================
template<int BM, int BN, int WN, int WM, int BK_BLKS>
__device__ __forceinline__ void q80_nt1_impl(
    const uint4* __restrict__ W_qs, const uint16_t* __restrict__ W_d,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int NTHR = WN * WM * 32, MT = (BM / 8) / WM, ROW_U4 = BK_BLKS * 2;
    const int nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + 2 * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & (ROW_U4 - 1)); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & (ROW_U4 - 1), rm = idx / ROW_U4, mg = m0 + rm;
            uint4* dst = &smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)];
            if (mg < M) cp_async_16b(dst, &X_q[(size_t)mg * (nb * 2) + b0 * 2 + c4]);
            else *dst = make_uint4(0, 0, 0, 0);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM, mg = m0 + rm;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = (mg < M) ? __ldg(&X_d[(size_t)(b0 + bk) * M + mg]) : 0.0f;
        }
        cp_async_commit();
    };
    float acc[MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS;
        uint4 wqb[BK_BLKS];
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) wqb[bk] = __ldg(&W_qs[((size_t)tile * nb + b0 + bk) * 32 + lane]);
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            size_t t_b = (size_t)tile * nb + b0 + bk;
            uint4 wq = wqb[bk];
            float dw0 = fp16_to_f32(__ldg(&W_d[t_b*16+gid])), dw1 = fp16_to_f32(__ldg(&W_d[t_b*16+gid+8]));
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
        if (st + 1 < k_stages) { cp_async_wait<0>(); __syncthreads(); }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    if (r0 < N) {
        #pragma unroll
        for (int mi = 0; mi < MT; ++mi) {
            int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
            if (mc0 < M) { Y[(size_t)mc0*N+r0]=acc[mi][0]; Y[(size_t)mc0*N+r1]=acc[mi][2]; }
            if (mc1 < M) { Y[(size_t)mc1*N+r0]=acc[mi][1]; Y[(size_t)mc1*N+r1]=acc[mi][3]; }
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_bk4(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_nt1_impl<64,128,8,1,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q80_32x128_bk4(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_nt1_impl<32,128,8,1,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(512, 1) void q80_64x256_bk4(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_nt1_impl<64,256,16,1,4>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_bk8(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_nt1_impl<64,128,8,1,8>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 3) void q80_64x64_w41(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_nt1_impl<64,64,4,1,4>(a,b,xq,xd,y,N,K,M); }
"#;

fn sm_soa(bm: usize, bk: usize, has_s: bool) -> u32 {
    (2 * bm * bk * 2 * 16 + 2 * bk * bm * 4 * (if has_s { 2 } else { 1 })) as u32
}
fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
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
    let m_mod = eng.ctx.compile_module(EXACT_V4_CU, "exact_v4.cu", &arch)?;
    let f_soa = eng.ctx.get_fn(m_mod, "q81_aos_to_soa")?;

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
    let d_xq = eng.ctx.alloc(m * FFN)?;
    let d_xd = eng.ctx.alloc(m * (FFN / 32) * 4)?;
    let d_xs = eng.ctx.alloc(m * (FFN / 32) * 4)?;
    let d_out = eng.ctx.alloc(m * FFN * 4)?;
    let d_out2 = eng.ctx.alloc(m * FFN * 4)?;
    eng.clear_kv()?; eng.set_pos(0)?;
    eng.forward_prefill_with_loras(&ids, 0, false, true, &[])?;
    eng.ctx.sync()?;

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

    let bench_q4 = |label: &str, sym: &str, qt: &spark_cuda::model::QuantTensor, dx: u64, bm: usize, bn: usize, thr: u32, bk: usize| -> Result<(CuFunction, u32), String> {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        let sm = sm_soa(bm, bk, true);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        to_soa(dx, qt.k_in)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let g = ((qt.n_out as u32).div_ceil(bn as u32), (m as u32).div_ceil(bm as u32), 1);
        for _ in 0..5 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        for _ in 0..40 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let ops = 2.0 * (m as f64) * (qt.n_out as f64) * (qt.k_in as f64);
        println!("  {label:24}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B | g=({},{})", ops / (ms * 1e9), g.0, g.1);
        Ok((f, sm))
    };

    let bench_q68 = |label: &str, sym: &str, qt: &spark_cuda::model::QuantTensor, dx: u64, bm: usize, bn: usize, thr: u32, bk: usize| -> Result<(CuFunction, u32), String> {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        let sm = sm_soa(bm, bk, false);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        to_soa(dx, qt.k_in)?;
        let (r, sp, _) = eng.ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let g = ((qt.n_out as u32).div_ceil(bn as u32), (m as u32).div_ceil(bm as u32), 1);
        for _ in 0..5 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        for _ in 0..40 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let ops = 2.0 * (m as f64) * (qt.n_out as f64) * (qt.k_in as f64);
        println!("  {label:24}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B | g=({},{})", ops / (ms * 1e9), g.0, g.1);
        Ok((f, sm))
    };

    let q4_fg = &eng.layers[0].ffn_gate;
    let q4_fu = &eng.layers[0].ffn_up;
    println!("=== Q4_K ffn_gate [10240, 2560, M=256] NT=1 Sweep ===");
    let (f_q4_64x128_f, _) = bench_q4("64x128 bk4 float",   "q4k_64x128_bk4_f",   q4_fg, eng.d_p_xq8, 64, 128, 256, 4)?;
    bench_q4("64x128 bk4 int_sc",  "q4k_64x128_bk4_i",   q4_fg, eng.d_p_xq8, 64, 128, 256, 4)?;
    bench_q4("64x128 bk4 lb1",     "q4k_64x128_lb1",     q4_fg, eng.d_p_xq8, 64, 128, 256, 4)?;
    bench_q4("64x128 bk8 float",   "q4k_64x128_bk8_f",   q4_fg, eng.d_p_xq8, 64, 128, 256, 8)?;
    bench_q4("64x128 bk8 pf",      "q4k_64x128_bk8_pf",  q4_fg, eng.d_p_xq8, 64, 128, 256, 8)?;
    bench_q4("64x128 bk8 int_sc",  "q4k_64x128_bk8_i",   q4_fg, eng.d_p_xq8, 64, 128, 256, 8)?;
    let (f_q4_32x128_f, _) = bench_q4("32x128 bk4 float",   "q4k_32x128_bk4_f",   q4_fg, eng.d_p_xq8, 32, 128, 256, 4)?;
    bench_q4("32x128 bk4 lb3",     "q4k_32x128_bk4_lb3", q4_fg, eng.d_p_xq8, 32, 128, 256, 4)?;
    bench_q4("32x128 bk8 float",   "q4k_32x128_bk8_f",   q4_fg, eng.d_p_xq8, 32, 128, 256, 8)?;
    let (f_q4_64x256_f, _) = bench_q4("64x256 bk4 float",   "q4k_64x256_bk4_f",   q4_fg, eng.d_p_xq8, 64, 256, 512, 4)?;
    bench_q4("64x256 bk8 float",   "q4k_64x256_bk8_f",   q4_fg, eng.d_p_xq8, 64, 256, 512, 8)?;
    bench_q4("64x256 bk8 pf",      "q4k_64x256_bk8_pf",  q4_fg, eng.d_p_xq8, 64, 256, 512, 8)?;
    bench_q4("32x256 bk4 float",   "q4k_32x256_bk4_f",   q4_fg, eng.d_p_xq8, 32, 256, 512, 4)?;
    bench_q4("128x64 w41",         "q4k_128x64_w41",     q4_fg, eng.d_p_xq8, 128, 64, 128, 4)?;
    bench_q4("128x128 nt1",        "q4k_128x128_nt1",    q4_fg, eng.d_p_xq8, 128, 128, 256, 4)?;

    let f_gu = eng.ctx.get_fn(m_mod, "q4k_gu_64x128x2_bk4")?;
    let sm_gu = sm_soa(64, 4, true);
    eng.ctx.set_max_dynamic_smem(f_gu, sm_gu as i32)?;
    {
        to_soa(eng.d_p_xq8, H)?;
        let (r, sp, _) = eng.ctx.func_stats(f_gu)?;
        let (mut ni, mut ki, mut mi) = (q4_fg.n_out as i32, q4_fg.k_in as i32, m as i32);
        let g = ((q4_fg.n_out as u32) / 128, (m as u32) / 64, 1);
        for _ in 0..5 {
            eng.ctx.launch(f_gu, g, (512, 1, 1), sm_gu, &mut [
                (&q4_fg.mma_qs as *const u64) as *mut c_void, (&q4_fg.mma_hdr as *const u64) as *mut c_void,
                (&q4_fu.mma_qs as *const u64) as *mut c_void, (&q4_fu.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&d_out2 as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        for _ in 0..40 {
            eng.ctx.launch(f_gu, g, (512, 1, 1), sm_gu, &mut [
                (&q4_fg.mma_qs as *const u64) as *mut c_void, (&q4_fg.mma_hdr as *const u64) as *mut c_void,
                (&q4_fu.mma_qs as *const u64) as *mut c_void, (&q4_fu.mma_hdr as *const u64) as *mut c_void,
                (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&d_out2 as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        println!("  FUSED gate+up 64x128x2  : {ms:.4} ms ({:.4}/mat) | {:5.1} TOPS | r={r:3} sp={sp:3}B",
                 ms * 0.5, 4.0 * (m as f64) * (q4_fg.n_out as f64) * (q4_fg.k_in as f64) / (ms * 1e9));
    }

    println!("\n=== Q4_K ffn_down [2560, 10240, M=256] ===");
    let fd_i = (0..eng.layers.len()).find(|&i| eng.layers[i].ffn_down.ggml_type == GgmlType::Q4K).unwrap();
    let q4_fd = &eng.layers[fd_i].ffn_down;
    bench_q4("fd 64x128 bk4", "q4k_64x128_bk4_f", q4_fd, eng.d_p_fq8, 64, 128, 256, 4)?;
    bench_q4("fd 32x128 bk4", "q4k_32x128_bk4_f", q4_fd, eng.d_p_fq8, 32, 128, 256, 4)?;
    bench_q4("fd 32x128 bk4 lb3", "q4k_32x128_bk4_lb3", q4_fd, eng.d_p_fq8, 32, 128, 256, 4)?;
    bench_q4("fd 32x128 bk8", "q4k_32x128_bk8_f", q4_fd, eng.d_p_fq8, 32, 128, 256, 8)?;
    bench_q4("fd 128x64 w41", "q4k_128x64_w41", q4_fd, eng.d_p_fq8, 128, 64, 128, 4)?;

    println!("\n=== Q6_K ffn_down [2560, 10240, M=256] NT=1 Sweep ===");
    let q6_fd = &eng.layers[0].ffn_down;
    let (f_q6_64x128, _) = bench_q68("q6k 64x128 bk4", "q6k_64x128_bk4", q6_fd, eng.d_p_fq8, 64, 128, 256, 4)?;
    let (f_q6_32x128, _) = bench_q68("q6k 32x128 bk4", "q6k_32x128_bk4", q6_fd, eng.d_p_fq8, 32, 128, 256, 4)?;
    bench_q68("q6k 64x256 bk4", "q6k_64x256_bk4", q6_fd, eng.d_p_fq8, 64, 256, 512, 4)?;
    bench_q68("q6k 64x128 bk8", "q6k_64x128_bk8", q6_fd, eng.d_p_fq8, 64, 128, 256, 8)?;

    println!("\n=== Q8_0 attn_out [2560, 4096, M=256] NT=1 Sweep ===");
    let q8_ao = &eng.layers[0].attn_out;
    let (f_q8_64x128, _) = bench_q68("q80 64x128 bk4", "q80_64x128_bk4", q8_ao, eng.d_p_ao_q8, 64, 128, 256, 4)?;
    let (f_q8_32x128, _) = bench_q68("q80 32x128 bk4", "q80_32x128_bk4", q8_ao, eng.d_p_ao_q8, 32, 128, 256, 4)?;
    bench_q68("q80 64x256 bk4", "q80_64x256_bk4", q8_ao, eng.d_p_ao_q8, 64, 256, 512, 4)?;
    bench_q68("q80 64x128 bk8", "q80_64x128_bk8", q8_ao, eng.d_p_ao_q8, 64, 128, 256, 8)?;
    bench_q68("q80 64x64 w41",  "q80_64x64_w41",  q8_ao, eng.d_p_ao_q8, 64, 64, 128, 4)?;

    // Full 36-layer end-to-end pp256 using winning NT=1 suite + fused gate+up!
    let d_all_h = eng.ctx.alloc(m * H * 4)?;
    let d_all_xq8 = eng.ctx.alloc(m * (H / 32) * 40)?;
    let d_lr = eng.ctx.alloc(m * VOCAB * 4)?;
    let d_ln = eng.ctx.alloc(m * VOCAB * 4)?;

    let run_36 = |mode: u8, out_logits: u64, with_lm: bool| -> Result<(), String> {
        eng.clear_kv()?; eng.set_pos(0)?;
        let id_bytes: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        eng.ctx.htod_async(eng.d_p_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0;
        eng.ctx.launch(eng.k.embd_lookup_bf16, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&eng.token_embd as *const u64) as *mut c_void, (&eng.d_p_ids as *const u64) as *mut c_void,
            (&eng.d_p_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let launch_gemm = |qt: &spark_cuda::model::QuantTensor, dx: u64, dy: u64, conv: bool| -> Result<(), String> {
            let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
            if mode == 0 {
                let kf = match qt.ggml_type { GgmlType::Q4K => eng.k.q4k_batch_mma, GgmlType::Q6K => eng.k.q6k_batch_mma, _ => eng.k.q80_batch_mma };
                return eng.ctx.launch(kf, ((m as u32).div_ceil(32), (qt.n_out / 16) as u32, 1), (128, 1, 1), 0, &mut [
                    (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                    (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ]);
            }
            if conv { to_soa(dx, qt.k_in)?; }
            match qt.ggml_type {
                GgmlType::Q4K => {
                    let (f, bm, bn, thr) = if qt.n_out >= 10240 { (f_q4_64x256_f, 64u32, 256u32, 512u32) }
                                           else if qt.n_out >= 6144 { (f_q4_64x128_f, 64, 128, 256) }
                                           else { (f_q4_32x128_f, 32, 128, 256) };
                    let sm = sm_soa(bm as usize, 4, true);
                    eng.ctx.launch(f, ((qt.n_out as u32).div_ceil(bn), (m as u32).div_ceil(bm), 1), (thr, 1, 1), sm, &mut [
                        (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                        (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                        (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                    ])
                }
                GgmlType::Q6K => {
                    let (f, bm, bn) = if qt.n_out >= 6144 { (f_q6_64x128, 64u32, 128u32) } else { (f_q6_32x128, 32, 128) };
                    let sm = sm_soa(bm as usize, 4, false);
                    eng.ctx.launch(f, ((qt.n_out as u32).div_ceil(bn), (m as u32).div_ceil(bm), 1), (256, 1, 1), sm, &mut [
                        (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                        (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void,
                        (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                    ])
                }
                _ => {
                    let (f, bm, bn) = (f_q8_32x128, 32u32, 128u32);
                    let sm = sm_soa(bm as usize, 4, false);
                    eng.ctx.launch(f, ((qt.n_out as u32).div_ceil(bn), (m as u32).div_ceil(bm), 1), (256, 1, 1), sm, &mut [
                        (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                        (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void,
                        (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                    ])
                }
            }
        };
        let _ = f_q8_64x128;
        let mut prev_res: u64 = 0;
        for lw in &eng.layers {
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            launch_gemm(&lw.attn_qkv, eng.d_p_xq8, eng.d_p_qkv, true)?;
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
            launch_gemm(&lw.attn_out, eng.d_p_ao_q8, eng.d_p_ao, true)?;
            eng.ctx.launch(eng.k.res_add_rmsnorm_quant_q8_1, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&eng.d_p_x as *const u64) as *mut c_void, (&eng.d_p_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
                (&eng.d_p_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            if mode == 2 {
                to_soa(eng.d_p_xq8, H)?;
                let (mut ni, mut ki, mut mi) = (lw.ffn_gate.n_out as i32, lw.ffn_gate.k_in as i32, m as i32);
                eng.ctx.launch(f_gu, ((lw.ffn_gate.n_out as u32) / 128, (m as u32) / 64, 1), (512, 1, 1), sm_gu, &mut [
                    (&lw.ffn_gate.mma_qs as *const u64) as *mut c_void, (&lw.ffn_gate.mma_hdr as *const u64) as *mut c_void,
                    (&lw.ffn_up.mma_qs as *const u64) as *mut c_void, (&lw.ffn_up.mma_hdr as *const u64) as *mut c_void,
                    (&d_xq as *const u64) as *mut c_void, (&d_xd as *const u64) as *mut c_void, (&d_xs as *const u64) as *mut c_void,
                    (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ])?;
            } else {
                launch_gemm(&lw.ffn_gate, eng.d_p_xq8, eng.d_p_fg, true)?;
                launch_gemm(&lw.ffn_up, eng.d_p_xq8, eng.d_p_fu, false)?;
            }
            eng.ctx.launch(eng.k.geglu_tanh_quant_q8_1, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128, 1, 1), 0, &mut [
                (&eng.d_p_fg as *const u64) as *mut c_void, (&eng.d_p_fu as *const u64) as *mut c_void,
                (&eng.d_p_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            launch_gemm(&lw.ffn_down, eng.d_p_fq8, eng.d_p_fd, true)?;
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
    for (label, mode) in [("PROD gemm_batch_mma", 0u8), ("EXACT NT=1 SoA (sep g/u)", 1u8), ("EXACT NT=1 SoA (fused g/u)", 2u8)] {
        for _ in 0..2 { run_36(mode, d_lr, false)?; }
        eng.ctx.sync()?; eng.ctx.record_event(ev_s)?;
        for _ in 0..10 { run_36(mode, d_lr, false)?; }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
        if mode == 0 { t_prod = ms; }
        println!("  {label:28}: {ms:.2} ms | {:7.1} t/s  (speedup = {:.2}x!)", 256.0 / (ms / 1000.0), t_prod / ms);
    }

    run_36(0, d_lr, true)?;
    run_36(2, d_ln, true)?;
    eng.ctx.sync()?;
    let lr = read_f32(&eng.ctx, d_lr, m * VOCAB)?;
    let ln = read_f32(&eng.ctx, d_ln, m * VOCAB)?;
    let (ma, rl2) = rl2_max(&lr, &ln);
    let (mut nll_r, mut nll_n, mut agree, mut kl_s) = (0.0f64, 0.0f64, 0usize, 0.0f64);
    for p in 0..(m - 1) {
        let rr = &lr[p*VOCAB..(p+1)*VOCAB]; let nn = &ln[p*VOCAB..(p+1)*VOCAB];
        let (mut mr, mut mn, mut ar, mut an) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0, 0);
        for i in 0..VOCAB { if rr[i] > mr { mr = rr[i]; ar = i; } if nn[i] > mn { mn = nn[i]; an = i; } }
        if ar == an { agree += 1; }
        let zr = rr.iter().map(|&v| ((v - mr) as f64).exp()).sum::<f64>().ln();
        let zn = nn.iter().map(|&v| ((v - mn) as f64).exp()).sum::<f64>().ln();
        for i in 0..VOCAB { let lq = (rr[i]-mr) as f64 - zr; let lw = (nn[i]-mn) as f64 - zn; kl_s += lq.exp() * (lq - lw); }
        nll_r += -((rr[ids[p+1] as usize] - mr) as f64 - zr);
        nll_n += -((nn[ids[p+1] as usize] - mn) as f64 - zn);
    }
    println!("  PARITY (255 pos): max_abs={ma:.3e} rel_l2={rl2:.3e} KL={:.5} top1={agree}/255 | PPL prod={:.3} vs new={:.3}",
             kl_s / 255.0, (nll_r / 255.0).exp(), (nll_n / 255.0).exp());

    Ok(())
}
