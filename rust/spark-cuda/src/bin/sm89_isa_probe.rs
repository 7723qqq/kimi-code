use std::ffi::{CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

use libloading::Library;
use spark_cuda::cuda::CudaContext;
use spark_cuda::gpu_lock::GpuLease;

const HDR: &str = r#"
typedef unsigned char uint8_t;
typedef signed char int8_t;
typedef unsigned short uint16_t;
typedef short int16_t;
typedef unsigned int uint32_t;
typedef int int32_t;
typedef unsigned long long uint64_t;
"#;

const DECODE_HELPERS: &str = r#"
__device__ __forceinline__ uint32_t sign80_from_nib4(uint32_t nib) {
    uint32_t t0 = ((nib & 0x0088u) * 0x00000110u) & 0x00008080u;
    uint32_t t1 = ((nib & 0x8800u) * 0x00011000u) & 0x80800000u;
    return t0 | t1;
}
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_v1(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    uint32_t sm  = (s80 - (s80 >> 7)) | s80;
    return (neg & sm) | (pos & ~sm);
}
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_lop3(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    uint32_t sm  = (s80 - (s80 >> 7)) | s80;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}
__device__ __forceinline__ uint32_t fp4x4_to_e4m3x4(uint32_t nib) {
    uint32_t sel = nib & 0x7777u;
    uint32_t mag = __byte_perm(0x3C383000u, 0x4C484440u, sel);
    uint32_t s80 = sign80_from_nib4(nib);
    return mag ^ s80;
}
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_bytealigned(uint32_t w_lo4) {
    // Alternative: 4 FP4 nibbles pre-placed in low nibble of each byte (0x0n0n0n0n)!
    // Compares SASS instruction count vs packed 16-bit nibbles!
    uint32_t packed_sel = (w_lo4 & 0x00000007u)
                        | ((w_lo4 & 0x00000700u) >> 4)
                        | ((w_lo4 & 0x00070000u) >> 8)
                        | ((w_lo4 & 0x07000000u) >> 12);
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, packed_sel);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, packed_sel);
    uint32_t sm  = ((w_lo4 & 0x08080808u) >> 3) * 0xFFu;
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sm));
    return out;
}
__device__ __forceinline__ uint32_t fp4x4_to_s8x4_signsep(uint32_t sel_only, uint32_t sign_mask_4b) {
    // Offline sign-separated 4-bit layout: signs stored in separate 4-bit mask (or byte mask).
    uint32_t pos = __byte_perm(0x03020100u, 0x0C080604u, sel_only);
    uint32_t neg = __byte_perm(0xFDFEFF00u, 0xF4F8FAFCu, sel_only);
    uint32_t out;
    asm("lop3.b32 %0, %1, %2, %3, 0xE4;" : "=r"(out) : "r"(neg), "r"(pos), "r"(sign_mask_4b));
    return out;
}
"#;

struct Nvrtc {
    _b: Option<Library>,
    lib: Library,
}

impl Nvrtc {
    fn load() -> Result<Self, String> {
        let dir = std::env::var("SPARK_CUDA_NVRTC_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| r"D:\kimi\spark-bench\train-venv\Lib\site-packages\torch\lib".to_string());
        unsafe {
            let b = Library::new(Path::new(&dir).join("nvrtc-builtins64_128.dll")).ok();
            let lib = Library::new(Path::new(&dir).join("nvrtc64_120_0.dll"))
                .map_err(|e| format!("load nvrtc failed: {e}"))?;
            Ok(Self { _b: b, lib })
        }
    }

    fn compile_cubin(&self, src: &str, name: &str, arch: &str) -> Result<Vec<u8>, String> {
        type Prog = *mut c_void;
        unsafe {
            let create = *self.lib.get::<unsafe extern "C" fn(*mut Prog, *const c_char, *const c_char, c_int, *const *const c_char, *const *const c_char) -> c_int>(b"nvrtcCreateProgram\0").map_err(|e| e.to_string())?;
            let destroy = *self.lib.get::<unsafe extern "C" fn(*mut Prog) -> c_int>(b"nvrtcDestroyProgram\0").map_err(|e| e.to_string())?;
            let compile = *self.lib.get::<unsafe extern "C" fn(Prog, c_int, *const *const c_char) -> c_int>(b"nvrtcCompileProgram\0").map_err(|e| e.to_string())?;
            let log_sz = *self.lib.get::<unsafe extern "C" fn(Prog, *mut usize) -> c_int>(b"nvrtcGetProgramLogSize\0").map_err(|e| e.to_string())?;
            let log_fn = *self.lib.get::<unsafe extern "C" fn(Prog, *mut c_char) -> c_int>(b"nvrtcGetProgramLog\0").map_err(|e| e.to_string())?;
            let cub_sz = *self.lib.get::<unsafe extern "C" fn(Prog, *mut usize) -> c_int>(b"nvrtcGetCUBINSize\0").map_err(|e| e.to_string())?;
            let cub_fn = *self.lib.get::<unsafe extern "C" fn(Prog, *mut c_char) -> c_int>(b"nvrtcGetCUBIN\0").map_err(|e| e.to_string())?;

            let cs = CString::new(src).map_err(|_| "nul")?;
            let cn = CString::new(name).map_err(|_| "nul")?;
            let opt = CString::new(format!("--gpu-architecture={arch}")).map_err(|_| "nul")?;
            let opts = [opt.as_ptr()];
            let mut p: Prog = ptr::null_mut();
            if create(&mut p, cs.as_ptr(), cn.as_ptr(), 0, ptr::null(), ptr::null()) != 0 {
                return Err("nvrtcCreateProgram failed".into());
            }
            let rc = compile(p, 1, opts.as_ptr());
            let mut lsz = 0usize;
            let _ = log_sz(p, &mut lsz);
            let mut lbuf = vec![0u8; lsz.max(1)];
            if lsz > 1 { let _ = log_fn(p, lbuf.as_mut_ptr().cast()); }
            if rc != 0 {
                let _ = destroy(&mut p);
                let msg = String::from_utf8_lossy(&lbuf);
                let short = msg.lines().find(|l| l.contains("error")).unwrap_or(msg.trim());
                return Err(short.trim_matches('\0').to_string());
            }
            let mut sz = 0usize;
            let r1 = cub_sz(p, &mut sz);
            if r1 != 0 || sz == 0 {
                let _ = destroy(&mut p);
                return Err(format!("nvrtcGetCUBINSize failed: {r1} sz={sz}"));
            }
            let mut buf = vec![0u8; sz];
            let r2 = cub_fn(p, buf.as_mut_ptr().cast());
            let _ = destroy(&mut p);
            if r2 != 0 {
                return Err(format!("nvrtcGetCUBIN failed: {r2}"));
            }
            Ok(buf)
        }
    }
}

// Minimal pure-Rust ELF64 reader for SM89 cubin .text.<kernel> sections
fn read_u16(b: &[u8], off: usize) -> u16 { u16::from_le_bytes([b[off], b[off + 1]]) }
fn read_u32(b: &[u8], off: usize) -> u32 { u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([b[off], b[off+1], b[off+2], b[off+3], b[off+4], b[off+5], b[off+6], b[off+7]])
}

fn cstr_at(tbl: &[u8], off: usize) -> &str {
    if off >= tbl.len() { return ""; }
    let end = tbl[off..].iter().position(|&c| c == 0).map(|i| off + i).unwrap_or(tbl.len());
    std::str::from_utf8(&tbl[off..end]).unwrap_or("")
}

fn extract_kernel_text<'a>(cubin: &'a [u8], fn_name: &str) -> Option<&'a [u8]> {
    if cubin.len() < 64 || &cubin[0..4] != b"\x7fELF" || cubin[4] != 2 { return None; }
    let e_shoff = read_u64(cubin, 40) as usize;
    let e_shentsize = read_u16(cubin, 58) as usize;
    let e_shnum = read_u16(cubin, 60) as usize;
    let e_shstrndx = read_u16(cubin, 62) as usize;
    if e_shoff + e_shnum * e_shentsize > cubin.len() || e_shstrndx >= e_shnum { return None; }
    let shstr_hdr = e_shoff + e_shstrndx * e_shentsize;
    let shstr_off = read_u64(cubin, shstr_hdr + 24) as usize;
    let shstr_sz = read_u64(cubin, shstr_hdr + 32) as usize;
    let shstr = &cubin[shstr_off..(shstr_off + shstr_sz).min(cubin.len())];
    let target = format!(".text.{fn_name}");
    for i in 0..e_shnum {
        let h = e_shoff + i * e_shentsize;
        let name_off = read_u32(cubin, h) as usize;
        let name = cstr_at(shstr, name_off);
        if name == target {
            let off = read_u64(cubin, h + 24) as usize;
            let sz = read_u64(cubin, h + 32) as usize;
            if off + sz <= cubin.len() {
                return Some(&cubin[off..off + sz]);
            }
        }
    }
    None
}

// SM75+/SM89 SASS instruction encoding is 128-bit (16 bytes): low 12 bits of word0 hold the primary opcode.
fn sass_op_hist(text: &[u8]) -> Vec<(u16, usize)> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<u16, usize> = BTreeMap::new();
    for chunk in text.chunks_exact(16) {
        let lo = read_u64(chunk, 0);
        let op = (lo & 0x0FFFu64) as u16;
        // Skip NOP padding (0x918 on sm_75+/sm_89)
        if op != 0x918 {
            *map.entry(op).or_insert(0) += 1;
        }
    }
    let mut v: Vec<(u16, usize)> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

// Return dominant opcode inside a repeated MMA block (count >= min_count)
fn find_hot_op(text: &[u8], min_count: usize) -> Option<(u16, usize, u64, u64)> {
    use std::collections::BTreeMap;
    let mut counts: BTreeMap<u16, (usize, u64, u64)> = BTreeMap::new();
    for chunk in text.chunks_exact(16) {
        let lo = read_u64(chunk, 0);
        let hi = read_u64(chunk, 8);
        let op = (lo & 0x0FFFu64) as u16;
        if op == 0x918 { continue; }
        let e = counts.entry(op).or_insert((0, lo, hi));
        e.0 += 1;
    }
    counts
        .into_iter()
        .filter(|(_, (c, _, _))| *c >= min_count)
        .max_by_key(|(_, (c, _, _))| *c)
        .map(|(op, (c, lo, hi))| (op, c, lo, hi))
}

struct MmaProbe {
    name: &'static str,
    family: &'static str,
    ptx_body: &'static str,
    ops_per_mma: f64, // 2 * M * N * K (note: for 2:4 sparse, logical dense-equiv ops = 2 * M * N * K!)
    is_sparse: bool,
    is_fp16_out: bool,
}

fn build_mma_bench_src(ptx_body: &str, is_fp16_out: bool, is_sparse: bool) -> String {
    let decl = if is_fp16_out {
        "uint32_t acc[8][2] = {}; uint32_t a0=t^0x13572468u, a1=t^0x24681357u, a2=t^0x35792468u, a3=t^0x468a1357u; uint32_t b0=t^0x05321476u, b1=t^0x06417253u, b2=t^0x11223344u, b3=t^0x55667788u;"
    } else {
        "uint32_t acc[8][4] = {}; uint32_t a0=t^0x13572468u, a1=t^0x24681357u, a2=t^0x35792468u, a3=t^0x468a1357u; uint32_t b0=t^0x05321476u, b1=t^0x06417253u, b2=t^0x11223344u, b3=t^0x55667788u;"
    };
    let meta = if is_sparse { "uint32_t e = 0x44444444u;" } else { "" };
    let reduce = if is_fp16_out {
        "uint32_t s = 0; for (int k=0;k<8;++k) s ^= acc[k][0]^acc[k][1]; if (t==0) out[0] = (float)s;"
    } else {
        "uint32_t s = 0; for (int k=0;k<8;++k) s ^= acc[k][0]^acc[k][1]^acc[k][2]^acc[k][3]; if (t==0) out[0] = (float)s;"
    };
    format!(
        r#"{HDR}
extern "C" __global__ __launch_bounds__(256) void probe_mma(float* __restrict__ out, int iters) {{
    uint32_t t = threadIdx.x + blockIdx.x * blockDim.x;
    {decl}
    {meta}
    for (int it = 0; it < iters; ++it) {{
        #pragma unroll
        for (int k = 0; k < 8; ++k) {{
            {ptx_body}
        }}
        a0 ^= (acc[0][0] & 1u);
    }}
    {reduce}
}}
"#
    )
}

fn build_diff_src(n_mma: usize, ptx_body: &str, is_fp16_out: bool, is_sparse: bool) -> String {
    let decl = if is_fp16_out {
        "uint32_t acc[8][2] = {}; uint32_t a0=t^0x13572468u, a1=t^0x24681357u, a2=t^0x35792468u, a3=t^0x468a1357u; uint32_t b0=t^0x05321476u, b1=t^0x06417253u, b2=t^0x11223344u, b3=t^0x55667788u;"
    } else {
        "uint32_t acc[8][4] = {}; uint32_t a0=t^0x13572468u, a1=t^0x24681357u, a2=t^0x35792468u, a3=t^0x468a1357u; uint32_t b0=t^0x05321476u, b1=t^0x06417253u, b2=t^0x11223344u, b3=t^0x55667788u;"
    };
    let meta = if is_sparse { "uint32_t e = 0x44444444u;" } else { "" };
    let mut calls = String::new();
    for k in 0..n_mma {
        let s = ptx_body.replace("[k]", &format!("[{}]", k % 8));
        calls.push_str(&s);
        calls.push('\n');
    }
    let reduce = if is_fp16_out {
        "uint32_t s=0; for(int i=0;i<8;++i) s^=acc[i][0]^acc[i][1]; out[t]=s;"
    } else {
        "uint32_t s=0; for(int i=0;i<8;++i) s^=acc[i][0]^acc[i][1]^acc[i][2]^acc[i][3]; out[t]=s;"
    };
    format!(
        r#"{HDR}
extern "C" __global__ void diff_mma(uint32_t* out, uint32_t t) {{
    {decl}
    {meta}
    {calls}
    {reduce}
}}
"#
    )
}

fn main() -> Result<(), String> {
    let _gpu_lock = GpuLease::acquire(0, "sm89-isa-probe")?;
    let ctx = CudaContext::new(0)?;
    let arch = ctx.arch_string()?;
    let nvrtc = Nvrtc::load()?;
    let (free, total) = ctx.mem_info()?;
    println!("=================================================================================================");
    println!("SM89 Silicon ISA Probe & CUBIN 128-bit Instruction Audit | arch={arch} | VRAM={:.0}/{:.0} MiB",
             free as f64 / 1048576.0, total as f64 / 1048576.0);
    println!("Pure user-space probe (no driver/firmware patching). Extracts real sm_89 ELF cubin via NVRTC.");
    println!("Note: nvdisasm/cuobjdump/ncu absent -> reporting exact 128-bit SASS word counts & primary opcode hex.");
    println!("=================================================================================================\n");

    let probes: Vec<MmaProbe> = vec![
        // HMMA family (FP16 / BF16 / TF32)
        MmaProbe { name: "m16n8k16.f32.f16.f16.f32",   family: "HMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*16.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k16.row.col.f32.f16.f16.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k16.f16.f16.f16.f16",   family: "HMMA", is_sparse: false, is_fp16_out: true,  ops_per_mma: 2.0*16.0*8.0*16.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k16.row.col.f16.f16.f16.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7},{%0,%1};" : "+r"(acc[k][0]),"+r"(acc[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k16.f32.bf16.bf16.f32", family: "HMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*16.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k16.row.col.f32.bf16.bf16.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k8.f32.tf32.tf32.f32",  family: "HMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*8.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k8.row.col.f32.tf32.tf32.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        // QMMA / FP8 family (dense + mixed + fp16 acc + 2:4 sparse!)
        MmaProbe { name: "m16n8k32.f32.e4m3.e4m3.f32", family: "QMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e4m3.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.f16.e4m3.e4m3.f16", family: "QMMA", is_sparse: false, is_fp16_out: true,  ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.f16.e4m3.e4m3.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7},{%0,%1};" : "+r"(acc[k][0]),"+r"(acc[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.f32.e4m3.e5m2.f32", family: "QMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.f32.e4m3.e5m2.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.f16.e4m3.e5m2.f16", family: "QMMA", is_sparse: false, is_fp16_out: true,  ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.f16.e4m3.e5m2.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7},{%0,%1};" : "+r"(acc[k][0]),"+r"(acc[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.f16.e5m2.e5m2.f16", family: "QMMA", is_sparse: false, is_fp16_out: true,  ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.f16.e5m2.e5m2.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7},{%0,%1};" : "+r"(acc[k][0]),"+r"(acc[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        // IMMA family (INT8 / INT4 / unsigned / mixed)
        MmaProbe { name: "m16n8k32.s32.s8.s8.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.s32.u8.u8.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.s32.u8.u8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.s32.u8.s8.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.s32.u8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k16.s32.s8.s8.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*16.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k16.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(b0));"# },
        MmaProbe { name: "m16n8k16.s32.u8.s8.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*16.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k16.row.col.s32.u8.s8.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(b0));"# },
        MmaProbe { name: "m16n8k64.s32.s4.s4.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*64.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k64.row.col.s32.s4.s4.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k64.s32.u4.u4.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*64.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k64.row.col.s32.u4.u4.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k64.s32.u4.s4.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*64.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k64.row.col.s32.u4.s4.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.s32.s4.s4.s32",     family: "IMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.s32.s4.s4.s32 {%0,%1,%2,%3},{%4,%5},{%6},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(b0));"# },
        // BMMA (1-bit binary)
        MmaProbe { name: "m16n8k256.s32.b1.b1.xor",    family: "BMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*256.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k256.row.col.s32.b1.b1.s32.xor.popc {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k256.s32.b1.b1.and",    family: "BMMA", is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*256.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k256.row.col.s32.b1.b1.s32.and.popc {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        // 2:4 Structured Sparse MMA (mma.sp.sync)
        MmaProbe { name: "sp.m16n8k32.f16.f16.f16",    family: "SP-H", is_sparse: true,  is_fp16_out: true,  ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sp.sync.aligned.m16n8k32.row.col.f16.f16.f16.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7,%8,%9},{%0,%1},%10,0x0;" : "+r"(acc[k][0]),"+r"(acc[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(b2),"r"(b3),"r"(e));"# },
        MmaProbe { name: "sp.m16n8k32.f32.f16.f32",    family: "SP-H", is_sparse: true,  is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sp.sync.aligned.m16n8k32.row.col.f32.f16.f16.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9,%10,%11},{%0,%1,%2,%3},%12,0x0;" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(b2),"r"(b3),"r"(e));"# },
        MmaProbe { name: "sp.m16n8k64.s32.s8.s8",      family: "SP-I", is_sparse: true,  is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*64.0,
            ptx_body: r#"asm volatile("mma.sp.sync.aligned.m16n8k64.row.col.s32.s8.s8.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9,%10,%11},{%0,%1,%2,%3},%12,0x0;" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(b2),"r"(b3),"r"(e));"# },
        MmaProbe { name: "sp.m16n8k128.s32.s4.s4",     family: "SP-I", is_sparse: true,  is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*128.0,
            ptx_body: r#"asm volatile("mma.sp.sync.aligned.m16n8k128.row.col.s32.s4.s4.s32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9,%10,%11},{%0,%1,%2,%3},%12,0x0;" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(b2),"r"(b3),"r"(e));"# },
        MmaProbe { name: "sp.m16n8k64.f16.e4m3",       family: "SP-Q", is_sparse: true,  is_fp16_out: true,  ops_per_mma: 2.0*16.0*8.0*64.0,
            ptx_body: r#"asm volatile("mma.sp.sync.aligned.m16n8k64.row.col.f16.e4m3.e4m3.f16 {%0,%1},{%2,%3,%4,%5},{%6,%7,%8,%9},{%0,%1},%10,0x0;" : "+r"(acc[k][0]),"+r"(acc[k][1]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(b2),"r"(b3),"r"(e));"# },
        MmaProbe { name: "sp.m16n8k64.f32.e4m3",       family: "SP-Q", is_sparse: true,  is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*64.0,
            ptx_body: r#"asm volatile("mma.sp.sync.aligned.m16n8k64.row.col.f32.e4m3.e4m3.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9,%10,%11},{%0,%1,%2,%3},%12,0x0;" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(b2),"r"(b3),"r"(e));"# },
        // Experimental / Blackwell-only boundary checks (expected to fail on sm_89)
        MmaProbe { name: "m16n8k64.f32.e2m1.e2m1",     family: "EXP",  is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*64.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k64.row.col.f32.e2m1.e2m1.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.f32.e2m3.e2m3",     family: "EXP",  is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.f32.e2m3.e2m3.f32 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1));"# },
        MmaProbe { name: "m16n8k32.f32.e4m3.ue8m0",    family: "EXP",  is_sparse: false, is_fp16_out: false, ops_per_mma: 2.0*16.0*8.0*32.0,
            ptx_body: r#"asm volatile("mma.sync.aligned.m16n8k32.row.col.f32.kind::mxf8f6f4.block_scale.scale_vec::1X.e4m3.e4m3.f32.ue8m0 {%0,%1,%2,%3},{%4,%5,%6,%7},{%8,%9},{%0,%1,%2,%3},{%10},{0,0},{%11},{0,0};" : "+r"(acc[k][0]),"+r"(acc[k][1]),"+r"(acc[k][2]),"+r"(acc[k][3]) : "r"(a0),"r"(a1),"r"(a2),"r"(a3),"r"(b0),"r"(b1),"r"(a0),"r"(b0));"# },
    ];

    let d_out = ctx.alloc(256)?;
    let ev_s = ctx.create_event()?;
    let ev_e = ctx.create_event()?;
    let grid = 264u32; // 66 SMs * 4 CTAs/SM
    let iters = 1024i32;

    let nvcuda = unsafe { Library::new(r"C:\Windows\System32\nvcuda.dll").map_err(|e| e.to_string())? };
    let cu_load_data: unsafe extern "C" fn(*mut spark_cuda::cuda::CuModule, *const c_void) -> c_int =
        unsafe { *nvcuda.get(b"cuModuleLoadData\0").map_err(|e| e.to_string())? };
    let load_cubin = |img: &[u8]| -> Result<spark_cuda::cuda::CuModule, String> {
        let mut m: spark_cuda::cuda::CuModule = ptr::null_mut();
        let rc = unsafe { cu_load_data(&mut m, img.as_ptr().cast()) };
        if rc != 0 { Err(format!("cuModuleLoadData rc={rc}")) } else { Ok(m) }
    };

    println!("[1] SM89 Tensor Core MMA Matrix (real cubin compile + execution + 128-bit SASS opcode fingerprint):");
    println!("  {:30} {:5} {:6} {:10} {:8} {:6} {:8} {}",
             "Instruction", "Fam", "Status", "TOPS/TF", "Inst/MMA", "HotOp", "Regs/Sp", "Details");
    println!("  {}", "-".repeat(100));

    for p in &probes {
        let src = build_mma_bench_src(p.ptx_body, p.is_fp16_out, p.is_sparse);
        match nvrtc.compile_cubin(&src, "probe.cu", &arch) {
            Err(e) => {
                println!("  {:30} {:5} {:6} {:10} {:8} {:6} {:8} {}",
                         p.name, p.family, "REJ", "-", "-", "-", "-", e);
            }
            Ok(cubin) => {
                // Measure SASS expansion: diff between 32 MMAs and 16 MMAs in separate minimal kernel
                let inst_per_mma = match (
                    nvrtc.compile_cubin(&build_diff_src(16, p.ptx_body, p.is_fp16_out, p.is_sparse), "d16.cu", &arch),
                    nvrtc.compile_cubin(&build_diff_src(32, p.ptx_body, p.is_fp16_out, p.is_sparse), "d32.cu", &arch),
                ) {
                    (Ok(c16), Ok(c32)) => {
                        match (extract_kernel_text(&c16, "diff_mma"), extract_kernel_text(&c32, "diff_mma")) {
                            (Some(t16), Some(t32)) => {
                                let n16 = t16.chunks_exact(16).filter(|c| (read_u64(c, 0) & 0x0FFFu64) != 0x918).count();
                                let n32 = t32.chunks_exact(16).filter(|c| (read_u64(c, 0) & 0x0FFFu64) != 0x918).count();
                                let hot = find_hot_op(t32, 16).map(|(op, cnt, _, _)| format!("0x{op:03x}x{cnt}")).unwrap_or_else(|| "none".into());
                                (format!("{:.2}", (n32 as f64 - n16 as f64) / 16.0), hot)
                            }
                            _ => ("n/a".into(), "n/a".into()),
                        }
                    }
                    _ => ("n/a".into(), "n/a".into()),
                };
                match load_cubin(&cubin) {
                    Err(e) => {
                        println!("  {:30} {:5} {:6} {:10} {:8} {:6} {:8} load fail: {e}",
                                 p.name, p.family, "LOAD?", "-", inst_per_mma.0, inst_per_mma.1, "-");
                    }
                    Ok(m) => {
                        let kf = ctx.get_fn(m, "probe_mma")?;
                        let (regs, spill, _smem) = ctx.func_stats(kf).unwrap_or((-1, -1, -1));
                        let mut it = iters;
                        let launch_res = ctx.launch(kf, (grid, 1, 1), (256, 1, 1), 0, &mut [
                            (&d_out as *const u64) as *mut c_void, (&mut it as *mut i32) as *mut c_void,
                        ]).and_then(|_| ctx.sync());
                        if let Err(e) = launch_res {
                            println!("  {:30} {:5} {:6} {:10} {:8} {:6} r={regs:2}/{spill:2} run fail: {e}",
                                     p.name, p.family, "EXEC?", "-", inst_per_mma.0, inst_per_mma.1);
                            ctx.unload_module(m);
                            continue;
                        }
                        ctx.record_event(ev_s)?;
                        for _ in 0..5 {
                            let mut it2 = iters;
                            ctx.launch(kf, (grid, 1, 1), (256, 1, 1), 0, &mut [
                                (&d_out as *const u64) as *mut c_void, (&mut it2 as *mut i32) as *mut c_void,
                            ])?;
                        }
                        ctx.record_event(ev_e)?;
                        ctx.sync()?;
                        let ms = ctx.elapsed_ms(ev_s, ev_e)? as f64 / 5.0;
                        let warps = (grid * 8) as f64;
                        let tops = (warps * (iters as f64) * 8.0 * p.ops_per_mma) / (ms * 1e9);
                        let note = if p.is_sparse { "dense-equiv (2:4)" } else { "dense" };
                        println!("  {:30} {:5} {:6} {:7.1}    {:>6}   {:>8} r={regs:2}/{spill:2} {ms:.3}ms ({note})",
                                 p.name, p.family, "OK", tops, inst_per_mma.0, inst_per_mma.1);
                        ctx.unload_module(m);
                    }
                }
            }
        }
    }

    // [2] Real SM89 SASS instruction count audit for FP4 decoders (diff 16 calls vs 0 calls!)
    println!("\n[2] Real SM89 CUBIN 128-bit SASS Count for FP4 Decoders (diff 16 vs 0 chained calls, post-ptxas!):");
    for (label, call_expr) in [
        ("fp4x4_to_s8x4_v1  (packed C)",     "x = fp4x4_to_s8x4_v1(x ^ (uint32_t)k);"),
        ("fp4x4_to_s8x4_lop3 (packed LOP3)", "x = fp4x4_to_s8x4_lop3(x ^ (uint32_t)k);"),
        ("fp4x4_to_e4m3x4 (packed 1xPRMT)",  "x = fp4x4_to_e4m3x4(x ^ (uint32_t)k);"),
        ("fp4x4_to_s8x4_bytealigned",        "x = fp4x4_to_s8x4_bytealigned(x ^ (uint32_t)k);"),
        ("fp4x4_to_s8x4_signsep (pre-sep)",  "x = fp4x4_to_s8x4_signsep(x ^ (uint32_t)k, m);"),
    ] {
        let mk = |n: usize| -> String {
            let mut body = String::new();
            for k in 0..n { body.push_str(&call_expr.replace("(uint32_t)k", &format!("{}u", k + 1))); body.push('\n'); }
            format!(r#"{HDR}{DECODE_HELPERS}
extern "C" __global__ void dec_bench(const uint32_t* in, const uint32_t* mask, uint32_t* out) {{
    uint32_t x = in[0]; uint32_t m = mask[0];
    {body}
    out[0] = x;
}}"#)
        };
        let c0 = nvrtc.compile_cubin(&mk(0), "d0.cu", &arch)?;
        let c16 = nvrtc.compile_cubin(&mk(16), "d16.cu", &arch)?;
        let t0 = extract_kernel_text(&c0, "dec_bench").ok_or("missing .text.dec_bench 0")?;
        let t16 = extract_kernel_text(&c16, "dec_bench").ok_or("missing .text.dec_bench 16")?;
        let n0 = t0.chunks_exact(16).filter(|c| (read_u64(c, 0) & 0x0FFFu64) != 0x918).count();
        let n16 = t16.chunks_exact(16).filter(|c| (read_u64(c, 0) & 0x0FFFu64) != 0x918).count();
        let hist = sass_op_hist(t16);
        let top_ops: Vec<String> = hist.iter().take(5).map(|(op, c)| format!("0x{op:03x}:{c}")).collect();
        println!("  {:36}: {:5.2} SASS inst / 4-nib  (total={n16:3}, base={n0:2}) | top opcodes: {}",
                 label, (n16 as f64 - n0 as f64) / 16.0, top_ops.join(" "));
    }

    // [3] Probe extra SM89 FP8/FP4 cvt instructions
    println!("\n[3] SM89 Conversion Instruction Support Probes:");
    for (label, code) in [
        ("cvt.rn.f16x2.e4m3x2",        r#"asm volatile("cvt.rn.f16x2.e4m3x2 %0, %1;" : "=r"(y) : "h"(h));"#),
        ("cvt.rn.f16x2.e5m2x2",        r#"asm volatile("cvt.rn.f16x2.e5m2x2 %0, %1;" : "=r"(y) : "h"(h));"#),
        ("cvt.rn.satfinite.e4m3x2.f32",r#"asm volatile("cvt.rn.satfinite.e4m3x2.f32 %0, %1, %2;" : "=h"(ho) : "f"(f0), "f"(f1));"#),
        ("cvt.rn.satfinite.e4m3x2.f16x2",r#"asm volatile("cvt.rn.satfinite.e4m3x2.f16x2 %0, %1;" : "=h"(ho) : "r"(y));"#),
        ("cvt.rn.satfinite.e2m1x2.f32",r#"asm volatile("cvt.rn.satfinite.e2m1x2.f32 %0, %1, %2;" : "=h"(ho) : "f"(f0), "f"(f1));"#),
        ("cvt.rn.f16x2.e2m1x2",        r#"asm volatile("cvt.rn.f16x2.e2m1x2 %0, %1;" : "=r"(y) : "h"(h));"#),
        ("cvt.rn.satfinite.e2m3x2.f32",r#"asm volatile("cvt.rn.satfinite.e2m3x2.f32 %0, %1, %2;" : "=h"(ho) : "f"(f0), "f"(f1));"#),
        ("prmt.b32.f4e",               r#"asm volatile("prmt.b32.f4e %0, %1, %2, %3;" : "=r"(y) : "r"(x), "r"(x^1), "r"(0x3210u));"#),
    ] {
        let src = format!(r#"{HDR}
extern "C" __global__ void cvt_p(uint32_t* out, uint32_t x, uint16_t h, float f0, float f1) {{
    uint32_t y = x; uint16_t ho = h;
    {code}
    out[0] = y ^ (uint32_t)ho;
}}"#);
        match nvrtc.compile_cubin(&src, "cvt.cu", &arch) {
            Ok(cubin) => {
                let sz = extract_kernel_text(&cubin, "cvt_p").map(|t| t.len() / 16).unwrap_or(0);
                println!("  {:32}: SUPPORTED (cubin .text={sz} words)", label);
            }
            Err(e) => {
                println!("  {:32}: REJECTED ({e})", label);
            }
        }
    }

    ctx.free(d_out);
    Ok(())
}
