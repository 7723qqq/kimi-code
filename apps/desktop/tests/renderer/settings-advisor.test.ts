// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createApp, defineComponent, h, nextTick, type App } from 'vue';

vi.mock('@moonshot-ai/app-markdown', () => ({
  Markdown: defineComponent({ render: () => h('div') }),
  HistoryImageCacheKey: Symbol('HistoryImageCache'),
  createHistoryImageCache: () => ({}),
  selectEntireTable: () => false,
  tableSelectionContextText: () => null,
  tableSelectionText: () => null,
}));

let app: App | null = null;
afterEach(() => {
  app?.unmount();
  app = null;
  document.body.innerHTML = '';
  localStorage.clear();
  vi.unstubAllGlobals();
});

async function flush(): Promise<void> {
  for (let i = 0; i < 5; i++) await nextTick();
}

async function mountSettings(configOverrides: Record<string, unknown> = {}) {
  Object.defineProperty(Element.prototype, 'scrollIntoView', {
    configurable: true,
    value: vi.fn(),
  });
  const { IconResolverKey } = await import('@moonshot-ai/app-ui');
  const { KimiI18nKey, createKimiI18n } = await import('@moonshot-ai/app-i18n');
  const { setKimiClientDeps } = await import('@moonshot-ai/app-client/client');
  const { clientPinia } = await import('@moonshot-ai/app-client/stores');
  const { default: SettingsDialog } = await import('../../src/renderer/components/settings/SettingsDialog.vue');
  setKimiClientDeps({ api: () => ({}), t: (key: string) => key } as never);
  const updateConfig = vi.fn();
  const config = {
    providers: {
      acme: { type: 'anthropic', hasApiKey: true },
      other: { type: 'anthropic', hasApiKey: true },
    },
    defaultModel: 'acme/alpha',
    advisor: { enabled: true, model: 'acme/alpha', effort: 'high' },
    ...configOverrides,
  };
  const models = [
    {
      id: 'acme/alpha',
      provider: 'acme',
      model: 'alpha',
      displayName: 'Alpha',
      maxContextSize: 128000,
      capabilities: ['thinking'],
      supportEfforts: ['low', 'high'],
    },
    {
      id: 'other/gamma',
      provider: 'other',
      model: 'gamma',
      displayName: 'Gamma',
      maxContextSize: 128000,
      capabilities: ['thinking', 'tool_use'],
      supportEfforts: ['low', 'high'],
    },
  ];
  const host = document.createElement('div');
  document.body.append(host);
  app = createApp({
    render: () =>
      h(SettingsDialog, {
        colorScheme: 'light',
        fontScale: 'medium',
        notify: false,
        notifySound: false,
        initialTab: 'agent',
        config,
        models,
        onFetchUsage: () => Promise.resolve({ kind: 'error' } as never),
        onUpdateConfig: updateConfig,
      }),
  });
  app.use(createKimiI18n({ locale: 'en' }));
  app.use(clientPinia);
  app.provide(KimiI18nKey, { t: (key: string) => key });
  app.provide(IconResolverKey, () => defineComponent({ render: () => h('svg') }));
  app.mount(host);
  await flush();
  return { updateConfig };
}

it('selects an advisor model through the provider tabs and keeps the effort in one selection', async () => {
  const { updateConfig } = await mountSettings();
  const trigger = document.querySelector<HTMLButtonElement>(
    '.sm-picker__trigger[aria-label="Advisor model"]',
  );
  expect(trigger).not.toBeNull();
  trigger!.click();
  await flush();

  const tabs = [...document.querySelectorAll<HTMLButtonElement>('.sm-picker__tab')];
  expect(tabs.map((tab) => tab.textContent?.trim())).toEqual(['All', 'acme', 'other']);

  tabs[2]!.click();
  await flush();
  const optionsAfterFilter = [...document.querySelectorAll<HTMLElement>('.sm-picker__option-label')]
    .map((element) => element.textContent?.trim() ?? '');
  expect(optionsAfterFilter).toContain('Gamma');
  expect(optionsAfterFilter).not.toContain('Alpha');

  const gamma = [...document.querySelectorAll<HTMLButtonElement>('.sm-picker__option')]
    .find((element) => element.textContent?.includes('Gamma'));
  gamma!.click();
  await flush();
  const effort = document.querySelector<HTMLButtonElement>('.sm-picker__flyout .sm-picker__option');
  effort!.click();
  await flush();

  expect(updateConfig).toHaveBeenCalledWith({
    advisor: expect.objectContaining({ enabled: true, model: 'other/gamma' }),
  });
}, 60_000);

it('saves completion guard controls through SettingsDialog', async () => {
  const { updateConfig } = await mountSettings({ completionGuard: { enabled: false } });
  const toggle = document.querySelector<HTMLButtonElement>(
    'button[role="switch"][aria-label="Enable completion guard"]',
  );
  expect(toggle).not.toBeNull();
  toggle!.click();
  await flush();
  expect(updateConfig).toHaveBeenCalledWith({
    completionGuard: expect.objectContaining({ enabled: true }),
  });
}, 60_000);
