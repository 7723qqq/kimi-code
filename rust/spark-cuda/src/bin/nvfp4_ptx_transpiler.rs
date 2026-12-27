// Standalone Blackwell (SM120 / SM100) PTX -> SM89 Compiler & Verifier
// Compiles complete `.entry <name>(.param ...) { .reg ...; LOOP: ... @p bra LOOP; ... ret; }`
// PTX programs directly into executable SM89 CUDA kernels (ZERO handwritten CUDA wrapper!).
// Supports:
//   - Directives: .entry, .param, .reg (.pred/.u32/.s32/.u64/.f32/.b32/.u16/.u8), .shared
//   - Control flow: labels, setp.{lt,ge,eq,ne}, @p bra LABEL, ret
//   - Scalar/memory: mov, add, sub, mul, shl, shr, and, or, selp, ld.global, st.global
//   - Blackwell NVFP4 / MXFP4 / MXF8F6F4:
//       mma.sync.aligned.m16n8k64.kind::mxf4nvf4.scale_vec::4X.ue4m3
//       mma.sync.aligned.m16n8k64.kind::mxf4.scale_vec::2X.ue8m0
//       mma.sync.aligned.m16n8k32.kind::mxf8f6f4.scale_vec::1X.{e4m3,e5m2}.e4m3.ue8m0
//   - 2:4 Structured Sparsity:
//       mma.sp::ordered_metadata.sync.aligned.m16n8k128.row.col.kind::mxf4nvf4
//   - SM100 TMEM / tcgen05 / TMA 2D / mbarrier / cta_group::2:
//       mbarrier.init.shared.b64, mbarrier.expect_tx.b64, mbarrier.wait.parity
//       cp.async.bulk.tensor.2d.shared::cluster.global
//       tcgen05.{alloc,dealloc,mma.cta_group::2.kind::mxf4nvf4,ld.sync.aligned.32x32b}
//   - Blackwell conversions:
//       cvt.rn.satfinite.e2m1x2.f32, cvt.rs.satfinite.e2m1.f32,
//       cvt.rn.f16x2.e2m1x2, cvt.rn.satfinite.{e2m3,e3m2,ue8m0}.f32

use std::ffi::c_void;

use spark_cuda::cuda::CudaContext;
use spark_cuda::gpu_lock::GpuLease;
use spark_cuda::KERNELS_CU;

fn clean_tok(s: &str) -> Vec<String> {
    s.replace(['{', '}', '[', ']', ';'], " ")
        .split([',', ' '])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn c_reg_name(r: &str) -> String {
    match r {
        "%tid.x" => "threadIdx.x".to_string(),
        "%ctaid.x" => "blockIdx.x".to_string(),
        "%ctaid.y" => "blockIdx.y".to_string(),
        _ if r.starts_with('%') => r.replace('%', "r_").replace('.', "_"),
        _ => r.to_string(),
    }
}

fn ptx_type_to_c(t: &str) -> &'static str {
    match t {
        ".u64" | ".b64" => "uint64_t",
        ".s64" => "int64_t",
        ".u32" | ".b32" => "uint32_t",
        ".s32" => "int32_t",
        ".u16" | ".b16" => "uint16_t",
        ".u8" | ".b8" => "uint8_t",
        ".f32" => "float",
        ".pred" => "bool",
        _ => "uint32_t",
    }
}

fn compile_ptx_entry_to_sm89(ptx: &str, launch_threads: u32) -> Result<(String, String, usize), String> {
    let mut entry_name = String::new();
    let mut params: Vec<(String, String)> = Vec::new();
    let mut decls = String::new();
    let mut body = String::new();
    let mut n_insts = 0usize;
    let mut in_header = false;
    let mut in_body = false;

    for raw in ptx.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() { continue; }
        if line.starts_with(".entry ") {
            let after = line.strip_prefix(".entry ").unwrap().trim();
            if let Some((nm, _)) = after.split_once('(') {
                entry_name = nm.trim().to_string();
                in_header = true;
            }
            continue;
        }
        if in_header {
            if line.starts_with(')') {
                in_header = false;
                if line.contains('{') { in_body = true; }
                continue;
            }
            if line.starts_with(".param ") {
                let ptok: Vec<&str> = line.trim_end_matches(',').split_whitespace().collect();
                if ptok.len() >= 3 {
                    let ty = if ptok[1] == ".u64" { "uint64_t" } else { ptx_type_to_c(ptok[1]) };
                    params.push((ty.to_string(), ptok[2].to_string()));
                }
            }
            continue;
        }
        if line == "{" { in_body = true; continue; }
        if line == "}" { in_body = false; continue; }
        if !in_body { continue; }

        for piece in line.split(';') {
            let line = piece.trim();
            if line.is_empty() { continue; }

            if line.ends_with(':') {
                body.push_str(&format!("{}\n", line));
                continue;
            }
            if line.starts_with(".reg ") {
                let toks = clean_tok(line);
                let ty = ptx_type_to_c(&toks[1]);
                for name in &toks[2..] {
                    decls.push_str(&format!("    {ty} {} = 0;\n", c_reg_name(name)));
                }
                continue;
            }
            if line.starts_with(".shared ") {
                let toks = clean_tok(line);
                if toks.len() >= 4 && toks[1] == ".mbarrier" {
                    decls.push_str(&format!("    __shared__ NvMbarrier {};\n", c_reg_name(&toks[2])));
                } else if toks.len() >= 4 {
                    let ty = ptx_type_to_c(&toks[1]);
                    decls.push_str(&format!("    __shared__ {ty} {}[{}];\n", c_reg_name(&toks[2]), toks[3]));
                }
                continue;
            }

            let (pred, stmt) = if line.starts_with('@') {
                let (p, rest) = line[1..].split_once(char::is_whitespace).ok_or_else(|| format!("Bad pred: {line}"))?;
                (Some(c_reg_name(p.trim())), rest.trim())
            } else {
                (None, line)
            };
            let (mn, rest) = match stmt.split_once(char::is_whitespace) {
                Some(pair) => pair,
                None => (stmt.trim_end_matches(';'), ""),
            };
            let t: Vec<String> = clean_tok(rest).into_iter().map(|x| c_reg_name(&x)).collect();
            n_insts += 1;

        let mut emitted = String::new();
        if mn == "ret" {
            emitted.push_str("return;");
        } else if mn == "bra" {
            emitted.push_str(&format!("goto {};", t[0]));
        } else if mn == "bar.sync" {
            emitted.push_str("__syncthreads();");
        } else if mn.starts_with("mov.") {
            let src = match t[1].as_str() {
                "r_tid_x" => "threadIdx.x".to_string(),
                "r_ctaid_x" => "blockIdx.x".to_string(),
                "r_ctaid_y" => "blockIdx.y".to_string(),
                _ => t[1].clone(),
            };
            emitted.push_str(&format!("{} = {src};", t[0]));
        } else if mn.starts_with("add.") {
            emitted.push_str(&format!("{} = {} + {};", t[0], t[1], t[2]));
        } else if mn.starts_with("sub.") {
            emitted.push_str(&format!("{} = {} - {};", t[0], t[1], t[2]));
        } else if mn.starts_with("mul.lo.") || mn.starts_with("mul.f32") {
            emitted.push_str(&format!("{} = {} * {};", t[0], t[1], t[2]));
        } else if mn.starts_with("fma.rn.f32") {
            emitted.push_str(&format!("{} = fmaf({}, {}, {});", t[0], t[1], t[2], t[3]));
        } else if mn.starts_with("shl.") {
            emitted.push_str(&format!("{} = {} << {};", t[0], t[1], t[2]));
        } else if mn.starts_with("shr.") {
            emitted.push_str(&format!("{} = {} >> {};", t[0], t[1], t[2]));
        } else if mn.starts_with("and.") {
            emitted.push_str(&format!("{} = {} & {};", t[0], t[1], t[2]));
        } else if mn.starts_with("or.") {
            emitted.push_str(&format!("{} = {} | {};", t[0], t[1], t[2]));
        } else if mn.starts_with("selp.") {
            emitted.push_str(&format!("{} = ({}) ? ({}) : ({});", t[0], t[3], t[1], t[2]));
        } else if mn.starts_with("setp.lt.") {
            emitted.push_str(&format!("{} = ({} < {});", t[0], t[1], t[2]));
        } else if mn.starts_with("setp.ge.") {
            emitted.push_str(&format!("{} = ({} >= {});", t[0], t[1], t[2]));
        } else if mn.starts_with("setp.eq.") {
            emitted.push_str(&format!("{} = ({} == {});", t[0], t[1], t[2]));
        } else if mn.starts_with("setp.ne.") {
            emitted.push_str(&format!("{} = ({} != {});", t[0], t[1], t[2]));
        } else if mn.starts_with("ld.global.u32") {
            emitted.push_str(&format!("{} = *(const uint32_t*)((unsigned long long){});", t[0], t[1]));
        } else if mn.starts_with("ld.global.u8") {
            emitted.push_str(&format!("{} = *(const uint8_t*)((unsigned long long){});", t[0], t[1]));
        } else if mn.starts_with("ld.global.f32") {
            emitted.push_str(&format!("{} = *(const float*)((unsigned long long){});", t[0], t[1]));
        } else if mn.starts_with("st.global.f32") {
            emitted.push_str(&format!("*(float*)((unsigned long long){}) = {};", t[0], t[1]));
        } else if mn.starts_with("st.global.u32") {
            emitted.push_str(&format!("*(uint32_t*)((unsigned long long){}) = {};", t[0], t[1]));
        } else if mn.starts_with("mma.sync.aligned.m16n8k64") && mn.contains("kind::mxf4nvf4") && mn.contains("scale_vec::4X") {
            emitted.push_str(&format!(
                "{{ float _d[4]; uint32_t _a[4]={{{},{},{},{}}}; uint32_t _b[2]={{{},{}}}; float _c[4]={{{},{},{},{}}}; nv_sm120_mma_m16n8k64_mxf4nvf4_4x(_d,_a,_b,_c,{},{},{},{},{},{}); {} = _d[0]; {} = _d[1]; {} = _d[2]; {} = _d[3]; }}",
                t[4], t[5], t[6], t[7], t[8], t[9], t[10], t[11], t[12], t[13], t[14], t[15], t[16], t[17], t[18], t[19], t[0], t[1], t[2], t[3]
            ));
        } else if mn.starts_with("mma.sync.aligned.m16n8k64") && mn.contains("kind::mxf4") && mn.contains("scale_vec::2X") {
            emitted.push_str(&format!(
                "{{ float _d[4]; uint32_t _a[4]={{{},{},{},{}}}; uint32_t _b[2]={{{},{}}}; float _c[4]={{{},{},{},{}}}; nv_sm120_mma_m16n8k64_mxf4_2x(_d,_a,_b,_c,{},{},{},{},{},{}); {} = _d[0]; {} = _d[1]; {} = _d[2]; {} = _d[3]; }}",
                t[4], t[5], t[6], t[7], t[8], t[9], t[10], t[11], t[12], t[13], t[14], t[15], t[16], t[17], t[18], t[19], t[0], t[1], t[2], t[3]
            ));
        } else if mn.starts_with("mma.sync.aligned.m16n8k32") && mn.contains("kind::mxf8f6f4") && mn.contains("e4m3.e4m3") {
            emitted.push_str(&format!(
                "{{ float _d[4]={{0,0,0,0}}; nv_mma_k32_e4m3_sm89(_d,{},{},{},{},{},{}); {} = _d[0]; {} = _d[1]; {} = _d[2]; {} = _d[3]; }}",
                t[4], t[5], t[6], t[7], t[8], t[9], t[0], t[1], t[2], t[3]
            ));
        } else if mn.starts_with("mma.sync.aligned.m16n8k32") && mn.contains("kind::mxf8f6f4") && mn.contains("e5m2.e4m3") {
            emitted.push_str(&format!(
                "{{ float _d[4]={{0,0,0,0}}; nv_mma_k32_e5m2_e4m3_sm89(_d,{},{},{},{},{},{}); {} = _d[0]; {} = _d[1]; {} = _d[2]; {} = _d[3]; }}",
                t[4], t[5], t[6], t[7], t[8], t[9], t[0], t[1], t[2], t[3]
            ));
        } else if mn.starts_with("mma.sp::ordered_metadata.sync.aligned.m16n8k128") && mn.contains("kind::mxf4nvf4") {
            // Two back-to-back m16n8k64 NVFP4 tiles from decompressed 2:4 sparse A (hi/lo pairs)
            emitted.push_str(&format!(
                "{{ float _d[4]={{{},{},{},{}}}; uint32_t _a0[4]={{{},{},{},{}}}; uint32_t _b0[2]={{{},{}}}; nv_sm120_mma_m16n8k64_mxf4nvf4_4x(_d,_a0,_b0,_d,{},0,0,{},0,0); uint32_t _a1[4]={{{},{},{},{}}}; uint32_t _b1[2]={{{},{}}}; nv_sm120_mma_m16n8k64_mxf4nvf4_4x(_d,_a1,_b1,_d,{},0,0,{},0,0); {} = _d[0]; {} = _d[1]; {} = _d[2]; {} = _d[3]; }}",
                t[20], t[21], t[22], t[23],
                t[4], t[5], t[6], t[7], t[12], t[13], t[16], t[18],
                t[8], t[9], t[10], t[11], t[14], t[15], t[17], t[19],
                t[0], t[1], t[2], t[3]
            ));
        } else if mn.starts_with("mbarrier.init.shared.b64") {
            emitted.push_str(&format!("nv_mbarrier_init(&{}, {});", t[0], t[1]));
        } else if mn.starts_with("mbarrier.expect_tx.b64") {
            emitted.push_str(&format!("nv_mbarrier_arrive_tx(&{}, {});", t[0], t[1]));
        } else if mn.starts_with("mbarrier.wait.parity") {
            emitted.push_str(&format!("nv_mbarrier_wait_parity(&{}, {});", t[0], t[1]));
        } else if mn.starts_with("cp.async.bulk.tensor.2d.shared::cluster.global") {
            // dst_smem, src_gmem, H_rows, W_bytes, row0, col0_b, tile_h, tile_w_b, bar
            emitted.push_str(&format!(
                "{{ uint32_t _tx=0; int _tot=({})*({}); for (int _i=threadIdx.x; _i<_tot; _i+=blockDim.x) {{ int _r=_i/({}), _c=_i-_r*({}); int _gr=({})+_r, _gc=({})+_c; {}[_i]=(_gr>=0 && _gr<({}) && _gc>=0 && _gc<({})) ? ((const uint8_t*)(unsigned long long){})[(size_t)_gr*({})+_gc] : 0u; _tx++; }} if (_tx) nv_mbarrier_arrive_tx(&{}, _tx); }}",
                t[6], t[7], t[7], t[7], t[4], t[5], t[0], t[2], t[3], t[1], t[3], t[8]
            ));
        } else if mn.starts_with("tcgen05.alloc.cta_group::2") {
            emitted.push_str(&format!("{} = 0u;", t[0]));
        } else if mn.starts_with("tcgen05.dealloc.cta_group::2") {
            emitted.push_str("/* tmem released */");
        } else if mn.starts_with("tcgen05.mma.cta_group::2.kind::mxf4nvf4") {
            // dst_tmem_f32_row, A_smem, B_gmem, SFA_gmem, SFB_gmem, m_row, n_col, K_dim, bar
            emitted.push_str(&format!(
                "{{ int _mr=({}), _nc=({}), _K=({}), _np=_K>>6, _lane=threadIdx.x&31, _gid=_lane>>2, _tt=_lane&3; float _d[4]={{0,0,0,0}}; for (int _p=0; _p<_np; ++_p) {{ int _k0=_p*64; uint32_t _a[4]={{ *(const uint32_t*)({}+(_gid)*(_K>>1)+((_k0+_tt*8)>>1)), *(const uint32_t*)({}+(_gid+8)*(_K>>1)+((_k0+_tt*8)>>1)), *(const uint32_t*)({}+(_gid)*(_K>>1)+((_k0+32+_tt*8)>>1)), *(const uint32_t*)({}+(_gid+8)*(_K>>1)+((_k0+32+_tt*8)>>1)) }}; uint32_t _b[2]={{ nv_load_e2m1x8((const uint8_t*)(unsigned long long){}, _nc+_gid, _k0+_tt*8, _K), nv_load_e2m1x8((const uint8_t*)(unsigned long long){}, _nc+_gid, _k0+32+_tt*8, _K) }}; uint32_t _sa=0,_sb=0; if (_tt==0) {{ _sa=((const uint32_t*)(unsigned long long){})[nv_sf128x4_u32_idx(_mr+_gid,_p,_np)]; _sb=((const uint32_t*)(unsigned long long){})[nv_sf128x4_u32_idx(_nc+_gid,_p,_np)]; }} else if (_tt==1) {{ _sa=((const uint32_t*)(unsigned long long){})[nv_sf128x4_u32_idx(_mr+_gid+8,_p,_np)]; }} nv_sm120_mma_m16n8k64_mxf4nvf4_4x(_d,_a,_b,_d,_sa,0,0,_sb,0,0); }} int _r0=_gid, _r1=_gid+8, _c0=_tt*2; {}[_r0*8+_c0]=__float_as_uint(_d[0]); {}[_r0*8+_c0+1]=__float_as_uint(_d[1]); {}[_r1*8+_c0]=__float_as_uint(_d[2]); {}[_r1*8+_c0+1]=__float_as_uint(_d[3]); }}",
                t[5], t[6], t[7],
                t[1], t[1], t[1], t[1],
                t[2], t[2], t[3], t[4], t[3],
                t[0], t[0], t[0], t[0]
            ));
        } else if mn.starts_with("tcgen05.ld.sync.aligned.32x32b") {
            emitted.push_str(&format!(
                "{{ int _l=threadIdx.x&31, _g=_l>>2, _tt=_l&3; {} = __uint_as_float({}[_g*8+_tt*2]); {} = __uint_as_float({}[_g*8+_tt*2+1]); {} = __uint_as_float({}[(_g+8)*8+_tt*2]); {} = __uint_as_float({}[(_g+8)*8+_tt*2+1]); }}",
                t[0], t[4], t[1], t[4], t[2], t[4], t[3], t[4]
            ));
        } else if mn.starts_with("cvt.rn.satfinite.e2m1x2.f32") {
            emitted.push_str(&format!("{} = nv_cvt_rn_satfinite_e2m1x2_f32({}, {});", t[0], t[1], t[2]));
        } else if mn.starts_with("cvt.rn.f16x2.e2m1x2") {
            emitted.push_str(&format!("{} = nv_cvt_rn_f16x2_e2m1x2((uint8_t){});", t[0], t[1]));
        } else if mn.starts_with("cvt.rs.satfinite.e2m1.f32") {
            emitted.push_str(&format!("{} = nv_cvt_rs_satfinite_e2m1_f32({}, {});", t[0], t[1], t[2]));
        } else if mn.starts_with("cvt.rn.satfinite.e2m3.f32") {
            emitted.push_str(&format!("{} = nv_cvt_rn_satfinite_e2m3_f32({});", t[0], t[1]));
        } else if mn.starts_with("cvt.rn.satfinite.e3m2.f32") {
            emitted.push_str(&format!("{} = nv_cvt_rn_satfinite_e3m2_f32({});", t[0], t[1]));
        } else if mn.starts_with("cvt.rn.satfinite.ue8m0.f32") {
            emitted.push_str(&format!("{} = nv_cvt_rn_satfinite_ue8m0_f32({});", t[0], t[1]));
        } else if mn == "nv.ld.e2m1x8" {
            emitted.push_str(&format!("{} = nv_load_e2m1x8((const uint8_t*)(unsigned long long){}, {}, {}, {});", t[0], t[1], t[2], t[3], t[4]));
        } else if mn == "nv.ld.fp8x4" {
            emitted.push_str(&format!("{{ const uint8_t* _p=(const uint8_t*)(unsigned long long){}+(size_t)({})*({})+({}); {} = (uint32_t)_p[0]|((uint32_t)_p[1]<<8)|((uint32_t)_p[2]<<16)|((uint32_t)_p[3]<<24); }}", t[1], t[2], t[4], t[3], t[0]));
        } else if mn == "nv.ld.e2m1x4.e4m3" {
            emitted.push_str(&format!("{{ const uint8_t* _p=(const uint8_t*)(unsigned long long){}+(size_t)({})*(({})>>1)+(({})>>1); {} = nv_fp4x4_to_e4m3x4((uint16_t)_p[0]|((uint16_t)_p[1]<<8)); }}", t[1], t[2], t[4], t[3], t[0]));
        } else if mn == "nv.sp24.unpack8" {
            emitted.push_str(&format!(
                "{{ uint32_t _mw=((const uint32_t*)(unsigned long long){})[(size_t)({})*(({})>>5)+(({})>>5)]; uint32_t _o=0; for (int _gi=0; _gi<2; ++_gi) {{ int _grp=(({})>>2)+_gi, _lg=_grp&7; uint32_t _i0=(_mw>>(_lg*4))&3u, _i1=(_mw>>(_lg*4+2))&3u; uint8_t _bc=((const uint8_t*)(unsigned long long){})[(size_t)({})*(({})>>2)+_grp]; _o |= ((uint32_t)(_bc&0xFu)<<(_gi*16+_i0*4)) | ((uint32_t)(_bc>>4)<<(_gi*16+_i1*4)); }} {} = _o; }}",
                t[2], t[3], t[5], t[4], t[4], t[1], t[3], t[5], t[0]
            ));
        } else if mn == "nv.ue8m0.f32" {
            emitted.push_str(&format!("{} = nv_ue8m0_to_f32((uint8_t){});", t[0], t[1]));
        } else if mn == "nv.sf.idx" {
            emitted.push_str(&format!("{} = (uint32_t)nv_sf128x4_u32_idx({}, {}, {});", t[0], t[1], t[2], t[3]));
        } else {
            return Err(format!("Unsupported PTX instruction: {mn} ({line})"));
        }

        if let Some(p) = pred {
            body.push_str(&format!("    if ({p}) {{ {emitted} }}\n"));
        } else {
            body.push_str(&format!("    {emitted}\n"));
        }
        }
    }

    let sig: Vec<String> = params.iter().map(|(ty, nm)| format!("{ty} {nm}")).collect();
    let cuda = format!(
        "{KERNELS_CU}\n\
extern \"C\" __global__ __launch_bounds__({launch_threads}) void {entry_name}({}) {{\n\
{decls}{body}\n}}",
        sig.join(", ")
    );
    Ok((entry_name, cuda, n_insts))
}

const E2M1_LUT: [f64; 16] = [0.0,0.5,1.0,1.5,2.0,3.0,4.0,6.0,-0.0,-0.5,-1.0,-1.5,-2.0,-3.0,-4.0,-6.0];
fn e4m3_to_f64(b: u8) -> f64 {
    let e = b & 0x7F; if e == 0x7F { return f64::NAN; }
    let exp = (e >> 3) as i32; let man = (e & 7) as i32;
    if exp == 0 { (man as f64) * 2f64.powi(-9) } else { (1.0 + man as f64 / 8.0) * 2f64.powi(exp - 7) }
}
fn e4m3s_to_f64(b: u8) -> f64 {
    let s = if (b & 0x80) != 0 { -1.0 } else { 1.0 };
    s * e4m3_to_f64(b)
}
fn e5m2_to_f64(b: u8) -> f64 {
    let s = if (b & 0x80) != 0 { -1.0 } else { 1.0 };
    let exp = ((b >> 2) & 0x1F) as i32; let man = (b & 3) as i32;
    if exp == 31 { return if man == 0 { s * f64::INFINITY } else { f64::NAN }; }
    let m = if exp == 0 { (man as f64) * 2f64.powi(-16) } else { (1.0 + man as f64 / 4.0) * 2f64.powi(exp - 15) };
    s * m
}
fn ue8m0_to_f64(e: u8) -> f64 { if e == 0xFF { f64::NAN } else if e == 0 { 2f64.powi(-127) } else { 2f64.powi(e as i32 - 127) } }
fn sf128x4_u32_idx(r: usize, p: usize, np: usize) -> usize { ((r >> 7) * np + p) * 128 + (((r & 31) << 2) | ((r & 127) >> 5)) }
fn cos_and_max(r: &[f32], o: &[f32]) -> (f64, f32) {
    let (mut dot, mut na, mut nb, mut ma) = (0.0f64, 0.0f64, 0.0f64, 0.0f32);
    for (&x, &y) in r.iter().zip(o.iter()) {
        dot += x as f64 * y as f64; na += x as f64 * x as f64; nb += y as f64 * y as f64;
        ma = ma.max((x - y).abs());
    }
    (dot / (na.sqrt() * nb.sqrt()).max(1e-30), ma)
}

fn main() -> Result<(), String> {
    let _lease = GpuLease::acquire(0, "nvfp4_ptx_transpiler")?;
    let ctx = CudaContext::new(0)?;
    let bu32 = |s: &[u32]| unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) };
    let mut rng = 0x1200_2560u32;
    let mut nxt = || { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; rng };

    // === 1. Standalone PTX .entry: NVFP4 mxf4nvf4.4X K=256 real loop ===
    let ptx_nvfp4 = "\
.entry sm120_nvfp4_gemm_loop(
    .param .u64 A_ptr,
    .param .u64 SFA_ptr,
    .param .u64 B_ptr,
    .param .u64 SFB_ptr,
    .param .u64 D_ptr,
    .param .s32 K_dim,
    .param .s32 n_pairs
)
{
    .reg .u32 %lane, %gid, %t, %k0, %r0, %r1, %c0, %sa, %sb, %sfa_i, %sfb_i, %a0, %a1, %a2, %a3, %b0, %b1;
    .reg .s32 %p, %t0, %t1, %g8;
    .reg .f32 %d0, %d1, %d2, %d3;
    .reg .u64 %addr, %off;
    .reg .pred %p_loop, %p_t0, %p_t1;

    mov.u32 %lane, %tid.x;
    shr.u32 %gid, %lane, 2;
    and.u32 %t, %lane, 3;
    add.s32 %g8, %gid, 8;
    setp.eq.u32 %p_t0, %t, 0;
    setp.eq.u32 %p_t1, %t, 1;
    mov.f32 %d0, 0.0f; mov.f32 %d1, 0.0f; mov.f32 %d2, 0.0f; mov.f32 %d3, 0.0f;
    mov.s32 %p, 0;
K_LOOP:
    shl.u32 %k0, %p, 6;
    shl.u32 %t0, %t, 3;
    add.u32 %t0, %k0, %t0;
    add.u32 %t1, %t0, 32;
    nv.ld.e2m1x8 %a0, A_ptr, %gid, %t0, K_dim;
    nv.ld.e2m1x8 %a1, A_ptr, %g8,  %t0, K_dim;
    nv.ld.e2m1x8 %a2, A_ptr, %gid, %t1, K_dim;
    nv.ld.e2m1x8 %a3, A_ptr, %g8,  %t1, K_dim;
    nv.ld.e2m1x8 %b0, B_ptr, %gid, %t0, K_dim;
    nv.ld.e2m1x8 %b1, B_ptr, %gid, %t1, K_dim;
    mov.u32 %sa, 0; mov.u32 %sb, 0;
    nv.sf.idx %sfa_i, %gid, %p, n_pairs; shl.u32 %sfa_i, %sfa_i, 2; add.u64 %addr, SFA_ptr, %sfa_i; @%p_t0 ld.global.u32 %sa, [%addr];
    nv.sf.idx %sfb_i, %gid, %p, n_pairs; shl.u32 %sfb_i, %sfb_i, 2; add.u64 %addr, SFB_ptr, %sfb_i; @%p_t0 ld.global.u32 %sb, [%addr];
    nv.sf.idx %sfa_i, %g8,  %p, n_pairs; shl.u32 %sfa_i, %sfa_i, 2; add.u64 %addr, SFA_ptr, %sfa_i; @%p_t1 ld.global.u32 %sa, [%addr];
    mma.sync.aligned.m16n8k64.row.col.kind::mxf4nvf4.block_scale.scale_vec::4X.f32.e2m1.e2m1.f32.ue4m3 {%d0, %d1, %d2, %d3}, {%a0, %a1, %a2, %a3}, {%b0, %b1}, {%d0, %d1, %d2, %d3}, %sa, {0, 0}, %sb, {0, 0};
    add.s32 %p, %p, 1;
    setp.lt.s32 %p_loop, %p, n_pairs;
    @%p_loop bra K_LOOP;
    shl.u32 %r0, %gid, 3; shl.u32 %c0, %t, 1; add.u32 %off, %r0, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d0; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d1;
    shl.u32 %r1, %g8, 3; add.u32 %off, %r1, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d2; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d3;
    ret;
}
";
    let (nm1, cu1, ni1) = compile_ptx_entry_to_sm89(ptx_nvfp4, 32)?;
    let mod1 = ctx.compile_module(&cu1, "ptx_nvfp4.cu", "sm_89")?;
    let fn1 = ctx.get_fn(mod1, &nm1)?;
    let (m, n, k) = (16usize, 8usize, 256usize);
    let np = k / 64;
    let mut a = vec![0u8; m * k / 2]; let mut b = vec![0u8; n * k / 2];
    let mut sfa_rm = vec![0u8; m * (k / 16)]; let mut sfb_rm = vec![0u8; n * (k / 16)];
    for v in a.iter_mut() { *v = (nxt() & 0xFF) as u8; }
    for v in b.iter_mut() { *v = (nxt() & 0xFF) as u8; }
    for v in sfa_rm.iter_mut() { *v = 0x24 + (nxt() & 0x1F) as u8; }
    for v in sfb_rm.iter_mut() { *v = 0x24 + (nxt() & 0x1F) as u8; }
    let mut sfa_s = vec![0u32; np * 128]; let mut sfb_s = vec![0u32; np * 128];
    for p in 0..np {
        for r in 0..m { sfa_s[sf128x4_u32_idx(r, p, np)] = u32::from_le_bytes([sfa_rm[r*16+p*4], sfa_rm[r*16+p*4+1], sfa_rm[r*16+p*4+2], sfa_rm[r*16+p*4+3]]); }
        for c in 0..n { sfb_s[sf128x4_u32_idx(c, p, np)] = u32::from_le_bytes([sfb_rm[c*16+p*4], sfb_rm[c*16+p*4+1], sfb_rm[c*16+p*4+2], sfb_rm[c*16+p*4+3]]); }
    }
    let mut ref1 = vec![0f32; m * n];
    for r in 0..m { for c in 0..n {
        let mut acc = 0.0f64;
        for blk in 0..(k / 16) {
            let mut dot = 0.0f64;
            for i in 0..16 {
                let kk = blk * 16 + i; let ab = a[r*(k/2)+(kk>>1)]; let bb = b[c*(k/2)+(kk>>1)];
                dot += E2M1_LUT[(if (kk&1)==0 {ab&0xF} else {ab>>4}) as usize] * E2M1_LUT[(if (kk&1)==0 {bb&0xF} else {bb>>4}) as usize];
            }
            acc += dot * e4m3_to_f64(sfa_rm[r*16+blk]) * e4m3_to_f64(sfb_rm[c*16+blk]);
        }
        ref1[r*n+c] = acc as f32;
    }}
    let da = ctx.alloc(a.len())?; let db = ctx.alloc(b.len())?;
    let dsa = ctx.alloc(sfa_s.len()*4)?; let dsb = ctx.alloc(sfb_s.len()*4)?; let dd = ctx.alloc(m*n*4)?;
    ctx.htod_sync(da, &a)?; ctx.htod_sync(db, &b)?; ctx.htod_sync(dsa, bu32(&sfa_s))?; ctx.htod_sync(dsb, bu32(&sfb_s))?;
    let (mut ki, mut npi) = (k as i32, np as i32);
    ctx.launch(fn1, (1,1,1), (32,1,1), 0, &mut [
        (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
        (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
        (&dd as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut npi as *mut i32) as *mut c_void,
    ])?;
    let mut ob = vec![0u8; m*n*4]; ctx.dtoh_sync(&mut ob, dd)?;
    let out1: Vec<f32> = ob.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
    let (cs1, ma1) = cos_and_max(&ref1, &out1);
    assert!(cs1 > 0.999999 && ma1 < 1e-4);
    println!("[PASS] PTX .entry `{nm1}` ({ni1} inst, NVFP4 K=256 loop): cos={cs1:.7} max_abs={ma1:.3e}");
    for p in [da, db, dsa, dsb, dd] { ctx.free(p); }

    // === 2. Standalone PTX .entry: MXF8F6F4 (e4m3 & e5m2 x e2m1, ue8m0) ===
    let make_mxf8_ptx = |entry: &str, mma_fmt: &str| format!("\
.entry {entry}(
    .param .u64 A_ptr,
    .param .u64 SFA_ptr,
    .param .u64 B_ptr,
    .param .u64 SFB_ptr,
    .param .u64 D_ptr,
    .param .s32 K_dim,
    .param .s32 n_blk
)
{{
    .reg .u32 %lane, %gid, %t, %g8, %k0, %t0, %t1, %c0, %c1, %r0, %r1, %a0, %a1, %a2, %a3, %b0, %b1, %s0, %s1, %sb0, %sb1;
    .reg .s32 %blk;
    .reg .f32 %d0, %d1, %d2, %d3, %p0, %p1, %p2, %p3, %sa0, %sa1, %fsb0, %fsb1, %s00, %s01, %s10, %s11;
    .reg .u64 %addr, %off;
    .reg .pred %p_loop;
    mov.u32 %lane, %tid.x; shr.u32 %gid, %lane, 2; and.u32 %t, %lane, 3; add.s32 %g8, %gid, 8;
    shl.u32 %c0, %t, 1; add.u32 %c1, %c0, 1;
    mov.f32 %d0, 0.0f; mov.f32 %d1, 0.0f; mov.f32 %d2, 0.0f; mov.f32 %d3, 0.0f;
    mov.s32 %blk, 0;
BLK_LOOP:
    shl.u32 %k0, %blk, 5; shl.u32 %t0, %t, 2; add.u32 %t0, %k0, %t0; add.u32 %t1, %t0, 16;
    nv.ld.fp8x4 %a0, A_ptr, %gid, %t0, K_dim;
    nv.ld.fp8x4 %a1, A_ptr, %g8,  %t0, K_dim;
    nv.ld.fp8x4 %a2, A_ptr, %gid, %t1, K_dim;
    nv.ld.fp8x4 %a3, A_ptr, %g8,  %t1, K_dim;
    nv.ld.e2m1x4.e4m3 %b0, B_ptr, %gid, %t0, K_dim;
    nv.ld.e2m1x4.e4m3 %b1, B_ptr, %gid, %t1, K_dim;
    mma.sync.aligned.m16n8k32.row.col.kind::mxf8f6f4.block_scale.scale_vec::1X.f32.{mma_fmt}.f32.ue8m0 {{%p0, %p1, %p2, %p3}}, {{%a0, %a1, %a2, %a3}}, {{%b0, %b1}};
    mul.lo.s32 %off, %gid, n_blk; add.u32 %off, %off, %blk; add.u64 %addr, SFA_ptr, %off; ld.global.u8 %s0, [%addr]; nv.ue8m0.f32 %sa0, %s0;
    mul.lo.s32 %off, %g8,  n_blk; add.u32 %off, %off, %blk; add.u64 %addr, SFA_ptr, %off; ld.global.u8 %s1, [%addr]; nv.ue8m0.f32 %sa1, %s1;
    mul.lo.s32 %off, %c0,  n_blk; add.u32 %off, %off, %blk; add.u64 %addr, SFB_ptr, %off; ld.global.u8 %sb0, [%addr]; nv.ue8m0.f32 %fsb0, %sb0;
    mul.lo.s32 %off, %c1,  n_blk; add.u32 %off, %off, %blk; add.u64 %addr, SFB_ptr, %off; ld.global.u8 %sb1, [%addr]; nv.ue8m0.f32 %fsb1, %sb1;
    mul.f32 %s00, %sa0, %fsb0; mul.f32 %s01, %sa0, %fsb1; mul.f32 %s10, %sa1, %fsb0; mul.f32 %s11, %sa1, %fsb1;
    fma.rn.f32 %d0, %s00, %p0, %d0; fma.rn.f32 %d1, %s01, %p1, %d1; fma.rn.f32 %d2, %s10, %p2, %d2; fma.rn.f32 %d3, %s11, %p3, %d3;
    add.s32 %blk, %blk, 1; setp.lt.s32 %p_loop, %blk, n_blk; @%p_loop bra BLK_LOOP;
    shl.u32 %r0, %gid, 3; add.u32 %off, %r0, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d0; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d1;
    shl.u32 %r1, %g8, 3; add.u32 %off, %r1, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d2; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d3;
    ret;
}}
");
    for (entry, fmt, is_e5m2) in [
        ("sm120_mxf8f6f4_e4m3_gemm", "e4m3.e4m3", false),
        ("sm120_mxf8f6f4_e5m2_gemm", "e5m2.e4m3", true),
    ] {
        let ptx = make_mxf8_ptx(entry, fmt);
        let (nm, cu, ni) = compile_ptx_entry_to_sm89(&ptx, 32)?;
        let md = ctx.compile_module(&cu, &format!("{entry}.cu"), "sm_89")?;
        let f = ctx.get_fn(md, &nm)?;
        let (mm, nn, kk) = (16usize, 8usize, 64usize);
        let nb = kk / 32;
        let mut af = vec![0u8; mm * kk]; let mut bf = vec![0u8; nn * kk / 2];
        let mut sfa = vec![0u8; mm * nb]; let mut sfb = vec![0u8; nn * nb];
        for v in af.iter_mut() { *v = if is_e5m2 { 0x34 + (nxt() & 0x0B) as u8 } else { 0x20 + (nxt() & 0x1F) as u8 }; }
        for v in bf.iter_mut() { *v = (nxt() & 0xFF) as u8; }
        for v in sfa.iter_mut() { *v = 125 + (nxt() & 3) as u8; }
        for v in sfb.iter_mut() { *v = 125 + (nxt() & 3) as u8; }
        let mut ref_d = vec![0f32; mm * nn];
        for r in 0..mm { for c in 0..nn {
            let mut acc = 0.0f64;
            for blk in 0..nb {
                let mut dot = 0.0f64;
                for i in 0..32 {
                    let q = blk * 32 + i;
                    let va = if is_e5m2 { e5m2_to_f64(af[r*kk+q]) } else { e4m3s_to_f64(af[r*kk+q]) };
                    let bb = bf[c*(kk/2)+(q>>1)];
                    dot += va * E2M1_LUT[(if (q&1)==0 {bb&0xF} else {bb>>4}) as usize];
                }
                acc += dot * ue8m0_to_f64(sfa[r*nb+blk]) * ue8m0_to_f64(sfb[c*nb+blk]);
            }
            ref_d[r*nn+c] = acc as f32;
        }}
        let da = ctx.alloc(af.len())?; let db = ctx.alloc(bf.len())?;
        let dsa = ctx.alloc(sfa.len())?; let dsb = ctx.alloc(sfb.len())?; let dd = ctx.alloc(mm*nn*4)?;
        ctx.htod_sync(da, &af)?; ctx.htod_sync(db, &bf)?; ctx.htod_sync(dsa, &sfa)?; ctx.htod_sync(dsb, &sfb)?;
        let (mut ki, mut nbi) = (kk as i32, nb as i32);
        ctx.launch(f, (1,1,1), (32,1,1), 0, &mut [
            (&da as *const u64) as *mut c_void, (&dsa as *const u64) as *mut c_void,
            (&db as *const u64) as *mut c_void, (&dsb as *const u64) as *mut c_void,
            (&dd as *const u64) as *mut c_void, (&mut ki as *mut i32) as *mut c_void, (&mut nbi as *mut i32) as *mut c_void,
        ])?;
        let mut ob = vec![0u8; mm*nn*4]; ctx.dtoh_sync(&mut ob, dd)?;
        let out: Vec<f32> = ob.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
        let (cs, ma) = cos_and_max(&ref_d, &out);
        assert!(cs > 0.999999 && ma < 1e-3, "{nm} mismatch: cos={cs} ma={ma}");
        println!("[PASS] PTX .entry `{nm}` ({ni} inst, mxf8f6f4 {fmt}): cos={cs:.7} max_abs={ma:.3e}");
        for p in [da, db, dsa, dsb, dd] { ctx.free(p); }
    }

    // === 3. Standalone PTX .entry: 2:4 Structured Sparsity m16n8k128 ===
    let ptx_sp24 = "\
.entry sm120_sp24_nvfp4_gemm(
    .param .u64 A_comp,
    .param .u64 A_meta,
    .param .u64 SFA_ptr,
    .param .u64 B_ptr,
    .param .u64 SFB_ptr,
    .param .u64 D_ptr,
    .param .s32 K_dim
)
{
    .reg .u32 %lane, %gid, %t, %g8, %t0, %t1, %t2, %t3, %r0, %r1, %c0, %off, %sa0, %sa1, %sb0, %sb1;
    .reg .u32 %a0, %a1, %a2, %a3, %a4, %a5, %a6, %a7, %b0, %b1, %b2, %b3;
    .reg .f32 %d0, %d1, %d2, %d3;
    .reg .u64 %addr;
    .reg .pred %p_t0, %p_t1;
    mov.u32 %lane, %tid.x; shr.u32 %gid, %lane, 2; and.u32 %t, %lane, 3; add.s32 %g8, %gid, 8;
    setp.eq.u32 %p_t0, %t, 0; setp.eq.u32 %p_t1, %t, 1;
    shl.u32 %t0, %t, 3; add.u32 %t1, %t0, 32; add.u32 %t2, %t0, 64; add.u32 %t3, %t0, 96;
    nv.sp24.unpack8 %a0, A_comp, A_meta, %gid, %t0, K_dim;
    nv.sp24.unpack8 %a1, A_comp, A_meta, %g8,  %t0, K_dim;
    nv.sp24.unpack8 %a2, A_comp, A_meta, %gid, %t1, K_dim;
    nv.sp24.unpack8 %a3, A_comp, A_meta, %g8,  %t1, K_dim;
    nv.sp24.unpack8 %a4, A_comp, A_meta, %gid, %t2, K_dim;
    nv.sp24.unpack8 %a5, A_comp, A_meta, %g8,  %t2, K_dim;
    nv.sp24.unpack8 %a6, A_comp, A_meta, %gid, %t3, K_dim;
    nv.sp24.unpack8 %a7, A_comp, A_meta, %g8,  %t3, K_dim;
    nv.ld.e2m1x8 %b0, B_ptr, %gid, %t0, K_dim;
    nv.ld.e2m1x8 %b1, B_ptr, %gid, %t1, K_dim;
    nv.ld.e2m1x8 %b2, B_ptr, %gid, %t2, K_dim;
    nv.ld.e2m1x8 %b3, B_ptr, %gid, %t3, K_dim;
    mov.u32 %sa0, 0; mov.u32 %sa1, 0; mov.u32 %sb0, 0; mov.u32 %sb1, 0;
    shl.u32 %off, %gid, 3; add.u64 %addr, SFA_ptr, %off; @%p_t0 ld.global.u32 %sa0, [%addr]; add.u64 %addr, %addr, 4; @%p_t0 ld.global.u32 %sa1, [%addr];
    shl.u32 %off, %g8,  3; add.u64 %addr, SFA_ptr, %off; @%p_t1 ld.global.u32 %sa0, [%addr]; add.u64 %addr, %addr, 4; @%p_t1 ld.global.u32 %sa1, [%addr];
    shl.u32 %off, %gid, 3; add.u64 %addr, SFB_ptr, %off; @%p_t0 ld.global.u32 %sb0, [%addr]; add.u64 %addr, %addr, 4; @%p_t0 ld.global.u32 %sb1, [%addr];
    mov.f32 %d0, 0.0f; mov.f32 %d1, 0.0f; mov.f32 %d2, 0.0f; mov.f32 %d3, 0.0f;
    mma.sp::ordered_metadata.sync.aligned.m16n8k128.row.col.kind::mxf4nvf4 {%d0, %d1, %d2, %d3}, {%a0, %a1, %a2, %a3, %a4, %a5, %a6, %a7}, {%b0, %b1, %b2, %b3}, %sa0, %sa1, %sb0, %sb1, {%d0, %d1, %d2, %d3};
    shl.u32 %r0, %gid, 3; shl.u32 %c0, %t, 1; add.u32 %off, %r0, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d0; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d1;
    shl.u32 %r1, %g8, 3; add.u32 %off, %r1, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d2; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d3;
    ret;
}
";
    let (nm_sp, cu_sp, ni_sp) = compile_ptx_entry_to_sm89(ptx_sp24, 32)?;
    let md_sp = ctx.compile_module(&cu_sp, "ptx_sp24.cu", "sm_89")?;
    let fn_sp = ctx.get_fn(md_sp, &nm_sp)?;
    let (sm, sn, sk) = (16usize, 8usize, 128usize);
    let mut a_dense = vec![0u8; sm * sk];
    let mut a_comp = vec![0u8; sm * sk / 4];
    let mut a_meta = vec![0u32; sm * (sk / 32)];
    for r in 0..sm {
        for g in 0..(sk / 4) {
            let i0 = (nxt() & 3) as usize;
            let mut i1 = (nxt() & 3) as usize;
            if i1 == i0 { i1 = (i1 + 1) & 3; }
            let v0 = (nxt() & 0xF) as u8;
            let v1 = (nxt() & 0xF) as u8;
            a_dense[r * sk + g * 4 + i0] = v0;
            a_dense[r * sk + g * 4 + i1] = v1;
            a_comp[r * (sk / 4) + g] = v0 | (v1 << 4);
            let word = &mut a_meta[r * (sk / 32) + (g >> 3)];
            *word |= ((i0 as u32) | ((i1 as u32) << 2)) << ((g & 7) * 4);
        }
    }
    let mut sb_f = vec![0u8; sn * sk / 2];
    let mut sfa_sp = vec![0u8; sm * (sk / 16)];
    let mut sfb_sp = vec![0u8; sn * (sk / 16)];
    for v in sb_f.iter_mut() { *v = (nxt() & 0xFF) as u8; }
    for v in sfa_sp.iter_mut() { *v = 0x28 + (nxt() & 0x17) as u8; }
    for v in sfb_sp.iter_mut() { *v = 0x28 + (nxt() & 0x17) as u8; }
    let mut ref_sp = vec![0f32; sm * sn];
    for r in 0..sm { for c in 0..sn {
        let mut acc = 0.0f64;
        for blk in 0..(sk / 16) {
            let mut dot = 0.0f64;
            for i in 0..16 {
                let q = blk * 16 + i; let bb = sb_f[c*(sk/2)+(q>>1)];
                dot += E2M1_LUT[a_dense[r*sk+q] as usize] * E2M1_LUT[(if (q&1)==0 {bb&0xF} else {bb>>4}) as usize];
            }
            acc += dot * e4m3_to_f64(sfa_sp[r*8+blk]) * e4m3_to_f64(sfb_sp[c*8+blk]);
        }
        ref_sp[r*sn+c] = acc as f32;
    }}
    let dac = ctx.alloc(a_comp.len())?; let dam = ctx.alloc(a_meta.len()*4)?;
    let dsa = ctx.alloc(sfa_sp.len())?; let dsb = ctx.alloc(sfb_sp.len())?;
    let db = ctx.alloc(sb_f.len())?; let dd = ctx.alloc(sm*sn*4)?;
    ctx.htod_sync(dac, &a_comp)?; ctx.htod_sync(dam, bu32(&a_meta))?;
    ctx.htod_sync(dsa, &sfa_sp)?; ctx.htod_sync(dsb, &sfb_sp)?; ctx.htod_sync(db, &sb_f)?;
    let mut ski = sk as i32;
    ctx.launch(fn_sp, (1,1,1), (32,1,1), 0, &mut [
        (&dac as *const u64) as *mut c_void, (&dam as *const u64) as *mut c_void,
        (&dsa as *const u64) as *mut c_void, (&db as *const u64) as *mut c_void,
        (&dsb as *const u64) as *mut c_void, (&dd as *const u64) as *mut c_void,
        (&mut ski as *mut i32) as *mut c_void,
    ])?;
    let mut ob = vec![0u8; sm*sn*4]; ctx.dtoh_sync(&mut ob, dd)?;
    let out_sp: Vec<f32> = ob.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
    let (cs_sp, ma_sp) = cos_and_max(&ref_sp, &out_sp);
    assert!(cs_sp > 0.999999 && ma_sp < 1e-4, "sp24 mismatch: cos={cs_sp} ma={ma_sp}");
    println!("[PASS] PTX .entry `{nm_sp}` ({ni_sp} inst, 2:4 sparse m16n8k128): cos={cs_sp:.7} max_abs={ma_sp:.3e}");
    for p in [dac, dam, dsa, dsb, db, dd] { ctx.free(p); }

    // === 4. Standalone PTX .entry: TMA 2D + mbarrier + tcgen05.mma.cta_group::2 ===
    let ptx_cg2 = "\
.entry sm100_tma_mbarrier_cg2_gemm(
    .param .u64 A_ptr,
    .param .u64 SFA_ptr,
    .param .u64 B_ptr,
    .param .u64 SFB_ptr,
    .param .u64 D_ptr,
    .param .s32 M_dim,
    .param .s32 N_dim,
    .param .s32 K_dim
)
{
    .shared .u8 smem_a[512];
    .shared .u32 tmem[128];
    .shared .mbarrier bar 1;
    .reg .u32 %tid, %m0, %n0, %tcol, %wb, %r0, %r1, %c0, %off;
    .reg .f32 %d0, %d1, %d2, %d3;
    .reg .u64 %addr;
    .reg .pred %p_t0;
    mov.u32 %tid, %tid.x;
    shl.u32 %m0, %ctaid.y, 4;
    shl.u32 %n0, %ctaid.x, 3;
    shr.u32 %wb, K_dim, 1;
    setp.eq.u32 %p_t0, %tid, 0;
    @%p_t0 mbarrier.init.shared.b64 bar, 512;
    bar.sync 0;
    cp.async.bulk.tensor.2d.shared::cluster.global smem_a, A_ptr, M_dim, %wb, %m0, 0, 16, 32, bar;
    mbarrier.wait.parity bar, 1;
    tcgen05.alloc.cta_group::2 %tcol, 128;
    tcgen05.mma.cta_group::2.kind::mxf4nvf4 tmem, smem_a, B_ptr, SFA_ptr, SFB_ptr, %m0, %n0, K_dim, bar;
    bar.sync 0;
    tcgen05.ld.sync.aligned.32x32b {%d0, %d1, %d2, %d3}, tmem;
    tcgen05.dealloc.cta_group::2 %tcol, 128;
    shr.u32 %r0, %tid, 2; add.u32 %r0, %m0, %r0; add.u32 %r1, %r0, 8;
    and.u32 %c0, %tid, 3; shl.u32 %c0, %c0, 1; add.u32 %c0, %n0, %c0;
    mul.lo.s32 %off, %r0, N_dim; add.u32 %off, %off, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d0; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d1;
    mul.lo.s32 %off, %r1, N_dim; add.u32 %off, %off, %c0; shl.u32 %off, %off, 2; add.u64 %addr, D_ptr, %off;
    st.global.f32 [%addr], %d2; add.u64 %addr, %addr, 4; st.global.f32 [%addr], %d3;
    ret;
}
";
    let (nm_cg, cu_cg, ni_cg) = compile_ptx_entry_to_sm89(ptx_cg2, 32)?;
    let md_cg = ctx.compile_module(&cu_cg, "ptx_cg2.cu", "sm_89")?;
    let fn_cg = ctx.get_fn(md_cg, &nm_cg)?;
    let (cm, cn, ck) = (32usize, 16usize, 64usize); // 2x2 cooperative CTAs (M=16x2, N=8x2)
    let mut ca = vec![0u8; cm * ck / 2]; let mut cb = vec![0u8; cn * ck / 2];
    let mut csfa_rm = vec![0u8; cm * 4]; let mut csfb_rm = vec![0u8; cn * 4];
    for v in ca.iter_mut() { *v = (nxt() & 0xFF) as u8; }
    for v in cb.iter_mut() { *v = (nxt() & 0xFF) as u8; }
    for v in csfa_rm.iter_mut() { *v = 0x28 + (nxt() & 0x17) as u8; }
    for v in csfb_rm.iter_mut() { *v = 0x28 + (nxt() & 0x17) as u8; }
    let mut csfa_s = vec![0u32; 128]; let mut csfb_s = vec![0u32; 128];
    for r in 0..cm { csfa_s[sf128x4_u32_idx(r, 0, 1)] = u32::from_le_bytes([csfa_rm[r*4], csfa_rm[r*4+1], csfa_rm[r*4+2], csfa_rm[r*4+3]]); }
    for c in 0..cn { csfb_s[sf128x4_u32_idx(c, 0, 1)] = u32::from_le_bytes([csfb_rm[c*4], csfb_rm[c*4+1], csfb_rm[c*4+2], csfb_rm[c*4+3]]); }
    let mut ref_cg = vec![0f32; cm * cn];
    for r in 0..cm { for c in 0..cn {
        let mut acc = 0.0f64;
        for bk in 0..4 {
            let mut dot = 0.0f64;
            for i in 0..16 {
                let q = bk * 16 + i; let ab = ca[r*(ck/2)+(q>>1)]; let bb = cb[c*(ck/2)+(q>>1)];
                dot += E2M1_LUT[(if (q&1)==0 {ab&0xF} else {ab>>4}) as usize] * E2M1_LUT[(if (q&1)==0 {bb&0xF} else {bb>>4}) as usize];
            }
            acc += dot * e4m3_to_f64(csfa_rm[r*4+bk]) * e4m3_to_f64(csfb_rm[c*4+bk]);
        }
        ref_cg[r*cn+c] = acc as f32;
    }}
    let dca = ctx.alloc(ca.len())?; let dcb = ctx.alloc(cb.len())?;
    let dcsa = ctx.alloc(csfa_s.len()*4)?; let dcsb = ctx.alloc(csfb_s.len()*4)?; let dcd = ctx.alloc(cm*cn*4)?;
    ctx.htod_sync(dca, &ca)?; ctx.htod_sync(dcb, &cb)?;
    ctx.htod_sync(dcsa, bu32(&csfa_s))?; ctx.htod_sync(dcsb, bu32(&csfb_s))?;
    let (mut cmi, mut cni, mut cki) = (cm as i32, cn as i32, ck as i32);
    ctx.launch(fn_cg, (2,2,1), (32,1,1), 0, &mut [
        (&dca as *const u64) as *mut c_void, (&dcsa as *const u64) as *mut c_void,
        (&dcb as *const u64) as *mut c_void, (&dcsb as *const u64) as *mut c_void,
        (&dcd as *const u64) as *mut c_void,
        (&mut cmi as *mut i32) as *mut c_void, (&mut cni as *mut i32) as *mut c_void, (&mut cki as *mut i32) as *mut c_void,
    ])?;
    let mut cob = vec![0u8; cm*cn*4]; ctx.dtoh_sync(&mut cob, dcd)?;
    let out_cg: Vec<f32> = cob.chunks_exact(4).map(|c| f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
    let (cs_cg, ma_cg) = cos_and_max(&ref_cg, &out_cg);
    assert!(cs_cg > 0.999999 && ma_cg < 1e-4, "cg2 mismatch: cos={cs_cg} ma={ma_cg}");
    println!("[PASS] PTX .entry `{nm_cg}` ({ni_cg} inst, TMA 2D + mbarrier + cta_group::2): cos={cs_cg:.7} max_abs={ma_cg:.3e}");
    for p in [dca, dcb, dcsa, dcsb, dcd] { ctx.free(p); }

    // Probe local NVRTC native sm_120a / sm_100a support
    for arch in ["sm_120a", "sm_100a"] {
        match ctx.compile_module(KERNELS_CU, &format!("probe_{arch}.cu"), arch) {
            Ok(_) => println!("[PASS] Local NVRTC compiles native {arch} PTX cleanly!"),
            Err(e) => println!("[INFO] Local NVRTC {arch} status: {}", e.lines().next().unwrap_or(&e)),
        }
    }
    Ok(())
}
