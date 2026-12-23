# 仓库治理与自研工具链（`repo-infrastructure`）

本手册记录支撑本 fork 长期演进与同步上游的仓库级基础设施。

## 1. 去中心化 Feature 注册与装配（`feature-registry-assembly`）

- `packages/agent-core-v2/src/features/featureRegistry.ts` 提供 `registerFeature()`。
- `featureAssemblyService.ts` 在 `LifecycleScope.App` 启动时遍历 `getFeatureRecipes()` 统一装配单元。
- 注意：任何新 Feature 文件若没有被 `index.ts` 或其他启动路径 import，将永远不会调用 `registerFeature()`，因此探针务必同时检查 `index.ts` 的 import 边。

## 2. 上游对齐台账与漂移分析（`upstream-sync-ledger`）

- `.upstream/ledger.tsv`：上游主线每条开放提交的唯一进度账本（verdict + probe + evidence）。
- `.upstream/release-ledger.tsv`：release 分支独有提交账本。
- `.upstream/PLAYBOOK.md`：pnpm/Node → Bun 翻译手册与已知差异表。
- `.upstream/issues.tsv`：从上游挑选待跟进的 issue 清单。
- `scripts/upstream-ledger.mjs`：刷新/校验/探针/闭环检查 CLI。
- `scripts/upstream-drift.ts`：基于 git patch-id 与 blob 的内容级漂移分析器。

## 3. Zig 静态结构审查工具（`zig-structural-review`）

- `tools/review/`（Zig 0.17），7 秒扫描全仓的 14 项检查：
  `gate-wiring`、`ci-coverage`、`stale-artifacts`、`upstream-drift`、`orphan-exports`、`silent-catch`、`workflow-triggers`、`dangling-refs`、`scripts-wiring`、`text-as-protocol`、`bun-native`、`node-launch`、`bun-gap`、`goal-judge-wiring`。
- 配套 JS 门禁：`tools/review/check-strict-request-bodies.mjs`、`tools/review/check-catalog-versions.mjs`。
- 刻意相对上游删除的文件登记于 `tools/review/upstream-drift-allow.txt`。

## 4. Node → Bun 兼容与性能审计工具集（`bun-migrate-toolkit`）

- `tools/bun-migrate/`：枚举 Node 与 Bun API 表面、签名、常量、错误形态并记录实测性能数据（`PERFORMANCE.md`）。

## 5. 零注释区与反空壳代码门禁（`anti-shell-and-no-comments`）

- `scripts/check-no-comments.mjs` + `scripts/no-comments-baseline.txt`：强制 `packages/agent-core-v2`、`packages/kap-server`、`packages/transcript` 零注释。
- `scripts/checks/anti-shell.mjs`：拦截新增行里的 TODO/占位注释、空函数体、抑制指令、静默 `_` 参数与无视参数返回常量的空壳函数。
- `scripts/check-service-naming.mjs`、`scripts/check-status-surface-i18n.mjs`、`scripts/check-bun-entrypoints.mjs`。

## 6. Fork 专属 CI 工作流（`fork-ci-workflows`）

- `.github/workflows/codeql.yml`：js/ts 安全扫描。
- `.github/workflows/release-native.yml`：六平台 Bun 单文件原生二进制发布流。

## 7. WorkBuddy 专家提示词库（`workbuddy-experts-library`）

- `workbuddy-agents-all/`（444 文件，含 `INDEX.md`、`catalog.json` 与 `agents/`），配套 `.agents/skills/workbuddy-expert`。

## 8. KAP GuiStore 与 Product Cache-Hint 契约（`kap-guistore-and-product-cache-hint`）

- `packages/kap-server/src/services/guiStore/`：`IGuiStoreService` 键值持久化接口（**深度检查提示：当前全仓 0 处外部调用方，属未接线遗留模块**）。
- `packages/product/src/cache-hint/`：缓存提示配置与 Zod schema（经 `packages/product/package.json` 的 `exports["./cache-hint"]` 对外导出；仓内无直接导入，`apps/kimi-code` 使用自身的 `#/utils/cache-hint-config`）。
