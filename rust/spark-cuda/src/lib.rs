pub mod cublas;
pub mod cuda;
pub mod dspark;
pub mod engine;
pub mod gguf;
pub mod gguf_writer;
pub mod gpu_lock;
pub mod grammar;
pub mod lora;
pub mod model;
pub mod pointer_head;
pub mod qwen4;
pub mod safetensors;
pub mod train;

pub const KERNELS_CU: &str = concat!(
    include_str!("kernels/common.cuh"),
    include_str!("kernels/gemm_scalar.cu"),
    include_str!("kernels/norm_act.cu"),
    include_str!("kernels/gemm_fast.cu"),
    include_str!("kernels/attention.cu"),
    include_str!("kernels/dspark.cu"),
    include_str!("kernels/gemm_mma.cu"),
    include_str!("kernels/lora.cu"),
    include_str!("kernels/gemm_batch_mma.cu"),
    include_str!("kernels/nvfp4.cu"),
    include_str!("kernels/nvfp4_kv.cu"),
    include_str!("kernels/nvfp4_sm100.cu"),
    "\n",
    include_str!("kernels/nvfp4_sm120_sim.cu"),
    "\n",
    include_str!("kernels/nvfp4_sm120_full_sim.cu"),
    "\n",
    include_str!("kernels/nvfp4_sm120_ext_sim.cu"),
    "\n",
    include_str!("kernels/nvfp4_sm120_complete_sim.cu"),
);
pub const TRAIN_KERNELS_CU: &str = include_str!("train_kernels.cu");
