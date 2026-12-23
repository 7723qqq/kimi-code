# 记忆、知识与上下文工程（`memory-and-context`）

本手册记录本 fork 独有的记忆存储、知识注入、微压缩、媒体投影与返回塑形系统。

## 1. Associative Memory 联想记忆图谱（`associative-memory`）

- **定位**：将交互经验编码为原子并学习加权联想关系，包含激活扩散（`activate.ts`）、时间衰减（`decay.ts`）、去重（`dedupe.ts`）、能量重排（`energyReranker.ts`）、元认知（`metacognition.ts`）与规则提案（`code/proposals.ts`）。
- **工具**：`MemoryGraph`（`tools/memoryGraphTool.ts`）。
- **Flag**：`associative_memory`（`KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY`，`experimental`）。
- **路径**：`packages/agent-core-v2/src/features/associativeMemory/`（38 文件；已由旧 `minidb` 迁移至 `node:sqlite`）。

## 2. Git Memory 确定性历史记忆管线（`git-memory`）

- **定位**：**严格零 LLM 依赖**地从本地 Git 历史提取结构化事实，提供 `repo_map` 工具并注入上下文。
- **Flag**：`git_memory`（`KIMI_CODE_EXPERIMENTAL_GIT_MEMORY`，`experimental`）。
- **强门禁**：`bun run check:git-memory`（`packages/agent-core-v2/scripts/check-git-memory-injection.mjs`）禁止 `gitMemory/` 内导入 `llm-adapter`、`human/llm`、`kosong`、`provider`、`model-requester`、`agentRuntime`。
- **路径**：`packages/agent-core-v2/src/features/gitMemory/`。
- **注意**：`writeTool.ts` 与 `memoryTool.ts` 中有外部引用边，合并上游时注意保留。

## 3. Project Memory 项目记忆（`project-memory`）

- **定位**：基于 `node:sqlite`（`memory.sqlite`）的项目级持久记忆存储与定期 reconcile，提供 `Memory` 工具。
- **路径**：`packages/agent-core-v2/src/app/memory/`。
- **注意**：与上游的 `agent/contextMemory/` 完全不是一回事——不要混为一谈。

## 4. Agent Knowledge 结构化工程知识库（`agent-knowledge`）

- **定位**：使用 SQLite 存储 `coding-style` / `pitfall` / `architecture` / `workflow` 四类工程知识，支持 `ai-learned` / `ai-confirmed` / `human` 来源、检索与自动注入（`Knowledge` 工具）。
- **路径**：`packages/agent-core-v2/src/agent/knowledge/`。

## 5. Micro Compaction 缓存未命中微压缩（`micro-compaction`）

- **定位**：prompt-cache 未命中后将出站请求中旧的超大工具结果替换为占位标记，缩短重建前缀。
- **Flag**：`micro_compaction`（`KIMI_CODE_EXPERIMENTAL_MICRO_COMPACTION`，`experimental`）。
- **路径**：`packages/agent-core-v2/src/agent/microCompaction/`。

## 6. Context Projector 媒体与请求体投影器（`context-projector`）

- **定位**：对出站请求中的历史媒体执行保留最近 N 份（`MEDIA_DEGRADE_KEEP_RECENT = 2`）与降级/驱逐策略，并计算 `requestSize`。
- **路径**：`packages/agent-core-v2/src/agent/contextProjector/`。

## 7. Return Shaping 返回塑形与 Epoch 蒸馏（`return-shaping`）

- **定位**：结构化记录 `read` / `verify` / `search` / `edit` / `assistant` 回执、生成 `FactCard`、敏感脱敏、前缀哈希、Epoch 调度，并与 `completionGuard` 和 `associativeMemory` 联动。
- **路径**：`packages/agent-core-v2/src/features/returnShaping/`（13 文件）。

## 8. 工具结果截断与 Spill 保护（`tool-result-truncation`）

- **定位**：模型侧超大工具结果截断，并提供 `isSpillFilePath` / `isWireJournalPath` 判断避免二次破坏。
- **路径**：`packages/agent-core-v2/src/agent/toolResultTruncation/`。

## 9. SQLite 替代层：文件锁与全文分词原语（`sqlite-lockfile-textindex`）

- **定位**：退役 `packages/minidb` 后，支撑 `node:sqlite` 记忆库、知识库与会话索引的底层原语：`packages/agent-core-v2/src/_base/lockfile/`（`lockfile.ts`、`renameReplace.ts`、`serialize.ts`）和 `_base/textIndex/tokenize.ts`。

## 辨析提示（避免误标）

- `packages/agent-core-v2/src/agent/subagentModelsReminder/` 在上游已存在（路径为 `features/subagent/agent/subagentModelsReminder.ts`），属于**路径差异**而非 fork 独有功能。
- `packages/agent-core-v2/src/agent/fullCompaction/` 对应上游 `features/compaction/`，同理不列入独有功能。
