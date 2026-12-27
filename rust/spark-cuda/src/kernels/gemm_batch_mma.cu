// =====================================================================
// BIG-M BATCHED PREFILL INT8 TENSOR CORE SUITE (M_TILE = 32, M up to 256+)
// grid = (ceil(M/32), N/16, 1) so all M-tiles share weight tile in L2!
// =====================================================================
__device__ __forceinline__ uint32_t pack_q6k_i8x4(
    const uint8_t* ql_p,
    const uint8_t* qh_p,
    int l0,
    int ql_shift,
    int qh_shift
) {
    uint32_t out = 0u;
    #pragma unroll
    for (int i = 0; i < 4; ++i) {
        int l = l0 + i;
        int q = ((ql_p[l] >> ql_shift) & 0x0f) | (((qh_p[l] >> qh_shift) & 0x03) << 4);
        int8_t qi = (int8_t)(q - 32);
        out |= ((uint32_t)(uint8_t)qi) << (i * 8);
    }
    return out;
}

extern "C" __global__ void repack_q6_k_to_mma(
    const uint8_t* __restrict__ W_raw,
    uint4* __restrict__ W_qs,
    float* __restrict__ W_d,
    int N, int K
) {
    const int nb = K >> 5;
    const int nsb = K >> 8;
    const int n_tiles = N >> 4;
    const size_t row_bytes = (size_t)nsb * 210;
    const int idx = blockIdx.x * blockDim.x + threadIdx.x;
    const int total = n_tiles * nb * 32;
    if (idx >= total) return;

    int lane = idx & 31;
    int t_b  = idx >> 5;
    int b    = t_b % nb;
    int tile = t_b / nb;
    int sb   = b >> 3;
    int sub  = b & 7;
    int half_i = sub >> 2;
    int grp    = sub & 3;
    int ql_off = half_i * 64 + ((grp & 1) ? 32 : 0);
    int qh_off = 128 + half_i * 32;
    int ql_shift = (grp >= 2) ? 4 : 0;
    int qh_shift = grp * 2;
    int sc_base  = 192 + half_i * 8 + grp * 2;

    int gid = lane >> 2;
    int t   = lane & 3;
    int r0  = tile * 16 + gid;
    int r1  = r0 + 8;
    const uint8_t* b0 = W_raw + (size_t)r0 * row_bytes + (size_t)sb * 210;
    const uint8_t* b1 = W_raw + (size_t)r1 * row_bytes + (size_t)sb * 210;
    W_qs[idx] = make_uint4(
        pack_q6k_i8x4(b0 + ql_off, b0 + qh_off, t * 4, ql_shift, qh_shift),
        pack_q6k_i8x4(b1 + ql_off, b1 + qh_off, t * 4, ql_shift, qh_shift),
        pack_q6k_i8x4(b0 + ql_off, b0 + qh_off, t * 4 + 16, ql_shift, qh_shift),
        pack_q6k_i8x4(b1 + ql_off, b1 + qh_off, t * 4 + 16, ql_shift, qh_shift)
    );
    if (lane < 16) {
        int r = tile * 16 + lane;
        const uint8_t* br = W_raw + (size_t)r * row_bytes + (size_t)sb * 210;
        float df = fp16_to_f32(rd_u16_unaligned(br + 208));
        int8_t sc_lo = (int8_t)br[sc_base];
        int8_t sc_hi = (int8_t)br[sc_base + 1];
        W_d[(size_t)t_b * 32 + lane] = df * (float)sc_lo;
        W_d[(size_t)t_b * 32 + 16 + lane] = df * (float)sc_hi;
    }
}

extern "C" __global__ __launch_bounds__(128) void gemm_q4_k_batch_mma(
    const uint4* __restrict__ W_qs,
    const uint4* __restrict__ W_hdr,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nsb = K >> 8;
    const int nb  = K >> 5;
    const int m_base = blockIdx.x * 32;
    const int tile   = blockIdx.y;
    if ((tile << 4) >= N || m_base >= M) return;
    const int wid  = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    float a0[4] = {0,0,0,0}, a1[4] = {0,0,0,0}, a2[4] = {0,0,0,0}, a3[4] = {0,0,0,0};
    for (int sb = wid; sb < nsb; sb += 4) {
        size_t t_sb = (size_t)tile * nsb + sb;
        uint4 h0 = __ldg(&W_hdr[t_sb * 16 + gid]);
        uint4 h1 = __ldg(&W_hdr[t_sb * 16 + gid + 8]);
        const uint8_t* s0p = (const uint8_t*)&h0 + 4;
        const uint8_t* s1p = (const uint8_t*)&h1 + 4;
        float d0 = fp16_to_f32((uint16_t)(h0.x & 0xffffu)), dm0b = fp16_to_f32((uint16_t)(h0.x >> 16));
        float d1 = fp16_to_f32((uint16_t)(h1.x & 0xffffu)), dm1b = fp16_to_f32((uint16_t)(h1.x >> 16));
        #pragma unroll
        for (int g = 0; g < 4; ++g) {
            int j_lo = g * 2, j_hi = j_lo + 1;
            int b_lo = sb * 8 + j_lo;
            uint4 wq = __ldg(&W_qs[(t_sb * 4 + g) * 32 + lane]);
            uint32_t wl0 = wq.x & 0x0f0f0f0fu, wl1 = wq.y & 0x0f0f0f0fu;
            uint32_t wl2 = wq.z & 0x0f0f0f0fu, wl3 = wq.w & 0x0f0f0f0fu;
            uint32_t wh0 = (wq.x >> 4) & 0x0f0f0f0fu, wh1 = (wq.y >> 4) & 0x0f0f0f0fu;
            uint32_t wh2 = (wq.z >> 4) & 0x0f0f0f0fu, wh3 = (wq.w >> 4) & 0x0f0f0f0fu;
            uint8_t sc0l,mn0l,sc0h,mn0h,sc1l,mn1l,sc1h,mn1h;
            get_scale_min_k4(j_lo,s0p,&sc0l,&mn0l); get_scale_min_k4(j_hi,s0p,&sc0h,&mn0h);
            get_scale_min_k4(j_lo,s1p,&sc1l,&mn1l); get_scale_min_k4(j_hi,s1p,&sc1h,&mn1h);
            float d0l = d0 * (float)sc0l, m0l = dm0b * (float)mn0l;
            float d0h = d0 * (float)sc0h, m0h = dm0b * (float)mn0h;
            float d1l = d1 * (float)sc1l, m1l = dm1b * (float)mn1l;
            float d1h = d1 * (float)sc1h, m1h = dm1b * (float)mn1h;
            #pragma unroll
            for (int mg = 0; mg < 4; ++mg) {
                int mr = m_base + mg * 8 + gid;
                uint32_t bl0 = 0, bl1 = 0, bh0 = 0, bh1 = 0;
                float xdl = 0.0f, xsl = 0.0f, xdh = 0.0f, xsh = 0.0f;
                if (mr < M) {
                    const BlockQ8_1* xbl = &X[(size_t)mr * nb + b_lo];
                    const BlockQ8_1* xbh = xbl + 1;
                    bl0 = (uint32_t)__ldg(&xbl->qs[t]); bl1 = (uint32_t)__ldg(&xbl->qs[t + 4]);
                    xdl = __ldg(&xbl->d); xsl = __ldg(&xbl->s);
                    bh0 = (uint32_t)__ldg(&xbh->qs[t]); bh1 = (uint32_t)__ldg(&xbh->qs[t + 4]);
                    xdh = __ldg(&xbh->d); xsh = __ldg(&xbh->s);
                }
                int dl0, dl1, dl2, dl3, dh0, dh1, dh2, dh3;
                mma_m16n8k32_s8(dl0, dl1, dl2, dl3, wl0, wl1, wl2, wl3, bl0, bl1);
                mma_m16n8k32_s8(dh0, dh1, dh2, dh3, wh0, wh1, wh2, wh3, bh0, bh1);
                float xdl0=__shfl_sync(0xffffffffu,xdl,col0*4), xdl1=__shfl_sync(0xffffffffu,xdl,col1*4);
                float xsl0=__shfl_sync(0xffffffffu,xsl,col0*4), xsl1=__shfl_sync(0xffffffffu,xsl,col1*4);
                float xdh0=__shfl_sync(0xffffffffu,xdh,col0*4), xdh1=__shfl_sync(0xffffffffu,xdh,col1*4);
                float xsh0=__shfl_sync(0xffffffffu,xsh,col0*4), xsh1=__shfl_sync(0xffffffffu,xsh,col1*4);
                a0[mg]+=(d0l*xdl0*(float)dl0 - m0l*xsl0) + (d0h*xdh0*(float)dh0 - m0h*xsh0);
                a1[mg]+=(d0l*xdl1*(float)dl1 - m0l*xsl1) + (d0h*xdh1*(float)dh1 - m0h*xsh1);
                a2[mg]+=(d1l*xdl0*(float)dl2 - m1l*xsl0) + (d1h*xdh0*(float)dh2 - m1h*xsh0);
                a3[mg]+=(d1l*xdl1*(float)dl3 - m1l*xsl1) + (d1h*xdh1*(float)dh3 - m1h*xsh1);
            }
        }
    }
    __shared__ float4 s_acc[4][4][32];
    #pragma unroll
    for (int mg = 0; mg < 4; ++mg) {
        s_acc[mg][wid][lane] = make_float4(a0[mg], a1[mg], a2[mg], a3[mg]);
    }
    __syncthreads();
    if (wid == 0) {
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int mg = 0; mg < 4; ++mg) {
            float4 s = s_acc[mg][0][lane];
            #pragma unroll
            for (int w = 1; w < 4; ++w) {
                float4 v = s_acc[mg][w][lane];
                s.x += v.x; s.y += v.y; s.z += v.z; s.w += v.w;
            }
            int m0 = m_base + mg * 8 + col0;
            int m1 = m_base + mg * 8 + col1;
            if (m0 < M) { Y[(size_t)m0*N + r0] = s.x; Y[(size_t)m0*N + r1] = s.z; }
            if (m1 < M) { Y[(size_t)m1*N + r0] = s.y; Y[(size_t)m1*N + r1] = s.w; }
        }
    }
}


extern "C" __global__ __launch_bounds__(128) void gemm_q6_k_batch_mma(
    const uint4* __restrict__ W_qs,
    const float* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const int m_base = blockIdx.x * 32;
    const int tile   = blockIdx.y;
    if ((tile << 4) >= N || m_base >= M) return;
    const int wid  = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    float a0[4] = {0,0,0,0}, a1[4] = {0,0,0,0}, a2[4] = {0,0,0,0}, a3[4] = {0,0,0,0};
    for (int b = wid; b < nb; b += 4) {
        size_t t_b = (size_t)tile * nb + b;
        uint4 wq = __ldg(&W_qs[t_b * 32 + lane]);
        float d0l = __ldg(&W_d[t_b * 32 + gid]);
        float d1l = __ldg(&W_d[t_b * 32 + gid + 8]);
        float d0h = __ldg(&W_d[t_b * 32 + 16 + gid]);
        float d1h = __ldg(&W_d[t_b * 32 + 24 + gid]);
        #pragma unroll
        for (int mg = 0; mg < 4; ++mg) {
            int mr = m_base + mg * 8 + gid;
            uint32_t b0 = 0, b1 = 0;
            float xd = 0.0f;
            if (mr < M) {
                const BlockQ8_1* xb = &X[(size_t)mr * nb + b];
                b0 = (uint32_t)__ldg(&xb->qs[t]);
                b1 = (uint32_t)__ldg(&xb->qs[t + 4]);
                xd = __ldg(&xb->d);
            }
            int l0, l1, l2, l3, h0, h1, h2, h3;
            mma_m16n8k32_s8(l0, l1, l2, l3, wq.x, wq.y, 0u, 0u, b0, 0u);
            mma_m16n8k32_s8(h0, h1, h2, h3, 0u, 0u, wq.z, wq.w, 0u, b1);
            float xd0 = __shfl_sync(0xffffffffu, xd, col0 * 4);
            float xd1 = __shfl_sync(0xffffffffu, xd, col1 * 4);
            a0[mg] += xd0 * (d0l * (float)l0 + d0h * (float)h0);
            a1[mg] += xd1 * (d0l * (float)l1 + d0h * (float)h1);
            a2[mg] += xd0 * (d1l * (float)l2 + d1h * (float)h2);
            a3[mg] += xd1 * (d1l * (float)l3 + d1h * (float)h3);
        }
    }
    __shared__ float4 s_acc[4][4][32];
    #pragma unroll
    for (int mg = 0; mg < 4; ++mg) {
        s_acc[mg][wid][lane] = make_float4(a0[mg], a1[mg], a2[mg], a3[mg]);
    }
    __syncthreads();
    if (wid == 0) {
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int mg = 0; mg < 4; ++mg) {
            float4 s = s_acc[mg][0][lane];
            #pragma unroll
            for (int w = 1; w < 4; ++w) {
                float4 v = s_acc[mg][w][lane];
                s.x += v.x; s.y += v.y; s.z += v.z; s.w += v.w;
            }
            int m0 = m_base + mg * 8 + col0;
            int m1 = m_base + mg * 8 + col1;
            if (m0 < M) { Y[(size_t)m0*N + r0] = s.x; Y[(size_t)m0*N + r1] = s.z; }
            if (m1 < M) { Y[(size_t)m1*N + r0] = s.y; Y[(size_t)m1*N + r1] = s.w; }
        }
    }
}


extern "C" __global__ __launch_bounds__(128) void gemm_q8_0_batch_mma(
    const uint4* __restrict__ W_qs,
    const uint16_t* __restrict__ W_d,
    const BlockQ8_1* __restrict__ X,
    float* __restrict__ Y,
    int N, int K, int M
) {
    const int nb = K >> 5;
    const int m_base = blockIdx.x * 32;
    const int tile   = blockIdx.y;
    if ((tile << 4) >= N || m_base >= M) return;
    const int wid  = threadIdx.x >> 5;
    const int lane = threadIdx.x & 31;
    const int gid  = lane >> 2;
    const int t    = lane & 3;
    const int col0 = t * 2, col1 = col0 + 1;

    float a0[4] = {0,0,0,0}, a1[4] = {0,0,0,0}, a2[4] = {0,0,0,0}, a3[4] = {0,0,0,0};
    for (int b = wid; b < nb; b += 4) {
        size_t t_b = (size_t)tile * nb + b;
        uint4 wq = __ldg(&W_qs[t_b * 32 + lane]);
        float dw0 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid]));
        float dw1 = fp16_to_f32(__ldg(&W_d[t_b * 16 + gid + 8]));
        #pragma unroll
        for (int mg = 0; mg < 4; ++mg) {
            int mr = m_base + mg * 8 + gid;
            uint32_t b0 = 0, b1 = 0;
            float xd = 0.0f;
            if (mr < M) {
                const BlockQ8_1* xb = &X[(size_t)mr * nb + b];
                b0 = (uint32_t)__ldg(&xb->qs[t]);
                b1 = (uint32_t)__ldg(&xb->qs[t + 4]);
                xd = __ldg(&xb->d);
            }
            int d0, d1, d2, d3;
            mma_m16n8k32_s8(d0, d1, d2, d3, wq.x, wq.y, wq.z, wq.w, b0, b1);
            float xd0 = __shfl_sync(0xffffffffu, xd, col0 * 4);
            float xd1 = __shfl_sync(0xffffffffu, xd, col1 * 4);
            a0[mg] += dw0 * xd0 * (float)d0;
            a1[mg] += dw0 * xd1 * (float)d1;
            a2[mg] += dw1 * xd0 * (float)d2;
            a3[mg] += dw1 * xd1 * (float)d3;
        }
    }
    __shared__ float4 s_acc[4][4][32];
    #pragma unroll
    for (int mg = 0; mg < 4; ++mg) {
        s_acc[mg][wid][lane] = make_float4(a0[mg], a1[mg], a2[mg], a3[mg]);
    }
    __syncthreads();
    if (wid == 0) {
        int r0 = tile * 16 + gid, r1 = r0 + 8;
        #pragma unroll
        for (int mg = 0; mg < 4; ++mg) {
            float4 s = s_acc[mg][0][lane];
            #pragma unroll
            for (int w = 1; w < 4; ++w) {
                float4 v = s_acc[mg][w][lane];
                s.x += v.x; s.y += v.y; s.z += v.z; s.w += v.w;
            }
            int m0 = m_base + mg * 8 + col0;
            int m1 = m_base + mg * 8 + col1;
            if (m0 < M) { Y[(size_t)m0*N + r0] = s.x; Y[(size_t)m0*N + r1] = s.z; }
            if (m1 < M) { Y[(size_t)m1*N + r0] = s.y; Y[(size_t)m1*N + r1] = s.w; }
        }
    }
}

extern "C" __global__ __launch_bounds__(128) void gemm_q8_0_m8_subset_2t(
    const uint8_t* __restrict__ W,
    const BlockQ8_1* __restrict__ X,
    const int* __restrict__ active_ids,
    float* __restrict__ Y,
    int V_sub, int K, int M
) {
    const int nb = K >> 5;
    const size_t row_bytes = (size_t)nb * 34;
    const int wid = threadIdx.x >> 5;
    const int nwarps = blockDim.x >> 5;
    const int lane = threadIdx.x & 31;
    const int out_idx = blockIdx.x * nwarps + wid;
    if (out_idx >= V_sub) return;
    const int row = active_ids[out_idx];

    const int b_rel = lane >> 1;
    const int h16   = lane & 1;
    const uint8_t* wrow = W + (size_t)row * row_bytes;
    float acc[8] = {0,0,0,0,0,0,0,0};

    for (int b0 = 0; b0 < nb; b0 += 16) {
        int b = b0 + b_rel;
        if (b >= nb) break;
        uint2 xq[8][2];
        float xd[8];
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            if (m < M) {
                const BlockQ8_1* xb = &X[(size_t)m * nb + b];
                xd[m] = __ldg(&xb->d);
                const uint2* qp = (const uint2*)xb->qs + h16 * 2;
                xq[m][0] = __ldg(qp + 0); xq[m][1] = __ldg(qp + 1);
            } else { xd[m] = 0.0f; xq[m][0]=make_uint2(0,0); xq[m][1]=make_uint2(0,0); }
        }
        const uint8_t* bp = wrow + (size_t)b * 34;
        float dw = fp16_to_f32(rd_u16_unaligned(bp));
        const uint8_t* qs = bp + 2 + h16 * 16;
        uint32_t sh = (uint32_t)(((uint64_t)qs & 3u) * 8u);
        const uint32_t* ap = (const uint32_t*)((uint64_t)qs & ~(uint64_t)3u);
        uint32_t u0=__ldg(ap+0), u1=__ldg(ap+1), u2=__ldg(ap+2), u3=__ldg(ap+3);
        uint32_t u4 = sh ? __ldg(ap + 4) : 0u;
        int w0=(int)__funnelshift_r(u0,u1,sh), w1=(int)__funnelshift_r(u1,u2,sh);
        int w2=(int)__funnelshift_r(u2,u3,sh), w3=(int)__funnelshift_r(u3,u4,sh);
        #pragma unroll
        for (int m = 0; m < 8; ++m) {
            int s = 0;
            s = dp4a_s32(w0, (int)xq[m][0].x, s);
            s = dp4a_s32(w1, (int)xq[m][0].y, s);
            s = dp4a_s32(w2, (int)xq[m][1].x, s);
            s = dp4a_s32(w3, (int)xq[m][1].y, s);
            acc[m] += dw * xd[m] * (float)s;
        }
    }
    #pragma unroll
    for (int m = 0; m < 8; ++m) {
        float v = warp_sum(acc[m]);
        if (lane == 0 && m < M) Y[(size_t)m * V_sub + out_idx] = v;
    }
}

extern "C" __global__ void argmax_f32_stage1_mapped(
    const float* __restrict__ logits,
    const int* __restrict__ active_ids,
    float* __restrict__ part_val,
    int* __restrict__ part_idx,
    int V_sub, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int tid = threadIdx.x;
    int bid = blockIdx.x;
    const float* row = logits + (size_t)m * V_sub;
    float best_v = -1e30f;
    int best_i = 0;
    for (int i = bid * blockDim.x + tid; i < V_sub; i += gridDim.x * blockDim.x) {
        float v = row[i];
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
        if (lane == 0) {
            part_val[(size_t)m * gridDim.x + bid] = bv;
            part_idx[(size_t)m * gridDim.x + bid] = active_ids[bi];
        }
    }
}

extern "C" __global__ void lora_b_add_routed_f16(
    const float* __restrict__ tmp,
    const uint16_t* __restrict__ B,
    float* __restrict__ Y,
    const int* __restrict__ tok_lang,
    int target_lang,
    int N,
    int R,
    int M,
    float scale
) {
    int n = blockIdx.x * blockDim.x + threadIdx.x;
    int m = blockIdx.y;
    if (n >= N || m >= M) return;
    if (tok_lang && tok_lang[m] != target_lang) return;
    const float* tr = tmp + (size_t)m * R;
    const uint16_t* br = B + (size_t)n * R;
    float acc = 0.0f;
    for (int r = 0; r < R; ++r) {
        acc += tr[r] * fp16_to_f32(br[r]);
    }
    Y[(size_t)m * N + n] += scale * acc;
}
