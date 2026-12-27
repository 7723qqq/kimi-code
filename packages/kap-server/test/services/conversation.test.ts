import { describe, expect, it, spyOn } from 'bun:test';

import {
  isRealUserInput,
  type ContextMessage,
} from '@moonshot-ai/agent-core-v2';
import type { WireRecord } from '@moonshot-ai/agent-core-v2/wire/record';

import {
  applyConversationRecord,
  applyMessage,
  createConversationState,
  openTurn,
  settleOrphanTurns,
  undoConversationTurns,
} from '../../src/services/conversation/conversationFold';
import { withModelContext } from '../../src/services/conversation/modelContext';

function fold(messages: readonly ContextMessage[]): ReturnType<typeof createConversationState> {
  const state = createConversationState('main');
  let time = 0;
  for (const message of messages) {
    if (isRealUserInput(message)) state.pendingPrompt = { promptId: message.id };
    applyMessage(state, message, (time += 1_000));
  }
  return state;
}

function user(
  id: string | undefined,
  text: string,
  origin?: ContextMessage['origin'],
): ContextMessage {
  return { role: 'user', content: [{ type: 'text', text }], toolCalls: [], id, origin };
}

function assistant(text: string): ContextMessage {
  return { role: 'assistant', content: [{ type: 'text', text }], toolCalls: [] };
}

function foldTurnEnds(
  ends: ReadonlyArray<{ readonly continuation?: 'turn' | 'background' | 'none' }>,
): ReturnType<typeof createConversationState> {
  const state = createConversationState('main');
  let time = 0;
  ends.forEach((end, turnNumber) => {
    applyConversationRecord(state, {
      type: 'turn.prompt',
      time: (time += 1_000),
      agentId: 'main',
      turnId: turnNumber,
      promptId: `p${turnNumber}`,
      origin: { kind: 'user' },
      input: [{ type: 'text', text: `prompt ${turnNumber}` }],
    });
    applyConversationRecord(state, {
      type: 'context.append_message',
      time: (time += 1_000),
      message: user(`p${turnNumber}`, `prompt ${turnNumber}`),
    });
    applyConversationRecord(state, {
      type: 'turn.ended',
      time: (time += 1_000),
      turnId: turnNumber,
      reason: 'completed',
      ...end,
    });
  });
  return state;
}

function itemsOf(state: ReturnType<typeof createConversationState>) {
  return state.turns.flatMap((turn) => turn.items);
}

describe('conversation fold reasoning timing', () => {
  it('takes the duration a context message carries for its reasoning part', () => {
    const state = createConversationState('main');
    applyMessage(state, { role: 'user', content: [{ type: 'text', text: 'think' }], toolCalls: [], id: 'p1', origin: { kind: 'user' } }, 1_000);
    applyMessage(
      state,
      {
        role: 'assistant',
        content: [{ type: 'think', think: 'plan' }, { type: 'text', text: 'answer' }],
        toolCalls: [],
        contentTimings: [{ startedAt: 4_000, durationMs: 2_500 }],
      },
      2_000,
    );

    const items = state.turns.flatMap((turn) => turn.items);
    const reasoning = items.find((item) => item.type === 'reasoning');
    expect(reasoning).toMatchObject({ text: 'plan', duration_ms: 2_500, started_at: new Date(4_000).toISOString() });
    const message = items.find((item) => item.type === 'assistant_message');
    expect(message).not.toHaveProperty('duration_ms', expect.anything());
  });
});

describe('conversation fold tool notes', () => {
  it('keeps the note of a tool result beside its output', () => {
    const note =
      'Read image file. Mime type: image/png. Size: 1234 bytes. Original dimensions: 640x480 pixels.';
    const state = createConversationState('main');
    applyMessage(
      state,
      { role: 'user', content: [{ type: 'text', text: 'look' }], toolCalls: [], id: 'p1', origin: { kind: 'user' } },
      1_000,
    );
    applyMessage(
      state,
      {
        role: 'assistant',
        content: [{ type: 'text', text: 'reading' }],
        toolCalls: [{ type: 'function', id: 'ReadMediaFile_0', name: 'ReadMediaFile', arguments: '{}' }],
      },
      2_000,
    );
    applyMessage(
      state,
      {
        role: 'tool',
        content: [{ type: 'text', text: '<image path="/tmp/a.png"></image>' }],
        toolCalls: [],
        toolCallId: 'ReadMediaFile_0',
        note,
      },
      3_000,
    );

    const item = state.turns
      .flatMap((turn) => turn.items)
      .find((candidate) => candidate.type === 'tool_call' && candidate.item_id === 'ReadMediaFile_0');
    expect(item).toMatchObject({
      outcome: 'completed',
      output: '<image path="/tmp/a.png"></image>',
      note,
    });
  });
});

describe('conversation fold cron prompts', () => {
  it('shows only the scheduled prompt from a cron-fire envelope', () => {
    const state = createConversationState('main');
    applyMessage(
      state,
      {
        role: 'user',
        content: [
          {
            type: 'text',
            text: '<cron-fire jobId="job-1" cron="0 3 * * *" recurring="true" coalescedCount="2" stale="false">\n<prompt>\nnightly report\n</prompt>\n</cron-fire>',
          },
        ],
        toolCalls: [],
        id: 'cron-1',
        origin: {
          kind: 'cron_job',
          jobId: 'job-1',
          cron: '0 3 * * *',
          recurring: true,
          coalescedCount: 2,
          stale: false,
        },
      },
      1_000,
    );

    const item = state.turns
      .flatMap((turn) => turn.items)
      .find((candidate) => candidate.type === 'user_message');
    expect(item).toMatchObject({
      text: 'nightly report',
      origin: {
        kind: 'cron',
        job_id: 'job-1',
        schedule: '0 3 * * *',
        recurring: true,
        coalesced_count: 2,
        stale: false,
      },
    });
  });

  it('unwraps only a complete cron-fire envelope', () => {
    const state = createConversationState('main');
    applyMessage(
      state,
      {
        role: 'user',
        content: [
          {
            type: 'text',
            text: '<cron-fire jobId="job-3" cron="0 * * * *" recurring="true" coalescedCount="1" stale="false">\n<prompt>\nSummarize:\n<prompt>\ninner\n</prompt>\n</prompt>\n</cron-fire>',
          },
        ],
        toolCalls: [],
        id: 'cron-nested',
        origin: {
          kind: 'cron_job',
          jobId: 'job-3',
          cron: '0 * * * *',
          recurring: true,
          coalescedCount: 1,
          stale: false,
        },
      },
      1_000,
    );
    applyMessage(
      state,
      {
        role: 'user',
        content: [{ type: 'text', text: '<cron-fire jobId="job-4" cron="0 * * * *">\n<prompt>\nunclosed' }],
        toolCalls: [],
        id: 'cron-malformed',
        origin: {
          kind: 'cron_job',
          jobId: 'job-4',
          cron: '0 * * * *',
          recurring: true,
          coalescedCount: 1,
          stale: false,
        },
      },
      2_000,
    );

    const items = state.turns.flatMap((turn) => turn.items);
    const nested = items.find((candidate) => candidate.type === 'user_message' && candidate.item_id === 'cron-nested');
    expect(nested).toMatchObject({ text: 'Summarize:\n<prompt>\ninner\n</prompt>' });
    const malformed = items.find((candidate) => candidate.type === 'user_message' && candidate.item_id === 'cron-malformed');
    expect(malformed).toMatchObject({ text: '<cron-fire jobId="job-4" cron="0 * * * *">\n<prompt>\nunclosed' });
  });
});

describe('conversation fold user messages', () => {
  it('keeps visible text, attachments, skills and client metadata without server paths', () => {
    const state = fold([
      {
        role: 'user',
        content: [
          {
            type: 'text',
            text: '<skill name="review">instructions</skill>',
            meta: { source: 'skill activation', activationId: 'skill-a1' },
          },
          { type: 'text', text: 'look at this' },
          {
            type: 'text',
            text: 'Attached file "a.ts" (text/plain, 12 bytes): /tmp/a.ts — open it with the Read tool',
          },
          { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AAAA' } },
        ],
        toolCalls: [],
        id: 'p1',
        origin: {
          kind: 'user',
          skillActivations: [
            { activationId: 'skill-a1', skillName: 'review', skillPath: '/skills/review', skillArgs: '123' },
          ],
          clientMetadata: [{ trace: 't1' }],
        },
      },
    ]);

    const item = itemsOf(state).find((candidate) => candidate.type === 'user_message');
    expect(item).toMatchObject({
      item_id: 'p1',
      placement: 'opener',
      text: 'look at this',
      prompt_ids: ['p1'],
      skills: [{ name: 'review', args: '123' }],
      metadata: { trace: 't1' },
      attachments: [
        { kind: 'file', name: 'a.ts', media_type: 'text/plain', size: 12, ordinal: 1 },
        { kind: 'image', ordinal: 2 },
      ],
    });
    expect(JSON.stringify(item)).not.toContain('/tmp/a.ts');
  });

  it('maps engine origins and only client-submitted inputs keep prompt ids', () => {
    const cases: Array<[ContextMessage['origin'], string, readonly string[], string]> = [
      [{ kind: 'user' }, 'user', ['p1'], 'hello'],
      [
        {
          kind: 'skill_activation',
          activationId: 'a1',
          skillName: 'review',
          skillArgs: 'x',
          trigger: 'user-slash',
        },
        'skill',
        ['p1'],
        'hello',
      ],
      [
        {
          kind: 'plugin_command',
          activationId: 'a2',
          pluginId: 'plug',
          commandName: 'run',
          commandArgs: 'y',
          trigger: 'user-slash',
        },
        'plugin_command',
        ['p1'],
        'hello',
      ],
      [{ kind: 'hook_result', event: 'SessionStart' }, 'hook', [], 'hello'],
      [
        { kind: 'cron_job', jobId: 'j1', cron: '0 3 * * *', recurring: true, coalescedCount: 1, stale: false },
        'cron',
        [],
        'hello',
      ],
      [{ kind: 'system_trigger', name: 'goal_continuation' }, 'goal', [], ''],
      [{ kind: 'system_trigger', name: 'subagent' }, 'system', [], 'hello'],
      [{ kind: 'shell_command', phase: 'output' }, 'system', [], 'hello'],
    ];

    for (const [origin, kind, promptIds, text] of cases) {
      const state = fold([user('p1', 'hello', origin)]);
      const item = itemsOf(state).find((candidate) => candidate.type === 'user_message');
      expect(item).toMatchObject({ origin: { kind }, prompt_ids: [...promptIds], text });
    }

    expect(itemsOf(fold([user('p1', 'retry me', { kind: 'retry' })]))).toEqual([]);

    const hidden = fold([user('p1', 'hidden', { kind: 'injection', variant: 'notice' })]);
    expect(itemsOf(hidden)).toEqual([]);
  });
});

describe('conversation fold turn placement', () => {
  it('keeps task notifications in the running turn and opens a turn when none runs', () => {
    const running = fold([
      user('p1', 'work'),
      assistant('busy'),
      user('n1', 'task finished', {
        kind: 'task',
        taskId: 't1',
        status: 'completed',
        notificationId: 'n1',
      }),
    ]);
    const runningTurn = running.turns[0]!;
    expect(runningTurn.status).toBe('running');
    expect(runningTurn.items.filter((item) => item.type === 'notification')).toHaveLength(1);

    const idle = createConversationState('main');
    applyMessage(
      idle,
      user('n2', 'another task finished', {
        kind: 'task',
        taskId: 't2',
        status: 'completed',
        notificationId: 'n2',
      }),
      1_000,
    );
    expect(idle.turns).toHaveLength(1);
    expect(idle.turns[0]).toMatchObject({ status: 'ended', outcome: 'completed' });
    expect(idle.turns[0]!.items[0]).toMatchObject({ type: 'notification', item_id: 'n2' });
  });

  it('lands an ownerless message beside a running turn without closing it', () => {
    const state = fold([user('p1', 'work'), assistant('busy')]);
    const openBefore = openTurn(state)?.turn_id;

    applyMessage(state, user(undefined, 'child result', { kind: 'system_trigger', name: 'subagent' }), 5_000);

    expect(state.turns).toHaveLength(2);
    expect(openTurn(state)?.turn_id).toBe(openBefore);
    expect(state.turns[1]).toMatchObject({ status: 'ended', outcome: 'completed' });
    expect(state.turns[1]!.items[0]).toMatchObject({ type: 'user_message', text: 'child result' });
  });

  it('folds legacy assistant and tool messages into one turn', () => {
    const state = fold([
      user('p1', 'run it'),
      {
        role: 'assistant',
        content: [{ type: 'think', think: 'plan' }, { type: 'text', text: 'running' }],
        toolCalls: [{ type: 'function', id: 'c1', name: 'Bash', arguments: '{"command":"ls"}' }],
      },
      { role: 'tool', content: [{ type: 'text', text: 'a.ts' }], toolCalls: [], toolCallId: 'c1' },
    ]);

    expect(state.turns).toHaveLength(1);
    expect(state.turns[0]!.items).toEqual([
      expect.objectContaining({ type: 'user_message', text: 'run it' }),
      expect.objectContaining({ type: 'reasoning', text: 'plan' }),
      expect.objectContaining({ type: 'assistant_message', text: 'running' }),
      expect.objectContaining({
        type: 'tool_call',
        item_id: 'c1',
        input: { command: 'ls' },
        output: 'a.ts',
        outcome: 'completed',
      }),
    ]);

  });
});

let clock = 1_000;

function record(type: string, payload: Record<string, unknown>): WireRecord {
  return { type, agentId: 'main', ...payload, time: clock++ };
}

const turnPrompt = (turnId: number | undefined, promptId: string | undefined, origin?: Record<string, unknown>): WireRecord =>
  record('turn.prompt', { turnId, promptId, origin: origin ?? { kind: 'user' }, input: [] });

const message = (
  role: 'user' | 'assistant' | 'tool',
  content: string,
  extra: Record<string, unknown> = {},
): WireRecord =>
  record('context.append_message', {
    message: { role, content: [{ type: 'text', text: content }], toolCalls: [], ...extra },
  });

const userMessage = (id: string | undefined, text: string, origin?: Record<string, unknown>): WireRecord =>
  message('user', text, { id, origin: origin ?? { kind: 'user' } });

const loop = (event: Record<string, unknown>): WireRecord => record('context.append_loop_event', { event });

const stepBegin = (turnId: number, step: number, uuid: string): WireRecord =>
  loop({ type: 'step.begin', uuid, turnId: String(turnId), step });

const toolCall = (turnId: number, step: number, stepUuid: string, toolCallId: string, name: string, args?: unknown): WireRecord =>
  loop({ type: 'tool.call', turnId: String(turnId), step, stepUuid, toolCallId, name, args });

const turnEnded = (turnId: number, reason: string, extra: Record<string, unknown> = {}): WireRecord =>
  record('turn.ended', { turnId, reason, ...extra });


function foldRecords(records: readonly WireRecord[]): ReturnType<typeof createConversationState> {
  const state = createConversationState('main');
  for (const entry of records) applyConversationRecord(state, entry);
  return state;
}

const iso = (ms: number): string => new Date(ms).toISOString();


describe('conversation fold unrecorded turn ends', () => {
  it('shows a prompt whose hook gate failed before its turn as an ended failed turn carrying the hook error and its prompt ids', () => {
    const state = foldRecords([
      turnPrompt(0, 'p1'),
      userMessage('p1', 'work'),
      turnEnded(0, 'completed'),
      record('turn.ended', {
        turnId: 1,
        reason: 'failed',
        error: { code: 'internal', message: 'gate exploded', name: 'Error2', retryable: false },
        continuation: 'none',
        promptIds: ['p2'],
      }),
      record('prompt.completed', { promptId: 'p2', reason: 'failed' }),
    ]);

    expect(state.turns.map((turn) => [turn.turn_number, turn.outcome, turn.end_reason])).toEqual([
      [0, 'completed', undefined],
      [1, 'failed', 'error'],
    ]);
    expect(state.turns[1]).toMatchObject({
      status: 'ended',
      prompt_ids: ['p2'],
      error: { message: 'gate exploded' },
      items: [],
    });
    expect(state.trailingRejectedPrompt).toBe(true);
    expect(state.anchors).toHaveLength(1);
  });
});

describe('orphan turns', () => {
  const unfinished = (): WireRecord[] => [
    turnPrompt(1, 'p2'),
    userMessage('p2', 'run it'),
    stepBegin(1, 1, 's1'),
    toolCall(1, 1, 's1', 'call-1', 'Bash', { command: 'ls' }),
    record('interaction.request', { id: 'i1', kind: 'approval', toolCallId: 'call-1', request: {} }),
  ];

  it('ends a running turn nothing runs anymore as aborted, with its items, without touching the input', () => {
    const state = foldRecords([turnPrompt(0, 'p1'), userMessage('p1', 'first'), turnEnded(0, 'completed'), ...unfinished()]);
    const before = structuredClone(state);

    const settled = settleOrphanTurns(state);

    expect(state).toEqual(before);
    expect(settled.turns[1]).toMatchObject({ status: 'ended', outcome: 'interrupted', end_reason: 'aborted', ended_at: iso(state.clock) });
    expect(settled.turns[1]?.items[1]).toMatchObject({ status: 'ended', outcome: 'interrupted', interaction_id: 'i1' });
    expect(settled.openTurnId).toBeUndefined();
  });

  it('ends the last turn of a conversation whose engine never recorded turn ends as completed', () => {
    const settled = settleOrphanTurns(foldRecords(unfinished()));

    expect(settled.turns[0]).toMatchObject({ status: 'ended', outcome: 'completed' });
  });

  it('ends a crashed first turn from the modern engine (carrying trigger) as interrupted', () => {
    const modernFirstTurn: WireRecord[] = [
      record('turn.prompt', { turnId: 0, promptId: 'p1', origin: { kind: 'user' }, input: [], trigger: 'normal' }),
      userMessage('p1', 'first turn crash'),
      stepBegin(0, 1, 's0'),
    ];
    const settled = settleOrphanTurns(foldRecords(modernFirstTurn));

    expect(settled.turns[0]).toMatchObject({ status: 'ended', outcome: 'interrupted', end_reason: 'aborted' });
  });
});

describe('conversation fold identity and undo', () => {
  it('keeps turn ids stable when the same context is folded again', () => {
    const build = () => fold([user('p1', 'one'), assistant('first')]);
    expect(build().turns[0]!.turn_id).toBe(build().turns[0]!.turn_id);
  });

  it('anchors undo at the real user input that opens each turn', () => {
    const state = fold([
      user('p1', 'one'),
      assistant('first'),
      user('p2', 'two'),
      assistant('second'),
    ]);

    expect(state.anchors.map((anchor) => anchor.turnId)).toEqual(
      state.turns.map((turn) => turn.turn_id),
    );
    expect(state.anchors.every((anchor) => anchor.itemCount === 0)).toBe(true);
  });
});

describe('conversation fold turn continuation', () => {
  it('folds turn.ended continuation onto the turn header and omits it for legacy records', () => {
    const state = foldTurnEnds([
      { continuation: 'turn' },
      { continuation: 'background' },
      { continuation: 'none' },
      {},
    ]);

    expect(state.turns.map((turn) => turn.continuation)).toEqual(['turn', 'background', 'none', undefined]);
  });
});

describe('conversation fold tool lookup', () => {
  it('updates tool results and duplicate calls without scanning the item array', () => {
    const state = fold([
      user('p1', 'run tools'),
      {
        role: 'assistant', content: [],
        toolCalls: Array.from({ length: 1000 }, (_,i) => ({ type: 'function' as const, id: `c${i}`, name: 'Read', arguments: '{}' })),
      },
    ]);
    const items = state.turns[0]!.items;
    const find = spyOn(items, 'find');
    const findIndex = spyOn(items, 'findIndex');
    try {
      applyMessage(state, { role: 'tool', toolCallId: 'c999', content: [{ type: 'text', text: 'done' }], toolCalls: [] }, 4000);
      applyMessage(state, { role: 'assistant', content: [], toolCalls: [{ type: 'function', id: 'c998', name: 'Read', arguments: '{"path":"a"}' }] }, 5000);
      expect(find).not.toHaveBeenCalled();
      expect(findIndex).not.toHaveBeenCalled();
      expect(items).toHaveLength(1001);
      expect(items[999]).toMatchObject({ item_id: 'c998', input: { path: 'a' } });
      expect(items[1000]).toMatchObject({ item_id: 'c999', output: 'done', outcome: 'completed' });
    } finally {
      find.mockRestore();
      findIndex.mockRestore();
    }
  });

  it('keeps duplicate tool ids scoped to their latest turn', () => {
    const call: ContextMessage = { role: 'assistant', content: [], toolCalls: [{ type: 'function', id: 'c1', name: 'Read', arguments: '{}' }] };
    const state = fold([user('p1', 'first'), call, user('p2', 'second'), call]);
    applyMessage(state, { role: 'tool', toolCallId: 'c1', content: [{ type: 'text', text: 'second result' }], toolCalls: [] }, 5000);
    expect(state.turns[0]!.items[1]).not.toHaveProperty('output');
    expect(state.turns[1]!.items[1]).toMatchObject({ output: 'second result', outcome: 'completed' });
  });
});

describe('model context for the debug view', () => {
  const tools = [{ name: 'Lookup', description: 'Look up a value.', parameters: { type: 'object' } }];

  it('records hidden reminders, bundled skills/hooks, and snapshots and clears them on undo/clear', () => {
    const state = createConversationState('main', undefined, true);
    applyConversationRecord(state, { type: 'profile.bind', time: 1, agentId: 'main', systemPrompt: 'You are helpful.', thinkingEffort: 'off', disallowedTools: [] });
    applyConversationRecord(state, { type: 'llm.tools_snapshot', time: 2, agentId: 'main', hash: 'tools-1', tools });
    applyMessage(state, user(undefined, 'session start', { kind: 'injection', variant: 'session_start' }), 3);
    state.pendingPrompt = { promptId: 'p1' };
    applyMessage(state, {
      role: 'user',
      id: 'p1',
      origin: { kind: 'user', skillActivations: [{ activationId: 'act-1', skillName: 'review', skillPath: '/home/example/skills/review' }] },
      content: [
        { type: 'text', text: 'full review skill instructions' },
        { type: 'text', text: 'check this diff' },
        { type: 'text', text: 'and this', meta: { source: 'user prompt submit hook' } },
      ],
      toolCalls: [],
    }, 4);
    applyMessage(state, user(undefined, 'plan mode', { kind: 'injection', variant: 'plan_mode' }), 5);
    applyConversationRecord(state, { type: 'config.update', time: 6, agentId: 'main', modelAlias: 'other' });
    const unchanged = state.modelContextSnapshot;
    applyConversationRecord(state, { type: 'config.update', time: 7, agentId: 'main', systemPrompt: 'You are helpful.' });
    expect(state.modelContextSnapshot).toBe(unchanged);

    const turn = state.turns[0]!;
    const entries = state.modelContext[turn.turn_id]!;
    expect(entries.map(({ at, item }) => [at, item.source, item.name, item.text])).toEqual([
      [0, 'reminder', 'session_start', 'session start'],
      [1, 'skill', 'review', 'full review skill instructions'],
      [1, 'hook', 'UserPromptSubmit', 'and this'],
      [1, 'reminder', 'plan_mode', 'plan mode'],
    ]);
    expect(withModelContext(turn, entries).items.map((item) => item.item_id)).toEqual(['ctx_0', 'p1', 'ctx_1', 'ctx_2', 'ctx_3']);

    applyConversationRecord(state, { type: 'turn.ended', time: 7, agentId: 'main', turnId: 0, reason: 'completed' });
    applyMessage(state, user(undefined, 'between turns', { kind: 'injection', variant: 'session_start' }), 8);
    expect(state.pendingModelContext).toHaveLength(1);
    undoConversationTurns(state, 1);
    expect(state.turns).toEqual([]);
    expect(state.modelContext).toEqual({});
    expect(state.pendingModelContext).toEqual([]);
    expect(state.modelContextSnapshot).toEqual({ system_prompt: 'You are helpful.', tools });

    applyConversationRecord(state, { type: 'config.update', time: 9, agentId: 'main', systemPrompt: 'You are terse.' });
    applyConversationRecord(state, { type: 'context.clear', time: 10, agentId: 'main' });
    expect(state.modelContextSnapshot).toEqual({ system_prompt: 'You are terse.', tools });
  });
});
