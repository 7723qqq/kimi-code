import { describe, expect, it, mock } from 'bun:test';
import { stripVTControlCharacters } from 'node:util';

import type { KimiConfig } from '@moonshot-ai/kimi-code-sdk/lite';
import { visibleWidth, type Component } from '@moonshot-ai/pi-tui';

import { showSettingsSelector } from '#/tui/commands/config';
import type { SlashCommandHost } from '#/tui/commands/dispatch';
import { waitForAssertion } from '#test/helpers/waitFor';

type Panel = Component & { handleInput(data: string): void };

async function openPicker(loopControl?: KimiConfig['loopControl']) {
  let panel: Panel;
  const setConfig = mock(() => Promise.resolve({}));
  const showError = mock();
  const showStatus = mock();
  const host = {
    state: { ui: { mode: 'regular' }, terminal: { rows: 24 } },
    harness: { getConfig: mock(() => Promise.resolve({ loopControl })), setConfig },
    mountEditorReplacement: (next: Panel) => { panel = next; },
    restoreEditor: mock(),
    showStatus,
    showError,
  };
  const text = () => stripVTControlCharacters(panel.render(120).join('\n'));
  const press = (key: string) => {
    if (key.length > 0) panel.handleInput(key);
  };
  showSettingsSelector(host as unknown as SlashCommandHost);
  for (let i = 0; i < 20 && !text().includes('❯ Model compaction'); i++) press('\u001B[B');
  expect(text()).toContain('❯ Model compaction');
  press('\r');
  await waitForAssertion(() => {
    expect(text()).toContain('By turns');
  });
  expect(host.harness.getConfig).toHaveBeenCalledWith({ reload: true });
  return { press, text, lines: (width: number) => panel.render(width), setConfig, showStatus, showError };
}

describe('model compaction in /settings', () => {
  it('shows both defaults and validates a custom turn count before saving', async () => {
    const { press, text, lines, setConfig, showStatus } = await openPicker();
    expect(text()).toContain('❯ By tokens · 85%');
    expect(text()).toContain('By turns · 80');
    press('\u001B[B');
    press('\r');
    expect(text()).toContain('Turn threshold');
    for (const line of lines(28)) expect(visibleWidth(line)).toBeLessThanOrEqual(28);
    for (const value of ['', '0', '-1', '3.5', '1e2', '9007199254740992']) {
      press('\u0015');
      press(value);
      press('\r');
      expect(text()).toContain('Enter a positive whole number.');
      expect(setConfig).not.toHaveBeenCalled();
    }
    press('\u0015');
    press('37');
    press('\r');
    expect(setConfig).toHaveBeenCalledWith({
      loopControl: { compactionTriggerMode: 'turns', compactionTriggerTurns: 37 },
    });
    await waitForAssertion(() => {
      expect(showStatus).toHaveBeenCalledWith('Model compaction settings saved.', 'success');
    });
  });

  it('restores saved thresholds and updates only the active mode and percentage', async () => {
    const { press, text, setConfig } = await openPicker({
      compactionTriggerMode: 'turns', compactionTriggerTurns: 24, compactionTriggerRatio: 0.73,
    });
    expect(text()).toContain('❯ By turns · 24');
    press('\u001B[A');
    press('\r');
    expect(text()).toContain('73');
    press('\u0015');
    press('100');
    press('\r');
    expect(text()).toContain('Enter a percentage from 50 to 99.');
    expect(setConfig).not.toHaveBeenCalled();
    press('\u0015');
    press('62.5');
    press('\r');
    expect(setConfig).toHaveBeenCalledWith({
      loopControl: { compactionTriggerMode: 'tokens', compactionTriggerRatio: 0.625 },
    });
  });

  it('cancels changing mode without saving a partial choice', async () => {
    const { press, setConfig } = await openPicker();
    press('\u001B[B');
    press('\r');
    press('\u001B');
    expect(setConfig).not.toHaveBeenCalled();
  });
});
