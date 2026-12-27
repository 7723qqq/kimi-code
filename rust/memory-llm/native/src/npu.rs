use std::path::Path;
use std::result::Result;

use half::{bf16, f16};
use openvino::{
    Core, DeviceType, ElementType, InferRequest, PartialShape, PropertyKey, RwPropertyKey, Shape,
    Tensor,
};
use serde::Serialize;
use tokenizers::Tokenizer;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetDefaultDllDirectories(directory_flags: u32) -> i32;
    fn AddDllDirectory(new_directory: *const u16) -> *mut std::ffi::c_void;
}

#[cfg(windows)]
pub fn add_dll_search_dir(dir: &Path) -> NpuResult<()> {
    use std::os::windows::ffi::OsStrExt;
    const LOAD_LIBRARY_SEARCH_DEFAULT_DIRS: u32 = 0x0000_1000;
    const LOAD_LIBRARY_SEARCH_USER_DIRS: u32 = 0x0000_0400;
    let wide = dir
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    unsafe {
        let _ = SetDefaultDllDirectories(
            LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_USER_DIRS,
        );
        if AddDllDirectory(wide.as_ptr()).is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

pub type NpuResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PoolingMode {
    Cls,
    Mean,
}

fn resolve_pooling_mode(model: &Path, input_names: &[String]) -> PoolingMode {
    if let Some(parent) = model.parent() {
        let cfg_path = parent.join("1_Pooling").join("config.json");
        if let Ok(raw) = std::fs::read_to_string(cfg_path) {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) {
                if parsed.get("pooling_mode_cls_token").and_then(|v| v.as_bool()) == Some(true) {
                    return PoolingMode::Cls;
                }
                if parsed.get("pooling_mode_mean_tokens").and_then(|v| v.as_bool()) == Some(true) {
                    return PoolingMode::Mean;
                }
            }
        }
    }
    if input_names.iter().any(|name| name == "token_type_ids") {
        PoolingMode::Cls
    } else {
        PoolingMode::Mean
    }
}

fn copy_preserving_tail(source: &[u32], dest: &mut [i64], preserve_head_tail: bool) {
    dest.fill(0);
    let max_len = dest.len();
    if max_len == 0 || source.is_empty() {
        return;
    }
    if source.len() <= max_len {
        for (slot, id) in dest.iter_mut().zip(source) {
            *slot = i64::from(*id);
        }
        return;
    }
    if preserve_head_tail && max_len >= 4 {
        let head = max_len / 2;
        let tail = max_len - head;
        for i in 0..head {
            dest[i] = i64::from(source[i]);
        }
        let src_tail_start = source.len() - tail;
        for i in 0..tail {
            dest[head + i] = i64::from(source[src_tail_start + i]);
        }
        return;
    }
    for i in 0..(max_len - 1) {
        dest[i] = i64::from(source[i]);
    }
    dest[max_len - 1] = i64::from(source[source.len() - 1]);
}

pub struct Model {
    request: InferRequest,
    inputs: Vec<(String, Tensor)>,
    tokenizer: Tokenizer,
    pooling: PoolingMode,
    pub devices: String,
    pub calls: u32,
}

fn path_string(path: &Path) -> NpuResult<&str> {
    path.to_str()
        .filter(|path| !path.contains('\0'))
        .ok_or_else(|| format!("Invalid OpenVINO path: {}", path.display()).into())
}

impl Model {
    fn load(core: &mut Core, model: &Path, seq_len: i64) -> NpuResult<Self> {
        let tokenizer = Tokenizer::from_file(model.with_file_name("tokenizer.json"))?;
        let mut network = core.read_model_from_file(path_string(model)?, "")?;
        let mut names = Vec::new();
        for index in 0..network.get_inputs_len()? {
            let node = network.get_input_by_index(index)?;
            let name = node.get_name()?;
            if !matches!(
                name.as_str(),
                "input_ids" | "attention_mask" | "token_type_ids"
            ) {
                return Err(format!("Unsupported input {name} in {}", model.display()).into());
            }
            names.push(name);
        }
        if !names.iter().any(|name| name == "input_ids")
            || !names.iter().any(|name| name == "attention_mask")
        {
            return Err(format!("Missing required inputs in {}", model.display()).into());
        }
        let dimensions = [1, seq_len];
        let partial = PartialShape::new_static(2, &dimensions)?;
        let shapes: Vec<_> = names.iter().map(|name| (name.as_str(), &partial)).collect();
        network.reshape(&shapes)?;
        let compiled = core.compile_model(&network, DeviceType::NPU)?;
        let devices = compiled
            .get_property(&PropertyKey::Other("EXECUTION_DEVICES".into()))?
            .into_owned();
        if !devices
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
            .any(|part| part == "NPU" || part.starts_with("NPU."))
        {
            return Err(format!(
                "Expected NPU execution for {}, received {devices}",
                model.display()
            )
            .into());
        }
        let mut request = compiled.create_infer_request()?;
        let shape = Shape::new(&dimensions)?;
        let pooling = resolve_pooling_mode(model, &names);
        let inputs = names
            .into_iter()
            .map(|name| -> NpuResult<_> {
                let tensor = Tensor::new(ElementType::I64, &shape)?;
                request.set_tensor(&name, &tensor)?;
                Ok((name, tensor))
            })
            .collect::<NpuResult<_>>()?;
        Ok(Self {
            request,
            inputs,
            tokenizer,
            pooling,
            devices,
            calls: 0,
        })
    }

    fn infer(
        &mut self,
        text: &str,
        pair: Option<&str>,
        preserve_head_tail: bool,
    ) -> NpuResult<(Vec<f32>, Vec<i64>, Vec<i64>)> {
        let encoding = match pair {
            Some(other) => self.tokenizer.encode((text, other), true)?,
            None => self.tokenizer.encode(text, true)?,
        };
        let mut last_mask: Vec<i64> = Vec::new();
        for (name, tensor) in &mut self.inputs {
            let source = match name.as_str() {
                "input_ids" => encoding.get_ids(),
                "attention_mask" => encoding.get_attention_mask(),
                "token_type_ids" => encoding.get_type_ids(),
                _ => return Err(format!("Unsupported OpenVINO tensor: {name}").into()),
            };
            let data = tensor.get_data_mut::<i64>()?;
            copy_preserving_tail(source, data, preserve_head_tail);
            if name == "attention_mask" {
                last_mask = data.to_vec();
            }
        }
        self.request.infer()?;
        self.calls = self.calls.saturating_add(1);
        let output = self.request.get_output_tensor_by_index(0)?;
        let shape = output.get_shape()?.get_dimensions().to_vec();
        let values = match output.get_element_type()? {
            ElementType::F32 => output.get_data::<f32>()?.to_vec(),
            ElementType::F16 => output
                .get_data::<u16>()?
                .iter()
                .map(|bits| f16::from_bits(*bits).to_f32())
                .collect(),
            ElementType::Bf16 => output
                .get_data::<u16>()?
                .iter()
                .map(|bits| bf16::from_bits(*bits).to_f32())
                .collect(),
            other => return Err(format!("Unexpected OpenVINO output type {other:?}").into()),
        };
        if values.is_empty() || values.iter().any(|number| !number.is_finite()) {
            return Err("OpenVINO returned empty or non-finite output".into());
        }
        Ok((values, shape, last_mask))
    }
}

pub struct Npu {
    pub embed: Model,
    pub rerank: Model,
    pub risk: Model,
    _core: Core,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Risk {
    risk_prob: f64,
    risky: bool,
    supersede_prob: f64,
    loop_prob: f64,
    route: char,
    route_probs: std::collections::BTreeMap<char, f64>,
}

impl Npu {
    pub fn load(
        runtime: &Path,
        models: &Path,
        cache: &Path,
        risk_override: Option<&Path>,
    ) -> NpuResult<Self> {
        #[cfg(windows)]
        add_dll_search_dir(runtime)?;
        openvino_sys::library::load_from(runtime.join("openvino_c.dll"))?;
        let mut core = Core::new()?;
        std::fs::create_dir_all(cache)?;
        core.set_property(
            &DeviceType::NPU,
            &RwPropertyKey::CacheDir,
            path_string(cache)?,
        )?;
        let risk_path = if let Some(explicit) = risk_override {
            explicit.to_path_buf()
        } else if let Ok(env_path) = std::env::var("KIMI_CODE_EDGE_NATIVE_RISK_MODEL")
            && !env_path.trim().is_empty()
        {
            Path::new(env_path.trim()).to_path_buf()
        } else {
            let risk_v8 = models.join("mode-a-4head-v8/model_fp32.onnx");
            let risk_v7 = models.join("mode-a-4head-v7/model_fp32.onnx");
            let risk_v6 = models.join("mode-a-4head-v6/model_fp32.onnx");
            let risk_v5 = models.join("mode-a-4head-v5/model_fp32.onnx");
            if risk_v8.exists() {
                risk_v8
            } else if risk_v7.exists() {
                risk_v7
            } else if risk_v6.exists() {
                risk_v6
            } else if risk_v5.exists() {
                risk_v5
            } else {
                models.join("mode-a-4head-v3/model_fp32.onnx")
            }
        };
        let rerank_v2 = models.join("bge-reranker-base/model_v2_fp32.onnx");
        let rerank_path = if rerank_v2.exists() {
            rerank_v2
        } else {
            models.join("bge-reranker-base/model_fp16.onnx")
        };
        Ok(Self {
            embed: Model::load(&mut core, &models.join("bge-small-zh/model_fp16.onnx"), 128)?,
            rerank: Model::load(&mut core, &rerank_path, 128)?,
            risk: Model::load(&mut core, &risk_path, 256)?,
            _core: core,
        })
    }

    pub fn embeddings(&mut self, texts: &[String]) -> NpuResult<Vec<Vec<f32>>> {
        texts
            .iter()
            .map(|text| {
                let (values, shape, mask) = self.embed.infer(text, None, false)?;
                let mut pooled = match shape.as_slice() {
                    [1, width] => {
                        let w = usize::try_from(*width)?;
                        if w == 0 || w > values.len() {
                            return Err("Invalid embedding width".into());
                        }
                        values[..w].to_vec()
                    }
                    [1, seq, width] => {
                        let s = usize::try_from(*seq)?;
                        let w = usize::try_from(*width)?;
                        if s == 0 || w == 0 || s * w > values.len() {
                            return Err("Invalid embedding shape".into());
                        }
                        if self.embed.pooling == PoolingMode::Mean {
                            let mut acc = vec![0.0_f32; w];
                            let mut count = 0.0_f32;
                            for tok_idx in 0..s {
                                let m = if mask.get(tok_idx).copied().unwrap_or(0) > 0 {
                                    1.0_f32
                                } else {
                                    0.0_f32
                                };
                                if m == 0.0 {
                                    continue;
                                }
                                count += m;
                                let row = &values[tok_idx * w..(tok_idx + 1) * w];
                                for (dst, src) in acc.iter_mut().zip(row) {
                                    *dst += *src * m;
                                }
                            }
                            let denom = count.max(1e-12);
                            for slot in &mut acc {
                                *slot /= denom;
                            }
                            acc
                        } else {
                            values[..w].to_vec()
                        }
                    }
                    _ => return Err(format!("Unexpected embedding shape {shape:?}").into()),
                };
                let norm = pooled.iter().map(|value| value * value).sum::<f32>().sqrt();
                if norm > 1e-12 {
                    pooled.iter_mut().for_each(|value| *value /= norm);
                }
                Ok(pooled)
            })
            .collect()
    }

    pub fn rerank(&mut self, query: &str, documents: &[String]) -> NpuResult<Vec<f64>> {
        documents
            .iter()
            .map(|text| {
                let (values, _, _) = self.rerank.infer(query, Some(text), false)?;
                let logit = f64::from(values[0]).clamp(-40.0, 40.0);
                Ok(1.0 / (1.0 + (-logit).exp()))
            })
            .collect()
    }

    pub fn risk(&mut self, text: &str) -> NpuResult<Risk> {
        let (values, _, _) = self.risk.infer(text, None, true)?;
        let [r0, r1, s0, s1, l0, l1, a, b, c, d] = values.as_slice() else {
            return Err("Risk model must output ten logits".into());
        };
        let routes = softmax([*a, *b, *c, *d]);
        let mut best = 0;
        for index in 1..routes.len() {
            if routes[index] > routes[best] {
                best = index;
            }
        }
        let labels = ['A', 'B', 'C', 'D'];
        let round = |value: f64| (value * 100_000.0).round_ties_even() / 100_000.0;
        Ok(Risk {
            risk_prob: round(softmax([*r0, *r1])[1]),
            risky: r1 >= r0,
            supersede_prob: round(softmax([*s0, *s1])[1]),
            loop_prob: round(softmax([*l0, *l1])[1]),
            route: labels[best],
            route_probs: labels.into_iter().zip(routes.map(round)).collect(),
        })
    }
}

fn softmax<const N: usize>(logits: [f32; N]) -> [f64; N] {
    let max = f64::from(logits.iter().copied().fold(f32::NEG_INFINITY, f32::max));
    let exps = logits.map(|value| (f64::from(value) - max).exp());
    let sum: f64 = exps.iter().sum();
    exps.map(|value| value / sum)
}

#[cfg(test)]
mod tests {
    use super::{copy_preserving_tail, softmax};

    #[test]
    fn softmax_is_stable_and_normalized() {
        let probabilities = softmax([1000.0, 1001.0]);
        assert!((probabilities[0] - 0.26894).abs() < 0.00001);
        assert!((probabilities[1] - 0.73106).abs() < 0.00001);
        assert!((probabilities.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn truncation_preserves_trailing_special_and_head_tail() {
        let mut tail_only = [0_i64; 6];
        copy_preserving_tail(&[101, 1, 2, 3, 4, 5, 6, 102], &mut tail_only, false);
        assert_eq!(tail_only, [101, 1, 2, 3, 4, 102]);

        let mut head_tail = [0_i64; 6];
        copy_preserving_tail(&[101, 1, 2, 3, 4, 5, 6, 102], &mut head_tail, true);
        assert_eq!(head_tail, [101, 1, 2, 5, 6, 102]);
    }
}
