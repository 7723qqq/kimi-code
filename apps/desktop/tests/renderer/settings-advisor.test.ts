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

it('searches only available rows and navigates from a scrolled panel to the matching control', async () => {
  await mountSettings({ loopControl: { compaction_trigger_mode: 'turns' } });
  const input = document.querySelector<HTMLInputElement>('[data-testid="pfSearch"]')!;
  const body = document.querySelector<HTMLElement>('#pfPanel')!;
  const search = async (query: string) => {
    input.value = query;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await flush();
  };
  body.scrollTop = 900;
  await search('compaction');
  expect(body.scrollTop).toBe(0);
  expect(body.querySelector('[data-hit="compressMode"]')).not.toBeNull();
  expect(body.querySelector('[data-hit="compressTurns"]')).not.toBeNull();
  expect(body.querySelector('[data-hit="compressRatio"]')).toBeNull();
  expect(document.querySelector('[data-testid="pfTabs"] [aria-selected="true"]')).toBeNull();
  await search('compressTurns');
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  await flush();
  expect(input.value).toBe('');
  expect(body.querySelector('.pf-hit input')).toBe(document.activeElement);
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Turn threshold');
  await search('GitHub token');
  body.querySelector<HTMLButtonElement>('.pf-match')!.click();
  await flush();
  expect(body.querySelector('.settings-category-title')?.textContent).toBe('About');
  expect(body.querySelector('.pf-hit input[type="password"]')).toBe(document.activeElement);
  await search('terminal');
  expect(body.querySelector('[data-pf-go="terminal"]')).toBeNull();
  expect(body.querySelector('[data-hit="terminalFont"]')).toBeNull();
  document.querySelector<HTMLButtonElement>('[data-testid="pfTabs"] [data-pf-go="general"]')!.click();
  await flush();
  expect(input.value).toBe('');
  expect(body.querySelector('.search-results')).toBeNull();
  expect(body.querySelector('.settings-category-title')?.textContent).toBe('General');
});

it('opens the desktop terminal panel from the matching setting without changing preferences', async () => {
  vi.stubGlobal('kimiDesktop', {});
  await mountSettings();
  const input = document.querySelector<HTMLInputElement>('[data-testid="pfSearch"]')!;
  input.value = 'Default terminal';
  input.dispatchEvent(new Event('input', { bubbles: true }));
  await flush();
  const hit = document.querySelector<HTMLButtonElement>('.pf-match[data-hit="shell"]')!;
  expect(hit.dataset['pfGo']).toBe('terminal');
  hit.click();
  await flush();
  expect(document.querySelector('.settings-category-title')?.textContent).toBe('Terminal');
  expect(document.querySelector('[data-testid="terminalSettings"] .pf-hit [data-pf="shell"]')).not.toBeNull();
  expect(document.querySelector('[data-testid="pfSave"]')?.hasAttribute('disabled')).toBe(true);
});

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

it('selects one compaction trigger and restores the saved turn threshold', async () => {
  const { updateConfig } = await mountSettings({
    loopControl: { compaction_trigger_ratio: 0.72, compaction_trigger_turns: 37 },
  });
  const section = document.querySelector('.compaction-settings')!;
  const modes = section.querySelectorAll<HTMLButtonElement>('[role="tab"]');
  expect([...modes].map((el) => el.textContent?.trim())).toEqual(['By tokens', 'By turns']);
  expect(modes.item(0).getAttribute('aria-selected')).toBe('true');
  expect(section.querySelector('input')?.value).toBe('72');
  modes.item(1).click();
  expect(updateConfig).toHaveBeenCalledWith({
    loopControl: { compaction_trigger_mode: 'turns', compaction_trigger_turns: 37 },
  });
}, 60_000);

it('validates turn edits and switches back to tokens without rewriting other settings', async () => {
  const { updateConfig } = await mountSettings({
    loopControl: { compactionTriggerMode: 'turns', compactionTriggerTurns: 37, maxStepsPerTurn: 13 },
  });
  const section = document.querySelector('.compaction-settings')!;
  const input = section.querySelector<HTMLInputElement>('input[aria-label="Turn threshold"]')!;
  expect(input.value).toBe('37');
  for (const text of ['', '0', '1.2', '-2', 'abc', '1e2', '9007199254740992']) {
    input.value = text;
    input.dispatchEvent(new Event('input'));
    input.dispatchEvent(new Event('blur'));
    await flush();
    expect(section.querySelector('[role="alert"]')).not.toBeNull();
    expect(updateConfig).not.toHaveBeenCalled();
  }
  input.value = '21';
  input.dispatchEvent(new Event('input'));
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));
  await flush();
  expect(section.querySelector('[role="alert"]')).toBeNull();
  expect(updateConfig).toHaveBeenCalledWith({
    loopControl: { compaction_trigger_mode: 'turns', compaction_trigger_turns: 21 },
  });
  section.querySelector<HTMLButtonElement>('[role="tab"]')!.click();
  expect(updateConfig).toHaveBeenLastCalledWith({ loopControl: { compaction_trigger_mode: 'tokens' } });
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
