// =====================================================================
// LoRA FP16 adapter kernels: Y[M, N] += scale * (X[M, K] @ A^T) @ B^T
// A layout: [R, K] row-major FP16; B layout: [N, R] row-major FP16.
// =====================================================================
extern "C" __global__ void lora_a_f16_from_f32(
    const float* __restrict__ X,
    const uint16_t* __restrict__ A,
    float* __restrict__ tmp,
    int K,
    int R,
    int M
) {
    int r = blockIdx.x;
    int m = blockIdx.y;
    if (r >= R || m >= M) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    const float* xr = X + (size_t)m * K;
    const uint16_t* ar = A + (size_t)r * K;
    float acc = 0.0f;
    for (int k = tid; k < K; k += blockDim.x) {
        acc += xr[k] * fp16_to_f32(ar[k]);
    }
    acc = warp_sum(acc);
    __shared__ float smem[32];
    if (lane == 0) smem[wid] = acc;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) tmp[(size_t)m * R + r] = v;
    }
}

extern "C" __global__ void lora_a_f16_from_q81(
    const BlockQ8_1* __restrict__ Xq8,
    const uint16_t* __restrict__ A,
    float* __restrict__ tmp,
    int K,
    int R,
    int M
) {
    int r = blockIdx.x;
    int m = blockIdx.y;
    if (r >= R || m >= M) return;
    int tid = threadIdx.x;
    int lane = tid & 31;
    int wid = tid >> 5;
    int nwarps = blockDim.x >> 5;
    int nb = K >> 5;
    const BlockQ8_1* xr = Xq8 + (size_t)m * nb;
    const uint16_t* ar = A + (size_t)r * K;
    float acc = 0.0f;
    for (int b = wid; b < nb; b += nwarps) {
        const BlockQ8_1* blk = &xr[b];
        int packed = blk->qs[lane >> 2];
        int8_t q = (int8_t)((packed >> ((lane & 3) << 3)) & 0xff);
        float xv = blk->d * (float)q;
        float av = fp16_to_f32(ar[(b << 5) + lane]);
        acc += xv * av;
    }
    acc = warp_sum(acc);
    __shared__ float smem[32];
    if (lane == 0) smem[wid] = acc;
    __syncthreads();
    if (wid == 0) {
        float v = (lane < nwarps) ? smem[lane] : 0.0f;
        v = warp_sum(v);
        if (lane == 0) tmp[(size_t)m * R + r] = v;
    }
}

extern "C" __global__ void lora_b_add_f16(
    const float* __restrict__ tmp,
    const uint16_t* __restrict__ B,
    float* __restrict__ Y,
    int N,
    int R,
    int M,
    float scale
) {
    int n = blockIdx.x * blockDim.x + threadIdx.x;
    int m = blockIdx.y;
    if (n >= N || m >= M) return;
    const float* tr = tmp + (size_t)m * R;
    const uint16_t* br = B + (size_t)n * R;
    float acc = 0.0f;
    for (int r = 0; r < R; ++r) {
        acc += tr[r] * fp16_to_f32(br[r]);
    }
    Y[(size_t)m * N + n] += scale * acc;
}

extern "C" __global__ void sigmoid_inplace_f32(float* __restrict__ y, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) {
        y[i] = 1.0f / (1.0f + __expf(-y[i]));
    }
}

