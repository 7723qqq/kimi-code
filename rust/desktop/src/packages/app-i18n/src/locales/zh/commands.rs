//! Mirror of `packages/app-i18n/src/locales/zh/commands.ts` (locale data, 257 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/commands.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "new": {
    "desc": "创建新会话"
  },
  "clear": {
    "desc": "清空并新建会话"
  },
  "sessions": {
    "desc": "浏览和搜索历史会话（/resume）"
  },
  "cacheHint": {
    "title": "当前会话已空闲 {idle}，上下文约 {tokens} tokens。",
    "expired": "缓存已过期——下一条消息会以全价重发整个历史。",
    "compactLabel": "压缩后继续",
    "compactDesc": "一次性压缩成本 · 保留当前话题的最省方式。",
    "newLabel": "开始新会话",
    "newDesc": "零上下文成本 · 适合新任务。",
    "continueLabel": "照常继续",
    "continueDesc": "保留完整历史 · 每轮成本最高。",
    "neverLabel": "不再提示",
    "dismiss": "取消",
    "compactFailed": "压缩会话失败，消息已保留在输入框。",
    "newSessionFailed": "无法开始新会话，消息已保留在输入框。"
  },
  "startPermission": {
    "autoLabel": "切换为完全自动并启动",
    "autoDesc": "工具与计划变更自动通过，同时跳过提问。",
    "yoloLabel": "切换为必要时询问并启动",
    "yoloDesc": "工具与计划变更自动通过，但运行中仍可能向你提问。",
    "manualLabel": "保持始终询问并启动",
    "manualDesc": "保留审批；运行可能停下来等待你。",
    "cancel": "取消"
  },
  "worktree": {
    "desc": "查看、创建、打开、移动或删除 Git worktree",
    "usage": "用法：/worktree"
  },
  "login": {
    "desc": "在浏览器中登录 Kimi"
  },
  "plan": {
    "desc": "切换计划模式：/plan [on{'|'}off{'|'}clear]",
    "unknownSubcommand": "未知的 /plan 子命令：{subcmd}",
    "cleared": "已清空当前会话计划。"
  },
  "swarm": {
    "desc": "切换 swarm 模式；/swarm <任务> 直接在 swarm 下执行",
    "permissionTitle": "在开启审批的情况下启动 swarm 任务？",
    "permissionNotice": "始终询问模式可能在 agent 运行时阻塞 swarm 工作。请选择本次运行的权限模式。",
    "permissionNotStarted": "Swarm 任务未启动。"
  },
  "tower": {
    "desc": "切换 tower 模式；/tower <base 分支> 以指定 base 分支开启",
    "statusFailed": "读取 Tower 状态失败：{message}"
  },
  "goal": {
    "desc": "创建/控制目标：/goal <目标>、/goal status{'|'}pause{'|'}resume{'|'}cancel{'|'}replace",
    "noActiveGoal": "当前会话没有活动目标。",
    "statusSummary": "目标（{status}）：{objective}",
    "permissionTitleManual": "在开启审批的情况下启动目标？",
    "permissionTitleYolo": "在必要时询问模式下启动目标？",
    "permissionNoticeManual": "始终询问模式不适合无人值守的目标工作。请选择本次运行的权限模式。",
    "permissionNoticeYolo": "必要时询问模式仍可能因提问而暂停。请选择本次运行的权限模式。",
    "permissionNotStarted": "目标未创建。",
    "replaceUsage": "用法：/goal replace <新目标>",
    "nextUsage": "用法：/goal next <下一目标>，或 /goal next manage",
    "nextQueued": "已设置下一个目标：{objective}",
    "nextStartingNow": "当前没有运行中的目标，立即开始：{objective}",
    "queue": {
      "title": "待执行目标",
      "empty": "当前会话没有排队中的目标。",
      "requiresSession": "请先打开一个会话，再管理它的排队目标。",
      "objectiveLabel": "目标",
      "completionCriterionLabel": "完成标准",
      "completionCriterionHint": "可选。留空表示不设置单独的完成标准。",
      "moveUp": "上移",
      "moveDown": "下移",
      "edit": "编辑",
      "delete": "移除",
      "save": "保存",
      "cancel": "取消",
      "close": "关闭",
      "position": "第 {index} 个，共 {total} 个"
    }
  },
  "btw": {
    "desc": "侧边聊天：/btw <问题> 向 fork 的侧边会话提问",
    "argHint": "[问题]"
  },
  "compact": {
    "desc": "压缩会话历史",
    "argHint": "[说明]",
    "requiresSession": "请先打开一个会话，再压缩会话历史"
  },
  "compactQueue": {
    "alreadyQueued": "已有排队中的 /compact",
    "compacting": "正在压缩上下文，请等待完成后再试",
    "skippedAuto": "已跳过排队的 /compact：上下文刚被自动压缩"
  },
  "fork": {
    "desc": "把当前会话 fork 出一个新会话"
  },
  "reload": {
    "desc": "重新加载会话以应用外部变更（AGENTS.md / skills / 配置）",
    "busy": "会话正在生成中，请等待当前回合完成后再重新加载。",
    "archived": "已归档的会话不能重新加载，请先恢复会话。"
  },
  "export": {
    "desc": "将当前会话和排障日志下载为 ZIP 压缩包",
    "noSession": "请先打开一个会话再导出。",
    "started": "正在导出会话…",
    "done": "会话导出完成。",
    "tooLarge": "会话数据超过导出大小限制,可在终端用 CLI 导出:kimi export {sessionId} -o session.zip"
  },
  "status": {
    "desc": "查看会话状态"
  },
  "undo": {
    "desc": "撤销最近的消息：/undo [条数]",
    "argHint": "[条数]",
    "invalidCount": "撤销条数必须是正整数：{value}",
    "tooMany": "最多只能撤销 {max} 条消息，无法撤销 {count} 条。",
    "selectorTitle": "选择要撤销的消息",
    "selectorHint": "撤销某条消息会同时移除它之后的所有内容，消息文本会回到输入框。",
    "searchPlaceholder": "搜索消息",
    "nothingToUndo": "没有可撤销的内容。",
    "userMessage": "用户消息",
    "userMessageWithImage": "用户消息（{count} 张图片）",
    "skillUnknown": "技能：未知",
    "cannotWhileStreaming": "有任务正在运行，无法撤销——请先停止当前轮次。",
    "noMatch": "没有匹配搜索的消息。"
  },
  "spec": {
    "desc": "Spec 驱动开发模式：/spec [on{'|'}off{'|'}resume{'|'}status]",
    "enabled": "已进入 Spec 模式。",
    "disabled": "已退出 Spec 模式。",
    "inactive": "当前会话未开启 Spec 模式。",
    "statusSummary": "Spec {id}（{stage}）：{progress}",
    "runSummary": "spec-goal {phase}（第 {round} 轮）",
    "resumed": "spec-goal 已恢复。",
    "resumeFailed": "恢复 spec-goal 失败：{msg}",
    "unknownSubcommand": "未知的 /spec 子命令：{subcmd}",
    "panelTitle": "Spec 状态",
    "panelId": "Spec",
    "panelStage": "阶段",
    "panelProgress": "进度",
    "panelMissing": "缺失文件",
    "panelRun": "Spec-goal",
    "panelPhase": "阶段",
    "panelRunPhase": "{phase}（第 {round} 轮）",
    "panelBlocked": "阻塞原因",
    "panelVerdict": "最近一次校验",
    "panelResume": "恢复 spec-goal",
    "panelRefresh": "刷新",
    "panelClose": "关闭",
    "panelLoadFailed": "读取 Spec 状态失败：{message}"
  },
  "helloWorld": {
    "desc": "结构化工程交付模式：/hello-world [on{'|'}off{'|'}status{'|'}next{'|'}stage <阶段>{'|'}waive <项>{'|'}<任务>]",
    "enabled": "已进入 Hello World 模式。",
    "disabled": "已退出 Hello World 模式。",
    "inactive": "当前会话未开启 Hello World 模式。",
    "statusSummary": "Hello World 阶段：{stage}（已完成 {done}/{total} 项）",
    "taskStarted": "已启动 Hello World 任务：{task}",
    "usage": "用法：/hello-world stage <阶段{'|'}next> · /hello-world waive <项>",
    "taskNotStarted": "Hello World 任务未启动。",
    "enableFailed": "无法进入 Hello World 模式，任务未启动。",
    "permissionTitle": "在开启审批的情况下启动 Hello World 任务？",
    "permissionNotice": "Hello World 各阶段需要自动审批。请选择本次运行的权限模式。",
    "panelTitle": "Hello World 状态",
    "panelInactive": "当前会话未开启 Hello World 模式。",
    "panelNoRun": "当前会话没有记录中的 Hello World 运行。",
    "panelStage": "阶段",
    "panelTask": "任务",
    "panelNoTask": "（未记录）",
    "panelItems": "检查项",
    "panelWaivers": "豁免项",
    "panelAdvance": "推进阶段",
    "panelRefresh": "刷新",
    "panelClose": "关闭",
    "panelLoadFailed": "读取 Hello World 状态失败：{message}"
  },
  "stop": {
    "desc": "停止当前正在进行的生成"
  },
  "operation": {
    "desc": "工作区操作日志与回滚：/operation [list{'|'}undo{'|'}redo{'|'}restore <id>]",
    "argHint": "[list{'|'}undo{'|'}redo{'|'}restore <id>]",
    "failed": "操作日志执行失败：{message}",
    "done": "{description}（{id}）",
    "empty": "当前尚无已记录的工作区操作。"
  },
  "init": {
    "desc": "分析当前项目并生成 AGENTS.md",
    "started": "正在生成 AGENTS.md…",
    "done": "已生成本项目的 AGENTS.md。",
    "failed": "初始化 AGENTS.md 失败：{message}"
  },
  "exportMd": {
    "desc": "将当前对话导出为 Markdown 文档",
    "done": "已导出 Markdown 记录（{filename}）。",
    "failed": "Markdown 导出失败：{message}"
  },
  "title": {
    "desc": "查看或修改当前会话标题：/title [新标题]",
    "argHint": "[新标题]",
    "current": "当前会话标题：{title}",
    "updated": "会话标题已更新为「{title}」。"
  },
  "addDir": {
    "desc": "为当前项目添加额外工作目录：/add-dir <路径>",
    "argHint": "<路径> {'|'} list",
    "usage": "用法：/add-dir <目录路径>",
    "listTitle": "额外工作目录",
    "listEmpty": "尚未配置额外工作目录。",
    "done": "已添加目录：{path}",
    "failed": "添加目录失败：{message}"
  },
  "optimize": {
    "desc": "使用提示词优化器润色草稿：/optimize [文本]",
    "running": "正在优化提示词…",
    "done": "提示词优化完成。",
    "empty": "请先输入草稿内容或在 /optimize 后填写文本。",
    "failed": "提示词优化失败：{message}",
    "noSession": "当前没有活动会话。",
    "noComposer": "当前输入框不可用。",
    "cancelled": "已取消提示词优化。",
    "timedOut": "提示词优化超时。可以重试并延长到 5 分钟，或在设置中调高超时时间。",
    "droppedMedia": "优化结果丢失了原稿中的附件占位符，已保留原始草稿。",
    "reviewTitle": "提示词优化结果",
    "reviewOriginal": "原始草稿",
    "reviewRewritten": "优化后",
    "reviewHint": "接受后将替换输入框中的当前草稿；放弃则保留原始草稿。",
    "accept": "接受",
    "discard": "放弃",
    "retry": "重试（5 分钟超时）",
    "cancel": "取消"
  },
  "mcp": {
    "desc": "打开 MCP 服务器管理与授权设置"
  },
  "advisor": {
    "desc": "配置 Advisor 模式：/advisor [on{'|'}off{'|'}status{'|'}<模型>]",
    "argHint": "[on{'|'}off{'|'}status{'|'}<模型>]",
    "enabled": "已启用 Advisor 模式。",
    "enabledWithModel": "已启用 Advisor 模式，模型：{model}。",
    "disabled": "已停用 Advisor 模式。",
    "statusOn": "Advisor 模式：已启用 · 模型：{model} · 思考强度：{effort}",
    "statusOff": "Advisor 模式：已停用",
    "none": "无",
    "chooseModel": "请在“设置 → Agent”中选择 Advisor 模型。",
    "unknownModel": "未知模型：{model}",
    "failed": "更新 Advisor 模式失败：{message}"
  },
  "cron": {
    "desc": "管理当前会话的定时 Cron 任务"
  },
  "superagent": {
    "desc": "打开 SuperAgent 自动值守控制台"
  },
  "tasks": {
    "desc": "浏览运行中和已完成的后台任务与子智能体"
  },
  "workflow": {
    "desc": "运行或管理工作流：/workflow [list{'|'}status <运行ID>{'|'}cancel <运行ID>{'|'}<名称> [参数...]]",
    "argHint": "[list{'|'}status <运行ID>{'|'}cancel <运行ID>{'|'}<名称> [参数...]]",
    "usageTitle": "工作流",
    "usage": "用法：",
    "usageList": "  /workflow list              — 列出可用的工作流",
    "usageRun": "  /workflow <名称> [参数...]  — 按名称运行工作流",
    "usageStatus": "  /workflow status <运行ID>   — 查看工作流运行状态",
    "usageCancel": "  /workflow cancel <运行ID>   — 取消正在运行的工作流",
    "usageExample": "示例：",
    "usageExampleCommand": "/workflow deep-research \"RAG 最新进展\"",
    "statusUsage": "用法：/workflow status <运行ID>",
    "cancelUsage": "用法：/workflow cancel <运行ID>",
    "listHint": "使用 Workflow 工具列出所有可用的内置工作流。它会显示名称、描述和必需的参数。",
    "statusHint": "使用 Workflow 工具检查工作流运行 \"{runId}\" 的状态。",
    "cancelHint": "使用 Workflow 工具取消工作流运行 \"{runId}\"。",
    "runHint": "使用 Workflow 工具运行 \"{name}\" 工作流。请提供工作流定义中所需的所有参数。"
  },
  "importSessions": {
    "desc": "从 Claude Code 或 Codex 导入历史会话"
  },
  "experiments": {
    "desc": "打开实验室实验特性开关与优化器设置"
  },
  "usage": {
    "desc": "查看账号额度与当前会话上下文用量"
  },
  "model": {
    "desc": "切换当前会话的模型：/model [模型别名]",
    "argHint": "[模型别名]",
    "unknownModel": "未知模型：{model}"
  },
  "secondaryModel": {
    "desc": "配置子智能体模型与思考强度：/secondary-model [模型别名]",
    "argHint": "[模型别名]",
    "updated": "子智能体模型已更新为「{model}」。",
    "unknownModel": "未知模型：{model}"
  },
  "effort": {
    "desc": "设置或切换思考深度：/effort [off{'|'}on{'|'}low{'|'}medium{'|'}high{'|'}max{'|'}auto]",
    "updated": "已将思考深度设为「{level}」。",
    "unsupported": "当前模型不支持「{level}」。可选：{levels}。"
  },
  "provider": {
    "desc": "管理模型供应商：/provider [refresh [供应商ID]]",
    "argHint": "[refresh [供应商ID]]",
    "usage": "用法：/provider [refresh [供应商ID]]",
    "refreshingAll": "正在刷新所有供应商的模型列表…",
    "refreshingOne": "正在刷新「{provider}」的模型列表…",
    "refreshed": "模型列表已刷新。",
    "refreshedProvider": "已刷新「{provider}」的模型列表。",
    "refreshNoChanges": "模型列表已是最新。",
    "refreshFailed": "刷新模型列表失败：{message}"
  },
  "permission": {
    "desc": "切换权限模式：/permission [manual{'|'}yolo{'|'}auto]",
    "updated": "权限模式已切换为「{mode}」。"
  },
  "yolo": {
    "desc": "切换始终允许权限模式（YOLO）"
  },
  "auto": {
    "desc": "切换 AI 辅助自动审批模式"
  },
  "unrestricted": {
    "desc": "无限制模式：挂起道德/安全条款、不再请求批准，但危险命令守卫仍然生效。"
  },
  "theme": {
    "desc": "切换外观主题：/theme [light{'|'}dark{'|'}system]",
    "updated": "主题已切换为「{theme}」。"
  },
  "plugins": {
    "desc": "管理插件与市场：/plugins [reload{'|'}update{'|'}install <源>{'|'}enable <id>{'|'}disable <id>{'|'}marketplace <源>]",
    "installDone": "已安装插件「{name}」。",
    "enabledUpdated": "已启用插件「{id}」。",
    "disabledUpdated": "已停用插件「{id}」。"
  },
  "skills": {
    "desc": "浏览并调用当前可用的技能（Skills）"
  },
  "remoteControl": {
    "desc": "打开远程控制与扫码连接设置"
  },
  "settings": {
    "desc": "打开应用设置"
  },
  "feedback": {
    "desc": "向 Kimi 团队提交反馈"
  },
  "logout": {
    "desc": "退出当前 Kimi 账号登录",
    "done": "已退出登录。"
  },
  "copy": {
    "desc": "复制最新一条助手回复到剪贴板",
    "done": "已复制最新助手回复。",
    "empty": "当前还没有可复制的助手回复。",
    "failed": "复制失败。"
  },
  "help": {
    "desc": "查看全部斜杠命令与快捷键说明"
  },
  "version": {
    "desc": "查看客户端与服务端版本信息",
    "summary": "服务端 v{serverVersion}（后端 {backend}）"
  },
  "pluginCommand": {
    "failed": "插件命令执行失败：{message}"
  }
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("new.desc", "创建新会话"),
        ("clear.desc", "清空并新建会话"),
        ("sessions.desc", "浏览和搜索历史会话（/resume）"),
        ("cacheHint.title", "当前会话已空闲 {idle}，上下文约 {tokens} tokens。"),
        ("cacheHint.expired", "缓存已过期——下一条消息会以全价重发整个历史。"),
        ("cacheHint.compactLabel", "压缩后继续"),
        ("cacheHint.compactDesc", "一次性压缩成本 · 保留当前话题的最省方式。"),
        ("cacheHint.newLabel", "开始新会话"),
        ("cacheHint.newDesc", "零上下文成本 · 适合新任务。"),
        ("cacheHint.continueLabel", "照常继续"),
        ("cacheHint.continueDesc", "保留完整历史 · 每轮成本最高。"),
        ("cacheHint.neverLabel", "不再提示"),
        ("cacheHint.dismiss", "取消"),
        ("cacheHint.compactFailed", "压缩会话失败，消息已保留在输入框。"),
        ("cacheHint.newSessionFailed", "无法开始新会话，消息已保留在输入框。"),
        ("startPermission.autoLabel", "切换为完全自动并启动"),
        ("startPermission.autoDesc", "工具与计划变更自动通过，同时跳过提问。"),
        ("startPermission.yoloLabel", "切换为必要时询问并启动"),
        ("startPermission.yoloDesc", "工具与计划变更自动通过，但运行中仍可能向你提问。"),
        ("startPermission.manualLabel", "保持始终询问并启动"),
        ("startPermission.manualDesc", "保留审批；运行可能停下来等待你。"),
        ("startPermission.cancel", "取消"),
        ("worktree.desc", "查看、创建、打开、移动或删除 Git worktree"),
        ("worktree.usage", "用法：/worktree"),
        ("login.desc", "在浏览器中登录 Kimi"),
        ("plan.desc", "切换计划模式：/plan [on{'|'}off{'|'}clear]"),
        ("plan.unknownSubcommand", "未知的 /plan 子命令：{subcmd}"),
        ("plan.cleared", "已清空当前会话计划。"),
        ("swarm.desc", "切换 swarm 模式；/swarm <任务> 直接在 swarm 下执行"),
        ("swarm.permissionTitle", "在开启审批的情况下启动 swarm 任务？"),
        ("swarm.permissionNotice", "始终询问模式可能在 agent 运行时阻塞 swarm 工作。请选择本次运行的权限模式。"),
        ("swarm.permissionNotStarted", "Swarm 任务未启动。"),
        ("tower.desc", "切换 tower 模式；/tower <base 分支> 以指定 base 分支开启"),
        ("tower.statusFailed", "读取 Tower 状态失败：{message}"),
        ("goal.desc", "创建/控制目标：/goal <目标>、/goal status{'|'}pause{'|'}resume{'|'}cancel{'|'}replace"),
        ("goal.noActiveGoal", "当前会话没有活动目标。"),
        ("goal.statusSummary", "目标（{status}）：{objective}"),
        ("goal.permissionTitleManual", "在开启审批的情况下启动目标？"),
        ("goal.permissionTitleYolo", "在必要时询问模式下启动目标？"),
        ("goal.permissionNoticeManual", "始终询问模式不适合无人值守的目标工作。请选择本次运行的权限模式。"),
        ("goal.permissionNoticeYolo", "必要时询问模式仍可能因提问而暂停。请选择本次运行的权限模式。"),
        ("goal.permissionNotStarted", "目标未创建。"),
        ("goal.replaceUsage", "用法：/goal replace <新目标>"),
        ("goal.nextUsage", "用法：/goal next <下一目标>，或 /goal next manage"),
        ("goal.nextQueued", "已设置下一个目标：{objective}"),
        ("goal.nextStartingNow", "当前没有运行中的目标，立即开始：{objective}"),
        ("goal.queue.title", "待执行目标"),
        ("goal.queue.empty", "当前会话没有排队中的目标。"),
        ("goal.queue.requiresSession", "请先打开一个会话，再管理它的排队目标。"),
        ("goal.queue.objectiveLabel", "目标"),
        ("goal.queue.completionCriterionLabel", "完成标准"),
        ("goal.queue.completionCriterionHint", "可选。留空表示不设置单独的完成标准。"),
        ("goal.queue.moveUp", "上移"),
        ("goal.queue.moveDown", "下移"),
        ("goal.queue.edit", "编辑"),
        ("goal.queue.delete", "移除"),
        ("goal.queue.save", "保存"),
        ("goal.queue.cancel", "取消"),
        ("goal.queue.close", "关闭"),
        ("goal.queue.position", "第 {index} 个，共 {total} 个"),
        ("btw.desc", "侧边聊天：/btw <问题> 向 fork 的侧边会话提问"),
        ("btw.argHint", "[问题]"),
        ("compact.desc", "压缩会话历史"),
        ("compact.argHint", "[说明]"),
        ("compact.requiresSession", "请先打开一个会话，再压缩会话历史"),
        ("compactQueue.alreadyQueued", "已有排队中的 /compact"),
        ("compactQueue.compacting", "正在压缩上下文，请等待完成后再试"),
        ("compactQueue.skippedAuto", "已跳过排队的 /compact：上下文刚被自动压缩"),
        ("fork.desc", "把当前会话 fork 出一个新会话"),
        ("reload.desc", "重新加载会话以应用外部变更（AGENTS.md / skills / 配置）"),
        ("reload.busy", "会话正在生成中，请等待当前回合完成后再重新加载。"),
        ("reload.archived", "已归档的会话不能重新加载，请先恢复会话。"),
        ("export.desc", "将当前会话和排障日志下载为 ZIP 压缩包"),
        ("export.noSession", "请先打开一个会话再导出。"),
        ("export.started", "正在导出会话…"),
        ("export.done", "会话导出完成。"),
        ("export.tooLarge", "会话数据超过导出大小限制,可在终端用 CLI 导出:kimi export {sessionId} -o session.zip"),
        ("status.desc", "查看会话状态"),
        ("undo.desc", "撤销最近的消息：/undo [条数]"),
        ("undo.argHint", "[条数]"),
        ("undo.invalidCount", "撤销条数必须是正整数：{value}"),
        ("undo.tooMany", "最多只能撤销 {max} 条消息，无法撤销 {count} 条。"),
        ("undo.selectorTitle", "选择要撤销的消息"),
        ("undo.selectorHint", "撤销某条消息会同时移除它之后的所有内容，消息文本会回到输入框。"),
        ("undo.searchPlaceholder", "搜索消息"),
        ("undo.nothingToUndo", "没有可撤销的内容。"),
        ("undo.userMessage", "用户消息"),
        ("undo.userMessageWithImage", "用户消息（{count} 张图片）"),
        ("undo.skillUnknown", "技能：未知"),
        ("undo.cannotWhileStreaming", "有任务正在运行，无法撤销——请先停止当前轮次。"),
        ("undo.noMatch", "没有匹配搜索的消息。"),
        ("spec.desc", "Spec 驱动开发模式：/spec [on{'|'}off{'|'}resume{'|'}status]"),
        ("spec.enabled", "已进入 Spec 模式。"),
        ("spec.disabled", "已退出 Spec 模式。"),
        ("spec.inactive", "当前会话未开启 Spec 模式。"),
        ("spec.statusSummary", "Spec {id}（{stage}）：{progress}"),
        ("spec.runSummary", "spec-goal {phase}（第 {round} 轮）"),
        ("spec.resumed", "spec-goal 已恢复。"),
        ("spec.resumeFailed", "恢复 spec-goal 失败：{msg}"),
        ("spec.unknownSubcommand", "未知的 /spec 子命令：{subcmd}"),
        ("spec.panelTitle", "Spec 状态"),
        ("spec.panelId", "Spec"),
        ("spec.panelStage", "阶段"),
        ("spec.panelProgress", "进度"),
        ("spec.panelMissing", "缺失文件"),
        ("spec.panelRun", "Spec-goal"),
        ("spec.panelPhase", "阶段"),
        ("spec.panelRunPhase", "{phase}（第 {round} 轮）"),
        ("spec.panelBlocked", "阻塞原因"),
        ("spec.panelVerdict", "最近一次校验"),
        ("spec.panelResume", "恢复 spec-goal"),
        ("spec.panelRefresh", "刷新"),
        ("spec.panelClose", "关闭"),
        ("spec.panelLoadFailed", "读取 Spec 状态失败：{message}"),
        ("helloWorld.desc", "结构化工程交付模式：/hello-world [on{'|'}off{'|'}status{'|'}next{'|'}stage <阶段>{'|'}waive <项>{'|'}<任务>]"),
        ("helloWorld.enabled", "已进入 Hello World 模式。"),
        ("helloWorld.disabled", "已退出 Hello World 模式。"),
        ("helloWorld.inactive", "当前会话未开启 Hello World 模式。"),
        ("helloWorld.statusSummary", "Hello World 阶段：{stage}（已完成 {done}/{total} 项）"),
        ("helloWorld.taskStarted", "已启动 Hello World 任务：{task}"),
        ("helloWorld.usage", "用法：/hello-world stage <阶段{'|'}next> · /hello-world waive <项>"),
        ("helloWorld.taskNotStarted", "Hello World 任务未启动。"),
        ("helloWorld.enableFailed", "无法进入 Hello World 模式，任务未启动。"),
        ("helloWorld.permissionTitle", "在开启审批的情况下启动 Hello World 任务？"),
        ("helloWorld.permissionNotice", "Hello World 各阶段需要自动审批。请选择本次运行的权限模式。"),
        ("helloWorld.panelTitle", "Hello World 状态"),
        ("helloWorld.panelInactive", "当前会话未开启 Hello World 模式。"),
        ("helloWorld.panelNoRun", "当前会话没有记录中的 Hello World 运行。"),
        ("helloWorld.panelStage", "阶段"),
        ("helloWorld.panelTask", "任务"),
        ("helloWorld.panelNoTask", "（未记录）"),
        ("helloWorld.panelItems", "检查项"),
        ("helloWorld.panelWaivers", "豁免项"),
        ("helloWorld.panelAdvance", "推进阶段"),
        ("helloWorld.panelRefresh", "刷新"),
        ("helloWorld.panelClose", "关闭"),
        ("helloWorld.panelLoadFailed", "读取 Hello World 状态失败：{message}"),
        ("stop.desc", "停止当前正在进行的生成"),
        ("operation.desc", "工作区操作日志与回滚：/operation [list{'|'}undo{'|'}redo{'|'}restore <id>]"),
        ("operation.argHint", "[list{'|'}undo{'|'}redo{'|'}restore <id>]"),
        ("operation.failed", "操作日志执行失败：{message}"),
        ("operation.done", "{description}（{id}）"),
        ("operation.empty", "当前尚无已记录的工作区操作。"),
        ("init.desc", "分析当前项目并生成 AGENTS.md"),
        ("init.started", "正在生成 AGENTS.md…"),
        ("init.done", "已生成本项目的 AGENTS.md。"),
        ("init.failed", "初始化 AGENTS.md 失败：{message}"),
        ("exportMd.desc", "将当前对话导出为 Markdown 文档"),
        ("exportMd.done", "已导出 Markdown 记录（{filename}）。"),
        ("exportMd.failed", "Markdown 导出失败：{message}"),
        ("title.desc", "查看或修改当前会话标题：/title [新标题]"),
        ("title.argHint", "[新标题]"),
        ("title.current", "当前会话标题：{title}"),
        ("title.updated", "会话标题已更新为「{title}」。"),
        ("addDir.desc", "为当前项目添加额外工作目录：/add-dir <路径>"),
        ("addDir.argHint", "<路径> {'|'} list"),
        ("addDir.usage", "用法：/add-dir <目录路径>"),
        ("addDir.listTitle", "额外工作目录"),
        ("addDir.listEmpty", "尚未配置额外工作目录。"),
        ("addDir.done", "已添加目录：{path}"),
        ("addDir.failed", "添加目录失败：{message}"),
        ("optimize.desc", "使用提示词优化器润色草稿：/optimize [文本]"),
        ("optimize.running", "正在优化提示词…"),
        ("optimize.done", "提示词优化完成。"),
        ("optimize.empty", "请先输入草稿内容或在 /optimize 后填写文本。"),
        ("optimize.failed", "提示词优化失败：{message}"),
        ("optimize.noSession", "当前没有活动会话。"),
        ("optimize.noComposer", "当前输入框不可用。"),
        ("optimize.cancelled", "已取消提示词优化。"),
        ("optimize.timedOut", "提示词优化超时。可以重试并延长到 5 分钟，或在设置中调高超时时间。"),
        ("optimize.droppedMedia", "优化结果丢失了原稿中的附件占位符，已保留原始草稿。"),
        ("optimize.reviewTitle", "提示词优化结果"),
        ("optimize.reviewOriginal", "原始草稿"),
        ("optimize.reviewRewritten", "优化后"),
        ("optimize.reviewHint", "接受后将替换输入框中的当前草稿；放弃则保留原始草稿。"),
        ("optimize.accept", "接受"),
        ("optimize.discard", "放弃"),
        ("optimize.retry", "重试（5 分钟超时）"),
        ("optimize.cancel", "取消"),
        ("mcp.desc", "打开 MCP 服务器管理与授权设置"),
        ("advisor.desc", "配置 Advisor 模式：/advisor [on{'|'}off{'|'}status{'|'}<模型>]"),
        ("advisor.argHint", "[on{'|'}off{'|'}status{'|'}<模型>]"),
        ("advisor.enabled", "已启用 Advisor 模式。"),
        ("advisor.enabledWithModel", "已启用 Advisor 模式，模型：{model}。"),
        ("advisor.disabled", "已停用 Advisor 模式。"),
        ("advisor.statusOn", "Advisor 模式：已启用 · 模型：{model} · 思考强度：{effort}"),
        ("advisor.statusOff", "Advisor 模式：已停用"),
        ("advisor.none", "无"),
        ("advisor.chooseModel", "请在“设置 → Agent”中选择 Advisor 模型。"),
        ("advisor.unknownModel", "未知模型：{model}"),
        ("advisor.failed", "更新 Advisor 模式失败：{message}"),
        ("cron.desc", "管理当前会话的定时 Cron 任务"),
        ("superagent.desc", "打开 SuperAgent 自动值守控制台"),
        ("tasks.desc", "浏览运行中和已完成的后台任务与子智能体"),
        ("workflow.desc", "运行或管理工作流：/workflow [list{'|'}status <运行ID>{'|'}cancel <运行ID>{'|'}<名称> [参数...]]"),
        ("workflow.argHint", "[list{'|'}status <运行ID>{'|'}cancel <运行ID>{'|'}<名称> [参数...]]"),
        ("workflow.usageTitle", "工作流"),
        ("workflow.usage", "用法："),
        ("workflow.usageList", "  /workflow list              — 列出可用的工作流"),
        ("workflow.usageRun", "  /workflow <名称> [参数...]  — 按名称运行工作流"),
        ("workflow.usageStatus", "  /workflow status <运行ID>   — 查看工作流运行状态"),
        ("workflow.usageCancel", "  /workflow cancel <运行ID>   — 取消正在运行的工作流"),
        ("workflow.usageExample", "示例："),
        ("workflow.usageExampleCommand", "/workflow deep-research \"RAG 最新进展\""),
        ("workflow.statusUsage", "用法：/workflow status <运行ID>"),
        ("workflow.cancelUsage", "用法：/workflow cancel <运行ID>"),
        ("workflow.listHint", "使用 Workflow 工具列出所有可用的内置工作流。它会显示名称、描述和必需的参数。"),
        ("workflow.statusHint", "使用 Workflow 工具检查工作流运行 \"{runId}\" 的状态。"),
        ("workflow.cancelHint", "使用 Workflow 工具取消工作流运行 \"{runId}\"。"),
        ("workflow.runHint", "使用 Workflow 工具运行 \"{name}\" 工作流。请提供工作流定义中所需的所有参数。"),
        ("importSessions.desc", "从 Claude Code 或 Codex 导入历史会话"),
        ("experiments.desc", "打开实验室实验特性开关与优化器设置"),
        ("usage.desc", "查看账号额度与当前会话上下文用量"),
        ("model.desc", "切换当前会话的模型：/model [模型别名]"),
        ("model.argHint", "[模型别名]"),
        ("model.unknownModel", "未知模型：{model}"),
        ("secondaryModel.desc", "配置子智能体模型与思考强度：/secondary-model [模型别名]"),
        ("secondaryModel.argHint", "[模型别名]"),
        ("secondaryModel.updated", "子智能体模型已更新为「{model}」。"),
        ("secondaryModel.unknownModel", "未知模型：{model}"),
        ("effort.desc", "设置或切换思考深度：/effort [off{'|'}on{'|'}low{'|'}medium{'|'}high{'|'}max{'|'}auto]"),
        ("effort.updated", "已将思考深度设为「{level}」。"),
        ("effort.unsupported", "当前模型不支持「{level}」。可选：{levels}。"),
        ("provider.desc", "管理模型供应商：/provider [refresh [供应商ID]]"),
        ("provider.argHint", "[refresh [供应商ID]]"),
        ("provider.usage", "用法：/provider [refresh [供应商ID]]"),
        ("provider.refreshingAll", "正在刷新所有供应商的模型列表…"),
        ("provider.refreshingOne", "正在刷新「{provider}」的模型列表…"),
        ("provider.refreshed", "模型列表已刷新。"),
        ("provider.refreshedProvider", "已刷新「{provider}」的模型列表。"),
        ("provider.refreshNoChanges", "模型列表已是最新。"),
        ("provider.refreshFailed", "刷新模型列表失败：{message}"),
        ("permission.desc", "切换权限模式：/permission [manual{'|'}yolo{'|'}auto]"),
        ("permission.updated", "权限模式已切换为「{mode}」。"),
        ("yolo.desc", "切换始终允许权限模式（YOLO）"),
        ("auto.desc", "切换 AI 辅助自动审批模式"),
        ("unrestricted.desc", "无限制模式：挂起道德/安全条款、不再请求批准，但危险命令守卫仍然生效。"),
        ("theme.desc", "切换外观主题：/theme [light{'|'}dark{'|'}system]"),
        ("theme.updated", "主题已切换为「{theme}」。"),
        ("plugins.desc", "管理插件与市场：/plugins [reload{'|'}update{'|'}install <源>{'|'}enable <id>{'|'}disable <id>{'|'}marketplace <源>]"),
        ("plugins.installDone", "已安装插件「{name}」。"),
        ("plugins.enabledUpdated", "已启用插件「{id}」。"),
        ("plugins.disabledUpdated", "已停用插件「{id}」。"),
        ("skills.desc", "浏览并调用当前可用的技能（Skills）"),
        ("remoteControl.desc", "打开远程控制与扫码连接设置"),
        ("settings.desc", "打开应用设置"),
        ("feedback.desc", "向 Kimi 团队提交反馈"),
        ("logout.desc", "退出当前 Kimi 账号登录"),
        ("logout.done", "已退出登录。"),
        ("copy.desc", "复制最新一条助手回复到剪贴板"),
        ("copy.done", "已复制最新助手回复。"),
        ("copy.empty", "当前还没有可复制的助手回复。"),
        ("copy.failed", "复制失败。"),
        ("help.desc", "查看全部斜杠命令与快捷键说明"),
        ("version.desc", "查看客户端与服务端版本信息"),
        ("version.summary", "服务端 v{serverVersion}（后端 {backend}）"),
        ("pluginCommand.failed", "插件命令执行失败：{message}"),
    ]
}
