import type { ToolMessage } from '@moonshot-ai/core/llm/message';
import type { LoopEmitted } from '@moonshot-ai/core/loop/index';
import type { ToolResult } from '@moonshot-ai/core/tool/types';
import { edit, say, write, type Step } from '@moonshot-ai/testkit/model';
import { afterEach, expect, it } from 'bun:test';

import {
  CoreLoopEvent,
  IAgentEnvironmentService,
  IAgentLifecycleService,
  IAgentLoopService,
  IAgentToolExecutorService,
  IEventBus,
  subscribeLegacyTurnEvents,
  type ProjectedTurnEvent,
} from '#/index';
import { FILE_MUTATION_NOTE } from '#/agent/tools/fileMutation';

import { createMapFs, stubPlanEnvironment } from '../../features/plan/stubs';
import {
  agentService,
  openTestAgent,
  permissionModeServices,
  useTestkitModel,
  type TestAgentContext,
  type TestAgentInput,
} from '../../harness';

const model = useTestkitModel();
let session: TestAgentContext;
let told: ProjectedTurnEvent[];

afterEach(() => session.dispose());

const loop = () => session.get(IAgentLoopService);
const events = <T extends ProjectedTurnEvent['type']>(type: T) =>
  told.filter((event): event is Extract<ProjectedTurnEvent, { type: T }> => event.type === type);

function follow(): void {
  told = [];
  const agents = session.get(IAgentLifecycleService);
  subscribeLegacyTurnEvents(agents.handleOf('main')!.accessor.get(IEventBus), {
    agentId: 'main',
    onEvent: (event) => told.push(event),
  });
}

async function open(...inputs: TestAgentInput[]): Promise<void> {
  session = await openTestAgent(permissionModeServices('yolo'), ...inputs, { model: model() });
  follow();
  await session.restorePersisted();
}

async function reopen(): Promise<void> {
  const live = session;
  session = await live.resumeFromWire();
  await live.dispose();
  follow();
}

async function ask(message: string, ...steps: Step[]): Promise<ProjectedTurnEvent | undefined> {
  model().script(...steps);
  const ended = session.untilTurnEnd();
  await session.rpc.prompt({ input: [{ type: 'text', text: message }] });
  await ended;
  await loop().settled();
  return events('turn.ended').at(-1);
}

const saved = async (kind: string) => (await session.persistedWireRecords()).filter(({ type }) => type === kind);

it('file mutation notes reach the model, match the saved tool result, and survive reopening', async () => {
  const files = new Map([['/work/notes.md', 'alpha\n']]);
  await open(agentService(IAgentEnvironmentService, stubPlanEnvironment({ fs: createMapFs(files), tempDir: '/work/tmp' })));
  const coreEvents: LoopEmitted[] = [];
  const settledResults = new Map<string, ToolResult>();
  const subscription = session.get(IEventBus).subscribe(CoreLoopEvent, ({ event }) => {
    coreEvents.push(event);
    if (event.type !== 'tool.ended' || event.taskId === undefined) return;
    const result = session.get(IAgentToolExecutorService).handler(event.taskId)?.snapshot().result;
    if (result !== undefined) settledResults.set(event.toolCallId, result);
  });
  try {
    expect(await ask(
      'Update the notes.',
      write({ path: '/work/draft.md', content: 'one\n' }, { id: 'write_note' }),
      edit({ path: '/work/notes.md', old_string: 'alpha', new_string: 'beta' }, { id: 'edit_note' }),
      say('Done.'),
    )).toMatchObject({ reason: 'completed' });
    expect(files.get('/work/draft.md')).toBe('one\n');
    expect(files.get('/work/notes.md')).toBe('beta\n');

    const toolMessages = new Map<string, ToolMessage>();
    for (const event of coreEvents) {
      if (event.type !== 'message.appended' || event.source !== 'tool' || event.message?.role !== 'tool') continue;
      toolMessages.set(event.message.toolCallId, event.message);
    }
    const endedResults = new Map(
      coreEvents.flatMap((event) => {
        if (event.type !== 'tool.ended') return [];
        const { output, isError, note, durationMs } = event.outcome;
        return [[event.toolCallId, { output, isError, note, durationMs }] as const];
      }),
    );
    const wireResults = new Map<string, { readonly output: unknown; readonly note?: string; readonly durationMs?: number }>(
      (await saved('context.append_loop_event')).flatMap(({ event }) => {
        const recorded = event as { type: string; toolCallId: string; result: { output: unknown; note?: string; durationMs?: number } };
        return recorded.type === 'tool.result' ? [[recorded.toolCallId, recorded.result] as const] : [];
      }),
    );

    for (const id of ['write_note', 'edit_note']) {
      const settled = settledResults.get(id)!;
      expect(settled.note).toBe(FILE_MUTATION_NOTE);
      expect(JSON.stringify(settled.content)).not.toContain(FILE_MUTATION_NOTE);
      const message = toolMessages.get(id)!;
      expect(message.attributes?.note).toBe(FILE_MUTATION_NOTE);
      expect(message.content).toEqual(settled.content);
      expect(JSON.stringify(message.content)).not.toContain(FILE_MUTATION_NOTE);
      expect(endedResults.get(id)).toMatchObject({ note: FILE_MUTATION_NOTE, durationMs: expect.any(Number) });
      expect(message.attributes?.durationMs).toBe(endedResults.get(id)?.durationMs);
      expect(JSON.stringify(endedResults.get(id)?.output)).not.toContain(FILE_MUTATION_NOTE);
      expect(wireResults.get(id)).toEqual(JSON.parse(JSON.stringify(endedResults.get(id))));
    }

    const nextRequest = model().requests('main').at(-1)!;
    const modelToolMessages = nextRequest.view.messages.filter((message) => message.role === 'tool');
    expect(modelToolMessages).toHaveLength(2);
    for (const message of modelToolMessages) {
      expect(message.text).toContain(FILE_MUTATION_NOTE);
      expect(message.parts.at(-1)).toEqual({ type: 'text', text: FILE_MUTATION_NOTE });
    }
    const providerBody = nextRequest.body as { messages?: readonly Record<string, unknown>[] };
    const providerToolMessages = (providerBody.messages ?? []).filter((message) => message['role'] === 'tool');
    expect(providerToolMessages).toHaveLength(2);
    for (const message of providerToolMessages) {
      expect(message).not.toHaveProperty('attributes');
      expect(JSON.stringify(message)).toContain(FILE_MUTATION_NOTE);
    }
    expect(JSON.stringify(providerBody.messages)).not.toContain('"attributes"');
    expect(JSON.stringify(providerBody.messages)).not.toContain('"note":');

    const liveHistory = loop().history();
    const liveToolEntries = liveHistory.filter((message) => message.role === 'tool');
    expect(liveToolEntries).toHaveLength(2);
    for (const entry of liveToolEntries) {
      if (entry.role !== 'tool') continue;
      expect(entry.note).toBe(FILE_MUTATION_NOTE);
      expect(JSON.stringify(entry.content)).not.toContain(FILE_MUTATION_NOTE);
      expect(entry.durationMs).toBe(wireResults.get(entry.toolCallId!)?.durationMs);
    }

    await reopen();
    expect(loop().history()).toEqual(liveHistory);
  } finally {
    subscription.dispose();
  }
});
