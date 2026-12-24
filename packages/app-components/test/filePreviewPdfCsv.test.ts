// @vitest-environment jsdom
import { createApp, h, nextTick, type App } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import type { FileData } from '@moonshot-ai/app-core/client/types';

vi.mock('@moonshot-ai/app-markdown', () => ({
  Markdown: { name: 'Markdown', render: () => null },
}));

vi.mock('@moonshot-ai/app-client/contracts', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
}));

vi.mock('@moonshot-ai/app-client/stores', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  useWarningsStore: () => ({ pushWarning: vi.fn() }),
  workspacesStore: () => ({ isLocalWorkspace: false }),
}));

import FilePreview from '../src/FilePreview.vue';

const originalCreateObjectURL = URL.createObjectURL.bind(URL);
const originalRevokeObjectURL = URL.revokeObjectURL.bind(URL);

let createdUrls: string[] = [];
let revokedUrls: string[] = [];
let app: App | null = null;
let host: HTMLDivElement;

beforeEach(() => {
  createdUrls = [];
  revokedUrls = [];
  URL.createObjectURL = vi.fn(() => {
    const url = `blob:pdf-${createdUrls.length}`;
    createdUrls.push(url);
    return url;
  }) as typeof URL.createObjectURL;
  URL.revokeObjectURL = vi.fn((url: string) => {
    revokedUrls.push(url);
  }) as typeof URL.revokeObjectURL;
  host = document.createElement('div');
  document.body.append(host);
});

afterEach(() => {
  app?.unmount();
  app = null;
  host.remove();
  URL.createObjectURL = originalCreateObjectURL;
  URL.revokeObjectURL = originalRevokeObjectURL;
});

function mountFile(file: FileData): void {
  app = createApp({
    render: () => h(FilePreview, { file, loading: false }),
  });
  app.use(createKimiI18n({ locale: 'en' }));
  app.mount(host);
}

describe('FilePreview PDF and CSV hardening', () => {
  it('renders base64 PDF via Blob object URL and revokes it on unmount', async () => {
    mountFile({
      path: 'sample.pdf',
      mime: 'application/pdf',
      encoding: 'base64',
      content: btoa('%PDF-1.4\n'),
      isBinary: true,
      size: 9,
      truncated: false,
    });
    await nextTick();

    const iframe = host.querySelector('iframe.fp-pdf-frame');
    expect(iframe).not.toBeNull();
    expect(iframe?.getAttribute('src')).toBe('blob:pdf-0#toolbar=0&navpanes=0');

    app?.unmount();
    app = null;
    expect(revokedUrls).toEqual(['blob:pdf-0']);
  });

  it('parses multi-line quoted CSV fields and displays truncation notice above 200 rows', async () => {
    const header = 'name,note';
    const quotedRow = '"alpha","line1\nline2 ""quoted"""';
    const extraRows = Array.from({ length: 205 }, (_, i) => `item-${i},val-${i}`);
    mountFile({
      path: 'data.csv',
      mime: 'text/csv',
      encoding: 'utf-8',
      content: [header, quotedRow, ...extraRows].join('\n'),
      isBinary: false,
      size: 4000,
      truncated: false,
    });
    await nextTick();

    const rows = host.querySelectorAll('.fp-table tbody tr');
    expect(rows.length).toBe(200);
    const cells = rows[1]?.querySelectorAll('td');
    expect(cells?.[0]?.textContent).toBe('alpha');
    expect(cells?.[1]?.textContent).toBe('line1\nline2 "quoted"');
    const notice = host.querySelector('.fp-truncated');
    expect(notice?.textContent).toContain('200');
    expect(notice?.textContent).toContain('207');
  });
});
