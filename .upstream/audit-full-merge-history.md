# 上游合并全历史功能/代码丢失审计报告

- **审计日期**：2026-12-27
- **审计对象**：`D:/kimi/kimi-code`（fork：`7723qqq/kimi-code`），对照上游 `MoonshotAI/kimi-code`
- **覆盖范围**：上游仓库与本 fork 的**全部历史合并记录**（0.x → 2.11.0 的真实 git 合并、2.3.2 → 2.11.0 的台账式逐条移植、以及 `upstream-2.11.0` 之后的当前差距），不限于 2.11.0 单次合并
- **当前 HEAD**：`601d11c4ec`（2026-12-27，`fix(build): point node-sdk build at renamed account package`）
- **对照上游**：`upstream/main` = `1b73a9375b`（2026-12-25），`upstream-2.11.0` tag = `5ee2c92e37`
- **工作区状态**：159 个 M、3 个 D、82 个 `??`（2.11.0 审计的修补绝大部分在此，尚未提交）

---

## 0. 执行摘要

**结论：存在丢失，且跨越多个合并周期，并非仅 2.11.0 一次。** 按性质可分四类：

| 类别 | 数量级 | 状态 | 说明 |
|---|---|---|---|
| A. 历史真实合并中的冲突/覆盖丢失 | 至少 13 起事件 | 绝大多数已事后修复 | 有专门的恢复提交与提交说明作为直接证据（§2） |
| B. 2.11.0 单父 squash 合并的整项/部分缺失 | 6 项整项缺失 + 7 项简化/替代 + 24 个测试文件缩水 | **HEAD 仍缺失；修补仅在工作区未提交** | `.upstream/audit-2.11.0.md` 已逐项核对（§3） |
| C. 全历史台账"全绿但代码不全" | 438 行证据含缺口语言；126 行 `probe=-`；127 行 `evidence=-`；release 台账 8 行未闭合 | 长期未闭合 | 见 `.upstream/audit-lazy-closures.md` 与 `.upstream/PLAYBOOK.md`（§4） |
| D. `upstream-2.11.0` 之后未同步的上游提交 | 209 条提交 / 2657 个新增文件 | 尚未移植（落后，非合并丢失） | `upstream-drift` 0 err、0 dropped、2657 warn（§5） |

**最高优先级风险**：B 类修补已经在当前工作区完成（含 `#6494`、`#6496`、`#6505`、`#6060`、`#6429`、`#6489`、`#6454`、`#6551/#6552/#6557`、`#6042` 等），但**均未提交**。若执行 `git checkout` / `reset --hard` 或另起会话清理工作区，会直接造成二次丢失。

---

## 1. 拓扑与方法

### 1.1 仓库关系与分叉点

```
origin     https://github.com/7723qqq/kimi-code.git      (fork)
upstream   https://github.com/MoonshotAI/kimi-code.git   (上游)
```

- `git merge-base main upstream/main` = `743f140978bddaf8b6aa524765fcd578f7c22fc9`（2026-10-26，2.3.1 时代），这是 fork 与上游最后一条共享祖先，也是 `f69d34b4bc` 的第二父。
- main 第一父链共 **3140 个提交**、**201 个 merge commit**；其中 **17 个 merge 的第二父是 `upstream/main` 的祖先**（§1.2）。
- 2026-10-26 之后**没有真正的两父上游合并**：fork 改为通过 `.upstream/ledger.tsv` 逐条移植上游提交，并把 2.11.0 以单父 squash 提交 `bf3d92763a feat: merge upstream v2.11.0` 落地（父节点仅 `38be8e7f78`），因此 git 无法从父子关系验证 2.11.0 的冲突解决，只能对照 tag `upstream-2.11.0`。

### 1.2 全部 17 次真实上游合并（main 第一父链）

| 合并提交 | 日期 | 标题 | 上游父 |
|---|---|---|---|
| `ec255f5a7b` | 2026-08-19 | merge: upstream 0.37.1 (re-merge after manual application, conflicts resolved) | `1e553fc73b` |
| `55dc619ae5` | 2026-08-19 | merge: upstream main (0.37.2, 16 commits, conflicts resolved) | `2ea2ef62e4` |
| `332634a2a8` | 2026-08-26 | Merge upstream/main (69 commits) | `6595955b31` |
| `4f9284112d` | 2026-10-05 | Merge upstream/main (0.39.1) | `5efca0c311` |
| `ac8f2556e1` | 2026-10-05 | Merge upstream/main (0.40.0) | `e27ee60894` |
| `ecc90918cc` | 2026-10-05 | Merge MoonshotAI kimi-code 0.40.1 | `0d45dddc57` |
| `d0c7860a2a` | 2026-10-05 | Merge MoonshotAI kimi-code 0.41.0 | `95478e8c7b` |
| `cdbbbaef04` | 2026-10-05 | Merge MoonshotAI kimi-code 0.42.0 | `6954d2c8bf` |
| `6e4b466e0e` | 2026-10-06 | Merge MoonshotAI kimi-code 0.43.0 | `ffa94fae85` |
| `357b669194` | 2026-10-06 | Merge MoonshotAI kimi-code 0.43.1 | `75ac010bcb` |
| `d739412b98` | 2026-10-06 | Merge MoonshotAI kimi-code 2.0.0 | `1b89e4b039` |
| `35c34479e5` | 2026-10-06 | Merge MoonshotAI kimi-code 2.0.1 | `caf7d4e2fe` |
| `552755193e` | 2026-10-06 | Merge MoonshotAI kimi-code 2.0.2 | `9d07f634be` |
| `6651c41111` | 2026-10-06 | Merge MoonshotAI kimi-code 2.1.0 | `52437299ff` |
| `07ba59d0f6` | 2026-10-06 | Merge MoonshotAI kimi-code 2.1.1 | `f67e6398fb` |
| `f0579267ef` | 2026-10-06 | Merge MoonshotAI kimi-code upstream/main | `21406fb4c8` |
| `f69d34b4bc` | 2026-10-26 | merge: bring upstream/main (2.3.1..743f1409) into the fork | `743f140978` |

其他非第一父链但属于同一同步 campaigns 的关键提交：`fd2f81efd1`（2.2.0）、`419ad94c90`（2.3.1）、`99ef36ee77`（rebuild/2.3.2.1）、`ad97d7b775` / `11b0e5dc70`（2.7.0 loop runtime 重合并）、`bf3d92763a`（2.11.0 squash）。

### 1.3 审计方法

1. **合并差分**：对每个真实 merge 计算 `git diff --diff-filter=D --name-only <上游父> <merge>`，找出上游有但合并结果删除的路径；再与 `tools/review/upstream-drift-allow.txt` 交叉确认是有意偏离还是事故。
2. **修复提交取证**：检索 `git log --first-parent main` 中含 `merge dropped/lost/overwrit`、`restore ... merge`、`bad merge` 的提交并通读提交说明与 diff —— 这些提交构成了"合并确实丢过东西"的直接证据链。
3. **结构漂移检查**：`tools/review/zig-out/bin/review.exe --check=upstream-drift --json`（逻辑见 `tools/review/src/checks/upstream_drift.zig`），分别报告"曾携带后丢失"与"上游新增从未携带"。
4. **台账交叉核对**：`.upstream/ledger.tsv`（1279 行）、`.upstream/release-ledger.tsv`（112 行）的 verdict/probe/evidence 与上游提交集合做集合差分和关键字筛查。
5. **同路径符号/内容核对**：对 2.11.0 范围的 250 条上游提交逐 PR 做全仓 `git grep`、文件大小/测试用例数对比，并核对 fork 特性探针 `bun scripts/fork-features.mjs verify`（68 features / 372 probes pass）。
6. **HEAD 与工作区双态验证**：所有结论均区分"已提交 HEAD"与"当前未提交工作区"。

---

## 2. A 类：历史真实合并中已发生并已修复的丢失

### 2.1 0.40.0 合并（`ac8f2556e1`）——测试 glob 丢失导致 9 个测试静默不执行

- **丢失内容**：`apps/kimi-inspect/vitest.config.ts` 的 `include` 被冲突解决保留为 fork 的窄模式，上游新增的 `src/**/*.test.{ts,tsx}` glob 被丢弃。9 个共置在 `src/` 下的测试文件因此不再被 `vitest run` 收集，项目只报告单个通过文件。
- **修复提交**：`6cf89b2008 fix(kimi-inspect): restore the src test glob lost in the 0.40.0 merge`。
- **验证依据**：`git show 6cf89b2008` 提交说明与 `+3/-1` diff。

### 2.2 0.42.0 合并（`cdbbbaef04`）——hook 结果回放窗口与 vis 渲染器缺失

- **丢失内容**：
  - `preserveBundleHookResults` 与 `bundledSkillsFromOrigin` 未进入合并后的 TUI，`renderRecords` 退回普通 `limitReplayRecordsByTurn`；上游引入它们是为了让"紧邻最早保留 skill bundle 之前记录的 hook 结果"在回放 turn 上限内存活。
  - `micro_compaction.clamp`（fork 引擎真实发出的 durable 记录，见 `agent-core-v2/src/agent/microCompaction/microCompactionOps.ts`）在 vis server 的 `AgentRecord` union 与 web renderer 注册表中均缺失。
- **修复提交**：`514594e510 fix: close the two known gaps left by the 0.42.0 merge`（6 文件 +90/-4）。
- **验证依据**：`git show 514594e510`。

### 2.3 0.43.x / 2.0.x 合并（`6e4b466e0e`–`35c34479e5`）——`wait_for` flag 守卫丢失

- **丢失内容**：`d2ff3c7cf1` 明确指出 2.0.1 验证暴露出前序四次合并丢弃了上游行为：
  - `packages/agent-core-v2/src/agent/tools/task/task-wait/taskWaitTool.ts` 丢了 `IFlagService` 注入、`execute()` 里的 `wait_for` flag 守卫与注册 `when` 子句，却保留了 import；
  - `apps/kimi-code/src/tui/utils/message-replay.ts` 的 `BackgroundTaskNotificationOrigin` 未识别 SDK 的 `background_task` origin；
  - `packages/agent-core-v2/src/os/backends/memory/inMemoryStorageService.ts` 残留上游已删除的 lifecycle/event import；
  - `antigravity.ts` 的 `#human/*` 说明符不被 oxlint type-aware 解析。
- **修复提交**：`d2ff3c7cf1 fix: restore upstream behaviour the 0.43.x/2.0.x merges dropped and clear the lint gate`。
- **验证依据**：`git show d2ff3c7cf1`；当时验证 root typecheck clean、全量 17752 passed / 0 failed、lint 0 errors。

### 2.4 2.3.2 合并（`f69d34b4bc`）——最后一次真实合并，丢 fork 领域事件与 3 个测试

- **丢失内容**：
  - `packages/agent-core-v2/src/features/todo/todoOps.ts` 被解析为上游 blob，尽管上游自 merge base 以来**从未改过该文件**；导致 `TodoUpdated` 事件以及约 50 个依赖它的 fork 文件丢失，另丢 `app/kosongConfig/configSection.ts` 的 `[modelOverrides]` 段。
  - 三个 fork 独有测试被合并解析为删除（上游与 merge base 均不存在）：`packages/agent-core-v2/test/app/kosongConfig/modelOverridesSection.test.ts`、`packages/agent-core-v2/test/features/todo/todoUpdatedEvent.test.ts`、`packages/node-sdk/test/todo-updated-event.test.ts`。
- **修复提交**：`19f7858116`（恢复事件、事件 union、SDK re-export、穷举测试、todoService 发布路径、configSection）、`7829ecf2d8`（恢复 3 个测试，+181 行）。
- **文件级核对**：该合并相对上游父删 61 个文件，其中 39 个在 `upstream/main` 仍存在，但逐一核对后**全部**已在 `tools/review/upstream-drift-allow.txt` 中登记为有意偏离（pnpm→Bun、media tools 折叠进 Read、vitest→bun:test、SEA 脚本退役、task-output-viewer 等）。因此**当前没有未被 allowlist 覆盖的误删文件**。
- **验证依据**：`git diff --diff-filter=D --name-only f69d34b4bc^2 f69d34b4bc`；`git show 19f7858116` / `7829ecf2d8`。

### 2.5 2.7 重合并期（2026-11-22）——最大规模误删与误改

- **丢失内容**：
  - `b2e6116c86` 恢复 **125 个 fork-only 文件**及 8 个 `human/` 模块 + 6 个 `human/llm/` 模块（215 文件、+11476/-127）：整棵 `human/` 树、`packages/transcript`、`plugins/official`、fork 文档与 changesets。根因是原先的"无误删检查"错误地拿上游 2.7.0 当基线，把"上游从来没有"误判为"上游删了"。
  - `1922e40dcb`：`8425db2284` 把 goal judge 判定器与 Memory/Workflow 一起接进 DI，`877a927608`（"reconcile fork feature line onto upstream's refactored architecture"）丢了全部三处 import，`aa4f3b68a5` 随后把整个目录当死代码删除，导致目标完成判定静默失效且无测试报错。恢复 6 文件 +430 行，并在 `tools/review` 增加 `goal-judge-wiring` 检查与 `goalJudgeWiring.test.ts` 钉住接线。
  - `99d338a47c`：脚本曾把 127 个文件的 import 全量改写为 `@moonshot-ai/core/llm/message`，其中 55 个必须用 `#human/llm/message`、51 个用其他 message 模块，仅 19 个是上游新增文件；恢复后 agent-core-v2 类型错误从 1058 降到 718，并把 `profileOps.ts`/`profile.ts` 改为合并而非替换。
  - `c5f7ce63fe`：恢复丢失的 session context inspect 能力（28 文件 +1409/-59）。
- **验证依据**：`git show b2e6116c86 1922e40dcb 99d338a47c c5f7ce63fe`；`.upstream/PLAYBOOK.md:117`。

### 2.6 0.37–0.39 早期合并与其他恢复

| 恢复提交 | 原始事件 / 丢失内容 |
|---|---|
| `10b8f364a8` | `30e56f795` 的 revert 误删 10 个 agent-core-v2 源文件（`profile-shared.ts`、`system.md`、`hostEnvironmentService.ts`、`localRuntime.ts` 等，+2702 行），造成 checkout 无法构建 |
| `7dc520554b` | 合并丢 i18n 中英字符串与 `booleanQueryParam` import（6 文件） |
| `88e8605e2a` | 合并丢 `packages/agent-core/src/config/schema.ts` env 字段及 MCP client 改进 |
| `dd6644d838` | 上游合并覆盖 Astron Coding Plan 改动（59 文件 +932/-389） |
| `55684a3097` | 2.2.0 后恢复 engine imports 并去掉重复 nudge 块 |
| `3909781751` | 2.1.1 后 engine/CLI/CI 预合并修复 |

### 2.7 2.10 backfill 合并（2026-12-18）——旧文件覆盖新文件

- **丢失内容**：`360eda4edf` 标题即 `fix: restore errors.ts and loopService.ts from main (revert bad merge overwrites)`（`loopService.ts` 1059 行变更、`errors.ts` 31 行）；`30492dc4ed` 恢复 backfill 合并中被旧版覆盖的 `sqliteQueryStore.ts`、`sessionIndex.test.ts`、`routes/sessions.ts`、`protocol/rest-session.ts`、`goalService.ts`、`towerService.ts` 等（12 文件 +1510/-459），并补 tools-disabled 遥测。
- **验证依据**：`git show 360eda4edf 30492dc4ed`。

---

## 3. B 类：2.11.0 合并的缺失（HEAD 仍存在）

2.11.0 范围：`97bc59ba9c`（2.10.2 tag）→ `5ee2c92e37`（2.11.0 tag），250 条非 merge 提交。详细逐项审计见 `.upstream/audit-2.11.0.md`。台账中 250 条全部有行：`ported` 235、`not-applicable` 15、`partial/pending` 为 0 —— **但其中 81 条 `probe=-` 且 `evidence=-`，22 条 evidence 自述 deferred / pending final / not carried**。

### 3.1 整项缺失（HEAD `601d11c4ec` 层面）

| PR / 上游提交 | 缺失能力 | fork HEAD 现状 | 分类 |
|---|---|---|---|
| `#6494` `d2893c0e79` | `KIMI_CODE_TOOLS_DISABLED` 环境变量禁用工具 | `agent/toolPolicy/configSection.ts` 仅 16 行，只有 `z.object({enabled, disabled})` + `registerConfigSection`；全仓仅 `CHANGELOG.md` 命中变量；manifest 与 en/zh 文档均无 | 整项缺失 |
| `#6496` `ecf52048f3` | `stream=false` 非流式请求 / `KIMI_CODE_MODEL_STREAM` | 两处 `ModelOverrides`（`features/providerCatalog/catalog/model/model.types.ts:3`、`llm-adapter/model/model.types.ts:4`）无 `stream`；`envOverlay.ts:211` 无 stream 解析；全仓无 `KIMI_CODE_MODEL_STREAM`；核心 LLM 层已有 `protocol.stream !== false`，缺配置入口 | 整项缺失 |
| `#6505` `818f7007be` | 按 provider 视频总时长上限（500s）省略旧视频 | `provider-definition.ts` 无 `maxVideoDurationSeconds`/`KIMI_MAX_VIDEO_DURATION_SECONDS`；`mediaResolverService.ts:161` 的 `MediaBudgetEntry` 仅 `bytes`，`applyMediaBudget`（:447）只按字节；超长视频每轮被 provider 拒绝的线上故障修复未落地 | 整项缺失（线上故障） |
| `#6060` `dba7ce9f40` 及 `#5522/#6536/#6542/#6590` | auto review 客户端/配置/展示面 | 引擎侧 `features/autoReview/{sessionReviewService,cloudConfig,autoReviewEvents,review,reviewService}.ts` 存在且与上游基本一致（甚至多 `edge_necessary` reviewer）；但 `node-sdk/config/{schema,toml}.ts` 无 `AutoReviewConfig`/`[auto_review]`、`app-core/{api/types,mappers,client/toolCalls}.ts` 无 `ApprovalReviewDetail`/`approval_detail`/`buildApprovalBlockBody`、`tui/reverse-rpc/types.ts:15-110` 无 `ReviewDisplayBlock`、approval-panel 无 `reviewDetail`、`tui/commands/config.ts` 无回退提示、desktop `SettingsDialog.vue` 无专属开关与 `settings.lab.autoReview*` 文案、vis wire 投影无展示 | 有引擎无界面；`#6590` 被台账误裁 `not-applicable`，理由"fork 无 autoReview"与事实相反 |
| `#6429` `d6ed9d126f` | 代码块滚动条绑定可见代码视口 | `app-markdown/src/lib/codeScrollbars.ts` 13,266B vs 上游 13,625B，无 `resolveCodeBlockViewport`；视口解析仅 `shadow?.querySelector('code[data-code]') ?? container.querySelector('pre')`，无 `code-pre-fallback` 回退与滚动位置迁移，零尺寸不隐藏，attributeFilter 缺 `data-markstream-enhancement-state`/`data-markstream-host-hidden` | 旧实现保留 |
| `#6489` `b337b00811` | 移动端禁止进入会话管理页 | `app-client/src/client/sessionRoute.ts:238-240` 直接 `openMainView('sessionAdmin')`；全仓无 `canOpenSessionAdmin`；其余 67 个移动端改动文件均在 | 权限/入口守卫缺失 |
| `#6042`（审计 §8.1 补录） | daemon 队列帧与 PUT 准入 ack 守护层 | `app-core/src/api/daemon/{wire,ws,client,mappers}.ts` 缺 `WireQueuedInput`/`WireQueueFrame`、队列帧订阅路由、`PUT /sessions/{id}/prompts/{promptId}`、`abortQueuedPrompt`/`moveQueuedPrompt`/`continueSession` | 整层缺失 |

### 3.2 简化 / 部分实现 / 替代实现（HEAD 层面）

| PR | 差异要点 |
|---|---|
| `#6551` `abd7b0828a` | `useOptimisticPrompts.ts` 3,570B vs 上游 5,163B：缺 `pendingTranscriptOptimisticMessages`、`isUnlaunchedAcceptedSteer`、`pendingCompactionBySession` 与服务队列排除逻辑；台账自述 "remain deferred" |
| `#6552` `6511962905` | `useSessionActivity.ts:14,55-58` 的 `working` 缺 `continuePending`（`isContinueTurnStarting`）与 `isMainCompactingOrStarting`；台账自述 "continuePending remains deferred" |
| `#6557` `27958bc974` | `useModelSwitching.ts:141-185` 的 compact 分支去掉忙碌拦截（`commands.compactQueue.busy`）与 `holdPromptQueue`/`releaseQueueHold`/`resumeQueueIfIdle` |
| `#6454` `34f7a9fd26` | `coreLoopEvent.ts` 无 `isTurnStartingBlocked`/`turnStartingBlockedError`/`openTurnFromEnvelope`，`turnOutcomeResult` 对 blocked 统一返回 `INTERNAL`；`prompt/errors.ts` 仅 6 码无 `PROMPT_BLOCKED: 'prompt.blocked'`；TUI 无 `PROMPT_HOOK_BLOCKED_TURN_STOPPED_NOTICE`；另缺 `standaloneTurnError`/`LoopStepTool`/`ActiveTurnPrompts`/`getGoalReminderSnapshot` |
| `#6455` `716027a41e` | `loop.ts:404-405` 仍声明 `waitPrompt`，仍被 `loopService.ts`（6 处）、`promptChannel.ts`、`gatewayService.ts`、`goalService.ts`、`skillService.ts`、`specRunService.ts`、`runAgentTurn.ts`、`kap-server/routes/prompts.ts:1042,1045` 调用；POST 阻塞至 `launched-or-completed` 而非上游"准入即返回 ack"；缺 `PromptSubmissionControl`/`PromptSubmissionAck`/`SkillSubmitOptions`/`UNTRACKED_*` |
| `#6556` `6d87c1813d` | 仍为 `usePromptPipeline(rawState, deps)`（46,364B），无 `createPromptPipeline(deps)`/`sendTowerPrompt`/`queueHeld`/`queuedOnServer`/`commitArmedPlanMode`；`prompt-pipeline.test.ts` 仅 28 行 1 例（上游 62,773B / 63 例） |
| `#6563` | 保留旧版 `businessSystemPrompt.ts`（2,951B，`startupReady`/`fetchBusinessSystemPrompt`），无上游 `KimiCodeClientConfigService` 共享生命周期与 `businessSystemPromptConfigSchema` |

### 3.3 测试覆盖缩水（HEAD 层面）

`packages/agent-core-v2/test/agent/toolExecutor/nativeTool.test.ts` 在 HEAD 仅 1 行 `export {};`（上游 `upstream-2.11.0` 为 14,487B），上游 native core tool 集成用例全丢。另有 24 个同路径测试文件用例数降至上游 60% 以下，代表：`prompt-pipeline.test.ts` 63→1、`programMcpSets.test.ts` 17→1、`repeated-tool-calls.test.ts` 18→2、`wireContract.test.ts` 13→3、`transcript-container.test.ts` 79→19、`kap-server/test/services/conversation.test.ts` 66→18、`llmRequester.test.ts` 16→5、`auth-flow.test.ts` 30→10、`plugins.test.ts` 38→13、`fixtures.test.ts` 112→40、`gitService.test.ts` 64→29、`conversation.test.ts`（app-core）80→43、`kimi-tui-startup.test.ts` 191→99 等。部分源于 bun:test 组织差异，但同路径用例数下降需区分"有替代测试"与"无覆盖"。

### 3.4 2.11.0 合并前即存在的既有偏离（不计入本次合并丢失）

- `features/compaction/fullCompaction.ts` 缺 `PendingManualCompaction`/`SubmitManualCompactionInput`/`SubmitManualCompactionAck`、`pendingManual`/`submitManual()`/`settled()`/`cancel(promptId?)`（上游 2.10.2 已有，在 `38be8e7f78` 即存在）。
- 提示词文本落后于上游 2.11.0：`goal-active-reminder.md` 1,091B vs 3,060B、`compaction-instruction.md` 2,841B vs 4,622B、`context-recovery-footer.md` 1,000B vs 2,002B、`delivering-work.md` 1,319B vs 2,491B（属提示词治理，应单独评审）。
- `EFFORT_SWITCH_CONFIG_NAME` / `parseEffortDescriptions` / `confirmThenPerformEffortSwitch` / `ensureEffortSwitchConfig` / `matchedEffortSwitchRule`（2.10.2 已存在，fork 一直缺）。
- `features/auth/oauthProtocol.ts` 缺 `OAuthManagedWorkspacesError` / `OAuthProviderRefreshChange` / `OAuthProviderRefreshFailure`。

### 3.5 §8 修补状态：已在工作区，**未提交**

`.upstream/audit-2.11.0.md` §8 / §8.1 / §8.2 记录的三轮修补覆盖：

- **§8**：`#6494`、`#6496`、`#6505`、`#6429`、`#6489`、`#6454`、`#6551/#6552`、`#6557`、auto review 客户端/配置面（node-sdk/app-core/kap/TUI/desktop/app-i18n/vis/vscode/print）、`#6455` 现代 PUT 准入 ack。
- **§8.1**：`#6042` daemon 守护层、`createPromptPipeline(deps)` 现代模式 + 108 例上游 pipeline 测试、`Composer.vue` 选择器修复。
- **§8.2**：production composable 切到 `createPromptPipeline`（带现代/legacy API 能力判定）、`PromptSubmissionAck`/`SkillSubmitOptions`/`PromptSubmissionControl`/`UNTRACKED_SUBMISSION`、`completionGuard/tracker.ts` 删除命令识别修复 + 2 例测试。

**双态验证**（`git show HEAD:<path>` vs 工作区文件）：

| 符号 | HEAD | 工作区 |
|---|---|---|
| `KIMI_CODE_TOOLS_DISABLED` @ `agent/toolPolicy/configSection.ts` | 0 | ✅ |
| `KIMI_CODE_MODEL_STREAM` @ `features/providerCatalog/config/envOverlay.ts` | 0 | ✅ |
| `maxVideoDurationSeconds` @ `features/providerCatalog/catalog/provider/provider-definition.ts` | 0 | ✅ |
| `resolveCodeBlockViewport` @ `app-markdown/src/lib/codeScrollbars.ts` | 0 | ✅ |
| `canOpenSessionAdmin` @ `app-client/src/client/sessionRoute.ts` | 0 | ✅ |
| `PROMPT_BLOCKED` @ `agent/prompt/errors.ts` | 0 | ✅ |
| `AutoReviewConfigSchema` @ `node-sdk/src/config/schema.ts` | 0 | ✅ |
| `ReviewDisplayBlock` @ `apps/kimi-code/src/tui/reverse-rpc/types.ts` | 0 | ✅ |
| `WireQueuedInput` @ `app-core/src/api/daemon/wire.ts` | 0 | ✅ |
| `createPromptPipeline` @ `app-client/src/client/usePromptPipeline.ts` | 0 | ✅ |
| `nativeTool.test.ts` | `export {};` | 5 例 / 14,571B |
| `waitPrompt` @ `agent/loop/loop.ts` | 仍存在 | 仍存在（残余） |

审计 §8.2 记录的**仍未完成残余**：① 引擎级 `waitPrompt` 全量退役（fork 既有 goal/skill/spec/subagent/gateway/acp/print 测试直接 spy/驱动 `loop.waitPrompt`）；② 其余缩水测试未逐一对齐（部分依赖 fork 缺失的协议导出或不同 HTTP 字段契约，如 MCP 管理 camelCase vs 上游 snake_case）。

---

## 4. C 类：全历史台账"全绿但缺口"的长期项

### 4.1 台账统计

| 台账 | 行数 | ported | not-applicable | equivalent | blocked | pending | in_progress |
|---|---|---|---|---|---|---|---|
| `.upstream/ledger.tsv` | 1279 | 908 | 254 | 117 | 0 | 0 | 0 |
| `.upstream/release-ledger.tsv` | 112 | 54 | 26 | 24 | 4 | 2 | 2 |

覆盖度：`743f140978..upstream-2.11.0` 的 **1251/1251** 条非 merge 上游提交全部有行（另 28 行为 release-only）。但质量指标为：**126 行 `probe=-`、127 行 `evidence=-`、438 行 evidence 含 `never carried / not carried / deferred / blocked / approval link unavailable / awaiting / pending final` 等缺口语言**（已剔除 `never carried: 0` 这类零计数审计套话仍有 397 行，其中 179 行为产品类标题）。`.upstream/audit-lazy-closures.md`（2026-12-18）曾系统性披露"偷懒式关闭"：当时 74 行 blocked 全部挂同一条无法取得的审批链接、243 行 not-applicable 中 133 行仅用批次名做审批人、115 行 equivalent 中 52 行带缺口文字、release 台账 54 行非 ported。

### 4.2 release-ledger 8 行未闭合

| verdict | PR / 提交 | 标题 | 已知缺口 |
|---|---|---|---|
| blocked | `#4876` `d532f4f9ad` | feedback 文件披露、附 `request_id`、去掉纯文本 | 预览 UI 半已落地；9 个上游引擎文件（feedback.ts / codebase scanner / feedbackService / sessionExport.ts / zip.ts）与 `requestId` 未搬，受 #4751 ChoicePicker 拆分与 turnProjection 分层阻塞 |
| blocked | `#5166` `f0ea8ac1c0` | TUI 排队延迟到 loop drain | 缺上游 `loopOps.ts` turn-drain API 与 streaming-ui/kimi-tui 的延迟逻辑，23 文件重构 |
| blocked | `#5516` `0a9c794c0d` | 仅卸载先前声明的动态工具 | 主线 `#5438` 的 release 孪生行；探针已修好，但改判定需 maintainer 审批链接 |
| blocked | `#4971` `a29c2d0379` | 内联 deferred tools 不动态加载 | 同上，等价closure变更需审批链接 |
| in_progress | `#6415` `8480a91027` | managed telemetry `business_id` | 引擎侧已移植；桌面端改动待收 |
| in_progress | `#6696` `cbf8edfd13` | live compaction card 槽高对齐 | 已在 fork `ChatPane.vue` 落地，但上游 `LiveCompactionRow.vue` fork 不携带 |
| pending | `32390c2aca` | 2.10.1/2.10.2 changesets patch | "not yet audited: release-line-only commit" |
| pending | `#6418` `a0315bcad0` | ci: release packages | "not yet audited: release-line-only commit" |

### 4.3 跨版本代表性高影响缺口（含已修复与仍偏离）

| PR | 范围/数量 | 性质与现状 |
|---|---|---|
| `#5236` `1761319628` | 5/35 文件 never carried | fork 保留 `loop-actor/state` 架构，不搬 `packages/core/src/loop/turn/*`；台账 `ported` 带 `approval link unavailable` |
| `#5541` `c9ab894720` | 238/258 文件 | 缺 autoReview/sessionReview、session/tokenCounting/tokens、wire/message 等 20 文件；autoReview 引擎后已补，客户端面仍缺（见 §3.1） |
| `#5350` `2b39339769` | 9 个 `browser-*` 模块 | fork 保留 browser-mcp 架构（17 文件已搬）；`PLAYBOOK.md:137` 记 partial/有意偏离 |
| `#5387` `1f5ed30558` | 打包脚本/运行时/许可证 | fork 保留 `shellPayload.ts` + `kimi shells provision`；用户侧缺口：桌面端不自动 provision、无离线内置 bash |
| `#5557` `1c9310de1f` | 图标注册表位置 | 留在 `packages/app-client`（111 SVG，含上游新增图标），未下移到 `app-ui` |
| `#6213` `23c7d20173` | 早期 26/247 路径 | 后期已补多数 feature composition 模块，台账 `ported` |
| `#6270` `fa8797a2fe` | 早期 15/87 路径 | 后期已补 KAP 契约/DTO 统一文件，台账 `ported` |
| `#5774` `b3747d026d` | @ 菜单引用会话 | 曾因缺 `MentionItem.session` 阻塞，#5091 完成后已移植（`@` sessions 分组、composer session pills） |
| `#5672/#5673/#5674/#5675` | 2.10 核心事件线 | 已按 fork 形态逐条补齐（coreLoopEvent、envelope stamp、dangling tool pruning 等） |
| `#4876` | 反馈 request_id | 仍 blocked（见 §4.2） |

完整的 40+ 条"已知差异与有意偏离"及每条的 fork 适配方式见 `.upstream/PLAYBOOK.md:77-162`，包括：2.7 in-turn steer、`add-dir` 双写、`wait_for` `ga` 语义、`KIMI_CODE_EXPERIMENTAL_FLAG` enables all、`notify_user` legacy key 双桶迁移、ACP terminal `TRUNCATION_NOTICE`、goal judge 唯一注册路径、flag `stages` 转换等。**这些属于登记的架构偏离，不应直接等同于合并事故，但会影响与上游的行为等同性。**

### 4.4 既有审计文档

- `.upstream/audit-2.10.0.md`（2026-12-12）：2.9.1→2.10.0 增量 246 条（234 主台账 + 12 release-only）；当时主台账 tag 增量 pending 143、partial 10；列出 84 个带源码变更的产品 pending（如 #6006 378 文件、#5984 221 文件、#5722 96 文件、#5955 91 文件）与 5 个真缺陷探针（#5638/#6208/#4890/#5404/#6131）。
- `.upstream/audit-lazy-closures.md`（2026-12-18）：1134 行主台账 + 94 行 release 台账的偷懒式关闭逐项清单（P0–P7）。
- `.upstream/audit-2.11.0.md`（2026-12-27，本工作区未跟踪文件）：2.11.0 的逐项审计与三轮修补记录。

---

## 5. D 类：当前上游领先部分（非合并丢失）

`upstream-2.11.0..upstream/main` 共 **209 条提交，`.upstream/ledger.tsv` 0 行**。结构检查结果：

```
tools/review/zig-out/bin/review.exe --check=upstream-drift --json
→ 2657 findings: 2657 warn / 0 err / 0 "dropped"
```

- **0 err**：merge-base `743f140978` 以来 fork 曾携带又丢失的文件为 0（C/A 类事故均已修复或被 allowlist 覆盖）。
- **0 dropped**：没有任何"移植后又删除"的上游文件。
- **2657 warn**：全部是上游在 2026-12-22～25（2.11.0 tag 之后合入 `upstream/main`）新增、fork 从未携带的文件。按引入提交分布 TOP：

| 上游提交 | 新增文件数 | 内容 |
|---|---|---|
| `a27b18226e` #6801 | 1703 | `refactor(desktop): flatten app-* packages into desktop renderer layers` |
| `dd120e7a97` #6730 | 101 | `feat(skills): add kc-mode engineering skills adapted from pstack` |
| `476399ea38` #6818 | 83 | `test(e2e): operate the terminal, windows and ACP editor the way users do` |
| `024c2ecae8` #6969 | 66 | `test(desktop): cover desktop and web UI code that no unit test ran` |
| `3716b53963` #7054 | 57 | `refactor(harness): move the KAP protocol schemas into the engine` |
| `b288b64af7` #6797 | 48 | `test(e2e): refuse bad provider requests and cover Anthropic and Google flows` |
| `f0b4761e99` #6728 | 41 | `feat(tui): migrate composer, input panels, and status chrome to native DOM controls` |
| `c7dab137b5` #6594 | 34 | `fix(app): keep the Changes panel live and refresh it in place` |
| `fba95435ca` #6532 | 32 | `feat(plugins): add sandboxed UI plugin extensions under experimental ui_plugins flag` |
| `4cf2973c00` #6692 | 22 | `refactor(desktop): move engine-side host code out of the Electron main folder` |
| `2a856a0d41` #7059 | 22 | `refactor(desktop): lay the groundwork for the settings 07c redesign` |
| `cf1271a73c` #6613 | 20 | `fix(desktop): centralize WebContentsView stacking and browser page residency` |

其中值得关注的**产品功能**（非纯重构/测试）：`#6532` 沙箱 UI 插件扩展、`#6908` 协作式会话接管与只读会话 UX、`#6377/#6379` 只读 Changes 面板、`#6703/#6709/#6711/#6715` 独立/utility 进程引擎、`#6958` provider 凭据/别名集中化、`#7008` 隐藏文件与链接的 deny 规则、`#7060` 自定义 marketplace tab 与平滑升级、`#7087` 模型替换顺序修复。

这些属于**尚未同步**而非"合并时丢失"，但意味着 fork 当前与 `upstream/main` 仍有明显功能代差。

---

## 6. 验证依据（可复现命令）

```bash
# 1. 仓库关系与分叉点
git remote -v
git merge-base main upstream/main                 # 743f140978bddaf8b6aa524765fcd578f7c22fc9

# 2. 全部真实上游合并（17 条）
git log --first-parent --merges --format='%H %ad %s' --date=short main
git diff --diff-filter=D --name-only f69d34b4bc^2 f69d34b4bc

# 3. 2.11.0 单父 squash 与范围
git show --no-patch --format='%P' bf3d92763a       # 只有 38be8e7f78
git log --no-merges 97bc59ba9c..5ee2c92e37        # 250 条

# 4. 合并丢失修复证据链
git show 6cf89b2008 514594e510 d2ff3c7cf1 19f7858116 7829ecf2d8 \
        b2e6116c86 1922e40dcb 99d338a47c c5f7ce63fe \
        10b8f364a8 7dc520554b 88e8605e2a dd6644d838 \
        360eda4edf 30492dc4ed

# 5. 结构漂移检查（2657 warn / 0 err / 0 dropped）
tools/review/zig-out/bin/review.exe --check=upstream-drift --json

# 6. 台账覆盖与缺口筛查
python - <<'PY'
import csv, subprocess
rows = list(csv.DictReader(open('.upstream/ledger.tsv', encoding='utf-8'), delimiter='\t'))
print(len(rows), sum(r['probe'] == '-' for r in rows), sum(r['evidence'] == '-' for r in rows))
PY
git rev-list --no-merges --count 743f140978..upstream-2.11.0   # 1251
git rev-list --no-merges --count upstream-2.11.0..upstream/main # 209

# 7. HEAD vs 工作区双态验证
git show HEAD:packages/agent-core-v2/test/agent/toolExecutor/nativeTool.test.ts  # "export {};"
git grep -n 'KIMI_CODE_TOOLS_DISABLED' HEAD -- packages/agent-core-v2/src/agent/toolPolicy/configSection.ts
grep -c 'KIMI_CODE_TOOLS_DISABLED' packages/agent-core-v2/src/agent/toolPolicy/configSection.ts

# 8. fork 特性探针
bun scripts/fork-features.mjs verify              # 68 features / 372 probes pass
```

---

## 7. 处置建议（按依赖与风险排序）

1. **立即提交当前工作区的 2.11.0 修补**（159 M / 3 D / 82 `??`），否则 HEAD 与工作区持续分裂，§3.1 的整项缺失随时可能因工作区清理而"二次丢失"。提交前按 `AGENTS.md` 清理 `.tmp/` 等临时产物并显式 stage。
2. **明确 2.11.0 残余**：引擎级 `waitPrompt` 退役需要与 goal/skill/spec/subagent/gateway/acp/print 不可变测试契约同批改造；测试覆盖还原需区分 fork 协议导出的真实缺口与 bun:test 组织差异，优先恢复 `nativeTool.test.ts` 已完成的 5 例之外的 24 个缩水文件中的真实行为断言。
3. **台账纠偏**：把 `#6590` 从 `not-applicable` 改为 `ported`/`partial`；为 126 条空 probe / 127 条空 evidence 补可执行探针；将 release-ledger 8 行未闭合逐条闭环或取得明确审批；对 `.upstream/audit-lazy-closures.md` 的 P0/P1 行复核。
4. **登记已知偏离**：将 2.11.0 的 `#6455`（waitPrompt）、`#6556`（旧 pipeline 兼容模式）、提示词文本差异与 `fullCompaction` 简化接口正式写入 `.upstream/PLAYBOOK.md:77` 的已知差异表，避免后续合并反复误判。
5. **决定是否跟进 `upstream/main` 的 209 条提交**：`#6801` 桌面扁平化（1703 文件）属结构性大重构，需先确定 fork 桌面架构策略，再按台账逐批移植；其余产品特性（`#6532` UI 插件、`#6908` 会话接管、`#6377` Changes 面板等）可按价值分批落地。

---

---

## 8. 修复执行记录（2026-12-27，按优先级）

### 8.1 逐文件核对 P0（§1 整项缺失）

对 `#6494/#6496/#6505/#6060/#6429/#6489/#6454/#6455/#6551/#6552/#6555/#6556/#6557/#6042` 抽取上游提交新增声明与全大写常量，与当前工作区全仓语料（648 MB 源码）逐符号比对：

- `#6494` 缺 3 个符号均为测试内局部辅助（`builtinProbe`/`mcpProbe`/`disclosedNames`）；`#6496` 缺 `noEnv`（测试局部）；`#6505` 缺 `resumedEvents`（测试局部）；`#6429` 0 缺失；`#6552/#6556/#6557` 0 缺失。
- `#6060` 引擎 `sessionReviewService.ts` 与 `autoReviewEvents.ts` 与 `upstream-2.11.0` **逐字节一致（仅 CRLF 差异）**；`cloudConfig.ts` 完全一致；`review.ts`/`reviewService.ts` 是在上游基础上增加 fork 的 `edge_necessary` reviewer 分支。缺失的上游符号均为被后续上游提交移除的测试名或 fork 有意 i18n 化的 `AUTO_REVIEW_FALLBACK_NOTICE_DETAIL`（英文文案与 `tui.messages.configEffortCachedWarning` 一致）。
- 结论：工作区 §8/§8.1/§8.2 的 P0 修补与上游精确实现一致，非近似顶替；但**仍未提交**。

### 8.2 完整移植上游 effort-switch 配置/确认能力（既有偏离 §3.4）

上游 `EFFORT_SWITCH_CONFIG_NAME`/`confirmThenPerformEffortSwitch`/`ensureEffortSwitchConfig`/`matchedEffortSwitchRule`/`EFFORT_SWITCH_CACHE_WARNING` 在 fork 中只有 `effort-switch-config.ts` 模块，**缺少 `config.ts` 全部接线**。按上游精确实现补齐（仅按 fork i18n 约定将展示文案转 `t()`）：

- `apps/kimi-code/src/tui/commands/config.ts`：`handleEffortCommand` 预加载配置并走 `confirmThenPerformEffortSwitch`；新增 `confirmThenPerformEffortSwitch`/`ensureEffortSwitchConfig`/`matchedEffortSwitchRule`；`showModelPicker` 改 `async` 并预热 model/effort 两份配置；`confirmThenPerformModelSwitch` 按 `effortOnly` 计算 `fromModel`/`toModel`/`sessionType`/`kind`/`warning`；`matchedModelSwitchRule` 按上游签名传入 `sessionType`（去掉 fork 的 `!hasConversationHistory` 早退）。
- `apps/kimi-code/src/utils/model-switch-confirm-config.ts`：补齐上游 `needsModelSwitchConfirmConfigRefresh()` 与 `loadState` 状态机。
- `apps/kimi-code/src/tui/components/dialogs/model-switch-confirm-dialog.ts`：按 `kind === 'effort'` 使用上游 2 选项与标题（fork 模型切换的 4 选项保持不变）。
- `apps/kimi-code/src/i18n/locales/{en,zh}.ts`：新增 `effortTitle`/`confirmSwitchLabel`/`cancelEffortDescription`。
- `apps/kimi-code/test/tui/commands/model-switch-confirm.test.ts`：移植上游 6 条 effort-switch 用例（bun:test/jest 适配），`makeSwitchHost` 补 `provider`/`supportEfforts`/`harness`。
- **验证**：`bun run check:locale-keys` 全绿；`apps/kimi-code` 5 个相关测试文件 65 pass / 0 fail；新增 6 条用例 27 pass / 0 fail；`apps/kimi-code` typecheck 0 errors。

### 8.3 修复工作区部分移植残留的 10 个类型错误与 1 个失败测试

工作区 §8.2 的 #6455 增量改造把 `PromptSubmitAck` 切到上游契约（无 `turn_id`），但遗留 3 个调用方未迁移，导致 3 个包 typecheck 失败：

- `apps/kimi-code/src/cli/v2/run-v2-print.ts`：按上游精确移植 `CoreLoopEvent` 订阅 + `turnOutcome` Promise 驱动 `runNativeTurn`（替换 `loop.waitPrompt`），`finally` 释放 `promptSubscription`。
- `apps/kimi-code/test/tui/kimi-tui-message-flow.test.ts`：移除 `PromptSubmissionResult` 上不存在的 `turnId: 1`（上游类型无该字段）。
- `packages/acp-server/src/session.ts`：`steer()`/`driveLaunch()` 显式兼容上游 `prompt_id` 准入 ack 与 fork 测试契约的 `turn_id`；`events.on('turn.started')` 按 `driver.promptId === promptId` 调用 `assignDriverTurn`；保留 fork 的 `early` 事件缓冲与不可变测试签名 `driveLaunch(launch: Promise<unknown>)`。
- `packages/acp-server/test/turn-failure.test.ts`：将 `emits usage updates...` 测试中 `vi.spyOn(loop, 'waitPrompt')` 替换为 fork 事件总线 `CoreLoopEvent` 订阅（对应上游 `addLoopHook('turn.starting')` 语义），删去失效的 `holdLaunchedPrompt` 辅助。
- `apps/vscode/src/handlers/slash-command.ts`：按上游把 `activateSkill` 包成 `async () => { await ...; }` 以匹配 `runTurnAction(() => Promise<void>)`。
- **验证**：`apps/kimi-code`、`packages/acp-server`、`apps/vscode`、`packages/node-sdk` typecheck 全部 0 errors；`bun run check:no-comments` OK（3139 文件）；`check:locale-keys` 全绿；`bun scripts/fork-features.mjs verify` 68 features / 372 probes 全过；`packages/acp-server` 282 pass / 8 fail（见 §8.5 阻塞）。

### 8.4 台账误裁修正与空探针补全

`.upstream/ledger.tsv` 7 行按已验证的代码状态更新：`#6590` 从 `not-applicable` 改为 `ported`（纠正"fork 无 autoReview"的错误裁定），并为 `#6494/#6496/#6505/#6060/#6429/#6489` 填入可执行 `grep:` 探针与逐文件证据。

### 8.5 仍未完成的硬阻塞（不以近似实现顶替）

1. **引擎级 `waitPrompt` 退役与 acp-server 全面对齐**：`packages/acp-server/test/{turn-failure,e2e-turn,session-tool-cleanup}.test.ts` 等 8 条失败用例直接 spy/驱动 `turn_id` 与 `holdLaunch`；上游 #6455 已将这些用例整体改写为 `prompt_id` 准入 ack 契约。完整闭合需要按上游精确移植 acp-server 测试套件与 `CoreLoopEvent` 驱动路径，而非在 session.ts 中加双协议兼容层。当前 282 pass / 8 fail / 1 error，全部为 §8.2 之前的契约分裂遗留。
2. **24 个缩水测试文件**：`packages/agent-core-v2/test/integration/conversation/repeated-tool-calls.test.ts` 等依赖上游 `harness`/`testkit/model`（vitest）与 fork `bun:test` 自建 fake model 双轨，无法直接还原单文件；需连同上测试基建一并移植。
3. **架构级大件**：`fullCompaction.ts` 的 `PendingManualCompaction`/`submitManual`（fork 用 `hooks` 而非 `onWillCompact`）、`conversationFold.ts` 的 `applyUnrecordedTurnEnded`、`#6563` 共享 `KimiCodeClientConfigService`、`#5236` `loop/turn/*`、`#4876` 反馈 `request_id`，以及 `upstream-2.11.0..upstream/main` 209 条未同步提交。
4. **提交风险**：本轮全部修补仍在工作区未提交（先前的 159 M / 3 D / 82 `??` 加上本轮改动）；需按 `AGENTS.md` 显式 stage 后提交，防止再次丢失。

---

*本报告所有结论均基于当前仓库的 git 对象、台账与结构检查结果；`.upstream/audit-2.11.0.md`、`.upstream/audit-2.10.0.md`、`.upstream/audit-lazy-closures.md` 与 `.upstream/PLAYBOOK.md` 为配套细目。*
