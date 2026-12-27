// =====================================================================
// True NVFP4 (E2M1 + per-16 E4M3FN + global FP32 s_g) SM89 kernels
// + verified optimized non-GEMM ops for Spark-X2.6 opt-in NVFP4 path.
// =====================================================================

__device__ __forceinline__ uint32_t nv_e4m3x2_to_f16x2(uint16_t e2) {
    uint32_t h2;
    asm("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"(e2));
    return h2;
}
__device__ __forceinline__ void nv_e4m3x2_to_f32x2(uint16_t e2, float& f0, float& f1) {
    uint32_t h2 = nv_e4m3x2_to_f16x2(e2);
    f0 = fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
    f1 = fp16_to_f32((uint16_t)(h2 >> 16));
}
__device__ __forceinline__ float nv_e4m3_to_f32(uint8_t e) {
    uint32_t h2 = nv_e4m3x2_to_f16x2((uint16_t)e);
    return fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
}
__device__ __forceinline__ uint8_t nv_f32_to_e4m3(float x) {
    uint16_t p;
    asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x));
    return (uint8_t)(p & 0xFFu);
}
__device__ __forceinline__ void nv_fp16x2_to_f32x2(uint32_t h2, float& a, float& b) {
    a = fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
    b = fp16_to_f32((uint16_t)(h2 >> 16));
}
__device__ __forceinline__ float nv_fast_exp2f(float x) {
    float r;
    asm("ex2.approx.f32 %0, %1;" : "=f"(r) : "f"(x));
    return r;
}
// E2M1 magnitudes x2 are exact integers {0,1,2,3,4,6,8,12} (signed fit in s8).
// This is a lossless integer recoding for the SM89 INT8 Tensor Core MMA path, not FP16/Q16 dequantization.
__device__ __forceinline__ uint32_t nv_fp4x4_to_s8x4_6op(uint32_t nib) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, nib);
    uint32_t c;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t sm = (c & 0x01010101u) * 255u;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}
__device__ __forceinline__ uint32_t nv_fp4x4_to_e4m3x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3C383000u, 0x4C484440u, sel);
    uint32_t sign80 = ((nib & 0x0008u) ? 0x00000080u : 0u)
                    | ((nib & 0x0080u) ? 0x00008000u : 0u)
                    | ((nib & 0x0800u) ? 0x00800000u : 0u)
                    | ((nib & 0x8000u) ? 0x80000000u : 0u);
    return mag ^ sign80;
}
__device__ __forceinline__ uint32_t nv_fp4x4_to_s8x4_k10(uint32_t nib, uint32_t k) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t c;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t s1 = c & 0x01010101u;
    uint32_t sm = s1 * 255u;
    return ((pos * k) ^ sm) + s1;
}
__device__ __forceinline__ void nv_decode_u4_to_s8_6op(uint4 v, uint4& o0, uint4& o1) {
    o0.x = nv_fp4x4_to_s8x4_6op(v.x & 0xFFFFu); o0.y = nv_fp4x4_to_s8x4_6op(v.x >> 16);
    o0.z = nv_fp4x4_to_s8x4_6op(v.y & 0xFFFFu); o0.w = nv_fp4x4_to_s8x4_6op(v.y >> 16);
    o1.x = nv_fp4x4_to_s8x4_6op(v.z & 0xFFFFu); o1.y = nv_fp4x4_to_s8x4_6op(v.z >> 16);
    o1.z = nv_fp4x4_to_s8x4_6op(v.w & 0xFFFFu); o1.w = nv_fp4x4_to_s8x4_6op(v.w >> 16);
}
__device__ __forceinline__ uint32_t nv_f32_to_e2m1_fast(float x, float inv_s) {
    float a = fabsf(x) * inv_s;
    uint32_t mag = (a >  0.25f) + (a >= 0.75f) + (a >  1.25f)
                 + (a >= 1.75f) + (a >  2.50f) + (a >= 3.50f) + (a > 5.00f);
    return mag | ((x < 0.0f && mag != 0u) ? 8u : 0u);
}
__device__ __forceinline__ uint8_t nv_f32_to_e2m1_nib(float x, float inv_s) {
    return (uint8_t)nv_f32_to_e2m1_fast(x, inv_s);
}
__device__ __forceinline__ float nv_e2m1_to_f32(uint32_t nib) {
    const float lut[16] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f,
                           0.0f, -0.5f, -1.0f, -1.5f, -2.0f, -3.0f, -4.0f, -6.0f};
    return lut[nib & 15u];
}
// Hardware-legal NVFP4 block scale-code search (CHALICE / SoScale / Four-Over-Six family):
// keep the deployed E2M1 codes + E4M3 block scale fixed by the artifact alphabet, but
// choose the E4M3 code around the amax rule that minimizes weighted MSE (optionally
// channel-importance weighted from calibration). No runtime format change.
__device__ __forceinline__ void nv_quant16_search_impl(
    const float v[16], float g_scale, int use_ceil, int radius, const float* imp,
    uint8_t pk[8], uint8_t& out_e, float* out_err
) {
    float am = 0.0f;
    #pragma unroll
    for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    if (am <= 0.0f || g_scale <= 0.0f) {
        out_e = 0;
        #pragma unroll
        for (int i = 0; i < 8; ++i) pk[i] = 0;
        if (out_err) *out_err = 0.0f;
        return;
    }
    float raw_s = (am / 6.0f) / g_scale;
    int e0 = (int)nv_f32_to_e4m3(raw_s);
    if (e0 > 0x7E) e0 = 0x7E;
    // Without activation importance weights (`imp == nullptr`), downward search clips
    // block outlier maxima and destroys outlier-sensitive channels (+12..+17 logit shift).
    int lo = imp ? (e0 - radius) : e0;
    if (lo < 0) lo = 0;
    int hi = imp ? (e0 + radius) : (e0 + (radius > 1 ? 1 : radius));
    if (hi > 0x7E) hi = 0x7E;
    if (use_ceil && e0 < 0x7E && hi < e0 + 1) hi = e0 + 1;
    float best_err = 3.402823466e38f;
    int best_e = e0;
    if (e0 == 0) {
        float err0 = 0.0f;
        #pragma unroll
        for (int i = 0; i < 16; ++i) {
            float w = imp ? imp[i] : 1.0f;
            err0 = fmaf(w * v[i], v[i], err0);
        }
        best_err = err0;
    }
    for (int ei = lo; ei <= hi; ++ei) {
        if (ei == 0) continue;
        float sc = nv_e4m3_to_f32((uint8_t)ei) * g_scale;
        if (!(sc > 0.0f)) continue;
        float inv = 1.0f / sc;
        float err = 0.0f;
        #pragma unroll
        for (int i = 0; i < 16; ++i) {
            uint32_t nib = nv_f32_to_e2m1_fast(v[i], inv);
            float d = v[i] - nv_e2m1_to_f32(nib) * sc;
            float w = imp ? imp[i] : 1.0f;
            err = fmaf(w * d, d, err);
        }
        if (err < best_err) {
            best_err = err;
            best_e = ei;
        }
    }
    out_e = (uint8_t)best_e;
    float sc = (best_e == 0) ? 0.0f : nv_e4m3_to_f32((uint8_t)best_e) * g_scale;
    float inv = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        pk[i] = (uint8_t)(nv_f32_to_e2m1_nib(v[2 * i], inv) | (nv_f32_to_e2m1_nib(v[2 * i + 1], inv) << 4));
    }
    if (out_err) *out_err = best_err;
}
__device__ __forceinline__ void nv_quant_16_pack(const float v[16], float g_scale, int use_ceil, uint8_t out_b[8], uint8_t& out_e) {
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
    uint8_t e = nv_f32_to_e4m3(raw_s);
    float sc = nv_e4m3_to_f32(e) * g_scale;
    if (use_ceil && sc < am / 6.0f && e < 0x7Eu) {
        e = (uint8_t)(e + 1);
        sc = nv_e4m3_to_f32(e) * g_scale;
    }
    out_e = e;
    float inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        out_b[i] = (uint8_t)(nv_f32_to_e2m1_nib(v[2 * i], inv_s) | (nv_f32_to_e2m1_nib(v[2 * i + 1], inv_s) << 4));
    }
}
__device__ __forceinline__ void nv_mma_k32_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%10,%11,%12,%13};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(0),"r"(0),"r"(0),"r"(0));
}
__device__ __forceinline__ void nv_cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void nv_cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void nv_cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

// ---------------------------------------------------------------------
// Conversion & MMA Repack (Q8_0 -> TRUE NVFP4, zero Q4_K double-quant)
// ---------------------------------------------------------------------
// ---------------------------------------------------------------------
// Direct BF16 -> TRUE NVFP4 (IEEE-RNE, zero Q8_0 double-quantization)
// ---------------------------------------------------------------------
extern "C" __global__ void nv_amax_bf16(const uint16_t* __restrict__ W_bf16, float* __restrict__ out, size_t total_elems) {
    size_t tid = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    float am = 0.0f;
    for (size_t idx = tid; idx < total_elems; idx += (size_t)gridDim.x * blockDim.x) {
        float v = __uint_as_float(((uint32_t)W_bf16[idx]) << 16);
        am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am);
    __shared__ float sm[8];
    int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) atomicMax((int*)out, __float_as_int(v));
    }
}

extern "C" __global__ void nv_bf16_to_nvfp4_rm(
    const uint16_t* __restrict__ W_bf16, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_e4,
    int N, int K, float g_scale, int use_ceil
) {
    int nb16 = K >> 4;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t total = (size_t)N * nb16;
    if (idx >= total) return;
    const uint16_t* bp = W_bf16 + idx * 16;
    float v[16];
    #pragma unroll
    for (int l = 0; l < 16; ++l) v[l] = __uint_as_float(((uint32_t)bp[l]) << 16);
    uint8_t pk[8], e;
    nv_quant_16_pack(v, g_scale, use_ceil, pk, e);
    W_e4[idx] = e;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
}

__device__ __forceinline__ void nv_wht16_local(float v[16]);

extern "C" __global__ __launch_bounds__(256) void nv_amax_bf16_rht(
    const uint16_t* __restrict__ W_bf16, float* __restrict__ out, int N, int K
) {
    int nb16 = K >> 4;
    size_t total = (size_t)N * nb16;
    size_t stride = (size_t)gridDim.x * blockDim.x;
    float am = 0.0f;
    for (size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x; idx < total; idx += stride) {
        const uint16_t* bp = W_bf16 + idx * 16;
        float v[16];
        #pragma unroll
        for (int l = 0; l < 16; ++l) v[l] = __uint_as_float(((uint32_t)bp[l]) << 16);
        nv_wht16_local(v);
        #pragma unroll
        for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
    }
    am = warp_max(am);
    __shared__ float sm[8];
    int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) atomicMax((int*)out, __float_as_int(v));
    }
}

// Hardware-legal per-block E4M3 scale search (optional activation-channel importance `imp[K]`).
extern "C" __global__ void nv_bf16_to_nvfp4_search(
    const uint16_t* __restrict__ W_bf16, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_e4,
    const float* __restrict__ imp, int N, int K, float g_scale, int use_ceil, int radius, int use_rht
) {
    int nb16 = K >> 4;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t total = (size_t)N * nb16;
    if (idx >= total) return;
    const uint16_t* bp = W_bf16 + idx * 16;
    float v[16];
    #pragma unroll
    for (int l = 0; l < 16; ++l) v[l] = __uint_as_float(((uint32_t)bp[l]) << 16);
    if (use_rht) nv_wht16_local(v);
    const float* imp16 = imp ? (imp + (size_t)(idx % (size_t)nb16) * 16) : nullptr;
    uint8_t pk[8], e;
    nv_quant16_search_impl(v, g_scale, use_ceil, radius, imp16, pk, e, nullptr);
    W_e4[idx] = e;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
}

// Evaluate a small grid of global FP32 decode-scale multipliers with one weight pass.
#define NV_SEARCH_MAX_FACTORS 8
extern "C" __global__ __launch_bounds__(256) void nv_bf16_search_factors(
    const uint16_t* __restrict__ W_bf16, const float* __restrict__ imp, float* __restrict__ out_err,
    int N, int K, const float* __restrict__ factors, int nf, float base_g, int use_ceil, int radius, int use_rht
) {
    int nb16 = K >> 4;
    size_t total = (size_t)N * nb16;
    size_t stride = (size_t)gridDim.x * blockDim.x;
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    float acc[NV_SEARCH_MAX_FACTORS];
    #pragma unroll
    for (int j = 0; j < NV_SEARCH_MAX_FACTORS; ++j) acc[j] = 0.0f;
    if (nf > NV_SEARCH_MAX_FACTORS) nf = NV_SEARCH_MAX_FACTORS;
    for (size_t idx = (size_t)blockIdx.x * blockDim.x + tid; idx < total; idx += stride) {
        const uint16_t* bp = W_bf16 + idx * 16;
        float v[16], am = 0.0f;
        #pragma unroll
        for (int l = 0; l < 16; ++l) v[l] = __uint_as_float(((uint32_t)bp[l]) << 16);
        if (use_rht) nv_wht16_local(v);
        #pragma unroll
        for (int l = 0; l < 16; ++l) am = fmaxf(am, fabsf(v[l]));
        if (am <= 0.0f) continue;
        const float* imp16 = imp ? (imp + (size_t)(idx % (size_t)nb16) * 16) : nullptr;
        uint8_t pk[8], e;
        for (int j = 0; j < nf; ++j) {
            float g = base_g * factors[j];
            if (!(g > 0.0f)) continue;
            float err = 0.0f;
            nv_quant16_search_impl(v, g, use_ceil, radius, imp16, pk, e, &err);
            acc[j] += err;
        }
    }
    __shared__ float sm[NV_SEARCH_MAX_FACTORS][8];
    for (int j = 0; j < nf; ++j) {
        float s = warp_sum(acc[j]);
        if (lane == 0) sm[j][wid] = s;
    }
    __syncthreads();
    if (tid < nf) {
        float tot = 0.0f;
        #pragma unroll
        for (int w = 0; w < 8; ++w) tot += sm[tid][w];
        atomicAdd(&out_err[tid], tot);
    }
}

// Strict W4 x A4 attn_gate projection [M, NH] = sigmoid(W_nvfp4 * X_nvfp4^T)
extern "C" __global__ __launch_bounds__(256) void nv_gate_proj_sigmoid_w4a4(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ G_out, int K, int NH, int M, float g_w
) {
    int nh = blockIdx.x, m = blockIdx.y;
    if (nh >= NH || m >= M) return;
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = K >> 5;
    float acc = 0.0f;
    for (int b = wid * 32 + lane; b < nb32; b += 8 * 32) {
        uint4 w0, w1, x0, x1;
        nv_decode_u4_to_s8_6op(__ldg(&W_fp4[(size_t)nh * nb32 + b]), w0, w1);
        nv_decode_u4_to_s8_6op(__ldg(&X_fp4[(size_t)m * nb32 + b]), x0, x1);
        float wl, wh, xl, xh;
        nv_e4m3x2_to_f32x2(__ldg(&W_e4x2[(size_t)nh * nb32 + b]), wl, wh);
        nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b * M + m]), xl, xh);
        int s0 = 0, s1 = 0;
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0.z), "r"(s0));
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0.w), "r"(s0));
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1.x), "r"(s1));
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1.y), "r"(s1));
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1.z), "r"(s1));
        asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1.w), "r"(s1));
        acc = fmaf(wl * xl, (float)s0, fmaf(wh * xh, (float)s1, acc));
    }
    acc = warp_sum(acc);
    __shared__ float sm[8];
    if (lane == 0) sm[wid] = acc;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) {
            float sum = v * (0.25f * g_w) * __ldg(&X_gs[m]);
            G_out[(size_t)m * NH + nh] = 1.0f / (1.0f + nv_fast_exp2f(-sum * 1.4426950408889634f));
        }
    }
}

extern "C" __global__ void nv_amax_q80(const uint8_t* __restrict__ W_q80, float* __restrict__ out, int N, int K) {
    int nb32 = K >> 5;
    size_t total = (size_t)N * nb32;
    size_t tid = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    float am = 0.0f;
    for (size_t idx = tid; idx < total; idx += (size_t)gridDim.x * blockDim.x) {
        const uint8_t* bp = W_q80 + idx * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2);
        #pragma unroll
        for (int l = 0; l < 32; ++l) am = fmaxf(am, fabsf((float)qs[l] * d));
    }
    am = warp_max(am);
    __shared__ float sm[8];
    int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) atomicMax((int*)out, __float_as_int(v));
    }
}

extern "C" __global__ void nv_q80_to_nvfp4_rm(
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
    nv_quant_16_pack(v, g_scale, use_ceil, pk, e);
    W_e4[idx] = e;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
}

extern "C" __global__ void nv_q80_to_nvfp4_search(
    const uint8_t* __restrict__ W_q80, uint8_t* __restrict__ W_fp4, uint8_t* __restrict__ W_e4,
    int N, int K, float g_scale, int use_ceil, int radius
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
    nv_quant16_search_impl(v, g_scale, use_ceil, radius, nullptr, pk, e, nullptr);
    W_e4[idx] = e;
    uint8_t* dst = W_fp4 + idx * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
}

__device__ __forceinline__ size_t nv_sf128x4_u32_idx(int row, int pair, int n_pairs) {
    int mt = row >> 7;
    int r_in = row & 127;
    int off_u32 = ((r_in & 31) << 2) | (r_in >> 5);
    return ((size_t)mt * n_pairs + pair) * 128 + off_u32;
}

extern "C" __global__ void nv_pack_nvfp4_to_mma(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    uint4* __restrict__ W_qs, uint32_t* __restrict__ W_e4t, int N, int K
) {
    int n_tiles = N >> 4, n_pairs = K >> 6, nb16 = K >> 4;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n_tiles * n_pairs * 32) return;
    int lane = idx & 31, tp = idx >> 5, pair = tp % n_pairs, tile = tp / n_pairs;
    int gid = lane >> 2, t = lane & 3, r0 = tile * 16 + gid, r1 = r0 + 8;
    auto rd_nib4 = [&](int r, int k_base) -> uint16_t {
        const uint8_t* p = W_fp4 + ((size_t)r * (K >> 1) + (k_base >> 1));
        return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
    };
    int k0 = pair * 64 + t * 4;
    W_qs[idx] = make_uint4(
        (uint32_t)rd_nib4(r0, k0)      | ((uint32_t)rd_nib4(r1, k0) << 16),
        (uint32_t)rd_nib4(r0, k0 + 16) | ((uint32_t)rd_nib4(r1, k0 + 16) << 16),
        (uint32_t)rd_nib4(r0, k0 + 32) | ((uint32_t)rd_nib4(r1, k0 + 32) << 16),
        (uint32_t)rd_nib4(r0, k0 + 48) | ((uint32_t)rd_nib4(r1, k0 + 48) << 16));
    if (lane < 16) {
        int row = tile * 16 + lane, b16 = pair * 4;
        const uint8_t* ep = W_e4 + (size_t)row * nb16 + b16;
        uint32_t packed = (uint32_t)ep[0] | ((uint32_t)ep[1] << 8) | ((uint32_t)ep[2] << 16) | ((uint32_t)ep[3] << 24);
        // Canonical Blackwell tcgen05 / cuBLASLt 128x4 swizzled SF layout
        W_e4t[nv_sf128x4_u32_idx(row, pair, n_pairs)] = packed;
    }
}

// ---------------------------------------------------------------------
// NVFP4 Embedding Lookup + Graph Self-Loop Copy
// ---------------------------------------------------------------------
extern "C" __global__ void nv_embd_lookup(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    const int* __restrict__ ids, float* __restrict__ out, int H, int M, float g_w
) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (m >= M || tid >= H) return;
    int tok = ids[m], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = nv_e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    out[(size_t)m * H + tid] = e2m1[(l & 1) ? (byte >> 4) : (byte & 15)] * sc;
}

extern "C" __global__ void nv_copy_embd_next(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    const int* __restrict__ tok_ptr, float* __restrict__ out, int H, float g_w
) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (tid >= H) return;
    int tok = tok_ptr[0], nb16 = H >> 4, b16 = tid >> 4, l = tid & 15;
    float sc = nv_e4m3_to_f32(W_e4[(size_t)tok * nb16 + b16]) * g_w;
    uint8_t byte = W_fp4[(size_t)tok * (H >> 1) + (tid >> 1)];
    out[tid] = e2m1[(l & 1) ? (byte >> 4) : (byte & 15)] * sc;
}

__device__ __forceinline__ float nv_embd_mma_lookup_elem(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    int tok, int k, int H, float g_w
) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int n_pairs = H >> 6;
    int b16 = k >> 4, l = k & 15;
    int pair = b16 >> 2, c = b16 & 3;
    int tile = tok >> 4, row_in = tok & 15;
    int gid = row_in & 7, hi = row_in >> 3;
    int t = l >> 2;
    int lane = (gid << 2) | t;
    uint4 w = __ldg(&W_qs[((size_t)tile * n_pairs + pair) * 32 + lane]);
    uint32_t word = (c == 0) ? w.x : (c == 1 ? w.y : (c == 2 ? w.z : w.w));
    uint32_t half = hi ? (word >> 16) : (word & 0xFFFFu);
    uint32_t nib = (half >> ((l & 3) * 4)) & 15u;
    uint32_t sf = __ldg(&W_e4t[nv_sf128x4_u32_idx(tok, pair, n_pairs)]);
    uint8_t e = (uint8_t)((sf >> (c * 8)) & 0xFFu);
    float sc = nv_e4m3_to_f32(e) * g_w;
    return e2m1[nib] * sc;
}

extern "C" __global__ void nv_embd_lookup_mma(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const int* __restrict__ ids, float* __restrict__ out, int H, int M, float g_w
) {
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (m >= M || tid >= H) return;
    out[(size_t)m * H + tid] = nv_embd_mma_lookup_elem(W_qs, W_e4t, ids[m], tid, H, g_w);
}

extern "C" __global__ void nv_copy_embd_next_mma(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const int* __restrict__ tok_ptr, float* __restrict__ out, int H, float g_w
) {
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (tid >= H) return;
    out[tid] = nv_embd_mma_lookup_elem(W_qs, W_e4t, tok_ptr[0], tid, H, g_w);
}

// ---------------------------------------------------------------------
// NVFP4 Decode GEMMs (M=1, 2, 4, 7, 8 + generic 1..8) + Fused M=1 FFN
// ---------------------------------------------------------------------
template<int RPT, int M_FIX>
__device__ __forceinline__ void nv_m_aos_impl(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * RPT;
    if (r0 >= N) return;
    float acc[RPT][M_FIX] = {};
    for (int b = lane; b < nb32; b += 32) {
        int xq[M_FIX][8];
        float xd[M_FIX];
        #pragma unroll
        for (int m = 0; m < M_FIX; ++m) {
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
            nv_decode_u4_to_s8_6op(fv, w0, w1);
            float wl, wh;
            nv_e4m3x2_to_f32x2(ep, wl, wh);
            #pragma unroll
            for (int m = 0; m < M_FIX; ++m) {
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
    for (int rr = 0; rr < RPT; ++rr) {
        if (r0 + rr >= N) continue;
        #pragma unroll
        for (int m = 0; m < M_FIX; ++m) {
            float v = warp_sum(acc[rr][m]);
            if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * ep;
        }
    }
}

extern "C" __global__ __launch_bounds__(128) void nv_m1_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m_aos_impl<4, 1>(a, b, x, y, N, K, gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m2_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m_aos_impl<4, 2>(a, b, x, y, N, K, gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m4_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m_aos_impl<4, 4>(a, b, x, y, N, K, gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m7_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m_aos_impl<4, 7>(a, b, x, y, N, K, gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_6op(const uint4* a, const uint16_t* b, const BlockQ8_1* x, float* y, int N, int K, float gw) { nv_m_aos_impl<4, 8>(a, b, x, y, N, K, gw); }

extern "C" __global__ __launch_bounds__(128) void nv_m_gen_6op(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const BlockQ8_1* __restrict__ X, float* __restrict__ Y, int N, int K, int M, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * 4;
    if (r0 >= N) return;
    float acc[4][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        int xq[8][8];
        float xd[8];
        for (int m = 0; m < M; ++m) {
            const BlockQ8_1* xb = &X[(size_t)m * nb32 + b];
            xd[m] = __ldg(&xb->d);
            #pragma unroll
            for (int i = 0; i < 8; ++i) xq[m][i] = __ldg(&xb->qs[i]);
        }
        #pragma unroll
        for (int rr = 0; rr < 4; ++rr) {
            int row = r0 + rr;
            if (row >= N) break;
            uint4 fv = __ldg(&W_fp4[(size_t)row * nb32 + b]);
            uint16_t ep = __ldg(&W_e4x2[(size_t)row * nb32 + b]);
            uint4 w0, w1;
            nv_decode_u4_to_s8_6op(fv, w0, w1);
            float wl, wh;
            nv_e4m3x2_to_f32x2(ep, wl, wh);
            for (int m = 0; m < M; ++m) {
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
    for (int rr = 0; rr < 4; ++rr) {
        if (r0 + rr >= N) break;
        for (int m = 0; m < M; ++m) {
            float v = warp_sum(acc[rr][m]);
            if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * ep;
        }
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_fused_ffn_m1_6op(
    const uint4* __restrict__ Wg_f, const uint16_t* __restrict__ Wg_e, float gw_g,
    const uint4* __restrict__ Wu_f, const uint16_t* __restrict__ Wu_e, float gw_u,
    const BlockQ8_1* __restrict__ X, BlockQ8_1* __restrict__ out_q8,
    int FFN, int H
) {
    int nb32 = H >> 5, wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    int ch0 = blockIdx.x * 32 + wid * 4;
    if (ch0 >= FFN) return;
    float ag[4] = {}, au[4] = {};
    for (int b = lane; b < nb32; b += 32) {
        const BlockQ8_1* xb = &X[b];
        float xd = __ldg(&xb->d);
        int xq[8];
        #pragma unroll
        for (int i = 0; i < 8; ++i) xq[i] = __ldg(&xb->qs[i]);
        #pragma unroll
        for (int r = 0; r < 4; ++r) {
            int row = ch0 + r;
            uint4 fg = __ldg(&Wg_f[(size_t)row * nb32 + b]);
            uint16_t eg = __ldg(&Wg_e[(size_t)row * nb32 + b]);
            uint4 g0, g1;
            nv_decode_u4_to_s8_6op(fg, g0, g1);
            float gl, gh;
            nv_e4m3x2_to_f32x2(eg, gl, gh);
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
            uint4 fu = __ldg(&Wu_f[(size_t)row * nb32 + b]);
            uint16_t eu = __ldg(&Wu_e[(size_t)row * nb32 + b]);
            uint4 u0, u1;
            nv_decode_u4_to_s8_6op(fu, u0, u1);
            float ul, uh;
            nv_e4m3x2_to_f32x2(eu, ul, uh);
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
        float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(val * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        float sq = warp_sum((float)q);
        BlockQ8_1* dst = &out_q8[blockIdx.x];
        if (lane == 0) { dst->d = d; dst->s = d * sq; }
        uint32_t qb = (uint32_t)(uint8_t)(int8_t)q;
        int base = lane & ~3;
        uint32_t pk = __shfl_sync(0xffffffffu, qb, base)
                    | (__shfl_sync(0xffffffffu, qb, base + 1) << 8)
                    | (__shfl_sync(0xffffffffu, qb, base + 2) << 16)
                    | (__shfl_sync(0xffffffffu, qb, base + 3) << 24);
        if ((lane & 3) == 0) dst->qs[lane >> 2] = (int)pk;
    }
}

// ---------------------------------------------------------------------
// Verified Fast Non-GEMM Kernels (NVFP4 path)
// ---------------------------------------------------------------------
// Requires H == 2560 (512 threads = 16 warps x 5 blocks/warp = 80 blocks).
extern "C" __global__ __launch_bounds__(512) void nv_res_add_rmsnorm_q81_512(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, BlockQ8_1* __restrict__ y_q8, int H, int M, float eps
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * H;
    const float* rr = res ? (res + (size_t)m * H) : nullptr;
    float reg[5];
    float ss = 0.0f;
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
        int b = wid + k * 16;
        int i = (b << 5) + lane;
        float v = reg[k] * scale * __ldg(&w[i]);
        if (y_f32) y_f32[(size_t)m * H + i] = v;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint32_t qb = (uint32_t)(uint8_t)(int8_t)q;
        int base = lane & ~3;
        int packed = (int)__shfl_sync(0xffffffffu, qb, base)
                   | ((int)__shfl_sync(0xffffffffu, qb, base + 1) << 8)
                   | ((int)__shfl_sync(0xffffffffu, qb, base + 2) << 16)
                   | ((int)__shfl_sync(0xffffffffu, qb, base + 3) << 24);
        BlockQ8_1* dst = &y_q8[(size_t)m * 80 + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
    }
}

extern "C" __global__ void nv_precompute_rope_inv_freq(float* __restrict__ inv_s, float* __restrict__ inv_f) {
    int i = threadIdx.x;
    if (i < 128) inv_s[i] = 1.0f / powf(10000.0f, (float)(i * 2) / 256.0f);
    if (i < 32)  inv_f[i] = 1.0f / powf(5000000.0f, (float)(i * 2) / 64.0f);
}

extern "C" __global__ __launch_bounds__(256) void nv_rope_kv_and_gate_q80_fused(
    float* __restrict__ QKV, uint16_t* __restrict__ K_cache, uint16_t* __restrict__ V_cache,
    const uint8_t* __restrict__ W_gate_q80, const BlockQ8_1* __restrict__ X_q8,
    float* __restrict__ G_out, const float* __restrict__ inv_freq,
    const int* __restrict__ pos_ptr, int M, int cap, int is_sliding, int rope_dim
) {
    int m = blockIdx.y, bid = blockIdx.x;
    if (m >= M) return;
    if (bid < 20) {
        int tid = threadIdx.x, pos = *pos_ptr + m, half_rd = rope_dim >> 1;
        float* row = QKV + (size_t)m * 6144;
        if (bid < 16) {
            if (tid < half_rd) {
                float* qh = row + bid * 256;
                float ang = (float)pos * __ldg(&inv_freq[tid]);
                float cs, sn;
                __sincosf(ang, &sn, &cs);
                float x1 = qh[tid], x2 = qh[tid + half_rd];
                qh[tid] = fmaf(x1, cs, -x2 * sn);
                qh[tid + half_rd] = fmaf(x2, cs, x1 * sn);
            }
        } else {
            int kh = bid - 16, slot = is_sliding ? (pos & (cap - 1)) : pos;
            float* kh_ptr = row + 4096 + kh * 256;
            float* vh_ptr = row + 5120 + kh * 256;
            uint16_t* kc = K_cache + (size_t)slot * 1024 + kh * 256;
            uint16_t* vc = V_cache + (size_t)slot * 1024 + kh * 256;
            if (tid < half_rd) {
                float ang = (float)pos * __ldg(&inv_freq[tid]);
                float cs, sn;
                __sincosf(ang, &sn, &cs);
                float x1 = kh_ptr[tid], x2 = kh_ptr[tid + half_rd];
                kc[tid] = f32_to_fp16(fmaf(x1, cs, -x2 * sn));
                kc[tid + half_rd] = f32_to_fp16(fmaf(x2, cs, x1 * sn));
            } else if (tid >= rope_dim) {
                kc[tid] = f32_to_fp16(kh_ptr[tid]);
            }
            vc[tid] = f32_to_fp16(vh_ptr[tid]);
        }
    } else {
        int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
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
        if (lane == 0) G_out[(size_t)m * 16 + nh] = 1.0f / (1.0f + nv_fast_exp2f(-acc * 1.4426950408889634f));
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_rope_kv_write_opt(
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
            float cs, sn;
            __sincosf(ang, &sn, &cs);
            float x1 = qh[tid], x2 = qh[tid + half_rd];
            qh[tid] = fmaf(x1, cs, -x2 * sn);
            qh[tid + half_rd] = fmaf(x2, cs, x1 * sn);
        }
    } else {
        int kh = h - 16, slot = is_sliding ? (pos & (cap - 1)) : pos;
        float* kh_ptr = row + 4096 + kh * 256;
        float* vh_ptr = row + 5120 + kh * 256;
        uint16_t* kc = K_cache + (size_t)slot * 1024 + kh * 256;
        uint16_t* vc = V_cache + (size_t)slot * 1024 + kh * 256;
        if (tid < half_rd) {
            float ang = (float)pos * __ldg(&inv_freq[tid]);
            float cs, sn;
            __sincosf(ang, &sn, &cs);
            float x1 = kh_ptr[tid], x2 = kh_ptr[tid + half_rd];
            kc[tid] = f32_to_fp16(fmaf(x1, cs, -x2 * sn));
            kc[tid + half_rd] = f32_to_fp16(fmaf(x2, cs, x1 * sn));
        } else if (tid >= rope_dim) {
            kc[tid] = f32_to_fp16(kh_ptr[tid]);
        }
        vc[tid] = f32_to_fp16(vh_ptr[tid]);
    }
}

extern "C" __global__ __launch_bounds__(128) void nv_gate_proj_sigmoid_q80_dp4a(
    const uint8_t* __restrict__ W_q80, const BlockQ8_1* __restrict__ X_q8, float* __restrict__ G_out, int M
) {
    int m = blockIdx.y, wid = threadIdx.x >> 5, lane = threadIdx.x & 31, nh = blockIdx.x * 4 + wid;
    if (m >= M || nh >= 16) return;
    float acc = 0.0f;
    const int nb32 = 80;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)nh * nb32 + b) * 34;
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
    if (lane == 0) G_out[(size_t)m * 16 + nh] = 1.0f / (1.0f + nv_fast_exp2f(-acc * 1.4426950408889634f));
}

__device__ __forceinline__ void nv_quant_store_q8_1(float vo[8], float inv_l, BlockQ8_1* dst, int lane) {
    #pragma unroll
    for (int i = 0; i < 8; ++i) vo[i] *= inv_l;
    float amax = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) amax = fmaxf(amax, fabsf(vo[i]));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8];
    int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        int qi = __float2int_rn(vo[i] * id);
        if (qi > 127) qi = 127;
        if (qi < -127) qi = -127;
        q[i] = qi;
        qs_sum += qi;
    }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1]) << 8) | (((uint8_t)(int8_t)q[2]) << 16) | (((uint8_t)(int8_t)q[3]) << 24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5]) << 8) | (((uint8_t)(int8_t)q[6]) << 16) | (((uint8_t)(int8_t)q[7]) << 24);
    int sub = lane & 3;
    dst->qs[sub * 2 + 0] = p0;
    dst->qs[sub * 2 + 1] = p1;
    if (sub == 0) { dst->d = d; dst->s = d * (float)qs_sum; }
}

template<int NW>
__device__ __forceinline__ void nv_attn_smem_u4_impl(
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
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2, q1=qa.y*scale_log2, q2=qa.z*scale_log2, q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2, q5=qb.y*scale_log2, q6=qb.z*scale_log2, q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    int p = start_p + wid;
    for (; p + 3 * NW < end_p; p += 4 * NW) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        int s1 = is_sliding ? ((p + NW) & (cap - 1)) : (p + NW);
        int s2 = is_sliding ? ((p + 2 * NW) & (cap - 1)) : (p + 2 * NW);
        int s3 = is_sliding ? ((p + 3 * NW) & (cap - 1)) : (p + 3 * NW);
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 k1 = __ldg((const uint4*)(Kc + (size_t)s1 * 1024 + kvh_off));
        uint4 k2 = __ldg((const uint4*)(Kc + (size_t)s2 * 1024 + kvh_off));
        uint4 k3 = __ldg((const uint4*)(Kc + (size_t)s3 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        nv_fp16x2_to_f32x2(k0.x,x0,x1); nv_fp16x2_to_f32x2(k0.y,x2,x3); nv_fp16x2_to_f32x2(k0.z,x4,x5); nv_fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        nv_fp16x2_to_f32x2(k1.x,x0,x1); nv_fp16x2_to_f32x2(k1.y,x2,x3); nv_fp16x2_to_f32x2(k1.z,x4,x5); nv_fp16x2_to_f32x2(k1.w,x6,x7);
        float d1 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        nv_fp16x2_to_f32x2(k2.x,x0,x1); nv_fp16x2_to_f32x2(k2.y,x2,x3); nv_fp16x2_to_f32x2(k2.z,x4,x5); nv_fp16x2_to_f32x2(k2.w,x6,x7);
        float d2 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        nv_fp16x2_to_f32x2(k3.x,x0,x1); nv_fp16x2_to_f32x2(k3.y,x2,x3); nv_fp16x2_to_f32x2(k3.z,x4,x5); nv_fp16x2_to_f32x2(k3.w,x6,x7);
        float d3 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, fmaxf(fmaxf(d0, d1), fmaxf(d2, d3)));
        float al = nv_fast_exp2f(m_run - mn);
        float w0 = nv_fast_exp2f(d0 - mn), w1 = nv_fast_exp2f(d1 - mn), w2 = nv_fast_exp2f(d2 - mn), w3 = nv_fast_exp2f(d3 - mn);
        l_run = fmaf(l_run, al, (w0 + w1) + (w2 + w3));
        a0*=al; a1*=al; a2*=al; a3*=al; a4*=al; a5*=al; a6*=al; a7*=al;
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        uint4 v1 = __ldg((const uint4*)(Vc + (size_t)s1 * 1024 + kvh_off));
        uint4 v2 = __ldg((const uint4*)(Vc + (size_t)s2 * 1024 + kvh_off));
        uint4 v3 = __ldg((const uint4*)(Vc + (size_t)s3 * 1024 + kvh_off));
        nv_fp16x2_to_f32x2(v0.x,x0,x1); nv_fp16x2_to_f32x2(v0.y,x2,x3); nv_fp16x2_to_f32x2(v0.z,x4,x5); nv_fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(w0,x0,a0); a1=fmaf(w0,x1,a1); a2=fmaf(w0,x2,a2); a3=fmaf(w0,x3,a3); a4=fmaf(w0,x4,a4); a5=fmaf(w0,x5,a5); a6=fmaf(w0,x6,a6); a7=fmaf(w0,x7,a7);
        nv_fp16x2_to_f32x2(v1.x,x0,x1); nv_fp16x2_to_f32x2(v1.y,x2,x3); nv_fp16x2_to_f32x2(v1.z,x4,x5); nv_fp16x2_to_f32x2(v1.w,x6,x7);
        a0=fmaf(w1,x0,a0); a1=fmaf(w1,x1,a1); a2=fmaf(w1,x2,a2); a3=fmaf(w1,x3,a3); a4=fmaf(w1,x4,a4); a5=fmaf(w1,x5,a5); a6=fmaf(w1,x6,a6); a7=fmaf(w1,x7,a7);
        nv_fp16x2_to_f32x2(v2.x,x0,x1); nv_fp16x2_to_f32x2(v2.y,x2,x3); nv_fp16x2_to_f32x2(v2.z,x4,x5); nv_fp16x2_to_f32x2(v2.w,x6,x7);
        a0=fmaf(w2,x0,a0); a1=fmaf(w2,x1,a1); a2=fmaf(w2,x2,a2); a3=fmaf(w2,x3,a3); a4=fmaf(w2,x4,a4); a5=fmaf(w2,x5,a5); a6=fmaf(w2,x6,a6); a7=fmaf(w2,x7,a7);
        nv_fp16x2_to_f32x2(v3.x,x0,x1); nv_fp16x2_to_f32x2(v3.y,x2,x3); nv_fp16x2_to_f32x2(v3.z,x4,x5); nv_fp16x2_to_f32x2(v3.w,x6,x7);
        a0=fmaf(w3,x0,a0); a1=fmaf(w3,x1,a1); a2=fmaf(w3,x2,a2); a3=fmaf(w3,x3,a3); a4=fmaf(w3,x4,a4); a5=fmaf(w3,x5,a5); a6=fmaf(w3,x6,a6); a7=fmaf(w3,x7,a7);
        m_run = mn;
    }
    for (; p < end_p; p += NW) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        nv_fp16x2_to_f32x2(k0.x,x0,x1); nv_fp16x2_to_f32x2(k0.y,x2,x3); nv_fp16x2_to_f32x2(k0.z,x4,x5); nv_fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, d0), al = nv_fast_exp2f(m_run - mn), w0 = nv_fast_exp2f(d0 - mn);
        l_run = fmaf(l_run, al, w0);
        nv_fp16x2_to_f32x2(v0.x,x0,x1); nv_fp16x2_to_f32x2(v0.y,x2,x3); nv_fp16x2_to_f32x2(v0.z,x4,x5); nv_fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(a0,al,w0*x0); a1=fmaf(a1,al,w0*x1); a2=fmaf(a2,al,w0*x2); a3=fmaf(a3,al,w0*x3);
        a4=fmaf(a4,al,w0*x4); a5=fmaf(a5,al,w0*x5); a6=fmaf(a6,al,w0*x6); a7=fmaf(a7,al,w0*x7);
        m_run = mn;
    }
    __shared__ float sm_m[NW];
    __shared__ float sm_l[NW];
    __shared__ float4 sm_a[NW][64];
    if (lane == 0) { sm_m[wid] = m_run; sm_l[wid] = l_run; }
    sm_a[wid][lane * 2 + 0] = make_float4(a0, a1, a2, a3);
    sm_a[wid][lane * 2 + 1] = make_float4(a4, a5, a6, a7);
    __syncthreads();
    if (wid == 0) {
        float mm = -1e30f;
        #pragma unroll
        for (int s = 0; s < NW; ++s) if (sm_l[s] > 0.0f) mm = fmaxf(mm, sm_m[s]);
        float lt = 0.0f, c0=0,c1=0,c2=0,c3=0,c4=0,c5=0,c6=0,c7=0;
        #pragma unroll
        for (int s = 0; s < NW; ++s) {
            float ls = sm_l[s];
            if (ls > 0.0f) {
                float w = nv_fast_exp2f(sm_m[s] - mm);
                lt = fmaf(w, ls, lt);
                float4 p0 = sm_a[s][lane * 2 + 0], p1 = sm_a[s][lane * 2 + 1];
                c0=fmaf(w,p0.x,c0); c1=fmaf(w,p0.y,c1); c2=fmaf(w,p0.z,c2); c3=fmaf(w,p0.w,c3);
                c4=fmaf(w,p1.x,c4); c5=fmaf(w,p1.y,c5); c6=fmaf(w,p1.z,c6); c7=fmaf(w,p1.w,c7);
            }
        }
        float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(lt, 1e-30f);
        float vo[8] = { c0, c1, c2, c3, c4, c5, c6, c7 };
        nv_quant_store_q8_1(vo, inv_l, &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)], lane);
    }
}
extern "C" __global__ __launch_bounds__(256) void nv_attn_smem_8w_u4(const float* q, const uint16_t* k, const uint16_t* v, const float* g, BlockQ8_1* o, const int* p, int M, int cap, int sl, int win) { nv_attn_smem_u4_impl<8>(q,k,v,g,o,p,M,cap,sl,win); }
extern "C" __global__ __launch_bounds__(512) void nv_attn_smem_16w_u4(const float* q, const uint16_t* k, const uint16_t* v, const float* g, BlockQ8_1* o, const int* p, int M, int cap, int sl, int win) { nv_attn_smem_u4_impl<16>(q,k,v,g,o,p,M,cap,sl,win); }

extern "C" __global__ __launch_bounds__(256) void nv_argmax_s1_f4(
    const float* __restrict__ logits, float* __restrict__ part_val, int* __restrict__ part_idx, int V, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x, bid = blockIdx.x, V4 = V >> 2;
    const float4* row4 = (const float4*)(logits + (size_t)m * V);
    float bv = -1e30f;
    int bi = 0;
    for (int i = bid * 256 + tid; i < V4; i += gridDim.x * 256) {
        float4 v = __ldg(&row4[i]);
        int b = i << 2;
        if (v.x > bv) { bv = v.x; bi = b + 0; }
        if (v.y > bv) { bv = v.y; bi = b + 1; }
        if (v.z > bv) { bv = v.z; bi = b + 2; }
        if (v.w > bv) { bv = v.w; bi = b + 3; }
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, bv, off);
        int oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (ov > bv) { bv = ov; bi = oi; }
    }
    __shared__ float sv[8];
    __shared__ int si[8];
    int wid = tid >> 5, lane = tid & 31;
    if (lane == 0) { sv[wid] = bv; si[wid] = bi; }
    __syncthreads();
    if (wid == 0) {
        float cv = (lane < 8) ? sv[lane] : -1e30f;
        int ci = (lane < 8) ? si[lane] : 0;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, cv, off);
            int oi = __shfl_down_sync(0xffffffffu, ci, off);
            if (ov > cv) { cv = ov; ci = oi; }
        }
        if (lane == 0) {
            part_val[(size_t)m * gridDim.x + bid] = cv;
            part_idx[(size_t)m * gridDim.x + bid] = ci;
        }
    }
}

// ---------------------------------------------------------------------
// Prefill SoA Activations + W4x8 k32_k10 MMA GEMM (109.8-111.7 TOPS)
// ---------------------------------------------------------------------
extern "C" __global__ void nv_res_add_rmsnorm_q81_soa(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M, float eps
) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb = K >> 5;
    float* xr = x + (size_t)m * K;
    const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += 256) {
        float v = xr[i] + (rr ? rr[i] : 0.0f);
        xr[i] = v;
        ss += v * v;
    }
    ss = warp_sum(ss);
    __shared__ float sm[8];
    if (lane == 0) sm[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps);
    }
    __syncthreads();
    float rs = sm[0];
    for (int b = wid; b < nb; b += 8) {
        int col = b * 32 + lane;
        float val = xr[col] * rs * w[col];
        if (y_f32) y_f32[(size_t)m * K + col] = val;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
        float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(val * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        if (lane == 0) X_d[(size_t)b * M + m] = d;
        uint32_t qb = (uint32_t)(uint8_t)(int8_t)q;
        int base = lane & ~3;
        uint32_t pk = __shfl_sync(0xffffffffu, qb, base)
                    | (__shfl_sync(0xffffffffu, qb, base + 1) << 8)
                    | (__shfl_sync(0xffffffffu, qb, base + 2) << 16)
                    | (__shfl_sync(0xffffffffu, qb, base + 3) << 24);
        if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
    }
}

extern "C" __global__ void nv_geglu_exact_q81_soa(
    const float* __restrict__ gate, const float* __restrict__ up,
    uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M
) {
    int nb = K >> 5, idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb, lane = threadIdx.x & 31, col = b * 32 + lane;
    float g = gate[(size_t)m * K + col], u = up[(size_t)m * K + col];
    float val = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
    float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(val * id);
    if (q > 127) q = 127;
    if (q < -127) q = -127;
    if (lane == 0) X_d[(size_t)b * M + m] = d;
    uint32_t qb = (uint32_t)(uint8_t)(int8_t)q;
    int base = lane & ~3;
    uint32_t pk = __shfl_sync(0xffffffffu, qb, base)
                | (__shfl_sync(0xffffffffu, qb, base + 1) << 8)
                | (__shfl_sync(0xffffffffu, qb, base + 2) << 16)
                | (__shfl_sync(0xffffffffu, qb, base + 3) << 24);
    if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
}

extern "C" __global__ void nv_q81_aos_to_soa(
    const BlockQ8_1* __restrict__ X, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M
) {
    int nb = K >> 5, idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= M * nb) return;
    int m = idx / nb, b = idx - m * nb;
    const BlockQ8_1* xb = &X[idx];
    X_q[((size_t)m * nb + b) * 2 + 0] = make_uint4(xb->qs[0], xb->qs[1], xb->qs[2], xb->qs[3]);
    X_q[((size_t)m * nb + b) * 2 + 1] = make_uint4(xb->qs[4], xb->qs[5], xb->qs[6], xb->qs[7]);
    X_d[(size_t)b * M + m] = xb->d;
}

extern "C" __global__ __launch_bounds__(128) void nv_gate_proj_sigmoid_q80_soa(
    const uint8_t* __restrict__ W_q80, const uint4* __restrict__ X_q, const float* __restrict__ X_d,
    float* __restrict__ G_out, int M
) {
    int m = blockIdx.y, wid = threadIdx.x >> 5, lane = threadIdx.x & 31, nh = blockIdx.x * 4 + wid;
    if (m >= M || nh >= 16) return;
    float acc = 0.0f;
    const int nb32 = 80;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)nh * nb32 + b) * 34;
        float wd = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        float xd = __ldg(&X_d[(size_t)b * M + m]);
        const uint32_t* xp = (const uint32_t*)X_q + ((size_t)m * nb32 + b) * 8;
        int s = 0;
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            const uint8_t* q = bp + 2 + i * 4;
            int wq = (int)((uint32_t)q[0] | ((uint32_t)q[1] << 8) | ((uint32_t)q[2] << 16) | ((uint32_t)q[3] << 24));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s) : "r"(wq), "r"((int)__ldg(&xp[i])), "r"(s));
        }
        acc = fmaf(wd * xd, (float)s, acc);
    }
    acc = warp_sum(acc);
    if (lane == 0) G_out[(size_t)m * 16 + nh] = 1.0f / (1.0f + nv_fast_exp2f(-acc * 1.4426950408889634f));
}

extern "C" __global__ void nv_zero_f32_u4(float4* __restrict__ p, int n4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n4) p[i] = make_float4(0.0f, 0.0f, 0.0f, 0.0f);
}

template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K, int KMAX>
__device__ __forceinline__ void nv_w4x8_k32_impl(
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
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn;
    uint32_t* smX = (uint32_t*)smX4;
    float* smXd = (float*)(smX4 + NBUF * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * ROW_U4; idx += NTHR) {
            int c4 = idx & 7, rm = idx >> 3;
            uint4* dst = &smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, c4)];
            if (m0 + rm < M) {
                nv_cp_async_16b(dst, &X_q[(size_t)(m0 + rm) * (nb * 2) + b0 * 2 + c4]);
            } else {
                *dst = make_uint4(0, 0, 0, 0);
            }
        }
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int rm = idx & (BM - 1), bk = idx / BM;
            smXd[(buf * BK_BLKS + bk) * BM + rm] = (m0 + rm < M) ? __ldg(&X_d[(size_t)(b0 + bk) * M + m0 + rm]) : 0.0f;
        }
        nv_cp_async_commit();
    };
    float acc[MT][4] = {};
    #pragma unroll
    for (int i = 0; i < NBUF - 1; ++i) { if (st0 + i < st1) load_x(st0 + i, i); }
    if constexpr (NBUF == 2) nv_cp_async_wait<0>(); else nv_cp_async_wait<NBUF - 2>();
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int iter = st - st0, cur = iter % NBUF, ld_st = st + (NBUF - 1);
        if (ld_st < st1) load_x(ld_st, (iter + NBUF - 1) % NBUF);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        int row_e = tile * 16 + gid;
        uint32_t e0a = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     p0 + 0, n_pairs)]);
        uint32_t e1a = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, p0 + 0, n_pairs)]);
        uint32_t e0b = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     p0 + 1, n_pairs)]);
        uint32_t e1b = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, p0 + 1, n_pairs)]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wl = (bk == 0) ? wp0.x : (bk == 1 ? wp0.z : (bk == 2 ? wp1.x : wp1.z));
            uint32_t wh = (bk == 0) ? wp0.y : (bk == 1 ? wp0.w : (bk == 2 ? wp1.y : wp1.w));
            uint16_t s0p = (uint16_t)((bk & 1) ? ((bk < 2 ? e0a : e0b) >> 16) : ((bk < 2 ? e0a : e0b) & 0xFFFFu));
            uint16_t s1p = (uint16_t)((bk & 1) ? ((bk < 2 ? e1a : e1b) >> 16) : ((bk < 2 ? e1a : e1b) & 0xFFFFu));
            float w0l, w0h, w1l, w1h;
            nv_e4m3x2_to_f32x2(s0p, w0l, w0h);
            nv_e4m3x2_to_f32x2(s1p, w1l, w1h);
            float sm0 = fmaxf(w0l, w0h), sm1 = fmaxf(w1l, w1h);
            uint32_t kl0 = (sm0 > 0.0f) ? (uint32_t)__float2int_rn(w0l / sm0 * (float)KMAX) : 0u;
            uint32_t kh0 = (sm0 > 0.0f) ? (uint32_t)__float2int_rn(w0h / sm0 * (float)KMAX) : 0u;
            uint32_t kl1 = (sm1 > 0.0f) ? (uint32_t)__float2int_rn(w1l / sm1 * (float)KMAX) : 0u;
            uint32_t kh1 = (sm1 > 0.0f) ? (uint32_t)__float2int_rn(w1h / sm1 * (float)KMAX) : 0u;
            uint32_t a0 = nv_fp4x4_to_s8x4_k10(wl & 0xFFFFu, kl0), a1 = nv_fp4x4_to_s8x4_k10(wl >> 16, kl1);
            uint32_t a2 = nv_fp4x4_to_s8x4_k10(wh & 0xFFFFu, kh0), a3 = nv_fp4x4_to_s8x4_k10(wh >> 16, kh1);
            int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                nv_mma_k32_s8(d[mi][0], d[mi][1], d[mi][2], d[mi][3], a0, a1, a2, a3, rp[x_col(mr, bk * 2) * 4 + t], rp[x_col(mr, bk * 2 + 1) * 4 + t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xd0 = smXd[(cur * 4 + bk) * BM + mb + col0], xd1 = smXd[(cur * 4 + bk) * BM + mb + col1];
                acc[mi][0] = fmaf(sm0 * xd0, (float)d[mi][0], acc[mi][0]);
                acc[mi][1] = fmaf(sm0 * xd1, (float)d[mi][1], acc[mi][1]);
                acc[mi][2] = fmaf(sm1 * xd0, (float)d[mi][2], acc[mi][2]);
                acc[mi][3] = fmaf(sm1 * xd1, (float)d[mi][3], acc[mi][3]);
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) nv_cp_async_wait<0>(); else if (ld_st < st1) nv_cp_async_wait<NBUF - 2>(); else nv_cp_async_wait<0>();
            __syncthreads();
        }
    }
    float ep = (0.5f / (float)KMAX) * g_w;
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            if (mc0 < M) {
                atomicAdd(&Y[(size_t)mc0 * N + r0], acc[mi][0] * ep);
                atomicAdd(&Y[(size_t)mc0 * N + r1], acc[mi][2] * ep);
            }
            if (mc1 < M) {
                atomicAdd(&Y[(size_t)mc1 * N + r0], acc[mi][1] * ep);
                atomicAdd(&Y[(size_t)mc1 * N + r1], acc[mi][3] * ep);
            }
        } else {
            if (mc0 < M) {
                Y[(size_t)mc0 * N + r0] = acc[mi][0] * ep;
                Y[(size_t)mc0 * N + r1] = acc[mi][2] * ep;
            }
            if (mc1 < M) {
                Y[(size_t)mc1 * N + r0] = acc[mi][1] * ep;
                Y[(size_t)mc1 * N + r1] = acc[mi][3] * ep;
            }
        }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4x8_k32_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nv_w4x8_k32_impl<64,128,8,1,2,false,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4x8_k32_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nv_w4x8_k32_impl<64,128,8,1,3,false,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4x8_k32_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nv_w4x8_k32_impl<64,128,8,1,2,true,10>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4x8_k32_n3_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nv_w4x8_k32_impl<64,128,8,1,3,true,10>(a,b,xq,xd,y,N,K,M,gw); }

// ---------------------------------------------------------------------
// True Dual-Quantized NVFP4 x NVFP4 (W4 x A4) Modules:
//   - Branchless exact IEEE-RNE f32 -> E2M1 quantizer
//   - Zero-DRAM-temp warp-cooperative dynamic NVFP4 activation quantizers
//   - Bit-exact K=16 W4xA4 MMA (rel_l2=0.00e0) & fast K=64_k10 W4xA4 MMA
//   - True W4xA4 M=1/2/4/7/8 decode & fused M=1 FFN (zero Q8_1 path!)
// ---------------------------------------------------------------------
__device__ __forceinline__ void nv_mma_k16_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%7,%8,%9,%10};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(b0),"r"(0),"r"(0),"r"(0),"r"(0));
}
__device__ __forceinline__ void nv_mma_k32_s8_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%10,%11,%12,%13};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(c0),"r"(c1),"r"(c2),"r"(c3));
}
__device__ __forceinline__ void nv_decode_u4_to_s8_k10(uint4 v, uint32_t k_lo, uint32_t k_hi, uint4& o0, uint4& o1) {
    o0.x = nv_fp4x4_to_s8x4_k10(v.x & 0xFFFFu, k_lo); o0.y = nv_fp4x4_to_s8x4_k10(v.x >> 16, k_lo);
    o0.z = nv_fp4x4_to_s8x4_k10(v.y & 0xFFFFu, k_lo); o0.w = nv_fp4x4_to_s8x4_k10(v.y >> 16, k_lo);
    o1.x = nv_fp4x4_to_s8x4_k10(v.z & 0xFFFFu, k_hi); o1.y = nv_fp4x4_to_s8x4_k10(v.z >> 16, k_hi);
    o1.z = nv_fp4x4_to_s8x4_k10(v.w & 0xFFFFu, k_hi); o1.w = nv_fp4x4_to_s8x4_k10(v.w >> 16, k_hi);
}
// RHT = D * H16 * D with a fixed random sign vector D shared by weights and activations.
// Symmetric + orthogonal + involution (T^T T = I, T^2 = I), matching the NVFP4 paper's
// random Hadamard transform semantics without changing the block-wise dot product.
__device__ __forceinline__ float nv_rht_sign16(int lane16) {
    const uint32_t mask = 0xA5C3u;
    return ((mask >> (lane16 & 15)) & 1u) ? -1.0f : 1.0f;
}
__device__ __forceinline__ void nv_wht16_local(float v[16]) {
    #pragma unroll
    for (int i = 0; i < 16; ++i) v[i] *= nv_rht_sign16(i);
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
    for (int i = 0; i < 16; ++i) v[i] *= 0.25f * nv_rht_sign16(i);
}
__device__ __forceinline__ float nv_warp_wht16(float v, int lane16) {
    float s = nv_rht_sign16(lane16);
    v *= s;
    #pragma unroll
    for (int d = 1; d < 16; d <<= 1) {
        float o = __shfl_xor_sync(0xffffffffu, v, d);
        v = (lane16 & d) ? (o - v) : (v + o);
    }
    return v * 0.25f * s;
}
__device__ __forceinline__ void nv_quant_32_warp_fast(
    float v, float gs, float inv_gs, int use_ceil, uint4& out_fp4, uint16_t& out_e2, int lane
) {
    float am = fabsf(v);
    #pragma unroll
    for (int d = 8; d > 0; d >>= 1) am = fmaxf(am, __shfl_xor_sync(0xffffffffu, am, d));
    uint8_t e = 0;
    float inv_s = 0.0f;
    if (am > 0.0f && gs > 0.0f) {
        e = nv_f32_to_e4m3((am * (1.0f / 6.0f)) * inv_gs);
        float sc = nv_e4m3_to_f32(e) * gs;
        if (use_ceil && sc < am * (1.0f / 6.0f) && e < 0x7Eu) {
            e = (uint8_t)(e + 1);
            sc = nv_e4m3_to_f32(e) * gs;
        }
        inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    }
    uint32_t nib = nv_f32_to_e2m1_fast(v, inv_s);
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

extern "C" __global__ __launch_bounds__(512) void nv_res_rmsnorm_nvfp4_fast(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, float eps, int use_ceil, int use_wht
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    float* xr = x + (size_t)m * K;
    const float* rr = res ? (res + (size_t)m * K) : nullptr;
    __shared__ float sm[16];
    float reg[5];
    float ss = 0.0f;
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int i = ((wid + k * 16) << 5) + lane;
        float v = xr[i];
        if (rr) { v += rr[i]; xr[i] = v; }
        reg[k] = v;
        ss = fmaf(v, v, ss);
    }
    ss = warp_sum(ss);
    if (lane == 0) sm[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? sm[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) sm[0] = rsqrtf(v * (1.0f / 2560.0f) + eps);
    }
    __syncthreads();
    float rs = sm[0], am = 0.0f;
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int i = ((wid + k * 16) << 5) + lane;
        float v = reg[k] * rs * __ldg(&w[i]);
        if (y_f32) y_f32[(size_t)m * 2560 + i] = v;
        if (use_wht) v = nv_warp_wht16(v, lane & 15);
        reg[k] = v;
        am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am);
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f;
            sm[0] = gs;
            sm[1] = 1.0f / gs;
            X_gs[m] = gs;
        }
    }
    __syncthreads();
    float gs = sm[0], inv_gs = sm[1];
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int b = wid + k * 16;
        uint4 pk;
        uint16_t e2;
        nv_quant_32_warp_fast(reg[k], gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) {
            X_fp4[(size_t)m * 80 + b] = pk;
            X_e4x2[(size_t)b * M + m] = e2;
        }
    }
}

extern "C" __global__ __launch_bounds__(512) void nv_geglu_nvfp4_fast(
    const float* __restrict__ gate, const float* __restrict__ up,
    uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, int use_ceil, int use_wht
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5, nb32 = K >> 5;
    __shared__ float sm[16];
    extern __shared__ float sm_v[];
    float am = 0.0f;
    for (int i = tid; i < K; i += 512) {
        float g = __ldg(&gate[(size_t)m * K + i]), u = __ldg(&up[(size_t)m * K + i]);
        float v = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
        if (use_wht) v = nv_warp_wht16(v, lane & 15);
        sm_v[i] = v;
        am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am);
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f;
            sm[0] = gs;
            sm[1] = 1.0f / gs;
            X_gs[m] = gs;
        }
    }
    __syncthreads();
    float gs = sm[0], inv_gs = sm[1];
    for (int b = wid; b < nb32; b += 16) {
        uint4 pk;
        uint16_t e2;
        nv_quant_32_warp_fast(sm_v[(b << 5) + lane], gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) {
            X_fp4[(size_t)m * nb32 + b] = pk;
            X_e4x2[(size_t)b * M + m] = e2;
        }
    }
}

extern "C" __global__ __launch_bounds__(512) void nv_f32_to_nvfp4_soa_fast(
    const float* __restrict__ X, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, int use_ceil, int use_wht
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5, nb32 = K >> 5;
    const float* xp = X + (size_t)m * K;
    __shared__ float sm[16];
    float am = 0.0f;
    for (int b = wid; b < nb32; b += 16) {
        float v = __ldg(&xp[(b << 5) + lane]);
        if (use_wht) v = nv_warp_wht16(v, lane & 15);
        am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am);
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f;
            sm[0] = gs;
            sm[1] = 1.0f / gs;
            X_gs[m] = gs;
        }
    }
    __syncthreads();
    float gs = sm[0], inv_gs = sm[1];
    for (int b = wid; b < nb32; b += 16) {
        float v = __ldg(&xp[(b << 5) + lane]);
        if (use_wht) v = nv_warp_wht16(v, lane & 15);
        uint4 pk;
        uint16_t e2;
        nv_quant_32_warp_fast(v, gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) {
            X_fp4[(size_t)m * nb32 + b] = pk;
            X_e4x2[(size_t)b * M + m] = e2;
        }
    }
}

template<int NW>
__device__ __forceinline__ void nv_attn_smem_f32_u4_impl(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate, float* __restrict__ ao_f32, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, m = blockIdx.y;
    if (m >= M) return;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31, kvh = qh >> 2;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2, q1=qa.y*scale_log2, q2=qa.z*scale_log2, q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2, q5=qb.y*scale_log2, q6=qb.z*scale_log2, q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    int p = start_p + wid;
    for (; p + 3 * NW < end_p; p += 4 * NW) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        int s1 = is_sliding ? ((p + NW) & (cap - 1)) : (p + NW);
        int s2 = is_sliding ? ((p + 2 * NW) & (cap - 1)) : (p + 2 * NW);
        int s3 = is_sliding ? ((p + 3 * NW) & (cap - 1)) : (p + 3 * NW);
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 k1 = __ldg((const uint4*)(Kc + (size_t)s1 * 1024 + kvh_off));
        uint4 k2 = __ldg((const uint4*)(Kc + (size_t)s2 * 1024 + kvh_off));
        uint4 k3 = __ldg((const uint4*)(Kc + (size_t)s3 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        nv_fp16x2_to_f32x2(k0.x,x0,x1); nv_fp16x2_to_f32x2(k0.y,x2,x3); nv_fp16x2_to_f32x2(k0.z,x4,x5); nv_fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        nv_fp16x2_to_f32x2(k1.x,x0,x1); nv_fp16x2_to_f32x2(k1.y,x2,x3); nv_fp16x2_to_f32x2(k1.z,x4,x5); nv_fp16x2_to_f32x2(k1.w,x6,x7);
        float d1 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        nv_fp16x2_to_f32x2(k2.x,x0,x1); nv_fp16x2_to_f32x2(k2.y,x2,x3); nv_fp16x2_to_f32x2(k2.z,x4,x5); nv_fp16x2_to_f32x2(k2.w,x6,x7);
        float d2 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        nv_fp16x2_to_f32x2(k3.x,x0,x1); nv_fp16x2_to_f32x2(k3.y,x2,x3); nv_fp16x2_to_f32x2(k3.z,x4,x5); nv_fp16x2_to_f32x2(k3.w,x6,x7);
        float d3 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, fmaxf(fmaxf(d0, d1), fmaxf(d2, d3)));
        float al = nv_fast_exp2f(m_run - mn);
        float w0 = nv_fast_exp2f(d0 - mn), w1 = nv_fast_exp2f(d1 - mn), w2 = nv_fast_exp2f(d2 - mn), w3 = nv_fast_exp2f(d3 - mn);
        l_run = fmaf(l_run, al, (w0 + w1) + (w2 + w3));
        a0*=al; a1*=al; a2*=al; a3*=al; a4*=al; a5*=al; a6*=al; a7*=al;
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        uint4 v1 = __ldg((const uint4*)(Vc + (size_t)s1 * 1024 + kvh_off));
        uint4 v2 = __ldg((const uint4*)(Vc + (size_t)s2 * 1024 + kvh_off));
        uint4 v3 = __ldg((const uint4*)(Vc + (size_t)s3 * 1024 + kvh_off));
        nv_fp16x2_to_f32x2(v0.x,x0,x1); nv_fp16x2_to_f32x2(v0.y,x2,x3); nv_fp16x2_to_f32x2(v0.z,x4,x5); nv_fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(w0,x0,a0); a1=fmaf(w0,x1,a1); a2=fmaf(w0,x2,a2); a3=fmaf(w0,x3,a3); a4=fmaf(w0,x4,a4); a5=fmaf(w0,x5,a5); a6=fmaf(w0,x6,a6); a7=fmaf(w0,x7,a7);
        nv_fp16x2_to_f32x2(v1.x,x0,x1); nv_fp16x2_to_f32x2(v1.y,x2,x3); nv_fp16x2_to_f32x2(v1.z,x4,x5); nv_fp16x2_to_f32x2(v1.w,x6,x7);
        a0=fmaf(w1,x0,a0); a1=fmaf(w1,x1,a1); a2=fmaf(w1,x2,a2); a3=fmaf(w1,x3,a3); a4=fmaf(w1,x4,a4); a5=fmaf(w1,x5,a5); a6=fmaf(w1,x6,a6); a7=fmaf(w1,x7,a7);
        nv_fp16x2_to_f32x2(v2.x,x0,x1); nv_fp16x2_to_f32x2(v2.y,x2,x3); nv_fp16x2_to_f32x2(v2.z,x4,x5); nv_fp16x2_to_f32x2(v2.w,x6,x7);
        a0=fmaf(w2,x0,a0); a1=fmaf(w2,x1,a1); a2=fmaf(w2,x2,a2); a3=fmaf(w2,x3,a3); a4=fmaf(w2,x4,a4); a5=fmaf(w2,x5,a5); a6=fmaf(w2,x6,a6); a7=fmaf(w2,x7,a7);
        nv_fp16x2_to_f32x2(v3.x,x0,x1); nv_fp16x2_to_f32x2(v3.y,x2,x3); nv_fp16x2_to_f32x2(v3.z,x4,x5); nv_fp16x2_to_f32x2(v3.w,x6,x7);
        a0=fmaf(w3,x0,a0); a1=fmaf(w3,x1,a1); a2=fmaf(w3,x2,a2); a3=fmaf(w3,x3,a3); a4=fmaf(w3,x4,a4); a5=fmaf(w3,x5,a5); a6=fmaf(w3,x6,a6); a7=fmaf(w3,x7,a7);
        m_run = mn;
    }
    for (; p < end_p; p += NW) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        nv_fp16x2_to_f32x2(k0.x,x0,x1); nv_fp16x2_to_f32x2(k0.y,x2,x3); nv_fp16x2_to_f32x2(k0.z,x4,x5); nv_fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, d0), al = nv_fast_exp2f(m_run - mn), w0 = nv_fast_exp2f(d0 - mn);
        l_run = fmaf(l_run, al, w0);
        nv_fp16x2_to_f32x2(v0.x,x0,x1); nv_fp16x2_to_f32x2(v0.y,x2,x3); nv_fp16x2_to_f32x2(v0.z,x4,x5); nv_fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(a0,al,w0*x0); a1=fmaf(a1,al,w0*x1); a2=fmaf(a2,al,w0*x2); a3=fmaf(a3,al,w0*x3);
        a4=fmaf(a4,al,w0*x4); a5=fmaf(a5,al,w0*x5); a6=fmaf(a6,al,w0*x6); a7=fmaf(a7,al,w0*x7);
        m_run = mn;
    }
    __shared__ float sm_m[NW];
    __shared__ float sm_l[NW];
    __shared__ float4 sm_a[NW][64];
    if (lane == 0) { sm_m[wid] = m_run; sm_l[wid] = l_run; }
    sm_a[wid][lane * 2 + 0] = make_float4(a0, a1, a2, a3);
    sm_a[wid][lane * 2 + 1] = make_float4(a4, a5, a6, a7);
    __syncthreads();
    if (wid == 0) {
        float mm = -1e30f;
        #pragma unroll
        for (int s = 0; s < NW; ++s) if (sm_l[s] > 0.0f) mm = fmaxf(mm, sm_m[s]);
        float lt = 0.0f, c0=0,c1=0,c2=0,c3=0,c4=0,c5=0,c6=0,c7=0;
        #pragma unroll
        for (int s = 0; s < NW; ++s) {
            float ls = sm_l[s];
            if (ls > 0.0f) {
                float w = nv_fast_exp2f(sm_m[s] - mm);
                lt = fmaf(w, ls, lt);
                float4 p0 = sm_a[s][lane * 2 + 0], p1 = sm_a[s][lane * 2 + 1];
                c0=fmaf(w,p0.x,c0); c1=fmaf(w,p0.y,c1); c2=fmaf(w,p0.z,c2); c3=fmaf(w,p0.w,c3);
                c4=fmaf(w,p1.x,c4); c5=fmaf(w,p1.y,c5); c6=fmaf(w,p1.z,c6); c7=fmaf(w,p1.w,c7);
            }
        }
        float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(lt, 1e-30f);
        float4* dst = (float4*)(ao_f32 + (size_t)m * 4096 + qh * 256 + lane * 8);
        dst[0] = make_float4(c0 * inv_l, c1 * inv_l, c2 * inv_l, c3 * inv_l);
        dst[1] = make_float4(c4 * inv_l, c5 * inv_l, c6 * inv_l, c7 * inv_l);
    }
}
extern "C" __global__ __launch_bounds__(256) void nv_attn_smem_8w_f32_u4(const float* q, const uint16_t* k, const uint16_t* v, const float* g, float* o, const int* p, int M, int cap, int sl, int win) { nv_attn_smem_f32_u4_impl<8>(q,k,v,g,o,p,M,cap,sl,win); }
extern "C" __global__ __launch_bounds__(512) void nv_attn_smem_16w_f32_u4(const float* q, const uint16_t* k, const uint16_t* v, const float* g, float* o, const int* p, int M, int cap, int sl, int win) { nv_attn_smem_f32_u4_impl<16>(q,k,v,g,o,p,M,cap,sl,win); }

// Query-tiled GQA prefill attention: BQ=16 queries x 4 GQA heads = 64 rows share each KV read!
// 16 KB static SMEM (zero dynamic SMEM), exact causal + sliding window masking, zero OOB.
extern "C" __global__ __launch_bounds__(512) void nv_attn_prefill_gqa16_f32(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate, float* __restrict__ ao_f32, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    constexpr int BQ = 16;
    constexpr int TK = 16;
    const int kvh = blockIdx.x;
    const int m_base = blockIdx.y * BQ;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int m = m_base + wid;
    const bool active = (m < M);
    const int base_pos = *pos_ptr;
    const int pos_q = base_pos + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = active ? (pos_q + 1) : 0;
    const int cta_start = is_sliding ? max(0, base_pos + m_base - window + 1) : 0;
    const int cta_end = base_pos + min(m_base + BQ, M);
    const float scale_log2 = 0.0625f * 1.4426950408889634f;

    float q0[4], q1[4], q2[4], q3[4], q4[4], q5[4], q6[4], q7[4];
    float a0[4] = {}, a1[4] = {}, a2[4] = {}, a3[4] = {}, a4[4] = {}, a5[4] = {}, a6[4] = {}, a7[4] = {};
    float m_run[4] = { -1e30f, -1e30f, -1e30f, -1e30f };
    float l_run[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
    if (active) {
        #pragma unroll
        for (int g = 0; g < 4; ++g) {
            int qh = kvh * 4 + g;
            const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
            float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
            q0[g]=qa.x*scale_log2; q1[g]=qa.y*scale_log2; q2[g]=qa.z*scale_log2; q3[g]=qa.w*scale_log2;
            q4[g]=qb.x*scale_log2; q5[g]=qb.y*scale_log2; q6[g]=qb.z*scale_log2; q7[g]=qb.w*scale_log2;
        }
    }

    __shared__ __align__(16) uint4 smK[TK][32];
    __shared__ __align__(16) uint4 smV[TK][32];
    const int kvh_off = kvh * 256;
    const int load_t = wid;
    const int load_col = lane;

    for (int p0 = cta_start; p0 < cta_end; p0 += TK) {
        int lim = min(TK, cta_end - p0);
        if (load_t < lim) {
            int p = p0 + load_t;
            int s = is_sliding ? (p & (cap - 1)) : p;
            smK[load_t][load_col] = __ldg((const uint4*)(Kc + (size_t)s * 1024 + kvh_off + load_col * 8));
            smV[load_t][load_col] = __ldg((const uint4*)(Vc + (size_t)s * 1024 + kvh_off + load_col * 8));
        }
        __syncthreads();
        if (active) {
            for (int t = 0; t < lim; ++t) {
                int p = p0 + t;
                if (p < start_p || p >= end_p) continue;
                uint4 kv = smK[t][lane];
                float x0,x1,x2,x3,x4,x5,x6,x7;
                nv_fp16x2_to_f32x2(kv.x,x0,x1); nv_fp16x2_to_f32x2(kv.y,x2,x3);
                nv_fp16x2_to_f32x2(kv.z,x4,x5); nv_fp16x2_to_f32x2(kv.w,x6,x7);
                float d[4];
                #pragma unroll
                for (int g = 0; g < 4; ++g) {
                    float dp = fmaf(q0[g],x0,fmaf(q1[g],x1,fmaf(q2[g],x2,fmaf(q3[g],x3,fmaf(q4[g],x4,fmaf(q5[g],x5,fmaf(q6[g],x6,q7[g]*x7)))))));
                    d[g] = __shfl_sync(0xffffffffu, warp_sum(dp), 0);
                }
                uint4 vv = smV[t][lane];
                nv_fp16x2_to_f32x2(vv.x,x0,x1); nv_fp16x2_to_f32x2(vv.y,x2,x3);
                nv_fp16x2_to_f32x2(vv.z,x4,x5); nv_fp16x2_to_f32x2(vv.w,x6,x7);
                #pragma unroll
                for (int g = 0; g < 4; ++g) {
                    float mn = fmaxf(m_run[g], d[g]);
                    float al = nv_fast_exp2f(m_run[g] - mn);
                    float w = nv_fast_exp2f(d[g] - mn);
                    l_run[g] = fmaf(l_run[g], al, w);
                    a0[g]=fmaf(a0[g],al,w*x0); a1[g]=fmaf(a1[g],al,w*x1); a2[g]=fmaf(a2[g],al,w*x2); a3[g]=fmaf(a3[g],al,w*x3);
                    a4[g]=fmaf(a4[g],al,w*x4); a5[g]=fmaf(a5[g],al,w*x5); a6[g]=fmaf(a6[g],al,w*x6); a7[g]=fmaf(a7[g],al,w*x7);
                    m_run[g] = mn;
                }
            }
        }
        __syncthreads();
    }

    if (active) {
        #pragma unroll
        for (int g = 0; g < 4; ++g) {
            int qh = kvh * 4 + g;
            float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(l_run[g], 1e-30f);
            float4* dst = (float4*)(ao_f32 + (size_t)m * 4096 + qh * 256 + lane * 8);
            dst[0] = make_float4(a0[g] * inv_l, a1[g] * inv_l, a2[g] * inv_l, a3[g] * inv_l);
            dst[1] = make_float4(a4[g] * inv_l, a5[g] * inv_l, a6[g] * inv_l, a7[g] * inv_l);
        }
    }
}

extern "C" __global__ __launch_bounds__(128) void nv_gate_proj_sigmoid_q80_f32(
    const uint8_t* __restrict__ W_q80, const float* __restrict__ X, float* __restrict__ G_out, int H, int NH, int M
) {
    int m = blockIdx.y, wid = threadIdx.x >> 5, lane = threadIdx.x & 31, nh = blockIdx.x * 4 + wid;
    if (m >= M || nh >= NH) return;
    int nb32 = H >> 5;
    float sum = 0.0f;
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)nh * nb32 + b) * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        const int8_t* qs = (const int8_t*)(bp + 2);
        const float* xr = X + (size_t)m * H + b * 32;
        float bs = 0.0f;
        #pragma unroll
        for (int l = 0; l < 32; ++l) bs = fmaf((float)qs[l], xr[l], bs);
        sum = fmaf(bs, d, sum);
    }
    sum = warp_sum(sum);
    if (lane == 0) G_out[(size_t)m * NH + nh] = 1.0f / (1.0f + nv_fast_exp2f(-sum * 1.4426950408889634f));
}

template<int RPT, int M_FIX>
__device__ __forceinline__ void nv_w4a4_m_impl(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * RPT;
    if (r0 >= N) return;
    float acc[RPT][M_FIX] = {};
    for (int b = lane; b < nb32; b += 32) {
        uint4 x0[M_FIX], x1[M_FIX];
        float xl[M_FIX], xh[M_FIX];
        #pragma unroll
        for (int m = 0; m < M_FIX; ++m) {
            nv_decode_u4_to_s8_6op(__ldg(&X_fp4[(size_t)m * nb32 + b]), x0[m], x1[m]);
            nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b * M_FIX + m]), xl[m], xh[m]);
        }
        #pragma unroll
        for (int rr = 0; rr < RPT; ++rr) {
            int row = r0 + rr;
            if (row >= N) break;
            uint4 w0, w1;
            nv_decode_u4_to_s8_6op(__ldg(&W_fp4[(size_t)row * nb32 + b]), w0, w1);
            float wl, wh;
            nv_e4m3x2_to_f32x2(__ldg(&W_e4x2[(size_t)row * nb32 + b]), wl, wh);
            #pragma unroll
            for (int m = 0; m < M_FIX; ++m) {
                int s0 = 0, s1 = 0;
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
    for (int rr = 0; rr < RPT; ++rr) {
        if (r0 + rr >= N) continue;
        #pragma unroll
        for (int m = 0; m < M_FIX; ++m) {
            float v = warp_sum(acc[rr][m]);
            if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * gw * __ldg(&X_gs[m]);
        }
    }
}
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m1(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_impl<4,1>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m2(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_impl<4,2>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m4(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_impl<4,4>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m7(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_impl<4,7>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m8(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_impl<4,8>(wf,we,xf,xe,xgs,y,N,K,gw); }

extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m_gen(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31, r0 = wid * 4;
    if (r0 >= N) return;
    float acc[4][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        uint4 x0[8], x1[8];
        float xl[8], xh[8];
        for (int m = 0; m < M; ++m) {
            nv_decode_u4_to_s8_6op(__ldg(&X_fp4[(size_t)m * nb32 + b]), x0[m], x1[m]);
            nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b * M + m]), xl[m], xh[m]);
        }
        #pragma unroll
        for (int rr = 0; rr < 4; ++rr) {
            int row = r0 + rr;
            if (row >= N) break;
            uint4 w0, w1;
            nv_decode_u4_to_s8_6op(__ldg(&W_fp4[(size_t)row * nb32 + b]), w0, w1);
            float wl, wh;
            nv_e4m3x2_to_f32x2(__ldg(&W_e4x2[(size_t)row * nb32 + b]), wl, wh);
            for (int m = 0; m < M; ++m) {
                int s0 = 0, s1 = 0;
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
    for (int rr = 0; rr < 4; ++rr) {
        if (r0 + rr >= N) break;
        for (int m = 0; m < M; ++m) {
            float v = warp_sum(acc[rr][m]);
            if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * gw * __ldg(&X_gs[m]);
        }
    }
}

template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void nv_w4a4_k16_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, ts = nb / BK_BLKS;
    const int spz = SPLIT_K ? (ts / gridDim.z) : ts;
    const int st0 = SPLIT_K ? (blockIdx.z * spz) : 0;
    const int st1 = SPLIT_K ? (st0 + spz) : ts;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1, tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn;
    uint32_t* smX = (uint32_t*)smX4;
    float* smXs = (float*)(smX4 + 2 * BM * ROW_U4);
    auto xc = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto ld = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int bk = idx & 3, rm = idx >> 2;
            if (m0 + rm < M) {
                uint4 fv = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + b0 + bk]);
                float sl, sh;
                nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)(b0 + bk) * M + m0 + rm]), sl, sh);
                smXs[(buf * 8 + bk * 2 + 0) * BM + rm] = sl;
                smXs[(buf * 8 + bk * 2 + 1) * BM + rm] = sh;
                uint4 q0, q1;
                nv_decode_u4_to_s8_6op(fv, q0, q1);
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, bk * 2 + 0)] = q0;
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, bk * 2 + 1)] = q1;
            } else {
                smXs[(buf * 8 + bk * 2 + 0) * BM + rm] = 0.0f;
                smXs[(buf * 8 + bk * 2 + 1) * BM + rm] = 0.0f;
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, bk * 2 + 0)] = make_uint4(0,0,0,0);
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, bk * 2 + 1)] = make_uint4(0,0,0,0);
            }
        }
    };
    float acc[MT][4] = {};
    ld(st0, 0);
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int cur = (st - st0) & 1;
        if (st + 1 < st1) ld(st + 1, cur ^ 1);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        int row_e = tile * 16 + gid;
        uint32_t e0a = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     p0 + 0, n_pairs)]);
        uint32_t e1a = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, p0 + 0, n_pairs)]);
        uint32_t e0b = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     p0 + 1, n_pairs)]);
        uint32_t e1b = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, p0 + 1, n_pairs)]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wl = (bk == 0) ? wp0.x : (bk == 1 ? wp0.z : (bk == 2 ? wp1.x : wp1.z));
            uint32_t wh = (bk == 0) ? wp0.y : (bk == 1 ? wp0.w : (bk == 2 ? wp1.y : wp1.w));
            uint16_t s0p = (uint16_t)((bk & 1) ? ((bk < 2 ? e0a : e0b) >> 16) : ((bk < 2 ? e0a : e0b) & 0xFFFFu));
            uint16_t s1p = (uint16_t)((bk & 1) ? ((bk < 2 ? e1a : e1b) >> 16) : ((bk < 2 ? e1a : e1b) & 0xFFFFu));
            uint32_t al0 = nv_fp4x4_to_s8x4_6op(wl & 0xFFFFu), al1 = nv_fp4x4_to_s8x4_6op(wl >> 16);
            uint32_t ah0 = nv_fp4x4_to_s8x4_6op(wh & 0xFFFFu), ah1 = nv_fp4x4_to_s8x4_6op(wh >> 16);
            float w0l, w0h, w1l, w1h;
            nv_e4m3x2_to_f32x2(s0p, w0l, w0h);
            nv_e4m3x2_to_f32x2(s1p, w1l, w1h);
            int dl[MT][4], dh[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                nv_mma_k16_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3],al0,al1,rp[xc(mr,bk*2)*4+t]);
                nv_mma_k16_s8(dh[mi][0],dh[mi][1],dh[mi][2],dh[mi][3],ah0,ah1,rp[xc(mr,bk*2+1)*4+t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xl0 = smXs[(cur*8+bk*2+0)*BM+mb+col0], xl1 = smXs[(cur*8+bk*2+0)*BM+mb+col1];
                float xh0 = smXs[(cur*8+bk*2+1)*BM+mb+col0], xh1 = smXs[(cur*8+bk*2+1)*BM+mb+col1];
                acc[mi][0] = fmaf(w0l*xl0,(float)dl[mi][0], fmaf(w0h*xh0,(float)dh[mi][0], acc[mi][0]));
                acc[mi][1] = fmaf(w0l*xl1,(float)dl[mi][1], fmaf(w0h*xh1,(float)dh[mi][1], acc[mi][1]));
                acc[mi][2] = fmaf(w1l*xl0,(float)dl[mi][2], fmaf(w1h*xh0,(float)dh[mi][2], acc[mi][2]));
                acc[mi][3] = fmaf(w1l*xl1,(float)dl[mi][3], fmaf(w1h*xh1,(float)dh[mi][3], acc[mi][3]));
            }
        }
        if (st + 1 < st1) __syncthreads();
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    float gw = 0.25f * g_w;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            if (mc0 < M) { float e0 = gw * __ldg(&X_gs[mc0]); atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*e0); }
            if (mc1 < M) { float e1 = gw * __ldg(&X_gs[mc1]); atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*e1); }
        } else {
            if (mc0 < M) { float e0 = gw * __ldg(&X_gs[mc0]); Y[(size_t)mc0*N+r0] = acc[mi][0]*e0; Y[(size_t)mc0*N+r1] = acc[mi][2]*e0; }
            if (mc1 < M) { float e1 = gw * __ldg(&X_gs[mc1]); Y[(size_t)mc1*N+r0] = acc[mi][1]*e1; Y[(size_t)mc1*N+r1] = acc[mi][3]*e1; }
        }
    }
}

template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void nv_w4a4_k64_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, ts = nb / BK_BLKS;
    const int spz = SPLIT_K ? (ts / gridDim.z) : ts;
    const int st0 = SPLIT_K ? (blockIdx.z * spz) : 0;
    const int st1 = SPLIT_K ? (st0 + spz) : ts;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1, tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn;
    uint32_t* smX = (uint32_t*)smX4;
    float* smXms = (float*)(smX4 + 2 * BM * ROW_U4);
    auto xc = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto ld = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        for (int idx = tid; idx < BM * 2; idx += NTHR) {
            int pr = idx & 1, rm = idx >> 1, ba = b0 + pr * 2, bb = ba + 1;
            if (m0 + rm < M) {
                uint4 fv0 = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + ba]);
                uint4 fv1 = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + bb]);
                float s0l, s0h, s1l, s1h;
                nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)ba * M + m0 + rm]), s0l, s0h);
                nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)bb * M + m0 + rm]), s1l, s1h);
                float smax = fmaxf(fmaxf(s0l, s0h), fmaxf(s1l, s1h));
                smXms[(buf * 2 + pr) * BM + rm] = smax;
                float inv = (smax > 0.0f) ? (10.0f / smax) : 0.0f;
                uint4 q0, q1, q2, q3;
                nv_decode_u4_to_s8_k10(fv0, (uint32_t)__float2int_rn(s0l*inv), (uint32_t)__float2int_rn(s0h*inv), q0, q1);
                nv_decode_u4_to_s8_k10(fv1, (uint32_t)__float2int_rn(s1l*inv), (uint32_t)__float2int_rn(s1h*inv), q2, q3);
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 0)] = q0;
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 1)] = q1;
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 2)] = q2;
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 3)] = q3;
            } else {
                smXms[(buf * 2 + pr) * BM + rm] = 0.0f;
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 0)] = make_uint4(0,0,0,0);
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 1)] = make_uint4(0,0,0,0);
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 2)] = make_uint4(0,0,0,0);
                smX4[(buf * BM + rm) * ROW_U4 + xc(rm, pr * 4 + 3)] = make_uint4(0,0,0,0);
            }
        }
    };
    float acc[MT][4] = {};
    ld(st0, 0);
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int cur = (st - st0) & 1;
        if (st + 1 < st1) ld(st + 1, cur ^ 1);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        int row_e = tile * 16 + gid;
        uint32_t e0a = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     p0 + 0, n_pairs)]);
        uint32_t e1a = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, p0 + 0, n_pairs)]);
        uint32_t e0b = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     p0 + 1, n_pairs)]);
        uint32_t e1b = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, p0 + 1, n_pairs)]);
        #pragma unroll
        for (int pr = 0; pr < 2; ++pr) {
            uint4 wp = pr ? wp1 : wp0;
            uint32_t ea = pr ? e0b : e0a, eb = pr ? e1b : e1a;
            float w0a,w0b,w0c,w0d,w1a,w1b,w1c,w1d;
            nv_e4m3x2_to_f32x2((uint16_t)ea, w0a, w0b);
            nv_e4m3x2_to_f32x2((uint16_t)(ea >> 16), w0c, w0d);
            nv_e4m3x2_to_f32x2((uint16_t)eb, w1a, w1b);
            nv_e4m3x2_to_f32x2((uint16_t)(eb >> 16), w1c, w1d);
            float sm0 = fmaxf(fmaxf(w0a,w0b), fmaxf(w0c,w0d)), sm1 = fmaxf(fmaxf(w1a,w1b), fmaxf(w1c,w1d));
            float iv0 = (sm0 > 0.0f) ? (10.0f / sm0) : 0.0f, iv1 = (sm1 > 0.0f) ? (10.0f / sm1) : 0.0f;
            uint32_t a0 = nv_fp4x4_to_s8x4_k10(wp.x & 0xFFFFu, (uint32_t)__float2int_rn(w0a*iv0));
            uint32_t a1 = nv_fp4x4_to_s8x4_k10(wp.x >> 16,       (uint32_t)__float2int_rn(w1a*iv1));
            uint32_t a2 = nv_fp4x4_to_s8x4_k10(wp.y & 0xFFFFu, (uint32_t)__float2int_rn(w0b*iv0));
            uint32_t a3 = nv_fp4x4_to_s8x4_k10(wp.y >> 16,       (uint32_t)__float2int_rn(w1b*iv1));
            uint32_t c0 = nv_fp4x4_to_s8x4_k10(wp.z & 0xFFFFu, (uint32_t)__float2int_rn(w0c*iv0));
            uint32_t c1 = nv_fp4x4_to_s8x4_k10(wp.z >> 16,       (uint32_t)__float2int_rn(w1c*iv1));
            uint32_t c2 = nv_fp4x4_to_s8x4_k10(wp.w & 0xFFFFu, (uint32_t)__float2int_rn(w0d*iv0));
            uint32_t c3 = nv_fp4x4_to_s8x4_k10(wp.w >> 16,       (uint32_t)__float2int_rn(w1d*iv1));
            int d[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                nv_mma_k32_s8(d[mi][0],d[mi][1],d[mi][2],d[mi][3],a0,a1,a2,a3,rp[xc(mr,pr*4+0)*4+t],rp[xc(mr,pr*4+1)*4+t]);
                nv_mma_k32_s8_acc(d[mi][0],d[mi][1],d[mi][2],d[mi][3],c0,c1,c2,c3,rp[xc(mr,pr*4+2)*4+t],rp[xc(mr,pr*4+3)*4+t],d[mi][0],d[mi][1],d[mi][2],d[mi][3]);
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
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    float gw = 0.0025f * g_w;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            if (mc0 < M) { float e0 = gw * __ldg(&X_gs[mc0]); atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*e0); }
            if (mc1 < M) { float e1 = gw * __ldg(&X_gs[mc1]); atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*e1); }
        } else {
            if (mc0 < M) { float e0 = gw * __ldg(&X_gs[mc0]); Y[(size_t)mc0*N+r0] = acc[mi][0]*e0; Y[(size_t)mc0*N+r1] = acc[mi][2]*e0; }
            if (mc1 < M) { float e1 = gw * __ldg(&X_gs[mc1]); Y[(size_t)mc1*N+r0] = acc[mi][1]*e1; Y[(size_t)mc1*N+r1] = acc[mi][3]*e1; }
        }
    }
}
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4a4_k16(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nv_w4a4_k16_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4a4_k16_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nv_w4a4_k16_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4a4_k64(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nv_w4a4_k64_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nv_w4a4_k64_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nv_w4a4_k64_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }

// ---------------------------------------------------------------------
// Fast W4 x A4 Decode Optimizations (100% True Dynamic NVFP4 x NVFP4):
//   1. Cooperative SMEM X unpack for M=7/8 (zero bank conflicts, low regs)
//   2. Vectorized 16-CTA gate_proj_sigmoid_q80_f32_fast
//   3. Register-cached single-pass K=4096 ao NVFP4 quantizer
//   4. Fused M=1 FFN pass1 + multi-CTA GEGLU + dynamic amax -> NVFP4
// ---------------------------------------------------------------------
template<int M_FIX, int RPT, int NWARPS>
__device__ __forceinline__ void nv_w4a4_m_smem_impl(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, float g_w
) {
    constexpr int NTHR = NWARPS * 32;
    const int nb32 = K >> 5;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int r0 = (blockIdx.x * NWARPS + wid) * RPT;
    __shared__ uint32_t smX[M_FIX][8][32];
    __shared__ float smXl[M_FIX][32];
    __shared__ float smXh[M_FIX][32];
    float acc[RPT][M_FIX] = {};
    for (int b0 = 0; b0 < nb32; b0 += 32) {
        int tb = min(32, nb32 - b0);
        for (int idx = tid; idx < M_FIX * tb; idx += NTHR) {
            int m = idx / tb, bl = idx - m * tb, b = b0 + bl;
            uint4 fv = __ldg(&X_fp4[(size_t)m * nb32 + b]);
            uint4 q0, q1;
            nv_decode_u4_to_s8_6op(fv, q0, q1);
            smX[m][0][bl] = q0.x; smX[m][1][bl] = q0.y; smX[m][2][bl] = q0.z; smX[m][3][bl] = q0.w;
            smX[m][4][bl] = q1.x; smX[m][5][bl] = q1.y; smX[m][6][bl] = q1.z; smX[m][7][bl] = q1.w;
            float sl, sh;
            nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b * M_FIX + m]), sl, sh);
            smXl[m][bl] = sl;
            smXh[m][bl] = sh;
        }
        __syncthreads();
        if (r0 < N && lane < tb) {
            int b = b0 + lane;
            uint4 w0[RPT], w1[RPT];
            float wl[RPT], wh[RPT];
            #pragma unroll
            for (int rr = 0; rr < RPT; ++rr) {
                int row = r0 + rr;
                if (row < N) {
                    nv_decode_u4_to_s8_6op(__ldg(&W_fp4[(size_t)row * nb32 + b]), w0[rr], w1[rr]);
                    nv_e4m3x2_to_f32x2(__ldg(&W_e4x2[(size_t)row * nb32 + b]), wl[rr], wh[rr]);
                }
            }
            #pragma unroll
            for (int m = 0; m < M_FIX; ++m) {
                uint32_t x0 = smX[m][0][lane], x1 = smX[m][1][lane], x2 = smX[m][2][lane], x3 = smX[m][3][lane];
                uint32_t x4 = smX[m][4][lane], x5 = smX[m][5][lane], x6 = smX[m][6][lane], x7 = smX[m][7][lane];
                float xl = smXl[m][lane], xh = smXh[m][lane];
                #pragma unroll
                for (int rr = 0; rr < RPT; ++rr) {
                    int s0 = 0, s1 = 0;
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0[rr].x), "r"(x0), "r"(s0));
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0[rr].y), "r"(x1), "r"(s0));
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0[rr].z), "r"(x2), "r"(s0));
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0[rr].w), "r"(x3), "r"(s0));
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1[rr].x), "r"(x4), "r"(s1));
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1[rr].y), "r"(x5), "r"(s1));
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1[rr].z), "r"(x6), "r"(s1));
                    asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1[rr].w), "r"(x7), "r"(s1));
                    acc[rr][m] = fmaf(wl[rr] * xl, (float)s0, fmaf(wh[rr] * xh, (float)s1, acc[rr][m]));
                }
            }
        }
        if (b0 + 32 < nb32) __syncthreads();
    }
    if (r0 >= N) return;
    float gw = 0.25f * g_w;
    #pragma unroll
    for (int rr = 0; rr < RPT; ++rr) {
        if (r0 + rr >= N) continue;
        #pragma unroll
        for (int m = 0; m < M_FIX; ++m) {
            float v = warp_sum(acc[rr][m]);
            if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * gw * __ldg(&X_gs[m]);
        }
    }
}
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m7_smem(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_smem_impl<7,2,8>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m8_smem(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_smem_impl<8,2,8>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m7_smem_r4(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_smem_impl<7,4,8>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m8_smem_r4(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_smem_impl<8,4,8>(wf,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m8_smem_4w(const uint4* wf, const uint16_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_smem_impl<8,4,4>(wf,we,xf,xe,xgs,y,N,K,gw); }

extern "C" __global__ __launch_bounds__(256) void nv_gate_proj_sigmoid_q80_f32_fast(
    const uint8_t* __restrict__ W_q80, const float* __restrict__ X, float* __restrict__ G_out, int H, int NH, int M
) {
    int nh = blockIdx.x, m = blockIdx.y;
    if (nh >= NH || m >= M) return;
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = H >> 5;
    float sum = 0.0f;
    const float* xrow = X + (size_t)m * H;
    for (int b = wid; b < nb32; b += 8) {
        const uint8_t* bp = W_q80 + ((size_t)nh * nb32 + b) * 34;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        int8_t q = ((const int8_t*)(bp + 2))[lane];
        sum = fmaf((float)q * __ldg(&xrow[(b << 5) + lane]), d, sum);
    }
    sum = warp_sum(sum);
    __shared__ float sm[8];
    if (lane == 0) sm[wid] = sum;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) G_out[(size_t)m * NH + nh] = 1.0f / (1.0f + nv_fast_exp2f(-v * 1.4426950408889634f));
    }
}

extern "C" __global__ __launch_bounds__(512) void nv_f32_to_nvfp4_soa_4096_fast(
    const float* __restrict__ X, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int M, int use_ceil
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    const float* xp = X + (size_t)m * 4096;
    __shared__ float sm[16];
    float reg[8];
    float am = 0.0f;
    #pragma unroll
    for (int k = 0; k < 8; ++k) {
        float v = __ldg(&xp[((wid + k * 16) << 5) + lane]);
        reg[k] = v;
        am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am);
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f;
            sm[0] = gs;
            sm[1] = 1.0f / gs;
            X_gs[m] = gs;
        }
    }
    __syncthreads();
    float gs = sm[0], inv_gs = sm[1];
    #pragma unroll
    for (int k = 0; k < 8; ++k) {
        int b = wid + k * 16;
        uint4 pk;
        uint16_t e2;
        nv_quant_32_warp_fast(reg[k], gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) {
            X_fp4[(size_t)m * 128 + b] = pk;
            X_e4x2[(size_t)b * M + m] = e2;
        }
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_fused_ffn_w4a4_m1_pass1(
    const uint4* __restrict__ FG_fp4, const uint16_t* __restrict__ FG_e4, float gw_g,
    const uint4* __restrict__ FU_fp4, const uint16_t* __restrict__ FU_e4, float gw_u,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4, const float* __restrict__ X_gs,
    float* __restrict__ out_f32, float* __restrict__ out_amax, int N, int K
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * 4;
    if (r0 >= N) return;
    float ag[4] = {}, au[4] = {};
    for (int b = lane; b < nb32; b += 32) {
        uint4 x0, x1;
        nv_decode_u4_to_s8_6op(__ldg(&X_fp4[b]), x0, x1);
        float xl, xh;
        nv_e4m3x2_to_f32x2(__ldg(&X_e4[b]), xl, xh);
        #pragma unroll
        for (int rr = 0; rr < 4; ++rr) {
            int row = r0 + rr;
            uint4 w0, w1;
            float wl, wh;
            int s0 = 0, s1 = 0;
            nv_decode_u4_to_s8_6op(__ldg(&FG_fp4[(size_t)row * nb32 + b]), w0, w1);
            nv_e4m3x2_to_f32x2(__ldg(&FG_e4[(size_t)row * nb32 + b]), wl, wh);
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0.z), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0.w), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1.x), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1.y), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1.z), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1.w), "r"(s1));
            ag[rr] = fmaf(wl * xl, (float)s0, fmaf(wh * xh, (float)s1, ag[rr]));
            s0 = 0; s1 = 0;
            nv_decode_u4_to_s8_6op(__ldg(&FU_fp4[(size_t)row * nb32 + b]), w0, w1);
            nv_e4m3x2_to_f32x2(__ldg(&FU_e4[(size_t)row * nb32 + b]), wl, wh);
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0.z), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0.w), "r"(s0));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1.x), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1.y), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1.z), "r"(s1));
            asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1.w), "r"(s1));
            au[rr] = fmaf(wl * xl, (float)s0, fmaf(wh * xh, (float)s1, au[rr]));
        }
    }
    float gs = __ldg(&X_gs[0]), eg = 0.25f * gw_g * gs, eu = 0.25f * gw_u * gs, am = 0.0f;
    #pragma unroll
    for (int rr = 0; rr < 4; ++rr) {
        float g = warp_sum(ag[rr]) * eg;
        float u = warp_sum(au[rr]) * eu;
        if (lane == 0) {
            float v = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
            out_f32[r0 + rr] = v;
            am = fmaxf(am, fabsf(v));
        }
    }
    __shared__ float sm[8];
    if (lane == 0) sm[threadIdx.x >> 5] = am;
    __syncthreads();
    if (threadIdx.x < 8) {
        float v = sm[threadIdx.x];
        #pragma unroll
        for (int d = 4; d > 0; d >>= 1) v = fmaxf(v, __shfl_xor_sync(0xFFu, v, d));
        if (threadIdx.x == 0 && v > 0.0f) atomicMax((int*)out_amax, __float_as_int(v));
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_geglu_f32_amax(
    const float* __restrict__ gate, const float* __restrict__ up,
    float* __restrict__ out_f32, float* __restrict__ out_amax, int K, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int tid = blockIdx.x * blockDim.x + threadIdx.x;
    float am = 0.0f;
    if (tid < K) {
        size_t off = (size_t)m * K + tid;
        float g = __ldg(&gate[off]), u = __ldg(&up[off]);
        float v = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
        out_f32[off] = v;
        am = fabsf(v);
    }
    am = warp_max(am);
    __shared__ float sm[8];
    int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0 && v > 0.0f) atomicMax((int*)&out_amax[m], __float_as_int(v));
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_f32_to_nvfp4_with_amax(
    const float* __restrict__ X, const float* __restrict__ X_amax,
    uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, int use_ceil
) {
    int m = blockIdx.y, wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    int b = blockIdx.x * 8 + wid, nb32 = K >> 5;
    if (m >= M || b >= nb32) return;
    float am_all = __ldg(&X_amax[m]);
    float gs = (am_all > 0.0f) ? (am_all / (6.0f * 448.0f)) : 1.0f;
    float inv_gs = 1.0f / gs;
    if (blockIdx.x == 0 && wid == 0 && lane == 0) X_gs[m] = gs;
    float v = __ldg(&X[(size_t)m * K + (b << 5) + lane]);
    uint4 pk;
    uint16_t e2;
    nv_quant_32_warp_fast(v, gs, inv_gs, use_ceil, pk, e2, lane);
    if (lane == 0) {
        X_fp4[(size_t)m * nb32 + b] = pk;
        X_e4x2[(size_t)b * M + m] = e2;
    }
}

extern "C" __global__ __launch_bounds__(512) void nv_res_rmsnorm_nvfp4_fast_clr(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    float* __restrict__ clr_amax, int K, int M, float eps, int use_ceil, int use_wht
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5;
    if (clr_amax && tid == 0) clr_amax[m] = 0.0f;
    float* xr = x + (size_t)m * K;
    const float* rr = res ? (res + (size_t)m * K) : nullptr;
    __shared__ float sm[16];
    float reg[5];
    float ss = 0.0f;
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int i = ((wid + k * 16) << 5) + lane;
        float v = xr[i];
        if (rr) { v += rr[i]; xr[i] = v; }
        reg[k] = v;
        ss = fmaf(v, v, ss);
    }
    ss = warp_sum(ss);
    if (lane == 0) sm[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? sm[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) sm[0] = rsqrtf(v * (1.0f / 2560.0f) + eps);
    }
    __syncthreads();
    float rs = sm[0], am = 0.0f;
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int i = ((wid + k * 16) << 5) + lane;
        float v = reg[k] * rs * __ldg(&w[i]);
        if (y_f32) y_f32[(size_t)m * 2560 + i] = v;
        if (use_wht) v = nv_warp_wht16(v, lane & 15);
        reg[k] = v;
        am = fmaxf(am, fabsf(v));
    }
    am = warp_max(am);
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 16) ? sm[lane] : 0.0f;
        v = warp_max(v);
        if (lane == 0) {
            float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f;
            sm[0] = gs;
            sm[1] = 1.0f / gs;
            X_gs[m] = gs;
        }
    }
    __syncthreads();
    float gs = sm[0], inv_gs = sm[1];
    #pragma unroll
    for (int k = 0; k < 5; ++k) {
        int b = wid + k * 16;
        uint4 pk;
        uint16_t e2;
        nv_quant_32_warp_fast(reg[k], gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) {
            X_fp4[(size_t)m * 80 + b] = pk;
            X_e4x2[(size_t)b * M + m] = e2;
        }
    }
}

template<int M_FIX, int NWARPS>
__device__ __forceinline__ void nv_w4a4_m_mma_k16_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, float g_w
) {
    const int tile = blockIdx.x, n_pairs = K >> 6, nb32 = K >> 5;
    if ((tile << 4) >= N) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const uint8_t* X_b = (const uint8_t*)X_fp4;
    const uint8_t* Xe_b = (const uint8_t*)X_e4x2;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    for (int pair = wid; pair < n_pairs; pair += NWARPS) {
        uint4 wp = __ldg(&W_qs[((size_t)tile * n_pairs + pair) * 32 + lane]);
        int row_e = tile * 16 + gid;
        uint32_t e0 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     pair, n_pairs)]);
        uint32_t e1 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, pair, n_pairs)]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wpk = (bk == 0) ? wp.x : (bk == 1 ? wp.y : (bk == 2 ? wp.z : wp.w));
            uint32_t al0 = nv_fp4x4_to_s8x4_6op(wpk & 0xFFFFu);
            uint32_t al1 = nv_fp4x4_to_s8x4_6op(wpk >> 16);
            int b16 = pair * 4 + bk;
            uint32_t xb0 = 0u;
            if (gid < M_FIX) {
                const uint8_t* xp = X_b + (size_t)gid * (K >> 1) + b16 * 8 + t * 2;
                uint16_t xn = (uint16_t)xp[0] | ((uint16_t)xp[1] << 8);
                xb0 = nv_fp4x4_to_s8x4_6op(xn);
            }
            int d0, d1, d2, d3;
            nv_mma_k16_s8(d0, d1, d2, d3, al0, al1, xb0);
            float w0 = nv_e4m3_to_f32((uint8_t)((e0 >> (bk * 8)) & 0xFFu));
            float w1 = nv_e4m3_to_f32((uint8_t)((e1 >> (bk * 8)) & 0xFFu));
            size_t xe_off = (size_t)(b16 >> 1) * (M_FIX * 2) + (b16 & 1);
            float x0 = (col0 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col0 * 2]) : 0.0f;
            float x1 = (col1 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col1 * 2]) : 0.0f;
            a0 = fmaf(w0 * x0, (float)d0, a0);
            a1 = fmaf(w0 * x1, (float)d1, a1);
            a2 = fmaf(w1 * x0, (float)d2, a2);
            a3 = fmaf(w1 * x1, (float)d3, a3);
        }
    }
    __shared__ float sm[NWARPS][32][4];
    sm[wid][lane][0] = a0; sm[wid][lane][1] = a1; sm[wid][lane][2] = a2; sm[wid][lane][3] = a3;
    __syncthreads();
    if (wid == 0) {
        #pragma unroll
        for (int w = 1; w < NWARPS; ++w) {
            a0 += sm[w][lane][0]; a1 += sm[w][lane][1]; a2 += sm[w][lane][2]; a3 += sm[w][lane][3];
        }
        int r0 = (tile << 4) + gid, r1 = r0 + 8;
        float gw = 0.25f * g_w;
        if (col0 < M_FIX) {
            float sc0 = gw * __ldg(&X_gs[col0]);
            Y[(size_t)col0 * N + r0] = a0 * sc0;
            Y[(size_t)col0 * N + r1] = a2 * sc0;
        }
        if (col1 < M_FIX) {
            float sc1 = gw * __ldg(&X_gs[col1]);
            Y[(size_t)col1 * N + r0] = a1 * sc1;
            Y[(size_t)col1 * N + r1] = a3 * sc1;
        }
    }
}
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m8_mma_4w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<8,4>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m8_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<8,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(512) void nv_w4a4_m8_mma_16w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<8,16>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(64)  void nv_w4a4_m8_mma_2w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<8,2>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m7_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<7,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m4_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<4,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m2_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<2,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m1_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<1,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m7_mma_4w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<7,4>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m4_mma_4w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<4,4>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m2_mma_4w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<2,4>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m1_mma_4w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_impl<1,4>(wq,we,xf,xe,xgs,y,N,K,gw); }

// 2-stage register-prefetched m16n8k16.s8 decode GEMM with e4m3x2 paired scale conversion
template<int M_FIX, int NWARPS>
__device__ __forceinline__ void nv_w4a4_m_mma_k16_pipe_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, float g_w
) {
    const int tile = blockIdx.x, n_pairs = K >> 6;
    if ((tile << 4) >= N) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int row_e = tile * 16 + gid;
    const uint8_t* X_b = (const uint8_t*)X_fp4;
    const uint8_t* Xe_b = (const uint8_t*)X_e4x2;
    const size_t tile_q_base = (size_t)tile * n_pairs;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    if (wid < n_pairs) {
        uint4 wp_c = __ldg(&W_qs[(tile_q_base + wid) * 32 + lane]);
        uint32_t e0_c = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     wid, n_pairs)]);
        uint32_t e1_c = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, wid, n_pairs)]);
        for (int pair = wid; pair < n_pairs; pair += NWARPS) {
            int nxt = pair + NWARPS;
            uint4 wp_n = wp_c;
            uint32_t e0_n = e0_c, e1_n = e1_c;
            if (nxt < n_pairs) {
                wp_n = __ldg(&W_qs[(tile_q_base + nxt) * 32 + lane]);
                e0_n = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     nxt, n_pairs)]);
                e1_n = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, nxt, n_pairs)]);
            }
            float w0_0, w0_1, w0_2, w0_3, w1_0, w1_1, w1_2, w1_3;
            nv_e4m3x2_to_f32x2((uint16_t)(e0_c & 0xFFFFu), w0_0, w0_1);
            nv_e4m3x2_to_f32x2((uint16_t)(e0_c >> 16),     w0_2, w0_3);
            nv_e4m3x2_to_f32x2((uint16_t)(e1_c & 0xFFFFu), w1_0, w1_1);
            nv_e4m3x2_to_f32x2((uint16_t)(e1_c >> 16),     w1_2, w1_3);
            const float w0v[4] = { w0_0, w0_1, w0_2, w0_3 };
            const float w1v[4] = { w1_0, w1_1, w1_2, w1_3 };
            const uint32_t wpk[4] = { wp_c.x, wp_c.y, wp_c.z, wp_c.w };
            #pragma unroll
            for (int bk = 0; bk < 4; ++bk) {
                uint32_t al0 = nv_fp4x4_to_s8x4_6op(wpk[bk] & 0xFFFFu);
                uint32_t al1 = nv_fp4x4_to_s8x4_6op(wpk[bk] >> 16);
                int b16 = pair * 4 + bk;
                uint32_t xb0 = 0u;
                if (gid < M_FIX) {
                    const uint8_t* xp = X_b + (size_t)gid * (K >> 1) + b16 * 8 + t * 2;
                    uint16_t xn = (uint16_t)xp[0] | ((uint16_t)xp[1] << 8);
                    xb0 = nv_fp4x4_to_s8x4_6op(xn);
                }
                int d0, d1, d2, d3;
                nv_mma_k16_s8(d0, d1, d2, d3, al0, al1, xb0);
                size_t xe_off = (size_t)(b16 >> 1) * (M_FIX * 2) + (b16 & 1);
                float x0 = (col0 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col0 * 2]) : 0.0f;
                float x1 = (col1 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col1 * 2]) : 0.0f;
                a0 = fmaf(w0v[bk] * x0, (float)d0, a0);
                a1 = fmaf(w0v[bk] * x1, (float)d1, a1);
                a2 = fmaf(w1v[bk] * x0, (float)d2, a2);
                a3 = fmaf(w1v[bk] * x1, (float)d3, a3);
            }
            wp_c = wp_n; e0_c = e0_n; e1_c = e1_n;
        }
    }
    __shared__ float sm[NWARPS][32][4];
    sm[wid][lane][0] = a0; sm[wid][lane][1] = a1; sm[wid][lane][2] = a2; sm[wid][lane][3] = a3;
    __syncthreads();
    if (wid == 0) {
        #pragma unroll
        for (int w = 1; w < NWARPS; ++w) {
            a0 += sm[w][lane][0]; a1 += sm[w][lane][1]; a2 += sm[w][lane][2]; a3 += sm[w][lane][3];
        }
        int r0 = (tile << 4) + gid, r1 = r0 + 8;
        float gw = 0.25f * g_w;
        if (col0 < M_FIX) {
            float sc0 = gw * __ldg(&X_gs[col0]);
            Y[(size_t)col0 * N + r0] = a0 * sc0;
            Y[(size_t)col0 * N + r1] = a2 * sc0;
        }
        if (col1 < M_FIX) {
            float sc1 = gw * __ldg(&X_gs[col1]);
            Y[(size_t)col1 * N + r0] = a1 * sc1;
            Y[(size_t)col1 * N + r1] = a3 * sc1;
        }
    }
}
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m1_mma_8w_pipe(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_pipe_impl<1,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m2_mma_8w_pipe(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_pipe_impl<2,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m4_mma_8w_pipe(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_pipe_impl<4,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m7_mma_8w_pipe(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_pipe_impl<7,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m8_mma_8w_pipe(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_pipe_impl<8,8>(wq,we,xf,xe,xgs,y,N,K,gw); }

__device__ __forceinline__ void nv_mma_k16_fp8(float& d0, float& d1, float& d2, float& d3, uint32_t a0, uint32_t a1, uint32_t b0) {
    uint32_t z = 0u;
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 {%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%0,%1,%2,%3};\n"
        : "+f"(d0), "+f"(d1), "+f"(d2), "+f"(d3)
        : "r"(a0), "r"(a1), "r"(z), "r"(z), "r"(b0), "r"(z));
}

template<int M_FIX, int NWARPS>
__device__ __forceinline__ void nv_w4a4_m_mma_fp8_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, float g_w
) {
    const int tile = blockIdx.x, n_pairs = K >> 6;
    if ((tile << 4) >= N) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const uint8_t* X_b = (const uint8_t*)X_fp4;
    const uint8_t* Xe_b = (const uint8_t*)X_e4x2;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    for (int pair = wid; pair < n_pairs; pair += NWARPS) {
        uint4 wp = __ldg(&W_qs[((size_t)tile * n_pairs + pair) * 32 + lane]);
        int row_e = tile * 16 + gid;
        uint32_t e0 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e, pair, n_pairs)]);
        uint32_t e1 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, pair, n_pairs)]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wpk = (bk == 0) ? wp.x : (bk == 1 ? wp.y : (bk == 2 ? wp.z : wp.w));
            uint32_t al0 = nv_fp4x4_to_e4m3x4(wpk & 0xFFFFu);
            uint32_t al1 = nv_fp4x4_to_e4m3x4(wpk >> 16);
            int b16 = pair * 4 + bk;
            uint32_t xb0 = 0u;
            if (gid < M_FIX) {
                const uint8_t* xp = X_b + (size_t)gid * (K >> 1) + b16 * 8 + t * 2;
                uint16_t xn = (uint16_t)xp[0] | ((uint16_t)xp[1] << 8);
                xb0 = nv_fp4x4_to_e4m3x4(xn);
            }
            float d0 = 0.0f, d1 = 0.0f, d2 = 0.0f, d3 = 0.0f;
            nv_mma_k16_fp8(d0, d1, d2, d3, al0, al1, xb0);
            float w0 = nv_e4m3_to_f32((uint8_t)((e0 >> (bk * 8)) & 0xFFu));
            float w1 = nv_e4m3_to_f32((uint8_t)((e1 >> (bk * 8)) & 0xFFu));
            size_t xe_off = (size_t)(b16 >> 1) * (M_FIX * 2) + (b16 & 1);
            float x0 = (col0 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col0 * 2]) : 0.0f;
            float x1 = (col1 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col1 * 2]) : 0.0f;
            a0 = fmaf(w0 * x0, d0, a0);
            a1 = fmaf(w0 * x1, d1, a1);
            a2 = fmaf(w1 * x0, d2, a2);
            a3 = fmaf(w1 * x1, d3, a3);
        }
    }
    __shared__ float sm[NWARPS][32][4];
    sm[wid][lane][0] = a0; sm[wid][lane][1] = a1; sm[wid][lane][2] = a2; sm[wid][lane][3] = a3;
    __syncthreads();
    if (wid == 0) {
        #pragma unroll
        for (int w = 1; w < NWARPS; ++w) {
            a0 += sm[w][lane][0]; a1 += sm[w][lane][1]; a2 += sm[w][lane][2]; a3 += sm[w][lane][3];
        }
        int r0 = (tile << 4) + gid, r1 = r0 + 8;
        if (col0 < M_FIX) {
            float sc0 = g_w * __ldg(&X_gs[col0]);
            Y[(size_t)col0 * N + r0] = a0 * sc0;
            Y[(size_t)col0 * N + r1] = a2 * sc0;
        }
        if (col1 < M_FIX) {
            float sc1 = g_w * __ldg(&X_gs[col1]);
            Y[(size_t)col1 * N + r0] = a1 * sc1;
            Y[(size_t)col1 * N + r1] = a3 * sc1;
        }
    }
}
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m1_fp8_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_fp8_impl<1,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m2_fp8_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_fp8_impl<2,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m4_fp8_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_fp8_impl<4,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m7_fp8_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_fp8_impl<7,8>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m8_fp8_mma_8w(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_fp8_impl<8,8>(wq,we,xf,xe,xgs,y,N,K,gw); }

extern "C" __global__ __launch_bounds__(256) void nv_fused_ffn_w4a4_m1_mma(
    const uint4* __restrict__ FG_qs, const uint32_t* __restrict__ FG_e4, float gw_g,
    const uint4* __restrict__ FU_qs, const uint32_t* __restrict__ FU_e4, float gw_u,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4, const float* __restrict__ X_gs,
    float* __restrict__ out_f32, float* __restrict__ out_amax, int N, int K
) {
    constexpr int NWARPS = 8;
    const int tile = blockIdx.x, n_pairs = K >> 6;
    if ((tile << 4) >= N) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int row_e = tile * 16 + gid;
    const uint8_t* X_b = (const uint8_t*)X_fp4;
    const uint8_t* Xe_b = (const uint8_t*)X_e4;
    float g0 = 0.0f, g2 = 0.0f, u0 = 0.0f, u2 = 0.0f;
    for (int pair = wid; pair < n_pairs; pair += NWARPS) {
        size_t q_idx = ((size_t)tile * n_pairs + pair) * 32 + lane;
        size_t e_idx0 = nv_sf128x4_u32_idx(row_e,     pair, n_pairs);
        size_t e_idx1 = nv_sf128x4_u32_idx(row_e + 8, pair, n_pairs);
        uint4 gp = __ldg(&FG_qs[q_idx]);
        uint4 up = __ldg(&FU_qs[q_idx]);
        uint32_t ge0 = __ldg(&FG_e4[e_idx0]), ge1 = __ldg(&FG_e4[e_idx1]);
        uint32_t ue0 = __ldg(&FU_e4[e_idx0]), ue1 = __ldg(&FU_e4[e_idx1]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            int b16 = pair * 4 + bk;
            uint32_t xb0 = 0u;
            if (gid == 0) {
                const uint8_t* xp = X_b + b16 * 8 + t * 2;
                uint16_t xn = (uint16_t)xp[0] | ((uint16_t)xp[1] << 8);
                xb0 = nv_fp4x4_to_s8x4_6op(xn);
            }
            float x0 = (t == 0) ? nv_e4m3_to_f32(Xe_b[(size_t)(b16 >> 1) * 2 + (b16 & 1)]) : 0.0f;
            uint32_t gpk = (bk == 0) ? gp.x : (bk == 1 ? gp.y : (bk == 2 ? gp.z : gp.w));
            int dg0, dg1, dg2, dg3;
            nv_mma_k16_s8(dg0, dg1, dg2, dg3, nv_fp4x4_to_s8x4_6op(gpk & 0xFFFFu), nv_fp4x4_to_s8x4_6op(gpk >> 16), xb0);
            g0 = fmaf(nv_e4m3_to_f32((uint8_t)((ge0 >> (bk * 8)) & 0xFFu)) * x0, (float)dg0, g0);
            g2 = fmaf(nv_e4m3_to_f32((uint8_t)((ge1 >> (bk * 8)) & 0xFFu)) * x0, (float)dg2, g2);
            uint32_t upk = (bk == 0) ? up.x : (bk == 1 ? up.y : (bk == 2 ? up.z : up.w));
            int du0, du1, du2, du3;
            nv_mma_k16_s8(du0, du1, du2, du3, nv_fp4x4_to_s8x4_6op(upk & 0xFFFFu), nv_fp4x4_to_s8x4_6op(upk >> 16), xb0);
            u0 = fmaf(nv_e4m3_to_f32((uint8_t)((ue0 >> (bk * 8)) & 0xFFu)) * x0, (float)du0, u0);
            u2 = fmaf(nv_e4m3_to_f32((uint8_t)((ue1 >> (bk * 8)) & 0xFFu)) * x0, (float)du2, u2);
        }
    }
    __shared__ float sm[NWARPS][8][4];
    if (t == 0) {
        sm[wid][gid][0] = g0; sm[wid][gid][1] = g2;
        sm[wid][gid][2] = u0; sm[wid][gid][3] = u2;
    }
    __syncthreads();
    if (wid == 0 && t == 0) {
        float gs = __ldg(&X_gs[0]), eg = 0.25f * gw_g * gs, eu = 0.25f * gw_u * gs;
        float sg0 = 0.0f, sg2 = 0.0f, su0 = 0.0f, su2 = 0.0f;
        #pragma unroll
        for (int w = 0; w < NWARPS; ++w) {
            sg0 += sm[w][gid][0]; sg2 += sm[w][gid][1];
            su0 += sm[w][gid][2]; su2 += sm[w][gid][3];
        }
        float gg0 = sg0 * eg, gg2 = sg2 * eg;
        float v0 = 0.5f * gg0 * (1.0f + erff(gg0 * 0.7071067811865476f)) * (su0 * eu);
        float v2 = 0.5f * gg2 * (1.0f + erff(gg2 * 0.7071067811865476f)) * (su2 * eu);
        out_f32[row_e]     = v0;
        out_f32[row_e + 8] = v2;
        float am = fmaxf(fabsf(v0), fabsf(v2));
        #pragma unroll
        for (int d = 16; d >= 4; d >>= 1) am = fmaxf(am, __shfl_xor_sync(0x11111111u, am, d));
        if (gid == 0 && am > 0.0f) atomicMax((int*)out_amax, __float_as_int(am));
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m_gen_mma(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    constexpr int NWARPS = 8;
    const int tile = blockIdx.x, n_pairs = K >> 6;
    if ((tile << 4) >= N) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int row_e = tile * 16 + gid;
    const uint8_t* X_b = (const uint8_t*)X_fp4;
    const uint8_t* Xe_b = (const uint8_t*)X_e4x2;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    for (int pair = wid; pair < n_pairs; pair += NWARPS) {
        uint4 wp = __ldg(&W_qs[((size_t)tile * n_pairs + pair) * 32 + lane]);
        uint32_t e0 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     pair, n_pairs)]);
        uint32_t e1 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, pair, n_pairs)]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wpk = (bk == 0) ? wp.x : (bk == 1 ? wp.y : (bk == 2 ? wp.z : wp.w));
            int b16 = pair * 4 + bk;
            uint32_t xb0 = 0u;
            if (gid < M) {
                const uint8_t* xp = X_b + (size_t)gid * (K >> 1) + b16 * 8 + t * 2;
                uint16_t xn = (uint16_t)xp[0] | ((uint16_t)xp[1] << 8);
                xb0 = nv_fp4x4_to_s8x4_6op(xn);
            }
            int d0, d1, d2, d3;
            nv_mma_k16_s8(d0, d1, d2, d3, nv_fp4x4_to_s8x4_6op(wpk & 0xFFFFu), nv_fp4x4_to_s8x4_6op(wpk >> 16), xb0);
            float w0 = nv_e4m3_to_f32((uint8_t)((e0 >> (bk * 8)) & 0xFFu));
            float w1 = nv_e4m3_to_f32((uint8_t)((e1 >> (bk * 8)) & 0xFFu));
            size_t xe_off = (size_t)(b16 >> 1) * (M * 2) + (b16 & 1);
            float x0 = (col0 < M) ? nv_e4m3_to_f32(Xe_b[xe_off + col0 * 2]) : 0.0f;
            float x1 = (col1 < M) ? nv_e4m3_to_f32(Xe_b[xe_off + col1 * 2]) : 0.0f;
            a0 = fmaf(w0 * x0, (float)d0, a0);
            a1 = fmaf(w0 * x1, (float)d1, a1);
            a2 = fmaf(w1 * x0, (float)d2, a2);
            a3 = fmaf(w1 * x1, (float)d3, a3);
        }
    }
    __shared__ float sm[NWARPS][32][4];
    sm[wid][lane][0] = a0; sm[wid][lane][1] = a1; sm[wid][lane][2] = a2; sm[wid][lane][3] = a3;
    __syncthreads();
    if (wid == 0) {
        #pragma unroll
        for (int w = 1; w < NWARPS; ++w) {
            a0 += sm[w][lane][0]; a1 += sm[w][lane][1]; a2 += sm[w][lane][2]; a3 += sm[w][lane][3];
        }
        int r0 = (tile << 4) + gid, r1 = r0 + 8;
        float gw = 0.25f * g_w;
        if (col0 < M) {
            float sc0 = gw * __ldg(&X_gs[col0]);
            Y[(size_t)col0 * N + r0] = a0 * sc0;
            Y[(size_t)col0 * N + r1] = a2 * sc0;
        }
        if (col1 < M) {
            float sc1 = gw * __ldg(&X_gs[col1]);
            Y[(size_t)col1 * N + r0] = a1 * sc1;
            Y[(size_t)col1 * N + r1] = a3 * sc1;
        }
    }
}

// Vectorized 2-tile-per-CTA single-warp m16n8k16 (2x less X traffic!)
template<int M_FIX, int NWARPS, int TILE_K>
__device__ __forceinline__ void nv_w4a4_m_mma_k16_1w_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, float g_w
) {
    const int n_pairs = K >> 6;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int tile = blockIdx.x * NWARPS + wid;
    if ((tile << 4) >= N) return;
    const int gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const uint8_t* X_b = (const uint8_t*)X_fp4;
    const uint8_t* Xe_b = (const uint8_t*)X_e4x2;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    for (int pair = 0; pair < n_pairs; ++pair) {
        uint4 wp = __ldg(&W_qs[((size_t)tile * n_pairs + pair) * 32 + lane]);
        int row_e = tile * 16 + gid;
        uint32_t e0 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e,     pair, n_pairs)]);
        uint32_t e1 = __ldg(&W_e4t[nv_sf128x4_u32_idx(row_e + 8, pair, n_pairs)]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wpk = (bk == 0) ? wp.x : (bk == 1 ? wp.y : (bk == 2 ? wp.z : wp.w));
            uint32_t al0 = nv_fp4x4_to_s8x4_6op(wpk & 0xFFFFu);
            uint32_t al1 = nv_fp4x4_to_s8x4_6op(wpk >> 16);
            int b16 = pair * 4 + bk;
            uint32_t xb0 = 0u;
            if (gid < M_FIX) {
                const uint8_t* xp = X_b + (size_t)gid * (K >> 1) + b16 * 8 + t * 2;
                xb0 = nv_fp4x4_to_s8x4_6op((uint16_t)xp[0] | ((uint16_t)xp[1] << 8));
            }
            int d0, d1, d2, d3;
            nv_mma_k16_s8(d0, d1, d2, d3, al0, al1, xb0);
            float w0 = nv_e4m3_to_f32((uint8_t)((e0 >> (bk * 8)) & 0xFFu));
            float w1 = nv_e4m3_to_f32((uint8_t)((e1 >> (bk * 8)) & 0xFFu));
            size_t xe_off = (size_t)(b16 >> 1) * (M_FIX * 2) + (b16 & 1);
            float x0 = (col0 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col0 * 2]) : 0.0f;
            float x1 = (col1 < M_FIX) ? nv_e4m3_to_f32(Xe_b[xe_off + col1 * 2]) : 0.0f;
            a0 = fmaf(w0 * x0, (float)d0, a0);
            a1 = fmaf(w0 * x1, (float)d1, a1);
            a2 = fmaf(w1 * x0, (float)d2, a2);
            a3 = fmaf(w1 * x1, (float)d3, a3);
        }
    }
    int r0 = (tile << 4) + gid, r1 = r0 + 8;
    float gw = 0.25f * g_w;
    if (col0 < M_FIX) {
        float sc0 = gw * __ldg(&X_gs[col0]);
        Y[(size_t)col0 * N + r0] = a0 * sc0;
        Y[(size_t)col0 * N + r1] = a2 * sc0;
    }
    if (col1 < M_FIX) {
        float sc1 = gw * __ldg(&X_gs[col1]);
        Y[(size_t)col1 * N + r0] = a1 * sc1;
        Y[(size_t)col1 * N + r1] = a3 * sc1;
    }
}
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m8_mma_1w4(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_1w_impl<8,4,0>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(256) void nv_w4a4_m8_mma_1w8(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_1w_impl<8,8,0>(wq,we,xf,xe,xgs,y,N,K,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_m4_mma_1w4(const uint4* wq, const uint32_t* we, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, float gw) { nv_w4a4_m_mma_k16_1w_impl<4,4,0>(wq,we,xf,xe,xgs,y,N,K,gw); }

extern "C" __global__ __launch_bounds__(256) void nv_merge_lora_bf16(
    uint16_t* __restrict__ W,
    const uint16_t* __restrict__ A_f16,
    const uint16_t* __restrict__ B_f16,
    int N, int K, int R, float scale
) {
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t tot = (size_t)N * (size_t)K;
    if (idx >= tot) return;
    int n = (int)(idx / (size_t)K);
    int k = (int)(idx - (size_t)n * (size_t)K);
    float d = 0.0f;
    for (int r = 0; r < R; ++r) {
        d = fmaf(fp16_to_f32(B_f16[(size_t)n * R + r]), fp16_to_f32(A_f16[(size_t)r * K + k]), d);
    }
    float w = __uint_as_float(((uint32_t)W[idx]) << 16) + scale * d;
    uint32_t u = __float_as_uint(w);
    uint32_t rnd = ((u >> 16) & 1u) + 0x7FFFu;
    W[idx] = (uint16_t)((u + rnd) >> 16);
}
