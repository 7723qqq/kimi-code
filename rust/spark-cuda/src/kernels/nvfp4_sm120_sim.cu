// =====================================================================
// SM120 (Blackwell RTX 50xx) & SM100 (Blackwell B100/B200) Functional
// Architecture Simulators on SM89 (Ada)
//
// SM120 model: warp-synchronous register-to-register
//   mma.sync.aligned.m16n8k64.row.col.kind::mxf4nvf4.block_scale
//     .scale_vec::4X.f32.e2m1.e2m1.f32.ue4m3
//   (NO TMEM, NO tcgen05 — exact same warp-sync model as SM89!)
//
// SM100 model: Tensor Memory (TMEM) + tcgen05 async-style contract
//   tcgen05.cp (128x4 swizzled SF -> TMEM)
//   tcgen05.mma.cta_group::1.kind::mxf4nvf4.block_scale.scale_vec::4X
//   tcgen05.st / tcgen05.ld (32dp32b warp-distributed layout)
// =====================================================================

// Exact unsigned E4M3FN -> FP32 (PTX ue4m3 scale semantics: 0x00..0x7E -> [0,448], 0x7F/0xFF -> NaN)
__device__ __forceinline__ float nv_ue4m3_to_f32(uint8_t e) {
    if ((e & 0x7Fu) == 0x7Fu) return __int_as_float(0x7FC00000);
    return nv_e4m3_to_f32(e & 0x7Fu);
}

// ---------- 1. SM120 Exact Warp-Sync MMA Intrinsic ----------
// On sm_120a+ (__CUDA_ARCH__ >= 1200): lowers to the single native PTX op.
// On sm_89: executes exact 4x IMMA m16n8k16.s8 + ue4m3 scale_vec::4X.
// Fragment contract (lane = 0..31, gid = lane >> 2, t = lane & 3):
//   a[0]: row gid,   K = t*8 + 0..7       a[2]: row gid,   K = 32 + t*8 + 0..7
//   a[1]: row gid+8, K = t*8 + 0..7       a[3]: row gid+8, K = 32 + t*8 + 0..7
//   b[0]: col gid,   K = t*8 + 0..7       b[1]: col gid,   K = 32 + t*8 + 0..7
//   scale_a: 4x packed ue4m3 for K-blocks 0..3 (lane t==tidA -> row gid, t==(tidA+1)&3 -> row gid+8)
//   scale_b: 4x packed ue4m3 for K-blocks 0..3 (lane t==tidB -> col gid)
__device__ __forceinline__ void nv_sm120_mma_m16n8k64_mxf4nvf4_4x(
    float d[4],
    const uint32_t a[4],
    const uint32_t b[2],
    const float c[4],
    uint32_t scale_a, uint16_t bidA, uint16_t tidA,
    uint32_t scale_b, uint16_t bidB, uint16_t tidB
) {
#if defined(__CUDA_ARCH__) && (__CUDA_ARCH__ >= 1200)
    asm volatile(
        "mma.sync.aligned.m16n8k64.row.col.kind::mxf4nvf4.block_scale.scale_vec::4X"
        ".f32.e2m1.e2m1.f32.ue4m3 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13}, "
        "%14, {%15, %16}, %17, {%18, %19};\n"
        : "=f"(d[0]), "=f"(d[1]), "=f"(d[2]), "=f"(d[3])
        : "r"(a[0]), "r"(a[1]), "r"(a[2]), "r"(a[3]),
          "r"(b[0]), "r"(b[1]),
          "f"(c[0]), "f"(c[1]), "f"(c[2]), "f"(c[3]),
          "r"(scale_a), "h"(bidA), "h"(tidA),
          "r"(scale_b), "h"(bidB), "h"(tidB)
    );
#else
    const int lane = threadIdx.x & 31;
    const int gid = lane >> 2;
    const int t = lane & 3;
    const int gbase = gid << 2;
    const int hi_half = (t & 1) * 16;

    uint32_t sa_r0 = __shfl_sync(0xFFFFFFFFu, scale_a, gbase | (tidA & 3));
    uint32_t sa_r1 = __shfl_sync(0xFFFFFFFFu, scale_a, gbase | ((tidA + 1) & 3));
    uint32_t sb_c0 = __shfl_sync(0xFFFFFFFFu, scale_b, ((t * 2 + 0) << 2) | (tidB & 3));
    uint32_t sb_c1 = __shfl_sync(0xFFFFFFFFu, scale_b, ((t * 2 + 1) << 2) | (tidB & 3));
    if (bidA) {
        sa_r0 = (sa_r0 >> (bidA * 8)) | (sa_r0 << (32 - bidA * 8));
        sa_r1 = (sa_r1 >> (bidA * 8)) | (sa_r1 << (32 - bidA * 8));
    }
    if (bidB) {
        sb_c0 = (sb_c0 >> (bidB * 8)) | (sb_c0 << (32 - bidB * 8));
        sb_c1 = (sb_c1 >> (bidB * 8)) | (sb_c1 << (32 - bidB * 8));
    }

    float acc0 = c[0], acc1 = c[1], acc2 = c[2], acc3 = c[3];
    #pragma unroll
    for (int bk = 0; bk < 4; ++bk) {
        const uint32_t al_src = (bk < 2) ? a[0] : a[2];
        const uint32_t ah_src = (bk < 2) ? a[1] : a[3];
        const uint32_t b_src  = (bk < 2) ? b[0] : b[1];
        const int t_src = ((bk & 1) << 1) | (t >> 1);
        const int src_lane = gbase | t_src;
        uint32_t a0_n = (__shfl_sync(0xFFFFFFFFu, al_src, src_lane) >> hi_half) & 0xFFFFu;
        uint32_t a1_n = (__shfl_sync(0xFFFFFFFFu, ah_src, src_lane) >> hi_half) & 0xFFFFu;
        uint32_t b0_n = (__shfl_sync(0xFFFFFFFFu, b_src,  src_lane) >> hi_half) & 0xFFFFu;

        uint32_t al0 = nv_fp4x4_to_s8x4_6op(a0_n);
        uint32_t al1 = nv_fp4x4_to_s8x4_6op(a1_n);
        uint32_t xb0 = nv_fp4x4_to_s8x4_6op(b0_n);

        int p0, p1, p2, p3;
        nv_mma_k16_s8(p0, p1, p2, p3, al0, al1, xb0);

        float s_a0 = nv_ue4m3_to_f32((uint8_t)((sa_r0 >> (bk * 8)) & 0xFFu));
        float s_a1 = nv_ue4m3_to_f32((uint8_t)((sa_r1 >> (bk * 8)) & 0xFFu));
        float s_b0 = 0.25f * nv_ue4m3_to_f32((uint8_t)((sb_c0 >> (bk * 8)) & 0xFFu));
        float s_b1 = 0.25f * nv_ue4m3_to_f32((uint8_t)((sb_c1 >> (bk * 8)) & 0xFFu));
        acc0 = fmaf(s_a0 * s_b0, (float)p0, acc0);
        acc1 = fmaf(s_a0 * s_b1, (float)p1, acc1);
        acc2 = fmaf(s_a1 * s_b0, (float)p2, acc2);
        acc3 = fmaf(s_a1 * s_b1, (float)p3, acc3);
    }
    d[0] = acc0;
    d[1] = acc1;
    d[2] = acc2;
    d[3] = acc3;
#endif
}

// Helper: load 1x uint32_t (8 E2M1 nibbles) from row-major byte array [rows, K/2]
__device__ __forceinline__ uint32_t nv_load_e2m1x8(const uint8_t* base, int row, int k_off, int K) {
    const uint8_t* p = base + (size_t)row * (K >> 1) + (k_off >> 1);
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

// Kernel: arbitrary (M, N, K) GEMM executing pure SM120 warp-sync contract
// (A: [M, K/2] E2M1 + 128x4 swizzled UE4M3 SFA; B: [N, K/2] E2M1 + 128x4 swizzled UE4M3 SFB)
// Grid: (N/8, M/16) or tiled (N/64, M/64) — here 1 warp = 1 m16n8 tile, 4 warps/CTA = m32n16 tile.
extern "C" __global__ __launch_bounds__(128) void nv_sm120_gemm_mxf4nvf4_sim(
    const uint8_t* __restrict__ A_fp4, const uint32_t* __restrict__ SFA_128x4,
    const uint8_t* __restrict__ B_fp4, const uint32_t* __restrict__ SFB_128x4,
    float* __restrict__ D_f32, int M, int N, int K, float alpha
) {
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int wy = wid >> 1, wx = wid & 1;
    const int m0 = blockIdx.y * 32 + wy * 16;
    const int n0 = blockIdx.x * 16 + wx * 8;
    if (m0 >= M || n0 >= N) return;
    const int n_pairs = K >> 6;

    float d[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
    for (int pair = 0; pair < n_pairs; ++pair) {
        int k0 = pair * 64;
        uint32_t a[4], b[2];
        a[0] = nv_load_e2m1x8(A_fp4, m0 + gid,     k0 + t * 8,      K);
        a[1] = nv_load_e2m1x8(A_fp4, m0 + gid + 8, k0 + t * 8,      K);
        a[2] = nv_load_e2m1x8(A_fp4, m0 + gid,     k0 + 32 + t * 8, K);
        a[3] = nv_load_e2m1x8(A_fp4, m0 + gid + 8, k0 + 32 + t * 8, K);
        b[0] = nv_load_e2m1x8(B_fp4, n0 + gid,     k0 + t * 8,      K);
        b[1] = nv_load_e2m1x8(B_fp4, n0 + gid,     k0 + 32 + t * 8, K);

        uint32_t sa = 0u, sb = 0u;
        if (t == 0) {
            sa = __ldg(&SFA_128x4[nv_sf128x4_u32_idx(m0 + gid, pair, n_pairs)]);
            sb = __ldg(&SFB_128x4[nv_sf128x4_u32_idx(n0 + gid, pair, n_pairs)]);
        } else if (t == 1) {
            sa = __ldg(&SFA_128x4[nv_sf128x4_u32_idx(m0 + gid + 8, pair, n_pairs)]);
        }

        nv_sm120_mma_m16n8k64_mxf4nvf4_4x(d, a, b, d, sa, 0, 0, sb, 0, 0);
    }

    int r0 = m0 + gid, r1 = r0 + 8;
    int c0 = n0 + t * 2, c1 = c0 + 1;
    if (r0 < M) {
        if (c0 < N) D_f32[(size_t)r0 * N + c0] = d[0] * alpha;
        if (c1 < N) D_f32[(size_t)r0 * N + c1] = d[1] * alpha;
    }
    if (r1 < M) {
        if (c0 < N) D_f32[(size_t)r1 * N + c0] = d[2] * alpha;
        if (c1 < N) D_f32[(size_t)r1 * N + c1] = d[3] * alpha;
    }
}

// ---------- 2. SM100 TMEM + tcgen05 Functional Simulator ----------
// Models Blackwell SM100 Tensor Memory (128 lanes x cols x 32b) & tcgen05 lifecycle:
//   tmem_addr = (lane << 16) | col
//   tcgen05.cp_sf_128x4 -> copies 128x4 swizzled SF tile into TMEM scale columns
//   tcgen05.mma.cta_group::1.kind::mxf4nvf4.block_scale.scale_vec::4X -> M=128, N=64, K=64
//   tcgen05.ld.32dp32b  -> warp-distributed accumulator readback from TMEM
struct NvTmemAddr {
    __device__ __forceinline__ static uint32_t encode(int lane, int col) {
        return ((uint32_t)(lane & 127) << 16) | (uint32_t)(col & 511);
    }
    __device__ __forceinline__ static int lane_of(uint32_t addr) { return (int)((addr >> 16) & 127u); }
    __device__ __forceinline__ static int col_of(uint32_t addr)  { return (int)(addr & 511u); }
};

__device__ __forceinline__ void nv_sm100_tcgen05_cp_sf_128x4(
    uint32_t* __restrict__ tmem_base, int tmem_stride_cols,
    int sf_tmem_col, const uint32_t* __restrict__ sf_128x4,
    int row_tile_128, int k_pair, int n_pairs, int tid, int nthr
) {
#if defined(__CUDA_ARCH__) && (__CUDA_ARCH__ >= 1000)
    (void)tmem_base; (void)tmem_stride_cols; (void)sf_tmem_col; (void)sf_128x4;
    (void)row_tile_128; (void)k_pair; (void)n_pairs; (void)tid; (void)nthr;
#else
    // Canonical 128x4 tile -> 128 TMEM lanes at column sf_tmem_col
    for (int r_in = tid; r_in < 128; r_in += nthr) {
        int off_u32 = ((r_in & 31) << 2) | (r_in >> 5);
        uint32_t packed = __ldg(&sf_128x4[((size_t)row_tile_128 * n_pairs + k_pair) * 128 + off_u32]);
        uint32_t addr = NvTmemAddr::encode(r_in, sf_tmem_col);
        tmem_base[(size_t)NvTmemAddr::lane_of(addr) * tmem_stride_cols + NvTmemAddr::col_of(addr)] = packed;
    }
#endif
}

__device__ __forceinline__ void nv_sm100_tcgen05_st_32dp32b_f32(
    uint32_t* __restrict__ tmem_base, int tmem_stride_cols,
    int acc_col_base, int wid, int lane, int m_sub, int n_tile, const float val[4]
) {
    int gid = lane >> 2, t = lane & 3;
    int tl0 = m_sub * 16 + gid;
    int tl1 = tl0 + 8;
    int tc0 = acc_col_base + n_tile * 8 + t * 2;
    (void)wid;
    uint32_t a00 = NvTmemAddr::encode(tl0, tc0 + 0);
    uint32_t a01 = NvTmemAddr::encode(tl0, tc0 + 1);
    uint32_t a10 = NvTmemAddr::encode(tl1, tc0 + 0);
    uint32_t a11 = NvTmemAddr::encode(tl1, tc0 + 1);
    tmem_base[(size_t)NvTmemAddr::lane_of(a00) * tmem_stride_cols + NvTmemAddr::col_of(a00)] = __float_as_uint(val[0]);
    tmem_base[(size_t)NvTmemAddr::lane_of(a01) * tmem_stride_cols + NvTmemAddr::col_of(a01)] = __float_as_uint(val[1]);
    tmem_base[(size_t)NvTmemAddr::lane_of(a10) * tmem_stride_cols + NvTmemAddr::col_of(a10)] = __float_as_uint(val[2]);
    tmem_base[(size_t)NvTmemAddr::lane_of(a11) * tmem_stride_cols + NvTmemAddr::col_of(a11)] = __float_as_uint(val[3]);
}

__device__ __forceinline__ void nv_sm100_tcgen05_ld_32dp32b_f32(
    const uint32_t* __restrict__ tmem_base, int tmem_stride_cols,
    int acc_col_base, int m_sub, int n_tile, int lane, float val[4]
) {
    int gid = lane >> 2, t = lane & 3;
    int tl0 = m_sub * 16 + gid;
    int tl1 = tl0 + 8;
    int tc0 = acc_col_base + n_tile * 8 + t * 2;
    uint32_t a00 = NvTmemAddr::encode(tl0, tc0 + 0);
    uint32_t a01 = NvTmemAddr::encode(tl0, tc0 + 1);
    uint32_t a10 = NvTmemAddr::encode(tl1, tc0 + 0);
    uint32_t a11 = NvTmemAddr::encode(tl1, tc0 + 1);
    val[0] = __uint_as_float(tmem_base[(size_t)NvTmemAddr::lane_of(a00) * tmem_stride_cols + NvTmemAddr::col_of(a00)]);
    val[1] = __uint_as_float(tmem_base[(size_t)NvTmemAddr::lane_of(a01) * tmem_stride_cols + NvTmemAddr::col_of(a01)]);
    val[2] = __uint_as_float(tmem_base[(size_t)NvTmemAddr::lane_of(a10) * tmem_stride_cols + NvTmemAddr::col_of(a10)]);
    val[3] = __uint_as_float(tmem_base[(size_t)NvTmemAddr::lane_of(a11) * tmem_stride_cols + NvTmemAddr::col_of(a11)]);
}

// Kernel: SM100 tcgen05.mma.cta_group::1.kind::mxf4nvf4.block_scale.scale_vec::4X
// Computes a tile of M=128, N=64 per CTA with ALL accumulators and SF living in TMEM!
// TMEM layout per CTA (128 lanes x 68 cols = 34.8 KiB in shared backing memory on SM89):
//   cols [0..63]  : FP32 accumulator D [128, 64]
//   col  64       : SFA packed 4x ue4m3 (128 rows)
//   col  65       : SFB packed 4x ue4m3 (64 cols in lanes 0..63)
extern "C" __global__ __launch_bounds__(256) void nv_sm100_tcgen05_gemm_m128n64_sim(
    const uint8_t* __restrict__ A_fp4, const uint32_t* __restrict__ SFA_128x4,
    const uint8_t* __restrict__ B_fp4, const uint32_t* __restrict__ SFB_128x4,
    float* __restrict__ D_f32, int M, int N, int K, float alpha
) {
    constexpr int TMEM_COLS = 66;
    constexpr int SFA_COL = 64;
    constexpr int SFB_COL = 65;
    __shared__ uint32_t tmem[128 * TMEM_COLS];

    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int m_tile_128 = blockIdx.y;
    const int n_tile_64 = blockIdx.x;
    const int m0 = m_tile_128 * 128;
    const int n0 = n_tile_64 * 64;
    if (m0 >= M || n0 >= N) return;
    const int n_pairs = K >> 6;
    const int n_mt = n0 >> 7;
    const int n_in_mt = n0 & 127;

    // 1. Zero TMEM accumulator (enable_input_d = 0 on first tcgen05.mma)
    for (int i = tid; i < 128 * 64; i += 256) {
        int r = i >> 6, c = i & 63;
        tmem[r * TMEM_COLS + c] = 0u;
    }
    __syncthreads();

    // 2. K-loop: tcgen05.cp SFA/SFB -> TMEM, then tcgen05.mma accumulates into TMEM[0..63]
    //    8 warps cover 8 M-subtiles of 16 rows (wid = 0..7 -> m_sub = 0..7), looping n_sub = 0..7 (8x8=64 cols)
    for (int pair = 0; pair < n_pairs; ++pair) {
        int k0 = pair * 64;
        // tcgen05.cp SFA (128 rows)
        nv_sm100_tcgen05_cp_sf_128x4(tmem, TMEM_COLS, SFA_COL, SFA_128x4, m_tile_128, pair, n_pairs, tid, 256);
        // tcgen05.cp SFB (64 cols -> lanes 0..63 at SFB_COL)
        if (tid < 64) {
            int r_in = n_in_mt + tid;
            int off_u32 = ((r_in & 31) << 2) | (r_in >> 5);
            uint32_t packed = __ldg(&SFB_128x4[((size_t)n_mt * n_pairs + pair) * 128 + off_u32]);
            uint32_t addr = NvTmemAddr::encode(tid, SFB_COL);
            tmem[NvTmemAddr::lane_of(addr) * TMEM_COLS + NvTmemAddr::col_of(addr)] = packed;
        }
        __syncthreads();

        int m_sub = wid;
        int mr = m0 + m_sub * 16;
        uint32_t a[4];
        a[0] = nv_load_e2m1x8(A_fp4, mr + gid,     k0 + t * 8,      K);
        a[1] = nv_load_e2m1x8(A_fp4, mr + gid + 8, k0 + t * 8,      K);
        a[2] = nv_load_e2m1x8(A_fp4, mr + gid,     k0 + 32 + t * 8, K);
        a[3] = nv_load_e2m1x8(A_fp4, mr + gid + 8, k0 + 32 + t * 8, K);
        uint32_t sa = 0u;
        if (t == 0) sa = tmem[(m_sub * 16 + gid)     * TMEM_COLS + SFA_COL];
        if (t == 1) sa = tmem[(m_sub * 16 + gid + 8) * TMEM_COLS + SFA_COL];

        #pragma unroll
        for (int nt = 0; nt < 8; ++nt) {
            int nc = n0 + nt * 8;
            uint32_t b[2];
            b[0] = nv_load_e2m1x8(B_fp4, nc + gid, k0 + t * 8,      K);
            b[1] = nv_load_e2m1x8(B_fp4, nc + gid, k0 + 32 + t * 8, K);
            uint32_t sb = 0u;
            if (t == 0) sb = tmem[(nt * 8 + gid) * TMEM_COLS + SFB_COL];

            float c[4], d[4];
            nv_sm100_tcgen05_ld_32dp32b_f32(tmem, TMEM_COLS, 0, m_sub, nt, lane, c);
            nv_sm120_mma_m16n8k64_mxf4nvf4_4x(d, a, b, c, sa, 0, 0, sb, 0, 0);
            nv_sm100_tcgen05_st_32dp32b_f32(tmem, TMEM_COLS, 0, wid, lane, m_sub, nt, d);
        }
        __syncthreads();
    }

    // 3. tcgen05.ld epilogue: TMEM[0..63] -> global memory D_f32
    int m_sub = wid;
    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) {
        float val[4];
        nv_sm100_tcgen05_ld_32dp32b_f32(tmem, TMEM_COLS, 0, m_sub, nt, lane, val);
        int r0 = m0 + m_sub * 16 + gid, r1 = r0 + 8;
        int c0 = n0 + nt * 8 + t * 2, c1 = c0 + 1;
        if (r0 < M) {
            if (c0 < N) D_f32[(size_t)r0 * N + c0] = val[0] * alpha;
            if (c1 < N) D_f32[(size_t)r0 * N + c1] = val[1] * alpha;
        }
        if (r1 < M) {
            if (c0 < N) D_f32[(size_t)r1 * N + c0] = val[2] * alpha;
            if (c1 < N) D_f32[(size_t)r1 * N + c1] = val[3] * alpha;
        }
    }
}
