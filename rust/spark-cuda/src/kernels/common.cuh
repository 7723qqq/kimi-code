// Pure CUDA C++ kernels for Spark-X2.6-4B + DSpark on Ada sm_89.
// Zero external headers so NVRTC compiles standalone to sm_89 cubin.

typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

__device__ __forceinline__ int dp4a_s32(int a, int b, int c) {
    int d;
    asm volatile("dp4a.s32.s32 %0, %1, %2, %3;" : "=r"(d) : "r"(a), "r"(b), "r"(c));
    return d;
}

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f;
    asm volatile("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h));
    return f;
}

__device__ __forceinline__ float bf16_to_f32(uint16_t b) {
    return __uint_as_float(((uint32_t)b) << 16);
}

__device__ __forceinline__ uint16_t rd_u16_unaligned(const uint8_t* p) {
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
}

__device__ __forceinline__ uint32_t rd_u32_unaligned(const uint8_t* p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

__device__ __forceinline__ float warp_sum(float v) {
    #pragma unroll
    for (int offset = 16; offset > 0; offset >>= 1) {
        v += __shfl_down_sync(0xffffffffu, v, offset);
    }
    return v;
}

__device__ __forceinline__ float warp_max(float v) {
    #pragma unroll
    for (int offset = 16; offset > 0; offset >>= 1) {
        v = fmaxf(v, __shfl_down_sync(0xffffffffu, v, offset));
    }
    return v;
}

// Q8_1 block: 32 elements -> 40 bytes (aligned for fast vectorized loads)
struct __align__(8) BlockQ8_1 {
    float d;
    float s;
    int qs[8]; // 32 packed int8
};

// Quantize F32 activation matrix [M, K] into BlockQ8_1 [M, K/32]
// 1 warp per 32-element block? Actually 1 thread per block = super simple or 32 threads per block (4 blocks/128-thr CTA).
extern "C" __global__ void quant_q8_1_f32(
    const float* __restrict__ x,
    BlockQ8_1* __restrict__ out,
    int K,
    int M
) {
    int nb = K >> 5;
    int idx = blockIdx.x * (blockDim.x >> 5) + (threadIdx.x >> 5);
    int lane = threadIdx.x & 31;
    int total = M * nb;
    if (idx >= total) return;
    int m = idx / nb;
    int b = idx - m * nb;
    float v = x[(size_t)m * K + (b << 5) + lane];
    float amax = warp_max(fabsf(v));
    amax = __shfl_sync(0xffffffffu, amax, 0);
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
    BlockQ8_1* dst = &out[idx];
    if ((lane & 3) == 0) dst->qs[lane >> 2] = packed;
    if (lane == 0) {
        dst->d = d;
        dst->s = d * qs_sum;
    }
}

