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

