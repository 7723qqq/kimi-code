// @vitest-environment jsdom
import { afterEach, assert, beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp, h, nextTick, ref, type App } from 'vue';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { IconResolverKey } from '@moonshot-ai/app-ui';
import { getIcon, type IconName } from '@moonshot-ai/app-ui/icons';
import type { SessionContextItemsResponse, SessionContextItemDetail } from '@moonshot-ai/app-core/api';
import { contextItemText } from '../../src/renderer/inspector/contextCopy';
import ContextPanel from '../../src/renderer/inspector/ContextPanel.vue';

type Query = { roles?: string[]; offset: number; limit: number; includeSearchText?: boolean };
const api = vi.hoisted(() => ({
  getSessionContextItems: vi.fn<(sid: string, query: Query) => Promise<SessionContextItemsResponse>>(),
  getSessionContextItem: vi.fn<(sid: string, id: string) => Promise<SessionContextItemDetail>>(),
}));
const status = ref({ modelId: 'alias', ctxUsed: 1000, ctxMax: 10000 });
vi.mock('@moonshot-ai/app-client/client', () => ({
  getClientApi: () => api,
  useKimiWebClient: () => ({ status, activity: ref('idle') }),
  sessionObservationOptions: () => ({ background: true }),
}));

let app: App;
let host: HTMLElement;
const selection = ref<{ role?: string }>({});
const sessionId = ref('s1');
function page(sid: string, { offset, limit, includeSearchText }: Query): SessionContextItemsResponse {
  const total = 505;
  return {
    summary: {
      session_id: sid, agent_id: 'main', captured_at: 1000, response_model: 'served',
      tokens: { used: 1000, max: 10000 }, groups: [{ role: 'user', count: total, tokens: 1000 }],
    },
    tools: [], total, has_more: offset + limit < total,
    items: Array.from({ length: Math.min(limit, total - offset) }, (_, index) => ({
      id: `message-${offset + index}`, role: 'user', sequence: offset + index + 1,
      preview: `${sid} item ${offset + index}`, tokens: 10, has_media: false,
      search_text: includeSearchText && offset + index === 504 ? 'full content beyond preview' : undefined,
    })),
  };
}

const longResult = 'x'.repeat(5000) + ' output suffix';
function withExchanges(): void {
  selection.value = {};
  const args = { path: 'src/main.ts', detail: 'x'.repeat(400) + ' end' };
  const request = (id: string, call: string): SessionContextItemDetail => ({
    id, role: 'assistant', segment: 'tool_call', name: 'Read', sequence: 1, tokens: 10, has_media: false,
    parts: [{ kind: 'function', name: 'Read', data: args }], raw: { id: call, arguments: JSON.stringify(args) },
  });
  const result = (id: string, toolCallId: string, text: string, sequence: number): SessionContextItemDetail => ({
    id, role: 'tool', name: 'Read', sequence, tokens: 12, has_media: false,
    parts: [{ kind: 'text', text }], raw: { role: 'tool', toolCallId, content: text },
  });
  const details = [
    request('request-a', 'a'), request('request-b', 'b'), request('request-c', 'c'),
    result('result-b', 'b', 'ok', 2), result('result-a', 'a', longResult, 3),
  ];
  const ids = ['a', 'b', 'c', 'b', 'a'];
  api.getSessionContextItems.mockImplementation((sid, query) => {
    const { summary } = page(sid, query);
    summary.groups = [{ role: 'assistant', count: 1, tokens: 30 }, { role: 'tool', count: 2, tokens: 24 }];
    const items = details.map(({ id, role, name, sequence, segment, tokens, has_media, raw }, index) => ({
      id, role, name, sequence, segment, tokens, has_media, tool_call_id: ids[index],
      preview: role === 'assistant' ? '{"path":"src/main.ts"}' : 'output',
      search_text: query.includeSearchText ? JSON.stringify(raw) : undefined,
      is_error: role === 'tool' ? id === 'result-b' : undefined,
      duration_ms: id === 'result-a' ? 125.99999999999999 : undefined,
    }));
    const end = query.offset + 3;
    return Promise.resolve({ summary, items: items.slice(query.offset, end), tools: [], total: items.length, has_more: end < items.length });
  });
  api.getSessionContextItem.mockImplementation((_sid, id) => {
    const detail = details.find((entry) => entry.id === id);
    if (!detail) return Promise.reject(new Error(`Unknown item ${id}`));
    return Promise.resolve(detail);
  });
}

function click(selector: string): void {
  const target = host.querySelector<HTMLButtonElement>(selector);
  if (!target) throw new Error(`Missing button: ${selector}`);
  target.click();
}

async function search(value: string): Promise<void> {
  const input = host.querySelector<HTMLInputElement>('[data-testid="traceQuery"]');
  if (!input) throw new Error('Missing search input');
  input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
}

async function filter(label: string): Promise<void> {
  click('[data-testid="traceFilter"]');
  await settle();
  const option = Array.from(document.querySelectorAll<HTMLButtonElement>('[role="option"]'))
    .find((el) => el.textContent?.trim() === label);
  if (!option) throw new Error(`Missing option: ${label}`);
  option.click();
  await settle();
}

async function settle(): Promise<void> {
  await new Promise(resolve => setTimeout(resolve, 0));
  await nextTick();
}

beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  sessionId.value = 's1';
  selection.value = { role: 'user' };
  api.getSessionContextItems.mockReset().mockImplementation((sid, query) => Promise.resolve(page(sid, query)));
  api.getSessionContextItem.mockReset().mockImplementation((_sid, id) => Promise.resolve({
    id, role: 'user', tokens: 10, has_media: false,
    parts: [{ kind: 'text', text: `full ${id}` }], raw: { id },
  }));
  host = document.createElement('div');
  document.body.append(host);
  app = createApp({ render: () => h(ContextPanel, { sessionId: sessionId.value, selection: selection.value }) });
  app.use(createKimiI18n({ locale: 'zh' }));
  app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
});
afterEach(() => {
  app.unmount();
  host.remove();
  vi.unstubAllGlobals();
});

describe('ContextPanel', () => {
  it('filters on entry, resets a reused tab and refreshes with the selected model', async () => {
    app.mount(host);
    await settle();
    expect(host.querySelector('[data-role-toggle="user"]')?.getAttribute('aria-pressed')).toBe('true');
    expect(host.querySelector('.ctx-composition')).toBeNull();
    expect(host.querySelector('.ctx-models')?.textContent).toContain('served');
    click('.clear-filter');
    await settle();
    expect(host.querySelector('[data-role-toggle="user"]')?.getAttribute('aria-pressed')).toBe('false');
    selection.value = { role: 'user' };
    await settle();
    expect(host.querySelector('[data-role-toggle="user"]')?.getAttribute('aria-pressed')).toBe('true');
    status.value = { ...status.value, modelId: 'other' };
    await settle();
    expect(host.querySelector('.ctx-models')?.textContent).toContain('other');
    click('[aria-label="刷新"]');
    await settle();
    expect(api.getSessionContextItems.mock.calls.map(([, input]) => input.offset)).toEqual([0, 500, 0, 500, 0, 500, 0, 500]);
  });

  it('paginates 20 rows at a time, searches all pages and clears details on session change', async () => {
    app.mount(host);
    await settle();
    expect(api.getSessionContextItem).toHaveBeenCalledTimes(1);
    expect(host.querySelectorAll('.trace-entry')).toHaveLength(20);
    click('[data-entry="message-19"]');
    await settle();
    expect(host.querySelector('.context-message')?.textContent).toContain('full message-19');
    click('[aria-label="下一项"]');
    await settle();
    expect(host.querySelector('.context-message')?.textContent).toContain('full message-20');
    expect(host.querySelector('[data-testid="tracePageInfo"]')?.textContent).toContain('2 / 26');
    host.querySelector('.trace-entry')?.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    await settle();
    expect(host.querySelector('[data-testid="tracePosition"]')?.textContent).toBe('20 / 505');
    click('[data-testid="tracePageNext"]');
    await settle();
    expect(host.querySelector('[data-testid="tracePosition"]')?.textContent).toBe('21 / 505');
    await search('BEYOND PREVIEW');
    expect(host.querySelector('.trace-entry')?.textContent).toContain('s1 item 504');
    expect(host.querySelector('[data-testid="tracePosition"]')?.textContent).toBe('1 / 1');
    expect(host.querySelector<HTMLButtonElement>('[data-testid="tracePageNext"]')?.disabled).toBe(true);
    await search('no-match');
    expect(host.querySelector('.trace-empty')?.textContent).toContain('没有匹配的记录');
    click('.trace-empty button');
    await settle();
    expect(host.querySelectorAll('.trace-entry')).toHaveLength(20);
    sessionId.value = 's2';
    selection.value = {};
    await settle();
    expect(host.querySelector('.context-message')).toBeNull();
    expect(host.querySelector('.trace-usage')).not.toBeNull();
    click('.trace-usage .ctx-role-toggle');
    await settle();
    expect(host.querySelector('.context-row')?.textContent).toContain('s2 item 0');
    expect(host.querySelector('[data-role-toggle="user"]')?.getAttribute('aria-pressed')).toBe('true');
    click('[data-view="calls"]');
    await settle();
    expect(host.querySelector('.trace-empty')?.textContent).toContain('当前快照中没有工具调用');
  });

  it('pairs parallel calls with out-of-order results by ID and filters real success, error and pending states', async () => {
    withExchanges();
    app.mount(host);
    await settle();
    expect(host.querySelector('[data-view="calls"] small')?.textContent).toBe('3');
    expect(host.querySelector('[data-view="messages"] small')?.textContent).toBe('5');
    expect(Array.from(host.querySelectorAll('.trace-entry .trace-state'), (state) => state.textContent)).toEqual(['成功', '失败', '待返回']);
    expect(host.querySelector('.trace-heading')?.textContent).toContain('126 ms');
    expect(host.querySelector('.source-pre')?.textContent).toBe(longResult);
    expect(host.querySelector('.trace-fields')?.textContent).not.toContain(' end');
    click('.jt-expand');
    await settle();
    expect(host.querySelector('.trace-fields')?.textContent).toContain(' end');
    await filter('失败');
    expect(host.querySelector('[data-entry="request-b"]')?.getAttribute('aria-pressed')).toBe('true');
    expect(host.querySelector('.source-pre')?.textContent).toBe('ok');
    await filter('待返回');
    expect(host.querySelector('.trace-wait')).not.toBeNull();
    click('[data-format="source"]');
    await settle();
    expect(host.querySelector('.source-pre')?.textContent).toContain('"response": null');
    await filter('成功');
    expect(host.querySelectorAll('.trace-entry')).toHaveLength(1);
    await search('output suffix');
    expect(host.querySelector('[data-entry="request-a"]')).not.toBeNull();
    click('[data-format="parsed"]');
    await settle();
    click('[data-jump="response"]');
    await settle();
    expect(host.querySelector('[data-entry="result-a"]')?.getAttribute('aria-pressed')).toBe('true');
    await filter('工具结果');
    expect(host.querySelectorAll('.trace-entry')).toHaveLength(2);
    click('[data-role-toggle="assistant"]');
    await settle();
    expect(host.querySelectorAll('.trace-entry')).toHaveLength(5);
    click('[data-entry="request-b"]');
    await settle();
    click('[data-jump="pair"]');
    await settle();
    expect(host.querySelectorAll('.trace-entry')).toHaveLength(3);
    expect(host.querySelector('[data-entry="request-b"]')?.getAttribute('aria-pressed')).toBe('true');
    click('[data-jump="request"]');
    await settle();
    expect(host.querySelectorAll('.trace-chip[aria-pressed="true"]')).toHaveLength(2);
  });

  it('copies individual sections, offers the full JSON on clipboard failure and resets feedback', async () => {
    withExchanges();
    const write = vi.fn<(value: string) => Promise<boolean>>();
    write.mockResolvedValueOnce(true).mockResolvedValue(false);
    vi.stubGlobal('kimiDesktop', { writeClipboardText: write });
    app.mount(host);
    await settle();
    click('[data-copy="result-a"]');
    await settle();
    expect(write).toHaveBeenCalledWith(longResult);
    expect(host.querySelector('[data-testid="traceCopyStatus"]')?.textContent).toContain('已复制');
    click('[data-format="source"]');
    await settle();
    click('[data-copy="source"]');
    await settle();
    const area = host.querySelector<HTMLTextAreaElement>('[data-testid="manual"]');
    assert.isNotNull(area);
    expect(area.value).toBe(host.querySelector('.source-pre')?.textContent);
    expect(JSON.parse(area.value)).toMatchObject({ request: { id: 'a' }, response: { content: longResult } });
    click('[data-testid="traceNext"]');
    await settle();
    expect(host.querySelector('[data-testid="manual"]')).toBeNull();
  });

  it('starts narrow layouts on the list, restores focus on Back and consumes Escape before the dialog', async () => {
    vi.stubGlobal('innerWidth', 390);
    withExchanges();
    app.mount(host);
    await settle();
    expect(api.getSessionContextItem).not.toHaveBeenCalled();
    expect(host.querySelector('.context-message')).toBeNull();
    click('[data-entry="request-a"]');
    await settle();
    expect(document.activeElement).toBe(host.querySelector('[data-testid="traceBack"]'));
    click('[data-testid="traceBack"]');
    await settle();
    expect(document.activeElement).toBe(host.querySelector('[data-entry="request-a"]'));
    click('[data-entry="request-c"]');
    await settle();
    const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    host.querySelector('.message-back')?.dispatchEvent(escape);
    await settle();
    expect(escape.defaultPrevented).toBe(true);
    expect(host.querySelector('.context-message')).toBeNull();
    expect(document.activeElement).toBe(host.querySelector('[data-entry="request-c"]'));
  });

  it('discards late snapshots and details after switching sessions and records', async () => {
    let resolvePage: (value: SessionContextItemsResponse) => void = () => { throw new Error('No pending page'); };
    api.getSessionContextItems.mockReturnValueOnce(new Promise((resolve) => { resolvePage = resolve; }));
    app.mount(host);
    sessionId.value = 's2';
    await settle();
    resolvePage(page('s1', { offset: 0, limit: 500 }));
    await settle();
    expect(host.querySelector('.trace-entry')?.textContent).toContain('s2 item 0');
    let resolveDetail: (value: SessionContextItemDetail) => void = () => { throw new Error('No pending detail'); };
    api.getSessionContextItem.mockReturnValueOnce(new Promise((resolve) => { resolveDetail = resolve; }));
    click('[data-entry="message-1"]');
    await nextTick();
    click('[data-entry="message-2"]');
    await settle();
    resolveDetail({
      id: 'message-1', role: 'user', tokens: 10, has_media: false,
      parts: [{ kind: 'text', text: 'stale' }], raw: {},
    });
    await settle();
    expect(host.querySelector('.source-pre')?.textContent).toBe('full message-2');
  });

  it('offers a retry for a failed first read', async () => {
    api.getSessionContextItems.mockRejectedValueOnce(new Error('offline'));
    app.mount(host);
    await settle();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('offline');
    click('.current-error button');
    await settle();
    expect(host.querySelectorAll('.trace-entry')).toHaveLength(20);
  });
});

it('copies raw prompts and formats segmented tool calls', () => {
  const detail: SessionContextItemDetail = {
    id: 'system', role: 'system', tokens: 10, has_media: false, raw: 'Intro\n\n# Skills\n\nList', parts: [],
  };
  expect(contextItemText(detail)).toBe(detail.raw);
  expect(contextItemText({ ...detail, raw: null, parts: [
    { kind: 'text', text: 'read' }, { kind: 'function', name: 'Read', data: { path: 'file' } },
  ] })).toBe('read\n\nRead\n{\n  "path": "file"\n}');
});
