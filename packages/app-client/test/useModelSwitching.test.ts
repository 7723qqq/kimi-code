import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { resetKimiClientDeps, setKimiClientDeps } from '../src/client/deps';
import { useModelSwitching } from '../src/composables/useModelSwitching';
import { configStore } from '../src/stores/config';
import { modeStore } from '../src/stores/mode';
import { modelsStore } from '../src/stores/models';
import { sessionsStore } from '../src/stores/sessions';
import { workspacesStore } from '../src/stores/workspaces';
import { createFakeKimiWebApi } from '../src/testing/fakeKimiWebApi';
import { appSession, appWorkspace } from '../src/testing/worktreeFixtures';

function showOnlyWorkspace(id: string | null): void {
  const store = workspacesStore();
  store.workspaces = id === null ? [] : [appWorkspace(id)];
  store.storedActiveWorkspaceId = id;
}

beforeEach(() => {
  setKimiClientDeps({ api: () => createFakeKimiWebApi({}), t: (key) => key });
});

afterEach(() => {
  vi.restoreAllMocks();
  modeStore().thinking = undefined;
  modeStore().draftThinkingExplicit = false;
  modelsStore().models = [];
  sessionsStore().setSessions([]);
  sessionsStore().setActiveSessionId(undefined);
  showOnlyWorkspace(null);
  resetKimiClientDeps();
});

describe('useModelSwitching', () => {
  it('applies a thinking level right away when the model is not a managed one', async () => {
    modelsStore().models = [{ id: 'own', provider: 'openai', model: 'own', maxContextSize: 1 }];
    const { setThinking } = useModelSwitching();

    await expect(setThinking('on')).resolves.toBe(true);

    expect(modeStore().thinking).toBe('on');
    expect(useModelSwitching()).toBe(useModelSwitching());
  });

  it('never writes the default model for a session that runs on a remote host', async () => {
    showOnlyWorkspace('ws');
    sessionsStore().setSessions([appSession({ id: 'remote', workspaceId: 'ws', hostId: 'host' })]);
    sessionsStore().setActiveSessionId('remote');
    const updateConfig = vi.spyOn(configStore(), 'updateConfig');
    const { saveModelSelection } = useModelSwitching();

    await expect(saveModelSelection('own')).resolves.toBe(false);

    expect(updateConfig).not.toHaveBeenCalled();
  });
});
