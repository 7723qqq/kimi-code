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

const NVFP4_OPT_CU: &str = r#"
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
__device__ __forceinline__ uint16_t f32_to_fp16(float f) {
    uint16_t h; asm("cvt.rn.f16.f32 %0, %1;" : "=h"(h) : "f"(f)); return h;
}
__device__ __forceinline__ uint32_t f32x2_to_fp16x2(float a, float b) {
    uint32_t h2; asm("cvt.rn.f16x2.f32 %0, %1, %2;" : "=r"(h2) : "f"(b), "f"(a)); return h2;
}
__device__ __forceinline__ void fp16x2_to_f32x2(uint32_t h2, float& a, float& b) {
    a = fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
    b = fp16_to_f32((uint16_t)(h2 >> 16));
}
__device__ __forceinline__ float fast_exp2f(float x) {
    float r; asm("ex2.approx.f32 %0, %1;" : "=f"(r) : "f"(x)); return r;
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
extern "C" __global__ void embd_lookup_nvfp4(const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4, const int* __restrict__ ids, float* __restrict__ out, int H, int M, float g_w) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (m >= M || tid >= H) return;
    int tok = ids[m], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    out[(size_t)m * H + tid] = e2m1[(l & 1) ? (byte >> 4) : (byte & 15)] * sc;
}
extern "C" __global__ void copy_embd_next_nvfp4(const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4, const int* __restrict__ tok_ptr, float* __restrict__ out, int H, float g_w) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (tid >= H) return;
    int tok = tok_ptr[0], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    out[tid] = e2m1[(l & 1) ? (byte >> 4) : (byte & 15)] * sc;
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
// Optimized Non-GEMM Kernels
// =========================================================================

// 1. Single-pass register-cached res_add_rmsnorm_quant_q8_1 (H=2560, 256 thr = 10 elems/thr!)
// Zero second global read of xr or rr! Also skips writing y_f32 when null.
extern "C" __global__ __launch_bounds__(256) void res_add_rmsnorm_q81_opt(
    float* __restrict__ x,
    const float* __restrict__ res,
    const float* __restrict__ w,
    float* __restrict__ y_f32,
    BlockQ8_1* __restrict__ y_q8,
    int H, int M, float eps
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * H;
    const float* rr = res ? (res + (size_t)m * H) : nullptr;
    float reg[10];
    float ss = 0.0f;
    #pragma unroll
    for (int k = 0; k < 10; ++k) {
        int i = ((wid + k * 8) << 5) + lane;
        float v = xr[i];
        if (rr) { v += rr[i]; xr[i] = v; }
        reg[k] = v;
        ss = fmaf(v, v, ss);
    }
    ss = warp_sum(ss);
    __shared__ float smem[8];
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v * (1.0f / 2560.0f) + eps);
    }
    __syncthreads();
    float scale = smem[0];
    #pragma unroll
    for (int k = 0; k < 10; ++k) {
        int b = wid + k * 8;
        int i = (b << 5) + lane;
        float v = reg[k] * scale * __ldg(&w[i]);
        if (y_f32) y_f32[(size_t)m * H + i] = v;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax * (1.0f / 127.0f);
        float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint32_t qb = (uint32_t)(uint8_t)(int8_t)q;
        int base = lane & ~3;
        int packed = (int)__shfl_sync(0xffffffffu, qb, base + 0)
                   | ((int)__shfl_sync(0xffffffffu, qb, base + 1) << 8)
                   | ((int)__shfl_sync(0xffffffffu, qb, base + 2) << 16)
                   | ((int)__shfl_sync(0xffffffffu, qb, base + 3) << 24);
        BlockQ8_1* dst = &y_q8[(size_t)m * 80 + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
    }
}

// 1b. Same but 1024 threads? No, H=2560/32=80 warps, test 512 thr (16 warps -> 5 elems/thr, more latency hiding!)
extern "C" __global__ __launch_bounds__(512) void res_add_rmsnorm_q81_512(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, BlockQ8_1* __restrict__ y_q8, int H, int M, float eps
) {
    int m = blockIdx.x; if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * H;
    const float* rr = res ? (res + (size_t)m * H) : nullptr;
    float reg[5]; float ss = 0.0f;
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int i = ((wid + k * 16) << 5) + lane;
        float v = xr[i];
        if (rr) { v += rr[i]; xr[i] = v; }
        reg[k] = v;
        ss = fmaf(v, v, ss);
    }
    ss = warp_sum(ss);
    __shared__ float smem[16];
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v * (1.0f / 2560.0f) + eps);
    }
    __syncthreads();
    float scale = smem[0];
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int b = wid + k * 16; int i = (b << 5) + lane;
        float v = reg[k] * scale * __ldg(&w[i]);
        if (y_f32) y_f32[(size_t)m * H + i] = v;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id); if (q > 127) q = 127; if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint32_t qb = (uint32_t)(uint8_t)(int8_t)q; int base = lane & ~3;
        int packed = (int)__shfl_sync(0xffffffffu, qb, base) | ((int)__shfl_sync(0xffffffffu, qb, base+1)<<8)
                   | ((int)__shfl_sync(0xffffffffu, qb, base+2)<<16) | ((int)__shfl_sync(0xffffffffu, qb, base+3)<<24);
        BlockQ8_1* dst = &y_q8[(size_t)m * 80 + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
    }
}

// 2. Fast fused gate_proj_sigmoid_q80_dp4a + rope_kv_write_f16 (precomputed inv_freq!)
//    Kills 36 launches/step AND eliminates all 92,160 powf() calls/step AND uses dp4a on d_xq8!
extern "C" __global__ void precompute_rope_inv_freq(float* __restrict__ inv_s, float* __restrict__ inv_f) {
    int i = threadIdx.x;
    if (i < 128) inv_s[i] = 1.0f / powf(10000.0f, (float)(i * 2) / 256.0f);
    if (i < 32)  inv_f[i] = 1.0f / powf(5000000.0f, (float)(i * 2) / 64.0f);
}

extern "C" __global__ __launch_bounds__(256) void rope_kv_and_gate_q80_fused(
    float* __restrict__ QKV,
    uint16_t* __restrict__ K_cache,
    uint16_t* __restrict__ V_cache,
    const uint8_t* __restrict__ W_gate_q80,
    const BlockQ8_1* __restrict__ X_q8,
    float* __restrict__ G_out,
    const float* __restrict__ inv_freq,
    const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int rope_dim
) {
    int m = blockIdx.y;
    int bid = blockIdx.x; // 0..15=Q, 16..19=KV, 20..23=gate(4 warps each = 16 heads)
    if (m >= M) return;
    if (bid < 20) {
        int tid = threadIdx.x;
        int pos = *pos_ptr + m;
        int half_rd = rope_dim >> 1;
        float* row = QKV + (size_t)m * 6144;
        if (bid < 16) {
            if (tid < half_rd) {
                float* qh = row + bid * 256;
                float ang = (float)pos * __ldg(&inv_freq[tid]);
                float cs, sn; __sincosf(ang, &sn, &cs);
                float x1 = qh[tid], x2 = qh[tid + half_rd];
                qh[tid]           = fmaf(x1, cs, -x2 * sn);
                qh[tid + half_rd] = fmaf(x2, cs,  x1 * sn);
            }
        } else {
            int kh = bid - 16;
            int slot = is_sliding ? (pos & (cap - 1)) : pos;
            float* kh_ptr = row + 4096 + kh * 256;
            float* vh_ptr = row + 5120 + kh * 256;
            uint16_t* kc = K_cache + (size_t)slot * 1024 + kh * 256;
            uint16_t* vc = V_cache + (size_t)slot * 1024 + kh * 256;
            if (tid < half_rd) {
                float ang = (float)pos * __ldg(&inv_freq[tid]);
                float cs, sn; __sincosf(ang, &sn, &cs);
                float x1 = kh_ptr[tid], x2 = kh_ptr[tid + half_rd];
                kc[tid]           = f32_to_fp16(fmaf(x1, cs, -x2 * sn));
                kc[tid + half_rd] = f32_to_fp16(fmaf(x2, cs,  x1 * sn));
            } else if (tid >= rope_dim) {
                kc[tid] = f32_to_fp16(kh_ptr[tid]);
            }
            vc[tid] = f32_to_fp16(vh_ptr[tid]);
        }
    } else {
        // Gate proj via dp4a on X_q8 [M, 80 blocks]! 16 heads total across 4 CTAs (4 warps used per CTA)
        int wid = threadIdx.x >> 5;
        int lane = threadIdx.x & 31;
        if (wid >= 4) return;
        int nh = (bid - 20) * 4 + wid;
        if (nh >= 16) return;
        float acc = 0.0f;
        const int nb32 = 80;
        for (int b = lane; b < nb32; b += 32) {
            const uint8_t* bp = W_gate_q80 + ((size_t)nh * nb32 + b) * 34;
            float wd = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
            const BlockQ8_1* xb = &X_q8[(size_t)m * nb32 + b];
            float xd = __ldg(&xb->d);
            int s = 0;
            #pragma unroll
            for (int i = 0; i < 8; ++i) {
                const uint8_t* q = bp + 2 + i * 4;
                int wq = (int)((uint32_t)q[0] | ((uint32_t)q[1] << 8) | ((uint32_t)q[2] << 16) | ((uint32_t)q[3] << 24));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(wq), "r"(__ldg(&xb->qs[i])), "r"(s));
            }
            acc = fmaf(wd * xd, (float)s, acc);
        }
        acc = warp_sum(acc);
        if (lane == 0) G_out[(size_t)m * 16 + nh] = 1.0f / (1.0f + fast_exp2f(-acc * 1.4426950408889634f));
    }
}

// 2b. Standalone fast rope_kv_write_f16 (precomputed inv_freq + half2 V store)
extern "C" __global__ __launch_bounds__(256) void rope_kv_write_opt(
    float* __restrict__ QKV, uint16_t* __restrict__ K_cache, uint16_t* __restrict__ V_cache,
    const float* __restrict__ inv_freq, const int* __restrict__ pos_ptr, int M, int cap, int is_sliding, int rope_dim
) {
    int m = blockIdx.y, h = blockIdx.x, tid = threadIdx.x;
    if (m >= M) return;
    int pos = *pos_ptr + m, half_rd = rope_dim >> 1;
    float* row = QKV + (size_t)m * 6144;
    if (h < 16) {
        if (tid < half_rd) {
            float* qh = row + h * 256;
            float ang = (float)pos * __ldg(&inv_freq[tid]);
            float cs, sn; __sincosf(ang, &sn, &cs);
            float x1 = qh[tid], x2 = qh[tid + half_rd];
            qh[tid] = fmaf(x1, cs, -x2 * sn); qh[tid + half_rd] = fmaf(x2, cs, x1 * sn);
        }
    } else {
        int kh = h - 16, slot = is_sliding ? (pos & (cap - 1)) : pos;
        float* kh_ptr = row + 4096 + kh * 256; float* vh_ptr = row + 5120 + kh * 256;
        uint16_t* kc = K_cache + (size_t)slot * 1024 + kh * 256;
        uint16_t* vc = V_cache + (size_t)slot * 1024 + kh * 256;
        if (tid < half_rd) {
            float ang = (float)pos * __ldg(&inv_freq[tid]);
            float cs, sn; __sincosf(ang, &sn, &cs);
            float x1 = kh_ptr[tid], x2 = kh_ptr[tid + half_rd];
            kc[tid] = f32_to_fp16(fmaf(x1, cs, -x2 * sn));
            kc[tid + half_rd] = f32_to_fp16(fmaf(x2, cs, x1 * sn));
        } else if (tid >= rope_dim) kc[tid] = f32_to_fp16(kh_ptr[tid]);
        vc[tid] = f32_to_fp16(vh_ptr[tid]);
    }
}

// 2c. Gate proj dp4a standalone (for comparison vs gate_proj_sigmoid_q80)
extern "C" __global__ __launch_bounds__(128) void gate_proj_sigmoid_q80_dp4a(
    const uint8_t* __restrict__ W_q80, const BlockQ8_1* __restrict__ X_q8, float* __restrict__ G_out, int M
) {
    int m = blockIdx.y, wid = threadIdx.x >> 5, lane = threadIdx.x & 31, nh = blockIdx.x * 4 + wid;
    if (m >= M || nh >= 16) return;
    float acc = 0.0f; const int nb32 = 80;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)nh * nb32 + b) * 34;
        float wd = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const BlockQ8_1* xb = &X_q8[(size_t)m * nb32 + b];
        float xd = __ldg(&xb->d); int s = 0;
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            const uint8_t* q = bp + 2 + i * 4;
            int wq = (int)((uint32_t)q[0] | ((uint32_t)q[1] << 8) | ((uint32_t)q[2] << 16) | ((uint32_t)q[3] << 24));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(wq), "r"(__ldg(&xb->qs[i])), "r"(s));
        }
        acc = fmaf(wd * xd, (float)s, acc);
    }
    acc = warp_sum(acc);
    if (lane == 0) G_out[(size_t)m * 16 + nh] = 1.0f / (1.0f + fast_exp2f(-acc * 1.4426950408889634f));
}

// 3a. Single-launch FlashDecoding GQA with 8 warps/head merging in SMEM (ZERO part_acc DRAM!)
//     grid = (16, M), block = 256 (8 warps per (qh, m)).
template<int NW>
__device__ __forceinline__ void attn_gqa_smem_impl(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate, BlockQ8_1* __restrict__ out_q8, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, m = blockIdx.y;
    if (m >= M) return;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31, kvh = qh >> 2;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    // Scale folded with LOG2E so we can use single-instruction ex2.approx.f32!
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0 = qa.x * scale_log2, q1 = qa.y * scale_log2, q2 = qa.z * scale_log2, q3 = qa.w * scale_log2;
    float q4 = qb.x * scale_log2, q5 = qb.y * scale_log2, q6 = qb.z * scale_log2, q7 = qb.w * scale_log2;

    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0;
    float m_run = -1e30f, l_run = 0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    for (int p = start_p + wid; p < end_p; p += NW) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * 1024 + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * 1024 + kvh_off));
        float k0,k1,k2,k3,k4,k5,k6,k7;
        fp16x2_to_f32x2(kv.x, k0, k1); fp16x2_to_f32x2(kv.y, k2, k3);
        fp16x2_to_f32x2(kv.z, k4, k5); fp16x2_to_f32x2(kv.w, k6, k7);
        float dot = fmaf(q0, k0, fmaf(q1, k1, fmaf(q2, k2, fmaf(q3, k3,
                    fmaf(q4, k4, fmaf(q5, k5, fmaf(q6, k6, q7 * k7)))))));
        dot = __shfl_sync(0xffffffffu, warp_sum(dot), 0);
        float m_new = fmaxf(m_run, dot);
        float alpha = fast_exp2f(m_run - m_new);
        float beta  = fast_exp2f(dot - m_new);
        l_run = fmaf(l_run, alpha, beta);
        float v0,v1,v2,v3,v4,v5,v6,v7;
        fp16x2_to_f32x2(vv.x, v0, v1); fp16x2_to_f32x2(vv.y, v2, v3);
        fp16x2_to_f32x2(vv.z, v4, v5); fp16x2_to_f32x2(vv.w, v6, v7);
        a0 = fmaf(a0, alpha, beta * v0); a1 = fmaf(a1, alpha, beta * v1);
        a2 = fmaf(a2, alpha, beta * v2); a3 = fmaf(a3, alpha, beta * v3);
        a4 = fmaf(a4, alpha, beta * v4); a5 = fmaf(a5, alpha, beta * v5);
        a6 = fmaf(a6, alpha, beta * v6); a7 = fmaf(a7, alpha, beta * v7);
        m_run = m_new;
    }
    __shared__ float sm_m[NW];
    __shared__ float sm_l[NW];
    __shared__ float4 sm_a[NW][64]; // 8 * 64 * 16 = 8 KiB
    if (lane == 0) { sm_m[wid] = m_run; sm_l[wid] = l_run; }
    sm_a[wid][lane * 2 + 0] = make_float4(a0, a1, a2, a3);
    sm_a[wid][lane * 2 + 1] = make_float4(a4, a5, a6, a7);
    __syncthreads();
    if (wid == 0) {
        float m_max = -1e30f;
        #pragma unroll
        for (int s = 0; s < NW; ++s) if (sm_l[s] > 0.0f) m_max = fmaxf(m_max, sm_m[s]);
        float l_tot = 0.0f;
        float c0=0,c1=0,c2=0,c3=0,c4=0,c5=0,c6=0,c7=0;
        #pragma unroll
        for (int s = 0; s < NW; ++s) {
            float ls = sm_l[s];
            if (ls > 0.0f) {
                float w = fast_exp2f(sm_m[s] - m_max);
                l_tot = fmaf(w, ls, l_tot);
                float4 p0 = sm_a[s][lane * 2 + 0], p1 = sm_a[s][lane * 2 + 1];
                c0 = fmaf(w, p0.x, c0); c1 = fmaf(w, p0.y, c1); c2 = fmaf(w, p0.z, c2); c3 = fmaf(w, p0.w, c3);
                c4 = fmaf(w, p1.x, c4); c5 = fmaf(w, p1.y, c5); c6 = fmaf(w, p1.z, c6); c7 = fmaf(w, p1.w, c7);
            }
        }
        float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(l_tot, 1e-30f);
        float vo[8] = { c0*inv_l, c1*inv_l, c2*inv_l, c3*inv_l, c4*inv_l, c5*inv_l, c6*inv_l, c7*inv_l };
        float amax = 0.0f;
        #pragma unroll
        for (int i = 0; i < 8; ++i) amax = fmaxf(amax, fabsf(vo[i]));
        amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
        amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
        float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q[8]; int qs_sum = 0;
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            int qi = __float2int_rn(vo[i] * id); if (qi > 127) qi = 127; if (qi < -127) qi = -127;
            q[i] = qi; qs_sum += qi;
        }
        qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
        qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
        int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1])<<8) | (((uint8_t)(int8_t)q[2])<<16) | (((uint8_t)(int8_t)q[3])<<24);
        int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5])<<8) | (((uint8_t)(int8_t)q[6])<<16) | (((uint8_t)(int8_t)q[7])<<24);
        BlockQ8_1* dst = &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)];
        int sub = lane & 3;
        dst->qs[sub * 2 + 0] = p0; dst->qs[sub * 2 + 1] = p1;
        if (sub == 0) { dst->d = d; dst->s = d * (float)qs_sum; }
    }
}
extern "C" __global__ __launch_bounds__(256) void attn_gqa_smem_8w(const float* q, const uint16_t* k, const uint16_t* v, const float* g, BlockQ8_1* o, const int* p, int M, int cap, int sl, int win) { attn_gqa_smem_impl<8>(q,k,v,g,o,p,M,cap,sl,win); }
extern "C" __global__ __launch_bounds__(128) void attn_gqa_smem_4w(const float* q, const uint16_t* k, const uint16_t* v, const float* g, BlockQ8_1* o, const int* p, int M, int cap, int sl, int win) { attn_gqa_smem_impl<4>(q,k,v,g,o,p,M,cap,sl,win); }

// 3b. Split-K optimized (ex2.approx + float4 Q/part_acc) for long-ctx M=1 saturation across 66 SMs!
#define OPT_SPLITS 8
extern "C" __global__ __launch_bounds__(32) void attn_splitk_part_opt(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    float* __restrict__ part_acc, float* __restrict__ part_m, float* __restrict__ part_l,
    const int* __restrict__ pos_ptr, int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, sp = blockIdx.y, m = blockIdx.z, lane = threadIdx.x;
    if (m >= M) return;
    const int kvh = qh >> 2, pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const int total = end_p - start_p;
    const int chunk = (total + OPT_SPLITS - 1) / OPT_SPLITS;
    const int p0 = start_p + sp * chunk, p1 = min(end_p, p0 + chunk);
    const size_t ml_idx = ((size_t)m * 16 + qh) * OPT_SPLITS + sp;
    if (p0 >= p1) { if (lane == 0) { part_m[ml_idx] = -1e30f; part_l[ml_idx] = 0.0f; } return; }
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2,q1=qa.y*scale_log2,q2=qa.z*scale_log2,q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2,q5=qb.y*scale_log2,q6=qb.z*scale_log2,q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    for (int p = p0; p < p1; ++p) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * 1024 + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * 1024 + kvh_off));
        float k0,k1,k2,k3,k4,k5,k6,k7;
        fp16x2_to_f32x2(kv.x, k0, k1); fp16x2_to_f32x2(kv.y, k2, k3);
        fp16x2_to_f32x2(kv.z, k4, k5); fp16x2_to_f32x2(kv.w, k6, k7);
        float dot = fmaf(q0,k0,fmaf(q1,k1,fmaf(q2,k2,fmaf(q3,k3,fmaf(q4,k4,fmaf(q5,k5,fmaf(q6,k6,q7*k7)))))));
        dot = __shfl_sync(0xffffffffu, warp_sum(dot), 0);
        float m_new = fmaxf(m_run, dot);
        float alpha = fast_exp2f(m_run - m_new), beta = fast_exp2f(dot - m_new);
        l_run = fmaf(l_run, alpha, beta);
        float v0,v1,v2,v3,v4,v5,v6,v7;
        fp16x2_to_f32x2(vv.x, v0, v1); fp16x2_to_f32x2(vv.y, v2, v3);
        fp16x2_to_f32x2(vv.z, v4, v5); fp16x2_to_f32x2(vv.w, v6, v7);
        a0=fmaf(a0,alpha,beta*v0); a1=fmaf(a1,alpha,beta*v1); a2=fmaf(a2,alpha,beta*v2); a3=fmaf(a3,alpha,beta*v3);
        a4=fmaf(a4,alpha,beta*v4); a5=fmaf(a5,alpha,beta*v5); a6=fmaf(a6,alpha,beta*v6); a7=fmaf(a7,alpha,beta*v7);
        m_run = m_new;
    }
    float4* ap = (float4*)(part_acc + ml_idx * 256 + lane * 8);
    ap[0] = make_float4(a0,a1,a2,a3); ap[1] = make_float4(a4,a5,a6,a7);
    if (lane == 0) { part_m[ml_idx] = m_run; part_l[ml_idx] = l_run; }
}
extern "C" __global__ __launch_bounds__(32) void attn_splitk_merge_opt(
    const float* __restrict__ part_acc, const float* __restrict__ part_m, const float* __restrict__ part_l,
    const float* __restrict__ gate, BlockQ8_1* __restrict__ out_q8, int M
) {
    const int qh = blockIdx.x, m = blockIdx.y, lane = threadIdx.x; if (m >= M) return;
    const size_t base = ((size_t)m * 16 + qh) * OPT_SPLITS;
    float m_max = -1e30f;
    #pragma unroll
    for (int s = 0; s < OPT_SPLITS; ++s) if (part_l[base + s] > 0.0f) m_max = fmaxf(m_max, part_m[base + s]);
    float l_tot = 0.0f, a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0;
    #pragma unroll
    for (int s = 0; s < OPT_SPLITS; ++s) {
        float ls = part_l[base + s];
        if (ls > 0.0f) {
            float w = fast_exp2f(part_m[base + s] - m_max);
            l_tot = fmaf(w, ls, l_tot);
            const float4* ap = (const float4*)(part_acc + (base + s) * 256 + lane * 8);
            float4 p0 = __ldg(&ap[0]), p1 = __ldg(&ap[1]);
            a0=fmaf(w,p0.x,a0); a1=fmaf(w,p0.y,a1); a2=fmaf(w,p0.z,a2); a3=fmaf(w,p0.w,a3);
            a4=fmaf(w,p1.x,a4); a5=fmaf(w,p1.y,a5); a6=fmaf(w,p1.z,a6); a7=fmaf(w,p1.w,a7);
        }
    }
    float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(l_tot, 1e-30f);
    float vo[8] = { a0*inv_l,a1*inv_l,a2*inv_l,a3*inv_l,a4*inv_l,a5*inv_l,a6*inv_l,a7*inv_l };
    float amax = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) amax = fmaxf(amax, fabsf(vo[i]));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8]; int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) { int qi = __float2int_rn(vo[i] * id); if (qi > 127) qi = 127; if (qi < -127) qi = -127; q[i] = qi; qs_sum += qi; }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1])<<8) | (((uint8_t)(int8_t)q[2])<<16) | (((uint8_t)(int8_t)q[3])<<24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5])<<8) | (((uint8_t)(int8_t)q[6])<<16) | (((uint8_t)(int8_t)q[7])<<24);
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)];
    int sub = lane & 3;
    dst->qs[sub * 2 + 0] = p0; dst->qs[sub * 2 + 1] = p1;
    if (sub == 0) { dst->d = d; dst->s = d * (float)qs_sum; }
}

// 4. Vectorized GeGLU (tanh-fast gelu using ex2.approx vs exact erff) + float4 Q8_1
// Note: tanhf(x) = (1 - ex2(-2*log2e*x)) / (1 + ex2(-2*log2e*x))
// Wait: measure exact erff vs tanh-approx!
extern "C" __global__ __launch_bounds__(256) void geglu_q81_erff_vec(
    const float* __restrict__ gate, const float* __restrict__ up, BlockQ8_1* __restrict__ out_q8, int H, int M
) {
    int nb = H >> 5, idx = blockIdx.x * 8 + (threadIdx.x >> 5), lane = threadIdx.x & 31;
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb, off = (b << 5) + lane;
    float g = __ldg(&gate[(size_t)m * H + off]), u = __ldg(&up[(size_t)m * H + off]);
    float v = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
    float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id); if (q > 127) q = 127; if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint32_t qb = (uint32_t)(uint8_t)(int8_t)q; int base = lane & ~3;
    int packed = (int)__shfl_sync(0xffffffffu, qb, base) | ((int)__shfl_sync(0xffffffffu, qb, base+1)<<8)
               | ((int)__shfl_sync(0xffffffffu, qb, base+2)<<16) | ((int)__shfl_sync(0xffffffffu, qb, base+3)<<24);
    BlockQ8_1* dst = &out_q8[idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
}

extern "C" __global__ __launch_bounds__(256) void geglu_q81_fast_tanh(
    const float* __restrict__ gate, const float* __restrict__ up, BlockQ8_1* __restrict__ out_q8, int H, int M
) {
    // 1 warp processes 4 BlockQ8_1 (128 elems) using float4 loads? Test 1 warp = 1 block first + fast ex2 tanh
    int nb = H >> 5, idx = blockIdx.x * 8 + (threadIdx.x >> 5), lane = threadIdx.x & 31;
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb, off = (b << 5) + lane;
    float g = __ldg(&gate[(size_t)m * H + off]), u = __ldg(&up[(size_t)m * H + off]);
    float t = 0.7978845608f * (g + 0.044715f * g * g * g);
    // sigmoid(2t) = 1 / (1 + exp(-2t)) -> 0.5*g*(1+tanh(t)) = g * sigmoid(2t)!
    float sig = 1.0f / (1.0f + fast_exp2f(-2.8853900817779268f * t));
    float v = g * sig * u;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
    float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id); if (q > 127) q = 127; if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint32_t qb = (uint32_t)(uint8_t)(int8_t)q; int base = lane & ~3;
    int packed = (int)__shfl_sync(0xffffffffu, qb, base) | ((int)__shfl_sync(0xffffffffu, qb, base+1)<<8)
               | ((int)__shfl_sync(0xffffffffu, qb, base+2)<<16) | ((int)__shfl_sync(0xffffffffu, qb, base+3)<<24);
    BlockQ8_1* dst = &out_q8[idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
}

// 5. Vectorized argmax stage 1 (float4!)
extern "C" __global__ __launch_bounds__(256) void argmax_s1_f4(
    const float* __restrict__ logits, float* __restrict__ part_val, int* __restrict__ part_idx, int V, int M
) {
    int m = blockIdx.y; if (m >= M) return;
    int tid = threadIdx.x, bid = blockIdx.x, V4 = V >> 2;
    const float4* row4 = (const float4*)(logits + (size_t)m * V);
    float bv = -1e30f; int bi = 0;
    for (int i = bid * 256 + tid; i < V4; i += gridDim.x * 256) {
        float4 v = __ldg(&row4[i]); int b = i << 2;
        if (v.x > bv) { bv = v.x; bi = b + 0; }
        if (v.y > bv) { bv = v.y; bi = b + 1; }
        if (v.z > bv) { bv = v.z; bi = b + 2; }
        if (v.w > bv) { bv = v.w; bi = b + 3; }
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, bv, off); int oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (ov > bv) { bv = ov; bi = oi; }
    }
    __shared__ float sv[8]; __shared__ int si[8]; int wid = tid >> 5, lane = tid & 31;
    if (lane == 0) { sv[wid] = bv; si[wid] = bi; } __syncthreads();
    if (wid == 0) {
        float cv = (lane < 8) ? sv[lane] : -1e30f; int ci = (lane < 8) ? si[lane] : 0;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, cv, off); int oi = __shfl_down_sync(0xffffffffu, ci, off);
            if (ov > cv) { cv = ov; ci = oi; }
        }
        if (lane == 0) { part_val[(size_t)m * gridDim.x + bid] = cv; part_idx[(size_t)m * gridDim.x + bid] = ci; }
    }
}

// =========================================================================
// NVFP4 M=1 and M=8 Decode Kernels (exact same verified math, 6op / lop3)
// =========================================================================
template<int RPT, bool USE_6OP>
__device__ __forceinline__ void nvfp4_m1_aos_impl(const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2, const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, float g_w) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31, r0 = wid * RPT;
    if (r0 >= N) return;
    float acc[RPT] = {};
    for (int b = lane; b < nb32; b += 32) {
        const BlockQ8_1* xb = &X[b]; float xd = __ldg(&xb->d); int xq[8];
        #pragma unroll
        for (int i = 0; i < 8; ++i) xq[i] = __ldg(&xb->qs[i]);
        #pragma unroll
        for (int rr = 0; rr < RPT; ++rr) {
            int row = r0 + rr; uint4 fv = __ldg(&W_fp4[(size_t)row * nb32 + b]); uint16_t ep = __ldg(&W_e4x2[(size_t)row * nb32 + b]);
            uint4 w0, w1; if constexpr (USE_6OP) decode_u4_to_s8_6op(fv, w0, w1); else decode_u4_to_s8_lop3(fv, w0, w1);
            float wl, wh; e4m3x2_to_f32x2(ep, wl, wh); int s0=0,s1=0;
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
    for (int rr = 0; rr < RPT; ++rr) { float v = warp_sum(acc[rr]); if (lane == 0) Y[r0 + rr] = v * ep; }
}
extern "C" __global__ __launch_bounds__(128) void nv_m1_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nvfp4_m1_aos_impl<4,true>(a,b,x,y,N,K,gw); }

// Fused M=1 nvfp4_m1 + argmax? No, test nv_m1_r2_6op, nv_m1_r1_6op too!
extern "C" __global__ __launch_bounds__(128) void nv_m1_r2_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nvfp4_m1_aos_impl<2,true>(a,b,x,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m1_r8_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nvfp4_m1_aos_impl<8,true>(a,b,x,y,N,K,gw); }

// M=1 specialized: fuse `nv_m1_r4_6op` + skip `y_f32`!
// M=8 kernel (4 rows/warp, lop3/6op)
template<int RPT, bool USE_6OP>
__device__ __forceinline__ void nvfp4_m8_aos_impl(const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2, const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M, float g_w) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31, r0 = wid * RPT;
    if (r0 >= N) return;
    float acc[RPT][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        int xq[8][8]; float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) { const BlockQ8_1* xb = &X[(size_t)m * nb32 + b]; xd[m] = __ldg(&xb->d);
            #pragma unroll
            for (int i = 0; i < 8; ++i) xq[m][i] = __ldg(&xb->qs[i]); }
        #pragma unroll
        for (int rr = 0; rr < RPT; ++rr) {
            int row = r0 + rr; uint4 fv = __ldg(&W_fp4[(size_t)row * nb32 + b]); uint16_t ep = __ldg(&W_e4x2[(size_t)row * nb32 + b]);
            uint4 w0, w1; if constexpr (USE_6OP) decode_u4_to_s8_6op(fv, w0, w1); else decode_u4_to_s8_lop3(fv, w0, w1);
            float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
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
    for (int rr = 0; rr < RPT; ++rr)
        #pragma unroll
        for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[rr][m]); if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * ep; }
}
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_lop3(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, int M, float gw) { nvfp4_m8_aos_impl<4,false>(a,b,x,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, int M, float gw) { nvfp4_m8_aos_impl<4,true>(a,b,x,y,N,K,M,gw); }

// Fast fused NVFP4 M=8 using `fg`+`fu`? Wait: also test `nv_m1_r4_6op_f` where `out_q8` comes from fused res_add_rmsnorm!
// Wait: first test `nv_fused_ffn_m1_6op` with `6op`!
extern "C" __global__ __launch_bounds__(256) void nv_fused_ffn_m1_6op(
    const uint4* __restrict__ Wg_f, const uint16_t* __restrict__ Wg_e, float gw_g,
    const uint4* __restrict__ Wu_f, const uint16_t* __restrict__ Wu_e, float gw_u,
    const BlockQ8_1* __restrict__ X, BlockQ8_1* __restrict__ out_q8,
    int FFN, int H
) {
    int nb32 = H >> 5, wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    int ch0 = blockIdx.x * 32 + wid * 4;
    float ag[4] = {}, au[4] = {};
    for (int b = lane; b < nb32; b += 32) {
        const BlockQ8_1* xb = &X[b]; float xd = __ldg(&xb->d); int xq[8];
        #pragma unroll
        for (int i = 0; i < 8; ++i) xq[i] = __ldg(&xb->qs[i]);
        #pragma unroll
        for (int r = 0; r < 4; ++r) {
            int row = ch0 + r;
            uint4 fg = __ldg(&Wg_f[(size_t)row * nb32 + b]); uint16_t eg = __ldg(&Wg_e[(size_t)row * nb32 + b]);
            uint4 g0, g1; decode_u4_to_s8_6op(fg, g0, g1); float gl, gh; e4m3x2_to_f32x2(eg, gl, gh);
            int s0=0,s1=0;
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
            uint4 u0, u1; decode_u4_to_s8_6op(fu, u0, u1); float ul, uh; e4m3x2_to_f32x2(eu, ul, uh);
            int t0=0,t1=0;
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
        float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
        float sq = warp_sum((float)q);
        BlockQ8_1* dst = &out_q8[blockIdx.x];
        if (lane == 0) { dst->d = d; dst->s = d * sq; }
        uint32_t qb = (uint32_t)(uint8_t)(int8_t)q; int base = lane & ~3;
        uint32_t pk = __shfl_sync(0xffffffffu, qb, base) | (__shfl_sync(0xffffffffu, qb, base+1)<<8)
                    | (__shfl_sync(0xffffffffu, qb, base+2)<<16) | (__shfl_sync(0xffffffffu, qb, base+3)<<24);
        if ((lane & 3) == 0) dst->qs[lane >> 2] = (int)pk;
    }
}
"#;

struct NvTensor { fp4_rm: u64, e4_rm: u64, g_w: f32, n_out: usize, k_in: usize }
struct NvLayer {
    attn_norm: u64, qkv: NvTensor, gate_q80: u64, ao: NvTensor,
    ffn_norm: u64, fg: NvTensor, fu: NvTensor, fd: NvTensor,
    is_sliding: bool, rope_dim: i32, rope_theta: f32,
    k_cache: u64, v_cache: u64, cache_cap: usize,
}

fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn read_i32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<i32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn read_u8(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; n]; ctx.dtoh_sync(&mut b, ptr)?; Ok(b)
}
fn max_abs_f32(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max)
}
fn max_abs_q81_i8(a: &[u8], b: &[u8]) -> (f32, i32) {
    assert_eq!(a.len(), b.len());
    let mut md = 0.0f32; let mut mq = 0i32;
    for (ca, cb) in a.chunks_exact(40).zip(b.chunks_exact(40)) {
        let da = f32::from_le_bytes(ca[0..4].try_into().unwrap());
        let db = f32::from_le_bytes(cb[0..4].try_into().unwrap());
        md = md.max((da - db).abs());
        for i in 8..40 { mq = mq.max(((ca[i] as i8 as i32) - (cb[i] as i8 as i32)).abs()); }
    }
    (md, mq)
}

fn time_graph(ctx: &CudaContext, ev_s: spark_cuda::cuda::CuEvent, ev_e: spark_cuda::cuda::CuEvent, g: spark_cuda::cuda::CuGraphExec, warm: usize, iters: usize) -> Result<f32, String> {
    for _ in 0..warm { ctx.launch_graph(g)?; }
    ctx.sync()?;
    ctx.record_event(ev_s)?;
    for _ in 0..iters { ctx.launch_graph(g)?; }
    ctx.record_event(ev_e)?;
    ctx.sync()?;
    Ok(ctx.elapsed_ms(ev_s, ev_e)? / iters as f32)
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-nongemm-opt")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_res_base = ctx.get_fn(m_base, "res_add_rmsnorm_quant_q8_1")?;
    let f_rope_base = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_sp_base = ctx.get_fn(m_base, "attn_gqa_splitk_part")?;
    let f_mg_base = ctx.get_fn(m_base, "attn_gqa_splitk_merge_q8_1")?;
    let f_geglu_base = ctx.get_fn(m_base, "geglu_tanh_quant_q8_1")?;
    let f_copy_li = ctx.get_fn(m_base, "copy_layer_inp")?;
    let f_arg1_base = ctx.get_fn(m_base, "argmax_f32_stage1")?;
    let f_arg2 = ctx.get_fn(m_base, "argmax_f32_stage2")?;
    let f_inc_pos = ctx.get_fn(m_base, "inc_pos_scalar")?;

    let m_nv = ctx.compile_module(NVFP4_OPT_CU, "nvfp4_opt.cu", &arch)?;
    let f_amax = ctx.get_fn(m_nv, "amax_q80")?;
    let f_to_nv = ctx.get_fn(m_nv, "q80_to_nvfp4_rm")?;
    let f_embd_nv = ctx.get_fn(m_nv, "embd_lookup_nvfp4")?;
    let f_embd_next = ctx.get_fn(m_nv, "copy_embd_next_nvfp4")?;
    let f_gate_base = ctx.get_fn(m_nv, "gate_proj_sigmoid_q80")?;
    let f_pre_inv = ctx.get_fn(m_nv, "precompute_rope_inv_freq")?;
    let f_res_opt = ctx.get_fn(m_nv, "res_add_rmsnorm_q81_opt")?;
    let f_res_512 = ctx.get_fn(m_nv, "res_add_rmsnorm_q81_512")?;
    let f_rope_gate = ctx.get_fn(m_nv, "rope_kv_and_gate_q80_fused")?;
    let f_rope_opt = ctx.get_fn(m_nv, "rope_kv_write_opt")?;
    let f_gate_dp4a = ctx.get_fn(m_nv, "gate_proj_sigmoid_q80_dp4a")?;
    let f_attn_8w = ctx.get_fn(m_nv, "attn_gqa_smem_8w")?;
    let f_attn_4w = ctx.get_fn(m_nv, "attn_gqa_smem_4w")?;
    let f_sp_opt = ctx.get_fn(m_nv, "attn_splitk_part_opt")?;
    let f_mg_opt = ctx.get_fn(m_nv, "attn_splitk_merge_opt")?;
    let f_geglu_erff = ctx.get_fn(m_nv, "geglu_q81_erff_vec")?;
    let f_geglu_tanh = ctx.get_fn(m_nv, "geglu_q81_fast_tanh")?;
    let f_arg1_f4 = ctx.get_fn(m_nv, "argmax_s1_f4")?;
    let f_m1_r4_6 = ctx.get_fn(m_nv, "nv_m1_r4_6op")?;
    let f_m1_r2_6 = ctx.get_fn(m_nv, "nv_m1_r2_6op")?;
    let f_m1_r8_6 = ctx.get_fn(m_nv, "nv_m1_r8_6op")?;
    let f_fused_ffn_6 = ctx.get_fn(m_nv, "nv_fused_ffn_m1_6op")?;
    let f_m8_r4_l = ctx.get_fn(m_nv, "nv_m8_r4_lop3")?;
    let f_m8_r4_6 = ctx.get_fn(m_nv, "nv_m8_r4_6op")?;

    let t_load = Instant::now();
    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?; ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len() >= 2 { info.dims[1] } else { 1 }, info.dims[0]))
    };
    let mut convert_nv = |raw: u64, n_out: usize, k_in: usize| -> Result<NvTensor, String> {
        let nb16 = k_in / 16;
        ctx.zero_async(d_am, 4)?; let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, 1i32);
        ctx.launch(f_amax, (256,1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        let am = read_f32(&ctx, d_am, 1)?[0]; let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
        let fp4_rm = ctx.alloc(n_out * (k_in / 2))?; let e4_rm = ctx.alloc(n_out * nb16)?;
        ctx.launch(f_to_nv, (((n_out*nb16) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&fp4_rm as *const u64) as *mut c_void, (&e4_rm as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?; ctx.free(raw);
        Ok(NvTensor { fp4_rm, e4_rm, g_w, n_out, k_in })
    };
    let (embd_raw, embd_n, embd_k) = load_raw("token_embd.weight")?;
    let embd_nv = convert_nv(embd_raw, embd_n, embd_k)?;
    let (output_norm, _, _) = load_raw("output_norm.weight")?;
    let max_ctx = 4096usize;
    let mut layers = Vec::with_capacity(N_LAYERS);
    for l in 0..N_LAYERS {
        let (attn_norm, _, _) = load_raw(&format!("blk.{l}.attn_norm.weight"))?;
        let (qp, qn, qk) = load_raw(&format!("blk.{l}.attn_qkv.weight"))?;
        let (gate_q80, _, _) = load_raw(&format!("blk.{l}.attn_gate.weight"))?;
        let (ap, an, ak) = load_raw(&format!("blk.{l}.attn_output.weight"))?;
        let (ffn_norm, _, _) = load_raw(&format!("blk.{l}.ffn_norm.weight"))?;
        let (fp, fn_, fk) = load_raw(&format!("blk.{l}.ffn_gate.weight"))?;
        let (up, un, uk) = load_raw(&format!("blk.{l}.ffn_up.weight"))?;
        let (dp, dn, dk) = load_raw(&format!("blk.{l}.ffn_down.weight"))?;
        let is_sliding = (l % 4) != 3; let cache_cap = if is_sliding { 1024 } else { max_ctx };
        let kb = cache_cap * KV_DIM * 2;
        let k_cache = ctx.alloc(kb)?; let v_cache = ctx.alloc(kb)?;
        ctx.zero_async(k_cache, kb)?; ctx.zero_async(v_cache, kb)?;
        layers.push(NvLayer {
            attn_norm, qkv: convert_nv(qp, qn, qk)?, gate_q80, ao: convert_nv(ap, an, ak)?,
            ffn_norm, fg: convert_nv(fp, fn_, fk)?, fu: convert_nv(up, un, uk)?, fd: convert_nv(dp, dn, dk)?,
            is_sliding, rope_dim: if is_sliding { 256 } else { 64 }, rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
            k_cache, v_cache, cache_cap,
        });
    }
    ctx.free(d_am);
    let d_inv_s = ctx.alloc(128 * 4)?; let d_inv_f = ctx.alloc(32 * 4)?;
    ctx.launch(f_pre_inv, (1,1,1), (128,1,1), 0, &mut [(&d_inv_s as *const u64) as *mut c_void, (&d_inv_f as *const u64) as *mut c_void])?;
    ctx.sync()?;
    println!("Loaded NVFP4 in {:.0} ms", t_load.elapsed().as_secs_f64() * 1000.0);

    let max_m = 8usize;
    let d_ids = ctx.alloc(max_m * 4)?; let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(max_m * H * 4)?; let d_xq8 = ctx.alloc(max_m * (H / 32) * 40)?;
    let d_xq8_b = ctx.alloc(max_m * (H / 32) * 40)?;
    let d_qkv = ctx.alloc(max_m * QKV_DIM * 4)?; let d_gate = ctx.alloc(max_m * N_HEADS * 4)?;
    let d_gate_b = ctx.alloc(max_m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(max_m * (Q_DIM / 32) * 40)?; let d_ao_q8_b = ctx.alloc(max_m * (Q_DIM / 32) * 40)?;
    let d_ao = ctx.alloc(max_m * H * 4)?;
    let d_fg = ctx.alloc(max_m * FFN * 4)?; let d_fu = ctx.alloc(max_m * FFN * 4)?;
    let d_fq8 = ctx.alloc(max_m * (FFN / 32) * 40)?; let d_fq8_b = ctx.alloc(max_m * (FFN / 32) * 40)?;
    let d_fd = ctx.alloc(max_m * H * 4)?; let d_logits = ctx.alloc(max_m * VOCAB * 4)?;
    let d_pv = ctx.alloc(max_m * 256 * 4)?; let d_pi = ctx.alloc(max_m * 256 * 4)?;
    let d_out_tok = ctx.alloc(max_m * 4)?; let d_layer_inp = ctx.alloc(max_m * 5 * H * 4)?;
    let d_pacc = ctx.alloc(max_m * 16 * 8 * 256 * 4)?; let d_pm = ctx.alloc(max_m * 16 * 8 * 4)?; let d_pl = ctx.alloc(max_m * 16 * 8 * 4)?;
    let d_x_bak = ctx.alloc(max_m * H * 4)?;

    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    let clear_kv = || -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)
    };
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
    let launch_m1 = |f: CuFunction, rpt: u32, t: &NvTensor, dx: u64, dy: u64| -> Result<(), String> {
        let (mut ni, mut ki) = (t.n_out as i32, t.k_in as i32);
        ctx.launch(f, ((t.n_out as u32).div_ceil(4 * rpt), 1, 1), (128,1,1), 0, &mut [
            (&t.fp4_rm as *const u64) as *mut c_void, (&t.e4_rm as *const u64) as *mut c_void,
            (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void,
        ])
    };
    let launch_m8 = |f: CuFunction, t: &NvTensor, dx: u64, dy: u64| -> Result<(), String> {
        let (mut ni, mut ki, mut mi) = (t.n_out as i32, t.k_in as i32, 8i32);
        ctx.launch(f, ((t.n_out as u32).div_ceil(16), 1, 1), (128,1,1), 0, &mut [
            (&t.fp4_rm as *const u64) as *mut c_void, (&t.e4_rm as *const u64) as *mut c_void,
            (&dx as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t.g_w as *const f32) as *mut c_void,
        ])
    };

    // --- PART 1: Build realistic activations by running 1 baseline step at pos=64 ---
    clear_kv()?;
    let ids8 = [63842i32, 3445, 304, 37730, 198, 198, 54, 760];
    embed(&ids8)?;
    ctx.htod_async(d_pos, &256i32.to_le_bytes())?;
    {
        let lw = &layers[0];
        let (mut hi, mut ffn_i, mut nh_i, mut mi, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, 8i32, EPS, SLIDING_WINDOW as i32);
        let null_u64: u64 = 0;
        let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta, mut stride_i, mut causal_i) =
            (lw.cache_cap as i32, if lw.is_sliding {1i32} else {0i32}, lw.rope_dim, lw.rope_theta, QKV_DIM as i32, 1i32);
        ctx.launch(f_res_base, (8,1,1), (256,1,1), 0, &mut [
            (&d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
            (&lw.attn_norm as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void,
            (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
        ])?;
        launch_m8(f_m8_r4_l, &lw.qkv, d_xq8, d_qkv)?;
        ctx.launch(f_gate_base, (4,8,1), (128,1,1), 0, &mut [
            (&lw.gate_q80 as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void,
            (&mut hi as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_rope_base, (20,8,1), (256,1,1), 0, &mut [
            (&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void,
            (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
            (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void,
        ])?;
        launch_m8(f_m8_r4_l, &lw.fg, d_xq8, d_fg)?;
        launch_m8(f_m8_r4_l, &lw.fu, d_xq8, d_fu)?;
        ctx.launch(f_geglu_base, ((((8*(FFN/32)) as u32)+3)/4,1,1), (128,1,1), 0, &mut [
            (&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void,
            (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
        ])?;
        // Fill K/V cache dummy values via rope? Just leave non-zero across 0..264 by reusing qkv copy? Better: run attn baseline on real K/V!
        let _ = (win_i, stride_i, causal_i);
        ctx.sync()?;
    }

    // --- PART 2: Exact Parity Checks of Every Optimized Non-GEMM Op ---
    println!("\n=== 1. Parity Checks (M=8, real Layer-0 activations) ===");
    let lw0 = &layers[0];
    let (mut hi, mut ffn_i, mut nh_i, mut mi, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, 8i32, EPS, SLIDING_WINDOW as i32);
    let null_u64: u64 = 0;
    let (mut cap_i, mut sl_i, mut rdim_i, mut stride_i, mut causal_i) = (lw0.cache_cap as i32, 1i32, lw0.rope_dim, QKV_DIM as i32, 1i32);
    ctx.launch(f_res_opt, (8,1,1), (256,1,1), 0, &mut [
        (&d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&lw0.attn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8_b as *const u64) as *mut c_void,
        (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
    ])?;
    let (md, mq) = max_abs_q81_i8(&read_u8(&ctx, d_xq8, 8*80*40)?, &read_u8(&ctx, d_xq8_b, 8*80*40)?);
    println!("  res_add_rmsnorm_q81_opt vs base: max_d_diff={md:.3e}, max_q_diff={mq}");
    ctx.launch(f_res_512, (8,1,1), (512,1,1), 0, &mut [
        (&d_x as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void,
        (&lw0.attn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8_b as *const u64) as *mut c_void,
        (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
    ])?;
    let (md5, mq5) = max_abs_q81_i8(&read_u8(&ctx, d_xq8, 8*80*40)?, &read_u8(&ctx, d_xq8_b, 8*80*40)?);
    println!("  res_add_rmsnorm_q81_512 vs base: max_d_diff={md5:.3e}, max_q_diff={mq5}");

    ctx.launch(f_gate_dp4a, (4,8,1), (128,1,1), 0, &mut [
        (&lw0.gate_q80 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_gate_b as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
    ])?;
    println!("  gate_proj_dp4a vs q80_f32 base:  max_abs_diff={:.3e}", max_abs_f32(&read_f32(&ctx, d_gate, 8*16)?, &read_f32(&ctx, d_gate_b, 8*16)?));

    // Attn parity at pos=64 with non-zero K/V (fill 64*1024 fp16 from pseudo-random)
    let mut kv_host = vec![0u8; 64 * KV_DIM * 2];
    for (i, ch) in kv_host.chunks_exact_mut(2).enumerate() {
        let v = (((i.wrapping_mul(1103515245).wrapping_add(12345)) >> 16) as i32 % 200 - 100) as f32 * 0.005;
        let bits = half_bits(v); ch[0] = bits as u8; ch[1] = (bits >> 8) as u8;
    }
    ctx.htod_async(lw0.k_cache, &kv_host)?; ctx.htod_async(lw0.v_cache, &kv_host)?;
    ctx.htod_async(d_pos, &56i32.to_le_bytes())?;
    ctx.launch(f_sp_base, (16,8,8), (32,1,1), 0, &mut [
        (&d_qkv as *const u64) as *mut c_void, (&lw0.k_cache as *const u64) as *mut c_void, (&lw0.v_cache as *const u64) as *mut c_void,
        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
        (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
        (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void,
    ])?;
    ctx.launch(f_mg_base, (16,8,1), (32,1,1), 0, &mut [
        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
        (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
    ])?;
    ctx.launch(f_attn_8w, (16,8,1), (256,1,1), 0, &mut [
        (&d_qkv as *const u64) as *mut c_void, (&lw0.k_cache as *const u64) as *mut c_void, (&lw0.v_cache as *const u64) as *mut c_void,
        (&d_gate as *const u64) as *mut c_void, (&d_ao_q8_b as *const u64) as *mut c_void,
        (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
    ])?;
    let (mda, mqa) = max_abs_q81_i8(&read_u8(&ctx, d_ao_q8, 8*128*40)?, &read_u8(&ctx, d_ao_q8_b, 8*128*40)?);
    println!("  attn_gqa_smem_8w vs splitk base: max_d_diff={mda:.3e}, max_q_diff={mqa}");
    ctx.launch(f_sp_opt, (16,8,8), (32,1,1), 0, &mut [
        (&d_qkv as *const u64) as *mut c_void, (&lw0.k_cache as *const u64) as *mut c_void, (&lw0.v_cache as *const u64) as *mut c_void,
        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
        (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
    ])?;
    ctx.launch(f_mg_opt, (16,8,1), (32,1,1), 0, &mut [
        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
        (&d_gate as *const u64) as *mut c_void, (&d_ao_q8_b as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
    ])?;
    let (mds, mqs) = max_abs_q81_i8(&read_u8(&ctx, d_ao_q8, 8*128*40)?, &read_u8(&ctx, d_ao_q8_b, 8*128*40)?);
    println!("  attn_splitk_opt vs splitk base:  max_d_diff={mds:.3e}, max_q_diff={mqs}");

    ctx.launch(f_geglu_erff, ((((8*(FFN/32)) as u32)+7)/8,1,1), (256,1,1), 0, &mut [
        (&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8_b as *const u64) as *mut c_void,
        (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
    ])?;
    let (mde, mqe) = max_abs_q81_i8(&read_u8(&ctx, d_fq8, 8*320*40)?, &read_u8(&ctx, d_fq8_b, 8*320*40)?);
    println!("  geglu_erff_vec vs base:          max_d_diff={mde:.3e}, max_q_diff={mqe}");
    ctx.launch(f_geglu_tanh, ((((8*(FFN/32)) as u32)+7)/8,1,1), (256,1,1), 0, &mut [
        (&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8_b as *const u64) as *mut c_void,
        (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
    ])?;
    let (mdt, mqt) = max_abs_q81_i8(&read_u8(&ctx, d_fq8, 8*320*40)?, &read_u8(&ctx, d_fq8_b, 8*320*40)?);
    println!("  geglu_fast_tanh vs erff base:    max_d_diff={mdt:.3e}, max_q_diff={mqt}");

    // --- PART 3: Per-Op Exact Time Across ALL 36 Layers (inside CUDA Graphs, pos=128 & pos=512!) ---
    for m_batch in [1usize, 8usize] {
        for pos_val in [128i32, 512i32] {
            println!("\n=== 2. Per-Op 36-Layer CUDA-Graph Breakdown: M={m_batch}, pos={pos_val} ===");
            ctx.htod_async(d_pos, &pos_val.to_le_bytes())?;
            let (mut hi, mut ffn_i, mut nh_i, mut mi, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, m_batch as i32, EPS, SLIDING_WINDOW as i32);
            let mut v_i = VOCAB as i32; let mut np_i = 256i32;

            let measure_op = |label: &str, f: &mut dyn FnMut() -> Result<(), String>| -> Result<f32, String> {
                let g = ctx.capture_graph(f)?;
                let ms = time_graph(&ctx, ev_s, ev_e, g, 15, 60)?;
                ctx.destroy_graph(g);
                println!("  {label:<32} {:>7.4} ms  ({:>6.2} us/call)", ms, ms * 1000.0 / 36.0);
                Ok(ms)
            };

            let t_res_b = measure_op("res_rmsnorm_q81 BASE (73x)", &mut || {
                for lw in &layers { ctx.launch(f_res_base, (m_batch as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_fd as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                    ctx.launch(f_res_base, (m_batch as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?; }
                ctx.launch(f_res_base, (m_batch as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_fd as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])
            })?;
            let _ = measure_op("res_rmsnorm_q81 OPT256 (73x)", &mut || {
                for lw in &layers { ctx.launch(f_res_opt, (m_batch as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_fd as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                    ctx.launch(f_res_opt, (m_batch as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?; }
                ctx.launch(f_res_opt, (m_batch as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_fd as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])
            })?;
            let _ = measure_op("res_rmsnorm_q81 OPT512 (73x)", &mut || {
                for lw in &layers { ctx.launch(f_res_512, (m_batch as u32,1,1), (512,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_fd as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                    ctx.launch(f_res_512, (m_batch as u32,1,1), (512,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?; }
                ctx.launch(f_res_512, (m_batch as u32,1,1), (512,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_fd as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])
            })?;
            let t_gate_b = measure_op("gate_proj_q80 BASE (36x)", &mut || {
                for lw in &layers { ctx.launch(f_gate_base, (4,m_batch as u32,1), (128,1,1), 0, &mut [(&lw.gate_q80 as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("gate_proj_q80 DP4A (36x)", &mut || {
                for lw in &layers { ctx.launch(f_gate_dp4a, (4,m_batch as u32,1), (128,1,1), 0, &mut [(&lw.gate_q80 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let t_rope_b = measure_op("rope_kv_write BASE (36x)", &mut || {
                for lw in &layers { let (mut ci, mut si, mut ri, mut rt) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32}, lw.rope_dim, lw.rope_theta);
                    ctx.launch(f_rope_base, (20,m_batch as u32,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut ri as *mut i32) as *mut c_void, (&mut rt as *mut f32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("rope_kv_write OPT_INV (36x)", &mut || {
                for lw in &layers { let (mut ci, mut si, mut ri) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32}, lw.rope_dim); let inv = if lw.is_sliding {d_inv_s} else {d_inv_f};
                    ctx.launch(f_rope_opt, (20,m_batch as u32,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&inv as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut ri as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("rope+gate_dp4a FUSED (36x)", &mut || {
                for lw in &layers { let (mut ci, mut si, mut ri) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32}, lw.rope_dim); let inv = if lw.is_sliding {d_inv_s} else {d_inv_f};
                    ctx.launch(f_rope_gate, (24,m_batch as u32,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&lw.gate_q80 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&inv as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut ri as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let t_attn_b = measure_op("attn_splitk BASE p+m (36x2)", &mut || {
                for lw in &layers { let (mut ci, mut si) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32});
                    ctx.launch(f_sp_base, (16,8,m_batch as u32), (32,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void])?;
                    ctx.launch(f_mg_base, (16,m_batch as u32,1), (32,1,1), 0, &mut [(&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("attn_splitk OPT p+m (36x2)", &mut || {
                for lw in &layers { let (mut ci, mut si) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32});
                    ctx.launch(f_sp_opt, (16,8,m_batch as u32), (32,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
                    ctx.launch(f_mg_opt, (16,m_batch as u32,1), (32,1,1), 0, &mut [(&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("attn_smem_8w 1-launch (36x)", &mut || {
                for lw in &layers { let (mut ci, mut si) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32});
                    ctx.launch(f_attn_8w, (16,m_batch as u32,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("attn_smem_4w 1-launch (36x)", &mut || {
                for lw in &layers { let (mut ci, mut si) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32});
                    ctx.launch(f_attn_4w, (16,m_batch as u32,1), (128,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let t_geg_b = measure_op("geglu BASE erff (36x)", &mut || {
                for _ in 0..36 { ctx.launch(f_geglu_base, ((((m_batch*(FFN/32)) as u32)+3)/4,1,1), (128,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("geglu OPT_ERFF_256 (36x)", &mut || {
                for _ in 0..36 { ctx.launch(f_geglu_erff, ((((m_batch*(FFN/32)) as u32)+7)/8,1,1), (256,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let _ = measure_op("geglu OPT_FAST_TANH (36x)", &mut || {
                for _ in 0..36 { ctx.launch(f_geglu_tanh, ((((m_batch*(FFN/32)) as u32)+7)/8,1,1), (256,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                Ok(())
            })?;
            let t_arg_b = measure_op("argmax s1+s2 BASE (1x)", &mut || {
                ctx.launch(f_arg1_base, (256,m_batch as u32,1), (256,1,1), 0, &mut [(&d_logits as *const u64) as *mut c_void, (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&mut v_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
                ctx.launch(f_arg2, (m_batch as u32,1,1), (32,1,1), 0, &mut [(&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&mut np_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])
            })?;
            let _ = measure_op("argmax s1_f4+s2 OPT (1x)", &mut || {
                ctx.launch(f_arg1_f4, (256,m_batch as u32,1), (256,1,1), 0, &mut [(&d_logits as *const u64) as *mut c_void, (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&mut v_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
                ctx.launch(f_arg2, (m_batch as u32,1,1), (32,1,1), 0, &mut [(&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&mut np_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])
            })?;
            println!("  SUM non-GEMM BASE:               {:>7.4} ms", t_res_b + t_gate_b + t_rope_b + t_attn_b + t_geg_b + t_arg_b);
        }
    }

    // --- PART 4: Full 36-Layer End-to-End CUDA-Graph A/B (tg128 M=1 & verify M=8!) ---
    println!("\n=== 3. FULL 36-Layer End-to-End M=1 tg128 CUDA-Graph A/B ===");
    let mut run_full_m1 = |lbl: &str, opt: bool, attn_mode: u8, rpt: u32, f_m1: CuFunction, fused_ffn: bool, fast_tanh: bool| -> Result<(), String> {
        clear_kv()?; embed(&[63842])?;
        let g = ctx.capture_graph(|| {
            let (mut hi, mut ffn_i, mut nh_i, mut mi, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, 1i32, EPS, SLIDING_WINDOW as i32);
            let mut prev_res: u64 = 0;
            for lw in &layers {
                let fres = if opt { f_res_opt } else { f_res_base };
                let y_f = if opt { null_u64 } else { d_ao };
                ctx.launch(fres, (1,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&y_f as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                launch_m1(f_m1, rpt, &lw.qkv, d_xq8, d_qkv)?;
                let (mut ci, mut si, mut ri, mut rt) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32}, lw.rope_dim, lw.rope_theta);
                if opt {
                    let inv = if lw.is_sliding {d_inv_s} else {d_inv_f};
                    ctx.launch(f_rope_gate, (24,1,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&lw.gate_q80 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&inv as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut ri as *mut i32) as *mut c_void])?;
                } else {
                    ctx.launch(f_gate_base, (4,1,1), (128,1,1), 0, &mut [(&lw.gate_q80 as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
                    ctx.launch(f_rope_base, (20,1,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut ri as *mut i32) as *mut c_void, (&mut rt as *mut f32) as *mut c_void])?;
                }
                match attn_mode {
                    0 => { ctx.launch(f_sp_base, (16,8,1), (32,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void])?;
                           ctx.launch(f_mg_base, (16,1,1), (32,1,1), 0, &mut [(&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                    1 => { ctx.launch(f_sp_opt, (16,8,1), (32,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
                           ctx.launch(f_mg_opt, (16,1,1), (32,1,1), 0, &mut [(&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                    _ => { ctx.launch(f_attn_8w, (16,1,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?; }
                }
                launch_m1(f_m1, rpt, &lw.ao, d_ao_q8, d_ao)?;
                ctx.launch(fres, (1,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                if fused_ffn {
                    ctx.launch(f_fused_ffn_6, ((FFN/32) as u32,1,1), (256,1,1), 0, &mut [(&lw.fg.fp4_rm as *const u64) as *mut c_void, (&lw.fg.e4_rm as *const u64) as *mut c_void, (&lw.fg.g_w as *const f32) as *mut c_void, (&lw.fu.fp4_rm as *const u64) as *mut c_void, (&lw.fu.e4_rm as *const u64) as *mut c_void, (&lw.fu.g_w as *const f32) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut hi as *mut i32) as *mut c_void])?;
                } else {
                    launch_m1(f_m1, rpt, &lw.fg, d_xq8, d_fg)?; launch_m1(f_m1, rpt, &lw.fu, d_xq8, d_fu)?;
                    let fg_fn = if fast_tanh { f_geglu_tanh } else if opt { f_geglu_erff } else { f_geglu_base };
                    let (fg_g, fg_b) = if opt || fast_tanh { ((((FFN/32) as u32)+7)/8, 256u32) } else { ((((FFN/32) as u32)+3)/4, 128u32) };
                    ctx.launch(fg_fn, (fg_g,1,1), (fg_b,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
                }
                launch_m1(f_m1, rpt, &lw.fd, d_fq8, d_fd)?;
                prev_res = d_fd;
            }
            let fres = if opt { f_res_opt } else { f_res_base };
            ctx.launch(fres, (1,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            launch_m1(f_m1, rpt, &embd_nv, d_xq8, d_logits)?;
            let (mut v_i, mut np_i) = (VOCAB as i32, 256i32);
            let fa1 = if opt { f_arg1_f4 } else { f_arg1_base };
            ctx.launch(fa1, (256,1,1), (256,1,1), 0, &mut [(&d_logits as *const u64) as *mut c_void, (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&mut v_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
            ctx.launch(f_arg2, (1,1,1), (32,1,1), 0, &mut [(&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&mut np_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
            let mut delta = 1i32;
            ctx.launch(f_inc_pos, (1,1,1), (1,1,1), 0, &mut [(&d_pos as *const u64) as *mut c_void, (&mut delta as *mut i32) as *mut c_void])?;
            ctx.launch(f_embd_next, ((H as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&embd_nv.fp4_rm as *const u64) as *mut c_void, (&embd_nv.e4_rm as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&embd_nv.g_w as *const f32) as *mut c_void])
        })?;
        // Collect BOS16 for exact parity check + time tg128!
        let mut toks = Vec::with_capacity(128);
        ctx.sync()?;
        let t0 = Instant::now();
        for _ in 0..128 { ctx.launch_graph(g)?; let t = read_i32(&ctx, d_out_tok, 1)?[0]; if toks.len() < 16 { toks.push(t); } }
        ctx.sync()?;
        let wall_sync = t0.elapsed().as_secs_f64() * 1000.0;
        clear_kv()?; embed(&[63842])?;
        ctx.record_event(ev_s)?;
        for _ in 0..128 { ctx.launch_graph(g)?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? / 128.0;
        ctx.destroy_graph(g);
        println!("  {lbl:<36} {ms:.4} ms/tok | {:>6.2} t/s (wall_d2h={wall_sync:.1}ms) | BOS8={:?}", 1000.0 / ms, &toks[..8]);
        Ok(())
    };
    run_full_m1("BASE r4_6op + splitk_base",         false, 0, 4, f_m1_r4_6, false, false)?;
    run_full_m1("OPT  r4_6op + splitk_opt",          true,  1, 4, f_m1_r4_6, false, false)?;
    run_full_m1("OPT  r4_6op + smem_8w",             true,  2, 4, f_m1_r4_6, false, false)?;
    run_full_m1("OPT  r4_6op + smem_8w + fast_tanh", true,  2, 4, f_m1_r4_6, false, true)?;
    run_full_m1("OPT  r4_6op + smem_8w + fused_6op", true,  2, 4, f_m1_r4_6, true,  false)?;
    run_full_m1("OPT  r2_6op + smem_8w + fast_tanh", true,  2, 2, f_m1_r2_6, false, true)?;
    run_full_m1("OPT  r8_6op + smem_8w + fast_tanh", true,  2, 8, f_m1_r8_6, false, true)?;

    println!("\n=== 4. FULL 36-Layer End-to-End M=8 Verify CUDA-Graph A/B (8 logits + 5-layer DSpark cap) ===");
    let mut run_full_m8 = |lbl: &str, opt: bool, attn_mode: u8, f_m8: CuFunction, fast_tanh: bool| -> Result<(), String> {
        clear_kv()?; embed(&ids8)?;
        ctx.htod_async(d_pos, &128i32.to_le_bytes())?;
        let g = ctx.capture_graph(|| {
            let (mut hi, mut ffn_i, mut nh_i, mut mi, mut eps, mut win_i) = (H as i32, FFN as i32, N_HEADS as i32, 8i32, EPS, SLIDING_WINDOW as i32);
            let mut prev_res: u64 = 0;
            for (li, lw) in layers.iter().enumerate() {
                let fres = if opt { f_res_opt } else { f_res_base };
                let y_f = if opt { null_u64 } else { d_ao };
                ctx.launch(fres, (8,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&y_f as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                if let Some(slot) = TARGET_DSPARK_LAYERS.iter().position(|&x| x == li) {
                    let mut si = slot as i32;
                    ctx.launch(f_copy_li, ((H as u32).div_ceil(256),8,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_layer_inp as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void])?;
                }
                launch_m8(f_m8, &lw.qkv, d_xq8, d_qkv)?;
                let (mut ci, mut si, mut ri, mut rt) = (lw.cache_cap as i32, if lw.is_sliding{1i32}else{0i32}, lw.rope_dim, lw.rope_theta);
                if opt {
                    let inv = if lw.is_sliding {d_inv_s} else {d_inv_f};
                    ctx.launch(f_rope_gate, (24,8,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&lw.gate_q80 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&inv as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut ri as *mut i32) as *mut c_void])?;
                } else {
                    ctx.launch(f_gate_base, (4,8,1), (128,1,1), 0, &mut [(&lw.gate_q80 as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
                    ctx.launch(f_rope_base, (20,8,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut ri as *mut i32) as *mut c_void, (&mut rt as *mut f32) as *mut c_void])?;
                }
                match attn_mode {
                    0 => { ctx.launch(f_sp_base, (16,8,8), (32,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void])?;
                           ctx.launch(f_mg_base, (16,8,1), (32,1,1), 0, &mut [(&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                    1 => { ctx.launch(f_sp_opt, (16,8,8), (32,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
                           ctx.launch(f_mg_opt, (16,8,1), (32,1,1), 0, &mut [(&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                    _ => { ctx.launch(f_attn_8w, (16,8,1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?; }
                }
                launch_m8(f_m8, &lw.ao, d_ao_q8, d_ao)?;
                ctx.launch(fres, (8,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
                launch_m8(f_m8, &lw.fg, d_xq8, d_fg)?; launch_m8(f_m8, &lw.fu, d_xq8, d_fu)?;
                let fg_fn = if fast_tanh { f_geglu_tanh } else if opt { f_geglu_erff } else { f_geglu_base };
                let (fg_g, fg_b) = if opt || fast_tanh { ((((8*(FFN/32)) as u32)+7)/8, 256u32) } else { ((((8*(FFN/32)) as u32)+3)/4, 128u32) };
                ctx.launch(fg_fn, (fg_g,1,1), (fg_b,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_fq8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
                launch_m8(f_m8, &lw.fd, d_fq8, d_fd)?;
                prev_res = d_fd;
            }
            let fres = if opt { f_res_opt } else { f_res_base };
            ctx.launch(fres, (8,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&output_norm as *const u64) as *mut c_void, (&null_u64 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&mut hi as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            launch_m8(f_m8, &embd_nv, d_xq8, d_logits)?;
            let (mut v_i, mut np_i) = (VOCAB as i32, 256i32);
            let fa1 = if opt { f_arg1_f4 } else { f_arg1_base };
            ctx.launch(fa1, (256,8,1), (256,1,1), 0, &mut [(&d_logits as *const u64) as *mut c_void, (&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&mut v_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
            ctx.launch(f_arg2, (8,1,1), (32,1,1), 0, &mut [(&d_pv as *const u64) as *mut c_void, (&d_pi as *const u64) as *mut c_void, (&d_out_tok as *const u64) as *mut c_void, (&mut np_i as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])
        })?;
        let ms = time_graph(&ctx, ev_s, ev_e, g, 15, 60)?;
        let out8 = read_i32(&ctx, d_out_tok, 8)?;
        ctx.destroy_graph(g);
        println!("  {lbl:<36} {ms:.4} ms/step | {:>7.1} tok/s eq | out8={out8:?}", 8000.0 / ms);
        let _ = d_x_bak;
        Ok(())
    };
    run_full_m8("BASE r4_lop3 + splitk_base",        false, 0, f_m8_r4_l, false)?;
    run_full_m8("OPT  r4_lop3 + splitk_opt",         true,  1, f_m8_r4_l, false)?;
    run_full_m8("OPT  r4_lop3 + smem_8w",            true,  2, f_m8_r4_l, false)?;
    run_full_m8("OPT  r4_lop3 + smem_8w + tanh",     true,  2, f_m8_r4_l, true)?;
    run_full_m8("OPT  r4_6op  + smem_8w",            true,  2, f_m8_r4_6, false)?;
    run_full_m8("OPT  r4_6op  + smem_8w + tanh",     true,  2, f_m8_r4_6, true)?;
    Ok(())
}

fn half_bits(f: f32) -> u16 {
    let x = f.to_bits();
    let s = ((x >> 16) & 0x8000) as u16;
    let e = ((x >> 23) & 0xff) as i32 - 127 + 15;
    let m = (x & 0x7fffff) >> 13;
    if e <= 0 { s } else if e >= 31 { s | 0x7c00 } else { s | ((e as u16) << 10) | (m as u16) }
}
