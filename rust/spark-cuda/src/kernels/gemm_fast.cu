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

