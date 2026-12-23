# Fork 独有功能微型图书馆（`fork-features/`）

> 本目录是 `7723qqq/kimi-code` 相对上游 `MoonshotAI/kimi-code` 的**独有功能索引库与回归防丢守卫**。
>
> 与 `.upstream/` 的互补关系：
> - **`.upstream/` + `scripts/upstream-ledger.mjs`** 管「**上游 → 本仓**」：哪些上游 PR 还没搬进来、搬了没有。
> - **`fork-features/` + `scripts/fork-features.mjs`** 管「**本仓独有资产**」：哪些功能是本 fork 独有或刻意保留的偏离，更新/合并后有没有被误删或断线。

## 目录结构

```text
fork-features/
├── README.md                  # 本使用手册（读写流程、巡检清单、分级标准）
├── INDEX.md                   # 自动生成的总索引（由 render 命令从 catalog.json 生成，勿手改）
├── catalog.json               # 唯一权威数据源（机器可读 JSON + 可执行探针）
├── guides/                    # 按领域拆分的专题详解手册
│   ├── agent-modes.md         # Agent 模式与编排
│   ├── memory-and-context.md  # 记忆、知识与上下文工程
│   ├── safety-and-guards.md   # 安全、守卫与质量门
│   ├── tools-and-runtime.md   # 工具、沙箱与运行时
│   ├── ui-and-i18n.md         # 多语言、CLI/TUI/KAP 与桌面独有面
│   ├── behavioral-contracts.md# 核心行为偏离与模型适配
│   └── repo-infrastructure.md # 仓库治理与自研工具链
└── templates/
    └── feature-entry.md       # 新增独有功能的标准录入模板
```

## 每次更新 / 合并上游后的巡检流程

```sh
# 1. 秒级全量结构与接线巡检（默认不跑单测，只跑文件/符号/接线/JSON 键探针）
bun scripts/fork-features.mjs verify

# 2. 只看 P0 核心功能
bun scripts/fork-features.mjs verify --risk critical

# 3. 检查某个具体功能（例如怀疑 operation-log 断线了）
bun scripts/fork-features.mjs verify --id operation-log
bun scripts/fork-features.mjs show operation-log

# 4. 深入验证：连同条目登记的聚焦测试一起执行
bun scripts/fork-features.mjs verify --id superagent-mode --run-tests

# 5. 验证全部通过后，回写最近验证日期与 HEAD SHA
bun scripts/fork-features.mjs verify --update-verified

# 6. 检查 catalog.json schema 与 INDEX.md 是否同步
bun scripts/fork-features.mjs check-index

# 7. 检查条目关联的测试路径与根 script 是否仍然存在
bun scripts/fork-features.mjs check-tests

# 8. 反向审计：对比 upstream/main 找出尚未登记的新独有功能/命令/Flag/路由
bun scripts/fork-features.mjs audit
```

`verify` 在任意活跃条目（`active` / `experimental` / `retained-deviation`）的探针失败时返回退出码 `1`，可直接作为合并后必跑检查。

## 持续写入：新增或更新独有功能

### 方式一：命令行直接录入

```sh
bun scripts/fork-features.mjs add \
  --id my-new-feature \
  --name "我的新独有功能" \
  --category tools-and-runtime \
  --risk high \
  --summary "一句话说明它解决什么问题、用户如何触发" \
  --entry "tool:MyTool" \
  --path "packages/agent-core-v2/src/features/myNewFeature/" \
  --probe "file:packages/agent-core-v2/src/features/myNewFeature/myFeature.ts" \
  --probe "contains:packages/agent-core-v2/src/index.ts::#/features/myNewFeature/myFeature"
```

### 方式二：从 JSON 文件录入（推荐，字段最完整）

参考 [templates/feature-entry.md](templates/feature-entry.md) 写一个 JSON 文件后执行：

```sh
bun scripts/fork-features.mjs add --from-json path/to/entry.json
bun scripts/fork-features.mjs render
bun scripts/fork-features.mjs verify --id <id>
```

### 更新既有条目

```sh
bun scripts/fork-features.mjs update operation-log --add-probe "file:packages/kap-server/src/routes/operations.ts"
bun scripts/fork-features.mjs update some-feature --status deprecated --notes "已随上游替代方案退役"
bun scripts/fork-features.mjs render
```

## 支持的探针语法

| 前缀 | 格式 | 说明 |
| --- | --- | --- |
| `file:` | `file:<相对路径>` | 断言文件或目录存在 |
| `dir-nonempty:` | `dir-nonempty:<目录路径>` | 断言目录存在且至少包含 1 项 |
| `contains:` | `contains:<文件路径>::<精确子串>` | 断言文件存在且包含指定接线/导出/标识 |
| `regex:` | `regex:<文件路径>::<正则>` | 断言文件存在且匹配正则 |
| `json-key:` | `json-key:<JSON路径>::<a.b.c>` | 断言 JSON 文件合法且包含指定嵌套键 |

**写探针的原则：**

1. 不仅查“文件还在”，还要查**关键接线边**（例如 `packages/agent-core-v2/src/index.ts` 的 side-effect import、`allSections.ts`、`tui/commands/registry.ts`、`dispatch.ts`、`cli/commands.ts`）。很多时候功能静默失效不是文件被删，而是接线被当作“死代码”摘掉。
2. 优先锚定稳定标识符与常量（如 `ADVISOR_TOOL_NAME = 'advisor'`），避免锚定易改动的注释或文案句子。
3. 不要把上游只是**换了路径**的同等功能误录为独有功能（例如 `agent/mcp` ↔ `features/mcp`、`agent/plugin` ↔ `features/plugin`、`session/subagent` ↔ `features/subagent`、`agent/task` ↔ `features/task`、`agent/fullCompaction` ↔ `features/compaction`）。

## 风险分级标准

| 等级 | 含义 | 丢失后果 |
| --- | --- | --- |
| `critical` (`P0`) | 基础设施或核心用户契约 | 构建/打包/双语/核心行为/关键守护直接失效 |
| `high` (`P1`) | 完整用户可见功能或重要安全护栏 | 独立模式、工具、命令、路由或安全拦截消失 |
| `medium` (`P2`) | 辅助工具、特定端保留设置或增强能力 | 部分开发效率、桌面设置或局部保护退化 |
| `low` (`P3`) | 独立实验目录或本地资料库 | 不影响主 CLI/桌面核心流程 |

## 状态枚举

- `active`：默认启用的独有功能（探针失败必报 FAIL）
- `experimental`：挂在实验 Flag 下的独有功能（探针失败必报 FAIL）
- `retained-deviation`：上游已修改/回退/删除，本 fork 刻意保留的行为偏离（探针失败必报 FAIL）
- `deprecated`：已计划淘汰或退役（探针失败降级为 WARN）
- `planned`：规划中尚未落地（探针失败降级为 WARN）

## 常见查阅入口

- 全量总索引与 Flag/风险矩阵：[INDEX.md](INDEX.md)
- 专题手册：[agent-modes](guides/agent-modes.md) · [memory-and-context](guides/memory-and-context.md) · [safety-and-guards](guides/safety-and-guards.md) · [tools-and-runtime](guides/tools-and-runtime.md) · [ui-and-i18n](guides/ui-and-i18n.md) · [behavioral-contracts](guides/behavioral-contracts.md) · [repo-infrastructure](guides/repo-infrastructure.md)
- 与上游对齐的翻译规则：[`../.upstream/PLAYBOOK.md`](../.upstream/PLAYBOOK.md)
