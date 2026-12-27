use std::ffi::c_void;
use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gpu_lock::GpuLease;

const E2M1_TABLE: [f32; 16] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0,
    -0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -6.0,
];
const E2M1_S8_X2: [i8; 16] = [
    0, 1, 2, 3, 4, 6, 8, 12,
    0, -1, -2, -3, -4, -6, -8, -12,
];

const QMMA_F16_CU: &str = r#"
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

__device__ __forceinline__ uint32_t fp4x4_to_e4m3x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3C383000u, 0x4C484440u, sel);
    return mag ^ sign80_from_nib4(nib);
}

__device__ __forceinline__ uint32_t fp4x4_to_e5m2x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3E3C3800u, 0x46444240u, sel);
    return mag ^ sign80_from_nib4(nib);
}

// Offline sign-separated s8 decoder (5.62 SASS inst/4-nib post-ptxas!)
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_signsep(uint32_t sel, uint32_t sm) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}

// Expand 4 sign bits in bits [3:0] -> 4 full-byte masks (0xFF/0x00) using PRMT LUT (1 inst!)
__device__ __forceinline__ uint32_t sign_expand4_to_bytes(uint32_t s4) {
    // s4 in 0..15 -> map each bit 0..3 to 0x00 or 0xFF!
    uint32_t sel = ((s4 & 1u) ? 0x00000001u : 0u)
                 | ((s4 & 2u) ? 0x00000010u : 0u)
                 | ((s4 & 4u) ? 0x00000100u : 0u)
                 | ((s4 & 8u) ? 0x00001000u : 0u);
    return __byte_perm(0x0000FF00u, 0u, sel);
}

// Even faster: offline store 32 signs as 1 uint32_t, and per 4-element group read 1 byte index via LUT?
// Direct 16-entry constant table in registers via 2-way select? Or expand 32 bits -> 8 uint32_t masks:
__device__ __forceinline__ uint32_t sign_mask_from_bit4(uint32_t b4) {
    // b4 in 0..15: map bits 0,1,2,3 -> bytes 0,1,2,3 (0xFF or 0x00)
    // Pure ALU: 1 mul + 1 and + 1 sub/or (zero branches!):
    uint32_t m = ((b4 & 1u) | ((b4 & 2u) << 7) | ((b4 & 4u) << 14) | ((b4 & 8u) << 21)) * 0xFFu;
    return m;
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

__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
}

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}

__device__ __forceinline__ void mma_m16n8k32_e5m2_f16(
    uint32_t& d0, uint32_t& d1,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f16.e5m2.e5m2.f16 "
        "{%0, %1}, {%2, %3, %4, %5}, {%6, %7}, {%8, %9};\n"
        : "=r"(d0), "=r"(d1)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0u), "r"(0u)
    );
}

__device__ __forceinline__ void mma_m16n8k32_e4m3_f16(
    uint32_t& d0, uint32_t& d1,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f16.e4m3.e4m3.f16 "
        "{%0, %1}, {%2, %3, %4, %5}, {%6, %7}, {%8, %9};\n"
        : "=r"(d0), "=r"(d1)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0u), "r"(0u)
    );
}

__device__ __forceinline__ void mma_m16n8k32_e4m3_e5m2_f16(
    uint32_t& d0, uint32_t& d1,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f16.e4m3.e5m2.f16 "
        "{%0, %1}, {%2, %3, %4, %5}, {%6, %7}, {%8, %9};\n"
        : "=r"(d0), "=r"(d1)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0u), "r"(0u)
    );
}

__device__ __forceinline__ void mma_m16n8k32_e4m3_f32(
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

extern "C" __global__ void test_e5m2_dec(uint8_t* out_e5) {
    if (threadIdx.x != 0 || blockIdx.x != 0) return;
    for (int g = 0; g < 4; ++g) {
        uint32_t nib = (uint32_t)(g*4) | ((uint32_t)(g*4+1)<<4) | ((uint32_t)(g*4+2)<<8) | ((uint32_t)(g*4+3)<<12);
        uint32_t e = fp4x4_to_e5m2x4(nib);
        for (int b = 0; b < 4; ++b) out_e5[g*4+b] = (uint8_t)((e >> (b*8)) & 0xFFu);
    }
}

extern "C" __global__ void flush_l2_u4(uint4* __restrict__ buf, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n_u4) buf[i] = make_uint4(i, i ^ 1, i ^ 2, i ^ 3);
}

// Steady-state peak confirmation for QMMA.16832.F16 vs F32 vs IMMA.S8
template<int KMODE>
__device__ __forceinline__ void peak_qmma_impl(float* out, int iters) {
    uint32_t t = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0=t^0x1357u, a1=t^0x2468u, a2=t^0x3579u, a3=t^0x468au, b0=t^0x0532u, b1=t^0x0641u;
    uint32_t acc2[8][2] = {};
    uint32_t acc4[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            if constexpr (KMODE == 0) {
                asm volatile("mma.sync.aligned.m16n8k32.row.col.f16.e5m2.e5m2.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7},{%0,%1};"
                    : "+r"(acc2[k][0]),"+r"(acc2[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));
            } else if constexpr (KMODE == 1) {
                asm volatile("mma.sync.aligned.m16n8k32.row.col.f16.e4m3.e4m3.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7},{%0,%1};"
                    : "+r"(acc2[k][0]),"+r"(acc2[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));
            } else if constexpr (KMODE == 2) {
                asm volatile("mma.sync.aligned.m16n8k32.row.col.f16.e4m3.e5m2.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7},{%0,%1};"
                    : "+r"(acc2[k][0]),"+r"(acc2[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));
            } else if constexpr (KMODE == 3) {
                asm volatile("mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};"
                    : "+r"(acc4[k][0]),"+r"(acc4[k][1]),"+r"(acc4[k][2]),"+r"(acc4[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));
            } else {
                asm volatile("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};"
                    : "+r"(acc4[k][0]),"+r"(acc4[k][1]),"+r"(acc4[k][2]),"+r"(acc4[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));
            }
        }
        a0 ^= (KMODE <= 2) ? (acc2[0][0] & 1u) : (acc4[0][0] & 1u);
    }
    uint32_t s = 0;
    for (int k = 0; k < 8; ++k) s ^= (KMODE <= 2) ? (acc2[k][0] ^ acc2[k][1]) : (acc4[k][0] ^ acc4[k][1] ^ acc4[k][2] ^ acc4[k][3]);
    if (t == 0) out[0] = (float)s;
}
extern "C" __global__ __launch_bounds__(256) void pk_e5m2_f16(float* o, int it) { peak_qmma_impl<0>(o, it); }
extern "C" __global__ __launch_bounds__(256) void pk_e4m3_f16(float* o, int it) { peak_qmma_impl<1>(o, it); }
extern "C" __global__ __launch_bounds__(256) void pk_mix_f16(float* o, int it)  { peak_qmma_impl<2>(o, it); }
extern "C" __global__ __launch_bounds__(256) void pk_e4m3_f32(float* o, int it) { peak_qmma_impl<3>(o, it); }
extern "C" __global__ __launch_bounds__(256) void pk_s8_s32(float* o, int it)   { peak_qmma_impl<4>(o, it); }

// =========================================================================
// Unthrottled SM89 MXFP4 -> E5M2/E4M3 -> QMMA.16832.F16 GEMM!
//   MODE:
//     0 = e5m2.e5m2.f16  -> FP32 scale acc (zero FP16 cross-block overflow!)
//     1 = e4m3.e4m3.f16  -> FP32 scale acc
//     2 = e4m3.e5m2.f16  -> FP32 scale acc
//     3 = e4m3.e4m3.f32  -> FP32 scale acc (throttled baseline)
//     4 = s8.s8.s32      -> FP32 scale acc (INT8 baseline)
//     5 = e5m2.e5m2.f16  -> pure FP16-domain scale? Wait: keep f32 scale for exact dynamic range!
// =========================================================================
template<int MODE, int BM, int BN>
__device__ __forceinline__ void gemm_qmma_f16_bk64(
    const uint4*   __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4*   __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int ROW_U32 = 20;
    constexpr int N_WARPS_M = 2, N_WARPS_N = 4, THREADS = 256;
    constexpr int WM = (BM / N_WARPS_M) / 16; // 2 (64) or 4 (128)
    constexpr int WN = (BN / N_WARPS_N) / 8;  // 4 (128)
    const int k_u4 = K >> 5;
    const int k_stages = K >> 6;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid / N_WARPS_N;
    const int wx = wid % N_WARPS_N;
    const int gid = lane >> 2;
    const int t = lane & 3;

    __shared__ __align__(16) uint32_t smA[2][BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[2][BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smSA[2][BM][2];
    __shared__ __align__(8)  uint8_t  smSB[2][BN][2];

    float acc[WM][WN][4];
    #pragma unroll
    for (int i = 0; i < WM; ++i)
        #pragma unroll
        for (int j = 0; j < WN; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r) acc[i][j][r] = 0.0f;

    auto decode_a = [&](uint4 v, uint4& o0, uint4& o1) {
        if constexpr (MODE == 0) {
            o0.x=fp4x4_to_e5m2x4(v.x&0xFFFFu); o0.y=fp4x4_to_e5m2x4(v.x>>16);
            o0.z=fp4x4_to_e5m2x4(v.y&0xFFFFu); o0.w=fp4x4_to_e5m2x4(v.y>>16);
            o1.x=fp4x4_to_e5m2x4(v.z&0xFFFFu); o1.y=fp4x4_to_e5m2x4(v.z>>16);
            o1.z=fp4x4_to_e5m2x4(v.w&0xFFFFu); o1.w=fp4x4_to_e5m2x4(v.w>>16);
        } else if constexpr (MODE == 4) {
            o0.x=fp4x4_to_s8x4_lop3(v.x&0xFFFFu); o0.y=fp4x4_to_s8x4_lop3(v.x>>16);
            o0.z=fp4x4_to_s8x4_lop3(v.y&0xFFFFu); o0.w=fp4x4_to_s8x4_lop3(v.y>>16);
            o1.x=fp4x4_to_s8x4_lop3(v.z&0xFFFFu); o1.y=fp4x4_to_s8x4_lop3(v.z>>16);
            o1.z=fp4x4_to_s8x4_lop3(v.w&0xFFFFu); o1.w=fp4x4_to_s8x4_lop3(v.w>>16);
        } else {
            o0.x=fp4x4_to_e4m3x4(v.x&0xFFFFu); o0.y=fp4x4_to_e4m3x4(v.x>>16);
            o0.z=fp4x4_to_e4m3x4(v.y&0xFFFFu); o0.w=fp4x4_to_e4m3x4(v.y>>16);
            o1.x=fp4x4_to_e4m3x4(v.z&0xFFFFu); o1.y=fp4x4_to_e4m3x4(v.z>>16);
            o1.z=fp4x4_to_e4m3x4(v.w&0xFFFFu); o1.w=fp4x4_to_e4m3x4(v.w>>16);
        }
    };
    auto decode_b = [&](uint4 v, uint4& o0, uint4& o1) {
        if constexpr (MODE == 0 || MODE == 2) {
            o0.x=fp4x4_to_e5m2x4(v.x&0xFFFFu); o0.y=fp4x4_to_e5m2x4(v.x>>16);
            o0.z=fp4x4_to_e5m2x4(v.y&0xFFFFu); o0.w=fp4x4_to_e5m2x4(v.y>>16);
            o1.x=fp4x4_to_e5m2x4(v.z&0xFFFFu); o1.y=fp4x4_to_e5m2x4(v.z>>16);
            o1.z=fp4x4_to_e5m2x4(v.w&0xFFFFu); o1.w=fp4x4_to_e5m2x4(v.w>>16);
        } else if constexpr (MODE == 4) {
            o0.x=fp4x4_to_s8x4_lop3(v.x&0xFFFFu); o0.y=fp4x4_to_s8x4_lop3(v.x>>16);
            o0.z=fp4x4_to_s8x4_lop3(v.y&0xFFFFu); o0.w=fp4x4_to_s8x4_lop3(v.y>>16);
            o1.x=fp4x4_to_s8x4_lop3(v.z&0xFFFFu); o1.y=fp4x4_to_s8x4_lop3(v.z>>16);
            o1.z=fp4x4_to_s8x4_lop3(v.w&0xFFFFu); o1.w=fp4x4_to_s8x4_lop3(v.w>>16);
        } else {
            o0.x=fp4x4_to_e4m3x4(v.x&0xFFFFu); o0.y=fp4x4_to_e4m3x4(v.x>>16);
            o0.z=fp4x4_to_e4m3x4(v.y&0xFFFFu); o0.w=fp4x4_to_e4m3x4(v.y>>16);
            o1.x=fp4x4_to_e4m3x4(v.z&0xFFFFu); o1.y=fp4x4_to_e4m3x4(v.z>>16);
            o1.z=fp4x4_to_e4m3x4(v.w&0xFFFFu); o1.w=fp4x4_to_e4m3x4(v.w>>16);
        }
    };

    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1;
        int kb0 = st * 2;
        #pragma unroll
        for (int idx = tid; idx < BM * 2; idx += THREADS) {
            int r = idx >> 1, c = idx & 1;
            uint4 o0, o1; decode_a(__ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]), o0, o1);
            uint4* dst = (uint4*)&smA[cur][r][c * 8]; dst[0] = o0; dst[1] = o1;
        }
        #pragma unroll
        for (int idx = tid; idx < BN * 2; idx += THREADS) {
            int r = idx >> 1, c = idx & 1;
            uint4 o0, o1; decode_b(__ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]), o0, o1);
            uint4* dst = (uint4*)&smB[cur][r][c * 8]; dst[0] = o0; dst[1] = o1;
        }
        if (tid < BM) *(uint16_t*)(&smSA[cur][tid][0]) = *(const uint16_t*)(&A_exp[(size_t)(m0 + tid) * k_u4 + kb0]);
        if (tid < BN) *(uint16_t*)(&smSB[cur][tid][0]) = *(const uint16_t*)(&B_exp[(size_t)(n0 + tid) * k_u4 + kb0]);
        __syncthreads();

        #pragma unroll
        for (int kb = 0; kb < 2; ++kb) {
            uint32_t af[WM][4], bf[WN][2];
            int ea[WM][2], eb_bc[WN][2];
            int bias = (MODE == 4) ? 129 : 127;
            #pragma unroll
            for (int i = 0; i < WM; ++i) {
                int ar0 = wy * (WM * 16) + i * 16 + gid;
                int base = kb * 8 + t;
                af[i][0] = smA[cur][ar0][base];     af[i][1] = smA[cur][ar0 + 8][base];
                af[i][2] = smA[cur][ar0][base + 4]; af[i][3] = smA[cur][ar0 + 8][base + 4];
                ea[i][0] = (int)smSA[cur][ar0][kb] - bias;
                ea[i][1] = (int)smSA[cur][ar0 + 8][kb] - bias;
            }
            #pragma unroll
            for (int j = 0; j < WN; ++j) {
                int br = wx * (WN * 8) + j * 8 + gid;
                int base = kb * 8 + t;
                bf[j][0] = smB[cur][br][base]; bf[j][1] = smB[cur][br][base + 4];
                int eb = (int)smSB[cur][br][kb];
                eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
            }
            #pragma unroll
            for (int i = 0; i < WM; ++i) {
                if constexpr (MODE <= 2) {
                    uint32_t d0[WN], d1[WN];
                    #pragma unroll
                    for (int j = 0; j < WN; ++j) {
                        if constexpr (MODE == 0) mma_m16n8k32_e5m2_f16(d0[j], d1[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                        else if constexpr (MODE == 1) mma_m16n8k32_e4m3_f16(d0[j], d1[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                        else mma_m16n8k32_e4m3_e5m2_f16(d0[j], d1[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                    }
                    #pragma unroll
                    for (int j = 0; j < WN; ++j) {
                        acc[i][j][0] = fmaf(fp16_to_f32((uint16_t)(d0[j] & 0xFFFFu)), pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                        acc[i][j][1] = fmaf(fp16_to_f32((uint16_t)(d0[j] >> 16)),      pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                        acc[i][j][2] = fmaf(fp16_to_f32((uint16_t)(d1[j] & 0xFFFFu)), pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                        acc[i][j][3] = fmaf(fp16_to_f32((uint16_t)(d1[j] >> 16)),      pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                    }
                } else if constexpr (MODE == 3) {
                    float c0[WN], c1[WN], c2[WN], c3[WN];
                    #pragma unroll
                    for (int j = 0; j < WN; ++j)
                        mma_m16n8k32_e4m3_f32(c0[j], c1[j], c2[j], c3[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                    #pragma unroll
                    for (int j = 0; j < WN; ++j) {
                        acc[i][j][0] = fmaf(c0[j], pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                        acc[i][j][1] = fmaf(c1[j], pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                        acc[i][j][2] = fmaf(c2[j], pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                        acc[i][j][3] = fmaf(c3[j], pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                    }
                } else {
                    int32_t c0[WN], c1[WN], c2[WN], c3[WN];
                    #pragma unroll
                    for (int j = 0; j < WN; ++j)
                        mma_m16n8k32_s8(c0[j], c1[j], c2[j], c3[j], af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                    #pragma unroll
                    for (int j = 0; j < WN; ++j) {
                        acc[i][j][0] = fmaf((float)c0[j], pow2_exp_f32(ea[i][0] + eb_bc[j][0]), acc[i][j][0]);
                        acc[i][j][1] = fmaf((float)c1[j], pow2_exp_f32(ea[i][0] + eb_bc[j][1]), acc[i][j][1]);
                        acc[i][j][2] = fmaf((float)c2[j], pow2_exp_f32(ea[i][1] + eb_bc[j][0]), acc[i][j][2]);
                        acc[i][j][3] = fmaf((float)c3[j], pow2_exp_f32(ea[i][1] + eb_bc[j][1]), acc[i][j][3]);
                    }
                }
            }
        }
        if (st + 1 < k_stages && (st & 1) == 1) __syncthreads();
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

#define DEF_Q(NAME, MODE, BM, BN) \
extern "C" __global__ __launch_bounds__(256) void NAME( \
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K \
) { gemm_qmma_f16_bk64<MODE, BM, BN>(A, Ae, B, Be, C, M, N, K); }

DEF_Q(q_e5m2_f16_64,  0, 64, 128)
DEF_Q(q_e4m3_f16_64,  1, 64, 128)
DEF_Q(q_mix_f16_64,   2, 64, 128)
DEF_Q(q_e4m3_f32_64,  3, 64, 128)
DEF_Q(q_s8_s32_64,    4, 64, 128)
DEF_Q(q_e5m2_f16_128, 0, 128, 128)
DEF_Q(q_e4m3_f16_128, 1, 128, 128)
DEF_Q(q_mix_f16_128,  2, 128, 128)
DEF_Q(q_e4m3_f32_128, 3, 128, 128)
DEF_Q(q_s8_s32_128,   4, 128, 128)

// =========================================================================
// M=8 Sign-Separated FP4-s8 (5.62 SASS inst/4-nib!) vs packed dp4a!
// Offline layout: B_mag [N, K/32] uint4 (low 3 bits of each nibble = mag),
//                 B_sgn [N, K/32] uint32_t (32 sign bits packed -> 4B per block).
// Wait: to keep ZERO extra DRAM bytes (strictly 4 bits/weight = 16B per 32 elems!),
// pack 32 signs (4B) + 32 x 3-bit mags (12B) = 16B! Here we test mag(12B)+sgn(4B) = 16B!
// Actually for cleanest M=8 test with ZERO bit-straddling overhead across uint32:
// test 4-bit-nibble packed mag (0..7) + separate 32-bit sign plane (4.5 bpw = Q4_K exact size!),
// AND compare exact DRAM bytes = 16B+4B = 20B? No, Q4_K is 144B/256 = 18B/32 elems!
// So 16B(mag+exp) + 4B = 20B (5.0 bpw) vs packing 32 mags into 12B (3-bit) + 4B signs = 16B (4.0 bpw exact!).
// Let's implement TRUE 4.0 bpw (12B mag + 4B signs = 16B exact per 32 weights)!
// =========================================================================
__device__ __forceinline__ uint32_t unpack_3b_to_sel4(uint32_t packed12_at_bit) {
    // 4 x 3-bit magnitudes in bits [11:0] -> 4 x 4-bit PRMT selectors in bits [15:0]
    return (packed12_at_bit & 0x7u)
         | ((packed12_at_bit & 0x38u) << 1)
         | ((packed12_at_bit & 0x1C0u) << 2)
         | ((packed12_at_bit & 0xE00u) << 3);
}

extern "C" __global__ __launch_bounds__(128) void m8_signsep_4bpw_dp4a(
    const uint4* __restrict__ A_s8, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_sep, const uint8_t* __restrict__ B_exp, // 16B = {m0, m1, m2, signs}
    float* __restrict__ C, int M, int N, int K
) {
    const int k_blks = K >> 5;
    const int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5;
    const int lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc[8] = {};
    const uint4* b_row = B_sep + (size_t)wid * k_blks;
    const uint8_t* b_erow = B_exp + (size_t)wid * k_blks;
    for (int kb = lane; kb < k_blks; kb += 32) {
        uint4 wv = __ldg(b_row + kb);
        int eb = (int)__ldg(b_erow + kb) - 129;
        uint32_t sgn = wv.w;
        // Extract 8 x 12-bit mag groups from {wv.x, wv.y, wv.z} (96 bits = 32 x 3 bits)
        uint32_t m12[8] = {
            wv.x & 0xFFFu,
            (wv.x >> 12) & 0xFFFu,
            ((wv.x >> 24) | (wv.y << 8)) & 0xFFFu,
            (wv.y >> 4) & 0xFFFu,
            (wv.y >> 16) & 0xFFFu,
            ((wv.y >> 28) | (wv.z << 4)) & 0xFFFu,
            (wv.z >> 8) & 0xFFFu,
            (wv.z >> 20) & 0xFFFu,
        };
        uint32_t ws[8];
        #pragma unroll
        for (int u = 0; u < 8; ++u) {
            uint32_t sel = unpack_3b_to_sel4(m12[u]);
            uint32_t sm = sign_mask_from_bit4((sgn >> (u * 4)) & 0xFu);
            ws[u] = fp4x4_to_s8x4_signsep(sel, sm);
        }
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
    uint4 v = in_fp4[i];
    out_s8[i*2+0] = make_uint4(fp4x4_to_s8x4_lop3(v.x&0xFFFFu), fp4x4_to_s8x4_lop3(v.x>>16),
                              fp4x4_to_s8x4_lop3(v.y&0xFFFFu), fp4x4_to_s8x4_lop3(v.y>>16));
    out_s8[i*2+1] = make_uint4(fp4x4_to_s8x4_lop3(v.z&0xFFFFu), fp4x4_to_s8x4_lop3(v.z>>16),
                              fp4x4_to_s8x4_lop3(v.w&0xFFFFu), fp4x4_to_s8x4_lop3(v.w>>16));
}

// Pure packed E5M2 M=8? Wait: compare packed s8 M=8 right alongside signsep 4.0bpw M=8!
extern "C" __global__ __launch_bounds__(128) void m8_packed_s8_dp4a(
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
    for (int kb = lane; kb < k_blks; kb += 32) {
        uint4 wv = __ldg(b_row + kb);
        int eb = (int)__ldg(b_erow + kb) - 129;
        uint32_t ws[8] = {
            fp4x4_to_s8x4_lop3(wv.x&0xFFFFu), fp4x4_to_s8x4_lop3(wv.x>>16),
            fp4x4_to_s8x4_lop3(wv.y&0xFFFFu), fp4x4_to_s8x4_lop3(wv.y>>16),
            fp4x4_to_s8x4_lop3(wv.z&0xFFFFu), fp4x4_to_s8x4_lop3(wv.z>>16),
            fp4x4_to_s8x4_lop3(wv.w&0xFFFFu), fp4x4_to_s8x4_lop3(wv.w>>16),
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
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = acc[m];
        for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
        if (lane == 0) C[(size_t)m * N + wid] = v;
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

fn gen_fp4(rows: usize, cols: usize, seed_init: u64, stress_max: bool) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut seed = seed_init;
    let mut next = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); seed };
    let n_blks = rows * (cols / 32);
    let mut fp4 = vec![0u8; rows * (cols / 2)];
    let mut sep = vec![0u8; n_blks * 16];
    let mut exp = vec![0u8; n_blks];
    for r in 0..rows {
        for blk in 0..(cols / 32) {
            let mut m_bits = 0u128;
            let mut s_bits = 0u32;
            for i in 0..32 {
                let nib = if stress_max {
                    if (next() & 1) == 0 { 7u8 } else { 15u8 } // ±6.0 worst case!
                } else {
                    (next() & 0xF) as u8
                };
                let byte_i = (r * (cols / 2)) + blk * 16 + i / 2;
                if i % 2 == 0 { fp4[byte_i] = nib; } else { fp4[byte_i] |= nib << 4; }
                m_bits |= ((nib & 7) as u128) << (i * 3);
                s_bits |= (((nib >> 3) & 1) as u32) << i;
            }
            let base = (r * (cols / 32) + blk) * 16;
            let m0 = (m_bits & 0xFFFF_FFFF) as u32;
            let m1 = ((m_bits >> 32) & 0xFFFF_FFFF) as u32;
            let m2 = ((m_bits >> 64) & 0xFFFF_FFFF) as u32;
            sep[base..base+4].copy_from_slice(&m0.to_le_bytes());
            sep[base+4..base+8].copy_from_slice(&m1.to_le_bytes());
            sep[base+8..base+12].copy_from_slice(&m2.to_le_bytes());
            sep[base+12..base+16].copy_from_slice(&s_bits.to_le_bytes());
            exp[r * (cols / 32) + blk] = 123u8 + ((next() % 9) as u8);
        }
    }
    (fp4, sep, exp)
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

fn err_stats(got: &[u8], cref: &[f64]) -> (f64, f64) {
    let (mut ma, mut mr) = (0.0f64, 0.0f64);
    for (i, &rv) in cref.iter().enumerate() {
        let g = f32::from_le_bytes(got[i*4..i*4+4].try_into().unwrap()) as f64;
        let ae = (g - rv).abs();
        let re = ae / rv.abs().max(1e-6);
        if ae > ma { ma = ae; }
        if re > mr { mr = re; }
    }
    (ma, mr)
}

fn launch_q(ctx: &CudaContext, f: CuFunction, g: (u32, u32, u32), b: (u32, u32, u32), da: u64, dae: u64, db: u64, dbe: u64, dc: u64, m: usize, n: usize, k: usize) -> Result<(), String> {
    let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
    ctx.launch(f, g, b, 0, &mut [
        (&da as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
        (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
        (&dc as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
    ])
}

fn fmt_st(ctx: &CudaContext, f: CuFunction) -> String {
    match ctx.func_stats(f) { Ok((r, l, s)) => format!("r={r:3} sp={l:2}B sm={s:5}B"), Err(_) => "n/a".into() }
}

fn main() -> Result<(), String> {
    let _gl = GpuLease::acquire(0, "bench-qmma-f16-sm89")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m = ctx.compile_module(QMMA_F16_CU, "qmma_f16.cu", &arch)?;
    let f_e5dec = ctx.get_fn(m, "test_e5m2_dec")?;
    let f_flush = ctx.get_fn(m, "flush_l2_u4")?;
    let f_predec = ctx.get_fn(m, "predecode_fp4_to_s8")?;
    let f_m8_sep = ctx.get_fn(m, "m8_signsep_4bpw_dp4a")?;
    let f_m8_pak = ctx.get_fn(m, "m8_packed_s8_dp4a")?;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;

    println!("SM89 Unthrottled QMMA.16832.F16 (FP8->FP16 acc) & Sign-Sep 4.0bpw Benchmark | arch={arch}\n");

    // [1] E5M2 decoder check
    {
        let d = ctx.alloc(16)?;
        ctx.launch(f_e5dec, (1,1,1), (32,1,1), 0, &mut [(&d as *const u64) as *mut c_void])?;
        ctx.sync()?;
        let mut h = [0u8; 16]; ctx.dtoh_sync(&mut h, d)?; ctx.free(d);
        let ok = (0..16).all(|c| (e5m2_to_f64(h[c]) - E2M1_TABLE[c] as f64).abs() == 0.0);
        println!("[1] E2M1 -> E5M2 decoder (1x PRMT + XOR): {}", if ok { "EXACT 16/16 (0 err)" } else { "FAIL" });
    }

    // [2] Steady-state 10-run pure TC confirmation
    println!("\n[2] Steady-State Pure TC Peak (264 CTAs x 256 thr, iters=1024, avg of 10 runs):");
    let d_out = ctx.alloc(256)?;
    for (name, fn_name) in [
        ("QMMA.16832.f16.e5m2.e5m2.f16", "pk_e5m2_f16"),
        ("QMMA.16832.f16.e4m3.e4m3.f16", "pk_e4m3_f16"),
        ("QMMA.16832.f16.e4m3.e5m2.f16", "pk_mix_f16"),
        ("QMMA.16832.f32.e4m3.e4m3.f32", "pk_e4m3_f32"),
        ("IMMA.16832.s32.s8.s8.s32",     "pk_s8_s32"),
    ] {
        let kf = ctx.get_fn(m, fn_name)?;
        let mut it = 1024i32;
        ctx.launch(kf, (264,1,1), (256,1,1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut it as *mut i32) as *mut c_void])?;
        ctx.sync()?;
        ctx.record_event(ev_s)?;
        for _ in 0..10 {
            let mut it2 = 1024i32;
            ctx.launch(kf, (264,1,1), (256,1,1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut it2 as *mut i32) as *mut c_void])?;
        }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
        let tops = (264.0 * 8.0 * 1024.0 * 8.0 * 2.0 * 16.0 * 8.0 * 32.0) / (ms * 1e9);
        println!("  {name:32}: {ms:6.3} ms | {tops:6.1} TOPS/TF | [{}]", fmt_st(&ctx, kf));
    }
    ctx.free(d_out);

    // [3] Accuracy: random + worst-case ±6.0 stress test!
    println!("\n[3] Numerical Accuracy vs CPU FP64 (M=128, N=128, K=256):");
    for (label, stress) in [("Random E2M1", false), ("Stress ±6.0 (max |P32|=1152)", true)] {
        let (mm, nn, kk) = (128usize, 128usize, 256usize);
        let (a, _, ae) = gen_fp4(mm, kk, 0x11223344, stress);
        let (b, bsep, be) = gen_fp4(nn, kk, 0x55667788, stress);
        let cref = cpu_ref(&a, &ae, &b, &be, mm, nn, kk);
        let da = ctx.alloc(a.len())?; ctx.htod_sync(da, &a)?;
        let db = ctx.alloc(b.len())?; ctx.htod_sync(db, &b)?;
        let dbs = ctx.alloc(bsep.len())?; ctx.htod_sync(dbs, &bsep)?;
        let dae = ctx.alloc(ae.len())?; ctx.htod_sync(dae, &ae)?;
        let dbe = ctx.alloc(be.len())?; ctx.htod_sync(dbe, &be)?;
        let dc = ctx.alloc(mm * nn * 4)?;
        let mut hc = vec![0u8; mm * nn * 4];
        println!("  [{label}]");
        for (tag, fn_name) in [
            ("e5m2.f16 (128x128)", "q_e5m2_f16_128"),
            ("e4m3.f16 (128x128)", "q_e4m3_f16_128"),
            ("mix.f16  (128x128)", "q_mix_f16_128"),
            ("e4m3.f32 (128x128)", "q_e4m3_f32_128"),
            ("s8.s32   (128x128)", "q_s8_s32_128"),
        ] {
            let kf = ctx.get_fn(m, fn_name)?;
            ctx.zero_async(dc, mm * nn * 4)?;
            launch_q(&ctx, kf, (1,1,1), (256,1,1), da, dae, db, dbe, dc, mm, nn, kk)?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc, dc)?;
            let (ma, mr) = err_stats(&hc, &cref);
            println!("    {tag:20}: max_abs={ma:.3e}  max_rel={mr:.3e}  [{}]", fmt_st(&ctx, kf));
        }
        if !stress {
            let da_s8 = ctx.alloc(8 * kk)?;
            let mut n8 = ((8 * kk / 2) / 16) as i32;
            ctx.launch(f_predec, (((8 * kk / 32) as u32).div_ceil(128), 1, 1), (128,1,1), 0, &mut [
                (&da as *const u64) as *mut c_void, (&da_s8 as *const u64) as *mut c_void, (&mut n8 as *mut i32) as *mut c_void,
            ])?;
            let r8 = cpu_ref(&a[..8*(kk/2)], &ae[..8*(kk/32)], &b, &be, 8, nn, kk);
            let mut h8 = vec![0u8; 8 * nn * 4];
            let (mut mi, mut ni, mut ki) = (8i32, nn as i32, kk as i32);
            ctx.zero_async(dc, 8 * nn * 4)?;
            ctx.launch(f_m8_sep, ((nn as u32).div_ceil(4), 1, 1), (128,1,1), 0, &mut [
                (&da_s8 as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
                (&dbs as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
                (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?; ctx.dtoh_sync(&mut h8, dc)?;
            let (ma, mr) = err_stats(&h8, &r8);
            println!("    {:20}: max_abs={ma:.3e}  max_rel={mr:.3e}  [{}]", "m8_signsep_4bpw", fmt_st(&ctx, f_m8_sep));
            ctx.free(da_s8);
        }
        ctx.free(da); ctx.free(db); ctx.free(dbs); ctx.free(dae); ctx.free(dbe); ctx.free(dc);
    }

    // [4] Cold-L2 GEMM benchmarks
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
        println!("\n[4] Cold-L2 GEMM — {label}:");
        let max_m = *ms_list.iter().max().unwrap();
        let (a, _, ae) = gen_fp4(max_m, k, 0x1111, false);
        let (b, bsep, be) = gen_fp4(n, k, 0x2222, false);
        let da = ctx.alloc(a.len())?; ctx.htod_sync(da, &a)?;
        let db = ctx.alloc(b.len())?; ctx.htod_sync(db, &b)?;
        let dbs = ctx.alloc(bsep.len())?; ctx.htod_sync(dbs, &bsep)?;
        let dae = ctx.alloc(ae.len())?; ctx.htod_sync(dae, &ae)?;
        let dbe = ctx.alloc(be.len())?; ctx.htod_sync(dbe, &be)?;
        let dc = ctx.alloc(max_m * n * 4)?;
        let da_s8 = ctx.alloc(8 * k)?;
        let mut n8 = ((8 * k / 2) / 16) as i32;
        ctx.launch(f_predec, (((8 * k / 32) as u32).div_ceil(128), 1, 1), (128,1,1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&da_s8 as *const u64) as *mut c_void, (&mut n8 as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let bbytes = (b.len() + be.len()) as f64;

        for &mm in ms_list {
            let ops = 2.0 * (mm as f64) * (n as f64) * (k as f64);
            let runs = if mm >= 512 { 10 } else { 20 };
            println!("  --- M = {mm} ---");
            if mm == 8 {
                for (name, kf, bptr) in [
                    ("m8_packed_s8  (4.0bpw)", f_m8_pak, db),
                    ("m8_signsep_s8 (4.0bpw)", f_m8_sep, dbs),
                ] {
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        let (mut mi, mut ni, mut ki) = (8i32, n as i32, k as i32);
                        ctx.record_event(ev_s)?;
                        ctx.launch(kf, ((n as u32).div_ceil(4), 1, 1), (128,1,1), 0, &mut [
                            (&da_s8 as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
                            (&bptr as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
                            (&dc as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
                        ])?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:24}: {ms:7.4} ms | {:5.1} GB/s | [{}]", (bbytes/1e9)/(ms/1e3), fmt_st(&ctx, kf));
                }
            } else {
                for (name, fn_name, bm) in [
                    ("e5m2.f16 (64x128)",  "q_e5m2_f16_64",  64usize),
                    ("e4m3.f16 (64x128)",  "q_e4m3_f16_64",  64usize),
                    ("mix.f16  (64x128)",  "q_mix_f16_64",   64usize),
                    ("e4m3.f32 (64x128)",  "q_e4m3_f32_64",  64usize),
                    ("s8.s32   (64x128)",  "q_s8_s32_64",    64usize),
                    ("e5m2.f16 (128x128)", "q_e5m2_f16_128", 128usize),
                    ("e4m3.f16 (128x128)", "q_e4m3_f16_128", 128usize),
                    ("mix.f16  (128x128)", "q_mix_f16_128",  128usize),
                    ("e4m3.f32 (128x128)", "q_e4m3_f32_128", 128usize),
                    ("s8.s32   (128x128)", "q_s8_s32_128",   128usize),
                ] {
                    let kf = ctx.get_fn(m, fn_name)?;
                    let mut sum = 0.0f64;
                    for r in 0..(runs+2) {
                        flush_l2()?;
                        ctx.record_event(ev_s)?;
                        launch_q(&ctx, kf, ((n/128) as u32, (mm/bm) as u32, 1), (256,1,1), da, dae, db, dbe, dc, mm, n, k)?;
                        ctx.record_event(ev_e)?; ctx.sync()?;
                        if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                    }
                    let ms = sum / runs as f64;
                    println!("    {name:24}: {ms:7.4} ms | {:5.1} TOPS/TF | {:5.1} GB/s | [{}]", ops/(ms*1e9), (bbytes/1e9)/(ms/1e3), fmt_st(&ctx, kf));
                }
            }
        }
        ctx.free(da); ctx.free(db); ctx.free(dbs); ctx.free(dae); ctx.free(dbe); ctx.free(dc); ctx.free(da_s8);
    }
    ctx.free(flush_dev);
    Ok(())
}
