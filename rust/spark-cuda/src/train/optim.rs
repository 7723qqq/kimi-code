use std::ffi::c_void;
use std::path::Path;

use super::*;

impl SparkLoraTrainer {
    pub fn zero_grads(&self) -> Result<(), String> {
        for l in &self.loras {
            for p in [&l.qkv, &l.out, &l.gate, &l.up, &l.down] {
                self.ctx.zero_async(p.da_f32, p.rank * p.k_in * 4)?;
                self.ctx.zero_async(p.db_f32, p.n_out * p.rank * 4)?;
            }
        }
        self.ctx.sync()
    }

    pub fn reset_optimizer(&mut self) -> Result<(), String> {
        for l in &self.loras {
            for p in [&l.qkv, &l.out, &l.gate, &l.up, &l.down] {
                let an = p.rank * p.k_in * 4;
                let bn = p.n_out * p.rank * 4;
                self.ctx.zero_async(p.da_f32, an)?;
                self.ctx.zero_async(p.ma_f32, an)?;
                self.ctx.zero_async(p.va_f32, an)?;
                self.ctx.zero_async(p.db_f32, bn)?;
                self.ctx.zero_async(p.mb_f32, bn)?;
                self.ctx.zero_async(p.vb_f32, bn)?;
            }
        }
        self.adam_step = 0;
        self.ctx.sync()
    }

    pub fn load_lora_weights_from_gguf<P: AsRef<Path>>(&self, path: P) -> Result<(), String> {
        let mut gguf = crate::gguf::GgufFile::open(path)?;
        let mut loaded = 0usize;
        for (li, l) in self.loras.iter().enumerate() {
            for (name, p) in [
                ("attn_qkv", &l.qkv),
                ("attn_output", &l.out),
                ("ffn_gate", &l.gate),
                ("ffn_up", &l.up),
                ("ffn_down", &l.down),
            ] {
                let ka = format!("blk.{li}.{name}.weight.lora_a");
                let kb = format!("blk.{li}.{name}.weight.lora_b");
                if !gguf.tensors.contains_key(&ka) || !gguf.tensors.contains_key(&kb) {
                    continue;
                }
                let (ia, ra) = gguf.read_tensor_bytes(&ka)?;
                let (ib, rb) = gguf.read_tensor_bytes(&kb)?;
                if ia.ggml_type != crate::gguf::GgmlType::F16 || ib.ggml_type != crate::gguf::GgmlType::F16 {
                    return Err("expected F16 GGUF LoRA tensors".into());
                }
                let mut af = Vec::with_capacity(p.rank * p.k_in * 4);
                let mut ab = Vec::with_capacity(p.rank * p.k_in * 2);
                for c in ra.chunks_exact(2) {
                    let v = half::f16::from_bits(u16::from_le_bytes(c.try_into().unwrap())).to_f32();
                    af.extend_from_slice(&v.to_le_bytes());
                    ab.extend_from_slice(&bf16::from_f32(v).to_le_bytes());
                }
                let mut bf = Vec::with_capacity(p.n_out * p.rank * 4);
                let mut bb = Vec::with_capacity(p.n_out * p.rank * 2);
                for c in rb.chunks_exact(2) {
                    let v = half::f16::from_bits(u16::from_le_bytes(c.try_into().unwrap())).to_f32();
                    bf.extend_from_slice(&v.to_le_bytes());
                    bb.extend_from_slice(&bf16::from_f32(v).to_le_bytes());
                }
                self.ctx.htod_async(p.a_f32, &af)?;
                self.ctx.htod_async(p.a_bf16, &ab)?;
                self.ctx.htod_async(p.b_f32, &bf)?;
                self.ctx.htod_async(p.b_bf16, &bb)?;
                loaded += 1;
            }
        }
        if loaded == 0 {
            return Err("GGUF LoRA contains no matching tensors".into());
        }
        self.ctx.sync()
    }

    pub fn read_lora_grad(&self, layer_idx: usize, proj: &str) -> Result<(Vec<f32>, Vec<f32>), String> {
        let l = &self.loras[layer_idx];
        let p = match proj {
            "qkv" => &l.qkv,
            "out" => &l.out,
            "gate" => &l.gate,
            "up" => &l.up,
            "down" => &l.down,
            other => return Err(format!("unknown proj {other}")),
        };
        let mut da_b = vec![0u8; p.rank * p.k_in * 4];
        let mut db_b = vec![0u8; p.n_out * p.rank * 4];
        self.ctx.dtoh_sync(&mut da_b, p.da_f32)?;
        self.ctx.dtoh_sync(&mut db_b, p.db_f32)?;
        Ok((
            da_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(),
            db_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(),
        ))
    }

    pub fn step_adamw(&mut self, lr: f32, weight_decay: f32, max_grad_norm: f32) -> Result<f32, String> {
        self.ctx.zero_async(self.d_grad_norm_sq, 4)?;
        for (li, l) in self.loras.iter().enumerate() {
            if !self.layer_active[li] {
                continue;
            }
            for p in [&l.qkv, &l.out, &l.gate, &l.up, &l.down] {
                for (g, mut n) in [(p.da_f32, p.rank * p.k_in), (p.db_f32, p.n_out * p.rank)] {
                    self.ctx.launch(self.k.grad_norm_sq, (64, 1, 1), (256, 1, 1), 0, &mut [
                        (&g as *const u64) as *mut c_void,
                        (&self.d_grad_norm_sq as *const u64) as *mut c_void,
                        (&mut n as *mut usize) as *mut c_void,
                    ])?;
                }
            }
        }
        let mut norm_bytes = [0u8; 4];
        self.ctx.dtoh_sync(&mut norm_bytes, self.d_grad_norm_sq)?;
        let gnorm = f32::from_le_bytes(norm_bytes).sqrt();
        let grad_scale = if max_grad_norm > 0.0 && gnorm > max_grad_norm {
            max_grad_norm / (gnorm + 1e-6)
        } else {
            1.0
        };

        self.adam_step += 1;
        let beta1 = 0.9f32;
        let beta2 = 0.999f32;
        let eps = 1e-8f32;
        let bc1_inv = 1.0f32 / (1.0f32 - beta1.powi(self.adam_step as i32));
        let bc2_inv = 1.0f32 / (1.0f32 - beta2.powi(self.adam_step as i32));

        for (li, l) in self.loras.iter().enumerate() {
            if !self.layer_active[li] {
                continue;
            }
            for p in [&l.qkv, &l.out, &l.gate, &l.up, &l.down] {
                let mut an = p.rank * p.k_in;
                let mut bn = p.n_out * p.rank;
                let (mut lr_v, mut b1, mut b2, mut ep, mut wd, mut c1, mut c2, mut gs) =
                    (lr, beta1, beta2, eps, weight_decay, bc1_inv, bc2_inv, grad_scale);
                self.launch_1d(self.k.adamw_step, an, &mut [
                    (&p.a_f32 as *const u64) as *mut c_void,
                    (&p.a_bf16 as *const u64) as *mut c_void,
                    (&p.da_f32 as *const u64) as *mut c_void,
                    (&p.ma_f32 as *const u64) as *mut c_void,
                    (&p.va_f32 as *const u64) as *mut c_void,
                    (&mut an as *mut usize) as *mut c_void,
                    (&mut lr_v as *mut f32) as *mut c_void,
                    (&mut b1 as *mut f32) as *mut c_void,
                    (&mut b2 as *mut f32) as *mut c_void,
                    (&mut ep as *mut f32) as *mut c_void,
                    (&mut wd as *mut f32) as *mut c_void,
                    (&mut c1 as *mut f32) as *mut c_void,
                    (&mut c2 as *mut f32) as *mut c_void,
                    (&mut gs as *mut f32) as *mut c_void,
                ])?;
                self.launch_1d(self.k.adamw_step, bn, &mut [
                    (&p.b_f32 as *const u64) as *mut c_void,
                    (&p.b_bf16 as *const u64) as *mut c_void,
                    (&p.db_f32 as *const u64) as *mut c_void,
                    (&p.mb_f32 as *const u64) as *mut c_void,
                    (&p.vb_f32 as *const u64) as *mut c_void,
                    (&mut bn as *mut usize) as *mut c_void,
                    (&mut lr_v as *mut f32) as *mut c_void,
                    (&mut b1 as *mut f32) as *mut c_void,
                    (&mut b2 as *mut f32) as *mut c_void,
                    (&mut ep as *mut f32) as *mut c_void,
                    (&mut wd as *mut f32) as *mut c_void,
                    (&mut c1 as *mut f32) as *mut c_void,
                    (&mut c2 as *mut f32) as *mut c_void,
                    (&mut gs as *mut f32) as *mut c_void,
                ])?;
            }
        }
        self.ctx.sync()?;
        Ok(gnorm)
    }

    pub fn save_gguf<P: AsRef<Path>>(&self, path: P) -> Result<(), String> {
        let mut tensors = Vec::with_capacity(T_N_LAYERS * 10);
        for (li, l) in self.loras.iter().enumerate() {
            if !self.layer_active[li] {
                continue;
            }
            for (proj_name, p) in [
                ("attn_qkv", &l.qkv),
                ("attn_output", &l.out),
                ("ffn_gate", &l.gate),
                ("ffn_up", &l.up),
                ("ffn_down", &l.down),
            ] {
                let mut a_b = vec![0u8; p.rank * p.k_in * 4];
                let mut b_b = vec![0u8; p.n_out * p.rank * 4];
                self.ctx.dtoh_sync(&mut a_b, p.a_f32)?;
                self.ctx.dtoh_sync(&mut b_b, p.b_f32)?;
                let a_f32: Vec<f32> = a_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
                let b_f32: Vec<f32> = b_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
                tensors.push(GgufTensorF16 {
                    name: format!("blk.{li}.{proj_name}.weight.lora_a"),
                    dims: [p.k_in as u64, p.rank as u64],
                    data_f16: f32_slice_to_f16_bits(&a_f32),
                });
                tensors.push(GgufTensorF16 {
                    name: format!("blk.{li}.{proj_name}.weight.lora_b"),
                    dims: [p.rank as u64, p.n_out as u64],
                    data_f16: f32_slice_to_f16_bits(&b_f32),
                });
            }
        }
        write_lora_gguf(path, self.cfg.alpha, &tensors)
    }

    pub fn snapshot_loras_cpu(&self) -> Result<Vec<(Vec<f32>, Vec<f32>)>, String> {
        let mut out = Vec::with_capacity(T_N_LAYERS * 5);
        for l in &self.loras {
            for p in [&l.qkv, &l.out, &l.gate, &l.up, &l.down] {
                let mut a_b = vec![0u8; p.rank * p.k_in * 4];
                let mut b_b = vec![0u8; p.n_out * p.rank * 4];
                self.ctx.dtoh_sync(&mut a_b, p.a_f32)?;
                self.ctx.dtoh_sync(&mut b_b, p.b_f32)?;
                out.push((
                    a_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(),
                    b_b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(),
                ));
            }
        }
        Ok(out)
    }

    pub fn restore_loras_cpu(&self, snap: &[(Vec<f32>, Vec<f32>)]) -> Result<(), String> {
        let mut idx = 0usize;
        for l in &self.loras {
            for p in [&l.qkv, &l.out, &l.gate, &l.up, &l.down] {
                let (af, bf) = &snap[idx];
                idx += 1;
                let ab: Vec<u8> = af.iter().flat_map(|v| bf16::from_f32(*v).to_le_bytes()).collect();
                let bb: Vec<u8> = bf.iter().flat_map(|v| bf16::from_f32(*v).to_le_bytes()).collect();
                let afb: Vec<u8> = af.iter().flat_map(|v| v.to_le_bytes()).collect();
                let bfb: Vec<u8> = bf.iter().flat_map(|v| v.to_le_bytes()).collect();
                self.ctx.htod_async(p.a_f32, &afb)?;
                self.ctx.htod_async(p.a_bf16, &ab)?;
                self.ctx.htod_async(p.b_f32, &bfb)?;
                self.ctx.htod_async(p.b_bf16, &bb)?;
            }
        }
        self.ctx.sync()
    }
}
