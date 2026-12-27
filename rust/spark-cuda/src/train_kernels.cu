// Pure CUDA C++ forward & backward kernels for Spark-X2.6-4B BF16 LoRA training.
// Compiled standalone via NVRTC without --use_fast_math so RoPE / GELU / CE stay exact.

typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

__device__ __forceinline__ float bf16_to_f32(uint16_t b) {
    return __uint_as_float(((uint32_t)b) << 16);
}

__device__ __forceinline__ uint16_t f32_to_bf16(float f) {
    uint16_t out;
    asm volatile("cvt.rn.bf16.f32 %0, %1;" : "=h"(out) : "f"(f));
    return out;
}

__device__ __forceinline__ float warp_sum(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        v += __shfl_down_sync(0xffffffffu, v, off);
    }
    return v;
}

__device__ __forceinline__ float warp_max(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        v = fmaxf(v, __shfl_down_sync(0xffffffffu, v, off));
    }
    return v;
}

__device__ __forceinline__ float hash_u01(uint64_t seed, uint64_t idx) {
    uint64_t z = seed + idx * 0x9e3779b97f4a7c15ULL;
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    z = z ^ (z >> 31);
    return (float)((z >> 40) & 0xffffffULL) * (1.0f / 16777216.0f);
}

// =====================================================================
// Conversions & Elementwise
// =====================================================================
extern "C" __global__ void bf16_to_f32_k(const uint16_t* __restrict__ src, float* __restrict__ dst, size_t n) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) dst[i] = bf16_to_f32(src[i]);
}

extern "C" __global__ void f32_to_bf16_k(const float* __restrict__ src, uint16_t* __restrict__ dst, size_t n) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) dst[i] = f32_to_bf16(src[i]);
}

extern "C" __global__ void add_bf16_to_f32_k(const uint16_t* __restrict__ src, float* __restrict__ dst, size_t n) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) dst[i] += bf16_to_f32(src[i]);
}

extern "C" __global__ void add_f32_to_f32_k(const float* __restrict__ src, float* __restrict__ dst, size_t n) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) dst[i] += src[i];
}

extern "C" __global__ void add_f32_to_bf16_k(const float* __restrict__ src, uint16_t* __restrict__ dst, float scale, size_t n) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) dst[i] = f32_to_bf16(bf16_to_f32(dst[i]) + scale * src[i]);
}

extern "C" __global__ void add_bf16_pair_to_f32_k(
    const uint16_t* __restrict__ a,
    const uint16_t* __restrict__ b,
    float* __restrict__ out,
    size_t n
) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) out[i] = bf16_to_f32(a[i]) + bf16_to_f32(b[i]);
}

extern "C" __global__ void scale_f32_k(float* __restrict__ x, float scale, size_t n) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) x[i] *= scale;
}

extern "C" __global__ void lora_dropout_bf16_k(
    const uint16_t* __restrict__ src,
    uint16_t* __restrict__ dst,
    size_t n,
    float drop_p,
    uint64_t seed
) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n) return;
    if (drop_p <= 0.0f) {
        dst[i] = src[i];
        return;
    }
    float keep = 1.0f - drop_p;
    float r = hash_u01(seed, i);
    dst[i] = (r < keep) ? f32_to_bf16(bf16_to_f32(src[i]) / keep) : 0u;
}

extern "C" __global__ void lora_dropout_f32_k(
    float* __restrict__ dx,
    size_t n,
    float drop_p,
    uint64_t seed
) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n || drop_p <= 0.0f) return;
    float keep = 1.0f - drop_p;
    float r = hash_u01(seed, i);
    dx[i] = (r < keep) ? (dx[i] / keep) : 0.0f;
}

// =====================================================================
// Embedding forward (BF16 -> F32 residual stream)
// =====================================================================
extern "C" __global__ void embd_fwd_bf16_to_f32(
    const uint16_t* __restrict__ embd,
    const int32_t* __restrict__ ids,
    float* __restrict__ out,
    int H,
    int T
) {
    int h = blockIdx.x * blockDim.x + threadIdx.x;
    int t = blockIdx.y;
    if (h >= H || t >= T) return;
    int tok = ids[t];
    out[(size_t)t * H + h] = bf16_to_f32(embd[(size_t)tok * H + h]);
}

// =====================================================================
// RMSNorm forward (F32 input, BF16 weight -> BF16 out + F32 inv_rms) & backward
// =====================================================================
extern "C" __global__ void rmsnorm_fwd_f32_to_bf16(
    const float* __restrict__ x,
    const uint16_t* __restrict__ w,
    uint16_t* __restrict__ y,
    float* __restrict__ inv_rms,
    int H,
    int T,
    float eps
) {
    int t = blockIdx.x;
    if (t >= T) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    const float* xr = x + (size_t)t * H;
    uint16_t* yr = y + (size_t)t * H;
    float ss = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float v = xr[i];
        ss += v * v;
    }
    ss = warp_sum(ss);
    __shared__ float smem[32];
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v / (float)H + eps);
    }
    __syncthreads();
    float inv = smem[0];
    if (tid == 0 && inv_rms) inv_rms[t] = inv;
    for (int i = tid; i < H; i += blockDim.x) {
        yr[i] = f32_to_bf16(xr[i] * inv * bf16_to_f32(w[i]));
    }
}

extern "C" __global__ void rmsnorm_bwd_f32(
    const float* __restrict__ dy,
    const float* __restrict__ x,
    const uint16_t* __restrict__ w,
    const float* __restrict__ inv_rms,
    float* __restrict__ dx,
    int H,
    int T,
    int add_to_dx
) {
    int t = blockIdx.x;
    if (t >= T) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    const float* dyr = dy + (size_t)t * H;
    const float* xr = x + (size_t)t * H;
    float* dxr = dx + (size_t)t * H;
    float inv = inv_rms[t];
    float dot = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float g = dyr[i] * bf16_to_f32(w[i]);
        dot += g * xr[i];
    }
    dot = warp_sum(dot);
    __shared__ float smem[32];
    if (lane == 0) smem[wid] = dot;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = v / (float)H;
    }
    __syncthreads();
    float mean_gx = smem[0];
    float coeff = inv * inv * mean_gx;
    for (int i = tid; i < H; i += blockDim.x) {
        float g = dyr[i] * bf16_to_f32(w[i]);
        float val = inv * (g - xr[i] * coeff);
        if (add_to_dx) dxr[i] += val;
        else dxr[i] = val;
    }
}

// =====================================================================
// Partial RoPE in-place on QKV [T, 6144] (Q: 16*256, K: 4*256, V: 4*256 untouched)
// Matches modeling_spark.py rotate_half in FP32 cast back to BF16.
// =====================================================================
extern "C" __global__ void rope_partial_qkv_inplace_bf16(
    uint16_t* __restrict__ qkv,
    int T,
    int rope_dim,
    float rope_theta,
    int inverse
) {
    int half = rope_dim >> 1;
    int d = threadIdx.x;
    int h = blockIdx.x; // 0..19 (0..15 = Q, 16..19 = K)
    int t = blockIdx.y;
    if (d >= half || h >= 20 || t >= T) return;
    uint16_t* vec = qkv + (size_t)t * 6144 + (size_t)h * 256;
    double inv_freq = 1.0 / pow((double)rope_theta, (double)(2 * d) / (double)rope_dim);
    double angle = (double)t * inv_freq;
    float c = (float)cos(angle);
    float s = (float)sin(angle);
    float x0 = bf16_to_f32(vec[d]);
    float x1 = bf16_to_f32(vec[d + half]);
    float y0, y1;
    if (!inverse) {
        y0 = x0 * c - x1 * s;
        y1 = x1 * c + x0 * s;
    } else {
        y0 = x0 * c + x1 * s;
        y1 = x1 * c - x0 * s;
    }
    vec[d] = f32_to_bf16(y0);
    vec[d + half] = f32_to_bf16(y1);
}

// =====================================================================
// Headwise sigmoid attention output gate: out = attn_raw * sigmoid(g)
// =====================================================================
extern "C" __global__ void attn_gate_mul_fwd_bf16(
    const uint16_t* __restrict__ attn_raw,
    const float* __restrict__ g_f32,
    uint16_t* __restrict__ out,
    int T
) {
    int d = threadIdx.x; // 0..255
    int h = blockIdx.x;  // 0..15
    int t = blockIdx.y;
    if (t >= T) return;
    float g = g_f32[(size_t)t * 16 + h];
    float sig = 1.0f / (1.0f + expf(-g));
    uint16_t sig_b = f32_to_bf16(sig);
    size_t idx = ((size_t)t * 16 + h) * 256 + d;
    out[idx] = f32_to_bf16(bf16_to_f32(attn_raw[idx]) * bf16_to_f32(sig_b));
}

extern "C" __global__ void attn_gate_mul_bwd_bf16(
    const uint16_t* __restrict__ dy,
    const uint16_t* __restrict__ attn_raw,
    const float* __restrict__ g_f32,
    uint16_t* __restrict__ d_attn_raw,
    float* __restrict__ d_g_f32,
    int T
) {
    int d = threadIdx.x; // 0..255
    int h = blockIdx.x;  // 0..15
    int t = blockIdx.y;
    if (t >= T) return;
    float g = g_f32[(size_t)t * 16 + h];
    float sig = 1.0f / (1.0f + expf(-g));
    float sig_b = bf16_to_f32(f32_to_bf16(sig));
    size_t idx = ((size_t)t * 16 + h) * 256 + d;
    float dyv = bf16_to_f32(dy[idx]);
    float av = bf16_to_f32(attn_raw[idx]);
    d_attn_raw[idx] = f32_to_bf16(dyv * sig_b);
    float part = dyv * av;
    part = warp_sum(part);
    __shared__ float smem[8];
    int wid = d >> 5;
    int lane = d & 31;
    if (lane == 0) smem[wid] = part;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < 8) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) {
            d_g_f32[(size_t)t * 16 + h] = v * sig * (1.0f - sig);
        }
    }
}

// =====================================================================
// Exact GeGLU (erff GELU) forward & backward
// =====================================================================
extern "C" __global__ void geglu_exact_fwd_bf16(
    const uint16_t* __restrict__ gate,
    const uint16_t* __restrict__ up,
    uint16_t* __restrict__ out,
    size_t n
) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n) return;
    float g = bf16_to_f32(gate[i]);
    float u = bf16_to_f32(up[i]);
    float gelu_g = 0.5f * g * (1.0f + erff(g * 0.7071067811865475f));
    out[i] = f32_to_bf16(gelu_g * u);
}

extern "C" __global__ void geglu_exact_bwd_bf16(
    const uint16_t* __restrict__ dy,
    const uint16_t* __restrict__ gate,
    const uint16_t* __restrict__ up,
    uint16_t* __restrict__ d_gate,
    uint16_t* __restrict__ d_up,
    size_t n
) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n) return;
    float g = bf16_to_f32(gate[i]);
    float u = bf16_to_f32(up[i]);
    float dv = bf16_to_f32(dy[i]);
    float cdf = 0.5f * (1.0f + erff(g * 0.7071067811865475f));
    float pdf = 0.3989422804014327f * expf(-0.5f * g * g);
    d_up[i] = f32_to_bf16(dv * (g * cdf));
    d_gate[i] = f32_to_bf16(dv * u * (cdf + g * pdf));
}

// =====================================================================
// FlashAttention-2 style tiled online SDPA forward (D=256, GQA 4:1)
// O(T) VRAM, causal + optional sliding_window (window <= 0 means full causal).
// grid = (ceil(T/4), 16, 1), block = (128, 1, 1) -> 4 warps = 4 Q rows per head.
// =====================================================================
extern "C" __global__ void flash_sdpa_gqa_fwd_bf16(
    const uint16_t* __restrict__ qkv,
    uint16_t* __restrict__ out_raw,
    float* __restrict__ lse,
    int T,
    int window
) {
    const int wid = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int q_idx = blockIdx.x * 4 + wid;
    const int h = blockIdx.y;
    const int kvh = h >> 2;
    const int q_end = min(T, (int)(blockIdx.x * 4 + 4));
    const int q_start = (int)(blockIdx.x * 4);
    const float scale = 0.0625f; // 1 / sqrt(256)

    float q_r[8];
    float o_r[8];
    #pragma unroll
    for (int k = 0; k < 8; ++k) {
        o_r[k] = 0.0f;
        if (q_idx < T) {
            q_r[k] = bf16_to_f32(qkv[(size_t)q_idx * 6144 + (size_t)h * 256 + (k * 32 + lane)]) * scale;
        } else {
            q_r[k] = 0.0f;
        }
    }
    float m = -1e30f;
    float l = 0.0f;

    const int j_lo = (window > 0) ? max(0, q_start - window + 1) : 0;
    const int j_hi = q_end;
    const int TILE_N = 8;
    __shared__ uint16_t k_smem[TILE_N][256];
    __shared__ uint16_t v_smem[TILE_N][256];

    for (int j0 = j_lo; j0 < j_hi; j0 += TILE_N) {
        int tn = min(TILE_N, j_hi - j0);
        for (int idx = threadIdx.x; idx < tn * 256; idx += 128) {
            int jj = idx >> 8;
            int dd = idx & 255;
            size_t base = (size_t)(j0 + jj) * 6144;
            k_smem[jj][dd] = qkv[base + 4096 + (size_t)kvh * 256 + dd];
            v_smem[jj][dd] = qkv[base + 5120 + (size_t)kvh * 256 + dd];
        }
        __syncthreads();
        if (q_idx < T) {
            for (int jj = 0; jj < tn; ++jj) {
                int j = j0 + jj;
                if (j > q_idx) break;
                if (window > 0 && q_idx - j >= window) continue;
                float s = 0.0f;
                #pragma unroll
                for (int k = 0; k < 8; ++k) {
                    s += q_r[k] * bf16_to_f32(k_smem[jj][k * 32 + lane]);
                }
                s = warp_sum(s);
                s = __shfl_sync(0xffffffffu, s, 0);
                float m_new = fmaxf(m, s);
                float alpha = (l > 0.0f) ? expf(m - m_new) : 0.0f;
                float beta = expf(s - m_new);
                l = l * alpha + beta;
                m = m_new;
                #pragma unroll
                for (int k = 0; k < 8; ++k) {
                    o_r[k] = o_r[k] * alpha + beta * bf16_to_f32(v_smem[jj][k * 32 + lane]);
                }
            }
        }
        __syncthreads();
    }

    if (q_idx < T) {
        float inv_l = (l > 0.0f) ? (1.0f / l) : 0.0f;
        uint16_t* dst = out_raw + ((size_t)q_idx * 16 + h) * 256;
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            dst[k * 32 + lane] = f32_to_bf16(o_r[k] * inv_l);
        }
        if (lane == 0) {
            lse[(size_t)h * T + q_idx] = (l > 0.0f) ? (m + logf(l)) : -1e30f;
        }
    }
}

// =====================================================================
// FlashAttention-2 style tiled online SDPA backward (D=256, GQA 4:1)
// Recomputes P on the fly; accumulates dQ in regs, dK/dV via smem+global atomicAdd.
// grid = (ceil(T/4), 16, 1), block = (128, 1, 1).
// =====================================================================
extern "C" __global__ void flash_sdpa_gqa_bwd_bf16(
    const uint16_t* __restrict__ qkv,
    const uint16_t* __restrict__ out_raw,
    const uint16_t* __restrict__ d_out_raw,
    const float* __restrict__ lse,
    float* __restrict__ dqkv_f32,
    int T,
    int window
) {
    const int wid = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int q_idx = blockIdx.x * 4 + wid;
    const int h = blockIdx.y;
    const int kvh = h >> 2;
    const int q_end = min(T, (int)(blockIdx.x * 4 + 4));
    const int q_start = (int)(blockIdx.x * 4);
    const float scale = 0.0625f;

    float q_r[8];
    float do_r[8];
    float dq_r[8];
    float delta = 0.0f;
    float lse_i = -1e30f;
    #pragma unroll
    for (int k = 0; k < 8; ++k) {
        dq_r[k] = 0.0f;
        if (q_idx < T) {
            int dd = k * 32 + lane;
            q_r[k] = bf16_to_f32(qkv[(size_t)q_idx * 6144 + (size_t)h * 256 + dd]) * scale;
            float dov = bf16_to_f32(d_out_raw[((size_t)q_idx * 16 + h) * 256 + dd]);
            float ov = bf16_to_f32(out_raw[((size_t)q_idx * 16 + h) * 256 + dd]);
            do_r[k] = dov;
            delta += dov * ov;
        } else {
            q_r[k] = 0.0f;
            do_r[k] = 0.0f;
        }
    }
    delta = warp_sum(delta);
    delta = __shfl_sync(0xffffffffu, delta, 0);
    if (q_idx < T) lse_i = lse[(size_t)h * T + q_idx];

    const int j_lo = (window > 0) ? max(0, q_start - window + 1) : 0;
    const int j_hi = q_end;
    const int TILE_N = 8;
    __shared__ uint16_t k_smem[TILE_N][256];
    __shared__ uint16_t v_smem[TILE_N][256];
    __shared__ float dk_smem[TILE_N][256];
    __shared__ float dv_smem[TILE_N][256];

    for (int j0 = j_lo; j0 < j_hi; j0 += TILE_N) {
        int tn = min(TILE_N, j_hi - j0);
        for (int idx = threadIdx.x; idx < tn * 256; idx += 128) {
            int jj = idx >> 8;
            int dd = idx & 255;
            size_t base = (size_t)(j0 + jj) * 6144;
            k_smem[jj][dd] = qkv[base + 4096 + (size_t)kvh * 256 + dd];
            v_smem[jj][dd] = qkv[base + 5120 + (size_t)kvh * 256 + dd];
            dk_smem[jj][dd] = 0.0f;
            dv_smem[jj][dd] = 0.0f;
        }
        __syncthreads();
        if (q_idx < T) {
            for (int jj = 0; jj < tn; ++jj) {
                int j = j0 + jj;
                if (j > q_idx) break;
                if (window > 0 && q_idx - j >= window) continue;
                float s = 0.0f;
                float dp = 0.0f;
                #pragma unroll
                for (int k = 0; k < 8; ++k) {
                    int dd = k * 32 + lane;
                    s += q_r[k] * bf16_to_f32(k_smem[jj][dd]);
                    dp += do_r[k] * bf16_to_f32(v_smem[jj][dd]);
                }
                s = __shfl_sync(0xffffffffu, warp_sum(s), 0);
                dp = __shfl_sync(0xffffffffu, warp_sum(dp), 0);
                float p = expf(s - lse_i);
                float ds_noscale = p * (dp - delta);
                float dq_coeff = ds_noscale * scale;
                #pragma unroll
                for (int k = 0; k < 8; ++k) {
                    int dd = k * 32 + lane;
                    dq_r[k] += dq_coeff * bf16_to_f32(k_smem[jj][dd]);
                    atomicAdd(&dk_smem[jj][dd], ds_noscale * q_r[k]);
                    atomicAdd(&dv_smem[jj][dd], p * do_r[k]);
                }
            }
        }
        __syncthreads();
        for (int idx = threadIdx.x; idx < tn * 256; idx += 128) {
            int jj = idx >> 8;
            int dd = idx & 255;
            size_t base = (size_t)(j0 + jj) * 6144;
            float dk_v = dk_smem[jj][dd];
            float dv_v = dv_smem[jj][dd];
            if (dk_v != 0.0f) atomicAdd(&dqkv_f32[base + 4096 + (size_t)kvh * 256 + dd], dk_v);
            if (dv_v != 0.0f) atomicAdd(&dqkv_f32[base + 5120 + (size_t)kvh * 256 + dd], dv_v);
        }
        __syncthreads();
    }

    if (q_idx < T) {
        float* dst = dqkv_f32 + (size_t)q_idx * 6144 + (size_t)h * 256;
        #pragma unroll
        for (int k = 0; k < 8; ++k) {
            dst[k * 32 + lane] = dq_r[k];
        }
    }
}

// =====================================================================
// Gather / Scatter rows for chunked masked cross-entropy
// =====================================================================
extern "C" __global__ void gather_rows_bf16(
    const uint16_t* __restrict__ src,
    const int32_t* __restrict__ row_indices,
    uint16_t* __restrict__ dst,
    int H,
    int C
) {
    int h = blockIdx.x * blockDim.x + threadIdx.x;
    int c = blockIdx.y;
    if (h >= H || c >= C) return;
    int r = row_indices[c];
    dst[(size_t)c * H + h] = src[(size_t)r * H + h];
}

extern "C" __global__ void scatter_rows_bf16_to_f32(
    const uint16_t* __restrict__ src,
    const int32_t* __restrict__ row_indices,
    float* __restrict__ dst,
    int H,
    int C
) {
    int h = blockIdx.x * blockDim.x + threadIdx.x;
    int c = blockIdx.y;
    if (h >= H || c >= C) return;
    int r = row_indices[c];
    dst[(size_t)r * H + h] = bf16_to_f32(src[(size_t)c * H + h]);
}

extern "C" __global__ void ce_softmax_fwd_bwd_f32(
    float* __restrict__ logits,
    const int32_t* __restrict__ targets,
    float* __restrict__ row_losses,
    int V,
    int C,
    float grad_scale
) {
    int c = blockIdx.x;
    if (c >= C) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    float* row = logits + (size_t)c * V;
    int target = targets[c];

    float lmax = -1e30f;
    for (int i = tid; i < V; i += blockDim.x) {
        lmax = fmaxf(lmax, row[i]);
    }
    lmax = warp_max(lmax);
    __shared__ float smem[32];
    if (lane == 0) smem[wid] = lmax;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : -1e30f;
        v = warp_max(v);
        if (lane == 0) smem[0] = v;
    }
    __syncthreads();
    float m = smem[0];

    float lsum = 0.0f;
    for (int i = tid; i < V; i += blockDim.x) {
        float e = expf(row[i] - m);
        row[i] = e;
        lsum += e;
    }
    lsum = warp_sum(lsum);
    if (lane == 0) smem[wid] = lsum;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = v;
    }
    __syncthreads();
    float s = smem[0];
    float inv_s = 1.0f / s;
    if (tid == 0) {
        float p_tgt = row[target] * inv_s;
        row_losses[c] = -logf(fmaxf(p_tgt, 1e-30f));
    }
    for (int i = tid; i < V; i += blockDim.x) {
        float p = row[i] * inv_s;
        if (i == target) p -= 1.0f;
        row[i] = p * grad_scale;
    }
}

// Guided loss: weighted CE + optional multi-token unlikelihood + optional full-vocab KL.
// kl_mode: 0 = none, 1 = forward KL(q || p), 2 = reverse KL(p || q), where q = softmax(ref_logits).
// forb_ids is flat [C, max_forb] with -1 padding and max_forb <= 16.
extern "C" __global__ void ce_guided_fwd_bwd_f32(
    float* __restrict__ logits,
    const float* __restrict__ ref_logits,
    const int32_t* __restrict__ targets,
    const int32_t* __restrict__ forb_ids,
    int max_forb,
    const float* __restrict__ row_ce_scales,
    const float* __restrict__ row_kl_scales,
    const float* __restrict__ row_ul_scales,
    float* __restrict__ row_ce_losses,
    float* __restrict__ row_kl_losses,
    float* __restrict__ row_ul_losses,
    int V,
    int C,
    int kl_mode
) {
    int c = blockIdx.x;
    if (c >= C) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;

    float* row = logits + (size_t)c * V;
    int target = targets[c];
    float ce_s = row_ce_scales[c];
    float kl_s = row_kl_scales[c];
    float ul_s = row_ul_scales[c];
    int use_kl = (kl_mode != 0 && ref_logits != nullptr);
    const float* ref_row = use_kl ? (ref_logits + (size_t)c * V) : nullptr;
    const int32_t* forb_row = (forb_ids != nullptr && max_forb > 0) ? (forb_ids + (size_t)c * max_forb) : nullptr;
    int mf = (max_forb > 16) ? 16 : max_forb;

    __shared__ float smem_p[32];
    __shared__ float smem_q[32];
    __shared__ float smem_lse_p;
    __shared__ float smem_lse_q;
    __shared__ float smem_kl;
    __shared__ float smem_ul_sum;
    __shared__ float smem_pb[16];

    // Pass 1: row maxima
    float lmax_p = -1e30f;
    float lmax_q = -1e30f;
    for (int i = tid; i < V; i += blockDim.x) {
        lmax_p = fmaxf(lmax_p, row[i]);
        if (use_kl) lmax_q = fmaxf(lmax_q, ref_row[i]);
    }
    lmax_p = warp_max(lmax_p);
    if (lane == 0) smem_p[wid] = lmax_p;
    if (use_kl) {
        lmax_q = warp_max(lmax_q);
        if (lane == 0) smem_q[wid] = lmax_q;
    }
    __syncthreads();
    if (wid == 0) {
        float vp = (lane < nwarps) ? smem_p[lane] : -1e30f;
        vp = warp_max(vp);
        if (lane == 0) smem_p[0] = vp;
        if (use_kl) {
            float vq = (lane < nwarps) ? smem_q[lane] : -1e30f;
            vq = warp_max(vq);
            if (lane == 0) smem_q[0] = vq;
        }
    }
    __syncthreads();
    float m_p = smem_p[0];
    float m_q = use_kl ? smem_q[0] : 0.0f;

    // Pass 2: logsumexp denominators without clobbering row[]
    float lsum_p = 0.0f;
    float lsum_q = 0.0f;
    for (int i = tid; i < V; i += blockDim.x) {
        lsum_p += expf(row[i] - m_p);
        if (use_kl) lsum_q += expf(ref_row[i] - m_q);
    }
    lsum_p = warp_sum(lsum_p);
    if (lane == 0) smem_p[wid] = lsum_p;
    if (use_kl) {
        lsum_q = warp_sum(lsum_q);
        if (lane == 0) smem_q[wid] = lsum_q;
    }
    __syncthreads();
    if (wid == 0) {
        float vp = (lane < nwarps) ? smem_p[lane] : 0.0f;
        vp = warp_sum(vp);
        if (lane == 0) smem_lse_p = m_p + logf(fmaxf(vp, 1e-30f));
        if (use_kl) {
            float vq = (lane < nwarps) ? smem_q[lane] : 0.0f;
            vq = warp_sum(vq);
            if (lane == 0) smem_lse_q = m_q + logf(fmaxf(vq, 1e-30f));
        }
    }
    __syncthreads();
    float lse_p = smem_lse_p;
    float lse_q = use_kl ? smem_lse_q : 0.0f;

    if (tid == 0) {
        row_ce_losses[c] = lse_p - row[target];
        float ul_loss = 0.0f;
        float ul_sum = 0.0f;
        if (forb_row != nullptr) {
            for (int k = 0; k < mf; ++k) {
                int b = forb_row[k];
                if (b < 0 || b >= V || b == target) {
                    smem_pb[k] = 0.0f;
                    continue;
                }
                bool dup = false;
                for (int j = 0; j < k; ++j) {
                    if (forb_row[j] == b) {
                        dup = true;
                        break;
                    }
                }
                if (dup) {
                    smem_pb[k] = 0.0f;
                    continue;
                }
                float p_b = expf(row[b] - lse_p);
                float denom = fmaxf(1.0f - p_b, 1e-5f);
                smem_pb[k] = p_b;
                ul_loss += -logf(denom);
                ul_sum += p_b / denom;
            }
        }
        smem_ul_sum = ul_sum;
        row_ul_losses[c] = ul_loss;
        if (!use_kl) {
            smem_kl = 0.0f;
            row_kl_losses[c] = 0.0f;
        }
    }

    // Pass 3: exact KL divergence
    if (use_kl) {
        float kl_acc = 0.0f;
        if (kl_mode == 1) {
            for (int i = tid; i < V; i += blockDim.x) {
                float r_logp = ref_row[i] - lse_q;
                float p_logp = row[i] - lse_p;
                float q_i = expf(r_logp);
                if (q_i > 0.0f) kl_acc += q_i * (r_logp - p_logp);
            }
        } else if (kl_mode == 2) {
            for (int i = tid; i < V; i += blockDim.x) {
                float r_logp = ref_row[i] - lse_q;
                float p_logp = row[i] - lse_p;
                float p_i = expf(p_logp);
                if (p_i > 0.0f) kl_acc += p_i * (p_logp - r_logp);
            }
        }
        kl_acc = warp_sum(kl_acc);
        if (lane == 0) smem_p[wid] = kl_acc;
        __syncthreads();
        if (wid == 0) {
            float v = (lane < nwarps) ? smem_p[lane] : 0.0f;
            v = warp_sum(v);
            if (lane == 0) {
                smem_kl = v;
                row_kl_losses[c] = v;
            }
        }
    }
    __syncthreads();

    if (ce_s == 0.0f && kl_s == 0.0f && ul_s == 0.0f) {
        for (int i = tid; i < V; i += blockDim.x) {
            row[i] = 0.0f;
        }
        return;
    }

    float kl_val = use_kl ? smem_kl : 0.0f;
    float ul_sum = smem_ul_sum;

    // Pass 4: combined gradient written in-place into row[]
    for (int i = tid; i < V; i += blockDim.x) {
        float z = row[i];
        float p_logp = z - lse_p;
        float p_i = expf(p_logp);
        float g = (p_i - (i == target ? 1.0f : 0.0f)) * ce_s;
        if (use_kl && kl_s != 0.0f) {
            float r_logp = ref_row[i] - lse_q;
            if (kl_mode == 1) {
                float q_i = expf(r_logp);
                g += kl_s * (p_i - q_i);
            } else if (kl_mode == 2 && p_i > 0.0f) {
                g += kl_s * p_i * ((p_logp - r_logp) - kl_val);
            }
        }
        if (ul_s != 0.0f && ul_sum != 0.0f) {
            g -= ul_s * ul_sum * p_i;
        }
        row[i] = g;
    }
    __syncthreads();

    if (tid == 0 && ul_s != 0.0f && forb_row != nullptr) {
        for (int k = 0; k < mf; ++k) {
            int b = forb_row[k];
            if (b < 0 || b >= V || b == target) continue;
            bool dup = false;
            for (int j = 0; j < k; ++j) {
                if (forb_row[j] == b) {
                    dup = true;
                    break;
                }
            }
            if (dup) continue;
            float p_b = smem_pb[k];
            float denom = fmaxf(1.0f - p_b, 1e-5f);
            row[b] += ul_s * (p_b / denom);
        }
    }
}

// =====================================================================
// Optimizer helpers: grad norm squared, AdamW step + BF16 mirror update
// =====================================================================
extern "C" __global__ void grad_norm_sq_f32(
    const float* __restrict__ g,
    float* __restrict__ out_sum,
    size_t n
) {
    float acc = 0.0f;
    for (size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x; i < n; i += (size_t)gridDim.x * blockDim.x) {
        float v = g[i];
        acc += v * v;
    }
    acc = warp_sum(acc);
    __shared__ float smem[32];
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    if (lane == 0) smem[wid] = acc;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) atomicAdd(out_sum, v);
    }
}

extern "C" __global__ void adamw_step_f32_bf16(
    float* __restrict__ p,
    uint16_t* __restrict__ p_bf16,
    float* __restrict__ g,
    float* __restrict__ m,
    float* __restrict__ v,
    size_t n,
    float lr,
    float beta1,
    float beta2,
    float eps,
    float wd,
    float bc1_inv,
    float bc2_inv,
    float grad_scale
) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n) return;
    float gv = g[i] * grad_scale;
    float mv = beta1 * m[i] + (1.0f - beta1) * gv;
    float vv = beta2 * v[i] + (1.0f - beta2) * gv * gv;
    m[i] = mv;
    v[i] = vv;
    float pv = p[i];
    if (wd > 0.0f) pv *= (1.0f - lr * wd);
    float m_hat = mv * bc1_inv;
    float v_hat = vv * bc2_inv;
    pv -= lr * m_hat / (sqrtf(v_hat) + eps);
    p[i] = pv;
    p_bf16[i] = f32_to_bf16(pv);
    g[i] = 0.0f;
}
