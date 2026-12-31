// @vitest-environment jsdom
import { createApp, h, nextTick, ref, type App } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { OpenInServiceKey } from '@moonshot-ai/app-client/contracts';
import type { FileData } from '@moonshot-ai/app-core/client/types';
import { OpenMarkdownImageKey, type OpenMarkdownImage } from '@moonshot-ai/app-core/contracts';
import FilePreview from '../src/FilePreview.vue';

vi.mock('@moonshot-ai/app-markdown', async () => {
  const { inject } = await import('vue');
  const { OpenMarkdownImageKey } = await import('@moonshot-ai/app-core/contracts');
  return {
    Markdown: {
      props: ['openFile'],
      setup: () => ({ openImage: inject(OpenMarkdownImageKey) }),
      template:
        '<button class="nested-link" @click="openFile({ path: \'~/rules.md\' })">rules</button>' +
        '<button class="nested-image" @click="openImage({ src: \'data:image/png;base64,\', path: \'images/chart.png\' })">chart</button>',
    },
  };
});

vi.mock('@moonshot-ai/app-client/stores', () => ({ useWarningsStore: () => ({ pushWarning: () => {} }) }));

let app: App | null = null;
let host: HTMLDivElement;

beforeEach(() => {
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  host = document.createElement('div');
  document.body.append(host);
});

afterEach(() => {
  app?.unmount();
  app = null;
  host.remove();
  vi.unstubAllGlobals();
});

function mount(path: string, openFile: (target: { path: string }) => void, openImage: OpenMarkdownImage = () => {}): HTMLElement {
  const file: FileData = { path, content: '[rules](~/rules.md)', encoding: 'utf-8', mime: 'text/markdown', isBinary: false, size: 18 };
  app = createApp({ render: () => h(FilePreview, { file, loading: false, openFile }) });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(OpenInServiceKey);
  app.provide(OpenMarkdownImageKey, openImage);
  app.mount(host);
  return host;
}

it('passes a tilde link through without joining it to the preview directory', async () => {
  const openFile = vi.fn<(target: { path: string }) => void>();
  const el = mount('/Users/test/docs/readme.md', openFile);

  el.querySelector<HTMLButtonElement>('.nested-link')!.click();

  await vi.waitFor(() => {
    expect(openFile).toHaveBeenCalledExactlyOnceWith({ path: '~/rules.md' });
  });
});

it('opens a relative image from the folder of the previewed file', () => {
  const openImage = vi.fn();
  const el = mount('/Users/test/docs/readme.md', vi.fn(), openImage);

  el.querySelector<HTMLButtonElement>('.nested-image')!.click();

  expect(openImage).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ path: '/Users/test/docs/images/chart.png' }));
});

it('virtualizes large text previews instead of mounting every source row', async () => {
  const content = Array.from({ length: 10_000 }, (_, index) => `line ${index} ${'x'.repeat(30)}`).join('\n');
  const file: FileData = { path: '/Users/test/docs/large.log', content, encoding: 'utf-8', mime: 'text/plain', isBinary: false, size: content.length };
  app = createApp({ render: () => h(FilePreview, { file, loading: false }) });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(OpenInServiceKey);
  app.mount(host);
  await nextTick();

  expect(host.querySelectorAll('.hl-row').length).toBeLessThan(250);
});

it('finds literal occurrences across windows, wraps both ways and validates manual jumps', async () => {
  const content = '[A] [a]\n' + 'x\n'.repeat(29998) + '[a]';
  const file = ref<FileData>({
    path: 'short.log', content, encoding: 'utf-8', mime: 'text/plain', isBinary: false, size: content.length,
  });
  const target = ref(8000);
  app = createApp({ render: () => h(FilePreview, { file: file.value, loading: false, line: target.value }) });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(OpenInServiceKey);
  app.mount(host);
  const search = host.querySelector<HTMLInputElement>('input[aria-label="Find text"]');
  const line = host.querySelector<HTMLInputElement>('input[aria-label="Line number"]');
  if (!search || !line) throw new Error('Missing file navigation controls');
  const status = () => host.querySelector('[data-testid="stats"][role="status"]')?.textContent;
  const enter = (input: HTMLInputElement, shiftKey = false) => {
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', shiftKey, bubbles: true }));
  };
  async function expectLine(n: number, text?: string): Promise<void> {
    await vi.waitFor(() => {
      const row = host.querySelector(`[data-line="${n}"][aria-current="location"]`);
      expect(row).not.toBeNull();
      expect(row?.querySelector('mark')?.textContent).toBe(text);
      expect(host.querySelectorAll('.hl-row').length).toBeLessThan(250);
    });
  }
  await expectLine(8000);
  host.querySelector<HTMLButtonElement>('[aria-label="Enable word wrap"]')?.click();
  await nextTick();
  expect(host.querySelector('.hl-code.wrap .virtual-list')).not.toBeNull();
  search.value = '[a]';
  search.dispatchEvent(new Event('input', { bubbles: true }));
  await nextTick();
  enter(search);
  await expectLine(1, '[A]');
  expect(status()).toBe('Match 1 of 3 · Line 1');
  enter(search);
  await expectLine(1, '[a]');
  expect(status()).toBe('Match 2 of 3 · Line 1');
  enter(search);
  await expectLine(30000, '[a]');
  enter(search);
  await expectLine(1, '[A]');
  enter(search, true);
  await expectLine(30000, '[a]');
  for (const invalid of ['0', '1.5', '30001', '']) {
    line.value = invalid;
    enter(line);
    await nextTick();
    expect(line.getAttribute('aria-invalid')).toBe('true');
    expect(status()).toContain('1 to 30000');
    await expectLine(30000, '[a]');
  }
  line.value = '12000';
  enter(line);
  await expectLine(12000);
  expect(status()).toBe('Line 12000 of 30000');
  target.value = 2;
  file.value = { ...file.value, content: 'one\ntwo', size: 7 };
  await expectLine(2);
  expect(search.value).toBe('');
  expect(status()).toBe('Line 2 of 2');
  search.value = 'three';
  search.dispatchEvent(new Event('input', { bubbles: true }));
  await nextTick();
  enter(search);
  await nextTick();
  expect(status()).toBe('No matches found');
  expect(host.querySelector('mark')).toBeNull();
});
