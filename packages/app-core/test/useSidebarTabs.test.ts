// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const key = 'kimi-web.sidebar-multi-tab';

beforeEach(() => {
  localStorage.removeItem(key);
  vi.resetModules();
});
afterEach(() => {
  localStorage.removeItem(key);
});

describe('sidebar tab preference', () => {
  it('uses tabs for a new profile without opting into an experiment on the server', async () => {
    const { useSidebarTabs, resolveSidebarTabs } = await import('../src/composables/useSidebarTabs');
    expect(useSidebarTabs().sidebarTabs.value).toBe(true);
    expect(resolveSidebarTabs({ source: 'default', enabled: false }, false)).toBe(true);
    expect(localStorage.getItem(key)).toBeNull();
  });

  it('respects an explicit local, legacy server, config or environment decision', async () => {
    localStorage.setItem(key, '0');
    const { useSidebarTabs, resolveSidebarTabs } = await import('../src/composables/useSidebarTabs');
    const { sidebarTabs, setSidebarTabs } = useSidebarTabs();
    expect(sidebarTabs.value).toBe(false);
    expect(resolveSidebarTabs({ source: 'env', enabled: true, configValue: false })).toBe(true);
    expect(resolveSidebarTabs({ source: 'config', enabled: false })).toBe(false);
    expect(resolveSidebarTabs(undefined, false)).toBe(false);
    setSidebarTabs(true);
    expect(sidebarTabs.value).toBe(true);
    setSidebarTabs(false);
    expect(sidebarTabs.value).toBe(false);
  });
});
