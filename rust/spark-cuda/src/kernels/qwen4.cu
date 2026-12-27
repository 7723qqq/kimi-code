// Native Qwen4-35B-A3B FP4-Local kernels for Ada sm_89.
// Compiled standalone via NVRTC (precise math).

typedef unsigned char uint8_t;
typedef unsigned short uint16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;
typedef long long int64_t;

__device__ __forceinline__ float bf16f(uint16_t b) {
    return __uint_as_float(((uint32_t)b) << 16);
}

__device__ __forceinline__ uint16_t f2bf(float f) {
    uint16_t out;
    asm volatile("cvt.rn.bf16.f32 %0, %1;" : "=h"(out) : "f"(f));
    return out;
}

__device__ __forceinline__ float sigmoidf(float x) {
    return 1.0f / (1.0f + expf(-x));
}

__device__ __forceinline__ float siluf(float x) {
    return x * sigmoidf(x);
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

__device__ __forceinline__ float block_reduce_sum(float v, float* red) {
    int lane = threadIdx.x & 31;
    int wid = threadIdx.x >> 5;
    v = warp_sum(v);
    if (lane == 0) red[wid] = v;
    __syncthreads();
    int nw = (blockDim.x + 31) >> 5;
    float r = (threadIdx.x < nw) ? red[threadIdx.x] : 0.0f;
    if (threadIdx.x < 32) {
        r = warp_sum(r);
        if (threadIdx.x == 0) red[0] = r;
    }
    __syncthreads();
    float out = red[0];
    __syncthreads();
    return out;
}

__device__ __forceinline__ float block_reduce_max(float v, float* red) {
    int lane = threadIdx.x & 31;
    int wid = threadIdx.x >> 5;
    v = warp_max(v);
    if (lane == 0) red[wid] = v;
    __syncthreads();
    int nw = (blockDim.x + 31) >> 5;
    float r = (threadIdx.x < nw) ? red[threadIdx.x] : -1e30f;
    if (threadIdx.x < 32) {
        r = warp_max(r);
        if (threadIdx.x == 0) red[0] = r;
    }
    __syncthreads();
    float out = red[0];
    __syncthreads();
    return out;
}

__device__ __forceinline__ float e4m3f(uint8_t b) {
    uint32_t s = (b >> 7) & 1u;
    uint32_t e = (b >> 3) & 15u;
    uint32_t m = b & 7u;
    float v;
    if (e == 0) {
        v = (float)m * (1.0f / 512.0f);
    } else {
        uint32_t bits = ((e + 120u) << 23) | (m << 20);
        v = __uint_as_float(bits);
    }
    return s ? -v : v;
}

__device__ __forceinline__ float ue8m0f(uint8_t e) {
    if (e == 0) return 5.877471754111438e-39f;
    return __uint_as_float(((uint32_t)e) << 23);
}

__device__ __forceinline__ float fp4f(uint32_t v) {
    uint32_t e = (v >> 1) & 3u;
    uint32_t m = v & 1u;
    float mag;
    if (e == 0) mag = m ? 0.5f : 0.0f;
    else if (e == 1) mag = m ? 1.5f : 1.0f;
    else if (e == 2) mag = m ? 3.0f : 2.0f;
    else mag = m ? 6.0f : 4.0f;
    return (v & 8u) ? -mag : mag;
}

__device__ __forceinline__ float fp4_fast(uint32_t v) {
    uint32_t m = v & 7u;
    uint32_t bits = (m == 0u) ? 0u : (m == 1u) ? 0x3f000000u : ((((m >> 1) + 126u) << 23) | ((m & 1u) << 22));
    bits |= (v & 8u) << 28;
    return __uint_as_float(bits);
}

extern "C" __global__ void dequant_mxfp8_bf16(
    const uint8_t* __restrict__ w,
    const uint8_t* __restrict__ s,
    uint16_t* __restrict__ out,
    int n_rows, int K
) {
    int64_t total = (int64_t)n_rows * (int64_t)K;
    int64_t stride = (int64_t)gridDim.x * blockDim.x;
    for (int64_t idx = (int64_t)blockIdx.x * blockDim.x + threadIdx.x; idx < total; idx += stride) {
        int64_t row = idx / K;
        int64_t col = idx - row * K;
        float sc = ue8m0f(s[row * (K / 32) + (col >> 5)]);
        out[idx] = f2bf(e4m3f(w[idx]) * sc);
    }
}

extern "C" __global__ void dequant_nvfp4_bf16(
    const uint8_t* __restrict__ w,
    const uint8_t* __restrict__ s,
    float gscale,
    uint16_t* __restrict__ out,
    int n_rows, int K
) {
    int64_t total = (int64_t)n_rows * (int64_t)K;
    int64_t stride = (int64_t)gridDim.x * blockDim.x;
    for (int64_t idx = (int64_t)blockIdx.x * blockDim.x + threadIdx.x; idx < total; idx += stride) {
        int64_t row = idx / K;
        int64_t col = idx - row * K;
        int64_t byte_idx = row * (K / 2) + (col >> 1);
        uint8_t byte = w[byte_idx];
        uint8_t nib = (col & 1) ? (byte >> 4) : (byte & 15);
        float sc = e4m3f(s[row * (K / 16) + (col >> 4)]);
        out[idx] = f2bf(fp4f(nib) * sc * gscale);
    }
}

extern "C" __global__ void cast_f32_to_bf16_k(const float* __restrict__ src, uint16_t* __restrict__ dst, int n) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) dst[i] = f2bf(src[i]);
}

extern "C" __global__ void emb_lookup_repeat(
    const uint16_t* __restrict__ table,
    uint16_t* __restrict__ out,
    int id, int H, int repeat
) {
    int col = blockIdx.x * blockDim.x + threadIdx.x;
    if (col >= H) return;
    uint16_t v = table[(size_t)id * H + col];
    for (int r = 0; r < repeat; r++) out[(size_t)r * H + col] = v;
}

extern "C" __global__ void norm_zero_group_bf16(
    const uint16_t* __restrict__ x,
    const float* __restrict__ w,
    uint16_t* __restrict__ out,
    int M, int groups, int gsize, float eps
) {
    int g = blockIdx.x;
    int m = blockIdx.y;
    int tid = threadIdx.x;
    __shared__ float red[32];
    const uint16_t* xr = x + ((size_t)m * groups + g) * gsize;
    float ss = 0.0f;
    for (int i = tid; i < gsize; i += blockDim.x) {
        float v = bf16f(xr[i]);
        ss += v * v;
    }
    float sum = block_reduce_sum(ss, red);
    float inv = rsqrtf(sum / (float)gsize + eps);
    uint16_t* orow = out + ((size_t)m * groups + g) * gsize;
    const float* wg = w + (size_t)g * gsize;
    for (int i = tid; i < gsize; i += blockDim.x) {
        float v = bf16f(xr[i]) * inv * (1.0f + wg[i]);
        orow[i] = f2bf(v);
    }
}

extern "C" __global__ void norm_zero_head_bf16(
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ w,
    uint16_t* __restrict__ out,
    int groups, int gsize, float eps
) {
    int g = blockIdx.x;
    int tid = threadIdx.x;
    __shared__ float red[32];
    const uint16_t* xr = x + (size_t)g * gsize;
    float v = (tid < gsize) ? bf16f(xr[tid]) : 0.0f;
    float sum = block_reduce_sum(v * v, red);
    float inv = rsqrtf(sum / (float)gsize + eps);
    if (tid < gsize) {
        float y = bf16f(xr[tid]) * inv * (1.0f + bf16f(w[tid]));
        out[(size_t)g * gsize + tid] = f2bf(y);
    }
}

extern "C" __global__ void silu_mul_bf16(
    const uint16_t* __restrict__ g,
    const uint16_t* __restrict__ u,
    uint16_t* __restrict__ out,
    int n
) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        out[i] = f2bf(siluf(bf16f(g[i])) * bf16f(u[i]));
    }
}

extern "C" __global__ void silu_div_bf16(
    const uint16_t* __restrict__ x,
    uint16_t* __restrict__ out,
    int n, float div
) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        out[i] = f2bf(siluf(bf16f(x[i]) / div));
    }
}

extern "C" __global__ void sigmoid_scale_vec(
    const uint16_t* __restrict__ x,
    float* __restrict__ out,
    int n, float mul, float div
) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        out[i] = mul * sigmoidf(bf16f(x[i]) / div);
    }
}

extern "C" __global__ void scale_by_sigmoid_bf16(
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ logit,
    uint16_t* __restrict__ out,
    int n
) {
    float g = sigmoidf(bf16f(logit[0]));
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        out[i] = f2bf(bf16f(x[i]) * g);
    }
}

extern "C" __global__ void hc_combine(
    const uint16_t* __restrict__ hyper_norm,
    const uint16_t* __restrict__ hc_up,
    uint16_t* __restrict__ mixed,
    int hc, int H
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= H) return;
    float acc = 0.0f;
    for (int s = 0; s < hc; s++) {
        float w = sigmoidf(bf16f(hc_up[(size_t)s * H + i]));
        acc += w * bf16f(hyper_norm[(size_t)s * H + i]);
    }
    mixed[i] = f2bf(acc / (float)hc);
}

extern "C" __global__ void inject_hyper(
    const uint16_t* __restrict__ hyper_input,
    const uint16_t* __restrict__ block_out,
    const float* __restrict__ inj_w,
    uint16_t* __restrict__ out,
    int hc, int H
) {
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    int total = hc * H;
    if (idx >= total) return;
    int s = idx / H;
    int i = idx - s * H;
    float v = bf16f(hyper_input[idx]) + bf16f(block_out[i]) * inj_w[s];
    out[idx] = f2bf(v);
}

extern "C" __global__ void ple_gate_kernel(
    const uint16_t* __restrict__ key_norm,
    const uint16_t* __restrict__ query_norm,
    const uint16_t* __restrict__ value,
    uint16_t* __restrict__ gated_out,
    int hc, int H, float inv_sqrt_h
) {
    int s = blockIdx.x;
    int tid = threadIdx.x;
    __shared__ float red[32];
    const uint16_t* kn = key_norm + (size_t)s * H;
    const uint16_t* qn = query_norm + (size_t)s * H;
    float dot = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        dot += bf16f(kn[i]) * bf16f(qn[i]);
    }
    dot = block_reduce_sum(dot, red) * inv_sqrt_h;
    float gate = (dot == 0.0f) ? 0.0f : copysignf(sqrtf(fmaxf(fabsf(dot), 1e-6f)), dot);
    float g = sigmoidf(gate);
    uint16_t* orow = gated_out + (size_t)s * H;
    for (int i = tid; i < H; i += blockDim.x) {
        orow[i] = f2bf(g * bf16f(value[i]));
    }
}

extern "C" __global__ void ple_conv_step(
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ w,
    uint16_t* __restrict__ state,
    const uint16_t* __restrict__ gated,
    uint16_t* __restrict__ out,
    int C
) {
    int c = blockIdx.x * blockDim.x + threadIdx.x;
    if (c >= C) return;
    float acc = 0.0f;
    acc += bf16f(w[c * 4 + 0]) * bf16f(state[0 * C + c]);
    acc += bf16f(w[c * 4 + 1]) * bf16f(state[3 * C + c]);
    acc += bf16f(w[c * 4 + 2]) * bf16f(state[6 * C + c]);
    acc += bf16f(w[c * 4 + 3]) * bf16f(x[c]);
    out[c] = f2bf(siluf(acc) + bf16f(gated[c]));
    for (int i = 0; i < 8; i++) state[i * C + c] = state[(i + 1) * C + c];
    state[8 * C + c] = x[c];
}

extern "C" __global__ void add_bf16(
    const uint16_t* __restrict__ a,
    const uint16_t* __restrict__ b,
    uint16_t* __restrict__ out,
    int n
) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        out[i] = f2bf(bf16f(a[i]) + bf16f(b[i]));
    }
}

extern "C" __global__ void copy_u16(
    const uint16_t* __restrict__ src,
    uint16_t* __restrict__ dst,
    int n
) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) dst[i] = src[i];
}

extern "C" __global__ void gdn_conv_step(
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ w,
    uint16_t* __restrict__ state,
    uint16_t* __restrict__ out,
    int C
) {
    int c = blockIdx.x * blockDim.x + threadIdx.x;
    if (c >= C) return;
    float acc = 0.0f;
    acc += bf16f(w[c * 4 + 0]) * bf16f(state[0 * C + c]);
    acc += bf16f(w[c * 4 + 1]) * bf16f(state[1 * C + c]);
    acc += bf16f(w[c * 4 + 2]) * bf16f(state[2 * C + c]);
    acc += bf16f(w[c * 4 + 3]) * bf16f(x[c]);
    out[c] = f2bf(siluf(acc));
    state[0 * C + c] = state[1 * C + c];
    state[1 * C + c] = state[2 * C + c];
    state[2 * C + c] = x[c];
}

extern "C" __global__ void gdn_prep(
    const uint16_t* __restrict__ a,
    const uint16_t* __restrict__ b,
    const uint16_t* __restrict__ A_log,
    const uint16_t* __restrict__ dt_bias,
    float* __restrict__ beta,
    float* __restrict__ decay,
    int nh
) {
    int h = threadIdx.x;
    if (h >= nh) return;
    float sig = sigmoidf(bf16f(b[h]));
    beta[h] = bf16f(f2bf(sig));
    float x = bf16f(a[h]) + bf16f(dt_bias[h]);
    float sp = (x > 20.0f) ? x : log1pf(expf(x));
    float g = -expf(bf16f(A_log[h])) * sp;
    decay[h] = expf(g);
}

extern "C" __global__ void gdn_step(
    const uint16_t* __restrict__ qkv,
    const uint16_t* __restrict__ a,
    const uint16_t* __restrict__ b,
    const uint16_t* __restrict__ A_log,
    const uint16_t* __restrict__ dt_bias,
    const uint16_t* __restrict__ z,
    const uint16_t* __restrict__ norm_w,
    float* __restrict__ state,
    uint16_t* __restrict__ out,
    int nk, int nv, int dim, float eps
) {
    int h = blockIdx.x;
    int tid = threadIdx.x;
    int rep = nv / nk;
    int hk = h / rep;
    __shared__ float qf[128];
    __shared__ float kf[128];
    __shared__ float red[32];
    __shared__ float sh_beta;
    __shared__ float sh_decay;
    if (tid == 0) {
        float sig = sigmoidf(bf16f(b[h]));
        sh_beta = bf16f(f2bf(sig));
        float x = bf16f(a[h]) + bf16f(dt_bias[h]);
        float sp = (x > 20.0f) ? x : log1pf(expf(x));
        float g = -expf(bf16f(A_log[h])) * sp;
        sh_decay = expf(g);
    }
    float qv = bf16f(qkv[(size_t)hk * dim + tid]);
    float kv = bf16f(qkv[(size_t)nk * dim + (size_t)hk * dim + tid]);
    float sq = block_reduce_sum(qv * qv, red);
    float sk = block_reduce_sum(kv * kv, red);
    float iq = rsqrtf(sq + 1e-6f) * rsqrtf((float)dim);
    float ik = rsqrtf(sk + 1e-6f);
    qf[tid] = qv * iq;
    kf[tid] = kv * ik;
    __syncthreads();

    float* st = state + (size_t)h * dim * dim;
    float dec = sh_decay;
    float bt = sh_beta;
    float vv = bf16f(qkv[(size_t)2 * nk * dim + (size_t)h * dim + tid]);
    float kvmem = 0.0f;
    for (int k = 0; k < dim; k++) {
        size_t idx = (size_t)k * dim + tid;
        float s = st[idx] * dec;
        st[idx] = s;
        kvmem += s * kf[k];
    }
    float delta = (vv - kvmem) * bt;
    float ov = 0.0f;
    for (int k = 0; k < dim; k++) {
        size_t idx = (size_t)k * dim + tid;
        float s = st[idx] + kf[k] * delta;
        st[idx] = s;
        ov += s * qf[k];
    }
    uint16_t ovb = f2bf(ov);
    float xb = bf16f(ovb);
    float ss = block_reduce_sum(xb * xb, red);
    float inv = rsqrtf(ss / (float)dim + eps);
    float y = xb * inv;
    float yb = bf16f(f2bf(y));
    float prod = bf16f(f2bf(yb * bf16f(norm_w[tid])));
    float gg = sigmoidf(bf16f(z[(size_t)h * dim + tid]));
    out[(size_t)h * dim + tid] = f2bf(prod * gg);
}

extern "C" __global__ void gdn_norm_gate(
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ z,
    const uint16_t* __restrict__ w,
    uint16_t* __restrict__ out,
    int nh, int dim, float eps
) {
    int h = blockIdx.x;
    int tid = threadIdx.x;
    __shared__ float red[32];
    float xv = bf16f(x[(size_t)h * dim + tid]);
    float ss = block_reduce_sum(xv * xv, red);
    float inv = rsqrtf(ss / (float)dim + eps);
    float y = xv * inv;
    float yb = bf16f(f2bf(y));
    float prod = bf16f(f2bf(yb * bf16f(w[tid])));
    float g = sigmoidf(bf16f(z[(size_t)h * dim + tid]));
    out[(size_t)h * dim + tid] = f2bf(prod * g);
}

extern "C" __global__ void attn_qk_prep(
    const uint16_t* __restrict__ q_raw,
    const uint16_t* __restrict__ k_raw,
    const uint16_t* __restrict__ v_raw,
    const uint16_t* __restrict__ q_norm_w,
    const uint16_t* __restrict__ k_norm_w,
    const float* __restrict__ cosv,
    const float* __restrict__ sinv,
    uint16_t* __restrict__ q_out,
    uint16_t* __restrict__ gate_out,
    uint16_t* __restrict__ k_out,
    uint16_t* __restrict__ k_cache,
    uint16_t* __restrict__ v_cache,
    int n_heads, int n_kv, int head_dim, int pos, int max_ctx, int rope_half, float eps
) {
    int blk = blockIdx.x;
    int tid = threadIdx.x;
    __shared__ float tmp[256];
    __shared__ float red[32];
    if (blk < n_heads) {
        int h = blk;
        const uint16_t* raw = q_raw + (size_t)h * 2 * head_dim;
        float v = bf16f(raw[tid]);
        float ss = block_reduce_sum(v * v, red);
        float inv = rsqrtf(ss / (float)head_dim + eps);
        tmp[tid] = v * inv * (1.0f + bf16f(q_norm_w[tid]));
        gate_out[(size_t)h * head_dim + tid] = raw[head_dim + tid];
        __syncthreads();
        if (tid < rope_half) {
            float x1 = tmp[tid];
            float x2 = tmp[tid + rope_half];
            float c = cosv[tid];
            float sn = sinv[tid];
            q_out[(size_t)h * head_dim + tid] = f2bf(x1 * c - x2 * sn);
            q_out[(size_t)h * head_dim + tid + rope_half] = f2bf(x2 * c + x1 * sn);
        } else if (tid >= 2 * rope_half) {
            q_out[(size_t)h * head_dim + tid] = f2bf(tmp[tid]);
        }
    } else if (blk < n_heads + n_kv) {
        int kh = blk - n_heads;
        const uint16_t* raw = k_raw + (size_t)kh * head_dim;
        float v = bf16f(raw[tid]);
        float ss = block_reduce_sum(v * v, red);
        float inv = rsqrtf(ss / (float)head_dim + eps);
        tmp[tid] = v * inv * (1.0f + bf16f(k_norm_w[tid]));
        __syncthreads();
        size_t ci = ((size_t)kh * max_ctx + pos) * head_dim;
        if (tid < rope_half) {
            float x1 = tmp[tid];
            float x2 = tmp[tid + rope_half];
            float c = cosv[tid];
            float sn = sinv[tid];
            uint16_t a0 = f2bf(x1 * c - x2 * sn);
            uint16_t a1 = f2bf(x2 * c + x1 * sn);
            k_out[(size_t)kh * head_dim + tid] = a0;
            k_out[(size_t)kh * head_dim + tid + rope_half] = a1;
            k_cache[ci + tid] = a0;
            k_cache[ci + tid + rope_half] = a1;
        } else if (tid >= 2 * rope_half) {
            uint16_t a = f2bf(tmp[tid]);
            k_out[(size_t)kh * head_dim + tid] = a;
            k_cache[ci + tid] = a;
        }
    } else {
        int kh = blk - (n_heads + n_kv);
        if (kh >= n_kv) return;
        size_t ci = ((size_t)kh * max_ctx + pos) * head_dim;
        v_cache[ci + tid] = v_raw[(size_t)kh * head_dim + tid];
    }
}

extern "C" __global__ void kv_append(
    const uint16_t* __restrict__ k,
    const uint16_t* __restrict__ v,
    uint16_t* __restrict__ k_cache,
    uint16_t* __restrict__ v_cache,
    int pos, int max_ctx, int n_kv, int head_dim
) {
    int kvh = blockIdx.x;
    int tid = threadIdx.x;
    if (kvh >= n_kv) return;
    size_t idx = ((size_t)kvh * max_ctx + pos) * head_dim + tid;
    k_cache[idx] = k[(size_t)kvh * head_dim + tid];
    v_cache[idx] = v[(size_t)kvh * head_dim + tid];
}

extern "C" __global__ void attn_decode(
    const uint16_t* __restrict__ q,
    const uint16_t* __restrict__ gate,
    const uint16_t* __restrict__ k_cache,
    const uint16_t* __restrict__ v_cache,
    uint16_t* __restrict__ out,
    int len, int max_ctx, int n_heads, int n_kv, int head_dim, float scale
) {
    extern __shared__ float scores[];
    __shared__ float qs[256];
    __shared__ float red[32];
    int h = blockIdx.x;
    int tid = threadIdx.x;
    int rep = n_heads / n_kv;
    int kvh = h / rep;
    const uint16_t* qh = q + (size_t)h * head_dim;
    qs[tid] = bf16f(qh[tid]);
    __syncthreads();
    const uint16_t* kb = k_cache + (size_t)kvh * max_ctx * head_dim;
    const uint16_t* vb = v_cache + (size_t)kvh * max_ctx * head_dim;

    float lmax = -1e30f;
    for (int p = tid; p < len; p += blockDim.x) {
        const uint16_t* kr = kb + (size_t)p * head_dim;
        float dot = 0.0f;
        for (int d = 0; d < head_dim; d++) dot += qs[d] * bf16f(kr[d]);
        float sc = dot * scale;
        scores[p] = sc;
        if (sc > lmax) lmax = sc;
    }
    float mx = block_reduce_max(lmax, red);
    float lsum = 0.0f;
    for (int p = tid; p < len; p += blockDim.x) {
        float e = expf(scores[p] - mx);
        scores[p] = e;
        lsum += e;
    }
    float sum = block_reduce_sum(lsum, red);
    for (int p = tid; p < len; p += blockDim.x) scores[p] /= sum;
    __syncthreads();
    float acc = 0.0f;
    for (int p = 0; p < len; p++) {
        acc += scores[p] * bf16f(vb[(size_t)p * head_dim + tid]);
    }
    float g = sigmoidf(bf16f(gate[(size_t)h * head_dim + tid]));
    out[(size_t)h * head_dim + tid] = f2bf(acc * g);
}

extern "C" __global__ void attn_decode_dyn(
    const uint16_t* __restrict__ q,
    const uint16_t* __restrict__ gate,
    const uint16_t* __restrict__ k_cache,
    const uint16_t* __restrict__ v_cache,
    uint16_t* __restrict__ out,
    const int* __restrict__ pos_ptr, int max_ctx, int n_heads, int n_kv, int head_dim, float scale
) {
    int len = pos_ptr[0] + 1;

    extern __shared__ float scores[];
    __shared__ float qs[256];
    __shared__ float red[32];
    int h = blockIdx.x;
    int tid = threadIdx.x;
    int rep = n_heads / n_kv;
    int kvh = h / rep;
    const uint16_t* qh = q + (size_t)h * head_dim;
    qs[tid] = bf16f(qh[tid]);
    __syncthreads();
    const uint16_t* kb = k_cache + (size_t)kvh * max_ctx * head_dim;
    const uint16_t* vb = v_cache + (size_t)kvh * max_ctx * head_dim;

    float lmax = -1e30f;
    for (int p = tid; p < len; p += blockDim.x) {
        const uint16_t* kr = kb + (size_t)p * head_dim;
        float dot = 0.0f;
        for (int d = 0; d < head_dim; d++) dot += qs[d] * bf16f(kr[d]);
        float sc = dot * scale;
        scores[p] = sc;
        if (sc > lmax) lmax = sc;
    }
    float mx = block_reduce_max(lmax, red);
    float lsum = 0.0f;
    for (int p = tid; p < len; p += blockDim.x) {
        float e = expf(scores[p] - mx);
        scores[p] = e;
        lsum += e;
    }
    float sum = block_reduce_sum(lsum, red);
    for (int p = tid; p < len; p += blockDim.x) scores[p] /= sum;
    __syncthreads();
    float acc = 0.0f;
    for (int p = 0; p < len; p++) {
        acc += scores[p] * bf16f(vb[(size_t)p * head_dim + tid]);
    }
    float g = sigmoidf(bf16f(gate[(size_t)h * head_dim + tid]));
    out[(size_t)h * head_dim + tid] = f2bf(acc * g);
}


extern "C" __global__ void attn_gate_mul(
    const uint16_t* __restrict__ attn,
    const uint16_t* __restrict__ gate,
    uint16_t* __restrict__ out,
    int n
) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        out[i] = f2bf(bf16f(attn[i]) * sigmoidf(bf16f(gate[i])));
    }
}

extern "C" __global__ void attn_qk_prep_dyn(
    const uint16_t* __restrict__ q_raw,
    const uint16_t* __restrict__ k_raw,
    const uint16_t* __restrict__ v_raw,
    const uint16_t* __restrict__ q_norm_w,
    const uint16_t* __restrict__ k_norm_w,
    const float* __restrict__ cos_base,
    uint16_t* __restrict__ q_out,
    uint16_t* __restrict__ gate_out,
    uint16_t* __restrict__ k_out,
    uint16_t* __restrict__ k_cache,
    uint16_t* __restrict__ v_cache,
    const int* __restrict__ pos_ptr, int n_heads, int n_kv, int head_dim, int max_ctx, int rope_half, float eps
) {
    int pos = pos_ptr[0];
    const float* cosv = cos_base + (size_t)pos * (size_t)(2 * rope_half);
    const float* sinv = cosv + rope_half;

    int blk = blockIdx.x;
    int tid = threadIdx.x;
    __shared__ float tmp[256];
    __shared__ float red[32];
    if (blk < n_heads) {
        int h = blk;
        const uint16_t* raw = q_raw + (size_t)h * 2 * head_dim;
        float v = bf16f(raw[tid]);
        float ss = block_reduce_sum(v * v, red);
        float inv = rsqrtf(ss / (float)head_dim + eps);
        tmp[tid] = v * inv * (1.0f + bf16f(q_norm_w[tid]));
        gate_out[(size_t)h * head_dim + tid] = raw[head_dim + tid];
        __syncthreads();
        if (tid < rope_half) {
            float x1 = tmp[tid];
            float x2 = tmp[tid + rope_half];
            float c = cosv[tid];
            float sn = sinv[tid];
            q_out[(size_t)h * head_dim + tid] = f2bf(x1 * c - x2 * sn);
            q_out[(size_t)h * head_dim + tid + rope_half] = f2bf(x2 * c + x1 * sn);
        } else if (tid >= 2 * rope_half) {
            q_out[(size_t)h * head_dim + tid] = f2bf(tmp[tid]);
        }
    } else if (blk < n_heads + n_kv) {
        int kh = blk - n_heads;
        const uint16_t* raw = k_raw + (size_t)kh * head_dim;
        float v = bf16f(raw[tid]);
        float ss = block_reduce_sum(v * v, red);
        float inv = rsqrtf(ss / (float)head_dim + eps);
        tmp[tid] = v * inv * (1.0f + bf16f(k_norm_w[tid]));
        __syncthreads();
        size_t ci = ((size_t)kh * max_ctx + pos) * head_dim;
        if (tid < rope_half) {
            float x1 = tmp[tid];
            float x2 = tmp[tid + rope_half];
            float c = cosv[tid];
            float sn = sinv[tid];
            uint16_t a0 = f2bf(x1 * c - x2 * sn);
            uint16_t a1 = f2bf(x2 * c + x1 * sn);
            k_out[(size_t)kh * head_dim + tid] = a0;
            k_out[(size_t)kh * head_dim + tid + rope_half] = a1;
            k_cache[ci + tid] = a0;
            k_cache[ci + tid + rope_half] = a1;
        } else if (tid >= 2 * rope_half) {
            uint16_t a = f2bf(tmp[tid]);
            k_out[(size_t)kh * head_dim + tid] = a;
            k_cache[ci + tid] = a;
        }
    } else {
        int kh = blk - (n_heads + n_kv);
        if (kh >= n_kv) return;
        size_t ci = ((size_t)kh * max_ctx + pos) * head_dim;
        v_cache[ci + tid] = v_raw[(size_t)kh * head_dim + tid];
    }
}

extern "C" __global__ void indexer_q_prep(
    const uint16_t* __restrict__ qk_raw,
    const uint16_t* __restrict__ q_norm_w,
    const float* __restrict__ cosv,
    const float* __restrict__ sinv,
    uint16_t* __restrict__ q_idx,
    uint16_t* __restrict__ k_raw_out,
    uint16_t* __restrict__ pending_dst,
    int n_heads, int head_dim, int rope_half, float eps
) {
    int h = blockIdx.x;
    int tid = threadIdx.x;
    __shared__ float tmp[128];
    __shared__ float red[32];
    if (h == 0) {
        uint16_t kv = qk_raw[(size_t)n_heads * head_dim + tid];
        k_raw_out[tid] = kv;
        pending_dst[tid] = kv;
    }
    const uint16_t* raw = qk_raw + (size_t)h * head_dim;
    float v = bf16f(raw[tid]);
    float ss = block_reduce_sum(v * v, red);
    float inv = rsqrtf(ss / (float)head_dim + eps);
    tmp[tid] = v * inv * (1.0f + bf16f(q_norm_w[tid]));
    __syncthreads();
    if (tid < rope_half) {
        float x1 = tmp[tid];
        float x2 = tmp[tid + rope_half];
        float c = cosv[tid];
        float s = sinv[tid];
        q_idx[(size_t)h * head_dim + tid] = f2bf(x1 * c - x2 * s);
        q_idx[(size_t)h * head_dim + tid + rope_half] = f2bf(x2 * c + x1 * s);
    } else if (tid >= 2 * rope_half) {
        q_idx[(size_t)h * head_dim + tid] = f2bf(tmp[tid]);
    }
}

extern "C" __global__ void indexer_group_compress(
    const uint16_t* __restrict__ pending_k,
    const uint16_t* __restrict__ k_norm_w,
    const float* __restrict__ cosv,
    const float* __restrict__ sinv,
    uint16_t* __restrict__ out_block,
    int group_size, int head_dim, int rope_half, float eps
) {
    int tid = threadIdx.x;
    __shared__ float tmp[128];
    __shared__ float red[32];
    float acc = 0.0f;
    for (int i = 0; i < group_size; i++) {
        acc += bf16f(pending_k[(size_t)i * head_dim + tid]);
    }
    float mean = acc / (float)group_size;
    float mb = bf16f(f2bf(mean));
    float ss = block_reduce_sum(mb * mb, red);
    float inv = rsqrtf(ss / (float)head_dim + eps);
    tmp[tid] = mb * inv * (1.0f + bf16f(k_norm_w[tid]));
    __syncthreads();
    if (tid < rope_half) {
        float x1 = tmp[tid];
        float x2 = tmp[tid + rope_half];
        float c = cosv[tid];
        float s = sinv[tid];
        out_block[tid] = f2bf(x1 * c - x2 * s);
        out_block[tid + rope_half] = f2bf(x2 * c + x1 * s);
    } else if (tid >= 2 * rope_half) {
        out_block[tid] = f2bf(tmp[tid]);
    }
}

extern "C" __global__ void indexer_scores(
    const uint16_t* __restrict__ q_idx,
    const uint16_t* __restrict__ comp_k,
    float* __restrict__ scores,
    int n_groups, int n_heads, int head_dim
) {
    int g = blockIdx.x;
    if (g >= n_groups) return;
    int tid = threadIdx.x;
    float acc = 0.0f;
    if (tid < n_heads) {
        const uint16_t* qh = q_idx + (size_t)tid * head_dim;
        const uint16_t* k = comp_k + (size_t)g * head_dim;
        float dot = 0.0f;
        for (int d = 0; d < head_dim; d++) dot += bf16f(qh[d]) * bf16f(k[d]);
        acc = fmaxf(dot, 0.0f);
    }
    __shared__ float red[32];
    float s = block_reduce_sum(acc, red);
    if (tid == 0) scores[g] = s * rsqrtf((float)head_dim);
}

extern "C" __global__ void bf16_gemv_rows(
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ W,
    uint16_t* __restrict__ y,
    int N, int K
) {
    __align__(16) __shared__ uint16_t sx[8192];
    int tid = threadIdx.x;
    int k_vecs = K >> 3;
    for (int i = tid; i < k_vecs; i += blockDim.x) {
        ((uint4*)sx)[i] = ((const uint4*)x)[i];
    }
    __syncthreads();
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint16_t* wr = W + (size_t)row * K;
    float acc0 = 0.0f;
    float acc1 = 0.0f;
    for (int kv = lane; kv < k_vecs; kv += 32) {
        uint4 wv = ((const uint4*)wr)[kv];
        uint4 xv = ((const uint4*)sx)[kv];
        uint32_t w0 = wv.x, w1 = wv.y, w2 = wv.z, w3 = wv.w;
        uint32_t x0 = xv.x, x1 = xv.y, x2 = xv.z, x3 = xv.w;
        acc0 += bf16f((uint16_t)w0) * bf16f((uint16_t)x0);
        acc0 += bf16f((uint16_t)(w0 >> 16)) * bf16f((uint16_t)(x0 >> 16));
        acc1 += bf16f((uint16_t)w1) * bf16f((uint16_t)x1);
        acc1 += bf16f((uint16_t)(w1 >> 16)) * bf16f((uint16_t)(x1 >> 16));
        acc0 += bf16f((uint16_t)w2) * bf16f((uint16_t)x2);
        acc0 += bf16f((uint16_t)(w2 >> 16)) * bf16f((uint16_t)(x2 >> 16));
        acc1 += bf16f((uint16_t)w3) * bf16f((uint16_t)x3);
        acc1 += bf16f((uint16_t)(w3 >> 16)) * bf16f((uint16_t)(x3 >> 16));
    }
    float acc = warp_sum(acc0 + acc1);
    if (lane == 0) y[row] = f2bf(acc);
}

extern "C" __global__ void nvfp4_gemv_slots(
    const uint8_t* __restrict__ W_base,
    const uint8_t* __restrict__ S_base,
    const float* __restrict__ gscale,
    const int* __restrict__ slot_idx,
    const uint16_t* __restrict__ x_base,
    uint16_t* __restrict__ y_base,
    int N, int K,
    int w_slot_stride, int s_slot_stride,
    int y_slot_stride, int x_slot_stride,
    int n_slots
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    int out_slot = blockIdx.y;
    if (out_slot >= n_slots) return;
    int cache_slot = slot_idx[out_slot];
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint16_t* xsrc = x_base + (size_t)out_slot * x_slot_stride;
    const uint8_t* Wrow = W_base + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
    const uint8_t* Srow = S_base + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
    int nsg = K / 16;
    float acc = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 wp = ((const uint2*)Wrow)[g];
        float sc = e4m3f(Srow[g]);
        const uint16_t* xp = xsrc + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t packs[2] = {wp.x, wp.y};
        float sub = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t pk = packs[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t nib = (pk >> (4 * j)) & 15u;
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                sub += fp4_lut[nib] * xf;
            }
        }
        acc += sub * sc;
    }
    acc = warp_sum(acc);
    if (lane == 0) {
        y_base[(size_t)out_slot * y_slot_stride + row] = f2bf(acc * gscale[out_slot]);
    }
}

extern "C" __global__ void silu_mul_slots(
    const uint16_t* __restrict__ g,
    const uint16_t* __restrict__ u,
    uint16_t* __restrict__ out,
    int n
) {
    int stride = gridDim.x * blockDim.x;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        out[i] = f2bf(siluf(bf16f(g[i])) * bf16f(u[i]));
    }
}

extern "C" __global__ void moe_accumulate(
    const uint16_t* __restrict__ down,
    const float* __restrict__ weights,
    const uint16_t* __restrict__ shared_out,
    uint16_t* __restrict__ out,
    int slots, int H
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= H) return;
    float acc = shared_out ? bf16f(shared_out[i]) : 0.0f;
    for (int s = 0; s < slots; s++) {
        acc += weights[s] * bf16f(down[(size_t)s * H + i]);
    }
    out[i] = f2bf(acc);
}

extern "C" __global__ void attn_decode_sel(
    const uint16_t* __restrict__ q,
    const uint16_t* __restrict__ gate,
    const uint16_t* __restrict__ k_cache,
    const uint16_t* __restrict__ v_cache,
    const int* __restrict__ indices,
    int n_sel,
    uint16_t* __restrict__ out,
    int max_ctx, int n_heads, int n_kv, int head_dim, float scale
) {
    extern __shared__ float scores[];
    __shared__ float qs[256];
    __shared__ float red[32];
    int h = blockIdx.x;
    int tid = threadIdx.x;
    int rep = n_heads / n_kv;
    int kvh = h / rep;
    const uint16_t* qh = q + (size_t)h * head_dim;
    qs[tid] = bf16f(qh[tid]);
    __syncthreads();
    const uint16_t* kb = k_cache + (size_t)kvh * max_ctx * head_dim;
    const uint16_t* vb = v_cache + (size_t)kvh * max_ctx * head_dim;
    float lmax = -1e30f;
    for (int i = tid; i < n_sel; i += blockDim.x) {
        int p = indices[i];
        const uint16_t* kr = kb + (size_t)p * head_dim;
        float dot = 0.0f;
        for (int d = 0; d < head_dim; d++) dot += qs[d] * bf16f(kr[d]);
        float sc = dot * scale;
        scores[i] = sc;
        if (sc > lmax) lmax = sc;
    }
    float mx = block_reduce_max(lmax, red);
    float lsum = 0.0f;
    for (int i = tid; i < n_sel; i += blockDim.x) {
        float e = expf(scores[i] - mx);
        scores[i] = e;
        lsum += e;
    }
    float sum = block_reduce_sum(lsum, red);
    for (int i = tid; i < n_sel; i += blockDim.x) scores[i] /= sum;
    __syncthreads();
    float acc = 0.0f;
    for (int i = 0; i < n_sel; i++) {
        int p = indices[i];
        acc += scores[i] * bf16f(vb[(size_t)p * head_dim + tid]);
    }
    float g = sigmoidf(bf16f(gate[(size_t)h * head_dim + tid]));
    out[(size_t)h * head_dim + tid] = f2bf(acc * g);
}

__device__ __forceinline__ int e4m3_enc_pos(float f) {
    if (!(f > 0.0f)) return 0;
    if (f >= 448.0f) return 0x7E;
    if (f < 0.015625f) {
        int m = (int)rintf(f * 512.0f);
        if (m > 7) m = 7;
        return m;
    }
    int e;
    float mf = frexpf(f, &e);
    int ex = (e - 1) + 7;
    float scaled = (2.0f * mf - 1.0f) * 8.0f;
    int m = (int)rintf(scaled);
    if (m == 8) { m = 0; ex += 1; }
    if (ex > 15 || (ex == 15 && m > 6)) return 0x7E;
    if (ex < 1) return 0;
    return (ex << 3) | m;
}

__device__ __forceinline__ int quant_e2m1_code(float x) {
    int s = (x < 0.0f) ? 8 : 0;
    float a = fabsf(x);
    int m;
    if (a < 0.25f) m = 0;
    else if (a < 0.75f) m = 1;
    else if (a < 1.25f) m = 2;
    else if (a < 1.75f) m = 3;
    else if (a < 2.5f) m = 4;
    else if (a < 3.5f) m = 5;
    else if (a < 5.0f) m = 6;
    else m = 7;
    return s | m;
}

__device__ __forceinline__ void quant_group16(
    const float* vals, float gscale, uint8_t* out_s, uint8_t* out_q
) {
    float amax = 0.0f;
    #pragma unroll
    for (int j = 0; j < 16; j++) {
        float a = fabsf(vals[j]);
        if (a > amax) amax = a;
    }
    float target = amax / (6.0f * gscale);
    int c0 = e4m3_enc_pos(target);
    int lo = c0 - 1;
    if (lo < 0) lo = 0;
    int hi = c0 + 2;
    if (hi > 0x7E) hi = 0x7E;
    float best_err = 1e30f;
    int best_c = c0;
    uint64_t best_pack = 0;
    for (int cc = lo; cc <= hi; cc++) {
        float sc = e4m3f((uint8_t)cc) * gscale;
        if (!(sc > 0.0f)) {
            float err = 0.0f;
            #pragma unroll
            for (int j = 0; j < 16; j++) err += vals[j] * vals[j];
            if (err < best_err) {
                best_err = err;
                best_c = cc;
                best_pack = 0;
            }
            continue;
        }
        float inv = 1.0f / sc;
        float err = 0.0f;
        uint64_t pack = 0;
        #pragma unroll
        for (int j = 0; j < 16; j++) {
            float x = vals[j] * inv;
            if (x > 6.0f) x = 6.0f;
            else if (x < -6.0f) x = -6.0f;
            int code = quant_e2m1_code(x);
            float q = fp4f((uint32_t)code) * sc;
            float d = vals[j] - q;
            err += d * d;
            pack |= ((uint64_t)(code & 15)) << (4 * j);
        }
        if (err < best_err) {
            best_err = err;
            best_c = cc;
            best_pack = pack;
        }
    }
    out_s[0] = (uint8_t)best_c;
    #pragma unroll
    for (int b = 0; b < 8; b++) out_q[b] = (uint8_t)((best_pack >> (8 * b)) & 0xFF);
}

extern "C" __global__ void max_abs_bf16_k(
    const uint16_t* __restrict__ src,
    unsigned int* __restrict__ out,
    long long n
) {
    __shared__ float red[32];
    float lmax = 0.0f;
    long long stride = (long long)gridDim.x * blockDim.x;
    for (long long i = (long long)blockIdx.x * blockDim.x + threadIdx.x; i < n; i += stride) {
        float v = fabsf(bf16f(src[i]));
        if (v > lmax) lmax = v;
    }
    float mx = block_reduce_max(lmax, red);
    if (threadIdx.x == 0) atomicMax(out, __float_as_uint(mx));
}

extern "C" __global__ void max_abs_mxfp8_k(
    const uint8_t* __restrict__ w,
    const uint8_t* __restrict__ s,
    unsigned int* __restrict__ out,
    long long n_rows, int K
) {
    __shared__ float red[32];
    int shift = __ffs(K) - 1;
    int kmask = K - 1;
    float lmax = 0.0f;
    long long total = n_rows * (long long)K;
    long long stride = (long long)gridDim.x * blockDim.x;
    for (long long idx = (long long)blockIdx.x * blockDim.x + threadIdx.x; idx < total; idx += stride) {
        long long row = idx >> shift;
        int col = (int)(idx & kmask);
        float sc = ue8m0f(s[row * (K / 32) + (col >> 5)]);
        float v = fabsf(e4m3f(w[idx]) * sc);
        if (v > lmax) lmax = v;
    }
    float mx = block_reduce_max(lmax, red);
    if (threadIdx.x == 0) atomicMax(out, __float_as_uint(mx));
}

extern "C" __global__ void quantize_bf16_to_nvfp4(
    const uint16_t* __restrict__ src,
    float gscale,
    uint8_t* __restrict__ out_q,
    uint8_t* __restrict__ out_s,
    long long n_rows, int K
) {
    int ng = K / 16;
    int shift = __ffs(ng) - 1;
    int gmask = ng - 1;
    long long total = n_rows * (long long)ng;
    long long stride = (long long)gridDim.x * blockDim.x;
    for (long long idx = (long long)blockIdx.x * blockDim.x + threadIdx.x; idx < total; idx += stride) {
        long long row = idx >> shift;
        int g = (int)(idx & gmask);
        const uint16_t* sp = src + row * K + g * 16;
        uint4 a = *(const uint4*)sp;
        uint4 b = *(const uint4*)(sp + 8);
        uint32_t w[8] = {a.x, a.y, a.z, a.w, b.x, b.y, b.z, b.w};
        float vals[16];
        #pragma unroll
        for (int j = 0; j < 8; j++) {
            vals[2 * j] = bf16f((uint16_t)(w[j] & 0xFFFF));
            vals[2 * j + 1] = bf16f((uint16_t)(w[j] >> 16));
        }
        quant_group16(vals, gscale, out_s + idx, out_q + idx * 8);
    }
}

extern "C" __global__ void quantize_mxfp8_to_nvfp4(
    const uint8_t* __restrict__ w,
    const uint8_t* __restrict__ s,
    float gscale,
    uint8_t* __restrict__ out_q,
    uint8_t* __restrict__ out_s,
    long long n_rows, int K
) {
    int ng = K / 16;
    int shift = __ffs(ng) - 1;
    int gmask = ng - 1;
    long long total = n_rows * (long long)ng;
    long long stride = (long long)gridDim.x * blockDim.x;
    for (long long idx = (long long)blockIdx.x * blockDim.x + threadIdx.x; idx < total; idx += stride) {
        long long row = idx >> shift;
        int g = (int)(idx & gmask);
        const uint8_t* wp = w + row * K + g * 16;
        uint4 pack = *(const uint4*)wp;
        uint32_t ww[4] = {pack.x, pack.y, pack.z, pack.w};
        uint8_t sb = s[row * (K / 32) + (g >> 1)];
        float mscale = ue8m0f(sb);
        float vals[16];
        #pragma unroll
        for (int j = 0; j < 4; j++) {
            uint32_t x = ww[j];
            vals[4 * j + 0] = e4m3f((uint8_t)(x & 0xFF)) * mscale;
            vals[4 * j + 1] = e4m3f((uint8_t)((x >> 8) & 0xFF)) * mscale;
            vals[4 * j + 2] = e4m3f((uint8_t)((x >> 16) & 0xFF)) * mscale;
            vals[4 * j + 3] = e4m3f((uint8_t)((x >> 24) & 0xFF)) * mscale;
        }
        quant_group16(vals, gscale, out_s + idx, out_q + idx * 8);
    }
}

extern "C" __global__ void nvfp4_gemv_rows(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    const uint16_t* __restrict__ x,
    uint16_t* __restrict__ y,
    int N, int K
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    int nsg = K / 16;
    float acc = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 wp = ((const uint2*)Wrow)[g];
        float sc = e4m3f(Srow[g]);
        const uint16_t* xp = x + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t packs[2] = {wp.x, wp.y};
        float sub = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t pk = packs[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t nib = (pk >> (4 * j)) & 15u;
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                sub += fp4_lut[nib] * xf;
            }
        }
        acc += sub * sc;
    }
    acc = warp_sum(acc);
    if (lane == 0) y[row] = f2bf(acc * gscale);
}

extern "C" __global__ void emb_lookup_nvfp4_repeat(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    uint16_t* __restrict__ out,
    int id, int H, int repeat
) {
    int col = blockIdx.x * blockDim.x + threadIdx.x;
    if (col >= H) return;
    size_t base = (size_t)id * (H / 2);
    uint8_t byte = W[base + (col >> 1)];
    uint8_t nib = (col & 1) ? (byte >> 4) : (byte & 15);
    float sc = e4m3f(S[(size_t)id * (H / 16) + (col >> 4)]);
    uint16_t v = f2bf(fp4f(nib) * sc * gscale);
    for (int r = 0; r < repeat; r++) out[(size_t)r * H + col] = v;
}

extern "C" __global__ void emb_lookup_nvfp4_dev(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    uint16_t* __restrict__ out,
    const int* __restrict__ id_ptr, int H, int repeat
) {
    int id = id_ptr[0];

    int col = blockIdx.x * blockDim.x + threadIdx.x;
    if (col >= H) return;
    size_t base = (size_t)id * (H / 2);
    uint8_t byte = W[base + (col >> 1)];
    uint8_t nib = (col & 1) ? (byte >> 4) : (byte & 15);
    float sc = e4m3f(S[(size_t)id * (H / 16) + (col >> 4)]);
    uint16_t v = f2bf(fp4f(nib) * sc * gscale);
    for (int r = 0; r < repeat; r++) out[(size_t)r * H + col] = v;
}


extern "C" __global__ void hc_up_combine(
    const uint8_t* __restrict__ Wu,
    const uint8_t* __restrict__ Su,
    float gu,
    const uint16_t* __restrict__ down,
    float div,
    const uint16_t* __restrict__ hyper_norm,
    uint16_t* __restrict__ mixed,
    int hc, int H, int K
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    __shared__ float sx[256];
    __shared__ float sh_up[8][4];
    int tid = threadIdx.x;
    if (tid < K) {
        uint16_t xb = f2bf(siluf(bf16f(down[tid]) / div));
        sx[tid] = bf16f(xb);
    }
    __syncthreads();
    int warp = tid >> 5;
    int lane = tid & 31;
    int i = blockIdx.x * 8 + warp;
    if (i >= H) return;
    int s = lane >> 3;
    int sub = lane & 7;
    if (s < hc) {
        size_t row = (size_t)s * H + i;
        const uint8_t* Wrow = Wu + row * (K / 2);
        const uint8_t* Srow = Su + row * (K / 16);
        float acc = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            int g = sub * 2 + t;
            uint64_t pack = ((const uint64_t*)Wrow)[g];
            float sc = e4m3f(Srow[g]);
            int k0 = g * 16;
            float subv = 0.0f;
            #pragma unroll
            for (int j = 0; j < 16; j++) {
                uint32_t nib = (uint32_t)((pack >> (4 * j)) & 0xF);
                subv += fp4_lut[nib] * sx[k0 + j];
            }
            acc += subv * sc;
        }
        acc += __shfl_down_sync(0xffffffffu, acc, 4, 8);
        acc += __shfl_down_sync(0xffffffffu, acc, 2, 8);
        acc += __shfl_down_sync(0xffffffffu, acc, 1, 8);
        if (sub == 0) {
            uint16_t ub = f2bf(acc * gu);
            sh_up[warp][s] = bf16f(ub);
        }
    }
    __syncwarp();
    if (lane == 0) {
        float acc = 0.0f;
        for (int s2 = 0; s2 < hc; s2++) {
            float w = sigmoidf(sh_up[warp][s2]);
            acc += w * bf16f(hyper_norm[(size_t)s2 * H + i]);
        }
        mixed[i] = f2bf(acc / (float)hc);
    }
}

extern "C" __global__ void hc_inject_w(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    const uint16_t* __restrict__ x,
    float* __restrict__ out_w,
    int N, int K, float div, float mul
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    __shared__ float red[32];
    int s = blockIdx.x;
    if (s >= N) return;
    int tid = threadIdx.x;
    const uint8_t* Wrow = W + (size_t)s * (K / 2);
    const uint8_t* Srow = S + (size_t)s * (K / 16);
    int nsg = K / 16;
    float acc = 0.0f;
    for (int g = tid; g < nsg; g += blockDim.x) {
        uint64_t pack = ((const uint64_t*)Wrow)[g];
        float sc = e4m3f(Srow[g]);
        int k0 = g * 16;
        float sub = 0.0f;
        #pragma unroll
        for (int j = 0; j < 16; j++) {
            uint32_t nib = (uint32_t)((pack >> (4 * j)) & 0xF);
            sub += fp4_lut[nib] * bf16f(x[k0 + j]);
        }
        acc += sub * sc;
    }
    float sum = block_reduce_sum(acc, red);
    if (tid == 0) {
        uint16_t linb = f2bf(sum * gscale);
        out_w[s] = mul * sigmoidf(bf16f(linb) / div);
    }
}

extern "C" __global__ void nvfp4_gate_up_act_shared(
    const uint8_t* __restrict__ Wg,
    const uint8_t* __restrict__ Sg,
    float gg,
    const uint8_t* __restrict__ Wu,
    const uint8_t* __restrict__ Su,
    float gu,
    const uint16_t* __restrict__ x,
    uint16_t* __restrict__ act,
    int N, int K
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint8_t* Wgr = Wg + (size_t)row * (K / 2);
    const uint8_t* Sgr = Sg + (size_t)row * (K / 16);
    const uint8_t* Wur = Wu + (size_t)row * (K / 2);
    const uint8_t* Sur = Su + (size_t)row * (K / 16);
    int nsg = K / 16;
    float accg = 0.0f;
    float accu = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 pg = ((const uint2*)Wgr)[g];
        uint2 pu = ((const uint2*)Wur)[g];
        float sg = e4m3f(Sgr[g]);
        float su = e4m3f(Sur[g]);
        const uint16_t* xp = x + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t pgs[2] = {pg.x, pg.y};
        uint32_t pus[2] = {pu.x, pu.y};
        float subg = 0.0f;
        float subu = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t a = pgs[t];
            uint32_t b = pus[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                subg += fp4_lut[(a >> (4 * j)) & 15u] * xf;
                subu += fp4_lut[(b >> (4 * j)) & 15u] * xf;
            }
        }
        accg += subg * sg;
        accu += subu * su;
    }
    accg = warp_sum(accg);
    accu = warp_sum(accu);
    if (lane == 0) {
        uint16_t gb = f2bf(accg * gg);
        uint16_t ub = f2bf(accu * gu);
        act[row] = f2bf(siluf(bf16f(gb)) * bf16f(ub));
    }
}

extern "C" __global__ void nvfp4_gate_up_act_slots(
    const uint8_t* __restrict__ Wg,
    const uint8_t* __restrict__ Sg,
    const float* __restrict__ gg,
    const int* __restrict__ slot_idx,
    const uint8_t* __restrict__ Wu,
    const uint8_t* __restrict__ Su,
    const float* __restrict__ gu,
    const uint16_t* __restrict__ x_base,
    uint16_t* __restrict__ act_base,
    int N, int K,
    int w_slot_stride, int s_slot_stride,
    int y_slot_stride, int x_slot_stride,
    int n_slots
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    int out_slot = blockIdx.y;
    if (out_slot >= n_slots) return;
    int cache_slot = slot_idx[out_slot];
    if (cache_slot < 0) {
        int row0 = (int)blockIdx.x * 8 + ((int)threadIdx.x >> 5);
        if (row0 < N && (threadIdx.x & 31) == 0) {
            act_base[(size_t)out_slot * y_slot_stride + row0] = 0;
        }
        return;
    }
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint16_t* xsrc = x_base + (size_t)out_slot * x_slot_stride;
    const uint8_t* Wgr = Wg + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
    const uint8_t* Sgr = Sg + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
    const uint8_t* Wur = Wu + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
    const uint8_t* Sur = Su + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
    float gs_g = gg[out_slot];
    float gs_u = gu[out_slot];
    int nsg = K / 16;
    float accg = 0.0f;
    float accu = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 pg = ((const uint2*)Wgr)[g];
        uint2 pu = ((const uint2*)Wur)[g];
        float sg = e4m3f(Sgr[g]);
        float su = e4m3f(Sur[g]);
        const uint16_t* xp = xsrc + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t pgs[2] = {pg.x, pg.y};
        uint32_t pus[2] = {pu.x, pu.y};
        float subg = 0.0f;
        float subu = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t a = pgs[t];
            uint32_t b = pus[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                subg += fp4_lut[(a >> (4 * j)) & 15u] * xf;
                subu += fp4_lut[(b >> (4 * j)) & 15u] * xf;
            }
        }
        accg += subg * sg;
        accu += subu * su;
    }
    accg = warp_sum(accg);
    accu = warp_sum(accu);
    if (lane == 0) {
        uint16_t gb = f2bf(accg * gs_g);
        uint16_t ub = f2bf(accu * gs_u);
        act_base[(size_t)out_slot * y_slot_stride + row] = f2bf(siluf(bf16f(gb)) * bf16f(ub));
    }
}

extern "C" __global__ void moe_down_accum(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    const float* __restrict__ gscale,
    const int* __restrict__ slot_idx,
    const float* __restrict__ topk_w,
    const uint16_t* __restrict__ x_base,
    const uint16_t* __restrict__ shared_down,
    const uint16_t* __restrict__ shared_gate_logit,
    uint16_t* __restrict__ hidden_out,
    const uint16_t* __restrict__ hyper_in,
    const float* __restrict__ inj_w,
    int hc,
    int H, int K,
    int w_slot_stride, int s_slot_stride, int x_slot_stride,
    int n_slots
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= H) return;
    int nsg = K / 16;
    float total = 0.0f;
    for (int slot = 0; slot < n_slots; slot++) {
        int cache_slot = slot_idx[slot];
        if (cache_slot < 0) continue;
        const uint8_t* Wrow = W + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
        const uint8_t* Srow = S + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
        const uint16_t* xsrc = x_base + (size_t)slot * x_slot_stride;
        float acc = 0.0f;
        for (int g = lane; g < nsg; g += 32) {
            uint2 wp = ((const uint2*)Wrow)[g];
            float sc = e4m3f(Srow[g]);
            const uint16_t* xp = xsrc + (g << 4);
            uint4 xa = ((const uint4*)xp)[0];
            uint4 xb = ((const uint4*)xp)[1];
            uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
            uint32_t packs[2] = {wp.x, wp.y};
            float sub = 0.0f;
            #pragma unroll
            for (int t = 0; t < 2; t++) {
                uint32_t pk = packs[t];
                #pragma unroll
                for (int j = 0; j < 8; j++) {
                    uint32_t nib = (pk >> (4 * j)) & 15u;
                    uint32_t xi = xw[t * 4 + (j >> 1)];
                    float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                    sub += fp4_lut[nib] * xf;
                }
            }
            acc += sub * sc;
        }
        acc = warp_sum(acc);
        if (lane == 0) {
            total += acc * gscale[slot] * topk_w[slot];
        }
    }
    if (lane == 0) {
        float sig = sigmoidf(bf16f(shared_gate_logit[0]));
        uint16_t sb = f2bf(bf16f(shared_down[row]) * sig);
        total += bf16f(sb);
        uint16_t blk = f2bf(total);
        float bv = bf16f(blk);
        for (int s = 0; s < hc; s++) {
            float v = bf16f(hyper_in[(size_t)s * H + row]) + bv * inj_w[s];
            hidden_out[(size_t)s * H + row] = f2bf(v);
        }
    }
}

extern "C" __global__ void nvfp4_gemv_multi4(
    const uint8_t* __restrict__ W0, const uint8_t* __restrict__ S0, float g0, uint16_t* __restrict__ y0, int N0,
    const uint8_t* __restrict__ W1, const uint8_t* __restrict__ S1, float g1, uint16_t* __restrict__ y1, int N1,
    const uint8_t* __restrict__ W2, const uint8_t* __restrict__ S2, float g2, uint16_t* __restrict__ y2, int N2,
    const uint8_t* __restrict__ W3, const uint8_t* __restrict__ S3, float g3, uint16_t* __restrict__ y3, int N3,
    const uint16_t* __restrict__ x, int K
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();

    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int r = (int)blockIdx.x * 8 + warp;
    int total = N0 + N1 + N2 + N3;
    if (r >= total) return;
    const uint8_t* W;
    const uint8_t* S;
    uint16_t* y;
    float gs;
    int row;
    if (r < N0) {
        W = W0; S = S0; y = y0; gs = g0; row = r;
    } else {
        r -= N0;
        if (r < N1) {
            W = W1; S = S1; y = y1; gs = g1; row = r;
        } else {
            r -= N1;
            if (r < N2) {
                W = W2; S = S2; y = y2; gs = g2; row = r;
            } else {
                r -= N2;
                W = W3; S = S3; y = y3; gs = g3; row = r;
            }
        }
    }
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    int nsg = K / 16;
    float acc = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 wp = ((const uint2*)Wrow)[g];
        float sc = e4m3f(Srow[g]);
        const uint16_t* xp = x + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t packs[2] = {wp.x, wp.y};
        float sub = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t pk = packs[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t nib = (pk >> (4 * j)) & 15u;
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                sub += fp4_lut[nib] * xf;
            }
        }
        acc += sub * sc;
    }
    acc = warp_sum(acc);
    if (lane == 0) y[row] = f2bf(acc * gs);
}

extern "C" __global__ void nvfp4_gemv_inject_rows(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ hyper_in,
    const float* __restrict__ inj_w,
    uint16_t* __restrict__ out,
    int N, int K, int hc, int H
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    int nsg = K / 16;
    float acc = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 wp = ((const uint2*)Wrow)[g];
        float sc = e4m3f(Srow[g]);
        const uint16_t* xp = x + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t packs[2] = {wp.x, wp.y};
        float sub = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t pk = packs[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t nib = (pk >> (4 * j)) & 15u;
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                sub += fp4_lut[nib] * xf;
            }
        }
        acc += sub * sc;
    }
    acc = warp_sum(acc);
    if (lane == 0) {
        uint16_t yb = f2bf(acc * gscale);
        float yv = bf16f(yb);
        for (int s = 0; s < hc; s++) {
            float v = bf16f(hyper_in[(size_t)s * H + row]) + yv * inj_w[s];
            out[(size_t)s * H + row] = f2bf(v);
        }
    }
}

extern "C" __global__ void router_topk_meta(
    const uint16_t* __restrict__ logits,
    const float* __restrict__ gscales,
    const int* __restrict__ slot_map,
    uint8_t* __restrict__ meta,
    volatile int* __restrict__ status_host,
    int n_exp, int topk, int norm_topk
) {
    __shared__ float probs[256];
    __shared__ float red[8];
    __shared__ float red_v[8];
    __shared__ int red_i[8];
    __shared__ int sel_id[8];
    __shared__ float sel_val[8];
    __shared__ unsigned char used[256];
    int tid = (int)threadIdx.x;
    float v = -1e30f;
    if (tid < n_exp) v = bf16f(logits[tid]);
    float mx = block_reduce_max(v, red);
    float e = (tid < n_exp) ? expf(v - mx) : 0.0f;
    float sum = block_reduce_sum(e, red);
    if (tid < n_exp) {
        probs[tid] = e / sum;
        used[tid] = 0;
    }
    __syncthreads();
    for (int s = 0; s < topk; s++) {
        float cv = (tid < n_exp && !used[tid]) ? probs[tid] : -1.0f;
        int ci = (tid < n_exp && !used[tid]) ? tid : n_exp;
        #pragma unroll
        for (int off = 16; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, cv, off);
            int oi = __shfl_down_sync(0xffffffffu, ci, off);
            if (ov > cv || (ov == cv && oi < ci)) {
                cv = ov;
                ci = oi;
            }
        }
        int lane = tid & 31;
        int wid = tid >> 5;
        if (lane == 0) {
            red_v[wid] = cv;
            red_i[wid] = ci;
        }
        __syncthreads();
        if (tid < 32) {
            float wv = (tid < 8) ? red_v[tid] : -1.0f;
            int wi = (tid < 8) ? red_i[tid] : n_exp;
            #pragma unroll
            for (int off = 4; off > 0; off >>= 1) {
                float ov = __shfl_down_sync(0xffffffffu, wv, off);
                int oi = __shfl_down_sync(0xffffffffu, wi, off);
                if (ov > wv || (ov == wv && oi < wi)) {
                    wv = ov;
                    wi = oi;
                }
            }
            if (tid == 0) {
                sel_id[s] = wi;
                sel_val[s] = wv;
                used[wi] = 1;
            }
        }
        __syncthreads();
    }
    if (tid == 0) {
        int ids[8];
        float vals[8];
        for (int s = 0; s < topk; s++) {
            ids[s] = sel_id[s];
            vals[s] = sel_val[s];
        }
        float wsum = 0.0f;
        for (int s = 0; s < topk; s++) wsum += vals[s];
        int* mslot = (int*)meta;
        float* mg = (float*)(meta + 32);
        float* mu = (float*)(meta + 64);
        float* md = (float*)(meta + 96);
        float* mw = (float*)(meta + 128);
        int miss_mask = 0;
        for (int s = 0; s < 8; s++) {
            if (s < topk) {
                int id = ids[s];
                float w = norm_topk ? (vals[s] / wsum) : vals[s];
                w = bf16f(f2bf(w));
                int cs = slot_map[id];
                if (cs < 0) {
                    miss_mask |= (1 << s);
                    cs = -1;
                }
                mslot[s] = cs;
                mg[s] = gscales[id * 3 + 0];
                mu[s] = gscales[id * 3 + 1];
                md[s] = gscales[id * 3 + 2];
                mw[s] = w;
                status_host[2 + s] = id;
            } else {
                mslot[s] = 0;
                mg[s] = 0.0f;
                mu[s] = 0.0f;
                md[s] = 0.0f;
                mw[s] = 0.0f;
                status_host[2 + s] = -1;
            }
        }
        status_host[1] = miss_mask;
        __threadfence_system();
        status_host[0] = miss_mask ? 2 : 1;
    }
}

extern "C" __global__ void argmax_bf16_partial(
    const uint16_t* __restrict__ logits,
    float* __restrict__ out_val,
    int* __restrict__ out_idx,
    int vocab
) {
    __shared__ float red_v[8];
    __shared__ int red_i[8];
    int tid = (int)threadIdx.x;
    int stride = (int)gridDim.x * (int)blockDim.x;
    float bv = -1e30f;
    int bi = vocab;
    for (int i = (int)blockIdx.x * (int)blockDim.x + tid; i < vocab; i += stride) {
        float v = bf16f(logits[i]);
        if (v > bv || (v == bv && i < bi)) {
            bv = v;
            bi = i;
        }
    }
    int lane = tid & 31;
    int wid = tid >> 5;
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, bv, off);
        int oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (ov > bv || (ov == bv && oi < bi)) {
            bv = ov;
            bi = oi;
        }
    }
    if (lane == 0) {
        red_v[wid] = bv;
        red_i[wid] = bi;
    }
    __syncthreads();
    if (tid < 32) {
        float wv = (tid < 8) ? red_v[tid] : -1e30f;
        int wi = (tid < 8) ? red_i[tid] : vocab;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, wv, off);
            int oi = __shfl_down_sync(0xffffffffu, wi, off);
            if (ov > wv || (ov == wv && oi < wi)) {
                wv = ov;
                wi = oi;
            }
        }
        if (tid == 0) {
            out_val[blockIdx.x] = wv;
            out_idx[blockIdx.x] = wi;
        }
    }
}

extern "C" __global__ void topk_bf16_sample(
    const uint16_t* __restrict__ logits,
    float* __restrict__ out_val,
    int* __restrict__ out_idx,
    int vocab, int k, float temperature
) {
    __shared__ uint32_t used[8192];
    __shared__ float red_v[8];
    __shared__ int red_i[8];
    int tid = (int)threadIdx.x;
    for (int i = tid; i < 8192; i += 256) used[i] = 0;
    __syncthreads();
    for (int s = 0; s < k; s++) {
        float bv = -1e30f;
        int bi = vocab;
        for (int i = tid; i < vocab; i += 256) {
            if (used[i >> 5] & (1u << (i & 31))) continue;
            float v = bf16f(logits[i]) / temperature;
            if (v > bv || (v == bv && i < bi)) {
                bv = v;
                bi = i;
            }
        }
        int lane = tid & 31;
        int wid = tid >> 5;
        #pragma unroll
        for (int off = 16; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, bv, off);
            int oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (ov > bv || (ov == bv && oi < bi)) {
                bv = ov;
                bi = oi;
            }
        }
        if (lane == 0) {
            red_v[wid] = bv;
            red_i[wid] = bi;
        }
        __syncthreads();
        if (tid < 32) {
            float wv = (tid < 8) ? red_v[tid] : -1e30f;
            int wi = (tid < 8) ? red_i[tid] : vocab;
            #pragma unroll
            for (int off = 4; off > 0; off >>= 1) {
                float ov = __shfl_down_sync(0xffffffffu, wv, off);
                int oi = __shfl_down_sync(0xffffffffu, wi, off);
                if (ov > wv || (ov == wv && oi < wi)) {
                    wv = ov;
                    wi = oi;
                }
            }
            if (tid == 0) {
                out_val[s] = wv;
                out_idx[s] = wi;
                if (wi < vocab) used[wi >> 5] |= (1u << (wi & 31));
            }
        }
        __syncthreads();
    }
}


__device__ __forceinline__ void gemv_batch_acc(
    const uint8_t* __restrict__ Wrow,
    const uint8_t* __restrict__ Srow,
    const uint16_t* __restrict__ x,
    int K, int lane, const float* lut, float acc[8], int M
) {
    int nsg = K / 16;
    for (int g = lane; g < nsg; g += 32) {
        uint2 wp = ((const uint2*)Wrow)[g];
        float sc = e4m3f(Srow[g]);
        float wv[16];
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t pk = t ? wp.y : wp.x;
            #pragma unroll
            for (int j = 0; j < 8; j++) wv[t * 8 + j] = lut[(pk >> (4 * j)) & 15u];
        }
        #pragma unroll
        for (int m = 0; m < 8; m++) {
            if (m < M) {
                const uint16_t* xp = x + (size_t)m * K + (g << 4);
                uint4 xa = ((const uint4*)xp)[0];
                uint4 xb = ((const uint4*)xp)[1];
                uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
                float sub = 0.0f;
                #pragma unroll
                for (int t = 0; t < 2; t++) {
                    #pragma unroll
                    for (int j = 0; j < 8; j++) {
                        uint32_t xi = xw[t * 4 + (j >> 1)];
                        float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                        sub += wv[t * 8 + j] * xf;
                    }
                }
                acc[m] += sub * sc;
            }
        }
    }
}

extern "C" __global__ void nvfp4_gemv_rows_batch(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    const uint16_t* __restrict__ x,
    uint16_t* __restrict__ y,
    int N, int K, int M
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    float acc[8];
    #pragma unroll
    for (int m = 0; m < 8; m++) acc[m] = 0.0f;
    gemv_batch_acc(Wrow, Srow, x, K, lane, fp4_lut, acc, M);
    #pragma unroll
    for (int m = 0; m < 8; m++) {
        if (m < M) {
            float a = warp_sum(acc[m]);
            if (lane == 0) y[(size_t)m * N + row] = f2bf(a * gscale);
        }
    }
}

extern "C" __global__ void nvfp4_gemv_multi4_batch(
    const uint8_t* __restrict__ W0, const uint8_t* __restrict__ S0, float g0, uint16_t* __restrict__ y0, int N0,
    const uint8_t* __restrict__ W1, const uint8_t* __restrict__ S1, float g1, uint16_t* __restrict__ y1, int N1,
    const uint8_t* __restrict__ W2, const uint8_t* __restrict__ S2, float g2, uint16_t* __restrict__ y2, int N2,
    const uint8_t* __restrict__ W3, const uint8_t* __restrict__ S3, float g3, uint16_t* __restrict__ y3, int N3,
    const uint16_t* __restrict__ x, int K, int M
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int r = (int)blockIdx.x * 8 + warp;
    int total = N0 + N1 + N2 + N3;
    if (r >= total) return;
    const uint8_t* W;
    const uint8_t* S;
    uint16_t* y;
    float gs;
    int row;
    int N;
    if (r < N0) { W = W0; S = S0; y = y0; gs = g0; row = r; N = N0; }
    else {
        r -= N0;
        if (r < N1) { W = W1; S = S1; y = y1; gs = g1; row = r; N = N1; }
        else {
            r -= N1;
            if (r < N2) { W = W2; S = S2; y = y2; gs = g2; row = r; N = N2; }
            else { r -= N2; W = W3; S = S3; y = y3; gs = g3; row = r; N = N3; }
        }
    }
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    float acc[8];
    #pragma unroll
    for (int m = 0; m < 8; m++) acc[m] = 0.0f;
    gemv_batch_acc(Wrow, Srow, x, K, lane, fp4_lut, acc, M);
    #pragma unroll
    for (int m = 0; m < 8; m++) {
        if (m < M) {
            float a = warp_sum(acc[m]);
            if (lane == 0) y[(size_t)m * N + row] = f2bf(a * gs);
        }
    }
}

extern "C" __global__ void nvfp4_gemv_inject_batch(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ hyper_in,
    const float* __restrict__ inj_w,
    uint16_t* __restrict__ out,
    int N, int K, int M, int hc, int H
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    float acc[8];
    #pragma unroll
    for (int m = 0; m < 8; m++) acc[m] = 0.0f;
    gemv_batch_acc(Wrow, Srow, x, K, lane, fp4_lut, acc, M);
    #pragma unroll
    for (int m = 0; m < 8; m++) {
        if (m < M) {
            float a = warp_sum(acc[m]);
            if (lane == 0) {
                float yv = bf16f(f2bf(a * gscale));
                for (int s = 0; s < hc; s++) {
                    size_t base = (size_t)m * hc * H + (size_t)s * H + row;
                    float v = bf16f(hyper_in[base]) + yv * inj_w[m * hc + s];
                    out[base] = f2bf(v);
                }
            }
        }
    }
}

extern "C" __global__ void nvfp4_gate_up_act_shared_batch(
    const uint8_t* __restrict__ Wg,
    const uint8_t* __restrict__ Sg,
    float gg,
    const uint8_t* __restrict__ Wu,
    const uint8_t* __restrict__ Su,
    float gu,
    const uint16_t* __restrict__ x,
    uint16_t* __restrict__ act,
    int N, int K, int M
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int m = (int)blockIdx.y;
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (m >= M || row >= N) return;
    const uint8_t* Wgr = Wg + (size_t)row * (K / 2);
    const uint8_t* Sgr = Sg + (size_t)row * (K / 16);
    const uint8_t* Wur = Wu + (size_t)row * (K / 2);
    const uint8_t* Sur = Su + (size_t)row * (K / 16);
    const uint16_t* xr = x + (size_t)m * K;
    int nsg = K / 16;
    float accg = 0.0f;
    float accu = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 pg = ((const uint2*)Wgr)[g];
        uint2 pu = ((const uint2*)Wur)[g];
        float sg = e4m3f(Sgr[g]);
        float su = e4m3f(Sur[g]);
        const uint16_t* xp = xr + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t pgs[2] = {pg.x, pg.y};
        uint32_t pus[2] = {pu.x, pu.y};
        float subg = 0.0f;
        float subu = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t a = pgs[t];
            uint32_t b = pus[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                subg += fp4_lut[(a >> (4 * j)) & 15u] * xf;
                subu += fp4_lut[(b >> (4 * j)) & 15u] * xf;
            }
        }
        accg += subg * sg;
        accu += subu * su;
    }
    accg = warp_sum(accg);
    accu = warp_sum(accu);
    if (lane == 0) {
        uint16_t gb = f2bf(accg * gg);
        uint16_t ub = f2bf(accu * gu);
        act[(size_t)m * N + row] = f2bf(siluf(bf16f(gb)) * bf16f(ub));
    }
}

extern "C" __global__ void nvfp4_gate_up_act_entries(
    const uint8_t* __restrict__ Wg,
    const uint8_t* __restrict__ Sg,
    const float* __restrict__ gg,
    const int* __restrict__ slot_idx,
    const uint8_t* __restrict__ Wu,
    const uint8_t* __restrict__ Su,
    const float* __restrict__ gu,
    const int* __restrict__ token_idx,
    const uint16_t* __restrict__ x_base,
    uint16_t* __restrict__ act_base,
    int N, int K,
    int w_slot_stride, int s_slot_stride,
    int x_row_stride, int act_entry_stride
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int e = (int)blockIdx.y;
    int cache_slot = slot_idx[e];
    if (cache_slot < 0) return;
    int tok = token_idx[e];
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint16_t* xr = x_base + (size_t)tok * x_row_stride;
    const uint8_t* Wgr = Wg + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
    const uint8_t* Sgr = Sg + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
    const uint8_t* Wur = Wu + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
    const uint8_t* Sur = Su + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
    int nsg = K / 16;
    float accg = 0.0f;
    float accu = 0.0f;
    for (int g = lane; g < nsg; g += 32) {
        uint2 pg = ((const uint2*)Wgr)[g];
        uint2 pu = ((const uint2*)Wur)[g];
        float sg = e4m3f(Sgr[g]);
        float su = e4m3f(Sur[g]);
        const uint16_t* xp = xr + (g << 4);
        uint4 xa = ((const uint4*)xp)[0];
        uint4 xb = ((const uint4*)xp)[1];
        uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
        uint32_t pgs[2] = {pg.x, pg.y};
        uint32_t pus[2] = {pu.x, pu.y};
        float subg = 0.0f;
        float subu = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            uint32_t a = pgs[t];
            uint32_t b = pus[t];
            #pragma unroll
            for (int j = 0; j < 8; j++) {
                uint32_t xi = xw[t * 4 + (j >> 1)];
                float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                subg += fp4_lut[(a >> (4 * j)) & 15u] * xf;
                subu += fp4_lut[(b >> (4 * j)) & 15u] * xf;
            }
        }
        accg += subg * sg;
        accu += subu * su;
    }
    accg = warp_sum(accg);
    accu = warp_sum(accu);
    if (lane == 0) {
        uint16_t gb = f2bf(accg * gg[e]);
        uint16_t ub = f2bf(accu * gu[e]);
        act_base[(size_t)e * act_entry_stride + row] = f2bf(siluf(bf16f(gb)) * bf16f(ub));
    }
}

extern "C" __global__ void moe_down_accum_batch(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    const float* __restrict__ gscale,
    const int* __restrict__ slot_idx,
    const float* __restrict__ topk_w,
    const uint16_t* __restrict__ x_base,
    const uint16_t* __restrict__ shared_down,
    const uint16_t* __restrict__ shared_gate_logit,
    uint16_t* __restrict__ hidden_out,
    const uint16_t* __restrict__ hyper_in,
    const float* __restrict__ inj_w,
    int hc,
    int H, int K,
    int w_slot_stride, int s_slot_stride, int x_entry_stride,
    int n_slots, int M
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int m = (int)blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= H) return;
    int nsg = K / 16;
    float total = 0.0f;
    for (int slot = 0; slot < n_slots; slot++) {
        int e = m * n_slots + slot;
        int cache_slot = slot_idx[e];
        if (cache_slot < 0) continue;
        const uint8_t* Wrow = W + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
        const uint8_t* Srow = S + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
        const uint16_t* xsrc = x_base + (size_t)e * x_entry_stride;
        float acc = 0.0f;
        for (int g = lane; g < nsg; g += 32) {
            uint2 wp = ((const uint2*)Wrow)[g];
            float sc = e4m3f(Srow[g]);
            const uint16_t* xp = xsrc + (g << 4);
            uint4 xa = ((const uint4*)xp)[0];
            uint4 xb = ((const uint4*)xp)[1];
            uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
            uint32_t packs[2] = {wp.x, wp.y};
            float sub = 0.0f;
            #pragma unroll
            for (int t = 0; t < 2; t++) {
                uint32_t pk = packs[t];
                #pragma unroll
                for (int j = 0; j < 8; j++) {
                    uint32_t nib = (pk >> (4 * j)) & 15u;
                    uint32_t xi = xw[t * 4 + (j >> 1)];
                    float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                    sub += fp4_lut[nib] * xf;
                }
            }
            acc += sub * sc;
        }
        acc = warp_sum(acc);
        if (lane == 0) total += acc * gscale[e] * topk_w[e];
    }
    if (lane == 0) {
        float sig = sigmoidf(bf16f(shared_gate_logit[m]));
        uint16_t sb = f2bf(bf16f(shared_down[(size_t)m * H + row]) * sig);
        total += bf16f(sb);
        uint16_t blk = f2bf(total);
        float bv = bf16f(blk);
        for (int s = 0; s < hc; s++) {
            size_t base = (size_t)m * hc * H + (size_t)s * H + row;
            float v = bf16f(hyper_in[base]) + bv * inj_w[m * hc + s];
            hidden_out[base] = f2bf(v);
        }
    }
}

extern "C" __global__ void hc_up_combine_batch(
    const uint8_t* __restrict__ Wu,
    const uint8_t* __restrict__ Su,
    float gu,
    const uint16_t* __restrict__ down,
    float div,
    const uint16_t* __restrict__ hyper_norm,
    uint16_t* __restrict__ mixed,
    int hc, int H, int K, int M,
    const uint8_t* __restrict__ Winj,
    const uint8_t* __restrict__ Sinj,
    float ginj,
    float* __restrict__ inj_out,
    int do_inject, float inj_div, float inj_mul
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int m = (int)blockIdx.y;
    if (m >= M) return;
    __shared__ float sx[256];
    __shared__ float sh_up[8][4];
    int tid = threadIdx.x;
    if (tid < K) {
        uint16_t xb = f2bf(siluf(bf16f(down[(size_t)m * K + tid]) / div));
        sx[tid] = bf16f(xb);
    }
    __syncthreads();
    int warp = tid >> 5;
    int lane = tid & 31;
    int i = (int)blockIdx.x * 8 + warp;
    if (i >= H) return;
    int s = lane >> 3;
    int sub = lane & 7;
    if (s < hc) {
        size_t row = (size_t)s * H + i;
        const uint8_t* Wrow = Wu + row * (K / 2);
        const uint8_t* Srow = Su + row * (K / 16);
        float acc = 0.0f;
        #pragma unroll
        for (int t = 0; t < 2; t++) {
            int g = sub * 2 + t;
            uint64_t pack = ((const uint64_t*)Wrow)[g];
            float sc = e4m3f(Srow[g]);
            int k0 = g * 16;
            float subv = 0.0f;
            #pragma unroll
            for (int j = 0; j < 16; j++) {
                uint32_t nib = (uint32_t)((pack >> (4 * j)) & 0xF);
                subv += fp4_lut[nib] * sx[k0 + j];
            }
            acc += subv * sc;
        }
        acc += __shfl_down_sync(0xffffffffu, acc, 4, 8);
        acc += __shfl_down_sync(0xffffffffu, acc, 2, 8);
        acc += __shfl_down_sync(0xffffffffu, acc, 1, 8);
        if (sub == 0) {
            uint16_t ub = f2bf(acc * gu);
            sh_up[warp][s] = bf16f(ub);
        }
    }
    __syncwarp();
    if (lane == 0) {
        float acc = 0.0f;
        for (int s2 = 0; s2 < hc; s2++) {
            float w = sigmoidf(sh_up[warp][s2]);
            acc += w * bf16f(hyper_norm[(size_t)m * hc * H + (size_t)s2 * H + i]);
        }
        mixed[(size_t)m * H + i] = f2bf(acc / (float)hc);
    }
    if (do_inject && blockIdx.x < (unsigned)hc) {
        __shared__ float ired[32];
        int s = (int)blockIdx.x;
        int tinj = tid;
        int kinj = hc * H;
        const uint8_t* Wirow = Winj + (size_t)s * (kinj / 2);
        const uint8_t* Sirow = Sinj + (size_t)s * (kinj / 16);
        const uint16_t* xr = hyper_norm + (size_t)m * kinj;
        int nsg = kinj / 16;
        float acc_i = 0.0f;
        for (int g = tinj; g < nsg; g += blockDim.x) {
            uint64_t pack = ((const uint64_t*)Wirow)[g];
            float sc = e4m3f(Sirow[g]);
            int k0 = g * 16;
            float sub = 0.0f;
            #pragma unroll
            for (int j = 0; j < 16; j++) {
                uint32_t nib = (uint32_t)((pack >> (4 * j)) & 0xF);
                sub += fp4_lut[nib] * bf16f(xr[k0 + j]);
            }
            acc_i += sub * sc;
        }
        float sum_i = block_reduce_sum(acc_i, ired);
        if (tid == 0) {
            uint16_t linb = f2bf(sum_i * ginj);
            inj_out[(size_t)m * hc + s] = inj_mul * sigmoidf(bf16f(linb) / inj_div);
        }
    }
}

extern "C" __global__ void hc_inject_w_batch(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    const uint16_t* __restrict__ x,
    float* __restrict__ out_w,
    int N, int K, float div, float mul, int M
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    __shared__ float red[32];
    int s = (int)blockIdx.x;
    int m = (int)blockIdx.y;
    if (s >= N || m >= M) return;
    int tid = threadIdx.x;
    const uint8_t* Wrow = W + (size_t)s * (K / 2);
    const uint8_t* Srow = S + (size_t)s * (K / 16);
    const uint16_t* xr = x + (size_t)m * K;
    int nsg = K / 16;
    float acc = 0.0f;
    for (int g = tid; g < nsg; g += blockDim.x) {
        uint64_t pack = ((const uint64_t*)Wrow)[g];
        float sc = e4m3f(Srow[g]);
        int k0 = g * 16;
        float sub = 0.0f;
        #pragma unroll
        for (int j = 0; j < 16; j++) {
            uint32_t nib = (uint32_t)((pack >> (4 * j)) & 0xF);
            sub += fp4_lut[nib] * bf16f(xr[k0 + j]);
        }
        acc += sub * sc;
    }
    float sum = block_reduce_sum(acc, red);
    if (tid == 0) {
        uint16_t linb = f2bf(sum * gscale);
        out_w[(size_t)m * N + s] = mul * sigmoidf(bf16f(linb) / div);
    }
}

extern "C" __global__ void argmax_bf16_rows(
    const uint16_t* __restrict__ logits,
    float* __restrict__ out_val,
    int* __restrict__ out_idx,
    int vocab, int nblk, int M
) {
    __shared__ float red_v[8];
    __shared__ int red_i[8];
    int m = (int)blockIdx.y;
    if (m >= M) return;
    int tid = (int)threadIdx.x;
    int stride = nblk * (int)blockDim.x;
    const uint16_t* lr = logits + (size_t)m * vocab;
    float bv = -1e30f;
    int bi = vocab;
    for (int i = (int)blockIdx.x * (int)blockDim.x + tid; i < vocab; i += stride) {
        float v = bf16f(lr[i]);
        if (v > bv || (v == bv && i < bi)) { bv = v; bi = i; }
    }
    int lane = tid & 31;
    int wid = tid >> 5;
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, bv, off);
        int oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (ov > bv || (ov == bv && oi < bi)) { bv = ov; bi = oi; }
    }
    if (lane == 0) { red_v[wid] = bv; red_i[wid] = bi; }
    __syncthreads();
    if (tid < 32) {
        float wv = (tid < 8) ? red_v[tid] : -1e30f;
        int wi = (tid < 8) ? red_i[tid] : vocab;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, wv, off);
            int oi = __shfl_down_sync(0xffffffffu, wi, off);
            if (ov > wv || (ov == wv && oi < wi)) { wv = ov; wi = oi; }
        }
        if (tid == 0) {
            out_val[(size_t)m * nblk + blockIdx.x] = wv;
            out_idx[(size_t)m * nblk + blockIdx.x] = wi;
        }
    }
}



extern "C" __global__ void batch_route_topk_host(
    const uint16_t* __restrict__ logits,
    int* __restrict__ flags_host,
    int* __restrict__ ids_out,
    float* __restrict__ weights_out,
    int n_exp, int topk, int norm_topk, int M
) {
    int m = (int)blockIdx.x;
    if (m >= M) return;
    __shared__ float probs[256];
    __shared__ float red[8];
    __shared__ float red_v[8];
    __shared__ int red_i[8];
    __shared__ int sel_id[8];
    __shared__ float sel_val[8];
    __shared__ unsigned char used[256];
    int tid = (int)threadIdx.x;
    float v = -1e30f;
    if (tid < n_exp) v = bf16f(logits[(size_t)m * n_exp + tid]);
    float mx = block_reduce_max(v, red);
    float e = (tid < n_exp) ? expf(v - mx) : 0.0f;
    float sum = block_reduce_sum(e, red);
    if (tid < n_exp) {
        probs[tid] = e / sum;
        used[tid] = 0;
    }
    __syncthreads();
    for (int s = 0; s < topk; s++) {
        float cv = (tid < n_exp && !used[tid]) ? probs[tid] : -1.0f;
        int ci = (tid < n_exp && !used[tid]) ? tid : n_exp;
        #pragma unroll
        for (int off = 16; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, cv, off);
            int oi = __shfl_down_sync(0xffffffffu, ci, off);
            if (ov > cv || (ov == cv && oi < ci)) { cv = ov; ci = oi; }
        }
        int lane = tid & 31;
        int wid = tid >> 5;
        if (lane == 0) { red_v[wid] = cv; red_i[wid] = ci; }
        __syncthreads();
        if (tid < 32) {
            float wv = (tid < 8) ? red_v[tid] : -1.0f;
            int wi = (tid < 8) ? red_i[tid] : n_exp;
            #pragma unroll
            for (int off = 4; off > 0; off >>= 1) {
                float ov = __shfl_down_sync(0xffffffffu, wv, off);
                int oi = __shfl_down_sync(0xffffffffu, wi, off);
                if (ov > wv || (ov == wv && oi < wi)) { wv = ov; wi = oi; }
            }
            if (tid == 0) {
                sel_id[s] = wi;
                sel_val[s] = wv;
                used[wi] = 1;
            }
        }
        __syncthreads();
    }
    if (tid == 0) {
        float wsum = 0.0f;
        for (int s = 0; s < topk; s++) wsum += sel_val[s];
        for (int s = 0; s < 8; s++) {
            if (s < topk) {
                float w = norm_topk ? (sel_val[s] / wsum) : sel_val[s];
                w = bf16f(f2bf(w));
                int id = sel_id[s];
                ((volatile int*)ids_out)[m * 8 + s] = id;
                ((volatile float*)weights_out)[m * 8 + s] = w;
            } else {
                ids_out[m * 8 + s] = -1;
                weights_out[m * 8 + s] = 0.0f;
            }
        }
        __threadfence_system();
        ((volatile int*)flags_host)[m] = 1;
    }
}

extern "C" __global__ void argmax_bf16_mapped(
    const uint16_t* __restrict__ logits,
    float* __restrict__ out_vals,
    int* __restrict__ out_idxs,
    int* __restrict__ flags,
    int vocab, int nblk
) {
    __shared__ float red_v[8];
    __shared__ int red_i[8];
    int tid = (int)threadIdx.x;
    int stride = nblk * (int)blockDim.x;
    float bv = -1e30f;
    int bi = vocab;
    for (int i = (int)blockIdx.x * (int)blockDim.x + tid; i < vocab; i += stride) {
        float v = bf16f(logits[i]);
        if (v > bv || (v == bv && i < bi)) { bv = v; bi = i; }
    }
    int lane = tid & 31;
    int wid = tid >> 5;
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, bv, off);
        int oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (ov > bv || (ov == bv && oi < bi)) { bv = ov; bi = oi; }
    }
    if (lane == 0) { red_v[wid] = bv; red_i[wid] = bi; }
    __syncthreads();
    if (tid < 32) {
        float wv = (tid < 8) ? red_v[tid] : -1e30f;
        int wi = (tid < 8) ? red_i[tid] : vocab;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, wv, off);
            int oi = __shfl_down_sync(0xffffffffu, wi, off);
            if (ov > wv || (ov == wv && oi < wi)) { wv = ov; wi = oi; }
        }
        if (tid == 0) {
            ((volatile float*)out_vals)[blockIdx.x] = wv;
            ((volatile int*)out_idxs)[blockIdx.x] = wi;
            __threadfence_system();
            ((volatile int*)flags)[blockIdx.x] = 1;
        }
    }
}

extern "C" __global__ void argmax_reduce_idx(
    const float* __restrict__ vals,
    const int* __restrict__ idxs,
    int* __restrict__ out_id,
    int nblk
) {
    if (threadIdx.x != 0 || blockIdx.x != 0) return;
    float bv = -1e30f;
    int bi = 0x7fffffff;
    for (int i = 0; i < nblk; i++) {
        float v = ((volatile const float*)vals)[i];
        int idx = ((volatile const int*)idxs)[i];
        if (v > bv || (v == bv && idx < bi)) { bv = v; bi = idx; }
    }
    ((volatile int*)out_id)[0] = bi;
    __threadfence_system();
}

extern "C" __global__ void copy_replay_u16(
    const uint16_t* __restrict__ qkv, uint16_t* __restrict__ dst_qkv,
    const uint16_t* __restrict__ b, uint16_t* __restrict__ dst_b,
    const uint16_t* __restrict__ a, uint16_t* __restrict__ dst_a,
    int n0, int n1, int n2
) {
    int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i < n0) dst_qkv[i] = qkv[i];
    if (i < n1) dst_b[i] = b[i];
    if (i < n2) dst_a[i] = a[i];
}

extern "C" __global__ void batch_route_topk_meta(
    const uint16_t* __restrict__ logits,
    const float* __restrict__ gscales,
    const int* __restrict__ slot_map,
    uint8_t* __restrict__ entries,
    int* __restrict__ flags_host,
    int* __restrict__ ids_out,
    float* __restrict__ weights_out,
    int n_exp, int topk, int norm_topk, int M
) {
    int m = (int)blockIdx.x;
    if (m >= M) return;
    __shared__ float probs[256];
    __shared__ float red[8];
    __shared__ float red_v[8];
    __shared__ int red_i[8];
    __shared__ int sel_id[8];
    __shared__ float sel_val[8];
    __shared__ unsigned char used[256];
    int tid = (int)threadIdx.x;
    float v = -1e30f;
    if (tid < n_exp) v = bf16f(logits[(size_t)m * n_exp + tid]);
    float mx = block_reduce_max(v, red);
    float e = (tid < n_exp) ? expf(v - mx) : 0.0f;
    float sum = block_reduce_sum(e, red);
    if (tid < n_exp) {
        probs[tid] = e / sum;
        used[tid] = 0;
    }
    __syncthreads();
    for (int s = 0; s < topk; s++) {
        float cv = (tid < n_exp && !used[tid]) ? probs[tid] : -1.0f;
        int ci = (tid < n_exp && !used[tid]) ? tid : n_exp;
        #pragma unroll
        for (int off = 16; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, cv, off);
            int oi = __shfl_down_sync(0xffffffffu, ci, off);
            if (ov > cv || (ov == cv && oi < ci)) { cv = ov; ci = oi; }
        }
        int lane = tid & 31;
        int wid = tid >> 5;
        if (lane == 0) { red_v[wid] = cv; red_i[wid] = ci; }
        __syncthreads();
        if (tid < 32) {
            float wv = (tid < 8) ? red_v[tid] : -1.0f;
            int wi = (tid < 8) ? red_i[tid] : n_exp;
            #pragma unroll
            for (int off = 4; off > 0; off >>= 1) {
                float ov = __shfl_down_sync(0xffffffffu, wv, off);
                int oi = __shfl_down_sync(0xffffffffu, wi, off);
                if (ov > wv || (ov == wv && oi < wi)) { wv = ov; wi = oi; }
            }
            if (tid == 0) {
                sel_id[s] = wi;
                sel_val[s] = wv;
                used[wi] = 1;
            }
        }
        __syncthreads();
    }
    if (tid == 0) {
        float wsum = 0.0f;
        for (int s = 0; s < topk; s++) wsum += sel_val[s];
        int* es = (int*)(entries + 0);
        int* et = (int*)(entries + 192);
        float* eg = (float*)(entries + 384);
        float* eu = (float*)(entries + 576);
        float* ed = (float*)(entries + 768);
        float* ew = (float*)(entries + 960);
        int hit = 1;
        for (int s = 0; s < 8; s++) {
            if (s < topk) {
                int id = sel_id[s];
                float w = norm_topk ? (sel_val[s] / wsum) : sel_val[s];
                w = bf16f(f2bf(w));
                int slot = slot_map[id];
                if (slot < 0) { hit = 0; slot = 0; }
                int e = m * topk + s;
                es[e] = slot;
                et[e] = m;
                eg[e] = gscales[id * 3 + 0];
                eu[e] = gscales[id * 3 + 1];
                ed[e] = gscales[id * 3 + 2];
                ew[e] = w;
                ((volatile int*)ids_out)[m * 8 + s] = id;
                ((volatile float*)weights_out)[m * 8 + s] = w;
            } else {
                ids_out[m * 8 + s] = -1;
                weights_out[m * 8 + s] = 0.0f;
            }
        }
        __threadfence();
        __threadfence_system();
        ((volatile int*)flags_host)[m] = hit ? 1 : 2;
    }
}

extern "C" __global__ void gdn_conv_step_batch(
    const uint16_t* __restrict__ x,
    const uint16_t* __restrict__ w,
    uint16_t* __restrict__ state,
    uint16_t* __restrict__ out,
    uint16_t* __restrict__ snap,
    uint16_t* __restrict__ replay,
    int C, int M, int snap_rows
) {
    int c = blockIdx.x * blockDim.x + threadIdx.x;
    if (c >= C) return;
    for (int mi = 0; mi < M; mi++) {
        const uint16_t* xm = x + (size_t)mi * C;
        replay[(size_t)mi * C + c] = xm[c];
        float acc = 0.0f;
        acc += bf16f(w[c * 4 + 0]) * bf16f(state[0 * C + c]);
        acc += bf16f(w[c * 4 + 1]) * bf16f(state[1 * C + c]);
        acc += bf16f(w[c * 4 + 2]) * bf16f(state[2 * C + c]);
        acc += bf16f(w[c * 4 + 3]) * bf16f(xm[c]);
        out[(size_t)mi * C + c] = f2bf(siluf(acc));
        state[0 * C + c] = state[1 * C + c];
        state[1 * C + c] = state[2 * C + c];
        state[2 * C + c] = xm[c];
        if (mi < snap_rows && snap != nullptr) {
            uint16_t* sm = snap + (size_t)mi * 3 * C;
            sm[0 * C + c] = state[0 * C + c];
            sm[1 * C + c] = state[1 * C + c];
            sm[2 * C + c] = state[2 * C + c];
        }
    }
}

extern "C" __global__ void gdn_step_batch(
    const uint16_t* __restrict__ qkv_base,
    const uint16_t* __restrict__ a_base,
    const uint16_t* __restrict__ b_base,
    const uint16_t* __restrict__ A_log,
    const uint16_t* __restrict__ dt_bias,
    const uint16_t* __restrict__ z_base,
    const uint16_t* __restrict__ norm_w,
    float* __restrict__ state,
    uint16_t* __restrict__ out_base,
    float* __restrict__ snap,
    uint16_t* __restrict__ replay_a,
    uint16_t* __restrict__ replay_b,
    int nk, int nv, int dim, float eps,
    int M, int qkv_stride, int ab_stride, int z_stride, int out_stride,
    int snap_rows
) {
    int h = blockIdx.x;
    int tid = threadIdx.x;
    int rep = nv / nk;
    int hk = h / rep;
    __shared__ float qf[128];
    __shared__ float kf[128];
    __shared__ float red[32];
    __shared__ float sh_beta;
    __shared__ float sh_decay;
    float* st = state + (size_t)h * dim * dim;
    for (int mi = 0; mi < M; mi++) {
        __syncthreads();
        const uint16_t* qkv = qkv_base + (size_t)mi * qkv_stride;
        const uint16_t* a = a_base + (size_t)mi * ab_stride;
        const uint16_t* b = b_base + (size_t)mi * ab_stride;
        const uint16_t* z = z_base + (size_t)mi * z_stride;
        uint16_t* out = out_base + (size_t)mi * out_stride;
        if (tid == 0) {
            replay_a[(size_t)mi * nv + h] = a[h];
            replay_b[(size_t)mi * nv + h] = b[h];
            float sig = sigmoidf(bf16f(b[h]));
            sh_beta = bf16f(f2bf(sig));
            float x = bf16f(a[h]) + bf16f(dt_bias[h]);
            float sp = (x > 20.0f) ? x : log1pf(expf(x));
            float g = -expf(bf16f(A_log[h])) * sp;
            sh_decay = expf(g);
        }
        float qv = bf16f(qkv[(size_t)hk * dim + tid]);
        float kv = bf16f(qkv[(size_t)nk * dim + (size_t)hk * dim + tid]);
        float sq = block_reduce_sum(qv * qv, red);
        float sk = block_reduce_sum(kv * kv, red);
        float iq = rsqrtf(sq + 1e-6f) * rsqrtf((float)dim);
        float ik = rsqrtf(sk + 1e-6f);
        qf[tid] = qv * iq;
        kf[tid] = kv * ik;
        __syncthreads();

        float dec = sh_decay;
        float bt = sh_beta;
        float vv = bf16f(qkv[(size_t)2 * nk * dim + (size_t)h * dim + tid]);
        float kvmem = 0.0f;
        for (int k = 0; k < dim; k++) {
            size_t idx = (size_t)k * dim + tid;
            float s = st[idx] * dec;
            st[idx] = s;
            kvmem += s * kf[k];
        }
        float delta = (vv - kvmem) * bt;
        float ov = 0.0f;
        for (int k = 0; k < dim; k++) {
            size_t idx = (size_t)k * dim + tid;
            float s = st[idx] + kf[k] * delta;
            st[idx] = s;
            ov += s * qf[k];
        }
        if (mi < snap_rows && snap != nullptr) {
            float* sp = snap + ((size_t)mi * nv + h) * dim * dim;
            for (int k = 0; k < dim; k++) {
                sp[(size_t)k * dim + tid] = st[(size_t)k * dim + tid];
            }
        }
        uint16_t ovb = f2bf(ov);
        float xb = bf16f(ovb);
        float ss = block_reduce_sum(xb * xb, red);
        float inv = rsqrtf(ss / (float)dim + eps);
        float y = xb * inv;
        float yb = bf16f(f2bf(y));
        float prod = bf16f(f2bf(yb * bf16f(norm_w[tid])));
        float gg = sigmoidf(bf16f(z[(size_t)h * dim + tid]));
        out[(size_t)h * dim + tid] = f2bf(prod * gg);
    }
}

extern "C" __global__ void nvfp4_gemv_rows_batch_tok(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    const uint16_t* __restrict__ x,
    uint16_t* __restrict__ y,
    int N, int K, int M
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int m = (int)blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    float acc[8];
    #pragma unroll
    for (int mm = 0; mm < 8; mm++) acc[mm] = 0.0f;
    gemv_batch_acc(Wrow, Srow, x + (size_t)m * K, K, lane, fp4_lut, acc, 1);
    float a = warp_sum(acc[0]);
    if (lane == 0) y[(size_t)m * N + row] = f2bf(a * gscale);
}

extern "C" __global__ void attn_qk_prep_dyn_batch(
    const uint16_t* __restrict__ q_raw_base,
    const uint16_t* __restrict__ k_raw_base,
    const uint16_t* __restrict__ v_raw_base,
    const uint16_t* __restrict__ q_norm_w,
    const uint16_t* __restrict__ k_norm_w,
    const float* __restrict__ cos_base,
    uint16_t* __restrict__ q_out_base,
    uint16_t* __restrict__ gate_out_base,
    uint16_t* __restrict__ k_out_base,
    uint16_t* __restrict__ k_cache,
    uint16_t* __restrict__ v_cache,
    const int* __restrict__ pos_ptr,
    int n_heads, int n_kv, int head_dim, int max_ctx, int rope_half, float eps,
    int M, int q_raw_stride, int k_raw_stride, int v_raw_stride,
    int q_out_stride, int gate_stride, int k_out_stride
) {
    int blk = blockIdx.x;
    int tid = threadIdx.x;
    __shared__ float tmp[256];
    __shared__ float red[32];
    for (int mi = 0; mi < M; mi++) {
        __syncthreads();
        int pos = pos_ptr[mi];
        const float* cosv = cos_base + (size_t)pos * (size_t)(2 * rope_half);
        const float* sinv = cosv + rope_half;
        const uint16_t* q_raw = q_raw_base + (size_t)mi * q_raw_stride;
        const uint16_t* k_raw = k_raw_base + (size_t)mi * k_raw_stride;
        const uint16_t* v_raw = v_raw_base + (size_t)mi * v_raw_stride;
        uint16_t* q_out = q_out_base + (size_t)mi * q_out_stride;
        uint16_t* gate_out = gate_out_base + (size_t)mi * gate_stride;
        uint16_t* k_out = k_out_base + (size_t)mi * k_out_stride;
        if (blk < n_heads) {
            int h = blk;
            const uint16_t* raw = q_raw + (size_t)h * 2 * head_dim;
            float v = bf16f(raw[tid]);
            float ss = block_reduce_sum(v * v, red);
            float inv = rsqrtf(ss / (float)head_dim + eps);
            tmp[tid] = v * inv * (1.0f + bf16f(q_norm_w[tid]));
            gate_out[(size_t)h * head_dim + tid] = raw[head_dim + tid];
            __syncthreads();
            if (tid < rope_half) {
                float x1 = tmp[tid];
                float x2 = tmp[tid + rope_half];
                float c = cosv[tid];
                float sn = sinv[tid];
                q_out[(size_t)h * head_dim + tid] = f2bf(x1 * c - x2 * sn);
                q_out[(size_t)h * head_dim + tid + rope_half] = f2bf(x2 * c + x1 * sn);
            } else if (tid >= 2 * rope_half) {
                q_out[(size_t)h * head_dim + tid] = f2bf(tmp[tid]);
            }
        } else if (blk < n_heads + n_kv) {
            int kh = blk - n_heads;
            const uint16_t* raw = k_raw + (size_t)kh * head_dim;
            float v = bf16f(raw[tid]);
            float ss = block_reduce_sum(v * v, red);
            float inv = rsqrtf(ss / (float)head_dim + eps);
            tmp[tid] = v * inv * (1.0f + bf16f(k_norm_w[tid]));
            __syncthreads();
            size_t ci = ((size_t)kh * max_ctx + pos) * head_dim;
            if (tid < rope_half) {
                float x1 = tmp[tid];
                float x2 = tmp[tid + rope_half];
                float c = cosv[tid];
                float sn = sinv[tid];
                uint16_t a0 = f2bf(x1 * c - x2 * sn);
                uint16_t a1 = f2bf(x2 * c + x1 * sn);
                k_out[(size_t)kh * head_dim + tid] = a0;
                k_out[(size_t)kh * head_dim + tid + rope_half] = a1;
                k_cache[ci + tid] = a0;
                k_cache[ci + tid + rope_half] = a1;
            } else if (tid >= 2 * rope_half) {
                uint16_t a = f2bf(tmp[tid]);
                k_out[(size_t)kh * head_dim + tid] = a;
                k_cache[ci + tid] = a;
            }
        } else {
            int kh = blk - (n_heads + n_kv);
            if (kh >= n_kv) break;
            size_t ci = ((size_t)kh * max_ctx + pos) * head_dim;
            v_cache[ci + tid] = v_raw[(size_t)kh * head_dim + tid];
        }
    }
}

extern "C" __global__ void attn_decode_dyn_batch(
    const uint16_t* __restrict__ q_base,
    const uint16_t* __restrict__ gate_base,
    const uint16_t* __restrict__ k_cache,
    const uint16_t* __restrict__ v_cache,
    uint16_t* __restrict__ out_base,
    const int* __restrict__ pos_ptr,
    int max_ctx, int n_heads, int n_kv, int head_dim, float scale,
    int M, int q_stride, int gate_stride, int out_stride
) {
    extern __shared__ float scores[];
    __shared__ float qs[256];
    __shared__ float red[32];
    int h = blockIdx.x;
    int tid = threadIdx.x;
    int rep = n_heads / n_kv;
    int kvh = h / rep;
    const uint16_t* kb = k_cache + (size_t)kvh * max_ctx * head_dim;
    const uint16_t* vb = v_cache + (size_t)kvh * max_ctx * head_dim;
    for (int mi = 0; mi < M; mi++) {
        __syncthreads();
        int len = pos_ptr[mi] + 1;
        const uint16_t* q = q_base + (size_t)mi * q_stride;
        const uint16_t* gate = gate_base + (size_t)mi * gate_stride;
        uint16_t* out = out_base + (size_t)mi * out_stride;
        const uint16_t* qh = q + (size_t)h * head_dim;
        qs[tid] = bf16f(qh[tid]);
        __syncthreads();
        float lmax = -1e30f;
        for (int p = tid; p < len; p += blockDim.x) {
            const uint16_t* kr = kb + (size_t)p * head_dim;
            float dot = 0.0f;
            for (int d = 0; d < head_dim; d++) dot += qs[d] * bf16f(kr[d]);
            float sc = dot * scale;
            scores[p] = sc;
            if (sc > lmax) lmax = sc;
        }
        float mx = block_reduce_max(lmax, red);
        float lsum = 0.0f;
        for (int p = tid; p < len; p += blockDim.x) {
            float e = expf(scores[p] - mx);
            scores[p] = e;
            lsum += e;
        }
        float sum = block_reduce_sum(lsum, red);
        for (int p = tid; p < len; p += blockDim.x) scores[p] /= sum;
        __syncthreads();
        float acc = 0.0f;
        for (int p = 0; p < len; p++) {
            acc += scores[p] * bf16f(vb[(size_t)p * head_dim + tid]);
        }
        float g = sigmoidf(bf16f(gate[(size_t)h * head_dim + tid]));
        out[(size_t)h * head_dim + tid] = f2bf(acc * g);
    }
}

extern "C" __global__ void moe_down_accum_shared_batch(
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    const float* __restrict__ gscale,
    const int* __restrict__ slot_idx,
    const float* __restrict__ topk_w,
    const uint16_t* __restrict__ x_base,
    const uint16_t* __restrict__ shared_down,
    const uint16_t* __restrict__ shared_gate_logit,
    uint16_t* __restrict__ hidden_out,
    const uint16_t* __restrict__ hyper_in,
    const float* __restrict__ inj_w,
    int hc,
    int H, int K,
    int w_slot_stride, int s_slot_stride, int x_entry_stride,
    int n_slots, int M,
    const uint8_t* __restrict__ sW,
    const uint8_t* __restrict__ sS,
    float sgs,
    const uint16_t* __restrict__ sact
) {
    __shared__ float fp4_lut[16];
    if (threadIdx.x < 16) fp4_lut[threadIdx.x] = fp4f((uint32_t)threadIdx.x);
    __syncthreads();
    int m = (int)blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= H) return;
    int nsg = K / 16;
    float total = 0.0f;
    for (int slot = 0; slot < n_slots; slot++) {
        int e = m * n_slots + slot;
        int cache_slot = slot_idx[e];
        if (cache_slot < 0) continue;
        const uint8_t* Wrow = W + (size_t)cache_slot * w_slot_stride + (size_t)row * (K / 2);
        const uint8_t* Srow = S + (size_t)cache_slot * s_slot_stride + (size_t)row * (K / 16);
        const uint16_t* xsrc = x_base + (size_t)e * x_entry_stride;
        float acc = 0.0f;
        for (int g = lane; g < nsg; g += 32) {
            uint2 wp = ((const uint2*)Wrow)[g];
            float sc = e4m3f(Srow[g]);
            const uint16_t* xp = xsrc + (g << 4);
            uint4 xa = ((const uint4*)xp)[0];
            uint4 xb = ((const uint4*)xp)[1];
            uint32_t xw[8] = {xa.x, xa.y, xa.z, xa.w, xb.x, xb.y, xb.z, xb.w};
            uint32_t packs[2] = {wp.x, wp.y};
            float sub = 0.0f;
            #pragma unroll
            for (int t = 0; t < 2; t++) {
                uint32_t pk = packs[t];
                #pragma unroll
                for (int j = 0; j < 8; j++) {
                    uint32_t nib = (pk >> (4 * j)) & 15u;
                    uint32_t xi = xw[t * 4 + (j >> 1)];
                    float xf = (j & 1) ? __uint_as_float(xi & 0xFFFF0000u) : __uint_as_float(xi << 16);
                    sub += fp4_lut[nib] * xf;
                }
            }
            acc += sub * sc;
        }
        acc = warp_sum(acc);
        if (lane == 0) total += acc * gscale[e] * topk_w[e];
    }
    float sacc[8];
    #pragma unroll
    for (int mm = 0; mm < 8; mm++) sacc[mm] = 0.0f;
    const uint8_t* sWrow = sW + (size_t)row * (K / 2);
    const uint8_t* sSrow = sS + (size_t)row * (K / 16);
    gemv_batch_acc(sWrow, sSrow, sact + (size_t)m * K, K, lane, fp4_lut, sacc, 1);
    float ssum = warp_sum(sacc[0]);
    if (lane == 0) {
        uint16_t sdown = f2bf(ssum * sgs);
        float sig = sigmoidf(bf16f(shared_gate_logit[m]));
        uint16_t sb = f2bf(bf16f(sdown) * sig);
        total += bf16f(sb);
        uint16_t blk = f2bf(total);
        float bv = bf16f(blk);
        for (int s = 0; s < hc; s++) {
            size_t base = (size_t)m * hc * H + (size_t)s * H + row;
            float v = bf16f(hyper_in[base]) + bv * inj_w[m * hc + s];
            hidden_out[base] = f2bf(v);
        }
    }
}

extern "C" __global__ void hc_norm_down_batch(
    const uint16_t* __restrict__ x,
    const float* __restrict__ wnorm,
    uint16_t* __restrict__ hyper_norm,
    const uint8_t* __restrict__ W,
    const uint8_t* __restrict__ S,
    float gscale,
    uint16_t* __restrict__ y,
    int hc, int H, int K, int N, float eps, int M
) {
    int m = (int)blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    __shared__ float red[32];
    __shared__ __align__(16) uint16_t sx[8192];
    __shared__ float fp4_lut[16];
    const uint16_t* xm = x + (size_t)m * K;
    for (int g = 0; g < hc; g++) {
        const uint16_t* xg = xm + (size_t)g * H;
        float ss = 0.0f;
        for (int i = tid; i < H; i += (int)blockDim.x) {
            float v = bf16f(xg[i]);
            ss += v * v;
        }
        float sum = block_reduce_sum(ss, red);
        float inv = rsqrtf(sum / (float)H + eps);
        const float* wg = wnorm + (size_t)g * H;
        uint16_t* outg = hyper_norm + (size_t)m * K + (size_t)g * H;
        for (int i = tid; i < H; i += (int)blockDim.x) {
            float v = bf16f(xg[i]) * inv * (1.0f + wg[i]);
            uint16_t b = f2bf(v);
            sx[(size_t)g * H + i] = b;
            if (blockIdx.x == 0) outg[i] = b;
        }
    }
    if (tid < 16) fp4_lut[tid] = fp4f((uint32_t)tid);
    __syncthreads();
    int warp = tid >> 5;
    int lane = tid & 31;
    int row = (int)blockIdx.x * 8 + warp;
    if (row >= N) return;
    const uint8_t* Wrow = W + (size_t)row * (K / 2);
    const uint8_t* Srow = S + (size_t)row * (K / 16);
    float acc[8];
    #pragma unroll
    for (int mm = 0; mm < 8; mm++) acc[mm] = 0.0f;
    gemv_batch_acc(Wrow, Srow, sx, K, lane, fp4_lut, acc, 1);
    float a = warp_sum(acc[0]);
    if (lane == 0) y[(size_t)m * N + row] = f2bf(a * gscale);
}
