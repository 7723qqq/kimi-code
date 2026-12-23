import { afterEach, describe, expect, it } from 'bun:test';

import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { CompactionCompleted } from '#/agent/fullCompaction/compactionOps';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IEventBus } from '#/app/event/eventBus';
import { DEFAULT_AGENT_PROFILE_NAME } from '#/app/agentProfileCatalog/agentProfileCatalog';
import { SYSTEM_PROMPT_DYNAMIC_BOUNDARY } from '@moonshot-ai/core/llm/request';

import { createTestAgent, type TestAgentContext } from '../../harness';

function deepseekConfig(model: string): {
  providers: Record<string, unknown>;
  models: Record<string, Record<string, unknown>>;
} {
  return {
    providers: {
      deepseek: {
        type: 'openai',
        apiKey: 'test-key',
        baseUrl: 'https://api.deepseek.test/v1',
      },
    },
    models: {
      ds: {
        provider: 'deepseek',
        model,
        maxContextSize: 1_000_000,
      },
    },
  };
}

describe('model adaptation lookup follows the wire name', () => {
  let ctx: TestAgentContext | undefined;

  afterEach(async () => {
    await ctx?.dispose();
    ctx = undefined;
  });

  it('embeds the deepseek adaptation in the global system prompt', async () => {
    ctx = createTestAgent({
      autoConfigure: false,
      initialConfig: deepseekConfig('deepseek-v4-pro') as never,
    });
    const profile = ctx.get(IAgentProfileService);

    await profile.bind({ profile: DEFAULT_AGENT_PROFILE_NAME, model: 'ds' });

    expect(profile.getModelWireName()).toBe('deepseek-v4-pro');
    const prompt = profile.getSystemPrompt();
    expect(prompt).toContain('# Working contract');
    expect(prompt).toContain('# Model Adaptation: deepseek-v4-pro');
    expect(prompt).toContain('## Reasoning history');
    expect(prompt).toContain('## Long context');
    expect(prompt).not.toContain('## Token budget');
  });

  it('resolves the wire name and carries the adaptation for it', async () => {
    ctx = createTestAgent({
      autoConfigure: false,
      initialConfig: deepseekConfig('deepseek-v3') as never,
    });
    const profile = ctx.get(IAgentProfileService);

    await profile.bind({ profile: DEFAULT_AGENT_PROFILE_NAME, model: 'ds' });

    expect(profile.getModel()).toBe('ds');
    expect(profile.getModelWireName()).toBe('deepseek-v3');
    expect(profile.getSystemPrompt()).toContain('# Model Adaptation: deepseek-v3');
  });

  it('injects nothing for a family with no curated guidance', async () => {
    ctx = createTestAgent({
      autoConfigure: false,
      initialConfig: deepseekConfig('gpt-4o') as never,
    });
    const profile = ctx.get(IAgentProfileService);

    await profile.bind({ profile: DEFAULT_AGENT_PROFILE_NAME, model: 'ds' });

    expect(profile.getModelWireName()).toBe('gpt-4o');
    expect(profile.getSystemPrompt()).not.toContain('# Model Adaptation');
  });

  it('defers system prompt re-render on mid-session setModel until compaction completes', async () => {
    ctx = createTestAgent({
      autoConfigure: false,
      initialConfig: {
        providers: {
          deepseek: {
            type: 'openai',
            apiKey: 'test-key',
            baseUrl: 'https://api.deepseek.test/v1',
          },
        },
        models: {
          ds: { provider: 'deepseek', model: 'deepseek-v4-pro', maxContextSize: 1_000_000 },
          gpt: { provider: 'deepseek', model: 'gpt-4o', maxContextSize: 128_000 },
        },
      } as never,
    });
    const profile = ctx.get(IAgentProfileService);
    const context = ctx.get(IAgentContextMemoryService);
    const eventBus = ctx.get(IEventBus);
    const scope = ctx.get(IAgentScopeContext);

    await profile.bind({ profile: DEFAULT_AGENT_PROFILE_NAME, model: 'ds' });
    const frozenPrompt = profile.getSystemPrompt();
    expect(frozenPrompt).toContain('# Model Adaptation: deepseek-v4-pro');

    context.append({ role: 'user', content: [{ type: 'text', text: 'turn 1' }], toolCalls: [] });
    await profile.setModel('gpt');

    expect(profile.getModel()).toBe('gpt');
    expect(profile.getSystemPrompt()).toBe(frozenPrompt);

    eventBus.publish(
      new CompactionCompleted({
        agentId: scope.agentId,
        result: {
          tokensBefore: 1_000,
          tokensAfter: 200,
          compactedCount: 1,
          summary: 'summary',
        },
      } as never),
    );
    await Bun.sleep(50);

    expect(profile.getSystemPrompt()).not.toContain('# Model Adaptation');
  });

  it('splits dynamic sections out of systemPrompt and replays them once per compaction window', async () => {
    ctx = createTestAgent({
      autoConfigure: false,
      initialConfig: deepseekConfig('deepseek-v4-pro') as never,
    });
    const profile = ctx.get(IAgentProfileService);
    const eventBus = ctx.get(IEventBus);
    const scope = ctx.get(IAgentScopeContext);

    await profile.bind({
      profile: DEFAULT_AGENT_PROFILE_NAME,
      model: 'ds',
      excludeDynamicSections: true,
    });

    const systemPrompt = profile.getSystemPrompt();
    expect(systemPrompt).toContain('# Context management');
    expect(systemPrompt).not.toContain(SYSTEM_PROMPT_DYNAMIC_BOUNDARY);
    expect(systemPrompt).not.toContain('# Environment');

    const first = profile.consumePendingDynamicContext();
    expect(first).toContain('# Environment');
    expect(first).toContain('# Model Adaptation: deepseek-v4-pro');
    expect(profile.consumePendingDynamicContext()).toBeUndefined();

    eventBus.publish(
      new CompactionCompleted({
        agentId: scope.agentId,
        result: {
          tokensBefore: 1_000,
          tokensAfter: 200,
          compactedCount: 1,
          summary: 'summary',
        },
      } as never),
    );
    await Bun.sleep(20);

    expect(profile.consumePendingDynamicContext()).toBe(first);
    expect(profile.consumePendingDynamicContext()).toBeUndefined();
  });
});
