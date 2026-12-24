# Agent 模式与编排（`agent-modes`）

本手册记录本 fork 独有的 Agent 运行模式、多阶段流程与独立验证子系统。

## 1. SuperAgent 常驻事件驱动编排模式（`superagent-mode`）

- **定位**：将 Kimi Code 变成常驻后台、事件驱动的自动化编排器。外部事件（Feishu、GitHub、LocalInbox）经过确定性门控 + 模型评估后转化为 durable ticket；每个 ticket 在独立 worker 会话与 git worktree 中执行。
- **核心组成**：
  - 引擎：`packages/agent-core-v2/src/features/superAgent/`（含 `bunny/`、`core/`、`engine/`、`execution/`、`mode/`、`profiles/`、`prompts/`、`sources/`、`store/`、`tools/`）
  - 守护进程（Rust）：`apps/kimi-code/rust/superagent-host/`（`auth.rs` / `child.rs` / `feishu.rs` / `lease.rs` / `protocol.rs` / `transport.rs`）
  - CLI：`apps/kimi-code/src/cli/sub/superagent/`（`kimi superagent start|status|stop|host|logs`）
  - TUI：`apps/kimi-code/src/tui/commands/superagent.ts`（`/superagent`）
  - KAP：`packages/kap-server/src/routes/superagent.ts`、`packages/kap-server/src/routes/feishu.ts`
  - Flag：`superagent`（`KIMI_CODE_EXPERIMENTAL_SUPERAGENT`，`experimental`，`effectTiming: 'restart'`）
- **更新检查重点**：
  - `packages/agent-core-v2/src/index.ts` 中 `superAgentFeature` side-effect import 是否仍在。
  - `agent/modeMutex/modeMutexService.ts` 的模式互斥是否仍包含 superagent。
  - `apps/kimi-code/rust/Cargo.toml` 对应的 CI job `superagent-host` 是否仍通过。

## 2. Spec 模式与 Spec Run 验证流水线（`spec-mode-and-run`）

- **定位**：契约驱动开发体系。与临时 plan 不同，Spec 产物（`requirements.md` / `design.md` / `tasks.md` / `progress.md` 等）提交在 `specs/<id>/` 下随代码演进。
- **核心组成**：
  - `packages/agent-core-v2/src/features/spec/`（53 文件，含 `run/` 下的 `specVerifier`、`specAcceptanceLint`、`specTaskGraph`、`specVerifierCommandGuard`）
  - 4 个工具：`EnterSpecMode`、`ExitSpecMode`、`SpecSubmitForReview`、`SpecRequestInstall`
  - TUI：`/spec`（`idle-only`）
  - CLI：`spec-install-check`（`apps/kimi-code/src/cli/sub/spec-install-check.ts`）
- **更新检查重点**：`specFeature` 在 `index.ts` 的注册、`modeMutexService.ts`、`allSections.ts` 的 configSection。

## 3. hello-world 七阶段开发流程（`hello-world-mode`）

- **定位**：轻量 7 阶段门禁流程（`requirements → design → implement → test → review → docs → deliver`），产物落在 `specs/<id>/`。
- **关键路径**：`packages/agent-core-v2/src/features/helloWorld/`、`apps/kimi-code/src/tui/commands/hello-world.ts`、`docs/{zh,en}/guides/hello-world.md`。
- **更新检查重点**：`HELLO_WORLD_STAGES`、`registry.ts` 中 `name: 'hello-world'`、`dispatch.ts` 中 `case 'hello-world':`。

## 4. Persistent 长程持久化运行模式（`persistent-mode`）

- **定位**：为超长任务提供 24 小时 deadline 与 12 小时 renewal 的持久化状态与 reminder 注入（含压缩时保留）。
- **关键路径**：`packages/agent-core-v2/src/features/persistent/`、`agent/fullCompaction/compactionUtils.ts`。

## 5. Advisor 顾问咨询模式（`advisor-mode`）

- **定位**：主 Agent 在回合内可通过 `advisor` 工具向顾问模型咨询（超时 5 分钟、每轮最多 6 次、独立 transcript）。
- **入口**：`tool:advisor`、`/advisor [on|off|status]`。
- **关键路径**：`packages/agent-core-v2/src/features/advisor/`。

## 6. Unrestricted 无限制模式覆盖层（`unrestricted-mode`）

- **定位**：通过 `/unrestricted` 启用 `UNRESTRICTED_OVERLAY_TEXT`，在行为契约渲染时将 `safety_and_scope` 条款标记为 `intentionally_omitted`，同时明确保留执行层危险命令确认护栏。
- **关键路径**：`packages/agent-core-v2/src/app/agentProfileCatalog/behaviorContract.ts`、`apps/kimi-code/src/tui/commands/{registry,dispatch}.ts`。

## 7. 草稿自动审查（`draft-review`）

- **定位**：在 `ExitPlanMode` 与 `ExitSpecMode` 退出时调用独立 `reviewerProfile` 对方案进行结构化审查。
- **关键路径**：`packages/agent-core-v2/src/features/draftReview/`。
- **注意**：上游改动 `exitPlanModeTool.ts` 时最易静默摘掉 `draftReview` 调用边！

## 8. 外部子 Agent 后端（`subagent-backends`）

- **定位**：让 `Agent` 工具可调用外部 CLI（`claude-code`、`codex`、`acp`）替代进程内子 Agent。
- **Flag**：`subagent_backends`（`KIMI_CODE_EXPERIMENTAL_SUBAGENT_BACKENDS`）。
- **关键路径**：`packages/agent-core-v2/src/features/subagent/session/backend/`。
- **冲突面**：上游已将 `subagent` 目录迁至 `features/subagent/`，对齐目录结构时务必完整迁入 `backend/` 子目录。

## 9. Goal 独立只读验证子 Agent 与 Judge 接线（`goal-subagent-verifier`）

- **定位**：以只读 `goal-verifier` 子 Agent 在工作区实证检查 Goal 完成条件（而非仅看 transcript）。
- **Flag**：`goal_subagent_verifier`（`KIMI_CODE_EXPERIMENTAL_GOAL_SUBAGENT_VERIFIER`，**`ga`** 默认开）。
- **强制守卫**：历史上曾两次在重构中被误删接线导致静默失效！现在由 `tools/review/src/checks/goal_judge_wiring.zig` 与 `test/features/goal/goalJudgeWiring.test.ts` 双重锁死。

## 10. Goal 队列与 6 态状态机投影（`goal-queue-and-6state`）

- **定位**：KAP 层提供 Goal 队列 REST 管理（`routes/goalQueue.ts`）；同时上游已将 goal status 收窄为 4 态，fork 保留 6 态并在 `packages/kap-server/src/transport/ws/v1/agentState.ts` 中将 `budget_limited`/`usage_limited` 映射为客户端兼容的 `blocked`。
