pub mod cuda;
pub mod dspark;
pub mod engine;
pub mod gguf;
pub mod model;

pub const KERNELS_CU: &str = include_str!("kernels.cu");
