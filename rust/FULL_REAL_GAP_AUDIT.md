# Rust 桌面端真实缺口全量审计（基于 `workbench.html` + 活体 GPUI 代码 + 实测截图）

> 审计时间：2026-12-30  
> 审计原则：**零掩饰、零静态凑数**。仅以「用户在活的 `kimi-desktop.exe` 窗口中实际看得到、点得到、能生效」为唯一标准，对照 [workbench.html](file:///d:/kimi/kimi-code/.screenshots/gui-audit-1229/workbench.html)（8,188 行、149 个静态 `data-act` 动作、40 个 `open`/`show` 函数、6 个右侧栏视图）与真实启动截图 [light_loaded.png](file:///d:/kimi/kimi-code/rust/.tmp/light_loaded.png)、[light_main_v2.png](file:///d:/kimi/kimi-code/rust/.tmp/light_main_v2.png)、[dark_main_v2.png](file:///d:/kimi/kimi-code/rust/.tmp/dark_main_v2.png)、[light_settings_v2.png](file:///d:/kimi/kimi-code/rust/.tmp/light_settings_v2.png)、[dark_context_v2.png](file:///d:/kimi/kimi-code/rust/.tmp/dark_context_v2.png)。

---

## 本次补全的验收清单（优先于下方历史记录）

下方原审计中的 `3507/3507`、静态调用率和旧截图均为历史证据。本次以当前生产入口、请求归属、真实操作结果和重新执行的检查为准；静态模块数量不计成功能验收。

| 责任边界 | 本次生产实现 / 原始问题 | 当前验收状态 |
|---|---|---|
| 会话、agent 与面板异步归属 | 请求携带 session/agent/快照代次，待审批和队列按来源缓存；远端控制 WS 独立于会话 WS | 已实现，待当前树回归 |
| 创建、分叉与用户导航竞争 | 迟到 Created 会抢回较新的选择；需同步约束 UI、dispatcher current 和 WS | 正在补齐导航代次与回归 |
| 审批失败结算 | 提交失败需恢复对应 interaction 的 busy，保留反馈并允许 main/worker 视图重试；SetModes 需绑定会话 | 正在补齐关联结算与回归 |
| 原生进程生命周期 | 开发 / 打包启动解析、取消在途 HTTP、engine.stop、读线程回收、子进程退出期限；KAP 共享 native runtime 租约及幂等关闭 | Rust 首轮完整回归定位到一处 Windows 路径断言，已修正待复验；KAP 启动 / 关闭及列表定向 81 passed / 1 skip / 0 failed |
| 单实例与第二实例接管 | 真实跨进程锁、同 home/channel 隔离、用户身份校验 IPC、有界启动队列、焦点 / 工作区 / 深链 | 实现已汇合并审读，待真实子进程回归 |
| PR 预览深链与宿主准入 | 原深链仅赋值 pending，默认 bridge 固定 Unavailable / Noop；需接真实弹窗、服务状态及 Canary / 产物 ABI 检查 | 正在补齐入口及错误反馈；GPUI 与 Electron 预览产物的实际兼容性单独验收 |
| 远程附件 | 上传、提交、预览绑定 host/session/workspace/channel/代次，拒绝迟到与错误归属结果 | 已实现，待当前树回归 |
| 服务端与本地消息队列 | 真正 move/abort/steer、完整撤回快照与位置恢复、独立编辑器、保留附件/skills/client_metadata、迟到快照隔离 | 正在汇合失败恢复回归 |
| 长对话滚动与选区 | GPUI ListState 惰性变高列表、稳定 key / 像素锚点、文本布局命中、跨块选区 / 表格 / 引用评论 | 已实现，待当前树回归与原生拖选 / 滚动实测 |
| 检查器 Trace | 一份列表与角色 / 搜索 / 分页 / 详情导航状态；加载后续页参与搜索，Raw / Structured / Copy 同源 | 已实现，待当前树回归与界面实测 |
| 文件预览 | 全量可见文本搜索、Unicode 字节范围、高亮及循环跳转、行号定位、横向可见性、图片适应 | 已实现，待当前树回归与 2500 行文件实测 |
| 模型与辅助模型 | 主菜单搜索 / 最近项 / metadata / effort；辅助模型真实多选、供应商、未知模型与配置差分 patch | 已实现，待当前树回归与界面实测 |
| 侧栏与根交互 | 置顶 / 普通行共享选择范围、空工作区、明确批量目标及确认；关闭标签和菜单事件隔离 | 已实现，待当前树回归与界面实测 |
| 会话管理 | 服务端 page/page_size/workspace/status/date、全集游标、跨页状态、确认快照与真实逐项失败回执 | `cargo test … -- session_admin --test-threads=1`：12 passed / 0 failed；其余共享过滤 helper 随完整 crate 验收 |
| 浏览器交互 | 可达工具栏、视口拖拽、上下文目标校验、历史与权限；原生下载控制和 findNext 仍有真实缺口 | 正在补齐原生下载事件 / 操作与查找语义 |
| 账号用量与更新 | 真正 /oauth/usage 的额度卡、loading/error/retry 与工作区代次；高级设置真实更新检查 / 开关 / 状态 | 已实现，待当前树回归与界面实测 |
| 双语文案 | 日期范围校验与文件跳行已接入 en/zh 树及 Rust locale；新增精确文案断言 | 前序结果：21 passed / 0 failed；当前树随最终验收 |
| 全局与逐轮反馈 | 原生表单、连接 / 宿主 / 窗口绑定登录、账号联系人持久化、可取消请求、后台媒体 / 会话 / 诊断上传、回执与重试 | 表单与真实上传链已补入；逐轮异步消息归属正在共享协议层收口，待最终验收 |
| 反馈媒体预览 | 图片放大、隔离原生 WebView 视频播放、媒体 Range / HEAD、有界读取与读取中禁止提交 | 生产源码已接；播放与资源释放待实机验收 |
| 运行环境编辑 | 严格 JSON wrapper、实际 applied state、活动会话 / 远端控制查询、重启确认、取消后保留草稿 | 原生编辑及确认链已接；主进程启动应用路径继续统一，待最终验收 |
| 额度重置与侧聊焦点 | 额度列表 / 历史 / 真正确认弹窗按窗口隔离；侧聊就绪后下一帧聚焦、用户动作撤销 | 生产源码已接；等待统一验收 |

### 当前源码收口状态

- 用户指定的当前阶段为先补全部模块和生产调用链，再完成源码对齐，最后统一测试与对比。下方通过数字、旧截图和旧定向结果仅保留作历史追溯。
- 最近一次生产源码 `cargo check --manifest-path rust/Cargo.toml -p kimi-desktop --locked --offline -j 4` 为 **exit 101 / 37 errors**：主进程重复定义和字符串类型、共享包模块命名 / 导出、设置宿主 API 与组件库类型尚在各自责任范围收口。当前树尚未通过编译。
- 本地 HTML 真实桥、Linux 下载暂停 / 恢复能力边界、共享客户端异步归属、设置宿主及组件库的剩余实现仍需完成；不能以孤立 helper、空 Host 或固定 unavailable 计为已补齐。

### 历史运行证据（不能作为本轮源码验收）

- KAP 完整包 `bun run test`：**2002 passed / 37 skipped / 0 failed**，99 个文件、10860 次断言；另有 `typecheck`、定向严格 lint、3160 文件 no-comments 检查通过。修正了撤回锚点计数、会话正常关闭先于服务销毁与磁盘 drain 的顺序；外部 `:wait` 的 92 passed / 1 Windows skip 保留为前序定向证据。
- 最近一次完成的 Rust 完整回归为 **3691 passed / 1 failed**：优化请求取消连接的 Windows 超时仍需最终树复验。其后 `prompt_optimizer_` 定向连续两次 43 passed；不能据此将完整回归记为通过。此后源码持续补全；当前编译状态见上方“当前源码收口状态”，最终完整检查和构建尚未签收。
- 已用隔离 home、本地脚本模型和真实 KimiCU 窗口验证：Bun/KAP 已连接；中文输入；模型菜单真实搜索；首条请求；160 段长回复滚动；中英文跨行拖选及加入输入区；工作区设置长路径及操作行；Trace 搜索命中实际消息及点击详情。
- 实机暴露并继续修复：未登记目录的首次信任、隐藏 WebView 抢焦点、Ctrl+Enter 的 Textarea action 与根快捷键双重提交、文件树仍使用旧预览、浮层被后绘制内容遮挡及灰色渐变带。首次信任已有 8 项定向回归；文件与快捷键新接线待当前构建实机复验。
- 最新原生 WebView2 自测已实际执行下载、暂停与恢复，随后在 **stage 9** 报告 `Pause/resume duplicated the native operation or replaced its record id`；跨进程 Cookie、取消、重试及移动的最终自测仍待恢复 ID 问题修正。非 Windows 下载能力及写入事务退出恢复继续实现。
- 预览平台包的独立审查仍发现真实 Web assets 布局、宿主身份、Unix detached 进程回收、设置重启入口及旧 ABI 回归断言阻断，正在修复；四平台产物不能按已有 staging 或 fixture 测试记为实际激活成功。

以上为进展证据。最终当前树完整回归、原生下载与预览链、文件 2500 行搜索跳转、队列编辑恢复和进程 / 临时资源清理均须继续完成后更新。

---

## 一、历史审计总览

| 类别 | 实测数量 | 说明 |
|---|---:|---|
| 此前静态凑数造成的重复/错位 `*_el` 挂载 | **至少 28 处（跨 7 个核心渲染文件）** | 为了凑 `357/357 *_el` 调用率，将弹窗/菜单/悬停卡/重复容器直接塞进活渲染树 |
| `workbench.html` 核心交互模块在活体 GPUI 中缺失或半残 | **11 大块** | 见第三节；很多仅存在于独立 `.rs` 纯逻辑模块或空 trait 默认方法里 |
| 全仓非 testing/fake 单行空函数/空 trait 默认方法 | **788 处** | 含大量 `Host` trait 默认空实现（部分有真实实现，部分无） |
| 实测启动截图直接暴露的崩溃/视觉 Bug | **11 处** | 首帧 12 个缺失 i18n 键 panic 已修 12/12；标题栏/空状态/侧栏/右栏标签/设置页/更新胶囊/双语加载态等见第四节 |

---

## 二、此前“静态接线”硬塞进活体渲染树的假/重复组件清单

### 1. `DesktopRoot.rs`
- **已移除（待重编验证）**：`CustomTitleBar::custom_title_bar_el`、`ViewToggles::view_toggles_el`、`PanelLauncher::panel_launcher_el`（导致标题栏出现 `sidebar.collapseSidebar file edit view help diff files browser term btw`）
- **已移除（待重编验证）**：`PanelTabBar::panel_tab_bar_el`（导致右栏出现 `[设置][⚙设置×]` 和 `[上下文][ⓘ上下文×]` 双标签）
- **待核查清理**：
  - `L640`: `user_menu_el`（与内联用户菜单叠在一起）
  - `L2086`: `panel_context_menu_el`
  - `L2478`: `debug_menu_el`
  - `L2563–L2604`: `confirm_dialog_host_el`、`confirm_dialog_el`、`browser_overlay_confirm_host_el`、`browser_overlay_host_confirm_el`
  - `L2663`: `app_toasts_el`

### 2. `SidebarRows.rs`
- **已移除（待重编验证）**：`WorkspaceGroup::workspace_group_el`（重复 `项目` 标题）与 `SessionListPanel::session_list_panel_el`（重复 `项目` 标题）
- **严重常驻垃圾块（未清）**：`L270–L324` 在每个工作区项目下**同时永久渲染** 7 个本应按交互弹出的组件：
  - `L270`: `workspace_directory_el`
  - `L278`: `workspace_menu_el`
  - `L286`: `session_info_folder_el`
  - `L294`: `workspace_hover_card_el`
  - `L303`: `session_hover_card_el`
  - `L310`: `session_info_popover_el`
  - `L324`: `session_emoji_picker_el`（`📁 ⚡ 🛠 ✨` 常驻）

### 3. `ChatPane.rs`
- **已移除（待重编验证）**：`WorkspaceHome::workspace_home_el`（导致空状态出现两个 `kimi-code` 且上面那个被裁切）
- **严重重复渲染（未清）**：
  - `L109`: `chat_header_el`（导致空状态 `kimi-code` 下方出现多余分隔线）
  - `L417` + `L425`: `kimi_mascot_el` 与 `kimi_mascot_peek_el` 连续挂载
  - `L872` + `L879`: **同时渲染** `global_loading_el`（英文 `"Opening session..."`）和 `global_loading_with_locale_el`（中文 `"正在打开会话..."`）——直接在 `light_loaded.png` 中复现！
  - `L929–L934`: 无意义的 4 层套娃 `conversation_pane_el(virtual_list_el(transcript_list_el(block_list_el(...))))`
  - `L1492`, `L1673`, `L1690`: `goal_queue_manager_dialog_el`、`shell_command_dialog_el`、`tasks_browser_dialog_el`（待核查是否受开关门控或常驻）

### 4. `ContextPanel.rs`
- **严重常驻弹窗/面板堆叠（未清）**：
  - `L1795`: `usage_dialog_el`
  - `L2155–L2164`: `session_info_context_el`、`session_info_panel_el`、`session_info_tabs_el`
  - `L2200–L2228`: `inspector_json_el`、`context_item_dialog_el`、`context_part_view_el`、`json_tree_el`（把弹窗/详情直接塞进上下文列表流）
  - `L2267`: `cron_dialog_el`
  - `L2287`: `hello_world_status_dialog_el`
  - `L3420`: `spec_status_dialog_el`
  - `L3623`: `cli_session_import_dialog_el`
  - `L3631`: `import_sessions_dialog_el`
  - `L3772`: `global_feedback_dialog_el`
  - `L3799`: `global_feedback_media_el`

### 5. `SettingsDialog.rs`
- **已移除（待重编验证）**：页头右侧裸 `general` Tooltip/Icon、页头副标题裸 `section`、`footer` 下的 `Spinner::spinner_el`（导致 `light_settings_v2.png` 底栏下方外挂裸 `加载中`）
- **待逐项核查是否受真实打开状态门控**：
  - `L1569`: `workspace_edit_dialog_el`
  - `L2051`: `add_workspace_dialog_el`
  - `L3248–L3261`: `filter_select_el`、`multi_select_menu_el`、`session_admin_menu_el`
  - `L3705`: `runtime_environment_dialog_el`
  - `L3839–L3849`: `pr_preview_modal_el`、`server_auth_dialog_el`、`msys2_prompt_dialog_el`
  - `L4372`: `dock_icon_picker_el`
  - `L4684–L4734`: `font_option_preview_el`、`terminal_font_preview_el`、`font_ui_preview_el`、`font_settings_preview_el`、`font_settings_row_el`、`font_settings_page_el`
  - `L5202–L5209`: `secondary_model_picker_el`、`single_model_effort_picker_el`

### 6. `UpdateDialog.rs` + `UpdateIndicator.rs`
- **`light_loaded.png` 直接暴露 Bug**：`UpdateIndicator.rs:112` 把 `icon_name(state)`（字符串 `"download"`）直接当作文本渲染，同时 `UpdateDialog.rs:150` 又叠了 `glyph`（`↓`）、`update_indicator_el` 和 `ProgressBar`，导致顶部胶囊显示成 **`↓ download 更新`**！

### 7. `Composer.rs` / `ConversationTurns.rs` / `FilesPanel.rs`
- `Composer.rs:2925`: `start_permission_dialog_el` 直接挂在输入框内，受 `self.show_perm_menu` 控制（点击权限菜单会与 `perm-menu` 重复弹出）
- `Composer.rs:1429–1437`: 需核查 `fu_dialog_el`、`update_dialog_el`、`fb_popover_el`、`ms_dialog_el`、`ch_dialog_el`、`optimize_dialog_el` 是否为真实交互弹窗或重复堆叠
- `ConversationTurns.rs:1943–1949`: `selection_action_bubble_el`、`table_selection_context_menu_el`（待核查触发门控）
- `FilesPanel.rs:808, 863`: `file_tree_position_menu_el`、`file_context_menu_host_el`（待核查是否常驻）

---

## 三、`workbench.html` 核心功能真实缺口清单（活体 GPUI 缺/未接通）

> 下表对照 `workbench.html` 的 149 个 `data-act` 动作与 6 个右侧栏视图，标明真实状态。

| # | `workbench.html` 模块 / 关键 ID & `data-act` | 活体 GPUI 真实状态 | 证据 / 剩余缺口 |
|---|---|---|---|
| 1 | **侧栏多选批量栏**：`#multi`, `#batch`, `selectAll`, `multi` | **已实现（`task-1115` 3507 通过，未启动）** | `App.rs` 新增 `sidebar_multi` / `sidebar_selected`；`SidebarRows.rs` 新增 `#sidebar-multi-toggle`、逐行复选框、`#sidebar-batch-bar`（全选/取消全选、计数、置顶、归档/恢复、退出） |
| 2 | **输入框提示词优化**：`#optBtn`, `#optCard`, `optimizePrompt`, `optAccept`, `optDiscard`, `optCancel` | **已接通（此前审计误判）** | `Composer.rs:293` `optimize_draft` 发送 `UiCmd::OptimizePrompt`；`PromptOptimizeDialog.rs` `optimize_dialog_el` 已挂载于 `Composer.rs:1437` |
| 3 | **排队消息管理**：`#queueList`, `queueUp`, `queueDown`, `queueEdit`, `queueNow`, `queueRemove`, `queueRestore` | **已实现（`task-1115` 3507 通过，未启动）** | `ConversationTurns.rs` 支持 `展开/收起`、`↑`/`↓` 排序、`转向`、点击编辑、`取消` 与 `queue-restore-btn` 撤销恢复 |
| 4 | **模型菜单搜索与最近使用**：`#modelSearch`, `#modelRecent`, `#modelResults`, `openEffortMenu`, `showModelInfo` | **已实现（`task-1115` 3507 通过，未启动）** | `ModelSelectMenu.rs` + `App.rs` `model_search_in` / `recent_models` 支持按 `id`/`label`/`provider` 实时过滤及顶部最近使用分组（最多 3 项） |
| 5 | **划词引用 / `#peek` 浮层 / 内联追问**：`askSelection`, `#peek`, `#quote`, `#replies`, `quoteToInput`, `closePeek` | **已实现 `#peek` 浮层（待 `task-1160` 验证，未启动）** | `ConversationTurns.rs` 新增 `引用浮层` 按钮；`DesktopRoot.rs` 挂载 `#peek-popover`（引用条、`#peek-replies-scroll` 回复记录、内联追问输入、`插入输入框`、`打开侧聊`、`关闭`）。注：任意字符级拖选气泡受 GPUI 原生文本选择 API 限制 |
| 6 | **右侧栏「动态」总览页**：`views.activity` (`#overview`, `#activity`, `#jobSignal`, `#follow`, `pause`, `follow`, `#workGrid`) | **已实现（`task-1115` 3507 通过，未启动）** | `PanelPage::Activity` 已加入 `appTypes.rs`、`PanelTabs.rs`、`RenderPrepared.rs`、`RenderMainPrep.rs`、`DesktopRoot.rs` 与 `panelAdapters.rs::panel_activity_page`（仓库/分支条、`.job`/`.job.live` 卡片、`jobSignal` 波形、`workGrid` Goal/Plan/Todo、实时事件流 `activity_follow` 开关、上下文进度快捷跳转） |
| 7 | **右侧栏浏览器完整控制**：`wbVpDrag`, `wbPermList`, `wbDownloadNow`, `#wbFindInput`, `openWebMenu`, `openWebHistory`, `openWebPermissions`, `openWebDownloads` | **已补齐（待 `task-1160` 验证，未启动）** | `PanelBrowserTab.rs` 新增 `#browser-vp-drag` 拖拽手柄（基于相对位移 `[360, 1920]`，双击/点徽章重置）与 `#browser-vp-label`，配合原有 `BrowserSiteInfo` 权限菜单、下载按钮、页内查找与历史导航 |
| 8 | **检查器 Trace 浏览器**：`#traceBrowser`, `#traceFilter`, `#traceRoleChips`, `#traceQuery`, `#tracePagePrev/Next`, `#traceDetail`, `Raw/Structured` | **已实现（`task-1115` 3507 通过，未启动）** | `ContextPanel.rs` 已移除常驻假弹窗堆叠，新增角色筛选 chips、实时搜索框 `context_search_in`、分页 `‹`/`›`、`Raw`/`Struct` 切换，点击行打开既有 `context_detail` 完整详情视图 |
| 9 | **文件查看器弹窗**：`#viewer`, `searchFile`, `match`, `target`, `goLine`, `fileWrap`, `fileImageFit`, `fileCopyContent` | **已实现（`task-1115` 3507 通过，未启动）** | `FilePreviewPanel.rs` 已补齐换行切换、复制内容、行数、图片适应/`1:1`、实时搜索 + `N/M` 匹配计数 + `‹`/`›` 跳转 + 高亮、以及 `goLine` 行号跳转与高亮 |
| 10 | **侧栏账号子菜单与用量**：`#accountMenu`, `#accountSubmenu`, `usage`, `theme`, `account` | **已实现（待 `task-1160` 验证，未启动）** | `DesktopRoot.rs` 用户菜单 `user-menu-usage-row` 点击展开独立浮动 `#account-submenu` 二级卡片（账号、套餐徽章、用量摘要及直达设置 `account` 按钮） |
| 11 | **右侧栏标签页 `workbench.html` 视图集**：`activity`, `changes`, `files`, `browser`, `term`, `side` | **已补齐（`task-1115` 3507 通过，未启动）** | `PanelPage::Activity` 已接入，且右栏 `+` 添加菜单全部 Unicode 符号已替换为内嵌 Kimi SVG |

---

## 四、实测截图直接暴露的崩溃与视觉 Bug

| # | Bug | 状态 |
|---|---|---|
| 1 | 首帧 `missing i18n key: composer.permission` panic（另扫出 11 处，共 **12 处真实缺失键**） | **已修复**（`TRUE_MISSING_T_KEYS: 0`，已重编通过启动测试） |
| 2 | `KIMI_DESKTOP_THEME=dark` 被旧 `desktop-prefs.json` 覆盖 | **已修复并截图验证**（[dark_main_v2.png](file:///d:/kimi/kimi-code/rust/.tmp/dark_main_v2.png)） |
| 3 | `KIMI_DESKTOP_FIXTURE_*` 等待后端加载完成才生效 | **已修复并截图验证**（[light_settings_v2.png](file:///d:/kimi/kimi-code/rust/.tmp/light_settings_v2.png)、[dark_context_v2.png](file:///d:/kimi/kimi-code/rust/.tmp/dark_context_v2.png)） |
| 4 | 标题栏多余条 `sidebar.collapseSidebar file edit view help diff files browser term btw` | **已修复并截图验证** |
| 5 | 空状态两个重叠裁剪的 `kimi-code` | **已修复并截图验证** |
| 6 | 侧栏重复 `项目` 标题 | **已修复并截图验证** |
| 7 | 右栏标签页重复 `[设置][⚙设置×]`、`[上下文][ⓘ上下文×]` | **已修复代码（未启动验证）** |
| 8 | 设置页两处裸 `general` + 底栏外挂 `加载中` | **已修复代码（未启动验证）** |
| 9 | 顶部更新胶囊显示 **`↓ download 更新`**（[light_loaded.png](file:///d:/kimi/kimi-code/rust/.tmp/light_loaded.png)） | **已修复代码（`UpdateIndicator.rs` + `UpdateDialog.rs` 改为 SVG，未启动验证）** |
| 10 | 会话打开加载态**同时叠英文中文两行** `Opening session...` / `正在打开会话...`（[light_loaded.png](file:///d:/kimi/kimi-code/rust/.tmp/light_loaded.png)） | **已修复代码（移除重复 `global_loading_el`，未启动验证）** |
| 11 | 空状态 `kimi-code` 下方多余分隔线（`ChatPane.rs:109`）与设置页选中行左侧弧形边框伪影（`SettingsDialog.rs:974`） | **已修复代码（未启动验证）** |

---

## 五、后续执行顺序（Hardest First）

1. **先彻底清掉活渲染树里全部假/重复/常驻弹窗堆叠**（`SidebarRows.rs`、`ChatPane.rs`、`ContextPanel.rs`、`SettingsDialog.rs`、`DesktopRoot.rs`、`UpdateDialog.rs`/`UpdateIndicator.rs`、`Composer.rs:2925`）——让 UI 真实可信。
2. **补齐最核心的 11 大缺失交互功能**（按难度与依赖优先级）：
   1. 右侧栏 **「动态」总览页**（`activity` + 并行任务 + 波形信号 + 事件流 + `workGrid` 目标/计划/待办）
   2. **检查器 Trace 浏览器**（筛选、角色 chips、搜索、分页、详情 Raw/Structured/Copy）
   3. **文件查看器弹窗**（搜索、上下匹配、跳转行号、换行/图片适应/复制）
   4. **划词引用 / `#peek` 浮层 / 内联追问回复**
   5. **输入框提示词优化**（接通真实后端/状态卡片 + 接受/丢弃/取消）
   6. **排队消息完整管理**（上移/下移/编辑/立即发送/移除/恢复）
   7. **模型菜单搜索与最近使用 + 独立力度菜单**
   8. **侧栏多选批量操作栏**（全选、批量归档/恢复/置顶/删除）
   9. **右侧栏浏览器控制栏**（查找条、权限弹层、下载弹层、视口拖拽、历史菜单）
   10. **账号菜单用量面板子菜单**
3. 全部改动落齐后，再统一跑全量单测、重建二进制，并用 DPI 感知脚本逐视图（亮/暗主界面、已加载对话、动态总览、改动、文件与查看器、浏览器、终端、侧聊、检查器 Trace、设置、多选）真实截图逐图目测验收，最后回写本文件与 `ALIGNMENT.md`。
