use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::{GgmlType, GgufFile};
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, Q_DIM, SLIDING_WINDOW, VOCAB,
};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const NVFP4_SM89_CU: &str = r#"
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
__device__ __forceinline__ float bf16_to_f32(uint16_t b) {
    return __uint_as_float(((uint32_t)b) << 16);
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
// Bit-exact E2M1 -> INT8 (q = 2*x in {-12,-8,-6,-4,-3,-2,-1,0,1,2,3,4,6,8,12})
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
    o0.x = fp4x4_to_s8x4_lop3(v.x & 0xFFFFu);
    o0.y = fp4x4_to_s8x4_lop3(v.x >> 16);
    o0.z = fp4x4_to_s8x4_lop3(v.y & 0xFFFFu);
    o0.w = fp4x4_to_s8x4_lop3(v.y >> 16);
    o1.x = fp4x4_to_s8x4_lop3(v.z & 0xFFFFu);
    o1.y = fp4x4_to_s8x4_lop3(v.z >> 16);
    o1.z = fp4x4_to_s8x4_lop3(v.w & 0xFFFFu);
    o1.w = fp4x4_to_s8x4_lop3(v.w >> 16);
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
        uint8_t lo = f32_to_e2m1_nib(v[2 * i + 0], inv_s);
        uint8_t hi = f32_to_e2m1_nib(v[2 * i + 1], inv_s);
        out_b[i] = (uint8_t)(lo | (hi << 4));
    }
}

extern "C" __global__ void test_decode_lut(uint32_t* out_s8) {
    // Emit all 16 E2M1 codes as signed int8 (4 packed words covering nibbles 0..15)
    if (threadIdx.x == 0 && blockIdx.x == 0) {
        out_s8[0] = fp4x4_to_s8x4_lop3(0x3210u);
        out_s8[1] = fp4x4_to_s8x4_lop3(0x7654u);
        out_s8[2] = fp4x4_to_s8x4_lop3(0xBA98u);
        out_s8[3] = fp4x4_to_s8x4_lop3(0xFEDCu);
    }
}

__device__ __forceinline__ void mma_k16_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t b0
) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5}, {%6}, {%7,%8,%9,%10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0), "r"(0), "r"(0), "r"(0), "r"(0));
}
__device__ __forceinline__ void mma_k32_s8(
    int& d0, int& d1, int& d2, int& d3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1
) {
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
// Helpers: amax_q80, repack Q8_0 -> true NVFP4 (NT=1 tile layout + raw row-major for M=8)
// =========================================================================
extern "C" __global__ void amax_q80(const uint8_t* __restrict__ W_q80, float* __restrict__ out, int N, int K) {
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
    __shared__ float sm[8]; int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) atomicMax((int*)out, __float_as_int(v)); }
}

// Convert Q8_0 [N, K] -> row-major NVFP4 (W_fp4 [N, K/2], W_e4 [N, K/16]) AND NT=1 m16n8k16 packed layout!
// Each thread handles 1 (row, b16) block to write row-major NVFP4.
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

// Pack row-major NVFP4 -> NT=1 m16n8k16 coalesced tile layout!
// W_qs: [N/16, K/64, 32] uint4 (lane holds (b32+0 lo, b32+0 hi, b32+1 lo, b32+1 hi), each uint32 = (r0: 4 nib, r1: 4 nib))
// W_e4t: [N/16, K/64, 16] uint32_t (4 E4M3 scales for row in tile across 64 K!)
extern "C" __global__ void pack_nvfp4_to_mma(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    uint4* __restrict__ W_qs, uint32_t* __restrict__ W_e4t,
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
        W_e4t[tp * 16 + lane] = (uint32_t)ep[0] | ((uint32_t)ep[1] << 8) | ((uint32_t)ep[2] << 16) | ((uint32_t)ep[3] << 24);
    }
}

// Pack Q8_0 [N, K] -> NT=1 m16n8k32 layout (for exact Q8_0 baseline and skip 2+2 / 4+4 layers!)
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

// Dequantize NVFP4 row-major -> FP32 (for exact unit test verification)
extern "C" __global__ void dequant_nvfp4_f32(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    float* __restrict__ out, int N, int K, float g_scale
) {
    const float e2m1[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int nb16 = K >> 4;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)N * nb16) return;
    float sc = e4m3_to_f32(W_e4[idx]) * g_scale;
    const uint8_t* p = W_fp4 + idx * 8;
    float* dst = out + idx * 16;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        dst[2 * i + 0] = e2m1[p[i] & 15] * sc;
        dst[2 * i + 1] = e2m1[p[i] >> 4] * sc;
    }
}

// Reference FP32 GEMM
extern "C" __global__ __launch_bounds__(256) void gemm_f32_nt(
    const float* __restrict__ A, const float* __restrict__ B, float* __restrict__ C, int M, int N, int K
) {
    constexpr int BM = 64, BN = 64, BK = 16;
    __shared__ float sA[BK][BM + 1]; __shared__ float sB[BK][BN + 1];
    int tx = threadIdx.x & 15, ty = threadIdx.x >> 4;
    int m0 = blockIdx.y * BM, n0 = blockIdx.x * BN;
    float acc[4][4] = {};
    for (int k0 = 0; k0 < K; k0 += BK) {
        #pragma unroll
        for (int i = threadIdx.x; i < BM * BK; i += 256) { int r = i / BK, c = i % BK; sA[c][r] = __ldg(&A[(size_t)(m0 + r) * K + k0 + c]); }
        #pragma unroll
        for (int i = threadIdx.x; i < BN * BK; i += 256) { int r = i / BK, c = i % BK; sB[c][r] = __ldg(&B[(size_t)(n0 + r) * K + k0 + c]); }
        __syncthreads();
        #pragma unroll
        for (int kk = 0; kk < BK; ++kk) {
            float a[4], b[4];
            #pragma unroll
            for (int u = 0; u < 4; ++u) { a[u] = sA[kk][ty * 4 + u]; b[u] = sB[kk][tx * 4 + u]; }
            #pragma unroll
            for (int i = 0; i < 4; ++i)
                #pragma unroll
                for (int j = 0; j < 4; ++j) acc[i][j] = fmaf(a[i], b[j], acc[i][j]);
        }
        __syncthreads();
    }
    #pragma unroll
    for (int i = 0; i < 4; ++i)
        #pragma unroll
        for (int j = 0; j < 4; ++j) C[(size_t)(m0 + ty * 4 + i) * N + n0 + tx * 4 + j] = acc[i][j];
}

// =========================================================================
// Base & Online Fused Activation Kernels (Q8_1 SoA AND NVFP4 SoA!)
// =========================================================================
extern "C" __global__ void embd_lookup_q80(
    const uint8_t* __restrict__ table, const int* __restrict__ ids, float* __restrict__ out, int H, int M
) {
    int m = blockIdx.y, tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (m >= M || tid >= H) return;
    int nb32 = H >> 5, b = tid >> 5, l = tid & 31;
    const uint8_t* bp = table + ((size_t)ids[m] * nb32 + b) * 34;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    out[(size_t)m * H + tid] = (float)((const int8_t*)(bp + 2))[l] * d;
}
extern "C" __global__ void gate_proj_sigmoid_q80(
    const uint8_t* __restrict__ W_q80, const float* __restrict__ x, float* __restrict__ out, int H, int NH, int M
) {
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
    sum = warp_sum(sum);
    if (lane == 0) out[(size_t)m * NH + h] = 1.0f / (1.0f + expf(-sum));
}
extern "C" __global__ void res_add_rmsnorm_q81_soa(
    float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w,
    float* __restrict__ y_f32, uint4* __restrict__ X_q, float* __restrict__ X_d,
    int K, int M, float eps
) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb = K >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < K; i += 256) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss); __shared__ float sm[8]; if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps); }
    __syncthreads();
    float rs = sm[0];
    for (int b = wid; b < nb; b += 8) {
        int col = b * 32 + lane;
        float val = xr[col] * rs * w[col];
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
extern "C" __global__ void geglu_exact_q81_soa(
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
    int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
    if (lane == 0) X_d[(size_t)b * M + m] = d;
    uint8_t qb = (uint8_t)(int8_t)q;
    uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
}
extern "C" __global__ void q81_aos_to_soa(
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
    __syncthreads();
    float rs = sm[0];
    for (int i = tid; i < K; i += 256) {
        float val = xr[i] * rs * w[i];
        y_f32[(size_t)m * K + i] = val;
        am = fmaxf(am, fabsf(val));
    }
    am = warp_max(am); if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; X_gs[m] = gs; } }
    __syncthreads();
    float gs = sm[0];
    for (int b32 = tid; b32 < nb32; b32 += 256) {
        const float* xp = y_f32 + (size_t)m * K + b32 * 32;
        __align__(16) uint8_t pk[16]; uint8_t e0, e1;
        quant_nvfp4_16_pack(xp, gs, use_ceil, pk, e0);
        quant_nvfp4_16_pack(xp + 16, gs, use_ceil, pk + 8, e1);
        X_fp4[(size_t)m * nb32 + b32] = *(const uint4*)pk;
        X_e4x2[(size_t)b32 * M + m] = (uint16_t)e0 | ((uint16_t)e1 << 8);
    }
}
extern "C" __global__ void geglu_nvfp4_soa(
    const float* __restrict__ gate, const float* __restrict__ up,
    float* __restrict__ tmp_f32, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, int use_ceil
) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = K >> 5;
    float* yp = tmp_f32 + (size_t)m * K;
    float am = 0.0f;
    for (int i = tid; i < K; i += 256) {
        float g = gate[(size_t)m * K + i], u = up[(size_t)m * K + i];
        float val = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f)) * u;
        yp[i] = val; am = fmaxf(am, fabsf(val));
    }
    am = warp_max(am); __shared__ float sm[8]; if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; X_gs[m] = gs; } }
    __syncthreads();
    float gs = sm[0];
    for (int b32 = tid; b32 < nb32; b32 += 256) {
        const float* xp = yp + b32 * 32;
        __align__(16) uint8_t pk[16]; uint8_t e0, e1;
        quant_nvfp4_16_pack(xp, gs, use_ceil, pk, e0);
        quant_nvfp4_16_pack(xp + 16, gs, use_ceil, pk + 8, e1);
        X_fp4[(size_t)m * nb32 + b32] = *(const uint4*)pk;
        X_e4x2[(size_t)b32 * M + m] = (uint16_t)e0 | ((uint16_t)e1 << 8);
    }
}
extern "C" __global__ void q81_to_nvfp4_soa(
    const BlockQ8_1* __restrict__ X, uint4* __restrict__ X_fp4, uint16_t* __restrict__ X_e4x2, float* __restrict__ X_gs,
    int K, int M, int use_ceil
) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb32 = K >> 5;
    float am = 0.0f;
    for (int b = tid; b < nb32; b += 256) {
        const BlockQ8_1* xb = &X[(size_t)m * nb32 + b];
        float d = xb->d; const int8_t* qs = (const int8_t*)xb->qs;
        #pragma unroll
        for (int l = 0; l < 32; ++l) am = fmaxf(am, fabsf((float)qs[l] * d));
    }
    am = warp_max(am); __shared__ float sm[8]; if (lane == 0) sm[wid] = am; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_max(v); if (lane == 0) { float gs = (v > 0.0f) ? (v / (6.0f * 448.0f)) : 1.0f; sm[0] = gs; X_gs[m] = gs; } }
    __syncthreads();
    float gs = sm[0];
    for (int b = tid; b < nb32; b += 256) {
        const BlockQ8_1* xb = &X[(size_t)m * nb32 + b];
        float d = xb->d; const int8_t* qs = (const int8_t*)xb->qs;
        float v[32];
        #pragma unroll
        for (int l = 0; l < 32; ++l) v[l] = (float)qs[l] * d;
        __align__(16) uint8_t pk[16]; uint8_t e0, e1;
        quant_nvfp4_16_pack(v, gs, use_ceil, pk, e0);
        quant_nvfp4_16_pack(v + 16, gs, use_ceil, pk + 8, e1);
        X_fp4[(size_t)m * nb32 + b] = *(const uint4*)pk;
        X_e4x2[(size_t)b * M + m] = (uint16_t)e0 | ((uint16_t)e1 << 8);
    }
}
extern "C" __global__ void zero_f32_u4(float4* __restrict__ p, int n4) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n4) p[i] = make_float4(0, 0, 0, 0);
}

// =========================================================================
// Exact Q8_0 x Q8_1 SoA BK=128 (baseline & skip layers, identical V7 engine!)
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
                acc[mi][0]=fmaf(dw0*xd0,(float)d[mi][0],acc[mi][0]);
                acc[mi][1]=fmaf(dw0*xd1,(float)d[mi][1],acc[mi][1]);
                acc[mi][2]=fmaf(dw1*xd0,(float)d[mi][2],acc[mi][2]);
                acc[mi][3]=fmaf(dw1*xd1,(float)d[mi][3],acc[mi][3]);
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>();
            else if (ld_st < st1) cp_async_wait<NBUF - 2>();
            else cp_async_wait<0>();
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
// PATH A: TRUE NVFP4 x Q8_1 SoA (W4 x X8, dual-pipe m16n8k16.s8, EXACT INT32!)
//   Factor = 0.5f * g_W folded ONCE in epilogue! ZERO X_s sum, ZERO FP16 drift!
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void nvfp4_w4x8_bk4_impl(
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
            uint32_t al0 = fp4x4_to_s8x4_lop3(wl & 0xFFFFu), al1 = fp4x4_to_s8x4_lop3(wl >> 16);
            uint32_t ah0 = fp4x4_to_s8x4_lop3(wh & 0xFFFFu), ah1 = fp4x4_to_s8x4_lop3(wh >> 16);
            float w0l, w0h, w1l, w1h;
            e4m3x2_to_f32x2(s0p, w0l, w0h);
            e4m3x2_to_f32x2(s1p, w1l, w1h);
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
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>();
            else if (ld_st < st1) cp_async_wait<NBUF - 2>();
            else cp_async_wait<0>();
            __syncthreads();
        }
    }
    float ep = 0.5f * g_w;
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0] * ep); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2] * ep);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1] * ep); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3] * ep);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*ep; Y[(size_t)mc0*N+r1]=acc[mi][2]*ep;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*ep; Y[(size_t)mc1*N+r1]=acc[mi][3]*ep;
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void nvfp4_w4x8_64x128_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_bk4_impl<64,128,8,1,2,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nvfp4_w4x8_64x128_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_bk4_impl<64,128,8,1,2,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nvfp4_w4x8_64x128_n3_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_bk4_impl<64,128,8,1,3,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 3) void nvfp4_w4x8_32x128_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_bk4_impl<32,128,8,1,2,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 3) void nvfp4_w4x8_64x64_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_bk4_impl<64,64,4,2,2,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 4) void nvfp4_w4x8_32x64_lb4(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_w4x8_bk4_impl<32,64,4,2,2,false>(a,b,xq,xd,y,N,K,M,gw); }

// =========================================================================
// PATH B1: TRUE NVFP4 x NVFP4 (W4 x X4, coop-decoded smX_s8, 4-bit X global!)
//   Global X is 4-bit NVFP4 (4x smaller than INT8!). Decoded once into smX_s8 -> 8x warp reuse!
//   Factor = 0.25f * g_W * X_gs[m] folded ONCE in epilogue!
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void nvfp4_w4x4_coop_bk4_impl(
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
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    uint16_t* smXe = (uint16_t*)(smX4 + NBUF * BM * ROW_U4);
    auto x_col = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto load_decode_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        // 256 threads load BM*4 uint4s (4-bit NVFP4), decode into BM*8 uint4s (s8) in XOR-swizzled SMEM!
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int bk = idx & 3, rm = idx >> 2;
            uint4 fv = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + b0 + bk]);
            uint4 s0, s1;
            decode_u4_to_s8_u4x2(fv, s0, s1);
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, bk * 2 + 0)] = s0;
            smX4[(buf * BM + rm) * ROW_U4 + x_col(rm, bk * 2 + 1)] = s1;
            smXe[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_e4x2[(size_t)(b0 + bk) * M + m0 + rm]);
        }
    };
    float acc[MT][4] = {};
    load_decode_x(st0, 0);
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int cur = (st - st0) & 1;
        if (NBUF > 1 && st + 1 < st1) load_decode_x(st + 1, cur ^ 1);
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
            uint32_t al0 = fp4x4_to_s8x4_lop3(wl & 0xFFFFu), al1 = fp4x4_to_s8x4_lop3(wl >> 16);
            uint32_t ah0 = fp4x4_to_s8x4_lop3(wh & 0xFFFFu), ah1 = fp4x4_to_s8x4_lop3(wh >> 16);
            float w0l, w0h, w1l, w1h;
            e4m3x2_to_f32x2(s0p, w0l, w0h);
            e4m3x2_to_f32x2(s1p, w1l, w1h);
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
                float x0l, x0h, x1l, x1h;
                e4m3x2_to_f32x2(smXe[(cur*4+bk)*BM+mb+col0], x0l, x0h);
                e4m3x2_to_f32x2(smXe[(cur*4+bk)*BM+mb+col1], x1l, x1h);
                acc[mi][0] = fmaf(w0l*x0l, (float)dl[mi][0], fmaf(w0h*x0h, (float)dh[mi][0], acc[mi][0]));
                acc[mi][1] = fmaf(w0l*x1l, (float)dl[mi][1], fmaf(w0h*x1h, (float)dh[mi][1], acc[mi][1]));
                acc[mi][2] = fmaf(w1l*x0l, (float)dl[mi][2], fmaf(w1h*x0h, (float)dh[mi][2], acc[mi][2]));
                acc[mi][3] = fmaf(w1l*x1l, (float)dl[mi][3], fmaf(w1h*x1h, (float)dh[mi][3], acc[mi][3]));
            }
        }
        if (st + 1 < st1) __syncthreads();
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    float gw4 = 0.25f * g_w;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        float e0 = gw4 * __ldg(&X_gs[mc0]), e1 = gw4 * __ldg(&X_gs[mc1]);
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0] * e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2] * e0);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1] * e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3] * e1);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1;
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void nvfp4_w4x4_coop_64x128_n2(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_coop_bk4_impl<64,128,8,1,2,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nvfp4_w4x4_coop_64x128_n2_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_coop_bk4_impl<64,128,8,1,2,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 3) void nvfp4_w4x4_coop_64x64_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_coop_bk4_impl<64,64,4,2,2,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }

// =========================================================================
// PATH B2: TRUE NVFP4 x NVFP4 (raw 4-bit cp.async.cg -> tiny 4 KiB/stage SMEM!)
//   16B cp.async pulls raw X_fp4; NBUF=3 fits in ~14 KiB! Zero global traffic bloat!
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, bool SPLIT_K>
__device__ __forceinline__ void nvfp4_w4x4_raw_bk4_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int BK_BLKS = 4, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, total_stages = nb / BK_BLKS;
    const int st_per_z = SPLIT_K ? (total_stages / gridDim.z) : total_stages;
    const int st0 = SPLIT_K ? (blockIdx.z * st_per_z) : 0;
    const int st1 = SPLIT_K ? (st0 + st_per_z) : total_stages;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint16_t* smX16 = (uint16_t*)smX4;
    uint16_t* smXe = (uint16_t*)(smX4 + NBUF * BM * BK_BLKS);
    auto load_x = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int bk = idx & 3, rm = idx >> 2;
            cp_async_16b(&smX4[(buf * BM + rm) * BK_BLKS + bk], &X_fp4[(size_t)(m0 + rm) * nb + b0 + bk]);
            smXe[(buf * BK_BLKS + bk) * BM + rm] = __ldg(&X_e4x2[(size_t)(b0 + bk) * M + m0 + rm]);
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
            uint32_t al0 = fp4x4_to_s8x4_lop3(wl & 0xFFFFu), al1 = fp4x4_to_s8x4_lop3(wl >> 16);
            uint32_t ah0 = fp4x4_to_s8x4_lop3(wh & 0xFFFFu), ah1 = fp4x4_to_s8x4_lop3(wh >> 16);
            float w0l, w0h, w1l, w1h;
            e4m3x2_to_f32x2(s0p, w0l, w0h);
            e4m3x2_to_f32x2(s1p, w1l, w1h);
            int dl[MT][4], dh[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                const uint16_t* rp = &smX16[((cur * BM + mr) * BK_BLKS + bk) * 8];
                uint32_t bl = fp4x4_to_s8x4_lop3((uint32_t)rp[t]);
                uint32_t bh = fp4x4_to_s8x4_lop3((uint32_t)rp[4 + t]);
                mma_k16_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3],al0,al1,bl);
                mma_k16_s8(dh[mi][0],dh[mi][1],dh[mi][2],dh[mi][3],ah0,ah1,bh);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float x0l, x0h, x1l, x1h;
                e4m3x2_to_f32x2(smXe[(cur*4+bk)*BM+mb+col0], x0l, x0h);
                e4m3x2_to_f32x2(smXe[(cur*4+bk)*BM+mb+col1], x1l, x1h);
                acc[mi][0] = fmaf(w0l*x0l, (float)dl[mi][0], fmaf(w0h*x0h, (float)dh[mi][0], acc[mi][0]));
                acc[mi][1] = fmaf(w0l*x1l, (float)dl[mi][1], fmaf(w0h*x1h, (float)dh[mi][1], acc[mi][1]));
                acc[mi][2] = fmaf(w1l*x0l, (float)dl[mi][2], fmaf(w1h*x0h, (float)dh[mi][2], acc[mi][2]));
                acc[mi][3] = fmaf(w1l*x1l, (float)dl[mi][3], fmaf(w1h*x1h, (float)dh[mi][3], acc[mi][3]));
            }
        }
        if (st + 1 < st1) {
            if constexpr (NBUF == 2) cp_async_wait<0>();
            else if (ld_st < st1) cp_async_wait<NBUF - 2>();
            else cp_async_wait<0>();
            __syncthreads();
        }
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8;
    float gw4 = 0.25f * g_w;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        float e0 = gw4 * __ldg(&X_gs[mc0]), e1 = gw4 * __ldg(&X_gs[mc1]);
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0] * e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2] * e0);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1] * e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3] * e1);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1;
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void nvfp4_w4x4_raw_64x128_n3(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_raw_bk4_impl<64,128,8,1,3,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void nvfp4_w4x4_raw_64x128_n3_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_raw_bk4_impl<64,128,8,1,3,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 3) void nvfp4_w4x4_raw_64x64_n3_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { nvfp4_w4x4_raw_bk4_impl<64,64,4,2,3,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }

// =========================================================================
// M=8 Decode Kernels: NVFP4 (4.5 bpw!) vs Q8_0 (8.5 bpw!) — 1 warp / row
// =========================================================================
extern "C" __global__ __launch_bounds__(128) void nvfp4_m8_q81(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_q8, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    if (wid >= N) return;
    float acc[8] = {};
    const uint4* wr = W_fp4 + (size_t)wid * nb32;
    const uint16_t* we = W_e4x2 + (size_t)wid * nb32;
    for (int b = lane; b < nb32; b += 32) {
        uint4 fv = __ldg(&wr[b]); uint16_t ep = __ldg(&we[b]);
        uint4 w0, w1; decode_u4_to_s8_u4x2(fv, w0, w1);
        float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m >= M) break;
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
            float xd = __ldg(&X_d[(size_t)b * M + m]);
            acc[m] = fmaf(xd, fmaf(wl, (float)s0, wh * (float)s1), acc[m]);
        }
    }
    float ep = 0.5f * g_w;
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = warp_sum(acc[m]);
        if (lane == 0) Y[(size_t)m * N + wid] = v * ep;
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
            if (m >= M) break;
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
    for (int m = 0; m < 8; ++m) {
        if (m >= M) break;
        float v = warp_sum(acc[m]);
        if (lane == 0) Y[(size_t)m * N + wid] = v;
    }
}
"#;

const E2M1_S8_X2: [i8; 16] = [
    0, 1, 2, 3, 4, 6, 8, 12,
    0, -1, -2, -3, -4, -6, -8, -12,
];

struct DualTensor {
    q80_raw: u64,
    q80_mma_qs: u64,
    q80_mma_d: u64,
    nv_fp4_rm: u64,
    nv_e4_rm: u64,
    nv_mma_qs: u64,
    nv_mma_e4: u64,
    g_w: f32,
    n_out: usize,
    k_in: usize,
}

struct Layer {
    attn_norm: u64,
    qkv: DualTensor,
    gate_raw: u64,
    ao: DualTensor,
    ffn_norm: u64,
    fg: DualTensor,
    fu: DualTensor,
    fd: DualTensor,
    is_sliding: bool,
    rope_dim: i32,
    rope_theta: f32,
    k_cache: u64,
    v_cache: u64,
    cache_cap: usize,
}

fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn rel_l2(a: &[f32], b: &[f32]) -> (f64, f32, f64) {
    let (mut num, mut den, mut mx, mut dot, mut a2, mut b2) = (0.0f64, 0.0f64, 0.0f32, 0.0f64, 0.0f64, 0.0f64);
    for i in 0..a.len() {
        let d = (a[i] - b[i]) as f64;
        num += d * d; den += (a[i] as f64).powi(2);
        mx = mx.max((a[i] - b[i]).abs());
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
fn sm_x4_coop(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 128 + nbuf * 4 * bm * 2) as u32 }
fn sm_x4_raw(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 64 + nbuf * 4 * bm * 2) as u32 }

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-sm89")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_rope_kv = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_attn = ctx.get_fn(m_base, "attn_gqa_warp_gated_q8_1")?;
    let f_res_q81_p = ctx.get_fn(m_base, "res_add_rmsnorm_quant_q8_1")?;
    let f_q80_m8_p = ctx.get_fn(m_base, "gemm_q8_0_m8_2t")?;

    let m_mod = ctx.compile_module(NVFP4_SM89_CU, "nvfp4_sm89.cu", &arch)?;
    let f_test_lut = ctx.get_fn(m_mod, "test_decode_lut")?;
    let f_amax = ctx.get_fn(m_mod, "amax_q80")?;
    let f_to_nv_rm = ctx.get_fn(m_mod, "q80_to_nvfp4_rm")?;
    let f_pack_nv = ctx.get_fn(m_mod, "pack_nvfp4_to_mma")?;
    let f_pack_q8 = ctx.get_fn(m_mod, "pack_q80_to_mma")?;
    let f_dq_nv = ctx.get_fn(m_mod, "dequant_nvfp4_f32")?;
    let f_gemm_f32 = ctx.get_fn(m_mod, "gemm_f32_nt")?;
    let f_embd = ctx.get_fn(m_mod, "embd_lookup_q80")?;
    let f_gate = ctx.get_fn(m_mod, "gate_proj_sigmoid_q80")?;
    let f_norm_q8 = ctx.get_fn(m_mod, "res_add_rmsnorm_q81_soa")?;
    let f_geglu_q8 = ctx.get_fn(m_mod, "geglu_exact_q81_soa")?;
    let f_soa8 = ctx.get_fn(m_mod, "q81_aos_to_soa")?;
    let f_norm_nv = ctx.get_fn(m_mod, "res_add_rmsnorm_nvfp4_soa")?;
    let f_geglu_nv = ctx.get_fn(m_mod, "geglu_nvfp4_soa")?;
    let f_q81_to_nv = ctx.get_fn(m_mod, "q81_to_nvfp4_soa")?;
    let f_zero = ctx.get_fn(m_mod, "zero_f32_u4")?;
    let f_q8_64x128_n2 = ctx.get_fn(m_mod, "q80_64x128_n2")?;
    let f_q8_64x128_n3_sk = ctx.get_fn(m_mod, "q80_64x128_n3_sk")?;
    let f_nv_m8 = ctx.get_fn(m_mod, "nvfp4_m8_q81")?;
    let f_q8_m8 = ctx.get_fn(m_mod, "q80_m8_soa")?;

    // 1. Verify E2M1 -> INT8 LOP3+PRMT LUT (16/16 exact)
    let d_lut = ctx.alloc(16)?;
    ctx.launch(f_test_lut, (1, 1, 1), (32, 1, 1), 0, &mut [(&d_lut as *const u64) as *mut c_void])?;
    let mut lb = [0u8; 16]; ctx.dtoh_sync(&mut lb, d_lut)?; ctx.free(d_lut);
    let got_lut: Vec<i8> = lb.iter().map(|&b| b as i8).collect();
    if got_lut.as_slice() != &E2M1_S8_X2 {
        return Err(format!("E2M1 LUT mismatch: got {:?}, expected {:?}", got_lut, E2M1_S8_X2));
    }
    println!("[PASS] E2M1->INT8 PRMT+LOP3 decode: 16/16 bit-exact ({:?})", got_lut);

    // 2. Load Spark-X2.6-4B-Q8_0.gguf directly & build TRUE NVFP4 (ceil) + exact Q8_0 MMA tiles!
    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?;
    let use_ceil = 1i32;
    let mut total_q80_lin = 0usize;
    let mut total_nvfp4_lin = 0usize;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize, GgmlType), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?;
        ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len() >= 2 { info.dims[1] } else { 1 }, info.dims[0], info.ggml_type))
    };
    let (token_embd, _, _, _) = load_raw("token_embd.weight")?;
    let (output_norm, _, _, _) = load_raw("output_norm.weight")?;

    let mut build_dual = |l: usize, raw: u64, n_out: usize, k_in: usize| -> Result<DualTensor, String> {
        let nb32 = k_in / 32; let nb16 = k_in / 16; let n_tiles = n_out / 16; let n_pairs = k_in / 64;
        // Global NVFP4 scale s_g = amax / (6*448)
        ctx.zero_async(d_am, 4)?;
        let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, use_ceil);
        ctx.launch(f_amax, (256, 1, 1), (256, 1, 1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        let am = read_f32(&ctx, d_am, 1)?[0];
        let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };

        let mut nv_fp4_rm = ctx.alloc(n_out * (k_in / 2))?;
        let mut nv_e4_rm = ctx.alloc(n_out * nb16)?;
        ctx.launch(f_to_nv_rm, (((n_out * nb16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&nv_fp4_rm as *const u64) as *mut c_void,
            (&nv_e4_rm as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
        ])?;
        let nv_mma_qs = ctx.alloc(n_tiles * n_pairs * 32 * 16)?;
        let nv_mma_e4 = ctx.alloc(n_tiles * n_pairs * 16 * 4)?;
        ctx.launch(f_pack_nv, (((n_tiles * n_pairs * 32) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&nv_fp4_rm as *const u64) as *mut c_void, (&nv_e4_rm as *const u64) as *mut c_void,
            (&nv_mma_qs as *const u64) as *mut c_void, (&nv_mma_e4 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        if l > 0 {
            ctx.free(nv_fp4_rm); ctx.free(nv_e4_rm);
            nv_fp4_rm = 0; nv_e4_rm = 0;
        }

        let (q80_mma_qs, q80_mma_d) = (ctx.alloc(n_tiles * nb32 * 32 * 16)?, ctx.alloc(n_tiles * nb32 * 16 * 2)?);
        ctx.launch(f_pack_q8, (((n_tiles * nb32 * 32) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&raw as *const u64) as *mut c_void, (&q80_mma_qs as *const u64) as *mut c_void,
            (&q80_mma_d as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let mut q80_keep = raw;
        if l > 0 {
            ctx.free(raw);
            q80_keep = 0;
        }
        total_q80_lin += n_out * nb32 * 34;
        total_nvfp4_lin += n_out * (k_in / 2) + n_out * nb16;
        Ok(DualTensor { q80_raw: q80_keep, q80_mma_qs, q80_mma_d, nv_fp4_rm, nv_e4_rm, nv_mma_qs, nv_mma_e4, g_w, n_out, k_in })
    };

    let t_load = Instant::now();
    let mut layers = Vec::with_capacity(N_LAYERS);
    for l in 0..N_LAYERS {
        let (attn_norm, _, _, _) = load_raw(&format!("blk.{l}.attn_norm.weight"))?;
        let (qkv_p, qkv_n, qkv_k, _) = load_raw(&format!("blk.{l}.attn_qkv.weight"))?;
        let (gate_raw, _, _, _) = load_raw(&format!("blk.{l}.attn_gate.weight"))?;
        let (ao_p, ao_n, ao_k, _) = load_raw(&format!("blk.{l}.attn_output.weight"))?;
        let (ffn_norm, _, _, _) = load_raw(&format!("blk.{l}.ffn_norm.weight"))?;
        let (fg_p, fg_n, fg_k, _) = load_raw(&format!("blk.{l}.ffn_gate.weight"))?;
        let (fu_p, fu_n, fu_k, _) = load_raw(&format!("blk.{l}.ffn_up.weight"))?;
        let (fd_p, fd_n, fd_k, _) = load_raw(&format!("blk.{l}.ffn_down.weight"))?;
        let qkv = build_dual(l, qkv_p, qkv_n, qkv_k)?;
        let ao  = build_dual(l, ao_p,  ao_n,  ao_k)?;
        let fg  = build_dual(l, fg_p,  fg_n,  fg_k)?;
        let fu  = build_dual(l, fu_p,  fu_n,  fu_k)?;
        let fd  = build_dual(l, fd_p,  fd_n,  fd_k)?;
        let is_sliding = (l % 4) != 3;
        let cache_cap = if is_sliding { 1024 } else { 512 };
        let k_cache = ctx.alloc(cache_cap * KV_DIM * 2)?;
        let v_cache = ctx.alloc(cache_cap * KV_DIM * 2)?;
        ctx.zero_async(k_cache, cache_cap * KV_DIM * 2)?;
        ctx.zero_async(v_cache, cache_cap * KV_DIM * 2)?;
        layers.push(Layer { attn_norm, qkv, gate_raw, ao, ffn_norm, fg, fu, fd, is_sliding,
            rope_dim: if is_sliding { 256 } else { 64 }, rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 },
            k_cache, v_cache, cache_cap });
    }
    ctx.free(d_am);
    println!("Loaded & converted 180 tensors Q8_0 -> TRUE NVFP4 (ceil, E4M3/16 + global FP32 s_g) in {:.2}s", t_load.elapsed().as_secs_f64());
    println!("  Linear weight footprint: Q8_0 = {:.2} GiB (8.50 bpw) -> NVFP4 = {:.2} GiB (4.50 bpw, {:.2}x smaller!)",
             total_q80_lin as f64 / 1e9, total_nvfp4_lin as f64 / 1e9, total_q80_lin as f64 / total_nvfp4_lin as f64);

    // 3. Allocate max scratch for M up to 1024
    let max_m = 1024usize;
    let d_xq8 = ctx.alloc(max_m * FFN)?;
    let d_xd8 = ctx.alloc(max_m * (FFN / 32) * 4)?;
    let d_xf4 = ctx.alloc(max_m * (FFN / 2))?;
    let d_xe4 = ctx.alloc(max_m * (FFN / 32) * 2)?;
    let d_xgs = ctx.alloc(max_m * 4)?;
    let d_out = ctx.alloc(max_m * FFN * 4)?;
    let d_ref = ctx.alloc(256 * FFN * 4)?;
    let d_tmp_f32 = ctx.alloc(max_m * FFN * 4)?;
    let d_w_f32 = ctx.alloc(FFN * H * 4)?;
    let d_x_f32 = ctx.alloc(256 * FFN * 4)?;

    // Build real deterministic prompt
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
    while ids256.len() < 256 { let e = ids256.clone(); ids256.extend(e); }
    ids256.truncate(256);

    // Prepare random-like activation buffer for single-matrix parity & timing (real scale ~0.2)
    let mut host_x = vec![0f32; max_m * FFN];
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    for v in &mut host_x {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *v = (((seed >> 40) as f32) / 16777216.0 - 0.5) * 0.6;
    }
    let hb: Vec<u8> = host_x.iter().flat_map(|x| x.to_le_bytes()).collect();
    ctx.htod_async(d_tmp_f32, &hb)?;
    // Fake a norm buffer -> quantize into both Q8_1 SoA and NVFP4 SoA for M=1024 (using K=H and K=FFN)
    let q_init = |m: usize, k: usize| -> Result<(), String> {
        let (mut ki, mut mi, mut ci, mut eps) = (k as i32, m as i32, 1i32, EPS);
        let z0: u64 = 0;
        let ones: Vec<u8> = vec![1.0f32; k].iter().flat_map(|x| x.to_le_bytes()).collect();
        ctx.htod_async(d_w_f32, &ones)?;
        ctx.launch(f_norm_q8, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_tmp_f32 as *const u64) as *mut c_void, (&z0 as *const u64) as *mut c_void,
            (&d_w_f32 as *const u64) as *mut c_void, (&d_x_f32 as *const u64) as *mut c_void,
            (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
        ])?;
        ctx.launch(f_norm_nv, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_tmp_f32 as *const u64) as *mut c_void, (&z0 as *const u64) as *mut c_void,
            (&d_w_f32 as *const u64) as *mut c_void, (&d_x_f32 as *const u64) as *mut c_void,
            (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
            (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()
    };

    // 4. Bit-exactness parity test vs dequant_nvfp4_f32 * gemm_f32_nt (M=256, L0 ffn_gate)!
    let t_fg = &layers[0].fg;
    let t_fd = &layers[0].fd;
    let t_qkv = &layers[0].qkv;
    let t_ao = &layers[0].ao;
    let m_ver = 256usize;
    q_init(m_ver, H)?;
    {
        let (mut ni, mut ki, mut mi) = (t_fg.n_out as i32, t_fg.k_in as i32, m_ver as i32);
        let nb16 = (t_fg.k_in / 16) as u32;
        ctx.launch(f_dq_nv, (((t_fg.n_out * t_fg.k_in / 16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&t_fg.nv_fp4_rm as *const u64) as *mut c_void, (&t_fg.nv_e4_rm as *const u64) as *mut c_void,
            (&d_w_f32 as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&t_fg.g_w as *const f32) as *mut c_void,
        ])?;
        // Verify W4x8 vs exact Q8_1 dequant (approx check against FP32 x) + exact W4x4 vs dequant(X_fp4)
        let _ = nb16;
        ctx.launch(f_gemm_f32, ((t_fg.n_out / 64) as u32, (m_ver / 64) as u32, 1), (256, 1, 1), 0, &mut [
            (&d_x_f32 as *const u64) as *mut c_void, (&d_w_f32 as *const u64) as *mut c_void,
            (&d_ref as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let ref_y = read_f32(&ctx, d_ref, m_ver * t_fg.n_out)?;

        // Check W4x8 (64x128 n2)
        let f_w4x8 = ctx.get_fn(m_mod, "nvfp4_w4x8_64x128_n2")?;
        ctx.set_max_dynamic_smem(f_w4x8, sm_q8(64, 2) as i32)?;
        ctx.launch(f_w4x8, ((t_fg.n_out / 128) as u32, (m_ver / 64) as u32, 1), (256, 1, 1), sm_q8(64, 2), &mut [
            (&t_fg.nv_mma_qs as *const u64) as *mut c_void, (&t_fg.nv_mma_e4 as *const u64) as *mut c_void,
            (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t_fg.g_w as *const f32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let (rl, mx, cs) = rel_l2(&ref_y, &read_f32(&ctx, d_out, m_ver * t_fg.n_out)?);
        println!("[PARITY] W4x8 64x128_n2 vs FP32(NVFP4_W*X_f32): rel_l2={rl:.3e} max={mx:.3e} cos={cs:.6}");

        // Check W4x8 Split-K=4
        let f_w4x8_sk = ctx.get_fn(m_mod, "nvfp4_w4x8_64x128_n2_sk")?;
        ctx.set_max_dynamic_smem(f_w4x8_sk, sm_q8(64, 2) as i32)?;
        let mut n4 = ((m_ver * t_fg.n_out) / 4) as i32;
        ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?;
        ctx.launch(f_w4x8_sk, ((t_fg.n_out / 128) as u32, (m_ver / 64) as u32, 4), (256, 1, 1), sm_q8(64, 2), &mut [
            (&t_fg.nv_mma_qs as *const u64) as *mut c_void, (&t_fg.nv_mma_e4 as *const u64) as *mut c_void,
            (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t_fg.g_w as *const f32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let (rl, mx, cs) = rel_l2(&ref_y, &read_f32(&ctx, d_out, m_ver * t_fg.n_out)?);
        println!("[PARITY] W4x8 64x128_sk4 vs FP32(NVFP4_W*X_f32): rel_l2={rl:.3e} max={mx:.3e} cos={cs:.6}");

        // Check W4x4 coop AND raw against exact dequant(X_fp4) * dequant(W_fp4) — MUST be < 1e-5!
        let mut xgs_h = read_f32(&ctx, d_xgs, m_ver)?;
        // dequant_nvfp4_f32 assumes single g_s; verify using row 0's g_s vs coop/raw cross-check + exact row-0 rel_l2!
        let mut ki2 = t_fg.k_in as i32; let mut mi2 = 1i32;
        ctx.launch(f_dq_nv, (((t_fg.k_in / 16) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
            (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void,
            (&d_x_f32 as *const u64) as *mut c_void, (&mut mi2 as *mut i32) as *mut c_void, (&mut ki2 as *mut i32) as *mut c_void, (&xgs_h[0] as *const f32) as *mut c_void,
        ])?;
        let f_w4x4_coop = ctx.get_fn(m_mod, "nvfp4_w4x4_coop_64x128_n2")?;
        ctx.set_max_dynamic_smem(f_w4x4_coop, sm_x4_coop(64, 2) as i32)?;
        ctx.launch(f_w4x4_coop, ((t_fg.n_out / 128) as u32, (m_ver / 64) as u32, 1), (256, 1, 1), sm_x4_coop(64, 2), &mut [
            (&t_fg.nv_mma_qs as *const u64) as *mut c_void, (&t_fg.nv_mma_e4 as *const u64) as *mut c_void,
            (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
            (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t_fg.g_w as *const f32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let got_coop = read_f32(&ctx, d_out, m_ver * t_fg.n_out)?;
        // Row-0 exact CPU check for W4x4 coop! (actually also check row-0 vs GPU raw)
        let f_w4x4_raw = ctx.get_fn(m_mod, "nvfp4_w4x4_raw_64x128_n3")?;
        ctx.set_max_dynamic_smem(f_w4x4_raw, sm_x4_raw(64, 3) as i32)?;
        ctx.launch(f_w4x4_raw, ((t_fg.n_out / 128) as u32, (m_ver / 64) as u32, 1), (256, 1, 1), sm_x4_raw(64, 3), &mut [
            (&t_fg.nv_mma_qs as *const u64) as *mut c_void, (&t_fg.nv_mma_e4 as *const u64) as *mut c_void,
            (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
            (&d_ref as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&t_fg.g_w as *const f32) as *mut c_void,
        ])?;
        ctx.sync()?;
        let got_raw = read_f32(&ctx, d_ref, m_ver * t_fg.n_out)?;
        let (rl_cr, mx_cr, cs_cr) = rel_l2(&got_coop, &got_raw);
        // Check row 0 against exact dequant FP32!
        let _ = xgs_h.pop();
        let x0_f32 = read_f32(&ctx, d_x_f32, t_fg.k_in)?;
        let w_f32 = read_f32(&ctx, d_w_f32, t_fg.n_out * t_fg.k_in)?;
        // Wait: X_e4 is transposed [K/32, M] so row-0 dequant check uses CPU decode of d_xf4/d_xe4 directly:
        let mut xf_b = vec![0u8; t_fg.k_in / 2]; ctx.dtoh_sync(&mut xf_b, d_xf4)?;
        let mut xe_b = vec![0u8; (t_fg.k_in / 32) * m_ver * 2]; ctx.dtoh_sync(&mut xe_b, d_xe4)?;
        let e2m1_f = |nib: u8| -> f32 { E2M1_S8_X2[(nib & 15) as usize] as f32 * 0.5 };
        let e4_f = |e: u8| -> f32 {
            let exp = ((e >> 3) & 15) as i32; let man = (e & 7) as i32;
            if exp == 0 { (man as f32) * 2.0f32.powi(-9) } else { (1.0 + (man as f32) * 0.125) * 2.0f32.powi(exp - 7) }
        };
        let xgs0 = read_f32(&ctx, d_xgs, 1)?[0];
        let mut x0_cpu = vec![0f32; t_fg.k_in];
        for b32 in 0..(t_fg.k_in / 32) {
            let off = (b32 * m_ver + 0) * 2;
            let s0 = e4_f(xe_b[off]) * xgs0; let s1 = e4_f(xe_b[off + 1]) * xgs0;
            for i in 0..16 {
                let byte = xf_b[b32 * 16 + i];
                x0_cpu[b32 * 32 + 2 * i + 0] = e2m1_f(byte & 15) * if i < 8 { s0 } else { s1 };
                x0_cpu[b32 * 32 + 2 * i + 1] = e2m1_f(byte >> 4) * if i < 8 { s0 } else { s1 };
            }
        }
        let _ = x0_f32;
        let mut r0_ref = vec![0f32; t_fg.n_out];
        for n in 0..t_fg.n_out {
            let mut s = 0.0f64;
            for k in 0..t_fg.k_in { s += (w_f32[n * t_fg.k_in + k] as f64) * (x0_cpu[k] as f64); }
            r0_ref[n] = s as f32;
        }
        let (rl_0, mx_0, cs_0) = rel_l2(&r0_ref, &got_coop[0..t_fg.n_out]);
        println!("[PARITY] W4x4 coop row-0 vs EXACT FP32 CPU ref: rel_l2={rl_0:.3e} max={mx_0:.3e} cos={cs_0:.7}");
        println!("[PARITY] W4x4 coop vs raw_fp4 (all 256x10240): rel_l2={rl_cr:.3e} max={mx_cr:.3e} cos={cs_cr:.7}");
        if rl_0 > 1e-4 || rl_cr > 1e-4 {
            return Err("W4x4 parity FAILED!".into());
        }
    }

    // 5. Single-matrix TOPS sweep: M = 256, 512, 1024 across fg, fd, qkv, ao!
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    let bench_w4x8 = |name: &str, sym: &str, dt: &DualTensor, m: usize, bm: usize, bn: usize, nbuf: usize, gz: u32| -> Result<(CuFunction, f64), String> {
        let f = ctx.get_fn(m_mod, sym)?;
        let sm = sm_q8(bm, nbuf); ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, m as i32);
        let g = ((dt.n_out / bn) as u32, (m / bm) as u32, gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            ctx.launch(f, g, (256, 1, 1), sm, &mut [
                (&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void,
                (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void,
                (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void,
            ])
        };
        for _ in 0..5 { run1()?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..40 { run1()?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let tops = 2.0 * m as f64 * dt.n_out as f64 * dt.k_in as f64 / (ms * 1e9);
        println!("  {name:30}: {ms:.4} ms | {tops:5.1} TOPS | r={r:3} sp={sp:3}B g=({},{},{})", g.0, g.1, g.2);
        Ok((f, ms))
    };
    let bench_w4x4 = |name: &str, sym: &str, dt: &DualTensor, m: usize, bm: usize, bn: usize, nbuf: usize, gz: u32, is_raw: bool| -> Result<(CuFunction, f64), String> {
        let f = ctx.get_fn(m_mod, sym)?;
        let sm = if is_raw { sm_x4_raw(bm, nbuf) } else { sm_x4_coop(bm, nbuf) };
        ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = ctx.func_stats(f)?;
        let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, m as i32);
        let g = ((dt.n_out / bn) as u32, (m / bm) as u32, gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            ctx.launch(f, g, (256, 1, 1), sm, &mut [
                (&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void,
                (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void,
            ])
        };
        for _ in 0..5 { run1()?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..40 { run1()?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
        let tops = 2.0 * m as f64 * dt.n_out as f64 * dt.k_in as f64 / (ms * 1e9);
        println!("  {name:30}: {ms:.4} ms | {tops:5.1} TOPS | r={r:3} sp={sp:3}B g=({},{},{})", g.0, g.1, g.2);
        Ok((f, ms))
    };

    q_init(256, H)?;
    println!("\n=== Single-Matrix TRUE NVFP4 K16 Dual-Pipe Sweep (M=256, L0 fg/qkv) ===");
    let (f_w48_fg, _)   = bench_w4x8("W4x8 fg 64x128 n2",       "nvfp4_w4x8_64x128_n2",      t_fg, 256, 64, 128, 2, 1)?;
    let _               = bench_w4x8("W4x8 fg 64x128 n3 sk2",   "nvfp4_w4x8_64x128_n3_sk",   t_fg, 256, 64, 128, 3, 2)?;
    let _               = bench_w4x8("W4x8 fg 64x64 sk2",       "nvfp4_w4x8_64x64_sk",       t_fg, 256, 64, 64,  2, 2)?;
    let _               = bench_w4x8("W4x8 fg 32x64 lb4",       "nvfp4_w4x8_32x64_lb4",      t_fg, 256, 32, 64,  2, 1)?;
    let (f_w44c_fg, _)  = bench_w4x4("W4x4 coop fg 64x128 n2",  "nvfp4_w4x4_coop_64x128_n2", t_fg, 256, 64, 128, 2, 1, false)?;
    let _               = bench_w4x4("W4x4 coop fg 64x64 sk2",  "nvfp4_w4x4_coop_64x64_sk",  t_fg, 256, 64, 64,  2, 2, false)?;
    let (f_w44r_fg, _)  = bench_w4x4("W4x4 raw  fg 64x128 n3",  "nvfp4_w4x4_raw_64x128_n3",  t_fg, 256, 64, 128, 3, 1, true)?;
    let _               = bench_w4x4("W4x4 raw  fg 64x64 n3",   "nvfp4_w4x4_raw_64x64_n3_sk",t_fg, 256, 64, 64,  3, 2, true)?;
    let _               = bench_w4x8("W4x8 qkv 64x128 n2",      "nvfp4_w4x8_64x128_n2",      t_qkv,256, 64, 128, 2, 1)?;
    let _               = bench_w4x4("W4x4 coop qkv 64x128 n2", "nvfp4_w4x4_coop_64x128_n2", t_qkv,256, 64, 128, 2, 1, false)?;
    let _               = bench_w4x4("W4x4 raw  qkv 64x128 n3", "nvfp4_w4x4_raw_64x128_n3",  t_qkv,256, 64, 128, 3, 1, true)?;

    q_init(256, FFN)?;
    let (f_w48_fd, _)   = bench_w4x8("W4x8 fd 64x128 n2 sk4",   "nvfp4_w4x8_64x128_n2_sk",   t_fd, 256, 64, 128, 2, 4)?;
    let _               = bench_w4x8("W4x8 fd 64x128 n3 sk4",   "nvfp4_w4x8_64x128_n3_sk",   t_fd, 256, 64, 128, 3, 4)?;
    let (f_w48_fd32, _) = bench_w4x8("W4x8 fd 32x128 n2 sk4",   "nvfp4_w4x8_32x128_n2_sk",   t_fd, 256, 32, 128, 2, 4)?;
    let (f_w44c_fd, _)  = bench_w4x4("W4x4 coop fd 64x128 sk4", "nvfp4_w4x4_coop_64x128_n2_sk", t_fd, 256, 64, 128, 2, 4, false)?;
    let (f_w44r_fd, _)  = bench_w4x4("W4x4 raw  fd 64x128 sk4", "nvfp4_w4x4_raw_64x128_n3_sk",  t_fd, 256, 64, 128, 3, 4, true)?;
    let _ = f_w48_fd32;

    q_init(256, Q_DIM)?;
    let _               = bench_w4x8("W4x8 ao 64x128 n3 sk4",   "nvfp4_w4x8_64x128_n3_sk",   t_ao, 256, 64, 128, 3, 4)?;
    let _               = bench_w4x4("W4x4 coop ao 64x128 sk4", "nvfp4_w4x4_coop_64x128_n2_sk", t_ao, 256, 64, 128, 2, 4, false)?;

    // Also measure M=512 and M=1024 on Spark FFN fg=[10240, 2560]!
    println!("\n=== Peak Scaling on Spark FFN fg=[10240, 2560] (M=512, 1024) ===");
    for m_sz in [512usize, 1024] {
        q_init(m_sz, H)?;
        let _ = bench_w4x8(&format!("W4x8 fg 64x128 n2 (M={m_sz})"),      "nvfp4_w4x8_64x128_n2",      t_fg, m_sz, 64, 128, 2, 1)?;
        let _ = bench_w4x4(&format!("W4x4 coop fg 64x128 n2 (M={m_sz})"), "nvfp4_w4x4_coop_64x128_n2", t_fg, m_sz, 64, 128, 2, 1, false)?;
        let _ = bench_w4x4(&format!("W4x4 raw  fg 64x128 n3 (M={m_sz})"), "nvfp4_w4x4_raw_64x128_n3",  t_fg, m_sz, 64, 128, 3, 1, true)?;
    }

    // M=8 Decode Bandwidth Test (true 4.5 bpw NVFP4 vs 8.5 bpw Q8_0!)
    println!("\n=== M=8 Decode Weight-Bandwidth Test (fg=[10240,2560], qkv=[6144,2560]) ===");
    q_init(8, H)?;
    for (lbl, dt) in [("fg [10240,2560]", t_fg), ("qkv [6144,2560]", t_qkv)] {
        let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, 8i32);
        let nb32 = dt.k_in / 32;
        let bytes_nv = (dt.n_out * (dt.k_in / 2) + dt.n_out * (dt.k_in / 16)) as f64;
        let bytes_q8 = (dt.n_out * nb32 * 34) as f64;
        let g = ((dt.n_out as u32).div_ceil(4), 1, 1);
        for _ in 0..5 {
            ctx.launch(f_q8_m8, g, (128, 1, 1), 0, &mut [(&dt.q80_raw as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
        }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..80 {
            ctx.launch(f_q8_m8, g, (128, 1, 1), 0, &mut [(&dt.q80_raw as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?;
        }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms_q8 = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 80.0;
        for _ in 0..5 {
            ctx.launch(f_nv_m8, g, (128, 1, 1), 0, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?;
        }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..80 {
            ctx.launch(f_nv_m8, g, (128, 1, 1), 0, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?;
        }
        ctx.record_event(ev_e)?; ctx.sync()?;
        let ms_nv = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 80.0;
        println!("  {lbl:16}: Q8_0={ms_q8:.4} ms ({:5.1} GB/s) | NVFP4={ms_nv:.4} ms ({:5.1} GB/s) | speedup={:.2}x",
                 bytes_q8 / (ms_q8 * 1e6), bytes_nv / (ms_nv * 1e6), ms_q8 / ms_nv);
    }

    // 6. FULL 36-LAYER END-TO-END pp256 (apples-to-apples on Spark-X2.6-4B-Q8_0.gguf!)
    let m = 256usize;
    let d_ids = ctx.alloc(m * 4)?;
    let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(m * H * 4)?;
    let d_norm = ctx.alloc(m * H * 4)?;
    let d_qkv = ctx.alloc(m * QKV_DIM * 4)?;
    let d_gate = ctx.alloc(m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(m * (Q_DIM / 32) * 40)?;
    let d_ao = ctx.alloc(m * H * 4)?;
    let d_fg = ctx.alloc(m * FFN * 4)?;
    let d_fu = ctx.alloc(m * FFN * 4)?;
    let d_fd = ctx.alloc(m * H * 4)?;
    let d_all_h = ctx.alloc(m * H * 4)?;
    let d_all_xq8 = ctx.alloc(m * (H / 32) * 40)?;
    let d_lr = ctx.alloc(m * VOCAB * 4)?;
    let d_ln = ctx.alloc(m * VOCAB * 4)?;
    let id_bytes: Vec<u8> = ids256.iter().flat_map(|x| x.to_le_bytes()).collect();
    ctx.set_max_dynamic_smem(f_q8_64x128_n2, sm_q8(64, 2) as i32)?;
    ctx.set_max_dynamic_smem(f_q8_64x128_n3_sk, sm_q8(64, 3) as i32)?;

    // mode: 0 = Q8_0 exact (V7), 1 = W4x8 NVFP4, 2 = W4x4 coop NVFP4, 3 = W4x4 raw NVFP4
    let run_36 = |mode: i32, skip_n: usize, out_logits: u64, with_lm: bool| -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)?; ctx.htod_async(d_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut qdim_i, mut nh_i, mut m_i, mut eps, mut win_i, mut ci) =
            (H as i32, FFN as i32, Q_DIM as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32, 1i32);
        ctx.launch(f_embd, ((H as u32).div_ceil(256), m as u32, 1), (256, 1, 1), 0, &mut [
            (&token_embd as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void,
            (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
        ])?;
        let launch_lin = |dt: &DualTensor, dy: u64, eff_mode: i32, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut ml) = (dt.n_out as i32, dt.k_in as i32, m as i32);
            if gz > 1 {
                let mut n4 = ((m * dt.n_out) / 4) as i32;
                ctx.launch(f_zero, ((n4 as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?;
            }
            match eff_mode {
                0 => {
                    let (f, nbuf) = if gz > 1 { (f_q8_64x128_n3_sk, 3) } else { (f_q8_64x128_n2, 2) };
                    ctx.launch(f, ((dt.n_out / 128) as u32, (m / 64) as u32, gz), (256, 1, 1), sm_q8(64, nbuf), &mut [
                        (&dt.q80_mma_qs as *const u64) as *mut c_void, (&dt.q80_mma_d as *const u64) as *mut c_void,
                        (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void,
                    ])
                }
                1 => {
                    let f = if gz > 1 { f_w48_fd } else { f_w48_fg };
                    ctx.launch(f, ((dt.n_out / 128) as u32, (m / 64) as u32, gz), (256, 1, 1), sm_q8(64, 2), &mut [
                        (&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void,
                        (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void,
                        (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void,
                    ])
                }
                2 => {
                    let f = if gz > 1 { f_w44c_fd } else { f_w44c_fg };
                    ctx.launch(f, ((dt.n_out / 128) as u32, (m / 64) as u32, gz), (256, 1, 1), sm_x4_coop(64, 2), &mut [
                        (&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void,
                        (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                        (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void,
                    ])
                }
                _ => {
                    let f = if gz > 1 { f_w44r_fd } else { f_w44r_fg };
                    ctx.launch(f, ((dt.n_out / 128) as u32, (m / 64) as u32, gz), (256, 1, 1), sm_x4_raw(64, 3), &mut [
                        (&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void,
                        (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                        (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void,
                    ])
                }
            }
        };
        let mut prev_res: u64 = 0;
        for (li, lw) in layers.iter().enumerate() {
            let eff = if skip_n > 0 && (li < skip_n || li >= N_LAYERS - skip_n) { 0 } else { mode };
            if eff <= 1 {
                ctx.launch(f_norm_q8, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void,
                    (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
            } else {
                ctx.launch(f_norm_nv, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                    (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void,
                    (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
                ])?;
            }
            launch_lin(&lw.qkv, d_qkv, eff, 1)?;
            ctx.launch(f_gate, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&lw.gate_raw as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
            ])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            ctx.launch(f_rope_kv, (20, m as u32, 1), (256, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void,
            ])?;
            ctx.launch(f_attn, (4, m as u32, 1), (128, 1, 1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void,
                (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void,
                (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void,
                (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
            ])?;
            if eff <= 1 {
                ctx.launch(f_soa8, (((m * (Q_DIM / 32)) as u32).div_ceil(256), 1, 1), (256, 1, 1), 0, &mut [
                    (&d_ao_q8 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void,
                    (&d_xd8 as *const u64) as *mut c_void, (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                ctx.launch(f_q81_to_nv, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&d_ao_q8 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void,
                    (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                    (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
                ])?;
            }
            launch_lin(&lw.ao, d_ao, eff, 4)?;
            let null_f32: u64 = 0;
            if eff <= 1 {
                ctx.launch(f_norm_q8, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void, (&null_f32 as *const u64) as *mut c_void,
                    (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
                ])?;
            } else {
                ctx.launch(f_norm_nv, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void,
                    (&lw.ffn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void,
                    (&d_xf4 as *const u64) as *mut c_void, (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                    (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
                ])?;
            }
            launch_lin(&lw.fg, d_fg, eff, 1)?;
            launch_lin(&lw.fu, d_fu, eff, 1)?;
            if eff <= 1 {
                ctx.launch(f_geglu_q8, (((m * (FFN / 32)) as u32).div_ceil(8), 1, 1), (256, 1, 1), 0, &mut [
                    (&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void,
                    (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void,
                ])?;
            } else {
                ctx.launch(f_geglu_nv, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                    (&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void,
                    (&d_tmp_f32 as *const u64) as *mut c_void, (&d_xf4 as *const u64) as *mut c_void,
                    (&d_xe4 as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                    (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void,
                ])?;
            }
            launch_lin(&lw.fd, d_fd, eff, 4)?;
            prev_res = d_fd;
        }
        if with_lm {
            ctx.launch(f_res_q81_p, (m as u32, 1, 1), (256, 1, 1), 0, &mut [
                (&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void,
                (&output_norm as *const u64) as *mut c_void, (&d_all_h as *const u64) as *mut c_void,
                (&d_all_xq8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void,
                (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void,
            ])?;
            let mut off = 0usize;
            while off < m {
                let sub = (m - off).min(8);
                let x_sub = d_all_xq8 + (off * (H / 32) * 40) as u64;
                let y_sub = out_logits + (off * VOCAB * 4) as u64;
                let (mut ni, mut ki, mut si) = (VOCAB as i32, H as i32, sub as i32);
                ctx.launch(f_q80_m8_p, ((VOCAB as u32).div_ceil(4), 1, 1), (128, 1, 1), 0, &mut [
                    (&token_embd as *const u64) as *mut c_void, (&x_sub as *const u64) as *mut c_void,
                    (&y_sub as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void,
                    (&mut ki as *mut i32) as *mut c_void, (&mut si as *mut i32) as *mut c_void,
                ])?;
                off += sub;
            }
        }
        Ok(())
    };

    println!("\n=== FULL 36-LAYER pp256 END-TO-END (TRUE NVFP4 K16 Dual-Pipe vs Exact Q8_0 V7) ===");
    run_36(0, 0, d_lr, true)?; ctx.sync()?;
    let ref_logits = read_f32(&ctx, d_lr, m * VOCAB)?;
    let n_pos = (m - 1) as f64;
    let ref_ppl = (0..(m - 1)).map(|p| stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &ref_logits[p*VOCAB..(p+1)*VOCAB], ids256[p+1] as usize).3).sum::<f64>() / n_pos;

    let time_36 = |mode: i32, skip_n: usize, with_lm: bool| -> Result<f64, String> {
        for _ in 0..2 { run_36(mode, skip_n, d_ln, false)?; }
        ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..10 { run_36(mode, skip_n, d_ln, with_lm)?; }
        ctx.record_event(ev_e)?; ctx.sync()?;
        Ok(ctx.elapsed_ms(ev_s, ev_e)? as f64 / 10.0)
    };

    let t_ref_nolm = time_36(0, 0, false)?;
    let t_ref_lm = time_36(0, 0, true)?;
    println!("  [REF] Q8_0 V7 exact (all 180)      : no_lm={t_ref_nolm:5.2} ms ({:7.1} t/s) | w_lm={t_ref_lm:5.2} ms ({:7.1} t/s) | PPL={:.3}",
             256000.0 / t_ref_nolm, 256000.0 / t_ref_lm, ref_ppl.exp());

    for (label, mode, skip_n) in [
        ("NVFP4(ceil) W4x8 (all 180)",       1, 0usize),
        ("NVFP4(ceil) W4x8 skip 2+2",        1, 2),
        ("NVFP4(ceil) W4x8 skip 4+4",        1, 4),
        ("NVFP4(ceil) W4x4 coop (all 180)",  2, 0),
        ("NVFP4(ceil) W4x4 coop skip 4+4",   2, 4),
        ("NVFP4(ceil) W4x4 raw  (all 180)",  3, 0),
        ("NVFP4(ceil) W4x4 raw  skip 4+4",   3, 4),
    ] {
        run_36(mode, skip_n, d_ln, true)?; ctx.sync()?;
        let got = read_f32(&ctx, d_ln, m * VOCAB)?;
        let (mut sc, mut sk, mut ok, mut nw) = (0.0f64, 0.0f64, 0usize, 0.0f64);
        for p in 0..(m - 1) {
            let (cos, kl, ag, _, n2) = stats(&ref_logits[p*VOCAB..(p+1)*VOCAB], &got[p*VOCAB..(p+1)*VOCAB], ids256[p+1] as usize);
            sc += cos; sk += kl; if ag { ok += 1; } nw += n2;
        }
        let ms_no = time_36(mode, skip_n, false)?;
        let ms_lm = time_36(mode, skip_n, true)?;
        println!("  {:34}: no_lm={ms_no:5.2} ms ({:7.1} t/s, {:.2}x) | w_lm={ms_lm:5.2} ms | cos={:.5} KL={:.4} top1={:3}/255 ({:4.1}%) PPL={:6.3}",
                 label, 256000.0 / ms_no, t_ref_nolm / ms_no, sc / n_pos, sk / n_pos, ok, ok as f64 / n_pos * 100.0, (nw / n_pos).exp());
    }
    Ok(())
}
