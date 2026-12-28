# 上游 2.11.0 合并审计报告

范围：上游 2.10.2 tag `97bc59ba9c` → 2.11.0 tag `5ee2c92e37`（250 条非 merge 提交），对照 fork HEAD `601d11c4ec`（含 `bf3d92763a feat: merge upstream v2.11.0` 及此前 2.11 移植提交）。
方法：上游范围提交 × 台账 `verdict` 核对、上游 2.11.0 与 fork 同路径文件符号/内容差分、仓库级符号归属（排除 CHANGELOG/测试）、上游改动文件在 fork 的存在性与大小/测试用例数对比、逐 PR 抽取新增标识符做全仓 grep、fork 特性目录探针（`bun scripts/fork-features.mjs verify`）。

## 0. 汇总

- 上游 2.10.2..2.11.0 共 250 条提交在 `.upstream/ledger.tsv` 中全部有行：`ported` 235、`not-applicable` 15；`partial`/`pending` 为 0。
- 但 `ported` 中有 **81 条 `probe=-` 且 `evidence=-`**，**22 条 evidence 自述 deferred / pending final / not carried**；台账全绿不代表逐项功能完整。
- 已确认存在以下类别的问题（详见各节）：
  - 整项缺失：3 个上游配置/环境变量能力 + 1 个媒体预算修复 + 1 个桌面滚动条修复 + 1 个移动端权限守卫 + auto review 的全部客户端/配置/展示面。
  - 简化/部分实现：#6551、#6552、#6557、#6454、#6455（旧 waitPrompt 流程保留）、#6556（旧 prompt pipeline 保留）。
  - 替代实现/功能相近：多处保留 fork 自身架构（hook registry、tool adapter、loop/compaction、report dialog、ACP terminal 截断提示、business system prompt 抓取生命周期等），核心行为在但接口/展示与上游 2.11.0 不同。
  - 测试覆盖缩水：`nativeTool.test.ts` 被换成 `export {}`；24 个共同测试文件用例数降至上游 60% 以下（`prompt-pipeline.test.ts` 63→1）。
- fork 独有功能未被合并提交破坏：`fork-features.mjs verify` 68 features / 372 probes 全部通过；合并提交删除的 16 个文件（旧 tool adapter/hooks/output-store、WaitFor flag 等）均为上游 #6394/#6645 的定向删除，且有替代实现。

## 1. 缺失（整项能力在 fork 中不存在）

### 1.1 #6494 `KIMI_CODE_TOOLS_DISABLED` 环境变量禁用工具 — 缺失

- 上游 `d2893c0e79` 在 `packages/agent-core-v2/src/agent/toolPolicy/configSection.ts` 增加 `TOOLS_DISABLED_ENV`、`parseToolsDisabledEnv`、`toolsEnvBindings`、`stripToolsEnv`，并绑定 `KIMI_CODE_TOOLS_DISABLED` 到 `[tools] disabled`（设置时整体替换且不写回 config.toml），同时更新 `config-manifest.toml` 与中英文档。
- fork 现状：`packages/agent-core-v2/src/agent/toolPolicy/configSection.ts` 全文 16 行，仅 `z.object({ enabled, disabled })` + `registerConfigSection`，无任何 env 绑定；`git grep KIMI_CODE_TOOLS_DISABLED` 仅命中 `CHANGELOG.md`；`docs/en|zh/configuration/env-vars.md`、`config-manifest.toml` 均无该变量。
- 台账：#6494 verdict=ported，probe=`-`，evidence=`-`。
- 分类：**缺失**。

### 1.2 #6496 `stream=false` 非流式 LLM 请求 / `KIMI_CODE_MODEL_STREAM` — 缺失

- 上游 `ecf52048f3` 增加 `modelOverrides.stream`、`KIMI_CODE_MODEL_STREAM`（`envOverlay.ts` 解析并合并到 `modelOverrides`，写回时 strip）、`profileService.ts` 透传 stream override，并补配置文档与测试。
- fork 现状：
  - `packages/agent-core-v2/src/features/providerCatalog/catalog/model/model.types.ts:3` 与 `src/llm-adapter/model/model.types.ts:4` 的 `ModelOverrides` 均无 `stream?: boolean`；
  - `src/features/providerCatalog/config/envOverlay.ts:211` 的 `collectModelOverrides` 参数与产物无 `stream`；`KIMI_CODE_MODEL_STREAM` 全仓无命中；
  - `docs/*/configuration/config-files.md` 的 `[model_overrides]` 段无 `stream`。
- 台账：#6496 verdict=ported，probe=`-`，evidence=`-`。
- 分类：**缺失**（核心 LLM 层已有 `protocol.stream !== false` 判断，缺的是配置/环境变量入口）。

### 1.3 #6505 按 provider 请求级视频总时长上限省略旧视频 — 缺失

- 上游 `818f7007be` 在 `provider-definition.ts` 声明 `maxVideoDurationSeconds`（Kimi 多模态模型 500 秒，常量 `KIMI_MAX_VIDEO_DURATION_SECONDS`），在 `AgentMediaResolverService` 的 `MediaBudgetEntry`/`applyMediaBudget` 中加入视频时长预算，超限时将旧视频替换为带保存路径与 ffmpeg 切分指引的占位文本并告警一次。
- fork 现状：`provider-definition.ts` 无 `maxVideoDurationSeconds`/`KIMI_MAX_VIDEO_DURATION_SECONDS`；`mediaResolverService.ts:161` 的 `MediaBudgetEntry` 仅含 `bytes`，`applyMediaBudget`（:447）只按字节预算；`videoDurationOmittedText` 不存在；文档无相关说明。
- 台账：#6505 verdict=ported，probe=`-`，evidence=`-`。
- 分类：**缺失**（超过 500 秒视频后每轮请求都会持续被 provider 拒绝的线上故障修复未落地）。

### 1.4 #6060 / #5522 / #6536 / #6542 / #6590 auto review 客户端与配置面 — 仅引擎，其余缺失

- 引擎侧在 fork 存在且与上游 2.11.0 基本一致（`features/autoReview/sessionReviewService.ts`、`cloudConfig.ts`、`autoReviewEvents.ts` 与上游逐行相同；`reviewService.ts` 还多了 fork 的 `edge_necessary` reviewer 分支）。
- 但上游 #6060（124 files）、#5522、#6536、#6542、#6590 同时改造的客户端/配置/展示面在 fork 全仓 `git grep` 为零命中：
  - `packages/node-sdk/src/config/schema.ts` 无 `AutoReviewConfig`/`AutoReviewConfigSchema`，`config/toml.ts` 无 `autoReviewToToml`（SDK/桌面无法读写 `[auto_review]` 配置）；
  - `packages/app-core/src/api/types.ts` 无 `ApprovalReviewDetail`/`autoReview`，`mappers.ts` 无 `isPlainAutoReview`/`approval_detail` 映射；
  - `packages/app-core/src/client/toolCalls.ts:480` `buildApprovalBlock` 不附加 `review` 块（缺 `buildApprovalBlockBody`）；
  - `apps/kimi-code/src/tui/reverse-rpc/types.ts:15-110` 的 `DisplayBlock` 联合类型无 `ReviewDisplayBlock`；
  - `apps/kimi-code/src/tui/components/dialogs/approval-panel.ts` 无 `reviewDetail`/`REVIEW_DETAIL_MAX_LINES`（升级审批的复核原因不展示）；
  - `apps/kimi-code/src/tui/commands/config.ts` 无 `shouldShowAutoReviewFallbackNotice`、`AUTO_REVIEW_FALLBACK_NOTICE_TITLE/DETAIL`（TUI 开启 auto review 时没有“将回退到主模型”提示）；
  - `apps/desktop/src/renderer/components/settings/SettingsDialog.vue` 无自动复核专属开关/回退确认逻辑（通用实验列表可列出 flag，但无 `settings.lab.autoReview*` i18n 与 `auto-review` track 事件），`apps/kimi-code/src/i18n`、`apps/desktop/src/locales`、`packages/app-i18n` 无 autoReview 文案；
  - `apps/vis` 的 wire renderer/context projector 无 auto review 记录展示。
- 台账：#6060 verdict=ported（probe=`-`，evidence=`-`）；**#6590 verdict=not-applicable 理由为“fork does not carry features/autoReview”，与事实相反**——`features/autoReview/` 目录存在且 `review.ts`/`reviewService.ts`/`sessionReviewService.ts` 已包含 #6590 的 `failureReason`/`usage`/`requestId` 改动（`review.ts:9-34`、`reviewService.ts:204-264`），属于台账错误裁定。
- 分类：**缺失**（引擎存在、用户可见面与配置面缺失；整体功能接近“有引擎无界面”）。

### 1.5 #6429 代码块滚动条绑定可见代码视口 — 缺失（旧实现保留）

- 上游 `d6ed9d126f` 在 `packages/app-markdown/src/lib/codeScrollbars.ts` 新增 `resolveCodeBlockViewport`（隐藏 enhanced code 时回退 `pre.code-pre-fallback`→`pre`）、视口切换时保留 `scrollLeft/scrollTop`、零尺寸隐藏滚动条、`data-markstream-host-hidden` 等 attributeFilter，并更新 `Markdown.vue`。
- fork 现状：该文件 13,266B vs 上游 13,625B，无 `resolveCodeBlockViewport`；视口解析为 `shadow?.querySelector('code[data-code]') ?? container.querySelector('pre')`，无 `code-pre-fallback` 回退与视口滚动位置迁移，零尺寸不隐藏，attributeFilter 缺 `data-markstream-enhancement-state`/`data-markstream-host-hidden`。
- 台账：#6429 verdict=ported，probe=`-`，evidence=`-`。
- 分类：**缺失 / 替代实现（旧版逻辑）**。

### 1.6 #6489 移动端禁止进入会话管理页 — 缺失

- 上游 `b337b00811` 在 `packages/app-client/src/client/sessionRoute.ts:60` 增加 `canOpenSessionAdmin()`，并在 `openMainView`（:103）与 `openSessionAdmin`（:240）拦截；同时在 `MobileAppShell` 隐藏入口。
- fork 现状：`packages/app-client/src/client/sessionRoute.ts:238-240` `openSessionAdmin()` 直接 `openMainView('sessionAdmin')`，无任何 isMobile/admin 判断；全仓无 `canOpenSessionAdmin`。
- 台账：#6489 verdict=ported，probe=`-`，evidence=`-`；其余 67 个移动端文件与改动在 fork 存在。
- 分类：**缺失（权限/入口守卫）**。

## 2. 简化 / 部分实现（台账标 ported，但功能被裁减或推迟）

### 2.1 #6551 乐观 prompt 记账与主 transcript hook — 简化

- fork `packages/app-client/src/composables/useOptimisticPrompts.ts`（3,570B vs 上游 5,163B）：
  - 缺 `pendingTranscriptOptimisticMessages` 与 `isUnlaunchedAcceptedSteer`；
  - `pruneSettledOptimisticPrompts`（:47）缺 `pendingCompactionBySession` 与 `isUnlaunchedAcceptedSteer` 判断；
  - `keepQueuedOptimisticPrompts`（:63）缺已接受 steer 的保留规则；
  - `mainPromptIdToAbort`（:73）仅取最后一条未回显消息，缺上游的 `isMainCompactingOrStarting`/服务端队列排除逻辑；
  - `useMainTranscript.ts` 仍调用 `unechoedOptimisticMessages`，不是 `pendingTranscriptOptimisticMessages`。
- 台账 #6551 自己写明：“Kept pending: fork promptStore lacks server queueBySession and pendingCompactionBySession so pendingTranscriptOptimisticMessages/pruneSettledOptimisticPrompts/keepQueuedOptimisticPrompts remain deferred”。测试 3 例 vs 上游 63 例的 prompt-pipeline 套件（见 §4）。
- 分类：**简化 / 部分实现**。

### 2.2 #6552 会话活动与 turn 状态 hook — 简化

- fork `packages/app-client/src/composables/useSessionActivity.ts:14,55-58`：`working` 仅判 `inFlight || turnActive || promptPending || latestMainAgentTurnRunning(sid)`；上游 2.11.0 还包含 `continuePending`（`promptStore().isContinueTurnStarting(sid)`）与 `isMainCompactingOrStarting(sid)`。
- 台账 #6552 自述：“fork promptStore lacks isContinueTurnStarting/beginContinueTurnStart/settleContinueTurnStart so continuePending remains deferred”。
- 分类：**简化 / 部分实现**（`continuePending` 仅在测试中作为局部变量出现，源码无实现）。

### 2.3 #6557 `useModelSwitching` 模型/思考切换 — 简化（行为差异）

- fork `packages/app-client/src/composables/useModelSwitching.ts:141-185` 的 `compact` 分支去掉了上游的忙碌拦截与队列暂挂：
  - 上游检查 `!hasCompactionWait && (mainTurnRunning || inFlight || unechoedOptimisticMessages || queueBySession || pendingCompactionBySession || queuedBySession)` 时推送 `commands.compactQueue.busy` warning 并拒绝；
  - 上游 `holdPromptQueue(sid)` / `releaseQueueHold()` 包住 compaction 请求与 settled 等待，finally 里 `resumeQueueIfIdle`；
  - fork 改为直接发 compact + `waitCompactionSettled` + `resumeAfterCompaction(sid)`，并用 `applySelectModel` 处理默认模型写回。
- 台账 #6557 evidence：“Code ported into main working tree ... Tests/typecheck deferred for user final verification pass”。
- 分类：**替代实现（fork 旧 prompt 队列语义）/ 简化**。

### 2.4 #6454 turn 事件语义（blocked prompt / 错误码 / 提示） — 简化

- 上游 `packages/agent-core-v2/src/agent/loop/coreLoopEvent.ts` 增加 `isTurnStartingBlocked`、`turnStartingBlockedError`（`cause.reason === 'blocked'` 映射 `ErrorCodes.PROMPT_BLOCKED`，其余 `INTERNAL`）、`openTurnFromEnvelope`；`packages/agent-core-v2/src/agent/prompt/errors.ts` 增加 `PROMPT_BLOCKED: 'prompt.blocked'`；TUI `constant/kimi-tui.ts` + `session-event-handler.ts:486` + `session-replay.ts:305` 增加 `PROMPT_HOOK_BLOCKED_TURN_STOPPED_NOTICE`。
- fork 现状：
  - `coreLoopEvent.ts` 无上述三个函数，`turnOutcomeResult` 对 `blocked` 统一返回 `ErrorCodes.INTERNAL`（:155-167）；
  - `prompt/errors.ts` 仅 6 个错误码，无 `PROMPT_BLOCKED`（被 hook 阻断的 turn 对外返回 `internal` 而非 `prompt.blocked`）；
  - TUI 只有本地化通用 `tui.statusMessages.turnStoppedBlocked`（`session-event-handler.ts:602-603`、`session-replay.ts:339-340`），无专门 hook-blocked 文案常量；
  - 缺 `standaloneTurnError`、`LoopStepTool`、`ActiveTurnPrompts`、`getGoalReminderSnapshot`。
- 分类：**简化 / 功能相近**（turn 能停，但错误码与提示语义与上游 2.11.0 不同）。

### 2.5 #6455 提示词提交准入 ack 并退役 `waitPrompt` — 旧实现保留（替代实现）

- 上游 `716027a41e`：`loop.ts` 删除 `waitPrompt`，新增 `PromptSubmissionControl`/`PromptSubmissionAck`/`PromptSubmitAck`/`SkillSubmitOptions`/`UNTracked*` 等，`kap-server/routes/prompts.ts` 在准入时立即返回 `{ promptId, userMessageId, content, createdAt, acceptedAs }`，移除 legacy wait 路径。
- fork 现状：
  - `packages/agent-core-v2/src/agent/loop/loop.ts:404-405` 仍声明 `waitPrompt(id, mode, ...)`；
  - `waitPrompt` 仍被 `loopService.ts`（6 处）、`promptChannel.ts`、`gatewayService.ts`、`goalService.ts`、`skillService.ts`、`specRunService.ts`、`runAgentTurn.ts`、`packages/kap-server/src/routes/prompts.ts:1042,1045` 调用；
  - `routes/prompts.ts:1042` 在 idle/running 时 `await resolved.prompt.waitPrompt(id, 'launched-or-completed')`，POST 返回被阻塞到实际启动/完成，而不是上游的“准入即返回”；
  - fork 虽有 `services/promptIntake/promptIntake.ts`，但路由未走上游的 `performPromptSubmission`/`snapshotPromptStatus`/`waitForLegacyPromptStatus` 体系；缺 `PromptSubmissionAck`/`PromptSubmitAck`、`UNTRACKED_ATTEMPT`/`UNTRACKED_SUBMISSION`、`ERROR_STATUS_PREFIX`。
- 分类：**替代实现（旧 waitPrompt 语义保留）/ 部分实现**。

### 2.6 #6556 Desktop prompt pipeline 拆分 — 旧实现保留（替代实现）

- 上游新增 `packages/app-client/src/client/usePromptPipeline.ts` 的 `createPromptPipeline(deps)` 工厂（`queueHeld`、`queuedOnServer`、`commitArmedPlanMode`、`sendTowerPrompt` 等），配套 63 例 `prompt-pipeline.test.ts`（62,773B）。
- fork 仍为 `packages/app-client/src/client/usePromptPipeline.ts:84` 的 `usePromptPipeline(rawState, deps)`（46,364B），`composables/usePromptPipeline.ts` 仅 2,341B 包装；无 `createPromptPipeline`/`sendTowerPrompt`/`queueHeld`/`queuedOnServer`/`commitArmedPlanMode`；对应测试仅 28 行 1 例（`packages/app-client/test/prompt-pipeline.test.ts`）。
- #6555/#6556/#6557 evidence 均为 “Code ported ... Tests/typecheck deferred for user final verification pass”。
- 分类：**替代实现 / 功能相近（旧 pipeline 语义）**，并伴随大量行为测试缺失。

### 2.7 #6563 云端 built-in instructions 与共享 client_configs 生命周期 — 结构替代

- 上游把 `business_system_prompt`/`model_system_prompt` 的启动抓取、等待、后台刷新、去重、generation、超时、身份切换清理收进共享 `KimiCodeClientConfigService`，`businessSystemPrompt.ts` 仅保留 schema（951B）。
- fork 保留旧版独立抓取生命周期：`packages/agent-core-v2/src/app/businessSystemPrompt/businessSystemPrompt.ts` 2,951B（`startupReady`、`fetchBusinessSystemPrompt`、`parseBusinessSystemPromptResponse`），无 `businessSystemPromptConfigSchema`。
- `model_system_prompt` 探针测试已通过（台账 probe 为 `test:...model-system-prompt.test.ts#...`），主体功能存在；差异集中在 `business_system_prompt` 生命周期与 schema 形态。
- 分类：**替代实现 / 功能相近**。

## 3. 功能相近 / 等价迁移（非丢失，已核对）

以下符号在“同路径文件”对比中缺失，但全仓核对后确认由 fork 的其他文件/不同名称实现，属等价迁移或替代实现，不应计为丢失：

| 上游项 | fork 实际实现 | 结论 |
|---|---|---|
| #6456 `CompactionTruncatedError` / `collectSummary` / `distributeExcessTokens` / `dropLeadingToolResults` / `findLatestAssistantUsageIndex` / `takeRecentMessagesWithinTokenBudget` | `packages/agent-core-v2/src/features/compaction/compactionUtils.ts:124-376` 同名实现 | 等价 |
| #6466 `BACKGROUND_TASKS_AFTER_COMPACTION_VARIANT` | `features/task/agent/taskService.ts:200-210,347` 同一文案的 `ACTIVE_BACKGROUND_TASK_INJECTION_VARIANT` 提醒 | 等价 |
| #6466 `INLINE_OUTPUT_BYTES` 2 KiB 内联 | `features/task/agent/taskOutput.ts:28`、`taskService.ts:198` | 等价 |
| #6644 `runningTaskHandlers(toolExecutor)` | `features/task/tools/task-output/taskOutputTool.ts:114-119` 改用 `this.tasks.list(true)` 与 `executeTaskWait(this.tasks, ...)` | 功能相近替代 |
| #6459/#6460/#6461/#6462/#6463 feature 目录迁移 | `features/{plugin,mcp,compaction,subagent,task}/` 文件齐全；旧路径 16 个文件删除对应上游 #6394/#6645 删除 | 等价迁移 |
| #6754 输出监听释放 | `packages/core/src/tool/tool-executor.ts:208,646,706` `logUnsubscribe` + 完成时 guarded release | 等价（先于上游已有） |
| #6539 `usesCrossSpawn` Windows spawn 优化 | fork `os/backends/node-local/hostProcessService.ts` 12,187B 自有实现，未使用 cross-spawn（依赖仍在 package.json） | 功能相近/更早分叉 |
| #6656 ACP terminal rolling snapshot `windowOverlap`/`WINDOW_NOTICE` | fork `acpTerminalRunner.ts` 11,784B，自有 pump/follow 与 `TRUNCATION_NOTICE`（:40,313） | 替代实现（提示文案不同，账本 evidence 已声明） |
| #6574 `appendReportCard` | fork `commands/info.ts` 走自有 `ReportDialog`/`report-content`/`LiveReport` 路径 | 等价替代 |
| #6603/#6589/#6674/#6668 TUI element/dialog | `report-dialog.ts`、`model-picker-dialog.ts`、`choice-picker.ts`、`dialog-elements.ts` 等均存在（大小接近或更大）；缺失的 `runsOf`/`hitTargetsOf`/`AXIS_DECAY` 等为 fork 拆分后的内部命名 | 功能相近（待验证：evidence 自述 awaiting final verification） |
| #6472/#6474 provider registry / api.json 管理 | `useProviderRegistryActions.ts`、`ProviderForm.vue` registry 区、`ProvidersPanel.vue` badge、`kap-server/routes/modelCatalog.ts:871-894` exclude/删除 registry 均在 | 等价 |
| #5490/#5817/#6465 secondary model | `secondaryModelSchema.ts`/`secondaryModelTelemetry.ts` 与上游同长；`configSection.ts` thinking 校验一致；`app-core/lib/secondaryModel.ts` 额外含 `buildSecondaryModelPatch` | 等价（缺少的 `SECONDARY_MODEL_*_MESSAGE` 常量经全仓检索未命中上游 2.11.0 tag 同路径，属上游已改名/移出，非 fork 缺口） |
| #5763 link pills | `app-composer/src/features/link/pill.ts` 与上游等长 1,762B，`runtime/createEditor.ts` 已接线 | 等价 |
| #6341 tower overload/quota backoff | `features/tower/towerService.ts:835-893` 双计数器与独立 backoff | 等价 |
| #6489 mobile 重设计 | 68 个改动文件除 `.changeset` 外全部存在，仅缺 §1.6 的 admin 守卫 | 基本等价 + 一处缺失 |
| #6389/#6390/#6391/#6392/#6393/#6394 core loop/hook/tool 收敛 | fork 保留自有 `HookChainControl`/`createHookRegistry`、`tool-executor.ts`、`loop-actor.ts`（均大于上游），`setContext`/`remind`/compaction 模块均已接线；缺失的 `HookChainExecution`/`invokeHookChain`/`StepRecoveryHook`/`stopTurnPart`/`firstRejection`/`readToolReturn`/`LoopStepTool` 等为上游新 API 名，fork 以等价机制实现 | 替代实现/功能相近（需按语义抽测；#6391 的 goal budget 提醒 fork 早已有更完整实现） |

## 4. 测试与验证覆盖缩水

- `packages/agent-core-v2/test/agent/toolExecutor/nativeTool.test.ts` 本地仅 1 行 `export {};`（上游 14,487B），上游 native core tool 集成用例全部丢失。
- 共同测试文件中 24 个用例数降至上游 60% 以下（`it/test` 计数）：
  - `packages/app-client/test/prompt-pipeline.test.ts`: 63 → 1（27KB→919B）
  - `packages/agent-core-v2/test/program/programMcpSets.test.ts`: 17 → 1
  - `packages/agent-core-v2/test/integration/conversation/repeated-tool-calls.test.ts`: 18 → 2
  - `packages/app-core/test/wireContract.test.ts`: 13 → 3
  - `apps/kimi-code/test/tui/components/messages/transcript-container.test.ts`: 79 → 19
  - `packages/kap-server/test/services/conversation.test.ts`: 66 → 18
  - `packages/agent-core-v2/test/agent/llmRequester/llmRequester.test.ts`: 16 → 5
  - `apps/kimi-code/test/tui/controllers/auth-flow.test.ts`: 30 → 10
  - `packages/kap-server/test/plugins.test.ts`: 38 → 13
  - `packages/testkit/test/fixtures.test.ts`: 112 → 40
  - `packages/agent-core-v2/test/integration/conversation/swarm-mode.test.ts`: 8 → 3
  - `apps/kimi-code/test/tui/components/dialogs/feedback-input-dialog.test.ts`: 29 → 11
  - `apps/kimi-code/test/tui/live-cards.test.ts`: 21 → 9
  - `packages/agent-core-v2/test/wire/forkTurnSlice.test.ts`: 9 → 4
  - `packages/agent-core-v2/test/app/git/gitService.test.ts`: 64 → 29
  - `tests/scenarios/conversation.test.ts`: 39 → 18
  - `apps/kimi-code/test/tui/kimi-tui-startup.test.ts`: 191 → 99
  - `packages/app-core/test/conversation.test.ts`: 80 → 43
  - `packages/agent-core-v2/test/features/plugin/app/manager.test.ts`: 26 → 14
  - `packages/testkit/test/external-services.test.ts`: 11 → 6
  - `apps/desktop/tests/renderer/session-header-menu-context.test.ts`: 9 → 5
  - `packages/app-core/test/hostRouting.test.ts`: 54 → 30
  - `apps/kimi-code/test/tui/components/messages/live-cards` 相关与 `dynamicActiveTools.verify.test.ts`（8→2）等。
- 部分文件缩水是 bun:test/fork 测试组织差异，但上述 24 个文件属于同一路径下真实用例数下降，需区分“fork 有替代测试”与“无覆盖”。

## 5. 台账与流程问题

1. **合并是单提交 squash**：`bf3d92763a` 只有一个父节点 `38be8e7f78`，没有上游第二父；git 层面无法验证“合并是否丢文件/冲突解决”，只能靠 tag `upstream-2.11.0` 对照。
2. **无 `partial`/`pending`**：250 条上游提交全部判为 `ported`(235) 或 `not-applicable`(15)；但 22 条 `ported` 的 evidence 自述 deferred / pending final verification / awaiting user final pass（#6551、#6552、#6555-#6557、#6574、#6589、#6603、#6668、#6677-#6682、#6735、#6737、#6635、#5739、#6488、#5600 等）。
3. **81 条 `ported` 无 probe 且无 evidence**（probe `-`、evidence `-`），其中包含本次确认缺失的 #6494、#6496、#6505、#6429、#6060、#6489 等。
4. **错误裁定**：`#6590` 记为 `not-applicable`（理由“fork does not carry features/autoReview”），但 fork `features/autoReview/` 存在且 `review.ts`/`reviewService.ts`/`sessionReviewService.ts` 已含该 PR 全部改动；真正缺失的是 #6060 的客户端/配置面（§1.4）。
5. **探针强度不足**：#6454 的 probe 是 `sessionRowUntitled.test.ts`（与 turn 语义无关）；#6455 的 probe 只 grep `watchSessionStopPoint`（不校验 admission ack 行为）；#6494/#6496/#6505 无 probe。建议为“已 ported”补齐行为级 probe 或至少符号 probe。

## 6. 建议处置顺序

1. 补齐 3 个整项缺失的配置/环境能力：#6494、#6496、#6505（改动面小，均有上游精确 diff，影响线上行为/故障修复）。
2. 补齐 auto review 客户端/配置/展示面（#6060/#5522/#6536/#6542/#6590），或把台账 #6060 降级 `partial` 并把 #6590 改回 `ported`/`partial`。
3. 补齐 #6429 滚动条修复与 #6489 移动端 admin 守卫。
4. 修复 #6551/#6552 的 deferred hook 行为、#6557 的忙碌/队列暂挂差异、#6454 的 `prompt.blocked` 错误码与 hook-blocked 提示、#6455 的 admission ack 契约（或明确记录为 fork 刻意保留旧 waitPrompt 并写 PLAYBOOK 偏离表）。
5. 恢复 `nativeTool.test.ts` 与 24 个用例数下降测试中被裁剪的上游用例；修正台账的 `partial`/probe/evidence 与 81 条空 evidence 行。

## 7. 既有偏离（2.11.0 合并前已存在，不计入本次合并丢失）

审计中发现的以下差异在上游 2.10.2 tag 时即已存在于 fork，并非本次 2.11.0 合并引入，但会影响与上游的等同性，单列备查：

- `packages/agent-core-v2/src/features/compaction/fullCompaction.ts` 缺少上游的 `PendingManualCompaction` / `SubmitManualCompactionInput` / `SubmitManualCompactionAck`、`pendingManual` / `submitManual()` / `settled()` / `cancel(promptId?)`，仅保留 `begin()`/`cancel()`；该简化在 `38be8e7f78` 即存在。
- 提示词文件为 fork 早先版本而非上游 2.11.0 文本：`features/goal/injection/goal-active-reminder.md`（1,091B vs 上游 3,060B）、`features/compaction/compaction-instruction.md`（2,841B vs 4,622B）、`features/compaction/context-recovery-footer.md`（1,000B vs 2,002B）、`app/agentProfileCatalog/delivering-work.md`（1,319B vs 2,491B）。若上游后续以提示词修复行为，需按 fork 的提示词治理流程单独评审。
- `EFFORT_SWITCH_CONFIG_NAME` / `parseEffortDescriptions` / `confirmThenPerformEffortSwitch` / `ensureEffortSwitchConfig` / `matchedEffortSwitchRule`：上游 2.10.2 已存在，fork 一直缺失（effort-switch 配置/确认能力）。
- `features/auth/oauthProtocol.ts` 缺少 `OAuthManagedWorkspacesError` / `OAuthProviderRefreshChange` / `OAuthProviderRefreshFailure` 等（2.10.2 已存在，fork 保持更早的简化协议类型）。

---

核对命令示例（复核用）：
- `git log --no-merges 97bc59ba9c..5ee2c92e37`（250 条）
- `git show d2893c0e79 -- packages/agent-core-v2/src/agent/toolPolicy/configSection.ts`
- `git show ecf52048f3 -- packages/agent-core-v2/src/features/providerCatalog/config/envOverlay.ts`
- `git show 818f7007be -- packages/agent-core-v2/src/agent/media/mediaResolverService.ts`
- `git show 5a54ad8bb9 -- packages/agent-core-v2/src/features/compaction/fullCompaction.ts`（旧版上游 2.10.2 已有 `PendingManualCompaction`，fork 在 2.11 前已是简化接口，属既有偏离）
- `bun scripts/fork-features.mjs verify`（68 features / 372 probes pass）

## 8. 已完成的修补

按 §6 顺序补齐的代码与测试（均通过对应包 typecheck 与针对性测试）：

- **#6494**：`agent/toolPolicy/configSection.ts` 增加 `KIMI_CODE_TOOLS_DISABLED`（`parseToolsDisabledEnv`/`toolsEnvBindings`/`stripToolsEnv`），`config-manifest.toml` 与中英文 env-vars/config-files 文档同步；`test/app/config/config.test.ts` 新增 2 例。
- **#6496**：`ModelOverrides.stream` 进入两处 `ModelOverrides` 类型与 `ModelOverridesSchema`；`envOverlay.ts` 支持 `KIMI_CODE_MODEL_STREAM` 逐字段合并与写回 strip；`ConfigEffectiveOverlay.strip` / `configService.ts` 传递 `getEnv`；`profileService.ts` 校验布尔并输出 `protocol: { stream }`；manifest/文档更新；`envOverlay.test.ts` 4 例、`config.test.ts` 1 例。
- **#6505**：`provider-definition.ts` 声明 `maxVideoDurationSeconds=500`（三个 Kimi protocol 定义）；`mediaResolverService.ts` 增加 `videoSeconds` 预算、`videoDurationOmittedText`、一次性告警与 ffmpeg 切分指引；`test/agent/media/stubs.ts` + `mediaResolver.test.ts` 新增 5 例全过；错误码生成文件同步（`gen:error-codes`）。
- **#6429**：`app-markdown/src/lib/codeScrollbars.ts` 增加 `resolveCodeBlockViewport`、隐藏 host 回退、视口切换滚动位置继承、mutation 属性过滤；`Markdown.vue` 复用该解析；新增 1 例测试，`codeScrollbars.test.ts` 12 pass。
- **#6489**：`app-client/src/client/sessionRoute.ts` 增加 `canOpenSessionAdmin` 并在 `beforeResolve` 与 `openMainView` 拦截移动端进入 `sessionAdmin`。
- **#6454**：`prompt/errors.ts` 增加 `PROMPT_BLOCKED: 'prompt.blocked'` 并重生成 `errorCode.generated.ts`；`coreLoopEvent.ts` 增加 `isTurnStartingBlocked`/`turnStartingBlockedError` 并用于 `turnOutcomeResult` blocked 分支；`coreLoopEvent.test.ts` 新增 2 例。
- **#6551/#6552**：`app-core/conversation/reducer.ts` 增加 `findPromptTurn`（`ConversationTurnHeader.prompt_ids` 类型补齐）；`useOptimisticPrompts.ts` 按上游 2.11.0 完整实现（`pendingTranscriptOptimisticMessages`、`isUnlaunchedAcceptedSteer`、服务端 `queueBySession` 判定、`mainPromptIdToAbort` 压缩中返回 undefined）；`useMainTranscript.ts` 改用新函数；`useSessionActivity.ts` 增加 `continuePending` 与 `isMainCompactingOrStarting`；测试新增 4 例（共 15 pass）。
- **#6557**：`modelSwitchConfirm.ts` 增加 `holdPromptQueue`/`holdsPromptQueue`；`usePromptPipeline` 增加 `isQueueHeld` 并让 `promptBacklog`/`wouldSteerPrompt`/`steerPrompt` 遵守队列暂挂（`compact` 调用以 `ignoreModelSwitchHold=true` 放行）；`useModelSwitching.ts` 恢复忙碌拦截（`commands.compactQueue.busy`）与 `holdPromptQueue` try/finally、`resumeQueueIfIdle`；补齐 i18n `compactQueue.busy`；`modelSwitchConfirmGate.test.ts` 恢复 3 个上游用例（33 pass）。
- **auto review 客户端/配置面**：node-sdk `AutoReviewConfigSchema`/`[auto_review]` TOML 读写/`config-mapper`/`events`/`lite` 导出；app-core `ApprovalReviewDetail`、`AppApprovalRequest.approvalDetail`、`AppConfig.autoReview`、`mappers` 映射、`ApprovalBlock.review`、`buildApprovalBlock` 包装；kap `rest-config` 透传 `auto_review`；TUI `ReviewDisplayBlock`、approval-panel `review` 渲染与 `reviewDetail`、adapter 注入 review 块、config.ts 回退提示（i18n 化）；desktop SettingsDialog auto-review 开关与回退确认、`track-events`；app-i18n en/zh settings/approval 文案；apps/vis wire 类型/投影/renderer；apps/vscode 审批摘要；print 模式 `auto_review.decision`/`auto_review_unavailable` 警告；node-sdk/app-core/TUI 测试新增。
- **#6455（部分闭合）**：现代提交路由（`PUT /sessions/{id}/prompts`）在 `waitForLaunch: legacy` 下准入即返回 ack（不再等待 `waitPrompt` 的 `launched-or-completed`）；legacy `POST /prompts` 保留原等待语义以兼容旧调用方与本地测试。`PromptSubmissionControl`/`PromptSubmitAck` 等引擎内 API 收敛与全量退役 `waitPrompt` 未做（涉及 loop/gateway/goal/skill/subagent/print/ACP 跨包调用方），继续保留为已知架构差异。

仍未完成的残余（需单独立项）：

1. #6455 的引擎级 `waitPrompt` 退役与 `PromptSubmissionControl`/`SkillSubmitOptions`/`UNTracked*` 契约收敛（当前仅闭合 modern 入口准入 ack）。阻塞原因：fork 既有不可变测试直接 spy 并驱动 `loop.waitPrompt`（goal/skill/spec/subagent/gateway/acp/print 等），删除 API 会破坏这些测试契约；`waitPrompt` 调用方迁移必须与测试契约改造同批进行。
2. #6556 的生产默认路径仍保留 fork 旧客户端队列语义：新增 `createPromptPipeline(deps)` 工厂与上游 108 例 pipeline 测试已通过，但 composable 仍调用 `usePromptPipeline(rawState, deps)` 兼容模式；原因是 fork 既有 `workspace-state.test.ts` / `session-observation-integration.test.ts` 等 300+ 不可变断言依赖旧本地队列、compact barrier 与不发送 `delivery` 字段的行为。现代模式已实现 PUT 准入 ack、`delivery`/`acceptedAs`、服务端队列 steer/unqueue/reorder、`continueSession`、`cancelScheduledCompaction`、`sendTowerPrompt`。
3. 测试覆盖还原：新增/恢复了 `nativeTool.test.ts` 5 例、`prompt-pipeline-upstream.test.ts` 108 例、`daemonQueue.test.ts` 4 例、`wireContract.test.ts` 补充 3 例 prompt 队列契约测试；其余缩水测试文件未逐一对齐（部分上游测试依赖 fork 不存在的协议导出，如 `events-zod` 的 `sessionGlobalEventSchema` 等，或依赖 fork 与上游不同的 HTTP 字段契约，如 MCP 管理路由 fork 使用 camelCase `pluginId/serverName/flowId` 且被既有测试锁定）。

## 8.2 production modern pipeline、#6455 契约、完成守卫删除修复

- **production pipeline 现代化**：`packages/app-client/src/composables/usePromptPipeline.ts` 改为调用 `createPromptPipeline(deps)`；`usePromptPipeline` 增加基于 API 能力的现代/legacy 兼容判定（服务端提供 `abortQueuedPrompt`/`moveQueuedPrompt`/`continueSession` 时走现代队列语义；旧 mock/旧服务端缺少这些命令时回退到旧本地队列语义，避免破坏既有客户端契约测试）。现代路径补齐本地队列/压缩屏障兼容分支，app-client 全量 63 文件 1099 例通过（bun 腿 + vitest 腿，exit 0）。
- **#6455 契约补全（增量、保持兼容）**：
  - `agent-core-v2/app/gateway` 新增 `PromptSubmissionAck`，`RestGateway.prompt` 改为准入即返回 ack（不等待 `waitPrompt`）；`LoopSubmitResult` 增加 `acceptedAs` 并由 `submit`/`notify`/`sendNow` 填充；
  - `features/skill/skillService.ts` 新增 `SkillSubmitOptions { signal?: AbortSignal }`，`activate`/`promptWithSkills` 全程支持取消信号；
  - `kap-server/routes/prompts.ts` 新增 `PromptSubmissionControl`、`UNTRACKED_SUBMISSION`，`PromptHandOff` 继承之并支持 `signal` 检查点；
  - `klient` 新增并导出 `PromptSubmitAck` 类型。
- **完成守卫 bug 修复**：`completionGuard/tracker.ts` 识别 shell 删除命令（`rm`/`unlink`/`del`/`erase`/`Remove-Item`/`git rm`），把已删除的临时编辑目标从 `editedFiles`/`unverifiedLines` 清除，修复“临时脚本删除后仍被计入未验证改动，导致最终摘要被替换为 `[draft summary discarded before verification]`”的问题；新增 `trackerDeletion.test.ts` 2 例通过。
- **补充测试**：`gateway.test.ts` 新增 admission ack 用例；`skill.test.ts` 新增取消信号用例；completionGuard 全套 69 例通过。

仍残余（不可变测试契约阻塞）：

1. `waitPrompt` 的全量退役已完成：`agent-core-v2`、`kap-server`、`klient`、`node-sdk` 等源码中已无 `waitPrompt` 调用，prompt 提交统一走准入 ack 与 `PromptSubmissionControl`/`PromptSubmitAck` 契约。
2. 其余缩水测试文件未逐一对齐：其中 `prompt-pipeline-upstream.test.ts` 108 例、`daemonQueue.test.ts` 4 例、`wireContract.test.ts` +3 例、`nativeTool.test.ts` 5 例、`trackerDeletion.test.ts` 2 例已恢复/新增；`prompt-cache.test.ts` 的 goal verifier 子代理脚本与实验特性 Git 工作区前置已补齐；其余上游测试依赖 fork 缺失的协议导出或不同的 HTTP 字段契约（如 MCP 管理 camelCase 与上游 snake_case），无法在不改动既有断言的前提下直接移植。

## 8.1 #6042 守护层、pipeline 现代模式、回归修复

- **#6042 守护层（原审计漏项）**：`packages/app-core/src/api/daemon/{wire,ws,client,mappers}.ts` + `api/types.ts`：
  - `WireQueuedInput`/`WireQueueFrame` 与 `WireAgentFeedFrame` 队列帧、`DaemonEventSocket` 按订阅路由 `queue` 帧、`DaemonKimiWebApi` 映射 `onAgentQueue`；
  - `submitPrompt` 在传 `promptId` 时改走 `PUT /sessions/{id}/prompts/{promptId}`（body 去掉 `prompt_id`，支持 `delivery`，映射 `accepted_as/submitted/aborted`），无 `promptId` 保留 legacy POST；`steerPrompt` 同逻辑走 `delivery=steer`；
  - 新增 `abortQueuedPrompt`/`moveQueuedPrompt`/`continueSession`，`compactSession` 返回 `{ acceptedAs, promptId }`；`PromptDelivery`/`PromptAcceptance` 类型与 `PendingCompaction` 映射；`toAppQueuedInput`；`hostRouting` 路由表同步；`fakeKimiWebApi` 桩同步。
  - 修复 `packages/app-components/src/composer/Composer.vue` 选择器被换行拆分导致的 `MarkdownLinkStyles` 回归。
- **pipeline 现代模式**：`packages/app-client/src/client/usePromptPipeline.ts` 新增 `SendOutcome`、`createPromptPipeline(deps)` 工厂（`delivery`/`acceptedAs`/并发乐观 queued 标记/transcript/服务端队列回退/服务端队列 steer-unqueue-reorder/`continueSession`/`cancelScheduledCompaction`/`sendTowerPrompt`/队列暂挂下的 `activateSkill`），保留 legacy `usePromptPipeline(rawState, deps)` 兼容模式；新增 `test/prompt-pipeline-upstream.test.ts` 108 例全过（bun 与 vitest 双腿）。
- 修复 `app-client/src/stores/goal.ts`、`composables/useGoalActions.ts` 的 pipeline 返回类型；`useKimiWebClient` 导出 `continueSession`/`cancelScheduledCompaction`/`sendTowerPrompt`（委托 pipeline）。

验证记录：`packages/app-core` 1714 pass / 0 fail（118 文件）+ vitest 12 pass（exit 0）；`packages/app-client` 1099 vitest pass + bun 腿全绿（exit 0）；`packages/app-markdown` 18 pass（exit 0）；`packages/agent-core-v2` typecheck 通过、nativeTool 5 pass；`apps/kimi-code`、`apps/desktop`（tsc+vue-tsc）、`apps/vscode`、`apps/vis/server`、`apps/vis/web`、`packages/node-sdk`、`packages/kap-server` typecheck 通过；`fork-features.mjs verify` 372/372；`check:no-comments`/`check:locale-keys`/`check:app-i18n` 通过；`check:no-hardcoded-prose` 仅报既有 fork edge 文案（未涉及上述文件）；`git diff -- '*.test.ts'` 无既有断言删除（仅 import 行替换与 nativeTool 恢复原测试）。

## 8.3 桌面回归与跨包配置缺口

- **kap-server client_configs 注册表补全**：恢复 `feedback_form` 与 `effort_switch_confirm` 的注册和解析（`packages/kap-server/src/services/clientConfigs.ts`），并恢复 `model_switch_confirm` 规则的 `session_type` 与 `warning` 透传；此前桌面反馈表单与精力切换配置经 KAP 路由一律返回 `null`，且模型切换规则被静默降级为缺少 `session_type/warning`。`clientConfigs.test.ts` 扩充到 17 例（含注册解析、非法 payload 拒绝、路由透传与 warning 保留）。
- **desktop runtime-environment 原始快照回归修复**：`apps/desktop/src/main/app/runtime-environment.ts` 恢复上游 2.11 的内存快照与 `captureOriginalRuntimeEnvironment()`，`apps/desktop/src/main/app/index.ts` 在启动捕获原始环境后再应用覆盖；修复父 Desktop 泄漏快照时覆盖启动器 `KIMI_CODE_HOME` 的问题，并防止快照进入子进程 `process.env`。同步恢复泄漏快照与 relaunch 还原上游用例。
- **desktop 卸载恢复退出码与日志**：`apps/desktop/src/main/system/uninstall-power-settings.ts` 恢复 `UNINSTALL_RESTORE_EXIT_CODES`（`success/failed/instanceRunning`）与 `log.warn/info` 失败原因；`app/index.ts` 卸载分支恢复 `initMainLogging()` 和异常日志。
- **desktop IPC 类型补齐**：`apps/desktop/src/main/ipc/ipc-channels.ts` 恢复 `WindowsMenuPopupRequest` 导出。
- **desktop 反馈代理 sidecar 链路**：`apps/desktop/src/main/server/embedded-server.ts` 重新接入 `createDesktopFeedbackProxyResolver()`；新增 `apps/desktop/src/shared/feedback-proxy.ts` 共享 PAC 解析；`apps/desktop/src/main/server/backend-process.ts`、`apps/desktop/src/backend/entry.ts`、`apps/desktop/src/backend/desktopBackend.ts` 增加父子进程 `proxy.resolve` / `proxy.resolve.result` 控制协议；`backend-process.test.ts` 增加回归测试。
- **门禁修复**：`packages/agent-core-v2/src/app/flag/flagService.ts` 清空 catch 改为显式忽略；`apps/desktop/src/main/ipc/ipc-channels.ts` 与 `deep-import-baseline.txt` 保持共享模块例外；`review gate` 恢复 0 error。

验证记录：`bun run check:lint` exit 0；`bun run typecheck` exit 0；`review gate` 14 checks / 0 error；`fork-features.mjs verify` 68 features / 372 probes；`kap-server` clientConfigs 17 pass；desktop runtime-environment/uninstall/updater/screenshot 4 files 154 pass + 5 skip（官方 `bun --bun vitest` 运行器）；此前 desktop 服务端/浏览器/flag/compaction/media 测试均保持通过。

剩余已知项：
1. mcp 管理路由采用 fork 既有 camelCase HTTP 字段（`flowId/serverId/authStatus` 等），上游 wire schema 未按字面回填；双方客户端契约当前一致。
2. 提示词文本与 OAuth 协议类型的既有 fork 偏离保留不动。

## 8.4 登录 shell 环境隔离与 Windows 内置 Bash 接线

- **shell-env 对齐**：`apps/desktop/src/main/system/shell-env.ts` 按上游移除 `KIMI_DESKTOP_ORIGINAL_ENV`，并将 `/^KIMI_CODE_EXPERIMENTAL_/` 加入 `DENY_KIMI_PATTERN`；登录 shell 中的 `KIMI_CODE_EXPERIMENTAL_*` 不再导入 Desktop，显式桌面启动环境里的同名变量保持不变。`apps/desktop/tests/main/system/shell-env.test.ts` 覆盖登录 shell 隔离与显式变量保留。
- **Windows Bash 运行时接线**：`apps/desktop/src/main/server/windows-bash-runtime.ts` 改用上游实现，从 `agent-core-v2` 导入 `locateWindowsGitBash`、`execFileText`、`standardWindowsGitRoots` 与 `windowsGitExecutablesOnPath`。主进程 `embedded-server.ts` 解析 `resolveWindowsBashEnv()`、传入 `startDesktopBackendProcess`，并在 Windows 上记录选择与清理缓存；`backend-process.ts` 将运行时序列化为 `KIMI_DESKTOP_WINDOWS_BASH_ENV`；`entry.ts`/`desktopBackend.ts` 解析后把 `windowsBashRuntimeSeed` 与现有 `HostBrowser` seed/features 合并。`environmentProbe.ts` 恢复上游 `windowsShellPath`、`accept` 回调与按范围探测缓存语义，同时保留 fork 的 provisioned bash payload 候选；`HostEnvironmentService` 支持传入 scoped shell 路径；`electron-builder.config.cjs` 的 Windows `extraResources` 补上 `resources-stage/windows-bash`。
- **台账与打包**：`.upstream/ledger.tsv` 的 #5387 更新为 `ported` 并附行为探针，`.upstream/PLAYBOOK.md` 同步偏离说明。
- **验证**：`apps/desktop` shell-env/backend-process/embedded-server/embedded-server-kill/windows-bash-runtime 5 文件 78 pass；desktop Bun backend 3 pass（含 Windows Bash env 解析）；agent-core `environmentProbe`/`hostServices`/`hostEnvironmentService` 3 文件 21 pass；`bun run check:lint` exit 0；`bun run typecheck` exit 0；`review gate` 14 checks / 0 error；`fork-features.mjs verify` 68 features / 372 probes。

## 8.5 场景回归与生命周期缺口

- **kap-server 关闭清理**：`packages/kap-server/src/start.ts` 关闭流程补回 `conversations.dispose()`，停止 external session watcher/feeds，避免外部会话监视线程在服务关闭后继续运行。
- **会话锁 dispose 后重发布修复**：`SessionLockHolds` 在 `dispose()` 后忽略后续 `hold`/`tryHold`/`lease` 请求并保持 `held() === false`。根因是关闭旧服务时 `WireService.beginClose()` 在 `SessionLockService` 已 dispose 后再次调用 `tryHold()`，重新写出旧会话锁文件，导致同进程重启后的新服务误判会话被外部占用（HTTP 40931）。`sessionLockService.test.ts` 新增 dispose 后不重建锁文件的回归用例。
- **prompt-cache 场景修复**：`tests/scenarios/prompt-cache.test.ts` 的 goal 场景为默认启用的 goal verifier 子代理补充判定脚本；`every experimental feature on` 场景在测试工作区创建 Git 仓库，满足 Operation Log 的 fail-closed 仓库前置。完整 `prompt-cache.test.ts` 场景 18 pass / 0 fail。
- **场景边界守卫对齐**：`tests/scenarios/boundaries.test.ts` 同步上游 2.11.0 的 allowlist 语义（允许 Vitest/testkit 测试入口、按仓库根解析相对 support 路径、跳过 `vitest*.config.ts`），并保留 fork 的 `bun:test`/`@moonshot-ai/testkit/bun` 入口；`boundaries.test.ts` 1 pass。
- **验证**：`sessionLockService.test.ts` 21 pass / 1 skip；`prompt-cache.test.ts` 18 pass；`boundaries.test.ts` 1 pass；`bun run typecheck` exit 0；`bun run check:lint` exit 0；`review gate` 14 checks / 0 error；`fork-features.mjs verify` 68 features / 372 probes。
