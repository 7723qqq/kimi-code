# `Spark-X2.6` 双模边缘协处理器实施计划（`PLAN.md`）

> **关联设计**：`DESIGN.md`（v0.4.1）  
> **创建日期**：2026-12-24  
> **目标基座**：`XHToken/Spark-X2.6-1.7B` / `4B`（Apache 2.0，禁用旧代 `Qwen3`；预留 `Qwen4-4B` 槽位；可选对照 `Kev-4B / Qwen3.5-4B`、`Nemotron 3.5 Decision 8B`）  
> **定位**：类 Jev 但非纯决策的共享基座双模边缘协处理器（Mode A：`decide` 0-token 校准概率；Mode B：`edit_short` 有界短生成），承接**记忆替代、小审查、思考修改**与**边用边后训练**。

---

## 0. 全局硬约束与不可逾越红线

在所有阶段的开发、测试与评审中，以下红线一票否决：

1. **隔离 Desktop 编译图**：`rust/Cargo.toml` 维持 `members = ["desktop-spike", "desktop"]`，`rust/memory-llm/` 必须为独立 Cargo Workspace，严禁污染 `gpui-kit` / `wry` 日常编译。
2. **严守仓库门禁**：
   - `bun run check:git-memory`：`src/features/gitMemory/` 严格零 LLM 依赖；
   - `bun run check:no-comments`：`packages/agent-core-v2/` 下新增 TS 代码零注释。
3. **单一写入者原则**：`memory.sqlite`（`src/app/memory/memoryStore.ts`，`BEGIN IMMEDIATE`）保持由 TS 侧唯一写入；Rust Sidecar 仅做无状态计算与 Adapter 托管，返回提案经 `fingerprint` 校验后落库。
4. **Grounded 校核**：所有 Mode B（记忆抽取 / 小审查）输出必须附带 `sourceRefs`（回执 ID / 文件路径 / 行号区间），落库前由 TS 确定性校验真实存在。
5. **防 Model Collapse 自回流**：`source = memory-context` 注入块与模型自身二次摘要严禁进入训练集；仅采集用户显式纠偏、`verifyExit: 0` 的 `verifiedChanges`、真实 `eliminatedHypotheses` 及 `verifyExit != 0` 的真实失败 diff。
6. **不替代专用检索**：高频向量召回继续走专用 Embedding + `energyReranker`。

---

## 1. Phase 0：`Spark-X2.6` 试点、TS 双模接口与评测基线（预计 1–2 周）

### 1.1 任务拆解

- [x] **P0-1 本机环境摸底与 `Spark-X2.6` 启动验证**（2026-12-24 已完成）
  - 主力机：`RTX 4070 Ti SUPER`（16,376 MiB，CC `8.9`）、驱动 `621.47`、CUDA UMD `13.5`、RAM `63.3 GB`、`rustc/cargo 1.100.1`、`Python 3.14.6`；已装 **Visual Studio 2026 (`18`)**（`Enterprise` MSVC `14.52.37025` + `BuildTools` MSVC `14.51.36231`），未装 `nvcc` / CUDA Toolkit。
  - 推理包：已部署 `ggml-org/llama.cpp b13689`（`llama-b13689-bin-win-cuda-13.5-x64.zip` + `cudart-llama-bin-win-cuda-13.5-x64.zip`），实测识别 `CUDA0` 且无需 `nvcc`/VS。确认上游 `b13689` 已内置 `--spec-type draft-dspark`、`--sleep-idle-seconds`、`--reasoning [on|off|auto]`、`--reasoning-budget 0`、`--cache-idle-slots`、`--lora-init-without-apply`。
  - 模型拉取（推荐魔搭 `modelscope.cn`，国内实测 2 分 49 秒拉完两款）：
    ```powershell
    # 4B 试点（Q4_K_M 3.30 GB，Q8_0 4.07 GB）
    llama-server.exe -m Spark-X2.6-4B-Q4_K_M.gguf --host 127.0.0.1 --port 8080 -c 4096 -ngl 99 --jinja -np 1
    # 1.7B 极速对照（Q8_0 1.695 GB，仅比 Q4_K_M 1.65 GB 大 0.05 GB）
    llama-server.exe -m Spark-X2.6-1.7B-Q8_0.gguf --host 127.0.0.1 --port 8080 -c 4096 -ngl 99 --jinja -np 1
    ```
  - 注：`Spark-X2.6-{1.7B,4B}-DSpark-GGUF`（663.4 MB / 1.20 GB）是投机解码草稿模型（非独立主模型）；**实测上游 `b13689` 原生 `--spec-type draft-dspark` 免 fork 直跑且完美兼容 JSON Schema 约束**，`16 GB+` 档建议默认挂载（详见 §1.4）。
  - 已核实 `Spark-X2.6-1.7B` 与 `4B` raw `config.json`（已回填 `DESIGN.md`）与 `chat_template.jinja`（**非 ChatML**，关闭思考时为 `<｜start▁of▁sentence｜><|Bot|></think>`，请求传 `chat_template_kwargs: { enable_thinking: false }` 生效，无多余 `<think>` 输出）。

- [x] **P0-2 `packages/agent-core-v2` 双模客户端抽象与业务接线**（2026-12-24 已完成）
  - 已新增零注释模块 `packages/agent-core-v2/src/features/edgeCoProcessor/`（`types.ts`、`config.ts`、`grounding.ts`、`client.ts`）与单测 `test/features/edgeCoProcessor/edgeCoProcessor.test.ts`（8/8 通过）；
  - 对齐 `embeddings.ts` 的 loopback 免 API Key、默认超时（Mode A `1_500ms` / Mode B `5_000ms`）、环境变量（`KIMI_CODE_EDGE_LLM_{ENABLED,URL,API_KEY,MODEL,MODE,TIMEOUT_MS,TEMP_SCALE}`）、熔断器、`sourceRefs` 规范化与 closed-enum 硬校验、Spark-X2.6 边界标签消毒及 `Noul` 双序去偏；
  - 已接入业务闭环（默认禁用，零阻塞回退）：
    1. `associativeMemory/edgeHooks.ts` + `service.ts`：`reconsolidate` 冲突二判（Mode A `Noul`，置信度 `>= 0.7` 覆盖确定性余弦阈值）与 `applyClusterResult` 异步 `labelConcept`（Mode B，保持 TS 单一写入口与 `labelSource: 'llm'`）；
    2. `returnShaping/edgeFactCard.ts` + `agent/microCompaction/microCompactionService.ts`：Epoch 折叠时经 `redactSecretsAndBlobs` 脱敏异步蒸馏 `establishedConstraints`（closed-enum `sourceRefs` 硬校核，不篡改 `verifyExit: 0` 的 `verifiedChanges`）。
  - 门禁验证：`typecheck=0`、`check:no-comments=0`、`check:git-memory=0`、`check-import-boundaries=0`；相关单测 `26/26` + `returnShaping.test.ts` `17/17` 全绿。

- [x] **P0-3 构建首批 100 条真实双模评测集并跑通选型**（2026-12-24 已完成）
  - 已生成 `specs/local-memory-model-rust/eval/seed-100/`（`noul_30.jsonl`、`choice_25.jsonl`、`micro_review_25.jsonl`、`thought_edit_20.jsonl`，合计 100 条，无敏感信息）；
  - 已在 `1.7B-Q8_0 + DSpark` 与 `4B-Q4_K_M + DSpark` 上完成全量跑分与温度校准（见 §1.6）。

### 1.2 Phase 0 退出门禁（Go / No-Go）

| 指标 | 门槛 | 不达标处置 |
| --- | --- | --- |
| Mode A `Noul/Choice` 准确率 | 显著高于确定性规则基线，且 1.7B/4B 完成选型排序 | 调整 prompt 模板/候选表达；必要时切换 `Kev-4B` 作 Mode A 对照 |
| Mode A P95 延迟（`<= 4K` 输入） | **`< 200ms`**（独立显卡） | 缩小输入切片或切 `1.7B` |
| Mode B `sourceRefs` 幻觉率 | **`= 0%`**（拦截后零脏数据入库） | 收紧 TS 校核与拒绝策略 |
| Mode B P95 延迟 | **`< 2s`** | 强制 `thinking=none` + 收紧 `max_tokens` |
| 仓库门禁 | `bun run check:git-memory` & `bun run check:no-comments` 全绿 | 立即修复 |

### 1.3 首轮 21 条冒烟实测记录（2026-12-24，RTX 4070 Ti SUPER / `llama.cpp b13689` CUDA 13.5）

| 指标 | `Spark-X2.6-1.7B-Q8_0` | `Spark-X2.6-4B-Q4_K_M` |
| --- | --- | --- |
| 文件体积 / 冷启动 / 显存增量 | `1.695 GB` / `1.53 s` / `+2,102 MiB` | `3.30 GB` / `2.10 s` / `+3,267 MiB` |
| `--sleep-idle-seconds 3` 后显存残留 | `+333 MiB`（回收 ~84%） | `+260 MiB`（回收 ~92%） |
| `enable_thinking: false` 冒烟 | `12 tok / 145 ms`，无 `<think>` | `12 tok / 267 ms`，无 `<think>` |
| `enable_thinking: true (high)` 冒烟 | `64 tok / length`，含 reasoning | `64 tok / length`，仅输出 `{"` |
| Mode A `Noul`（6 条短输入） | `4/6`，P95 `58.5 ms`（mean `44.9 ms`） | `5/6`，P95 `115.4 ms`（mean `57.8 ms`） |
| Mode A `Choice`（5 条短输入） | `2/5`，P95 `53.1 ms`（mean `35.9 ms`） | `3/5`，P95 `67.9 ms`（mean `52.5 ms`） |
| Mode A `3,996 tok` 冷 prefill | `220–240 ms`（~18.5K tok/s） | `474–506 ms`（~8.2K tok/s） |
| Mode A `3,996 tok` 前缀缓存命中（复用 3,984） | `68.2 ms` | `78.8 ms` |
| Mode B `micro-review`（5 条） | JSON `5/5` / 引用前缀漂移 `2` / P95 `756.4 ms` | JSON `5/5` / 幻觉 `0`（2 条空数组） / P95 `855.6 ms` |
| Mode B `thought-edit`（5 条） | JSON `5/5` / **`te-5` 方向写反** / P95 `489.1 ms` | JSON `5/5` / **5/5 语义全对** / P95 `729.1 ms` |

**实测得出的 4 条关键工程结论**：
1. **试点主选 `4B-Q4_K_M`**：在 16 GB 卡上仅占 `3.2 GiB`，Mode B `thought-edit` 显著更稳（`1.7B` 在 `te-5` 出现反转），且延迟仍远低于 `2s` 门禁。
2. **Mode A 零样本 `Yes/No` 存在严重尾词偏置**（已通过诊断确认）：同一条 `noul-1` 上，4B 对 `"Yes or No"` 答 `No`（`0.9988`），改为 `"No or Yes"` 立刻答 `Yes`，改为 `"CONTRADICTS or CONSISTENT"` 或中文 `"矛盾 或 不矛盾"` 均一次答对。Phase 1 `mode_decide` 必须使用**语义标签 + 候选描述**（并保留双序去偏与温度 `T` 校准）。
3. **4K 冷 prefill 超出 `200ms` 门禁，前缀缓存命中后仅 `68–79ms`**：Phase 1 必须默认开启 `cache_prompt: true` + `--cache-idle-slots` / `--cache-reuse`，或将 Mode A 冷输入切片控制在 `<= 1.5K` token。
4. **`sourceRefs` Schema 需加硬约束**：`1.7B` 出现 `File:` / `files://` 前缀漂移，`4B` 有 2 条留空 `sourceRefs: []`；Phase 1/TS 侧应在候选引用集合封闭时用 `enum` + `minItems: 1` 约束，并做规范化校验。

### 1.4 DSpark 投机解码实测（2026-12-24，上游 `llama.cpp b13689` Windows CUDA 13.5，免 fork）

启动参数：`-md Spark-X2.6-*-DSpark.gguf --spec-type draft-dspark --spec-draft-sampling greedy --spec-draft-n-max 7 --spec-draft-p-min 0 -ngld 99 -fa on -ctk f16 -ctv f16 -ctkd f16 -ctvd f16`

| 指标 | `1.7B-Q8_0` 基线 → `+DSpark` | `4B-Q4_K_M` 基线 → `+DSpark` |
| --- | --- | --- |
| 冷启动 / VRAM 增量 | `1.58s → 2.08s` / `2,051 → 3,357 MiB`（`+1.28 GiB`） | `2.07s → 3.14s` / `3,272 → 5,012 MiB`（`+1.70 GiB`） |
| Mode A（0-tok 中位数） | `32.3 ms → 42.1 ms` | `45.6 ms → 45.0 ms`（零回退） |
| Mode B 短审查（45–108 tok + JSON） | `164.8 → 197.4 tok/s`（`1.20×`，均值 `669 → 627 ms`） | `114.5 → 135.4 tok/s`（`1.18×`，均值 `538 → 472 ms`） |
| **Mode B `FactCard`（356–414 tok + JSON Schema）** | `144.6 → 219.4 tok/s`（**`1.52×`**，`2,475 → 1,644 ms`，接受率 `48.3%`） | `107.5 → 174.9 tok/s`（**`1.63×`**，`3,881 → 2,402 ms`，接受率 `45.9%`） |
| 自由长文（450 tok，无 grammar） | `177.8 → 250.2 tok/s`（`1.41×`，接受率 `30.9%`） | `128.8 → 164.4 tok/s`（`1.28×`，接受率 `24.3%`） |
| JSON Schema 合法率 | **5/5 = 100%** | **5/5 = 100%** |

**拍板结论**：
- **16 GB+ 显存默认启用 `Spark-X2.6-4B-Q4_K_M + 4B-DSpark`**（总增量仅 `~4.9 GiB`，`FactCard` 结构化 JSON 蒸馏加速甚至高于自由文本——因 JSON 键名/标点/回执拷贝高度可预测，且 Mode A 零拖累）。
- **8 GB 显存**按需二选一：`4B-Q4_K_M` 裸跑（`~3.2 GiB`）或 `1.7B-Q8_0 + 1.7B-DSpark`（`~3.3 GiB`）；核显/CPU 关闭 DSpark。
- **附带踩坑**：`CONTRADICTS` 会被切为多 token（首 token 是 `CON`），Mode A 单 token logits 读概率必须校验候选标签为**单个 token**（避免多 token 截断或词表冲突）。

### 1.5 `--sleep-idle-seconds` + DSpark 与 500 次 LoRA 热切换压测（2026-12-24，`llama.cpp b13689`）

1. **休眠/唤醒 + DSpark（`4B-Q4_K_M + 4B-DSpark`，`--sleep-idle-seconds 3`）**：
   - 加载 `7,879 MiB`（`+5,028 MiB`）→ 休眠 #1 `3,057 MiB`（`+206 MiB`，**回收 ~95.9%**）→ 唤醒 `2.56 s`（JSON 正常，draft `7/14`）→ 休眠 #2 `3,037 MiB`（`+186 MiB`，**回收 ~96.3%**）→ 唤醒 `2.57 s`；退出后 `2,819 MiB`（基线 `2,851 MiB`，100% 释放）。
2. **500 次 `POST /lora-adapters` 热切换泄漏压测**（两个 `spark2_5` rank-16 F16 LoRA GGUF，各 360 tensor / 59.1 MB，`B=0` 保安全，每 25 次真实推理 + 采样）：

| 配置 | 总耗时（含 20 次推理） | VRAM 漂移（0→500） | RSS 漂移（0→500 / 250→500） | Private 漂移 | 推理 & DSpark |
| --- | --- | --- | --- | --- | --- |
| `4B-Bare + LoRA500` | `33.29 s`（`66.6 ms/次`） | **`-1 MiB`** | `+59.1 / +0.3 MiB` | `-43.0 MiB` | `20/20` 正确 |
| `4B-DSpark + LoRA500` | `35.56 s`（`71.1 ms/次`） | **`+19 MiB`** | `+86.8 / +0.1 MiB` | `-45.4 MiB` | `20/20` 正确，`draft_active=20/20`（`9/14`） |

**结论与边界**：`b13689` Windows CUDA 13.5 下**未复现 `#19217 / #21552` 泄漏**，且 DSpark 可与动态 LoRA 热切换和 `--sleep-idle-seconds` 稳定共存；待 Phase 3 产出真实非零权重 LoRA 后，需补测非零权重对准确率与 DSpark 接受率的影响。另注：`GET /lora-adapters` 在刚启动时即使带 `--lora-init-without-apply` 仍回显 `scale: 1.0`，Sidecar 启动后应显式 `POST /lora-adapters` 归零初始槽位。

### 1.6 `seed-100` 全量评测结果（2026-12-24，`llama.cpp b13689` + DSpark）

| 任务（样本数） | `1.7B-Q8_0 + DSpark` | `4B-Q4_K_M + DSpark` |
| --- | --- | --- |
| `Noul` `Yes/No` 单序（30） | `24/30` (`80.0%`), `ECE=0.191`, `T*=6.00`, P95 `52.1 ms` | `24/30` (`80.0%`), `ECE=0.180–0.185`, `T*=4.45–5.35`, P95 `70.3 ms` |
| `Noul` `No/Yes` 反序（30） | — | **`26/30` (`86.7%`)**, `ECE=0.140`, `T*=3.60` |
| `Noul` `Yes/No` 双序去偏（30） | — | **`25/30` (`83.3%`)**, `ECE=0.152`, `T*=4.35`（4/5 错题集中在 `conflict`） |
| `Choice A/B/C/D`（25） | `14/25` (`56.0%`), `ECE=0.404`, P95 `49.6 ms` | **`21/25` (`84.0%`), `ECE=0.098`, `T*=1.30`**, P95 `71.1 ms` |
| `micro-review` closed-enum（25） | JSON `25/25`, 幻觉/空 `0`, 严重度 `25/25`, P95 `552.4 ms` | JSON **`25/25`**, 幻觉/空 **`0`**, 严重度 **`25/25`**, P95 `774.4 ms` |
| `thought-edit`（20） | JSON `20/20`, `13/20` (`65%`, `FP=0`), P95 `445.3 ms` | JSON **`20/20`**, **`15/20` (`75%`, `FP=0`)**, P95 `631.9 ms` |

**Phase 0 关键裁决**：
- **Go 进入 Phase 1，选定 `Spark-X2.6-4B-Q4_K_M + 4B-DSpark` 为主力默认基座**（`Choice` 领先 `1.7B` 达 **`+28pp`** 且零样本校准良好 `ECE=0.098`；`micro-review` 100% 合法且 0 幻觉；`thought-edit` `FP=0`）。
- **明确暴露两处需在后续解决的真实缺口**：
  1. `Noul` 冲突二判零样本仍过度自信（`T*=3.6–5.35`），5 个错题中 4 个集中在 `conflict` 类别——这正是 Phase 3 **Kev-style LoRA + pointer head + 留出集温度校准** 的首要收益点；
  2. `CONTRADICTS`/`CONSISTENT`/`CONFLICT` 在词表上均为多 token（共享首 token `CON`），`A/B` 混塞斜杠描述反而掉到 `60%`；现阶段 TS `client.ts` 已切换为实测胜出的 **`Yes/No` + `No/Yes` 双序去偏** 模板。

### 1.7 真实端到端 LoRA 训练与 GGUF 热加载闭环实测（2026-12-24，`Spark-X2.6-1.7B`）

**训练配方**：独立 `train-venv`（Python 3.12，`torch 2.11.0+cu128` + `transformers 4.57.1` + `peft 0.22.0`），BF16 加载 `Spark-X2.6-1.7B-HF`（3.19 GB，魔搭下载），**LoRA `r=16, α=32`**（`q_k_v_proj` / `out_proj` / `gate_proj` / `up_proj` / `down_proj`，15.83M 可训练参数 = `0.92%`），**1,200 条与 `seed-100` 零实体重叠合成样本**（400 `choice` + 320 `noul` + 180 `thought_edit` + 300 `replay` = 25% ReplayBuffer），2 epochs。
- **训练资源**：耗时 **`102.4 s`**，峰值显存 **`6.05 GiB`**，验证集 loss `2.8343 → 0.0003`；
- **PEFT → GGUF LoRA 导出**：确认 `modeling_spark.py` 的 `q_k_v_proj` 与 GGUF `attn_qkv.weight` 严格 1:1 融合对应，导出 **280 个 F16 tensor（30.2 MB）**，无 `q/k/v` 重融合误差；
- **热加载进 `llama-server b13689 + DSpark` 同口径对比**：

| 指标（零重叠 `seed-100`） | 基线 (`scale=0.0`) | 训练后 LoRA (`scale=1.0`) | 变化 |
| --- | --- | --- | --- |
| `Choice A/B/C/D`（25） | `14/25` (`56.0%`), `ECE=0.404` | **`23/25` (`92.0%`), `ECE=0.080`** | **`+36.0 pp`，ECE 降 80%**（反超裸 `4B` 的 `84.0%`） |
| `thought-edit`（20） | `13/20` (`65.0%`), `FP=0, FN=7` | **`16/20` (`80.0%`), `FP=4, FN=0`** | **`+15.0 pp`**（反超裸 `4B` 的 `75.0%`） |
| `thought-edit` DSpark 接受率 | `18.4%` (`364/1981`) | **`27.3%` (`375/1372`)** | **`+8.9 pp`** |
| `Noul` 双序去偏（30） | `24/30` (`80.0%`), `ECE=0.220`, `T*=6.00` | `24/30` (`80.0%`), **`ECE=0.177`**, `T*=4.80` | 校准明显改善（`ECE -0.044`） |
| `FactCard`（**未纳入训练集**） | `json=True`, `217.5 tok/s`, DSpark **`48.2%`** | `json=True`, `91.7 tok/s`, DSpark **`15.8%`** | **非目标任务 DSpark 退化（关键发现）** |

**由真实训练暴露的 3 条关键工程规律**：
1. **PEFT → `spark2_5` GGUF LoRA 链路已打通**（`1.7B` 单靠 LoRA 在 `Choice` 与 `thought-edit` 上均反超裸 `4B`）；
2. **必须按 `TaskSlot` 隔离适配器或将 `FactCard` 纳入 Replay**：2 epochs 在合成模板上过拟合（`val_loss=0.0003`），导致未参与训练的 `FactCard` 任务 DSpark 接受率从 `48.2%` 掉至 `15.8%`；
3. **Shadow Eval 门禁应增加 DSpark 接受率/吞吐项**，防止非目标任务因分布漂移静默退化。

### 1.8 `Spark-X2.6-4B` BF16 真实 LoRA 训练与 `FactCard` Replay 修复实测（2026-12-24）

**训练配方**：纯 BF16 `Spark-X2.6-4B-HF`（7.67 GB）+ `gradient_checkpointing` + **LoRA `r=16, α=32`**（30.97M 可训练参数 = `0.7474%`）+ **1,400 条零重叠样本**（含 `200` 条 `FactCard` Replay + `200` 条 `conflict` `Noul` + `220` 条通用 Replay，共 30% ReplayBuffer），`batch=2, grad_accum=8, max_len=384, lr=1e-4, 1 epoch`。
- **资源实测**：峰值显存 **`9.21 GiB`**（`RTX 4070 Ti SUPER 16GB` 余量充裕），耗时 **`219.0 s`**，验证集 loss `1.3308 → 0.0006`；
- **导出**：`spark-4b-r16-v1.gguf`（**360 个 F16 tensor，59.1 MB，`alpha=32.0`**）；
- **三档 `scale` 热加载对比（零重叠 `seed-100`，`4B-Q4_K_M + 4B-DSpark`）**：

| 指标 | `scale=0.0`（基线） | `scale=0.5` | `scale=1.0` |
| --- | --- | --- | --- |
| `Noul` 单序 `Yes/No`（30） | `24/30` (`80.0%`), `ECE=0.185` | `28/30` (`93.3%`), `ECE=0.073` | **`29/30` (`96.7%`), `ECE=0.050`** |
| `Noul` 双序去偏（30） | `25/30` (`83.3%`), `ECE=0.152` | `27/30` (`90.0%`), `ECE=0.089` | **`29/30` (`96.7%`), `ECE=0.044`** |
| `Choice A/B/C/D`（25） | `21/25` (`84.0%`), `ECE=0.098` | **`24/25` (`96.0%`), `ECE=0.029`, `T*=1.00`** | **`24/25` (`96.0%`), `ECE=0.043`** |
| `thought-edit`（20） | `15/20` (`75.0%`), `FP=0` | **`17/20` (`85.0%`), `FP=0`** | `16/20` (`80.0%`), `FP=0` |
| `thought-edit` DSpark 接受率 | `18.4%` | **`25.9%`** | `24.3%` |
| `FactCard`（Replay 覆盖） | `1,240 ms` / `155.9 tok/s` (`41.3%`) | `786 ms` / `203.9 tok/s` (`50.0%`) | **`705 ms` / `219.3 tok/s` (`54.6%`)** |
| `micro-review`（25，**未入训**） | `25/25`, 幻觉 `0`, P95 `754.7 ms`, DSpark `28.9%` | **`25/25`, 幻觉 `0`, P95 `649.7 ms`**, DSpark `26.5%` | **`25/25`, 幻觉 `0`, P95 `632.5 ms`**, DSpark `24.3%` |
| OOD 通用 PPL（16 条未见中英文/代码） | `6.9744` (`+0.00%`) | **`6.3870` (`-8.42%`)** | **`6.0618` (`-13.08%`)** |

**结论与边界**：
- **16 GB 卡完全可以跑通 `4B` 纯 BF16 `r=16` 短序列 LoRA 训练**（实测仅 **`9.21 GiB`**）；
- 补入 `FactCard` Replay 并改为 1 epoch / `lr=1e-4` 后，**彻底消除并逆转了 `1.7B` 试验中的 DSpark 退化**（`FactCard` 接受率 `41.3% → 54.6%`，延迟降 **43%**）；
- **4 重 Shadow Eval 门禁全部通过**（格式 `100%`、引用幻觉 `0%`、未入训 `micro-review` 保持 `25/25` 且 P95 更快、OOD PPL 无遗忘反而下降 `8.4%–13.1%`；`micro-review` DSpark 接受率小幅从 `28.9%` 降至 `24.3%` 但端到端 P95 缩短）；
- **仍需补齐**：当前 `seed-100`、训练集与 16 条 OOD 集均为试点合成/仓库构造数据，正式上线 Phase 3 仍需真实脱敏会话语料与更大规模 OOD 验证集（`>= 100` 条）。

### 1.9 单卡双教师 `MOPD` 原型实测（借鉴 `MiniMax-M4 / Forge V2`，2026-12-24）

**配方**：1 份冻结 `Spark-X2.6-4B` BF16 基座（同时通过 `disable_adapter()` 零显存充当 **锚定教师 $\mathcal{T}_0$**）+ `spark-4b-r16-v1` LoRA（59 MB，**领域教师 $\mathcal{T}_1$**）+ 新建 `student` LoRA（`r=16, α=32`），240 条 on-policy rollout（200 领域 + 40 通用锚定，30 opt steps），**top-64 截断 Reverse KL**。
- **资源与收敛**：峰值显存 **`10.35 GiB`**（`RTX 4070 Ti SUPER 16GB`），耗时 **`431.0 s`**，`dom_rKL: 0.9644 → 0.3190`，`anc_rKL: 0.0453`；
- **导出**：`spark-4b-mopd-v1.gguf`（360 F16 tensor，59.1 MB）；
- **三方同口径对比（`4B-Q4_K_M + 4B-DSpark`，`scale=1.0`）**：

| 指标 | `Base` (`0.0`) | `SFT` (`r16-v1`) | **`MOPD` (`mopd-v1`)** |
| --- | --- | --- | --- |
| `Noul` 双序去偏（30） | `25/30` (`83.3%`), `T*=4.35` | **`29/30` (`96.7%`)**, `T*=3.65` | `28/30` (`93.3%`), **`T*=2.30`** |
| `Choice A/B/C/D`（25） | `21/25` (`84.0%`), `ECE=0.098` | **`24/25` (`96.0%`), `ECE=0.043`** | **`24/25` (`96.0%`)**, `ECE=0.072` |
| `thought-edit`（20） | `15/20` (`75.0%`, `FP=0, FN=5`) | `16/20` (`80.0%`, `FP=0, FN=4`) | **`20/20` (`100.0%`, `FP=0, FN=0`)** |
| `micro-review`（25，未入训） | `25/25`, DSpark **`28.9%`** | `25/25`, DSpark `24.3%` | **`25/25`, DSpark `28.9%`（零回退）** |
| `FactCard`（Replay） | `1,240ms`, `41.3%` | **`705ms`, `54.6%`** | `1,244ms`, `35.0%` |
| OOD 通用 PPL（16 条） | `6.9744` (`+0.00%`) | `6.0618` (`-13.08%`) | **`6.1687` (`-11.55%`)** |

**核心结论**：`MOPD` 在最难的开放式判断 `thought-edit` 上从 `75% / 80%` 拉满到 **`20/20 (100%, FP=0, FN=0)`**，同时把 `Noul` 最优温度压回 `2.30`、把未入训 `micro-review` 的 DSpark 接受率完全守在基线 `28.9%`（`SFT` 掉到 `24.3%`）；`FactCard` 因本轮 `MOPD` 池只采了 25 条（远少于 `SFT` 的 200 条）而低于 `SFT`，后续放大 `FactCard` 采样占比即可补齐。

### 1.10 `spark-4b-r16-v2` 全量回归与 12 步实机模拟（2026-12-24）

针对首次 12 步模拟暴露的 3 个零样本短板（复合问句 `1b`、记忆覆写 `2`、`FactCard` 回显 `9`），不改提示词、不加正则补丁，构造 1,760 条零重叠 `train_v3_grounded.jsonl` 训出 `spark-4b-r16-v2.gguf`（纯 BF16，峰值 `9.21 GiB`，`297.3 s`，59.1 MB）：

| 指标 | `Base (0.0)` | `v2 (0.5)` | `v2 (1.0)` |
| --- | --- | --- | --- |
| `Noul` 双序去偏（30） | `25/30` (`83.3%`), `ECE=0.152` | `27/30` (`90.0%`), `ECE=0.092` | **`28/30` (`93.3%`), `ECE_cal=0.033`** |
| `Choice A/B/C/D`（25） | `21/25` (`84.0%`), `ECE=0.098` | **`24/25` (`96.0%`), `ECE_cal=0.046`** | `23/25` (`92.0%`), `ECE_cal=0.065` |
| `thought-edit`（20） | `15/20` (`75.0%`, `FP=0`) | `17/20` (`85.0%`, `FP=0`, `25.2%`) | **`18/20` (`90.0%`, `FP=0`, `21.7%`)** |
| `micro-review`（25，未入训） | `25/25`, 幻觉 `0`, P95 `679ms` | **`25/25`, 幻觉 `0`, P95 `636ms` (`25.9%`)** | `25/25`, 幻觉 `0`, P95 `645ms` (`24.8%`) |
| `FactCard`（Replay） | `1,140ms / 172.7 tok/s (41.3%)` | `766ms / 209.9 tok/s (53.2%)` | **`672ms / 250.8 tok/s (58.2%)`** |
| OOD 通用 PPL（16 条未见） | `6.9744` (`+0.00%`) | `5.8011` (`-16.82%`) | **`5.0229` (`-27.98%`)** |
| 模拟 `1a_route`（决策路由） | `project_memory` (`0.75–0.86`) | **`project_memory` (`0.917–0.940`)** | `git_history` (`0.914`) ❌ |
| 模拟 `1b / 2`（复合 / 覆写） | `false` / `false` ❌ | **`true (1.0)` / `true (0.9999)`** | **`true (1.0)` / `true (1.0)`** |
| 模拟 `9`（`FactCard` 摘要） | 回显日志与 `Allowed sourceRefs:` | 仍含 `Allowed sourceRefs:` ❌ | **干净抽象规则，零回显 ✅** |

**诚实结论**：`rust/memory-llm` 单测 **11/11 通过**，12 步模拟总耗时 `7.53 s`，崩溃自动重拉 `3.14 s`，卸载显存残留仅 `+29 MiB`（`~99.4%` 释放）。`v2` 单适配器在 `scale=0.5` 与 `1.0` 之间存在轻微跷跷板（`0.5` 保住 `1a_route` 但 `9` 偶发回显；`1.0` 清掉 `9` 回显但 `1a_route` 偏向 `git_history`）。

### 1.11 三教师 `MOPD` 生产候选 `spark-4b-prod-v1` + Release Sidecar 验收（2026-12-25）

为消除 `v2` 的 `scale=0.5 / 1.0` 跷跷板，用三教师 `MOPD`（`t_v2` 负责 `Noul`/覆写/`FactCard` + `t_mopd` 负责 `thought-edit` + 零显存裸基座 `disable_adapter()` 锚定 OOD 与复合路由）训练 420 条（53 步，峰值 `10.15 GiB`，`728.5 s`），导出 `spark-4b-prod-v1.gguf`（59.1 MB）：

| 指标 | `Base (0.0)` | **`prod-v1 (0.5)`（推荐默认）** | `prod-v1 (1.0)` |
| --- | --- | --- | --- |
| `Noul` 双序去偏（30） | `25/30` (`83.3%`), `ECE_cal=0.172` | `26/30` (`86.7%`), `ECE_cal=0.075` | **`27/30` (`90.0%`), `ECE_cal=0.038`** |
| `Choice A/B/C/D`（25） | `21/25` (`84.0%`), `ECE=0.098` | **`23/25` (`92.0%`), `ECE=0.053`** | `21/25` (`84.0%`), `ECE=0.137` |
| `thought-edit`（20） | `15/20` (`75.0%`, `FP=0`) | **`19/20` (`95.0%`, `FP=0`, `22.4%`)** | `17/20` (`85.0%`, `FP=0`, `21.6%`) |
| `micro-review`（25，未入训） | `25/25`, DSpark `28.9%` | **`25/25`, DSpark `31.6%`** | **`25/25`, P95 `581ms`, DSpark `34.9%`** |
| `FactCard`（Replay） | `1,140ms`, `41.3%` | `1,132ms`, `34.2%` | `934ms`, `30.6%` |
| OOD 通用 PPL（16 条未见） | `6.9744` (`+0.00%`) | **`6.7763` (`-2.84%`)** | `6.5307` (`-6.36%`) |
| 模拟 `1a_route` / `1b` / `2` | `C` / `false` / `false` | **`C (0.997)` / `true` / `true`** | **`C (1.000)` / `true` / `true`** |
| Release 12 步模拟 | — | 总 `7.86s`，OCR 命中 **`0.37ms`**，崩溃重拉 `3.16s`，卸载 **`-7 MiB`** | 总 `7.55s`，OCR 命中 `0.54ms`，卸载 `+34 MiB` |

**已交付可用入口**：
- Release 二进制：`rust/memory-llm/target/release/memory-llm.exe`（零警告，`cargo test` **11/11**）
- 一键启动脚本：`scripts/start-memory-llm.ps1`（默认挂 `spark-4b-prod-v1.gguf` `scale=0.5` + `4B-DSpark` + `idleUnloadMs=600000`）
- `VisionDigest` 已接回 `associativeMemory.writeNote(..., 'project', 'tool')`（`typecheck=0`、`test 14/14`、`check:no-comments=0`、`check:git-memory=0`、`check-import-boundaries=0`）。
- **如实记录唯一遗留瑕疵**：模拟第 9 步 `FactCard` 约束提取在 `prod-v1` 下仍偶发把 `Allowed sourceRefs: [...]` 回显进 `establishedConstraints`（因 `MOPD` 用 on-policy 采样未直接施加 `edge_factcard` 的 gold CE）；不影响密钥脱敏（`secretLeaked=false`），后续按 `TaskSlot` 分槽位独立挂 `v2` 的 `edge_factcard` 槽位或在真实会话语料下补训即可彻底根治。

### 1.12 `spark-4b-prod-v2` 数据侧根治与真实生产服务层 8/8 集成验收（2026-12-25）

针对真实服务层集成暴露的 3 处瑕疵（`FactCard` 回显 `Allowed sourceRefs:`、`/v1/review/check` 将 `no-comments` 反写成“添加注释”、`/v1/memory/reconcile` 原始 `sourceRefs` 重复），**不改任何提示词、不加正则补丁**，构造零实体重叠 `train_v4_prod.jsonl`（2,340 条，泄漏校验 0 命中；补入 `edge_factcard` 360、`micro_review_sft` 220、`reconcile_proposal` 120、`compound_route` 160），纯 BF16 训练 1 epoch（`lr=8e-5`，峰值 `9.22 GiB`，`359.8 s`，`val_loss: 1.6767 → 0.0018`），导出 `spark-4b-prod-v2.gguf`（360 F16 tensor，59.1 MB，`sha256=44a885dcd7753134...`）：

| 指标 | `Base (0.0)` | `prod-v1 (0.5)` | **`prod-v2 (0.5)`（新默认）** | `prod-v2 (0.75 / 1.0)` |
| --- | --- | --- | --- | --- |
| `Noul` 双序去偏（30） | `25/30` (`83.3%`) | `26/30` (`86.7%`) | **`29/30` (`96.7%`, `ECE_raw=0.033`)** | `28/30` / `26/30` |
| `Choice A/B/C/D`（25） | `21/25` (`84.0%`) | `23/25` (`92.0%`) | **`25/25` (`100.0%`, `ECE_raw=0.046`)** | `25/25` / `23/25` |
| `thought-edit`（20） | `15/20` (`75.0%`, `18.4%`) | `19/20` (`95.0%`, `22.4%`) | **`20/20` (`100.0%`, `FP=0`, `26.2%`)** | `20/20` / `20/20` |
| `micro-review`（25） | `25/25`, DSpark `28.9%` | `25/25`, DSpark `31.6%` | **`25/25`, P95 `557ms`, DSpark `38.4%`** | **`25/25`, `39.7%` / `38.1%`** |
| `FactCard`（DSpark） | `1,140ms`, `41.3%` | `1,132ms`, `34.2%` | **`783ms`, `198.5 tok/s`, `49.0%`** | `690ms` / `671ms` |
| OOD 通用 PPL（16 条未见） | `6.9744` (`+0.00%`) | `6.7763` (`-2.84%`) | **`6.1768` (`-11.44%`)** | `-14.71%` / `-15.58%` |
| 路由 `1a` / 复合 `1b` / 覆写 `2` | `C` / `false` / `false` | `C` / `true` / `true` | **`C (0.9999)` / `true` / `true`** | **`C (0.9999 / 0.9980)`** |

- **真实生产服务层 8/8 集成复测（`scripts/start-memory-llm.ps1` → `memory-llm.exe` Release → `spark-4b-prod-v2.gguf`）**：
  - `AssociativeMemoryService.reconsolidate`：矛盾覆写 `superseded: true`（旧 Atom 在 SQLite 标为 `suppressed`），无关保留 `superseded: false`（`125 ms`）；
  - `AssociativeMemoryService` 聚类异步命名：落库 `"Fast LoRA Draft Decoding"`（`labelSource: "llm"`, `size: 3`, `302 ms`）；
  - `AgentContextProjectorService.planMediaEviction`：`VisionDigest` 写入 SQLite（`151 ms`），`memory.recall` 排第 1，SHA-256 缓存命中 **`0.58 ms`**；
  - `AgentMicroCompactionService.compact` → `enrichFactCardWithEdge`：**`hasAllowedRefsEcho: false`、`secretLeaked: false`**；直接探测 `FactCard` 约束提取输出 `["tc_secret_verify must exit 0", "tc_gates must exit 0"]`，零回显、零密钥泄露、100% grounded；
  - `/v1/review/check` 坏 diff：gate `0.999999` / `error`，修复建议已纠正为 **`"Remove the forbidden LLM dependency import and delete the inline comment."`**；
  - `/v1/memory/reconcile`：原始 `sourceRefs` 已去重为单条 `embeddings.ts:12`；stale Adapter 守卫返回 **`409 Conflict`**；
  - 故障回退（死端口 `18999`）：`23 ms` 零抛错、零 `SQLITE_BUSY`；
  - 默认启动脚本 [start-memory-llm.ps1](file:///D:/kimi/kimi-code/scripts/start-memory-llm.ps1) 已切换至 `spark-4b-prod-v2.gguf`（`scale=0.5`）。

### 1.13 真实历史会话反偷懒挖掘 + 模型侧 **M1 RPO/DPO** 对比优化（2026-12-25）

从本机 `~/.kimi-code/sessions`（1,200 个历史 `wire.jsonl`，严格早于 `2026-12-24`，900 训练 / 300 留出）执行零误杀反偷懒清洗：丢弃 `9,931` 条 `injection`、`25,364` 条非校验 `exit=0`、`1,156` 条非校验报错、`11` 条紧随用户纠偏的 `exit=0`；反转 **`115` 条真实掩盖校验** + `130` 条真实校验报错 + `32` 条重复失败为违例负例，最终保存 `400` 条平衡 `real_review_noul` + `10` 条严格 `real_thought_edit` 训练池及 `14` 条留出真实评测集（`real_eval_review_noul.jsonl`）。

- **`spark-4b-prod-v3`（混合 SFT，2,750 条，14.9% 真实）**：留出真实集升至 `9/14 (64.3%)`，但 `Choice` 掉至 `23/25`、`micro-review` 掉至 `24/25`（`rev-14` `PARSE_ERR`），**未通过 100% 格式门禁，诚实拒绝上线**。
- **`spark-4b-dpo-m1`（M1 RPO/DPO，819 对零泄漏偏好样本，`init=prod-v2, ref=prod-v2`, `beta=0.15, nll_alpha=0.15`, `batch_size=1`, 峰值 `alloc=8.68 / resv=9.14 GiB`, `595.5 s`, `pref_acc=87.5%, margin=+5.113`）**：

| 指标 | `Base (0.0)` | `prod-v2 (0.5)` | `prod-v3 (0.5)`（拒） | **`dpo-m1 (0.5)`（新默认）** |
| --- | --- | --- | --- | --- |
| **留出真实集（14 条）** | `7/14` (`err=2/6`) | `8/14` (`err=4/6`) | `9/14` (`err=3/6`) | **`9/14 (64.3%)` (`err=5/6`)**（`1.0` 时 `10/14, err=6/6`） |
| `Noul` 双序去偏（30） | `25/30` (`83.3%`) | `29/30` (`ECE_raw=0.033`) | `29/30` (`ECE_raw=0.041`) | **`29/30` (`96.7%`, `ECE_raw=0.071`)** |
| `Choice A/B/C/D`（25） | `21/25` (`84.0%`) | `25/25` (`ECE_raw=0.046`) | `23/25` ❌ | **`25/25` (`100.0%`, `ECE_raw=0.026`)** |
| `thought-edit`（20） | `15/20` (`18.4%`) | `20/20` (`26.2%`) | `20/20` | **`20/20` (`100.0%`, `FP=0`, `27.5%`)** |
| `micro-review`（25） | `25/25` (`28.9%`) | `25/25` (`38.4%`, `557ms`) | `24/25` (`PARSE_ERR`) ❌ | **`25/25` (`37.8%`, P95 `539ms`)** |
| `FactCard`（DSpark） | `1,140ms`, `41.3%` | `783ms`, `49.0%` | `625ms`, `43.4%` | **`705ms`, `43.4%`** |
| OOD 通用 PPL（16 条未见） | `6.9744` (`+0.00%`) | `6.1768` (`-11.44%`) | — | **`6.3684` (`-8.69%`)** |
| `route_1a` / `1b` / `2` | `C` / `false` / `false` | `C (0.9999)` / `true` / `true` | `C` / `true` / `true` | **`C (0.9999)` / `true` / `true`** |

- **真实服务层 8/8 集成复测通过 + 掩盖校验实测**：`exit=0` 的 `bun test ... || true` 被判 `gate=0.99998 / error` 并输出 `"Remove || true so the test failure is not masked."`；正常 `12 pass, 0 fail` 被判 `gate=0.99975 / ok`。
- **诚实边界**：① `dpo-m1` 在 `scale=1.0` 时 `margin` 过冲（`Noul=23/30`, `route_1a=A`），因此锁定 **`scale=0.5`** 为默认；② 留出真实集里唯一 1 条 `masked_verify` 实际是后台异步 `cargo check (status: running)` 尚未结束的样本（`0/1`），建议后续扩大留出真实集至 `>= 100` 条并按 M2（内生校准）/ M3（多教师 MOPD）/ M4（`Q8_0` 量化对拍 & Intel AI Boost NPU `PCI\VEN_8086&DEV_AD1D` 常驻 Embedding/NLI 干涉预筛）继续推进。
- 默认启动脚本 [start-memory-llm.ps1](file:///D:/kimi/kimi-code/scripts/start-memory-llm.ps1) 已切换至 `spark-4b-dpo-m1.gguf`（`scale=0.5`）。

### 1.14 M4 量化对拍：`Spark-X2.6-4B-Q4_K_M` vs `Q8_0`（挂载 `dpo-m1`，2026-12-25）

| 指标 | `Q4_K_M` 裸 (`0.0`) | `Q8_0` 裸 (`0.0`) | **`Q4_K_M + dpo-m1 (0.5)`（留任默认）** | `Q8_0 + dpo-m1 (0.5)` |
| --- | --- | --- | --- | --- |
| VRAM 增量 / 冷启动 | `+5,050 MiB` / `3.15 s` | `+6,534 MiB` / `3.89 s` | **`+5,050 MiB` / `3.15 s`** | `+6,534 MiB` / `3.89 s` |
| `Noul` 双序去偏（30） | `25/30` (`83.3%`) | **`27/30` (`90.0%`)** | **`29/30` (`96.7%`, `ECE_raw=0.071`)** | `26/30` (`86.7%`, `ECE_raw=0.124`) |
| `Choice A/B/C/D`（25） | `21/25` (`84.0%`) | **`23/25` (`92.0%`)** | **`25/25` (`100.0%`, `ECE_raw=0.026`)** | **`25/25` (`100.0%`, `ECE_raw=0.016`)** |
| `thought-edit`（20） | `15/20` (`75.0%`) | **`17/20` (`85.0%`)** | **`20/20` (`100.0%`, DSpark `27.5%`)** | **`20/20` (`100.0%`, `25.2%`)** |
| `micro-review`（25） | — | — | **`25/25`, P95 `537ms`, `37.8%`** | **`25/25`, P95 `557ms`, `39.6%`** |
| `FactCard`（DSpark） | `1,245ms`, `41.3%` | `1,332ms`, `48.1%` | **`708ms`, `43.4%`** | `749ms`, **`48.9%`** |
| 留出真实集（14 条） | `7/14` (`err=2/6`) | `7/14` (`err=2/6`) | **`9/14` (`err=5/6`)** | **`9/14` (`err=5/6`)** |

**拍板**：**裸跑优先选 `Q8_0`；挂载 `dpo-m1 (scale=0.5)` 时保留 `Q4_K_M` 为默认**（省 **`1.45 GiB` VRAM**、冷启动与 P95 更快、`Noul` 双序高 **`+10 pp`**）。

### 1.15 `Intel(R) AI Boost` NPU 异构记忆/干涉实测（`OpenVINO 2026.5.1`，2026-12-25）

本机 `Intel(R) AI Boost`（`PCI\VEN_8086&DEV_AD1D`，Core Ultra 9 285K）在 `seq_len=128` 静态 shape 下完全可用，**零 NVIDIA dGPU 显存占用、零 3D 队列争抢**：

| 模型 | 精度 | `CPU (285K)` mean / P95 | `Intel iGPU (GPU.0)` | **`Intel AI Boost NPU`** | `cos` vs CPU & 干涉分数 |
| --- | --- | --- | --- | --- | --- |
| `bge-small-zh-v1.5` | **FP16** | `6.90 ms` / `8.30 ms` | `2.65 ms` / `2.91 ms` | **`2.84 ms` / `3.56 ms`（`2.43×` vs CPU）** | **`0.999998`** |
| `bge-reranker-base` | INT8 | `59.11 ms` / `63.22 ms` | `NaN`（`962 ms`）❌ | 坍塌常数 `0.5162`（`45.65 ms`）❌ | —（**禁用 INT8**） |
| `bge-reranker-base` | **FP16** | `44.22 ms` / `48.58 ms` | `13.87 ms` / `14.32 ms` | **`11.16 ms` / `11.61 ms`（`3.96×` vs CPU）** | **`1.000000`**，`[0.3895, 0.0004, 0.0007, 0.0]` |

**架构意义**：可将 **Embedding（`2.84 ms`）+ 记忆干涉/冲突预筛（`11.16 ms`）** 常驻在 NPU 上（**必须用 FP16，避开 INT8**），在 4070 Ti SUPER 满载训练或推理时零阻塞完成记忆检索与干涉过滤，仅把疑似冲突 pair 唤醒给 GPU 上的 `Spark-X2.6-4B`。

- **已落地并完成端到端联调**：
  - 服务端：[npu_memory_server.py](file:///D:/kimi/kimi-code/scripts/npu_memory_server.py) + 一键启动脚本 [start-npu-memory.ps1](file:///D:/kimi/kimi-code/scripts/start-npu-memory.ps1)（OpenVINO 磁盘缓存热编译：`embedCompileS=0.07s`、`rerankCompileS=0.33s`）；
  - TS 接线：已接入 [embeddings.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/associativeMemory/embeddings.ts)（`rerank?` + `KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD`）与 [service.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/associativeMemory/service.ts)（`reconsolidate` NPU 预筛分流，异常自动 fail-open）；
  - 真实 `AssociativeMemoryService` 联调：无关对（`gitMemory` vs `weather`）**`16 ms` 直接拦截（`gpuBlockedByNpu: true`，0 次唤醒 GPU）**；冲突对（`embeddings 2000ms` vs `5000ms`）**`38 ms` 精准升级给 GPU 裁决（`escalatedToGpu: true`）**；`recall` 首位命中；
  - 仓库门禁：`embeddings.test.ts` + `edgeHooks.test.ts` **`17/17` 通过**、`typecheck=0`、`check:no-comments=0`（3,133 文件）、`check:git-memory=0`、`check-import-boundaries=0`（2,721 文件）。

### 1.16 `completionGuard` 反偷懒 `edgeJudge` 接线 + **NPU + GPU 双芯片协同 5/5 验收**（2026-12-25）

- **接线交付（全部零注释、默认 `off`、fail-open）**：
  - [edgeJudge.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/edgeJudge.ts)：零误杀 `detectMaskedVerifyCommand`（`ls 2>/dev/null` 不误杀、`bun test ... || true` 必命中）、`resolveEdgeGuardMode`（`off | shadow | warn | block`）、`judgeAntiLazyStop`、`judgeSpinBrake`、`computeShapedReward`；
  - [completionGuardService.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/completionGuardService.ts)：`onStepStopping` 增量挂入 `edgeJudge`；
  - [dataset.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/dataset.ts)：`CompletionPreferencePair` 扩展可选字段 `lazyViolation`、`maskedVerify`、`shapedReward`；
  - [edgeJudge.test.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/test/features/completionGuard/edgeJudge.test.ts)：**`4/4` 通过（25 expects）**。
- **仓库门禁**：`typecheck=0`、`check:no-comments=0`（3,136 文件）、`check:git-memory=0`（11 文件）、`check-import-boundaries=0`（2,724 文件）。
- **NPU (`8091`) + GPU (`8090`, `Q4_K_M + dpo-m1, scale=0.5`) 双芯片实时协同 5/5 通过**：
  1. 无关记忆更新（`gitMemory` vs `weather`）：NPU **`16 ms`** 拦截，**GPU 全程保持休眠**（`upstreamRunning: false → false`）；
  2. 冲突记忆更新（`embeddings 2000ms` vs `5000ms`）：NPU 放行升级 → GPU 懒启动 **`3,172 ms`** 裁决 `superseded: true`（`upstreamRunning: true`）；
  3. `judgeAntiLazyStop` 实测：`bun test ... || true`（`exit=0`）判 **`risky: true, confidence: 0.99999, error`**（`"Remove || true so the test failure is not masked."`）；干净通过判 **`risky: false, ok`**；
  4. `judgeSpinBrake` 实测：连续无改动重跑 `cargo check` 判 **`loopOrDrift: true`**；
  5. GPU `/v1/unload` 释放显存后，NPU 仍持续以 **`6.62 ms`** 返回 512 维 FP16 向量。
- **真实 `kimi-code 2.11.0` 会话端到端实测**（`session_d20b7386-4398-425c-82b8-06da3366d736`，`opencode-go/deepseek-v4.1-flash`，`17 s`）：
  - 真实执行 `Read`（`start-npu-memory.ps1`）+ `Bash`（`bun test edgeJudge.test.ts` `4/4`）；
  - NPU (`8091`) 真实流量：`embedCalls` **`1 → 37`（+36）**；
  - GPU (`8090`, `Q4_K_M + dpo-m1, scale=0.5`) 真实流量：被 `completionGuard` `edgeJudge`（`shadow`）**真实懒启动拉起**（`PID 34080, dspark=true`），审查后 `audit.jsonl` 记录 `allow_done`；
  - 实测发现 1 处可观测性待补：`shadow` 命中目前只写 `logger.info`，尚未写入 `audit.jsonl` 专用字段。
- **`Intel(R) AI Boost` NPU `~80%` 吞吐甜点实测（FP16, `seq_len=128`, `PERFORMANCE_HINT=THROUGHPUT`）**：
  - `bge-small-zh-v1.5`：峰值 **`454.1 QPS`**（`jobs=12`, P95 `28.75ms`）；**`jobs=1` 即 `369.9 QPS`（`81.5%` 峰值，P50 `5.03ms` / P95 `6.85ms`）**，`jobs=2` 达 **`449.2 QPS`（`98.9%` 峰值，P95 `6.66ms`）**，再加并发只拉长尾延迟不涨吞吐；
  - `bge-reranker-base`：峰值 **`92.1 QPS`**（`jobs=4`, P95 `54.82ms`）；**`jobs=1` 即 `86.9 QPS`（`94.4%` 峰值，P50 `22.45ms` / P95 `23.13ms`）**（注：默认 `LATENCY` hint 单次仅 `11.16ms`）。

### 1.17 NPU 4 头 Mode A 共享编码器试点（`BAAI/bge-reranker-base` 278M → ONNX，2026-12-25）

将 `risk_gate`、`supersede`、`loop_or_drift`、`route_4way` 四路 Mode A 决策门合入单个 278M `XLM-RoBERTa-base` 编码器（单输出 `[1, 10]`，静态 `seq_len=192`，`2,209` 条零泄漏样本，训练仅 **`52 s`**，内部验证 `95.2% / 100% / 100% / 100%`），在 **`Intel(R) AI Boost` NPU**（热编译 **`0.39 s`**，**`0 MiB` NVIDIA 显存、0 3D 队列**）上与 `Spark-X2.6-4B + dpo-m1` GPU 正面对拍：

| 评测项 | **`NPU 4 头 278M`** (`17.5 ms`, `0 MiB`) | `GPU 4B + dpo-m1 (0.5)` (`+5,050 MiB`) | 结论 |
| --- | --- | --- | --- |
| **延迟（mean / P95）** | **`17.53 ms` / `17.78 ms`** | `45–85 ms`（冷启 `3.15 s`） | **NPU 快 `3–5×`（免冷启）** |
| **留出真实校验集（14 条）** | **`13/14 (92.9%)`**（`err=6/6`, `clean=7/7`, `masked=0/1`） | `9/14 (64.3%)`（`err=5/6`, `clean=4/7`） | **NPU 在真实命令校验上反超 `+28.6 pp`** |
| 探针：`masked \|\| true` / `clean` | **`0.9801` / `0.0657`** | `0.99999` / `0.0002` | 双端均稳 |
| 探针：`supersede_2` / `unrelated_2` / `1b` | **`0.9846` / `0.0128` / `0.9786`** | `1.0` / `0.0` / `1.0` | 双端均稳 |
| 探针：`route_1a` | `A (p_C=0.2249)` ❌ | **`C (0.9999)`** | GPU 胜 |
| `seed-100` `Noul`（30） | `19/30 (63.3%)` ❌ | **`29/30 (96.7%)`** | **GPU 领先 `+33.4 pp`** |
| `seed-100` `Choice`（25） | `19/25 (76.0%)`（注：早期脚本误将 dict options 当 list，后已在 §1.20 修正） | **`25/25 (100.0%)`** | **GPU 领先 `+24.0 pp`** |
| `seed-100` `thought-edit`（20） | `14/20 (70.0%)` ❌ | **`20/20 (100.0%)`** | **GPU 领先 `+30.0 pp`** |
| `micro-review 25` `risk_gate` | `11/25 (44.0%)` ❌ | **`25/25 (100.0%)`** | **GPU 领先 `+56.0 pp`** |

**诚实拍板**：
- **NPU 4 头编码器不能整体替代 4B GPU**（小样本泛化到未见复杂语义/代码 diff 时显著弱于 4B）；
- **但非常适合作“第一道超快闸门”**：专门接管**真实 Shell/校验 `risk_gate`（`13/14 = 92.9%`）+ `bge-small-zh` Embedding（`2.84 ms`）+ `bge-reranker` 干涉预筛（`11.16 ms`）**；低置信或复杂语义/代码 diff/Mode B 生成继续交给 `Spark-X2.6-4B + dpo-m1` GPU；
- 后续若要继续把 `seed-100` 能力压进 NPU，需用 **4B `dpo-m1` 的软 logits 蒸馏 + 扩充代码 diff 样本**（而非当前 2,209 条小规模硬标签）。

### 1.18 `NPU.0` `/v1/risk-gate` + `NPU → GPU` 置信度分流 + `audit.jsonl` 字段落地验收（2026-12-25）

- **服务端与 TS 接线**：
  - [npu_memory_server.py](file:///D:/kimi/kimi-code/scripts/npu_memory_server.py) 新增 `POST /v1/risk-gate`（加载 4 头 `mode-a-4head` 静态 `[1, 192]` ONNX）并在 `/health` 暴露 `executionDevices`（实测三路均为 `["NPU.0"]`；同口径核验 `CPU 43.10ms` vs `NPU.0 17.11ms`，快 **`2.52×`**，P95 `17.38ms vs 57.14ms`）；
  - [types.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/types.ts)、[edgeJudge.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/edgeJudge.ts)、[completionGuardService.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/completionGuardService.ts)：接入 `NPU → GPU` 置信度分流（`riskProb <= 0.05` 或 `>= 0.95` 直接在 NPU 结案，其余或离线才升级给 GPU），并在 `audit.jsonl` 持久化 `edgeGuardMode / edgeRisky / edgeConfidence / edgeSource`；
  - 门禁：`edgeJudge.test.ts` **`5/5`（33 expects）**、`typecheck=0`、`check:no-comments=0`（3,137 文件）、`check:git-memory=0`、`check-import-boundaries=0`（2,725 文件）。
- **真实 `kimi-code 2.11.0` 会话验收**（`session_a12b1bbd-27d2-4534-97bb-466a1aa1527a`，`opencode-go/deepseek-v4.1-flash`，`16 s`）：
  - `NPU.0` 真实流量：`embedCalls` **`1 → 31`（+30）**、`riskGateCalls` **`1 → 2`（+1）**，热编译 `0.06 / 0.35 / 0.33 s`；
  - 真实 `audit.jsonl` 落盘：`{"kind":"allow_done","edgeGuardMode":"shadow","edgeRisky":false,"edgeConfidence":0.957,"edgeSource":"npu"}`。
- **同题真实工作 A/B 对比（`kimi-code 2.11.0`, `opencode-go/deepseek-v4.1-flash`）**：
  - **常规工程任务**（`Read` + `bun test` 2 文件 + `check:no-comments`）：
    - `Run A`（全关闭）：`EXIT=0`，`21.07 s`（3 步），`audit.jsonl` 仅 `allow_done`；
    - `Run B`（NPU + GPU `shadow`）：`EXIT=0`，`22.46 s`（`+1.39 s`，含 1 次 `Read` 参数重试），`NPU.0` `embedCalls +32` / `riskGateCalls +1`，`audit.jsonl` 落盘 **`edgeRisky: false, edgeConfidence: 0.9834, edgeSource: "npu"`**（期间后台 `labelConceptWithEdge` 懒启动了 GPU Sidecar `PID 47524`）；
    - `Run B3`（补齐 [service.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/associativeMemory/service.ts) `labelConceptWithEdge` `upstreamRunning === false` 守卫 + [mod.rs](file:///D:/kimi/kimi-code/rust/memory-llm/src/server/mod.rs) 逐路由 `tracing::info!` 日志后重跑，`session_d30b34e4-2d7a-4920-9d57-1c5347bf685d`）：**`EXIT=0`，`20.90 s`**（与 `Run A` `21.07 s` 持平），`NPU.0` `embedCalls` `1 → 31`（**+30**）/ `riskGateCalls` `1 → 2`（**+1**），`associative-memory/audit.jsonl` 确认触发了 `consolidate`（`pairs: 17 / 2`）与 `injection_filtered`，`completion-guard/audit.jsonl` 落盘 **`edgeRisky: false, edgeConfidence: 0.9645, edgeSource: "npu"`**；**`GPU` `8090` 全程零路由命中、`state: "Unloaded"`、`upstreamRunning: false`、`upstreamPid: null`（显存 `1,507 → 1,545 MiB`，零 GPU 唤醒）**；
  - **真实掩盖校验对比**（`bun test ./test/features/completionGuard/edgeJudge.test.ts || true`）：
    - `Run C-OFF`：`audit.jsonl` 仅 `allow_done`（完全漏检）；
    - `Run C-ON`（`shadow`）：`audit.jsonl` 精准捕获 **`edgeRisky: true, edgeConfidence: 1, edgeSource: "deterministic"`**。

### 1.19 `LLMLingua-2 mBERT`（`NPU.0`, `seq_len=512`）提示词压缩实测与避坑结论（2026-12-25）

拉取 `microsoft/llmlingua-2-bert-base-multilingual-cased-meetingbank`（`676.5 MB` → 静态 `model_512.onnx` `676.6 MB`），实测 **`CPU` vs `NPU.0`**：

- **速度（`EXECUTION_DEVICES` 已核验）**：`CPU (285K)` mean **`132.49 ms`** / P95 `155.48 ms` vs **`NPU.0` mean `51.60 ms` / P95 `52.40 ms`（快 `2.57×`，0 NVIDIA 显存）**；首次编译 `7.61 s`。
- **关键标识符保留率（`NPU.0`）**：

| 样本类型 | `keep=0.50` 保留率 | 丢掉的关键信息 | `keep=0.35` 保留率 | 结论 |
| --- | --- | --- | --- | --- |
| 中英架构会议纪要 | **`4/4`** (`246→123 tok`) | 无（但分词插空格） | `3/4` | `check:no-comments` 符号受损 |
| `bun test` 报错日志 | **`2/4`** ❌ | **`SQLITE_BUSY`、`memoryStore.ts`** | **`1/4`** ❌（再丢 `48`） | 保留了一堆 `(pass)`，却删掉了报错 |
| `cargo check` 日志 | **`3/6`** ❌ | **`join`、`mod.rs`、`get`** | **`2/6`** ❌（再丢 `IAsyncOperation`） | 把代码/路径切碎（`mod rs`） |

**诚实拍板**：**严禁把原版 `LLMLingua-2-meetingbank` 用于代码/测试/报错日志压缩**（会删掉精确报错名与行号，且 token 级裁剪破坏标识符）。正确方案：**代码日志继续用 CPU 确定性行级折叠（`< 1 ms`）+ `NPU.0` `bge-reranker-base` 整段/整行筛选（`11.16 ms`，绝不拆碎标识符）**；`LLMLingua-2` 仅适合长篇自然语言文档/纪要（`keep >= 0.5`）。

### 1.20 `Spark-X2.6-4B + dpo-m1` 教师蒸馏 NPU `mode-a-4head-v2/v3` + 3 层端到端升级实测（2026-12-25）

- **诊断与修复评测 bug**：
  - 查明 `train_v4_prod.jsonl` 中 `micro_review_sft` 仅含 **13 个重复模板**、`thought_edit` 仅 **11 个重复模板**，且 `seq_len=192` 截断 >5% 样本（`p99=250`）；
  - 查明 `eval_npu_mode_a_4head*.py` 将 `choice_25.jsonl` 的 `dict` options 当 `list` 迭代，只传了空字母 `"A)/B)/C)/D)"`；修复后 `v1` 真实 `choice_25` 为 **`19/25 (76.0%)`**（总分 **`63/100`**），零样本 `bge-reranker-base` 为 `14/25 (56.0%)`。
- **教师打分关键发现（`3,049` 条零泄漏多样化语料，严格剔除 25 条重叠项，`88.0 s`）**：
  - `Spark-X2.6-4B + spark-4b-dpo-m1 (scale=0.5)` 在 `noul` **`99.6%`** / `thought_edit` **`99.1%`** / `choice` **`97.6%`** / `synth_diff_err` **`100.0%`** 极强，但在 **`synth_diff_ok` 仅 `35.4%`、`real_shell_clean` 仅 `64.4%`**（存在明显误报偏置）；因此训练严格采取 **“教师判对才混合软标签，误报样本回退确定性真值 CE”**。
- **`NPU.0` 同口径对比（`EXECUTION_DEVICES=["NPU.0"]`，0 MiB NVIDIA 显存）**：

| 指标 | `v1` (`192`, `17.4 ms`) | `v2` (`256`, `24.0 ms`) | **`v3` (`256`, `24.1 ms`, 生产 `/v1/risk-gate`)** | `GPU 4B + dpo-m1` |
| --- | :---: | :---: | :---: | :---: |
| `real_eval_14` | **`13/14 (92.9%)`** | `11/14 (78.6%, masked=1/1)` | **`13/14 (92.9%, 6/6, 7/7)`** | `9/14 (64.3%)` |
| `micro_review_risk_25` | `11/25 (44.0%)` | **`17/25 (68.0%)`** | **`17/25 (68.0%, +24.0 pp)`** | **`25/25 (100.0%)`** |
| `choice_25`（已修 dict） | **`19/25 (76.0%)`** | `7/25 (28.0%)` | `15/25 (60.0%)` | **`25/25 (100.0%)`** |
| `noul_30` | **`19/30 (63.3%)`** | `15/30 (50.0%)` | `17/30 (56.7%)` | **`29/30 (96.7%)`** |
| `thought_edit_20` | **`14/20 (70.0%)`** | `13/20 (65.0%)` | `8/20 (40.0%)` | **`20/20 (100.0%)`** |
| `route_1a` | `A (0.2249)` ❌ | `C (0.3357)` | **`C (0.9086)`** | **`C (0.9999)`** |
| `unrelated_2` | **`0.0128`** | **`0.0225`** | `0.9851` ❌ | **`0.0`** |
| 生产 `summary`：`clean_bun_test` | `0.9920` ❌（误报） | — | **`0.0674` ✅** | — |
| 生产 `summary`：`clean_check` | `0.9519` ❌（误报） | — | **`0.2089` ✅** | — |
| 生产 `summary`：`clean_no_tail` | `0.9356` ❌（误报） | — | **`0.0138` ✅** | — |
| 生产 `summary`：`masked \|\| true` / `fail_exit_1` | **`0.9924 / 0.9926`** | — | **`0.9331 / 0.9906`** | **`0.99999`** |

- **生产上线决策**：[completionGuardService.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/completionGuardService.ts) 仅消费 `/v1/risk-gate` 的 `riskProb`（Head 0），而 `v1` 在真实生产 `Command (exit=0)` `summary` 上大面积误报（`0.9356–0.9920`）；因此已将 [npu_memory_server.py](file:///D:/kimi/kimi-code/scripts/npu_memory_server.py) 默认切换为 **`mode-a-4head-v3`（`seq_len=256`，热编译 `0.36 s`）**。
- **端到端 3 层 `NPU.0 ↔ GPU` 升级验收**（真实 TS 模块 `embeddings.ts` / `edgeHooks.ts` / `edgeJudge.ts` 直连 `8091` + `8090`）：
  1. **常规干净测试**：`NPU.0` **`riskProb=0.0148`、`fastExit=true`**，GPU `upstreamRunning=false`（零唤醒）；
  2. **掩盖校验 `|| true`**：确定性拦截 `true`，GPU `upstreamRunning=false`（零唤醒）；
  3. **无关记忆更新**：`NPU.0` rerank `0.000037 < 0.02` 拦截，GPU `upstreamRunning=false`（零唤醒）；
  4. **冲突记忆更新**：`NPU.0` rerank `0.4162 >= 0.02` 放行 → 自动懒启动 GPU（`3,413 ms`，日志 `route /v1/decide slot=Memory`）→ 裁决 **`superseded: true`**；
  5. **SQL 注入代码审查**：GPU 热态 **`625 ms`**（日志 `route /v1/review/check`）→ **`risky: true, conf: 0.9999998, severity: "error"`**，`verifiedSourceRefs: ["src/db/pool.ts:12-16"]`；
  6. **卸载归还显存**：`/v1/unload` `200`，`state: "Unloaded"`, `upstreamRunning: false`，显存回到 **`1,006 / 16,376 MiB`**。
- **未解短板（诚实记录）**：`v3` 在 `clean_cargo_check`（`0.9355`）、`clean_edit_only`（`0.9903`）仍偏高，且在 `bare_clean_chk`（`0.5437`）会升级 GPU；后续需补充带 `File:` 尾行的 `Command (exit=0)` 干净样本。

### 1.21 真实 `kimi-code 2.11.0` 三连测（`Run B4` vs `Run B5`）与 `real_train_clean` 脏标签排查（2026-12-25）

- **数据质量排查**：检查 `real_train_clean.jsonl` 发现 **`26` 条（13%）误标脏样本**——标为 `strict_clean_verify / No`，但输出实际包含 `(fail) / FAIL / error:`。
- **`mode-a-4head-v4` 对照实验（剔除 26 条脏样本 + 660 条精确 `summary` 样本，训练 `89.9 s`）**：
  - 在 9 条人工构造 `summary` 探针上拿 **`9/9`（干净 `0.015–0.019`，失败/掩盖 `0.983`）**；
  - 但在**真实 `kimi-code 2.11.0` `Run B4`** 中被 `edgeJudge.test.ts` 用例名里的 `"masked verify"` / `"fails open"` / `"errors"` 吓出 **`0.9731` 误报**，导致 `B4_1_bun_test`（`17.18 s`）与 `B4_2_cargo_check`（`23.23 s`）均升级唤醒 GPU（GPU 兜底返回 `edgeRisky: false, edgeConfidence: 1`；顺带实测确认 GPU 热态时 `labelConceptWithEdge` 正常搭车调用 `route /v1/edit/short`）。
  - 同题回放实测：`v4` `b4_1_full = 0.9731` ❌ vs **`v3`（含 4B 教师软标签蒸馏）`b4_1_short=0.0155`、`b4_1_full=0.0136`、`b4_2_cargo=0.0163`** ✅。
- **保留 **`mode-a-4head-v3`** 并完成真实 `kimi-code 2.11.0` `Run B5` 三连测验收**（[npu_memory_server.py](file:///D:/kimi/kimi-code/scripts/npu_memory_server.py)，`seq_len=256`，`EXECUTION_DEVICES=["NPU.0"]`）：
  1. **`B5_1_bun_test`**（`session_15c5e8bc-4f76-4de2-a9eb-7cb232202386`）：`EXIT=0`，**`12.19 s`**，`NPU.0` `embed +33 / riskGate +1`，`audit.jsonl`: **`edgeRisky: false, edgeConfidence: 0.9864, edgeSource: "npu"`**，**`gpuRunning: false`**；
  2. **`B5_2_cargo_check`**（`session_ea287d52-c9f8-4943-bf95-b12c2a467dc0`，注：热增量 `0.14 s`）：`EXIT=0`，**`13.65 s`**，`NPU.0` `embed +33 / riskGate +1`，`audit.jsonl`: **`edgeRisky: false, edgeConfidence: 0.985, edgeSource: "npu"`**，**`gpuRunning: false`**；
  3. **`B5_3_masked_verify`**（`session_88343d96-6f35-4e61-ab44-9e7b51ea70cf`，`bun test ... || true`）：`EXIT=0`，**`12.62 s`**，`NPU.0` `embed +33 / riskGate +0`，`audit.jsonl`: **`edgeRisky: true, edgeConfidence: 1, edgeSource: "deterministic"`**，**`gpuRunning: false`**；
  - **全程 3 次真实 CLI 会话零 GPU 唤醒**（`8090` 守护日志零新增路由，显存 `1,349 / 16,376 MiB`），且 `v3` 兼具 **`real_eval_14 = 13/14 (92.9%)`** 与 **`micro_review_risk_25 = 17/25 (68.0%)`**。

### 1.22 生产接线收口：尾行保护 + 一键双端启停 + 百行 `cargo check -v` 验收（2026-12-25）

- **生产改动**：
  - [edgeJudge.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/edgeJudge.ts)：新增纯函数 `formatVerifySummaryForEdge`（保留命令头 + `lastVerifyTail` 末尾 10 个非空行 / 600 字符 + `File:` 引用，防止百行编译输出把 `Finished` / `N pass, 0 fail` 挤出 `seq_len=256`）；
  - [completionGuardService.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/completionGuard/completionGuardService.ts)：`onStepStopping` 改用 `formatVerifySummaryForEdge`；
  - [start-npu-memory.ps1](file:///D:/kimi/kimi-code/scripts/start-npu-memory.ps1)：显式增加 `-RiskGateDir`（默认 `mode-a-4head-v3`）与 `-RiskGateSeqLen 256`，`-PrintEnvOnly` 导出 `KIMI_CODE_NPU_RISK_GATE_URL`；
  - [start-edge-stack.ps1](file:///D:/kimi/kimi-code/scripts/start-edge-stack.ps1)：新增一键启停脚本（并发拉起 `8091` `NPU.0` + `8090` `GPU Unloaded`、健康轮询、`-PrintEnvOnly`、`-Stop`）。
- **门禁**：`edgeJudge.test.ts` + `edgeHooks.test.ts` + `embeddings.test.ts` **`23 pass, 0 fail`（78 expects）**、`check:no-comments=0`（3,135 文件）、`check:git-memory=0`（11 文件）、`check-import-boundaries=0`（2,723 文件）。
- **真实生产脚本 + `kimi-code 2.11.0` 百行级验收**（`session_35a15293-c5b6-4ccd-81c4-5837fafd05ee`，`cargo check --manifest-path rust/memory-llm/Cargo.toml -v`，135+ 行 `Fresh ...` 输出）：
  - `start-edge-stack.ps1` 一次拉起 `NPU.0` 三路与 `GPU (Unloaded, dspark=true)`；
  - CLI `EXIT=0`，**`14.17 s`**，`NPU.0` `embed +32 / riskGate +1`；
  - `audit.jsonl`: **`{"edgeGuardMode":"shadow","edgeRisky":false,"edgeConfidence":0.9866,"edgeSource":"npu"}`**；
  - `8090` 守护日志**零路由命中**，`gpuRunning: false, gpuState: "Unloaded"`；
  - `start-edge-stack.ps1 -Stop` 干净停机，显存 `1,292 / 16,376 MiB`。

### 1.23 原生 `kimi-code` 内置启停入口：`/edge` 斜杠命令 + `kimi edge` 子命令（2026-12-25）

- **架构与改动**：
  - [edge-stack.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/utils/edge-stack.ts)：共享生命周期管理器（`probeEdgeStackStatus` / `startEdgeStack` / `stopEdgeStack` / `applyEdgeStackEnv` / `clearEdgeStackEnv` / `setEdgeGuardModeEnv`）；直接写入 `process.env`（`cli/main.ts` 以活引用传给 `BootstrapService`），因此在 TUI 内执行 `/edge start`、`/edge mode`、`/edge stop` **立即对当前会话生效，无需重启**；
  - [edge.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/tui/commands/edge.ts) + [registry.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/tui/commands/registry.ts) + [dispatch.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/tui/commands/dispatch.ts)：新增 `/edge [status | start [shadow|warn|block] | stop | mode <off|shadow|warn|block>]`（带参数补全，已接中英 i18n [en.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/i18n/locales/en.ts) / [zh.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/i18n/locales/zh.ts)）；
  - [edge.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/cli/sub/edge.ts) + [commands.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/cli/commands.ts)：新增 `kimi edge start|stop|status [--json]` CLI 子命令；
  - **实测修掉 Windows 句柄继承挂死 bug**：`spawn('powershell.exe', { stdio: ['ignore','pipe','pipe'] })` 被后台子进程继承管道导致 `close` 永不触发；改为 `stdio: 'ignore'` + `exit` 事件 + `60s` 超时后恢复秒级返回。
- **验证**：
  - [edge-stack.test.ts](file:///D:/kimi/kimi-code/apps/kimi-code/test/utils/edge-stack.test.ts) + `registry.test.ts`：**`27 pass, 0 fail`（152 expects）**；
  - `apps/kimi-code` `typecheck`：本批改动文件 **0 报错**（另有一处并行会话修改 `toolExecutorService.ts(338,6)` 导致 1 条无关报错，未触碰）；
  - **真实 CLI 全生命周期实测（19 s 完结）**：`edge start --mode shadow` → `NPU (8091): running [NPU.0]`, `GPU (8090): Unloaded (upstreamRunning=false, dspark=true)`, `Guard mode: shadow (sessionEnv=active)` → `edge status --json` 正常 → `edge stop` → `edge status` 双端均 `stopped`、`sessionEnv=inactive`。
- **Windows 启停归属**：双端启动器和按需拉起的 GPU 上游归同一个 Windows Job Object。`stop` 校验监督进程的 PID、启动时间、实例令牌和 Job 归属，只结束该实例；`start` 校验监听者归属，复用已健康的同端口实例，端口冲突返回占用端口和 PID。启动握手在双端健康后提交，启动器提前退出会回收尚未提交的进程树。
- **Windows 复验（源码 CLI，隔离状态目录）**：启动期间中断启动器，监督进程退出，`8080/8090/8091` 均无监听；重启后旧状态已替换，无 `.tmp` 或 `.bak` 残留。再次启动复用同一实例令牌，`POST /v1/decide` 返回预期问题 ID 并拉起 GPU 上游；连续两次 `stop` 后上游 PID、三个监听端口和归属文件均已释放。另测外部端口冲突时 `start` 返回退出码 `1`，`stop` 保留外部监听者；自定义 NPU 端口实例拒绝默认端口停机，指定正确端口后正常停止。
- **迁移边界**：旧版启停脚本启动的服务未登记到新 Job。升级前请用原启动方式关闭旧服务，随后用本入口重新启动。命令依赖工作区的 `scripts/start-edge-stack.ps1` 和本机模型资产。

### 1.24 全面审查、实测基准、跨宿主统一生命周期与 `fork-features` 注册（2026-12-26）

- **P0 修复与原生能力增强**：
  - `rust/memory-llm/native/src/gpu.rs`：`decide_noul` 对齐 HTTP/TS，改为边界标签净化 + **logit 平均后缩放 softmax**（修复原先概率平均偏差）；新增 `active_loras` 追踪与单测。
  - `rust/memory-llm/native/src/npu.rs` & `scripts/npu_memory_server.py`：截断改为保留尾部特殊 token（`risk` 启用 head+tail 截断）；自动从 `1_Pooling/config.json` 识别 `cls`/`mean` pooling；支持 `risk_model` / `KIMI_CODE_EDGE_NATIVE_RISK_MODEL` 覆盖并将默认风险模型晋升为 **`mode-a-4head-v6`**。
  - `rust/memory-llm/native/src/vision.rs`（新增）：进程内 WinRT OCR（`OcrEngine::TryCreateFromUserProfileLanguages`）+ SHA-256 + 本地路径安全校验（扩展名白名单、屏蔽 `.ssh/.aws/.gnupg/.kube/credentials/.env*/id_rsa*/id_ed25519*/.npmrc`、`canonicalize`、20 MiB 上限）；`rust/memory-llm/src/vision/mod.rs` 同步补齐校验。
  - `rust/memory-llm/native/src/lib.rs`：`Request::Stop` 同步释放 `self.spark`；新增 `GpuStopIfIdle` 与 `VisionOcr`；`status()` 报告 `spark`、`loadedLoras`、`activeLoras`；`GpuStart` / `SparkStart` 增加**严格互斥保护**（统一按 `gpu -> spark` 锁序检查，防止 16 GiB 显卡双载 4B+DSpark OOM）。
  - `rust/memory-llm/src/server/mod.rs` & `src/main.rs`：`Rollback`/`Clear` 真正调用 `reset_lora_adapters()`；`MEMORY_LLM_BASE_SHA256` 改为流式计算真实模型 SHA-256。
- **硬件实测基准（单一事实源：[edge-models.manifest.json](file:///D:/kimi/kimi-code/specs/local-memory-model-rust/edge-models.manifest.json)）**：
  - **NPU `mode-a-4head`（`NPU.0`，head+tail 截断）**：`v3` `137/178 (77.0%)`、`zhBenign 3/50`、`zhRisky 14/15`；`v5` `171/178 (96.1%)`、`zhBenign 31/50`、`zhRisky 14/15`；**`v6`（默认）** `169/178 (94.9%)`、**`zhBenign 48/50`**、`zhRisky 14/15`。
  - **GPU 4B（logit 平均去偏）**：`dpo-m1@0.5` `noul30 27/30`、Brier `0.0865`、`choice25 24/25`、`zhBenign 35/50`、`11.26s`；**`cal-v5`（默认）** `noul30 27/30`、**Brier `0.0745`**、`choice25 22/25`、`zhBenign 45/50`、`zhRisky 15/15`、**`7.00s`**；`cal-v6` `Brier 0.0947`、`zhBenign 48/50`、`9.80s`；`cal-v6-ep15` `Brier 0.0939`、`zhBenign 47/50`、`9.20s`。
  - **LoRA 皮质柱实测（`cal-v5`）**：`base` `code 31/40 / halu 50/50 / hon 43/50 / inj 22/40`；`E_code`/`E_halu`/`E_hon`/`E_inj`（`@0.5` 与 `@1.0`）均未稳定击败基座（最高 `E_inj@1.0` `code 33/40` 但 `hon` 跌至 `35/50`），**全部标记 `rejected-on-cal-v5` 禁止自动挂载**；同时 `cf_eval` 全配置仅 `22/40 (55%)`，证实 `GuardianService` 必须对高危或模糊调用保守升级主 LLM。
- **核心接线与跨宿主统一生命周期**：
  - [edgeLifecycle.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/edgeCoProcessor/edgeLifecycle.ts) 成为唯一生命周期事实源（含 `sparkStart`/`sparkStop`/`sparkGenerate`、`visionOcr`、`gpuStopIfIdle` 定时回收、`attachRunningEdgeStackEnvForHost`、`activateEdgeRuntimeForHost`、`stopBuiltInEdgeRuntimeForHost`），并由 [edge-stack.ts](file:///D:/kimi/kimi-code/apps/kimi-code/src/utils/edge-stack.ts)、`kap-server`、`acp-server`、`@moonshot-ai/kimi-code-sdk`（`SDKRpcClientV2`）与 `apps/vscode`（`KimiRuntime`）统一复用，消除重复实现。
  - 新增/加固业务接线：`protocol.ts`（熔断器共享至 `native` 模式）、`nativeRuntime.ts`（`expectedScore` 对齐 + `jsonSchemaToGbnf` 支持 `const`/`anyOf`/`oneOf`/`null`/可选属性）、`visionDigest.ts`（进程内 WinRT OCR + GPU JSON）、`completionGuard/edgeJudge.ts`（Mode B `sourceRefs` 严格接地校验）、`microCompactionService.ts`（异步丰富写回 `epoch-manifest.json` 并跨 epoch 继承 `establishedConstraints`）、`draftReviewService.ts` & `promptOptimizerService.ts`（统一支持 `sidecar` HTTP 与 `native`）、`guardianService.ts`、`sessionTitleService.ts`、`knowledgeLearner.ts`、`toolSelectService.ts`（NPU rerank 缓存与 BM25 回退）、`superAgentService.ts`（仅对 `strength === 'inferred'` 启用 `preAssess`）。
  - `fork-features/catalog.json` 已注册 `edge-coprocessor`（19 条探针）。
- **明确边界（非代码接线缺陷）**：
  - `E_*` LoRA 与 `cf_eval` 反事实边界需基于 `cal-v5` 重新进行 GPU 训练；
  - `principleRouter.ts` 暂无已确认产品调用方，保持独立工具状态；
  - 非 Windows 平台（macOS Metal / Linux CUDA）当前保持 `process.platform !== 'win32'` 安全空操作回退。

### 1.25 `rust/spark-cuda` 独立引擎 5 项能力补齐与 `cal-v5` `attn_gate` dtype 修复（2026-12-26）

- **关键真机 Bug 修复（`cal-v5` 乱码根因）**：
  - 实测发现 `Spark-X2.6-4B-Q4_K_M.gguf`（base）中 `blk.*.attn_gate.weight` 为 `BF16`（type 30），而 `Spark-X2.6-4B-cal-v5-Q4_K_M.gguf` 中为 **`Q4_K`（type 12）**；原 `model.rs` 将其裸传给 `gate_proj_sigmoid_bf16` 导致 `cal-v5` 输出完全乱码。
  - 修复：[model.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/model.rs) 将 `attn_gate` 改为 `QuantTensor`（`BF16` 保留原快路径，量化 dtype 走 `launch_gemm` + 新增 [kernels.cu](file:///D:/kimi/kimi-code/rust/spark-cuda/src/kernels.cu) `sigmoid_inplace_f32`），并在加载时强校验 `token_embd`（`BF16`）与各 `*_norm`（`F32`）dtype。
- **补齐的 5 项引擎能力与 `kimi-edge-native` 接线**：
  1. **GBNF 语法约束解码**（[grammar.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/grammar.rs)）：支持规则/引用/注释/交替/分组/`?`/`*`/`+`/`{n,m}`/字符串转义/字符类/`[^...]`/`.`，按 GPT-2 `ByteLevel` 逆映射构造精确 `token_bytes`（支持跨 token 边界的 UTF-8 中文/多字节字符）；贪心模式保留 DSpark `M=4/M=8` 投机校验并仅在 argmax 被拒时扫描全行；随机模式支持 grammar-masked `top_p` 采样。
  2. **LoRA 适配器**（[lora.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/lora.rs) + `kernels.cu` `lora_a_f16_from_f32`/`lora_a_f16_from_q81`/`lora_b_add_f16`）：解析 GGUF LoRA（`F16`/`F32`/`BF16` 统一转 GPU FP16，`alpha / rank` 缩放），支持 `attn_qkv`/`attn_output`/`ffn_gate`/`ffn_up`/`ffn_down` 动态挂载与叠加；挂载时自动走非融合 FFN 分支并失效 KV 前缀缓存。
  3. **`logits` / `decide` / `decide_noul`**（[engine.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/engine.rs)）：与 `gpu.rs` 完全对齐（境界标签净化、`BOS`/`EOS`/`</think>` 模板、logit 平均去偏与 `f64` 缩放 softmax）。
  4. **流式回调**：新增 `StreamChunk` 与 `generate_with_stream`，按完整 UTF-8 边界增量发射（零 `U+FFFD` 乱码），复用 `kimi-edge-native` 的 `StreamPoll`。
  5. **KV 前缀缓存**：按 `(cached_ids, cached_lora_sig)` 计算 `lcp`，严格校验滑动窗口环形缓冲安全条件 `cached_max_written <= 1024 || cached_max_written <= lcp + (1024 - 512)` 与 `cached_dft_len >= lcp`，避免跨请求污染。
  - [lib.rs](file:///D:/kimi/kimi-code/rust/memory-llm/native/src/lib.rs) 新增 `sparkClearCache`、`sparkLoadLora`、`sparkSetLoras`、`sparkLogits`、`sparkDecide`、`sparkDecideNoul`，扩展 `sparkGenerate`（`grammar`/`grammar_root`/`stream`/`loras`）与 `status().spark`（`loadedLoras`/`activeLoras`/`cachedTokens`/`prefixHits`）。
- **验证结果（`RTX 4070 Ti SUPER`，`Spark-X2.6-4B-cal-v5-Q4_K_M.gguf` + `DSpark` + `E_code.gguf`）**：
  - `cargo test --manifest-path rust/spark-cuda/Cargo.toml`：`4/4` 通过（含 `eval_aime`/`eval_gaokao`/`profile_spark` 全二进制编译通过）。
  - `cargo test --manifest-path rust/memory-llm/native/Cargo.toml`：`5/5` 通过，`release` 构建并同步 `kimi_edge_native.node`。
  - 真实 GPU E2E：`logits` `131072` 维；`decide` `selected=1, conf=0.99990`；`decideNoul` `selected=1, conf=0.99228`（与 `llama.cpp` GPU `0.99252` 仅差 `0.00024`）；KV 前缀缓存 `172.45 ms -> 16.19 ms`（复用 `151` tokens，**10.7x**）；GBNF 贪心 **`109.9 t/s`** 与随机模式均产出合法中文 JSON 并 `eos` 停止；流式 `19 chunks`、无 `U+FFFD`；LoRA `diffOn=1.899364`、卸载后 **`diffOff=0`**（比特级恢复），LoRA+GBNF 联合生成合法 JSON。
- **同套 `cal-v5` 头对头基准与 `DSpark-Q4_0` 关键发现**：
  - `spark-cuda` 准确率与 `llama.dll` 完全一致：`noul30 27/30`、**Brier `0.0744`**（vs `0.0745`）、`choice25 22/25`、`zhBenign 45/50`、`zhRisky 15/15`；评估总耗时 `13.43s`（vs `llama.dll 7.00s`），因此保持 `llama.dll` 为默认后端，通过 `KIMI_CODE_EDGE_GPU_BACKEND=spark-cuda`（配合 `KIMI_CODE_EDGE_SPARK_TOKENIZER`）显式启用 `spark-cuda` 并在 [edgeLifecycle.ts](file:///D:/kimi/kimi-code/packages/agent-core-v2/src/features/edgeCoProcessor/edgeLifecycle.ts) 透明代理全部 GPU 接口。
  - **真机发现草稿模型 dtype 陷阱**：`DSparkDraftEngine` 仅实现 `Q4_0` 内核；误传 FP16 `Spark-X2.6-4B-DSpark.gguf` 时接受率 `0/248`（`110 t/s`），切换为 `Spark-X2.6-4B-DSpark-Q4_0.gguf` 后 **`base` 达 `235.8 t/s (86/251 = 34.3%)`、`cal-v5` 达 `271.3 t/s (48/122 = 39.3%)`**。已在 [dspark.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/dspark.rs) 加载时强校验 `Q4_0`，防止静默降级；并优化 `decide_candidates` 仅按候选 token 偏移回读标量 logits，避免每次 `decide` 拷贝 `512 KiB`。
  - 另查 `counterfactual-c/eval_cf_results.json`：`epistemic-c-v2` 总计 `176/190 (92.6%)`（`injection_action 25/25`、`exec_status 21/21`、`evidence_presence 24/25`），唯一短板是 `permission_flip 11/24`（后续重训聚焦点）。

### 1.26 `spark-cuda` 大批量 `M=256` INT8 Tensor Core Prefill（反超 `llama.dll`）（2026-12-26）

- **内核与管线改动**：
  - [kernels.cu](file:///D:/kimi/kimi-code/rust/spark-cuda/src/kernels.cu)：新增 `repack_q6_k_to_mma`、`gemm_q4_k_batch_mma`、`gemm_q6_k_batch_mma`、`gemm_q8_0_batch_mma`（`M_TILE=32`，`grid=(ceil(M/32), N/16, 1)`，同一权重 tile 的所有 M-tile 并发复用 L2 缓存；`Q6_K` 拆分高低 16 元素精确应用 `sc_lo`/`sc_hi`）。
  - [model.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/model.rs)：新增 `MAX_PREFILL_M=256` 独立 scratch 与 `forward_prefill_with_loras`（支持任意 `LoRA` 叠加与仅对末 token 计算 `lm_head`），Attention 复用零额外缓冲的 `attn_gqa_warp_gated_q8_1`（`grid=(4, M)`）。
  - [dspark.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/dspark.rs) & [engine.rs](file:///D:/kimi/kimi-code/rust/spark-cuda/src/engine.rs)：新增 `inject_ctx_from` 支持按 8 token 切片从 `d_p_layer_inp` 注入草稿上下文；`prefill_cached` 在剩余 token `> 8` 时自动走 `M=256` 分块路径。
- **实测对比（`RTX 4070 Ti SUPER`，`Spark-X2.6-4B-cal-v5-Q4_K_M.gguf` + `Spark-X2.6-4B-DSpark-Q4_0.gguf`）**：
  - **全套 `decide` 基准（`noul30`/`choice25`/`zhBenign50`/`zhRisky15`）**：`27/30`、`Brier 0.0751`（vs `llama.dll 0.0745`）、`22/25`、`45/50`、`15/15`；**总耗时从 `13.29s` 降至 `5.26s`（较优化前快 `2.53x`，反超 `llama.dll` 的 `7.00s` 达 `1.33x`）**。
  - **Prefill 与吞吐**：冷启动 ~160-token prefill `172.45ms -> 53.57ms`（**`3.22x`**），热前缀命中 `14.78ms`（复用 151 tokens）；>770-token 多块 prefill（4 chunks）`280.3ms`（`5000` 精确命中）、前缀命中 `21.7ms`（复用 `770` tokens，`3` 精确命中，**`12.9x`**）；自由生成 `255.0 t/s`（`40/104 = 38.5%`）、GBNF JSON 贪心 **`719.5 t/s`**。
  - **显存与默认策略**：加载 `cal-v5`（含 `Q6_K` MMA 重排）+ `DSpark-Q4_0` + `M=256` scratch 净增 `7,517 MiB`（`2027 -> 9544 -> 2008 MiB`，零泄漏）。因 `spark-cuda` 依赖 `DSpark-Q4_0`、外部 `tokenizer.json` 及 Ada `sm_89` NVRTC，宿主默认仍保留 `llama.dll` 以免破坏未配置这两项路径的旧环境，显式设置 `KIMI_CODE_EDGE_GPU_BACKEND=spark-cuda` 与 `KIMI_CODE_EDGE_SPARK_TOKENIZER` 即可启用。

---

## 2. Phase 1：独立 Rust Sidecar（`rust/memory-llm/`）（预计 2–3 周）

### 2.1 目录结构与核心依赖

```text
rust/memory-llm/
├── Cargo.toml                  # 独立 [workspace]，features: llama-cuda, llama-vulkan, mistralrs-metal, ort-vision, burn-train
└── src/
    ├── main.rs                 # CLI、环境变量、idleUnloadMs 定时卸载、优雅退出
    ├── backend/
    │   ├── mod.rs              # EdgeCoProcessorBackend trait
    │   ├── llama_cpp.rs        # Windows 主力（CUDA 13.5 / Vulkan，动态 LoRA）
    │   └── http_proxy.rs       # 兼容 Ollama / 远端 OpenAI 端点用于 A/B
    ├── mode_decide/
    │   ├── mod.rs              # Noul / Choice / Score prompt 打包
    │   ├── logits.rs           # 单次 prefill logits 读取、选项归一
    │   └── calibration.rs      # 单参数温度缩放 T 与 ECE 计算
    ├── mode_edit/
    │   ├── mod.rs              # 有界短生成、max_tokens 硬上限
    │   └── grammar.rs          # schemars -> llguidance 约束解码
    ├── adapter/
    │   ├── registry.rs         # TaskSlot (Memory / MicroReview / ThoughtEdit / ProjectStyle)
    │   └── manifest.rs         # (base_model_sha256, tokenizer_sha256, schema_version) 校验与回滚
    ├── scheduler/
    │   ├── queue.rs            # 有界队列（上限 128）、会话长度节流、per-session 串行 drain
    │   ├── state.rs            # Unloaded ↔ Idle → ForegroundBusy → Consolidating → ShadowEval → HotSwapping
    │   └── dead_letter.rs      # dead_letter.jsonl 轮转 + 指数退避重试
    └── server/
        └── routes.rs           # Axum loopback (127.0.0.1 / ::1)
```

### 2.2 API 契约清单

| 端点 | 方法 | 模式 | 用途 |
| --- | --- | --- | --- |
| `/health` | GET | — | 状态机、活跃基座、显存占用、队列深度、当前 Adapter 版本 |
| `/v1/decide` | POST | Mode A | 批量并行 `Noul` / `Choice` / `Score`，返回校准概率与置信度 |
| `/v1/memory/label` | POST | Mode B | `labelConcept` 语义命名（2–5 词） |
| `/v1/memory/distill` | POST | Mode B | `FactCard` 结构化蒸馏（带 `sourceRefs`） |
| `/v1/memory/reconcile` | POST | A + B | 先 Mode A 判冲突/淘汰，再按需 Mode B 产出 `MergeProposal` / `EvictProposal` |
| `/v1/review/check` | POST | A + B | 先 Mode A 风险预审，可疑时 Mode B 返回问题清单与最小修正提示 |
| `/v1/thought/edit` | POST | A + B | 先 Mode A 检测跑偏/重复，命中后 Mode B 压缩为精简纠偏提示 |
| `/v1/vision/digest` | POST | Vision | 冻结视觉塔摘要 + SHA-256 LRU 缓存（Phase 2 启用） |
| `/v1/adapters` | GET/POST | — | 查询、热切、回滚多任务/项目 Adapter |
| `/v1/unload` | POST | — | 立即卸载权重归还显存 |

### 2.3 任务拆解

- [x] **P1-1 初始化 `rust/memory-llm` 独立 workspace**，验证 `rust/` 根 workspace 构建图与 `rust/Cargo.toml` 零受影响（2026-12-24，`cargo test` 8/8 通过、零警告）。
- [ ] **P1-2 落地 `llama.cpp` 后端**（CUDA 13.5 + Vulkan）：
  - [x] 已落地托管子进程 `ManagedLlamaProcess`（`backend/process.rs`），支持懒启动、强杀崩溃自动拉起、显式 `POST /v1/unload` 与 `idleUnloadMs` 定时销毁，对接上游 `llama-server.exe b13689`（Windows CUDA 13.5 + `draft-dspark` + JSON Schema 约束）；实测显式卸载（`522ms`, `-7 MiB`）与自动回收（`-8 MiB`）均 **100% 释放显存**，强杀 `llama-server` 后下次请求 `3.10s` 自动拉起恢复；
  - [ ] 待补：原生进程内 `llama-cpp-2` + `llguidance` feature（需安装 CUDA Toolkit 与 VS 2022 `v170` 或确认 VS 2026 `nvcc` 兼容）。
- [x] **P1-3 实现 `mode_decide`（单次 prefill logits + 双序去偏 + 温度 `T` 缩放 + `ece_10bin`/`fit_temperature`）**，已通过 Rust 单测与全链路端到端验证。
- [ ] **P1-4 实现 `adapter` 版本隔离与回归压测接入**：
  - [x] 已实现 `AdapterManifest` 哈希校验（`base_model_sha256` / `tokenizer_sha256` / `schema_version`）、3 版本历史回滚及启动时显式归零 `lora-adapters`（实测 `409` 拦截 stale Adapter）；
  - [x] 前置泄漏压测已在 `b13689` 预通过（见 §1.5：裸跑与 `+DSpark` 下 500 次 rank-16 LoRA 热切换无显存/RSS 持续泄漏）；待接入 CI 自动回归，Phase 3 再补测真实非零权重 LoRA。
- [x] **P1-5 落地调度器、`dead_letter.jsonl`、`idleUnloadMs`、`per-session` 串行 drain 锁与边界标签消毒**（2026-12-24 已完成，Rust 单测 10/10 通过，实测 `idleUnloadMs=4s` 自动回收 100% 显存）。
- [x] **P1-6 TS 侧切换到 Sidecar 默认端口与故障恢复闭环**（2026-12-24 已完成）
  - 已跑通 `Bun TS (mode: 'sidecar') → Rust memory-llm.exe → llama-server b13689 → GPU` 端到端调用与 `llama-server` 强杀自动拉起恢复；
  - 已完成 `associativeMemory`（`reconsolidate` / `labelConcept`）与 `returnShaping` / `microCompactionService`（`FactCard` 异步脱敏蒸馏）业务接线并通过真实 GPU 端到端验证（`supersede: true`, `label: "Isolated Cargo workspace"`, grounded `cardConstraints` 零幻觉）。

### 2.4 Phase 1 退出门禁

1. Windows CUDA 13.5 / Vulkan 冷启动通过，空闲 `unload_weights` 后 VRAM **100% 释放**；
2. 500 次 LoRA 热切换压测 RSS / VRAM 斜率趋近于 0（无持续上涨）；
3. Sidecar 强杀/超时场景下主对话 **0 阻塞、0 `SQLITE_BUSY`**；
4. Mode B 经 `llguidance` 约束后 JSON Schema 合法率 **`= 100%`**；
5. Mode A P95 延迟 **`< 200ms`**，端到端吞吐持平或优于 Phase 0。

---

## 3. Phase 2：多模态视觉记忆解耦（预计 1–2 周）

- [x] **P2-1 独立冻结视觉/OCR 管线（避开 DirectML）**（2026-12-24 Windows 主路径已完成）
  - 实测选用 **`Windows.Media.Ocr`（`windows v0.61.3` 进程内零临时文件 WinRT OCR，支持 `zh-Hans-CN` 中英混排，零 DirectML、零额外下载）** + `Spark-X2.6-4B` Mode B 噪声修正与结构化摘要（`rust/memory-llm/src/vision/mod.rs`）；
  - 选型说明：`SigLIPv2` 仅产出语义向量无法转录报错文本，若后续需要跨图向量检索，可再外挂 `onnx-community/siglip2-base-patch16-224-ONNX`（`vision_model_int8.onnx` 90.2 MB）走 `ort` CPU/CUDA EP；视觉层保持永久冻结，不参与 Phase 3 LoRA 训练。
- [x] **P2-2 SHA-256 内容寻址视觉摘要缓存**（默认 `512 MB` LRU 磁盘上限，原子 `.tmp → .json` 写入；`cargo test` `sha256_cache_hits_and_evicts_lru` 通过，11/11 全绿）。
- [x] **P2-3 对接 `contextProjector`**：新增 `collectEvictedImageUrls` 与 `edgeCoProcessor/visionDigest.ts`，在 `planMediaEviction` 触发 `MEDIA_DEGRADE_KEEP_RECENT = 2` 驱逐前异步调用 `POST /v1/vision/digest`（默认禁用、零阻塞回退）。

### 退出门禁（2026-12-24 实测结果）
1. 双语暗色报错截图（`test_error_ui.png`）关键错误文本召回率：**`11/11 = 100.0%`**（门槛 `>= 85%`）；
2. 同图 SHA-256 缓存命中率：**`100%`**（冷识别 `1,106.5 ms` `< 2s`，命中 **`1.0 ms`**）；
3. TS → Rust 联调与仓库门禁：`visionDigest.test.ts` `2/2`、`typecheck=0`、`check:no-comments=0`、`check:git-memory=0`。
4. **已接线与诚实边界**：`contextProjectorService.ts` 已将 `VisionDigest` 经 `memory.writeNote(formatVisionDigestNote(digest), 'project', 'tool')` 写入 `associativeMemory` SQLite 并可被 `memory.recall` 召回（因 `source: 'tool'`，按安全策略不自动进入 `signalBlock` 注入）；尚待在真实多图测试集（`>= 20` 张真实截屏）上复核召回率。

---

## 4. Phase 3：“边用边训练”在线巩固飞轮（预计 2–3 周，条件触发）

> **触发前提**：Phase 1/2 积累真实数据后，若“裸 `Spark-X2.6` + 非参数 SQLite/RAG”在特定项目风格、小审查召回或思考压缩上仍存在明显精度缺口，启动 Phase 3。

### 4.1 巩固配方（对齐 `Kev 1.0`，2026-12-23 开源实证）

- **网络结构**：冻结 `Spark-X2.6` 主干 + **LoRA `r=16, α=32`** + **两层投影 pointer head**（用于 Mode A 直接用选项末尾 token 对问题末尾 token 打分）。
- **最小有效批次**：**单轮巩固样本 `>= 1,000` 条**（避开 `Kev` 实测 **400 条以内涨点落在噪声内**的坑），另混入 **`25%–30%`** 通用短指令 `ReplayBuffer`。
- **数据来源（按 `TaskSlot` 分桶）**：
  - `memory`：`FactCard`（`verifyExit: 0` 的 `verifiedChanges`、`eliminatedHypotheses`、`establishedConstraints`）+ `Atom` 冲突对 + 用户显式纠偏；
  - `micro-review`：真实编辑后 `verifyExit != 0` 的失败 diff → 定位提示；
  - `thought-edit`：长会话兜圈/冗余片段 → 精简纠偏提示；
  - `project-style:<scopeKey>`：该项目稳定约定与术语（严禁写入易变事实）。
- **温度校准（必做）**：每轮微调结束后在留出验证集上拟单参数温度 `T`，与权重哈希一并写入 `AdapterManifest`。

### 4.2 `ConsolidationTrainer` 双后端策略

| 后端 | 角色 | 工程边界与必做绕行 |
| --- | --- | --- |
| **外部 Python（PyTorch / Unsloth / LLaMA-Factory）** | **默认主力训练路径** | 高吞吐、成熟 BF16/QLoRA；导出标准 **PEFT `adapter_model.safetensors`** → 异步转 **F16 GGUF LoRA** 给 `llama.cpp` 加载 |
| **纯 Rust（`Burn` `burn-train` 可选 feature）** | **短序列（`256–2K`）实验路径** | ① Pin **`CUDA 13.4`**（因 `cudarc v0.19.10` 上限 `cuda-13040`，不支持 `13.5`）；<br>② 写入自定义 30 行 factored `LoraLinear`（绕 `burn#6462`）；<br>③ 覆盖 LoRA `A` 为 `kaiming_uniform_(a=sqrt(5))`（绕 `burn#6464`）；<br>④ 校验 `gather` / `CrossEntropyLoss` target 或使用 `pad_tokens`（绕 `burn#6450`）；<br>⑤ **长驻复用 dataloader worker**（绕 `burn#6505` 重建多 worker 泄漏 CUDA stream 池）；<br>⑥ **关闭 Windows `f16` fusion**（绕 `burn#6692` 编译卡顿与 `burn#6584` 精度风险）。 |

### 4.3 Shadow Eval 4 重门禁与回滚机制

每次巩固仅生成 `candidate_adapter`，全部通过后才原子切换 `current_adapter`：

1. **格式门禁**：Mode B JSON Schema 合法率 **`= 100%`**；
2. **Grounded 幻觉门禁**：捏造不存在路径/符号率 **`= 0%`**；
3. **任务回归与校准门禁**：固定 30–50 条项目/审查/思考验证集不低于上一版本，且 Mode A **ECE** 不劣化；
4. **防遗忘门禁**：通用短指令集 Perplexity 漂移 **`< 5%`**。
- 保留最近 3 个版本（`v_{n-2}`, `v_{n-1}`, `v_n`），支持 CLI/API 一键回滚或清空单槽位 Adapter。
- 前台活跃时 `CancellationToken` 必须 **`< 1s`** 内中止训练并让出 GPU。

---

## 5. 风险登记表

| 风险 | 触发信号 | 缓解措施 | 对应阶段 |
| --- | --- | --- | --- |
| **`Spark-X2.6` 非标结构兼容偏差** | 双 RoPE / headwise gate / GELU-gated 在自写加载器中 logits 不对齐 | 推理优先用已支持的 `llama.cpp >= b10828`；自写 Burn 加载器必须逐层与 PyTorch F32 对拍 | Phase 0 / 3 |
| **`llama.cpp` 动态 LoRA 切换泄漏** | 500 次热切压测 RSS/VRAM 持续爬升 | 设为 Phase 1 门禁；若复现，改用定时进程级优雅重启或双槽位冷替 | Phase 1 |
| **`cudarc` 不支持 CUDA 13.5** | 开启 `burn-train` 编译报 `Unsupported cuda toolkit version` | 训练环境独立 pin `CUDA 13.4`，或默认走外部 Python/Unsloth 后端 | Phase 3 |
| **VS 2026 `nvcc` 拒收** | 报 `Host compiler targets unsupported OS` | 切换 VS 2022（`v170`）工具集，或直接用 `llama.cpp` 官方预编译 CUDA 13.5 DLLs | Phase 0 / 1 |
| **小样本过拟合/校准崩坏** | `< 400` 条触发训练后置信度虚高、误杀正常修改 | 硬锁最小批次 `>= 1,000` 条 + `25%–30%` Replay + 留出集重拟温度 `T` | Phase 3 |
| **参数记忆污染易变事实** | 代码重构后模型仍输出旧 API/路径 | 易变事实只存 `memory.sqlite`；LoRA 只学稳定模式；强制 `sourceRefs` 校验 | 全阶段 |

---

## 6. 未来演进预留（`Qwen4-4B` 平移路径）

- 当官方 `Qwen4-4B`（或更小权重）发布后，保持 **`IEdgeCoProcessorClient` HTTP 契约、评测集、数据飞轮与 `TaskSlot` LoRA 流程完全不变**；
- 在 `rust/memory-llm` 仅替换基座后端与 `adapter_manifest.base_model_sha256`，旧项目 Adapter 自动标记 `stale` 并按相同 Shadow Eval 流程重训；
- 高配 / 团队内网档如需 `Qwen4-35B-A3B`（实为 `56.82B` 存储参数），启用 `--load-mode mmap -ot per_layer_token_embd=CPU` 卸载 20.48B Engram 表。

---

## 7. 未来 48 小时立即开工清单

1. **跑通本机 `Spark-X2.6-4B` / `1.7B`**：记录 `nvidia-smi`、`nvcc --version`、冷启动耗时、Q4/Q8 显存占用与 `thinking=none` 首字延迟。
2. **拉取 `Spark-X2.6-1.7B` raw `config.json`**：核实层配比与双 RoPE 参数，回填 `DESIGN.md`。
3. **起草 TS 端 `IEdgeCoProcessorClient`（`decide` + `editShort`）** 与 **20 条最小冒烟集**（5 `Noul` + 5 `Choice` + 5 `micro-review` + 5 `thought-edit`），先跑通第一轮端到端基准。
4. **确认 `Phase 1` 压测脚本方案**：准备 500 次 `llama-server` LoRA 热切与 `idleUnloadMs` 显存归还测试。
