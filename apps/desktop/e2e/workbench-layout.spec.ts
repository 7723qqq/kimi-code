import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';

import type { Locator, Page } from '@playwright/test';
import { expect, test, type DesktopApp } from './fixtures/app';
import { subagent, todos } from './fixtures/agents';
import { bash, batch, call, held, say } from './fixtures/model';
import { closeSettings, openSettings } from './fixtures/settings';
import { enableTerminalScreenReader, screenText, shellCommands, shellEnv } from './fixtures/terminal';

const reply = [
  '## 先让眼前的代码显示出来',
  '找到两个明显的卡点：一个是打开文件时给全部代码上色，另一个是开启自动换行后，把原本按需显示的内容一次性铺满了。',
  '以 **3 万行日志**为例，首屏只需要显示 132 行。打开换行后，页面却创建了约 9 万个元素。',
  '```typescript\nconst virtualEnabled = computed(() =>\n  props.virtualize && !isDiff.value && !props.wrap\n)\n```',
  '### 建议怎么改？',
  '先显示可见范围，滚动到哪里再处理哪里。即使开启换行，也要记住你正在读的那一行。',
].join('\n\n');

const shellPrompt = process.platform === 'win32' ? /^PS [^>]+>/m : /e2e\$/;
const workspaceNames = ['kimi-code', 'vis-web', 'app-ui', 'remote-box'];
const workspaces = workspaceNames.map((name, index) => ({
  kind: 'business', key: `business:${name}`, business_id: name, name, status: 'STATUS_ACTIVE',
  current: index === 0, disabled: false, switchable: true, roles: [index === 0 ? 'ROLE_OWNER' : 'ROLE_MEMBER'],
}));

async function startPreview(page: Page): Promise<Locator> {
  const input = page.getByRole('combobox', { name: '消息输入框' });
  await input.fill('打开大文件的时候很卡，帮我看看哪里能优化？');
  const send = page.getByTestId('send');
  await expect(send).toBeEnabled();
  await send.click();
  await expect(page.getByRole('heading', { name: '先让眼前的代码显示出来' })).toBeVisible();
  return input;
}

async function closeInfo(page: Page): Promise<void> {
  if (await page.locator('.session-info').isVisible()) await page.locator('.ch-session-info').click();
  await expect(page.locator('.session-info')).toBeHidden();
}

async function terminalMenu(app: DesktopApp): Promise<Page> {
  return await app.window.locator('.term-menu, .panel-context-menu').isVisible() ? app.window : app.overlay();
}

async function revealTerminal(page: Page, host: Locator): Promise<void> {
  if (!await host.isVisible()) await page.locator('.right-panel-toggle').click();
}

test.use({ permissionMode: 'auto', appEnv: shellEnv });

test('desktop workbench keeps the transcript readable, activity reachable and dialogs in bounds', async ({ app, model }, info) => {
  const page = app.window;
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.evaluate(() => {
    localStorage.setItem('kimi-locale', 'zh');
    localStorage.setItem('kimi-web.motion', 'full');
    localStorage.setItem('kimi-web.color-scheme', 'light');
  });
  await page.reload();
  await page.setViewportSize({ width: 1440, height: 900 });
  const capture = async (name: string) => {
    await page.mouse.move(0, 0);
    await page.evaluate(async () => {
      await document.fonts.ready;
      await new Promise<number>(resolve => {
        requestAnimationFrame(() => { requestAnimationFrame(resolve); });
      });
      const running = document.getAnimations().filter(a => a.playState === 'running');
      await Promise.allSettled(running.filter(a => a.effect?.getComputedTiming().iterations !== Infinity).map(a => a.finished));
    });
    await page.screenshot({ path: info.outputPath(`${name}.png`), scale: 'css' });
  };
  model.sideReply('优化大文件预览');
  model.script({ ...say(reply), usage: { promptTokens: 30000, completionTokens: 400 } });
  const input = await startPreview(page);
  const usage = page.getByTestId('contextBlock');
  await expect(usage.getByRole('progressbar')).toHaveAttribute('value', '24');
  await expect(usage.locator('.ctx-role-row')).toHaveCount(3);
  await expect(page.locator('.session-stats .stats-usage')).toHaveText('24%');
  await expect(page.locator('.ctx-trigger')).toHaveAttribute('aria-label', /\(24%\)/);
  const heading = page.getByRole('heading', { name: '先让眼前的代码显示出来' });
  const paragraph = page.locator('.a-msg .paragraph-node').first();
  const overview = page.getByTestId('overview');
  await expect(overview).toBeVisible();
  await expect(overview).toHaveCSS('opacity', '1');
  const grid = page.getByTestId('workGrid');
  await expect(grid).toBeInViewport();
  const goalCard = await grid.getByTestId('goalCard').boundingBox();
  const planCard = await grid.getByTestId('planCard').boundingBox();
  expect(planCard!.y).toBeGreaterThan(goalCard!.y + goalCard!.height);
  expect(planCard!.width).toBeCloseTo((await grid.boundingBox())!.width, 0);
  expect(goalCard!.width * 2 + 6).toBeCloseTo(planCard!.width, 0);
  const snippet = page.locator('.a-msg .code-block-container');
  await expect(snippet.locator('.md-code-nums-toggle')).toHaveAttribute('aria-pressed', 'true');
  await expect(snippet.locator('pre[data-md-nums="on"][data-overflow="wrap"] [data-line]')).toHaveCount(3);
  await expect(snippet.locator('.code-open-file')).toHaveCount(0);
  await expect(page.locator('.chat.workbench .working-indicator')).toHaveCount(0);
  await heading.click();
  await page.locator('.panes.is-transcript').evaluate(el => { el.scrollTop = 0; });
  await capture('main-light');
  const layout = await page.evaluate(() => {
    const selectors = ['.u-bub', '.u-meta', '.byline', '.a-msg h2', '.a-msg p', '.a-msg h3',
      '.code-block-container', '.code-block-header', '.code-editor-container', '.a-msg-ft', '.chat-dock .composer-card',
      '.panel-tab-bar', '.workspace-views', '.workspace-views [data-view]', '.ptb-tail', '.project-strip'];
    return Object.fromEntries(selectors.map(selector => [selector, [...document.querySelectorAll(selector)].map(el => {
      const { x, y, width, height } = el.getBoundingClientRect();
      const { fontSize, lineHeight, color } = getComputedStyle(el);
      return { x, y, width, height, fontSize, lineHeight, color };
    })]));
  });
  await writeFile(info.outputPath('layout.json'), JSON.stringify(layout, null, 2));
  expect(layout['.code-block-header']?.[0]?.height).toBeCloseTo(42, 0);
  expect(Math.abs(layout['.code-block-container']![0]!.height - 140)).toBeLessThan(2);
  const body = layout['.a-msg p']![0]!;
  const composer = layout['.chat-dock .composer-card']![0]!;
  expect(body.x + body.width / 2).toBeCloseTo(composer.x + composer.width / 2, 0);
  const transcript = page.locator('.panes.is-transcript');
  await expect(transcript).toHaveCSS('scrollbar-gutter', 'stable both-edges');
  const scrollbarInset = await transcript.evaluate(el => (el.getBoundingClientRect().width - el.clientWidth) / 2);
  const readingInset = 271 + 1440 * 0.0345;
  expect(body.x - scrollbarInset).toBeCloseTo(readingInset, 0);
  expect(composer.x).toBeCloseTo(readingInset, 0);
  const gutterDelta = scrollbarInset - 10.4;
  expect(composer.x).toBeCloseTo(320.39, 0);
  expect(body.x).toBeCloseTo(330.79 + gutterDelta, 0);
  expect(body.width).toBeCloseTo(645.94 - 2 * gutterDelta, 0);
  expect(Math.abs(layout['.byline']![0]!.y - 168.5)).toBeLessThan(2);
  expect(Math.abs(layout['.a-msg h2']![0]!.y - 210.5)).toBeLessThan(2);
  expect(Math.abs(layout['.a-msg-ft']![0]!.y - 607)).toBeLessThan(2);
  await expect(heading).toHaveCSS('font-size', '21px');
  await expect(paragraph).toHaveCSS('font-size', '16px');
  await expect(paragraph).toHaveCSS('line-height', '28.48px');
  await expect(page.locator('.side')).toHaveCSS('width', '271px');
  await expect(page.locator('.global-preview')).toHaveCSS('width', '403px');
  const views = page.getByTestId('workspaceTabs');
  await expect(views.locator('button[data-view]')).toHaveCount(6);
  await expect(views.locator('button > span:visible')).toHaveText(['动态', '改动', '文件', '浏览器', '终端', '侧聊']);
  expect(await views.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  const viewWidths = layout['.workspace-views [data-view]']!.map(view => view.width);
  expect(Math.min(...viewWidths)).toBeGreaterThanOrEqual(36);
  const toggle = page.locator('.right-panel-toggle');
  await toggle.click({ trial: true });
  await expect(page.locator('.ch-ws')).toBeVisible();
  const toggleRight = await toggle.evaluate(el => el.getBoundingClientRect().right);
  expect(toggleRight).toBeLessThanOrEqual(await views.evaluate(el => el.getBoundingClientRect().left));
  await page.getByTestId('goalCard').click();
  const objective = page.getByTestId('goalInput');
  const optimize = page.getByTestId('goalOptimize');
  await expect(objective).toBeVisible();
  await expect(objective).toBeFocused();
  await expect(optimize).toBeDisabled();
  await capture('goal-dialog');
  const initialHeight = await objective.evaluate(el => el.clientHeight);
  expect(initialHeight).toBeLessThan(48);
  expect((await optimize.boundingBox())?.y).toBeCloseTo((await objective.boundingBox())!.y, 0);
  await objective.fill('优化文件预览\n保留滚动位置\n核对末行');
  await expect(optimize).toBeEnabled();
  await expect.poll(() => objective.evaluate(el => el.clientHeight)).toBeGreaterThan(initialHeight);
  await page.keyboard.press('Escape');
  const log = Array.from({ length: 30_000 }, (_, i) => `preview-ready ${i + 1}`).join('\n');
  await writeFile(join(app.workspace, 'preview.log'), log, { flag: 'wx' });
  await Promise.all(['events.json', 'metrics.csv', 'index.html', 'preview.ts'].map(name =>
    writeFile(join(app.workspace, name), 'preview-ready', { flag: 'wx' })));
  await page.getByTestId('launchList').getByRole('button', { name: /^文件/ }).click();
  await expect(page.locator('.workspace-views [data-view="files"]')).toHaveAttribute('aria-selected', 'true');
  await writeFile(info.outputPath('navigation.txt'), await views.ariaSnapshot());
  await expect(views.getByRole('tablist')).toHaveCount(1);
  await expect(views.getByRole('tab')).toHaveCount(2);
  await expect(views.getByRole('button', { name: '终端', exact: true })).toHaveCount(1);
  const tree = page.getByTestId('fileTree');
  const preview = tree.getByText('preview.log', { exact: true });
  await expect(preview).toBeVisible();
  expect(await tree.evaluate(el => el.clientHeight)).toBeGreaterThan(600);
  const search = tree.getByTestId('treeQuery');
  const refresh = page.getByTestId('fileSlot').getByTestId('treeRefresh');
  expect((await search.boundingBox())!.width).toBeCloseTo((await tree.boundingBox())!.width - 32, 0);
  expect((await refresh.boundingBox())!.y).toBeLessThan((await search.boundingBox())!.y);
  await refresh.click();
  await expect(refresh).toBeEnabled();
  await expect(preview).toBeVisible();
  await capture('files');
  const bar = page.locator('.panel-tab-bar');
  const strip = page.getByTestId('openPanelTabs');
  const files = views.locator('[data-view="files"]');
  const activity = views.locator('[data-view="activity"]');
  await expect(bar).toHaveCSS('height', '60px');
  await expect(strip).toBeHidden();
  await expect(files).toHaveCSS('font-size', '13px');
  await expect(views.getByRole('tab', { selected: true })).toHaveCount(1);
  await expect(views.locator('[data-panel-tab-id]')).toHaveCount(2);
  expect(await views.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  const titlebar = await bar.evaluate(el => {
    const probe = document.createElement('div');
    probe.style.cssText = 'position:absolute;visibility:hidden;width:env(titlebar-area-width, 100vw);height:var(--caption-reserve, 0px)';
    el.append(probe);
    const { width, height } = probe.getBoundingClientRect();
    probe.remove();
    return { viewport: innerWidth, available: width, captionReserve: height, paddingRight: getComputedStyle(el).paddingRight };
  });
  await writeFile(info.outputPath('titlebar.json'), JSON.stringify(titlebar, null, 2));
  for (const button of await bar.locator('.ptb-tail button:visible').all()) {
    await button.click({ trial: true });
    expect(await button.evaluate(el => el.getBoundingClientRect().right)).toBeLessThanOrEqual(titlebar.available + 1);
  }
  await files.press('Home');
  await expect(activity).toBeFocused();
  await expect(overview).toBeVisible();
  await activity.press('End');
  await expect(files).toBeFocused();
  await files.press('Alt+ArrowLeft');
  await expect(views.locator('[data-tab-id]').first()).toHaveAttribute('data-view', 'files');
  const dropX = await activity.evaluate(el => el.clientWidth - 3);
  await files.dragTo(activity, { targetPosition: { x: dropX, y: 26 } });
  await expect(views.locator('[data-tab-id]').first()).toHaveAttribute('data-view', 'activity');
  await expect(tree).toBeVisible();
  await files.press('Delete');
  await expect(activity).toBeFocused();
  await expect(overview).toBeVisible();
  await expect(views.locator('[data-panel-tab-id]')).toHaveCount(1);
  await files.click();
  await preview.click();
  const viewer = page.getByTestId('viewer');
  await expect(viewer.locator('[data-line="1"]')).toContainText('preview-ready 1');
  await expect(files).toHaveAttribute('aria-selected', 'true');
  await expect(strip).toBeHidden();
  await expect(viewer.locator('[data-line="30000"]')).toHaveCount(0);
  await capture('file-preview');
  await viewer.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await expect(viewer.locator('[data-line="30000"]')).toContainText('preview-ready 30000');
  await expect(viewer.locator('[data-line="1"]')).toHaveCount(0);
  await capture('file-end');
  await page.locator('.workspace-views [data-view="activity"]').click();
  await expect(page.getByTestId('overview')).toBeVisible();
  await page.locator('.ch-session-info').click();
  const sessionInfo = page.locator('.session-info.is-floating');
  await expect(sessionInfo).toBeVisible();
  await expect(sessionInfo.locator('.ctx-composition')).toBeVisible();
  await expect(sessionInfo.locator('.sif-path code')).toContainText('workspace');
  await expect(sessionInfo.locator('.si-attributes')).toContainText('权限模式完全自动');
  await expect(sessionInfo.locator('.si-attributes')).toContainText('队列消息0 条');
  const filesChip = sessionInfo.getByRole('button', { name: '关闭标签页 · 文件', exact: true });
  await expect(filesChip).toBeVisible();
  await expect(sessionInfo.locator('.sit-available', { hasText: '文件' })).toHaveCount(0);
  const summary = sessionInfo.locator('.sic-heading');
  await expect(sessionInfo.locator('.ctx-role-list')).toBeHidden();
  await expect(sessionInfo.getByText('权限模式', { exact: true })).toBeInViewport();
  await capture('session-info');
  expect(await sessionInfo.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await summary.click();
  await expect(sessionInfo.locator('.ctx-role-list')).toBeVisible();
  await expect(sessionInfo.locator('.ctx-details')).toBeVisible();
  await summary.click();
  await expect(sessionInfo.locator('.ctx-role-list')).toBeHidden();
  await expect(sessionInfo.locator('.ctx-models')).toBeVisible();
  await sessionInfo.getByRole('button', { name: '项目信息', exact: true }).click();
  const projectInfo = page.getByRole('dialog', { name: '项目信息' });
  await expect(projectInfo).toBeVisible();
  await expect(sessionInfo).toBeHidden();
  await projectInfo.getByRole('button', { name: '查看文件' }).click();
  await expect(projectInfo).toBeHidden();
  await expect(tree).toBeVisible();
  await page.locator('.ch-session-info').click();
  await filesChip.click();
  await expect(filesChip).toHaveCount(0);
  await expect(sessionInfo.locator('.sit-available', { hasText: '文件' })).toBeEnabled();
  await sessionInfo.getByRole('button', { name: '查看文件' }).click();
  await expect(sessionInfo).toBeHidden();
  await expect(tree).toBeVisible();
  await page.locator('.workspace-views [data-view="activity"]').click();
  await page.locator('.ch-session-info').click();
  await sessionInfo.getByRole('button', { name: '隐藏会话信息' }).click();
  await expect(sessionInfo).toBeHidden();
  await expect(page.locator('.ch-session-info')).toBeFocused();
  await page.locator('.ch-session-info').click();
  await sessionInfo.getByRole('button', { name: '查看上下文', exact: true }).click();
  await expect(page.getByTestId('inspector')).toBeVisible();
  await capture('context');
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('inspector')).toBeHidden();
  await closeInfo(page);
  await input.fill('保留这条追问');
  await page.locator('.ch-session-info').click();
  await page.locator('.session-info').getByRole('button', { name: '压缩上下文', exact: true }).click();
  await expect(page.getByRole('button', { name: '确认压缩' })).toBeVisible();
  await expect(page.locator('.session-info')).toBeHidden();
  await capture('compact');
  await page.getByRole('button', { name: '取消', exact: true }).click();
  await expect(input).toContainText('保留这条追问');
  await expect(page.locator('.session-info')).toBeHidden();
  await capture('follow-up');
  await input.fill('');
  await page.keyboard.press('ControlOrMeta+,');
  const settings = page.getByRole('dialog', { name: /^(设置|Settings)$/ });
  await expect(settings).toBeVisible();
  await capture('settings-light');
  const rect = await settings.boundingBox();
  expect(rect?.width).toBeCloseTo(940, 0);
  expect(rect?.height).toBeCloseTo(750, 0);
  const terminal = settings.getByRole('tab', { name: /^(终端|Terminal)$/ });
  await terminal.click();
  const label = settings.getByTestId('terminalSettings').locator('.rlabel').first();
  const hint = label.locator('.hint');
  const labelStyle = await label.evaluate(el => [getComputedStyle(el).fontSize, getComputedStyle(el).color]);
  const hintStyle = await hint.evaluate(el => [getComputedStyle(el).fontSize, getComputedStyle(el).color]);
  expect(parseFloat(hintStyle[0]!)).toBeLessThan(parseFloat(labelStyle[0]!));
  expect(hintStyle[1]).not.toBe(labelStyle[1]);
  await capture('terminal-settings');
  await page.keyboard.press('Escape');
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await expect(page.locator('html')).toHaveAttribute('data-motion', 'off');
  await expect(page.locator('html')).toHaveCSS('transform', 'none');
  expect(await page.locator('body').evaluate(el => el.getBoundingClientRect().height)).toBe(900);
  await capture('reduced-motion');
  await page.evaluate(() => { localStorage.setItem('kimi-web.color-scheme', 'dark'); });
  await page.reload();
  await expect(heading).toBeVisible();
  await expect(snippet.locator('pre[data-md-nums="on"][data-overflow="wrap"] [data-line]')).toHaveCount(3);
  await capture('main-dark');
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator('.chat-header')).toBeVisible();
  await page.locator('.panes.is-transcript').evaluate(el => { el.scrollTop = 0; });
  await capture('narrow');
  await expect(heading).toHaveCSS('font-size', '19px');
  expect((await paragraph.boundingBox())?.x).toBeCloseTo(16, 0);
  expect(await page.locator('.chat-header').evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await page.locator('.right-panel-toggle').click();
  await expect(page.getByTestId('overview')).toBeVisible();
  await expect(overview).toHaveCSS('opacity', '1');
  await page.locator('.workspace-views [data-view="activity"]').click({ trial: true });
  await capture('narrow-activity');
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('overview')).toBeHidden();
  await page.keyboard.press('ControlOrMeta+,');
  await expect(settings).toBeVisible();
  await capture('narrow-settings');
});

test('a named workbench snippet opens the source at the displayed line', async ({ app, model }, info) => {
  const page = app.window;
  await page.evaluate(() => { localStorage.setItem('kimi-locale', 'zh'); });
  await page.reload();
  await page.setViewportSize({ width: 1440, height: 900 });
  const path = join(app.workspace, 'HighlightedCode.vue');
  const code = reply.split('```typescript\n')[1]!.split('```')[0]!;
  const lines = Array.from({ length: 34 }, (_, i) => `const option${i} = ${i};`).join('\n');
  await writeFile(path, `<script setup lang="ts">\n${lines}\n${code}</script>\n`, { flag: 'wx' });
  model.sideReply('优化大文件预览');
  model.script(call('Read', { path }), say(reply.replace('```typescript', '```typescript HighlightedCode.vue:36')));
  await startPreview(page);
  const card = page.locator('.code-block-container:has(.code-open-file)');
  const open = card.getByRole('button', { name: '打开文件 · HighlightedCode.vue', exact: true });
  await expect(open).toBeVisible();
  const rows = card.locator('pre[data-md-nums="on"] [data-line]');
  await expect(rows).toHaveCount(3);
  await expect(rows.first()).toHaveCSS('counter-reset', 'md-code-line 35');
  await expect(rows.last()).toHaveCSS('counter-reset', 'none');
  await page.mouse.move(0, 0);
  await card.screenshot({ path: info.outputPath('snippet-card.png'), scale: 'css', animations: 'disabled' });
  await open.click();
  const target = page.getByTestId('viewer').locator('[data-line="36"].target');
  await expect(target).toContainText('const virtualEnabled');
  await expect(target).toBeInViewport();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: info.outputPath('snippet-source.png'), scale: 'css', animations: 'disabled' });
});

test('switching side chats restores each draft and keeps replies out of the transcript', async ({ app, model }, info) => {
  const page = app.window;
  await page.evaluate(() => { localStorage.setItem('kimi-locale', 'zh'); });
  await page.reload();
  await page.setViewportSize({ width: 1440, height: 900 });
  model.sideReply('优化大文件预览');
  model.script(say(reply), say('预览只渲染可见行。'));
  await startPreview(page);
  const main = page.getByRole('combobox', { name: '消息输入框' }).first();
  const views = page.getByTestId('workspaceTabs');
  await views.locator('[data-view="btw"]').click();
  const input = page.getByTestId('sideSlot').locator('[contenteditable="true"]').first();
  await expect(input).toBeVisible();
  const compose = page.getByTestId('sideCompose');
  await expect(page.getByTestId('sideThread')).toContainText('独立对话');
  await expect(page.getByTestId('sideMessages')).toContainText('在这里追问');
  expect((await compose.locator('.composer-card').boundingBox())?.height).toBeCloseTo(48, 0);
  await expect(page.getByTestId('openPanelTabs')).toBeHidden();
  await expect(page.locator('.panel-tab-bar')).toHaveCSS('height', '60px');
  await page.screenshot({ path: info.outputPath('side-chat.png'), animations: 'disabled' });
  await compose.locator('.composer-attach').click({ trial: true });
  await compose.getByTestId('filePick').setInputFiles({ name: 'notes.txt', mimeType: 'text/plain', buffer: Buffer.from('preview') });
  await expect(compose.getByTestId('attachRow')).toContainText('notes.txt');
  await compose.locator('.attach-chip-x').click();
  await expect(compose.getByTestId('attachRow')).toBeHidden();
  await input.fill('如何处理换行？');
  await page.getByTestId('newSide').click();
  const thread = page.getByTestId('sideThread');
  await expect(thread).toContainText('2');
  const openTabs = page.getByTestId('openPanelTabs');
  await expect(openTabs).toBeVisible();
  await expect(openTabs.getByRole('tab')).toHaveCount(3);
  await expect(openTabs.getByRole('tab', { selected: true })).toContainText('2');
  expect((await openTabs.boundingBox())?.width).toBeGreaterThan(370);
  await expect(input).not.toContainText('如何处理换行？');
  await input.fill('预览渲染了哪些行？');
  await input.press('Enter');
  await expect(page.getByTestId('sideMessages')).toContainText('预览只渲染可见行。');
  await expect(page.locator('.panes.is-transcript')).not.toContainText('预览只渲染可见行。');
  await thread.click();
  await page.getByRole('option', { name: '独立对话', exact: true }).click();
  await expect(input).toContainText('如何处理换行？');
  await views.locator('[data-view="activity"]').click();
  await expect(page.getByTestId('overview')).toBeVisible();
  await views.locator('[data-view="btw"]').click();
  await expect(input).toContainText('如何处理换行？');
  await main.fill('我的主会话草稿');
  const transcript = page.locator('.panes.is-transcript');
  const selection = transcript.getByRole('heading', { name: '先让眼前的代码显示出来' });
  await selection.scrollIntoViewIfNeeded();
  const scroll = await transcript.evaluate(el => el.scrollTop);
  const before = model.requests().length;
  const selectHeading = () => selection.evaluate(el => {
    const range = document.createRange();
    range.selectNodeContents(el);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);
  });
  await selectHeading();
  await page.getByRole('menuitem', { name: '在侧聊中追问' }).click();
  await expect(input).toContainText('先让眼前的代码显示出来');
  await expect(main).toContainText('我的主会话草稿');
  await expect(thread).toContainText('3');
  expect(model.requests()).toHaveLength(before);
  expect(await transcript.evaluate(el => el.scrollTop)).toBeCloseTo(scroll, 0);
  await page.screenshot({ path: info.outputPath('side-quote.png'), animations: 'disabled' });
  const ask = transcript.getByRole('button', { name: '选中内容追问', exact: true });
  await ask.click();
  await expect(page.getByText('请先在正文中选中一段文字再追问', { exact: true }).first()).toBeVisible();
  await expect(thread).toContainText('3');
  const peek = page.getByRole('dialog', { name: '侧边追问' });
  const followup = peek.getByRole('combobox');
  const replies = peek.getByTestId('replies');
  const askFromMenu = async () => {
    await selectHeading();
    await page.getByRole('menuitem', { name: '选中追问', exact: true }).click();
    await expect(followup).toBeFocused();
  };
  await expect(peek).toBeHidden();
  await selectHeading();
  await ask.click();
  await expect(followup).toBeFocused();
  await expect(peek.getByTestId('quote')).toHaveText('先让眼前的代码显示出来');
  await expect(peek).toContainText('只读 · 独立于主聊');
  await expect(thread).toContainText('3');
  await expect(input).toContainText('先让眼前的代码显示出来');
  await followup.fill('如何固定阅读位置？');
  await followup.press('Escape');
  await expect(peek).toBeHidden();
  await expect(ask).toBeFocused();
  await askFromMenu();
  await expect(followup).toContainText('如何固定阅读位置？');
  await expect(main).toContainText('我的主会话草稿');
  expect(model.requests()).toHaveLength(before);
  const question = '如何固定阅读位置？';
  const answer = '记录首个可见行号和行内偏移。';
  model.script(say(answer), held('selection-example', say('例如保存第 132 行。')), say('仍然是第 132 行。'));
  await followup.press('Enter');
  await expect(replies).toContainText(answer);
  const first = model.request(before);
  expect(first.userTextsSinceReply).toEqual([`> 先让眼前的代码显示出来\n\n${question}`]);
  expect(first.remindersSinceReply.some(text => text.includes('side-channel conversation'))).toBe(true);
  await expect(transcript).not.toContainText(answer);
  await followup.fill('继续留在侧聊里的草稿');
  await peek.getByRole('button', { name: '收起追问' }).click();
  await expect(transcript.getByTestId('chat')).toBeFocused();
  await askFromMenu();
  await expect(replies).toContainText(answer);
  await expect(followup).toContainText('继续留在侧聊里的草稿');
  expect(await transcript.evaluate(el => el.scrollTop)).toBeCloseTo(scroll, 0);
  await expect(replies.locator('.byline, .working-indicator')).toHaveCount(0);
  await expect(peek.getByRole('button', { name: '移到侧聊' })).toHaveCSS('border-top-width', '0px');
  await expect(page.getByText('请先在正文中选中一段文字再追问', { exact: true })).toBeHidden();
  await page.screenshot({ path: info.outputPath('selection-peek.png'), animations: 'disabled' });
  const hold = model.hold('selection-example');
  await peek.getByRole('button', { name: /能举个例子吗/ }).click();
  const second = await hold.reached();
  expect(second.userTextsSinceReply).toEqual(['能举个例子吗？']);
  expect(second.texts('assistant').join('\n')).toContain(answer);
  await expect(peek.locator('.stop')).toBeVisible();
  await peek.getByRole('button', { name: '移到侧聊' }).click();
  await expect(peek).toBeHidden();
  await expect(thread).toContainText('4');
  await expect(input).toContainText('继续留在侧聊里的草稿');
  await expect(page.getByTestId('sideOrigin')).toHaveText('先让眼前的代码显示出来');
  hold.release();
  await expect(page.getByTestId('sideMessages')).toContainText('例如保存第 132 行。');
  await expect(page.getByTestId('sideMessages')).toContainText(answer);
  await expect(page.getByTestId('sideSlot').locator('.stop')).toBeHidden();
  await input.fill('是哪一行？');
  await input.press('Enter');
  await expect(page.getByTestId('sideMessages')).toContainText('仍然是第 132 行。');
  await expect(transcript).not.toContainText('仍然是第 132 行。');
  await expect(main).toContainText('我的主会话草稿');
  await askFromMenu();
  await expect(replies).toContainText('仍然是第 132 行。');
  await expect(page.getByTestId('sideCompose')).toHaveCount(1);
  await followup.press('Escape');
  await expect(thread).toContainText('4');
  await page.getByRole('button', { name: '收起侧聊' }).click();
  await expect(page.getByTestId('sideSlot')).toBeHidden();
  await page.setViewportSize({ width: 390, height: 610 });
  await selection.scrollIntoViewIfNeeded();
  await askFromMenu();
  await expect(replies).toContainText('仍然是第 132 行。');
  await expect.poll(() => peek.evaluate(el => {
    const rect = el.getBoundingClientRect();
    return Math.max(-rect.left, rect.right - innerWidth, -rect.top, rect.bottom - innerHeight);
  })).toBeLessThanOrEqual(0);
  await followup.press('Escape');
  await expect(peek).toBeHidden();
  await expect(page.getByTestId('sideSlot')).toBeHidden();
  expect(model.requests()).toHaveLength(before + 3);
});

test('right dock preference survives reload and moving a live shell preserves its process', async ({ app, model }, info) => {
  const page = app.window;
  await page.setViewportSize({ width: 1440, height: 900 });
  await enableTerminalScreenReader(page);
  const settings = await openSettings(page, 'Terminal');
  const right = settings.locator('[data-pf="terminal"]').getByRole('tab', { name: 'Right' });
  await right.click();
  await expect(right).toHaveAttribute('aria-selected', 'true');
  await closeSettings(page);
  await page.evaluate(() => { localStorage.setItem('kimi-locale', 'zh'); });
  await page.reload();
  model.sideReply('优化大文件预览');
  model.script(say(reply));
  const message = await startPreview(page);
  await message.click();
  await page.keyboard.press('Control+Backquote');
  const side = page.getByTestId('termSlot').filter({ visible: true });
  const host = side.locator('.terminal-host');
  await expect(host).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => screenText(host), { timeout: 30_000 }).toMatch(shellPrompt);
  const runPid = async (label: string) => {
    const terminal = page.locator('.terminal-host:visible');
    await terminal.locator('.xterm-screen').click();
    await page.keyboard.type(shellCommands.shellPid(label));
    await page.keyboard.press('Enter');
    const pattern = new RegExp(`^${label}-pid-(\\d+)`, 'm');
    await expect.poll(() => screenText(terminal)).toMatch(pattern);
    return pattern.exec(await screenText(terminal))?.[1];
  };
  const pid = await runPid('right');
  await page.screenshot({ path: info.outputPath('terminal-right.png') });
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.screenshot({ path: info.outputPath('terminal-dark.png'), animations: 'disabled' });
  await page.emulateMedia({ colorScheme: 'light' });
  await side.getByTestId('termChoose').click();
  const menu = await terminalMenu(app);
  await expect(menu.getByText(/^(终端设置与升级|Terminal settings and updates)$/)).toBeVisible();
  await app.snapshot('terminal-chooser');
  await menu.keyboard.press('Escape');
  await expect(side.getByTestId('termChoose')).toHaveAttribute('aria-expanded', 'false');
  await side.getByRole('tab', { selected: true }).click({ button: 'right' });
  const contextMenu = await terminalMenu(app);
  await expect(contextMenu.getByRole('menuitem', { name: '关闭其他标签页' })).toBeDisabled();
  await expect(contextMenu.getByRole('menuitem', { name: '关闭右侧标签页' })).toBeDisabled();
  await expect(contextMenu.getByRole('menuitem', { name: '关闭所有标签页' })).toBeEnabled();
  const move = contextMenu.getByRole('menuitem', { name: '移到底部面板' });
  await expect(move).toBeVisible();
  await app.snapshot('terminal-menu');
  await move.click();
  const bottom = page.locator('.terminal-panel');
  await expect(bottom.locator('.terminal-host')).toBeVisible();
  expect(await runPid('bottom')).toBe(pid);
  await page.screenshot({ path: info.outputPath('terminal-bottom.png') });
  await bottom.getByRole('button', { name: '移到右侧面板' }).click();
  await expect(host).toBeVisible();
  expect(await runPid('returned')).toBe(pid);
  await page.setViewportSize({ width: 390, height: 844 });
  await revealTerminal(page, host);
  await expect(host).toBeInViewport();
  await page.screenshot({ path: info.outputPath('terminal-mobile.png') });
});

test('account menu lists the signed-in fixture workspaces; lab optimizer persists through the daemon', async ({ app, model }, info) => {
  const page = app.window;
  const data = new Map<string, unknown>([
    ['auth', { models_ready: true, providers_count: 1, managed_provider: { status: 'authenticated' } }],
    ['oauth/userinfo', { kind: 'ok', userInfo: { nickname: 'Kimi 用户', userLevel: 0, userLevelName: 'Free', status: 'active' } }],
    ['oauth/workspaces', { kind: 'ok', workspaces }],
  ]);
  for (const [endpoint, payload] of data) {
    await page.route(`${app.serverOrigin}/api/v1/${endpoint}`, route =>
      route.fulfill({ json: { code: 0, msg: 'ok', data: payload, request_id: 'fixture' } }));
  }
  await page.evaluate(() => { localStorage.setItem('kimi-locale', 'zh'); });
  await page.reload();
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(page.getByTestId('accountTrigger')).toContainText('Kimi 用户');
  model.sideReply('优化大文件预览');
  model.script(say(reply));
  await startPreview(page);
  await page.getByTestId('accountTrigger').click();
  const account = page.getByTestId('accountMenu');
  await expect(account.locator('[data-account-option="workspace"]')).toHaveCount(3);
  await expect(account.locator('[data-account="workspaces"]')).toBeVisible();
  await page.screenshot({ path: info.outputPath('account-menu.png'), animations: 'disabled' });
  await account.locator('[data-account="workspaces"]').click();
  await expect(page.getByText('remote-box', { exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  const dialog = await openSettings(page);
  await dialog.locator('[data-pf-go="lab"]').click();
  const field = dialog.locator('[data-pf-num="optimizerTimeout"]');
  await field.fill('35');
  await dialog.getByRole('button', { name: '保存优化器设置' }).click();
  await expect(dialog.getByText('优化器设置已保存', { exact: true })).toBeVisible();
  await page.screenshot({ path: info.outputPath('lab.png'), animations: 'disabled' });
  await page.reload();
  await expect(page.getByTestId('accountTrigger')).toBeVisible();
  const reopened = await openSettings(page);
  await reopened.locator('[data-pf-go="lab"]').click();
  await expect(reopened.locator('[data-pf-num="optimizerTimeout"]')).toHaveValue('35');
  await page.keyboard.press('Escape');
  const input = page.locator('[role="combobox"][contenteditable="true"]').first();
  await input.fill('/edge');
  await input.press('Enter');
  await expect(dialog.locator('[data-pf-go="edgeGuard"]')).toHaveAttribute('aria-selected', 'true');
});

test('diff tint toggles on open changes and confirmed compaction preserves the draft', async ({ app, model }, info) => {
  const page = app.window;
  await page.setViewportSize({ width: 1440, height: 900 });
  const path = join(app.workspace, 'sample.ts');
  await writeFile(path, '\n'.repeat(35) + 'const answer = 41;\n', { flag: 'wx' });
  model.script(
    call('Read', { path }),
    call('Edit', { path, old_string: 'const answer = 41;', new_string: 'const answer = 42;' }),
    say('Updated sample.ts.\n\n```ts sample.ts:36\nconst answer = 42;\n```'),
    say('The answer is 42.'),
    say('Changed the answer in sample.ts from 41 to 42.'),
  );
  await app.startTurn('Update sample.ts to use 42');
  await expect(page.getByText('Updated sample.ts.', { exact: true })).toBeVisible();
  const header = page.locator('.code-block-header:has(.code-open-file)');
  const open = header.getByRole('button', { name: 'Open file · sample.ts' });
  await expect(header.locator('.code-file-title')).toHaveText('sample.ts');
  await expect(header.locator('.code-header-title')).toBeHidden();
  await expect(open).toBeVisible();
  await expect(page.locator('.turn-files').getByRole('button', { name: 'sample.ts' })).toBeVisible();
  const numbered = page.locator('.code-block-container pre[data-md-nums="on"]');
  await expect(numbered).toBeVisible();
  await expect(numbered.locator('[data-line]').first()).toHaveCSS('counter-reset', 'md-code-line 35');
  await page.setViewportSize({ width: 390, height: 844 });
  await open.click({ trial: true });
  expect(await header.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await page.screenshot({ path: info.outputPath('snippet-narrow.png'), animations: 'disabled', scale: 'css' });
  await page.setViewportSize({ width: 1440, height: 900 });
  await open.click();
  await expect(page.getByTestId('viewer').locator('[data-line="36"].target')).toContainText('const answer = 42;');
  await page.screenshot({ path: info.outputPath('snippet-file.png'), animations: 'disabled', scale: 'css' });
  await page.locator('.turn-files').getByRole('button', { name: 'sample.ts' }).click();
  const added = page.locator('.td .hl-row.row-add');
  const removed = page.locator('.td .hl-row.row-del');
  await expect(added).toContainText('const answer = 42;');
  await expect(removed).toContainText('const answer = 41;');
  const transparent = 'rgba(0, 0, 0, 0)';
  for (const row of [added, removed]) await expect(row).not.toHaveCSS('background-color', transparent);
  await page.screenshot({ path: info.outputPath('diff-tinted.png'), animations: 'disabled' });
  const dialog = await openSettings(page, 'General');
  await dialog.locator('[data-pf="diffTint"]').click();
  await closeSettings(page);
  for (const row of [added, removed]) await expect(row).toHaveCSS('background-color', transparent);
  await expect(added.locator('.hl-sign')).toHaveText('+');
  await expect(removed.locator('.hl-sign')).toHaveText('-');
  await page.screenshot({ path: info.outputPath('diff-plain.png'), animations: 'disabled' });
  await app.startTurn('What is the new value?');
  await expect(page.getByText('The answer is 42.', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Interrupt', exact: true })).toBeHidden();
  const input = page.getByRole('combobox', { name: 'Message input' });
  const draft = 'Keep this unsent draft';
  await input.fill(draft);
  const before = model.requests().length;
  await page.locator('.ch-session-info').click();
  await page.locator('.session-info').getByRole('button', { name: 'Compact context', exact: true }).click();
  const confirm = page.getByRole('button', { name: 'Compact', exact: true });
  await expect(confirm).toBeVisible();
  expect(model.requests()).toHaveLength(before);
  await confirm.click();
  await expect(page.getByRole('list').first().getByText(/^Context compacted/)).toBeVisible();
  await expect(input).toContainText(draft);
  expect(model.requests()).toHaveLength(before + 1);
  expect(model.request(before).texts('user').join('\n')).not.toContain(draft);
});

test('live activity and context inspector show paired tool calls, messages and usage', async ({ app, model }, info) => {
  const page = app.window;
  await page.evaluate(() => { localStorage.setItem('kimi-locale', 'zh'); });
  await page.reload();
  await page.setViewportSize({ width: 1440, height: 900 });
  model.sideReply('优化大文件预览');
  const jobs = ['代码检索', '预览渲染', '交互测试'];
  model.script(
    todos([jobs[0]!, 'in_progress'], [jobs[1]!, 'pending'], [jobs[2]!, 'pending']),
    bash('pwd', { description: '检查工作目录' }),
    batch(...jobs.map(name => subagent(`检查${name}`, name, { background: true }))),
    say(reply), say('完成检索'), say('完成渲染'), say('测试结束'),
  );
  const steps = [
    { name: jobs[0]!, done: 5, total: 6, current: '整理路径' },
    { name: jobs[1]!, done: 3, total: 8, current: '记录可见范围' },
    { name: jobs[2]!, done: 3, total: 10, current: '检查大段代码' },
  ];
  for (const { name, done, total, current } of steps) {
    const finished = Array.from({ length: done }, (_, i) => [`${name} ${i + 1}`, 'done'] as const);
    const remaining = Array.from({ length: total - done - 1 }, (_, i) => [`${name} ${done + i + 2}`, 'pending'] as const);
    model.scriptFor(`检查${name}`, todos(...finished, [current, 'in_progress'], ...remaining), held(name, say(`${name}完成`)));
  }
  const holds = jobs.map(name => model.hold(name));
  try {
    await startPreview(page);
    const cards = page.getByTestId('jobs');
    for (const { name, done, total, current } of steps) {
      const job = cards.getByRole('button', { name, exact: true });
      await expect(job).toContainText(current);
      await expect(job.locator('.steps')).toHaveText(`${done}/${total}`);
      await expect(job.locator('.track')).toHaveAttribute('aria-valuenow', String(done));
      await expect(job.locator('.track')).toHaveAttribute('aria-valuemax', String(total));
    }
    await expect(page.getByTestId('workGridMeta')).toContainText('0/3');
    await expect(page.getByTestId('workGrid').locator('.tc-status')).toHaveText(['进行中', '待开始', '待开始']);
    await expect(page.getByTestId('feed')).toContainText('预览渲染');
    await page.getByTestId('follow').click();
    await expect(page.getByTestId('follow')).toHaveAttribute('data-new', 'false');
    await page.getByTestId('follow').click();
    await page.screenshot({ path: info.outputPath('active-workbench.png') });
    await page.getByTestId('workGrid').scrollIntoViewIfNeeded();
    await page.screenshot({ path: info.outputPath('work-grid.png') });
    await page.getByTestId('launchList').scrollIntoViewIfNeeded();
    const context = page.getByTestId('contextBlock');
    await expect(context.getByRole('progressbar')).toBeVisible();
    await expect(context.locator('.ctx-role-name')).toHaveText(['工具定义', '系统提示词']);
    await expect(context.locator('.count')).toContainText('15 /');
    await expect.poll(async () => {
      const pct = await context.getByRole('progressbar').getAttribute('value');
      return await page.locator('.session-stats .stats-usage').innerText() === `${pct}%` &&
        (await page.locator('.ctx-trigger').getAttribute('aria-label'))?.includes(`(${pct}%)`);
    }).toBe(true);
    await expect(context.getByRole('button', { name: '压缩上下文' })).toBeEnabled();
    await expect(page.locator('.session-stats')).toContainText(/3 项运行中 · \d+:\d\d/);
    await page.screenshot({ path: info.outputPath('workspace-tools.png'), animations: 'disabled' });
    const inspector = page.getByTestId('inspector');
    const category = context.locator('.ctx-role-toggle').first();
    const role = await category.getAttribute('data-context-role');
    await category.click();
    await expect(inspector.locator('[data-view="messages"]')).toHaveAttribute('aria-pressed', 'true');
    await expect(inspector.locator(`[data-role-toggle="${role}"]`)).toHaveAttribute('aria-pressed', 'true');
    await page.keyboard.press('Escape');
    await expect(inspector).toBeHidden();
    await context.getByRole('button', { name: '查看详情' }).click();
    await inspector.locator('[data-view="calls"]').click();
    const item = inspector.locator('.trace-entry').filter({ hasText: 'Bash' }).first();
    await item.click();
    const content = page.getByTestId('traceContent');
    await expect(content.locator('.trace-section')).toHaveCount(2);
    await expect(content).toContainText('pwd');
    await expect(content.locator('.trace-section').last()).toContainText('workspace');
    await page.screenshot({ path: info.outputPath('context-calls.png'), animations: 'disabled' });
    await page.emulateMedia({ colorScheme: 'dark' });
    await page.screenshot({ path: info.outputPath('context-dark.png'), animations: 'disabled' });
    await page.emulateMedia({ colorScheme: 'light' });
    await content.locator('[data-jump="response"]').click();
    await expect(inspector.locator('[data-view="messages"]')).toHaveAttribute('aria-pressed', 'true');
    await expect(content).toContainText('workspace');
    await page.screenshot({ path: info.outputPath('context-messages.png') });
    await inspector.locator('[data-view="usage"]').click();
    await expect(inspector.locator('.context-scroll')).toBeVisible();
    await page.screenshot({ path: info.outputPath('context-usage.png') });
    await inspector.locator('[data-view="calls"]').click();
    await page.setViewportSize({ width: 390, height: 844 });
    await item.click();
    await expect(page.getByTestId('traceBack')).toBeVisible();
    await expect(content).toContainText('pwd');
    await page.screenshot({ path: info.outputPath('context-mobile.png') });
    await page.getByTestId('traceBack').click();
    await expect(item).toBeVisible();
    await page.screenshot({ path: info.outputPath('context-mobile-list.png'), animations: 'disabled' });
  } finally {
    for (const hold of holds) hold.release();
  }
});
