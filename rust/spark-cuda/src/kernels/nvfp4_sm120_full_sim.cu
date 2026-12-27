// =====================================================================
// Complete Blackwell SM120 / SM100 NVFP4 Functional ISA Suite on SM89
// Extends nvfp4_sm100.cu & nvfp4_sm120_sim.cu with every remaining op:
//   1. Exact PTX conversion contract:
//        cvt.rn.satfinite.e2m1x2.f32 / bf16x2
//        cvt.rs.satfinite.e2m1x4.f32 (stochastic rounding w/ rbits)
//        cvt.rn.f16x2.e2m1x2 / cvt.rn.bf16x2.e2m1x2
//        cvt.rn.satfinite.ue8m0x2.f32 / ue8m0 -> f32
//   2. MXFP4 mma.sync.m16n8k64.kind::mxf4.block_scale.scale_vec::2X.ue8m0
//   3. Mixed FP8xFP4 mma.sync.m16n8k32.kind::mxf8f6f4.block_scale (e4m3 x e2m1)
//      using SM89 native QMMA m16n8k32.f32.e4m3.e4m3.f32!
//   4. 2:4 Structured Sparsity:
//        mma.sp::ordered_metadata.sync.m16n8k128.kind::mxf4nvf4.scale_vec::4X
//   5. TMA 2D cp.async.bulk.tensor + mbarrier phase/arrive/wait simulator
//   6. SM100 tcgen05.mma.cta_group::2 (2-SM cooperative pair, M=256, N=128, K=64)
//   7. Full cuBLASLt-style NVFP4 epilogue: D = alpha*(A@B) + beta*C -> FP32/BF16
// =====================================================================

// ---------- 1. Exact PTX E2M1 / UE8M0 Conversion Contracts ----------
__device__ __forceinline__ float nv_e2m1_nib_to_f32(uint32_t nib) {
    uint32_t mag = nib & 7u;
    float v;
    if (mag == 0u)      v = 0.0f;
    else if (mag == 1u) v = 0.5f;
    else if (mag == 2u) v = 1.0f;
    else if (mag == 3u) v = 1.5f;
    else if (mag == 4u) v = 2.0f;
    else if (mag == 5u) v = 3.0f;
    else if (mag == 6u) v = 4.0f;
    else                v = 6.0f;
    return (nib & 8u) ? -v : v;
}

// cvt.rn.satfinite.e2m1.f32: exact IEEE round-to-nearest-even ties-to-even!
// Ties: 0.25->0, 0.75->1.0, 1.25->1.0, 1.75->2.0, 2.5->2.0, 3.5->4.0, 5.0->4.0
// NaN/Inf saturate cleanly to +/-6.0 (0x7/0xF), preserving sign of -0.0 (0x8).
__device__ __forceinline__ uint8_t nv_cvt_rn_satfinite_e2m1_f32(float x) {
    uint32_t bits = __float_as_uint(x);
    uint32_t sign = (bits >> 31) ? 8u : 0u;
    if ((bits & 0x7F800000u) == 0x7F800000u) {
        return (uint8_t)(sign | 7u);
    }
    float a = fabsf(x);
    uint32_t mag;
    if (a <= 0.25f)      mag = 0u; // tie 0.25 -> 0 (even)
    else if (a < 0.75f)  mag = 1u; // 0.5
    else if (a <= 1.25f) mag = 2u; // tie 0.75 -> 1.0 (even), tie 1.25 -> 1.0 (even)
    else if (a < 1.75f)  mag = 3u; // 1.5
    else if (a <= 2.5f)  mag = 4u; // tie 1.75 -> 2.0 (even), tie 2.5 -> 2.0 (even)
    else if (a < 3.5f)   mag = 5u; // 3.0
    else if (a <= 5.0f)  mag = 6u; // tie 3.5 -> 4.0 (even), tie 5.0 -> 4.0 (even)
    else                 mag = 7u; // 6.0 (saturate)
    return (uint8_t)(sign | mag);
}

__device__ __forceinline__ uint8_t nv_cvt_rn_satfinite_e2m1x2_f32(float a_hi, float b_lo) {
#if defined(__CUDA_ARCH__) && (__CUDA_ARCH__ >= 1000)
    uint32_t res;
    asm volatile("cvt.rn.satfinite.e2m1x2.f32 %0, %1, %2;" : "=r"(res) : "f"(a_hi), "f"(b_lo));
    return (uint8_t)(res & 0xFFu);
#else
    return (uint8_t)(nv_cvt_rn_satfinite_e2m1_f32(b_lo) | (nv_cvt_rn_satfinite_e2m1_f32(a_hi) << 4));
#endif
}

// cvt.rs.satfinite.e2m1.f32: hardware-style stochastic rounding using 13-bit fraction rbits
__device__ __forceinline__ uint8_t nv_cvt_rs_satfinite_e2m1_f32(float x, uint32_t r13) {
    const float lut[8] = { 0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f };
    uint32_t bits = __float_as_uint(x);
    uint32_t sign = (bits >> 31) ? 8u : 0u;
    if ((bits & 0x7F800000u) == 0x7F800000u) return (uint8_t)(sign | 7u);
    float a = fabsf(x);
    if (a >= 6.0f) return (uint8_t)(sign | 7u);
    if (a == 0.0f) return (uint8_t)sign;
    int lo = 0;
    #pragma unroll
    for (int i = 1; i < 7; ++i) lo += (a >= lut[i]);
    float prob = (a - lut[lo]) / (lut[lo + 1] - lut[lo]);
    float u = (float)(r13 & 0x1FFFu) * (1.0f / 8192.0f);
    uint32_t mag = (uint32_t)(lo + (u < prob ? 1 : 0));
    return (uint8_t)(sign | mag);
}

__device__ __forceinline__ uint32_t nv_cvt_rn_f16x2_e2m1x2(uint8_t p) {
#if defined(__CUDA_ARCH__) && (__CUDA_ARCH__ >= 1000)
    uint32_t h2;
    asm volatile("cvt.rn.f16x2.e2m1x2 %0, %1;" : "=r"(h2) : "h"((uint16_t)p));
    return h2;
#else
    return nv_f32x2_to_f16x2(nv_e2m1_nib_to_f32(p & 0xFu), nv_e2m1_nib_to_f32(p >> 4));
#endif
}

__device__ __forceinline__ uint32_t nv_cvt_rn_bf16x2_e2m1x2(uint8_t p) {
    float f0 = nv_e2m1_nib_to_f32(p & 0xFu);
    float f1 = nv_e2m1_nib_to_f32(p >> 4);
    uint16_t b0 = (uint16_t)((__float_as_uint(f0) + 0x7FFFu + ((__float_as_uint(f0) >> 16) & 1u)) >> 16);
    uint16_t b1 = (uint16_t)((__float_as_uint(f1) + 0x7FFFu + ((__float_as_uint(f1) >> 16) & 1u)) >> 16);
    return (uint32_t)b0 | ((uint32_t)b1 << 16);
}

// UE8M0 (OCP MX power-of-two scale): 0x00..0xFE -> 2^(e-127), 0xFF -> NaN
__device__ __forceinline__ float nv_ue8m0_to_f32(uint8_t e) {
    if (e == 0xFFu) return __int_as_float(0x7FC00000);
    if (e == 0x00u) return __uint_as_float(0x00400000); // 2^-126 subnormal min per OCP MX? Actually 2^-127 = 0x00400000 (denorm)
    return __uint_as_float((uint32_t)e << 23);
}

__device__ __forceinline__ uint8_t nv_cvt_rn_satfinite_ue8m0_f32(float x) {
    uint32_t bits = __float_as_uint(x);
    if ((bits & 0x7F800000u) == 0x7F800000u) return 0xFFu; // NaN/Inf -> 0xFF
    float a = fabsf(x);
    if (a == 0.0f) return 0x00u;
    int exp = (int)((bits >> 23) & 0xFFu);
    uint32_t mant = bits & 0x7FFFFFu;
    if (exp == 0) return 0x00u;
    // Round power-of-two to nearest (ties to up in ceil mode; here RNE round)
    if (mant > 0x400000u || (mant == 0x400000u && (exp & 1))) exp += 1;
    if (exp > 0xFE) exp = 0xFE;
    return (uint8_t)exp;
}

extern "C" __global__ __launch_bounds__(256) void nv_test_cvt_contracts(
    const float* __restrict__ in_f32,
    const uint32_t* __restrict__ rbits,
    uint8_t* __restrict__ out_rn_x2,
    uint8_t* __restrict__ out_rs_x2,
    uint32_t* __restrict__ out_f16x2,
    uint32_t* __restrict__ out_bf16x2,
    uint8_t* __restrict__ out_ue8m0,
    int n_pairs
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n_pairs) return;
    float f0 = in_f32[2 * i + 0];
    float f1 = in_f32[2 * i + 1];
    uint8_t prn = nv_cvt_rn_satfinite_e2m1x2_f32(f1, f0);
    uint32_t r = rbits[i];
    uint8_t prs = (uint8_t)(nv_cvt_rs_satfinite_e2m1_f32(f0, r & 0x1FFFu) |
                            (nv_cvt_rs_satfinite_e2m1_f32(f1, (r >> 13) & 0x1FFFu) << 4));
    out_rn_x2[i] = prn;
    out_rs_x2[i] = prs;
    out_f16x2[i] = nv_cvt_rn_f16x2_e2m1x2(prn);
    out_bf16x2[i] = nv_cvt_rn_bf16x2_e2m1x2(prn);
    out_ue8m0[i] = nv_cvt_rn_satfinite_ue8m0_f32(f0);
}

// ---------- 2. MXFP4 (K=32, UE8M0, scale_vec::2X) SM120 Intrinsic ----------
__device__ __forceinline__ void nv_sm120_mma_m16n8k64_mxf4_2x(
    float d[4], const uint32_t a[4], const uint32_t b[2], const float c[4],
    uint32_t scale_a, uint16_t bidA, uint16_t tidA,
    uint32_t scale_b, uint16_t bidB, uint16_t tidB
) {
#if defined(__CUDA_ARCH__) && (__CUDA_ARCH__ >= 1200)
    asm volatile(
        "mma.sync.aligned.m16n8k64.row.col.kind::mxf4.block_scale.scale_vec::2X"
        ".f32.e2m1.e2m1.f32.ue8m0 "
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
    const int lane = threadIdx.x & 31, gid = lane >> 2, t = lane & 3;
    const int gbase = gid << 2, hi_half = (t & 1) * 16;
    uint32_t sa_r0 = __shfl_sync(0xFFFFFFFFu, scale_a, gbase | (tidA & 3));
    uint32_t sa_r1 = __shfl_sync(0xFFFFFFFFu, scale_a, gbase | ((tidA + 1) & 3));
    uint32_t sb_c0 = __shfl_sync(0xFFFFFFFFu, scale_b, ((t * 2 + 0) << 2) | (tidB & 3));
    uint32_t sb_c1 = __shfl_sync(0xFFFFFFFFu, scale_b, ((t * 2 + 1) << 2) | (tidB & 3));
    (void)bidA; (void)bidB;
    float acc0 = c[0], acc1 = c[1], acc2 = c[2], acc3 = c[3];
    // K=64 = 2x K32 blocks with UE8M0 power-of-two scales! Exact integer IMMA m16n8k32 per block!
    #pragma unroll
    for (int blk32 = 0; blk32 < 2; ++blk32) {
        const uint32_t al_src = (blk32 == 0) ? a[0] : a[2];
        const uint32_t ah_src = (blk32 == 0) ? a[1] : a[3];
        const uint32_t b_src  = (blk32 == 0) ? b[0] : b[1];
        int p0_tot = 0, p1_tot = 0, p2_tot = 0, p3_tot = 0;
        #pragma unroll
        for (int sub = 0; sub < 2; ++sub) {
            int t_src = (sub << 1) | (t >> 1);
            int src_lane = gbase | t_src;
            uint32_t a0_n = (__shfl_sync(0xFFFFFFFFu, al_src, src_lane) >> hi_half) & 0xFFFFu;
            uint32_t a1_n = (__shfl_sync(0xFFFFFFFFu, ah_src, src_lane) >> hi_half) & 0xFFFFu;
            uint32_t b0_n = (__shfl_sync(0xFFFFFFFFu, b_src,  src_lane) >> hi_half) & 0xFFFFu;
            int p0, p1, p2, p3;
            nv_mma_k16_s8(p0, p1, p2, p3, nv_fp4x4_to_s8x4_6op(a0_n), nv_fp4x4_to_s8x4_6op(a1_n), nv_fp4x4_to_s8x4_6op(b0_n));
            p0_tot += p0; p1_tot += p1; p2_tot += p2; p3_tot += p3;
        }
        float s_a0 = nv_ue8m0_to_f32((uint8_t)((sa_r0 >> (blk32 * 8)) & 0xFFu));
        float s_a1 = nv_ue8m0_to_f32((uint8_t)((sa_r1 >> (blk32 * 8)) & 0xFFu));
        float s_b0 = 0.25f * nv_ue8m0_to_f32((uint8_t)((sb_c0 >> (blk32 * 8)) & 0xFFu));
        float s_b1 = 0.25f * nv_ue8m0_to_f32((uint8_t)((sb_c1 >> (blk32 * 8)) & 0xFFu));
        acc0 = fmaf(s_a0 * s_b0, (float)p0_tot, acc0);
        acc1 = fmaf(s_a0 * s_b1, (float)p1_tot, acc1);
        acc2 = fmaf(s_a1 * s_b0, (float)p2_tot, acc2);
        acc3 = fmaf(s_a1 * s_b1, (float)p3_tot, acc3);
    }
    d[0] = acc0; d[1] = acc1; d[2] = acc2; d[3] = acc3;
#endif
}

extern "C" __global__ __launch_bounds__(128) void nv_sm120_gemm_mxf4_ue8m0_sim(
    const uint8_t* __restrict__ A_fp4, const uint8_t* __restrict__ SFA_rm,
    const uint8_t* __restrict__ B_fp4, const uint8_t* __restrict__ SFB_rm,
    float* __restrict__ D_f32, int M, int N, int K
) {
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int m0 = blockIdx.y * 32 + (wid >> 1) * 16;
    const int n0 = blockIdx.x * 16 + (wid & 1) * 8;
    if (m0 >= M || n0 >= N) return;
    const int nb32 = K >> 5, n_k64 = K >> 6;
    float d[4] = {};
    for (int pair = 0; pair < n_k64; ++pair) {
        int k0 = pair * 64;
        uint32_t a[4] = {
            nv_load_e2m1x8(A_fp4, m0 + gid,     k0 + t * 8,      K),
            nv_load_e2m1x8(A_fp4, m0 + gid + 8, k0 + t * 8,      K),
            nv_load_e2m1x8(A_fp4, m0 + gid,     k0 + 32 + t * 8, K),
            nv_load_e2m1x8(A_fp4, m0 + gid + 8, k0 + 32 + t * 8, K),
        };
        uint32_t b[2] = {
            nv_load_e2m1x8(B_fp4, n0 + gid, k0 + t * 8,      K),
            nv_load_e2m1x8(B_fp4, n0 + gid, k0 + 32 + t * 8, K),
        };
        uint32_t sa = 0u, sb = 0u;
        if (t == 0) {
            sa = (uint32_t)SFA_rm[(m0 + gid) * nb32 + pair * 2] | ((uint32_t)SFA_rm[(m0 + gid) * nb32 + pair * 2 + 1] << 8);
            sb = (uint32_t)SFB_rm[(n0 + gid) * nb32 + pair * 2] | ((uint32_t)SFB_rm[(n0 + gid) * nb32 + pair * 2 + 1] << 8);
        } else if (t == 1) {
            sa = (uint32_t)SFA_rm[(m0 + gid + 8) * nb32 + pair * 2] | ((uint32_t)SFA_rm[(m0 + gid + 8) * nb32 + pair * 2 + 1] << 8);
        }
        nv_sm120_mma_m16n8k64_mxf4_2x(d, a, b, d, sa, 0, 0, sb, 0, 0);
    }
    int r0 = m0 + gid, r1 = r0 + 8, c0 = n0 + t * 2, c1 = c0 + 1;
    if (r0 < M) { if (c0 < N) D_f32[(size_t)r0 * N + c0] = d[0]; if (c1 < N) D_f32[(size_t)r0 * N + c1] = d[1]; }
    if (r1 < M) { if (c0 < N) D_f32[(size_t)r1 * N + c0] = d[2]; if (c1 < N) D_f32[(size_t)r1 * N + c1] = d[3]; }
}

// ---------- 3. Mixed FP8 x FP4 (m16n8k32.kind::mxf8f6f4.e4m3.e2m1.ue8m0) ----------
// Uses SM89 NATIVE QMMA m16n8k32.f32.e4m3.e4m3.f32! (Exact lossless E2M1 -> E4M3!)
__device__ __forceinline__ void nv_mma_k32_e4m3_sm89(
    float d[4], uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%0, %1, %2, %3};\n"
        : "+f"(d[0]), "+f"(d[1]), "+f"(d[2]), "+f"(d[3])
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1)
    );
}

extern "C" __global__ __launch_bounds__(128) void nv_sm120_gemm_mxf8f6f4_e4m3_e2m1_sim(
    const uint8_t* __restrict__ A_e4m3, const uint8_t* __restrict__ SFA_ue8,
    const uint8_t* __restrict__ B_e2m1, const uint8_t* __restrict__ SFB_ue8,
    float* __restrict__ D_f32, int M, int N, int K
) {
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int m0 = blockIdx.y * 32 + (wid >> 1) * 16;
    const int n0 = blockIdx.x * 16 + (wid & 1) * 8;
    if (m0 >= M || n0 >= N) return;
    const int nb32 = K >> 5;
    float d[4] = {};
    for (int blk = 0; blk < nb32; ++blk) {
        int k0 = blk * 32;
        auto ld_u32 = [](const uint8_t* p) -> uint32_t {
            return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
        };
        uint32_t a0 = ld_u32(A_e4m3 + (size_t)(m0 + gid)     * K + k0 + t * 4);
        uint32_t a1 = ld_u32(A_e4m3 + (size_t)(m0 + gid + 8) * K + k0 + t * 4);
        uint32_t a2 = ld_u32(A_e4m3 + (size_t)(m0 + gid)     * K + k0 + 16 + t * 4);
        uint32_t a3 = ld_u32(A_e4m3 + (size_t)(m0 + gid + 8) * K + k0 + 16 + t * 4);
        const uint8_t* bp0 = B_e2m1 + (size_t)(n0 + gid) * (K >> 1) + ((k0 + t * 4) >> 1);
        const uint8_t* bp1 = B_e2m1 + (size_t)(n0 + gid) * (K >> 1) + ((k0 + 16 + t * 4) >> 1);
        uint32_t b0 = nv_fp4x4_to_e4m3x4((uint16_t)bp0[0] | ((uint16_t)bp0[1] << 8));
        uint32_t b1 = nv_fp4x4_to_e4m3x4((uint16_t)bp1[0] | ((uint16_t)bp1[1] << 8));
        float part[4] = {};
        nv_mma_k32_e4m3_sm89(part, a0, a1, a2, a3, b0, b1);
        float sa0 = nv_ue8m0_to_f32(SFA_ue8[(m0 + gid) * nb32 + blk]);
        float sa1 = nv_ue8m0_to_f32(SFA_ue8[(m0 + gid + 8) * nb32 + blk]);
        float sb0 = nv_ue8m0_to_f32(SFB_ue8[(n0 + t * 2 + 0) * nb32 + blk]);
        float sb1 = nv_ue8m0_to_f32(SFB_ue8[(n0 + t * 2 + 1) * nb32 + blk]);
        d[0] = fmaf(sa0 * sb0, part[0], d[0]);
        d[1] = fmaf(sa0 * sb1, part[1], d[1]);
        d[2] = fmaf(sa1 * sb0, part[2], d[2]);
        d[3] = fmaf(sa1 * sb1, part[3], d[3]);
    }
    int r0 = m0 + gid, r1 = r0 + 8, c0 = n0 + t * 2, c1 = c0 + 1;
    if (r0 < M) { if (c0 < N) D_f32[(size_t)r0 * N + c0] = d[0]; if (c1 < N) D_f32[(size_t)r0 * N + c1] = d[1]; }
    if (r1 < M) { if (c0 < N) D_f32[(size_t)r1 * N + c0] = d[2]; if (c1 < N) D_f32[(size_t)r1 * N + c1] = d[3]; }
}

// ---------- 4. 2:4 Structured Sparsity (mma.sp::ordered_metadata.m16n8k128.mxf4nvf4) ----------
// Each group of 4 K-elements of A has 2 stored non-zero E2M1 values + 2x 2-bit indices in meta_u32!
// Expands exact 2:4 compressed A + metadata -> dense K=128 slice -> executes SM120 mxf4nvf4!
extern "C" __global__ __launch_bounds__(128) void nv_sm120_sp_mxf4nvf4_2to4_sim(
    const uint8_t* __restrict__ A_comp_fp4, // [M, K/4] (50% compressed E2M1!)
    const uint32_t* __restrict__ A_meta,    // [M, K/64] (each u32 holds 16x 2-bit indices = 8 groups of 4 = 32 logical K? Wait: 2 indices x 2 bits = 4 bits/group, 16 groups = 64 logical K!)
    const uint8_t* __restrict__ SFA_rm,     // [M, K/16] ue4m3
    const uint8_t* __restrict__ B_fp4,      // [N, K/2] dense E2M1
    const uint8_t* __restrict__ SFB_rm,     // [N, K/16] ue4m3
    float* __restrict__ D_f32, int M, int N, int K
) {
    // 1 warp = 1 m16n8 tile
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int m0 = blockIdx.y * 32 + (wid >> 1) * 16;
    const int n0 = blockIdx.x * 16 + (wid & 1) * 8;
    if (m0 >= M || n0 >= N) return;
    const int nb16 = K >> 4, n_k64 = K >> 6;
    const int half_k = K >> 1, quarter_k = K >> 2;
    float d[4] = {};
    for (int k64 = 0; k64 < n_k64; ++k64) {
        int k_base = k64 * 64;
        // Reconstruct dense E2M1 bytes for row gid and row gid+8 into warp registers (zero SMEM!)
        auto unpack_2to4_8 = [&](int row, int k_off) -> uint32_t {
            // A_meta: uint32_t [M, K/32], 8 groups of 4 logical K x 4 bits (2x 2-bit indices) per word
            int half_idx = k_off >> 5;
            uint32_t mword = A_meta[(size_t)row * (K >> 5) + half_idx];
            uint32_t out = 0u;
            #pragma unroll
            for (int gi = 0; gi < 2; ++gi) {
                int grp = (k_off >> 2) + gi;
                int local_g = grp & 7;
                uint32_t i0 = (mword >> (local_g * 4 + 0)) & 0x3u;
                uint32_t i1 = (mword >> (local_g * 4 + 2)) & 0x3u;
                uint8_t byte_c = A_comp_fp4[(size_t)row * quarter_k + grp];
                uint32_t v0 = byte_c & 0xFu;
                uint32_t v1 = byte_c >> 4;
                out |= v0 << (gi * 16 + i0 * 4);
                out |= v1 << (gi * 16 + i1 * 4);
            }
            return out;
        };
        uint32_t a[4] = {
            unpack_2to4_8(m0 + gid,     k_base + t * 8),
            unpack_2to4_8(m0 + gid + 8, k_base + t * 8),
            unpack_2to4_8(m0 + gid,     k_base + 32 + t * 8),
            unpack_2to4_8(m0 + gid + 8, k_base + 32 + t * 8),
        };
        uint32_t b[2] = {
            nv_load_e2m1x8(B_fp4, n0 + gid, k_base + t * 8,      K),
            nv_load_e2m1x8(B_fp4, n0 + gid, k_base + 32 + t * 8, K),
        };
        uint32_t sa = 0u, sb = 0u;
        if (t == 0) {
            int b0 = k64 * 4;
            sa = (uint32_t)SFA_rm[(m0 + gid)*nb16+b0] | ((uint32_t)SFA_rm[(m0 + gid)*nb16+b0+1]<<8) |
                 ((uint32_t)SFA_rm[(m0 + gid)*nb16+b0+2]<<16) | ((uint32_t)SFA_rm[(m0 + gid)*nb16+b0+3]<<24);
            sb = (uint32_t)SFB_rm[(n0 + gid)*nb16+b0] | ((uint32_t)SFB_rm[(n0 + gid)*nb16+b0+1]<<8) |
                 ((uint32_t)SFB_rm[(n0 + gid)*nb16+b0+2]<<16) | ((uint32_t)SFB_rm[(n0 + gid)*nb16+b0+3]<<24);
        } else if (t == 1) {
            int b0 = k64 * 4;
            sa = (uint32_t)SFA_rm[(m0 + gid + 8)*nb16+b0] | ((uint32_t)SFA_rm[(m0 + gid + 8)*nb16+b0+1]<<8) |
                 ((uint32_t)SFA_rm[(m0 + gid + 8)*nb16+b0+2]<<16) | ((uint32_t)SFA_rm[(m0 + gid + 8)*nb16+b0+3]<<24);
        }
        nv_sm120_mma_m16n8k64_mxf4nvf4_4x(d, a, b, d, sa, 0, 0, sb, 0, 0);
    }
    (void)half_k;
    int r0 = m0 + gid, r1 = r0 + 8, c0 = n0 + t * 2, c1 = c0 + 1;
    if (r0 < M) { if (c0 < N) D_f32[(size_t)r0 * N + c0] = d[0]; if (c1 < N) D_f32[(size_t)r0 * N + c1] = d[1]; }
    if (r1 < M) { if (c0 < N) D_f32[(size_t)r1 * N + c0] = d[2]; if (c1 < N) D_f32[(size_t)r1 * N + c1] = d[3]; }
}

// ---------- 5. TMA 2D cp.async.bulk.tensor + mbarrier Phase Simulator ----------
struct NvMbarrier {
    uint32_t expected;
    uint32_t arrived;
    uint32_t phase;
};

__device__ __forceinline__ void nv_mbarrier_init(NvMbarrier* bar, uint32_t expect_count) {
    bar->expected = expect_count;
    bar->arrived = 0u;
    bar->phase = 0u;
}

__device__ __forceinline__ void nv_mbarrier_arrive_tx(NvMbarrier* bar, uint32_t tx_bytes) {
    __threadfence_block();
    uint32_t prev = atomicAdd(&bar->arrived, tx_bytes);
    if (prev + tx_bytes >= bar->expected) {
        bar->arrived = 0u;
        __threadfence_block();
        atomicXor(&bar->phase, 1u);
    }
}

__device__ __forceinline__ void nv_mbarrier_wait_parity(volatile NvMbarrier* bar, uint32_t wait_phase) {
    while ((bar->phase & 1u) != (wait_phase & 1u)) {
        __nanosleep(16);
    }
    __threadfence_block();
}

// Functional TMA 2D tile copy with hardware OOB zero-fill + mbarrier completion!
extern "C" __global__ __launch_bounds__(256) void nv_tma_2d_load_mbarrier_sim(
    const uint8_t* __restrict__ src, uint8_t* __restrict__ dst,
    int H_rows, int W_bytes, int row0, int col0_b, int tile_h, int tile_w_b
) {
    __shared__ uint8_t sm_tile[128 * 64];
    __shared__ NvMbarrier bar;
    int tid = threadIdx.x;
    if (tid == 0) nv_mbarrier_init(&bar, (uint32_t)(tile_h * tile_w_b));
    __syncthreads();

    uint32_t my_bytes = 0u;
    int total = tile_h * tile_w_b;
    for (int i = tid; i < total; i += blockDim.x) {
        int r = i / tile_w_b, c = i - r * tile_w_b;
        int gr = row0 + r, gc = col0_b + c;
        sm_tile[i] = (gr >= 0 && gr < H_rows && gc >= 0 && gc < W_bytes) ? src[(size_t)gr * W_bytes + gc] : 0u;
        my_bytes += 1u;
    }
    if (my_bytes > 0u) nv_mbarrier_arrive_tx(&bar, my_bytes);
    nv_mbarrier_wait_parity(&bar, 1u);
    for (int i = tid; i < total; i += blockDim.x) dst[i] = sm_tile[i];
}

// ---------- 6. SM100 tcgen05.mma.cta_group::2 (2-SM Cooperative Pair, M=256, N=128, K=64) ----------
// Models 2-SM cluster pair sharing B/SFB across 2 cooperative CTAs (even CTA handles rows 0..127,
// odd CTA handles rows 128..255; both write into unified cluster TMEM logical address space).
extern "C" __global__ __launch_bounds__(256) void nv_sm100_tcgen05_cg2_gemm_m256n128_sim(
    const uint8_t* __restrict__ A_fp4, const uint32_t* __restrict__ SFA_128x4,
    const uint8_t* __restrict__ B_fp4, const uint32_t* __restrict__ SFB_128x4,
    float* __restrict__ D_f32, int M, int N, int K, float alpha
) {
    // Cluster pair index along Y: blockIdx.y = pair_id * 2 + cta_rank (cta_rank in {0,1})
    const int cta_rank = blockIdx.y & 1;
    const int pair_m = blockIdx.y >> 1;
    const int m_tile_128 = pair_m * 2 + cta_rank;
    const int n_tile_64 = blockIdx.x;
    const int m0 = m_tile_128 * 128;
    const int n0 = n_tile_64 * 64;
    if (m0 >= M || n0 >= N) return;

    constexpr int TMEM_COLS = 66;
    constexpr int SFA_COL = 64;
    constexpr int SFB_COL = 65;
    __shared__ uint32_t tmem[128 * TMEM_COLS];
    __shared__ NvMbarrier bar;

    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int n_pairs = K >> 6;
    const int n_mt = n0 >> 7;
    const int n_in_mt = n0 & 127;

    for (int i = tid; i < 128 * 64; i += 256) tmem[(i >> 6) * TMEM_COLS + (i & 63)] = 0u;
    if (tid == 0) nv_mbarrier_init(&bar, 256u);
    __syncthreads();

    uint32_t phase = 1u;
    for (int pair = 0; pair < n_pairs; ++pair) {
        int k0 = pair * 64;
        nv_sm100_tcgen05_cp_sf_128x4(tmem, TMEM_COLS, SFA_COL, SFA_128x4, m_tile_128, pair, n_pairs, tid, 256);
        if (tid < 64) {
            int r_in = n_in_mt + tid;
            int off_u32 = ((r_in & 31) << 2) | (r_in >> 5);
            tmem[tid * TMEM_COLS + SFB_COL] = __ldg(&SFB_128x4[((size_t)n_mt * n_pairs + pair) * 128 + off_u32]);
        }
        nv_mbarrier_arrive_tx(&bar, 1u);
        nv_mbarrier_wait_parity(&bar, phase);
        phase ^= 1u;

        int m_sub = wid;
        int mr = m0 + m_sub * 16;
        uint32_t a[4] = {
            nv_load_e2m1x8(A_fp4, mr + gid,     k0 + t * 8,      K),
            nv_load_e2m1x8(A_fp4, mr + gid + 8, k0 + t * 8,      K),
            nv_load_e2m1x8(A_fp4, mr + gid,     k0 + 32 + t * 8, K),
            nv_load_e2m1x8(A_fp4, mr + gid + 8, k0 + 32 + t * 8, K),
        };
        uint32_t sa = 0u;
        if (t == 0) sa = tmem[(m_sub * 16 + gid)     * TMEM_COLS + SFA_COL];
        if (t == 1) sa = tmem[(m_sub * 16 + gid + 8) * TMEM_COLS + SFA_COL];
        #pragma unroll
        for (int nt = 0; nt < 8; ++nt) {
            int nc = n0 + nt * 8;
            uint32_t b[2] = {
                nv_load_e2m1x8(B_fp4, nc + gid, k0 + t * 8,      K),
                nv_load_e2m1x8(B_fp4, nc + gid, k0 + 32 + t * 8, K),
            };
            uint32_t sb = (t == 0) ? tmem[(nt * 8 + gid) * TMEM_COLS + SFB_COL] : 0u;
            float c[4], d[4];
            nv_sm100_tcgen05_ld_32dp32b_f32(tmem, TMEM_COLS, 0, m_sub, nt, lane, c);
            nv_sm120_mma_m16n8k64_mxf4nvf4_4x(d, a, b, c, sa, 0, 0, sb, 0, 0);
            nv_sm100_tcgen05_st_32dp32b_f32(tmem, TMEM_COLS, 0, wid, lane, m_sub, nt, d);
        }
        __syncthreads();
    }

    int m_sub = wid;
    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) {
        float val[4];
        nv_sm100_tcgen05_ld_32dp32b_f32(tmem, TMEM_COLS, 0, m_sub, nt, lane, val);
        int r0 = m0 + m_sub * 16 + gid, r1 = r0 + 8;
        int c0 = n0 + nt * 8 + t * 2, c1 = c0 + 1;
        if (r0 < M) { if (c0 < N) D_f32[(size_t)r0 * N + c0] = val[0] * alpha; if (c1 < N) D_f32[(size_t)r0 * N + c1] = val[1] * alpha; }
        if (r1 < M) { if (c0 < N) D_f32[(size_t)r1 * N + c0] = val[2] * alpha; if (c1 < N) D_f32[(size_t)r1 * N + c1] = val[3] * alpha; }
    }
}

// ---------- 7. Full cuBLASLt-style Epilogue: D = alpha*(A@B) + beta*C -> FP32 & BF16 ----------
extern "C" __global__ __launch_bounds__(256) void nv_nvfp4_epilogue_alphabeta_bf16(
    const float* __restrict__ AB_f32,
    const float* __restrict__ C_f32,
    const float* __restrict__ bias,
    float* __restrict__ D_f32,
    uint16_t* __restrict__ D_bf16,
    int M, int N, float alpha, float beta, int act_mode // 0=none, 1=relu, 2=silu
) {
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t total = (size_t)M * N;
    if (idx >= total) return;
    int col = (int)(idx % N);
    float v = fmaf(alpha, AB_f32[idx], beta * C_f32[idx]);
    if (bias) v += bias[col];
    if (act_mode == 1)      v = fmaxf(v, 0.0f);
    else if (act_mode == 2) v = v / (1.0f + expf(-v));
    D_f32[idx] = v;
    uint32_t u = __float_as_uint(v);
    D_bf16[idx] = (uint16_t)((u + 0x7FFFu + ((u >> 16) & 1u)) >> 16);
}
