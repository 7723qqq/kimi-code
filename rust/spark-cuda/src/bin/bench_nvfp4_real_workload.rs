use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::GgufFile;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, Q_DIM, SLIDING_WINDOW, TARGET_DSPARK_LAYERS,
    VOCAB,
};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const NVFP4_REAL_CU: &str = r#"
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
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_k10(uint32_t nib, uint32_t k) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t c;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t s1 = c & 0x01010101u;
    uint32_t sm = s1 * 255u;
    return ((pos * k) ^ sm) + s1;
}
__device__ __forceinline__ void decode_u4_to_s8_lop3(uint4 v, uint4& o0, uint4& o1) {
    o0.x = fp4x4_to_s8x4_lop3(v.x & 0xFFFFu); o0.y = fp4x4_to_s8x4_lop3(v.x >> 16);
    o0.z = fp4x4_to_s8x4_lop3(v.y & 0xFFFFu); o0.w = fp4x4_to_s8x4_lop3(v.y >> 16);
    o1.x = fp4x4_to_s8x4_lop3(v.z & 0xFFFFu); o1.y = fp4x4_to_s8x4_lop3(v.z >> 16);
    o1.z = fp4x4_to_s8x4_lop3(v.w & 0xFFFFu); o1.w = fp4x4_to_s8x4_lop3(v.w >> 16);
}
__device__ __forceinline__ void decode_u4_to_s8_6op(uint4 v, uint4& o0, uint4& o1) {
    o0.x = fp4x4_to_s8x4_6op(v.x & 0xFFFFu); o0.y = fp4x4_to_s8x4_6op(v.x >> 16);
    o0.z = fp4x4_to_s8x4_6op(v.y & 0xFFFFu); o0.w = fp4x4_to_s8x4_6op(v.y >> 16);
    o1.x = fp4x4_to_s8x4_6op(v.z & 0xFFFFu); o1.y = fp4x4_to_s8x4_6op(v.z >> 16);
    o1.z = fp4x4_to_s8x4_6op(v.w & 0xFFFFu); o1.w = fp4x4_to_s8x4_6op(v.w >> 16);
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
__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// =========================================================================
// Conversion & Packing
// =========================================================================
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
// NVFP4 Embedding Lookup (1.89x smaller than Q8_0!) + Graph Self-Loop Copy
// =========================================================================
extern "C" __global__ void embd_lookup_nvfp4(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    const int* __restrict__ ids, float* __restrict__ out, int H, int M, float g_w
) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (m >= M || tid >= H) return;
    int tok = ids[m], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    uint8_t nib = (l & 1) ? (byte >> 4) : (byte & 15);
    out[(size_t)m * H + tid] = e2m1[nib] * sc;
}
extern "C" __global__ void copy_embd_next_nvfp4(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    const int* __restrict__ tok_ptr, float* __restrict__ out, int H, float g_w
) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (tid >= H) return;
    int tok = tok_ptr[0], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    uint8_t nib = (l & 1) ? (byte >> 4) : (byte & 15);
    out[tid] = e2m1[nib] * sc;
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

// =========================================================================
// Ultra-Fast NVFP4 Decode Kernels (M=1 and M=8, AoS BlockQ8_1, 615-658 GB/s!)
// =========================================================================
template<int RPT, bool USE_6OP>
__device__ __forceinline__ void nvfp4_m1_aos_impl(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * RPT;
    if (r0 >= N) return;
    float acc[RPT] = {};
    for (int b = lane; b < nb32; b += 32) {
        const BlockQ8_1* xb = &X[b];
        float xd = __ldg(&xb->d);
        int xq[8];
        #pragma unroll
        for (int i = 0; i < 8; ++i) xq[i] = __ldg(&xb->qs[i]);
        #pragma unroll
        for (int rr = 0; rr < RPT; ++rr) {
            int row = r0 + rr;
            uint4 fv = __ldg(&W_fp4[(size_t)row * nb32 + b]);
            uint16_t ep = __ldg(&W_e4x2[(size_t)row * nb32 + b]);
            uint4 w0, w1;
            if constexpr (USE_6OP) decode_u4_to_s8_6op(fv, w0, w1);
            else decode_u4_to_s8_lop3(fv, w0, w1);
            float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
            int s0 = 0, s1 = 0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(xq[0]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(xq[1]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(xq[2]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(xq[3]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(xq[4]), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(xq[5]), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(xq[6]), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(xq[7]), "r"(s1));
            acc[rr] = fmaf(xd, fmaf(wl, (float)s0, wh * (float)s1), acc[rr]);
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int rr = 0; rr < RPT; ++rr) {
        float v = warp_sum(acc[rr]);
        if (lane == 0) Y[r0 + rr] = v * ep;
    }
}
extern "C" __global__ __launch_bounds__(128) void nv_m1_r2(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nvfp4_m1_aos_impl<2,false>(a,b,x,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m1_r4(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nvfp4_m1_aos_impl<4,false>(a,b,x,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m1_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nvfp4_m1_aos_impl<4,true>(a,b,x,y,N,K,gw); }

// Fused NVFP4 FFN gate + up + exact GeGLU + BlockQ8_1 for M=1!
// 1 CTA = 8 warps = 32 FFN output channels (4 channels/warp -> exact 1 BlockQ8_1 written by warp 0!)
extern "C" __global__ __launch_bounds__(256) void nv_fused_ffn_m1(
    const uint4* __restrict__ Wg_f, const uint16_t* __restrict__ Wg_e, float gw_g,
    const uint4* __restrict__ Wu_f, const uint16_t* __restrict__ Wu_e, float gw_u,
    const BlockQ8_1* __restrict__ X, BlockQ8_1* __restrict__ out_q8,
    int FFN, int H
) {
    int nb32 = H >> 5, wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    int ch0 = blockIdx.x * 32 + wid * 4;
    float ag[4] = {}, au[4] = {};
    for (int b = lane; b < nb32; b += 32) {
        const BlockQ8_1* xb = &X[b]; float xd = __ldg(&xb->d);
        int xq[8];
        #pragma unroll
        for (int i = 0; i < 8; ++i) xq[i] = __ldg(&xb->qs[i]);
        #pragma unroll
        for (int r = 0; r < 4; ++r) {
            int row = ch0 + r;
            uint4 fg = __ldg(&Wg_f[(size_t)row * nb32 + b]); uint16_t eg = __ldg(&Wg_e[(size_t)row * nb32 + b]);
            uint4 g0, g1; decode_u4_to_s8_lop3(fg, g0, g1); float gl, gh; e4m3x2_to_f32x2(eg, gl, gh);
            int s0 = 0, s1 = 0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(g0.x), "r"(xq[0]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(g0.y), "r"(xq[1]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(g0.z), "r"(xq[2]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(g0.w), "r"(xq[3]), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(g1.x), "r"(xq[4]), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(g1.y), "r"(xq[5]), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(g1.z), "r"(xq[6]), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(g1.w), "r"(xq[7]), "r"(s1));
            ag[r] = fmaf(xd, fmaf(gl, (float)s0, gh * (float)s1), ag[r]);
            uint4 fu = __ldg(&Wu_f[(size_t)row * nb32 + b]); uint16_t eu = __ldg(&Wu_e[(size_t)row * nb32 + b]);
            uint4 u0, u1; decode_u4_to_s8_lop3(fu, u0, u1); float ul, uh; e4m3x2_to_f32x2(eu, ul, uh);
            int t0 = 0, t1 = 0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(u0.x), "r"(xq[0]), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(u0.y), "r"(xq[1]), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(u0.z), "r"(xq[2]), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(u0.w), "r"(xq[3]), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(u1.x), "r"(xq[4]), "r"(t1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(u1.y), "r"(xq[5]), "r"(t1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(u1.z), "r"(xq[6]), "r"(t1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(u1.w), "r"(xq[7]), "r"(t1));
            au[r] = fmaf(xd, fmaf(ul, (float)t0, uh * (float)t1), au[r]);
        }
    }
    __shared__ float sm[32];
    float eg = 0.5f * gw_g, eu = 0.5f * gw_u;
    #pragma unroll
    for (int r = 0; r < 4; ++r) {
        float g = warp_sum(ag[r]) * eg, u = warp_sum(au[r]) * eu;
        if (lane == 0) sm[wid * 4 + r] = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
    }
    __syncthreads();
    if (wid == 0) {
        float val = sm[lane];
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
        float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
        float sq = warp_sum((float)q);
        BlockQ8_1* dst = &out_q8[blockIdx.x];
        if (lane == 0) { dst->d = d; dst->s = d * sq; }
        uint8_t qb = (uint8_t)(int8_t)q;
        uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+0) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+1)<<8)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+2)<<16) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane&~3)+3)<<24);
        if ((lane & 3) == 0) dst->qs[lane >> 2] = (int)pk;
    }
}

// M=8 Verify kernel (AoS BlockQ8_1, 4 rows/warp -> 615-658 GB/s GDDR6X peak!)
template<int RPT, bool USE_6OP>
__device__ __forceinline__ void nvfp4_m8_aos_impl(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * RPT;
    if (r0 >= N) return;
    float acc[RPT][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        int xq[8][8]; float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            const BlockQ8_1* xb = &X[(size_t)m * nb32 + b];
            xd[m] = __ldg(&xb->d);
            #pragma unroll
            for (int i = 0; i < 8; ++i) xq[m][i] = __ldg(&xb->qs[i]);
        }
        #pragma unroll
        for (int rr = 0; rr < RPT; ++rr) {
            int row = r0 + rr;
            uint4 fv = __ldg(&W_fp4[(size_t)row * nb32 + b]);
            uint16_t ep = __ldg(&W_e4x2[(size_t)row * nb32 + b]);
            uint4 w0, w1;
            if constexpr (USE_6OP) decode_u4_to_s8_6op(fv, w0, w1);
            else decode_u4_to_s8_lop3(fv, w0, w1);
            float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
            #pragma unroll
            for (int m = 0; m < 8; ++m) {
                int s0 = 0, s1 = 0;
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(xq[m][0]), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(xq[m][1]), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(xq[m][2]), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(xq[m][3]), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(xq[m][4]), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(xq[m][5]), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(xq[m][6]), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(xq[m][7]), "r"(s1));
                acc[rr][m] = fmaf(xd[m], fmaf(wl, (float)s0, wh * (float)s1), acc[rr][m]);
            }
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int rr = 0; rr < RPT; ++rr)
        #pragma unroll
        for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[rr][m]); if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * ep; }
}
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_lop3(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, int M, float gw) { nvfp4_m8_aos_impl<4,false>(a,b,x,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, int M, float gw) { nvfp4_m8_aos_impl<4,true>(a,b,x,y,N,K,M,gw); }

// =========================================================================
// Prefill SoA Activation + GEMM Kernels (W4x8 k32_k10, W4x8 EXACT k16_6op, Q8_0 V7)
// =========================================================================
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
extern "C" __global__ void zero_f32_u4(float4* __restrict__ p, int n4) { int i = blockIdx.x * blockDim.x + threadIdx.x; if (i < n4) p[i] = make_float4(0,0,0,0); }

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
            float w0l, w0h, w1l, w1h; e4m3x2_to_f32x2(s0p, w0l, w0h); e4m3x2_to_f32x2(s1p, w1l, w1h);
            float sm0 = fmaxf(w0l, w0h), sm1 = fmaxf(w1l, w1h);
            uint32_t kl0 = (sm0 > 0.0f) ? (uint32_t)__float2int_rn(w0l / sm0 * (float)KMAX) : 0u;
            uint32_t kh0 = (sm0 > 0.0f) ? (uint32_t)__float2int_rn(w0h / sm0 * (float)KMAX) : 0u;
            uint32_t kl1 = (sm1 > 0.0f) ? (uint32_t)__float2int_rn(w1l / sm1 * (float)KMAX) : 0u;
            uint32_t kh1 = (sm1 > 0.0f) ? (uint32_t)__float2int_rn(w1h / sm1 * (float)KMAX) : 0u;
            uint32_t a0 = fp4x4_to_s8x4_k10(wl & 0xFFFFu, kl0), a1 = fp4x4_to_s8x4_k10(wl >> 16, kl1);
            uint32_t a2 = fp4x4_to_s8x4_k10(wh & 0xFFFFu, kh0), a3 = fp4x4_to_s8x4_k10(wh >> 16, kh1);
            int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) { int mr = wy * (MT * 8) + mi * 8 + gid; const uint32_t* rp = &smX[(cur * BM + mr) * 32]; mma_k32_s8(d[mi][0],d[mi][1],d[mi][2],d[mi][3],a0,a1,a2,a3,rp[x_col(mr,bk*2)*4+t],rp[x_col(mr,bk*2+1)*4+t]); }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) { int mb = wy * (MT * 8) + mi * 8; float xd0 = smXd[(cur*4+bk)*BM+mb+col0], xd1 = smXd[(cur*4+bk)*BM+mb+col1];
                acc[mi][0]=fmaf(sm0*xd0,(float)d[mi][0],acc[mi][0]); acc[mi][1]=fmaf(sm0*xd1,(float)d[mi][1],acc[mi][1]); acc[mi][2]=fmaf(sm1*xd0,(float)d[mi][2],acc[mi][2]); acc[mi][3]=fmaf(sm1*xd1,(float)d[mi][3],acc[mi][3]); }
        }
        if (st + 1 < st1) { if constexpr (NBUF == 2) cp_async_wait<0>(); else if (ld_st < st1) cp_async_wait<NBUF - 2>(); else cp_async_wait<0>(); __syncthreads(); }
    }
    float ep = (0.5f / (float)KMAX) * g_w; int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) { int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) { atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*ep); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*ep); atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*ep); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*ep); }
        else { Y[(size_t)mc0*N+r0]=acc[mi][0]*ep; Y[(size_t)mc0*N+r1]=acc[mi][2]*ep; Y[(size_t)mc1*N+r0]=acc[mi][1]*ep; Y[(size_t)mc1*N+r1]=acc[mi][3]*ep; }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,2,false,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,3,false,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,2,true,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_k32_n3_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_k32_impl<64,128,8,1,3,true,10>(a,b,xq,xd,y,N,K,M,gw); }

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
"#;

struct NvTensor {
    fp4_rm: u64,
    e4_rm: u64,
    mma_qs: u64,
    mma_e4: u64,
    q8_mma_qs: u64,
    q8_mma_d: u64,
    g_w: f32,
    n_out: usize,
    k_in: usize,
}

struct NvLayer {
    attn_norm: u64,
    qkv: NvTensor,
    gate_q80: u64,
    ao: NvTensor,
    ffn_norm: u64,
    fg: NvTensor,
    fu: NvTensor,
    fd: NvTensor,
    is_sliding: bool,
    rope_dim: i32,
    rope_theta: f32,
    k_cache: u64,
    v_cache: u64,
    cache_cap: usize,
}

fn sm_q8(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 128 + nbuf * 4 * bm * 4) as u32 }
fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn read_i32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<i32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-real")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_res_q81 = ctx.get_fn(m_base, "res_add_rmsnorm_quant_q8_1")?;
    let f_rope_kv = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_attn_sp = ctx.get_fn(m_base, "attn_gqa_splitk_part")?;
    let f_attn_mg = ctx.get_fn(m_base, "attn_gqa_splitk_merge_q8_1")?;
    let f_attn_pp = ctx.get_fn(m_base, "attn_gqa_warp_gated_q8_1")?;
    let f_geglu_p = ctx.get_fn(m_base, "geglu_tanh_quant_q8_1")?;
    let f_copy_li = ctx.get_fn(m_base, "copy_layer_inp")?;
    let f_arg1 = ctx.get_fn(m_base, "argmax_f32_stage1")?;
    let f_arg2 = ctx.get_fn(m_base, "argmax_f32_stage2")?;
    let f_inc_pos = ctx.get_fn(m_base, "inc_pos_scalar")?;

    let m_nv = ctx.compile_module(NVFP4_REAL_CU, "nvfp4_real.cu", &arch)?;
    let f_amax = ctx.get_fn(m_nv, "amax_q80")?;
    let f_to_nv = ctx.get_fn(m_nv, "q80_to_nvfp4_rm")?;
    let f_pack_nv = ctx.get_fn(m_nv, "pack_nvfp4_to_mma")?;
    let f_pack_q8 = ctx.get_fn(m_nv, "pack_q80_to_mma")?;
    let f_embd_nv = ctx.get_fn(m_nv, "embd_lookup_nvfp4")?;
    let f_embd_next = ctx.get_fn(m_nv, "copy_embd_next_nvfp4")?;
    let f_gate_q8 = ctx.get_fn(m_nv, "gate_proj_sigmoid_q80")?;
    let f_m1_r2 = ctx.get_fn(m_nv, "nv_m1_r2")?;
    let f_m1_r4 = ctx.get_fn(m_nv, "nv_m1_r4")?;
    let f_m1_r4_6 = ctx.get_fn(m_nv, "nv_m1_r4_6op")?;
    let f_fused_ffn = ctx.get_fn(m_nv, "nv_fused_ffn_m1")?;
    let f_m8_r4 = ctx.get_fn(m_nv, "nv_m8_r4_lop3")?;
    let f_m8_r4_6 = ctx.get_fn(m_nv, "nv_m8_r4_6op")?;
    let f_norm_soa = ctx.get_fn(m_nv, "res_add_rmsnorm_q81_soa")?;
    let f_geglu_soa = ctx.get_fn(m_nv, "geglu_exact_q81_soa")?;
    let f_aos_soa = ctx.get_fn(m_nv, "q81_aos_to_soa")?;
    let f_zero = ctx.get_fn(m_nv, "zero_f32_u4")?;
    let f_k32_n2 = ctx.get_fn(m_nv, "w4x8_k32_n2")?;
    let f_k32_n3 = ctx.get_fn(m_nv, "w4x8_k32_n3")?;
    let f_k32_n2_sk = ctx.get_fn(m_nv, "w4x8_k32_n2_sk")?;
    let f_k32_n3_sk = ctx.get_fn(m_nv, "w4x8_k32_n3_sk")?;
    let f_q8_n2 = ctx.get_fn(m_nv, "q80_64x128_n2")?;
    let f_q8_n3_sk = ctx.get_fn(m_nv, "q80_64x128_n3_sk")?;
    ctx.set_max_dynamic_smem(f_k32_n2, sm_q8(64, 2) as i32)?;
    ctx.set_max_dynamic_smem(f_k32_n3, sm_q8(64, 3) as i32)?;
    ctx.set_max_dynamic_smem(f_k32_n2_sk, sm_q8(64, 2) as i32)?;
    ctx.set_max_dynamic_smem(f_k32_n3_sk, sm_q8(64, 3) as i32)?;
    ctx.set_max_dynamic_smem(f_q8_n2, sm_q8(64, 2) as i32)?;
    ctx.set_max_dynamic_smem(f_q8_n3_sk, sm_q8(64, 3) as i32)?;

    let t_load = Instant::now();
    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?; ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len() >= 2 { info.dims[1] } else { 1 }, info.dims[0]))
    };
    let mut nv_bytes = 0usize;
    let mut convert_nv = |raw: u64, n_out: usize, k_in: usize, pack_mma: bool, keep_q8_mma: bool| -> Result<NvTensor, String> {
        let nb16 = k_in / 16; let nb32 = k_in / 32; let n_tiles = n_out / 16; let n_pairs = k_in / 64;
        ctx.zero_async(d_am, 4)?; let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, 1i32);
        ctx.launch(f_amax, (256,1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        let am = read_f32(&ctx, d_am, 1)?[0]; let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
        let fp4_rm = ctx.alloc(n_out * (k_in / 2))?; let e4_rm = ctx.alloc(n_out * nb16)?;
        ctx.launch(f_to_nv, (((n_out*nb16) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&fp4_rm as *const u64) as *mut c_void, (&e4_rm as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
        ])?;
        let (mut mma_qs, mut mma_e4) = (0u64, 0u64);
        if pack_mma {
            mma_qs = ctx.alloc(n_tiles * n_pairs * 32 * 16)?;
            mma_e4 = ctx.alloc(n_tiles * n_pairs * 16 * 4)?;
            ctx.launch(f_pack_nv, (((n_tiles*n_pairs*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
                (&fp4_rm as *const u64) as *mut c_void, (&e4_rm as *const u64) as *mut c_void,
                (&mma_qs as *const u64) as *mut c_void, (&mma_e4 as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])?;
        }
        let (mut q8_mma_qs, mut q8_mma_d) = (0u64, 0u64);
        if keep_q8_mma {
            q8_mma_qs = ctx.alloc(n_tiles * nb32 * 32 * 16)?;
            q8_mma_d = ctx.alloc(n_tiles * nb32 * 16 * 2)?;
            ctx.launch(f_pack_q8, (((n_tiles*nb32*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
                (&raw as *const u64) as *mut c_void, (&q8_mma_qs as *const u64) as *mut c_void,
                (&q8_mma_d as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
            ])?;
        }
        ctx.sync()?; ctx.free(raw);
        nv_bytes += n_out * (k_in / 2) + n_out * nb16;
        Ok(NvTensor { fp4_rm, e4_rm, mma_qs, mma_e4, q8_mma_qs, q8_mma_d, g_w, n_out, k_in })
    };

    // Convert tied token_embd / lm_head [131072, 2560] directly to TRUE NVFP4 (188.7 MiB vs 356.5 MiB Q8_0!)
    let (embd_raw, embd_n, embd_k) = load_raw("token_embd.weight")?;
    let embd_nv = convert_nv(embd_raw, embd_n, embd_k, false, false)?;
    let (output_norm, _, _) = load_raw("output_norm.weight")?;
    let max_ctx = 4096usize;
    let mut layers = Vec::with_capacity(N_LAYERS);
    let mut kv_bytes_tot = 0usize;
    for l in 0..N_LAYERS {
        let (attn_norm, _, _) = load_raw(&format!("blk.{l}.attn_norm.weight"))?;
        let (qp, qn, qk) = load_raw(&format!("blk.{l}.attn_qkv.weight"))?;
        let (gate_q80, _, _) = load_raw(&format!("blk.{l}.attn_gate.weight"))?;
        let (ap, an, ak) = load_raw(&format!("blk.{l}.attn_output.weight"))?;
        let (ffn_norm, _, _) = load_raw(&format!("blk.{l}.ffn_norm.weight"))?;
        let (fp, fn_, fk) = load_raw(&format!("blk.{l}.ffn_gate.weight"))?;
        let (up, un, uk) = load_raw(&format!("blk.{l}.ffn_up.weight"))?;
        let (dp, dn, dk) = load_raw(&format!("blk.{l}.ffn_down.weight"))?;
        let is_end = l < 4 || l >= N_LAYERS - 4;
        let qkv = convert_nv(qp, qn, qk, true, is_end)?;
        let ao  = convert_nv(ap, an, ak, true, is_end)?;
        let fg  = convert_nv(fp, fn_, fk, true, is_end)?;
        let fu  = convert_nv(up, un, uk, true, is_end)?;
        let fd  = convert_nv(dp, dn, dk, true, is_end)?;
        let is_sliding = (l % 4) != 3; let cache_cap = if is_sliding { 1024 } else { max_ctx };
        let kb = cache_cap * KV_DIM * 2;
        let k_cache = ctx.alloc(kb)?; let v_cache = ctx.alloc(kb)?;
        ctx.zero_async(k_cache, kb)?; ctx.zero_async(v_cache, kb)?;
        kv_bytes_tot += kb * 2;
        layers.push(NvLayer { attn_norm, qkv, gate_q80, ao, ffn_norm, fg, fu, fd, is_sliding,
            rope_dim: if is_sliding { 256 } else { 64 }, rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
            k_cache, v_cache, cache_cap });
    }
    ctx.free(d_am);
    let (vram_free, vram_tot) = ctx.mem_info()?;
    println!("Loaded Spark-X2.6-4B -> TRUE NVFP4 (ceil, all 180 + tied lm_head/embd!) in {:.0} ms",
             t_load.elapsed().as_secs_f64() * 1000.0);
    println!("  NVFP4 rm weights = {:.2} GiB (4.50 bpw!) | KV(4096) = {:.1} MiB | VRAM free = {:.1}/{:.1} MiB (incl. MMA repack + 4+4 Q8_0 skip copy)",
             nv_bytes as f64 / (1024.0 * 1024.0 * 1024.0), kv_bytes_tot as f64 / 1048576.0,
             vram_free as f64 / 1048576.0, vram_tot as f64 / 1048576.0);

    // Scratch buffers (small M<=8 graph + prefill M<=512)
    let max_m = 8usize;
    let d_ids = ctx.alloc(max_m * 4)?; let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(max_m * H * 4)?; let d_xq8 = ctx.alloc(max_m * (H / 32) * 40)?;
    let d_qkv = ctx.alloc(max_m * QKV_DIM * 4)?; let d_gate = ctx.alloc(max_m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(max_m * (Q_DIM / 32) * 40)?; let d_ao = ctx.alloc(max_m * H * 4)?;
    let d_fg = ctx.alloc(max_m * FFN * 4)?; let d_fu = ctx.alloc(max_m * FFN * 4)?;
    let d_fq8 = ctx.alloc(max_m * (FFN / 32) * 40)?; let d_fd = ctx.alloc(max_m * H * 4)?;
    let d_logits = ctx.alloc(max_m * VOCAB * 4)?;
    let d_pv = ctx.alloc(max_m * 256 * 4)?; let d_pi = ctx.alloc(max_m * 256 * 4)?;
    let d_out_tok = ctx.alloc(max_m * 4)?; let d_layer_inp = ctx.alloc(max_m * 5 * H * 4)?;
    let d_pacc = ctx.alloc(max_m * 16 * 16 * 256 * 4)?; let d_pm = ctx.alloc(max_m * 16 * 16 * 4)?; let d_pl = ctx.alloc(max_m * 16 * 16 * 4)?;

    let pm = 512usize;
    let d_p_ids = ctx.alloc(pm * 4)?; let d_p_x = ctx.alloc(pm * H * 4)?;
    let d_p_norm = ctx.alloc(pm * H * 4)?; let d_p_xq8 = ctx.alloc(pm * FFN)?; let d_p_xd8 = ctx.alloc(pm * (FFN / 32) * 4)?;
    let d_p_qkv = ctx.alloc(pm * QKV_DIM * 4)?; let d_p_gate = ctx.alloc(pm * N_HEADS * 4)?;
    let d_p_ao_q8 = ctx.alloc(pm * (Q_DIM / 32) * 40)?; let d_p_ao = ctx.alloc(pm * H * 4)?;
    let d_p_fg = ctx.alloc(pm * FFN * 4)?; let d_p_fu = ctx.alloc(pm * FFN * 4)?; let d_p_fd = ctx.alloc(pm * H * 4)?;

    let clear_kv = || -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)
    };
    let set_pos = |pos: i32| -> Result<(), String> { ctx.htod_async(d_pos, &pos.to_le_bytes()) };
    let embed = |ids: &[i32]| -> Result<(), String> {
        let m = ids.len(); let b: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        ctx.htod_async(d_ids, &b)?;
        let (mut hi, mut mi) = (H as i32, m as i32);
        ctx.launch(f_embd_nv, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [
            (&embd_nv.fp4_rm as *const u64) as *mut c_void, (&embd_nv.e4_rm as *const u64) as *mut c_void,
            (&d_ids as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void,
            (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&embd_nv.g_w as *const f32) as *mut c_void,
        ])
    };
    let launch_nv_m1 = |f: CuFunction, rpt: u32, t: &NvTensor, dx: u64, dy: u64| -> Result<(), String> {
        let (mut ni, mut ki) = (t.n_out as i32, t.k_in as i32);
        ctx.launch(f, ((t.n_out as u32).div_ceil(4 * rpt), 1, 1), (128,1,1), 0, &mut [
            (&t.fp4_rm as *const u64) as *mut c_void, (&t.e4_rm as *const u64) as *mut c_void,
            (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void,
        ])
    };
    let launch_nv_m8 = |f: CuFunction, t: &NvTensor, dx: u64, dy: u64| -> Result<(), String> {
        let (mut ni, mut ki, mut mi) = (t.n_out as i32, t.k_in as i32, 8i32);
        ctx.launch(f, ((t.n_out as u32).div_ceil(16), 1, 1), (128,1,1), 0, &mut [
            (&t.fp4_rm as *const u64) as *mut c_void, (&t.e4_rm as *const u64) as *mut c_void,
            (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void,
        ])
    };

    // Graph Body builder (M=1 self-loop OR M=8 verify with 8 logits + 5-layer DSpark capture!)
    let body = |m: usize, f_m1: CuFunction, rpt1: u32, use_fused: bool, f_m8: CuFunction, cap: bool| -> Result<(), String> {
        let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0; let mut prev_res: u64 = 0;
        for (li, lw) in layers.iter().enumerate() {
            ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [
                (&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&lw.attn_norm as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void,
                (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            if cap && let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                let mut slot_i = slot as i32;
                ctx.launch(f_copy_li, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [
                    (&d_x as *const u64) as *mut c_void, (&d_layer_inp as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut slot_i as *mut i32) as *mut c_void,
                ])?;
            }
            if m == 1 { launch_nv_m1(f_m1, rpt1, &lw.qkv, d_xq8, d_qkv)?; } else { launch_nv_m8(f_m8, &lw.qkv, d_xq8, d_qkv)?; }
            ctx.launch(f_gate_q8, (4, m as u32, 1), (128,1,1), 0, &mut [
                (&lw.gate_q80 as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta, mut stride_i, mut causal_i) =
                (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta, QKV_DIM as i32, 1i32);
            ctx.launch(f_rope_kv, (20, m as u32, 1), (256,1,1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void,
            ])?;
            ctx.launch(f_attn_sp, (N_HEADS as u32, 8, m as u32), (32,1,1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void,
                (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_attn_mg, (N_HEADS as u32, m as u32, 1), (32,1,1), 0, &mut [
                (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            if m == 1 { launch_nv_m1(f_m1, rpt1, &lw.ao, d_ao_q8, d_ao)?; } else { launch_nv_m8(f_m8, &lw.ao, d_ao_q8, d_ao)?; }
            ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [
                (&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void,
                (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
                (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            if m == 1 && use_fused {
                ctx.launch(f_fused_ffn, ((FFN / 32) as u32, 1, 1), (256,1,1), 0, &mut [
                    (&lw.fg.fp4_rm as *const u64) as *mut c_void, (&lw.fg.e4_rm as *const u64) as *mut c_void, (&lw.fg.g_w as *const f32) as *mut c_void,
                    (&lw.fu.fp4_rm as *const u64) as *mut c_void, (&lw.fu.e4_rm as *const u64) as *mut c_void, (&lw.fu.g_w as *const f32) as *mut c_void,
                    (&d_xq8 as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                if m == 1 { launch_nv_m1(f_m1, rpt1, &lw.fg, d_xq8, d_fg)?; launch_nv_m1(f_m1, rpt1, &lw.fu, d_xq8, d_fu)?; }
                else { launch_nv_m8(f_m8, &lw.fg, d_xq8, d_fg)?; launch_nv_m8(f_m8, &lw.fu, d_xq8, d_fu)?; }
                ctx.launch(f_geglu_p, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128,1,1), 0, &mut [
                    (&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void,
                    (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            }
            if m == 1 { launch_nv_m1(f_m1, rpt1, &lw.fd, d_fq8, d_fd)?; } else { launch_nv_m8(f_m8, &lw.fd, d_fq8, d_fd)?; }
            prev_res = d_fd;
        }
        ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [
            (&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
            (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
            (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
        ])?;
        if m == 1 { launch_nv_m1(f_m1, rpt1, &embd_nv, d_xq8, d_logits)?; } else { launch_nv_m8(f_m8, &embd_nv, d_xq8, d_logits)?; }
        let (mut v_i, mut np_i) = (VOCAB as i32, 256i32);
        ctx.launch(f_arg1, (256, m as u32, 1), (256,1,1), 0, &mut [
            (&d_logits as *const u64) as *mut c_void, (&d_pv as *const u64) as *mut c_void,
            (&d_pi as *const u64) as *mut c_void, (&mut v_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_arg2, (m as u32, 1, 1), (32,1,1), 0, &mut [
            (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void,
            (&d_out_tok as *const u64) as *mut c_void, (&mut np_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])
    };

    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    println!("\n=== 1. REAL M=1 CUDA-Graph Self-Loop tg128 (vs live Q4_K_M prod = 7.577 ms/tok | 131.98 t/s, llama-bench = 168.66 t/s) ===");
    let mut best_g1: Option<(spark_cuda::cuda::CuGraphExec, &str, f64)> = None;
    for (lbl, fm1, rpt, fused) in [
        ("nv_m1_r2 (unfused)",     f_m1_r2,   2u32, false),
        ("nv_m1_r4 (unfused)",     f_m1_r4,   4u32, false),
        ("nv_m1_r4_6op (unfused)", f_m1_r4_6, 4u32, false),
        ("nv_m1_r4 + fused_ffn",   f_m1_r4,   4u32, true),
    ] {
        clear_kv()?; embed(&[0])?;
        let g = ctx.capture_graph(|| {
            body(1, fm1, rpt, fused, f_m8_r4, false)?;
            let mut delta = 1i32; let mut hi = H as i32;
            ctx.launch(f_inc_pos, (1,1,1), (1,1,1), 0, &mut [(&d_pos as *const u64) as *mut c_void, (&mut delta as *mut i32) as *mut c_void])?;
            ctx.launch(f_embd_next, ((H as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
                (&embd_nv.fp4_rm as *const u64) as *mut c_void, (&embd_nv.e4_rm as *const u64) as *mut c_void,
                (&d_out_tok as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void,
                (&mut hi as *mut i32) as *mut c_void, (&embd_nv.g_w as *const f32) as *mut c_void,
            ])
        })?;
        clear_kv()?; embed(&[0])?; ctx.sync()?;
        for _ in 0..4 { ctx.launch_graph(g)?; }
        clear_kv()?; embed(&[0])?; ctx.sync()?;
        let n_tg = 128usize;
        ctx.record_event(ev_s)?;
        for _ in 0..n_tg { ctx.launch_graph(g)?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms_tg = ctx.elapsed_ms(ev_s, ev_e)? as f64;
        println!("  {:24}: {ms_tg:6.2} ms total | {:.3} ms/tok | {:6.2} t/s  ({:.2}x vs Q4_K_M prod!)",
                 lbl, ms_tg / n_tg as f64, n_tg as f64 / (ms_tg / 1000.0), 7.577 / (ms_tg / n_tg as f64));
        if best_g1.as_ref().is_none_or(|b| ms_tg < b.2) { best_g1 = Some((g, lbl, ms_tg)); }
    }
    let (g1_use, g1_lbl, _) = best_g1.unwrap();

    // Check BOS [0] first 32 greedy IDs vs Q4_K_M prod!
    clear_kv()?; embed(&[0])?;
    let mut bos_toks = Vec::with_capacity(32);
    for _ in 0..32 { ctx.launch_graph(g1_use)?; bos_toks.push(read_i32(&ctx, d_out_tok, 1)?[0]); }
    let prod_bos: [i32; 32] = [63842, 3445, 304, 37730, 198, 198, 54, 760, 259, 37796, 17232, 455, 373, 1013, 7105, 312, 2805, 27, 373, 1013, 6181, 259, 49987, 3445, 27, 373, 1633, 312, 4069, 275, 49987, 314];
    println!("  [BOS 32 IDs via {g1_lbl}]: {:?}", bos_toks);
    let tok_path = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| e.to_string())?;
    println!("  [BOS decoded Q4_K_M] : {:?}", tok_path.decode(&prod_bos.iter().map(|&x| x as u32).collect::<Vec<_>>(), true).unwrap_or_default());
    println!("  [BOS decoded NVFP4 ] : {:?}", tok_path.decode(&bos_toks.iter().map(|&x| x as u32).collect::<Vec<_>>(), true).unwrap_or_default());

    println!("\n=== 2. REAL M=8 CUDA-Graph Verify (8 logits + 5-layer DSpark capture | vs live Q4_K_M prod = 6.960 ms / 1149.4 tok/s eq) ===");
    for (lbl, fm8) in [("nv_m8_r4_lop3", f_m8_r4), ("nv_m8_r4_6op", f_m8_r4_6)] {
        clear_kv()?; embed(&[0,1,2,3,4,5,6,7])?;
        let g8 = ctx.capture_graph(|| body(8, f_m1_r4, 4, false, fm8, true))?;
        for _ in 0..5 { set_pos(0)?; ctx.launch_graph(g8)?; } ctx.sync()?;
        let nv = 50usize; ctx.record_event(ev_s)?;
        for _ in 0..nv { ctx.launch_graph(g8)?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms8 = ctx.elapsed_ms(ev_s, ev_e)? as f64 / nv as f64;
        println!("  {:16}: {ms8:.3} ms/step | {:7.1} tok/s eq  ({:.2}x vs Q4_K_M prod!)",
                 lbl, 8.0 / (ms8 / 1000.0), 6.960 / ms8);
    }

    // 3. REAL Prefill (pp256, pp512) WITH last-token NVFP4 lm_head + argmax!
    let prefill = |ids: &[i32], skip_n: usize| -> Result<i32, String> {
        let m = ids.len(); clear_kv()?;
        let ib: Vec<u8> = ids.iter().flat_map(|x| x.to_le_bytes()).collect();
        ctx.htod_async(d_p_ids, &ib)?;
        let (mut h_i, mut ffn_i, mut qdim_i, mut nh_i, mut m_i, mut eps, mut win_i) =
            (H as i32, FFN as i32, Q_DIM as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        ctx.launch(f_embd_nv, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [
            (&embd_nv.fp4_rm as *const u64) as *mut c_void, (&embd_nv.e4_rm as *const u64) as *mut c_void,
            (&d_p_ids as *const u64) as *mut c_void, (&d_p_x as *const u64) as *mut c_void,
            (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&embd_nv.g_w as *const f32) as *mut c_void,
        ])?;
        let launch_lin = |t: &NvTensor, dy: u64, is_q8: bool, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut ml) = (t.n_out as i32, t.k_in as i32, m as i32);
            if gz > 1 { let mut n4 = ((m * t.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            if is_q8 {
                let (f, nb) = if gz > 1 { (f_q8_n3_sk, 3) } else { (f_q8_n2, 2) };
                ctx.launch(f, ((t.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_q8(64, nb), &mut [
                    (&t.q8_mma_qs as *const u64) as *mut c_void, (&t.q8_mma_d as *const u64) as *mut c_void,
                    (&d_p_xq8 as *const u64) as *mut c_void, (&d_p_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void,
                ])
            } else {
                let (f, nb) = if gz > 1 { (f_k32_n2_sk, 2) } else if m == 256 { (f_k32_n3, 3) } else { (f_k32_n2, 2) };
                ctx.launch(f, ((t.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_q8(64, nb), &mut [
                    (&t.mma_qs as *const u64) as *mut c_void, (&t.mma_e4 as *const u64) as *mut c_void,
                    (&d_p_xq8 as *const u64) as *mut c_void, (&d_p_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void,
                ])
            }
        };
        let mut prev_res: u64 = 0; let null_u64: u64 = 0;
        for (li, lw) in layers.iter().enumerate() {
            let is_q8 = skip_n > 0 && (li < skip_n || li >= N_LAYERS - skip_n);
            ctx.launch(f_norm_soa, (m as u32,1,1), (256,1,1), 0, &mut [
                (&d_p_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void,
                (&d_p_norm as *const u64) as *mut c_void, (&d_p_xq8 as *const u64) as *mut c_void, (&d_p_xd8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            launch_lin(&lw.qkv, d_p_qkv, is_q8, 1)?;
            ctx.launch(f_gate_q8, (4, m as u32, 1), (128,1,1), 0, &mut [
                (&lw.gate_q80 as *const u64) as *mut c_void, (&d_p_norm as *const u64) as *mut c_void,
                (&d_p_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            ctx.launch(f_rope_kv, (20, m as u32, 1), (256,1,1), 0, &mut [
                (&d_p_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void,
                (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void,
            ])?;
            ctx.launch(f_attn_pp, (4, m as u32, 1), (128,1,1), 0, &mut [
                (&d_p_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void,
                (&d_p_gate as *const u64) as *mut c_void, (&d_p_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_aos_soa, (((m*(Q_DIM/32)) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
                (&d_p_ao_q8 as *const u64) as *mut c_void, (&d_p_xq8 as *const u64) as *mut c_void, (&d_p_xd8 as *const u64) as *mut c_void,
                (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            launch_lin(&lw.ao, d_p_ao, is_q8, 4)?;
            ctx.launch(f_norm_soa, (m as u32,1,1), (256,1,1), 0, &mut [
                (&d_p_x as *const u64) as *mut c_void, (&d_p_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void,
                (&null_u64 as *const u64) as *mut c_void, (&d_p_xq8 as *const u64) as *mut c_void, (&d_p_xd8 as *const u64) as *mut c_void,
                (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            launch_lin(&lw.fg, d_p_fg, is_q8, 1)?;
            launch_lin(&lw.fu, d_p_fu, is_q8, 1)?;
            ctx.launch(f_geglu_soa, (((m*(FFN/32)) as u32).div_ceil(8),1,1), (256,1,1), 0, &mut [
                (&d_p_fg as *const u64) as *mut c_void, (&d_p_fu as *const u64) as *mut c_void,
                (&d_p_xq8 as *const u64) as *mut c_void, (&d_p_xd8 as *const u64) as *mut c_void,
                (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            launch_lin(&lw.fd, d_p_fd, is_q8, 4)?;
            prev_res = d_p_fd;
        }
        // Last-token lm_head + argmax (real chat prefill!)
        let last_x = d_p_x + ((m - 1) * H * 4) as u64;
        let last_res = prev_res + ((m - 1) * H * 4) as u64;
        let mut one_i = 1i32; let (mut v_i, mut np_i) = (VOCAB as i32, 256i32);
        ctx.launch(f_res_q81, (1,1,1), (256,1,1), 0, &mut [
            (&last_x as *const u64) as *mut c_void, (&last_res as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void,
            (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
            (&mut one_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
        ])?;
        launch_nv_m1(f_m1_r4, 4, &embd_nv, d_xq8, d_logits)?;
        ctx.launch(f_arg1, (256,1,1), (256,1,1), 0, &mut [
            (&d_logits as *const u64) as *mut c_void, (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void,
            (&mut v_i as *mut i32) as *mut c_void, (&mut one_i as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_arg2, (1,1,1), (32,1,1), 0, &mut [
            (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void,
            (&mut np_i as *mut i32) as *mut c_void, (&mut one_i as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        Ok(read_i32(&ctx, d_out_tok, 1)?[0])
    };

    println!("\n=== 3. REAL Prefill (WITH last-token lm_head + argmax! | vs Q4_K_M prod pp256 ~75ms excl. lm_head) ===");
    for pp in [256usize, 512] {
        let mut ids = Vec::with_capacity(pp);
        for i in 0..pp { ids.push((i as i32 * 37 + 123) % 30000); }
        for (lbl, sk) in [("NVFP4 W4x8 k32_k10 (all 180)", 0usize), ("NVFP4 W4x8 k32_k10 skip 4+4", 4usize)] {
            for _ in 0..2 { let _ = prefill(&ids, sk)?; }
            ctx.record_event(ev_s)?;
            for _ in 0..10 { let _ = prefill(&ids, sk)?; }
            ctx.record_event(ev_e)?; ctx.sync()?;
            let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
            println!("  pp{pp} {lbl:28}: {ms:6.2} ms | {:8.1} t/s", pp as f64 * 1000.0 / ms);
        }
    }

    // 4. REAL END-TO-END GENERATION (prefill prompt -> generate 64 tokens via M=1 CUDA Graph!)
    println!("\n=== 4. REAL END-TO-END GENERATION (Chinese + English + Rust Code, 64 tok greedy via M=1 NVFP4 Graph) ===");
    let prompts = [
        ("ZH_TECH", "用简洁中文解释：为什么 NVIDIA SM89 消费级显卡可以用 INT8 Tensor Core 加速 NVFP4？"),
        ("RUST_CODE", "Write a short Rust function `fn fast_gcd(mut a: u64, mut b: u64) -> u64` and explain it in one sentence:\n```rust\n"),
        ("EN_REASON", "Question: A farmer has 17 sheep. All but 9 run away. How many sheep are left? Answer concisely:"),
    ];
    for (tag, ptxt) in prompts {
        let enc = tok_path.encode(ptxt, true).map_err(|e| e.to_string())?;
        let pids: Vec<i32> = enc.get_ids().iter().map(|&x| x as i32).collect();
        clear_kv()?;
        let t_all = Instant::now();
        // Feed prompt tokens (arbitrary length) cleanly using M=1 CUDA Graph self-loop -> exact real chat!
        let mut last = 0i32;
        for (i, &tid) in pids.iter().enumerate() {
            set_pos(i as i32)?;
            embed(&[tid])?;
            ctx.launch_graph(g1_use)?;
            last = read_i32(&ctx, d_out_tok, 1)?[0];
        }
        let t_gen = Instant::now();
        let mut out_ids = vec![last];
        for _ in 0..63 {
            ctx.launch_graph(g1_use)?;
            let nt = read_i32(&ctx, d_out_tok, 1)?[0];
            out_ids.push(nt);
            if nt == 1 { break; }
        }
        let gen_ms = t_gen.elapsed().as_secs_f64() * 1000.0;
        let gen_u32: Vec<u32> = out_ids.iter().map(|&x| x as u32).collect();
        let text = tok_path.decode(&gen_u32, true).unwrap_or_default();
        println!("  [{tag}] prompt={} tok | gen={} tok | decode={:.1} ms ({:.1} t/s) | total={:.1} ms",
                 pids.len(), out_ids.len(), gen_ms, (out_ids.len() - 1).max(1) as f64 / (gen_ms / 1000.0), t_all.elapsed().as_secs_f64() * 1000.0);
        println!("    => {}", text.replace('\n', "\\n"));
    }
    Ok(())
}
