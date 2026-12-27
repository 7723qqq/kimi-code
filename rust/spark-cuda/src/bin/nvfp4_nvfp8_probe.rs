use std::ffi::c_void;

use half::f16;
use spark_cuda::KERNELS_CU;
use spark_cuda::cuda::CudaContext;
use spark_cuda::model::{NvMode, SparkTargetEngine};
use spark_cuda::safetensors::{SafetensorDtype, SafetensorsStore};
use tokenizers::Tokenizer;

const GPU_SRC: &str = r#"
__device__ __forceinline__ uint32_t nvfp8_fp4x4_to_e4m3x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3C383000u, 0x4C484440u, sel);
    uint32_t sign80 = ((nib & 0x0008u) ? 0x00000080u : 0u)
                    | ((nib & 0x0080u) ? 0x00008000u : 0u)
                    | ((nib & 0x0800u) ? 0x00800000u : 0u)
                    | ((nib & 0x8000u) ? 0x80000000u : 0u);
    return mag ^ sign80;
}
extern "C" __global__ __launch_bounds__(256) void nvfp4_amax_f32(
    const float* __restrict__ X, float* __restrict__ out, int n)
{
    float am = 0.0f;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += gridDim.x * blockDim.x) {
        am = fmaxf(am, fabsf(__ldg(&X[i])));
    }
    for (int d = 16; d >= 1; d >>= 1) am = fmaxf(am, __shfl_xor_sync(0xffffffffu, am, d));
    __shared__ float sm[8];
    int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        for (int d = 4; d >= 1; d >>= 1) v = fmaxf(v, __shfl_xor_sync(0xffffffffu, v, d));
        if (lane == 0) atomicMax((int*)out, __float_as_int(v));
    }
}
extern "C" __global__ __launch_bounds__(256) void nvfp4_quant_rows(
    const float* __restrict__ X, unsigned char* __restrict__ X4,
    unsigned char* __restrict__ Xs, float* __restrict__ X_gs,
    const float* __restrict__ amax_ptr, int rows, int K, int per_row)
{
    int row = blockIdx.x;
    if (row >= rows) return;
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    int nb = K >> 4;
    const float* xp = X + (size_t)row * K;
    extern __shared__ float sx[];
    for (int i = tid; i < K; i += blockDim.x) sx[i] = __ldg(&xp[i]);
    __syncthreads();
    __shared__ float sm[8];
    float am = 0.0f;
    if (per_row) {
        for (int i = tid; i < K; i += blockDim.x) am = fmaxf(am, fabsf(sx[i]));
        for (int d = 16; d >= 1; d >>= 1) am = fmaxf(am, __shfl_xor_sync(0xffffffffu, am, d));
        if (lane == 0) sm[wid] = am;
        __syncthreads();
        if (wid == 0) {
            float v = (lane < 8) ? sm[lane] : 0.0f;
            for (int d = 4; d >= 1; d >>= 1) v = fmaxf(v, __shfl_xor_sync(0xffffffffu, v, d));
            if (lane == 0) sm[0] = v;
        }
        __syncthreads();
        am = sm[0];
    } else {
        am = __ldg(amax_ptr);
    }
    float g = (am > 0.0f) ? am / (6.0f * 448.0f) : 1.0f;
    if (tid == 0 && (per_row || row == 0)) X_gs[row] = g;
    float inv_g = 1.0f / g;
    for (int b = tid; b < nb; b += blockDim.x) {
        const float* bp = sx + (size_t)b * 16;
        float v[16]; float bam = 0.0f;
        #pragma unroll
        for (int j = 0; j < 16; ++j) { v[j] = bp[j]; bam = fmaxf(bam, fabsf(v[j])); }
        unsigned code = nv_f32_to_e4m3((bam / 6.0f) * inv_g);
        float sc = nv_e4m3_to_f32(code) * g;
        float inv_sc = (sc > 0.0f) ? 1.0f / sc : 0.0f;
        unsigned char* dst = X4 + (size_t)row * (K / 2) + (size_t)b * 8;
        #pragma unroll
        for (int j = 0; j < 16; j += 2) {
            unsigned q0 = (unsigned)nv_f32_to_e2m1_nib(v[j], inv_sc);
            unsigned q1 = (unsigned)nv_f32_to_e2m1_nib(v[j + 1], inv_sc);
            dst[j / 2] = (unsigned char)(q0 | (q1 << 4));
        }
        Xs[(size_t)row * nb + b] = (unsigned char)code;
    }
}
__device__ __forceinline__ void nvfp8_mma(float &d0, float &d1, float &d2, float &d3,
    unsigned a0, unsigned a1, unsigned b0) {
    unsigned z = 0u;
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 "
        "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%0,%1,%2,%3};\n"
        : "+f"(d0), "+f"(d1), "+f"(d2), "+f"(d3)
        : "r"(a0), "r"(a1), "r"(z), "r"(z), "r"(b0), "r"(z));
}
__device__ __forceinline__ void nvfp8_mma_full(float &d0, float &d1, float &d2, float &d3,
    unsigned a0, unsigned a1, unsigned a2, unsigned a3, unsigned b0, unsigned b1) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 "
        "{%0,%1,%2,%3}, {%4,%5,%6,%7}, {%8,%9}, {%0,%1,%2,%3};\n"
        : "+f"(d0), "+f"(d1), "+f"(d2), "+f"(d3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1));
}
__device__ __forceinline__ float nvfp8_e2m1f(unsigned code) {
    unsigned mag = code & 7u;
    float v = 0.0f;
    if (mag == 1u) v = 0.5f;
    else if (mag > 1u) {
        unsigned e = mag >> 1, m = mag & 1u;
        v = __uint_as_float(((e + 126u) << 23) | (m << 22));
    }
    return (code & 8u) ? -v : v;
}
__device__ __forceinline__ uint32_t nvfp8_f32x4_to_e4m3x4(float a, float b, float c, float d) {
    unsigned short lo, hi;
    asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(lo) : "f"(b), "f"(a));
    asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(hi) : "f"(d), "f"(c));
    return (uint32_t)lo | ((uint32_t)hi << 16);
}
__device__ __forceinline__ uint32_t nvfp8_w4x4_to_fp8x4_i(uint32_t nib4, unsigned sc) {
    uint32_t mag = __byte_perm(0x3C383000u, 0x4C484440u, nib4 & 0x7777u);
    uint32_t sign80 = ((nib4 & 0x0008u) ? 0x00000080u : 0u)
                    | ((nib4 & 0x0080u) ? 0x00008000u : 0u)
                    | ((nib4 & 0x0800u) ? 0x00800000u : 0u)
                    | ((nib4 & 0x8000u) ? 0x80000000u : 0u);
    uint32_t out = 0u;
    #pragma unroll
    for (int j = 0; j < 4; ++j) {
        unsigned e = (mag >> (8 * j)) & 0xFFu;
        int v = (int)sc + (int)e - 0x4C;
        unsigned c = (e == 0u || v <= 0) ? 0u : (v > 0x7E ? 0x7Eu : (unsigned)v);
        unsigned sgn = (sign80 >> (8 * j)) & 0x80u;
        out |= (c ? (c | sgn) : 0u) << (8 * j);
    }
    return out;
}
extern "C" __global__ __launch_bounds__(256) void nvfp4_quant_rows_fp8(
    const float* __restrict__ X, unsigned char* __restrict__ X8,
    float* __restrict__ X_gs, int rows, int K)
{
    int row = blockIdx.x;
    if (row >= rows) return;
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const float* xp = X + (size_t)row * K;
    extern __shared__ float sx[];
    for (int i = tid; i < K; i += blockDim.x) sx[i] = __ldg(&xp[i]);
    __syncthreads();
    __shared__ float sm[8];
    float am = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) am = fmaxf(am, fabsf(sx[i]));
    for (int d = 16; d >= 1; d >>= 1) am = fmaxf(am, __shfl_xor_sync(0xffffffffu, am, d));
    if (lane == 0) sm[wid] = am;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? sm[lane] : 0.0f;
        for (int d = 4; d >= 1; d >>= 1) v = fmaxf(v, __shfl_xor_sync(0xffffffffu, v, d));
        if (lane == 0) sm[0] = v;
    }
    __syncthreads();
    float g = (sm[0] > 0.0f) ? sm[0] / 448.0f : 1.0f;
    if (tid == 0) X_gs[row] = g;
    float inv = 1.0f / g;
    for (int i = tid * 2; i < K; i += blockDim.x * 2) {
        float x0 = sx[i] * inv, x1 = sx[i + 1] * inv;
        unsigned short p;
        asm("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(p) : "f"(x1), "f"(x0));
        *(unsigned short*)(X8 + (size_t)row * K + i) = p;
    }
}
extern "C" __global__ __launch_bounds__(256) void nvfp4_w4a8_fp8_gemm(
    const unsigned char* __restrict__ W4, const unsigned char* __restrict__ Ws,
    const unsigned char* __restrict__ X8, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, float g_w)
{
    int tile = blockIdx.x;
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    int gid = lane >> 2, t = lane & 3;
    int nb32 = K >> 5;
    int per = (nb32 + 7) >> 3;
    int b0 = wid * per, b1 = b0 + per; if (b1 > nb32) b1 = nb32;
    int row0 = tile * 16 + gid, row1 = row0 + 8;
    int c0 = t * 2, c1 = c0 + 1;
    float acc0 = 0.f, acc1 = 0.f, acc2 = 0.f, acc3 = 0.f;
    const unsigned char* wrow0 = W4 + (size_t)row0 * (K / 2);
    const unsigned char* wrow1 = W4 + (size_t)row1 * (K / 2);
    const unsigned char* wsr0 = Ws + (size_t)row0 * (K / 16);
    const unsigned char* wsr1 = Ws + (size_t)row1 * (K / 16);
    const unsigned char* xrow = X8 + (size_t)gid * K;
    for (int b = b0; b < b1; ++b) {
        int klo = b * 32 + t * 4, khi = klo + 16;
        unsigned n0lo = *(const unsigned short*)(wrow0 + (klo >> 1));
        unsigned n1lo = *(const unsigned short*)(wrow1 + (klo >> 1));
        unsigned n0hi = *(const unsigned short*)(wrow0 + (klo >> 1) + 8);
        unsigned n1hi = *(const unsigned short*)(wrow1 + (klo >> 1) + 8);
        int b16lo = b * 2, b16hi = b16lo + 1;
        unsigned s0lo = wsr0[b16lo];
        unsigned s1lo = wsr1[b16lo];
        unsigned s0hi = wsr0[b16hi];
        unsigned s1hi = wsr1[b16hi];
        unsigned a0 = nvfp8_w4x4_to_fp8x4_i(n0lo, s0lo);
        unsigned a1 = nvfp8_w4x4_to_fp8x4_i(n1lo, s1lo);
        unsigned a2 = nvfp8_w4x4_to_fp8x4_i(n0hi, s0hi);
        unsigned a3 = nvfp8_w4x4_to_fp8x4_i(n1hi, s1hi);
        unsigned bv0 = *(const unsigned*)(xrow + klo);
        unsigned bv1 = *(const unsigned*)(xrow + khi);
        float d0 = 0.f, d1 = 0.f, d2 = 0.f, d3 = 0.f;
        nvfp8_mma_full(d0, d1, d2, d3, a0, a1, a2, a3, bv0, bv1);
        acc0 += d0; acc1 += d1; acc2 += d2; acc3 += d3;
    }
    __shared__ float sm[8][32][4];
    sm[wid][lane][0] = acc0; sm[wid][lane][1] = acc1;
    sm[wid][lane][2] = acc2; sm[wid][lane][3] = acc3;
    __syncthreads();
    if (wid == 0) {
        for (int w = 1; w < 8; ++w) {
            acc0 += sm[w][lane][0]; acc1 += sm[w][lane][1];
            acc2 += sm[w][lane][2]; acc3 += sm[w][lane][3];
        }
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        float f0 = 6.0f * g_w * __ldg(&X_gs[c0]);
        float f1 = 6.0f * g_w * __ldg(&X_gs[c1]);
        Y[(size_t)c0 * N + r0] = acc0 * f0;
        Y[(size_t)c0 * N + r1] = acc2 * f0;
        Y[(size_t)c1 * N + r0] = acc1 * f1;
        Y[(size_t)c1 * N + r1] = acc3 * f1;
    }
}
extern "C" __global__ __launch_bounds__(256) void nvfp4_packed_fp8_gemm(
    const unsigned char* __restrict__ W4, const unsigned char* __restrict__ Ws,
    const unsigned char* __restrict__ X4, const unsigned char* __restrict__ Xs,
    const float* __restrict__ X_gs, float* __restrict__ Y,
    int N, int K, float g_w)
{
    int tile = blockIdx.x;
    int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    int gid = lane >> 2, t = lane & 3;
    int nb = K >> 4;
    int per = (nb + 7) >> 3;
    int b0 = wid * per, b1 = b0 + per; if (b1 > nb) b1 = nb;
    int row0 = tile * 16 + gid, row1 = row0 + 8;
    int c0 = t * 2, c1 = c0 + 1;
    float acc0 = 0.f, acc1 = 0.f, acc2 = 0.f, acc3 = 0.f;
    const unsigned char* wrow0 = W4 + (size_t)row0 * (K / 2);
    const unsigned char* wrow1 = W4 + (size_t)row1 * (K / 2);
    const unsigned char* xrow = X4 + (size_t)gid * (K / 2);
    const unsigned* ws0 = (const unsigned*)(Ws + (size_t)row0 * nb);
    const unsigned* ws1 = (const unsigned*)(Ws + (size_t)row1 * nb);
    const unsigned* xs0 = (const unsigned*)(Xs + (size_t)c0 * nb);
    const unsigned* xs1 = (const unsigned*)(Xs + (size_t)c1 * nb);
    int b = b0;
    while (b < b1) {
        if (((b & 3) == 0) && b + 4 <= b1) {
            unsigned sw0 = __ldg(&ws0[b >> 2]);
            unsigned sw1 = __ldg(&ws1[b >> 2]);
            unsigned sx0 = __ldg(&xs0[b >> 2]);
            unsigned sx1 = __ldg(&xs1[b >> 2]);
            #pragma unroll
            for (int g = 0; g < 4; ++g) {
                int bb = b + g;
                unsigned short p0 = __ldg((const unsigned short*)(wrow0 + (size_t)bb * 8 + t * 2));
                unsigned short p1 = __ldg((const unsigned short*)(wrow1 + (size_t)bb * 8 + t * 2));
                unsigned short px = __ldg((const unsigned short*)(xrow + (size_t)bb * 8 + t * 2));
                unsigned a0 = nvfp8_fp4x4_to_e4m3x4(p0);
                unsigned a1 = nvfp8_fp4x4_to_e4m3x4(p1);
                unsigned bm = nvfp8_fp4x4_to_e4m3x4(px);
                float d0 = 0.f, d1 = 0.f, d2 = 0.f, d3 = 0.f;
                nvfp8_mma(d0, d1, d2, d3, a0, a1, bm);
                float w0 = nv_e4m3_to_f32((sw0 >> (g * 8)) & 255u);
                float w1 = nv_e4m3_to_f32((sw1 >> (g * 8)) & 255u);
                float x0 = nv_e4m3_to_f32((sx0 >> (g * 8)) & 255u);
                float x1 = nv_e4m3_to_f32((sx1 >> (g * 8)) & 255u);
                acc0 = fmaf(w0 * x0, d0, acc0);
                acc1 = fmaf(w0 * x1, d1, acc1);
                acc2 = fmaf(w1 * x0, d2, acc2);
                acc3 = fmaf(w1 * x1, d3, acc3);
            }
            b += 4;
        } else {
            unsigned short p0 = __ldg((const unsigned short*)(wrow0 + (size_t)b * 8 + t * 2));
            unsigned short p1 = __ldg((const unsigned short*)(wrow1 + (size_t)b * 8 + t * 2));
            unsigned short px = __ldg((const unsigned short*)(xrow + (size_t)b * 8 + t * 2));
            float d0 = 0.f, d1 = 0.f, d2 = 0.f, d3 = 0.f;
            nvfp8_mma(d0, d1, d2, d3,
                      nvfp8_fp4x4_to_e4m3x4(p0), nvfp8_fp4x4_to_e4m3x4(p1),
                      nvfp8_fp4x4_to_e4m3x4(px));
            float w0 = nv_e4m3_to_f32(Ws[(size_t)row0 * nb + b]);
            float w1 = nv_e4m3_to_f32(Ws[(size_t)row1 * nb + b]);
            float x0 = nv_e4m3_to_f32(Xs[(size_t)c0 * nb + b]);
            float x1 = nv_e4m3_to_f32(Xs[(size_t)c1 * nb + b]);
            acc0 = fmaf(w0 * x0, d0, acc0);
            acc1 = fmaf(w0 * x1, d1, acc1);
            acc2 = fmaf(w1 * x0, d2, acc2);
            acc3 = fmaf(w1 * x1, d3, acc3);
            b += 1;
        }
    }
    __shared__ float sm[8][32][4];
    sm[wid][lane][0] = acc0; sm[wid][lane][1] = acc1;
    sm[wid][lane][2] = acc2; sm[wid][lane][3] = acc3;
    __syncthreads();
    if (wid == 0) {
        for (int w = 1; w < 8; ++w) {
            acc0 += sm[w][lane][0]; acc1 += sm[w][lane][1];
            acc2 += sm[w][lane][2]; acc3 += sm[w][lane][3];
        }
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        float sc0 = g_w * __ldg(&X_gs[c0]);
        float sc1 = g_w * __ldg(&X_gs[c1]);
        Y[(size_t)c0 * N + r0] = acc0 * sc0;
        Y[(size_t)c0 * N + r1] = acc2 * sc0;
        Y[(size_t)c1 * N + r0] = acc1 * sc1;
        Y[(size_t)c1 * N + r1] = acc3 * sc1;
    }
}
"#;

fn e4_table() -> [f64; 128] {
    let mut t = [0.0f64; 128];
    for code in 0..0x7f {
        let e = (code >> 3) & 0xf;
        let m = code & 7;
        t[code] = if e == 0 { (m as f64 / 8.0) * 2f64.powi(-6) } else { (1.0 + m as f64 / 8.0) * 2f64.powi(e as i32 - 7) };
    }
    t
}
fn e4_encode(x: f64, tab: &[f64; 128]) -> u8 {
    let x = x.clamp(0.0, 448.0);
    let mut best = 0usize; let mut bd = f64::INFINITY;
    for code in 0..0x7f {
        let d = (x - tab[code]).abs();
        if d < bd - 1e-18 || ((d - bd).abs() <= 1e-18 && (code & 1) == 0) { bd = d; best = code; }
    }
    best as u8
}
fn e2m1_lut(nib: u8) -> f64 {
    const LUT: [f64; 8] = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
    let m = LUT[(nib & 7) as usize]; if nib & 8 != 0 { -m } else { m }
}
fn e2m1_encode(x: f64, inv: f64) -> u8 {
    let a = (x * inv).abs(); let mut mag = 0u8;
    if a > 0.25 { mag += 1; } if a >= 0.75 { mag += 1; } if a > 1.25 { mag += 1; }
    if a >= 1.75 { mag += 1; } if a > 2.5 { mag += 1; } if a >= 3.5 { mag += 1; } if a > 5.0 { mag += 1; }
    mag | if x < 0.0 && mag != 0 { 8 } else { 0 }
}
struct Quant { nib: Vec<u8>, e4: Vec<u8>, dec_full: Vec<f64> }
fn quant(x: &[f64], rows: usize, cols: usize, per_row: bool) -> Quant {
    let tab = e4_table(); let blocks = cols / 16;
    let mut nib = vec![0u8; rows * cols]; let mut e4 = vec![0u8; rows * blocks];
    let mut dec_full = vec![0.0f64; rows * cols];
    let amax = x.iter().fold(0.0f64, |m, &v| m.max(v.abs()));
    let gg = if amax > 0.0 { amax / (6.0 * 448.0) } else { 1.0 };
    for r in 0..rows {
        let row = &x[r * cols..(r + 1) * cols];
        let g = if per_row {
            let am = row.iter().fold(0.0f64, |m, &v| m.max(v.abs()));
            if am > 0.0 { am / (6.0 * 448.0) } else { 1.0 }
        } else { gg };
        for b in 0..blocks {
            let base = b * 16; let mut am = 0.0f64;
            for j in 0..16 { am = am.max(row[base + j].abs()); }
            let code = if am > 0.0 { e4_encode((am / 6.0) / g, &tab) } else { 0 };
            e4[r * blocks + b] = code;
            let sc = tab[code as usize] * g;
            let inv = if sc > 0.0 { 1.0 / sc } else { 0.0 };
            for j in 0..16 {
                let q = e2m1_encode(row[base + j], inv);
                nib[r * cols + base + j] = q;
                dec_full[r * cols + base + j] = e2m1_lut(q) * sc;
            }
        }
    }
    Quant { nib, e4, dec_full }
}
fn ref_linear(x: &[f64], m: usize, k: usize, w: &[f64], n: usize) -> Vec<f64> {
    let mut y = vec![0.0f64; m * n];
    for r in 0..m { for o in 0..n {
        let mut acc = 0.0f64;
        for kk in 0..k { acc += x[r * k + kk] * w[o * k + kk]; }
        y[r * n + o] = acc;
    }}
    y
}
fn err_stats(name: &str, a: &[f32], b: &[f64]) {
    let mut max_abs = 0.0f64; let mut sum = 0.0; let mut dot = 0.0; let mut na = 0.0; let mut nb = 0.0;
    for i in 0..a.len() {
        let x = a[i] as f64; let y = b[i]; let e = (x - y).abs();
        max_abs = max_abs.max(e); sum += e; dot += x * y; na += x * x; nb += y * y;
    }
    let rms = (nb / b.len() as f64).sqrt();
    println!("{name}: max_abs={max_abs:.3e} mean_abs={:.3e} max_over_rms={:.3e} cos={:.8}",
        sum / a.len() as f64, if rms > 0.0 { max_abs / rms } else { 0.0 },
        dot / (na.sqrt() * nb.sqrt() + 1e-30));
}
fn bytes_f32(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn decode_packed_nvfp4(packed: &[u8], scales: &[u8], gs: &[f64], rows: usize, cols: usize) -> Vec<f64> {
    let tab = e4_table();
    let nb = cols / 16;
    let mut out = vec![0.0f64; rows * cols];
    for r in 0..rows {
        for b in 0..nb {
            let sc = tab[scales[r * nb + b] as usize] * gs[r];
            for j in 0..16 {
                let byte = packed[r * (cols / 2) + (b * 16 + j) / 2];
                let nib = if j & 1 == 0 { byte & 15 } else { byte >> 4 };
                out[r * cols + b * 16 + j] = e2m1_lut(nib) * sc;
            }
        }
    }
    out
}

fn run_shape(n: usize) -> Result<(), String> {
    let (m, k) = (8usize, 2560usize);
    let mut state = 0x12345678u64;
    let mut rnd = || -> f64 {
        state ^= state << 13; state ^= state >> 7; state ^= state << 17;
        ((state >> 11) as f64) / ((1u64 << 53) as f64)
    };
    let x_f32v: Vec<f32> = (0..m * k).map(|_| ((rnd() * 2.0 - 1.0) * 0.5) as f32).collect();
    let w_f32v: Vec<f32> = (0..n * k).map(|_| ((rnd() * 2.0 - 1.0) * 0.2) as f32).collect();
    run_case(&format!("Synthetic N={n} K={k} M={m}"), &x_f32v, &w_f32v, m, k, n)
}
fn run_case(label: &str, x_f32v: &[f32], w_f32v: &[f32], m: usize, k: usize, n: usize) -> Result<(), String> {
    assert_eq!(x_f32v.len(), m * k);
    assert_eq!(w_f32v.len(), n * k);
    assert_eq!(m, 8, "probe kernel is M=8 only");
    assert_eq!(n % 16, 0, "N must be a multiple of 16");
    assert_eq!(k % 64, 0, "K must be a multiple of 64");
    assert!(k * 4 <= 48 * 1024, "K exceeds default dynamic shared memory limit");
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let module = ctx.compile_module_precise(&format!("{KERNELS_CU}\n{GPU_SRC}"), "nvfp4_nvfp8_probe.cu", &arch)?;
    println!("=== {label} | GPU arch={arch} ===");
    let x: Vec<f64> = x_f32v.iter().map(|&v| v as f64).collect();
    let w: Vec<f64> = w_f32v.iter().map(|&v| v as f64).collect();
    let qx_ref = quant(&x, m, k, true);
    let qw_ref = quant(&w, n, k, false);
    let y_ref = ref_linear(&qx_ref.dec_full, m, k, &qw_ref.dec_full, n);
    let x_f32 = bytes_f32(&x_f32v);
    let w_f32 = bytes_f32(&w_f32v);
    let d_xf = ctx.alloc(x_f32.len())?;
    let d_wf = ctx.alloc(w_f32.len())?;
    ctx.htod_sync(d_xf, &x_f32)?;
    ctx.htod_sync(d_wf, &w_f32)?;

    let f_amax = ctx.get_fn(module, "nvfp4_amax_f32")?;
    let f_quant = ctx.get_fn(module, "nvfp4_quant_rows")?;
    let f_gemm = ctx.get_fn(module, "nvfp4_packed_fp8_gemm")?;
    let f_pack = ctx.get_fn(module, "nv_pack_nvfp4_to_mma")?;
    let f_s8 = ctx.get_fn(module, "nv_w4a4_m8_mma_8w")?;
    let d_amax = ctx.alloc(4)?;
    ctx.zero_async(d_amax, 4)?;
    let mut w_elems = (n * k) as i32;
    ctx.launch(f_amax, ((n * k).div_ceil(256 * 64) as u32, 1, 1), (256, 1, 1), 0, &mut [
        (&d_wf as *const u64) as *mut c_void,
        (&d_amax as *const u64) as *mut c_void,
        (&mut w_elems as *mut i32) as *mut c_void,
    ])?;
    let d_w4 = ctx.alloc(n * (k / 2))?;
    let d_ws = ctx.alloc(n * (k / 16))?;
    let d_wgs = ctx.alloc(n * 4)?;
    let mut q_rows = n as i32; let mut q_k = k as i32; let mut per_row = 0i32;
    ctx.launch(f_quant, (n as u32, 1, 1), (256, 1, 1), (k * 4) as u32, &mut [
        (&d_wf as *const u64) as *mut c_void,
        (&d_w4 as *const u64) as *mut c_void,
        (&d_ws as *const u64) as *mut c_void,
        (&d_wgs as *const u64) as *mut c_void,
        (&d_amax as *const u64) as *mut c_void,
        (&mut q_rows as *mut i32) as *mut c_void,
        (&mut q_k as *mut i32) as *mut c_void,
        (&mut per_row as *mut i32) as *mut c_void,
    ])?;
    let d_x4 = ctx.alloc(m * (k / 2))?;
    let d_xs = ctx.alloc(m * (k / 16))?;
    let d_xgs = ctx.alloc(m * 4)?;
    let d_y8 = ctx.alloc(m * n * 4)?;
    let d_x8 = ctx.alloc(m * k)?;
    let d_xgs_fp8 = ctx.alloc(m * 4)?;
    let d_y_w4a8 = ctx.alloc(m * n * 4)?;
    let launch_quant_x = |ctx: &CudaContext| -> Result<(), String> {
        let mut rr = m as i32; let mut kk = k as i32; let mut pr = 1i32;
        ctx.launch(f_quant, (m as u32, 1, 1), (256, 1, 1), (k * 4) as u32, &mut [
            (&d_xf as *const u64) as *mut c_void,
            (&d_x4 as *const u64) as *mut c_void,
            (&d_xs as *const u64) as *mut c_void,
            (&d_xgs as *const u64) as *mut c_void,
            (&d_amax as *const u64) as *mut c_void,
            (&mut rr as *mut i32) as *mut c_void,
            (&mut kk as *mut i32) as *mut c_void,
            (&mut pr as *mut i32) as *mut c_void,
        ])
    };
    ctx.sync()?;
    let mut tmp = vec![0u8; 4];
    ctx.dtoh_sync(&mut tmp, d_wgs)?;
    let g_w = f32::from_le_bytes([tmp[0], tmp[1], tmp[2], tmp[3]]);
    let launch_gemm = |ctx: &CudaContext| -> Result<(), String> {
        let mut nn = n as i32; let mut kk = k as i32; let mut gw = g_w;
        ctx.launch(f_gemm, ((n / 16) as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_w4 as *const u64) as *mut c_void,
            (&d_ws as *const u64) as *mut c_void,
            (&d_x4 as *const u64) as *mut c_void,
            (&d_xs as *const u64) as *mut c_void,
            (&d_xgs as *const u64) as *mut c_void,
            (&d_y8 as *const u64) as *mut c_void,
            (&mut nn as *mut i32) as *mut c_void,
            (&mut kk as *mut i32) as *mut c_void,
            (&mut gw as *mut f32) as *mut c_void,
        ])
    };
    let f_q_fp8 = ctx.get_fn(module, "nvfp4_quant_rows_fp8")?;
    let f_w4a8 = ctx.get_fn(module, "nvfp4_w4a8_fp8_gemm")?;
    let launch_quant_fp8 = |ctx: &CudaContext| -> Result<(), String> {
        let mut rr = m as i32; let mut kk = k as i32;
        ctx.launch(f_q_fp8, (m as u32, 1, 1), (256, 1, 1), (k * 4) as u32, &mut [
            (&d_xf as *const u64) as *mut c_void,
            (&d_x8 as *const u64) as *mut c_void,
            (&d_xgs_fp8 as *const u64) as *mut c_void,
            (&mut rr as *mut i32) as *mut c_void,
            (&mut kk as *mut i32) as *mut c_void,
        ])
    };
    let launch_w4a8 = |ctx: &CudaContext| -> Result<(), String> {
        let mut nn = n as i32; let mut kk = k as i32; let mut gw = g_w;
        ctx.launch(f_w4a8, ((n / 16) as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_w4 as *const u64) as *mut c_void,
            (&d_ws as *const u64) as *mut c_void,
            (&d_x8 as *const u64) as *mut c_void,
            (&d_xgs_fp8 as *const u64) as *mut c_void,
            (&d_y_w4a8 as *const u64) as *mut c_void,
            (&mut nn as *mut i32) as *mut c_void,
            (&mut kk as *mut i32) as *mut c_void,
            (&mut gw as *mut f32) as *mut c_void,
        ])
    };
    launch_quant_x(&ctx)?;
    ctx.sync()?;
    let mut gpu_w4 = vec![0u8; n * (k / 2)];
    ctx.dtoh_sync(&mut gpu_w4, d_w4)?;
    let mut cpu_w4 = vec![0u8; n * (k / 2)];
    for r in 0..n { for c in (0..k).step_by(2) { cpu_w4[r*(k/2)+c/2] = qw_ref.nib[r*k+c] | (qw_ref.nib[r*k+c+1] << 4); } }
    let mut gpu_ws = vec![0u8; n * (k / 16)];
    ctx.dtoh_sync(&mut gpu_ws, d_ws)?;
    let w4_diff = gpu_w4.iter().zip(cpu_w4.iter()).filter(|(a,b)| a != b).count();
    let ws_diff = gpu_ws.iter().zip(qw_ref.e4.iter()).filter(|(a,b)| a != b).count();
    let mut gpu_x4 = vec![0u8; m * (k / 2)];
    ctx.dtoh_sync(&mut gpu_x4, d_x4)?;
    let mut cpu_x4 = vec![0u8; m * (k / 2)];
    for r in 0..m { for c in (0..k).step_by(2) { cpu_x4[r*(k/2)+c/2] = qx_ref.nib[r*k+c] | (qx_ref.nib[r*k+c+1] << 4); } }
    let mut gpu_xs = vec![0u8; m * (k / 16)];
    ctx.dtoh_sync(&mut gpu_xs, d_xs)?;
    let x4_diff = gpu_x4.iter().zip(cpu_x4.iter()).filter(|(a,b)| a != b).count();
    let xs_diff = gpu_xs.iter().zip(qx_ref.e4.iter()).filter(|(a,b)| a != b).count();
    println!("GPU NVFP4 pack verify: w4_diff={w4_diff} ws_diff={ws_diff} x4_diff={x4_diff} xs_diff={xs_diff}");
    let mut gx_bytes = vec![0u8; m * 4];
    ctx.dtoh_sync(&mut gx_bytes, d_xgs)?;
    let gx: Vec<f64> = gx_bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]]) as f64).collect();
    let w_dec_gpu = decode_packed_nvfp4(&gpu_w4, &gpu_ws, &vec![g_w as f64; n], n, k);
    let x_dec_gpu = decode_packed_nvfp4(&gpu_x4, &gpu_xs, &gx, m, k);
    let y_ref_gpu = ref_linear(&x_dec_gpu, m, k, &w_dec_gpu, n);

    launch_gemm(&ctx)?;
    ctx.sync()?;
    let mut y8_raw = vec![0u8; m * n * 4]; ctx.dtoh_sync(&mut y8_raw, d_y8)?;
    let y8: Vec<f32> = y8_raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
    err_stats("GPU NVFP4 packed -> FP8 MMA vs GPU-quant ref", &y8, &y_ref_gpu);
    err_stats("GPU NVFP4 packed -> FP8 MMA vs CPU ref", &y8, &y_ref);

    let d_qs = ctx.alloc((n / 16) * (k / 64) * 32 * 16)?;
    let d_e4t = ctx.alloc(n.div_ceil(128) * (k / 64) * 512)?;
    let mut pn = n as i32; let mut pk = k as i32;
    let pgrid = (((n / 16) * (k / 64) * 32) as u32).div_ceil(256);
    ctx.launch(f_pack, (pgrid, 1, 1), (256, 1, 1), 0, &mut [
        (&d_w4 as *const u64) as *mut c_void,
        (&d_ws as *const u64) as *mut c_void,
        (&d_qs as *const u64) as *mut c_void,
        (&d_e4t as *const u64) as *mut c_void,
        (&mut pn as *mut i32) as *mut c_void,
        (&mut pk as *mut i32) as *mut c_void,
    ])?;
    let f_q_s8 = ctx.get_fn(module, "nv_f32_to_nvfp4_soa_fast")?;
    let d_xpack = ctx.alloc(m * (k / 2))?;
    let d_xe = ctx.alloc((k / 32) * m * 2)?;
    let d_xgs2 = ctx.alloc(m * 4)?;
    let d_ys = ctx.alloc(m * n * 4)?;
    let launch_q_s8 = |ctx: &CudaContext| -> Result<(), String> {
        let mut kk = k as i32; let mut mm = m as i32; let mut uc = 0i32; let mut wht = 0i32;
        ctx.launch(f_q_s8, (m as u32, 1, 1), (512, 1, 1), 0, &mut [
            (&d_xf as *const u64) as *mut c_void,
            (&d_xpack as *const u64) as *mut c_void,
            (&d_xe as *const u64) as *mut c_void,
            (&d_xgs2 as *const u64) as *mut c_void,
            (&mut kk as *mut i32) as *mut c_void,
            (&mut mm as *mut i32) as *mut c_void,
            (&mut uc as *mut i32) as *mut c_void,
            (&mut wht as *mut i32) as *mut c_void,
        ])
    };
    let launch_s8 = |ctx: &CudaContext| -> Result<(), String> {
        let mut nn = n as i32; let mut kk = k as i32; let mut gw = g_w;
        ctx.launch(f_s8, ((n / 16) as u32, 1, 1), (256, 1, 1), 0, &mut [
            (&d_qs as *const u64) as *mut c_void,
            (&d_e4t as *const u64) as *mut c_void,
            (&d_xpack as *const u64) as *mut c_void,
            (&d_xe as *const u64) as *mut c_void,
            (&d_xgs2 as *const u64) as *mut c_void,
            (&d_ys as *const u64) as *mut c_void,
            (&mut nn as *mut i32) as *mut c_void,
            (&mut kk as *mut i32) as *mut c_void,
            (&mut gw as *mut f32) as *mut c_void,
        ])
    };
    launch_q_s8(&ctx)?; ctx.sync()?;
    launch_s8(&ctx)?; ctx.sync()?;
    let mut ys_raw = vec![0u8; m * n * 4]; ctx.dtoh_sync(&mut ys_raw, d_ys)?;
    let ys: Vec<f32> = ys_raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
    err_stats("GPU s8 exact vs GPU-quant ref", &ys, &y_ref_gpu);
    err_stats("GPU s8 exact vs CPU ref", &ys, &y_ref);

    launch_quant_fp8(&ctx)?; ctx.sync()?;
    launch_w4a8(&ctx)?; ctx.sync()?;
    let mut yw_raw = vec![0u8; m * n * 4]; ctx.dtoh_sync(&mut yw_raw, d_y_w4a8)?;
    let yw: Vec<f32> = yw_raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
    err_stats("W4A8 bridge vs CPU NVFP4 ref", &yw, &y_ref);
    err_stats("W4A8 bridge vs GPU-quant NVFP4 ref", &yw, &y_ref_gpu);

    let iters = 200usize;
    let repeat = 20usize;
    let bench_graph = |name: &str, f: &dyn Fn(&CudaContext) -> Result<(), String>| -> Result<(), String> {
        for _ in 0..5 { f(&ctx)?; }
        ctx.sync()?;
        let graph = ctx.capture_graph(|| {
            for _ in 0..repeat { f(&ctx)?; }
            Ok(())
        })?;
        for _ in 0..3 { ctx.launch_graph(graph)?; }
        ctx.sync()?;
        let ev_s = ctx.create_event()?;
        let ev_e = ctx.create_event()?;
        ctx.record_event(ev_s)?;
        for _ in 0..iters { ctx.launch_graph(graph)?; }
        ctx.record_event(ev_e)?;
        ctx.sync()?;
        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / (iters * repeat) as f64;
        ctx.destroy_event(ev_s);
        ctx.destroy_event(ev_e);
        ctx.destroy_graph(graph);
        println!("{name}: CUDA-Graph event={ms:.4} ms/call");
        Ok(())
    };
    bench_graph("GPU-only NVFP4 pack -> FP8 decode+MMA (quantX+GEMM)", &|c| { launch_quant_x(c)?; launch_gemm(c) })?;
    bench_graph("GPU-only s8 (quantX+GEMM)", &|c| { launch_q_s8(c)?; launch_s8(c) })?;
    bench_graph("  NVFP4 quantX", &launch_quant_x)?;
    bench_graph("  NVFP4 FP8 GEMM", &launch_gemm)?;
    bench_graph("  s8 quantX", &launch_q_s8)?;
    bench_graph("  s8 GEMM", &launch_s8)?;
    bench_graph("TensorBridge-style W4A8 (quantFP8+GEMM)", &|c| { launch_quant_fp8(c)?; launch_w4a8(c) })?;
    bench_graph("  W4A8 quantFP8", &launch_quant_fp8)?;
    bench_graph("  W4A8 FP8 GEMM", &launch_w4a8)?;
    for p in [d_xf,d_wf,d_amax,d_w4,d_ws,d_wgs,d_x4,d_xs,d_xgs,d_y8,d_x8,d_xgs_fp8,d_y_w4a8,d_qs,d_e4t,d_xpack,d_xe,d_xgs2,d_ys] { ctx.free(p); }
    ctx.unload_module(module);
    Ok(())
}
fn read_tensor_f32(st: &SafetensorsStore, name: &str) -> Result<Vec<f32>, String> {
    let (meta, raw) = st.read_raw(name)?;
    let n: usize = meta.shape.iter().product();
    let out: Vec<f32> = match meta.dtype {
        SafetensorDtype::BF16 => raw
            .chunks_exact(2)
            .map(|c| f32::from_bits((u16::from_le_bytes([c[0], c[1]]) as u32) << 16))
            .collect(),
        SafetensorDtype::F16 => raw
            .chunks_exact(2)
            .map(|c| f16::from_bits(u16::from_le_bytes([c[0], c[1]])).to_f32())
            .collect(),
        SafetensorDtype::F32 => raw
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
    };
    assert_eq!(out.len(), n);
    Ok(out)
}
fn run_real_layer() -> Result<(), String> {
    let hf = r"D:\kimi\spark-bench\models\Spark-X2.6-4B-HF";
    let tok = Tokenizer::from_file(format!("{hf}\\tokenizer.json")).map_err(|e| e.to_string())?;
    let prompt = "Explain how block-scaled FP4 matrix multiplication works on GPUs in clear technical detail.";
    let ids: Vec<i32> = tok
        .encode(prompt, false)
        .map_err(|e| e.to_string())?
        .get_ids()
        .iter()
        .map(|&x| x as i32)
        .collect();
    assert!(ids.len() >= 8, "prompt too short for 8 rows");
    let h = 2560usize;
    let eng = SparkTargetEngine::load_nvfp4_mode(hf, 1024, NvMode::W4A4ExactK16)?;
    eng.clear_kv()?;
    let mut hidden = Vec::with_capacity(8 * h);
    for pos in 0..8 {
        eng.set_pos(pos as i32)?;
        eng.embed_tokens(&ids[pos..pos + 1])?;
        eng.forward_graph_body(1, true, false)?;
        let mut raw = vec![0u8; h * 4];
        eng.ctx.dtoh_sync(&mut raw, eng.d_layer_inp)?;
        hidden.extend(
            raw.chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])),
        );
    }
    drop(eng);
    let st = SafetensorsStore::open_dir(hf)?;
    let norm = read_tensor_f32(&st, "model.layers.3.input_layernorm.weight")?;
    let qkv = read_tensor_f32(&st, "model.layers.3.self_attn.q_k_v_proj.weight")?;
    assert_eq!(norm.len(), h);
    let n = 6144usize;
    assert_eq!(qkv.len(), n * h);
    let mut x = vec![0.0f32; 8 * h];
    for r in 0..8 {
        let row = &hidden[r * h..(r + 1) * h];
        let ss = row.iter().map(|v| v * v).sum::<f32>() / h as f32;
        let rs = 1.0f32 / (ss + 1e-6).sqrt();
        for i in 0..h {
            x[r * h + i] = row[i] * rs * norm[i];
        }
    }
    run_case(
        "Real Spark-X2.6-4B layer3 QKV (real hidden + real weight)",
        &x,
        &qkv,
        8,
        h,
        n,
    )
}
fn main() -> Result<(), String> {
    run_real_layer()?;
    run_shape(256)?;
    run_shape(4096)?;
    Ok(())
}
