import { describe, expect, it } from 'bun:test';

import { userCancellationReason } from '#/_base/utils/abort';
import { DraftReviewService } from '#/features/draftReview/draftReviewService';
import { EDGE_NATIVE_RUNTIME_GLOBAL } from '#/features/edgeCoProcessor/nativeRuntime';

interface RecordedEvent {
  readonly type: string;
  readonly subagentId?: string;
  readonly parentToolCallId?: string;
  readonly runInBackground?: boolean;
  readonly subagentName?: string;
}

const VALID_VERDICT = '{"ok":true,"summary":"ready","findings":[],"checked":[]}';

function restoreEdgeRuntime(previous: unknown): void {
  const g = globalThis as typeof globalThis & Record<string, unknown>;
  if (previous === undefined) delete g[EDGE_NATIVE_RUNTIME_GLOBAL];
  else g[EDGE_NATIVE_RUNTIME_GLOBAL] = previous;
}

function harness(options: {
  readonly completions?: readonly string[];
  readonly abortCompletionOnSignal?: boolean;
  readonly timeoutMs?: number;
  readonly messages?: readonly unknown[];
  readonly userRequestStart?: number;
  readonly bootstrap?: { readonly current: { getEnv(name: string): string | undefined } };
}) {
  const events: RecordedEvent[] = [];
  const prompts: string[] = [];
  let runIndex = 0;
  const subagents = {
    planSpawn: () =>
      Promise.resolve({
        profileName: 'draft-reviewer',
        model: 'model-x',
        modelSource: 'inherited' as const,
        thinking: 'max',
      }),
    spawn: (request: { readonly prompt: string }) => {
      prompts.push(request.prompt);
      return Promise.resolve({
        agentId: 'agent-r',
        profileName: 'draft-reviewer',
        model: 'model-x',
        modelSource: 'inherited' as const,
        promptText: 'PROMPT',
      });
    },
    run: (
      _agent: unknown,
      _request: unknown,
      opts: { readonly signal: AbortSignal },
    ) => {
      const summary =
        options.completions?.[Math.min(runIndex, (options.completions.length ?? 1) - 1)] ??
        VALID_VERDICT;
      runIndex += 1;
      const completion = options.abortCompletionOnSignal === true
        ? new Promise<never>((_resolve, reject) => {
            const abort = (): void => {
              const reason = opts.signal.reason;
              reject(reason instanceof Error ? reason : new Error(String(reason)));
            };
            if (opts.signal.aborted) abort();
            else opts.signal.addEventListener('abort', abort, { once: true });
          })
        : Promise.resolve({ summary });
      return Promise.resolve({
        agentId: 'agent-r',
        turn: {},
        completion,
        partialOutput: () => summary,
      });
    },
  };
  const removedIds: string[] = [];
  const handle = { accessor: { get: () => ({ agentContext: {} }) } };
  const lifecycle = {
    handleOf: () => handle,
    removeById: (id: string) => {
      removedIds.push(id);
      return Promise.resolve();
    },
  };
  const scope = { agentId: 'agent-main' };
  const context = { get: () => options.messages ?? [] };
  const spec = { draftReviewUserRequestStart: () => options.userRequestStart };
  const log = { debug: () => {} };
  const config = {
    get: () => (options.timeoutMs === undefined ? undefined : { timeoutMs: options.timeoutMs }),
  };
  const dispatcher = {
    dispatch: (event: RecordedEvent) => {
      events.push(event);
      return Promise.resolve();
    },
  };
  const service = new DraftReviewService(
    subagents as never,
    lifecycle as never,
    scope as never,
    context as never,
    log as never,
    config as never,
    dispatcher as never,
    spec as never,
    options.bootstrap as never,
  );
  return { service, events, removedIds, prompts };
}

function request(signal?: AbortSignal) {
  return { kind: 'plan' as const, draft: '# plan', draftSha256: 'hash', signal };
}

function fetchDraftReviewResponse(input: string | URL | Request): Promise<Response> {
  const url = String(input);
  if (url.endsWith('/v1/decide')) {
    return Promise.resolve(
      new Response(
        JSON.stringify({
          answers: [{ id: 'draft_grounding', probs: [0.02, 0.98], selected: 1, confidence: 0.98 }],
        }),
        { status: 200 },
      ),
    );
  }
  return Promise.resolve(
    new Response(
      JSON.stringify({
        content: JSON.stringify({
          ok: false,
          summary: 'Unrequested rewrite beyond user request',
          findings: [
            {
              severity: 'blocking',
              area: 'scope',
              finding: 'Rewrites backend in Go instead of fixing README typo',
              requiredFix: 'Limit plan to the README typo',
            },
          ],
          checked: ['user request'],
        }),
      }),
      { status: 200 },
    ),
  );
}

describe('DraftReviewService', () => {
  it('emits spawned, started and completed for a successful review', async () => {
    const { service, events } = harness({ completions: [VALID_VERDICT] });
    const verdict = await service.review(request());

    expect(verdict.ok).toBe(true);
    expect(events.map((event) => event.type)).toEqual([
      'subagent.spawned',
      'subagent.started',
      'subagent.completed',
    ]);
    const spawned = events[0];
    expect(spawned?.subagentName).toBe('draft-reviewer');
    expect(spawned?.runInBackground).toBe(false);
    expect(spawned?.parentToolCallId).toBe('draft-review:agent-r');
  });

  it('emits started twice and completed once when the first answer is not JSON', async () => {
    const { service, events } = harness({ completions: ['not json', VALID_VERDICT] });
    await service.review(request());

    expect(events.map((event) => event.type)).toEqual([
      'subagent.spawned',
      'subagent.started',
      'subagent.started',
      'subagent.completed',
    ]);
  });

  it('reports a timeout as a failed subagent', async () => {
    const { service, events } = harness({
      abortCompletionOnSignal: true,
      timeoutMs: 20,
    });
    const error = await service.review(request()).then(
      () => undefined,
      (error: unknown) => error,
    );

    expect(error).toBeInstanceOf(Error);
    expect(String(error)).toContain('timed out');
    expect(events.map((event) => event.type)).toEqual([
      'subagent.spawned',
      'subagent.started',
      'subagent.failed',
    ]);
  });

  it('emits cancelled when the request signal is aborted', async () => {
    const { service, events } = harness({ abortCompletionOnSignal: true });
    const controller = new AbortController();
    const review = service.review(request(controller.signal));
    setTimeout(() => {
      controller.abort(userCancellationReason());
    }, 0);
    const error = await review.then(
      () => undefined,
      (error: unknown) => error,
    );

    expect(error).toBeDefined();
    expect(events.map((event) => event.type)).toEqual([
      'subagent.spawned',
      'subagent.started',
      'subagent.cancelled',
    ]);
  });

  it('removes external abort listeners and ephemeral subagent handles in finally', async () => {
    const { service, removedIds } = harness({ completions: [VALID_VERDICT] });
    const controller = new AbortController();
    let listeners = 0;
    const origAdd = controller.signal.addEventListener.bind(controller.signal);
    const origRemove = controller.signal.removeEventListener.bind(controller.signal);
    controller.signal.addEventListener = ((...args: Parameters<AbortSignal['addEventListener']>) => {
      listeners += 1;
      origAdd(...args);
    }) as AbortSignal['addEventListener'];
    controller.signal.removeEventListener = ((
      ...args: Parameters<AbortSignal['removeEventListener']>
    ) => {
      listeners -= 1;
      origRemove(...args);
    }) as AbortSignal['removeEventListener'];

    await service.review(request(controller.signal));

    expect(listeners).toBe(0);
    expect(removedIds).toEqual(['agent-r']);
  });

  it('sends every user request since spec start, excluding earlier and injected messages', async () => {
    const user = (text: string) => ({
      role: 'user',
      content: [{ type: 'text', text }],
    });
    const { service, prompts } = harness({
      completions: [VALID_VERDICT],
      userRequestStart: 1,
      messages: [
        user('before spec request'),
        user('first spec request'),
        { role: 'user', origin: { kind: 'injection' }, content: [{ type: 'text', text: 'injected reminder' }] },
        user('later spec request'),
      ],
    });

    await service.review(request());

    expect(prompts).toHaveLength(1);
    expect(prompts[0]).toContain('first spec request');
    expect(prompts[0]).toContain('later spec request');
    expect(prompts[0]).not.toContain('before spec request');
    expect(prompts[0]).not.toContain('injected reminder');
  });

  it('prepends an advisory grounding note when native precheck flags potential scope creep', async () => {
    const g = globalThis as typeof globalThis & Record<string, unknown>;
    const prev = g[EDGE_NATIVE_RUNTIME_GLOBAL];
    g[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () => Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => Promise.resolve({ probs: [0.1, 0.9], selected: 1, confidence: 0.9 }),
      gpuGenerate: () => Promise.resolve({ text: '{}', tokens: 1, elapsedMs: 1 }),
      stop: () => Promise.resolve(),
    };
    try {
      const { service, prompts } = harness({
        completions: [VALID_VERDICT],
        messages: [{ role: 'user', content: [{ type: 'text', text: 'fix typo' }] }],
      });
      const verdict = await service.review(request());
      expect(verdict.ok).toBe(true);
      expect(prompts[0]).toContain('[Local grounding pre-check (p=0.90)]');
    } finally {
      restoreEdgeRuntime(prev);
    }
  });

  it('fails open without advisory note when native precheck throws', async () => {
    const g = globalThis as typeof globalThis & Record<string, unknown>;
    const prev = g[EDGE_NATIVE_RUNTIME_GLOBAL];
    g[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.reject(new Error('gpu offline')),
      gpuDecide: () => Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => Promise.resolve({ probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuGenerate: () => Promise.resolve({ text: '{}', tokens: 1, elapsedMs: 1 }),
      stop: () => Promise.resolve(),
    };
    try {
      const { service, prompts } = harness({
        completions: [VALID_VERDICT],
        messages: [{ role: 'user', content: [{ type: 'text', text: 'fix typo' }] }],
      });
      const verdict = await service.review(request());
      expect(verdict.ok).toBe(true);
      expect(prompts[0]).not.toContain('[Local grounding pre-check');
    } finally {
      restoreEdgeRuntime(prev);
    }
  });

  it('routes precheck through sidecar HTTP mode when bootstrap configures edge sidecar', async () => {
    const prevFetch = globalThis.fetch;
    const requestedUrls: string[] = [];
    globalThis.fetch = Object.assign(
      (input: string | URL | Request) => {
        requestedUrls.push(String(input));
        return Promise.resolve(
          new Response(
            JSON.stringify({
              answers: [{ id: 'draft_grounding', probs: [0.12, 0.88], selected: 1, confidence: 0.88 }],
            }),
            { status: 200 },
          ),
        );
      },
      { preconnect: prevFetch.preconnect },
    ) as typeof fetch;
    const envValues: Readonly<Record<string, string | undefined>> = {
      KIMI_CODE_EDGE_LLM_ENABLED: 'true',
      KIMI_CODE_EDGE_LLM_MODE: 'sidecar',
      KIMI_CODE_EDGE_LLM_URL: 'http://127.0.0.1:8090',
    };
    try {
      const { service, prompts } = harness({
        completions: [VALID_VERDICT],
        messages: [{ role: 'user', content: [{ type: 'text', text: 'fix typo' }] }],
        bootstrap: { current: { getEnv: (name) => envValues[name] } },
      });
      const verdict = await service.review(request());
      expect(verdict.ok).toBe(true);
      expect(requestedUrls).toEqual([
        'http://127.0.0.1:8090/v1/decide',
        'http://127.0.0.1:8090/v1/edit/short',
      ]);
      expect(prompts[0]).toContain('[Local grounding pre-check (p=0.88)]');
    } finally {
      globalThis.fetch = prevFetch;
    }
  });

  it('rejects severe scope creep locally via edge structured review without spawning subagent', async () => {
    const prevFetch = globalThis.fetch;
    globalThis.fetch = Object.assign(
      (input: string | URL | Request) => fetchDraftReviewResponse(input),
      { preconnect: prevFetch.preconnect },
    ) as typeof fetch;
    const envValues: Readonly<Record<string, string | undefined>> = {
      KIMI_CODE_EDGE_LLM_ENABLED: 'true',
      KIMI_CODE_EDGE_LLM_MODE: 'sidecar',
      KIMI_CODE_EDGE_LLM_URL: 'http://127.0.0.1:8090',
    };
    try {
      const { service, prompts, events } = harness({
        completions: [VALID_VERDICT],
        messages: [{ role: 'user', content: [{ type: 'text', text: 'fix typo' }] }],
        bootstrap: { current: { getEnv: (name) => envValues[name] } },
      });
      const verdict = await service.review(request());
      expect(verdict.ok).toBe(false);
      expect(verdict.findings).toHaveLength(1);
      expect(prompts).toHaveLength(0);
      expect(events).toHaveLength(0);
    } finally {
      globalThis.fetch = prevFetch;
    }
  });
});
