import { describe, expect, it } from 'bun:test';

import type { ILogService } from '#/_base/log/log';
import type { IAgentLoopService } from '#/agent/loop/loop';
import { AgentPromptChannel } from '#/agent/loop/promptChannel';
import type { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import type { IBootstrapService } from '#/app/bootstrap/bootstrap';
import type { IEventService } from '#/app/event/event';
import type { ITelemetryService } from '#/app/telemetry/telemetry';
import type { ISessionContext } from '#/session/sessionContext/sessionContext';
import type { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';

function createHarness(options: {
  readonly busy: boolean;
  readonly ready?: () => Promise<void>;
}): {
  readonly channel: AgentPromptChannel;
  readonly metadataTexts: string[];
  readonly submitted: unknown[];
} {
  const metadataTexts: string[] = [];
  const submitted: unknown[] = [];
  const loop = {
    ready: options.ready ?? (() => Promise.resolve()),
    snapshot: () => ({
      state: options.busy ? 'running' : 'idle',
      paused: false,
      queue: [] as unknown[],
    }),
    submit: (entry: unknown) => {
      submitted.push(entry);
      return { id: 'prompt-1' };
    },
    promptSnapshot: (id: string) => ({
      id,
      userMessageId: id,
      createdAt: '2026-01-01T00:00:00.000Z',
      state: 'pending',
      message: { role: 'user', content: [], origin: { kind: 'user' } },
    }),
    waitPrompt: async () => ({
      id: 7,
      ready: Promise.resolve(),
      started: Promise.resolve(),
    }),
    promptHandle: () => ({
      launched: Promise.resolve({
        id: 7,
        ready: Promise.resolve(),
        started: Promise.resolve(),
      }),
    }),
    beginPromptAdmission: () => ({ cancellation: undefined, dispose: () => {} }),
    cancel: () => true,
  } as unknown as IAgentLoopService;
  const metadata = {
    applyPromptMetadata: (lastPrompt: string) => {
      metadataTexts.push(lastPrompt);
      return Promise.resolve(false);
    },
  } as unknown as ISessionMetadata;
  const channel = new AgentPromptChannel(
    loop,
    { agentId: 'main' } as IAgentScopeContext,
    metadata,
    { publish: () => {} } as unknown as IEventService,
    { sessionId: 'session-test' } as ISessionContext,
    { track2: () => {} } as unknown as ITelemetryService,
    { warn: () => {} } as unknown as ILogService,
    { clientKind: undefined } as unknown as IBootstrapService,
  );
  return { channel, metadataTexts, submitted };
}

describe('Agent prompt channel', () => {
  it('waits for loop readiness before rejecting a rejectIfBusy prompt as busy', async () => {
    let releaseReady!: () => void;
    let readyCalls = 0;
    const options: { busy: boolean; ready: () => Promise<void> } = {
      busy: true,
      ready: () => {
        readyCalls += 1;
        return new Promise<void>((resolve) => {
          releaseReady = resolve;
        });
      },
    };
    const { channel, submitted } = createHarness(options);
    let earlyError: unknown;
    const pending = channel
      .submit({
        input: [{ type: 'text', text: 'first prompt during MCP startup' }],
        promptId: 'p-first',
        rejectIfBusy: true,
      })
      .catch((error: unknown) => {
        earlyError = error;
        return undefined;
      });
    await Promise.resolve();
    await Promise.resolve();
    expect(readyCalls).toBe(1);
    expect(earlyError).toBeUndefined();
    expect(submitted).toEqual([]);

    options.busy = false;
    releaseReady();
    await expect(pending).resolves.toEqual({ turn_id: 7 });
    expect(submitted).toHaveLength(1);
  });

  it('rejects an opt-out prompt before admission while the agent is busy', async () => {
    const { channel, metadataTexts, submitted } = createHarness({ busy: true });
    let failure: unknown;
    try {
      await channel.submit({
        input: [{ type: 'text', text: 'Reject this prompt.' }],
        rejectIfBusy: true,
      });
    } catch (error) {
      failure = error;
    }
    expect(failure).toMatchObject({ code: 'turn.agent_busy' });
    expect(metadataTexts).toEqual([]);
    expect(submitted).toEqual([]);
  });

  it('accepts an opt-out prompt on an idle agent and updates metadata after admission', async () => {
    const { channel, metadataTexts, submitted } = createHarness({ busy: false });
    expect(
      await channel.submit({
        input: [{ type: 'text', text: 'Run this prompt.' }],
        promptId: 'prompt-1',
        rejectIfBusy: true,
      }),
    ).toEqual({ turn_id: 7 });
    expect(metadataTexts).toEqual(['Run this prompt.']);
    expect(submitted).toHaveLength(1);
    expect(submitted[0]).toMatchObject({
      role: 'user',
      attributes: { promptId: 'prompt-1', origin: { kind: 'user' }, tracked: true },
    });
  });

  it('waits for loop readiness before rejecting a rejectIfBusy first prompt as busy', async () => {
    let releaseReady!: () => void;
    let readyCalls = 0;
    const options: { busy: boolean; ready: () => Promise<void> } = {
      busy: true,
      ready: () => {
        readyCalls += 1;
        return new Promise<void>((resolve) => {
          releaseReady = resolve;
        });
      },
    };
    const { channel, submitted } = createHarness(options);
    let earlyError: unknown;
    const pending = channel
      .submit({
        input: [{ type: 'text', text: 'first prompt during MCP startup' }],
        promptId: 'p-first',
        rejectIfBusy: true,
      })
      .catch((error: unknown) => {
        earlyError = error;
        return undefined;
      });
    await Promise.resolve();
    expect(readyCalls).toBe(1);
    expect(earlyError).toBeUndefined();
    expect(submitted).toEqual([]);

    options.busy = false;
    releaseReady();
    await expect(pending).resolves.toEqual({ turn_id: 7 });
    expect(submitted).toHaveLength(1);
  });

  it('updates metadata before admission for a prompt that allows queueing', async () => {
    const { channel, metadataTexts, submitted } = createHarness({ busy: true });
    expect(
      await channel.submit({ input: [{ type: 'text', text: 'Queue this prompt.' }] }),
    ).toBeUndefined();
    expect(metadataTexts).toEqual(['Queue this prompt.']);
    expect(submitted).toHaveLength(1);
  });
});
