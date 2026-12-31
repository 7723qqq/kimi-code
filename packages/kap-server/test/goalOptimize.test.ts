import { afterAll, beforeAll, describe, expect, it, spyOn } from 'bun:test';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
  Error2,
  ErrorCodes,
  ISessionGoalOptimizerService,
  ISessionSubagentService,
  getLiveSessionById,
} from '@moonshot-ai/agent-core-v2';

import { ErrorCode } from '../src/protocol/error-codes';
import { type RunningServer, startServer } from '../src/start';
import { authHeaders } from './helpers/auth';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';

interface Envelope<T> {
  code: number;
  msg: string;
  data: T;
}

interface SessionWire {
  id: string;
}

interface GoalWire {
  goalId: string;
  objective: string;
  completionCriterion?: string;
  status: string;
}

interface OptimizeGoalResponse {
  kind: 'questions' | 'result';
  questions?: Array<{
    id: string;
    question: string;
    header?: string;
    multi_select?: boolean;
    allow_other?: boolean;
    options: Array<{ id: string; label: string; description?: string }>;
  }>;
  objective?: string;
  completion_criterion?: string;
}

describe('server-v2 goal optimize and in-place goal edit', () => {
  let server: RunningServer | undefined;
  let home: string | undefined;
  let base: string;

  beforeAll(async () => {
    process.env['KIMI_CODE_EXPERIMENTAL_PROMPT_OPTIMIZER'] = '1';
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-goal-optimize-'));
    await writeFile(
      join(home, 'config.toml'),
      [
        'default_model = "stub"',
        '',
        '[providers.stub]',
        'type = "openai"',
        'base_url = "http://127.0.0.1:9999"',
        'api_key = "stub"',
        '',
        '[models.stub]',
        'provider = "stub"',
        'model = "stub"',
        'max_context_size = 1000',
        'support_efforts = ["low", "high"]',
        'default_effort = "low"',
        '',
      ].join('\n'),
      'utf-8',
    );
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });
    base = `http://127.0.0.1:${server.port}`;
  });

  afterAll(async () => {
    if (server !== undefined) {
      await server.close();
      server = undefined;
    }
    if (home !== undefined) {
      await new Promise((resolve) => setTimeout(resolve, 25));
      await rm(home, { recursive: true, force: true, maxRetries: 25, retryDelay: 100 } as never).catch(
        () => {},
      );
      home = undefined;
    }
  });

  async function postJson<T>(
    path: string,
    body?: unknown,
  ): Promise<{ status: number; body: Envelope<T> }> {
    const hasBody = body !== undefined;
    const res = await fetch(`${base}${path}`, {
      method: 'POST',
      headers: authHeaders(
        server as RunningServer,
        hasBody ? { 'content-type': 'application/json' } : {},
      ),
      body: hasBody ? JSON.stringify(body) : undefined,
    } as never);
    return { status: res.status, body: (await res.json()) as Envelope<T> };
  }

  async function patchJson<T>(
    path: string,
    body: unknown,
  ): Promise<{ status: number; body: Envelope<T> }> {
    const res = await fetch(`${base}${path}`, {
      method: 'PATCH',
      headers: authHeaders(server as RunningServer, { 'content-type': 'application/json' }),
      body: JSON.stringify(body),
    } as never);
    return { status: res.status, body: (await res.json()) as Envelope<T> };
  }

  async function getJson<T>(path: string): Promise<{ status: number; body: Envelope<T> }> {
    const res = await fetch(`${base}${path}`, {
      headers: authHeaders(server as RunningServer),
    } as never);
    return { status: res.status, body: (await res.json()) as Envelope<T> };
  }

  async function createSessionWithGoal(objective: string, criterion?: string): Promise<string> {
    const created = await postJson<SessionWire>('/api/v1/sessions', {
      metadata: { cwd: home as string },
      agent_config: {
        goal_objective: objective,
        ...(criterion === undefined ? {} : { goal_completion_criterion: criterion }),
      },
    });
    expect(created.body.code).toBe(0);
    return created.body.data.id;
  }

  function liveSession(id: string) {
    const session = getLiveSessionById((server as RunningServer).core.accessor, id);
    if (session === undefined) throw new Error(`session ${id} is not live`);
    return session;
  }

  function optimizerOf(id: string) {
    return liveSession(id).accessor.get(ISessionGoalOptimizerService);
  }

  function stubSubagentRun(subagents: ISessionSubagentService, summary: string) {
    const prompts: string[] = [];
    const run = spyOn(subagents, 'run').mockImplementation(((...args: unknown[]) => {
      const request = args[1] as { prompt?: string } | undefined;
      prompts.push(request?.prompt ?? '');
      return Promise.resolve({
        agentId: 'agent-goal-1',
        turn: {},
        completion: Promise.resolve({ summary }),
      });
    }) as never);
    return { run, prompts };
  }

  it('maps the optimize-goal request and result', async () => {
    const id = await createSessionWithGoal('speed up preview', 'tests pass');
    const service = optimizerOf(id);
    const optimize = spyOn(service, 'optimize').mockResolvedValue({
      kind: 'result',
      objective: 'Speed up the large-file preview',
      completionCriterion: 'typecheck and tests pass',
    });

    const res = await postJson<OptimizeGoalResponse>(`/api/v1/sessions/${id}:optimize-goal`, {
      objective: 'speed up preview',
      completion_criterion: 'tests pass',
      answers: [{ question_id: 'scope', answers: ['One file'] }],
      timeout_ms: 5_000,
    });

    expect(res.body.code).toBe(0);
    expect(res.body.data).toEqual({
      kind: 'result',
      objective: 'Speed up the large-file preview',
      completion_criterion: 'typecheck and tests pass',
    });
    const call = optimize.mock.calls[0];
    expect(call?.[0]).toEqual({
      objective: 'speed up preview',
      completionCriterion: 'tests pass',
      answers: [{ questionId: 'scope', answers: ['One file'] }],
    });
    expect(call?.[1]).toMatchObject({ sessionKey: id, timeoutMs: 5_000 });
    optimize.mockRestore();
  });

  it('returns clarifying questions in snake_case', async () => {
    const id = await createSessionWithGoal('speed up preview');
    const service = optimizerOf(id);
    const optimize = spyOn(service, 'optimize').mockResolvedValue({
      kind: 'questions',
      questions: [
        {
          id: 'scope',
          question: 'How wide is the change?',
          header: 'Scope',
          multiSelect: true,
          allowOther: true,
          options: [{ id: 'file', label: 'One file', description: 'Only the preview file' }],
        },
      ],
    });

    const res = await postJson<OptimizeGoalResponse>(`/api/v1/sessions/${id}:optimize-goal`, {
      objective: 'speed up preview',
    });

    expect(res.body.code).toBe(0);
    expect(res.body.data).toEqual({
      kind: 'questions',
      questions: [
        {
          id: 'scope',
          question: 'How wide is the change?',
          header: 'Scope',
          multi_select: true,
          allow_other: true,
          options: [{ id: 'file', label: 'One file', description: 'Only the preview file' }],
        },
      ],
    });
    optimize.mockRestore();
  });

  it('runs the real engine optimizer and parses its answer', async () => {
    const id = await createSessionWithGoal('speed up preview', 'tests pass');
    const { run, prompts } = stubSubagentRun(
      liveSession(id).accessor.get(ISessionSubagentService),
      '{"kind":"result","objective":"Speed up the preview","completionCriterion":"typecheck and tests pass"}',
    );

    const res = await postJson<OptimizeGoalResponse>(`/api/v1/sessions/${id}:optimize-goal`, {
      objective: 'speed up preview',
      completion_criterion: 'tests pass',
    });

    expect(res.body.code).toBe(0);
    expect(res.body.data).toEqual({
      kind: 'result',
      objective: 'Speed up the preview',
      completion_criterion: 'typecheck and tests pass',
    });
    expect(prompts[0]).toContain('speed up preview');
    expect(prompts[0]).toContain('tests pass');
    run.mockRestore();
  });

  it('maps optimizer errors to protocol codes', async () => {
    const id = await createSessionWithGoal('speed up preview');
    const service = optimizerOf(id);
    const optimize = spyOn(service, 'optimize').mockRejectedValue(
      new Error2(ErrorCodes.GOAL_OPTIMIZER_DISABLED, 'disabled'),
    );

    const res = await postJson<unknown>(`/api/v1/sessions/${id}:optimize-goal`, {
      objective: 'speed up preview',
    });

    expect(res.body.code).toBe(ErrorCode.GOAL_OPTIMIZER_DISABLED);
    optimize.mockRestore();
  });

  it('edits the completion criterion in place', async () => {
    const id = await createSessionWithGoal('speed up preview', 'tests pass');

    const edited = await patchJson<GoalWire>(`/api/v1/sessions/${id}/goal`, {
      objective: 'speed up the preview',
      completion_criterion: 'typecheck and tests pass',
    });

    expect(edited.body.code).toBe(0);
    expect(edited.body.data.objective).toBe('speed up the preview');
    expect(edited.body.data.completionCriterion).toBe('typecheck and tests pass');

    const current = await getJson<GoalWire | null>(`/api/v1/sessions/${id}/goal`);
    expect(current.body.data?.completionCriterion).toBe('typecheck and tests pass');
  });

  it('keeps the completion criterion when it is not sent', async () => {
    const id = await createSessionWithGoal('speed up preview', 'tests pass');

    const edited = await patchJson<GoalWire>(`/api/v1/sessions/${id}/goal`, {
      objective: 'speed up the preview',
    });

    expect(edited.body.code).toBe(0);
    expect(edited.body.data.completionCriterion).toBe('tests pass');
  });

  it('clears the completion criterion when an empty string is sent', async () => {
    const id = await createSessionWithGoal('speed up preview', 'tests pass');

    const edited = await patchJson<GoalWire>(`/api/v1/sessions/${id}/goal`, {
      objective: 'speed up preview',
      completion_criterion: '   ',
    });

    expect(edited.body.code).toBe(0);
    expect(edited.body.data.completionCriterion).toBeUndefined();
  });
});
