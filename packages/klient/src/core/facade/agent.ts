/**
 * The agent facade — one `session.agent(id)` handle over the agent-scope
 * services the wire exposes. Turn-driving calls (prompt / steer / cancel),
 * skill activation, permission mode, and commands go straight to their domain
 * services, as do shell commands, model, usage, plan, and task calls;
 * `getContext` merges two reads client-side. Prompt streaming is
 * NOT on this interface: it flows through the agent's `events` hub
 * (`turn.*`, `assistant.delta`, `tool.call.*`, `prompt.completed`, …).
 */

import type { IAgentCommandService } from '@moonshot-ai/agent-core-v2/agent/command/agentCommand';
import type { IAgentMcpService } from '@moonshot-ai/agent-core-v2/features/mcp/agent/mcp';
import type { IAgentFullCompactionService } from '@moonshot-ai/agent-core-v2/features/compaction/fullCompaction';
import type { IAgentEnvironmentBindingService } from '@moonshot-ai/agent-core-v2/agent/environmentBinding/environmentBinding';

import type { ISessionTokenCountingService } from '@moonshot-ai/agent-core-v2/features/tokenCounting/session/sessionTokenCounting';
import type { IAgentPlanService } from '@moonshot-ai/agent-core-v2/features/plan/plan';
import type { IAgentOperationService } from '@moonshot-ai/agent-core-v2/features/operationLog/operationService';
import type { IAgentProfileService } from '@moonshot-ai/agent-core-v2/agent/profile/profile';
import type { IAgentShellCommandService } from '@moonshot-ai/agent-core-v2/agent/shellCommand/shellCommand';
import type { IAgentSkillService } from '@moonshot-ai/agent-core-v2/features/skill/skillService';
import type { IAgentTaskService } from '@moonshot-ai/agent-core-v2/features/task/agent/task';
import type { IAgentContextMemoryService } from '@moonshot-ai/agent-core-v2/agent/contextMemory/contextMemory';
import type { ISessionUsageService } from '@moonshot-ai/agent-core-v2/features/usage/session/sessionUsage';
import type { ContentPart } from '@moonshot-ai/agent-core-v2';
import type { PermissionMode } from '@moonshot-ai/agent-core-v2/agent/permissionPolicy/types';

import type { ScopeRef } from '../channel.js';
import type { ScopedCaller } from './session.js';

// Wire-type aliases derived through the engine service interfaces (keeps
// klient free of protocol-package imports).
export type PromptSubmitAck = {
  readonly prompt_id: string;
  readonly submitted: true;
  readonly accepted_as: 'turn' | 'steer' | 'queue';
  readonly steered?: boolean;
};
export type PromptLaunchResult = PromptSubmitAck;
export type AgentSteerEntry = {
  readonly role: 'user';
  readonly content: readonly ContentPart[];
  readonly attributes: {
    readonly origin: { readonly kind: 'user' };
    readonly promptId?: string;
  };
};
export type PromptWithSkillsInput = Parameters<IAgentSkillService['promptWithSkills']>[0];
export type PromptWithSkillsResult = Awaited<ReturnType<IAgentSkillService['promptWithSkills']>>;
export type AgentCompactResult = ReturnType<IAgentFullCompactionService['submitManual']>;
export type SteerResult = PromptWithSkillsResult;
export type ShellCommandResult = Awaited<ReturnType<IAgentShellCommandService['run']>>;
export type SetModelResult = Awaited<ReturnType<IAgentProfileService['setModel']>>;
export type ThinkingLevel = ReturnType<IAgentProfileService['getEffectiveThinkingLevel']>;
export type UsageStatus = Awaited<ReturnType<ISessionUsageService['status']>>;
export type AgentContextData = {
  history: ReturnType<IAgentContextMemoryService['get']>;
  tokenCount: ReturnType<ISessionTokenCountingService['statusSize']>;
};
export type AgentCommandInfo = Awaited<ReturnType<IAgentCommandService['list']>>[number];
export type EnvironmentBinding = IAgentEnvironmentBindingService['current'];
export type PlanData = Awaited<ReturnType<IAgentPlanService['status']>>;
export type OperationRecord = Awaited<ReturnType<IAgentOperationService['listOperations']>>[number];
export type AgentTaskInfo = Awaited<ReturnType<IAgentTaskService['list']>>[number];
export type McpServerEntry = ReturnType<IAgentMcpService['list']>[number];

export interface AgentFacade {
  prompt(input: {
    input: readonly ContentPart[];
    promptId?: string;
    rejectIfBusy?: boolean;
  }): Promise<PromptSubmitAck>;
  /**
   * Submit one prompt with one or more skill activations bundled into the
   * same user message: the skills are validated up front (an unknown name or
   * an empty list rejects the whole submission), rendered ahead of the
   * caller's parts in the same turn, and the bundle undoes as a single
   * anchor. Resolves with the submitted bundle's queue identity (`prompt_id`
   * / `created_at` / `state`), plus `turn_id` once launched — `state` is
   * `queued` when the submission queued behind a running turn.
   */
  promptWithSkills(input: PromptWithSkillsInput): Promise<PromptWithSkillsResult>;
  steer(input: { input: readonly ContentPart[]; promptId?: string }): Promise<SteerResult>;
  /**
   * Activate a skill as a user-slash activation: the engine renders the skill
   * prompt and drives it as a normal turn (same settlement/event flow as
   * `prompt`). Resolves with the launched turn id; rejects when the skill is
   * unknown or the agent is busy.
   */
  activateSkill(input: {
    name: string;
    path?: string;
    args?: string;
    promptId?: string;
  }): Promise<PromptWithSkillsResult>;
  cancel(input?: { turnId?: number; promptId?: string }): Promise<void>;
  runShellCommand(input: { command: string; commandId?: string }): Promise<ShellCommandResult>;
  cancelShellCommand(input: { commandId: string }): Promise<void>;
  getModel(): Promise<string>;
  setModel(model: string): Promise<SetModelResult>;
  getThinking(): Promise<ThinkingLevel>;
  setThinking(level: string): Promise<void>;
  setPersistent(enabled: boolean): Promise<void>;
  setPermission(mode: PermissionMode): Promise<void>;
  getUsage(): Promise<UsageStatus>;
  getContext(): Promise<AgentContextData>;
  listCommands(): Promise<readonly AgentCommandInfo[]>;
  runCommand(input: { name: string; args?: string }): Promise<void>;
  getEnvironment(): Promise<EnvironmentBinding>;
  getPlan(): Promise<PlanData>;
  enterPlan(): Promise<void>;
  clearPlan(): Promise<void>;
  listOperations(limit?: number): Promise<readonly OperationRecord[]>;
  undoOperation(): Promise<OperationRecord>;
  redoOperation(): Promise<OperationRecord>;
  restoreOperation(targetId: string): Promise<OperationRecord>;
  cancelPlan(input?: { id?: string }): Promise<void>;
  getTasks(input?: { activeOnly?: boolean; limit?: number }): Promise<readonly AgentTaskInfo[]>;
  stopTask(input: { taskId: string; reason?: string }): Promise<void>;
  getTaskOutput(input: { taskId: string; tail?: number }): Promise<string>;
  /**
   * Session-merged MCP server entries (workspace set + ephemeral session
   * overlay). This is a live snapshot, so entries may still be pending while
   * the initial connection attempt runs.
   */
  getMcpServers(): Promise<readonly McpServerEntry[]>;
  compact(input?: { promptId?: string; instruction?: string }): Promise<AgentCompactResult>;
}

export function createAgentFacade(call: ScopedCaller, scope: ScopeRef): AgentFacade {
  return {
    prompt: (input) =>
      call(scope, 'agentLoopService', 'submit', [input]) as Promise<PromptSubmitAck>,
    promptWithSkills: (input) =>
      call(scope, 'agentSkillService', 'promptWithSkills', [
        input,
      ]) as Promise<PromptWithSkillsResult>,
    steer: (input) => {
      const entry: AgentSteerEntry = {
        role: 'user',
        content: input.input,
        attributes: {
          origin: { kind: 'user' },
          ...(input.promptId === undefined ? {} : { promptId: input.promptId }),
        },
      };
      return call(scope, 'agentLoopService', 'notifyClient', [entry]) as Promise<SteerResult>;
    },
    activateSkill: (input) =>
      call(scope, 'agentSkillService', 'activate', [input]) as Promise<PromptWithSkillsResult>,
    cancel: (input) =>
      (input?.promptId === undefined
        ? call(
            scope,
            'agentLoopService',
            'cancelFromUser',
            input?.turnId === undefined ? [] : [input.turnId],
          )
        : call(scope, 'agentLoopService', 'cancelPrompt', [input.promptId])) as Promise<void>,
    runShellCommand: (input) =>
      call(scope, 'agentShellCommandService', 'run', [input]) as Promise<ShellCommandResult>,
    cancelShellCommand: (input) =>
      call(scope, 'agentShellCommandService', 'cancel', [input.commandId]) as Promise<void>,
    getModel: () => call(scope, 'agentProfileService', 'getModel', []) as Promise<string>,
    setModel: (model) =>
      call(scope, 'agentProfileService', 'setModel', [model]) as Promise<SetModelResult>,
    getThinking: () =>
      call(scope, 'agentProfileService', 'getEffectiveThinkingLevel', []) as Promise<ThinkingLevel>,
    setThinking: (level) =>
      call(scope, 'agentProfileService', 'setThinking', [level]) as Promise<void>,
    setPersistent: (enabled) =>
      call(scope, 'agentProfileService', 'setPersistent', [enabled]) as Promise<void>,
    setPermission: (mode) =>
      call(scope, 'agentPermissionModeService', 'setModeAndBroadcast', [mode]) as Promise<void>,
    getUsage: () => call(scope, 'agentUsageService', 'status', []) as Promise<UsageStatus>,
    getContext: async () => {
      const [history, tokenCount] = await Promise.all([
        call(scope, 'agentContextMemoryService', 'get', []),
        call(scope, 'agentTokenCountingService', 'statusSize', []),
      ]);
      return { history, tokenCount } as AgentContextData;
    },
    listCommands: () =>
      call(scope, 'agentCommandService', 'list', []) as Promise<readonly AgentCommandInfo[]>,
    runCommand: (input) =>
      // Same `[undefined]` → `[null]` wire hazard as `cancel`: the engine's
      // `args = ''` default only applies to a missing arg.
      call(
        scope,
        'agentCommandService',
        'run',
        input.args === undefined ? [input.name] : [input.name, input.args],
      ) as Promise<void>,
    getEnvironment: () =>
      call(scope, 'agentEnvironmentBindingService', 'current', []) as Promise<EnvironmentBinding>,
    getPlan: () => call(scope, 'agentPlanService', 'status', []) as Promise<PlanData>,
    enterPlan: () => call(scope, 'agentPlanService', 'enter', []) as Promise<void>,
    clearPlan: () => call(scope, 'agentPlanService', 'clear', []) as Promise<void>,
    listOperations: (limit) =>
      call(scope, 'agentOperationService', 'listOperations', [limit]) as Promise<
        readonly OperationRecord[]
      >,
    undoOperation: () =>
      call(scope, 'agentOperationService', 'undoOperation', []) as Promise<OperationRecord>,
    redoOperation: () =>
      call(scope, 'agentOperationService', 'redoOperation', []) as Promise<OperationRecord>,
    restoreOperation: (targetId) =>
      call(scope, 'agentOperationService', 'restoreOperation', [targetId]) as Promise<OperationRecord>,
    cancelPlan: (input) => call(scope, 'agentPlanService', 'cancel', [input?.id]) as Promise<void>,
    getTasks: (input) =>
      call(scope, 'agentTaskService', 'list', [
        input?.activeOnly ?? false,
        input?.limit,
      ]) as Promise<readonly AgentTaskInfo[]>,
    stopTask: async (input) => {
      if (input.reason === undefined) {
        await call(scope, 'agentTaskService', 'stopByUser', [input.taskId]);
        return;
      }
      await call(scope, 'agentTaskService', 'stop', [input.taskId, input.reason]);
    },
    getTaskOutput: (input) =>
      call(scope, 'agentTaskService', 'readOutput', [input.taskId, input.tail]) as Promise<string>,
    getMcpServers: () =>
      call(scope, 'agentMcpService', 'list', []) as Promise<readonly McpServerEntry[]>,
    compact: (input) =>
      call(scope, 'agentFullCompactionService', 'submitManual', [
        { promptId: input?.promptId, instruction: input?.instruction },
      ]) as Promise<AgentCompactResult>,
  };
}
