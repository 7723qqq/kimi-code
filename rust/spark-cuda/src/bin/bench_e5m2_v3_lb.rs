use std::ffi::c_void;
use half::f16;
use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::{GgmlType, GgufFile};
use spark_cuda::gpu_lock::GpuLease;

const E2M1_TABLE: [f32; 16] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0,
    -0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -6.0,
];

const E5M2_V3_CU: &str = r#"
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
    return __byte_perm(lut_lo, lut_hi, nib & 0x7777u) ^ sign80_from_nib4(nib);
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

// Static-SMEM + __launch_bounds__(256, MIN_CTA) + ldmatrix + __syncthreads_or!
// Supports X_IS_FP8=0 (MXFP4 x MXFP4) and X_IS_FP8=1 (E5M2 activation x MXFP4 weight — zero A decode!)
template<int BM, int BN, int BK_BLKS, int X_IS_FP8>
__device__ __forceinline__ void gemm_e5_v3_impl(
    const void*    __restrict__ A_ptr,
    const uint8_t* __restrict__ A_exp, // unused when X_IS_FP8==1 (per-tensor scale=1 or caller scales)
    const uint4*   __restrict__ B_fp4,
    const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K
) {
    constexpr int N_WARPS_M = 2, N_WARPS_N = 4, THREADS = 256;
    constexpr int WM = (BM / N_WARPS_M) / 16;
    constexpr int WN = (BN / N_WARPS_N) / 8;
    constexpr int ROW_U32 = BK_BLKS * 8 + 4; // 36 for BK=128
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

    __shared__ __align__(16) uint32_t smA[BM][ROW_U32];
    __shared__ __align__(16) uint32_t smB[BN][ROW_U32];
    __shared__ __align__(8)  uint8_t  smEA[BM];
    __shared__ __align__(8)  uint8_t  smEB[BN];
    __shared__ __align__(8)  uint8_t  smSA[BM][BK_BLKS];
    __shared__ __align__(8)  uint8_t  smSB[BN][BK_BLKS];

    float acc[WM][WN][4];
    #pragma unroll
    for (int i = 0; i < WM; ++i)
        #pragma unroll
        for (int j = 0; j < WN; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r) acc[i][j][r] = 0.0f;

    for (int st = 0; st < k_stages; ++st) {
        int kb0 = st * BK_BLKS;
        int bad = 0;
        if constexpr (!X_IS_FP8) {
            if (tid < BM) {
                int emax = 0, emin = 255;
                #pragma unroll
                for (int b = 0; b < BK_BLKS; ++b) {
                    int e = (int)__ldg(&A_exp[(size_t)(m0 + tid) * k_u4 + kb0 + b]);
                    smSA[tid][b] = (uint8_t)e;
                    if (e > emax) emax = e;
                    if (e < emin) emin = e;
                }
                smEA[tid] = (uint8_t)emax;
                if (emax - emin > 13) bad = 1;
            }
        }
        if (tid < BN) {
            int emax = 0, emin = 255;
            #pragma unroll
            for (int b = 0; b < BK_BLKS; ++b) {
                int e = (int)__ldg(&B_exp[(size_t)(n0 + tid) * k_u4 + kb0 + b]);
                smSB[tid][b] = (uint8_t)e;
                if (e > emax) emax = e;
                if (e < emin) emin = e;
            }
            smEB[tid] = (uint8_t)emax;
            if (emax - emin > 13) bad = 1;
        }
        int fast = !__syncthreads_or(bad);

        if constexpr (X_IS_FP8) {
            // Activations A already stored as E5M2 [M, K/16] uint4 (ZERO decode ALU!)
            const uint4* A_u4 = (const uint4*)A_ptr;
            #pragma unroll
            for (int idx = tid; idx < BM * BK_BLKS * 2; idx += THREADS) {
                int r = idx / (BK_BLKS * 2);
                int c = idx % (BK_BLKS * 2);
                *(uint4*)&smA[r][c * 4] = __ldg(&A_u4[(size_t)(m0 + r) * (k_u4 * 2) + kb0 * 2 + c]);
            }
        } else {
            const uint4* A_fp4 = (const uint4*)A_ptr;
            #pragma unroll
            for (int idx = tid; idx < BM * BK_BLKS; idx += THREADS) {
                int r = idx / BK_BLKS, c = idx % BK_BLKS;
                uint4 v = __ldg(&A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
                uint32_t lo = 0x3E3C3800u, hi = 0x46444240u;
                if (fast) make_e5m2_luts((int)smSA[r][c] - (int)smEA[r], lo, hi);
                uint4* dst = (uint4*)&smA[r][c * 8];
                dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                    fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
                dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                    fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
            }
        }
        #pragma unroll
        for (int idx = tid; idx < BN * BK_BLKS; idx += THREADS) {
            int r = idx / BK_BLKS, c = idx % BK_BLKS;
            uint4 v = __ldg(&B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
            uint32_t lo = 0x3E3C3800u, hi = 0x46444240u;
            if (fast) make_e5m2_luts((int)smSB[r][c] - (int)smEB[r], lo, hi);
            uint4* dst = (uint4*)&smB[r][c * 8];
            dst[0] = make_uint4(fp4x4_to_e5m2x4_scaled(v.x&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.x>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.y&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.y>>16,lo,hi));
            dst[1] = make_uint4(fp4x4_to_e5m2x4_scaled(v.z&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.z>>16,lo,hi),
                                fp4x4_to_e5m2x4_scaled(v.w&0xFFFFu,lo,hi), fp4x4_to_e5m2x4_scaled(v.w>>16,lo,hi));
        }
        __syncthreads();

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
                    int ar = wy * (WM * 16) + i * 16 + (lane & 15);
                    int ac = kb * 8 + ((lane >> 4) * 4);
                    ldmatrix_x4(af[i][0], af[i][1], af[i][2], af[i][3], &smA[ar][ac]);
                }
                #pragma unroll
                for (int j = 0; j < WN; ++j) {
                    int br = wx * (WN * 8) + j * 8 + (lane & 7);
                    int bc = kb * 8 + (((lane >> 3) & 1) * 4);
                    ldmatrix_x2(bf[j][0], bf[j][1], &smB[br][bc]);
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
                if constexpr (X_IS_FP8) { ea[i][0] = 0; ea[i][1] = 0; }
                else {
                    int ar0 = wy * (WM * 16) + i * 16 + gid;
                    ea[i][0] = (int)smEA[ar0] - 127;
                    ea[i][1] = (int)smEA[ar0 + 8] - 127;
                }
            }
            #pragma unroll
            for (int j = 0; j < WN; ++j) {
                int br = wx * (WN * 8) + j * 8 + gid;
                int eb = (int)smEB[br];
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
                    int ar = wy * (WM * 16) + i * 16 + (lane & 15);
                    ldmatrix_x4(af[i][0], af[i][1], af[i][2], af[i][3], &smA[ar][kb * 8 + ((lane >> 4) * 4)]);
                    if constexpr (X_IS_FP8) { ea[i][0] = 0; ea[i][1] = 0; }
                    else {
                        int ar0 = wy * (WM * 16) + i * 16 + gid;
                        ea[i][0] = (int)smSA[ar0][kb] - 127;
                        ea[i][1] = (int)smSA[ar0 + 8][kb] - 127;
                    }
                }
                #pragma unroll
                for (int j = 0; j < WN; ++j) {
                    int br = wx * (WN * 8) + j * 8 + (lane & 7);
                    ldmatrix_x2(bf[j][0], bf[j][1], &smB[br][kb * 8 + (((lane >> 3) & 1) * 4)]);
                    int eb = (int)smSB[wx * (WN * 8) + j * 8 + gid][kb];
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
        if (st + 1 < k_stages) __syncthreads();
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

extern "C" __global__ __launch_bounds__(256, 2) void v3_mx_128x128_bk128_ldm(
    const void* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v3_impl<128, 128, 4, 0>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256, 2) void v3_w4x8_128x128_bk128_ldm(
    const void* A_e5m2, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v3_impl<128, 128, 4, 1>(A_e5m2, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256, 3) void v3_mx_64x128_bk128_ldm(
    const void* A, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v3_impl<64, 128, 4, 0>(A, Ae, B, Be, C, M, N, K); }

extern "C" __global__ __launch_bounds__(256, 3) void v3_w4x8_64x128_bk128_ldm(
    const void* A_e5m2, const uint8_t* Ae, const uint4* B, const uint8_t* Be, float* C, int M, int N, int K
) { gemm_e5_v3_impl<64, 128, 4, 1>(A_e5m2, Ae, B, Be, C, M, N, K); }
"#;

fn f32_to_e5m2(v: f32) -> u8 {
    let bits = v.to_bits();
    let sign = ((bits >> 24) & 0x80) as u8;
    let exp = ((bits >> 23) & 0xFF) as i32 - 127;
    let mant = (bits >> 21) & 0x3; // round-trunc fast check (or proper rne)
    let rem = bits & ((1 << 21) - 1);
    if exp < -14 { return sign; }
    if exp > 15 { return sign | 0x7B; } // clamp to max finite 57344
    let mut e = (exp + 15) as u8;
    let mut m = mant as u8;
    if rem > (1 << 20) || (rem == (1 << 20) && (m & 1) == 1) {
        m += 1;
        if m == 4 { m = 0; e += 1; if e >= 31 { return sign | 0x7B; } }
    }
    sign | (e << 2) | m
}

fn e5m2_to_f32(b: u8) -> f32 {
    let s = if (b & 0x80) != 0 { -1.0f32 } else { 1.0f32 };
    let e = ((b >> 2) & 0x1F) as i32;
    let m = (b & 0x3) as f32;
    if e == 31 { f32::NAN }
    else if e == 0 { s * (m / 4.0) * 2.0f32.powi(-14) }
    else { s * (1.0 + m / 4.0) * 2.0f32.powi(e - 15) }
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
            let scales = &bp[4..16]; let qs = &bp[16..144];
            for g in 0..4 {
                let (sc1, m1) = get_scale_min_k4(g * 2, scales);
                let (sc2, m2) = get_scale_min_k4(g * 2 + 1, scales);
                let (d1, dm1, d2, dm2) = (d * sc1 as f32, dmin * m1 as f32, d * sc2 as f32, dmin * m2 as f32);
                for l in 0..32 {
                    out[r * cols + sb * 256 + g * 64 + l]      = d1 * (qs[g * 32 + l] & 0x0f) as f32 - dm1;
                    out[r * cols + sb * 256 + g * 64 + 32 + l] = d2 * (qs[g * 32 + l] >> 4) as f32 - dm2;
                }
            }
        }
    }
    out
}

fn quant_mxfp4(src: &[f32], rows: usize, cols: usize) -> (Vec<u8>, Vec<u8>) {
    let nb = cols / 32;
    let mut fp4 = vec![0u8; rows * (cols / 2)];
    let mut exp = vec![0u8; rows * nb];
    for r in 0..rows {
        for b in 0..nb {
            let off = r * cols + b * 32;
            let amax = (0..32).map(|i| src[off + i].abs()).fold(0.0f32, f32::max);
            let eb = if amax == 0.0 { 127u8 } else { ((amax / 6.0).log2().ceil() as i32 + 127).clamp(1, 254) as u8 };
            let inv_s = 2.0f32.powi(127 - eb as i32);
            exp[r * nb + b] = eb;
            for i in 0..32 {
                let x = src[off + i] * inv_s;
                let (mut best_c, mut best_d) = (0usize, f32::INFINITY);
                for c in 0..16 { let d = (x - E2M1_TABLE[c]).abs(); if d < best_d { best_d = d; best_c = c; } }
                let bi = r * (cols / 2) + b * 16 + i / 2;
                if i % 2 == 0 { fp4[bi] = best_c as u8; } else { fp4[bi] |= (best_c as u8) << 4; }
            }
        }
    }
    (fp4, exp)
}

fn metrics(got: &[f32], ref_f64: &[f64]) -> (f64, f64) {
    let (mut dot, mut g2, mut r2, mut e2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (&g, &r) in got.iter().zip(ref_f64.iter()) {
        let gf = g as f64;
        dot += gf * r; g2 += gf * gf; r2 += r * r;
        e2 += (gf - r) * (gf - r);
    }
    (dot / (g2.sqrt() * r2.sqrt()).max(1e-30), (e2 / r2.max(1e-30)).sqrt())
}

fn launch_k(ctx: &CudaContext, f: CuFunction, g: (u32, u32, u32), da: u64, dae: u64, db: u64, dbe: u64, dc: u64, m: usize, n: usize, k: usize) -> Result<(), String> {
    let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
    ctx.launch(f, g, (256, 1, 1), 0, &mut [
        (&da as *const u64) as *mut c_void, (&dae as *const u64) as *mut c_void,
        (&db as *const u64) as *mut c_void, (&dbe as *const u64) as *mut c_void,
        (&dc as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
    ])
}

fn main() -> Result<(), String> {
    let _gl = GpuLease::acquire(0, "bench-e5m2-v3-lb")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m = ctx.compile_module(E5M2_V3_CU, "e5m2_v3.cu", &arch)?;
    let f_flush = ctx.get_fn(m, "flush_l2_u4")?;
    let k_mx128 = ctx.get_fn(m, "v3_mx_128x128_bk128_ldm")?;
    let k_w4x8_128 = ctx.get_fn(m, "v3_w4x8_128x128_bk128_ldm")?;
    let k_mx64 = ctx.get_fn(m, "v3_mx_64x128_bk128_ldm")?;
    let k_w4x8_64 = ctx.get_fn(m, "v3_w4x8_64x128_bk128_ldm")?;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;

    println!("SSTC 2.0 E5M2-V3 (__launch_bounds__(256,2/3) + Static SMEM + ldmatrix + W4xX8) | arch={arch}\n");

    // [1] Accuracy check on real Spark-X2.6 blk.0.ffn_gate: compare W_MXFP4 x X_MXFP4 vs W_MXFP4 x X_E5M2 vs Q4_K x FP32!
    {
        let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q4_K_M.gguf")?;
        let (info, bytes) = gguf.read_tensor_bytes("blk.0.ffn_gate.weight")?;
        let (k, n) = (info.dims[0], info.dims[1]);
        let w_f32 = dequant_q4k(&bytes, n, k);
        let (b_fp4, b_exp) = quant_mxfp4(&w_f32, n, k);
        let (mm, nn, kk) = (128usize, 256usize, k);
        let mut seed = 0xabcdef01u64;
        let x_f32: Vec<f32> = (0..(mm * kk)).map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (((seed >> 40) as f32) / (1u32 << 24) as f32 - 0.5) * 2.0
        }).collect();
        let (ax_fp4, ax_exp) = quant_mxfp4(&x_f32, mm, kk);
        let ax_e5: Vec<u8> = x_f32.iter().map(|&v| f32_to_e5m2(v)).collect();
        let mut q4k_ref = vec![0.0f64; mm * nn];
        for r in 0..mm {
            for c in 0..nn {
                let mut s = 0.0f64;
                for i in 0..kk { s += (x_f32[r * kk + i] as f64) * (w_f32[c * k + i] as f64); }
                q4k_ref[r * nn + c] = s;
            }
        }
        let da_fp4 = ctx.alloc(ax_fp4.len())?; ctx.htod_sync(da_fp4, &ax_fp4)?;
        let da_e5 = ctx.alloc(ax_e5.len())?; ctx.htod_sync(da_e5, &ax_e5)?;
        let dae = ctx.alloc(ax_exp.len())?; ctx.htod_sync(dae, &ax_exp)?;
        let db = ctx.alloc(nn * (kk / 2))?; ctx.htod_sync(db, &b_fp4[..nn * (kk / 2)])?;
        let dbe = ctx.alloc(nn * (kk / 32))?; ctx.htod_sync(dbe, &b_exp[..nn * (kk / 32)])?;
        let dc = ctx.alloc(mm * nn * 4)?;
        let mut hc = vec![0u8; mm * nn * 4];
        println!("[1] Real Spark-X2.6 blk.0.ffn_gate Accuracy (vs exact Q4_K x FP32):");
        for (name, kf, g, dap) in [
            ("W_MXFP4 x X_MXFP4 (128x128)", k_mx128,   ((nn/128) as u32, (mm/128) as u32, 1), da_fp4),
            ("W_MXFP4 x X_E5M2  (128x128)", k_w4x8_128,((nn/128) as u32, (mm/128) as u32, 1), da_e5),
            ("W_MXFP4 x X_E5M2  (64x128)",  k_w4x8_64, ((nn/128) as u32, (mm/64) as u32, 1),  da_e5),
        ] {
            ctx.zero_async(dc, mm * nn * 4)?;
            launch_k(&ctx, kf, g, dap, dae, db, dbe, dc, mm, nn, kk)?;
            ctx.sync()?; ctx.dtoh_sync(&mut hc, dc)?;
            let got: Vec<f32> = hc.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
            let (cos, rl2) = metrics(&got, &q4k_ref);
            let (r, sp, sm) = ctx.func_stats(kf).unwrap_or((-1,-1,-1));
            println!("  {name:30}: cos={cos:.6} rel_l2={rl2:.4} | [r={r:3} sp={sp:2}B sm={sm:5}B]");
        }
        let x_e5_dq_cos = metrics(&ax_e5.iter().map(|&b| e5m2_to_f32(b)).collect::<Vec<_>>(), &x_f32.iter().map(|&v| v as f64).collect::<Vec<_>>());
        println!("  (X_f32 -> X_E5M2 alone: cos={:.6} rel_l2={:.4})", x_e5_dq_cos.0, x_e5_dq_cos.1);
        ctx.free(da_fp4); ctx.free(da_e5); ctx.free(dae); ctx.free(db); ctx.free(dbe); ctx.free(dc);
    }

    // [2] Cold-L2 benchmarks!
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
        println!("\n[2] Cold-L2 E5M2-V3 — {label}:");
        let max_m = *ms_list.iter().max().unwrap();
        let mut seed = 0x13579bdfu64;
        let mut rand_b = |len: usize| -> Vec<u8> {
            (0..len).map(|_| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); seed as u8 }).collect()
        };
        let a_fp4 = rand_b(max_m * (k / 2));
        let a_e5: Vec<u8> = (0..(max_m * k)).map(|i| f32_to_e5m2(((i % 13) as f32 - 6.0) * 0.25)).collect();
        let b_fp4 = rand_b(n * (k / 2));
        let a_exp: Vec<u8> = (0..(max_m * (k / 32))).map(|i| 125 + ((i % 5) as u8)).collect();
        let b_exp: Vec<u8> = (0..(n * (k / 32))).map(|i| 125 + ((i % 5) as u8)).collect();
        let da_fp4 = ctx.alloc(a_fp4.len())?; ctx.htod_sync(da_fp4, &a_fp4)?;
        let da_e5 = ctx.alloc(a_e5.len())?; ctx.htod_sync(da_e5, &a_e5)?;
        let dae = ctx.alloc(a_exp.len())?; ctx.htod_sync(dae, &a_exp)?;
        let db = ctx.alloc(b_fp4.len())?; ctx.htod_sync(db, &b_fp4)?;
        let dbe = ctx.alloc(b_exp.len())?; ctx.htod_sync(dbe, &b_exp)?;
        let dc = ctx.alloc(max_m * n * 4)?;
        let bbytes = (b_fp4.len() + b_exp.len()) as f64;
        for &mm in ms_list {
            let ops = 2.0 * (mm as f64) * (n as f64) * (k as f64);
            println!("  --- M = {mm} ---");
            for (name, kf, g, dap) in [
                ("v3 MXFP4 128x128 (2CTA LDM)", k_mx128,   ((n/128) as u32, (mm/128) as u32, 1), da_fp4),
                ("v3 W4xX8 128x128 (2CTA LDM)", k_w4x8_128,((n/128) as u32, (mm/128) as u32, 1), da_e5),
                ("v3 MXFP4 64x128  (3CTA LDM)", k_mx64,    ((n/128) as u32, (mm/64) as u32, 1),  da_fp4),
                ("v3 W4xX8 64x128  (3CTA LDM)", k_w4x8_64, ((n/128) as u32, (mm/64) as u32, 1),  da_e5),
            ] {
                let (regs, sp, sm) = ctx.func_stats(kf).unwrap_or((-1,-1,-1));
                let mut sum = 0.0f64;
                for r in 0..12 {
                    flush_l2()?;
                    ctx.record_event(ev_s)?;
                    launch_k(&ctx, kf, g, dap, dae, db, dbe, dc, mm, n, k)?;
                    ctx.record_event(ev_e)?; ctx.sync()?;
                    if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                }
                let ms = sum / 10.0;
                println!("    {name:28}: {ms:7.4} ms | {:5.1} TFLOPS | {:5.1} GB/s | [r={regs:3} sp={sp:2}B sm={sm:5}B]",
                         ops / (ms * 1e9), (bbytes / 1e9) / (ms / 1e3));
            }
        }
        ctx.free(da_fp4); ctx.free(da_e5); ctx.free(dae); ctx.free(db); ctx.free(dbe); ctx.free(dc);
    }
    ctx.free(flush_dev);
    Ok(())
}
