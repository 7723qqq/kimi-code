import { afterEach, beforeEach, describe, expect, it, jest, type Mock } from 'bun:test';

import { DisposableStore } from '#/_base/di/lifecycle';
import { createServices, type TestInstantiationService } from '#/_base/di/test';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentPermissionGate, type ToolAuthorizationRule } from '#/agent/permissionGate/permissionGate';
import type { AgentToolDecisionContext } from '#/agent/toolExecutor/toolExecutor';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import type {
  ApprovalResponse,
  PermissionMode,
  PermissionPolicyResolution,
  PermissionPolicyResult,
  ToolAuthorizationDecision,
} from '#/agent/permissionPolicy/types';
import { IAgentScopeContext, makeAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { AgentStateService } from '#/agent/state/agentStateService';
import { IAgentToolApprovalService } from '#/agent/toolApproval/toolApproval';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type {
  BeforeExecuteDecision,
  ResolvedToolExecutionHookContext,
} from '#test/harness/legacyTypes';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAgentPlanService } from '#/features/plan/plan';
import { AgentPlanService } from '#/features/plan/planService';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { IAgentTodoService } from '#/features/todo/todoService';
import { IHostEnvironment } from '#/os/interface/hostEnvironment';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { IBlobStore } from '#/persistence/interface/blobStore';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ToolAccesses } from '#/tool/toolContract';

import type { ToolInputDisplay } from '#/tool/toolInputDisplay';
import type { ToolCall } from '#human/llm/message';

import { stubPermissionModeService } from '../../agent/permissionMode/stubs';
import {
  stubToolExecutorEvents,
  type ToolExecutorEventStubs,
} from '../../agent/toolExecutor/stubs';
import { recordingTelemetry, type TelemetryRecord } from '../../app/telemetry/stubs';
import { createFakeHostFs } from '../../tools/fixtures/fake-exec';
import { registerTestAgentWireServices } from '../../wire/stubs';
import { createReminderStub } from '../reminder/stubs';

const signal = new AbortController().signal;
const SESSION_DIR = '/session';
const PLAN_ID = 'plan-1';
const PLAN_PATH = `${SESSION_DIR}/agents/${MAIN_AGENT_ID}/plans/${PLAN_ID}.md`;

const options = [
  { label: 'Approach A', description: 'Small change.' },
  { label: 'Approach B', description: 'Larger change.' },
] as const;

type AskResult = Extract<PermissionPolicyResult, { kind: 'ask' }>;

interface ApprovalRequestRecord {
  readonly ask: AskResult;
  readonly origin: string;
}

function toolCall(name: string, args: Record<string, unknown>): ToolCall {
  return {
    type: 'function',
    id: `call_${name.toLowerCase()}`,
    name,
    arguments: JSON.stringify(args),
  };
}

function hookContext(
  toolName: string,
  input: {
    readonly args?: Record<string, unknown>;
    readonly accesses?: ToolAccesses;
    readonly display?: ToolInputDisplay;
  } = {},
): ResolvedToolExecutionHookContext {
  const args = input.args ?? {};
  const call = toolCall(toolName, args);
  return {
    turnId: 0,
    signal,
    toolCall: call,
    toolCalls: [call],
    args,
    execution: {
      accesses: input.accesses,
      display: input.display,
      approvalRule: toolName,
      execute: async () => ({ output: '' }),
    },
  };
}

function planReviewDisplay(
  input: {
    readonly plan?: string;
    readonly path?: string | undefined;
    readonly options?: readonly (typeof options)[number][] | undefined;
  } = {},
): ToolInputDisplay {
  const display: ToolInputDisplay = {
    kind: 'plan_review',
    plan: input.plan ?? '# Plan',
    preflight: { ok: true, summary: 'ready', findings: [] },
  };
  const path = 'path' in input ? input.path : PLAN_PATH;
  if (path !== undefined) {
    display.path = path;
  }
  if (input.options !== undefined) {
    display.options = input.options;
  }
  return display;
}

function mapResolution(
  resolution: PermissionPolicyResolution | undefined,
): ToolAuthorizationDecision | undefined {
  if (resolution === undefined) return undefined;
  if (resolution.kind === 'deny') {
    return { kind: 'deny', result: { output: resolution.message ?? '', isError: true } };
  }
  if (resolution.kind === 'approve') {
    return resolution.executionMetadata === undefined
      ? { kind: 'approve' }
      : { kind: 'approve', executionMetadata: resolution.executionMetadata };
  }
  if (resolution.kind !== 'result') {
    throw new Error('the review stub only resolves synthetic results, approvals and denials');
  }
  return { kind: 'deny', result: resolution.result };
}

describe('AgentPlanService plan-guard listener', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let executorEvents: ToolExecutorEventStubs;
  let permissionRan: boolean;
  let authorizationRules: ToolAuthorizationRule[];
  let records: TelemetryRecord[];
  let requests: ApprovalRequestRecord[];
  let approvalResponse: ApprovalResponse;
  let formatDenyMessage: Mock<(message: string) => string>;
  let mode: PermissionMode;
  let files: Map<string, string>;
  let nonInteractive: boolean;

  beforeEach(() => {
    disposables = new DisposableStore();
    records = [];
    requests = [];
    approvalResponse = { decision: 'approved' };
    nonInteractive = false;
    formatDenyMessage = jest.fn((message: string) => message);
    mode = 'manual';
    files = new Map();
    permissionRan = false;
    authorizationRules = [];
    executorEvents = stubToolExecutorEvents();

    const toolApproval: IAgentToolApprovalService = {
      _serviceBrand: undefined,
      resolvePermissionResolution: async () => {
        throw new Error('resolvePermissionResolution is not used by the plan-guard listener');
      },
      requestToolApproval: async (_context, ask, origin) => {
        requests.push({ ask, origin });
        if (nonInteractive) return mapResolution(ask.resolveNonInteractive?.());
        return mapResolution(ask.resolveApproval?.(approvalResponse));
      },
      formatDenyMessage: (message: string) => formatDenyMessage(message),
      formatApprovalRejectionMessage: (toolName, result) =>
        `Tool "${toolName}" was not run (${result.decision}).`,
    };

    ix = createServices(disposables, {
      additionalServices: (reg) => {
        registerTestAgentWireServices(reg, 'wire/main', MAIN_AGENT_ID);
        reg.defineInstance(
          IHostFileSystem,
          createFakeHostFs({
            mkdir: jest.fn().mockResolvedValue(undefined),
            readText: jest.fn(async (path: string) => files.get(path) ?? ''),
            writeText: jest.fn(async (path: string, content: string) => {
              files.set(path, content);
            }),
          }),
        );
        reg.definePartialInstance(ISessionContext, {
          sessionId: 'session-1',
          sessionDir: SESSION_DIR,
        });
        reg.definePartialInstance(IAgentContextMemoryService, {});
        reg.defineInstance(IAgentReminderService, createReminderStub());
        reg.defineInstance(IAgentToolExecutorService, executorEvents.executor);
        reg.definePartialInstance(IAgentToolPolicyService, { isToolActive: () => true });
        reg.defineInstance(IAgentToolApprovalService, toolApproval);
        reg.defineInstance(IAgentPermissionGate, {
          _serviceBrand: undefined,
          data: () => ({ mode, rules: [] }),
          registerAuthorization: (rule: ToolAuthorizationRule) => {
            authorizationRules.push(rule);
            return { dispose: () => {
              const index = authorizationRules.indexOf(rule);
              if (index >= 0) authorizationRules.splice(index, 1);
            } };
          },
          registerReviewer: () => ({ dispose: () => {} }),
        } as unknown as IAgentPermissionGate);
        reg.defineInstance(
          IAgentPermissionModeService,
          stubPermissionModeService(() => mode),
        );
        reg.defineInstance(ITelemetryService, recordingTelemetry(records));
        reg.defineInstance(IAgentStateService, new AgentStateService());
        reg.defineInstance(IAgentTodoService, {
          _serviceBrand: undefined,
          onDidChange: () => ({ dispose: () => {} }),
          get: () => [],
          replace: async () => {},
          clear: async () => {},
        } as unknown as IAgentTodoService);
        reg.defineInstance(IBlobStore, {
          _serviceBrand: undefined,
          put: async () => {},
          putStream: async () => {},
          get: async () => undefined,
          getStream: async function* () {},
          has: async () => false,
          delete: async () => {},
          list: async () => [],
        } as unknown as IBlobStore);
        reg.defineInstance(IHostEnvironment, {
          _serviceBrand: undefined,
          osKind: 'linux',
          osArch: 'x64',
          osVersion: 'test',
          shellName: 'bash',
          shellPath: '/bin/bash',
          pathClass: 'posix',
          homeDir: '/home/test',
        } as unknown as IHostEnvironment);
        reg.define(IAgentPlanService, AgentPlanService);
      },
    });
  });

  afterEach(() => disposables.dispose());

  function plan(): IAgentPlanService {
    return ix.get(IAgentPlanService);
  }

  async function enterPlan(): Promise<IAgentPlanService> {
    const svc = plan();
    await svc.enter(PLAN_ID);
    return svc;
  }

  async function run(
    ctx: ResolvedToolExecutionHookContext,
  ): Promise<BeforeExecuteDecision | undefined> {
    permissionRan = false;
    const decision = await executorEvents.fireBeforeExecute(ctx);
    if (decision !== undefined) return decision;
    const prepared = ctx.execution as unknown as {
      readonly accesses?: unknown;
      readonly display?: unknown;
      readonly description?: string;
      readonly approvalRule?: string;
      readonly matchesRule?: unknown;
    };
    const decisionContext: AgentToolDecisionContext = {
      call: ctx.toolCall,
      taskId: 'stub-task',
      args: ctx.args,
      signal: ctx.signal,
      context: { origin: ctx.origin ?? 'loop', turnId: ctx.turnId, trace: ctx.trace },
      prepared: {
        approvalRule: prepared.approvalRule ?? ctx.toolCall.name,
        ...(prepared.accesses === undefined ? {} : { accesses: prepared.accesses as never }),
        ...(prepared.display === undefined ? {} : { display: prepared.display as never }),
        ...(prepared.description === undefined ? {} : { description: prepared.description }),
        ...(prepared.matchesRule === undefined ? {} : { matchesRule: prepared.matchesRule as never }),
      } as never,
      defer: () => {},
    };
    for (const rule of [...authorizationRules]) {
      const resolved = await rule(decisionContext);
      if (resolved === undefined) continue;
      if (resolved.kind === 'deny') return { veto: resolved.result };
      if (resolved.kind === 'approve' && resolved.final === true) {
        return {
          allow: true,
          ...(resolved.executionMetadata === undefined
            ? {}
            : { executionMetadata: resolved.executionMetadata }),
        };
      }
    }
    permissionRan = true;
    return undefined;
  }

  describe('subagents', () => {
    it('refuses plan mode for a subagent and leaves its tools unguarded', async () => {
      ix.set(
        IAgentScopeContext,
        makeAgentScopeContext({ agentId: 'agent-0', agentScope: 'wire/agent-0' }),
      );
      const svc = plan();

      await expect(svc.enter(PLAN_ID)).rejects.toThrow(
        'Plan mode is only available to the main agent',
      );
      expect(await svc.status()).toBeNull();

      const write = await run(
        hookContext('Write', {
          args: { path: '/workspace/src/main.ts' },
          accesses: ToolAccesses.writeFile('/workspace/src/main.ts'),
        }),
      );
      expect(write).toBeUndefined();
      expect(permissionRan).toBe(true);

      const exit = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));
      expect(exit).toBeUndefined();
      expect(requests).toEqual([]);
    });
  });

  describe('guard', () => {
    it.each(['Write', 'Edit'] as const)(
      'lets a %s that only targets the active plan file through without other adjudication',
      async (toolName) => {
        await enterPlan();
        const decision = await run(
          hookContext(toolName, {
            args: { path: PLAN_PATH },
            accesses: ToolAccesses.writeFile(PLAN_PATH),
          }),
        );

        expect(decision).toEqual({ allow: true });
        expect(permissionRan).toBe(false);
      },
    );

    it('lets multiple writes through when every write access targets the active plan file', async () => {
      await enterPlan();
      const decision = await run(
        hookContext('Edit', {
          args: { path: PLAN_PATH },
          accesses: [
            { kind: 'file', operation: 'write', path: PLAN_PATH },
            { kind: 'file', operation: 'readwrite', path: PLAN_PATH },
          ],
        }),
      );

      expect(decision).toEqual({ allow: true });
      expect(permissionRan).toBe(false);
    });

    it.each(['Write', 'Edit'] as const)(
      'blocks a %s to a non-plan file with a formatted deny reason',
      async (toolName) => {
        await enterPlan();
        const otherPath = '/workspace/src/main.ts';
        const decision = await run(
          hookContext(toolName, {
            args: { path: otherPath },
            accesses: ToolAccesses.writeFile(otherPath),
          }),
        );

        expect(decision?.veto?.isError).toBe(true);
        expect(decision?.veto?.output).toContain('current plan file');
        expect(decision?.veto?.output).toContain('ExitPlanMode');
        expect(formatDenyMessage).toHaveBeenCalledWith(expect.stringContaining(PLAN_PATH));
        expect(permissionRan).toBe(false);
      },
    );

    it('blocks Write and Edit with no file write access while plan mode is active', async () => {
      await enterPlan();

      for (const toolName of ['Write', 'Edit'] as const) {
        const decision = await run(
          hookContext(toolName, { args: {}, accesses: ToolAccesses.none() }),
        );
        expect(decision?.veto?.isError).toBe(true);
      }
      expect(permissionRan).toBe(false);
    });

    it('blocks mixed plan-file and non-plan-file write accesses', async () => {
      await enterPlan();
      const decision = await run(
        hookContext('Edit', {
          args: { path: PLAN_PATH },
          accesses: [
            { kind: 'file', operation: 'readwrite', path: PLAN_PATH },
            { kind: 'file', operation: 'write', path: '/workspace/src/main.ts' },
          ],
        }),
      );

      expect(decision?.veto?.isError).toBe(true);
      expect(decision?.veto?.output).toContain('current plan file');
      expect(permissionRan).toBe(false);
    });

    it('blocks TaskStop while plan mode is active', async () => {
      await enterPlan();
      const decision = await run(hookContext('TaskStop', { args: { task_id: 'bash-abc12345' } }));

      expect(decision?.veto?.isError).toBe(true);
      expect(decision?.veto?.output).toContain('TaskStop is not available in plan mode');
      expect(permissionRan).toBe(false);
    });

    it.each(['Agent', 'AgentSwarm'] as const)(
      'blocks delegation to %s without a read-only profile while plan mode is active',
      async (toolName) => {
        await enterPlan();
        const decision = await run(hookContext(toolName, { args: { subagent_type: 'coder' } }));

        expect(decision?.veto?.isError).toBe(true);
        expect(decision?.veto?.output).toContain('read-only');
      },
    );

    it('blocks subagent resume while plan mode is active', async () => {
      await enterPlan();
      const decision = await run(
        hookContext('Agent', { args: { resume: 'agent-1', subagent_type: 'explore' } }),
      );

      expect(decision?.veto?.isError).toBe(true);
      expect(decision?.veto?.output).toContain('Resuming');
    });

    it('allows delegation to a read-only profile while plan mode is active', async () => {
      await enterPlan();
      const decision = await run(hookContext('Agent', { args: { subagent_type: 'explore' } }));

      expect(decision).toBeUndefined();
    });

    it.each(['CronCreate', 'CronDelete'] as const)(
      'blocks %s while plan mode is active',
      async (toolName) => {
        await enterPlan();
        const decision = await run(hookContext(toolName, { args: {} }));

        expect(decision?.veto?.isError).toBe(true);
        expect(decision?.veto?.output).toContain(toolName);
        expect(decision?.veto?.output).toContain('plan mode');
        expect(permissionRan).toBe(false);
      },
    );

    it.each(['Read', 'Grep', 'Bash', 'CronList'] as const)(
      'abstains on %s while plan mode is active',
      async (toolName) => {
        await enterPlan();
        const decision = await run(hookContext(toolName, { args: {} }));

        expect(decision).toBeUndefined();
        expect(permissionRan).toBe(true);
      },
    );

    it('abstains on everything once plan mode has exited', async () => {
      plan();
      const decision = await run(
        hookContext('Write', {
          args: { path: '/workspace/src/main.ts' },
          accesses: ToolAccesses.writeFile('/workspace/src/main.ts'),
        }),
      );

      expect(decision).toBeUndefined();
      expect(permissionRan).toBe(true);
    });
  });

  describe('exit plan mode review', () => {
    it('asks through toolApproval under the legacy origin and tracks plan_submitted', async () => {
      await enterPlan();
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(requests).toHaveLength(1);
      expect(requests[0]?.origin).toBe('exit-plan-mode-review-ask');
      expect(requests[0]?.ask.kind).toBe('ask');
      expect(requests[0]?.ask.reason).toEqual({ has_options: false });
      expect(records).toContainEqual({
        event: 'plan_submitted',
        properties: { has_options: false, mode: 'plan' },
      });
      expect(decision?.allow).toBe(true);
    });

    it('approves with the chosen option and tracks the chosen option', async () => {
      const svc = await enterPlan();
      approvalResponse = { decision: 'approved', selectedLabel: 'Approach B' };
      const decision = await run(
        hookContext('ExitPlanMode', { display: planReviewDisplay({ options }) }),
      );

      expect(decision).toEqual({
        allow: true,
        executionMetadata: { planReview: { selectedLabel: 'Approach B' } },
      });
      expect(records).toContainEqual({
        event: 'plan_submitted',
        properties: { has_options: true, mode: 'plan' },
      });
      expect(records).toContainEqual({
        event: 'plan_resolved',
        properties: { outcome: 'approved', chosen_option: 'Approach B', mode: 'plan' },
      });
      expect(await svc.status()).not.toBeNull();
    });

    it('approves without a selected label', async () => {
      const svc = await enterPlan();
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(decision).toEqual({
        allow: true,
        executionMetadata: { planReview: {} },
      });
      expect(records).toContainEqual({
        event: 'plan_resolved',
        properties: { outcome: 'approved', mode: 'plan' },
      });
      expect(await svc.status()).not.toBeNull();
    });

    it('exits plan mode with a stopping error result when the user chooses Reject and Exit', async () => {
      const svc = await enterPlan();
      approvalResponse = { decision: 'rejected', selectedLabel: 'Reject and Exit' };
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(decision?.veto).toMatchObject({
        isError: true,
        stopTurn: true,
        output: 'Plan rejected by user. Plan mode deactivated.',
      });
      expect(records).toContainEqual({
        event: 'plan_resolved',
        properties: { outcome: 'rejected_and_exited', mode: 'plan' },
      });
      expect(await svc.status()).toBeNull();
    });

    it('keeps plan mode active with the feedback result when the user requests revisions', async () => {
      const svc = await enterPlan();
      approvalResponse = {
        decision: 'rejected',
        selectedLabel: 'Revise',
        feedback: 'Add verification.',
      };
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(decision?.veto?.isError).toBeFalsy();
      expect(decision?.veto?.output).toContain('Add verification.');
      expect(records).toContainEqual({
        event: 'plan_resolved',
        properties: { outcome: 'revise', has_feedback: true, mode: 'plan' },
      });
      expect(await svc.status()).not.toBeNull();
    });

    it('keeps plan mode active with a stopping error result when the user rejects the plan', async () => {
      const svc = await enterPlan();
      approvalResponse = { decision: 'rejected' };
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(decision?.veto).toMatchObject({
        isError: true,
        stopTurn: true,
        output: 'Plan rejected by user. Plan mode remains active.',
      });
      expect(records).toContainEqual({
        event: 'plan_resolved',
        properties: { outcome: 'rejected', mode: 'plan' },
      });
      expect(await svc.status()).not.toBeNull();
    });

    it('keeps plan mode active with a dismissed result when the approval is cancelled', async () => {
      const svc = await enterPlan();
      approvalResponse = { decision: 'cancelled' };
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(decision?.veto?.isError).toBeFalsy();
      expect(decision?.veto?.output).toBe('Plan approval dismissed. Plan mode remains active.');
      expect(records).toContainEqual({
        event: 'plan_resolved',
        properties: { outcome: 'dismissed', mode: 'plan' },
      });
      expect(await svc.status()).not.toBeNull();
    });

    it('reviews the plan in auto mode as well', async () => {
      mode = 'auto';
      const svc = await enterPlan();
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(requests).toHaveLength(1);
      expect(decision).toEqual({
        allow: true,
        executionMetadata: { planReview: {} },
      });
      expect(records).toContainEqual({
        event: 'plan_submitted',
        properties: { has_options: false, mode: 'plan' },
      });
      expect(records).toContainEqual({
        event: 'plan_resolved',
        properties: { outcome: 'approved', mode: 'plan' },
      });
      expect(await svc.status()).not.toBeNull();
    });

    it('keeps plan mode active in auto mode until the user decides', async () => {
      mode = 'auto';
      const svc = await enterPlan();
      approvalResponse = { decision: 'cancelled' };
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(requests).toHaveLength(1);
      expect(decision?.veto?.output).toBe('Plan approval dismissed. Plan mode remains active.');
      expect(await svc.status()).not.toBeNull();
    });

    it('keeps plan mode active and says why when nobody can review the plan', async () => {
      nonInteractive = true;
      mode = 'auto';
      const svc = await enterPlan();
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(requests).toHaveLength(1);
      expect(decision?.veto).toEqual({
        isError: true,
        output:
          'Nobody can review this plan in a non-interactive run, so plan mode stays active for the rest of this run and you cannot edit files other than the plan file.',
      });
      expect(await svc.status()).not.toBeNull();
      expect(records.some((record) => record.event === 'plan_resolved')).toBe(false);
    });

    it('skips the review when no plan is active', async () => {
      plan();
      const decision = await run(hookContext('ExitPlanMode', { display: planReviewDisplay() }));

      expect(requests).toHaveLength(0);
      expect(decision).toBeUndefined();
      expect(permissionRan).toBe(true);
    });

    it('skips the review when the plan is empty', async () => {
      await enterPlan();
      const decision = await run(
        hookContext('ExitPlanMode', { display: planReviewDisplay({ plan: '   ' }) }),
      );

      expect(requests).toHaveLength(0);
      expect(decision).toBeUndefined();
      expect(permissionRan).toBe(true);
    });

    it('skips the review for a non-plan_review display', async () => {
      await enterPlan();
      const decision = await run(
        hookContext('ExitPlanMode', {
          display: { kind: 'generic', summary: 'Presenting plan', detail: {} },
        }),
      );

      expect(requests).toHaveLength(0);
      expect(decision).toBeUndefined();
      expect(permissionRan).toBe(true);
    });

    it('skips the review when the display is missing', async () => {
      await enterPlan();
      const decision = await run(hookContext('ExitPlanMode'));

      expect(requests).toHaveLength(0);
      expect(decision).toBeUndefined();
      expect(permissionRan).toBe(true);
    });

    it('stops retrying when plan preflight review is persistently unavailable', async () => {
      await enterPlan();
      const unavailableDisplay: ToolInputDisplay = {
        kind: 'plan_review',
        plan: '# Plan',
        path: PLAN_PATH,
      };

      const first = await run(hookContext('ExitPlanMode', { display: unavailableDisplay }));
      expect(first?.veto?.isError).toBe(true);
      expect(first?.veto?.output).toContain('Retry ExitPlanMode once');

      const second = await run(hookContext('ExitPlanMode', { display: unavailableDisplay }));
      expect(second?.veto?.isError).toBe(true);
      expect(second?.veto?.output).toContain('persistently unavailable');
      expect(second?.veto?.output).toContain('Stop calling ExitPlanMode');
      expect(requests).toHaveLength(0);
    });
  });
});
