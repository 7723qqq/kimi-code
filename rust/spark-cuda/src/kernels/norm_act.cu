// =====================================================================
// Fused Spark2.5 ops (ready for Step 4 full 36-layer engine)
// =====================================================================
extern "C" __global__ void embd_lookup_bf16(
    const uint16_t* __restrict__ table,
    const int* __restrict__ ids,
    float* __restrict__ out,
    int H, int M
) {
    int m = blockIdx.y;
    if (m >= M) return;
    int id = ids[m];
    int col = blockIdx.x * blockDim.x + threadIdx.x;
    if (col < H) {
        out[(size_t)m * H + col] = bf16_to_f32(table[(size_t)id * H + col]);
    }
}

extern "C" __global__ void rmsnorm_quant_q8_1(
    const float* __restrict__ x,
    const float* __restrict__ w,
    float* __restrict__ y_f32,
    BlockQ8_1* __restrict__ y_q8,
    int H, int M, float eps
) {
    int m = blockIdx.x;
    if (m >= M) return;
    int tid = threadIdx.x;
    const float* xr = x + (size_t)m * H;
    float ss = 0.0f;
    for (int i = tid; i < H; i += blockDim.x) {
        float v = xr[i];
        ss += v * v;
    }
    ss = warp_sum(ss);
    __shared__ float smem[32];
    int lane = tid & 31;
    int wid = tid >> 5;
    if (lane == 0) smem[wid] = ss;
    __syncthreads();
    if (wid == 0) {
        int nwarps = blockDim.x >> 5;
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) smem[0] = rsqrtf(v / (float)H + eps);
    }
    __syncthreads();
    float scale = smem[0];
    int nb = H >> 5;
    for (int i = tid; i < H; i += blockDim.x) {
        float y = xr[i] * scale * w[i];
        if (y_f32) y_f32[(size_t)m * H + i] = y;
    }
    // Quantize in 32-thread warp chunks directly into y_q8!
    int nwarps = blockDim.x >> 5;
    for (int b = wid; b < nb; b += nwarps) {
        int i = (b << 5) + lane;
        float v = xr[i] * scale * w[i];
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

extern "C" __global__ void geglu_tanh_quant_q8_1(
    const float* __restrict__ gate,
    const float* __restrict__ up,
    BlockQ8_1* __restrict__ out_q8,
    int H, int M
) {
    int nb = H >> 5;
    int idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    if (idx >= M * nb) return;
    int m = idx / nb;
    int b = idx - m * nb;
    int off = (b << 5) + lane;
    float g = gate[(size_t)m * H + off];
    float u = up[(size_t)m * H + off];
    // exact GELU using erff (matches torch F.gelu)
    float gelu_g = 0.5f * g * (1.0f + erff(g * 0.7071067811865476f));
    float v = gelu_g * u;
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
    BlockQ8_1* dst = &out_q8[idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) {
        dst->d = d;
        dst->s = d * qs_sum;
    }
}

