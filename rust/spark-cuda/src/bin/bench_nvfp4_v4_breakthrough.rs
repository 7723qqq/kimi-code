use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::GgufFile;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, Q_DIM, SLIDING_WINDOW, VOCAB,
};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const NVFP4_V4_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ uint32_t e4m3x2_to_f16x2(uint16_t e2) {
    uint32_t h2; asm("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"(e2)); return h2;
}
__device__ __forceinline__ void e4m3x2_to_f32x2(uint16_t e2, float& f0, float& f1) {
    uint32_t h2 = e4m3x2_to_f16x2(e2);
    f0 = fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
    f1 = fp16_to_f32((uint16_t)(h2 >> 16));
}
__device__ __forceinline__ float e4m3_to_f32(uint8_t e) {
    uint32_t h2 = e4m3x2_to_f16x2((uint16_t)e);
    return fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
}
__device__ __forceinline__ uint8_t f32_to_e4m3(float x) {
    uint16_t p; asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x));
    return (uint8_t)(p & 0xFFu);
}
__device__ __forceinline__ float warp_sum(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
    return v;
}
__device__ __forceinline__ float warp_max(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v = fmaxf(v, __shfl_down_sync(0xffffffffu, v, off));
    return v;
}

// =========================================================================
// NEW SM89 6-OP PRMT E2M1 -> INT8 (verified via probe_prmt!)
//   __byte_perm ignores bit 3; raw PTX prmt.b32 sign-fills bit 7 (0x80 -> 0xFF)!
// =========================================================================
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_6op(uint32_t nib) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, nib);
    uint32_t c;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t sm = (c & 0x01010101u) * 255u;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}
// Decode & rescale 4 E2M1 nibbles by k in [0..10] -> EXACT signed int8 in [-120..120] (zero byte carry!)
// Requires -0 (0x8) absent (guaranteed by f32_to_e2m1_nib, and safe if masked by pos != 0).
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_k10(uint32_t nib, uint32_t k) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t scaled = pos * k; // max byte = 12 * 10 = 120 < 255, zero carry!
    uint32_t c;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t s1 = c & 0x01010101u;
    uint32_t sm = s1 * 255u;
    return (scaled ^ sm) + s1;
}
// Also safe version if -0 (0x8) could ever appear in raw inputs:
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_k10_safe(uint32_t nib, uint32_t k) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t c;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t nz = __byte_perm(0x01010100u, 0x01010101u, nib); // 0 if mag==0 else 1!
    uint32_t s1 = (c & nz); // 0 for pos or -0, 1 for neg nonzero!
    uint32_t sm = s1 * 255u;
    return ((pos * k) ^ sm) + s1;
}
__device__ __forceinline__ void decode_u4_to_s8_k10(uint4 v, uint32_t k_lo, uint32_t k_hi, uint4& o0, uint4& o1) {
    o0.x = fp4x4_to_s8x4_k10(v.x & 0xFFFFu, k_lo); o0.y = fp4x4_to_s8x4_k10(v.x >> 16, k_lo);
    o0.z = fp4x4_to_s8x4_k10(v.y & 0xFFFFu, k_lo); o0.w = fp4x4_to_s8x4_k10(v.y >> 16, k_lo);
    o1.x = fp4x4_to_s8x4_k10(v.z & 0xFFFFu, k_hi); o1.y = fp4x4_to_s8x4_k10(v.z >> 16, k_hi);
    o1.z = fp4x4_to_s8x4_k10(v.w & 0xFFFFu, k_hi); o1.w = fp4x4_to_s8x4_k10(v.w >> 16, k_hi);
}
__device__ __forceinline__ void decode_u4_to_s8_6op(uint4 v, uint4& o0, uint4& o1) {
    o0.x = fp4x4_to_s8x4_6op(v.x & 0xFFFFu); o0.y = fp4x4_to_s8x4_6op(v.x >> 16);
    o0.z = fp4x4_to_s8x4_6op(v.y & 0xFFFFu); o0.w = fp4x4_to_s8x4_6op(v.y >> 16);
    o1.x = fp4x4_to_s8x4_6op(v.z & 0xFFFFu); o1.y = fp4x4_to_s8x4_6op(v.z >> 16);
    o1.z = fp4x4_to_s8x4_6op(v.w & 0xFFFFu); o1.w = fp4x4_to_s8x4_6op(v.w >> 16);
}

extern "C" __global__ void test_6op_and_k10(uint32_t* out) {
    if (threadIdx.x == 0 && blockIdx.x == 0) {
        out[0] = fp4x4_to_s8x4_6op(0x3210u);
        out[1] = fp4x4_to_s8x4_6op(0x7654u);
        out[2] = fp4x4_to_s8x4_6op(0xBA98u);
        out[3] = fp4x4_to_s8x4_6op(0xFEDCu);
        out[4] = fp4x4_to_s8x4_k10_safe(0xF870u, 10u); // 0, 120, 0, -120
        out[5] = fp4x4_to_s8x4_k10(0xB392u, 7u);       // 2*7=14, -1*7=-7, 3*7=21, -3*7=-21
    }
}

__device__ __forceinline__ uint8_t f32_to_e2m1_nib(float x, float inv_s) {
    const float mags[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
    float a = fabsf(x) * inv_s; uint8_t best = 0; float bd = 1e38f;
    #pragma unroll
    for (int c = 0; c < 8; ++c) { float dd = fabsf(a - mags[c]); if (dd < bd) { bd = dd; best = (uint8_t)c; } }
    if (x < 0.0f && best != 0) best |= 8;
    return best;
}
__device__ __forceinline__ void quant_nvfp4_16_pack(const float v[16], float g_scale, int use_ceil, uint8_t out_b[8], uint8_t& out_e) {
    float am = 0.0f;
    #pragma unroll
    for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    if (am <= 0.0f || g_scale <= 0.0f) { out_e = 0; for (int i = 0; i < 8; ++i) out_b[i] = 0; return; }
    float raw_s = (am / 6.0f) / g_scale; uint8_t e = f32_to_e4m3(raw_s);
    float sc = e4m3_to_f32(e) * g_scale;
    if (use_ceil && sc < am / 6.0f && e < 0x7Eu) { e = (uint8_t)(e + 1); sc = e4m3_to_f32(e) * g_scale; }
    out_e = e; float inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) out_b[i] = (uint8_t)(f32_to_e2m1_nib(v[2*i], inv_s) | (f32_to_e2m1_nib(v[2*i+1], inv_s) << 4));
}

__device__ __forceinline__ void mma_k16_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%7,%8,%9,%10};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(b0),"r"(0),"r"(0),"r"(0),"r"(0));
}
__device__ __forceinline__ void mma_k32_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%10,%11,%12,%13};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(0),"r"(0),"r"(0),"r"(0));
}
__device__ __forceinline__ void mma_k32_s8_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%10,%11,%12,%13};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(c0),"r"(c1),"r"(c2),"r"(c3));
}
__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// Repack kernels (TRUE NVFP4 4.50 bpw!)
extern "C" __global__ void amax_q80(const uint8_t* __restrict__ W_q80, float* __restrict__ out, int N, int K) {
    int nb32 = K >> 5; size_t total = (size_t)N * nb32;
    size_t tid = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    float am = 0.0f;
    for (size_t idx = tid; idx < total; idx += (size_t)gridDim.x * blockDim.x) {
        const uint8_t* bp = W_q80 + idx * 34; float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2);
        #pragma unroll
        for (int l = 0; l < 32; ++l) am = fmaxf(am, fabsf((float)qs[l] * d));
    }
    am = warp_max(am); __shared__ float sm[8]; int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) atomicMax((int*)out, __float_as_int(v)); }
}
extern "C" __global__ void q80_to_nvfp4_rm(const uint8_t* __restrict__ W_q80, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_e4, int N, int K, float g_scale, int use_ceil) {
    int nb32 = K >> 5, nb16 = K >> 4; size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)N * nb16) return;
    int r = (int)(idx / nb16), b16 = (int)(idx - (size_t)r * nb16);
    const uint8_t* bp = W_q80 + ((size_t)r * nb32 + (b16 >> 1)) * 34;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    const int8_t* qs = (const int8_t*)(bp + 2 + (b16 & 1) * 16);
    float v[16];
    #pragma unroll
    for (int l = 0; l < 16; ++l) v[l] = (float)qs[l] * d;
    uint8_t pk[8], e; quant_nvfp4_16_pack(v, g_scale, use_ceil, pk, e); W_e4[idx] = e;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
}
extern "C" __global__ void pack_nvfp4_to_mma(const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4, uint4* __restrict__ W_qs, uint32_t* __restrict__ W_e4t, int N, int K) {
    int n_tiles = N >> 4, n_pairs = K >> 6, nb16 = K >> 4;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n_tiles * n_pairs * 32) return;
    int lane = idx & 31, tp = idx >> 5, pair = tp % n_pairs, tile = tp / n_pairs;
    int gid = lane >> 2, t = lane & 3, r0 = tile * 16 + gid, r1 = r0 + 8;
    auto rd_nib4 = [&](int r, int k_base) -> uint16_t { const uint8_t* p = W_fp4 + ((size_t)r * (K >> 1) + (k_base >> 1)); return (uint16_t)p[0] | ((uint16_t)p[1] << 8); };
    int k0 = pair * 64 + t * 4;
    W_qs[idx] = make_uint4(
        (uint32_t)rd_nib4(r0, k0)      | ((uint32_t)rd_nib4(r1, k0) << 16),
        (uint32_t)rd_nib4(r0, k0 + 16) | ((uint32_t)rd_nib4(r1, k0 + 16) << 16),
        (uint32_t)rd_nib4(r0, k0 + 32) | ((uint32_t)rd_nib4(r1, k0 + 32) << 16),
        (uint32_t)rd_nib4(r0, k0 + 48) | ((uint32_t)rd_nib4(r1, k0 + 48) << 16));
    if (lane < 16) {
        int row = tile * 16 + lane, b16 = pair * 4; const uint8_t* ep = W_e4 + (size_t)row * nb16 + b16;
        W_e4t[tp * 16 + lane] = (uint32_t)ep[0] | ((uint32_t)ep[1] << 8) | ((uint32_t)ep[2] << 16) | ((uint32_t)ep[3] << 24);
    }
}
extern "C" __global__ void pack_q80_to_mma(const uint8_t* __restrict__ W_q80, uint4* __restrict__ W_qs, uint16_t* __restrict__ W_d, int N, int K) {
    int n_tiles = N >> 4, nb = K >> 5, idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n_tiles * nb * 32) return;
    int lane = idx & 31, tb = idx >> 5, b = tb % nb, tile = tb / nb, gid = lane >> 2, t = lane & 3;
    int r0 = tile * 16 + gid, r1 = r0 + 8;
    const uint8_t* p0 = W_q80 + ((size_t)r0 * nb + b) * 34; const uint8_t* p1 = W_q80 + ((size_t)r1 * nb + b) * 34;
    auto rd_u32 = [](const uint8_t* p) -> uint32_t { return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24); };
    W_qs[idx] = make_uint4(rd_u32(p0 + 2 + t * 4), rd_u32(p1 + 2 + t * 4), rd_u32(p0 + 18 + t * 4), rd_u32(p1 + 18 + t * 4));
    if (lane < 16) { const uint8_t* p = W_q80 + ((size_t)(tile * 16 + lane) * nb + b) * 34; W_d[tb * 16 + lane] = (uint16_t)p[0] | ((uint16_t)p[1] << 8); }
}

// =========================================================================
// BREAKTHROUGH 1: NVFP4 (4.50 bpw TRUE NVFP4 in DRAM!) -> K=32 RESCALED m16n8k32.s8!
//   Keep TRUE NVFP4 in VRAM. Zero extra bytes!
//   For each K=32 pair (lo, hi): k_lo, k_hi = round(s_b / s_max * KMAX) (KMAX=10 -> |q*k|<=120!)
//   Cuts I2F in HALF (64 -> 32) and FFMA/FMUL by 3X (96 -> 32)!
//   1 x m16n8k32.s8 instead of 2 x m16n8k16.s8!
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K, int KMAX>
__device__ __forceinline__ void nvfp4_w4x8_k32_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, total_stages = nb / BK_BLKS;
    const int st_per_z = SPLIT_K ? (total_stages / gridDim.z) : total_stages;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : total_stages;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + NBUF * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & 7, rm = idx >> 3;
            cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)], &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]);
        }
        cp_async_commit();
    };
    float acc[MT][4] = {};
    #pragma unroll
    for (int i = 0; i < NBUF - 1; ++i) { if (st0 + i < st1) load_x(st0 + i, i); }
    if constexpr (NBUF == 2) cp_async_wait<0>(); else cp_async_wait<NBUF - 2>();
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int iter = st - st0, cur = iter % NBUF, ld_st = st + (NBUF - 1);
        if (ld_st < st1) load_x(ld_st, (iter + NBUF - 1) % NBUF);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        uint32_t e0a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid]);
        uint32_t e1a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid + 8]);
        uint32_t e0b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid]);
        uint32_t e1b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid + 8]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wl = (bk == 0) ? wp0.x : (bk == 1 ? wp0.z : (bk == 2 ? wp1.x : wp1.z));
            uint32_t wh = (bk == 0) ? wp0.y : (bk == 1 ? wp0.w : (bk == 2 ? wp1.y : wp1.w));
            uint16_t s0p = (uint16_t)((bk & 1) ? ((bk < 2 ? e0a : e0b) >> 16) : ((bk < 2 ? e0a : e0b) & 0xFFFFu));
            uint16_t s1p = (uint16_t)((bk & 1) ? ((bk < 2 ? e1a : e1b) >> 16) : ((bk < 2 ? e1a : e1b) & 0xFFFFu));
            float w0l, w0h, w1l, w1h;
            e4m3x2_to_f32x2(s0p, w0l, w0h); e4m3x2_to_f32x2(s1p, w1l, w1h);
            float sm0 = fmaxf(w0l, w0h), sm1 = fmaxf(w1l, w1h);
            uint32_t kl0 = (sm0 > 0.0f) ? (uint32_t)__float2int_rn(w0l / sm0 * (float)KMAX) : 0u;
            uint32_t kh0 = (sm0 > 0.0f) ? (uint32_t)__float2int_rn(w0h / sm0 * (float)KMAX) : 0u;
            uint32_t kl1 = (sm1 > 0.0f) ? (uint32_t)__float2int_rn(w1l / sm1 * (float)KMAX) : 0u;
            uint32_t kh1 = (sm1 > 0.0f) ? (uint32_t)__float2int_rn(w1h / sm1 * (float)KMAX) : 0u;
            uint32_t a0 = fp4x4_to_s8x4_k10(wl & 0xFFFFu, kl0);
            uint32_t a1 = fp4x4_to_s8x4_k10(wl >> 16,       kl1);
            uint32_t a2 = fp4x4_to_s8x4_k10(wh & 0xFFFFu, kh0);
            uint32_t a3 = fp4x4_to_s8x4_k10(wh >> 16,       kh1);
            int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                mma_k32_s8(d[mi][0],d[mi][1],d[mi][2],d[mi][3],a0,a1,a2,a3,
                           rp[x_col(mr,bk*2)*4+t],rp[x_col(mr,bk*2+1)*4+t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xd0 = smXd[(cur*4+bk)*BM+mb+col0], xd1 = smXd[(cur*4+bk)*BM+mb+col1];
                acc[mi][0] = fmaf(sm0 * xd0, (float)d[mi][0], acc[mi][0]);
                acc[mi][1] = fmaf(sm0 * xd1, (float)d[mi][1], acc[mi][1]);
                acc[mi][2] = fmaf(sm1 * xd0, (float)d[mi][2], acc[mi][2]);
                acc[mi][3] = fmaf(sm1 * xd1, (float)d[mi][3], acc[mi][3]);
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>(); else if (ld_st < st1) cp_async_wait<NBUF - 2>(); else cp_async_wait<0>();
            __syncthreads();
        }
    }
    float ep = (0.5f / (float)KMAX) * g_w; int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*ep); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*ep);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*ep); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*ep);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*ep; Y[(size_t)mc0*N+r1]=acc[mi][2]*ep;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*ep; Y[(size_t)mc1*N+r1]=acc[mi][3]*ep;
        }
    }
}

// Also bit-exact K16 6-op kernel!
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void nvfp4_w4x8_k16_6op_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, total_stages = nb / BK_BLKS;
    const int st_per_z = SPLIT_K ? (total_stages / gridDim.z) : total_stages;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : total_stages;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + NBUF * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & 7, rm = idx >> 3;
            cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)], &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]);
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]);
        }
        cp_async_commit();
    };
    float acc[MT][4] = {};
    #pragma unroll
    for (int i = 0; i < NBUF - 1; ++i) { if (st0 + i < st1) load_x(st0 + i, i); }
    if constexpr (NBUF == 2) cp_async_wait<0>(); else cp_async_wait<NBUF - 2>();
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int iter = st - st0, cur = iter % NBUF, ld_st = st + (NBUF - 1);
        if (ld_st < st1) load_x(ld_st, (iter + NBUF - 1) % NBUF);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        uint32_t e0a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid]);
        uint32_t e1a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid + 8]);
        uint32_t e0b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid]);
        uint32_t e1b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid + 8]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wl = (bk == 0) ? wp0.x : (bk == 1 ? wp0.z : (bk == 2 ? wp1.x : wp1.z));
            uint32_t wh = (bk == 0) ? wp0.y : (bk == 1 ? wp0.w : (bk == 2 ? wp1.y : wp1.w));
            uint16_t s0p = (uint16_t)((bk & 1) ? ((bk < 2 ? e0a : e0b) >> 16) : ((bk < 2 ? e0a : e0b) & 0xFFFFu));
            uint16_t s1p = (uint16_t)((bk & 1) ? ((bk < 2 ? e1a : e1b) >> 16) : ((bk < 2 ? e1a : e1b) & 0xFFFFu));
            uint32_t al0 = fp4x4_to_s8x4_6op(wl & 0xFFFFu), al1 = fp4x4_to_s8x4_6op(wl >> 16);
            uint32_t ah0 = fp4x4_to_s8x4_6op(wh & 0xFFFFu), ah1 = fp4x4_to_s8x4_6op(wh >> 16);
            float w0l, w0h, w1l, w1h;
            e4m3x2_to_f32x2(s0p, w0l, w0h); e4m3x2_to_f32x2(s1p, w1l, w1h);
            int dl[MT][4], dh[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                mma_k16_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3],al0,al1,rp[x_col(mr,bk*2)*4+t]);
                mma_k16_s8(dh[mi][0],dh[mi][1],dh[mi][2],dh[mi][3],ah0,ah1,rp[x_col(mr,bk*2+1)*4+t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xd0 = smXd[(cur*4+bk)*BM+mb+col0], xd1 = smXd[(cur*4+bk)*BM+mb+col1];
                acc[mi][0] = fmaf(xd0, fmaf(w0l,(float)dl[mi][0],w0h*(float)dh[mi][0]), acc[mi][0]);
                acc[mi][1] = fmaf(xd1, fmaf(w0l,(float)dl[mi][1],w0h*(float)dh[mi][1]), acc[mi][1]);
                acc[mi][2] = fmaf(xd0, fmaf(w1l,(float)dl[mi][2],w1h*(float)dh[mi][2]), acc[mi][2]);
                acc[mi][3] = fmaf(xd1, fmaf(w1l,(float)dl[mi][3],w1h*(float)dh[mi][3]), acc[mi][3]);
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>(); else if (ld_st < st1) cp_async_wait<NBUF - 2>(); else cp_async_wait<0>();
            __syncthreads();
        }
    }
    float ep = 0.5f * g_w; int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*ep); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*ep);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*ep); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*ep);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*ep; Y[(size_t)mc0*N+r1]=acc[mi][2]*ep;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*ep; Y[(size_t)mc1*N+r1]=acc[mi][3]*ep;
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,2,false,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,3,false,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,2,true,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n3_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,3,true,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k16_6op_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k16_6op_impl<64,128,8,1,2,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k16_6op_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k16_6op_impl<64,128,8,1,2,true>(a,b,xq,xd,y,N,K,M,gw); }

// =========================================================================
// BREAKTHROUGH 2: TRUE NVFP4 x NVFP4 (W4xX4) K=64 RESCALED iacc -> 1 I2F / K=64!
//   4.50 bpw weights AND 4.50 bpw activations! Zero FP16 accum drift!
//   2 x m16n8k32.s8 directly accumulated into INT32 iacc before 1 I2F + 1 FFMA!
// =========================================================================
template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void nvfp4_w4x4_k64_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, total_stages = nb / BK_BLKS;
    const int st_per_z = SPLIT_K ? (total_stages / gridDim.z) : total_stages;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : total_stages;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    // smX4: [2][BM][8] uint4 decoded rescaled s8 (k10 per K=64 pair!)
    // smXms: [2][2][BM] float (s_max per K=64 pair for each token row!)
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXms = (float*)(smX4 + 2 * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto load_decode_k64 = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        // 256 thr, BM=64 -> 128 (rm, pair) jobs -> 2 threads per pair!
        for (int idx = tid; idx < BM * 2; idx += NTHR) {
            int pr = idx & 1, rm = idx >> 1;
            int b_a = b0 + pr * 2, b_b = b_a + 1;
            uint4 fv0 = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + b_a]);
            uint4 fv1 = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + b_b]);
            float s0l, s0h, s1l, s1h;
            e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b_a * M + m0 + rm]), s0l, s0h);
            e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b_b * M + m0 + rm]), s1l, s1h);
            float smax = fmaxf(fmaxf(s0l, s0h), fmaxf(s1l, s1h));
            smXms[(buf * 2 + pr) * BM + rm] = smax;
            float inv = (smax > 0.0f) ? (10.0f / smax) : 0.0f;
            uint32_t k0l = (uint32_t)__float2int_rn(s0l * inv), k0h = (uint32_t)__float2int_rn(s0h * inv);
            uint32_t k1l = (uint32_t)__float2int_rn(s1l * inv), k1h = (uint32_t)__float2int_rn(s1h * inv);
            uint4 q0, q1, q2, q3;
            decode_u4_to_s8_k10(fv0, k0l, k0h, q0, q1);
            decode_u4_to_s8_k10(fv1, k1l, k1h, q2, q3);
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, pr * 4 + 0)] = q0;
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, pr * 4 + 1)] = q1;
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, pr * 4 + 2)] = q2;
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, pr * 4 + 3)] = q3;
        }
    };
    float acc[MT][4] = {};
    load_decode_k64(st0, 0);
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int cur = (st - st0) & 1;
        if (st + 1 < st1) load_decode_k64(st + 1, cur ^ 1);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        uint32_t e0a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid]);
        uint32_t e1a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid + 8]);
        uint32_t e0b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid]);
        uint32_t e1b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid + 8]);
        #pragma unroll
        for (int pr = 0; pr < 2; ++pr) {
            uint4 wp = pr ? wp1 : wp0;
            uint32_t ea = pr ? e0b : e0a, eb = pr ? e1b : e1a;
            float w0a, w0b, w0c, w0d, w1a, w1b, w1c, w1d;
            e4m3x2_to_f32x2((uint16_t)ea, w0a, w0b); e4m3x2_to_f32x2((uint16_t)(ea >> 16), w0c, w0d);
            e4m3x2_to_f32x2((uint16_t)eb, w1a, w1b); e4m3x2_to_f32x2((uint16_t)(eb >> 16), w1c, w1d);
            float sm0 = fmaxf(fmaxf(w0a, w0b), fmaxf(w0c, w0d));
            float sm1 = fmaxf(fmaxf(w1a, w1b), fmaxf(w1c, w1d));
            float iv0 = (sm0 > 0.0f) ? (10.0f / sm0) : 0.0f;
            float iv1 = (sm1 > 0.0f) ? (10.0f / sm1) : 0.0f;
            uint32_t a0 = fp4x4_to_s8x4_k10(wp.x & 0xFFFFu, (uint32_t)__float2int_rn(w0a * iv0));
            uint32_t a1 = fp4x4_to_s8x4_k10(wp.x >> 16,       (uint32_t)__float2int_rn(w1a * iv1));
            uint32_t a2 = fp4x4_to_s8x4_k10(wp.y & 0xFFFFu, (uint32_t)__float2int_rn(w0b * iv0));
            uint32_t a3 = fp4x4_to_s8x4_k10(wp.y >> 16,       (uint32_t)__float2int_rn(w1b * iv1));
            uint32_t c0 = fp4x4_to_s8x4_k10(wp.z & 0xFFFFu, (uint32_t)__float2int_rn(w0c * iv0));
            uint32_t c1 = fp4x4_to_s8x4_k10(wp.z >> 16,       (uint32_t)__float2int_rn(w1c * iv1));
            uint32_t c2 = fp4x4_to_s8x4_k10(wp.w & 0xFFFFu, (uint32_t)__float2int_rn(w0d * iv0));
            uint32_t c3 = fp4x4_to_s8x4_k10(wp.w >> 16,       (uint32_t)__float2int_rn(w1d * iv1));
            int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                mma_k32_s8(d[mi][0],d[mi][1],d[mi][2],d[mi][3], a0,a1,a2,a3, rp[x_col(mr,pr*4+0)*4+t], rp[x_col(mr,pr*4+1)*4+t]);
                mma_k32_s8_acc(d[mi][0],d[mi][1],d[mi][2],d[mi][3], c0,c1,c2,c3, rp[x_col(mr,pr*4+2)*4+t], rp[x_col(mr,pr*4+3)*4+t], d[mi][0],d[mi][1],d[mi][2],d[mi][3]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xs0 = smXms[(cur*2+pr)*BM+mb+col0], xs1 = smXms[(cur*2+pr)*BM+mb+col1];
                acc[mi][0] = fmaf(sm0 * xs0, (float)d[mi][0], acc[mi][0]);
                acc[mi][1] = fmaf(sm0 * xs1, (float)d[mi][1], acc[mi][1]);
                acc[mi][2] = fmaf(sm1 * xs0, (float)d[mi][2], acc[mi][2]);
                acc[mi][3] = fmaf(sm1 * xs1, (float)d[mi][3], acc[mi][3]);
            }
        }
        if (st + 1 < st1) __syncthreads();
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8; float gw = 0.0025f * g_w; // 0.25 / 100
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        float e0 = gw * __ldg(&X_gs[mc0]), e1 = gw * __ldg(&X_gs[mc1]);
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*e0);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*e1);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1;
        }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void w4x4_k64_n2(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_k64_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x4_k64_n2_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_k64_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }

// Exact Q8_0 V7 baseline + M=8 decode + online activation kernels
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void q80_bk4_impl(const uint4* __restrict__ W_qs, const uint16_t* __restrict__ W_d, const uint4* __restrict__ X_q, const float* __restrict__ X_d, float* __restrict__ Y, int N, int K, int M) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, total_stages = nb / BK_BLKS;
    const int st_per_z = SPLIT_K ? (total_stages / gridDim.z) : total_stages;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : total_stages;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1, tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[]; uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4; float* smXd = (float*)(smX4 + NBUF * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) { int c4 = idx & 7, rm = idx >> 3; cp_async_16b(&smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)], &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]); }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) { int rm = idx & (BM - 1), bk = idx / BM; smXd[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]); }
        cp_async_commit();
    };
    float acc[MT][4] = {};
    #pragma unroll
    for (int i = 0; i < NBUF - 1; ++i) { if (st0 + i < st1) load_x(st0 + i, i); }
    if constexpr (NBUF == 2) cp_async_wait<0>(); else cp_async_wait<NBUF - 2>(); __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int iter = st - st0, cur = iter % NBUF, ld_st = st + (NBUF - 1); if (ld_st < st1) load_x(ld_st, (iter + NBUF - 1) % NBUF);
        int b0 = st * BK_BLKS; uint4 wqb[4]; float dw0b[4], dw1b[4];
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) { size_t t_b = (size_t)tile * nb + b0 + bk; wqb[bk] = __ldg(&W_qs[t_b * 32 + lane]); dw0b[bk] = fp16_to_f32(__ldg(&W_d[t_b*16+gid])); dw1b[bk] = fp16_to_f32(__ldg(&W_d[t_b*16+gid+8])); }
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint4 wq = wqb[bk]; float dw0 = dw0b[bk], dw1 = dw1b[bk]; int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) { int mr = wy * (MT * 8) + mi * 8 + gid; const uint32_t* rp = &smX[(cur * BM + mr) * 32]; mma_k32_s8(d[mi][0],d[mi][1],d[mi][2],d[mi][3],wq.x,wq.y,wq.z,wq.w,rp[x_col(mr,bk*2)*4+t],rp[x_col(mr,bk*2+1)*4+t]); }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) { int mb = wy * (MT * 8) + mi * 8; float xd0=smXd[(cur*4+bk)*BM+mb+col0], xd1=smXd[(cur*4+bk)*BM+mb+col1];
                acc[mi][0]=fmaf(dw0*xd0,(float)d[mi][0],acc[mi][0]); acc[mi][1]=fmaf(dw0*xd1,(float)d[mi][1],acc[mi][1]); acc[mi][2]=fmaf(dw1*xd0,(float)d[mi][2],acc[mi][2]); acc[mi][3]=fmaf(dw1*xd1,(float)d[mi][3],acc[mi][3]); }
        }
        if (st + 1 < st1) { if constexpr (NBUF == 2) cp_async_wait<0>(); else if (ld_st < st1) cp_async_wait<NBUF - 2>(); else cp_async_wait<0>(); __syncthreads(); }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) { int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) { atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]); atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]); }
        else { Y[(size_t)mc0*N+r0]=acc[mi][0]; Y[(size_t)mc0*N+r1]=acc[mi][2]; Y[(size_t)mc1*N+r0]=acc[mi][1]; Y[(size_t)mc1*N+r1]=acc[mi][3]; }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_n2(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_bk4_impl<64,128,8,1,2,false>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_n3_sk(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_bk4_impl<64,128,8,1,3,true>(a,b,xq,xd,y,N,K,M); }

// M=8 Decode r4_6op vs r4_lop3!
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_6op(const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2, const uint4* __restrict__ X_q8, const float* __restrict__ X_d, float* __restrict__ Y, int N, int K, int M, float g_w) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31, r0 = wid * 4;
    if (r0 >= N) return;
    float acc[4][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        uint4 x0[8], x1[8]; float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) { x0[m] = __ldg(&X_q8[((size_t)m*nb32+b)*2+0]); x1[m] = __ldg(&X_q8[((size_t)m*nb32+b)*2+1]); xd[m] = __ldg(&X_d[(size_t)b*M+m]); }
        #pragma unroll
        for (int rr = 0; rr < 4; ++rr) {
            uint4 fv = __ldg(&W_fp4[(size_t)(r0+rr)*nb32+b]); uint16_t ep = __ldg(&W_e4x2[(size_t)(r0+rr)*nb32+b]);
            uint4 w0, w1; decode_u4_to_s8_6op(fv, w0, w1); float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
            #pragma unroll
            for (int m = 0; m < 8; ++m) {
                int s0 = 0, s1 = 0;
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0[m].x), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0[m].y), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0[m].z), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0[m].w), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1[m].x), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1[m].y), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1[m].z), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1[m].w), "r"(s1));
                acc[rr][m] = fmaf(xd[m], fmaf(wl, (float)s0, wh * (float)s1), acc[rr][m]);
            }
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int rr = 0; rr < 4; ++rr)
        #pragma unroll
        for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[rr][m]); if (lane == 0) Y[(size_t)m*N+r0+rr] = v * ep; }
}

extern "C" __global__ void embd_lookup_q80(const uint8_t* __restrict__ table, const int* __restrict__ ids, float* __restrict__ out, int H, int M) {
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x; if (m >= M || tid >= H) return;
    int nb32 = H >> 5, b = tid >> 5, l = tid & 31; const uint8_t* bp = table + ((size_t)ids[m] * nb32 + b) * 34;
    out[(size_t)m * H + tid] = (float)((const int8_t*)(bp + 2))[l] * fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
}
extern "C" __global__ void gate_proj_sigmoid_q80(const uint8_t* __restrict__ W_q80, const float* __restrict__ x, float* __restrict__ out, int H, int NH, int M) {
    int m = blockIdx.y, h = blockIdx.x * 4 + (threadIdx.x >> 5), lane = threadIdx.x & 31; if (m >= M || h >= NH) return;
    int nb32 = H >> 5; float sum = 0.0f;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)h * nb32 + b) * 34; float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2); const float* xr = x + (size_t)m * H + b * 32; float bs = 0.0f;
        #pragma unroll
        for (int l = 0; l < 32; ++l) bs += (float)qs[l] * xr[l]; sum += bs * d;
    }
    sum = warp_sum(sum); if (lane == 0) out[(size_t)m * NH + h] = 1.0f / (1.0f + expf(-sum));
}
extern "C" __global__ void res_add_rmsnorm_q81_soa(float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w, float* __restrict__ y_f32, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M, float eps) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb = K >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f; for (int i = tid; i < K; i += 256) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss); __shared__ float sm[8]; if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps); }
    __syncthreads(); float rs = sm[0];
    for (int b = wid; b < nb; b += 8) {
        int col = b * 32 + lane; float val = xr[col] * rs * w[col]; if (y_f32) y_f32[(size_t)m * K + col] = val;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
        float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
        if (lane == 0) X_d[(size_t)b * M + m] = d;
        uint8_t qb = (uint8_t)(int8_t)q;
        uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+0) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+1)<<8)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+2)<<16) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+3)<<24);
        if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
    }
}
extern "C" __global__ void geglu_exact_q81_soa(const float* __restrict__ gate, const float* __restrict__ up, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M) {
    int nb = K >> 5, idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5); if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb, lane = threadIdx.x & 31, col = b * 32 + lane;
    float g = gate[(size_t)m * K + col], u = up[(size_t)m * K + col];
    float val = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
    float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
    if (lane == 0) X_d[(size_t)b * M + m] = d;
    uint8_t qb = (uint8_t)(int8_t)q;
    uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+0) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+1)<<8)
                | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+2)<<16) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+3)<<24);
    if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
}
extern "C" __global__ void q81_aos_to_soa(const BlockQ8_1* __restrict__ X, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M) {
    int nb = K >> 5, idx = blockIdx.x * blockDim.x + threadIdx.x; if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb; const BlockQ8_1* xb = &X[idx];
    X_q[((size_t)m*nb+b)*2+0] = make_uint4(xb->qs[0],xb->qs[1],xb->qs[2],xb->qs[3]);
    X_q[((size_t)m*nb+b)*2+1] = make_uint4(xb->qs[4],xb->qs[5],xb->qs[6],xb->qs[7]);
    X_d[(size_t)b * M + m] = xb->d;
}
extern "C" __global__ void res_add_rmsnorm_nvfp4_soa(float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w, float* __restrict__ y_f32, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs, int K, int M, float eps, int use_ceil) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = K >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f, am = 0.0f; for (int i = tid; i < K; i += 256) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss); __shared__ float sm[8]; if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps); }
    __syncthreads(); float rs = sm[0];
    for (int i = tid; i < K; i += 256) { float val = xr[i] * rs * w[i]; y_f32[(size_t)m * K + i] = val; am = fmaxf(am, fabsf(val)); }
    am = warp_max(am); if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; X_gs[m] = gs; } }
    __syncthreads(); float gs = sm[0];
    for (int b32 = tid; b32 < nb32; b32 += 256) {
        const float* xp = y_f32 + (size_t)m * K + b32 * 32; __align__(16) uint8_t pk[16]; uint8_t e0, e1;
        quant_nvfp4_16_pack(xp, gs, use_ceil, pk, e0); quant_nvfp4_16_pack(xp + 16, gs, use_ceil, pk + 8, e1);
        X_fp4[(size_t)m * nb32 + b32] = *(const uint4*)pk; X_e4x2[(size_t)b32 * M + m] = (uint16_t)e0 | ((uint16_t)e1 << 8);
    }
}
extern "C" __global__ void geglu_nvfp4_soa(const float* __restrict__ gate, const float* __restrict__ up, float* __restrict__ tmp_f32, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs, int K, int M, int use_ceil) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = K >> 5;
    float* yp = tmp_f32 + (size_t)m * K; float am = 0.0f;
    for (int i = tid; i < K; i += 256) { float g = gate[(size_t)m * K + i], u = up[(size_t)m * K + i]; float val = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u; yp[i] = val; am = fmaxf(am, fabsf(val)); }
    am = warp_max(am); __shared__ float sm[8]; if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; X_gs[m] = gs; } }
    __syncthreads(); float gs = sm[0];
    for (int b32 = tid; b32 < nb32; b32 += 256) {
        const float* xp = yp + b32 * 32; __align__(16) uint8_t pk[16]; uint8_t e0, e1;
        quant_nvfp4_16_pack(xp, gs, use_ceil, pk, e0); quant_nvfp4_16_pack(xp + 16, gs, use_ceil, pk + 8, e1);
        X_fp4[(size_t)m * nb32 + b32] = *(const uint4*)pk; X_e4x2[(size_t)b32 * M + m] = (uint16_t)e0 | ((uint16_t)e1 << 8);
    }
}
extern "C" __global__ void q81_to_nvfp4_soa(const BlockQ8_1* __restrict__ X, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs, int K, int M, int use_ceil) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = K >> 5; float am = 0.0f;
    for (int b = tid; b < nb32; b += 256) { const BlockQ8_1* xb = &X[(size_t)m*nb32+b]; float d = xb->d; const int8_t* qs = (const int8_t*)xb->qs; for (int l = 0; l < 32; ++l) am = fmaxf(am, fabsf((float)qs[l] * d)); }
    am = warp_max(am); __shared__ float sm[8]; if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; X_gs[m] = gs; } }
    __syncthreads(); float gs = sm[0];
    for (int b = tid; b < nb32; b += 256) {
        const BlockQ8_1* xb = &X[(size_t)m*nb32+b]; float d = xb->d; const int8_t* qs = (const int8_t*)xb->qs; float v[32];
        for (int l = 0; l < 32; ++l) v[l] = (float)qs[l] * d;
        __align__(16) uint8_t pk[16]; uint8_t e0, e1; quant_nvfp4_16_pack(v, gs, use_ceil, pk, e0); quant_nvfp4_16_pack(v + 16, gs, use_ceil, pk + 8, e1);
        X_fp4[(size_t)m * nb32 + b] = *(const uint4*)pk; X_e4x2[(size_t)b * M + m] = (uint16_t)e0 | ((uint16_t)e1 << 8);
    }
}
extern "C" __global__ void zero_f32_u4(float4* __restrict__ p, int n4) { int i = blockIdx.x * blockDim.x + threadIdx.x; if (i < n4) p[i] = make_float4(0,0,0,0); }
"#;

struct DualTensor {
    q80_raw: u64, q80_mma_qs: u64, q80_mma_d: u64, nv_fp4_rm: u64, nv_e4_rm: u64, nv_mma_qs: u64, nv_mma_e4: u64, g_w: f32, n_out: usize, k_in: usize,
}
struct Layer {
    attn_norm: u64, qkv: DualTensor, gate_raw: u64, ao: DualTensor, ffn_norm: u64, fg: DualTensor, fu: DualTensor, fd: DualTensor,
    is_sliding: bool, rope_dim: i32, rope_theta: f32, k_cache: u64, v_cache: u64, cache_cap: usize,
}
fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn stats(q4: &[f32], w4: &[f32], next_tok: usize) -> (f64, f64, bool, f64, f64) {
    let (mut mq, mut mw, mut aq, mut aw) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0usize, 0usize);
    let (mut dot, mut q2, mut w2) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..q4.len() { if q4[i]>mq { mq=q4[i]; aq=i; } if w4[i]>mw { mw=w4[i]; aw=i; } dot += (q4[i] as f64)*(w4[i] as f64); q2 += (q4[i] as f64).powi(2); w2 += (w4[i] as f64).powi(2); }
    let cos = dot / (q2.sqrt()*w2.sqrt()).max(1e-30);
    let (mut sq, mut sw) = (0.0f64, 0.0f64); for i in 0..q4.len() { sq += ((q4[i]-mq) as f64).exp(); sw += ((w4[i]-mw) as f64).exp(); }
    let (lzq, lzw) = (sq.ln(), sw.ln()); let mut kl = 0.0f64;
    for i in 0..q4.len() { let lq = (q4[i]-mq) as f64 - lzq; let lw = (w4[i]-mw) as f64 - lzw; kl += lq.exp()*(lq-lw); }
    (cos, kl, aq==aw, -((q4[next_tok]-mq) as f64 - lzq), -((w4[next_tok]-mw) as f64 - lzw))
}
fn sm_q8(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 128 + nbuf * 4 * bm * 4) as u32 }
fn sm_k64(bm: usize) -> u32 { (2 * bm * 128 + 2 * 2 * bm * 4) as u32 }

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-v4")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_rope_kv = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_attn = ctx.get_fn(m_base, "attn_gqa_warp_gated_q8_1")?;
    let f_res_q81_p = ctx.get_fn(m_base, "res_add_rmsnorm_quant_q8_1")?;
    let f_q80_m8_p = ctx.get_fn(m_base, "gemm_q8_0_m8_2t")?;
    let m_mod = ctx.compile_module(NVFP4_V4_CU, "nvfp4_v4.cu", &arch)?;

    // 1. Verify 6-op PRMT & k10 decode bit-exact!
    let d_t = ctx.alloc(24)?;
    ctx.launch(ctx.get_fn(m_mod, "test_6op_and_k10")?, (1,1,1), (32,1,1), 0, &mut [(&d_t as *const u64) as *mut c_void])?;
    let mut tb = [0u8; 24]; ctx.dtoh_sync(&mut tb, d_t)?; ctx.free(d_t);
    let got_i8: Vec<i8> = tb.iter().map(|&b| b as i8).collect();
    let exp_lut: [i8; 16] = [0,1,2,3,4,6,8,12, 0,-1,-2,-3,-4,-6,-8,-12];
    let exp_k10: [i8; 8] = [0, 120, 0, -120, 14, -7, 21, -21];
    if &got_i8[0..16] != &exp_lut || &got_i8[16..24] != &exp_k10 {
        return Err(format!("6op/k10 decode FAILED: got {:?}", got_i8));
    }
    println!("[PASS] 6-op PRMT decode (16/16 exact) & k10 SIMD rescale ([0,120,0,-120, 14,-7,21,-21] exact!)");

    let f_amax = ctx.get_fn(m_mod, "amax_q80")?;
    let f_to_nv_rm = ctx.get_fn(m_mod, "q80_to_nvfp4_rm")?;
    let f_pack_nv = ctx.get_fn(m_mod, "pack_nvfp4_to_mma")?;
    let f_pack_q8 = ctx.get_fn(m_mod, "pack_q80_to_mma")?;
    let f_embd = ctx.get_fn(m_mod, "embd_lookup_q80")?;
    let f_gate = ctx.get_fn(m_mod, "gate_proj_sigmoid_q80")?;
    let f_norm_q8 = ctx.get_fn(m_mod, "res_add_rmsnorm_q81_soa")?;
    let f_geglu_q8 = ctx.get_fn(m_mod, "geglu_exact_q81_soa")?;
    let f_soa8 = ctx.get_fn(m_mod, "q81_aos_to_soa")?;
    let f_norm_nv = ctx.get_fn(m_mod, "res_add_rmsnorm_nvfp4_soa")?;
    let f_geglu_nv = ctx.get_fn(m_mod, "geglu_nvfp4_soa")?;
    let f_q81_to_nv = ctx.get_fn(m_mod, "q81_to_nvfp4_soa")?;
    let f_zero = ctx.get_fn(m_mod, "zero_f32_u4")?;
    let f_q8_n2 = ctx.get_fn(m_mod, "q80_64x128_n2")?;
    let f_q8_n3_sk = ctx.get_fn(m_mod, "q80_64x128_n3_sk")?;

    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?; ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len() >= 2 { info.dims[1] } else { 1 }, info.dims[0]))
    };
    let (token_embd, _, _) = load_raw("token_embd.weight")?;
    let (output_norm, _, _) = load_raw("output_norm.weight")?;
    let build_dual = |l: usize, raw: u64, n_out: usize, k_in: usize| -> Result<DualTensor, String> {
        let nb32 = k_in / 32; let nb16 = k_in / 16; let n_tiles = n_out / 16; let n_pairs = k_in / 64;
        ctx.zero_async(d_am, 4)?; let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, 1i32);
        ctx.launch(f_amax, (256,1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        let am = read_f32(&ctx, d_am, 1)?[0]; let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
        let mut nv_fp4_rm = ctx.alloc(n_out * (k_in / 2))?; let mut nv_e4_rm = ctx.alloc(n_out * nb16)?;
        ctx.launch(f_to_nv_rm, (((n_out*nb16) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&nv_fp4_rm as *const u64) as *mut c_void, (&nv_e4_rm as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?;
        let nv_mma_qs = ctx.alloc(n_tiles * n_pairs * 32 * 16)?; let nv_mma_e4 = ctx.alloc(n_tiles * n_pairs * 16 * 4)?;
        ctx.launch(f_pack_nv, (((n_tiles*n_pairs*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&nv_fp4_rm as *const u64) as *mut c_void, (&nv_e4_rm as *const u64) as *mut c_void, (&nv_mma_qs as *const u64) as *mut c_void, (&nv_mma_e4 as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        ctx.sync()?; if l > 0 { ctx.free(nv_fp4_rm); ctx.free(nv_e4_rm); nv_fp4_rm = 0; nv_e4_rm = 0; }
        let (q80_mma_qs, q80_mma_d) = (ctx.alloc(n_tiles * nb32 * 32 * 16)?, ctx.alloc(n_tiles * nb32 * 16 * 2)?);
        ctx.launch(f_pack_q8, (((n_tiles*nb32*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&q80_mma_qs as *const u64) as *mut c_void, (&q80_mma_d as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        ctx.sync()?; let q80_keep = if l == 0 { raw } else { ctx.free(raw); 0 };
        Ok(DualTensor { q80_raw: q80_keep, q80_mma_qs, q80_mma_d, nv_fp4_rm, nv_e4_rm, nv_mma_qs, nv_mma_e4, g_w, n_out, k_in })
    };
    let t0 = Instant::now();
    let mut layers = Vec::with_capacity(N_LAYERS);
    for l in 0..N_LAYERS {
        let (attn_norm, _, _) = load_raw(&format!("blk.{l}.attn_norm.weight"))?;
        let (qp, qn, qk) = load_raw(&format!("blk.{l}.attn_qkv.weight"))?;
        let (gate_raw, _, _) = load_raw(&format!("blk.{l}.attn_gate.weight"))?;
        let (ap, an, ak) = load_raw(&format!("blk.{l}.attn_output.weight"))?;
        let (ffn_norm, _, _) = load_raw(&format!("blk.{l}.ffn_norm.weight"))?;
        let (fp, fn_, fk) = load_raw(&format!("blk.{l}.ffn_gate.weight"))?;
        let (up, un, uk) = load_raw(&format!("blk.{l}.ffn_up.weight"))?;
        let (dp, dn, dk) = load_raw(&format!("blk.{l}.ffn_down.weight"))?;
        let is_sliding = (l % 4) != 3; let cache_cap = if is_sliding { 1024 } else { 512 };
        let k_cache = ctx.alloc(cache_cap * KV_DIM * 2)?; let v_cache = ctx.alloc(cache_cap * KV_DIM * 2)?;
        ctx.zero_async(k_cache, cache_cap * KV_DIM * 2)?; ctx.zero_async(v_cache, cache_cap * KV_DIM * 2)?;
        layers.push(Layer { attn_norm, qkv: build_dual(l,qp,qn,qk)?, gate_raw, ao: build_dual(l,ap,an,ak)?, ffn_norm,
            fg: build_dual(l,fp,fn_,fk)?, fu: build_dual(l,up,un,uk)?, fd: build_dual(l,dp,dn,dk)?,
            is_sliding, rope_dim: if is_sliding { 256 } else { 64 }, rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 }, k_cache, v_cache, cache_cap });
    }
    ctx.free(d_am);
    println!("Loaded 180 tensors (NVFP4=2.12 GiB 4.50 bpw) in {:.2}s", t0.elapsed().as_secs_f64());

    let max_m = 1024usize;
    let d_xq8 = ctx.alloc(max_m * FFN)?; let d_xd8 = ctx.alloc(max_m * (FFN / 32) * 4)?;
    let d_xf4 = ctx.alloc(max_m * (FFN / 2))?; let d_xe4 = ctx.alloc(max_m * (FFN / 32) * 2)?; let d_xgs = ctx.alloc(max_m * 4)?;
    let d_out = ctx.alloc(max_m * FFN * 4)?; let d_tmp = ctx.alloc(max_m * FFN * 4)?; let d_ones = ctx.alloc(FFN * 4)?; let d_xf32 = ctx.alloc(max_m * FFN * 4)?;
    let mut host_x = vec![0f32; max_m * FFN]; let mut seed: u64 = 0x1234_5678_9abc_def0;
    for v in &mut host_x { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); *v = (((seed >> 40) as f32) / 16777216.0 - 0.5) * 0.6; }
    let hb: Vec<u8> = host_x.iter().flat_map(|x| x.to_le_bytes()).collect(); ctx.htod_async(d_tmp, &hb)?;
    let ones: Vec<u8> = vec![1.0f32; FFN].iter().flat_map(|x| x.to_le_bytes()).collect(); ctx.htod_async(d_ones, &ones)?;
    let q_init = |m: usize, k: usize| -> Result<(), String> {
        let (mut ki, mut mi, mut ci, mut eps) = (k as i32, m as i32, 1i32, EPS); let z0: u64 = 0;
        ctx.launch(f_norm_q8, (m as u32,1,1), (256,1,1), 0, &mut [(&d_tmp as *const u64) as *mut c_void, (&z0 as *const u64) as *mut c_void, (&d_ones as *const u64) as *mut c_void, (&d_xf32 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
        ctx.launch(f_norm_nv, (m as u32,1,1), (256,1,1), 0, &mut [(&d_tmp as *const u64) as *mut c_void, (&z0 as *const u64) as *mut c_void, (&d_ones as *const u64) as *mut c_void, (&d_xf32 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?;
        ctx.sync()
    };

    let t_fg = &layers[0].fg; let t_fd = &layers[0].fd; let t_qkv = &layers[0].qkv; let t_ao = &layers[0].ao;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    let bench8 = |name: &str, sym: &str, dt: &DualTensor, m: usize, nbuf: usize, gz: u32| -> Result<CuFunction, String> {
        let f = ctx.get_fn(m_mod, sym)?; let sm = sm_q8(64, nbuf); ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = ctx.func_stats(f)?; let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, m as i32);
        let g = ((dt.n_out/128) as u32, (m/64) as u32, gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            ctx.launch(f, g, (256,1,1), sm, &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])
        };
        for _ in 0..5 { run1()?; } ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..60 { run1()?; } ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 60.0;
        println!("  {name:30}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B g=({},{},{})", 2.0 * m as f64 * dt.n_out as f64 * dt.k_in as f64 / (ms * 1e9), g.0, g.1, g.2);
        Ok(f)
    };
    let bench4 = |name: &str, sym: &str, dt: &DualTensor, m: usize, gz: u32| -> Result<CuFunction, String> {
        let f = ctx.get_fn(m_mod, sym)?; let sm = sm_k64(64); ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = ctx.func_stats(f)?; let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, m as i32);
        let g = ((dt.n_out/128) as u32, (m/64) as u32, gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            ctx.launch(f, g, (256,1,1), sm, &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])
        };
        for _ in 0..5 { run1()?; } ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..60 { run1()?; } ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 60.0;
        println!("  {name:30}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B g=({},{},{})", 2.0 * m as f64 * dt.n_out as f64 * dt.k_in as f64 / (ms * 1e9), g.0, g.1, g.2);
        Ok(f)
    };

    q_init(256, H)?;
    println!("\n=== SM89 TRUE NVFP4 BREAKTHROUGH: K=32/K=64 Rescaled m16n8k32.s8 vs 6-op K=16 ===");
    let f_k16_6op = bench8("W4x8 EXACT k16 6op n2 fg",  "w4x8_k16_6op_n2", t_fg, 256, 2, 1)?;
    let f_k32_n2  = bench8("W4x8 k32_k10     n2 fg",    "w4x8_k32_n2",     t_fg, 256, 2, 1)?;
    let f_k32_n3  = bench8("W4x8 k32_k10     n3 fg",    "w4x8_k32_n3",     t_fg, 256, 3, 1)?;
    let f_x4_k64  = bench4("W4x4 k64_k10     n2 fg",    "w4x4_k64_n2",     t_fg, 256, 1)?;
    let _         = bench8("W4x8 k32_k10     n2 qkv",   "w4x8_k32_n2",     t_qkv,256, 2, 1)?;
    let _         = bench4("W4x4 k64_k10     n2 qkv",   "w4x4_k64_n2",     t_qkv,256, 1)?;
    q_init(256, FFN)?;
    let f_k16_sk  = bench8("W4x8 EXACT k16 6op sk4 fd", "w4x8_k16_6op_n2_sk", t_fd, 256, 2, 4)?;
    let f_k32_sk  = bench8("W4x8 k32_k10     n2 sk4 fd","w4x8_k32_n2_sk",     t_fd, 256, 2, 4)?;
    let f_k32_sk3 = bench8("W4x8 k32_k10     n3 sk4 fd","w4x8_k32_n3_sk",     t_fd, 256, 3, 4)?;
    let f_x4_sk   = bench4("W4x4 k64_k10     n2 sk4 fd","w4x4_k64_n2_sk",     t_fd, 256, 4)?;
    q_init(256, Q_DIM)?;
    let _         = bench8("W4x8 k32_k10     n3 sk4 ao","w4x8_k32_n3_sk",     t_ao, 256, 3, 4)?;

    println!("\n=== Peak Scaling M=512 / M=1024 (fg=[10240,2560]) ===");
    for m_sz in [512usize, 1024] {
        q_init(m_sz, H)?;
        let _ = bench8(&format!("W4x8 k16_6op n2 (M={m_sz})"), "w4x8_k16_6op_n2", t_fg, m_sz, 2, 1)?;
        let _ = bench8(&format!("W4x8 k32_k10 n2 (M={m_sz})"), "w4x8_k32_n2",     t_fg, m_sz, 2, 1)?;
        let _ = bench8(&format!("W4x8 k32_k10 n3 (M={m_sz})"), "w4x8_k32_n3",     t_fg, m_sz, 3, 1)?;
        let _ = bench4(&format!("W4x4 k64_k10 n2 (M={m_sz})"), "w4x4_k64_n2",     t_fg, m_sz, 1)?;
    }

    // M=8 Decode r4_6op!
    println!("\n=== M=8 Decode r4_6op (true 4.50 bpw NVFP4!) ===");
    q_init(8, H)?;
    let f_r4_6 = ctx.get_fn(m_mod, "nv_m8_r4_6op")?;
    for (lbl, dt) in [("fg [10240,2560]", t_fg), ("qkv [6144,2560]", t_qkv)] {
        let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, 8i32);
        let b_nv = (dt.n_out * (dt.k_in / 2) + dt.n_out * (dt.k_in / 16)) as f64;
        let g = ((dt.n_out as u32).div_ceil(16), 1, 1);
        for _ in 0..10 { ctx.launch(f_r4_6, g, (128,1,1), 0, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..120 { ctx.launch(f_r4_6, g, (128,1,1), 0, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 120.0;
        println!("  {lbl}: r4_6op={ms:.4}ms ({:.1} GB/s)", b_nv / (ms * 1e6));
    }

    // FULL 36-LAYER pp256 SPEED + ACCURACY (cos / KL / top-1 / PPL)!
    let m = 256usize;
    let d_ids = ctx.alloc(m * 4)?; let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(m * H * 4)?; let d_norm = ctx.alloc(m * H * 4)?;
    let d_qkv = ctx.alloc(m * QKV_DIM * 4)?; let d_gate = ctx.alloc(m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(m * (Q_DIM / 32) * 40)?; let d_ao = ctx.alloc(m * H * 4)?;
    let d_fg = ctx.alloc(m * FFN * 4)?; let d_fu = ctx.alloc(m * FFN * 4)?; let d_fd = ctx.alloc(m * H * 4)?;
    let d_all_h = ctx.alloc(m * H * 4)?; let d_all_xq8 = ctx.alloc(m * (H / 32) * 40)?;
    let d_lr = ctx.alloc(m * VOCAB * 4)?; let d_ln = ctx.alloc(m * VOCAB * 4)?;
    ctx.set_max_dynamic_smem(f_q8_n2, sm_q8(64, 2) as i32)?; ctx.set_max_dynamic_smem(f_q8_n3_sk, sm_q8(64, 3) as i32)?;

    let tokenizer = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| e.to_string())?;
    let text = concat!(
        "In Ada Lovelace (SM89), consumer GeForce GPUs throttle FP16/FP8 Tensor Core accumulation into FP32 ",
        "to half rate, while INT8 (m16n8k32.s8) and FP16-accumulated QMMA (m16n8k32.f16.e5m2.e5m2.f16) run at full rate. ",
        "在 Spark-X2.6-4B 的预填充阶段，我们把 Q4_K 权重离线转换为 OCP MXFP4 (E2M1 + UE8M0, block=32)，",
        "并在合作解码阶段通过 PRMT 查找表把 4 个 K=32 块对齐到同一指数最大值，直接喂入未限速的 E5M2 QMMA.F16 流水线。\n",
        "fn dot_mxfp4(a: &[u8], ae: &[u8], b: &[u8], be: &[u8]) -> f32 {\n",
        "    let mut acc = 0.0f32;\n",
        "    for blk in 0..ae.len() {\n",
        "        let scale = 2.0f32.powi(ae[blk] as i32 + be[blk] as i32 - 254);\n",
        "        let mut s = 0i32;\n",
        "        for i in 0..32 { s += decode(a, blk * 32 + i) * decode(b, blk * 32 + i); }\n",
        "        acc += (s as f32) * 0.25 * scale;\n",
        "    }\n",
        "    acc\n",
        "}\n",
        "To guarantee zero FP16 accumulator overflow on real Transformer outlier activations, every token row is scaled ",
        "by a power-of-two factor so its quantized E5M2 values stay bounded by 32.0, keeping the 128-element partial sum ",
        "strictly below 24576 << 65504. 这个方案是否可以在保持 4.25 bpw 权重体积的同时大幅提升 Prefill 吞吐？",
        "Let us run a full 36-layer end-to-end validation comparing cosine similarity, KL divergence, top-1 agreement, ",
        "teacher-forced perplexity, and cold prefill latency directly against the production Q4_K engine."
    );
    let enc = tokenizer.encode(text, true).map_err(|e| e.to_string())?;
    let mut ids256: Vec<i32> = enc.get_ids().iter().map(|&x| x as i32).collect();
    while ids256.len() < 256 { let e = ids256.clone(); ids256.extend(e); } ids256.truncate(256);
    let id_bytes: Vec<u8> = ids256.iter().flat_map(|x| x.to_le_bytes()).collect();
    let _ = f_k32_n3; let _ = f_k32_sk3;

    // mode: 0=Q8_0 V7, 1=W4x8 k16_6op, 2=W4x8 k32_k10, 3=W4x4 k64_k10
    let run_36 = |mode: i32, skip_n: usize, out_logits: u64, with_lm: bool| -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)?; ctx.htod_async(d_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut qdim_i, mut nh_i, mut m_i, mut eps, mut win_i, mut ci) = (H as i32, FFN as i32, Q_DIM as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32, 1i32);
        ctx.launch(f_embd, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [(&token_embd as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
        let launch_lin = |dt: &DualTensor, dy: u64, eff: i32, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut ml) = (dt.n_out as i32, dt.k_in as i32, m as i32);
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            match eff {
                0 => { let (f, nb) = if gz > 1 { (f_q8_n3_sk, 3) } else { (f_q8_n2, 2) };
                    ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_q8(64, nb), &mut [(&dt.q80_mma_qs as *const u64) as *mut c_void, (&dt.q80_mma_d as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void]) }
                1 => { let f = if gz > 1 { f_k16_sk } else { f_k16_6op };
                    ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_q8(64, 2), &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void]) }
                2 => { let f = if gz > 1 { f_k32_sk } else { f_k32_n2 };
                    ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_q8(64, 2), &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void]) }
                _ => { let f = if gz > 1 { f_x4_sk } else { f_x4_k64 };
                    ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_k64(64), &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void]) }
            }
        };
        let mut prev_res: u64 = 0; let null_f32: u64 = 0;
        for (li, lw) in layers.iter().enumerate() {
            let eff = if skip_n > 0 && (li < skip_n || li >= N_LAYERS - skip_n) { 0 } else { mode };
            if eff <= 2 {
                ctx.launch(f_norm_q8, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            } else {
                ctx.launch(f_norm_nv, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?;
            }
            launch_lin(&lw.qkv, d_qkv, eff, 1)?;
            ctx.launch(f_gate, (4, m as u32, 1), (128,1,1), 0, &mut [(&lw.gate_raw as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            ctx.launch(f_rope_kv, (20, m as u32, 1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void])?;
            ctx.launch(f_attn, (4, m as u32, 1), (128,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
            if eff <= 2 { ctx.launch(f_soa8, (((m*(Q_DIM/32)) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&d_ao_q8 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?; }
            else { ctx.launch(f_q81_to_nv, (m as u32,1,1), (256,1,1), 0, &mut [(&d_ao_q8 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?; }
            launch_lin(&lw.ao, d_ao, eff, 4)?;
            if eff <= 2 { ctx.launch(f_norm_q8, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_f32 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?; }
            else { ctx.launch(f_norm_nv, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?; }
            launch_lin(&lw.fg, d_fg, eff, 1)?;
            launch_lin(&lw.fu, d_fu, eff, 1)?;
            if eff <= 2 { ctx.launch(f_geglu_q8, (((m*(FFN/32)) as u32).div_ceil(8),1,1), (256,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?; }
            else { ctx.launch(f_geglu_nv, (m as u32,1,1), (256,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_tmp as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?; }
            launch_lin(&lw.fd, d_fd, eff, 4)?;
            prev_res = d_fd;
        }
        if with_lm {
            ctx.launch(f_res_q81_p, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&d_all_h as *const u64) as *mut c_void, (&d_all_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            let mut off = 0usize;
            while off < m {
                let sub = (m - off).min(8); let x_sub = d_all_xq8 + (off*(H/32)*40) as u64; let y_sub = out_logits + (off*VOCAB*4) as u64;
                let (mut ni, mut ki, mut si) = (VOCAB as i32, H as i32, sub as i32);
                ctx.launch(f_q80_m8_p, ((VOCAB as u32).div_ceil(4),1,1), (128,1,1), 0, &mut [(&token_embd as *const u64) as *mut c_void, (&x_sub as *const u64) as *mut c_void, (&y_sub as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void])?;
                off += sub;
            }
        }
        Ok(())
    };

    println!("\n=== FULL 36-LAYER pp256 (excl. lm_head) SPEED + ACCURACY ===");
    run_36(0, 0, d_lr, true)?; ctx.sync()?;
    let ref_logits = read_f32(&ctx, d_lr, m * VOCAB)?; let n_pos = (m - 1) as f64;
    let ref_ppl = (0..(m-1)).map(|p| stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &ref_logits[p*VOCAB..(p+1)*VOCAB], ids256[p+1] as usize).3).sum::<f64>() / n_pos;
    let time_36 = |mode: i32, skip_n: usize| -> Result<f64, String> {
        for _ in 0..2 { run_36(mode, skip_n, d_ln, false)?; } ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..12 { run_36(mode, skip_n, d_ln, false)?; } ctx.record_event(ev_e)?; ctx.sync()?;
        Ok(ctx.elapsed_ms(ev_s, ev_e)? as f64 / 12.0)
    };
    let t_ref = time_36(0, 0)?;
    println!("  [REF] Q8_0 V7 exact (all 180)  : {t_ref:5.2} ms ({:7.1} t/s) | PPL={:.3}", 256000.0/t_ref, ref_ppl.exp());
    for (lbl, mode, skip_n) in [
        ("W4x8 EXACT k16_6op (all 180)",  1, 0usize),
        ("W4x8 k32_k10     (all 180)",  2, 0),
        ("W4x8 k32_k10     skip 2+2",   2, 2),
        ("W4x8 k32_k10     skip 4+4",   2, 4),
        ("W4x4 k64_k10     (all 180)",  3, 0),
        ("W4x4 k64_k10     skip 4+4",   3, 4),
    ] {
        run_36(mode, skip_n, d_ln, true)?; ctx.sync()?;
        let got = read_f32(&ctx, d_ln, m * VOCAB)?;
        let (mut sc, mut sk, mut ok, mut nw) = (0.0f64, 0.0f64, 0usize, 0.0f64);
        for p in 0..(m-1) { let (cos, kl, ag, _, n2) = stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &got[p*VOCAB..(p+1)*VOCAB], ids256[p+1] as usize); sc+=cos; sk+=kl; if ag { ok+=1; } nw+=n2; }
        let ms = time_36(mode, skip_n)?;
        println!("  {lbl:30}: {ms:5.2} ms ({:7.1} t/s, {:.2}x) | cos={:.5} KL={:.4} top1={:3}/255 ({:4.1}%) PPL={:6.3}",
                 256000.0/ms, t_ref/ms, sc/n_pos, sk/n_pos, ok, ok as f64/n_pos*100.0, (nw/n_pos).exp());
    }
    Ok(())
}
