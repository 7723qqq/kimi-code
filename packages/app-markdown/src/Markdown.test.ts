import { createSSRApp, h } from 'vue';
import { renderToString } from 'vue/server-renderer';
import { expect, it, vi } from 'vitest';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { ResolveImageKey } from '@moonshot-ai/app-core/contracts';
import { setCustomComponents } from 'markstream-vue';
import Markdown from './Markdown.vue';

vi.mock('@moonshot-ai/app-client/composables', () => ({
  overlayScrollbarThumb: () => () => {},
}));
vi.mock('markstream-vue', async (importOriginal) => {
  const actual = await importOriginal<typeof import('markstream-vue')>();
  return { ...actual, setCustomComponents: vi.fn(actual.setCustomComponents) };
});
vi.mock('./lib/markdownWorkers', () => ({ ensureMarkdownWorkers: vi.fn() }));

it('registers the kimi-markdown custom components once, not once per mounted instance', async () => {
  const app = createSSRApp({
    render: () => ['first block', 'second block', 'third block'].map(text => h(Markdown, { text })),
  });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(ResolveImageKey, async (src: string) => src);
  const html = await renderToString(app);
  expect(html).toContain('third block');
  expect(vi.mocked(setCustomComponents)).toHaveBeenCalledTimes(1);
  expect(vi.mocked(setCustomComponents)).toHaveBeenCalledWith('kimi-markdown', expect.objectContaining({ image: expect.anything() }));
});

it('renders a bare JSON report as a code block instead of markdown prose', async () => {
  const text = [
    'Here is my report.',
    '',
    '{',
    '  "verdict": "reject",',
    '  "summary": "`session_rating.rs:118-130` ok",',
    '  "findings": [',
    '    { "id": "F4", "detail": "a \\"b\\" c" }',
    '  ]',
    '}',
  ].join('\n');
  const app = createSSRApp({ render: () => h(Markdown, { text }) });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(ResolveImageKey, async (src: string) => src);
  const html = await renderToString(app);
  expect(html).toContain('code-block-container');
  expect(html).not.toContain('inline-code-node');
});

it('renders a still-streaming JSON report in the code block state', async () => {
  const text = 'Here is my report.\n\n{\n  "verdict": "rej';
  const app = createSSRApp({ render: () => h(Markdown, { text, streaming: true }) });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(ResolveImageKey, async (src: string) => src);
  const html = await renderToString(app);
  expect(html).toContain('code-block-container');
  expect(html).not.toContain('inline-code-node');
});

it('renders raw HTML image tags as native elements', async () => {
  for (const text of [
    '<image src="https://example.com/image.png" title="Caption"></image>',
    '<svg><image href="https://example.com/image.png" /></svg>',
  ]) {
    const app = createSSRApp({ render: () => h(Markdown, { text }) });
    app.use(createKimiI18n({ locale: 'en' }));
    app.provide(ResolveImageKey, async (src: string) => src);
    const html = await renderToString(app);
    expect(html).toContain('<image');
    expect(html).toContain('https://example.com/image.png');
  }
});
