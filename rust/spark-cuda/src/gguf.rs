use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GgmlType {
    F32 = 0,
    F16 = 1,
    Q4_0 = 2,
    Q8_0 = 8,
    Q4K = 12,
    Q6K = 14,
    BF16 = 30,
}

impl GgmlType {
    pub fn from_u32(v: u32) -> Result<Self, String> {
        match v {
            0 => Ok(Self::F32),
            1 => Ok(Self::F16),
            2 => Ok(Self::Q4_0),
            8 => Ok(Self::Q8_0),
            12 => Ok(Self::Q4K),
            14 => Ok(Self::Q6K),
            30 => Ok(Self::BF16),
            other => Err(format!("unsupported ggml tensor type: {other}")),
        }
    }

    pub fn block_size(self) -> usize {
        match self {
            Self::F32 | Self::F16 | Self::BF16 => 1,
            Self::Q4_0 | Self::Q8_0 => 32,
            Self::Q4K | Self::Q6K => 256,
        }
    }

    pub fn type_size(self) -> usize {
        match self {
            Self::F32 => 4,
            Self::F16 | Self::BF16 => 2,
            Self::Q4_0 => 18,
            Self::Q8_0 => 34,
            Self::Q4K => 144,
            Self::Q6K => 210,
        }
    }

    pub fn row_bytes(self, cols: usize) -> usize {
        (cols / self.block_size()) * self.type_size()
    }
}

#[derive(Clone, Debug)]
pub struct TensorInfo {
    pub name: String,
    pub dims: Vec<usize>,
    pub ggml_type: GgmlType,
    pub offset: u64,
    pub nbytes: usize,
}

#[derive(Clone, Debug)]
pub enum GgufValue {
    U64(u64),
    I64(i64),
    F64(f64),
    Bool(bool),
    Str(String),
    ArrI32(Vec<i32>),
    ArrU32(Vec<u32>),
    Other,
}

pub struct GgufFile {
    file: File,
    pub data_offset: u64,
    pub kv: HashMap<String, GgufValue>,
    pub tensors: HashMap<String, TensorInfo>,
}

fn read_u32(r: &mut File) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u32::from_le_bytes(b))
}
fn read_i32(r: &mut File) -> Result<i32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(i32::from_le_bytes(b))
}
fn read_u64(r: &mut File) -> Result<u64, String> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u64::from_le_bytes(b))
}
fn read_f32(r: &mut File) -> Result<f32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(f32::from_le_bytes(b))
}
fn read_str(r: &mut File) -> Result<String, String> {
    let len = read_u64(r)? as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn skip_val(r: &mut File, t: u32) -> Result<GgufValue, String> {
    match t {
        0 => { let mut b = [0u8; 1]; r.read_exact(&mut b).map_err(|e| e.to_string())?; Ok(GgufValue::U64(b[0] as u64)) }
        1 => { let mut b = [0u8; 1]; r.read_exact(&mut b).map_err(|e| e.to_string())?; Ok(GgufValue::I64(b[0] as i8 as i64)) }
        2 => { let mut b = [0u8; 2]; r.read_exact(&mut b).map_err(|e| e.to_string())?; Ok(GgufValue::U64(u16::from_le_bytes(b) as u64)) }
        3 => { let mut b = [0u8; 2]; r.read_exact(&mut b).map_err(|e| e.to_string())?; Ok(GgufValue::I64(i16::from_le_bytes(b) as i64)) }
        4 => Ok(GgufValue::U64(read_u32(r)? as u64)),
        5 => Ok(GgufValue::I64(read_i32(r)? as i64)),
        6 => Ok(GgufValue::F64(read_f32(r)? as f64)),
        7 => { let mut b = [0u8; 1]; r.read_exact(&mut b).map_err(|e| e.to_string())?; Ok(GgufValue::Bool(b[0] != 0)) }
        8 => Ok(GgufValue::Str(read_str(r)?)),
        9 => {
            let et = read_u32(r)?;
            let cnt = read_u64(r)? as usize;
            if et == 5 {
                let mut v = Vec::with_capacity(cnt);
                for _ in 0..cnt { v.push(read_i32(r)?); }
                Ok(GgufValue::ArrI32(v))
            } else if et == 4 {
                let mut v = Vec::with_capacity(cnt);
                for _ in 0..cnt { v.push(read_u32(r)?); }
                Ok(GgufValue::ArrU32(v))
            } else {
                for _ in 0..cnt { let _ = skip_val(r, et)?; }
                Ok(GgufValue::Other)
            }
        }
        10 => Ok(GgufValue::U64(read_u64(r)?)),
        11 => { let mut b = [0u8; 8]; r.read_exact(&mut b).map_err(|e| e.to_string())?; Ok(GgufValue::I64(i64::from_le_bytes(b))) }
        12 => { let mut b = [0u8; 8]; r.read_exact(&mut b).map_err(|e| e.to_string())?; Ok(GgufValue::F64(f64::from_le_bytes(b))) }
        other => Err(format!("unknown gguf value type: {other}")),
    }
}

impl GgufFile {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let mut f = File::open(path.as_ref()).map_err(|e| format!("open gguf failed: {e}"))?;
        let mut magic = [0u8; 4];
        f.read_exact(&mut magic).map_err(|e| e.to_string())?;
        if &magic != b"GGUF" {
            return Err("not a GGUF file".into());
        }
        let ver = read_u32(&mut f)?;
        if ver < 2 || ver > 3 {
            return Err(format!("unsupported GGUF version {ver}"));
        }
        let n_tensors = read_u64(&mut f)? as usize;
        let n_kv = read_u64(&mut f)? as usize;
        let mut kv = HashMap::with_capacity(n_kv);
        for _ in 0..n_kv {
            let k = read_str(&mut f)?;
            let t = read_u32(&mut f)?;
            let v = skip_val(&mut f, t)?;
            kv.insert(k, v);
        }
        let alignment = match kv.get("general.alignment") {
            Some(GgufValue::U64(a)) => (*a).max(1),
            _ => 32,
        };
        let mut tensors = HashMap::with_capacity(n_tensors);
        for _ in 0..n_tensors {
            let name = read_str(&mut f)?;
            let ndim = read_u32(&mut f)? as usize;
            let mut dims = Vec::with_capacity(ndim);
            let mut nelem = 1usize;
            for _ in 0..ndim {
                let d = read_u64(&mut f)? as usize;
                dims.push(d);
                nelem = nelem.saturating_mul(d);
            }
            let ggml_type = GgmlType::from_u32(read_u32(&mut f)?)?;
            let offset = read_u64(&mut f)?;
            let nbytes = (nelem / ggml_type.block_size()) * ggml_type.type_size();
            tensors.insert(name.clone(), TensorInfo { name, dims, ggml_type, offset, nbytes });
        }
        let pos = f.stream_position().map_err(|e| e.to_string())?;
        let data_offset = pos.div_ceil(alignment) * alignment;
        Ok(Self { file: f, data_offset, kv, tensors })
    }

    pub fn read_tensor_bytes(&mut self, name: &str) -> Result<(TensorInfo, Vec<u8>), String> {
        let info = self.tensors.get(name).cloned().ok_or_else(|| format!("missing tensor: {name}"))?;
        let mut buf = vec![0u8; info.nbytes];
        self.file.seek(SeekFrom::Start(self.data_offset + info.offset)).map_err(|e| e.to_string())?;
        self.file.read_exact(&mut buf).map_err(|e| e.to_string())?;
        Ok((info, buf))
    }
}
