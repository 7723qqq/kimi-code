// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

beforeEach(() => {
  localStorage.clear();
  vi.resetModules();
});

it('defaults to tinted diff lines and restores plain lines on reload', async () => {
  const first = await import('../src/composables/useAppearance');
  const appearance = first.useAppearance();
  expect(appearance.diffTint.value).toBe(true);
  appearance.setDiffTint(false);
  expect(localStorage.getItem('kimi-web.diff-tint')).toBe('0');
  vi.resetModules();
  const second = await import('../src/composables/useAppearance');
  expect(second.useAppearance().diffTint.value).toBe(false);
  expect(document.documentElement.dataset['diffStyle']).toBe('plain');
});

describe('useAppearance mermaid preference', () => {
  it('defaults to enabled and persists a disabled choice', async () => {
    const first = await import('../src/composables/useAppearance');
    const appearance = first.useAppearance();
    expect(appearance.mermaidEnabled.value).toBe(true);

    appearance.setMermaidEnabled(false);
    expect(localStorage.getItem('kimi-web.mermaid-enabled')).toBe('0');

    vi.resetModules();
    const second = await import('../src/composables/useAppearance');
    expect(second.useAppearance().mermaidEnabled.value).toBe(false);
  });
});
