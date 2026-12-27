use std::ffi::c_void;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::GgufFile;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, Q_DIM, SLIDING_WINDOW, TARGET_DSPARK_LAYERS,
    VOCAB,
};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const DIAG_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef unsigned int uint32_t;
typedef int int32_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

__device__ __forceinline__ float fp16_to_f32(uint16_t h) { float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f; }
__device__ __forceinline__ uint32_t e4m3x2_to_f16x2(uint16_t e2) { uint32_t h2; asm("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"(e2)); return h2; }
__device__ __forceinline__ void e4m3x2_to_f32x2(uint16_t e2, float& f0, float& f1) {
    uint32_t h2 = e4m3x2_to_f16x2(e2); f0 = fp16_to_f32((uint16_t)(h2 & 0xFFFFu)); f1 = fp16_to_f32((uint16_t)(h2 >> 16));
}
__device__ __forceinline__ float e4m3_to_f32(uint8_t e) { uint32_t h2 = e4m3x2_to_f16x2((uint16_t)e); return fp16_to_f32((uint16_t)(h2 & 0xFFFFu)); }
__device__ __forceinline__ uint8_t f32_to_e4m3(float x) { uint16_t p; asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x)); return (uint8_t)(p & 0xFFu); }
__device__ __forceinline__ float warp_sum(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off); return v;
}
__device__ __forceinline__ float warp_max(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v = fmaxf(v, __shfl_down_sync(0xffffffffu, v, off)); return v;
}
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_6op(uint32_t nib) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, nib);
    uint32_t c; asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t sm = (c & 0x01010101u) * 255u;
    uint32_t out; asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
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
    if (x < 0.0f && best != 0) best |= 8; return best;
}
__device__ __forceinline__ void quant_nvfp4_16_pack(const float v[16], float g_scale, uint8_t out_b[8], uint8_t& out_e) {
    float am = 0.0f;
    #pragma unroll
    for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    if (am <= 0.0f || g_scale <= 0.0f) { out_e = 0; for (int i = 0; i < 8; ++i) out_b[i] = 0; return; }
    float raw_s = (am / 6.0f) / g_scale; uint8_t e = f32_to_e4m3(raw_s); float sc = e4m3_to_f32(e) * g_scale;
    if (sc < am / 6.0f && e < 0x7Eu) { e = (uint8_t)(e + 1); sc = e4m3_to_f32(e) * g_scale; }
    out_e = e; float inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) out_b[i] = (uint8_t)(f32_to_e2m1_nib(v[2*i], inv_s) | (f32_to_e2m1_nib(v[2*i+1], inv_s) << 4));
}

extern "C" __global__ void amax_q80(const uint8_t* __restrict__ W_q80, float* __restrict__ out, int N, int K) {
    int nb32 = K >> 5; size_t total = (size_t)N * nb32; size_t tid = (size_t)blockIdx.x * blockDim.x + threadIdx.x; float am = 0.0f;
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
extern "C" __global__ void q80_to_nvfp4_rm(const uint8_t* __restrict__ W_q80, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_e4, int N, int K, float g_scale) {
    int nb32 = K >> 5, nb16 = K >> 4; size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)N * nb16) return;
    int r = (int)(idx / nb16), b16 = (int)(idx - (size_t)r * nb16);
    const uint8_t* bp = W_q80 + ((size_t)r * nb32 + (b16 >> 1)) * 34; float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    const int8_t* qs = (const int8_t*)(bp + 2 + (b16 & 1) * 16); float v[16];
    #pragma unroll
    for (int l = 0; l < 16; ++l) v[l] = (float)qs[l] * d;
    uint8_t pk[8], e; quant_nvfp4_16_pack(v, g_scale, pk, e); W_e4[idx] = e;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
}
extern "C" __global__ void embd_lookup_nvfp4(const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4, const int* __restrict__ ids, float* __restrict__ out, int H, int M, float g_w) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x; if (m >= M || tid >= H) return;
    int tok = ids[m], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    out[(size_t)m * H + tid] = e2m1[(l & 1) ? (byte >> 4) : (byte & 15)] * sc;
}
extern "C" __global__ void copy_embd_next_nvfp4(const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4, const int* __restrict__ tok_ptr, float* __restrict__ out, int H, float g_w) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int tid = blockIdx.x * blockDim.x + threadIdx.x; if (tid >= H) return;
    int tok = tok_ptr[0], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    out[tid] = e2m1[(l & 1) ? (byte >> 4) : (byte & 15)] * sc;
}
extern "C" __global__ void embd_lookup_q80(const uint8_t* __restrict__ table, const int* __restrict__ ids, float* __restrict__ out, int H, int M) {
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x; if (m >= M || tid >= H) return;
    int nb32 = H >> 5, b = tid >> 5, l = tid & 31; const uint8_t* bp = table + ((size_t)ids[m] * nb32 + b) * 34;
    out[(size_t)m * H + tid] = (float)((const int8_t*)(bp + 2))[l] * fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
}
extern "C" __global__ void copy_embd_next_q80(const uint8_t* __restrict__ table, const int* __restrict__ tok_ptr, float* __restrict__ out, int H) {
    int tid = blockIdx.x * blockDim.x + threadIdx.x; if (tid >= H) return;
    int nb32 = H >> 5, b = tid >> 5, l = tid & 31; const uint8_t* bp = table + ((size_t)tok_ptr[0] * nb32 + b) * 34;
    out[tid] = (float)((const int8_t*)(bp + 2))[l] * fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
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

// Fast NVFP4 M=1 (16B vectorized uint4 X? No, AoS BlockQ8_1 is 8B aligned -> read as uint2!)
// Test RPT=1,2,4 AND Split-K for narrow N!
template<int RPT>
__device__ __forceinline__ void nv_m1_u2_impl(const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2, const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, float g_w) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * RPT; if (r0 >= N) return;
    float acc[RPT] = {};
    for (int b = lane; b < nb32; b += 32) {
        const BlockQ8_1* xb = &X[b]; float xd = __ldg(&xb->d);
        const uint2* xp = (const uint2*)xb->qs;
        uint2 x0 = __ldg(&xp[0]), x1 = __ldg(&xp[1]), x2 = __ldg(&xp[2]), x3 = __ldg(&xp[3]);
        #pragma unroll
        for (int rr = 0; rr < RPT; ++rr) {
            uint4 fv = __ldg(&W_fp4[(size_t)(r0+rr)*nb32+b]); uint16_t ep = __ldg(&W_e4x2[(size_t)(r0+rr)*nb32+b]);
            uint4 w0, w1; decode_u4_to_s8_6op(fv, w0, w1); float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
            int s0=0, s1=0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x1.x), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x1.y), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x2.x), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x2.y), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x3.x), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x3.y), "r"(s1));
            acc[rr] = fmaf(xd, fmaf(wl, (float)s0, wh * (float)s1), acc[rr]);
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int rr = 0; rr < RPT; ++rr) { float v = warp_sum(acc[rr]); if (lane == 0) Y[r0+rr] = v * ep; }
}
extern "C" __global__ __launch_bounds__(128) void nv_m1_r1(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m1_u2_impl<1>(a,b,x,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m1_r2(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m1_u2_impl<2>(a,b,x,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m1_r4(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m1_u2_impl<4>(a,b,x,y,N,K,gw); }

// Fast NVFP4 M=8 using SoA uint4 X_q8 (zero 40B AoS scalar loads!)
extern "C" __global__ void q81_aos_to_soa(const BlockQ8_1* __restrict__ X, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M) {
    int nb = K >> 5, idx = blockIdx.x * blockDim.x + threadIdx.x; if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb; const BlockQ8_1* xb = &X[idx];
    X_q[((size_t)m*nb+b)*2+0] = make_uint4(xb->qs[0],xb->qs[1],xb->qs[2],xb->qs[3]);
    X_q[((size_t)m*nb+b)*2+1] = make_uint4(xb->qs[4],xb->qs[5],xb->qs[6],xb->qs[7]);
    X_d[(size_t)b * M + m] = xb->d;
}
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_soa(const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2, const uint4* __restrict__ X_q8, const float* __restrict__ X_d, float* __restrict__ Y, int N, int K, int M, float g_w) {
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
                int s0=0,s1=0;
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
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_aos(const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2, const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M, float g_w) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31, r0 = wid * 4;
    if (r0 >= N) return;
    float acc[4][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        int xq[8][8]; float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) { const BlockQ8_1* xb = &X[(size_t)m*nb32+b]; xd[m] = __ldg(&xb->d); for (int i = 0; i < 8; ++i) xq[m][i] = __ldg(&xb->qs[i]); }
        #pragma unroll
        for (int rr = 0; rr < 4; ++rr) {
            uint4 fv = __ldg(&W_fp4[(size_t)(r0+rr)*nb32+b]); uint16_t ep = __ldg(&W_e4x2[(size_t)(r0+rr)*nb32+b]);
            uint4 w0, w1; decode_u4_to_s8_6op(fv, w0, w1); float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
            #pragma unroll
            for (int m = 0; m < 8; ++m) {
                int s0=0,s1=0;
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
    for (int rr = 0; rr < 4; ++rr)
        #pragma unroll
        for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[rr][m]); if (lane == 0) Y[(size_t)m*N+r0+rr] = v * ep; }
}
// Q8_0 M=1 reference kernel (exact!)
extern "C" __global__ __launch_bounds__(128) void q80_m1_ref(const uint8_t* __restrict__ W_q80, const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc = 0.0f;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)wid * nb32 + b) * 34; float dw = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const BlockQ8_1* xb = &X[b]; float dx = __ldg(&xb->d); int s = 0;
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            const uint8_t* p = bp + 2 + i * 4;
            uint32_t w = (uint32_t)p[0] | ((uint32_t)p[1]<<8) | ((uint32_t)p[2]<<16) | ((uint32_t)p[3]<<24);
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(w), "r"(__ldg(&xb->qs[i])), "r"(s));
        }
        acc = fmaf(dw * dx, (float)s, acc);
    }
    acc = warp_sum(acc); if (lane == 0) Y[wid] = acc;
}
"#;

struct T { q80: u64, fp4: u64, e4: u64, g_w: f32, n: usize, k: usize }
struct L { attn_norm: u64, qkv: T, gate: u64, ao: T, ffn_norm: u64, fg: T, fu: T, fd: T, is_sliding: bool, rope_dim: i32, rope_theta: f32, k_cache: u64, v_cache: u64, cap: usize }
fn read_f32(ctx: &CudaContext, p: u64, n: usize) -> Result<Vec<f32>, String> { let mut b = vec![0u8; n*4]; ctx.dtoh_sync(&mut b, p)?; Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()) }
fn read_i32(ctx: &CudaContext, p: u64, n: usize) -> Result<Vec<i32>, String> { let mut b = vec![0u8; n*4]; ctx.dtoh_sync(&mut b, p)?; Ok(b.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect()) }

fn main() -> Result<(), String> {
    let _gpu = GpuLease::acquire(0, "diag-nvfp4-e2e")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_res_q81 = ctx.get_fn(m_base, "res_add_rmsnorm_quant_q8_1")?;
    let f_rope_kv = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_attn_sp = ctx.get_fn(m_base, "attn_gqa_splitk_part")?;
    let f_attn_mg = ctx.get_fn(m_base, "attn_gqa_splitk_merge_q8_1")?;
    let f_geglu_p = ctx.get_fn(m_base, "geglu_tanh_quant_q8_1")?;
    let f_copy_li = ctx.get_fn(m_base, "copy_layer_inp")?;
    let f_arg1 = ctx.get_fn(m_base, "argmax_f32_stage1")?;
    let f_arg2 = ctx.get_fn(m_base, "argmax_f32_stage2")?;
    let f_inc_pos = ctx.get_fn(m_base, "inc_pos_scalar")?;

    let m_d = ctx.compile_module(DIAG_CU, "diag_e2e.cu", &arch)?;
    let f_amax = ctx.get_fn(m_d, "amax_q80")?;
    let f_to_nv = ctx.get_fn(m_d, "q80_to_nvfp4_rm")?;
    let f_embd_nv = ctx.get_fn(m_d, "embd_lookup_nvfp4")?;
    let f_next_nv = ctx.get_fn(m_d, "copy_embd_next_nvfp4")?;
    let f_embd_q8 = ctx.get_fn(m_d, "embd_lookup_q80")?;
    let f_next_q8 = ctx.get_fn(m_d, "copy_embd_next_q80")?;
    let f_gate = ctx.get_fn(m_d, "gate_proj_sigmoid_q80")?;
    let f_m1_r1 = ctx.get_fn(m_d, "nv_m1_r1")?;
    let f_m1_r2 = ctx.get_fn(m_d, "nv_m1_r2")?;
    let f_m1_r4 = ctx.get_fn(m_d, "nv_m1_r4")?;
    let f_m8_soa = ctx.get_fn(m_d, "nv_m8_r4_soa")?;
    let f_m8_aos = ctx.get_fn(m_d, "nv_m8_r4_aos")?;
    let f_soa = ctx.get_fn(m_d, "q81_aos_to_soa")?;
    let f_q8_m1 = ctx.get_fn(m_d, "q80_m1_ref")?;

    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?; ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len()>=2 { info.dims[1] } else { 1 }, info.dims[0]))
    };
    let conv = |raw: u64, n: usize, k: usize| -> Result<T, String> {
        let nb16 = k / 16; ctx.zero_async(d_am, 4)?; let (mut ni, mut ki) = (n as i32, k as i32);
        ctx.launch(f_amax, (256,1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        let am = read_f32(&ctx, d_am, 1)?[0]; let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
        let fp4 = ctx.alloc(n * (k / 2))?; let e4 = ctx.alloc(n * nb16)?;
        ctx.launch(f_to_nv, (((n*nb16) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&fp4 as *const u64) as *mut c_void, (&e4 as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void])?;
        ctx.sync()?; Ok(T { q80: raw, fp4, e4, g_w, n, k })
    };
    let (ep, en, ek) = load_raw("token_embd.weight")?;
    let embd = conv(ep, en, ek)?;
    let (output_norm, _, _) = load_raw("output_norm.weight")?;
    let mut layers = Vec::with_capacity(N_LAYERS);
    for l in 0..N_LAYERS {
        let (attn_norm, _, _) = load_raw(&format!("blk.{l}.attn_norm.weight"))?;
        let (qp, qn, qk) = load_raw(&format!("blk.{l}.attn_qkv.weight"))?;
        let (gate, _, _) = load_raw(&format!("blk.{l}.attn_gate.weight"))?;
        let (ap, an, ak) = load_raw(&format!("blk.{l}.attn_output.weight"))?;
        let (ffn_norm, _, _) = load_raw(&format!("blk.{l}.ffn_norm.weight"))?;
        let (fp, fn_, fk) = load_raw(&format!("blk.{l}.ffn_gate.weight"))?;
        let (up, un, uk) = load_raw(&format!("blk.{l}.ffn_up.weight"))?;
        let (dp, dn, dk) = load_raw(&format!("blk.{l}.ffn_down.weight"))?;
        let is_sliding = (l % 4) != 3; let cap = if is_sliding { 1024 } else { 512 };
        let k_cache = ctx.alloc(cap * KV_DIM * 2)?; let v_cache = ctx.alloc(cap * KV_DIM * 2)?;
        ctx.zero_async(k_cache, cap * KV_DIM * 2)?; ctx.zero_async(v_cache, cap * KV_DIM * 2)?;
        layers.push(L { attn_norm, qkv: conv(qp,qn,qk)?, gate, ao: conv(ap,an,ak)?, ffn_norm, fg: conv(fp,fn_,fk)?, fu: conv(up,un,uk)?, fd: conv(dp,dn,dk)?,
            is_sliding, rope_dim: if is_sliding { 256 } else { 64 }, rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 }, k_cache, v_cache, cap });
    }
    ctx.free(d_am);
    let max_m = 8usize;
    let d_ids = ctx.alloc(max_m*4)?; let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(max_m*H*4)?; let d_xq8 = ctx.alloc(max_m*(H/32)*40)?;
    let d_qkv = ctx.alloc(max_m*QKV_DIM*4)?; let d_gate = ctx.alloc(max_m*N_HEADS*4)?;
    let d_ao_q8 = ctx.alloc(max_m*(Q_DIM/32)*40)?; let d_ao = ctx.alloc(max_m*H*4)?;
    let d_fg = ctx.alloc(max_m*FFN*4)?; let d_fu = ctx.alloc(max_m*FFN*4)?;
    let d_fq8 = ctx.alloc(max_m*(FFN/32)*40)?; let d_fd = ctx.alloc(max_m*H*4)?;
    let d_xqs = ctx.alloc(max_m*FFN)?; let d_xds = ctx.alloc(max_m*(FFN/32)*4)?;
    let d_logits = ctx.alloc(max_m*VOCAB*4)?; let d_pv = ctx.alloc(max_m*256*4)?; let d_pi = ctx.alloc(max_m*256*4)?;
    let d_out_tok = ctx.alloc(max_m*4)?; let d_li = ctx.alloc(max_m*5*H*4)?;
    let d_pacc = ctx.alloc(max_m*16*16*256*4)?; let d_pm = ctx.alloc(max_m*16*16*4)?; let d_pl = ctx.alloc(max_m*16*16*4)?;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;

    // 1. Profile M=1 & M=8 per-role ms (x36 + lm_head!)
    println!("=== 1. PER-OP PROFILE (M=1 NVFP4 r1/r2/r4 vs M=8 AoS vs SoA uint4!) ===");
    let prof_gemm1 = |lbl: &str, t: &T, dx: u64, dy: u64, fm: CuFunction, rpt: u32, mul: usize| -> Result<f64, String> {
        let (mut ni, mut ki) = (t.n as i32, t.k as i32);
        let g = ((t.n as u32).div_ceil(4 * rpt), 1, 1);
        for _ in 0..10 { ctx.launch(fm, g, (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..80 { ctx.launch(fm, g, (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 80.0;
        let bytes = (t.n * (t.k / 2) + t.n * (t.k / 16)) as f64;
        println!("  M=1 {lbl:18}: {ms:.4} ms ({:5.1} GB/s) x{mul:2} = {:.3} ms", bytes/(ms*1e6), ms * mul as f64);
        Ok(ms * mul as f64)
    };
    for (name, f, rpt) in [("r1", f_m1_r1, 1u32), ("r2", f_m1_r2, 2u32), ("r4", f_m1_r4, 4u32)] {
        println!("  --- M=1 {name} ---");
        let s = prof_gemm1("qkv", &layers[0].qkv, d_xq8, d_qkv, f, rpt, 36)?
              + prof_gemm1("ao",  &layers[0].ao,  d_ao_q8, d_ao, f, rpt, 36)?
              + prof_gemm1("fg+fu", &layers[0].fg, d_xq8, d_fg, f, rpt, 72)?
              + prof_gemm1("fd",  &layers[0].fd,  d_fq8, d_fd, f, rpt, 36)?
              + prof_gemm1("lm_head", &embd, d_xq8, d_logits, f, rpt, 1)?;
        println!("  => M=1 {name} GEMM sum = {s:.3} ms ({:.1} t/s ceiling)", 1000.0 / s);
    }
    let prof_gemm8 = |lbl: &str, t: &T, dx: u64, dy: u64, fm: CuFunction, is_soa: bool, mul: usize| -> Result<f64, String> {
        let (mut ni, mut ki, mut mi) = (t.n as i32, t.k as i32, 8i32); let g = ((t.n as u32).div_ceil(16), 1, 1);
        for _ in 0..10 {
            if is_soa { ctx.launch(fm, g, (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&d_xqs as *const u64) as *mut c_void, (&d_xds as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])?; }
            else { ctx.launch(fm, g, (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])?; }
        }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..60 {
            if is_soa { ctx.launch(fm, g, (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&d_xqs as *const u64) as *mut c_void, (&d_xds as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])?; }
            else { ctx.launch(fm, g, (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])?; }
        }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 60.0;
        let bytes = (t.n * (t.k / 2) + t.n * (t.k / 16)) as f64;
        println!("  M=8 {lbl:18}: {ms:.4} ms ({:5.1} GB/s) x{mul:2} = {:.3} ms", bytes/(ms*1e6), ms * mul as f64);
        Ok(ms * mul as f64)
    };
    for (name, f, soa) in [("r4_aos", f_m8_aos, false), ("r4_soa_u4", f_m8_soa, true)] {
        println!("  --- M=8 {name} ---");
        let s = prof_gemm8("qkv", &layers[0].qkv, d_xq8, d_qkv, f, soa, 36)?
              + prof_gemm8("ao",  &layers[0].ao,  d_ao_q8, d_ao, f, soa, 36)?
              + prof_gemm8("fg+fu", &layers[0].fg, d_xq8, d_fg, f, soa, 72)?
              + prof_gemm8("fd",  &layers[0].fd,  d_fq8, d_fd, f, soa, 36)?
              + prof_gemm8("lm_head", &embd, d_xq8, d_logits, f, soa, 1)?;
        println!("  => M=8 {name} GEMM sum = {s:.3} ms ({:.1} tok/s eq ceiling)", 8000.0 / s);
    }

    // Also test M=8 CUDA-Graph with r4_soa_u4!
    let clear_kv = || -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)
    };
    let build_g = |m: usize, nv_skip: usize, nv_embd: bool, use_soa8: bool| -> Result<spark_cuda::cuda::CuGraphExec, String> {
        ctx.capture_graph(|| {
            let (mut h_i, mut ffn_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
            let null_u64: u64 = 0; let mut prev_res: u64 = 0;
            let run_lin = |t: &T, dx: u64, dy: u64, is_q8: bool| -> Result<(), String> {
                let (mut ni, mut ki) = (t.n as i32, t.k as i32);
                if m == 1 {
                    if is_q8 { ctx.launch(f_q8_m1, ((t.n as u32).div_ceil(4),1,1), (128,1,1), 0, &mut [(&t.q80 as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void]) }
                    else { ctx.launch(f_m1_r4, ((t.n as u32).div_ceil(16),1,1), (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void]) }
                } else {
                    if use_soa8 {
                        let mut mi = m as i32;
                        ctx.launch(f_soa, (((m*(t.k/32)) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&dx as *const u64) as *mut c_void, (&d_xqs as *const u64) as *mut c_void, (&d_xds as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
                        ctx.launch(f_m8_soa, ((t.n as u32).div_ceil(16),1,1), (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&d_xqs as *const u64) as *mut c_void, (&d_xds as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])
                    } else {
                        let mut mi = m as i32;
                        ctx.launch(f_m8_aos, ((t.n as u32).div_ceil(16),1,1), (128,1,1), 0, &mut [(&t.fp4 as *const u64) as *mut c_void, (&t.e4 as *const u64) as *mut c_void, (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void])
                    }
                }
            };
            for (li, lw) in layers.iter().enumerate() {
                let is_q8 = nv_skip == 99 || (nv_skip > 0 && (li < nv_skip || li >= N_LAYERS - nv_skip));
                ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                if m == 8 && let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                    let mut si = slot as i32; ctx.launch(f_copy_li, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_li as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void])?;
                }
                run_lin(&lw.qkv, d_xq8, d_qkv, is_q8)?;
                ctx.launch(f_gate, (4, m as u32, 1), (128,1,1), 0, &mut [(&lw.gate as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
                let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta, mut stride_i, mut causal_i) = (lw.cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta, QKV_DIM as i32, 1i32);
                ctx.launch(f_rope_kv, (20, m as u32, 1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void])?;
                ctx.launch(f_attn_sp, (N_HEADS as u32, 8, m as u32), (32,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void])?;
                ctx.launch(f_attn_mg, (N_HEADS as u32, m as u32, 1), (32,1,1), 0, &mut [(&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
                run_lin(&lw.ao, d_ao_q8, d_ao, is_q8)?;
                ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                run_lin(&lw.fg, d_xq8, d_fg, is_q8)?; run_lin(&lw.fu, d_xq8, d_fu, is_q8)?;
                ctx.launch(f_geglu_p, ((((m*(FFN/32)) as u32)+3)/4,1,1), (128,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
                run_lin(&lw.fd, d_fq8, d_fd, is_q8)?; prev_res = d_fd;
            }
            ctx.launch(f_res_q81, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            run_lin(&embd, d_xq8, d_logits, !nv_embd)?;
            let (mut vi, mut np) = (VOCAB as i32, 256i32);
            ctx.launch(f_arg1, (256, m as u32, 1), (256,1,1), 0, &mut [(&d_logits as *const u64) as *mut c_void, (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&mut vi as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            ctx.launch(f_arg2, (m as u32,1,1), (32,1,1), 0, &mut [(&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&mut np as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            if m == 1 {
                let mut delta = 1i32;
                ctx.launch(f_inc_pos, (1,1,1), (1,1,1), 0, &mut [(&d_pos as *const u64) as *mut c_void, (&mut delta as *mut i32) as *mut c_void])?;
                if nv_embd { ctx.launch(f_next_nv, ((H as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&embd.fp4 as *const u64) as *mut c_void, (&embd.e4 as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&embd.g_w as *const f32) as *mut c_void])?; }
                else { ctx.launch(f_next_q8, ((H as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&embd.q80 as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void])?; }
            }
            Ok(())
        })
    };

    // Check M=8 SoA CUDA Graph!
    let g8_soa = build_g(8, 0, true, true)?;
    for _ in 0..5 { ctx.htod_async(d_pos, &0i32.to_le_bytes())?; ctx.launch_graph(g8_soa)?; } ctx.sync()?;
    ctx.record_event(ev_s)?; for _ in 0..50 { ctx.launch_graph(g8_soa)?; } ctx.record_event(ev_e)?; ctx.sync()?;
    let ms8_soa = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 50.0;
    println!("  ==> M=8 CUDA-Graph verify (r4_soa_u4): {ms8_soa:.3} ms/step | {:7.1} tok/s eq  ({:.2}x vs Q4_K_M prod 6.960ms!)", 8000.0/ms8_soa, 6.960/ms8_soa);

    // 2. Real Generation Quality A/B with OFFICIAL Spark-X2.6-4B chat template!
    let tok = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| e.to_string())?;
    let wrap = |u: &str| format!("<｜start▁of▁sentence｜><|System|>\nyou are a helpful assistant.<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|User|>{u}<｜end▁of▁sentence｜><｜start▁of▁sentence｜><|Bot|></think>");
    let prompts = [
        ("ZH_TECH", wrap("用简洁中文解释：为什么 NVIDIA SM89 消费级显卡可以用 INT8 Tensor Core 加速 NVFP4？")),
        ("RUST_CODE", wrap("Write a short Rust function `fn fast_gcd(mut a: u64, mut b: u64) -> u64` and explain it in one sentence.")),
        ("EN_REASON", wrap("A farmer has 17 sheep. All but 9 run away. How many sheep are left? Answer in one sentence.")),
    ];
    println!("\n=== 2. REAL CHAT-TEMPLATE GENERATION QUALITY A/B (Q8_0 exact vs NVFP4 configs) ===");
    for (cfg_name, skip, nv_e) in [
        ("Q8_0 EXACT",             99usize, false),
        ("NVFP4 all180 + nv_embd", 0,       true),
        ("NVFP4 all180 + q8_embd", 0,       false),
        ("NVFP4 skip4  + q8_embd", 4,       false),
    ] {
        let g = build_g(1, skip, nv_e, false)?;
        let emb_id = |tid: i32| -> Result<(), String> {
            ctx.htod_async(d_ids, &tid.to_le_bytes())?; let (mut hi, mut mi) = (H as i32, 1i32);
            if nv_e { ctx.launch(f_embd_nv, ((H as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&embd.fp4 as *const u64) as *mut c_void, (&embd.e4 as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&embd.g_w as *const f32) as *mut c_void]) }
            else { ctx.launch(f_embd_q8, ((H as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&embd.q80 as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void]) }
        };
        // Speed tg128
        clear_kv()?; emb_id(0)?; ctx.sync()?;
        ctx.record_event(ev_s)?; for _ in 0..128 { ctx.launch_graph(g)?; } ctx.record_event(ev_e)?; ctx.sync()?;
        let ms_tg = ctx.elapsed_ms(ev_s, ev_e)? as f64;
        println!("\n  --- {cfg_name} | M=1 tg128 = {:.3} ms/tok ({:.2} t/s) ---", ms_tg/128.0, 128000.0/ms_tg);
        for (tag, ptxt) in &prompts {
            let pids: Vec<i32> = tok.encode(ptxt.as_str(), false).map_err(|e| e.to_string())?.get_ids().iter().map(|&x| x as i32).collect();
            clear_kv()?; let mut last = 0i32;
            for (i, &id) in pids.iter().enumerate() { ctx.htod_async(d_pos, &(i as i32).to_le_bytes())?; emb_id(id)?; ctx.launch_graph(g)?; last = read_i32(&ctx, d_out_tok, 1)?[0]; }
            let mut out = vec![last];
            for _ in 0..95 { ctx.launch_graph(g)?; let nt = read_i32(&ctx, d_out_tok, 1)?[0]; out.push(nt); if nt == 1 { break; } }
            println!("    [{tag}] ({} tok) => {}", out.len(), tok.decode(&out.iter().map(|&x| x as u32).collect::<Vec<_>>(), true).unwrap_or_default().replace('\n', "\\n"));
        }
    }
    Ok(())
}
