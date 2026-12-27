import { afterEach, describe, expect, it } from 'bun:test';

import { IEventService } from '#/app/event/event';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';

import { openTestAgent, type TestAgentContext } from '../../harness';

describe('prompt submit', () => {
  let ctx: TestAgentContext;

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  it('submits a prompt and returns the admission ack', async () => {
    ctx = await openTestAgent();
    ctx.mockNextResponse({ type: 'text', text: 'hi' });

    const launched = await ctx.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
    expect(launched).toEqual({ id: expect.any(String), acceptedAs: 'turn' });
    await ctx.untilTurnEnd();
  });

  it('derives the session title and lastPrompt from the first prompt', async () => {
    ctx = await openTestAgent();
    ctx.mockNextResponse({ type: 'text', text: 'hi' });

    const events: { type: string; payload?: unknown }[] = [];
    const sub = ctx.get(IEventService).subscribe((event) => events.push(event));

    const launched = await ctx.rpc.prompt({ input: [{ type: 'text', text: 'hello title' }] });
    expect(launched).toEqual({ id: expect.any(String), acceptedAs: 'turn' });
    await ctx.untilTurnEnd();
    sub.dispose();

    const metadata = await ctx.get(ISessionMetadata).read();
    expect(metadata.title).toBe('hello title');
    expect(metadata.lastPrompt).toBe('hello title');

    const updated = events.find((event) => event.type === 'session.meta.updated');
    expect(updated).toBeDefined();
    const payload = updated?.payload as
      | { title?: string; patch?: { lastPrompt?: string } }
      | undefined;
    expect(payload?.title).toBe('hello title');
    expect(payload?.patch?.lastPrompt).toBe('hello title');
  });

  it('keeps a custom title and only refreshes lastPrompt on a later prompt', async () => {
    ctx = await openTestAgent();
    ctx.mockNextResponse({ type: 'text', text: 'hi' });

    await ctx.get(ISessionMetadata).setTitle('keep-me');

    const launched = await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'should not become the title' }],
    });
    expect(launched).toEqual({ id: expect.any(String), acceptedAs: 'turn' });
    await ctx.untilTurnEnd();

    const metadata = await ctx.get(ISessionMetadata).read();
    expect(metadata.title).toBe('keep-me');
    expect(metadata.lastPrompt).toBe('should not become the title');
  });
});
