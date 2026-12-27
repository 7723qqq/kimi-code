use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SafetensorDtype {
    BF16,
    F16,
    F32,
}

impl SafetensorDtype {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "BF16" => Ok(Self::BF16),
            "F16" => Ok(Self::F16),
            "F32" => Ok(Self::F32),
            other => Err(format!("unsupported safetensors dtype: {other}")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SafetensorMeta {
    pub file: PathBuf,
    pub dtype: SafetensorDtype,
    pub shape: Vec<usize>,
    pub abs_start: u64,
    pub nbytes: usize,
}

#[derive(Deserialize)]
struct IndexFile {
    weight_map: HashMap<String, String>,
}

#[derive(Deserialize)]
struct RawEntry {
    dtype: String,
    shape: Vec<usize>,
    data_offsets: [u64; 2],
}

pub struct SafetensorsStore {
    tensors: HashMap<String, SafetensorMeta>,
}

fn parse_shard_header(path: &Path, out: &mut HashMap<String, SafetensorMeta>) -> Result<(), String> {
    let mut f = File::open(path).map_err(|e| format!("open safetensors {}: {e}", path.display()))?;
    let mut len_buf = [0u8; 8];
    f.read_exact(&mut len_buf).map_err(|e| e.to_string())?;
    let header_len = u64::from_le_bytes(len_buf);
    if header_len > 256 * 1024 * 1024 {
        return Err(format!("safetensors header too large: {header_len}"));
    }
    let mut hdr_bytes = vec![0u8; header_len as usize];
    f.read_exact(&mut hdr_bytes).map_err(|e| e.to_string())?;
    let data_base = 8 + header_len;
    let map: HashMap<String, serde_json::Value> =
        serde_json::from_slice(&hdr_bytes).map_err(|e| format!("parse header {}: {e}", path.display()))?;
    for (k, v) in map {
        if k == "__metadata__" {
            continue;
        }
        let raw: RawEntry =
            serde_json::from_value(v).map_err(|e| format!("bad tensor entry {k}: {e}"))?;
        let dtype = SafetensorDtype::parse(&raw.dtype)?;
        let [s, e] = raw.data_offsets;
        if e < s {
            return Err(format!("invalid offsets for {k}: [{s}, {e}]"));
        }
        out.insert(
            k,
            SafetensorMeta {
                file: path.to_path_buf(),
                dtype,
                shape: raw.shape,
                abs_start: data_base + s,
                nbytes: (e - s) as usize,
            },
        );
    }
    Ok(())
}

impl SafetensorsStore {
    pub fn open_dir<P: AsRef<Path>>(dir: P) -> Result<Self, String> {
        let dir = dir.as_ref();
        let index_path = dir.join("model.safetensors.index.json");
        let mut tensors = HashMap::new();
        if index_path.exists() {
            let txt = std::fs::read_to_string(&index_path)
                .map_err(|e| format!("read {}: {e}", index_path.display()))?;
            let idx: IndexFile =
                serde_json::from_str(&txt).map_err(|e| format!("parse index json: {e}"))?;
            let mut shards: Vec<String> = idx.weight_map.into_values().collect();
            shards.sort();
            shards.dedup();
            for shard in shards {
                parse_shard_header(&dir.join(shard), &mut tensors)?;
            }
        } else {
            let single = dir.join("model.safetensors");
            parse_shard_header(&single, &mut tensors)?;
        }
        Ok(Self { tensors })
    }

    pub fn open_file<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let mut tensors = HashMap::new();
        parse_shard_header(path.as_ref(), &mut tensors)?;
        Ok(Self { tensors })
    }

    pub fn meta(&self, name: &str) -> Result<&SafetensorMeta, String> {
        self.tensors
            .get(name)
            .ok_or_else(|| format!("missing safetensor: {name}"))
    }

    pub fn read_raw(&self, name: &str) -> Result<(SafetensorMeta, Vec<u8>), String> {
        let meta = self.meta(name)?.clone();
        let mut f = File::open(&meta.file)
            .map_err(|e| format!("open {}: {e}", meta.file.display()))?;
        f.seek(SeekFrom::Start(meta.abs_start))
            .map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; meta.nbytes];
        f.read_exact(&mut buf).map_err(|e| e.to_string())?;
        Ok((meta, buf))
    }

    pub fn keys(&self) -> Vec<String> {
        let mut ks: Vec<String> = self.tensors.keys().cloned().collect();
        ks.sort();
        ks
    }
}
