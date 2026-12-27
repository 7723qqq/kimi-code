use std::ffi::c_void;
use spark_cuda::cuda::CudaContext;
use spark_cuda::gpu_lock::GpuLease;

const E2M1_TABLE: [f32; 16] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0,
    -0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -6.0,
];

const E2M1_S8_X2: [i8; 16] = [
    0, 1, 2, 3, 4, 6, 8, 12,
    0, -1, -2, -3, -4, -6, -8, -12,
];

const FP4_SM89_CU: &str = r#"
typedef unsigned int uint32_t;
typedef unsigned short uint16_t;
typedef unsigned char uint8_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

__device__ __forceinline__ uint32_t sign80_from_nib4(uint32_t nib) {
    uint32_t t0 = ((nib & 0x0088u) * 0x00000110u) & 0x00008080u;
    uint32_t t1 = ((nib & 0x8800u) * 0x00011000u) & 0x80800000u;
    return t0 | t1;
}

__device__ __forceinline__ uint32_t fp4x4_to_s8x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    uint32_t sm  = (s80 - (s80 >> 7)) | s80;
    return (neg & sm) | (pos & ~sm);
}

__device__ __forceinline__ uint32_t fp4x4_to_e4m3x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3C383000u, 0x4C484440u, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    return mag ^ s80;
}

// Exact E2M1*2 = 2*q_h + q_l, q_h in [-6,6], q_l in {-1,0,1}
__device__ __forceinline__ void fp4x8_to_s4x8_planes(uint32_t p32, uint32_t& qh, uint32_t& ql) {
    uint32_t hi = 0u, lo = 0u;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        uint32_t nib = (p32 >> (i * 4)) & 0xFu;
        uint32_t m = nib & 7u;
        uint32_t s = nib >> 3;
        int h = (m == 7u) ? 6 : (m == 6u ? 4 : (m == 5u ? 3 : (m == 4u ? 2 : ((m >= 2u) ? 1 : 0))));
        int l = (m == 1u || m == 3u) ? 1 : 0;
        if (s) { h = -h; l = -l; }
        hi |= ((uint32_t)(h & 0xFu)) << (i * 4);
        lo |= ((uint32_t)(l & 0xFu)) << (i * 4);
    }
    qh = hi;
    ql = lo;
}

__device__ __forceinline__ uint32_t shl_s8x4_safe(uint32_t v, int sh) {
    // Valid for k in [-12, 12] and sh in [0, 3]: |k << sh| <= 96 <= 127.
    uint32_t mask = (sh == 0) ? 0xFFFFFFFFu : ((sh == 1) ? 0xFEFEFEFEu : ((sh == 2) ? 0xFCFCFCFCu : 0xF8F8F8F8u));
    return (v << sh) & mask;
}

__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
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
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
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
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
          "r"(0.0f), "r"(0.0f), "r"(0.0f), "r"(0.0f)
    );
}

__device__ __forceinline__ void mma_m16n8k64_s4_acc(
    int32_t& d0, int32_t& d1, int32_t& d2, int32_t& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1,
    int32_t c0, int32_t c1, int32_t c2, int32_t c3
) {
    asm volatile(
        "mma.sync.aligned.m16n8k64.row.col.s32.s4.s4.s32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
          "r"(c0), "r"(c1), "r"(c2), "r"(c3)
    );
}

extern "C" __global__ void flush_l2_u4(uint4* __restrict__ buf, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n_u4) buf[i] = make_uint4(i, i ^ 1, i ^ 2, i ^ 3);
}

extern "C" __global__ void bench_read_fp4(const uint4* __restrict__ src, uint32_t* __restrict__ out, int n_u4) {
    uint32_t acc = 0;
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n_u4; i += stride) {
        uint4 v = src[i];
        acc ^= v.x ^ v.y ^ v.z ^ v.w;
    }
    if (acc == 0xdeadbeefu) out[0] = acc;
}

// =========================================================================
// Unit test kernel: verify PRMT+LOP3 s8/e4m3 + s4 split for all 16 codes
// =========================================================================
extern "C" __global__ void test_fp4_decoders(int8_t* out_s8, uint8_t* out_e4m3, int8_t* out_qh, int8_t* out_ql) {
    if (threadIdx.x != 0 || blockIdx.x != 0) return;
    for (int g = 0; g < 4; ++g) {
        uint32_t nib = (uint32_t)(g*4 + 0) | ((uint32_t)(g*4 + 1) << 4)
                     | ((uint32_t)(g*4 + 2) << 8) | ((uint32_t)(g*4 + 3) << 12);
        uint32_t s8 = fp4x4_to_s8x4(nib);
        uint32_t e8 = fp4x4_to_e4m3x4(nib);
        uint32_t qh = 0, ql = 0;
        fp4x8_to_s4x8_planes(nib, qh, ql);
        for (int b = 0; b < 4; ++b) {
            out_s8[g * 4 + b] = (int8_t)((s8 >> (b * 8)) & 0xFFu);
            out_e4m3[g * 4 + b] = (uint8_t)((e8 >> (b * 8)) & 0xFFu);
            int hh = (int)((qh >> (b * 4)) & 0xFu);
            if (hh >= 8) hh -= 16;
            int ll = (int)((ql >> (b * 4)) & 0xFu);
            if (ll >= 8) ll -= 16;
            out_qh[g * 4 + b] = (int8_t)hh;
            out_ql[g * 4 + b] = (int8_t)ll;
        }
    }
}

// =========================================================================
// Shared tile GEMM: BM=64, BN=128, BK_BLK=32 (8 warps = 256 threads)
// Each warp owns 32x32 output = 2x4 m16n8 tiles!
// A: [M, K/2] uint8 packed FP4 (4 nibbles = 2B), SA: [M, K/32] uint8 UE8M0
// B: [N, K/2] uint8 packed FP4 (col-major wrt K), SB: [N, K/32] uint8 UE8M0
// C: [M, N] float
// =========================================================================
template<int MODE>
__device__ __forceinline__ void mxfp4_gemm_b32_impl(
    const uint16_t* __restrict__ A_fp4,
    const uint8_t*  __restrict__ A_exp,
    const uint16_t* __restrict__ B_fp4,
    const uint8_t*  __restrict__ B_exp,
    float* __restrict__ C,
    int M, int N, int K
) {
    // 1 block of K=32 = 8 uint16_t (32 nibbles = 16 bytes) per row
    constexpr int BM = 64, BN = 128;
    constexpr int K_U16 = 8; // 32 FP4 elements = 8 uint16_t
    const int k_blks = K >> 5;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid >> 2; // 0..1 (2 warps along M -> 2*32=64)
    const int wx = wid & 3;  // 0..3 (4 warps along N -> 4*32=128)
    const int gid = lane >> 2; // 0..7
    const int t = lane & 3;    // 0..3

    __shared__ uint16_t smA[BM][K_U16]; // 64*16B = 1 KiB
    __shared__ uint8_t  smSA[BM];       // 64B
    __shared__ uint16_t smB[BN][K_U16]; // 128*16B = 2 KiB
    __shared__ uint8_t  smSB[BN];       // 128B

    float acc[2][4][4];
    #pragma unroll
    for (int i = 0; i < 2; ++i)
        #pragma unroll
        for (int j = 0; j < 4; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r)
                acc[i][j][r] = 0.0f;

    for (int kb = 0; kb < k_blks; ++kb) {
        // 256 threads load A: 64*8=512 uint16_t (2 per thread)
        #pragma unroll
        for (int idx = tid; idx < BM * K_U16; idx += 256) {
            int r = idx >> 3;
            int c = idx & 7;
            smA[r][c] = A_fp4[((size_t)(m0 + r) * k_blks + kb) * K_U16 + c];
        }
        // Load B: 128*8=1024 uint16_t (4 per thread)
        #pragma unroll
        for (int idx = tid; idx < BN * K_U16; idx += 256) {
            int r = idx >> 3;
            int c = idx & 7;
            smB[r][c] = B_fp4[((size_t)(n0 + r) * k_blks + kb) * K_U16 + c];
        }
        if (tid < BM) smSA[tid] = A_exp[(size_t)(m0 + tid) * k_blks + kb];
        if (tid < BN) smSB[tid] = B_exp[(size_t)(n0 + tid) * k_blks + kb];
        __syncthreads();

        uint32_t af[2][4];
        int ea[2][2];
        #pragma unroll
        for (int i = 0; i < 2; ++i) {
            int ar0 = wy * 32 + i * 16 + gid;
            int ar1 = ar0 + 8;
            ea[i][0] = (int)smSA[ar0];
            ea[i][1] = (int)smSA[ar1];
            uint32_t p0 = smA[ar0][t];
            uint32_t p1 = smA[ar1][t];
            uint32_t p2 = smA[ar0][t + 4];
            uint32_t p3 = smA[ar1][t + 4];
            if constexpr (MODE == 0) {
                af[i][0] = fp4x4_to_s8x4(p0);
                af[i][1] = fp4x4_to_s8x4(p1);
                af[i][2] = fp4x4_to_s8x4(p2);
                af[i][3] = fp4x4_to_s8x4(p3);
            } else {
                af[i][0] = fp4x4_to_e4m3x4(p0);
                af[i][1] = fp4x4_to_e4m3x4(p1);
                af[i][2] = fp4x4_to_e4m3x4(p2);
                af[i][3] = fp4x4_to_e4m3x4(p3);
            }
        }

        uint32_t bf[4][2];
        int eb[4];
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int br = wx * 32 + j * 8 + gid;
            eb[j] = (int)smSB[br];
            uint32_t q0 = smB[br][t];
            uint32_t q1 = smB[br][t + 4];
            if constexpr (MODE == 0) {
                bf[j][0] = fp4x4_to_s8x4(q0);
                bf[j][1] = fp4x4_to_s8x4(q1);
            } else {
                bf[j][0] = fp4x4_to_e4m3x4(q0);
                bf[j][1] = fp4x4_to_e4m3x4(q1);
            }
        }

        // Wait: per-row ea and per-col eb! In MMA m16n8:
        // d0,d1 are at row (gid) and cols (2*t, 2*t+1) -> broadcast eb via shfl!
        // d2,d3 are at row (gid+8) and cols (2*t, 2*t+1)!
        int eb_c[4][2];
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            eb_c[j][0] = __shfl_sync(0xffffffffu, eb[j], (2 * t) * 4);
            eb_c[j][1] = __shfl_sync(0xffffffffu, eb[j], (2 * t + 1) * 4);
        }

        #pragma unroll
        for (int i = 0; i < 2; ++i) {
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                if constexpr (MODE == 0) {
                    int32_t c0, c1, c2, c3;
                    mma_m16n8k32_s8(c0, c1, c2, c3, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                    acc[i][j][0] = fmaf((float)c0, pow2_exp_f32(ea[i][0] + eb_c[j][0] - 129), acc[i][j][0]);
                    acc[i][j][1] = fmaf((float)c1, pow2_exp_f32(ea[i][0] + eb_c[j][1] - 129), acc[i][j][1]);
                    acc[i][j][2] = fmaf((float)c2, pow2_exp_f32(ea[i][1] + eb_c[j][0] - 129), acc[i][j][2]);
                    acc[i][j][3] = fmaf((float)c3, pow2_exp_f32(ea[i][1] + eb_c[j][1] - 129), acc[i][j][3]);
                } else {
                    float c0, c1, c2, c3;
                    mma_m16n8k32_e4m3(c0, c1, c2, c3, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                    acc[i][j][0] = fmaf(c0, pow2_exp_f32(ea[i][0] + eb_c[j][0] - 127), acc[i][j][0]);
                    acc[i][j][1] = fmaf(c1, pow2_exp_f32(ea[i][0] + eb_c[j][1] - 127), acc[i][j][1]);
                    acc[i][j][2] = fmaf(c2, pow2_exp_f32(ea[i][1] + eb_c[j][0] - 127), acc[i][j][2]);
                    acc[i][j][3] = fmaf(c3, pow2_exp_f32(ea[i][1] + eb_c[j][1] - 127), acc[i][j][3]);
                }
            }
        }
        __syncthreads();
    }

    #pragma unroll
    for (int i = 0; i < 2; ++i) {
        int r0 = m0 + wy * 32 + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int c0 = n0 + wx * 32 + j * 8 + 2 * t;
            C[(size_t)r0 * N + c0]     = acc[i][j][0];
            C[(size_t)r0 * N + c0 + 1] = acc[i][j][1];
            C[(size_t)r1 * N + c0]     = acc[i][j][2];
            C[(size_t)r1 * N + c0 + 1] = acc[i][j][3];
        }
    }
}

extern "C" __global__ __launch_bounds__(256) void gemm_mxfp4_b32_s8(
    const uint16_t* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint16_t* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) { mxfp4_gemm_b32_impl<0>(A_fp4, A_exp, B_fp4, B_exp, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256) void gemm_mxfp4_b32_e4m3(
    const uint16_t* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint16_t* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) { mxfp4_gemm_b32_impl<1>(A_fp4, A_exp, B_fp4, B_exp, C, M, N, K); }

// =========================================================================
// B=16 MXFP4 Dynamic Shift-Merge Hybrid (|e0 - e1| <= 3 -> 1 full m16n8k32.s8!)
// For |e0 - e1| > 3 -> exact split {a0,a1,0,0} and {0,0,a2,a3} (zero overflow!)
// A_exp, B_exp have shape [M, K/16] and [N, K/16].
// =========================================================================
extern "C" __global__ __launch_bounds__(256) void gemm_mxfp4_b16_s8_dyn(
    const uint16_t* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint16_t* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int BM = 64, BN = 128, K_U16 = 8;
    const int k_blks = K >> 5;
    const int m0 = blockIdx.y * BM;
    const int n0 = blockIdx.x * BN;
    const int tid = threadIdx.x;
    const int wid = tid >> 5;
    const int lane = tid & 31;
    const int wy = wid >> 2;
    const int wx = wid & 3;
    const int gid = lane >> 2;
    const int t = lane & 3;

    __shared__ uint16_t smA[BM][K_U16];
    __shared__ uint8_t  smSA[BM][2];
    __shared__ uint16_t smB[BN][K_U16];
    __shared__ uint8_t  smSB[BN][2];

    float acc[2][4][4];
    #pragma unroll
    for (int i = 0; i < 2; ++i)
        #pragma unroll
        for (int j = 0; j < 4; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r)
                acc[i][j][r] = 0.0f;

    for (int kb = 0; kb < k_blks; ++kb) {
        #pragma unroll
        for (int idx = tid; idx < BM * K_U16; idx += 256) {
            int r = idx >> 3, c = idx & 7;
            smA[r][c] = A_fp4[((size_t)(m0 + r) * k_blks + kb) * K_U16 + c];
        }
        #pragma unroll
        for (int idx = tid; idx < BN * K_U16; idx += 256) {
            int r = idx >> 3, c = idx & 7;
            smB[r][c] = B_fp4[((size_t)(n0 + r) * k_blks + kb) * K_U16 + c];
        }
        if (tid < BM) {
            smSA[tid][0] = A_exp[(size_t)(m0 + tid) * (k_blks * 2) + kb * 2 + 0];
            smSA[tid][1] = A_exp[(size_t)(m0 + tid) * (k_blks * 2) + kb * 2 + 1];
        }
        if (tid < BN) {
            smSB[tid][0] = B_exp[(size_t)(n0 + tid) * (k_blks * 2) + kb * 2 + 0];
            smSB[tid][1] = B_exp[(size_t)(n0 + tid) * (k_blks * 2) + kb * 2 + 1];
        }
        __syncthreads();

        uint32_t af[2][4], af_m[2][4];
        int ea0[2][2], ea1[2][2], ea_base[2][2];
        int warp_can_merge_a = 1;
        #pragma unroll
        for (int i = 0; i < 2; ++i) {
            int ar0 = wy * 32 + i * 16 + gid;
            int ar1 = ar0 + 8;
            int a0e0 = smSA[ar0][0], a0e1 = smSA[ar0][1];
            int a1e0 = smSA[ar1][0], a1e1 = smSA[ar1][1];
            ea0[i][0] = a0e0; ea1[i][0] = a0e1;
            ea0[i][1] = a1e0; ea1[i][1] = a1e1;
            int d0 = a0e0 > a0e1 ? a0e0 - a0e1 : a0e1 - a0e0;
            int d1 = a1e0 > a1e1 ? a1e0 - a1e1 : a1e1 - a1e0;
            if (d0 > 3 || d1 > 3) warp_can_merge_a = 0;
            af[i][0] = fp4x4_to_s8x4(smA[ar0][t]);
            af[i][1] = fp4x4_to_s8x4(smA[ar1][t]);
            af[i][2] = fp4x4_to_s8x4(smA[ar0][t + 4]);
            af[i][3] = fp4x4_to_s8x4(smA[ar1][t + 4]);
            int b0 = a0e0 < a0e1 ? a0e0 : a0e1;
            int b1 = a1e0 < a1e1 ? a1e0 : a1e1;
            ea_base[i][0] = b0;
            ea_base[i][1] = b1;
            if (d0 <= 3) {
                af_m[i][0] = shl_s8x4_safe(af[i][0], a0e0 - b0);
                af_m[i][2] = shl_s8x4_safe(af[i][2], a0e1 - b0);
            } else { af_m[i][0] = af[i][0]; af_m[i][2] = af[i][2]; }
            if (d1 <= 3) {
                af_m[i][1] = shl_s8x4_safe(af[i][1], a1e0 - b1);
                af_m[i][3] = shl_s8x4_safe(af[i][3], a1e1 - b1);
            } else { af_m[i][1] = af[i][1]; af_m[i][3] = af[i][3]; }
        }
        int all_merge_a = __all_sync(0xffffffffu, warp_can_merge_a);

        uint32_t bf[4][2], bf_m[4][2];
        int eb0[4], eb1[4], eb_base[4];
        int warp_can_merge_b = 1;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int br = wx * 32 + j * 8 + gid;
            int e0 = smSB[br][0], e1 = smSB[br][1];
            eb0[j] = e0; eb1[j] = e1;
            int db = e0 > e1 ? e0 - e1 : e1 - e0;
            if (db > 3) warp_can_merge_b = 0;
            bf[j][0] = fp4x4_to_s8x4(smB[br][t]);
            bf[j][1] = fp4x4_to_s8x4(smB[br][t + 4]);
            int bb = e0 < e1 ? e0 : e1;
            eb_base[j] = bb;
            if (db <= 3) {
                bf_m[j][0] = shl_s8x4_safe(bf[j][0], e0 - bb);
                bf_m[j][1] = shl_s8x4_safe(bf[j][1], e1 - bb);
            } else { bf_m[j][0] = bf[j][0]; bf_m[j][1] = bf[j][1]; }
        }
        int all_merge_b = __all_sync(0xffffffffu, warp_can_merge_b);

        if (all_merge_a && all_merge_b) {
            int eb_bc[4][2];
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                eb_bc[j][0] = __shfl_sync(0xffffffffu, eb_base[j], (2 * t) * 4);
                eb_bc[j][1] = __shfl_sync(0xffffffffu, eb_base[j], (2 * t + 1) * 4);
            }
            #pragma unroll
            for (int i = 0; i < 2; ++i)
                #pragma unroll
                for (int j = 0; j < 4; ++j) {
                    int32_t c0, c1, c2, c3;
                    mma_m16n8k32_s8(c0, c1, c2, c3, af_m[i][0], af_m[i][1], af_m[i][2], af_m[i][3], bf_m[j][0], bf_m[j][1]);
                    acc[i][j][0] = fmaf((float)c0, pow2_exp_f32(ea_base[i][0] + eb_bc[j][0] - 129), acc[i][j][0]);
                    acc[i][j][1] = fmaf((float)c1, pow2_exp_f32(ea_base[i][0] + eb_bc[j][1] - 129), acc[i][j][1]);
                    acc[i][j][2] = fmaf((float)c2, pow2_exp_f32(ea_base[i][1] + eb_bc[j][0] - 129), acc[i][j][2]);
                    acc[i][j][3] = fmaf((float)c3, pow2_exp_f32(ea_base[i][1] + eb_bc[j][1] - 129), acc[i][j][3]);
                }
        } else {
            // Exact zero-padded K=16 split fallback (reusing already-loaded af/bf!)
            int eb0_bc[4][2], eb1_bc[4][2];
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                eb0_bc[j][0] = __shfl_sync(0xffffffffu, eb0[j], (2 * t) * 4);
                eb0_bc[j][1] = __shfl_sync(0xffffffffu, eb0[j], (2 * t + 1) * 4);
                eb1_bc[j][0] = __shfl_sync(0xffffffffu, eb1[j], (2 * t) * 4);
                eb1_bc[j][1] = __shfl_sync(0xffffffffu, eb1[j], (2 * t + 1) * 4);
            }
            #pragma unroll
            for (int i = 0; i < 2; ++i)
                #pragma unroll
                for (int j = 0; j < 4; ++j) {
                    int32_t c0, c1, c2, c3, d0, d1, d2, d3;
                    mma_m16n8k32_s8(c0, c1, c2, c3, af[i][0], af[i][1], 0u, 0u, bf[j][0], 0u);
                    mma_m16n8k32_s8(d0, d1, d2, d3, 0u, 0u, af[i][2], af[i][3], 0u, bf[j][1]);
                    acc[i][j][0] = fmaf((float)c0, pow2_exp_f32(ea0[i][0] + eb0_bc[j][0] - 129), acc[i][j][0]);
                    acc[i][j][1] = fmaf((float)c1, pow2_exp_f32(ea0[i][0] + eb0_bc[j][1] - 129), acc[i][j][1]);
                    acc[i][j][2] = fmaf((float)c2, pow2_exp_f32(ea0[i][1] + eb0_bc[j][0] - 129), acc[i][j][2]);
                    acc[i][j][3] = fmaf((float)c3, pow2_exp_f32(ea0[i][1] + eb0_bc[j][1] - 129), acc[i][j][3]);
                    acc[i][j][0] = fmaf((float)d0, pow2_exp_f32(ea1[i][0] + eb1_bc[j][0] - 129), acc[i][j][0]);
                    acc[i][j][1] = fmaf((float)d1, pow2_exp_f32(ea1[i][0] + eb1_bc[j][1] - 129), acc[i][j][1]);
                    acc[i][j][2] = fmaf((float)d2, pow2_exp_f32(ea1[i][1] + eb1_bc[j][0] - 129), acc[i][j][2]);
                    acc[i][j][3] = fmaf((float)d3, pow2_exp_f32(ea1[i][1] + eb1_bc[j][1] - 129), acc[i][j][3]);
                }
        }
        __syncthreads();
    }

    #pragma unroll
    for (int i = 0; i < 2; ++i) {
        int r0 = m0 + wy * 32 + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int c0 = n0 + wx * 32 + j * 8 + 2 * t;
            C[(size_t)r0 * N + c0]     = acc[i][j][0];
            C[(size_t)r0 * N + c0 + 1] = acc[i][j][1];
            C[(size_t)r1 * N + c0]     = acc[i][j][2];
            C[(size_t)r1 * N + c0 + 1] = acc[i][j][3];
        }
    }
}

// =========================================================================
// Pure in-register peak microbenchmarks (isolate Tensor Core + decoder!)
// Each warp executes ITERS * 8 tiles * (1 or 4 MMAs) with dependent outputs
// =========================================================================
extern "C" __global__ __launch_bounds__(256) void peak_m16n8k32_s8_fp4(float* __restrict__ out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t p0 = tid ^ 0x13572468u, p1 = tid ^ 0x24681357u;
    uint32_t q0 = tid ^ 0x05321476u, q1 = tid ^ 0x06417253u;
    uint32_t a0 = fp4x4_to_s8x4(p0), a1 = fp4x4_to_s8x4(p1), a2 = fp4x4_to_s8x4(p0 ^ 0x1111u), a3 = fp4x4_to_s8x4(p1 ^ 0x2222u);
    uint32_t b0 = fp4x4_to_s8x4(q0), b1 = fp4x4_to_s8x4(q1);
    int32_t acc[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            int32_t c0, c1, c2, c3;
            mma_m16n8k32_s8(c0, c1, c2, c3, a0, a1, a2, a3, b0, b1);
            acc[k][0] += c0; acc[k][1] += c1; acc[k][2] += c2; acc[k][3] += c3;
            a0 ^= (uint32_t)(c0 & 1);
        }
    }
    int32_t s = 0;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = (float)s;
}

extern "C" __global__ __launch_bounds__(256) void peak_m16n8k32_s8_with_decode(float* __restrict__ out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t p0 = tid ^ 0x13572468u, p1 = tid ^ 0x24681357u;
    uint32_t q0 = tid ^ 0x05321476u, q1 = tid ^ 0x06417253u;
    float acc[2][4][4] = {};
    for (int it = 0; it < iters; ++it) {
        uint32_t af[2][4], bf[4][2];
        #pragma unroll
        for (int i = 0; i < 2; ++i) {
            uint32_t w = p0 ^ (uint32_t)(it + i);
            af[i][0] = fp4x4_to_s8x4(w);
            af[i][1] = fp4x4_to_s8x4(w ^ p1);
            af[i][2] = fp4x4_to_s8x4(w >> 16);
            af[i][3] = fp4x4_to_s8x4((w ^ p1) >> 16);
        }
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            uint32_t w = q0 ^ (uint32_t)(it + j);
            bf[j][0] = fp4x4_to_s8x4(w);
            bf[j][1] = fp4x4_to_s8x4(w ^ q1);
        }
        float sc = pow2_exp_f32(127 + (it & 3));
        #pragma unroll
        for (int i = 0; i < 2; ++i)
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                int32_t c0, c1, c2, c3;
                mma_m16n8k32_s8(c0, c1, c2, c3, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                acc[i][j][0] = fmaf((float)c0, sc, acc[i][j][0]);
                acc[i][j][1] = fmaf((float)c1, sc, acc[i][j][1]);
                acc[i][j][2] = fmaf((float)c2, sc, acc[i][j][2]);
                acc[i][j][3] = fmaf((float)c3, sc, acc[i][j][3]);
            }
    }
    float s = 0.0f;
    for (int i = 0; i < 2; ++i)
        for (int j = 0; j < 4; ++j)
            s += acc[i][j][0] + acc[i][j][1] + acc[i][j][2] + acc[i][j][3];
    if (tid == 0) out[0] = s;
}

extern "C" __global__ __launch_bounds__(256) void peak_m16n8k32_e4m3_fp4(float* __restrict__ out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0 = fp4x4_to_e4m3x4(tid ^ 0x1357u), a1 = fp4x4_to_e4m3x4(tid ^ 0x2468u);
    uint32_t a2 = fp4x4_to_e4m3x4(tid ^ 0x3579u), a3 = fp4x4_to_e4m3x4(tid ^ 0x468au);
    uint32_t b0 = fp4x4_to_e4m3x4(tid ^ 0x0532u), b1 = fp4x4_to_e4m3x4(tid ^ 0x0641u);
    float acc[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            float c0, c1, c2, c3;
            mma_m16n8k32_e4m3(c0, c1, c2, c3, a0, a1, a2, a3, b0, b1);
            acc[k][0] += c0; acc[k][1] += c1; acc[k][2] += c2; acc[k][3] += c3;
            a0 ^= (uint32_t)((c0 > 1e9f) ? 1 : 0);
        }
    }
    float s = 0.0f;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = s;
}

extern "C" __global__ __launch_bounds__(256) void peak_m16n8k64_s4_raw(float* __restrict__ out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0 = tid ^ 0x13572468u, a1 = tid ^ 0x24681357u, a2 = tid ^ 0x35792468u, a3 = tid ^ 0x468a1357u;
    uint32_t b0 = tid ^ 0x05321476u, b1 = tid ^ 0x06417253u;
    int32_t acc[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            mma_m16n8k64_s4_acc(acc[k][0], acc[k][1], acc[k][2], acc[k][3],
                                a0, a1, a2, a3, b0, b1,
                                acc[k][0], acc[k][1], acc[k][2], acc[k][3]);
            a0 ^= (uint32_t)(acc[k][0] & 1);
        }
    }
    int32_t s = 0;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = (float)s;
}

// =========================================================================
// Cold-L2 M=8 bandwidth-bound verify kernel (MXFP4 B=32, stream B once!)
// 1 warp computes 4 output cols across M=8 rows!
// =========================================================================
extern "C" __global__ __launch_bounds__(128) void gemm_mxfp4_b32_m8(
    const uint32_t* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint32_t* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    // K_U32 = K/8 (4 uint32 per 32-elem block)
    const int k_blks = K >> 5;
    const int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5;
    const int lane = threadIdx.x & 31;
    const int n_row = wid;
    if (n_row >= N) return;

    float acc[8] = {};
    // Each lane owns 1 block per stride of 32 blocks (4 uint32_t = 16 bytes = 1 uint4!)
    const uint4* b_row = (const uint4*)(B_fp4 + (size_t)n_row * (k_blks * 4));
    const uint8_t* b_erow = B_exp + (size_t)n_row * k_blks;
    for (int kb = lane; kb < k_blks; kb += 32) {
        uint4 wv = b_row[kb];
        int eb = (int)b_erow[kb];
        uint32_t ws[8] = {
            fp4x4_to_s8x4(wv.x & 0xFFFFu), fp4x4_to_s8x4(wv.x >> 16),
            fp4x4_to_s8x4(wv.y & 0xFFFFu), fp4x4_to_s8x4(wv.y >> 16),
            fp4x4_to_s8x4(wv.z & 0xFFFFu), fp4x4_to_s8x4(wv.z >> 16),
            fp4x4_to_s8x4(wv.w & 0xFFFFu), fp4x4_to_s8x4(wv.w >> 16),
        };
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 xv = ((const uint4*)(A_fp4 + (size_t)m * (k_blks * 4)))[kb];
            int ea = (int)A_exp[(size_t)m * k_blks + kb];
            int32_t s = 0;
            uint32_t xs[8] = {
                fp4x4_to_s8x4(xv.x & 0xFFFFu), fp4x4_to_s8x4(xv.x >> 16),
                fp4x4_to_s8x4(xv.y & 0xFFFFu), fp4x4_to_s8x4(xv.y >> 16),
                fp4x4_to_s8x4(xv.z & 0xFFFFu), fp4x4_to_s8x4(xv.z >> 16),
                fp4x4_to_s8x4(xv.w & 0xFFFFu), fp4x4_to_s8x4(xv.w >> 16),
            };
            #pragma unroll
            for (int u = 0; u < 8; ++u) {
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[u]), "r"(xs[u]), "r"(s));
            }
            acc[m] = fmaf((float)s, pow2_exp_f32(ea + eb - 129), acc[m]);
        }
    }
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = acc[m];
        for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
        if (lane == 0) C[(size_t)m * N + n_row] = v;
    }
}
"#;

fn gen_mxfp4_matrix(rows: usize, cols: usize, block_size: usize, seed_init: u64, wide_exp: bool) -> (Vec<u8>, Vec<u8>) {
    let mut seed = seed_init;
    let mut next_u64 = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        seed
    };
    let n_bytes = rows * (cols / 2);
    let mut fp4 = vec![0u8; n_bytes];
    for b in &mut fp4 {
        let r = next_u64();
        let n0 = (r & 0xF) as u8;
        let n1 = ((r >> 4) & 0xF) as u8;
        *b = n0 | (n1 << 4);
    }
    let n_blks = rows * (cols / block_size);
    let mut exp = vec![0u8; n_blks];
    for (idx, e) in exp.iter_mut().enumerate() {
        let r = next_u64();
        *e = if wide_exp && (idx % 17 == 3 || idx % 17 == 4) {
            // Inject adversarial Δe > 3 (e.g., 122 vs 130 -> Δe = 8) to exercise exact split fallback!
            if idx % 2 == 0 { 122 } else { 130 }
        } else {
            125 + ((r % 5) as u8) // 125..129 -> Δe <= 4 inside random too
        };
    }
    (fp4, exp)
}

fn cpu_ref_mxfp4(
    a_fp4: &[u8], a_exp: &[u8],
    b_fp4: &[u8], b_exp: &[u8],
    m: usize, n: usize, k: usize, block_size: usize,
) -> Vec<f32> {
    let mut out = vec![0f32; m * n];
    let n_b = k / block_size;
    for r in 0..m {
        for c in 0..n {
            let mut acc = 0.0f64;
            for b in 0..n_b {
                let ea = a_exp[r * n_b + b] as i32 - 127;
                let eb = b_exp[c * n_b + b] as i32 - 127;
                let mut dot = 0i32;
                for i in 0..block_size {
                    let ki = b * block_size + i;
                    let ab = a_fp4[r * (k / 2) + ki / 2];
                    let bb = b_fp4[c * (k / 2) + ki / 2];
                    let an = if ki % 2 == 0 { ab & 0xF } else { ab >> 4 } as usize;
                    let bn = if ki % 2 == 0 { bb & 0xF } else { bb >> 4 } as usize;
                    dot += (E2M1_S8_X2[an] as i32) * (E2M1_S8_X2[bn] as i32);
                }
                acc += (dot as f64) * 2.0f64.powi(ea + eb - 2);
            }
            out[r * n + c] = acc as f32;
        }
    }
    out
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-fp4-sm89")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let (free, total) = ctx.mem_info()?;
    println!("SM89 FP4 Block-Scaled Compute Unit Benchmark | arch={arch} | VRAM free={:.0}/{:.0} MiB", free as f64 / 1048576.0, total as f64 / 1048576.0);

    let module = ctx.compile_module(FP4_SM89_CU, "fp4_sm89.cu", &arch)?;
    let f_test_dec = ctx.get_fn(module, "test_fp4_decoders")?;
    let f_flush = ctx.get_fn(module, "flush_l2_u4")?;
    let f_read = ctx.get_fn(module, "bench_read_fp4")?;
    let f_b32_s8 = ctx.get_fn(module, "gemm_mxfp4_b32_s8")?;
    let f_b32_e4m3 = ctx.get_fn(module, "gemm_mxfp4_b32_e4m3")?;
    let f_b16_dyn = ctx.get_fn(module, "gemm_mxfp4_b16_s8_dyn")?;
    let f_m8 = ctx.get_fn(module, "gemm_mxfp4_b32_m8")?;
    let f_pk_s8 = ctx.get_fn(module, "peak_m16n8k32_s8_fp4")?;
    let f_pk_s8_dec = ctx.get_fn(module, "peak_m16n8k32_s8_with_decode")?;
    let f_pk_e4m3 = ctx.get_fn(module, "peak_m16n8k32_e4m3_fp4")?;
    let f_pk_s4 = ctx.get_fn(module, "peak_m16n8k64_s4_raw")?;

    let ev_s = ctx.create_event()?;
    let ev_e = ctx.create_event()?;

    // 1. Verify register decoders across all 16 E2M1 codes
    {
        let d_s8 = ctx.alloc(16)?;
        let d_e4 = ctx.alloc(16)?;
        let d_qh = ctx.alloc(16)?;
        let d_ql = ctx.alloc(16)?;
        ctx.launch(f_test_dec, (1, 1, 1), (32, 1, 1), 0, &mut [
            (&d_s8 as *const u64) as *mut c_void,
            (&d_e4 as *const u64) as *mut c_void,
            (&d_qh as *const u64) as *mut c_void,
            (&d_ql as *const u64) as *mut c_void,
        ])?;
        ctx.sync()?;
        let mut h_s8 = [0u8; 16];
        let mut h_e4 = [0u8; 16];
        let mut h_qh = [0u8; 16];
        let mut h_ql = [0u8; 16];
        ctx.dtoh_sync(&mut h_s8, d_s8)?;
        ctx.dtoh_sync(&mut h_e4, d_e4)?;
        ctx.dtoh_sync(&mut h_qh, d_qh)?;
        ctx.dtoh_sync(&mut h_ql, d_ql)?;
        let mut ok = true;
        for c in 0..16 {
            let s8 = h_s8[c] as i8;
            let qh = h_qh[c] as i8;
            let ql = h_ql[c] as i8;
            let e_byte = h_e4[c];
            let es = if (e_byte & 0x80) != 0 { -1.0f32 } else { 1.0f32 };
            let ee = ((e_byte >> 3) & 0xF) as i32;
            let em = (e_byte & 7) as f32;
            let e_val = if ee == 0 { es * (em / 8.0) * 2.0f32.powi(-6) } else { es * (1.0 + em / 8.0) * 2.0f32.powi(ee - 7) };
            let expected = E2M1_TABLE[c];
            if s8 != E2M1_S8_X2[c] || 2 * qh + ql != s8 || (e_val - expected).abs() > 0.0 || !(-6..=6).contains(&qh) || !(-1..=1).contains(&ql) {
                println!("DECODER FAIL code={c}: s8={s8} (exp {}), e4m3={e_val} (exp {expected}), qh={qh} ql={ql}", E2M1_S8_X2[c]);
                ok = false;
            }
        }
        println!("[1] Register decoders (PRMT+LOP3 s8 / E4M3 / s4 2-plane): {}", if ok { "EXACT 16/16 (0 err)" } else { "FAIL" });
        ctx.free(d_s8); ctx.free(d_e4); ctx.free(d_qh); ctx.free(d_ql);
    }

    // 2. Bit-exactness verification on B=32 (s8, e4m3) and B=16 (dynamic Δe<=3 merge + adversarial Δe=8 split)
    println!("\n[2] Matrix correctness vs exact CPU FP32 reference:");
    for (tag, bs, wide) in [("MXFP4 B=32", 32usize, false), ("MXFP4 B=16 (mixed Δe<=3 & Δe=8)", 16usize, true)] {
        let (m, n, k) = (64usize, 128usize, 256usize);
        let (a_fp4, a_exp) = gen_mxfp4_matrix(m, k, bs, 0x1122334455667788, wide);
        let (b_fp4, b_exp) = gen_mxfp4_matrix(n, k, bs, 0x99aabbccddeeff00, wide);
        let cref = cpu_ref_mxfp4(&a_fp4, &a_exp, &b_fp4, &b_exp, m, n, k, bs);
        let d_a = ctx.alloc(a_fp4.len())?; ctx.htod_sync(d_a, &a_fp4)?;
        let d_ae = ctx.alloc(a_exp.len())?; ctx.htod_sync(d_ae, &a_exp)?;
        let d_b = ctx.alloc(b_fp4.len())?; ctx.htod_sync(d_b, &b_fp4)?;
        let d_be = ctx.alloc(b_exp.len())?; ctx.htod_sync(d_be, &b_exp)?;
        let d_c = ctx.alloc(m * n * 4)?;
        let kernels: Vec<(&str, _)> = if bs == 32 {
            vec![("s8_mma", f_b32_s8), ("e4m3_mma", f_b32_e4m3)]
        } else {
            vec![("s8_b16_dyn_mma", f_b16_dyn)]
        };
        for (kn, kf) in kernels {
            ctx.zero_async(d_c, m * n * 4)?;
            let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
            ctx.launch(kf, ((n / 128) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
                (&d_a as *const u64) as *mut c_void,
                (&d_ae as *const u64) as *mut c_void,
                (&d_b as *const u64) as *mut c_void,
                (&d_be as *const u64) as *mut c_void,
                (&d_c as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?;
            let mut h_c = vec![0u8; m * n * 4];
            ctx.dtoh_sync(&mut h_c, d_c)?;
            let mut max_err = 0.0f32;
            for i in 0..(m * n) {
                let got = f32::from_le_bytes(h_c[i * 4..i * 4 + 4].try_into().unwrap());
                let e = (got - cref[i]).abs();
                if e > max_err { max_err = e; }
            }
            println!("  {tag:34} {kn:16} -> max_abs_err = {max_err:.8e}");
        }
        if bs == 32 {
            // Also verify M=8 streaming dp4a kernel
            let (m8, n8, k8) = (8usize, 128usize, 256usize);
            let (a8, ae8) = gen_mxfp4_matrix(m8, k8, 32, 0x12345678, false);
            let (b8, be8) = gen_mxfp4_matrix(n8, k8, 32, 0x87654321, false);
            let r8 = cpu_ref_mxfp4(&a8, &ae8, &b8, &be8, m8, n8, k8, 32);
            let da8 = ctx.alloc(a8.len())?; ctx.htod_sync(da8, &a8)?;
            let dae8 = ctx.alloc(ae8.len())?; ctx.htod_sync(dae8, &ae8)?;
            let db8 = ctx.alloc(b8.len())?; ctx.htod_sync(db8, &b8)?;
            let dbe8 = ctx.alloc(be8.len())?; ctx.htod_sync(dbe8, &be8)?;
            let dc8 = ctx.alloc(m8 * n8 * 4)?;
            let (mut mi, mut ni, mut ki) = (m8 as i32, n8 as i32, k8 as i32);
            ctx.launch(f_m8, ((n8 as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&da8 as *const u64) as *mut c_void,
                (&dae8 as *const u64) as *mut c_void,
                (&db8 as *const u64) as *mut c_void,
                (&dbe8 as *const u64) as *mut c_void,
                (&dc8 as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?;
            let mut hc8 = vec![0u8; m8 * n8 * 4];
            ctx.dtoh_sync(&mut hc8, dc8)?;
            let max_e8 = (0..(m8 * n8)).map(|i| (f32::from_le_bytes(hc8[i * 4..i * 4 + 4].try_into().unwrap()) - r8[i]).abs()).fold(0.0f32, f32::max);
            println!("  {tag:34} {:16} -> max_abs_err = {max_e8:.8e}", "s8_m8_dp4a");
            ctx.free(da8); ctx.free(dae8); ctx.free(db8); ctx.free(dbe8); ctx.free(dc8);
        }
        ctx.free(d_a); ctx.free(d_ae); ctx.free(d_b); ctx.free(d_be); ctx.free(d_c);
    }

    // 3. Pure compute peak microbenchmarks (isolates Tensor Core + GeForce half-rate fuse!)
    println!("\n[3] Pure In-Register Compute Peak (66 SMs * 4 blk/SM = 264 blocks, 256 threads):");
    let d_out = ctx.alloc(256)?;
    let grid_p = 264u32;
    let iters = 1024i32;
    for (name, kf, ops_per_warp_iter) in [
        ("m16n8k32.s8  (cached)",       f_pk_s8,     8.0 * 2.0 * 16.0 * 8.0 * 32.0),
        ("m16n8k32.s8  (+decode+FFMA)", f_pk_s8_dec, 8.0 * 2.0 * 16.0 * 8.0 * 32.0),
        ("m16n8k32.e4m3 (FP8->FP32)",   f_pk_e4m3,   8.0 * 2.0 * 16.0 * 8.0 * 32.0),
        ("m16n8k64.s4  (raw INT4)",     f_pk_s4,     8.0 * 2.0 * 16.0 * 8.0 * 64.0),
    ] {
        // warmup
        let mut it = iters;
        ctx.launch(kf, (grid_p, 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut it as *mut i32) as *mut c_void])?;
        ctx.sync()?;
        ctx.record_event(ev_s)?;
        for _ in 0..5 {
            let mut it2 = iters;
            ctx.launch(kf, (grid_p, 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut it2 as *mut i32) as *mut c_void])?;
        }
        ctx.record_event(ev_e)?;
        ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 5.0;
        let warps = (grid_p * 8) as f64;
        let tops = (warps * (iters as f64) * ops_per_warp_iter) / (ms * 1e9);
        println!("  {name:30} : {ms:6.3} ms | {tops:6.1} TOPS/TFLOPS");
    }
    ctx.free(d_out);

    // 4. Real Cold-L2 GEMM benchmarks
    let flush_u4 = (96usize * 1024 * 1024) / 16;
    let flush_dev = ctx.alloc(flush_u4 * 16)?;
    let dummy_out = ctx.alloc(256)?;
    let flush_l2 = || -> Result<(), String> {
        let mut n_u4 = flush_u4 as i32;
        ctx.launch(f_flush, ((flush_u4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&flush_dev as *const u64) as *mut c_void,
            (&mut n_u4 as *mut i32) as *mut c_void,
        ])
    };

    println!("\n[4] End-to-End Cold-L2 GEMM (M=1024, N=4096, K=4096 — compute-bound prefill):");
    {
        let (m, n, k) = (1024usize, 4096usize, 4096usize);
        let (a_fp4, a_e32) = gen_mxfp4_matrix(m, k, 32, 0x1111, false);
        let (b_fp4, b_e32) = gen_mxfp4_matrix(n, k, 32, 0x2222, false);
        let (_, a_e16) = gen_mxfp4_matrix(m, k, 16, 0x3333, false); // realistic Δe <= 3
        let (_, b_e16) = gen_mxfp4_matrix(n, k, 16, 0x4444, false);
        let (_, a_e16_w) = gen_mxfp4_matrix(m, k, 16, 0x5555, true); // adversarial Δe = 8
        let (_, b_e16_w) = gen_mxfp4_matrix(n, k, 16, 0x6666, true);
        let d_a = ctx.alloc(a_fp4.len())?; ctx.htod_sync(d_a, &a_fp4)?;
        let d_b = ctx.alloc(b_fp4.len())?; ctx.htod_sync(d_b, &b_fp4)?;
        let d_ae32 = ctx.alloc(a_e32.len())?; ctx.htod_sync(d_ae32, &a_e32)?;
        let d_be32 = ctx.alloc(b_e32.len())?; ctx.htod_sync(d_be32, &b_e32)?;
        let d_ae16 = ctx.alloc(a_e16.len())?; ctx.htod_sync(d_ae16, &a_e16)?;
        let d_be16 = ctx.alloc(b_e16.len())?; ctx.htod_sync(d_be16, &b_e16)?;
        let d_ae16w = ctx.alloc(a_e16_w.len())?; ctx.htod_sync(d_ae16w, &a_e16_w)?;
        let d_be16w = ctx.alloc(b_e16_w.len())?; ctx.htod_sync(d_be16_w, &b_e16_w)?;
        let d_c = ctx.alloc(m * n * 4)?;
        let ops = 2.0 * (m as f64) * (n as f64) * (k as f64);

        for (tag, kf, dae, dbe) in [
            ("MXFP4-B32 s8_mma",          f_b32_s8,   d_ae32,  d_be32),
            ("MXFP4-B32 e4m3_mma",        f_b32_e4m3, d_ae32,  d_be32),
            ("MXFP4-B16 s8_dyn (fast)",   f_b16_dyn,  d_ae16,  d_be16),
            ("MXFP4-B16 s8_dyn (split)",  f_b16_dyn,  d_ae16w, d_be16w),
        ] {
            let mut sum_ms = 0.0f64;
            let runs = 10;
            for r in 0..(runs + 2) {
                flush_l2()?;
                let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
                ctx.record_event(ev_s)?;
                ctx.launch(kf, ((n / 128) as u32, (m / 64) as u32, 1), (256, 1, 1), 0, &mut [
                    (&d_a as *const u64) as *mut c_void,
                    (&dae as *const u64) as *mut c_void,
                    (&d_b as *const u64) as *mut c_void,
                    (&dbe as *const u64) as *mut c_void,
                    (&d_c as *const u64) as *mut c_void,
                    (&mut mi as *mut i32) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void,
                    (&mut ki as *mut i32) as *mut c_void,
                ])?;
                ctx.record_event(ev_e)?;
                ctx.sync()?;
                if r >= 2 { sum_ms += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
            }
            let ms = sum_ms / runs as f64;
            let tops = ops / (ms * 1e9);
            println!("  {tag:28} : {ms:6.3} ms | {tops:6.1} TOPS/TFLOPS");
        }
        ctx.free(d_a); ctx.free(d_b); ctx.free(d_ae32); ctx.free(d_be32);
        ctx.free(d_ae16); ctx.free(d_be16); ctx.free(d_ae16w); ctx.free(d_be16w); ctx.free(d_c);
    }

    println!("\n[5] Cold-L2 M=8 Speculative Verify (N=9216, K=2560 — bandwidth-bound):");
    {
        let (m, n, k) = (8usize, 9216usize, 2560usize);
        let (a_fp4, a_e32) = gen_mxfp4_matrix(m, k, 32, 0xaaaa, false);
        let (b_fp4, b_e32) = gen_mxfp4_matrix(n, k, 32, 0xbbbb, false);
        let b_bytes = (b_fp4.len() + b_e32.len()) as f64;
        let d_a = ctx.alloc(a_fp4.len())?; ctx.htod_sync(d_a, &a_fp4)?;
        let d_ae = ctx.alloc(a_e32.len())?; ctx.htod_sync(d_ae, &a_e32)?;
        let d_b = ctx.alloc(b_fp4.len())?; ctx.htod_sync(d_b, &b_fp4)?;
        let d_be = ctx.alloc(b_e32.len())?; ctx.htod_sync(d_be, &b_e32)?;
        let d_c = ctx.alloc(m * n * 4)?;
        let mut r_ms = 0.0f64;
        let mut m_ms = 0.0f64;
        let runs = 30;
        for r in 0..(runs + 4) {
            flush_l2()?;
            let mut n_u4 = (b_fp4.len() / 16) as i32;
            ctx.record_event(ev_s)?;
            ctx.launch(f_read, (((b_fp4.len() / 16) as u32).div_ceil(256 * 4).min(2048), 1, 1), (256, 1, 1), 0, &mut [
                (&d_b as *const u64) as *mut c_void,
                (&dummy_out as *const u64) as *mut c_void,
                (&mut n_u4 as *mut i32) as *mut c_void,
            ])?;
            ctx.record_event(ev_e)?;
            ctx.sync()?;
            if r >= 4 { r_ms += ctx.elapsed_ms(ev_s, ev_e)? as f64; }

            flush_l2()?;
            let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
            ctx.record_event(ev_s)?;
            ctx.launch(f_m8, ((n as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&d_a as *const u64) as *mut c_void,
                (&d_ae as *const u64) as *mut c_void,
                (&d_b as *const u64) as *mut c_void,
                (&d_be as *const u64) as *mut c_void,
                (&d_c as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.record_event(ev_e)?;
            ctx.sync()?;
            if r >= 4 { m_ms += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
        }
        let r_avg = r_ms / runs as f64;
        let m_avg = m_ms / runs as f64;
        let r_gb = (b_fp4.len() as f64 / 1e9) / (r_avg / 1e3);
        let m_gb = (b_bytes / 1e9) / (m_avg / 1e3);
        println!("  Pure DRAM read ({:.2} MB) : {r_avg:.4} ms | {r_gb:5.1} GB/s ({:4.1}% of 672)", b_fp4.len() as f64 / 1e6, r_gb / 672.0 * 100.0);
        println!("  MXFP4-B32 M=8  ({:.2} MB) : {m_avg:.4} ms | {m_gb:5.1} GB/s ({:4.1}% of 672) | AI={:.1} OP/B", b_bytes / 1e6, m_gb / 672.0 * 100.0, (2.0 * m as f64 * n as f64 * k as f64) / b_bytes);
        ctx.free(d_a); ctx.free(d_ae); ctx.free(d_b); ctx.free(d_be); ctx.free(d_c);
    }

    ctx.free(flush_dev); ctx.free(dummy_out);
    Ok(())
}
