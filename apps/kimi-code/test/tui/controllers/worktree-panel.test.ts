import type { KimiWorktree, WorktreeListing, WorktreeRemovalCheck } from '@moonshot-ai/kimi-code-sdk';
import { ErrorCodes, KimiError } from '@moonshot-ai/kimi-code-sdk/lite';
import type { Component, Focusable } from '@moonshot-ai/pi-tui';
import { describe, expect, it, mock } from 'bun:test';

import { WorktreePanelController, type WorktreePanelHost } from '#/tui/controllers/worktree-panel';
import { waitForAssertion } from '#test/helpers/waitFor';

const ENTER = '\r';
const ARROW_DOWN = '[B';
const CTRL_X = '';

function worktree(overrides: Partial<KimiWorktree> = {}): KimiWorktree {
  return {
    path: '/home/me/.kimi-code/worktrees/wd_repo/feat-secret',
    name: 'feat-secret',
    head: 'abcdef1234567890',
    branch: 'kimi/feat-secret',
    missing: false,
    managed: true,
    ...overrides,
  };
}

function listing(wt: KimiWorktree): WorktreeListing {
  return {
    repoRoot: '/repo',
    currentCheckoutRoot: '/repo',
    bare: false,
    repoBranch: 'main',
    worktrees: [wt],
  };
}

function check(overrides: Partial<WorktreeRemovalCheck> = {}): WorktreeRemovalCheck {
  return {
    path: '/home/me/.kimi-code/worktrees/wd_repo/feat-secret',
    missing: false,
    branch: 'kimi/feat-secret',
    uncommittedFiles: 2,
    uniqueCommits: 7,
    openSessionIds: [],
    closedSessionCount: 0,
    ...overrides,
  };
}

function makeHost(wt = worktree()) {
  let mounted: (Component & Focusable) | undefined;
  let onDisplaced: (() => void) | undefined;
  const host = {
    harness: {
      listWorktrees: mock(async () => listing(wt)),
      inspectWorktreeRemoval: mock(async () => check()),
      removeWorktree: mock(async () => {}),
    },
    state: {
      appState: { workDir: '/repo', projectRoot: '/repo', isGitRepo: true },
      dockContainer: undefined,
      ui: { requestRender: mock() },
    },
    worktreeCreation: { run: mock(), cancel: mock() },
    session: { id: 'ses-1' },
    mountEditorReplacement: mock((panel: Component & Focusable, displaced?: () => void) => {
      mounted = panel;
      onDisplaced = displaced;
    }),
    restoreEditor: mock(() => {
      mounted = undefined;
    }),
    showStatus: mock(),
    showError: mock(),
    startSessionAt: mock(async () => true),
    track: mock(),
  };
  const controller = new WorktreePanelController(host as unknown as WorktreePanelHost);
  const panel = async (): Promise<Component & Focusable> => {
    await waitForAssertion(() => {
      expect(mounted).toBeDefined();
    });
    return mounted!;
  };
  return {
    host,
    controller,
    panel,
    displace: () => onDisplaced?.(),
  };
}

function removalCalls(host: ReturnType<typeof makeHost>['host']): Record<string, unknown>[] {
  return host.track.mock.calls
    .filter(([event]) => event === 'worktree_remove_finished')
    .map(([, props]) => props as Record<string, unknown>);
}

describe('WorktreePanelController telemetry', () => {
  it('reports kept_in_use when another session has the worktree open', async () => {
    const { host, controller, panel } = makeHost();
    host.harness.inspectWorktreeRemoval.mockResolvedValue(check({ openSessionIds: ['ses-2'] }));
    await controller.open();

    const firstRow = await panel();
    firstRow.handleInput?.(ARROW_DOWN);
    firstRow.handleInput?.(CTRL_X);
    await waitForAssertion(() =>{  expect(removalCalls(host)).toHaveLength(1); });

    expect(removalCalls(host)[0]).toMatchObject({
      trigger: 'cli_panel',
      outcome: 'kept_in_use',
      batch_count: 1,
      delete_branch: false,
      duration_ms: 0,
      worktree_origin: 'product',
      failure_reason: 'in_use',
    });
  });

  it('reports cancelled when the delete confirmation is displaced', async () => {
    const { host, controller, panel, displace } = makeHost();
    await controller.open();

    const list = await panel();
    list.handleInput?.(ARROW_DOWN);
    list.handleInput?.(CTRL_X);
    await waitForAssertion(async () => {
      expect(await panel()).not.toBe(list);
    });
    displace();
    await waitForAssertion(() =>{  expect(removalCalls(host)).toHaveLength(1); });

    expect(removalCalls(host)[0]).toMatchObject({
      trigger: 'cli_panel',
      outcome: 'cancelled',
      batch_count: 1,
      delete_branch: false,
      duration_ms: 0,
      worktree_origin: 'product',
    });
  });

  it('reports kept with bucketed unpushed commits and no branch or path names', async () => {
    const { host, controller, panel } = makeHost();
    await controller.open();

    const list = await panel();
    list.handleInput?.(ARROW_DOWN);
    list.handleInput?.(CTRL_X);
    await waitForAssertion(async () => {
      expect(await panel()).not.toBe(list);
    });
    const confirm = await panel();
    confirm.handleInput?.(ENTER);
    await waitForAssertion(() =>{  expect(removalCalls(host)).toHaveLength(1); });

    expect(removalCalls(host)[0]).toMatchObject({
      trigger: 'cli_panel',
      outcome: 'kept',
      batch_count: 1,
      delete_branch: false,
      duration_ms: 0,
      worktree_origin: 'product',
      has_uncommitted: true,
      unpushed_commits_bucket: '6-20',
    });
    const serialized = JSON.stringify(removalCalls(host));
    expect(serialized).not.toContain('feat-secret');
    expect(serialized).not.toContain('/home/me');
  });

  it('reports removed and failed background deletes for external worktrees', async () => {
    const external = worktree({ managed: false, path: '/tmp/manual-wt', branch: 'manual-secret' });
    const removedRun = makeHost(external);
    await removedRun.controller.open();
    const list = await removedRun.panel();
    list.handleInput?.(ARROW_DOWN);
    list.handleInput?.(CTRL_X);
    await waitForAssertion(async () => {
      expect(await removedRun.panel()).not.toBe(list);
    });
    const confirm = await removedRun.panel();
    for (const key of [ARROW_DOWN, ENTER]) confirm.handleInput?.(key);
    await waitForAssertion(() =>{  expect(removalCalls(removedRun.host)).toHaveLength(1); });
    await removedRun.controller.waitForPendingDeletes();

    expect(removalCalls(removedRun.host)[0]).toMatchObject({
      trigger: 'cli_panel',
      outcome: 'removed',
      batch_count: 1,
      worktree_origin: 'external',
      has_uncommitted: true,
      unpushed_commits_bucket: '6-20',
    });

    const failedRun = makeHost(external);
    failedRun.host.harness.removeWorktree.mockRejectedValueOnce(
      new KimiError(ErrorCodes.WORKTREE_IN_USE, 'worktree is busy at /tmp/manual-wt'),
    );
    await failedRun.controller.open();
    const failedList = await failedRun.panel();
    failedList.handleInput?.(ARROW_DOWN);
    failedList.handleInput?.(CTRL_X);
    await waitForAssertion(async () => {
      expect(await failedRun.panel()).not.toBe(failedList);
    });
    const failedConfirm = await failedRun.panel();
    for (const key of [ARROW_DOWN, ENTER]) failedConfirm.handleInput?.(key);
    await waitForAssertion(() =>{  expect(removalCalls(failedRun.host)).toHaveLength(1); });
    await failedRun.controller.waitForPendingDeletes();

    expect(removalCalls(failedRun.host)[0]).toMatchObject({
      trigger: 'cli_panel',
      outcome: 'failed',
      batch_count: 1,
      worktree_origin: 'external',
      failure_reason: 'in_use',
    });
    expect(JSON.stringify(removalCalls(failedRun.host))).not.toContain('manual-secret');
    expect(JSON.stringify(removalCalls(failedRun.host))).not.toContain('/tmp/manual-wt');
  });
});
