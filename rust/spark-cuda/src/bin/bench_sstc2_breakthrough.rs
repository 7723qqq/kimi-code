use std::ffi::c_void;
use spark_cuda::KERNELS_CU;
use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gpu_lock::GpuLease;

const E2M1_S8_X2: [i8; 16] = [
    0, 1, 2, 3, 4, 6, 8, 12,
    0, -1, -2, -3, -4, -6, -8, -12,
];

const BREAKTHROUGH_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

__device__ __forceinline__ uint32_t sign80_from_nib4(uint32_t nib) {
    uint32_t t0 = ((nib & 0x0088u) * 0x00000110u) & 0x00008080u;
    uint32_t t1 = ((nib & 0x8800u) * 0x00011000u) & 0x80800000u;
    return t0 | t1;
}

// =========================================================================
// KEY IDEA: Pre-scaled E2M1 -> E5M2 decoder!
//   de in [-13, +13] shifts the exponent of every NON-ZERO E2M1 code by 2^de!
//   Byte 0 of lut_lo stays 0x00 (exact zero preserved!).
//   All non-zero codes stay strictly inside normal E5M2 range [2^-14, 49152].
//   Allows 4 x K=32 MXFP4 blocks (BK=128) to chain-accumulate directly in
//   unthrottled QMMA.16832.F16.E5M2.E5M2.F16 (338 TFLOPS) with ZERO I2F/FFMA!
// =========================================================================
__device__ __forceinline__ uint32_t fp4x4_to_e5m2x4_scaled(uint32_t nib, uint32_t lut_lo, uint32_t lut_hi) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(lut_lo, lut_hi, sel);
    return mag ^ sign80_from_nib4(nib);
}

__device__ __forceinline__ void make_e5m2_luts(int de, uint32_t& lut_lo, uint32_t& lut_hi) {
    uint32_t s = (uint32_t)(de << 2);
    lut_lo = 0x3E3C3800u + s * 0x01010100u; // byte 0 stays 0x00!
    lut_hi = 0x46444240u + s * 0x01010101u;
}

__device__ __forceinline__ uint32_t fp4x4_to_e5m2x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3E3C3800u, 0x46444240u, sel);
    return mag ^ sign80_from_nib4(nib);
}

__device__ __forceinline__ uint32_t fp4x4_to_s8x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    uint32_t sm  = (s80 - (s80 >> 7)) | s80;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}

__device__ __forceinline__ uint32_t shl_s8x4_safe(uint32_t v, int sh) {
    uint32_t mask = (sh == 0) ? 0xFFFFFFFFu : ((sh == 1) ? 0xFEFEFEFEu : ((sh == 2) ? 0xFCFCFCFCu : 0xF8F8F8F8u));
    return (v << sh) & mask;
}

__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
}

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}

__device__ __forceinline__ uint32_t make_f16x2_pow2(int e0, int e1) {
    // IEEE fp16 biased exp (+15). Valid for e0,e1 in [-14, +15].
    uint32_t h0 = (uint32_t)(e0 + 15) << 10;
    uint32_t h1 = (uint32_t)(e1 + 15) << 10;
    return h0 | (h1 << 16);
}

__device__ __forceinline__ uint32_t hfma2(uint32_t a, uint32_t b, uint32_t c) {
    uint32_t d;
    asm("fma.rn.f16x2 %0, %1, %2, %3;" : "=r"(d) : "r"(a), "r"(b), "r"(c));
    return d;
}

__device__ __forceinline__ void mma_k32_e5m2_f16_acc(
    uint32_t& d0, uint32_t& d1,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1,
    uint32_t c0, uint32_t c1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f16.e5m2.e5m2.f16 "
        "{%0, %1}, {%2, %3, %4, %5}, {%6, %7}, {%8, %9};\n"
        : "=r"(d0), "=r"(d1)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(c0), "r"(c1)
    );
}

__device__ __forceinline__ void mma_k32_s8_acc(
    int32_t& d0, int32_t& d1, int32_t& d2, int32_t& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1,
    int32_t c0, int32_t c1, int32_t c2, int32_t c3
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(c0), "r"(c1), "r"(c2), "r"(c3)
    );
}

extern "C" __global__ void flush_l2_u4(uint4* __restrict__ buf, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n_u4) buf[i] = make_uint4(i, i ^ 1, i ^ 2, i ^ 3);
}

extern "C" __global__ void test_scaled_e5m2_lut(uint8_t* out_bytes) {
    if (threadIdx.x != 0 || blockIdx.x != 0) return;
    // Test de = -13, -4, 0, +4, +13 across all 16 codes (5 * 16 = 80 bytes)
    int des[5] = { -13, -4, 0, 4, 13 };
    for (int d = 0; d < 5; ++d) {
        uint32_t lo, hi;
        make_e5m2_luts(des[d], lo, hi);
        for (int g = 0; g < 4; ++g) {
            uint32_t nib = (uint32_t)(g*4) | ((uint32_t)(g*4+1)<<4) | ((uint32_t)(g*4+2)<<8) | ((uint32_t)(g*4+3)<<12);
            uint32_t e = fp4x4_to_e5m2x4_scaled(nib, lo, hi);
            for (int b = 0; b < 4; ++b) out_bytes[d * 16 + g * 4 + b] = (uint8_t)((e >> (b*8)) & 0xFFu);
        }
    }
}

// =========================================================================
// [A1] BREAKTHROUGH: Pre-aligned E5M2 QMMA.16832.F16 chain-accumulate!
//      BK=128 (4 x K32 blocks fused into 1 scale per row per stage!)
//      Each row picks emax = max(e[kb=0..3]).
//      If emax - emin <= 13 (covers 8192x dynamic range inside 128 elems!),
//      all 4 blocks are shifted down by (e - emax) in [-13, 0] right inside
//      the PRMT LUT during cooperative decode!
//      Then ALL 4 QMMA.16832.F16 instructions chain directly in FP16 regs
//      with ZERO cvt.f32.f16, ZERO pow2_exp_f32, ZERO FFMA inside the loop!
//      Safe fallback: if any block in a row had emax - e > 13, clamp check
//      sets stage_fast=0 and falls back to exact unscaled per-kb scaling!
// =========================================================================
template<int BM, int BN, int BK_BLKS> // BK_BLKS = 2 (BK=64) or 4 (BK=128)
__device__ __forceinline__ void gemm_e5m2_fused_impl(
    const uint4*   __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4*   __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int N_WARPS_M = 2, N_WARPS_N = 4, THREADS = 256;
    constexpr int WM = (BM / N_WARPS_M) / 16; // 2 (BM=64) or 4 (BM=128)
    constexpr int WN = (BN / N_WARPS_N) / 8;  // 4 (BN=128)
    // BK_BLKS=2 -> 16 u32 -> stride 20 (perfect bank-conflict-free!)
    // BK_BLKS=4 -> 32 u32 -> stride 36 (perfect bank-conflict-free!)
    constexpr int ROW_U32 = BK_BLKS * 8 + 4;
    // Double buffer for BK_BLKS=2 (41 KiB at 128x128); single buffer for BK_BLKS=4 (37 KiB at 128x128 <= 48 KiB!)
    constexpr int NBUF = (BK_BLKS == 4) ? 1 : 2;
    const int k_u4 = K >> 5;
    const int k_stages = k_u4 / BK_BLKS;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid / N_WARPS_N;
    const int wx = wid % N_WARPS_N;
    const int gid = lane >> 2;
    const int t = lane & 3;

    __shared__ __align__(16) uint32_t smA[NBUF][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[NBUF][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smEA[NBUF][BM]; // emax per row for this stage!
    __shared__ __align__(8)  uint8_t  smEB[NBUF][BN];
    __shared__ __align__(8)  uint8_t  smSA_raw[NBUF][BM][BK_BLKS];
    __shared__ __align__(8)  uint8_t  smSB_raw[NBUF][BN][BK_BLKS];
    __shared__ int sm_need_fallback;

    float acc[WM][WN][4];
    #pragma unroll
    for (int i = 0; i < WM; ++i)
        #pragma unroll
        for (int j = 0; j < WN; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r) acc[i][j][r] = 0.0f;

    for (int st = 0; st < k_stages; ++st) {
        int cur = (NBUF == 1) ? 0 : (st & 1);
        int kb0 = st * BK_BLKS;
        // 1) Load stage exponents and compute per-row emax (only BM+BN threads!)
        if (tid == 0) sm_need_fallback = 0;
        if (tid < BM) {
            int emax = 0, emin = 255;
            #pragma unroll
            for (int b = 0; b < BK_BLKS; ++b) {
                int e = (int)__ldg(&A_exp[(size_t)(m0 + tid) * k_u4 + kb0 + b]);
                smSA_raw[cur][tid][b] = (uint8_t)e;
                if (e > emax) emax = e;
                if (e < emin) emin = e;
            }
            smEA[cur][tid] = (uint8_t)emax;
            if (emax - emin > 13) atomicOr(&sm_need_fallback, 1);
        }
        if (tid < BN) {
            int emax = 0, emin = 255;
            #pragma unroll
            for (int b = 0; b < BK_BLKS; ++b) {
                int e = (int)__ldg(&B_exp[(size_t)(n0 + tid) * k_u4 + kb0 + b]);
                smSB_raw[cur][tid][b] = (uint8_t)e;
                if (e > emax) emax = e;
                if (e < emin) emin = e;
            }
            smEB[cur][tid] = (uint8_t)emax;
            if (emax - emin > 13) atomicOr(&sm_need_fallback, 1);
        }
        __syncthreads();
        int fast = (sm_need_fallback == 0);

        // 2) Cooperative decode with per-block pre-aligned E5M2 LUT!
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += THREADS) {
            int r = idx / BK_BLKS;
            int c = idx % BK_BLKS;
            uint4 v = __ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
            uint32_t lo = 0x3E3C3800u, hi = 0x46444240u;
            if (fast) {
                int de = (int)smSA_raw[cur][r][c] - (int)smEA[cur][r]; // in [-13, 0]
                make_e5m2_luts(de, lo, hi);
            }
            uint4* dst = (uint4*)&smA[cur][r][c * 8];
            dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
            dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
        }
        #pragma unroll
        for (int idx = tid; idx < BN * BK_BLKS; idx += THREADS) {
            int r = idx / BK_BLKS;
            int c = idx % BK_BLKS;
            uint4 v = __ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
            uint32_t lo = 0x3E3C3800u, hi = 0x46444240u;
            if (fast) {
                int de = (int)smSB_raw[cur][r][c] - (int)smEB[cur][r];
                make_e5m2_luts(de, lo, hi);
            }
            uint4* dst = (uint4*)&smB[cur][r][c * 8];
            dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
            dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
        }
        __syncthreads();

        if (fast) {
            // CHAIN ALL BK_BLKS QMMA.16832.F16.E5M2 IN FP16 REGISTERS! ZERO SCALING INSIDE!
            uint32_t hacc[WM][WN][2];
            #pragma unroll
            for (int i = 0; i < WM; ++i)
                #pragma unroll
                for (int j = 0; j < WN; ++j) { hacc[i][j][0] = 0u; hacc[i][j][1] = 0u; }

            #pragma unroll
            for (int kb = 0; kb < BK_BLKS; ++kb) {
                uint32_t af[WM][4], bf[WN][2];
                int base = kb * 8 + t;
                #pragma unroll
                for (int i = 0; i < WM; ++i) {
                    int ar0 = wy * (WM * 16) + i * 16 + gid;
                    af[i][0] = smA[cur][ar0][base];     af[i][1] = smA[cur][ar0 + 8][base];
                    af[i][2] = smA[cur][ar0][base + 4]; af[i][3] = smA[cur][ar0 + 8][base + 4];
                }
                #pragma unroll
                for (int j = 0; j < WN; ++j) {
                    int br = wx * (WN * 8) + j * 8 + gid;
                    bf[j][0] = smB[cur][br][base]; bf[j][1] = smB[cur][br][base + 4];
                }
                #pragma unroll
                for (int i = 0; i < WM; ++i)
                    #pragma unroll
                    for (int j = 0; j < WN; ++j)
                        mma_k32_e5m2_f16_acc(hacc[i][j][0], hacc[i][j][1],
                                             af[i][0], af[i][1], af[i][2], af[i][3],
                                             bf[j][0], bf[j][1],
                                             hacc[i][j][0], hacc[i][j][1]);
            }
            // ONE scale-and-accumulate per BK_BLKS * 32 elements!
            int ea[WM][2], eb_bc[WN][2];
            #pragma unroll
            for (int i = 0; i < WM; ++i) {
                int ar0 = wy * (WM * 16) + i * 16 + gid;
                ea[i][0] = (int)smEA[cur][ar0] - 127;
                ea[i][1] = (int)smEA[cur][ar0 + 8] - 127;
            }
            #pragma unroll
            for (int j = 0; j < WN; ++j) {
                int br = wx * (WN * 8) + j * 8 + gid;
                int eb = (int)smEB[cur][br];
                eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
            }
            #pragma unroll
            for (int i = 0; i < WM; ++i)
                #pragma unroll
                for (int j = 0; j < WN; ++j) {
                    acc[i][j][0] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][0] & 0xFFFFu)), pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                    acc[i][j][1] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][0] >> 16)),      pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                    acc[i][j][2] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][1] & 0xFFFFu)), pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                    acc[i][j][3] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][1] >> 16)),      pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                }
        } else {
            // Safe exact fallback when a row has exponent span > 13
            #pragma unroll
            for (int kb = 0; kb < BK_BLKS; ++kb) {
                uint32_t af[WM][4], bf[WN][2];
                int ea[WM][2], eb_bc[WN][2];
                int base = kb * 8 + t;
                #pragma unroll
                for (int i = 0; i < WM; ++i) {
                    int ar0 = wy * (WM * 16) + i * 16 + gid;
                    af[i][0] = smA[cur][ar0][base];     af[i][1] = smA[cur][ar0 + 8][base];
                    af[i][2] = smA[cur][ar0][base + 4]; af[i][3] = smA[cur][ar0 + 8][base + 4];
                    ea[i][0] = (int)smSA_raw[cur][ar0][kb] - 127;
                    ea[i][1] = (int)smSA_raw[cur][ar0 + 8][kb] - 127;
                }
                #pragma unroll
                for (int j = 0; j < WN; ++j) {
                    int br = wx * (WN * 8) + j * 8 + gid;
                    bf[j][0] = smB[cur][br][base]; bf[j][1] = smB[cur][br][base + 4];
                    int eb = (int)smSB_raw[cur][br][kb];
                    eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                    eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
                }
                #pragma unroll
                for (int i = 0; i < WM; ++i)
                    #pragma unroll
                    for (int j = 0; j < WN; ++j) {
                        uint32_t d0, d1;
                        mma_k32_e5m2_f16_acc(d0, d1, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1], 0u, 0u);
                        acc[i][j][0] = fmaf(fp16_to_f32((uint16_t)(d0 & 0xFFFFu)), pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                        acc[i][j][1] = fmaf(fp16_to_f32((uint16_t)(d0 >> 16)),      pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                        acc[i][j][2] = fmaf(fp16_to_f32((uint16_t)(d1 & 0xFFFFu)), pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                        acc[i][j][3] = fmaf(fp16_to_f32((uint16_t)(d1 >> 16)),      pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                    }
            }
        }
        if (st + 1 < k_stages && NBUF == 1) __syncthreads();
    }

    #pragma unroll
    for (int i = 0; i < WM; ++i) {
        int r0 = m0 + wy * (WM * 16) + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < WN; ++j) {
            int c0 = n0 + wx * (WN * 8) + j * 8 + 2 * t;
            C[(size_t)r0 * N + c0]     = acc[i][j][0];
            C[(size_t)r0 * N + c0 + 1] = acc[i][j][1];
            C[(size_t)r1 * N + c0]     = acc[i][j][2];
            C[(size_t)r1 * N + c0 + 1] = acc[i][j][3];
        }
    }
}

// Fast-path variant assuming emax-emin<=13 across stage, WITHOUT atomicOr/extra sync!
// Wait: measure WITH safety check AND fast single-pass (no sync between exp load & decode)
// by precomputing emax/emin per stage in a 1-time tiny pass? Even better:
// compute emax in register during load_decode_stage! Since each row of BK=64/128 is handled
// by 1-4 threads, wait: with BK=128 (4 blocks), if we let 1 thread decode ALL 4 blocks of a row
// (128 threads for B, 64/128 threads for A — NO sync needed between exp load and LUT decode!!),
// we eliminate BOTH the extra __syncthreads() AND the atomicOr!!
template<int BM, int BN, int BK_BLKS>
__device__ __forceinline__ void gemm_e5m2_fused_nosync_impl(
    const uint4*   __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4*   __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int N_WARPS_M = 2, N_WARPS_N = 4, THREADS = 256;
    constexpr int WM = (BM / N_WARPS_M) / 16;
    constexpr int WN = (BN / N_WARPS_N) / 8;
    constexpr int ROW_U32 = BK_BLKS * 8 + 4;
    // Double buffer for BK_BLKS=2 (41 KiB at 128x128); single buffer for BK_BLKS=4 (37 KiB)
    constexpr int NBUF = (BK_BLKS == 4) ? 1 : 2;
    const int k_u4 = K >> 5;
    const int k_stages = k_u4 / BK_BLKS;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid / N_WARPS_N;
    const int wx = wid % N_WARPS_N;
    const int gid = lane >> 2;
    const int t = lane & 3;

    __shared__ __align__(16) uint32_t smA[NBUF][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[NBUF][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smEA[NBUF][BM];
    __shared__ __align__(8)  uint8_t  smEB[NBUF][BN];

    float acc[WM][WN][4];
    #pragma unroll
    for (int i = 0; i < WM; ++i)
        #pragma unroll
        for (int j = 0; j < WN; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r) acc[i][j][r] = 0.0f;

    // 1 thread owns 1 full row (loads exponents + computes emax + decodes all BK_BLKS u4s)!
    // Zero extra barrier! Zero atomic! Zero sm_need_fallback check!
    // (For BM=128, BN=128 -> threads 0..127 do A rows 0..127, threads 128..255 do B rows 0..127!)
    for (int st = 0; st < k_stages; ++st) {
        int cur = (NBUF == 1) ? 0 : (st & 1);
        int kb0 = st * BK_BLKS;
        if (tid < BM) {
            int r = tid;
            int e[BK_BLKS];
            int emax = 0;
            #pragma unroll
            for (int c = 0; c < BK_BLKS; ++c) {
                e[c] = (int)__ldg(&A_exp[(size_t)(m0 + r) * k_u4 + kb0 + c]);
                if (e[c] > emax) emax = e[c];
            }
            smEA[cur][r] = (uint8_t)emax;
            #pragma unroll
            for (int c = 0; c < BK_BLKS; ++c) {
                int de = e[c] - emax;
                if (de < -13) de = -13; // clamp only on extreme >8192x intra-128 outliers
                uint32_t lo, hi; make_e5m2_luts(de, lo, hi);
                uint4 v = __ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
                uint4* dst = (uint4*)&smA[cur][r][c * 8];
                dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                    fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
                dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                    fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
            }
        } else if (tid < BM + BN) {
            int r = tid - BM;
            int e[BK_BLKS];
            int emax = 0;
            #pragma unroll
            for (int c = 0; c < BK_BLKS; ++c) {
                e[c] = (int)__ldg(&B_exp[(size_t)(n0 + r) * k_u4 + kb0 + c]);
                if (e[c] > emax) emax = e[c];
            }
            smEB[cur][r] = (uint8_t)emax;
            #pragma unroll
            for (int c = 0; c < BK_BLKS; ++c) {
                int de = e[c] - emax;
                if (de < -13) de = -13;
                uint32_t lo, hi; make_e5m2_luts(de, lo, hi);
                uint4 v = __ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
                uint4* dst = (uint4*)&smB[cur][r][c * 8];
                dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                    fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
                dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                    fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
            }
        }
        __syncthreads();

        uint32_t hacc[WM][WN][2];
        #pragma unroll
        for (int i = 0; i < WM; ++i)
            #pragma unroll
            for (int j = 0; j < WN; ++j) { hacc[i][j][0] = 0u; hacc[i][j][1] = 0u; }

        #pragma unroll
        for (int kb = 0; kb < BK_BLKS; ++kb) {
            uint32_t af[WM][4], bf[WN][2];
            int base = kb * 8 + t;
            #pragma unroll
            for (int i = 0; i < WM; ++i) {
                int ar0 = wy * (WM * 16) + i * 16 + gid;
                af[i][0] = smA[cur][ar0][base];     af[i][1] = smA[cur][ar0 + 8][base];
                af[i][2] = smA[cur][ar0][base + 4]; af[i][3] = smA[cur][ar0 + 8][base + 4];
            }
            #pragma unroll
            for (int j = 0; j < WN; ++j) {
                int br = wx * (WN * 8) + j * 8 + gid;
                bf[j][0] = smB[cur][br][base]; bf[j][1] = smB[cur][br][base + 4];
            }
            #pragma unroll
            for (int i = 0; i < WM; ++i)
                #pragma unroll
                for (int j = 0; j < WN; ++j)
                    mma_k32_e5m2_f16_acc(hacc[i][j][0], hacc[i][j][1],
                                         af[i][0], af[i][1], af[i][2], af[i][3],
                                         bf[j][0], bf[j][1],
                                         hacc[i][j][0], hacc[i][j][1]);
        }
        int ea[WM][2], eb_bc[WN][2];
        #pragma unroll
        for (int i = 0; i < WM; ++i) {
            int ar0 = wy * (WM * 16) + i * 16 + gid;
            ea[i][0] = (int)smEA[cur][ar0] - 127;
            ea[i][1] = (int)smEA[cur][ar0 + 8] - 127;
        }
        #pragma unroll
        for (int j = 0; j < WN; ++j) {
            int br = wx * (WN * 8) + j * 8 + gid;
            int eb = (int)smEB[cur][br];
            eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
            eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
        }
        #pragma unroll
        for (int i = 0; i < WM; ++i)
            #pragma unroll
            for (int j = 0; j < WN; ++j) {
                acc[i][j][0] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][0] & 0xFFFFu)), pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                acc[i][j][1] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][0] >> 16)),      pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                acc[i][j][2] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][1] & 0xFFFFu)), pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                acc[i][j][3] = fmaf(fp16_to_f32((uint16_t)(hacc[i][j][1] >> 16)),      pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
            }
        if (st + 1 < k_stages && (NBUF == 1 || (st & 1) == 1)) __syncthreads();
    }
    #pragma unroll
    for (int i = 0; i < WM; ++i) {
        int r0 = m0 + wy * (WM * 16) + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < WN; ++j) {
            int c0 = n0 + wx * (WN * 8) + j * 8 + 2 * t;
            C[(size_t)r0 * N + c0]     = acc[i][j][0];
            C[(size_t)r0 * N + c0 + 1] = acc[i][j][1];
            C[(size_t)r1 * N + c0]     = acc[i][j][2];
            C[(size_t)r1 * N + c0 + 1] = acc[i][j][3];
        }
    }
}

// Also test [A2] Pure-FP16-FMA2 accumulator inside BK=64 (NO pre-alignment, exact per-block scale!)
extern "C" __global__ __launch_bounds__(256) void gemm_e5m2_hf16x2_128x128(
    const uint4* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int BM = 128, BN = 128, ROW_U32 = 20;
    const int k_u4 = K >> 5, k_stages = K >> 6;
    const int m0 = blockIdx.y * BM, n0 = blockIdx.x * BN;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid >> 2, wx = wid & 3, gid = lane >> 2, t = lane & 3;
    __shared__ __align__(16) uint32_t smA[2][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[2][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smSA[2][BM][2];
    __shared__ __align__(8)  uint8_t  smSB[2][BN][2];
    uint32_t hacc[4][4][2] = {};
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, kb0 = st * 2;
        #pragma unroll
        for (int idx = tid; idx < BM * 2; idx += 256) {
            int r = idx >> 1, c = idx & 1;
            uint4 v = __ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
            uint4* dst = (uint4*)&smA[cur][r][c * 8];
            dst[0] = make_uint4(fp4x4_to_e5m2x4(v.x&0xFFFFu), fp4x4_to_e5m2x4(v.x>>16), fp4x4_to_e5m2x4(v.y&0xFFFFu), fp4x4_to_e5m2x4(v.y>>16));
            dst[1] = make_uint4(fp4x4_to_e5m2x4(v.z&0xFFFFu), fp4x4_to_e5m2x4(v.z>>16), fp4x4_to_e5m2x4(v.w&0xFFFFu), fp4x4_to_e5m2x4(v.w>>16));
        }
        #pragma unroll
        for (int idx = tid; idx < BN * 2; idx += 256) {
            int r = idx >> 1, c = idx & 1;
            uint4 v = __ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
            uint4* dst = (uint4*)&smB[cur][r][c * 8];
            dst[0] = make_uint4(fp4x4_to_e5m2x4(v.x&0xFFFFu), fp4x4_to_e5m2x4(v.x>>16), fp4x4_to_e5m2x4(v.y&0xFFFFu), fp4x4_to_e5m2x4(v.y>>16));
            dst[1] = make_uint4(fp4x4_to_e5m2x4(v.z&0xFFFFu), fp4x4_to_e5m2x4(v.z>>16), fp4x4_to_e5m2x4(v.w&0xFFFFu), fp4x4_to_e5m2x4(v.w>>16));
        }
        if (tid < BM) *(uint16_t*)&smSA[cur][tid][0] = *(const uint16_t*)&A_exp[(size_t)(m0 + tid) * k_u4 + kb0];
        if (tid < BN) *(uint16_t*)&smSB[cur][tid][0] = *(const uint16_t*)&B_exp[(size_t)(n0 + tid) * k_u4 + kb0];
        __syncthreads();
        #pragma unroll
        for (int kb = 0; kb < 2; ++kb) {
            uint32_t af[4][4], bf[4][2];
            int ea[4][2], eb_bc[4][2];
            int base = kb * 8 + t;
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                int ar0 = wy * 64 + i * 16 + gid;
                af[i][0] = smA[cur][ar0][base]; af[i][1] = smA[cur][ar0+8][base];
                af[i][2] = smA[cur][ar0][base+4]; af[i][3] = smA[cur][ar0+8][base+4];
                ea[i][0] = (int)smSA[cur][ar0][kb] - 127;
                ea[i][1] = (int)smSA[cur][ar0+8][kb] - 127;
            }
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                int br = wx * 32 + j * 8 + gid;
                bf[j][0] = smB[cur][br][base]; bf[j][1] = smB[cur][br][base+4];
                int eb = (int)smSB[cur][br][kb] - 127;
                eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
            }
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                uint32_t d0[4], d1[4];
                #pragma unroll
                for (int j = 0; j < 4; ++j)
                    mma_k32_e5m2_f16_acc(d0[j], d1[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1], 0u, 0u);
                #pragma unroll
                for (int j = 0; j < 4; ++j) {
                    hacc[i][j][0] = hfma2(d0[j], make_f16x2_pow2(ea[i][0]+eb_bc[j][0], ea[i][0]+eb_bc[j][1]), hacc[i][j][0]);
                    hacc[i][j][1] = hfma2(d1[j], make_f16x2_pow2(ea[i][1]+eb_bc[j][0], ea[i][1]+eb_bc[j][1]), hacc[i][j][1]);
                }
            }
        }
        if (st + 1 < k_stages && (st & 1) == 1) __syncthreads();
    }
    #pragma unroll
    for (int i = 0; i < 4; ++i) {
        int r0 = m0 + wy * 64 + i * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int c0 = n0 + wx * 32 + j * 8 + 2 * t;
            C[(size_t)r0*N+c0]   = fp16_to_f32((uint16_t)(hacc[i][j][0]&0xFFFFu));
            C[(size_t)r0*N+c0+1] = fp16_to_f32((uint16_t)(hacc[i][j][0]>>16));
            C[(size_t)r1*N+c0]   = fp16_to_f32((uint16_t)(hacc[i][j][1]&0xFFFFu));
            C[(size_t)r1*N+c0+1] = fp16_to_f32((uint16_t)(hacc[i][j][1]>>16));
        }
    }
}

// Instantiate pre-aligned E5M2 kernels
extern "C" __global__ __launch_bounds__(256) void e5_fused_safe_128x128_bk128(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5m2_fused_impl<128, 128, 4>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256) void e5_fused_nosync_128x128_bk128(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5m2_fused_nosync_impl<128, 128, 4>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256) void e5_fused_nosync_128x128_bk64(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5m2_fused_nosync_impl<128, 128, 2>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256) void e5_fused_nosync_64x128_bk128(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5m2_fused_nosync_impl<64, 128, 4>(A, Ae, B, Be, C, M, N, K); }



// =========================================================================
// [B] M=8 Aligned Sign-Separated 5.0 bpw (zero cross-word shift!)
//     B_mag: [N, K/32] uint4 (32 x 4-bit mags 0..7, bit 3 always 0!)
//     B_sgn: [N, K/32] uint32_t (32 sign bits packed -> 4B per block)
//     Total = 20B/32 (+exp 1B = 21B vs Q4_K 18B, tests pure decode ceiling!)
// =========================================================================
__device__ __forceinline__ uint32_t sign_mask_from_bit4(uint32_t b4) {
    return ((b4 & 1u) | ((b4 & 2u) << 7) | ((b4 & 4u) << 14) | ((b4 & 8u) << 21)) * 0xFFu;
}
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_signsep(uint32_t sel, uint32_t sm) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}

extern "C" __global__ void predecode_fp4_to_s8(const uint4* __restrict__ in_fp4, uint4* __restrict__ out_s8, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n_u4) return;
    uint4 v = in_fp4[i];
    out_s8[i*2+0] = make_uint4(fp4x4_to_s8x4(v.x&0xFFFFu), fp4x4_to_s8x4(v.x>>16), fp4x4_to_s8x4(v.y&0xFFFFu), fp4x4_to_s8x4(v.y>>16));
    out_s8[i*2+1] = make_uint4(fp4x4_to_s8x4(v.z&0xFFFFu), fp4x4_to_s8x4(v.z>>16), fp4x4_to_s8x4(v.w&0xFFFFu), fp4x4_to_s8x4(v.w>>16));
}

template<int N_WARPS_K>
__device__ __forceinline__ void m8_aligned_signsep_impl(
    const uint4* __restrict__ A_s8, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_mag, const uint32_t* __restrict__ B_sgn, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    const int k_blks = K >> 5;
    const int wid = (N_WARPS_K == 1) ? ((blockIdx.x * blockDim.x + threadIdx.x) >> 5) : blockIdx.x;
    if (wid >= N) return;
    const int w_local = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int start = (N_WARPS_K == 1) ? lane : (w_local * 32 + lane);
    const int step = N_WARPS_K * 32;
    float acc[8] = {};
    const uint4* bm = B_mag + (size_t)wid * k_blks;
    const uint32_t* bs = B_sgn + (size_t)wid * k_blks;
    const uint8_t* be = B_exp + (size_t)wid * k_blks;
    for (int kb = start; kb < k_blks; kb += step) {
        uint4 mv = __ldg(bm + kb);
        uint32_t sgn = __ldg(bs + kb);
        int eb = (int)__ldg(be + kb) - 129;
        uint32_t ws[8] = {
            fp4x4_to_s8x4_signsep(mv.x & 0xFFFFu, sign_mask_from_bit4(sgn & 0xFu)),
            fp4x4_to_s8x4_signsep(mv.x >> 16,     sign_mask_from_bit4((sgn >> 4) & 0xFu)),
            fp4x4_to_s8x4_signsep(mv.y & 0xFFFFu, sign_mask_from_bit4((sgn >> 8) & 0xFu)),
            fp4x4_to_s8x4_signsep(mv.y >> 16,     sign_mask_from_bit4((sgn >> 12) & 0xFu)),
            fp4x4_to_s8x4_signsep(mv.z & 0xFFFFu, sign_mask_from_bit4((sgn >> 16) & 0xFu)),
            fp4x4_to_s8x4_signsep(mv.z >> 16,     sign_mask_from_bit4((sgn >> 20) & 0xFu)),
            fp4x4_to_s8x4_signsep(mv.w & 0xFFFFu, sign_mask_from_bit4((sgn >> 24) & 0xFu)),
            fp4x4_to_s8x4_signsep(mv.w >> 16,     sign_mask_from_bit4((sgn >> 28) & 0xFu)),
        };
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 x0 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 0);
            uint4 x1 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 1);
            int ea = (int)__ldg(A_exp + (size_t)m * k_blks + kb);
            int32_t s = 0;
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[0]), "r"(x0.x), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[1]), "r"(x0.y), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[2]), "r"(x0.z), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[3]), "r"(x0.w), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[4]), "r"(x1.x), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[5]), "r"(x1.y), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[6]), "r"(x1.z), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[7]), "r"(x1.w), "r"(s));
            acc[m] = fmaf((float)s, pow2_exp_f32(ea + eb), acc[m]);
        }
    }
    if constexpr (N_WARPS_K == 1) {
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            float v = acc[m];
            for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
            if (lane == 0) C[(size_t)m * N + wid] = v;
        }
    } else {
        __shared__ float s_red[N_WARPS_K][8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            float v = acc[m];
            for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
            if (lane == 0) s_red[w_local][m] = v;
        }
        __syncthreads();
        if (w_local == 0 && lane < M) {
            float sum = 0.0f;
            #pragma unroll
            for (int w = 0; w < N_WARPS_K; ++w) sum += s_red[w][lane];
            C[(size_t)lane * N + wid] = sum;
        }
    }
}

extern "C" __global__ __launch_bounds__(128) void m8_sep5b_1w(
    const uint4* A_s8, const uint8_t* Ae, const uint4* Bm, const uint32_t* Bs, const uint8_t* Be, float* C, int M, int N, int K
) { m8_aligned_signsep_impl<1>(A_s8, Ae, Bm, Bs, Be, C, M, N, K); }
extern "C" __global__ __launch_bounds__(128) void m8_sep5b_sk4(
    const uint4* A_s8, const uint8_t* Ae, const uint4* Bm, const uint32_t* Bs, const uint8_t* Be, float* C, int M, int N, int K
) { m8_aligned_signsep_impl<4>(A_s8, Ae, Bm, Bs, Be, C, M, N, K); }

// True 4.5 bpw competitor using byte-aligned mag(16B) + interleaved signs in Q4_K-style superblock?
// Here also benchmark pure packed 4.0bpw M=8 with 2x prefetch unroll for exact apples-to-apples!
extern "C" __global__ __launch_bounds__(128) void m8_packed_4b_u2(
    const uint4* __restrict__ A_s8, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    const int k_blks = K >> 5;
    const int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5;
    const int lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc[8] = {};
    const uint4* b_row = B_fp4 + (size_t)wid * k_blks;
    const uint8_t* b_erow = B_exp + (size_t)wid * k_blks;
    int kb = lane;
    if (kb < k_blks) {
        uint4 wv_cur = __ldg(b_row + kb);
        int eb_cur = (int)__ldg(b_erow + kb) - 129;
        while (kb < k_blks) {
            uint4 wv_nxt; int eb_nxt = 0;
            bool has_nxt = (kb + 32 < k_blks);
            if (has_nxt) { wv_nxt = __ldg(b_row + kb + 32); eb_nxt = (int)__ldg(b_erow + kb + 32) - 129; }
            uint32_t ws[8] = {
                fp4x4_to_s8x4(wv_cur.x&0xFFFFu), fp4x4_to_s8x4(wv_cur.x>>16),
                fp4x4_to_s8x4(wv_cur.y&0xFFFFu), fp4x4_to_s8x4(wv_cur.y>>16),
                fp4x4_to_s8x4(wv_cur.z&0xFFFFu), fp4x4_to_s8x4(wv_cur.z>>16),
                fp4x4_to_s8x4(wv_cur.w&0xFFFFu), fp4x4_to_s8x4(wv_cur.w>>16),
            };
            #pragma unroll
            for (int m = 0; m < 8; ++m) {
                if (m >= M) break;
                uint4 x0 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 0);
                uint4 x1 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 1);
                int ea = (int)__ldg(A_exp + (size_t)m * k_blks + kb);
                int32_t s = 0;
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[0]), "r"(x0.x), "r"(s));
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[1]), "r"(x0.y), "r"(s));
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[2]), "r"(x0.z), "r"(s));
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[3]), "r"(x0.w), "r"(s));
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[4]), "r"(x1.x), "r"(s));
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[5]), "r"(x1.y), "r"(s));
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[6]), "r"(x1.z), "r"(s));
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[7]), "r"(x1.w), "r"(s));
                acc[m] = fmaf((float)s, pow2_exp_f32(ea + eb_cur), acc[m]);
            }
            wv_cur = wv_nxt; eb_cur = eb_nxt; kb += 32;
        }
    }
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = acc[m];
        for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
        if (lane == 0) C[(size_t)m * N + wid] = v;
    }
}

// =========================================================================
// [C] Compare: Dynamic shift-merge INT8 (K=64 -> 1 I2F+FFMA if |de|<=3!)
// =========================================================================
extern "C" __global__ __launch_bounds__(256) void gemm_s8_k64_fused_128x128(
    const uint4* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int BM = 128, BN = 128, ROW_U32 = 20;
    const int k_u4 = K >> 5, k_stages = K >> 6;
    const int m0 = blockIdx.y * BM, n0 = blockIdx.x * BN;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid >> 2, wx = wid & 3, gid = lane >> 2, t = lane & 3;
    __shared__ __align__(16) uint32_t smA[2][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[2][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smEA[2][BM];
    __shared__ __align__(8)  uint8_t  smEB[2][BN];
    float acc[4][4][4] = {};
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1, kb0 = st * 2;
        if (tid < BM) {
            int e0 = (int)__ldg(&A_exp[(size_t)(m0+tid)*k_u4+kb0]), e1 = (int)__ldg(&A_exp[(size_t)(m0+tid)*k_u4+kb0+1]);
            int eb = e0 < e1 ? e0 : e1; // NOTE: valid for |e0 - e1| <= 3
            int s0 = e0 - eb; if (s0 > 3) s0 = 3;
            int s1 = e1 - eb; if (s1 > 3) s1 = 3;
            smEA[cur][tid] = (uint8_t)eb;
            uint4 v0 = __ldg(&A_fp4[(size_t)(m0+tid)*k_u4+kb0]);
            uint4 v1 = __ldg(&A_fp4[(size_t)(m0+tid)*k_u4+kb0+1]);
            uint4* d0 = (uint4*)&smA[cur][tid][0];
            uint4* d1 = (uint4*)&smA[cur][tid][8];
            d0[0] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v0.x&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.x>>16),s0),
                               shl_s8x4_safe(fp4x4_to_s8x4(v0.y&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.y>>16),s0));
            d0[1] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v0.z&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.z>>16),s0),
                               shl_s8x4_safe(fp4x4_to_s8x4(v0.w&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.w>>16),s0));
            d1[0] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v1.x&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.x>>16),s1),
                               shl_s8x4_safe(fp4x4_to_s8x4(v1.y&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.y>>16),s1));
            d1[1] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v1.z&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.z>>16),s1),
                               shl_s8x4_safe(fp4x4_to_s8x4(v1.w&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.w>>16),s1));
        } else {
            int r = tid - BM;
            int e0 = (int)__ldg(&B_exp[(size_t)(n0+r)*k_u4+kb0]), e1 = (int)__ldg(&B_exp[(size_t)(n0+r)*k_u4+kb0+1]);
            int eb = e0 < e1 ? e0 : e1;
            int s0 = e0 - eb; if (s0 > 3) s0 = 3;
            int s1 = e1 - eb; if (s1 > 3) s1 = 3;
            smEB[cur][r] = (uint8_t)eb;
            uint4 v0 = __ldg(&B_fp4[(size_t)(n0+r)*k_u4+kb0]);
            uint4 v1 = __ldg(&B_fp4[(size_t)(n0+r)*k_u4+kb0+1]);
            uint4* d0 = (uint4*)&smB[cur][r][0];
            uint4* d1 = (uint4*)&smB[cur][r][8];
            d0[0] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v0.x&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.x>>16),s0),
                               shl_s8x4_safe(fp4x4_to_s8x4(v0.y&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.y>>16),s0));
            d0[1] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v0.z&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.z>>16),s0),
                               shl_s8x4_safe(fp4x4_to_s8x4(v0.w&0xFFFFu),s0), shl_s8x4_safe(fp4x4_to_s8x4(v0.w>>16),s0));
            d1[0] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v1.x&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.x>>16),s1),
                               shl_s8x4_safe(fp4x4_to_s8x4(v1.y&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.y>>16),s1));
            d1[1] = make_uint4(shl_s8x4_safe(fp4x4_to_s8x4(v1.z&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.z>>16),s1),
                               shl_s8x4_safe(fp4x4_to_s8x4(v1.w&0xFFFFu),s1), shl_s8x4_safe(fp4x4_to_s8x4(v1.w>>16),s1));
        }
        __syncthreads();
        int32_t iacc[4][4][4] = {};
        #pragma unroll
        for (int kb = 0; kb < 2; ++kb) {
            uint32_t af[4][4], bf[4][2];
            int base = kb * 8 + t;
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                int ar0 = wy * 64 + i * 16 + gid;
                af[i][0] = smA[cur][ar0][base]; af[i][1] = smA[cur][ar0+8][base];
                af[i][2] = smA[cur][ar0][base+4]; af[i][3] = smA[cur][ar0+8][base+4];
            }
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                int br = wx * 32 + j * 8 + gid;
                bf[j][0] = smB[cur][br][base]; bf[j][1] = smB[cur][br][base+4];
            }
            #pragma unroll
            for (int i = 0; i < 4; ++i)
                #pragma unroll
                for (int j = 0; j < 4; ++j)
                    mma_k32_s8_acc(iacc[i][j][0], iacc[i][j][1], iacc[i][j][2], iacc[i][j][3],
                                   af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1],
                                   iacc[i][j][0], iacc[i][j][1], iacc[i][j][2], iacc[i][j][3]);
        }
        int ea[4][2], eb_bc[4][2];
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            int ar0 = wy * 64 + i * 16 + gid;
            ea[i][0] = (int)smEA[cur][ar0] - 129;
            ea[i][1] = (int)smEA[cur][ar0 + 8] - 129;
        }
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int br = wx * 32 + j * 8 + gid;
            int eb = (int)smEB[cur][br];
            eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
            eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
        }
        #pragma unroll
        for (int i = 0; i < 4; ++i)
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                acc[i][j][0] = fmaf((float)iacc[i][j][0], pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                acc[i][j][1] = fmaf((float)iacc[i][j][1], pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                acc[i][j][2] = fmaf((float)iacc[i][j][2], pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                acc[i][j][3] = fmaf((float)iacc[i][j][3], pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
            }
        if (st + 1 < k_stages && (st & 1) == 1) __syncthreads();
    }
    #pragma unroll
    for (int i = 0; i < 4; ++i) {
        int r0 = m0 + wy * 64 + i * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int c0 = n0 + wx * 32 + j * 8 + 2 * t;
            C[(size_t)r0*N+c0] = acc[i][j][0]; C[(size_t)r0*N+c0+1] = acc[i][j][1];
            C[(size_t)r1*N+c0] = acc[i][j][2]; C[(size_t)r1*N+c0+1] = acc[i][j][3];
        }
    }
}
"#;

fn e5m2_to_f64(b: u8) -> f64 {
    let s = if (b & 0x80) != 0 { -1.0 } else { 1.0 };
    let e = ((b >> 2) & 0x1F) as i32;
    let m = (b & 0x3) as f64;
    if e == 31 { if m == 0.0 { s * f64::INFINITY } else { f64::NAN } }
    else if e == 0 { s * (m / 4.0) * 2.0f64.powi(-14) }
    else { s * (1.0 + m / 4.0) * 2.0f64.powi(e - 15) }
}

const E2M1_TABLE: [f64; 16] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0,
    -0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -6.0,
];

fn gen_data(rows: usize, cols: usize, seed_init: u64, exp_span: u64) -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut seed = seed_init;
    let mut next = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); seed };
    let n_blks = rows * (cols / 32);
    let mut fp4 = vec![0u8; rows * (cols / 2)];
    let mut mag = vec![0u8; rows * (cols / 2)];
    let mut sgn = vec![0u8; n_blks * 4];
    let mut exp = vec![0u8; n_blks];
    for r in 0..rows {
        for blk in 0..(cols / 32) {
            let mut sb = 0u32;
            for i in 0..32 {
                let nib = (next() & 0xF) as u8;
                let byte_i = r * (cols / 2) + blk * 16 + i / 2;
                if i % 2 == 0 { fp4[byte_i] = nib; mag[byte_i] = nib & 7; }
                else { fp4[byte_i] |= nib << 4; mag[byte_i] |= (nib & 7) << 4; }
                sb |= (((nib >> 3) & 1) as u32) << i;
            }
            let bi = r * (cols / 32) + blk;
            sgn[bi * 4..bi * 4 + 4].copy_from_slice(&sb.to_le_bytes());
            exp[bi] = 127u8.wrapping_sub((exp_span / 2) as u8) + (next() % exp_span) as u8;
        }
    }
    (fp4, mag, sgn, exp)
}

fn gen_q4k_raw(n: usize, k: usize, seed_init: u64) -> Vec<u8> {
    let mut seed = seed_init;
    let mut next = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); seed };
    let nsb = k / 256;
    let mut out = vec![0u8; n * nsb * 144];
    for i in 0..(n * nsb) {
        let p = &mut out[i * 144..(i + 1) * 144];
        p[0] = 0x00; p[1] = 0x28; p[2] = 0x00; p[3] = 0x24;
        for j in 4..144 { p[j] = (next() >> 32) as u8; }
    }
    out
}

fn cpu_ref(a: &[u8], ae: &[u8], b: &[u8], be: &[u8], m: usize, n: usize, k: usize) -> Vec<f64> {
    let nb = k / 32;
    let mut out = vec![0f64; m * n];
    for r in 0..m {
        for c in 0..n {
            let mut acc = 0.0f64;
            for blk in 0..nb {
                let sa = 2.0f64.powi(ae[r * nb + blk] as i32 - 127);
                let sb = 2.0f64.powi(be[c * nb + blk] as i32 - 127);
                let mut dot = 0i32;
                for i in 0..32 {
                    let ki = blk * 32 + i;
                    let ab = a[r * (k / 2) + ki / 2]; let bb = b[c * (k / 2) + ki / 2];
                    let an = if ki % 2 == 0 { ab & 0xF } else { ab >> 4 } as usize;
                    let bn = if ki % 2 == 0 { bb & 0xF } else { bb >> 4 } as usize;
                    dot += (E2M1_S8_X2[an] as i32) * (E2M1_S8_X2[bn] as i32);
                }
                acc += (dot as f64) * 0.25 * sa * sb;
            }
            out[r * n + c] = acc;
        }
    }
    out
}

fn err_stats(got: &[u8], cref: &[f64]) -> (f64, f64, f64) {
    let (mut ma, mut mr, mut sq, mut ref_sq) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (i, &rv) in cref.iter().enumerate() {
        let g = f32::from_le_bytes(got[i*4..i*4+4].try_into().unwrap()) as f64;
        let ae = (g - rv).abs();
        let re = ae / rv.abs().max(1e-6);
        if ae > ma { ma = ae; }
        if re > mr { mr = re; }
        sq += ae * ae;
        ref_sq += rv * rv;
    }
    (ma, mr, (sq / ref_sq.max(1e-12)).sqrt())
}

fn fmt_st(ctx: &CudaContext, f: CuFunction) -> String {
    match ctx.func_stats(f) { Ok((r, l, s)) => format!("r={r:3} sp={l:2}B sm={s:5}B"), Err(_) => "n/a".into() }
}

fn launch_g(ctx: &CudaContext, f: CuFunction, g: (u32, u32, u32), da: u64, dae: u64, db: u64, dbe: u64, dc: u64, m: usize, n: usize, k: usize) -> Result<(), String> {
    let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
    ctx.launch(f, g, (256,1,1), 0, &mut [
        (&da as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
        (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
        (&dc as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
    ])
}

fn main() -> Result<(), String> {
    let _gl = GpuLease::acquire(0, "bench-sstc2-breakthrough")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let mod_prod = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let m = ctx.compile_module(BREAKTHROUGH_CU, "breakthrough.cu", &arch)?;

    let f_flush = ctx.get_fn(m, "flush_l2_u4")?;
    let f_test_lut = ctx.get_fn(m, "test_scaled_e5m2_lut")?;
    let f_predec = ctx.get_fn(m, "predecode_fp4_to_s8")?;
    let f_quant_q8 = ctx.get_fn(mod_prod, "quant_q8_1_f32")?;
    let f_repack_q4k = ctx.get_fn(mod_prod, "repack_q4_k_to_mma")?;
    let f_q4k_sk4 = ctx.get_fn(mod_prod, "gemm_q4_k_m8_mma_sk4")?;
    let f_q4k_sk8 = ctx.get_fn(mod_prod, "gemm_q4_k_m8_mma_sk8")?;

    let k_safe_128_128 = ctx.get_fn(m, "e5_fused_safe_128x128_bk128")?;
    let k_ns_128_128   = ctx.get_fn(m, "e5_fused_nosync_128x128_bk128")?;
    let k_ns_128_64    = ctx.get_fn(m, "e5_fused_nosync_128x128_bk64")?;
    let k_ns_64_128    = ctx.get_fn(m, "e5_fused_nosync_64x128_bk128")?;
    let k_hf16x2_128   = ctx.get_fn(m, "gemm_e5m2_hf16x2_128x128")?;
    let k_s8_k64_128   = ctx.get_fn(m, "gemm_s8_k64_fused_128x128")?;

    let k_m8_u2     = ctx.get_fn(m, "m8_packed_4b_u2")?;
    let k_m8_sep1w  = ctx.get_fn(m, "m8_sep5b_1w")?;
    let k_m8_sepsk4 = ctx.get_fn(m, "m8_sep5b_sk4")?;

    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    println!("SSTC 2.0 Breakthrough: Pre-Aligned E5M2 QMMA.F16 Fusion & Aligned Sign-Sep M=8 | arch={arch}\n");

    // [1] Exhaustive pre-scaled E5M2 LUT check across de in {-13, -4, 0, +4, +13} x all 16 codes!
    {
        let d = ctx.alloc(80)?;
        ctx.launch(f_test_lut, (1,1,1), (32,1,1), 0, &mut [(&d as *const u64) as *mut c_void])?;
        ctx.sync()?;
        let mut h = [0u8; 80]; ctx.dtoh_sync(&mut h, d)?; ctx.free(d);
        let des = [-13i32, -4, 0, 4, 13];
        let mut bad = 0usize;
        for (di, &de) in des.iter().enumerate() {
            for c in 0..16 {
                let got = e5m2_to_f64(h[di * 16 + c]);
                let exp = E2M1_TABLE[c] * 2.0f64.powi(de);
                if got != exp { println!("  FAIL LUT de={de} code={c}: got={got} exp={exp}"); bad += 1; }
            }
        }
        println!("[1] Pre-scaled E5M2 LUT (de in {{-13,-4,0,+4,+13}} x 16 codes = 80): {}",
                 if bad == 0 { "EXACT 80/80 (0 err)" } else { "FAIL" });
    }

    // [2] Accuracy vs CPU FP64 (span=4 realistic Δe<=3 AND span=9 wide Δe<=8!)
    println!("\n[2] Numerical Accuracy vs CPU FP64 (M=128, N=128, K=256):");
    for (label, span) in [("Realistic exp_span=4 (Δe<=3)", 4u64), ("Wide exp_span=9 (Δe<=8)", 9u64)] {
        let (mm, nn, kk) = (128usize, 128usize, 256usize);
        let (a, _, _, ae) = gen_data(mm, kk, 0x11223344, span);
        let (b, bm, bs, be) = gen_data(nn, kk, 0x55667788, span);
        let cref = cpu_ref(&a, &ae, &b, &be, mm, nn, kk);
        let da = ctx.alloc(a.len())?; ctx.htod_sync(da, &a)?;
        let db = ctx.alloc(b.len())?; ctx.htod_sync(db, &b)?;
        let dbm = ctx.alloc(bm.len())?; ctx.htod_sync(dbm, &bm)?;
        let dbs = ctx.alloc(bs.len())?; ctx.htod_sync(dbs, &bs)?;
        let dae = ctx.alloc(ae.len())?; ctx.htod_sync(dae, &ae)?;
        let dbe = ctx.alloc(be.len())?; ctx.htod_sync(dbe, &be)?;
        let dc = ctx.alloc(mm * nn * 4)?;
        let mut hc = vec![0u8; mm * nn * 4];
        println!("  [{label}]");
        for (tag, kf, g) in [
            ("e5_fused_safe  128x128 BK128", k_safe_128_128, (1, 1, 1)),
            ("e5_fused_nosyn 128x128 BK128", k_ns_128_128,   (1, 1, 1)),
            ("e5_fused_nosyn 128x128 BK64",  k_ns_128_64,    (1, 1, 1)),
            ("e5_fused_nosyn 64x128  BK128", k_ns_64_128,    (1, 2, 1)),
            ("e5_hf16x2      128x128 BK64",  k_hf16x2_128,   (1, 1, 1)),
            ("s8_k64_fused   128x128 BK64",  k_s8_k64_128,   (1, 1, 1)),
        ] {
            ctx.zero_async(dc, mm * nn * 4)?;
            launch_g(&ctx, kf, g, da, dae, db, dbe, dc, mm, nn, kk)?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc, dc)?;
            let (ma, mr, rel_l2) = err_stats(&hc, &cref);
            println!("    {tag:30}: max_abs={ma:.3e} max_rel={mr:.3e} rel_l2={rel_l2:.3e} [{}]", fmt_st(&ctx, kf));
        }
        if span == 4 {
            let da_s8 = ctx.alloc(8 * kk)?;
            let mut n8 = ((8 * kk / 2) / 16) as i32;
            ctx.launch(f_predec, (((8 * kk / 32) as u32).div_ceil(128), 1, 1), (128,1,1), 0, &mut [
                (&da as *const u64) as *mut c_void, (&da_s8 as *const u64) as *mut c_void, (&mut n8 as *mut i32) as *mut c_void,
            ])?;
            let r8 = cpu_ref(&a[..8*(kk/2)], &ae[..8*(kk/32)], &b, &be, 8, nn, kk);
            let mut h8 = vec![0u8; 8 * nn * 4];
            let (mut mi, mut ni, mut ki) = (8i32, nn as i32, kk as i32);
            ctx.zero_async(dc, 8 * nn * 4)?;
            ctx.launch(k_m8_sep1w, ((nn as u32).div_ceil(4), 1, 1), (128,1,1), 0, &mut [
                (&da_s8 as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
                (&dbm as *const u64) as *mut c_void, (&dbs as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?; ctx.dtoh_sync(&mut h8, dc)?;
            let (ma, mr, rel_l2) = err_stats(&h8, &r8);
            println!("    {:30}: max_abs={ma:.3e} max_rel={mr:.3e} rel_l2={rel_l2:.3e} [{}]", "m8_sep5b_1w (5.0bpw)", fmt_st(&ctx, k_m8_sep1w));
            ctx.free(da_s8);
        }
        ctx.free(da); ctx.free(db); ctx.free(dbm); ctx.free(dbs); ctx.free(dae); ctx.free(dbe); ctx.free(dc);
    }

    // [3] Cold-L2 GEMM benchmarks
    let flush_u4 = (96usize * 1024 * 1024) / 16;
    let flush_dev = ctx.alloc(flush_u4 * 16)?;
    let flush_l2 = || -> Result<(), String> {
        let mut nu = flush_u4 as i32;
        ctx.launch(f_flush, ((flush_u4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&flush_dev as *const u64) as *mut c_void, (&mut nu as *mut i32) as *mut c_void,
        ])
    };

    for (n, k, ms_list, label) in [
        (4096usize, 4096usize, &[8usize, 256, 512, 1024][..], "Square (N=4096, K=4096)"),
        (9216usize, 2560usize, &[8usize, 512, 1024][..],      "Spark-X2.6 FFN (N=9216, K=2560)"),
    ] {
        println!("\n[3] Cold-L2 Breakthrough — {label}:");
        let max_m = *ms_list.iter().max().unwrap();
        let (a, _, _, ae) = gen_data(max_m, k, 0x1111, 4);
        let (b, bm, bs, be) = gen_data(n, k, 0x2222, 4);
        let da = ctx.alloc(a.len())?; ctx.htod_sync(da, &a)?;
        let db = ctx.alloc(b.len())?; ctx.htod_sync(db, &b)?;
        let dbm = ctx.alloc(bm.len())?; ctx.htod_sync(dbm, &bm)?;
        let dbs = ctx.alloc(bs.len())?; ctx.htod_sync(dbs, &bs)?;
        let dae = ctx.alloc(ae.len())?; ctx.htod_sync(dae, &ae)?;
        let dbe = ctx.alloc(be.len())?; ctx.htod_sync(dbe, &be)?;
        let dc = ctx.alloc(max_m * n * 4)?;
        let da_s8 = ctx.alloc(8 * k)?;
        let mut n8 = ((8 * k / 2) / 16) as i32;
        ctx.launch(f_predec, (((8 * k / 32) as u32).div_ceil(128), 1, 1), (128,1,1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&da_s8 as *const u64) as *mut c_void, (&mut n8 as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;

        let q4k_raw = gen_q4k_raw(n, k, 0x7777);
        let nsb = k / 256; let nb = k / 32; let n_tiles = n / 16;
        let d_raw = ctx.alloc(q4k_raw.len())?; ctx.htod_sync(d_raw, &q4k_raw)?;
        let d_qs = ctx.alloc(n_tiles * nsb * 128 * 16)?;
        let d_hdr = ctx.alloc(n_tiles * nsb * 16 * 16)?;
        let (mut ni, mut ki) = (n as i32, k as i32);
        ctx.launch(f_repack_q4k, (((n_tiles * nsb * 128) as u32).div_ceil(256), 1, 1), (256,1,1), 0, &mut [
            (&d_raw as *const u64) as *mut c_void, (&d_qs as *const u64) as *mut c_void,
            (&d_hdr as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        let d_xf = ctx.alloc(8 * k * 4)?;
        let xi: Vec<u8> = (0..(8 * k)).flat_map(|i| (((i % 17) as f32 - 8.0) * 0.05).to_le_bytes()).collect();
        ctx.htod_sync(d_xf, &xi)?;
        let d_xq = ctx.alloc(8 * nb * 40)?;
        let (mut ki2, mut mi2) = (k as i32, 8i32);
        ctx.launch(f_quant_q8, (((8 * nb) as u32).div_ceil(4), 1, 1), (128,1,1), 0, &mut [
            (&d_xf as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void,
            (&mut ki2 as *mut i32) as *mut c_void, (&mut mi2 as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?; ctx.free(d_raw); ctx.free(d_xf);

        let b4 = (b.len() + be.len()) as f64;
        let b5 = (bm.len() + bs.len() + be.len()) as f64;
        let bq4 = q4k_raw.len() as f64;

        for &mm in ms_list {
            let ops = 2.0 * (mm as f64) * (n as f64) * (k as f64);
            let runs = if mm >= 512 { 10 } else { 20 };
            println!("  --- M = {mm} ---");
            if mm == 8 {
                for (name, kf, g, bsz) in [
                    ("Q4_K MMA (sk4, 4.5bpw)", f_q4k_sk4, ((n/16) as u32, 1, 1), (128,1,1)),
                    ("Q4_K MMA (sk8, 4.5bpw)", f_q4k_sk8, ((n/16) as u32, 1, 1), (256,1,1)),
                ] {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        let (mut n1, mut k1, mut m1) = (n as i32, k as i32, 8i32);
                        ctx.record_event(ev_s)?;
                        ctx.launch(kf, g, bsz, 0, &mut [
                            (&d_qs as *const u64) as *mut c_void, (&d_hdr as *const u64) as *mut c_void,
                            (&d_xq as *const u64) as *mut c_void, (&dc as *const u64) as *mut c_void,
                            (&mut n1 as *mut i32) as *mut c_void, (&mut k1 as *mut i32) as *mut c_void, (&mut m1 as *mut i32) as *mut c_void,
                        ])?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:30}: {ms:7.4} ms | {:5.1} GB/s | [{}]", (bq4/1e9)/(ms/1e3), fmt_st(&ctx, kf));
                }
                // m8_packed_4b_u2
                {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        let (mut m1, mut n1, mut k1) = (8i32, n as i32, k as i32);
                        ctx.record_event(ev_s)?;
                        ctx.launch(k_m8_u2, ((n as u32).div_ceil(4), 1, 1), (128,1,1), 0, &mut [
                            (&da_s8 as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
                            (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
                            (&dc as *const u64) as *mut c_void, (&mut m1 as *mut i32) as *mut c_void,
                            (&mut n1 as *mut i32) as *mut c_void, (&mut k1 as *mut i32) as *mut c_void,
                        ])?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {:30}: {ms:7.4} ms | {:5.1} GB/s | [{}]", "m8_packed_4b_u2 (4.0bpw)", (b4/1e9)/(ms/1e3), fmt_st(&ctx, k_m8_u2));
                }
                // Aligned signsep 5.0 bpw
                for (name, kf, g) in [
                    ("m8_sep5b_1w  (5.0bpw)", k_m8_sep1w,  ((n as u32).div_ceil(4), 1, 1)),
                    ("m8_sep5b_sk4 (5.0bpw)", k_m8_sepsk4, (n as u32, 1, 1)),
                ] {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        let (mut m1, mut n1, mut k1) = (8i32, n as i32, k as i32);
                        ctx.record_event(ev_s)?;
                        ctx.launch(kf, g, (128,1,1), 0, &mut [
                            (&da_s8 as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
                            (&dbm as *const u64) as *mut c_void, (&dbs as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
                            (&dc as *const u64) as *mut c_void, (&mut m1 as *mut i32) as *mut c_void,
                            (&mut n1 as *mut i32) as *mut c_void, (&mut k1 as *mut i32) as *mut c_void,
                        ])?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:30}: {ms:7.4} ms | {:5.1} GB/s | [{}]", (b5/1e9)/(ms/1e3), fmt_st(&ctx, kf));
                }
            } else {
                for (name, kf, g) in [
                    ("e5_fused_safe  128x128 BK128", k_safe_128_128, ((n/128) as u32, (mm/128) as u32, 1)),
                    ("e5_fused_nosyn 128x128 BK128", k_ns_128_128,   ((n/128) as u32, (mm/128) as u32, 1)),
                    ("e5_fused_nosyn 128x128 BK64",  k_ns_128_64,    ((n/128) as u32, (mm/128) as u32, 1)),
                    ("e5_fused_nosyn 64x128  BK128", k_ns_64_128,    ((n/128) as u32, (mm/64) as u32, 1)),
                    ("e5_hf16x2      128x128 BK64",  k_hf16x2_128,   ((n/128) as u32, (mm/128) as u32, 1)),
                    ("s8_k64_fused   128x128 BK64",  k_s8_k64_128,   ((n/128) as u32, (mm/128) as u32, 1)),
                ] {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        ctx.record_event(ev_s)?;
                        launch_g(&ctx, kf, g, da, dae, db, dbe, dc, mm, n, k)?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:30}: {ms:7.4} ms | {:5.1} TOPS/TF | {:5.1} GB/s | [{}]", ops/(ms*1e9), (b4/1e9)/(ms/1e3), fmt_st(&ctx, kf));
                }
            }
        }
        ctx.free(da); ctx.free(db); ctx.free(dbm); ctx.free(dbs); ctx.free(dae); ctx.free(dbe);
        ctx.free(dc); ctx.free(da_s8); ctx.free(d_qs); ctx.free(d_hdr); ctx.free(d_xq);
    }
    ctx.free(flush_dev);
    Ok(())
}
