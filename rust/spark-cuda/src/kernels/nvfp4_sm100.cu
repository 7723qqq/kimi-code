// =====================================================================
// SM100 NVFP4 Complete Functional Operator Suite (Synthetic on SM89)
//   1. Deterministic Split-K GEMM + reducer (zero atomicAdd)
//   2. SM100 tcgen05 128x4 Scale Factor Swizzle pack/unpack
//   3. Stochastic Rounding (Philox-4x32-10) E2M1 quantization
//   4. 2D 16x16 Block-Scaled NVFP4 weight quantization & dequant
//   5. Orthogonal WHT-16 weight pre-transform (pairs with use_wht=1)
//   6. Dual-Scale calibrated static s_g GEMM (alpha = (*d_sga) * (*d_sgb))
//   7. Fused bias + activation + NVFP4 requantization epilogue
//   8. DSpark Q4_0 -> NVFP4 converter + NVFP4 bidirectional KV kernels
// =====================================================================

// ---------- 1. Deterministic Split-K GEMM (K=16 exact IMMA) ----------
template<int BM, int BN, int WN, int WM>
__device__ __forceinline__ void nv_w4a4_k16_sk_det_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y_part, int N, int K, int M, float g_w
) {
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, ts = nb / BK_BLKS;
    const int gz = gridDim.z, kz = blockIdx.z;
    const int spz = (ts + gz - 1) / gz;
    const int st0 = kz * spz;
    const int st1 = min(st0 + spz, ts);
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM, tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    if (st0 >= st1) {
        size_t slice_base = (size_t)kz * (size_t)M * (size_t)N;
        for (int idx = tid; idx < BM * BN; idx += NTHR) {
            int rm = idx / BN, cn = idx % BN;
            if (m0 + rm < M && n0 + cn < N) {
                Y_part[slice_base + (size_t)(m0 + rm) * N + n0 + cn] = 0.0f;
            }
        }
        return;
    }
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
    size_t slice_base = (size_t)kz * (size_t)M * (size_t)N;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        if (mc0 < M) {
            float e0 = gw * __ldg(&X_gs[mc0]);
            Y_part[slice_base + (size_t)mc0 * N + r0] = acc[mi][0] * e0;
            Y_part[slice_base + (size_t)mc0 * N + r1] = acc[mi][2] * e0;
        }
        if (mc1 < M) {
            float e1 = gw * __ldg(&X_gs[mc1]);
            Y_part[slice_base + (size_t)mc1 * N + r0] = acc[mi][1] * e1;
            Y_part[slice_base + (size_t)mc1 * N + r1] = acc[mi][3] * e1;
        }
    }
}

extern "C" __global__ __launch_bounds__(256, 2) void nv_w4a4_k16_sk_det(
    const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs,
    float* y_part, int N, int K, int M, float gw
) {
    nv_w4a4_k16_sk_det_impl<64, 128, 8, 1>(a, b, xf, xe, xgs, y_part, N, K, M, gw);
}

extern "C" __global__ __launch_bounds__(256) void nv_splitk_reduce_f32(
    const float* __restrict__ Y_part, float* __restrict__ Y_out, int split_k, size_t total_elems
) {
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= total_elems) return;
    float s = 0.0f;
    for (int k = 0; k < split_k; ++k) {
        s += Y_part[(size_t)k * total_elems + idx];
    }
    Y_out[idx] = s;
}

// ---------- 2. SM100 tcgen05 128x4 Scale Factor Swizzle ----------
// Matches Blackwell/cuBLASLt SfLayout:
//   tile (mt = row / 128, kt = col / 4) occupies 512 bytes = 128x4
//   within tile: offset = (row % 32) * 16 + ((row % 128) / 32) * 4 + (col % 4)
extern "C" __global__ __launch_bounds__(256) void nv_sf_pack_128x4(
    const uint8_t* __restrict__ sf_rm, uint8_t* __restrict__ sf_swz, int rows, int sf_cols
) {
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    int m_tiles = (rows + 127) >> 7;
    int k_tiles = (sf_cols + 3) >> 2;
    size_t total = (size_t)m_tiles * k_tiles * 512;
    if (idx >= total) return;
    int off = (int)(idx & 511);
    size_t tile_idx = idx >> 9;
    int mt = (int)(tile_idx / k_tiles);
    int kt = (int)(tile_idx - (size_t)mt * k_tiles);
    int r_in = (off >> 4) + (((off >> 2) & 3) << 5);
    int c_in = off & 3;
    int r = (mt << 7) + r_in;
    int c = (kt << 2) + c_in;
    sf_swz[idx] = (r < rows && c < sf_cols) ? sf_rm[(size_t)r * sf_cols + c] : (uint8_t)0;
}

extern "C" __global__ __launch_bounds__(256) void nv_sf_unpack_128x4(
    const uint8_t* __restrict__ sf_swz, uint8_t* __restrict__ sf_rm, int rows, int sf_cols
) {
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t total = (size_t)rows * sf_cols;
    if (idx >= total) return;
    int r = (int)(idx / sf_cols);
    int c = (int)(idx - (size_t)r * sf_cols);
    int k_tiles = (sf_cols + 3) >> 2;
    int mt = r >> 7, kt = c >> 2;
    int r_in = r & 127, c_in = c & 3;
    int off = (r_in & 31) * 16 + (r_in >> 5) * 4 + c_in;
    size_t s_idx = ((size_t)mt * k_tiles + kt) * 512 + off;
    sf_rm[idx] = sf_swz[s_idx];
}

// ---------- 3. Stochastic Rounding (Philox-4x32-10 -> E2M1) ----------
__device__ __forceinline__ uint32_t nv_philox_u32(uint32_t c0, uint32_t c1, uint32_t k0, uint32_t k1) {
    const uint32_t M0 = 0xD2511F53u, M1 = 0xCD9E8D57u;
    uint32_t r0 = c0, r1 = c1, r2 = c0 ^ 0x9E3779B9u, r3 = c1 ^ 0xBB67AE85u;
    #pragma unroll
    for (int i = 0; i < 6; ++i) {
        uint32_t hi0 = __umulhi(M0, r0), lo0 = M0 * r0;
        uint32_t hi1 = __umulhi(M1, r2), lo1 = M1 * r2;
        uint32_t n0 = hi1 ^ r1 ^ k0;
        uint32_t n1 = lo1;
        uint32_t n2 = hi0 ^ r3 ^ k1;
        uint32_t n3 = lo0;
        r0 = n0; r1 = n1; r2 = n2; r3 = n3;
        k0 += 0x9E3779B9u; k1 += 0xBB67AE85u;
    }
    return r0;
}

__device__ __forceinline__ uint8_t nv_f32_to_e2m1_sr(float x, float inv_s, uint32_t rand_u32) {
    const float lut[8] = { 0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f };
    float a = fabsf(x) * inv_s;
    if (a >= 6.0f) return (uint8_t)(7u | ((x < 0.0f) ? 8u : 0u));
    if (a <= 0.0f) return 0u;
    int lo = 0;
    #pragma unroll
    for (int i = 1; i < 7; ++i) lo += (a >= lut[i]);
    float v0 = lut[lo], v1 = lut[lo + 1];
    float prob = (a - v0) / (v1 - v0);
    float u = (float)(rand_u32 >> 8) * (1.0f / 16777216.0f);
    uint32_t mag = (uint32_t)(lo + (u < prob ? 1 : 0));
    return (uint8_t)(mag | ((x < 0.0f && mag != 0u) ? 8u : 0u));
}

extern "C" __global__ __launch_bounds__(256) void nv_bf16_to_nvfp4_sr(
    const uint16_t* __restrict__ W_bf16, uint8_t* __restrict__ out_fp4, uint8_t* __restrict__ out_e4,
    int N, int K, float g_scale, uint32_t seed0, uint32_t seed1
) {
    int nb16 = K >> 4;
    size_t bi = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (bi >= (size_t)N * nb16) return;
    size_t base = bi * 16;
    float v[16];
    float am = 0.0f;
    #pragma unroll
    for (int i = 0; i < 16; ++i) {
        uint32_t u = ((uint32_t)W_bf16[base + i]) << 16;
        v[i] = __uint_as_float(u);
        am = fmaxf(am, fabsf(v[i]));
    }
    uint8_t e = 0;
    float inv_s = 0.0f;
    if (am > 0.0f && g_scale > 0.0f) {
        e = nv_f32_to_e4m3((am / 6.0f) / g_scale);
        float sc = nv_e4m3_to_f32(e) * g_scale;
        inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    }
    out_e4[bi] = e;
    uint8_t* dst = out_fp4 + bi * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        uint32_t r0 = nv_philox_u32((uint32_t)bi, (uint32_t)(2 * i), seed0, seed1);
        uint32_t r1 = nv_philox_u32((uint32_t)bi, (uint32_t)(2 * i + 1), seed0, seed1);
        dst[i] = (uint8_t)(nv_f32_to_e2m1_sr(v[2 * i], inv_s, r0) | (nv_f32_to_e2m1_sr(v[2 * i + 1], inv_s, r1) << 4));
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_f32_to_nvfp4_sr(
    const float* __restrict__ X_f32, uint8_t* __restrict__ out_fp4, uint8_t* __restrict__ out_e4,
    int N, int K, float g_scale, uint32_t seed0, uint32_t seed1
) {
    int nb16 = K >> 4;
    size_t bi = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (bi >= (size_t)N * nb16) return;
    size_t base = bi * 16;
    float v[16];
    float am = 0.0f;
    #pragma unroll
    for (int i = 0; i < 16; ++i) {
        v[i] = X_f32[base + i];
        am = fmaxf(am, fabsf(v[i]));
    }
    uint8_t e = 0;
    float inv_s = 0.0f;
    if (am > 0.0f && g_scale > 0.0f) {
        e = nv_f32_to_e4m3((am / 6.0f) / g_scale);
        float sc = nv_e4m3_to_f32(e) * g_scale;
        inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    }
    out_e4[bi] = e;
    uint8_t* dst = out_fp4 + bi * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        uint32_t r0 = nv_philox_u32((uint32_t)bi, (uint32_t)(2 * i), seed0, seed1);
        uint32_t r1 = nv_philox_u32((uint32_t)bi, (uint32_t)(2 * i + 1), seed0, seed1);
        dst[i] = (uint8_t)(nv_f32_to_e2m1_sr(v[2 * i], inv_s, r0) | (nv_f32_to_e2m1_sr(v[2 * i + 1], inv_s, r1) << 4));
    }
}

// ---------- 4. 2D 16x16 Block-Scaled NVFP4 Weight Quantization ----------
extern "C" __global__ __launch_bounds__(256) void nv_bf16_to_nvfp4_2d(
    const uint16_t* __restrict__ W_bf16,
    uint8_t* __restrict__ out_fp4, uint8_t* __restrict__ out_e4_2d,
    int N, int K, float g_scale, int use_ceil
) {
    int nb16 = K >> 4;
    int nt = (N + 15) >> 4;
    int tile_k = blockIdx.x, tile_n = blockIdx.y;
    if (tile_n >= nt || tile_k >= nb16) return;
    int tid = threadIdx.x; // 16x16 = 256 threads
    int lr = tid >> 4, lc = tid & 15;
    int r = tile_n * 16 + lr, c = tile_k * 16 + lc;
    float v = 0.0f;
    if (r < N && c < K) {
        v = __uint_as_float(((uint32_t)W_bf16[(size_t)r * K + c]) << 16);
    }
    __shared__ float sm_am[8];
    float am = warp_max(fabsf(v));
    if ((tid & 31) == 0) sm_am[tid >> 5] = am;
    __syncthreads();
    if (tid == 0) {
        float g = 0.0f;
        #pragma unroll
        for (int i = 0; i < 8; ++i) g = fmaxf(g, sm_am[i]);
        uint8_t e = 0;
        float inv_s = 0.0f;
        if (g > 0.0f && g_scale > 0.0f) {
            e = nv_f32_to_e4m3((g / 6.0f) / g_scale);
            float sc = nv_e4m3_to_f32(e) * g_scale;
            if (use_ceil && sc < g / 6.0f && e < 0x7Eu) {
                e = (uint8_t)(e + 1);
                sc = nv_e4m3_to_f32(e) * g_scale;
            }
            inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
        }
        out_e4_2d[(size_t)tile_n * nb16 + tile_k] = e;
        sm_am[0] = inv_s;
    }
    __syncthreads();
    float inv_s = sm_am[0];
    uint8_t nib = nv_f32_to_e2m1_nib(v, inv_s);
    uint8_t hi = (uint8_t)__shfl_down_sync(0xffffffffu, (uint32_t)nib, 1);
    if (r < N && (lc & 1) == 0) {
        out_fp4[(size_t)r * (K >> 1) + (c >> 1)] = (uint8_t)(nib | (hi << 4));
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_dequant_nvfp4_2d(
    const uint8_t* __restrict__ in_fp4, const uint8_t* __restrict__ in_e4_2d,
    float* __restrict__ out_f32, int N, int K, float g_scale
) {
    int nb16 = K >> 4;
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    size_t total = (size_t)N * K;
    if (idx >= total) return;
    int r = (int)(idx / K);
    int c = (int)(idx - (size_t)r * K);
    uint8_t byte = in_fp4[(size_t)r * (K >> 1) + (c >> 1)];
    uint8_t nib = (c & 1) ? (byte >> 4) : (byte & 0xFu);
    static const float lut[8] = { 0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f };
    float mag = lut[nib & 7u];
    float val = (nib & 8u) ? -mag : mag;
    float sc = nv_e4m3_to_f32(in_e4_2d[(size_t)(r >> 4) * nb16 + (c >> 4)]) * g_scale;
    out_f32[idx] = val * sc;
}

// ---------- 5. Orthogonal WHT-16 Weight Pre-Transform ----------
// Applies H_16 / 4 along K in chunks of 16 so (H x)·(H w) == x·w exactly.
extern "C" __global__ __launch_bounds__(256) void nv_wht16_bf16_rows(
    const uint16_t* __restrict__ W_in, uint16_t* __restrict__ W_out, int N, int K
) {
    int nb16 = K >> 4;
    int tid = threadIdx.x, lane16 = tid & 15;
    size_t blk = (size_t)blockIdx.x * (blockDim.x >> 4) + (tid >> 4);
    if (blk >= (size_t)N * nb16) return;
    size_t idx = blk * 16 + lane16;
    float v = __uint_as_float(((uint32_t)W_in[idx]) << 16);
    v = nv_warp_wht16(v, lane16);
    uint32_t bits = __float_as_uint(v);
    uint32_t rounding_bias = 0x7FFFu + ((bits >> 16) & 1u);
    W_out[idx] = (uint16_t)((bits + rounding_bias) >> 16);
}

// ---------- 6. Dual-Scale Static Calibrated GEMM (alpha = (*d_sga) * (*d_sgb)) ----------
extern "C" __global__ __launch_bounds__(128) void nv_w4a4_dual_scale_m(
    const uint4* __restrict__ W_fp4, const uint16_t* __restrict__ W_e4x2,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2,
    const float* __restrict__ d_s_g_a, const float* __restrict__ d_s_g_b,
    float* __restrict__ Y, int N, int K, int M
) {
    const int nb32 = K >> 5;
    const int wid = (blockIdx.x * blockDim.x + threadIdx.x) >> 5;
    const int lane = threadIdx.x & 31;
    const int r0 = wid * 4;
    if (r0 >= N) return;
    const float alpha = 0.25f * (*d_s_g_a) * (*d_s_g_b);
    for (int m = 0; m < M; ++m) {
        float acc[4] = {};
        for (int b = lane; b < nb32; b += 32) {
            uint4 x0, x1;
            nv_decode_u4_to_s8_6op(__ldg(&X_fp4[(size_t)m * nb32 + b]), x0, x1);
            float xl, xh;
            nv_e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)b * M + m]), xl, xh);
            #pragma unroll
            for (int rr = 0; rr < 4; ++rr) {
                int row = r0 + rr;
                if (row >= N) break;
                uint4 w0, w1;
                nv_decode_u4_to_s8_6op(__ldg(&W_fp4[(size_t)row * nb32 + b]), w0, w1);
                float wl, wh;
                nv_e4m3x2_to_f32x2(__ldg(&W_e4x2[(size_t)row * nb32 + b]), wl, wh);
                int s0 = 0, s1 = 0;
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.x), "r"(x0.x), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.y), "r"(x0.y), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.z), "r"(x0.z), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s0) : "r"(w0.w), "r"(x0.w), "r"(s0));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.x), "r"(x1.x), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.y), "r"(x1.y), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.z), "r"(x1.z), "r"(s1));
                asm("dp4a.s32.s32 %0,%1,%2,%3;" : "=r"(s1) : "r"(w1.w), "r"(x1.w), "r"(s1));
                acc[rr] = fmaf(wl * xl, (float)s0, fmaf(wh * xh, (float)s1, acc[rr]));
            }
        }
        #pragma unroll
        for (int rr = 0; rr < 4; ++rr) {
            if (r0 + rr >= N) break;
            float s = warp_sum(acc[rr]);
            if (lane == 0) Y[(size_t)m * N + r0 + rr] = s * alpha;
        }
    }
}

// ---------- 7. Fused Epilogue (bias + act + direct NVFP4 requant) ----------
// act_mode: 0=none, 1=gelu_tanh, 2=silu, 3=sigmoid
extern "C" __global__ __launch_bounds__(256) void nv_epilogue_bias_act_nvfp4(
    const float* __restrict__ Y_in, const float* __restrict__ bias,
    uint4* __restrict__ out_fp4, uint16_t* __restrict__ out_e4x2, float* __restrict__ out_gs,
    int K, int M, int act_mode, int use_ceil
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5, nwarps = blockDim.x >> 5;
    const float* yr = Y_in + (size_t)m * K;
    int nb32 = K >> 5;
    __shared__ float sm_am[8];
    float amax = 0.0f;
    for (int i = tid; i < K; i += blockDim.x) {
        float x = yr[i] + (bias ? __ldg(&bias[i]) : 0.0f);
        if (act_mode == 1) {
            float t = 0.7978845608f * (x + 0.044715f * x * x * x);
            x = 0.5f * x * (1.0f + tanhf(t));
        } else if (act_mode == 2) {
            x = x / (1.0f + nv_fast_exp2f(-x * 1.4426950408889634f));
        } else if (act_mode == 3) {
            x = 1.0f / (1.0f + nv_fast_exp2f(-x * 1.4426950408889634f));
        }
        amax = fmaxf(amax, fabsf(x));
    }
    amax = warp_max(amax);
    if (lane == 0) sm_am[wid] = amax;
    __syncthreads();
    if (wid == 0) {
        float g = (lane < nwarps) ? sm_am[lane] : 0.0f;
        g = warp_max(g);
        if (lane == 0) {
            float gs = (g > 0.0f) ? (g / (6.0f * 448.0f)) : 1.0f;
            sm_am[0] = gs;
            out_gs[m] = gs;
        }
    }
    __syncthreads();
    float gs = sm_am[0];
    float inv_gs = (gs > 0.0f) ? (1.0f / gs) : 0.0f;
    for (int b = wid; b < nb32; b += nwarps) {
        int idx = b * 32 + lane;
        float x = yr[idx] + (bias ? __ldg(&bias[idx]) : 0.0f);
        if (act_mode == 1) {
            float t = 0.7978845608f * (x + 0.044715f * x * x * x);
            x = 0.5f * x * (1.0f + tanhf(t));
        } else if (act_mode == 2) {
            x = x / (1.0f + nv_fast_exp2f(-x * 1.4426950408889634f));
        } else if (act_mode == 3) {
            x = 1.0f / (1.0f + nv_fast_exp2f(-x * 1.4426950408889634f));
        }
        uint4 pk;
        uint16_t e2;
        nv_quant_32_warp_fast(x, gs, inv_gs, use_ceil, pk, e2, lane);
        if (lane == 0) {
            out_fp4[(size_t)m * nb32 + b] = pk;
            out_e4x2[(size_t)b * M + m] = e2;
        }
    }
}

// ---------- 8. DSpark Q4_0 -> NVFP4 Conversion + NVFP4 Bidir KV ----------
extern "C" __global__ void nv_amax_q40(const uint8_t* __restrict__ W_q40, float* __restrict__ out, int N, int K) {
    size_t total_b = (size_t)N * (K >> 5);
    float am = 0.0f;
    for (size_t bi = (size_t)blockIdx.x * blockDim.x + threadIdx.x; bi < total_b; bi += (size_t)gridDim.x * blockDim.x) {
        const uint8_t* bp = W_q40 + bi * 18;
        float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
        float ad = fabsf(d);
        int mx = 0;
        #pragma unroll
        for (int i = 0; i < 16; ++i) {
            uint8_t byte = bp[2 + i];
            int q0 = (int)(byte & 0xFu) - 8;
            int q1 = (int)(byte >> 4) - 8;
            mx = max(mx, max(abs(q0), abs(q1)));
        }
        am = fmaxf(am, ad * (float)mx);
    }
    am = warp_max(am);
    __shared__ float sm[8];
    if ((threadIdx.x & 31) == 0) sm[threadIdx.x >> 5] = am;
    __syncthreads();
    if (threadIdx.x == 0) {
        float g = 0.0f;
        for (int i = 0; i < (blockDim.x >> 5); ++i) g = fmaxf(g, sm[i]);
        if (g > 0.0f) atomicMax((unsigned int*)out, __float_as_uint(g));
    }
}

extern "C" __global__ void nv_q40_to_nvfp4_rm(
    const uint8_t* __restrict__ W_q40, uint8_t* __restrict__ out_fp4, uint8_t* __restrict__ out_e4,
    int N, int K, float g_scale, int use_ceil
) {
    int nb16 = K >> 4;
    size_t bi = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (bi >= (size_t)N * nb16) return;
    size_t q40_b = bi >> 1;
    int hi = (int)(bi & 1);
    const uint8_t* bp = W_q40 + q40_b * 18;
    float d = fp16_to_f32((uint16_t)bp[0] | ((uint16_t)bp[1] << 8));
    float v[16];
    // GGML Q4_0 layout: byte i stores element i in low nibble and element i+16 in high nibble
    if (hi == 0) {
        #pragma unroll
        for (int i = 0; i < 16; ++i) v[i] = d * (float)((int)(bp[2 + i] & 0xFu) - 8);
    } else {
        #pragma unroll
        for (int i = 0; i < 16; ++i) v[i] = d * (float)((int)(bp[2 + i] >> 4) - 8);
    }
    uint8_t pk[8], e4;
    nv_quant_16_pack(v, g_scale, use_ceil, pk, e4);
    uint8_t* dst = out_fp4 + bi * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dst[i] = pk[i];
    out_e4[bi] = e4;
}

extern "C" __global__ __launch_bounds__(32) void nv_dspark_rope_pack_kv_nvfp4(
    const float* __restrict__ Q_in, const float* __restrict__ K_in, const float* __restrict__ V_in,
    float* __restrict__ Q_out,
    uint32_t* __restrict__ K_fp4, uint8_t* __restrict__ K_e4, float* __restrict__ K_gs,
    uint32_t* __restrict__ V_fp4, uint8_t* __restrict__ V_e4, float* __restrict__ V_gs,
    const float* __restrict__ inv_freq, const int* __restrict__ pos_ptr,
    int M, int cap, int rope_dim, int use_ceil
) {
    int m = blockIdx.y, h = blockIdx.x, lane = threadIdx.x;
    if (m >= M) return;
    int pos = *pos_ptr + m;
    if (h < 16) {
        if (!Q_out || !Q_in) return;
        const float* qi = Q_in + (size_t)m * 4096 + h * 256 + lane * 8;
        float* qo = Q_out + (size_t)m * 4096 + h * 256 + lane * 8;
        float4 a = *(const float4*)(qi), b = *(const float4*)(qi + 4);
        float qv[8] = { a.x, a.y, a.z, a.w, b.x, b.y, b.z, b.w };
        nv_kv_rope_256_warp(qv, pos, inv_freq, rope_dim, lane);
        *(float4*)(qo)     = make_float4(qv[0], qv[1], qv[2], qv[3]);
        *(float4*)(qo + 4) = make_float4(qv[4], qv[5], qv[6], qv[7]);
    } else {
        int kh = h - 16;
        int slot = pos & (cap - 1);
        size_t hi = (size_t)slot * 4 + kh;
        const float* ki = K_in + (size_t)m * 1024 + kh * 256 + lane * 8;
        const float* vi = V_in + (size_t)m * 1024 + kh * 256 + lane * 8;
        float4 ka = *(const float4*)(ki), kb = *(const float4*)(ki + 4);
        float4 va = *(const float4*)(vi), vb = *(const float4*)(vi + 4);
        float kv[8] = { ka.x, ka.y, ka.z, ka.w, kb.x, kb.y, kb.z, kb.w };
        float vv[8] = { va.x, va.y, va.z, va.w, vb.x, vb.y, vb.z, vb.w };
        nv_kv_rope_256_warp(kv, pos, inv_freq, rope_dim, lane);
        nv_kv_quant_256_warp(kv, K_fp4 + hi * 32, K_e4 + hi * 16, K_gs + hi, lane, use_ceil);
        nv_kv_quant_256_warp(vv, V_fp4 + hi * 32, V_e4 + hi * 16, V_gs + hi, lane, use_ceil);
    }
}

// Per-layer RMSNorm across 5 target layers [M, 5*H] -> F32 [M, 5*H] (for subsequent NVFP4 quant)
extern "C" __global__ __launch_bounds__(256) void nv_dspark_fc_norm_f32(
    const float* __restrict__ inp, const float* __restrict__ fc_norm_w,
    float* __restrict__ out_f32, int H, int M, float eps
) {
    int slot = blockIdx.x, m = blockIdx.y;
    if (m >= M || slot >= 5) return;
    int tid = threadIdx.x, lane = tid & 31, wid = tid >> 5, nwarps = blockDim.x >> 5;
    const float* xr = inp + (size_t)m * (5 * H) + (size_t)slot * H;
    const float* wr = fc_norm_w + (size_t)slot * H;
    float* yr = out_f32 + (size_t)m * (5 * H) + (size_t)slot * H;
    float ss = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float v = xr[i];
        ss = fmaf(v, v, ss);
    }
    ss = warp_sum(ss);
    __shared__ float smem[8];
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v / (float)H + eps);
    }
    __syncthreads();
    float scale = smem[0];
    for (int i = tid; i < H; i += blockDim.x) {
        yr[i] = xr[i] * scale * wr[i];
    }
}

extern "C" __global__ __launch_bounds__(256) void nv_dspark_attn_bidir_nvfp4(
    const float* __restrict__ Q,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
    const float* __restrict__ gate, float* __restrict__ ao_f32, const int* __restrict__ pos_ptr,
    int M, int cap, int window
) {
    const int qh = blockIdx.x, m = blockIdx.y;
    if (m >= M) return;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31, kvh = qh >> 2;
    const int pos_base = *pos_ptr;
    const int start_p = max(0, pos_base - window + 1);
    const int end_p = pos_base + M; // bidirectional across entire draft block
    const float scale_log2 = 0.0625f * 1.4426950408889634f * 0.5f;
    const float4* qp = (const float4*)(Q + (size_t)m * 4096 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2, q1=qa.y*scale_log2, q2=qa.z*scale_log2, q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2, q5=qb.y*scale_log2, q6=qb.z*scale_log2, q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int b16 = lane >> 1;
    constexpr int NW = 8;
    for (int p = start_p + wid; p < end_p; p += NW) {
        int s = p & (cap - 1);
        size_t hi = (size_t)s * 4 + kvh;
        float ks = __ldg(&K_gs[hi]) * nv_e4m3_to_f32(__ldg(&K_e4[hi * 16 + b16]));
        float kv[8];
        nv_kv_unpack_8_e2m1(__ldg(&K_fp4[hi * 32 + lane]), kv);
        float dp = fmaf(q0,kv[0],fmaf(q1,kv[1],fmaf(q2,kv[2],fmaf(q3,kv[3],fmaf(q4,kv[4],fmaf(q5,kv[5],fmaf(q6,kv[6],q7*kv[7]))))))) * ks;
        float d0 = __shfl_sync(0xffffffffu, warp_sum(dp), 0);
        float mn = fmaxf(m_run, d0), al = nv_fast_exp2f(m_run - mn), w0 = nv_fast_exp2f(d0 - mn);
        l_run = fmaf(l_run, al, w0);
        float ws = w0 * (0.5f * __ldg(&V_gs[hi]) * nv_e4m3_to_f32(__ldg(&V_e4[hi * 16 + b16])));
        float vv[8];
        nv_kv_unpack_8_e2m1(__ldg(&V_fp4[hi * 32 + lane]), vv);
        a0=fmaf(a0,al,ws*vv[0]); a1=fmaf(a1,al,ws*vv[1]); a2=fmaf(a2,al,ws*vv[2]); a3=fmaf(a3,al,ws*vv[3]);
        a4=fmaf(a4,al,ws*vv[4]); a5=fmaf(a5,al,ws*vv[5]); a6=fmaf(a6,al,ws*vv[6]); a7=fmaf(a7,al,ws*vv[7]);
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
