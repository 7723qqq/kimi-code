import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { toDisposable } from '#/_base/di/lifecycle';
import {
  AgentCheckpointService,
  CHECKPOINT_MAX_TURNS,
  IAgentCheckpointService,
  type CheckpointRestoredPayload,
} from '#/agent/checkpoint/checkpointService';
import type { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentConversationUndoParticipantRegistry } from '#/agent/contextMemory/conversationUndoParticipants';
import { IAgentProfileService } from '#/agent/profile/profile';
import type { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import type {
  AgentToolAfterContext,
  AgentToolDecisionContext,
  AgentToolHook,
  IAgentToolExecutorService,
} from '#/agent/toolExecutor/toolExecutor';
import type { ToolResult } from '@moonshot-ai/core/tool/types';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import { OPERATION_LOG_FLAG_ID } from '#/features/operationLog/flag';
import { HostFileSystem } from '#/os/backends/node-local/hostFsService';
import type { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { HostFsError, OsFsErrors } from '#/os/interface/hostFsErrors';
import { InMemoryStorageService } from '#/persistence/backends/memory/inMemoryStorageService';
import type { ExecutableTool } from '#/tool/toolContract';

import { ToolAccesses } from '#/tool/toolContract';


import { stubFlag } from '../../app/flag/stubs';
import { appService, execEnvServices, permissionModeServices, testAgent } from '../../harness';

let workDir: string;

const writeTool: ExecutableTool<{ path: string; content: string }> = legacyTool({
  name: 'FileWrite',
  description: 'Write content to a file.',
  parameters: {
    type: 'object',
    properties: {
      path: { type: 'string' },
      content: { type: 'string' },
    },
    required: ['path', 'content'],
    additionalProperties: false,
  },
  resolveExecution: (input) => ({
    approvalRule: 'FileWrite',
    accesses: ToolAccesses.writeFile(join(workDir, input.path)),
    execute: async () => {
      await writeFile(join(workDir, input.path), input.content, 'utf8');
      return { output: 'written' };
    },
  }),
});

function writeCall(path: string, content: string) {
  return {
    type: 'function' as const,
    id: 'call_write_1',
    name: 'FileWrite',
    arguments: JSON.stringify({ path, content }),
  };
}

beforeEach(async () => {
  workDir = await mkdtemp(join(tmpdir(), 'kimi-checkpoint-'));
});

afterEach(async () => {
  await rm(workDir, { recursive: true, force: true });
});

describe('file checkpoints', () => {
  it('does not register legacy capture or restore while Operation Log is enabled', async () => {
    const ctx = testAgent(
      appService(
        IFlagService,
        stubFlag((id) => id === OPERATION_LOG_FLAG_ID),
      ),
      permissionModeServices('yolo'),
    );
    ctx.get(IAgentCheckpointService);

    expect(
      ctx
        .get(IAgentConversationUndoParticipantRegistry)
        .list()
        .some((participant) => participant.id === 'checkpoint'),
    ).toBe(false);
    await ctx.dispose();
  });

  it('captures preimages and restores them on undo', async () => {
    await writeFile(join(workDir, 'a.txt'), 'original', 'utf8');
    const ctx = testAgent(permissionModeServices('yolo'));
    ctx.get(IAgentToolRegistryService).register(writeTool);
    ctx.get(IAgentProfileService).update({ activeToolNames: ['FileWrite'] });

    ctx.mockNextResponse({ type: 'text', text: 'writing' }, writeCall('a.txt', 'modified'));
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.restorePersisted();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'modify a.txt' }] });
    await ctx.untilTurnEnd();
    expect(await readFile(join(workDir, 'a.txt'), 'utf8')).toBe('modified');

    await ctx.rpc.undoHistory({ count: 1 });
    expect(await readFile(join(workDir, 'a.txt'), 'utf8')).toBe('original');
  });

  it('restores deleted files and reports conflicts for manual edits', async () => {
    await writeFile(join(workDir, 'b.txt'), 'original', 'utf8');
    const ctx = testAgent(permissionModeServices('yolo'));
    ctx.get(IAgentToolRegistryService).register(writeTool);
    ctx.get(IAgentProfileService).update({ activeToolNames: ['FileWrite'] });

    ctx.mockNextResponse({ type: 'text', text: 'writing' }, writeCall('b.txt', 'modified'));
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.restorePersisted();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'modify b.txt' }] });
    await ctx.untilTurnEnd();

    await writeFile(join(workDir, 'b.txt'), 'manual edit', 'utf8');
    const restored = new Promise<unknown>((resolve) => {
      const bus = ctx.get(IEventBus);
      const d = bus.subscribe('checkpoint.restored', (e) => {
        d.dispose();
        resolve(e);
      });
    });
    await ctx.rpc.undoHistory({ count: 1 });
    const event = (await restored) as { conflicts: Array<{ path: string; reason: string }> };
    expect(await readFile(join(workDir, 'b.txt'), 'utf8')).toBe('manual edit');
    expect(
      event.conflicts.some((c) => c.path.endsWith('b.txt') && c.reason === 'manual_edit'),
    ).toBe(true);
  });

  it('creates files on restore when the preimage did not exist', async () => {
    const ctx = testAgent(permissionModeServices('yolo'));
    ctx.get(IAgentToolRegistryService).register(writeTool);
    ctx.get(IAgentProfileService).update({ activeToolNames: ['FileWrite'] });

    ctx.mockNextResponse({ type: 'text', text: 'writing' }, writeCall('new.txt', 'created'));
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.restorePersisted();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'create new.txt' }] });
    await ctx.untilTurnEnd();
    expect(await readFile(join(workDir, 'new.txt'), 'utf8')).toBe('created');

    await ctx.rpc.undoHistory({ count: 1 });
    await expect(readFile(join(workDir, 'new.txt'), 'utf8')).rejects.toThrow();
  });

  it('reports a conflict instead of deleting when the preimage capture failed for a non-ENOENT reason', async () => {
    await writeFile(join(workDir, 'c.txt'), 'user data', 'utf8');
    const target = join(workDir, 'c.txt');
    const real = new HostFileSystem();
    const hostFs = new Proxy(real, {
      get(targetFs, prop, receiver) {
        const value = Reflect.get(targetFs, prop, receiver);
        if (prop === 'stat') {
          return (path: string) => {
            if (path === target) {
              return Promise.reject(
                new HostFsError(OsFsErrors.codes.OS_FS_PERMISSION_DENIED, 'denied'),
              );
            }
            return real.stat(path);
          };
        }
        return typeof value === 'function' ? value.bind(real) : value;
      },
    }) as IHostFileSystem;
    const ctx = testAgent(permissionModeServices('yolo'), execEnvServices({ hostFs }));
    ctx.get(IAgentToolRegistryService).register(writeTool);
    ctx.get(IAgentProfileService).update({ activeToolNames: ['FileWrite'] });

    const restored = new Promise<unknown>((resolve) => {
      const bus = ctx.get(IEventBus);
      const d = bus.subscribe('checkpoint.restored', (e) => {
        d.dispose();
        resolve(e);
      });
    });
    ctx.mockNextResponse({ type: 'text', text: 'writing' }, writeCall('c.txt', 'modified'));
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.restorePersisted();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'modify c.txt' }] });
    await ctx.untilTurnEnd();

    await ctx.rpc.undoHistory({ count: 1 });
    const event = (await restored) as { conflicts: Array<{ path: string; reason: string }> };
    expect(await readFile(join(workDir, 'c.txt'), 'utf8')).toBe('modified');
    expect(
      event.conflicts.some((c) => c.path.endsWith('c.txt') && c.reason === 'unknown_preimage'),
    ).toBe(true);
  });
});

interface CheckpointHarness {
  readonly service: AgentCheckpointService;
  readonly storage: InMemoryStorageService;
  readonly scope: string;
  readonly published: CheckpointRestoredPayload[];
  readonly history: unknown[];
  write(turnId: number, path: string, content: string): Promise<void>;
  undo(): Promise<void>;
}

function createCheckpointHarness(): CheckpointHarness {
  const storage = new InMemoryStorageService();
  const published: CheckpointRestoredPayload[] = [];
  const history: unknown[] = [];
  let beforeExecute:
    | ((context: AgentToolDecisionContext) => void | Promise<void>)
    | undefined;
  let afterExecute:
    | ((context: AgentToolAfterContext) => ToolResult | void | Promise<ToolResult | void>)
    | undefined;
  let participant: { reconcileAfterUndo(): Promise<void> } | undefined;

  const toolExecutor = {
    registerHook: (hook: AgentToolHook) => {
      if (hook.beforeExecute !== undefined) beforeExecute = hook.beforeExecute;
      if (hook.afterExecute !== undefined) afterExecute = hook.afterExecute;
      return toDisposable(() => {});
    },
  } as unknown as IAgentToolExecutorService;

  const context = { get: () => history } as unknown as IAgentContextMemoryService;
  const undoRegistry = {
    register: (registered: { reconcileAfterUndo(): Promise<void> }) => {
      participant = registered;
      return toDisposable(() => {});
    },
  } as unknown as IAgentConversationUndoParticipantRegistry;
  const agent = {
    scope: (subKey?: string) => (subKey === undefined ? 'agent' : `agent/${subKey}`),
  } as unknown as IAgentScopeContext;
  const eventBus = {
    publish: (event: unknown) => {
      published.push(event as CheckpointRestoredPayload);
    },
  } as unknown as IEventBus;
  const flags = { enabled: () => false } as unknown as IFlagService;

  const service = new AgentCheckpointService(
    toolExecutor,
    context,
    undoRegistry,
    agent,
    storage,
    new HostFileSystem(),
    eventBus,
    flags,
  );

  return {
    service,
    storage,
    scope: 'agent/checkpoints',
    published,
    history,
    write: async (turnId, path, content) => {
      if (beforeExecute === undefined || afterExecute === undefined) {
        throw new Error('checkpoint hooks were not registered');
      }
      const call = {
        type: 'function' as const,
        id: `call-${String(turnId)}-${path}`,
        name: 'FileWrite',
        arguments: '{}',
      };
      const accesses = [{ kind: 'file' as const, operation: 'write' as const, path }];
      await beforeExecute({
        call,
        taskId: call.id,
        args: { path, content },
        prepared: { accesses },
        context: { turnId, origin: { kind: 'user' } },
        signal: new AbortController().signal,
      } as unknown as AgentToolDecisionContext);
      await writeFile(path, content, 'utf8');
      await afterExecute({
        call,
        taskId: call.id,
        args: { path, content },
        prepared: { accesses },
        context: { turnId, origin: { kind: 'user' } },
        signal: new AbortController().signal,
        fields: {},
        set: () => {},
        result: {
          toolCallId: call.id,
          content: [{ type: 'text', text: 'ok' }],
          outcome: { type: 'success' },
        },
      } as unknown as AgentToolAfterContext);
    },
    undo: async () => {
      if (participant === undefined)
        throw new Error('checkpoint undo participant was not registered');
      await participant.reconcileAfterUndo();
    },
  };
}

describe('file checkpoint restore order and blob lifecycle', () => {
  it('restores the newest group first so a multi-turn undo lands on the oldest preimage', async () => {
    const target = join(workDir, 'multi.txt');
    await writeFile(target, 'P0', 'utf8');
    const harness = createCheckpointHarness();

    harness.history.length = 10;
    await harness.write(5, target, 'P1');
    harness.history.length = 12;
    await harness.write(6, target, 'P2');

    harness.history.length = 4;
    await harness.undo();

    expect(await readFile(target, 'utf8')).toBe('P0');
    expect(harness.published).toHaveLength(1);
    expect(harness.published.at(0)?.conflicts).toEqual([]);
    expect(harness.published.at(0)?.restored).toEqual([target]);
  });

  it('keeps a manual edit made after the newest write and reports it once', async () => {
    const target = join(workDir, 'guard.txt');
    await writeFile(target, 'P0', 'utf8');
    const harness = createCheckpointHarness();

    harness.history.length = 10;
    await harness.write(5, target, 'P1');
    harness.history.length = 12;
    await harness.write(6, target, 'P2');
    await writeFile(target, 'manual edit', 'utf8');

    harness.history.length = 4;
    await harness.undo();

    expect(await readFile(target, 'utf8')).toBe('manual edit');
    expect(harness.published.at(0)?.conflicts).toEqual([{ path: target, reason: 'manual_edit' }]);
  });

  it('deletes the preimage blobs of undone turns', async () => {
    const target = join(workDir, 'gc.txt');
    await writeFile(target, 'before', 'utf8');
    const harness = createCheckpointHarness();

    harness.history.length = 10;
    await harness.write(5, target, 'after');
    expect(await harness.storage.list(harness.scope)).toHaveLength(1);

    harness.history.length = 4;
    await harness.undo();

    expect(await harness.storage.list(harness.scope)).toEqual([]);
  });

  it('deletes the preimage blobs of evicted turns', async () => {
    const harness = createCheckpointHarness();
    for (let turnId = 1; turnId <= CHECKPOINT_MAX_TURNS + 1; turnId += 1) {
      const target = join(workDir, `evict-${turnId}.txt`);
      await writeFile(target, `before-${turnId}`, 'utf8');
      harness.history.length = turnId * 2;
      await harness.write(turnId, target, `after-${turnId}`);
    }
    await new Promise<void>((resolve) => setImmediate(resolve));

    expect(await harness.storage.list(harness.scope)).toHaveLength(CHECKPOINT_MAX_TURNS);
  });

  it('clears the checkpoint scope on dispose', async () => {
    const target = join(workDir, 'dispose.txt');
    await writeFile(target, 'before', 'utf8');
    const harness = createCheckpointHarness();

    harness.history.length = 10;
    await harness.write(5, target, 'after');
    expect(await harness.storage.list(harness.scope)).toHaveLength(1);

    await harness.service.dispose();

    expect(await harness.storage.list(harness.scope)).toEqual([]);
  });
});

describe('shared file capture deduplication', () => {
  function countRead(
    path: string,
    target: string,
    counts: { pre: number; post: number },
    phase: 'pre' | 'post',
  ): void {
    if (path !== target) return;
    if (phase === 'pre') counts.pre += 1;
    else counts.post += 1;
  }

  it('deduplicates pre-image and post-image reads across checkpoint, fileHistory, and snapshot', async () => {
    const { AgentFileCaptureService } = await import('#/agent/fileCapture/fileCaptureService');
    const { IAgentFileCaptureService } = await import('#/agent/fileCapture/fileCapture');
    const { AgentFileHistoryService } = await import('#/features/fileHistory/fileHistoryService');
    const { SnapshotService } = await import('#/features/snapshot/snapshotService');

    const target = join(workDir, 'shared.txt');
    await writeFile(target, 'alpha\nbeta\n', 'utf8');
    const counts = { pre: 0, post: 0 };
    let phase: 'pre' | 'post' = 'pre';
    const real = new HostFileSystem();
    const countedFs = {
      stat: (path: string) => real.stat(path),
      readBytes: (path: string, n?: number, offset?: number) => {
        countRead(path, target, counts, phase);
        return real.readBytes(path, n, offset);
      },
    } as unknown as IHostFileSystem;

    const capture = new AgentFileCaptureService();
    const readWithMax = (maxBytes: number) =>
      import('#/agent/fileCapture/fileCapture').then(({ readCapturedFile }) =>
        readCapturedFile(countedFs, target, maxBytes),
      );

    const [a, b, c] = await Promise.all([
      capture.capturePreImage('call-1', target, 32 * 1024 * 1024, () =>
        readWithMax(32 * 1024 * 1024),
      ),
      capture.capturePreImage('call-1', target, 4 * 1024 * 1024, () =>
        readWithMax(4 * 1024 * 1024),
      ),
      capture.capturePreImage('call-1', target, 4 * 1024 * 1024, () =>
        readWithMax(4 * 1024 * 1024),
      ),
    ]);
    expect(counts.pre).toBe(1);
    expect(a.kind).toBe('bytes');
    expect(b.kind).toBe('bytes');
    expect(c.kind).toBe('bytes');

    phase = 'post';
    await writeFile(target, 'alpha\ngamma\n', 'utf8');
    const [p1, p2] = await Promise.all([
      capture.capturePostImage('call-1', target, 32 * 1024 * 1024, () =>
        readWithMax(32 * 1024 * 1024),
      ),
      capture.capturePostImage('call-1', target, 4 * 1024 * 1024, () =>
        readWithMax(4 * 1024 * 1024),
      ),
    ]);
    expect(counts.post).toBe(1);
    expect(p1.kind).toBe('bytes');
    expect(p2.kind).toBe('bytes');

    expect(typeof AgentFileHistoryService).toBe('function');
    expect(typeof SnapshotService).toBe('function');
    expect(IAgentFileCaptureService).toBeDefined();
    capture.dispose();
  });

  it('upgrades cached oversize reads when a caller allows a larger cap and downgrades oversized cached bytes', async () => {
    const { AgentFileCaptureService } = await import('#/agent/fileCapture/fileCaptureService');
    const capture = new AgentFileCaptureService();
    const target = join(workDir, 'sized.bin');
    const payload = new Uint8Array(200);
    let reads = 0;

    const smallRead = () => {
      reads += 1;
      return Promise.resolve({ kind: 'oversize' as const, size: payload.byteLength });
    };
    const largeRead = () => {
      reads += 1;
      return Promise.resolve({ kind: 'bytes' as const, bytes: payload, sha256: 'abc' });
    };

    const first = await capture.capturePreImage('call-2', target, 100, smallRead);
    expect(first).toEqual({ kind: 'oversize', size: 200 });
    const upgraded = await capture.capturePreImage('call-2', target, 500, largeRead);
    expect(upgraded.kind).toBe('bytes');
    expect(reads).toBe(2);

    const downgraded = await capture.capturePreImage('call-2', target, 100, smallRead);
    expect(downgraded).toEqual({ kind: 'oversize', size: 200, mtimeMs: undefined });
    expect(reads).toBe(2);
    capture.dispose();
  });
});
