import { resetKimiClientDeps, setKimiClientDeps } from '@moonshot-ai/app-client/client';
import { useInlineSlashTrigger } from '@moonshot-ai/app-client/composables';
import { liveComposerEditorFor, type ComposerEditorApi } from '@moonshot-ai/app-composer/runtime';
import type { AppSkill } from '@moonshot-ai/app-core/api';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
// @vitest-environment jsdom
import { createApp, h, nextTick, type App, type Ref } from 'vue';

import Composer from '../src/composer/Composer.vue';

const clientState = vi.hoisted(() => ({
  activeSessionId: null as null | Ref<string | null>,
  skills: null as null | Ref<AppSkill[]>,
  optimizePrompt: vi.fn<
    (text: string, opts?: { timeoutMs?: number; signal?: AbortSignal }) => Promise<{ prompt: string } | null>
  >(),
  notify: vi.fn<(payload: { severity: string; title: string }) => void>(),
}));

vi.mock('@moonshot-ai/app-client/client', async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const vue = await import('vue');
  clientState.activeSessionId = vue.ref<string | null>('sess-optimize');
  clientState.skills = vue.ref<AppSkill[]>([]);
  return {
    ...actual,
    useKimiWebClient: () => ({
      activeSessionId: clientState.activeSessionId!,
      activeWorkspaceId: vue.ref('ws-1'),
      visibleWorkspace: vue.ref(null),
      activeSessionEnvironment: vue.ref('local'),
      activity: vue.ref('idle'),
      working: vue.ref(false),
      isStartingFirstPrompt: vue.ref(false),
      queued: vue.ref([]),
      searchFiles: vi.fn<() => unknown[]>(() => []),
      uploadImage: vi.fn<() => void>(),
      status: vue.ref({}),
      thinking: vue.ref('high'),
      planMode: vue.ref(false),
      planArmed: vue.ref(false),
      swarmMode: vue.ref(false),
      towerMode: vue.ref(false),
      goalMode: vue.ref(false),
      goal: vue.ref(null),
      activationBadges: vue.ref([]),
      models: vue.ref([]),
      recentModelIds: vue.ref([]),
      skills: clientState.skills!,
      skillsLoaded: vue.ref(true),
      sessionMentionCandidates: vue.ref([]),
      searchSessionMentions: vi.fn<() => unknown[]>(() => []),
      chatGateVerdict: vue.ref(null),
      experimentalFlags: vue.ref({}),
      promptPrediction: vue.ref(null),
      acceptPromptPrediction: vi.fn<() => null>(() => null),
      handlePromptPredictionInput: vi.fn<() => void>(),
      handlePromptPredictionSubmit: vi.fn<() => void>(),
      notify: clientState.notify,
      toggleGoalMode: vi.fn<() => void>(),
      togglePlanMode: vi.fn<() => void>(),
      toggleSwarmMode: vi.fn<() => void>(),
      toggleTowerMode: vi.fn<() => void>(),
      setThinking: vi.fn<() => void>(),
      setPermission: vi.fn<() => void>(),
      selectModel: vi.fn<() => void>(),
      compaction: vue.ref(null),
      config: vue.ref(null),
      goalModeAvailable: vue.ref(true),
      planModeAvailable: vue.ref(true),
      swarmModeAvailable: vue.ref(true),
      towerModeAvailable: vue.ref(true),
      promptPredictionHasTurn: vue.ref(false),
      promptPredictionPending: vue.ref(false),
      sessionMentionsAvailable: vue.ref(false),
      sessionLinkTitle: vi.fn<() => undefined>(() => {}),
      loadSessionLinkTitle: vi.fn<() => Promise<undefined>>(async () => {}),
      optimizePrompt: clientState.optimizePrompt,
      refreshAllProviders: vi.fn<() => Promise<void>>(async () => {}),
      setSessionModel: vi.fn<() => Promise<void>>(async () => {}),
      turns: vue.ref([]),
      updateConfig: vi.fn<() => Promise<true>>(() => Promise.resolve(true)),
    }),
  };
});

let app: App | undefined;
let host: HTMLDivElement;
let sessionSeq = 0;
let currentSid = '';

function mountComposer(props: Record<string, unknown> = {}): void {
  app = createApp({ render: () => h(Composer, props) });
  app.use(createKimiI18n({ locale: 'zh' }));
  app.mount(host);
}

function editorApi(): ComposerEditorApi {
  const api = liveComposerEditorFor(currentSid);
  if (!api) throw new Error('composer editor is not registered');
  return api;
}

function optimizeButton(): HTMLButtonElement | null {
  return host.querySelector<HTMLButtonElement>('.toolbar-right .optimize-btn');
}

async function flush(): Promise<void> {
  await nextTick();
  await Promise.resolve();
  await nextTick();
  await Promise.resolve();
  await nextTick();
}

beforeEach(() => {
  const createStorage = (): Storage => {
    const storage = new Map<string, string>();
    return {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => {
        storage.set(key, value);
      },
      removeItem: (key: string) => {
        storage.delete(key);
      },
      clear: () => {
        storage.clear();
      },
      key: (index: number) => [...storage.keys()][index] ?? null,
      get length() {
        return storage.size;
      },
    };
  };
  vi.stubGlobal('localStorage', createStorage());
  vi.stubGlobal('sessionStorage', createStorage());
  Object.defineProperty(Range.prototype, 'getClientRects', {
    configurable: true,
    value: () => [new DOMRect(0, 0, 10, 20)],
  });
  Object.defineProperty(Range.prototype, 'getBoundingClientRect', {
    configurable: true,
    value: () => new DOMRect(0, 0, 10, 20),
  });
  window.scrollBy = () => {};
  HTMLElement.prototype.scrollIntoView = () => {};
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    },
  );
  Object.defineProperty(HTMLCanvasElement.prototype, 'getContext', {
    configurable: true,
    value: () => ({ font: '', measureText: (text: string) => ({ width: text.length * 8 }) }),
  });
  const matchMediaStub = (query: string): MediaQueryList => ({
    matches: false,
    media: query,
    onchange: null,
    addEventListener: vi.fn<() => void>(),
    removeEventListener: vi.fn<() => void>(),
    addListener: vi.fn<() => void>(),
    removeListener: vi.fn<() => void>(),
    dispatchEvent: vi.fn<() => boolean>(() => false),
  });
  vi.stubGlobal('matchMedia', matchMediaStub);
  Object.defineProperty(window, 'matchMedia', { configurable: true, value: matchMediaStub });
  currentSid = `sess-optimize-${++sessionSeq}`;
  clientState.activeSessionId!.value = currentSid;
  clientState.skills!.value = [];
  clientState.optimizePrompt.mockReset();
  clientState.notify.mockReset();
  setKimiClientDeps({ api: () => ({}) as never, t: (key) => key });
  useInlineSlashTrigger().setInlineSlashTrigger(true);
  host = document.createElement('div');
  document.body.append(host);
  mountComposer();
});

afterEach(() => {
  app?.unmount();
  app = undefined;
  host.remove();
  document.querySelectorAll('body > .sheet-root').forEach((el) => {
    el.remove();
  });
  document.body.innerHTML = '';
  useInlineSlashTrigger().setInlineSlashTrigger(true);
  vi.unstubAllGlobals();
  resetKimiClientDeps();
});

describe('Composer prompt optimize button', () => {
  it('renders the optimize button inside the right toolbar cluster', async () => {
    await flush();

    const button = optimizeButton();
    expect(button).not.toBeNull();
    expect(button!.disabled).toBe(false);
    expect(host.querySelectorAll('.optimize-btn')).toHaveLength(1);
  });

  it('optimizes the current draft when the button is clicked', async () => {
    clientState.optimizePrompt.mockResolvedValue({ prompt: '优化后的草稿' });
    editorApi().insertTextAt(0, '把这段草稿写清楚');
    await flush();

    optimizeButton()!.click();
    await flush();

    expect(clientState.optimizePrompt).toHaveBeenCalledTimes(1);
    expect(clientState.optimizePrompt.mock.calls[0]?.[0]).toBe('把这段草稿写清楚');
  });

  it('disables the button while the optimizer is running', async () => {
    clientState.optimizePrompt.mockImplementation(() => new Promise(() => {}));
    editorApi().insertTextAt(0, '把这段草稿写清楚');
    await flush();

    optimizeButton()!.click();
    await flush();

    expect(clientState.optimizePrompt).toHaveBeenCalledTimes(1);
    expect(optimizeButton()!.disabled).toBe(true);
  });

  it('does not render the button in a side chat', async () => {
    app?.unmount();
    mountComposer({ variant: 'side-chat' });
    await flush();

    expect(optimizeButton()).toBeNull();
  });
});
