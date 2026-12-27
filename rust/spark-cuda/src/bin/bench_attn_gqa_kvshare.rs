use std::ffi::c_void;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::model::{KV_DIM, N_HEADS, N_LAYERS, QKV_DIM, SLIDING_WINDOW};
use spark_cuda::KERNELS_CU;

const ATTN_OPT_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef unsigned int uint32_t;
typedef unsigned long long uint64_t;

struct __align__(8) BlockQ8_1 { float d; float s; int qs[8]; };

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ void fp16x2_to_f32x2(uint32_t h2, float& a, float& b) {
    a = fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
    b = fp16_to_f32((uint16_t)(h2 >> 16));
}
__device__ __forceinline__ float fast_exp2f(float x) {
    float r; asm("ex2.approx.f32 %0, %1;" : "=f"(r) : "f"(x)); return r;
}
__device__ __forceinline__ float warp_sum(float v) {
    #pragma unroll
    for (int off = 16; off > 0; off >>= 1) v += __shfl_down_sync(0xffffffffu, v, off);
    return v;
}
__device__ __forceinline__ void quant_store_q8_1(float vo[8], float inv_l, BlockQ8_1* dst, int lane) {
    #pragma unroll
    for (int i = 0; i < 8; ++i) vo[i] *= inv_l;
    float amax = 0.0f;
    #pragma unroll
    for (int i = 0; i < 8; ++i) amax = fmaxf(amax, fabsf(vo[i]));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 1));
    amax = fmaxf(amax, __shfl_xor_sync(0xffffffffu, amax, 2));
    float d = amax * (1.0f / 127.0f), id = (amax > 0.0f) ? (127.0f / amax) : 0.0f;
    int q[8]; int qs_sum = 0;
    #pragma unroll
    for (int i = 0; i < 8; ++i) {
        int qi = __float2int_rn(vo[i] * id); if (qi > 127) qi = 127; if (qi < -127) qi = -127;
        q[i] = qi; qs_sum += qi;
    }
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 1);
    qs_sum += __shfl_xor_sync(0xffffffffu, qs_sum, 2);
    int p0 = ((uint8_t)(int8_t)q[0]) | (((uint8_t)(int8_t)q[1])<<8) | (((uint8_t)(int8_t)q[2])<<16) | (((uint8_t)(int8_t)q[3])<<24);
    int p1 = ((uint8_t)(int8_t)q[4]) | (((uint8_t)(int8_t)q[5])<<8) | (((uint8_t)(int8_t)q[6])<<16) | (((uint8_t)(int8_t)q[7])<<24);
    int sub = lane & 3;
    dst->qs[sub * 2 + 0] = p0; dst->qs[sub * 2 + 1] = p1;
    if (sub == 0) { dst->d = d; dst->s = d * (float)qs_sum; }
}

template<int NW>
__device__ __forceinline__ void attn_smem_u4_impl(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate, BlockQ8_1* __restrict__ out_q8, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, m = blockIdx.y; if (m >= M) return;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31, kvh = qh >> 2;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2,q1=qa.y*scale_log2,q2=qa.z*scale_log2,q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2,q5=qb.y*scale_log2,q6=qb.z*scale_log2,q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    int p = start_p + wid;
    for (; p + 3 * NW < end_p; p += 4 * NW) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        int s1 = is_sliding ? ((p + NW) & (cap - 1)) : (p + NW);
        int s2 = is_sliding ? ((p + 2*NW) & (cap - 1)) : (p + 2*NW);
        int s3 = is_sliding ? ((p + 3*NW) & (cap - 1)) : (p + 3*NW);
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 k1 = __ldg((const uint4*)(Kc + (size_t)s1 * 1024 + kvh_off));
        uint4 k2 = __ldg((const uint4*)(Kc + (size_t)s2 * 1024 + kvh_off));
        uint4 k3 = __ldg((const uint4*)(Kc + (size_t)s3 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        fp16x2_to_f32x2(k0.x,x0,x1); fp16x2_to_f32x2(k0.y,x2,x3); fp16x2_to_f32x2(k0.z,x4,x5); fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        fp16x2_to_f32x2(k1.x,x0,x1); fp16x2_to_f32x2(k1.y,x2,x3); fp16x2_to_f32x2(k1.z,x4,x5); fp16x2_to_f32x2(k1.w,x6,x7);
        float d1 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        fp16x2_to_f32x2(k2.x,x0,x1); fp16x2_to_f32x2(k2.y,x2,x3); fp16x2_to_f32x2(k2.z,x4,x5); fp16x2_to_f32x2(k2.w,x6,x7);
        float d2 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        fp16x2_to_f32x2(k3.x,x0,x1); fp16x2_to_f32x2(k3.y,x2,x3); fp16x2_to_f32x2(k3.z,x4,x5); fp16x2_to_f32x2(k3.w,x6,x7);
        float d3 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, fmaxf(fmaxf(d0,d1), fmaxf(d2,d3)));
        float al = fast_exp2f(m_run - mn);
        float w0 = fast_exp2f(d0 - mn), w1 = fast_exp2f(d1 - mn), w2 = fast_exp2f(d2 - mn), w3 = fast_exp2f(d3 - mn);
        l_run = fmaf(l_run, al, (w0 + w1) + (w2 + w3));
        a0*=al;a1*=al;a2*=al;a3*=al;a4*=al;a5*=al;a6*=al;a7*=al;
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        uint4 v1 = __ldg((const uint4*)(Vc + (size_t)s1 * 1024 + kvh_off));
        uint4 v2 = __ldg((const uint4*)(Vc + (size_t)s2 * 1024 + kvh_off));
        uint4 v3 = __ldg((const uint4*)(Vc + (size_t)s3 * 1024 + kvh_off));
        fp16x2_to_f32x2(v0.x,x0,x1); fp16x2_to_f32x2(v0.y,x2,x3); fp16x2_to_f32x2(v0.z,x4,x5); fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(w0,x0,a0);a1=fmaf(w0,x1,a1);a2=fmaf(w0,x2,a2);a3=fmaf(w0,x3,a3);a4=fmaf(w0,x4,a4);a5=fmaf(w0,x5,a5);a6=fmaf(w0,x6,a6);a7=fmaf(w0,x7,a7);
        fp16x2_to_f32x2(v1.x,x0,x1); fp16x2_to_f32x2(v1.y,x2,x3); fp16x2_to_f32x2(v1.z,x4,x5); fp16x2_to_f32x2(v1.w,x6,x7);
        a0=fmaf(w1,x0,a0);a1=fmaf(w1,x1,a1);a2=fmaf(w1,x2,a2);a3=fmaf(w1,x3,a3);a4=fmaf(w1,x4,a4);a5=fmaf(w1,x5,a5);a6=fmaf(w1,x6,a6);a7=fmaf(w1,x7,a7);
        fp16x2_to_f32x2(v2.x,x0,x1); fp16x2_to_f32x2(v2.y,x2,x3); fp16x2_to_f32x2(v2.z,x4,x5); fp16x2_to_f32x2(v2.w,x6,x7);
        a0=fmaf(w2,x0,a0);a1=fmaf(w2,x1,a1);a2=fmaf(w2,x2,a2);a3=fmaf(w2,x3,a3);a4=fmaf(w2,x4,a4);a5=fmaf(w2,x5,a5);a6=fmaf(w2,x6,a6);a7=fmaf(w2,x7,a7);
        fp16x2_to_f32x2(v3.x,x0,x1); fp16x2_to_f32x2(v3.y,x2,x3); fp16x2_to_f32x2(v3.z,x4,x5); fp16x2_to_f32x2(v3.w,x6,x7);
        a0=fmaf(w3,x0,a0);a1=fmaf(w3,x1,a1);a2=fmaf(w3,x2,a2);a3=fmaf(w3,x3,a3);a4=fmaf(w3,x4,a4);a5=fmaf(w3,x5,a5);a6=fmaf(w3,x6,a6);a7=fmaf(w3,x7,a7);
        m_run = mn;
    }
    for (; p < end_p; p += NW) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        fp16x2_to_f32x2(k0.x,x0,x1); fp16x2_to_f32x2(k0.y,x2,x3); fp16x2_to_f32x2(k0.z,x4,x5); fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, d0), al = fast_exp2f(m_run - mn), w0 = fast_exp2f(d0 - mn);
        l_run = fmaf(l_run, al, w0);
        fp16x2_to_f32x2(v0.x,x0,x1); fp16x2_to_f32x2(v0.y,x2,x3); fp16x2_to_f32x2(v0.z,x4,x5); fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(a0,al,w0*x0);a1=fmaf(a1,al,w0*x1);a2=fmaf(a2,al,w0*x2);a3=fmaf(a3,al,w0*x3);
        a4=fmaf(a4,al,w0*x4);a5=fmaf(a5,al,w0*x5);a6=fmaf(a6,al,w0*x6);a7=fmaf(a7,al,w0*x7);
        m_run = mn;
    }
    __shared__ float sm_m[NW]; __shared__ float sm_l[NW]; __shared__ float4 sm_a[NW][64];
    if (lane == 0) { sm_m[wid] = m_run; sm_l[wid] = l_run; }
    sm_a[wid][lane*2+0] = make_float4(a0,a1,a2,a3); sm_a[wid][lane*2+1] = make_float4(a4,a5,a6,a7);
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
                float w = fast_exp2f(sm_m[s] - mm); lt = fmaf(w, ls, lt);
                float4 p0 = sm_a[s][lane*2+0], p1 = sm_a[s][lane*2+1];
                c0=fmaf(w,p0.x,c0); c1=fmaf(w,p0.y,c1); c2=fmaf(w,p0.z,c2); c3=fmaf(w,p0.w,c3);
                c4=fmaf(w,p1.x,c4); c5=fmaf(w,p1.y,c5); c6=fmaf(w,p1.z,c6); c7=fmaf(w,p1.w,c7);
            }
        }
        float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(lt, 1e-30f);
        float vo[8] = { c0,c1,c2,c3,c4,c5,c6,c7 };
        quant_store_q8_1(vo, inv_l, &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)], lane);
    }
}
extern "C" __global__ __launch_bounds__(256) void attn_smem_8w_u4(const float* q, const uint16_t* k, const uint16_t* v, const float* g, BlockQ8_1* o, const int* p, int M, int cap, int sl, int win) { attn_smem_u4_impl<8>(q,k,v,g,o,p,M,cap,sl,win); }
extern "C" __global__ __launch_bounds__(512) void attn_smem_16w_u4(const float* q, const uint16_t* k, const uint16_t* v, const float* g, BlockQ8_1* o, const int* p, int M, int cap, int sl, int win) { attn_smem_u4_impl<16>(q,k,v,g,o,p,M,cap,sl,win); }

// No-SMEM Split-K M=1/M=8 with u4 in-flight loads! (grid=(16, S, M), block=32)
// Pure L1/L2 caching + 4-token deferred rescale + 64-128+ CTAs!
extern "C" __global__ __launch_bounds__(32) void attn_splitk_s16_u4(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    float* __restrict__ part_acc, float* __restrict__ part_m, float* __restrict__ part_l,
    const int* __restrict__ pos_ptr, int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, sp = blockIdx.y, m = blockIdx.z, lane = threadIdx.x;
    if (m >= M) return;
    const int kvh = qh >> 2, pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const int total = end_p - start_p;
    const int chunk = (total + 15) >> 4;
    const int p0 = start_p + sp * chunk, p1 = min(end_p, p0 + chunk);
    const size_t ml_idx = ((size_t)m * 16 + qh) * 16 + sp;
    if (p0 >= p1) { if (lane == 0) { part_m[ml_idx] = -1e30f; part_l[ml_idx] = 0.0f; } return; }
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2,q1=qa.y*scale_log2,q2=qa.z*scale_log2,q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2,q5=qb.y*scale_log2,q6=qb.z*scale_log2,q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    int p = p0;
    for (; p + 3 < p1; p += 4) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        int s1 = is_sliding ? ((p + 1) & (cap - 1)) : (p + 1);
        int s2 = is_sliding ? ((p + 2) & (cap - 1)) : (p + 2);
        int s3 = is_sliding ? ((p + 3) & (cap - 1)) : (p + 3);
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 k1 = __ldg((const uint4*)(Kc + (size_t)s1 * 1024 + kvh_off));
        uint4 k2 = __ldg((const uint4*)(Kc + (size_t)s2 * 1024 + kvh_off));
        uint4 k3 = __ldg((const uint4*)(Kc + (size_t)s3 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        fp16x2_to_f32x2(k0.x,x0,x1); fp16x2_to_f32x2(k0.y,x2,x3); fp16x2_to_f32x2(k0.z,x4,x5); fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        fp16x2_to_f32x2(k1.x,x0,x1); fp16x2_to_f32x2(k1.y,x2,x3); fp16x2_to_f32x2(k1.z,x4,x5); fp16x2_to_f32x2(k1.w,x6,x7);
        float d1 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        fp16x2_to_f32x2(k2.x,x0,x1); fp16x2_to_f32x2(k2.y,x2,x3); fp16x2_to_f32x2(k2.z,x4,x5); fp16x2_to_f32x2(k2.w,x6,x7);
        float d2 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        fp16x2_to_f32x2(k3.x,x0,x1); fp16x2_to_f32x2(k3.y,x2,x3); fp16x2_to_f32x2(k3.z,x4,x5); fp16x2_to_f32x2(k3.w,x6,x7);
        float d3 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, fmaxf(fmaxf(d0,d1), fmaxf(d2,d3)));
        float al = fast_exp2f(m_run - mn);
        float w0 = fast_exp2f(d0 - mn), w1 = fast_exp2f(d1 - mn), w2 = fast_exp2f(d2 - mn), w3 = fast_exp2f(d3 - mn);
        l_run = fmaf(l_run, al, (w0 + w1) + (w2 + w3));
        a0*=al;a1*=al;a2*=al;a3*=al;a4*=al;a5*=al;a6*=al;a7*=al;
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        uint4 v1 = __ldg((const uint4*)(Vc + (size_t)s1 * 1024 + kvh_off));
        uint4 v2 = __ldg((const uint4*)(Vc + (size_t)s2 * 1024 + kvh_off));
        uint4 v3 = __ldg((const uint4*)(Vc + (size_t)s3 * 1024 + kvh_off));
        fp16x2_to_f32x2(v0.x,x0,x1); fp16x2_to_f32x2(v0.y,x2,x3); fp16x2_to_f32x2(v0.z,x4,x5); fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(w0,x0,a0);a1=fmaf(w0,x1,a1);a2=fmaf(w0,x2,a2);a3=fmaf(w0,x3,a3);a4=fmaf(w0,x4,a4);a5=fmaf(w0,x5,a5);a6=fmaf(w0,x6,a6);a7=fmaf(w0,x7,a7);
        fp16x2_to_f32x2(v1.x,x0,x1); fp16x2_to_f32x2(v1.y,x2,x3); fp16x2_to_f32x2(v1.z,x4,x5); fp16x2_to_f32x2(v1.w,x6,x7);
        a0=fmaf(w1,x0,a0);a1=fmaf(w1,x1,a1);a2=fmaf(w1,x2,a2);a3=fmaf(w1,x3,a3);a4=fmaf(w1,x4,a4);a5=fmaf(w1,x5,a5);a6=fmaf(w1,x6,a6);a7=fmaf(w1,x7,a7);
        fp16x2_to_f32x2(v2.x,x0,x1); fp16x2_to_f32x2(v2.y,x2,x3); fp16x2_to_f32x2(v2.z,x4,x5); fp16x2_to_f32x2(v2.w,x6,x7);
        a0=fmaf(w2,x0,a0);a1=fmaf(w2,x1,a1);a2=fmaf(w2,x2,a2);a3=fmaf(w2,x3,a3);a4=fmaf(w2,x4,a4);a5=fmaf(w2,x5,a5);a6=fmaf(w2,x6,a6);a7=fmaf(w2,x7,a7);
        fp16x2_to_f32x2(v3.x,x0,x1); fp16x2_to_f32x2(v3.y,x2,x3); fp16x2_to_f32x2(v3.z,x4,x5); fp16x2_to_f32x2(v3.w,x6,x7);
        a0=fmaf(w3,x0,a0);a1=fmaf(w3,x1,a1);a2=fmaf(w3,x2,a2);a3=fmaf(w3,x3,a3);a4=fmaf(w3,x4,a4);a5=fmaf(w3,x5,a5);a6=fmaf(w3,x6,a6);a7=fmaf(w3,x7,a7);
        m_run = mn;
    }
    for (; p < p1; ++p) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        uint4 k0 = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 v0 = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        fp16x2_to_f32x2(k0.x,x0,x1); fp16x2_to_f32x2(k0.y,x2,x3); fp16x2_to_f32x2(k0.z,x4,x5); fp16x2_to_f32x2(k0.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float mn = fmaxf(m_run, d0), al = fast_exp2f(m_run - mn), w0 = fast_exp2f(d0 - mn);
        l_run = fmaf(l_run, al, w0);
        fp16x2_to_f32x2(v0.x,x0,x1); fp16x2_to_f32x2(v0.y,x2,x3); fp16x2_to_f32x2(v0.z,x4,x5); fp16x2_to_f32x2(v0.w,x6,x7);
        a0=fmaf(a0,al,w0*x0);a1=fmaf(a1,al,w0*x1);a2=fmaf(a2,al,w0*x2);a3=fmaf(a3,al,w0*x3);
        a4=fmaf(a4,al,w0*x4);a5=fmaf(a5,al,w0*x5);a6=fmaf(a6,al,w0*x6);a7=fmaf(a7,al,w0*x7);
        m_run = mn;
    }
    float4* ap = (float4*)(part_acc + ml_idx * 256 + lane * 8);
    ap[0] = make_float4(a0,a1,a2,a3); ap[1] = make_float4(a4,a5,a6,a7);
    if (lane == 0) { part_m[ml_idx] = m_run; part_l[ml_idx] = l_run; }
}

// -----------------------------------------------------------------------
// KV-Shared FlashDecoding M=1 (4 warps = 4 Q heads share 1 KV head!)
// Tile=8 tokens loaded cooperatively into 8 KiB SMEM, deferred rescale/8!
// grid = (4, N_SPLITS), block = 128
// -----------------------------------------------------------------------
template<int N_SPLITS>
__device__ __forceinline__ void attn_kvshare_m1_part_impl(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    float* __restrict__ part_acc, float* __restrict__ part_m, float* __restrict__ part_l,
    const int* __restrict__ pos_ptr, int cap, int is_sliding, int window
) {
    const int kvh = blockIdx.x, sp = blockIdx.y;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int qh = kvh * 4 + wid;
    const int pos_q = *pos_ptr;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const int total = end_p - start_p;
    const int tiles_tot = (total + 7) >> 3;
    const int tiles_per_sp = (tiles_tot + N_SPLITS - 1) / N_SPLITS;
    const int t0 = sp * tiles_per_sp;
    const int t1 = min(tiles_tot, t0 + tiles_per_sp);
    const size_t ml_idx = (size_t)qh * N_SPLITS + sp;
    if (t0 >= t1) {
        if (lane == 0) { part_m[ml_idx] = -1e30f; part_l[ml_idx] = 0.0f; }
        return;
    }

    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2,q1=qa.y*scale_log2,q2=qa.z*scale_log2,q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2,q5=qb.y*scale_log2,q6=qb.z*scale_log2,q7=qb.w*scale_log2;

    __shared__ uint4 smK[8][32];
    __shared__ uint4 smV[8][32];
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0;
    float m_run = -1e30f, l_run = 0.0f;
    const int kvh_u4 = (kvh * 256) >> 3; // 32 uint4s per head

    for (int ti = t0; ti < t1; ++ti) {
        int pb = start_p + (ti << 3);
        // 128 threads load 8*32 = 256 uint4s -> 2 uint4s per thread!
        #pragma unroll
        for (int s = 0; s < 2; ++s) {
            int idx = tid + s * 128;
            int tk = idx >> 5, c = idx & 31;
            int p = pb + tk;
            if (p < end_p) {
                int slot = is_sliding ? (p & (cap - 1)) : p;
                smK[tk][c] = __ldg((const uint4*)(Kc + (size_t)slot * 1024) + kvh_u4 + c);
                smV[tk][c] = __ldg((const uint4*)(Vc + (size_t)slot * 1024) + kvh_u4 + c);
            }
        }
        __syncthreads();
        int n_tok = min(8, end_p - pb);
        float sc[8];
        float m_tile = -1e30f;
        #pragma unroll
        for (int tk = 0; tk < 8; ++tk) {
            if (tk < n_tok) {
                uint4 kv = smK[tk][lane];
                float k0,k1,k2,k3,k4,k5,k6,k7;
                fp16x2_to_f32x2(kv.x,k0,k1); fp16x2_to_f32x2(kv.y,k2,k3);
                fp16x2_to_f32x2(kv.z,k4,k5); fp16x2_to_f32x2(kv.w,k6,k7);
                float d = fmaf(q0,k0,fmaf(q1,k1,fmaf(q2,k2,fmaf(q3,k3,fmaf(q4,k4,fmaf(q5,k5,fmaf(q6,k6,q7*k7)))))));
                d = __shfl_sync(0xffffffffu, warp_sum(d), 0);
                sc[tk] = d;
                m_tile = fmaxf(m_tile, d);
            } else {
                sc[tk] = -1e30f;
            }
        }
        float m_new = fmaxf(m_run, m_tile);
        float alpha = fast_exp2f(m_run - m_new);
        l_run *= alpha;
        a0 *= alpha; a1 *= alpha; a2 *= alpha; a3 *= alpha;
        a4 *= alpha; a5 *= alpha; a6 *= alpha; a7 *= alpha;
        #pragma unroll
        for (int tk = 0; tk < 8; ++tk) {
            if (tk < n_tok) {
                float w = fast_exp2f(sc[tk] - m_new);
                l_run += w;
                uint4 vv = smV[tk][lane];
                float v0,v1,v2,v3,v4,v5,v6,v7;
                fp16x2_to_f32x2(vv.x,v0,v1); fp16x2_to_f32x2(vv.y,v2,v3);
                fp16x2_to_f32x2(vv.z,v4,v5); fp16x2_to_f32x2(vv.w,v6,v7);
                a0=fmaf(w,v0,a0); a1=fmaf(w,v1,a1); a2=fmaf(w,v2,a2); a3=fmaf(w,v3,a3);
                a4=fmaf(w,v4,a4); a5=fmaf(w,v5,a5); a6=fmaf(w,v6,a6); a7=fmaf(w,v7,a7);
            }
        }
        m_run = m_new;
        __syncthreads();
    }
    float4* ap = (float4*)(part_acc + ml_idx * 256 + lane * 8);
    ap[0] = make_float4(a0,a1,a2,a3); ap[1] = make_float4(a4,a5,a6,a7);
    if (lane == 0) { part_m[ml_idx] = m_run; part_l[ml_idx] = l_run; }
}

extern "C" __global__ __launch_bounds__(128) void attn_kv1_s8(const float* q, const uint16_t* k, const uint16_t* v, float* pa, float* pm, float* pl, const int* p, int cap, int sl, int win) { attn_kvshare_m1_part_impl<8>(q,k,v,pa,pm,pl,p,cap,sl,win); }
extern "C" __global__ __launch_bounds__(128) void attn_kv1_s16(const float* q, const uint16_t* k, const uint16_t* v, float* pa, float* pm, float* pl, const int* p, int cap, int sl, int win) { attn_kvshare_m1_part_impl<16>(q,k,v,pa,pm,pl,p,cap,sl,win); }

// -----------------------------------------------------------------------
// KV-Shared FlashDecoding M=8 (4 Q heads x 8 queries = 32x KV reuse!!)
// grid = (4, N_SPLITS), block = 256 (8 warps = 4 Q heads x 2 m-halves)
// Tile=8 tokens loaded once per 32 query-heads! 8 KiB SMEM!
// Also works cleanly for M=2..8 (masked by m < M).
// -----------------------------------------------------------------------
template<int N_SPLITS>
__device__ __forceinline__ void attn_kvshare_m8_part_impl(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    float* __restrict__ part_acc, float* __restrict__ part_m, float* __restrict__ part_l,
    const int* __restrict__ pos_ptr, int M, int cap, int is_sliding, int window
) {
    const int kvh = blockIdx.x, sp = blockIdx.y;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int qh = kvh * 4 + (wid >> 1);
    const int m0 = (wid & 1) * 4;
    const int pos_base = *pos_ptr;
    const int min_start = is_sliding ? max(0, pos_base - window + 1) : 0;
    const int max_end = pos_base + M;
    const int total = max_end - min_start;
    const int tiles_tot = (total + 7) >> 3;
    const int tiles_per_sp = (tiles_tot + N_SPLITS - 1) / N_SPLITS;
    const int t0 = sp * tiles_per_sp;
    const int t1 = min(tiles_tot, t0 + tiles_per_sp);
    if (t0 >= t1) {
        if (lane == 0) {
            #pragma unroll
            for (int ml = 0; ml < 4; ++ml) {
                int m = m0 + ml;
                if (m < M) {
                    size_t idx = ((size_t)m * 16 + qh) * N_SPLITS + sp;
                    part_m[idx] = -1e30f; part_l[idx] = 0.0f;
                }
            }
        }
        return;
    }

    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    float q[4][8];
    #pragma unroll
    for (int ml = 0; ml < 4; ++ml) {
        int m = min(m0 + ml, M - 1);
        const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
        float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
        q[ml][0]=qa.x*scale_log2; q[ml][1]=qa.y*scale_log2; q[ml][2]=qa.z*scale_log2; q[ml][3]=qa.w*scale_log2;
        q[ml][4]=qb.x*scale_log2; q[ml][5]=qb.y*scale_log2; q[ml][6]=qb.z*scale_log2; q[ml][7]=qb.w*scale_log2;
    }

    __shared__ uint4 smK[8][32];
    __shared__ uint4 smV[8][32];
    float acc[4][8];
    float m_run[4], l_run[4];
    #pragma unroll
    for (int ml = 0; ml < 4; ++ml) {
        m_run[ml] = -1e30f; l_run[ml] = 0.0f;
        #pragma unroll
        for (int i = 0; i < 8; ++i) acc[ml][i] = 0.0f;
    }
    const int kvh_u4 = (kvh * 256) >> 3;
    int st_m[4], en_m[4];
    #pragma unroll
    for (int ml = 0; ml < 4; ++ml) {
        int pq = pos_base + m0 + ml;
        st_m[ml] = is_sliding ? max(0, pq - window + 1) : 0;
        en_m[ml] = pq + 1;
    }

    for (int ti = t0; ti < t1; ++ti) {
        int pb = min_start + (ti << 3);
        int tk = tid >> 5, c = tid & 31;
        int p = pb + tk;
        if (p < max_end) {
            int slot = is_sliding ? (p & (cap - 1)) : p;
            smK[tk][c] = __ldg((const uint4*)(Kc + (size_t)slot * 1024) + kvh_u4 + c);
            smV[tk][c] = __ldg((const uint4*)(Vc + (size_t)slot * 1024) + kvh_u4 + c);
        }
        __syncthreads();
        float sc[4][8];
        #pragma unroll
        for (int tk_i = 0; tk_i < 8; ++tk_i) {
            int cur_p = pb + tk_i;
            if (cur_p < max_end) {
                uint4 kv = smK[tk_i][lane];
                float k0,k1,k2,k3,k4,k5,k6,k7;
                fp16x2_to_f32x2(kv.x,k0,k1); fp16x2_to_f32x2(kv.y,k2,k3);
                fp16x2_to_f32x2(kv.z,k4,k5); fp16x2_to_f32x2(kv.w,k6,k7);
                #pragma unroll
                for (int ml = 0; ml < 4; ++ml) {
                    float d = fmaf(q[ml][0],k0,fmaf(q[ml][1],k1,fmaf(q[ml][2],k2,fmaf(q[ml][3],k3,
                              fmaf(q[ml][4],k4,fmaf(q[ml][5],k5,fmaf(q[ml][6],k6,q[ml][7]*k7)))))));
                    d = __shfl_sync(0xffffffffu, warp_sum(d), 0);
                    sc[ml][tk_i] = (cur_p >= st_m[ml] && cur_p < en_m[ml]) ? d : -1e30f;
                }
            } else {
                #pragma unroll
                for (int ml = 0; ml < 4; ++ml) sc[ml][tk_i] = -1e30f;
            }
        }
        float m_new[4];
        #pragma unroll
        for (int ml = 0; ml < 4; ++ml) {
            float mt = -1e30f;
            #pragma unroll
            for (int tk_i = 0; tk_i < 8; ++tk_i) mt = fmaxf(mt, sc[ml][tk_i]);
            m_new[ml] = fmaxf(m_run[ml], mt);
            float alpha = (mt > -1e29f) ? fast_exp2f(m_run[ml] - m_new[ml]) : 1.0f;
            if (mt > -1e29f) {
                l_run[ml] *= alpha;
                #pragma unroll
                for (int i = 0; i < 8; ++i) acc[ml][i] *= alpha;
            } else {
                m_new[ml] = m_run[ml];
            }
        }
        #pragma unroll
        for (int tk_i = 0; tk_i < 8; ++tk_i) {
            if (pb + tk_i < max_end) {
                uint4 vv = smV[tk_i][lane];
                float v0,v1,v2,v3,v4,v5,v6,v7;
                fp16x2_to_f32x2(vv.x,v0,v1); fp16x2_to_f32x2(vv.y,v2,v3);
                fp16x2_to_f32x2(vv.z,v4,v5); fp16x2_to_f32x2(vv.w,v6,v7);
                #pragma unroll
                for (int ml = 0; ml < 4; ++ml) {
                    if (sc[ml][tk_i] > -1e29f) {
                        float w = fast_exp2f(sc[ml][tk_i] - m_new[ml]);
                        l_run[ml] += w;
                        acc[ml][0]=fmaf(w,v0,acc[ml][0]); acc[ml][1]=fmaf(w,v1,acc[ml][1]);
                        acc[ml][2]=fmaf(w,v2,acc[ml][2]); acc[ml][3]=fmaf(w,v3,acc[ml][3]);
                        acc[ml][4]=fmaf(w,v4,acc[ml][4]); acc[ml][5]=fmaf(w,v5,acc[ml][5]);
                        acc[ml][6]=fmaf(w,v6,acc[ml][6]); acc[ml][7]=fmaf(w,v7,acc[ml][7]);
                    }
                }
            }
        }
        #pragma unroll
        for (int ml = 0; ml < 4; ++ml) m_run[ml] = m_new[ml];
        __syncthreads();
    }
    #pragma unroll
    for (int ml = 0; ml < 4; ++ml) {
        int m = m0 + ml;
        if (m < M) {
            size_t idx = ((size_t)m * 16 + qh) * N_SPLITS + sp;
            float4* ap = (float4*)(part_acc + idx * 256 + lane * 8);
            ap[0] = make_float4(acc[ml][0],acc[ml][1],acc[ml][2],acc[ml][3]);
            ap[1] = make_float4(acc[ml][4],acc[ml][5],acc[ml][6],acc[ml][7]);
            if (lane == 0) { part_m[idx] = m_run[ml]; part_l[idx] = l_run[ml]; }
        }
    }
}

extern "C" __global__ __launch_bounds__(256) void attn_kv8_s8(const float* q, const uint16_t* k, const uint16_t* v, float* pa, float* pm, float* pl, const int* p, int M, int cap, int sl, int win) { attn_kvshare_m8_part_impl<8>(q,k,v,pa,pm,pl,p,M,cap,sl,win); }
extern "C" __global__ __launch_bounds__(256) void attn_kv8_s16(const float* q, const uint16_t* k, const uint16_t* v, float* pa, float* pm, float* pl, const int* p, int M, int cap, int sl, int win) { attn_kvshare_m8_part_impl<16>(q,k,v,pa,pm,pl,p,M,cap,sl,win); }

// -----------------------------------------------------------------------
// Direct No-Split SMEM KV-Shared M=8 (4 CTAs only? Test vs splitk 8 & 16!)
// And Fast Merge for N_SPLITS=8 and 16
// -----------------------------------------------------------------------
template<int N_SPLITS>
__device__ __forceinline__ void attn_kv_merge_impl(
    const float* __restrict__ part_acc, const float* __restrict__ part_m, const float* __restrict__ part_l,
    const float* __restrict__ gate, BlockQ8_1* __restrict__ out_q8, int M
) {
    const int qh = blockIdx.x, m = blockIdx.y, lane = threadIdx.x;
    if (m >= M) return;
    const size_t base = ((size_t)m * 16 + qh) * N_SPLITS;
    float m_max = -1e30f;
    #pragma unroll
    for (int s = 0; s < N_SPLITS; ++s) if (part_l[base + s] > 0.0f) m_max = fmaxf(m_max, part_m[base + s]);
    float l_tot = 0.0f, a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0;
    #pragma unroll
    for (int s = 0; s < N_SPLITS; ++s) {
        float ls = part_l[base + s];
        if (ls > 0.0f) {
            float w = fast_exp2f(part_m[base + s] - m_max);
            l_tot = fmaf(w, ls, l_tot);
            const float4* ap = (const float4*)(part_acc + (base + s) * 256 + lane * 8);
            float4 p0 = __ldg(&ap[0]), p1 = __ldg(&ap[1]);
            a0=fmaf(w,p0.x,a0); a1=fmaf(w,p0.y,a1); a2=fmaf(w,p0.z,a2); a3=fmaf(w,p0.w,a3);
            a4=fmaf(w,p1.x,a4); a5=fmaf(w,p1.y,a5); a6=fmaf(w,p1.z,a6); a7=fmaf(w,p1.w,a7);
        }
    }
    float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(l_tot, 1e-30f);
    float vo[8] = { a0,a1,a2,a3,a4,a5,a6,a7 };
    quant_store_q8_1(vo, inv_l, &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)], lane);
}
extern "C" __global__ __launch_bounds__(32) void attn_kv_merge_s8(const float* pa, const float* pm, const float* pl, const float* g, BlockQ8_1* o, int M) { attn_kv_merge_impl<8>(pa,pm,pl,g,o,M); }
extern "C" __global__ __launch_bounds__(32) void attn_kv_merge_s16(const float* pa, const float* pm, const float* pl, const float* g, BlockQ8_1* o, int M) { attn_kv_merge_impl<16>(pa,pm,pl,g,o,M); }

// Also test ZERO-PART_ACC direct FP32-SMEM 8-warp baseline with 2-token unroll!
extern "C" __global__ __launch_bounds__(256) void attn_smem_8w_u2(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate, BlockQ8_1* __restrict__ out_q8, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    const int qh = blockIdx.x, m = blockIdx.y; if (m >= M) return;
    const int wid = threadIdx.x >> 5, lane = threadIdx.x & 31, kvh = qh >> 2;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2,q1=qa.y*scale_log2,q2=qa.z*scale_log2,q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2,q5=qb.y*scale_log2,q6=qb.z*scale_log2,q7=qb.w*scale_log2;
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_off = kvh * 256 + lane * 8;
    int p = start_p + wid;
    for (; p + 8 < end_p; p += 16) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        int s1 = is_sliding ? ((p + 8) & (cap - 1)) : (p + 8);
        uint4 kA = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 kB = __ldg((const uint4*)(Kc + (size_t)s1 * 1024 + kvh_off));
        uint4 vA = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        uint4 vB = __ldg((const uint4*)(Vc + (size_t)s1 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        fp16x2_to_f32x2(kA.x,x0,x1); fp16x2_to_f32x2(kA.y,x2,x3); fp16x2_to_f32x2(kA.z,x4,x5); fp16x2_to_f32x2(kA.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        fp16x2_to_f32x2(kB.x,x0,x1); fp16x2_to_f32x2(kB.y,x2,x3); fp16x2_to_f32x2(kB.z,x4,x5); fp16x2_to_f32x2(kB.w,x6,x7);
        float d1 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float m_new = fmaxf(m_run, fmaxf(d0, d1));
        float al = fast_exp2f(m_run - m_new), w0 = fast_exp2f(d0 - m_new), w1 = fast_exp2f(d1 - m_new);
        l_run = fmaf(l_run, al, w0 + w1);
        float u0,u1,u2,u3,u4,u5,u6,u7;
        fp16x2_to_f32x2(vA.x,u0,u1); fp16x2_to_f32x2(vA.y,u2,u3); fp16x2_to_f32x2(vA.z,u4,u5); fp16x2_to_f32x2(vA.w,u6,u7);
        a0=fmaf(a0,al,w0*u0); a1=fmaf(a1,al,w0*u1); a2=fmaf(a2,al,w0*u2); a3=fmaf(a3,al,w0*u3);
        a4=fmaf(a4,al,w0*u4); a5=fmaf(a5,al,w0*u5); a6=fmaf(a6,al,w0*u6); a7=fmaf(a7,al,w0*u7);
        fp16x2_to_f32x2(vB.x,u0,u1); fp16x2_to_f32x2(vB.y,u2,u3); fp16x2_to_f32x2(vB.z,u4,u5); fp16x2_to_f32x2(vB.w,u6,u7);
        a0=fmaf(w1,u0,a0); a1=fmaf(w1,u1,a1); a2=fmaf(w1,u2,a2); a3=fmaf(w1,u3,a3);
        a4=fmaf(w1,u4,a4); a5=fmaf(w1,u5,a5); a6=fmaf(w1,u6,a6); a7=fmaf(w1,u7,a7);
        m_run = m_new;
    }
    for (; p < end_p; p += 8) {
        int s0 = is_sliding ? (p & (cap - 1)) : p;
        uint4 kA = __ldg((const uint4*)(Kc + (size_t)s0 * 1024 + kvh_off));
        uint4 vA = __ldg((const uint4*)(Vc + (size_t)s0 * 1024 + kvh_off));
        float x0,x1,x2,x3,x4,x5,x6,x7;
        fp16x2_to_f32x2(kA.x,x0,x1); fp16x2_to_f32x2(kA.y,x2,x3); fp16x2_to_f32x2(kA.z,x4,x5); fp16x2_to_f32x2(kA.w,x6,x7);
        float d0 = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,x0,fmaf(q1,x1,fmaf(q2,x2,fmaf(q3,x3,fmaf(q4,x4,fmaf(q5,x5,fmaf(q6,x6,q7*x7)))))))), 0);
        float m_new = fmaxf(m_run, d0);
        float al = fast_exp2f(m_run - m_new), w0 = fast_exp2f(d0 - m_new);
        l_run = fmaf(l_run, al, w0);
        float u0,u1,u2,u3,u4,u5,u6,u7;
        fp16x2_to_f32x2(vA.x,u0,u1); fp16x2_to_f32x2(vA.y,u2,u3); fp16x2_to_f32x2(vA.z,u4,u5); fp16x2_to_f32x2(vA.w,u6,u7);
        a0=fmaf(a0,al,w0*u0); a1=fmaf(a1,al,w0*u1); a2=fmaf(a2,al,w0*u2); a3=fmaf(a3,al,w0*u3);
        a4=fmaf(a4,al,w0*u4); a5=fmaf(a5,al,w0*u5); a6=fmaf(a6,al,w0*u6); a7=fmaf(a7,al,w0*u7);
        m_run = m_new;
    }
    __shared__ float sm_m[8]; __shared__ float sm_l[8]; __shared__ float4 sm_a[8][64];
    if (lane == 0) { sm_m[wid] = m_run; sm_l[wid] = l_run; }
    sm_a[wid][lane*2+0] = make_float4(a0,a1,a2,a3); sm_a[wid][lane*2+1] = make_float4(a4,a5,a6,a7);
    __syncthreads();
    if (wid == 0) {
        float mm = -1e30f;
        #pragma unroll
        for (int s = 0; s < 8; ++s) if (sm_l[s] > 0.0f) mm = fmaxf(mm, sm_m[s]);
        float lt = 0.0f, c0=0,c1=0,c2=0,c3=0,c4=0,c5=0,c6=0,c7=0;
        #pragma unroll
        for (int s = 0; s < 8; ++s) {
            float ls = sm_l[s];
            if (ls > 0.0f) {
                float w = fast_exp2f(sm_m[s] - mm); lt = fmaf(w, ls, lt);
                float4 p0 = sm_a[s][lane*2+0], p1 = sm_a[s][lane*2+1];
                c0=fmaf(w,p0.x,c0); c1=fmaf(w,p0.y,c1); c2=fmaf(w,p0.z,c2); c3=fmaf(w,p0.w,c3);
                c4=fmaf(w,p1.x,c4); c5=fmaf(w,p1.y,c5); c6=fmaf(w,p1.z,c6); c7=fmaf(w,p1.w,c7);
            }
        }
        float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(lt, 1e-30f);
        float vo[8] = { c0,c1,c2,c3,c4,c5,c6,c7 };
        quant_store_q8_1(vo, inv_l, &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)], lane);
    }
}

// Single-launch KV-shared M=8 using grid=(4 KV, 4 m_pairs) = 16 CTAs, block=256 (8 warps = 4 Q x 2 m)!
// No part_acc DRAM round-trip, 16x KV reuse!
extern "C" __global__ __launch_bounds__(256) void attn_kvshare_m8_1launch(
    const float* __restrict__ QKV, const uint16_t* __restrict__ Kc, const uint16_t* __restrict__ Vc,
    const float* __restrict__ gate, BlockQ8_1* __restrict__ out_q8, const int* __restrict__ pos_ptr,
    int M, int cap, int is_sliding, int window
) {
    // Test 2-way split per (qh, m) on M=8 using 4 warps/head? Wait: 16 CTAs = (4,4) is small.
    // Instead: grid=(4 KV, M) = 32 CTAs, block=256 (8 warps = 4 Q heads x 2 splits in SMEM)!
    // ZERO part_acc DRAM, 4x KV reuse, 1 launch, 32 CTAs (half GPU)!
    const int kvh = blockIdx.x, m = blockIdx.y; if (m >= M) return;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int q_loc = wid >> 1, sp = wid & 1, qh = kvh * 4 + q_loc;
    const int pos_q = *pos_ptr + m;
    const int start_p = is_sliding ? max(0, pos_q - window + 1) : 0;
    const int end_p = pos_q + 1;
    const float scale_log2 = 0.0625f * 1.4426950408889634f;
    const float4* qp = (const float4*)(QKV + (size_t)m * 6144 + qh * 256 + lane * 8);
    float4 qa = __ldg(&qp[0]), qb = __ldg(&qp[1]);
    float q0=qa.x*scale_log2,q1=qa.y*scale_log2,q2=qa.z*scale_log2,q3=qa.w*scale_log2;
    float q4=qb.x*scale_log2,q5=qb.y*scale_log2,q6=qb.z*scale_log2,q7=qb.w*scale_log2;
    __shared__ uint4 smK[8][32]; __shared__ uint4 smV[8][32];
    float a0=0,a1=0,a2=0,a3=0,a4=0,a5=0,a6=0,a7=0, m_run=-1e30f, l_run=0.0f;
    const int kvh_u4 = (kvh * 256) >> 3;
    for (int pb = start_p; pb < end_p; pb += 8) {
        int tk = tid >> 5, c = tid & 31, p = pb + tk;
        if (p < end_p) {
            int slot = is_sliding ? (p & (cap - 1)) : p;
            smK[tk][c] = __ldg((const uint4*)(Kc + (size_t)slot * 1024) + kvh_u4 + c);
            smV[tk][c] = __ldg((const uint4*)(Vc + (size_t)slot * 1024) + kvh_u4 + c);
        }
        __syncthreads();
        int n_tok = min(8, end_p - pb);
        float sc[4]; float mt = -1e30f;
        #pragma unroll
        for (int j = 0; j < 4; ++j) {
            int tk_i = sp * 4 + j;
            if (tk_i < n_tok) {
                uint4 kv = smK[tk_i][lane];
                float k0,k1,k2,k3,k4,k5,k6,k7;
                fp16x2_to_f32x2(kv.x,k0,k1); fp16x2_to_f32x2(kv.y,k2,k3); fp16x2_to_f32x2(kv.z,k4,k5); fp16x2_to_f32x2(kv.w,k6,k7);
                float d = __shfl_sync(0xffffffffu, warp_sum(fmaf(q0,k0,fmaf(q1,k1,fmaf(q2,k2,fmaf(q3,k3,fmaf(q4,k4,fmaf(q5,k5,fmaf(q6,k6,q7*k7)))))))), 0);
                sc[j] = d; mt = fmaxf(mt, d);
            } else sc[j] = -1e30f;
        }
        if (mt > -1e29f) {
            float mn = fmaxf(m_run, mt), al = fast_exp2f(m_run - mn);
            l_run *= al; a0*=al;a1*=al;a2*=al;a3*=al;a4*=al;a5*=al;a6*=al;a7*=al;
            #pragma unroll
            for (int j = 0; j < 4; ++j) {
                int tk_i = sp * 4 + j;
                if (tk_i < n_tok) {
                    float w = fast_exp2f(sc[j] - mn); l_run += w;
                    uint4 vv = smV[tk_i][lane]; float v0,v1,v2,v3,v4,v5,v6,v7;
                    fp16x2_to_f32x2(vv.x,v0,v1); fp16x2_to_f32x2(vv.y,v2,v3); fp16x2_to_f32x2(vv.z,v4,v5); fp16x2_to_f32x2(vv.w,v6,v7);
                    a0=fmaf(w,v0,a0); a1=fmaf(w,v1,a1); a2=fmaf(w,v2,a2); a3=fmaf(w,v3,a3);
                    a4=fmaf(w,v4,a4); a5=fmaf(w,v5,a5); a6=fmaf(w,v6,a6); a7=fmaf(w,v7,a7);
                }
            }
            m_run = mn;
        }
        __syncthreads();
    }
    // Reuse smK/smV? No, tiny separate buffer!
    __shared__ float sm_m[4][2]; __shared__ float sm_l[4][2]; __shared__ float4 sm_a[4][2][64];
    if (lane == 0) { sm_m[q_loc][sp] = m_run; sm_l[q_loc][sp] = l_run; }
    sm_a[q_loc][sp][lane*2+0] = make_float4(a0,a1,a2,a3); sm_a[q_loc][sp][lane*2+1] = make_float4(a4,a5,a6,a7);
    __syncthreads();
    if (sp == 0) {
        float l0 = sm_l[q_loc][0], l1 = sm_l[q_loc][1];
        float mm = fmaxf(l0 > 0 ? sm_m[q_loc][0] : -1e30f, l1 > 0 ? sm_m[q_loc][1] : -1e30f);
        float w0 = l0 > 0 ? fast_exp2f(sm_m[q_loc][0] - mm) : 0.0f;
        float w1 = l1 > 0 ? fast_exp2f(sm_m[q_loc][1] - mm) : 0.0f;
        float lt = w0 * l0 + w1 * l1;
        float4 p0a = sm_a[q_loc][0][lane*2+0], p0b = sm_a[q_loc][0][lane*2+1];
        float4 p1a = sm_a[q_loc][1][lane*2+0], p1b = sm_a[q_loc][1][lane*2+1];
        float inv_l = __ldg(&gate[(size_t)m * 16 + qh]) / fmaxf(lt, 1e-30f);
        float vo[8] = {
            w0*p0a.x+w1*p1a.x, w0*p0a.y+w1*p1a.y, w0*p0a.z+w1*p1a.z, w0*p0a.w+w1*p1a.w,
            w0*p0b.x+w1*p1b.x, w0*p0b.y+w1*p1b.y, w0*p0b.z+w1*p1b.z, w0*p0b.w+w1*p1b.w
        };
        quant_store_q8_1(vo, inv_l, &out_q8[(size_t)m * 128 + qh * 8 + (lane >> 2)], lane);
    }
}
"#;

fn half_bits(f: f32) -> u16 {
    let x = f.to_bits(); let s = ((x >> 16) & 0x8000) as u16;
    let e = ((x >> 23) & 0xff) as i32 - 127 + 15; let m = (x & 0x7fffff) >> 13;
    if e <= 0 { s } else if e >= 31 { s | 0x7c00 } else { s | ((e as u16) << 10) | (m as u16) }
}
fn read_u8(ctx: &CudaContext, ptr: u64, n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; n]; ctx.dtoh_sync(&mut b, ptr)?; Ok(b)
}
fn max_q81_diff(a: &[u8], b: &[u8]) -> (f32, i32) {
    let mut md = 0.0f32; let mut mq = 0i32;
    for (ca, cb) in a.chunks_exact(40).zip(b.chunks_exact(40)) {
        let da = f32::from_le_bytes(ca[0..4].try_into().unwrap());
        let db = f32::from_le_bytes(cb[0..4].try_into().unwrap());
        md = md.max((da - db).abs());
        for i in 8..40 { mq = mq.max(((ca[i] as i8 as i32) - (cb[i] as i8 as i32)).abs()); }
    }
    (md, mq)
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-attn-gqa-kvshare")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m_base = ctx.compile_module(KERNELS_CU, "kernels.cu", &arch)?;
    let f_sp_base = ctx.get_fn(m_base, "attn_gqa_splitk_part")?;
    let f_mg_base = ctx.get_fn(m_base, "attn_gqa_splitk_merge_q8_1")?;

    let m_opt = ctx.compile_module(ATTN_OPT_CU, "attn_opt.cu", &arch)?;
    let f_kv1_s8 = ctx.get_fn(m_opt, "attn_kv1_s8")?;
    let f_kv1_s16 = ctx.get_fn(m_opt, "attn_kv1_s16")?;
    let f_kv8_s8 = ctx.get_fn(m_opt, "attn_kv8_s8")?;
    let f_kv8_s16 = ctx.get_fn(m_opt, "attn_kv8_s16")?;
    let f_mg_s8 = ctx.get_fn(m_opt, "attn_kv_merge_s8")?;
    let f_mg_s16 = ctx.get_fn(m_opt, "attn_kv_merge_s16")?;
    let f_8w_u2 = ctx.get_fn(m_opt, "attn_smem_8w_u2")?;
    let f_8w_u4 = ctx.get_fn(m_opt, "attn_smem_8w_u4")?;
    let f_16w_u4 = ctx.get_fn(m_opt, "attn_smem_16w_u4")?;
    let f_s16_u4 = ctx.get_fn(m_opt, "attn_splitk_s16_u4")?;
    let f_kv8_1l = ctx.get_fn(m_opt, "attn_kvshare_m8_1launch")?;
    for (nm, f) in [("8w_u2",f_8w_u2),("8w_u4",f_8w_u4),("16w_u4",f_16w_u4),("s16_u4",f_s16_u4),("kv1_s16",f_kv1_s16)] {
        let (r, l, s) = ctx.func_stats(f)?;
        println!("  stats {nm:<10}: regs={r:>3}, local={l:>3}B, smem={s:>5}B");
    }

    let max_ctx = 4096usize; let max_m = 8usize;
    // Allocate 36 separate realistic KV caches (matching real model L2 footprint!)
    let mut k_caches = Vec::with_capacity(N_LAYERS);
    let mut v_caches = Vec::with_capacity(N_LAYERS);
    let mut caps = Vec::with_capacity(N_LAYERS);
    let mut is_sls = Vec::with_capacity(N_LAYERS);
    let mut init_kv = vec![0u8; 2048 * KV_DIM * 2];
    for (i, ch) in init_kv.chunks_exact_mut(2).enumerate() {
        let v = (((i.wrapping_mul(2654435761)) >> 19) as i32 % 200 - 100) as f32 * 0.008;
        let b = half_bits(v); ch[0] = b as u8; ch[1] = (b >> 8) as u8;
    }
    for l in 0..N_LAYERS {
        let sl = (l % 4) != 3; let cap = if sl { 1024 } else { max_ctx };
        let kc = ctx.alloc(cap * KV_DIM * 2)?; let vc = ctx.alloc(cap * KV_DIM * 2)?;
        let fill = cap.min(2048) * KV_DIM * 2;
        ctx.htod_async(kc, &init_kv[..fill])?; ctx.htod_async(vc, &init_kv[..fill])?;
        k_caches.push(kc); v_caches.push(vc); caps.push(cap as i32); is_sls.push(if sl {1i32} else {0i32});
    }
    let d_qkv = ctx.alloc(max_m * QKV_DIM * 4)?;
    let d_gate = ctx.alloc(max_m * N_HEADS * 4)?;
    let mut q_h = vec![0u8; max_m * QKV_DIM * 4];
    for (i, ch) in q_h.chunks_exact_mut(4).enumerate() {
        let v = (((i.wrapping_mul(1664525).wrapping_add(1013904223)) >> 16) as i32 % 200 - 100) as f32 * 0.01;
        ch.copy_from_slice(&v.to_le_bytes());
    }
    let mut g_h = vec![0u8; max_m * N_HEADS * 4];
    for (i, ch) in g_h.chunks_exact_mut(4).enumerate() { ch.copy_from_slice(&(0.5f32 + (i % 7) as f32 * 0.05).to_le_bytes()); }
    ctx.htod_async(d_qkv, &q_h)?; ctx.htod_async(d_gate, &g_h)?;
    let d_ao_ref = ctx.alloc(max_m * 128 * 40)?; let d_ao = ctx.alloc(max_m * 128 * 40)?;
    let d_pacc = ctx.alloc(max_m * 16 * 16 * 256 * 4)?; let d_pm = ctx.alloc(max_m * 16 * 16 * 4)?; let d_pl = ctx.alloc(max_m * 16 * 16 * 4)?;
    let d_pos = ctx.alloc(4)?;
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;

    let mut win_i = SLIDING_WINDOW as i32; let mut stride_i = QKV_DIM as i32; let mut causal_i = 1i32;

    for m_batch in [1usize, 8usize] {
        for pos_val in [64i32, 128, 256, 512, 1024, 2048] {
            ctx.htod_async(d_pos, &pos_val.to_le_bytes())?;
            let mut mi = m_batch as i32;
            // Reference layer 3 (full attn, exercises pos=2048!)
            let (mut c3, mut s3) = (caps[3], is_sls[3]);
            ctx.launch(f_sp_base, (16,8,m_batch as u32), (32,1,1), 0, &mut [
                (&d_qkv as *const u64) as *mut c_void, (&k_caches[3] as *const u64) as *mut c_void, (&v_caches[3] as *const u64) as *mut c_void,
                (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut c3 as *mut i32) as *mut c_void,
                (&mut s3 as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void,
            ])?;
            ctx.launch(f_mg_base, (16,m_batch as u32,1), (32,1,1), 0, &mut [
                (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                (&d_gate as *const u64) as *mut c_void, (&d_ao_ref as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
            ])?;
            let ref_b = read_u8(&ctx, d_ao_ref, m_batch * 128 * 40)?;
            // Actual unique KV bytes across 36 layers (27 sliding capped at 512 + 9 full at pos_val)
            let kv_mb = (27 * (pos_val as usize).min(512) + 9 * pos_val as usize) as f64 * 4096.0 / 1e6;
            println!("\n=== M={m_batch}, pos={pos_val} (36-layer unique KV = {kv_mb:.1} MB) ===");

            let mut bench = |lbl: &str, f: &mut dyn FnMut(usize, u64) -> Result<(), String>| -> Result<(), String> {
                f(3, d_ao)?;
                let (md, mq) = max_q81_diff(&ref_b, &read_u8(&ctx, d_ao, m_batch * 128 * 40)?);
                let g = ctx.capture_graph(|| { for l in 0..N_LAYERS { f(l, d_ao)?; } Ok(()) })?;
                for _ in 0..10 { ctx.launch_graph(g)?; } ctx.sync()?;
                ctx.record_event(ev_s)?;
                for _ in 0..40 { ctx.launch_graph(g)?; }
                ctx.record_event(ev_e)?; ctx.sync()?;
                let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
                ctx.destroy_graph(g);
                let eff_gbs = kv_mb / ms;
                println!("  {lbl:<22} {ms:.4} ms ({eff_gbs:>6.1} GB/s eff) | max_d={md:.2e}, max_q={mq}");
                Ok(())
            };

            bench("BASE splitk_8", &mut |l, dst| {
                let (mut c, mut s) = (caps[l], is_sls[l]);
                ctx.launch(f_sp_base, (16,8,m_batch as u32), (32,1,1), 0, &mut [
                    (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                    (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                    (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void,
                    (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void, (&mut stride_i as *mut i32) as *mut c_void, (&mut causal_i as *mut i32) as *mut c_void,
                ])?;
                ctx.launch(f_mg_base, (16,m_batch as u32,1), (32,1,1), 0, &mut [
                    (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                    (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ])
            })?;
            bench("smem_8w_u2 (1L)", &mut |l, dst| {
                let (mut c, mut s) = (caps[l], is_sls[l]);
                ctx.launch(f_8w_u2, (16,m_batch as u32,1), (256,1,1), 0, &mut [
                    (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                    (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                    (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void, (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                ])
            })?;
            bench("smem_8w_u4 (1L)", &mut |l, dst| {
                let (mut c, mut s) = (caps[l], is_sls[l]);
                ctx.launch(f_8w_u4, (16,m_batch as u32,1), (256,1,1), 0, &mut [
                    (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                    (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                    (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void, (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                ])
            })?;
            bench("smem_16w_u4 (1L)", &mut |l, dst| {
                let (mut c, mut s) = (caps[l], is_sls[l]);
                ctx.launch(f_16w_u4, (16,m_batch as u32,1), (512,1,1), 0, &mut [
                    (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                    (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                    (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void, (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                ])
            })?;
            bench("splitk_s16_u4 (noSM)", &mut |l, dst| {
                let (mut c, mut s) = (caps[l], is_sls[l]);
                ctx.launch(f_s16_u4, (16,16,m_batch as u32), (32,1,1), 0, &mut [
                    (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                    (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                    (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void, (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                ])?;
                ctx.launch(f_mg_s16, (16,m_batch as u32,1), (32,1,1), 0, &mut [
                    (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                    (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                ])
            })?;
            if m_batch == 1 {
                bench("kvshare_m1_s8 (32)", &mut |l, dst| {
                    let (mut c, mut s) = (caps[l], is_sls[l]);
                    ctx.launch(f_kv1_s8, (4,8,1), (128,1,1), 0, &mut [
                        (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_pos as *const u64) as *mut c_void, (&mut c as *mut i32) as *mut c_void, (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                    ctx.launch(f_mg_s8, (16,1,1), (32,1,1), 0, &mut [
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                    ])
                })?;
                bench("kvshare_m1_s16 (64)", &mut |l, dst| {
                    let (mut c, mut s) = (caps[l], is_sls[l]);
                    ctx.launch(f_kv1_s16, (4,16,1), (128,1,1), 0, &mut [
                        (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_pos as *const u64) as *mut c_void, (&mut c as *mut i32) as *mut c_void, (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                    ctx.launch(f_mg_s16, (16,1,1), (32,1,1), 0, &mut [
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                    ])
                })?;
            } else {
                bench("kvshare_m8_1L (32)", &mut |l, dst| {
                    let (mut c, mut s) = (caps[l], is_sls[l]);
                    ctx.launch(f_kv8_1l, (4,8,1), (256,1,1), 0, &mut [
                        (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                        (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&d_pos as *const u64) as *mut c_void,
                        (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void, (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                    ])
                })?;
                bench("kvshare_m8_s8 (32)", &mut |l, dst| {
                    let (mut c, mut s) = (caps[l], is_sls[l]);
                    ctx.launch(f_kv8_s8, (4,8,1), (256,1,1), 0, &mut [
                        (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void,
                        (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                    ctx.launch(f_mg_s8, (16,8,1), (32,1,1), 0, &mut [
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                    ])
                })?;
                bench("kvshare_m8_s16 (64)", &mut |l, dst| {
                    let (mut c, mut s) = (caps[l], is_sls[l]);
                    ctx.launch(f_kv8_s16, (4,16,1), (256,1,1), 0, &mut [
                        (&d_qkv as *const u64) as *mut c_void, (&k_caches[l] as *const u64) as *mut c_void, (&v_caches[l] as *const u64) as *mut c_void,
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_pos as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&mut c as *mut i32) as *mut c_void,
                        (&mut s as *mut i32) as *mut c_void, (&mut win_i as *mut i32) as *mut c_void,
                    ])?;
                    ctx.launch(f_mg_s16, (16,8,1), (32,1,1), 0, &mut [
                        (&d_pacc as *const u64) as *mut c_void, (&d_pm as *const u64) as *mut c_void, (&d_pl as *const u64) as *mut c_void,
                        (&d_gate as *const u64) as *mut c_void, (&dst as *const u64) as *mut c_void, (&mut mi as *mut i32) as *mut c_void,
                    ])
                })?;
            }
        }
    }
    Ok(())
}
