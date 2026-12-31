// @vitest-environment jsdom
import { createApp, h, nextTick, type App } from 'vue';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { IconResolverKey } from '@moonshot-ai/app-ui';
import { panelApiKey } from '@moonshot-ai/app-client/panel';
import { ModelDisplayKey, SubagentEffortKey } from '@moonshot-ai/app-client/contracts';
import type { AgentMember, TaskItem } from '@moonshot-ai/app-core/client/types';
import AgentDetailPanel from '../src/chat/AgentDetailPanel.vue';
import SubagentGrid from '../src/chat/dock/SubagentGrid.vue';

vi.mock('../src/chat/ChatPane.vue', () => ({
  default: { render: () => h('div', { class: 'chat-pane-stub' }, 'transcript') },
}));

vi.mock('@moonshot-ai/app-composer/transcript', () => ({
  ComposerText: { props: ['text'], render: function render() { return h('span', this.text); } },
}));

let app: App | null = null;
let host: HTMLDivElement | null = null;

afterEach(() => {
  app?.unmount();
  app = null;
  host?.remove();
  host = null;
});

function mount(render: () => ReturnType<typeof h>): void {
  host = document.createElement('div');
  document.body.append(host);
  app = createApp({ render });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(IconResolverKey, (name: string) => ({ render: () => h('svg', { 'data-icon': name }) }));
  app.provide(panelApiKey, undefined);
  app.provide(ModelDisplayKey, (alias?: string) => alias);
  app.provide(SubagentEffortKey, (effort?: string) => effort);
  app.mount(host);
}

describe('subagent UI panels', () => {
  it('marks running cards busy and renders status pills with model chips', async () => {
    const tasks: TaskItem[] = [
      { id: 'a1', kind: 'subagent', state: 'run', name: 'Explore', durationMs: 1500, model: 'k3', meta: 'scan repo' },
      { id: 'a2', kind: 'subagent', state: 'done', name: 'Tests', durationMs: 2000 },
      { id: 'a3', kind: 'subagent', state: 'fail', name: 'Deploy', durationMs: 100 },
    ];
    mount(() => h(SubagentGrid, { tasks, cancellingTaskIds: {} }));
    await nextTick();
    const running = host!.querySelector<HTMLElement>('.sg-card.s-run')!;
    expect(running.getAttribute('aria-busy')).toBe('true');
    expect(running.querySelector('.sg-num')?.textContent?.trim()).toBe('01');
    expect(running.querySelector('.sg-state')?.textContent).toContain('running');
    expect(host!.querySelector('.s-done .sg-state')?.textContent).toContain('Done');
    expect(host!.querySelector('.s-fail .sg-state')?.textContent).toContain('Failed');
  });

  it('organizes the agent detail header and prompt card', async () => {
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe(): void {}
        unobserve(): void {}
        disconnect(): void {}
      },
    );
    const member: AgentMember = {
      id: 'agent-1',
      name: 'Explore',
      kind: 'subagent',
      subagentType: 'explore',
      model: 'k3',
      thinkingEffort: 'high',
      phase: 'working',
      status: 'running',
      prompt: 'Please inspect the repository and report what changed.',
    };
    mount(() =>
      h(AgentDetailPanel, {
        member,
        turns: [],
        running: true,
        loading: false,
        loadError: false,
        hasMore: false,
        loadingMore: false,
        loadMoreError: false,
      }),
    );
    await nextTick();
    expect(host!.querySelector('.agent-meta .agent-name')?.textContent).toBe('Explore');
    expect(host!.querySelector('.agent-meta .agent-state')?.textContent).toContain('running');
    expect(host!.querySelector('.agent-meta-chips')?.textContent).toContain('Explore');
    expect(host!.querySelector('.agent-meta-chips')?.textContent).toContain('k3');
    expect(host!.querySelector('.agent-prompt-card .agent-prompt-label')?.textContent).toContain('Task prompt');
    expect(host!.querySelector('.agent-prompt-card .agent-prompt-text')?.textContent).toContain('inspect the repository');
  });
});
