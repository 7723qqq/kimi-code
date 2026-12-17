import { ErrorCodes, isKimiError, type PermissionMode } from '@moonshot-ai/kimi-code-sdk/lite';

import { t } from '#/i18n';

import {
  GoalQueueEditDialogComponent,
  GoalQueueManagerComponent,
  type GoalQueueEditResult,
  type GoalQueueManagerAction,
} from '../components/dialogs/goal-queue-manager';
import {
  GoalStartPermissionPromptComponent,
  type GoalStartPermissionChoice,
} from '../components/dialogs/goal-start-permission-prompt';
import {
  GoalStatusMessageComponent,
  UpcomingGoalAddedMessageComponent,
} from '../components/messages/goal-panel';
import { getLlmNotSetMessage } from '../constant/kimi-tui';
import {
  appendGoalQueueItem,
  moveGoalQueueItem,
  readGoalQueue,
  removeGoalQueueItem,
  updateGoalQueueItem,
  type GoalQueueSnapshot,
} from '../goal-queue-store';
import { formatErrorMessage } from '../utils/event-payload';
import { permissionModeDescription, permissionModeDisplayName } from '../utils/permission-mode';
import { nextTranscriptId } from '../utils/transcript-id';
import type { SlashCommandHost } from './dispatch';
import { canRestoreSubmittedInput } from './resolve';

const MAX_GOAL_OBJECTIVE_LENGTH = 4000;

type GoalCommandHost = Pick<
  SlashCommandHost,
  | 'state'
  | 'session'
  | 'requireSession'
  | 'setAppState'
  | 'showError'
  | 'showNotice'
  | 'showStatus'
  | 'appendTranscriptEntry'
  | 'track'
  | 'mountEditorReplacement'
  | 'restoreEditor'
  | 'restoreInputText'
  | 'sendNormalUserInput'
>;

export interface GoalStartOptions {
  readonly beforeSend?: () => boolean | Promise<boolean>;
  readonly sendInput?: (objective: string) => void;
}

export type ParsedGoalCommand =
  | { readonly kind: 'status' }
  | { readonly kind: 'pause' }
  | { readonly kind: 'resume' }
  | { readonly kind: 'cancel' }
  | {
      readonly kind: 'create';
      readonly objective: string;
      readonly replace: boolean;
      readonly completionCriterion?: string;
    }
  | {
      readonly kind: 'next-add';
      readonly objective: string;
      readonly completionCriterion?: string;
    }
  | { readonly kind: 'next-manage' }
  | {
      readonly kind: 'error';
      readonly message: string;
      readonly severity?: 'error' | 'hint';
      /** Restore the typed `/goal ...` line into the editor so the input is not lost. */
      readonly restoreInput?: boolean;
    };

const CONTROL_SUBCOMMANDS = new Set(['pause', 'resume', 'cancel']);

/**
 * Parses the deterministic `/goal` command grammar. Reserved subcommands
 * (`pause`/`resume`/`cancel`/`status`/`replace`) are only honored as the first
 * token; use `/goal -- <objective>` to start a goal whose text begins with one
 * of those words. (`cancel` is the single discard action — it removes the
 * current goal.) Stop conditions are expressed in the objective in natural
 * language (e.g. "…or stop after 20 turns"); a trailing `--done <criterion>`
 * clause supplies the completion criterion explicitly. The independent judge
 * evaluates the criterion (or the objective when none was supplied) after
 * every goal turn and gates `complete`/`blocked` submissions.
 */
export function parseGoalCommand(rawArgs: string): ParsedGoalCommand {
  const split = splitCompletionCriterionClause(rawArgs.trim());
  if ('kind' in split) return split;
  const args = split.objectiveArgs;
  if (args.length === 0 || args === 'status') return { kind: 'status' };

  const tokens = args.split(/\s+/);
  const first = tokens[0];
  if (first === 'next') {
    return parseNextGoalCommand(tokens, split.completionCriterion);
  }
  if (first !== undefined && CONTROL_SUBCOMMANDS.has(first) && tokens.length === 1) {
    return { kind: first as 'pause' | 'resume' | 'cancel' };
  }

  let index = 0;
  let replace = false;
  if (tokens[index] === 'replace') {
    replace = true;
    index += 1;
  }
  // `--` ends subcommand parsing so an objective can begin with a reserved word
  // (e.g. `/goal -- pause the rollout`).
  if (tokens[index] === '--') {
    index += 1;
  }

  const objective = tokens.slice(index).join(' ').trim();
  if (objective.length === 0) {
    // A usage hint, not a failure — shown in the same calm style as the other
    // "nothing to act on" messages (no goal to pause/resume/cancel).
    return {
      kind: 'error',
      severity: 'hint',
      message: t('tui.statusMessages.provideObjective'),
    };
  }
  if (objective.length > MAX_GOAL_OBJECTIVE_LENGTH) {
    return {
      kind: 'error',
      restoreInput: true,
      message: t('tui.statusMessages.objectiveTooLong', { max: MAX_GOAL_OBJECTIVE_LENGTH }),
    };
  }
  return {
    kind: 'create',
    objective,
    replace,
    ...(split.completionCriterion !== undefined
      ? { completionCriterion: split.completionCriterion }
      : {}),
  };
}

const COMPLETION_CRITERION_CLAUSE = ' --done ';

function splitCompletionCriterionClause(
  args: string,
):
  | ParsedGoalCommand
  | { readonly objectiveArgs: string; readonly completionCriterion?: string } {
  const at = args.indexOf(COMPLETION_CRITERION_CLAUSE);
  if (at >= 0) {
    const completionCriterion = args.slice(at + COMPLETION_CRITERION_CLAUSE.length).trim();
    if (completionCriterion.length === 0) {
      return {
        kind: 'error',
        severity: 'hint',
        message: t('tui.statusMessages.completionCriterionEmpty'),
      };
    }
    if (completionCriterion.length > MAX_GOAL_OBJECTIVE_LENGTH) {
      return {
        kind: 'error',
        restoreInput: true,
        message: t('tui.statusMessages.completionCriterionTooLong', {
          max: MAX_GOAL_OBJECTIVE_LENGTH,
        }),
      };
    }
    return { objectiveArgs: args.slice(0, at).trim(), completionCriterion };
  }
  if (args.endsWith(' --done')) {
    return {
      kind: 'error',
      severity: 'hint',
      message: t('tui.statusMessages.completionCriterionEmpty'),
    };
  }
  return { objectiveArgs: args };
}

export async function handleGoalCommand(host: SlashCommandHost, args: string): Promise<void> {
  const parsed = parseGoalCommand(args);
  switch (parsed.kind) {
    case 'error':
      if (parsed.severity === 'hint') host.showStatus(parsed.message);
      else {
        host.showError(parsed.message);
        // Give rejected input back so a long hand-typed objective is not
        // lost — unless the user already moved on (a newer draft or an
        // opened panel), which is possible after the async lazy-session
        // creation on the v2 engine.
        if (parsed.restoreInput === true && canRestoreSubmittedInput(host))
          host.restoreInputText(`/goal ${args}`);
      }
      return;
    case 'status':
      await showGoalStatus(host);
      return;
    case 'pause':
      await pauseGoal(host);
      return;
    case 'resume':
      await resumeGoal(host);
      return;
    case 'cancel':
      await cancelGoal(host);
      return;
    case 'next-add':
      await queueNextGoal(host, parsed);
      return;
    case 'next-manage':
      await showGoalQueueManager(host);
      return;
    case 'create':
      await createGoal(host, parsed, args);
      return;
  }
}

function parseNextGoalCommand(
  tokens: readonly string[],
  completionCriterion?: string,
): ParsedGoalCommand {
  if (tokens.length === 2 && tokens[1] === 'manage') return { kind: 'next-manage' };
  let index = 1;
  if (tokens[index] === '--') index += 1;
  const objective = tokens.slice(index).join(' ').trim();
  if (objective.length === 0) {
    return {
      kind: 'error',
      severity: 'hint',
      message: t('tui.statusMessages.provideNextObjective'),
    };
  }
  if (objective.length > MAX_GOAL_OBJECTIVE_LENGTH) {
    return {
      kind: 'error',
      restoreInput: true,
      message: t('tui.statusMessages.objectiveTooLong', { max: MAX_GOAL_OBJECTIVE_LENGTH }),
    };
  }
  return {
    kind: 'next-add',
    objective,
    ...(completionCriterion !== undefined ? { completionCriterion } : {}),
  };
}

async function queueNextGoal(
  host: SlashCommandHost,
  parsed: Extract<ParsedGoalCommand, { kind: 'next-add' }>,
): Promise<void> {
  const session = host.requireSession();
  let hasCurrentGoal: boolean;
  try {
    const { goal } = await session.getGoal();
    hasCurrentGoal = goal !== null;
  } catch (error) {
    host.showError(
      t('tui.statusMessages.failedToInspectGoal', { error: formatErrorMessage(error) }),
    );
    return;
  }

  if (!hasCurrentGoal && !isBusy(host)) {
    host.showStatus(t('tui.statusMessages.startingNow'));
    await createGoal(
      host,
      {
        kind: 'create',
        objective: parsed.objective,
        replace: false,
        ...(parsed.completionCriterion !== undefined
          ? { completionCriterion: parsed.completionCriterion }
          : {}),
      },
      `next ${parsed.objective}`,
    );
    return;
  }

  try {
    await appendGoalQueueItem(session, {
      objective: parsed.objective,
      ...(parsed.completionCriterion !== undefined
        ? { completionCriterion: parsed.completionCriterion }
        : {}),
    });
  } catch (error) {
    host.showError(formatErrorMessage(error));
    return;
  }
  host.track('goal_queue_append');
  if (!hasCurrentGoal) host.requestQueuedGoalPromotion?.();
  host.appendTranscriptEntry(
    {
      id: nextTranscriptId(),
      kind: 'status',
      turnId: undefined,
      renderMode: 'plain',
      content: '',
    },
    new UpcomingGoalAddedMessageComponent(),
  );
}

async function showGoalQueueManager(
  host: SlashCommandHost,
  selectedGoalId?: string,
): Promise<void> {
  let snapshot: GoalQueueSnapshot;
  try {
    snapshot = await readGoalQueue(host.requireSession());
  } catch (error) {
    host.showError(
      t('tui.statusMessages.failedToLoadUpcomingGoals', { error: formatErrorMessage(error) }),
    );
    return;
  }

  host.track('goal_queue_manage');
  host.mountEditorReplacement(
    new GoalQueueManagerComponent({
      goals: snapshot.goals,
      selectedGoalId,
      onAction: async (action) => {
        try {
          return await handleGoalQueueManagerAction(host, action);
        } catch (error) {
          host.showError(
            t('tui.statusMessages.failedToUpdateUpcomingGoals', {
              error: formatErrorMessage(error),
            }),
          );
          return undefined;
        }
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

async function handleGoalQueueManagerAction(
  host: SlashCommandHost,
  action: GoalQueueManagerAction,
): Promise<GoalQueueSnapshot | void> {
  const session = host.requireSession();
  switch (action.kind) {
    case 'move': {
      const snapshot = await moveGoalQueueItem(session, {
        goalId: action.goalId,
        direction: action.direction,
      });
      host.track('goal_queue_move', { direction: action.direction });
      return snapshot;
    }
    case 'delete': {
      const snapshot = await removeGoalQueueItem(session, { goalId: action.goalId });
      host.track('goal_queue_remove');
      return snapshot;
    }
    case 'edit':
      await showGoalQueueEditDialog(host, action.goalId);
      return;
  }
}

async function showGoalQueueEditDialog(host: SlashCommandHost, goalId: string): Promise<void> {
  let snapshot: GoalQueueSnapshot;
  try {
    snapshot = await readGoalQueue(host.requireSession());
  } catch (error) {
    host.showError(
      t('tui.statusMessages.failedToLoadUpcomingGoals', { error: formatErrorMessage(error) }),
    );
    return;
  }

  const goal = snapshot.goals.find((item) => item.id === goalId);
  if (goal === undefined) {
    host.showStatus(t('tui.statusMessages.queuedGoalNoLongerExists'));
    await showGoalQueueManager(host);
    return;
  }

  host.mountEditorReplacement(
    new GoalQueueEditDialogComponent({
      goal,
      onDone: (result) => {
        void handleGoalQueueEditResult(host, result).catch((error: unknown) => {
          host.showError(
            t('tui.statusMessages.failedToUpdateUpcomingGoal', {
              error: formatErrorMessage(error),
            }),
          );
        });
      },
    }),
  );
}

async function handleGoalQueueEditResult(
  host: SlashCommandHost,
  result: GoalQueueEditResult,
): Promise<void> {
  if (result.kind === 'cancel') {
    await showGoalQueueManager(host, result.goalId);
    return;
  }

  await updateGoalQueueItem(host.requireSession(), {
    goalId: result.goalId,
    objective: result.objective,
    ...(result.completionCriterion !== undefined
      ? { completionCriterion: result.completionCriterion }
      : {}),
  });
  host.track('goal_queue_update');
  await showGoalQueueManager(host, result.goalId);
}

export async function createGoal(
  host: GoalCommandHost,
  parsed: Extract<ParsedGoalCommand, { kind: 'create' }>,
  rawArgs?: string,
  options: GoalStartOptions = {},
): Promise<boolean> {
  // A goal must be able to start a model turn; refuse to create one otherwise.
  if (host.state.appState.model.trim().length === 0 || host.session === undefined) {
    host.showError(getLlmNotSetMessage());
    return false;
  }

  if (
    host.state.appState.permissionMode === 'manual' ||
    host.state.appState.permissionMode === 'yolo'
  ) {
    showGoalStartPermissionPrompt(host, parsed, rawArgs ?? parsed.objective, options);
    return false;
  }

  return startGoal(host, parsed, options);
}

function showGoalStartPermissionPrompt(
  host: GoalCommandHost,
  parsed: Extract<ParsedGoalCommand, { kind: 'create' }>,
  rawArgs: string,
  options: GoalStartOptions,
): void {
  const commandText = `/goal ${rawArgs.trim()}`;
  const cancelStart = (): void => {
    host.restoreInputText(commandText);
    host.showStatus(t('tui.statusMessages.goalNotStarted'));
  };
  host.mountEditorReplacement(
    new GoalStartPermissionPromptComponent({
      mode: host.state.appState.permissionMode === 'yolo' ? 'yolo' : 'manual',
      onSelect: (choice) => {
        if (choice === 'cancel') {
          cancelStart();
          return;
        }
        host.restoreEditor();
        void startGoalWithPermission(host, parsed, choice, options);
      },
      onCancel: cancelStart,
    }),
  );
}

async function startGoalWithPermission(
  host: GoalCommandHost,
  parsed: Extract<ParsedGoalCommand, { kind: 'create' }>,
  choice: GoalStartPermissionChoice,
  options: GoalStartOptions,
): Promise<void> {
  const previousMode = host.state.appState.permissionMode;
  const switched = choice !== previousMode && (choice === 'auto' || choice === 'yolo');
  if (switched) {
    if (!(await setPermissionForGoal(host, choice))) return;
  }
  const started = await startGoal(host, parsed, options);
  // The permission switch only exists to run this goal. If creation fails
  // (e.g. a goal already exists and `replace` was not given), restore the
  // previous mode so the session is not left more permissive than before.
  if (!started && switched) {
    await setPermissionForGoal(host, previousMode);
    return;
  }
  // Only announce the switch once the goal really started: a failed creation
  // would leave a stale permissive-mode notice in the transcript even though
  // the rollback above restored the previous mode.
  if (switched) {
    host.showNotice(
      t('tui.statusMessages.permissionModeChanged', {
        mode: permissionModeDisplayName(choice),
      }),
    );
    host.showStatus(permissionModeDescription(choice), 'warning');
  }
}

async function setPermissionForGoal(host: GoalCommandHost, mode: PermissionMode): Promise<boolean> {
  try {
    await host.requireSession().setPermission(mode);
  } catch (error) {
    host.showError(
      t('tui.statusMessages.failedToSetPermission', { error: formatErrorMessage(error) }),
    );
    return false;
  }
  host.setAppState({ permissionMode: mode });
  return true;
}

async function startGoal(
  host: GoalCommandHost,
  parsed: Extract<ParsedGoalCommand, { kind: 'create' }>,
  options: GoalStartOptions,
): Promise<boolean> {
  try {
    await host.requireSession().createGoal({
      objective: parsed.objective,
      replace: parsed.replace,
      ...(parsed.completionCriterion !== undefined
        ? { completionCriterion: parsed.completionCriterion }
        : {}),
    });
  } catch (error) {
    if (
      isKimiError(error) &&
      (error as { readonly code: string }).code === ErrorCodes.GOAL_ALREADY_EXISTS
    ) {
      host.showError(t('tui.statusMessages.goalAlreadyActive'));
      return false;
    }
    host.showError(formatErrorMessage(error));
    return false;
  }
  if (options.beforeSend !== undefined && !(await options.beforeSend())) {
    return false;
  }
  host.appendTranscriptEntry({
    id: nextTranscriptId(),
    kind: 'goal',
    turnId: undefined,
    renderMode: 'plain',
    content: '',
    goalData: { kind: 'created' },
  });
  if (options.sendInput !== undefined) {
    options.sendInput(parsed.objective);
  } else {
    host.sendNormalUserInput(parsed.objective);
  }
  return true;
}

async function pauseGoal(host: SlashCommandHost): Promise<void> {
  const session = host.requireSession();
  try {
    await session.pauseGoal();
    if (isStreaming(host)) await session.cancel();
  } catch (error) {
    if (
      isKimiError(error) &&
      (error as { readonly code: string }).code === ErrorCodes.GOAL_NOT_FOUND
    ) {
      host.showStatus(t('tui.statusMessages.noGoalToPause'));
      return;
    }
    host.showError(formatErrorMessage(error));
    return;
  }
  host.track('goal_pause');
  host.showStatus(t('tui.statusMessages.goalPaused'));
}

async function resumeGoal(host: SlashCommandHost): Promise<void> {
  if (host.state.appState.model.trim().length === 0 || host.session === undefined) {
    host.showError(getLlmNotSetMessage());
    return;
  }

  try {
    await host.requireSession().resumeGoal();
  } catch (error) {
    if (
      isKimiError(error) &&
      (error as { readonly code: string }).code === ErrorCodes.GOAL_NOT_FOUND
    ) {
      host.showStatus(t('tui.statusMessages.noGoalToResume'));
      return;
    }
    host.showError(formatErrorMessage(error));
    return;
  }
  host.track('goal_resume');
  host.sendNormalUserInput(t('tui.statusMessages.resumeGoalInput'));
}

async function cancelGoal(host: SlashCommandHost): Promise<void> {
  const session = host.requireSession();
  try {
    await session.cancelGoal();
    if (isStreaming(host)) await session.cancel();
  } catch (error) {
    if (
      isKimiError(error) &&
      (error as { readonly code: string }).code === ErrorCodes.GOAL_NOT_FOUND
    ) {
      host.showStatus(t('tui.statusMessages.noGoalToCancel'));
      return;
    }
    host.showError(formatErrorMessage(error));
    return;
  }
  host.track('goal_cancel');
  host.showNotice(t('tui.statusMessages.goalCancelled'));
}

async function showGoalStatus(host: SlashCommandHost): Promise<void> {
  const { goal } = await host.requireSession().getGoal();
  host.track('goal_status', { status: goal?.status ?? 'none' });
  if (goal === null) {
    host.showStatus(t('tui.statusMessages.noGoalSet'));
    return;
  }
  host.appendTranscriptEntry(
    {
      id: nextTranscriptId(),
      kind: 'status',
      turnId: undefined,
      renderMode: 'plain',
      content: '',
    },
    new GoalStatusMessageComponent(goal),
  );
}

function isStreaming(host: SlashCommandHost): boolean {
  return host.state.appState.streamingPhase !== 'idle';
}

function isBusy(host: SlashCommandHost): boolean {
  return isStreaming(host) || host.state.appState.isCompacting;
}

/**
 * Live pre-send check for the main editor: when the typed text is a `/goal`
 * create/next command whose objective already exceeds the length limit,
 * returns a warning to show while typing — before anything is submitted or
 * sent to the server. Returns undefined for non-goal input and for control
 * forms (`status`/`pause`/`resume`/`cancel`/`next manage`).
 */
export function goalObjectiveLengthWarning(text: string): string | undefined {
  // Submitted text is trimmed before dispatch, so match leading whitespace.
  const trimmed = text.trimStart();
  if (!trimmed.startsWith('/goal')) return undefined;
  const args = trimmed.slice('/goal'.length);
  // parseSlashInput splits the command name at a literal space only, so a
  // newline/tab boundary (`/goal⏎…`, `/goalfoo`) is not the goal command.
  if (args.length > 0 && args.charAt(0) !== ' ') return undefined;
  const objective = extractGoalObjective(args);
  if (objective === undefined || objective.length <= MAX_GOAL_OBJECTIVE_LENGTH) return undefined;
  return t('tui.statusMessages.objectiveTooLongLive', {
    length: objective.length,
    max: MAX_GOAL_OBJECTIVE_LENGTH,
  });
}

/**
 * Mirrors the parse grammar above: strips `next` / `replace` / `--` and
 * returns the objective text, or undefined when the args form a control
 * command that carries no objective.
 */
function extractGoalObjective(rawArgs: string): string | undefined {
  const trimmed = rawArgs.trim();
  const doneAt = trimmed.indexOf(COMPLETION_CRITERION_CLAUSE);
  const args = (
    doneAt >= 0
      ? trimmed.slice(0, doneAt)
      : trimmed.endsWith(' --done')
        ? trimmed.slice(0, -' --done'.length)
        : trimmed
  ).trim();
  if (args.length === 0 || args === 'status') return undefined;
  const tokens = args.split(/\s+/);
  const first = tokens[0];
  let index = 0;
  if (first === 'next') {
    if (tokens.length === 2 && tokens[1] === 'manage') return undefined;
    index = 1;
  } else {
    if (first !== undefined && CONTROL_SUBCOMMANDS.has(first) && tokens.length === 1) {
      return undefined;
    }
    if (tokens[index] === 'replace') index += 1;
  }
  if (tokens[index] === '--') index += 1;
  return tokens.slice(index).join(' ').trim();
}
