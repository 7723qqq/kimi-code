use std::ffi::c_void;
use half::f16;
use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::{GgmlType, GgufFile};
use spark_cuda::gpu_lock::GpuLease;

const E2M1_TABLE: [f32; 16] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0,
    -0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -6.0,
];
const E2M1_S8_X2: [i8; 16] = [
    0, 1, 2, 3, 4, 6, 8, 12,
    0, -1, -2, -3, -4, -6, -8, -12,
];

const E5M2_V2_CU: &str = r#"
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

__device__ __forceinline__ void make_e5m2_luts(int de, uint32_t& lut_lo, uint32_t& lut_hi) {
    uint32_t s = (uint32_t)(de << 2);
    lut_lo = 0x3E3C3800u + s * 0x01010100u;
    lut_hi = 0x46444240u + s * 0x01010101u;
}

__device__ __forceinline__ uint32_t fp4x4_to_e5m2x4_scaled(uint32_t nib, uint32_t lut_lo, uint32_t lut_hi) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(lut_lo, lut_hi, sel);
    return mag ^ sign80_from_nib4(nib);
}

__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
}

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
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

__device__ __forceinline__ void ldmatrix_x4(
    uint32_t& r0, uint32_t& r1, uint32_t& r2, uint32_t& r3, const void* smem_ptr
) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("ldmatrix.sync.aligned.m8n8.x4.shared.b16 {%0,%1,%2,%3}, [%4];\n"
                 : "=r"(r0), "=r"(r1), "=r"(r2), "=r"(r3) : "r"(addr));
}

__device__ __forceinline__ void ldmatrix_x2(uint32_t& r0, uint32_t& r1, const void* smem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("ldmatrix.sync.aligned.m8n8.x2.shared.b16 {%0,%1}, [%2];\n"
                 : "=r"(r0), "=r"(r1) : "r"(addr));
}

extern "C" __global__ void flush_l2_u4(uint4* __restrict__ buf, int n_u4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n_u4) buf[i] = make_uint4(i, i ^ 1, i ^ 2, i ^ 3);
}

// =========================================================================
// Dynamic-SMEM Pre-Aligned E5M2 QMMA.16832.F16 Engine!
//   - Replaces atomicOr + extra tid==0 clear with single hardware __syncthreads_or!
//   - Supports USE_LDM (ldmatrix.m8n8.x4 / x2 vs scalar LDS.32)
//   - Supports NBUF=2 double-buffered register prefetch even at BK=128 (76 KiB <= 100 KiB SMEM!)
//   - Supports BK_BLKS=8 (BK=256: 8 x K32 fused into 1 scale = 72 KiB!)
//   - Supports fallback safe mode when emax - emin > 13 in any row!
// =========================================================================
template<int BM, int BN, int BK_BLKS, int NBUF, int USE_LDM, int PREFETCH>
__device__ __forceinline__ void gemm_e5_v2_impl(
    const uint4*   __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4*   __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int N_WARPS_M = 2, N_WARPS_N = 4, THREADS = 256;
    constexpr int WM = (BM / N_WARPS_M) / 16;
    constexpr int WN = (BN / N_WARPS_N) / 8;
    constexpr int ROW_U32 = BK_BLKS * 8 + 4; // 16B aligned & bank-conflict-free for LDS.32 AND ldmatrix!
    constexpr int A_ELEMS = NBUF * BM * ROW_U32;
    constexpr int B_ELEMS = NBUF * BN * ROW_U32;

    extern __shared__ __align__(16) uint32_t dyn_smem[];
    uint32_t* smA_base = dyn_smem;
    uint32_t* smB_base = dyn_smem + A_ELEMS;
    uint8_t* smEA_base = (uint8_t*)(smB_base + B_ELEMS);
    uint8_t* smEB_base = smEA_base + NBUF * BM;
    uint8_t* smSA_raw_base = smEB_base + NBUF * BN;
    uint8_t* smSB_raw_base = smSA_raw_base + NBUF * BM * BK_BLKS;

    auto smA = [&](int buf, int r, int c) -> uint32_t& { return smA_base[(buf * BM + r) * ROW_U32 + c]; };
    auto smB = [&](int buf, int r, int c) -> uint32_t& { return smB_base[(buf * BN + r) * ROW_U32 + c]; };
    auto smEA = [&](int buf, int r) -> uint8_t& { return smEA_base[buf * BM + r]; };
    auto smEB = [&](int buf, int r) -> uint8_t& { return smEB_base[buf * BN + r]; };
    auto smSA = [&](int buf, int r, int b) -> uint8_t& { return smSA_raw_base[(buf * BM + r) * BK_BLKS + b]; };
    auto smSB = [&](int buf, int r, int b) -> uint8_t& { return smSB_raw_base[(buf * BN + r) * BK_BLKS + b]; };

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

    float acc[WM][WN][4];
    #pragma unroll
    for (int i = 0; i < WM; ++i)
        #pragma unroll
        for (int j = 0; j < WN; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r) acc[i][j][r] = 0.0f;

    constexpr int A_PER_THR = (BM * BK_BLKS) / THREADS;
    constexpr int B_PER_THR = (BN * BK_BLKS) / THREADS;

    auto decode_and_store = [&](int buf, int fast, const uint4* va, const uint4* vb) {
        #pragma unroll
        for (int k = 0; k < A_PER_THR; ++k) {
            int idx = tid + k * THREADS;
            int r = idx / BK_BLKS, c = idx % BK_BLKS;
            uint32_t lo = 0x3E3C3800u, hi = 0x46444240u;
            if (fast) make_e5m2_luts((int)smSA(buf, r, c) - (int)smEA(buf, r), lo, hi);
            uint4 v = va[k];
            uint4* dst = (uint4*)&smA(buf, r, c * 8);
            dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
            dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
        }
        #pragma unroll
        for (int k = 0; k < B_PER_THR; ++k) {
            int idx = tid + k * THREADS;
            int r = idx / BK_BLKS, c = idx % BK_BLKS;
            uint32_t lo = 0x3E3C3800u, hi = 0x46444240u;
            if (fast) make_e5m2_luts((int)smSB(buf, r, c) - (int)smEB(buf, r), lo, hi);
            uint4 v = vb[k];
            uint4* dst = (uint4*)&smB(buf, r, c * 8);
            dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
            dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
        }
    };

    auto load_exps_and_check = [&](int st, int buf) -> int {
        int kb0 = st * BK_BLKS;
        int bad = 0;
        if (tid < BM) {
            int emax = 0, emin = 255;
            #pragma unroll
            for (int b = 0; b < BK_BLKS; ++b) {
                int e = (int)__ldg(&A_exp[(size_t)(m0 + tid) * k_u4 + kb0 + b]);
                smSA(buf, tid, b) = (uint8_t)e;
                if (e > emax) emax = e;
                if (e < emin) emin = e;
            }
            smEA(buf, tid) = (uint8_t)emax;
            if (emax - emin > 13) bad = 1;
        }
        if (tid < BN) {
            int emax = 0, emin = 255;
            #pragma unroll
            for (int b = 0; b < BK_BLKS; ++b) {
                int e = (int)__ldg(&B_exp[(size_t)(n0 + tid) * k_u4 + kb0 + b]);
                smSB(buf, tid, b) = (uint8_t)e;
                if (e > emax) emax = e;
                if (e < emin) emin = e;
            }
            smEB(buf, tid) = (uint8_t)emax;
            if (emax - emin > 13) bad = 1;
        }
        return !__syncthreads_or(bad);
    };

    auto load_raw_vecs = [&](int st, uint4* va, uint4* vb) {
        int kb0 = st * BK_BLKS;
        #pragma unroll
        for (int k = 0; k < A_PER_THR; ++k) {
            int idx = tid + k * THREADS;
            int r = idx / BK_BLKS, c = idx % BK_BLKS;
            va[k] = __ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
        }
        #pragma unroll
        for (int k = 0; k < B_PER_THR; ++k) {
            int idx = tid + k * THREADS;
            int r = idx / BK_BLKS, c = idx % BK_BLKS;
            vb[k] = __ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
        }
    };

    auto run_stage_mma = [&](int cur, int fast) {
        if (fast) {
            uint32_t hacc[WM][WN][2];
            #pragma unroll
            for (int i = 0; i < WM; ++i)
                #pragma unroll
                for (int j = 0; j < WN; ++j) { hacc[i][j][0] = 0u; hacc[i][j][1] = 0u; }

            #pragma unroll
            for (int kb = 0; kb < BK_BLKS; ++kb) {
                uint32_t af[WM][4], bf[WN][2];
                #pragma unroll
                for (int i = 0; i < WM; ++i) {
                    if constexpr (USE_LDM) {
                        int ar = wy * (WM * 16) + i * 16 + (lane & 15);
                        int ac = kb * 8 + ((lane >> 4) * 4);
                        ldmatrix_x4(af[i][0], af[i][1], af[i][2], af[i][3], &smA(cur, ar, ac));
                    } else {
                        int ar0 = wy * (WM * 16) + i * 16 + gid;
                        int base = kb * 8 + t;
                        af[i][0] = smA(cur, ar0, base);     af[i][1] = smA(cur, ar0 + 8, base);
                        af[i][2] = smA(cur, ar0, base + 4); af[i][3] = smA(cur, ar0 + 8, base + 4);
                    }
                }
                #pragma unroll
                for (int j = 0; j < WN; ++j) {
                    if constexpr (USE_LDM) {
                        int br = wx * (WN * 8) + j * 8 + (lane & 7);
                        int bc = kb * 8 + (((lane >> 3) & 1) * 4);
                        ldmatrix_x2(bf[j][0], bf[j][1], &smB(cur, br, bc));
                    } else {
                        int br = wx * (WN * 8) + j * 8 + gid;
                        int base = kb * 8 + t;
                        bf[j][0] = smB(cur, br, base); bf[j][1] = smB(cur, br, base + 4);
                    }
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
                ea[i][0] = (int)smEA(cur, ar0) - 127;
                ea[i][1] = (int)smEA(cur, ar0 + 8) - 127;
            }
            #pragma unroll
            for (int j = 0; j < WN; ++j) {
                int br = wx * (WN * 8) + j * 8 + gid;
                int eb = (int)smEB(cur, br);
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
            #pragma unroll
            for (int kb = 0; kb < BK_BLKS; ++kb) {
                uint32_t af[WM][4], bf[WN][2];
                int ea[WM][2], eb_bc[WN][2];
                #pragma unroll
                for (int i = 0; i < WM; ++i) {
                    int ar0 = wy * (WM * 16) + i * 16 + gid;
                    int base = kb * 8 + t;
                    af[i][0] = smA(cur, ar0, base);     af[i][1] = smA(cur, ar0 + 8, base);
                    af[i][2] = smA(cur, ar0, base + 4); af[i][3] = smA(cur, ar0 + 8, base + 4);
                    ea[i][0] = (int)smSA(cur, ar0, kb) - 127;
                    ea[i][1] = (int)smSA(cur, ar0 + 8, kb) - 127;
                }
                #pragma unroll
                for (int j = 0; j < WN; ++j) {
                    int br = wx * (WN * 8) + j * 8 + gid;
                    int base = kb * 8 + t;
                    bf[j][0] = smB(cur, br, base); bf[j][1] = smB(cur, br, base + 4);
                    int eb = (int)smSB(cur, br, kb);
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
    };

    if constexpr (PREFETCH && NBUF == 2) {
        uint4 va_cur[A_PER_THR], vb_cur[B_PER_THR], va_nxt[A_PER_THR], vb_nxt[B_PER_THR];
        int fast_cur = load_exps_and_check(0, 0);
        load_raw_vecs(0, va_cur, vb_cur);
        decode_and_store(0, fast_cur, va_cur, vb_cur);
        __syncthreads();
        for (int st = 0; st < k_stages; ++st) {
            int cur = st & 1, nxt = cur ^ 1;
            int fast_nxt = 1;
            if (st + 1 < k_stages) {
                fast_nxt = load_exps_and_check(st + 1, nxt);
                load_raw_vecs(st + 1, va_nxt, vb_nxt);
            }
            run_stage_mma(cur, fast_cur);
            if (st + 1 < k_stages) {
                decode_and_store(nxt, fast_nxt, va_nxt, vb_nxt);
                __syncthreads();
                fast_cur = fast_nxt;
            }
        }
    } else {
        uint4 va[A_PER_THR], vb[B_PER_THR];
        for (int st = 0; st < k_stages; ++st) {
            int cur = (NBUF == 1) ? 0 : (st & 1);
            int fast = load_exps_and_check(st, cur);
            load_raw_vecs(st, va, vb);
            decode_and_store(cur, fast, va, vb);
            __syncthreads();
            run_stage_mma(cur, fast);
            if (st + 1 < k_stages && (NBUF == 1 || (st & 1) == 1)) __syncthreads();
        }
    }

    #pragma unroll
    for (int i = 0; i < WM; ++i) {
        int r0 = m0 + wy * (WM * 16) + i * 16 + gid, r1 = r0 + 8;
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

// 1) BK=128 single-buf LDS vs ldmatrix (37 KiB)
extern "C" __global__ __launch_bounds__(256) void v2_bk128_s1_lds(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<128, 128, 4, 1, 0, 0>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256) void v2_bk128_s1_ldm(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<128, 128, 4, 1, 1, 0>(A, Ae, B, Be, C, M, N, K); }

// 2) BK=128 DOUBLE-BUFFERED dynamic SMEM (76 KiB <= 100 KiB SM89!)
extern "C" __global__ __launch_bounds__(256) void v2_bk128_d2_lds(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<128, 128, 4, 2, 0, 1>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256) void v2_bk128_d2_ldm(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<128, 128, 4, 2, 1, 1>(A, Ae, B, Be, C, M, N, K); }

// 3) BK=256 (8 x K32 fused into 1 FP32 scale!) dynamic SMEM (72 KiB <= 100 KiB!)
extern "C" __global__ __launch_bounds__(256) void v2_bk256_s1_lds(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<128, 128, 8, 1, 0, 0>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256) void v2_bk256_s1_ldm(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<128, 128, 8, 1, 1, 0>(A, Ae, B, Be, C, M, N, K); }

// 4) High-occupancy 64x128 BK=256 (54 KiB, r=80!)
extern "C" __global__ __launch_bounds__(256) void v2_64x128_bk256_ldm(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<64, 128, 8, 1, 1, 0>(A, Ae, B, Be, C, M, N, K); }

// 5) 64x128 BK=128 double-buffered (55 KiB, r=80)
extern "C" __global__ __launch_bounds__(256) void v2_64x128_bk128_d2_ldm(
    const uint4* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v2_impl<64, 128, 4, 2, 1, 1>(A, Ae, B, Be, C, M, N, K); }
"#;

fn dyn_smem_bytes(bm: usize, bn: usize, bk_blks: usize, nbuf: usize) -> usize {
    let row_u32 = bk_blks * 8 + 4;
    let a = nbuf * bm * row_u32 * 4;
    let b = nbuf * bn * row_u32 * 4;
    let sc = nbuf * (bm + bn) * (1 + bk_blks);
    (a + b + sc + 255) & !255
}

fn get_scale_min_k4(j: usize, q: &[u8]) -> (u8, u8) {
    if j < 4 { (q[j] & 63, q[j + 4] & 63) }
    else { ((q[j + 4] & 0x0f) | ((q[j - 4] >> 6) << 4), (q[j + 4] >> 4) | ((q[j] >> 6) << 4)) }
}

fn dequant_q4k(data: &[u8], rows: usize, cols: usize) -> Vec<f32> {
    let nsb = cols / 256;
    let mut out = vec![0f32; rows * cols];
    for r in 0..rows {
        let rb = &data[r * nsb * 144..(r + 1) * nsb * 144];
        for sb in 0..nsb {
            let bp = &rb[sb * 144..(sb + 1) * 144];
            let d = f16::from_le_bytes([bp[0], bp[1]]).to_f32();
            let dmin = f16::from_le_bytes([bp[2], bp[3]]).to_f32();
            let scales = &bp[4..16];
            let qs = &bp[16..144];
            let mut is = 0usize;
            for g in 0..4 {
                let (sc1, m1) = get_scale_min_k4(is, scales);
                let (sc2, m2) = get_scale_min_k4(is + 1, scales);
                let (d1, dm1) = (d * sc1 as f32, dmin * m1 as f32);
                let (d2, dm2) = (d * sc2 as f32, dmin * m2 as f32);
                for l in 0..32 {
                    out[r * cols + sb * 256 + g * 64 + l]      = d1 * (qs[g * 32 + l] & 0x0f) as f32 - dm1;
                    out[r * cols + sb * 256 + g * 64 + 32 + l] = d2 * (qs[g * 32 + l] >> 4) as f32 - dm2;
                }
                is += 2;
            }
        }
    }
    out
}

// Quantize FP32 matrix [rows, cols] to standard OCP MXFP4 (E2M1 + UE8M0, block=32)
fn quant_mxfp4(src: &[f32], rows: usize, cols: usize) -> (Vec<u8>, Vec<u8>, Vec<f32>) {
    let nb = cols / 32;
    let mut fp4 = vec![0u8; rows * (cols / 2)];
    let mut exp = vec![0u8; rows * nb];
    let mut dq = vec![0f32; rows * cols];
    for r in 0..rows {
        for b in 0..nb {
            let off = r * cols + b * 32;
            let mut amax = 0.0f32;
            for i in 0..32 { let v = src[off + i].abs(); if v > amax { amax = v; } }
            let e_biased = if amax == 0.0 {
                127u8
            } else {
                // Largest E2M1 magnitude is 6.0; choose shared pow2 scale s = 2^(floor(log2(amax/6)) + 1) or closest
                let e = (amax / 6.0).log2().ceil() as i32 + 127;
                e.clamp(1, 254) as u8
            };
            let s = 2.0f32.powi(e_biased as i32 - 127);
            let inv_s = 1.0 / s;
            exp[r * nb + b] = e_biased;
            for i in 0..32 {
                let x = src[off + i] * inv_s;
                let mut best_c = 0usize;
                let mut best_d = f32::INFINITY;
                for c in 0..16 {
                    let d = (x - E2M1_TABLE[c]).abs();
                    if d < best_d { best_d = d; best_c = c; }
                }
                let bi = r * (cols / 2) + b * 16 + i / 2;
                if i % 2 == 0 { fp4[bi] = best_c as u8; } else { fp4[bi] |= (best_c as u8) << 4; }
                dq[off + i] = E2M1_TABLE[best_c] * s;
            }
        }
    }
    (fp4, exp, dq)
}

fn span_overflow_rate(exp: &[u8], rows: usize, cols: usize, bk_blks: usize) -> (f64, u8) {
    let nb = cols / 32;
    let stages = nb / bk_blks;
    let mut over = 0usize;
    let mut max_span = 0u8;
    for r in 0..rows {
        for st in 0..stages {
            let (mut mn, mut mx) = (255u8, 0u8);
            for b in 0..bk_blks {
                let e = exp[r * nb + st * bk_blks + b];
                if e < mn { mn = e; }
                if e > mx { mx = e; }
            }
            let sp = mx - mn;
            if sp > max_span { max_span = sp; }
            if sp > 13 { over += 1; }
        }
    }
    (over as f64 / (rows * stages) as f64 * 100.0, max_span)
}

fn cpu_ref_fp64(a: &[u8], ae: &[u8], b: &[u8], be: &[u8], m: usize, n: usize, k: usize) -> Vec<f64> {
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

fn metrics(got_f32: &[f32], ref_f64: &[f64]) -> (f64, f64, f64) {
    let (mut dot, mut g2, mut r2, mut err2, mut ma) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (&g, &r) in got_f32.iter().zip(ref_f64.iter()) {
        let gf = g as f64;
        dot += gf * r; g2 += gf * gf; r2 += r * r;
        let e = gf - r; err2 += e * e;
        if e.abs() > ma { ma = e.abs(); }
    }
    let cos = dot / (g2.sqrt() * r2.sqrt()).max(1e-30);
    let rel_l2 = (err2 / r2.max(1e-30)).sqrt();
    (cos, rel_l2, ma)
}

fn launch_e5(ctx: &CudaContext, f: CuFunction, g: (u32, u32, u32), smem: u32, da: u64, dae: u64, db: u64, dbe: u64, dc: u64, m: usize, n: usize, k: usize) -> Result<(), String> {
    let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
    ctx.launch(f, g, (256, 1, 1), smem, &mut [
        (&da as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
        (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
        (&dc as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
    ])
}

fn main() -> Result<(), String> {
    let _gl = GpuLease::acquire(0, "bench-e5m2-v2-realw")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m = ctx.compile_module(E5M2_V2_CU, "e5m2_v2.cu", &arch)?;
    let f_flush = ctx.get_fn(m, "flush_l2_u4")?;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;

    struct Cfg { name: &'static str, fn_name: &'static str, bm: usize, bn: usize, bk_blks: usize, nbuf: usize }
    let cfgs = [
        Cfg { name: "bk128 s1 LDS   (128x128)", fn_name: "v2_bk128_s1_lds",       bm: 128, bn: 128, bk_blks: 4, nbuf: 1 },
        Cfg { name: "bk128 s1 LDM   (128x128)", fn_name: "v2_bk128_s1_ldm",       bm: 128, bn: 128, bk_blks: 4, nbuf: 1 },
        Cfg { name: "bk128 d2 LDS   (128x128)", fn_name: "v2_bk128_d2_lds",       bm: 128, bn: 128, bk_blks: 4, nbuf: 2 },
        Cfg { name: "bk128 d2 LDM   (128x128)", fn_name: "v2_bk128_d2_ldm",       bm: 128, bn: 128, bk_blks: 4, nbuf: 2 },
        Cfg { name: "bk256 s1 LDS   (128x128)", fn_name: "v2_bk256_s1_lds",       bm: 128, bn: 128, bk_blks: 8, nbuf: 1 },
        Cfg { name: "bk256 s1 LDM   (128x128)", fn_name: "v2_bk256_s1_ldm",       bm: 128, bn: 128, bk_blks: 8, nbuf: 1 },
        Cfg { name: "bk256 s1 LDM   (64x128)",  fn_name: "v2_64x128_bk256_ldm",   bm: 64,  bn: 128, bk_blks: 8, nbuf: 1 },
        Cfg { name: "bk128 d2 LDM   (64x128)",  fn_name: "v2_64x128_bk128_d2_ldm",bm: 64,  bn: 128, bk_blks: 4, nbuf: 2 },
    ];
    let mut fns = Vec::new();
    for c in &cfgs {
        let kf = ctx.get_fn(m, c.fn_name)?;
        let sm = dyn_smem_bytes(c.bm, c.bn, c.bk_blks, c.nbuf);
        ctx.set_max_dynamic_smem(kf, sm as i32)?;
        fns.push((kf, sm as u32));
    }

    println!("SSTC 2.0 E5M2-V2 (Dynamic SMEM 76 KiB Double-Buf + ldmatrix + BK=256) & Real Spark-X2.6 Weights | arch={arch}\n");

    // [1] Real Spark-X2.6-4B Q4_K weights -> MXFP4 conversion & E5M2 BK=128/256 accuracy audit!
    println!("[1] Real Spark-X2.6-4B-Q4_K_M.gguf Weight Audit (quantization error vs E5M2 fused error):");
    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf")?;
    for tname in [
        "blk.0.ffn_gate.weight",
        "blk.4.ffn_down.weight",
        "blk.4.attn_qkv.weight",
        "blk.16.ffn_gate.weight",
    ] {
        let (info, bytes) = gguf.read_tensor_bytes(tname)?;
        if info.ggml_type != GgmlType::Q4K {
            println!("  {tname:24}: skipped (type {:?})", info.ggml_type);
            continue;
        }
        let k = info.dims[0];
        let n = info.dims[1];
        let w_f32 = dequant_q4k(&bytes, n, k);
        let (b_fp4, b_exp, w_mx_dq) = quant_mxfp4(&w_f32, n, k);
        // Weight-level quantization error: Q4_K -> MXFP4
        let (w_cos, w_rl2, _) = metrics(&w_mx_dq, &w_f32.iter().map(|&v| v as f64).collect::<Vec<_>>());
        let (ov128, sp128) = span_overflow_rate(&b_exp, n, k, 4);
        let (ov256, sp256) = span_overflow_rate(&b_exp, n, k, 8);
        println!("  {tname:24} [{n:4}x{k:4}]: Q4K->MXFP4 cos={w_cos:.6} rel_l2={w_rl2:.4} | span>13: BK128={ov128:4.2}% (max {sp128}), BK256={ov256:4.2}% (max {sp256})");

        // Live GPU matmul accuracy on first M=128 synthetic Gaussian activations x real layer weights (first 256 rows!)
        let m_t = 128usize; let n_t = 256usize;
        let k_t = (k / 256) * 256; // ensure multiple of 256
        let mut seed = 0xabcdef01u64;
        let x_f32: Vec<f32> = (0..(m_t * k_t)).map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (((seed >> 40) as f32) / (1u32 << 24) as f32 - 0.5) * 2.0
        }).collect();
        let (a_fp4, a_exp, _x_mx_dq) = quant_mxfp4(&x_f32, m_t, k_t);
        // Slice first n_t rows and k_t cols if needed
        let (b_sub, be_sub) = if k_t == k {
            (b_fp4[..n_t*(k/2)].to_vec(), b_exp[..n_t*(k/32)].to_vec())
        } else {
            let mut bs = Vec::with_capacity(n_t * (k_t / 2));
            let mut es = Vec::with_capacity(n_t * (k_t / 32));
            for r in 0..n_t {
                bs.extend_from_slice(&b_fp4[r*(k/2)..r*(k/2)+k_t/2]);
                es.extend_from_slice(&b_exp[r*(k/32)..r*(k/32)+k_t/32]);
            }
            (bs, es)
        };
        let mx_ref = cpu_ref_fp64(&a_fp4, &a_exp, &b_sub, &be_sub, m_t, n_t, k_t);
        // Exact Q4_K x FP32 activation reference on the same slice (measures TOTAL end-to-end error)
        let mut q4k_ref = vec![0.0f64; m_t * n_t];
        for r in 0..m_t {
            for c in 0..n_t {
                let mut s = 0.0f64;
                for i in 0..k_t { s += (x_f32[r * k_t + i] as f64) * (w_f32[c * k + i] as f64); }
                q4k_ref[r * n_t + c] = s;
            }
        }
        let da = ctx.alloc(a_fp4.len())?; ctx.htod_sync(da, &a_fp4)?;
        let dae = ctx.alloc(a_exp.len())?; ctx.htod_sync(dae, &a_exp)?;
        let db = ctx.alloc(b_sub.len())?; ctx.htod_sync(db, &b_sub)?;
        let dbe = ctx.alloc(be_sub.len())?; ctx.htod_sync(dbe, &be_sub)?;
        let dc = ctx.alloc(m_t * n_t * 4)?;
        let mut hc = vec![0u8; m_t * n_t * 4];
        for ci in [1usize, 3, 5] { // bk128_ldm, bk128_d2_ldm, bk256_ldm
            let (kf, sm) = fns[ci];
            ctx.zero_async(dc, m_t * n_t * 4)?;
            launch_e5(&ctx, kf, ((n_t / cfgs[ci].bn) as u32, (m_t / cfgs[ci].bm) as u32, 1), sm, da, dae, db, dbe, dc, m_t, n_t, k_t)?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc, dc)?;
            let got: Vec<f32> = hc.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
            let (c_mx, rl_mx, ma_mx) = metrics(&got, &mx_ref);
            let (c_q4, rl_q4, _) = metrics(&got, &q4k_ref);
            println!("     -> {:24}: vs MXFP4(FP64) cos={c_mx:.7} rel_l2={rl_mx:.3e} max_abs={ma_mx:.3e} | vs Q4K(FP32) cos={c_q4:.5} rel_l2={rl_q4:.4}",
                     cfgs[ci].name);
        }
        ctx.free(da); ctx.free(dae); ctx.free(db); ctx.free(dbe); ctx.free(dc);
    }

    // [2] Cold-L2 Performance Push!
    let flush_u4 = (96usize * 1024 * 1024) / 16;
    let flush_dev = ctx.alloc(flush_u4 * 16)?;
    let flush_l2 = || -> Result<(), String> {
        let mut nu = flush_u4 as i32;
        ctx.launch(f_flush, ((flush_u4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&flush_dev as *const u64) as *mut c_void, (&mut nu as *mut i32) as *mut c_void,
        ])
    };

    for (n, k, ms_list, label) in [
        (4096usize, 4096usize, &[512usize, 1024][..], "Square (N=4096, K=4096)"),
        (9216usize, 2560usize, &[512usize, 1024][..], "Spark-X2.6 FFN (N=9216, K=2560)"),
    ] {
        println!("\n[2] Cold-L2 E5M2-V2 — {label}:");
        let max_m = *ms_list.iter().max().unwrap();
        let mut seed = 0x13579bdfu64;
        let mut gen_mx = |rows: usize, cols: usize| -> (Vec<u8>, Vec<u8>) {
            let mut fp4 = vec![0u8; rows * (cols / 2)];
            for b in &mut fp4 { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); *b = seed as u8; }
            let mut exp = vec![0u8; rows * (cols / 32)];
            for e in &mut exp { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); *e = 125 + ((seed % 5) as u8); }
            (fp4, exp)
        };
        let (a, ae) = gen_mx(max_m, k);
        let (b, be) = gen_mx(n, k);
        let da = ctx.alloc(a.len())?; ctx.htod_sync(da, &a)?;
        let dae = ctx.alloc(ae.len())?; ctx.htod_sync(dae, &ae)?;
        let db = ctx.alloc(b.len())?; ctx.htod_sync(db, &b)?;
        let dbe = ctx.alloc(be.len())?; ctx.htod_sync(dbe, &be)?;
        let dc = ctx.alloc(max_m * n * 4)?;
        let bbytes = (b.len() + be.len()) as f64;
        for &mm in ms_list {
            let ops = 2.0 * (mm as f64) * (n as f64) * (k as f64);
            println!("  --- M = {mm} ---");
            for (ci, c) in cfgs.iter().enumerate() {
                let (kf, sm) = fns[ci];
                let (regs, sp, _) = ctx.func_stats(kf).unwrap_or((-1, -1, -1));
                let mut sum = 0.0f64;
                for r in 0..12 {
                    flush_l2()?;
                    ctx.record_event(ev_s)?;
                    launch_e5(&ctx, kf, ((n / c.bn) as u32, (mm / c.bm) as u32, 1), sm, da, dae, db, dbe, dc, mm, n, k)?;
                    ctx.record_event(ev_e)?; ctx.sync()?;
                    if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                }
                let ms = sum / 10.0;
                println!("    {:26}: {ms:7.4} ms | {:5.1} TFLOPS | {:5.1} GB/s | [r={regs:3} sp={sp:2}B dsm={sm:5}B]",
                         c.name, ops / (ms * 1e9), (bbytes / 1e9) / (ms / 1e3));
            }
        }
        ctx.free(da); ctx.free(dae); ctx.free(db); ctx.free(dbe); ctx.free(dc);
    }
    ctx.free(flush_dev);
    Ok(())
}
