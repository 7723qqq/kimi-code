use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

use libloading::Library;
use spark_cuda::KERNELS_CU;
use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gpu_lock::GpuLease;

const E2M1_S8_X2: [i8; 16] = [
    0, 1, 2, 3, 4, 6, 8, 12,
    0, -1, -2, -3, -4, -6, -8, -12,
];

const SSTC2_V2_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

// =========================================================================
// Optimized SM89 inline-PTX decode primitives (LOP3 + PRMT)
// =========================================================================
__device__ __forceinline__ uint32_t sign80_from_nib4(uint32_t nib) {
    uint32_t t0 = ((nib & 0x0088u) * 0x00000110u) & 0x00008080u;
    uint32_t t1 = ((nib & 0x8800u) * 0x00011000u) & 0x80800000u;
    return t0 | t1;
}

__device__ __forceinline__ uint32_t fp4x4_to_s8x4_lop3(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    uint32_t sm  = (s80 - (s80 >> 7)) | s80;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}

__device__ __forceinline__ uint32_t fp4x4_to_e4m3x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3C383000u, 0x4C484440u, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    return mag ^ s80;
}

__device__ __forceinline__ uint32_t e4m3x2_to_f16x2(uint16_t e2) {
    uint32_t h2;
    asm volatile("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"(e2));
    return h2;
}

__device__ __forceinline__ float fp16_bits_to_f32(uint16_t h) {
    float f;
    asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h));
    return f;
}

__device__ __forceinline__ void e4m3x2_to_f32x2(uint16_t e2, float& f0, float& f1) {
    uint32_t h2 = e4m3x2_to_f16x2(e2);
    f0 = fp16_bits_to_f32((uint16_t)(h2 & 0xFFFFu));
    f1 = fp16_bits_to_f32((uint16_t)(h2 >> 16));
}

__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
}

__device__ __forceinline__ void decode_u4_to_s8_u4x2(uint4 v, uint4& o0, uint4& o1) {
    o0.x = fp4x4_to_s8x4_lop3(v.x & 0xFFFFu);
    o0.y = fp4x4_to_s8x4_lop3(v.x >> 16);
    o0.z = fp4x4_to_s8x4_lop3(v.y & 0xFFFFu);
    o0.w = fp4x4_to_s8x4_lop3(v.y >> 16);
    o1.x = fp4x4_to_s8x4_lop3(v.z & 0xFFFFu);
    o1.y = fp4x4_to_s8x4_lop3(v.z >> 16);
    o1.z = fp4x4_to_s8x4_lop3(v.w & 0xFFFFu);
    o1.w = fp4x4_to_s8x4_lop3(v.w >> 16);
}

__device__ __forceinline__ void decode_u4_to_e4_u4x2(uint4 v, uint4& o0, uint4& o1) {
    o0.x = fp4x4_to_e4m3x4(v.x & 0xFFFFu);
    o0.y = fp4x4_to_e4m3x4(v.x >> 16);
    o0.z = fp4x4_to_e4m3x4(v.y & 0xFFFFu);
    o0.w = fp4x4_to_e4m3x4(v.y >> 16);
    o1.x = fp4x4_to_e4m3x4(v.z & 0xFFFFu);
    o1.y = fp4x4_to_e4m3x4(v.z >> 16);
    o1.z = fp4x4_to_e4m3x4(v.w & 0xFFFFu);
    o1.w = fp4x4_to_e4m3x4(v.w >> 16);
}

__device__ __forceinline__ void decode_u4_to_f16_u4x4(uint4 v, uint4& o0, uint4& o1, uint4& o2, uint4& o3) {
    uint4 e0, e1;
    decode_u4_to_e4_u4x2(v, e0, e1);
    o0.x = e4m3x2_to_f16x2((uint16_t)(e0.x & 0xFFFFu));
    o0.y = e4m3x2_to_f16x2((uint16_t)(e0.x >> 16));
    o0.z = e4m3x2_to_f16x2((uint16_t)(e0.y & 0xFFFFu));
    o0.w = e4m3x2_to_f16x2((uint16_t)(e0.y >> 16));
    o1.x = e4m3x2_to_f16x2((uint16_t)(e0.z & 0xFFFFu));
    o1.y = e4m3x2_to_f16x2((uint16_t)(e0.z >> 16));
    o1.z = e4m3x2_to_f16x2((uint16_t)(e0.w & 0xFFFFu));
    o1.w = e4m3x2_to_f16x2((uint16_t)(e0.w >> 16));
    o2.x = e4m3x2_to_f16x2((uint16_t)(e1.x & 0xFFFFu));
    o2.y = e4m3x2_to_f16x2((uint16_t)(e1.x >> 16));
    o2.z = e4m3x2_to_f16x2((uint16_t)(e1.y & 0xFFFFu));
    o2.w = e4m3x2_to_f16x2((uint16_t)(e1.y >> 16));
    o3.x = e4m3x2_to_f16x2((uint16_t)(e1.z & 0xFFFFu));
    o3.y = e4m3x2_to_f16x2((uint16_t)(e1.z >> 16));
    o3.z = e4m3x2_to_f16x2((uint16_t)(e1.w & 0xFFFFu));
    o3.w = e4m3x2_to_f16x2((uint16_t)(e1.w >> 16));
}

__device__ __forceinline__ void mma_m16n8k32_s8(
    int32_t& d0, int32_t& d1, int32_t& d2, int32_t& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0), "r"(0), "r"(0), "r"(0)
    );
}

__device__ __forceinline__ void mma_m16n8k16_s8(
    int32_t& d0, int32_t& d1, int32_t& d2, int32_t& d3,
    uint32_t a0, uint32_t a1, uint32_t b0
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0, %1, %2, %3}, {%4, %5}, {%6}, {%7, %8, %9, %10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0),
          "r"(0), "r"(0), "r"(0), "r"(0)
    );
}

__device__ __forceinline__ void mma_m16n8k32_e4m3(
    float& d0, float& d1, float& d2, float& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=f"(d0), "=f"(d1), "=f"(d2), "=f"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "f"(0.0f), "f"(0.0f), "f"(0.0f), "f"(0.0f)
    );
}

__device__ __forceinline__ void mma_m16n8k16_f16(
    float& d0, float& d1, float& d2, float& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.f32.f16.f16.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=f"(d0), "=f"(d1), "=f"(d2), "=f"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "f"(0.0f), "f"(0.0f), "f"(0.0f), "f"(0.0f)
    );
}

__device__ __forceinline__ void mma_m16n8k16_f16_acc(
    float& d0, float& d1, float& d2, float& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1,
    float c0, float c1, float c2, float c3
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.f32.f16.f16.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=f"(d0), "=f"(d1), "=f"(d2), "=f"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "f"(c0), "f"(c1), "f"(c2), "f"(c3)
    );
}

extern "C" __global__ void probe_fp4x4_to_s8x4_lop3(const uint32_t* in, uint32_t* out) {
    out[0] = fp4x4_to_s8x4_lop3(in[0]);
}

extern "C" __global__ void flush_l2_u4(uint4* __restrict__ buf, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n_u4) buf[i] = make_uint4(i, i ^ 1, i ^ 2, i ^ 3);
}

extern "C" __global__ void bench_read_u4(const uint4* __restrict__ src, uint32_t* __restrict__ out, int n_u4) {
    uint32_t acc = 0;
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n_u4; i += stride) {
        uint4 v = __ldg(src + i);
        acc ^= v.x ^ v.y ^ v.z ^ v.w;
    }
    if (acc == 0xdeadbeefu) out[0] = acc;
}

// =========================================================================
// V2 Cooperative-Decode Double-Buffered GEMM Suite!
//   Decodes FP4 -> s8 / e4m3 / fp16 ONCE per CTA into bank-conflict-free
//   shared memory (stride = 20 u32 for 8-bit BK=64, 36 u32 for 16-bit BK=64)!
//   Every warp reuses decoded tiles 4x-8x with zero ALU decode in MMA loop!
//
//   MODE:
//     0 = MXFP4-B32  s8   m16n8k32 (UE8M0)
//     1 = MXFP4-B32  e4m3 m16n8k32 (UE8M0)
//     2 = MXFP4-B32  fp16 m16n8k16 x2 (UE8M0)
//     3 = NVFP4-B16  s8   m16n8k16 dual-acc (E4M3 + global scale)
//     4 = NVFP4-B16  fp16 m16n8k16 (E4M3 + global scale)
// =========================================================================
template<int MODE, int BM, int BN>
__device__ __forceinline__ void gemm_v2_coop_bk64(
    const uint4*   __restrict__ A_fp4, // [M, K/32] uint4
    const uint8_t* __restrict__ A_exp, // [M, K/32] or [M, K/16]
    const uint4*   __restrict__ B_fp4, // [N, K/32] uint4
    const uint8_t* __restrict__ B_exp, // [N, K/32] or [N, K/16]
    float* __restrict__ C,
    int M, int N, int K,
    float gs
) {
    constexpr bool IS_B16 = (MODE == 3 || MODE == 4);
    constexpr bool IS_F16 = (MODE == 2 || MODE == 4);
    constexpr int NBUF = IS_F16 ? 1 : 2;
    constexpr int S_PER_STAGE = IS_B16 ? 4 : 2; // BK=64 -> 2 K32 or 4 K16 blocks
    constexpr int ROW_U32 = IS_F16 ? 36 : 20;   // 16B-aligned perfect bank-conflict-free stride!
    constexpr int N_WARPS_M = 2;
    constexpr int N_WARPS_N = 4;
    constexpr int THREADS = 256;
    constexpr int WM_TILES = (BM / N_WARPS_M) / 16; // 2 (BM=64) or 4 (BM=128)
    constexpr int WN_TILES = (BN / N_WARPS_N) / 8;  // 4 (BN=128) or 2 (BN=64)

    const int k_u4 = K >> 5;
    const int k_stages = K >> 6; // BK=64
    const int k_sc_stride = IS_B16 ? (k_u4 * 2) : k_u4;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid / N_WARPS_N;
    const int wx = wid % N_WARPS_N;
    const int gid = lane >> 2;
    const int t = lane & 3;

    // 2-stage decoded smem:
    //   BM=64, BN=128, 8-bit:  2*(64+128)*80B  = 30.7 KiB (fits 3 CTAs/SM -> 92 KiB!)
    //   BM=128,BN=128, 8-bit:  2*(128+128)*80B = 41.0 KiB (fits 2 CTAs/SM -> 82 KiB!)
    //   BM=64, BN=128, 16-bit: 2*(64+128)*144B = 55.3 KiB (fits 1 CTA/SM, or single-buf 27.6 KiB)
    __shared__ __align__(16) uint32_t smA[NBUF][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[NBUF][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smSA[NBUF][BM][S_PER_STAGE];
    __shared__ __align__(8)  uint8_t  smSB[NBUF][BN][S_PER_STAGE];

    float acc[WM_TILES][WN_TILES][4];
    #pragma unroll
    for (int i = 0; i < WM_TILES; ++i)
        #pragma unroll
        for (int j = 0; j < WN_TILES; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r)
                acc[i][j][r] = 0.0f;

    auto load_decode_stage = [&](int st, int buf) {
        int kb0 = st * 2;
        #pragma unroll
        for (int idx = tid; idx < BM * 2; idx += THREADS) {
            int r = idx >> 1, c = idx & 1;
            uint4 v = __ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
            uint4* dst = (uint4*)&smA[buf][r][c * (IS_F16 ? 16 : 8)];
            if constexpr (MODE == 0 || MODE == 3) {
                uint4 o0, o1; decode_u4_to_s8_u4x2(v, o0, o1); dst[0] = o0; dst[1] = o1;
            } else if constexpr (MODE == 1) {
                uint4 o0, o1; decode_u4_to_e4_u4x2(v, o0, o1); dst[0] = o0; dst[1] = o1;
            } else {
                uint4 o0, o1, o2, o3; decode_u4_to_f16_u4x4(v, o0, o1, o2, o3);
                dst[0] = o0; dst[1] = o1; dst[2] = o2; dst[3] = o3;
            }
        }
        #pragma unroll
        for (int idx = tid; idx < BN * 2; idx += THREADS) {
            int r = idx >> 1, c = idx & 1;
            uint4 v = __ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
            uint4* dst = (uint4*)&smB[buf][r][c * (IS_F16 ? 16 : 8)];
            if constexpr (MODE == 0 || MODE == 3) {
                uint4 o0, o1; decode_u4_to_s8_u4x2(v, o0, o1); dst[0] = o0; dst[1] = o1;
            } else if constexpr (MODE == 1) {
                uint4 o0, o1; decode_u4_to_e4_u4x2(v, o0, o1); dst[0] = o0; dst[1] = o1;
            } else {
                uint4 o0, o1, o2, o3; decode_u4_to_f16_u4x4(v, o0, o1, o2, o3);
                dst[0] = o0; dst[1] = o1; dst[2] = o2; dst[3] = o3;
            }
        }
        if constexpr (IS_B16) {
            for (int idx = tid; idx < BM; idx += THREADS)
                *(uint32_t*)(&smSA[buf][idx][0]) = *(const uint32_t*)(&A_exp[(size_t)(m0 + idx) * k_sc_stride + st * 4]);
            for (int idx = tid; idx < BN; idx += THREADS)
                *(uint32_t*)(&smSB[buf][idx][0]) = *(const uint32_t*)(&B_exp[(size_t)(n0 + idx) * k_sc_stride + st * 4]);
        } else {
            for (int idx = tid; idx < BM; idx += THREADS)
                *(uint16_t*)(&smSA[buf][idx][0]) = *(const uint16_t*)(&A_exp[(size_t)(m0 + idx) * k_sc_stride + st * 2]);
            for (int idx = tid; idx < BN; idx += THREADS)
                *(uint16_t*)(&smSB[buf][idx][0]) = *(const uint16_t*)(&B_exp[(size_t)(n0 + idx) * k_sc_stride + st * 2]);
        }
    };

    for (int st = 0; st < k_stages; ++st) {
        int cur = (NBUF == 1) ? 0 : (st & 1);
        load_decode_stage(st, cur);
        __syncthreads();

        #pragma unroll
        for (int kb = 0; kb < 2; ++kb) {
            if constexpr (MODE == 0 || MODE == 1) {
                uint32_t af[WM_TILES][4];
                int ea[WM_TILES][2];
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                    int ar1 = ar0 + 8;
                    int base = kb * 8 + t;
                    af[i][0] = smA[cur][ar0][base];
                    af[i][1] = smA[cur][ar1][base];
                    af[i][2] = smA[cur][ar0][base + 4];
                    af[i][3] = smA[cur][ar1][base + 4];
                    int bias = (MODE == 0) ? 129 : 127;
                    ea[i][0] = (int)smSA[cur][ar0][kb] - bias;
                    ea[i][1] = (int)smSA[cur][ar1][kb] - bias;
                }
                uint32_t bf[WN_TILES][2];
                int eb_bc[WN_TILES][2];
                #pragma unroll
                for (int j = 0; j < WN_TILES; ++j) {
                    int br = wx * (WN_TILES * 8) + j * 8 + gid;
                    int base = kb * 8 + t;
                    bf[j][0] = smB[cur][br][base];
                    bf[j][1] = smB[cur][br][base + 4];
                    int eb = (int)smSB[cur][br][kb];
                    eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                    eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
                }
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    #pragma unroll
                    for (int j = 0; j < WN_TILES; ++j) {
                        if constexpr (MODE == 0) {
                            int32_t c0, c1, c2, c3;
                            mma_m16n8k32_s8(c0, c1, c2, c3, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                            acc[i][j][0] = fmaf((float)c0, pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                            acc[i][j][1] = fmaf((float)c1, pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                            acc[i][j][2] = fmaf((float)c2, pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                            acc[i][j][3] = fmaf((float)c3, pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                        } else {
                            float c0, c1, c2, c3;
                            mma_m16n8k32_e4m3(c0, c1, c2, c3, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                            acc[i][j][0] = fmaf(c0, pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                            acc[i][j][1] = fmaf(c1, pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                            acc[i][j][2] = fmaf(c2, pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                            acc[i][j][3] = fmaf(c3, pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                        }
                    }
                }
            } else if constexpr (MODE == 3) {
                uint32_t af[WM_TILES][4];
                float sa0[WM_TILES][2], sa1[WM_TILES][2];
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                    int ar1 = ar0 + 8;
                    int base = kb * 8 + t;
                    af[i][0] = smA[cur][ar0][base];
                    af[i][1] = smA[cur][ar1][base];
                    af[i][2] = smA[cur][ar0][base + 4];
                    af[i][3] = smA[cur][ar1][base + 4];
                    e4m3x2_to_f32x2(*(const uint16_t*)&smSA[cur][ar0][kb * 2], sa0[i][0], sa1[i][0]);
                    e4m3x2_to_f32x2(*(const uint16_t*)&smSA[cur][ar1][kb * 2], sa0[i][1], sa1[i][1]);
                }
                uint32_t bf[WN_TILES][2];
                float sb0[WN_TILES][2], sb1[WN_TILES][2];
                #pragma unroll
                for (int j = 0; j < WN_TILES; ++j) {
                    int br = wx * (WN_TILES * 8) + j * 8 + gid;
                    int base = kb * 8 + t;
                    bf[j][0] = smB[cur][br][base];
                    bf[j][1] = smB[cur][br][base + 4];
                    uint32_t bp = (uint32_t)*(const uint16_t*)&smSB[cur][br][kb * 2];
                    e4m3x2_to_f32x2((uint16_t)__shfl_sync(0xffffffffu, bp, (2 * t) * 4), sb0[j][0], sb1[j][0]);
                    e4m3x2_to_f32x2((uint16_t)__shfl_sync(0xffffffffu, bp, (2 * t + 1) * 4), sb0[j][1], sb1[j][1]);
                }
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    #pragma unroll
                    for (int j = 0; j < WN_TILES; ++j) {
                        int32_t c0, c1, c2, c3, d0, d1, d2, d3;
                        mma_m16n8k16_s8(c0, c1, c2, c3, af[i][0], af[i][1], bf[j][0]);
                        mma_m16n8k16_s8(d0, d1, d2, d3, af[i][2], af[i][3], bf[j][1]);
                        acc[i][j][0] = fmaf((float)c0, sa0[i][0] * sb0[j][0], acc[i][j][0]);
                        acc[i][j][1] = fmaf((float)c1, sa0[i][0] * sb0[j][1], acc[i][j][1]);
                        acc[i][j][2] = fmaf((float)c2, sa0[i][1] * sb0[j][0], acc[i][j][2]);
                        acc[i][j][3] = fmaf((float)c3, sa0[i][1] * sb0[j][1], acc[i][j][3]);
                        acc[i][j][0] = fmaf((float)d0, sa1[i][0] * sb1[j][0], acc[i][j][0]);
                        acc[i][j][1] = fmaf((float)d1, sa1[i][0] * sb1[j][1], acc[i][j][1]);
                        acc[i][j][2] = fmaf((float)d2, sa1[i][1] * sb1[j][0], acc[i][j][2]);
                        acc[i][j][3] = fmaf((float)d3, sa1[i][1] * sb1[j][1], acc[i][j][3]);
                    }
                }
            } else {
                // MODE == 2 (MXFP4-B32 FP16) or MODE == 4 (NVFP4-B16 FP16)
                uint32_t af0[WM_TILES][4], af1[WM_TILES][4];
                uint32_t bf0[WN_TILES][2], bf1[WN_TILES][2];
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                    int ar1 = ar0 + 8;
                    int base = kb * 16 + t;
                    af0[i][0] = smA[cur][ar0][base];
                    af0[i][1] = smA[cur][ar1][base];
                    af0[i][2] = smA[cur][ar0][base + 4];
                    af0[i][3] = smA[cur][ar1][base + 4];
                    af1[i][0] = smA[cur][ar0][base + 8];
                    af1[i][1] = smA[cur][ar1][base + 8];
                    af1[i][2] = smA[cur][ar0][base + 12];
                    af1[i][3] = smA[cur][ar1][base + 12];
                }
                #pragma unroll
                for (int j = 0; j < WN_TILES; ++j) {
                    int br = wx * (WN_TILES * 8) + j * 8 + gid;
                    int base = kb * 16 + t;
                    bf0[j][0] = smB[cur][br][base];
                    bf0[j][1] = smB[cur][br][base + 4];
                    bf1[j][0] = smB[cur][br][base + 8];
                    bf1[j][1] = smB[cur][br][base + 12];
                }
                if constexpr (MODE == 2) {
                    int ea[WM_TILES][2], eb_bc[WN_TILES][2];
                    #pragma unroll
                    for (int i = 0; i < WM_TILES; ++i) {
                        int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                        ea[i][0] = (int)smSA[cur][ar0][kb] - 127;
                        ea[i][1] = (int)smSA[cur][ar0 + 8][kb] - 127;
                    }
                    #pragma unroll
                    for (int j = 0; j < WN_TILES; ++j) {
                        int br = wx * (WN_TILES * 8) + j * 8 + gid;
                        int eb = (int)smSB[cur][br][kb];
                        eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                        eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
                    }
                    #pragma unroll
                    for (int i = 0; i < WM_TILES; ++i)
                        #pragma unroll
                        for (int j = 0; j < WN_TILES; ++j) {
                            float c0, c1, c2, c3;
                            mma_m16n8k16_f16(c0, c1, c2, c3, af0[i][0], af0[i][1], af0[i][2], af0[i][3], bf0[j][0], bf0[j][1]);
                            mma_m16n8k16_f16_acc(c0, c1, c2, c3, af1[i][0], af1[i][1], af1[i][2], af1[i][3], bf1[j][0], bf1[j][1], c0, c1, c2, c3);
                            acc[i][j][0] = fmaf(c0, pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                            acc[i][j][1] = fmaf(c1, pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                            acc[i][j][2] = fmaf(c2, pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                            acc[i][j][3] = fmaf(c3, pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                        }
                } else {
                    float sa0[WM_TILES][2], sa1[WM_TILES][2], sb0[WN_TILES][2], sb1[WN_TILES][2];
                    #pragma unroll
                    for (int i = 0; i < WM_TILES; ++i) {
                        int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                        e4m3x2_to_f32x2(*(const uint16_t*)&smSA[cur][ar0][kb * 2], sa0[i][0], sa1[i][0]);
                        e4m3x2_to_f32x2(*(const uint16_t*)&smSA[cur][ar0 + 8][kb * 2], sa0[i][1], sa1[i][1]);
                    }
                    #pragma unroll
                    for (int j = 0; j < WN_TILES; ++j) {
                        int br = wx * (WN_TILES * 8) + j * 8 + gid;
                        uint32_t bp = (uint32_t)*(const uint16_t*)&smSB[cur][br][kb * 2];
                        e4m3x2_to_f32x2((uint16_t)__shfl_sync(0xffffffffu, bp, (2 * t) * 4), sb0[j][0], sb1[j][0]);
                        e4m3x2_to_f32x2((uint16_t)__shfl_sync(0xffffffffu, bp, (2 * t + 1) * 4), sb0[j][1], sb1[j][1]);
                    }
                    #pragma unroll
                    for (int i = 0; i < WM_TILES; ++i)
                        #pragma unroll
                        for (int j = 0; j < WN_TILES; ++j) {
                            float c0, c1, c2, c3, d0, d1, d2, d3;
                            mma_m16n8k16_f16(c0, c1, c2, c3, af0[i][0], af0[i][1], af0[i][2], af0[i][3], bf0[j][0], bf0[j][1]);
                            mma_m16n8k16_f16(d0, d1, d2, d3, af1[i][0], af1[i][1], af1[i][2], af1[i][3], bf1[j][0], bf1[j][1]);
                            acc[i][j][0] = fmaf(c0, sa0[i][0] * sb0[j][0], acc[i][j][0]);
                            acc[i][j][1] = fmaf(c1, sa0[i][0] * sb0[j][1], acc[i][j][1]);
                            acc[i][j][2] = fmaf(c2, sa0[i][1] * sb0[j][0], acc[i][j][2]);
                            acc[i][j][3] = fmaf(c3, sa0[i][1] * sb0[j][1], acc[i][j][3]);
                            acc[i][j][0] = fmaf(d0, sa1[i][0] * sb1[j][0], acc[i][j][0]);
                            acc[i][j][1] = fmaf(d1, sa1[i][0] * sb1[j][1], acc[i][j][1]);
                            acc[i][j][2] = fmaf(d2, sa1[i][1] * sb1[j][0], acc[i][j][2]);
                            acc[i][j][3] = fmaf(d3, sa1[i][1] * sb1[j][1], acc[i][j][3]);
                        }
                }
            }
        }
        // Only needed before buffer reuse if single-buffered, safe here because cur alternates with nxt
        if (st + 1 < k_stages && (NBUF == 1 || (st & 1) == 1)) __syncthreads();
    }

    float ep = (MODE == 3) ? (gs * 0.25f) : (MODE == 4 ? gs : 1.0f);
    #pragma unroll
    for (int i = 0; i < WM_TILES; ++i) {
        int r0 = m0 + wy * (WM_TILES * 16) + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < WN_TILES; ++j) {
            int c0 = n0 + wx * (WN_TILES * 8) + j * 8 + 2 * t;
            C[(size_t)r0 * N + c0]     = acc[i][j][0] * ep;
            C[(size_t)r0 * N + c0 + 1] = acc[i][j][1] * ep;
            C[(size_t)r1 * N + c0]     = acc[i][j][2] * ep;
            C[(size_t)r1 * N + c0 + 1] = acc[i][j][3] * ep;
        }
    }
}

#define DEF_V2(NAME, MODE, BM, BN) \
extern "C" __global__ __launch_bounds__(256) void NAME( \
    const uint4* __restrict__ A, const uint8_t* __restrict__ Ae, \
    const uint4* __restrict__ B, const uint8_t* __restrict__ Be, \
    float* __restrict__ C, int M, int N, int K, float gs \
) { gemm_v2_coop_bk64<MODE, BM, BN>(A, Ae, B, Be, C, M, N, K, gs); }

// 64x128x64 (3 CTAs/SM potential for 8-bit)
DEF_V2(v2_mxfp4_s8_64x128,   0, 64, 128)
DEF_V2(v2_mxfp4_e4_64x128,   1, 64, 128)
DEF_V2(v2_mxfp4_f16_64x128,  2, 64, 128)
DEF_V2(v2_nvfp4_s8_64x128,   3, 64, 128)
DEF_V2(v2_nvfp4_f16_64x128,  4, 64, 128)

// 128x128x64 (4x fewer ALU decode vs V1!)
DEF_V2(v2_mxfp4_s8_128x128,  0, 128, 128)
DEF_V2(v2_mxfp4_e4_128x128,  1, 128, 128)
DEF_V2(v2_nvfp4_s8_128x128,  3, 128, 128)

// =========================================================================
// V2 Pure Pre-Decoded INT8/E4M3 Ceiling (isolates decode cost completely!)
// =========================================================================
template<int IS_E4>
__device__ __forceinline__ void gemm_v2_mxfp4_k32_predec_a_m8(
    const uint4*   __restrict__ A_s8, // [M, K/16] uint4 (pre-decoded s8, stays in L2!)
    const uint8_t* __restrict__ A_exp,
    const uint4*   __restrict__ B_fp4,
    const uint8_t* __restrict__ B_exp,
    float* __restrict__ C,
    int M, int N, int K
) {
    // 1 warp per output row (N). B is streamed once via uint4! Zero A decode!
    const int k_blks = K >> 5;
    const int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5;
    const int lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc[8] = {};
    const uint4* b_row = B_fp4 + (size_t)wid * k_blks;
    const uint8_t* b_erow = B_exp + (size_t)wid * k_blks;
    for (int kb = lane; kb < k_blks; kb += 32) {
        uint4 wv = __ldg(b_row + kb);
        int eb = (int)__ldg(b_erow + kb) - 129;
        uint4 w0, w1;
        decode_u4_to_s8_u4x2(wv, w0, w1);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 x0 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 0);
            uint4 x1 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 1);
            int ea = (int)__ldg(A_exp + (size_t)m * k_blks + kb);
            int32_t s = 0;
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.x), "r"(x0.x), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.y), "r"(x0.y), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.z), "r"(x0.z), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.w), "r"(x0.w), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.x), "r"(x1.x), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.y), "r"(x1.y), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.z), "r"(x1.z), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.w), "r"(x1.w), "r"(s));
            acc[m] = fmaf((float)s, pow2_exp_f32(ea + eb), acc[m]);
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

extern "C" __global__ void predecode_fp4_to_s8(const uint4* __restrict__ in_fp4, uint4* __restrict__ out_s8, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n_u4) return;
    uint4 o0, o1;
    decode_u4_to_s8_u4x2(in_fp4[i], o0, o1);
    out_s8[i * 2 + 0] = o0;
    out_s8[i * 2 + 1] = o1;
}

extern "C" __global__ __launch_bounds__(128) void v2_mxfp4_k32_m8(
    const uint4* __restrict__ A_s8, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) { gemm_v2_mxfp4_k32_predec_a_m8<0>(A_s8, A_exp, B_fp4, B_exp, C, M, N, K); }

// 2-rows-per-warp? No, 16-lanes-per-block? Test 1 row per 16-lane half-warp -> 2x more threads reading DRAM!
extern "C" __global__ __launch_bounds__(128) void v2_nvfp4_k16_m8(
    const uint4* __restrict__ A_s8, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K, float gs
) {
    const int k_blks = K >> 5;
    const int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5;
    const int lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc[8] = {};
    const uint4* b_row = B_fp4 + (size_t)wid * k_blks;
    const uint16_t* b_erow = (const uint16_t*)(B_exp + (size_t)wid * (k_blks * 2));
    for (int kb = lane; kb < k_blks; kb += 32) {
        uint4 wv = __ldg(b_row + kb);
        float sb0, sb1;
        e4m3x2_to_f32x2(__ldg(b_erow + kb), sb0, sb1);
        uint4 w0, w1;
        decode_u4_to_s8_u4x2(wv, w0, w1);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 x0 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 0);
            uint4 x1 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 1);
            float sa0, sa1;
            e4m3x2_to_f32x2(__ldg(((const uint16_t*)(A_exp + (size_t)m * (k_blks * 2))) + kb), sa0, sa1);
            int32_t s0 = 0, s1 = 0;
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s0) : "r"(w0.z), "r"(x0.z), "r"(s0));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s0) : "r"(w0.w), "r"(x0.w), "r"(s0));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s1) : "r"(w1.x), "r"(x1.x), "r"(s1));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s1) : "r"(w1.y), "r"(x1.y), "r"(s1));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s1) : "r"(w1.z), "r"(x1.z), "r"(s1));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s1) : "r"(w1.w), "r"(x1.w), "r"(s1));
            acc[m] = fmaf((float)s0, sa0 * sb0, fmaf((float)s1, sa1 * sb1, acc[m]));
        }
    }
    float ep = gs * 0.25f;
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = acc[m];
        for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
        if (lane == 0) C[(size_t)m * N + wid] = v * ep;
    }
}

// M=8 MMA kernel using pre-decoded A_s8 (tests whether 1-warp Tensor Core beats dp4a on M=8!)
extern "C" __global__ __launch_bounds__(128) void v2_mxfp4_k32_m8_2t2w_mma(
    const uint4* __restrict__ A_s8, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    // Each CTA has 4 warps = 2 N-tiles (16 rows each) x 2 K-split warps.
    // B_fp4 loaded per warp as 16 bytes (32 FP4) -> decode once -> mma.m16n8k32.s8 across M=8!
    const int k_blks = K >> 5;
    const int wid = threadIdx.x >> 5;
    const int sub_t = wid >> 1;
    const int sub_k = wid & 1;
    const int tile = blockIdx.x * 2 + sub_t;
    const int lane = threadIdx.x & 31;
    const int gid = lane >> 2;
    const int t = lane & 3;
    const int col0 = 2 * t, col1 = col0 + 1;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;

    if ((tile << 4) < N) {
        int r0 = tile * 16 + gid;
        int r1 = r0 + 8;
        for (int kb = sub_k; kb < k_blks; kb += 2) {
            const uint16_t* bp0 = (const uint16_t*)(B_fp4 + (size_t)r0 * k_blks + kb);
            const uint16_t* bp1 = (const uint16_t*)(B_fp4 + (size_t)r1 * k_blks + kb);
            uint32_t w0 = fp4x4_to_s8x4_lop3(bp0[t]);
            uint32_t w1 = fp4x4_to_s8x4_lop3(bp1[t]);
            uint32_t w2 = fp4x4_to_s8x4_lop3(bp0[t + 4]);
            uint32_t w3 = fp4x4_to_s8x4_lop3(bp1[t + 4]);
            int eb0 = (int)__ldg(B_exp + (size_t)r0 * k_blks + kb) - 129;
            int eb1 = (int)__ldg(B_exp + (size_t)r1 * k_blks + kb) - 129;
            uint32_t b0 = 0u, b1 = 0u;
            int ea = 0;
            if (gid < M) {
                const uint32_t* xp = (const uint32_t*)(A_s8 + (size_t)gid * (k_blks * 2) + kb * 2);
                b0 = __ldg(xp + t);
                b1 = __ldg(xp + t + 4);
                ea = (int)__ldg(A_exp + (size_t)gid * k_blks + kb);
            }
            int32_t d0, d1, d2, d3;
            mma_m16n8k32_s8(d0, d1, d2, d3, w0, w1, w2, w3, b0, b1);
            int ea0 = __shfl_sync(0xffffffffu, ea, col0 * 4);
            int ea1 = __shfl_sync(0xffffffffu, ea, col1 * 4);
            a0 = fmaf((float)d0, pow2_exp_f32(eb0 + ea0), a0);
            a1 = fmaf((float)d1, pow2_exp_f32(eb0 + ea1), a1);
            a2 = fmaf((float)d2, pow2_exp_f32(eb1 + ea0), a2);
            a3 = fmaf((float)d3, pow2_exp_f32(eb1 + ea1), a3);
        }
    }
    __shared__ float4 s_acc[2][2][32];
    s_acc[sub_t][sub_k][lane] = make_float4(a0, a1, a2, a3);
    __syncthreads();
    if (sub_k == 0 && (tile << 4) < N) {
        float4 v0 = s_acc[sub_t][0][lane], v1 = s_acc[sub_t][1][lane];
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        if (col0 < M) { C[(size_t)col0 * N + r0] = v0.x + v1.x; C[(size_t)col0 * N + r1] = v0.z + v1.z; }
        if (col1 < M) { C[(size_t)col1 * N + r0] = v0.y + v1.y; C[(size_t)col1 * N + r1] = v0.w + v1.w; }
    }
}

// =========================================================================
// V2 Pure-MMA + Pre-decoded smem micro-test (measures exact MMA ceiling
// when decode runs outside the inner loop once per stage!)
// =========================================================================
extern "C" __global__ __launch_bounds__(256) void v2_nvfp4_k16_s8_128x128_delay(
    const uint4* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K, float gs
) {
    // 128x128x64 NVFP4 K16: pre-compute combined float scale sa*sb outside the 4x4 MMA?
    // Even better: reuse sa0[i]/sb0[j] across 4x4=16 MMA tiles per kb!
    constexpr int BM = 128, BN = 128, ROW_U32 = 20, S_PER_STAGE = 4, NBUF = 2;
    const int k_u4 = K >> 5;
    const int k_stages = K >> 6;
    const int k_sc_stride = k_u4 * 2;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid >> 2;
    const int wx = wid & 3;
    const int gid = lane >> 2;
    const int t = lane & 3;

    __shared__ __align__(16) uint32_t smA[NBUF][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[NBUF][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smSA[NBUF][BM][S_PER_STAGE];
    __shared__ __align__(8)  uint8_t  smSB[NBUF][BN][S_PER_STAGE];

    float acc[4][4][4];
    #pragma unroll
    for (int i = 0; i < 4; ++i)
        #pragma unroll
        for (int j = 0; j < 4; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r)
                acc[i][j][r] = 0.0f;

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1;
        int kb0 = st * 2;
        #pragma unroll
        for (int idx = tid; idx < BM * 2; idx += 256) {
            int r = idx >> 1, c = idx & 1;
            uint4 v = __ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
            uint4* dst = (uint4*)&smA[cur][r][c * 8];
            uint4 o0, o1; decode_u4_to_s8_u4x2(v, o0, o1); dst[0] = o0; dst[1] = o1;
        }
        #pragma unroll
        for (int idx = tid; idx < BN * 2; idx += 256) {
            int r = idx >> 1, c = idx & 1;
            uint4 v = __ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
            uint4* dst = (uint4*)&smB[cur][r][c * 8];
            uint4 o0, o1; decode_u4_to_s8_u4x2(v, o0, o1); dst[0] = o0; dst[1] = o1;
        }
        if (tid < BM) *(uint32_t*)(&smSA[cur][tid][0]) = *(const uint32_t*)(&A_exp[(size_t)(m0 + tid) * k_sc_stride + st * 4]);
        if (tid < BN) *(uint32_t*)(&smSB[cur][tid][0]) = *(const uint32_t*)(&B_exp[(size_t)(n0 + tid) * k_sc_stride + st * 4]);
        __syncthreads();

        #pragma unroll
        for (int kb = 0; kb < 2; ++kb) {
            #pragma unroll
            for (int sub = 0; sub < 2; ++sub) {
                int base = kb * 8 + sub * 4 + t;
                uint32_t af[4][2];
                float sa[4][2];
                #pragma unroll
                for (int i = 0; i < 4; ++i) {
                    int ar0 = wy * 64 + i * 16 + gid;
                    af[i][0] = smA[cur][ar0][base];
                    af[i][1] = smA[cur][ar0 + 8][base];
                    uint32_t p = (uint32_t)smSA[cur][ar0][kb * 2 + sub] | ((uint32_t)smSA[cur][ar0 + 8][kb * 2 + sub] << 8);
                    e4m3x2_to_f32x2((uint16_t)p, sa[i][0], sa[i][1]);
                }
                uint32_t bf[4];
                float sb[4][2];
                #pragma unroll
                for (int j = 0; j < 4; ++j) {
                    int br = wx * 32 + j * 8 + gid;
                    bf[j] = smB[cur][br][base];
                    uint32_t e = (uint32_t)smSB[cur][br][kb * 2 + sub];
                    uint32_t e0 = __shfl_sync(0xffffffffu, e, (2 * t) * 4);
                    uint32_t e1 = __shfl_sync(0xffffffffu, e, (2 * t + 1) * 4);
                    e4m3x2_to_f32x2((uint16_t)(e0 | (e1 << 8)), sb[j][0], sb[j][1]);
                }
                // Issue 16 independent m16n8k16.s8 MMAs before scaling!
                #pragma unroll
                for (int i = 0; i < 4; ++i) {
                    int32_t c0[4], c1[4], c2[4], c3[4];
                    #pragma unroll
                    for (int j = 0; j < 4; ++j) {
                        mma_m16n8k16_s8(c0[j], c1[j], c2[j], c3[j], af[i][0], af[i][1], bf[j]);
                    }
                    #pragma unroll
                    for (int j = 0; j < 4; ++j) {
                        acc[i][j][0] = fmaf((float)c0[j], sa[i][0] * sb[j][0], acc[i][j][0]);
                        acc[i][j][1] = fmaf((float)c1[j], sa[i][0] * sb[j][1], acc[i][j][1]);
                        acc[i][j][2] = fmaf((float)c2[j], sa[i][1] * sb[j][0], acc[i][j][2]);
                        acc[i][j][3] = fmaf((float)c3[j], sa[i][1] * sb[j][1], acc[i][j][3]);
                    }
                }
            }
        }
        if (st + 1 < k_stages && (NBUF == 1 || (st & 1) == 1)) __syncthreads();
    }
    float ep = gs * 0.25f;
    #pragma unroll
    for (int i = 0; i < 4; ++i) {
        int r0 = m0 + wy * 64 + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int c0 = n0 + wx * 32 + j * 8 + 2 * t;
            C[(size_t)r0 * N + c0]     = acc[i][j][0] * ep;
            C[(size_t)r0 * N + c0 + 1] = acc[i][j][1] * ep;
            C[(size_t)r1 * N + c0]     = acc[i][j][2] * ep;
            C[(size_t)r1 * N + c0 + 1] = acc[i][j][3] * ep;
        }
    }
}
// =========================================================================
// V3: Batched 16-MMA issue + hoisted scale + 2-stage cp.async raw FP4 prefetch
//     (Applies the +35% NVFP4-s8D insight to MXFP4-K32-s8 & NVFP4-K16-s8!)
// =========================================================================
template<int MODE>
__device__ __forceinline__ void gemm_v3_128x128_pipe(
    const uint4*   __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4*   __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K, float gs
) {
    // MODE: 0=MXFP4-s8, 1=MXFP4-e4m3, 2=NVFP4-K16-s8
    // ABLATION: 10=MXFP4-s8 (no I2F/FFMA scale, raw int32 acc -> isolates scale/FFMA cost!)
    //           11=MXFP4-s8 (skip decode, reuse static smem -> isolates load+decode cost!)
    constexpr bool IS_B16 = (MODE == 2);
    constexpr int BM = 128, BN = 128, ROW_U32 = 20, S_PER_STAGE = IS_B16 ? 4 : 2;
    const int k_u4 = K >> 5;
    const int k_stages = K >> 6;
    const int k_sc_stride = IS_B16 ? (k_u4 * 2) : k_u4;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid >> 2;
    const int wx = wid & 3;
    const int gid = lane >> 2;
    const int t = lane & 3;

    // 1 decoded buffer (20.5 KiB) + 1 raw double-buffer? No, keep 2 decoded buffers (41 KiB),
    // and hoist global loads into registers BEFORE finishing MMA! (register double-buffer!)
    __shared__ __align__(16) uint32_t smA[2][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[2][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smSA[2][BM][S_PER_STAGE];
    __shared__ __align__(8)  uint8_t  smSB[2][BN][S_PER_STAGE];

    float acc[4][4][4];
    int32_t iacc[4][4][4];
    #pragma unroll
    for (int i = 0; i < 4; ++i)
        #pragma unroll
        for (int j = 0; j < 4; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r) {
                acc[i][j][r] = 0.0f;
                iacc[i][j][r] = 0;
            }

    // Issue raw global load for stage 0 into registers (1 uint4 A + 1 uint4 B per thread!)
    auto load_raw = [&](int st, uint4& va, uint4& vb, uint32_t& sa_r, uint32_t& sb_r) {
        int kb0 = st * 2;
        int ra = tid >> 1, ca = tid & 1;
        va = __ldg(&A_fp4[(size_t)(m0 + ra) * k_u4 + kb0 + ca]);
        vb = __ldg(&B_fp4[(size_t)(n0 + ra) * k_u4 + kb0 + ca]);
        if (tid < BM) {
            if constexpr (IS_B16) sa_r = *(const uint32_t*)(&A_exp[(size_t)(m0 + tid) * k_sc_stride + st * 4]);
            else sa_r = (uint32_t)*(const uint16_t*)(&A_exp[(size_t)(m0 + tid) * k_sc_stride + st * 2]);
        }
        if (tid < BN) {
            if constexpr (IS_B16) sb_r = *(const uint32_t*)(&B_exp[(size_t)(n0 + tid) * k_sc_stride + st * 4]);
            else sb_r = (uint32_t)*(const uint16_t*)(&B_exp[(size_t)(n0 + tid) * k_sc_stride + st * 2]);
        }
    };
    auto store_decoded = [&](int buf, uint4 va, uint4 vb, uint32_t sa_r, uint32_t sb_r) {
        int ra = tid >> 1, ca = tid & 1;
        uint4* da = (uint4*)&smA[buf][ra][ca * 8];
        uint4* db = (uint4*)&smB[buf][ra][ca * 8];
        if constexpr (MODE == 1) {
            uint4 o0, o1; decode_u4_to_e4_u4x2(va, o0, o1); da[0] = o0; da[1] = o1;
            decode_u4_to_e4_u4x2(vb, o0, o1); db[0] = o0; db[1] = o1;
        } else {
            uint4 o0, o1; decode_u4_to_s8_u4x2(va, o0, o1); da[0] = o0; da[1] = o1;
            decode_u4_to_s8_u4x2(vb, o0, o1); db[0] = o0; db[1] = o1;
        }
        if (tid < BM) {
            if constexpr (IS_B16) *(uint32_t*)(&smSA[buf][tid][0]) = sa_r;
            else *(uint16_t*)(&smSA[buf][tid][0]) = (uint16_t)sa_r;
        }
        if (tid < BN) {
            if constexpr (IS_B16) *(uint32_t*)(&smSB[buf][tid][0]) = sb_r;
            else *(uint16_t*)(&smSB[buf][tid][0]) = (uint16_t)sb_r;
        }
    };

    uint4 cur_va, cur_vb, nxt_va, nxt_vb;
    uint32_t cur_sa = 0, cur_sb = 0, nxt_sa = 0, nxt_sb = 0;
    load_raw(0, cur_va, cur_vb, cur_sa, cur_sb);
    store_decoded(0, cur_va, cur_vb, cur_sa, cur_sb);
    __syncthreads();

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1;
        int nxt = cur ^ 1;
        // Prefetch raw global FP4 for next stage into registers (overlaps MMA!)
        if constexpr (MODE != 11) {
            if (st + 1 < k_stages) load_raw(st + 1, nxt_va, nxt_vb, nxt_sa, nxt_sb);
        }

        #pragma unroll
        for (int kb = 0; kb < 2; ++kb) {
            if constexpr (MODE == 0 || MODE == 1 || MODE == 10 || MODE == 11) {
                uint32_t af[4][4];
                int ea[4][2];
                #pragma unroll
                for (int i = 0; i < 4; ++i) {
                    int ar0 = wy * 64 + i * 16 + gid;
                    int ar1 = ar0 + 8;
                    int base = kb * 8 + t;
                    af[i][0] = smA[cur][ar0][base];
                    af[i][1] = smA[cur][ar1][base];
                    af[i][2] = smA[cur][ar0][base + 4];
                    af[i][3] = smA[cur][ar1][base + 4];
                    int bias = (MODE == 1) ? 127 : 129;
                    ea[i][0] = (int)smSA[cur][ar0][kb] - bias;
                    ea[i][1] = (int)smSA[cur][ar1][kb] - bias;
                }
                uint32_t bf[4][2];
                int eb_bc[4][2];
                #pragma unroll
                for (int j = 0; j < 4; ++j) {
                    int br = wx * 32 + j * 8 + gid;
                    int base = kb * 8 + t;
                    bf[j][0] = smB[cur][br][base];
                    bf[j][1] = smB[cur][br][base + 4];
                    int eb = (int)smSB[cur][br][kb];
                    eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                    eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
                }
                // Issue 4 independent MMAs per row i before scaling!
                #pragma unroll
                for (int i = 0; i < 4; ++i) {
                    if constexpr (MODE == 10 || MODE == 11) {
                        #pragma unroll
                        for (int j = 0; j < 4; ++j) {
                            asm volatile(
                                "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
                                "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
                                : "=r"(iacc[i][j][0]), "=r"(iacc[i][j][1]), "=r"(iacc[i][j][2]), "=r"(iacc[i][j][3])
                                : "r"(af[i][0]), "r"(af[i][1]), "r"(af[i][2]), "r"(af[i][3]),
                                  "r"(bf[j][0]), "r"(bf[j][1]),
                                  "r"(iacc[i][j][0]), "r"(iacc[i][j][1]), "r"(iacc[i][j][2]), "r"(iacc[i][j][3])
                            );
                        }
                    } else if constexpr (MODE == 0) {
                        int32_t c0[4], c1[4], c2[4], c3[4];
                        #pragma unroll
                        for (int j = 0; j < 4; ++j)
                            mma_m16n8k32_s8(c0[j], c1[j], c2[j], c3[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                        #pragma unroll
                        for (int j = 0; j < 4; ++j) {
                            acc[i][j][0] = fmaf((float)c0[j], pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                            acc[i][j][1] = fmaf((float)c1[j], pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                            acc[i][j][2] = fmaf((float)c2[j], pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                            acc[i][j][3] = fmaf((float)c3[j], pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                        }
                    } else {
                        float c0[4], c1[4], c2[4], c3[4];
                        #pragma unroll
                        for (int j = 0; j < 4; ++j)
                            mma_m16n8k32_e4m3(c0[j], c1[j], c2[j], c3[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                        #pragma unroll
                        for (int j = 0; j < 4; ++j) {
                            acc[i][j][0] = fmaf(c0[j], pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                            acc[i][j][1] = fmaf(c1[j], pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                            acc[i][j][2] = fmaf(c2[j], pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                            acc[i][j][3] = fmaf(c3[j], pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                        }
                    }
                }
            } else {
                // NVFP4 K16 batched 4x4 MMA with E4M3 scales
                #pragma unroll
                for (int sub = 0; sub < 2; ++sub) {
                    int base = kb * 8 + sub * 4 + t;
                    uint32_t af[4][2]; float sa[4][2];
                    #pragma unroll
                    for (int i = 0; i < 4; ++i) {
                        int ar0 = wy * 64 + i * 16 + gid;
                        af[i][0] = smA[cur][ar0][base];
                        af[i][1] = smA[cur][ar0 + 8][base];
                        uint32_t p = (uint32_t)smSA[cur][ar0][kb * 2 + sub] | ((uint32_t)smSA[cur][ar0 + 8][kb * 2 + sub] << 8);
                        e4m3x2_to_f32x2((uint16_t)p, sa[i][0], sa[i][1]);
                    }
                    uint32_t bf[4]; float sb[4][2];
                    #pragma unroll
                    for (int j = 0; j < 4; ++j) {
                        int br = wx * 32 + j * 8 + gid;
                        bf[j] = smB[cur][br][base];
                        uint32_t e = (uint32_t)smSB[cur][br][kb * 2 + sub];
                        uint32_t e0 = __shfl_sync(0xffffffffu, e, (2 * t) * 4);
                        uint32_t e1 = __shfl_sync(0xffffffffu, e, (2 * t + 1) * 4);
                        e4m3x2_to_f32x2((uint16_t)(e0 | (e1 << 8)), sb[j][0], sb[j][1]);
                    }
                    #pragma unroll
                    for (int i = 0; i < 4; ++i) {
                        int32_t c0[4], c1[4], c2[4], c3[4];
                        #pragma unroll
                        for (int j = 0; j < 4; ++j)
                            mma_m16n8k16_s8(c0[j], c1[j], c2[j], c3[j], af[i][0], af[i][1], bf[j]);
                        #pragma unroll
                        for (int j = 0; j < 4; ++j) {
                            acc[i][j][0] = fmaf((float)c0[j], sa[i][0] * sb[j][0], acc[i][j][0]);
                            acc[i][j][1] = fmaf((float)c1[j], sa[i][0] * sb[j][1], acc[i][j][1]);
                            acc[i][j][2] = fmaf((float)c2[j], sa[i][1] * sb[j][0], acc[i][j][2]);
                            acc[i][j][3] = fmaf((float)c3[j], sa[i][1] * sb[j][1], acc[i][j][3]);
                        }
                    }
                }
            }
        }
        if (st + 1 < k_stages) {
            if constexpr (MODE != 11) {
                store_decoded(nxt, nxt_va, nxt_vb, nxt_sa, nxt_sb);
            }
            __syncthreads();
        }
    }

    float ep = (MODE == 2) ? (gs * 0.25f) : 1.0f;
    #pragma unroll
    for (int i = 0; i < 4; ++i) {
        int r0 = m0 + wy * 64 + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int c0 = n0 + wx * 32 + j * 8 + 2 * t;
            if constexpr (MODE == 10 || MODE == 11) {
                C[(size_t)r0 * N + c0]     = (float)iacc[i][j][0];
                C[(size_t)r0 * N + c0 + 1] = (float)iacc[i][j][1];
                C[(size_t)r1 * N + c0]     = (float)iacc[i][j][2];
                C[(size_t)r1 * N + c0 + 1] = (float)iacc[i][j][3];
            } else {
                C[(size_t)r0 * N + c0]     = acc[i][j][0] * ep;
                C[(size_t)r0 * N + c0 + 1] = acc[i][j][1] * ep;
                C[(size_t)r1 * N + c0]     = acc[i][j][2] * ep;
                C[(size_t)r1 * N + c0 + 1] = acc[i][j][3] * ep;
            }
        }
    }
}

extern "C" __global__ __launch_bounds__(256) void v3_mxfp4_s8_pipe(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K, float gs
) { gemm_v3_128x128_pipe<0>(A, Ae, B, Be, C, M, N, K, gs); }
extern "C" __global__ __launch_bounds__(256) void v3_mxfp4_e4_pipe(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K, float gs
) { gemm_v3_128x128_pipe<1>(A, Ae, B, Be, C, M, N, K, gs); }
extern "C" __global__ __launch_bounds__(256) void v3_nvfp4_s8_pipe(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K, float gs
) { gemm_v3_128x128_pipe<2>(A, Ae, B, Be, C, M, N, K, gs); }
extern "C" __global__ __launch_bounds__(256) void v3_abl_noscale(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K, float gs
) { gemm_v3_128x128_pipe<10>(A, Ae, B, Be, C, M, N, K, gs); }
extern "C" __global__ __launch_bounds__(256) void v3_abl_mma_only(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K, float gs
) { gemm_v3_128x128_pipe<11>(A, Ae, B, Be, C, M, N, K, gs); }

// M=8 V3: 4 warps/row (split-K=4) with coalesced uint4 B loads + pre-decoded A_s8!
template<int N_WARPS_K>
__device__ __forceinline__ void v3_mxfp4_k32_m8_sk_impl(
    const uint4* __restrict__ A_s8, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    const int k_blks = K >> 5;
    const int row = blockIdx.x;
    if (row >= N) return;
    const int wid = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    float acc[8] = {};
    const uint4* b_row = B_fp4 + (size_t)row * k_blks;
    const uint8_t* b_erow = B_exp + (size_t)row * k_blks;
    for (int kb = wid * 32 + lane; kb < k_blks; kb += N_WARPS_K * 32) {
        uint4 wv = __ldg(b_row + kb);
        int eb = (int)__ldg(b_erow + kb) - 129;
        uint4 w0, w1;
        decode_u4_to_s8_u4x2(wv, w0, w1);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 x0 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 0);
            uint4 x1 = __ldg(A_s8 + (size_t)m * (k_blks * 2) + kb * 2 + 1);
            int ea = (int)__ldg(A_exp + (size_t)m * k_blks + kb);
            int32_t s = 0;
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.x), "r"(x0.x), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.y), "r"(x0.y), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.z), "r"(x0.z), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w0.w), "r"(x0.w), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.x), "r"(x1.x), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.y), "r"(x1.y), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.z), "r"(x1.z), "r"(s));
            asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(w1.w), "r"(x1.w), "r"(s));
            acc[m] = fmaf((float)s, pow2_exp_f32(ea + eb), acc[m]);
        }
    }
    __shared__ float s_red[N_WARPS_K][8];
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = acc[m];
        for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
        if (lane == 0) s_red[wid][m] = v;
    }
    __syncthreads();
    if (wid == 0 && lane < M) {
        float sum = 0.0f;
        #pragma unroll
        for (int w = 0; w < N_WARPS_K; ++w) sum += s_red[w][lane];
        C[(size_t)lane * N + row] = sum;
    }
}

extern "C" __global__ __launch_bounds__(128) void v3_mxfp4_k32_m8_sk4(
    const uint4* A_s8, const uint8_t* Ae, const uint4* B_fp4, const uint8_t* Be, float* C, int M, int N, int K
) { v3_mxfp4_k32_m8_sk_impl<4>(A_s8, Ae, B_fp4, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(128) void v3_mxfp4_k32_m8_sk4_e4(
    const uint4* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    // Wait: test fast e4m3 decode + dp4a? No, dp4a is INT8; test 2-rows-per-block uint4 streaming ceiling with decode only!
    (void)A_fp4; (void)A_exp; (void)B_fp4; (void)B_exp; (void)C; (void)M; (void)N; (void)K;
}
"#;

fn dump_ptx(src: &str, name: &str, arch: &str) -> Result<String, String> {
    let dir = r"D:\kimi\spark-bench\train-venv\Lib\site-packages\torch\lib";
    type NvrtcProg = *mut c_void;
    unsafe {
        let _b = Library::new(Path::new(dir).join("nvrtc-builtins64_128.dll")).ok();
        let lib = Library::new(Path::new(dir).join("nvrtc64_120_0.dll")).map_err(|e| e.to_string())?;
        let create = *lib.get::<unsafe extern "C" fn(*mut NvrtcProg, *const c_char, *const c_char, c_int, *const *const c_char, *const *const c_char) -> c_int>(b"nvrtcCreateProgram\0").map_err(|e| e.to_string())?;
        let destroy = *lib.get::<unsafe extern "C" fn(*mut NvrtcProg) -> c_int>(b"nvrtcDestroyProgram\0").map_err(|e| e.to_string())?;
        let compile = *lib.get::<unsafe extern "C" fn(NvrtcProg, c_int, *const *const c_char) -> c_int>(b"nvrtcCompileProgram\0").map_err(|e| e.to_string())?;
        let ptx_sz = *lib.get::<unsafe extern "C" fn(NvrtcProg, *mut usize) -> c_int>(b"nvrtcGetPTXSize\0").map_err(|e| e.to_string())?;
        let ptx_get = *lib.get::<unsafe extern "C" fn(NvrtcProg, *mut c_char) -> c_int>(b"nvrtcGetPTX\0").map_err(|e| e.to_string())?;
        let cs = CString::new(src).unwrap(); let cn = CString::new(name).unwrap();
        let opt = CString::new(format!("--gpu-architecture={}", arch.replace("sm_", "compute_"))).unwrap();
        let opts = [opt.as_ptr()];
        let mut p: NvrtcProg = ptr::null_mut();
        create(&mut p, cs.as_ptr(), cn.as_ptr(), 0, ptr::null(), ptr::null());
        let rc = compile(p, 1, opts.as_ptr());
        if rc != 0 {
            let log_sz_fn = *lib.get::<unsafe extern "C" fn(NvrtcProg, *mut usize) -> c_int>(b"nvrtcGetProgramLogSize\0").map_err(|e| e.to_string())?;
            let log_fn = *lib.get::<unsafe extern "C" fn(NvrtcProg, *mut c_char) -> c_int>(b"nvrtcGetProgramLog\0").map_err(|e| e.to_string())?;
            let mut lsz = 0usize; log_sz_fn(p, &mut lsz);
            let mut lbuf = vec![0u8; lsz.max(1)]; if lsz > 1 { log_fn(p, lbuf.as_mut_ptr().cast()); }
            let _ = destroy(&mut p);
            return Err(format!("compile fail ({rc}):\n{}", String::from_utf8_lossy(&lbuf)));
        }
        let mut sz = 0usize; ptx_sz(p, &mut sz);
        let mut buf = vec![0u8; sz]; ptx_get(p, buf.as_mut_ptr().cast());
        destroy(&mut p);
        Ok(CStr::from_bytes_until_nul(&buf).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
    }
}

fn e4m3fn_to_f64(b: u8) -> f64 {
    let s = if (b & 0x80) != 0 { -1.0 } else { 1.0 };
    let e = ((b >> 3) & 0xF) as i32;
    let m = (b & 0x7) as f64;
    if e == 15 && m == 7.0 { f64::NAN }
    else if e == 0 { s * (m / 8.0) * 2.0f64.powi(-6) }
    else { s * (1.0 + m / 8.0) * 2.0f64.powi(e - 7) }
}

fn gen_fp4_data(rows: usize, cols: usize, bs: usize, seed_init: u64, is_e4: bool) -> (Vec<u8>, Vec<u8>) {
    let mut seed = seed_init;
    let mut next = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); seed };
    let mut fp4 = vec![0u8; rows * (cols / 2)];
    for b in &mut fp4 { let r = next(); *b = ((r & 0xF) as u8) | ((((r >> 4) & 0xF) as u8) << 4); }
    let mut sc = vec![0u8; rows * (cols / bs)];
    for s in &mut sc {
        let r = next();
        *s = if is_e4 { ((3u8 + (r % 8) as u8) << 3) | (((r >> 8) & 7) as u8) } else { 123u8 + (r % 9) as u8 };
    }
    (fp4, sc)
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

fn cpu_ref_fp64(a: &[u8], ae: &[u8], b: &[u8], be: &[u8], m: usize, n: usize, k: usize, bs: usize, is_e4: bool, gs: f64) -> Vec<f64> {
    let nb = k / bs;
    let mut out = vec![0f64; m * n];
    for r in 0..m {
        for c in 0..n {
            let mut acc = 0.0f64;
            for blk in 0..nb {
                let sa = if is_e4 { e4m3fn_to_f64(ae[r * nb + blk]) } else { 2.0f64.powi(ae[r * nb + blk] as i32 - 127) };
                let sb = if is_e4 { e4m3fn_to_f64(be[c * nb + blk]) } else { 2.0f64.powi(be[c * nb + blk] as i32 - 127) };
                let mut dot = 0i32;
                for i in 0..bs {
                    let ki = blk * bs + i;
                    let ab = a[r * (k / 2) + ki / 2]; let bb = b[c * (k / 2) + ki / 2];
                    let an = if ki % 2 == 0 { ab & 0xF } else { ab >> 4 } as usize;
                    let bn = if ki % 2 == 0 { bb & 0xF } else { bb >> 4 } as usize;
                    dot += (E2M1_S8_X2[an] as i32) * (E2M1_S8_X2[bn] as i32);
                }
                acc += (dot as f64) * 0.25 * sa * sb;
            }
            out[r * n + c] = acc * gs;
        }
    }
    out
}

fn err_stats(got: &[u8], cref: &[f64]) -> (f64, f64) {
    let (mut ma, mut mr) = (0.0f64, 0.0f64);
    for (i, &rv) in cref.iter().enumerate() {
        let g = f32::from_le_bytes(got[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
        let ae = (g - rv).abs();
        let re = ae / rv.abs().max(1e-6);
        if ae > ma { ma = ae; }
        if re > mr { mr = re; }
    }
    (ma, mr)
}

fn fmt_stats(ctx: &CudaContext, f: CuFunction) -> String {
    match ctx.func_stats(f) {
        Ok((r, l, s)) => format!("r={r:3} sp={l:2}B sm={s:5}B"),
        Err(_) => "n/a".into(),
    }
}

fn launch_v2(
    ctx: &CudaContext, f: CuFunction, grid: (u32, u32, u32), block: (u32, u32, u32),
    da: u64, dae: u64, db: u64, dbe: u64, dc: u64, m: usize, n: usize, k: usize, gs: f32,
) -> Result<(), String> {
    let (mut mi, mut ni, mut ki, mut gsf) = (m as i32, n as i32, k as i32, gs);
    ctx.launch(f, grid, block, 0, &mut [
        (&da as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
        (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
        (&dc as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
        (&mut ki as *mut i32) as *mut c_void, (&mut gsf as *mut f32) as *mut c_void,
    ])
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "gemm-fp4-sm89-v2")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    println!("SSTC 2.0 V2 (LOP3 + Cooperative Bank-Conflict-Free Decode + Pre-decoded A M=8) | arch={arch}");

    // [1] Compare LOP3 PTX vs V1
    let ptx = dump_ptx(SSTC2_V2_CU, "sstc2_v2.cu", &arch)?;
    if let Some(st) = ptx.find(".visible .entry probe_fp4x4_to_s8x4_lop3(") {
        let rest = &ptx[st..];
        let b = rest.find('{').unwrap(); let e = rest[b+1..].find("\n}").unwrap();
        let ls: Vec<&str> = rest[b+1..b+1+e].lines().map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with(".reg ") && !l.starts_with("ld.") && !l.starts_with("st.") && !l.starts_with("cvta.") && !l.starts_with("mov.") && !l.starts_with("ret;"))
            .collect();
        println!("\n[1] PTX probe_fp4x4_to_s8x4_lop3 ({} core ALU lines vs V1 16 lines):", ls.len());
        for l in ls { println!("      {l}"); }
    }

    let mod_prod = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let mod_v2 = ctx.compile_module(SSTC2_V2_CU, "sstc2_v2.cu", &arch)?;
    let f_flush = ctx.get_fn(mod_v2, "flush_l2_u4")?;
    let f_read = ctx.get_fn(mod_v2, "bench_read_u4")?;
    let f_predec = ctx.get_fn(mod_v2, "predecode_fp4_to_s8")?;
    let f_quant_q8 = ctx.get_fn(mod_prod, "quant_q8_1_f32")?;
    let f_repack_q4k = ctx.get_fn(mod_prod, "repack_q4_k_to_mma")?;
    let f_q4k_sk4 = ctx.get_fn(mod_prod, "gemm_q4_k_m8_mma_sk4")?;
    let f_q4k_sk8 = ctx.get_fn(mod_prod, "gemm_q4_k_m8_mma_sk8")?;
    let f_q4k_batch = ctx.get_fn(mod_prod, "gemm_q4_k_batch_mma")?;

    let k_s8_64   = ctx.get_fn(mod_v2, "v2_mxfp4_s8_64x128")?;
    let k_e4_64   = ctx.get_fn(mod_v2, "v2_mxfp4_e4_64x128")?;
    let k_f16_64  = ctx.get_fn(mod_v2, "v2_mxfp4_f16_64x128")?;
    let k_nvs8_64 = ctx.get_fn(mod_v2, "v2_nvfp4_s8_64x128")?;
    let k_nvf_64  = ctx.get_fn(mod_v2, "v2_nvfp4_f16_64x128")?;
    let k_s8_128  = ctx.get_fn(mod_v2, "v2_mxfp4_s8_128x128")?;
    let k_e4_128  = ctx.get_fn(mod_v2, "v2_mxfp4_e4_128x128")?;
    let k_nvs8_128= ctx.get_fn(mod_v2, "v2_nvfp4_s8_128x128")?;
    let k_nvs8_d  = ctx.get_fn(mod_v2, "v2_nvfp4_k16_s8_128x128_delay")?;
    let k_v3_s8   = ctx.get_fn(mod_v2, "v3_mxfp4_s8_pipe")?;
    let k_v3_e4   = ctx.get_fn(mod_v2, "v3_mxfp4_e4_pipe")?;
    let k_v3_nvs8 = ctx.get_fn(mod_v2, "v3_nvfp4_s8_pipe")?;
    let k_v3_nosc = ctx.get_fn(mod_v2, "v3_abl_noscale")?;
    let k_v3_mma  = ctx.get_fn(mod_v2, "v3_abl_mma_only")?;
    let k_m8_mx   = ctx.get_fn(mod_v2, "v2_mxfp4_k32_m8")?;
    let k_m8_sk4  = ctx.get_fn(mod_v2, "v3_mxfp4_k32_m8_sk4")?;
    let k_m8_nv   = ctx.get_fn(mod_v2, "v2_nvfp4_k16_m8")?;
    let k_m8_mma  = ctx.get_fn(mod_v2, "v2_mxfp4_k32_m8_2t2w_mma")?;

    // Check max dynamic smem? Note static smem > 48 KiB on SM89 needs cudaFuncAttribute? 55.3 KiB static smem!
    // Wait: CUDA allows > 48 KiB ONLY via dynamic smem, static smem cap is 48 KiB! Let's check compile/launch carefully!
    let ev_s = ctx.create_event()?;
    let ev_e = ctx.create_event()?;

    // [2] Correctness check (M=128, N=128, K=256)
    println!("\n[2] V2 Correctness vs CPU FP64 (M=128, N=128, K=256, gs=0.37):");
    {
        let (m, n, k, gs) = (128usize, 128usize, 256usize, 0.37f32);
        let (a, ae32) = gen_fp4_data(m, k, 32, 0x11223344, false);
        let (b, be32) = gen_fp4_data(n, k, 32, 0x55667788, false);
        let (_, ae16) = gen_fp4_data(m, k, 16, 0x99aabbcc, true);
        let (_, be16) = gen_fp4_data(n, k, 16, 0xddeeff00, true);
        let r_mx = cpu_ref_fp64(&a, &ae32, &b, &be32, m, n, k, 32, false, 1.0);
        let r_nv = cpu_ref_fp64(&a, &ae16, &b, &be16, m, n, k, 16, true, gs as f64);
        let da = ctx.alloc(a.len())?; ctx.htod_sync(da, &a)?;
        let db = ctx.alloc(b.len())?; ctx.htod_sync(db, &b)?;
        let da_s8 = ctx.alloc(a.len() * 2)?;
        let mut na = (a.len() / 16) as i32;
        ctx.launch(f_predec, (((a.len()/16) as u32).div_ceil(128), 1, 1), (128, 1, 1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&da_s8 as *const u64) as *mut c_void, (&mut na as *mut i32) as *mut c_void,
        ])?;
        let dae32 = ctx.alloc(ae32.len())?; ctx.htod_sync(dae32, &ae32)?;
        let dbe32 = ctx.alloc(be32.len())?; ctx.htod_sync(dbe32, &be32)?;
        let dae16 = ctx.alloc(ae16.len())?; ctx.htod_sync(dae16, &ae16)?;
        let dbe16 = ctx.alloc(be16.len())?; ctx.htod_sync(dbe16, &be16)?;
        let dc = ctx.alloc(m * n * 4)?;
        let mut hc = vec![0u8; m * n * 4];
        for (tag, kf, g, dae, dbe, gsv, cr) in [
            ("v2 MXFP4 s8   (64x128)",  k_s8_64,    (1, 2, 1), dae32, dbe32, 1.0f32, &r_mx),
            ("v2 MXFP4 e4m3 (64x128)",  k_e4_64,    (1, 2, 1), dae32, dbe32, 1.0f32, &r_mx),
            ("v2 MXFP4 fp16 (64x128)",  k_f16_64,   (1, 2, 1), dae32, dbe32, 1.0f32, &r_mx),
            ("v2 NVFP4 s8   (64x128)",  k_nvs8_64,  (1, 2, 1), dae16, dbe16, gs,     &r_nv),
            ("v2 NVFP4 fp16 (64x128)",  k_nvf_64,   (1, 2, 1), dae16, dbe16, gs,     &r_nv),
            ("v2 MXFP4 s8   (128x128)", k_s8_128,   (1, 1, 1), dae32, dbe32, 1.0f32, &r_mx),
            ("v2 MXFP4 e4m3 (128x128)", k_e4_128,   (1, 1, 1), dae32, dbe32, 1.0f32, &r_mx),
            ("v2 NVFP4 s8   (128x128)", k_nvs8_128, (1, 1, 1), dae16, dbe16, gs,     &r_nv),
            ("v2 NVFP4 s8D  (128x128)", k_nvs8_d,   (1, 1, 1), dae16, dbe16, gs,     &r_nv),
            ("v3 MXFP4 s8P  (128x128)", k_v3_s8,    (1, 1, 1), dae32, dbe32, 1.0f32, &r_mx),
            ("v3 MXFP4 e4P  (128x128)", k_v3_e4,    (1, 1, 1), dae32, dbe32, 1.0f32, &r_mx),
            ("v3 NVFP4 s8P  (128x128)", k_v3_nvs8,  (1, 1, 1), dae16, dbe16, gs,     &r_nv),
        ] {
            ctx.zero_async(dc, m * n * 4)?;
            launch_v2(&ctx, kf, g, (256, 1, 1), da, dae, db, dbe, dc, m, n, k, gsv)?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc, dc)?;
            let (ma, mr) = err_stats(&hc, cr);
            println!("  {tag:26} : max_abs={ma:.3e}  max_rel={mr:.3e}  [{}]", fmt_stats(&ctx, kf));
        }
        // M=8 predec checks
        let r_mx8 = cpu_ref_fp64(&a[..8*(k/2)], &ae32[..8*(k/32)], &b, &be32, 8, n, k, 32, false, 1.0);
        let r_nv8 = cpu_ref_fp64(&a[..8*(k/2)], &ae16[..8*(k/16)], &b, &be16, 8, n, k, 16, true, gs as f64);
        let mut hc8 = vec![0u8; 8 * n * 4];
        {
            let (mut mi, mut ni, mut ki, mut gsf) = (8i32, n as i32, k as i32, gs);
            ctx.zero_async(dc, 8 * n * 4)?;
            ctx.launch(k_m8_mx, ((n as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&da_s8 as *const u64) as *mut c_void, (&dae32 as *const u64) as *mut c_void,
                (&db as *const u64) as *mut c_void, (&dbe32 as *const u64) as *mut c_void,
                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc8, dc)?;
            let (ma, mr) = err_stats(&hc8, &r_mx8);
            println!("  {:26} : max_abs={ma:.3e}  max_rel={mr:.3e}  [{}]", "v2 MXFP4 M=8 dp4a", fmt_stats(&ctx, k_m8_mx));

            ctx.zero_async(dc, 8 * n * 4)?;
            ctx.launch(k_m8_sk4, (n as u32, 1, 1), (128, 1, 1), 0, &mut [
                (&da_s8 as *const u64) as *mut c_void, (&dae32 as *const u64) as *mut c_void,
                (&db as *const u64) as *mut c_void, (&dbe32 as *const u64) as *mut c_void,
                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc8, dc)?;
            let (ma, mr) = err_stats(&hc8, &r_mx8);
            println!("  {:26} : max_abs={ma:.3e}  max_rel={mr:.3e}  [{}]", "v3 MXFP4 M=8 sk4", fmt_stats(&ctx, k_m8_sk4));

            ctx.zero_async(dc, 8 * n * 4)?;
            ctx.launch(k_m8_mma, ((n as u32).div_ceil(32), 1, 1), (128, 1, 1), 0, &mut [
                (&da_s8 as *const u64) as *mut c_void, (&dae32 as *const u64) as *mut c_void,
                (&db as *const u64) as *mut c_void, (&dbe32 as *const u64) as *mut c_void,
                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc8, dc)?;
            let (ma, mr) = err_stats(&hc8, &r_mx8);
            println!("  {:26} : max_abs={ma:.3e}  max_rel={mr:.3e}  [{}]", "v2 MXFP4 M=8 mma2t2w", fmt_stats(&ctx, k_m8_mma));

            ctx.zero_async(dc, 8 * n * 4)?;
            ctx.launch(k_m8_nv, ((n as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&da_s8 as *const u64) as *mut c_void, (&dae16 as *const u64) as *mut c_void,
                (&db as *const u64) as *mut c_void, (&dbe16 as *const u64) as *mut c_void,
                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                (&mut gsf as *mut f32) as *mut c_void,
            ])?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc8, dc)?;
            let (ma, mr) = err_stats(&hc8, &r_nv8);
            println!("  {:26} : max_abs={ma:.3e}  max_rel={mr:.3e}  [{}]", "v2 NVFP4 M=8 dp4a", fmt_stats(&ctx, k_m8_nv));
        }
        ctx.free(da); ctx.free(db); ctx.free(da_s8); ctx.free(dae32); ctx.free(dbe32); ctx.free(dae16); ctx.free(dbe16); ctx.free(dc);
    }

    // [3] Cold-L2 benchmarks: Square (4096x4096) & Spark FFN (9216x2560)
    let flush_u4 = (96usize * 1024 * 1024) / 16;
    let flush_dev = ctx.alloc(flush_u4 * 16)?;
    let dummy_out = ctx.alloc(256)?;
    let flush_l2 = || -> Result<(), String> {
        let mut n_u4 = flush_u4 as i32;
        ctx.launch(f_flush, ((flush_u4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&flush_dev as *const u64) as *mut c_void, (&mut n_u4 as *mut i32) as *mut c_void,
        ])
    };

    for (n, k, ms_list, label) in [
        (4096usize, 4096usize, &[8usize, 256, 512, 1024][..], "Square (N=4096, K=4096)"),
        (9216usize, 2560usize, &[8usize, 512, 1024][..],      "Spark-X2.6 FFN (N=9216, K=2560)"),
    ] {
        println!("\n[3] Cold-L2 V2 — {label}:");
        let max_m = *ms_list.iter().max().unwrap();
        let (a, ae32) = gen_fp4_data(max_m, k, 32, 0x1111, false);
        let (b, be32) = gen_fp4_data(n, k, 32, 0x2222, false);
        let (_, ae16) = gen_fp4_data(max_m, k, 16, 0x3333, true);
        let (_, be16) = gen_fp4_data(n, k, 16, 0x4444, true);
        let da = ctx.alloc(a.len())?; ctx.htod_sync(da, &a)?;
        let db = ctx.alloc(b.len())?; ctx.htod_sync(db, &b)?;
        let da_s8 = ctx.alloc(8 * k)?;
        let mut na8 = ((8 * k / 2) / 16) as i32;
        ctx.launch(f_predec, (((8 * k / 32) as u32).div_ceil(128), 1, 1), (128, 1, 1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&da_s8 as *const u64) as *mut c_void, (&mut na8 as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let dae32 = ctx.alloc(ae32.len())?; ctx.htod_sync(dae32, &ae32)?;
        let dbe32 = ctx.alloc(be32.len())?; ctx.htod_sync(dbe32, &be32)?;
        let dae16 = ctx.alloc(ae16.len())?; ctx.htod_sync(dae16, &ae16)?;
        let dbe16 = ctx.alloc(be16.len())?; ctx.htod_sync(dbe16, &be16)?;
        let dc = ctx.alloc(max_m * n * 4)?;

        let q4k_raw = gen_q4k_raw(n, k, 0x7777);
        let nsb = k / 256; let nb = k / 32; let n_tiles = n / 16;
        let d_raw = ctx.alloc(q4k_raw.len())?; ctx.htod_sync(d_raw, &q4k_raw)?;
        let d_qs = ctx.alloc(n_tiles * nsb * 128 * 16)?;
        let d_hdr = ctx.alloc(n_tiles * nsb * 16 * 16)?;
        {
            let (mut ni, mut ki) = (n as i32, k as i32);
            ctx.launch(f_repack_q4k, (((n_tiles * nsb * 128) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&d_raw as *const u64) as *mut c_void, (&d_qs as *const u64) as *mut c_void,
                (&d_hdr as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
            ])?;
        }
        let d_xf = ctx.alloc(max_m * k * 4)?;
        let x_init: Vec<u8> = (0..(max_m * k)).flat_map(|i| (((i % 17) as f32 - 8.0) * 0.05).to_le_bytes()).collect();
        ctx.htod_sync(d_xf, &x_init)?;
        let d_xq = ctx.alloc(max_m * nb * 40)?;
        {
            let (mut ki, mut mi) = (k as i32, max_m as i32);
            ctx.launch(f_quant_q8, (((max_m * nb) as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&d_xf as *const u64) as *mut c_void, (&d_xq as *const u64) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
        }
        ctx.sync()?; ctx.free(d_raw); ctx.free(d_xf);

        let b32 = (b.len() + be32.len()) as f64;
        let b16 = (b.len() + be16.len()) as f64;
        let bq4 = q4k_raw.len() as f64;
        {
            let mut sum = 0.0f64;
            for r in 0..23 {
                flush_l2()?;
                let mut nu = (b.len() / 16) as i32;
                ctx.record_event(ev_s)?;
                ctx.launch(f_read, (((b.len() / 16) as u32).div_ceil(256 * 4).min(2048), 1, 1), (256, 1, 1), 0, &mut [
                    (&db as *const u64) as *mut c_void, (&dummy_out as *const u64) as *mut c_void, (&mut nu as *mut i32) as *mut c_void,
                ])?;
                ctx.record_event(ev_e)?; ctx.sync()?;
                if r >= 3 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
            }
            let ms = sum / 20.0;
            println!("  DRAM uint4 ceiling ({:.2} MB): {ms:.4} ms | {:5.1} GB/s", b.len() as f64 / 1e6, (b.len() as f64 / 1e9) / (ms / 1e3));
        }

        for &m in ms_list {
            let ops = 2.0 * (m as f64) * (n as f64) * (k as f64);
            let runs = if m >= 512 { 10 } else { 20 };
            println!("\n  --- M = {m} ---");
            if m == 8 {
                for (name, kf, g, bsz) in [
                    ("Q4_K MMA (sk4)", f_q4k_sk4, ((n/16) as u32, 1, 1), (128, 1, 1)),
                    ("Q4_K MMA (sk8)", f_q4k_sk8, ((n/16) as u32, 1, 1), (256, 1, 1)),
                ] {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        let (mut ni, mut ki, mut mi) = (n as i32, k as i32, m as i32);
                        ctx.record_event(ev_s)?;
                        ctx.launch(kf, g, bsz, 0, &mut [
                            (&d_qs as *const u64) as *mut c_void, (&d_hdr as *const u64) as *mut c_void,
                            (&d_xq as *const u64) as *mut c_void, (&dc as *const u64) as *mut c_void,
                            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                        ])?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:28} : {ms:7.4} ms | {:5.1} TOPS | {:5.1} GB/s | [{}]", ops/(ms*1e9), (bq4/1e9)/(ms/1e3), fmt_stats(&ctx, kf));
                }
                for (name, kf, g, dae, dbe, bsz, has_gs) in [
                    ("v2 MXFP4 K32 M=8 (dp4a)",    k_m8_mx,  ((n as u32).div_ceil(4), 1, 1),  dae32, dbe32, b32, false),
                    ("v3 MXFP4 K32 M=8 (sk4)",     k_m8_sk4, (n as u32, 1, 1),                dae32, dbe32, b32, false),
                    ("v2 MXFP4 K32 M=8 (mma2t2w)", k_m8_mma, ((n as u32).div_ceil(32), 1, 1), dae32, dbe32, b32, false),
                    ("v2 NVFP4 K16 M=8 (dp4a)",    k_m8_nv,  ((n as u32).div_ceil(4), 1, 1),  dae16, dbe16, b16, true),
                ] {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        let (mut mi, mut ni, mut ki, mut gsf) = (m as i32, n as i32, k as i32, 0.37f32);
                        ctx.record_event(ev_s)?;
                        if has_gs {
                            ctx.launch(kf, g, (128, 1, 1), 0, &mut [
                                (&da_s8 as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
                                (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
                                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut gsf as *mut f32) as *mut c_void,
                            ])?;
                        } else {
                            ctx.launch(kf, g, (128, 1, 1), 0, &mut [
                                (&da_s8 as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
                                (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
                                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                            ])?;
                        }
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:28} : {ms:7.4} ms | {:5.1} TOPS | {:5.1} GB/s | [{}]", ops/(ms*1e9), (bsz/1e9)/(ms/1e3), fmt_stats(&ctx, kf));
                }
            } else {
                // Q4_K prod baseline
                {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        let (mut ni, mut ki, mut mi) = (n as i32, k as i32, m as i32);
                        ctx.record_event(ev_s)?;
                        ctx.launch(f_q4k_batch, ((m/32) as u32, (n/16) as u32, 1), (128, 1, 1), 0, &mut [
                            (&d_qs as *const u64) as *mut c_void, (&d_hdr as *const u64) as *mut c_void,
                            (&d_xq as *const u64) as *mut c_void, (&dc as *const u64) as *mut c_void,
                            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                        ])?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {:28} : {ms:7.4} ms | {:5.1} TOPS | {:5.1} GB/s | [{}]", "Q4_K MMA (batch prod)", ops/(ms*1e9), (bq4/1e9)/(ms/1e3), fmt_stats(&ctx, f_q4k_batch));
                }
                for (name, kf, g, dae, dbe, bsz) in [
                    ("v2 MXFP4 s8   (64x128)",  k_s8_64,    ((n/128) as u32, (m/64) as u32, 1),  dae32, dbe32, b32),
                    ("v2 MXFP4 e4m3 (64x128)",  k_e4_64,    ((n/128) as u32, (m/64) as u32, 1),  dae32, dbe32, b32),
                    ("v2 MXFP4 fp16 (64x128)",  k_f16_64,   ((n/128) as u32, (m/64) as u32, 1),  dae32, dbe32, b32),
                    ("v2 NVFP4 s8   (64x128)",  k_nvs8_64,  ((n/128) as u32, (m/64) as u32, 1),  dae16, dbe16, b16),
                    ("v2 NVFP4 fp16 (64x128)",  k_nvf_64,   ((n/128) as u32, (m/64) as u32, 1),  dae16, dbe16, b16),
                    ("v2 MXFP4 s8   (128x128)", k_s8_128,   ((n/128) as u32, (m/128) as u32, 1), dae32, dbe32, b32),
                    ("v2 MXFP4 e4m3 (128x128)", k_e4_128,   ((n/128) as u32, (m/128) as u32, 1), dae32, dbe32, b32),
                    ("v2 NVFP4 s8   (128x128)", k_nvs8_128, ((n/128) as u32, (m/128) as u32, 1), dae16, dbe16, b16),
                    ("v2 NVFP4 s8D  (128x128)", k_nvs8_d,   ((n/128) as u32, (m/128) as u32, 1), dae16, dbe16, b16),
                    ("v3 MXFP4 s8P  (128x128)", k_v3_s8,    ((n/128) as u32, (m/128) as u32, 1), dae32, dbe32, b32),
                    ("v3 MXFP4 e4P  (128x128)", k_v3_e4,    ((n/128) as u32, (m/128) as u32, 1), dae32, dbe32, b32),
                    ("v3 NVFP4 s8P  (128x128)", k_v3_nvs8,  ((n/128) as u32, (m/128) as u32, 1), dae16, dbe16, b16),
                    ("[ABL] no-scale (int32)",  k_v3_nosc,  ((n/128) as u32, (m/128) as u32, 1), dae32, dbe32, b32),
                    ("[ABL] mma-only (smem)",   k_v3_mma,   ((n/128) as u32, (m/128) as u32, 1), dae32, dbe32, b32),
                ] {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        ctx.record_event(ev_s)?;
                        launch_v2(&ctx, kf, g, (256, 1, 1), da, dae, db, dbe, dc, m, n, k, 0.37)?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:28} : {ms:7.4} ms | {:5.1} TOPS | {:5.1} GB/s | [{}]", ops/(ms*1e9), (bsz/1e9)/(ms/1e3), fmt_stats(&ctx, kf));
                }
            }
        }
        ctx.free(da); ctx.free(db); ctx.free(da_s8); ctx.free(dae32); ctx.free(dbe32); ctx.free(dae16); ctx.free(dbe16);
        ctx.free(dc); ctx.free(d_qs); ctx.free(d_hdr); ctx.free(d_xq);
    }
    ctx.free(flush_dev); ctx.free(dummy_out);
    Ok(())
}
