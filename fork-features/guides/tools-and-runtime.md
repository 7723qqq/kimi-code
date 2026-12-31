# 工具、沙箱与运行时（`tools-and-runtime`）

本手册记录本 fork 独有的开发工具、执行沙箱、运行时基础设施与平台启动器。

## 1. Bun ≥ 1.5 唯一工具链与打包引擎（`bun-toolchain`）

- **定位**：全仓使用 Bun 作为包管理（`bun.lock` + hoisted workspace）、脚本运行时、测试执行器（`bun:test`）与原生单文件打包引擎（`bun build --compile` → `apps/kimi-code/scripts/native/build-bun.mjs`）。
- **已退役的上游机制**：`pnpm-workspace.yaml`、`pnpm-lock.yaml`、`.npmrc`、`.nvmrc`、Node SEA 打包链、根目录 vitest 配置（唯一保留 Node 的路径是 `flake.nix` / `nix-build.yml`）。
- **相关脚本**：`scripts/run-tests.mjs`、`scripts/run-package-tests.mjs`、`scripts/run-split-suite.mjs`、`bun run check:bun-entrypoints`。

## 2. Code Graph 隔离代码执行与图谱工具（`code-graph`）

- **定位**：`run_code` 工具的沙箱执行层，使用内存受限子进程（Windows 下带 Job Object 内存上限守卫）替代 Bun 中 `Worker.resourceLimits` 被静默忽略的退化路径。
- **入口**：`tool:run_code`、隐藏子命令 `CODE_SHIM_SUBCOMMAND`、内置 skill `code-graph`。
- **图谱集成**：工作区存在 `graphify-out/graph.json` 时，`run_code` 沙箱内提供只读 `graphify` 对象（`info`、`search`、`node`、`neighbors`、`path`、`affected`、`query`、`god_nodes`、`communities`）。图谱引擎运行在独立 worker 线程（`graphEngineCore.ts` 经 `eval` worker 启动），主线程只做轻量 RPC，实测 204MB 图谱加载期间主线程事件循环滞后 <1ms；worker 内按 mtime+size 与 256MB 字节预算 LRU 缓存（最多 2 条），解析与邻接索引分块异步构建，节点别名/源文件索引首次解析引用时懒加载。
- **内置 Skill**：`skill/code-graph.md` 与 `skill/codeGraphSkill.ts` 提供内置 `code-graph` skill（注册进 `BUILTIN_SKILLS`），指导模型在架构/调用链/影响面问题上优先查图，并说明 `graphify.*` 方法与建图/刷新命令。
- **路径**：`packages/agent-core-v2/src/features/codeGraph/`（图谱逻辑在 `graphRuntime.ts` / `graphEngineCore.ts`）。
- **CI 覆盖**：`ci.yml` 的 `test-code-graph-windows` 专测 Windows Job Object。

## 3. LSP 语言服务器查询工具（`lsp-tool`）

- **定位**：通过 `[lsp]` 配置段连接 stdio 语言服务器，提供 go-to-definition、find-references、implementation 与 hover 查询。
- **Flag**：`lsp`（`KIMI_CODE_EXPERIMENTAL_LSP`，`experimental`）。
- **路径**：`packages/agent-core-v2/src/features/lsp/`（15 文件）。

## 4. Session Query 历史会话检索（`session-query`）

- **定位**：向模型暴露 `session_query` 工具，支持过滤、谱系（lineage）与搜索历史会话（部分记录类型源自 `deepseek-harness` MIT）。
- **路径**：`packages/agent-core-v2/src/features/sessionQuery/`。

## 5. 沙箱化多步 Workflow 引擎（`workflow-engine`）

- **定位**：内置 9 个 JS 工作流模板（`architecture-review` / `bug-triage` / `code-review` / `deep-research` / `migration-planner` / `pr-description` / `refactor-planner` / `security-audit` / `test-generator`），运行在 `workflowSandboxWorker.ts` 中。
- **入口**：`tool:Workflow`、TUI `/workflow`。
- **路径**：`packages/agent-core-v2/src/app/workflow/`、`apps/kimi-code/src/tui/commands/workflow.ts`。

## 6. Prompt Optimizer 运行时与离线评测（`prompt-optimizer`）

- **定位**：
  - 运行时：在输入框用当前模型改写提示词草稿（`features/promptOptimizer/`，Flag `prompt_optimizer`）。
  - 离线工具：`scripts/prompt-optimizer/`（`bun run bench:prompt`、`bench:prompt:prune`、`bench:prompt:compare`、`bench:prompt:4521`、`render-fixture.ts`）。

## 7. Shells 按需供给层（`shell-provision`）

- **定位**：替代上游 #5387 将 Bash 运行时直接打进 Windows 安装包的做法，改由 `_base/execEnv/shellPayload.ts` + `shellProvision.ts` 按需下载与校验。
- **入口**：`kimi shells status|provision|download`（`apps/kimi-code/src/cli/sub/shells.ts`）。

## 8. OpenAI Responses Beta 开关（`openai-responses-beta`）

- **定位**：通过 `openai_responses_beta`（`KIMI_CODE_EXPERIMENTAL_OPENAI_RESPONSES_BETA`）实验性开启后台请求与轮询；同时 fork 在角色匹配上使用家族前缀（`gpt-4.1` / `gpt-5` / `gpt-6` / `o1` / `o3` / `o4-mini`），将 `gpt-6` 内联 system 消息转为 `developer`。
- **路径**：`packages/agent-core-v2/src/llm-adapter/protocol/openaiResponsesBetaFlag.ts`。

## 9. Windows 启动与本地部署脚本（`windows-launchers`）

- `start-native.bat`：经 `bun run dev:cli` 启动 CLI。
- `start-desktop.bat`：构建并启动 Electron 桌面壳（`apps/desktop`）。
- `deploy-local.cmd`：Windows 本地部署辅助脚本。

## 10. 内置 GitHub REST 工具套件（`github-tools`）

- **定位**：内置 **38 个** GitHub 操作工具（仓库/分支/提交/树/Issue/PR/Review/Actions 工作流/Check Runs/Release/搜索等），支持代理与 `[github]` 配置段。
- **路径**：`packages/agent-core-v2/src/agent/tools/github/`。
- **接线重点**：`index.ts` 的 `configSection` / `envOverlay`、`allSections.ts`、`default-tool-approve.ts` 的 `GITHUB_READONLY_TOOL_NAMES`、`profiles.ts`。

## 11. Windows 专用 PowerShell 工具（`powershell-tool`）

- **定位**：独立的内置 PowerShell 工具模块（`packages/agent-core-v2/src/agent/tools/os/powershell/`），直接经 `agent-core-v2/src/index.ts` 注册。

## 12. Windows MSYS2 检测与一次性安装引导（`windows-msys2-prompt`）

- **定位**：检测 MSYS2 bash 可用性，维护一次性提示标记，支持 `winget` 安装 MSYS2 与 `setx` 环境变量切换。
- **路径**：`apps/kimi-code/src/cli/msys2-prompt.ts`、`apps/kimi-code/src/tui/components/dialogs/msys2-prompt.ts`。

## 13. 自动更新环境变量全局禁用开关（`cli-auto-update-optout`）

- **定位**：`KIMI_CODE_NO_AUTO_UPDATE`（及旧别名 `KIMI_CLI_NO_AUTO_UPDATE`）全面禁用检查、下载、提示与启动时换包（迁自 `kimi-cli`）。
- **路径**：`apps/kimi-code/src/cli/update/auto-install.ts`。
