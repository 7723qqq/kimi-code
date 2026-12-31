# Fork 独有功能总索引（自动生成）

> 本文件由 `bun scripts/fork-features.mjs render` 从 [catalog.json](catalog.json) 自动生成，请勿手工直接编辑。
> 每次合并上游或重构后，运行 `bun scripts/fork-features.mjs verify` 可在数秒内验证全部探针。

## 总览

| 指标 | 数值 |
| --- | ---: |
| 登记独有功能总数 | 68 |
| 可执行验证探针总数 | 383 |
| 风险分级（critical / high / medium / low） | 14 / 38 / 14 / 2 |
| 状态分布 | active: 52 · experimental: 10 · retained-deviation: 6 |
| 权威数据源 | `fork-features/catalog.json` |

## 分类导航

| 分类 | 数量 | 专题手册 | 说明 |
| --- | ---: | --- | --- |
| [`agent-modes`](#agent-modes) Agent 模式与编排 | 10 | [guides/agent-modes.md](guides/agent-modes.md) | 独立于上游的多阶段流程、常驻编排、顾问咨询、外部子 Agent 与 Goal 验证模式。 |
| [`memory-and-context`](#memory-and-context) 记忆、知识与上下文工程 | 9 | [guides/memory-and-context.md](guides/memory-and-context.md) | 联想记忆、Git 确定性记忆、项目记忆、知识库、微压缩、媒体投影与返回塑形系统。 |
| [`safety-and-guards`](#safety-and-guards) 安全、守卫与质量门 | 11 | [guides/safety-and-guards.md](guides/safety-and-guards.md) | 完成度守卫、工具前评审、测试范围守卫、进展跟踪、文件快照、检查点与 jj 风格操作日志。 |
| [`tools-and-runtime`](#tools-and-runtime) 工具、沙箱与运行时 | 14 | [guides/tools-and-runtime.md](guides/tools-and-runtime.md) | 隔离代码执行、LSP、会话检索、沙箱工作流、Shell 按需供给、Prompt 优化器、Bun 工具链与 Windows 启动器。 |
| [`ui-and-i18n`](#ui-and-i18n) 多语言、CLI/TUI/KAP 与桌面独有面 | 11 | [guides/ui-and-i18n.md](guides/ui-and-i18n.md) | 中英双语 i18n、独有 Slash/CLI/KAP 接口、内置工具可配置清单、Transcript 包与桌面端保留能力。 |
| [`behavioral-contracts`](#behavioral-contracts) 核心行为偏离与模型适配 | 5 | [guides/behavioral-contracts.md](guides/behavioral-contracts.md) | 实验 Flag 系统有意偏离、DeepSeek/MiniMax 精编适配、六条核心契约与 Loop 执行语义保留。 |
| [`repo-infrastructure`](#repo-infrastructure) 仓库治理与自研工具链 | 8 | [guides/repo-infrastructure.md](guides/repo-infrastructure.md) | 上游对齐台账、Zig 结构审查器、Bun 迁移审计、零注释/反空壳门禁、CI 与专家提示词库。 |

## 实验 Flag 速查表

| Flag ID | 环境变量 | 默认阶段 | 功能 ID |
| --- | --- | --- | --- |
| `goal_subagent_verifier` | `KIMI_CODE_EXPERIMENTAL_GOAL_SUBAGENT_VERIFIER` | ga | `goal-subagent-verifier` |
| `subagent_backends` | `KIMI_CODE_EXPERIMENTAL_SUBAGENT_BACKENDS` | experimental | `subagent-backends` |
| `superagent` | `KIMI_CODE_EXPERIMENTAL_SUPERAGENT` | experimental | `superagent-mode` |
| `associative_memory` | `KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY` | experimental | `associative-memory` |
| `git_memory` | `KIMI_CODE_EXPERIMENTAL_GIT_MEMORY` | experimental | `git-memory` |
| `micro_compaction` | `KIMI_CODE_EXPERIMENTAL_MICRO_COMPACTION` | experimental | `micro-compaction` |
| `operation_log` | `KIMI_CODE_EXPERIMENTAL_OPERATION_LOG` | experimental | `operation-log` |
| `lsp` | `KIMI_CODE_EXPERIMENTAL_LSP` | experimental | `lsp-tool` |
| `openai_responses_beta` | `KIMI_CODE_EXPERIMENTAL_OPENAI_RESPONSES_BETA` | experimental | `openai-responses-beta` |
| `prompt_optimizer` | `KIMI_CODE_EXPERIMENTAL_PROMPT_OPTIMIZER` | experimental | `prompt-optimizer` |

## agent-modes

**Agent 模式与编排** · 共 10 项 · 详见 [guides/agent-modes.md](guides/agent-modes.md)

| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |
| --- | --- | --- | --- | --- | ---: | --- |
| `advisor-mode` | Advisor 顾问咨询模式 | P1 high | active | `tool:advisor`, `tui:/advisor` | 6 | 提供独立 advisor 工具与 /advisor 命令，主 Agent 可在回合内向顾问模型发起最长 5 分钟、每轮最多 6 次的咨询并保留独立 transcript。 |
| `draft-review` | 计划与规格草稿自动审查 | P2 medium | active | `ExitPlanMode hook`, `ExitSpecMode hook` | 5 | 在 ExitPlanMode 与 ExitSpecMode 退出前调用独立 reviewer profile 审查 scope/requirements/design/tasks/risk/verification/investigation。 |
| `goal-queue-and-6state` | Goal 队列与 6 态状态机投影 | P1 high | active | `kap:routes/goalQueue.ts` | 5 | 在 KAP 侧提供 Goal 队列 REST CRUD 与移动/恢复接口，并将 fork 6 态中的 budget_limited/usage_limited 投影为客户端兼容的 blocked。 |
| `goal-subagent-verifier` | Goal 独立只读验证子 Agent 与 Judge 接线 | P0 critical | active | flag:`goal_subagent_verifier`, `profile:goal-verifier`, `flag:goal_subagent_verifier` | 6 | 通过隔离只读子 Agent（goal-verifier profile）在工作区内实证判定 Goal 完成条件，并由 tools/review 的 goal-judge-wiring 检查守护注册与双端调用边。 |
| `hello-world-mode` | hello-world 七阶段开发流程模式 | P1 high | active | `tui:/hello-world` | 6 | 以 requirements → design → implement → test → review → docs → deliver 七个阶段推进带证据门禁的开发 run，产物落在 specs/<id>/。 |
| `persistent-mode` | Persistent 长程持久化运行模式 | P1 high | active | `feature:persistent` | 4 | 提供 24 小时 deadline / 12 小时 renewal 周期的持久化长程任务状态与 reminder 注入。 |
| `spec-mode-and-run` | Spec 模式与 Spec Run 验证流水线 | P0 critical | active | `tui:/spec`, `cli:spec-install-check`, `tool:EnterSpecMode` | 7 | 规格契约驱动开发体系（requirements/design/tasks/ledger/scopeMatrix/referenceMatrix/codeGate/acceptanceLint/taskGraph 与独立 specVerifier），含 4 个内置工具与 /spec 命令。 |
| `subagent-backends` | 外部子 Agent 后端（Claude Code / Codex / ACP） | P1 high | experimental | flag:`subagent_backends`, `flag:subagent_backends` | 5 | 为 Agent 工具提供可插拔外部 CLI 子 Agent 后端（claude-code、codex、acp），替代进程内子 Agent 执行。 |
| `superagent-mode` | SuperAgent 常驻事件驱动编排模式 | P0 critical | experimental | flag:`superagent`, `flag:superagent`, `tui:/superagent`, `cli:kimi superagent start\|status\|stop\|host\|logs` | 9 | 常驻事件驱动 Agent 系统：外部事件（Feishu/GitHub/LocalInbox）经确定性门控与模型评估转为 durable ticket，每个 ticket 在独立 worker 会话与 git worktree 中执行，并配套 Rust superagent-host 守护进程。 |
| `unrestricted-mode` | Unrestricted 无限制模式覆盖层 | P1 high | active | `tui:/unrestricted` | 3 | 通过 /unrestricted 切换行为契约覆盖层（UNRESTRICTED_OVERLAY_TEXT），挂起 safety_and_scope 条款，同时保留执行层危险命令确认护栏。 |

## memory-and-context

**记忆、知识与上下文工程** · 共 9 项 · 详见 [guides/memory-and-context.md](guides/memory-and-context.md)

| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |
| --- | --- | --- | --- | --- | ---: | --- |
| `agent-knowledge` | 结构化工程知识库与自动学习注入 | P1 high | active | `tool:Knowledge` | 4 | 基于 SQLite 存储 coding-style/pitfall/architecture/workflow 四类工程知识条目，支持 AI 自动学习、检索与注入（Knowledge 工具）。 |
| `associative-memory` | Associative Memory 联想记忆图谱 | P1 high | experimental | flag:`associative_memory`, `flag:associative_memory`, `tool:MemoryGraph` | 4 | 将经验编码为原子并学习加权联想关系，包含激活扩散、衰减、去重、Energy Reranker、元认知与规则提案，提供 MemoryGraph 工具。 |
| `context-projector` | Context Projector 媒体与请求体投影器 | P1 high | active | `service:IAgentContextProjectorService` | 3 | 管理出站请求中的媒体降级/驱逐策略（保留最近 N 份媒体）与 requestSize 计算，稳定前缀与上下文预算。 |
| `git-memory` | Git Memory 确定性历史记忆管线 | P1 high | experimental | flag:`git_memory`, `flag:git_memory`, `tool:repo_map`, `gate:bun run check:git-memory` | 4 | 零 LLM 依赖地从本地 Git 历史提取结构化事实与 repo-map 工具并注入上下文，受 check:git-memory 静态导入禁令保护。 |
| `micro-compaction` | Micro Compaction 缓存未命中微压缩 | P2 medium | experimental | flag:`micro_compaction`, `flag:micro_compaction`, `service:IAgentMicroCompactionService` | 3 | 在 prompt-cache 未命中后将出站请求中旧的超大工具结果替换为占位标记，缩短重建前缀长度。 |
| `project-memory` | Project Memory 项目记忆存储与工具 | P1 high | active | `tool:Memory` | 4 | 基于 node:sqlite（memory.sqlite）的项目级持久记忆仓库，支持定期 reconcile 与 Memory 工具读写检索。 |
| `return-shaping` | Return Shaping 返回塑形与 Epoch 蒸馏 | P1 high | active | `module:features/returnShaping` | 4 | 记录 read/verify/search/edit 回执、FactCard、前缀哈希、脱敏、Epoch 调度与记忆桥接，服务于 CompletionGuard 与 AssociativeMemory。 |
| `sqlite-lockfile-textindex` | SQLite 替代层：文件锁与全文分词原语 | P1 high | active | `module:_base/lockfile`, `module:_base/textIndex` | 4 | 删除 minidb 后用于支撑 node:sqlite 记忆库/知识库/会话索引的底层原语：_base/lockfile（含 renameReplace/serialize）与 _base/textIndex/tokenize。 |
| `tool-result-truncation` | 模型侧工具结果截断与 Spill 保护 | P2 medium | active | `service:IAgentToolResultTruncationService` | 2 | 在送入模型前截断超大工具结果并识别 spill 文件与 wire journal 路径。 |

## safety-and-guards

**安全、守卫与质量门** · 共 11 项 · 详见 [guides/safety-and-guards.md](guides/safety-and-guards.md)

| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |
| --- | --- | --- | --- | --- | ---: | --- |
| `agent-checkpoint` | Agent 文件回滚检查点服务 | P1 high | active | `service:IAgentCheckpointService` | 2 | 结合 fileCapture 与对话 undo participant 记录文件变更检查点，并与 OperationLog 协同支持状态恢复。 |
| `command-summary-and-realpath` | 命令审批摘要、Realpath 安全校验与 OutputPointer | P1 high | active | `tool/commandSummary.ts`, `tool/realpath-access.ts`, `tool/outputPointer.ts` | 9 | 在工具执行层提供基于 bash AST 的风险摘要（commandSummary.ts）、符号链接真实路径越界校验（realpath-access.ts）与统一输出大小格式辅助（outputPointer.ts）。 |
| `completion-guard` | Completion Guard 完成度守卫 Harness | P0 critical | active | `cli:kimi doctor guard`, `script:scripts/eval-completion-guard.mjs` | 5 | 在 step 启停处运行检查器、分类器、熔断器、diff 覆盖率门、隐式验证与 delta red 过滤，并提供偏好对导出及 kimi doctor guard 诊断。 |
| `file-capture` | 破坏性写入前文件捕获底层服务 | P1 high | active | `service:IAgentFileCaptureService` | 2 | 在写入前读取原始字节并计算 SHA-256、mtime 与大小上限状态，为 Checkpoint 与 Snapshot 提供原子底层原语。 |
| `file-snapshot` | 覆盖写入文件快照与恢复系统 | P1 high | active | `tool:snapshot_list`, `cli:kimi snapshot list\|restore\|agents\|prune`, `bun run snapshot` | 4 | Write/Edit 覆盖写前将旧内容按 SHA-256 存至 ~/.kimi-code/store/snapshots/（上限 4 MiB），配套 snapshot_list 工具与 kimi snapshot 命令。 |
| `guardian-service` | Guardian 工具执行前置评审服务 | P1 high | active | `service:guardianService` | 3 | 在工具执行前发起独立轻量 LLM 评审请求（maxTokens=256），记录 Guardian 评审事件。 |
| `operation-log` | Operation Log 操作日志与仓库视图恢复 | P0 critical | experimental | flag:`operation_log`, `flag:operation_log`, `tui:/operation (/op)`, `kap:routes/operations.ts` | 7 | 基于隔离 Git plumbing 的 jj 风格操作历史，将前台工具调用记录为不可变 before/after 仓库视图，支持 list/undo/redo/restore，/undo 委托同一服务。 |
| `pi-tui-terminal-sanitize` | pi-tui 外部文本终端转义注入清洗 | P1 high | active | `module:pi-tui/terminal-sanitize.ts` | 4 | 清洗模型输出、文件内容、MCP 结果与标题中的 C0/C1 控制字符及恶意 OSC 8/0 转义序列，防止终端注入攻击（已接入 markdown/terminal/terminal-image）。 |
| `progress-tracker` | Progress Tracker 代理进展度量器 | P2 medium | active | `service:progressTrackerService` | 2 | 基于 ToolReceipt 统计 exploration/verification/objective/regression/churn/blindMutations 等进展指标，辅助诊断空转。 |
| `test-scope-guard` | Test Scope Guard 全量测试拦截提醒 | P2 medium | active | `service:testScopeGuardService` | 3 | 检测未收窄的 bun test / npm test / vitest run 等全量命令并注入提示引导收窄到受影响包或单文件。 |
| `workspace-sandbox-policy` | Workspace Sandbox 工具执行策略服务 | P1 high | active | `service:ISandboxPolicyService` | 5 | 独立于上游 features/tower/sandbox 的工作区级沙箱策略服务，在 toolExecutor 执行前按 config 拦截越权工具调用（Wired in index.ts、allSections.ts 与 migration-legacy）。 |

## tools-and-runtime

**工具、沙箱与运行时** · 共 14 项 · 详见 [guides/tools-and-runtime.md](guides/tools-and-runtime.md)

| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |
| --- | --- | --- | --- | --- | ---: | --- |
| `bun-toolchain` | Bun ≥ 1.5 唯一工具链与单文件打包引擎 | P0 critical | active | `bun.lock`, `bunfig.toml`, `apps/kimi-code/scripts/native/build-bun.mjs` | 7 | 全仓使用 Bun 作为包管理、运行时、测试 runner 与原生单文件打包引擎（build-bun.mjs），彻底退役 pnpm、Node SEA 与 vitest 根配置。 |
| `cli-auto-update-optout` | 自动更新环境变量全局禁用开关 | P2 medium | active | `env:KIMI_CODE_NO_AUTO_UPDATE`, `env:KIMI_CLI_NO_AUTO_UPDATE` | 5 | 通过 KIMI_CODE_NO_AUTO_UPDATE（或旧别名 KIMI_CLI_NO_AUTO_UPDATE）完全关闭自动检查、后台下载、提示与启动时换包（迁自 kimi-cli）。 |
| `code-graph` | Code Graph 隔离代码执行与图谱工具（run_code） | P1 high | active | `tool:run_code`, `cli-hidden:code-shim`, `graph:graphify-out/graph.json` | 15 | 通过内存受限子进程（含 Windows Job Object 守卫）与隐藏 code-shim 子命令执行 run_code 工具，替代存在 resourceLimits 退化问题的 Worker 路径；工作区存在 graphify-out/graph.json 时，沙箱内提供只读 graphify 图谱查询对象（搜索/节点/邻居/路径/影响面/社区/god nodes），宿主经 worker 线程运行图谱引擎（主线程仅轻量 RPC），worker 内分块异步解析并以 mtime+size、256MB 字节预算 LRU 缓存，别名/源文件索引懒加载；同时内置 code-graph skill 指导模型何时与如何查图。 |
| `edge-coprocessor` | Edge Co-Processor 本地小模型异构协处理器（NPU/GPU/CUDA） | P1 high | experimental | `cli:kimi edge start\|stop\|status`, `tui:/edge`, `env:KIMI_CODE_EDGE_LLM_ENABLED` | 30 | 基于 Intel NPU（bge-small-zh / bge-reranker-base / mode-a-4head-v6）与 Spark-X2.6-4B GPU（HTTP Sidecar、进程内 N-API kimi_edge_native.node 与独立 rust/spark-cuda）提供 Mode A 校准决策、Mode B 有界短生成、WinRT OCR VisionDigest 与空闲显存回收，并接入 associativeMemory、microCompaction、contextProjector、completionGuard、draftReview、promptOptimizer、guardian、sessionTitle、toolSelect 与 knowledgeLearner。 |
| `github-tools` | 内置 GitHub REST 工具套件（38 项工具） | P1 high | active | `tool:GitHubGetRepo`, `tool:GitHubCreatePR`, `tool:GitHubMergePR` | 5 | 内置 38 个 GitHub 操作工具（仓库、分支、提交、树、Issue、PR、Review、Actions 工作流、Check Runs、Release、代码搜索等），支持代理与 configSection。 |
| `lsp-tool` | LSP 语言服务器查询工具 | P1 high | experimental | flag:`lsp`, `flag:lsp`, `tool:lsp` | 4 | 通过 [lsp] 配置连接 stdio 语言服务器，为模型提供 go-to-definition、find-references、implementation 与 hover 查询（lsp 工具）。 |
| `openai-responses-beta` | OpenAI Responses API Beta 开关与家族前缀角色匹配 | P2 medium | experimental | flag:`openai_responses_beta`, `flag:openai_responses_beta` | 4 | 实验性启用 OpenAI Responses 后台请求与轮询；同时 fork 使用家族前缀（gpt-4.1/gpt-5/gpt-6/o1/o3/o4-mini）将内联 system 转为 developer。 |
| `powershell-tool` | Windows 专用 PowerShell 内置工具 | P1 high | active | `tool:PowerShell` | 2 | 提供原生 PowerShell 工具模块（独立于 Bash 工具），直接由 agent-core-v2/src/index.ts 导出与注册。 |
| `prompt-optimizer` | Prompt Optimizer 运行时改写与离线评测工具 | P1 high | experimental | flag:`prompt_optimizer`, `flag:prompt_optimizer`, `bun run bench:prompt`, `bun run bench:prompt:prune` | 5 | 支持在输入框通过当前模型改写提示词草稿，并配套离线 scripts/prompt-optimizer（bench/prune/render-fixture/4521 对比）。 |
| `session-query` | Session Query 历史会话检索工具 | P1 high | active | `tool:session_query` | 3 | 为模型提供 session_query 工具以按条件、谱系（lineage）与全文检索历史会话记录（部分类型源自 deepseek-harness MIT）。 |
| `shell-provision` | Shells 按需供给层（替代内置 Bash 安装包） | P1 high | active | `cli:kimi shells status\|provision\|download` | 4 | 替代上游 #5387 将 Bash 打进 Windows 安装包的方案，改为按需检查/下载/供给（kimi shells status\|provision\|download）。 |
| `windows-launchers` | Windows 一键启动与本地部署脚本 | P2 medium | active | `start-native.bat`, `start-desktop.bat`, `deploy-local.cmd` | 5 | 提供 start-native.bat（经 dev:cli 启动 CLI）、start-desktop.bat（构建并启动 Electron 桌面壳）与 deploy-local.cmd。 |
| `windows-msys2-prompt` | Windows MSYS2 检测与一次性安装引导 | P2 medium | active | `cli/msys2-prompt.ts`, `tui/dialogs/msys2-prompt.ts` | 4 | 在 Windows 上检测 MSYS2 bash 可用性，维护一次性提示标记，并支持通过 winget 安装 MSYS2 与设置用户级环境变量（CLI + TUI 弹窗）。 |
| `workflow-engine` | 沙箱化多步 Workflow 工作流引擎 | P1 high | active | `tool:Workflow`, `tui:/workflow` | 5 | 内置 9 个 JS 工作流模板（architecture-review / bug-triage / code-review / deep-research / migration-planner / pr-description / refactor-planner / security-audit / test-generator），提供 Workflow 工具与 /workflow 命令。 |

## ui-and-i18n

**多语言、CLI/TUI/KAP 与桌面独有面** · 共 11 项 · 详见 [guides/ui-and-i18n.md](guides/ui-and-i18n.md)

| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |
| --- | --- | --- | --- | --- | ---: | --- |
| `desktop-app-shared-packages` | 桌面与 Web 共享前端包层（app-* / runtime-shared） | P2 medium | active | `packages/app-client/`, `packages/app-core/`, `packages/app-components/` | 7 | 维护 apps/desktop 所需的 7 个 Vue/Web 共享包（app-client/components/composer/core/i18n/markdown/ui）与 runtime-shared（上游 main 分支未内嵌这些包）。 |
| `desktop-bun-sidecar-backend` | 桌面端独立 Bun Sidecar KAP 后端与内置浏览器代理 | P0 critical | retained-deviation | `apps/desktop/src/backend/entry.ts`, `apps/desktop/src/backend/desktopBackend.ts` | 6 | 区别于上游在 Electron main 进程启动 KAP 后端与浏览器代理的做法，fork 将 KAP 后端（desktopBackend/entry）运行在独立 Bun sidecar 进程 apps/desktop/src/backend/ 中；浏览器模块已对齐上游 main/browser 路径，由 sidecar 加载。 |
| `desktop-default-settings-5644` | 桌面默认模型/思考强度/权限/计划模式设置保留 | P2 medium | retained-deviation | `SettingsDialog.vue:defaultThinkingAvailability`, `permissionsStore:noteDaemonDefaultWriteInitiated` | 3 | 未跟随上游 #5644 删除桌面设置里的默认模型（含思考强度控件）、默认权限模式与默认计划模式，并保留守护进程默认值写入对账机制。 |
| `fork-cli-commands` | Fork 独有 CLI 子命令集 | P1 high | active | `cli:provider`, `cli:doctor`, `cli:shells` | 6 | 相较上游新增/拆分的 CLI 子命令：provider、doctor (guard/path/config/tui)、shells、snapshot、superagent、spec-install-check。 |
| `fork-kap-routes` | Fork 独有 KAP REST 路由集 | P1 high | active | `packages/kap-server/src/routes/` | 22 | 维护 11 个上游主线不存在的 KAP 路由模块：cron、feishu、goalQueue、locale、mcpManagement、operations、sessionImport、sessionRuntime、superagent、toolCatalog、transcript。 |
| `fork-slash-commands` | Fork 独有 TUI Slash 命令集（10 项） | P1 high | active | `tui:/advisor`, `tui:/clipboard`, `tui:/cron` | 12 | 相较上游多出的 10 个内置 Slash 命令：/advisor、/clipboard、/cron、/experiments（上游改名 /lab）、/hello-world、/operation、/spec、/superagent、/unrestricted、/workflow。 |
| `i18n-bilingual` | 全端中英双语 i18n 国际化体系 | P0 critical | active | `tui:/settings (locale)`, `kap:routes/locale.ts` | 11 | 覆盖 CLI/TUI/引擎/KAP/桌面/Web/VS Code 宿主与 webview/Vis 的完整中英双语架构，配套 5 项 CI 门禁与 locale REST 接口。 |
| `rust-desktop-port` | Rust 桌面端移植工程与对齐账本 | P3 low | active | `rust/ALIGNMENT.md`, `rust/desktop/` | 3 | 独立的 rust/desktop 桌面端移植实验工程及其对齐进度账本 rust/ALIGNMENT.md。 |
| `tool-catalog-5351` | 内置工具可配置清单（保留 #5351） | P1 high | retained-deviation | `kap:routes/toolCatalog.ts` | 3 | 未跟随上游 #5489 回退 #5351，将 27 项用户可配置内置工具集中收敛于 kap-server/src/routes/toolCatalog.ts，保留桌面/Web 工具开关体验。 |
| `transcript-package` | Transcript 同构渲染数据层包（@moonshot-ai/transcript） | P1 high | active | `package:@moonshot-ai/transcript`, `kap:routes/transcript.ts` | 3 | 纯 TS 浏览器安全包（零注释区）：提供 L1 Agent 存储、L2 幂等操作、L3 粒度订阅、L4 框架无关视图注册与分页。 |
| `tui-fork-dialogs-and-hud` | Fork 独有 TUI 对话框与活动 HUD 集合 | P1 high | active | `tui/dialogs/*`, `tui/controllers/*` | 15 | 支撑双语切换、工具结果 Markdown 渲染偏好、Coding Plan 配置、后台任务迷你面板、Completion Guard 设置、Prompt 优化器、SuperAgent 控制台与草稿审查活动的 TUI 界面层。 |

## behavioral-contracts

**核心行为偏离与模型适配** · 共 5 项 · 详见 [guides/behavioral-contracts.md](guides/behavioral-contracts.md)

| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |
| --- | --- | --- | --- | --- | ---: | --- |
| `core-behavior-contract` | 六条核心行为契约与 Prompt 所有权门禁 | P0 critical | active | `gate:bun run check:prompt-ownership` | 5 | 在单一系统提示内通过 behaviorContract.ts 维护六条核心行为条款（含 hardest_first，所有模型家族共享），并由 check:prompt-ownership 校验文档与代码归属。 |
| `flag-system-deviations` | 实验 Flag 系统三处有意偏离 | P0 critical | retained-deviation | `env:KIMI_CODE_EXPERIMENTAL_FLAG` | 3 | 保留 3 项与上游不同的 Flag 语义：ga 尊重显式 config 值、KIMI_CODE_EXPERIMENTAL_FLAG 可开非 beta stage、legacy 扁平 key 双桶迁移（已修复 58326dcd80 回归）且 exposedIds() 保留 ga；wait_for 已随上游 2.11 退役为 legacy-only。 |
| `loop-fork-semantics` | Loop 与执行生命周期 Fork 语义保留 | P0 critical | retained-deviation | `agent/loop/loopService.ts`, `features/compaction/compactionUtils.ts` | 4 | 在采纳上游 core loop 基础上保留关键契约：同 turn 内 steer、turnScoped + bypassMaxSteps 通知、afterExecute 全 outcome 触发、结构化 historySafeToCompact、provider-visible token 测量等。 |
| `model-adaptations-curated` | 内置模型家族精编适配（DeepSeek / MiniMax） | P0 critical | active | `module:modelAdaptations.ts` | 4 | 在同一系统提示内通过 ${model_adaptation_section} 按家族前缀注入 curated/deepseek.md 与 curated/minimax.md 指导。 |
| `security-and-compat-deviations` | 安全与跨平台兼容有意偏离集 | P1 high | retained-deviation | `isSensitivePath`, `appendAdditionalDir`, `TRUNCATION_NOTICE` | 6 | 集中守护多项易被上游覆盖的修复：isSensitivePath 大小写折叠、add-dir 双写 local.toml、ACP 终端 4 MiB 截断提示 TRUNCATION_NOTICE、Windows resolveSshExecutable、local-embedding-server.py。 |

## repo-infrastructure

**仓库治理与自研工具链** · 共 8 项 · 详见 [guides/repo-infrastructure.md](guides/repo-infrastructure.md)

| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |
| --- | --- | --- | --- | --- | ---: | --- |
| `anti-shell-and-no-comments` | 零注释区与反空壳代码门禁 | P1 high | active | `gate:bun run check:no-comments`, `gate:bun scripts/checks/anti-shell.mjs` | 6 | 强制 agent-core-v2 / kap-server / transcript 保持零注释，并用 anti-shell 拦截 TODO/空函数体/静默 _ 参数/抑制注释，外加 service-naming 与 status-surface-i18n。 |
| `bun-migrate-toolkit` | Node → Bun 兼容与性能审计工具集 | P2 medium | active | `tools/bun-migrate/` | 4 | 枚举 Node 与 Bun API 差异、签名、常量与错误形态，支撑 bun-native / bun-gap 规则与基准数据。 |
| `feature-registry-assembly` | 去中心化 Feature 注册与装配机制 | P1 high | active | `registerFeature`, `FeatureAssemblyService` | 4 | 通过 registerFeature() 与 FeatureAssemblyService 在 App 启动时自动装配全部 fork 独有 Feature 单元。 |
| `fork-ci-workflows` | Fork 专属 CI 与原生发布工作流 | P2 medium | active | `.github/workflows/codeql.yml`, `.github/workflows/release-native.yml` | 3 | 维护上游主线不含的 codeql.yml 与 release-native.yml（六平台 Bun 单文件打包发布）。 |
| `kap-guistore-and-product-cache-hint` | KAP GuiStore 与 Product Cache-Hint 契约 | P2 medium | active | `service:IGuiStoreService`, `packages/product/src/cache-hint` | 4 | 保留 packages/product/package.json 导出的 ./cache-hint 子路径契约，以及 kap-server 的 GuiStoreService（当前仓内无生产调用方，属未接线遗留模块）。 |
| `upstream-sync-ledger` | Upstream Sync Ledger 上游对齐台账与漂移分析 | P0 critical | active | `bun scripts/upstream-ledger.mjs`, `bun run upstream:drift` | 7 | 追踪上游每条 PR/提交的搬运判定与可执行探针（ledger.tsv / release-ledger.tsv / PLAYBOOK.md / issues.tsv），与本 fork-features 库互补。 |
| `workbuddy-experts-library` | WorkBuddy 专家提示词库 | P3 low | active | `workbuddy-agents-all/INDEX.md`, `workbuddy-agents-all/catalog.json` | 3 | 本地归档的 WorkBuddy 专家 Agent 提示词集合（444 个文件，含 catalog.json 与 INDEX.md），配套 .agents/skills/workbuddy-expert。 |
| `zig-structural-review` | Zig 静态结构审查工具（tools/review） | P0 critical | active | `tools/review/zig-out/bin/review` | 7 | 7 秒扫遍全仓的 14 项结构级检查（含 gate-wiring、ci-coverage、stale-artifacts、upstream-drift、text-as-protocol、bun-native、node-launch、bun-gap、goal-judge-wiring 等）。 |

## 常用维护命令

```sh
bun scripts/fork-features.mjs verify                   # 验证全部活跃功能的存在与关键接线边
bun scripts/fork-features.mjs verify --risk critical   # 仅验证 P0 核心独有功能
bun scripts/fork-features.mjs verify --id operation-log # 验证单个功能
bun scripts/fork-features.mjs verify --run-tests       # 同时执行条目关联的聚焦测试
bun scripts/fork-features.mjs list --search memory     # 按关键字检索
bun scripts/fork-features.mjs show spec-mode-and-run   # 查看完整功能卡片
bun scripts/fork-features.mjs add --from-json item.json # 录入新独有功能
bun scripts/fork-features.mjs render                   # 重新生成本 INDEX.md
bun scripts/fork-features.mjs check-index              # 校验 schema 与 INDEX.md 同步状态
```
