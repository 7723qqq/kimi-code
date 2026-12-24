# 本地双模边缘协处理器与 Rust 运行时设计方案（记忆 / 小审查 / 思考修改）

> **文档状态**：v0.4.1（持续迭代的活文档 / Living Document）  
> **更新日期**：2026-12-24  
> **适用项目**：`kimi-code`（关联 `packages/agent-core-v2` 与 `rust/`）

## 0. 文档定位与核心范式转变（v0.3 → v0.4）

v0.3 把本模块误设计成了“带 1M 上下文、能聊能蒸馏的生成式小 LLM Sidecar”。**v0.4 彻底纠偏**：它从来不是主力输出模型，而是类似 **Jev / `Jev-Mem`（`arXiv:2609.23986v1`）但可扩展短生成** 的 **Hybrid System-One 边缘协处理器**。

用一个 **`1.7B–4B` 共享基座 + 多任务轻量 LoRA 槽位**，通过**双模统一接口**替代 `kimi-code` 中的多种边缘小模块：

| 运行模式 | 定位 | 典型任务 | 输出形态与目标延迟 |
| --- | --- | --- | --- |
| **Mode A：`decide`**<br>（类 Jev 0-token） | 单次 prefill 直接读 logits / 校准概率，**无解码循环** | - 记忆冲突二判（`Noul`）<br>- 去重 / 合并 / 淘汰（`Choice`: `keep \| merge \| evict \| supersede`）<br>- 检索路由、相关性打分、证据停止门控（`Score` / `Noul`）<br>- 工具执行 / 写入前的风险预审门禁<br>- 主模型推理轨迹是否跑偏/重复的快速检测 | 结构化概率分布 + 校准置信度<br>**几十毫秒** |
| **Mode B：`edit_short`**<br>（有界短生成） | 短上下文（通常 `256–4K`）+ `llguidance` 约束解码，**严格限制输出长度** | - **记忆模块**：`labelConcept`（2–5 词）、`FactCard` / `VisionDigest` 紧凑摘要与合并提案<br>- **小审查（Micro-Review）**：diff / 结论核验，输出带 `sourceRefs` 的问题清单与最小修正提示<br>- **思考修改（Thought Edit）**：剪枝、压缩、纠偏主 System-Two 模型的中间推理片段 | 紧凑 JSON / 短补丁 / 短标签<br>**亚秒~2 秒** |

**为什么双模彻底改变了工程复杂度**：
- 绝不承载主力长文/代码生成，也**不需要 128K–1M KV cache**；
- `decide` 热路径**零 JSON 解析崩溃、零 schema 违规**；
- 训练聚焦**短序列（`256–2K`）+ 小 rank LoRA / 校准分类头**，彻底绕开 128K 序列或 GDN/QSA chunk-parallel 反向内核的泥潭。

---

## 1. `kimi-code` 现有代码对接与硬红线

已核实的仓库现状约束：

| 现有模块 | 路径 | 已核实关键细节 | 双模协处理器接入方式 |
| --- | --- | --- | --- |
| **Desktop Rust Workspace** | `rust/Cargo.toml` | `members = ["desktop-spike", "desktop"]`, `exclude = ["port-conversation"]`, `resolver = "2"`；钉死 `gpui-kit = "0.13"`, `gpui-webview = "0.13"`, `wry = "0.57"` | **`rust/memory-llm` 必须作为独立 Cargo Workspace**，绝不污染桌面端编译图 |
| **Associative Memory** | `src/features/associativeMemory/embeddings.ts` | Loopback（`localhost`, `::1`, `127.x.x.x`）免 API Key；`DEFAULT_EMBEDDINGS_TIMEOUT_MS = 5_000`；环境变量 `KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_{URL,API_KEY,MODEL,TIMEOUT_MS,RERANKER}` | **Mode A**：`reconsolidate` 冲突二判（`Noul`）与 `Atom` 权重/路由；**Mode B**：`labelConcept`（`labelSource: 'llm'`） |
| **Project Memory** | `src/app/memory/memoryStore.ts` | `node:sqlite`（`DatabaseSync`），`STORE_FILE = 'memory.sqlite'`，`RECONCILE_INTERVAL_MS = 600_000`，`BEGIN IMMEDIATE` 事务，内置倒排索引（`PostingRow` + `tokenize`）与 `fingerprint` | **Mode A**：候选保留/合并/淘汰；**Mode B**：合并提案；**TS 侧保持唯一写入口** |
| **Return Shaping** | `src/features/returnShaping/types.ts` | `FactCard`（`verifiedChanges` 要求 `verifyExit: 0`、`eliminatedHypotheses` 含 `errorSig`、`establishedConstraints`、`openFacts`）+ `EpochFoldDecision`（`soft_watermark` / `hard_watermark` / `cache_missed`） | **Mode B**：Epoch 折叠异步蒸馏 `FactCard`；同时作为自监督训练信号源 |
| **Context Projector** | `src/agent/contextProjector/` | `MEDIA_DEGRADE_KEEP_RECENT = 2` 历史媒体驱逐 | 驱逐前调用冻结视觉塔（`ort` / `fastembed-rs`）生成 `VisionDigest` + SHA-256 缓存 |
| **Git Memory** | `src/features/gitMemory/` | `bun run check:git-memory` 强门禁 | **严禁接入（硬红线）**：保持严格零 LLM |
| **代码规范门禁** | `packages/agent-core-v2` | `bun run check:no-comments` | 新增 TS 客户端/胶水代码严禁包含注释 |

### 五条工程硬红线

1. **严守 `git-memory` 零 LLM** 与 `packages/agent-core-v2` 无注释门禁。
2. **专用 Embedding / EBM Reranker 不被替代**：高频向量召回仍走专用小 Embedding + `energyReranker`。
3. **单一写入者（Single-Writer Ownership）**：`memory.sqlite` 仅由 TS 侧写入，避免 Windows 下跨进程 `SQLITE_BUSY`；Rust 侧仅做无状态计算与 Adapter 托管，TS 校验 `fingerprint` 后以 `BEGIN IMMEDIATE` 落库。
4. **Grounded 校验**：`edit_short`（记忆抽取 / 小审查）输出必须带 `sourceRefs`（回执 ID / 路径 / 行号区间），写入前由 TS 确定性校验真实存在；`decide` 决策结果记录概率、置信度与阈值追踪（对齐 `Jev-Mem`）。
5. **快慢双速记忆严格隔离**（对标 *Dual-Layer Agentic Memory*, `arXiv:2608.22215v2` & *Raw-RAG*, `arXiv:2610.30755v1` & *Sleep-time Compute*, `arXiv:2504.13171`）：
   - **非参数记忆（`memory.sqlite` + `associativeMemory` + 睡眠期离线上下文重写）** 是最强基线，承接一切**易变事实**，保证 O(1) 更新与彻底删除；
   - **参数记忆（LoRA）** 仅固化**稳定技能、审查规则、项目术语与风格**（防止 `Partial Absorption` 拒答变错答与 `Parametric Interference` 对答变错答）。

---

## 2. 基座模型选型：双锚点规划（2026-12-24 核实）

### 2.1 近期主力基座：讯飞 `Spark-X2.6-4B` / `1.7B`（Apache 2.0）

| 属性 | `Spark-X2.6-4B` | `Spark-X2.6-1.7B` | 工程意义与避坑 |
| --- | --- | --- | --- |
| **发布时间** | 2026-10-21 | 2026-10-27 | 基于 `Spark-X2.5` 后训练升级 |
| **架构标识** | `model_type: "spark2_5"`（`Spark2_5ForCausalLM`） | 同上 | 无 GDN / QSA / MoE / Engram / 4-stream HC |
| **参数 / 层数** | **4.11B**（BF16 ~`7.66 GiB`），**36 层** | **~1.71B**（BF16 ~`3.42 GB`），**28 层** | 边缘常驻体积理想；Q4 约 `1.2–2.8 GiB` |
| **注意力配比** | **`9 × (3 sliding_512 + 1 full)`**（27 滑窗 / 9 全局） | **`7 × (3 sliding_512 + 1 full)`**（21 滑窗 / 7 全局，2026-12-24 已核实 raw `config.json`） | 仅 1/4 层维护全长 KV |
| **隐藏维 / MLP** | `hidden=2560`, `inter=10240`, **`hidden_act="gelu"`** | `hidden=2048`, `inter=6656`, **`hidden_act="gelu"`** | **GELU-gated，不是 SwiGLU** |
| **GQA / 门控** | `16 Q / 4 KV`, `head_dim=256`, **`headwise_attn_output_gate=true`** | `8 Q / 2 KV`, `head_dim=256`, **`headwise_attn_output_gate=true`** | 必须实现 sigmoid headwise 输出门控 |
| **RoPE / 词表** | Full: `theta=5M, partial=0.25`；Sliding: `theta=10K, partial=1.0`；`vocab=131,072`, **`tie_word_embeddings=true`** | 同 4B（Full: `theta=5M, partial=0.25`；Sliding: `theta=10K, partial=1.0`；`vocab=131,072`, `tie_word_embeddings=true`, `rms_norm_eps=1e-6`, `bos/eos/pad=0/1/2`） | **双 RoPE 参数**；Chat 模板非 ChatML（`<｜start▁of▁sentence｜><|System|>` / `<|User|>` / `<|Bot|></think>`） |
| **思考控制** | 原生 `none` / `low` / `high` | 同上 | Mode A / 短抽取强制 `none` |
| **模态 / 运行时** | **纯文本**；`llama.cpp >= b10828` 原生支持；`transformers==4.57.1` 需 `trust_remote_code=True` | 同上 | 视觉统一外挂冻结编码器（`ort` + `fastembed-rs` / `usls`） |

**`Spark-X2.6-4B` 精确 KV cache 账（BF16，`4,096 B/tok/layer` + 固定滑窗 `54.00 MiB`）**：
- **边缘工作窗口 `4K`**：`~0.19 GiB`（完全可忽略——这就是为什么双模协处理器不在乎 1M 账）
- 参考边界：`32K = 1.18 GiB` | `128K = 4.55 GiB` | `256K = 9.05 GiB` | `1M = 36.05 GiB`（远大于 `7.66 GiB` 权重，**严禁在端侧盲开 1M**）。

### 2.2 预留槽位：`Qwen4` 家族现状与真实结构

- **官方开源现状（截至 2026-12-24）**：**仅有 `Qwen/Qwen4-35B-A3B`**（2026-12-03/04 发布，Apache 2.0，多模态 + 1M 上下文）；`Qwen4-Max` 为闭源 API；**官方 `Qwen4-4B / 9B / 27B` 尚未发布**（仅在部分推理引擎 PR 中出现字符串；避坑社区零训练剪枝版）。
- **`Qwen4-35B-A3B` 真实存储参数陷阱**：BF16 safetensors 清单实为 **`56.82B`（`105.84 GiB`）**，不是单纯 35B：
  - MoE 主干 `35.0B`（激活 `3B–3.8B`，256 experts，top-8 routed + 1 shared）；
  - Layer-2 **Engram / PLE N-gram 查找表 `20.48B`**（BF16 `38.15 GiB` / Q8 `19.07 GiB` / Q4 `9.54 GiB`，可卸载至 Host RAM / NVMe）；
  - **MTP** 投机层 `~2B` + **视觉塔 `0.45B`**；
  - 40 层结构：`10 × (3 × Gated DeltaNet + 1 × QSA 稀疏注意力)` + **4-stream 门控残差（`hc_count=4, hc_lowrank=256`）**。
- **在方案中的定位**：
  - **不是**普通开发机常驻边缘协处理器（体量不匹配）；
  - **高配 / 团队内网档可选**（`UD-Q4_K_XL` / `UD-IQ4_XS` 配合 `--load-mode mmap -ot per_layer_token_embd=CPU` 可跑进 24 GB VRAM；Unsloth 注意力 LoRA 可压进 8 GB VRAM + 32 GB RAM）；
  - 在 Rust trait 层预留 `ModelFamilySlot`（含 `Gdn` / `Qsa` / `HyperConnection4` / `EngramTable` 扩展点），等官方 `Qwen4-4B` 发布后平滑接入。

---

## 3. Windows + CUDA 13.x 与 Rust 训推生态核实（2026-12-24）

### 3.1 CUDA Toolkit 真实版本与 Windows 工具链

- 最新正式版：**`CUDA Toolkit 13.5 Update 1`（`13.5.1`）**（2026-12-09 发布，`nvcc 13.5.79`）。
- **重要破坏性变化**：
  - `CUDA 13.0` 起已放弃 Maxwell / Pascal / Volta（计算能力 `< 7.5`），旧卡停留在 CUDA 12.x + R580；
  - **Windows 自 CUDA 13.1 起不再捆绑驱动**，`13.5` 新特性需单独安装 `R620+`（兼容旧 13.x 需 `>= 580`）；
  - **VS 2026（`18.x` / MSVC `195x`）文档与现实存在落差**：安装指南 Table 1 标为 **YES**，但 Table 3 漏了 `v180` `.props` 路径；社区在 `nvcc 13.4.59` 上实测出现过 `Host compiler targets unsupported OS`（`13.5.79` 是否彻底修复待本地验证）。

### 3.2 推理、视觉与约束解码栈

| 组件 | 当前核实状态 | 选型定位与真实注意点 |
| --- | --- | --- |
| **`llama.cpp`（`llama-cpp-2` / `llama-cpp-4`）** | 官方发布 **`Windows x64 (CUDA 13) - CUDA 13.5 DLLs`** 与 Vulkan 预编译包；`spark2_5` 自 `b10828` 支持；动态运行时 LoRA（`/lora-adapters`、`llama_set_adapters_lora`） | **Windows 主力推理后端**（CUDA / Vulkan / CPU / Metal 全通）。注：`#19217 / #21552 / #25960 / #22186` 均已被 `stale / not planned` 自动关单（无关联验证修复 PR），需在自建压测里验证 LoRA 切换显存稳定性；不支持视觉层（`mmproj`）LoRA |
| **`mistral.rs` (`v0.9.5`)** | 原生 PEFT SafeTensors 动态 LoRA + `llguidance`；Linux 有预编译 CUDA 包 | **Windows 暂不作为默认主后端**：**无 Windows 预编译 CUDA 包**（仅源码编译，`sm_80` 起步）、**无 Vulkan/WGPU**，存在活跃 Windows LLP64 bug **`#2575`**（Rotary CUDA kernel 把 `int64` 当 32 位 `c_long` 传）、`#2598`（Windows CPU zip 下载失败）、`#2569`（多 LoRA batch 线性变慢） |
| **`llguidance`**（纯 Rust） | 亚毫秒级 JSON Schema → Token Mask 编译 | **Mode B（`edit_short`）标配**；Mode A（`decide`）直接读 logits，不经过 `llguidance` |
| **`ort` (`2.0.0-rc.15`) + `fastembed-rs` / `usls`** | 冻结视觉/Embedding 分离方案（`SigLIPv2` / `Qwen3-VL-Embedding-2B`），CPU DLL 约 20 MB | **多模态解耦方案**。注意：**DirectML 已进入维护/弃用状态**，转向 Windows ML IHV EP / WebGPU EP / CPU |
| **`Candle` (`0.11.1`)** | 偏推理；无 Vulkan/DirectML | 不作主栈；**`#3605`** 显示 `candle-flash-attn-v3` 在 CUDA 13.x 下编不过 |

### 3.3 训练栈真实边界（`Burn` / `CubeCL` vs 外部 PyTorch/Unsloth）

先区分**“AI 可折叠的代码实现”**与**“框架/编译器的真实硬墙”**：

- **AI 可快速折叠（附 PyTorch 数值对拍单测）**：
  - `Spark-X2.6` 4 个非标层（`headwise_attn_output_gate`、GELU-gated MLP、`tie_word_embeddings`、双 RoPE）；
  - `burn#6462` 绕行：~30 行自定义 factored `LoraLinear`（`x @ base + scale * ((x @ a) @ b)`），省掉每步 dense 组合的 ~2× 显存开销；
  - `burn#6464` 绕行：将 LoRA `A` 初始化改为 HF PEFT 的 `kaiming_uniform_(a=sqrt(5))`；
  - `burn#6450` 绕行：在 `CrossEntropyLoss` / `gather` 边界校验 index 范围或改用 `pad_tokens`（避开 `-100` 在 CUDA 抛 `700` 污染设备、在 Vulkan 静默把 loss 减半）；
  - `burn-store` 手写 PEFT `adapter_config.json` + key remapper 导出器。
- **即使有 AI 也客观存在的底层硬墙**：
  - **`cudarc v0.19.10` 天花板**：crates.io 最新版最高支持到 **`CUDA 13.4`（`cuda-13040`）**，尚未支持 `13.5`；`burn-cuda` 的 `main` README 仍滞后写着 CUDA 12.x；
  - **多 worker DataLoader 显存池未回收**：`burn#4792` 的 `#5073`（`v0.22.0`）仅修了跨 epoch 复用持久化 worker；**`burn#6505`** 证实重建多 worker `DataLoader` 时，每线程的 CUDA stream 内存池仍不回收；
  - **Windows `f16` 编译与精度坑**：`burn#6692`（Windows 11 + CUDA 13.2 下 `f16` attention 编译卡几分钟）、`burn#6584`（`f16` conv 直接 `f16` 累加）；`burn#6673`（Vulkan + `fusion` + `f16` 下 `is_nan` 漏检，不影响 CUDA）；
  - **反向吞吐墙（`arXiv:2609.25008v1`）**：Burn 实测反向吞吐约理论 matmul 峰值的 **~3%**（比 PyTorch 慢 **36.5×**），多 B 规模开 `fusion` 曾触发 segfault（`#4347`）；`cubek-attention-backward` 仍在 `0.4.0-pre` 朴素实现阶段，**无 GDN / QSA chunk-parallel 反向内核**。
- **已澄清的误判（不再作为阻塞项）**：`cubecl#2451` 仅限 Chrome WebGPU + 手动补丁强开 `subgroups`（原生 Windows DX12/Vulkan 均 `0/99`）；`cubecl#2323` 原单为 Linux x86_64 故意超显存分配。

**工程决策**：将训练抽象在 `ConsolidationTrainer` trait 后，同时支持：
1. **短序列轻任务 Trainer（Burn，可选 feature `burn-train`）**：仅用于 `256–2K` 短序列的分类/校准头与小 rank Language-Only LoRA 验证（固定长驻 worker、禁用 `f16` fusion、pin `CUDA 13.4` 匹配 `cudarc`）；
2. **外部重训练后端（Python `Unsloth` / `LLaMA-Factory` / PyTorch）**：当需要高吞吐多任务 LoRA 批训（如 `memory` / `micro-review` / `thought-edit`）或大卡 `Qwen4` 时无缝接管，统一导出标准 **PEFT `adapter_model.safetensors` → F16 GGUF LoRA** 给 Rust 运行时加载。

---

## 4. 独立 Rust Workspace 与双模核心契约（`rust/memory-llm/`）

```text
rust/
├── Cargo.toml                  # 维持 ["desktop-spike", "desktop"]，零污染
├── desktop/
└── memory-llm/                 # 独立 Cargo workspace（独立 sidecar 二进制）
    ├── Cargo.toml              # features: ["llama-cuda", "llama-vulkan", "mistralrs-metal", "ort-vision", "burn-train"]
    └── src/
        ├── main.rs             # Sidecar CLI、idleUnloadMs 显存回收、优雅退出
        ├── backend/            # llama.cpp (Windows CUDA 13.5 / Vulkan) + mistral.rs (macOS/Linux) + OpenAI HTTP 代理
        ├── mode_decide/        # Mode A: 单次 prefill logits 提取、softmax/sigmoid 温度校准、Noul/Choice/Score
        ├── mode_edit/          # Mode B: schemars -> llguidance 有界短生成、输出 token 硬上限
        ├── vision/             # ort / fastembed-rs 冻结视觉塔 + SHA-256 LRU 缓存
        ├── adapter/            # 共享基座多任务槽位（memory / micro-review / thought-edit / project-style）
        ├── trainer/            # ConsolidationTrainer (Burn 短序列可选 + 外部 PyTorch/Unsloth 桥接)
        ├── scheduler/          # 前台抢占、有界队列、dead_letter.jsonl、per-session 串行 drain
        └── server/             # Axum loopback HTTP (127.0.0.1 / ::1)
```

### 核心 Trait 草案

```rust
pub enum TaskSlot {
    Memory,
    MicroReview,
    ThoughtEdit,
    ProjectStyle(String), // scope_key
}

pub enum DecisionQuestion {
    Noul { id: String, prompt: String },
    Choice { id: String, prompt: String, options: Vec<String> },
    Score { id: String, prompt: String, levels: Vec<String> },
}

pub struct DecisionAnswer {
    pub id: String,
    pub probs: Vec<f32>,
    pub selected: Option<usize>,
    pub expected_score: Option<f32>,
    pub confidence: f32,
}

pub trait EdgeCoProcessorBackend: Send + Sync {
    /// Mode A: 类 Jev 单次前向零生成决策
    fn decide(
        &self,
        slot: &TaskSlot,
        state: &str,
        questions: &[DecisionQuestion],
    ) -> impl Future<Output = Result<Vec<DecisionAnswer>, EngineError>> + Send;

    /// Mode B: 有界短生成（记忆蒸馏 / 小审查 / 思考修改）
    fn edit_short<T: serde::de::DeserializeOwned + schemars::JsonSchema>(
        &self,
        slot: &TaskSlot,
        req: ShortEditRequest,
    ) -> impl Future<Output = Result<T, EngineError>> + Send;

    fn swap_adapter(&self, slot: &TaskSlot, manifest: Option<&AdapterManifest>) -> Result<(), EngineError>;
    fn unload_weights(&self) -> Result<(), EngineError>;
}
```

### Loopback HTTP 端点（对齐 `embeddings.ts` 规范）

- 仅绑定 `127.0.0.1` / `::1`，复用 `5_000ms` 基础超时、熔断与降级策略（Sidecar 挂掉/超时时主对话零阻塞，回退确定性规则）：
  - `POST /v1/decide`：Mode A 批量并行决策（`Noul` / `Choice` / `Score` + 置信度）；
  - `POST /v1/memory/label`、`POST /v1/memory/distill`、`POST /v1/memory/reconcile`：记忆替代；
  - `POST /v1/review/check`：小审查（可先内部过 Mode A 门禁，可疑时切 Mode B 返回带 `sourceRefs` 的问题清单）；
  - `POST /v1/thought/edit`：思考修改（Mode A 检出跑偏/重复/冗余后，Mode B 压缩为精简修正提示）；
  - `POST /v1/vision/digest`：冻结视觉塔摘要 + SHA-256 缓存；
  - `GET/POST /v1/adapters`、`GET /health`、`POST /v1/unload`。

### 防御原语（复用 DeepSeek 开源机制）

1. **注入边界消毒**：回写主 Prompt 的记忆/修正文本强制转义容器边界标签；
2. **禁止自回流（防 Model Collapse）**：`source = memory-context` 与小模型二次摘要严禁进入训练集；仅采集原始用户纠偏、`verifyExit: 0` 的 `verifiedChanges` 与真实 `eliminatedHypotheses`；
3. **磁盘死信 + 指数退避 + 会话长度节流 + per-session 串行 drain 链**；
4. **Adapter 版本隔离**：强校验 `(base_model_sha256, tokenizer_sha256, schema_version)`，基座升级自动标 `stale` 回退裸基座；
5. **Shadow Eval 4 重门禁 + 3 版本回滚**：格式合法率 `100%`、编造引用幻觉率 `= 0%`、任务回归不跌、`decide` 校准误差（ECE）与通用短指令 PPL 不劣化。

---

## 5. 多任务 LoRA 训练与数据飞轮（`Spark-X2.6` 试点 + `Kev 1.0` 配方）

- **一基座多适配器**：显存常驻 1 份量化基座（**当前试点锁定 `Spark-X2.6-4B` / `1.7B`**，禁用旧代 `Qwen3`；对照基准可选 `Kev-4B / Qwen3.5-4B` 与纯决策档 `Nemotron 3.5 Decision 8B`），按需挂载 `memory` / `micro-review` / `thought-edit` / `project-style` 小 LoRA（单适配器仅数十 MB）。
- **直接复用 `Kev 1.0`（2026-12-23，Apache 2.0）的在线巩固配方**：
  - **结构**：冻结主干 + **LoRA `r=16, α=32`** + **两层投影 pointer head**（Mode A 直接拿选项末尾 token 对问题末尾 token 打分）；
  - **最小有效批次（防噪声）**：`Kev` 实证 **400 条以内涨点落在噪声内**，而 `1,050` 条（`67.7% → 73.6%`）至 `5,219` 条（`0.804 → 0.904`）才稳定收益；后台巩固必须攒够批次并混入 `25%–30%` `ReplayBuffer` 后触发；
  - **强制温度校准（Temperature Scaling）**：每轮微调结束在留出验证集拟单参数温度 `T`（对齐 `Kev-9B` 的 `T = 2.19`），防止“边用边训”越训越盲目自信导致门禁阈值失效。
- **数据来源**：
  - `memory`：`FactCard`（`verifiedChanges` / `eliminatedHypotheses` / `establishedConstraints`）+ `Atom` 冲突对 + 用户显式纠偏；
  - `micro-review`：真实编辑后 `verifyExit != 0` 的失败 diff → 最小定位提示样本；
  - `thought-edit`：长会话中重复兜圈、无效工具尝试的推理片段 → 精简纠偏提示样本；
  - 经 `returnShaping/redact.ts` 脱敏。
- **Research Track（低优先级 / 范式参考）**：
  - DeepSeek Engram（`arXiv:2601.07372v2`）：条件 N-gram 查找表（仅作预训练/外挂研究支线及未来 `Qwen4-4B` 槽位参考）；
  - **MiniMax-M4 / `Forge V2` `MOPD`（`arXiv:2612.11484`）**：`Scale-Out → Scale-In` 多教师在线蒸馏（单卡版可用 1 份冻结 `4B` 基座 + `M` 个 `59 MB` `TaskSlot` 教师 LoRA + 裸基座 `disable_adapter()` 锚定教师，以 top-$K$ Reverse KL 合并）；
  - **MiniMax Code（`arXiv:2612.13801`）**：非对称模型协作降注意力税 + 前缀复用降 token 税（同题验证）；
  - **Finance Last Exam（`arXiv:2612.10511`）**：原子二判检查 + 硬红线门禁（对齐本方案 `Noul` 门禁与 Shadow Eval）。

---

## 6. 硬件分档与带 Go/No-Go 门禁的路线图

### 6.1 本地硬件分档

| 档位 | 推荐基座与后端 | 推荐形态 |
| --- | --- | --- |
| **8 GB VRAM（RTX 4060/5060）** | `Spark-X2.6-4B` Q4（~3.2 GiB，默认不挂 draft）或 `1.7B-Q8_0` + `1.7B-DSpark`（~3.3 GiB）+ `llama.cpp` CUDA 13.5 | 全开 Mode A + Mode B（短窗口 `<= 4K`）；冻结 `ort` 视觉塔按需加载 |
| **16 GB VRAM（RTX 4070 Ti SUPER / 4080 / 5080）** | **`Spark-X2.6-4B-Q4_K_M` + `4B-DSpark`**（实测 `~4.9 GiB` VRAM，上游 `b13689` 原生 `--spec-type draft-dspark`）+ `llama.cpp` CUDA 13.5 | **默认启用 DSpark 投机解码**（`FactCard` JSON 实测 **`1.63×` 提速**，Mode A 零拖累）+ 常驻多任务 LoRA 槽位 + 空闲窗口巩固 |
| **24 GB+ VRAM / 48 GB Mac** | `Spark-X2.6-4B` + `4B-DSpark`（主）或 `Qwen4-35B-A3B` `UD-Q4_K_XL`（内网/高配可选） | 全功能双模 + DSpark + 高配档多任务微调流水线 |
| **无独显 / AMD·Intel 核显** | `Spark-X2.6-1.7B` Q4 + `llama.cpp` Vulkan / CPU（关闭 DSpark） | 以 Mode A 零生成为主 + 低频 Mode B；关闭本地训练 |

### 6.2 分阶段实施路线

| 阶段 | 核心交付 | Go / No-Go 退出门禁 |
| --- | --- | --- |
| **Phase 0：`Spark-X2.6` 试点与双模评测**（1–2 周） | 1. `agent-core-v2` 抽离 `IEdgeCoProcessorClient`（`decide` + `edit_short`）与 `sourceRefs` 校核；<br>2. 用 `llama-server` 跑 **`Spark-X2.6-1.7B / 4B`** 测真实会话构造的 100 条评测集（含记忆二判、小审查、思考压缩），按需加测 `Kev-4B / Qwen3.5-4B` 对照 | 1. Mode A 二判/路由准确率达标、ECE 可用、P95 `< 200ms`；<br>2. Mode B 引用幻觉率 `= 0%`、P95 `< 2s`；<br>3. `check:git-memory` / `check:no-comments` 全绿 |
| **Phase 1：Rust Sidecar（`llama.cpp` + `llguidance`）**（2–3 周） | 建独立 `rust/memory-llm` workspace，落地 `/v1/decide`（logits 提取与温度校准）、`/v1/memory/*`、`/v1/review/check`、`/v1/thought/edit`、动态 LoRA 热切、空闲 `unload_weights`、死信队列与 TS 单一写入口 | 1. Windows CUDA 13.5 / Vulkan 冷启动与 VRAM 100% 回收稳定；<br>2. 强杀/超时下主对话 0 阻塞、0 `SQLITE_BUSY`；<br>3. LoRA 反复切换压测无显著内存泄漏 |
| **Phase 2：冻结视觉塔联动**（1–2 周） | 接入 `ort` / `fastembed-rs`（`SigLIPv2` / `Qwen3-VL-Embedding-2B`），挂接 `contextProjector` 驱逐钩子 + SHA-256 缓存 | 1. 报错截图关键文本召回 `>= 85%`；<br>2. 同图缓存命中 `100%`，单图端到端 `< 2s` |
| **Phase 3：多任务 LoRA 飞轮（条件触发）**（2–3 周） | 按 `memory` / `micro-review` / `thought-edit` / `project-style` 建立脱敏数据集（单轮巩固 `>= 1,000` 条避开 400 条噪声下限）、`ConsolidationTrainer`（外部 PyTorch/Unsloth 主线 + 可选 Burn 短序列实验路径）、温度校准与 4 重 Shadow Eval | 1. 相比裸基座+非参数上下文净提升 `>= 8pp`；<br>2. 4 重门禁与 ECE 校准全绿；<br>3. 前台抢占 `< 1s` 让出 GPU |

---

## 7. 待决事项

- [x] **确认主力机环境**：`RTX 4070 Ti SUPER`（16,376 MiB 显存，CC 8.9）、驱动 `621.47`、CUDA UMD `13.5`、`rustc/cargo 1.100.1`、`Python 3.14.6`、RAM `63.3 GB`；已装 **Visual Studio 2026 (`18`)**（`Enterprise` MSVC `14.52.37025` + `BuildTools` MSVC `14.51.36231`），未装 `nvcc` / CUDA Toolkit（官方 `llama.cpp b13689` CUDA 13.5 预编译包自带 DLL 可直跑）。
- [x] **启动 `Spark-X2.6-1.7B / 4B` 试点**（魔搭镜像下载，上游 `llama.cpp b13689` 已内置 `draft-dspark`、`--sleep-idle-seconds`、`--reasoning [on|off|auto]`）：已核对两款 raw `config.json` 与 `chat_template.jinja`，并跑通 21 条冒烟基准（详见 `PLAN.md` §1.3）。
- [ ] **构建首批 100 条双模评测集**：在 21 条冒烟验证基础上扩充至 `Noul` 冲突二判（使用语义标签避开 `Yes/No` 尾词偏置）、`Choice` 淘汰合并、小审查 diff（加 `minItems: 1` / closed `enum` 约束 `sourceRefs`）、思考修改片段。
- [x] **验证 `llama.cpp` Windows CUDA 13.5 动态 LoRA 压测与真实训练导出（2026-12-24，`b13689`）**：① 两个合成 rank-16 F16 LoRA GGUF（`B=0`）在裸跑与 `+DSpark` 下各完成 500 次热切换，VRAM 漂移 `-1 / +19 MiB`，250→500 次 RSS 仅 `+0.3 / +0.1 MiB`；② 已用 PyTorch/PEFT 对 `Spark-X2.6-1.7B` 完成真实 `r=16, α=32` 训练（1,200 样本，102.4s，6.05 GiB VRAM）并导出 280 tensor（30.2 MB）GGUF LoRA 热加载验证：`Choice` `56% → 92%`（`ECE 0.404 → 0.080`），`thought-edit` `65% → 80%` 且 DSpark 接受率 `18.4% → 27.3%`；同时实测到未入训的 `FactCard` 任务 DSpark 接受率从 `48.2%` 降至 `15.8%`，证实必须按 `TaskSlot` 隔离或纳入多任务 Replay 并监控 DSpark 回归（详见 `PLAN.md` §1.7）。

## 变更日志

- **v0.4.1 (2026-12-24)**：拍板以 **`Spark-X2.6-1.7B / 4B`** 启动 Phase 0 试点（禁用旧代 `Qwen3`）；补充 **`Kev 1.0`（2026-12-23）LoRA `r=16, α=32` + 两层投影 pointer head + 温度校准** 在线巩固配方与 **400 条噪声下限**；注明 `Kev-4B / Qwen3.5-4B` 与 `Nemotron 3.5 Decision 8B` 仅作可选对照。
- **v0.4 (2026-12-24)**：全面重构产品定位为**“类 Jev 但非纯决策的共享基座双模边缘协处理器”**（Mode A: 0-token `Noul`/`Choice`/`Score`；Mode B: 有界短生成），统一覆盖记忆替代、小审查与思考修改三大模块及多任务 LoRA 槽位；替换为双子代理核实的 **`Spark-X2.6-4B / 1.7B`** 精确参数与 KV 账、**`Qwen4-35B-A3B` 真实 `56.82B` 存储参数与无官方 4B/9B 现状**；修正为 **`llama.cpp` Windows CUDA 13.5 / Vulkan 主力推理**，并如实列出 **`CUDA 13.5.1` / `cudarc 0.19.10 (13.4)` / `burn#6450` / `burn#6505` / `burn#6692` / `arXiv:2609.25008v1` / `mistral.rs#2575`** 等真实工程边界；补齐已核实的 `kimi-code` 源码文件与硬门禁约束。
- **v0.3 (2026-12-24)**：初轮论文与生态补充版（部分问题状态与模型定位已在 v0.4 纠偏）。
- **v0.2 (2026-12-24)**：扩充 `kimi-code` 对接点、`rust/memory-llm` 目录与 Trait 草案。
- **v0.1 (2026-12-24)**：初版调研草案。
