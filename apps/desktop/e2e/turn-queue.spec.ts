import { todos } from './fixtures/agents';
import { expect, test } from './fixtures/app';
import { held, messageProblems, say } from './fixtures/model';
import { closeSettings, openSettings } from './fixtures/settings';

const P1 = 'Draft the release notes';
const Q1 = 'Also list the breaking changes';
const Q2 = 'Finally thank the contributors';
const P1_REPLY = ['Drafting the ', 'release notes now.'];
const Q1_REPLY = 'Breaking changes are listed.';
const Q2_REPLY = 'Contributors are thanked.';

const showsTwoQueueRows = (el: SVGElement | HTMLElement): boolean =>
  el.scrollHeight > el.clientHeight &&
  Math.abs(el.clientHeight - 2 * el.children[0]!.getBoundingClientRect().height) <= 1;

const NARROW_SELECTORS = ['.q-turn', '.stats-summary', '.dock-workbar'];

const fitsNarrowDock = (el: SVGElement | HTMLElement, selectors: string[]): boolean =>
  selectors.every(selector => {
    const bar = el.querySelector(selector);
    return bar !== null && bar.clientWidth > 0 && bar.scrollWidth <= bar.clientWidth + 1;
  });

test('messages queued during a running turn run once each, in order, after it', async ({ app, model }) => {
  const dialog = await openSettings(app.window, 'Agent & Sessions');
  const queueTab = dialog.getByRole('tablist', { name: 'Send while running' }).getByRole('tab', { name: 'Queue' });
  await queueTab.click();
  await expect(queueTab).toHaveAttribute('aria-selected', 'true');
  await closeSettings(app.window);

  const p1 = model.hold('p1');
  const q1 = model.hold('q1');
  const q2 = model.hold('q2');
  model.script(held('p1', say(P1_REPLY), 1), held('q1', say(Q1_REPLY)), held('q2', say(Q2_REPLY)));
  const first = await app.startTurn(P1);
  expect(first.userTextsSinceReply).toEqual([P1]);
  await p1.reached();
  const transcript = app.window.getByRole('list').first();
  await expect(transcript.getByText(P1_REPLY[0]!.trim(), { exact: true })).toBeVisible();
  await expect(app.window.getByRole('button', { name: 'Interrupt', exact: true })).toBeVisible();

  await app.submit(Q1);
  await app.submit(Q2);
  await expect(app.window.getByText('2 waiting to send')).toBeVisible();
  await app.snapshot('two-queued');
  await expect(app.window.getByRole('button', { name: Q1, exact: true })).toBeVisible();
  await expect(app.window.getByRole('button', { name: Q2, exact: true })).toBeVisible();
  const rows = app.window.locator('.q-stack .q-turn');
  await rows.last().getByRole('button', { name: 'Withdraw', exact: true }).click();
  await expect(rows.locator('.q-body')).toHaveText([Q1]);
  await app.window.getByRole('button', { name: 'Restore to queue', exact: true }).click();
  await expect(rows.locator('.q-body')).toHaveText([Q1, Q2]);
  await expect(rows.last().getByRole('button', { name: 'Withdraw', exact: true })).toBeEnabled();
  expect(model.requests()).toHaveLength(1);

  const interrupt = app.window.getByRole('button', { name: 'Interrupt', exact: true });
  const working = app.window.getByRole('status').filter({ hasText: /Working…|Requesting…/ }).first();
  p1.release();
  await q1.reached();
  await expect(transcript.getByText(P1_REPLY.join(''), { exact: true })).toBeVisible();
  await expect(app.window.getByText('1 waiting to send')).toBeVisible();
  await expect(interrupt).toBeVisible();
  await expect(working).toBeVisible();

  q1.release();
  await q2.reached();
  await expect(transcript.getByText(Q1_REPLY, { exact: true })).toBeVisible();
  await expect(app.window.getByText(/waiting to send/)).toHaveCount(0);
  await expect(interrupt).toBeVisible();
  await expect(working).toBeVisible();

  q2.release();
  await expect(transcript.getByText(Q2_REPLY, { exact: true })).toBeVisible();
  await expect(interrupt).toBeHidden();
  await expect(app.window.getByRole('status').filter({ hasText: /Working…|Requesting…/ })).toHaveCount(0);

  const requests = model.requests();
  expect(requests).toHaveLength(3);
  expect(requests[1]!.userTextsSinceReply).toEqual([Q1]);
  expect(requests[2]!.userTextsSinceReply).toEqual([Q2]);
  expect(requests[2]!.texts('user').filter(text => text === Q1)).toHaveLength(1);
  expect(requests[2]!.texts('user').filter(text => text === Q2)).toHaveLength(1);
  for (const request of requests) expect(messageProblems(request.messages)).toEqual([]);
  expect(model.aborts()).toBe(0);

  const text = await transcript.innerText();
  const order = [P1, P1_REPLY.join(''), Q1, Q1_REPLY, Q2, Q2_REPLY].map(part => text.indexOf(part));
  expect(order.every(index => index >= 0)).toBe(true);
  expect(order).toEqual([...order].toSorted((a, b) => a - b));
  for (const prompt of [P1, Q1, Q2]) await expect(transcript.getByText(prompt, { exact: true })).toHaveCount(1);
  await expect(app.window.getByRole('alert')).toHaveCount(0);
});

test('dock queue preserves drafts, reorders, edits, withdraws and inserts individual messages', async ({ app, model }) => {
  const page = app.window;
  const reply = model.hold('reply');
  const inserted = model.hold('inserted');
  model.script(
    todos(['Draft', 'in_progress'], ['Publish', 'pending']),
    held('reply', say(P1_REPLY), 1),
    held('inserted', say(Q2_REPLY)),
  );
  await app.startTurn(P1);
  await reply.reached();
  const dock = page.locator('.chat-dock');
  const input = page.getByRole('combobox', { name: 'Message input' });
  const queue = dock.locator('.q-stack');
  const rows = queue.locator('.q-turn');
  const texts = rows.locator('.q-body');
  const enqueue = async (text: string) => {
    await input.click();
    await page.keyboard.type(text);
    await page.keyboard.press('ControlOrMeta+Enter');
    await expect(rows.filter({ hasText: text }).getByRole('button', { name: 'Withdraw' })).toBeEnabled();
  };
  await expect(queue).toHaveCount(0);
  await app.snapshot('empty-queue');
  const third = 'Check the changelog for missing entries before publishing the release';
  await enqueue(Q1);
  await enqueue(Q2);
  await enqueue(third);
  await expect(texts).toHaveText([Q1, Q2, third]);
  const list = queue.locator('.q-list');
  await expect.poll(() => list.evaluate(showsTwoQueueRows)).toBe(true);
  const header = queue.getByRole('button', { name: '3 waiting to send' });
  await header.click();
  await expect(list).toBeHidden();
  await header.click();
  await expect(list).toBeVisible();
  await list.evaluate(el => { el.scrollTop = 0; });
  await app.snapshot('queue-expanded');
  await rows.nth(1).locator('.q-grip').dragTo(rows.first(), { targetPosition: { x: 45, y: 5 } });
  await expect(texts).toHaveText([Q2, Q1, third]);
  await rows.nth(2).locator('.q-grip').press('Alt+ArrowUp');
  await expect(texts).toHaveText([Q2, third, Q1]);
  await rows.nth(1).getByRole('button', { name: 'Withdraw' }).click();
  await expect(texts).toHaveText([Q2, Q1]);
  await input.click();
  await page.keyboard.type('Keep this draft');
  const withdrawn = dock.getByRole('region', { name: 'Withdrawn messages' });
  const restore = withdrawn.getByRole('button', { name: 'Restore to queue', exact: true });
  await expect(withdrawn.getByText(third, { exact: true })).toBeVisible();
  await restore.click();
  await expect(texts).toHaveText([Q2, Q1, third]);
  await expect(withdrawn).toHaveCount(0);
  await expect(input.getByRole('paragraph')).toHaveText(['Keep this draft']);
  await rows.last().getByRole('button', { name: 'Withdraw' }).click();
  await expect(texts).toHaveText([Q2, Q1]);
  await rows.first().getByRole('button', { name: 'Edit', exact: true }).click();
  await expect(input.getByRole('paragraph')).toHaveText(['Keep this draft']);
  const notice = page.getByRole('status').filter({ hasText: 'Finish your current draft' });
  await expect(notice).toBeVisible();
  await notice.getByRole('button').click();
  await expect(texts).toHaveText([Q2, Q1]);
  await input.click();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.press('Backspace');
  await rows.first().getByRole('button', { name: 'Edit', exact: true }).click();
  await expect(input.getByRole('paragraph')).toHaveText([Q2]);
  await expect(texts).toHaveText([Q1]);
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(texts).toHaveText([Q1, Q2]);
  const stats = dock.locator('.session-stats');
  await stats.locator('[aria-haspopup="dialog"]').click();
  await expect(page.locator('.stats-details')).toBeVisible();
  await app.snapshot('statistics');
  await page.keyboard.press('Escape');
  await expect(page.locator('.stats-details')).toBeHidden();
  await dock.locator('[data-pill="todos"]').click();
  const panel = dock.locator('.dock-work-panel');
  await expect(panel).toBeVisible();
  await expect.poll(() => panel.evaluate(el => el.getBoundingClientRect().bottom <=
    document.querySelector('.q-stack')!.getBoundingClientRect().top + 1)).toBe(true);
  await app.snapshot('tasks-and-queue');
  await dock.locator('[data-pill="todos"]').click();
  await expect(panel).toBeHidden();
  await page.setViewportSize({ width: 420, height: 720 });
  await expect.poll(() => dock.evaluate(fitsNarrowDock, NARROW_SELECTORS)).toBe(true);
  await test.info().attach('narrow-queue', { body: await dock.screenshot(), contentType: 'image/png' });
  await rows.nth(1).getByRole('button', { name: 'Insert' }).click();
  reply.release();
  expect((await inserted.reached()).userTextsSinceReply).toEqual([Q2]);
  await expect(texts).toHaveText([Q1]);
  await expect(page.getByRole('list').first().getByText(Q2, { exact: true })).toHaveCount(1);
  await rows.first().getByRole('button', { name: 'Withdraw' }).click();
  await expect(queue).toHaveCount(0);
  await expect(restore).toHaveCount(2);
  await expect(withdrawn.getByText(Q1, { exact: true })).toBeVisible();
  await expect(withdrawn.getByText(third, { exact: true })).toBeVisible();
  await expect(withdrawn.getByText(Q2, { exact: true })).toHaveCount(0);
  inserted.release();
  await expect(page.getByText(Q2_REPLY, { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Interrupt', exact: true })).toBeHidden();
  await expect(restore.first()).toBeDisabled();
  await expect(restore.last()).toBeDisabled();
  await withdrawn.getByRole('button', { name: 'Clear withdrawn messages' }).click();
  await expect(withdrawn).toHaveCount(0);
  expect(model.requests().flatMap(request => request.userTextsSinceReply)).toEqual([P1, Q2]);
});
