import { afterEach, beforeEach, describe, expect, it, mock, spyOn } from 'bun:test';

import { log } from '@moonshot-ai/kimi-code-sdk/lite';
import { resetCapabilitiesCache, setCapabilities, type Component } from '@moonshot-ai/pi-tui';

import { __pluginsCommandInternals, type CapabilityPollOptions } from '#/tui/commands/plugins';
import { PluginStopProcessesConfirmComponent } from '#/tui/components/dialogs/plugins-selector';
import { NoticeMessageComponent } from '#/tui/components/messages/status-message';
import { formatPluginSourceLabel } from '#/tui/utils/plugin-source-label';
import { waitForAssertion } from '#test/helpers/waitFor';

/** Capability polling needs no real delay: the loop is driven by the fake statuses. */
const NO_WAIT: CapabilityPollOptions = { sleep: async () => {} };

const {
  isCapabilityEntry,
  installCapabilityFromPanel,
  isDefaultMarketplaceCatalog,
  pollCapabilityInstall,
  removePlugin,
  installPluginFromSource,
} = __pluginsCommandInternals;

function fakeHost(overrides: {
  capabilityStatus?: () => Promise<{
    state?: string;
    steps?: readonly unknown[];
    install: {
      running: boolean;
      step?: string;
      percent?: number;
      error?: string;
      confirmationRequired?: 'stop-processes';
    };
  }>;
}) {
  const statuses: string[] = [];
  const notices: { title: string; detail?: string }[] = [];
  const renders: number[] = [];
  const transcriptEntries: Component[] = [];
  const installCapability = mock(
    (_id: string, _options?: { readonly stopRunningProcesses?: boolean }) => Promise.resolve(),
  );
  const mounted: Component[] = [];
  const getCapability =
    overrides.capabilityStatus ??
    (() => Promise.resolve({ state: 'ready', steps: [], install: { running: false } }));
  const host = {
    // Session-less (lazy session): plugin and capability calls fall back to
    // the harness facade.
    session: undefined,
    harness: {
      removePlugin: () => Promise.resolve(),
      getCapability,
      installCapability,
      listCapabilities: () => Promise.resolve([]),
    },
    requireSession: () => ({
      getCapability,
      installCapability,
    }),
    showStatus: (text: string) => {
      statuses.push(text);
    },
    showError: (text: string) => {
      statuses.push(text);
    },
    showNotice: (title: string, detail?: string) => {
      notices.push({ title, detail });
      transcriptEntries.push(new NoticeMessageComponent(title, detail));
    },
    appendTranscriptEntry: (_entry: unknown, component?: Component) => {
      if (component !== undefined) transcriptEntries.push(component);
    },
    mountTranscriptComponent: (_entry: unknown, component: Component) => {
      transcriptEntries.push(component);
    },
    restoreEditor: () => undefined,
    mountEditorReplacement: (component: Component) => {
      mounted.push(component);
    },
    state: {
      ui: { requestRender: () => renders.push(1) },
      transcriptContainer: {
        addChild: (entry: Component) => transcriptEntries.push(entry),
      },
    },
  };
  return {
    host: host as never,
    statuses,
    notices,
    renders,
    transcriptEntries,
    installCapability,
    mounted,
  };
}

function fakePanel() {
  const lines: (string | undefined)[] = [];
  return {
    panel: {
      setInstalling: (label: string) => {
        lines.push(label);
      },
      clearInstalling: () => {
        lines.push(undefined);
      },
    } as never,
    lines,
  };
}

function visibleLines(entries: readonly Component[], width = 100): string[] {
  return entries
    .flatMap((entry) => entry.render(width))
    .map((line) =>
      line
        .replaceAll(/\u001B]8;;[^\u001B]*\u001B\\/g, '')
        .replaceAll(/\u001B\[[0-9;]*m/g, '')
        .trimEnd(),
    );
}

function unwrappedVisibleText(entries: readonly Component[]): string {
  return visibleLines(entries).join('\n').replaceAll(/\s+/g, '');
}

describe('plugins command capability surface', () => {
  beforeEach(() => {
    mock.restore();
    spyOn(log, 'info').mockImplementation(() => undefined);
    spyOn(log, 'warn').mockImplementation(() => undefined);
  });

  afterEach(() => {
    resetCapabilitiesCache();
  });

  it('routes built-in entries through capabilities', () => {
    expect(
      isCapabilityEntry({ id: 'kimi-cu', source: 'capability:kimi-cu', builtIn: true } as never),
    ).toBe(true);
    expect(
      isCapabilityEntry({
        id: 'kimi-webbridge',
        source: 'capability:kimi-webbridge',
        builtIn: true,
      } as never),
    ).toBe(true);
    expect(
      isCapabilityEntry({ id: 'kimi-cu', source: 'https://example.test/plugin.zip' } as never),
    ).toBe(false);
    // A forged capability: source without the parser-proof flag is a plain row.
    expect(isCapabilityEntry({ id: 'kimi-cu', source: 'capability:kimi-cu' } as never)).toBe(false);
  });

  it('preserves Git, SSH, and GitLab tree sources without workspace path mangling and formats source labels', async () => {
    const sources: string[] = [];
    const host = {
      state: { appState: { workDir: '/workspace' }, ui: { requestRender: () => undefined } },
      harness: {
        listPlugins: mock(() => Promise.resolve([])),
        installPlugin: mock((src: string) => {
          sources.push(src);
          return Promise.resolve({
            id: 'demo',
            displayName: 'Demo',
            version: '1.0.0',
            source: 'git',
            originalSource: src,
            origin: 'custom',
            mcpServerCount: 0,
          });
        }),
      },
      showStatus: () => undefined,
      showError: () => undefined,
      showNotice: () => undefined,
    } as never;
    await installPluginFromSource(host, 'git@git.example.com:acme/plugins.git#main:packages/board');
    await installPluginFromSource(host, 'ssh://git@git.example.com/acme/plugins.git#v1.2.0');
    await installPluginFromSource(
      host,
      'https://git.example.com/acme/plugins/-/tree/main/packages/board',
    );

    expect(sources).toEqual([
      'git@git.example.com:acme/plugins.git#main:packages/board',
      'ssh://git@git.example.com/acme/plugins.git#v1.2.0',
      'https://git.example.com/acme/plugins/-/tree/main/packages/board',
    ]);
    expect(
      formatPluginSourceLabel({
        source: 'git',
        originalSource: 'https://git.example.com/acme/plugins/-/tree/main/packages/board',
        github: undefined,
      } as never),
    ).toBe('git git.example.com/acme/plugins');
    expect(
      formatPluginSourceLabel({
        source: 'git',
        originalSource: 'git@git.example.com:acme/plugins.git#main:packages/board',
        github: undefined,
      } as never),
    ).toBe('git git.example.com/acme/plugins');
  });

  it('logs progress without replacing the generic installing label', async () => {
    let calls = 0;
    const { host } = fakeHost({
      capabilityStatus: () => {
        calls += 1;
        if (calls === 1) {
          return Promise.resolve({ install: { running: true, step: 'download', percent: 40 } });
        }
        return Promise.resolve({ install: { running: false } });
      },
    });
    const result = await pollCapabilityInstall(host, 'kimi-cu', NO_WAIT);

    expect(result?.install.running).toBe(false);
    expect(log.info).toHaveBeenCalledWith('capability install progress', {
      capabilityId: 'kimi-cu',
      step: 'download',
      percent: 40,
    });
  });

  it('asks before stopping running processes and installs again once confirmed', async () => {
    const pending = fakeHost({
      capabilityStatus: () =>
        Promise.resolve({
          state: 'ready',
          steps: [],
          install:
            pending.installCapability.mock.calls.length < 2
              ? { running: false, confirmationRequired: 'stop-processes' as const }
              : { running: false },
        }),
    });
    const panel = fakePanel();
    const running = installCapabilityFromPanel(
      pending.host,
      panel.panel,
      {
        id: 'kimi-cu-win',
        displayName: 'Kimi Computer Use',
        source: 'capability:kimi-cu',
      } as never,
      NO_WAIT,
    );

    await waitForAssertion(() => expect(pending.mounted).toHaveLength(1));
    const confirm = pending.mounted[0];
    expect(confirm).toBeInstanceOf(PluginStopProcessesConfirmComponent);
    (confirm as PluginStopProcessesConfirmComponent).handleInput('\u001B[B');
    (confirm as PluginStopProcessesConfirmComponent).handleInput('\r');
    await running;

    expect(pending.installCapability.mock.calls).toEqual([
      ['kimi-cu-win'],
      ['kimi-cu-win', { stopRunningProcesses: true }],
    ]);
  });

  it('leaves running processes alone when the confirmation is cancelled', async () => {
    const pending = fakeHost({
      capabilityStatus: () =>
        Promise.resolve({
          state: 'ready',
          steps: [],
          install: { running: false, confirmationRequired: 'stop-processes' as const },
        }),
    });
    const panel = fakePanel();
    const running = installCapabilityFromPanel(
      pending.host,
      panel.panel,
      {
        id: 'kimi-cu-win',
        displayName: 'Kimi Computer Use',
        source: 'capability:kimi-cu',
      } as never,
      NO_WAIT,
    );

    await waitForAssertion(() => expect(pending.mounted).toHaveLength(1));
    (pending.mounted[0] as PluginStopProcessesConfirmComponent).handleInput('\u001B');
    await running;

    expect(pending.installCapability).toHaveBeenCalledTimes(1);
    expect(pending.statuses.join(' ')).toContain('Install cancelled');
  });

  it('removePlugin notes that capability environments are left untouched', async () => {
    const { host, statuses } = fakeHost({});
    await removePlugin(host, 'kimi-cu');
    expect(statuses.some((s) => s.includes('Removed kimi-cu'))).toBe(true);
    expect(statuses.some((s) => s.includes('runtime binaries were left untouched'))).toBe(true);
    expect(statuses.some((s) => s.includes('plugin wiring is disabled for new sessions'))).toBe(
      true,
    );
    expect(statuses.some((s) => s.includes('Restart Kimi Code before reinstalling'))).toBe(true);
    expect(statuses.some((s) => s.includes('Run /new or /reload'))).toBe(false);
  });

  it('keeps the runtime note for the Windows backing plugin id', async () => {
    const { host, statuses } = fakeHost({});
    await removePlugin(host, 'kimi-cu-win');
    expect(statuses.some((s) => s.includes('Removed kimi-cu-win'))).toBe(true);
    expect(statuses.some((s) => s.includes('runtime binaries were left untouched'))).toBe(true);
  });

  it('keeps the runtime note for the canonical browser extension plugin id', async () => {
    const { host, statuses } = fakeHost({});
    await removePlugin(host, 'kimi-browser-extension');
    expect(statuses.some((s) => s.includes('Removed kimi-browser-extension'))).toBe(true);
    expect(statuses.some((s) => s.includes('runtime binaries were left untouched'))).toBe(true);
  });

  it('treats only the default catalog (and the dev server) as injectable', () => {
    expect(isDefaultMarketplaceCatalog(undefined, {})).toBe(true);
    // The dev marketplace server started by apps/kimi-code/scripts/dev.mjs
    // serves this repo's own catalog — it counts as default, not as a user override.
    expect(
      isDefaultMarketplaceCatalog(undefined, {
        KIMI_CODE_PLUGIN_MARKETPLACE_URL: 'http://127.0.0.1:60056/marketplace.json',
        KIMI_CODE_PLUGIN_MARKETPLACE_FROM_DEV_SERVER: '1',
      }),
    ).toBe(true);
    expect(
      isDefaultMarketplaceCatalog(undefined, {
        KIMI_CODE_PLUGIN_MARKETPLACE_URL: 'https://example.test/marketplace.json',
      }),
    ).toBe(false);
    expect(isDefaultMarketplaceCatalog('https://example.test/marketplace.json', {})).toBe(false);
  });

  it('removePlugin stays quiet for non-capability plugins', async () => {
    const { host, statuses } = fakeHost({});
    await removePlugin(host, 'superpowers');
    expect(statuses.some((s) => s.includes('runtime binaries'))).toBe(false);
  });

  it('starts a capability install only when none is running', async () => {
    const idle = fakeHost({});
    await installCapabilityFromPanel(
      idle.host,
      fakePanel().panel,
      { id: 'kimi-cu', displayName: 'Kimi Computer Use', source: 'capability:kimi-cu' } as never,
      NO_WAIT,
    );
    expect(idle.installCapability).toHaveBeenCalledWith('kimi-cu');
  });

  it('follows an in-progress capability install instead of restarting it', async () => {
    let calls = 0;
    const { host, installCapability, statuses } = fakeHost({
      capabilityStatus: () => {
        calls += 1;
        // The pre-check sees the running install; the poll then sees it settle.
        return Promise.resolve(
          calls === 1
            ? {
                state: 'partial',
                steps: [],
                install: { running: true, step: 'download', percent: 40 },
              }
            : { state: 'ready', steps: [], install: { running: false } },
        );
      },
    });

    await installCapabilityFromPanel(
      host,
      fakePanel().panel,
      { id: 'kimi-cu', displayName: 'Kimi Computer Use', source: 'capability:kimi-cu' } as never,
      NO_WAIT,
    );

    // The service rejects duplicate starts (40922) — a healthy in-progress
    // install must be followed via polling, never reported as a failure.
    expect(installCapability).not.toHaveBeenCalled();
    expect(statuses.some((s) => s.includes('Failed to install'))).toBe(false);
    expect(statuses.some((s) => s.includes('is installed'))).toBe(true);
  });

  it('renders visible clickable store URLs after WebBridge installs in a hyperlink-capable terminal', async () => {
    setCapabilities({ images: null, trueColor: true, hyperlinks: true });
    const { host, statuses, notices, transcriptEntries } = fakeHost({});

    await installCapabilityFromPanel(
      host,
      fakePanel().panel,
      {
        id: 'kimi-webbridge',
        displayName: 'Kimi Browser Extension',
        source: 'capability:kimi-webbridge',
      } as never,
      NO_WAIT,
    );

    expect(notices).toContainEqual({
      title: 'Kimi Browser Extension is installed.',
      detail: undefined,
    });
    expect(statuses).not.toContain('Run /new or /reload to apply plugin changes.');
    const rendered = transcriptEntries.flatMap((entry) => entry.render(100)).join('\n');
    expect(rendered).toContain(
      '\u001B]8;;https://chromewebstore.google.com/detail/kimi-webbridge/fldmhceldgbpfpkbgopacenieobmligc\u001B\\',
    );
    expect(rendered).toContain('Chrome Web Store');
    expect(rendered).toContain('Edge Add-ons');
    expect(rendered).toContain('Manual installation guide');
    expect(rendered).toContain('/reload');
    expect(rendered).toContain('/new');
  });

  it('renders full store URLs after WebBridge installs in a terminal without hyperlinks', async () => {
    setCapabilities({ images: null, trueColor: true, hyperlinks: false });
    const { host, transcriptEntries } = fakeHost({});

    await installCapabilityFromPanel(
      host,
      fakePanel().panel,
      {
        id: 'kimi-webbridge',
        displayName: 'Kimi Browser Extension',
        source: 'capability:kimi-webbridge',
      } as never,
      NO_WAIT,
    );

    const rendered = transcriptEntries.flatMap((entry) => entry.render(100)).join('\n');
    expect(rendered).not.toContain('\u001B]8;;');
    expect(unwrappedVisibleText(transcriptEntries)).toContain(
      'https://chromewebstore.google.com/detail/kimi-webbridge/fldmhceldgbpfpkbgopacenieobmligc',
    );
  });

  it('separates the WebBridge install result from its setup steps with one blank line', async () => {
    setCapabilities({ images: null, trueColor: true, hyperlinks: true });
    const { host, transcriptEntries } = fakeHost({});

    await installCapabilityFromPanel(
      host,
      fakePanel().panel,
      {
        id: 'kimi-webbridge',
        displayName: 'Kimi Browser Extension',
        source: 'capability:kimi-webbridge',
      } as never,
      NO_WAIT,
    );

    const lines = visibleLines(transcriptEntries, 180);
    const installed = lines.findIndex((line) =>
      line.includes('Kimi Browser Extension is installed.'),
    );
    const intro = lines.findIndex((line) =>
      line.includes('Two steps left to use Kimi Browser Extension:'),
    );
    const firstStep = lines.findIndex((line) => line.includes('Install the browser extension'));
    const secondStep = lines.findIndex((line) => line.includes('Run /reload or /new to apply it.'));
    expect(lines.slice(installed + 1, intro)).toEqual(['']);
    expect(firstStep).toBe(intro + 1);
    expect(lines[firstStep]).toContain('1.');
    expect(lines.find((line) => line.includes('Chrome Web Store'))).toContain('•');
    expect(lines.find((line) => line.includes('Edge Add-ons'))).toContain('•');
    expect(lines.find((line) => line.includes('Manual installation guide'))).toContain('•');
    expect(lines[secondStep]).toContain('2.');
  });

  it('shows the engine error when a background capability install fails', async () => {
    const { host, statuses } = fakeHost({
      capabilityStatus: () =>
        Promise.resolve({
          state: 'not_installed',
          steps: [],
          install: { running: false, error: 'Authenticode signature is not valid' },
        }),
    });

    await installCapabilityFromPanel(
      host,
      fakePanel().panel,
      { id: 'kimi-cu', displayName: 'Kimi Computer Use', source: 'capability:kimi-cu' } as never,
      NO_WAIT,
    );

    expect(statuses).toContain(
      'Kimi Computer Use installation failed: Authenticode signature is not valid',
    );
    expect(statuses).toContain('Fix the reported error, then install again from /plugins.');
  });

  it('shows required permissions once after installation instead of exposing step details', async () => {
    const { host, statuses } = fakeHost({
      capabilityStatus: () =>
        Promise.resolve({
          id: 'kimi-cu',
          state: 'partial',
          steps: [{ id: 'permissions', state: 'missing', detail: 'screenRecording' }],
          install: { running: false },
        }),
    });

    await installCapabilityFromPanel(
      host,
      fakePanel().panel,
      { id: 'kimi-cu', displayName: 'Kimi Computer Use', source: 'capability:kimi-cu' } as never,
      NO_WAIT,
    );

    expect(statuses.some((s) => s.includes('Grant Accessibility and Screen Recording'))).toBe(true);
    expect(statuses.some((s) => s.includes('screenRecording'))).toBe(false);
    expect(log.warn).toHaveBeenCalledWith(
      'capability needs attention',
      expect.objectContaining({
        capabilityId: 'kimi-cu',
        steps: [expect.objectContaining({ detail: 'screenRecording' })],
      }),
    );
  });
});
