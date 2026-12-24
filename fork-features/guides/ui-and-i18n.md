# 多语言、CLI/TUI/KAP 与桌面独有面（`ui-and-i18n`）

本手册记录本 fork 在用户交互面、国际化、HTTP 路由、共享前端包与桌面移植上的独有资产。

## 1. 全端中英双语 i18n 体系（`i18n-bilingual`）

- **覆盖范围**：CLI、TUI、引擎错误码、KAP、桌面/Web UI、VS Code 扩展宿主与 webview、Vis。
- **核心包与目录**：
  - `packages/i18n/`（`@moonshot-ai/kimi-i18n`）
  - `packages/i18n-shared/`（`@moonshot-ai/i18n-shared`）
  - `packages/app-i18n/`（vue-i18n 树）
  - `apps/kimi-code/src/i18n/`、`apps/vscode/src/i18n/`、`apps/vis/web/src/i18n/`
  - KAP 接口：`packages/kap-server/src/routes/locale.ts`
- **五项 CI 门禁**：`check:locale-keys`、`check:locale-placeholders`、`check:t-coverage`、`check:app-i18n`、`check:no-hardcoded-prose`（加上 `tools/review` 的 `text-as-protocol`）。
- **更新检查重点**：上游没有任何 i18n，合并任何新增 UI 文案的 PR 后都要补 `en`/`zh` 双语键并跑上述门禁。

## 2. Fork 独有 TUI Slash 命令（`fork-slash-commands`）

对比 `apps/kimi-code/src/tui/commands/registry.ts` 与 `upstream/main`：

| 命令 | 说明 | 备注 |
| --- | --- | --- |
| `/advisor` | 顾问咨询模式开关与状态 | 独有 |
| `/clipboard` | 剪贴板粘贴链路诊断（原生绑定/格式/图片探测） | 独有 |
| `/cron` | 交互式定时任务面板 | 引擎 cron 上游有，TUI `/cron` 为 fork 独有 |
| `/experiments` | 实验性功能选择器 | 上游已改为 `/lab` |
| `/hello-world` | 7 阶段开发流程模式 | 独有 |
| `/operation` (`/op`) | jj 风格操作日志列表/撤销/重做/恢复 | 受 `operation_log` flag 控制 |
| `/spec` | Spec 契约模式 | 独有 |
| `/superagent` | SuperAgent 常驻编排控制台 | 受 `superagent` flag 控制 |
| `/unrestricted` | 无限制模式覆盖层切换 | 独有 |
| `/workflow` | 多步沙箱工作流命令 | 独有 |

## 3. Fork 独有 CLI 子命令（`fork-cli-commands`）

- `kimi provider`（`apps/kimi-code/src/cli/sub/provider-command.ts`）
- `kimi doctor path|config|tui|guard`（`doctor-command.ts` + `doctor-guard.ts`）
- `kimi shells status|provision|download`（`shells.ts`）
- `kimi snapshot list|restore|agents|prune`（`cli/v2/snapshot.ts`）
- `kimi superagent start|status|stop|host|logs`（`cli/sub/superagent/`）
- `kimi spec-install-check`（`cli/sub/spec-install-check.ts`）

## 4. Fork 独有 KAP REST 路由（`fork-kap-routes`）

`packages/kap-server/src/routes/` 下相对上游 `main` 多出的 11 个路由文件：
- `cron.ts`、`feishu.ts`、`goalQueue.ts`、`locale.ts`、`mcpManagement.ts`、`operations.ts`、`sessionImport.ts`、`sessionRuntime.ts`、`superagent.ts`、`toolCatalog.ts`、`transcript.ts`。
- 配套检查：`bun run check:strict-request-bodies` 保证路由 body schema 使用 `.strict()`。

## 5. 内置工具可配置清单（`tool-catalog-5351`）

- 上游 #5489 回退了 #5351（内置工具设置与模式可用性）；**本 fork 决定保留该能力**，并收敛到 `packages/kap-server/src/routes/toolCatalog.ts` 的 `USER_CONFIGURABLE_BUILTIN_TOOL_NAMES`（27 项）。
- 这样上游后续修改各工具定义文件时不会再反复冲突。

## 6. Transcript 同构渲染数据层包（`transcript-package`）

- `packages/transcript/`（`@moonshot-ai/transcript`，零注释区），提供 L1/L2/L3/L4 同构渲染模型与分页。

## 7. 桌面共享前端包层与保留设置（`desktop-app-shared-packages` / `desktop-default-settings-5644`）

- 上游 `main` 分支未内嵌 `app-*` 共享包；本仓维护 `app-client`、`app-components`、`app-composer`、`app-core`、`app-i18n`、`app-markdown`、`app-ui`、`runtime-shared`。
- 注意两个已登记结构差异：图标注册表保留在 `app-client`（未随上游 #5557 迁至 `app-ui`）；`app-core` 无 `./composables` 子路径。
- 未跟随上游 #5644 删除桌面设置里的默认模型（含思考强度 `defaultThinkingAvailability`）、默认权限模式与默认计划模式，以及守护进程默认值写入对账函数（`noteDaemonDefaultWriteInitiated` 等）。

## 8. Rust 桌面端移植工程（`rust-desktop-port`）

- `rust/desktop/` 与对齐账本 `rust/ALIGNMENT.md` 为独立实验目录，与上游主线无文件冲突。

## 9. 桌面端独立 Bun Sidecar 后端与内置浏览器代理（`desktop-bun-sidecar-backend`）

- **定位**：浏览器模块（`browser-feature.ts`、`browser-agent-service.ts`、`host-client.ts` 等）已对齐上游 `apps/desktop/src/main/browser/` 路径；fork 保留独立 Bun sidecar 进程 `apps/desktop/src/backend/` 来运行 KAP 后端，并由 `desktopBackend.ts` 加载这些浏览器模块。

## 10. Fork 独有 TUI 对话框与活动 HUD（`tui-fork-dialogs-and-hud`）

- `apps/kimi-code/src/tui/components/dialogs/` 下的独有弹窗：`background-tasks-mini.ts`、`coding-plan-config.ts`、`completion-guard-settings.ts`、`locale-selector.ts`、`prompt-optimize-panel.ts`、`prompt-optimizer-settings.ts`、`superagent-panel.ts`、`tool-result-markdown-preference-selector.ts`（以及 `msys2-prompt.ts`、`superagent-attention-dialog.ts`、`cron-panel.ts`、`hello-world-start-permission-prompt.ts`、`provider-form-dialog.ts`）。
