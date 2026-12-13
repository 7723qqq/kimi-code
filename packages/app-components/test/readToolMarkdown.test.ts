// @vitest-environment jsdom
import { createApp, h, nextTick, type App, type Component } from 'vue';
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
import ReadTool from '../src/chat/tool-calls/ReadTool.vue';
import EditTool from '../src/chat/tool-calls/EditTool.vue';

let app: App | null = null;
let host: HTMLDivElement;

function mount(tool: Partial<ToolCall>, component: Component): void {
  const i18n = createKimiI18n({ locale: 'en' });
  setKimiClientDeps({
    t: (key: string, params?: Record<string, unknown>) =>
      params === undefined ? i18n.global.t(key) : i18n.global.t(key, params),
  } as never);
  app = createApp({
    setup: () => () =>
      h(component, {
        tool: { id: 'call_1', name: '', arg: '', status: 'ok', ...tool } as ToolCall,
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
});

describe('ReadTool Markdown rendering', () => {
  it('renders a Markdown file body through Markdown instead of the code view', async () => {
    mount(
      {
        name: 'Read',
        arg: JSON.stringify({ path: 'notes.md' }),
        output: ['1\t# Title', '2\t', '3\tBody text'],
      },
      ReadTool,
    );
    await nextTick();
    await expand();

    const stub = host.querySelector('.md-stub');
    expect(stub).not.toBeNull();
    expect(stub?.textContent).toContain('# Title');
    expect(stub?.textContent).toContain('Body text');
  });

  it('keeps the code view for a non-Markdown file', async () => {
    mount(
      {
        name: 'Read',
        arg: JSON.stringify({ path: 'code.ts' }),
        output: ['1\tconst a = 1;'],
      },
      ReadTool,
    );
    await nextTick();
    await expand();

    expect(host.querySelector('.md-stub')).toBeNull();
    expect(host.textContent).toContain('const a = 1;');
  });
});

describe('EditTool Write Markdown rendering', () => {
  it('renders a written Markdown file through Markdown instead of the code view', async () => {
    mount(
      {
        name: 'Write',
        arg: JSON.stringify({ path: 'notes.md', content: '# Written\n\nBody text' }),
        output: ['Wrote 22 bytes'],
      },
      EditTool,
    );
    await nextTick();
    await expand();

    const stub = host.querySelector('.md-stub');
    expect(stub).not.toBeNull();
    expect(stub?.textContent).toContain('# Written');
    expect(stub?.textContent).toContain('Body text');
  });

  it('keeps the code view for a written non-Markdown file', async () => {
    mount(
      {
        name: 'Write',
        arg: JSON.stringify({ path: 'code.ts', content: 'const b = 2;' }),
        output: ['Wrote 12 bytes'],
      },
      EditTool,
    );
    await nextTick();
    await expand();

    expect(host.querySelector('.md-stub')).toBeNull();
    expect(host.textContent).toContain('const b = 2;');
  });

  it('keeps the diff view for edits to a Markdown file', async () => {
    mount(
      {
        name: 'Edit',
        arg: JSON.stringify({ path: 'notes.md', old_string: 'old line', new_string: 'new line' }),
        output: ['Replaced 1 occurrences in notes.md'],
      },
      EditTool,
    );
    await nextTick();
    await expand();

    expect(host.querySelector('.md-stub')).toBeNull();
    expect(host.textContent).toContain('new line');
  });
});
