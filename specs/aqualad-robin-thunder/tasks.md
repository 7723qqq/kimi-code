# Markdown 渲染补全 — 任务

顺序约束：T1 总控开关先行（T2/T3 依赖其门控接口与配置键）。

实现者在 `specs/aqualad-robin-thunder/progress.md` 记录进度与证据；
`verification.md` 由独立验证者生成，实现者不得编写。

### T1 Markdown 总控开关（TUI `[markdown] tool_results`）

Covers: R1

- `config.ts` 六触点一次改齐：schema（163-165）、文件 loose schema
  （274-278）、归一容错（461-469 同形块）、归一产物（541-543）、
  `renderTuiConfig` 回写（586-592，live 条件 = mermaid off 或 plain）、
  `commands/config.ts:1428` 整表替换改合并展开（保住 tool_results）。
- fixtures 集合同步：`config.test.ts:91,264,319,669`、
  `mermaid-preferences.test.ts:43,45,59`、
  `update-preferences.test.ts:66`、`reload.test.ts:169`。
- `markdown-options.ts` 模式状态 + setter/getter +
  `shouldRenderToolResultsAsMarkdown()`；apply 三处
  （`tui-state.ts:174`、`commands/reload.ts:74`、
  `commands/config.ts:1442`）后调用 `requestMarkdownRender()`。
- `settings-selector.ts` mermaid 条目旁新增选择器，en/zh 文案齐全；
  新套件 `test/tui/components/dialogs/tool-result-markdown-preference-selector.test.ts`
  照 `mermaid-preference-selector.test.ts` 形状新建。

Acceptance:
- Verify: `cd apps/kimi-code && bun test test/tui/config.test.ts test/tui/commands/mermaid-preferences.test.ts test/tui/commands/update-preferences.test.ts test/tui/commands/reload.test.ts test/tui/components/dialogs/tool-result-markdown-preference-selector.test.ts` 与 `bun run typecheck`。
- Pass: 缺省=markdown；`tool_results="bogus"` 回落默认且 warn 不崩；
  回写文件在 plain 时 `[markdown]` live 且含两键、缺省时整段注释；
  选择器切换后门控查询即时翻转；reload 后保持文件值；
  已设 plain 后切换 mermaid，tool_results 仍为 plain。
- Evidence: 套件输出 + 回写样例段落记入 progress.md。
- Report: verification.md 的「T1」节重跑并核对六触点。

### T2 压缩摘要 Markdown

Covers: R2

- `compaction.ts` 的 `addSummaryChild`：总控开走 pi-tui `Markdown`
  组件（indent 2），关走现行 dim 纯文本；`invalidate()` 重建同步；
  header 闪烁/取消/完成/token 明细不动。

Acceptance:
- Verify: `cd apps/kimi-code && bun test test/tui/components/dialogs/compaction.test.ts`
- Pass: 展开摘要 `##` 标题带 Markdown 样式；折叠仅 header；
  总控关时展开为现行纯文本；done/cancel header 文案不变；
  invalidate 后展开态不丢失。
- Evidence: 套件输出 + 展开态渲染样例行记入 progress.md。
- Report: verification.md 的「T2」节重跑套件。

### T3 文件正文 Markdown（Write 预览 / Read 展开 / 桌面 ReadTool）

Covers: R3

- 参数化上限的 capped Markdown 组件落
  `tool-renderers/`（`maxLines` 参：Read 用 `PREVIEW_LINES`、
  Write 用 `COMMAND_PREVIEW_LINES`），视觉行截断 + 提示行。
- Write 预览（`tool-call.ts:2698-2732`）：`.md` 路径 + 总控开 →
  capped Markdown 替代高亮行+行号；streaming 半截维持现行；
  非 `.md` 与 Edit 分支不变。
- Read 展开（TUI）：`readSummary` 单开渲染器（不动共享
  `withGlance`，媒体分流保留）；展开 + `.md` + 总控开 → Markdown
  正文，文本先逐行剥离 `^\d+\t` 行号前缀（同形正则
  `/^\d+\t(.*)$/`，同 `readOutput.ts:7`；Write 预览文本无行号不剥离）；
  折叠/非 `.md`/关时维持现行。
- 桌面 ReadTool：`.md` 时 `Markdown` 正文替代 `HighlightedCode`。
- 桌面 Write（EditTool showContent 分支）：`writeContent.path` 为
  `.md` 时 `Markdown` 替代该分支 HighlightedCode（everOpened 门控保持）；
  showDiff 分支不变。
  新套件 `packages/app-components/test/readToolMarkdown.test.ts`
  注册进 `kimi.vitestSuites`（含 ReadTool 与 EditTool Write 两面用例）。

Acceptance:
- Verify: `cd apps/kimi-code && bun test test/tui/components/messages/tool-renderers/ test/tui/components/messages/tool-call.test.ts`；桌面 `cd packages/app-components && bun --bun vitest run --configLoader native --environment jsdom test/readToolMarkdown.test.ts`（注册后亦经包测试入口 `bun run test` 的 split runner 执行）。
- Pass: Write `.md` 预览折叠含 Markdown 样式、行数 ≤
  `COMMAND_PREVIEW_LINES` 上界、无行号前缀，展开全文可检出；
  Write `.ts` 预览维持现行高亮+行号；streaming 半截维持代码行；
  Read `.md` 展开含样式全文可检出（夹具带真实行号前缀行
  `12\t# 标题`，渲染后为标题样式且不出现 `12\t#` 字面）、
  `.ts` 维持纯文本、折叠不变；
  桌面 `.md` 展开 Markdown DOM、`.ts` 仍 HighlightedCode；
  桌面 Write `.md` 展开 Markdown DOM 且无代码视图、Write `.ts`
  维持 HighlightedCode、Edit/MultiEdit diff 分支不变；
  总控关时 TUI 两处 `.md` 回现行；WebSearch 结果不变（共享帮手未动，
  既有套件全绿）。
- Evidence: 套件输出 + 每处一条渲染样例记入 progress.md。
- Report: verification.md 的「T3」节重跑两面套件并逐项核对。

### T4 审批结果回执（状态面窗口原位）

Covers: R4

- 决议捕获：`showApprovalPanel` 回调闭包先算 `adaptPanelResponse`
  并存 `{toolName, decision}` 再 `respond`；字段每次 show 开头清零。
- 转回执：`hideApprovalPanel` 以捕获转 `showReceipt`/`clear`
  （approved/rejected/cancelled-或无捕获），其余副作用不变。
- 拆解区分（三层全改）：coordinator hooks 接口（`modal-coordinator.ts:5-10`）
  新增可选 teardown hook；`clear()`（61-66）仅当活跃项 owner==='approval'
  时改走 teardown（未注册回落 hide），question 活跃时照常 `active.hide()`；
  `ReverseRPCUIHooks`（`reverse-rpc/index.ts:6-11`）同步可选成员、
  注册函数（`:18`）原样传入；生产注入 `kimi-tui.ts:718-731` 字面量
  新增委托 + KimiTUI 私有方法（紧邻 `:6136-6142`）转调
  `dialogController.teardownApprovalPanel()`（DialogHost 新增：
  hide 全副作用但用 `clear()` 不转回执）。
- `ApprovalRegion` 契约逐项改：receipt 状态、`showReceipt`/
  `clearReceipt`、autoFocus/blocking getter、`isEmpty`、
  `measure`（回执=1）、`render`（单行回执）、`wantsFocus`
  （回执 false）、`show()` 清回执。
- `tui-state.ts:233` 的 `approvalPresent` 改读 payload
  （`approvalRegion.data() !== undefined`）；turn 结束经
  `KimiTUI.handleTurnEnded`（`kimi-tui.ts:2882-2888`）调
  `dialogController.clearApprovalReceipt()`；en/zh 回执文案键。

Acceptance:
- Verify: `cd apps/kimi-code && bun test test/tui/components/panels/status-surface-approval.test.ts test/tui/components/dialogs/approval-panel.test.ts test/tui/reverse-rpc/approval.test.ts test/tui/reverse-rpc/approval-adapter.test.ts`
- Pass: 批准后状态面含「已批准 ExitSpecMode」类回执行、转录卡不变；
  拒绝与 Esc 均为已拒绝回执（Esc 经 panel reject 发 rejected）；
  cancelled 路径无回执区域为空；回执态 `isEmpty()`=false、
  `measure()`=1、`autoFocus`/`blocking`/`wantsFocus()`=false、
  `approvalPresent()`=false 且 editor 可输入；下一审批替换回执、
  turn 结束清除；会话拆解经真实注册链
  （registerReverseRPCHandlers → kimi-tui hooks 字面量）不留回执
  （注册层用例断言 teardown 已注入，非仅假 hooks 直测 coordinator）；
  question 活跃时 clear() 仍调 hideQuestionDialog（owner 分流用例）。
- Evidence: 套件输出 + 回执渲染行样例记入 progress.md。
- Report: verification.md 的「T4」节重跑并核对三清除与两不留路径。

### T5 整体验证

Covers: R5

- 类型检查：`cd apps/kimi-code && bun run typecheck`；
  `cd apps/desktop && bun run typecheck`。
- 受影响套件全跑：T1–T4 各套件 + 根门禁 `bun run check:lint`
  （`package.json:51`，含 lint 与 locale/i18n 系列检查，长跑任务）。
- 视觉证据：渲染样例至少各一——压缩展开、Write `.md` 预览折叠/展开、
  Read `.md` 展开、桌面 ReadTool `.md` DOM、审批回执行
  （组件级 stripANSI 文本 / DOM 样例）；本机可跑真实 TUI 会话则附
  截图，不可跑在 progress.md 注明原因，不以测试通过冒充视觉确认。
- 自审 diff：无无关改动、无调试输出残留。

Acceptance:
- Verify: 上述命令逐条执行并记录退出码与通过数。
- Pass: 两端 typecheck 0 错误；所列套件全绿（存量失败须改造前对照
  证明非本轮引入）；`check:lint` 无新增 finding（ratchet baseline
  不放宽）；视觉样例齐全或缺失原因已注明。
- Evidence: 命令输出摘录与样例行进 progress.md。
- Report: verification.md 的「T5」节复跑类型检查与门禁并核对样例。
