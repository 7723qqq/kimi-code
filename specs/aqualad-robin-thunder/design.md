# Markdown 渲染补全 — 设计

全局规则以仓库 `AGENTS.md` / `CONVENTIONS.md` 为准，本文件只写本轮做法。
路径为仓库根相对路径。

## Markdown 总控开关（R1）

落点 = 现有总控：TUI 配置 `[markdown]` 段与 /settings 的 markdown 区。
六个触点一次改齐（全部定案）：

1. `MarkdownConfigSchema`（`apps/kimi-code/src/tui/config.ts:163-165`）
   加 `tool_results: z.enum(['markdown', 'plain'])`；
   `DEFAULT_MARKDOWN_CONFIG`（`config.ts:168-170`）默认 `'markdown'`。
2. 文件侧 loose schema（`config.ts:274-278`）加
   `tool_results: z.string().optional()`。
3. 归一化（`config.ts:461-469` 的 mermaid 同形块）加同形容错：
   非法值忽略 + warn，回落默认。
4. 归一化产物（`config.ts:541-543`）加 `tool_results` 字段。
5. 回写 `renderTuiConfig`（`config.ts:586-592`）：mermaid 为 off 或
   tool_results 为 plain 时 `[markdown]` 段 live 写出两键，
   否则整段注释引导（引导文本含新键说明）。
6. 合并语义：`applyMermaidPreferenceChoice`
   （`apps/kimi-code/src/tui/commands/config.ts:1428`）现以
   `const markdown: MarkdownConfig = { mermaid }` 整表替换，
   新增必填键后改为 `{ ...currentTuiConfig(host).markdown, mermaid }`，
   否则切换 mermaid 会把已设的 tool_results=plain 静默重置。
   同类 fixtures 同步（期望对象补 `tool_results` 默认值）：
   `config.test.ts:91,264,319`（全量相等期望）、`config.test.ts:669`
   （saveTuiConfig 输入对象，现 `markdown: { mermaid: 'off' }` 缺键
   将成类型错误）、`test/tui/commands/mermaid-preferences.test.ts:43,45,59`、
   `test/tui/commands/update-preferences.test.ts:66`、
   `test/tui/commands/reload.test.ts:169`。

模块状态照 `mermaidMode` 的既有形状放
`apps/kimi-code/src/tui/utils/markdown-options.ts`：
`ToolResultMarkdownMode` + `setToolResultMarkdownMode` /
`getToolResultMarkdownMode` / `shouldRenderToolResultsAsMarkdown()`。
Apply 路径复用 mermaid 的三处：启动 `tui-state.ts:174`、
`/reload` 的 `commands/reload.ts:74`、设置变更的
`commands/config.ts:1442`。/settings 选择器在
`settings-selector.ts` 的 mermaid 条目（`:97-99`）旁新增一键，
行为对齐 mermaid 选择器（choice-picker 选 markdown/plain 并即时 apply），
文案键进 en/zh 语言包 `tui.dialogs.settingsSelector.*`；
新套件 `test/tui/components/dialogs/tool-result-markdown-preference-selector.test.ts`
照 `mermaid-preference-selector.test.ts` 形状新建。

生效语义定案：设置 apply 后调用既有 `requestMarkdownRender()`
（`markdown-options.ts:41-43`，由 `tui-state.ts:186-188` 接到
`ui.requestRender(true)` 强制重绘）；已渲染卡面在下次
invalidate/rebuild（展开切换、结果到达、窗口变化）时按新值重建正文，
本轮不为存量卡做即时批量重建。门控只影响本轮新增的四处正文渲染点
（压缩摘要、Write `.md` 预览、Read `.md` 展开、（桌面无门控）），
助手消息与思考块始终 Markdown，不受开关影响。

## 压缩摘要 Markdown（R2）

`compaction.ts:116-126` 的 `addSummaryChild`：总控开时改用 pi-tui
`Markdown` 组件（形状参照 `plan-box.ts:54-60`：
`createMarkdownTheme()` + `createMarkdownOptions()`，indent 2），
替换 `summaryText` 的 dim 纯文本构造（逐行手加缩进不再需要——
Markdown 组件自带 indent 参数）；`invalidate()` 的移除/重建路径保持，
重建时同样走 Markdown。关时保持现行 Text 路径。折叠态、header 文案、
闪烁定时器、tokens 明细不动。

## 文件正文 Markdown（R3）

共享组件：新增参数化上限的 capped Markdown 组件（落
`apps/kimi-code/src/tui/components/messages/tool-renderers/` 供
Read/Write 两处复用）：包住全文 Markdown 子组件，`render(width)`
取子行，未展开且超上限时只返回前上限行 + 一行截断提示；展开返回
全量。与 `TruncatedOutputComponent` 的视觉行截断先例
（`truncated.ts:97-127`）同语义，折叠高度恒有上界。

- **Write 预览**（`tool-call.ts:2698-2732` 的 `name === 'Write'` 分支）：
  路径（`:2701` 的 `file_path`/`path`）以 `.md`/`.markdown` 结尾且总控开时，
  跳过 `highlightLines` + 行号逐行 Text，改 capped Markdown
  （上限参数传现行预览上限 `COMMAND_PREVIEW_LINES`，保持高度语义）。
  streaming 阶段（`:2686-2688` 的 `buildStreamingPreview`，参数半截文本）
  维持现行代码行预览——半截文档不成 Markdown 文档，落参后进本分支即切。
  非 `.md` 维持现行。Edit 分支（`:2733` 起行级 diff）不动。
- **Read 展开**（TUI）：`readSummary` 不再走 `withGlance(null)`
  （`summary.ts:98-101` 四工具共享该形状，其展开分支在
  `summary.ts:65-67`——改共享帮手会连带 WebSearch 结构化输出，
  故不动 `withGlance` 本身）：为 Read 单独写结果渲染器，媒体文件
  解析路径不变（现 `registry.ts:74-78` 的 readResultRenderer 分流保留）；
  展开 + `.md` 路径（args 的 path 字段）+ 总控开 → capped Markdown
  全量；折叠维持现行空正文（chip 显示行数）；非 `.md` 与关时维持
  `withGlance(null)` 现行行为。文本来源定案：Read 结果每行带
  `^\d+\t` 行号前缀，不剥离喂 Markdown 会得到「12\t# 标题」式段落。
  渲染前逐行剥离（正则与桌面 `parseReadOutput` 同形
  `/^\d+\t(.*)$/`，`packages/app-core/src/lib/readOutput.ts:7`；
  TUI 现无该导入，渲染器内以模块级同形正则逐行处理，不匹配行
  原样保留）。Write 预览文本是原始 content 无行号，不剥离。
- **桌面 ReadTool**（`ReadTool.vue:46-48,89`）：`parsed` 成功且
  `path` 以 `.md`/`.markdown` 结尾时，正文用 app-markdown `Markdown`
  （文本 = `contentRows.join('\n')`）替代 `HighlightedCode`；
  ToolPanel 标题/复制文本/折叠语义不变，非 `.md` 维持代码视图。
- **桌面 Write**（`EditTool.vue:99-105`）：showContent 分支
  （Write 工具经 `toolRegistry.ts:40-42` 映射至此，
  `toolDiff.ts:76-82` 的 buildWriteContent 给出 content+path）—
  `writeContent.path` 以 `.md`/`.markdown` 结尾时用 `Markdown`
  组件（文本 = `writeContent.content`，原始内容无行号、不剥离）
  替代该分支的 `HighlightedCode`，everOpened 懒构造门控保持；
  showDiff 分支（Edit/MultiEdit 行级 diff）与非 `.md` 写入不变。
  无现成 ReadTool 套件 → 新建
  `packages/app-components/test/readToolMarkdown.test.ts`
  并注册进 `package.json` 的 `kimi.vitestSuites`
  （`:45-77` 名单），使 `scripts/run-split-suite.mjs` 实际执行。

## 审批结果回执（R4）

机制定案（不改布局）：保持审批面板在底部状态面（设计意图是保住
编辑器草稿，见 `approval-region.ts:2-9`、`dialog-host.ts:380-383`），
不改回转录内联。改动只在决议之后，挂点按真实调用链定案：

- **决议捕获**：`showApprovalPanel` 的 panel 回调闭包
  （`dialog-host.ts:391-395`）现为直接
  `respond(adaptPanelResponse(response))`。改为先算 `adapted`，
  把 `{ toolName: payload.tool_name, decision: adapted.decision }`
  存入 DialogHost 新增字段，再 `respond(adapted)`。
  `decision` ∈ approved | rejected | cancelled
  （`approved_for_session` 经 adapter 映射为 approved，
  `adapter.ts:180-197`；Esc 经 panel `reject()` 发
  response:'rejected'，同样落 rejected，无单独 dismissed 态）。
  捕获字段每次 `showApprovalPanel` 开头清零。
- **转回执**：`hideApprovalPanel()`（无参，经
  `modal-coordinator.ts:30-32` hide hook 调用，现行
  `dialog-host.ts:439-450`）保留全部副作用（关全屏预览、
  `focusRegion(null)`、`patchLivePane`），仅把
  `approvalRegion.clear()` 换为：读捕获字段并清零——
  approved → `approvalRegion.showReceipt(toolName, true)`；
  rejected → `showReceipt(toolName, false)`；
  cancelled 或无捕获 → 现行 `clear()`。
- **拆解路径不留回执**：session 拆解走
  `ReverseRpcModalCoordinator.clear()`（`modal-coordinator.ts:61-66`，
  由 `reverse-rpc/index.ts:44-48` 注册的清理回调触发），它调 `hide()`
  → hide hook → 若走上面转回执会泄漏回执到已销毁会话。故定案三层
  触点全改（缺一层生产接线即失效）：
  ① `ReverseRpcModalUIHooks`（`modal-coordinator.ts:5-10`）新增可选
  `teardownApprovalPanel?: () => void`；`clear()`（`:61-66`）仅当
  活跃项 `owner === 'approval'` 时改走 teardown hook（未注册回落
  hide hook），活跃项为 question 时照常 `active.hide()`——
  无条件走 teardown 会跳过 `hideQuestionDialog` 使问卷对话框在
  已拆解会话中泄漏；
  ② 上层接口 `ReverseRPCUIHooks`（`reverse-rpc/index.ts:6-11`）
  同步新增可选成员，`registerReverseRPCHandlers`（`:18`）构造
  coordinator 时原样传入；
  ③ 生产注入点 `kimi-tui.ts:718-731` 的 hooks 对象字面量新增
  `teardownApprovalPanel: () => { this.teardownApprovalPanel(); }`，
  KimiTUI 新增私有委托方法（紧邻现有 `show/hideApprovalPanel`
  委托 `kimi-tui.ts:6136-6142`）转调
  `dialogController.teardownApprovalPanel()`（DialogHost 新增方法 =
  hideApprovalPanel 全部副作用，但 `approvalRegion.clear()` 不转回执；
  两法共享副作用段，差异仅 clear/showReceipt 一步）。
  `cancelAll` 的 dismiss 路径（`modal-coordinator.ts:68-73`，
  不调 hide hook）不产生回执，属会话取消场景，接受。
- **ApprovalRegion 状态契约**（`approval-region.ts`，逐项定案）：
  新增 `receipt: { toolName: string; approved: boolean } | undefined`。
  接口 `autoFocus`/`blocking` 在 `region.ts:115,214` 均为可选
  readonly，类侧把实例字段（`:79,84`）改 getter：
  `get autoFocus() { return this.receipt === undefined; }`，
  `blocking` 同。`showReceipt(toolName, approved)`：payload/panel
  置 undefined + `resetPanelGeometry()`（即 `clear()` 躯体）后设
  receipt 并触发 `onChange`。`show()` 开头置
  `receipt = undefined`；`clear()` 同样清 receipt；新增
  `clearReceipt()` 只清 receipt 字段 + `onChange`。
  `isEmpty()` 改为
  `payload === undefined && receipt === undefined`；
  `measure()` 在 receipt 态（payload 分支之前判）返回 1；
  `render()` 在 payload 为 undefined 且 receipt 存在时返回单行
  dim 回执（`truncateToWidth` 到 ctx 宽）、照空态分支清
  `summaryRowCount`/几何；`wantsFocus()`（现恒 true，`:428-430`）
  改为 `return this.receipt === undefined;`（空态保持现行 true、
  回执态 false）。`onFocus/onBlur` 的 panel 空守卫不变，
  回执态 panel 为 undefined 天然无操作。
- **approvalPresent 消费方**：`tui-state.ts:233` 的
  `approvalPresent = () => !approvalRegion.isEmpty()` 被
  updates-region 的 sibling probe（`:234-236`）用于布局判定。
  回执不是待决审批，approvalPresent 必须不随回执翻转为真：
  定案改读 payload——`approvalRegion.data() !== undefined`
  （`data()` 即 payload，`approval-region.ts:160-162`）。
- **回执清除**：下一审批 `show()`、`clear()`（会话销毁）之外，
  本轮 turn 结束清除：`KimiTUI.handleTurnEnded`
  （`kimi-tui.ts:2882-2888`）加一行
  `this.dialogController.clearApprovalReceipt()`（DialogHost 新增
  方法转调 region 的 `clearReceipt()`）；handleTurnEnd 在
  `session-event-handler.ts:571` 调用该方法，通道现成。
- 转录结果卡（preflight 渲染器）不动：回执只把决议标签留在窗口
  原位，与结果卡互补，不重复正文。en/zh 回执文案键新增。

## 风险与回滚

- **折叠预览切断围栏**：capped 组件按视觉行截断（同
  `TruncatedOutputComponent` 先例），可能切在围栏中间——仅预览
  裁剪，展开为完整全文；高度上界恒 ≤ 上限 + 1 行，测试含断言。
- **大文件 Markdown 性能**：Read `.md` 全文展开渲染；TUI 只在展开
  态构造、桌面只在 `everOpened` 后构造（`ReadTool.vue:89` 现行懒构造），
  折叠态零成本。
- **总控关的存量卡**：关时外观变化仅在下次 rebuild 后出现
  （生效语义见总控节），不视为回归。
- **回执泄漏**：三条清除路径（下一审批 `show()`、turn 结束
  `clearApprovalReceipt()`、会话销毁 `clear()`）与两条不留回执路径
  （teardown hook、dismiss）逐项定案；`approvalPresent` 改读 payload
  防止回执误判为待决审批而阻塞提交。
- **回滚**：R1 总控关即全量回落改造前渲染，是最快回滚手段；
  各任务独立可单独 revert（开关/压缩/文件/回执），无协议与存储
  变更（tui.toml 仅新增可选键，旧代码经归一容错忽略）。

## 备选与否决

- **审批改回转录内联**：否决。状态面设计为保住编辑器草稿与行数
  预算（`approval-region.ts:2-9`），内联化会丢该收益；回执方案只补
  一行决议标签。
- **改共享 `withGlance` 帮手做 Markdown**：否决。四工具共享，
  会连带 WebSearch 结构化输出（`summary.ts:98-101`），故 Read 单开
  渲染器、Write 单独分支。
- **streaming 半截文本也 Markdown 化**：否决。参数增量是半截文档，
  代码行预览保持；落参后即切 Markdown，满足「AI 写的文件」主要
  可见面。
- **回执挂 `hideApprovalPanel` 入参传 outcome**：不可行——该钩子
  无参（`modal-coordinator.ts:7`、`dialog-host.ts:439`），决议只能
  从 panel 回调闭包捕获（定案如此）。
