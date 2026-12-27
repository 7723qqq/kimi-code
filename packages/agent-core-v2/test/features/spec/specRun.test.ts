import { describe, expect, it, mock } from 'bun:test';

import type { ILogService } from '#/_base/log/log';
import type { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { LoopErrors } from '#/agent/loop/errors';
import type { ContextMessage } from '#/agent/contextMemory/types';
import type { IAgentLoopService } from '#/agent/loop/loop';
import type { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import type { IAgentStateService } from '#/agent/state/agentState';
import type { IConfigService } from '#/app/config/config';
import type { IEventBus } from '#/app/event/eventBus';
import type { IAgentReminderService } from '#/features/reminder/reminderService';
import type { ContextInjectionContext, ContextInjectionResult } from '#/features/reminder/types';
import { SpecRunInjection } from '#/features/spec/run/specRunInjection';
import { specRunKey } from '#/features/spec/run/specRunOps';
import { buildSpecRunPrompt } from '#/features/spec/run/specRunPrompt';
import { AgentSpecRunService } from '#/features/spec/run/specRunService';
import { buildSpecVerificationPrompt } from '#/features/spec/run/specVerificationPrompt';
import type {
  ISpecVerifierService,
  SpecVerificationResult,
} from '#/features/spec/run/specVerifier';
import { idsFromMarkdown, missingIds } from '#/features/spec/run/specVerifierService';
import type { IAgentSpecService, SpecData } from '#/features/spec/spec';
import { specRevisionSha256 } from '#/features/spec/specRevision';
import type { IEventDispatcher } from '#/state/eventDispatcher';

function contentText(content: readonly { readonly text?: string }[] | undefined): string {
  if (content === undefined) return '';
  return content.map((part) => part.text ?? '').join('');
}

const SPEC_ID = 'spec-1';
const TASKS = `# tasks

### T1.1 Implement it

- Covers: R1
- Acceptance:
  - Verify: \`bun test\`
  - Pass: exit code 0
  - Evidence: test output
  - Report: T1.1
`;

function makeSpec(): SpecData {
  return {
    id: SPEC_ID,
    dir: '/ws/specs/spec-1',
    files: {
      'requirements.md': '# Requirements\n\n### R1 — It works\n',
      'design.md': '# Design\n',
      'tasks.md': TASKS,
    },
    progress: '',
    missing: [],
    complete: true,
    stage: 'implement',
  };
}

function passed(): SpecVerificationResult {
  return {
    status: 'passed',
    ok: true,
    reason: 'all items evidenced',
    items: [
      { id: 'R1', kind: 'requirement', ok: true, evidence: 'bun test: 0' },
      { id: 'T1.1', kind: 'task', ok: true, evidence: 'bun test: 0' },
    ],
    checks: [{ command: 'bun test', exitCode: 0, summary: 'ok' }],
    unverifiable: [],
    report: '# report\n',
  };
}

function makeRun(options: {
  readonly result?: SpecVerificationResult;
  readonly verifierThrows?: boolean;
  readonly contractIntact?: boolean;
  readonly status?: SpecData;
  readonly maxVerifierErrors?: number;
}) {
  const spec = makeSpec();
  const state = {
    phase: 'implementing' as const,
    specId: SPEC_ID,
    revisionSha256: specRevisionSha256(spec.files),
    round: 0,
    turns: 1,
    verifierErrors: 0,
  };
  const events: unknown[] = [];
  const verification: unknown[] = [];
  const submitted: unknown[] = [];
  const exit = mock();
  const agentState = {
    get: (key: unknown) => (key === specRunKey ? state : { active: true, id: SPEC_ID }),
    contributeState: () => {},
  } as unknown as IAgentStateService;
  const dispatcher = {
    dispatch: (event: unknown) => {
      events.push(event);
      return Promise.resolve();
    },
    afterRestore: () => ({ dispose: () => {} }),
  } as unknown as IEventDispatcher;
  const handlers = new Map<string, (event: unknown) => void>();
  const eventBus = {
    subscribe: (cls: { readonly type: string }, handler: (event: unknown) => void) => {
      handlers.set(cls.type, handler);
      return { dispose: () => {} };
    },
  } as unknown as IEventBus;
  const specService = {
    _serviceBrand: undefined,
    status: () => Promise.resolve(options.status ?? spec),
    assertContractIntact: () => Promise.resolve(options.contractIntact ?? true),
    recordVerification: (input: unknown) => {
      verification.push(input);
      return Promise.resolve();
    },
    exit,
  } as unknown as IAgentSpecService;
  const verifier = {
    _serviceBrand: undefined,
    verify: () => {
      if (options.verifierThrows === true) return Promise.reject(new Error('verifier down'));
      return Promise.resolve(options.result ?? passed());
    },
  } as ISpecVerifierService;
  const loop = {
    snapshot: () => ({ state: 'idle', hasPendingRequests: false }),
    submit: (message: unknown) => {
      submitted.push(message);
      return { id: 'prompt-1' };
    },
    promptSnapshot: () => {},
    promptHandle: () => ({ completion: new Promise(() => {}) }),
  } as unknown as IAgentLoopService;
  const config = {
    get: (domain: string) =>
      domain === 'spec.run'
        ? { maxConsecutiveVerifierErrors: options.maxVerifierErrors ?? 3 }
        : undefined,
  } as unknown as IConfigService;
  const log = { debug: () => {}, warn: () => {} } as unknown as ILogService;
  const reminder = { register: () => ({ dispose: () => {} }) } as unknown as IAgentReminderService;
  const context = { get: () => [] } as unknown as IAgentContextMemoryService;
  const scope = { agentId: 'main' } as IAgentScopeContext;
  const service = new AgentSpecRunService(
    specService,
    loop,
    agentState,
    dispatcher,
    eventBus,
    scope,
    verifier,
    config,
    log,
    reminder,
    context,
  );
  return { service, events, verification, submitted, exit, state, spec, handlers };
}

describe('SpecRunInjection cadence', () => {
  it('refreshes the full reminder after sparse reminders', async () => {
    let provider:
      | ((ctx: ContextInjectionContext<{ turnsSinceFull: number }>) => Promise<unknown>)
      | undefined;
    const reminder = {
      register: (_: string, fn: typeof provider) => {
        provider = fn;
        return { dispose() {} };
      },
    } as unknown as IAgentReminderService;
    const history: ContextMessage[] = [];
    const injection = new SpecRunInjection(
      reminder,
      { status: async () => makeSpec() } as unknown as IAgentSpecService,
      { get: () => history } as unknown as IAgentContextMemoryService,
      { get: () => ({ phase: 'implementing' }) } as unknown as IAgentStateService,
    );
    const invoke = async (lastInjectedAt: number | null, turnsSinceFull: number) =>
      (await provider!({
        lastInjectedAt,
        lastDisclosure: { turnsSinceFull },
        injectedPositions: [],
        isNewTurn: false,
      })) as ContextInjectionResult<{ turnsSinceFull: number }>;
    const first = await invoke(null, 0);
    expect(first.disclosure?.turnsSinceFull).toBe(0);
    const append = (n: number) => {
      for (let i = 0; i < n; i++) history.push({ role: 'assistant', content: [], toolCalls: [] });
    };
    history.push({
      role: 'user',
      content: [],
      toolCalls: [],
      origin: { kind: 'injection', variant: 'spec_run' },
    });
    append(2);
    const second = await invoke(0, 0);
    expect(second.disclosure?.turnsSinceFull).toBe(2);
    history.push({
      role: 'user',
      content: [],
      toolCalls: [],
      origin: { kind: 'injection', variant: 'spec_run' },
    });
    append(3);
    const third = await invoke(3, 2);
    expect(third.disclosure?.turnsSinceFull).toBe(0);
    expect(third.content).toBe(first.content);
    injection.dispose();
  });
});

describe('AgentSpecRunService recovery', () => {
  it('resumes an implementing run after restore', async () => {
    const { service, submitted } = makeRun({});

    (service as unknown as { recover: () => void }).recover();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(submitted).toHaveLength(1);
  });

  it('re-drives a verifying run after restore', async () => {
    const { service, events, submitted, state } = makeRun({});
    (state as { phase: string }).phase = 'verifying';

    (service as unknown as { recover: () => void }).recover();
    (state as { phase: string }).phase = 'implementing';
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(events.some((event) => (event as { type: string }).type === 'spec_run.recovered')).toBe(
      true,
    );
    expect(submitted).toHaveLength(1);
  });

  it('cancels the run when the session is forked', async () => {
    const { events, exit, handlers } = makeRun({});

    handlers.get('forked')?.({ agentId: 'main' });
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(events.some((event) => (event as { type: string }).type === 'spec_run.cancelled')).toBe(
      true,
    );
    expect(exit).toHaveBeenCalled();
  });
});

describe('SpecVerifierService coverage', () => {
  it('detects a verdict that omits a requirement or task', () => {
    const markdown = '# Requirements\n\n### R1 — One\n\n### R2 — Two\n';
    expect(missingIds(markdown, 'R', [{ id: 'R1' }])).toEqual(['R2']);
    expect(missingIds(markdown, 'R', [{ id: 'R1' }, { id: 'R2' }])).toEqual([]);
    expect(missingIds(markdown, 'R', [{ id: ' r1 ' }])).toEqual(['R2']);
    expect(idsFromMarkdown(markdown, 'R')).toEqual(['R1', 'R2']);
  });

  it('lists the expected ids in the verifier prompt', () => {
    const prompt = buildSpecVerificationPrompt({
      spec: makeSpec(),
      round: 1,
      acceptanceReport: 'T1: done',
      requirementIds: ['R1'],
      taskIds: ['T1'],
    });

    expect(prompt).toContain('Requirements: R1');
    expect(prompt).toContain('Tasks: T1');
    expect(prompt).toContain('Use these exact ids');
  });
});

describe('AgentSpecRunService continuation', () => {
  it('submits a spec-goal prompt while implementing', async () => {
    const { service, submitted } = makeRun({});

    service.ensureContinuation();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(submitted).toHaveLength(1);
    const message = submitted[0] as { content?: { type: string; text?: string }[] };
    const text = contentText(message.content);
    expect(text).toContain('/ws/specs/spec-1');
    expect(text).toContain('SpecSubmitForReview');
  });

  it('requires new task-specific evidence before a failed review is resubmitted', () => {
    const prompt = buildSpecRunPrompt({
      dir: '/ws/specs/spec-1',
      round: 2,
      lastVerdict: {
        ok: false,
        reason: 'T1.1 has no evidence',
        missing: ['T1.1: run the acceptance command after the implementation change'],
      },
    });

    expect(prompt).toContain('A large scope is a reason to split work');
    expect(prompt).toContain(
      'make a concrete change that addresses it or run a new acceptance check',
    );
    expect(prompt).toContain('do not resubmit a report that only summarizes progress');
    expect(prompt).toContain('isolate that task, reproduce the failure, fix it, and verify it');
  });

  it('does not continue on aborted turn.ended and continues on LOOP_MAX_STEPS_EXCEEDED', async () => {
    const { handlers, submitted } = makeRun({});
    const onLoopEvent = handlers.get(CoreLoopEvent.type);
    expect(onLoopEvent).toBeDefined();

    onLoopEvent!({
      agentId: 'main',
      event: {
        type: 'turn.ended',
        outcome: { type: 'aborted' },
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(submitted).toHaveLength(0);

    onLoopEvent!({
      agentId: 'main',
      event: {
        type: 'turn.ended',
        outcome: {
          type: 'failed',
          error: { code: LoopErrors.codes.LOOP_MAX_STEPS_EXCEEDED, message: 'max steps' },
        },
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(submitted).toHaveLength(1);
  });
});

describe('AgentSpecRunService.submitForReview', () => {
  it('completes the run when verification passes', async () => {
    const { service, events, verification, exit } = makeRun({});

    const result = await service.submitForReview('T1.1: bun test, exit 0, output ok');

    expect(result.ok).toBe(true);
    expect(verification).toHaveLength(1);
    expect(events.some((event) => (event as { type: string }).type === 'spec_run.completed')).toBe(
      true,
    );
    expect(exit).toHaveBeenCalled();
  });

  it('returns findings when verification fails', async () => {
    const failed = passed();
    const {
      service: failingService,
      events,
      exit,
    } = makeRun({
      result: {
        ...failed,
        ok: false,
        status: 'failed',
        reason: 'R1 missing',
        items: [
          { id: 'R1', kind: 'requirement', ok: false, evidence: 'missing', missing: 'no test' },
        ],
      },
    });

    const submitted = await failingService.submitForReview('T1.1: bun test');

    expect(submitted.ok).toBe(false);
    expect(submitted.output).toContain('(round 1): 0/1 items passed, 0 unverifiable');
    expect(submitted.output).toContain('R1');
    expect(events.some((event) => (event as { type: string }).type === 'spec_run.completed')).toBe(
      false,
    );
    expect(exit).not.toHaveBeenCalled();
  });

  it('rejects a report that omits a task id', async () => {
    const { service, events } = makeRun({});

    const result = await service.submitForReview('no task ids here');

    expect(result.ok).toBe(false);
    expect(result.output).toContain('T1.1');
    expect(events).toHaveLength(0);
  });

  it('blocks when the frozen contract changed', async () => {
    const { service, events, exit } = makeRun({ contractIntact: false });

    const result = await service.submitForReview('T1.1: bun test');

    expect(result.ok).toBe(false);
    expect(events.some((event) => (event as { type: string }).type === 'spec_run.blocked')).toBe(
      true,
    );
    expect(exit).toHaveBeenCalled();
  });

  it('returns to implementing when the verifier fails under the error threshold', async () => {
    const { service, events, exit } = makeRun({ verifierThrows: true });

    const result = await service.submitForReview('T1.1: bun test');

    expect(result.ok).toBe(false);
    expect(result.output).toContain('still implementing');
    expect(events.some((event) => (event as { type: string }).type === 'spec_run.blocked')).toBe(
      false,
    );
    expect(exit).not.toHaveBeenCalled();
  });

  it('blocks when verifier failures reach the threshold', async () => {
    const { service, events, exit } = makeRun({ verifierThrows: true, maxVerifierErrors: 1 });

    const result = await service.submitForReview('T1.1: bun test');

    expect(result.ok).toBe(false);
    expect(events.some((event) => (event as { type: string }).type === 'spec_run.blocked')).toBe(
      true,
    );
    expect(exit).toHaveBeenCalled();
  });
});
