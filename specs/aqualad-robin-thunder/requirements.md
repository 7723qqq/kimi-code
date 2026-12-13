# Markdown 渲染补全（压缩 / 文件 / 审批回执）— 需求

## 背景与证据

本轮范围来自用户最近三项诉求，逐项对应实机截图与代码核查：

1. **压缩摘要没有 Markdown 渲染**（用户实机截图：展开满屏
   `## Current request`、`-` 列表裸符号）。代码：
   `apps/kimi-code/src/tui/components/dialogs/compaction.ts:116-126`
   把摘要逐行加 `  ` 前缀后用 dim 纯文本 `Text` 渲染。
   桌面端 `CompactionPanel.vue:5,40` 已用 app-markdown，无此问题。
2. **AI 写的文件没有 Markdown 渲染**（用户原话：「ai 写的文件也没有
   md 渲染」）。AI 写出的 `.md` 内容在两处裸文本出现：写入瞬间的
   Write 调用预览（TUI `tool-call.ts:2698-2732` 高亮代码行 + 行号）
   与回读时的 Read 结果（TUI `readSummary` 展开纯文本；
   桌面 `ReadTool.vue:89` 对 `.md` 走 HighlightedCode 代码视图），
   桌面写入瞬间同样裸文本：Write 经 `toolRegistry.ts:40-42` 映射到
   EditTool，其 showContent 分支（`EditTool.vue:100-105`）以
   HighlightedCode 呈现写入内容（`toolDiff.ts:76-82` 的
   buildWriteContent 提供 content+path）。
   用户同时要求：「可以加个设置切换的最好 就放在 md 渲染总控那边」
   ——即加总控开关，放在现有 Markdown 总控处（TUI `[markdown]` 配置段，
   `apps/kimi-code/src/tui/config.ts:163-170`，现有 `mermaid` 开关同段；
   /settings 的 markdown 区，`settings-selector.ts:97-99` mermaid 条目旁）。
3. **审批结果在审批窗口的上面、不是下面**（用户原话：「各种审批界面
   例如 spec plan 为什么它的结果是在审批窗口的上面 而不是审批窗口的
   下面呢」）。机制已查实：审批面板渲染在底部状态面
   （`dialog-host.ts:385-415` 的 `approvalRegion.show`）
   ——`approval-region.ts:2-9` 述其设计意图：不替换编辑器以保住草稿——
   而工具调用与结果卡在转录流里；转录区在状态面之上，结果卡追加到
   转录末尾必然落在窗口上方，决议后窗口又被清空
   （`dialog-host.ts:439-450`）。要让结果出现在窗口的下方/原位，
   决议后须在状态面窗口原位保留回执。

## 需求

### R1 Markdown 总控开关

新增的 Markdown 正文渲染受一个总控开关控制，放在现有 Markdown 总控处：
TUI 的 `[markdown]` 配置段与 /settings 的 markdown 区（见背景 2）。
开关默认开（Markdown）：压缩摘要、文件正文的 Markdown 渲染生效；
关时回落到本轮改造前的纯文本/代码渲染。切换经现有 apply 路径
（`tui-state.ts` 启动 apply、`commands/reload.ts`、`commands/config.ts`
设置应用）即时生效于新渲染，存量卡在 invalidate/重渲染时跟随。
助手消息与思考块的 Markdown 始终不受此开关影响（开关只管
工具/附件正文），行为不变。

### R2 压缩摘要 Markdown

`CompactionComponent` 展开态的摘要用 pi-tui `Markdown` 组件渲染
（缩进与现行一致），替代 dim 纯文本逐行手加缩进。折叠态、运行中
闪烁头、取消/完成态文案与 tokens 明细不变。受 R1 总控控制：
关时为现行纯文本路径。

### R3 文件正文 Markdown（AI 写的文件）

- TUI Write 预览：路径以 `.md`/`.markdown` 结尾时，参数落定后的
  调用预览正文走 Markdown（折叠按现行预览高度上限截视觉行、展开
  全文），不再逐行高亮 + 行号。非 Markdown 文件维持现行代码预览。
  streaming 阶段（参数未落定的半截文本）维持现行代码行预览。
- TUI Read 展开：读取 `.md` 时展开态为 Markdown 正文；
  折叠态维持现行（chip 显示行数、无正文行）。
- 桌面 ReadTool：`.md` 路径时展开正文走 app-markdown Markdown，
  替代 HighlightedCode 代码视图；ToolPanel 标题/复制/折叠语义不变；
  非 Markdown 文件维持代码视图。
- 桌面 Write（EditTool 的 showContent 分支）：写入路径为 `.md` 时
  展开正文走 Markdown 组件替代 HighlightedCode；showDiff 分支
  （Edit/MultiEdit 的行级 diff）与非 `.md` 写入维持现行视图。
- TUI 两处受 R1 总控控制，关时回现行渲染；桌面正文卡现状无总控，
  无条件 Markdown（与既有 NotifyUser/压缩面板一致）。

### R4 审批结果回执（窗口原位）

决议后状态面在窗口原位保留一条结果回执（本地化决议文案 + 工具名，
如「已批准 ExitSpecMode」），停留至本轮结束或下一个审批到来时替换；
转录结果卡保持不变。回执不抢键盘焦点（编辑器保持可用）、不阻塞提交。
取消类决议（cancelled）不留回执（直接清空，与现行一致）。
不把审批改回转录内联排版：状态面设计为保住编辑器草稿
（`dialog-host.ts:380-383`），内联化会丢该收益。

### R5 不回归

压缩的折叠/展开、闪烁运行头、完成/取消文案不变；Write/Read 非
Markdown 文件的预览与展开行为不变；Edit 的行级 diff 预览不变
（对象是改动行而非文件正文，Markdown 会丢变更标记）；
审批的决议语义、焦点归还、编辑器草稿存活不变；桌面压缩面板、
助手消息、思考块渲染不变。所有新增文案 en/zh 双语。

## 明确范围外

- 顾问模式（advisor）的运行态与结果渲染、桌面顾问卡、桌面思考块
  Markdown、同类模块审计修复（Think/FetchURL 等）：用户在本会话
  早期提出（见 progress.md 记录在案的原始诉求），不在本 spec，
  另开后续 spec 处理。
- VS Code 扩展的工具渲染分发（`ToolRenderers.tsx` 旧工具名分发）：
  不在本轮。
- Edit 调用预览改 Markdown（理由见 R5）。
- 引擎行为（压缩流程、顾问、审批应答协议）：不动。
- 桌面端新增总控开关（桌面正文卡现状均为无条件 Markdown）。
