// @vitest-environment jsdom
import { createApp, h, nextTick, type App } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@moonshot-ai/app-markdown', async () => {
  const vue = await import('vue');
  return {
    Markdown: vue.defineComponent({
      name: 'Markdown',
      props: { text: { type: String, default: '' } },
      setup: (props) => () => vue.h('div', { class: 'md-stub' }, props.text),
    }),
  };
});

import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { IconResolverKey } from '@moonshot-ai/app-ui';
import { resetKimiClientDeps, setKimiClientDeps } from '@moonshot-ai/app-client/client';
import { panelApiKey } from '@moonshot-ai/app-client/panel';
import type { ToolCall } from '@moonshot-ai/app-core/client/types';
import AdvisorTool from '../src/chat/tool-calls/AdvisorTool.vue';
import { resolveToolRenderer } from '../src/chat/tool-calls/toolRegistry';

let app: App | null = null;
let host: HTMLDivElement;

function mount(tool: Partial<ToolCall>): void {
  const i18n = createKimiI18n({ locale: 'en' });
  setKimiClientDeps({
    t: (key: string, params?: Record<string, unknown>) =>
      params === undefined ? i18n.global.t(key) : i18n.global.t(key, params),
  } as never);
  app = createApp({
    setup: () => () =>
      h(AdvisorTool, {
        tool: { id: 'call_1', name: 'advisor', arg: '{}', status: 'ok', ...tool } as ToolCall,
      }),
  });
  app.use(i18n);
  app.provide(IconResolverKey, (name) => ({ render: () => h('svg', { 'data-icon': name }) }));
  app.provide(panelApiKey, { openFile: vi.fn() } as never);
  app.mount(host);
}

async function expand(): Promise<void> {
  host.querySelector('.tl-head')?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  await nextTick();
  await nextTick();
}

beforeEach(() => {
  window.matchMedia ??= (() => ({
    matches: false,
    addEventListener: () => {},
    removeEventListener: () => {},
  })) as never;
  host = document.createElement('div');
  document.body.append(host);
});

afterEach(() => {
  app?.unmount();
  app = null;
  host.remove();
  resetKimiClientDeps();
  vi.useRealTimers();
});

describe('AdvisorTool', () => {
  it('resolves the advisor tool to its dedicated card', () => {
    const tool = { name: 'advisor' } as ToolCall;
    expect(resolveToolRenderer(tool)).toBe(AdvisorTool);
  });

  it('shows the consulting title and live elapsed while running', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-12-14T00:00:00Z'));
    mount({
      status: 'running',
      startedAt: new Date('2026-12-14T00:00:00Z').toISOString(),
    });

    expect(host.textContent).toContain('Consulting advisor');
    vi.setSystemTime(new Date('2026-12-14T00:01:04Z'));
    vi.advanceTimersByTime(1000);
    await nextTick();
    expect(host.textContent).toContain('1m 5s');
  });

  it('shows no elapsed while running when startedAt is missing', () => {
    mount({ status: 'running' });
    expect(host.textContent).toContain('Consulting advisor');
    expect(host.querySelector('.adv-time')).toBeNull();
  });

  it('renders the advice through Markdown when expanded', async () => {
    mount({
      status: 'ok',
      output: ['## Advice', '', '- keep changes minimal'],
    });
    await nextTick();
    await expand();

    expect(host.textContent).toContain('Consulted advisor');
    const stub = host.querySelector('.md-stub');
    expect(stub).not.toBeNull();
    expect(stub?.textContent).toContain('## Advice');
    expect(stub?.textContent).toContain('keep changes minimal');
  });

  it('shows the failed title in the error state', async () => {
    mount({
      status: 'error',
      output: ['The advisor did not answer in time'],
    });
    await nextTick();
    await expand();

    expect(host.textContent).toContain('Advisor consultation failed');
    expect(host.querySelector('.md-stub')?.textContent).toContain('did not answer');
  });
});
