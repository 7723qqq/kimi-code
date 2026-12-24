# 本地多模态训推一体记忆模型与 Rust 框架调研及设计草案

> **文档状态**：v0.2（持续迭代的活文档 / Living Document）  
> **更新日期**：2026-12-24  
> **适用项目**：`kimi-code`（关联 `packages/agent-core-v2` 与 `rust/`）

---

## 0. 文档目的与核心目标

探索在 `kimi-code` 中引入**本地 10B 以下小模型**作为项目记忆模型的基座，并构建一套**基于 Rust 的多模态、训练与推理一体（训推一体）**的本地记忆引擎，实现：
1. 离线/低延迟承接记忆抽取、概念打标、冲突归并（reconcile）与多模态（UI 截图/报错图）记忆理解；
2. 支持在使用过程中对项目记忆进行轻量增量学习（如睡眠期 LoRA / 条件记忆更新），并热加载服务推理；
3. 与仓库现有 `rust/` workspace 协同，尽量减少外部运行时依赖。

---

## 1. `kimi-code` 现有记忆体系盘点与接入边界

基于 `fork-features/guides/memory-and-context.md` 与 `packages/agent-core-v2` 现状：

| 现有模块 | 路径 | 当前机制 | 小模型接入定位 |
| --- | --- | --- | --- |
| **Associative Memory** | `src/features/associativeMemory/` | 原子编码、激活扩散、衰减、去重、`energyReranker`、`embeddings.ts`（支持本地 loopback HTTP） | **高优先接入**：接管 `service.ts` 已预留的 `labelConcept`（`labelSource: 'llm'`）及 `reconsolidate` 语义冲突判断 |
| **Return Shaping** | `src/features/returnShaping/` | 记录 `read/verify/search/edit` 回执、生成 `FactCard`、Epoch 调度 | **高优先接入**：Epoch 结束时异步蒸馏零散回执为高密度结构化 `FactCard` |
| **Project Memory** | `src/app/memory/` | 基于 `node:sqlite`（`memory.sqlite`）的项目持久记忆与定期 reconcile | **高优先接入**：定期后台去重、淘汰过时事实与跨会话归并 |
| **Agent Knowledge** | `src/agent/knowledge/` | SQLite 存储 `coding-style` / `pitfall` / `architecture` / `workflow` | **中优先接入**：从反复踩坑会话中自动提炼工程知识候选 |
| **Context Projector** | `src/agent/contextProjector/` | 历史媒体保留（`MEDIA_DEGRADE_KEEP_RECENT = 2`）与降级驱逐 | **多模态联动**：驱逐前由本地多模态小模型提取视觉记忆/特征缓存 |
| **Git Memory** | `src/features/gitMemory/` | 确定性 Git 历史提取，`bun run check:git-memory` 强门禁 | **严禁接入（硬红线）**：保持严格零 LLM 依赖 |

**三条工程红线**：
- **不破坏 `git-memory` 零 LLM 门禁**；
- **不用生成式 LLM 替代专用 Embedding / EBM Reranker**：高频向量召回继续走专用小 Embedding 模型 + `energyReranker`；
- **防范小模型幻觉与长思考延迟**：记忆写入任务必须严格限定为“基于给定上下文的 Grounded Extraction”，强制 JSON Schema / Grammar 约束，常规写入显式关闭深度思考（如 `/no_think`）。

---

## 2. 10B 以下开源小模型基座调研（2026-12 基线）

### 2.1 官方主线小模型对比

| 模型 | 参数量 | 支持模态 | 原生上下文 | 协议 | 核心特点与定位 |
| --- | --- | --- | --- | --- | --- |
| **Qwen3.5-9B / 4B / 2B** | 0.8B–9B | 文本 + 图像 + 视频 | 262K | Apache 2.0 | 10B 以下综合推理天花板（9B GPQA Diamond 81.7%、MMLU-Pro 82.5%）；支持 `/think` 与 `/no_think` 切换；中英文与代码能力最强；**综合首选**（9B 4-bit 约 6.6GB，4B 约 3.3GB） |
| **Gemma 4 E4B / E2B** | ~4.5B / ~2.3B 有效参数 | 文本 + 图像 + 视频帧 + 音频 | 128K | Apache 2.0 | 端侧全模态标杆；支持 30 秒内原生语音理解；支持按需调节单图视觉 Token 预算（70–1120 tokens/图）；E4B 4-bit 仅占 ~2.5GB 磁盘、4–5GB 运行内存；**极低资源与多模态备选** |
| **IBM Granite 4.2 8B / 3B**（含 4.1 8B） | 3B / 8B | 文本 | 128K（可扩展至 512K） | Apache 2.0 | 专注企业级 RAG、代码与工具调用（4.1 8B HumanEval 87.2%；4.2 8B 推理模式 GPQA 64.14%） |
| **Ministral 3 8B / 3B** | 8.4B / 3.4B (+0.4B 视觉) | 文本 + 图像 | 256K | Apache 2.0 | 单卡与端侧友好，工具调用稳健 |
| **Phi-4-mini** | 3.8B | 文本 | 128K | MIT | 极小体积下的快速结构化 JSON 抽取与分类 |

### 2.2 Qwen3.5 强力第三方/生态后训练版本

- **Agentic 与工具调用特化派（最贴合 `kimi-code`）**：
  - `agentscope-ai/CoPaw-Flash-9B`：阿里 AgentScope 团队基于 Qwen3.5-9B 做的 Agentic 专项微调，长程多步工具调用与 Schema 稳定性明显优于原生 9B。
  - `ykarout/Qwen3.5-9b-Opus-Openclaw-Distilled`：融合 `CoPaw-9B` 与 Claude Opus 4.6 推理蒸馏，且提供合并视觉权重的 GGUF。
  - `OmniCoder-2-9B`（如 `mradermacher/OmniCoder-2-9B-i1-GGUF`）：面向编程与代码工具环境的 9B 微调版。
- **Claude Opus 推理蒸馏派**：
  - `Jackrong/Qwen3.5-9B-Claude-4.6-Opus-Reasoning-Distilled`（及后续 `Jackrong/Qwen3.5-9B-Neo` / `4B-Neo`）：显著改善原生 Qwen3.5 过度发散/重复思考问题。*注意：初版 Opus 蒸馏为纯文本且微调上下文窗为 16K，长历史需切片。*
  - `TeichAI/Qwen3.5-4B-Claude-Opus-Reasoning-Distill`：4B 档位代表性蒸馏版。
- **企业级微调飞轮参考**：
  - Datadog 微调 Qwen3.5-9B 做生产告警归因：达到教师模型 87% Recall@5、成本约 5%；Nodus 测算 `Qwen3.5-9B` QLoRA 显存约 14.4GB（单张 24GB 卡可训）。

### 2.3 Qwen4 现状与第三方量化评估

- **官方现状**：截至 2026-12，仅发布 API 闭源旗舰 `Qwen4-Max` 与首个开源权重 `Qwen4-35B-A3B`（Apache 2.0，35B 总参 / 3B 激活 + 20B Engram 嵌入表 + 2B MTP，1M 原生上下文）。`Qwen4-4B / 9B / 27B` 尚无官方权重。
- **Unsloth 动态量化 + SSD 卸载**（`unsloth/Qwen4-35B-A3B-GGUF`）：
  - 支持将 20B Engram 表自动卸载至 SSD（省约 30% VRAM）+ `--moe-cache-mib` GPU 缓存热专家。
  - `UD-IQ4_XS`（32GB）/ `UD-Q4_K_XL`（36.2GB）：**8GB 显存 + 32GB 系统内存**即可运行，关闭思考模式解码约 ~95 tok/s（16GB 显存约 127 tok/s）。
  - `UD-IQ3_XXS`（28.7GB）可在 18GB 内存 + 20GB SSD 跑通；`UD-IQ2_XXS`（23.4GB）在 12GB RAM+VRAM 可启动（精度折损大，不推荐用于 JSON 记忆抽取）。
  - **结论**：适合作为高配开发机/团队内网的“旗舰记忆基座档”，不适合作为普通笔记本的默认常驻 Sidecar；同时避坑社区个人非官方剪枝版（如 `AGofficial/Qwen4-9b`）。

---

## 3. Rust 训推一体 LLM 框架生态调研

目标约束：**纯 Rust / 跨平台（含 Windows）/ 训练与推理一体 / 支持多模态扩展**。

| 框架 | 定位 | 训练能力 | 多模态支持 | GPU 后端（Windows 友好度） | 优缺点总结 |
| --- | --- | --- | --- | --- | --- |
| **`Burn` (0.22+ / 0.23-pre)** | **纯 Rust 通用深度学习框架（训推一体唯一主力）** | 原生 Autodiff、`burn-train`、0.22 起支持 **LoRA / QLoRA**、优化器与图捕获 | 底层支持，需自写 VLM 组装代码 | `CubeCL` 统一覆盖 **CUDA / Vulkan / Metal / ROCm / WebGPU / CPU**（Windows 极友好） | 真正纯 Rust 训推一体；短板是**无官方一等 GGUF 加载器**（主走 SafeTensors/ONNX），新架构需手写模型定义 |
| **`Candle` (0.11)** | 轻量 ML 框架（推理优先） | 偏弱（靠 `candle-lora` 可做轻量微调） | 较好（内置多模态模型实现） | CUDA / Metal / CPU（Windows 缺 Vulkan） | 原生读 SafeTensors/GGUF、单二进制轻巧；不适合重训练 |
| **`mistral.rs`** | Rust LLM 推理与服务引擎 | **不支持训练**（仅支持推理期挂载 LoRA） | **最强**（开箱支持主流视觉/多模态模型） | CUDA / Metal / CPU | Rust 推理侧最成熟，但无法独自承担训练 |
| **`tch-rs` (0.27)** | PyTorch C++ (`libtorch`) 绑定 | 完整 PyTorch 训练能力 | 完整 | CUDA / CPU | 非纯 Rust，Windows 打包分发 `libtorch` 动态库沉重 |
| **`PMetal` / 早期工具** | 垂直/实验项目 | `PMetal` 支持 LoRA/QLoRA/DPO/GRPO；`lorasmith`/`finetorch` 早期 | 视具体项目 | `PMetal` **仅限 Apple Silicon** | 不满足 Windows 跨平台或生态尚未成熟（`dfdx` 已停更） |

---

## 4. DeepSeek 近期开源生态与架构启发（2026-12）

- **`deepseek-recipe`（Rust + Python bindings）**：官方置顶的 Rust 组件库（带 Axum API 示例），可参考其 Rust LLM 服务端工程结构。
- **`deepseek-harness`（`dsh`，TypeScript / MIT）**：基于 Cordis 的“万物皆插件”本地 Agent 运行时。其社区记忆插件（`dsh-project-memory`、`dsh-engram`、OpenViking）验证了多项关键工程机制，可直接借鉴进 `kimi-code`：
  - 记忆注入文本防自注入消毒（防止记忆内容提前闭合注入标签 / 回写死循环）；
  - 失败保留 + 指数退避重试 + 磁盘死信队列（不再“失败即丢”）；
  - 按会话长度自动放大异步 commit 间隔，避免长会话把后台队列打爆；
  - per-session 串行 drain 链与 session disposal 终局提交。
- **底层算子/推理栈**：`DeepInfer`、`DeepJIT`（xPU JIT 编译）、`DeepSelect`（DSA 稀疏注意力 TopK 核）、`TileKernels`、`FlashMLA`、`DeepEP`（含 Ascend）、`DeepGEMM`、`3FS`（偏集群高吞吐）。
- **模型与论文启发**：
  - `DeepSeek-V4.1-Flash-1214`（552B MoE，MIT，原生多模态 + 1M 上下文）：可作为云端主模型或**离线记忆蒸馏的教师模型**。
  - **《Conditional Memory via Scalable Lookup》（条件记忆 / 记忆分离架构）**：将静态知识记忆从计算参数中剥离为可扩展的 O(1) 查表原语（类似 Engram 思路）。

---

## 5. 目标架构草案：Rust 多模态训推一体记忆引擎

### 5.1 核心设计原则

1. **双速记忆（Dual-Speed Memory）**：
   - **快记忆（实时/确定性）**：继续复用 `memory.sqlite` + `associative-memory`（零延迟写入、可审计、可随时删改）。
   - **慢记忆（睡眠期/Epoch 巩固）**：后台空闲时消费高价值 `FactCard`、用户纠正与踩坑样本，批量更新轻量参数（LoRA / 条件记忆层），并混入通用 Replay Buffer 防止灾难性遗忘。
2. **按项目隔离可插拔记忆层**：
   - 每个代码库维护独立权重文件（如 `project.lora` 或条件记忆表），切换项目毫秒级热切换，彻底隔离跨项目污染并支持一键回滚。
3. **多模态冻结视觉塔 + 特征缓存**：
   - 冻结 Vision Encoder（不做视觉侧反向传播），图片入库时一次性前向提取视觉特征/结构化描述缓存；训练期仅更新语言主干 LoRA 或轻量记忆层，大幅压缩显存与实现复杂度。
4. **前台优先资源治理**：
   - 通过 `tokio` 优先级队列控制后台记忆任务：前台主对话进行时自动让出 GPU/CPU，空闲窗口再触发巩固训练。

### 5.2 两条候选工程路线（待拍板）

- **路线 A（纯 Rust `Burn 0.22+` 单引擎一体）**：
  - 选定一个固定小基座（首版建议 1.7B–4B 标准架构），在 `Burn` 内统一实现前向推理 + QLoRA/条件记忆反向训练 + `CubeCL` 跨平台 GPU 加速。
  - 优点：纯 Rust 单二进制、Windows Vulkan/CUDA 全覆盖、可控性极高；缺点：需要手写/维护基座模型定义与 SafeTensors 加载。
- **路线 B（Rust 统一运行时：推理与训练解耦、体验一体）**：
  - 推理层内嵌 `llama-cpp-2` 或 `mistral.rs`（Day-0 享受 Qwen3.5 / Gemma 4 / Qwen4 多模态与高速 GGUF 推理 + LoRA 热挂载）；
  - 训练层用 `Burn` 专注做极简 LoRA / 条件记忆层 Trainer，训练产出标准 Adapter 后通知推理层热切换。
  - 优点：能第一时间用上最新最强多模态基座；缺点：需维护推理/训练两套权重格式对齐。

---

## 6. 与 `kimi-code` 现有代码的深度对接点（精确到模块与数据结构）

结合仓库实际源码，现有记忆管线已经具备极佳的神经启发式结构，Rust 记忆模型不需要推倒重来，而是精准嵌入以下四个对接点：

### 6.1 对接 `associativeMemory`（图谱语义增强 + 训练信号源）

- **概念命名（`service.ts`）**：`Concept` 类型已定义 `labelSource: 'deterministic_v1' | 'llm'`，`labelConcept(id, label)` 现成可用。后台异步批量读取 `labelSource === 'deterministic_v1'` 且 `load` 较高的概念簇，用本地小模型生成高质量语义标签并回写。
- **语义冲突二判（`train.ts`）**：现有的 `hebbianConnect()` 通过 `contradiction(candidate, existing)` 创建 `supersede` 和 `inhibits` 边，目前默认走纯规则 `memorySeparationDecision`。小模型可在离线阶段对高相似度、低确信度的 `Atom` 对做语义矛盾复核，补充规则漏掉的隐式冲突。
- **训练采样优先级（`types.ts`）**：`Atom` 已携带 `replayPriority`、`confidence`、`validFrom` / `validUntil`、`pinned` 与 `suppressed` 字段，天然可直接作为睡眠期巩固训练的样本权重与过滤条件（`suppressed` / 过期原子不进正样本，被 `supersede` 的旧原子可构造成负样本）。

### 6.2 对接 `returnShaping`（零人工标注的自监督/偏好数据飞轮）

`returnShaping/types.ts` 中的 `FactCard` 结构天然就是极高质量的记忆训练数据集：

- **`verifiedChanges`（`VerifiedChangeEntry[]`）**：经过 `verifyExit: 0` 验证通过的代码改动摘要 → **高置信度正样本**。
- **`eliminatedHypotheses`（`EliminatedHypothesis[]`）**：试错后被证伪的假设 + `errorSig` → **天然避坑/负样本**（可用于 DPO/对比学习，或作为 `pitfall` 知识抽取源）。
- **`establishedConstraints`**：会话中确立的硬约束 → **高权重系统约束样本**。
- **触发时机**：复用 `EpochFoldDecision`（如 `soft_watermark` / `hard_watermark` / `cache_missed`）在 Epoch 折叠时同步触发异步蒸馏与脱敏落盘（复用 `returnShaping/redact.ts` 确保敏感信息不进训练集）。

### 6.3 对接 `app/memory`（`memory.sqlite` 定期语义归并）

- `memoryStore.ts` 目前以 `RECONCILE_INTERVAL_MS = 600_000`（10 分钟）周期执行 `reconcile()`，表结构含 `scope`、`scope_id`、`type`、`title`、`body`、`fingerprint`、`updated_at`。
- Rust 侧可在空闲窗口直接以只读/事务方式扫描同一份 `memory.sqlite`（遵循 `BEGIN IMMEDIATE` 与项目现有文件锁原语），提出合并/淘汰提案，由 TS 侧或统一写锁落库。

### 6.4 通信协议与环境变量规范

- 沿用 `associativeMemory/embeddings.ts` 的 loopback 设计习惯（支持 `127.0.0.1` / `::1` 免 API Key、可配置超时与优雅降级），同时暴露：
  1. **OpenAI 兼容接口**（`/v1/chat/completions`、`/v1/embeddings`）：方便零改动接入现有工具或切回 Ollama / 云端模型做 AB 对比；
  2. **Memory 专用 RPC 接口**（`/v1/memory/extract`、`/v1/memory/reconcile`、`/v1/memory/consolidate`、`/v1/memory/adapters`）：承载结构化 Schema 约束、项目 Adapter 热切换与睡眠训练调度。

---

## 7. Rust Workspace 工程结构与核心抽象（`rust/` 扩展设计）

当前 `rust/Cargo.toml` 为 `resolver = "2"`，包含 `members = ["desktop-spike", "desktop"]`。建议新增独立成员 `memory-llm`（内部拆分为清晰子模块，避免污染桌面端 UI 编译时间）：

```text
rust/
├── Cargo.toml                  # 新增 "memory-llm" 成员（或独立 workspace）
├── desktop/
└── memory-llm/
    ├── Cargo.toml              # features: ["burn-wgpu", "burn-cuda", "llama-cpp", "vision"]
    └── src/
        ├── lib.rs
        ├── backend/            # 推理与算子抽象层（Burn / llama-cpp-2 / HTTP）
        ├── structured/         # serde + schemars -> JSON Grammar 约束解码与重试
        ├── vision/             # 冻结视觉塔前向推理 + 磁盘视觉特征缓存
        ├── trainer/            # Burn 0.22+ QLoRA / 条件记忆层训练器 + ReplayBuffer
        ├── adapter/            # 按 scopeKey 隔离的 Adapter 注册表、原子切换与回滚
        ├── scheduler/          # tokio 优先级调度器（前台优先、空闲巩固、有界队列）
        └── server/             # Axum loopback HTTP + 指标/健康检查（参考 deepseek-recipe）
```

### 7.1 核心 Trait 草案

```rust
/// 统一生成与结构化抽取后端
pub trait MemoryModelBackend: Send + Sync {
    fn generate_structured<T: serde::de::DeserializeOwned + schemars::JsonSchema>(
        &self,
        req: StructuredRequest,
    ) -> impl Future<Output = Result<T, EngineError>> + Send;

    fn active_adapter(&self) -> Option<&AdapterId>;
    fn swap_adapter(&self, adapter: Option<&AdapterHandle>) -> Result<(), EngineError>;
}

/// 冻结视觉塔 + 特征缓存（避免训练期重复编码图片）
pub trait VisionEncoder: Send + Sync {
    fn encode_image(&self, image_bytes: &[u8], token_budget: u16) -> Result<VisionEmbedding, EngineError>;
}

/// 睡眠期巩固训练器（Burn QLoRA 或轻量条件记忆层）
pub trait ConsolidationTrainer: Send + Sync {
    fn train_epoch(
        &self,
        scope_key: &str,
        base_adapter: Option<&AdapterHandle>,
        samples: &[MemoryTrainingSample],
        replay: &[MemoryTrainingSample],
        cancel: CancellationToken,
    ) -> impl Future<Output = Result<CandidateAdapter, TrainError>> + Send;
}
```

### 7.2 资源治理与有界增长契约（对齐 `CONVENTIONS.md`）

- **调度状态机**：`Idle` → `ForegroundBusy`（主对话活跃，立刻暂停/取消低优先级训练 `CancellationToken` 并释放临时显存）→ `Consolidating`（空闲超过阈值且新样本达标，启动睡眠期微调）→ `ShadowEval`（验证通过后原子切换）→ `HotSwapping`。
- **有界队列与背压**：参考 `deepseek-harness` 社区插件教训，对异步蒸馏与训练队列设置硬上限（如最大 128 个待处理 Epoch）、磁盘死信队列（`dead_letter.jsonl`）以及**会话长度感知的节流间隔**，防止长会话打爆后台队列。
- **自注入防护**：所有回写进 Prompt 的记忆块做标签边界消毒，且标记 `source = memory-context`，禁止记忆注入内容再次回流到训练集。

---

## 8. 多模态训推一体训练闭环与防遗忘机制

### 8.1 数据管线（端到端零人工标注）

```text
[FactCard (verifiedChanges / eliminatedHypotheses / establishedConstraints)]
[AssociativeMemory (high-confidence Atoms + supersede/inhibits pairs)]
[ContextProjector (驱逐前的 UI 截图 -> 冻结视觉塔 -> 视觉特征/摘要缓存)]
        │
        ▼  脱敏 (redact) + 去重 + 质量打分
[scopeKey 专属训练池 (JSONL, 有界保留最近 N 条)]
        │  + 混入 20%~30% 通用代码/JSON 指令 ReplayBuffer
        ▼  后台空闲窗口触发 (CancellationToken 可随时抢占)
[Burn QLoRA Trainer / 条件记忆层更新]
        │
        ▼  Shadow Eval（保留验证集 + JSON Schema 100% 合法率门禁）
[通过 -> 原子更新 current_adapter 指针 & 推理热切换 | 失败 -> 丢弃并告警]
```

### 8.2 两种参数更新机制对比（按阶段演进）

| 机制 | 更新对象 | 单项目增量体积 | 训练显存开销 | 遗忘风险 | 推荐阶段 |
| --- | --- | --- | --- | --- | --- |
| **Per-Project QLoRA（Burn 0.22+）** | 语言主干 Attention（Q/V/O）+ MLP Down（rank 8–16），视觉塔完全冻结 | ~15–60 MB | 中（4B 模型开启梯度检查点约 6–8GB） | 低（需 20–30% Replay Buffer） | **主力落地形态** |
| **轻量条件记忆层（借鉴 DeepSeek Conditional Memory / Engram）** | 冻结语言与视觉主干，仅训练挂载在中间层/输出前的 Key-Value 记忆查找表与门控 | ~5–20 MB | **极低（< 2GB 额外显存）** | **极低（主干零改动）** | **探索/极低配形态** |

### 8.3 Shadow Eval 质量门禁与一键回滚

- 每次巩固训练产出的是 `candidate_adapter`，绝不直接覆盖线上权重。
- 自动运行轻量回归测试（30–50 条）：
  1. **格式门禁**：JSON Schema 合法率必须 = 100%；
  2. **回归门禁**：最近已验证的 `verifiedChanges` 问答召回率不下降；
  3. **通用能力门禁**：少量通用代码指令样本困惑度（Perplexity）漂移不超过阈值。
- 保留最近 3 个历史 Checkpoint（`v_{n-2}`, `v_{n-1}`, `v_n`），支持命令行/UI 一键回滚或清空单项目 Adapter。

---

## 9. 硬件显存预算与分阶段落地里程碑

### 9.1 本地硬件分档建议

| 硬件档位 | 推荐推理基座 | 推荐本地训练形态 | 备注 |
| --- | --- | --- | --- |
| **8GB VRAM（如 RTX 4060 / 5060）** | `Qwen3.5-4B` (4-bit ~3.3GB) 或 `Gemma 4 E4B` (~2.5GB) | 冻结视觉塔 + 2B/4B QLoRA（Gradient Checkpointing）或条件记忆层 | 需严格在空闲窗口触发训练，避免与 IDE 争显存 |
| **16GB VRAM（如 RTX 4080 / 5080）** | `CoPaw-Flash-9B` / `Qwen3.5-9B` (4-bit ~6.6GB) | `Qwen3.5-4B` 全速 QLoRA 或 `9B` 低 rank QLoRA | 兼顾高质量抽取与流畅后台巩固 |
| **24GB+ VRAM / 32–48GB Mac** | `Qwen3.5-9B` (Q6/Q8) 或 Unsloth `Qwen4-35B-A3B` (4-bit + SSD Engram) | `Qwen3.5-9B` QLoRA（~14.4GB）流畅训练 | 高配开发机 / 团队内网记忆服务首选 |
| **无独显 / 核显轻薄本** | `Gemma 4 E2B/E4B` 或 `Qwen3.5-2B/4B`（Vulkan/CPU） | 仅启用快记忆（SQLite + 联想图谱）或极轻量条件记忆层 | 不强行跑重度 QLoRA，保证电池与散热体验 |

### 9.2 分阶段实施路线（Phase 0 → Phase 3）

- **Phase 0：接口抽象与基座评测（1–2 周）**
  - 在 `agent-core-v2` 中抽离统一的 `IMemoryLlmClient`（先走本地 OpenAI 兼容端点），接入 `labelConcept` 和 `FactCard` 蒸馏；
  - 构造 50–100 条真实 `kimi-code` 评测样本，对比 `Qwen3.5-4B`、`CoPaw-Flash-9B`、`Gemma 4 E4B` 的抽取准确率、JSON 稳定性和延迟。
- **Phase 1：Rust 推理运行时与结构化约束落地（2–3 周）**
  - 在 `rust/memory-llm` 落地 Axum loopback 服务 + 优先级调度器 + 有界队列/死信队列 + JSON Schema 约束解码；
  - 验证推理层嵌入式运行（`llama-cpp-2` 或 `mistral.rs`）在 Windows 上的打包体积与显存回收。
- **Phase 2：多模态视觉记忆联动（2 周）**
  - 对接 `context-projector` 媒体驱逐钩子：驱逐 UI 截图前调用冻结视觉塔生成结构化视觉记忆与特征缓存；
  - 在 `memory.sqlite` / 联想图谱中建立图文关联索引。
- **Phase 3：Burn 0.22+ 训推一体睡眠巩固闭环（3–4 周）**
  - 实现 `FactCard` + `Atom` → 脱敏 JSONL 样本导出与 `ReplayBuffer` 管理；
  - 在 `Burn` 中实现按 `scopeKey` 隔离的 QLoRA（或条件记忆层）巩固训练 + Shadow Eval 门禁 + 原子热切换与回滚。

---

## 10. 待决事项与后续扩充清单（TODO）

- [ ] **硬件基线确认**：明确你主力开发机及目标用户的显存/内存基线，决定默认档位是 `4B` 还是 `9B`。
- [ ] **Phase 0 评测集落地**：从当前 `kimi-code` 真实开发会话中抽取首批 `FactCard` / `Atom` / 截图样本，建立可复现评测脚本。
- [ ] **路线 A vs. 路线 B 拍板**：决定 Phase 1 推理层是否先用 `llama-cpp-2` / `mistral.rs` 抢跑多模态与最新模型，还是直接全栈 `Burn` 写固定小基座。
- [ ] **条件记忆层算法验证**：在 `Burn` 里做一个极简 Demo，对比“纯 QLoRA”与“冻结主干 + 条件记忆查找表”在项目事实记忆召回与显存占用上的差异。
- [ ] **TS ↔ Rust 边界细化**：确认 `agent-core-v2` 与 `rust/memory-llm` 是走 localhost HTTP（对齐 `embeddings.ts`）还是 N-API / IPC。

---

## 变更日志

- **v0.2 (2026-12-24)**：结合 `kimi-code` 源码深入扩充：补齐 `associativeMemory` / `returnShaping` / `memoryStore` 的精确对接点、`rust/memory-llm` 目录与核心 Trait 草案、零人工标注训练数据飞轮、QLoRA vs. 条件记忆层对比、Shadow Eval 回滚门禁、硬件显存分档表及 Phase 0–3 实施路线。
- **v0.1 (2026-12-24)**：初版成稿，汇总 10B 以下小模型与第三方后训练调研、Qwen4 现状、Rust 训推一体框架对比、DeepSeek 近期开源启发及 `kimi-code` 记忆引擎初步架构草案。
