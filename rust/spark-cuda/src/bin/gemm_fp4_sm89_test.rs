use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

use libloading::Library;
use spark_cuda::KERNELS_CU;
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

const SSTC2_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

// =========================================================================
// Low-level SM89 synthetic decode primitives
// =========================================================================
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

__device__ __forceinline__ uint32_t e4m3x2_to_f16x2(uint16_t e2) {
    uint32_t h2;
    asm volatile("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"(e2));
    return h2;
}

__device__ __forceinline__ uint32_t fp4x2_to_f16x2(uint32_t nib2) {
    uint32_t e = fp4x4_to_e4m3x4(nib2);
    return e4m3x2_to_f16x2((uint16_t)e);
}

__device__ __forceinline__ float fp16_bits_to_f32(uint16_t h) {
    float f;
    asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h));
    return f;
}

// Converts two packed E4M3FN scale bytes (lo, hi) to exact FP32 pair via SM89 FP8->FP16 HW cvt.
__device__ __forceinline__ void e4m3x2_to_f32x2(uint16_t e2, float& f0, float& f1) {
    uint32_t h2 = e4m3x2_to_f16x2(e2);
    f0 = fp16_bits_to_f32((uint16_t)(h2 & 0xFFFFu));
    f1 = fp16_bits_to_f32((uint16_t)(h2 >> 16));
}

__device__ __forceinline__ float e4m3_to_f32(uint8_t e) {
    uint32_t h2 = e4m3x2_to_f16x2((uint16_t)e);
    return fp16_bits_to_f32((uint16_t)(h2 & 0xFFFFu));
}

__device__ __forceinline__ float pow2_exp_f32(int biased_e) {
    return __uint_as_float((uint32_t)biased_e << 23);
}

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

// =========================================================================
// SM89 Tensor Core MMA wrappers
// =========================================================================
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

__device__ __forceinline__ void mma_m16n8k32_s8_acc(
    int32_t& d0, int32_t& d1, int32_t& d2, int32_t& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1,
    int32_t c0, int32_t c1, int32_t c2, int32_t c3
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
          "r"(c0), "r"(c1), "r"(c2), "r"(c3)
    );
}

__device__ __forceinline__ void mma_m16n8k16_s8(
    int32_t& d0, int32_t& d1, int32_t& d2, int32_t& d3,
    uint32_t a0, uint32_t a1,
    uint32_t b0
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0, %1, %2, %3}, {%4, %5}, {%6}, {%7, %8, %9, %10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1),
          "r"(b0),
          "r"(0), "r"(0), "r"(0), "r"(0)
    );
}

__device__ __forceinline__ void mma_m16n8k16_s8_acc(
    int32_t& d0, int32_t& d1, int32_t& d2, int32_t& d3,
    uint32_t a0, uint32_t a1,
    uint32_t b0,
    int32_t c0, int32_t c1, int32_t c2, int32_t c3
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0, %1, %2, %3}, {%4, %5}, {%6}, {%7, %8, %9, %10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1),
          "r"(b0),
          "r"(c0), "r"(c1), "r"(c2), "r"(c3)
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
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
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
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
          "f"(c0), "f"(c1), "f"(c2), "f"(c3)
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
          "f"(0.0f), "f"(0.0f), "f"(0.0f), "f"(0.0f)
    );
}

__device__ __forceinline__ void mma_m16n8k32_e4m3_acc(
    float& d0, float& d1, float& d2, float& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1,
    float c0, float c1, float c2, float c3
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=f"(d0), "=f"(d1), "=f"(d2), "=f"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3),
          "r"(b0), "r"(b1),
          "f"(c0), "f"(c1), "f"(c2), "f"(c3)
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

__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t smem_u32 = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(smem_u32), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// =========================================================================
// [1] Minimal PTX audit probe kernels (isolated instruction sequences)
// =========================================================================
extern "C" __global__ void probe_fp4x4_to_s8x4(const uint32_t* in, uint32_t* out) {
    out[0] = fp4x4_to_s8x4(in[0]);
}
extern "C" __global__ void probe_fp4x4_to_e4m3x4(const uint32_t* in, uint32_t* out) {
    out[0] = fp4x4_to_e4m3x4(in[0]);
}
extern "C" __global__ void probe_fp4x2_to_f16x2(const uint32_t* in, uint32_t* out) {
    out[0] = fp4x2_to_f16x2(in[0]);
}
extern "C" __global__ void probe_e4m3_to_f32_hw(const uint16_t* in, float* out) {
    float a, b;
    e4m3x2_to_f32x2(in[0], a, b);
    out[0] = a;
    out[1] = b;
}
extern "C" __global__ void probe_mma_k16_s8(const uint32_t* a, const uint32_t* b, int32_t* d) {
    int32_t d0, d1, d2, d3;
    mma_m16n8k16_s8(d0, d1, d2, d3, a[0], a[1], b[0]);
    d[0] = d0; d[1] = d1; d[2] = d2; d[3] = d3;
}
extern "C" __global__ void probe_mma_k32_s8(const uint32_t* a, const uint32_t* b, int32_t* d) {
    int32_t d0, d1, d2, d3;
    mma_m16n8k32_s8(d0, d1, d2, d3, a[0], a[1], a[2], a[3], b[0], b[1]);
    d[0] = d0; d[1] = d1; d[2] = d2; d[3] = d3;
}

// =========================================================================
// Helpers: L2 flush & streaming bandwidth ceiling
// =========================================================================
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
// [2] Exhaustive decoder unit test kernels
// =========================================================================
extern "C" __global__ void test_fp4_decoders(
    int8_t* out_s8, uint8_t* out_e4m3, uint16_t* out_f16, int8_t* out_qh, int8_t* out_ql
) {
    if (threadIdx.x != 0 || blockIdx.x != 0) return;
    for (int g = 0; g < 4; ++g) {
        uint32_t nib = (uint32_t)(g*4 + 0) | ((uint32_t)(g*4 + 1) << 4)
                     | ((uint32_t)(g*4 + 2) << 8) | ((uint32_t)(g*4 + 3) << 12);
        uint32_t s8 = fp4x4_to_s8x4(nib);
        uint32_t e8 = fp4x4_to_e4m3x4(nib);
        uint32_t h0 = e4m3x2_to_f16x2((uint16_t)(e8 & 0xFFFFu));
        uint32_t h1 = e4m3x2_to_f16x2((uint16_t)(e8 >> 16));
        uint32_t qh = 0, ql = 0;
        fp4x8_to_s4x8_planes(nib, qh, ql);
        for (int b = 0; b < 4; ++b) {
            out_s8[g * 4 + b] = (int8_t)((s8 >> (b * 8)) & 0xFFu);
            out_e4m3[g * 4 + b] = (uint8_t)((e8 >> (b * 8)) & 0xFFu);
            out_f16[g * 4 + b] = (uint16_t)(((b < 2) ? (h0 >> (b * 16)) : (h1 >> ((b - 2) * 16))) & 0xFFFFu);
            int hh = (int)((qh >> (b * 4)) & 0xFu);
            if (hh >= 8) hh -= 16;
            int ll = (int)((ql >> (b * 4)) & 0xFu);
            if (ll >= 8) ll -= 16;
            out_qh[g * 4 + b] = (int8_t)hh;
            out_ql[g * 4 + b] = (int8_t)ll;
        }
    }
}

extern "C" __global__ void test_e4m3_scale_lut(float* out_f32) {
    int i = threadIdx.x;
    if (i < 256) out_f32[i] = e4m3_to_f32((uint8_t)i);
}

// =========================================================================
// [3A] Bit-exact INT32 block partial-sum verification kernels
// Dumps P[m, n, block] = sum_{i=0}^{BS-1} qA[m, block, i] * qB[n, block, i]
// =========================================================================
extern "C" __global__ __launch_bounds__(256) void verify_partials_k32_s8(
    const uint4* __restrict__ A_fp4, const uint4* __restrict__ B_fp4,
    int32_t* __restrict__ P_out, int M, int N, int K
) {
    const int k_blks = K >> 5;
    const int m0 = blockIdx.y * 16;
    const int n0 = blockIdx.x * 8;
    const int lane = threadIdx.x & 31;
    const int gid = lane >> 2;
    const int t = lane & 3;
    const int kb = blockIdx.z;
    if (threadIdx.x >= 32) return;

    const uint16_t* a0p = (const uint16_t*)(A_fp4 + (size_t)(m0 + gid) * k_blks + kb);
    const uint16_t* a1p = (const uint16_t*)(A_fp4 + (size_t)(m0 + gid + 8) * k_blks + kb);
    const uint16_t* bp  = (const uint16_t*)(B_fp4 + (size_t)(n0 + gid) * k_blks + kb);
    int32_t d0, d1, d2, d3;
    mma_m16n8k32_s8(
        d0, d1, d2, d3,
        fp4x4_to_s8x4(a0p[t]), fp4x4_to_s8x4(a1p[t]),
        fp4x4_to_s8x4(a0p[t + 4]), fp4x4_to_s8x4(a1p[t + 4]),
        fp4x4_to_s8x4(bp[t]), fp4x4_to_s8x4(bp[t + 4])
    );
    int r0 = m0 + gid, r1 = r0 + 8, c0 = n0 + 2 * t;
    P_out[((size_t)r0 * N + c0) * k_blks + kb] = d0;
    P_out[((size_t)r0 * N + c0 + 1) * k_blks + kb] = d1;
    P_out[((size_t)r1 * N + c0) * k_blks + kb] = d2;
    P_out[((size_t)r1 * N + c0 + 1) * k_blks + kb] = d3;
}

extern "C" __global__ __launch_bounds__(256) void verify_partials_k16_s8(
    const uint4* __restrict__ A_fp4, const uint4* __restrict__ B_fp4,
    int32_t* __restrict__ P_out, int M, int N, int K
) {
    const int k_blks16 = K >> 4;
    const int m0 = blockIdx.y * 16;
    const int n0 = blockIdx.x * 8;
    const int kb16 = blockIdx.z;
    const int lane = threadIdx.x & 31;
    const int gid = lane >> 2;
    const int t = lane & 3;
    if (threadIdx.x >= 32) return;

    // Each K=16 block = 8 bytes = 4 uint16_t
    const uint16_t* a0p = (const uint16_t*)((const uint8_t*)A_fp4 + ((size_t)(m0 + gid) * k_blks16 + kb16) * 8);
    const uint16_t* a1p = (const uint16_t*)((const uint8_t*)A_fp4 + ((size_t)(m0 + gid + 8) * k_blks16 + kb16) * 8);
    const uint16_t* bp  = (const uint16_t*)((const uint8_t*)B_fp4 + ((size_t)(n0 + gid) * k_blks16 + kb16) * 8);
    int32_t d0, d1, d2, d3;
    mma_m16n8k16_s8(
        d0, d1, d2, d3,
        fp4x4_to_s8x4(a0p[t]), fp4x4_to_s8x4(a1p[t]),
        fp4x4_to_s8x4(bp[t])
    );
    int r0 = m0 + gid, r1 = r0 + 8, c0 = n0 + 2 * t;
    P_out[((size_t)r0 * N + c0) * k_blks16 + kb16] = d0;
    P_out[((size_t)r0 * N + c0 + 1) * k_blks16 + kb16] = d1;
    P_out[((size_t)r1 * N + c0) * k_blks16 + kb16] = d2;
    P_out[((size_t)r1 * N + c0 + 1) * k_blks16 + kb16] = d3;
}

// =========================================================================
// [4] Pure In-Register Microbenchmarks (ILP=8 and ILP=2, dense SM89!)
// =========================================================================
extern "C" __global__ __launch_bounds__(256) void peak_k32_s8_ilp8(float* out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0 = fp4x4_to_s8x4(tid ^ 0x1357u), a1 = fp4x4_to_s8x4(tid ^ 0x2468u);
    uint32_t a2 = fp4x4_to_s8x4(tid ^ 0x3579u), a3 = fp4x4_to_s8x4(tid ^ 0x468au);
    uint32_t b0 = fp4x4_to_s8x4(tid ^ 0x0532u), b1 = fp4x4_to_s8x4(tid ^ 0x0641u);
    int32_t acc[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            mma_m16n8k32_s8_acc(acc[k][0], acc[k][1], acc[k][2], acc[k][3],
                                a0, a1, a2, a3, b0, b1,
                                acc[k][0], acc[k][1], acc[k][2], acc[k][3]);
        }
        a0 ^= (uint32_t)(acc[0][0] & 1);
    }
    int32_t s = 0;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = (float)s;
}

extern "C" __global__ __launch_bounds__(256) void peak_k16_s8_ilp8(float* out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0 = fp4x4_to_s8x4(tid ^ 0x1357u), a1 = fp4x4_to_s8x4(tid ^ 0x2468u);
    uint32_t b0 = fp4x4_to_s8x4(tid ^ 0x0532u);
    int32_t acc[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            mma_m16n8k16_s8_acc(acc[k][0], acc[k][1], acc[k][2], acc[k][3],
                                a0, a1, b0,
                                acc[k][0], acc[k][1], acc[k][2], acc[k][3]);
        }
        a0 ^= (uint32_t)(acc[0][0] & 1);
    }
    int32_t s = 0;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = (float)s;
}

// Dual K16 MMA interleaved (models two independent NVFP4 blocks per K32 step)
extern "C" __global__ __launch_bounds__(256) void peak_k16_s8_dual_pipe(float* out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0 = fp4x4_to_s8x4(tid ^ 0x1357u), a1 = fp4x4_to_s8x4(tid ^ 0x2468u);
    uint32_t a2 = fp4x4_to_s8x4(tid ^ 0x3579u), a3 = fp4x4_to_s8x4(tid ^ 0x468au);
    uint32_t b0 = fp4x4_to_s8x4(tid ^ 0x0532u), b1 = fp4x4_to_s8x4(tid ^ 0x0641u);
    int32_t acc0[4][4] = {};
    int32_t acc1[4][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 4; ++k) {
            mma_m16n8k16_s8_acc(acc0[k][0], acc0[k][1], acc0[k][2], acc0[k][3],
                                a0, a1, b0,
                                acc0[k][0], acc0[k][1], acc0[k][2], acc0[k][3]);
            mma_m16n8k16_s8_acc(acc1[k][0], acc1[k][1], acc1[k][2], acc1[k][3],
                                a2, a3, b1,
                                acc1[k][0], acc1[k][1], acc1[k][2], acc1[k][3]);
        }
        a0 ^= (uint32_t)(acc0[0][0] & 1);
    }
    int32_t s = 0;
    for (int k = 0; k < 4; ++k) s += acc0[k][0] + acc0[k][1] + acc0[k][2] + acc0[k][3]
                                   + acc1[k][0] + acc1[k][1] + acc1[k][2] + acc1[k][3];
    if (tid == 0) out[0] = (float)s;
}

// K32 s8 WITH PRMT+LOP3 decode + UE8M0 pow2 FFMA per 8 tiles
extern "C" __global__ __launch_bounds__(256) void peak_mxfp4_k32_s8_dec_fma(float* out, int iters) {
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

// Dual K16 NVFP4 WITH PRMT+LOP3 decode + E4M3 HW scale decode + dual FFMA
extern "C" __global__ __launch_bounds__(256) void peak_nvfp4_k16_s8_dual_dec_fma(float* out, int iters) {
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
        float sa0, sa1, sb0, sb1;
        e4m3x2_to_f32x2((uint16_t)(0x3838u ^ (it & 0x0F0Fu)), sa0, sa1);
        e4m3x2_to_f32x2((uint16_t)(0x3C34u ^ ((it >> 1) & 0x0F0Fu)), sb0, sb1);
        float sc0 = sa0 * sb0;
        float sc1 = sa1 * sb1;
        #pragma unroll
        for (int i = 0; i < 2; ++i)
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                int32_t c0, c1, c2, c3, d0, d1, d2, d3;
                mma_m16n8k16_s8(c0, c1, c2, c3, af[i][0], af[i][1], bf[j][0]);
                mma_m16n8k16_s8(d0, d1, d2, d3, af[i][2], af[i][3], bf[j][1]);
                acc[i][j][0] = fmaf((float)c0, sc0, acc[i][j][0]);
                acc[i][j][1] = fmaf((float)c1, sc0, acc[i][j][1]);
                acc[i][j][2] = fmaf((float)c2, sc0, acc[i][j][2]);
                acc[i][j][3] = fmaf((float)c3, sc0, acc[i][j][3]);
                acc[i][j][0] = fmaf((float)d0, sc1, acc[i][j][0]);
                acc[i][j][1] = fmaf((float)d1, sc1, acc[i][j][1]);
                acc[i][j][2] = fmaf((float)d2, sc1, acc[i][j][2]);
                acc[i][j][3] = fmaf((float)d3, sc1, acc[i][j][3]);
            }
    }
    float s = 0.0f;
    for (int i = 0; i < 2; ++i)
        for (int j = 0; j < 4; ++j)
            s += acc[i][j][0] + acc[i][j][1] + acc[i][j][2] + acc[i][j][3];
    if (tid == 0) out[0] = s;
}

extern "C" __global__ __launch_bounds__(256) void peak_k16_f16_ilp8(float* out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0 = fp4x2_to_f16x2(tid ^ 0x13u), a1 = fp4x2_to_f16x2(tid ^ 0x24u);
    uint32_t a2 = fp4x2_to_f16x2(tid ^ 0x35u), a3 = fp4x2_to_f16x2(tid ^ 0x46u);
    uint32_t b0 = fp4x2_to_f16x2(tid ^ 0x57u), b1 = fp4x2_to_f16x2(tid ^ 0x68u);
    float acc[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            mma_m16n8k16_f16_acc(acc[k][0], acc[k][1], acc[k][2], acc[k][3],
                                 a0, a1, a2, a3, b0, b1,
                                 acc[k][0], acc[k][1], acc[k][2], acc[k][3]);
        }
        a0 ^= (uint32_t)(acc[0][0] > 1e9f);
    }
    float s = 0.0f;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = s;
}

extern "C" __global__ __launch_bounds__(256) void peak_k32_e4m3_ilp8(float* out, int iters) {
    uint32_t tid = threadIdx.x + blockIdx.x * blockDim.x;
    uint32_t a0 = fp4x4_to_e4m3x4(tid ^ 0x1357u), a1 = fp4x4_to_e4m3x4(tid ^ 0x2468u);
    uint32_t a2 = fp4x4_to_e4m3x4(tid ^ 0x3579u), a3 = fp4x4_to_e4m3x4(tid ^ 0x468au);
    uint32_t b0 = fp4x4_to_e4m3x4(tid ^ 0x0532u), b1 = fp4x4_to_e4m3x4(tid ^ 0x0641u);
    float acc[8][4] = {};
    for (int it = 0; it < iters; ++it) {
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            mma_m16n8k32_e4m3_acc(acc[k][0], acc[k][1], acc[k][2], acc[k][3],
                                  a0, a1, a2, a3, b0, b1,
                                  acc[k][0], acc[k][1], acc[k][2], acc[k][3]);
        }
        a0 ^= (uint32_t)(acc[0][0] > 1e9f);
    }
    float s = 0.0f;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = s;
}

extern "C" __global__ __launch_bounds__(256) void peak_k64_s4_ilp8(float* out, int iters) {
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
        }
        a0 ^= (uint32_t)(acc[0][0] & 1);
    }
    int32_t s = 0;
    for (int k = 0; k < 8; ++k) s += acc[k][0] + acc[k][1] + acc[k][2] + acc[k][3];
    if (tid == 0) out[0] = (float)s;
}

// =========================================================================
// [5] Double-Buffered cp.async Tiled GEMM Suite (fair apples-to-apples!)
//   Tile: BM=64, BN=128, BK=128 (4 x K32 = 8 x K16 per cp.async stage!)
//   8 warps (256 threads), each warp owns 32x32 = 2x4 m16n8 tiles.
//   MODE:
//     0 = MXFP4-B32  s8   m16n8k32 (UE8M0 scale)
//     1 = MXFP4-B32  e4m3 m16n8k32 (UE8M0 scale)
//     2 = MXFP4-B32  fp16 m16n8k16 x2 (UE8M0 scale)
//     3 = NVFP4-B16  s8   m16n8k16 imm  (E4M3 scale per K16 + global scale)
//     4 = NVFP4-B16  s8   m16n8k16 dual (2 independent K16 interleaved + E4M3 dual scale + global scale)
//     5 = NVFP4-B16  fp16 m16n8k16 (E4M3 scale per K16 + global scale)
// =========================================================================
template<int MODE, int BM, int BN>
__device__ __forceinline__ void gemm_sstc2_bk128_impl(
    const uint4*   __restrict__ A_fp4, // [M, K/32] uint4 (16B per 32 FP4 elems)
    const uint8_t* __restrict__ A_exp, // [M, K/32] (B32) or [M, K/16] (B16)
    const uint4*   __restrict__ B_fp4, // [N, K/32] uint4
    const uint8_t* __restrict__ B_exp, // [N, K/32] (B32) or [N, K/16] (B16)
    float* __restrict__ C,
    int M, int N, int K,
    float global_scale
) {
    static_assert((BM == 64 && BN == 128) || (BM == 32 && BN == 32), "unsupported tile");
    constexpr bool IS_B16 = (MODE == 3 || MODE == 4 || MODE == 5);
    constexpr int S_PER_STAGE = IS_B16 ? 8 : 4; // 8 K16 blocks or 4 K32 blocks per BK=128
    constexpr int N_WARPS_M = (BM == 64) ? 2 : 2;
    constexpr int N_WARPS_N = (BN == 128) ? 4 : 2;
    constexpr int THREADS = N_WARPS_M * N_WARPS_N * 32;
    constexpr int WM_TILES = (BM / N_WARPS_M) / 16; // 2 (BM=64) or 1 (BM=32)
    constexpr int WN_TILES = (BN / N_WARPS_N) / 8;  // 4 (BN=128) or 2 (BN=32)

    const int k_u4 = K >> 5;       // number of K=32 blocks
    const int k_stages = K >> 7;   // number of BK=128 stages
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

    // 2-stage double buffer, swizzled across 4 K32 u4 slots: slot = kb ^ (row & 3)
    __shared__ __align__(16) uint4   smA[2][BM][4];
    __shared__ __align__(16) uint4   smB[2][BN][4];
    __shared__ __align__(16) uint8_t smSA[2][BM][S_PER_STAGE];
    __shared__ __align__(16) uint8_t smSB[2][BN][S_PER_STAGE];

    float acc[WM_TILES][WN_TILES][4];
    #pragma unroll
    for (int i = 0; i < WM_TILES; ++i)
        #pragma unroll
        for (int j = 0; j < WN_TILES; ++j)
            #pragma unroll
            for (int r = 0; r < 4; ++r)
                acc[i][j][r] = 0.0f;

    auto issue_stage = [&](int st, int stage_buf) {
        int kb0 = st * 4;
        #pragma unroll
        for (int idx = tid; idx < BM * 4; idx += THREADS) {
            int r = idx >> 2, c = idx & 3;
            cp_async_16b(&smA[stage_buf][r][c ^ (r & 3)], &A_fp4[(size_t)(m0 + r) * k_u4 + kb0 + c]);
        }
        #pragma unroll
        for (int idx = tid; idx < BN * 4; idx += THREADS) {
            int r = idx >> 2, c = idx & 3;
            cp_async_16b(&smB[stage_buf][r][c ^ (r & 3)], &B_fp4[(size_t)(n0 + r) * k_u4 + kb0 + c]);
        }
        cp_async_commit();
        // Load scales synchronously into stage_buf (tiny: 256..1024 B)
        if constexpr (IS_B16) {
            for (int idx = tid; idx < BM; idx += THREADS) {
                *(uint2*)(&smSA[stage_buf][idx][0]) = *(const uint2*)(&A_exp[(size_t)(m0 + idx) * k_sc_stride + st * 8]);
            }
            for (int idx = tid; idx < BN; idx += THREADS) {
                *(uint2*)(&smSB[stage_buf][idx][0]) = *(const uint2*)(&B_exp[(size_t)(n0 + idx) * k_sc_stride + st * 8]);
            }
        } else {
            for (int idx = tid; idx < BM; idx += THREADS) {
                *(uint32_t*)(&smSA[stage_buf][idx][0]) = *(const uint32_t*)(&A_exp[(size_t)(m0 + idx) * k_sc_stride + st * 4]);
            }
            for (int idx = tid; idx < BN; idx += THREADS) {
                *(uint32_t*)(&smSB[stage_buf][idx][0]) = *(const uint32_t*)(&B_exp[(size_t)(n0 + idx) * k_sc_stride + st * 4]);
            }
        }
    };

    if (k_stages > 0) issue_stage(0, 0);
    for (int st = 0; st < k_stages; ++st) {
        int cur = st & 1;
        int nxt = cur ^ 1;
        if (st + 1 < k_stages) {
            issue_stage(st + 1, nxt);
            cp_async_wait<1>();
        } else {
            cp_async_wait<0>();
        }
        __syncthreads();

        #pragma unroll
        for (int kb = 0; kb < 4; ++kb) {
            if constexpr (MODE == 0 || MODE == 1) {
                // MXFP4-B32 s8 or e4m3
                uint32_t af[WM_TILES][4];
                int ea[WM_TILES][2];
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                    int ar1 = ar0 + 8;
                    ea[i][0] = (int)smSA[cur][ar0][kb];
                    ea[i][1] = (int)smSA[cur][ar1][kb];
                    const uint16_t* p0 = (const uint16_t*)&smA[cur][ar0][kb ^ (ar0 & 3)];
                    const uint16_t* p1 = (const uint16_t*)&smA[cur][ar1][kb ^ (ar1 & 3)];
                    if constexpr (MODE == 0) {
                        af[i][0] = fp4x4_to_s8x4(p0[t]);
                        af[i][1] = fp4x4_to_s8x4(p1[t]);
                        af[i][2] = fp4x4_to_s8x4(p0[t + 4]);
                        af[i][3] = fp4x4_to_s8x4(p1[t + 4]);
                    } else {
                        af[i][0] = fp4x4_to_e4m3x4(p0[t]);
                        af[i][1] = fp4x4_to_e4m3x4(p1[t]);
                        af[i][2] = fp4x4_to_e4m3x4(p0[t + 4]);
                        af[i][3] = fp4x4_to_e4m3x4(p1[t + 4]);
                    }
                }
                uint32_t bf[WN_TILES][2];
                int eb_bc[WN_TILES][2];
                #pragma unroll
                for (int j = 0; j < WN_TILES; ++j) {
                    int br = wx * (WN_TILES * 8) + j * 8 + gid;
                    int eb = (int)smSB[cur][br][kb];
                    eb_bc[j][0] = __shfl_sync(0xffffffffu, eb, (2 * t) * 4);
                    eb_bc[j][1] = __shfl_sync(0xffffffffu, eb, (2 * t + 1) * 4);
                    const uint16_t* q = (const uint16_t*)&smB[cur][br][kb ^ (br & 3)];
                    if constexpr (MODE == 0) {
                        bf[j][0] = fp4x4_to_s8x4(q[t]);
                        bf[j][1] = fp4x4_to_s8x4(q[t + 4]);
                    } else {
                        bf[j][0] = fp4x4_to_e4m3x4(q[t]);
                        bf[j][1] = fp4x4_to_e4m3x4(q[t + 4]);
                    }
                }
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    #pragma unroll
                    for (int j = 0; j < WN_TILES; ++j) {
                        if constexpr (MODE == 0) {
                            int32_t c0, c1, c2, c3;
                            mma_m16n8k32_s8(c0, c1, c2, c3, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                            acc[i][j][0] = fmaf((float)c0, pow2_exp_f32(ea[i][0] + eb_bc[j][0] - 129), acc[i][j][0]);
                            acc[i][j][1] = fmaf((float)c1, pow2_exp_f32(ea[i][0] + eb_bc[j][1] - 129), acc[i][j][1]);
                            acc[i][j][2] = fmaf((float)c2, pow2_exp_f32(ea[i][1] + eb_bc[j][0] - 129), acc[i][j][2]);
                            acc[i][j][3] = fmaf((float)c3, pow2_exp_f32(ea[i][1] + eb_bc[j][1] - 129), acc[i][j][3]);
                        } else {
                            float c0, c1, c2, c3;
                            mma_m16n8k32_e4m3(c0, c1, c2, c3, af[i][0], af[i][1], af[i][2], af[i][3], bf[j][0], bf[j][1]);
                            acc[i][j][0] = fmaf(c0, pow2_exp_f32(ea[i][0] + eb_bc[j][0] - 127), acc[i][j][0]);
                            acc[i][j][1] = fmaf(c1, pow2_exp_f32(ea[i][0] + eb_bc[j][1] - 127), acc[i][j][1]);
                            acc[i][j][2] = fmaf(c2, pow2_exp_f32(ea[i][1] + eb_bc[j][0] - 127), acc[i][j][2]);
                            acc[i][j][3] = fmaf(c3, pow2_exp_f32(ea[i][1] + eb_bc[j][1] - 127), acc[i][j][3]);
                        }
                    }
                }
            } else if constexpr (MODE == 3 || MODE == 4) {
                // NVFP4-B16 using TWO m16n8k16.s8 per K=32 slice with independent E4M3 scales!
                uint32_t af[WM_TILES][4];
                float sa0[WM_TILES][2], sa1[WM_TILES][2];
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                    int ar1 = ar0 + 8;
                    uint16_t ae0 = *(const uint16_t*)&smSA[cur][ar0][kb * 2];
                    uint16_t ae1 = *(const uint16_t*)&smSA[cur][ar1][kb * 2];
                    e4m3x2_to_f32x2(ae0, sa0[i][0], sa1[i][0]);
                    e4m3x2_to_f32x2(ae1, sa0[i][1], sa1[i][1]);
                    const uint16_t* p0 = (const uint16_t*)&smA[cur][ar0][kb ^ (ar0 & 3)];
                    const uint16_t* p1 = (const uint16_t*)&smA[cur][ar1][kb ^ (ar1 & 3)];
                    af[i][0] = fp4x4_to_s8x4(p0[t]);
                    af[i][1] = fp4x4_to_s8x4(p1[t]);
                    af[i][2] = fp4x4_to_s8x4(p0[t + 4]);
                    af[i][3] = fp4x4_to_s8x4(p1[t + 4]);
                }
                uint32_t bf[WN_TILES][2];
                float sb0[WN_TILES][2], sb1[WN_TILES][2];
                #pragma unroll
                for (int j = 0; j < WN_TILES; ++j) {
                    int br = wx * (WN_TILES * 8) + j * 8 + gid;
                    uint32_t be_pair = (uint32_t)*(const uint16_t*)&smSB[cur][br][kb * 2];
                    uint16_t bc0 = (uint16_t)__shfl_sync(0xffffffffu, be_pair, (2 * t) * 4);
                    uint16_t bc1 = (uint16_t)__shfl_sync(0xffffffffu, be_pair, (2 * t + 1) * 4);
                    e4m3x2_to_f32x2(bc0, sb0[j][0], sb1[j][0]);
                    e4m3x2_to_f32x2(bc1, sb0[j][1], sb1[j][1]);
                    const uint16_t* q = (const uint16_t*)&smB[cur][br][kb ^ (br & 3)];
                    bf[j][0] = fp4x4_to_s8x4(q[t]);
                    bf[j][1] = fp4x4_to_s8x4(q[t + 4]);
                }
                if constexpr (MODE == 3) {
                    // Sequential sub=0 then sub=1 (immediate scale)
                    #pragma unroll
                    for (int i = 0; i < WM_TILES; ++i) {
                        #pragma unroll
                        for (int j = 0; j < WN_TILES; ++j) {
                            int32_t c0, c1, c2, c3;
                            mma_m16n8k16_s8(c0, c1, c2, c3, af[i][0], af[i][1], bf[j][0]);
                            acc[i][j][0] = fmaf((float)c0, sa0[i][0] * sb0[j][0], acc[i][j][0]);
                            acc[i][j][1] = fmaf((float)c1, sa0[i][0] * sb0[j][1], acc[i][j][1]);
                            acc[i][j][2] = fmaf((float)c2, sa0[i][1] * sb0[j][0], acc[i][j][2]);
                            acc[i][j][3] = fmaf((float)c3, sa0[i][1] * sb0[j][1], acc[i][j][3]);
                        }
                    }
                    #pragma unroll
                    for (int i = 0; i < WM_TILES; ++i) {
                        #pragma unroll
                        for (int j = 0; j < WN_TILES; ++j) {
                            int32_t d0, d1, d2, d3;
                            mma_m16n8k16_s8(d0, d1, d2, d3, af[i][2], af[i][3], bf[j][1]);
                            acc[i][j][0] = fmaf((float)d0, sa1[i][0] * sb1[j][0], acc[i][j][0]);
                            acc[i][j][1] = fmaf((float)d1, sa1[i][0] * sb1[j][1], acc[i][j][1]);
                            acc[i][j][2] = fmaf((float)d2, sa1[i][1] * sb1[j][0], acc[i][j][2]);
                            acc[i][j][3] = fmaf((float)d3, sa1[i][1] * sb1[j][1], acc[i][j][3]);
                        }
                    }
                } else {
                    // Interleaved dual-accumulator K16 pipeline (independent P0, P1 MMAs back-to-back!)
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
                }
            } else {
                // MODE == 2 (MXFP4-B32 FP16) or MODE == 5 (NVFP4-B16 FP16)
                // Pack pair of bytes (t, t+4) into 1 fp4x4_to_e4m3x4 -> 2 cvt.rn.f16x2.e4m3x2!
                uint32_t af0[WM_TILES][4], af1[WM_TILES][4];
                uint32_t bf0[WN_TILES][2], bf1[WN_TILES][2];
                #pragma unroll
                for (int i = 0; i < WM_TILES; ++i) {
                    int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                    int ar1 = ar0 + 8;
                    const uint8_t* p0 = (const uint8_t*)&smA[cur][ar0][kb ^ (ar0 & 3)];
                    const uint8_t* p1 = (const uint8_t*)&smA[cur][ar1][kb ^ (ar1 & 3)];
                    uint32_t e0 = fp4x4_to_e4m3x4((uint32_t)p0[t] | ((uint32_t)p0[t + 4] << 8));
                    uint32_t e1 = fp4x4_to_e4m3x4((uint32_t)p1[t] | ((uint32_t)p1[t + 4] << 8));
                    uint32_t e2 = fp4x4_to_e4m3x4((uint32_t)p0[t + 8] | ((uint32_t)p0[t + 12] << 8));
                    uint32_t e3 = fp4x4_to_e4m3x4((uint32_t)p1[t + 8] | ((uint32_t)p1[t + 12] << 8));
                    af0[i][0] = e4m3x2_to_f16x2((uint16_t)e0);
                    af0[i][2] = e4m3x2_to_f16x2((uint16_t)(e0 >> 16));
                    af0[i][1] = e4m3x2_to_f16x2((uint16_t)e1);
                    af0[i][3] = e4m3x2_to_f16x2((uint16_t)(e1 >> 16));
                    af1[i][0] = e4m3x2_to_f16x2((uint16_t)e2);
                    af1[i][2] = e4m3x2_to_f16x2((uint16_t)(e2 >> 16));
                    af1[i][1] = e4m3x2_to_f16x2((uint16_t)e3);
                    af1[i][3] = e4m3x2_to_f16x2((uint16_t)(e3 >> 16));
                }
                #pragma unroll
                for (int j = 0; j < WN_TILES; ++j) {
                    int br = wx * (WN_TILES * 8) + j * 8 + gid;
                    const uint8_t* q = (const uint8_t*)&smB[cur][br][kb ^ (br & 3)];
                    uint32_t e0 = fp4x4_to_e4m3x4((uint32_t)q[t] | ((uint32_t)q[t + 4] << 8));
                    uint32_t e1 = fp4x4_to_e4m3x4((uint32_t)q[t + 8] | ((uint32_t)q[t + 12] << 8));
                    bf0[j][0] = e4m3x2_to_f16x2((uint16_t)e0);
                    bf0[j][1] = e4m3x2_to_f16x2((uint16_t)(e0 >> 16));
                    bf1[j][0] = e4m3x2_to_f16x2((uint16_t)e1);
                    bf1[j][1] = e4m3x2_to_f16x2((uint16_t)(e1 >> 16));
                }
                if constexpr (MODE == 2) {
                    int ea[WM_TILES][2];
                    int eb_bc[WN_TILES][2];
                    #pragma unroll
                    for (int i = 0; i < WM_TILES; ++i) {
                        int ar0 = wy * (WM_TILES * 16) + i * 16 + gid;
                        ea[i][0] = (int)smSA[cur][ar0][kb];
                        ea[i][1] = (int)smSA[cur][ar0 + 8][kb];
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
                            acc[i][j][0] = fmaf(c0, pow2_exp_f32(ea[i][0] + eb_bc[j][0] - 127), acc[i][j][0]);
                            acc[i][j][1] = fmaf(c1, pow2_exp_f32(ea[i][0] + eb_bc[j][1] - 127), acc[i][j][1]);
                            acc[i][j][2] = fmaf(c2, pow2_exp_f32(ea[i][1] + eb_bc[j][0] - 127), acc[i][j][2]);
                            acc[i][j][3] = fmaf(c3, pow2_exp_f32(ea[i][1] + eb_bc[j][1] - 127), acc[i][j][3]);
                        }
                } else {
                    float sa0[WM_TILES][2], sa1[WM_TILES][2];
                    float sb0[WN_TILES][2], sb1[WN_TILES][2];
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
        __syncthreads();
    }

    // Apply exact post-factor: s8 uses q = 2*x -> 0.25f; fp16/e4m3 use x -> 1.0f
    float epilogue_scale = (MODE == 0) ? 1.0f
                         : (MODE == 1 || MODE == 2) ? 1.0f
                         : (MODE == 5) ? global_scale
                         : (global_scale * 0.25f);
    #pragma unroll
    for (int i = 0; i < WM_TILES; ++i) {
        int r0 = m0 + wy * (WM_TILES * 16) + i * 16 + gid;
        int r1 = r0 + 8;
        #pragma unroll
        for (int j = 0; j < WN_TILES; ++j) {
            int c0 = n0 + wx * (WN_TILES * 8) + j * 8 + 2 * t;
            C[(size_t)r0 * N + c0]     = acc[i][j][0] * epilogue_scale;
            C[(size_t)r0 * N + c0 + 1] = acc[i][j][1] * epilogue_scale;
            C[(size_t)r1 * N + c0]     = acc[i][j][2] * epilogue_scale;
            C[(size_t)r1 * N + c0 + 1] = acc[i][j][3] * epilogue_scale;
        }
    }
}

#define DEF_TILE_KERNEL(NAME, MODE, BM, BN, TH) \
extern "C" __global__ __launch_bounds__(TH) void NAME( \
    const uint4* __restrict__ A, const uint8_t* __restrict__ Ae, \
    const uint4* __restrict__ B, const uint8_t* __restrict__ Be, \
    float* __restrict__ C, int M, int N, int K, float gs \
) { gemm_sstc2_bk128_impl<MODE, BM, BN>(A, Ae, B, Be, C, M, N, K, gs); }

// Large tile (BM=64, BN=128, BK=128, 256 threads) for M=256, 512, 1024
DEF_TILE_KERNEL(gemm_mxfp4_k32_s8_l,    0, 64, 128, 256)
DEF_TILE_KERNEL(gemm_mxfp4_k32_e4m3_l,  1, 64, 128, 256)
DEF_TILE_KERNEL(gemm_mxfp4_k32_fp16_l,  2, 64, 128, 256)
DEF_TILE_KERNEL(gemm_nvfp4_k16_s8i_l,   3, 64, 128, 256)
DEF_TILE_KERNEL(gemm_nvfp4_k16_s8d_l,   4, 64, 128, 256)
DEF_TILE_KERNEL(gemm_nvfp4_k16_fp16_l,  5, 64, 128, 256)

// Medium-batch tile (BM=32, BN=32, BK=128, 128 threads) for M=32
DEF_TILE_KERNEL(gemm_mxfp4_k32_s8_m32,   0, 32, 32, 128)
DEF_TILE_KERNEL(gemm_mxfp4_k32_e4m3_m32, 1, 32, 32, 128)
DEF_TILE_KERNEL(gemm_mxfp4_k32_fp16_m32, 2, 32, 32, 128)
DEF_TILE_KERNEL(gemm_nvfp4_k16_s8i_m32,  3, 32, 32, 128)
DEF_TILE_KERNEL(gemm_nvfp4_k16_s8d_m32,  4, 32, 32, 128)
DEF_TILE_KERNEL(gemm_nvfp4_k16_fp16_m32, 5, 32, 32, 128)

// =========================================================================
// [5A] Streaming M=8 Decode/Verify Kernels (1 warp per output N row, uint4!)
// =========================================================================
extern "C" __global__ __launch_bounds__(128) void gemm_mxfp4_k32_m8(
    const uint4* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
    const uint4* __restrict__ B_fp4, const uint8_t* __restrict__ B_exp,
    float* __restrict__ C, int M, int N, int K, float gs
) {
    (void)gs;
    const int k_blks = K >> 5;
    const int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5;
    const int lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc[8] = {};
    const uint4* b_row = B_fp4 + (size_t)wid * k_blks;
    const uint8_t* b_erow = B_exp + (size_t)wid * k_blks;
    for (int kb = lane; kb < k_blks; kb += 32) {
        uint4 wv = __ldg(b_row + kb);
        int eb = (int)__ldg(b_erow + kb);
        uint32_t ws[8] = {
            fp4x4_to_s8x4(wv.x & 0xFFFFu), fp4x4_to_s8x4(wv.x >> 16),
            fp4x4_to_s8x4(wv.y & 0xFFFFu), fp4x4_to_s8x4(wv.y >> 16),
            fp4x4_to_s8x4(wv.z & 0xFFFFu), fp4x4_to_s8x4(wv.z >> 16),
            fp4x4_to_s8x4(wv.w & 0xFFFFu), fp4x4_to_s8x4(wv.w >> 16),
        };
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 xv = __ldg(A_fp4 + (size_t)m * k_blks + kb);
            int ea = (int)__ldg(A_exp + (size_t)m * k_blks + kb);
            int32_t s = 0;
            uint32_t xs[8] = {
                fp4x4_to_s8x4(xv.x & 0xFFFFu), fp4x4_to_s8x4(xv.x >> 16),
                fp4x4_to_s8x4(xv.y & 0xFFFFu), fp4x4_to_s8x4(xv.y >> 16),
                fp4x4_to_s8x4(xv.z & 0xFFFFu), fp4x4_to_s8x4(xv.z >> 16),
                fp4x4_to_s8x4(xv.w & 0xFFFFu), fp4x4_to_s8x4(xv.w >> 16),
            };
            #pragma unroll
            for (int u = 0; u < 8; ++u)
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s) : "r"(ws[u]), "r"(xs[u]), "r"(s));
            acc[m] = fmaf((float)s, pow2_exp_f32(ea + eb - 129), acc[m]);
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

extern "C" __global__ __launch_bounds__(128) void gemm_nvfp4_k16_m8(
    const uint4* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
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
        uint32_t ws[8] = {
            fp4x4_to_s8x4(wv.x & 0xFFFFu), fp4x4_to_s8x4(wv.x >> 16),
            fp4x4_to_s8x4(wv.y & 0xFFFFu), fp4x4_to_s8x4(wv.y >> 16),
            fp4x4_to_s8x4(wv.z & 0xFFFFu), fp4x4_to_s8x4(wv.z >> 16),
            fp4x4_to_s8x4(wv.w & 0xFFFFu), fp4x4_to_s8x4(wv.w >> 16),
        };
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 xv = __ldg(A_fp4 + (size_t)m * k_blks + kb);
            float sa0, sa1;
            e4m3x2_to_f32x2(__ldg(((const uint16_t*)(A_exp + (size_t)m * (k_blks * 2))) + kb), sa0, sa1);
            int32_t s0 = 0, s1 = 0;
            uint32_t xs[8] = {
                fp4x4_to_s8x4(xv.x & 0xFFFFu), fp4x4_to_s8x4(xv.x >> 16),
                fp4x4_to_s8x4(xv.y & 0xFFFFu), fp4x4_to_s8x4(xv.y >> 16),
                fp4x4_to_s8x4(xv.z & 0xFFFFu), fp4x4_to_s8x4(xv.z >> 16),
                fp4x4_to_s8x4(xv.w & 0xFFFFu), fp4x4_to_s8x4(xv.w >> 16),
            };
            #pragma unroll
            for (int u = 0; u < 4; ++u)
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s0) : "r"(ws[u]), "r"(xs[u]), "r"(s0));
            #pragma unroll
            for (int u = 4; u < 8; ++u)
                asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(s1) : "r"(ws[u]), "r"(xs[u]), "r"(s1));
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

extern "C" __global__ __launch_bounds__(128) void gemm_fp4_fp16_k16_m8(
    const uint4* __restrict__ A_fp4, const uint8_t* __restrict__ A_exp,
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
        uint32_t we[8] = {
            fp4x4_to_e4m3x4(wv.x & 0xFFFFu), fp4x4_to_e4m3x4(wv.x >> 16),
            fp4x4_to_e4m3x4(wv.y & 0xFFFFu), fp4x4_to_e4m3x4(wv.y >> 16),
            fp4x4_to_e4m3x4(wv.z & 0xFFFFu), fp4x4_to_e4m3x4(wv.z >> 16),
            fp4x4_to_e4m3x4(wv.w & 0xFFFFu), fp4x4_to_e4m3x4(wv.w >> 16),
        };
        float wf[32];
        #pragma unroll
        for (int u = 0; u < 8; ++u) {
            e4m3x2_to_f32x2((uint16_t)(we[u] & 0xFFFFu), wf[u * 4 + 0], wf[u * 4 + 1]);
            e4m3x2_to_f32x2((uint16_t)(we[u] >> 16),     wf[u * 4 + 2], wf[u * 4 + 3]);
        }
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
            uint4 xv = __ldg(A_fp4 + (size_t)m * k_blks + kb);
            float sa0, sa1;
            e4m3x2_to_f32x2(__ldg(((const uint16_t*)(A_exp + (size_t)m * (k_blks * 2))) + kb), sa0, sa1);
            uint32_t xe[8] = {
                fp4x4_to_e4m3x4(xv.x & 0xFFFFu), fp4x4_to_e4m3x4(xv.x >> 16),
                fp4x4_to_e4m3x4(xv.y & 0xFFFFu), fp4x4_to_e4m3x4(xv.y >> 16),
                fp4x4_to_e4m3x4(xv.z & 0xFFFFu), fp4x4_to_e4m3x4(xv.z >> 16),
                fp4x4_to_e4m3x4(xv.w & 0xFFFFu), fp4x4_to_e4m3x4(xv.w >> 16),
            };
            float s0 = 0.0f, s1 = 0.0f;
            #pragma unroll
            for (int u = 0; u < 4; ++u) {
                float x0, x1, x2, x3;
                e4m3x2_to_f32x2((uint16_t)(xe[u] & 0xFFFFu), x0, x1);
                e4m3x2_to_f32x2((uint16_t)(xe[u] >> 16),     x2, x3);
                s0 = fmaf(wf[u * 4 + 0], x0, s0);
                s0 = fmaf(wf[u * 4 + 1], x1, s0);
                s0 = fmaf(wf[u * 4 + 2], x2, s0);
                s0 = fmaf(wf[u * 4 + 3], x3, s0);
            }
            #pragma unroll
            for (int u = 4; u < 8; ++u) {
                float x0, x1, x2, x3;
                e4m3x2_to_f32x2((uint16_t)(xe[u] & 0xFFFFu), x0, x1);
                e4m3x2_to_f32x2((uint16_t)(xe[u] >> 16),     x2, x3);
                s1 = fmaf(wf[u * 4 + 0], x0, s1);
                s1 = fmaf(wf[u * 4 + 1], x1, s1);
                s1 = fmaf(wf[u * 4 + 2], x2, s1);
                s1 = fmaf(wf[u * 4 + 3], x3, s1);
            }
            acc[m] = fmaf(s0, sa0 * sb0, fmaf(s1, sa1 * sb1, acc[m]));
        }
    }
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = acc[m];
        for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
        if (lane == 0) C[(size_t)m * N + wid] = v * gs;
    }
}
"#;

// =========================================================================
// Minimal NVRTC PTX extractor (zero production edits)
// =========================================================================
fn dump_nvrtc_ptx(src: &str, name: &str, arch: &str) -> Result<String, String> {
    let dir = std::env::var("SPARK_CUDA_NVRTC_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| r"D:\kimi\spark-bench\train-venv\Lib\site-packages\torch\lib".to_string());
    let dll = Path::new(&dir).join("nvrtc64_120_0.dll");
    let builtins = Path::new(&dir).join("nvrtc-builtins64_128.dll");
    type NvrtcProg = *mut c_void;
    unsafe {
        let _b = if builtins.exists() { Library::new(&builtins).ok() } else { None };
        let lib = Library::new(&dll).map_err(|e| format!("load nvrtc failed: {e}"))?;
        let create = *lib.get::<unsafe extern "C" fn(*mut NvrtcProg, *const c_char, *const c_char, c_int, *const *const c_char, *const *const c_char) -> c_int>(b"nvrtcCreateProgram\0").map_err(|e| e.to_string())?;
        let destroy = *lib.get::<unsafe extern "C" fn(*mut NvrtcProg) -> c_int>(b"nvrtcDestroyProgram\0").map_err(|e| e.to_string())?;
        let compile = *lib.get::<unsafe extern "C" fn(NvrtcProg, c_int, *const *const c_char) -> c_int>(b"nvrtcCompileProgram\0").map_err(|e| e.to_string())?;
        let ptx_sz_fn = *lib.get::<unsafe extern "C" fn(NvrtcProg, *mut usize) -> c_int>(b"nvrtcGetPTXSize\0").map_err(|e| e.to_string())?;
        let ptx_fn = *lib.get::<unsafe extern "C" fn(NvrtcProg, *mut c_char) -> c_int>(b"nvrtcGetPTX\0").map_err(|e| e.to_string())?;

        let c_src = CString::new(src).map_err(|_| "nul")?;
        let c_name = CString::new(name).map_err(|_| "nul")?;
        // Emit virtual PTX architecture compute_XX so we inspect raw PTX instructions.
        let virt = arch.replace("sm_", "compute_");
        let opt0 = CString::new(format!("--gpu-architecture={virt}")).map_err(|_| "nul")?;
        let opts = [opt0.as_ptr()];
        let mut prog: NvrtcProg = ptr::null_mut();
        if create(&mut prog, c_src.as_ptr(), c_name.as_ptr(), 0, ptr::null(), ptr::null()) != 0 {
            return Err("nvrtcCreateProgram failed".into());
        }
        let rc = compile(prog, 1, opts.as_ptr());
        if rc != 0 {
            let _ = destroy(&mut prog);
            return Err(format!("nvrtcCompileProgram({virt}) failed: {rc}"));
        }
        let mut sz = 0usize;
        let _ = ptx_sz_fn(prog, &mut sz);
        let mut buf = vec![0u8; sz];
        let _ = ptx_fn(prog, buf.as_mut_ptr().cast());
        let _ = destroy(&mut prog);
        Ok(CStr::from_bytes_until_nul(&buf).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&buf).into_owned()))
    }
}

fn print_ptx_body(ptx: &str, kernel: &str) {
    let marker = format!(".visible .entry {kernel}(");
    let Some(start) = ptx.find(&marker) else {
        println!("  [PTX] {kernel}: not found");
        return;
    };
    let rest = &ptx[start..];
    let Some(brace) = rest.find('{') else { return };
    let body = &rest[brace + 1..];
    let Some(end) = body.find("\n}") else { return };
    let lines: Vec<&str> = body[..end]
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with(".reg ") && !l.starts_with("//") && !l.starts_with(".param "))
        .collect();
    let mut prmt = 0; let mut lop3 = 0; let mut shift = 0; let mut bit = 0; let mut arith = 0; let mut cvt = 0; let mut mma = 0;
    for l in &lines {
        if l.starts_with("prmt.") { prmt += 1; }
        else if l.starts_with("lop3.") { lop3 += 1; }
        else if l.starts_with("shl.") || l.starts_with("shr.") { shift += 1; }
        else if l.starts_with("and.") || l.starts_with("or.") || l.starts_with("xor.") || l.starts_with("not.") { bit += 1; }
        else if l.starts_with("mul.") || l.starts_with("sub.") || l.starts_with("add.") { arith += 1; }
        else if l.starts_with("cvt.") { cvt += 1; }
        else if l.starts_with("mma.") { mma += 1; }
    }
    println!("  [PTX] {kernel} (prmt={prmt} lop3={lop3} sh={shift} bit={bit} arith={arith} cvt={cvt} mma={mma} | lines={}):", lines.len());
    for l in &lines {
        if !l.starts_with("ld.") && !l.starts_with("st.") && !l.starts_with("cvta.") && !l.starts_with("mov.") && !l.starts_with("ret;") {
            println!("        {l}");
        }
    }
}

// =========================================================================
// CPU Generators & Reference Math (exact E2M1 + UE8M0 + E4M3FN + Q4_K)
// =========================================================================
fn e4m3fn_to_f64(b: u8) -> f64 {
    let sign = if (b & 0x80) != 0 { -1.0 } else { 1.0 };
    let exp = ((b >> 3) & 0xF) as i32;
    let mant = (b & 0x7) as f64;
    if exp == 15 && mant == 7.0 {
        f64::NAN
    } else if exp == 0 {
        sign * (mant / 8.0) * 2.0f64.powi(-6)
    } else {
        sign * (1.0 + mant / 8.0) * 2.0f64.powi(exp - 7)
    }
}

fn gen_fp4_data(rows: usize, cols: usize, block_size: usize, seed_init: u64, is_e4m3_scale: bool) -> (Vec<u8>, Vec<u8>) {
    let mut seed = seed_init;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        seed
    };
    let mut fp4 = vec![0u8; rows * (cols / 2)];
    for b in &mut fp4 {
        let r = next();
        *b = ((r & 0xF) as u8) | (((r >> 4) & 0xF) as u8) << 4;
    }
    let mut sc = vec![0u8; rows * (cols / block_size)];
    for s in &mut sc {
        let r = next();
        if is_e4m3_scale {
            // Non-negative finite E4M3FN scales in realistic range (exp 3..10, mant 0..7 -> 0.0625..15.0)
            let exp = 3u8 + ((r % 8) as u8);
            let mant = ((r >> 8) & 7) as u8;
            *s = (exp << 3) | mant;
        } else {
            // UE8M0 biased exponents centered around 127 (123..131)
            *s = 123u8 + ((r % 9) as u8);
        }
    }
    (fp4, sc)
}

fn gen_q4k_raw(n: usize, k: usize, seed_init: u64) -> Vec<u8> {
    let mut seed = seed_init;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        seed
    };
    let nsb = k / 256;
    let mut out = vec![0u8; n * nsb * 144];
    for sb_idx in 0..(n * nsb) {
        let p = &mut out[sb_idx * 144..(sb_idx + 1) * 144];
        // d = 0.03125 (fp16 0x2800), dmin = 0.015625 (fp16 0x2400)
        p[0] = 0x00; p[1] = 0x28;
        p[2] = 0x00; p[3] = 0x24;
        for i in 4..144 { p[i] = (next() >> 32) as u8; }
    }
    out
}

fn cpu_partials_int32(a_fp4: &[u8], b_fp4: &[u8], m: usize, n: usize, k: usize, bs: usize) -> Vec<i32> {
    let nb = k / bs;
    let mut out = vec![0i32; m * n * nb];
    for r in 0..m {
        for c in 0..n {
            for b in 0..nb {
                let mut dot = 0i32;
                for i in 0..bs {
                    let ki = b * bs + i;
                    let ab = a_fp4[r * (k / 2) + ki / 2];
                    let bb = b_fp4[c * (k / 2) + ki / 2];
                    let an = if ki % 2 == 0 { ab & 0xF } else { ab >> 4 } as usize;
                    let bn = if ki % 2 == 0 { bb & 0xF } else { bb >> 4 } as usize;
                    dot += (E2M1_S8_X2[an] as i32) * (E2M1_S8_X2[bn] as i32);
                }
                out[(r * n + c) * nb + b] = dot;
            }
        }
    }
    out
}

fn cpu_ref_fp64(
    a_fp4: &[u8], a_sc: &[u8], b_fp4: &[u8], b_sc: &[u8],
    m: usize, n: usize, k: usize, bs: usize, is_e4m3_scale: bool, global_scale: f64,
) -> Vec<f64> {
    let nb = k / bs;
    let mut out = vec![0f64; m * n];
    for r in 0..m {
        for c in 0..n {
            let mut acc = 0.0f64;
            for b in 0..nb {
                let sa = if is_e4m3_scale { e4m3fn_to_f64(a_sc[r * nb + b]) } else { 2.0f64.powi(a_sc[r * nb + b] as i32 - 127) };
                let sb = if is_e4m3_scale { e4m3fn_to_f64(b_sc[c * nb + b]) } else { 2.0f64.powi(b_sc[c * nb + b] as i32 - 127) };
                let mut dot = 0i32;
                for i in 0..bs {
                    let ki = b * bs + i;
                    let ab = a_fp4[r * (k / 2) + ki / 2];
                    let bb = b_fp4[c * (k / 2) + ki / 2];
                    let an = if ki % 2 == 0 { ab & 0xF } else { ab >> 4 } as usize;
                    let bn = if ki % 2 == 0 { bb & 0xF } else { bb >> 4 } as usize;
                    dot += (E2M1_S8_X2[an] as i32) * (E2M1_S8_X2[bn] as i32);
                }
                acc += (dot as f64) * 0.25 * sa * sb;
            }
            out[r * n + c] = acc * global_scale;
        }
    }
    out
}

fn err_stats(got: &[u8], cref: &[f64]) -> (f64, f64, f64) {
    let mut max_abs = 0.0f64;
    let mut max_rel = 0.0f64;
    let mut sq = 0.0f64;
    for (i, &ref_v) in cref.iter().enumerate() {
        let g = f32::from_le_bytes(got[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
        let ae = (g - ref_v).abs();
        let re = ae / ref_v.abs().max(1e-6);
        if ae > max_abs { max_abs = ae; }
        if re > max_rel { max_rel = re; }
        sq += ae * ae;
    }
    (max_abs, max_rel, (sq / cref.len() as f64).sqrt())
}

fn fmt_stats(ctx: &CudaContext, f: CuFunction) -> String {
    match ctx.func_stats(f) {
        Ok((r, l, s)) => format!("r={r:3} spill={l:4}B smem={s:5}B"),
        Err(_) => "stats=n/a".into(),
    }
}

fn launch_sstc(
    ctx: &CudaContext, f: CuFunction,
    grid: (u32, u32, u32), block: (u32, u32, u32),
    da: u64, dae: u64, db: u64, dbe: u64, dc: u64,
    m: usize, n: usize, k: usize, gs: f32,
) -> Result<(), String> {
    let (mut mi, mut ni, mut ki, mut gsf) = (m as i32, n as i32, k as i32, gs);
    ctx.launch(f, grid, block, 0, &mut [
        (&da as *const u64) as *mut c_void,
        (&dae as *const u64) as *mut c_void,
        (&db as *const u64) as *mut c_void,
        (&dbe as *const u64) as *mut c_void,
        (&dc as *const u64) as *mut c_void,
        (&mut mi as *mut i32) as *mut c_void,
        (&mut ni as *mut i32) as *mut c_void,
        (&mut ki as *mut i32) as *mut c_void,
        (&mut gsf as *mut f32) as *mut c_void,
    ])
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "gemm-fp4-sm89-test")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let (free, total) = ctx.mem_info()?;
    println!("==========================================================================================");
    println!("SSTC 2.0 (Synthetic Block-Scaled Tensor Core) Benchmark | arch={arch} | VRAM={:.0}/{:.0} MiB",
             free as f64 / 1048576.0, total as f64 / 1048576.0);
    println!("Note: nvdisasm/cuobjdump/ncu are NOT installed on this host.");
    println!("      Reporting real NVRTC virtual PTX + CUDA Driver cuFuncGetAttribute (regs/spill/smem).");
    println!("==========================================================================================");

    // [1] PTX audit
    println!("\n[1] NVRTC PTX Audit (isolated decode & MMA primitives):");
    let ptx = dump_nvrtc_ptx(SSTC2_CU, "sstc2.cu", &arch)?;
    for k in [
        "probe_fp4x4_to_s8x4",
        "probe_fp4x4_to_e4m3x4",
        "probe_fp4x2_to_f16x2",
        "probe_e4m3_to_f32_hw",
        "probe_mma_k16_s8",
        "probe_mma_k32_s8",
    ] {
        print_ptx_body(&ptx, k);
    }

    // Compile production KERNELS_CU (for real Q4_K MMA baseline) + SSTC2_CU
    let mod_prod = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let mod_s = ctx.compile_module(SSTC2_CU, "sstc2.cu", &arch)?;

    let f_quant_q8 = ctx.get_fn(mod_prod, "quant_q8_1_f32")?;
    let f_repack_q4k = ctx.get_fn(mod_prod, "repack_q4_k_to_mma")?;
    let f_q4k_m8_sk4 = ctx.get_fn(mod_prod, "gemm_q4_k_m8_mma_sk4")?;
    let f_q4k_m8_sk8 = ctx.get_fn(mod_prod, "gemm_q4_k_m8_mma_sk8")?;
    let f_q4k_m8_2t2w = ctx.get_fn(mod_prod, "gemm_q4_k_m8_mma_2t2w")?;
    let f_q4k_batch = ctx.get_fn(mod_prod, "gemm_q4_k_batch_mma")?;

    let f_flush = ctx.get_fn(mod_s, "flush_l2_u4")?;
    let f_read = ctx.get_fn(mod_s, "bench_read_u4")?;
    let f_test_dec = ctx.get_fn(mod_s, "test_fp4_decoders")?;
    let f_test_e4lut = ctx.get_fn(mod_s, "test_e4m3_scale_lut")?;
    let f_vp_k32 = ctx.get_fn(mod_s, "verify_partials_k32_s8")?;
    let f_vp_k16 = ctx.get_fn(mod_s, "verify_partials_k16_s8")?;

    let peaks: [(&str, CuFunction, f64); 9] = [
        ("m16n8k32.s8  (cached, ILP=8)",         ctx.get_fn(mod_s, "peak_k32_s8_ilp8")?,                8.0 * 2.0 * 16.0 * 8.0 * 32.0),
        ("m16n8k16.s8  (cached, ILP=8)",         ctx.get_fn(mod_s, "peak_k16_s8_ilp8")?,                8.0 * 2.0 * 16.0 * 8.0 * 16.0),
        ("m16n8k16.s8  (2x dual pipe, 4+4)",     ctx.get_fn(mod_s, "peak_k16_s8_dual_pipe")?,           8.0 * 2.0 * 16.0 * 8.0 * 16.0),
        ("MXFP4 K32 s8 (+decode+UE8M0 FFMA)",    ctx.get_fn(mod_s, "peak_mxfp4_k32_s8_dec_fma")?,       8.0 * 2.0 * 16.0 * 8.0 * 32.0),
        ("NVFP4 K16 s8 (+decode+E4M3 dual FFMA)",ctx.get_fn(mod_s, "peak_nvfp4_k16_s8_dual_dec_fma")?,  8.0 * 2.0 * 16.0 * 8.0 * 32.0),
        ("m16n8k16.f16 (FP16->FP32, ILP=8)",     ctx.get_fn(mod_s, "peak_k16_f16_ilp8")?,               8.0 * 2.0 * 16.0 * 8.0 * 16.0),
        ("m16n8k32.e4m3 (FP8->FP32, ILP=8)",     ctx.get_fn(mod_s, "peak_k32_e4m3_ilp8")?,              8.0 * 2.0 * 16.0 * 8.0 * 32.0),
        ("m16n8k64.s4  (raw INT4, ILP=8)",       ctx.get_fn(mod_s, "peak_k64_s4_ilp8")?,                8.0 * 2.0 * 16.0 * 8.0 * 64.0),
        // Placeholder slot avoided: exact array of 8
        ("m16n8k32.s8  (repeat sanity)",         ctx.get_fn(mod_s, "peak_k32_s8_ilp8")?,                8.0 * 2.0 * 16.0 * 8.0 * 32.0),
    ];

    let l_mxfp4_s8 = ctx.get_fn(mod_s, "gemm_mxfp4_k32_s8_l")?;
    let l_mxfp4_e4 = ctx.get_fn(mod_s, "gemm_mxfp4_k32_e4m3_l")?;
    let l_mxfp4_f16 = ctx.get_fn(mod_s, "gemm_mxfp4_k32_fp16_l")?;
    let l_nvfp4_s8i = ctx.get_fn(mod_s, "gemm_nvfp4_k16_s8i_l")?;
    let l_nvfp4_s8d = ctx.get_fn(mod_s, "gemm_nvfp4_k16_s8d_l")?;
    let l_nvfp4_f16 = ctx.get_fn(mod_s, "gemm_nvfp4_k16_fp16_l")?;

    let m32_mxfp4_s8 = ctx.get_fn(mod_s, "gemm_mxfp4_k32_s8_m32")?;
    let m32_mxfp4_e4 = ctx.get_fn(mod_s, "gemm_mxfp4_k32_e4m3_m32")?;
    let m32_mxfp4_f16 = ctx.get_fn(mod_s, "gemm_mxfp4_k32_fp16_m32")?;
    let m32_nvfp4_s8i = ctx.get_fn(mod_s, "gemm_nvfp4_k16_s8i_m32")?;
    let m32_nvfp4_s8d = ctx.get_fn(mod_s, "gemm_nvfp4_k16_s8d_m32")?;
    let m32_nvfp4_f16 = ctx.get_fn(mod_s, "gemm_nvfp4_k16_fp16_m32")?;

    let m8_mxfp4 = ctx.get_fn(mod_s, "gemm_mxfp4_k32_m8")?;
    let m8_nvfp4 = ctx.get_fn(mod_s, "gemm_nvfp4_k16_m8")?;
    let m8_fp16 = ctx.get_fn(mod_s, "gemm_fp4_fp16_k16_m8")?;

    let ev_s = ctx.create_event()?;
    let ev_e = ctx.create_event()?;

    // [2] Exhaustive decoder unit tests
    println!("\n[2] Exhaustive Decoder Tests:");
    {
        let ds8 = ctx.alloc(16)?; let de4 = ctx.alloc(16)?; let df16 = ctx.alloc(32)?;
        let dqh = ctx.alloc(16)?; let dql = ctx.alloc(16)?;
        ctx.launch(f_test_dec, (1, 1, 1), (32, 1, 1), 0, &mut [
            (&ds8 as *const u64) as *mut c_void,
            (&de4 as *const u64) as *mut c_void,
            (&df16 as *const u64) as *mut c_void,
            (&dqh as *const u64) as *mut c_void,
            (&dql as *const u64) as *mut c_void,
        ])?;
        ctx.sync()?;
        let (mut hs8, mut he4, mut hf16, mut hqh, mut hql) = ([0u8; 16], [0u8; 16], [0u8; 32], [0u8; 16], [0u8; 16]);
        ctx.dtoh_sync(&mut hs8, ds8)?; ctx.dtoh_sync(&mut he4, de4)?; ctx.dtoh_sync(&mut hf16, df16)?;
        ctx.dtoh_sync(&mut hqh, dqh)?; ctx.dtoh_sync(&mut hql, dql)?;
        let mut ok_dec = true;
        for c in 0..16 {
            let s8 = hs8[c] as i8;
            let qh = hqh[c] as i8;
            let ql = hql[c] as i8;
            let e_val = e4m3fn_to_f64(he4[c]);
            let h_bits = u16::from_le_bytes([hf16[c * 2], hf16[c * 2 + 1]]);
            let h_val = half::f16::from_bits(h_bits).to_f64();
            let exp = E2M1_TABLE[c] as f64;
            if s8 != E2M1_S8_X2[c] || 2 * qh + ql != s8 || (e_val - exp).abs() > 0.0 || (h_val - exp).abs() > 0.0 {
                println!("  FAIL E2M1 code={c}: s8={s8} e4={e_val} f16={h_val} qh={qh} ql={ql}");
                ok_dec = false;
            }
        }
        ctx.free(ds8); ctx.free(de4); ctx.free(df16); ctx.free(dqh); ctx.free(dql);

        let dlut = ctx.alloc(256 * 4)?;
        ctx.launch(f_test_e4lut, (1, 1, 1), (256, 1, 1), 0, &mut [(&dlut as *const u64) as *mut c_void])?;
        ctx.sync()?;
        let mut hlut = [0u8; 256 * 4];
        ctx.dtoh_sync(&mut hlut, dlut)?;
        ctx.free(dlut);
        let mut e4_err = 0usize;
        for i in 0..256 {
            if i == 0x7F || i == 0xFF { continue; }
            let got = f32::from_le_bytes(hlut[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
            let exp = e4m3fn_to_f64(i as u8);
            if got != exp { e4_err += 1; }
        }
        println!("  E2M1 -> s8 / E4M3 / FP16(HW cvt) / s4-2plane : {}", if ok_dec { "EXACT 16/16 (0 err)" } else { "FAIL" });
        println!("  E4M3FN -> FP32 (HW cvt.rn.f16x2.e4m3x2)    : {} ({e4_err} mismatches / 254 finite)", if e4_err == 0 { "EXACT 254/254 (0 err)" } else { "FAIL" });
    }

    // [3] Layered correctness: 3A bit-exact INT32 partial sums, 3B FP32 accumulation vs FP64 ref
    println!("\n[3] Layered Numerical Correctness:");
    println!("  [3A] Bit-exact INT32 block partial products (P_j = sum qA*qB):");
    {
        let (m, n, k) = (32usize, 64usize, 128usize);
        let (a_fp4, _) = gen_fp4_data(m, k, 32, 0x1020304050607080, false);
        let (b_fp4, _) = gen_fp4_data(n, k, 32, 0x0807060504030201, false);
        let da = ctx.alloc(a_fp4.len())?; ctx.htod_sync(da, &a_fp4)?;
        let db = ctx.alloc(b_fp4.len())?; ctx.htod_sync(db, &b_fp4)?;
        for (tag, bs, kf) in [("MXFP4 K32 (m16n8k32.s8)", 32usize, f_vp_k32), ("NVFP4 K16 (m16n8k16.s8)", 16usize, f_vp_k16)] {
            let nb = k / bs;
            let cpu_p = cpu_partials_int32(&a_fp4, &b_fp4, m, n, k, bs);
            let dp = ctx.alloc(cpu_p.len() * 4)?;
            let (mut mi, mut ni, mut ki) = (m as i32, n as i32, k as i32);
            ctx.launch(kf, ((n / 8) as u32, (m / 16) as u32, nb as u32), (32, 1, 1), 0, &mut [
                (&da as *const u64) as *mut c_void,
                (&db as *const u64) as *mut c_void,
                (&dp as *const u64) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?;
            let mut hp = vec![0u8; cpu_p.len() * 4];
            ctx.dtoh_sync(&mut hp, dp)?;
            ctx.free(dp);
            let mut bad = 0usize;
            for (i, &exp) in cpu_p.iter().enumerate() {
                let got = i32::from_le_bytes(hp[i * 4..i * 4 + 4].try_into().unwrap());
                if got != exp { bad += 1; }
            }
            println!("       {tag:28}: {}/{} EXACT ({bad} mismatches)", cpu_p.len() - bad, cpu_p.len());
        }
        ctx.free(da); ctx.free(db);
    }

    println!("  [3B] Scale + FP32 accumulation vs CPU FP64 reference (M=64, N=128, K=256, gs=0.37):");
    {
        let (m, n, k, gs) = (64usize, 128usize, 256usize, 0.37f32);
        let (a_fp4, a_e32) = gen_fp4_data(m, k, 32, 0x11223344, false);
        let (b_fp4, b_e32) = gen_fp4_data(n, k, 32, 0x55667788, false);
        let (_, a_e16) = gen_fp4_data(m, k, 16, 0x99aabbcc, true);
        let (_, b_e16) = gen_fp4_data(n, k, 16, 0xddeeff00, true);
        let ref_mx = cpu_ref_fp64(&a_fp4, &a_e32, &b_fp4, &b_e32, m, n, k, 32, false, 1.0);
        let ref_nv = cpu_ref_fp64(&a_fp4, &a_e16, &b_fp4, &b_e16, m, n, k, 16, true, gs as f64);
        let da = ctx.alloc(a_fp4.len())?; ctx.htod_sync(da, &a_fp4)?;
        let db = ctx.alloc(b_fp4.len())?; ctx.htod_sync(db, &b_fp4)?;
        let dae32 = ctx.alloc(a_e32.len())?; ctx.htod_sync(dae32, &a_e32)?;
        let dbe32 = ctx.alloc(b_e32.len())?; ctx.htod_sync(dbe32, &b_e32)?;
        let dae16 = ctx.alloc(a_e16.len())?; ctx.htod_sync(dae16, &a_e16)?;
        let dbe16 = ctx.alloc(b_e16.len())?; ctx.htod_sync(dbe16, &b_e16)?;
        let dc = ctx.alloc(m * n * 4)?;
        let mut hc = vec![0u8; m * n * 4];
        for (tag, kf, grid, block, dae, dbe, gsv, cref) in [
            ("MXFP4 K32 s8   (BM64xBN128)", l_mxfp4_s8,   (1, 1, 1), (256, 1, 1), dae32, dbe32, 1.0f32, &ref_mx),
            ("MXFP4 K32 e4m3 (BM64xBN128)", l_mxfp4_e4,   (1, 1, 1), (256, 1, 1), dae32, dbe32, 1.0f32, &ref_mx),
            ("MXFP4 K32 fp16 (BM64xBN128)", l_mxfp4_f16,  (1, 1, 1), (256, 1, 1), dae32, dbe32, 1.0f32, &ref_mx),
            ("NVFP4 K16 s8i  (BM64xBN128)", l_nvfp4_s8i,  (1, 1, 1), (256, 1, 1), dae16, dbe16, gs,     &ref_nv),
            ("NVFP4 K16 s8d  (BM64xBN128)", l_nvfp4_s8d,  (1, 1, 1), (256, 1, 1), dae16, dbe16, gs,     &ref_nv),
            ("NVFP4 K16 fp16 (BM64xBN128)", l_nvfp4_f16,  (1, 1, 1), (256, 1, 1), dae16, dbe16, gs,     &ref_nv),
            ("MXFP4 K32 s8   (BM32xBN32)",  m32_mxfp4_s8, (4, 2, 1), (128, 1, 1), dae32, dbe32, 1.0f32, &ref_mx),
            ("NVFP4 K16 s8d  (BM32xBN32)",  m32_nvfp4_s8d,(4, 2, 1), (128, 1, 1), dae16, dbe16, gs,     &ref_nv),
        ] {
            ctx.zero_async(dc, m * n * 4)?;
            launch_sstc(&ctx, kf, grid, block, da, dae, db, dbe, dc, m, n, k, gsv)?;
            ctx.sync()?;
            ctx.dtoh_sync(&mut hc, dc)?;
            let (ma, mr, rmse) = err_stats(&hc, cref);
            println!("       {tag:28}: max_abs={ma:.3e}  max_rel={mr:.3e}  rmse={rmse:.3e}  [{}]", fmt_stats(&ctx, kf));
        }
        // M=8 streaming kernels
        let ref_mx8 = cpu_ref_fp64(&a_fp4[..8*(k/2)], &a_e32[..8*(k/32)], &b_fp4, &b_e32, 8, n, k, 32, false, 1.0);
        let ref_nv8 = cpu_ref_fp64(&a_fp4[..8*(k/2)], &a_e16[..8*(k/16)], &b_fp4, &b_e16, 8, n, k, 16, true, gs as f64);
        let mut hc8 = vec![0u8; 8 * n * 4];
        for (tag, kf, dae, dbe, gsv, cref) in [
            ("MXFP4 K32 M=8  (dp4a)",       m8_mxfp4, dae32, dbe32, 1.0f32, &ref_mx8),
            ("NVFP4 K16 M=8  (dp4a)",       m8_nvfp4, dae16, dbe16, gs,     &ref_nv8),
            ("FP4->FP16 K16 M=8",           m8_fp16,  dae16, dbe16, gs,     &ref_nv8),
        ] {
            ctx.zero_async(dc, 8 * n * 4)?;
            launch_sstc(&ctx, kf, ((n as u32).div_ceil(4), 1, 1), (128, 1, 1), da, dae, db, dbe, dc, 8, n, k, gsv)?;
            ctx.sync()?;
            ctx.dtoh_sync(&mut hc8, dc)?;
            let (ma, mr, rmse) = err_stats(&hc8, cref);
            println!("       {tag:28}: max_abs={ma:.3e}  max_rel={mr:.3e}  rmse={rmse:.3e}  [{}]", fmt_stats(&ctx, kf));
        }
        ctx.free(da); ctx.free(db); ctx.free(dae32); ctx.free(dbe32); ctx.free(dae16); ctx.free(dbe16); ctx.free(dc);
    }

    // [4] Pure in-register peak microbenchmarks (Dense SM89)
    println!("\n[4] Pure In-Register Dense Tensor Core Peak (66 SMs x 4 blk/SM = 264 CTAs, 256 thr, iters=1024):");
    {
        let d_out = ctx.alloc(256)?;
        let grid_p = 264u32;
        let iters = 1024i32;
        for (name, kf, ops_per_warp_iter) in &peaks[..8] {
            let mut it = iters;
            ctx.launch(*kf, (grid_p, 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut it as *mut i32) as *mut c_void])?;
            ctx.sync()?;
            ctx.record_event(ev_s)?;
            for _ in 0..5 {
                let mut it2 = iters;
                ctx.launch(*kf, (grid_p, 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut it2 as *mut i32) as *mut c_void])?;
            }
            ctx.record_event(ev_e)?;
            ctx.sync()?;
            let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 5.0;
            let warps = (grid_p * 8) as f64;
            let tops = (warps * (iters as f64) * (*ops_per_warp_iter)) / (ms * 1e9);
            println!("  {name:38} : {ms:6.3} ms | {tops:6.1} TOPS/TFLOPS | [{}]", fmt_stats(&ctx, *kf));
        }
        ctx.free(d_out);
    }

    // [5] Cold-L2 GEMM Matrix across Test A..E (M = 8, 32, 256, 512, 1024) + Spark real shape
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

    let shapes: [(usize, usize, &[usize], &str); 2] = [
        (4096, 4096, &[8, 32, 256, 512, 1024], "Square Benchmark (N=4096, K=4096)"),
        (9216, 2560, &[8, 512],                "Spark-X2.6-4B FFN Gate/Up (N=9216, K=2560)"),
    ];

    for (n, k, ms_list, label) in shapes {
        println!("\n[5] Cold-L2 GEMM Suite — {label}:");
        let max_m = *ms_list.iter().max().unwrap();
        let (a_fp4, a_e32) = gen_fp4_data(max_m, k, 32, 0x1111, false);
        let (b_fp4, b_e32) = gen_fp4_data(n, k, 32, 0x2222, false);
        let (_, a_e16) = gen_fp4_data(max_m, k, 16, 0x3333, true);
        let (_, b_e16) = gen_fp4_data(n, k, 16, 0x4444, true);

        let d_a = ctx.alloc(a_fp4.len())?; ctx.htod_sync(d_a, &a_fp4)?;
        let d_b = ctx.alloc(b_fp4.len())?; ctx.htod_sync(d_b, &b_fp4)?;
        let d_ae32 = ctx.alloc(a_e32.len())?; ctx.htod_sync(d_ae32, &a_e32)?;
        let d_be32 = ctx.alloc(b_e32.len())?; ctx.htod_sync(d_be32, &b_e32)?;
        let d_ae16 = ctx.alloc(a_e16.len())?; ctx.htod_sync(d_ae16, &a_e16)?;
        let d_be16 = ctx.alloc(b_e16.len())?; ctx.htod_sync(d_be16, &b_e16)?;
        let d_c = ctx.alloc(max_m * n * 4)?;

        // Prepare real Q4_K weight & repacked buffers + quantized Q8_1 activations
        let q4k_raw = gen_q4k_raw(n, k, 0x7777);
        let nsb = k / 256;
        let nb = k / 32;
        let n_tiles = n / 16;
        let d_q4k_raw = ctx.alloc(q4k_raw.len())?; ctx.htod_sync(d_q4k_raw, &q4k_raw)?;
        let d_q4k_qs = ctx.alloc(n_tiles * nsb * 128 * 16)?;
        let d_q4k_hdr = ctx.alloc(n_tiles * nsb * 16 * 16)?;
        {
            let (mut ni, mut ki) = (n as i32, k as i32);
            let total = (n_tiles * nsb * 128) as u32;
            ctx.launch(f_repack_q4k, (total.div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                (&d_q4k_raw as *const u64) as *mut c_void,
                (&d_q4k_qs as *const u64) as *mut c_void,
                (&d_q4k_hdr as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?;
        }
        let d_xf32 = ctx.alloc(max_m * k * 4)?;
        let x_init: Vec<u8> = (0..(max_m * k)).flat_map(|i| (((i % 17) as f32 - 8.0) * 0.05).to_le_bytes()).collect();
        ctx.htod_sync(d_xf32, &x_init)?;
        let d_xq8 = ctx.alloc(max_m * nb * 40)?;
        {
            let (mut ki, mut mi) = (k as i32, max_m as i32);
            let total_warps = (max_m * nb) as u32;
            ctx.launch(f_quant_q8, (total_warps.div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                (&d_xf32 as *const u64) as *mut c_void,
                (&d_xq8 as *const u64) as *mut c_void,
                (&mut ki as *mut i32) as *mut c_void,
                (&mut mi as *mut i32) as *mut c_void,
            ])?;
            ctx.sync()?;
        }
        ctx.free(d_q4k_raw); ctx.free(d_xf32);

        // Pure DRAM read ceiling for FP4 weights
        let b_bytes_32 = (b_fp4.len() + b_e32.len()) as f64;
        let b_bytes_16 = (b_fp4.len() + b_e16.len()) as f64;
        let q4k_bytes = q4k_raw.len() as f64;
        {
            let mut r_ms = 0.0f64;
            let runs = 20;
            for r in 0..(runs + 3) {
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
                if r >= 3 { r_ms += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
            }
            let ms = r_ms / runs as f64;
            let gbs = (b_fp4.len() as f64 / 1e9) / (ms / 1e3);
            println!("  DRAM uint4 ceiling ({:.2} MB FP4 data): {ms:.4} ms | {gbs:5.1} GB/s ({:.1}% of 672) | weights: Q4_K={:.2}MB MXFP4={:.2}MB NVFP4={:.2}MB",
                     b_fp4.len() as f64 / 1e6, gbs / 672.0 * 100.0, q4k_bytes / 1e6, b_bytes_32 / 1e6, b_bytes_16 / 1e6);
        }

        for &m in ms_list {
            let ops = 2.0 * (m as f64) * (n as f64) * (k as f64);
            let runs = if m >= 512 { 8 } else { 15 };
            println!("\n  --- M = {m} (AI_MXFP4={:.1} OP/B, AI_Q4K={:.1} OP/B) ---", ops / b_bytes_32, ops / q4k_bytes);

            let bench_q4k = |name: &str, kf: CuFunction, grid: (u32, u32, u32), block: (u32, u32, u32)| -> Result<(), String> {
                let mut sum = 0.0f64;
                for r in 0..(runs + 2) {
                    flush_l2()?;
                    let (mut ni, mut ki, mut mi) = (n as i32, k as i32, m as i32);
                    ctx.record_event(ev_s)?;
                    ctx.launch(kf, grid, block, 0, &mut [
                        (&d_q4k_qs as *const u64) as *mut c_void,
                        (&d_q4k_hdr as *const u64) as *mut c_void,
                        (&d_xq8 as *const u64) as *mut c_void,
                        (&d_c as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void,
                        (&mut ki as *mut i32) as *mut c_void,
                        (&mut mi as *mut i32) as *mut c_void,
                    ])?;
                    ctx.record_event(ev_e)?;
                    ctx.sync()?;
                    if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                }
                let ms = sum / runs as f64;
                let tops = ops / (ms * 1e9);
                let gbs = (q4k_bytes / 1e9) / (ms / 1e3);
                println!("    {name:30} : {ms:7.4} ms | {tops:6.1} TOPS | {gbs:5.1} GB/s | [{}]", fmt_stats(&ctx, kf));
                Ok(())
            };

            let bench_fp4 = |name: &str, kf: CuFunction, grid: (u32, u32, u32), block: (u32, u32, u32), dae: u64, dbe: u64, b_bytes: f64| -> Result<(), String> {
                let mut sum = 0.0f64;
                for r in 0..(runs + 2) {
                    flush_l2()?;
                    ctx.record_event(ev_s)?;
                    launch_sstc(&ctx, kf, grid, block, d_a, dae, d_b, dbe, d_c, m, n, k, 0.37)?;
                    ctx.record_event(ev_e)?;
                    ctx.sync()?;
                    if r >= 2 { sum += ctx.elapsed_ms(ev_s, ev_e)? as f64; }
                }
                let ms = sum / runs as f64;
                let tops = ops / (ms * 1e9);
                let gbs = (b_bytes / 1e9) / (ms / 1e3);
                println!("    {name:30} : {ms:7.4} ms | {tops:6.1} TOPS | {gbs:5.1} GB/s | [{}]", fmt_stats(&ctx, kf));
                Ok(())
            };

            if m == 8 {
                bench_q4k("Q4_K MMA (sk4)",       f_q4k_m8_sk4,  ((n / 16) as u32, 1, 1), (128, 1, 1))?;
                bench_q4k("Q4_K MMA (sk8)",       f_q4k_m8_sk8,  ((n / 16) as u32, 1, 1), (256, 1, 1))?;
                bench_q4k("Q4_K MMA (2t2w)",      f_q4k_m8_2t2w, ((n / 32) as u32, 1, 1), (128, 1, 1))?;
                let g = ((n as u32).div_ceil(4), 1, 1);
                bench_fp4("FP4->FP16 K16 (M=8)",  m8_fp16,  g, (128, 1, 1), d_ae16, d_be16, b_bytes_16)?;
                bench_fp4("MXFP4 K32 INT8 (M=8)", m8_mxfp4, g, (128, 1, 1), d_ae32, d_be32, b_bytes_32)?;
                bench_fp4("NVFP4 K16 INT8 (M=8)", m8_nvfp4, g, (128, 1, 1), d_ae16, d_be16, b_bytes_16)?;
            } else if m == 32 {
                bench_q4k("Q4_K MMA (batch prod)", f_q4k_batch, ((m / 32) as u32, (n / 16) as u32, 1), (128, 1, 1))?;
                let g = ((n / 32) as u32, (m / 32) as u32, 1);
                bench_fp4("FP4->FP16 K32 (BM32xBN32)",   m32_mxfp4_f16, g, (128, 1, 1), d_ae32, d_be32, b_bytes_32)?;
                bench_fp4("FP4->FP16 K16 (BM32xBN32)",   m32_nvfp4_f16, g, (128, 1, 1), d_ae16, d_be16, b_bytes_16)?;
                bench_fp4("MXFP4 K32 INT8 (BM32xBN32)",  m32_mxfp4_s8,  g, (128, 1, 1), d_ae32, d_be32, b_bytes_32)?;
                bench_fp4("MXFP4 K32 E4M3 (BM32xBN32)",  m32_mxfp4_e4,  g, (128, 1, 1), d_ae32, d_be32, b_bytes_32)?;
                bench_fp4("NVFP4 K16 INT8i (BM32xBN32)", m32_nvfp4_s8i, g, (128, 1, 1), d_ae16, d_be16, b_bytes_16)?;
                bench_fp4("NVFP4 K16 INT8d (BM32xBN32)", m32_nvfp4_s8d, g, (128, 1, 1), d_ae16, d_be16, b_bytes_16)?;
            } else {
                bench_q4k("Q4_K MMA (batch prod)", f_q4k_batch, ((m / 32) as u32, (n / 16) as u32, 1), (128, 1, 1))?;
                let g = ((n / 128) as u32, (m / 64) as u32, 1);
                bench_fp4("FP4->FP16 K32 (BM64xBN128)",  l_mxfp4_f16, g, (256, 1, 1), d_ae32, d_be32, b_bytes_32)?;
                bench_fp4("FP4->FP16 K16 (BM64xBN128)",  l_nvfp4_f16, g, (256, 1, 1), d_ae16, d_be16, b_bytes_16)?;
                bench_fp4("MXFP4 K32 INT8 (BM64xBN128)", l_mxfp4_s8,  g, (256, 1, 1), d_ae32, d_be32, b_bytes_32)?;
                bench_fp4("MXFP4 K32 E4M3 (BM64xBN128)", l_mxfp4_e4,  g, (256, 1, 1), d_ae32, d_be32, b_bytes_32)?;
                bench_fp4("NVFP4 K16 INT8i (BM64xBN128)",l_nvfp4_s8i, g, (256, 1, 1), d_ae16, d_be16, b_bytes_16)?;
                bench_fp4("NVFP4 K16 INT8d (BM64xBN128)",l_nvfp4_s8d, g, (256, 1, 1), d_ae16, d_be16, b_bytes_16)?;
            }
        }

        ctx.free(d_a); ctx.free(d_b); ctx.free(d_ae32); ctx.free(d_be32); ctx.free(d_ae16); ctx.free(d_be16);
        ctx.free(d_c); ctx.free(d_q4k_qs); ctx.free(d_q4k_hdr); ctx.free(d_xq8);
    }

    ctx.free(flush_dev); ctx.free(dummy_out);
    Ok(())
}
