import { afterEach, describe, expect, it } from 'bun:test';

import type { CoreLoopEvent} from '#/agent/loop/coreLoopEvent';
import { coreTurnStart } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { InMemorySkillCatalog } from '#/features/skill/catalog/registry';
import { ISessionSkillCatalog } from '#/features/skill/session/skillCatalog';
import { IAgentSkillService } from '#/features/skill/skillService';

import { openTestAgent, skillServices, type TestAgentContext } from '../../harness';
import { stubSkill } from './catalog/stubs';

describe('activateSkill', () => {
  let ctx: TestAgentContext;

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  function agentWithCommitSkill(): Promise<TestAgentContext> {
    const catalog = new InMemorySkillCatalog();
    catalog.register(stubSkill('commit', { content: '# Commit body' }));
    return openTestAgent(skillServices(catalog));
  }


  it('launches a turn with the rendered skill prompt and returns its id', async () => {
    ctx = await agentWithCommitSkill();
    ctx.mockNextResponse({ type: 'text', text: 'committed' });

    const launched = await ctx.rpc.activateSkill({ name: 'commit', args: '-m fix' });
    expect(launched.prompt_id).toBeTruthy();
    expect(launched.state).toBe('running');
    expect(launched.steered).toBe(false);

    await ctx.untilTurnEnd();
    const llmInput = JSON.stringify(ctx.llmInputs().inputs[0]);
    expect(llmInput).toContain('skill-loaded');
    expect(llmInput).toContain('# Commit body');
    expect(llmInput).toContain('ARGUMENTS: -m fix');
  });

  it('rejects for an unknown skill instead of failing silently', async () => {
    ctx = await agentWithCommitSkill();

    await expect(ctx.rpc.activateSkill({ name: 'missing' })).rejects.toThrow(/not found/i);
  });
});

describe('promptWithSkills', () => {
  let ctx: TestAgentContext;

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  function agentWithSkills(): Promise<TestAgentContext> {
    const catalog = new InMemorySkillCatalog();
    catalog.register(stubSkill('review', { content: '# Review body' }));
    catalog.register(stubSkill('security', { content: '# Security body' }));
    return openTestAgent(skillServices(catalog));
  }

  async function exerciseSkillPromptCallerCancel(): Promise<void> {
    ctx = await agentWithSkills();
    const loop = ctx.get(IAgentLoopService);
    const catalog = ctx.get(ISessionSkillCatalog);
    await catalog.ready;
    const loaded = catalog.ready;
    let entered!: () => void;
    let release!: () => void;
    const enteredPromise = new Promise<void>((resolve) => {
      entered = resolve;
    });
    const releasePromise = new Promise<void>((resolve) => {
      release = resolve;
    });
    Object.defineProperty(catalog, 'ready', {
      get: () => {
        entered();
        return releasePromise;
      },
      configurable: true,
    });
    try {
      const caller = new AbortController();
      const launching = ctx.get(IAgentSkillService).promptWithSkills({
        input: [{ type: 'text', text: 'Review this.' }],
        skills: [{ name: 'review' }],
        promptId: 'skill-admitting',
      }, { signal: caller.signal });
      await enteredPromise;
      expect(loop.promptSnapshot('skill-admitting')).toBeUndefined();
      caller.abort();
      release();
      await expect(launching).rejects.toThrow();
      expect(loop.promptSnapshot('skill-admitting')).toBeUndefined();

      ctx.mockNextResponse({ type: 'text', text: 'kept' });
      const next = await ctx.rpc.promptWithSkills({
        input: [{ type: 'text', text: 'Keep this.' }],
        skills: [{ name: 'review' }],
        promptId: 'next-prompt',
      });
      expect(next).toMatchObject({ prompt_id: 'next-prompt', state: 'running', steered: false });
      await ctx.untilTurnEnd();
      expect(ctx.llmCalls).toHaveLength(1);
      expect(JSON.stringify(ctx.llmInputs())).toContain('Keep this.');
    } finally {
      release();
      Object.defineProperty(catalog, 'ready', {
        value: loaded,
        configurable: true,
        writable: true,
      });
    }
  }

  function holdFirstStep(): { readonly started: Promise<void>; readonly release: () => void } {
    let releaseGate!: () => void;
    let markStarted!: () => void;
    const started = new Promise<void>((resolve) => {
      markStarted = resolve;
    });
    const gate = new Promise<void>((resolve) => {
      releaseGate = resolve;
    });
    let armed = true;
    ctx
      .get(IAgentLoopService)
      .hooks.onWillBeginStep.register('test-hold-step', async (_hookCtx, next) => {
        if (armed) {
          armed = false;
          markStarted();
          await gate;
        }
        await next();
      });
    return { started, release: releaseGate };
  }

  it('bundles every skill into the prompt message and launches exactly one turn', async () => {
    ctx = await agentWithSkills();
    ctx.mockNextResponse({ type: 'text', text: 'done' });

    const launched = await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: 'Review this change.' }],
      skills: [{ name: 'review' }, { name: 'security' }],
    });
    expect(launched).not.toHaveProperty('turn_id');
    expect(launched.prompt_id).toBeTruthy();
    expect(launched.state).toBe('running');
    expect(launched.steered).toBe(false);
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(1);
    const llmInput = JSON.stringify(ctx.llmInputs());
    expect(llmInput).toContain('# Review body');
    expect(llmInput).toContain('# Security body');
    expect(llmInput).toContain('Review this change.');

    const messages = ctx.context.get();
    const promptMessage = messages.find((message) => message.origin?.kind === 'user');
    expect(messages.filter((message) => message.origin?.kind === 'skill_activation')).toHaveLength(
      0,
    );
    expect(promptMessage?.origin).toMatchObject({
      kind: 'user',
      skillActivations: [{ skillName: 'review' }, { skillName: 'security' }],
    });
    const texts = promptMessage?.content
      .filter((part) => part.type === 'text')
      .map((part) => part.text);
    expect(texts?.[0]).toContain('# Review body');
    expect(texts?.[1]).toContain('# Security body');
    expect(texts?.[2]).toContain('Review this change.');

    const events = ctx.allEvents.filter(
      (event) =>
        event.type === '[rpc]' &&
        (event.event === 'skill.activated' ||
          (event.event === 'core.loop.event' &&
            (event.args as CoreLoopEvent).event.type === 'turn.started')),
    );
    expect(
      events.map((event) => (event.event === 'core.loop.event' ? 'turn.started' : event.event)),
    ).toEqual(['skill.activated', 'skill.activated', 'turn.started']);
    expect(
      events.slice(0, 2).map((event) => (event.args as { readonly skillName?: string }).skillName),
    ).toEqual(['review', 'security']);
    const turnStarted = (events[2]?.args as CoreLoopEvent).event as Extract<
      CoreLoopEvent['event'],
      { type: 'turn.started' }
    >;
    const started = coreTurnStart(turnStarted.turnId, turnStarted.message);
    expect(started.prompt).toBe('Review this change.');
  });

  it('steers the bundled submission into the running turn without starting a new one', async () => {
    ctx = await agentWithSkills();
    ctx.mockNextResponse({ type: 'text', text: 'first reply' });
    ctx.mockNextResponse({ type: 'text', text: 'second reply' });
    const hold = holdFirstStep();

    const promptPromise = ctx.rpc.prompt({ input: [{ type: 'text', text: 'start' }] });
    await hold.started;

    const steered = await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: '/review src/app.ts' }],
      skills: [{ name: 'review', args: 'src/app.ts' }],
      steerIfActive: true,
    });
    expect(steered.state).toBe('running');
    expect(steered.steered).toBe(true);
    expect(steered.prompt_id).toBeTruthy();

    hold.release();
    await promptPromise;
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(1);
    const llmInput = JSON.stringify(ctx.llmInputs());
    expect(llmInput).toContain('# Review body');
    expect(llmInput).toContain('ARGUMENTS: src/app.ts');
    expect(llmInput).toContain('/review src/app.ts');

    const bundled = ctx.context
      .get()
      .find(
        (message) =>
          message.origin?.kind === 'user' && message.origin.skillActivations !== undefined,
      );
    expect(bundled?.origin).toMatchObject({
      kind: 'user',
      inTurn: true,
      skillActivations: [{ skillName: 'review', skillArgs: 'src/app.ts' }],
    });
    const texts = bundled?.content.filter((part) => part.type === 'text').map((part) => part.text);
    expect(texts?.[0]).toContain('# Review body');
    expect(texts?.[1]).toBe('/review src/app.ts');

    const events = ctx.allEvents.filter(
      (event) =>
        event.type === '[rpc]' &&
        (event.event === 'skill.activated' ||
          (event.event === 'core.loop.event' &&
            (event.args as CoreLoopEvent).event.type === 'turn.started')),
    );
    expect(
      events.map((event) => (event.event === 'core.loop.event' ? 'turn.started' : event.event)),
    ).toEqual(['turn.started', 'skill.activated']);
  });

  it('clears a previous parent workspace when a multi-skill bundle steers into the turn', async () => {
    const parentA = stubSkill('parent', { path: '/work/A/parent/SKILL.md', dir: '/work/A/parent', content: 'parent from A', workspaceDir: '/work/A' });
    const parentB = stubSkill('parent', { path: '/work/B/parent/SKILL.md', dir: '/work/B/parent', content: 'parent from B', workspaceDir: '/work/B' });
    const childA = stubSkill('child', { path: '/work/A/child/SKILL.md', dir: '/work/A/child', content: 'child from A', workspaceDir: '/work/A' });
    const childB = stubSkill('child', { path: '/work/B/child/SKILL.md', dir: '/work/B/child', content: 'child from B', workspaceDir: '/work/B' });
    const catalog = new InMemorySkillCatalog();
    catalog.register(parentA);
    catalog.register(childA);
    catalog.register(stubSkill('other'));
    catalog.registerVariants([parentA, parentB, childA, childB, stubSkill('other')], { replace: true });
    ctx = await openTestAgent(skillServices(catalog));
    ctx.mockNextResponse({ type: 'text', text: 'Load child.' }, {
      type: 'function',
      id: 'call_child',
      name: 'Skill',
      arguments: '{"skill":"child"}',
    });
    ctx.mockNextResponse({ type: 'text', text: 'Done.' });
    const hold = holdFirstStep();
    const promptPromise = ctx.rpc.prompt({ input: [{ type: 'text', text: 'start' }] });
    await hold.started;
    await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: 'Use parent B' }],
      skills: [{ name: 'parent', path: parentB.path }],
      steerIfActive: true,
    });

    const steered = await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: 'Use multiple skills' }],
      skills: [{ name: 'parent', path: parentB.path }, { name: 'other' }],
      steerIfActive: true,
    });
    expect(steered.steered).toBe(true);
    hold.release();
    await promptPromise;
    await ctx.untilTurnEnd();

    const nested = ctx.context.get().filter((message) =>
      message.origin?.kind === 'skill_activation' && message.origin.skillName === 'child'
    );
    expect(nested).toHaveLength(1);
    expect(JSON.stringify(nested[0])).toContain('child from A');
    expect(JSON.stringify(nested[0])).toContain('/work/A/child/SKILL.md');
    expect(JSON.stringify(nested[0])).toContain('model-tool');
    expect(JSON.stringify(nested[0])).not.toContain('nested-skill');
  });

  it.each([{ steerIfActive: undefined }, { steerIfActive: false }])(
    'queues the bundled submission behind the running turn with steerIfActive $steerIfActive',
    async ({ steerIfActive }) => {
      ctx = await agentWithSkills();
      ctx.mockNextResponse({ type: 'text', text: 'first done' });
      ctx.mockNextResponse({ type: 'text', text: 'second done' });
      const hold = holdFirstStep();

      const promptPromise = ctx.rpc.prompt({ input: [{ type: 'text', text: 'start' }] });
      await hold.started;

      const queued = await ctx.rpc.promptWithSkills({
        input: [{ type: 'text', text: '/review src/app.ts' }],
        skills: [{ name: 'review', args: 'src/app.ts' }],
        steerIfActive,
      });
      expect(queued.state).toBe('queued');
      expect(queued.steered).toBe(false);

      hold.release();
      await promptPromise;
      await ctx.untilTurnEnd();
      await ctx.untilTurnEnd();

      expect(ctx.llmCalls).toHaveLength(2);
      const firstInput = JSON.stringify(ctx.llmCalls[0]);
      expect(firstInput).toContain('start');
      expect(firstInput).not.toContain('# Review body');
      const secondInput = JSON.stringify(ctx.llmCalls[1]);
      expect(secondInput).toContain('# Review body');
      expect(secondInput).toContain('/review src/app.ts');

      const started = ctx.allEvents.filter(
        (event) =>
          event.type === '[rpc]' &&
          event.event === 'core.loop.event' &&
          (event.args as CoreLoopEvent).event.type === 'turn.started',
      );
      expect(started).toHaveLength(2);
    },
  );

  it('keeps the bundled parent workspace when a queued submission launches', async () => {
    const catalog = new InMemorySkillCatalog();
    catalog.registerVariants([
      { ...stubSkill('parent'), path: '/work/A/parent/SKILL.md', dir: '/work/A/parent', content: 'parent from A', workspaceDir: '/work/A' },
      { ...stubSkill('parent'), path: '/work/B/parent/SKILL.md', dir: '/work/B/parent', content: 'parent from B', workspaceDir: '/work/B' },
      { ...stubSkill('child'), path: '/work/A/child/SKILL.md', dir: '/work/A/child', content: 'child from A', workspaceDir: '/work/A' },
      { ...stubSkill('child'), path: '/work/B/child/SKILL.md', dir: '/work/B/child', content: 'child from B', workspaceDir: '/work/B' },
    ], { replace: true });
    ctx = await openTestAgent(skillServices(catalog));
    ctx.mockNextResponse({ type: 'text', text: 'first done' });
    ctx.mockNextResponse({ type: 'text', text: 'Load child.' }, {
      type: 'function',
      id: 'call_child',
      name: 'Skill',
      arguments: '{"skill":"child"}',
    });
    ctx.mockNextResponse({ type: 'text', text: 'Done.' });
    const hold = holdFirstStep();
    const promptPromise = ctx.rpc.prompt({ input: [{ type: 'text', text: 'start' }] });
    await hold.started;

    const queued = await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: 'Use the parent skill' }],
      skills: [{ name: 'parent', path: '/work/B/parent/SKILL.md' }],
    });
    expect(queued.state).toBe('queued');

    hold.release();
    await promptPromise;
    await ctx.untilTurnEnd();
    await ctx.untilTurnEnd();

    const nested = ctx.context.get().filter((message) =>
      message.origin?.kind === 'skill_activation' && message.origin.skillName === 'child'
    );
    expect(nested).toHaveLength(1);
    expect(JSON.stringify(nested[0])).toContain('child from B');
    expect(JSON.stringify(nested[0])).toContain('/work/B/child/SKILL.md');
    expect(JSON.stringify(nested[0])).toContain('model-tool');
    expect(JSON.stringify(nested[0])).not.toContain('nested-skill');
    expect(JSON.stringify(nested[0])).not.toContain('child from A');
  });

  it('launches a new turn when idle even with the steer option', async () => {
    ctx = await agentWithSkills();
    ctx.mockNextResponse({ type: 'text', text: 'done' });

    const launched = await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: '/review src/app.ts' }],
      skills: [{ name: 'review', args: 'src/app.ts' }],
      steerIfActive: true,
    });
    expect(launched.prompt_id).toBeTruthy();
    expect(launched.state).toBe('running');
    expect(launched.steered).toBe(false);
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(1);
    const llmInput = JSON.stringify(ctx.llmInputs());
    expect(llmInput).toContain('# Review body');
    expect(llmInput).toContain('ARGUMENTS: src/app.ts');
    expect(llmInput).toContain('/review src/app.ts');
  });

  it('rejects the whole submission when any skill is unknown', async () => {
    ctx = await agentWithSkills();

    await expect(
      ctx.rpc.promptWithSkills({
        input: [{ type: 'text', text: 'Review this change.' }],
        skills: [{ name: 'review' }, { name: 'missing' }],
      }),
    ).rejects.toThrow(/not found/i);

    expect(ctx.llmCalls).toHaveLength(0);
    expect(ctx.context.get()).toHaveLength(0);
    expect(
      ctx.allEvents.some((event) => event.type === '[rpc]' && event.event === 'skill.activated'),
    ).toBe(false);
  });

  it('rejects a grouped submission with an empty prompt message', async () => {
    ctx = await agentWithSkills();

    await expect(
      ctx.rpc.promptWithSkills({
        input: [],
        skills: [{ name: 'review' }],
      }),
    ).rejects.toThrow(/non-empty prompt/i);

    expect(ctx.llmCalls).toHaveLength(0);
    expect(ctx.context.get()).toHaveLength(0);
    expect(
      ctx.allEvents.some((event) => event.type === '[rpc]' && event.event === 'skill.activated'),
    ).toBe(false);
  });

  it('rejects a grouped submission without any skills', async () => {
    ctx = await agentWithSkills();

    await expect(
      ctx.rpc.promptWithSkills({
        input: [{ type: 'text', text: 'Review this change.' }],
        skills: [],
      }),
    ).rejects.toThrow(/at least one skill/i);

    expect(ctx.llmCalls).toHaveLength(0);
    expect(ctx.context.get()).toHaveLength(0);
    expect(
      ctx.allEvents.some((event) => event.type === '[rpc]' && event.event === 'skill.activated'),
    ).toBe(false);
  });

  it('undoes the bundled prompt as a single anchor', async () => {
    ctx = await agentWithSkills();
    await ctx.restorePersisted();
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: 'Review this change.' }],
      skills: [{ name: 'review' }, { name: 'security' }],
    });
    await ctx.untilTurnEnd();
    expect(ctx.context.get().length).toBeGreaterThan(0);

    const undone = await ctx.rpc.undoHistory({ count: 1 });
    expect(undone).toBe(1);
    expect(ctx.context.get()).toHaveLength(0);
  });

  it('accepts later prompt_id reuse of a bundled prompt id as a pure correlation id', async () => {
    ctx = await agentWithSkills();
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    const launched = await ctx.rpc.promptWithSkills({
      input: [{ type: 'text', text: 'Review this change.' }],
      skills: [{ name: 'review' }],
    });
    await ctx.untilTurnEnd();

    ctx.mockNextResponse({ type: 'text', text: 'again done' });
    const reused = await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'again' }],
      promptId: launched.prompt_id,
    });
    expect(reused).toEqual({ id: launched.prompt_id, acceptedAs: 'turn' });
    await ctx.untilTurnEnd();
    expect(ctx.llmCalls).toHaveLength(2);
  });

  it('rejects a bundled skill prompt whose caller aborts while the catalog loads', async () => {
    await exerciseSkillPromptCallerCancel();
  });
});
