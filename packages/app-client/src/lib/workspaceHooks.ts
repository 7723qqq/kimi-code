import { setGoalHooks, type GoalHooks } from '../stores/goal';
import { setModeHooks, type ModeHooks } from '../stores/mode';
import { setPermissionsHooks } from '../stores/permissions';
import { warningsStore } from '../stores/warnings';
import { notifySwarmModeEnabled } from './modeNotifications';

interface WorkspaceHookOptions {
  persistSessionProfile: ModeHooks['persistSessionProfile'];
  confirmGoalStart: GoalHooks['confirmGoalStart'];
  promptPipeline: Pick<
    GoalHooks,
    'createDraftSession' | 'sendPrompt' | 'steerPromptDirect' | 'submitPromptInternal' | 'flushQueueHead'
  >;
}

export function configureWorkspaceHooks(
  input: WorkspaceHookOptions | ModeHooks['persistSessionProfile'],
): () => void {
  const options: WorkspaceHookOptions =
    typeof input === 'function' ? ({ persistSessionProfile: input } as Partial<WorkspaceHookOptions> & Pick<WorkspaceHookOptions, 'persistSessionProfile'> as WorkspaceHookOptions) : input;
  const hasGoalHooks = 'confirmGoalStart' in options && 'promptPipeline' in options;
  setModeHooks({
    persistSessionProfile: options.persistSessionProfile,
    notifySwarmEnabled: notifySwarmModeEnabled,
  });
  setPermissionsHooks({ persistSessionProfile: options.persistSessionProfile });
  if (hasGoalHooks) {
    setGoalHooks({
      pushOperationFailure: warningsStore().pushOperationFailure,
      confirmGoalStart: options.confirmGoalStart,
      ...options.promptPipeline,
    });
  }
  return () => {
    setModeHooks(null);
    setPermissionsHooks(null);
    if (hasGoalHooks) setGoalHooks(null);
  };
}
