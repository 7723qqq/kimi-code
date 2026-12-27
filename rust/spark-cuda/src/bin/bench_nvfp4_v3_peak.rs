use std::ffi::c_void;
use std::time::Instant;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gguf::GgufFile;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{
    EPS, FFN, H, KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, Q_DIM, SLIDING_WINDOW,
};
use spark_cuda::KERNELS_CU;
use tokenizers::Tokenizer;

const NVFP4_V3_CU: &str = r#"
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
// Probe actual SM89 PRMT behavior on bits 0..15 AND test 4 decode variants!
// =========================================================================
extern "C" __global__ void probe_prmt(uint32_t* out) {
    if (threadIdx.x == 0 && blockIdx.x == 0) {
        // Test whether PTX prmt.b32 (default) ignores bit 3 or does sign-fill
        out[0] = __byte_perm(0x03020100u, 0x0C080604u, 0x3210u);
        out[1] = __byte_perm(0x03020100u, 0x0C080604u, 0xBA98u);
        out[2] = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, 0x3210u);
        out[3] = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, 0xBA98u);
        uint32_t r4, r5;
        asm("prmt.b32 %0, %1, %2, %3;" : "=r"(r4) : "r"(0x03020100u), "r"(0x0C080604u), "r"(0xBA98u));
        asm("prmt.b32 %0, %1, %2, %3;" : "=r"(r5) : "r"(0xFDFEFF00u), "r"(0xF4F8FAFCu), "r"(0xBA98u));
        out[4] = r4; out[5] = r5;
    }
}

__device__ __forceinline__ uint32_t sign80_from_nib4(uint32_t nib) {
    uint32_t t0 = ((nib & 0x0088u) * 0x00000110u) & 0x00008080u;
    uint32_t t1 = ((nib & 0x8800u) * 0x00011000u) & 0x80800000u;
    return t0 | t1;
}
__device__ __forceinline__ uint32_t dec_d0_lop3(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    uint32_t sm  = (s80 - (s80 >> 7)) | s80;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}
// D1: Byte-spaced input (nibbles at [3:0], [11:8], [19:16], [27:24])? No, for packed nib, try xor+add with 0x8 canonicalized!
// D2: Compact 256-entry uint16_t LUT in SMEM (512 bytes)! Only 2 LDS + 1 PRMT!
__device__ __forceinline__ uint32_t dec_d2_lut(uint32_t nib, const uint16_t* smLut) {
    uint32_t lo = smLut[nib & 0xFFu];
    uint32_t hi = smLut[(nib >> 8) & 0xFFu];
    return lo | (hi << 16);
}
// D3: 6-op? Try neg via (~pos + 1) with -0 impossible (0x8 never generated) + sign mask via prmt?
//   Wait: use 2-byte LUT in global/constant? Even simpler:
//   Test D4: NO &0x7777 on __byte_perm + fast sign80 for 2x bytes in 1 step!
__device__ __forceinline__ uint32_t dec_d3_nosel(uint32_t nib) {
    // Only valid if __byte_perm ignores bit 3 (we verify via probe_prmt!)
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, nib);
    uint32_t t0 = ((nib & 0x0088u) * 0x00000110u) & 0x00008080u;
    uint32_t t1 = ((nib & 0x8800u) * 0x00011000u) & 0x80800000u;
    uint32_t s80 = t0 | t1;
    uint32_t sm  = (s80 - (s80 >> 7)) | s80;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}
// D4: CONSTANT-MEMORY 256-entry uint16_t LUT (zero SMEM bank conflicts when broadcast; wait varies per lane)
// D5: 1-op __byte_perm dummy (measures pure MMA+scale ceiling!)
// D6: ZERO-BRANCH sign-split using nibble-interleaved W_qs?
//     Wait: pack byte i = (r0.nib[i]) | (r1.nib[i] << 4) so 4 nibbles of r0 are at bits 3,11,19,27!
//     Then s1 = (w >> 3) & 0x01010101u; sm = s1 * 255u; (only 3 ops for ALL 4 sign masks!)
//     AND combine r0's nibbles with 1 PRMT? No, nibble-gather takes 2 shifts.
//     Wait: test pure ALU D6 = 3-op sign mask from pre-placed s1!
// D7: Test HALF-EXACT E4M3? No, stay 100% EXACT NVFP4! Test prmt+add(sub) WITHOUT second prmt!
//     Actually dec_d2_lut (uint16_t smLut[256]) needs ONLY 2 instructions: 2 ld.shared.u16 + 1 prmt/bfi!
//     Even better: uint16_t smLut[256] duplicated 4x -> 2 KiB SMEM!
__device__ __forceinline__ void decode_u4_to_s8_u4x2(uint4 v, uint4& o0, uint4& o1) {
    o0.x = dec_d0_lop3(v.x & 0xFFFFu); o0.y = dec_d0_lop3(v.x >> 16);
    o0.z = dec_d0_lop3(v.y & 0xFFFFu); o0.w = dec_d0_lop3(v.y >> 16);
    o1.x = dec_d0_lop3(v.z & 0xFFFFu); o1.y = dec_d0_lop3(v.z >> 16);
    o1.z = dec_d0_lop3(v.w & 0xFFFFu); o1.w = dec_d0_lop3(v.w >> 16);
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
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5}, {%6}, {%7,%8,%9,%10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0), "r"(0), "r"(0), "r"(0), "r"(0));
}
__device__ __forceinline__ void mma_k16_s8_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 "
        "{%0,%1,%2,%3}, {%4,%5}, {%6}, {%7,%8,%9,%10};\n"
        : "=r"(d0), "=r"(d1), "=r"(d2), "=r"(d3)
        : "r"(a0), "r"(a1), "r"(b0), "r"(c0), "r"(c1), "r"(c2), "r"(c3));
}
__device__ __forceinline__ void cp_async_16b(void* smem_ptr, const void* gmem_ptr) {
    uint32_t addr = (uint32_t)__cvta_generic_to_shared(smem_ptr);
    asm volatile("cp.async.cg.shared.global [%0], [%1], 16;\n" :: "r"(addr), "l"(gmem_ptr));
}
__device__ __forceinline__ void cp_async_commit() { asm volatile("cp.async.commit_group;\n" ::: "memory"); }
template<int N> __device__ __forceinline__ void cp_async_wait() { asm volatile("cp.async.wait_group %0;\n" :: "n"(N) : "memory"); }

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
// Also pack PRE-DECODED W (just for waterfall ceiling comparison — NOT 4.5 bpw!)
extern "C" __global__ void res_add_rmsnorm_q81_soa(float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M, float eps) {
    int m = blockIdx.x, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31, nb = K >> 5;
    float* xr = x + (size_t)m * K; const float* rr = res ? (res + (size_t)m * K) : nullptr;
    float ss = 0.0f; for (int i = tid; i < K; i += 256) { float v = xr[i] + (rr ? rr[i] : 0.0f); xr[i] = v; ss += v * v; }
    ss = warp_sum(ss); __shared__ float sm[8]; if (lane == 0) sm[wid] = ss; __syncthreads();
    if (wid == 0) { float v = (lane < 8) ? sm[lane] : 0.0f; v = warp_sum(v); if (lane == 0) sm[0] = rsqrtf(v / (float)K + eps); }
    __syncthreads(); float rs = sm[0];
    for (int b = wid; b < nb; b += 8) {
        int col = b * 32 + lane; float val = xr[col] * rs * w[col];
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(val)), 0);
        float d = amax / 127.0f, id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(val * id); if (q > 127) q = 127; if (q < -127) q = -127;
        if (lane == 0) X_d[(size_t)b * M + m] = d;
        uint8_t qb = (uint8_t)(int8_t)q;
        uint32_t pk = __shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                    | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16) | (__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        if ((lane & 3) == 0) ((uint32_t*)X_q + ((size_t)m * nb + b) * 8)[lane >> 2] = pk;
    }
}
extern "C" __global__ void zero_f32_u4(float4* __restrict__ p, int n4) { int i = blockIdx.x * blockDim.x + threadIdx.x; if (i < n4) p[i] = make_float4(0,0,0,0); }

// =========================================================================
// Waterfall & Decode-Primitive Sweep on W4x8 (64x128, BK=128, NT=1, EXACT!)
//   DEC: 0=v1 lop3, 1=LUT256 SMEM (512B), 2=no-decode dummy (ceiling!), 3=LUT256 + MT=8 split
//   FMT: 0=FP32 scale per k16, 1=NO-SCALE (pure MMA+decode ceiling!), 2=FP16-pair scale (half2 fma)
// =========================================================================
template<int BM, int BN, int WN, int WM, int NBUF, int DEC, int FMT, bool SPLIT_K>
__device__ __forceinline__ void wf_w4x8(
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
    uint16_t* smLut = (uint16_t*)(smXd + NBUF * BK_BLKS * BM);
    if constexpr (DEC == 1 || DEC == 3 || DEC == 4) {
        const int8_t e2m1[16] = {0,1,2,3,4,6,8,12, 0,-1,-2,-3,-4,-6,-8,-12};
        uint32_t idx = tid;
        if (idx < 256) {
            uint8_t lo = (uint8_t)e2m1[idx & 15], hi = (uint8_t)e2m1[idx >> 4];
            smLut[idx] = (uint16_t)lo | ((uint16_t)hi << 8);
        }
    }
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
    int iacc[MT][4] = {};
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
            uint32_t al0, al1, ah0, ah1;
            if constexpr (DEC == 0) {
                al0 = dec_d0_lop3(wl & 0xFFFFu); al1 = dec_d0_lop3(wl >> 16);
                ah0 = dec_d0_lop3(wh & 0xFFFFu); ah1 = dec_d0_lop3(wh >> 16);
            } else if constexpr (DEC == 1 || DEC == 3 || DEC == 4) {
                al0 = dec_d2_lut(wl & 0xFFFFu, smLut); al1 = dec_d2_lut(wl >> 16, smLut);
                ah0 = dec_d2_lut(wh & 0xFFFFu, smLut); ah1 = dec_d2_lut(wh >> 16, smLut);
            } else {
                al0 = wl; al1 = wh; ah0 = wh; ah1 = wl;
            }
            if constexpr (FMT == 1) {
                #pragma unroll
                for (int mi = 0; mi < MT; ++mi) {
                    int mr = wy * (MT * 8) + mi * 8 + gid;
                    const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                    mma_k16_s8_acc(iacc[mi][0],iacc[mi][1],iacc[mi][2],iacc[mi][3],al0,al1,rp[x_col(mr,bk*2)*4+t],iacc[mi][0],iacc[mi][1],iacc[mi][2],iacc[mi][3]);
                    mma_k16_s8_acc(iacc[mi][0],iacc[mi][1],iacc[mi][2],iacc[mi][3],ah0,ah1,rp[x_col(mr,bk*2+1)*4+t],iacc[mi][0],iacc[mi][1],iacc[mi][2],iacc[mi][3]);
                }
            } else {
                float w0l, w0h, w1l, w1h;
                e4m3x2_to_f32x2(s0p, w0l, w0h); e4m3x2_to_f32x2(s1p, w1l, w1h);
                if constexpr (DEC == 3 || DEC == 4) {
                    // Low-reg: issue dl, scale into f[MT][4] immediately (or fmaf), then dh!
                    // Actually for DEC==4: issue dl[mi], wait, fmaf(w0l*xd0, dl[mi]) right away with ONLY 1 temp int4?
                    // Compare DEC==3 (4-reg batch of 4 M-tiles) vs DEC==1 (8-reg batch) vs DEC==0!
                    int dl[MT][4];
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mr = wy * (MT * 8) + mi * 8 + gid;
                        const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                        mma_k16_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3],al0,al1,rp[x_col(mr,bk*2)*4+t]);
                    }
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mb = wy * (MT * 8) + mi * 8;
                        float xd0 = smXd[(cur*4+bk)*BM+mb+col0], xd1 = smXd[(cur*4+bk)*BM+mb+col1];
                        acc[mi][0] = fmaf(w0l * xd0, (float)dl[mi][0], acc[mi][0]);
                        acc[mi][1] = fmaf(w0l * xd1, (float)dl[mi][1], acc[mi][1]);
                        acc[mi][2] = fmaf(w1l * xd0, (float)dl[mi][2], acc[mi][2]);
                        acc[mi][3] = fmaf(w1l * xd1, (float)dl[mi][3], acc[mi][3]);
                    }
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mr = wy * (MT * 8) + mi * 8 + gid;
                        const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                        mma_k16_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3],ah0,ah1,rp[x_col(mr,bk*2+1)*4+t]);
                    }
                    #pragma unroll
                    for (int mi = 0; mi < MT; ++mi) {
                        int mb = wy * (MT * 8) + mi * 8;
                        float xd0 = smXd[(cur*4+bk)*BM+mb+col0], xd1 = smXd[(cur*4+bk)*BM+mb+col1];
                        acc[mi][0] = fmaf(w0h * xd0, (float)dl[mi][0], acc[mi][0]);
                        acc[mi][1] = fmaf(w0h * xd1, (float)dl[mi][1], acc[mi][1]);
                        acc[mi][2] = fmaf(w1h * xd0, (float)dl[mi][2], acc[mi][2]);
                        acc[mi][3] = fmaf(w1h * xd1, (float)dl[mi][3], acc[mi][3]);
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
                        acc[mi][0] = fmaf(xd0, fmaf(w0l, (float)dl[mi][0], w0h * (float)dh[mi][0]), acc[mi][0]);
                        acc[mi][1] = fmaf(xd1, fmaf(w0l, (float)dl[mi][1], w0h * (float)dh[mi][1]), acc[mi][1]);
                        acc[mi][2] = fmaf(xd0, fmaf(w1l, (float)dl[mi][2], w1h * (float)dh[mi][2]), acc[mi][2]);
                        acc[mi][3] = fmaf(xd1, fmaf(w1l, (float)dl[mi][3], w1h * (float)dh[mi][3]), acc[mi][3]);
                    }
                }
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
        float v0 = (FMT == 1) ? (float)iacc[mi][0] : acc[mi][0] * ep;
        float v1 = (FMT == 1) ? (float)iacc[mi][1] : acc[mi][1] * ep;
        float v2 = (FMT == 1) ? (float)iacc[mi][2] : acc[mi][2] * ep;
        float v3 = (FMT == 1) ? (float)iacc[mi][3] : acc[mi][3] * ep;
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], v0); atomicAdd(&Y[(size_t)mc0*N+r1], v2);
            atomicAdd(&Y[(size_t)mc1*N+r0], v1); atomicAdd(&Y[(size_t)mc1*N+r1], v3);
        } else {
            Y[(size_t)mc0*N+r0]=v0; Y[(size_t)mc0*N+r1]=v2;
            Y[(size_t)mc1*N+r0]=v1; Y[(size_t)mc1*N+r1]=v3;
        }
    }
}

// Waterfall stages
extern "C" __global__ __launch_bounds__(256, 2) void wf_s0_ceil(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,2,1,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_s1_dec_only(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,0,1,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_s2_lut_only(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,1,1,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_s3_scale_no_dec(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,2,0,false>(a,b,xq,xd,y,N,K,M,gw); }
// Full EXACT kernels!
extern "C" __global__ __launch_bounds__(256, 2) void wf_full_lop3_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,0,0,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_full_lut_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,1,0,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_full_lut_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,3,1,0,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_full_lut_sep_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,3,0,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_full_lut_sep_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,3,3,0,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_full_lut_sep_n3_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,3,3,0,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void wf_full_lut_n2_sk(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<64,128,8,1,2,1,0,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 1) void wf_full_lut_128x128_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<128,128,8,1,2,3,0,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 1) void wf_full_lut_128x128_n3(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<128,128,8,1,3,3,0,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 1) void wf_full_lop3_128x128_n2(const uint4* a, const uint32_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { wf_w4x8<128,128,8,1,2,0,0,false>(a,b,xq,xd,y,N,K,M,gw); }

// 2-row & 4-row ILP M=8 Decode Kernels! (Also test LUT256 SMEM vs LOP3 for M=8!)
template<int RPT, bool USE_LUT>
__device__ __forceinline__ void nvfp4_m8_rpt_impl(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_q8, const float* __restrict__ X_d,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    int r0 = wid * RPT;
    if (r0 >= N) return;
    __shared__ uint16_t smLut[256];
    if constexpr (USE_LUT) {
        const int8_t e2m1[16] = {0,1,2,3,4,6,8,12, 0,-1,-2,-3,-4,-6,-8,-12};
        for (int i = threadIdx.x; i < 256; i += blockDim.x) smLut[i] = (uint16_t)(uint8_t)e2m1[i&15] | ((uint16_t)(uint8_t)e2m1[i>>4] << 8);
        __syncthreads();
    }
    float acc[RPT][8] = {};
    for (int b = lane; b < nb32; b += 32) {
        uint4 x0[8], x1[8]; float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            x0[m] = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 0]);
            x1[m] = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 1]);
            xd[m] = __ldg(&X_d[(size_t)b * M + m]);
        }
        #pragma unroll
        for (int rr = 0; rr < RPT; ++rr) {
            int row = r0 + rr;
            uint4 fv = __ldg(&W_fp4[(size_t)row * nb32 + b]);
            uint16_t ep = __ldg(&W_e4x2[(size_t)row * nb32 + b]);
            uint4 w0, w1;
            if constexpr (USE_LUT) {
                w0.x = dec_d2_lut(fv.x & 0xFFFFu, smLut); w0.y = dec_d2_lut(fv.x >> 16, smLut);
                w0.z = dec_d2_lut(fv.y & 0xFFFFu, smLut); w0.w = dec_d2_lut(fv.y >> 16, smLut);
                w1.x = dec_d2_lut(fv.z & 0xFFFFu, smLut); w1.y = dec_d2_lut(fv.z >> 16, smLut);
                w1.z = dec_d2_lut(fv.w & 0xFFFFu, smLut); w1.w = dec_d2_lut(fv.w >> 16, smLut);
            } else {
                decode_u4_to_s8_u4x2(fv, w0, w1);
            }
            float wl, wh; e4m3x2_to_f32x2(ep, wl, wh);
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
    for (int rr = 0; rr < RPT; ++rr)
        #pragma unroll
        for (int m = 0; m < 8; ++m) { float v = warp_sum(acc[rr][m]); if (lane == 0) Y[(size_t)m * N + r0 + rr] = v * ep; }
}
extern "C" __global__ __launch_bounds__(128) void nv_m8_r2_lop3(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_m8_rpt_impl<2,false>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m8_r2_lut(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_m8_rpt_impl<2,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_lut(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_m8_rpt_impl<4,true>(a,b,xq,xd,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(128) void nv_m8_r4_lop3(const uint4* a, const uint16_t* b, const uint4* xq, const float* xd, float* y, int N, int K, int M, float gw) { nvfp4_m8_rpt_impl<4,false>(a,b,xq,xd,y,N,K,M,gw); }

extern "C" __global__ __launch_bounds__(128) void q80_m8_soa(const uint8_t* __restrict__ W_q80, const uint4* __restrict__ X_q8, const float* __restrict__ X_d, float* __restrict__ Y, int N, int K, int M) {
    int nb32 = K >> 5, wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31; if (wid >= N) return;
    float acc[8] = {};
    for (int b = lane; b < nb32; b += 32) {
        const uint8_t* bp = W_q80 + ((size_t)wid * nb32 + b) * 34; float dw = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        uint32_t ww[8];
        #pragma unroll
        for (int i = 0; i < 8; ++i) { const uint8_t* p = bp + 2 + i*4; ww[i] = (uint32_t)p[0] | ((uint32_t)p[1]<<8) | ((uint32_t)p[2]<<16) | ((uint32_t)p[3]<<24); }
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            uint4 x0 = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 0]), x1 = __ldg(&X_q8[((size_t)m * nb32 + b) * 2 + 1]); int s = 0;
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
extern "C" __global__ void res_add_rmsnorm_q81_soa_opt(float* __restrict__ x, const float* __restrict__ res, const float* __restrict__ w, float* __restrict__ y_f32, uint4* __restrict__ X_q, float* __restrict__ X_d, int K, int M, float eps) {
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
"#;

struct DualTensor {
    q80_raw: u64, nv_fp4_rm: u64, nv_e4_rm: u64, nv_mma_qs: u64, nv_mma_e4: u64, g_w: f32, n_out: usize, k_in: usize,
}
struct Layer {
    attn_norm: u64, qkv: DualTensor, gate_raw: u64, ao: DualTensor, ffn_norm: u64, fg: DualTensor, fu: DualTensor, fd: DualTensor,
    is_sliding: bool, rope_dim: i32, rope_theta: f32, k_cache: u64, v_cache: u64, cache_cap: usize,
}
fn read_f32(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, ptr)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn rel_l2(a: &[f32], b: &[f32]) -> (f64, f32) {
    let (mut num, mut den, mut mx) = (0.0f64, 0.0f64, 0.0f32);
    for i in 0..a.len() { let d = (a[i]-b[i]) as f64; num += d*d; den += (a[i] as f64).powi(2); mx = mx.max((a[i]-b[i]).abs()); }
    (num.sqrt() / den.sqrt().max(1e-30), mx)
}
fn sm_lut(bm: usize, nbuf: usize) -> u32 { (nbuf * bm * 128 + nbuf * 4 * bm * 4 + 512) as u32 }

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-v3")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_rope_kv = ctx.get_fn(m_base, "rope_kv_write_f16")?;
    let f_attn = ctx.get_fn(m_base, "attn_gqa_warp_gated_q8_1")?;
    let m_mod = ctx.compile_module(NVFP4_V3_CU, "nvfp4_v3.cu", &arch)?;

    // 1. Hardware PRMT probe!
    let f_probe = ctx.get_fn(m_mod, "probe_prmt")?;
    let d_pr = ctx.alloc(24)?;
    ctx.launch(f_probe, (1,1,1), (32,1,1), 0, &mut [(&d_pr as *const u64) as *mut c_void])?;
    let mut pb = [0u8; 24]; ctx.dtoh_sync(&mut pb, d_pr)?; ctx.free(d_pr);
    let pw: Vec<u32> = pb.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    println!("PRMT probe: pos(3210)={:08x} pos(BA98)={:08x} neg(3210)={:08x} neg(BA98)={:08x} asm_pos={:08x} asm_neg={:08x}",
             pw[0], pw[1], pw[2], pw[3], pw[4], pw[5]);

    let f_amax = ctx.get_fn(m_mod, "amax_q80")?;
    let f_to_nv_rm = ctx.get_fn(m_mod, "q80_to_nvfp4_rm")?;
    let f_pack_nv = ctx.get_fn(m_mod, "pack_nvfp4_to_mma")?;
    let f_norm_q8 = ctx.get_fn(m_mod, "res_add_rmsnorm_q81_soa")?;
    let f_norm_opt = ctx.get_fn(m_mod, "res_add_rmsnorm_q81_soa_opt")?;
    let f_geglu_q8 = ctx.get_fn(m_mod, "geglu_exact_q81_soa")?;
    let f_soa8 = ctx.get_fn(m_mod, "q81_aos_to_soa")?;
    let f_embd = ctx.get_fn(m_mod, "embd_lookup_q80")?;
    let f_gate = ctx.get_fn(m_mod, "gate_proj_sigmoid_q80")?;
    let f_zero = ctx.get_fn(m_mod, "zero_f32_u4")?;

    let mut gguf = GgufFile::open(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-Q8_0.gguf")?;
    let d_am = ctx.alloc(4)?;
    let mut load_raw = |name: &str| -> Result<(u64, usize, usize), String> {
        let (info, bytes) = gguf.read_tensor_bytes(name)?;
        let ptr = ctx.alloc(bytes.len())?; ctx.htod_async(ptr, &bytes)?; ctx.sync()?;
        Ok((ptr, if info.dims.len() >= 2 { info.dims[1] } else { 1 }, info.dims[0]))
    };
    let (token_embd, _, _) = load_raw("token_embd.weight")?;
    let build_nv = |l: usize, raw: u64, n_out: usize, k_in: usize| -> Result<DualTensor, String> {
        let nb16 = k_in / 16; let n_tiles = n_out / 16; let n_pairs = k_in / 64;
        ctx.zero_async(d_am, 4)?; let (mut ni, mut ki, mut ci) = (n_out as i32, k_in as i32, 1i32);
        ctx.launch(f_amax, (256,1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&d_am as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        let am = read_f32(&ctx, d_am, 1)?[0]; let g_w = if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 };
        let mut nv_fp4_rm = ctx.alloc(n_out * (k_in / 2))?; let mut nv_e4_rm = ctx.alloc(n_out * nb16)?;
        ctx.launch(f_to_nv_rm, (((n_out*nb16) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&raw as *const u64) as *mut c_void, (&nv_fp4_rm as *const u64) as *mut c_void, (&nv_e4_rm as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void, (&mut ci as *mut i32) as *mut c_void])?;
        let nv_mma_qs = ctx.alloc(n_tiles * n_pairs * 32 * 16)?; let nv_mma_e4 = ctx.alloc(n_tiles * n_pairs * 16 * 4)?;
        ctx.launch(f_pack_nv, (((n_tiles*n_pairs*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&nv_fp4_rm as *const u64) as *mut c_void, (&nv_e4_rm as *const u64) as *mut c_void, (&nv_mma_qs as *const u64) as *mut c_void, (&nv_mma_e4 as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void])?;
        ctx.sync()?;
        let q80_keep = if l == 0 { raw } else { ctx.free(raw); 0 };
        if l > 0 { ctx.free(nv_fp4_rm); ctx.free(nv_e4_rm); nv_fp4_rm = 0; nv_e4_rm = 0; }
        Ok(DualTensor { q80_raw: q80_keep, nv_fp4_rm, nv_e4_rm, nv_mma_qs, nv_mma_e4, g_w, n_out, k_in })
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
        layers.push(Layer { attn_norm, qkv: build_nv(l,qp,qn,qk)?, gate_raw, ao: build_nv(l,ap,an,ak)?, ffn_norm,
            fg: build_nv(l,fp,fn_,fk)?, fu: build_nv(l,up,un,uk)?, fd: build_nv(l,dp,dn,dk)?,
            is_sliding, rope_dim: if is_sliding { 256 } else { 64 }, rope_theta: if is_sliding { 10_000.0 } else { 5_000_000.0 }, k_cache, v_cache, cache_cap });
    }
    ctx.free(d_am);
    println!("Loaded 180 pure NVFP4 tensors (2.12 GiB linear) in {:.2}s", t0.elapsed().as_secs_f64());

    let max_m = 1024usize;
    let d_xq8 = ctx.alloc(max_m * FFN)?; let d_xd8 = ctx.alloc(max_m * (FFN / 32) * 4)?;
    let d_out = ctx.alloc(max_m * FFN * 4)?; let d_tmp = ctx.alloc(max_m * FFN * 4)?; let d_ones = ctx.alloc(FFN * 4)?;
    let mut host_x = vec![0f32; max_m * FFN]; let mut seed: u64 = 0x1234_5678_9abc_def0;
    for v in &mut host_x { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); *v = (((seed >> 40) as f32) / 16777216.0 - 0.5) * 0.6; }
    let hb: Vec<u8> = host_x.iter().flat_map(|x| x.to_le_bytes()).collect(); ctx.htod_async(d_tmp, &hb)?;
    let ones: Vec<u8> = vec![1.0f32; FFN].iter().flat_map(|x| x.to_le_bytes()).collect(); ctx.htod_async(d_ones, &ones)?;
    let q_init = |m: usize, k: usize| -> Result<(), String> {
        let (mut ki, mut mi, mut eps) = (k as i32, m as i32, EPS); let z0: u64 = 0;
        ctx.launch(f_norm_q8, (m as u32,1,1), (256,1,1), 0, &mut [(&d_tmp as *const u64) as *mut c_void, (&z0 as *const u64) as *mut c_void, (&d_ones as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
        ctx.sync()
    };

    let t_fg = &layers[0].fg; let t_fd = &layers[0].fd; let t_qkv = &layers[0].qkv; let t_ao = &layers[0].ao;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    let bench = |name: &str, sym: &str, dt: &DualTensor, m: usize, bm: usize, nbuf: usize, gz: u32| -> Result<(CuFunction, f64), String> {
        let f = ctx.get_fn(m_mod, sym)?; let sm = sm_lut(bm, nbuf); ctx.set_max_dynamic_smem(f, sm as i32)?;
        let (r, sp, _) = ctx.func_stats(f)?; let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, m as i32);
        let g = ((dt.n_out / 128) as u32, (m / bm) as u32, gz);
        let mut run1 = || -> Result<(), String> {
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&d_out as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            ctx.launch(f, g, (256,1,1), sm, &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])
        };
        for _ in 0..5 { run1()?; } ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..60 { run1()?; } ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 60.0;
        println!("  {name:30}: {ms:.4} ms | {:5.1} TOPS | r={r:3} sp={sp:3}B sm={:2}K g=({},{},{})", 2.0 * m as f64 * dt.n_out as f64 * dt.k_in as f64 / (ms * 1e9), sm/1024, g.0, g.1, g.2);
        Ok((f, ms))
    };

    q_init(256, H)?;
    println!("\n=== SM89 NVFP4 W4x8 Microarchitecture Waterfall (fg=[10240,2560], M=256) ===");
    let _ = bench("S0: pure k16 MMA (0 dec, 0 sc)", "wf_s0_ceil",         t_fg, 256, 64, 2, 1)?;
    let _ = bench("S1: + LOP3 13-op decode (0 sc)", "wf_s1_dec_only",     t_fg, 256, 64, 2, 1)?;
    let _ = bench("S2: + SMEM LUT256 dec   (0 sc)", "wf_s2_lut_only",     t_fg, 256, 64, 2, 1)?;
    let _ = bench("S3: + FP32 scale       (0 dec)", "wf_s3_scale_no_dec", t_fg, 256, 64, 2, 1)?;

    println!("\n=== Full Exact NVFP4 W4x8 Kernels (fg=[10240,2560], M=256) ===");
    let _ = bench("EXACT lop3 64x128 n2",           "wf_full_lop3_n2",    t_fg, 256, 64, 2, 1)?;
    let ref_y = read_f32(&ctx, d_out, 256 * t_fg.n_out)?;
    let (f_lut_n2, _) = bench("EXACT LUT  64x128 n2",  "wf_full_lut_n2",     t_fg, 256, 64, 2, 1)?;
    let (p1, mx1) = rel_l2(&ref_y, &read_f32(&ctx, d_out, 256 * t_fg.n_out)?);
    let (f_lut_n3, _) = bench("EXACT LUT  64x128 n3",  "wf_full_lut_n3",     t_fg, 256, 64, 3, 1)?;
    let (f_sep_n2, _) = bench("EXACT LUTsep 64x128 n2","wf_full_lut_sep_n2", t_fg, 256, 64, 2, 1)?;
    let (p2, mx2) = rel_l2(&ref_y, &read_f32(&ctx, d_out, 256 * t_fg.n_out)?);
    let (f_sep_n3, _) = bench("EXACT LUTsep 64x128 n3","wf_full_lut_sep_n3", t_fg, 256, 64, 3, 1)?;
    let _ = bench("EXACT LUTsep 128x128 n2",           "wf_full_lut_128x128_n2", t_fg, 256, 128, 2, 1)?;
    let (p3, mx3) = rel_l2(&ref_y, &read_f32(&ctx, d_out, 256 * t_fg.n_out)?);
    let _ = bench("EXACT LUTsep 128x128 n3",           "wf_full_lut_128x128_n3", t_fg, 256, 128, 3, 1)?;
    let _ = bench("EXACT lop3   128x128 n2",           "wf_full_lop3_128x128_n2", t_fg, 256, 128, 2, 1)?;
    println!("  [PARITY] LUT vs LOP3: n2 rel_l2={p1:.2e} max={mx1:.2e} | sep rel_l2={p2:.2e} max={mx2:.2e} | 128x128 rel_l2={p3:.2e} max={mx3:.2e}");

    let (f_lut_n2_sk, _) = bench("EXACT LUT  fd 64x128 n2 sk4",  "wf_full_lut_n2_sk",     t_fd, 256, 64, 2, 4)?;
    let (f_sep_n3_sk, _) = bench("EXACT LUTsep fd 64x128 n3 sk4","wf_full_lut_sep_n3_sk", t_fd, 256, 64, 3, 4)?;
    q_init(256, Q_DIM)?;
    let _ = bench("EXACT LUTsep ao 64x128 n3 sk4","wf_full_lut_sep_n3_sk", t_ao, 256, 64, 3, 4)?;
    let _ = bench("EXACT LUT  ao 64x128 n2 sk4",  "wf_full_lut_n2_sk",     t_ao, 256, 64, 2, 4)?;

    println!("\n=== Peak Scaling M=512 / M=1024 (fg=[10240,2560]) ===");
    for m_sz in [512usize, 1024] {
        q_init(m_sz, H)?;
        let _ = bench(&format!("LUT    64x128 n2 (M={m_sz})"),     "wf_full_lut_n2",         t_fg, m_sz, 64,  2, 1)?;
        let _ = bench(&format!("LUTsep 64x128 n3 (M={m_sz})"),     "wf_full_lut_sep_n3",     t_fg, m_sz, 64,  3, 1)?;
        let _ = bench(&format!("LUTsep 128x128 n2 (M={m_sz})"),    "wf_full_lut_128x128_n2", t_fg, m_sz, 128, 2, 1)?;
        let _ = bench(&format!("lop3   128x128 n2 (M={m_sz})"),    "wf_full_lop3_128x128_n2",t_fg, m_sz, 128, 2, 1)?;
    }

    // M=8 Decode Bandwidth Sweep (2-row & 4-row ILP, LUT vs LOP3!)
    println!("\n=== M=8 Decode Sweep (4.5 bpw NVFP4 vs 8.5 bpw Q8_0) ===");
    q_init(8, H)?;
    let f_q8_m8 = ctx.get_fn(m_mod, "q80_m8_soa")?;
    let f_r2_lo = ctx.get_fn(m_mod, "nv_m8_r2_lop3")?;
    let f_r2_lu = ctx.get_fn(m_mod, "nv_m8_r2_lut")?;
    let f_r4_lu = ctx.get_fn(m_mod, "nv_m8_r4_lut")?;
    let f_r4_lo = ctx.get_fn(m_mod, "nv_m8_r4_lop3")?;
    for (lbl, dt) in [("fg [10240,2560]", t_fg), ("qkv [6144,2560]", t_qkv)] {
        let (mut ni, mut ki, mut mi) = (dt.n_out as i32, dt.k_in as i32, 8i32);
        let b_nv = (dt.n_out * (dt.k_in / 2) + dt.n_out * (dt.k_in / 16)) as f64;
        let b_q8 = (dt.n_out * (dt.k_in / 32) * 34) as f64;
        let mut tm = |f: CuFunction, rows_per_cta: u32, is_q8: bool| -> Result<f64, String> {
            let g = ((dt.n_out as u32).div_ceil(rows_per_cta), 1, 1);
            for _ in 0..10 {
                if is_q8 { ctx.launch(f, g, (128,1,1), 0, &mut [(&dt.q80_raw as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                else { ctx.launch(f, g, (128,1,1), 0, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?; }
            }
            ctx.sync()?; ctx.record_event(ev_s)?;
            for _ in 0..120 {
                if is_q8 { ctx.launch(f, g, (128,1,1), 0, &mut [(&dt.q80_raw as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void])?; }
                else { ctx.launch(f, g, (128,1,1), 0, &mut [(&dt.nv_fp4_rm as *const u64) as *mut c_void, (&dt.nv_e4_rm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&d_out as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])?; }
            }
            ctx.record_event(ev_e)?; ctx.sync()?;
            Ok(ctx.elapsed_ms(ev_s, ev_e)? as f64 / 120.0)
        };
        let tq = tm(f_q8_m8, 4, true)?;
        let t2l = tm(f_r2_lo, 8, false)?; let t2u = tm(f_r2_lu, 8, false)?;
        let t4u = tm(f_r4_lu, 16, false)?; let t4l = tm(f_r4_lo, 16, false)?;
        println!("  {lbl}: Q8_0={tq:.4}ms ({:.1}GB/s) | r2_lop3={t2l:.4}ms ({:.1}GB/s, {:.2}x) | r2_lut={t2u:.4}ms ({:.1}GB/s, {:.2}x) | r4_lut={t4u:.4}ms ({:.1}GB/s, {:.2}x) | r4_lop3={t4l:.4}ms ({:.1}GB/s, {:.2}x)",
                 b_q8/(tq*1e6), b_nv/(t2l*1e6), tq/t2l, b_nv/(t2u*1e6), tq/t2u, b_nv/(t4u*1e6), tq/t4u, b_nv/(t4l*1e6), tq/t4l);
    }

    // 36-Layer pp256 with winning LUTsep / LUT kernels!
    let m = 256usize;
    let d_ids = ctx.alloc(m * 4)?; let d_pos = ctx.alloc(4)?;
    let d_x = ctx.alloc(m * H * 4)?; let d_norm = ctx.alloc(m * H * 4)?;
    let d_qkv = ctx.alloc(m * QKV_DIM * 4)?; let d_gate = ctx.alloc(m * N_HEADS * 4)?;
    let d_ao_q8 = ctx.alloc(m * (Q_DIM / 32) * 40)?; let d_ao = ctx.alloc(m * H * 4)?;
    let d_fg = ctx.alloc(m * FFN * 4)?; let d_fu = ctx.alloc(m * FFN * 4)?; let d_fd = ctx.alloc(m * H * 4)?;
    let tokenizer = Tokenizer::from_file(r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF\tokenizer.json").map_err(|e| e.to_string())?;
    let enc = tokenizer.encode("In Ada Lovelace SM89, benchmark true NVFP4 K16 dual-pipe with SMEM LUT256.", true).map_err(|e| e.to_string())?;
    let mut ids256: Vec<i32> = enc.get_ids().iter().map(|&x| x as i32).collect();
    while ids256.len() < 256 { let e = ids256.clone(); ids256.extend(e); } ids256.truncate(256);
    let id_bytes: Vec<u8> = ids256.iter().flat_map(|x| x.to_le_bytes()).collect();
    let _ = (f_lut_n2, f_lut_n3, f_sep_n2, f_sep_n3, f_lut_n2_sk, f_sep_n3_sk);

    let run_36 = |f_nosk: CuFunction, nb_no: usize, f_sk: CuFunction, nb_sk: usize| -> Result<(), String> {
        for lw in &layers { ctx.zero_async(lw.k_cache, lw.cache_cap * KV_DIM * 2)?; ctx.zero_async(lw.v_cache, lw.cache_cap * KV_DIM * 2)?; }
        ctx.zero_async(d_pos, 4)?; ctx.htod_async(d_ids, &id_bytes)?;
        let (mut h_i, mut ffn_i, mut qdim_i, mut nh_i, mut m_i, mut eps, mut win_i) = (H as i32, FFN as i32, Q_DIM as i32, N_HEADS as i32, m as i32, EPS, SLIDING_WINDOW as i32);
        ctx.launch(f_embd, ((H as u32).div_ceil(256), m as u32, 1), (256,1,1), 0, &mut [(&token_embd as *const u64) as *mut c_void, (&d_ids as *const u64) as *mut c_void, (&d_x as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
        let launch_lin = |dt: &DualTensor, dy: u64, gz: u32| -> Result<(), String> {
            let (mut ni, mut ki, mut ml) = (dt.n_out as i32, dt.k_in as i32, m as i32);
            if gz > 1 { let mut n4 = ((m * dt.n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&dy as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
            let (f, nb) = if gz > 1 { (f_sk, nb_sk) } else { (f_nosk, nb_no) };
            ctx.launch(f, ((dt.n_out/128) as u32, (m/64) as u32, gz), (256,1,1), sm_lut(64, nb), &mut [(&dt.nv_mma_qs as *const u64) as *mut c_void, (&dt.nv_mma_e4 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&dy as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut ml as *mut i32) as *mut c_void, (&dt.g_w as *const f32) as *mut c_void])
        };
        let mut prev_res: u64 = 0; let null_f32: u64 = 0;
        for lw in &layers {
            ctx.launch(f_norm_opt, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&prev_res as *const u64) as *mut c_void, (&lw.attn_norm as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            launch_lin(&lw.qkv, d_qkv, 1)?;
            ctx.launch(f_gate, (4, m as u32, 1), (128,1,1), 0, &mut [(&lw.gate_raw as *const u64) as *mut c_void, (&d_norm as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut nh_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            let (mut cap_i, mut sl_i, mut rdim_i, mut rtheta) = (lw.cache_cap as i32, if lw.is_sliding { 1i32 } else { 0i32 }, lw.rope_dim, lw.rope_theta);
            ctx.launch(f_rope_kv, (20, m as u32, 1), (256,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut rdim_i as *mut i32) as *mut c_void, (&mut rtheta as *mut f32) as *mut c_void])?;
            ctx.launch(f_attn, (4, m as u32, 1), (128,1,1), 0, &mut [(&d_qkv as *const u64) as *mut c_void, (&lw.k_cache as *const u64) as *mut c_void, (&lw.v_cache as *const u64) as *mut c_void, (&d_gate as *const u64) as *mut c_void, (&d_ao_q8 as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut cap_i as *mut i32) as *mut c_void, (&mut sl_i as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void])?;
            ctx.launch(f_soa8, (((m*(Q_DIM/32)) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&d_ao_q8 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut qdim_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            launch_lin(&lw.ao, d_ao, 4)?;
            ctx.launch(f_norm_opt, (m as u32,1,1), (256,1,1), 0, &mut [(&d_x as *const u64) as *mut c_void, (&d_ao as *const u64) as *mut c_void, (&lw.ffn_norm as *const u64) as *mut c_void, (&null_f32 as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut h_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void, (&mut eps as *mut f32) as *mut c_void])?;
            launch_lin(&lw.fg, d_fg, 1)?;
            launch_lin(&lw.fu, d_fu, 1)?;
            ctx.launch(f_geglu_q8, (((m*(FFN/32)) as u32).div_ceil(8),1,1), (256,1,1), 0, &mut [(&d_fg as *const u64) as *mut c_void, (&d_fu as *const u64) as *mut c_void, (&d_xq8 as *const u64) as *mut c_void, (&d_xd8 as *const u64) as *mut c_void, (&mut ffn_i as *mut i32) as *mut c_void, (&mut m_i as *mut i32) as *mut c_void])?;
            launch_lin(&lw.fd, d_fd, 4)?;
            prev_res = d_fd;
        }
        Ok(())
    };
    println!("\n=== FULL 36-LAYER pp256 (excl. lm_head): Pure NVFP4 (2.12 GiB linear) ===");
    for (lbl, f0, n0, f1, n1) in [
        ("LUT    64x128 n2 / n2_sk4", f_lut_n2, 2usize, f_lut_n2_sk, 2usize),
        ("LUTsep 64x128 n3 / n3_sk4", f_sep_n3, 3usize, f_sep_n3_sk, 3usize),
    ] {
        for _ in 0..3 { run_36(f0, n0, f1, n1)?; } ctx.sync()?; ctx.record_event(ev_s)?;
        for _ in 0..15 { run_36(f0, n0, f1, n1)?; } ctx.record_event(ev_e)?; ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 15.0;
        println!("  {lbl:30}: {ms:5.2} ms | {:7.1} t/s", 256000.0 / ms);
    }
    Ok(())
}
