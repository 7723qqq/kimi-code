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

pub struct Model {
    request: InferRequest,
    inputs: Vec<(String, Tensor)>,
    tokenizer: Tokenizer,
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
            devices,
            calls: 0,
        })
    }

    fn infer(&mut self, text: &str, pair: Option<&str>) -> NpuResult<(Vec<f32>, Vec<i64>)> {
        let encoding = match pair {
            Some(other) => self.tokenizer.encode((text, other), true)?,
            None => self.tokenizer.encode(text, true)?,
        };
        for (name, tensor) in &mut self.inputs {
            let source = match name.as_str() {
                "input_ids" => encoding.get_ids(),
                "attention_mask" => encoding.get_attention_mask(),
                "token_type_ids" => encoding.get_type_ids(),
                _ => return Err(format!("Unsupported OpenVINO tensor: {name}").into()),
            };
            let data = tensor.get_data_mut::<i64>()?;
            data.fill(0);
            for (dest, id) in data.iter_mut().zip(source) {
                *dest = i64::from(*id);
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
        Ok((values, shape))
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
    pub fn load(runtime: &Path, models: &Path, cache: &Path) -> NpuResult<Self> {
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
        let risk_v6 = models.join("mode-a-4head-v6/model_fp32.onnx");
        let risk_v5 = models.join("mode-a-4head-v5/model_fp32.onnx");
        let risk_path = if risk_v6.exists() {
            risk_v6
        } else if risk_v5.exists() {
            risk_v5
        } else {
            models.join("mode-a-4head-v3/model_fp32.onnx")
        };
        Ok(Self {
            embed: Model::load(&mut core, &models.join("bge-small-zh/model_fp16.onnx"), 128)?,
            rerank: Model::load(
                &mut core,
                &models.join("bge-reranker-base/model_fp16.onnx"),
                128,
            )?,
            risk: Model::load(&mut core, &risk_path, 256)?,
            _core: core,
        })
    }

    pub fn embeddings(&mut self, texts: &[String]) -> NpuResult<Vec<Vec<f32>>> {
        texts
            .iter()
            .map(|text| {
                let (mut values, shape) = self.embed.infer(text, None)?;
                let width = match shape.as_slice() {
                    [1, width] | [1, _, width] => usize::try_from(*width)?,
                    _ => return Err(format!("Unexpected embedding shape {shape:?}").into()),
                };
                if width == 0 || width > values.len() {
                    return Err("Invalid embedding width".into());
                }
                values.truncate(width);
                let norm = values.iter().map(|value| value * value).sum::<f32>().sqrt();
                if norm > 1e-12 {
                    values.iter_mut().for_each(|value| *value /= norm);
                }
                Ok(values)
            })
            .collect()
    }

    pub fn rerank(&mut self, query: &str, documents: &[String]) -> NpuResult<Vec<f64>> {
        documents
            .iter()
            .map(|text| {
                let (values, _) = self.rerank.infer(query, Some(text))?;
                let logit = f64::from(values[0]).clamp(-40.0, 40.0);
                Ok(1.0 / (1.0 + (-logit).exp()))
            })
            .collect()
    }

    pub fn risk(&mut self, text: &str) -> NpuResult<Risk> {
        let (values, _) = self.risk.infer(text, None)?;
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
    use super::softmax;

    #[test]
    fn softmax_is_stable_and_normalized() {
        let probabilities = softmax([1000.0, 1001.0]);
        assert!((probabilities[0] - 0.26894).abs() < 0.00001);
        assert!((probabilities[1] - 0.73106).abs() < 0.00001);
        assert!((probabilities.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }
}
