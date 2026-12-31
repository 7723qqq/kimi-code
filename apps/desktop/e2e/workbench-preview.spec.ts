import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';

import type { Locator } from '@playwright/test';

import { expect, test } from './fixtures/app';
import { say } from './fixtures/model';

function logLine(i: number): string {
  const message = i % 137 === 0 ? 'WARN    slow frame' : 'INFO    render row';
  return `[${String(i).padStart(5, '0')}] ${message}  duration=${(i * 7) % 60}ms  viewport=${i}..${i + 42}`;
}

function viewport(viewer: Locator) {
  return viewer.evaluate(async (el) => {
    await document.fonts.ready;
    await new Promise<void>((resolve) => {
      requestAnimationFrame(() => { requestAnimationFrame(() => { resolve(); }); });
    });
    const top = el.getBoundingClientRect().top;
    const rows = [...el.querySelectorAll<HTMLElement>('.hl-row[data-line]')];
    const first = rows.find((row) => row.getBoundingClientRect().bottom > top);
    return {
      line: Number(first?.dataset['line']),
      height: first?.getBoundingClientRect().height ?? 0,
      count: rows.length,
      width: el.clientWidth,
      gap: first ? first.getBoundingClientRect().top - top : Infinity,
      bottom: el.scrollHeight - el.clientHeight - el.scrollTop,
    };
  });
}

async function checkAnchor(viewer: Locator, line: number) {
  const view = await viewport(viewer);
  expect(view.count).toBeGreaterThan(0);
  expect(view.count).toBeLessThan(250);
  expect(view.gap).toBeLessThanOrEqual(1);
  expect(Math.abs(view.line - line)).toBeLessThanOrEqual(1);
  return view;
}

test.use({ permissionMode: 'auto' });

test('file preview keeps a measured window through reflow, navigation and copy', async ({ app, model }) => {
  const page = app.window;
  const log = Array.from({ length: 30_000 }, (_, index) => logLine(index + 1)).join('\n');
  await writeFile(join(app.workspace, 'preview.log'), log, { flag: 'wx' });
  await writeFile(join(app.workspace, 'short.ts'), 'x;\n'.repeat(9999) + 'last;', { flag: 'wx' });
  await page.evaluate(() => { localStorage.setItem('kimi-locale', 'zh'); });
  await page.reload();
  await page.setViewportSize({ width: 1440, height: 900 });
  model.sideReply('文件预览');
  model.script(say('## 打开预览文件'));
  await page.getByRole('combobox', { name: '消息输入框' }).fill('预览日志');
  await page.getByTestId('send').click();
  await expect(page.getByRole('heading', { name: '打开预览文件' })).toBeVisible();
  await page.getByTestId('launchList').getByRole('button', { name: /^文件/ }).click();
  const tree = page.getByTestId('fileTree');
  await tree.getByText('preview.log', { exact: true }).click();
  const host = page.getByTestId('filePreviewHost');
  const viewer = host.getByRole('region', { name: '文件内容' });
  const status = host.getByTestId('stats');
  const lineInput = host.getByRole('spinbutton', { name: '行号' });
  const search = host.getByRole('searchbox', { name: '查找文本' });
  const row = (line: number) => viewer.locator(`[data-line="${line}"]`);
  const jump = async (line: number) => {
    await lineInput.fill(String(line));
    await lineInput.press('Enter');
    await expect(row(line)).toHaveAttribute('aria-current', 'location');
    await expect(row(line)).toBeInViewport();
  };
  await expect(row(1)).toContainText(logLine(1));
  await expect(status).toHaveText('共 30000 行');
  await expect(row(30_000)).toHaveCount(0);
  await jump(8000);
  const start = await viewport(viewer);
  expect(start.line).toBeGreaterThan(7950);
  expect(start.line).toBeLessThanOrEqual(8000);
  expect(start.count).toBeLessThan(250);
  await host.getByRole('button', { name: '开启自动换行' }).click();
  const wrapped = await checkAnchor(viewer, start.line);
  expect(wrapped.height).toBeGreaterThan(start.height);
  await expect(host.locator('.fp-window')).toContainText(`渲染 ${wrapped.count} 行`);
  await viewer.evaluate((el) => { el.style.width = '228px'; });
  const narrow = await checkAnchor(viewer, start.line);
  expect(narrow.width).toBeLessThan(wrapped.width);
  expect(narrow.height).toBeGreaterThan(wrapped.height);
  await viewer.locator('.hl-code').evaluate((el) => { el.style.fontSize = '20px'; });
  expect((await checkAnchor(viewer, start.line)).height).toBeGreaterThan(narrow.height);
  await viewer.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await expect(row(30_000)).toBeInViewport();
  expect((await viewport(viewer)).bottom).toBeLessThanOrEqual(1);
  await expect(row(1)).toHaveCount(0);
  await jump(1);
  await jump(30_000);
  await expect(row(30_000)).toContainText(logLine(30_000));
  await lineInput.fill('30001');
  await host.getByRole('button', { name: '跳到行' }).click();
  await expect(lineInput).toHaveAttribute('aria-invalid', 'true');
  await expect(status).toContainText('1 到 30000');
  await expect(row(30_000)).toBeInViewport();

  await viewer.press('ControlOrMeta+f');
  await expect(search).toBeFocused();
  await search.fill('warn');
  await search.press('Enter');
  await expect(row(137).locator('mark')).toHaveText('WARN');
  await expect(row(137).locator('mark')).toBeInViewport();
  await expect(status).toContainText('1 / 218');
  await host.getByRole('button', { name: '查找下一个' }).click();
  await expect(row(274).locator('mark')).toBeInViewport();
  await search.press('Shift+Enter');
  await expect(row(137).locator('mark')).toBeInViewport();
  await host.getByRole('button', { name: '查找上一个' }).click();
  await expect(row(29866).locator('mark')).toBeInViewport();
  await expect(status).toContainText('218 / 218');
  await search.fill('missing preview marker');
  await search.press('Enter');
  await expect(status).toHaveText('没有找到匹配内容');
  await expect(viewer.locator('mark')).toHaveCount(0);
  await host.getByRole('button', { name: '关闭自动换行' }).click();
  await search.fill('30000..30042');
  await search.press('Enter');
  await expect(row(30_000).locator('mark')).toBeInViewport();
  await viewer.focus();
  await page.keyboard.press('ControlOrMeta+a');
  const copied = await viewer.evaluate((el) => {
    const clipboardData = new DataTransfer();
    el.dispatchEvent(new ClipboardEvent('copy', { bubbles: true, cancelable: true, clipboardData }));
    const text = clipboardData.getData('text/plain');
    return { length: text.length, last: text.split('\n').at(-1) };
  });
  expect(copied).toEqual({ length: log.length, last: logLine(30_000) });
  expect((await viewport(viewer)).count).toBeLessThan(250);

  await tree.getByText('short.ts', { exact: true }).click();
  await expect(status).toHaveText('共 10000 行');
  await expect(search).toHaveValue('');
  await expect(row(1)).toBeInViewport();
  await expect(row(10_000)).toHaveCount(0);
  await jump(10_000);
  await expect(row(10_000)).toContainText('last;');
  expect((await viewport(viewer)).count).toBeLessThan(250);
});
