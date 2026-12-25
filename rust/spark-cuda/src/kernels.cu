// Pure CUDA C++ kernels for Spark-X2.6-4B + DSpark on Ada sm_89.
// Zero external headers so NVRTC compiles standalone to sm_89 cubin.

typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

__device__ __forceinline__ int dp4a_s32(int a, int b, int c) {
    int d;
    asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(d) : "r"(a), "r"(b), "r"(c));
    return d;
}

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f;
    asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h));
    return f;
}

__device__ __forceinline__ float bf16_to_f32(uint16_t b) {
    return __uint_as_float(((uint32_t)b) << 16);
}

__device__ __forceinline__ uint16_t rd_u16_unaligned(const uint8_t* p) {
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
}

__device__ __forceinline__ uint32_t rd_u32_unaligned(const uint8_t* p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

__device__ __forceinline__ float warp_sum(float v) {
    #pragma unroll
    for (int offset = 16; offset > 0; offset >>= 1) {
        v += __shfl_down_sync(0xffffffffu, v, offset);
    }
    return v;
}

__device__ __forceinline__ float warp_max(float v) {
    #pragma unroll
    for (int offset = 16; offset > 0; offset >>= 1) {
        v = fmaxf(v, __shfl_down_sync(0xffffffffu, v, offset));
    }
    return v;
}

// Q8_1 block: 32 elements -> 40 bytes (aligned for fast vectorized loads)
struct __align__(8) BlockQ8_1 {
    float d;
    float s;
    int qs[8]; // 32 packed int8
};

// Quantize F32 activation matrix [M, K] into BlockQ8_1 [M, K/32]
// 1 warp per 32-element block? Actually 1 thread per block = super simple or 32 threads per block (4 blocks/128-thr CTA).
extern "C" __global__ void quant_q8_1_f32(
    const float* __restrict__ x,
    BlockQ8_1* __restrict__ out,
    int K,
    int M
) {
    int nb = K >> 5;
    int idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    int total = M * nb;
    if (idx >= total) return;
    int m = idx / nb;
    int b = idx - m * nb;
    float v = x[(size_t)m * K + (b << 5) + lane];
    float amax = warp_max(fabsf(v));
    amax = __shfl_sync(0xffffffffu, amax, 0);
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id);
    if (q > 127) q = 127;
    if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint8_t qb = (uint8_t)(int8_t)q;
    int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    BlockQ8_1* dst = &out[idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) {
        dst->d = d;
        dst->s = d * qs_sum;
    }
}

// =====================================================================
// Q4_0: 32 elems = 18 bytes (fp16 d, 16B qs: lo=0..15, hi=16..31, q-8)
// 1 warp computes ROWS_PER_WARP=1 output row across M active rows.
// =====================================================================
template<int M_TILE, int N_ROWS_WARP>
__device__ __forceinline__ void gemm_q4_0_impl(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nb * 18;
    const int warp_id = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    const int lane = threadIdx.x & 31;
    const int row0 = warp_id * N_ROWS_WARP;
    if (row0 >= N) return;

    float acc[N_ROWS_WARP][M_TILE];
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r)
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m)
            acc[r][m] = 0.0f;

    // Each thread handles blocks b = lane, lane+32, ...
    // Within each block of 18 bytes, process all 4 int4 words via dp4a against X.qs.
    for (int b = lane; b < nb; b += 32) {
        int xq_lo[M_TILE][4];
        int xq_hi[M_TILE][4];
        float xd[M_TILE];
        float xs[M_TILE];
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            if (m < M) {
                const BlockQ8_1* xb = &X[(size_t)m * nb + b];
                xd[m] = xb->d;
                xs[m] = xb->s;
                #pragma unroll
                for (int i = 0; i < 4; ++i) {
                    xq_lo[m][i] = xb->qs[i];
                    xq_hi[m][i] = xb->qs[i + 4];
                }
            } else {
                xd[m] = 0.0f;
                xs[m] = 0.0f;
            }
        }
        #pragma unroll
        for (int r = 0; r < N_ROWS_WARP; ++r) {
            int row = row0 + r;
            if (row >= N) continue;
            const uint8_t* bp = W + (size_t)row * row_bytes + (size_t)b * 18;
            float dw = fp16_to_f32(rd_u16_unaligned(bp));
            const uint8_t* qs = bp + 2;
            uint32_t v0 = rd_u32_unaligned(qs + 0);
            uint32_t v1 = rd_u32_unaligned(qs + 4);
            uint32_t v2 = rd_u32_unaligned(qs + 8);
            uint32_t v3 = rd_u32_unaligned(qs + 12);
            int lo0 = (int)(v0 & 0x0f0f0f0fu), hi0 = (int)((v0 >> 4) & 0x0f0f0f0fu);
            int lo1 = (int)(v1 & 0x0f0f0f0fu), hi1 = (int)((v1 >> 4) & 0x0f0f0f0fu);
            int lo2 = (int)(v2 & 0x0f0f0f0fu), hi2 = (int)((v2 >> 4) & 0x0f0f0f0fu);
            int lo3 = (int)(v3 & 0x0f0f0f0fu), hi3 = (int)((v3 >> 4) & 0x0f0f0f0fu);
            #pragma unroll
            for (int m = 0; m < M_TILE; ++m) {
                int s = 0;
                s = dp4a_s32(lo0, xq_lo[m][0], s);
                s = dp4a_s32(lo1, xq_lo[m][1], s);
                s = dp4a_s32(lo2, xq_lo[m][2], s);
                s = dp4a_s32(lo3, xq_lo[m][3], s);
                s = dp4a_s32(hi0, xq_hi[m][0], s);
                s = dp4a_s32(hi1, xq_hi[m][1], s);
                s = dp4a_s32(hi2, xq_hi[m][2], s);
                s = dp4a_s32(hi3, xq_hi[m][3], s);
                acc[r][m] += dw * (xd[m] * (float)s - 8.0f * xs[m]);
            }
        }
    }
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r) {
        int row = row0 + r;
        if (row >= N) continue;
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            float v = warp_sum(acc[r][m]);
            if (lane == 0 && m < M) Y[(size_t)m * N + row] = v;
        }
    }
}

extern "C" __global__ void gemm_q4_0_m1(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_0_impl<1, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q4_0_m2(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_0_impl<2, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q4_0_m4(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_0_impl<4, 1>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q4_0_m8(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_0_impl<8, 1>(W, X, Y, N, K, M); }

// =====================================================================
// Q8_0: 32 elems = 34 bytes (fp16 d, int8 qs[32])
// =====================================================================
template<int M_TILE, int N_ROWS_WARP>
__device__ __forceinline__ void gemm_q8_0_impl(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nb * 34;
    const int warp_id = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    const int lane = threadIdx.x & 31;
    const int row0 = warp_id * N_ROWS_WARP;
    if (row0 >= N) return;

    float acc[N_ROWS_WARP][M_TILE];
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r)
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m)
            acc[r][m] = 0.0f;

    // Group 4 threads per block (each thread does 8 elements = 2 dp4a)? No, 1 thread per block keeps X loaded once!
    for (int b = lane; b < nb; b += 32) {
        int xq[M_TILE][8];
        float xd[M_TILE];
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            if (m < M) {
                const BlockQ8_1* xb = &X[(size_t)m * nb + b];
                xd[m] = xb->d;
                #pragma unroll
                for (int i = 0; i < 8; ++i) xq[m][i] = xb->qs[i];
            } else {
                xd[m] = 0.0f;
            }
        }
        #pragma unroll
        for (int r = 0; r < N_ROWS_WARP; ++r) {
            int row = row0 + r;
            if (row >= N) continue;
            const uint8_t* bp = W + (size_t)row * row_bytes + (size_t)b * 34;
            float dw = fp16_to_f32(rd_u16_unaligned(bp));
            const uint8_t* qs = bp + 2;
            int wq[8];
            #pragma unroll
            for (int i = 0; i < 8; ++i) wq[i] = (int)rd_u32_unaligned(qs + i * 4);
            #pragma unroll
            for (int m = 0; m < M_TILE; ++m) {
                int s = 0;
                #pragma unroll
                for (int i = 0; i < 8; ++i) s = dp4a_s32(wq[i], xq[m][i], s);
                acc[r][m] += dw * xd[m] * (float)s;
            }
        }
    }
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r) {
        int row = row0 + r;
        if (row >= N) continue;
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            float v = warp_sum(acc[r][m]);
            if (lane == 0 && m < M) Y[(size_t)m * N + row] = v;
        }
    }
}

extern "C" __global__ void gemm_q8_0_m1(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q8_0_impl<1, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q8_0_m2(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q8_0_impl<2, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q8_0_m4(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q8_0_impl<4, 1>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q8_0_m8(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q8_0_impl<8, 1>(W, X, Y, N, K, M); }

// =====================================================================
// Q4_K: 256 elems = 144 bytes (fp16 d, fp16 dmin, scales[12], qs[128])
// Exact GGML get_scale_min_k4 + coalesced warp-per-row (8 threads/superblock!)
// =====================================================================
__device__ __forceinline__ void get_scale_min_k4(int j, const uint8_t* q, uint8_t* sc, uint8_t* mn) {
    if (j < 4) {
        *sc = q[j] & 63;
        *mn = q[j + 4] & 63;
    } else {
        *sc = (q[j + 4] & 0x0f) | ((q[j - 4] >> 6) << 4);
        *mn = (q[j + 4] >> 4)   | ((q[j]     >> 6) << 4);
    }
}

template<int M_TILE, int N_ROWS_WARP>
__device__ __forceinline__ void gemm_q4_k_impl(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8; // number of 256-elem super-blocks
    const int nb = K >> 5;  // number of 32-elem Q8_1 blocks = nsb * 8
    const size_t row_bytes = (size_t)nsb * 144;
    const int warp_id = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    const int lane = threadIdx.x & 31;
    const int row0 = warp_id * N_ROWS_WARP;
    if (row0 >= N) return;

    float acc[N_ROWS_WARP][M_TILE];
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r)
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m)
            acc[r][m] = 0.0f;

    // 8 threads cooperate per super-block (4 super-blocks per warp step!)
    const int sb_off = lane >> 3;   // 0..3
    const int j      = lane & 7;    // sub-block 0..7 (32 elements each!)
    const int qs_off = (j >> 1) * 32;
    const int shift  = (j & 1) * 4;

    for (int sb0 = 0; sb0 < nsb; sb0 += 4) {
        int sb = sb0 + sb_off;
        if (sb >= nsb) break;
        int xb_idx = sb * 8 + j;

        int xq[M_TILE][8];
        float xd[M_TILE];
        float xs[M_TILE];
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            if (m < M) {
                const BlockQ8_1* xb = &X[(size_t)m * nb + xb_idx];
                xd[m] = xb->d;
                xs[m] = xb->s;
                #pragma unroll
                for (int i = 0; i < 8; ++i) xq[m][i] = xb->qs[i];
            } else {
                xd[m] = 0.0f;
                xs[m] = 0.0f;
            }
        }
        #pragma unroll
        for (int r = 0; r < N_ROWS_WARP; ++r) {
            int row = row0 + r;
            if (row >= N) continue;
            const uint8_t* bp = W + (size_t)row * row_bytes + (size_t)sb * 144;
            float d    = fp16_to_f32(rd_u16_unaligned(bp));
            float dmin = fp16_to_f32(rd_u16_unaligned(bp + 2));
            uint8_t sc, mn;
            get_scale_min_k4(j, bp + 4, &sc, &mn);
            float ds = d * (float)sc;
            float dm = dmin * (float)mn;
            const uint32_t* qp = (const uint32_t*)(bp + 16 + qs_off);
            int wq[8];
            #pragma unroll
            for (int i = 0; i < 8; ++i) {
                wq[i] = (int)((qp[i] >> shift) & 0x0f0f0f0fu);
            }
            #pragma unroll
            for (int m = 0; m < M_TILE; ++m) {
                int s = 0;
                #pragma unroll
                for (int i = 0; i < 8; ++i) s = dp4a_s32(wq[i], xq[m][i], s);
                acc[r][m] += ds * xd[m] * (float)s - dm * xs[m];
            }
        }
    }
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r) {
        int row = row0 + r;
        if (row >= N) continue;
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            float v = warp_sum(acc[r][m]);
            if (lane == 0 && m < M) Y[(size_t)m * N + row] = v;
        }
    }
}

extern "C" __global__ void gemm_q4_k_m1(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_k_impl<1, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q4_k_m2(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_k_impl<2, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q4_k_m4(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_k_impl<4, 1>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q4_k_m8(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q4_k_impl<8, 1>(W, X, Y, N, K, M); }

// =====================================================================
// Q6_K: 256 elems = 210 bytes (ql[128], qh[64], int8 scales[16], fp16 d)
// 16 threads per super-block (2 super-blocks per warp step), 16 elems/thread!
// =====================================================================
template<int M_TILE, int N_ROWS_WARP>
__device__ __forceinline__ void gemm_q6_k_impl(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nsb * 210;
    const int warp_id = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    const int lane = threadIdx.x & 31;
    const int row0 = warp_id * N_ROWS_WARP;
    if (row0 >= N) return;

    float acc[N_ROWS_WARP][M_TILE];
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r)
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m)
            acc[r][m] = 0.0f;

    // 16 threads/superblock -> each thread handles one 16-elem chunk!
    // sb_off in 0..1; sub in 0..15 (half = sub/8, group = (sub/2)%4, is = (sub%2))
    const int sb_off = lane >> 4;     // 0..1
    const int sub    = lane & 15;     // 0..15 (16 elements each!)
    const int half_i = sub >> 3;      // 0..1 (128 elements)
    const int grp    = (sub >> 1) & 3;// 0..3 (q1, q2, q3, q4)
    const int is_off = sub & 1;       // 0..1 (l = 0..15 or 16..31)
    const int ql_base = half_i * 64 + ((grp & 1) ? 32 : 0) + is_off * 16;
    const int qh_base = half_i * 32 + is_off * 16;
    const int ql_shift = (grp >= 2) ? 4 : 0;
    const int qh_shift = grp * 2;
    const int sc_idx   = half_i * 8 + grp * 2 + is_off;
    const int x_sub_in_sb = sub >> 1; // 0..7 (32-elem Q8_1 block)
    const int x_q_base    = is_off * 4; // 0 or 4 int32 words (16 elems)

    for (int sb0 = 0; sb0 < nsb; sb0 += 2) {
        int sb = sb0 + sb_off;
        if (sb >= nsb) break;
        int xb_idx = sb * 8 + x_sub_in_sb;
        int xq[M_TILE][4];
        float xd[M_TILE];
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            if (m < M) {
                const BlockQ8_1* xb = &X[(size_t)m * nb + xb_idx];
                xd[m] = xb->d;
                #pragma unroll
                for (int i = 0; i < 4; ++i) xq[m][i] = xb->qs[x_q_base + i];
            } else {
                xd[m] = 0.0f;
            }
        }
        #pragma unroll
        for (int r = 0; r < N_ROWS_WARP; ++r) {
            int row = row0 + r;
            if (row >= N) continue;
            const uint8_t* bp = W + (size_t)row * row_bytes + (size_t)sb * 210;
            const uint8_t* ql = bp + ql_base;
            const uint8_t* qh = bp + 128 + qh_base;
            int8_t sc = ((const int8_t*)(bp + 192))[sc_idx];
            float ds = fp16_to_f32(rd_u16_unaligned(bp + 208)) * (float)sc;
            int wq[4];
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                uint32_t vl = rd_u32_unaligned(ql + i * 4);
                uint32_t vh = rd_u32_unaligned(qh + i * 4);
                uint32_t lo4 = (vl >> ql_shift) & 0x0f0f0f0fu;
                uint32_t hi2 = ((vh >> qh_shift) & 0x03030303u) << 4;
                uint32_t q6 = lo4 | hi2; // 0..63 in each byte
                // Subtract 32 safely per byte (no cross-byte borrow since q6 >= 0 and we do int8 cast)
                int b0 = ((int)(q6 & 0xff) - 32) & 0xff;
                int b1 = ((int)((q6 >> 8) & 0xff) - 32) & 0xff;
                int b2 = ((int)((q6 >> 16) & 0xff) - 32) & 0xff;
                int b3 = ((int)((q6 >> 24) & 0xff) - 32) & 0xff;
                wq[i] = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
            }
            #pragma unroll
            for (int m = 0; m < M_TILE; ++m) {
                int s = 0;
                #pragma unroll
                for (int i = 0; i < 4; ++i) s = dp4a_s32(wq[i], xq[m][i], s);
                acc[r][m] += ds * xd[m] * (float)s;
            }
        }
    }
    #pragma unroll
    for (int r = 0; r < N_ROWS_WARP; ++r) {
        int row = row0 + r;
        if (row >= N) continue;
        #pragma unroll
        for (int m = 0; m < M_TILE; ++m) {
            float v = warp_sum(acc[r][m]);
            if (lane == 0 && m < M) Y[(size_t)m * N + row] = v;
        }
    }
}

extern "C" __global__ void gemm_q6_k_m1(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q6_k_impl<1, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q6_k_m2(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q6_k_impl<2, 2>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q6_k_m4(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q6_k_impl<4, 1>(W, X, Y, N, K, M); }
extern "C" __global__ void gemm_q6_k_m8(const uint8_t* W, const BlockQ8_1* X, float* Y, int N, int K, int M) { gemm_q6_k_impl<8, 1>(W, X, Y, N, K, M); }

// =====================================================================
// Fused Spark2.5 ops (ready for Step 4 full 36-layer engine)
// =====================================================================
extern "C" __global__ void embd_lookup_bf16(
    const uint16_t* __restrict__ table,
    const int* __restrict__ ids,
    float* __restrict__ out,
    int H, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int id = ids[m];
    int col = blockIdx.x * blockDim.x + threadIdx.x;
    if (col < H) {
        out[(size_t)m * H + col] = bf16_to_f32(table[(size_t)id * H + col]);
    }
}

extern "C" __global__ void rmsnorm_quant_q8_1(
    const float* __restrict__ x,
    const float* __restrict__ w,
    float* __restrict__ y_f32,
    BlockQ8_1* __restrict__ y_q8,
    int H, int M, float eps
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    const float* xr = x + (size_t)m * H;
    float ss = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float v = xr[i];
        ss += v * v;
    }
    ss = warp_sum(ss);
    __shared__ float smem[32];
    int lane = tid & 31;
    int wid = tid >> 5;
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        int nwarps = blockDim.x >> 5;
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v / (float)H + eps);
    }
    __syncthreads();
    float scale = smem[0];
    int nb = H >> 5;
    for (int i = tid; i < H; i += blockDim.x) {
        float y = xr[i] * scale * w[i];
        if (y_f32) y_f32[(size_t)m * H + i] = y;
    }
    // Quantize in 32-thread warp chunks directly into y_q8!
    int nwarps = blockDim.x >> 5;
    for (int b = wid; b < nb; b += nwarps) {
        int i = (b << 5) + lane;
        float v = xr[i] * scale * w[i];
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax / 127.0f;
        float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint8_t qb = (uint8_t)(int8_t)q;
        int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        BlockQ8_1* dst = &y_q8[(size_t)m * nb + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) {
            dst->d = d;
            dst->s = d * qs_sum;
        }
    }
}

extern "C" __global__ void geglu_tanh_quant_q8_1(
    const float* __restrict__ gate,
    const float* __restrict__ up,
    BlockQ8_1* __restrict__ out_q8,
    int H, int M
) {
    int nb = H >> 5;
    int idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    if (idx >= M * nb) return;
    int m = idx / nb;
    int b = idx - m * nb;
    int off = (b << 5) + lane;
    float g = gate[(size_t)m * H + off];
    float u = up[(size_t)m * H + off];
    // exact GELU using erff (matches torch F.gelu)
    float gelu_g = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f));
    float v = gelu_g * u;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id);
    if (q > 127) q = 127;
    if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint8_t qb = (uint8_t)(int8_t)q;
    int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    BlockQ8_1* dst = &out_q8[idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) {
        dst->d = d;
        dst->s = d * qs_sum;
    }
}

// =====================================================================
// Q8_0 M=8 fast aligned-load (__funnelshift_r) — vectorized X loads + evict-first W!
// =====================================================================
// Use __ldg for streaming W + X from L1/L2 (zero __syncthreads(), beats smem!)
extern "C" __global__ __launch_bounds__(128) void gemm_q8_0_m8_smem(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nb * 34;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int row = blockIdx.x * nwarps + wid;
    if (row >= N) return;

    const uint8_t* wrow = W + (size_t)row * row_bytes;
    float acc0=0, acc1=0, acc2=0, acc3=0, acc4=0, acc5=0, acc6=0, acc7=0;
    for (int b = lane; b < nb; b += 32) {
        const uint8_t* bp = wrow + (size_t)b * 34;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        uint64_t addr = (uint64_t)qs;
        int rem = (int)(addr & 3u);
        const uint32_t* ap = (const uint32_t*)(addr & ~(uint64_t)3u);
        int wq0, wq1, wq2, wq3, wq4, wq5, wq6, wq7;
        if (rem == 0) {
            wq0=(int)__ldg(ap+0); wq1=(int)__ldg(ap+1); wq2=(int)__ldg(ap+2); wq3=(int)__ldg(ap+3);
            wq4=(int)__ldg(ap+4); wq5=(int)__ldg(ap+5); wq6=(int)__ldg(ap+6); wq7=(int)__ldg(ap+7);
        } else {
            uint32_t sh = (uint32_t)(rem * 8);
            uint32_t u0=__ldg(ap+0),u1=__ldg(ap+1),u2=__ldg(ap+2),u3=__ldg(ap+3),u4=__ldg(ap+4),u5=__ldg(ap+5),u6=__ldg(ap+6),u7=__ldg(ap+7),u8=__ldg(ap+8);
            wq0=(int)__funnelshift_r(u0,u1,sh); wq1=(int)__funnelshift_r(u1,u2,sh);
            wq2=(int)__funnelshift_r(u2,u3,sh); wq3=(int)__funnelshift_r(u3,u4,sh);
            wq4=(int)__funnelshift_r(u4,u5,sh); wq5=(int)__funnelshift_r(u5,u6,sh);
            wq6=(int)__funnelshift_r(u6,u7,sh); wq7=(int)__funnelshift_r(u7,u8,sh);
        }
        #define Q8_NOSMEM(MI, ACC) \
            if (MI < M) { \
                const BlockQ8_1* xb = &X[(size_t)(MI) * nb + b]; \
                int s = 0; \
                s = dp4a_s32(wq0, xb->qs[0], s); s = dp4a_s32(wq1, xb->qs[1], s); \
                s = dp4a_s32(wq2, xb->qs[2], s); s = dp4a_s32(wq3, xb->qs[3], s); \
                s = dp4a_s32(wq4, xb->qs[4], s); s = dp4a_s32(wq5, xb->qs[5], s); \
                s = dp4a_s32(wq6, xb->qs[6], s); s = dp4a_s32(wq7, xb->qs[7], s); \
                ACC += dw * xb->d * (float)s; \
            }
        Q8_NOSMEM(0,acc0); Q8_NOSMEM(1,acc1); Q8_NOSMEM(2,acc2); Q8_NOSMEM(3,acc3);
        Q8_NOSMEM(4,acc4); Q8_NOSMEM(5,acc5); Q8_NOSMEM(6,acc6); Q8_NOSMEM(7,acc7);
        #undef Q8_NOSMEM
    }
    float v;
    v = warp_sum(acc0); if (lane == 0 && 0 < M) Y[(size_t)0 * N + row] = v;
    v = warp_sum(acc1); if (lane == 0 && 1 < M) Y[(size_t)1 * N + row] = v;
    v = warp_sum(acc2); if (lane == 0 && 2 < M) Y[(size_t)2 * N + row] = v;
    v = warp_sum(acc3); if (lane == 0 && 3 < M) Y[(size_t)3 * N + row] = v;
    v = warp_sum(acc4); if (lane == 0 && 4 < M) Y[(size_t)4 * N + row] = v;
    v = warp_sum(acc5); if (lane == 0 && 5 < M) Y[(size_t)5 * N + row] = v;
    v = warp_sum(acc6); if (lane == 0 && 6 < M) Y[(size_t)6 * N + row] = v;
    v = warp_sum(acc7); if (lane == 0 && 7 < M) Y[(size_t)7 * N + row] = v;
}

// =====================================================================
// Q8_0 M=8 ZERO-SPILL: process TWO M=4 halves? Even better:
// 1 thread handles 1 weight block across 8 X rows stored in shared mem!
// Plus uint2 / uint4 X loads!
// =====================================================================
extern "C" __global__ __launch_bounds__(128) void gemm_q8_0_m8_2row(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    // 1 warp handles 1 row; 8 warps? No, 4 warps = 128 thr. Each warp splits M into 2 passes?
    // Even faster for bandwidth: 2 ROWS per warp, load X ONCE into registers!
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nb * 34;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int row0 = (blockIdx.x * nwarps + wid) * 2;
    if (row0 >= N) return;
    const int row1 = row0 + 1;
    const bool has_r1 = row1 < N;

    float a0[8] = {0,0,0,0,0,0,0,0};
    float a1[8] = {0,0,0,0,0,0,0,0};
    for (int b = lane; b < nb; b += 32) {
        // Load W for row0 & row1 ONCE
        const uint8_t* p0 = W + (size_t)row0 * row_bytes + (size_t)b * 34;
        float d0 = fp16_to_f32(rd_u16_unaligned(p0));
        uint64_t ad0 = (uint64_t)(p0 + 2);
        const uint32_t* ap0 = (const uint32_t*)(ad0 & ~(uint64_t)3u);
        uint32_t s0 = (uint32_t)((ad0 & 3u) * 8);
        int w0[8];
        if (s0 == 0) {
            #pragma unroll
            for (int i = 0; i < 8; ++i) w0[i] = (int)__ldg(ap0 + i);
        } else {
            uint32_t u[9];
            #pragma unroll
            for (int i = 0; i < 9; ++i) u[i] = __ldg(ap0 + i);
            #pragma unroll
            for (int i = 0; i < 8; ++i) w0[i] = (int)__funnelshift_r(u[i], u[i + 1], s0);
        }
        float d1 = 0.0f;
        int w1[8];
        if (has_r1) {
            const uint8_t* p1 = W + (size_t)row1 * row_bytes + (size_t)b * 34;
            d1 = fp16_to_f32(rd_u16_unaligned(p1));
            uint64_t ad1 = (uint64_t)(p1 + 2);
            const uint32_t* ap1 = (const uint32_t*)(ad1 & ~(uint64_t)3u);
            uint32_t s1 = (uint32_t)((ad1 & 3u) * 8);
            if (s1 == 0) {
                #pragma unroll
                for (int i = 0; i < 8; ++i) w1[i] = (int)__ldg(ap1 + i);
            } else {
                uint32_t u[9];
                #pragma unroll
                for (int i = 0; i < 9; ++i) u[i] = __ldg(ap1 + i);
                #pragma unroll
                for (int i = 0; i < 8; ++i) w1[i] = (int)__funnelshift_r(u[i], u[i + 1], s1);
            }
        }
        #pragma unroll
        for (int m_i = 0; m_i < 8; ++m_i) {
            if (m_i < M) {
                const BlockQ8_1* xb = &X[(size_t)m_i * nb + b];
                float xd = __ldg(&xb->d);
                int qx0 = __ldg(&xb->qs[0]), qx1 = __ldg(&xb->qs[1]), qx2 = __ldg(&xb->qs[2]), qx3 = __ldg(&xb->qs[3]);
                int qx4 = __ldg(&xb->qs[4]), qx5 = __ldg(&xb->qs[5]), qx6 = __ldg(&xb->qs[6]), qx7 = __ldg(&xb->qs[7]);
                int t0 = 0;
                t0 = dp4a_s32(w0[0], qx0, t0); t0 = dp4a_s32(w0[1], qx1, t0);
                t0 = dp4a_s32(w0[2], qx2, t0); t0 = dp4a_s32(w0[3], qx3, t0);
                t0 = dp4a_s32(w0[4], qx4, t0); t0 = dp4a_s32(w0[5], qx5, t0);
                t0 = dp4a_s32(w0[6], qx6, t0); t0 = dp4a_s32(w0[7], qx7, t0);
                a0[m_i] += d0 * xd * (float)t0;
                if (has_r1) {
                    int t1 = 0;
                    t1 = dp4a_s32(w1[0], qx0, t1); t1 = dp4a_s32(w1[1], qx1, t1);
                    t1 = dp4a_s32(w1[2], qx2, t1); t1 = dp4a_s32(w1[3], qx3, t1);
                    t1 = dp4a_s32(w1[4], qx4, t1); t1 = dp4a_s32(w1[5], qx5, t1);
                    t1 = dp4a_s32(w1[6], qx6, t1); t1 = dp4a_s32(w1[7], qx7, t1);
                    a1[m_i] += d1 * xd * (float)t1;
                }
            }
        }
    }
    #pragma unroll
    for (int m_i = 0; m_i < 8; ++m_i) {
        float v0 = warp_sum(a0[m_i]);
        if (lane == 0 && m_i < M) Y[(size_t)m_i * N + row0] = v0;
        if (has_r1) {
            float v1 = warp_sum(a1[m_i]);
            if (lane == 0 && m_i < M) Y[(size_t)m_i * N + row1] = v1;
        }
    }
}

// =====================================================================
// Q4_0 M=8 fast zero-spill (1 block per lane, stream weights once!)
// =====================================================================
extern "C" __global__ void gemm_q4_0_m8_fast(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nb * 18;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int row = blockIdx.x * nwarps + wid;
    if (row >= N) return;

    const uint8_t* wrow = W + (size_t)row * row_bytes;
    float acc0 = 0.0f, acc1 = 0.0f, acc2 = 0.0f, acc3 = 0.0f;
    float acc4 = 0.0f, acc5 = 0.0f, acc6 = 0.0f, acc7 = 0.0f;

    for (int b = lane; b < nb; b += 32) {
        const uint8_t* bp = wrow + (size_t)b * 18;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        uint32_t v0 = rd_u32_unaligned(qs + 0);
        uint32_t v1 = rd_u32_unaligned(qs + 4);
        uint32_t v2 = rd_u32_unaligned(qs + 8);
        uint32_t v3 = rd_u32_unaligned(qs + 12);
        int lo0 = (int)(v0 & 0x0f0f0f0fu), hi0 = (int)((v0 >> 4) & 0x0f0f0f0fu);
        int lo1 = (int)(v1 & 0x0f0f0f0fu), hi1 = (int)((v1 >> 4) & 0x0f0f0f0fu);
        int lo2 = (int)(v2 & 0x0f0f0f0fu), hi2 = (int)((v2 >> 4) & 0x0f0f0f0fu);
        int lo3 = (int)(v3 & 0x0f0f0f0fu), hi3 = (int)((v3 >> 4) & 0x0f0f0f0fu);
        #define Q4_0_ROW(M_IDX, ACC) \
            if (M_IDX < M) { \
                const BlockQ8_1* xb = &X[(size_t)(M_IDX) * nb + b]; \
                int s = 0; \
                s = dp4a_s32(lo0, xb->qs[0], s); s = dp4a_s32(lo1, xb->qs[1], s); \
                s = dp4a_s32(lo2, xb->qs[2], s); s = dp4a_s32(lo3, xb->qs[3], s); \
                s = dp4a_s32(hi0, xb->qs[4], s); s = dp4a_s32(hi1, xb->qs[5], s); \
                s = dp4a_s32(hi2, xb->qs[6], s); s = dp4a_s32(hi3, xb->qs[7], s); \
                ACC += dw * (xb->d * (float)s - 8.0f * xb->s); \
            }
        Q4_0_ROW(0, acc0); Q4_0_ROW(1, acc1); Q4_0_ROW(2, acc2); Q4_0_ROW(3, acc3);
        Q4_0_ROW(4, acc4); Q4_0_ROW(5, acc5); Q4_0_ROW(6, acc6); Q4_0_ROW(7, acc7);
        #undef Q4_0_ROW
    }
    float v;
    v = warp_sum(acc0); if (lane == 0 && 0 < M) Y[(size_t)0 * N + row] = v;
    v = warp_sum(acc1); if (lane == 0 && 1 < M) Y[(size_t)1 * N + row] = v;
    v = warp_sum(acc2); if (lane == 0 && 2 < M) Y[(size_t)2 * N + row] = v;
    v = warp_sum(acc3); if (lane == 0 && 3 < M) Y[(size_t)3 * N + row] = v;
    v = warp_sum(acc4); if (lane == 0 && 4 < M) Y[(size_t)4 * N + row] = v;
    v = warp_sum(acc5); if (lane == 0 && 5 < M) Y[(size_t)5 * N + row] = v;
    v = warp_sum(acc6); if (lane == 0 && 6 < M) Y[(size_t)6 * N + row] = v;
    v = warp_sum(acc7); if (lane == 0 && 7 < M) Y[(size_t)7 * N + row] = v;
}

// =====================================================================
// COLD-VRAM M=8 SHARED-MEM X + ZERO-SPILL Q4_K / Q6_K / Q8_0 (Ada sm_89!)
// Every warp in the CTA reads X from shared mem (0 global X loads inside row loop,
// ~36 live regs instead of 105+!). Processes 16 superblocks/tile (Q4_K) or 32 blocks (Q8_0).
// =====================================================================
extern "C" __global__ __launch_bounds__(256) void gemm_q4_k_m8_smem(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    // Load X tile of 4 superblocks = 32 Q8_1 blocks * 8 rows = 256 BlockQ8_1 (10.2 KB smem!)
    __shared__ BlockQ8_1 sx[8][32];
    const int nsb = K >> 8;
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nsb * 144;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = tid & 31;
    const int row = blockIdx.x * nwarps + wid;
    const int sb_off = lane >> 3;   // 0..3
    const int j      = lane & 7;    // 0..7
    const int qs_off = (j >> 1) * 32;
    const int shift  = (j & 1) * 4;
    const uint8_t* wrow = W + (size_t)row * row_bytes;

    float a0=0, a1=0, a2=0, a3=0, a4=0, a5=0, a6=0, a7=0;
    for (int sb0 = 0; sb0 < nsb; sb0 += 4) {
        // Cooperatively load [M, 32] Q8_1 blocks into sx (256 threads = 1 block per thread!)
        int blk_rel = tid & 31;
        int m_ld    = tid >> 5;
        int xb_g    = sb0 * 8 + blk_rel;
        if (m_ld < M && xb_g < nb) {
            sx[m_ld][blk_rel] = X[(size_t)m_ld * nb + xb_g];
        }
        __syncthreads();

        int sb = sb0 + sb_off;
        if (row < N && sb < nsb) {
            const uint8_t* bp = wrow + (size_t)sb * 144;
            float d    = fp16_to_f32(rd_u16_unaligned(bp));
            float dmin = fp16_to_f32(rd_u16_unaligned(bp + 2));
            uint8_t sc, mn;
            get_scale_min_k4(j, bp + 4, &sc, &mn);
            float ds = d * (float)sc;
            float dm = dmin * (float)mn;
            const uint32_t* qp = (const uint32_t*)(bp + 16 + qs_off);
            int wq0 = (int)((__ldg(qp + 0) >> shift) & 0x0f0f0f0fu);
            int wq1 = (int)((__ldg(qp + 1) >> shift) & 0x0f0f0f0fu);
            int wq2 = (int)((__ldg(qp + 2) >> shift) & 0x0f0f0f0fu);
            int wq3 = (int)((__ldg(qp + 3) >> shift) & 0x0f0f0f0fu);
            int wq4 = (int)((__ldg(qp + 4) >> shift) & 0x0f0f0f0fu);
            int wq5 = (int)((__ldg(qp + 5) >> shift) & 0x0f0f0f0fu);
            int wq6 = (int)((__ldg(qp + 6) >> shift) & 0x0f0f0f0fu);
            int wq7 = (int)((__ldg(qp + 7) >> shift) & 0x0f0f0f0fu);
            #define Q4KS_M(MI, ACC) \
                if (MI < M) { \
                    const BlockQ8_1* xb = &sx[MI][lane]; \
                    int s = 0; \
                    s = dp4a_s32(wq0, xb->qs[0], s); s = dp4a_s32(wq1, xb->qs[1], s); \
                    s = dp4a_s32(wq2, xb->qs[2], s); s = dp4a_s32(wq3, xb->qs[3], s); \
                    s = dp4a_s32(wq4, xb->qs[4], s); s = dp4a_s32(wq5, xb->qs[5], s); \
                    s = dp4a_s32(wq6, xb->qs[6], s); s = dp4a_s32(wq7, xb->qs[7], s); \
                    ACC += ds * xb->d * (float)s - dm * xb->s; \
                }
            Q4KS_M(0,a0); Q4KS_M(1,a1); Q4KS_M(2,a2); Q4KS_M(3,a3);
            Q4KS_M(4,a4); Q4KS_M(5,a5); Q4KS_M(6,a6); Q4KS_M(7,a7);
            #undef Q4KS_M
        }
        __syncthreads();
    }
    if (row < N) {
        float v;
        v = warp_sum(a0); if (lane == 0 && 0 < M) Y[(size_t)0 * N + row] = v;
        v = warp_sum(a1); if (lane == 0 && 1 < M) Y[(size_t)1 * N + row] = v;
        v = warp_sum(a2); if (lane == 0 && 2 < M) Y[(size_t)2 * N + row] = v;
        v = warp_sum(a3); if (lane == 0 && 3 < M) Y[(size_t)3 * N + row] = v;
        v = warp_sum(a4); if (lane == 0 && 4 < M) Y[(size_t)4 * N + row] = v;
        v = warp_sum(a5); if (lane == 0 && 5 < M) Y[(size_t)5 * N + row] = v;
        v = warp_sum(a6); if (lane == 0 && 6 < M) Y[(size_t)6 * N + row] = v;
        v = warp_sum(a7); if (lane == 0 && 7 < M) Y[(size_t)7 * N + row] = v;
    }
}

extern "C" __global__ __launch_bounds__(256) void gemm_q6_k_m8_smem(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    // 2 superblocks/tile = 16 Q8_1 blocks * 8 rows = 128 BlockQ8_1 (5.1 KB smem!)
    __shared__ BlockQ8_1 sx[8][16];
    const int nsb = K >> 8;
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nsb * 210;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = tid & 31;
    const int row = blockIdx.x * nwarps + wid;
    const int sb_off = lane >> 4;
    const int sub    = lane & 15;
    const int half_i = sub >> 3;
    const int grp    = (sub >> 1) & 3;
    const int is_off = sub & 1;
    const int ql_base = half_i * 64 + ((grp & 1) ? 32 : 0) + is_off * 16;
    const int qh_base = half_i * 32 + is_off * 16;
    const int ql_shift = (grp >= 2) ? 4 : 0;
    const int qh_shift = grp * 2;
    const int sc_idx   = half_i * 8 + grp * 2 + is_off;
    const int x_sub_smem = sb_off * 8 + (sub >> 1);
    const int x_q_base = is_off * 4;
    const uint8_t* wrow = W + (size_t)row * row_bytes;

    float a0=0, a1=0, a2=0, a3=0, a4=0, a5=0, a6=0, a7=0;
    for (int sb0 = 0; sb0 < nsb; sb0 += 2) {
        if (tid < 128) {
            int br = tid & 15;
            int ml = tid >> 4;
            int xg = sb0 * 8 + br;
            if (ml < M && xg < nb) sx[ml][br] = X[(size_t)ml * nb + xg];
        }
        __syncthreads();
        int sb = sb0 + sb_off;
        if (row < N && sb < nsb) {
            const uint8_t* bp = wrow + (size_t)sb * 210;
            const uint8_t* ql = bp + ql_base;
            const uint8_t* qh = bp + 128 + qh_base;
            int8_t sc = ((const int8_t*)(bp + 192))[sc_idx];
            float ds = fp16_to_f32(rd_u16_unaligned(bp + 208)) * (float)sc;
            int wq[4];
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                uint32_t vl = rd_u32_unaligned(ql + i * 4);
                uint32_t vh = rd_u32_unaligned(qh + i * 4);
                uint32_t q6 = ((vl >> ql_shift) & 0x0f0f0f0fu) | (((vh >> qh_shift) & 0x03030303u) << 4);
                int b0 = ((int)(q6 & 0xff) - 32) & 0xff;
                int b1 = ((int)((q6 >> 8) & 0xff) - 32) & 0xff;
                int b2 = ((int)((q6 >> 16) & 0xff) - 32) & 0xff;
                int b3 = ((int)((q6 >> 24) & 0xff) - 32) & 0xff;
                wq[i] = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
            }
            #define Q6KS_M(MI, ACC) \
                if (MI < M) { \
                    const BlockQ8_1* xb = &sx[MI][x_sub_smem]; \
                    int s = 0; \
                    s = dp4a_s32(wq[0], xb->qs[x_q_base + 0], s); \
                    s = dp4a_s32(wq[1], xb->qs[x_q_base + 1], s); \
                    s = dp4a_s32(wq[2], xb->qs[x_q_base + 2], s); \
                    s = dp4a_s32(wq[3], xb->qs[x_q_base + 3], s); \
                    ACC += ds * xb->d * (float)s; \
                }
            Q6KS_M(0,a0); Q6KS_M(1,a1); Q6KS_M(2,a2); Q6KS_M(3,a3);
            Q6KS_M(4,a4); Q6KS_M(5,a5); Q6KS_M(6,a6); Q6KS_M(7,a7);
            #undef Q6KS_M
        }
        __syncthreads();
    }
    if (row < N) {
        float v;
        v = warp_sum(a0); if (lane == 0 && 0 < M) Y[(size_t)0 * N + row] = v;
        v = warp_sum(a1); if (lane == 0 && 1 < M) Y[(size_t)1 * N + row] = v;
        v = warp_sum(a2); if (lane == 0 && 2 < M) Y[(size_t)2 * N + row] = v;
        v = warp_sum(a3); if (lane == 0 && 3 < M) Y[(size_t)3 * N + row] = v;
        v = warp_sum(a4); if (lane == 0 && 4 < M) Y[(size_t)4 * N + row] = v;
        v = warp_sum(a5); if (lane == 0 && 5 < M) Y[(size_t)5 * N + row] = v;
        v = warp_sum(a6); if (lane == 0 && 6 < M) Y[(size_t)6 * N + row] = v;
        v = warp_sum(a7); if (lane == 0 && 7 < M) Y[(size_t)7 * N + row] = v;
    }
}

extern "C" __global__ void gemm_q4_k_m8_fast(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nsb * 144;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int row = blockIdx.x * nwarps + wid;
    if (row >= N) return;

    const int sb_off = lane >> 3;
    const int j      = lane & 7;
    const int qs_off = (j >> 1) * 32;
    const int shift  = (j & 1) * 4;
    const uint8_t* wrow = W + (size_t)row * row_bytes;
    float acc0 = 0.0f, acc1 = 0.0f, acc2 = 0.0f, acc3 = 0.0f;
    float acc4 = 0.0f, acc5 = 0.0f, acc6 = 0.0f, acc7 = 0.0f;

    for (int sb0 = 0; sb0 < nsb; sb0 += 4) {
        int sb = sb0 + sb_off;
        if (sb >= nsb) break;
        int xb_idx = sb * 8 + j;
        const uint8_t* bp = wrow + (size_t)sb * 144;
        float d    = fp16_to_f32(rd_u16_unaligned(bp));
        float dmin = fp16_to_f32(rd_u16_unaligned(bp + 2));
        uint8_t sc, mn;
        get_scale_min_k4(j, bp + 4, &sc, &mn);
        float ds = d * (float)sc;
        float dm = dmin * (float)mn;
        const uint32_t* qp = (const uint32_t*)(bp + 16 + qs_off);
        int wq0 = (int)((qp[0] >> shift) & 0x0f0f0f0fu);
        int wq1 = (int)((qp[1] >> shift) & 0x0f0f0f0fu);
        int wq2 = (int)((qp[2] >> shift) & 0x0f0f0f0fu);
        int wq3 = (int)((qp[3] >> shift) & 0x0f0f0f0fu);
        int wq4 = (int)((qp[4] >> shift) & 0x0f0f0f0fu);
        int wq5 = (int)((qp[5] >> shift) & 0x0f0f0f0fu);
        int wq6 = (int)((qp[6] >> shift) & 0x0f0f0f0fu);
        int wq7 = (int)((qp[7] >> shift) & 0x0f0f0f0fu);
        #define Q4K_ROW(M_IDX, ACC) \
            if (M_IDX < M) { \
                const BlockQ8_1* xb = &X[(size_t)(M_IDX) * nb + xb_idx]; \
                int s = 0; \
                s = dp4a_s32(wq0, xb->qs[0], s); s = dp4a_s32(wq1, xb->qs[1], s); \
                s = dp4a_s32(wq2, xb->qs[2], s); s = dp4a_s32(wq3, xb->qs[3], s); \
                s = dp4a_s32(wq4, xb->qs[4], s); s = dp4a_s32(wq5, xb->qs[5], s); \
                s = dp4a_s32(wq6, xb->qs[6], s); s = dp4a_s32(wq7, xb->qs[7], s); \
                ACC += ds * xb->d * (float)s - dm * xb->s; \
            }
        Q4K_ROW(0, acc0); Q4K_ROW(1, acc1); Q4K_ROW(2, acc2); Q4K_ROW(3, acc3);
        Q4K_ROW(4, acc4); Q4K_ROW(5, acc5); Q4K_ROW(6, acc6); Q4K_ROW(7, acc7);
        #undef Q4K_ROW
    }
    float v;
    v = warp_sum(acc0); if (lane == 0 && 0 < M) Y[(size_t)0 * N + row] = v;
    v = warp_sum(acc1); if (lane == 0 && 1 < M) Y[(size_t)1 * N + row] = v;
    v = warp_sum(acc2); if (lane == 0 && 2 < M) Y[(size_t)2 * N + row] = v;
    v = warp_sum(acc3); if (lane == 0 && 3 < M) Y[(size_t)3 * N + row] = v;
    v = warp_sum(acc4); if (lane == 0 && 4 < M) Y[(size_t)4 * N + row] = v;
    v = warp_sum(acc5); if (lane == 0 && 5 < M) Y[(size_t)5 * N + row] = v;
    v = warp_sum(acc6); if (lane == 0 && 6 < M) Y[(size_t)6 * N + row] = v;
    v = warp_sum(acc7); if (lane == 0 && 7 < M) Y[(size_t)7 * N + row] = v;
}

extern "C" __global__ void gemm_q6_k_m8_fast(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nsb * 210;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int row = blockIdx.x * nwarps + wid;
    if (row >= N) return;

    const int sb_off = lane >> 4;
    const int sub    = lane & 15;
    const int half_i = sub >> 3;
    const int grp    = (sub >> 1) & 3;
    const int is_off = sub & 1;
    const int ql_base = half_i * 64 + ((grp & 1) ? 32 : 0) + is_off * 16;
    const int qh_base = half_i * 32 + is_off * 16;
    const int ql_shift = (grp >= 2) ? 4 : 0;
    const int qh_shift = grp * 2;
    const int sc_idx   = half_i * 8 + grp * 2 + is_off;
    const int x_sub_in_sb = sub >> 1;
    const int x_q_base    = is_off * 4;
    const uint8_t* wrow = W + (size_t)row * row_bytes;
    float acc0 = 0.0f, acc1 = 0.0f, acc2 = 0.0f, acc3 = 0.0f;
    float acc4 = 0.0f, acc5 = 0.0f, acc6 = 0.0f, acc7 = 0.0f;

    for (int sb0 = 0; sb0 < nsb; sb0 += 2) {
        int sb = sb0 + sb_off;
        if (sb >= nsb) break;
        int xb_idx = sb * 8 + x_sub_in_sb;
        const uint8_t* bp = wrow + (size_t)sb * 210;
        const uint8_t* ql = bp + ql_base;
        const uint8_t* qh = bp + 128 + qh_base;
        int8_t sc = ((const int8_t*)(bp + 192))[sc_idx];
        float ds = fp16_to_f32(rd_u16_unaligned(bp + 208)) * (float)sc;
        int wq[4];
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            uint32_t vl = rd_u32_unaligned(ql + i * 4);
            uint32_t vh = rd_u32_unaligned(qh + i * 4);
            uint32_t q6 = ((vl >> ql_shift) & 0x0f0f0f0fu) | (((vh >> qh_shift) & 0x03030303u) << 4);
            int b0 = ((int)(q6 & 0xff) - 32) & 0xff;
            int b1 = ((int)((q6 >> 8) & 0xff) - 32) & 0xff;
            int b2 = ((int)((q6 >> 16) & 0xff) - 32) & 0xff;
            int b3 = ((int)((q6 >> 24) & 0xff) - 32) & 0xff;
            wq[i] = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        }
        #define Q6K_ROW(M_IDX, ACC) \
            if (M_IDX < M) { \
                const BlockQ8_1* xb = &X[(size_t)(M_IDX) * nb + xb_idx]; \
                int s = 0; \
                s = dp4a_s32(wq[0], xb->qs[x_q_base + 0], s); \
                s = dp4a_s32(wq[1], xb->qs[x_q_base + 1], s); \
                s = dp4a_s32(wq[2], xb->qs[x_q_base + 2], s); \
                s = dp4a_s32(wq[3], xb->qs[x_q_base + 3], s); \
                ACC += ds * xb->d * (float)s; \
            }
        Q6K_ROW(0, acc0); Q6K_ROW(1, acc1); Q6K_ROW(2, acc2); Q6K_ROW(3, acc3);
        Q6K_ROW(4, acc4); Q6K_ROW(5, acc5); Q6K_ROW(6, acc6); Q6K_ROW(7, acc7);
        #undef Q6K_ROW
    }
    float v;
    v = warp_sum(acc0); if (lane == 0 && 0 < M) Y[(size_t)0 * N + row] = v;
    v = warp_sum(acc1); if (lane == 0 && 1 < M) Y[(size_t)1 * N + row] = v;
    v = warp_sum(acc2); if (lane == 0 && 2 < M) Y[(size_t)2 * N + row] = v;
    v = warp_sum(acc3); if (lane == 0 && 3 < M) Y[(size_t)3 * N + row] = v;
    v = warp_sum(acc4); if (lane == 0 && 4 < M) Y[(size_t)4 * N + row] = v;
    v = warp_sum(acc5); if (lane == 0 && 5 < M) Y[(size_t)5 * N + row] = v;
    v = warp_sum(acc6); if (lane == 0 && 6 < M) Y[(size_t)6 * N + row] = v;
    v = warp_sum(acc7); if (lane == 0 && 7 < M) Y[(size_t)7 * N + row] = v;
}

// =====================================================================
// FUSED Q4_K FFN: gate_proj + up_proj + exact GELU + Q8_1 quant in ONE launch!
// Reads d_xq8 ONCE for BOTH gate & up! Kills 72 launches & 23.6 MB/step!
// 1 CTA = 1 Q8_1 output block (32 consecutive FFN rows), 256 thr (8 warps).
// Each warp computes 4 rows (wave of 1 row x 4) -> 32 outputs in smem -> Q8_1!
// =====================================================================
template<int M_MAX>
__device__ __forceinline__ void fused_ffn_q4k_impl(
    const uint8_t* __restrict__ Wg,
    const uint8_t* __restrict__ Wu,
    const BlockQ8_1* __restrict__ X,
    BlockQ8_1* __restrict__ out_q8,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nsb * 144;
    const int blk_out = blockIdx.x;          // 0..(N/32 - 1)
    const int row0 = blk_out * 32;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;                // 0..7
    const int lane = tid & 31;               // 0..31
    const int sb_off = lane >> 3;
    const int j      = lane & 7;
    const int qs_off = (j >> 1) * 32;
    const int shift  = (j & 1) * 4;

    __shared__ float s_val[M_MAX][32];

    for (int sub = 0; sub < 4; ++sub) {
        int r_rel = wid * 4 + sub;           // 0..31
        int row = row0 + r_rel;
        if (row >= N) continue;
        float gacc[M_MAX];
        float uacc[M_MAX];
        #pragma unroll
        for (int m = 0; m < M_MAX; ++m) { gacc[m] = 0.0f; uacc[m] = 0.0f; }

        const uint8_t* wgr = Wg + (size_t)row * row_bytes;
        const uint8_t* wur = Wu + (size_t)row * row_bytes;

        for (int sb0 = 0; sb0 < nsb; sb0 += 4) {
            int sb = sb0 + sb_off;
            if (sb >= nsb) break;
            int xb_idx = sb * 8 + j;
            const uint8_t* bg = wgr + (size_t)sb * 144;
            const uint8_t* bu = wur + (size_t)sb * 144;
            float dg = fp16_to_f32(rd_u16_unaligned(bg)), dmg = fp16_to_f32(rd_u16_unaligned(bg + 2));
            float du = fp16_to_f32(rd_u16_unaligned(bu)), dmu = fp16_to_f32(rd_u16_unaligned(bu + 2));
            uint8_t scg, mng, scu, mnu;
            get_scale_min_k4(j, bg + 4, &scg, &mng);
            get_scale_min_k4(j, bu + 4, &scu, &mnu);
            float dsg = dg * (float)scg, dmg_s = dmg * (float)mng;
            float dsu = du * (float)scu, dmu_s = dmu * (float)mnu;
            const uint32_t* qgp = (const uint32_t*)(bg + 16 + qs_off);
            const uint32_t* qup = (const uint32_t*)(bu + 16 + qs_off);
            int wg[8], wu[8];
            #pragma unroll
            for (int i = 0; i < 8; ++i) {
                wg[i] = (int)((__ldg(qgp + i) >> shift) & 0x0f0f0f0fu);
                wu[i] = (int)((__ldg(qup + i) >> shift) & 0x0f0f0f0fu);
            }
            #pragma unroll
            for (int m = 0; m < M_MAX; ++m) {
                if (m < M) {
                    const BlockQ8_1* xb = &X[(size_t)m * nb + xb_idx];
                    int sg = 0, su = 0;
                    #pragma unroll
                    for (int i = 0; i < 8; ++i) {
                        int xq = __ldg(&xb->qs[i]);
                        sg = dp4a_s32(wg[i], xq, sg);
                        su = dp4a_s32(wu[i], xq, su);
                    }
                    float xd = __ldg(&xb->d);
                    float xs = __ldg(&xb->s);
                    gacc[m] += dsg * xd * (float)sg - dmg_s * xs;
                    uacc[m] += dsu * xd * (float)su - dmu_s * xs;
                }
            }
        }
        #pragma unroll
        for (int m = 0; m < M_MAX; ++m) {
            float gv = warp_sum(gacc[m]);
            float uv = warp_sum(uacc[m]);
            if (lane == 0 && m < M) {
                float gelu_g = 0.5f * gv * (1.0f + erff(gv * 0.7071067811865476f));
                s_val[m][r_rel] = gelu_g * uv;
            }
        }
    }
    __syncthreads();
    int nb_out = N >> 5;
    for (int m = wid; m < M; m += 8) {
        float v = s_val[m][lane];
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax / 127.0f;
        float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id);
        if (q > 127) q = 127; if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint8_t qb = (uint8_t)(int8_t)q;
        int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        BlockQ8_1* dst = &out_q8[(size_t)m * nb_out + blk_out];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
    }
}

extern "C" __global__ void fused_ffn_q4k_m1(const uint8_t* Wg, const uint8_t* Wu, const BlockQ8_1* X, BlockQ8_1* out, int N, int K, int M) {
    fused_ffn_q4k_impl<1>(Wg, Wu, X, out, N, K, M);
}
extern "C" __global__ void fused_ffn_q4k_m4(const uint8_t* Wg, const uint8_t* Wu, const BlockQ8_1* X, BlockQ8_1* out, int N, int K, int M) {
    fused_ffn_q4k_impl<4>(Wg, Wu, X, out, N, K, M);
}
extern "C" __global__ void fused_ffn_q4k_m8(const uint8_t* Wg, const uint8_t* Wu, const BlockQ8_1* X, BlockQ8_1* out, int N, int K, int M) {
    fused_ffn_q4k_impl<8>(Wg, Wu, X, out, N, K, M);
}

extern "C" __global__ void residual_add_f32(float* __restrict__ x, const float* __restrict__ y, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) x[i] += y[i];
}

// =====================================================================
// Fused BF16 gate projection [M, H] x [16, H]^T -> sigmoid gate [M, 16]
// =====================================================================
extern "C" __global__ void gate_proj_sigmoid_bf16(
    const uint16_t* __restrict__ W,
    const float* __restrict__ X,
    float* __restrict__ G,
    int H, int N, int M
) {
    int m = blockIdx.y;
    int wid = threadIdx.x >> 5;
    int nwarps = blockDim.x >> 5;
    int lane = threadIdx.x & 31;
    int row = blockIdx.x * nwarps + wid;
    if (m >= M || row >= N) return;
    const uint16_t* wr = W + (size_t)row * H;
    const float* xr = X + (size_t)m * H;
    float acc = 0.0f;
    for (int i = lane; i < H; i += 32) {
        acc += bf16_to_f32(wr[i]) * xr[i];
    }
    acc = warp_sum(acc);
    if (lane == 0) {
        G[(size_t)m * N + row] = 1.0f / (1.0f + expf(-acc));
    }
}

// =====================================================================
// Fused Partial RoPE + F16 KV Cache Write (supports sliding ring + full)
// QKV layout per row m: [Q: 16*256=4096 | K: 4*256=1024 | V: 4*256=1024]
// =====================================================================
__device__ __forceinline__ uint16_t f32_to_fp16(float f) {
    uint16_t h;
    asm volatile("cvt.rn.f16.f32 %0, %1;" : "=h"(h) : "f"(f));
    return h;
}

extern "C" __global__ void rope_kv_write_f16(
    float* __restrict__ QKV,         // [M, 6144], Q modified in-place
    uint16_t* __restrict__ K_cache,  // [cap, 4 * 256]
    uint16_t* __restrict__ V_cache,  // [cap, 4 * 256]
    const int* __restrict__ pos_ptr, // device scalar: base position
    int M,
    int cap,                         // 512 for sliding, max_ctx for full
    int is_sliding,
    int rope_dim,                    // 256 for sliding, 64 for full
    float rope_theta
) {
    // 1 block per (m, head) for Q (0..15) or K/V (16..19)
    int m = blockIdx.y;
    int h = blockIdx.x; // 0..19 (0..15 = Q, 16..19 = K/V)
    if (m >= M) return;
    int tid = threadIdx.x; // 0..255 (head_dim = 256)
    int pos = *pos_ptr + m;
    int half_rd = rope_dim >> 1;
    const int Q_DIM = 4096;
    const int KV_DIM = 1024;
    const int QKV_DIM = 6144;
    float* row = QKV + (size_t)m * QKV_DIM;

    if (h < 16) {
        float* qh = row + h * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn;
            __sincosf(ang, &sn, &cs);
            float x1 = qh[tid];
            float x2 = qh[tid + half_rd];
            qh[tid]           = x1 * cs - x2 * sn;
            qh[tid + half_rd] = x2 * cs + x1 * sn;
        }
    } else {
        int kh = h - 16; // 0..3
        int slot = is_sliding ? (pos & (cap - 1)) : pos;
        float* kh_ptr = row + Q_DIM + kh * 256;
        float* vh_ptr = row + Q_DIM + KV_DIM + kh * 256;
        uint16_t* kc = K_cache + (size_t)slot * KV_DIM + kh * 256;
        uint16_t* vc = V_cache + (size_t)slot * KV_DIM + kh * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn;
            __sincosf(ang, &sn, &cs);
            float x1 = kh_ptr[tid];
            float x2 = kh_ptr[tid + half_rd];
            kc[tid]           = f32_to_fp16(x1 * cs - x2 * sn);
            kc[tid + half_rd] = f32_to_fp16(x2 * cs + x1 * sn);
        } else if (tid >= rope_dim) {
            kc[tid] = f32_to_fp16(kh_ptr[tid]);
        }
        vc[tid] = f32_to_fp16(vh_ptr[tid]);
    }
}

// =====================================================================
// Fused GQA (16Q / 4KV, D=256) Online-Softmax Decode + Sigmoid Gate + Q8_1 Quant
// Supports M = 1..8 causal queries in a single launch!
// 1 CTA per (m, q_head) = 16 * M CTAs; 256 threads (8 warps) per CTA.
// =====================================================================
extern "C" __global__ void attn_gqa_gated_quant_q8_1(
    const float* __restrict__ QKV,    // [M, 6144]
    const uint16_t* __restrict__ Kc,  // [cap, 1024]
    const uint16_t* __restrict__ Vc,  // [cap, 1024]
    const float* __restrict__ gate,   // [M, 16] already sigmoid'd
    BlockQ8_1* __restrict__ out_q8,   // [M, 4096/32]
    const int* __restrict__ pos_ptr,  // base position
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x; // 0..15
    const int m  = blockIdx.y; // 0..M-1
    if (m >= M) return;
    const int kvh = qh >> 2;   // 0..3 (4:1 GQA)
    const int tid = threadIdx.x; // 0..255
    const int lane = tid & 31;
    const int wid  = tid >> 5;   // 0..7 (8 warps -> 8 Q8_1 blocks of 32!)
    const int pos_q = *pos_ptr + m;

    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p   = pos_q + 1;
    const float scale = 0.0625f; // 1 / sqrt(256)

    // Store q in shared mem for fast dot products across all 8 warps?
    // Even faster: each thread holds its OWN q_val = Q[tid] and each warp reduces dot via warp_sum + 8-warp smem sum!
    __shared__ float q_s[256];
    __shared__ float w_red[8];
    __shared__ float m_s;
    __shared__ float l_s;
    q_s[tid] = QKV[(size_t)m * 6144 + qh * 256 + tid] * scale;
    if (tid == 0) {
        m_s = -1e30f;
        l_s = 0.0f;
    }
    __syncthreads();

    float q_my = q_s[tid];
    float acc = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;

    const int KV_DIM = 1024;
    for (int p = start_p; p < end_p; ++p) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        const uint16_t* kp = Kc + (size_t)slot * KV_DIM + kvh * 256;
        const uint16_t* vp = Vc + (size_t)slot * KV_DIM + kvh * 256;
        float prod = q_my * fp16_to_f32(kp[tid]);
        prod = warp_sum(prod);
        if (lane == 0) w_red[wid] = prod;
        __syncthreads();
        float dot = 0.0f;
        #pragma unroll
        for (int i = 0; i < 8; ++i) dot += w_red[i];
        float m_new = fmaxf(m_run, dot);
        float alpha = expf(m_run - m_new);
        float beta  = expf(dot - m_new);
        l_run = l_run * alpha + beta;
        acc = acc * alpha + beta * fp16_to_f32(vp[tid]);
        m_run = m_new;
        __syncthreads();
    }

    float g = gate[(size_t)m * 16 + qh];
    float v = (acc / fmaxf(l_run, 1e-30f)) * g;

    // Directly quantize 32-elem chunk per warp (8 warps = 256 elems = 8 Q8_1 blocks!)
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id);
    if (q > 127) q = 127;
    if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint8_t qb = (uint8_t)(int8_t)q;
    int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    int b_idx = qh * 8 + wid;
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + b_idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) {
        dst->d = d;
        dst->s = d * qs_sum;
    }
}

// =====================================================================
// Copy hidden state slice into DSpark target layer buffer [M, 5, H]
// =====================================================================
extern "C" __global__ void copy_layer_inp(
    const float* __restrict__ x,   // [M, H]
    float* __restrict__ dst,       // [M, 5 * H]
    int H, int M, int slot_idx
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    int m = blockIdx.y;
    if (m < M && i < H) {
        dst[(size_t)m * (5 * H) + (size_t)slot_idx * H + i] = x[(size_t)m * H + i];
    }
}

// =====================================================================
// Fast 2-stage GPU argmax over logits [M, V]
// =====================================================================
extern "C" __global__ void argmax_f32_stage1(
    const float* __restrict__ logits,
    float* __restrict__ part_val,
    int* __restrict__ part_idx,
    int V, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int bid = blockIdx.x;
    const float* row = logits + (size_t)m * V;
    float best_v = -1e30f;
    int best_i = 0;
    for (int i = bid * blockDim.x + tid; i < V; i += gridDim.x * blockDim.x) {
        float v = row[i];
        if (v > best_v) { best_v = v; best_i = i; }
    }
    // warp reduce
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, best_v, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_i, off);
        if (ov > best_v) { best_v = ov; best_i = oi; }
    }
    __shared__ float sv[8];
    __shared__ int   si[8];
    int wid = tid >> 5;
    int lane = tid & 31;
    if (lane == 0) { sv[wid] = best_v; si[wid] = best_i; }
    __syncthreads();
    if (wid == 0) {
        float bv = (lane < (blockDim.x >> 5)) ? sv[lane] : -1e30f;
        int   bi = (lane < (blockDim.x >> 5)) ? si[lane] : 0;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, bv, off);
            int   oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (ov > bv) { bv = ov; bi = oi; }
        }
        if (lane == 0) {
            part_val[(size_t)m * gridDim.x + bid] = bv;
            part_idx[(size_t)m * gridDim.x + bid] = bi;
        }
    }
}

extern "C" __global__ void argmax_f32_stage2(
    const float* __restrict__ part_val,
    const int* __restrict__ part_idx,
    int* __restrict__ out_ids,
    int n_parts, int M
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    float bv = -1e30f;
    int bi = 0;
    for (int i = tid; i < n_parts; i += blockDim.x) {
        float v = part_val[(size_t)m * n_parts + i];
        int   id = part_idx[(size_t)m * n_parts + i];
        if (v > bv) { bv = v; bi = id; }
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, bv, off);
        int   oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (ov > bv) { bv = ov; bi = oi; }
    }
    if (tid == 0) out_ids[m] = bi;
}

extern "C" __global__ void inc_pos_scalar(int* __restrict__ pos_ptr, int delta) {
    if (threadIdx.x == 0 && blockIdx.x == 0) *pos_ptr += delta;
}

// Non-quantized RMSNorm for tiny final step if needed
extern "C" __global__ void attn_gqa_kv_only_copy_pos(int* __restrict__ dst_pos, int val) {
    if (threadIdx.x == 0 && blockIdx.x == 0) *dst_pos = val;
}

// Copy single row of token_embd for next step (for M=1 CUDA graph self-loop!)
extern "C" __global__ void copy_embd_next_bf16(
    const uint16_t* __restrict__ table,
    const int* __restrict__ tok_id,
    float* __restrict__ out,
    int H
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < H) out[i] = bf16_to_f32(table[(size_t)tok_id[0] * H + i]);
}

// =====================================================================
// GPU-side stochastic sampling (Gumbel-Max trick + temp + repeat penalty!)
// Equivalent to exact categorical sampling from softmax(logits / temp)
// in ONE single-pass parallel reduction — zero sorting, zero 512 KB D2H copy!
// Supports optional top_k-free Gumbel-max with repeat penalty on recent window.
// =====================================================================
__device__ __forceinline__ float philox_u01(uint64_t seed, uint32_t idx) {
    uint64_t x = seed ^ ((uint64_t)idx * 0x9e3779b97f4a7c15ULL);
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    x = x ^ (x >> 31);
    // (0, 1) strictly positive to avoid log(0)
    return ((float)((x >> 40) + 1ULL)) * (1.0f / 16777217.0f);
}

extern "C" __global__ void repeat_penalty_f32(
    float* __restrict__ logits,
    const int* __restrict__ recent_toks,
    int n_recent,
    float penalty,
    int V
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n_recent) return;
    int t = recent_toks[i];
    if (t < 0 || t >= V) return;
    // Note: caller deduplicates recent_toks on host (tiny <=256 ints) so no race!
    float v = logits[t];
    logits[t] = (v > 0.0f) ? (v / penalty) : (v * penalty);
}

extern "C" __global__ void sample_gumbel_stage1(
    const float* __restrict__ logits,
    float* __restrict__ part_val,
    int* __restrict__ part_idx,
    int V,
    float inv_temp,
    uint64_t seed
) {
    int tid = threadIdx.x;
    int bid = blockIdx.x;
    float best_v = -1e30f;
    int best_i = 0;
    for (int i = bid * blockDim.x + tid; i < V; i += gridDim.x * blockDim.x) {
        float u = philox_u01(seed, (uint32_t)i);
        float g = -logf(-logf(u));
        float v = logits[i] * inv_temp + g;
        if (v > best_v) { best_v = v; best_i = i; }
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, best_v, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_i, off);
        if (ov > best_v) { best_v = ov; best_i = oi; }
    }
    __shared__ float sv[8];
    __shared__ int   si[8];
    int wid = tid >> 5;
    int lane = tid & 31;
    if (lane == 0) { sv[wid] = best_v; si[wid] = best_i; }
    __syncthreads();
    if (wid == 0) {
        float bv = (lane < (blockDim.x >> 5)) ? sv[lane] : -1e30f;
        int   bi = (lane < (blockDim.x >> 5)) ? si[lane] : 0;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, bv, off);
            int   oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (ov > bv) { bv = ov; bi = oi; }
        }
        if (lane == 0) { part_val[bid] = bv; part_idx[bid] = bi; }
    }
}

// =====================================================================
// STRIKE A #1: Fused residual_add + RMSNorm + Q8_1 quant (kills 72 launches/step!)
// x[m, i] += res[m, i], then y = rmsnorm(x) * w -> optional y_f32 + y_q8
// =====================================================================
extern "C" __global__ void res_add_rmsnorm_quant_q8_1(
    float* __restrict__ x,
    const float* __restrict__ res,
    const float* __restrict__ w,
    float* __restrict__ y_f32,
    BlockQ8_1* __restrict__ y_q8,
    int H, int M, float eps
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    float* xr = x + (size_t)m * H;
    const float* rr = res ? (res + (size_t)m * H) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float v = xr[i];
        if (rr) { v += rr[i]; xr[i] = v; }
        ss += v * v;
    }
    ss = warp_sum(ss);
    __shared__ float smem[32];
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v / (float)H + eps);
    }
    __syncthreads();
    float scale = smem[0];
    int nb = H >> 5;
    for (int b = wid; b < nb; b += nwarps) {
        int i = (b << 5) + lane;
        float v = xr[i] * scale * w[i];
        if (y_f32) y_f32[(size_t)m * H + i] = v;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax / 127.0f;
        float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint8_t qb = (uint8_t)(int8_t)q;
        int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        BlockQ8_1* dst = &y_q8[(size_t)m * nb + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) {
            dst->d = d;
            dst->s = d * qs_sum;
        }
    }
}

// =====================================================================
// STRIKE A #2: ZERO-__syncthreads() 4:1 SHARED-KV GQA + sigmoid gate + Q8_1!
// 1 CTA = 1 KV head (4 Q heads share K/V in smem/L1!).
// Launch grid = (4, M) for M=1..8 -> 32 CTAs for M=8!
// WAIT: even better — grid = (16, M) with 1 warp/head (32 thr/CTA) uses 16-128 SMs!
// Using blockDim=(128), grid=(4,M) with 4 warps reading SAME kv_head hits L1 100%,
// and unrolling 2x + using __half2 math + fast __expf cuts inner loop ~3x!
// =====================================================================
extern "C" __global__ void attn_gqa_warp_gated_q8_1(
    const float* __restrict__ QKV,
    const uint16_t* __restrict__ Kc,
    const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate,
    BlockQ8_1* __restrict__ out_q8,
    const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    // grid = (4, M), block = (128, 1, 1): 4 warps = 4 Q heads sharing 1 KV head!
    const int wid = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int kvh = blockIdx.x; // 0..3
    const int qh = kvh * 4 + wid;
    const int m  = blockIdx.y;
    if (m >= M) return;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p   = pos_q + 1;
    const float scale = 0.0625f;

    const float* qp = QKV + (size_t)m * 6144 + qh * 256 + lane * 8;
    float q0 = qp[0] * scale, q1 = qp[1] * scale, q2 = qp[2] * scale, q3 = qp[3] * scale;
    float q4 = qp[4] * scale, q5 = qp[5] * scale, q6 = qp[6] * scale, q7 = qp[7] * scale;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;

    // 4 warps share K/V via __shared__ tile of 8 KV tokens at a time? Even simpler:
    // keep K/V in coalesced uint4 loads across 2x unrolled loop with __expf (no slow expf!)
    const int KV_DIM = 1024;
    const int kvh_off = kvh * 256 + lane * 8;
    for (int p = start_p; p < end_p; ++p) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * KV_DIM + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * KV_DIM + kvh_off));
        float dot =
            q0 * fp16_to_f32((uint16_t)(kv.x)) + q1 * fp16_to_f32((uint16_t)(kv.x >> 16)) +
            q2 * fp16_to_f32((uint16_t)(kv.y)) + q3 * fp16_to_f32((uint16_t)(kv.y >> 16)) +
            q4 * fp16_to_f32((uint16_t)(kv.z)) + q5 * fp16_to_f32((uint16_t)(kv.z >> 16)) +
            q6 * fp16_to_f32((uint16_t)(kv.w)) + q7 * fp16_to_f32((uint16_t)(kv.w >> 16));
        dot = __shfl_sync(0xffffffffu, warp_sum(dot), 0);
        float m_new = fmaxf(m_run, dot);
        float alpha = expf(m_run - m_new);
        float beta  = expf(dot - m_new);
        l_run = l_run * alpha + beta;
        a0 = a0 * alpha + beta * fp16_to_f32((uint16_t)(vv.x));
        a1 = a1 * alpha + beta * fp16_to_f32((uint16_t)(vv.x >> 16));
        a2 = a2 * alpha + beta * fp16_to_f32((uint16_t)(vv.y));
        a3 = a3 * alpha + beta * fp16_to_f32((uint16_t)(vv.y >> 16));
        a4 = a4 * alpha + beta * fp16_to_f32((uint16_t)(vv.z));
        a5 = a5 * alpha + beta * fp16_to_f32((uint16_t)(vv.z >> 16));
        a6 = a6 * alpha + beta * fp16_to_f32((uint16_t)(vv.w));
        a7 = a7 * alpha + beta * fp16_to_f32((uint16_t)(vv.w >> 16));
        m_run = m_new;
    }
    float inv_l = gate[(size_t)m * 16 + qh] / fmaxf(l_run, 1e-30f);
    float vv_out[8] = { a0*inv_l, a1*inv_l, a2*inv_l, a3*inv_l, a4*inv_l, a5*inv_l, a6*inv_l, a7*inv_l };

    // Each 4 consecutive lanes = 32 contiguous elements = 1 Q8_1 block!
    float local_max = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) local_max = fmaxf(local_max, fabsf(vv_out[i]));
    float amax = local_max;
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8];
    int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        int qi = __float2int_rn(vv_out[i] * id);
        if (qi > 127) qi = 127;
        if (qi < -127) qi = -127;
        q[i] = qi;
        qs_sum += qi;
    }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1]) << 8) | (((uint8_t)(int8_t)q[2]) << 16) | (((uint8_t)(int8_t)q[3]) << 24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5]) << 8) | (((uint8_t)(int8_t)q[6]) << 16) | (((uint8_t)(int8_t)q[7]) << 24);
    int blk_in_head = lane >> 2;
    int sub_in_blk  = lane & 3;
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + qh * 8 + blk_in_head];
    dst->qs[sub_in_blk * 2 + 0] = p0;
    dst->qs[sub_in_blk * 2 + 1] = p1;
    if (sub_in_blk == 0) {
        dst->d = d;
        dst->s = d * (float)qs_sum;
    }
}

// =====================================================================
// SPLIT-K FLASHDECODING GQA (16Q / 4KV, D=256) — saturates ALL 66 SMs!
// Stage 1: grid = (16, N_SPLITS=8, M), block = 32 (1 warp per (qh, split, m))
//   Writes partial (m_s, l_s, acc_s[256]) for each split.
// Stage 2: grid = (16, M), block = 32 (1 warp combines 8 splits + gate + Q8_1!)
// =====================================================================
#define ATTN_N_SPLITS 8

extern "C" __global__ void attn_gqa_splitk_part(
    const float* __restrict__ QKV,
    const uint16_t* __restrict__ Kc,
    const uint16_t* __restrict__ Vc,
    float* __restrict__ part_acc,   // [M, 16, N_SPLITS, 256]
    float* __restrict__ part_m,     // [M, 16, N_SPLITS]
    float* __restrict__ part_l,     // [M, 16, N_SPLITS]
    const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window, int qkv_stride, int is_causal
) {
    const int qh = blockIdx.x;    // 0..15
    const int sp = blockIdx.y;    // 0..N_SPLITS-1
    const int m  = blockIdx.z;    // 0..M-1
    const int lane = threadIdx.x; // 0..31
    if (m >= M) return;
    const int kvh = qh >> 2;
    const int pos_base = *pos_ptr;
    const int pos_q = pos_base + m;
    const int start_p = is_sliding ? max(0, (is_causal ? pos_q : pos_base) - window + 1) : 0;
    const int end_p   = is_causal ? (pos_q + 1) : (pos_base + M);
    const int total = end_p - start_p;
    const int chunk = (total + ATTN_N_SPLITS - 1) / ATTN_N_SPLITS;
    const int p0 = start_p + sp * chunk;
    const int p1 = min(end_p, p0 + chunk);

    const size_t ml_idx = ((size_t)m * 16 + qh) * ATTN_N_SPLITS + sp;
    if (p0 >= p1) {
        if (lane == 0) {
            part_m[ml_idx] = -1e30f;
            part_l[ml_idx] = 0.0f;
        }
        return;
    }

    const float scale = 0.0625f;
    const float* qp = QKV + (size_t)m * qkv_stride + qh * 256 + lane * 8;
    float q0 = qp[0] * scale, q1 = qp[1] * scale, q2 = qp[2] * scale, q3 = qp[3] * scale;
    float q4 = qp[4] * scale, q5 = qp[5] * scale, q6 = qp[6] * scale, q7 = qp[7] * scale;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;
    const int KV_DIM = 1024;
    const int kvh_off = kvh * 256 + lane * 8;

    for (int p = p0; p < p1; ++p) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * KV_DIM + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * KV_DIM + kvh_off));
        float dot =
            q0 * fp16_to_f32((uint16_t)(kv.x)) + q1 * fp16_to_f32((uint16_t)(kv.x >> 16)) +
            q2 * fp16_to_f32((uint16_t)(kv.y)) + q3 * fp16_to_f32((uint16_t)(kv.y >> 16)) +
            q4 * fp16_to_f32((uint16_t)(kv.z)) + q5 * fp16_to_f32((uint16_t)(kv.z >> 16)) +
            q6 * fp16_to_f32((uint16_t)(kv.w)) + q7 * fp16_to_f32((uint16_t)(kv.w >> 16));
        dot = __shfl_sync(0xffffffffu, warp_sum(dot), 0);
        float m_new = fmaxf(m_run, dot);
        float alpha = expf(m_run - m_new);
        float beta  = expf(dot - m_new);
        l_run = l_run * alpha + beta;
        a0 = a0 * alpha + beta * fp16_to_f32((uint16_t)(vv.x));
        a1 = a1 * alpha + beta * fp16_to_f32((uint16_t)(vv.x >> 16));
        a2 = a2 * alpha + beta * fp16_to_f32((uint16_t)(vv.y));
        a3 = a3 * alpha + beta * fp16_to_f32((uint16_t)(vv.y >> 16));
        a4 = a4 * alpha + beta * fp16_to_f32((uint16_t)(vv.z));
        a5 = a5 * alpha + beta * fp16_to_f32((uint16_t)(vv.z >> 16));
        a6 = a6 * alpha + beta * fp16_to_f32((uint16_t)(vv.w));
        a7 = a7 * alpha + beta * fp16_to_f32((uint16_t)(vv.w >> 16));
        m_run = m_new;
    }

    float* ap = part_acc + ml_idx * 256 + lane * 8;
    ap[0] = a0; ap[1] = a1; ap[2] = a2; ap[3] = a3;
    ap[4] = a4; ap[5] = a5; ap[6] = a6; ap[7] = a7;
    if (lane == 0) {
        part_m[ml_idx] = m_run;
        part_l[ml_idx] = l_run;
    }
}

extern "C" __global__ void attn_gqa_splitk_merge_q8_1(
    const float* __restrict__ part_acc,
    const float* __restrict__ part_m,
    const float* __restrict__ part_l,
    const float* __restrict__ gate,
    BlockQ8_1* __restrict__ out_q8,
    int M
) {
    const int qh = blockIdx.x;    // 0..15
    const int m  = blockIdx.y;    // 0..M-1
    const int lane = threadIdx.x; // 0..31
    if (m >= M) return;
    const size_t base = ((size_t)m * 16 + qh) * ATTN_N_SPLITS;
    float m_max = -1e30f;
    #pragma unroll
    for (int s = 0; s < ATTN_N_SPLITS; ++s) {
        if (part_l[base + s] > 0.0f) m_max = fmaxf(m_max, part_m[base + s]);
    }
    float l_tot = 0.0f;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    #pragma unroll
    for (int s = 0; s < ATTN_N_SPLITS; ++s) {
        float ls = part_l[base + s];
        if (ls > 0.0f) {
            float w = expf(part_m[base + s] - m_max);
            l_tot += w * ls;
            const float* ap = part_acc + (base + s) * 256 + lane * 8;
            a0 += w * ap[0]; a1 += w * ap[1]; a2 += w * ap[2]; a3 += w * ap[3];
            a4 += w * ap[4]; a5 += w * ap[5]; a6 += w * ap[6]; a7 += w * ap[7];
        }
    }
    float inv_l = gate[(size_t)m * 16 + qh] / fmaxf(l_tot, 1e-30f);
    float vo[8] = { a0*inv_l, a1*inv_l, a2*inv_l, a3*inv_l, a4*inv_l, a5*inv_l, a6*inv_l, a7*inv_l };
    float amax = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) amax = fmaxf(amax, fabsf(vo[i]));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8]; int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        int qi = __float2int_rn(vo[i] * id);
        if (qi > 127) qi = 127; if (qi < -127) qi = -127;
        q[i] = qi; qs_sum += qi;
    }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1]) << 8) | (((uint8_t)(int8_t)q[2]) << 16) | (((uint8_t)(int8_t)q[3]) << 24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5]) << 8) | (((uint8_t)(int8_t)q[6]) << 16) | (((uint8_t)(int8_t)q[7]) << 24);
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)];
    int sub = lane & 3;
    dst->qs[sub * 2 + 0] = p0; dst->qs[sub * 2 + 1] = p1;
    if (sub == 0) { dst->d = d; dst->s = d * (float)qs_sum; }
}

// =====================================================================
// DSpark kernels: fc_norm_concat, bidir SWA attn, Markov bias, conf_proj
// =====================================================================

// Per-layer RMSNorm across 5 target layers [M, 5*H] -> Q8_1 [M, 5*H/32]
extern "C" __global__ void dspark_fc_norm_quant_q8_1(
    const float* __restrict__ inp,       // [M, 5 * H]
    const float* __restrict__ fc_norm_w, // [5, H]
    BlockQ8_1* __restrict__ out_q8,      // [M, 5 * H / 32]
    int H, int M, float eps
) {
    int slot = blockIdx.x; // 0..4
    int m = blockIdx.y;    // 0..M-1
    if (m >= M || slot >= 5) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    const float* xr = inp + (size_t)m * (5 * H) + (size_t)slot * H;
    const float* wr = fc_norm_w + (size_t)slot * H;
    float ss = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float v = xr[i];
        ss += v * v;
    }
    ss = warp_sum(ss);
    __shared__ float smem[32];
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v / (float)H + eps);
    }
    __syncthreads();
    float scale = smem[0];
    int nb_h = H >> 5;
    for (int b = wid; b < nb_h; b += nwarps) {
        int i = (b << 5) + lane;
        float v = xr[i] * scale * wr[i];
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax / 127.0f;
        float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint8_t qb = (uint8_t)(int8_t)q;
        int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        BlockQ8_1* dst = &out_q8[(size_t)m * (5 * nb_h) + (size_t)slot * nb_h + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
    }
}

// Assemble separate Q/K/V [M, 4096/1024/1024] into packed QKV [M, 6144] with RoPE + optional KV write
extern "C" __global__ void dspark_rope_pack_kv_f16(
    const float* __restrict__ Q_in,   // [M, 4096]
    const float* __restrict__ K_in,   // [M, 1024]
    const float* __restrict__ V_in,   // [M, 1024]
    float* __restrict__ Q_out,        // [M, 4096]
    uint16_t* __restrict__ Kc,        // [cap, 1024]
    uint16_t* __restrict__ Vc,        // [cap, 1024]
    const int* __restrict__ pos_ptr,
    int M, int cap, int rope_dim, float rope_theta
) {
    int m = blockIdx.y;
    int h = blockIdx.x; // 0..15=Q, 16..19=K/V
    if (m >= M) return;
    int tid = threadIdx.x; // 0..255
    int pos = *pos_ptr + m;
    int half_rd = rope_dim >> 1;
    if (h < 16) {
        if (!Q_out) return;
        const float* qi = Q_in + (size_t)m * 4096 + h * 256;
        float* qo = Q_out + (size_t)m * 4096 + h * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn; __sincosf(ang, &sn, &cs);
            float x1 = qi[tid], x2 = qi[tid + half_rd];
            qo[tid] = x1 * cs - x2 * sn;
            qo[tid + half_rd] = x2 * cs + x1 * sn;
        }
    } else {
        int kh = h - 16;
        int slot = pos & (cap - 1);
        const float* ki = K_in + (size_t)m * 1024 + kh * 256;
        const float* vi = V_in + (size_t)m * 1024 + kh * 256;
        uint16_t* kc = Kc + (size_t)slot * 1024 + kh * 256;
        uint16_t* vc = Vc + (size_t)slot * 1024 + kh * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn; __sincosf(ang, &sn, &cs);
            float x1 = ki[tid], x2 = ki[tid + half_rd];
            kc[tid] = f32_to_fp16(x1 * cs - x2 * sn);
            kc[tid + half_rd] = f32_to_fp16(x2 * cs + x1 * sn);
        }
        vc[tid] = f32_to_fp16(vi[tid]);
    }
}

// Non-causal (bidirectional within block!) SWA attention for DSpark draft [M=7]
extern "C" __global__ void dspark_attn_bidir_gated_q8_1(
    const float* __restrict__ Q,     // [M, 4096]
    const uint16_t* __restrict__ Kc, // [cap, 1024]
    const uint16_t* __restrict__ Vc, // [cap, 1024]
    const float* __restrict__ gate,  // [M, 16] already sigmoid'd
    BlockQ8_1* __restrict__ out_q8,  // [M, 128]
    const int* __restrict__ pos_ptr, // base pos of draft block
    int M, int cap, int window
) {
    const int wid = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int qh = blockIdx.x * 4 + wid;
    const int m  = blockIdx.y;
    if (m >= M || qh >= 16) return;
    const int kvh = qh >> 2;
    const int pos_base = *pos_ptr;
    const int end_p = pos_base + M; // bidirectional across entire block!
    const int start_p = max(0, pos_base - window + 1);
    const float scale = 0.0625f;

    const float* qp = Q + (size_t)m * 4096 + qh * 256 + lane * 8;
    float q0 = qp[0] * scale, q1 = qp[1] * scale, q2 = qp[2] * scale, q3 = qp[3] * scale;
    float q4 = qp[4] * scale, q5 = qp[5] * scale, q6 = qp[6] * scale, q7 = qp[7] * scale;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    for (int p = start_p; p < end_p; ++p) {
        int slot = p & (cap - 1);
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * 1024 + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * 1024 + kvh_off));
        float dot =
            q0 * fp16_to_f32((uint16_t)(kv.x)) + q1 * fp16_to_f32((uint16_t)(kv.x >> 16)) +
            q2 * fp16_to_f32((uint16_t)(kv.y)) + q3 * fp16_to_f32((uint16_t)(kv.y >> 16)) +
            q4 * fp16_to_f32((uint16_t)(kv.z)) + q5 * fp16_to_f32((uint16_t)(kv.z >> 16)) +
            q6 * fp16_to_f32((uint16_t)(kv.w)) + q7 * fp16_to_f32((uint16_t)(kv.w >> 16));
        dot = __shfl_sync(0xffffffffu, warp_sum(dot), 0);
        float m_new = fmaxf(m_run, dot);
        float alpha = expf(m_run - m_new);
        float beta  = expf(dot - m_new);
        l_run = l_run * alpha + beta;
        a0 = a0 * alpha + beta * fp16_to_f32((uint16_t)(vv.x));
        a1 = a1 * alpha + beta * fp16_to_f32((uint16_t)(vv.x >> 16));
        a2 = a2 * alpha + beta * fp16_to_f32((uint16_t)(vv.y));
        a3 = a3 * alpha + beta * fp16_to_f32((uint16_t)(vv.y >> 16));
        a4 = a4 * alpha + beta * fp16_to_f32((uint16_t)(vv.z));
        a5 = a5 * alpha + beta * fp16_to_f32((uint16_t)(vv.z >> 16));
        a6 = a6 * alpha + beta * fp16_to_f32((uint16_t)(vv.w));
        a7 = a7 * alpha + beta * fp16_to_f32((uint16_t)(vv.w >> 16));
        m_run = m_new;
    }
    float inv_l = gate[(size_t)m * 16 + qh] / fmaxf(l_run, 1e-30f);
    float vo[8] = { a0*inv_l, a1*inv_l, a2*inv_l, a3*inv_l, a4*inv_l, a5*inv_l, a6*inv_l, a7*inv_l };
    float amax = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) amax = fmaxf(amax, fabsf(vo[i]));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8]; int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        int qi = __float2int_rn(vo[i] * id);
        if (qi > 127) qi = 127; if (qi < -127) qi = -127;
        q[i] = qi; qs_sum += qi;
    }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1]) << 8) | (((uint8_t)(int8_t)q[2]) << 16) | (((uint8_t)(int8_t)q[3]) << 24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5]) << 8) | (((uint8_t)(int8_t)q[6]) << 16) | (((uint8_t)(int8_t)q[7]) << 24);
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)];
    int sub = lane & 3;
    dst->qs[sub * 2 + 0] = p0; dst->qs[sub * 2 + 1] = p1;
    if (sub == 0) { dst->d = d; dst->s = d * (float)qs_sum; }
}

// Q4_0 gate projection [M, H] x [16, H]^T -> sigmoid gate [M, 16]
extern "C" __global__ void gate_proj_sigmoid_q4_0(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ G,
    int H, int N, int M
) {
    int m = blockIdx.y;
    int wid = threadIdx.x >> 5;
    int nwarps = blockDim.x >> 5;
    int lane = threadIdx.x & 31;
    int row = blockIdx.x * nwarps + wid;
    if (m >= M || row >= N) return;
    int nb = H >> 5;
    const uint8_t* wrow = W + (size_t)row * nb * 18;
    float acc = 0.0f;
    for (int b = lane; b < nb; b += 32) {
        const uint8_t* bp = wrow + (size_t)b * 18;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        const BlockQ8_1* xb = &X[(size_t)m * nb + b];
        int s = 0;
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            uint32_t v = rd_u32_unaligned(qs + i * 4);
            s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb->qs[i], s);
            s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb->qs[i + 4], s);
        }
        acc += dw * (xb->d * (float)s - 8.0f * xb->s);
    }
    acc = warp_sum(acc);
    if (lane == 0) G[(size_t)m * N + row] = 1.0f / (1.0f + expf(-acc));
}

// DSpark Markov row lookup from markov_w1 (Q4_0 [V, 256]) -> BlockQ8_1 [8 blocks] + F32 [256]
extern "C" __global__ void dspark_markov_lookup_q4_0(
    const uint8_t* __restrict__ w1,
    const int* __restrict__ prev_tok,
    float* __restrict__ out_f32,
    BlockQ8_1* __restrict__ out_q8,
    int R
) {
    // 1 CTA of 256 threads (8 warps = 8 blocks of 32 for R=256!)
    int nb = R >> 5;
    int wid = threadIdx.x >> 5;
    int lane = threadIdx.x & 31;
    if (wid >= nb) return;
    int tok = *prev_tok;
    const uint8_t* bp = w1 + (size_t)tok * nb * 18 + (size_t)wid * 18;
    float dw = fp16_to_f32(rd_u16_unaligned(bp));
    uint8_t byte = bp[2 + (lane & 15)];
    int q4 = (lane < 16) ? (byte & 0x0f) : (byte >> 4);
    float v = dw * (float)(q4 - 8);
    out_f32[wid * 32 + lane] = v;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id);
    if (q > 127) q = 127; if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint8_t qb = (uint8_t)(int8_t)q;
    int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    BlockQ8_1* dst = &out_q8[wid];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
}

// 4 ROWS PER WARP (8 lanes per row, 100% lane utilization!) + FUSED ARGMAX STAGE 1!
// Eliminates 75% idle warp lanes AND eliminates 7x 512 KB DRAM roundtrips + 7 launches!
extern "C" __global__ __launch_bounds__(256) void dspark_markov_bias_argmax_s1_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    float* __restrict__ part_val,
    int* __restrict__ part_idx,
    int V, int R
) {
    // Shared w1_q8 (only 8 * 40 = 320 bytes!) loaded once per CTA!
    __shared__ BlockQ8_1 sw1[8];
    if (threadIdx.x < 8) sw1[threadIdx.x] = w1_q8[threadIdx.x];
    __syncthreads();

    const int nb = 8; // R = 256 -> 8 blocks of 32
    const int tid = threadIdx.x;
    const int lane = tid & 31;
    const int sub_row = lane >> 3;     // 0..3 (4 rows per warp!)
    const int blk     = lane & 7;      // 0..7 (1 block per lane!)
    const int row_base = (blockIdx.x * (blockDim.x >> 5) + (tid >> 5)) * 4;
    const int stride = gridDim.x * (blockDim.x >> 5) * 4;

    float best_v = -1e30f;
    int   best_i = 0;
    const BlockQ8_1 xb = sw1[blk];

    for (int r0 = row_base; r0 < V; r0 += stride) {
        int row = r0 + sub_row;
        float acc = 0.0f;
        if (row < V) {
            const uint8_t* bp = w2 + (size_t)row * (nb * 18) + (size_t)blk * 18;
            float dw = fp16_to_f32(rd_u16_unaligned(bp));
            const uint8_t* qs = bp + 2;
            int s = 0;
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                uint32_t v = rd_u32_unaligned(qs + i * 4);
                s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb.qs[i], s);
                s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb.qs[i + 4], s);
            }
            acc = dw * (xb.d * (float)s - 8.0f * xb.s);
        }
        // Reduce within 8-lane group (3 shuffles!)
        acc += __shfl_down_sync(0xffffffffu, acc, 4);
        acc += __shfl_down_sync(0xffffffffu, acc, 2);
        acc += __shfl_down_sync(0xffffffffu, acc, 1);
        if (blk == 0 && row < V) {
            float lv = __ldg(&base_logits[row]) + acc;
            if (lv > best_v) { best_v = lv; best_i = row; }
        }
    }
    // Reduce (best_v, best_i) across entire CTA -> 1 partial per block!
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, best_v, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_i, off);
        if (ov > best_v) { best_v = ov; best_i = oi; }
    }
    __shared__ float sv[8];
    __shared__ int   si[8];
    int wid = tid >> 5;
    if (lane == 0) { sv[wid] = best_v; si[wid] = best_i; }
    __syncthreads();
    if (wid == 0) {
        float bv = (lane < (blockDim.x >> 5)) ? sv[lane] : -1e30f;
        int   bi = (lane < (blockDim.x >> 5)) ? si[lane] : 0;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, bv, off);
            int   oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (ov > bv) { bv = ov; bi = oi; }
        }
        if (lane == 0) {
            part_val[blockIdx.x] = bv;
            part_idx[blockIdx.x] = bi;
        }
    }
}

// Add markov bias: logits[v] = base_logits[v] + dot(markov_w2[v], w1_q8)
extern "C" __global__ void dspark_markov_bias_add_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    float* __restrict__ out_logits,
    int V, int R
) {
    int nb = R >> 5; // 8
    int wid = threadIdx.x >> 5;
    int nwarps = blockDim.x >> 5;
    int lane = threadIdx.x & 31;
    int row = blockIdx.x * nwarps + wid;
    if (row >= V) return;
    // 4 lanes per block? With nb=8, lane<8 handles all 8 blocks cleanly!
    float acc = 0.0f;
    if (lane < nb) {
        const uint8_t* bp = w2 + (size_t)row * nb * 18 + (size_t)lane * 18;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        const BlockQ8_1* xb = &w1_q8[lane];
        int s = 0;
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            uint32_t v = rd_u32_unaligned(qs + i * 4);
            s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb->qs[i], s);
            s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb->qs[i + 4], s);
        }
        acc = dw * (xb->d * (float)s - 8.0f * xb->s);
    }
    acc = warp_sum(acc);
    if (lane == 0) out_logits[row] = base_logits[row] + acc;
}

// DSpark confidence head: sigmoid(dot(conf_proj[0..H+R], [hidden_i, w1_f32]) + bias)
extern "C" __global__ void dspark_conf_score_bf16(
    const uint16_t* __restrict__ conf_w,
    const float* __restrict__ conf_b,
    const float* __restrict__ hidden_i,
    const float* __restrict__ w1_f32,
    float* __restrict__ out_conf,
    int H, int R
) {
    int tid = threadIdx.x;
    float acc = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) acc += bf16_to_f32(conf_w[i]) * hidden_i[i];
    for (int i = tid; i < R; i += blockDim.x) acc += bf16_to_f32(conf_w[H + i]) * w1_f32[i];
    acc = warp_sum(acc);
    __shared__ float smem[8];
    int wid = tid >> 5, lane = tid & 31;
    if (lane == 0) smem[wid] = acc;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) *out_conf = 1.0f / (1.0f + expf(-(v + *conf_b)));
    }
}

// =====================================================================
// Exact Speculative Rejection Sampling Kernels (temp > 0 + exact top_p)
// =====================================================================
struct __align__(8) DraftSampleParams {
    float inv_temp;
    uint32_t _pad;
    uint64_t seed;
};

// 4 rows/warp Markov bias + online LSE + Gumbel-Max sample (dynamic params!)
extern "C" __global__ __launch_bounds__(256) void dspark_markov_bias_sample_s1_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    const DraftSampleParams* __restrict__ params,
    int slot,
    float* __restrict__ part_gv,
    int* __restrict__ part_gi,
    float* __restrict__ part_lv,
    float* __restrict__ part_m,
    float* __restrict__ part_l,
    int V, int R
) {
    __shared__ BlockQ8_1 sw1[8];
    if (threadIdx.x < 8) sw1[threadIdx.x] = w1_q8[threadIdx.x];
    __syncthreads();

    const float inv_temp = params->inv_temp;
    const uint64_t seed = params->seed ^ ((uint64_t)slot * 0xd6e8feb86659fd93ULL);

    const int nb = 8;
    const int tid = threadIdx.x;
    const int lane = tid & 31;
    const int sub_row = lane >> 3;
    const int blk     = lane & 7;
    const int row_base = (blockIdx.x * (blockDim.x >> 5) + (tid >> 5)) * 4;
    const int stride = gridDim.x * (blockDim.x >> 5) * 4;

    float best_gv = -1e30f;
    float best_lv = -1e30f;
    int   best_gi = 0;
    float m_run = -1e30f;
    float l_run = 0.0f;
    const BlockQ8_1 xb = sw1[blk];

    for (int r0 = row_base; r0 < V; r0 += stride) {
        int row = r0 + sub_row;
        float acc = 0.0f;
        if (row < V) {
            const uint8_t* bp = w2 + (size_t)row * (nb * 18) + (size_t)blk * 18;
            float dw = fp16_to_f32(rd_u16_unaligned(bp));
            const uint8_t* qs = bp + 2;
            int s = 0;
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                uint32_t v = rd_u32_unaligned(qs + i * 4);
                s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb.qs[i], s);
                s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb.qs[i + 4], s);
            }
            acc = dw * (xb.d * (float)s - 8.0f * xb.s);
        }
        acc += __shfl_down_sync(0xffffffffu, acc, 4);
        acc += __shfl_down_sync(0xffffffffu, acc, 2);
        acc += __shfl_down_sync(0xffffffffu, acc, 1);
        if (blk == 0 && row < V) {
            float lv = __ldg(&base_logits[row]) + acc;
            float sv = lv * inv_temp;
            float m_new = fmaxf(m_run, sv);
            l_run = l_run * expf(m_run - m_new) + expf(sv - m_new);
            m_run = m_new;
            float u = philox_u01(seed, (uint32_t)row);
            float gv = sv - logf(-logf(u));
            if (gv > best_gv) { best_gv = gv; best_gi = row; best_lv = lv; }
        }
    }

    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float og = __shfl_down_sync(0xffffffffu, best_gv, off);
        float ol = __shfl_down_sync(0xffffffffu, best_lv, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_gi, off);
        if (og > best_gv) { best_gv = og; best_lv = ol; best_gi = oi; }
        float om = __shfl_down_sync(0xffffffffu, m_run, off);
        float os = __shfl_down_sync(0xffffffffu, l_run, off);
        float mn = fmaxf(m_run, om);
        l_run = l_run * expf(m_run - mn) + os * expf(om - mn);
        m_run = mn;
    }
    __shared__ float sgv[8], slv[8], sm[8], sl[8];
    __shared__ int   sgi[8];
    int wid = tid >> 5;
    if (lane == 0) {
        sgv[wid] = best_gv; slv[wid] = best_lv; sgi[wid] = best_gi;
        sm[wid] = m_run; sl[wid] = l_run;
    }
    __syncthreads();
    if (wid == 0) {
        float bg = (lane < 8) ? sgv[lane] : -1e30f;
        float bl = (lane < 8) ? slv[lane] : -1e30f;
        int   bi = (lane < 8) ? sgi[lane] : 0;
        float bm = (lane < 8) ? sm[lane] : -1e30f;
        float bs = (lane < 8) ? sl[lane] : 0.0f;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float og = __shfl_down_sync(0xffffffffu, bg, off);
            float ol = __shfl_down_sync(0xffffffffu, bl, off);
            int   oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (og > bg) { bg = og; bl = ol; bi = oi; }
            float om = __shfl_down_sync(0xffffffffu, bm, off);
            float os = __shfl_down_sync(0xffffffffu, bs, off);
            float mn = fmaxf(bm, om);
            bs = bs * expf(bm - mn) + os * expf(om - mn);
            bm = mn;
        }
        if (lane == 0) {
            part_gv[blockIdx.x] = bg;
            part_gi[blockIdx.x] = bi;
            part_lv[blockIdx.x] = bl;
            part_m[blockIdx.x]  = bm;
            part_l[blockIdx.x]  = bs;
        }
    }
}

extern "C" __global__ void dspark_sample_s2(
    const float* __restrict__ part_gv,
    const int* __restrict__ part_gi,
    const float* __restrict__ part_lv,
    const float* __restrict__ part_m,
    const float* __restrict__ part_l,
    int* __restrict__ out_tok,
    float* __restrict__ out_lse,
    float* __restrict__ out_logit_x,
    int n_parts
) {
    int tid = threadIdx.x;
    float bg = -1e30f, bl = -1e30f;
    int   bi = 0;
    float bm = -1e30f, bs = 0.0f;
    for (int i = tid; i < n_parts; i += blockDim.x) {
        float g = part_gv[i], l = part_lv[i];
        int id = part_gi[i];
        if (g > bg) { bg = g; bl = l; bi = id; }
        float m = part_m[i], s = part_l[i];
        float mn = fmaxf(bm, m);
        bs = bs * expf(bm - mn) + s * expf(m - mn);
        bm = mn;
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float og = __shfl_down_sync(0xffffffffu, bg, off);
        float ol = __shfl_down_sync(0xffffffffu, bl, off);
        int   oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (og > bg) { bg = og; bl = ol; bi = oi; }
        float om = __shfl_down_sync(0xffffffffu, bm, off);
        float os = __shfl_down_sync(0xffffffffu, bs, off);
        float mn = fmaxf(bm, om);
        bs = bs * expf(bm - mn) + os * expf(om - mn);
        bm = mn;
    }
    if (tid == 0) {
        *out_tok = bi;
        *out_lse = bm + logf(fmaxf(bs, 1e-30f));
        *out_logit_x = bl;
    }
}

// Evaluate exact Markov-biased draft logits at specific candidate token IDs (only on reject!)
extern "C" __global__ void dspark_eval_markov_at_ids_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    const int* __restrict__ cand_ids,
    float* __restrict__ out_logits,
    int n_cands, int R
) {
    int idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    if (idx >= n_cands) return;
    int row = cand_ids[idx];
    int nb = R >> 5;
    float acc = 0.0f;
    if (lane < nb) {
        const uint8_t* bp = w2 + (size_t)row * nb * 18 + (size_t)lane * 18;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        const BlockQ8_1* xb = &w1_q8[lane];
        int s = 0;
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            uint32_t v = rd_u32_unaligned(qs + i * 4);
            s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb->qs[i], s);
            s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb->qs[i + 4], s);
        }
        acc = dw * (xb->d * (float)s - 8.0f * xb->s);
    }
    acc = warp_sum(acc);
    if (lane == 0) out_logits[idx] = __ldg(&base_logits[row]) + acc;
}

// Compute exact row LSE over target logits [M, V] and compact tokens with p >= min_p
extern "C" __global__ void logits_lse_s1(
    const float* __restrict__ logits,
    float* __restrict__ part_m,
    float* __restrict__ part_l,
    int V, int M, float inv_temp
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int bid = blockIdx.x;
    const float* row = logits + (size_t)m * V;
    float m_run = -1e30f;
    float l_run = 0.0f;
    for (int i = bid * blockDim.x + tid; i < V; i += gridDim.x * blockDim.x) {
        float sv = row[i] * inv_temp;
        float mn = fmaxf(m_run, sv);
        l_run = l_run * expf(m_run - mn) + expf(sv - mn);
        m_run = mn;
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float om = __shfl_down_sync(0xffffffffu, m_run, off);
        float os = __shfl_down_sync(0xffffffffu, l_run, off);
        float mn = fmaxf(m_run, om);
        l_run = l_run * expf(m_run - mn) + os * expf(om - mn);
        m_run = mn;
    }
    __shared__ float sm[8], sl[8];
    int wid = tid >> 5, lane = tid & 31;
    if (lane == 0) { sm[wid] = m_run; sl[wid] = l_run; }
    __syncthreads();
    if (wid == 0) {
        float bm = (lane < (blockDim.x >> 5)) ? sm[lane] : -1e30f;
        float bs = (lane < (blockDim.x >> 5)) ? sl[lane] : 0.0f;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float om = __shfl_down_sync(0xffffffffu, bm, off);
            float os = __shfl_down_sync(0xffffffffu, bs, off);
            float mn = fmaxf(bm, om);
            bs = bs * expf(bm - mn) + os * expf(om - mn);
            bm = mn;
        }
        if (lane == 0) {
            part_m[(size_t)m * gridDim.x + bid] = bm;
            part_l[(size_t)m * gridDim.x + bid] = bs;
        }
    }
}

extern "C" __global__ void logits_lse_s2(
    const float* __restrict__ part_m,
    const float* __restrict__ part_l,
    float* __restrict__ out_lse,
    int n_parts, int M
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    float bm = -1e30f, bs = 0.0f;
    for (int i = tid; i < n_parts; i += blockDim.x) {
        float om = part_m[(size_t)m * n_parts + i];
        float os = part_l[(size_t)m * n_parts + i];
        float mn = fmaxf(bm, om);
        bs = bs * expf(bm - mn) + os * expf(om - mn);
        bm = mn;
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float om = __shfl_down_sync(0xffffffffu, bm, off);
        float os = __shfl_down_sync(0xffffffffu, bs, off);
        float mn = fmaxf(bm, om);
        bs = bs * expf(bm - mn) + os * expf(om - mn);
        bm = mn;
    }
    if (tid == 0) out_lse[m] = bm + logf(fmaxf(bs, 1e-30f));
}

extern "C" __global__ void logits_compact_prob_gt(
    const float* __restrict__ logits,
    const float* __restrict__ row_lse,
    int* __restrict__ comp_ids,
    float* __restrict__ comp_probs,
    int* __restrict__ comp_cnt,
    int V, int M, int max_comp, float inv_temp, float min_logit_offset
) {
    int m = blockIdx.y;
    if (m >= M) return;
    const float* row = logits + (size_t)m * V;
    float lse = row_lse[m];
    float thr = lse + min_logit_offset; // log(min_p)
    int* ids_out = comp_ids + (size_t)m * max_comp;
    float* p_out = comp_probs + (size_t)m * max_comp;
    int* cnt_ptr = comp_cnt + m;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < V; i += gridDim.x * blockDim.x) {
        float sv = row[i] * inv_temp;
        if (sv >= thr) {
            int pos = atomicAdd(cnt_ptr, 1);
            if (pos < max_comp) {
                ids_out[pos] = i;
                p_out[pos] = expf(sv - lse);
            }
        }
    }
}

// =====================================================================
// WINNING EXACT-DIVISOR M=8 GEMMs (Q8_0 2t, Q6_K 16t_opt)
// Verified cold-VRAM & end-to-end CUDA-Graph wins:
//   - gemm_q8_0_m8_2t:      attn_out 0.0519 -> 0.0349 ms (1.49x), zero nb=80 tail
//   - gemm_q6_k_m8_16t_opt: attn_qkv 0.0478 -> 0.0403 ms (1.19x), aligned funnelshift
//   Combined verify step:   8.82 -> 8.10 ms/step (-0.72 ms, -8.2%)
// =====================================================================

// Q8_0 M=8 with 2 lanes/block (16 blocks/iter -> EXACT divisor of nb=80 & nb=128!)
extern "C" __global__ __launch_bounds__(128) void gemm_q8_0_m8_2t(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nb * 34;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int row = blockIdx.x * nwarps + wid;
    if (row >= N) return;

    const int b_rel = lane >> 1;
    const int h16   = lane & 1;
    const uint8_t* wrow = W + (size_t)row * row_bytes;
    float acc[8] = {0,0,0,0,0,0,0,0};

    for (int b0 = 0; b0 < nb; b0 += 16) {
        int b = b0 + b_rel;
        if (b >= nb) break;
        uint2 xq[8][2];
        float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m < M) {
                const BlockQ8_1* xb = &X[(size_t)m * nb + b];
                xd[m] = __ldg(&xb->d);
                const uint2* qp = (const uint2*)xb->qs + h16 * 2;
                xq[m][0] = __ldg(qp + 0); xq[m][1] = __ldg(qp + 1);
            } else { xd[m] = 0.0f; xq[m][0]=make_uint2(0,0); xq[m][1]=make_uint2(0,0); }
        }
        const uint8_t* bp = wrow + (size_t)b * 34;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2 + h16 * 16;
        uint32_t sh = (uint32_t)(((uint64_t)qs & 3u) * 8u);
        const uint32_t* ap = (const uint32_t*)((uint64_t)qs & ~(uint64_t)3u);
        uint32_t u0=__ldg(ap+0), u1=__ldg(ap+1), u2=__ldg(ap+2), u3=__ldg(ap+3);
        uint32_t u4 = sh ? __ldg(ap + 4) : 0u;
        int w0=(int)__funnelshift_r(u0,u1,sh), w1=(int)__funnelshift_r(u1,u2,sh);
        int w2=(int)__funnelshift_r(u2,u3,sh), w3=(int)__funnelshift_r(u3,u4,sh);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            int s = 0;
            s = dp4a_s32(w0, (int)xq[m][0].x, s);
            s = dp4a_s32(w1, (int)xq[m][0].y, s);
            s = dp4a_s32(w2, (int)xq[m][1].x, s);
            s = dp4a_s32(w3, (int)xq[m][1].y, s);
            acc[m] += dw * xd[m] * (float)s;
        }
    }
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        float v = warp_sum(acc[m]);
        if (lane == 0 && m < M) Y[(size_t)m * N + row] = v;
    }
}

// Q6_K M=8 with 16 thr/sb + aligned __funnelshift_r + branchless -32 + uint2 X preload
extern "C" __global__ __launch_bounds__(128) void gemm_q6_k_m8_16t_opt(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nsb * 210;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int row = blockIdx.x * nwarps + wid;
    if (row >= N) return;

    const int sb_off = lane >> 4;
    const int sub    = lane & 15;
    const int half_i = sub >> 3;
    const int grp    = (sub >> 1) & 3;
    const int is_off = sub & 1;
    const int ql_base = half_i * 64 + ((grp & 1) ? 32 : 0) + is_off * 16;
    const int qh_base = half_i * 32 + is_off * 16;
    const int ql_shift = (grp >= 2) ? 4 : 0;
    const int qh_shift = grp * 2;
    const int sc_idx   = half_i * 8 + grp * 2 + is_off;
    const int x_sub_in_sb = sub >> 1;
    const int x_q_base2   = is_off * 2;
    const uint8_t* wrow = W + (size_t)row * row_bytes;
    float acc[8] = {0,0,0,0,0,0,0,0};

    #define Q6O_UNP(VL, VH) \
        (int)(((((VL) >> ql_shift) & 0x0f0f0f0fu) | ((((VH) >> qh_shift) & 0x03030303u) << 4) | 0x80808080u) - 0x20202020u) ^ (int)0x80808080u

    for (int sb0 = 0; sb0 < nsb; sb0 += 2) {
        int sb = sb0 + sb_off;
        if (sb >= nsb) break;
        int xb_idx = sb * 8 + x_sub_in_sb;
        uint2 xq[8][2];
        float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m < M) {
                const BlockQ8_1* xb = &X[(size_t)m * nb + xb_idx];
                xd[m] = __ldg(&xb->d);
                const uint2* qp = (const uint2*)xb->qs + x_q_base2;
                xq[m][0] = __ldg(qp + 0); xq[m][1] = __ldg(qp + 1);
            } else { xd[m] = 0.0f; xq[m][0]=make_uint2(0,0); xq[m][1]=make_uint2(0,0); }
        }
        const uint8_t* bp = wrow + (size_t)sb * 210;
        uint32_t sh = (uint32_t)((((uint64_t)bp) & 3u) * 8u);
        const uint32_t* ql_a = (const uint32_t*)(((uint64_t)(bp + ql_base)) & ~(uint64_t)3u);
        const uint32_t* qh_a = (const uint32_t*)(((uint64_t)(bp + 128 + qh_base)) & ~(uint64_t)3u);
        uint32_t l0=__ldg(ql_a+0),l1=__ldg(ql_a+1),l2=__ldg(ql_a+2),l3=__ldg(ql_a+3),l4=__ldg(ql_a+4);
        uint32_t h0=__ldg(qh_a+0),h1=__ldg(qh_a+1),h2=__ldg(qh_a+2),h3=__ldg(qh_a+3),h4=__ldg(qh_a+4);
        int wq0 = Q6O_UNP(__funnelshift_r(l0,l1,sh), __funnelshift_r(h0,h1,sh));
        int wq1 = Q6O_UNP(__funnelshift_r(l1,l2,sh), __funnelshift_r(h1,h2,sh));
        int wq2 = Q6O_UNP(__funnelshift_r(l2,l3,sh), __funnelshift_r(h2,h3,sh));
        int wq3 = Q6O_UNP(__funnelshift_r(l3,l4,sh), __funnelshift_r(h3,h4,sh));
        float ds = fp16_to_f32(rd_u16_unaligned(bp + 208)) * (float)((const int8_t*)(bp + 192))[sc_idx];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            int s = 0;
            s = dp4a_s32(wq0, (int)xq[m][0].x, s);
            s = dp4a_s32(wq1, (int)xq[m][0].y, s);
            s = dp4a_s32(wq2, (int)xq[m][1].x, s);
            s = dp4a_s32(wq3, (int)xq[m][1].y, s);
            acc[m] += ds * xd[m] * (float)s;
        }
    }
    #undef Q6O_UNP
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        float v = warp_sum(acc[m]);
        if (lane == 0 && m < M) Y[(size_t)m * N + row] = v;
    }
}

// L2 cache flush helper for cold-VRAM GEMM benchmarking
extern "C" __global__ void flush_l2_u4(uint4* __restrict__ buf, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n_u4) buf[i] = make_uint4(i, i ^ 1, i ^ 2, i ^ 3);
}

// Pure streaming uint4 read bandwidth ceiling probe (matches exact DRAM footprint)
extern "C" __global__ void bench_read_u4(const uint4* __restrict__ buf, float* __restrict__ out, int n_u4) {
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    int stride = gridDim.x * blockDim.x;
    uint32_t acc = 0;
    for (int i = tid; i < n_u4; i += stride) {
        uint4 v = __ldg(buf + i);
        acc ^= v.x ^ v.y ^ v.z ^ v.w;
    }
    if (acc == 0xdeadbeefu) out[0] = (float)acc;
}

// =====================================================================
// OFFLINE-REPACKED sm_89 INT8 TENSOR CORE SUITE (mma.sync.m16n8k32.s32.s8.s8.s32)
// Zero extra DRAM bytes per weight block! Bit-exact integer dot products!
//   Q4_K: ffn_gate/up -> 2t2w (565 GB/s), ffn_down -> sk8 (565 GB/s), attn_qkv -> sk4 (526 GB/s)
//   Q8_0: attn_out    -> sk4/sk8/2t2w
//   Q4_0: DSpark draft layers -> 2t2w/sk4/sk8
// =====================================================================
__device__ __forceinline__ void mma_m16n8k32_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
          "r"(0), "r"(0), "r"(0), "r"(0)
    );
}

// ---------------- Q4_K ----------------
extern "C" __global__ void repack_q4_k_to_mma(
    const uint8_t* __restrict__ W_raw,
    uint4* __restrict__ W_qs,
    uint4* __restrict__ W_hdr,
    int N, int K
) {
    const int nsb = K >> 8;
    const int n_tiles = N >> 4;
    const size_t row_bytes = (size_t)nsb * 144;
    const int idx = blockIdx.x * blockDim.x + threadIdx.x;
    const int total = n_tiles * nsb * 128;
    if (idx >= total) return;

    int lane = idx & 31;
    int t_g  = idx >> 5;
    int g    = t_g & 3;
    int t_sb = t_g >> 2;
    int sb   = t_sb % nsb;
    int tile = t_sb / nsb;
    int gid  = lane >> 2;
    int t    = lane & 3;
    int r0   = tile * 16 + gid;
    int r1   = r0 + 8;

    const uint32_t* q0 = (const uint32_t*)(W_raw + (size_t)r0 * row_bytes + (size_t)sb * 144 + 16 + g * 32);
    const uint32_t* q1 = (const uint32_t*)(W_raw + (size_t)r1 * row_bytes + (size_t)sb * 144 + 16 + g * 32);
    W_qs[idx] = make_uint4(q0[t], q1[t], q0[t + 4], q1[t + 4]);

    if (g == 0 && lane < 16) {
        int r = tile * 16 + lane;
        W_hdr[(size_t)t_sb * 16 + lane] = *(const uint4*)(W_raw + (size_t)r * row_bytes + (size_t)sb * 144);
    }
}

template<int N_WARPS_K>
__device__ __forceinline__ void gemm_q4_k_m8_mma_sk_impl(
    const uint4* __restrict__ W_qs,
    const uint4* __restrict__ W_hdr,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb  = K >> 5;
    const int tile = blockIdx.x;
    if ((tile << 4) >= N) return;

    const int wid  = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2;
    const int col1 = col0 + 1;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    for (int sb = wid; sb < nsb; sb += N_WARPS_K) {
        size_t t_sb = (size_t)tile * nsb + sb;
        uint4 h0 = __ldg(&W_hdr[t_sb * 16 + gid]);
        uint4 h1 = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
        const uint8_t* s0p = (const uint8_t*)&h0 + 4;
        const uint8_t* s1p = (const uint8_t*)&h1 + 4;
        float d0 = fp16_to_f32((uint16_t)(h0.x & 0xffffu)), dm0b = fp16_to_f32((uint16_t)(h0.x >> 16));
        float d1 = fp16_to_f32((uint16_t)(h1.x & 0xffffu)), dm1b = fp16_to_f32((uint16_t)(h1.x >> 16));

        #pragma unroll
        for (int g = 0; g < 4; ++g) {
            int j_lo = g * 2, j_hi = j_lo + 1;
            int b_lo = sb * 8 + j_lo;
            uint32_t bl0 = 0, bl1 = 0, bh0 = 0, bh1 = 0;
            float xdl = 0.0f, xsl = 0.0f, xdh = 0.0f, xsh = 0.0f;
            if (gid < M) {
                const BlockQ8_1* xbl = &X[(size_t)gid * nb + b_lo];
                const BlockQ8_1* xbh = xbl + 1;
                bl0 = (uint32_t)__ldg(&xbl->qs[t]); bl1 = (uint32_t)__ldg(&xbl->qs[t + 4]);
                xdl = __ldg(&xbl->d); xsl = __ldg(&xbl->s);
                bh0 = (uint32_t)__ldg(&xbh->qs[t]); bh1 = (uint32_t)__ldg(&xbh->qs[t + 4]);
                xdh = __ldg(&xbh->d); xsh = __ldg(&xbh->s);
            }
            uint4 wq = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
            int dl0, dl1, dl2, dl3, dh0, dh1, dh2, dh3;
            mma_m16n8k32_s8(dl0, dl1, dl2, dl3, wq.x&0x0f0f0f0fu, wq.y&0x0f0f0f0fu, wq.z&0x0f0f0f0fu, wq.w&0x0f0f0f0fu, bl0, bl1);
            mma_m16n8k32_s8(dh0, dh1, dh2, dh3, (wq.x>>4)&0x0f0f0f0fu, (wq.y>>4)&0x0f0f0f0fu, (wq.z>>4)&0x0f0f0f0fu, (wq.w>>4)&0x0f0f0f0fu, bh0, bh1);
            float xdl0=__shfl_sync(0xffffffffu,xdl,col0*4), xdl1=__shfl_sync(0xffffffffu,xdl,col1*4);
            float xsl0=__shfl_sync(0xffffffffu,xsl,col0*4), xsl1=__shfl_sync(0xffffffffu,xsl,col1*4);
            float xdh0=__shfl_sync(0xffffffffu,xdh,col0*4), xdh1=__shfl_sync(0xffffffffu,xdh,col1*4);
            float xsh0=__shfl_sync(0xffffffffu,xsh,col0*4), xsh1=__shfl_sync(0xffffffffu,xsh,col1*4);
            uint8_t sc0l,mn0l,sc0h,mn0h,sc1l,mn1l,sc1h,mn1h;
            get_scale_min_k4(j_lo,s0p,&sc0l,&mn0l); get_scale_min_k4(j_hi,s0p,&sc0h,&mn0h);
            get_scale_min_k4(j_lo,s1p,&sc1l,&mn1l); get_scale_min_k4(j_hi,s1p,&sc1h,&mn1h);
            a0+=(d0*(float)sc0l*xdl0*(float)dl0 - dm0b*(float)mn0l*xsl0) + (d0*(float)sc0h*xdh0*(float)dh0 - dm0b*(float)mn0h*xsh0);
            a1+=(d0*(float)sc0l*xdl1*(float)dl1 - dm0b*(float)mn0l*xsl1) + (d0*(float)sc0h*xdh1*(float)dh1 - dm0b*(float)mn0h*xsh1);
            a2+=(d1*(float)sc1l*xdl0*(float)dl2 - dm1b*(float)mn1l*xsl0) + (d1*(float)sc1h*xdh0*(float)dh2 - dm1b*(float)mn1h*xsh0);
            a3+=(d1*(float)sc1l*xdl1*(float)dl3 - dm1b*(float)mn1l*xsl1) + (d1*(float)sc1h*xdh1*(float)dh3 - dm1b*(float)mn1h*xsh1);
        }
    }
    __shared__ float4 s_acc[N_WARPS_K][32];
    s_acc[wid][lane] = make_float4(a0, a1, a2, a3);
    __syncthreads();
    if (wid == 0) {
        float4 sum = s_acc[0][lane];
        #pragma unroll
        for (int w = 1; w < N_WARPS_K; ++w) {
            float4 v = s_acc[w][lane];
            sum.x += v.x; sum.y += v.y; sum.z += v.z; sum.w += v.w;
        }
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        if (col0 < M) { Y[(size_t)col0*N + r0] = sum.x; Y[(size_t)col0*N + r1] = sum.z; }
        if (col1 < M) { Y[(size_t)col1*N + r0] = sum.y; Y[(size_t)col1*N + r1] = sum.w; }
    }
}

extern "C" __global__ __launch_bounds__(128) void gemm_q4_k_m8_mma_sk4(
    const uint4* W_qs, const uint4* W_hdr, const BlockQ8_1* X, float* Y, int N, int K, int M
) { gemm_q4_k_m8_mma_sk_impl<4>(W_qs, W_hdr, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256) void gemm_q4_k_m8_mma_sk8(
    const uint4* W_qs, const uint4* W_hdr, const BlockQ8_1* X, float* Y, int N, int K, int M
) { gemm_q4_k_m8_mma_sk_impl<8>(W_qs, W_hdr, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(128) void gemm_q4_k_m8_mma_2t2w(
    const uint4* __restrict__ W_qs,
    const uint4* __restrict__ W_hdr,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb  = K >> 5;
    const int wid = threadIdx.x >> 5;
    const int sub_t = wid >> 1;
    const int sub_k = wid & 1;
    const int tile = blockIdx.x * 2 + sub_t;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    if ((tile << 4) < N) {
        for (int sb = sub_k; sb < nsb; sb += 2) {
            size_t t_sb = (size_t)tile * nsb + sb;
            uint4 h0 = __ldg(&W_hdr[t_sb * 16 + gid]);
            uint4 h1 = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
            const uint8_t* s0p = (const uint8_t*)&h0 + 4;
            const uint8_t* s1p = (const uint8_t*)&h1 + 4;
            float d0 = fp16_to_f32((uint16_t)(h0.x & 0xffffu)), dm0b = fp16_to_f32((uint16_t)(h0.x >> 16));
            float d1 = fp16_to_f32((uint16_t)(h1.x & 0xffffu)), dm1b = fp16_to_f32((uint16_t)(h1.x >> 16));
            #pragma unroll
            for (int g = 0; g < 4; ++g) {
                int j_lo = g * 2, j_hi = j_lo + 1;
                int b_lo = sb * 8 + j_lo;
                uint32_t bl0 = 0, bl1 = 0, bh0 = 0, bh1 = 0;
                float xdl = 0.0f, xsl = 0.0f, xdh = 0.0f, xsh = 0.0f;
                if (gid < M) {
                    const BlockQ8_1* xbl = &X[(size_t)gid * nb + b_lo];
                    const BlockQ8_1* xbh = xbl + 1;
                    bl0 = (uint32_t)__ldg(&xbl->qs[t]); bl1 = (uint32_t)__ldg(&xbl->qs[t + 4]);
                    xdl = __ldg(&xbl->d); xsl = __ldg(&xbl->s);
                    bh0 = (uint32_t)__ldg(&xbh->qs[t]); bh1 = (uint32_t)__ldg(&xbh->qs[t + 4]);
                    xdh = __ldg(&xbh->d); xsh = __ldg(&xbh->s);
                }
                uint4 wq = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
                int dl0, dl1, dl2, dl3, dh0, dh1, dh2, dh3;
                mma_m16n8k32_s8(dl0, dl1, dl2, dl3, wq.x&0x0f0f0f0fu, wq.y&0x0f0f0f0fu, wq.z&0x0f0f0f0fu, wq.w&0x0f0f0f0fu, bl0, bl1);
                mma_m16n8k32_s8(dh0, dh1, dh2, dh3, (wq.x>>4)&0x0f0f0f0fu, (wq.y>>4)&0x0f0f0f0fu, (wq.z>>4)&0x0f0f0f0fu, (wq.w>>4)&0x0f0f0f0fu, bh0, bh1);
                float xdl0=__shfl_sync(0xffffffffu,xdl,col0*4), xdl1=__shfl_sync(0xffffffffu,xdl,col1*4);
                float xsl0=__shfl_sync(0xffffffffu,xsl,col0*4), xsl1=__shfl_sync(0xffffffffu,xsl,col1*4);
                float xdh0=__shfl_sync(0xffffffffu,xdh,col0*4), xdh1=__shfl_sync(0xffffffffu,xdh,col1*4);
                float xsh0=__shfl_sync(0xffffffffu,xsh,col0*4), xsh1=__shfl_sync(0xffffffffu,xsh,col1*4);
                uint8_t sc0l,mn0l,sc0h,mn0h,sc1l,mn1l,sc1h,mn1h;
                get_scale_min_k4(j_lo,s0p,&sc0l,&mn0l); get_scale_min_k4(j_hi,s0p,&sc0h,&mn0h);
                get_scale_min_k4(j_lo,s1p,&sc1l,&mn1l); get_scale_min_k4(j_hi,s1p,&sc1h,&mn1h);
                a0+=(d0*(float)sc0l*xdl0*(float)dl0 - dm0b*(float)mn0l*xsl0) + (d0*(float)sc0h*xdh0*(float)dh0 - dm0b*(float)mn0h*xsh0);
                a1+=(d0*(float)sc0l*xdl1*(float)dl1 - dm0b*(float)mn0l*xsl1) + (d0*(float)sc0h*xdh1*(float)dh1 - dm0b*(float)mn0h*xsh1);
                a2+=(d1*(float)sc1l*xdl0*(float)dl2 - dm1b*(float)mn1l*xsl0) + (d1*(float)sc1h*xdh0*(float)dh2 - dm1b*(float)mn1h*xsh0);
                a3+=(d1*(float)sc1l*xdl1*(float)dl3 - dm1b*(float)mn1l*xsl1) + (d1*(float)sc1h*xdh1*(float)dh3 - dm1b*(float)mn1h*xsh1);
            }
        }
    }
    __shared__ float4 s_acc[2][2][32];
    s_acc[sub_t][sub_k][lane] = make_float4(a0, a1, a2, a3);
    __syncthreads();
    if (sub_k == 0 && (tile << 4) < N) {
        float4 v0 = s_acc[sub_t][0][lane];
        float4 v1 = s_acc[sub_t][1][lane];
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        if (col0 < M) { Y[(size_t)col0*N + r0] = v0.x+v1.x; Y[(size_t)col0*N + r1] = v0.z+v1.z; }
        if (col1 < M) { Y[(size_t)col1*N + r0] = v0.y+v1.y; Y[(size_t)col1*N + r1] = v0.w+v1.w; }
    }
}

// ---------------- Q8_0 (0% extra VRAM, 1 uint4 load, 1 mma_m16n8k32 per block!) ----------------
extern "C" __global__ void repack_q8_0_to_mma(
    const uint8_t* __restrict__ W_raw,
    uint4* __restrict__ W_qs,
    uint16_t* __restrict__ W_d,
    int N, int K
) {
    const int nb = K >> 5;
    const int n_tiles = N >> 4;
    const size_t row_bytes = (size_t)nb * 34;
    const int idx = blockIdx.x * blockDim.x + threadIdx.x;
    const int total = n_tiles * nb * 32;
    if (idx >= total) return;

    int lane = idx & 31;
    int t_b  = idx >> 5;
    int b    = t_b % nb;
    int tile = t_b / nb;
    int gid  = lane >> 2;
    int t    = lane & 3;
    int r0   = tile * 16 + gid;
    int r1   = r0 + 8;

    const uint8_t* p0 = W_raw + (size_t)r0 * row_bytes + (size_t)b * 34;
    const uint8_t* p1 = W_raw + (size_t)r1 * row_bytes + (size_t)b * 34;
    W_qs[idx] = make_uint4(
        rd_u32_unaligned(p0 + 2 + t * 4),
        rd_u32_unaligned(p1 + 2 + t * 4),
        rd_u32_unaligned(p0 + 2 + (t + 4) * 4),
        rd_u32_unaligned(p1 + 2 + (t + 4) * 4)
    );
    if (lane < 16) {
        int r = tile * 16 + lane;
        const uint8_t* pr = W_raw + (size_t)r * row_bytes + (size_t)b * 34;
        W_d[(size_t)t_b * 16 + lane] = rd_u16_unaligned(pr);
    }
}

template<int N_WARPS_K>
__device__ __forceinline__ void gemm_q8_0_m8_mma_sk_impl(
    const uint4* __restrict__ W_qs,
    const uint16_t* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const int tile = blockIdx.x;
    if ((tile << 4) >= N) return;
    const int wid  = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    for (int b = wid; b < nb; b += N_WARPS_K) {
        size_t t_b = (size_t)tile * nb + b;
        uint32_t b0 = 0, b1 = 0;
        float xd = 0.0f;
        if (gid < M) {
            const BlockQ8_1* xb = &X[(size_t)gid * nb + b];
            b0 = (uint32_t)__ldg(&xb->qs[t]);
            b1 = (uint32_t)__ldg(&xb->qs[t + 4]);
            xd = __ldg(&xb->d);
        }
        uint4 wq = __ldg(&W_qs[t_b * 32 + lane]);
        int d0, d1, d2, d3;
        mma_m16n8k32_s8(d0, d1, d2, d3, wq.x, wq.y, wq.z, wq.w, b0, b1);
        float xd0 = __shfl_sync(0xffffffffu, xd, col0 * 4);
        float xd1 = __shfl_sync(0xffffffffu, xd, col1 * 4);
        float dw0 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid]));
        float dw1 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid + 8]));
        a0 += dw0 * xd0 * (float)d0;
        a1 += dw0 * xd1 * (float)d1;
        a2 += dw1 * xd0 * (float)d2;
        a3 += dw1 * xd1 * (float)d3;
    }
    __shared__ float4 s_acc[N_WARPS_K][32];
    s_acc[wid][lane] = make_float4(a0, a1, a2, a3);
    __syncthreads();
    if (wid == 0) {
        float4 sum = s_acc[0][lane];
        #pragma unroll
        for (int w = 1; w < N_WARPS_K; ++w) {
            float4 v = s_acc[w][lane];
            sum.x += v.x; sum.y += v.y; sum.z += v.z; sum.w += v.w;
        }
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        if (col0 < M) { Y[(size_t)col0*N + r0] = sum.x; Y[(size_t)col0*N + r1] = sum.z; }
        if (col1 < M) { Y[(size_t)col1*N + r0] = sum.y; Y[(size_t)col1*N + r1] = sum.w; }
    }
}

extern "C" __global__ __launch_bounds__(128) void gemm_q8_0_m8_mma_sk4(
    const uint4* W_qs, const uint16_t* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { gemm_q8_0_m8_mma_sk_impl<4>(W_qs, W_d, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256) void gemm_q8_0_m8_mma_sk8(
    const uint4* W_qs, const uint16_t* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { gemm_q8_0_m8_mma_sk_impl<8>(W_qs, W_d, X, Y, N, K, M); }

// ---------------- Q4_0 (DSpark draft! 0% extra VRAM, 1 uint2 load, 1 mma_m16n8k32 per block!) ----------------
extern "C" __global__ void repack_q4_0_to_mma(
    const uint8_t* __restrict__ W_raw,
    uint2* __restrict__ W_qs,
    uint16_t* __restrict__ W_d,
    int N, int K
) {
    const int nb = K >> 5;
    const int n_tiles = N >> 4;
    const size_t row_bytes = (size_t)nb * 18;
    const int idx = blockIdx.x * blockDim.x + threadIdx.x;
    const int total = n_tiles * nb * 32;
    if (idx >= total) return;

    int lane = idx & 31;
    int t_b  = idx >> 5;
    int b    = t_b % nb;
    int tile = t_b / nb;
    int gid  = lane >> 2;
    int t    = lane & 3;
    int r0   = tile * 16 + gid;
    int r1   = r0 + 8;

    const uint8_t* p0 = W_raw + (size_t)r0 * row_bytes + (size_t)b * 18;
    const uint8_t* p1 = W_raw + (size_t)r1 * row_bytes + (size_t)b * 18;
    W_qs[idx] = make_uint2(
        rd_u32_unaligned(p0 + 2 + t * 4),
        rd_u32_unaligned(p1 + 2 + t * 4)
    );
    if (lane < 16) {
        int r = tile * 16 + lane;
        const uint8_t* pr = W_raw + (size_t)r * row_bytes + (size_t)b * 18;
        W_d[(size_t)t_b * 16 + lane] = rd_u16_unaligned(pr);
    }
}

template<int N_WARPS_K>
__device__ __forceinline__ void gemm_q4_0_m8_mma_sk_impl(
    const uint2* __restrict__ W_qs,
    const uint16_t* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const int tile = blockIdx.x;
    if ((tile << 4) >= N) return;
    const int wid  = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    for (int b = wid; b < nb; b += N_WARPS_K) {
        size_t t_b = (size_t)tile * nb + b;
        uint32_t b0 = 0, b1 = 0;
        float xd = 0.0f, xs = 0.0f;
        if (gid < M) {
            const BlockQ8_1* xb = &X[(size_t)gid * nb + b];
            b0 = (uint32_t)__ldg(&xb->qs[t]);
            b1 = (uint32_t)__ldg(&xb->qs[t + 4]);
            xd = __ldg(&xb->d);
            xs = __ldg(&xb->s);
        }
        uint2 wq = __ldg(&W_qs[t_b * 32 + lane]);
        int d0, d1, d2, d3;
        mma_m16n8k32_s8(
            d0, d1, d2, d3,
            wq.x & 0x0f0f0f0fu, wq.y & 0x0f0f0f0fu,
            (wq.x >> 4) & 0x0f0f0f0fu, (wq.y >> 4) & 0x0f0f0f0fu,
            b0, b1
        );
        float xd0 = __shfl_sync(0xffffffffu, xd, col0 * 4);
        float xd1 = __shfl_sync(0xffffffffu, xd, col1 * 4);
        float xs0 = __shfl_sync(0xffffffffu, xs, col0 * 4) * 8.0f;
        float xs1 = __shfl_sync(0xffffffffu, xs, col1 * 4) * 8.0f;
        float dw0 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid]));
        float dw1 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid + 8]));
        a0 += dw0 * (xd0 * (float)d0 - xs0);
        a1 += dw0 * (xd1 * (float)d1 - xs1);
        a2 += dw1 * (xd0 * (float)d2 - xs0);
        a3 += dw1 * (xd1 * (float)d3 - xs1);
    }
    __shared__ float4 s_acc[N_WARPS_K][32];
    s_acc[wid][lane] = make_float4(a0, a1, a2, a3);
    __syncthreads();
    if (wid == 0) {
        float4 sum = s_acc[0][lane];
        #pragma unroll
        for (int w = 1; w < N_WARPS_K; ++w) {
            float4 v = s_acc[w][lane];
            sum.x += v.x; sum.y += v.y; sum.z += v.z; sum.w += v.w;
        }
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        if (col0 < M) { Y[(size_t)col0*N + r0] = sum.x; Y[(size_t)col0*N + r1] = sum.z; }
        if (col1 < M) { Y[(size_t)col1*N + r0] = sum.y; Y[(size_t)col1*N + r1] = sum.w; }
    }
}

extern "C" __global__ __launch_bounds__(128) void gemm_q4_0_m8_mma_sk4(
    const uint2* W_qs, const uint16_t* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { gemm_q4_0_m8_mma_sk_impl<4>(W_qs, W_d, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(256) void gemm_q4_0_m8_mma_sk8(
    const uint2* W_qs, const uint16_t* W_d, const BlockQ8_1* X, float* Y, int N, int K, int M
) { gemm_q4_0_m8_mma_sk_impl<8>(W_qs, W_d, X, Y, N, K, M); }

extern "C" __global__ __launch_bounds__(128) void gemm_q4_0_m8_mma_2t2w(
    const uint2* __restrict__ W_qs,
    const uint16_t* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const int wid = threadIdx.x >> 5;
    const int sub_t = wid >> 1;
    const int sub_k = wid & 1;
    const int tile = blockIdx.x * 2 + sub_t;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    if ((tile << 4) < N) {
        for (int b = sub_k; b < nb; b += 2) {
            size_t t_b = (size_t)tile * nb + b;
            uint32_t b0 = 0, b1 = 0;
            float xd = 0.0f, xs = 0.0f;
            if (gid < M) {
                const BlockQ8_1* xb = &X[(size_t)gid * nb + b];
                b0 = (uint32_t)__ldg(&xb->qs[t]);
                b1 = (uint32_t)__ldg(&xb->qs[t + 4]);
                xd = __ldg(&xb->d);
                xs = __ldg(&xb->s);
            }
            uint2 wq = __ldg(&W_qs[t_b * 32 + lane]);
            int d0, d1, d2, d3;
            mma_m16n8k32_s8(
                d0, d1, d2, d3,
                wq.x & 0x0f0f0f0fu, wq.y & 0x0f0f0f0fu,
                (wq.x >> 4) & 0x0f0f0f0fu, (wq.y >> 4) & 0x0f0f0f0fu,
                b0, b1
            );
            float xd0 = __shfl_sync(0xffffffffu, xd, col0 * 4);
            float xd1 = __shfl_sync(0xffffffffu, xd, col1 * 4);
            float xs0 = __shfl_sync(0xffffffffu, xs, col0 * 4) * 8.0f;
            float xs1 = __shfl_sync(0xffffffffu, xs, col1 * 4) * 8.0f;
            float dw0 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid]));
            float dw1 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid + 8]));
            a0 += dw0 * (xd0 * (float)d0 - xs0);
            a1 += dw0 * (xd1 * (float)d1 - xs1);
            a2 += dw1 * (xd0 * (float)d2 - xs0);
            a3 += dw1 * (xd1 * (float)d3 - xs1);
        }
    }
    __shared__ float4 s_acc[2][2][32];
    s_acc[sub_t][sub_k][lane] = make_float4(a0, a1, a2, a3);
    __syncthreads();
    if (sub_k == 0 && (tile << 4) < N) {
        float4 v0 = s_acc[sub_t][0][lane];
        float4 v1 = s_acc[sub_t][1][lane];
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        if (col0 < M) { Y[(size_t)col0*N + r0] = v0.x+v1.x; Y[(size_t)col0*N + r1] = v0.z+v1.z; }
        if (col1 < M) { Y[(size_t)col1*N + r0] = v0.y+v1.y; Y[(size_t)col1*N + r1] = v0.w+v1.w; }
    }
}
