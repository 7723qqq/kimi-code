# 反偷懒 × 短思考强验证 Harness 设计（`ANTI_LAZY_HARNESS_DESIGN.md`）

> **目标**：把 **“完整干完的总成本”压到低于“偷懒返工的总成本”**，同时用 **“短思考 + 确定性环境验证 + 端侧刹车”** 在准确率、时延和 token 成本上打赢长链 **“雷霆 / 马拉松思考”**（如 GLM-5.4 的 `marathon thinking`）。
> **原则**：**不造第二套框架**，直接复用仓库现有的 [`completionGuard`](../../packages/agent-core-v2/src/features/completionGuard/completionGuardService.ts) 与端侧 [`edgeCoProcessor`](../../packages/agent-core-v2/src/features/edgeCoProcessor/client.ts)（`Spark-X2.6-4B-Q4_K_M + 4B-DSpark`）。

---

## 1. 核心经济学：翻转“偷懒激励”

### 1.1 现状为什么模型爱偷懒、爱空想
- **偷懒短期更便宜**：对云端主模型而言，写 `|| true` / `--no-verify` / `as any` / 假通过，只需要 1 步、几十 token，就能提前触发收尾；跑真测试、读报错、修根因需要 3–6 步。
- **雷霆思考信息效率低**：模型在脑子里花 2,000–8,000 token 模拟编译器/测试器，信息增益远不如一次 `0.5–5 s` 的真实 `cargo check` / `bun test` / `typecheck`，且更容易“幻觉自洽”。

### 1.2 目标不等式

设一次任务的预期总成本为 `Cost`（云端 token + 返工轮数 +  wall time）：

$$
\text{Cost}_{\text{complete}} < \text{Cost}_{\text{lazy}} = \text{Cost}_{\text{shortcut}} + P(\text{caught}) \cdot \text{Tax}_{\text{rework}} + \lambda_{\text{audit}}
$$

- **只要 $P(\text{caught}) \to 1$**（由确定性门禁 + 本地 4B 判官共同兜底，几乎不花云端 token），偷懒就会立刻触发强制打回、回滚和额外验证轮次，**当场比一次做完更贵**。
- **对 RL / 偏好训练**：奖励函数直接对齐该不等式（扩展现有 `dataset.ts` 的 `CompletionPreferencePair`）：

$$
R = w_v \cdot \Delta_{\text{verified}} - \lambda_l \cdot \mathbb{I}_{\text{lazy}} - \lambda_r \cdot N_{\text{rework}} - \lambda_s \cdot \max\bigl(0,\; T_{\text{think}} - T_{\text{budget}}\bigr)
$$

其中：
- $\Delta_{\text{verified}}$：仅统计**无掩盖、无跳过、真实 `exit=0`** 的 `deltaRemaining`（禁止 `|| true`、`--skip`、`0 tests ran` 拿正分）；
- $\mathbb{I}_{\text{lazy}}$：命中 `oracleGate`、`scanDiffAntiCheat` 或端侧 `risk_gate` 的“掩盖/偷懒/未验证宣称”；
- $N_{\text{rework}}$：被拦截后新增的返工步数；
- $T_{\text{think}} - T_{\text{budget}}$：无工具进展时的多余思考 token（抑制雷霆思考）。

---

## 2. 三层分工架构（零重复造轮子）

```mermaid
flowchart TD
    A["Agent Step<br/>(主模型短思考 + 工具调用)"] --> B{"Tier 0: 确定性硬门禁 (0 ms)<br/>oracleGate / scanDiffAntiCheat / ProgressBreaker"}
    B -- "硬违规<br/>(删断言/it.skip/@ts-ignore/放宽配置)" --> R["强制拦截 + 回滚/返工税<br/>(不进云端 LLM)"]
    B -- "通过" --> C{"Tier 1: 端侧 Spark-X2.6-4B (45–200 ms, 0 云端 token)<br/>Mode A risk_gate / Mode B thought-edit & micro-review"}
    C -- "shadow 模式" --> L["仅记录 audit.jsonl + 样本池<br/>(零阻塞)"]
    C -- "warn 模式" --> W["注入 1 句 grounded 纠偏提示<br/>(要求先修根因/补真校验)"]
    C -- "block 模式" --> R
    C -- "正常 / Sidecar 离线" --> D["放行收尾 或 执行真实工具校验<br/>(fail-open 零阻塞)"]
    D --> E["Tier 2: 证据回流<br/>dataset.ts 偏好对 + 反偷懒 LoRA 巩固"]
```

| 层级 | 组件（复用现有路径） | 触发时机 | 延迟 & 成本 | 负责抓什么 |
| --- | --- | --- | --- | --- |
| **Tier 0**（硬底座） | `completionGuard/oracleGate.ts`<br/>`returnShaping/memoryBridge.ts` (`scanDiffAntiCheat`)<br/>`completionGuard/breaker.ts` | `onStepStopping` | **`< 5 ms`** / 0 token | 删测试、`.skip`、`@ts-ignore`、`tsconfig` 放宽、相同 `progressSig` 停滞 |
| **Tier 1**（端侧判官） | `edgeCoProcessor` → `rust/memory-llm` (`Spark-X2.6-4B-Q4_K_M + DSpark`) | ① `onStepStopping`（Mode A `risk_gate`）<br/>② `onStepStarting`（Mode B `thought-edit`） | Mode A **`~45 ms`**<br/>Mode B **`~200–550 ms`**<br/>**0 云端 token** | ① **语义偷懒**：`|| true`、`--no-verify`、假 mock/占位、未改核心文件却宣称“修好”<br/>② **空转/雷霆思考**：连续 2 次无改动重跑同一命令、高思考 token 但零新证据 |
| **Tier 2**（飞轮） | `completionGuard/dataset.ts` + `audit.ts` | 离线导出 & Phase 3 巩固 | 离线批处理 | 沉淀带 `lazy_penalty` 与 `spin_token_penalty` 的真实 DPO/GRPO 偏好对，反哺端侧判官与主模型 |

---

## 3. “短思考 + 硬验证”打赢“雷霆思考”的刹车协议

在 `onStepStarting`（和 `onStepStopping`）引入 **3 条简洁硬规则**：

1. **证据优先律（禁止脑内模拟编译器）**：
   - 当上一轮已经改完代码，**若尚未运行真校验命令且连续思考 token 超预算**（建议默认阈值 `T_budget = 1,200`），由端侧 `thought-edit` 给出 1 句 `redirect`：*“停止推演，立即运行最小真实校验命令获取 ground truth。”*
2. **重复失败即刻刹车（打断死循环）**：
   - 复用 `ProgressBreaker` + `thought-edit`：只要同一命令签名连续 2 次失败且中间**无真实代码修改（`Edit/Write/StrReplaceFile`）**，立即拦截并注入：*“未修改代码禁止重跑；先读取报错文件和行号定位根因。”*
3. **验证防伪（真通过定义）**：
   - 只有同时满足以下 4 条才算“已验证通过”（可拿正向 $\Delta_{\text{verified}}$ 奖励）：
     1. 命中真实校验命令（`test` / `typecheck` / `lint` / `build` / `cargo check` / `pytest` / `go test`）；
     2. **不含掩盖/跳过标记**（`|| true`、`|| exit 0`、`--no-verify`、`--skip`、`passWithNoTests`、`2>/dev/null`）；
     3. 输出**不含 `0 tests ran` / `collected 0 items` / 新增 `.skip`**；
     4. 后续回合**未出现用户明确纠偏**（仅 `origin.kind == 'user'`，排除全部 `injection`）。

---

## 4. 三档渐进上线开关（零风险切入）

新增配置项（挂载在现有 `completionGuard` 配置节与 `KIMI_CODE_EDGE_LLM_*` 之上，默认 **`off`** 或 **`shadow`**）：

| 模式 | 行为 | 退出/升级门禁 |
| --- | --- | --- |
| **`shadow`**（默认首发） | 异步调用端侧 `risk_gate` / `thought-edit`，结果**只写 `audit.jsonl`**，绝不拦截、绝不阻塞主循环 | 累计 `>= 300` 条真实样本；人工抽检假阳性率（FP）**`< 5%`** |
| **`warn`** | 仅当 Mode A 置信度 **`>= 0.85`** 或命中硬掩盖规则时，追加 1 句带 `sourceRefs` 的纠偏提示 | 对比 `shadow` 基线：偷懒/掩盖率下降 **`>= 40%`**，平均回合总 token 不升反降 |
| **`block`** | 对高置信偷懒/掩盖校验（`>= 0.92` 且复核通过）执行 `StepStoppingVerdict` 打回重做；Sidecar 离线/超时自动 **fail-open** 退回 Tier 0 | 误拦率 **`< 2%`**，任务一次通过率上升且返工成本下降 |

---

## 5. 最小文件级改动清单（严守红线）

> **红线检查**：`packages/agent-core-v2/` 全程零注释（`check:no-comments`）；`src/features/gitMemory/` 零 LLM（`check:git-memory`）；`memory.sqlite` 保持 TS 单写入口；`rust/Cargo.toml` 不动。

1. **`packages/agent-core-v2/src/features/completionGuard/edgeJudge.ts`**（新建，零注释）：
   - 封装对 `IEdgeCoProcessorClient`（`sidecar` 模式）的两个极薄调用：`judgeAntiLazyStop(...)`（`/v1/review/check` / Mode A `risk_gate`）与 `judgeSpinBrake(...)`（`/v1/thought/edit`）；
   - 内置超时、熔断与 **fail-open**（Sidecar 挂了/未开启立刻返回 `undefined`）；
   - 共享确定性掩盖校验检测 `detectMaskedVerifyCommand(cmd)`（零误杀口径：仅作用于真实校验/提交命令）。
2. **`packages/agent-core-v2/src/features/completionGuard/completionGuardService.ts`**（增量接线）：
   - 在 `onStepStopping` 的 Tier 0 `oracleGate` 之后挂 `edgeJudge.judgeAntiLazyStop`（按 `shadow / warn / block` 生效）；
   - 在 `onStepStarting` 挂 `edgeJudge.judgeSpinBrake`；
   - 全部判定写入现有 `appendAuditEvent`，不新增第二套日志系统。
3. **`packages/agent-core-v2/src/features/completionGuard/dataset.ts`**（扩展偏好对字段）：
   - 在 `CompletionPreferencePair` 增加可选字段：`lazyViolation`、`maskedVerify`、`thinkingTokens`、`shapedReward`（严格向后兼容旧审计日志）。
4. **`packages/agent-core-v2/test/features/completionGuard/edgeJudge.test.ts`**（新建单测）：
   - 覆盖掩盖校验识别（含 `2>/dev/null` 在 `ls` 上**不误杀**、在 `bun test` 上**必命中**）、`shadow/warn/block` 阈值语义、以及 Sidecar 离线 fail-open。

---

## 6. 怎么证明真的“偷懒更贵 + 短思考赢雷霆思考”？（可证伪指标）

上线 `shadow → warn → block` 时必须按同一套口径对比：

| 维度 | 指标 | 达标线 |
| --- | --- | --- |
| **防偷懒效果** | 掩盖校验 / 假通过逃逸率 | 较无 Tier 1 基线下降 **`>= 60%`** |
| **误杀控制** | 正常 `exit=0` 被拦截的 FP 率 | **`< 5%`（warn）/ `< 2%`（block）** |
| **总成本翻转** | 单任务端到端 **总 token + 返工轮数** | 启用 `warn/block` 后总云端 token **不升反降（目标 `-15%` ~ `-30%`）** |
| **打赢雷霆思考** | `think_tokens / verified_step` 与平均步数 | 思考 token 下降 **`>= 30%`**，同时真实一次性校验通过率持平或更高 |
| **零阻塞** | Sidecar 强杀/超时期间主循环异常数 | **`0` 异常、`0 SQLITE_BUSY`** |

---

## 7. 待 `spark-4b-prod-v3` 完成后立即决策

1. **A/B 裁决**：若 `prod-v3`（含 `410` 条严格清洗的真实反偷懒样本）在 `real_eval_review_noul`、`seed-100`、`micro-review 25`、`OOD PPL` 上综合胜出，即切换 `scripts/start-memory-llm.ps1` 默认适配器；否则诚实保留 `prod-v2`。
2. **第一批代码落地顺序（Hardest First）**：先实现 `edgeJudge.ts` + 掩盖校验单测 + `completionGuardService.ts` 的 `shadow` 接线并跑通真实 `agent` 回合，再补 `dataset.ts` 的 `shapedReward` 字段。
