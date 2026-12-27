use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use half::f16;

pub struct GgufTensorF16 {
    pub name: String,
    pub dims: [u64; 2],
    pub data_f16: Vec<u16>,
}

fn write_str<W: Write>(w: &mut W, s: &str) -> Result<(), String> {
    let b = s.as_bytes();
    w.write_all(&(b.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;
    w.write_all(b).map_err(|e| e.to_string())
}

pub fn write_lora_gguf<P: AsRef<Path>>(
    out_path: P,
    alpha: f32,
    tensors: &[GgufTensorF16],
) -> Result<(), String> {
    if let Some(parent) = out_path.as_ref().parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = File::create(out_path.as_ref()).map_err(|e| format!("create gguf: {e}"))?;
    let mut w = BufWriter::new(file);
    let alignment: u64 = 32;

    w.write_all(b"GGUF").map_err(|e| e.to_string())?;
    w.write_all(&3u32.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&(tensors.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;
    w.write_all(&5u64.to_le_bytes()).map_err(|e| e.to_string())?;

    for (k, v) in [
        ("general.architecture", "spark2_5"),
        ("general.type", "adapter"),
        ("adapter.type", "lora"),
    ] {
        write_str(&mut w, k)?;
        w.write_all(&8u32.to_le_bytes()).map_err(|e| e.to_string())?;
        write_str(&mut w, v)?;
    }
    write_str(&mut w, "adapter.lora.alpha")?;
    w.write_all(&6u32.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&alpha.to_le_bytes()).map_err(|e| e.to_string())?;

    write_str(&mut w, "general.file_type")?;
    w.write_all(&4u32.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&1u32.to_le_bytes()).map_err(|e| e.to_string())?;

    let mut offset: u64 = 0;
    let mut pads: Vec<u64> = Vec::with_capacity(tensors.len());
    for t in tensors {
        let expected = (t.dims[0] * t.dims[1]) as usize;
        if t.data_f16.len() != expected {
            return Err(format!(
                "GGUF tensor {} length mismatch: got {}, expected {}",
                t.name,
                t.data_f16.len(),
                expected
            ));
        }
        write_str(&mut w, &t.name)?;
        w.write_all(&2u32.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&t.dims[0].to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&t.dims[1].to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&1u32.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&offset.to_le_bytes()).map_err(|e| e.to_string())?;
        let nbytes = (t.data_f16.len() * 2) as u64;
        let pad = (alignment - (nbytes % alignment)) % alignment;
        pads.push(pad);
        offset += nbytes + pad;
    }

    let pos = w.stream_position().map_err(|e| e.to_string())?;
    let header_pad = (alignment - (pos % alignment)) % alignment;
    if header_pad > 0 {
        w.write_all(&vec![0u8; header_pad as usize])
            .map_err(|e| e.to_string())?;
    }

    for (t, pad) in tensors.iter().zip(pads.iter()) {
        for &bits in &t.data_f16 {
            w.write_all(&bits.to_le_bytes()).map_err(|e| e.to_string())?;
        }
        if *pad > 0 {
            w.write_all(&vec![0u8; *pad as usize])
                .map_err(|e| e.to_string())?;
        }
    }
    w.flush().map_err(|e| e.to_string())
}

pub fn f32_slice_to_f16_bits(src: &[f32]) -> Vec<u16> {
    src.iter().map(|&v| f16::from_f32(v).to_bits()).collect()
}

pub fn write_pointer_head_gguf<P: AsRef<Path>>(
    out_path: P,
    hidden_size: usize,
    proj_dim: usize,
    temperature: f32,
    wq_f32: &[f32],
    wk_f32: &[f32],
) -> Result<(), String> {
    let expected = hidden_size * proj_dim;
    if wq_f32.len() != expected || wk_f32.len() != expected {
        return Err(format!(
            "pointer head weight length mismatch: wq={} wk={} expected={expected}",
            wq_f32.len(),
            wk_f32.len()
        ));
    }
    if !temperature.is_finite() || temperature <= 0.0 {
        return Err(format!("invalid pointer head temperature: {temperature}"));
    }
    if let Some(parent) = out_path.as_ref().parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = File::create(out_path.as_ref()).map_err(|e| format!("create pointer gguf: {e}"))?;
    let mut w = BufWriter::new(file);
    let alignment: u64 = 32;

    w.write_all(b"GGUF").map_err(|e| e.to_string())?;
    w.write_all(&3u32.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&2u64.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&5u64.to_le_bytes()).map_err(|e| e.to_string())?;

    for (k, v) in [
        ("general.architecture", "spark2_5"),
        ("general.type", "pointer_head"),
    ] {
        write_str(&mut w, k)?;
        w.write_all(&8u32.to_le_bytes()).map_err(|e| e.to_string())?;
        write_str(&mut w, v)?;
    }
    for (k, v) in [
        ("pointer.hidden_size", hidden_size as u32),
        ("pointer.proj_dim", proj_dim as u32),
    ] {
        write_str(&mut w, k)?;
        w.write_all(&4u32.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&v.to_le_bytes()).map_err(|e| e.to_string())?;
    }
    write_str(&mut w, "pointer.temperature")?;
    w.write_all(&6u32.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&temperature.to_le_bytes()).map_err(|e| e.to_string())?;

    let nbytes = (expected * 4) as u64;
    let pad = (alignment - (nbytes % alignment)) % alignment;
    for (idx, name) in ["pointer.wq.weight", "pointer.wk.weight"].iter().enumerate() {
        let off = (idx as u64) * (nbytes + pad);
        write_str(&mut w, name)?;
        w.write_all(&2u32.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&(hidden_size as u64).to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&(proj_dim as u64).to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&off.to_le_bytes()).map_err(|e| e.to_string())?;
    }

    let pos = w.stream_position().map_err(|e| e.to_string())?;
    let header_pad = (alignment - (pos % alignment)) % alignment;
    if header_pad > 0 {
        w.write_all(&vec![0u8; header_pad as usize]).map_err(|e| e.to_string())?;
    }
    for tensor in [wq_f32, wk_f32] {
        for &val in tensor {
            w.write_all(&val.to_le_bytes()).map_err(|e| e.to_string())?;
        }
        if pad > 0 {
            w.write_all(&vec![0u8; pad as usize]).map_err(|e| e.to_string())?;
        }
    }
    w.flush().map_err(|e| e.to_string())
}

use std::io::Seek;
