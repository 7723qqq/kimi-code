import { describe, expect, it } from 'vitest';
import { SETTINGS_TABS, visibleSettingsTabs } from '../../src/renderer/lib/settingsTabs';

describe('visibleSettingsTabs', () => {
  it('lists every tab in the desktop shell', () => {
    expect(visibleSettingsTabs(true, false).map((tab) => tab.id)).toEqual(
      SETTINGS_TABS.map((tab) => tab.id),
    );
    expect(SETTINGS_TABS.find((tab) => tab.id === 'plugins')?.icon).toBe('plugin');
    const remote = SETTINGS_TABS.findIndex((tab) => tab.id === 'remoteControl');
    expect(SETTINGS_TABS[remote + 1]).toEqual({
      id: 'terminal', labelKey: 'settings.tabs.terminal', icon: 'terminal',
    });
    expect(SETTINGS_TABS[remote + 2]?.id).toBe('browser');
  });

  it('hides terminal, browser and shortcuts without the desktop bridge', () => {
    expect(visibleSettingsTabs(false, false).map((tab) => tab.id)).toEqual([
      'general',
      'account',
      'agent',
      'mcp',
      'providers',
      'hosts',
      'remoteControl',
      'worktrees',
      'plugins',
      'superagent',
      'edgeGuard',
      'advanced',
      'lab',
      'archived',
    ]);
  });

  it('also hides the plugins tab when unsupported without the desktop bridge', () => {
    expect(visibleSettingsTabs(false, true).map((tab) => tab.id)).toEqual([
      'general',
      'account',
      'agent',
      'mcp',
      'providers',
      'hosts',
      'remoteControl',
      'worktrees',
      'superagent',
      'edgeGuard',
      'advanced',
      'lab',
      'archived',
    ]);
  });

  it('hides only the plugins tab in the desktop shell when unsupported', () => {
    const ids = visibleSettingsTabs(true, true).map((tab) => tab.id);
    expect(ids).toContain('terminal');
    expect(ids).toContain('browser');
    expect(ids).toContain('shortcuts');
    expect(ids).toContain('remoteControl');
    expect(ids).not.toContain('plugins');
  });
});
