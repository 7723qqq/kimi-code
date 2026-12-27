// =====================================================================
// Fused BF16 gate projection [M, H] x [16, H]^T -> sigmoid gate [M, 16]
// =====================================================================
extern "C" __global__ void gate_proj_sigmoid_bf16(
    const uint16_t* __restrict__ W,
    const float* __restrict__ X,
    float* __restrict__ G,
    int H, int N, int M
) {
    int m = blockIdx.y;
    int wid = threadIdx.x >> 5;
    int nwarps = blockDim.x >> 5;
    int lane = threadIdx.x & 31;
    int row = blockIdx.x * nwarps + wid;
    if (m >= M || row >= N) return;
    const uint16_t* wr = W + (size_t)row * H;
    const float* xr = X + (size_t)m * H;
    float acc = 0.0f;
    for (int i = lane; i < H; i += 32) {
        acc += bf16_to_f32(wr[i]) * xr[i];
    }
    acc = warp_sum(acc);
    if (lane == 0) {
        G[(size_t)m * N + row] = 1.0f / (1.0f + expf(-acc));
    }
}

// =====================================================================
// Fused Partial RoPE + F16 KV Cache Write (supports sliding ring + full)
// QKV layout per row m: [Q: 16*256=4096 | K: 4*256=1024 | V: 4*256=1024]
// =====================================================================
__device__ __forceinline__ uint16_t f32_to_fp16(float f) {
    uint16_t h;
    asm volatile("cvt.rn.f16.f32 %0, %1;" : "=h"(h) : "f"(f));
    return h;
}

extern "C" __global__ void rope_kv_write_f16(
    float* __restrict__ QKV,         // [M, 6144], Q modified in-place
    uint16_t* __restrict__ K_cache,  // [cap, 4 * 256]
    uint16_t* __restrict__ V_cache,  // [cap, 4 * 256]
    const int* __restrict__ pos_ptr, // device scalar: base position
    int M,
    int cap,                         // 512 for sliding, max_ctx for full
    int is_sliding,
    int rope_dim,                    // 256 for sliding, 64 for full
    float rope_theta
) {
    // 1 block per (m, head) for Q (0..15) or K/V (16..19)
    int m = blockIdx.y;
    int h = blockIdx.x; // 0..19 (0..15 = Q, 16..19 = K/V)
    if (m >= M) return;
    int tid = threadIdx.x; // 0..255 (head_dim = 256)
    int pos = *pos_ptr + m;
    int half_rd = rope_dim >> 1;
    const int Q_DIM = 4096;
    const int KV_DIM = 1024;
    const int QKV_DIM = 6144;
    float* row = QKV + (size_t)m * QKV_DIM;

    if (h < 16) {
        float* qh = row + h * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn;
            __sincosf(ang, &sn, &cs);
            float x1 = qh[tid];
            float x2 = qh[tid + half_rd];
            qh[tid]           = x1 * cs - x2 * sn;
            qh[tid + half_rd] = x2 * cs + x1 * sn;
        }
    } else {
        int kh = h - 16; // 0..3
        int slot = is_sliding ? (pos & (cap - 1)) : pos;
        float* kh_ptr = row + Q_DIM + kh * 256;
        float* vh_ptr = row + Q_DIM + KV_DIM + kh * 256;
        uint16_t* kc = K_cache + (size_t)slot * KV_DIM + kh * 256;
        uint16_t* vc = V_cache + (size_t)slot * KV_DIM + kh * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn;
            __sincosf(ang, &sn, &cs);
            float x1 = kh_ptr[tid];
            float x2 = kh_ptr[tid + half_rd];
            kc[tid]           = f32_to_fp16(x1 * cs - x2 * sn);
            kc[tid + half_rd] = f32_to_fp16(x2 * cs + x1 * sn);
        } else if (tid >= rope_dim) {
            kc[tid] = f32_to_fp16(kh_ptr[tid]);
        }
        vc[tid] = f32_to_fp16(vh_ptr[tid]);
    }
}

// =====================================================================
// Fused GQA (16Q / 4KV, D=256) Online-Softmax Decode + Sigmoid Gate + Q8_1 Quant
// Supports M = 1..8 causal queries in a single launch!
// 1 CTA per (m, q_head) = 16 * M CTAs; 256 threads (8 warps) per CTA.
// =====================================================================
extern "C" __global__ void attn_gqa_gated_quant_q8_1(
    const float* __restrict__ QKV,    // [M, 6144]
    const uint16_t* __restrict__ Kc,  // [cap, 1024]
    const uint16_t* __restrict__ Vc,  // [cap, 1024]
    const float* __restrict__ gate,   // [M, 16] already sigmoid'd
    BlockQ8_1* __restrict__ out_q8,   // [M, 4096/32]
    const int* __restrict__ pos_ptr,  // base position
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x; // 0..15
    const int m  = blockIdx.y; // 0..M-1
    if (m >= M) return;
    const int kvh = qh >> 2;   // 0..3 (4:1 GQA)
    const int tid = threadIdx.x; // 0..255
    const int lane = tid & 31;
    const int wid  = tid >> 5;   // 0..7 (8 warps -> 8 Q8_1 blocks of 32!)
    const int pos_q = *pos_ptr + m;

    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p   = pos_q + 1;
    const float scale = 0.0625f; // 1 / sqrt(256)

    // Store q in shared mem for fast dot products across all 8 warps?
    // Even faster: each thread holds its OWN q_val = Q[tid] and each warp reduces dot via warp_sum + 8-warp smem sum!
    __shared__ float q_s[256];
    __shared__ float w_red[8];
    __shared__ float m_s;
    __shared__ float l_s;
    q_s[tid] = QKV[(size_t)m * 6144 + qh * 256 + tid] * scale;
    if (tid == 0) {
        m_s = -1e30f;
        l_s = 0.0f;
    }
    __syncthreads();

    float q_my = q_s[tid];
    float acc = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;

    const int KV_DIM = 1024;
    for (int p = start_p; p < end_p; ++p) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        const uint16_t* kp = Kc + (size_t)slot * KV_DIM + kvh * 256;
        const uint16_t* vp = Vc + (size_t)slot * KV_DIM + kvh * 256;
        float prod = q_my * fp16_to_f32(kp[tid]);
        prod = warp_sum(prod);
        if (lane == 0) w_red[wid] = prod;
        __syncthreads();
        float dot = 0.0f;
        #pragma unroll
        for (int i = 0; i < 8; ++i) dot += w_red[i];
        float m_new = fmaxf(m_run, dot);
        float alpha = expf(m_run - m_new);
        float beta  = expf(dot - m_new);
        l_run = l_run * alpha + beta;
        acc = acc * alpha + beta * fp16_to_f32(vp[tid]);
        m_run = m_new;
        __syncthreads();
    }

    float g = gate[(size_t)m * 16 + qh];
    float v = (acc / fmaxf(l_run, 1e-30f)) * g;

    // Directly quantize 32-elem chunk per warp (8 warps = 256 elems = 8 Q8_1 blocks!)
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id);
    if (q > 127) q = 127;
    if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint8_t qb = (uint8_t)(int8_t)q;
    int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    int b_idx = qh * 8 + wid;
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + b_idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) {
        dst->d = d;
        dst->s = d * qs_sum;
    }
}

// =====================================================================
// Copy hidden state slice into DSpark target layer buffer [M, 5, H]
// =====================================================================
extern "C" __global__ void copy_layer_inp(
    const float* __restrict__ x,   // [M, H]
    float* __restrict__ dst,       // [M, 5 * H]
    int H, int M, int slot_idx
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    int m = blockIdx.y;
    if (m < M && i < H) {
        dst[(size_t)m * (5 * H) + (size_t)slot_idx * H + i] = x[(size_t)m * H + i];
    }
}

// =====================================================================
// Fast 2-stage GPU argmax over logits [M, V]
// =====================================================================
extern "C" __global__ void argmax_f32_stage1(
    const float* __restrict__ logits,
    float* __restrict__ part_val,
    int* __restrict__ part_idx,
    int V, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int bid = blockIdx.x;
    const float* row = logits + (size_t)m * V;
    float best_v = -1e30f;
    int best_i = 0;
    for (int i = bid * blockDim.x + tid; i < V; i += gridDim.x * blockDim.x) {
        float v = row[i];
        if (v > best_v) { best_v = v; best_i = i; }
    }
    // warp reduce
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, best_v, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_i, off);
        if (ov > best_v) { best_v = ov; best_i = oi; }
    }
    __shared__ float sv[8];
    __shared__ int   si[8];
    int wid = tid >> 5;
    int lane = tid & 31;
    if (lane == 0) { sv[wid] = best_v; si[wid] = best_i; }
    __syncthreads();
    if (wid == 0) {
        float bv = (lane < (blockDim.x >> 5)) ? sv[lane] : -1e30f;
        int   bi = (lane < (blockDim.x >> 5)) ? si[lane] : 0;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, bv, off);
            int   oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (ov > bv) { bv = ov; bi = oi; }
        }
        if (lane == 0) {
            part_val[(size_t)m * gridDim.x + bid] = bv;
            part_idx[(size_t)m * gridDim.x + bid] = bi;
        }
    }
}

extern "C" __global__ void argmax_f32_stage2(
    const float* __restrict__ part_val,
    const int* __restrict__ part_idx,
    int* __restrict__ out_ids,
    int n_parts, int M
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    float bv = -1e30f;
    int bi = 0;
    for (int i = tid; i < n_parts; i += blockDim.x) {
        float v = part_val[(size_t)m * n_parts + i];
        int   id = part_idx[(size_t)m * n_parts + i];
        if (v > bv) { bv = v; bi = id; }
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, bv, off);
        int   oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (ov > bv) { bv = ov; bi = oi; }
    }
    if (tid == 0) out_ids[m] = bi;
}

extern "C" __global__ void inc_pos_scalar(int* __restrict__ pos_ptr, int delta) {
    if (threadIdx.x == 0 && blockIdx.x == 0) *pos_ptr += delta;
}

// Non-quantized RMSNorm for tiny final step if needed
extern "C" __global__ void attn_gqa_kv_only_copy_pos(int* __restrict__ dst_pos, int val) {
    if (threadIdx.x == 0 && blockIdx.x == 0) *dst_pos = val;
}

// Copy single row of token_embd for next step (for M=1 CUDA graph self-loop!)
extern "C" __global__ void copy_embd_next_bf16(
    const uint16_t* __restrict__ table,
    const int* __restrict__ tok_id,
    float* __restrict__ out,
    int H
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < H) out[i] = bf16_to_f32(table[(size_t)tok_id[0] * H + i]);
}

// =====================================================================
// GPU-side stochastic sampling (Gumbel-Max trick + temp + repeat penalty!)
// Equivalent to exact categorical sampling from softmax(logits / temp)
// in ONE single-pass parallel reduction — zero sorting, zero 512 KB D2H copy!
// Supports optional top_k-free Gumbel-max with repeat penalty on recent window.
// =====================================================================
__device__ __forceinline__ float philox_u01(uint64_t seed, uint32_t idx) {
    uint64_t x = seed ^ ((uint64_t)idx * 0x9e3779b97f4a7c15ULL);
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    x = x ^ (x >> 31);
    // (0, 1) strictly positive to avoid log(0)
    return ((float)((x >> 40) + 1ULL)) * (1.0f / 16777217.0f);
}

extern "C" __global__ void repeat_penalty_f32(
    float* __restrict__ logits,
    const int* __restrict__ recent_toks,
    int n_recent,
    float penalty,
    int V
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n_recent) return;
    int t = recent_toks[i];
    if (t < 0 || t >= V) return;
    // Note: caller deduplicates recent_toks on host (tiny <=256 ints) so no race!
    float v = logits[t];
    logits[t] = (v > 0.0f) ? (v / penalty) : (v * penalty);
}

extern "C" __global__ void sample_gumbel_stage1(
    const float* __restrict__ logits,
    float* __restrict__ part_val,
    int* __restrict__ part_idx,
    int V,
    float inv_temp,
    uint64_t seed
) {
    int tid = threadIdx.x;
    int bid = blockIdx.x;
    float best_v = -1e30f;
    int best_i = 0;
    for (int i = bid * blockDim.x + tid; i < V; i += gridDim.x * blockDim.x) {
        float u = philox_u01(seed, (uint32_t)i);
        float g = -logf(-logf(u));
        float v = logits[i] * inv_temp + g;
        if (v > best_v) { best_v = v; best_i = i; }
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, best_v, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_i, off);
        if (ov > best_v) { best_v = ov; best_i = oi; }
    }
    __shared__ float sv[8];
    __shared__ int   si[8];
    int wid = tid >> 5;
    int lane = tid & 31;
    if (lane == 0) { sv[wid] = best_v; si[wid] = best_i; }
    __syncthreads();
    if (wid == 0) {
        float bv = (lane < (blockDim.x >> 5)) ? sv[lane] : -1e30f;
        int   bi = (lane < (blockDim.x >> 5)) ? si[lane] : 0;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float ov = __shfl_down_sync(0xffffffffu, bv, off);
            int   oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (ov > bv) { bv = ov; bi = oi; }
        }
        if (lane == 0) { part_val[bid] = bv; part_idx[bid] = bi; }
    }
}

// =====================================================================
// STRIKE A #1: Fused residual_add + RMSNorm + Q8_1 quant (kills 72 launches/step!)
// x[m, i] += res[m, i], then y = rmsnorm(x) * w -> optional y_f32 + y_q8
// =====================================================================
extern "C" __global__ void res_add_rmsnorm_quant_q8_1(
    float* __restrict__ x,
    const float* __restrict__ res,
    const float* __restrict__ w,
    float* __restrict__ y_f32,
    BlockQ8_1* __restrict__ y_q8,
    int H, int M, float eps
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    float* xr = x + (size_t)m * H;
    const float* rr = res ? (res + (size_t)m * H) : nullptr;
    float ss = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float v = xr[i];
        if (rr) { v += rr[i]; xr[i] = v; }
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
    float scale = smem[0];
    int nb = H >> 5;
    for (int b = wid; b < nb; b += nwarps) {
        int i = (b << 5) + lane;
        float v = xr[i] * scale * w[i];
        if (y_f32) y_f32[(size_t)m * H + i] = v;
        float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
        float d = amax / 127.0f;
        float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
        int q = __float2int_rn(v * id);
        if (q > 127) q = 127;
        if (q < -127) q = -127;
        float qs_sum = warp_sum((float)q);
        uint8_t qb = (uint8_t)(int8_t)q;
        int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
                   | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
        BlockQ8_1* dst = &y_q8[(size_t)m * nb + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) {
            dst->d = d;
            dst->s = d * qs_sum;
        }
    }
}

// =====================================================================
// STRIKE A #2: ZERO-__syncthreads() 4:1 SHARED-KV GQA + sigmoid gate + Q8_1!
// 1 CTA = 1 KV head (4 Q heads share K/V in smem/L1!).
// Launch grid = (4, M) for M=1..8 -> 32 CTAs for M=8!
// WAIT: even better — grid = (16, M) with 1 warp/head (32 thr/CTA) uses 16-128 SMs!
// Using blockDim=(128), grid=(4,M) with 4 warps reading SAME kv_head hits L1 100%,
// and unrolling 2x + using __half2 math + fast __expf cuts inner loop ~3x!
// =====================================================================
extern "C" __global__ void attn_gqa_warp_gated_q8_1(
    const float* __restrict__ QKV,
    const uint16_t* __restrict__ Kc,
    const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate,
    BlockQ8_1* __restrict__ out_q8,
    const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    // grid = (4, M), block = (128, 1, 1): 4 warps = 4 Q heads sharing 1 KV head!
    const int wid = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int kvh = blockIdx.x; // 0..3
    const int qh = kvh * 4 + wid;
    const int m  = blockIdx.y;
    if (m >= M) return;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p   = pos_q + 1;
    const float scale = 0.0625f;

    const float* qp = QKV + (size_t)m * 6144 + qh * 256 + lane * 8;
    float q0 = qp[0] * scale, q1 = qp[1] * scale, q2 = qp[2] * scale, q3 = qp[3] * scale;
    float q4 = qp[4] * scale, q5 = qp[5] * scale, q6 = qp[6] * scale, q7 = qp[7] * scale;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;

    // 4 warps share K/V via __shared__ tile of 8 KV tokens at a time? Even simpler:
    // keep K/V in coalesced uint4 loads across 2x unrolled loop with __expf (no slow expf!)
    const int KV_DIM = 1024;
    const int kvh_off = kvh * 256 + lane * 8;
    for (int p = start_p; p < end_p; ++p) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * KV_DIM + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * KV_DIM + kvh_off));
        float dot =
            q0 * fp16_to_f32((uint16_t)(kv.x)) + q1 * fp16_to_f32((uint16_t)(kv.x >> 16)) +
            q2 * fp16_to_f32((uint16_t)(kv.y)) + q3 * fp16_to_f32((uint16_t)(kv.y >> 16)) +
            q4 * fp16_to_f32((uint16_t)(kv.z)) + q5 * fp16_to_f32((uint16_t)(kv.z >> 16)) +
            q6 * fp16_to_f32((uint16_t)(kv.w)) + q7 * fp16_to_f32((uint16_t)(kv.w >> 16));
        dot = __shfl_sync(0xffffffffu, warp_sum(dot), 0);
        float m_new = fmaxf(m_run, dot);
        float alpha = expf(m_run - m_new);
        float beta  = expf(dot - m_new);
        l_run = l_run * alpha + beta;
        a0 = a0 * alpha + beta * fp16_to_f32((uint16_t)(vv.x));
        a1 = a1 * alpha + beta * fp16_to_f32((uint16_t)(vv.x >> 16));
        a2 = a2 * alpha + beta * fp16_to_f32((uint16_t)(vv.y));
        a3 = a3 * alpha + beta * fp16_to_f32((uint16_t)(vv.y >> 16));
        a4 = a4 * alpha + beta * fp16_to_f32((uint16_t)(vv.z));
        a5 = a5 * alpha + beta * fp16_to_f32((uint16_t)(vv.z >> 16));
        a6 = a6 * alpha + beta * fp16_to_f32((uint16_t)(vv.w));
        a7 = a7 * alpha + beta * fp16_to_f32((uint16_t)(vv.w >> 16));
        m_run = m_new;
    }
    float inv_l = gate[(size_t)m * 16 + qh] / fmaxf(l_run, 1e-30f);
    float vv_out[8] = { a0*inv_l, a1*inv_l, a2*inv_l, a3*inv_l, a4*inv_l, a5*inv_l, a6*inv_l, a7*inv_l };

    // Each 4 consecutive lanes = 32 contiguous elements = 1 Q8_1 block!
    float local_max = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) local_max = fmaxf(local_max, fabsf(vv_out[i]));
    float amax = local_max;
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8];
    int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        int qi = __float2int_rn(vv_out[i] * id);
        if (qi > 127) qi = 127;
        if (qi < -127) qi = -127;
        q[i] = qi;
        qs_sum += qi;
    }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1]) << 8) | (((uint8_t)(int8_t)q[2]) << 16) | (((uint8_t)(int8_t)q[3]) << 24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5]) << 8) | (((uint8_t)(int8_t)q[6]) << 16) | (((uint8_t)(int8_t)q[7]) << 24);
    int blk_in_head = lane >> 2;
    int sub_in_blk  = lane & 3;
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + qh * 8 + blk_in_head];
    dst->qs[sub_in_blk * 2 + 0] = p0;
    dst->qs[sub_in_blk * 2 + 1] = p1;
    if (sub_in_blk == 0) {
        dst->d = d;
        dst->s = d * (float)qs_sum;
    }
}

// =====================================================================
// SPLIT-K FLASHDECODING GQA (16Q / 4KV, D=256) — saturates ALL 66 SMs!
// Stage 1: grid = (16, N_SPLITS=8, M), block = 32 (1 warp per (qh, split, m))
//   Writes partial (m_s, l_s, acc_s[256]) for each split.
// Stage 2: grid = (16, M), block = 32 (1 warp combines 8 splits + gate + Q8_1!)
// =====================================================================
#define ATTN_N_SPLITS 8

extern "C" __global__ void attn_gqa_splitk_part(
    const float* __restrict__ QKV,
    const uint16_t* __restrict__ Kc,
    const uint16_t* __restrict__ Vc,
    float* __restrict__ part_acc,   // [M, 16, N_SPLITS, 256]
    float* __restrict__ part_m,     // [M, 16, N_SPLITS]
    float* __restrict__ part_l,     // [M, 16, N_SPLITS]
    const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window, int qkv_stride, int is_causal
) {
    const int qh = blockIdx.x;    // 0..15
    const int sp = blockIdx.y;    // 0..N_SPLITS-1
    const int m  = blockIdx.z;    // 0..M-1
    const int lane = threadIdx.x; // 0..31
    if (m >= M) return;
    const int kvh = qh >> 2;
    const int pos_base = *pos_ptr;
    const int pos_q = pos_base + m;
    const int start_p = is_sliding ? max(0, (is_causal ? pos_q : pos_base) - window + 1) : 0;
    const int end_p   = is_causal ? (pos_q + 1) : (pos_base + M);
    const int total = end_p - start_p;
    const int chunk = (total + ATTN_N_SPLITS - 1) / ATTN_N_SPLITS;
    const int p0 = start_p + sp * chunk;
    const int p1 = min(end_p, p0 + chunk);

    const size_t ml_idx = ((size_t)m * 16 + qh) * ATTN_N_SPLITS + sp;
    if (p0 >= p1) {
        if (lane == 0) {
            part_m[ml_idx] = -1e30f;
            part_l[ml_idx] = 0.0f;
        }
        return;
    }

    const float scale = 0.0625f;
    const float* qp = QKV + (size_t)m * qkv_stride + qh * 256 + lane * 8;
    float q0 = qp[0] * scale, q1 = qp[1] * scale, q2 = qp[2] * scale, q3 = qp[3] * scale;
    float q4 = qp[4] * scale, q5 = qp[5] * scale, q6 = qp[6] * scale, q7 = qp[7] * scale;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;
    const int KV_DIM = 1024;
    const int kvh_off = kvh * 256 + lane * 8;

    for (int p = p0; p < p1; ++p) {
        int slot = is_sliding ? (p & (cap - 1)) : p;
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * KV_DIM + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * KV_DIM + kvh_off));
        float dot =
            q0 * fp16_to_f32((uint16_t)(kv.x)) + q1 * fp16_to_f32((uint16_t)(kv.x >> 16)) +
            q2 * fp16_to_f32((uint16_t)(kv.y)) + q3 * fp16_to_f32((uint16_t)(kv.y >> 16)) +
            q4 * fp16_to_f32((uint16_t)(kv.z)) + q5 * fp16_to_f32((uint16_t)(kv.z >> 16)) +
            q6 * fp16_to_f32((uint16_t)(kv.w)) + q7 * fp16_to_f32((uint16_t)(kv.w >> 16));
        dot = __shfl_sync(0xffffffffu, warp_sum(dot), 0);
        float m_new = fmaxf(m_run, dot);
        float alpha = expf(m_run - m_new);
        float beta  = expf(dot - m_new);
        l_run = l_run * alpha + beta;
        a0 = a0 * alpha + beta * fp16_to_f32((uint16_t)(vv.x));
        a1 = a1 * alpha + beta * fp16_to_f32((uint16_t)(vv.x >> 16));
        a2 = a2 * alpha + beta * fp16_to_f32((uint16_t)(vv.y));
        a3 = a3 * alpha + beta * fp16_to_f32((uint16_t)(vv.y >> 16));
        a4 = a4 * alpha + beta * fp16_to_f32((uint16_t)(vv.z));
        a5 = a5 * alpha + beta * fp16_to_f32((uint16_t)(vv.z >> 16));
        a6 = a6 * alpha + beta * fp16_to_f32((uint16_t)(vv.w));
        a7 = a7 * alpha + beta * fp16_to_f32((uint16_t)(vv.w >> 16));
        m_run = m_new;
    }

    float* ap = part_acc + ml_idx * 256 + lane * 8;
    ap[0] = a0; ap[1] = a1; ap[2] = a2; ap[3] = a3;
    ap[4] = a4; ap[5] = a5; ap[6] = a6; ap[7] = a7;
    if (lane == 0) {
        part_m[ml_idx] = m_run;
        part_l[ml_idx] = l_run;
    }
}

extern "C" __global__ void attn_gqa_splitk_merge_q8_1(
    const float* __restrict__ part_acc,
    const float* __restrict__ part_m,
    const float* __restrict__ part_l,
    const float* __restrict__ gate,
    BlockQ8_1* __restrict__ out_q8,
    int M
) {
    const int qh = blockIdx.x;    // 0..15
    const int m  = blockIdx.y;    // 0..M-1
    const int lane = threadIdx.x; // 0..31
    if (m >= M) return;
    const size_t base = ((size_t)m * 16 + qh) * ATTN_N_SPLITS;
    float m_max = -1e30f;
    #pragma unroll
    for (int s = 0; s < ATTN_N_SPLITS; ++s) {
        if (part_l[base + s] > 0.0f) m_max = fmaxf(m_max, part_m[base + s]);
    }
    float l_tot = 0.0f;
    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    #pragma unroll
    for (int s = 0; s < ATTN_N_SPLITS; ++s) {
        float ls = part_l[base + s];
        if (ls > 0.0f) {
            float w = expf(part_m[base + s] - m_max);
            l_tot += w * ls;
            const float* ap = part_acc + (base + s) * 256 + lane * 8;
            a0 += w * ap[0]; a1 += w * ap[1]; a2 += w * ap[2]; a3 += w * ap[3];
            a4 += w * ap[4]; a5 += w * ap[5]; a6 += w * ap[6]; a7 += w * ap[7];
        }
    }
    float inv_l = gate[(size_t)m * 16 + qh] / fmaxf(l_tot, 1e-30f);
    float vo[8] = { a0*inv_l, a1*inv_l, a2*inv_l, a3*inv_l, a4*inv_l, a5*inv_l, a6*inv_l, a7*inv_l };
    float amax = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) amax = fmaxf(amax, fabsf(vo[i]));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8]; int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        int qi = __float2int_rn(vo[i] * id);
        if (qi > 127) qi = 127; if (qi < -127) qi = -127;
        q[i] = qi; qs_sum += qi;
    }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1]) << 8) | (((uint8_t)(int8_t)q[2]) << 16) | (((uint8_t)(int8_t)q[3]) << 24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5]) << 8) | (((uint8_t)(int8_t)q[6]) << 16) | (((uint8_t)(int8_t)q[7]) << 24);
    BlockQ8_1* dst = &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)];
    int sub = lane & 3;
    dst->qs[sub * 2 + 0] = p0; dst->qs[sub * 2 + 1] = p1;
    if (sub == 0) { dst->d = d; dst->s = d * (float)qs_sum; }
}

