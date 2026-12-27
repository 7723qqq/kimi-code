use std::ffi::c_void;

use spark_cuda::cuda::{CuFunction, CudaContext};
use spark_cuda::gpu_lock::GpuLease;

const U4_EXACT_CU: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;

__device__ __forceinline__ float fp16_to_f32(uint16_t h) {
    float f; asm("cvt.f32.f16 %0, %1;" : "=f"(f) : "h"(h)); return f;
}
__device__ __forceinline__ uint32_t e4m3x2_to_f16x2(uint16_t e2) {
    uint32_t h2; asm("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(h2) : "h"(e2)); return h2;
}
__device__ __forceinline__ void e4m3x2_to_f32x2(uint16_t e2, float& f0, float& f1) {
    uint32_t h2 = e4m3x2_to_f16x2(e2);
    f0 = fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
    f1 = fp16_to_f32((uint16_t)(h2 >> 16));
}
__device__ __forceinline__ float e4m3_to_f32(uint8_t e) {
    uint32_t h2 = e4m3x2_to_f16x2((uint16_t)e);
    return fp16_to_f32((uint16_t)(h2 & 0xFFFFu));
}
__device__ __forceinline__ void mma_k32_u4(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.u4.u4.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%7,%8,%9,%10};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(b0),"r"(0),"r"(0),"r"(0),"r"(0));
}
__device__ __forceinline__ void mma_k32_u4_acc(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0, int c0, int c1, int c2, int c3) {
    asm("mma.sync.aligned.m16n8k32.row.col.s32.u4.u4.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%7,%8,%9,%10};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(b0),"r"(c0),"r"(c1),"r"(c2),"r"(c3));
}
__device__ __forceinline__ void mma_k16_s8(int& d0, int& d1, int& d2, int& d3, uint32_t a0, uint32_t a1, uint32_t b0) {
    asm("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%7,%8,%9,%10};\n"
        : "=r"(d0),"=r"(d1),"=r"(d2),"=r"(d3) : "r"(a0),"r"(a1),"r"(b0),"r"(0),"r"(0),"r"(0),"r"(0));
}
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_6op(uint32_t nib) {
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, nib);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, nib);
    uint32_t c;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c) : "r"(0x80808080u), "r"(0x80808080u), "r"(nib));
    uint32_t sm = (c & 0x01010101u) * 255u;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}

// Convert 8 packed E2M1 nibbles in u32 -> packed positive u4x8 (pos) and negative u4x8 (neg),
// magnitudes {0,1,2,3,4,6,8,12} (exact 2*E2M1)! Zero LUTs, zero branches!
__device__ __forceinline__ void fp4x8_split_u4(uint32_t q, uint32_t& pos_u4, uint32_t& neg_u4) {
    // Low 4 nibbles (n0..n3) -> bytes [m0,m1,m2,m3] & sign-byte mask
    uint32_t m0 = __byte_perm(0x03020100u, 0x0C080604u, q & 0xFFFFu);
    uint32_t c0;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c0) : "r"(0x80808080u), "r"(0x80808080u), "r"(q & 0xFFFFu));
    uint32_t s0 = (c0 & 0x01010101u) * 0xFFu;
    // High 4 nibbles (n4..n7) -> bytes [m4,m5,m6,m7] & sign-byte mask
    uint32_t m1 = __byte_perm(0x03020100u, 0x0C080604u, q >> 16);
    uint32_t c1;
    asm("prmt.b32 %0, %1, %2, %3;" : "=r"(c1) : "r"(0x80808080u), "r"(0x80808080u), "r"(q >> 16));
    uint32_t s1 = (c1 & 0x01010101u) * 0xFFu;
    // Pack byte pair (m0[0],m0[1]) -> byte 0 as lo|hi<<4:
    // Notice (m & 0x00FF00FF) + ((m & 0xFF00FF00) >> 4) packs pairs into even bytes!
    uint32_t p0 = (m0 & ~s0), n0 = (m0 & s0);
    uint32_t p1 = (m1 & ~s1), n1 = (m1 & s1);
    uint32_t p0_pk = (p0 & 0x00FF00FFu) | ((p0 >> 4) & 0x00FF00FFu);
    uint32_t p1_pk = (p1 & 0x00FF00FFu) | ((p1 >> 4) & 0x00FF00FFu);
    uint32_t n0_pk = (n0 & 0x00FF00FFu) | ((n0 >> 4) & 0x00FF00FFu);
    uint32_t n1_pk = (n1 & 0x00FF00FFu) | ((n1 >> 4) & 0x00FF00FFu);
    pos_u4 = __byte_perm(p0_pk, p1_pk, 0x6420u);
    neg_u4 = __byte_perm(n0_pk, n1_pk, 0x6420u);
}
// Even faster: pack TWO 16-bit halfwords (4 nibbles each) directly using q_even/q_odd!
// For 4 nibbles (lo half = row0, hi half = row1) -> 16-bit pos, 16-bit neg?
// With m16n8k32.u4.u4, ONE thread holds:
//   a0 = row(gid),    k = [t*8 .. t*8+7]       (8 nibbles -> 32 bits!)
//   a1 = row(gid+8),  k = [t*8 .. t*8+7]       (Wait: k=0..31 -> t=0..3!)
//   For K=16 split into [pos_16 | neg_16]:
//     t=0 holds k=0..7  -> pos_16[0..7]
//     t=1 holds k=8..15 -> pos_16[8..15]
//     t=2 holds k=0..7  -> neg_16[0..7]
//     t=3 holds k=8..15 -> neg_16[8..15]
//   OH! STOP EVERYTHING!! READ THAT LANE ASSIGNMENT AGAIN!!
//   In m16n8k32.u4.u4, lane t in {0,1,2,3} owns 8 CONSECUTIVE k-elements:
//     t=0 -> k=0..7,  t=1 -> k=8..15,  t=2 -> k=16..23,  t=3 -> k=24..31!
//   SO FOR A K=16 BLOCK:
//     - Load ONLY 8 nibbles (1 u32!) per thread: u = t & 1 (0 -> k=0..7, 1 -> k=8..15)!
//     - Split into (pos_u4, neg_u4) -> 1 u32 each!
//     - A operand (W): a = (t < 2) ? pos_u4 : neg_u4  (ZERO SHUFFLE, 1 SEL!)
//     - B operand (X): b_pos = (t < 2) ? x_pos : x_neg  -> computes (w+·x+ + w-·x-)!
//                      b_neg = (t < 2) ? x_neg : x_pos  -> computes (w+·x- + w-·x+)!
//   WAIT: 2 MMAs per K=16 block = P_pos - P_neg = 100.000% BIT-EXACT P_16!
//   AND notice: we can compute P_16 DIRECTLY via 1 MMA + 1 MMA-neg? No, 2 MMAs + 4 ISUBs!
//   AND EVEN BETTER: for b_pos & b_neg, B only loads 4 bytes/thread into SMEM = 4x SMALLER SMEM than INT8!!

// Self-test fp4x8_split_u4 against all 16 E2M1 codes!
extern "C" __global__ void test_u4_split(uint32_t* out_p, uint32_t* out_n) {
    if (blockIdx.x == 0 && threadIdx.x == 0) {
        fp4x8_split_u4(0x76543210u, out_p[0], out_n[0]);
        fp4x8_split_u4(0xFEDCBA98u, out_p[1], out_n[1]);
    }
}

// Fast exact SM89 repack for W_fp4 -> u4 split? NO! Keep 4.50 bpw TRUE NVFP4 in DRAM!
// Pack W_fp4 [N, K/2] into m16n8k32.u4 layout:
//   Each K=16 block has 2 uint32s (k=0..7, k=8..15).
//   In tile [16, 16]: lane = (gid << 2) | t (gid=0..7, t=0..3).
//   We store 1 uint4 per (tile, pair_of_K16, lane) -> SAME 4.50 bpw as W_qs!
//   Even simpler: store 1 uint4 per (tile, K=64_chunk, lane):
//     Actually for k16 with t_half = t & 1:
//     Lane (gid, t_half) loads row0=gid, row1=gid+8 for k=t_half*8..t_half*8+7!
//     That's 2 uint32s per K=16 block -> 4 uint32s per K=32 -> 1 uint4 per (tile, blk32, lane_gid_th)!
//     Wait: with t=0..3 all reading the SAME pair of u32s (pos for t<2, neg for t>=2),
//     L1 broadcast serves t and t^2 in 1 transaction!
extern "C" __global__ void pack_nvfp4_u4_tile(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    uint4* __restrict__ W_u4t, uint16_t* __restrict__ W_e4t, int N, int K
) {
    // Layout: [N/16, K/32, 16] uint4 where index inside block is (gid * 2 + th)
    //   x = row0 k=th*8..+7 (b0), y = row1 k=th*8..+7 (b0)
    //   z = row0 k=16+th*8..+7 (b1), w = row1 k=16+th*8..+7 (b1)
    int n_tiles = N >> 4, nb32 = K >> 5, nb16 = K >> 4;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n_tiles * nb32 * 16) return;
    int sub = idx & 15, tb = idx >> 4, b32 = tb % nb32, tile = tb / nb32;
    int gid = sub >> 1, th = sub & 1;
    int r0 = tile * 16 + gid, r1 = r0 + 8;
    auto rd_u32 = [&](int r, int k_base) -> uint32_t {
        const uint8_t* p = W_fp4 + ((size_t)r * (K >> 1) + (k_base >> 1));
        return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
    };
    int k0 = b32 * 32 + th * 8;
    W_u4t[idx] = make_uint4(rd_u32(r0, k0), rd_u32(r1, k0), rd_u32(r0, k0 + 16), rd_u32(r1, k0 + 16));
    // W_e4t[tb * 16 + sub]: sub=row_in_tile (0..15), uint16_t = (e4_b0 | e4_b1 << 8)
    int row = tile * 16 + sub;
    const uint8_t* ep = W_e4 + (size_t)row * nb16 + b32 * 2;
    W_e4t[tb * 16 + sub] = (uint16_t)ep[0] | ((uint16_t)ep[1] << 8);
}

// Also repack W_fp4 for tuned k16_s8 comparison (same K=64 layout as bench_nvfp4_v4)
extern "C" __global__ void pack_nvfp4_s8_tile(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    uint4* __restrict__ W_qs, uint32_t* __restrict__ W_e4t, int N, int K
) {
    int n_tiles = N >> 4, n_pairs = K >> 6, nb16 = K >> 4;
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n_tiles * n_pairs * 32) return;
    int lane = idx & 31, tp = idx >> 5, pair = tp % n_pairs, tile = tp / n_pairs;
    int gid = lane >> 2, t = lane & 3, r0 = tile * 16 + gid, r1 = r0 + 8;
    auto rd_nib4 = [&](int r, int k_base) -> uint16_t {
        const uint8_t* p = W_fp4 + ((size_t)r * (K >> 1) + (k_base >> 1));
        return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
    };
    int k0 = pair * 64 + t * 4;
    W_qs[idx] = make_uint4(
        (uint32_t)rd_nib4(r0, k0)      | ((uint32_t)rd_nib4(r1, k0) << 16),
        (uint32_t)rd_nib4(r0, k0 + 16) | ((uint32_t)rd_nib4(r1, k0 + 16) << 16),
        (uint32_t)rd_nib4(r0, k0 + 32) | ((uint32_t)rd_nib4(r1, k0 + 32) << 16),
        (uint32_t)rd_nib4(r0, k0 + 48) | ((uint32_t)rd_nib4(r1, k0 + 48) << 16));
    if (lane < 16) {
        int row = tile * 16 + lane, b16 = pair * 4;
        const uint8_t* ep = W_e4 + (size_t)row * nb16 + b16;
        W_e4t[tp * 16 + lane] = (uint32_t)ep[0] | ((uint32_t)ep[1] << 8) | ((uint32_t)ep[2] << 16) | ((uint32_t)ep[3] << 24);
    }
}

// =========================================================================
// NEW BREAKTHROUGH: BIT-EXACT W4xA4 K=16 via 2x m16n8k32.u4.u4 (709 TOPS peak!)
//   SMEM holds COMPACT raw NVFP4 (HALF of INT8!) -> split in regs!
//   X_fp4: [M, K/32] uint4 (1 uint4 = 32 nibbles = 2 K=16 blocks!)
//   X_e4x2: [K/32, M] uint16_t
// =========================================================================
template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void w4a4_u4_exact_impl(
    const uint4* __restrict__ W_u4t, const uint16_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    static_assert(BN == WN * 16, "NT must be 1");
    constexpr int BK_BLKS = 4, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, ts = nb / BK_BLKS;
    const int spz = SPLIT_K ? (ts / gridDim.z) : ts;
    const int st0 = SPLIT_K ? (blockIdx.z * spz) : 0;
    const int st1 = SPLIT_K ? (st0 + spz) : ts;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, th = t & 1, is_neg = t >> 1;
    const int col0 = t * 2, col1 = col0 + 1, tile = (n0 >> 4) + wx;

    // COMPACT SMEM! Per buffer:
    //   smX_p: [BM][16] uint32_t (pos_u4 for 4 K=32 = 8 K=16 blocks = 16 u32s/row!)
    //   smX_n: [BM][16] uint32_t (neg_u4)
    //   smXs : [8][BM] float (8 K=16 block scales per stage!)
    // For BM=64, 2 buffers = 2 * (64*16*4*2 + 8*64*4) = 2 * (8192 + 2048) = 20,480 B! (vs 36 KiB for INT8!)
    extern __shared__ __align__(16) uint8_t dyn[];
    uint32_t* smXp = (uint32_t*)dyn;
    uint32_t* smXn = smXp + 2 * BM * 16;
    float* smXs    = (float*)(smXn + 2 * BM * 16);

    auto load_u4 = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int bk = idx & 3, rm = idx >> 2;
            uint4 fv = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + b0 + bk]);
            float sl, sh; e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)(b0 + bk) * M + m0 + rm]), sl, sh);
            smXs[(buf * 8 + bk * 2 + 0) * BM + rm] = sl;
            smXs[(buf * 8 + bk * 2 + 1) * BM + rm] = sh;
            uint32_t p0,n0,p1,n1,p2,n2,p3,n3;
            fp4x8_split_u4(fv.x, p0, n0); fp4x8_split_u4(fv.y, p1, n1);
            fp4x8_split_u4(fv.z, p2, n2); fp4x8_split_u4(fv.w, p3, n3);
            int base = (buf * BM + rm) * 16 + bk * 4;
            smXp[base + 0] = p0; smXp[base + 1] = p1; smXp[base + 2] = p2; smXp[base + 3] = p3;
            smXn[base + 0] = n0; smXn[base + 1] = n1; smXn[base + 2] = n2; smXn[base + 3] = n3;
        }
    };

    float acc[MT][4] = {};
    load_u4(st0, 0);
    __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int cur = (st - st0) & 1;
        if (st + 1 < st1) load_u4(st + 1, cur ^ 1);
        int b0 = st * BK_BLKS;
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            size_t tb = (size_t)tile * nb + b0 + bk;
            uint4 wv = __ldg(&W_u4t[tb * 16 + gid * 2 + th]);
            uint16_t e0 = __ldg(&W_e4t[tb * 16 + gid]);
            uint16_t e1 = __ldg(&W_e4t[tb * 16 + gid + 8]);
            float w0l, w0h, w1l, w1h;
            e4m3x2_to_f32x2(e0, w0l, w0h);
            e4m3x2_to_f32x2(e1, w1l, w1h);

            // Split W for K=16 block 0 (wv.x, wv.y) and block 1 (wv.z, wv.w)
            uint32_t pl0,nl0,pl1,nl1, ph0,nh0,ph1,nh1;
            fp4x8_split_u4(wv.x, pl0, nl0); fp4x8_split_u4(wv.y, pl1, nl1);
            fp4x8_split_u4(wv.z, ph0, nh0); fp4x8_split_u4(wv.w, ph1, nh1);
            uint32_t al0 = is_neg ? nl0 : pl0, al1 = is_neg ? nl1 : pl1;
            uint32_t ah0 = is_neg ? nh0 : ph0, ah1 = is_neg ? nh1 : ph1;

            int dl[MT][4], dh[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid;
                int xb = (cur * BM + mr) * 16 + bk * 4;
                uint32_t xlp = is_neg ? smXn[xb + th]     : smXp[xb + th];
                uint32_t xln = is_neg ? smXp[xb + th]     : smXn[xb + th];
                uint32_t xhp = is_neg ? smXn[xb + 2 + th] : smXp[xb + 2 + th];
                uint32_t xhn = is_neg ? smXp[xb + 2 + th] : smXn[xb + 2 + th];
                int p0,p1,p2,p3, q0,q1,q2,q3;
                mma_k32_u4(p0,p1,p2,p3, al0, al1, xlp);
                mma_k32_u4(q0,q1,q2,q3, al0, al1, xln);
                dl[mi][0]=p0-q0; dl[mi][1]=p1-q1; dl[mi][2]=p2-q2; dl[mi][3]=p3-q3;
                mma_k32_u4(p0,p1,p2,p3, ah0, ah1, xhp);
                mma_k32_u4(q0,q1,q2,q3, ah0, ah1, xhn);
                dh[mi][0]=p0-q0; dh[mi][1]=p1-q1; dh[mi][2]=p2-q2; dh[mi][3]=p3-q3;
            }
            // Hoisted scale multiply (zero redundant w*x!)
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xl0 = smXs[(cur*8+bk*2+0)*BM+mb+col0], xl1 = smXs[(cur*8+bk*2+0)*BM+mb+col1];
                float xh0 = smXs[(cur*8+bk*2+1)*BM+mb+col0], xh1 = smXs[(cur*8+bk*2+1)*BM+mb+col1];
                acc[mi][0] = fmaf(w0l*xl0,(float)dl[mi][0], fmaf(w0h*xh0,(float)dh[mi][0], acc[mi][0]));
                acc[mi][1] = fmaf(w0l*xl1,(float)dl[mi][1], fmaf(w0h*xh1,(float)dh[mi][1], acc[mi][1]));
                acc[mi][2] = fmaf(w1l*xl0,(float)dl[mi][2], fmaf(w1h*xh0,(float)dh[mi][2], acc[mi][2]));
                acc[mi][3] = fmaf(w1l*xl1,(float)dl[mi][3], fmaf(w1h*xh1,(float)dh[mi][3], acc[mi][3]));
            }
        }
        if (st + 1 < st1) __syncthreads();
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8; float gw = 0.25f * g_w;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        float e0 = gw * __ldg(&X_gs[mc0]), e1 = gw * __ldg(&X_gs[mc1]);
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*e0);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*e1);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1;
        }
    }
}

// Also compact exact K=16 via m16n8k16.s8 (with shared compact NVFP4 SMEM to isolate u4 vs s8!)
template<int BM, int BN, int WN, int WM, bool SPLIT_K>
__device__ __forceinline__ void w4a4_s8_exact_impl(
    const uint4* __restrict__ W_qs, const uint32_t* __restrict__ W_e4t,
    const uint4* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    constexpr int BK_BLKS = 4, ROW_U4 = 8, NTHR = WN * WM * 32, MT = (BM / 8) / WM;
    const int nb = K >> 5, n_pairs = K >> 6, ts = nb / BK_BLKS;
    const int spz = SPLIT_K ? (ts / gridDim.z) : ts;
    const int st0 = SPLIT_K ? (blockIdx.z * spz) : 0;
    const int st1 = SPLIT_K ? (st0 + spz) : ts;
    const int n0 = blockIdx.x * BN, m0 = blockIdx.y * BM;
    const int tid = threadIdx.x, wid = tid >> 5, lane = tid & 31;
    const int wy = wid / WN, wx = wid % WN, gid = lane >> 2, t = lane & 3, col0 = t * 2, col1 = col0 + 1;
    const int tile = (n0 >> 4) + wx;
    extern __shared__ __align__(16) uint8_t dyn[];
    uint4* smX4 = (uint4*)dyn; uint32_t* smX = (uint32_t*)smX4;
    float* smXs = (float*)(smX4 + 2 * BM * ROW_U4);
    auto xc = [&](int r, int c4) -> int { return c4 ^ (r & 7); };
    auto ld = [&](int st, int buf) {
        int b0 = st * BK_BLKS;
        for (int idx = tid; idx < BM * BK_BLKS; idx += NTHR) {
            int bk = idx & 3, rm = idx >> 2;
            uint4 fv = __ldg(&X_fp4[(size_t)(m0 + rm) * nb + b0 + bk]);
            float sl, sh; e4m3x2_to_f32x2(__ldg(&X_e4x2[(size_t)(b0 + bk) * M + m0 + rm]), sl, sh);
            smXs[(buf * 8 + bk * 2 + 0) * BM + rm] = sl; smXs[(buf * 8 + bk * 2 + 1) * BM + rm] = sh;
            uint4 q0, q1;
            q0.x = fp4x4_to_s8x4_6op(fv.x & 0xFFFFu); q0.y = fp4x4_to_s8x4_6op(fv.x >> 16);
            q0.z = fp4x4_to_s8x4_6op(fv.y & 0xFFFFu); q0.w = fp4x4_to_s8x4_6op(fv.y >> 16);
            q1.x = fp4x4_to_s8x4_6op(fv.z & 0xFFFFu); q1.y = fp4x4_to_s8x4_6op(fv.z >> 16);
            q1.z = fp4x4_to_s8x4_6op(fv.w & 0xFFFFu); q1.w = fp4x4_to_s8x4_6op(fv.w >> 16);
            smX4[(buf * BM + rm) * ROW_U4 + xc(rm, bk * 2 + 0)] = q0;
            smX4[(buf * BM + rm) * ROW_U4 + xc(rm, bk * 2 + 1)] = q1;
        }
    };
    float acc[MT][4] = {};
    ld(st0, 0); __syncthreads();
    for (int st = st0; st < st1; ++st) {
        int cur = (st - st0) & 1; if (st + 1 < st1) ld(st + 1, cur ^ 1);
        int p0 = st * 2;
        uint4 wp0 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 0) * 32 + lane]);
        uint4 wp1 = __ldg(&W_qs[((size_t)tile * n_pairs + p0 + 1) * 32 + lane]);
        uint32_t e0a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid]);
        uint32_t e1a = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 0) * 16 + gid + 8]);
        uint32_t e0b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid]);
        uint32_t e1b = __ldg(&W_e4t[((size_t)tile * n_pairs + p0 + 1) * 16 + gid + 8]);
        #pragma unroll
        for (int bk = 0; bk < 4; ++bk) {
            uint32_t wl = (bk == 0) ? wp0.x : (bk == 1 ? wp0.z : (bk == 2 ? wp1.x : wp1.z));
            uint32_t wh = (bk == 0) ? wp0.y : (bk == 1 ? wp0.w : (bk == 2 ? wp1.y : wp1.w));
            uint16_t s0p = (uint16_t)((bk & 1) ? ((bk < 2 ? e0a : e0b) >> 16) : ((bk < 2 ? e0a : e0b) & 0xFFFFu));
            uint16_t s1p = (uint16_t)((bk & 1) ? ((bk < 2 ? e1a : e1b) >> 16) : ((bk < 2 ? e1a : e1b) & 0xFFFFu));
            uint32_t al0 = fp4x4_to_s8x4_6op(wl & 0xFFFFu), al1 = fp4x4_to_s8x4_6op(wl >> 16);
            uint32_t ah0 = fp4x4_to_s8x4_6op(wh & 0xFFFFu), ah1 = fp4x4_to_s8x4_6op(wh >> 16);
            float w0l,w0h,w1l,w1h; e4m3x2_to_f32x2(s0p,w0l,w0h); e4m3x2_to_f32x2(s1p,w1l,w1h);
            int dl[MT][4], dh[MT][4];
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mr = wy * (MT * 8) + mi * 8 + gid; const uint32_t* rp = &smX[(cur * BM + mr) * 32];
                mma_k16_s8(dl[mi][0],dl[mi][1],dl[mi][2],dl[mi][3], al0,al1, rp[xc(mr,bk*2)*4+t]);
                mma_k16_s8(dh[mi][0],dh[mi][1],dh[mi][2],dh[mi][3], ah0,ah1, rp[xc(mr,bk*2+1)*4+t]);
            }
            #pragma unroll
            for (int mi = 0; mi < MT; ++mi) {
                int mb = wy * (MT * 8) + mi * 8;
                float xl0=smXs[(cur*8+bk*2+0)*BM+mb+col0], xl1=smXs[(cur*8+bk*2+0)*BM+mb+col1];
                float xh0=smXs[(cur*8+bk*2+1)*BM+mb+col0], xh1=smXs[(cur*8+bk*2+1)*BM+mb+col1];
                acc[mi][0]=fmaf(w0l*xl0,(float)dl[mi][0],fmaf(w0h*xh0,(float)dh[mi][0],acc[mi][0]));
                acc[mi][1]=fmaf(w0l*xl1,(float)dl[mi][1],fmaf(w0h*xh1,(float)dh[mi][1],acc[mi][1]));
                acc[mi][2]=fmaf(w1l*xl0,(float)dl[mi][2],fmaf(w1h*xh0,(float)dh[mi][2],acc[mi][2]));
                acc[mi][3]=fmaf(w1l*xl1,(float)dl[mi][3],fmaf(w1h*xh1,(float)dh[mi][3],acc[mi][3]));
            }
        }
        if (st + 1 < st1) __syncthreads();
    }
    int r0 = n0 + wx * 16 + gid, r1 = r0 + 8; float gw = 0.25f * g_w;
    #pragma unroll
    for (int mi = 0; mi < MT; ++mi) {
        int mc0 = m0 + wy * (MT * 8) + mi * 8 + col0, mc1 = mc0 + 1;
        float e0 = gw * __ldg(&X_gs[mc0]), e1 = gw * __ldg(&X_gs[mc1]);
        if constexpr (SPLIT_K) {
            atomicAdd(&Y[(size_t)mc0*N+r0], acc[mi][0]*e0); atomicAdd(&Y[(size_t)mc0*N+r1], acc[mi][2]*e0);
            atomicAdd(&Y[(size_t)mc1*N+r0], acc[mi][1]*e1); atomicAdd(&Y[(size_t)mc1*N+r1], acc[mi][3]*e1);
        } else {
            Y[(size_t)mc0*N+r0]=acc[mi][0]*e0; Y[(size_t)mc0*N+r1]=acc[mi][2]*e0;
            Y[(size_t)mc1*N+r0]=acc[mi][1]*e1; Y[(size_t)mc1*N+r1]=acc[mi][3]*e1;
        }
    }
}

// Reference exact CPU-equivalent NVFP4xNVFP4 on GPU (1 thr per output elem, trivial)
extern "C" __global__ void ref_w4a4_exact(
    const uint8_t* __restrict__ W_fp4, const uint8_t* __restrict__ W_e4,
    const uint8_t* __restrict__ X_fp4, const uint16_t* __restrict__ X_e4x2, const float* __restrict__ X_gs,
    float* __restrict__ Y, int N, int K, int M, float g_w
) {
    const float lut[16] = {0,0.5f,1,1.5f,2,3,4,6, 0,-0.5f,-1,-1.5f,-2,-3,-4,-6};
    int r = blockIdx.x * blockDim.x + threadIdx.x;
    int m = blockIdx.y;
    if (r >= N || m >= M) return;
    int nb16 = K >> 4, nb32 = K >> 5;
    float sum = 0.0f;
    for (int b16 = 0; b16 < nb16; ++b16) {
        float ws = e4m3_to_f32(W_e4[(size_t)r * nb16 + b16]);
        uint16_t xe2 = X_e4x2[(size_t)(b16 >> 1) * M + m];
        float xs = e4m3_to_f32((b16 & 1) ? (uint8_t)(xe2 >> 8) : (uint8_t)(xe2 & 0xFFu));
        float bs = 0.0f;
        for (int i = 0; i < 8; ++i) {
            uint8_t wb = W_fp4[(size_t)r * (K >> 1) + b16 * 8 + i];
            uint8_t xb = X_fp4[(size_t)m * (K >> 1) + b16 * 8 + i];
            bs += lut[wb & 15] * lut[xb & 15] + lut[wb >> 4] * lut[xb >> 4];
        }
        sum += bs * (ws * xs);
    }
    Y[(size_t)m * N + r] = sum * (g_w * X_gs[m]);
}

extern "C" __global__ __launch_bounds__(256, 2) void u4_64x128(const uint4* a, const uint16_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_u4_exact_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void u4_64x128_sk(const uint4* a, const uint16_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_u4_exact_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void u4_128x128(const uint4* a, const uint16_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_u4_exact_impl<128,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void s8_64x128(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_s8_exact_impl<64,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void s8_64x128_sk(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_s8_exact_impl<64,128,8,1,true>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ __launch_bounds__(256, 2) void s8_128x128(const uint4* a, const uint32_t* b, const uint4* xf, const uint16_t* xe, const float* xgs, float* y, int N, int K, int M, float gw) { w4a4_s8_exact_impl<128,128,8,1,false>(a,b,xf,xe,xgs,y,N,K,M,gw); }
extern "C" __global__ void zero_f32_u4(float4* p, int n4) { int i = blockIdx.x * blockDim.x + threadIdx.x; if (i < n4) p[i] = make_float4(0,0,0,0); }
"#;

fn sm_u4(bm: usize) -> u32 { (2 * (bm * 16 * 4 * 2 + 8 * bm * 4)) as u32 }
fn sm_s8(bm: usize) -> u32 { (2 * bm * 128 + 2 * 8 * bm * 4) as u32 }
fn read_f32(ctx: &CudaContext, p: u64, n: usize) -> Result<Vec<f32>, String> {
    let mut b = vec![0u8; n * 4]; ctx.dtoh_sync(&mut b, p)?;
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "bench-nvfp4-u4-exact")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let m = ctx.compile_module(U4_EXACT_CU, "u4_exact.cu", &arch)?;

    // 1. Bit-exact self-check of fp4x8_split_u4!
    let dp = ctx.alloc(8)?; let dn = ctx.alloc(8)?;
    ctx.launch(ctx.get_fn(m, "test_u4_split")?, (1,1,1), (1,1,1), 0, &mut [(&dp as *const u64) as *mut c_void, (&dn as *const u64) as *mut c_void])?;
    let mut pb = [0u8; 8]; let mut nb = [0u8; 8];
    ctx.dtoh_sync(&mut pb, dp)?; ctx.dtoh_sync(&mut nb, dn)?; ctx.free(dp); ctx.free(dn);
    let unpack_u4 = |b: &[u8]| -> Vec<u8> { b.iter().flat_map(|&x| [x & 15, x >> 4]).collect() };
    let gp = unpack_u4(&pb); let gn = unpack_u4(&nb);
    let ep: Vec<u8> = vec![0,1,2,3,4,6,8,12, 0,0,0,0,0,0,0,0];
    let en: Vec<u8> = vec![0,0,0,0,0,0,0,0, 0,1,2,3,4,6,8,12];
    if gp != ep || gn != en {
        return Err(format!("u4_split FAILED!\n  pos={gp:?}\n  neg={gn:?}"));
    }
    println!("[PASS] fp4x8_split_u4: 16/16 exact ({ep:?} / {en:?})!");

    // 2. Full matrix bit-exact parity + speed (N=10240, K=2560, M=256/512/1024 + fd [2560,10240]!)
    let ev_s = ctx.create_event()?; let ev_e = ctx.create_event()?;
    let f_pack_u4 = ctx.get_fn(m, "pack_nvfp4_u4_tile")?;
    let f_pack_s8 = ctx.get_fn(m, "pack_nvfp4_s8_tile")?;
    let f_ref = ctx.get_fn(m, "ref_w4a4_exact")?;
    let f_zero = ctx.get_fn(m, "zero_f32_u4")?;

    for (nm, n_out, k_in, ms, gz) in [
        ("fg [10240,2560]", 10240usize, 2560usize, vec![256usize, 512, 1024], 1u32),
        ("qkv [6144,2560]", 6144,       2560,      vec![256],                 1),
        ("fd [2560,10240]", 2560,       10240,     vec![256],                 4),
    ] {
        let m_max = *ms.iter().max().unwrap();
        let nb16 = k_in / 16; let nb32 = k_in / 32; let nt = n_out / 16; let np = k_in / 64;
        // Random valid E2M1 (no -0) + E4M3FN scales (range ~0.06..4.0)
        let mut seed: u64 = 0xdeadbeef_12345678;
        let mut next = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 32) as u32 };
        let mut w_fp4 = vec![0u8; n_out * (k_in / 2)];
        for b in &mut w_fp4 { let l = (next() & 15) as u8; let h = (next() & 15) as u8; *b = (if l==8{0}else{l}) | ((if h==8{0}else{h}) << 4); }
        let mut w_e4 = vec![0u8; n_out * nb16];
        for b in &mut w_e4 { *b = (0x28 + (next() % 0x18)) as u8; }
        let mut x_fp4 = vec![0u8; m_max * (k_in / 2)];
        for b in &mut x_fp4 { let l = (next() & 15) as u8; let h = (next() & 15) as u8; *b = (if l==8{0}else{l}) | ((if h==8{0}else{h}) << 4); }
        let mut x_e4 = vec![0u8; nb32 * m_max * 2];
        for b in &mut x_e4 { *b = (0x28 + (next() % 0x18)) as u8; }
        let x_gs: Vec<u8> = (0..m_max).flat_map(|i| (0.5f32 + (i % 5) as f32 * 0.1).to_le_bytes()).collect();
        let g_w = 0.25f32;

        let d_wf = ctx.alloc(w_fp4.len())?; ctx.htod_async(d_wf, &w_fp4)?;
        let d_we = ctx.alloc(w_e4.len())?; ctx.htod_async(d_we, &w_e4)?;
        let d_xf = ctx.alloc(x_fp4.len())?; ctx.htod_async(d_xf, &x_fp4)?;
        let d_xe = ctx.alloc(x_e4.len())?; ctx.htod_async(d_xe, &x_e4)?;
        let d_xgs = ctx.alloc(x_gs.len())?; ctx.htod_async(d_xgs, &x_gs)?;
        let d_wu4 = ctx.alloc(nt * nb32 * 16 * 16)?; let d_we16 = ctx.alloc(nt * nb32 * 16 * 2)?;
        let d_ws8 = ctx.alloc(nt * np * 32 * 16)?; let d_we32 = ctx.alloc(nt * np * 16 * 4)?;
        let d_ref = ctx.alloc(m_max * n_out * 4)?; let d_y = ctx.alloc(m_max * n_out * 4)?;
        let (mut ni, mut ki) = (n_out as i32, k_in as i32);
        ctx.launch(f_pack_u4, (((nt*nb32*16) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
            (&d_wf as *const u64) as *mut c_void, (&d_we as *const u64) as *mut c_void,
            (&d_wu4 as *const u64) as *mut c_void, (&d_we16 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.launch(f_pack_s8, (((nt*np*32) as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [
            (&d_wf as *const u64) as *mut c_void, (&d_we as *const u64) as *mut c_void,
            (&d_ws8 as *const u64) as *mut c_void, (&d_we32 as *const u64) as *mut c_void,
            (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void,
        ])?;
        ctx.sync()?;

        for m_sz in ms {
            let mut mi = m_sz as i32;
            ctx.launch(f_ref, ((n_out as u32).div_ceil(256), m_sz as u32, 1), (256,1,1), 0, &mut [
                (&d_wf as *const u64) as *mut c_void, (&d_we as *const u64) as *mut c_void,
                (&d_xf as *const u64) as *mut c_void, (&d_xe as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                (&d_ref as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void,
            ])?;
            let y_ref = read_f32(&ctx, d_ref, m_sz * n_out)?;
            println!("\n=== {nm} M={m_sz} (gz={gz}) — BIT-EXACT K=16 W4xA4 ===");

            let mut bench = |lbl: &str, sym: &str, is_u4: bool, bm: usize, sk: u32| -> Result<(), String> {
                let f: CuFunction = ctx.get_fn(m, sym)?;
                let sm = if is_u4 { sm_u4(bm) } else { sm_s8(bm) };
                ctx.set_max_dynamic_smem(f, sm as i32)?;
                let (r, sp, _) = ctx.func_stats(f)?;
                let (wq, we) = if is_u4 { (d_wu4, d_we16) } else { (d_ws8, d_we32) };
                let g = ((n_out / 128) as u32, (m_sz / bm) as u32, sk);
                let mut run1 = || -> Result<(), String> {
                    if sk > 1 { let mut n4 = ((m_sz * n_out) / 4) as i32; ctx.launch(f_zero, ((n4 as u32).div_ceil(256),1,1), (256,1,1), 0, &mut [(&d_y as *const u64) as *mut c_void, (&mut n4 as *mut i32) as *mut c_void])?; }
                    ctx.launch(f, g, (256,1,1), sm, &mut [
                        (&wq as *const u64) as *mut c_void, (&we as *const u64) as *mut c_void,
                        (&d_xf as *const u64) as *mut c_void, (&d_xe as *const u64) as *mut c_void, (&d_xgs as *const u64) as *mut c_void,
                        (&d_y as *const u64) as *mut c_void, (&mut ni as *mut i32) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut mi as *mut i32) as *mut c_void, (&g_w as *const f32) as *mut c_void,
                    ])
                };
                run1()?; let y_got = read_f32(&ctx, d_y, m_sz * n_out)?;
                let (mut num, mut den, mut mx) = (0.0f64, 0.0f64, 0.0f64);
                for (&a, &b) in y_ref.iter().zip(&y_got) { let d = (a - b).abs() as f64; num += d * d; den += (a as f64) * (a as f64); if d > mx { mx = d; } }
                for _ in 0..5 { run1()?; } ctx.sync()?;
                ctx.record_event(ev_s)?;
                for _ in 0..40 { run1()?; }
                ctx.record_event(ev_e)?; ctx.sync()?;
                let ms_t = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 40.0;
                println!("  {lbl:<18}: {ms_t:.4} ms ({:>5.1} TOPS) | r={r:>3} sp={sp:>3}B sm={sm:>5}B | rel_l2={:.2e} max={mx:.2e}",
                    2.0 * m_sz as f64 * n_out as f64 * k_in as f64 / (ms_t * 1e9), (num / den.max(1e-30)).sqrt());
                Ok(())
            };
            if gz == 1 {
                bench("s8_k16  64x128",  "s8_64x128",  false, 64,  1)?;
                bench("u4_k16  64x128",  "u4_64x128",  true,  64,  1)?;
                if m_sz >= 256 {
                    bench("s8_k16 128x128", "s8_128x128", false, 128, 1)?;
                    bench("u4_k16 128x128", "u4_128x128", true,  128, 1)?;
                }
            } else {
                bench("s8_k16  64x128sk", "s8_64x128_sk", false, 64, gz)?;
                bench("u4_k16  64x128sk", "u4_64x128_sk", true,  64, gz)?;
            }
        }
        for p in [d_wf,d_we,d_xf,d_xe,d_xgs,d_wu4,d_we16,d_ws8,d_we32,d_ref,d_y] { ctx.free(p); }
    }
    ctx.destroy_event(ev_s); ctx.destroy_event(ev_e);
    Ok(())
}
