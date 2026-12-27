// =====================================================================
// Canonical NVFP4 KV Cache kernels (E2M1 + per-16 E4M3FN + per-head FP32 s_g)
// Layout for HEAD_DIM=256 (16 blocks of 16), N_KV_HEADS=4:
//   kv_fp4: uint32_t [cap, 4, 32]  (128 B/head = 512 B/tok)
//   kv_e4:  uint8_t  [cap, 4, 16]  ( 16 B/head =  64 B/tok)
//   kv_gs:  float    [cap, 4]      (  4 B/head =  16 B/tok)
// Total per KV tensor per tok: 592 B (vs FP16 2048 B -> 3.46x compression)
// =====================================================================

__device__ __forceinline__ uint32_t nv_kv_pack_8_e2m1(const float v[8], float inv_s) {
    uint32_t out = 0u;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        out |= nv_f32_to_e2m1_fast(v[i], inv_s) << (i * 4);
    }
    return out;
}

__device__ __forceinline__ void nv_kv_unpack_8_e2m1(uint32_t w, float out[8]) {
    uint32_t lo4 = nv_fp4x4_to_s8x4_6op(w & 0xFFFFu);
    uint32_t hi4 = nv_fp4x4_to_s8x4_6op(w >> 16);
    out[0] = (float)((int32_t)(lo4 << 24) >> 24);
    out[1] = (float)((int32_t)(lo4 << 16) >> 24);
    out[2] = (float)((int32_t)(lo4 <<  8) >> 24);
    out[3] = (float)((int32_t)(lo4)       >> 24);
    out[4] = (float)((int32_t)(hi4 << 24) >> 24);
    out[5] = (float)((int32_t)(hi4 << 16) >> 24);
    out[6] = (float)((int32_t)(hi4 <<  8) >> 24);
    out[7] = (float)((int32_t)(hi4)       >> 24);
}

__device__ __forceinline__ void nv_kv_quant_256_warp(
    const float v[8], uint32_t* __restrict__ dst_fp4, uint8_t* __restrict__ dst_e4,
    float* __restrict__ dst_gs, int lane, int use_ceil
) {
    float lmax = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) lmax = fmaxf(lmax, fabsf(v[i]));
    float amax = __shfl_sync(0xffffffffu, warp_max(lmax), 0);
    float gs = (amax > 0.0f) ? (amax * (1.0f / (6.0f * 448.0f))) : 0.0f;
    float bmax = fmaxf(lmax, __shfl_xor_sync(0xffffffffu, lmax, 1));
    uint8_t e = 0;
    float inv_s = 0.0f;
    if (bmax > 0.0f && gs > 0.0f) {
        float raw_s = (bmax * (1.0f / 6.0f)) / gs;
        e = nv_f32_to_e4m3(raw_s);
        float sc = nv_e4m3_to_f32(e) * gs;
        if (use_ceil && sc < bmax * (1.0f / 6.0f) && e < 0x7Eu) {
            e = (uint8_t)(e + 1);
            sc = nv_e4m3_to_f32(e) * gs;
        }
        inv_s = (sc > 0.0f) ? (1.0f / sc) : 0.0f;
    }
    dst_fp4[lane] = nv_kv_pack_8_e2m1(v, inv_s);
    if ((lane & 1) == 0) dst_e4[lane >> 1] = e;
    if (lane == 0) *dst_gs = gs;
}

__device__ __forceinline__ void nv_kv_rope_256_warp(
    float v[8], int pos, const float* __restrict__ inv_freq, int rope_dim, int lane
) {
    const int half_rd = rope_dim >> 1;
    const int xor_mask = (rope_dim == 256) ? 16 : 4;
    const bool is_lo = (lane < (half_rd >> 3));
    const bool is_hi = (lane >= (half_rd >> 3)) && (lane < (rope_dim >> 3));
    float p[8];
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        p[i] = __shfl_xor_sync(0xffffffffu, v[i], xor_mask);
    }
    if (is_lo || is_hi) {
        int base_idx = (is_lo ? lane : (lane - (half_rd >> 3))) * 8;
        #pragma unroll
        for (int i = 0; i < 8; ++i) {
            float ang = (float)pos * __ldg(&inv_freq[base_idx + i]);
            float cs, sn;
            __sincosf(ang, &sn, &cs);
            v[i] = is_lo ? fmaf(v[i], cs, -p[i] * sn) : fmaf(v[i], cs, p[i] * sn);
        }
    }
}

extern "C" __global__ __launch_bounds__(32) void nv_rope_kv_write_nvfp4(
    float* __restrict__ QKV,
    uint32_t* __restrict__ K_fp4, uint8_t* __restrict__ K_e4, float* __restrict__ K_gs,
    uint32_t* __restrict__ V_fp4, uint8_t* __restrict__ V_e4, float* __restrict__ V_gs,
    const float* __restrict__ inv_freq, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int rope_dim, int use_ceil
) {
    int m = blockIdx.y, h = blockIdx.x, lane = threadIdx.x;
    if (m >= M) return;
    int pos = *pos_ptr + m;
    float* row = QKV + (size_t)m * 6144;
    if (h < 16) {
        float* qh = row + h * 256 + lane * 8;
        float4 a = *(const float4*)(qh);
        float4 b = *(const float4*)(qh + 4);
        float qv[8] = { a.x, a.y, a.z, a.w, b.x, b.y, b.z, b.w };
        nv_kv_rope_256_warp(qv, pos, inv_freq, rope_dim, lane);
        if (lane < (rope_dim >> 3)) {
            *(float4*)(qh)     = make_float4(qv[0], qv[1], qv[2], qv[3]);
            *(float4*)(qh + 4) = make_float4(qv[4], qv[5], qv[6], qv[7]);
        }
    } else {
        int kh = h - 16;
        int slot = is_sliding ? (pos & (cap - 1)) : pos;
        size_t head_idx = (size_t)slot * 4 + kh;
        const float* kh_ptr = row + 4096 + kh * 256 + lane * 8;
        const float* vh_ptr = row + 5120 + kh * 256 + lane * 8;
        float4 ka = *(const float4*)(kh_ptr), kb = *(const float4*)(kh_ptr + 4);
        float4 va = *(const float4*)(vh_ptr), vb = *(const float4*)(vh_ptr + 4);
        float kv[8] = { ka.x, ka.y, ka.z, ka.w, kb.x, kb.y, kb.z, kb.w };
        float vv[8] = { va.x, va.y, va.z, va.w, vb.x, vb.y, vb.z, vb.w };
        nv_kv_rope_256_warp(kv, pos, inv_freq, rope_dim, lane);
        nv_kv_quant_256_warp(kv, K_fp4 + head_idx * 32, K_e4 + head_idx * 16, K_gs + head_idx, lane, use_ceil);
        nv_kv_quant_256_warp(vv, V_fp4 + head_idx * 32, V_e4 + head_idx * 16, V_gs + head_idx, lane, use_ceil);
    }
}

template<int NW>
__device__ __forceinline__ void nv_attn_smem_f32_nvfp4_impl(
    const float* __restrict__ QKV,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
    const float* __restrict__ gate, float* __restrict__ ao_f32, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, m = blockIdx.y;
    if (m >= M) return;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31, kvh = qh >> 2;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    // q_scaled absorbs 1/sqrt(256) * log2(e) * 0.5 (for E2M1 integer q = 2*x)
    const float scale_log2 = 0.0625f * 1.4426950408889634f * 0.5f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2, q1=qa.y*scale_log2, q2=qa.z*scale_log2, q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2, q5=qb.y*scale_log2, q6=qb.z*scale_log2, q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int b16 = lane >> 1;
    int p = start_p + wid;
    for (; p + 3 * NW < end_p; p += 4 * NW) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        int s1 = is_sliding ? ((p + NW) & (cap - 1)) : (p + NW);
        int s2 = is_sliding ? ((p + 2 * NW) & (cap - 1)) : (p + 2 * NW);
        int s3 = is_sliding ? ((p + 3 * NW) & (cap - 1)) : (p + 3 * NW);
        size_t hi0 = (size_t)s0 * 4 + kvh, hi1 = (size_t)s1 * 4 + kvh;
        size_t hi2 = (size_t)s2 * 4 + kvh, hi3 = (size_t)s3 * 4 + kvh;
        uint32_t kw0 = __ldg(&K_fp4[hi0 * 32 + lane]), kw1 = __ldg(&K_fp4[hi1 * 32 + lane]);
        uint32_t kw2 = __ldg(&K_fp4[hi2 * 32 + lane]), kw3 = __ldg(&K_fp4[hi3 * 32 + lane]);
        uint8_t  ke0 = __ldg(&K_e4[hi0 * 16 + b16]),   ke1 = __ldg(&K_e4[hi1 * 16 + b16]);
        uint8_t  ke2 = __ldg(&K_e4[hi2 * 16 + b16]),   ke3 = __ldg(&K_e4[hi3 * 16 + b16]);
        float    kg0 = __ldg(&K_gs[hi0]),              kg1 = __ldg(&K_gs[hi1]);
        float    kg2 = __ldg(&K_gs[hi2]),              kg3 = __ldg(&K_gs[hi3]);
        float kv[8];
        nv_kv_unpack_8_e2m1(kw0, kv);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,kv[0],fmaf(q1,kv[1],fmaf(q2,kv[2],fmaf(q3,kv[3],fmaf(q4,kv[4],fmaf(q5,kv[5],fmaf(q6,kv[6],q7*kv[7]))))))) * (kg0 * nv_e4m3_to_f32(ke0))), 0);
        nv_kv_unpack_8_e2m1(kw1, kv);
        float d1 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,kv[0],fmaf(q1,kv[1],fmaf(q2,kv[2],fmaf(q3,kv[3],fmaf(q4,kv[4],fmaf(q5,kv[5],fmaf(q6,kv[6],q7*kv[7]))))))) * (kg1 * nv_e4m3_to_f32(ke1))), 0);
        nv_kv_unpack_8_e2m1(kw2, kv);
        float d2 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,kv[0],fmaf(q1,kv[1],fmaf(q2,kv[2],fmaf(q3,kv[3],fmaf(q4,kv[4],fmaf(q5,kv[5],fmaf(q6,kv[6],q7*kv[7]))))))) * (kg2 * nv_e4m3_to_f32(ke2))), 0);
        nv_kv_unpack_8_e2m1(kw3, kv);
        float d3 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,kv[0],fmaf(q1,kv[1],fmaf(q2,kv[2],fmaf(q3,kv[3],fmaf(q4,kv[4],fmaf(q5,kv[5],fmaf(q6,kv[6],q7*kv[7]))))))) * (kg3 * nv_e4m3_to_f32(ke3))), 0);
        float mn = fmaxf(m_run, fmaxf(fmaxf(d0, d1), fmaxf(d2, d3)));
        float al = nv_fast_exp2f(m_run - mn);
        float w0 = nv_fast_exp2f(d0 - mn), w1 = nv_fast_exp2f(d1 - mn), w2 = nv_fast_exp2f(d2 - mn), w3 = nv_fast_exp2f(d3 - mn);
        l_run = fmaf(l_run, al, (w0 + w1) + (w2 + w3));
        a0*=al; a1*=al; a2*=al; a3*=al; a4*=al; a5*=al; a6*=al; a7*=al;
        uint32_t vw0 = __ldg(&V_fp4[hi0 * 32 + lane]), vw1 = __ldg(&V_fp4[hi1 * 32 + lane]);
        uint32_t vw2 = __ldg(&V_fp4[hi2 * 32 + lane]), vw3 = __ldg(&V_fp4[hi3 * 32 + lane]);
        uint8_t  ve0 = __ldg(&V_e4[hi0 * 16 + b16]),   ve1 = __ldg(&V_e4[hi1 * 16 + b16]);
        uint8_t  ve2 = __ldg(&V_e4[hi2 * 16 + b16]),   ve3 = __ldg(&V_e4[hi3 * 16 + b16]);
        float    vg0 = __ldg(&V_gs[hi0]),              vg1 = __ldg(&V_gs[hi1]);
        float    vg2 = __ldg(&V_gs[hi2]),              vg3 = __ldg(&V_gs[hi3]);
        float vv[8], ws;
        ws = w0 * (0.5f * vg0 * nv_e4m3_to_f32(ve0)); nv_kv_unpack_8_e2m1(vw0, vv);
        a0=fmaf(ws,vv[0],a0); a1=fmaf(ws,vv[1],a1); a2=fmaf(ws,vv[2],a2); a3=fmaf(ws,vv[3],a3); a4=fmaf(ws,vv[4],a4); a5=fmaf(ws,vv[5],a5); a6=fmaf(ws,vv[6],a6); a7=fmaf(ws,vv[7],a7);
        ws = w1 * (0.5f * vg1 * nv_e4m3_to_f32(ve1)); nv_kv_unpack_8_e2m1(vw1, vv);
        a0=fmaf(ws,vv[0],a0); a1=fmaf(ws,vv[1],a1); a2=fmaf(ws,vv[2],a2); a3=fmaf(ws,vv[3],a3); a4=fmaf(ws,vv[4],a4); a5=fmaf(ws,vv[5],a5); a6=fmaf(ws,vv[6],a6); a7=fmaf(ws,vv[7],a7);
        ws = w2 * (0.5f * vg2 * nv_e4m3_to_f32(ve2)); nv_kv_unpack_8_e2m1(vw2, vv);
        a0=fmaf(ws,vv[0],a0); a1=fmaf(ws,vv[1],a1); a2=fmaf(ws,vv[2],a2); a3=fmaf(ws,vv[3],a3); a4=fmaf(ws,vv[4],a4); a5=fmaf(ws,vv[5],a5); a6=fmaf(ws,vv[6],a6); a7=fmaf(ws,vv[7],a7);
        ws = w3 * (0.5f * vg3 * nv_e4m3_to_f32(ve3)); nv_kv_unpack_8_e2m1(vw3, vv);
        a0=fmaf(ws,vv[0],a0); a1=fmaf(ws,vv[1],a1); a2=fmaf(ws,vv[2],a2); a3=fmaf(ws,vv[3],a3); a4=fmaf(ws,vv[4],a4); a5=fmaf(ws,vv[5],a5); a6=fmaf(ws,vv[6],a6); a7=fmaf(ws,vv[7],a7);
        m_run = mn;
    }
    for (; p < end_p; p += NW) {
        int s = is_sliding ? (p & (cap - 1)) : p;
        size_t hi = (size_t)s * 4 + kvh;
        uint32_t kw = __ldg(&K_fp4[hi * 32 + lane]);
        uint8_t  ke = __ldg(&K_e4[hi * 16 + b16]);
        float    kg = __ldg(&K_gs[hi]);
        float ks = kg * nv_e4m3_to_f32(ke);
        float kv[8];
        nv_kv_unpack_8_e2m1(kw, kv);
        float dp = fmaf(q0,kv[0],fmaf(q1,kv[1],fmaf(q2,kv[2],fmaf(q3,kv[3],fmaf(q4,kv[4],fmaf(q5,kv[5],fmaf(q6,kv[6],q7*kv[7]))))))) * ks;
        float d0 = __shfl_sync(0xffffffffu, warp_sum(dp), 0);
        float mn = fmaxf(m_run, d0), al = nv_fast_exp2f(m_run - mn), w0 = nv_fast_exp2f(d0 - mn);
        l_run = fmaf(l_run, al, w0);
        uint32_t vw = __ldg(&V_fp4[hi * 32 + lane]);
        uint8_t  ve = __ldg(&V_e4[hi * 16 + b16]);
        float    vg = __ldg(&V_gs[hi]);
        float ws = w0 * (0.5f * vg * nv_e4m3_to_f32(ve));
        float vv[8];
        nv_kv_unpack_8_e2m1(vw, vv);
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

extern "C" __global__ __launch_bounds__(256) void nv_attn_smem_8w_f32_nvfp4(
    const float* q,
    const uint32_t* kf, const uint8_t* ke, const float* kg,
    const uint32_t* vf, const uint8_t* ve, const float* vg,
    const float* g, float* o, const int* p, int M, int cap, int sl, int win
) {
    nv_attn_smem_f32_nvfp4_impl<8>(q, kf, ke, kg, vf, ve, vg, g, o, p, M, cap, sl, win);
}

extern "C" __global__ __launch_bounds__(512) void nv_attn_smem_16w_f32_nvfp4(
    const float* q,
    const uint32_t* kf, const uint8_t* ke, const float* kg,
    const uint32_t* vf, const uint8_t* ve, const float* vg,
    const float* g, float* o, const int* p, int M, int cap, int sl, int win
) {
    nv_attn_smem_f32_nvfp4_impl<16>(q, kf, ke, kg, vf, ve, vg, g, o, p, M, cap, sl, win);
}

// Query-tiled GQA prefill attention over NVFP4 KV cache: BQ=16 x 4 GQA heads share 1 KV read!
// Static SMEM = 4,736 bytes (vs 16,384 B for FP16 KV -> 3.46x smaller SMEM & HBM traffic!)
extern "C" __global__ __launch_bounds__(512) void nv_attn_prefill_gqa16_nvfp4(
    const float* __restrict__ QKV,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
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
    const float scale_log2 = 0.0625f * 1.4426950408889634f * 0.5f;
    const int b16 = lane >> 1;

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

    __shared__ uint32_t smKq[TK][32];
    __shared__ uint32_t smVq[TK][32];
    __shared__ uint8_t  smKe[TK][16];
    __shared__ uint8_t  smVe[TK][16];
    __shared__ float    smKg[TK];
    __shared__ float    smVg[TK];

    for (int p0 = cta_start; p0 < cta_end; p0 += TK) {
        int lim = min(TK, cta_end - p0);
        if (wid < lim) {
            int p = p0 + wid;
            int s = is_sliding ? (p & (cap - 1)) : p;
            size_t hi = (size_t)s * 4 + kvh;
            smKq[wid][lane] = __ldg(&K_fp4[hi * 32 + lane]);
            smVq[wid][lane] = __ldg(&V_fp4[hi * 32 + lane]);
            if (lane < 16) {
                smKe[wid][lane] = __ldg(&K_e4[hi * 16 + lane]);
                smVe[wid][lane] = __ldg(&V_e4[hi * 16 + lane]);
            }
            if (lane == 0) {
                smKg[wid] = __ldg(&K_gs[hi]);
                smVg[wid] = __ldg(&V_gs[hi]);
            }
        }
        __syncthreads();
        if (active) {
            for (int t = 0; t < lim; ++t) {
                int p = p0 + t;
                if (p < start_p || p >= end_p) continue;
                float ks = smKg[t] * nv_e4m3_to_f32(smKe[t][b16]);
                float kv[8];
                nv_kv_unpack_8_e2m1(smKq[t][lane], kv);
                float d[4];
                #pragma unroll
                for (int g = 0; g < 4; ++g) {
                    float dp = fmaf(q0[g],kv[0],fmaf(q1[g],kv[1],fmaf(q2[g],kv[2],fmaf(q3[g],kv[3],fmaf(q4[g],kv[4],fmaf(q5[g],kv[5],fmaf(q6[g],kv[6],q7[g]*kv[7]))))))) * ks;
                    d[g] = __shfl_sync(0xffffffffu, warp_sum(dp), 0);
                }
                float vs = 0.5f * smVg[t] * nv_e4m3_to_f32(smVe[t][b16]);
                float vv[8];
                nv_kv_unpack_8_e2m1(smVq[t][lane], vv);
                #pragma unroll
                for (int g = 0; g < 4; ++g) {
                    float mn = fmaxf(m_run[g], d[g]);
                    float al = nv_fast_exp2f(m_run[g] - mn);
                    float w = nv_fast_exp2f(d[g] - mn);
                    float ws = w * vs;
                    l_run[g] = fmaf(l_run[g], al, w);
                    a0[g]=fmaf(a0[g],al,ws*vv[0]); a1[g]=fmaf(a1[g],al,ws*vv[1]); a2[g]=fmaf(a2[g],al,ws*vv[2]); a3[g]=fmaf(a3[g],al,ws*vv[3]);
                    a4[g]=fmaf(a4[g],al,ws*vv[4]); a5[g]=fmaf(a5[g],al,ws*vv[5]); a6[g]=fmaf(a6[g],al,ws*vv[6]); a7[g]=fmaf(a7[g],al,ws*vv[7]);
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

extern "C" __global__ __launch_bounds__(32) void nv_kv_f16_to_nvfp4(
    const uint16_t* __restrict__ src_f16,
    uint32_t* __restrict__ dst_fp4, uint8_t* __restrict__ dst_e4, float* __restrict__ dst_gs,
    int n_heads_total, int use_ceil
) {
    size_t hi = (size_t)blockIdx.x;
    if (hi >= (size_t)n_heads_total) return;
    int lane = threadIdx.x;
    const uint16_t* sp = src_f16 + hi * 256 + lane * 8;
    float v[8];
    #pragma unroll
    for (int i = 0; i < 8; ++i) v[i] = fp16_to_f32(sp[i]);
    nv_kv_quant_256_warp(v, dst_fp4 + hi * 32, dst_e4 + hi * 16, dst_gs + hi, lane, use_ceil);
}

extern "C" __global__ __launch_bounds__(32) void nv_kv_nvfp4_to_f16(
    const uint32_t* __restrict__ src_fp4, const uint8_t* __restrict__ src_e4, const float* __restrict__ src_gs,
    uint16_t* __restrict__ dst_f16, int n_heads_total
) {
    size_t hi = (size_t)blockIdx.x;
    if (hi >= (size_t)n_heads_total) return;
    int lane = threadIdx.x;
    float s = 0.5f * src_gs[hi] * nv_e4m3_to_f32(src_e4[hi * 16 + (lane >> 1)]);
    float v[8];
    nv_kv_unpack_8_e2m1(src_fp4[hi * 32 + lane], v);
    uint16_t* dp = dst_f16 + hi * 256 + lane * 8;
    #pragma unroll
    for (int i = 0; i < 8; ++i) dp[i] = f32_to_fp16(v[i] * s);
}

// =====================================================================
// 32x KV-Sharing Split-K GQA4 NVFP4 Attention (M=2..8 verify)
//   1 CTA = 1 KV head x 1 split-K range x 4 GQA heads x up to 8 M tokens
//   Eliminates 4x (GQA) x 8x (M) = 32x redundant HBM reads of KV cache!
//   Reuses existing d_attn_pacc [M, 16, 16, 256], d_attn_pm/pl [M, 16, 16].
//   Static SMEM = 2,368 B!
// =====================================================================
extern "C" __global__ __launch_bounds__(256) void nv_attn_gqa4_sk_nvfp4(
    const float* __restrict__ QKV,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
    float* __restrict__ pacc, float* __restrict__ pm, float* __restrict__ pl,
    const int* __restrict__ pos_ptr, int M, int cap, int is_sliding, int window, int split_k
) {
    constexpr int TK = 8;
    const int kvh = blockIdx.x;
    const int sk = blockIdx.y;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int m = wid;
    const bool active = (m < M);
    const int base_pos = *pos_ptr;
    const int cta_start = is_sliding ? max(0, base_pos - window + 1) : 0;
    const int cta_end = base_pos + M;
    const int total = cta_end - cta_start;
    const int chunk = (total + split_k - 1) / split_k;
    const int p_lo = cta_start + sk * chunk;
    const int p_hi = min(cta_end, p_lo + chunk);
    if (p_lo >= p_hi) {
        if (active && lane == 0) {
            #pragma unroll
            for (int g = 0; g < 4; ++g) {
                int qh = kvh * 4 + g;
                size_t si = ((size_t)m * 16 + qh) * 16 + sk;
                pm[si] = -1e30f;
                pl[si] = 0.0f;
            }
        }
        return;
    }

    const int pos_q = base_pos + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = active ? (pos_q + 1) : 0;
    const float scale_log2 = 0.0625f * 1.4426950408889634f * 0.5f;
    const int b16 = lane >> 1;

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

    __shared__ uint32_t smKq[TK][32];
    __shared__ uint32_t smVq[TK][32];
    __shared__ uint8_t  smKe[TK][16];
    __shared__ uint8_t  smVe[TK][16];
    __shared__ float    smKg[TK];
    __shared__ float    smVg[TK];

    for (int p0 = p_lo; p0 < p_hi; p0 += TK) {
        int lim = min(TK, p_hi - p0);
        if (wid < lim) {
            int p = p0 + wid;
            int s = is_sliding ? (p & (cap - 1)) : p;
            size_t hi = (size_t)s * 4 + kvh;
            smKq[wid][lane] = __ldg(&K_fp4[hi * 32 + lane]);
            smVq[wid][lane] = __ldg(&V_fp4[hi * 32 + lane]);
            if (lane < 16) {
                smKe[wid][lane] = __ldg(&K_e4[hi * 16 + lane]);
                smVe[wid][lane] = __ldg(&V_e4[hi * 16 + lane]);
            }
            if (lane == 0) {
                smKg[wid] = __ldg(&K_gs[hi]);
                smVg[wid] = __ldg(&V_gs[hi]);
            }
        }
        __syncthreads();
        if (active) {
            for (int t = 0; t < lim; ++t) {
                int p = p0 + t;
                if (p < start_p || p >= end_p) continue;
                float ks = smKg[t] * nv_e4m3_to_f32(smKe[t][b16]);
                float kv[8];
                nv_kv_unpack_8_e2m1(smKq[t][lane], kv);
                float d[4];
                #pragma unroll
                for (int g = 0; g < 4; ++g) {
                    float dp = fmaf(q0[g],kv[0],fmaf(q1[g],kv[1],fmaf(q2[g],kv[2],fmaf(q3[g],kv[3],fmaf(q4[g],kv[4],fmaf(q5[g],kv[5],fmaf(q6[g],kv[6],q7[g]*kv[7]))))))) * ks;
                    d[g] = __shfl_sync(0xffffffffu, warp_sum(dp), 0);
                }
                float vs = 0.5f * smVg[t] * nv_e4m3_to_f32(smVe[t][b16]);
                float vv[8];
                nv_kv_unpack_8_e2m1(smVq[t][lane], vv);
                #pragma unroll
                for (int g = 0; g < 4; ++g) {
                    float mn = fmaxf(m_run[g], d[g]);
                    float al = nv_fast_exp2f(m_run[g] - mn);
                    float w = nv_fast_exp2f(d[g] - mn);
                    float ws = w * vs;
                    l_run[g] = fmaf(l_run[g], al, w);
                    a0[g]=fmaf(a0[g],al,ws*vv[0]); a1[g]=fmaf(a1[g],al,ws*vv[1]); a2[g]=fmaf(a2[g],al,ws*vv[2]); a3[g]=fmaf(a3[g],al,ws*vv[3]);
                    a4[g]=fmaf(a4[g],al,ws*vv[4]); a5[g]=fmaf(a5[g],al,ws*vv[5]); a6[g]=fmaf(a6[g],al,ws*vv[6]); a7[g]=fmaf(a7[g],al,ws*vv[7]);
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
            size_t si = ((size_t)m * 16 + qh) * 16 + sk;
            if (lane == 0) {
                pm[si] = m_run[g];
                pl[si] = l_run[g];
            }
            float4* dst = (float4*)(pacc + si * 256 + lane * 8);
            dst[0] = make_float4(a0[g], a1[g], a2[g], a3[g]);
            dst[1] = make_float4(a4[g], a5[g], a6[g], a7[g]);
        }
    }
}

// =====================================================================
// 4x KV-Sharing Split-K GQA4 NVFP4 Attention (M=1 decode)
//   1 CTA = 1 KV head x 1 split-K range x 4 GQA heads (8 warps split K)
// =====================================================================
extern "C" __global__ __launch_bounds__(256) void nv_attn_gqa4_sk_m1_nvfp4(
    const float* __restrict__ QKV,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
    float* __restrict__ pacc, float* __restrict__ pm, float* __restrict__ pl,
    const int* __restrict__ pos_ptr, int cap, int is_sliding, int window, int split_k
) {
    constexpr int NW = 8;
    const int kvh = blockIdx.x;
    const int sk = blockIdx.y;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int pos_q = *pos_ptr;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const int total = end_p - start_p;
    const int chunk = (total + split_k - 1) / split_k;
    const int p_lo = start_p + sk * chunk;
    const int p_hi = min(end_p, p_lo + chunk);
    if (p_lo >= p_hi) {
        if (wid == 0 && lane == 0) {
            #pragma unroll
            for (int g = 0; g < 4; ++g) {
                int qh = kvh * 4 + g;
                size_t si = (size_t)qh * 16 + sk;
                pm[si] = -1e30f;
                pl[si] = 0.0f;
            }
        }
        return;
    }

    const float scale_log2 = 0.0625f * 1.4426950408889634f * 0.5f;
    const int b16 = lane >> 1;
    float q0[4], q1[4], q2[4], q3[4], q4[4], q5[4], q6[4], q7[4];
    float a0[4] = {}, a1[4] = {}, a2[4] = {}, a3[4] = {}, a4[4] = {}, a5[4] = {}, a6[4] = {}, a7[4] = {};
    float m_run[4] = { -1e30f, -1e30f, -1e30f, -1e30f };
    float l_run[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
    #pragma unroll
    for (int g = 0; g < 4; ++g) {
        int qh = kvh * 4 + g;
        const float4* qp = (const float4*)(QKV + qh * 256 + lane * 8);
        float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
        q0[g]=qa.x*scale_log2; q1[g]=qa.y*scale_log2; q2[g]=qa.z*scale_log2; q3[g]=qa.w*scale_log2;
        q4[g]=qb.x*scale_log2; q5[g]=qb.y*scale_log2; q6[g]=qb.z*scale_log2; q7[g]=qb.w*scale_log2;
    }
    for (int p = p_lo + wid; p < p_hi; p += NW) {
        int s = is_sliding ? (p & (cap - 1)) : p;
        size_t hi = (size_t)s * 4 + kvh;
        float ks = __ldg(&K_gs[hi]) * nv_e4m3_to_f32(__ldg(&K_e4[hi * 16 + b16]));
        float kv[8];
        nv_kv_unpack_8_e2m1(__ldg(&K_fp4[hi * 32 + lane]), kv);
        float d[4];
        #pragma unroll
        for (int g = 0; g < 4; ++g) {
            float dp = fmaf(q0[g],kv[0],fmaf(q1[g],kv[1],fmaf(q2[g],kv[2],fmaf(q3[g],kv[3],fmaf(q4[g],kv[4],fmaf(q5[g],kv[5],fmaf(q6[g],kv[6],q7[g]*kv[7]))))))) * ks;
            d[g] = __shfl_sync(0xffffffffu, warp_sum(dp), 0);
        }
        float vs = 0.5f * __ldg(&V_gs[hi]) * nv_e4m3_to_f32(__ldg(&V_e4[hi * 16 + b16]));
        float vv[8];
        nv_kv_unpack_8_e2m1(__ldg(&V_fp4[hi * 32 + lane]), vv);
        #pragma unroll
        for (int g = 0; g < 4; ++g) {
            float mn = fmaxf(m_run[g], d[g]);
            float al = nv_fast_exp2f(m_run[g] - mn);
            float w = nv_fast_exp2f(d[g] - mn);
            float ws = w * vs;
            l_run[g] = fmaf(l_run[g], al, w);
            a0[g]=fmaf(a0[g],al,ws*vv[0]); a1[g]=fmaf(a1[g],al,ws*vv[1]); a2[g]=fmaf(a2[g],al,ws*vv[2]); a3[g]=fmaf(a3[g],al,ws*vv[3]);
            a4[g]=fmaf(a4[g],al,ws*vv[4]); a5[g]=fmaf(a5[g],al,ws*vv[5]); a6[g]=fmaf(a6[g],al,ws*vv[6]); a7[g]=fmaf(a7[g],al,ws*vv[7]);
            m_run[g] = mn;
        }
    }
    __shared__ float sm_m[NW][4];
    __shared__ float sm_l[NW][4];
    __shared__ float4 sm_a[NW][64];
    #pragma unroll
    for (int g = 0; g < 4; ++g) {
        if (lane == 0) { sm_m[wid][g] = m_run[g]; sm_l[wid][g] = l_run[g]; }
        sm_a[wid][lane * 2 + 0] = make_float4(a0[g], a1[g], a2[g], a3[g]);
        sm_a[wid][lane * 2 + 1] = make_float4(a4[g], a5[g], a6[g], a7[g]);
        __syncthreads();
        if (wid == 0) {
            float mm = -1e30f;
            #pragma unroll
            for (int w = 0; w < NW; ++w) if (sm_l[w][g] > 0.0f) mm = fmaxf(mm, sm_m[w][g]);
            float lt = 0.0f, c0=0,c1=0,c2=0,c3=0,c4=0,c5=0,c6=0,c7=0;
            #pragma unroll
            for (int w = 0; w < NW; ++w) {
                float ls = sm_l[w][g];
                if (ls > 0.0f) {
                    float wt = nv_fast_exp2f(sm_m[w][g] - mm);
                    lt = fmaf(wt, ls, lt);
                    float4 p0 = sm_a[w][lane * 2 + 0], p1 = sm_a[w][lane * 2 + 1];
                    c0=fmaf(wt,p0.x,c0); c1=fmaf(wt,p0.y,c1); c2=fmaf(wt,p0.z,c2); c3=fmaf(wt,p0.w,c3);
                    c4=fmaf(wt,p1.x,c4); c5=fmaf(wt,p1.y,c5); c6=fmaf(wt,p1.z,c6); c7=fmaf(wt,p1.w,c7);
                }
            }
            int qh = kvh * 4 + g;
            size_t si = (size_t)qh * 16 + sk;
            if (lane == 0) { pm[si] = mm; pl[si] = lt; }
            float4* dst = (float4*)(pacc + si * 256 + lane * 8);
            dst[0] = make_float4(c0, c1, c2, c3);
            dst[1] = make_float4(c4, c5, c6, c7);
        }
        if (g < 3) __syncthreads();
    }
}

extern "C" __global__ __launch_bounds__(32) void nv_attn_gqa4_merge_nvfp4(
    const float* __restrict__ pacc, const float* __restrict__ pm, const float* __restrict__ pl,
    const float* __restrict__ gate, float* __restrict__ ao_f32, int M, int split_k
) {
    const int qh = blockIdx.x, m = blockIdx.y, lane = threadIdx.x;
    if (m >= M) return;
    size_t base = ((size_t)m * 16 + qh) * 16;
    float mm = -1e30f;
    for (int s = 0; s < split_k; ++s) {
        if (pl[base + s] > 0.0f) mm = fmaxf(mm, pm[base + s]);
    }
    float lt = 0.0f;
    float c0=0,c1=0,c2=0,c3=0,c4=0,c5=0,c6=0,c7=0;
    for (int s = 0; s < split_k; ++s) {
        float ls = pl[base + s];
        if (ls > 0.0f) {
            float wt = nv_fast_exp2f(pm[base + s] - mm);
            lt = fmaf(wt, ls, lt);
            const float4* sp = (const float4*)(pacc + (base + s) * 256 + lane * 8);
            float4 p0 = __ldg(&sp[0]), p1 = __ldg(&sp[1]);
            c0=fmaf(wt,p0.x,c0); c1=fmaf(wt,p0.y,c1); c2=fmaf(wt,p0.z,c2); c3=fmaf(wt,p0.w,c3);
            c4=fmaf(wt,p1.x,c4); c5=fmaf(wt,p1.y,c5); c6=fmaf(wt,p1.z,c6); c7=fmaf(wt,p1.w,c7);
        }
    }
    float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(lt, 1e-30f);
    float4* dst = (float4*)(ao_f32 + (size_t)m * 4096 + qh * 256 + lane * 8);
    dst[0] = make_float4(c0 * inv_l, c1 * inv_l, c2 * inv_l, c3 * inv_l);
    dst[1] = make_float4(c4 * inv_l, c5 * inv_l, c6 * inv_l, c7 * inv_l);
}

// =====================================================================
// Tensor-Core FlashAttention (HMMA m16n8k16.f32.f16.f16.f32) over NVFP4-KV
//   1 CTA = 1 KV head x 1 split-K range x 32 Q rows (4 GQA x 8 M)
//   256 threads = 8 warps: wq in [0,2) (16 Q rows) x wd in [0,4) (64 D cols)
//   32x KV sharing! Unpacks E2M1*E4M3 ONCE per 32 Q rows into FP16 SMEM.
//   K_gs stays FP32; V_gs folded with V_SHIFT=64.0f (safe for |V| up to 1024).
// =====================================================================
__device__ __forceinline__ uint32_t nv_f32x2_to_f16x2(float a, float b) {
    uint32_t r;
    asm("cvt.rn.f16x2.f32 %0, %2, %1;" : "=r"(r) : "f"(a), "f"(b));
    return r;
}

__device__ __forceinline__ void nv_mma_m16n8k16_f16(
    float& c0, float& c1, float& c2, float& c3,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.f32.f16.f16.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%0, %1, %2, %3};\n"
        : "+f"(c0), "+f"(c1), "+f"(c2), "+f"(c3)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1)
    );
}

__device__ __forceinline__ void nv_mma_m16n8k16_f16acc(
    uint32_t& c0, uint32_t& c1,
    uint32_t a0, uint32_t a1, uint32_t a2, uint32_t a3,
    uint32_t b0, uint32_t b1
) {
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.f16.f16.f16.f16 "
        "{%0, %1}, {%2, %3, %4, %5}, {%6, %7}, {%0, %1};\n"
        : "+r"(c0), "+r"(c1)
        : "r"(a0), "r"(a1), "r"(a2), "r"(a3), "r"(b0), "r"(b1)
    );
}

__device__ __forceinline__ void nv_f16x2_unpack_f32x2(uint32_t h2, float& a, float& b) {
    uint16_t lo = (uint16_t)(h2 & 0xFFFFu), hi = (uint16_t)(h2 >> 16);
    asm("cvt.f32.f16 %0, %1;" : "=f"(a) : "h"(lo));
    asm("cvt.f32.f16 %0, %1;" : "=f"(b) : "h"(hi));
}

extern "C" __global__ __launch_bounds__(256) void nv_attn_gqa32_sk_hmma_nvfp4(
    const float* __restrict__ QKV,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
    float* __restrict__ pacc, float* __restrict__ pm, float* __restrict__ pl,
    const int* __restrict__ pos_ptr, int M, int cap, int is_sliding, int window, int split_k
) {
    constexpr int TK = 16;
    constexpr float V_SHIFT = 64.0f;
    constexpr float INV_VS = 1.0f / V_SHIFT;
    const int kvh = blockIdx.x, sk = blockIdx.y;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wq = wid >> 2;
    const int wd = wid & 3;
    const int gid = lane >> 2;
    const int t = lane & 3;
    const int base_pos = *pos_ptr;
    const int cta_start = is_sliding ? max(0, base_pos - window + 1) : 0;
    const int cta_end = base_pos + M;
    const int total = cta_end - cta_start;
    const int chunk = (total + split_k - 1) / split_k;
    const int p_lo = cta_start + sk * chunk;
    const int p_hi = min(cta_end, p_lo + chunk);
    if (p_lo >= p_hi) {
        if (tid < M * 4) {
            int m = tid >> 2, g = tid & 3, qh = kvh * 4 + g;
            size_t si = ((size_t)m * 16 + qh) * 16 + sk;
            pm[si] = -1e30f;
            pl[si] = 0.0f;
        }
        return;
    }

    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    uint32_t q_frag[4][4];
    #pragma unroll
    for (int ks = 0; ks < 4; ++ks) {
        int d0 = wd * 64 + ks * 16 + t * 2;
        int d1 = d0 + 8;
        int r0 = wq * 16 + gid, r1 = r0 + 8;
        int m0 = r0 >> 2, g0 = r0 & 3;
        int m1 = r1 >> 2, g1 = r1 & 3;
        if (m0 < M) {
            const float* qp0 = QKV + (size_t)m0 * 6144 + (kvh * 4 + g0) * 256;
            q_frag[ks][0] = nv_f32x2_to_f16x2(qp0[d0] * scale_log2, qp0[d0 + 1] * scale_log2);
            q_frag[ks][2] = nv_f32x2_to_f16x2(qp0[d1] * scale_log2, qp0[d1 + 1] * scale_log2);
        } else { q_frag[ks][0] = 0u; q_frag[ks][2] = 0u; }
        if (m1 < M) {
            const float* qp1 = QKV + (size_t)m1 * 6144 + (kvh * 4 + g1) * 256;
            q_frag[ks][1] = nv_f32x2_to_f16x2(qp1[d0] * scale_log2, qp1[d0 + 1] * scale_log2);
            q_frag[ks][3] = nv_f32x2_to_f16x2(qp1[d1] * scale_log2, qp1[d1 + 1] * scale_log2);
        } else { q_frag[ks][1] = 0u; q_frag[ks][3] = 0u; }
    }

    __shared__ uint32_t smK[TK][132];
    __shared__ uint32_t smV[TK][129];
    __shared__ float    smKg[TK];
    __shared__ float    smS[2][4][16][16];
    __shared__ uint32_t smP[2][16][8];
    __shared__ float    smAl[2][16];
    __shared__ float    smM[2][16];
    __shared__ float    smL[2][16];
    if (tid < 32) {
        smM[tid >> 4][tid & 15] = -1e30f;
        smL[tid >> 4][tid & 15] = 0.0f;
    }

    float o_acc[8][4];
    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) { o_acc[nt][0] = 0.f; o_acc[nt][1] = 0.f; o_acc[nt][2] = 0.f; o_acc[nt][3] = 0.f; }

    const int max_sp = is_sliding ? max(0, base_pos + M - 1 - window + 1) : 0;
    const int min_ep = base_pos + 1;

    for (int p0 = p_lo; p0 < p_hi; p0 += TK) {
        int lim = min(TK, p_hi - p0);
        #pragma unroll
        for (int it = 0; it < 2; ++it) {
            int tk = wid + it * 8;
            if (tk < lim) {
                int p = p0 + tk;
                int s = is_sliding ? (p & (cap - 1)) : p;
                size_t hi = (size_t)s * 4 + kvh;
                int b16 = lane >> 1;
                if (lane == 0) smKg[tk] = __ldg(&K_gs[hi]);
                float ks = 0.5f * nv_e4m3_to_f32(__ldg(&K_e4[hi * 16 + b16]));
                float vs = 0.5f * V_SHIFT * __ldg(&V_gs[hi]) * nv_e4m3_to_f32(__ldg(&V_e4[hi * 16 + b16]));
                float kv[8], vv[8];
                nv_kv_unpack_8_e2m1(__ldg(&K_fp4[hi * 32 + lane]), kv);
                nv_kv_unpack_8_e2m1(__ldg(&V_fp4[hi * 32 + lane]), vv);
                uint32_t* kp = &smK[tk][lane * 4];
                uint32_t* vp = &smV[tk][lane * 4];
                kp[0] = nv_f32x2_to_f16x2(kv[0]*ks, kv[1]*ks);
                kp[1] = nv_f32x2_to_f16x2(kv[2]*ks, kv[3]*ks);
                kp[2] = nv_f32x2_to_f16x2(kv[4]*ks, kv[5]*ks);
                kp[3] = nv_f32x2_to_f16x2(kv[6]*ks, kv[7]*ks);
                vp[0] = nv_f32x2_to_f16x2(vv[0]*vs, vv[1]*vs);
                vp[1] = nv_f32x2_to_f16x2(vv[2]*vs, vv[3]*vs);
                vp[2] = nv_f32x2_to_f16x2(vv[4]*vs, vv[5]*vs);
                vp[3] = nv_f32x2_to_f16x2(vv[6]*vs, vv[7]*vs);
            } else {
                if (lane == 0) smKg[tk] = 0.0f;
                uint32_t* kp = &smK[tk][lane * 4];
                uint32_t* vp = &smV[tk][lane * 4];
                kp[0]=0; kp[1]=0; kp[2]=0; kp[3]=0;
                vp[0]=0; vp[1]=0; vp[2]=0; vp[3]=0;
            }
        }
        __syncthreads();

        float s0[4] = {}, s1[4] = {};
        #pragma unroll
        for (int ks = 0; ks < 4; ++ks) {
            int k_base = wd * 32 + ks * 8 + t;
            uint32_t b0_0 = smK[gid][k_base],     b0_1 = smK[gid][k_base + 4];
            uint32_t b1_0 = smK[gid + 8][k_base], b1_1 = smK[gid + 8][k_base + 4];
            nv_mma_m16n8k16_f16(s0[0], s0[1], s0[2], s0[3], q_frag[ks][0], q_frag[ks][1], q_frag[ks][2], q_frag[ks][3], b0_0, b0_1);
            nv_mma_m16n8k16_f16(s1[0], s1[1], s1[2], s1[3], q_frag[ks][0], q_frag[ks][1], q_frag[ks][2], q_frag[ks][3], b1_0, b1_1);
        }
        smS[wq][wd][gid][t * 2 + 0]     = s0[0]; smS[wq][wd][gid][t * 2 + 1]     = s0[1];
        smS[wq][wd][gid + 8][t * 2 + 0] = s0[2]; smS[wq][wd][gid + 8][t * 2 + 1] = s0[3];
        smS[wq][wd][gid][8 + t * 2 + 0]     = s1[0]; smS[wq][wd][gid][8 + t * 2 + 1]     = s1[1];
        smS[wq][wd][gid + 8][8 + t * 2 + 0] = s1[2]; smS[wq][wd][gid + 8][8 + t * 2 + 1] = s1[3];
        __syncthreads();

        bool interior = (lim == TK && p0 >= max_sp && (p0 + TK) <= min_ep);
        if (lane < 4) {
            int rl = wd * 4 + lane;
            int r = wq * 16 + rl;
            int m = r >> 2;
            float sc[16];
            float mx = smM[wq][rl];
            if (interior && m < M) {
                #pragma unroll
                for (int tk = 0; tk < 16; ++tk) {
                    float v = (smS[wq][0][rl][tk] + smS[wq][1][rl][tk] + smS[wq][2][rl][tk] + smS[wq][3][rl][tk]) * smKg[tk];
                    sc[tk] = v;
                    mx = fmaxf(mx, v);
                }
            } else {
                int pos_q = base_pos + m;
                int sp = is_sliding ? max(0, pos_q - window + 1) : 0;
                int ep = (m < M) ? (pos_q + 1) : 0;
                #pragma unroll
                for (int tk = 0; tk < 16; ++tk) {
                    int p = p0 + tk;
                    if (tk < lim && p >= sp && p < ep) {
                        float v = (smS[wq][0][rl][tk] + smS[wq][1][rl][tk] + smS[wq][2][rl][tk] + smS[wq][3][rl][tk]) * smKg[tk];
                        sc[tk] = v;
                        mx = fmaxf(mx, v);
                    } else {
                        sc[tk] = -1e30f;
                    }
                }
            }
            float al = (smL[wq][rl] > 0.0f) ? nv_fast_exp2f(smM[wq][rl] - mx) : 0.0f;
            float ls = smL[wq][rl] * al;
            #pragma unroll
            for (int tk = 0; tk < 16; tk += 2) {
                float w0 = (sc[tk + 0] > -1e20f) ? nv_fast_exp2f(sc[tk + 0] - mx) : 0.0f;
                float w1 = (sc[tk + 1] > -1e20f) ? nv_fast_exp2f(sc[tk + 1] - mx) : 0.0f;
                ls += w0 + w1;
                smP[wq][rl][tk >> 1] = nv_f32x2_to_f16x2(w0, w1);
            }
            smAl[wq][rl] = al;
            smM[wq][rl] = mx;
            smL[wq][rl] = ls;
        }
        __syncthreads();

        float al0 = smAl[wq][gid];
        float al1 = smAl[wq][gid + 8];
        uint32_t p0_f = smP[wq][gid][t];
        uint32_t p1_f = smP[wq][gid + 8][t];
        uint32_t p2_f = smP[wq][gid][t + 4];
        uint32_t p3_f = smP[wq][gid + 8][t + 4];
        int r0 = t * 2, r1 = t * 2 + 8;
        #pragma unroll
        for (int nt = 0; nt < 8; ++nt) {
            o_acc[nt][0] *= al0; o_acc[nt][1] *= al0;
            o_acc[nt][2] *= al1; o_acc[nt][3] *= al1;
            int col_h = wd * 64 + nt * 8 + gid;
            int cu = col_h >> 1;
            int hi_b = col_h & 1;
            uint32_t v0a = smV[r0][cu], v0b = smV[r0 + 1][cu];
            uint32_t v1a = smV[r1][cu], v1b = smV[r1 + 1][cu];
            uint32_t b0 = hi_b ? ((v0a >> 16) | (v0b & 0xFFFF0000u)) : ((v0a & 0xFFFFu) | (v0b << 16));
            uint32_t b1 = hi_b ? ((v1a >> 16) | (v1b & 0xFFFF0000u)) : ((v1a & 0xFFFFu) | (v1b << 16));
            nv_mma_m16n8k16_f16(o_acc[nt][0], o_acc[nt][1], o_acc[nt][2], o_acc[nt][3],
                                p0_f, p1_f, p2_f, p3_f, b0, b1);
        }
        __syncthreads();
    }

    if (wd == 0 && lane < 16) {
        int r = wq * 16 + lane, m = r >> 2, g = r & 3;
        if (m < M) {
            size_t si = ((size_t)m * 16 + kvh * 4 + g) * 16 + sk;
            pm[si] = smM[wq][lane];
            pl[si] = smL[wq][lane];
        }
    }
    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) {
        int d0 = wd * 64 + nt * 8 + t * 2;
        int r0 = wq * 16 + gid, r1 = r0 + 8;
        int m0 = r0 >> 2, g0 = r0 & 3;
        int m1 = r1 >> 2, g1 = r1 & 3;
        if (m0 < M) {
            size_t si0 = ((size_t)m0 * 16 + kvh * 4 + g0) * 16 + sk;
            *(float2*)(pacc + si0 * 256 + d0) = make_float2(o_acc[nt][0] * INV_VS, o_acc[nt][1] * INV_VS);
        }
        if (m1 < M) {
            size_t si1 = ((size_t)m1 * 16 + kvh * 4 + g1) * 16 + sk;
            *(float2*)(pacc + si1 * 256 + d0) = make_float2(o_acc[nt][2] * INV_VS, o_acc[nt][3] * INV_VS);
        }
    }
}

// =====================================================================
// Tensor-Core Prefill FlashAttention (HMMA m16n8k16) over NVFP4-KV
//   1 CTA = 1 KV head x 8 M tokens x 4 GQA heads = 32 Q rows (32x KV share!)
//   No split-K, no merge launch — writes gated ao_f32 directly!
//   Grid: (4, (M + 7) / 8, 1), Block: 256 (wq in [0,2) x wd in [0,4))
// =====================================================================
extern "C" __global__ __launch_bounds__(256) void nv_attn_prefill_gqa8_hmma_nvfp4(
    const float* __restrict__ QKV,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
    const float* __restrict__ gate, float* __restrict__ ao_f32, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    constexpr int BM = 8;
    constexpr int TK = 16;
    constexpr float V_SHIFT = 64.0f;
    constexpr float INV_VS = 1.0f / V_SHIFT;
    const int kvh = blockIdx.x;
    const int m_base = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wq = wid >> 2, wd = wid & 3;
    const int gid = lane >> 2, t = lane & 3;
    const int base_pos = *pos_ptr;
    const int p_lo = is_sliding ? max(0, base_pos + m_base - window + 1) : 0;
    const int p_hi = base_pos + min(m_base + BM, M);
    if (m_base >= M) return;

    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    uint32_t q_frag[4][4];
    #pragma unroll
    for (int ks = 0; ks < 4; ++ks) {
        int d0 = wd * 64 + ks * 16 + t * 2, d1 = d0 + 8;
        int r0 = wq * 16 + gid, r1 = r0 + 8;
        int m0 = m_base + (r0 >> 2), g0 = r0 & 3;
        int m1 = m_base + (r1 >> 2), g1 = r1 & 3;
        if (m0 < M) {
            const float* qp0 = QKV + (size_t)m0 * 6144 + (kvh * 4 + g0) * 256;
            q_frag[ks][0] = nv_f32x2_to_f16x2(qp0[d0] * scale_log2, qp0[d0 + 1] * scale_log2);
            q_frag[ks][2] = nv_f32x2_to_f16x2(qp0[d1] * scale_log2, qp0[d1 + 1] * scale_log2);
        } else { q_frag[ks][0] = 0u; q_frag[ks][2] = 0u; }
        if (m1 < M) {
            const float* qp1 = QKV + (size_t)m1 * 6144 + (kvh * 4 + g1) * 256;
            q_frag[ks][1] = nv_f32x2_to_f16x2(qp1[d0] * scale_log2, qp1[d0 + 1] * scale_log2);
            q_frag[ks][3] = nv_f32x2_to_f16x2(qp1[d1] * scale_log2, qp1[d1 + 1] * scale_log2);
        } else { q_frag[ks][1] = 0u; q_frag[ks][3] = 0u; }
    }

    __shared__ uint32_t smK[TK][132];
    __shared__ uint32_t smV[TK][129];
    __shared__ float    smKg[TK];
    __shared__ float    smS[2][4][16][16];
    __shared__ uint32_t smP[2][16][8];
    __shared__ float    smAl[2][16];
    __shared__ float    smM[2][16];
    __shared__ float    smL[2][16];
    if (tid < 32) {
        smM[tid >> 4][tid & 15] = -1e30f;
        smL[tid >> 4][tid & 15] = 0.0f;
    }

    float o_acc[8][4];
    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) { o_acc[nt][0] = 0.f; o_acc[nt][1] = 0.f; o_acc[nt][2] = 0.f; o_acc[nt][3] = 0.f; }

    for (int p0 = p_lo; p0 < p_hi; p0 += TK) {
        int lim = min(TK, p_hi - p0);
        #pragma unroll
        for (int it = 0; it < 2; ++it) {
            int tk = wid + it * 8;
            if (tk < lim) {
                int p = p0 + tk;
                int s = is_sliding ? (p & (cap - 1)) : p;
                size_t hi = (size_t)s * 4 + kvh;
                int b16 = lane >> 1;
                if (lane == 0) smKg[tk] = __ldg(&K_gs[hi]);
                float ks = 0.5f * nv_e4m3_to_f32(__ldg(&K_e4[hi * 16 + b16]));
                float vs = 0.5f * V_SHIFT * __ldg(&V_gs[hi]) * nv_e4m3_to_f32(__ldg(&V_e4[hi * 16 + b16]));
                float kv[8], vv[8];
                nv_kv_unpack_8_e2m1(__ldg(&K_fp4[hi * 32 + lane]), kv);
                nv_kv_unpack_8_e2m1(__ldg(&V_fp4[hi * 32 + lane]), vv);
                uint32_t* kp = &smK[tk][lane * 4];
                uint32_t* vp = &smV[tk][lane * 4];
                kp[0] = nv_f32x2_to_f16x2(kv[0]*ks, kv[1]*ks);
                kp[1] = nv_f32x2_to_f16x2(kv[2]*ks, kv[3]*ks);
                kp[2] = nv_f32x2_to_f16x2(kv[4]*ks, kv[5]*ks);
                kp[3] = nv_f32x2_to_f16x2(kv[6]*ks, kv[7]*ks);
                vp[0] = nv_f32x2_to_f16x2(vv[0]*vs, vv[1]*vs);
                vp[1] = nv_f32x2_to_f16x2(vv[2]*vs, vv[3]*vs);
                vp[2] = nv_f32x2_to_f16x2(vv[4]*vs, vv[5]*vs);
                vp[3] = nv_f32x2_to_f16x2(vv[6]*vs, vv[7]*vs);
            } else {
                if (lane == 0) smKg[tk] = 0.0f;
                uint32_t* kp = &smK[tk][lane * 4];
                uint32_t* vp = &smV[tk][lane * 4];
                kp[0]=0; kp[1]=0; kp[2]=0; kp[3]=0;
                vp[0]=0; vp[1]=0; vp[2]=0; vp[3]=0;
            }
        }
        __syncthreads();

        float s0[4] = {}, s1[4] = {};
        #pragma unroll
        for (int ks = 0; ks < 4; ++ks) {
            int k_base = wd * 32 + ks * 8 + t;
            nv_mma_m16n8k16_f16(s0[0], s0[1], s0[2], s0[3], q_frag[ks][0], q_frag[ks][1], q_frag[ks][2], q_frag[ks][3], smK[gid][k_base], smK[gid][k_base + 4]);
            nv_mma_m16n8k16_f16(s1[0], s1[1], s1[2], s1[3], q_frag[ks][0], q_frag[ks][1], q_frag[ks][2], q_frag[ks][3], smK[gid + 8][k_base], smK[gid + 8][k_base + 4]);
        }
        smS[wq][wd][gid][t * 2 + 0]     = s0[0];
        smS[wq][wd][gid][t * 2 + 1]     = s0[1];
        smS[wq][wd][gid + 8][t * 2 + 0] = s0[2];
        smS[wq][wd][gid + 8][t * 2 + 1] = s0[3];
        smS[wq][wd][gid][8 + t * 2 + 0]     = s1[0];
        smS[wq][wd][gid][8 + t * 2 + 1]     = s1[1];
        smS[wq][wd][gid + 8][8 + t * 2 + 0] = s1[2];
        smS[wq][wd][gid + 8][8 + t * 2 + 1] = s1[3];
        __syncthreads();

        if (lane < 4) {
            int rl = wd * 4 + lane;
            int r = wq * 16 + rl;
            int m = m_base + (r >> 2);
            int pos_q = base_pos + m;
            int sp = is_sliding ? max(0, pos_q - window + 1) : 0;
            int ep = (m < M) ? (pos_q + 1) : 0;
            float sc[16];
            float mx = smM[wq][rl];
            #pragma unroll
            for (int tk = 0; tk < 16; ++tk) {
                int p = p0 + tk;
                if (tk < lim && p >= sp && p < ep) {
                    float v = (smS[wq][0][rl][tk] + smS[wq][1][rl][tk] + smS[wq][2][rl][tk] + smS[wq][3][rl][tk]) * smKg[tk];
                    sc[tk] = v;
                    mx = fmaxf(mx, v);
                } else {
                    sc[tk] = -1e30f;
                }
            }
            float al = (smL[wq][rl] > 0.0f) ? nv_fast_exp2f(smM[wq][rl] - mx) : 0.0f;
            float ls = smL[wq][rl] * al;
            #pragma unroll
            for (int tk = 0; tk < 16; tk += 2) {
                float w0 = (sc[tk + 0] > -1e20f) ? nv_fast_exp2f(sc[tk + 0] - mx) : 0.0f;
                float w1 = (sc[tk + 1] > -1e20f) ? nv_fast_exp2f(sc[tk + 1] - mx) : 0.0f;
                ls += w0 + w1;
                smP[wq][rl][tk >> 1] = nv_f32x2_to_f16x2(w0, w1);
            }
            smAl[wq][rl] = al;
            smM[wq][rl] = mx;
            smL[wq][rl] = ls;
        }
        __syncthreads();

        float al0 = smAl[wq][gid], al1 = smAl[wq][gid + 8];
        uint32_t p0_f = smP[wq][gid][t], p1_f = smP[wq][gid + 8][t];
        uint32_t p2_f = smP[wq][gid][t + 4], p3_f = smP[wq][gid + 8][t + 4];
        int r0 = t * 2, r1 = t * 2 + 8;
        #pragma unroll
        for (int nt = 0; nt < 8; ++nt) {
            o_acc[nt][0] *= al0; o_acc[nt][1] *= al0;
            o_acc[nt][2] *= al1; o_acc[nt][3] *= al1;
            int col_h = wd * 64 + nt * 8 + gid;
            int cu = col_h >> 1, hi_b = col_h & 1;
            uint32_t v0a = smV[r0][cu], v0b = smV[r0 + 1][cu];
            uint32_t v1a = smV[r1][cu], v1b = smV[r1 + 1][cu];
            uint32_t b0 = hi_b ? ((v0a >> 16) | (v0b & 0xFFFF0000u)) : ((v0a & 0xFFFFu) | (v0b << 16));
            uint32_t b1 = hi_b ? ((v1a >> 16) | (v1b & 0xFFFF0000u)) : ((v1a & 0xFFFFu) | (v1b << 16));
            nv_mma_m16n8k16_f16(o_acc[nt][0], o_acc[nt][1], o_acc[nt][2], o_acc[nt][3],
                                p0_f, p1_f, p2_f, p3_f, b0, b1);
        }
        __syncthreads();
    }

    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) {
        int d0 = wd * 64 + nt * 8 + t * 2;
        int r0 = wq * 16 + gid, r1 = r0 + 8;
        int m0 = m_base + (r0 >> 2), g0 = r0 & 3;
        int m1 = m_base + (r1 >> 2), g1 = r1 & 3;
        if (m0 < M) {
            int qh0 = kvh * 4 + g0;
            float inv0 = INV_VS * __ldg(&gate[(size_t)m0 * 16 + qh0]) / fmaxf(smL[wq][gid], 1e-30f);
            *(float2*)(ao_f32 + (size_t)m0 * 4096 + qh0 * 256 + d0) = make_float2(o_acc[nt][0] * inv0, o_acc[nt][1] * inv0);
        }
        if (m1 < M) {
            int qh1 = kvh * 4 + g1;
            float inv1 = INV_VS * __ldg(&gate[(size_t)m1 * 16 + qh1]) / fmaxf(smL[wq][gid + 8], 1e-30f);
            *(float2*)(ao_f32 + (size_t)m1 * 4096 + qh1 * 256 + d0) = make_float2(o_acc[nt][2] * inv1, o_acc[nt][3] * inv1);
        }
    }
}

// =====================================================================
// Unthrottled AD103 HMMA Prefill FlashAttention (f16.f16.f16.f16 inner MMA!)
// Uses nv_mma_m16n8k16_f16acc & nv_f16x2_unpack_f32x2 defined above.
extern "C" __global__ __launch_bounds__(256) void nv_attn_prefill_gqa8_hmma_f16acc_nvfp4(
    const float* __restrict__ QKV,
    const uint32_t* __restrict__ K_fp4, const uint8_t* __restrict__ K_e4, const float* __restrict__ K_gs,
    const uint32_t* __restrict__ V_fp4, const uint8_t* __restrict__ V_e4, const float* __restrict__ V_gs,
    const float* __restrict__ gate, float* __restrict__ ao_f32, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    constexpr int BM = 8;
    constexpr int TK = 16;
    constexpr float V_SHIFT = 64.0f;
    constexpr float INV_VS = 1.0f / V_SHIFT;
    // Extra scale down on Q so partial f16 Q@K^T never overflows (unscaled by 16.0f in FP32 after sum!)
    constexpr float Q_PRESCALE = 0.0625f;
    const float scale_log2 = 0.0625f * 1.4426950408889634f * Q_PRESCALE;
    const int kvh = blockIdx.x;
    const int m_base = blockIdx.y * BM;
    if (m_base >= M) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wq = wid >> 2, wd = wid & 3;
    const int gid = lane >> 2, t = lane & 3;
    const int base_pos = *pos_ptr;
    const int p_lo = is_sliding ? max(0, base_pos + m_base - window + 1) : 0;
    const int p_hi = base_pos + min(m_base + BM, M);

    uint32_t q_frag[4][4];
    #pragma unroll
    for (int ks = 0; ks < 4; ++ks) {
        int d0 = wd * 64 + ks * 16 + t * 2, d1 = d0 + 8;
        int r0 = wq * 16 + gid, r1 = r0 + 8;
        int m0 = m_base + (r0 >> 2), g0 = r0 & 3;
        int m1 = m_base + (r1 >> 2), g1 = r1 & 3;
        if (m0 < M) {
            const float* qp0 = QKV + (size_t)m0 * 6144 + (kvh * 4 + g0) * 256;
            q_frag[ks][0] = nv_f32x2_to_f16x2(qp0[d0] * scale_log2, qp0[d0 + 1] * scale_log2);
            q_frag[ks][2] = nv_f32x2_to_f16x2(qp0[d1] * scale_log2, qp0[d1 + 1] * scale_log2);
        } else { q_frag[ks][0] = 0u; q_frag[ks][2] = 0u; }
        if (m1 < M) {
            const float* qp1 = QKV + (size_t)m1 * 6144 + (kvh * 4 + g1) * 256;
            q_frag[ks][1] = nv_f32x2_to_f16x2(qp1[d0] * scale_log2, qp1[d0 + 1] * scale_log2);
            q_frag[ks][3] = nv_f32x2_to_f16x2(qp1[d1] * scale_log2, qp1[d1 + 1] * scale_log2);
        } else { q_frag[ks][1] = 0u; q_frag[ks][3] = 0u; }
    }

    __shared__ uint32_t smK[TK][132];
    __shared__ uint32_t smV[TK][129];
    __shared__ float    smKg[TK];
    __shared__ float    smS[2][4][16][16];
    __shared__ uint32_t smP[2][16][8];
    __shared__ float    smAl[2][16];
    __shared__ float    smM[2][16];
    __shared__ float    smL[2][16];
    if (tid < 32) { smM[tid >> 4][tid & 15] = -1e30f; smL[tid >> 4][tid & 15] = 0.0f; }

    float o_acc[8][4];
    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) { o_acc[nt][0] = 0.f; o_acc[nt][1] = 0.f; o_acc[nt][2] = 0.f; o_acc[nt][3] = 0.f; }

    const int max_sp = is_sliding ? max(0, base_pos + min(m_base + BM - 1, M - 1) - window + 1) : 0;
    const int min_ep = base_pos + m_base + 1;

    for (int p0 = p_lo; p0 < p_hi; p0 += TK) {
        int lim = min(TK, p_hi - p0);
        #pragma unroll
        for (int it = 0; it < 2; ++it) {
            int tk = wid + it * 8;
            if (tk < lim) {
                int p = p0 + tk;
                int s = is_sliding ? (p & (cap - 1)) : p;
                size_t hi = (size_t)s * 4 + kvh;
                int b16 = lane >> 1;
                if (lane == 0) smKg[tk] = __ldg(&K_gs[hi]) * (1.0f / Q_PRESCALE);
                float ks = 0.5f * nv_e4m3_to_f32(__ldg(&K_e4[hi * 16 + b16]));
                float vs = 0.5f * V_SHIFT * __ldg(&V_gs[hi]) * nv_e4m3_to_f32(__ldg(&V_e4[hi * 16 + b16]));
                float kv[8], vv[8];
                nv_kv_unpack_8_e2m1(__ldg(&K_fp4[hi * 32 + lane]), kv);
                nv_kv_unpack_8_e2m1(__ldg(&V_fp4[hi * 32 + lane]), vv);
                uint32_t* kp = &smK[tk][lane * 4];
                uint32_t* vp = &smV[tk][lane * 4];
                kp[0] = nv_f32x2_to_f16x2(kv[0]*ks, kv[1]*ks);
                kp[1] = nv_f32x2_to_f16x2(kv[2]*ks, kv[3]*ks);
                kp[2] = nv_f32x2_to_f16x2(kv[4]*ks, kv[5]*ks);
                kp[3] = nv_f32x2_to_f16x2(kv[6]*ks, kv[7]*ks);
                vp[0] = nv_f32x2_to_f16x2(vv[0]*vs, vv[1]*vs);
                vp[1] = nv_f32x2_to_f16x2(vv[2]*vs, vv[3]*vs);
                vp[2] = nv_f32x2_to_f16x2(vv[4]*vs, vv[5]*vs);
                vp[3] = nv_f32x2_to_f16x2(vv[6]*vs, vv[7]*vs);
            } else {
                if (lane == 0) smKg[tk] = 0.0f;
                uint32_t* kp = &smK[tk][lane * 4];
                uint32_t* vp = &smV[tk][lane * 4];
                kp[0]=0; kp[1]=0; kp[2]=0; kp[3]=0;
                vp[0]=0; vp[1]=0; vp[2]=0; vp[3]=0;
            }
        }
        __syncthreads();

        // Unthrottled f16.f16.f16.f16 Q @ K^T!
        uint32_t s0[2] = {0u, 0u}, s1[2] = {0u, 0u};
        #pragma unroll
        for (int ks = 0; ks < 4; ++ks) {
            int k_base = wd * 32 + ks * 8 + t;
            nv_mma_m16n8k16_f16acc(s0[0], s0[1], q_frag[ks][0], q_frag[ks][1], q_frag[ks][2], q_frag[ks][3], smK[gid][k_base], smK[gid][k_base + 4]);
            nv_mma_m16n8k16_f16acc(s1[0], s1[1], q_frag[ks][0], q_frag[ks][1], q_frag[ks][2], q_frag[ks][3], smK[gid + 8][k_base], smK[gid + 8][k_base + 4]);
        }
        float f00, f01, f02, f03, f10, f11, f12, f13;
        nv_f16x2_unpack_f32x2(s0[0], f00, f01); nv_f16x2_unpack_f32x2(s0[1], f02, f03);
        nv_f16x2_unpack_f32x2(s1[0], f10, f11); nv_f16x2_unpack_f32x2(s1[1], f12, f13);
        smS[wq][wd][gid][t * 2 + 0]     = f00; smS[wq][wd][gid][t * 2 + 1]     = f01;
        smS[wq][wd][gid + 8][t * 2 + 0] = f02; smS[wq][wd][gid + 8][t * 2 + 1] = f03;
        smS[wq][wd][gid][8 + t * 2 + 0]     = f10; smS[wq][wd][gid][8 + t * 2 + 1]     = f11;
        smS[wq][wd][gid + 8][8 + t * 2 + 0] = f12; smS[wq][wd][gid + 8][8 + t * 2 + 1] = f13;
        __syncthreads();

        bool interior = (lim == TK && p0 >= max_sp && (p0 + TK) <= min_ep);
        if (lane < 4) {
            int rl = wd * 4 + lane;
            int r = wq * 16 + rl;
            int m = m_base + (r >> 2);
            float sc[16];
            float mx = smM[wq][rl];
            if (interior && m < M) {
                #pragma unroll
                for (int tk = 0; tk < 16; ++tk) {
                    float v = (smS[wq][0][rl][tk] + smS[wq][1][rl][tk] + smS[wq][2][rl][tk] + smS[wq][3][rl][tk]) * smKg[tk];
                    sc[tk] = v;
                    mx = fmaxf(mx, v);
                }
            } else {
                int pos_q = base_pos + m;
                int sp = is_sliding ? max(0, pos_q - window + 1) : 0;
                int ep = (m < M) ? (pos_q + 1) : 0;
                #pragma unroll
                for (int tk = 0; tk < 16; ++tk) {
                    int p = p0 + tk;
                    if (tk < lim && p >= sp && p < ep) {
                        float v = (smS[wq][0][rl][tk] + smS[wq][1][rl][tk] + smS[wq][2][rl][tk] + smS[wq][3][rl][tk]) * smKg[tk];
                        sc[tk] = v;
                        mx = fmaxf(mx, v);
                    } else sc[tk] = -1e30f;
                }
            }
            float al = (smL[wq][rl] > 0.0f) ? nv_fast_exp2f(smM[wq][rl] - mx) : 0.0f;
            float ls = smL[wq][rl] * al;
            #pragma unroll
            for (int tk = 0; tk < 16; tk += 2) {
                float w0 = (sc[tk + 0] > -1e20f) ? nv_fast_exp2f(sc[tk + 0] - mx) : 0.0f;
                float w1 = (sc[tk + 1] > -1e20f) ? nv_fast_exp2f(sc[tk + 1] - mx) : 0.0f;
                ls += w0 + w1;
                smP[wq][rl][tk >> 1] = nv_f32x2_to_f16x2(w0, w1);
            }
            smAl[wq][rl] = al; smM[wq][rl] = mx; smL[wq][rl] = ls;
        }
        __syncthreads();

        // Unthrottled f16.f16.f16.f16 P @ V tile -> FP32 running accumulator!
        float al0 = smAl[wq][gid], al1 = smAl[wq][gid + 8];
        uint32_t p0_f = smP[wq][gid][t], p1_f = smP[wq][gid + 8][t];
        uint32_t p2_f = smP[wq][gid][t + 4], p3_f = smP[wq][gid + 8][t + 4];
        int r0 = t * 2, r1 = t * 2 + 8;
        #pragma unroll
        for (int nt = 0; nt < 8; ++nt) {
            int col_h = wd * 64 + nt * 8 + gid;
            int cu = col_h >> 1, hi_b = col_h & 1;
            uint32_t v0a = smV[r0][cu], v0b = smV[r0 + 1][cu];
            uint32_t v1a = smV[r1][cu], v1b = smV[r1 + 1][cu];
            uint32_t b0 = hi_b ? ((v0a >> 16) | (v0b & 0xFFFF0000u)) : ((v0a & 0xFFFFu) | (v0b << 16));
            uint32_t b1 = hi_b ? ((v1a >> 16) | (v1b & 0xFFFF0000u)) : ((v1a & 0xFFFFu) | (v1b << 16));
            uint32_t pv0 = 0u, pv1 = 0u;
            nv_mma_m16n8k16_f16acc(pv0, pv1, p0_f, p1_f, p2_f, p3_f, b0, b1);
            float t0, t1, t2, t3;
            nv_f16x2_unpack_f32x2(pv0, t0, t1); nv_f16x2_unpack_f32x2(pv1, t2, t3);
            o_acc[nt][0] = fmaf(o_acc[nt][0], al0, t0); o_acc[nt][1] = fmaf(o_acc[nt][1], al0, t1);
            o_acc[nt][2] = fmaf(o_acc[nt][2], al1, t2); o_acc[nt][3] = fmaf(o_acc[nt][3], al1, t3);
        }
        __syncthreads();
    }

    #pragma unroll
    for (int nt = 0; nt < 8; ++nt) {
        int d0 = wd * 64 + nt * 8 + t * 2;
        int r0 = wq * 16 + gid, r1 = r0 + 8;
        int m0 = m_base + (r0 >> 2), g0 = r0 & 3;
        int m1 = m_base + (r1 >> 2), g1 = r1 & 3;
        if (m0 < M) {
            int qh0 = kvh * 4 + g0;
            float inv0 = INV_VS * __ldg(&gate[(size_t)m0 * 16 + qh0]) / fmaxf(smL[wq][gid], 1e-30f);
            *(float2*)(ao_f32 + (size_t)m0 * 4096 + qh0 * 256 + d0) = make_float2(o_acc[nt][0] * inv0, o_acc[nt][1] * inv0);
        }
        if (m1 < M) {
            int qh1 = kvh * 4 + g1;
            float inv1 = INV_VS * __ldg(&gate[(size_t)m1 * 16 + qh1]) / fmaxf(smL[wq][gid + 8], 1e-30f);
            *(float2*)(ao_f32 + (size_t)m1 * 4096 + qh1 * 256 + d0) = make_float2(o_acc[nt][2] * inv1, o_acc[nt][3] * inv1);
        }
    }
}
