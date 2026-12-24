import { changeNotifierSnapshotKey } from '#/agent/changeNotifier/changeNotifierOps';
import { contextMemoryKey } from '#/agent/contextMemory/contextOps';
import {
  fullCompactionKey,
  fullCompactionWireRangesKey,
} from '#/features/compaction/compactionOps';
import { interruptionReminderKey } from '#/features/interruptionReminder/interruptionReminderOps';
import { llmRequestTraceKey } from '#/agent/loop/llmRequestOps';
import { loopHiddenReadMediaCallIdsKey } from '#/agent/loop/mediaPolicy';
import { turnKey } from '#/agent/loop/turnOps';
import { toolSelectKey } from '#/features/toolSelect/toolSelectOps';
import { mcpDiscoveryKey } from '#/features/mcp/agent/mcpDiscoveryOps';
import { mcpFailureKey } from '#/features/mcp/agent/mcpFailureOps';
import { mediaBudgetDroppedKey } from '#/agent/media/mediaResolverService';
import { microCompactionKey } from '#/agent/microCompaction/microCompactionOps';
import {
  permissionModeConfiguredKey,
  permissionModeKey,
} from '#/agent/permissionMode/permissionModeOps';
import { permissionRulesKey } from '#/agent/permissionRules/permissionRulesOps';
import { pluginSessionStartSnapshotKey } from '#/features/plugin/agent/agentPluginOps';
import {
  profileActiveToolsKey,
  profileFrozenSkillListingKey,
  profileKey,
} from '#/agent/profile/profileOps';
import { environmentBindingKey } from '#/agent/environmentBinding/environmentBindingOps';
import { workdirMoveStateKey } from '#/features/worktree/agent/workdirMoveOps';
import { taskKey } from '#/features/task/agent/taskOps';
import { taskNotificationDeliveryKey } from '#/features/task/agent/taskService';
import { userToolKey } from '#/agent/userTool/userToolOps';
import { autoReviewAncestryKey, autoReviewCallDecisionsKey } from '#/features/autoReview/autoReviewEvents';
import { fileHistoryKey } from '#/features/fileHistory/fileHistoryOps';
import { helloWorldKey, helloWorldRunKey } from '#/features/helloWorld/helloWorldOps';
import { planKey } from '#/features/plan/planOps';
import { specRunKey } from '#/features/spec/run/specRunOps';
import { specKey } from '#/features/spec/specOps';
import { superAgentModeKey } from '#/features/superAgent/mode/superAgentModeOps';
import { swarmKey } from '#/features/swarm/swarmOps';
import { towerKey, towerOwnerKey } from '#/features/tower/towerOps';
import type { ReplayableStateKey } from '#/state/state';

export const BUILTIN_REPLAYABLE_STATE_KEYS: readonly ReplayableStateKey<any>[] = [
  contextMemoryKey,
  fullCompactionKey,
  fullCompactionWireRangesKey,
  interruptionReminderKey,
  llmRequestTraceKey,
  loopHiddenReadMediaCallIdsKey,
  turnKey,
  toolSelectKey,
  mcpDiscoveryKey,
  mcpFailureKey,
  mediaBudgetDroppedKey,
  microCompactionKey,
  permissionModeKey,
  permissionModeConfiguredKey,
  permissionRulesKey,
  pluginSessionStartSnapshotKey,
  changeNotifierSnapshotKey,
  profileKey,
  profileActiveToolsKey,
  profileFrozenSkillListingKey,
  environmentBindingKey,
  workdirMoveStateKey,
  taskKey,
  taskNotificationDeliveryKey,
  userToolKey,
  autoReviewAncestryKey,
  autoReviewCallDecisionsKey,
  fileHistoryKey,
  planKey,
  specKey,
  specRunKey,
  swarmKey,
  helloWorldKey,
  helloWorldRunKey,
  towerKey,
  towerOwnerKey,
  superAgentModeKey,
];
