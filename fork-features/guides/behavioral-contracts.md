# 核心行为偏离与模型适配（`behavioral-contracts`）

本手册记录最容易在“合并上游后编译通过、单测全绿、但实际行为悄悄变了”的**隐形核心契约**。完整历史背景亦见 [../../.upstream/PLAYBOOK.md](../../.upstream/PLAYBOOK.md) 的“已知差异”表。

## 1. 实验 Flag 系统四大有意偏离（`flag-system-deviations`）

1. **`wait_for` 保持 `ga` 默认开**：上游是 `experimental`（默认关），照搬会静默关掉存量用户的 WaitFor 工具。
2. **`ga` 尊重显式 config 值**：上游 `evaluate()` 对 `ga` 直接返回 `true`，会让设置页/TUI 开关失效；fork 先看 `configValue`。
3. **`KIMI_CODE_EXPERIMENTAL_FLAG` 可开全部 stage**：上游收窄为只开 `beta`；fork 保留 `master-env` 分支以继续支持非 beta 实验开关。
4. **legacy 扁平 key 双桶迁移 & `exposedIds()` 保留 `ga`**：所有 legacy 扁平 key 均迁入 `cli` 与 `desktop` 双桶（已修复 `58326dcd80` 重新带回 `LEGACY_CLI_ONLY_EXPERIMENTAL_KEYS` 的回归），并保持 `session_started.experimental_flags` 中 `'wait_for'` 的 SDK 契约。

**关联文件**：`packages/agent-core-v2/src/app/flag/flagService.ts`、`packages/agent-core-v2/src/app/flag/experimentalConfig.ts`、`packages/agent-core-v2/src/features/task/tools/task-wait/flag.ts`。

## 2. 内置模型家族精编适配（`model-adaptations-curated`）

- 所有模型家族共享同一份系统提示，不另建运行时注入通道。
- 精编适配文件位于 `packages/agent-core-v2/src/app/agentProfileCatalog/model-adaptations/curated/`：
  - `deepseek.md`
  - `minimax.md`
- 经 `modelAdaptations.ts` 的 `BUILTIN_ADAPTATIONS` 按家族前缀载入 `${model_adaptation_section}`。

## 3. 六条核心行为契约（`core-behavior-contract`）

- `packages/agent-core-v2/src/app/agentProfileCatalog/behaviorContract.ts` 持有全部会话共享的六条核心条款：`authority_and_untrusted_content`、`act_and_verify`、`hardest_first`、`tools_and_repository_context`、`safety_and_scope`、`communication`。
- 配套门禁：`bun run check:prompt-ownership`（`scripts/check-prompt-ownership.mjs`）。
- 提示词文本即行为，删除或改写须视作行为变更评审。

## 4. Loop 与执行生命周期 Fork 语义（`loop-fork-semantics`）

在采纳上游 `packages/core/src/loop` 后，fork 必须保持以下契约：

- **同 turn 内 steer**：steered 消息不拆分新 turn，避免打断 prompt 队列、turn/step 编号与 undo 锚点。
- **`turnScoped` + `bypassMaxSteps` 通知**：默认 mailbox 语义，但 `bypassMaxSteps: true` 的通知（如 repeat breaker handoff）可 adopt 进当前 turn 继续执行。
- **`afterExecute` 全 outcome 触发**：preflight-rejected / synthetic / vetoed 均进入 dedupe，防止绕过 repeat breaker。
- **结构化 `historySafeToCompact`**：避免 turn 结束重建消息对象时误取消后台压缩。
- **`toolPolicy` 按 turn 快照 & provider-visible `input.messages` token 测量**。

## 5. 安全与跨平台兼容有意偏离（`security-and-compat-deviations`）

- **`isSensitivePath` 大小写折叠**：`packages/agent-core-v2/src/features/feedback/codebase/filter.ts` 对路径段与文件名做小写折叠后匹配敏感名单（拦截 `.SSH/`、`ID_RSA`、`SECRET.PEM` 等 Windows/大小写变体），比上游更保守。
- **`add-dir` 双写**：`projectDirsService.ts` 在 `persist: true` 时先更新 workspace registry，再调用 `projectLocalConfigService.ts` 的 `appendAdditionalDir(target.root, dir)` 镜像写入 `local.toml`，保证文档契约与外部工具可见性（`1b77c7d17b` 在迁移 `projects.json` 时改为只写 registry，现已恢复双写并保留 pinned view 与 worktree 隔离）。
- **ACP 终端截断提示**：`packages/acp-server/src/acp-terminal/acpTerminalRunner.ts` 的 `TRUNCATION_NOTICE` 通知客户端 4 MiB 缓冲头部已丢失。
- **Windows SSH 查找**：`apps/desktop/src/main/terminal/manager.ts` 的 `resolveSshExecutable` 依次查 `PATH`、`System32\OpenSSH`、Git。
- **本地 Embedding 服务脚本**：`scripts/local-embedding-server.py`。
