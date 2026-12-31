# Rust 桌面端文件缺失与不对齐全量审计文档（零截断完整版）

> **2026-12-30 最新已验证基线状态（优先于下方历史快照）**：
> - **最新真实缺口全量审计**：详见 [FULL_REAL_GAP_AUDIT.md](FULL_REAL_GAP_AUDIT.md)。
> - **编译与全量单元测试（已实际运行验证）**：
>   - `rust\build-spike.bat test -p kimi-desktop --bin kimi-desktop -- --test-threads=8`（`task-1115`）：**3507 passed; 0 failed; 0 ignored**（18.42s，**0 errors、0 `kimi-desktop` warnings**；`conversation-rs` 49 条既有 `dead_code` 警告）。
>   - `TRUE_MISSING_T_KEYS`：**0**（修复首帧 `composer.permission` panic 及另外 11 处真实缺失 `t()` 键调用）。
>   - **严格遵守“代码未完全补齐前禁止启动”规则**：本轮修正后**未启动** `kimi-desktop.exe`（仅编译与单元测试通过）。
>   - **仍诚实标注未完成 / 未启动验证项**：任意文本划词 `#peek` 浮层、`wbVpDrag` 浏览器视口拖拽、独立悬停 `#accountSubmenu` 二级面板尚未拆分/实现；最新改动尚未经二次启动截图验收；实时 LLM 端点 `xingchiapi/gpt-6.3-astra` 仍受外部 `HTTP 403 pnl_loss_breaker_banned` 阻断；逐文件 100% 担保签收仍为 **0**。
> - **第五批 `workbench.html` 全量收口（2026-12-30）**：
>   - **统一 `theme::sheet_shadow()`**：在 `packages/app-ui/src/theme.rs` 提取单一真源 `--sheet` 双层阴影，替换 `GoalOptimizeDialog.rs` 与 `SessionInfoPanel.rs` 重复定义。
>   - **全量 30 个弹窗/浮层容器对齐**：全部统一为 `workbench.html` `dialog` 规范 `rounded(18px)`，并为其中此前缺失阴影的 22 个补齐 `theme::sheet_shadow()`。
>   - **全仓组件重复固定 ID 清零**：`AgentPanel.rs` 区分 `agent-panel-scroll-detail` / `agent-panel-scroll`、`ApprovalCard.rs` 区分 `approval-code-diff` / `approval-code-file`；复扫 `DUP_COMPONENT_IDS_REMAINING = 0`，`APP_UI_FIXED_IDS_REMAINING = 1`（仅 `ActionCard.rs:62` 因 `.on_click` 需要 `Stateful<Div>`）。
>   - **气泡与右侧栏卡片对齐**：`ConversationTurns.rs` 其余 4 处用户/排队气泡统一为 `rounded(16px).rounded_br(4px)`；`GoalPanel.rs` / `PlanPanel.rs` / `TodoCard.rs` 对齐 `.wg-card`（`rounded(10px)`、`border_1()`、`bg(th.sidebar_bg)`，`PlanPanel` 开启计划模式时切换强调边框与 `th.selected_soft`）。
> - **第四批 `workbench.html` + `gui-audit-1229/*.png` 视觉对齐（2026-12-30）**：
>   - **`SettingsDialog.rs` 移除虚假控件底栏（对照 `settings.png`）**：清理了底部占位的 `RadioCardGroup`/`ActionCard`（空回调）/`Select`/`Input`/`NumberInput`/`Dialog`/`Link`/`IconButton`/`Kbd` 演示条，改为干净页脚（左侧显示标题与当前分组，右侧提供可真实关闭面板的轮廓按钮）。
>   - **`GoalOptimizeDialog.rs` + `DesktopRoot.rs`（对照 `workbench.html` `dialog` 与 `goal-dialog.png`）**：弹窗对齐 `rounded(18px)`、`bg(th.bg)`、双层 `--sheet` 阴影、标准 `px(20) py(13)` 顶栏与 `px(22) py(18)` 内容区；`Submit` 与 `Apply` 改用主色蓝按钮（`th.send_bg` / `#1261dc`、`rounded(8px)`）。
>   - **`SubagentGrid.rs`（对照 `workbench.html` `.job` / `.job.live`）**：卡片对齐 `min_h(71px)`、`p(10px)`、`rounded(11px)`、左侧 `32×32` `rounded(9px)` 状态徽章与运行态柔和底色（`th.selected_soft`），模型/推理力度改为胶囊标签。
>   - **`DesktopRoot.rs` 右侧标签栏（对照 `workbench.html` `#workspaceTabs`）**：激活标签补齐底部 `th.selected_soft` 高亮背景。
> - **第三批补强（2026-12-30）**：
>   - **清理 44 处固定 `.id("ui-*")`**：`packages/app-ui/src/components/ui/*.rs` 全部无状态固定元素 ID 已移除（仅保留 `ActionCard.rs:62` 因依赖 `.on_click` 所需的 `Stateful<Div>`）。
>   - **`GoalOptimizeDialog.rs` + `App.rs` + `DesktopRoot.rs` 补齐 `allowOther` 自定义文本输入**：新增 `other_drafts`、`set_other_text`、`other_text`、多答案合并逻辑与单测，接入独立 `goal_opt_other_in: Entity<TextareaState>`，并在 Cancel / Skip / Submit / 遮罩关闭时清空输入框。
>   - **补强 `MediaThumb.rs` 与 `FontUiPreview.rs`**：`media_thumb_el` 补充状态徽章与截断布局；`font_ui_preview_el` 补充 macOS 三色窗口控制点及 Windows/Linux 的 `MENU_KEYS` 菜单栏与窗口控制按钮。
>   - **待决策项**：`SettingsDialog.rs:1326-1435` 底部存在一段含空回调 `|_ev, _w, _app| {}` 的 `app-ui` 控件展示壳（`RadioCardGroup`/`ActionCard`/`Select`/`Input`/`NumberInput`/`Dialog`），暂未擅自删除。
> - **第二批深水区补强（2026-12-30）**：
>   - **修复 `ConversationTurns.rs` 空 Diff 占位 Bug**：`Write`/`Edit`/`MultiEdit`/`Replace` 工具调用此前仅渲染 `diff_props.diff_view_el(div())` 且带固定 `.id("ui-diff-view")`；现复用 `tool_diff::{build_edit_diff_lines, build_write_content, tool_file_path}` + `DiffView::diff_view_themed_el`，渲染真实文件路径头、双栏行号、`+`/`-`/`@` 彩色行与 80 行折叠提示。
>   - **补强 `InspectorHttpDetail.rs` 与 `InspectorPane.rs`**：渲染 `phases(ex, now_ms)` 的 `queue`/`request` 阶段耗时条，以及 `badge_label`（`REST`/`APP`/`WS`）徽章、方向箭头（`↗`/`↙`）与错误边框。
>   - **补强 `SubagentGrid.rs` 与 `TasksPane.rs`**：升级为带运行态强调边框、状态图标、模型/推理力度与耗时底栏的卡片/悬停行布局。
>   - **升级 `GoalOptimizeDialog.rs` + `DesktopRoot.rs`**：支持多问题累积草稿、`multiSelect` 复选框/单选互斥、选项 `description` 与 `header` 标签、显式 `Submit` 提交按钮及非 `Running` 阶段点击遮罩关闭（含单测）。
>   - **值级 i18n 复核全绿**：`LOCALE_VALUE_DIFF en/zh: real=0`（26/25 处仅为 vue-i18n 字面量转义），`I18N_RS_VALUE_DIFF en/zh: phMismatch=0 textDiff=0`。
>   - **静态扫出待跟进项**：`packages/app-ui/src/components/ui/*.rs` 仍有 45 处固定 `.id("ui-*")`，以及 `SettingsDialog.rs:1384` 存在一处带空回调的 `.action_card_el(div(), ...)` 包装。
> - **本轮补全核心缺口**：
>   - **补齐完整缺失组件 `GoalOptimizeDialog.vue`** → [GoalOptimizeDialog.rs](file:///d:/kimi/kimi-code/rust/desktop/src/packages/app-components/src/chat/dock/GoalOptimizeDialog.rs)（含 `40956–40961` 错误码映射、`answer_values`/`to_answers`/`to_ui_question`、防过期序号守卫 `GoalOptimizeState`、GPUI 弹窗构建器与单测），并端到端接入 `appTypes.rs`、`backend-process.rs`、`App.rs`、`ChatPane.rs`、`DesktopRoot.rs`。
>   - **补齐 API 与路由缺口**：`daemon/client.rs` 新增 `optimize_goal`（`POST /api/v1/sessions/{id}:optimize-goal`）与 `edit_session_goal`（`PATCH /api/v1/sessions/{id}/goal`）；`hostRouting.rs` 补齐 `optimizeGoal` / `editSessionGoal`，与 `hostRouting.ts` **80 / 80** 对齐；`DaemonKimiWebApi` 全部公开方法已补齐（剩余 5 个未命中名均为 `private` 内部辅助）。
>   - **补齐 i18n 缺口与旧 key 崩溃修复**：`i18n.rs` 与 10 个分域 `locales/{en,zh}/{status,warnings,commands,settings,inspector}.rs` 同步补齐 **38 × 2** 条缺失词条，实测 `locale_tree()` **`en`: 4693 / 4693 (`miss=0`)、`zh`: 4693 / 4693 (`miss=0`)**，全仓 `MISSING_T_CALLS = 0`（修复了 `CompactionSettings.rs` 实时调用触发 `debug_assert!("missing i18n key")` 的问题）；修复 `QuotaResetCardsSection.rs`（`planUnsupportedTooltip`）、`useTaskList.rs` / `useKimiWebClient.rs`（改用 `format_duration`）、`AskUserTool.rs`（移除不存在的 `tools.ask.label`）。
>   - **上下文压缩轮次提示**：`ContextComposition.rs` 补齐 `compaction_trigger_mode == "turns"` 时使用 `inspector.freeSpaceTurnsHint`（含单测）。
> - **当前静态扫描指标（1636 `.rs` 文件）**：
>   - `TODO_OR_UNIMPL`：**0**。
>   - 12 个源码根（1458 个 TS/Vue/JS 文件）：除浏览器 HTML 预渲染脚本 `apps/desktop/src/renderer/public/boot.js` 外全部已有 Rust 对应文件。
>   - 真实 GPUI `pub fn *_el` 构建器跨文件直接调用：**357 / 357**（另 7 个仅余同文件内部 helper 或非 GPUI DOM 辅助：`to_html_el`、`context_json_el`、`context_tool_el`、`context_part_el`、`register_user_text_el`、`sessions_list_el`、`set_card_el`）。
> - **如实标注尚未完成 / 未验证项**：
>   - 实时 LLM 链路 `WS`/`MAIN` 自测本轮未执行（此前本机配置的 `xingchiapi/gpt-6.3-astra` 触发外部风控熔断 `HTTP 403 pnl_loss_breaker_banned`）。
>   - 185 个非代码静态资源与 75 个 `apps/desktop/{native,build,scripts}` 工程文件未迁入 `rust/desktop/`。
>   - `conversation-rs` 维持 49 条既有 `dead_code` 警告。
>   - 逐文件 100% 担保签收仍为 **0**。
>
> **2026-12-29 历史静态接线与基线状态（保留供对照）**：
> - **纯代码静态扫描最新状态（未运行 Cargo，按用户指令暂停编译与测试；上次 `cargo check -p kimi-desktop` 基线为 `task-4887` 0 errors / 0 `kimi-desktop` warnings，早于 Waves E1–E3、D1–D3、M1–M2、F1–F2 及本轮静态修复）**：
>   - 全仓 **1635** 个 `.rs` 文件（含 145 `mod.rs`）：括号平衡问题 **0**、`todo!`/`unimplemented!` **0**、全仓 `crate::` 路径解析错误 **0**。
>   - 零外部引用模块清零：`app-ui/src/components/ui/` **0**、`app-markdown/src/` **0**、UI 层 **0**、核心层 **0**。
>   - `pub fn *_el` 跨文件直接调用：**117 / 361 → 356 / 361**（仅余 5 个同文件/非 GPUI DOM 辅助）。
>   - 本轮静态审查修复 9 处真实签名/类型/生命周期问题与多处真实数据绑定（详见 [ALIGNMENT.md](ALIGNMENT.md)），但**均未执行编译/单测验证**，且部分 `Desktop::*` 包装函数尚无内部实时调用方。
> - **最近一次已验证全量测试** `task-3798`（Batch 10，早于上述纯代码批次）：**3501 passed; 0 failed; 0 ignored**（6.90s，**0 编译错误、0 `kimi-desktop` 警告**，含 bin 与 test；`conversation-rs` 49 `dead_code` 警告）
> - **原生二进制与端到端自测**：`kimi-desktop.exe`（含 Batch 1–10 全部接线）重建通过（`task-3814`：27.53s，**0 错误、0 `kimi-desktop` 警告**）；离线 `SELFTEST SHOT` 通过（`SHOT_EXIT=0 / png=true / size=14737`，临时日志与 PNG 已清理）；`WS`/`MAIN` 上次在 Batch 1–7 下建会话与 WS 帧流正常（`frames=28-30 settled=true loaded=true`），但当前本机配置的上游模型账号 `xingchiapi/gpt-6.3-astra` 触发风控熔断 **`HTTP 403 pnl_loss_breaker_banned`**（`kimi-code.log`），故未继续向该端点发起 `WS`/`MAIN` 请求（上次无熔断时 `task-3426` 已全 3 项 `EXIT=0` 通过）。
> - **深度缺口复核（2026-12-29 实测，不含测试代码）**：
>   - `DaemonKimiWebApi`（`daemon/client.ts` 共 242 方法）：原全仓生产代码缺失 **86** 个，已全部补齐 — **85 REST/Blob 方法 + `superagent_events_ws_url` + 真实 `SuperAgentSocket` WebSocket 长连接客户端（含 `connect_super_agent_events` 与回环 `TcpListener` 集成测试）**；注：`spawn_super_events` 在当前桌面后端环境中仍保留 SSE（已验证 WS 快照流在此环境无帧，详见 `ws.rs:1238-1241`）。
>   - **全部 `.vue`（332 个）**：**332 / 332 已移植**（含新增 `CompactionSettings.rs`），对应 `.rs` 内直接含 GPUI 构建器 **329 / 332（99.1%）**，余下 **3** 个为 `impl Desktop` 运行时控制器（`App.rs`、`BrowserOverlayMenu.rs`、`PanelTabs.rs`）。
>   - **实时 GPUI 构建器接线（当前最大真实前端缺口）**：统一按不含同文件调用口径复测，全仓 `pub fn *_el` 共 **361** 个，**117** 个已被跨文件实时调用（尚余 **244** 个待逐批接入）；Batch 8–10 新增接入 `MessageTime`、`StatusGlyph`、`SessionPullRequestState`（`ContextPanel` + `SidebarRows`）、`PanelTabLabel`（`panel-tab-preview`）、`mobile_session_row`（`MobileSwitcherSheet`），并以逻辑函数复用形式接入 `DiffView`、`JsonTree`、`ContextPartView`、`ContextItemDialog`、`UserMenuWorkspaceItem`、`PanelLauncher`、`FeedbackGuideLink`（共 21 个核查模块全部确认有真实生产调用方）。注：`117 / 361` 低于前版记录 `123 / 360`，系本次脚本严格排除同文件调用与非 `*_el` 符号所致，以本次严格口径为准。
>   - **核心模块连通性复核**：`backend/browser` 仅 `browser-agent-service.rs` 与 `browser-session-service.rs` 无外部 Rust 调用（运行时由嵌入式 TS/Bun 后端承载）；`main/app` 仅 `failure-dialog.rs` 无外部调用。
>   - **12 个源码根文件覆盖**：`app-core` 165/165、`app-client` 228/228（本轮补齐 `useSideChat`/`usePromptPipeline`/`useSessionAdmin`）、`app-components` 313/313、`app-composer` 63/63、`app-markdown` 31/31、`app-ui` 52/52、`app-i18n` 106/106、`transcript` 27/27、`backend` 6/6、`shared` 42/42；`renderer` 219/220（仅浏览器 pre-paint 脚本 `public/boot.js`）；`main/browser/*` 10 个文件位于 `rust/desktop/src/apps/desktop/src/backend/browser/*`。
>   - **原子写入加固**：`useCliSessionImportNotice.rs` 与 `useRunningSendMode.rs` 的 `desktop-prefs.json` 写入已改为 `write_atomic_json_sync`。
>   - `RUST_TODO_OR_UNIMPL`：**0**。
>   - `app-client` 严格正则扫描注意：`usePromptPipeline.rs`、`stores/permissions.rs` 等部分方法以 `perm_*` / `impl Desktop` 形式存在，实际未覆盖的核心集中在 `usePanelTabs.ts`、`useWorkspaceFiles.ts`、`usePlugins.ts`、`useAttachmentUpload.ts`、`stores/auth.ts`、`stores/config.ts` 及浏览器/历史/拖拽状态机。
>   - 零外部生产调用 `.rs` 模块（仅 `mod.rs` 声明）：**501 / 1630（30.7%）**（含少量命名扫描误差）。
> - **第三批真实 bug 修复与清理**：`incidents.rs` 修复 `incident_file_name` 本地时间拼接 `Z` 后缀并补 `write_incident`；`region.rs` 补 `refresh_seq`/`when_server_region_source`/`apply_server_region_response_if_current`；`quit-confirm.rs` 补 `restart_title`/`restart_confirm`/`set_quit_confirm_locale`；`port-conversation/src/client.rs` 清零全部 11 条非 `dead_code` 警告（含 `pub enum PartialErr`）。
> - **第二批核心补齐与真实 bug 修复**：补齐 `composerAttachments.rs`（14 个导出函数 + 3 项单测）、`processes.rs`（`ProcessMemoryEntry`/`parse_unix_process_memory`/`read_unix_process_memory` + 单测）、`wireCodec.rs`（3 函数）、`deps.rs`（2 函数）、`permissionMode.rs`（2 函数）；修复 `toolCalls.rs:789` `tag_kind` 回退、 `diagnostics-export.rs:165` 空后缀边界、`gates.rs:237` 随机调用断言。
> - **源码覆盖（12 个源码根）**：先前标记缺失的 `main/diagnostics/telemetry.rs` 与 `shared/feedback-proxy.rs` 均已补齐存在；`usePromptPipeline`/`useSessionAdmin`/`useSideChat`/`pluginErrorMessage`/`webBridgeExtension` 均已迁至 `app-client/src/client/` 与 `app-components/src/settings/`；**仅 `apps/desktop/src/renderer/public/boot.js`（浏览器 localStorage 预渲染脚本）无对应 GPUI 文件**。
> - **i18n `locale_tree()` 复核（Bun 直接加载 TS 与 Rust 对比）**：`en` **4655 / 4655（miss=0, extra=0, phBug=0）**、`zh` **4655 / 4655（miss=0, extra=0, phBug=0）**；原 6 条占位符 bug 已全部修复；剩余 26（`en`）/ 25（`zh`）处差异**全部**为 vue-i18n 字面量转义（`{'|'}` → `|`、`{'@'}` → `@`）。
> - **已修复警告与新近接线**：`pr-preview.rs:714`（`pub enum TarballDownload`）、`feedbackReceipt.rs` 4 处 `let _ = show_feedback_toast(...)`、`browser-agent-service.rs:409` `let _ = self.add_abort_listener(...)` 已消除；`packages/app-components/src/chat/dock/*` 全部 7 个模块与 `LiveCompactionRow`、`TurnFailedCard`、`AnnotationSection`、`AnnotationScroll` 已接入 GPUI 主渲染路径；`stores/goal.rs`、`GoalNotice.rs`、`ManageDeleteList.rs` 已补全并纳入单测；`SubagentGrid.rs`（343）与 `WorkPill.rs`（102）`TS_LINES` 已修正。
> - **仍未消除的真实差距**：非代码静态资源 **185** 个、`apps/desktop/{native,build,scripts}` **75** 个工程文件、部分 `TS_LINES` 漂移（`useKimiWebClient.ts`、`locales/{en,zh}.ts`、`TasksBrowserDialog.vue` 等）、低比率大文件（`daemon/client.ts` / `ConversationPane.vue` / `usePromptPipeline.ts` / `usePanelTabs.ts` / `ModelSelectMenu.vue` 等，注意部分端点已内联在 `backend-process.rs`/`SettingsDialog.rs`）、以及 **`0` 个模块完成 `100% 担保` 逐行签收**。
>
> ---
>
> **原始快照生成时间**：2026-12-29（03:03 扫描快照，保留全量清单供逐项核销；**无 `...` 省略号、无前 N 条截断、无文案 50 字符截断**）
>
> **本版较前版的补全项**：
> 1. **185 个非代码资源**、**`apps/desktop/native`（8）**、**`apps/desktop/build`（39）**、**`apps/desktop/scripts`（28）** 与根目录配置文件 **100% 逐文件列出**。
> 2. **5 个外部 `@moonshot-ai/*` 依赖包** 补齐 `apps/desktop/src/` 中的**确切导入文件与导入路径**。
> 3. **全部 `233 + 98 = 331` 个 `.vue` 文件**（含 `36 + 44 = 80` 个 GPUI 渲染与 `197 + 54 = 251` 个纯逻辑移植）**100% 逐文件列出**。
> 4. **154 个候选缺失导出符号文件** 不再截断前 6 个，全部符号按 **「全仓无同名/snake_case（204）」** 与 **「仅见于其他文件（110）」** 两类**完整列出**。
> 5. **i18n 全量差异零截断**：**6 条占位符不匹配 bug**、**55 条完整文案值差异**、**8 文件 / 56 条冗余旧词条全名**、**36 个 `locale_tree()` 缺失/多出键全名**、**`en`/`zh` 全部缺失键名**。
> 6. 补充 **455 个未声明 `TS_SOURCE` 的 Rust 文件统计**、**`kimi-desktop` 37 条编译警告分类**（含 5 条 `unused_must_use` 与 `private_interfaces`）、`SingleModelEffortPicker.rs` 2 处失败精确原因。
>
> **编译与测试基线**：
> - 非测试主二进制检查 `rust\build-spike.bat check -p kimi-desktop --bin kimi-desktop`（`task-1546`）：**0 错误**（`kimi-desktop` 37 warnings；`conversation-rs` 60 warnings；`nix v0.28.0` future-incompat）
> - 干净全量测试 `task-1528`：**3360 passed; 0 failed; 0 ignored**
> - 外部并发进程扩充 `settings/` 后测试总数升至 **3383**；`task-1584` 中 `SingleModelEffortPicker.rs` 余 **2 处**断言失败（L838、L889）
> - `rust/Cargo.toml` workspace 成员为 `["desktop-spike", "desktop"]`，`exclude = ["port-conversation"]`

---

## 一、全局总览

| 维度 | 实测数量 | 说明 |
|---|---:|---|
| TS/Vue/JS 源码总数（12 个源码根） | **1460** | 排除测试/类型声明/`node_modules`/`dist`/`out` |
| 直接匹配（同名路径或 `TS_SOURCE` 一致） | **1440** | `98.6%` |
| 路径未直接匹配 | **20** | **17 个为路径迁移**，**3 个为真正缺失**（见 2.1/2.2） |
| Rust `.rs` 源码总数（不含 `mod.rs`） | **1483** | 另有 `145` 个 `mod.rs` |
| Rust 未声明 `TS_SOURCE`（非 `index.rs`） | **455** | 含 GPUI 壳、早期手工移植文件及辅助模块 |
| `packages/app-components/src/` `.vue` | **233** | GPUI 渲染 **36** / 纯逻辑 **197**（0 个占位） |
| `apps/desktop/src/renderer/` `.vue` | **98** | GPUI 渲染 **44** / 纯逻辑 **54**（0 个占位） |
| 非代码静态资源（12 个源码根） | **185** | `rust/desktop/` 对应 **0** 个（见 2.5 全量清单） |
| `apps/desktop/` 非 `src` 工程文件 | **75** | `native/` 8, `build/` 39, `scripts/` 28（见 2.6 全量清单） |
| `apps/desktop/` 根目录配置文件 | **12** | 见 2.6 |
| `apps/desktop/` TS/JS 测试文件 | **412** | Rust 侧为内嵌 `#[cfg(test)]` 单测 |
| `TS_LINES` 漂移 > 5 行 | **78** | TS 源在移植后发生增删（见 4.1） |
| Rust 行数显著偏短（TS ≥ 80L 且 RS < 45%） | **134** | 见 4.2 |
| 候选缺失导出函数/类文件（启发式） | **154 文件** | 全仓无匹配 **204** / 仅见于其他文件 **110**（见 4.3 全量明细） |
| `en` / `zh` `locale_entries` 缺口 | **285 / 285** | 扣除 `i18n.rs` 内联兜底后，**全仓真缺 164 / 164**（见 6.5） |
| **i18n 占位符不匹配 bug（高危）** | **6** | 见 6.1 |
| i18n 文案值差异（完整对比） | **55** | 见 6.2 |
| Rust `locale_entries` 冗余旧词条 | **8 文件 / 56 条** | 见 6.3 |
| `locale_tree()` 与 TS 不一致文件 | **36** | 见 6.4 |
| 残余 `todo!()` / `unimplemented!()` / `best-effort` / `TODO` / `FIXME` / `unported` | **0** | 已全仓清零 |
| `ALIGNMENT.md` 已确认 100% 担保签收模块 | **0** | 尚未逐文件完成 100% 对照签收 |

### 1.1 未纳入 12 个源码根的 5 个 `@moonshot-ai/*` 桌面端依赖包（含导入位置）

#### `@moonshot-ai/agent-core-v2`（被 18 个桌面端文件导入）
- `apps/desktop/src/backend/desktopBackend.ts` → `@moonshot-ai/agent-core-v2`, `@moonshot-ai/agent-core-v2/os/backends/node-local/hostServices`
- `apps/desktop/src/backend/diagnostics/inbox.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/backend/diagnostics/telemetry.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/backend/diagnostics/track.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/browser/browser-agent-service.ts` → `@moonshot-ai/agent-core-v2`, `@moonshot-ai/agent-core-v2/agent/toolExecutor/toolExecutor`
- `apps/desktop/src/main/browser/browser-crop.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/browser/browser-dialog-reminder.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/browser/browser-feature.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/browser/browser-host-contract.ts` → `@moonshot-ai/agent-core-v2`, `@moonshot-ai/agent-core-v2/_base/event`, `@moonshot-ai/agent-core-v2/mcpCore/types`
- `apps/desktop/src/main/browser/browser-host.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/browser/browser-image.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/browser/browser-page.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/browser/browser-session-service.ts` → `@moonshot-ai/agent-core-v2`, `@moonshot-ai/agent-core-v2/_base/event`
- `apps/desktop/src/main/browser/browser-test-endpoint.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/diagnostics/telemetry.ts` → `@moonshot-ai/agent-core-v2`
- `apps/desktop/src/main/server/backend-process.ts` → `@moonshot-ai/agent-core-v2/os/backends/node-local/hostServices`
- `apps/desktop/src/main/server/windows-bash-runtime.ts` → `@moonshot-ai/agent-core-v2/_base/execEnv/environmentProbe`, `@moonshot-ai/agent-core-v2/os/backends/node-local/hostServices`
- `apps/desktop/src/shared/feedback-proxy.ts` → `@moonshot-ai/agent-core-v2/_base/utils/proxy`

#### `@moonshot-ai/kap-server`（被 8 个桌面端文件导入）
- `apps/desktop/src/backend/auth.ts` → `@moonshot-ai/kap-server`
- `apps/desktop/src/backend/desktopBackend.ts` → `@moonshot-ai/kap-server`
- `apps/desktop/src/backend/entry.ts` → `@moonshot-ai/kap-server`
- `apps/desktop/src/main/server/server-log.ts` → `@moonshot-ai/kap-server`
- `apps/desktop/src/renderer/components/feedback/GlobalFeedbackDialog.vue` → `@moonshot-ai/kap-server/protocol/feedback-contact`
- `apps/desktop/src/renderer/components/feedback/TurnFeedbackPopover.vue` → `@moonshot-ai/kap-server/protocol/feedback-contact`
- `apps/desktop/src/renderer/composables/useDesktopFeedback.ts` → `@moonshot-ai/kap-server/protocol/feedback-contact`, `@moonshot-ai/kap-server/protocol/feedback-reasons`
- `apps/desktop/src/renderer/lib/feedbackTelemetry.ts` → `@moonshot-ai/kap-server/protocol/error-codes`

#### `@moonshot-ai/kimi-code-account`（被 1 个桌面端文件导入）
- `apps/desktop/src/main/app/identity.ts` → `@moonshot-ai/kimi-code-account`

#### `@moonshot-ai/kimi-code-sdk`（被 5 个桌面端文件导入）
- `apps/desktop/src/backend/desktopBackend.ts` → `@moonshot-ai/kimi-code-sdk`, `@moonshot-ai/kimi-code-sdk/runtime`
- `apps/desktop/src/backend/diagnostics/telemetry.ts` → `@moonshot-ai/kimi-code-sdk`
- `apps/desktop/src/backend/entry.ts` → `@moonshot-ai/kimi-code-sdk`, `@moonshot-ai/kimi-code-sdk/runtime`
- `apps/desktop/src/main/diagnostics/telemetry.ts` → `@moonshot-ai/kimi-code-sdk`
- `apps/desktop/src/shared/identity.ts` → `@moonshot-ai/kimi-code-sdk`

#### `@moonshot-ai/vite-preset`（被 1 个桌面端文件导入）
- `apps/desktop/src/renderer/env.d.ts` → `@moonshot-ai/vite-preset/icons`, `@moonshot-ai/vite-preset/worker`

*(注：`rust/` 同级独立目录/crate 还有 `desktop-spike/`、`port-conversation/`、`memory-llm/`、`spark-cuda/`，其中 `port-conversation` 在 `rust/Cargo.toml` 中被 `exclude`。)*

---

## 二、文件缺失、路径迁移、非代码资源与工程目录（全量无截断）

### 2.1 真正缺失的源码文件（3 个）

| TS/JS 源路径 | 行数 | 说明 / 影响 |
|---|---:|---|
| `apps/desktop/src/main/diagnostics/telemetry.ts` | 161 | 无 `main/diagnostics/telemetry.rs`（`backend/diagnostics/telemetry.rs` 已存在，主进程侧分散在 `track.rs`/`telemetry-events.rs`） |
| `apps/desktop/src/renderer/public/boot.js` | 89 | 浏览器渲染器启动前静态引导脚本（GPUI 桌面端无 HTML 引导页） |
| `apps/desktop/src/shared/feedback-proxy.ts` | 70 | 无 `shared/feedback-proxy.rs`（主进程侧已有 `main/server/feedback-proxy.rs`） |

### 2.2 路径迁移但已有实现的文件（17 个未直接匹配 + 11 个同组 `.vue`）

**A. `apps/desktop/src/main/browser/*` → `rust/desktop/src/apps/desktop/src/backend/browser/*`（10 个）**
*(TS `apps/desktop/src/backend/` 仅有 `auth.ts`, `desktopBackend.ts`, `entry.ts`, `diagnostics/{inbox,telemetry,track}.ts`，无 `backend/browser/`)*
- `browser-agent-service.ts` → `backend/browser/browser-agent-service.rs`（2523L）
- `browser-dialog-reminder.ts` → `backend/browser/browser-dialog-reminder.rs`（177L）
- `browser-feature.ts` → `backend/browser/browser-feature.rs`（67L）
- `browser-host.ts` → `backend/browser/browser-host.rs`（695L）
- `browser-host-contract.ts` → `backend/browser/browser-host-contract.rs`（263L）
- `browser-session-service.ts` → `backend/browser/browser-session-service.rs`（529L）
- `browser-test-endpoint.ts` → `backend/browser/browser-test-endpoint.rs`（187L）
- `browser-tool.ts` → `backend/browser/browser-tool.rs`（1221L）
- `host.ts` → `backend/browser/host.rs`（115L）
- `host-client.ts` → `backend/browser/host-client.rs`（1110L）
*(同目录另有 `browser-subagent-control.rs`, `browser-tool-output.rs`, `browser-tool-schema.rs`。)*

**B. `packages/app-client/src/composables/*` → `rust/desktop/src/packages/app-client/src/client/*`（3 个）**
- `usePromptPipeline.ts` → `client/usePromptPipeline.rs`
- `useSessionAdmin.ts` → `client/useSessionAdmin.rs`
- `useSideChat.ts` → `client/useSideChat.rs`

**C. `packages/app-components/src/extensions/plugins/*` → `rust/desktop/src/packages/app-components/src/settings/*`（15 个）**
- 未直接匹配的 4 个：`pluginErrorMessage.ts`、`usePluginCapabilityGuides.ts`、`webBridgeExtension.ts`、`WebBridgeGuideDialog.vue`
- 其余 11 个 `.vue`：`AddPluginDialog`, `InstalledPlugins`, `PluginActions`, `PluginCapabilities`, `PluginDetails`, `PluginIcon`, `PluginMarketplace`, `PluginMembershipBadge`, `PluginRow`, `PluginSectionList`, `PluginStatus`（全部位于 `settings/*.rs`）

### 2.3 Rust 侧无对应 TS 的额外模块（30 个）

- **GPUI 主壳与渲染拆分（12）**：`main.rs`, `prelude.rs`, `apps/desktop/src/main/browser/{bridge,live,view}.rs`, `apps/desktop/src/renderer/components/{ConversationTurns,DesktopEvents,DesktopRenderState,DesktopRoot,RenderMainPrep,RenderPrepared,SidebarRows}.rs`
- **布局/转换/辅助（17）**：`apps/desktop/src/main/release/configured-channel.rs`, `apps/desktop/src/renderer/lib/{layout,turnLines}.rs`, `apps/desktop/src/renderer/screenshot/model.rs`, `packages/app-client/src/client/appTypes.rs`, `packages/app-client/src/panel/panelTabDrag.rs`, `packages/app-core/src/api/pathEncoding.rs`, `packages/app-core/src/client/httpHelpers.rs`, `packages/app-core/src/conversation/port.rs`, `packages/app-core/src/lib/{browserReference,goalJudge,htmlEscape,modelSelectMenu,nativeMenu}.rs`, `packages/app-markdown/src/lib/markdownEscape.rs`, `packages/app-ui/src/theme.rs`, `packages/app-i18n/src/i18n.rs`（3888L 聚合翻译引擎）
- *(说明：`backend/browser/{browser-subagent-control,browser-tool-output,browser-tool-schema}.rs` 对应 `main/browser/*` 同名 TS，已计入路径映射。)*

### 2.4 无 `fn` 函数体的非 barrel / 非 locale 文件（11 个）

`apps/desktop/src/renderer/api/types.rs`, `apps/desktop/src/renderer/components/RenderPrepared.rs`, `apps/desktop/src/renderer/lib/layout.rs`, `apps/desktop/src/renderer/types.rs`, `apps/desktop/src/renderer/web-stubs/EmptyComponent.rs`, `packages/app-components/src/worktree/manageDeleteList.rs`, `packages/app-core/src/client/browserPanelState.rs`, `packages/app-core/src/conversation/port.rs`, `packages/app-i18n/src/constants.rs`, `packages/app-ui/src/composables/pointerMovement.rs`, `prelude.rs`

### 2.5 全部 185 个非代码静态资源（`rust/desktop/` 对应 0 个）

> 说明：GPUI 桌面端目前使用 `gpui-kit-assets` / Unicode 符号 / 内联布局样式替代 Web CSS 与 SVG 图标，未将下列文件拷贝或编译进 `rust/desktop/`。

- `apps/desktop/src/renderer/assets/app-icons/arc.png`
- `apps/desktop/src/renderer/assets/app-icons/brave.png`
- `apps/desktop/src/renderer/assets/app-icons/chrome.png`
- `apps/desktop/src/renderer/assets/app-icons/cursor.png`
- `apps/desktop/src/renderer/assets/app-icons/edge.png`
- `apps/desktop/src/renderer/assets/app-icons/explorer.png`
- `apps/desktop/src/renderer/assets/app-icons/finder.png`
- `apps/desktop/src/renderer/assets/app-icons/firefox.png`
- `apps/desktop/src/renderer/assets/app-icons/ghostty.png`
- `apps/desktop/src/renderer/assets/app-icons/git-bash.png`
- `apps/desktop/src/renderer/assets/app-icons/iterm2.png`
- `apps/desktop/src/renderer/assets/app-icons/kitty.png`
- `apps/desktop/src/renderer/assets/app-icons/preview.png`
- `apps/desktop/src/renderer/assets/app-icons/safari.png`
- `apps/desktop/src/renderer/assets/app-icons/terminal.png`
- `apps/desktop/src/renderer/assets/app-icons/vscode-insiders.png`
- `apps/desktop/src/renderer/assets/app-icons/vscode.png`
- `apps/desktop/src/renderer/assets/app-icons/warp.png`
- `apps/desktop/src/renderer/assets/app-icons/windows-terminal.png`
- `apps/desktop/src/renderer/assets/app-icons/xcode.png`
- `apps/desktop/src/renderer/assets/app-icons/zed.png`
- `apps/desktop/src/renderer/browser-control.html`
- `apps/desktop/src/renderer/browser-overlay.html`
- `apps/desktop/src/renderer/capture-host/index.html`
- `apps/desktop/src/renderer/components/chat/session-info-heading.css`
- `apps/desktop/src/renderer/components/feedback/assets/add-media.svg`
- `apps/desktop/src/renderer/components/feedback/assets/checked-option.svg`
- `apps/desktop/src/renderer/components/feedback/assets/dialog-close.svg`
- `apps/desktop/src/renderer/components/feedback/assets/dislike.svg`
- `apps/desktop/src/renderer/components/feedback/assets/drop-full.svg`
- `apps/desktop/src/renderer/components/feedback/assets/drop-media.svg`
- `apps/desktop/src/renderer/components/feedback/assets/help.svg`
- `apps/desktop/src/renderer/components/feedback/assets/like.svg`
- `apps/desktop/src/renderer/components/feedback/assets/play-media.svg`
- `apps/desktop/src/renderer/components/feedback/assets/remove-media.svg`
- `apps/desktop/src/renderer/components/feedback/assets/submit-error.svg`
- `apps/desktop/src/renderer/components/feedback/assets/unchecked-option.svg`
- `apps/desktop/src/renderer/components/feedback/global-feedback.css`
- `apps/desktop/src/renderer/components/mobile/mobile-shared.css`
- `apps/desktop/src/renderer/index.html`
- `apps/desktop/src/renderer/pin/index.html`
- `apps/desktop/src/renderer/pin/pin.css`
- `apps/desktop/src/renderer/public/favicon.ico`
- `apps/desktop/src/renderer/screenshot/index.html`
- `apps/desktop/src/renderer/screenshot/screenshot.css`
- `apps/desktop/src/renderer/style.css`
- `packages/app-client/src/lib/mediaPreview.css`
- `packages/app-components/src/assets/mascot/kimi_avatar_default.riv`
- `packages/app-components/src/chat/clamp-toggle.css`
- `packages/app-components/src/chat/markdown-wide-table.css`
- `packages/app-components/src/composer/model-menu-caption.css`
- `packages/app-components/src/lib/anchored-menu.css`
- `packages/app-components/src/lib/chip-trigger.css`
- `packages/app-components/src/lib/disclosure-head.css`
- `packages/app-components/src/lib/dock-card.css`
- `packages/app-components/src/lib/drop-card.css`
- `packages/app-components/src/lib/hover-card.css`
- `packages/app-components/src/lib/locate-flash.css`
- `packages/app-components/src/lib/panel-file-head.css`
- `packages/app-components/src/settings/assets/AdobeBlank2-OFL.txt`
- `packages/app-components/src/settings/assets/AdobeBlank2.otf.woff`
- `packages/app-components/src/settings/plan-usage.css`
- `packages/app-components/src/settings/settings-common.css`
- `packages/app-components/src/settings/settings-row-label.css`
- `packages/app-components/src/sidebar/sidebar-empty.css`
- `packages/app-components/src/sidebar/sidebar-row-button.css`
- `packages/app-markdown/src/codeScrollbars.css`
- `packages/app-ui/src/icons/kimi/add-conversation.svg`
- `packages/app-ui/src/icons/kimi/add.svg`
- `packages/app-ui/src/icons/kimi/archive.svg`
- `packages/app-ui/src/icons/kimi/arrow-down.svg`
- `packages/app-ui/src/icons/kimi/arrow-left.svg`
- `packages/app-ui/src/icons/kimi/arrow-right.svg`
- `packages/app-ui/src/icons/kimi/arrow-up.svg`
- `packages/app-ui/src/icons/kimi/at.svg`
- `packages/app-ui/src/icons/kimi/browser-pointer.svg`
- `packages/app-ui/src/icons/kimi/browser.svg`
- `packages/app-ui/src/icons/kimi/check-check.svg`
- `packages/app-ui/src/icons/kimi/check.svg`
- `packages/app-ui/src/icons/kimi/checkbox-checked.svg`
- `packages/app-ui/src/icons/kimi/chevron-down.svg`
- `packages/app-ui/src/icons/kimi/chevron-right.svg`
- `packages/app-ui/src/icons/kimi/chevron-up.svg`
- `packages/app-ui/src/icons/kimi/circle-check-filled.svg`
- `packages/app-ui/src/icons/kimi/circle-check.svg`
- `packages/app-ui/src/icons/kimi/circle-empty.svg`
- `packages/app-ui/src/icons/kimi/clip.svg`
- `packages/app-ui/src/icons/kimi/clock.svg`
- `packages/app-ui/src/icons/kimi/close.svg`
- `packages/app-ui/src/icons/kimi/collapse.svg`
- `packages/app-ui/src/icons/kimi/comment.svg`
- `packages/app-ui/src/icons/kimi/copy.svg`
- `packages/app-ui/src/icons/kimi/dark-mode.svg`
- `packages/app-ui/src/icons/kimi/download.svg`
- `packages/app-ui/src/icons/kimi/edit.svg`
- `packages/app-ui/src/icons/kimi/expand.svg`
- `packages/app-ui/src/icons/kimi/feedback.svg`
- `packages/app-ui/src/icons/kimi/file-text.svg`
- `packages/app-ui/src/icons/kimi/file.svg`
- `packages/app-ui/src/icons/kimi/folder-jump.svg`
- `packages/app-ui/src/icons/kimi/folder-open.svg`
- `packages/app-ui/src/icons/kimi/folder-plus.svg`
- `packages/app-ui/src/icons/kimi/folder-tree.svg`
- `packages/app-ui/src/icons/kimi/folder.svg`
- `packages/app-ui/src/icons/kimi/follow-system.svg`
- `packages/app-ui/src/icons/kimi/full-access.svg`
- `packages/app-ui/src/icons/kimi/gen-title.svg`
- `packages/app-ui/src/icons/kimi/git-branch-cloud.svg`
- `packages/app-ui/src/icons/kimi/git-fork-cloud.svg`
- `packages/app-ui/src/icons/kimi/git-fork-off.svg`
- `packages/app-ui/src/icons/kimi/globe.svg`
- `packages/app-ui/src/icons/kimi/grip.svg`
- `packages/app-ui/src/icons/kimi/hand.svg`
- `packages/app-ui/src/icons/kimi/histogram.svg`
- `packages/app-ui/src/icons/kimi/image-failed.svg`
- `packages/app-ui/src/icons/kimi/image.svg`
- `packages/app-ui/src/icons/kimi/info.svg`
- `packages/app-ui/src/icons/kimi/key-arrow-down.svg`
- `packages/app-ui/src/icons/kimi/key-arrow-left.svg`
- `packages/app-ui/src/icons/kimi/key-arrow-right.svg`
- `packages/app-ui/src/icons/kimi/key-arrow-up.svg`
- `packages/app-ui/src/icons/kimi/key-backspace.svg`
- `packages/app-ui/src/icons/kimi/key-command.svg`
- `packages/app-ui/src/icons/kimi/key-control.svg`
- `packages/app-ui/src/icons/kimi/key-enter.svg`
- `packages/app-ui/src/icons/kimi/key-option.svg`
- `packages/app-ui/src/icons/kimi/key-plus.svg`
- `packages/app-ui/src/icons/kimi/key-shift.svg`
- `packages/app-ui/src/icons/kimi/key-tab.svg`
- `packages/app-ui/src/icons/kimi/keyboard.svg`
- `packages/app-ui/src/icons/kimi/kimi.svg`
- `packages/app-ui/src/icons/kimi/left-panel-expand.svg`
- `packages/app-ui/src/icons/kimi/left-panel.svg`
- `packages/app-ui/src/icons/kimi/light-mode.svg`
- `packages/app-ui/src/icons/kimi/link.svg`
- `packages/app-ui/src/icons/kimi/list.svg`
- `packages/app-ui/src/icons/kimi/mail.svg`
- `packages/app-ui/src/icons/kimi/mcp.svg`
- `packages/app-ui/src/icons/kimi/microscope.svg`
- `packages/app-ui/src/icons/kimi/minus.svg`
- `packages/app-ui/src/icons/kimi/model.svg`
- `packages/app-ui/src/icons/kimi/more.svg`
- `packages/app-ui/src/icons/kimi/music.svg`
- `packages/app-ui/src/icons/kimi/pause.svg`
- `packages/app-ui/src/icons/kimi/pencil.svg`
- `packages/app-ui/src/icons/kimi/pin-to-top.svg`
- `packages/app-ui/src/icons/kimi/play.svg`
- `packages/app-ui/src/icons/kimi/plugin.svg`
- `packages/app-ui/src/icons/kimi/power.svg`
- `packages/app-ui/src/icons/kimi/question.svg`
- `packages/app-ui/src/icons/kimi/refresh.svg`
- `packages/app-ui/src/icons/kimi/right-panel-expand.svg`
- `packages/app-ui/src/icons/kimi/right-panel.svg`
- `packages/app-ui/src/icons/kimi/robot.svg`
- `packages/app-ui/src/icons/kimi/screenshot.svg`
- `packages/app-ui/src/icons/kimi/search.svg`
- `packages/app-ui/src/icons/kimi/send.svg`
- `packages/app-ui/src/icons/kimi/server.svg`
- `packages/app-ui/src/icons/kimi/session-info.svg`
- `packages/app-ui/src/icons/kimi/setting.svg`
- `packages/app-ui/src/icons/kimi/shield-question.svg`
- `packages/app-ui/src/icons/kimi/side-chat.svg`
- `packages/app-ui/src/icons/kimi/sign-in.svg`
- `packages/app-ui/src/icons/kimi/sign-out.svg`
- `packages/app-ui/src/icons/kimi/skill.svg`
- `packages/app-ui/src/icons/kimi/sliders.svg`
- `packages/app-ui/src/icons/kimi/stop.svg`
- `packages/app-ui/src/icons/kimi/tab-close-others.svg`
- `packages/app-ui/src/icons/kimi/tab-close-right.svg`
- `packages/app-ui/src/icons/kimi/tab-new-right.svg`
- `packages/app-ui/src/icons/kimi/target.svg`
- `packages/app-ui/src/icons/kimi/task.svg`
- `packages/app-ui/src/icons/kimi/terminal.svg`
- `packages/app-ui/src/icons/kimi/thinking.svg`
- `packages/app-ui/src/icons/kimi/todo.svg`
- `packages/app-ui/src/icons/kimi/translate.svg`
- `packages/app-ui/src/icons/kimi/trash.svg`
- `packages/app-ui/src/icons/kimi/undo.svg`
- `packages/app-ui/src/icons/kimi/unpin-from-top.svg`
- `packages/app-ui/src/icons/kimi/user.svg`
- `packages/app-ui/src/icons/kimi/view-switch.svg`
- `packages/app-ui/src/icons/kimi/warning.svg`
- `packages/app-ui/src/markdown-tokens.css`
- `packages/app-ui/src/menu-layer.css`
- `packages/app-ui/src/style.css`

### 2.6 `apps/desktop/` 原生工具、打包与脚本目录（全量列出）

#### `apps/desktop/native/`（8 个）
- `apps/desktop/native/clamshell-tool/build.mjs`
- `apps/desktop/native/clamshell-tool/main.c`
- `apps/desktop/native/screenshot-window-list/build.mjs`
- `apps/desktop/native/screenshot-window-list/macos/capture.mm`
- `apps/desktop/native/screenshot-window-list/macos/main.swift`
- `apps/desktop/native/screenshot-window-list/macos/overlay.mm`
- `apps/desktop/native/screenshot-window-list/windows/json-escape.h`
- `apps/desktop/native/screenshot-window-list/windows/main.cpp`

#### `apps/desktop/build/`（39 个）
- `apps/desktop/build/backend/entry.js`
- `apps/desktop/build/backend/kimi-desktop-backend.exe`
- `apps/desktop/build/backend/kimi_edge_native.node`
- `apps/desktop/build/entitlements.mac.plist`
- `apps/desktop/build/icon-canary-dark.png`
- `apps/desktop/build/icon-canary.icns`
- `apps/desktop/build/icon-canary.ico`
- `apps/desktop/build/icon-canary.png`
- `apps/desktop/build/icon-dark.png`
- `apps/desktop/build/icon-preview-dark.png`
- `apps/desktop/build/icon-preview.icns`
- `apps/desktop/build/icon-preview.ico`
- `apps/desktop/build/icon-preview.png`
- `apps/desktop/build/icon.icns`
- `apps/desktop/build/icon.ico`
- `apps/desktop/build/icon.png`
- `apps/desktop/build/installer-canary.nsh`
- `apps/desktop/build/installer-stable.nsh`
- `apps/desktop/build/installer.nsh`
- `apps/desktop/build/linux/com.kimi.code.desktop.metainfo.xml`
- `apps/desktop/build/lproj/zh_CN.lproj/InfoPlist.strings`
- `apps/desktop/build/protocol-registration.nsh`
- `apps/desktop/build/tray.ico`
- `apps/desktop/build/tray.png`
- `apps/desktop/build/tray@2x.png`
- `apps/desktop/build/trayTemplate.png`
- `apps/desktop/build/trayTemplate@2x.png`
- `apps/desktop/build/windows-bash-licenses/BSD-3-Clause.txt`
- `apps/desktop/build/windows-bash-licenses/GFDL-1.3-or-later.txt`
- `apps/desktop/build/windows-bash-licenses/GPL-2.0-or-later.txt`
- `apps/desktop/build/windows-bash-licenses/GPL-3.0-or-later.txt`
- `apps/desktop/build/windows-bash-licenses/LGPL-2.1-or-later.txt`
- `apps/desktop/build/windows-bash-licenses/LGPL-3.0-or-later.txt`
- `apps/desktop/build/windows-bash-licenses/MIT.txt`
- `apps/desktop/build/windows-bash-licenses/PCRE-8.45-LICENCE.txt`
- `apps/desktop/build/windows-bash-licenses/PCRE2-10.49-LICENCE.txt`
- `apps/desktop/build/windows-bash-licenses/SOURCE.json`
- `apps/desktop/build/windows-bash-licenses/bzip2-1.0.8-LICENSE.txt`
- `apps/desktop/build/windows-bash-packages.lock.json`

#### `apps/desktop/scripts/`（28 个）
- `apps/desktop/scripts/browser-aot-plugin.d.mts`
- `apps/desktop/scripts/browser-aot-plugin.mjs`
- `apps/desktop/scripts/browser-aot-registry.ts`
- `apps/desktop/scripts/build-backend.mjs`
- `apps/desktop/scripts/check-prevent-sleep.mjs`
- `apps/desktop/scripts/check-screenshot-editor.mjs`
- `apps/desktop/scripts/check-screenshot-pin.mjs`
- `apps/desktop/scripts/ci/macos-sign-cleanup.sh`
- `apps/desktop/scripts/ci/macos-sign-setup.sh`
- `apps/desktop/scripts/ci/select-e2e-specs.d.mts`
- `apps/desktop/scripts/ci/select-e2e-specs.mjs`
- `apps/desktop/scripts/dev-shutdown.d.mts`
- `apps/desktop/scripts/dev-shutdown.mjs`
- `apps/desktop/scripts/dev.mjs`
- `apps/desktop/scripts/e2e-lint-plugin.mjs`
- `apps/desktop/scripts/kimi-core-version.mjs`
- `apps/desktop/scripts/package-local-macos.sh`
- `apps/desktop/scripts/pr-preview-compat.d.mts`
- `apps/desktop/scripts/pr-preview-compat.mjs`
- `apps/desktop/scripts/prepare-windows-bash.mjs`
- `apps/desktop/scripts/raw-text-plugin.mjs`
- `apps/desktop/scripts/rebuild-native.mjs`
- `apps/desktop/scripts/stage-pr-preview-package.d.mts`
- `apps/desktop/scripts/stage-pr-preview-package.mjs`
- `apps/desktop/scripts/test-plan.d.mts`
- `apps/desktop/scripts/test-plan.mjs`
- `apps/desktop/scripts/test.mjs`
- `apps/desktop/scripts/verify-windows-bash.sh`

#### `apps/desktop/` 根目录文件（12 个）
- `apps/desktop/.gitignore`
- `apps/desktop/CHANGELOG.md`
- `apps/desktop/electron-builder.config.cjs`
- `apps/desktop/package.json`
- `apps/desktop/tsconfig.json`
- `apps/desktop/tsconfig.renderer.json`
- `apps/desktop/tsconfig.renderer.tsbuildinfo`
- `apps/desktop/tsconfig.tsbuildinfo`
- `apps/desktop/tsdown.config.ts`
- `apps/desktop/vite.renderer.config.ts`
- `apps/desktop/vite.web.config.ts`
- `apps/desktop/vitest.config.ts`

---

## 三、全部 331 个 `.vue` 文件渲染层对照（GPUI vs 纯逻辑）

### 3.1 `packages/app-components/src/` GPUI 渲染（36 个）

| TS `.vue` 路径 | Rust `.rs` 路径 | TS 行 | RS 行 |
|---|---|---:|---:|
| `packages/app-components/src/FilePreviewPanel.vue` | `packages/app-components/src/FilePreviewPanel.rs` | 85 | 258 |
| `packages/app-components/src/FilesPanel.vue` | `packages/app-components/src/FilesPanel.rs` | 277 | 893 |
| `packages/app-components/src/chat/AgentDetailPanel.vue` | `packages/app-components/src/chat/AgentDetailPanel.rs` | 432 | 543 |
| `packages/app-components/src/chat/AgentPanel.vue` | `packages/app-components/src/chat/AgentPanel.rs` | 40 | 578 |
| `packages/app-components/src/chat/ChatPane.vue` | `packages/app-components/src/chat/ChatPane.rs` | 3185 | 1957 |
| `packages/app-components/src/chat/CompactionPanel.vue` | `packages/app-components/src/chat/CompactionPanel.rs` | 86 | 230 |
| `packages/app-components/src/chat/ConversationToc.vue` | `packages/app-components/src/chat/ConversationToc.rs` | 537 | 211 |
| `packages/app-components/src/chat/CronNotice.vue` | `packages/app-components/src/chat/CronNotice.rs` | 137 | 46 |
| `packages/app-components/src/chat/DiffView.vue` | `packages/app-components/src/chat/DiffView.rs` | 699 | 501 |
| `packages/app-components/src/chat/MediaLightbox.vue` | `packages/app-components/src/chat/MediaLightbox.rs` | 484 | 552 |
| `packages/app-components/src/chat/MediaRail.vue` | `packages/app-components/src/chat/MediaRail.rs` | 54 | 40 |
| `packages/app-components/src/chat/NotificationCard.vue` | `packages/app-components/src/chat/NotificationCard.rs` | 383 | 576 |
| `packages/app-components/src/chat/OpenInMenu.vue` | `packages/app-components/src/chat/OpenInMenu.rs` | 266 | 102 |
| `packages/app-components/src/chat/QuestionCard.vue` | `packages/app-components/src/chat/QuestionCard.rs` | 781 | 827 |
| `packages/app-components/src/chat/SideChatPanel.vue` | `packages/app-components/src/chat/SideChatPanel.rs` | 291 | 735 |
| `packages/app-components/src/chat/TurnDiffPanel.vue` | `packages/app-components/src/chat/TurnDiffPanel.rs` | 193 | 64 |
| `packages/app-components/src/chat/TurnFilesSummary.vue` | `packages/app-components/src/chat/TurnFilesSummary.rs` | 333 | 256 |
| `packages/app-components/src/chat/WorkspaceTrustDialog.vue` | `packages/app-components/src/chat/WorkspaceTrustDialog.rs` | 140 | 199 |
| `packages/app-components/src/composer/Composer.vue` | `packages/app-components/src/composer/Composer.rs` | 6457 | 3141 |
| `packages/app-components/src/composer/MentionMenu.vue` | `packages/app-components/src/composer/MentionMenu.rs` | 508 | 166 |
| `packages/app-components/src/composer/ModelSelectMenu.vue` | `packages/app-components/src/composer/ModelSelectMenu.rs` | 1080 | 120 |
| `packages/app-components/src/composer/PromptOptimizeDialog.vue` | `packages/app-components/src/composer/PromptOptimizeDialog.rs` | 151 | 215 |
| `packages/app-components/src/composer/SessionStatsBar.vue` | `packages/app-components/src/composer/SessionStatsBar.rs` | 141 | 252 |
| `packages/app-components/src/composer/SlashMenu.vue` | `packages/app-components/src/composer/SlashMenu.rs` | 261 | 1694 |
| `packages/app-components/src/dialogs/CacheHintDialog.vue` | `packages/app-components/src/dialogs/CacheHintDialog.rs` | 121 | 274 |
| `packages/app-components/src/dialogs/HelpDialog.vue` | `packages/app-components/src/dialogs/HelpDialog.rs` | 85 | 332 |
| `packages/app-components/src/dialogs/ModelSwitchConfirmDialog.vue` | `packages/app-components/src/dialogs/ModelSwitchConfirmDialog.rs` | 166 | 277 |
| `packages/app-components/src/dialogs/SearchSessionsDialog.vue` | `packages/app-components/src/dialogs/SearchSessionsDialog.rs` | 499 | 299 |
| `packages/app-components/src/mobile/MobileTopBar.vue` | `packages/app-components/src/mobile/MobileTopBar.rs` | 147 | 182 |
| `packages/app-components/src/settings/HostsPanel.vue` | `packages/app-components/src/settings/HostsPanel.rs` | 869 | 560 |
| `packages/app-components/src/settings/McpPanel.vue` | `packages/app-components/src/settings/McpPanel.rs` | 454 | 337 |
| `packages/app-components/src/settings/PluginsPanel.vue` | `packages/app-components/src/settings/PluginsPanel.rs` | 679 | 1304 |
| `packages/app-components/src/settings/ProvidersPanel.vue` | `packages/app-components/src/settings/ProvidersPanel.rs` | 313 | 888 |
| `packages/app-components/src/settings/SuperAgentPanel.vue` | `packages/app-components/src/settings/SuperAgentPanel.rs` | 634 | 691 |
| `packages/app-components/src/settings/WorktreesPanel.vue` | `packages/app-components/src/settings/WorktreesPanel.rs` | 366 | 540 |
| `packages/app-components/src/worktree/ManageDialogHost.vue` | `packages/app-components/src/worktree/ManageDialogHost.rs` | 72 | 497 |

### 3.2 `packages/app-components/src/` 纯逻辑移植（197 个）

| TS `.vue` 路径 | Rust `.rs` 路径 | TS 行 | RS 行 |
|---|---|---:|---:|
| `packages/app-components/src/AppToasts.vue` | `packages/app-components/src/AppToasts.rs` | 266 | 47 |
| `packages/app-components/src/ErrorBoundary.vue` | `packages/app-components/src/ErrorBoundary.rs` | 79 | 42 |
| `packages/app-components/src/FilePreview.vue` | `packages/app-components/src/FilePreview.rs` | 970 | 74 |
| `packages/app-components/src/FileTree.vue` | `packages/app-components/src/FileTree.rs` | 386 | 47 |
| `packages/app-components/src/FileTreePositionMenu.vue` | `packages/app-components/src/FileTreePositionMenu.rs` | 59 | 27 |
| `packages/app-components/src/FileTreeRootSelect.vue` | `packages/app-components/src/FileTreeRootSelect.rs` | 131 | 33 |
| `packages/app-components/src/FileTreeSidebar.vue` | `packages/app-components/src/FileTreeSidebar.rs` | 280 | 51 |
| `packages/app-components/src/FileTreeSidebarFrame.vue` | `packages/app-components/src/FileTreeSidebarFrame.rs` | 84 | 32 |
| `packages/app-components/src/GlobalLoading.vue` | `packages/app-components/src/GlobalLoading.rs` | 161 | 65 |
| `packages/app-components/src/HighlightedCode.vue` | `packages/app-components/src/HighlightedCode.rs` | 488 | 44 |
| `packages/app-components/src/HostNotice.vue` | `packages/app-components/src/HostNotice.rs` | 126 | 51 |
| `packages/app-components/src/HtmlOpenActions.vue` | `packages/app-components/src/HtmlOpenActions.rs` | 60 | 35 |
| `packages/app-components/src/KimiCodeWordmark.vue` | `packages/app-components/src/KimiCodeWordmark.rs` | 31 | 28 |
| `packages/app-components/src/KimiMascot.vue` | `packages/app-components/src/KimiMascot.rs` | 180 | 31 |
| `packages/app-components/src/KimiMascotPeek.vue` | `packages/app-components/src/KimiMascotPeek.rs` | 88 | 57 |
| `packages/app-components/src/PinnedSessionList.vue` | `packages/app-components/src/PinnedSessionList.rs` | 911 | 282 |
| `packages/app-components/src/ResizeHandle.vue` | `packages/app-components/src/ResizeHandle.rs` | 96 | 44 |
| `packages/app-components/src/SessionEmojiPicker.vue` | `packages/app-components/src/SessionEmojiPicker.rs` | 217 | 44 |
| `packages/app-components/src/SessionRow.vue` | `packages/app-components/src/SessionRow.rs` | 1166 | 439 |
| `packages/app-components/src/WorkspaceGroup.vue` | `packages/app-components/src/WorkspaceGroup.rs` | 465 | 186 |
| `packages/app-components/src/WorkspaceIcon.vue` | `packages/app-components/src/WorkspaceIcon.rs` | 60 | 40 |
| `packages/app-components/src/admin/FilterSelect.vue` | `packages/app-components/src/admin/FilterSelect.rs` | 92 | 48 |
| `packages/app-components/src/admin/MultiSelectMenu.vue` | `packages/app-components/src/admin/MultiSelectMenu.rs` | 216 | 101 |
| `packages/app-components/src/admin/SessionAdminMenu.vue` | `packages/app-components/src/admin/SessionAdminMenu.rs` | 88 | 60 |
| `packages/app-components/src/admin/SessionAdminPagination.vue` | `packages/app-components/src/admin/SessionAdminPagination.rs` | 139 | 39 |
| `packages/app-components/src/admin/SessionAdminTable.vue` | `packages/app-components/src/admin/SessionAdminTable.rs` | 556 | 75 |
| `packages/app-components/src/admin/SessionAdminView.vue` | `packages/app-components/src/admin/SessionAdminView.rs` | 277 | 40 |
| `packages/app-components/src/auth/PlatformLoginOptions.vue` | `packages/app-components/src/auth/PlatformLoginOptions.rs` | 393 | 148 |
| `packages/app-components/src/chat/ActivityNotice.vue` | `packages/app-components/src/chat/ActivityNotice.rs` | 51 | 70 |
| `packages/app-components/src/chat/ActivityRun.vue` | `packages/app-components/src/chat/ActivityRun.rs` | 373 | 430 |
| `packages/app-components/src/chat/AskAnswerReceipt.vue` | `packages/app-components/src/chat/AskAnswerReceipt.rs` | 51 | 49 |
| `packages/app-components/src/chat/AuthMedia.vue` | `packages/app-components/src/chat/AuthMedia.rs` | 131 | 68 |
| `packages/app-components/src/chat/BashTaskPanel.vue` | `packages/app-components/src/chat/BashTaskPanel.rs` | 267 | 159 |
| `packages/app-components/src/chat/BlockList.vue` | `packages/app-components/src/chat/BlockList.rs` | 51 | 95 |
| `packages/app-components/src/chat/ContextCueRow.vue` | `packages/app-components/src/chat/ContextCueRow.rs` | 61 | 121 |
| `packages/app-components/src/chat/FileContextMenuHost.vue` | `packages/app-components/src/chat/FileContextMenuHost.rs` | 337 | 745 |
| `packages/app-components/src/chat/GoalNotice.vue` | `packages/app-components/src/chat/GoalNotice.rs` | 143 | 18 |
| `packages/app-components/src/chat/HistoryRow.vue` | `packages/app-components/src/chat/HistoryRow.rs` | 21 | 37 |
| `packages/app-components/src/chat/JumpToBottomPill.vue` | `packages/app-components/src/chat/JumpToBottomPill.rs` | 61 | 42 |
| `packages/app-components/src/chat/LiveCompactionRow.vue` | `packages/app-components/src/chat/LiveCompactionRow.rs` | 60 | 62 |
| `packages/app-components/src/chat/MediaThumb.vue` | `packages/app-components/src/chat/MediaThumb.rs` | 424 | 133 |
| `packages/app-components/src/chat/MessageTime.vue` | `packages/app-components/src/chat/MessageTime.rs` | 33 | 36 |
| `packages/app-components/src/chat/QuestionNotificationCard.vue` | `packages/app-components/src/chat/QuestionNotificationCard.rs` | 52 | 110 |
| `packages/app-components/src/chat/RequestDebugRow.vue` | `packages/app-components/src/chat/RequestDebugRow.rs` | 55 | 113 |
| `packages/app-components/src/chat/SelectionActionBubble.vue` | `packages/app-components/src/chat/SelectionActionBubble.rs` | 486 | 794 |
| `packages/app-components/src/chat/SessionContextPrelude.vue` | `packages/app-components/src/chat/SessionContextPrelude.rs` | 290 | 198 |
| `packages/app-components/src/chat/SessionRatingRow.vue` | `packages/app-components/src/chat/SessionRatingRow.rs` | 622 | 598 |
| `packages/app-components/src/chat/StatusGlyph.vue` | `packages/app-components/src/chat/StatusGlyph.rs` | 44 | 63 |
| `packages/app-components/src/chat/StatusPanel.vue` | `packages/app-components/src/chat/StatusPanel.rs` | 224 | 131 |
| `packages/app-components/src/chat/TableSelectionContextMenu.vue` | `packages/app-components/src/chat/TableSelectionContextMenu.rs` | 203 | 126 |
| `packages/app-components/src/chat/ThinkingBlock.vue` | `packages/app-components/src/chat/ThinkingBlock.rs` | 232 | 220 |
| `packages/app-components/src/chat/ToolCall.vue` | `packages/app-components/src/chat/ToolCall.rs` | 69 | 140 |
| `packages/app-components/src/chat/TranscriptList.vue` | `packages/app-components/src/chat/TranscriptList.rs` | 412 | 1000 |
| `packages/app-components/src/chat/TurnFailedCard.vue` | `packages/app-components/src/chat/TurnFailedCard.rs` | 124 | 98 |
| `packages/app-components/src/chat/TurnFold.vue` | `packages/app-components/src/chat/TurnFold.rs` | 417 | 238 |
| `packages/app-components/src/chat/VideoRailPreview.vue` | `packages/app-components/src/chat/VideoRailPreview.rs` | 27 | 37 |
| `packages/app-components/src/chat/VirtualList.vue` | `packages/app-components/src/chat/VirtualList.rs` | 141 | 203 |
| `packages/app-components/src/chat/WorkingIndicator.vue` | `packages/app-components/src/chat/WorkingIndicator.rs` | 97 | 58 |
| `packages/app-components/src/chat/WorkspaceRecentSessions.vue` | `packages/app-components/src/chat/WorkspaceRecentSessions.rs` | 146 | 46 |
| `packages/app-components/src/chat/dock/GoalPanel.vue` | `packages/app-components/src/chat/dock/GoalPanel.rs` | 212 | 135 |
| `packages/app-components/src/chat/dock/PlanPanel.vue` | `packages/app-components/src/chat/dock/PlanPanel.rs` | 116 | 52 |
| `packages/app-components/src/chat/dock/SubagentGrid.vue` | `packages/app-components/src/chat/dock/SubagentGrid.rs` | 235 | 62 |
| `packages/app-components/src/chat/dock/TasksPane.vue` | `packages/app-components/src/chat/dock/TasksPane.rs` | 234 | 54 |
| `packages/app-components/src/chat/dock/TodoCard.vue` | `packages/app-components/src/chat/dock/TodoCard.rs` | 79 | 52 |
| `packages/app-components/src/chat/dock/WorkPanelHead.vue` | `packages/app-components/src/chat/dock/WorkPanelHead.rs` | 87 | 36 |
| `packages/app-components/src/chat/dock/WorkPill.vue` | `packages/app-components/src/chat/dock/WorkPill.rs` | 20 | 34 |
| `packages/app-components/src/chat/tool-calls/AdvisorTool.vue` | `packages/app-components/src/chat/tool-calls/AdvisorTool.rs` | 106 | 93 |
| `packages/app-components/src/chat/tool-calls/AgentTool.vue` | `packages/app-components/src/chat/tool-calls/AgentTool.rs` | 205 | 124 |
| `packages/app-components/src/chat/tool-calls/AskUserTool.vue` | `packages/app-components/src/chat/tool-calls/AskUserTool.rs` | 177 | 112 |
| `packages/app-components/src/chat/tool-calls/BackgroundTaskTool.vue` | `packages/app-components/src/chat/tool-calls/BackgroundTaskTool.rs` | 157 | 91 |
| `packages/app-components/src/chat/tool-calls/BashTool.vue` | `packages/app-components/src/chat/tool-calls/BashTool.rs` | 222 | 84 |
| `packages/app-components/src/chat/tool-calls/BrowserTool.vue` | `packages/app-components/src/chat/tool-calls/BrowserTool.rs` | 57 | 65 |
| `packages/app-components/src/chat/tool-calls/CronTool.vue` | `packages/app-components/src/chat/tool-calls/CronTool.rs` | 191 | 67 |
| `packages/app-components/src/chat/tool-calls/EditTool.vue` | `packages/app-components/src/chat/tool-calls/EditTool.rs` | 161 | 128 |
| `packages/app-components/src/chat/tool-calls/GenericTool.vue` | `packages/app-components/src/chat/tool-calls/GenericTool.rs` | 113 | 62 |
| `packages/app-components/src/chat/tool-calls/GlobTool.vue` | `packages/app-components/src/chat/tool-calls/GlobTool.rs` | 94 | 69 |
| `packages/app-components/src/chat/tool-calls/GoalTool.vue` | `packages/app-components/src/chat/tool-calls/GoalTool.rs` | 53 | 44 |
| `packages/app-components/src/chat/tool-calls/GrepTool.vue` | `packages/app-components/src/chat/tool-calls/GrepTool.rs` | 131 | 105 |
| `packages/app-components/src/chat/tool-calls/McpAuthorizationTool.vue` | `packages/app-components/src/chat/tool-calls/McpAuthorizationTool.rs` | 132 | 60 |
| `packages/app-components/src/chat/tool-calls/MediaTool.vue` | `packages/app-components/src/chat/tool-calls/MediaTool.rs` | 178 | 100 |
| `packages/app-components/src/chat/tool-calls/NotifyUserTool.vue` | `packages/app-components/src/chat/tool-calls/NotifyUserTool.rs` | 83 | 65 |
| `packages/app-components/src/chat/tool-calls/OutputPanel.vue` | `packages/app-components/src/chat/tool-calls/OutputPanel.rs` | 43 | 39 |
| `packages/app-components/src/chat/tool-calls/PlanTool.vue` | `packages/app-components/src/chat/tool-calls/PlanTool.rs` | 132 | 57 |
| `packages/app-components/src/chat/tool-calls/ReadTool.vue` | `packages/app-components/src/chat/tool-calls/ReadTool.rs` | 89 | 118 |
| `packages/app-components/src/chat/tool-calls/SelectToolsTool.vue` | `packages/app-components/src/chat/tool-calls/selectToolsTool.rs` | 150 | 81 |
| `packages/app-components/src/chat/tool-calls/SkillTool.vue` | `packages/app-components/src/chat/tool-calls/SkillTool.rs` | 48 | 67 |
| `packages/app-components/src/chat/tool-calls/SwarmTool.vue` | `packages/app-components/src/chat/tool-calls/SwarmTool.rs` | 580 | 676 |
| `packages/app-components/src/chat/tool-calls/TodoTool.vue` | `packages/app-components/src/chat/tool-calls/TodoTool.rs` | 139 | 97 |
| `packages/app-components/src/chat/tool-calls/ToolDisclosure.vue` | `packages/app-components/src/chat/tool-calls/ToolDisclosure.rs` | 311 | 56 |
| `packages/app-components/src/chat/tool-calls/ToolPanel.vue` | `packages/app-components/src/chat/tool-calls/ToolPanel.rs` | 142 | 54 |
| `packages/app-components/src/chat/tool-calls/WaitForTool.vue` | `packages/app-components/src/chat/tool-calls/WaitForTool.rs` | 204 | 85 |
| `packages/app-components/src/chat/tool-calls/WebFetchTool.vue` | `packages/app-components/src/chat/tool-calls/WebFetchTool.rs` | 43 | 59 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserFacts.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserFacts.rs` | 71 | 43 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserFold.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserFold.rs` | 78 | 45 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserLiveEntry.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserLiveEntry.rs` | 89 | 76 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptStrip.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptStrip.rs` | 80 | 44 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptThumb.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptThumb.rs` | 201 | 113 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptView.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptView.rs` | 59 | 46 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserRetryRun.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserRetryRun.rs` | 111 | 69 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserShot.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserShot.rs` | 211 | 91 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserSources.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserSources.rs` | 403 | 78 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserTable.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserTable.rs` | 93 | 59 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserToolDetails.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserToolDetails.rs` | 421 | 58 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserUrl.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserUrl.rs` | 134 | 105 |
| `packages/app-components/src/chat/tool-calls/browser/BrowserValueView.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserValueView.rs` | 94 | 58 |
| `packages/app-components/src/composer/BrowserReferenceDetails.vue` | `packages/app-components/src/composer/browserReferenceDetails.rs` | 89 | 188 |
| `packages/app-components/src/composer/ComposerMediaRail.vue` | `packages/app-components/src/composer/ComposerMediaRail.rs` | 397 | 90 |
| `packages/app-components/src/composer/ComposerMenuHints.vue` | `packages/app-components/src/composer/ComposerMenuHints.rs` | 36 | 44 |
| `packages/app-components/src/composer/ComposerMenuSectionLabel.vue` | `packages/app-components/src/composer/ComposerMenuSectionLabel.rs` | 20 | 32 |
| `packages/app-components/src/composer/ComposerScreenshotShortcut.vue` | `packages/app-components/src/composer/ComposerScreenshotShortcut.rs` | 62 | 61 |
| `packages/app-components/src/composer/ContextComposition.vue` | `packages/app-components/src/composer/ContextComposition.rs` | 464 | 158 |
| `packages/app-components/src/composer/ContextSummaryBody.vue` | `packages/app-components/src/composer/ContextSummaryBody.rs` | 174 | 55 |
| `packages/app-components/src/composer/LinkCard.vue` | `packages/app-components/src/composer/linkCard.rs` | 183 | 100 |
| `packages/app-components/src/composer/LinkCardHost.vue` | `packages/app-components/src/composer/LinkCardHost.rs` | 11 | 27 |
| `packages/app-components/src/composer/ModelCapabilityInfo.vue` | `packages/app-components/src/composer/ModelCapabilityInfo.rs` | 89 | 28 |
| `packages/app-components/src/composer/ModelMenuOptionRow.vue` | `packages/app-components/src/composer/ModelMenuOptionRow.rs` | 78 | 41 |
| `packages/app-components/src/composer/ModelMenuScrollThumb.vue` | `packages/app-components/src/composer/ModelMenuScrollThumb.rs` | 56 | 26 |
| `packages/app-components/src/composer/ModelMigrationNotice.vue` | `packages/app-components/src/composer/ModelMigrationNotice.rs` | 162 | 90 |
| `packages/app-components/src/composer/ModelSelectSheet.vue` | `packages/app-components/src/composer/ModelSelectSheet.rs` | 1071 | 64 |
| `packages/app-components/src/composer/ShellCommandDialog.vue` | `packages/app-components/src/composer/ShellCommandDialog.rs` | 129 | 83 |
| `packages/app-components/src/dialogs/AddWorkspaceDialog.vue` | `packages/app-components/src/dialogs/AddWorkspaceDialog.rs` | 961 | 58 |
| `packages/app-components/src/dialogs/BottomSheet.vue` | `packages/app-components/src/dialogs/BottomSheet.rs` | 539 | 53 |
| `packages/app-components/src/dialogs/CliSessionImportDialog.vue` | `packages/app-components/src/dialogs/CliSessionImportDialog.rs` | 462 | 65 |
| `packages/app-components/src/dialogs/ConfirmDialog.vue` | `packages/app-components/src/dialogs/ConfirmDialog.rs` | 235 | 51 |
| `packages/app-components/src/dialogs/ConfirmDialogHost.vue` | `packages/app-components/src/dialogs/ConfirmDialogHost.rs` | 33 | 27 |
| `packages/app-components/src/dialogs/CronDialog.vue` | `packages/app-components/src/dialogs/CronDialog.rs` | 143 | 40 |
| `packages/app-components/src/dialogs/HelloWorldStatusDialog.vue` | `packages/app-components/src/dialogs/HelloWorldStatusDialog.rs` | 175 | 38 |
| `packages/app-components/src/dialogs/ImportSessionsDialog.vue` | `packages/app-components/src/dialogs/ImportSessionsDialog.rs` | 165 | 37 |
| `packages/app-components/src/dialogs/OperationLogDialog.vue` | `packages/app-components/src/dialogs/OperationLogDialog.rs` | 157 | 36 |
| `packages/app-components/src/dialogs/PastedTextDialog.vue` | `packages/app-components/src/dialogs/pastedTextDialog.rs` | 122 | 74 |
| `packages/app-components/src/dialogs/SkillsDialog.vue` | `packages/app-components/src/dialogs/SkillsDialog.rs` | 169 | 60 |
| `packages/app-components/src/dialogs/SpecStatusDialog.vue` | `packages/app-components/src/dialogs/SpecStatusDialog.rs` | 168 | 38 |
| `packages/app-components/src/dialogs/TasksBrowserDialog.vue` | `packages/app-components/src/dialogs/TasksBrowserDialog.rs` | 237 | 44 |
| `packages/app-components/src/dialogs/UsageDialog.vue` | `packages/app-components/src/dialogs/UsageDialog.rs` | 177 | 44 |
| `packages/app-components/src/dialogs/WorkspaceEditDialog.vue` | `packages/app-components/src/dialogs/WorkspaceEditDialog.rs` | 610 | 80 |
| `packages/app-components/src/extensions/plugins/AddPluginDialog.vue` | `packages/app-components/src/settings/AddPluginDialog.rs` | 94 | 28 |
| `packages/app-components/src/extensions/plugins/InstalledPlugins.vue` | `packages/app-components/src/settings/InstalledPlugins.rs` | 38 | 27 |
| `packages/app-components/src/extensions/plugins/PluginActions.vue` | `packages/app-components/src/settings/PluginActions.rs` | 303 | 54 |
| `packages/app-components/src/extensions/plugins/PluginCapabilities.vue` | `packages/app-components/src/settings/PluginCapabilities.rs` | 443 | 48 |
| `packages/app-components/src/extensions/plugins/PluginDetails.vue` | `packages/app-components/src/settings/PluginDetails.rs` | 600 | 56 |
| `packages/app-components/src/extensions/plugins/PluginIcon.vue` | `packages/app-components/src/settings/PluginIcon.rs` | 58 | 37 |
| `packages/app-components/src/extensions/plugins/PluginMarketplace.vue` | `packages/app-components/src/settings/PluginMarketplace.rs` | 54 | 42 |
| `packages/app-components/src/extensions/plugins/PluginMembershipBadge.vue` | `packages/app-components/src/settings/PluginMembershipBadge.rs` | 31 | 26 |
| `packages/app-components/src/extensions/plugins/PluginRow.vue` | `packages/app-components/src/settings/PluginRow.rs` | 151 | 37 |
| `packages/app-components/src/extensions/plugins/PluginSectionList.vue` | `packages/app-components/src/settings/PluginSectionList.rs` | 70 | 27 |
| `packages/app-components/src/extensions/plugins/PluginStatus.vue` | `packages/app-components/src/settings/PluginStatus.rs` | 67 | 35 |
| `packages/app-components/src/extensions/plugins/WebBridgeGuideDialog.vue` | `packages/app-components/src/settings/WebBridgeGuideDialog.rs` | 137 | 33 |
| `packages/app-components/src/panel/InspectorHttpDetail.vue` | `packages/app-components/src/panel/InspectorHttpDetail.rs` | 386 | 190 |
| `packages/app-components/src/panel/InspectorJson.vue` | `packages/app-components/src/panel/InspectorJson.rs` | 26 | 35 |
| `packages/app-components/src/panel/InspectorPane.vue` | `packages/app-components/src/panel/InspectorPane.rs` | 516 | 252 |
| `packages/app-components/src/panel/PanelContextMenu.vue` | `packages/app-components/src/panel/PanelContextMenu.rs` | 67 | 44 |
| `packages/app-components/src/panel/PanelTabLabel.vue` | `packages/app-components/src/panel/PanelTabLabel.rs` | 38 | 62 |
| `packages/app-components/src/settings/AddProviderPage.vue` | `packages/app-components/src/settings/AddProviderPage.rs` | 684 | 797 |
| `packages/app-components/src/settings/BrowserTabTitleSetting.vue` | `packages/app-components/src/settings/BrowserTabTitleSetting.rs` | 381 | 55 |
| `packages/app-components/src/settings/DefaultToolsPanel.vue` | `packages/app-components/src/settings/DefaultToolsPanel.rs` | 318 | 48 |
| `packages/app-components/src/settings/DefaultToolsRow.vue` | `packages/app-components/src/settings/DefaultToolsRow.rs` | 98 | 31 |
| `packages/app-components/src/settings/DefaultToolsSetting.vue` | `packages/app-components/src/settings/DefaultToolsSetting.rs` | 42 | 27 |
| `packages/app-components/src/settings/EdgeGuardPanel.vue` | `packages/app-components/src/settings/EdgeGuardPanel.rs` | 720 | 799 |
| `packages/app-components/src/settings/FontOptionPreview.vue` | `packages/app-components/src/settings/FontOptionPreview.rs` | 92 | 31 |
| `packages/app-components/src/settings/FontSettingsPage.vue` | `packages/app-components/src/settings/FontSettingsPage.rs` | 761 | 1019 |
| `packages/app-components/src/settings/FontSettingsPreview.vue` | `packages/app-components/src/settings/FontSettingsPreview.rs` | 199 | 28 |
| `packages/app-components/src/settings/FontSettingsRow.vue` | `packages/app-components/src/settings/FontSettingsRow.rs` | 145 | 39 |
| `packages/app-components/src/settings/FontUiPreview.vue` | `packages/app-components/src/settings/FontUiPreview.rs` | 644 | 39 |
| `packages/app-components/src/settings/GlobalAgentsMdSetting.vue` | `packages/app-components/src/settings/GlobalAgentsMdSetting.rs` | 315 | 33 |
| `packages/app-components/src/settings/HostTestResult.vue` | `packages/app-components/src/settings/HostTestResult.rs` | 114 | 43 |
| `packages/app-components/src/settings/ManagedProviderView.vue` | `packages/app-components/src/settings/ManagedProviderView.rs` | 199 | 50 |
| `packages/app-components/src/settings/PlanUpgradeCard.vue` | `packages/app-components/src/settings/PlanUpgradeCard.rs` | 27 | 26 |
| `packages/app-components/src/settings/ProviderBrandIcon.vue` | `packages/app-components/src/settings/ProviderBrandIcon.rs` | 95 | 40 |
| `packages/app-components/src/settings/ProviderForm.vue` | `packages/app-components/src/settings/ProviderForm.rs` | 943 | 1487 |
| `packages/app-components/src/settings/ProviderIdField.vue` | `packages/app-components/src/settings/ProviderIdField.rs` | 66 | 28 |
| `packages/app-components/src/settings/ProviderModelAdvancedDialog.vue` | `packages/app-components/src/settings/ProviderModelAdvancedDialog.rs` | 339 | 430 |
| `packages/app-components/src/settings/ProviderModelTable.vue` | `packages/app-components/src/settings/ProviderModelTable.rs` | 546 | 702 |
| `packages/app-components/src/settings/SecondaryModelPicker.vue` | `packages/app-components/src/settings/SecondaryModelPicker.rs` | 647 | 832 |
| `packages/app-components/src/settings/SecondaryModelSettings.vue` | `packages/app-components/src/settings/SecondaryModelSettings.rs` | 1081 | 1141 |
| `packages/app-components/src/settings/SettingsSubpage.vue` | `packages/app-components/src/settings/SettingsSubpage.rs` | 110 | 29 |
| `packages/app-components/src/settings/SingleModelEffortPicker.vue` | `packages/app-components/src/settings/SingleModelEffortPicker.rs` | 692 | 973 |
| `packages/app-components/src/settings/TerminalFontPreview.vue` | `packages/app-components/src/settings/TerminalFontPreview.rs` | 99 | 31 |
| `packages/app-components/src/sidebar/RcDeviceSwitcher.vue` | `packages/app-components/src/sidebar/RcDeviceSwitcher.rs` | 353 | 123 |
| `packages/app-components/src/sidebar/SessionListPanel.vue` | `packages/app-components/src/sidebar/SessionListPanel.rs` | 1374 | 449 |
| `packages/app-components/src/sidebar/SidebarSectionHeader.vue` | `packages/app-components/src/sidebar/SidebarSectionHeader.rs` | 133 | 34 |
| `packages/app-components/src/sidebar/WorkspaceDirectory.vue` | `packages/app-components/src/sidebar/WorkspaceDirectory.rs` | 202 | 52 |
| `packages/app-components/src/sidebar/WorkspaceHoverCard.vue` | `packages/app-components/src/sidebar/WorkspaceHoverCard.rs` | 135 | 57 |
| `packages/app-components/src/sidebar/WorkspaceMenu.vue` | `packages/app-components/src/sidebar/WorkspaceMenu.rs` | 133 | 67 |
| `packages/app-components/src/worktree/CreateDecisionCard.vue` | `packages/app-components/src/worktree/CreateDecisionCard.rs` | 140 | 58 |
| `packages/app-components/src/worktree/CreateEnvironmentPicker.vue` | `packages/app-components/src/worktree/CreateEnvironmentPicker.rs` | 255 | 38 |
| `packages/app-components/src/worktree/CreatePicker.vue` | `packages/app-components/src/worktree/CreatePicker.rs` | 169 | 56 |
| `packages/app-components/src/worktree/CreateProgressBlock.vue` | `packages/app-components/src/worktree/CreateProgressBlock.rs` | 226 | 35 |
| `packages/app-components/src/worktree/CreateSourceBranchPicker.vue` | `packages/app-components/src/worktree/CreateSourceBranchPicker.rs` | 537 | 53 |
| `packages/app-components/src/worktree/ManageDeleteDialog.vue` | `packages/app-components/src/worktree/ManageDeleteDialog.rs` | 166 | 51 |
| `packages/app-components/src/worktree/ManageDeleteList.vue` | `packages/app-components/src/worktree/manageDeleteList.rs` | 115 | 4 |
| `packages/app-components/src/worktree/ManageWorktreeRow.vue` | `packages/app-components/src/worktree/ManageWorktreeRow.rs` | 204 | 38 |
| `packages/app-components/src/worktree/SessionHoverCard.vue` | `packages/app-components/src/worktree/SessionHoverCard.rs` | 193 | 31 |
| `packages/app-components/src/worktree/SessionInfoPopover.vue` | `packages/app-components/src/worktree/SessionInfoPopover.rs` | 134 | 42 |
| `packages/app-components/src/worktree/SessionPullRequestState.vue` | `packages/app-components/src/worktree/SessionPullRequestState.rs` | 33 | 27 |
| `packages/app-components/src/worktree/SessionWorktreeIcon.vue` | `packages/app-components/src/worktree/SessionWorktreeIcon.rs` | 38 | 34 |
| `packages/app-components/src/worktree/WorktreeCommand.vue` | `packages/app-components/src/worktree/WorktreeCommand.rs` | 23 | 32 |
| `packages/app-components/src/worktree/WorktreeOutput.vue` | `packages/app-components/src/worktree/WorktreeOutput.rs` | 36 | 32 |

### 3.3 `apps/desktop/src/renderer/` GPUI 渲染（44 个）

| TS `.vue` 路径 | Rust `.rs` 路径 | TS 行 | RS 行 |
|---|---|---:|---:|
| `apps/desktop/src/renderer/App.vue` | `apps/desktop/src/renderer/App.rs` | 5754 | 6710 |
| `apps/desktop/src/renderer/components/BusinessMembershipRevokedDialog.vue` | `apps/desktop/src/renderer/components/BusinessMembershipRevokedDialog.rs` | 91 | 92 |
| `apps/desktop/src/renderer/components/DesktopAnnouncementDialog.vue` | `apps/desktop/src/renderer/components/DesktopAnnouncementDialog.rs` | 152 | 470 |
| `apps/desktop/src/renderer/components/ForcedUpgradeDialog.vue` | `apps/desktop/src/renderer/components/ForcedUpgradeDialog.rs` | 155 | 132 |
| `apps/desktop/src/renderer/components/Sidebar.vue` | `apps/desktop/src/renderer/components/Sidebar.rs` | 855 | 757 |
| `apps/desktop/src/renderer/components/UpdateDialog.vue` | `apps/desktop/src/renderer/components/UpdateDialog.rs` | 222 | 482 |
| `apps/desktop/src/renderer/components/browser-overlay/AnnotationDetails.vue` | `apps/desktop/src/renderer/components/browser-overlay/AnnotationDetails.rs` | 110 | 437 |
| `apps/desktop/src/renderer/components/browser-overlay/AnnotationScroll.vue` | `apps/desktop/src/renderer/components/browser-overlay/AnnotationScroll.rs` | 36 | 67 |
| `apps/desktop/src/renderer/components/browser-overlay/AnnotationSection.vue` | `apps/desktop/src/renderer/components/browser-overlay/AnnotationSection.rs` | 27 | 88 |
| `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenu.vue` | `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenu.rs` | 835 | 1271 |
| `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenuEntry.vue` | `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenuEntry.rs` | 80 | 443 |
| `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayNotice.vue` | `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayNotice.rs` | 106 | 183 |
| `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayZoomItem.vue` | `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayZoomItem.rs` | 109 | 188 |
| `apps/desktop/src/renderer/components/browser/BrowserAddressBar.vue` | `apps/desktop/src/renderer/components/browser/BrowserAddressBar.rs` | 294 | 365 |
| `apps/desktop/src/renderer/components/browser/BrowserControlSurface.vue` | `apps/desktop/src/renderer/components/browser/BrowserControlSurface.rs` | 343 | 823 |
| `apps/desktop/src/renderer/components/browser/BrowserDeviceToolbar.vue` | `apps/desktop/src/renderer/components/browser/BrowserDeviceToolbar.rs` | 484 | 886 |
| `apps/desktop/src/renderer/components/browser/BrowserDownloadButton.vue` | `apps/desktop/src/renderer/components/browser/BrowserDownloadButton.rs` | 225 | 372 |
| `apps/desktop/src/renderer/components/browser/BrowserSettingsTab.vue` | `apps/desktop/src/renderer/components/browser/BrowserSettingsTab.rs` | 808 | 463 |
| `apps/desktop/src/renderer/components/browser/BrowserSiteInfo.vue` | `apps/desktop/src/renderer/components/browser/BrowserSiteInfo.rs` | 154 | 356 |
| `apps/desktop/src/renderer/components/browser/BrowserSitesPanel.vue` | `apps/desktop/src/renderer/components/browser/BrowserSitesPanel.rs` | 151 | 496 |
| `apps/desktop/src/renderer/components/browser/BrowserUserAgentSettings.vue` | `apps/desktop/src/renderer/components/browser/BrowserUserAgentSettings.rs` | 573 | 587 |
| `apps/desktop/src/renderer/components/browser/BrowserViewportResize.vue` | `apps/desktop/src/renderer/components/browser/BrowserViewportResize.rs` | 92 | 379 |
| `apps/desktop/src/renderer/components/browser/PanelBrowserTab.vue` | `apps/desktop/src/renderer/components/browser/PanelBrowserTab.rs` | 849 | 1299 |
| `apps/desktop/src/renderer/components/chat/ApprovalCard.vue` | `apps/desktop/src/renderer/components/chat/ApprovalCard.rs` | 1226 | 1548 |
| `apps/desktop/src/renderer/components/chat/ConversationPane.vue` | `apps/desktop/src/renderer/components/chat/ConversationPane.rs` | 1695 | 223 |
| `apps/desktop/src/renderer/components/chat/GoalQueueManagerDialog.vue` | `apps/desktop/src/renderer/components/chat/GoalQueueManagerDialog.rs` | 196 | 170 |
| `apps/desktop/src/renderer/components/chat/TranscriptSearch.vue` | `apps/desktop/src/renderer/components/chat/TranscriptSearch.rs` | 478 | 165 |
| `apps/desktop/src/renderer/components/dialogs/LoginDialog.vue` | `apps/desktop/src/renderer/components/dialogs/LoginDialog.rs` | 327 | 534 |
| `apps/desktop/src/renderer/components/dialogs/UndoSelectorDialog.vue` | `apps/desktop/src/renderer/components/dialogs/UndoSelectorDialog.rs` | 147 | 243 |
| `apps/desktop/src/renderer/components/feedback/TurnFeedbackPopover.vue` | `apps/desktop/src/renderer/components/feedback/TurnFeedbackPopover.rs` | 592 | 281 |
| `apps/desktop/src/renderer/components/mobile/MobileSettingsSheet.vue` | `apps/desktop/src/renderer/components/mobile/MobileSettingsSheet.rs` | 1164 | 1180 |
| `apps/desktop/src/renderer/components/mobile/MobileSwitcherSheet.vue` | `apps/desktop/src/renderer/components/mobile/MobileSwitcherSheet.rs` | 614 | 561 |
| `apps/desktop/src/renderer/components/onboarding/BrandLogo.vue` | `apps/desktop/src/renderer/components/onboarding/BrandLogo.rs` | 94 | 88 |
| `apps/desktop/src/renderer/components/onboarding/OnboardingWizard.vue` | `apps/desktop/src/renderer/components/onboarding/OnboardingWizard.rs` | 443 | 276 |
| `apps/desktop/src/renderer/components/panel/PanelTabs.vue` | `apps/desktop/src/renderer/components/panel/PanelTabs.rs` | 687 | 924 |
| `apps/desktop/src/renderer/components/settings/DockIconPicker.vue` | `apps/desktop/src/renderer/components/settings/DockIconPicker.rs` | 115 | 118 |
| `apps/desktop/src/renderer/components/settings/LanguageSwitcher.vue` | `apps/desktop/src/renderer/components/settings/LanguageSwitcher.rs` | 34 | 83 |
| `apps/desktop/src/renderer/components/settings/PlanUsageCard.vue` | `apps/desktop/src/renderer/components/settings/PlanUsageCard.rs` | 257 | 238 |
| `apps/desktop/src/renderer/components/settings/SettingsDialog.vue` | `apps/desktop/src/renderer/components/settings/SettingsDialog.rs` | 2987 | 5144 |
| `apps/desktop/src/renderer/components/settings/ShortcutsPanel.vue` | `apps/desktop/src/renderer/components/settings/ShortcutsPanel.rs` | 418 | 263 |
| `apps/desktop/src/renderer/components/terminal/TerminalPanel.vue` | `apps/desktop/src/renderer/components/terminal/TerminalPanel.rs` | 454 | 1179 |
| `apps/desktop/src/renderer/inspector/ContextPanel.vue` | `apps/desktop/src/renderer/inspector/ContextPanel.rs` | 358 | 2960 |
| `apps/desktop/src/renderer/screenshot/ScreenshotOverlay.vue` | `apps/desktop/src/renderer/screenshot/ScreenshotOverlay.rs` | 1101 | 471 |
| `apps/desktop/src/renderer/web-stubs/EmptyComponent.vue` | `apps/desktop/src/renderer/web-stubs/EmptyComponent.rs` | 4 | 19 |

### 3.4 `apps/desktop/src/renderer/` 纯逻辑移植（54 个）

| TS `.vue` 路径 | Rust `.rs` 路径 | TS 行 | RS 行 |
|---|---|---:|---:|
| `apps/desktop/src/renderer/components/DebugMenu.vue` | `apps/desktop/src/renderer/components/DebugMenu.rs` | 687 | 359 |
| `apps/desktop/src/renderer/components/PrPreviewModal.vue` | `apps/desktop/src/renderer/components/PrPreviewModal.rs` | 343 | 121 |
| `apps/desktop/src/renderer/components/ServerAuthDialog.vue` | `apps/desktop/src/renderer/components/ServerAuthDialog.rs` | 85 | 66 |
| `apps/desktop/src/renderer/components/UpdateIndicator.vue` | `apps/desktop/src/renderer/components/UpdateIndicator.rs` | 180 | 96 |
| `apps/desktop/src/renderer/components/UserMenu.vue` | `apps/desktop/src/renderer/components/UserMenu.rs` | 910 | 477 |
| `apps/desktop/src/renderer/components/UserMenuWorkspaceItem.vue` | `apps/desktop/src/renderer/components/UserMenuWorkspaceItem.rs` | 105 | 67 |
| `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayConfirmHost.vue` | `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayConfirmHost.rs` | 48 | 117 |
| `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayHostConfirm.vue` | `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayHostConfirm.rs` | 30 | 44 |
| `apps/desktop/src/renderer/components/chat/ChatDock.vue` | `apps/desktop/src/renderer/components/chat/ChatDock.rs` | 1103 | 442 |
| `apps/desktop/src/renderer/components/chat/ChatHeader.vue` | `apps/desktop/src/renderer/components/chat/ChatHeader.rs` | 579 | 225 |
| `apps/desktop/src/renderer/components/chat/SessionInfoContext.vue` | `apps/desktop/src/renderer/components/chat/SessionInfoContext.rs` | 124 | 73 |
| `apps/desktop/src/renderer/components/chat/SessionInfoFolder.vue` | `apps/desktop/src/renderer/components/chat/SessionInfoFolder.rs` | 204 | 92 |
| `apps/desktop/src/renderer/components/chat/SessionInfoPanel.vue` | `apps/desktop/src/renderer/components/chat/SessionInfoPanel.rs` | 176 | 93 |
| `apps/desktop/src/renderer/components/chat/SessionInfoTabs.vue` | `apps/desktop/src/renderer/components/chat/SessionInfoTabs.rs` | 96 | 57 |
| `apps/desktop/src/renderer/components/chat/ViewToggles.vue` | `apps/desktop/src/renderer/components/chat/ViewToggles.rs` | 75 | 44 |
| `apps/desktop/src/renderer/components/chat/WorkspaceHome.vue` | `apps/desktop/src/renderer/components/chat/WorkspaceHome.rs` | 163 | 64 |
| `apps/desktop/src/renderer/components/dialogs/Msys2PromptDialog.vue` | `apps/desktop/src/renderer/components/dialogs/Msys2PromptDialog.rs` | 73 | 57 |
| `apps/desktop/src/renderer/components/dialogs/ScreenshotGuidanceDialog.vue` | `apps/desktop/src/renderer/components/dialogs/ScreenshotGuidanceDialog.rs` | 215 | 120 |
| `apps/desktop/src/renderer/components/dialogs/StartPermissionDialog.vue` | `apps/desktop/src/renderer/components/dialogs/StartPermissionDialog.rs` | 119 | 69 |
| `apps/desktop/src/renderer/components/dialogs/WorktreeDialog.vue` | `apps/desktop/src/renderer/components/dialogs/WorktreeDialog.rs` | 320 | 101 |
| `apps/desktop/src/renderer/components/feedback/FeedbackGuideLink.vue` | `apps/desktop/src/renderer/components/feedback/FeedbackGuideLink.rs` | 39 | 51 |
| `apps/desktop/src/renderer/components/feedback/GlobalFeedbackDialog.vue` | `apps/desktop/src/renderer/components/feedback/GlobalFeedbackDialog.rs` | 402 | 353 |
| `apps/desktop/src/renderer/components/feedback/GlobalFeedbackMedia.vue` | `apps/desktop/src/renderer/components/feedback/GlobalFeedbackMedia.rs` | 61 | 45 |
| `apps/desktop/src/renderer/components/feedback/TurnFeedbackActions.vue` | `apps/desktop/src/renderer/components/feedback/TurnFeedbackActions.rs` | 103 | 54 |
| `apps/desktop/src/renderer/components/feedback/TurnFeedbackStatus.vue` | `apps/desktop/src/renderer/components/feedback/TurnFeedbackStatus.rs` | 34 | 36 |
| `apps/desktop/src/renderer/components/mobile/MobileAppShell.vue` | `apps/desktop/src/renderer/components/mobile/MobileAppShell.rs` | 1478 | 114 |
| `apps/desktop/src/renderer/components/mobile/MobileChatHeader.vue` | `apps/desktop/src/renderer/components/mobile/MobileChatHeader.rs` | 316 | 77 |
| `apps/desktop/src/renderer/components/mobile/MobileDeviceDetail.vue` | `apps/desktop/src/renderer/components/mobile/MobileDeviceDetail.rs` | 474 | 68 |
| `apps/desktop/src/renderer/components/mobile/MobileDevicesView.vue` | `apps/desktop/src/renderer/components/mobile/MobileDevicesView.rs` | 402 | 69 |
| `apps/desktop/src/renderer/components/mobile/MobileProjectsView.vue` | `apps/desktop/src/renderer/components/mobile/MobileProjectsView.rs` | 213 | 64 |
| `apps/desktop/src/renderer/components/mobile/MobileSessionGroup.vue` | `apps/desktop/src/renderer/components/mobile/MobileSessionGroup.rs` | 126 | 67 |
| `apps/desktop/src/renderer/components/mobile/MobileSessionListView.vue` | `apps/desktop/src/renderer/components/mobile/MobileSessionListView.rs` | 537 | 91 |
| `apps/desktop/src/renderer/components/mobile/MobileSessionRow.vue` | `apps/desktop/src/renderer/components/mobile/MobileSessionRow.rs` | 215 | 66 |
| `apps/desktop/src/renderer/components/mobile/MobileTabBar.vue` | `apps/desktop/src/renderer/components/mobile/MobileTabBar.rs` | 113 | 50 |
| `apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.vue` | `apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.rs` | 365 | 116 |
| `apps/desktop/src/renderer/components/panel/PanelLauncher.vue` | `apps/desktop/src/renderer/components/panel/PanelLauncher.rs` | 71 | 55 |
| `apps/desktop/src/renderer/components/panel/PanelTabBar.vue` | `apps/desktop/src/renderer/components/panel/PanelTabBar.rs` | 803 | 319 |
| `apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.vue` | `apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.rs` | 442 | 149 |
| `apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.vue` | `apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.rs` | 395 | 105 |
| `apps/desktop/src/renderer/components/remote-control/RemoteControlShare.vue` | `apps/desktop/src/renderer/components/remote-control/RemoteControlShare.rs` | 123 | 53 |
| `apps/desktop/src/renderer/components/settings/QuotaResetCardsSection.vue` | `apps/desktop/src/renderer/components/settings/QuotaResetCardsSection.rs` | 302 | 50 |
| `apps/desktop/src/renderer/components/settings/QuotaResetHistoryPage.vue` | `apps/desktop/src/renderer/components/settings/QuotaResetHistoryPage.rs` | 153 | 52 |
| `apps/desktop/src/renderer/components/settings/RuntimeEnvironmentDialog.vue` | `apps/desktop/src/renderer/components/settings/RuntimeEnvironmentDialog.rs` | 296 | 97 |
| `apps/desktop/src/renderer/components/terminal/PanelTermTab.vue` | `apps/desktop/src/renderer/components/terminal/PanelTermTab.rs` | 50 | 45 |
| `apps/desktop/src/renderer/components/terminal/TerminalDropZone.vue` | `apps/desktop/src/renderer/components/terminal/TerminalDropZone.rs` | 63 | 53 |
| `apps/desktop/src/renderer/components/terminal/TerminalResizeHandle.vue` | `apps/desktop/src/renderer/components/terminal/TerminalResizeHandle.rs` | 98 | 63 |
| `apps/desktop/src/renderer/components/terminal/TerminalView.vue` | `apps/desktop/src/renderer/components/terminal/TerminalView.rs` | 389 | 127 |
| `apps/desktop/src/renderer/components/window/CustomTitleBar.vue` | `apps/desktop/src/renderer/components/window/CustomTitleBar.rs` | 287 | 164 |
| `apps/desktop/src/renderer/components/window/HistoryNavButtons.vue` | `apps/desktop/src/renderer/components/window/HistoryNavButtons.rs` | 58 | 50 |
| `apps/desktop/src/renderer/inspector/ContextItemDialog.vue` | `apps/desktop/src/renderer/inspector/ContextItemDialog.rs` | 243 | 223 |
| `apps/desktop/src/renderer/inspector/ContextPartView.vue` | `apps/desktop/src/renderer/inspector/ContextPartView.rs` | 131 | 67 |
| `apps/desktop/src/renderer/inspector/JsonTree.vue` | `apps/desktop/src/renderer/inspector/JsonTree.rs` | 70 | 117 |
| `apps/desktop/src/renderer/pin/PinnedScreenshot.vue` | `apps/desktop/src/renderer/pin/PinnedScreenshot.rs` | 165 | 60 |
| `apps/desktop/src/renderer/screenshot/ScreenshotLoupe.vue` | `apps/desktop/src/renderer/screenshot/ScreenshotLoupe.rs` | 228 | 109 |

### 3.5 已定义但零外部调用的 GPUI `*_el()` 构建器（10 个函数）

- `packages/app-components/src/chat/AgentDetailPanel.rs`：`agent_detail_panel_el`
- `packages/app-components/src/chat/DiffView.rs`：`diff_view_el`
- `packages/app-components/src/chat/NotificationCard.rs`：`notification_card_el`
- `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayNotice.rs`：`browser_overlay_notice_el`
- `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenuEntry.rs`：`browser_overlay_menu_entry_el`
- `apps/desktop/src/renderer/components/browser-overlay/AnnotationSection.rs`：`annotation_section_header_el`, `annotation_section_content_el`
- `apps/desktop/src/renderer/components/browser-overlay/AnnotationScroll.rs`：`annotation_scroll_el`
- `apps/desktop/src/renderer/components/browser-overlay/AnnotationDetails.rs`：`annotation_details_el`（`main/browser/view.rs` 另有私有 `render_annotation_details`）
- `apps/desktop/src/renderer/components/browser/BrowserControlSurface.rs`：`browser_control_surface_el`（实际调用 `browser_control_surface_el_sized`）

---

## 四、量化代码漂移、精简比与全部候选缺失导出符号

### 4.1 `TS_LINES` 漂移 > 5 行的全部文件（78 个）

| TS 源路径 | Rust 路径 | 记录 `TS_LINES` | 当前实测行 | 差值 |
|---|---|---:|---:|---:|
| `packages/app-client/src/client/useKimiWebClient.ts` | `packages/app-client/src/client/useKimiWebClient.rs` | 4361 | 2134 | -2227 |
| `packages/app-client/src/composables/useSideChat.ts` | `packages/app-client/src/client/useSideChat.rs` | 691 | 73 | -618 |
| `packages/i18n/src/locales/zh.ts` | `packages/i18n/src/locales/zh.rs` | 1468 | 888 | -580 |
| `packages/i18n/src/locales/en.ts` | `packages/i18n/src/locales/en.rs` | 1468 | 964 | -504 |
| `packages/app-core/src/api/types.ts` | `packages/app-core/src/api/types.rs` | 2578 | 3080 | +502 |
| `packages/app-client/src/composables/useSessionAdmin.ts` | `packages/app-client/src/client/useSessionAdmin.rs` | 375 | 32 | -343 |
| `apps/desktop/src/renderer/public/boot.js` | `packages/app-client/src/client/boot.rs` | 338 | 90 | -248 |
| `packages/app-client/src/lib/composerSubmit.ts` | `packages/app-client/src/lib/composerSubmit.rs` | 279 | 460 | +181 |
| `packages/app-core/src/api/daemon/mappers.ts` | `packages/app-core/src/api/daemon/mappers.rs` | 1430 | 1611 | +181 |
| `packages/product/src/client-configs/node/client-configs.ts` | `packages/product/src/client-configs/node/client-configs.rs` | 176 | 8 | -168 |
| `packages/app-components/src/composer/LinkCard.vue` | `packages/app-components/src/composer/linkCard.rs` | 18 | 183 | +165 |
| `apps/desktop/src/main/server/windows-bash-runtime.ts` | `apps/desktop/src/main/server/windows-bash-runtime.rs` | 384 | 224 | -160 |
| `apps/desktop/src/renderer/components/DebugMenu.vue` | `apps/desktop/src/renderer/components/DebugMenu.rs` | 558 | 687 | +129 |
| `packages/app-core/src/api/daemon/wire.ts` | `packages/app-core/src/api/daemon/wire.rs` | 1195 | 1307 | +112 |
| `packages/app-components/src/dialogs/PastedTextDialog.vue` | `packages/app-components/src/dialogs/pastedTextDialog.rs` | 25 | 122 | +97 |
| `packages/app-components/src/chat/tool-calls/SelectToolsTool.vue` | `packages/app-components/src/chat/tool-calls/selectToolsTool.rs` | 62 | 150 | +88 |
| `packages/app-ui/src/components/ui/Button.vue` | `packages/app-ui/src/components/ui/Button.rs` | 194 | 269 | +75 |
| `apps/desktop/src/renderer/composables/useLayoutMotion.ts` | `apps/desktop/src/renderer/composables/useLayoutMotion.rs` | 66 | 128 | +62 |
| `apps/desktop/src/main/window/main-window.ts` | `apps/desktop/src/main/window/main-window.rs` | 810 | 863 | +53 |
| `apps/desktop/src/renderer/lib/feedbackReceipt.ts` | `apps/desktop/src/renderer/lib/feedbackReceipt.rs` | 114 | 166 | +52 |
| `packages/app-components/src/chat/SelectionActionBubble.vue` | `packages/app-components/src/chat/SelectionActionBubble.rs` | 434 | 486 | +52 |
| `packages/app-client/src/client/boot.ts` | `packages/app-client/src/client/boot.rs` | 338 | 389 | +51 |
| `apps/desktop/src/main/browser/browser-agent-service.ts` | `apps/desktop/src/backend/browser/browser-agent-service.rs` | 214 | 261 | +47 |
| `packages/app-client/src/client/useModelProviderState.ts` | `packages/app-client/src/client/useModelProviderState.rs` | 718 | 762 | +44 |
| `packages/app-components/src/composer/BrowserReferenceDetails.vue` | `packages/app-components/src/composer/browserReferenceDetails.rs` | 45 | 89 | +44 |
| `packages/app-core/src/client/toolCalls.ts` | `packages/app-core/src/client/toolCalls.rs` | 627 | 670 | +43 |
| `apps/desktop/src/main/browser/browser-tool.ts` | `apps/desktop/src/backend/browser/browser-tool.rs` | 200 | 242 | +42 |
| `apps/desktop/src/backend/entry.ts` | `apps/desktop/src/backend/entry.rs` | 138 | 178 | +40 |
| `packages/app-components/src/SessionRow.vue` | `packages/app-components/src/SessionRow.rs` | 1127 | 1166 | +39 |
| `packages/app-client/src/composables/useIsMobile.ts` | `packages/app-client/src/composables/useIsMobile.rs` | 30 | 66 | +36 |
| `apps/desktop/src/main/browser/host-client.ts` | `apps/desktop/src/backend/browser/host-client.rs` | 146 | 181 | +35 |
| `packages/app-client/src/stores/workspaces.ts` | `packages/app-client/src/stores/workspaces.rs` | 862 | 895 | +33 |
| `apps/desktop/src/main/browser/browser-automation.ts` | `apps/desktop/src/main/browser/browser-automation.rs` | 936 | 967 | +31 |
| `apps/desktop/src/main/release/pr-preview-boot.ts` | `apps/desktop/src/main/release/pr-preview-boot.rs` | 327 | 358 | +31 |
| `apps/desktop/src/backend/desktopBackend.ts` | `apps/desktop/src/backend/desktopBackend.rs` | 211 | 241 | +30 |
| `packages/app-ui/src/components/ui/Dialog.vue` | `packages/app-ui/src/components/ui/Dialog.rs` | 267 | 294 | +27 |
| `apps/desktop/src/main/ipc/bridge/releaseBridge.ts` | `apps/desktop/src/main/ipc/bridge/releaseBridge.rs` | 278 | 303 | +25 |
| `apps/desktop/src/renderer/composables/useNativeTerminal.ts` | `apps/desktop/src/renderer/composables/useNativeTerminal.rs` | 690 | 715 | +25 |
| `apps/desktop/src/renderer/lib/browserExecutionReadiness.ts` | `apps/desktop/src/renderer/lib/browserExecutionReadiness.rs` | 72 | 97 | +25 |
| `packages/app-ui/src/components/ui/Link.vue` | `packages/app-ui/src/components/ui/Link.rs` | 35 | 59 | +24 |
| `apps/desktop/src/renderer/components/dialogs/screenshot-guidance-copy.ts` | `apps/desktop/src/renderer/components/dialogs/screenshot-guidance-copy.rs` | 102 | 79 | -23 |
| `packages/app-markdown/src/lib/codeScrollbars.ts` | `packages/app-markdown/src/lib/codeScrollbars.rs` | 285 | 308 | +23 |
| `packages/app-components/src/chat/ActivityRun.vue` | `packages/app-components/src/chat/ActivityRun.rs` | 395 | 373 | -22 |
| `packages/app-core/src/client/types.ts` | `packages/app-core/src/client/types.rs` | 435 | 456 | +21 |
| `packages/app-client/src/stores/models.ts` | `packages/app-client/src/stores/models.rs` | 313 | 333 | +20 |
| `packages/app-components/src/chat/TurnFold.vue` | `packages/app-components/src/chat/TurnFold.rs` | 437 | 417 | -20 |
| `packages/app-components/src/chat/tool-calls/useToolCard.ts` | `packages/app-components/src/chat/tool-calls/useToolCard.rs` | 62 | 42 | -20 |
| `apps/desktop/src/main/app/runtime-environment.ts` | `apps/desktop/src/main/app/runtime-environment.rs` | 410 | 391 | -19 |
| `packages/app-client/src/client/sessionRoute.ts` | `packages/app-client/src/client/sessionRoute.rs` | 270 | 289 | +19 |
| `packages/app-components/src/chat/tool-calls/SwarmTool.vue` | `packages/app-components/src/chat/tool-calls/SwarmTool.rs` | 561 | 580 | +19 |
| `packages/app-ui/src/components/ui/Switch.vue` | `packages/app-ui/src/components/ui/Switch.rs` | 86 | 105 | +19 |
| `packages/app-ui/src/composables/useOverlayScrollbar.ts` | `packages/app-ui/src/composables/useOverlayScrollbar.rs` | 152 | 171 | +19 |
| `apps/desktop/src/renderer/lib/forcedUpgrade.ts` | `apps/desktop/src/renderer/lib/forcedUpgrade.rs` | 286 | 304 | +18 |
| `packages/app-client/src/composables/useCliSessionImportNotice.ts` | `packages/app-client/src/composables/useCliSessionImportNotice.rs` | 79 | 97 | +18 |
| `apps/desktop/src/main/server/embedded-server.ts` | `apps/desktop/src/main/server/embedded-server.rs` | 84 | 99 | +15 |
| `apps/desktop/src/renderer/composables/useTranscriptScroll.ts` | `apps/desktop/src/renderer/composables/useTranscriptScroll.rs` | 126 | 141 | +15 |
| `packages/app-client/src/client/sessionActions.ts` | `packages/app-client/src/client/sessionActions.rs` | 246 | 260 | +14 |
| `packages/app-client/src/client/deps.ts` | `packages/app-client/src/client/deps.rs` | 57 | 70 | +13 |
| `packages/app-client/src/lib/workspaceHooks.ts` | `packages/app-client/src/lib/workspaceHooks.rs` | 27 | 40 | +13 |
| `apps/desktop/src/renderer/composables/terminalInstances.ts` | `apps/desktop/src/renderer/composables/terminalInstances.rs` | 48 | 60 | +12 |
| `packages/app-client/src/testing/fakeKimiWebApi.ts` | `packages/app-client/src/testing/fakeKimiWebApi.rs` | 209 | 221 | +12 |
| `packages/app-client/src/stores/cliSessionImport.ts` | `packages/app-client/src/stores/cliSessionImport.rs` | 215 | 226 | +11 |
| `apps/desktop/src/main/app/index.ts` | `apps/desktop/src/main/app/index.rs` | 71 | 81 | +10 |
| `apps/desktop/src/shared/track-events.ts` | `apps/desktop/src/shared/track-events.rs` | 740 | 750 | +10 |
| `packages/app-components/src/chat/turnFilePathIndex.ts` | `packages/app-components/src/chat/turnFilePathIndex.rs` | 90 | 100 | +10 |
| `packages/app-components/src/composer/mediaRailDrag.ts` | `packages/app-components/src/composer/mediaRailDrag.rs` | 47 | 57 | +10 |
| `packages/app-client/src/composables/useSlashMenu.ts` | `packages/app-client/src/composables/useSlashMenu.rs` | 337 | 346 | +9 |
| `packages/app-client/src/panel/panelRegistry.ts` | `packages/app-client/src/panel/panelRegistry.rs` | 196 | 187 | -9 |
| `apps/desktop/src/main/app/lifecycle.ts` | `apps/desktop/src/main/app/lifecycle.rs` | 346 | 354 | +8 |
| `apps/desktop/src/main/ipc/handlers/systemTerminalIpc.ts` | `apps/desktop/src/main/ipc/handlers/systemTerminalIpc.rs` | 219 | 227 | +8 |
| `apps/desktop/src/main/browser/browser-control-ownership.ts` | `apps/desktop/src/main/browser/browser-control-ownership.rs` | 186 | 193 | +7 |
| `apps/desktop/src/main/browser/host.ts` | `apps/desktop/src/backend/browser/host.rs` | 48 | 55 | +7 |
| `packages/app-components/src/support.ts` | `packages/app-components/src/support.rs` | 18 | 25 | +7 |
| `packages/app-ui/src/components/ui/Toast.vue` | `packages/app-ui/src/components/ui/Toast.rs` | 301 | 308 | +7 |
| `apps/desktop/src/main/browser/browser-sites.ts` | `apps/desktop/src/main/browser/browser-sites.rs` | 269 | 275 | +6 |
| `apps/desktop/src/renderer/screenshot/export.ts` | `apps/desktop/src/renderer/screenshot/export.rs` | 18 | 24 | +6 |
| `apps/desktop/src/shared/browser-automation.ts` | `apps/desktop/src/shared/browser-automation.rs` | 544 | 550 | +6 |
| `packages/app-client/src/composables/usePlugins.ts` | `packages/app-client/src/composables/usePlugins.rs` | 1102 | 1108 | +6 |

### 4.2 Rust 行数显著短于 TS（TS ≥ 80L 且 RS < 45%）的全部文件（134 个）

| TS 源路径 | Rust 路径 | TS 行 | RS 行 | 占比 |
|---|---|---:|---:|---:|
| `packages/app-core/src/api/daemon/client.ts` | `packages/app-core/src/api/daemon/client.rs` | 4078 | 1435 | 35% |
| `apps/desktop/src/renderer/components/chat/ConversationPane.vue` | `apps/desktop/src/renderer/components/chat/ConversationPane.rs` | 1695 | 223 | 13% |
| `apps/desktop/src/renderer/components/mobile/MobileAppShell.vue` | `apps/desktop/src/renderer/components/mobile/MobileAppShell.rs` | 1478 | 114 | 8% |
| `packages/app-client/src/client/usePromptPipeline.ts` | `packages/app-client/src/client/usePromptPipeline.rs` | 1592 | 253 | 16% |
| `packages/app-client/src/composables/usePanelTabs.ts` | `packages/app-client/src/composables/usePanelTabs.rs` | 1516 | 268 | 18% |
| `packages/app-components/src/composer/ModelSelectSheet.vue` | `packages/app-components/src/composer/ModelSelectSheet.rs` | 1071 | 64 | 6% |
| `packages/app-components/src/composer/ModelSelectMenu.vue` | `packages/app-components/src/composer/ModelSelectMenu.rs` | 1080 | 120 | 11% |
| `packages/app-components/src/sidebar/SessionListPanel.vue` | `packages/app-components/src/sidebar/SessionListPanel.rs` | 1374 | 449 | 33% |
| `packages/i18n/src/locales/en.ts` | `packages/i18n/src/locales/en.rs` | 964 | 39 | 4% |
| `packages/app-ui/src/icons/icons.ts` | `packages/app-ui/src/icons/icons.rs` | 1030 | 115 | 11% |
| `packages/app-components/src/dialogs/AddWorkspaceDialog.vue` | `packages/app-components/src/dialogs/AddWorkspaceDialog.rs` | 961 | 58 | 6% |
| `packages/app-components/src/FilePreview.vue` | `packages/app-components/src/FilePreview.rs` | 970 | 74 | 8% |
| `packages/i18n/src/locales/zh.ts` | `packages/i18n/src/locales/zh.rs` | 888 | 39 | 4% |
| `packages/app-components/src/SessionRow.vue` | `packages/app-components/src/SessionRow.rs` | 1166 | 439 | 38% |
| `apps/desktop/src/renderer/components/chat/ChatDock.vue` | `apps/desktop/src/renderer/components/chat/ChatDock.rs` | 1103 | 442 | 40% |
| `apps/desktop/src/renderer/screenshot/ScreenshotOverlay.vue` | `apps/desktop/src/renderer/screenshot/ScreenshotOverlay.rs` | 1101 | 471 | 43% |
| `packages/app-components/src/PinnedSessionList.vue` | `packages/app-components/src/PinnedSessionList.rs` | 911 | 282 | 31% |
| `packages/app-components/src/settings/FontUiPreview.vue` | `packages/app-components/src/settings/FontUiPreview.rs` | 644 | 39 | 6% |
| `packages/app-components/src/extensions/plugins/PluginDetails.vue` | `packages/app-components/src/settings/PluginDetails.rs` | 600 | 56 | 9% |
| `packages/app-components/src/dialogs/WorkspaceEditDialog.vue` | `packages/app-components/src/dialogs/WorkspaceEditDialog.rs` | 610 | 80 | 13% |
| `packages/app-core/src/api/hostRouting.ts` | `packages/app-core/src/api/hostRouting.rs` | 833 | 321 | 39% |
| `packages/app-components/src/dialogs/BottomSheet.vue` | `packages/app-components/src/dialogs/BottomSheet.rs` | 539 | 53 | 10% |
| `apps/desktop/src/renderer/components/panel/PanelTabBar.vue` | `apps/desktop/src/renderer/components/panel/PanelTabBar.rs` | 803 | 319 | 40% |
| `packages/app-components/src/worktree/CreateSourceBranchPicker.vue` | `packages/app-components/src/worktree/CreateSourceBranchPicker.rs` | 537 | 53 | 10% |
| `packages/app-components/src/admin/SessionAdminTable.vue` | `packages/app-components/src/admin/SessionAdminTable.rs` | 556 | 75 | 13% |
| `apps/desktop/src/renderer/components/mobile/MobileSessionListView.vue` | `apps/desktop/src/renderer/components/mobile/MobileSessionListView.rs` | 537 | 91 | 17% |
| `packages/app-components/src/HighlightedCode.vue` | `packages/app-components/src/HighlightedCode.rs` | 488 | 44 | 9% |
| `packages/app-client/src/client/useModelProviderState.ts` | `packages/app-client/src/client/useModelProviderState.rs` | 762 | 330 | 43% |
| `apps/desktop/src/renderer/components/mobile/MobileDeviceDetail.vue` | `apps/desktop/src/renderer/components/mobile/MobileDeviceDetail.rs` | 474 | 68 | 14% |
| `packages/app-components/src/dialogs/CliSessionImportDialog.vue` | `packages/app-components/src/dialogs/CliSessionImportDialog.rs` | 462 | 65 | 14% |
| `packages/app-components/src/extensions/plugins/PluginCapabilities.vue` | `packages/app-components/src/settings/PluginCapabilities.rs` | 443 | 48 | 11% |
| `packages/app-components/src/chat/tool-calls/browser/BrowserToolDetails.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserToolDetails.rs` | 421 | 58 | 14% |
| `apps/desktop/src/renderer/components/chat/ChatHeader.vue` | `apps/desktop/src/renderer/components/chat/ChatHeader.rs` | 579 | 225 | 39% |
| `packages/app-components/src/composer/MentionMenu.vue` | `packages/app-components/src/composer/MentionMenu.rs` | 508 | 166 | 33% |
| `packages/app-components/src/FileTree.vue` | `packages/app-components/src/FileTree.rs` | 386 | 47 | 12% |
| `apps/desktop/src/renderer/components/mobile/MobileDevicesView.vue` | `apps/desktop/src/renderer/components/mobile/MobileDevicesView.rs` | 402 | 69 | 17% |
| `packages/app-components/src/chat/ConversationToc.vue` | `packages/app-components/src/chat/ConversationToc.rs` | 537 | 211 | 39% |
| `packages/app-components/src/settings/BrowserTabTitleSetting.vue` | `packages/app-components/src/settings/BrowserTabTitleSetting.rs` | 381 | 55 | 14% |
| `packages/app-components/src/chat/tool-calls/browser/BrowserSources.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserSources.rs` | 403 | 78 | 19% |
| `apps/desktop/src/renderer/components/chat/TranscriptSearch.vue` | `apps/desktop/src/renderer/components/chat/TranscriptSearch.rs` | 478 | 165 | 35% |
| `packages/app-components/src/composer/ComposerMediaRail.vue` | `packages/app-components/src/composer/ComposerMediaRail.rs` | 397 | 90 | 23% |
| `packages/app-components/src/composer/ContextComposition.vue` | `packages/app-components/src/composer/ContextComposition.rs` | 464 | 158 | 34% |
| `apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.vue` | `apps/desktop/src/renderer/components/remote-control/RemoteControlDeviceList.rs` | 442 | 149 | 34% |
| `packages/app-components/src/chat/MediaThumb.vue` | `packages/app-components/src/chat/MediaThumb.rs` | 424 | 133 | 31% |
| `apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.vue` | `apps/desktop/src/renderer/components/remote-control/RemoteControlPanel.rs` | 395 | 105 | 27% |
| `packages/app-components/src/settings/GlobalAgentsMdSetting.vue` | `packages/app-components/src/settings/GlobalAgentsMdSetting.rs` | 315 | 33 | 10% |
| `packages/app-components/src/WorkspaceGroup.vue` | `packages/app-components/src/WorkspaceGroup.rs` | 465 | 186 | 40% |
| `packages/app-components/src/settings/DefaultToolsPanel.vue` | `packages/app-components/src/settings/DefaultToolsPanel.rs` | 318 | 48 | 15% |
| `apps/desktop/src/renderer/components/terminal/TerminalView.vue` | `apps/desktop/src/renderer/components/terminal/TerminalView.rs` | 389 | 127 | 33% |
| `packages/app-components/src/chat/tool-calls/ToolDisclosure.vue` | `packages/app-components/src/chat/tool-calls/ToolDisclosure.rs` | 311 | 56 | 18% |
| `apps/desktop/src/renderer/components/settings/QuotaResetCardsSection.vue` | `apps/desktop/src/renderer/components/settings/QuotaResetCardsSection.rs` | 302 | 50 | 17% |
| `apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.vue` | `apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.rs` | 365 | 116 | 32% |
| `packages/app-components/src/extensions/plugins/PluginActions.vue` | `packages/app-components/src/settings/PluginActions.rs` | 303 | 54 | 18% |
| `packages/app-components/src/auth/PlatformLoginOptions.vue` | `packages/app-components/src/auth/PlatformLoginOptions.rs` | 393 | 148 | 38% |
| `apps/desktop/src/renderer/components/mobile/MobileChatHeader.vue` | `apps/desktop/src/renderer/components/mobile/MobileChatHeader.rs` | 316 | 77 | 24% |
| `apps/desktop/src/main/diagnostics/telemetry-events.ts` | `apps/desktop/src/main/diagnostics/telemetry-events.rs` | 347 | 109 | 31% |
| `packages/app-components/src/admin/SessionAdminView.vue` | `packages/app-components/src/admin/SessionAdminView.rs` | 277 | 40 | 14% |
| `packages/app-client/src/stores/goal.ts` | `packages/app-client/src/stores/goal.rs` | 272 | 41 | 15% |
| `packages/app-components/src/sidebar/RcDeviceSwitcher.vue` | `packages/app-components/src/sidebar/RcDeviceSwitcher.rs` | 353 | 123 | 35% |
| `packages/app-components/src/FileTreeSidebar.vue` | `packages/app-components/src/FileTreeSidebar.rs` | 280 | 51 | 18% |
| `packages/app-client/src/lib/composerAttachments.ts` | `packages/app-client/src/lib/composerAttachments.rs` | 310 | 83 | 27% |
| `apps/desktop/src/renderer/components/PrPreviewModal.vue` | `apps/desktop/src/renderer/components/PrPreviewModal.rs` | 343 | 121 | 35% |
| `apps/desktop/src/renderer/components/dialogs/WorktreeDialog.vue` | `apps/desktop/src/renderer/components/dialogs/WorktreeDialog.rs` | 320 | 101 | 32% |
| `packages/app-components/src/AppToasts.vue` | `packages/app-components/src/AppToasts.rs` | 266 | 47 | 18% |
| `packages/app-components/src/worktree/CreateEnvironmentPicker.vue` | `packages/app-components/src/worktree/CreateEnvironmentPicker.rs` | 255 | 38 | 15% |
| `packages/app-markdown/src/lib/codeWrap.ts` | `packages/app-markdown/src/lib/codeWrap.rs` | 273 | 72 | 26% |
| `apps/desktop/src/renderer/components/settings/RuntimeEnvironmentDialog.vue` | `apps/desktop/src/renderer/components/settings/RuntimeEnvironmentDialog.rs` | 296 | 97 | 33% |
| `packages/app-components/src/index.ts` | `packages/app-components/src/index.rs` | 223 | 25 | 11% |
| `packages/app-components/src/dialogs/TasksBrowserDialog.vue` | `packages/app-components/src/dialogs/TasksBrowserDialog.rs` | 237 | 44 | 19% |
| `packages/app-components/src/worktree/CreateProgressBlock.vue` | `packages/app-components/src/worktree/CreateProgressBlock.rs` | 226 | 35 | 15% |
| `packages/app-components/src/dialogs/ConfirmDialog.vue` | `packages/app-components/src/dialogs/ConfirmDialog.rs` | 235 | 51 | 22% |
| `packages/app-components/src/chat/dock/TasksPane.vue` | `packages/app-components/src/chat/dock/TasksPane.rs` | 234 | 54 | 23% |
| `packages/app-components/src/SessionEmojiPicker.vue` | `packages/app-components/src/SessionEmojiPicker.rs` | 217 | 44 | 20% |
| `packages/app-components/src/chat/dock/SubagentGrid.vue` | `packages/app-components/src/chat/dock/SubagentGrid.rs` | 235 | 62 | 26% |
| `packages/app-components/src/settings/FontSettingsPreview.vue` | `packages/app-components/src/settings/FontSettingsPreview.rs` | 199 | 28 | 14% |
| `packages/app-components/src/worktree/ManageWorktreeRow.vue` | `packages/app-components/src/worktree/ManageWorktreeRow.rs` | 204 | 38 | 19% |
| `packages/app-components/src/chat/OpenInMenu.vue` | `packages/app-components/src/chat/OpenInMenu.rs` | 266 | 102 | 38% |
| `packages/app-components/src/worktree/SessionHoverCard.vue` | `packages/app-components/src/worktree/SessionHoverCard.rs` | 193 | 31 | 16% |
| `packages/app-components/src/sidebar/WorkspaceDirectory.vue` | `packages/app-components/src/sidebar/WorkspaceDirectory.rs` | 202 | 52 | 26% |
| `apps/desktop/src/renderer/components/mobile/MobileProjectsView.vue` | `apps/desktop/src/renderer/components/mobile/MobileProjectsView.rs` | 213 | 64 | 30% |
| `apps/desktop/src/renderer/components/mobile/MobileSessionRow.vue` | `apps/desktop/src/renderer/components/mobile/MobileSessionRow.rs` | 215 | 66 | 31% |
| `packages/app-components/src/KimiMascot.vue` | `packages/app-components/src/KimiMascot.rs` | 180 | 31 | 17% |
| `packages/app-components/src/settings/ManagedProviderView.vue` | `packages/app-components/src/settings/ManagedProviderView.rs` | 199 | 50 | 25% |
| `packages/app-components/src/chat/tool-calls/BashTool.vue` | `packages/app-components/src/chat/tool-calls/BashTool.rs` | 222 | 84 | 38% |
| `packages/app-components/src/dialogs/HelloWorldStatusDialog.vue` | `packages/app-components/src/dialogs/HelloWorldStatusDialog.rs` | 175 | 38 | 22% |
| `packages/app-components/src/dialogs/UsageDialog.vue` | `packages/app-components/src/dialogs/UsageDialog.rs` | 177 | 44 | 25% |
| `packages/app-components/src/dialogs/SpecStatusDialog.vue` | `packages/app-components/src/dialogs/SpecStatusDialog.rs` | 168 | 38 | 23% |
| `packages/app-components/src/chat/TurnDiffPanel.vue` | `packages/app-components/src/chat/TurnDiffPanel.rs` | 193 | 64 | 33% |
| `packages/app-components/src/dialogs/ImportSessionsDialog.vue` | `packages/app-components/src/dialogs/ImportSessionsDialog.rs` | 165 | 37 | 22% |
| `packages/app-components/src/chat/GoalNotice.vue` | `packages/app-components/src/chat/GoalNotice.rs` | 143 | 18 | 13% |
| `packages/app-components/src/chat/tool-calls/CronTool.vue` | `packages/app-components/src/chat/tool-calls/CronTool.rs` | 191 | 67 | 35% |
| `packages/app-components/src/dialogs/OperationLogDialog.vue` | `packages/app-components/src/dialogs/OperationLogDialog.rs` | 157 | 36 | 23% |
| `packages/app-components/src/chat/tool-calls/browser/BrowserShot.vue` | `packages/app-components/src/chat/tool-calls/browser/BrowserShot.rs` | 211 | 91 | 43% |
| `packages/app-components/src/chat/tool-calls/WaitForTool.vue` | `packages/app-components/src/chat/tool-calls/WaitForTool.rs` | 204 | 85 | 42% |
| `packages/app-components/src/composer/ContextSummaryBody.vue` | `packages/app-components/src/composer/ContextSummaryBody.rs` | 174 | 55 | 32% |
| `packages/app-components/src/worktree/ManageDeleteDialog.vue` | `packages/app-components/src/worktree/ManageDeleteDialog.rs` | 166 | 51 | 31% |
| `packages/app-components/src/extensions/plugins/PluginRow.vue` | `packages/app-components/src/settings/PluginRow.rs` | 151 | 37 | 25% |
| `packages/app-components/src/worktree/CreatePicker.vue` | `packages/app-components/src/worktree/CreatePicker.rs` | 169 | 56 | 33% |
| `packages/app-components/src/worktree/ManageDeleteList.vue` | `packages/app-components/src/worktree/manageDeleteList.rs` | 115 | 4 | 3% |
| `packages/app-components/src/dialogs/SkillsDialog.vue` | `packages/app-components/src/dialogs/SkillsDialog.rs` | 169 | 60 | 36% |
| `packages/app-components/src/settings/FontSettingsRow.vue` | `packages/app-components/src/settings/FontSettingsRow.rs` | 145 | 39 | 27% |
| `apps/desktop/src/renderer/pin/PinnedScreenshot.vue` | `apps/desktop/src/renderer/pin/PinnedScreenshot.rs` | 165 | 60 | 36% |
| `packages/app-components/src/extensions/plugins/WebBridgeGuideDialog.vue` | `packages/app-components/src/settings/WebBridgeGuideDialog.rs` | 137 | 33 | 24% |
| `packages/app-components/src/dialogs/CronDialog.vue` | `packages/app-components/src/dialogs/CronDialog.rs` | 143 | 40 | 28% |
| `apps/desktop/src/renderer/components/settings/QuotaResetHistoryPage.vue` | `apps/desktop/src/renderer/components/settings/QuotaResetHistoryPage.rs` | 153 | 52 | 34% |
| `packages/app-components/src/admin/SessionAdminPagination.vue` | `packages/app-components/src/admin/SessionAdminPagination.rs` | 139 | 39 | 28% |
| `packages/app-components/src/chat/WorkspaceRecentSessions.vue` | `packages/app-components/src/chat/WorkspaceRecentSessions.rs` | 146 | 46 | 32% |
| `apps/desktop/src/renderer/components/chat/WorkspaceHome.vue` | `apps/desktop/src/renderer/components/chat/WorkspaceHome.rs` | 163 | 64 | 39% |
| `packages/app-components/src/sidebar/SidebarSectionHeader.vue` | `packages/app-components/src/sidebar/SidebarSectionHeader.rs` | 133 | 34 | 26% |
| `packages/app-components/src/FileTreeRootSelect.vue` | `packages/app-components/src/FileTreeRootSelect.rs` | 131 | 33 | 25% |
| `packages/app-components/src/GlobalLoading.vue` | `packages/app-components/src/GlobalLoading.rs` | 161 | 65 | 40% |
| `packages/app-components/src/worktree/SessionInfoPopover.vue` | `packages/app-components/src/worktree/SessionInfoPopover.rs` | 134 | 42 | 31% |
| `packages/app-components/src/chat/CronNotice.vue` | `packages/app-components/src/chat/CronNotice.rs` | 137 | 46 | 34% |
| `packages/app-components/src/chat/tool-calls/ToolPanel.vue` | `packages/app-components/src/chat/tool-calls/ToolPanel.rs` | 142 | 54 | 38% |
| `packages/app-i18n/src/locales/en.ts` | `packages/app-i18n/src/locales/en.rs` | 104 | 18 | 17% |
| `packages/app-i18n/src/locales/zh.ts` | `packages/app-i18n/src/locales/zh.rs` | 104 | 18 | 17% |
| `packages/app-components/src/worktree/CreateDecisionCard.vue` | `packages/app-components/src/worktree/CreateDecisionCard.rs` | 140 | 58 | 41% |
| `apps/desktop/src/renderer/main.ts` | `apps/desktop/src/renderer/main.rs` | 136 | 55 | 40% |
| `packages/app-components/src/settings/SettingsSubpage.vue` | `packages/app-components/src/settings/SettingsSubpage.rs` | 110 | 29 | 26% |
| `packages/app-components/src/sidebar/WorkspaceHoverCard.vue` | `packages/app-components/src/sidebar/WorkspaceHoverCard.rs` | 135 | 57 | 42% |
| `packages/app-components/src/HostNotice.vue` | `packages/app-components/src/HostNotice.rs` | 126 | 51 | 40% |
| `packages/app-components/src/chat/tool-calls/PlanTool.vue` | `packages/app-components/src/chat/tool-calls/PlanTool.rs` | 132 | 57 | 43% |
| `packages/app-components/src/settings/HostTestResult.vue` | `packages/app-components/src/settings/HostTestResult.rs` | 114 | 43 | 38% |
| `apps/desktop/src/renderer/components/remote-control/RemoteControlShare.vue` | `apps/desktop/src/renderer/components/remote-control/RemoteControlShare.rs` | 123 | 53 | 43% |
| `packages/app-components/src/settings/TerminalFontPreview.vue` | `packages/app-components/src/settings/TerminalFontPreview.rs` | 99 | 31 | 31% |
| `packages/app-components/src/settings/DefaultToolsRow.vue` | `packages/app-components/src/settings/DefaultToolsRow.rs` | 98 | 31 | 32% |
| `packages/app-components/src/extensions/plugins/AddPluginDialog.vue` | `packages/app-components/src/settings/AddPluginDialog.rs` | 94 | 28 | 30% |
| `packages/app-components/src/chat/dock/PlanPanel.vue` | `packages/app-components/src/chat/dock/PlanPanel.rs` | 116 | 52 | 45% |
| `apps/desktop/src/renderer/components/mobile/MobileTabBar.vue` | `apps/desktop/src/renderer/components/mobile/MobileTabBar.rs` | 113 | 50 | 44% |
| `packages/app-components/src/composer/ModelCapabilityInfo.vue` | `packages/app-components/src/composer/ModelCapabilityInfo.rs` | 89 | 28 | 31% |
| `packages/app-components/src/settings/FontOptionPreview.vue` | `packages/app-components/src/settings/FontOptionPreview.rs` | 92 | 31 | 34% |
| `packages/app-components/src/settings/ProviderBrandIcon.vue` | `packages/app-components/src/settings/ProviderBrandIcon.rs` | 95 | 40 | 42% |
| `packages/app-components/src/FileTreeSidebarFrame.vue` | `packages/app-components/src/FileTreeSidebarFrame.rs` | 84 | 32 | 38% |
| `packages/app-components/src/chat/dock/WorkPanelHead.vue` | `packages/app-components/src/chat/dock/WorkPanelHead.rs` | 87 | 36 | 41% |

### 4.3 全部导出函数/类交叉核对明细（154 个文件；全仓无匹配 204 / 仅见于其他文件 110）

> ⚠️ **口径说明**：本节匹配 TS 顶层 `export (async )?(function|class)` 名称及其 `snake_case` 变体。「全仓无匹配」表示在整个 `rust/desktop/src/` 中未出现同名标识符（可能真缺，也可能重命名/内联）；「仅见于其他文件」表示同名标识符存在于其他 `.rs` 文件中（可能已迁出或仅被调用）。

| TS 源路径 | Rust 路径 | 全仓无匹配（204） | 仅见于其他文件（110） |
|---|---|---|---|
| `packages/app-client/src/lib/composerAttachments.ts` | `packages/app-client/src/lib/composerAttachments.rs` | `insertsAttachmentReference`, `mediaReorderTargetIndex`, `planFileAttachment`, `planFolderAttachment`, `buildSubmitPayload`, `pillSubmitBlockers`, `applyEntryPatch`, `mergePatchedDraftEntries`, `snapshotAttachmentEntries`, `retainAttachmentsForDeparture`, `seedEntriesForTurnAttachments`, `unreferencedSeedFiles` | `attachmentKind`, `editRefillAttachments` |
| `apps/desktop/src/main/shell/tray.ts` | `apps/desktop/src/main/shell/tray.rs` | `trayIconPath`, `trayAttentionTitle`, `dockBadgeText`, `trayAttentionSummary`, `trayAttentionItemLabel`, `trayRecentItemLabel`, `setTrayLocale` | `asTrayAttention`, `createTray`, `setTrayAttention`, `destroyTray` |
| `apps/desktop/src/renderer/lib/nativeOpenIn.ts` | `apps/desktop/src/renderer/lib/nativeOpenIn.rs` | `openInAppIcon`, `canOpenInNative`, `listNativeOpenInApps`, `openInNativeApp`, `canOpenDirectoryInNative`, `openDirectoryInNative`, `openTextFileInNative` | — |
| `apps/desktop/src/renderer/composables/useTrayAttention.ts` | `apps/desktop/src/renderer/composables/useTrayAttention.rs` | `buildTrayAttention`, `trayAttentionEqual`, `createTrayAttentionReporter`, `createTraySessionSelector`, `runWhenInitialized`, `createTrayLocaleSync` | — |
| `apps/desktop/src/renderer/lib/localHtmlFiles.ts` | `apps/desktop/src/renderer/lib/localHtmlFiles.rs` | `createLocalHtmlOpener`, `openFileOrLocalHtml`, `openLocalHtmlFileUrl`, `reportLocalHtmlOpenFailure`, `localHtmlLinkHandler` | — |
| `packages/app-components/src/lib/openInTarget.ts` | `packages/app-components/src/lib/openInTarget.rs` | `loadDefaultOpenInTarget`, `useDefaultOpenInTarget`, `saveDefaultOpenInTarget`, `resolveOpenInTarget`, `resolvePreferredOpenInTarget` | — |
| `packages/app-composer/src/features/attachment/inventory.ts` | `packages/app-composer/src/features/attachment/inventory.rs` | `AttachmentInventoryStep`, `isAttachmentInventoryStep`, `createAttachmentInventoryPlugin`, `deactivateAttachmentStep` | `activateAttachmentStep`, `reorderAttachmentStep`, `deactivateAttachmentTransaction`, `removeAttachmentReferencesTransaction`, `insertAttachmentsTransaction` |
| `apps/desktop/src/main/release/updater.ts` | `apps/desktop/src/main/release/updater.rs` | `startAutoUpdater`, `requestUpdateCheck`, `requestUpdateDownload`, `requestUpdateInstall` | `initAutoUpdater`, `getUpdateStatus`, `getUpdateAutoDownload`, `setUpdateAutoDownload` |
| `apps/desktop/src/main/diagnostics/diagnostics-export.ts` | `apps/desktop/src/main/diagnostics/diagnostics-export.rs` | `collectDiagnosticsEntries`, `writeDiagnosticsZip`, `diagnosticsFileName`, `collectFeedbackDiagnosticsArchive` | `openLogsFolder` |
| `packages/app-components/src/worktree/createPresentation.ts` | `packages/app-components/src/worktree/createPresentation.rs` | `createStepLabel`, `createBlockView`, `createDecisionCardView`, `createInvalidCardView` | — |
| `packages/app-composer/src/runtime/editorStateCache.ts` | `packages/app-composer/src/runtime/editorStateCache.rs` | `stashEditorState`, `takeEditorState`, `discardStashedEditorState`, `clearStashedEditorStates` | — |
| `packages/app-composer/src/model/wireCodec.ts` | `packages/app-composer/src/model/wireCodec.rs` | `mayContainSessionLink`, `decodeSkillMention`, `decodeSkillName` | `serializeMention`, `serializeAttachment`, `decodeQuoteAttrs`, `pastedTextCharCount` |
| `apps/desktop/src/main/terminal/processes.ts` | `apps/desktop/src/main/terminal/processes.rs` | `parseUnixProcesses`, `readUnixProcessMemory`, `parseWindowsProcesses` | `parseUnixProcessMemory`, `descendantsOf`, `readTerminalProcesses` |
| `packages/app-client/src/lib/sessionReferences.ts` | `packages/app-client/src/lib/sessionReferences.rs` | `sessionLogPath`, `renderSessionReferences`, `hasUnresolvedSessionReferences` | `sessionMentionCandidates`, `withSessionReferences` |
| `apps/desktop/src/main/browser/browser-automation.ts` | `apps/desktop/src/main/browser/browser-automation.rs` | `browserTakeoverRefusal`, `browserAutomationGeneration`, `browserAutomationState` | — |
| `apps/desktop/src/main/window/main-window.ts` | `apps/desktop/src/main/window/main-window.rs` | `isRendererUnresponsive`, `onRendererUnresponsive`, `reloadMainWindow` | — |
| `packages/app-client/src/stores/warnings.ts` | `packages/app-client/src/stores/warnings.rs` | `warningDetail`, `operationFailureNotice`, `warningsStore` | — |
| `packages/app-components/src/composer/modelMenuShared.ts` | `packages/app-components/src/composer/modelMenuShared.rs` | `trackRowElement`, `supportsThinkingSubmenu`, `modelCapabilityText` | — |
| `packages/app-core/src/lib/transcriptSearch.ts` | `packages/app-core/src/lib/transcriptSearch.rs` | `collectMatchRanges`, `setSearchHighlights`, `clearSearchHighlights` | — |
| `packages/app-markdown/src/lib/codeWrap.ts` | `packages/app-markdown/src/lib/codeWrap.rs` | `applyCodeBlockState`, `ensureCodeCopyTooltip`, `ensureCodeBlockToggles` | — |
| `apps/desktop/src/main/terminal/manager.ts` | `apps/desktop/src/main/terminal/manager.rs` | `createTerminalManager`, `initTerminalManager` | `getTerminalManager`, `killAllTerminals`, `waitForTerminalExits`, `killStaleTerminals` |
| `apps/desktop/src/main/shell/shortcuts.ts` | `apps/desktop/src/main/shell/shortcuts.rs` | `setGlobalShortcutForAction`, `setGlobalShortcutTerminalFocus` | `setGlobalShortcut`, `setGlobalShortcutSuspended`, `unregisterGlobalShortcuts` |
| `packages/app-client/src/stores/goal.ts` | `packages/app-client/src/stores/goal.rs` | `getGoalHooks`, `goalStore` | `goalErrorMessage`, `setGoalHooks` |
| `packages/app-core/src/lib/transcriptSelectAll.ts` | `packages/app-core/src/lib/transcriptSelectAll.rs` | `closestRegion`, `selectContentsOf` | `isEditableTarget` |
| `apps/desktop/src/main/shell/jump-list.ts` | `apps/desktop/src/main/shell/jump-list.rs` | `updateJumpList`, `setJumpListLocale` | — |
| `apps/desktop/src/main/shell/taskbar.ts` | `apps/desktop/src/main/shell/taskbar.rs` | `createTaskbarAttention`, `setTaskbarAttention` | — |
| `apps/desktop/src/main/system/power-save-blocker.ts` | `apps/desktop/src/main/system/power-save-blocker.rs` | `getPowerSaveBlockerMode`, `isPowerSaveBlockerEnabled` | — |
| `apps/desktop/src/renderer/composables/terminalInstances.ts` | `apps/desktop/src/renderer/composables/terminalInstances.rs` | `prepareTerminalInstance`, `takePreparedTerminal` | — |
| `packages/app-client/src/client/deps.ts` | `packages/app-client/src/client/deps.rs` | `hasKimiClientApiDeps`, `clientLocale` | — |
| `packages/app-client/src/lib/oauthAuthWake.ts` | `packages/app-client/src/lib/oauthAuthWake.rs` | `createDesktopAuthWake`, `createWebAuthWake` | — |
| `packages/app-client/src/lib/oauthAutoOpen.ts` | `packages/app-client/src/lib/oauthAutoOpen.rs` | `createWebOAuthAutoOpen`, `createDesktopOAuthAutoOpen` | — |
| `packages/app-composer/src/features/link/url.ts` | `packages/app-composer/src/features/link/url.rs` | `parseGitHubReference`, `cleanGitHubPageTitle` | — |
| `packages/app-composer/src/runtime/composerPlaceholder.ts` | `packages/app-composer/src/runtime/composerPlaceholder.rs` | `buildComposerPlaceholderOverlay`, `setComposerPlaceholderOverlayText` | — |
| `packages/app-core/src/lib/permissionMode.ts` | `packages/app-core/src/lib/permissionMode.rs` | `saveStickyPermission`, `saveStickyPermissionAt` | — |
| `packages/app-core/src/lib/sessionRoute.ts` | `packages/app-core/src/lib/sessionRoute.rs` | `mainViewFromLocation`, `mainViewPath` | — |
| `apps/desktop/src/main/screenshot/screenshot-output.ts` | `apps/desktop/src/main/screenshot/screenshot-output.rs` | `pinMenu` | `saveScreenshot`, `copyScreenshot`, `createPinnedScreenshot`, `pinnedScreenshotBuffer`, `initPinnedScreenshotIpc` |
| `apps/desktop/src/main/app/quit-confirm.ts` | `apps/desktop/src/main/app/quit-confirm.rs` | `setQuitConfirmLocale` | `shouldBlockQuit`, `shouldBlockRelaunch`, `confirmUpdateRestart` |
| `apps/desktop/src/main/app/protocol.ts` | `apps/desktop/src/main/app/protocol.rs` | `handleRendererRequest` | `registerAppSchemes`, `registerRendererProtocol` |
| `apps/desktop/src/main/app/deep-link.ts` | `apps/desktop/src/main/app/deep-link.rs` | `deepLinkSchemeAvailable` | `registerDeepLinkScheme` |
| `apps/desktop/src/main/release/stable-settings-import.ts` | `apps/desktop/src/main/release/stable-settings-import.rs` | `isStableAppRunning` | `consumePendingStableImport` |
| `apps/desktop/src/main/screenshot/screenshot-windows.ts` | `apps/desktop/src/main/screenshot/screenshot-windows.rs` | `screenshotWindowListExecutablePath` | `listScreenshotWindows` |
| `apps/desktop/src/main/shell/external-links.ts` | `apps/desktop/src/main/shell/external-links.rs` | `reportExternalLinkFailure` | `installExternalLinkGuard` |
| `apps/desktop/src/shared/browser-validator.ts` | `apps/desktop/src/shared/browser-validator.rs` | `defineBrowserValidator` | `browserValidatorSchema` |
| `packages/app-client/src/client/observationScope.ts` | `packages/app-client/src/client/observationScope.rs` | `createObservationScope` | `resetObservationScopes` |
| `packages/app-client/src/client/toast.ts` | `packages/app-client/src/client/toast.rs` | `createKimiToast` | `onToast` |
| `packages/app-client/src/composables/useIsMobile.ts` | `packages/app-client/src/composables/useIsMobile.rs` | `useIsWideMobile` | `isMobileDeviceFamily` |
| `packages/app-client/src/stores/permissions.ts` | `packages/app-client/src/stores/permissions.rs` | `permissionsStore` | `setPermissionsHooks` |
| `packages/app-composer/src/features/attachment/tooltipResolver.ts` | `packages/app-composer/src/features/attachment/tooltipResolver.rs` | `getAttachmentTooltipResolver` | `setAttachmentTooltipResolver` |
| `packages/app-composer/src/model/clipboard.ts` | `packages/app-composer/src/model/clipboard.rs` | `parseClipboardText` | `serializeClipboardSlice` |
| `packages/app-composer/src/model/commandText.ts` | `packages/app-composer/src/model/commandText.rs` | `normalizedDocText` | `docText` |
| `apps/desktop/src/backend/desktopBackend.ts` | `apps/desktop/src/backend/desktopBackend.rs` | `parseWindowsBashEnv` | — |
| `apps/desktop/src/main/app/runtime-environment.ts` | `apps/desktop/src/main/app/runtime-environment.rs` | `captureOriginalRuntimeEnvironment` | — |
| `apps/desktop/src/main/browser/browser-local-file.ts` | `apps/desktop/src/main/browser/browser-local-file.rs` | `BrowserLocalFileError` | — |
| `apps/desktop/src/main/diagnostics/incidents.ts` | `apps/desktop/src/main/diagnostics/incidents.rs` | `writeIncident` | — |
| `apps/desktop/src/main/server/region.ts` | `apps/desktop/src/main/server/region.rs` | `whenServerRegionSource` | — |
| `apps/desktop/src/main/server/session-continue.ts` | `apps/desktop/src/main/server/session-continue.rs` | `listBusySessions` | — |
| `apps/desktop/src/renderer/components/panel/panelAdapters.ts` | `apps/desktop/src/renderer/components/panel/panelAdapters.rs` | `panelTabProps` | — |
| `apps/desktop/src/renderer/composables/useJumpList.ts` | `apps/desktop/src/renderer/composables/useJumpList.rs` | `createJumpListReporter` | — |
| `apps/desktop/src/renderer/composables/useQuitConfirm.ts` | `apps/desktop/src/renderer/composables/useQuitConfirm.rs` | `createQuitConfirmHandler` | — |
| `apps/desktop/src/renderer/composables/useSessionInfoLayout.ts` | `apps/desktop/src/renderer/composables/useSessionInfoLayout.rs` | `useSessionInfoMotion` | — |
| `apps/desktop/src/renderer/internal-page/useInternalPage.ts` | `apps/desktop/src/renderer/internal-page/useInternalPage.rs` | `provideInternalPage` | — |
| `apps/desktop/src/renderer/lib/browserAnnotationHost.ts` | `apps/desktop/src/renderer/lib/browserAnnotationHost.rs` | `createBrowserAnnotationHost` | — |
| `apps/desktop/src/renderer/lib/browserFavicons.ts` | `apps/desktop/src/renderer/lib/browserFavicons.rs` | `createBrowserFaviconSource` | — |
| `apps/desktop/src/renderer/lib/browserOverlayDialog.ts` | `apps/desktop/src/renderer/lib/browserOverlayDialog.rs` | `registerBrowserOverlayDialog` | — |
| `apps/desktop/src/renderer/lib/browserPageDialogs.ts` | `apps/desktop/src/renderer/lib/browserPageDialogs.rs` | `useBrowserPageDialog` | — |
| `apps/desktop/src/renderer/lib/browserPermissions.ts` | `apps/desktop/src/renderer/lib/browserPermissions.rs` | `useBrowserPermissionDialog` | — |
| `apps/desktop/src/renderer/lib/panelTabContextMenu.ts` | `apps/desktop/src/renderer/lib/panelTabContextMenu.rs` | `usePanelTabContextMenu` | — |
| `apps/desktop/src/renderer/lib/sessionBusyLongtasks.ts` | `apps/desktop/src/renderer/lib/sessionBusyLongtasks.rs` | `createBusyLongtaskWatcher` | — |
| `apps/desktop/src/renderer/lib/sideChatFocus.ts` | `apps/desktop/src/renderer/lib/sideChatFocus.rs` | `armSideChatFocus` | — |
| `apps/desktop/src/renderer/lib/startupMilestones.ts` | `apps/desktop/src/renderer/lib/startupMilestones.rs` | `watchStartupMilestones` | — |
| `apps/desktop/src/renderer/lib/terminalCloseGuard.ts` | `apps/desktop/src/renderer/lib/terminalCloseGuard.rs` | `createTerminalCloseGuard` | — |
| `packages/app-client/src/client/sendFailure.ts` | `packages/app-client/src/client/sendFailure.rs` | `createSendFailureNotifier` | — |
| `packages/app-client/src/client/sessionLifecycle.ts` | `packages/app-client/src/client/sessionLifecycle.rs` | `setSessionLifecycleHandlers` | — |
| `packages/app-client/src/client/sessionOccupancy.ts` | `packages/app-client/src/client/sessionOccupancy.rs` | `retryWhileOccupied` | — |
| `packages/app-client/src/client/useKimiWebClient.ts` | `packages/app-client/src/client/useKimiWebClient.rs` | `startKimiClient` | — |
| `packages/app-client/src/client/usePromptPipeline.ts` | `packages/app-client/src/client/usePromptPipeline.rs` | `createPromptPipeline` | — |
| `packages/app-client/src/client/useSessionAdmin.ts` | `packages/app-client/src/client/useSessionAdmin.rs` | `createSessionAdmin` | — |
| `packages/app-client/src/composables/useCanaryChannel.ts` | `packages/app-client/src/composables/useCanaryChannel.rs` | `createCanaryTracker` | — |
| `packages/app-client/src/composables/useConfirmDialog.ts` | `packages/app-client/src/composables/useConfirmDialog.rs` | `registerConfirmSurface` | — |
| `packages/app-client/src/composables/useConversations.ts` | `packages/app-client/src/composables/useConversations.rs` | `setConversationHooks` | — |
| `packages/app-client/src/lib/appViewportVars.ts` | `packages/app-client/src/lib/appViewportVars.rs` | `createAppViewportVarsWriter` | — |
| `packages/app-client/src/lib/dockMetrics.ts` | `packages/app-client/src/lib/dockMetrics.rs` | `publishDockHeightPx` | — |
| `packages/app-client/src/lib/mediaPreview.ts` | `packages/app-client/src/lib/mediaPreview.rs` | `openImagePreview` | — |
| `packages/app-client/src/lib/perfTracking.ts` | `packages/app-client/src/lib/perfTracking.rs` | `startSessionOpenTiming` | — |
| `packages/app-client/src/lib/sessionExecutionReadiness.ts` | `packages/app-client/src/lib/sessionExecutionReadiness.rs` | `waitForSessionExecution` | — |
| `packages/app-client/src/panel/sideChatCloseGuard.ts` | `packages/app-client/src/panel/sideChatCloseGuard.rs` | `createSideChatCloseGuard` | — |
| `packages/app-client/src/stores/agentStates.ts` | `packages/app-client/src/stores/agentStates.rs` | `agentStatesStore` | — |
| `packages/app-client/src/stores/clientConfigLoader.ts` | `packages/app-client/src/stores/clientConfigLoader.rs` | `createClientConfigLoader` | — |
| `packages/app-client/src/stores/connection.ts` | `packages/app-client/src/stores/connection.rs` | `connectionStore` | — |
| `packages/app-client/src/stores/effortSwitch.ts` | `packages/app-client/src/stores/effortSwitch.rs` | `effortSwitchStore` | — |
| `packages/app-client/src/stores/modelSwitchConfirm.ts` | `packages/app-client/src/stores/modelSwitchConfirm.rs` | `modelSwitchConfirmStore` | — |
| `packages/app-client/src/stores/notifications.ts` | `packages/app-client/src/stores/notifications.rs` | `notificationsStore` | — |
| `packages/app-client/src/stores/pinnedOrder.ts` | `packages/app-client/src/stores/pinnedOrder.rs` | `pinnedOrderStore` | — |
| `packages/app-client/src/stores/sessionRuntime.ts` | `packages/app-client/src/stores/sessionRuntime.rs` | `sessionRuntimeStore` | — |
| `packages/app-components/src/chatTurnRendering.ts` | `packages/app-components/src/chatTurnRendering.rs` | `toolNoteCue` | — |
| `packages/app-components/src/chat/tool-calls/goalToolOutput.ts` | `packages/app-components/src/chat/tool-calls/goalToolOutput.rs` | `useGoalToolCard` | — |
| `packages/app-components/src/chat/turnFilePathIndex.ts` | `packages/app-components/src/chat/turnFilePathIndex.rs` | `turnToolFilePaths` | — |
| `packages/app-components/src/composer/browserReferenceDetails.ts` | `packages/app-components/src/composer/browserReferenceDetails.rs` | `useBrowserReferenceDetails` | — |
| `packages/app-components/src/composer/menuScroll.ts` | `packages/app-components/src/composer/menuScroll.rs` | `useComposerMenuScroll` | — |
| `packages/app-components/src/dialogs/pastedTextDialog.ts` | `packages/app-components/src/dialogs/pastedTextDialog.rs` | `usePastedTextStats` | — |
| `packages/app-composer/src/runtime/workModePill.ts` | `packages/app-composer/src/runtime/workModePill.rs` | `buildWorkModePill` | — |
| `packages/app-composer/src/transcript/clipboardBridge.ts` | `packages/app-composer/src/transcript/clipboardBridge.rs` | `copyTextWithFlavor` | — |
| `packages/app-core/src/api/daemon/http.ts` | `packages/app-core/src/api/daemon/http.rs` | `DaemonHttpClient` | — |
| `packages/app-core/src/api/daemon/mappers.ts` | `packages/app-core/src/api/daemon/mappers.rs` | `toAppQueuedInput` | — |
| `packages/app-core/src/api/daemon/ws.ts` | `packages/app-core/src/api/daemon/ws.rs` | `DaemonEventSocket` | — |
| `packages/app-core/src/composables/defaultFontFamilies.ts` | `packages/app-core/src/composables/defaultFontFamilies.rs` | `readSystemFontFamilies` | — |
| `packages/app-core/src/lib/followScroll.ts` | `packages/app-core/src/lib/followScroll.rs` | `nestedScrollerTakesUpwardScroll` | — |
| `packages/app-core/src/lib/modelThinking.ts` | `packages/app-core/src/lib/modelThinking.rs` | `commitLevel` | — |
| `packages/app-core/src/lib/oauthLoginCards.ts` | `packages/app-core/src/lib/oauthLoginCards.rs` | `resolveOAuthLoginCards` | — |
| `packages/app-core/src/lib/rcDevices.ts` | `packages/app-core/src/lib/rcDevices.rs` | `readRcDeviceId` | — |
| `packages/app-core/src/lib/rivePlayback.ts` | `packages/app-core/src/lib/rivePlayback.rs` | `bindRivePlayback` | — |
| `packages/app-core/src/lib/searchHighlight.ts` | `packages/app-core/src/lib/searchHighlight.rs` | `escapeRegExp` | — |
| `packages/app-core/src/lib/snapshotSync.ts` | `packages/app-core/src/lib/snapshotSync.rs` | `createCoalescedAsyncRunner` | — |
| `packages/app-core/src/lib/transcriptScroll/anchor.ts` | `packages/app-core/src/lib/transcriptScroll/anchor.rs` | `createDomAnchors` | — |
| `packages/app-markdown/src/lib/codeScrollbars.ts` | `packages/app-markdown/src/lib/codeScrollbars.rs` | `resolveCodeBlockViewport` | — |
| `packages/app-markdown/src/lib/historyImages.ts` | `packages/app-markdown/src/lib/historyImages.rs` | `createHistoryImageCache` | — |
| `packages/app-markdown/src/lib/imageSizes.ts` | `packages/app-markdown/src/lib/imageSizes.rs` | `createMarkdownImageSizes` | — |
| `packages/app-ui/src/composables/menuStack.ts` | `packages/app-ui/src/composables/menuStack.rs` | `trackMenuSurface` | — |
| `packages/app-ui/src/composables/viewportDismiss.ts` | `packages/app-ui/src/composables/viewportDismiss.rs` | `subscribeViewportChange` | — |
| `packages/app-ui/src/lib/terminalTheme.ts` | `packages/app-ui/src/lib/terminalTheme.rs` | `readTerminalTheme` | — |
| `apps/desktop/src/main/diagnostics/system-metrics.ts` | `apps/desktop/src/main/diagnostics/system-metrics.rs` | — | `aggregateProcessMetrics`, `readDescendantProcesses`, `summarizeDescendantProcesses`, `startDesktopSystemMetrics`, `stopDesktopSystemMetrics`, `readRendererJsHeap` |
| `packages/app-components/src/lib/toolMeta.ts` | `packages/app-components/src/lib/toolMeta.rs` | — | `toolLabel`, `toolSummary`, `computerUseArgFields`, `toolChip`, `toolGlyph` |
| `apps/desktop/src/main/diagnostics/track.ts` | `apps/desktop/src/main/diagnostics/track.rs` | — | `setDesktopTrackImpl`, `setRuntimeLocale`, `getRuntimeLocale` |
| `apps/desktop/src/main/browser/browser-agent-downloads.ts` | `apps/desktop/src/main/browser/browser-agent-downloads.rs` | — | `probeDownloadsAccessSync`, `probeDownloadsAccess` |
| `apps/desktop/src/main/server/server-auth.ts` | `apps/desktop/src/main/server/server-auth.rs` | — | `registerAppWebContents`, `installEmbeddedServerAuthInjection` |
| `apps/desktop/src/main/system/shell-env.ts` | `apps/desktop/src/main/system/shell-env.rs` | — | `stopShellEnvProbe`, `startShellEnvProbe` |
| `apps/desktop/src/main/system/windows-lid-state.ts` | `apps/desktop/src/main/system/windows-lid-state.rs` | — | `withWindowsLidLock`, `openWindowsLidState` |
| `apps/desktop/src/shared/browser-overlay.ts` | `apps/desktop/src/shared/browser-overlay.rs` | — | `asBrowserOverlayMenuId`, `asBrowserOverlayMenuRequest` |
| `packages/app-composer/src/transcript/mentionTooltipUtils.ts` | `packages/app-composer/src/transcript/mentionTooltipUtils.rs` | — | `tooltipPillIdentity`, `consumeSelectedMediaEscape` |
| `packages/app-core/src/client/sessionTasks.ts` | `packages/app-core/src/client/sessionTasks.rs` | — | `sessionTasksToAppTasks`, `subagentDisplayName` |
| `packages/app-core/src/lib/desktopFlag.ts` | `packages/app-core/src/lib/desktopFlag.rs` | — | `hasDesktopBridge`, `sessionLinksSupported` |
| `apps/desktop/src/main/app/permissions.ts` | `apps/desktop/src/main/app/permissions.rs` | — | `installPermissionHandler` |
| `apps/desktop/src/main/app/screens.ts` | `apps/desktop/src/main/app/screens.rs` | — | `screenLocale` |
| `apps/desktop/src/main/browser/browser-element-semantics.ts` | `apps/desktop/src/main/browser/browser-element-semantics.rs` | — | `browserElementSemantics` |
| `apps/desktop/src/main/browser/browser-host-bridge.ts` | `apps/desktop/src/main/browser/browser-host-bridge.rs` | — | `startBrowserHostBridge` |
| `apps/desktop/src/main/browser/browser-system-permissions.ts` | `apps/desktop/src/main/browser/browser-system-permissions.rs` | — | `openBrowserSystemPermissionSettings` |
| `apps/desktop/src/main/browser/browser-tool-output.ts` | `apps/desktop/src/main/browser/browser-tool-output.rs` | — | `formatBrowserToolResult` |
| `apps/desktop/src/main/diagnostics/log-retention.ts` | `apps/desktop/src/main/diagnostics/log-retention.rs` | — | `scheduleDiagnosticPruning` |
| `apps/desktop/src/main/diagnostics/trace.ts` | `apps/desktop/src/main/diagnostics/trace.rs` | — | `getTraceRecorder` |
| `apps/desktop/src/main/home.ts` | `apps/desktop/src/main/home.rs` | — | `resolveKimiHome` |
| `apps/desktop/src/main/release/pr-preview-runtime.ts` | `apps/desktop/src/main/release/pr-preview-runtime.rs` | — | `getPrPreviewRuntimeContext` |
| `apps/desktop/src/main/server/backend-process.ts` | `apps/desktop/src/main/server/backend-process.rs` | — | `startDesktopBackendProcess` |
| `apps/desktop/src/main/shell/dock-icon.ts` | `apps/desktop/src/main/shell/dock-icon.rs` | — | `initDockIcon` |
| `apps/desktop/src/main/window/white-screen-watchdog.ts` | `apps/desktop/src/main/window/white-screen-watchdog.rs` | — | `attachWhiteScreenWatchdog` |
| `apps/desktop/src/renderer/screenshot/editor.ts` | `apps/desktop/src/renderer/screenshot/editor.rs` | — | `ScreenshotEditor` |
| `packages/app-client/src/composables/useApprovalActions.ts` | `packages/app-client/src/composables/useApprovalActions.rs` | — | `useApprovalActions` |
| `packages/app-client/src/composables/useNotification.ts` | `packages/app-client/src/composables/useNotification.rs` | — | `shouldNotifyCompletion` |
| `packages/app-client/src/lib/composerDraftLifecycle.ts` | `packages/app-client/src/lib/composerDraftLifecycle.rs` | — | `persistComposerDraftSnapshot` |
| `packages/app-client/src/stores/prompt.ts` | `packages/app-client/src/stores/prompt.rs` | — | `promptStore` |
| `packages/app-components/src/lib/fileStaleness.ts` | `packages/app-components/src/lib/fileStaleness.rs` | — | `editedFileMarkers` |
| `packages/app-core/src/api/daemon/client.ts` | `packages/app-core/src/api/daemon/client.rs` | — | `DaemonKimiWebApi` |
| `packages/app-core/src/api/daemon/superagentWs.ts` | `packages/app-core/src/api/daemon/superagentWs.rs` | — | `SuperAgentSocket` |
| `packages/app-core/src/lib/pointerMovement.ts` | `packages/app-core/src/lib/pointerMovement.rs` | — | `ensurePointerTracking` |
| `packages/app-core/src/lib/serverAuth.ts` | `packages/app-core/src/lib/serverAuth.rs` | — | `initServerAuth` |

### 4.4 未声明 `TS_SOURCE` 的 Rust 文件统计

全仓共有 **455** 个非 `index.rs` 文件未声明 `pub const TS_SOURCE`（因此无法自动参与 `TS_LINES` 漂移检测，仅能按相对路径匹配；具体包括全部 98 个 `locales/{en,zh}/` 中的未标头条目及早期手工移植/GPUI 壳文件）。

---

## 五、已知失败项、编译警告与主进程/共享模块行为差异

### 5.1 当前失败项（精确根因）

- `packages/app-components/src/settings/SingleModelEffortPicker.rs`（外部并发扩充导致）：
  - **L838**（`derives_labels_tabs_filtered_groups_and_efforts`）：执行 `state.search_query = "other"; state.watch_provider_or_search(...)` 后期望 `state.active_model_id == "m3"`，实测 `""`（`watch_provider_or_search` 未在筛选后将首个匹配项设为 active）。
  - **L889**（`opens_menu_navigates_selects_and_closes`）：执行 `ArrowRight` 进入 `PickerFocusColumn::Efforts` 后调用 `state.move_effort(1)`，期望 `active_effort_index == 1`，实测 `0`。

### 5.2 非测试主二进制 `kimi-desktop` 编译器警告（`task-1546`，共 37 条）

- **高风险（6 条）**：
  - `private_interfaces`（1 条）：`apps/desktop/src/main/release/pr-preview.rs:721` — `pub fn download_tarball_buffer` 暴露了私有枚举 `TarballDownload`。
  - `unused_must_use` boxed `Fn`（5 条，丢弃了清理/取消订阅闭包）：
    - `apps/desktop/src/renderer/lib/feedbackReceipt.rs` L70, L99, L189, L259（4 处 `show_feedback_toast(...)` 返回的 dismiss 闭包被丢弃）
    - `apps/desktop/src/backend/browser/browser-agent-service.rs` L409（`self.add_abort_listener(...)` 返回的 unsubscribe 闭包被丢弃）
- **死赋值 `unused_assignments`（6 条）**：`taken_notices`、`taken_records`、`last_emit_at`、`variant`、`tag_kind`、`end`。
- **其余风格类（25 条）**：多余 `mut`、多余括号、多余分号。
- **上游依赖警告**：`conversation-rs` 60 warnings；`nix v0.28.0` 含未来 Rust 版本不兼容代码（`cargo report future-incompatibilities --id 1`）。

### 5.3 主进程 / 系统 / 发布 / 架构差异（据 `ALIGNMENT.md` 与磁盘核对）

- `apps/desktop/src/main/server/backend-process.rs`：TS 为 Bun 子进程启动器；Rust 合入 UI `backend_thread` 命令分发器
- `apps/desktop/src/main/shell/tray.rs`：TS 为跨平台 Electron `Tray`；Rust 为 Windows 原生 `Shell_NotifyIconW` + `ITaskbarList3` + `FlashWindowEx` FFI
- `apps/desktop/src/main/screenshot/screenshot-output.rs`：TS 为 Electron 保存/复制/贴图 IPC；Rust 为 GPUI `PinView` + Win32 FFI + PowerShell 抓屏
- `apps/desktop/src/main/release/updater.rs`：非逐行 1:1（整合 feed YAML/semver/rollout 分桶与 `UpdateShared`）
- `apps/desktop/src/main/release/pr-preview-state.rs`：需复核 `stagingRoot`/`keepShas`/`maxTotal` 参数形态及自检 `manifest.json`
- `apps/desktop/src/main/release/pr-preview.rs`：`download_tarball_buffer` 为单次阻塞拉取；`TarballDownload` 枚举私有
- `apps/desktop/src/main/app/relaunch.rs`：`relaunch_with_args` 忽略 `_args` 且未 `exit(0)`
- `apps/desktop/src/main/app/atomic-json.rs`：未显式设置 `0o600` 与 `flush`
- `apps/desktop/src/main/app/protocol.rs`：`renderer_url` 缺 `debug` 参数，token 用 `form_encode` 而非 `encodeURIComponent`
- `apps/desktop/src/main/app/quit-confirm.rs`：缺 `restartTitle`/`restartConfirm` 文案及弹窗/async 编排
- `apps/desktop/src/main/system/open-in.rs`：缺 `system` appId、`isOfficeDocumentPath`、Windows `explorer` `showItemInFolder` 与 `consoleLaunch`
- `apps/desktop/src/main/system/prevent-lid-sleep.rs`：`get_prevent_sleep_state` 中 `lid_needs_repair` 硬编码 `false`
- `apps/desktop/src/main/system/windows-lid-state.rs`：`with_windows_lid_mutex_key` 用 FNV-1a 64-bit 而非 SHA-256，缺 `withWindowsLidLock`
- `apps/desktop/src/main/system/uninstall-power-settings.rs`：缺 `requestSingleInstanceLock` 检查
- `apps/desktop/src/main/terminal/processes.rs`：缺 `startedAt` PID 复用守卫、`parseUnixProcessMemory`/`readUnixProcessMemory`
- `apps/desktop/src/main/diagnostics/log-retention.rs`：缺 `scheduleDiagnosticPruning` 定时器
- `apps/desktop/src/main/diagnostics/system-metrics.rs`：缺 `aggregateProcessMetrics`/`readRendererJsHeap`/`stopDesktopSystemMetrics`
- `apps/desktop/src/main/diagnostics/telemetry-events.rs`：仅移植 88 项事件名，缺 payload 类型
- `apps/desktop/src/main/server/region.rs`：缺 `whenServerRegionSource` 与 `seq` 过期守卫
- `apps/desktop/src/main/server/server-auth.rs`：缺 Electron `registerAppWebContents`/`installEmbeddedServerAuthInjection`
- `apps/desktop/src/main/shell/dock-icon.rs`：缺 `initDockIcon`
- `apps/desktop/src/main/shell/external-links.rs`：缺 `reportExternalLinkFailure`/`installExternalLinkGuard`
- `apps/desktop/src/main/shell/shortcuts.rs`：本文件缺 `setGlobalShortcutForAction`/`setGlobalShortcutSuspended`/`setGlobalShortcutTerminalFocus`
- `apps/desktop/src/main/ipc/bridge/systemBridge.rs`：`as_screenshot_capture_result` 接受 `Value::String` 作为 `pngBytes`，省略 `ipcRenderer` 包装
- `apps/desktop/src/main/ipc/bridge/windowBridge.rs`：`valid_request_id` 用 `u64` 拒绝负整数
- `apps/desktop/src/main/browser/local-pages-policy.rs`：缺 `createLocalPagesPolicy` 超时封装与 warn 日志
- `apps/desktop/src/main/browser/browser-local-file.rs`：缺 `STAT_TIMEOUT_MS` 超时、`resolve()` 规范化与 `localFileAddressUrl` 重导出
- `apps/desktop/src/main/browser/browser-favicon.rs`：缺 async `loadBrowserFavicon` 拉取循环
- `apps/desktop/src/shared/browser-control.rs`：省略 `BrowserControlActivity.rect` 与 surface/activity/takeover 解析器
- `apps/desktop/src/renderer/lib/nativeBrowser.rs`：struct 含 4 个多余参数字段 `browserId`/`text`/`options`/`request`
- `apps/desktop/src/renderer/lib/keymap.rs`：缺 `SHORTCUT_ACTIONS`/`matchBinding`/`effectiveBinding`/`findConflict` 等纯函数
- `apps/desktop/src/renderer/composables/usePrPreview.rs`：缺 `FOCUS_UPDATE_CHECK_COOLDOWN_MS=10_000`、`update` 字段、`normalizeActivePrPreviewUpdate`、`checkUpdate`、`onPrPreviewState`、focus 监听

### 5.4 `app-client` / `app-core` / `app-composer` 剩余已知差异

- `packages/app-core/src/lib/resolveRelativePath.rs`：`unc_root` 要求 `\\server\share` 后带分隔符
- `packages/app-core/src/lib/safeStorage.rs`：静默吞错未按 DOMException 调用 `logWarn`
- `packages/app-core/src/lib/rcDevices.rs`：省略 `sessionStorage` 相关 `readRcDeviceId`/`readStoredRcDeviceId`/`storeRcDeviceId`
- `packages/app-core/src/lib/providerPresets.rs`：`catalogNameToProviderId` 括号嵌套与非字母数字替换为空格而非剔除
- `packages/app-core/src/lib/slashCommands.rs`：`filter_command_matches` 未接入 Fuse.js + 拼音搜索
- `packages/app-core/src/lib/sessionEmoji.rs`：手写前导 emoji 簇子集替代 `Intl.Segmenter`
- `packages/app-core/src/lib/sessionRoute.rs`：使用 `isSessionAdminLocation` 替代 `mainViewFromLocation`/`mainViewPath` 等
- `packages/app-core/src/lib/uiPreferences.rs`：使用本地文件与布尔 `imported` 替代 `safeStorage` + listener + `importedVersion=2`
- `packages/app-core/src/lib/transcriptStability.rs`：缺 DOM 对应的 `describeStabilityTarget`/`createStabilityProbe`
- `packages/app-core/src/lib/transcriptScroll/scrollController.rs`：DOM 观察/动画循环未移植
- `packages/app-client/src/composables/usePlugins.rs`：`make_row` L436 忽略 `is_macos_desktop`
- `packages/app-client/src/composables/usePanelTabs.rs`：缺 `browserTabOpeners` 连续同 opener 跳过
- `packages/app-client/src/stores/{sessionList,auth,config}.rs`：缺完整 async Pinia actions（及 `sessionList.rs` 的 `restoredAtBySession`）
- `packages/app-client/src/testing/worktreeFixtures.rs`：`pick()` 以零值判空
- `packages/app-components/src/index.rs`、`packages/app-core/src/api/index.rs`、`packages/app-ui/src/index.rs`：部分 barrel 重导出
- `packages/app-composer/src/model/inlineLinks.rs`：`submit_normalized_text` 未填充 source map `spans`
- `packages/app-composer/src/model/schema.rs`：`attachment_node` 省略 `kind`
- `packages/app-composer/src/model/transactions.rs`：`build_text_range_replacement` 未建模 `closeHistory`
- `packages/app-composer/src/runtime/plugins.rs`：DOM 插件构造器未建模

---

## 六、国际化（i18n）全量差异审计（零截断完整明细）

### 6.1 高危：占位符不匹配 bug（6 条）

| 语言/命名空间.键 | TS 完整文案 | Rust `locale_entries` 完整文案 |
|---|---|---|
| `en/conversation.retryDelaySeconds` | `{duration}` | `{secs}s` |
| `en/conversation.retryAttemptDetail` | `Attempt {n}/{max} · retrying in {duration}` | `Attempt {n}/{max} · retrying in {delayMs}ms` |
| `en/sidebar.forcedUpgradeSkipIn` | `Skip for this run ({duration})` | `Skip for this run ({seconds}s)` |
| `zh/conversation.retryDelaySeconds` | `{duration}` | `{secs}s` |
| `zh/conversation.retryAttemptDetail` | `第 {n}/{max} 次尝试 · {duration}后重试` | `第 {n}/{max} 次尝试 · {delayMs}ms 后重试` |
| `zh/sidebar.forcedUpgradeSkipIn` | `本次跳过（{duration}）` | `本次跳过（{seconds}s）` |

### 6.2 文案值差异全表（55 条，完整无截断）

| 语言/命名空间.键 | TS 完整文案 | Rust `locale_entries` 完整文案 |
|---|---|---|
| `en/conversation.retryDelaySeconds` | `{duration}` | `{secs}s` |
| `en/conversation.retryAttemptDetail` | `Attempt {n}/{max} · retrying in {duration}` | `Attempt {n}/{max} · retrying in {delayMs}ms` |
| `en/inspector.copyFailed` | `Copy failed` | `Copy failed. Please try again` |
| `en/inspector.copyPart` | `Copy part` | `Copy section` |
| `en/inspector.tokens` | `{n} tokens` | `~{n} tokens` |
| `en/inspector.toolParameters` | `Parameters` | `Input parameters` |
| `en/inspector.schemaConstraints` | `Schema constraints` | `Other constraints` |
| `en/inspector.selectSession` | `Select a session` | `Select a chat to view its context` |
| `en/inspector.currentContextHint` | `Current context composition` | `System prompt, tools, and messages held by this chat at the displayed time. Per-item token counts are estimates. Refresh to update.` |
| `en/inspector.showMore` | `Show {n} more` | `More ({n} remaining)` |
| `en/inspector.attachmentData` | `Attachment data` | `Media content` |
| `en/inspector.mediaHint` | `Sent to the model as media` | `Encoded media summarized` |
| `en/inspector.messageText` | `Message` | `Content` |
| `en/settings.lab.contextInspectorHint` | `Show context usage and composition in the composer ring and session info.` | `Show context usage and composition in the composer ring and session info, and inspect each item the model receives.` |
| `en/settings.lab.features.wait_for.title` | `Wait for background tasks` | `WaitFor tool` |
| `en/settings.lab.features.wait_for.description` | `Wait for background tasks to finish without ending the current turn.` | `Give the model the WaitFor tool so it can wait for background tasks inside the current turn instead of ending the turn and being re-invoked.` |
| `en/settings.plugins.customInstallPlaceholder` | `https://…, git{'@'}…, or /path/to/plugin` | `https://… or /path/to/plugin` |
| `en/settings.plugins.customInstallHint` | `Accepts a Git / GitHub / GitLab repo or subdirectory URL, an HTTPS zip URL, or a local directory path.` | `Accepts an https zip URL, a GitHub repo URL, or a local directory path.` |
| `en/settings.noSecondaryModel` | `No subagent model` | `Follow default model` |
| `en/settings.secondaryModelHintLocalOnly` | `Subagent settings apply to projects on this machine only` | `Model and thinking effort that subagents use by default; applies to projects on this machine only` |
| `en/settings.debugModeHint` | `Shows per-step request timing and hidden model context inline in chat, and records REST requests, WebSocket frames, and app events while the Debug Inspector is open` | `Records REST requests, WebSocket frames, and app events. Open Inspector from the right panel` |
| `en/sidebar.forcedUpgradeSkipIn` | `Skip for this run ({duration})` | `Skip for this run ({seconds}s)` |
| `zh/conversation.retryDelaySeconds` | `{duration}` | `{secs}s` |
| `zh/conversation.retryAttemptDetail` | `第 {n}/{max} 次尝试 · {duration}后重试` | `第 {n}/{max} 次尝试 · {delayMs}ms 后重试` |
| `zh/inspector.copyFailed` | `复制失败` | `复制失败，请重试` |
| `zh/inspector.copyPart` | `复制片段` | `复制此段` |
| `zh/inspector.copyText` | `复制文本` | `复制全文` |
| `zh/inspector.previousItem` | `上一项` | `上一条` |
| `zh/inspector.nextItem` | `下一项` | `下一条` |
| `zh/inspector.tokens` | `{n} 个令牌` | `~{n} tokens` |
| `zh/inspector.toolParameters` | `工具参数` | `输入参数` |
| `zh/inspector.schemaConstraints` | `Schema 约束` | `其他约束` |
| `zh/inspector.emptyMessage` | `没有内容` | `没有正文` |
| `zh/inspector.selectSession` | `请选择一个会话` | `选择一个会话查看上下文` |
| `zh/inspector.currentContextHint` | `当前上下文组成` | `读取时会话保留的系统提示、工具定义与消息，按需从服务端获取。各项 token 数为估算值。点击刷新可更新` |
| `zh/inspector.refresh` | `刷新` | `重新读取` |
| `zh/inspector.tokenCount` | `Token 数量` | `Tokens` |
| `zh/inspector.showMore` | `显示其余 {n} 项` | `更多（剩余 {n} 项）` |
| `zh/inspector.attachmentData` | `附件数据` | `媒体内容` |
| `zh/inspector.mediaHint` | `作为媒体发送给模型` | `编码媒体已摘要展示` |
| `zh/inspector.promptText` | `系统提示词` | `系统提示` |
| `zh/inspector.messageText` | `消息` | `正文` |
| `zh/providers.catalog.sourceRegistry` | `api.json 源` | `注册表` |
| `zh/providers.catalog.registryHint` | `从 api.json 源导入供应商与模型；同一 URL 重复导入即为刷新` | `从 api.json 注册表导入供应商与模型；同一 URL 重复导入即为刷新` |
| `zh/providers.catalog.registryUrlLabel` | `api.json 源 URL` | `注册表 URL` |
| `zh/providers.error.registryUrlRequired` | `api.json 源 URL 不能为空` | `注册表 URL 不能为空` |
| `zh/settings.lab.contextInspectorHint` | `在输入框圆环和会话信息中显示上下文的用量和组成` | `在输入框圆环和会话信息中显示上下文的用量和组成，并可逐条查看模型收到的内容` |
| `zh/settings.lab.features.wait_for.title` | `等待后台任务` | `WaitFor 工具` |
| `zh/settings.lab.features.wait_for.description` | `等待后台任务完成而不结束当前回合。` | `向模型提供 WaitFor 工具，使其能在当前轮内等待后台任务，而不必结束本轮后被重新调用。` |
| `zh/settings.plugins.customInstallPlaceholder` | `https://…、git{'@'}… 或 /本地/目录` | `https://… 或 /本地/目录` |
| `zh/settings.plugins.customInstallHint` | `支持 Git / GitHub / GitLab 仓库或子目录地址、HTTPS zip 链接或本地目录路径。` | `支持 https zip 链接、GitHub 仓库地址或本地目录路径。` |
| `zh/settings.noSecondaryModel` | `未选择子智能体模型` | `跟随默认模型` |
| `zh/settings.secondaryModelHintLocalOnly` | `子智能体设置仅对本机项目生效` | `子智能体默认使用的模型与思考强度，仅对本机项目生效` |
| `zh/settings.debugModeHint` | `在对话流中内联展示每步请求耗时和平时隐藏的模型上下文，并在调试面板打开期间录制 REST 请求、WebSocket 帧和应用事件` | `记录 REST 请求、WebSocket 帧和应用事件，可在右侧面板打开调试面板` |
| `zh/sidebar.forcedUpgradeSkipIn` | `本次跳过（{duration}）` | `本次跳过（{seconds}s）` |

### 6.3 Rust `locale_entries` 冗余旧词条（8 个文件 / 56 条全名）

- **`en/browser`**（4 条）：`downloads.timeLeft.seconds`, `downloads.timeLeft.minutes`, `downloads.timeLeft.hours`, `downloads.timeLeft.days`
- **`en/inspector`**（11 条）：`currentContext`, `staleSummary`, `loadFailed`, `viewDetails`, `usedLabel`, `usedPercent`, `usageSummary`, `all`, `selectAll`, `noRolesSelected`, `wrapCode`
- **`en/settings`**（10 条）：`lab.waitFor`, `lab.waitForHint`, `planUsage.durationDay`, `planUsage.durationHour`, `planUsage.durationMinute`, `planUsage.durationSecond`, `secondaryModelHint`, `secondaryModelClearPoolTitle`, `secondaryModelClearPoolMessage`, `secondaryModelClearPoolConfirm`
- **`en/status`**（3 条）：`timeUnitHour`, `timeUnitMinute`, `timeUnitSecond`
- **`zh/browser`**（4 条）：`downloads.timeLeft.seconds`, `downloads.timeLeft.minutes`, `downloads.timeLeft.hours`, `downloads.timeLeft.days`
- **`zh/inspector`**（11 条）：`currentContext`, `staleSummary`, `loadFailed`, `viewDetails`, `usedLabel`, `usedPercent`, `usageSummary`, `all`, `selectAll`, `noRolesSelected`, `wrapCode`
- **`zh/settings`**（10 条）：`lab.waitFor`, `lab.waitForHint`, `planUsage.durationDay`, `planUsage.durationHour`, `planUsage.durationMinute`, `planUsage.durationSecond`, `secondaryModelHint`, `secondaryModelClearPoolTitle`, `secondaryModelClearPoolMessage`, `secondaryModelClearPoolConfirm`
- **`zh/status`**（3 条）：`timeUnitHour`, `timeUnitMinute`, `timeUnitSecond`

### 6.4 `locale_tree()` 与 TS 不一致的文件（36 个，完整键名）

#### `en/approval`（`tree` 缺 60 / `tree` 多出 0）
- 缺：`field.reason`, `field.intent`, `title.powershell`, `title.goal`, `shellTitle.deleteRecursive`, `shellTitle.deleteRecursiveTarget`, `shellTitle.delete`, `shellTitle.deleteTarget`, `shellTitle.move`, `shellTitle.moveTarget`, `shellTitle.copy`, `shellTitle.copyTarget`, `shellTitle.writeFile`, `shellTitle.writeFileTarget`, `shellTitle.changePermissions`, `shellTitle.changePermissionsTarget`, `shellTitle.changeOwner`, `shellTitle.changeOwnerTarget`, `shellTitle.installPackages`, `shellTitle.installPackagesTarget`, `shellTitle.downloadAndExecute`, `shellTitle.downloadAndExecuteTarget`, `shellTitle.download`, `shellTitle.downloadTarget`, `shellTitle.gitDestructive`, `shellTitle.gitDestructiveTarget`, `shellTitle.gitPushForce`, `shellTitle.gitPushForceTarget`, `shellTitle.gitPush`, `shellTitle.gitPushTarget`, `shellTitle.gitCommit`, `shellTitle.systemPower`, `shellTitle.systemPowerTarget`, `shellTitle.diskWrite`, `shellTitle.diskWriteTarget`, `shellTitle.forkBomb`, `shellTitle.privilegeEscalate`, `shellTitle.runTests`, `shellTitle.build`, `shellTitle.runScript`, `shellTitle.runScriptTarget`, `shellTitle.dynamic`, `shellTitle.unanalyzable`, `shellTitle.runCommandNamed`, `shellTitle.privileged`, `shellTitle.withCount`, `shellReason.dangerous`, `shellReason.dangerousDetail`, `shellReason.unanalyzable`, `shellReason.sensitiveFile`, `shellReason.sensitiveFileDetail`, `shellReason.gitControl`, `shellReason.gitControlDetail`, `shellReason.guardian`, `shellReason.guardianDetail`, `shellReason.userRule`, `reviewFailed`, `invocationTarget.skill`, `invocationTarget.agent`, `goalDoneWhen`
#### `en/browser`（`tree` 缺 0 / `tree` 多出 4）
- 多出：`downloads.timeLeft.seconds`, `downloads.timeLeft.minutes`, `downloads.timeLeft.hours`, `downloads.timeLeft.days`
#### `en/browserReference`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`pickHint`
#### `en/commands`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`compactQueue.busy`
#### `en/composer`（`tree` 缺 10 / `tree` 多出 0）
- 缺：`promptPredictionChipLabel`, `linkEditTitle`, `linkTextLabel`, `linkUrlLabel`, `linkEditTextField`, `linkEditUrlField`, `linkEditInvalidUrl`, `linkEditSave`, `linkRemove`, `disabledCommand`
#### `en/conversation`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`turnBlocked`
#### `en/devices`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`renameFailed`
#### `en/filePreview`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`csvTruncatedNotice`
#### `en/header`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`debugContextMenu`
#### `en/inspector`（`tree` 缺 8 / `tree` 多出 11）
- 缺：`usedAmount`, `usedShare`, `totalAmount`, `freeSpace`, `freeSpaceHint`, `autoCompactBuffer`, `autoCompactBufferHint`, `cancelQueuedCompact`
- 多出：`currentContext`, `staleSummary`, `loadFailed`, `viewDetails`, `usedLabel`, `usedPercent`, `usageSummary`, `all`, `selectAll`, `noRolesSelected`, `wrapCode`
#### `en/mediaPreview`（`tree` 缺 2 / `tree` 多出 0）
- 缺：`mute`, `unmute`
#### `en/mobile`（`tree` 缺 35 / `tree` 多出 0）
- 缺：`tabSessions`, `tabProjects`, `tabDevices`, `searchSessions`, `searchProjects`, `noMatchingSessions`, `noSessionsInProject`, `allProjects`, `chatCountLabel`, `deviceCountLabel`, `currentDeviceGroup`, `myDevicesGroup`, `currentDeviceTag`, `viewingCurrentDevice`, `viewQrLink`, `switchDevice`, `switchToThisDevice`, `deviceDetailTitle`, `systemPlatformLabel`, `clientVersionLabel`, `lastConnectedLabel`, `remoteAccessGroup`, `scanQrTitle`, `scanQrHint`, `deviceManageGroup`, `addProjectSubtitle`, `projectTotalCount`, `runningLabel`, `approvalLabel`, `planLabel`, `notifyLabel`, `usageLabel`, `newChatTitle`, `openDevicesPage`, `buildCommitLabel`
#### `en/providers`（`tree` 缺 14 / `tree` 多出 0）
- 缺：`registry.badge`, `registry.managedBy`, `registry.lockedHint`, `registry.keyShared`, `registry.showHidden`, `registry.restore`, `registry.restored`, `registry.deleteConfirm`, `registry.deleteLastConfirm`, `registry.remove`, `registry.removeConfirm`, `registry.removeConfirmYes`, `registry.removed`, `registry.keySaved`
#### `en/settings`（`tree` 缺 148 / `tree` 多出 10）
- 缺：`tabs.edgeGuard`, `lab.autoReview`, `lab.autoReviewHint`, `lab.autoReviewFallbackNoticeTitle`, `lab.autoReviewFallbackNoticeMessage`, `lab.autoReviewFallbackNoticeConfirm`, `plugins.membership`, `plugins.membershipTooltip`, `quotaReset.title`, `quotaReset.availableCount`, `quotaReset.historyLink`, `quotaReset.historyTitle`, `quotaReset.emptyAvailable`, `quotaReset.emptyHistory`, `quotaReset.historyFooter`, `quotaReset.loadMore`, `quotaReset.loadFailed`, `quotaReset.retry`, `quotaReset.defaultCardName`, `quotaReset.expireAt`, `quotaReset.usedAt`, `quotaReset.expiredAt`, `quotaReset.statusUsed`, `quotaReset.statusExpired`, `quotaReset.useAction`, `quotaReset.planUnsupportedTooltip`, `quotaReset.confirmTitle`, `quotaReset.ruleMonthly`, `quotaReset.ruleMonthlyFallback`, `quotaReset.ruleWindows`, `quotaReset.ruleSchedule`, `quotaReset.noQuotaUsedMessage`, `quotaReset.gotIt`, `quotaReset.toastSuccess`, `quotaReset.toastQuotaRefreshed`, `quotaReset.toastFailed`, `quotaReset.toastUnavailable`, `defaultThinking`, `defaultThinkingHint`, `secondaryModelCandidates`, `secondaryModelFollowMain`, `secondaryModelFollowRowHint`, `secondaryModelAllProviderModels`, `secondaryModelAllProviderModelsHint`, `secondaryModelSelectAtLeastOne`, `secondaryModelSelectedCount`, `secondaryModelProviderEmpty`, `secondaryModelEmptyProviderSummary`, `secondaryModelEmptyProvidersSummary`, `secondaryModelHintEmptyProvider`, `secondaryModelHintSelectAtLeastOne`, `secondaryModelHintFollowOnly`, `secondaryModelHintMulti`, `secondaryModelHintFixedSingle`, `secondaryModelNoThinking`, `secondaryModelUnavailable`, `secondaryModelEditDescription`, `secondaryModelRemove`, `secondaryModelReleaseProviderTitle`, `secondaryModelReleaseProviderMessage`, `secondaryModelAddDescription`, `secondaryModelDescriptionPlaceholder`, `secondaryModelSave`, `secondaryModelRuleLabel`, `secondaryModelRuleHint`, `secondaryModelRuleAdd`, `secondaryModelRuleEdit`, `secondaryModelRulePlaceholder`, `secondaryModelRuleExpand`, `secondaryModelRuleCollapse`, `prPreviewPillOutdated`, `prPreviewPillUpdateReady`, `prPreviewPillUpdating`, `prPreviewTooltipOutdated`, `prPreviewTooltipUpdateReady`, `prPreviewMenuOutdated`, `prPreviewMenuUpdateReady`, `prPreviewUpdateNowBtn`, `prPreviewModalUpdateBtn`, `debugModeLockedByUrl`, `debugContext`, `debugContextHint`, `edgeGuard.save`, `edgeGuard.entries.runtimeTitle`, `edgeGuard.entries.runtimeDesc`, `edgeGuard.entries.guardTitle`, `edgeGuard.entries.guardDesc`, `edgeGuard.entries.returnShapingTitle`, `edgeGuard.entries.returnShapingDesc`, `edgeGuard.entries.copilotTitle`, `edgeGuard.entries.copilotDesc`, `edgeGuard.runtime.enabled`, `edgeGuard.runtime.enabledHint`, `edgeGuard.runtime.mode`, `edgeGuard.runtime.modeHint`, `edgeGuard.runtime.modeAuto`, `edgeGuard.runtime.modeNative`, `edgeGuard.runtime.modeOff`, `edgeGuard.runtime.quant`, `edgeGuard.runtime.quantHint`, `edgeGuard.runtime.idleUnload`, `edgeGuard.runtime.interferenceThreshold`, `edgeGuard.runtime.liveStatus`, `edgeGuard.runtime.statusActive`, `edgeGuard.runtime.statusGpuLoaded`, `edgeGuard.runtime.statusNpuOnly`, `edgeGuard.runtime.statusIdle`, `edgeGuard.modules.guardian`, `edgeGuard.modules.goalJudge`, `edgeGuard.modules.visionDigest`, `edgeGuard.modules.toolSelect`, `edgeGuard.modules.knowledgeLearner`, `edgeGuard.modules.contextProjector`, `edgeGuard.guard.enabled`, `edgeGuard.guard.enabledHint`, `edgeGuard.guard.mode`, `edgeGuard.guard.modeHint`, `edgeGuard.guard.edgeGuardMode`, `edgeGuard.guard.edgeGuardModeHint`, `edgeGuard.guard.hostVerify`, `edgeGuard.guard.proactive`, `edgeGuard.guard.rehydrate`, `edgeGuard.guard.refinerEnabled`, `edgeGuard.guard.refinerEnabledHint`, `edgeGuard.guard.localRefiner`, `edgeGuard.guard.localRefinerHint`, `edgeGuard.guard.refinerModel`, `edgeGuard.returnShaping.factCardDistill`, `edgeGuard.returnShaping.factCardDistillHint`, `edgeGuard.returnShaping.colFamily`, `edgeGuard.returnShaping.colPrefill`, `edgeGuard.returnShaping.colChannel`, `edgeGuard.returnShaping.colFold`, `edgeGuard.returnShaping.colCache`, `edgeGuard.copilot.promptOptimizer`, `edgeGuard.copilot.promptOptimizerHint`, `edgeGuard.copilot.promptPrediction`, `edgeGuard.copilot.promptPredictionHint`, `edgeGuard.copilot.autoReview`, `edgeGuard.copilot.autoReviewHint`, `edgeGuard.copilot.autoReviewReviewer`, `edgeGuard.copilot.associativeMemory`, `edgeGuard.copilot.associativeMemoryHint`, `edgeGuard.copilot.autoSessionTitle`, `edgeGuard.copilot.optimizerEffort`, `edgeGuard.copilot.optimizerTimeout`, `edgeGuard.copilot.draftReviewTimeout`, `edgeGuard.copilot.followMain`
- 多出：`lab.waitFor`, `lab.waitForHint`, `planUsage.durationDay`, `planUsage.durationHour`, `planUsage.durationMinute`, `planUsage.durationSecond`, `secondaryModelHint`, `secondaryModelClearPoolTitle`, `secondaryModelClearPoolMessage`, `secondaryModelClearPoolConfirm`
#### `en/shortcuts`（`tree` 缺 2 / `tree` 多出 0）
- 缺：`actions.toggleDebugContext.label`, `actions.toggleDebugContext.desc`
#### `en/sidebar`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`untitledSession`
#### `en/status`（`tree` 缺 0 / `tree` 多出 3）
- 多出：`timeUnitHour`, `timeUnitMinute`, `timeUnitSecond`
#### `en/warnings`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`promptTooLargeMessage`
#### `zh/approval`（`tree` 缺 60 / `tree` 多出 0）
- 缺：`field.reason`, `field.intent`, `title.powershell`, `title.goal`, `shellTitle.deleteRecursive`, `shellTitle.deleteRecursiveTarget`, `shellTitle.delete`, `shellTitle.deleteTarget`, `shellTitle.move`, `shellTitle.moveTarget`, `shellTitle.copy`, `shellTitle.copyTarget`, `shellTitle.writeFile`, `shellTitle.writeFileTarget`, `shellTitle.changePermissions`, `shellTitle.changePermissionsTarget`, `shellTitle.changeOwner`, `shellTitle.changeOwnerTarget`, `shellTitle.installPackages`, `shellTitle.installPackagesTarget`, `shellTitle.downloadAndExecute`, `shellTitle.downloadAndExecuteTarget`, `shellTitle.download`, `shellTitle.downloadTarget`, `shellTitle.gitDestructive`, `shellTitle.gitDestructiveTarget`, `shellTitle.gitPushForce`, `shellTitle.gitPushForceTarget`, `shellTitle.gitPush`, `shellTitle.gitPushTarget`, `shellTitle.gitCommit`, `shellTitle.systemPower`, `shellTitle.systemPowerTarget`, `shellTitle.diskWrite`, `shellTitle.diskWriteTarget`, `shellTitle.forkBomb`, `shellTitle.privilegeEscalate`, `shellTitle.runTests`, `shellTitle.build`, `shellTitle.runScript`, `shellTitle.runScriptTarget`, `shellTitle.dynamic`, `shellTitle.unanalyzable`, `shellTitle.runCommandNamed`, `shellTitle.privileged`, `shellTitle.withCount`, `shellReason.dangerous`, `shellReason.dangerousDetail`, `shellReason.unanalyzable`, `shellReason.sensitiveFile`, `shellReason.sensitiveFileDetail`, `shellReason.gitControl`, `shellReason.gitControlDetail`, `shellReason.guardian`, `shellReason.guardianDetail`, `shellReason.userRule`, `reviewFailed`, `invocationTarget.skill`, `invocationTarget.agent`, `goalDoneWhen`
#### `zh/browser`（`tree` 缺 0 / `tree` 多出 4）
- 多出：`downloads.timeLeft.seconds`, `downloads.timeLeft.minutes`, `downloads.timeLeft.hours`, `downloads.timeLeft.days`
#### `zh/browserReference`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`pickHint`
#### `zh/commands`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`compactQueue.busy`
#### `zh/composer`（`tree` 缺 10 / `tree` 多出 0）
- 缺：`promptPredictionChipLabel`, `linkEditTitle`, `linkTextLabel`, `linkUrlLabel`, `linkEditTextField`, `linkEditUrlField`, `linkEditInvalidUrl`, `linkEditSave`, `linkRemove`, `disabledCommand`
#### `zh/conversation`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`turnBlocked`
#### `zh/devices`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`renameFailed`
#### `zh/filePreview`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`csvTruncatedNotice`
#### `zh/header`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`debugContextMenu`
#### `zh/inspector`（`tree` 缺 8 / `tree` 多出 11）
- 缺：`usedAmount`, `usedShare`, `totalAmount`, `freeSpace`, `freeSpaceHint`, `autoCompactBuffer`, `autoCompactBufferHint`, `cancelQueuedCompact`
- 多出：`currentContext`, `staleSummary`, `loadFailed`, `viewDetails`, `usedLabel`, `usedPercent`, `usageSummary`, `all`, `selectAll`, `noRolesSelected`, `wrapCode`
#### `zh/mediaPreview`（`tree` 缺 2 / `tree` 多出 0）
- 缺：`mute`, `unmute`
#### `zh/mobile`（`tree` 缺 35 / `tree` 多出 0）
- 缺：`tabSessions`, `tabProjects`, `tabDevices`, `searchSessions`, `searchProjects`, `noMatchingSessions`, `noSessionsInProject`, `allProjects`, `chatCountLabel`, `deviceCountLabel`, `currentDeviceGroup`, `myDevicesGroup`, `currentDeviceTag`, `viewingCurrentDevice`, `viewQrLink`, `switchDevice`, `switchToThisDevice`, `deviceDetailTitle`, `systemPlatformLabel`, `clientVersionLabel`, `lastConnectedLabel`, `remoteAccessGroup`, `scanQrTitle`, `scanQrHint`, `deviceManageGroup`, `addProjectSubtitle`, `projectTotalCount`, `runningLabel`, `approvalLabel`, `planLabel`, `notifyLabel`, `usageLabel`, `newChatTitle`, `openDevicesPage`, `buildCommitLabel`
#### `zh/providers`（`tree` 缺 14 / `tree` 多出 0）
- 缺：`registry.badge`, `registry.managedBy`, `registry.lockedHint`, `registry.keyShared`, `registry.showHidden`, `registry.restore`, `registry.restored`, `registry.deleteConfirm`, `registry.deleteLastConfirm`, `registry.remove`, `registry.removeConfirm`, `registry.removeConfirmYes`, `registry.removed`, `registry.keySaved`
#### `zh/settings`（`tree` 缺 148 / `tree` 多出 10）
- 缺：`tabs.edgeGuard`, `lab.autoReview`, `lab.autoReviewHint`, `lab.autoReviewFallbackNoticeTitle`, `lab.autoReviewFallbackNoticeMessage`, `lab.autoReviewFallbackNoticeConfirm`, `plugins.membership`, `plugins.membershipTooltip`, `quotaReset.title`, `quotaReset.availableCount`, `quotaReset.historyLink`, `quotaReset.historyTitle`, `quotaReset.emptyAvailable`, `quotaReset.emptyHistory`, `quotaReset.historyFooter`, `quotaReset.loadMore`, `quotaReset.loadFailed`, `quotaReset.retry`, `quotaReset.defaultCardName`, `quotaReset.expireAt`, `quotaReset.usedAt`, `quotaReset.expiredAt`, `quotaReset.statusUsed`, `quotaReset.statusExpired`, `quotaReset.useAction`, `quotaReset.planUnsupportedTooltip`, `quotaReset.confirmTitle`, `quotaReset.ruleMonthly`, `quotaReset.ruleMonthlyFallback`, `quotaReset.ruleWindows`, `quotaReset.ruleSchedule`, `quotaReset.noQuotaUsedMessage`, `quotaReset.gotIt`, `quotaReset.toastSuccess`, `quotaReset.toastQuotaRefreshed`, `quotaReset.toastFailed`, `quotaReset.toastUnavailable`, `defaultThinking`, `defaultThinkingHint`, `secondaryModelCandidates`, `secondaryModelFollowMain`, `secondaryModelFollowRowHint`, `secondaryModelAllProviderModels`, `secondaryModelAllProviderModelsHint`, `secondaryModelSelectAtLeastOne`, `secondaryModelSelectedCount`, `secondaryModelProviderEmpty`, `secondaryModelEmptyProviderSummary`, `secondaryModelEmptyProvidersSummary`, `secondaryModelHintEmptyProvider`, `secondaryModelHintSelectAtLeastOne`, `secondaryModelHintFollowOnly`, `secondaryModelHintMulti`, `secondaryModelHintFixedSingle`, `secondaryModelNoThinking`, `secondaryModelUnavailable`, `secondaryModelEditDescription`, `secondaryModelRemove`, `secondaryModelReleaseProviderTitle`, `secondaryModelReleaseProviderMessage`, `secondaryModelAddDescription`, `secondaryModelDescriptionPlaceholder`, `secondaryModelSave`, `secondaryModelRuleLabel`, `secondaryModelRuleHint`, `secondaryModelRuleAdd`, `secondaryModelRuleEdit`, `secondaryModelRulePlaceholder`, `secondaryModelRuleExpand`, `secondaryModelRuleCollapse`, `prPreviewPillOutdated`, `prPreviewPillUpdateReady`, `prPreviewPillUpdating`, `prPreviewTooltipOutdated`, `prPreviewTooltipUpdateReady`, `prPreviewMenuOutdated`, `prPreviewMenuUpdateReady`, `prPreviewUpdateNowBtn`, `prPreviewModalUpdateBtn`, `debugModeLockedByUrl`, `debugContext`, `debugContextHint`, `edgeGuard.save`, `edgeGuard.entries.runtimeTitle`, `edgeGuard.entries.runtimeDesc`, `edgeGuard.entries.guardTitle`, `edgeGuard.entries.guardDesc`, `edgeGuard.entries.returnShapingTitle`, `edgeGuard.entries.returnShapingDesc`, `edgeGuard.entries.copilotTitle`, `edgeGuard.entries.copilotDesc`, `edgeGuard.runtime.enabled`, `edgeGuard.runtime.enabledHint`, `edgeGuard.runtime.mode`, `edgeGuard.runtime.modeHint`, `edgeGuard.runtime.modeAuto`, `edgeGuard.runtime.modeNative`, `edgeGuard.runtime.modeOff`, `edgeGuard.runtime.quant`, `edgeGuard.runtime.quantHint`, `edgeGuard.runtime.idleUnload`, `edgeGuard.runtime.interferenceThreshold`, `edgeGuard.runtime.liveStatus`, `edgeGuard.runtime.statusActive`, `edgeGuard.runtime.statusGpuLoaded`, `edgeGuard.runtime.statusNpuOnly`, `edgeGuard.runtime.statusIdle`, `edgeGuard.modules.guardian`, `edgeGuard.modules.goalJudge`, `edgeGuard.modules.visionDigest`, `edgeGuard.modules.toolSelect`, `edgeGuard.modules.knowledgeLearner`, `edgeGuard.modules.contextProjector`, `edgeGuard.guard.enabled`, `edgeGuard.guard.enabledHint`, `edgeGuard.guard.mode`, `edgeGuard.guard.modeHint`, `edgeGuard.guard.edgeGuardMode`, `edgeGuard.guard.edgeGuardModeHint`, `edgeGuard.guard.hostVerify`, `edgeGuard.guard.proactive`, `edgeGuard.guard.rehydrate`, `edgeGuard.guard.refinerEnabled`, `edgeGuard.guard.refinerEnabledHint`, `edgeGuard.guard.localRefiner`, `edgeGuard.guard.localRefinerHint`, `edgeGuard.guard.refinerModel`, `edgeGuard.returnShaping.factCardDistill`, `edgeGuard.returnShaping.factCardDistillHint`, `edgeGuard.returnShaping.colFamily`, `edgeGuard.returnShaping.colPrefill`, `edgeGuard.returnShaping.colChannel`, `edgeGuard.returnShaping.colFold`, `edgeGuard.returnShaping.colCache`, `edgeGuard.copilot.promptOptimizer`, `edgeGuard.copilot.promptOptimizerHint`, `edgeGuard.copilot.promptPrediction`, `edgeGuard.copilot.promptPredictionHint`, `edgeGuard.copilot.autoReview`, `edgeGuard.copilot.autoReviewHint`, `edgeGuard.copilot.autoReviewReviewer`, `edgeGuard.copilot.associativeMemory`, `edgeGuard.copilot.associativeMemoryHint`, `edgeGuard.copilot.autoSessionTitle`, `edgeGuard.copilot.optimizerEffort`, `edgeGuard.copilot.optimizerTimeout`, `edgeGuard.copilot.draftReviewTimeout`, `edgeGuard.copilot.followMain`
- 多出：`lab.waitFor`, `lab.waitForHint`, `planUsage.durationDay`, `planUsage.durationHour`, `planUsage.durationMinute`, `planUsage.durationSecond`, `secondaryModelHint`, `secondaryModelClearPoolTitle`, `secondaryModelClearPoolMessage`, `secondaryModelClearPoolConfirm`
#### `zh/shortcuts`（`tree` 缺 2 / `tree` 多出 0）
- 缺：`actions.toggleDebugContext.label`, `actions.toggleDebugContext.desc`
#### `zh/sidebar`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`untitledSession`
#### `zh/status`（`tree` 缺 0 / `tree` 多出 3）
- 多出：`timeUnitHour`, `timeUnitMinute`, `timeUnitSecond`
#### `zh/warnings`（`tree` 缺 1 / `tree` 多出 0）
- 缺：`promptTooLargeMessage`

### 6.5 缺失词条完整键名明细（`en` / `zh` 全量）

#### `en`（`locale_entries` 缺 285；仅 `i18n.rs` 内联 121；**全仓真缺 164**）
- **`en/approval`**（缺 60：真缺 **60** / 仅内联 0）：
  - 真缺：`field.reason`, `field.intent`, `title.powershell`, `title.goal`, `shellTitle.deleteRecursive`, `shellTitle.deleteRecursiveTarget`, `shellTitle.delete`, `shellTitle.deleteTarget`, `shellTitle.move`, `shellTitle.moveTarget`, `shellTitle.copy`, `shellTitle.copyTarget`, `shellTitle.writeFile`, `shellTitle.writeFileTarget`, `shellTitle.changePermissions`, `shellTitle.changePermissionsTarget`, `shellTitle.changeOwner`, `shellTitle.changeOwnerTarget`, `shellTitle.installPackages`, `shellTitle.installPackagesTarget`, `shellTitle.downloadAndExecute`, `shellTitle.downloadAndExecuteTarget`, `shellTitle.download`, `shellTitle.downloadTarget`, `shellTitle.gitDestructive`, `shellTitle.gitDestructiveTarget`, `shellTitle.gitPushForce`, `shellTitle.gitPushForceTarget`, `shellTitle.gitPush`, `shellTitle.gitPushTarget`, `shellTitle.gitCommit`, `shellTitle.systemPower`, `shellTitle.systemPowerTarget`, `shellTitle.diskWrite`, `shellTitle.diskWriteTarget`, `shellTitle.forkBomb`, `shellTitle.privilegeEscalate`, `shellTitle.runTests`, `shellTitle.build`, `shellTitle.runScript`, `shellTitle.runScriptTarget`, `shellTitle.dynamic`, `shellTitle.unanalyzable`, `shellTitle.runCommandNamed`, `shellTitle.privileged`, `shellTitle.withCount`, `shellReason.dangerous`, `shellReason.dangerousDetail`, `shellReason.unanalyzable`, `shellReason.sensitiveFile`, `shellReason.sensitiveFileDetail`, `shellReason.gitControl`, `shellReason.gitControlDetail`, `shellReason.guardian`, `shellReason.guardianDetail`, `shellReason.userRule`, `reviewFailed`, `invocationTarget.skill`, `invocationTarget.agent`, `goalDoneWhen`
- **`en/browserReference`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`pickHint`
- **`en/commands`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`compactQueue.busy`
- **`en/composer`**（缺 10：真缺 **2** / 仅内联 8）：
  - 真缺：`promptPredictionChipLabel`, `disabledCommand`
  - 仅 `i18n.rs` 内联：`linkEditTitle`, `linkTextLabel`, `linkUrlLabel`, `linkEditTextField`, `linkEditUrlField`, `linkEditInvalidUrl`, `linkEditSave`, `linkRemove`
- **`en/devices`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`renameFailed`
- **`en/filePreview`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`csvTruncatedNotice`
- **`en/inspector`**（缺 8：真缺 **8** / 仅内联 0）：
  - 真缺：`usedAmount`, `usedShare`, `totalAmount`, `freeSpace`, `freeSpaceHint`, `autoCompactBuffer`, `autoCompactBufferHint`, `cancelQueuedCompact`
- **`en/mediaPreview`**（缺 2：真缺 **0** / 仅内联 2）：
  - 仅 `i18n.rs` 内联：`mute`, `unmute`
- **`en/mobile`**（缺 35：真缺 **35** / 仅内联 0）：
  - 真缺：`tabSessions`, `tabProjects`, `tabDevices`, `searchSessions`, `searchProjects`, `noMatchingSessions`, `noSessionsInProject`, `allProjects`, `chatCountLabel`, `deviceCountLabel`, `currentDeviceGroup`, `myDevicesGroup`, `currentDeviceTag`, `viewingCurrentDevice`, `viewQrLink`, `switchDevice`, `switchToThisDevice`, `deviceDetailTitle`, `systemPlatformLabel`, `clientVersionLabel`, `lastConnectedLabel`, `remoteAccessGroup`, `scanQrTitle`, `scanQrHint`, `deviceManageGroup`, `addProjectSubtitle`, `projectTotalCount`, `runningLabel`, `approvalLabel`, `planLabel`, `notifyLabel`, `usageLabel`, `newChatTitle`, `openDevicesPage`, `buildCommitLabel`
- **`en/providers`**（缺 14：真缺 **0** / 仅内联 14）：
  - 仅 `i18n.rs` 内联：`registry.badge`, `registry.managedBy`, `registry.lockedHint`, `registry.keyShared`, `registry.showHidden`, `registry.restore`, `registry.restored`, `registry.deleteConfirm`, `registry.deleteLastConfirm`, `registry.remove`, `registry.removeConfirm`, `registry.removeConfirmYes`, `registry.removed`, `registry.keySaved`
- **`en/settings`**（缺 148：真缺 **51** / 仅内联 97）：
  - 真缺：`tabs.edgeGuard`, `lab.autoReview`, `lab.autoReviewHint`, `lab.autoReviewFallbackNoticeTitle`, `lab.autoReviewFallbackNoticeMessage`, `lab.autoReviewFallbackNoticeConfirm`, `plugins.membership`, `plugins.membershipTooltip`, `quotaReset.title`, `quotaReset.availableCount`, `quotaReset.historyLink`, `quotaReset.historyTitle`, `quotaReset.emptyAvailable`, `quotaReset.emptyHistory`, `quotaReset.historyFooter`, `quotaReset.loadMore`, `quotaReset.loadFailed`, `quotaReset.retry`, `quotaReset.defaultCardName`, `quotaReset.expireAt`, `quotaReset.usedAt`, `quotaReset.expiredAt`, `quotaReset.statusUsed`, `quotaReset.statusExpired`, `quotaReset.useAction`, `quotaReset.planUnsupportedTooltip`, `quotaReset.confirmTitle`, `quotaReset.ruleMonthly`, `quotaReset.ruleMonthlyFallback`, `quotaReset.ruleWindows`, `quotaReset.ruleSchedule`, `quotaReset.noQuotaUsedMessage`, `quotaReset.gotIt`, `quotaReset.toastSuccess`, `quotaReset.toastQuotaRefreshed`, `quotaReset.toastFailed`, `quotaReset.toastUnavailable`, `defaultThinking`, `defaultThinkingHint`, `prPreviewPillOutdated`, `prPreviewPillUpdateReady`, `prPreviewPillUpdating`, `prPreviewTooltipOutdated`, `prPreviewTooltipUpdateReady`, `prPreviewMenuOutdated`, `prPreviewMenuUpdateReady`, `prPreviewUpdateNowBtn`, `prPreviewModalUpdateBtn`, `debugModeLockedByUrl`, `debugContext`, `debugContextHint`
  - 仅 `i18n.rs` 内联：`secondaryModelCandidates`, `secondaryModelFollowMain`, `secondaryModelFollowRowHint`, `secondaryModelAllProviderModels`, `secondaryModelAllProviderModelsHint`, `secondaryModelSelectAtLeastOne`, `secondaryModelSelectedCount`, `secondaryModelProviderEmpty`, `secondaryModelEmptyProviderSummary`, `secondaryModelEmptyProvidersSummary`, `secondaryModelHintEmptyProvider`, `secondaryModelHintSelectAtLeastOne`, `secondaryModelHintFollowOnly`, `secondaryModelHintMulti`, `secondaryModelHintFixedSingle`, `secondaryModelNoThinking`, `secondaryModelUnavailable`, `secondaryModelEditDescription`, `secondaryModelRemove`, `secondaryModelReleaseProviderTitle`, `secondaryModelReleaseProviderMessage`, `secondaryModelAddDescription`, `secondaryModelDescriptionPlaceholder`, `secondaryModelSave`, `secondaryModelRuleLabel`, `secondaryModelRuleHint`, `secondaryModelRuleAdd`, `secondaryModelRuleEdit`, `secondaryModelRulePlaceholder`, `secondaryModelRuleExpand`, `secondaryModelRuleCollapse`, `edgeGuard.save`, `edgeGuard.entries.runtimeTitle`, `edgeGuard.entries.runtimeDesc`, `edgeGuard.entries.guardTitle`, `edgeGuard.entries.guardDesc`, `edgeGuard.entries.returnShapingTitle`, `edgeGuard.entries.returnShapingDesc`, `edgeGuard.entries.copilotTitle`, `edgeGuard.entries.copilotDesc`, `edgeGuard.runtime.enabled`, `edgeGuard.runtime.enabledHint`, `edgeGuard.runtime.mode`, `edgeGuard.runtime.modeHint`, `edgeGuard.runtime.modeAuto`, `edgeGuard.runtime.modeNative`, `edgeGuard.runtime.modeOff`, `edgeGuard.runtime.quant`, `edgeGuard.runtime.quantHint`, `edgeGuard.runtime.idleUnload`, `edgeGuard.runtime.interferenceThreshold`, `edgeGuard.runtime.liveStatus`, `edgeGuard.runtime.statusActive`, `edgeGuard.runtime.statusGpuLoaded`, `edgeGuard.runtime.statusNpuOnly`, `edgeGuard.runtime.statusIdle`, `edgeGuard.modules.guardian`, `edgeGuard.modules.goalJudge`, `edgeGuard.modules.visionDigest`, `edgeGuard.modules.toolSelect`, `edgeGuard.modules.knowledgeLearner`, `edgeGuard.modules.contextProjector`, `edgeGuard.guard.enabled`, `edgeGuard.guard.enabledHint`, `edgeGuard.guard.mode`, `edgeGuard.guard.modeHint`, `edgeGuard.guard.edgeGuardMode`, `edgeGuard.guard.edgeGuardModeHint`, `edgeGuard.guard.hostVerify`, `edgeGuard.guard.proactive`, `edgeGuard.guard.rehydrate`, `edgeGuard.guard.refinerEnabled`, `edgeGuard.guard.refinerEnabledHint`, `edgeGuard.guard.localRefiner`, `edgeGuard.guard.localRefinerHint`, `edgeGuard.guard.refinerModel`, `edgeGuard.returnShaping.factCardDistill`, `edgeGuard.returnShaping.factCardDistillHint`, `edgeGuard.returnShaping.colFamily`, `edgeGuard.returnShaping.colPrefill`, `edgeGuard.returnShaping.colChannel`, `edgeGuard.returnShaping.colFold`, `edgeGuard.returnShaping.colCache`, `edgeGuard.copilot.promptOptimizer`, `edgeGuard.copilot.promptOptimizerHint`, `edgeGuard.copilot.promptPrediction`, `edgeGuard.copilot.promptPredictionHint`, `edgeGuard.copilot.autoReview`, `edgeGuard.copilot.autoReviewHint`, `edgeGuard.copilot.autoReviewReviewer`, `edgeGuard.copilot.associativeMemory`, `edgeGuard.copilot.associativeMemoryHint`, `edgeGuard.copilot.autoSessionTitle`, `edgeGuard.copilot.optimizerEffort`, `edgeGuard.copilot.optimizerTimeout`, `edgeGuard.copilot.draftReviewTimeout`, `edgeGuard.copilot.followMain`
- **`en/shortcuts`**（缺 2：真缺 **2** / 仅内联 0）：
  - 真缺：`actions.toggleDebugContext.label`, `actions.toggleDebugContext.desc`
- **`en/sidebar`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`untitledSession`
- **`en/warnings`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`promptTooLargeMessage`

#### `zh`（`locale_entries` 缺 285；仅 `i18n.rs` 内联 121；**全仓真缺 164**）
- **`zh/approval`**（缺 60：真缺 **60** / 仅内联 0）：
  - 真缺：`field.reason`, `field.intent`, `title.powershell`, `title.goal`, `shellTitle.deleteRecursive`, `shellTitle.deleteRecursiveTarget`, `shellTitle.delete`, `shellTitle.deleteTarget`, `shellTitle.move`, `shellTitle.moveTarget`, `shellTitle.copy`, `shellTitle.copyTarget`, `shellTitle.writeFile`, `shellTitle.writeFileTarget`, `shellTitle.changePermissions`, `shellTitle.changePermissionsTarget`, `shellTitle.changeOwner`, `shellTitle.changeOwnerTarget`, `shellTitle.installPackages`, `shellTitle.installPackagesTarget`, `shellTitle.downloadAndExecute`, `shellTitle.downloadAndExecuteTarget`, `shellTitle.download`, `shellTitle.downloadTarget`, `shellTitle.gitDestructive`, `shellTitle.gitDestructiveTarget`, `shellTitle.gitPushForce`, `shellTitle.gitPushForceTarget`, `shellTitle.gitPush`, `shellTitle.gitPushTarget`, `shellTitle.gitCommit`, `shellTitle.systemPower`, `shellTitle.systemPowerTarget`, `shellTitle.diskWrite`, `shellTitle.diskWriteTarget`, `shellTitle.forkBomb`, `shellTitle.privilegeEscalate`, `shellTitle.runTests`, `shellTitle.build`, `shellTitle.runScript`, `shellTitle.runScriptTarget`, `shellTitle.dynamic`, `shellTitle.unanalyzable`, `shellTitle.runCommandNamed`, `shellTitle.privileged`, `shellTitle.withCount`, `shellReason.dangerous`, `shellReason.dangerousDetail`, `shellReason.unanalyzable`, `shellReason.sensitiveFile`, `shellReason.sensitiveFileDetail`, `shellReason.gitControl`, `shellReason.gitControlDetail`, `shellReason.guardian`, `shellReason.guardianDetail`, `shellReason.userRule`, `reviewFailed`, `invocationTarget.skill`, `invocationTarget.agent`, `goalDoneWhen`
- **`zh/browserReference`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`pickHint`
- **`zh/commands`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`compactQueue.busy`
- **`zh/composer`**（缺 10：真缺 **2** / 仅内联 8）：
  - 真缺：`promptPredictionChipLabel`, `disabledCommand`
  - 仅 `i18n.rs` 内联：`linkEditTitle`, `linkTextLabel`, `linkUrlLabel`, `linkEditTextField`, `linkEditUrlField`, `linkEditInvalidUrl`, `linkEditSave`, `linkRemove`
- **`zh/devices`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`renameFailed`
- **`zh/filePreview`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`csvTruncatedNotice`
- **`zh/inspector`**（缺 8：真缺 **8** / 仅内联 0）：
  - 真缺：`usedAmount`, `usedShare`, `totalAmount`, `freeSpace`, `freeSpaceHint`, `autoCompactBuffer`, `autoCompactBufferHint`, `cancelQueuedCompact`
- **`zh/mediaPreview`**（缺 2：真缺 **0** / 仅内联 2）：
  - 仅 `i18n.rs` 内联：`mute`, `unmute`
- **`zh/mobile`**（缺 35：真缺 **35** / 仅内联 0）：
  - 真缺：`tabSessions`, `tabProjects`, `tabDevices`, `searchSessions`, `searchProjects`, `noMatchingSessions`, `noSessionsInProject`, `allProjects`, `chatCountLabel`, `deviceCountLabel`, `currentDeviceGroup`, `myDevicesGroup`, `currentDeviceTag`, `viewingCurrentDevice`, `viewQrLink`, `switchDevice`, `switchToThisDevice`, `deviceDetailTitle`, `systemPlatformLabel`, `clientVersionLabel`, `lastConnectedLabel`, `remoteAccessGroup`, `scanQrTitle`, `scanQrHint`, `deviceManageGroup`, `addProjectSubtitle`, `projectTotalCount`, `runningLabel`, `approvalLabel`, `planLabel`, `notifyLabel`, `usageLabel`, `newChatTitle`, `openDevicesPage`, `buildCommitLabel`
- **`zh/providers`**（缺 14：真缺 **0** / 仅内联 14）：
  - 仅 `i18n.rs` 内联：`registry.badge`, `registry.managedBy`, `registry.lockedHint`, `registry.keyShared`, `registry.showHidden`, `registry.restore`, `registry.restored`, `registry.deleteConfirm`, `registry.deleteLastConfirm`, `registry.remove`, `registry.removeConfirm`, `registry.removeConfirmYes`, `registry.removed`, `registry.keySaved`
- **`zh/settings`**（缺 148：真缺 **51** / 仅内联 97）：
  - 真缺：`tabs.edgeGuard`, `lab.autoReview`, `lab.autoReviewHint`, `lab.autoReviewFallbackNoticeTitle`, `lab.autoReviewFallbackNoticeMessage`, `lab.autoReviewFallbackNoticeConfirm`, `plugins.membership`, `plugins.membershipTooltip`, `quotaReset.title`, `quotaReset.availableCount`, `quotaReset.historyLink`, `quotaReset.historyTitle`, `quotaReset.emptyAvailable`, `quotaReset.emptyHistory`, `quotaReset.historyFooter`, `quotaReset.loadMore`, `quotaReset.loadFailed`, `quotaReset.retry`, `quotaReset.defaultCardName`, `quotaReset.expireAt`, `quotaReset.usedAt`, `quotaReset.expiredAt`, `quotaReset.statusUsed`, `quotaReset.statusExpired`, `quotaReset.useAction`, `quotaReset.planUnsupportedTooltip`, `quotaReset.confirmTitle`, `quotaReset.ruleMonthly`, `quotaReset.ruleMonthlyFallback`, `quotaReset.ruleWindows`, `quotaReset.ruleSchedule`, `quotaReset.noQuotaUsedMessage`, `quotaReset.gotIt`, `quotaReset.toastSuccess`, `quotaReset.toastQuotaRefreshed`, `quotaReset.toastFailed`, `quotaReset.toastUnavailable`, `defaultThinking`, `defaultThinkingHint`, `prPreviewPillOutdated`, `prPreviewPillUpdateReady`, `prPreviewPillUpdating`, `prPreviewTooltipOutdated`, `prPreviewTooltipUpdateReady`, `prPreviewMenuOutdated`, `prPreviewMenuUpdateReady`, `prPreviewUpdateNowBtn`, `prPreviewModalUpdateBtn`, `debugModeLockedByUrl`, `debugContext`, `debugContextHint`
  - 仅 `i18n.rs` 内联：`secondaryModelCandidates`, `secondaryModelFollowMain`, `secondaryModelFollowRowHint`, `secondaryModelAllProviderModels`, `secondaryModelAllProviderModelsHint`, `secondaryModelSelectAtLeastOne`, `secondaryModelSelectedCount`, `secondaryModelProviderEmpty`, `secondaryModelEmptyProviderSummary`, `secondaryModelEmptyProvidersSummary`, `secondaryModelHintEmptyProvider`, `secondaryModelHintSelectAtLeastOne`, `secondaryModelHintFollowOnly`, `secondaryModelHintMulti`, `secondaryModelHintFixedSingle`, `secondaryModelNoThinking`, `secondaryModelUnavailable`, `secondaryModelEditDescription`, `secondaryModelRemove`, `secondaryModelReleaseProviderTitle`, `secondaryModelReleaseProviderMessage`, `secondaryModelAddDescription`, `secondaryModelDescriptionPlaceholder`, `secondaryModelSave`, `secondaryModelRuleLabel`, `secondaryModelRuleHint`, `secondaryModelRuleAdd`, `secondaryModelRuleEdit`, `secondaryModelRulePlaceholder`, `secondaryModelRuleExpand`, `secondaryModelRuleCollapse`, `edgeGuard.save`, `edgeGuard.entries.runtimeTitle`, `edgeGuard.entries.runtimeDesc`, `edgeGuard.entries.guardTitle`, `edgeGuard.entries.guardDesc`, `edgeGuard.entries.returnShapingTitle`, `edgeGuard.entries.returnShapingDesc`, `edgeGuard.entries.copilotTitle`, `edgeGuard.entries.copilotDesc`, `edgeGuard.runtime.enabled`, `edgeGuard.runtime.enabledHint`, `edgeGuard.runtime.mode`, `edgeGuard.runtime.modeHint`, `edgeGuard.runtime.modeAuto`, `edgeGuard.runtime.modeNative`, `edgeGuard.runtime.modeOff`, `edgeGuard.runtime.quant`, `edgeGuard.runtime.quantHint`, `edgeGuard.runtime.idleUnload`, `edgeGuard.runtime.interferenceThreshold`, `edgeGuard.runtime.liveStatus`, `edgeGuard.runtime.statusActive`, `edgeGuard.runtime.statusGpuLoaded`, `edgeGuard.runtime.statusNpuOnly`, `edgeGuard.runtime.statusIdle`, `edgeGuard.modules.guardian`, `edgeGuard.modules.goalJudge`, `edgeGuard.modules.visionDigest`, `edgeGuard.modules.toolSelect`, `edgeGuard.modules.knowledgeLearner`, `edgeGuard.modules.contextProjector`, `edgeGuard.guard.enabled`, `edgeGuard.guard.enabledHint`, `edgeGuard.guard.mode`, `edgeGuard.guard.modeHint`, `edgeGuard.guard.edgeGuardMode`, `edgeGuard.guard.edgeGuardModeHint`, `edgeGuard.guard.hostVerify`, `edgeGuard.guard.proactive`, `edgeGuard.guard.rehydrate`, `edgeGuard.guard.refinerEnabled`, `edgeGuard.guard.refinerEnabledHint`, `edgeGuard.guard.localRefiner`, `edgeGuard.guard.localRefinerHint`, `edgeGuard.guard.refinerModel`, `edgeGuard.returnShaping.factCardDistill`, `edgeGuard.returnShaping.factCardDistillHint`, `edgeGuard.returnShaping.colFamily`, `edgeGuard.returnShaping.colPrefill`, `edgeGuard.returnShaping.colChannel`, `edgeGuard.returnShaping.colFold`, `edgeGuard.returnShaping.colCache`, `edgeGuard.copilot.promptOptimizer`, `edgeGuard.copilot.promptOptimizerHint`, `edgeGuard.copilot.promptPrediction`, `edgeGuard.copilot.promptPredictionHint`, `edgeGuard.copilot.autoReview`, `edgeGuard.copilot.autoReviewHint`, `edgeGuard.copilot.autoReviewReviewer`, `edgeGuard.copilot.associativeMemory`, `edgeGuard.copilot.associativeMemoryHint`, `edgeGuard.copilot.autoSessionTitle`, `edgeGuard.copilot.optimizerEffort`, `edgeGuard.copilot.optimizerTimeout`, `edgeGuard.copilot.draftReviewTimeout`, `edgeGuard.copilot.followMain`
- **`zh/shortcuts`**（缺 2：真缺 **2** / 仅内联 0）：
  - 真缺：`actions.toggleDebugContext.label`, `actions.toggleDebugContext.desc`
- **`zh/sidebar`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`untitledSession`
- **`zh/warnings`**（缺 1：真缺 **1** / 仅内联 0）：
  - 真缺：`promptTooLargeMessage`

---

## 七、建议推进顺序（Hardest First）

1. **先修高危缺陷与当前失败**：修复 **6 条 i18n 占位符 bug**、**55 条文案值差异**、**`SingleModelEffortPicker.rs` L838/L889 2 处测试失败**、**`pr-preview.rs` `private_interfaces`** 与 **5 处 `unused_must_use` 闭包丢弃警告**；同步补齐 `en`/`zh` 全部 **230 × 2 条**真缺词条、回填 55 × 2 条内联兜底、同步 `locale_tree()`（36 文件）并清理 56 条冗余旧词条。
2. **核查并补齐高风险 `TS_LINES` 漂移与全仓无匹配导出符号**：优先处理 `api/types.ts`（+502L）、`composerSubmit.ts`（+181L）、`daemon/mappers.ts`（+181L）、`LinkCard.vue`（+165L）、`DebugMenu.vue`（+129L）、`daemon/wire.ts`（+112L）、`PastedTextDialog.vue`（+97L）、`SelectToolsTool.vue`（+88L）、`Button.vue`（+75L）以及 4.3 节「全仓无匹配」前排模块（`composerAttachments.ts`、`tray.ts`、`attachment/inventory.ts`、`updater.ts`、`nativeOpenIn.ts`、`wireCodec.ts`、`system-metrics.ts`、`terminal/processes.ts` 等）。
3. **补齐 3 个真缺文件与必需静态资源/原生工具**：`shared/feedback-proxy.ts`、`main/diagnostics/telemetry.ts`（确认 `boot.js` 是否适用），并盘点 185 个资源与 `apps/desktop/{native,build}/` 中 GPUI 发行必需项。
4. **核心 UI 的 GPUI 视觉树替换与实机验收**：优先从 **197** 个 `app-components` 与 **54** 个 `renderer` 纯逻辑 `.vue` 中推进高频界面接入，启动 `kimi-desktop` 完成截图与交互验收。
5. **逐文件 100% 担保签收**：完成后再逐项更新 `ALIGNMENT.md` 状态为 `（已经完全对齐 置信度100% 担保ai <AI名称>）`。