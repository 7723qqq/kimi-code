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

const NVFP4_V2_CU: &str = r#"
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
// Bit-exact E2M1 -> INT8 (q = 2*x) LOP3+PRMT decode
// =========================================================================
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
__device__ __forceinline__ void decode_u4_to_s8_u4x2(uint4 v, uint4& o0, uint4& o1) {
    o0.x = fp4x4_to_s8x4_lop3(v.x & 0xFFFFu); o0.y = fp4x4_to_s8x4_lop3(v.x >> 16);
    o0.z = fp4x4_to_s8x4_lop3(v.y & 0xFFFFu); o0.w = fp4x4_to_s8x4_lop3(v.y >> 16);
    o1.x = fp4x4_to_s8x4_lop3(v.z & 0xFFFFu); o1.y = fp4x4_to_s8x4_lop3(v.z >> 16);
    o1.z = fp4x4_to_s8x4_lop3(v.w & 0xFFFFu); o1.w = fp4x4_to_s8x4_lop3(v.w >> 16);
}
// Exact E4M3FN pair (e_lo, e_hi) -> integer mantissas (ml, mh) aligned to shared 2^(ex_min - 10)
// Guaranteed 0 overflow in INT32 for W4xX8 (|P_16| <= 24384) when max(|ex_lo - ex_hi|) <= 12!
// Returns true if aligned exactly in INT32; false falls back to exact FP32 pair.
__device__ __forceinline__ bool e4m3x2_align_i32(uint16_t e2, int& ml, int& mh, float& sc, int max_shift) {
    int el = e2 & 0x7Fu, eh = (e2 >> 8) & 0x7Fu;
    int exp_l = el >> 3, man_l = el & 7;
    int exp_h = eh >> 3, man_h = eh & 7;
    int xl = exp_l ? exp_l : 1, xh = exp_h ? exp_h : 1;
    int bl = exp_l ? (8 | man_l) : man_l;
    int bh = exp_h ? (8 | man_h) : man_h;
    int xmin = (xl < xh) ? xl : xh;
    int sl = xl - xmin, sh = xh - xmin;
    if (bl == 0) sl = 0;
    if (bh == 0) sh = 0;
    if (sl > max_shift || sh > max_shift) return false;
    ml = bl << sl;
    mh = bh << sh;
    sc = __uint_as_float((uint32_t)(xmin + 117) << 23); // 2^(xmin - 10)
    return true;
}

__device__ __forceinline__ uint8_t f32_to_e2m1_nib(float x, float inv_s) {
    const float mags[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
    float a = fabsf(x) * inv_s;
    uint8_t best = 0; float bd = 1e38f;
    #pragma unroll
    for (int c = 0; c < 8; ++c) { float dd = fabsf(a - mags[c]); if (dd < bd) { bd = dd; best = (uint8_t)c; } }
    if (x < 0.0f && best != 0) best |= 8;
    return best;
}
__device__ __forceinline__ void quant_nvfp4_16_pack(const float v[16], float g_scale, int use_ceil, uint8_t out_b[8], uint8_t& out_e) {
    float am = 0.0f;
    #pragma unroll
    for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    if (am <= 0.0f || g_scale <= 0.0f) {
        out_e = 0;
        #pragma unroll
        for (int i = 0; i < 8; ++i) out_b[i] = 0;
        return;
    }
    float raw_s = (am / 6.0f) / g_scale;
    uint8_t e = f32_to_e4m3(raw_s);
    float sc = e4m3_to_f32(e) * g_scale;
    if (use_ceil && sc < am / 6.0f && e < 0x7Eu) { e = (uint8_t)(e + 1); sc = e4m3_to_f32(e) * g_scale; }
    out_e = e;
    float inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        out_b[i] = (uint8_t)(f32_to_e2m1_nib(v[2 * i + 0], inv_s) | (f32_to_e2m1_nib(v[2 * i + 1], inv_s) << 4));
    }
}

__device__ __forceinline__ void mma_k16_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5}, {%6}, {%7,%8,%9,%10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0), "r"(0), "r"(0), "r"(0), "r"(0));
}
__device__ __forceinline__ void mma_k32_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%10,%11,%12,%13};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1),
          "r"(0), "r"(0), "r"(0), "r"(0));
}
__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// =========================================================================
// Repack & stats kernels (also measure max |ex_lo - ex_hi| across real model!)
// =========================================================================
extern "C" __global__ void amax_q80(const uint8_t* __restrict__ W_q80, float* __restrict__ out, int N, int K) {
    int nb32 = K >> 5; size_t total = (size_t)N * nb32;
    size_t tid = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    float am = 0.0f;
    for (size_t idx = tid; idx < total; idx += (size_t)gridDim.x * blockDim.x) {
        const uint8_t* bp = W_q80 + idx * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2);
        #pragma unroll
        for (int l = 0; l < 32; ++l) am = fmaxf(am, fabsf((float)qs[l] * d));
    }
    am = warp_max(am); __shared__ float sm[8]; int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) atomicMax((int*)out, __float_as_int(v)); }
}

extern "C" __global__ void q80_to_nvfp4_rm(
    const uint8_t* __restrict__ W_q80, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_e4,
    int N, int K, float g_scale, int use_ceil
) {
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
    uint8_t pk[8], e;
    quant_nvfp4_16_pack(v, g_scale, use_ceil, pk, e);
    W_e4[idx] = e;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
}

extern "C" __global__ void pack_nvfp4_to_mma(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    uint4* __restrict__ W_qs, uint32_t* __restrict__ W_e4t, int* __restrict__ gt12_cnt,
    int N, int K
) {
    int n_tiles = N >> 4, n_pairs = K >> 6, nb16 = K >> 4;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n_tiles * n_pairs * 32) return;
    int lane = idx & 31, tp = idx >> 5;
    int pair = tp % n_pairs, tile = tp / n_pairs;
    int gid = lane >> 2, t = lane & 3;
    int r0 = tile * 16 + gid, r1 = r0 + 8;
    auto rd_nib4 = [&](int r, int k_base) -> uint16_t {
        const uint8_t* p = W_fp4 + ((size_t)r * (K >> 1) + (k_base >> 1));
        return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
    };
    int k0 = pair * 64 + t * 4;
    uint32_t w0 = (uint32_t)rd_nib4(r0, k0)      | ((uint32_t)rd_nib4(r1, k0) << 16);
    uint32_t w1 = (uint32_t)rd_nib4(r0, k0 + 16) | ((uint32_t)rd_nib4(r1, k0 + 16) << 16);
    uint32_t w2 = (uint32_t)rd_nib4(r0, k0 + 32) | ((uint32_t)rd_nib4(r1, k0 + 32) << 16);
    uint32_t w3 = (uint32_t)rd_nib4(r0, k0 + 48) | ((uint32_t)rd_nib4(r1, k0 + 48) << 16);
    W_qs[idx] = make_uint4(w0, w1, w2, w3);
    if (lane < 16) {
        int row = tile * 16 + lane, b16 = pair * 4;
        const uint8_t* ep = W_e4 + (size_t)row * nb16 + b16;
        uint32_t pk = (uint32_t)ep[0] | ((uint32_t)ep[1] << 8) | ((uint32_t)ep[2] << 16) | ((uint32_t)ep[3] << 24);
        W_e4t[tp * 16 + lane] = pk;
        if (gt12_cnt) {
            int ml, mh; float sc;
            if (!e4m3x2_align_i32((uint16_t)(pk & 0xFFFFu), ml, mh, sc, 12)) atomicAdd(gt12_cnt, 1);
            if (!e4m3x2_align_i32((uint16_t)(pk >> 16), ml, mh, sc, 12)) atomicAdd(gt12_cnt, 1);
        }
    }
}

extern "C" __global__ void pack_q80_to_mma(
    const uint8_t* __restrict__ W_q80, uint4* __restrict__ W_qs, uint16_t* __restrict__ W_d, int N, int K
) {
    int n_tiles = N >> 4, nb = K >> 5;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n_tiles * nb * 32) return;
    int lane = idx & 31, tb = idx >> 5;
    int b = tb % nb, tile = tb / nb;
    int gid = lane >> 2, t = lane & 3;
    int r0 = tile * 16 + gid, r1 = r0 + 8;
    const uint8_t* p0 = W_q80 + ((size_t)r0 * nb + b) * 34;
    const uint8_t* p1 = W_q80 + ((size_t)r1 * nb + b) * 34;
    auto rd_u32 = [](const uint8_t* p) -> uint32_t {
        return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
    };
    W_qs[idx] = make_uint4(rd_u32(p0 + 2 + t * 4), rd_u32(p1 + 2 + t * 4), rd_u32(p0 + 18 + t * 4), rd_u32(p1 + 18 + t * 4));
    if (lane < 16) {
        int r = tile * 16 + lane;
        const uint8_t* p = W_q80 + ((size_t)r * nb + b) * 34;
        W_d[tb * 16 + lane] = (uint16_t)p[0] | ((uint16_t)p[1] << 8);
    }
}

// =========================================================================
// Fast Activation & Utility Kernels
// =========================================================================
extern "C" __global__ void embd_lookup_q80(const uint8_t* __restrict__ table, const int* __restrict__ ids, float* __restrict__ out, int H, int M) {
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (m >= M || tid >= H) return;
    int nb32 = H >> 5, b = tid >> 5, l = tid & 31;
    const uint8_t* bp = table + ((size_t)ids[m] * nb32 + b) * 34;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    out[(size_t)m * H + tid] = (float)((const int8_t*)(bp + 2))[l] * d;
}
extern "C" __global__ void gate_proj_sigmoid_q80(const uint8_t* __restrict__ W_q80, const float* __restrict__ x, float* __restrict__ out, int H, int NH, int M) {
    int m = blockIdx.y, h = blockIdx.x * 4 + (threadIdx.x >> 5), lane = threadIdx.x & 31;
    if (m >= M || h >= NH) return;
    int nb32 = H >> 5; float sum = 0.0f;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)h * nb32 + b) * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2); const float* xr = x + (size_t)m * H + b * 32;
        float bs = 0.0f;
        #pragma unroll
        for (int l = 0; l < 32; ++l) bs += (float)qs[l] * xr[l];
        sum += bs * d;
    }
    sum = warp_sum(sum); if (lane == 0) out[(size_t)m * NH + h] = 1.0f / (1.0f + expf(-sum));
}
extern "C" __global__ void res_add_rmsnorm_q81_soa(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M, float eps
) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb = K >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += 256) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss); __shared__ float sm[8]; if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps); }
    __syncthreads(); float rs = sm[0];
    for (int b = wid; b < nb; b += 8) {
        int col = b * 32 + lane; float val = xr[col] * rs * w[col];
        if (y_f32) y_f32[(size_t)m * K + col] = val;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
        float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
        if (lane == 0) X_d[(size_t)b * M + m] = d;
        uint8_t qb = (uint8_t)(int8_t)q;
        uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
    }
}
extern "C" __global__ void geglu_exact_q81_soa(const float* __restrict__ gate, const float* __restrict__ up, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M) {
    int nb = K >> 5, idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb, lane = threadIdx.x & 31, col = b * 32 + lane;
    float g = gate[(size_t)m * K + col], u = up[(size_t)m * K + col];
    float val = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
    float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
    if (lane == 0) X_d[(size_t)b * M + m] = d;
    uint8_t qb = (uint8_t)(int8_t)q;
    uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
}
extern "C" __global__ void q81_aos_to_soa(const BlockQ8_1* __restrict__ X, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M) {
    int nb = K >> 5, idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb; const BlockQ8_1* xb = &X[idx];
    X_q[((size_t)m * nb + b) * 2 + 0] = make_uint4(xb->qs[0], xb->qs[1], xb->qs[2], xb->qs[3]);
    X_q[((size_t)m * nb + b) * 2 + 1] = make_uint4(xb->qs[4], xb->qs[5], xb->qs[6], xb->qs[7]);
    X_d[(size_t)b * M + m] = xb->d;
}
extern "C" __global__ void res_add_rmsnorm_nvfp4_soa(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, float eps, int use_ceil
) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = K >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f, am = 0.0f;
    for (int i = tid; i < K; i += 256) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss); __shared__ float sm[8]; if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps); }
    __syncthreads(); float rs = sm[0];
    for (int i = tid; i < K; i += 256) { float val = xr[i] * rs * w[i]; y_f32[(size_t)m * K + i] = val; am = fmaxf(am, fabsf(val)); }
    am = warp_max(am); if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; X_gs[m] = gs; } }
    __syncthreads(); float gs = sm[0];
    for (int b32 = tid; b32 < nb32; b32 += 256) {
        const float* xp = y_f32 + (size_t)m * K + b32 * 32;
        __align__(16) uint8_t pk[16]; uint8_t e0, e1;
        quant_nvfp4_16_pack(xp, gs, use_ceil, pk, e0);
        quant_nvfp4_16_pack(xp + 16, gs, use_ceil, pk + 8, e1);
        X_fp4[(size_t)m * nb32 + b32] = *(const uint4*)pk;
        X_e4x2[(size_t)b32 * M + m] = (uint16_t)e0 | ((uint16_t)e1 << 8);
    }
}
extern "C" __global__ void zero_f32_u4(float4* __restrict__ p, int n4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x; if (i < n4) p[i] = make_float4(0, 0, 0, 0);
}

// =========================================================================
// Exact Q8_0 V7 Baseline (for apples-to-apples pp256 comparison!)
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void q80_bk4_impl(
    const uint4* __restrict__ W_qs, const uint16_t* __restrict__ W_d,
    const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, total_stages = nb / BK_BLKS;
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
        int b0 = st * BK_BLKS;
        uint4 wqb[4]; float dw0b[4], dw1b[4];
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            size_t t_b = (size_t)tile * nb + b0 + bk;
            wqb[bk] = __ldg(&W_qs[t_b * 32 + lane]);
            dw0b[bk] = fp16_to_f32(__ldg(&W_d[t_b*16+gid])); dw1b[bk] = fp16_to_f32(__ldg(&W_d[t_b*16+gid+8]));
        }
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint4 wq = wqb[bk]; float dw0 = dw0b[bk], dw1 = dw1b[bk];
            int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                mma_k32_s8(d[mi][0],d[mi][1],d[mi][2],d[mi][3],wq.x,wq.y,wq.z,wq.w,
                           rp[x_col(mr,bk*2)*4+t],rp[x_col(mr,bk*2+1)*4+t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xd0=smXd[(cur*4+bk)*BM+mb+col0], xd1=smXd[(cur*4+bk)*BM+mb+col1];
                acc[mi][0]=fmaf(dw0*xd0,(float)d[mi][0],acc[mi][0]); acc[mi][1]=fmaf(dw0*xd1,(float)d[mi][1],acc[mi][1]);
                acc[mi][2]=fmaf(dw1*xd0,(float)d[mi][2],acc[mi][2]); acc[mi][3]=fmaf(dw1*xd1,(float)d[mi][3],acc[mi][3]);
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>(); else if (ld_st < st1) cp_async_wait<NBUF - 2>(); else cp_async_wait<0>();
            __syncthreads();
        }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]; Y[(size_t)mc0*N+r1]=acc[mi][2];
            Y[(size_t)mc1*N+r0]=acc[mi][1]; Y[(size_t)mc1*N+r1]=acc[mi][3];
        }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_n2(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_bk4_impl<64,128,8,1,2,false>(a,b,xq,xd,y,N,K,M); }
extern "C" __global__ __launch_bounds__(256, 2) void q80_64x128_n3_sk(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M) { q80_bk4_impl<64,128,8,1,3,true>(a,b,xq,xd,y,N,K,M); }

// =========================================================================
// V2 BREAKTHROUGH A: NVFP4 W4x8 with EXACT INT32 E4M3FN EXPONENT ALIGNMENT!
//   Cuts I2F conversions by 2x (64 -> 32) and FP32 scale ops by 3x (160 -> 64)!
//   Fallback guarantees 0% accuracy loss even if |ex_lo - ex_hi| > 12!
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K, int MODE>
// MODE 0 = INT32-aligned single I2F (dl, dh both live)
// MODE 1 = INT32-aligned low-reg (issue dl -> scale ml*dl -> issue dh -> add mh*dh -> 1 I2F!)
// MODE 2 = FP32 per-k16 (v1 baseline)
// MODE 3 = INT32-aligned fast-only (when model verified max shift <= 12, zero branch!)
__device__ __forceinline__ void nvfp4_w4x8_v2_impl(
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

        uint32_t wls[4] = {wp0.x, wp0.z, wp1.x, wp1.z};
        uint32_t whs[4] = {wp0.y, wp0.w, wp1.y, wp1.w};
        uint16_t s0s[4] = {(uint16_t)e0a, (uint16_t)(e0a >> 16), (uint16_t)e0b, (uint16_t)(e0b >> 16)};
        uint16_t s1s[4] = {(uint16_t)e1a, (uint16_t)(e1a >> 16), (uint16_t)e1b, (uint16_t)(e1b >> 16)};

        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t al0 = fp4x4_to_s8x4_lop3(wls[bk] & 0xFFFFu), al1 = fp4x4_to_s8x4_lop3(wls[bk] >> 16);
            uint32_t ah0 = fp4x4_to_s8x4_lop3(whs[bk] & 0xFFFFu), ah1 = fp4x4_to_s8x4_lop3(whs[bk] >> 16);
            if constexpr (MODE == 2) {
                float w0l, w0h, w1l, w1h;
                e4m3x2_to_f32x2(s0s[bk], w0l, w0h); e4m3x2_to_f32x2(s1s[bk], w1l, w1h);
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
                    acc[mi][0] = fmaf(xd0, fmaf(w0l, (float)dl[mi][0], w0h * (float)dh[mi][0]), acc[mi][0]);
                    acc[mi][1] = fmaf(xd1, fmaf(w0l, (float)dl[mi][1], w0h * (float)dh[mi][1]), acc[mi][1]);
                    acc[mi][2] = fmaf(xd0, fmaf(w1l, (float)dl[mi][2], w1h * (float)dh[mi][2]), acc[mi][2]);
                    acc[mi][3] = fmaf(xd1, fmaf(w1l, (float)dl[mi][3], w1h * (float)dh[mi][3]), acc[mi][3]);
                }
            } else {
                int ml0, mh0, ml1, mh1; float sc0, sc1;
                bool ok0 = e4m3x2_align_i32(s0s[bk], ml0, mh0, sc0, 12);
                bool ok1 = e4m3x2_align_i32(s1s[bk], ml1, mh1, sc1, 12);
                if constexpr (MODE == 1) {
                    int p[MT][4];
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mr = wy * (MT * 8) + mi * 8 + gid;
                        const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                        int d0,d1,d2,d3;
                        mma_k16_s8(d0,d1,d2,d3,al0,al1,rp[x_col(mr,bk*2)*4+t]);
                        p[mi][0] = ml0 * d0; p[mi][1] = ml0 * d1; p[mi][2] = ml1 * d2; p[mi][3] = ml1 * d3;
                    }
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mr = wy * (MT * 8) + mi * 8 + gid;
                        const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                        int d0,d1,d2,d3;
                        mma_k16_s8(d0,d1,d2,d3,ah0,ah1,rp[x_col(mr,bk*2+1)*4+t]);
                        int mb = wy * (MT * 8) + mi * 8;
                        float xd0 = smXd[(cur*4+bk)*BM+mb+col0], xd1 = smXd[(cur*4+bk)*BM+mb+col1];
                        if (MODE == 3 || (ok0 && ok1)) {
                            acc[mi][0] = fmaf(sc0*xd0, (float)(p[mi][0] + mh0 * d0), acc[mi][0]);
                            acc[mi][1] = fmaf(sc0*xd1, (float)(p[mi][1] + mh0 * d1), acc[mi][1]);
                            acc[mi][2] = fmaf(sc1*xd0, (float)(p[mi][2] + mh1 * d2), acc[mi][2]);
                            acc[mi][3] = fmaf(sc1*xd1, (float)(p[mi][3] + mh1 * d3), acc[mi][3]);
                        } else {
                            // Rare fallback for |ex_lo - ex_hi| > 12 (never taken on Spark-X2.6)
                            float w0l,w0h,w1l,w1h; e4m3x2_to_f32x2(s0s[bk],w0l,w0h); e4m3x2_to_f32x2(s1s[bk],w1l,w1h);
                            int d0l,d1l,d2l,d3l; mma_k16_s8(d0l,d1l,d2l,d3l,al0,al1,rp[x_col(mr,bk*2)*4+t]);
                            acc[mi][0] = fmaf(xd0, fmaf(w0l,(float)d0l,w0h*(float)d0), acc[mi][0]);
                            acc[mi][1] = fmaf(xd1, fmaf(w0l,(float)d1l,w0h*(float)d1), acc[mi][1]);
                            acc[mi][2] = fmaf(xd0, fmaf(w1l,(float)d2l,w1h*(float)d2), acc[mi][2]);
                            acc[mi][3] = fmaf(xd1, fmaf(w1l,(float)d3l,w1h*(float)d3), acc[mi][3]);
                        }
                    }
                } else {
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
                        if (MODE == 3 || (ok0 && ok1)) {
                            acc[mi][0] = fmaf(sc0*xd0, (float)(ml0*dl[mi][0] + mh0*dh[mi][0]), acc[mi][0]);
                            acc[mi][1] = fmaf(sc0*xd1, (float)(ml0*dl[mi][1] + mh0*dh[mi][1]), acc[mi][1]);
                            acc[mi][2] = fmaf(sc1*xd0, (float)(ml1*dl[mi][2] + mh1*dh[mi][2]), acc[mi][2]);
                            acc[mi][3] = fmaf(sc1*xd1, (float)(ml1*dl[mi][3] + mh1*dh[mi][3]), acc[mi][3]);
                        } else {
                            float w0l,w0h,w1l,w1h; e4m3x2_to_f32x2(s0s[bk],w0l,w0h); e4m3x2_to_f32x2(s1s[bk],w1l,w1h);
                            acc[mi][0] = fmaf(xd0, fmaf(w0l,(float)dl[mi][0],w0h*(float)dh[mi][0]), acc[mi][0]);
                            acc[mi][1] = fmaf(xd1, fmaf(w0l,(float)dl[mi][1],w0h*(float)dh[mi][1]), acc[mi][1]);
                            acc[mi][2] = fmaf(xd0, fmaf(w1l,(float)dl[mi][2],w1h*(float)dh[mi][2]), acc[mi][2]);
                            acc[mi][3] = fmaf(xd1, fmaf(w1l,(float)dl[mi][3],w1h*(float)dh[mi][3]), acc[mi][3]);
                        }
                    }
                }
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>(); else if (ld_st < st1) cp_async_wait<NBUF - 2>(); else cp_async_wait<0>();
            __syncthreads();
        }
    }
    float ep = 0.5f * g_w;
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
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

extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m2_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,2,false,2>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m0_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,2,false,0>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m1_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,2,false,1>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m3_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,2,false,3>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m3_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,3,false,3>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m3_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,2,true,3>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m3_n3_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,3,true,3>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m1_n3_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,3,true,1>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x8_m1_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_v2_impl<64,128,8,1,3,false,1>(a,b,xq,xd,y,N,K,M,gw); }

// =========================================================================
// V2 BREAKTHROUGH B: NVFP4 W4x4 coop-async (register-prefetched X_fp4 + hoisted e4m3 scales!)
//   Eliminates sync DRAM stalls AND removes 48 redundant scale decodes per bk!
// =========================================================================
template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void nvfp4_w4x4_v2_impl(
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
    // smX4: [2][BM][8] uint4 decoded s8 (double-buffered)
    // smXraw: [2][BM][4] uint4 raw 4-bit cp.async staging (only 8 KiB total!)
    // smXe: [2][4][BM] uint16_t
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    uint4* smXraw = smX4 + 2 * BM * ROW_U4;
    uint16_t* smXe = (uint16_t*)(smXraw + 2 * BM * BK_BLKS);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto issue_raw = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int bk = idx & 3, rm = idx >> 2;
            cp_async_16b(&smXraw[(buf * BM + rm) * BK_BLKS + bk], &X_fp4[(size_t)(m0 + rm) * nb + b0 + bk]);
            smXe[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_e4x2[(size_t)(b0 + bk) * M + m0 + rm]);
        }
        cp_async_commit();
    };
    auto decode_raw_to_s8 = [&](int buf) {
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int bk = idx & 3, rm = idx >> 2;
            uint4 fv = smXraw[(buf * BM + rm) * BK_BLKS + bk];
            uint4 s0, s1;
            decode_u4_to_s8_u4x2(fv, s0, s1);
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, bk * 2 + 0)] = s0;
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, bk * 2 + 1)] = s1;
        }
    };
    float acc[MT][4] = {};
    issue_raw(st0, 0);
    cp_async_wait<0>();
    __syncthreads();
    decode_raw_to_s8(0);
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int cur = (st - st0) & 1;
        if (st + 1 < st1) issue_raw(st + 1, cur ^ 1);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        uint32_t e0a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid]);
        uint32_t e1a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid + 8]);
        uint32_t e0b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid]);
        uint32_t e1b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid + 8]);
        uint32_t wls[4] = {wp0.x, wp0.z, wp1.x, wp1.z};
        uint32_t whs[4] = {wp0.y, wp0.w, wp1.y, wp1.w};
        uint16_t s0s[4] = {(uint16_t)e0a, (uint16_t)(e0a >> 16), (uint16_t)e0b, (uint16_t)(e0b >> 16)};
        uint16_t s1s[4] = {(uint16_t)e1a, (uint16_t)(e1a >> 16), (uint16_t)e1b, (uint16_t)(e1b >> 16)};
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t al0 = fp4x4_to_s8x4_lop3(wls[bk] & 0xFFFFu), al1 = fp4x4_to_s8x4_lop3(wls[bk] >> 16);
            uint32_t ah0 = fp4x4_to_s8x4_lop3(whs[bk] & 0xFFFFu), ah1 = fp4x4_to_s8x4_lop3(whs[bk] >> 16);
            float w0l, w0h, w1l, w1h;
            e4m3x2_to_f32x2(s0s[bk], w0l, w0h); e4m3x2_to_f32x2(s1s[bk], w1l, w1h);
            int p_lo[MT][4]; float x0ls[MT], x0hs[MT], x1ls[MT], x1hs[MT];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                mma_k16_s8(p_lo[mi][0],p_lo[mi][1],p_lo[mi][2],p_lo[mi][3],al0,al1,rp[x_col(mr,bk*2)*4+t]);
                int mb = wy * (MT * 8) + mi * 8;
                e4m3x2_to_f32x2(smXe[(cur*4+bk)*BM+mb+col0], x0ls[mi], x0hs[mi]);
                e4m3x2_to_f32x2(smXe[(cur*4+bk)*BM+mb+col1], x1ls[mi], x1hs[mi]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                int h0,h1,h2,h3;
                mma_k16_s8(h0,h1,h2,h3,ah0,ah1,rp[x_col(mr,bk*2+1)*4+t]);
                acc[mi][0] = fmaf(w0l*x0ls[mi], (float)p_lo[mi][0], fmaf(w0h*x0hs[mi], (float)h0, acc[mi][0]));
                acc[mi][1] = fmaf(w0l*x1ls[mi], (float)p_lo[mi][1], fmaf(w0h*x1hs[mi], (float)h1, acc[mi][1]));
                acc[mi][2] = fmaf(w1l*x0ls[mi], (float)p_lo[mi][2], fmaf(w1h*x0hs[mi], (float)h2, acc[mi][2]));
                acc[mi][3] = fmaf(w1l*x1ls[mi], (float)p_lo[mi][3], fmaf(w1h*x1hs[mi], (float)h3, acc[mi][3]));
            }
        }
        if (st + 1 < st1) {
            cp_async_wait<0>();
            __syncthreads();
            decode_raw_to_s8(cur ^ 1);
            __syncthreads();
        }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8; float gw4 = 0.25f * g_w;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        float e0 = gw4 * __ldg(&X_gs[mc0]), e1 = gw4 * __ldg(&X_gs[mc1]);
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*e0);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*e1);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1;
        }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void w4x4_v2_64x128(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_v2_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void w4x4_v2_64x128_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_v2_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }

// =========================================================================
// V2 BREAKTHROUGH C: High-BW M=8 Decode (NVFP4 4.5 bpw -> 600+ GB/s!)
//   16-lane half-warp per row? Even better: 1 warp per 1 row, 256 thr CTA + X in SMEM
//   AND 16-lane half-warp per row (2x more DRAM requests in flight!) + W_fp4x2 (32B)!
// =========================================================================
extern "C" __global__ __launch_bounds__(128) void nvfp4_m8_v2_smem(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_q8, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    // 16 lanes per row! (8 rows per 128-thr CTA -> 2x more DRAM warps in flight per SM!)
    // X_q8 layout: [M, K/32, 2] uint4 -> keep in L1 via __ldg + cooperative load per CTA for K<=4096!
    int nb32 = K >> 5;
    int tid = threadIdx.x, row_in_cta = tid >> 4, lane16 = tid & 15;
    int row = blockIdx.x * 8 + row_in_cta;
    if (row >= N) return;
    float acc[8] = {};
    const uint4* wr = W_fp4 + (size_t)row * nb32;
    const uint16_t* we = W_e4x2 + (size_t)row * nb32;
    for (int b = lane16; b < nb32; b += 16) {
        uint4 fv = __ldg(&wr[b]); uint16_t ep = __ldg(&we[b]);
        uint4 w0, w1; decode_u4_to_s8_u4x2(fv, w0, w1);
        float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            uint4 x0 = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 0]);
            uint4 x1 = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 1]);
            int s0 = 0, s1 = 0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0.z), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0.w), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1.x), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1.y), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1.z), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1.w), "r"(s1));
            acc[m] = fmaf(__ldg(&X_d[(size_t)b * M + m]), fmaf(wl, (float)s0, wh * (float)s1), acc[m]);
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        float v = acc[m];
        v += __shfl_down_sync(0xffffffffu, v, 8);
        v += __shfl_down_sync(0xffffffffu, v, 4);
        v += __shfl_down_sync(0xffffffffu, v, 2);
        v += __shfl_down_sync(0xffffffffu, v, 1);
        if (lane16 == 0) Y[(size_t)m * N + row] = v * ep;
    }
}

// 1 warp computes 1 row using K=64 (2x uint4) unrolled with INT32 aligned scales + X in shared memory (zero redundant L1 tag!)
extern "C" __global__ __launch_bounds__(128) void nvfp4_m8_v2_warp(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_q8, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    // 1 CTA = 4 warps = 4 rows; cooperate to load X_q8 [8, K] into SMEM only if K <= 4096!
    int nb32 = K >> 5;
    extern __shared__ __align__(16) uint8_t sm[];
    uint4* smXq = (uint4*)sm;
    float* smXd = (float*)(smXq + 8 * nb32 * 2);
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    int row = blockIdx.x * 4 + wid;
    for (int i = tid; i < 8 * nb32 * 2; i += 128) smXq[i] = X_q8[i];
    for (int i = tid; i < 8 * nb32; i += 128) smXd[i] = X_d[i];
    __syncthreads();
    if (row >= N) return;
    float acc[8] = {};
    const uint4* wr = W_fp4 + (size_t)row * nb32;
    const uint16_t* we = W_e4x2 + (size_t)row * nb32;
    for (int b = lane; b < nb32; b += 32) {
        uint4 fv = __ldg(&wr[b]); uint16_t ep = __ldg(&we[b]);
        uint4 w0, w1; decode_u4_to_s8_u4x2(fv, w0, w1);
        int ml, mh; float sc;
        bool ok = e4m3x2_align_i32(ep, ml, mh, sc, 12);
        float wl, wh; if (!ok) e4m3x2_to_f32x2(ep, wl, wh);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            uint4 x0 = smXq[(m * nb32 + b) * 2 + 0];
            uint4 x1 = smXq[(m * nb32 + b) * 2 + 1];
            int s0 = 0, s1 = 0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0.z), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0.w), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1.x), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1.y), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1.z), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1.w), "r"(s1));
            float xd = smXd[b * M + m];
            acc[m] = ok ? fmaf(sc * xd, (float)(ml * s0 + mh * s1), acc[m])
                        : fmaf(xd, fmaf(wl, (float)s0, wh * (float)s1), acc[m]);
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[m]); if (lane == 0) Y[(size_t)m * N + row] = v * ep; }
}

// 1 warp per row, pure NVFP4 W4x4 decode M=8 (4-bit X too! 10 KiB SMEM even for K=2560!)
extern "C" __global__ __launch_bounds__(128) void nvfp4_m8_v2_2row_ilp(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_q8, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    // 1 CTA = 4 warps = 8 rows (2 rows per warp -> hides L2/DRAM latency for X reads!)
    int nb32 = K >> 5;
    int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * 2, r1 = r0 + 1;
    if (r0 >= N) return;
    float a0[8] = {}, a1[8] = {};
    for (int b = lane; b < nb32; b += 32) {
        uint4 x0[8], x1[8]; float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            x0[m] = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 0]);
            x1[m] = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 1]);
            xd[m] = __ldg(&X_d[(size_t)b * M + m]);
        }
        uint4 fva = __ldg(&W_fp4[(size_t)r0 * nb32 + b]); uint16_t epa = __ldg(&W_e4x2[(size_t)r0 * nb32 + b]);
        uint4 fvb = __ldg(&W_fp4[(size_t)r1 * nb32 + b]); uint16_t epb = __ldg(&W_e4x2[(size_t)r1 * nb32 + b]);
        uint4 wa0, wa1, wb0, wb1;
        decode_u4_to_s8_u4x2(fva, wa0, wa1); decode_u4_to_s8_u4x2(fvb, wb0, wb1);
        float wla, wha, wlb, whb; e4m3x2_to_f32x2(epa, wla, wha); e4m3x2_to_f32x2(epb, wlb, whb);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            int s0=0,s1=0,t0=0,t1=0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(wa0.x), "r"(x0[m].x), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(wa0.y), "r"(x0[m].y), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(wa0.z), "r"(x0[m].z), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(wa0.w), "r"(x0[m].w), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(wa1.x), "r"(x1[m].x), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(wa1.y), "r"(x1[m].y), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(wa1.z), "r"(x1[m].z), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(wa1.w), "r"(x1[m].w), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(wb0.x), "r"(x0[m].x), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(wb0.y), "r"(x0[m].y), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(wb0.z), "r"(x0[m].z), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t0) : "r"(wb0.w), "r"(x0[m].w), "r"(t0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(wb1.x), "r"(x1[m].x), "r"(t1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(wb1.y), "r"(x1[m].y), "r"(t1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(wb1.z), "r"(x1[m].z), "r"(t1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(t1) : "r"(wb1.w), "r"(x1[m].w), "r"(t1));
            a0[m] = fmaf(xd[m], fmaf(wla, (float)s0, wha * (float)s1), a0[m]);
            a1[m] = fmaf(xd[m], fmaf(wlb, (float)t0, whb * (float)t1), a1[m]);
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        float v0 = warp_sum(a0[m]), v1 = warp_sum(a1[m]);
        if (lane == 0) { Y[(size_t)m * N + r0] = v0 * ep; Y[(size_t)m * N + r1] = v1 * ep; }
    }
}

extern "C" __global__ __launch_bounds__(128) void q80_m8_soa(
    const uint8_t* __restrict__ W_q80, const uint4* __restrict__ X_q8, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc[8] = {};
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)wid * nb32 + b) * 34;
        float dw = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        uint32_t ww[8];
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            const uint8_t* p = bp + 2 + i * 4;
            ww[i] = (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
        }
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            uint4 x0 = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 0]);
            uint4 x1 = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 1]);
            int s = 0;
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[0]), "r"(x0.x), "r"(s));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[1]), "r"(x0.y), "r"(s));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[2]), "r"(x0.z), "r"(s));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[3]), "r"(x0.w), "r"(s));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[4]), "r"(x1.x), "r"(s));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[5]), "r"(x1.y), "r"(s));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[6]), "r"(x1.z), "r"(s));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(ww[7]), "r"(x1.w), "r"(s));
            acc[m] = fmaf(dw * __ldg(&X_d[(size_t)b * M + m]), (float)s, acc[m]);
        }
    }
    #pragma unroll
    for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[m]); if (lane == 0) Y[(size_t)m * N + wid] = v; }
}
"#;

struct DualTensor {
    q80_raw: u64, q80_mma_qs: u64, q80_mma_d: u64,
    nv_fp4_rm: u64, nv_e4_rm: u64, nv_mma_qs: u64, nv_mma_e4: u64,
    g_w: f32, n_out: usize, k_in: usize,
}
struct Layer {
    attn_norm: u64, qkv: DualTensor, gate_raw: u64, ao: DualTensor, ffn_norm: u64,
    fg: DualTensor, fu: DualTensor, fd: DualTensor,
    is_sliding: bool, rope_dim: i32, rope_theta: f32, k_cache: u64, v_cache: u64, cache_cap: usize,
}
fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn rel_l2(a: &[f32], b: &[f32]) -> (f64, f32, f64) {
    let (mut num, mut den, mut mx, mut dot, mut a2, mut b2) = (0.0f64, 0.0f64, 0.0f32, 0.0f64, 0.0f64, 0.0f64);
    for i in 0..a.len() {
        let d = (a[i] - b[i]) as f64; num += d * d; den += (a[i] as f64).powi(2); mx = mx.max((a[i] - b[i]).abs());
        dot += (a[i] as f64) * (b[i] as f64); a2 += (a[i] as f64).powi(2); b2 += (b[i] as f64).powi(2);
    }
    (num.sqrt() / den.sqrt().max(1e-30), mx, dot / (a2.sqrt() * b2.sqrt()).max(1e-30))
}
fn stats(q4: &[f32], w4: &[f32], next_tok: usize) -> (f64, f64, bool, f64, f64) {
    let (mut mq, mut mw, mut aq, mut aw) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0usize, 0usize);
    let (mut dot, mut q2, mut w2) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..q4.len() {
        if q4[i] > mq { mq = q4[i]; aq = i; } if w4[i] > mw { mw = w4[i]; aw = i; }
        dot += (q4[i] as f64) * (w4[i] as f64); q2 += (q4[i] as f64).powi(2); w2 += (w4[i] as f64).powi(2);
    }
    let cos = dot / (q2.sqrt() * w2.sqrt()).max(1e-30);
    let (mut sq, mut sw) = (0.0f64, 0.0f64);
    for i in 0..q4.len() { sq += ((q4[i] - mq) as f64).exp(); sw += ((w4[i] - mw) as f64).exp(); }
    let (lzq, lzw) = (sq.ln(), sw.ln());
    let mut kl = 0.0f64;
    for i in 0..q4.len() { let lq = (q4[i] - mq) as f64 - lzq; let lw = (w4[i] - mw) as f64 - lzw; kl += lq.exp() * (lq - lw); }
    (cos, kl, aq == aw, -((q4[next_tok] - mq) as f64 - lzq), -((w4[next_tok] - mw) as f64 - lzw))
}
fn sm_q8(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 128 + nbuf * 4 * bm * 4) as u32 }
fn sm_x4_v2(bm: usize) -> u32 { (2 * bm * 128 + 2 * bm * 64 + 2 * 4 * bm * 2) as u32 }

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-v2")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_rope_kv = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_attn = ctx.get_fn(m_base, "attn_gqa_warp_gated_q8_1")?;
    let m_mod = ctx.compile_module(NVFP4_V2_CU, "nvfp4_v2.cu", &arch)?;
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
    let f_zero = ctx.get_fn(m_mod, "zero_f32_u4")?;
    let f_q8_n2 = ctx.get_fn(m_mod, "q80_64x128_n2")?;
    let f_q8_n3_sk = ctx.get_fn(m_mod, "q80_64x128_n3_sk")?;

    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?; let d_gt12 = ctx.alloc(4)?; ctx.zero_async(d_gt12, 4)?;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?; ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len() >= 2 { info.dims[1] } else { 1 }, info.dims[0]))
    };
    let (token_embd, _, _) = load_raw("token_embd.weight")?;
    let mut build_dual = |l: usize, raw: u64, n_out: usize, k_in: usize| -> Result<DualTensor, String> {
        let nb32 = k_in / 32; let nb16 = k_in / 16; let n_tiles = n_out / 16; let n_pairs = k_in / 64;
        ctx.zero_async(d_am, 4)?;
        let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, 1i32);
        ctx.launch(f_amax, (256, 1, 1), (256, 1, 1), 0, &mut [(&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        let am = read_f32(&ctx, d_am, 1)?[0]; let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
        let mut nv_fp4_rm = ctx.alloc(n_out * (k_in / 2))?; let mut nv_e4_rm = ctx.alloc(n_out * nb16)?;
        ctx.launch(f_to_nv_rm, (((n_out * nb16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&nv_fp4_rm as *const u64) as *mut c_void, (&nv_e4_rm as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
        ])?;
        let nv_mma_qs = ctx.alloc(n_tiles * n_pairs * 32 * 16)?; let nv_mma_e4 = ctx.alloc(n_tiles * n_pairs * 16 * 4)?;
        ctx.launch(f_pack_nv, (((n_tiles * n_pairs * 32) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&nv_fp4_rm as *const u64) as *mut c_void, (&nv_e4_rm as *const u64) as *mut c_void,
            (&nv_mma_qs as *const u64) as *mut c_void, (&nv_mma_e4 as *const u64) as *mut c_void,
            (&d_gt12 as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        if l > 0 { ctx.free(nv_fp4_rm); ctx.free(nv_e4_rm); nv_fp4_rm = 0; nv_e4_rm = 0; }
        let (q80_mma_qs, q80_mma_d) = (ctx.alloc(n_tiles * nb32 * 32 * 16)?, ctx.alloc(n_tiles * nb32 * 16 * 2)?);
        ctx.launch(f_pack_q8, (((n_tiles * nb32 * 32) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&q80_mma_qs as *const u64) as *mut c_void,
            (&q80_mma_d as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let q80_keep = if l == 0 { raw } else { ctx.free(raw); 0 };
        Ok(DualTensor { q80_raw: q80_keep, q80_mma_qs, q80_mma_d, nv_fp4_rm, nv_e4_rm, nv_mma_qs, nv_mma_e4, g_w, n_out, k_in })
    };
    let t_load = Instant::now();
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
            is_sliding, rope_dim: if is_sliding { 256 } else { 64 }, rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
            k_cache, v_cache, cache_cap });
    }
    let mut gt_b = [0u8; 4]; ctx.dtoh_sync(&mut gt_b, d_gt12)?; let gt12 = i32::from_le_bytes(gt_b);
    ctx.free(d_am); ctx.free(d_gt12);
    println!("Loaded 180 tensors in {:.2}s | E4M3FN pairs with |ex_lo-ex_hi| > 12: {} / ~106M", t_load.elapsed().as_secs_f64(), gt12);

    let max_m = 1024usize;
    let d_xq8 = ctx.alloc(max_m * FFN)?; let d_xd8 = ctx.alloc(max_m * (FFN / 32) * 4)?;
    let d_xf4 = ctx.alloc(max_m * (FFN / 2))?; let d_xe4 = ctx.alloc(max_m * (FFN / 32) * 2)?; let d_xgs = ctx.alloc(max_m * 4)?;
    let d_out = ctx.alloc(max_m * FFN * 4)?; let d_ref = ctx.alloc(max_m * FFN * 4)?;
    let d_tmp = ctx.alloc(max_m * FFN * 4)?; let d_ones = ctx.alloc(FFN * 4)?; let d_xf32 = ctx.alloc(max_m * FFN * 4)?;

    let mut host_x = vec![0f32; max_m * FFN]; let mut seed: u64 = 0x1234_5678_9abc_def0;
    for v in &mut host_x { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); *v = (((seed >> 40) as f32) / 16777216.0 - 0.5) * 0.6; }
    let hb: Vec<u8> = host_x.iter().flat_map(|x| x.to_le_bytes()).collect(); ctx.htod_async(d_tmp, &hb)?;
    let ones: Vec<u8> = vec![1.0f32; FFN].iter().flat_map(|x| x.to_le_bytes()).collect(); ctx.htod_async(d_ones, &ones)?;
    let q_init = |m: usize, k: usize| -> Result<(), String> {
        let (mut ki, mut mi, mut ci, mut eps) = (k as i32, m as i32, 1i32, EPS); let z0: u64 = 0;
        ctx.launch(f_norm_q8, (m as u32, 1, 1), (256, 1, 1), 0, &mut [(&d_tmp as *const u64) as *mut c_void, (&z0 as *const u64) as *mut c_void, (&d_ones as *const u64) as *mut c_void, (&d_xf32 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
        ctx.launch(f_norm_nv, (m as u32, 1, 1), (256, 1, 1), 0, &mut [(&d_tmp as *const u64) as *mut c_void, (&z0 as *const u64) as *mut c_void, (&d_ones as *const u64) as *mut c_void, (&d_xf32 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?;
        ctx.sync()
    };

    let t_fg = &layers[0].fg; let t_fd = &layers[0].fd; let t_qkv = &layers[0].qkv; let t_ao = &layers[0].ao;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    let bench_w4x8 = |name: &str, sym: &str, dt: &DualTensor, m: usize, nbuf: usize, gz: u32| -> Result<(CuFunction, f64), String> {
        let f = ctx.get_fn(m_mod, sym)?; let sm = sm_q8(64, nbuf); ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = ctx.func_stats(f)?; let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, m as i32);
        let g = ((dt.n_out / 128) as u32, (m / 64) as u32, gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            ctx.launch(f, g, (256, 1, 1), sm, &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])
        };
        for _ in 0..5 { run1()?; } ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..60 { run1()?; } ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 60.0;
        println!("  {name:30}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B g=({},{},{})", 2.0 * m as f64 * dt.n_out as f64 * dt.k_in as f64 / (ms * 1e9), g.0, g.1, g.2);
        Ok((f, ms))
    };

    // Parity check INT32-aligned modes vs FP32 mode (w4x8_m2_n2)!
    q_init(256, H)?;
    let (f_m2, _) = bench_w4x8("W4x8 FP32  (v1) fg M256",     "w4x8_m2_n2", t_fg, 256, 2, 1)?;
    let ref_v1 = read_f32(&ctx, d_out, 256 * t_fg.n_out)?;
    let (f_m0, _) = bench_w4x8("W4x8 I32-algn(fb) fg M256",   "w4x8_m0_n2", t_fg, 256, 2, 1)?;
    let (rl0, mx0, _) = rel_l2(&ref_v1, &read_f32(&ctx, d_out, 256 * t_fg.n_out)?);
    let (f_m1, _) = bench_w4x8("W4x8 I32-loReg(fb) fg M256",  "w4x8_m1_n2", t_fg, 256, 2, 1)?;
    let (rl1, mx1, _) = rel_l2(&ref_v1, &read_f32(&ctx, d_out, 256 * t_fg.n_out)?);
    let (f_m3_n2, _) = bench_w4x8("W4x8 I32-fast n2 fg M256",   "w4x8_m3_n2", t_fg, 256, 2, 1)?;
    let (rl3, mx3, _) = rel_l2(&ref_v1, &read_f32(&ctx, d_out, 256 * t_fg.n_out)?);
    let (f_m3_n3, _) = bench_w4x8("W4x8 I32-fast n3 fg M256",   "w4x8_m3_n3", t_fg, 256, 3, 1)?;
    let (f_m1_n3, _) = bench_w4x8("W4x8 I32-loReg n3 fg M256",  "w4x8_m1_n3", t_fg, 256, 3, 1)?;
    println!("  [PARITY] I32-algn vs FP32: m0 rel_l2={rl0:.3e} max={mx0:.3e} | m1 rel_l2={rl1:.3e} max={mx1:.3e} | m3 rel_l2={rl3:.3e} max={mx3:.3e}");

    // Compare against Q8_0 V7 fg M256!
    ctx.set_max_dynamic_smem(f_q8_n2, sm_q8(64, 2) as i32)?; ctx.set_max_dynamic_smem(f_q8_n3_sk, sm_q8(64, 3) as i32)?;
    {
        let (mut ni, mut ki, mut mi) = (t_fg.n_out as i32, t_fg.k_in as i32, 256i32);
        let g = ((t_fg.n_out / 128) as u32, 4u32, 1u32);
        for _ in 0..5 { ctx.launch(f_q8_n2, g, (256, 1, 1), sm_q8(64, 2), &mut [(&t_fg.q80_mma_qs as *const u64) as *mut c_void, (&t_fg.q80_mma_d as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..60 { ctx.launch(f_q8_n2, g, (256, 1, 1), sm_q8(64, 2), &mut [(&t_fg.q80_mma_qs as *const u64) as *mut c_void, (&t_fg.q80_mma_d as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 60.0;
        println!("  [REF] Q8_0 V7 n2 fg M256      : {ms:.4} ms | {:5.1} TOPS", 2.0 * 256.0 * t_fg.n_out as f64 * t_fg.k_in as f64 / (ms * 1e9));
    }
    let _ = (f_m2, f_m0, f_m1, f_m3_n2);

    // W4x4 v2 async-staging
    let f_x4 = ctx.get_fn(m_mod, "w4x4_v2_64x128")?;
    let f_x4_sk = ctx.get_fn(m_mod, "w4x4_v2_64x128_sk")?;
    ctx.set_max_dynamic_smem(f_x4, sm_x4_v2(64) as i32)?; ctx.set_max_dynamic_smem(f_x4_sk, sm_x4_v2(64) as i32)?;
    {
        let (r, sp, _) = ctx.func_stats(f_x4)?;
        let (mut ni, mut ki, mut mi) = (t_fg.n_out as i32, t_fg.k_in as i32, 256i32);
        let g = ((t_fg.n_out / 128) as u32, 4u32, 1u32);
        for _ in 0..5 { ctx.launch(f_x4, g, (256, 1, 1), sm_x4_v2(64), &mut [(&t_fg.nv_mma_qs as *const u64) as *mut c_void, (&t_fg.nv_mma_e4 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t_fg.g_w as *const f32) as *mut c_void])?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..60 { ctx.launch(f_x4, g, (256, 1, 1), sm_x4_v2(64), &mut [(&t_fg.nv_mma_qs as *const u64) as *mut c_void, (&t_fg.nv_mma_e4 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t_fg.g_w as *const f32) as *mut c_void])?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 60.0;
        println!("  W4x4 v2 async fg M256         : {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B", 2.0 * 256.0 * t_fg.n_out as f64 * t_fg.k_in as f64 / (ms * 1e9));
    }

    // fd, qkv, ao + M=512, 1024
    let _ = bench_w4x8("W4x8 I32-fast n3 qkv M256",  "w4x8_m3_n3", t_qkv, 256, 3, 1)?;
    q_init(256, FFN)?;
    let (f_fd_m3n2, _) = bench_w4x8("W4x8 I32-fast n2 sk4 fd M256", "w4x8_m3_n2_sk", t_fd, 256, 2, 4)?;
    let (f_fd_m3n3, _) = bench_w4x8("W4x8 I32-fast n3 sk4 fd M256", "w4x8_m3_n3_sk", t_fd, 256, 3, 4)?;
    let (f_fd_m1n3, _) = bench_w4x8("W4x8 I32-loReg n3 sk4 fd M256","w4x8_m1_n3_sk", t_fd, 256, 3, 4)?;
    let _ = (f_fd_m3n2, f_fd_m1n3);
    q_init(256, Q_DIM)?;
    let _ = bench_w4x8("W4x8 I32-fast n3 sk4 ao M256", "w4x8_m3_n3_sk", t_ao, 256, 3, 4)?;

    println!("\n=== M=512 / M=1024 Peak Scaling (fg=[10240, 2560]) ===");
    for m_sz in [512usize, 1024] {
        q_init(m_sz, H)?;
        let _ = bench_w4x8(&format!("W4x8 I32-loReg n3 (M={m_sz})"), "w4x8_m1_n3", t_fg, m_sz, 3, 1)?;
        let _ = bench_w4x8(&format!("W4x8 I32-fast  n3 (M={m_sz})"), "w4x8_m3_n3", t_fg, m_sz, 3, 1)?;
        let _ = bench_w4x8(&format!("W4x8 I32-fast  n2 (M={m_sz})"), "w4x8_m3_n2", t_fg, m_sz, 2, 1)?;
    }

    // M=8 Decode Bandwidth Sweep!
    println!("\n=== M=8 Decode Weight-Bandwidth Optimization (4.5 bpw NVFP4 vs 8.5 bpw Q8_0) ===");
    q_init(8, H)?;
    let f_q8_m8 = ctx.get_fn(m_mod, "q80_m8_soa")?;
    let f_nv_16 = ctx.get_fn(m_mod, "nvfp4_m8_v2_smem")?;
    let f_nv_ws = ctx.get_fn(m_mod, "nvfp4_m8_v2_warp")?;
    let f_nv_2r = ctx.get_fn(m_mod, "nvfp4_m8_v2_2row_ilp")?;
    for (lbl, dt) in [("fg [10240,2560]", t_fg), ("qkv [6144,2560]", t_qkv)] {
        let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, 8i32);
        let bytes_nv = (dt.n_out * (dt.k_in / 2) + dt.n_out * (dt.k_in / 16)) as f64;
        let bytes_q8 = (dt.n_out * (dt.k_in / 32) * 34) as f64;
        let sm_x = ((8 * (dt.k_in / 32) * 2 * 16) + 8 * (dt.k_in / 32) * 4) as u32;
        ctx.set_max_dynamic_smem(f_nv_ws, sm_x as i32)?;
        let mut tm = |f: CuFunction, g: (u32,u32,u32), sm: u32, is_q8: bool| -> Result<f64, String> {
            for _ in 0..10 {
                if is_q8 { ctx.launch(f, g, (128,1,1), sm, &mut [(&dt.q80_raw as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                else { ctx.launch(f, g, (128,1,1), sm, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?; }
            }
            ctx.sync()?; ctx.record_event(ev_s)?;
            for _ in 0..100 {
                if is_q8 { ctx.launch(f, g, (128,1,1), sm, &mut [(&dt.q80_raw as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                else { ctx.launch(f, g, (128,1,1), sm, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?; }
            }
            ctx.record_event(ev_e)?; ctx.sync()?;
            Ok(ctx.elapsed_ms(ev_s, ev_e)? as f64 / 100.0)
        };
        let t_q8 = tm(f_q8_m8, ((dt.n_out as u32).div_ceil(4),1,1), 0, true)?;
        let q8_ref = read_f32(&ctx, d_out, 8 * dt.n_out)?; let _ = q8_ref;
        let t_16 = tm(f_nv_16, ((dt.n_out as u32).div_ceil(8),1,1), 0, false)?;
        let r16 = read_f32(&ctx, d_out, 8 * dt.n_out)?;
        let t_ws = tm(f_nv_ws, ((dt.n_out as u32).div_ceil(4),1,1), sm_x, false)?;
        let rws = read_f32(&ctx, d_out, 8 * dt.n_out)?;
        let t_2r = tm(f_nv_2r, ((dt.n_out as u32).div_ceil(8),1,1), 0, false)?;
        let r2r = read_f32(&ctx, d_out, 8 * dt.n_out)?;
        let (p1, _, _) = rel_l2(&r16, &rws); let (p2, _, _) = rel_l2(&r16, &r2r);
        println!("  {lbl}: Q8_0={t_q8:.4}ms ({:5.1}GB/s) | 16L={t_16:.4}ms ({:5.1}GB/s, {:.2}x) | WSMEM={t_ws:.4}ms ({:5.1}GB/s, {:.2}x) | 2Row={t_2r:.4}ms ({:5.1}GB/s, {:.2}x) [par {p1:.1e}/{p2:.1e}]",
                 bytes_q8/(t_q8*1e6), bytes_nv/(t_16*1e6), t_q8/t_16, bytes_nv/(t_ws*1e6), t_q8/t_ws, bytes_nv/(t_2r*1e6), t_q8/t_2r);
    }

    // 36-Layer pp256 end-to-end (excl. lm_head) comparing Q8_0 V7 vs W4x8 I32-aligned!
    let m = 256usize;
    let d_ids = ctx.alloc(m * 4)?; let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(m * H * 4)?; let d_norm = ctx.alloc(m * H * 4)?;
    let d_qkv = ctx.alloc(m * QKV_DIM * 4)?; let d_gate = ctx.alloc(m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(m * (Q_DIM / 32) * 40)?; let d_ao = ctx.alloc(m * H * 4)?;
    let d_fg = ctx.alloc(m * FFN * 4)?; let d_fu = ctx.alloc(m * FFN * 4)?; let d_fd = ctx.alloc(m * H * 4)?;
    let tokenizer = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| e.to_string())?;
    let text = "In Ada Lovelace (SM89), consumer GeForce GPUs throttle FP16/FP8 Tensor Core accumulation into FP32 to half rate, while INT8 (m16n8k32.s8) runs at full rate. 在 Spark-X2.6-4B 的预填充阶段，验证真 NVFP4 K16 双流水与整数指数对齐。";
    let enc = tokenizer.encode(text, true).map_err(|e| e.to_string())?;
    let mut ids256: Vec<i32> = enc.get_ids().iter().map(|&x| x as i32).collect();
    while ids256.len() < 256 { let e = ids256.clone(); ids256.extend(e); } ids256.truncate(256);
    let id_bytes: Vec<u8> = ids256.iter().flat_map(|x| x.to_le_bytes()).collect();
    let _ = f_m1_n3; let _ = f_x4_sk;

    let run_36 = |use_nv: bool| -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)?; ctx.htod_async(d_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut qdim_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, Q_DIM as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        ctx.launch(f_embd, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [(&token_embd as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
        let launch_lin = |dt: &DualTensor, dy: u64, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut ml) = (dt.n_out as i32, dt.k_in as i32, m as i32);
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            if !use_nv {
                let (f, nb) = if gz > 1 { (f_q8_n3_sk, 3) } else { (f_q8_n2, 2) };
                ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_q8(64, nb), &mut [(&dt.q80_mma_qs as *const u64) as *mut c_void, (&dt.q80_mma_d as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void])
            } else {
                let f = if gz > 1 { f_fd_m3n3 } else { f_m3_n3 };
                ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_q8(64, 3), &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])
            }
        };
        let mut prev_res: u64 = 0; let null_f32: u64 = 0;
        for lw in &layers {
            ctx.launch(f_norm_q8, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            launch_lin(&lw.qkv, d_qkv, 1)?;
            ctx.launch(f_gate, (4, m as u32, 1), (128,1,1), 0, &mut [(&lw.gate_raw as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            ctx.launch(f_rope_kv, (20, m as u32, 1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void])?;
            ctx.launch(f_attn, (4, m as u32, 1), (128,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
            ctx.launch(f_soa8, (((m*(Q_DIM/32)) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&d_ao_q8 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            launch_lin(&lw.ao, d_ao, 4)?;
            ctx.launch(f_norm_q8, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_f32 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            launch_lin(&lw.fg, d_fg, 1)?;
            launch_lin(&lw.fu, d_fu, 1)?;
            ctx.launch(f_geglu_q8, (((m*(FFN/32)) as u32).div_ceil(8),1,1), (256,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            launch_lin(&lw.fd, d_fd, 4)?;
            prev_res = d_fd;
        }
        Ok(())
    };
    let _ = (VOCAB, stats);
    println!("\n=== FULL 36-LAYER pp256 (excl. lm_head): Q8_0 V7 vs NVFP4 W4x8 V2 I32-aligned ===");
    for (lbl, use_nv) in [("Q8_0 V7 exact (all 180)", false), ("NVFP4 W4x8 V2 I32-align n3", true)] {
        for _ in 0..3 { run_36(use_nv)?; } ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..15 { run_36(use_nv)?; } ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 15.0;
        println!("  {lbl:32}: {ms:5.2} ms | {:7.1} t/s", 256000.0 / ms);
    }
    Ok(())
}
