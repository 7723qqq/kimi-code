import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { IAgentKnowledgeService } from '#/agent/knowledge/knowledge';
import { KnowledgeLearner, LEARNED_CONFIDENCE } from '#/agent/knowledge/knowledgeLearner';
import { INJECTION_CONFIDENCE_FLOOR } from '#/agent/knowledge/knowledgeService';
import * as sqliteKnowledge from '#/agent/knowledge/sqliteKnowledge';
import { EDGE_NATIVE_RUNTIME_GLOBAL } from '#/features/edgeCoProcessor/nativeRuntime';

import { createTestAgent, type TestAgentContext } from '../../harness';

describe('the learned-to-confirmed gate', () => {
  it('withholds a freshly learned entry', () => {
    expect(LEARNED_CONFIDENCE).toBeLessThan(INJECTION_CONFIDENCE_FLOOR);
  });

  it('admits a confirmed entry', () => {
    expect(1.0).toBeGreaterThanOrEqual(INJECTION_CONFIDENCE_FLOOR);
  });
});

describe('learning loop over the real sqlite store', () => {
  let ctx: TestAgentContext;
  let knowledge: IAgentKnowledgeService;
  let dir: string;

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'knowledge-loop-'));
    process.env['KIMI_KNOWLEDGE_DB'] = join(dir, 'knowledge.db');
    ctx = createTestAgent({ autoConfigure: false });
    knowledge = ctx.get(IAgentKnowledgeService);
  });

  afterEach(async () => {
    await ctx.dispose();
    sqliteKnowledge.knowledgeClose();
    delete process.env['KIMI_KNOWLEDGE_DB'];
    rmSync(dir, { recursive: true, force: true });
  });

  it('stores an entry and returns it without a status field', async () => {
    await ctx.restorePersisted();
    ctx.configure();

    const entry = knowledge.add({
      title: 'Prefer catalog: for shared ranges',
      category: 'coding-style',
      content: 'Repeat the range only when it differs from the catalog.',
      tags: ['deps'],
      source: 'ai-learned',
      confidence: LEARNED_CONFIDENCE,
    });

    expect(entry, 'knowledge.add returned null — is the native API wired?').not.toBeNull();
    expect(entry!.id.length).toBeGreaterThan(0);
    expect(entry).not.toHaveProperty('status');
    expect(entry!.confidence).toBe(LEARNED_CONFIDENCE);
  });

  it('does not inject a learned entry until it is confirmed', async () => {
    await ctx.restorePersisted();
    ctx.configure();

    const entry = knowledge.add({
      title: 'Always push after committing',
      category: 'workflow',
      content: 'Always push after committing, so CI sees the change.',
      tags: ['git'],
      source: 'ai-learned',
      confidence: LEARNED_CONFIDENCE,
    });
    expect(entry).not.toBeNull();

    const before = knowledge.search('push');
    expect(before.map((r) => r.entry.id)).not.toContain(entry!.id);

    expect(knowledge.confirm(entry!.id)).toBe(true);

    const after = knowledge.search('push');
    expect(after.map((r) => r.entry.id)).toContain(entry!.id);
    expect(after.every((r) => r.entry.confidence >= INJECTION_CONFIDENCE_FLOOR)).toBe(true);
  });

  it('reports stats that reflect a stored entry', async () => {
    await ctx.restorePersisted();
    ctx.configure();

    knowledge.add({
      title: 'Stat probe',
      category: 'pitfall',
      content: 'A pitfall worth recording.',
      tags: [],
      source: 'human',
      confidence: 1,
    });

    const stats = knowledge.stats();
    expect(stats.total).toBeGreaterThan(0);
    expect(stats).not.toHaveProperty('by_status');
  });
});

describe('KnowledgeLearner edge gating', () => {
  it('filters false positives and extracts grounded rules via edge coprocessor', async () => {
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    const previous = host[EDGE_NATIVE_RUNTIME_GLOBAL];
    const added: Record<string, unknown>[] = [];
    let handlers: Array<() => void> = [];
    let noulSelected = 0;
    const edgeJson =
      '{"title":"Use Bun APIs","category":"coding-style","content":"Prefer Bun.file over fs","tags":["bun"],"sourceRefs":["user_turn"]}';
    host[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () =>
        Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () =>
        Promise.resolve({
          probs: noulSelected === 1 ? [0.1, 0.9] : [0.9, 0.1],
          selected: noulSelected,
          confidence: 0.9,
        }),
      gpuGenerate: () => Promise.resolve({ text: edgeJson, tokens: 20, elapsedMs: 8 }),
      stop: () => Promise.resolve(),
    };
    const learner = new KnowledgeLearner(
      {
        add: (input: Record<string, unknown>) => {
          added.push(input);
          return { id: 'k1', ...input };
        },
      } as never,
      {
        subscribe: (_eventClass: unknown, fn: (event: unknown) => void) => {
          handlers.push(() => {
            fn({
              type: 'core.loop.event',
              agentId: 'main',
              event: { type: 'step.started', turnId: 1, stepId: 1 },
            });
            fn({
              type: 'core.loop.event',
              agentId: 'main',
              event: { type: 'turn.ended', turnId: 1, outcome: { type: 'done' } },
            });
          });
          return { dispose: () => {} };
        },
      } as never,
      {
        get: () => [
          {
            role: 'user',
            origin: { kind: 'user' },
            content: [{ type: 'text', text: '不对，应该用 Bun.file 不要用 readFile' }],
          },
        ],
      } as never,
      { info: () => {}, warn: () => {}, debug: () => {}, error: () => {} } as never,
      {
        getEnv: (name: string) => {
          if (name === 'KIMI_CODE_EDGE_LLM_ENABLED') return 'true';
          if (name === 'KIMI_CODE_EDGE_LLM_MODE') return 'native';
          return undefined;
        },
      } as never,
    );
    try {
      noulSelected = 0;
      handlers.forEach((fire) => fire());
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(added).toHaveLength(0);

      noulSelected = 1;
      handlers.forEach((fire) => fire());
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(added).toHaveLength(1);
      expect(added[0]?.['title']).toBe('Use Bun APIs');
      expect(added[0]?.['category']).toBe('coding-style');
      expect(added[0]?.['confidence']).toBe(LEARNED_CONFIDENCE);
    } finally {
      learner.dispose();
      handlers = [];
      if (previous === undefined) delete host[EDGE_NATIVE_RUNTIME_GLOBAL];
      else host[EDGE_NATIVE_RUNTIME_GLOBAL] = previous;
    }
  });
});
