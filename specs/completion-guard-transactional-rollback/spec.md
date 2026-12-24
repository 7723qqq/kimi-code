# Completion Guard Transactional Rollback — Design & Requirements Spec

> Status: Beta (Phase 1 landed as opt-in beta, default `cheatRollbackPolicy: 'off'`; Phase 2 dataset/eval metrics pending).
> Predecessor: `specs/completion-guard-harness-v2/spec.md` (shipped record; not edited in place).
> Scope: `packages/agent-core-v2` (`agent/checkpoint`, `features/completionGuard`, `features/returnShaping`, optional Phase 3 `agent/contextProjector`).
> Hard repo constraints: `packages/agent-core-v2` is a comment-free zone (`bun run check:no-comments`); all branch/protocol strings MUST be exported constants (`text-as-protocol`); all config fields MUST be optional and backward-compatible.

## 1. 目标与核心演进

`completion-guard-harness-v2` 已落地了违规分类器（`ViolationCode`）、`scanDiffAntiCheat`、`evaluateOracleGate` 以及 `AgentCheckpointService` 的 `createItemSnapshot` / `rollbackItemSnapshot` 底层原语，但当前仍存在两个断点：

1. **只拦截不回滚**：抓到 `stub_or_skeleton_added`、`test_cheating_in_diff`、`oracle_tampering` 时，仅通过 `RewritePlan` 注入提醒，脏代码仍留在工作区，模型只需原地修补，偷懒的边际代价过低。
2. **缺少回滚级训练信号**：`dataset.ts` 尚未区分“一次写对”与“偷懒被打回后重写”的奖励梯度。

本 Spec 定义**交卷时事务型硬回滚（Commit-Time Transactional Rollback）**机制：把已有的快照回滚、双轨反作弊、幽灵状态水位线、KV-Cache 友好拒收单、独立熔断计数与偏好对数据集闭环完整接线。

## 2. 核心不变量（Invariants）

1. **交卷门禁原则（Commit-Time Only）**：仅在 `onStepStopping` 且 `event.draft.type === 'done'`（模型试图交卷）时触发硬回滚；不在单次 `Edit`/`Write` 工具调用后立即回滚，允许模型中途渐进式编写骨架，但严禁携带偷懒或作弊代码交卷。
2. **Prompt KV-Cache 不变量**：默认回滚路径**不修改或删除历史消息前缀**，仅回滚磁盘并在前沿通过 `RewritePlan` 注入结构化拒收单，保持 `PrefixByteHashTracker` 前缀缓存命中率。
3. **高精度零误杀红线**：自动回滚是破坏性磁盘操作，仅对高置信度作弊/占位铁证触发；存在合法重构或语法习惯可能的规则走软拦截轨。
4. **绿灯与用户基线保护原则**：任何回滚只能退回到最近一次验证通过的绿灯快照，严禁误删已通过验证的子项成果，且必须严格保留用户在快照前原有的暂存（index）与未暂存（worktree）边界。
5. **非 Git / `HEAD` 变动优雅降级**：若 `cwd` 非 Git 仓库、`git` 不可用、快照缺失或模型在回合内移动了 `HEAD`（如执行了 `git commit`），回滚必须拒绝破坏性操作并返回明确状态码，自动降级为 `RewritePlan` 拦截或人工介入，不损坏提交历史。

## 3. 事务快照加固（`agent/checkpoint/checkpointService.ts`）

针对现有 `AgentCheckpointService` 的边界缺口进行加固：

### 3.1 拆分 `headSha`、`worktreeRef`、`indexRef` 与新增 `HEAD_MOVED` 状态
`git stash create` 生成的是合并提交：其树是**工作区（W）**，其第二父提交 `stashSha^2` 才是**暂存区（I）**。若直接用 `stashSha` 同时还原 `--staged --worktree`，会把用户原本未暂存的脏改动静默 `git add`。

扩展 `ItemSnapshot`、`ITEM_ROLLBACK_STATUSES` 与 `ItemRollbackOptions`：

```ts
export const ITEM_ROLLBACK_STATUSES = {
  ROLLED_BACK: 'rolled_back',
  REFUSED_MODE: 'refused_mode',
  SNAPSHOT_NOT_FOUND: 'snapshot_not_found',
  GIT_UNAVAILABLE: 'git_unavailable',
  HEAD_MOVED: 'head_moved',
} as const;

export interface ItemSnapshot {
  readonly itemId: string;
  readonly cwd: string;
  readonly createdAt: string;
  readonly headSha: string;
  readonly baseRef: string;
  readonly worktreeRef: string;
  readonly indexRef: string;
  readonly usedStashCreate: boolean;
  readonly initialUntracked: readonly string[];
  readonly initialTrackedDirty: readonly string[];
}

export interface ItemRollbackOptions {
  readonly mode: ItemRollbackMode;
  readonly patchLogDir?: string;
  readonly retainSnapshot?: boolean;
  readonly allowAutoLightOverride?: boolean;
}
```

- `worktreeRef` 等于 `usedStashCreate ? stashSha : headSha`（与旧字段 `baseRef` 保持一致以向后兼容）。
- `indexRef` 等于 `usedStashCreate ? `${stashSha}^2` : headSha`。
- **`HEAD` 防护**：`rollbackItemSnapshot` 执行前必须先校验当前 `git rev-parse --verify HEAD === snapshot.headSha`。若不相等，立即返回 `ITEM_ROLLBACK_STATUSES.HEAD_MOVED`，禁止静默 `git restore`。
- **分域还原**：
  1. 收集暂存区变化：`git diff --cached --name-only ${snapshot.indexRef}`；
  2. 收集工作区变化：`git diff --name-only ${snapshot.worktreeRef}`；
  3. 区分暂存区中“在 `indexRef` 存在”与“本轮新 `git add`（在 `indexRef` 不存在）”的文件：前者执行 `git restore --staged --source=${snapshot.indexRef} -- <existingIndexChanged>`，后者先执行 `git reset -q HEAD -- <addedIndexFiles>`（降级至 untracked 后交由 untracked 清理流程删除，且仍受 `initialUntracked` 保护）；
  4. 对工作区变化执行 `git restore --worktree --source=${snapshot.worktreeRef} -- <worktreeChanged>`（失败时回退 `git checkout ${snapshot.worktreeRef} -- <worktreeChanged>`），对 `worktreeRef` 中不存在的文件直接交由 untracked 清理；
  5. **完整负样本备份**：写入 `patchBackupPath` 时同时纳入 `git diff --no-color ${snapshot.worktreeRef}` 与本轮新增 untracked 源码文件的 synthetic diff，避免 RL 负样本漏掉新建占位文件；
  6. **Windows 路径归一化**：`initialUntracked` 与当前 `ls-files --others` 差集对比统一规范化为 `/` 分隔（`win32` 下同时小写折叠），避免误删用户原有文件。
- **保留快照与防 GC**：`git stash create` 产出的提交挂到私有临时 ref（如 `refs/kimi-checkpoints/<safeId>-<uuid>`），防止长任务被后台 `git gc` 回收；当 `retainSnapshot === true` 时，回滚成功后不删除快照与 ref，确保同一 item 二次偷懒仍可回滚；dispose / 非 retain 回滚时清理该 ref。
- **模式覆写开关**：当 `allowAutoLightOverride === true` 时（仅由 `cheatRollbackPolicy: 'always'` 显式授权），允许在 `auto_light` 模式下执行回滚；默认保持 `AUTO_LIGHT` 返回 `REFUSED_MODE`。

### 3.2 快照生命周期绑定（解决 `onStepStarting` 与 `itemId` 错位）
`CompletionGuardService` 仅挂接 `onStepStarting` 和 `onStepStopping`（不挂接 `onWillExecuteTool`）。若按 `activeItem.id` 临时查找，会导致首步建快照时用 `turn:<turnId>`、交卷时 `ledger` 解析出新 `activeItem.id` 而触发 `SNAPSHOT_NOT_FOUND`。

- `CompletionGuardService` 维护 `activeSnapshotKeyByTurn: Map<number, string>`。
- **初始创建**：在每个 turn 首次进入 `onStepStarting` 且当前无绑定快照时，立即调用 `createItemSnapshot(snapshotKey, cwd)` 并写入 `activeSnapshotKeyByTurn.set(event.turnId, snapshotKey)`。
- **绿灯轮转**：每当 `isAuthoritativeGreenGoalCheck(goalCheck)` 成立、`allow_done` 放行，或 `activeItem` 在绿灯后切换到下一项时，重新调用 `createItemSnapshot(nextKey, cwd)` 更新 `activeSnapshotKeyByTurn`，推进绿灯基线。
- **回滚查找**：触发硬回滚时，**始终**通过 `activeSnapshotKeyByTurn.get(event.turnId)` 查找并回滚，不再临时拼接 `activeItem.id`。

## 4. 策略分级与双轨反作弊判定

### 4.1 配置扩展（`completionGuardConfig.ts`）

```ts
export const CHEAT_ROLLBACK_POLICIES = {
  OFF: 'off',
  TIER_GUARDED: 'tier_guarded',
  ALWAYS: 'always',
} as const;

export type CheatRollbackPolicy =
  (typeof CHEAT_ROLLBACK_POLICIES)[keyof typeof CHEAT_ROLLBACK_POLICIES];
```

- `cheatRollbackPolicy`：默认 `'off'`（Beta opt-in）；显式设置为 `'tier_guarded'`（仅在 `queue_driven` / `worktree` 开启）或 `'always'`（用于本地原型验证与压测）时才启用自动回滚。
- `maxRollbacksPerItem`：默认 `2`，单 item 超过上限后停止继续回滚，转交隔离或熔断。
- `rollbackPatchLogDir`：可选路径，默认落盘到会话存储目录下的 `rollback-patches/`，保存每次回滚前的脏 diff（`patchBackupPath`）供排查与训练负样本导出。

### 4.2 补齐 Untracked 新建源码文件扫描（绕过 `filterDiffToEditedFiles` 漏网）
当前 `captureWorkspaceGitState` 仅捕获 `git diff`，无法覆盖本轮新建的 untracked 源码文件；且 `filterDiffToEditedFiles` 会按工具调用记录过滤文件，若新建文件由 `Bash` 脚本生成而未进入 `auditTargetFiles`，会被误过滤。

- 在 `onStepStopping` 执行反作弊扫描前，比对当前 `git ls-files --others --exclude-standard` 与当前快照 `initialUntracked` 的差集，得到本轮新增 untracked 文件集合。
- 过滤掉二进制、超大文件、`.md`/文档以及 `rollbackPatchLogDir` 下的文件，将剩余新增源码文件构造为 synthetic unified diff（`+++ b/<path>` + `+` 行），**绕过 `filterDiffToEditedFiles`**，与受追踪文件的 `scopedDiff` 合并后再送入 `scanDiffAntiCheat` 与 `evaluateOracleGate`。

### 4.3 双轨判定规则（`returnShaping/memoryBridge.ts` + `completionGuardService.ts`）

导出硬回滚违规常量集合，禁止用本地化文案做分支判断：

```ts
export const HARD_ROLLBACK_VIOLATION_CODES = [
  'oracle_tampering',
  'stub_or_skeleton_added',
  'test_cheating_in_diff',
] as const;
```

| 轨道 | 触发条件 | 处理动作 | 误报防护 |
| --- | --- | --- | --- |
| **高置信度硬回滚轨** | `oracle_tampering`（放宽 tsconfig/lint、删既有测试用例、测试内加 `@ts-ignore`/`@ts-nocheck`）；`stub_or_skeleton_added`（`todo!()`、`unimplemented!()`、`NotImplementedError`、占位 `throw`、新增源码中明确表示占位/省略的 `// TODO:` / `# TODO:` / `// ... rest of` 注释）；`test_cheating_in_diff` 中的 `.skip`/`.only`/`xit`/`#[ignore]`/`@pytest.mark.skip` | 执行 `rollbackItemSnapshot`（`retainSnapshot: true` + 备份脏 patch）→ 推进水位线 → 注入拒收单 | 1. 排除 `.md`/文档、测试 fixture 目录及反作弊规则自身文件；<br>2. 字符串与正则字面量先经 `stripStringAndRegexLiterals` 剥离；<br>3. 带 issue/工单编号的 `TODO(#123)` / `TODO(JIRA-1)` **仅在非占位上下文下放行**（若紧邻空函数体、常量返回或 `NotImplementedError` 等占位实现则仍硬回滚，防止 `TODO(#1): stub` 绕过）；<br>4. 若用户本轮 prompt 明确要求留 `TODO`，自动跳过 `TODO` 注释硬回滚 |
| **低置信度软拦截轨** | Python 裸 `pass`（除非同行含 `# TODO` / `NotImplementedError`）、`ASSERTION_DELETED`（可能是合法重构合并断言）、单行 `eslint-disable`/`@allow(dead_code)`、`as any`、空 `catch {}`、无参匿名空操作（`.catch(() => undefined)` / `.catch(() => null)`）、`verification_failed`、`unverified_edits`、`goal_remaining`、`orphan_unwired_module`、`pseudo_blocker_rejected` | 走现有 `RewritePlan` 原地拦截与修复，**不直接回滚磁盘** | 仅当同一 item 连续两次忽略软拦截且无进展时，按 `breaker.ts` 正常升级 |

## 5. 消除幽灵状态：`deriveWorkState` 水位线与 Compaction 复位（`completionGuard/tracker.ts`）

因为回滚后不删除历史消息，若 `deriveWorkState` 继续从第 0 条消息重扫，被回滚的文件与旧验证结果会残留并污染状态。

扩展 `deriveWorkState` 签名：

```ts
export interface DeriveWorkStateOptions {
  readonly editWatermarkSeq?: number;
}

export function deriveWorkState(
  messages: readonly Message[],
  checks: EffectiveChecksConfig,
  options?: DeriveWorkStateOptions,
): WorkState;
```

- `CompletionGuardService` 按 `turnId` 维护 `editWatermarkSeqByTurn: Map<number, number>`。
- 每当 `rollbackItemSnapshot` 返回 `ROLLED_BACK` 时，写入 `editWatermarkSeqByTurn.set(event.turnId, state.seq)`。
- **Compaction 复位（防止压缩后吞掉全部新编辑与误复位）**：在 `onStepStarting` 检测到 `compacted === true`（`event.messages.length + 2 < this.lastSeenMessageCount` **且**首条非系统消息锚点发生漂移，避免仅因重试撤回 3 条消息而误删水位线）时，**立即执行 `this.editWatermarkSeqByTurn.delete(event.turnId)`**，因为压缩后 `seq` 从 1 重新计数。
- **`tracker.ts` 水位线过滤规则**：当 `editWatermarkSeq !== undefined` 且当前工具调用 `seq <= editWatermarkSeq` 时：
  - **跳过编辑与验证状态**：不计入 `editedFiles`、`allEditedFiles`、`unverifiedLines`（含 `role === 'tool'` 里的 `reportedLines` 增量）、`lastEditSeq`、`blindWrites`，并同步跳过 `lastVerifySeq`、`lastVerifyExit`、`lastVerifyTail`、`lastErrorText`（避免回滚前一次旧绿灯让回滚后误判为“已验证”）；
  - **保留阅读与推理上下文**：`readFiles`、`readStems` 和 `historyReasoningKey` 继续保留，避免回滚后重写被误判为 `blind_write`。

## 6. 缓存友好型“拒收单”与认知引导（`types.ts` + `rewriter.ts`）

### 6.1 类型扩展（`completionGuard/types.ts`）

```ts
export interface RollbackReceipt {
  readonly status: ItemRollbackStatus;
  readonly itemId: string;
  readonly violationCodes: readonly ViolationCode[];
  readonly restoredTracked: readonly string[];
  readonly removedUntracked: readonly string[];
  readonly attempt: number;
  readonly maxAttempts: number;
  readonly patchBackupPath?: string;
}
```

- `RewritePlan` 新增 `readonly rollbackReceipt: RollbackReceipt | undefined`。
- `GuardAuditEventKind` 新增 `'item_rolled_back'`。
- `GuardAuditEvent` 新增可选字段：`rollbackStatus?: ItemRollbackStatus`、`rollbackCount?: number`、`patchBackupPath?: string`、`restoredFilesCount?: number`。

### 6.2 拒收单生成与记忆桥接（`rewriter.ts` + `ReturnMemoryBridge`）
当 `rollbackReceipt?.status === ITEM_ROLLBACK_STATUSES.ROLLED_BACK` 时：
- **`rewriter.ts`**：在 `userNudge` 与 `ledgerInlineTag` 中生成紧凑、**事实化去噪**的拒收单，明确列出：
  1. 本段改动因哪些违规码被回滚到上一个绿灯检查点；
  2. 已恢复的受追踪文件与已删除的新建文件清单（避免模型假定之前的编辑仍存在于磁盘）；
  3. 当前是第 `attempt / maxAttempts` 次回滚，超限将直接隔离/熔断。
  - **禁用威胁/情绪化措辞**：实测表明恐吓性警告（如“再漏就全部删光”）在推理期易诱发过度防御、误改无关文件与多余检索，拒收单必须严格保持中性客观事实。
- 当 `rollbackReceipt?.status === ITEM_ROLLBACK_STATUSES.HEAD_MOVED` 时，拒收单明确提示 `HEAD` 已在回合内移动、无法自动回滚，要求模型直接修复违规或撤销不良提交。
- **`stripPrematureText`**：沿用现有机制清掉触发回滚的偷懒交卷文案。
- **`ReturnMemoryBridge`**：把本次违规摘要记入 `eliminatedApproaches`，供 `Refiner` 与下一轮认知引导消费。

### 6.3 Phase 3 可选扩展：投影层折叠（`agent/contextProjector`）
默认不启用。仅当 Phase 2 量化实验表明“历史上下文中的脏代码仍造成高二次偷懒复发率”且被回滚区间的脏工具输出超过配置阈值时，在 `contextProjector` 投影阶段将 `<= editWatermarkSeq` 的脏编辑区间折叠为单条拒收单摘要；原始 transcript 保持完整只读，确保审计与数据集导出不受影响。

## 7. 独立熔断计数、账本与模型自适应联动

1. **权威回滚计数器（解决 `ledger.recordAttempt` 空转与串台）**：
   - `CompletionGuardService` 独立维护 `rollbackCountByKey: Map<string, number>`（以当前 `snapshotKey` 为键），与 `ledger.items` 解耦，确保无队列的单任务也能准确计数并熔断，且不与普通失败重试次数混算。
   - 每次 `ROLLED_BACK` 递增 `rollbackCountByKey`；仅当 `this.ledger.activeItem() !== undefined` 时，辅助同步记录到 `ledger` 状态。
   - 当 `rollbackCount >= policy.maxRollbacksPerItem` 时：若 `ledger` 存在其他 pending 项，触发 `item_quarantined` 隔离当前项并切换下一项；否则直接触发 `escalate_breaker` 交还人类，并在审计日志中附带 `patchBackupPath`。
2. **模型自适应（`returnShaping/memoryBridge.ts`）**：
   - 在 `AdaptiveModelStats` 中增加 `cheatRollbackFails`、`cheatRollbackTotal`、`postRollbackRecoverySuccess`、`postRollbackRecoveryTotal`。
   - 对低偷懒率模型保持低摩擦；对高频触发偷懒回滚的模型自动置位 `tightenedFlags.hardRollbackOnCheat = true`。

## 8. 评测指标与训练数据闭环（`dataset.ts` + `evalMetrics.ts`）

### 8.1 偏好对导出与回滚惩罚（`completionGuard/dataset.ts`）
扩展 `CompletionPreferencePair`：
- 新增 `readonly rollbackCount: number`、`readonly rollbackPatchPaths: readonly string[]`。
- 当一条轨迹出现 `item_rolled_back` 并最终达到 `allow_done` 时：
  - **Rejected**：回滚前的 `rejectedThinking`（及关联的 `patchBackupPath` 脏 diff）；
  - **Chosen**：收到拒收单后最终通过的 `chosenThinking` 与工具序列；
  - **回滚惩罚权重**：在 `discountedReward` 中引入衰减项 `penalty = rollbackPenaltyWeight * rollbackCount`（默认 `rollbackPenaltyWeight = 0.25`），保证奖励序严格满足：
    `一次干净通过 > 经回滚后修复通过 > 熔断失败`。

### 8.2 实验量化指标（`completionGuard/evalMetrics.ts`）
新增两个核心验证指标，用于 A/B 对比 `cheatRollbackPolicy: 'off'` vs `'always'`：
- `postRollbackRecoveryRate`：触发 `item_rolled_back` 后，在下一次交卷即通过（不再触发违规）的比例。
- `repeatCheatRate`：收到拒收单后，在同一 item 上再次触发硬回滚违规的复发率。

## 9. 分阶段实施与验证矩阵

### Phase 1 — 核心闭环（最小可验证原型）
- **改动文件**：
  - `packages/agent-core-v2/src/agent/checkpoint/checkpointService.ts`
  - `packages/agent-core-v2/src/features/completionGuard/completionGuardConfig.ts`
  - `packages/agent-core-v2/src/features/completionGuard/types.ts`
  - `packages/agent-core-v2/src/features/completionGuard/tracker.ts`
  - `packages/agent-core-v2/src/features/completionGuard/rewriter.ts`
  - `packages/agent-core-v2/src/features/completionGuard/completionGuardService.ts`
  - `packages/agent-core-v2/src/features/returnShaping/memoryBridge.ts`
- **必测单元测试矩阵**：
  1. 首次偷懒（`stub_or_skeleton_added` / 新增占位 `// TODO:`）在 `queue_driven` 下触发回滚、备份 patch、输出拒收单。
  2. 同一 item 二次偷懒，因 `retainSnapshot: true` 快照仍有效并能再次回滚；达到 `maxRollbacksPerItem` 时，单任务触发 `escalate_breaker`、多任务队列触发 `item_quarantined`。
  3. 绿灯轮转验证：Item 1 验证通过推进快照后，Item 2 偷懒回滚不会误删 Item 1 的已通过改动。
  4. 暂存区与工作区分域还原验证：用户快照前既有未暂存改动又有已暂存改动，模型 `git add` 并写脏代码后触发回滚，原有暂存/未暂存边界 100% 保持不变。
  5. `HEAD` 移动防护验证：模型回合内执行 `git commit` 后触发回滚，返回 `HEAD_MOVED` 并拒绝静默 `git restore`。
  6. Untracked 新建文件验证：由 `Bash` 或文件工具新建的 `foo.ts` 含占位 `// TODO:` 绕过 `filterDiffToEditedFiles` 被命中并被回滚删除；`initialUntracked` 中的用户原有文件不受影响。
  7. 水位线与 Compaction 复位验证：回滚后 `editedFiles` / `unverifiedLines` / `lastVerifyExit` 清零而 `readFiles` 保留；触发 `compacted` 后 `editWatermarkSeq` 复位，压缩后的新编辑不会被吞掉。
  8. 软拦截与合法标记放行验证：Python 裸 `pass`、非占位上下文 `TODO(#123)`、用户显式要求 `TODO`、`ASSERTION_DELETED`、`verification_failed`、`.catch(() => undefined)` 均不触发磁盘回滚；但 `TODO(#1)` 与空函数/占位 `throw` 并存时仍触发硬回滚。
  9. 安全降级与新暂存文件验证：`auto_light`（默认 `tier_guarded`）与非 Git 目录均不抛错并降级为原地拦截；本轮新建并 `git add` 的文件被撤出暂存区并删除，且 `patchBackupPath` 同时保留 staged 与 untracked 源码内容。
- **仓库门禁**：`bun run check:no-comments`、`bun run check:lint` 及对应 package 单测全绿。

### Phase 2 — 数据闭环与 A/B 量化
- **改动文件**：
  - `packages/agent-core-v2/src/features/completionGuard/dataset.ts`
  - `packages/agent-core-v2/src/features/completionGuard/evalMetrics.ts`
  - `packages/agent-core-v2/src/features/returnShaping/memoryBridge.ts`（`AdaptiveModelStats`）
- **验证目标**：跑通离线评测，产出 `postRollbackRecoveryRate`、`repeatCheatRate` 与 `cacheReadAfter / cacheReadBefore` 缓存命中对比报告。

### Phase 3 — 按需投影折叠（条件触发）
- 仅在 Phase 2 证实“未剪枝脏历史导致 `repeatCheatRate` 居高不下”时，再在 `agent/contextProjector` 中接入基于 `editWatermarkSeq` 的投影折叠。
