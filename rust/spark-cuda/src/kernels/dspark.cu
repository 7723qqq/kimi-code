// =====================================================================
// DSpark kernels: fc_norm_concat, bidir SWA attn, Markov bias, conf_proj
// =====================================================================

// Per-layer RMSNorm across 5 target layers [M, 5*H] -> Q8_1 [M, 5*H/32]
extern "C" __global__ void dspark_fc_norm_quant_q8_1(
    const float* __restrict__ inp,       // [M, 5 * H]
    const float* __restrict__ fc_norm_w, // [5, H]
    BlockQ8_1* __restrict__ out_q8,      // [M, 5 * H / 32]
    int H, int M, float eps
) {
    int slot = blockIdx.x; // 0..4
    int m = blockIdx.y;    // 0..M-1
    if (m >= M || slot >= 5) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    const float* xr = inp + (size_t)m * (5 * H) + (size_t)slot * H;
    const float* wr = fc_norm_w + (size_t)slot * H;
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
    float scale = smem[0];
    int nb_h = H >> 5;
    for (int b = wid; b < nb_h; b += nwarps) {
        int i = (b << 5) + lane;
        float v = xr[i] * scale * wr[i];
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
        BlockQ8_1* dst = &out_q8[(size_t)m * (5 * nb_h) + (size_t)slot * nb_h + b];
        if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
        if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
    }
}

// Assemble separate Q/K/V [M, 4096/1024/1024] into packed QKV [M, 6144] with RoPE + optional KV write
extern "C" __global__ void dspark_rope_pack_kv_f16(
    const float* __restrict__ Q_in,   // [M, 4096]
    const float* __restrict__ K_in,   // [M, 1024]
    const float* __restrict__ V_in,   // [M, 1024]
    float* __restrict__ Q_out,        // [M, 4096]
    uint16_t* __restrict__ Kc,        // [cap, 1024]
    uint16_t* __restrict__ Vc,        // [cap, 1024]
    const int* __restrict__ pos_ptr,
    int M, int cap, int rope_dim, float rope_theta
) {
    int m = blockIdx.y;
    int h = blockIdx.x; // 0..15=Q, 16..19=K/V
    if (m >= M) return;
    int tid = threadIdx.x; // 0..255
    int pos = *pos_ptr + m;
    int half_rd = rope_dim >> 1;
    if (h < 16) {
        if (!Q_out) return;
        const float* qi = Q_in + (size_t)m * 4096 + h * 256;
        float* qo = Q_out + (size_t)m * 4096 + h * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn; __sincosf(ang, &sn, &cs);
            float x1 = qi[tid], x2 = qi[tid + half_rd];
            qo[tid] = x1 * cs - x2 * sn;
            qo[tid + half_rd] = x2 * cs + x1 * sn;
        }
    } else {
        int kh = h - 16;
        int slot = pos & (cap - 1);
        const float* ki = K_in + (size_t)m * 1024 + kh * 256;
        const float* vi = V_in + (size_t)m * 1024 + kh * 256;
        uint16_t* kc = Kc + (size_t)slot * 1024 + kh * 256;
        uint16_t* vc = Vc + (size_t)slot * 1024 + kh * 256;
        if (tid < half_rd) {
            float freq = 1.0f / powf(rope_theta, (float)(tid * 2) / (float)rope_dim);
            float ang = (float)pos * freq;
            float cs, sn; __sincosf(ang, &sn, &cs);
            float x1 = ki[tid], x2 = ki[tid + half_rd];
            kc[tid] = f32_to_fp16(x1 * cs - x2 * sn);
            kc[tid + half_rd] = f32_to_fp16(x2 * cs + x1 * sn);
        }
        vc[tid] = f32_to_fp16(vi[tid]);
    }
}

// Non-causal (bidirectional within block!) SWA attention for DSpark draft [M=7]
extern "C" __global__ void dspark_attn_bidir_gated_q8_1(
    const float* __restrict__ Q,     // [M, 4096]
    const uint16_t* __restrict__ Kc, // [cap, 1024]
    const uint16_t* __restrict__ Vc, // [cap, 1024]
    const float* __restrict__ gate,  // [M, 16] already sigmoid'd
    BlockQ8_1* __restrict__ out_q8,  // [M, 128]
    const int* __restrict__ pos_ptr, // base pos of draft block
    int M, int cap, int window
) {
    const int wid = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int qh = blockIdx.x * 4 + wid;
    const int m  = blockIdx.y;
    if (m >= M || qh >= 16) return;
    const int kvh = qh >> 2;
    const int pos_base = *pos_ptr;
    const int end_p = pos_base + M; // bidirectional across entire block!
    const int start_p = max(0, pos_base - window + 1);
    const float scale = 0.0625f;

    const float* qp = Q + (size_t)m * 4096 + qh * 256 + lane * 8;
    float q0 = qp[0] * scale, q1 = qp[1] * scale, q2 = qp[2] * scale, q3 = qp[3] * scale;
    float q4 = qp[4] * scale, q5 = qp[5] * scale, q6 = qp[6] * scale, q7 = qp[7] * scale;

    float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
    float a4 = 0.0f, a5 = 0.0f, a6 = 0.0f, a7 = 0.0f;
    float m_run = -1e30f;
    float l_run = 0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    for (int p = start_p; p < end_p; ++p) {
        int slot = p & (cap - 1);
        uint4 kv = __ldg((const uint4*)(Kc + (size_t)slot * 1024 + kvh_off));
        uint4 vv = __ldg((const uint4*)(Vc + (size_t)slot * 1024 + kvh_off));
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

// Q4_0 gate projection [M, H] x [16, H]^T -> sigmoid gate [M, 16]
extern "C" __global__ void gate_proj_sigmoid_q4_0(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ G,
    int H, int N, int M
) {
    int m = blockIdx.y;
    int wid = threadIdx.x >> 5;
    int nwarps = blockDim.x >> 5;
    int lane = threadIdx.x & 31;
    int row = blockIdx.x * nwarps + wid;
    if (m >= M || row >= N) return;
    int nb = H >> 5;
    const uint8_t* wrow = W + (size_t)row * nb * 18;
    float acc = 0.0f;
    for (int b = lane; b < nb; b += 32) {
        const uint8_t* bp = wrow + (size_t)b * 18;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        const BlockQ8_1* xb = &X[(size_t)m * nb + b];
        int s = 0;
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            uint32_t v = rd_u32_unaligned(qs + i * 4);
            s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb->qs[i], s);
            s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb->qs[i + 4], s);
        }
        acc += dw * (xb->d * (float)s - 8.0f * xb->s);
    }
    acc = warp_sum(acc);
    if (lane == 0) G[(size_t)m * N + row] = 1.0f / (1.0f + expf(-acc));
}

// DSpark Markov row lookup from markov_w1 (Q4_0 [V, 256]) -> BlockQ8_1 [8 blocks] + F32 [256]
extern "C" __global__ void dspark_markov_lookup_q4_0(
    const uint8_t* __restrict__ w1,
    const int* __restrict__ prev_tok,
    float* __restrict__ out_f32,
    BlockQ8_1* __restrict__ out_q8,
    int R
) {
    // 1 CTA of 256 threads (8 warps = 8 blocks of 32 for R=256!)
    int nb = R >> 5;
    int wid = threadIdx.x >> 5;
    int lane = threadIdx.x & 31;
    if (wid >= nb) return;
    int tok = *prev_tok;
    const uint8_t* bp = w1 + (size_t)tok * nb * 18 + (size_t)wid * 18;
    float dw = fp16_to_f32(rd_u16_unaligned(bp));
    uint8_t byte = bp[2 + (lane & 15)];
    int q4 = (lane < 16) ? (byte & 0x0f) : (byte >> 4);
    float v = dw * (float)(q4 - 8);
    out_f32[wid * 32 + lane] = v;
    float amax = __shfl_sync(0xffffffffu, warp_max(fabsf(v)), 0);
    float d = amax / 127.0f;
    float id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q = __float2int_rn(v * id);
    if (q > 127) q = 127; if (q < -127) q = -127;
    float qs_sum = warp_sum((float)q);
    uint8_t qb = (uint8_t)(int8_t)q;
    int packed = (int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 0)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 1) << 8)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 2) << 16)
               | ((int)__shfl_sync(0xffffffffu, (uint32_t)qb, (lane & ~3) + 3) << 24);
    BlockQ8_1* dst = &out_q8[wid];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) { dst->d = d; dst->s = d * qs_sum; }
}

// 4 ROWS PER WARP (8 lanes per row, 100% lane utilization!) + FUSED ARGMAX STAGE 1!
// Eliminates 75% idle warp lanes AND eliminates 7x 512 KB DRAM roundtrips + 7 launches!
extern "C" __global__ __launch_bounds__(256) void dspark_markov_bias_argmax_s1_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    float* __restrict__ part_val,
    int* __restrict__ part_idx,
    int V, int R
) {
    // Shared w1_q8 (only 8 * 40 = 320 bytes!) loaded once per CTA!
    __shared__ BlockQ8_1 sw1[8];
    if (threadIdx.x < 8) sw1[threadIdx.x] = w1_q8[threadIdx.x];
    __syncthreads();

    const int nb = 8; // R = 256 -> 8 blocks of 32
    const int tid = threadIdx.x;
    const int lane = tid & 31;
    const int sub_row = lane >> 3;     // 0..3 (4 rows per warp!)
    const int blk     = lane & 7;      // 0..7 (1 block per lane!)
    const int row_base = (blockIdx.x * (blockDim.x >> 5) + (tid >> 5)) * 4;
    const int stride = gridDim.x * (blockDim.x >> 5) * 4;

    float best_v = -1e30f;
    int   best_i = 0;
    const BlockQ8_1 xb = sw1[blk];

    for (int r0 = row_base; r0 < V; r0 += stride) {
        int row = r0 + sub_row;
        float acc = 0.0f;
        if (row < V) {
            const uint8_t* bp = w2 + (size_t)row * (nb * 18) + (size_t)blk * 18;
            float dw = fp16_to_f32(rd_u16_unaligned(bp));
            const uint8_t* qs = bp + 2;
            int s = 0;
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                uint32_t v = rd_u32_unaligned(qs + i * 4);
                s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb.qs[i], s);
                s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb.qs[i + 4], s);
            }
            acc = dw * (xb.d * (float)s - 8.0f * xb.s);
        }
        // Reduce within 8-lane group (3 shuffles!)
        acc += __shfl_down_sync(0xffffffffu, acc, 4);
        acc += __shfl_down_sync(0xffffffffu, acc, 2);
        acc += __shfl_down_sync(0xffffffffu, acc, 1);
        if (blk == 0 && row < V) {
            float lv = __ldg(&base_logits[row]) + acc;
            if (lv > best_v) { best_v = lv; best_i = row; }
        }
    }
    // Reduce (best_v, best_i) across entire CTA -> 1 partial per block!
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float ov = __shfl_down_sync(0xffffffffu, best_v, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_i, off);
        if (ov > best_v) { best_v = ov; best_i = oi; }
    }
    __shared__ float sv[8];
    __shared__ int   si[8];
    int wid = tid >> 5;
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
            part_val[blockIdx.x] = bv;
            part_idx[blockIdx.x] = bi;
        }
    }
}

// Add markov bias: logits[v] = base_logits[v] + dot(markov_w2[v], w1_q8)
extern "C" __global__ void dspark_markov_bias_add_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    float* __restrict__ out_logits,
    int V, int R
) {
    int nb = R >> 5; // 8
    int wid = threadIdx.x >> 5;
    int nwarps = blockDim.x >> 5;
    int lane = threadIdx.x & 31;
    int row = blockIdx.x * nwarps + wid;
    if (row >= V) return;
    // 4 lanes per block? With nb=8, lane<8 handles all 8 blocks cleanly!
    float acc = 0.0f;
    if (lane < nb) {
        const uint8_t* bp = w2 + (size_t)row * nb * 18 + (size_t)lane * 18;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        const BlockQ8_1* xb = &w1_q8[lane];
        int s = 0;
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            uint32_t v = rd_u32_unaligned(qs + i * 4);
            s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb->qs[i], s);
            s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb->qs[i + 4], s);
        }
        acc = dw * (xb->d * (float)s - 8.0f * xb->s);
    }
    acc = warp_sum(acc);
    if (lane == 0) out_logits[row] = base_logits[row] + acc;
}

// DSpark confidence head: sigmoid(dot(conf_proj[0..H+R], [hidden_i, w1_f32]) + bias)
extern "C" __global__ void dspark_conf_score_bf16(
    const uint16_t* __restrict__ conf_w,
    const float* __restrict__ conf_b,
    const float* __restrict__ hidden_i,
    const float* __restrict__ w1_f32,
    float* __restrict__ out_conf,
    int H, int R
) {
    int tid = threadIdx.x;
    float acc = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) acc += bf16_to_f32(conf_w[i]) * hidden_i[i];
    for (int i = tid; i < R; i += blockDim.x) acc += bf16_to_f32(conf_w[H + i]) * w1_f32[i];
    acc = warp_sum(acc);
    __shared__ float smem[8];
    int wid = tid >> 5, lane = tid & 31;
    if (lane == 0) smem[wid] = acc;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < (blockDim.x >> 5)) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) *out_conf = 1.0f / (1.0f + expf(-(v + *conf_b)));
    }
}

// =====================================================================
// Exact Speculative Rejection Sampling Kernels (temp > 0 + exact top_p)
// =====================================================================
struct __align__(8) DraftSampleParams {
    float inv_temp;
    uint32_t _pad;
    uint64_t seed;
};

// 4 rows/warp Markov bias + online LSE + Gumbel-Max sample (dynamic params!)
extern "C" __global__ __launch_bounds__(256) void dspark_markov_bias_sample_s1_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    const DraftSampleParams* __restrict__ params,
    int slot,
    float* __restrict__ part_gv,
    int* __restrict__ part_gi,
    float* __restrict__ part_lv,
    float* __restrict__ part_m,
    float* __restrict__ part_l,
    int V, int R
) {
    __shared__ BlockQ8_1 sw1[8];
    if (threadIdx.x < 8) sw1[threadIdx.x] = w1_q8[threadIdx.x];
    __syncthreads();

    const float inv_temp = params->inv_temp;
    const uint64_t seed = params->seed ^ ((uint64_t)slot * 0xd6e8feb86659fd93ULL);

    const int nb = 8;
    const int tid = threadIdx.x;
    const int lane = tid & 31;
    const int sub_row = lane >> 3;
    const int blk     = lane & 7;
    const int row_base = (blockIdx.x * (blockDim.x >> 5) + (tid >> 5)) * 4;
    const int stride = gridDim.x * (blockDim.x >> 5) * 4;

    float best_gv = -1e30f;
    float best_lv = -1e30f;
    int   best_gi = 0;
    float m_run = -1e30f;
    float l_run = 0.0f;
    const BlockQ8_1 xb = sw1[blk];

    for (int r0 = row_base; r0 < V; r0 += stride) {
        int row = r0 + sub_row;
        float acc = 0.0f;
        if (row < V) {
            const uint8_t* bp = w2 + (size_t)row * (nb * 18) + (size_t)blk * 18;
            float dw = fp16_to_f32(rd_u16_unaligned(bp));
            const uint8_t* qs = bp + 2;
            int s = 0;
            #pragma unroll
            for (int i = 0; i < 4; ++i) {
                uint32_t v = rd_u32_unaligned(qs + i * 4);
                s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb.qs[i], s);
                s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb.qs[i + 4], s);
            }
            acc = dw * (xb.d * (float)s - 8.0f * xb.s);
        }
        acc += __shfl_down_sync(0xffffffffu, acc, 4);
        acc += __shfl_down_sync(0xffffffffu, acc, 2);
        acc += __shfl_down_sync(0xffffffffu, acc, 1);
        if (blk == 0 && row < V) {
            float lv = __ldg(&base_logits[row]) + acc;
            float sv = lv * inv_temp;
            float m_new = fmaxf(m_run, sv);
            l_run = l_run * expf(m_run - m_new) + expf(sv - m_new);
            m_run = m_new;
            float u = philox_u01(seed, (uint32_t)row);
            float gv = sv - logf(-logf(u));
            if (gv > best_gv) { best_gv = gv; best_gi = row; best_lv = lv; }
        }
    }

    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float og = __shfl_down_sync(0xffffffffu, best_gv, off);
        float ol = __shfl_down_sync(0xffffffffu, best_lv, off);
        int   oi = __shfl_down_sync(0xffffffffu, best_gi, off);
        if (og > best_gv) { best_gv = og; best_lv = ol; best_gi = oi; }
        float om = __shfl_down_sync(0xffffffffu, m_run, off);
        float os = __shfl_down_sync(0xffffffffu, l_run, off);
        float mn = fmaxf(m_run, om);
        l_run = l_run * expf(m_run - mn) + os * expf(om - mn);
        m_run = mn;
    }
    __shared__ float sgv[8], slv[8], sm[8], sl[8];
    __shared__ int   sgi[8];
    int wid = tid >> 5;
    if (lane == 0) {
        sgv[wid] = best_gv; slv[wid] = best_lv; sgi[wid] = best_gi;
        sm[wid] = m_run; sl[wid] = l_run;
    }
    __syncthreads();
    if (wid == 0) {
        float bg = (lane < 8) ? sgv[lane] : -1e30f;
        float bl = (lane < 8) ? slv[lane] : -1e30f;
        int   bi = (lane < 8) ? sgi[lane] : 0;
        float bm = (lane < 8) ? sm[lane] : -1e30f;
        float bs = (lane < 8) ? sl[lane] : 0.0f;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float og = __shfl_down_sync(0xffffffffu, bg, off);
            float ol = __shfl_down_sync(0xffffffffu, bl, off);
            int   oi = __shfl_down_sync(0xffffffffu, bi, off);
            if (og > bg) { bg = og; bl = ol; bi = oi; }
            float om = __shfl_down_sync(0xffffffffu, bm, off);
            float os = __shfl_down_sync(0xffffffffu, bs, off);
            float mn = fmaxf(bm, om);
            bs = bs * expf(bm - mn) + os * expf(om - mn);
            bm = mn;
        }
        if (lane == 0) {
            part_gv[blockIdx.x] = bg;
            part_gi[blockIdx.x] = bi;
            part_lv[blockIdx.x] = bl;
            part_m[blockIdx.x]  = bm;
            part_l[blockIdx.x]  = bs;
        }
    }
}

extern "C" __global__ void dspark_sample_s2(
    const float* __restrict__ part_gv,
    const int* __restrict__ part_gi,
    const float* __restrict__ part_lv,
    const float* __restrict__ part_m,
    const float* __restrict__ part_l,
    int* __restrict__ out_tok,
    float* __restrict__ out_lse,
    float* __restrict__ out_logit_x,
    int n_parts
) {
    int tid = threadIdx.x;
    float bg = -1e30f, bl = -1e30f;
    int   bi = 0;
    float bm = -1e30f, bs = 0.0f;
    for (int i = tid; i < n_parts; i += blockDim.x) {
        float g = part_gv[i], l = part_lv[i];
        int id = part_gi[i];
        if (g > bg) { bg = g; bl = l; bi = id; }
        float m = part_m[i], s = part_l[i];
        float mn = fmaxf(bm, m);
        bs = bs * expf(bm - mn) + s * expf(m - mn);
        bm = mn;
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float og = __shfl_down_sync(0xffffffffu, bg, off);
        float ol = __shfl_down_sync(0xffffffffu, bl, off);
        int   oi = __shfl_down_sync(0xffffffffu, bi, off);
        if (og > bg) { bg = og; bl = ol; bi = oi; }
        float om = __shfl_down_sync(0xffffffffu, bm, off);
        float os = __shfl_down_sync(0xffffffffu, bs, off);
        float mn = fmaxf(bm, om);
        bs = bs * expf(bm - mn) + os * expf(om - mn);
        bm = mn;
    }
    if (tid == 0) {
        *out_tok = bi;
        *out_lse = bm + logf(fmaxf(bs, 1e-30f));
        *out_logit_x = bl;
    }
}

// Evaluate exact Markov-biased draft logits at specific candidate token IDs (only on reject!)
extern "C" __global__ void dspark_eval_markov_at_ids_q4_0(
    const uint8_t* __restrict__ w2,
    const BlockQ8_1* __restrict__ w1_q8,
    const float* __restrict__ base_logits,
    const int* __restrict__ cand_ids,
    float* __restrict__ out_logits,
    int n_cands, int R
) {
    int idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    if (idx >= n_cands) return;
    int row = cand_ids[idx];
    int nb = R >> 5;
    float acc = 0.0f;
    if (lane < nb) {
        const uint8_t* bp = w2 + (size_t)row * nb * 18 + (size_t)lane * 18;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2;
        const BlockQ8_1* xb = &w1_q8[lane];
        int s = 0;
        #pragma unroll
        for (int i = 0; i < 4; ++i) {
            uint32_t v = rd_u32_unaligned(qs + i * 4);
            s = dp4a_s32((int)(v & 0x0f0f0f0fu), xb->qs[i], s);
            s = dp4a_s32((int)((v >> 4) & 0x0f0f0f0fu), xb->qs[i + 4], s);
        }
        acc = dw * (xb->d * (float)s - 8.0f * xb->s);
    }
    acc = warp_sum(acc);
    if (lane == 0) out_logits[idx] = __ldg(&base_logits[row]) + acc;
}

// Compute exact row LSE over target logits [M, V] and compact tokens with p >= min_p
extern "C" __global__ void logits_lse_s1(
    const float* __restrict__ logits,
    float* __restrict__ part_m,
    float* __restrict__ part_l,
    int V, int M, float inv_temp
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int bid = blockIdx.x;
    const float* row = logits + (size_t)m * V;
    float m_run = -1e30f;
    float l_run = 0.0f;
    for (int i = bid * blockDim.x + tid; i < V; i += gridDim.x * blockDim.x) {
        float sv = row[i] * inv_temp;
        float mn = fmaxf(m_run, sv);
        l_run = l_run * expf(m_run - mn) + expf(sv - mn);
        m_run = mn;
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float om = __shfl_down_sync(0xffffffffu, m_run, off);
        float os = __shfl_down_sync(0xffffffffu, l_run, off);
        float mn = fmaxf(m_run, om);
        l_run = l_run * expf(m_run - mn) + os * expf(om - mn);
        m_run = mn;
    }
    __shared__ float sm[8], sl[8];
    int wid = tid >> 5, lane = tid & 31;
    if (lane == 0) { sm[wid] = m_run; sl[wid] = l_run; }
    __syncthreads();
    if (wid == 0) {
        float bm = (lane < (blockDim.x >> 5)) ? sm[lane] : -1e30f;
        float bs = (lane < (blockDim.x >> 5)) ? sl[lane] : 0.0f;
        #pragma unroll
        for (int off = 4; off > 0; off >>= 1) {
            float om = __shfl_down_sync(0xffffffffu, bm, off);
            float os = __shfl_down_sync(0xffffffffu, bs, off);
            float mn = fmaxf(bm, om);
            bs = bs * expf(bm - mn) + os * expf(om - mn);
            bm = mn;
        }
        if (lane == 0) {
            part_m[(size_t)m * gridDim.x + bid] = bm;
            part_l[(size_t)m * gridDim.x + bid] = bs;
        }
    }
}

extern "C" __global__ void logits_lse_s2(
    const float* __restrict__ part_m,
    const float* __restrict__ part_l,
    float* __restrict__ out_lse,
    int n_parts, int M
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    float bm = -1e30f, bs = 0.0f;
    for (int i = tid; i < n_parts; i += blockDim.x) {
        float om = part_m[(size_t)m * n_parts + i];
        float os = part_l[(size_t)m * n_parts + i];
        float mn = fmaxf(bm, om);
        bs = bs * expf(bm - mn) + os * expf(om - mn);
        bm = mn;
    }
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) {
        float om = __shfl_down_sync(0xffffffffu, bm, off);
        float os = __shfl_down_sync(0xffffffffu, bs, off);
        float mn = fmaxf(bm, om);
        bs = bs * expf(bm - mn) + os * expf(om - mn);
        bm = mn;
    }
    if (tid == 0) out_lse[m] = bm + logf(fmaxf(bs, 1e-30f));
}

extern "C" __global__ void logits_compact_prob_gt(
    const float* __restrict__ logits,
    const float* __restrict__ row_lse,
    int* __restrict__ comp_ids,
    float* __restrict__ comp_probs,
    int* __restrict__ comp_cnt,
    int V, int M, int max_comp, float inv_temp, float min_logit_offset
) {
    int m = blockIdx.y;
    if (m >= M) return;
    const float* row = logits + (size_t)m * V;
    float lse = row_lse[m];
    float thr = lse + min_logit_offset; // log(min_p)
    int* ids_out = comp_ids + (size_t)m * max_comp;
    float* p_out = comp_probs + (size_t)m * max_comp;
    int* cnt_ptr = comp_cnt + m;
    for (int i = blockIdx.x * blockDim.x + threadIdx.x; i < V; i += gridDim.x * blockDim.x) {
        float sv = row[i] * inv_temp;
        if (sv >= thr) {
            int pos = atomicAdd(cnt_ptr, 1);
            if (pos < max_comp) {
                ids_out[pos] = i;
                p_out[pos] = expf(sv - lse);
            }
        }
    }
}

