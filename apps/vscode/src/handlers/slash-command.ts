import type { Stats } from 'node:fs';
import { mkdir, readFile, stat, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname, isAbsolute, join, resolve } from 'node:path';

import * as vscode from 'vscode';

import { t } from '../i18n';
import { appendGoalQueueItem, readGoalQueue } from '../runtime/goal-queue';
import type { SessionRuntime } from '../runtime/session-runtime';
import { NotificationAction } from '../utils/notification-actions';
import {
  buildExportMarkdown,
  isImportableTextFile,
  isSensitiveFile,
  stringifyContextHistory,
} from '../utils/session-context';
import type { HandlerContext } from './types';

const HOST_COMMANDS = new Set([
  'init',
  'compact',
  'clear',
  'reset',
  'yolo',
  'auto',
  'afk',
  'plan',
  'add-dir',
  'export',
  'import',
  'goal',
]);
const MAX_IMPORT_BYTES = 10 * 1024 * 1024;

export interface HostSlashCommand {
  readonly name: string;
  readonly args: string;
  readonly raw: string;
}

export function parseHostSlashCommand(
  content: string | readonly unknown[],
): HostSlashCommand | undefined {
  if (typeof content !== 'string') return undefined;
  const raw = content.trim();
  const match = /^\/([^\s]+)(?:\s+(.*))?\s*$/s.exec(raw);
  if (match === null) return undefined;
  const name = match[1]!.toLowerCase();
  if (!HOST_COMMANDS.has(name) && !name.startsWith('skill:')) return undefined;
  const args = match[2]?.trim() ?? '';
  if (
    name === 'goal' &&
    parseGoalCreateCommand(args) === undefined &&
    parseGoalControlCommand(args) === undefined &&
    parseGoalNextCommand(args) === undefined &&
    !parseGoalNextManageCommand(args)
  ) {
    return undefined;
  }
  return { name, args, raw };
}

export interface GoalCreateCommand {
  readonly objective: string;
  readonly replace: boolean;
  readonly completionCriterion?: string;
}

const GOAL_CONTROL_ARGS = new Set(['pause', 'resume', 'cancel', 'status']);

function splitGoalDoneClause(args: string): {
  readonly objectiveArg: string;
  readonly completionCriterion?: string;
} {
  const doneAt = args.indexOf(' --done ');
  if (doneAt < 0) return { objectiveArg: args.trim() };
  const completionCriterion = args.slice(doneAt + ' --done '.length).trim() || undefined;
  return {
    objectiveArg: args.slice(0, doneAt).trim(),
    ...(completionCriterion !== undefined ? { completionCriterion } : {}),
  };
}

export type GoalControlCommand = 'pause' | 'resume' | 'cancel' | 'status';

export function parseGoalControlCommand(args: string): GoalControlCommand | undefined {
  if (args.includes(' --done ')) return undefined;
  const lower = args.trim().toLowerCase();
  return ['pause', 'resume', 'cancel', 'status'].includes(lower)
    ? (lower as GoalControlCommand)
    : undefined;
}

export interface GoalNextCommand {
  readonly objective: string;
  readonly completionCriterion?: string;
}

export function parseGoalNextManageCommand(args: string): boolean {
  const { objectiveArg } = splitGoalDoneClause(args);
  const tokens = objectiveArg === '' ? [] : objectiveArg.split(/\s+/);
  return tokens.length === 2 && tokens[0] === 'next' && tokens[1] === 'manage';
}

export function parseGoalNextCommand(args: string): GoalNextCommand | undefined {
  const { objectiveArg, completionCriterion } = splitGoalDoneClause(args);
  const tokens = objectiveArg === '' ? [] : objectiveArg.split(/\s+/);
  if (tokens[0] !== 'next') return undefined;
  if (tokens.length === 2 && tokens[1] === 'manage') return undefined;
  let index = 1;
  if (tokens[index] === '--') index += 1;
  const objective = tokens.slice(index).join(' ').trim();
  if (objective.length === 0) return undefined;
  return {
    objective,
    ...(completionCriterion !== undefined ? { completionCriterion } : {}),
  };
}

export function parseGoalCreateCommand(args: string): GoalCreateCommand | undefined {
  const { objectiveArg, completionCriterion } = splitGoalDoneClause(args);
  if (GOAL_CONTROL_ARGS.has(objectiveArg.toLowerCase())) return undefined;
  const tokens = objectiveArg === '' ? [] : objectiveArg.split(/\s+/);
  if (tokens[0] === 'next') return undefined;
  const replace = tokens[0] === 'replace';
  const objective = tokens.slice(replace ? 1 : 0).join(' ').trim();
  if (objective.length === 0) return undefined;
  return {
    objective,
    replace,
    ...(completionCriterion !== undefined ? { completionCriterion } : {}),
  };
}

export async function runHostSlashCommand(
  runtime: SessionRuntime,
  command: HostSlashCommand,
  ctx: HandlerContext,
): Promise<boolean> {
  if (command.name.startsWith('skill:')) {
    const skillName = command.name.slice('skill:'.length);
    const skills = await runtime.session.listSkills();
    const candidates = skills.filter(
      (skill) =>
        skill.name.toLowerCase() === skillName.toLowerCase() &&
        skill.scopes === undefined &&
        (skill.type === undefined ||
          skill.type === 'prompt' ||
          skill.type === 'inline' ||
          skill.type === 'flow'),
    );
    const skill = candidates.find((candidate) => candidate.name === skillName) ?? candidates[0];
    const result = await runtime.runTurnAction(command.raw, async () => {
      await runtime.session.activateSkill(skillName, command.args || undefined, { path: skill?.path });
    });
    return result.status === 'finished';
  }

  if (command.name === 'goal') {
    if (parseGoalNextManageCommand(command.args)) {
      return runGoalNextManage(runtime, command.raw);
    }
    const control = parseGoalControlCommand(command.args);
    if (control !== undefined) {
      await runGoalControl(runtime, control);
      return true;
    }
    const next = parseGoalNextCommand(command.args);
    if (next !== undefined) {
      return runGoalNext(runtime, command.raw, next);
    }
    const parsed = parseGoalCreateCommand(command.args);
    if (parsed === undefined) {
      throw new Error(t('slashCommands.goalUsage'));
    }
    const result = await runtime.runTurnAction(command.raw, async () => {
      await runtime.session.createGoal({
        objective: parsed.objective,
        replace: parsed.replace,
        ...(parsed.completionCriterion !== undefined
          ? { completionCriterion: parsed.completionCriterion }
          : {}),
      });
      await runtime.session.prompt(parsed.objective);
    });
    return result.status === 'finished';
  }

  const actionId = runtime.beginHostAction(command.raw, command.name === 'import');
  const emit = (text: string): void => runtime.emitHostText(text, actionId);
  try {
    if (command.name === 'import') {
      const result = await importContext(runtime, command.args, ctx);
      emit(result.message);
      if (result.sensitive) {
        void vscode.window.showWarningMessage(t('slashCommands.importSensitiveWarning'));
      }
    } else {
      switch (command.name) {
        case 'init':
          await runtime.session.init();
          emit(t('slashCommands.agentsGenerated'));
          break;
        case 'compact':
          await runtime.compactHostAction(actionId, command.args || undefined);
          emit(t('slashCommands.contextCompacted'));
          break;
        case 'clear':
        case 'reset':
          await runtime.session.clearContext();
          emit(t('slashCommands.contextCleared'));
          break;
        case 'yolo':
          await toggleLegacyPermission(runtime, 'yolo', emit);
          break;
        case 'auto':
        case 'afk':
          await toggleLegacyPermission(runtime, 'afk', emit);
          break;
        case 'plan':
          await runPlanCommand(runtime, command.args, emit);
          break;
        case 'add-dir':
          await runAddDirCommand(runtime, command.args, emit);
          break;
        case 'export':
          await exportContext(runtime, command.args, emit);
          break;
      }
    }

    if (runtime.wasHostActionCancelled(actionId)) return false;
    runtime.completeHostAction('finished', actionId);
    return true;
  } catch (error) {
    if (runtime.wasHostActionCancelled(actionId)) return false;
    runtime.failHostAction(actionId);
    throw error;
  } finally {
    runtime.releaseHostAction(actionId);
  }
}

function notifyGoal(text: string): void {
  try {
    void vscode.window.showInformationMessage(text);
  } catch {
    return;
  }
}

async function runGoalControl(
  runtime: SessionRuntime,
  control: GoalControlCommand,
): Promise<void> {
  switch (control) {
    case 'pause':
      await runtime.session.pauseGoal();
      notifyGoal(t('slashCommands.goalPaused'));
      return;
    case 'resume':
      await runtime.session.resumeGoal();
      notifyGoal(t('slashCommands.goalResumed'));
      return;
    case 'cancel':
      await runtime.session.cancelGoal();
      notifyGoal(t('slashCommands.goalCancelled'));
      return;
    case 'status': {
      const { goal } = await runtime.session.getGoal();
      const text =
        goal === null
          ? t('slashCommands.goalNone')
          : [
              t('slashCommands.goalStatus', { status: goal.status, objective: goal.objective }),
              ...(goal.completionCriterion !== undefined
                ? [t('slashCommands.goalStatusCriterion', { criterion: goal.completionCriterion })]
                : []),
              t('slashCommands.goalStatusTurns', { turns: goal.turnsUsed }),
            ].join('\n');
      notifyGoal(text);
      return;
    }
  }
}

async function runGoalNextManage(runtime: SessionRuntime, raw: string): Promise<boolean> {
  const actionId = runtime.beginHostAction(raw);
  try {
    const sessionDir = runtime.session.summary?.sessionDir;
    if (sessionDir === undefined || sessionDir.length === 0) {
      throw new Error(t('slashCommands.goalQueueUnavailable'));
    }
    const queue = await readGoalQueue(sessionDir);
    const text =
      queue.length === 0
        ? t('slashCommands.goalQueueEmpty')
        : [
            t('slashCommands.goalQueueHeader'),
            ...queue.map(
              (goal, index) =>
                `${index + 1}. ${goal.objective}${goal.completionCriterion !== undefined ? ` — ${goal.completionCriterion}` : ''}`,
            ),
          ].join('\n');
    runtime.emitHostText(text, actionId);
    if (runtime.wasHostActionCancelled(actionId)) return false;
    runtime.completeHostAction('finished', actionId);
    return true;
  } catch (error) {
    if (runtime.wasHostActionCancelled(actionId)) return false;
    runtime.failHostAction(actionId);
    throw error;
  } finally {
    runtime.releaseHostAction(actionId);
  }
}

async function runGoalNext(
  runtime: SessionRuntime,
  raw: string,
  next: GoalNextCommand,
): Promise<boolean> {
  const sessionDir = runtime.session.summary?.sessionDir;
  if (sessionDir === undefined || sessionDir.length === 0) {
    throw new Error(t('slashCommands.goalQueueUnavailable'));
  }
  const current = await runtime.session.getGoal();
  if (current.goal === null && !runtime.isBusy) {
    const result = await runtime.runTurnAction(raw, async () => {
      await runtime.session.createGoal({
        objective: next.objective,
        ...(next.completionCriterion !== undefined
          ? { completionCriterion: next.completionCriterion }
          : {}),
      });
      await runtime.session.prompt(next.objective);
    });
    return result.status === 'finished';
  }
  await appendGoalQueueItem(sessionDir, next);
  notifyGoal(t('slashCommands.goalQueued', { objective: next.objective }));
  return true;
}

async function toggleLegacyPermission(
  runtime: SessionRuntime,
  kind: 'yolo' | 'afk',
  emit: (text: string) => void,
): Promise<void> {
  const flags = await runtime.toggleLegacyApproval(kind);

  if (kind === 'yolo') {
    emit(
      t(
        flags.yolo
          ? 'slashCommands.yoloEnabled'
          : flags.afk
            ? 'slashCommands.yoloDisabledAutoOn'
            : 'slashCommands.yoloDisabled',
      ),
    );
    return;
  }
  emit(
    t(
      flags.afk
        ? 'slashCommands.autoEnabled'
        : flags.yolo
          ? 'slashCommands.autoDisabledYoloOn'
          : 'slashCommands.autoDisabled',
    ),
  );
}

async function runPlanCommand(
  runtime: SessionRuntime,
  args: string,
  emit: (text: string) => void,
): Promise<void> {
  const subcommand = args.trim().toLowerCase();
  if (subcommand === 'view') {
    const plan = await runtime.session.getPlan();
    emit(plan?.content.trim() || t('slashCommands.planNotFound'));
    return;
  }
  if (subcommand === 'clear') {
    await runtime.session.clearPlan();
    emit(t('slashCommands.planCleared'));
    return;
  }
  const status = await runtime.session.getStatus();
  const enabled = subcommand === 'on' ? true : subcommand === 'off' ? false : !status.planMode;
  if (subcommand && subcommand !== 'on' && subcommand !== 'off') {
    throw new Error(t('slashCommands.planUnknownSubcommand', { subcommand }));
  }
  if (status.planMode !== enabled) await runtime.session.setPlanMode(enabled);
  if (!enabled) {
    emit(t('slashCommands.planModeOff'));
    return;
  }
  const plan = await runtime.session.getPlan().catch(() => null);
  emit(
    plan?.path
      ? t('slashCommands.planModeOnWithFile', { path: plan.path })
      : t('slashCommands.planModeOn'),
  );
}

async function runAddDirCommand(
  runtime: SessionRuntime,
  args: string,
  emit: (text: string) => void,
): Promise<void> {
  const input = stripMatchingQuotes(args.trim());
  if (!input || input.toLowerCase() === 'list') {
    const dirs = runtime.session.summary?.additionalDirs ?? [];
    emit(
      dirs.length === 0
        ? t('slashCommands.addDirNone')
        : [t('slashCommands.addDirHeader'), ...dirs.map((path) => `  - ${path}`)].join('\n'),
    );
    return;
  }
  const result = await runtime.session.addAdditionalDir(input, { persist: false });
  emit(
    t('slashCommands.addDirAdded', { path: result.additionalDirs.at(-1) ?? input }),
  );
}

async function exportContext(
  runtime: SessionRuntime,
  args: string,
  emit: (text: string) => void,
): Promise<void> {
  const context = await runtime.session.getContext();
  if (context.history.length === 0) {
    emit(t('slashCommands.exportNoMessages'));
    return;
  }
  const now = new Date();
  const defaultName = defaultExportName(runtime.id, now);
  const outputPath = await resolveExportPath(args, runtime.session.workDir, defaultName);
  const markdown = buildExportMarkdown({
    sessionId: runtime.id,
    workDir: runtime.session.workDir,
    history: context.history,
    tokenCount: context.tokenCount,
    now,
  });
  await mkdir(dirname(outputPath), { recursive: true });
  await writeFile(outputPath, markdown, 'utf8');
  emit(
    t('slashCommands.exportDone', { count: context.history.length, path: outputPath }),
  );
  void vscode.window
    .showInformationMessage(t('slashCommands.sessionExported'), NotificationAction.OPEN_FILE)
    .then((action) => {
      if (action !== NotificationAction.OPEN_FILE) return;
      void vscode.window.showTextDocument(vscode.Uri.file(outputPath));
    });
}

async function importContext(
  runtime: SessionRuntime,
  args: string,
  ctx: HandlerContext,
): Promise<{ message: string; sensitive: boolean }> {
  const target = stripMatchingQuotes(args.trim());
  if (!target) throw new Error(t('slashCommands.importUsage'));

  const candidate = resolveUserPath(target, runtime.session.workDir);
  const file = await fileInfo(candidate);
  if (file?.isDirectory()) throw new Error(t('slashCommands.importIsDirectory'));
  if (file?.isFile()) {
    if (!isImportableTextFile(candidate)) {
      throw new Error(
        t('slashCommands.importUnsupportedType', {
          extension: candidate.slice(candidate.lastIndexOf('.')),
        }),
      );
    }
    if (file.size > MAX_IMPORT_BYTES) {
      throw new Error(
        t('slashCommands.importTooLarge', {
          sizeMb: (file.size / 1024 / 1024).toFixed(1),
        }),
      );
    }
    const bytes = await readFile(candidate);
    let content: string;
    try {
      content = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    } catch {
      throw new Error(
        t('slashCommands.importNotUtf8', { name: basename(candidate) }),
      );
    }
    if (!content.trim()) throw new Error(t('slashCommands.importEmptyFile'));
    const source = t('slashCommands.importSourceFile', { name: basename(candidate) });
    await runtime.session.importContext(content, source);
    return {
      message: t('slashCommands.importDone', { source, count: content.length }),
      sensitive: isSensitiveFile(basename(candidate)),
    };
  }

  if (target === runtime.id) throw new Error(t('slashCommands.importSelf'));
  const summary = (
    await ctx.harness.listSessions({
      workDir: runtime.session.workDir,
      sessionId: target,
    })
  ).find((session) => session.id === target);
  if (summary === undefined) throw new Error(t('slashCommands.importNotFound', { target }));

  const activeSource = ctx.runtime.getSession(target)?.session;
  const sourceSession = activeSource ?? (await ctx.harness.resumeSession({ id: target }));
  try {
    const sourceContext = await sourceSession.getContext();
    if (sourceContext.history.length === 0) {
      throw new Error(t('slashCommands.importSourceEmpty'));
    }
    const content = stringifyContextHistory(sourceContext.history);
    if (Buffer.byteLength(content, 'utf8') > MAX_IMPORT_BYTES) {
      throw new Error(t('slashCommands.importSessionTooLarge'));
    }
    const source = t('slashCommands.importSourceSession', { id: target });
    await runtime.session.importContext(content, source);
    return {
      message: t('slashCommands.importDone', { source, count: content.length }),
      sensitive: false,
    };
  } finally {
    if (activeSource === undefined) await sourceSession.close();
  }
}

async function resolveExportPath(
  args: string,
  workDir: string,
  defaultName: string,
): Promise<string> {
  const raw = stripMatchingQuotes(args.trim());
  if (!raw) return join(workDir, defaultName);
  const resolved = resolveUserPath(raw, workDir);
  const info = await fileInfo(resolved);
  return raw.endsWith('/') || raw.endsWith('\\') || info?.isDirectory()
    ? join(resolved, defaultName)
    : resolved;
}

function defaultExportName(sessionId: string, now: Date): string {
  const timestamp = now.toISOString().replaceAll(/[-:]/g, '').replace('T', '-').slice(0, 15);
  return `kimi-export-${sessionId.slice(0, 8)}-${timestamp}.md`;
}

function resolveUserPath(value: string, workDir: string): string {
  const expanded =
    value === '~' ? homedir() : value.startsWith('~/') ? join(homedir(), value.slice(2)) : value;
  return isAbsolute(expanded) ? expanded : resolve(workDir, expanded);
}

async function fileInfo(path: string): Promise<Stats | undefined> {
  try {
    return await stat(path);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return undefined;
    throw error;
  }
}

function stripMatchingQuotes(value: string): string {
  if (value.length < 2) return value;
  const first = value[0];
  const last = value.at(-1);
  return first === last && (first === '"' || first === "'") ? value.slice(1, -1) : value;
}
