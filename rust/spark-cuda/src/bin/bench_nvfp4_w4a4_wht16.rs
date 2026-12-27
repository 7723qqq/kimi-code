use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gguf::GgufFile;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, Q_DIM, SLIDING_WINDOW, VOCAB,
};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const W4A4_WHT_CU: &str = r#"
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
__device__ __forceinline__ float fast_exp2f(float x) {
    float r; asm("ex2.approx.f32 %0, %1;" : "=f"(r) : "f"(x)); return r;
}

// Branchless exact RNE E2M1 quantizer (no -0!)
__device__ __forceinline__ uint32_t f32_to_e2m1_fast(float x, float inv_s) {
    float a = fabsf(x) * inv_s;
    uint32_t mag = (a >  0.25f) + (a >= 0.75f) + (a >  1.25f)
                 + (a >= 1.75f) + (a >  2.50f) + (a >= 3.50f) + (a > 5.00f);
    return mag | ((x < 0.0f && mag != 0u) ? 8u : 0u);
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
__device__ __forceinline__ void wht16_local(float v[16]) {
    #pragma unroll
    for (int len = 1; len < 16; len <<= 1) {
        #pragma unroll
        for (int i = 0; i < 16; i += len * 2) {
            #pragma unroll
            for (int j = 0; j < len; ++j) {
                float a = v[i + j], b = v[i + j + len];
                v[i + j] = a + b;
                v[i + j + len] = a - b;
            }
        }
    }
    #pragma unroll
    for (int i = 0; i < 16; ++i) v[i] *= 0.25f;
}
__device__ __forceinline__ float warp_wht16(float v, int lane16) {
    #pragma unroll
    for (int d = 1; d < 16; d <<= 1) {
        float o = __shfl_xor_sync(0xffffffffu, v, d);
        v = (lane16 & d) ? (o - v) : (v + o);
    }
    return v * 0.25f;
}
__device__ __forceinline__ void quant_32_warp_fast(
    float v, float gs, float inv_gs, int use_ceil, uint4& out_fp4, uint16_t& out_e2, int lane
) {
    float am = fabsf(v);
    #pragma unroll
    for (int d = 8; d > 0; d >>= 1) am = fmaxf(am, __shfl_xor_sync(0xffffffffu, am, d));
    uint8_t e = 0; float inv_s = 0.0f;
    if (am > 0.0f && gs > 0.0f) {
        e = f32_to_e4m3((am * (1.0f / 6.0f)) * inv_gs);
        float sc = e4m3_to_f32(e) * gs;
        if (use_ceil && sc < am * (1.0f / 6.0f) && e < 0x7Eu) { e = (uint8_t)(e + 1); sc = e4m3_to_f32(e) * gs; }
        inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    }
    uint32_t nib = f32_to_e2m1_fast(v, inv_s);
    uint32_t byte = nib | (__shfl_down_sync(0xffffffffu, nib, 1) << 4);
    int b0 = lane & ~7;
    uint32_t pk = (__shfl_sync(0xffffffffu, byte, b0 + 0) & 0xFFu)
                | ((__shfl_sync(0xffffffffu, byte, b0 + 2) & 0xFFu) << 8)
                | ((__shfl_sync(0xffffffffu, byte, b0 + 4) & 0xFFu) << 16)
                | ((__shfl_sync(0xffffffffu, byte, b0 + 6) & 0xFFu) << 24);
    out_fp4 = make_uint4(
        __shfl_sync(0xffffffffu, pk, 0),  __shfl_sync(0xffffffffu, pk, 8),
        __shfl_sync(0xffffffffu, pk, 16), __shfl_sync(0xffffffffu, pk, 24));
    out_e2 = (uint16_t)(__shfl_sync(0xffffffffu, (uint32_t)e, 0) | (__shfl_sync(0xffffffffu, (uint32_t)e, 16) << 8));
}

// -------------------------------------------------------------------------
// Silicon MMA peak probes (k16.s8, k32.s8, k32.u4, k64.u4)
// -------------------------------------------------------------------------
__device__ __forceinline__ void mma_k16_s8_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%7,%8,%9,%10};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(b0),"r"(c0),"r"(c1),"r"(c2),"r"(c3));
}
__device__ __forceinline__ void mma_k16_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0) {
    mma_k16_s8_acc(d0,d1,d2,d3,a0,a1,b0,0,0,0,0);
}
__device__ __forceinline__ void mma_k32_s8_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%10,%11,%12,%13};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(c0),"r"(c1),"r"(c2),"r"(c3));
}
__device__ __forceinline__ void mma_k32_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1) {
    mma_k32_s8_acc(d0,d1,d2,d3,a0,a1,a2,a3,b0,b1,0,0,0,0);
}
__device__ __forceinline__ void mma_k32_u4_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.u4.u4.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%7,%8,%9,%10};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(b0),"r"(c0),"r"(c1),"r"(c2),"r"(c3));
}
__device__ __forceinline__ void mma_k64_u4_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k64.row.col.s32.u4.u4.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%10,%11,%12,%13};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(c0),"r"(c1),"r"(c2),"r"(c3));
}

extern "C" __global__ __launch_bounds__(256) void peak_k16_s8(int* out, int iters) {
    uint32_t a0=threadIdx.x*0x01010101u, a1=a0^0x13131313u, b0=a0^0x07070707u;
    int d0=0,d1=0,d2=0,d3=0,e0=0,e1=0,e2=0,e3=0;
    for (int i=0;i<iters;++i) { mma_k16_s8_acc(d0,d1,d2,d3,a0,a1,b0,d0,d1,d2,d3); mma_k16_s8_acc(e0,e1,e2,e3,a1,a0,b0,e0,e1,e2,e3); }
    if (!threadIdx.x && !blockIdx.x) out[0]=d0+d1+d2+d3+e0+e1+e2+e3;
}
extern "C" __global__ __launch_bounds__(256) void peak_k32_s8(int* out, int iters) {
    uint32_t a0=threadIdx.x*0x01010101u, a1=a0^0x13131313u, a2=a0^0x25252525u, a3=a0^0x37373737u, b0=a0^0x07070707u, b1=a0^0x11111111u;
    int d0=0,d1=0,d2=0,d3=0,e0=0,e1=0,e2=0,e3=0;
    for (int i=0;i<iters;++i) { mma_k32_s8_acc(d0,d1,d2,d3,a0,a1,a2,a3,b0,b1,d0,d1,d2,d3); mma_k32_s8_acc(e0,e1,e2,e3,a2,a3,a0,a1,b1,b0,e0,e1,e2,e3); }
    if (!threadIdx.x && !blockIdx.x) out[0]=d0+d1+d2+d3+e0+e1+e2+e3;
}
extern "C" __global__ __launch_bounds__(256) void peak_k32_u4(int* out, int iters) {
    uint32_t a0=threadIdx.x*0x11111111u, a1=a0^0x33333333u, b0=a0^0x22222222u;
    int d0=0,d1=0,d2=0,d3=0,e0=0,e1=0,e2=0,e3=0;
    for (int i=0;i<iters;++i) { mma_k32_u4_acc(d0,d1,d2,d3,a0,a1,b0,d0,d1,d2,d3); mma_k32_u4_acc(e0,e1,e2,e3,a1,a0,b0,e0,e1,e2,e3); }
    if (!threadIdx.x && !blockIdx.x) out[0]=d0+d1+d2+d3+e0+e1+e2+e3;
}
extern "C" __global__ __launch_bounds__(256) void peak_k64_u4(int* out, int iters) {
    uint32_t a0=threadIdx.x*0x11111111u, a1=a0^0x33333333u, a2=a0^0x55555555u, a3=a0^0x77777777u, b0=a0^0x22222222u, b1=a0^0x44444444u;
    int d0=0,d1=0,d2=0,d3=0,e0=0,e1=0,e2=0,e3=0;
    for (int i=0;i<iters;++i) { mma_k64_u4_acc(d0,d1,d2,d3,a0,a1,a2,a3,b0,b1,d0,d1,d2,d3); mma_k64_u4_acc(e0,e1,e2,e3,a2,a3,a0,a1,b1,b0,e0,e1,e2,e3); }
    if (!threadIdx.x && !blockIdx.x) out[0]=d0+d1+d2+d3+e0+e1+e2+e3;
}

// -------------------------------------------------------------------------
// Offline Q8_0 -> NVFP4 (with optional WHT-16!)
// -------------------------------------------------------------------------
extern "C" __global__ void amax_q80_opt(const uint8_t* __restrict__ W_q80, float* __restrict__ out, int N, int K, int use_wht) {
    int nb32 = K >> 5, nb16 = K >> 4;
    size_t total = (size_t)N * nb16;
    size_t tid = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    float am = 0.0f;
    for (size_t idx = tid; idx < total; idx += (size_t)gridDim.x * blockDim.x) {
        int r = (int)(idx / nb16), b16 = (int)(idx - (size_t)r * nb16);
        const uint8_t* bp = W_q80 + ((size_t)r * nb32 + (b16 >> 1)) * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2 + (b16 & 1) * 16);
        float v[16];
        #pragma unroll
        for (int l = 0; l < 16; ++l) v[l] = (float)qs[l] * d;
        if (use_wht) wht16_local(v);
        #pragma unroll
        for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    }
    am = warp_max(am); __shared__ float sm[8]; int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) atomicMax((int*)out, __float_as_int(v)); }
}
extern "C" __global__ void q80_to_nvfp4_rm_opt(const uint8_t* __restrict__ W_q80, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_e4, int N, int K, float g_scale, int use_ceil, int use_wht) {
    int nb32 = K >> 5, nb16 = K >> 4;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)N * nb16) return;
    int r = (int)(idx / nb16), b16 = (int)(idx - (size_t)r * nb16);
    const uint8_t* bp = W_q80 + ((size_t)r * nb32 + (b16 >> 1)) * 34;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    const int8_t* qs = (const int8_t*)(bp + 2 + (b16 & 1) * 16);
    float v[16];
    #pragma unroll
    for (int l = 0; l < 16; ++l) v[l] = (float)qs[l] * d;
    if (use_wht) wht16_local(v);
    float am = 0.0f;
    #pragma unroll
    for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    if (am <= 0.0f || g_scale <= 0.0f) { W_e4[idx] = 0; for (int i = 0; i < 8; ++i) W_fp4[idx*8+i] = 0; return; }
    uint8_t e = f32_to_e4m3((am / 6.0f) / g_scale);
    float sc = e4m3_to_f32(e) * g_scale;
    if (use_ceil && sc < am / 6.0f && e < 0x7Eu) { e = (uint8_t)(e + 1); sc = e4m3_to_f32(e) * g_scale; }
    W_e4[idx] = e; float inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = (uint8_t)(f32_to_e2m1_fast(v[2*i], inv_s) | (f32_to_e2m1_fast(v[2*i+1], inv_s) << 4));
}
extern "C" __global__ void pack_nvfp4_to_mma(const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4, uint4* __restrict__ W_qs, uint32_t* __restrict__ W_e4t, int N, int K) {
    int n_tiles = N >> 4, n_pairs = K >> 6, nb16 = K >> 4;
    int idx = blockIdx.x * blockDim.x + threadIdx.x; if (idx >= n_tiles * n_pairs * 32) return;
    int lane = idx & 31, tp = idx >> 5, pair = tp % n_pairs, tile = tp / n_pairs;
    int gid = lane >> 2, t = lane & 3, r0 = tile * 16 + gid, r1 = r0 + 8;
    auto rd_nib4 = [&](int r, int k_base) -> uint16_t { const uint8_t* p = W_fp4 + ((size_t)r * (K >> 1) + (k_base >> 1)); return (uint16_t)p[0] | ((uint16_t)p[1] << 8); };
    int k0 = pair * 64 + t * 4;
    W_qs[idx] = make_uint4(
        (uint32_t)rd_nib4(r0, k0)      | ((uint32_t)rd_nib4(r1, k0) << 16),
        (uint32_t)rd_nib4(r0, k0 + 16) | ((uint32_t)rd_nib4(r1, k0 + 16) << 16),
        (uint32_t)rd_nib4(r0, k0 + 32) | ((uint32_t)rd_nib4(r1, k0 + 32) << 16),
        (uint32_t)rd_nib4(r0, k0 + 48) | ((uint32_t)rd_nib4(r1, k0 + 48) << 16));
    if (lane < 16) { int row = tile * 16 + lane, b16 = pair * 4; const uint8_t* ep = W_e4 + (size_t)row * nb16 + b16;
        W_e4t[tp * 16 + lane] = (uint32_t)ep[0] | ((uint32_t)ep[1] << 8) | ((uint32_t)ep[2] << 16) | ((uint32_t)ep[3] << 24); }
}
extern "C" __global__ void pack_q80_to_mma(const uint8_t* __restrict__ W_q80, uint4* __restrict__ W_qs, uint16_t* __restrict__ W_d, int N, int K) {
    int n_tiles = N >> 4, nb = K >> 5, idx = blockIdx.x * blockDim.x + threadIdx.x; if (idx >= n_tiles * nb * 32) return;
    int lane = idx & 31, tb = idx >> 5, b = tb % nb, tile = tb / nb, gid = lane >> 2, t = lane & 3;
    int r0 = tile * 16 + gid, r1 = r0 + 8;
    const uint8_t* p0 = W_q80 + ((size_t)r0 * nb + b) * 34; const uint8_t* p1 = W_q80 + ((size_t)r1 * nb + b) * 34;
    auto rd_u32 = [](const uint8_t* p) -> uint32_t { return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24); };
    W_qs[idx] = make_uint4(rd_u32(p0 + 2 + t * 4), rd_u32(p1 + 2 + t * 4), rd_u32(p0 + 18 + t * 4), rd_u32(p1 + 18 + t * 4));
    if (lane < 16) { const uint8_t* p = W_q80 + ((size_t)(tile * 16 + lane) * nb + b) * 34; W_d[tb * 16 + lane] = (uint16_t)p[0] | ((uint16_t)p[1] << 8); }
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
extern "C" __global__ void zero_f32_u4(float4* __restrict__ p, int n4) { int i = blockIdx.x * blockDim.x + threadIdx.x; if (i < n4) p[i] = make_float4(0,0,0,0); }

// Fast dual-quantizer activation producers (with exact paired WHT-16!)
extern "C" __global__ __launch_bounds__(512) void nv_res_rmsnorm_nvfp4_fast(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, float eps, int use_ceil, int use_wht
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * K;
    const float* rr = res ? (res + (size_t)m * K) : nullptr;
    __shared__ float sm[16];
    float reg[5]; float ss = 0.0f;
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int i = ((wid + k * 16) << 5) + lane;
        float v = xr[i]; if (rr) { v += rr[i]; xr[i] = v; }
        reg[k] = v; ss = fmaf(v, v, ss);
    }
    ss = warp_sum(ss); if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 16) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v * (1.0f / 2560.0f) + eps); }
    __syncthreads(); float rs = sm[0]; float am = 0.0f;
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int i = ((wid + k * 16) << 5) + lane;
        float v = reg[k] * rs * __ldg(&w[i]);
        if (y_f32) y_f32[(size_t)m * 2560 + i] = v;
        if (use_wht) v = warp_wht16(v, lane & 15);
        reg[k] = v; am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am); if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 16) ? sm[lane] : 0.0f; v = warp_max(v);
        if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; sm[1] = 1.0f / gs; X_gs[m] = gs; } }
    __syncthreads(); float gs = sm[0], inv_gs = sm[1];
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int b = wid + k * 16; uint4 pk; uint16_t e2;
        quant_32_warp_fast(reg[k], gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) { X_fp4[(size_t)m * 80 + b] = pk; X_e4x2[(size_t)b * M + m] = e2; }
    }
}
extern "C" __global__ __launch_bounds__(512) void nv_geglu_nvfp4_fast(
    const float* __restrict__ gate, const float* __restrict__ up,
    uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, int use_ceil, int use_wht
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5, nb32 = K >> 5;
    __shared__ float sm[16]; extern __shared__ float sm_v[];
    float am = 0.0f;
    for (int i = tid; i < K; i += 512) {
        float g = __ldg(&gate[(size_t)m * K + i]), u = __ldg(&up[(size_t)m * K + i]);
        float v = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
        if (use_wht) v = warp_wht16(v, lane & 15);
        sm_v[i] = v; am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am); if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 16) ? sm[lane] : 0.0f; v = warp_max(v);
        if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; sm[1] = 1.0f / gs; X_gs[m] = gs; } }
    __syncthreads(); float gs = sm[0], inv_gs = sm[1];
    for (int b = wid; b < nb32; b += 16) {
        uint4 pk; uint16_t e2; quant_32_warp_fast(sm_v[(b << 5) + lane], gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) { X_fp4[(size_t)m * nb32 + b] = pk; X_e4x2[(size_t)b * M + m] = e2; }
    }
}
extern "C" __global__ __launch_bounds__(256) void nv_attn_smem_8w_f32(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate, float* __restrict__ ao_f32, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, m = blockIdx.y; if (m >= M) return;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31, kvh = qh >> 2;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0, end_p = pos_q + 1;
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2,q1=qa.y*scale_log2,q2=qa.z*scale_log2,q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2,q5=qb.y*scale_log2,q6=qb.z*scale_log2,q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    for (int p = start_p + wid; p < end_p; p += 8) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * 1024 + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * 1024 + kvh_off));
        float x0=fp16_to_f32((uint16_t)kv.x),x1=fp16_to_f32((uint16_t)(kv.x>>16));
        float x2=fp16_to_f32((uint16_t)kv.y),x3=fp16_to_f32((uint16_t)(kv.y>>16));
        float x4=fp16_to_f32((uint16_t)kv.z),x5=fp16_to_f32((uint16_t)(kv.z>>16));
        float x6=fp16_to_f32((uint16_t)kv.w),x7=fp16_to_f32((uint16_t)(kv.w>>16));
        float d = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, d), al = fast_exp2f(m_run - mn), w0 = fast_exp2f(d - mn);
        l_run = fmaf(l_run, al, w0);
        a0=fmaf(a0,al,w0*fp16_to_f32((uint16_t)vv.x)); a1=fmaf(a1,al,w0*fp16_to_f32((uint16_t)(vv.x>>16)));
        a2=fmaf(a2,al,w0*fp16_to_f32((uint16_t)vv.y)); a3=fmaf(a3,al,w0*fp16_to_f32((uint16_t)(vv.y>>16)));
        a4=fmaf(a4,al,w0*fp16_to_f32((uint16_t)vv.z)); a5=fmaf(a5,al,w0*fp16_to_f32((uint16_t)(vv.z>>16)));
        a6=fmaf(a6,al,w0*fp16_to_f32((uint16_t)vv.w)); a7=fmaf(a7,al,w0*fp16_to_f32((uint16_t)(vv.w>>16)));
        m_run = mn;
    }
    __shared__ float sm_m[8]; __shared__ float sm_l[8]; __shared__ float4 sm_a[8][64];
    if (lane == 0) { sm_m[wid] = m_run; sm_l[wid] = l_run; }
    sm_a[wid][lane*2+0] = make_float4(a0,a1,a2,a3); sm_a[wid][lane*2+1] = make_float4(a4,a5,a6,a7);
    __syncthreads();
    if (wid == 0) {
        float mm = -1e30f;
        #pragma unroll
        for (int s = 0; s < 8; ++s) if (sm_l[s] > 0.0f) mm = fmaxf(mm, sm_m[s]);
        float lt = 0.0f, c0=0,c1=0,c2=0,c3=0,c4=0,c5=0,c6=0,c7=0;
        #pragma unroll
        for (int s = 0; s < 8; ++s) {
            float ls = sm_l[s];
            if (ls > 0.0f) {
                float w = fast_exp2f(sm_m[s] - mm); lt = fmaf(w, ls, lt);
                float4 p0 = sm_a[s][lane*2+0], p1 = sm_a[s][lane*2+1];
                c0=fmaf(w,p0.x,c0); c1=fmaf(w,p0.y,c1); c2=fmaf(w,p0.z,c2); c3=fmaf(w,p0.w,c3);
                c4=fmaf(w,p1.x,c4); c5=fmaf(w,p1.y,c5); c6=fmaf(w,p1.z,c6); c7=fmaf(w,p1.w,c7);
            }
        }
        float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(lt, 1e-30f);
        float4* dst = (float4*)(ao_f32 + (size_t)m * 4096 + qh * 256 + lane * 8);
        dst[0] = make_float4(c0*inv_l, c1*inv_l, c2*inv_l, c3*inv_l);
        dst[1] = make_float4(c4*inv_l, c5*inv_l, c6*inv_l, c7*inv_l);
    }
}
extern "C" __global__ __launch_bounds__(512) void nv_f32_to_nvfp4_soa_fast(
    const float* __restrict__ X, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, int use_ceil, int use_wht
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5, nb32 = K >> 5;
    const float* xp = X + (size_t)m * K;
    __shared__ float sm[16];
    float am = 0.0f;
    for (int b = wid; b < nb32; b += 16) {
        float v = __ldg(&xp[(b << 5) + lane]);
        if (use_wht) v = warp_wht16(v, lane & 15);
        am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am); if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 16) ? sm[lane] : 0.0f; v = warp_max(v);
        if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; sm[1] = 1.0f / gs; X_gs[m] = gs; } }
    __syncthreads(); float gs = sm[0], inv_gs = sm[1];
    for (int b = wid; b < nb32; b += 16) {
        float v = __ldg(&xp[(b << 5) + lane]);
        if (use_wht) v = warp_wht16(v, lane & 15);
        uint4 pk; uint16_t e2; quant_32_warp_fast(v, gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) { X_fp4[(size_t)m * nb32 + b] = pk; X_e4x2[(size_t)b * M + m] = e2; }
    }
}

// W4xA4 K=16 exact / K=32 k10 / K=64 k10 kernels (NT=1 64x128)
template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void w4a4_k16_impl(const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t, const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs, float* __restrict__ Y, int N, int K, int M, float g_w) {
    constexpr int BK_BLKS=4, ROW_U4=8, NTHR=WN*WM*32, MT=(BM/8)/WM;
    const int nb=K>>5, n_pairs=K>>6, ts=nb/BK_BLKS, spz=SPLIT_K?(ts/gridDim.z):ts, st0=SPLIT_K?(blockIdx.z*spz):0, st1=SPLIT_K?(st0+spz):ts;
    const int n0=blockIdx.x*BN, m0=blockIdx.y*BM, tid=threadIdx.x, wid=tid>>5, lane=tid&31;
    const int wy=wid/WN, wx=wid%WN, gid=lane>>2, t=lane&3, col0=t*2, col1=col0+1, tile=(n0>>4)+wx;
    extern __shared__ __align__(16) uint8_t dyn[]; uint4* smX4=(uint4*)dyn; uint32_t* smX=(uint32_t*)smX4; float* smXs=(float*)(smX4+2*BM*ROW_U4);
    auto xc=[&](int r,int c4)->int{return c4^(r&7);};
    auto ld=[&](int st,int buf){ int b0=st*BK_BLKS; for(int idx=tid;idx<BM*BK_BLKS;idx+=NTHR){ int bk=idx&3,rm=idx>>2;
        uint4 fv=__ldg(&X_fp4[(size_t)(m0+rm)*nb+b0+bk]); float sl,sh; e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)(b0+bk)*M+m0+rm]),sl,sh);
        smXs[(buf*8+bk*2+0)*BM+rm]=sl; smXs[(buf*8+bk*2+1)*BM+rm]=sh; uint4 q0,q1; decode_u4_to_s8_6op(fv,q0,q1);
        smX4[(buf*BM+rm)*ROW_U4+xc(rm,bk*2+0)]=q0; smX4[(buf*BM+rm)*ROW_U4+xc(rm,bk*2+1)]=q1; } };
    float acc[MT][4]={}; ld(st0,0); __syncthreads();
    for(int st=st0;st<st1;++st){ int cur=(st-st0)&1; if(st+1<st1) ld(st+1,cur^1); int p0=st*2;
        uint4 wp0=__ldg(&W_qs[((size_t)tile*n_pairs+p0+0)*32+lane]), wp1=__ldg(&W_qs[((size_t)tile*n_pairs+p0+1)*32+lane]);
        uint32_t e0a=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+0)*16+gid]), e1a=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+0)*16+gid+8]);
        uint32_t e0b=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+1)*16+gid]), e1b=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+1)*16+gid+8]);
        #pragma unroll
        for(int bk=0;bk<4;++bk){ uint32_t wl=(bk==0)?wp0.x:(bk==1?wp0.z:(bk==2?wp1.x:wp1.z)), wh=(bk==0)?wp0.y:(bk==1?wp0.w:(bk==2?wp1.y:wp1.w));
            uint16_t s0p=(uint16_t)((bk&1)?((bk<2?e0a:e0b)>>16):((bk<2?e0a:e0b)&0xFFFFu)), s1p=(uint16_t)((bk&1)?((bk<2?e1a:e1b)>>16):((bk<2?e1a:e1b)&0xFFFFu));
            uint32_t al0=fp4x4_to_s8x4_6op(wl&0xFFFFu), al1=fp4x4_to_s8x4_6op(wl>>16), ah0=fp4x4_to_s8x4_6op(wh&0xFFFFu), ah1=fp4x4_to_s8x4_6op(wh>>16);
            float w0l,w0h,w1l,w1h; e4m3x2_to_f32x2(s0p,w0l,w0h); e4m3x2_to_f32x2(s1p,w1l,w1h); int dl[MT][4],dh[MT][4];
            #pragma unroll
            for(int mi=0;mi<MT;++mi){ int mr=wy*(MT*8)+mi*8+gid; const uint32_t* rp=&smX[(cur*BM+mr)*32];
                mma_k16_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3],al0,al1,rp[xc(mr,bk*2)*4+t]);
                mma_k16_s8(dh[mi][0],dh[mi][1],dh[mi][2],dh[mi][3],ah0,ah1,rp[xc(mr,bk*2+1)*4+t]); }
            #pragma unroll
            for(int mi=0;mi<MT;++mi){ int mb=wy*(MT*8)+mi*8;
                float xl0=smXs[(cur*8+bk*2+0)*BM+mb+col0],xl1=smXs[(cur*8+bk*2+0)*BM+mb+col1],xh0=smXs[(cur*8+bk*2+1)*BM+mb+col0],xh1=smXs[(cur*8+bk*2+1)*BM+mb+col1];
                acc[mi][0]=fmaf(w0l*xl0,(float)dl[mi][0],fmaf(w0h*xh0,(float)dh[mi][0],acc[mi][0]));
                acc[mi][1]=fmaf(w0l*xl1,(float)dl[mi][1],fmaf(w0h*xh1,(float)dh[mi][1],acc[mi][1]));
                acc[mi][2]=fmaf(w1l*xl0,(float)dl[mi][2],fmaf(w1h*xh0,(float)dh[mi][2],acc[mi][2]));
                acc[mi][3]=fmaf(w1l*xl1,(float)dl[mi][3],fmaf(w1h*xh1,(float)dh[mi][3],acc[mi][3])); }
        }
        if(st+1<st1) __syncthreads();
    }
    int r0=n0+wx*16+gid,r1=r0+8; float gw=0.25f*g_w;
    #pragma unroll
    for(int mi=0;mi<MT;++mi){ int mc0=m0+wy*(MT*8)+mi*8+col0,mc1=mc0+1; float e0=gw*__ldg(&X_gs[mc0]),e1=gw*__ldg(&X_gs[mc1]);
        if constexpr(SPLIT_K){ atomicAdd(&Y[(size_t)mc0*N+r0],acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1],acc[mi][2]*e0); atomicAdd(&Y[(size_t)mc1*N+r0],acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1],acc[mi][3]*e1); }
        else { Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0; Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1; }
    }
}
template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void w4a4_k64_impl(const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t, const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs, float* __restrict__ Y, int N, int K, int M, float g_w) {
    constexpr int BK_BLKS=4, ROW_U4=8, NTHR=WN*WM*32, MT=(BM/8)/WM;
    const int nb=K>>5, n_pairs=K>>6, ts=nb/BK_BLKS, spz=SPLIT_K?(ts/gridDim.z):ts, st0=SPLIT_K?(blockIdx.z*spz):0, st1=SPLIT_K?(st0+spz):ts;
    const int n0=blockIdx.x*BN, m0=blockIdx.y*BM, tid=threadIdx.x, wid=tid>>5, lane=tid&31;
    const int wy=wid/WN, wx=wid%WN, gid=lane>>2, t=lane&3, col0=t*2, col1=col0+1, tile=(n0>>4)+wx;
    extern __shared__ __align__(16) uint8_t dyn[]; uint4* smX4=(uint4*)dyn; uint32_t* smX=(uint32_t*)smX4; float* smXms=(float*)(smX4+2*BM*ROW_U4);
    auto xc=[&](int r,int c4)->int{return c4^(r&7);};
    auto ld=[&](int st,int buf){ int b0=st*BK_BLKS; for(int idx=tid;idx<BM*2;idx+=NTHR){ int pr=idx&1,rm=idx>>1,ba=b0+pr*2,bb=ba+1;
        uint4 fv0=__ldg(&X_fp4[(size_t)(m0+rm)*nb+ba]), fv1=__ldg(&X_fp4[(size_t)(m0+rm)*nb+bb]);
        float s0l,s0h,s1l,s1h; e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)ba*M+m0+rm]),s0l,s0h); e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)bb*M+m0+rm]),s1l,s1h);
        float smax=fmaxf(fmaxf(s0l,s0h),fmaxf(s1l,s1h)); smXms[(buf*2+pr)*BM+rm]=smax; float inv=(smax>0.0f)?(10.0f/smax):0.0f;
        uint4 q0,q1,q2,q3; decode_u4_to_s8_k10(fv0,(uint32_t)__float2int_rn(s0l*inv),(uint32_t)__float2int_rn(s0h*inv),q0,q1);
        decode_u4_to_s8_k10(fv1,(uint32_t)__float2int_rn(s1l*inv),(uint32_t)__float2int_rn(s1h*inv),q2,q3);
        smX4[(buf*BM+rm)*ROW_U4+xc(rm,pr*4+0)]=q0; smX4[(buf*BM+rm)*ROW_U4+xc(rm,pr*4+1)]=q1;
        smX4[(buf*BM+rm)*ROW_U4+xc(rm,pr*4+2)]=q2; smX4[(buf*BM+rm)*ROW_U4+xc(rm,pr*4+3)]=q3; } };
    float acc[MT][4]={}; ld(st0,0); __syncthreads();
    for(int st=st0;st<st1;++st){ int cur=(st-st0)&1; if(st+1<st1) ld(st+1,cur^1); int p0=st*2;
        uint4 wp0=__ldg(&W_qs[((size_t)tile*n_pairs+p0+0)*32+lane]), wp1=__ldg(&W_qs[((size_t)tile*n_pairs+p0+1)*32+lane]);
        uint32_t e0a=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+0)*16+gid]), e1a=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+0)*16+gid+8]);
        uint32_t e0b=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+1)*16+gid]), e1b=__ldg(&W_e4t[((size_t)tile*n_pairs+p0+1)*16+gid+8]);
        #pragma unroll
        for(int pr=0;pr<2;++pr){ uint4 wp=pr?wp1:wp0; uint32_t ea=pr?e0b:e0a, eb=pr?e1b:e1a;
            float w0a,w0b,w0c,w0d,w1a,w1b,w1c,w1d; e4m3x2_to_f32x2((uint16_t)ea,w0a,w0b); e4m3x2_to_f32x2((uint16_t)(ea>>16),w0c,w0d);
            e4m3x2_to_f32x2((uint16_t)eb,w1a,w1b); e4m3x2_to_f32x2((uint16_t)(eb>>16),w1c,w1d);
            float sm0=fmaxf(fmaxf(w0a,w0b),fmaxf(w0c,w0d)), sm1=fmaxf(fmaxf(w1a,w1b),fmaxf(w1c,w1d));
            float iv0=(sm0>0.0f)?(10.0f/sm0):0.0f, iv1=(sm1>0.0f)?(10.0f/sm1):0.0f;
            uint32_t a0=fp4x4_to_s8x4_k10(wp.x&0xFFFFu,(uint32_t)__float2int_rn(w0a*iv0)), a1=fp4x4_to_s8x4_k10(wp.x>>16,(uint32_t)__float2int_rn(w1a*iv1));
            uint32_t a2=fp4x4_to_s8x4_k10(wp.y&0xFFFFu,(uint32_t)__float2int_rn(w0b*iv0)), a3=fp4x4_to_s8x4_k10(wp.y>>16,(uint32_t)__float2int_rn(w1b*iv1));
            uint32_t c0=fp4x4_to_s8x4_k10(wp.z&0xFFFFu,(uint32_t)__float2int_rn(w0c*iv0)), c1=fp4x4_to_s8x4_k10(wp.z>>16,(uint32_t)__float2int_rn(w1c*iv1));
            uint32_t c2=fp4x4_to_s8x4_k10(wp.w&0xFFFFu,(uint32_t)__float2int_rn(w0d*iv0)), c3=fp4x4_to_s8x4_k10(wp.w>>16,(uint32_t)__float2int_rn(w1d*iv1));
            int d[MT][4];
            #pragma unroll
            for(int mi=0;mi<MT;++mi){ int mr=wy*(MT*8)+mi*8+gid; const uint32_t* rp=&smX[(cur*BM+mr)*32];
                mma_k32_s8(d[mi][0],d[mi][1],d[mi][2],d[mi][3],a0,a1,a2,a3,rp[xc(mr,pr*4+0)*4+t],rp[xc(mr,pr*4+1)*4+t]);
                mma_k32_s8_acc(d[mi][0],d[mi][1],d[mi][2],d[mi][3],c0,c1,c2,c3,rp[xc(mr,pr*4+2)*4+t],rp[xc(mr,pr*4+3)*4+t],d[mi][0],d[mi][1],d[mi][2],d[mi][3]); }
            #pragma unroll
            for(int mi=0;mi<MT;++mi){ int mb=wy*(MT*8)+mi*8; float xs0=smXms[(cur*2+pr)*BM+mb+col0], xs1=smXms[(cur*2+pr)*BM+mb+col1];
                acc[mi][0]=fmaf(sm0*xs0,(float)d[mi][0],acc[mi][0]); acc[mi][1]=fmaf(sm0*xs1,(float)d[mi][1],acc[mi][1]);
                acc[mi][2]=fmaf(sm1*xs0,(float)d[mi][2],acc[mi][2]); acc[mi][3]=fmaf(sm1*xs1,(float)d[mi][3],acc[mi][3]); }
        }
        if(st+1<st1) __syncthreads();
    }
    int r0=n0+wx*16+gid,r1=r0+8; float gw=0.0025f*g_w;
    #pragma unroll
    for(int mi=0;mi<MT;++mi){ int mc0=m0+wy*(MT*8)+mi*8+col0,mc1=mc0+1; float e0=gw*__ldg(&X_gs[mc0]),e1=gw*__ldg(&X_gs[mc1]);
        if constexpr(SPLIT_K){ atomicAdd(&Y[(size_t)mc0*N+r0],acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1],acc[mi][2]*e0); atomicAdd(&Y[(size_t)mc1*N+r0],acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1],acc[mi][3]*e1); }
        else { Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0; Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1; }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void w4a4_k16(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_k16_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4a4_k16_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_k16_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4a4_k64(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_k64_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4a4_k64_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_k64_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }

// True W4xA4 M=8 Decode (with optional paired WHT-16!)
extern "C" __global__ __launch_bounds__(128) void w4a4_m8_dp4a(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31, r0 = wid * 4;
    if (r0 >= N) return;
    float acc[4][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        uint4 x0[8], x1[8]; float xl[8], xh[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            decode_u4_to_s8_6op(__ldg(&X_fp4[(size_t)m * nb32 + b]), x0[m], x1[m]);
            e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b * M + m]), xl[m], xh[m]);
        }
        #pragma unroll
        for (int rr = 0; rr < 4; ++rr) {
            uint4 w0, w1; decode_u4_to_s8_6op(__ldg(&W_fp4[(size_t)(r0+rr)*nb32+b]), w0, w1);
            float wl, wh; e4m3x2_to_f32x2(__ldg(&W_e4x2[(size_t)(r0+rr)*nb32+b]), wl, wh);
            #pragma unroll
            for (int m = 0; m < 8; ++m) {
                int s0=0,s1=0;
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0[m].x), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0[m].y), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0[m].z), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0[m].w), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1[m].x), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1[m].y), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1[m].z), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1[m].w), "r"(s1));
                acc[rr][m] = fmaf(wl * xl[m], (float)s0, fmaf(wh * xh[m], (float)s1, acc[rr][m]));
            }
        }
    }
    float gw = 0.25f * g_w;
    #pragma unroll
    for (int rr = 0; rr < 4; ++rr)
        #pragma unroll
        for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[rr][m]); if (lane == 0) Y[(size_t)m*N+r0+rr] = v * gw * __ldg(&X_gs[m]); }
}
"#;

struct DualT {
    q8_qs: u64, q8_d: u64,
    nv_qs: u64, nv_e4: u64, g_nv: f32,
    wh_qs: u64, wh_e4: u64, g_wh: f32,
    n_out: usize, k_in: usize,
}
struct Layer {
    attn_norm: u64, qkv: DualT, gate_q80: u64, ao: DualT, ffn_norm: u64, fg: DualT, fu: DualT, fd: DualT,
    is_sliding: bool, rope_dim: i32, rope_theta: f32, k_cache: u64, v_cache: u64, cache_cap: usize,
}
fn read_f32(ctx: &CudaContext, p: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, p)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn sm_k16(bm: usize) -> u32 { (2 * bm * 128 + 2 * 8 * bm * 4) as u32 }
fn sm_k64(bm: usize) -> u32 { (2 * bm * 128 + 2 * 2 * bm * 4) as u32 }
fn stats(r: &[f32], q: &[f32], nxt: usize) -> (f64, f64, bool, f64) {
    let (mut mr, mut mq, mut ar, mut aq) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0, 0);
    let (mut d, mut r2, mut q2) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..r.len() {
        if r[i] > mr { mr = r[i]; ar = i; } if q[i] > mq { mq = q[i]; aq = i; }
        d += (r[i] as f64) * (q[i] as f64); r2 += (r[i] as f64).powi(2); q2 += (q[i] as f64).powi(2);
    }
    let (mut sr, mut sq) = (0.0f64, 0.0f64);
    for i in 0..r.len() { sr += ((r[i] - mr) as f64).exp(); sq += ((q[i] - mq) as f64).exp(); }
    let (lzr, lzq) = (sr.ln(), sq.ln()); let mut kl = 0.0f64;
    for i in 0..r.len() { let lr = (r[i] - mr) as f64 - lzr; let lq = (q[i] - mq) as f64 - lzq; kl += lr.exp() * (lr - lq); }
    (d / (r2.sqrt() * q2.sqrt()).max(1e-30), kl, ar == aq, -((q[nxt] - mq) as f64 - lzq))
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-w4a4-wht16")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_rope = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_q8_m8 = ctx.get_fn(m_base, "gemm_q8_0_m8_2t")?;
    let f_q8_b = ctx.get_fn(m_base, "gemm_q8_0_batch_mma")?;
    let f_res_q81 = ctx.get_fn(m_base, "res_add_rmsnorm_quant_q8_1")?;
    let f_geglu_q81 = ctx.get_fn(m_base, "geglu_tanh_quant_q8_1")?;
    let f_attn_q81 = ctx.get_fn(m_base, "attn_gqa_warp_gated_q8_1")?;

    let m_w = ctx.compile_module(W4A4_WHT_CU, "w4a4_wht.cu", &arch)?;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;

    // 1. All 4 SM89 INT Tensor Core Silicon Peaks!
    println!("=== SM89 Integer Tensor Core Silicon Peaks (RTX 4070 Ti SUPER, 66 SMs) ===");
    let d_pk = ctx.alloc(16)?; let mut iters = 8192i32; let ctas = 66u32 * 4;
    for (lbl, sym, k_mma) in [
        ("m16n8k16.s8.s8", "peak_k16_s8", 16.0f64),
        ("m16n8k32.s8.s8", "peak_k32_s8", 32.0f64),
        ("m16n8k32.u4.u4", "peak_k32_u4", 32.0f64),
        ("m16n8k64.u4.u4", "peak_k64_u4", 64.0f64),
    ] {
        let f = ctx.get_fn(m_w, sym)?;
        for _ in 0..3 { ctx.launch(f, (ctas,1,1), (256,1,1), 0, &mut [(&d_pk as *const u64) as *mut c_void, (&mut iters as *mut i32) as *mut c_void])?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..10 { ctx.launch(f, (ctas,1,1), (256,1,1), 0, &mut [(&d_pk as *const u64) as *mut c_void, (&mut iters as *mut i32) as *mut c_void])?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0;
        let ops = (iters as f64) * 2.0 * (2.0 * 16.0 * 8.0 * k_mma) * 8.0 * (ctas as f64);
        println!("  {lbl:<16}: {ms:.3} ms | {:>6.1} TOPS", ops / (ms * 1e9));
    }
    ctx.free(d_pk);

    // 2. Load Spark-X2.6-4B-Q8_0.gguf with BOTH plain NVFP4 AND WHT-16 NVFP4 + Q8_0 ref!
    let f_amax = ctx.get_fn(m_w, "amax_q80_opt")?;
    let f_to_nv = ctx.get_fn(m_w, "q80_to_nvfp4_rm_opt")?;
    let f_pack_nv = ctx.get_fn(m_w, "pack_nvfp4_to_mma")?;
    let f_pack_q8 = ctx.get_fn(m_w, "pack_q80_to_mma")?;
    let f_embd = ctx.get_fn(m_w, "embd_lookup_q80")?;
    let f_gate = ctx.get_fn(m_w, "gate_proj_sigmoid_q80")?;
    let f_res_nv = ctx.get_fn(m_w, "nv_res_rmsnorm_nvfp4_fast")?;
    let f_geg_nv = ctx.get_fn(m_w, "nv_geglu_nvfp4_fast")?;
    let f_attn_f32 = ctx.get_fn(m_w, "nv_attn_smem_8w_f32")?;
    let f_f32_nv = ctx.get_fn(m_w, "nv_f32_to_nvfp4_soa_fast")?;
    let f_zero = ctx.get_fn(m_w, "zero_f32_u4")?;
    let f_k16 = ctx.get_fn(m_w, "w4a4_k16")?; let f_k16_sk = ctx.get_fn(m_w, "w4a4_k16_sk")?;
    let f_k64 = ctx.get_fn(m_w, "w4a4_k64")?; let f_k64_sk = ctx.get_fn(m_w, "w4a4_k64_sk")?;
    let _ = ctx.get_fn(m_w, "w4a4_m8_dp4a")?;
    ctx.set_max_dynamic_smem(f_geg_nv, (FFN * 4) as i32)?;
    ctx.set_max_dynamic_smem(f_k16, sm_k16(64) as i32)?; ctx.set_max_dynamic_smem(f_k16_sk, sm_k16(64) as i32)?;
    ctx.set_max_dynamic_smem(f_k64, sm_k64(64) as i32)?; ctx.set_max_dynamic_smem(f_k64_sk, sm_k64(64) as i32)?;

    let t0 = Instant::now();
    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?; ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len() >= 2 { info.dims[1] } else { 1 }, info.dims[0]))
    };
    let build_nv = |raw: u64, n_out: usize, k_in: usize, wht: i32| -> Result<(u64, u64, f32), String> {
        let nb16 = k_in / 16; let n_tiles = n_out / 16; let n_pairs = k_in / 64;
        ctx.zero_async(d_am, 4)?; let (mut ni, mut ki, mut ci, mut wi) = (n_out as i32, k_in as i32, 1i32, wht);
        ctx.launch(f_amax, (256,1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut wi as *mut i32) as *mut c_void])?;
        let am = read_f32(&ctx, d_am, 1)?[0]; let gw = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
        let fp4_rm = ctx.alloc(n_out * (k_in / 2))?; let e4_rm = ctx.alloc(n_out * nb16)?;
        ctx.launch(f_to_nv, (((n_out*nb16) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&fp4_rm as *const u64) as *mut c_void, (&e4_rm as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&gw as *const f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut wi as *mut i32) as *mut c_void,
        ])?;
        let mma_qs = ctx.alloc(n_tiles * n_pairs * 32 * 16)?; let mma_e4 = ctx.alloc(n_tiles * n_pairs * 16 * 4)?;
        ctx.launch(f_pack_nv, (((n_tiles*n_pairs*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
            (&fp4_rm as *const u64) as *mut c_void, (&e4_rm as *const u64) as *mut c_void,
            (&mma_qs as *const u64) as *mut c_void, (&mma_e4 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?; ctx.free(fp4_rm); ctx.free(e4_rm);
        Ok((mma_qs, mma_e4, gw))
    };
    let build_dual = |raw: u64, n_out: usize, k_in: usize| -> Result<DualT, String> {
        let nb32 = k_in / 32; let n_tiles = n_out / 16;
        let (mut ni, mut ki) = (n_out as i32, k_in as i32);
        let q8_qs = ctx.alloc(n_tiles * nb32 * 32 * 16)?; let q8_d = ctx.alloc(n_tiles * nb32 * 16 * 2)?;
        ctx.launch(f_pack_q8, (((n_tiles*nb32*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&q8_qs as *const u64) as *mut c_void, (&q8_d as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        let (nv_qs, nv_e4, g_nv) = build_nv(raw, n_out, k_in, 0)?;
        let (wh_qs, wh_e4, g_wh) = build_nv(raw, n_out, k_in, 1)?;
        ctx.free(raw);
        Ok(DualT { q8_qs, q8_d, nv_qs, nv_e4, g_nv, wh_qs, wh_e4, g_wh, n_out, k_in })
    };
    let (token_embd_q8, _, _) = load_raw("token_embd.weight")?;
    let (output_norm, _, _) = load_raw("output_norm.weight")?;
    let mut layers = Vec::with_capacity(N_LAYERS);
    for l in 0..N_LAYERS {
        let (an_p, _, _) = load_raw(&format!("blk.{l}.attn_norm.weight"))?;
        let (qp, qn, qk) = load_raw(&format!("blk.{l}.attn_qkv.weight"))?;
        let (gp, _, _) = load_raw(&format!("blk.{l}.attn_gate.weight"))?;
        let (ap, an, ak) = load_raw(&format!("blk.{l}.attn_output.weight"))?;
        let (fn_p, _, _) = load_raw(&format!("blk.{l}.ffn_norm.weight"))?;
        let (fp, fn_, fk) = load_raw(&format!("blk.{l}.ffn_gate.weight"))?;
        let (up, un, uk) = load_raw(&format!("blk.{l}.ffn_up.weight"))?;
        let (dp, dn, dk) = load_raw(&format!("blk.{l}.ffn_down.weight"))?;
        let sl = (l % 4) != 3; let cap = if sl { 1024 } else { 512 };
        let kc = ctx.alloc(cap * KV_DIM * 2)?; let vc = ctx.alloc(cap * KV_DIM * 2)?;
        ctx.zero_async(kc, cap * KV_DIM * 2)?; ctx.zero_async(vc, cap * KV_DIM * 2)?;
        layers.push(Layer {
            attn_norm: an_p, qkv: build_dual(qp,qn,qk)?, gate_q80: gp, ao: build_dual(ap,an,ak)?,
            ffn_norm: fn_p, fg: build_dual(fp,fn_,fk)?, fu: build_dual(up,un,uk)?, fd: build_dual(dp,dn,dk)?,
            is_sliding: sl, rope_dim: if sl {256} else {64}, rope_theta: if sl {10_000.0} else {5_000_000.0},
            k_cache: kc, v_cache: vc, cache_cap: cap,
        });
    }
    ctx.free(d_am);
    println!("Loaded 3x representations (Q8_0 + NVFP4 + WHT16-NVFP4) in {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);

    let m = 256usize;
    let d_x = ctx.alloc(m * H * 4)?; let d_norm = ctx.alloc(m * H * 4)?;
    let d_xq8 = ctx.alloc(m * (FFN / 32) * 40)?;
    let d_xf4 = ctx.alloc(m * (FFN / 2))?; let d_xe4 = ctx.alloc(m * (FFN / 32) * 2)?; let d_xgs = ctx.alloc(m * 4)?;
    let d_qkv = ctx.alloc(m * QKV_DIM * 4)?; let d_gate = ctx.alloc(m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(m * (Q_DIM / 32) * 40)?; let d_ao_f32 = ctx.alloc(m * Q_DIM * 4)?; let d_ao = ctx.alloc(m * H * 4)?;
    let d_fg = ctx.alloc(m * FFN * 4)?; let d_fu = ctx.alloc(m * FFN * 4)?; let d_fd = ctx.alloc(m * H * 4)?;
    let d_ids = ctx.alloc(m * 4)?; let d_pos = ctx.alloc(4)?;
    let d_lr = ctx.alloc(m * VOCAB * 4)?; let d_lq = ctx.alloc(m * VOCAB * 4)?;
    let d_all_xq8 = ctx.alloc(m * (H / 32) * 40)?;

    let tok = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| e.to_string())?;
    let text = concat!(
        "In Ada Lovelace (SM89), consumer GeForce GPUs throttle FP16/FP8 Tensor Core accumulation into FP32 ",
        "to half rate, while INT8 (m16n8k32.s8) and FP16-accumulated QMMA run at full rate. ",
        "在 Spark-X2.6-4B 的预填充阶段，我们把权重离线转换为真 NVFP4 (E2M1 + E4M3/16 + global s_g)，",
        "并在激活侧也使用真 NVFP4 动态双量化，验证端到端精度、吞吐量与 DSpark 投机解码接受率。\n",
        "fn fast_gcd(mut a: u64, mut b: u64) -> u64 { while b != 0 { let t = a % b; a = b; b = t; } a }\n",
        "Let us compare W4xA4 with exact K16 partial products vs K64_k10, with rn vs ceil activation ",
        "scales, with and without paired block-16 Walsh-Hadamard transform (W H_16)(X H_16)^T."
    );
    let mut ids256: Vec<i32> = tok.encode(text, true).map_err(|e| e.to_string())?.get_ids().iter().map(|&x| x as i32).collect();
    while ids256.len() < 256 { let e = ids256.clone(); ids256.extend(e); } ids256.truncate(256);
    let id_bytes: Vec<u8> = ids256.iter().flat_map(|x| x.to_le_bytes()).collect();

    // mode: 0=Q8_0, 1=W4A4 k16, 2=W4A4 k64
    let run_36 = |mode: i32, use_wht: i32, x_ceil: i32, skip_n: usize, out_l: u64, with_lm: bool| -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)?; ctx.htod_async(d_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut qdim_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, Q_DIM as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        let (mut xc, mut xw) = (x_ceil, use_wht); let null_u64: u64 = 0;
        ctx.launch(f_embd, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [
            (&token_embd_q8 as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void,
            (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let launch_lin = |dt: &DualT, dy: u64, eff: i32, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut ml) = (dt.n_out as i32, dt.k_in as i32, m as i32);
            if eff == 0 {
                return ctx.launch(f_q8_b, ((m as u32).div_ceil(32), (dt.n_out / 16) as u32, 1), (128,1,1), 0, &mut [
                    (&dt.q8_qs as *const u64) as *mut c_void, (&dt.q8_d as *const u64) as *mut c_void,
                    (&d_xq8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                    (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void,
                ]);
            }
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            let (qs, e4, gw) = if use_wht != 0 { (dt.wh_qs, dt.wh_e4, dt.g_wh) } else { (dt.nv_qs, dt.nv_e4, dt.g_nv) };
            let (f, sm) = if eff == 1 { (if gz > 1 { f_k16_sk } else { f_k16 }, sm_k16(64)) } else { (if gz > 1 { f_k64_sk } else { f_k64 }, sm_k64(64)) };
            ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm, &mut [
                (&qs as *const u64) as *mut c_void, (&e4 as *const u64) as *mut c_void,
                (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&gw as *const f32) as *mut c_void,
            ])
        };
        let mut prev_res: u64 = 0;
        for (li, lw) in layers.iter().enumerate() {
            let eff = if skip_n > 0 && (li < skip_n || li >= N_LAYERS - skip_n) { 0 } else { mode };
            if eff == 0 {
                ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            } else {
                ctx.launch(f_res_nv, (m as u32,1,1), (512,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut xc as *mut i32) as *mut c_void, (&mut xw as *mut i32) as *mut c_void])?;
            }
            launch_lin(&lw.qkv, d_qkv, eff, 2)?;
            ctx.launch(f_gate, (4, m as u32, 1), (128,1,1), 0, &mut [(&lw.gate_q80 as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rt) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32}, lw.rope_dim, lw.rope_theta);
            ctx.launch(f_rope, (20, m as u32, 1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rt as *mut f32) as *mut c_void])?;
            if eff == 0 {
                ctx.launch(f_attn_q81, (4, m as u32, 1), (128,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
                let (mut ni, mut ki, mut ml) = (lw.ao.n_out as i32, lw.ao.k_in as i32, m as i32);
                ctx.launch(f_q8_b, ((m as u32).div_ceil(32), (lw.ao.n_out / 16) as u32, 1), (128,1,1), 0, &mut [(&lw.ao.q8_qs as *const u64) as *mut c_void, (&lw.ao.q8_d as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void])?;
            } else {
                ctx.launch(f_attn_f32, (N_HEADS as u32, m as u32, 1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_f32 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
                ctx.launch(f_f32_nv, (m as u32,1,1), (512,1,1), 0, &mut [(&d_ao_f32 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut xc as *mut i32) as *mut c_void, (&mut xw as *mut i32) as *mut c_void])?;
                launch_lin(&lw.ao, d_ao, eff, 2)?;
            }
            if eff == 0 {
                ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            } else {
                ctx.launch(f_res_nv, (m as u32,1,1), (512,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut xc as *mut i32) as *mut c_void, (&mut xw as *mut i32) as *mut c_void])?;
            }
            launch_lin(&lw.fg, d_fg, eff, 1)?; launch_lin(&lw.fu, d_fu, eff, 1)?;
            if eff == 0 {
                ctx.launch(f_geglu_q81, ((((m * (FFN / 32)) as u32) + 3) / 4, 1, 1), (128,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            } else {
                ctx.launch(f_geg_nv, (m as u32,1,1), (512,1,1), (FFN * 4) as u32, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut xc as *mut i32) as *mut c_void, (&mut xw as *mut i32) as *mut c_void])?;
            }
            launch_lin(&lw.fd, d_fd, eff, 4)?;
            prev_res = d_fd;
        }
        if with_lm {
            ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_all_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            for off in (0..m).step_by(8) {
                let xq = d_all_xq8 + (off * (H / 32) * 40) as u64;
                let lo = out_l + (off * VOCAB * 4) as u64;
                let (mut ni, mut ki, mut mi) = (VOCAB as i32, H as i32, 8i32);
                ctx.launch(f_q8_m8, ((VOCAB as u32).div_ceil(4),1,1), (128,1,1), 0, &mut [
                    (&token_embd_q8 as *const u64) as *mut c_void, (&xq as *const u64) as *mut c_void,
                    (&lo as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ])?;
            }
        }
        Ok(())
    };

    println!("\n=== TRUE Paired WHT-16 (W H_16)(X H_16)^T W4xA4 (NVFP4 x NVFP4) — Exact Q8_0 Ref ===");
    run_36(0, 0, 0, 0, d_lr, true)?;
    let l_ref = read_f32(&ctx, d_lr, m * VOCAB)?;
    let mut nll_r = 0.0f64;
    for t in 0..(m - 1) {
        let r = &l_ref[t * VOCAB..(t + 1) * VOCAB]; let mr = r.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let sr: f64 = r.iter().map(|&x| ((x - mr) as f64).exp()).sum();
        nll_r += -((r[ids256[t + 1] as usize] - mr) as f64 - sr.ln());
    }
    println!("  [REF] Q8_0 exact (all 36L)           : PPL={:.3}", (nll_r / (m - 1) as f64).exp());

    for (lbl, mode, wht, xc, sk) in [
        ("W4A4 k16_EXACT noWHT X(rn)   all180", 1, 0, 0, 0),
        ("W4A4 k16_EXACT noWHT X(ceil) all180", 1, 0, 1, 0),
        ("W4A4 k16_EXACT WHT16 X(rn)   all180", 1, 1, 0, 0),
        ("W4A4 k16_EXACT WHT16 X(ceil) all180", 1, 1, 1, 0),
        ("W4A4 k64_k10   noWHT X(ceil) all180", 2, 0, 1, 0),
        ("W4A4 k64_k10   WHT16 X(rn)   all180", 2, 1, 0, 0),
        ("W4A4 k64_k10   WHT16 X(ceil) all180", 2, 1, 1, 0),
        ("W4A4 k16_EXACT WHT16 X(ceil) sk2+2 ", 1, 1, 1, 2),
        ("W4A4 k16_EXACT WHT16 X(ceil) sk4+4 ", 1, 1, 1, 4),
        ("W4A4 k64_k10   WHT16 X(ceil) sk4+4 ", 2, 1, 1, 4),
        ("W4A4 k64_k10   noWHT X(ceil) sk4+4 ", 2, 0, 1, 4),
    ] {
        run_36(mode, wht, xc, sk, d_lq, true)?;
        let lq = read_f32(&ctx, d_lq, m * VOCAB)?;
        ctx.record_event(ev_s)?;
        for _ in 0..4 { run_36(mode, wht, xc, sk, d_lq, false)?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 4.0;
        let (mut cs, mut kls, mut nllq, mut top1) = (0.0f64, 0.0f64, 0.0f64, 0usize);
        for t in 0..(m - 1) {
            let (c, k, ok, nq) = stats(&l_ref[t*VOCAB..(t+1)*VOCAB], &lq[t*VOCAB..(t+1)*VOCAB], ids256[t+1] as usize);
            cs += c; kls += k; nllq += nq; if ok { top1 += 1; }
        }
        let d = (m - 1) as f64;
        println!("  {lbl} : {ms:5.2}ms | cos={:.5} KL={:.4} top1={top1:3}/255 ({:4.1}%) PPL={:.3}",
            cs / d, kls / d, 100.0 * top1 as f64 / d, (nllq / d).exp());
    }
    ctx.destroy_event(ev_s); ctx.destroy_event(ev_e);
    Ok(())
}
