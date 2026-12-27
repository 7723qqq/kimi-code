use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use memmap2::Mmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dtype {
    BF16,
    F16,
    F32,
    F8E4M3,
    U8,
    I64,
    I32,
}

impl Dtype {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "BF16" => Ok(Self::BF16),
            "F16" => Ok(Self::F16),
            "F32" => Ok(Self::F32),
            "F8_E4M3" => Ok(Self::F8E4M3),
            "U8" => Ok(Self::U8),
            "I64" => Ok(Self::I64),
            "I32" => Ok(Self::I32),
            other => Err(format!("unsupported safetensors dtype {other}")),
        }
    }

    pub fn elem_size(self) -> usize {
        match self {
            Self::BF16 | Self::F16 => 2,
            Self::F32 | Self::I32 => 4,
            Self::F8E4M3 | Self::U8 => 1,
            Self::I64 => 8,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TensorMeta {
    pub dtype: Dtype,
    pub shape: Vec<usize>,
    pub file_idx: usize,
    pub abs_start: u64,
    pub nbytes: usize,
}

pub struct Store {
    files: Vec<Mmap>,
    readers: Vec<File>,
    shard_paths: Vec<std::path::PathBuf>,
    metas: HashMap<String, TensorMeta>,
}

fn read_header(path: &Path, file_idx: usize, out: &mut HashMap<String, TensorMeta>) -> Result<(), String> {
    let mut f = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut len_buf = [0u8; 8];
    f.read_exact(&mut len_buf).map_err(|e| format!("{}: {e}", path.display()))?;
    let header_len = u64::from_le_bytes(len_buf);
    if header_len > 256 * 1024 * 1024 {
        return Err(format!("header too large in {}", path.display()));
    }
    let mut hdr = vec![0u8; header_len as usize];
    f.read_exact(&mut hdr).map_err(|e| format!("{}: {e}", path.display()))?;
    let map: HashMap<String, serde_json::Value> =
        serde_json::from_slice(&hdr).map_err(|e| format!("parse header {}: {e}", path.display()))?;
    let data_base = 8 + header_len;
    for (name, v) in map {
        if name == "__metadata__" {
            continue;
        }
        let dtype = v
            .get("dtype")
            .and_then(|x| x.as_str())
            .ok_or_else(|| format!("bad dtype for {name}"))?;
        let dtype = Dtype::parse(dtype)?;
        let shape = v
            .get("shape")
            .and_then(|x| x.as_array())
            .ok_or_else(|| format!("bad shape for {name}"))?
            .iter()
            .filter_map(|x| x.as_u64().map(|n| n as usize))
            .collect::<Vec<_>>();
        let offs = v
            .get("data_offsets")
            .and_then(|x| x.as_array())
            .ok_or_else(|| format!("bad data_offsets for {name}"))?;
        let s = offs[0].as_u64().ok_or("bad offset start")?;
        let e = offs[1].as_u64().ok_or("bad offset end")?;
        if e < s {
            return Err(format!("invalid offsets for {name}"));
        }
        out.insert(
            name,
            TensorMeta {
                dtype,
                shape,
                file_idx,
                abs_start: data_base + s,
                nbytes: (e - s) as usize,
            },
        );
    }
    Ok(())
}

impl Store {
    pub fn open_dir(dir: &Path) -> Result<Self, String> {
        let index_path = dir.join("model.safetensors.index.json");
        let index_txt = std::fs::read_to_string(&index_path)
            .map_err(|e| format!("read {}: {e}", index_path.display()))?;
        let idx: serde_json::Value = serde_json::from_str(&index_txt).map_err(|e| format!("parse index: {e}"))?;
        let wm = idx
            .get("weight_map")
            .and_then(|x| x.as_object())
            .ok_or("index missing weight_map")?;
        let mut shards: Vec<String> = wm
            .values()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect();
        shards.sort();
        shards.dedup();
        let mut files = Vec::with_capacity(shards.len());
        let mut readers = Vec::with_capacity(shards.len());
        let mut shard_paths = Vec::with_capacity(shards.len());
        let mut metas = HashMap::new();
        for (i, shard) in shards.iter().enumerate() {
            let p = dir.join(shard);
            read_header(&p, i, &mut metas)?;
            let f = File::open(&p).map_err(|e| format!("open {}: {e}", p.display()))?;
            let mmap = unsafe { Mmap::map(&f).map_err(|e| format!("mmap {}: {e}", p.display()))? };
            files.push(mmap);
            readers.push(f);
            shard_paths.push(p);
        }
        Ok(Self { files, readers, shard_paths, metas })
    }

    pub fn meta(&self, name: &str) -> Result<&TensorMeta, String> {
        self.metas.get(name).ok_or_else(|| format!("missing tensor {name}"))
    }

    pub fn has(&self, name: &str) -> bool {
        self.metas.contains_key(name)
    }

    pub fn slice(&self, name: &str) -> Result<&[u8], String> {
        let m = self.meta(name)?;
        let start = m.abs_start as usize;
        let end = start + m.nbytes;
        let mm = self
            .files
            .get(m.file_idx)
            .ok_or_else(|| format!("bad file idx for {name}"))?;
        if end > mm.len() {
            return Err(format!("tensor {name} out of range"));
        }
        Ok(&mm[start..end])
    }

    pub fn shard_paths(&self) -> &[std::path::PathBuf] {
        &self.shard_paths
    }

    pub fn read_into(&self, file_idx: usize, off: u64, dst: &mut [u8]) -> Result<(), String> {
        use std::os::windows::fs::FileExt;
        let f = self
            .readers
            .get(file_idx)
            .ok_or_else(|| format!("bad file idx {file_idx}"))?;
        let mut pos = off;
        let mut done = 0usize;
        while done < dst.len() {
            let n = f
                .seek_read(&mut dst[done..], pos)
                .map_err(|e| format!("seek_read file {file_idx} off {pos}: {e}"))?;
            if n == 0 {
                return Err(format!("unexpected EOF file {file_idx} off {pos}"));
            }
            done += n;
            pos += n as u64;
        }
        Ok(())
    }

    pub fn slice_at(&self, file_idx: usize, off: u64, len: usize) -> Result<&[u8], String> {
        let mm = self
            .files
            .get(file_idx)
            .ok_or_else(|| format!("bad file idx {file_idx}"))?;
        let start = off as usize;
        let end = start + len;
        if end > mm.len() {
            return Err(format!("slice [{start}, {end}) out of range for file {file_idx}"));
        }
        Ok(&mm[start..end])
    }

    pub fn read_i64_vec(&self, name: &str) -> Result<Vec<i64>, String> {
        let b = self.slice(name)?;
        let mut out = Vec::with_capacity(b.len() / 8);
        for c in b.chunks_exact(8) {
            out.push(i64::from_le_bytes(c.try_into().unwrap()));
        }
        Ok(out)
    }

    pub fn read_f32_scalar(&self, name: &str) -> Result<f32, String> {
        let b = self.slice(name)?;
        if b.len() < 4 {
            return Err(format!("tensor {name} too small for f32 scalar"));
        }
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn shape(&self, name: &str) -> Result<&[usize], String> {
        Ok(&self.meta(name)?.shape)
    }
}
