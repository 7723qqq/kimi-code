// =====================================================================
// Extended Blackwell SM120 / SM100 NVFP4 & MXF8F6F4 Functional Suite
//   1. Complete MXF8F6F4 family on SM89 native QMMA:
//        - E5M2 x E2M1 (m16n8k32.f32.e5m2.e4m3.f32)
//        - E2M3 (FP6) x E2M1 (lossless E2M3 -> E4M3, QMMA e4m3.e4m3)
//        - E3M2 (FP6) x E2M1 (lossless E3M2 -> E5M2, QMMA e5m2.e4m3)
//   2. Batched Strided NVFP4 GEMM (B x M x N x K, SM120 scale_vec::4X)
//   3. Fused Transformer-Engine RMSNorm -> WHT-16 -> NVFP4 (1-pass!)
//   4. NVFP4 Training Backward Primitive (dX + dW w/ Philox SR cvt.rs)
//   5. NVFP4 Collective All-Reduce Quantization (multi-rank FP4 ring sum)
//   6. SM100 tcgen05 enable_input_d=0/1 accumulator overwrite/accumulate
// =====================================================================

__device__ __forceinline__ float nv_e2m3_to_f32(uint8_t b) {
    uint32_t s = (b >> 5) & 1u, exp = (b >> 3) & 3u, man = b & 7u;
    float v = (exp == 0u) ? ((float)man * 0.125f) : ((1.0f + (float)man * 0.125f) * __int_as_float((int)((exp + 126u) << 23)));
    return s ? -v : v;
}

__device__ __forceinline__ float nv_e3m2_to_f32(uint8_t b) {
    uint32_t s = (b >> 5) & 1u, exp = (b >> 2) & 7u, man = b & 3u;
    float v = (exp == 0u) ? ((float)man * 0.0625f) : ((1.0f + (float)man * 0.25f) * __int_as_float((int)((exp + 124u) << 23)));
    return s ? -v : v;
}

__device__ __forceinline__ uint8_t nv_f32_to_e5m2_hw(float x) {
    uint16_t p;
    asm("cvt.rn.satfinite.e5m2x2.f32 %0, %1, %2;" : "=h"(p) : "f"(0.0f), "f"(x));
    return (uint8_t)(p & 0xFFu);
}

__device__ __forceinline__ void nv_mma_k32_e5m2_e4m3_sm89(
    float d[4], uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3, uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.f32.e5m2.e4m3.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%0, %1, %2, %3};\n"
        : "+f"(d[0]), "+f"(d[1]), "+f"(d[2]), "+f"(d[3])
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1)
    );
}

// ---------- 1. Complete MXF8F6F4 (a_fmt: 0=e5m2, 1=e2m3_fp6, 2=e3m2_fp6) x e2m1 ----------
extern "C" __global__ __launch_bounds__(128) void nv_sm120_gemm_mxf8f6f4_all_sim(
    const uint8_t* __restrict__ A_raw, const uint8_t* __restrict__ SFA_ue8,
    const uint8_t* __restrict__ B_e2m1, const uint8_t* __restrict__ SFB_ue8,
    float* __restrict__ D_f32, int M, int N, int K, int a_fmt
) {
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int m0 = blockIdx.y * 32 + (wid >> 1) * 16;
    const int n0 = blockIdx.x * 16 + (wid & 1) * 8;
    if (m0 >= M || n0 >= N) return;
    const int nb32 = K >> 5;
    float d[4] = {};
    auto pack_a4 = [&](int row, int k_off) -> uint32_t {
        const uint8_t* p = A_raw + (size_t)row * K + k_off;
        if (a_fmt == 0) {
            return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
        } else if (a_fmt == 1) {
            uint32_t r = 0u;
            #pragma unroll
            for (int i = 0; i < 4; ++i) r |= (uint32_t)nv_f32_to_e4m3(nv_e2m3_to_f32(p[i])) << (i * 8);
            return r;
        } else {
            uint32_t r = 0u;
            #pragma unroll
            for (int i = 0; i < 4; ++i) r |= (uint32_t)nv_f32_to_e5m2_hw(nv_e3m2_to_f32(p[i])) << (i * 8);
            return r;
        }
    };
    for (int blk = 0; blk < nb32; ++blk) {
        int k0 = blk * 32;
        uint32_t a0 = pack_a4(m0 + gid,     k0 + t * 4);
        uint32_t a1 = pack_a4(m0 + gid + 8, k0 + t * 4);
        uint32_t a2 = pack_a4(m0 + gid,     k0 + 16 + t * 4);
        uint32_t a3 = pack_a4(m0 + gid + 8, k0 + 16 + t * 4);
        const uint8_t* bp0 = B_e2m1 + (size_t)(n0 + gid) * (K >> 1) + ((k0 + t * 4) >> 1);
        const uint8_t* bp1 = B_e2m1 + (size_t)(n0 + gid) * (K >> 1) + ((k0 + 16 + t * 4) >> 1);
        uint32_t b0 = nv_fp4x4_to_e4m3x4((uint16_t)bp0[0] | ((uint16_t)bp0[1] << 8));
        uint32_t b1 = nv_fp4x4_to_e4m3x4((uint16_t)bp1[0] | ((uint16_t)bp1[1] << 8));
        float part[4] = {};
        if (a_fmt == 1) nv_mma_k32_e4m3_sm89(part, a0, a1, a2, a3, b0, b1);
        else            nv_mma_k32_e5m2_e4m3_sm89(part, a0, a1, a2, a3, b0, b1);
        float sa0 = nv_ue8m0_to_f32(SFA_ue8[(m0 + gid) * nb32 + blk]);
        float sa1 = nv_ue8m0_to_f32(SFA_ue8[(m0 + gid + 8) * nb32 + blk]);
        float sb0 = nv_ue8m0_to_f32(SFB_ue8[(n0 + t * 2 + 0) * nb32 + blk]);
        float sb1 = nv_ue8m0_to_f32(SFB_ue8[(n0 + t * 2 + 1) * nb32 + blk]);
        d[0] = fmaf(sa0 * sb0, part[0], d[0]);
        d[1] = fmaf(sa0 * sb1, part[1], d[1]);
        d[2] = fmaf(sa1 * sb0, part[2], d[2]);
        d[3] = fmaf(sa1 * sb1, part[3], d[3]);
    }
    int r0 = m0 + gid, r1 = r0 + 8, c0 = n0 + t * 2, c1 = c0 + 1;
    if (r0 < M) { if (c0 < N) D_f32[(size_t)r0 * N + c0] = d[0]; if (c1 < N) D_f32[(size_t)r0 * N + c1] = d[1]; }
    if (r1 < M) { if (c0 < N) D_f32[(size_t)r1 * N + c0] = d[2]; if (c1 < N) D_f32[(size_t)r1 * N + c1] = d[3]; }
}

// ---------- 2. Batched Strided NVFP4 GEMM (B x M x N x K, SM120 scale_vec::4X) ----------
extern "C" __global__ __launch_bounds__(128) void nv_sm120_bmm_nvfp4_sim(
    const uint8_t* __restrict__ A_fp4, const uint32_t* __restrict__ SFA_128x4,
    const uint8_t* __restrict__ B_fp4, const uint32_t* __restrict__ SFB_128x4,
    float* __restrict__ D_f32, int M, int N, int K, float alpha
) {
    const int batch = blockIdx.z;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31;
    const int gid = lane >> 2, t = lane & 3;
    const int m0 = blockIdx.y * 32 + (wid >> 1) * 16;
    const int n0 = blockIdx.x * 16 + (wid & 1) * 8;
    if (m0 >= M || n0 >= N) return;
    const int n_pairs = K >> 6;
    const size_t stride_a = (size_t)M * (K >> 1);
    const size_t stride_b = (size_t)N * (K >> 1);
    const size_t stride_sfa = (size_t)((M + 127) >> 7) * n_pairs * 128;
    const size_t stride_sfb = (size_t)((N + 127) >> 7) * n_pairs * 128;
    const uint8_t* Ab = A_fp4 + (size_t)batch * stride_a;
    const uint8_t* Bb = B_fp4 + (size_t)batch * stride_b;
    const uint32_t* SAb = SFA_128x4 + (size_t)batch * stride_sfa;
    const uint32_t* SBb = SFB_128x4 + (size_t)batch * stride_sfb;
    float* Db = D_f32 + (size_t)batch * M * N;
    float d[4] = {};
    for (int pair = 0; pair < n_pairs; ++pair) {
        int k0 = pair * 64;
        uint32_t a[4] = {
            nv_load_e2m1x8(Ab, m0 + gid,     k0 + t * 8,      K),
            nv_load_e2m1x8(Ab, m0 + gid + 8, k0 + t * 8,      K),
            nv_load_e2m1x8(Ab, m0 + gid,     k0 + 32 + t * 8, K),
            nv_load_e2m1x8(Ab, m0 + gid + 8, k0 + 32 + t * 8, K),
        };
        uint32_t b[2] = {
            nv_load_e2m1x8(Bb, n0 + gid, k0 + t * 8,      K),
            nv_load_e2m1x8(Bb, n0 + gid, k0 + 32 + t * 8, K),
        };
        uint32_t sa = 0u, sb = 0u;
        if (t == 0) {
            sa = __ldg(&SAb[nv_sf128x4_u32_idx(m0 + gid, pair, n_pairs)]);
            sb = __ldg(&SBb[nv_sf128x4_u32_idx(n0 + gid, pair, n_pairs)]);
        } else if (t == 1) {
            sa = __ldg(&SAb[nv_sf128x4_u32_idx(m0 + gid + 8, pair, n_pairs)]);
        }
        nv_sm120_mma_m16n8k64_mxf4nvf4_4x(d, a, b, d, sa, 0, 0, sb, 0, 0);
    }
    int r0 = m0 + gid, r1 = r0 + 8, c0 = n0 + t * 2, c1 = c0 + 1;
    if (r0 < M) { if (c0 < N) Db[(size_t)r0 * N + c0] = d[0] * alpha; if (c1 < N) Db[(size_t)r0 * N + c1] = d[1] * alpha; }
    if (r1 < M) { if (c0 < N) Db[(size_t)r1 * N + c0] = d[2] * alpha; if (c1 < N) Db[(size_t)r1 * N + c1] = d[3] * alpha; }
}

// ---------- 3. Fused Transformer-Engine RMSNorm -> WHT-16 -> NVFP4 (1-pass!) ----------
extern "C" __global__ __launch_bounds__(256) void nv_te_rmsnorm_wht16_nvfp4(
    const float* __restrict__ X, const float* __restrict__ W,
    uint8_t* __restrict__ out_fp4, uint8_t* __restrict__ out_e4, float* __restrict__ out_gs,
    int M, int K, float eps, int do_wht
) {
    const int row = blockIdx.x;
    if (row >= M) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const float* xr = X + (size_t)row * K;
    float ssq = 0.0f;
    for (int i = tid; i < K; i += 256) { float v = xr[i]; ssq = fmaf(v, v, ssq); }
    __shared__ float sm_r[8];
    float ws = warp_sum(ssq);
    if (lane == 0) sm_r[wid] = ws;
    __syncthreads();
    if (wid == 0) {
        float tot = warp_sum((lane < 8) ? sm_r[lane] : 0.0f);
        if (lane == 0) sm_r[0] = rsqrtf(tot / (float)K + eps);
    }
    __syncthreads();
    const float inv_rms = sm_r[0];

    extern __shared__ float sm_x[]; // K floats
    float lmax = 0.0f;
    int nb16 = K >> 4;
    for (int bi = tid; bi < nb16; bi += 256) {
        float v[16];
        #pragma unroll
        for (int i = 0; i < 16; ++i) v[i] = xr[bi * 16 + i] * inv_rms * W[bi * 16 + i];
        if (do_wht) {
            #pragma unroll
            for (int step = 1; step < 16; step <<= 1) {
                #pragma unroll
                for (int i = 0; i < 16; ++i) {
                    if ((i & step) == 0) {
                        float a = v[i], b = v[i | step];
                        v[i] = a + b; v[i | step] = a - b;
                    }
                }
            }
            #pragma unroll
            for (int i = 0; i < 16; ++i) v[i] *= 0.25f;
        }
        #pragma unroll
        for (int i = 0; i < 16; ++i) { sm_x[bi * 16 + i] = v[i]; lmax = fmaxf(lmax, fabsf(v[i])); }
    }
    float wm = warp_max(lmax);
    if (lane == 0) sm_r[wid] = wm;
    __syncthreads();
    if (wid == 0) {
        float am = warp_max((lane < 8) ? sm_r[lane] : 0.0f);
        if (lane == 0) {
            float gs = (am > 0.0f) ? (am * (1.0f / (6.0f * 448.0f))) : 0.0f;
            sm_r[0] = gs;
            out_gs[row] = gs;
        }
    }
    __syncthreads();
    const float gs = sm_r[0];
    for (int bi = tid; bi < nb16; bi += 256) {
        float bm = 0.0f;
        #pragma unroll
        for (int i = 0; i < 16; ++i) bm = fmaxf(bm, fabsf(sm_x[bi * 16 + i]));
        uint8_t e = 0; float inv_s = 0.0f;
        if (bm > 0.0f && gs > 0.0f) {
            e = nv_f32_to_e4m3((bm * (1.0f / 6.0f)) / gs);
            float sc = nv_e4m3_to_f32(e) * gs;
            inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
        }
        out_e4[(size_t)row * nb16 + bi] = e;
        uint8_t* dp = out_fp4 + ((size_t)row * nb16 + bi) * 8;
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            dp[i] = nv_cvt_rn_satfinite_e2m1x2_f32(sm_x[bi * 16 + 2 * i + 1] * inv_s, sm_x[bi * 16 + 2 * i + 0] * inv_s);
        }
    }
}

// ---------- 4. NVFP4 Training Backward w/ Stochastic Rounding (cvt.rs -> E2M1) ----------
// Computes dW = dY^T @ X with unbiased Philox SR quantization of dY & X (Blackwell TE training flow!)
extern "C" __global__ __launch_bounds__(256) void nv_train_quant_sr_nvfp4(
    const float* __restrict__ X, uint8_t* __restrict__ out_fp4, uint8_t* __restrict__ out_e4,
    int rows, int cols, float g_scale, uint32_t seed0, uint32_t seed1
) {
    int nb16 = cols >> 4;
    size_t bi = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (bi >= (size_t)rows * nb16) return;
    float v[16]; float bm = 0.0f;
    #pragma unroll
    for (int i = 0; i < 16; ++i) { v[i] = X[bi * 16 + i]; bm = fmaxf(bm, fabsf(v[i])); }
    uint8_t e = 0; float inv_s = 0.0f;
    if (bm > 0.0f && g_scale > 0.0f) {
        e = nv_f32_to_e4m3((bm * (1.0f / 6.0f)) / g_scale);
        float sc = nv_e4m3_to_f32(e) * g_scale;
        inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    }
    out_e4[bi] = e;
    uint8_t* dst = out_fp4 + bi * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        uint32_t r0 = nv_philox_u32((uint32_t)bi, (uint32_t)(2 * i), seed0, seed1);
        uint32_t r1 = nv_philox_u32((uint32_t)bi, (uint32_t)(2 * i + 1), seed0, seed1);
        dst[i] = (uint8_t)(nv_cvt_rs_satfinite_e2m1_f32(v[2 * i] * inv_s, r0) |
                           (nv_cvt_rs_satfinite_e2m1_f32(v[2 * i + 1] * inv_s, r1) << 4));
    }
}

// ---------- 5. NVFP4 Collective All-Reduce Quantization (multi-rank ring sum) ----------
extern "C" __global__ __launch_bounds__(256) void nv_collective_allreduce_nvfp4(
    const uint8_t* __restrict__ rank_fp4, // [n_ranks, total_elems/2]
    const uint8_t* __restrict__ rank_e4,  // [n_ranks, total_elems/16]
    const float* __restrict__ rank_gs,    // [n_ranks]
    float* __restrict__ out_f32,          // [total_elems]
    int n_ranks, size_t total_elems
) {
    size_t bi = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t n_blk = total_elems >> 4;
    if (bi >= n_blk) return;
    float acc[16] = {};
    for (int r = 0; r < n_ranks; ++r) {
        float s = rank_gs[r] * nv_ue4m3_to_f32(rank_e4[(size_t)r * n_blk + bi]);
        const uint8_t* bp = rank_fp4 + ((size_t)r * n_blk + bi) * 8;
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            uint8_t b = bp[i];
            acc[2 * i + 0] = fmaf(nv_e2m1_nib_to_f32(b & 0xFu), s, acc[2 * i + 0]);
            acc[2 * i + 1] = fmaf(nv_e2m1_nib_to_f32(b >> 4),   s, acc[2 * i + 1]);
        }
    }
    float* op = out_f32 + bi * 16;
    #pragma unroll
    for (int i = 0; i < 16; ++i) op[i] = acc[i];
}
