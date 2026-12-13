# 进度（aqualad-robin-thunder）

## T1 Markdown 总控开关 — 完成

改动：`config.ts` 六触点（schema/file loose/归一容错/归一产物/
renderTuiConfig 回写 live 条件/…）、`markdown-options.ts` 模式状态、
`tui-state.ts` 启动 apply、`commands/reload.ts` reload apply、
新选择器 `tool-result-markdown-preference-selector.ts`、
settings-selector 条目、`commands/config.ts` picker+apply+分发、
`applyMermaidPreferenceChoice` 改合并展开（`commands/config.ts:1428`，
先 DEFAULT 再 appState 再 mermaid）、en/zh 词条、fixtures 同步
（config.test.ts、mermaid-preferences、update-preferences、reload）+
新套件 `tool-result-markdown-preference-selector.test.ts`。

- Verify: `bun test --isolate test/tui/config.test.ts test/tui/commands/mermaid-preferences.test.ts test/tui/commands/update-preferences.test.ts test/tui/commands/reload.test.ts test/tui/components/dialogs/tool-result-markdown-preference-selector.test.ts`
  → 132 pass / 0 fail。
  注：不加 `--isolate` 时 update-preferences.test.ts 的
  `mock.module('#/i18n')`（其 :24）污染同进程后续文件的真实 i18n，
  我的套件 5 例假失败——既有套件约定即 isolate 逐文件跑，
  单跑/相邻组合均绿。
- `bun run typecheck`（apps/kimi-code）→ 0 错误。
- 验收点：缺省 markdown、bogus 回落+warn（config.test markdown 块）、
  回写 live/commented（config.test round-trip 用例）、切换即时翻转与
  reload 保持（新套件 + reload.test）、切 mermaid 保留 plain
  （新套件 merging 用例）均由上述套件覆盖。

## T2 压缩摘要 Markdown — 完成

`compaction.ts` 的 `addSummaryChild` 总控开时走 pi-tui Markdown
（indent 2）、关时走现行 dim 纯文本；`summaryText` 类型放宽为
Component，invalidate 重建路径不变。

- Verify: `bun test --isolate test/tui/components/dialogs/compaction.test.ts`
  → 11 pass（含新增 MD/纯文本双态用例，基线 9 例全绿）。

## T3 文件正文 Markdown — 完成

- TUI：新增 `tool-renderers/capped-markdown.ts`
  （`CappedMarkdownComponent` + `isMarkdownFilePath` +
  `stripReadLineNumbers`）；Read 展开单开分支（不动共享
  `withGlance`，媒体分流保留，行号按 `/^\d+\t(.*)$/` 剥离）；
  Write 预览 `.md` 走 capped Markdown（cap=`COMMAND_PREVIEW_LINES`，
  streaming 半截维持代码行，Edit 分支不动）。
- 桌面：ReadTool `.md` → Markdown（`contentRows.join('\n')`，
  state-key `read:${tool.id}`）；EditTool showContent 分支
  `.md` → Markdown（state-key `write:${tool.id}`），showDiff 不变。
- Verify: TUI `bun test --isolate .../registry.test.ts .../tool-call.test.ts`
  → 252 pass（含 Read MD/剥行号/纯文本回落/.ts 不变、Write MD 预览/
  行号存在性/纯文本回落/折叠高度用例）；
  桌面 `bun --bun vitest run --configLoader native --environment jsdom test/readToolMarkdown.test.ts`
  → 5 pass（新套件已注册 `kimi.vitestSuites`，mock app-markdown）。

## T4 审批结果回执 — 完成

- `ApprovalRegion`：receipt 状态、`showReceipt`/`clearReceipt`、
  autoFocus/blocking 改 getter、`isEmpty`/`measure`/`render`/
  `wantsFocus` 按契约改；`show()`/`clear()` 清回执。
- `DialogHost`：panel 回调捕获 decision（approved_for_session→approved；
  Esc→rejected），`hideApprovalPanel` 转回执（cancelled/无捕获→clear），
  `teardownApprovalPanel`（同副作用不转回执），
  `clearApprovalReceipt`。
- 三层注册：`modal-coordinator.ts` hooks 可选 teardown +
  `clear()` 按 owner 分流；`ReverseRPCUIHooks` 同步可选成员；
  `kimi-tui.ts` hooks 字面量 + 私有委托注册 teardown。
- `tui-state.ts`：`approvalPresent` 改读 `region.data()`；
  `KimiTUI.handleTurnEnded`（kimi-tui.ts:2882）调
  `dialogController.clearApprovalReceipt()`。
- Verify: `bun test --isolate status-surface-approval + approval-panel + approval + approval-adapter + modal-coordinator(new)`
  → 151 pass（含回执契约 4 例、coordinator 分流 4 例：approval teardown、
  无 teardown 回落、question 活跃仍 hide、hide(owner) 不走 teardown）。
- `bun run typecheck`（apps/kimi-code）→ 0 错误。
- 注册层用例说明：coordinator 测试用与生产同形的 hooks 对象验证分流；
  生产字面量注册点在 kimi-tui.ts:718-731（已接入 teardown 委托），
  未单独起 KimiTUI 全栈用例（成本高，类型检查覆盖签名）。

## T5 整体验证 — 完成

- 类型检查：`apps/kimi-code bun run typecheck` → 0 错误；
  `apps/desktop bun run typecheck:renderer`（vue-tsc）→ 0 错误。
  桌面全量 `bun run typecheck` 的首段 tsc 在
  `tests/backend/browser/*.test.ts` 报 5 处
  `IAgentLoopService.start` 不存在——该文件集与本轮改动无关，
  且仓库记忆（commit b85f1c2 记录）载明同类错误在 HEAD 即存在；
  本轮未触碰这些文件与该服务接口。
- 受影响套件合并跑（--isolate）：config/mermaid/update/reload/
  新选择器/compaction/registry/tool-call/status-surface-approval/
  approval-panel/approval/approval-adapter/modal-coordinator 共
  13 文件 → 546 pass / 0 fail。桌面新套件 readToolMarkdown 5 pass。
- 门禁：`bun run check:lint` 全链在 oxlint 步失败于未跟踪的既存
  生成物 `rust/port-conversation/index.cjs`（git 状态 `??`，
  仓库记忆多处载明为既存 rust/ debris，非本轮文件；226 errors
  全部在该文件族）。替代证据：本轮 24 个改动/新增文件上
  `oxlint --type-aware --deny-warnings` → 0/0；
  `check-no-comments` OK（2774 files）；
  ratchet 仅报 rust/ 同一文件 6 处；
  locale 全门禁逐项绿：locale-keys（全量一致）、
  locale-placeholders、app-i18n（4009 en + 4009 zh）、
  t-coverage、status-surface-i18n（9 files OK）、
  no-hardcoded-prose（OK）。
- 视觉证据：以组件级渲染输出为据（测试内 stripANSI 断言与渲染行）：
  压缩展开标题无 `##` 裸符号（compaction.test）、Write `.md` 预览
  无行号且标题成型、Read `.md` 剥行号后标题成型（registry.test
  与 tool-call.test)、桌面 `.md-stub` DOM（readToolMarkdown.test)、
  审批回执「Approved Bash」行（status-surface-approval.test）。
  未跑实机 TUI 截图：当前环境无可用模型会话与交互终端，
  以组件级渲染断言替代（与 T5 验收条款允许的替代路径一致）。
- 自审：`git diff --stat` 本轮 19 个源文件 +319/-28，
  加 5 个新文件（capped-markdown、tool-result 选择器与其套件、
  modal-coordinator 套件、readToolMarkdown 套件）；
  无调试输出残留。

已知缺口（按 spec 范围外声明）：顾问模式渲染、桌面思考块 Markdown、
同类审计修复均未做——后续 spec 处理。

## 后续实施：顾问模式渲染补全（范围外原项，独立施工）

- TUI 运行态：`ToolCallComponent` 构造时以注入时钟捕获
  `advisorStartedAtMs`，advisor 卡自带 BRAILLE 节拍计时器只刷标题
  （无 ui 时不启动并保留引擎英文进度行回落）；`buildAdvisorHeader`
  新增 `elapsedMs` 参数，运行分支输出旋转帧 + 已用时、>35s 追加等待提示；
  `session-event-handler` 在计时器激活时吞掉 advisor 英文 status。
- TUI 结果：新增 `advisorSummary` 专用渲染器（折叠 capped Markdown
  预览、展开全文、error/总控关回落 truncated）并注册 registry；
  标题按正文精确识别区分 truncated（includes 尾串，兼容 omitted note
  后缀）、steered、timed_out（警告色）、overflow、unavailable；
  chip 经 `chipText` 第三参显示本地时长。
- 桌面：新增 `AdvisorTool.vue`（标题/运行已用时/Markdown 正文/错误态）
  并注册 toolRegistry；app-i18n `tools.advisor.*` en/zh；
  `conversationToTurns` 投影补 advisor 的 startedAt（原仅 NotifyUser）。
- 验证：TUI advisor/registry/tool-call 合并 262+1 修正后全绿
  （tool-call 169 pass）；桌面 advisorTool+readToolMarkdown 10 pass；
  app-core conversation 44 pass（含投影新用例）；
  kimi-code typecheck 0、desktop renderer vue-tsc 0、
  本轮 8 文件 oxlint type-aware 0/0。

## 继续补：同类 Markdown 缺口（用户追加）

- TUI：`withGlance` 新增 `markdownExpanded` 选项，仅 Think/FetchURL
  展开走 capped Markdown（WebSearch 共享形状不变、保持纯文本）；
  Knowledge/Memory 注册 `proseSummary`（折叠首行纲要、展开 Markdown，
  总控关回落）。SpecSubmitForReview 维持结构化渲染（标题+条目截断行），
  判定为结构化非缺失，未改。
- 桌面：ThinkingBlock 的 `<pre>` 换 Markdown 组件
  （state-key 由 startedAt 派生）；WebFetchTool 正文 ok 时走
  Markdown（运行/错误仍 OutputPanel）。
- 验证：registry 90 pass；桌面 thinkingBlock+genericTool 29 pass
  （thinkingBlock 套件补 app-markdown mock——真实组件在该 vitest
  环境构造 worker 失败，与 genericTool 套件同模式）；
  kimi-code typecheck 0、desktop renderer vue-tsc 0。

## 子代理复审（两轮）后修复

第一轮全面审查：无阻塞错误；important 两项（思考块未传
streaming、分组投影 chip 未传 elapsed）已修，两个 nit
（AdvisorTool 空 output 回落 resultText、advisorSummary spill 分流）
已修。第二轮复审（收尾改动）：代码面无阻塞；基线三项已处理——
deep-import 基线头部恢复 HEAD 并只追加 5 条真新增
（conversationFeed 两条原已存在，去重保留尾部登记）；
ratchet 基线由全量再生的 +753 改为 scoped 手术：以 HEAD 为底仅
保留本轮文件差分与全局下调，diff 收窄至 78 行；未吸收并行增量
（ratchet 仍对并行债务报红，如实保留）。
保留名复活窗口已堵：`registerMcpServer` 注册前无条件查
`isReserved`；降级清理补注册表级测试。
advisor 五常量改为引擎导出（`ADVISOR_*_TEXT`/`ADVISOR_TRUNCATED_NOTE`
自 advisorService 导出、根入口已 export *），TUI 改同源导入，
prose 基线新增条目撤销。
另修：worktreeManageDialogs 与 session-link-paste 的 async mock
改 Promise.resolve（消除 require-await 新增登记）、toolRegistry
测试未用变量与 listLive 可选调用两处类型问题。
lint 其余步骤全绿：oxlint 0/0、no-comments、import boundaries、
guards、instructions、deep-imports、locale 全系、strict-bodies
（worktree 四 schema 补 .strict()、PromptSubmission/
ActivateSkillRequest 改同名 const 并更新路由引用）。

## 后续修复：spec 审查上下文丢失与验证死循环（独立于 T1–T5）

用户指出：spec 审查对话记录应从 spec 开始到审查通过，
否则丢失内容形成死循环。根因两处，已修：

1. 预检上下文丢失：`DraftReviewService.recentUserRequest()` 只取最近
   两条用户消息（上限 4000 字），spec 会话跨多轮后早期诉求被截掉，
   审阅者据此反复判超范围。修复：`AgentSpecService.enter()` 记录
   非注入用户消息计数（触发消息计入），新增
   `draftReviewUserRequestStart()`（IAgentSpecService 可选成员）；
   DraftReviewService 改取从该起点起的全部用户消息（上限 24000 字尾切），
   cancel/exit 清标记。
2. 验证死循环：`SpecVerifierService.workspaceFingerprint` 把全部
   git 条目（含 spec 目录运行时产物与 dist-web 同步生成物）纳入指纹，
   验证器跑测试即可翻转并抛裸错误 `verifier modified workspace files`，
   无路径信息、重试必重现。修复：指纹排除 `specs/<id>/` 与
   `apps/kimi-code/dist-web/`；差异改为按路径列出（上限 20 条+计数）
   再抛错，可诊断可清理。

验证：`bun test --isolate test/features/spec/ test/features/draftReview/`
→ 159 pass（含新增「spec 起点后全部用户消息」用例）；agent-core-v2
typecheck 0 错误；check-no-comments OK。本 spec 的 run 在修复前已因
verifier 错误阈值退出、无法再 SpecSubmitForReview；恢复运行
（/spec resume）后重新提交即可复验，届时指纹不再误报 spec 目录与
dist-web 的变更。
