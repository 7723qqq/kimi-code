# 会话与上下文

Kimi Code CLI 把每次对话持久化为一个「会话」，保留消息历史和元数据，可以随时关闭终端后再回来继续。本页介绍如何恢复会话、管理上下文，以及导出和派生会话。

## 会话存储

所有会话保存在 `$KIMI_CODE_HOME/sessions/` 下（默认 `~/.kimi-code/sessions/`），按工作目录分组存放：

```text
~/.kimi-code/
├── config.toml
├── session_index.jsonl
└── sessions/
    └── <workDirKey>/
        └── <sessionId>/
            ├── state.json
            └── agents/
                ├── main/
                │   └── wire.jsonl
                └── <subagentId>/
                    └── wire.jsonl
```

- `state.json`：会话标题、创建时间等元数据。
- `agents/*/wire.jsonl`：Agent 事件流，用于会话恢复和回放。恢复会话时会按其中记录的工具基线还原初始工具 schema；同时记录发给模型的请求轨迹（工具 schema、请求参数、MCP 工具清单），便于调试。

::: warning 注意
`sessions/` 目录下的文件请勿手动编辑，否则可能导致会话无法正常恢复。
:::

## 启动与恢复会话

每次直接运行 `kimi` 都会创建新会话。以下方式可以恢复历史会话：

**继续当前目录最近的会话：**

```sh
kimi --continue
```

**恢复指定会话（通过 ID）：**

```sh
kimi --session abc123
```

**交互式浏览历史会话并选择：**

```sh
kimi --session
```

恢复会话时，TUI 会在尝试连接会话记录的环境期间显示进度。

::: warning 注意
`--continue` 与 `--session` 互斥。
:::

## 在 TUI 中切换会话

不离开当前终端也可以管理会话，以下斜杠命令仅在 Agent 空闲时可用：

- **`/new`**（别名 `/clear`）：在当前环境切换到新会话，丢弃当前对话。环境和它的工作目录保留，清掉的只是上下文。
- **`/sessions`**（别名 `/resume`）：浏览并恢复历史会话。
- **`/fork`**：派生当前会话（详见下文）。
- **`/title <text>`**（别名 `/rename`）：设置会话标题方便识别；不带参数时显示当前标题。

## 上下文压缩

打开 Kimi Code CLI 的 `/settings` →「模型压缩」，或桌面端的「设置 → 智能体与会话 → 模型压缩」，选择一种自动压缩方式：

- **按 Token**：设置上下文占用比例（`50%` 到 `99%`，默认 `85%`）。达到该比例或进入预留空间时压缩。
- **按轮次**：输入正整数（默认 `80`）。每次模型回复计一轮，包括调用工具的回复。一次提问可能产生多轮回复。压缩成功后从零开始计数。

切换方式会保留两项阈值。例如，要每隔 `30` 次模型回复压缩一次，可以在 `config.toml` 的 [`[loop_control]`](../configuration/config-files.md#loop-control) 中设置：

```toml
compaction_trigger_mode = "turns"
compaction_trigger_turns = 30
```

两种方式都支持手动压缩：

```sh
/compact
```

压缩时可以附带指引，告诉模型优先保留哪些信息：

```sh
/compact 保留与数据库迁移相关的讨论
```

Agent 运行期间输入 `/compact` 会加入消息队列，轮到它时自动执行；已有排队中的 `/compact` 时重复输入会被拒绝；等待期间若上下文已被自动压缩，该次排队会被跳过。

如果没有设置 `compaction_trigger_mode`，Kimi Code CLI 还会沿用为各供应商配置的提前压缩阈值。例如，供应商限制每个窗口最多回复 `100` 次时，可在该供应商已有的 [`[providers.<name>]`](../configuration/config-files.md#providers) 表中加入以下两行，在 `80` 次回复后提前压缩：

```toml
max_model_turns = 100
compact_turn_ratio = 0.8
```

如果供应商返回 `session_turn_limit_exceeded`，Kimi Code CLI 会在有可压缩回复时重建上下文。默认在本机整理最近的对话摘录、工具执行状态和待办事项。手动 `/compact` 的摘要请求遇到同一错误时也能在本机完成。自动恢复会在回复数减少后重试当前步骤一次；如果供应商仍然拒绝新窗口，可以用 `/new` 新建会话。

压缩完成后，上下文占用会立即按新窗口重新估算。会话累计的轮数、耗时和输入输出总量继续累加。

## 派生会话

想在不破坏当前对话的前提下尝试新思路，使用 `/fork`：

```sh
/fork
```

fork 后你仍停留在原会话，对话不受影响、可以直接继续；派生出的副本与原会话彼此独立，可以随时通过 `/sessions` 切换过去。已保存的 `/goal` 不会复制到派生会话。如果你想在派生会话中进行自主 goal 工作，需要在那里开始一个新 goal。

fork 完成后，CLI 会打印一条可直接运行的 `kimi --resume` 命令（并自动复制到剪贴板），方便你在新终端进程中直接进入派生会话。

## 导出会话

用 `kimi export` 把会话打包为 ZIP，适合分享、归档或提交问题反馈：

```sh
kimi export <sessionId>
```

不传 `sessionId` 时导出当前目录最近的会话（有交互式确认，加 `-y` 跳过）。用 `-o` 指定输出路径：

```sh
kimi export <sessionId> -o ~/Desktop/my-session.zip
```

导出包含会话目录下的所有文件，包括诊断日志。全局诊断日志（`~/.kimi-code/logs/kimi-code.log`）默认也会打包；如不需要，加 `--no-include-global-log` 排除。

也可以在 TUI 内导出，无需离开交互界面：

- **`/export-debug-zip`**：产生与 `kimi export` 相同的调试 ZIP。
- **`/export-md`**（别名 `/export`）：导出为人类可读的 Markdown 对话记录，适合分享或存档。可选接收路径参数；不带参数时写入工作目录下的 `kimi-export-<short-id>-<timestamp>.md`。

在 web UI 中，`/export` 会把当前会话下载为诊断 ZIP。压缩包包含持久化的会话数据、诊断日志，以及记录浏览器关键事件且大小有上限、只含元数据的 `logs/kimi-web.jsonl`；提示词正文、WebSocket 内容和 console 参数不会写入这份浏览器日志。这里的 web 命令与上面的 TUI `/export` 别名行为不同。

::: tip 提示
导出文件可能包含代码、命令输出和路径等敏感信息，分享前请先确认内容。
:::

## 从 Claude Code 和 Codex 导入会话

想继续在 Claude Code 或 Codex 中开始的工作，可以把这些会话导入为普通的 Kimi Code 会话：

```sh
kimi import-sessions
```

在 TUI 中用 `/import-sessions` 打开的是同一个页面。选择最近 15 天（默认）或最近 30 天；每次最多导入最新的 100 个会话；已导入过的会话，以及项目目录已不存在的会话，会被跳过。

导入的会话会回到原项目目录对应的工作区，并保留标题和最后活动时间：在该目录运行 `kimi`，用 `/sessions` 即可找到，并带有 `[Claude Code]` 或 `[Codex]` 标记。导入后的会话以一条消息开头，里面是导入的对话（工具调用和结果显示为简短的文字记录），并注明对话的来源和完整历史的保存位置。消息中包含尽量多的最近几轮，同时给继续工作留出空间，避免一开始就压缩上下文；完整历史和原始会话文件的副本会随会话保存，agent 需要更早的细节时可以查阅。

转换在本地完成：不会修改原始会话文件，也不会调用模型。

## 下一步

- [数据路径](../configuration/data-locations.md) — 会话文件的完整目录结构说明
- [kimi 命令](../reference/kimi-command.md) — `--continue`、`--session`、`export` 等命令的完整参数参考
