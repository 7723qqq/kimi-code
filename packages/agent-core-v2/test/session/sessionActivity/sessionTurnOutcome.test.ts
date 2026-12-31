import { createControlledPromise } from '@antfu/utils';
import { afterEach, describe, expect, it } from 'bun:test';

import { abortError } from '#/_base/utils/abort';
import { IAgentLoopService } from '#/agent/loop/loop';
import { ISessionActivityView } from '#/session/sessionActivity/sessionActivity';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import { drainSessionMetadataWrites } from '#/session/sessionMetadata/sessionMetadataService';
import type { LlmRequestContent, LlmRequestControl, LlmRequester } from '#human/llm/requester/requester';

import {
  createScriptedGenerate,
  llmGenerateServices,
  openTestAgent,
  type TestAgentContext,
} from '../../harness';

interface HoldHandle {
  readonly reached: Promise<void>;
  release(): void;
}

describe('SessionActivityView and SessionOutcomeMirror (engine)', () => {
  let agent: TestAgentContext | undefined;

  afterEach(async () => {
    await agent?.dispose();
    agent = undefined;
  });

  it('tracks live activity and mirrors terminal outcomes across completion, cancel, abort, gate-block, failure, steer, and promptOnly', async () => {
    const scripted = createScriptedGenerate();
    const holds: Array<{
      readonly text: string;
      readonly reached: ReturnType<typeof createControlledPromise<void>>;
      readonly released: ReturnType<typeof createControlledPromise<void>>;
    }> = [];
    const scheduleHold = (text: string): HoldHandle => {
      const reached = createControlledPromise<void>();
      const released = createControlledPromise<void>();
      holds.push({ text, reached, released });
      return {
        reached,
        release: () =>{  released.resolve(); },
      };
    };

    const requester: LlmRequester = {
      async generate(config, content: LlmRequestContent, control: LlmRequestControl) {
        const nextHold = holds.shift();
        if (nextHold !== undefined) {
          control.onEvent?.({ type: 'llm.streaming.headers', headers: {} });
          control.onEvent?.({ type: 'llm.streaming.part', part: { type: 'text', text: nextHold.text } });
          nextHold.reached.resolve();
          await Promise.race([
            nextHold.released,
            new Promise<void>((resolve) => {
              if (control.signal.aborted) {
                resolve();
                return;
              }
              control.signal.addEventListener('abort', () =>{  resolve(); }, { once: true });
            }),
          ]);
          if (control.signal.aborted) {
            throw control.signal.reason instanceof Error
              ? control.signal.reason
              : abortError('Request aborted');
          }
        }
        await scripted.requester.generate(config, content, control);
      },
    };

    agent = await openTestAgent(llmGenerateServices(requester));
    const activity = agent.get(ISessionActivityView);
    const metadata = agent.get(ISessionMetadata);
    const loop = agent.get(IAgentLoopService);
    const mirrored = async () => {
      await drainSessionMetadataWrites();
      return (await metadata.read()).lastTurnReason;
    };

    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: undefined,
    });
    expect(await mirrored()).toBeUndefined();

    scripted.mockNextResponse({ type: 'text', text: 'First answer.' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'complete' }] });
    await agent.untilTurnEnd();
    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: 'completed',
    });
    expect(await mirrored()).toBe('completed');

    const userCancelHold = scheduleHold('Streaming until cancelled.');
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'cancel me' }] });
    await userCancelHold.reached;
    expect(activity.state()).toMatchObject({
      busy: true,
      mainTurnActive: true,
      lastTurnReason: undefined,
    });
    expect(await mirrored()).toBeUndefined();
    expect(loop.cancel()).toBe(true);
    await agent.untilTurnEnd();
    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: 'cancelled',
    });
    expect(await mirrored()).toBe('cancelled');

    const parentAbortHold = scheduleHold('Streaming until parent aborts.');
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'abort me' }] });
    await parentAbortHold.reached;
    expect(activity.state()).toMatchObject({
      busy: true,
      mainTurnActive: true,
      lastTurnReason: undefined,
    });
    expect(loop.cancel(undefined, abortError('parent aborted'))).toBe(true);
    await agent.untilTurnEnd();
    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: 'cancelled',
    });
    expect(await mirrored()).toBeUndefined();

    const gate = loop.hooks.onBeforeSubmitPrompt.register('test-gate-block', async (ctx, next) => {
      ctx.block = true;
      await next();
    });
    try {
      const submitted = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'blocked by gate' }],
        attributes: { promptId: 'blocked-prompt' },
      });
      expect(submitted).toEqual({ id: 'blocked-prompt', acceptedAs: 'turn' });
      await expect(loop.promptHandle('blocked-prompt')!.completion).resolves.toMatchObject({
        state: 'blocked',
      });
    } finally {
      gate.dispose();
    }
    await agent.untilTurnEnd();
    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: 'cancelled',
    });
    expect(await mirrored()).toBeUndefined();

    scripted.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'blocked content' }],
      finishReason: 'filtered',
    });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'filtered' }] });
    await agent.untilTurnEnd();
    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: 'failed',
    });
    expect(await mirrored()).toBe('failed');

    const steerHold = scheduleHold('Streaming before steer.');
    scripted.mockNextResponse({ type: 'text', text: 'Answer after steer.' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'steer target' }] });
    await steerHold.reached;
    const steered = loop.sendNow({
      role: 'user',
      content: [{ type: 'text', text: 'steer follow-up' }],
    });
    await expect(loop.promptHandle(steered.id)!.completion).resolves.toMatchObject({
      state: 'completed',
    });
    await loop.settled();
    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: 'completed',
    });
    expect(await mirrored()).toBe('completed');

    const notification = loop.notify({
      role: 'user',
      content: [{ type: 'text', text: 'prompt-only note' }],
      attributes: { promptOnly: true },
    });
    await expect(loop.promptHandle(notification.id)!.completion).resolves.toMatchObject({
      state: 'completed',
    });
    await loop.settled();
    expect(activity.state()).toMatchObject({
      busy: false,
      mainTurnActive: false,
      lastTurnReason: 'completed',
    });
    expect(await mirrored()).toBe('completed');
    expect(scripted.calls).toHaveLength(3);

    await agent.expectResumeMatches();
  });
});
