import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';

import { resetKimiClientDeps, setKimiClientDeps } from '../src/client/deps';
import { useSessionWorktreeSync } from '../src/composables/useSessionWorktreeSync';
import { sessionsStore } from '../src/stores/sessions';
import { workspacesStore } from '../src/stores/workspaces';
import { createFakeKimiWebApi } from '../src/testing/fakeKimiWebApi';
import { appSession, appWorkspace } from '../src/testing/worktreeFixtures';

const api = { getGitStatus: vi.fn(() => new Promise(() => undefined)) };

function showOnlyWorkspace(id: string | null): void {
  const store = workspacesStore();
  store.workspaces = id === null ? [] : [appWorkspace(id)];
  store.storedActiveWorkspaceId = id;
}

beforeEach(() => {
  setKimiClientDeps({ api: () => createFakeKimiWebApi(api as never), t: (key) => key });
});

afterEach(() => {
  sessionsStore().setSessions([]);
  showOnlyWorkspace(null);
  resetKimiClientDeps();
  vi.clearAllMocks();
});

describe('useSessionWorktreeSync', () => {
  it('reloads the directory views of a session whose working directory moved', async () => {
    showOnlyWorkspace('ws');
    sessionsStore().setSessions([appSession({ id: 's1', workspaceId: 'ws', cwd: '/repo' })]);
    const { observeSessionWorktrees } = useSessionWorktreeSync();
    const stop = observeSessionWorktrees();

    sessionsStore().updateSession('s1', (session) => ({
      ...session,
      cwd: '/repo/.worktrees/feature',
    }));
    await nextTick();
    stop();

    expect(api.getGitStatus).toHaveBeenCalledWith('s1', undefined, expect.anything());
  });
});
