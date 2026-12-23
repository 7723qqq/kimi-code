# 新增独有功能录入模板

复制以下 JSON 到临时文件（例如 `.tmp/feature.json`），按实际情况填写后执行：

```sh
bun scripts/fork-features.mjs add --from-json .tmp/feature.json
bun scripts/fork-features.mjs render
bun scripts/fork-features.mjs verify --id <your-feature-id>
```

```json
{
  "id": "my-feature-id",
  "name": "功能中文名称",
  "category": "tools-and-runtime",
  "risk": "high",
  "status": "active",
  "summary": "一句话说明功能作用、解决的问题与触发方式。",
  "guide": "guides/tools-and-runtime.md",
  "flag": {
    "id": "my_flag_id",
    "env": "KIMI_CODE_EXPERIMENTAL_MY_FLAG",
    "stage": "experimental"
  },
  "entryPoints": [
    "tool:MyTool",
    "tui:/my-cmd",
    "cli:kimi my-cmd"
  ],
  "paths": [
    "packages/agent-core-v2/src/features/myFeature/"
  ],
  "probes": [
    "file:packages/agent-core-v2/src/features/myFeature/myFeature.ts",
    "contains:packages/agent-core-v2/src/index.ts::#/features/myFeature/myFeature"
  ],
  "tests": [
    "cd packages/agent-core-v2 && bun test --isolate test/features/myFeature"
  ],
  "conflictSurface": [
    "packages/agent-core-v2/src/index.ts"
  ],
  "tags": [
    "tag1",
    "tag2"
  ],
  "notes": "可选：历史踩坑、为何不能被上游覆盖、与其他功能的依赖关系。"
}
```

## 字段说明

| 字段 | 必填 | 说明 |
| --- | --- | --- |
| `id` | 是 | 全局唯一 kebab-case 标识 |
| `name` | 是 | 简洁中文名称 |
| `category` | 是 | `agent-modes` / `memory-and-context` / `safety-and-guards` / `tools-and-runtime` / `ui-and-i18n` / `behavioral-contracts` / `repo-infrastructure` |
| `risk` | 是 | `critical` / `high` / `medium` / `low` |
| `status` | 是 | `active` / `experimental` / `retained-deviation` / `deprecated` / `planned` |
| `summary` | 是 | 面向人的核心功能摘要 |
| `guide` | 是 | `fork-features/` 下的相对路径（如 `guides/tools-and-runtime.md`） |
| `paths` | 是 | 该功能拥有的目录或核心文件数组 |
| `probes` | 是 | 至少 1 条可执行探针（`file:` / `dir-nonempty:` / `contains:` / `regex:` / `json-key:`） |
| `flag` | 否 | 若挂在实验 Flag 下，填写 `id` / `env` / `stage` |
| `entryPoints` | 否 | 对外入口：工具名、Slash 命令、CLI 命令、KAP 路由、门禁命令 |
| `tests` | 否 | `--run-tests` 执行的聚焦测试命令 |
| `conflictSurface` | 否 | 合并上游时最易冲突的文件或上游 PR 背景 |
| `tags` | 否 | 用于 `list --search` 的检索标签 |
| `notes` | 否 | 补充说明或历史回归记录 |

录入时同时建议在对应的 `guides/*.md` 补一小节设计说明，以便后人不只知道“文件在不在”，还知道“为什么不能删”。
