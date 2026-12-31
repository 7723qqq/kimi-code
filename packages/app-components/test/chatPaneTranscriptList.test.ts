// @vitest-environment jsdom
import { createApp, h, nextTick, ref, type App } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const clipboard = vi.hoisted(() => ({ copy: vi.fn<(text: string) => Promise<boolean>>() }));

vi.mock('@moonshot-ai/app-core/lib', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  copyTextToClipboard: (text: string) => clipboard.copy(text),
}));

vi.mock('@moonshot-ai/app-markdown', async () => {
  const vue = await import('vue');
  return {
    Markdown: vue.defineComponent({
      name: 'Markdown',
      props: ['text'],
      setup: (props) => () => vue.h('div', { class: 'msg' }, String(props.text ?? '')),
    }),
    createHistoryImageCache: () => ({}),
    HistoryImageCacheKey: Symbol('historyImageCache'),
  };
});

vi.mock('@moonshot-ai/app-composer/transcript', async () => {
  const vue = await import('vue');
  return {
    ComposerText: vue.defineComponent({
      name: 'ComposerText',
      props: ['text'],
      setup: (props) => () => vue.h('span', { class: 'u-text' }, String(props.text ?? '')),
    }),
    copyComposerSnapshot: vi.fn(),
    copyTextWithFlavor: vi.fn(),
  };
});

vi.mock('@moonshot-ai/app-client/client', async () => {
  const vue = await import('vue');
  return {
    useKimiWebClient: () => ({
      experimentalFlags: vue.ref({}),
      activeSessionId: vue.ref(null),
      resolveImageUrl: (src: string) => src,
      skills: vue.ref([{ name: 'review', path: '/work/A/review/SKILL.md' }]),
      notify: vi.fn(),
      detachTask: vi.fn(),
      unqueue: vi.fn(),
    }),
    getKimiWebApi: () => ({}),
  };
});

import { createKimiI18n } from '@moonshot-ai/app-i18n';
import type { ChatTurn, QueuedPromptView } from '@moonshot-ai/app-core/client/types';
import { useTranscriptScroll, useTurnFolding, type TranscriptScroll } from '@moonshot-ai/app-client/composables';
import ChatPane from '../src/chat/ChatPane.vue';

const turns = [
  { id: 'u1', role: 'user', no: 1, text: 'Question' },
  {
    id: 'a1', role: 'assistant', no: 1, daemonTurnId: 1, daemonTurnState: 'completed',
    thinking: 'Reasoning', text: 'Final answer',
    tools: [{ id: 'tool-1', name: 'write', arg: '{"path":"a.ts"}', status: 'ok', output: ['done'] }],
  },
] as unknown as ChatTurn[];

let app: App | null = null;
let host: HTMLDivElement;
let scroll: TranscriptScroll;

function mount(windowed: boolean): void {
  app = createApp({
    setup() {
      if (windowed) scroll = useTranscriptScroll({ sessionId: () => 's1' });
      return () => h('div', { ref: (el: unknown) => windowed && scroll.bindScroller(el as HTMLElement | null) }, [
        h('div', [h(ChatPane, { turns, sessionId: 's1', windowHistory: true, historyState: new Map() })]),
      ]);
    },
  });
  app.use(createKimiI18n({ locale: 'en' }));
  app.mount(host);
}

beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  });
  vi.stubGlobal('matchMedia', (query: string) => ({ matches: false, media: query, addEventListener: vi.fn(), removeEventListener: vi.fn() }));
  useTurnFolding().setTurnFolding(true);
  host = document.createElement('div');
  document.body.append(host);
});

afterEach(() => {
  app?.unmount();
  app = null;
  host.remove();
  vi.unstubAllGlobals();
});

describe('ChatPane with the transcript list', () => {
  it('targets queue actions by ID after a server row leaves and blocks sending rows', async () => {
    const queueHost = document.createElement('div');
    const queued = ref<QueuedPromptView[]>([
      { id: 's1', source: 'server', text: 'First', attachmentCount: 0 },
      { id: 's2', source: 'server', text: 'Shared', attachmentCount: 0 },
      { id: 'pending', source: 'sending', text: 'Sending', attachmentCount: 0 },
      { id: 'local', source: 'local', text: 'Shared', attachmentCount: 0 },
    ]);
    const onQueueAction = vi.fn<(id: string, action: string) => void>();
    app = createApp({ render: () => h(ChatPane, { turns, queueHost, queued: queued.value, onQueueAction }) });
    app.use(createKimiI18n({ locale: 'en' }));
    app.mount(host);
    await nextTick();
    expect(host.querySelector('.q-stack')).toBeNull();
    const rows = () => queueHost.querySelectorAll<HTMLElement>('.q-turn');
    expect(rows()).toHaveLength(4);
    expect(rows()[2]?.querySelector('button:enabled')).toBeNull();
    rows()[1]?.querySelector<HTMLButtonElement>('.q-send')?.click();
    queued.value.shift();
    await nextTick();
    rows()[0]?.querySelector<HTMLButtonElement>('.q-edit')?.click();
    rows()[2]?.querySelector<HTMLButtonElement>('.q-rm')?.click();
    expect(onQueueAction.mock.calls).toEqual([['s2', 'insert'], ['s2', 'edit'], ['local', 'remove']]);
    queued.value = [];
    await nextTick();
    expect(queueHost.querySelector('.q-stack')).toBeNull();
  });

  it('keeps a finished reply folded when the next turn starts before its prompt arrives', async () => {
    const active = ref(false);
    app = createApp({
      render: () => h(ChatPane, { turns, sessionId: 's1', turnActive: active.value, working: active.value }),
    });
    app.use(createKimiI18n({ locale: 'en' }));
    app.mount(host);
    await nextTick();

    active.value = true;
    await nextTick();

    expect(host.querySelector('.turn-fold')!.className).toBe('turn-fold');
    expect(host.querySelector('.tf-head')!.getAttribute('aria-expanded')).toBe('false');
  });

  it('streams the fold of a reply whose turn is still running', async () => {
    const running = [turns[0]!, { ...turns[1]!, daemonTurnState: 'running' }] as ChatTurn[];
    app = createApp({
      render: () => h(ChatPane, { turns: running, sessionId: 's1', turnActive: true, working: true }),
    });
    app.use(createKimiI18n({ locale: 'en' }));
    app.mount(host);
    await nextTick();

    expect(host.querySelector('.turn-fold')!.classList).toContain('streaming');
  });

  it('renders one virtual list with static block lists and row and block keys', async () => {
    mount(true);
    await nextTick();
    await nextTick();
    expect(host.querySelectorAll('.transcript-list')).toHaveLength(1);
    const nested = [...host.querySelectorAll<HTMLElement>('.block-list')];
    expect(nested.length).toBeGreaterThan(0);
    for (const list of nested) {
      expect(list.getAttribute('role')).toBe('list');
      expect(list.querySelector('.history-space, .history-navigation')).toBeNull();
    }
    const rows = [...host.querySelectorAll<HTMLElement>('[data-row-key]')].map(el => el.dataset.rowKey);
    expect(rows).toEqual(['u1', 'a1']);
    const assistant = host.querySelector('[data-row-key="a1"]')!;
    expect(assistant.querySelector('[data-turn-id="a1"]')).not.toBeNull();
    const blocks = [...assistant.querySelectorAll<HTMLElement>('[data-block-key]')].map(el => el.dataset.blockKey);
    expect(blocks).toContain('fold');
    expect(blocks).toContain('footer');
    expect(blocks.some(key => key?.startsWith('text-'))).toBe(true);
  });

  it('renders the assistant reply action and status slots beside the timestamp', async () => {
    app = createApp({
      setup() {
        return () => h('div', [
          h(ChatPane, { turns, sessionId: 's1', windowHistory: true, historyState: new Map() }, {
            'assistant-reply-actions': () => h('span', { class: 'test-reply-action' }, 'action'),
            'assistant-reply-status': () => h('span', { class: 'test-reply-status' }, 'status'),
          }),
        ]);
      },
    });
    app.use(createKimiI18n({ locale: 'en' }));
    app.mount(host);
    await nextTick();
    await nextTick();

    const action = host.querySelector<HTMLElement>('.a-reply-actions .test-reply-action')!;
    const status = host.querySelector<HTMLElement>('.test-reply-status')!;
    expect(action.textContent).toBe('action');
    expect(status.textContent).toBe('status');
  });

  it('holds the clicked fold header through the scroll controller', async () => {
    mount(true);
    await nextTick();
    await nextTick();
    const hold = vi.spyOn(scroll.host.controller.value!, 'hold');
    host.querySelector<HTMLElement>('.tf-head')!.click();
    await nextTick();
    expect(hold).toHaveBeenCalledTimes(1);
  });

  it('waits for web fonts before the scroll controller first measures', async () => {
    let fontsReady!: () => void;
    const ready = new Promise<void>((resolve) => { fontsReady = resolve; });
    const fonts = { status: 'loading', ready };
    Object.defineProperty(document, 'fonts', { configurable: true, value: fonts });
    try {
      mount(true);
      await nextTick();
      expect(scroll.host.controller.value).toBeNull();
      fonts.status = 'loaded';
      fontsReady();
      await ready;
      await nextTick();
      expect(scroll.host.controller.value).not.toBeNull();
    } finally {
      delete (document as { fonts?: unknown }).fonts;
    }
  });

  it.each([true, false])('keeps row spacing independent of older-message loading (windowed: %s)', async (windowed) => {
    const loading = ref({ hasMoreMessages: true, loadingMore: true });
    app = createApp({
      setup() {
        if (windowed) scroll = useTranscriptScroll({ sessionId: () => 's1' });
        return () => h('div', { ref: (el: unknown) => windowed && scroll.bindScroller(el as HTMLElement | null) }, [
          h('div', [h(ChatPane, { turns, sessionId: 's1', windowHistory: windowed, historyState: new Map(), ...loading.value })]),
        ]);
      },
    });
    app.use(createKimiI18n({ locale: 'en' }));
    app.mount(host);
    await nextTick();
    await nextTick();
    const rowMarkup = () => [...host.querySelectorAll<HTMLElement>('[data-row-key]')]
      .map(el => [el.getAttribute('style'), ...[...el.firstElementChild!.attributes].map(attr => `${attr.name}=${attr.value}`)]);
    const before = rowMarkup();
    expect(before).toHaveLength(2);
    loading.value = { hasMoreMessages: false, loadingMore: false };
    await nextTick();
    await nextTick();
    expect(host.querySelector('.top-sentinel')).toBeNull();
    expect(rowMarkup()).toEqual(before);
  });

  it('continues the compaction elapsed timer from the session start time when ChatPane remounts on session switch', async () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
      const startedAt = Date.now();
      const sessionId = ref('a');
      const compaction = ref<{ status: 'running'; startedAt?: number } | null>({ status: 'running', startedAt });
      app = createApp({
        render: () => h(ChatPane, {
          key: sessionId.value,
          turns,
          sessionId: sessionId.value,
          compaction: compaction.value,
        }),
      });
      app.use(createKimiI18n({ locale: 'en' }));
      app.mount(host);

      await vi.advanceTimersByTimeAsync(5_000);
      await nextTick();
      expect(host.querySelector('.activity-notice')?.textContent).toBe('5s');

      sessionId.value = 'b';
      compaction.value = null;
      await nextTick();
      expect(host.querySelector('.activity-notice')).toBeNull();

      await vi.advanceTimersByTimeAsync(4_000);
      sessionId.value = 'a';
      compaction.value = { status: 'running', startedAt };
      await nextTick();
      expect(host.querySelector('.activity-notice')?.textContent).toBe('9s');

      await vi.advanceTimersByTimeAsync(1_000);
      await nextTick();
      expect(host.querySelector('.activity-notice')?.textContent).toBe('10s');
    } finally {
      vi.useRealTimers();
    }
  });

  it('settles the streamed reply through the pause transition without losing its message row', async () => {
    const active = ref(true);
    const liveTurns = ref([
      {
        id: 'a-live',
        role: 'assistant',
        no: 1,
        daemonTurnId: 1,
        blocks: [
          { kind: 'thinking', thinking: 'Thinking', streaming: true },
          { kind: 'text', text: '目前可以确定这一件事：指定目录只有 wire.json、state.json 和 agent 目录。', streaming: true },
        ],
      } as unknown as ChatTurn,
    ]);
    app = createApp({
      setup() {
        scroll = useTranscriptScroll({ sessionId: () => 's1' });
        return () => h('div', { ref: (el: unknown) =>{  scroll.bindScroller(el as HTMLElement | null); } }, [
          h(ChatPane, {
            turns: liveTurns.value,
            sessionId: 's1',
            windowHistory: true,
            historyState: new Map(),
            turnActive: active.value,
          }),
        ]);
      },
    });
    app.use(createKimiI18n({ locale: 'en' }));
    app.mount(host);
    await nextTick();
    await nextTick();

    expect(host.querySelector('.turn-fold.streaming')).not.toBeNull();
    expect(host.querySelector('.a-msg')?.textContent).toContain('目前可以确定');

    active.value = false;
    await nextTick();
    await nextTick();

    expect(host.querySelector('.turn-fold.streaming')).toBeNull();
    expect(host.querySelector('.a-msg')?.textContent).toContain('目前可以确定');
  });
});
