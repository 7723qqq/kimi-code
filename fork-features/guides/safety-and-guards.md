# 安全、守卫与质量门（`safety-and-guards`）

本手册记录本 fork 独有的执行守卫、文件恢复、检查点与操作日志能力。

## 1. Completion Guard 完成度守卫 Harness（`completion-guard`）

- **定位**：在 step 启停节点运行完成度检查器、分类器、熔断器、diff 覆盖率门（`diffCoverageGate.ts`）、隐式验证（`implicitVerify.ts`）与 `deltaRedFilter.ts`；按工作区、文件类型和验证结果生成引导（`verifyScope.ts` / `buildStepGuidance`），并用 `PrefixByteHashTracker` 校验冻结前缀。普通编辑在首次修改及达到编辑次数或行数阈值时提醒。验证失败、未执行任何用例和后台验证运行中分别提示；版本、帮助和用例列表查询不算验证，后台结果按工具调用关联。
- **核心组成**：
  - `packages/agent-core-v2/src/features/completionGuard/`（27 文件）
  - CLI 诊断与偏好对导出：`kimi doctor guard`（`apps/kimi-code/src/cli/sub/doctor-guard.ts`）
  - 评测脚本：`scripts/eval-completion-guard.mjs`、`scripts/smoke-completion-guard-live.mjs`
- **更新检查重点**：`index.ts` 的 `completionGuardFeature`、`allSections.ts` 的 `completionGuardConfigSection`、`fullCompactionService.ts` 的联动调用。

## 2. Guardian 工具执行前置评审（`guardian-service`）

- **定位**：独立轻量 LLM 评审服务（`GUARDIAN_REVIEW_MAX_TOKENS = 256`），在高风险工具执行前进行二次评审并发布事件。
- **路径**：`packages/agent-core-v2/src/agent/guardian/guardianService.ts`。

## 3. Test Scope Guard 测试范围守卫（`test-scope-guard`）

- **定位**：识别未收窄的全量测试命令（`bun test`、`bun run test`、`npm test`、`vitest run` 等），注入提醒引导收窄到受影响包或单文件。
- **路径**：`packages/agent-core-v2/src/agent/testScopeGuard/`。

## 4. Progress Tracker 代理进展度量器（`progress-tracker`）

- **定位**：基于 `ToolReceipt` 统计 `exploration` / `verification` / `objective` / `regression` / `churn` / `discriminating` / `debtAge` / `blindMutations` 等指标。
- **路径**：`packages/agent-core-v2/src/agent/progressTrack/`。

## 5. File Capture 文件捕获底层服务（`file-capture`）

- **定位**：破坏性写入前的原始字节捕获原语，返回 `bytes`（含 SHA-256 与 mtime）/ `missing` / `oversize` / `unreadable`，支撑 Checkpoint 与 Snapshot。
- **路径**：`packages/agent-core-v2/src/agent/fileCapture/`。

## 6. Agent Checkpoint 会话回滚检查点（`agent-checkpoint`）

- **定位**：结合 `fileCapture` 与 `conversationUndoParticipants` 记录变更检查点，与 `OperationLog` 协同。
- **路径**：`packages/agent-core-v2/src/agent/checkpoint/checkpointService.ts`。

## 7. File Snapshot 覆盖写入快照与恢复（`file-snapshot`）

- **定位**：每次 `Write` / `Edit` 覆盖写前，把被替换内容按 SHA-256 存入 `~/.kimi-code/store/snapshots/`（上限 4 MiB，不污染 `git status`），并归属到会话、Agent 与时间。
- **入口**：
  - 工具：`snapshot_list`
  - CLI：`kimi snapshot list|restore|agents|prune`（或 `bun run snapshot ...`）
- **路径**：`packages/agent-core-v2/src/features/snapshot/`、`apps/kimi-code/src/cli/v2/snapshot.ts`。

## 8. Operation Log jj 风格操作日志（`operation-log`）

- **定位**：基于隔离 Git plumbing 将前台工具调用记录为不可变的 before/after 仓库视图（tree / HEAD / refs / indexTree / unfinishedOperation），支持 `list` / `undo` / `redo` / `restore`。`/undo` 保持 turn 语义并委托同一服务完成仓库恢复。
- **Flag**：`operation_log`（`KIMI_CODE_EXPERIMENTAL_OPERATION_LOG`，`experimental`）。
- **入口**：TUI `/operation`（别名 `/op`）、KAP `packages/kap-server/src/routes/operations.ts`。
- **路径**：`packages/agent-core-v2/src/features/operationLog/`、`apps/kimi-code/src/tui/commands/operation.ts`。
- **重要提醒**：上游的 stash / checkpoint / fileHistory 恢复都**不等价**于 Operation Log（它们不覆盖完整仓库视图与 `HEAD`/refs）。

## 9. 命令审批摘要、Realpath 安全校验与 OutputPointer（`command-summary-and-realpath`）

- **定位**：工具层安全辅助模块——基于 bash AST 的命令审批风险摘要（`tool/commandSummary.ts`）、符号链接真实路径越界校验（`tool/realpath-access.ts`）、输出尺寸统一格式辅助（`tool/outputPointer.ts`）。

## 10. pi-tui 外部文本终端转义注入清洗（`pi-tui-terminal-sanitize`）

- **定位**：对模型输出、文件内容、MCP 返回与窗口标题执行 C0/C1 控制字符与 OSC 8/0 转义注入清洗。
- **路径**：`packages/pi-tui/src/terminal-sanitize.ts`（接入 `components/markdown.ts`、`terminal.ts`、`terminal-image.ts`）。
- **同步提醒**：升级或对齐 `packages/pi-tui/` 时务必保留该模块与三处调用边。

## 11. Workspace Sandbox 工具执行策略服务（`workspace-sandbox-policy`）

- **定位**：独立于上游 `features/tower/sandbox/` 的工作区级沙箱策略服务，在 `toolExecutor` 执行前按配置拦截越权工具调用。
- **路径**：`packages/agent-core-v2/src/workspace/sandbox/`（`sandbox.ts`、`sandboxPolicyService.ts`）。
- **接线重点**：`index.ts`、`app/config/allSections.ts`、`packages/migration-legacy/src/steps/config.ts`。
