use std::ffi::c_void;

use spark_cuda::cuda::CuFunction;
use spark_cuda::model::{FFN, SparkTargetEngine};

const EXACT_V2_CU: &str = r#"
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
__device__ __forceinline__ void get_scale_min_k4(int j, const uint8_t* q, uint8_t* d, uint8_t* m) {
    if (j < 4) { *d = q[j] & 63; *m = q[j + 4] & 63; }
    else { *d = (q[j + 4] & 0x0F) | ((q[j - 4] >> 6) << 4); *m = (q[j + 4] >> 4) | ((q[j] >> 6) << 4); }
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
    uint32_t b0, uint32_t b1,
    int c0, int c1, int c2, int c3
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
__device__ __forceinline__ void cp_async_8b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.ca.shared.global [%0], [%1], 8;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// =========================================================================
// Waterfall Q8_0 (STAGE: 0=IMMA-only, 1=+cp.async X, 2=+load W, 3=FULL!)
//   64x64, 4 warps (2x2), BM=64, BN=64, BK=128 (4 x K32)
// =========================================================================
template<int BM, int BN, int WN, int WM, int STAGE, int BK_BLKS>
__device__ __forceinline__ void q80_v2_impl(
    const uint4* __restrict__ W_qs, const uint16_t* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NT = (BN / 16) / WN;
    constexpr int MT = (BM / 8) / WM;
    constexpr int STRIDE_U32 = BK_BLKS * 8 + 4; // 16B aligned, bank-conflict-free!
    const int nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint32_t* smX = (uint32_t*)dyn;
    float* smXd = (float*)(smX + 2 * BM * STRIDE_U32);

    auto load_x = [&](int st, int buf) {
        if constexpr (STAGE >= 1) {
            int b0 = st * BK_BLKS;
            #pragma unroll
            for (int idx = tid; idx < BM * BK_BLKS * 4; idx += NTHR) {
                int c8 = idx & (BK_BLKS * 4 - 1), rm = idx / (BK_BLKS * 4);
                int bk = c8 >> 2, q2 = c8 & 3;
                uint32_t* dst = &smX[(buf * BM + rm) * STRIDE_U32 + bk * 8 + q2 * 2];
                cp_async_8b(dst, &X[(size_t)(m0 + rm) * nb + b0 + bk].qs[q2 * 2]);
            }
            if constexpr (STAGE >= 3) {
                #pragma unroll
                for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
                    int rm = idx & (BM - 1), bk = idx / BM;
                    smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X[(size_t)(m0 + rm) * nb + b0 + bk].d);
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
        int b0 = st * BK_BLKS;

        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            int b = b0 + bk;
            uint4 wq[NT];
            float dw0[NT], dw1[NT];
            if constexpr (STAGE >= 2) {
                #pragma unroll
                for (int ni = 0; ni < NT; ++ni) {
                    int tile = (n0 >> 4) + wx * NT + ni;
                    size_t t_b = (size_t)tile * nb + b;
                    wq[ni] = __ldg(&W_qs[t_b * 32 + lane]);
                    if constexpr (STAGE >= 3) {
                        dw0[ni] = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid]));
                        dw1[ni] = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid + 8]));
                    }
                }
            } else {
                #pragma unroll
                for (int ni = 0; ni < NT; ++ni) wq[ni] = make_uint4(st + ni, bk, lane, 1);
            }
            uint32_t xb0[MT], xb1[MT];
            float xd0[MT], xd1[MT];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr_base = wy * (MT * 8) + mi * 8;
                const uint32_t* xp = &smX[(cur * BM + mr_base + gid) * STRIDE_U32 + bk * 8];
                xb0[mi] = xp[t]; xb1[mi] = xp[t + 4];
                if constexpr (STAGE >= 3) {
                    xd0[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col0];
                    xd1[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col1];
                }
            }
            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    if constexpr (STAGE < 3) {
                        mma_k32_s8_acc(iacc[ni][mi][0], iacc[ni][mi][1], iacc[ni][mi][2], iacc[ni][mi][3],
                                       wq[ni].x, wq[ni].y, wq[ni].z, wq[ni].w, xb0[mi], xb1[mi],
                                       iacc[ni][mi][0], iacc[ni][mi][1], iacc[ni][mi][2], iacc[ni][mi][3]);
                    } else {
                        int d0, d1, d2, d3;
                        mma_k32_s8(d0, d1, d2, d3, wq[ni].x, wq[ni].y, wq[ni].z, wq[ni].w, xb0[mi], xb1[mi]);
                        float s0 = dw0[ni] * xd0[mi], s1 = dw0[ni] * xd1[mi];
                        float s2 = dw1[ni] * xd0[mi], s3 = dw1[ni] * xd1[mi];
                        acc[ni][mi][0] = fmaf(s0, (float)d0, acc[ni][mi][0]);
                        acc[ni][mi][1] = fmaf(s1, (float)d1, acc[ni][mi][1]);
                        acc[ni][mi][2] = fmaf(s2, (float)d2, acc[ni][mi][2]);
                        acc[ni][mi][3] = fmaf(s3, (float)d3, acc[ni][mi][3]);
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

extern "C" __global__ __launch_bounds__(128, 4) void q80_wf_s0(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,2,2,0,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q80_wf_s1(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,2,2,1,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q80_wf_s2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,2,2,2,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q80_wf_s3(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,2,2,3,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q80_128x64_v2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<128,64,2,4,3,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(128, 4) void q80_64x64_bk2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,2,2,3,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q80_128x64_bk2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<128,64,4,2,3,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q80_64x128_bk2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,128,4,2,3,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q80_128x64_w4m2_bk2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<128,64,2,4,3,2>(a,b,c,d,N,K,M); }
// 128x64 where WN=1, WM=8 -> each warp NT=4, MT=2? No, WN=2, WM=4 -> NT=2, MT=4.
// What about WN=4, WM=2 on 128x64 -> NT=1, MT=8? Too many MT regs. Try BM=64, BN=64, WN=2, WM=2 (NT=2, MT=4) vs BM=64, BN=64, WN=4, WM=2 (NT=1, MT=4 -> tiny!)!
extern "C" __global__ __launch_bounds__(256, 4) void q80_64x64_w8_bk2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,4,2,3,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q80_64x64_w8_bk4(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,4,2,3,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q80_64x64_w24_bk2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,64,2,4,3,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q80_128x64_w4m2_bk4(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<128,64,2,4,3,4>(a,b,c,d,N,K,M); }
// ALSO 128x128 with 8 warps (2x4 -> NT=4, MT=4)? Heavy! Try 256x64? No, M=256 only gives 1 row of blocks!
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_bk4(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,128,4,2,3,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_w24_bk2(const uint4* a, const uint16_t* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q80_v2_impl<64,128,2,4,3,2>(a,b,c,d,N,K,M); }

// =========================================================================
// FAST LOW-REGISTER Q4_K IMMA V2 (streams 1 sub-block K=32 at a time + BK_BLKS=2 or 4!)
//   Also pre-unpacks W_hdr scales cleanly using shifts, NO simultaneous lo+hi live ranges!
// =========================================================================
template<int BM, int BN, int WN, int WM, int BK_BLKS, int MIN_BLK>
__device__ __forceinline__ void q4k_v2_impl(
    const uint4* __restrict__ W_qs, const uint4* __restrict__ W_hdr,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NT = (BN / 16) / WN;
    constexpr int MT = (BM / 8) / WM;
    constexpr int STRIDE_U32 = BK_BLKS * 8 + 4;
    const int nsb = K >> 8, nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint32_t* smX = (uint32_t*)dyn;
    float* smXd = (float*)(smX + 2 * BM * STRIDE_U32);
    float* smXs = smXd + 2 * BK_BLKS * BM;

    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS * 4; idx += NTHR) {
            int c8 = idx & (BK_BLKS * 4 - 1), rm = idx / (BK_BLKS * 4);
            int bk = c8 >> 2, q2 = c8 & 3;
            cp_async_8b(&smX[(buf * BM + rm) * STRIDE_U32 + bk * 8 + q2 * 2],
                        &X[(size_t)(m0 + rm) * nb + b0 + bk].qs[q2 * 2]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            const BlockQ8_1* xb = &X[(size_t)(m0 + rm) * nb + b0 + bk];
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&xb->d);
            smXs[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&xb->s);
        }
        cp_async_commit();
    };

    // Delay dm*xs separately (actually just fold into acc immediately with 1 FFMA, zero extra acc regs!)
    float acc[NT][MT][4] = {};
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);

        int b0 = st * BK_BLKS;
        int sb = b0 >> 3;
        #pragma unroll
        for (int bk = 0; bk < BK_BLKS; ++bk) {
            int sub = (b0 + bk) & 7;
            int g = sub >> 1;
            int is_hi = sub & 1;

            // Load W_qs + W_hdr scale/min ONLY for this single K32 sub-block!
            uint32_t w0[NT], w1[NT], w2[NT], w3[NT];
            float d0[NT], d1[NT], m0w[NT], m1w[NT];
            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                int tile = (n0 >> 4) + wx * NT + ni;
                size_t t_sb = (size_t)tile * nsb + sb;
                uint4 wq = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
                int sh = is_hi ? 4 : 0;
                w0[ni] = (wq.x >> sh) & 0x0f0f0f0fu;
                w1[ni] = (wq.y >> sh) & 0x0f0f0f0fu;
                w2[ni] = (wq.z >> sh) & 0x0f0f0f0fu;
                w3[ni] = (wq.w >> sh) & 0x0f0f0f0fu;
                uint4 h0 = __ldg(&W_hdr[t_sb * 16 + gid]);
                uint4 h1 = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
                uint8_t sc0, mn0, sc1, mn1;
                get_scale_min_k4(sub, (const uint8_t*)&h0 + 4, &sc0, &mn0);
                get_scale_min_k4(sub, (const uint8_t*)&h1 + 4, &sc1, &mn1);
                d0[ni] = fp16_to_f32((uint16_t)(h0.x & 0xffffu)) * (float)sc0;
                m0w[ni] = fp16_to_f32((uint16_t)(h0.x >> 16)) * (float)mn0;
                d1[ni] = fp16_to_f32((uint16_t)(h1.x & 0xffffu)) * (float)sc1;
                m1w[ni] = fp16_to_f32((uint16_t)(h1.x >> 16)) * (float)mn1;
            }

            // Stream X one MT group at a time or small array
            uint32_t xb0[MT], xb1[MT];
            float xd0[MT], xd1[MT], xs0[MT], xs1[MT];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr_base = wy * (MT * 8) + mi * 8;
                const uint32_t* xp = &smX[(cur * BM + mr_base + gid) * STRIDE_U32 + bk * 8];
                xb0[mi] = xp[t]; xb1[mi] = xp[t + 4];
                xd0[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col0];
                xd1[mi] = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col1];
                xs0[mi] = smXs[(cur * BK_BLKS + bk) * BM + mr_base + col0];
                xs1[mi] = smXs[(cur * BK_BLKS + bk) * BM + mr_base + col1];
            }
            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int dl0, dl1, dl2, dl3;
                    mma_k32_s8(dl0, dl1, dl2, dl3, w0[ni], w1[ni], w2[ni], w3[ni], xb0[mi], xb1[mi]);
                    acc[ni][mi][0] = fmaf(d0[ni] * xd0[mi], (float)dl0, fmaf(-m0w[ni], xs0[mi], acc[ni][mi][0]));
                    acc[ni][mi][1] = fmaf(d0[ni] * xd1[mi], (float)dl1, fmaf(-m0w[ni], xs1[mi], acc[ni][mi][1]));
                    acc[ni][mi][2] = fmaf(d1[ni] * xd0[mi], (float)dl2, fmaf(-m1w[ni], xs0[mi], acc[ni][mi][2]));
                    acc[ni][mi][3] = fmaf(d1[ni] * xd1[mi], (float)dl3, fmaf(-m1w[ni], xs1[mi], acc[ni][mi][3]));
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
            Y[(size_t)mc0 * N + r0] = acc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = acc[ni][mi][2];
            Y[(size_t)mc1 * N + r0] = acc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = acc[ni][mi][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(128, 4) void q4k_64x64_w4_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<64,64,2,2,2,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_64x64_w8_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<64,64,2,4,2,3>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q4k_64x64_w42_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<64,64,4,2,2,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_128x64_w24_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<128,64,2,4,2,3>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_64x128_w42_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<64,128,4,2,2,3>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_128x128_w42_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<128,128,4,2,2,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_64x64_w42_bk4_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<64,64,4,2,4,3>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_64x128_w42_bk4_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<64,128,4,2,4,3>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_64x64_w24_bk4_v2(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_v2_impl<64,64,2,4,4,2>(a,b,c,d,N,K,M); }

// =========================================================================
// FAST LOW-REGISTER Q4_K G-PAIR (reads W_qs ONCE per 2 K32 blocks, SMEM X only!)
//   Also preloads d_super/dmin_super + scales cleanly per pair!
//   PLUS: BM=64, BN=64, WN=4, WM=2 -> each warp is 1x4=4 m16n8k32 = ONLY 16 acc regs!!
// =========================================================================
template<int BM, int BN, int WN, int WM, int BK_BLKS>
__device__ __forceinline__ void q4k_pair_impl(
    const uint4* __restrict__ W_qs, const uint4* __restrict__ W_hdr,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NT = (BN / 16) / WN;
    constexpr int MT = (BM / 8) / WM;
    constexpr int STRIDE_U32 = BK_BLKS * 8 + 4;
    const int nsb = K >> 8, nb = K >> 5, k_stages = nb / BK_BLKS;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN;
    const int gid = lane >> 2, t = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    extern __shared__ __align__(16) uint8_t dyn[];
    uint32_t* smX = (uint32_t*)dyn;
    float* smXd = (float*)(smX + 2 * BM * STRIDE_U32);
    float* smXs = smXd + 2 * BK_BLKS * BM;

    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS * 4; idx += NTHR) {
            int c8 = idx & (BK_BLKS * 4 - 1), rm = idx / (BK_BLKS * 4);
            int bk = c8 >> 2, q2 = c8 & 3;
            cp_async_8b(&smX[(buf * BM + rm) * STRIDE_U32 + bk * 8 + q2 * 2],
                        &X[(size_t)(m0 + rm) * nb + b0 + bk].qs[q2 * 2]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            const BlockQ8_1* xb = &X[(size_t)(m0 + rm) * nb + b0 + bk];
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&xb->d);
            smXs[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&xb->s);
        }
        cp_async_commit();
    };

    float acc[NT][MT][4] = {};
    // Separate min_acc? No, just subtract inside!
    load_x(0, 0); cp_async_wait<0>(); __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, nxt = cur ^ 1;
        if (st + 1 < k_stages) load_x(st + 1, nxt);
        int b0 = st * BK_BLKS, sb = b0 >> 3;

        // BK_BLKS must be even (2 or 4)
        #pragma unroll
        for (int gp = 0; gp < BK_BLKS / 2; ++gp) {
            int bk_l = gp * 2, bk_h = bk_l + 1;
            int g = ((b0 + bk_l) & 7) >> 1;
            int j_l = g * 2, j_h = j_l + 1;
            #pragma unroll
            for (int ni = 0; ni < NT; ++ni) {
                int tile = (n0 >> 4) + wx * NT + ni;
                size_t t_sb = (size_t)tile * nsb + sb;
                uint4 wq = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
                uint4 h0 = __ldg(&W_hdr[t_sb * 16 + gid]);
                uint4 h1 = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
                float d0b = fp16_to_f32((uint16_t)(h0.x & 0xffffu)), dm0b = fp16_to_f32((uint16_t)(h0.x >> 16));
                float d1b = fp16_to_f32((uint16_t)(h1.x & 0xffffu)), dm1b = fp16_to_f32((uint16_t)(h1.x >> 16));
                // LO
                {
                    uint8_t s0, m0s, s1, m1s;
                    get_scale_min_k4(j_l, (const uint8_t*)&h0 + 4, &s0, &m0s);
                    get_scale_min_k4(j_l, (const uint8_t*)&h1 + 4, &s1, &m1s);
                    float d0 = d0b * (float)s0, mw0 = dm0b * (float)m0s;
                    float d1 = d1b * (float)s1, mw1 = dm1b * (float)m1s;
                    uint32_t wl0 = wq.x & 0x0f0f0f0fu, wl1 = wq.y & 0x0f0f0f0fu;
                    uint32_t wl2 = wq.z & 0x0f0f0f0fu, wl3 = wq.w & 0x0f0f0f0fu;
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mr_base = wy * (MT * 8) + mi * 8;
                        const uint32_t* xp = &smX[(cur * BM + mr_base + gid) * STRIDE_U32 + bk_l * 8];
                        int dl0, dl1, dl2, dl3;
                        mma_k32_s8(dl0, dl1, dl2, dl3, wl0, wl1, wl2, wl3, xp[t], xp[t + 4]);
                        float xd0 = smXd[(cur * BK_BLKS + bk_l) * BM + mr_base + col0];
                        float xd1 = smXd[(cur * BK_BLKS + bk_l) * BM + mr_base + col1];
                        float xs0 = smXs[(cur * BK_BLKS + bk_l) * BM + mr_base + col0];
                        float xs1 = smXs[(cur * BK_BLKS + bk_l) * BM + mr_base + col1];
                        acc[ni][mi][0] = fmaf(d0 * xd0, (float)dl0, fmaf(-mw0, xs0, acc[ni][mi][0]));
                        acc[ni][mi][1] = fmaf(d0 * xd1, (float)dl1, fmaf(-mw0, xs1, acc[ni][mi][1]));
                        acc[ni][mi][2] = fmaf(d1 * xd0, (float)dl2, fmaf(-mw1, xs0, acc[ni][mi][2]));
                        acc[ni][mi][3] = fmaf(d1 * xd1, (float)dl3, fmaf(-mw1, xs1, acc[ni][mi][3]));
                    }
                }
                // HI
                {
                    uint8_t s0, m0s, s1, m1s;
                    get_scale_min_k4(j_h, (const uint8_t*)&h0 + 4, &s0, &m0s);
                    get_scale_min_k4(j_h, (const uint8_t*)&h1 + 4, &s1, &m1s);
                    float d0 = d0b * (float)s0, mw0 = dm0b * (float)m0s;
                    float d1 = d1b * (float)s1, mw1 = dm1b * (float)m1s;
                    uint32_t wh0 = (wq.x >> 4) & 0x0f0f0f0fu, wh1 = (wq.y >> 4) & 0x0f0f0f0fu;
                    uint32_t wh2 = (wq.z >> 4) & 0x0f0f0f0fu, wh3 = (wq.w >> 4) & 0x0f0f0f0fu;
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mr_base = wy * (MT * 8) + mi * 8;
                        const uint32_t* xp = &smX[(cur * BM + mr_base + gid) * STRIDE_U32 + bk_h * 8];
                        int dh0, dh1, dh2, dh3;
                        mma_k32_s8(dh0, dh1, dh2, dh3, wh0, wh1, wh2, wh3, xp[t], xp[t + 4]);
                        float xd0 = smXd[(cur * BK_BLKS + bk_h) * BM + mr_base + col0];
                        float xd1 = smXd[(cur * BK_BLKS + bk_h) * BM + mr_base + col1];
                        float xs0 = smXs[(cur * BK_BLKS + bk_h) * BM + mr_base + col0];
                        float xs1 = smXs[(cur * BK_BLKS + bk_h) * BM + mr_base + col1];
                        acc[ni][mi][0] = fmaf(d0 * xd0, (float)dh0, fmaf(-mw0, xs0, acc[ni][mi][0]));
                        acc[ni][mi][1] = fmaf(d0 * xd1, (float)dh1, fmaf(-mw0, xs1, acc[ni][mi][1]));
                        acc[ni][mi][2] = fmaf(d1 * xd0, (float)dh2, fmaf(-mw1, xs0, acc[ni][mi][2]));
                        acc[ni][mi][3] = fmaf(d1 * xd1, (float)dh3, fmaf(-mw1, xs1, acc[ni][mi][3]));
                    }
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
            Y[(size_t)mc0 * N + r0] = acc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = acc[ni][mi][2];
            Y[(size_t)mc1 * N + r0] = acc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = acc[ni][mi][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(128, 4) void q4k_p_64x64_w4(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_pair_impl<64,64,2,2,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_p_64x64_w42(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_pair_impl<64,64,4,2,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_p_128x64_w24(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_pair_impl<128,64,2,4,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q4k_p_64x128_w42(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_pair_impl<64,128,4,2,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_p_128x64_bk4(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_pair_impl<128,64,2,4,4>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q4k_p_128x128_w42(const uint4* a, const uint4* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q4k_pair_impl<128,128,4,2,2>(a,b,c,d,N,K,M); }

// =========================================================================
// FAST LOW-REGISTER Q6_K IMMA V2 (dual m16n8k16.s8)
// =========================================================================
template<int BM, int BN, int WN, int WM, int BK_BLKS>
__device__ __forceinline__ void q6k_v2_impl(
    const uint4* __restrict__ W_qs, const float* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M
) {
    constexpr int NTHR = WN * WM * 32;
    constexpr int NT = (BN / 16) / WN;
    constexpr int MT = (BM / 8) / WM;
    constexpr int STRIDE_U32 = BK_BLKS * 8 + 4;
    const int nb = K >> 5, k_stages = nb / BK_BLKS;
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
            int c8 = idx & (BK_BLKS * 4 - 1), rm = idx / (BK_BLKS * 4);
            int bk = c8 >> 2, q2 = c8 & 3;
            cp_async_8b(&smX[(buf * BM + rm) * STRIDE_U32 + bk * 8 + q2 * 2],
                        &X[(size_t)(m0 + rm) * nb + b0 + bk].qs[q2 * 2]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X[(size_t)(m0 + rm) * nb + b0 + bk].d);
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
                float d0l = __ldg(&W_d[t_b * 32 + gid]), d1l = __ldg(&W_d[t_b * 32 + gid + 8]);
                float d0h = __ldg(&W_d[t_b * 32 + 16 + gid]), d1h = __ldg(&W_d[t_b * 32 + 24 + gid]);
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int mr_base = wy * (MT * 8) + mi * 8;
                    const uint32_t* xp = &smX[(cur * BM + mr_base + gid) * STRIDE_U32 + bk * 8];
                    int l0, l1, l2, l3, h0, h1, h2, h3;
                    mma_k16_s8(l0, l1, l2, l3, wq.x, wq.y, xp[t]);
                    mma_k16_s8(h0, h1, h2, h3, wq.z, wq.w, xp[t + 4]);
                    float xd0 = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col0];
                    float xd1 = smXd[(cur * BK_BLKS + bk) * BM + mr_base + col1];
                    acc[ni][mi][0] = fmaf(xd0, fmaf(d0l, (float)l0, d0h * (float)h0), acc[ni][mi][0]);
                    acc[ni][mi][1] = fmaf(xd1, fmaf(d0l, (float)l1, d0h * (float)h1), acc[ni][mi][1]);
                    acc[ni][mi][2] = fmaf(xd0, fmaf(d1l, (float)l2, d1h * (float)h2), acc[ni][mi][2]);
                    acc[ni][mi][3] = fmaf(xd1, fmaf(d1l, (float)l3, d1h * (float)h3), acc[ni][mi][3]);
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
            Y[(size_t)mc0 * N + r0] = acc[ni][mi][0]; Y[(size_t)mc0 * N + r1] = acc[ni][mi][2];
            Y[(size_t)mc1 * N + r0] = acc[ni][mi][1]; Y[(size_t)mc1 * N + r1] = acc[ni][mi][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(128, 4) void q6k_64x64_w4_v2(const uint4* a, const float* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q6k_v2_impl<64,64,2,2,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 4) void q6k_64x64_w42_v2(const uint4* a, const float* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q6k_v2_impl<64,64,4,2,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q6k_64x128_w42_v2(const uint4* a, const float* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q6k_v2_impl<64,128,4,2,2>(a,b,c,d,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 3) void q6k_128x64_w24_v2(const uint4* a, const float* b, const BlockQ8_1* c, float* d, int N, int K, int M) { q6k_v2_impl<128,64,2,4,2>(a,b,c,d,N,K,M); }
"#;

fn sm_size(bm: usize, bk: usize, has_s: bool) -> u32 {
    let stride = bk * 8 + 4;
    (2 * bm * stride * 4 + 2 * bk * bm * 4 * (if has_s { 2 } else { 1 })) as u32
}

fn main() -> Result<(), String> {
    let eng = SparkTargetEngine::load(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf", 4096)?;
    let arch = eng.ctx.arch_string()?;
    let m_mod = eng.ctx.compile_module(EXACT_V2_CU, "exact_v2.cu", &arch)?;
    let get_attr = |f: CuFunction, attr: i32| -> i32 {
        let mut v = 0i32;
        unsafe {
            let api = &eng.ctx.api;
            // query via cuFuncGetAttribute using libc pointer? Look up from cuda.rs helper
            let _ = (api, f, attr, &mut v);
        }
        v
    };
    let _ = get_attr;

    let regs_of = |f: CuFunction| -> (i32, i32) {
        let (r, sp, _) = eng.ctx.func_stats(f).unwrap_or((-1, -1, -1));
        (r, sp)
    };

    let m = 256usize;
    let ids: Vec<i32> = (0..m).map(|i| (i * 7 + 3) as i32).collect();
    eng.clear_kv()?; eng.set_pos(0)?;
    eng.forward_prefill_with_loras(&ids, 0, false, true, &[])?;
    eng.ctx.sync()?;
    let d_out = eng.ctx.alloc(m * FFN * 4)?;
    let ev_s = eng.ctx.create_event()?; let ev_e = eng.ctx.create_event()?;

    let bench = |name: &str, f: CuFunction, qt: &spark_cuda::model::QuantTensor, dx: u64, bm: usize, bn: usize, thr: u32, bk: usize, has_s: bool| -> Result<(f64, CuFunction, u32, u32, u32), String> {
        let sm = sm_size(bm, bk, has_s);
        eng.ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp) = regs_of(f);
        let (mut ni, mut ki, mut mi) = (qt.n_out as i32, qt.k_in as i32, m as i32);
        let g = ((qt.n_out as u32).div_ceil(bn as u32), (m as u32).div_ceil(bm as u32), 1);
        for _ in 0..5 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&dx as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.sync()?;
        eng.ctx.record_event(ev_s)?;
        for _ in 0..40 {
            eng.ctx.launch(f, g, (thr, 1, 1), sm, &mut [
                (&qt.mma_qs as *const u64) as *mut c_void, (&qt.mma_hdr as *const u64) as *mut c_void,
                (&dx as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        eng.ctx.record_event(ev_e)?; eng.ctx.sync()?;
        let ms = eng.ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let ops = 2.0 * (m as f64) * (qt.n_out as f64) * (qt.k_in as f64);
        println!("  {name:24}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={sm:5}B", ops / (ms * 1e9));
        Ok((ms, f, bm as u32, bn as u32, sm))
    };

    println!("=== Q8_0 attn_out [N=2560, K=4096, M=256] Waterfall & Sweep ===");
    let q8 = &eng.layers[0].attn_out;
    for (n, sym, bm, bn, thr, bk) in [
        ("wf S0 IMMA-only",     "q80_wf_s0",         64, 64, 128, 4),
        ("wf S1 +cp.async X",   "q80_wf_s1",         64, 64, 128, 4),
        ("wf S2 +load W",       "q80_wf_s2",         64, 64, 128, 4),
        ("wf S3 FULL 64x64 w4", "q80_wf_s3",         64, 64, 128, 4),
        ("64x64 w4 bk2",        "q80_64x64_bk2",     64, 64, 128, 2),
        ("64x64 w8(4x2) bk2",   "q80_64x64_w8_bk2",  64, 64, 256, 2),
        ("64x64 w8(4x2) bk4",   "q80_64x64_w8_bk4",  64, 64, 256, 4),
        ("64x64 w8(2x4) bk2",   "q80_64x64_w24_bk2", 64, 64, 256, 2),
        ("128x64 w8 bk2",       "q80_128x64_w4m2_bk2", 128, 64, 256, 2),
        ("128x64 w8 bk4",       "q80_128x64_w4m2_bk4", 128, 64, 256, 4),
        ("64x128 w8 bk2",       "q80_64x128_bk2",    64, 128, 256, 2),
        ("64x128 w8 bk4",       "q80_64x128_bk4",    64, 128, 256, 4),
        ("64x128 w24 bk2",      "q80_64x128_w24_bk2",64, 128, 256, 2),
    ] {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        bench(n, f, q8, eng.d_p_ao_q8, bm, bn, thr, bk, false)?;
    }

    println!("\n=== Q4_K ffn_gate [N=10240, K=2560, M=256] Sweep ===");
    let q4 = &eng.layers[0].ffn_gate;
    for (n, sym, bm, bn, thr, bk) in [
        ("v2 64x64 w4 bk2",      "q4k_64x64_w4_v2",      64, 64, 128, 2),
        ("v2 64x64 w8(2x4) bk2", "q4k_64x64_w8_v2",      64, 64, 256, 2),
        ("v2 64x64 w8(4x2) bk2", "q4k_64x64_w42_v2",     64, 64, 256, 2),
        ("v2 64x64 w8(4x2) bk4", "q4k_64x64_w42_bk4_v2", 64, 64, 256, 4),
        ("v2 64x64 w8(2x4) bk4", "q4k_64x64_w24_bk4_v2", 64, 64, 256, 4),
        ("v2 128x64 w24 bk2",    "q4k_128x64_w24_v2",    128, 64, 256, 2),
        ("v2 64x128 w42 bk2",    "q4k_64x128_w42_v2",    64, 128, 256, 2),
        ("v2 64x128 w42 bk4",    "q4k_64x128_w42_bk4_v2",64, 128, 256, 4),
        ("v2 128x128 w42 bk2",   "q4k_128x128_w42_v2",   128, 128, 256, 2),
        ("pair 64x64 w4 bk4",    "q4k_p_64x64_w4",       64, 64, 128, 4),
        ("pair 64x64 w42 bk4",   "q4k_p_64x64_w42",      64, 64, 256, 4),
        ("pair 128x64 w24 bk2",  "q4k_p_128x64_w24",     128, 64, 256, 2),
        ("pair 64x128 w42 bk4",  "q4k_p_64x128_w42",     64, 128, 256, 4),
        ("pair 128x64 w24 bk4",  "q4k_p_128x64_bk4",     128, 64, 256, 4),
        ("pair 128x128 w42 bk2", "q4k_p_128x128_w42",    128, 128, 256, 2),
    ] {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        bench(n, f, q4, eng.d_p_xq8, bm, bn, thr, bk, true)?;
    }

    println!("\n=== Q6_K ffn_down [N=2560, K=10240, M=256] Sweep ===");
    let q6 = &eng.layers[0].ffn_down;
    for (n, sym, bm, bn, thr, bk) in [
        ("v2 64x64 w4 bk2",   "q6k_64x64_w4_v2",   64, 64, 128, 2),
        ("v2 64x64 w42 bk2",  "q6k_64x64_w42_v2",  64, 64, 256, 2),
        ("v2 64x128 w42 bk2", "q6k_64x128_w42_v2", 64, 128, 256, 2),
        ("v2 128x64 w24 bk2", "q6k_128x64_w24_v2", 128, 64, 256, 2),
    ] {
        let f = eng.ctx.get_fn(m_mod, sym)?;
        bench(n, f, q6, eng.d_p_fq8, bm, bn, thr, bk, false)?;
    }

    eng.ctx.free(d_out); eng.ctx.destroy_event(ev_s); eng.ctx.destroy_event(ev_e);
    Ok(())
}
