import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore } from '#/_base/di/lifecycle';
import { TestInstantiationService } from '#/_base/di/test';
import { ILogService } from '#/_base/log/log';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IConfigService } from '#/app/config/config';
import { IFlagService } from '#/app/flag/flag';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { IAgentLifecycleService, MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';

import {
  GOAL_OPTIMIZER_FLAG_ID,
  GOAL_OPTIMIZER_MAX_INPUT_LENGTH,
  GOAL_OPTIMIZER_PROFILE_NAME,
  GOAL_OPTIMIZER_REPAIR_INSTRUCTION,
  GOAL_OPTIMIZER_RESULT_INSTRUCTION,
  ISessionGoalOptimizerService,
} from '#/features/goalOptimizer/goalOptimizer';
import { parseGoalOptimizerOutput } from '#/features/goalOptimizer/goalOptimizerSchema';
import { SessionGoalOptimizerService } from '#/features/goalOptimizer/goalOptimizerService';

import { stubAgentContext } from '../../agent/agentContext/stubs';

const CONTEXT = { cwd: 'C:/work/demo' };

interface Deferred {
  readonly promise: Promise<string>;
  resolve(value: string): void;
}

function deferred(): Deferred {
  let resolve!: (value: string) => void;
  const promise = new Promise<string>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

describe('SessionGoalOptimizerService', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let remove: ReturnType<typeof mock>;
  let enabled: boolean;
  let summaries: string[];
  let pending: Deferred | undefined;
  let run: ReturnType<typeof mock>;

  function promptAt(index: number): string {
    const call = run.mock.calls[index];
    if (call === undefined) throw new Error(`missing goal optimizer call ${index}`);
    return (call[1] as { prompt: string }).prompt;
  }

  beforeEach(() => {
    disposables = new DisposableStore();
    ix = disposables.add(new TestInstantiationService());
    remove = mock(async () => {});
    enabled = true;
    pending = undefined;
    summaries = ['{"kind":"result","objective":"Improved goal","completionCriterion":"tests pass"}'];
    run = mock(() =>
      Promise.resolve({
        agentId: 'agent-goal-1',
        turn: {},
        completion: pending === undefined ? Promise.resolve({ summary: summaries.shift() ?? '' }) : pending.promise.then((summary) => ({ summary })),
      }),
    );

    const child = { id: 'agent-goal-1', accessor: { get: () => undefined } };
    const main = {
      id: MAIN_AGENT_ID,
      accessor: {
        get: (id: unknown) => {
          if (id === IAgentScopeContext) {
            return {
              _serviceBrand: undefined,
              agentId: MAIN_AGENT_ID,
              agentContext: stubAgentContext(MAIN_AGENT_ID, 1),
              scope: (subKey?: string) => subKey ?? '',
            };
          }
          return undefined;
        },
      },
    };
    ix.stub(IAgentLifecycleService, {
      _serviceBrand: undefined,
      fork: mock(() => Promise.resolve(stubAgentContext('agent-goal-1', 2))),
      remove,
      handleOf: (id: string) => {
        if (id === MAIN_AGENT_ID) return main;
        if (id === 'agent-goal-1') return child;
        return undefined;
      },
    } as unknown as IAgentLifecycleService);
    ix.stub(ISessionSubagentService, {
      _serviceBrand: undefined,
      run: (agent: unknown, request: unknown, opts?: unknown) =>
        (run as (...args: unknown[]) => Promise<unknown>)(agent, request, opts),
    } as unknown as ISessionSubagentService);
    ix.stub(ILogService, {
      _serviceBrand: undefined,
      warn: mock(),
      info: mock(),
      error: mock(),
      debug: mock(),
    } as unknown as ILogService);
    ix.stub(IFlagService, {
      _serviceBrand: undefined,
      enabled: (id: string) => (id === GOAL_OPTIMIZER_FLAG_ID ? enabled : false),
    } as unknown as IFlagService);
    ix.stub(IConfigService, {
      _serviceBrand: undefined,
      get: () => ({ timeoutMs: 5_000 }),
    } as unknown as IConfigService);
    ix.set(ISessionGoalOptimizerService, new SyncDescriptor(SessionGoalOptimizerService));
  });

  afterEach(() => {
    disposables.dispose();
  });

  it('returns the improved goal and disposes the throwaway agent', async () => {
    const svc = ix.get(ISessionGoalOptimizerService);

    const result = await svc.optimize({ objective: 'speed up preview' }, CONTEXT);

    expect(result).toEqual({
      kind: 'result',
      objective: 'Improved goal',
      completionCriterion: 'tests pass',
    });
    expect(remove).toHaveBeenCalled();
  });

  it('returns clarifying questions when the optimizer asks', async () => {
    summaries = [
      '{"kind":"questions","questions":[{"id":"scope","question":"How wide?","multiSelect":false,"allowOther":true,"options":[{"id":"file","label":"One file"}]}]}',
    ];
    const svc = ix.get(ISessionGoalOptimizerService);

    const result = await svc.optimize({ objective: 'speed up preview' }, CONTEXT);

    expect(result).toEqual({
      kind: 'questions',
      questions: [
        {
          id: 'scope',
          question: 'How wide?',
          multiSelect: false,
          allowOther: true,
          options: [{ id: 'file', label: 'One file' }],
        },
      ],
    });
  });

  it('forks the child onto the goal optimizer profile', async () => {
    const svc = ix.get(ISessionGoalOptimizerService);
    await svc.optimize({ objective: 'speed up preview' }, CONTEXT);

    const fork = ix.get(IAgentLifecycleService).fork as unknown as ReturnType<typeof mock>;
    const options = fork.mock.calls[0]?.[1] as { binding?: { profile?: string } };
    expect(options.binding?.profile).toBe(GOAL_OPTIMIZER_PROFILE_NAME);
  });

  it('retries once with the repair instruction when the answer is not JSON', async () => {
    summaries = ['sorry, no json here', '{"kind":"result","objective":"Improved goal"}'];
    const svc = ix.get(ISessionGoalOptimizerService);

    const result = await svc.optimize({ objective: 'speed up preview' }, CONTEXT);

    expect(result).toEqual({ kind: 'result', objective: 'Improved goal' });
    expect(promptAt(1)).toContain(GOAL_OPTIMIZER_REPAIR_INSTRUCTION);
  });

  it('fails when both answers are unusable', async () => {
    summaries = ['nope', 'still nope'];
    const svc = ix.get(ISessionGoalOptimizerService);

    await expect(svc.optimize({ objective: 'speed up preview' }, CONTEXT)).rejects.toMatchObject({
      code: 'goal_optimizer.invalid_output',
    });
    expect(remove).toHaveBeenCalled();
  });

  it('sends the answers and asks for a result', async () => {
    const svc = ix.get(ISessionGoalOptimizerService);

    await svc.optimize(
      {
        objective: 'speed up preview',
        completionCriterion: 'tests pass',
        answers: [{ questionId: 'scope', answers: ['One file'] }],
      },
      CONTEXT,
    );

    const prompt = promptAt(0);
    expect(prompt).toContain('speed up preview');
    expect(prompt).toContain('tests pass');
    expect(prompt).toContain('scope: One file');
    expect(prompt).toContain(GOAL_OPTIMIZER_RESULT_INSTRUCTION);
  });

  it('rejects when the optimizer flag is off', async () => {
    enabled = false;
    const svc = ix.get(ISessionGoalOptimizerService);

    await expect(svc.optimize({ objective: 'speed up preview' }, CONTEXT)).rejects.toMatchObject({
      code: 'goal_optimizer.disabled',
    });
  });

  it('rejects an empty and an over-long objective', async () => {
    const svc = ix.get(ISessionGoalOptimizerService);

    await expect(svc.optimize({ objective: '   ' }, CONTEXT)).rejects.toMatchObject({
      code: 'goal_optimizer.empty_objective',
    });
    await expect(
      svc.optimize({ objective: 'x'.repeat(GOAL_OPTIMIZER_MAX_INPUT_LENGTH + 1) }, CONTEXT),
    ).rejects.toMatchObject({ code: 'goal_optimizer.input_too_long' });
  });

  it('rejects a second run for the same session', async () => {
    pending = deferred();
    const svc = ix.get(ISessionGoalOptimizerService);
    const first = svc.optimize({ objective: 'speed up preview' }, { ...CONTEXT, sessionKey: 's1' });

    await expect(
      svc.optimize({ objective: 'speed up preview' }, { ...CONTEXT, sessionKey: 's1' }),
    ).rejects.toMatchObject({ code: 'goal_optimizer.busy' });

    pending.resolve('{"kind":"result","objective":"Improved goal"}');
    await first;
  });
});

describe('parseGoalOptimizerOutput', () => {
  it('accepts a fenced JSON object', () => {
    expect(
      parseGoalOptimizerOutput('```json\n{"kind":"result","objective":"Goal"}\n```'),
    ).toEqual({ kind: 'result', objective: 'Goal' });
  });

  it('drops an empty completion criterion', () => {
    expect(
      parseGoalOptimizerOutput('{"kind":"result","objective":"Goal","completionCriterion":"  "}'),
    ).toEqual({ kind: 'result', objective: 'Goal' });
  });

  it('rejects duplicate question ids', () => {
    expect(
      parseGoalOptimizerOutput(
        '{"kind":"questions","questions":[{"id":"a","question":"Q","options":[{"id":"o","label":"L"}]},{"id":"a","question":"Q2","options":[{"id":"o","label":"L"}]}]}',
      ),
    ).toBeUndefined();
  });

  it('rejects too many questions and too many options', () => {
    const question = (id: string) => ({
      id,
      question: 'Q',
      options: [{ id: 'o', label: 'L' }],
    });
    expect(
      parseGoalOptimizerOutput(
        JSON.stringify({
          kind: 'questions',
          questions: [question('a'), question('b'), question('c'), question('d')],
        }),
      ),
    ).toBeUndefined();
    expect(
      parseGoalOptimizerOutput(
        JSON.stringify({
          kind: 'questions',
          questions: [
            {
              id: 'a',
              question: 'Q',
              options: [
                { id: '1', label: 'L' },
                { id: '2', label: 'L' },
                { id: '3', label: 'L' },
                { id: '4', label: 'L' },
                { id: '5', label: 'L' },
                { id: '6', label: 'L' },
              ],
            },
          ],
        }),
      ),
    ).toBeUndefined();
  });

  it('rejects text without a JSON object', () => {
    expect(parseGoalOptimizerOutput('no json at all')).toBeUndefined();
  });
});
