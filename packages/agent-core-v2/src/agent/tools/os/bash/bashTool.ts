import { randomBytes } from 'node:crypto';
import { statSync } from 'node:fs';
import { tmpdir as osTmpdir } from 'node:os';

import type {
  ExternalToolOutput,
  ToolExecuteContext,
  ToolPrepareContext,
  ToolPreparation,
  ToolReturn,
  ToolStoppingContext,
} from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import {
  applyToolUpdate,
  failedToolReturn,
  stopPreparedTool,
  toolResultToReturn,
  type AgentToolPrepared,
  type AgentToolUpdate,
} from '#/agent/toolExecutor/toolPrepared';

import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { abortedToolOutput } from '#/_base/utils/abort';
import { renderPrompt } from '#/_base/utils/render-prompt';
import {
  acquireOrWhenReady,
  IAgentEnvironmentService,
  pinnedGeneration,
} from '#/agent/environmentBinding/agentEnvironment';
import { analyzeBashReadOnly } from '#/agent/permissionPolicy/policies/bash-read-only';
import { resolveAgentTaskConfig } from '#/features/task/agent/configSection';
import { IAgentTaskService } from '#/features/task/agent/task';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { IBashParserService } from '#/app/bashParser/bashParser';
import { IConfigService } from '#/app/config/config';
import { IFlagService } from '#/app/flag/flag';
import { LOCAL_ENVIRONMENT_ID, type EnvironmentLease } from '#/environment/environment';
import { EnvironmentWorkspaceView } from '#/environment/environmentWorkspaceView';
import { OPERATION_LOG_FLAG_ID } from '#/features/operationLog/flag';
import type { IHostProcess, IHostProcessService } from '#/os/interface/hostProcess';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import { summarizeBashCommand } from '#/tool/commandSummary';
import { toInputJsonSchema } from '#/tool/input-schema';
import { ToolOutputAccumulator } from '#/tool/output-accumulator';
import { literalRulePattern, matchesGlobRuleSubject } from '#/tool/rule-match';
import {
  DEFAULT_TOOL_RESULT_MAX_CHARS,
  ToolSideEffects,
  type ToolExecutionOrigin,
} from '#/tool/toolContract';

import {
  MS_PER_SECOND,
  ShellToolResults,
  foregroundDescription,
  killSpawnedProcess,
  normalizeTimeoutMs,
} from '../shell/shellToolResults';
import {
  BASH_INTERRUPTED_BY_USER,
  type BashInput,
  BashInputSchema,
  IBashTool,
  isBashUserCancellation,
} from './bash';
import bashDescriptionTemplate from './bash.md?raw';
import { ProcessTask } from './process-task';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

const READ_ONLY_PARSE_OPTIONS = { timeoutMs: 500, maxNodes: 10_000 } as const;
const MAX_INLINE_SHELL_COMMAND_CHARS = 24_000;

const BACKGROUND_GUIDANCE =
  'For long-running builds, tests, watchers, or servers that the conversation should not wait on, set `run_in_background=true` with a short `description`; the call returns a task ID. Background commands run without a timeout by default; pass `timeout` on a run_in_background command to set a custom background limit. You are notified when it completes. Continue independent work; wait only if the next step needs its result. Use `TaskList` to check running tasks, `TaskOutput` to wait or read incremental output (`timeout: 0` for a snapshot), and `TaskStop` only to cancel.';

const NO_BACKGROUND_GUIDANCE =
  'Background execution is disabled for this agent. Do not set `run_in_background=true`.';

const TIMEOUT_MOVES_TO_BACKGROUND =
  'Set `timeout` for possibly long-running commands. A foreground command that hits its timeout is moved to the background instead of being killed, and you are notified when it completes. The user can also move a running foreground command to the background at any time.';

const TIMEOUT_KILLS_WITH_BACKGROUND =
  'Set `timeout` for possibly long-running commands. A foreground command that hits its timeout is killed. The user can also move a running foreground command to the background at any time.';

const TIMEOUT_KILLS =
  'Set `timeout` for possibly long-running commands. A command that hits its timeout is killed.';

interface BashExecutionState {
  builder?: ToolOutputAccumulator;
  detached: boolean;
  origin?: ToolExecutionOrigin;
  taskId?: string;
  timer?: ReturnType<typeof setTimeout>;
  output?: () => { readonly path?: string; readonly totalBytes: number; readonly error?: string };
}

interface BashStopContext {
  readonly reason: unknown;
  readonly abandon: (result?: ToolReturn) => void;
}

export interface BashPrepared extends AgentToolPrepared {
  readonly expectedGeneration: string | undefined;
  readonly state: BashExecutionState;
  stop: (context: BashStopContext) => void;
}

export class BashTool implements IBashTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'Bash' as const;
  readonly sideEffect = ToolSideEffects.shell;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(BashInputSchema);

  constructor(
    @IAgentEnvironmentService private readonly environment: IAgentEnvironmentService,
    @ISessionContext private readonly ctx: ISessionContext,
    @ISessionWorkspaceContext private readonly workspaceCtx: ISessionWorkspaceContext,
    @IAgentTaskService private readonly tasks: IAgentTaskService,
    @IAgentToolPolicyService private readonly toolPolicy: IAgentToolPolicyService,
    @IConfigService private readonly config: IConfigService,
    @IFlagService private readonly flags?: IFlagService,
    @IBashParserService private readonly bashParser?: IBashParserService,
  ) {
    this.results = new ShellToolResults(this.tasks, () => this.allowBackground(), this.name);
  }

  private readonly results: ShellToolResults;

  private allowBackground(): boolean {
    return (
      this.flags?.enabled(OPERATION_LOG_FLAG_ID) !== true &&
      this.toolPolicy.isToolActive('TaskList') &&
      this.toolPolicy.isToolActive('TaskOutput') &&
      this.toolPolicy.isToolActive('TaskStop')
    );
  }

  private autoBackgroundOnTimeout(): boolean {
    if (this.flags?.enabled(OPERATION_LOG_FLAG_ID) === true) return false;
    return resolveAgentTaskConfig(this.config)?.bashAutoBackgroundOnTimeout ?? true;
  }

  private detachTimeoutMs(): number {
    const configuredS = resolveAgentTaskConfig(this.config)?.bashTaskTimeoutS;
    if (configuredS === undefined) return 0;
    return configuredS * MS_PER_SECOND;
  }

  get description(): string {
    const allowBackground = this.allowBackground();
    return renderPrompt(bashDescriptionTemplate, {
      SHELL_NAME: this.environment.inspect().host?.shellName ?? 'sh',
      TIMEOUT_GUIDANCE: !allowBackground
        ? TIMEOUT_KILLS
        : this.autoBackgroundOnTimeout()
          ? TIMEOUT_MOVES_TO_BACKGROUND
          : TIMEOUT_KILLS_WITH_BACKGROUND,
      BACKGROUND_GUIDANCE: allowBackground ? BACKGROUND_GUIDANCE : NO_BACKGROUND_GUIDANCE,
    });
  }

  prepare({ args }: ToolPrepareContext<BashInput>): ToolPreparation<BashPrepared> {
    const expectedGeneration = this.reviewedGeneration();
    const preview = args.command.length > 50 ? `${args.command.slice(0, 50)}…` : args.command;
    const state: BashExecutionState = { detached: args.run_in_background === true };
    const prepared: BashPrepared = {
      description: args.run_in_background
        ? `Starting background: ${preview}`
        : `Running: ${preview}`,
      concurrencySafe: this.isConcurrencySafe(args.command),
      display: {
        kind: 'command',
        command: args.command,
        cwd: this.executionCwd(args),
        description: args.description,
        language: 'bash',
        summary:
          this.bashParser === undefined
            ? undefined
            : summarizeBashCommand(args.command, (source, options) =>
                this.bashParser!.parse(source, options),
              ),
      },
      approvalRule: literalRulePattern(this.name, args.command),
      matchesRule: (ruleArgs, decision) => matchesGlobRuleSubject(ruleArgs, args.command, decision),
      stop: ({ abandon }) => {
        abandon(failedToolReturn('Aborted before command started'));
      },
      expectedGeneration,
      state,
    };
    return {
      type: 'execute',
      prepared,
    };
  }

  async execute(
    ctx: ToolExecuteContext<BashInput, AgentToolContext, AgentToolFields, BashPrepared>,
  ): Promise<ToolReturn> {
    const { args, prepared } = ctx;
    const { state } = prepared;
    state.origin = ctx.context.origin;
    state.output = () => ctx.output(0);
    const onForegroundTaskStart = (ctx as unknown as {
      readonly onForegroundTaskStart?: (taskId: string) => void;
    }).onForegroundTaskStart;
    const result = await this.execution(
      args,
      ctx.signal,
      ctx.call.id,
      (update) => {
        applyToolUpdate(ctx, update);
      },
      onForegroundTaskStart,
      prepared.expectedGeneration,
      { taskId: ctx.taskId, useOutputFile: () => ctx.useOutputFile() },
      state,
    );
    this.applyResultFields(ctx, result);
    return toolResultToReturn(result, this.name);
  }

  stopping(context: ToolStoppingContext<AgentToolFields, BashPrepared>): void {
    const snapshot = context.snapshot();
    const prepared = snapshot.prepared;
    const state = prepared?.state;
    if (prepared === undefined || state === undefined) {
      context.abandon();
      return;
    }
    if (state.builder === undefined) {
      stopPreparedTool(context);
      return;
    }
    if (!state.detached && isBashUserCancellation(context.reason)) {
      prepared.interruptionResult = (abort) => {
        const builder = state.builder;
        if (builder === undefined || builder.nChars === 0) return;
        if (builder.nChars <= DEFAULT_TOOL_RESULT_MAX_CHARS) {
          return abort.type === 'abandoned' ? builder.error(abort.reason) : undefined;
        }
        let outputPath: string | undefined;
        const log = state.output?.();
        if (
          log !== undefined &&
          log.error === undefined &&
          snapshot.outputError === undefined &&
          log.totalBytes > 0 &&
          log.path !== undefined
        ) {
          outputPath = log.path;
        }
        if (outputPath === undefined && state.taskId !== undefined) {
          const path = this.tasks.taskOutputPhysicalPath?.(state.taskId);
          if (path !== undefined && hasNonEmptyFile(path)) outputPath = path;
        }
        const notice = abort.type === 'stopped' ? BASH_INTERRUPTED_BY_USER : abort.reason;
        return {
          ...builder.error(''),
          spill: {
            totalChars: builder.totalChars,
            outputPath,
            separateNotice: state.origin === 'shellCommand' ? undefined : notice,
          },
        };
      };
    }
    if (state.timer !== undefined) return;
    const graceMs = resolveAgentTaskConfig(this.config)?.killGracePeriodMs ?? 5_000;
    state.timer = setTimeout(() => {
      state.timer = undefined;
      const builder = state.builder;
      if (
        state.detached ||
        builder === undefined ||
        builder.nChars === 0 ||
        !isBashUserCancellation(context.reason)
      ) {
        context.abandon();
        return;
      }
      const message = abortedToolOutput(this.name, context.reason);
      context.abandon(toolResultToReturn(builder.error(message), this.name));
    }, graceMs);
    state.timer.unref?.();
  }

  private applyResultFields(
    ctx: { set(fields: Partial<AgentToolFields>): void },
    result: AgentToolResultData,
  ): void {
    const fields: Record<string, unknown> = {};
    const brief = (result as AgentToolResultData & { readonly brief?: string }).brief;
    if (brief !== undefined) fields['brief'] = brief;
    if (result.note !== undefined) fields['note'] = result.note;
    if (result.truncated !== undefined) fields['truncated'] = result.truncated;
    if (result.spill !== undefined) fields['spill'] = result.spill;
    if (result.delivery !== undefined) fields['delivery'] = result.delivery;
    if (result.isError !== undefined) fields['isError'] = result.isError;
    if (Object.keys(fields).length > 0) ctx.set(fields);
  }

  private isConcurrencySafe(command: string): boolean {
    if (this.bashParser === undefined) return false;
    const readOnly = analyzeBashReadOnly(this.bashParser.parse(command, READ_ONLY_PARSE_OPTIONS));
    if (readOnly.rejection !== undefined) return false;
    if (readOnly.hasRiskyWindowsArg !== true) return true;
    try {
      return this.environment.inspect().host?.pathClass !== 'win32';
    } catch (error) {
      void error;
      return false;
    }
  }

  private reviewedGeneration(): string | undefined {
    try {
      return pinnedGeneration(this.environment.inspect());
    } catch {
      return undefined;
    }
  }

  private executionCwd(args: BashInput): string {
    try {
      const view = new EnvironmentWorkspaceView(this.environment.inspect(), this.workspaceCtx);
      return view.resolve(args.cwd ?? view.workDir);
    } catch {
      return args.cwd ?? this.ctx.cwd;
    }
  }

  private async spawn(
    processService: IHostProcessService,
    lease: EnvironmentLease,
    view: EnvironmentWorkspaceView,
    cwd: string | undefined,
    command: string,
    outputFile?: string,
  ): Promise<{ readonly proc: IHostProcess; readonly cleanup?: () => void }> {
    const env = view.host;
    const effectiveCwd = view.resolve(cwd ?? view.workDir);
    const shellCwd = view.shellPathBridge?.toShellPath(effectiveCwd) ?? effectiveCwd;
    const shellCommand = `cd ${shellQuote(shellCwd)} && ${command}`;
    const noninteractiveEnv: Record<string, string> = {
      NO_COLOR: '1',
      TERM: 'dumb',
      GIT_TERMINAL_PROMPT: process.env['GIT_TERMINAL_PROMPT'] ?? '0',
      SHELL: env.shellPath,
      KIMI_CODE_SESSION_ID: this.ctx.sessionId,
      KIMI_CODE_WORKSPACE_ID: this.ctx.workspaceId,
    };
    const options = {
      cwd: effectiveCwd,
      env: noninteractiveEnv,
      outputFile,
    };

    if (shellCommand.length > MAX_INLINE_SHELL_COMMAND_CHARS) {
      const fs = lease.environment.fs;
      const tempRoot = this.scriptTempRoot(lease, view);
      if (fs !== undefined && tempRoot !== undefined) {
        const scriptPath = view.path.join(tempRoot, `bash-${randomBytes(8).toString('hex')}.sh`);
        const shellScriptPath = view.shellPathBridge?.toShellPath(scriptPath) ?? scriptPath;
        let written = false;
        try {
          await fs.mkdir(tempRoot, { recursive: true });
          await fs.writeText(scriptPath, `${shellCommand}\n`);
          written = true;
        } catch (error) {
          void error;
        }
        if (written) {
          try {
            const proc = await processService.spawn(env.shellPath, [shellScriptPath], options);
            return {
              proc,
              cleanup: () => {
                void fs.remove(scriptPath).catch((error) => {
                  void error;
                });
              },
            };
          } catch (error) {
            void fs.remove(scriptPath).catch((removeError) => {
              void removeError;
            });
            throw error;
          }
        }
      }
    }

    const proc = await processService.spawn(env.shellPath, ['-c', shellCommand], options);
    return { proc };
  }

  private scriptTempRoot(lease: EnvironmentLease, view: EnvironmentWorkspaceView): string | undefined {
    const tempDir =
      view.host.tempDir ??
      (lease.environment.identity.environmentId === LOCAL_ENVIRONMENT_ID ? osTmpdir() : undefined);
    return tempDir === undefined ? undefined : view.path.join(tempDir, 'kimi-code', 'bash-scripts');
  }

  private async execution(
    args: BashInput,
    signal: AbortSignal,
    toolCallId: string,
    onUpdate?: (update: AgentToolUpdate) => void,
    onForegroundTaskStart?: (taskId: string) => void,
    expectedGeneration?: string,
    outputContext?: { taskId?: string; useOutputFile?: () => ExternalToolOutput | undefined },
    stopState?: BashExecutionState,
  ): Promise<AgentToolResultData> {
    const validationError = this.results.validateRunRequest(args, signal);
    if (validationError !== undefined) return validationError;

    const startsInBackground = args.run_in_background === true;
    const foregroundTimeoutMs = normalizeTimeoutMs(args.timeout, false);
    const lease = await acquireOrWhenReady(this.environment, ['process']);
    if (
      expectedGeneration !== undefined &&
      lease.environment.identity.generation !== expectedGeneration
    ) {
      lease.dispose();
      return {
        isError: true,
        output: 'Environment changed before execution. Retry the tool call.',
      };
    }
    const view = new EnvironmentWorkspaceView(lease.environment, this.workspaceCtx);
    const env = view.host;
    const command =
      env.osKind === 'Windows' ? rewriteWindowsNullRedirect(args.command) : args.command;
    const description = startsInBackground
      ? args.description!.trim()
      : foregroundDescription('Bash', args.command, args.description);
    const timeoutMs = startsInBackground
      ? args.disable_timeout
        ? undefined
        : args.timeout === undefined
          ? this.detachTimeoutMs()
          : normalizeTimeoutMs(args.timeout, true)
      : foregroundTimeoutMs;

    const physicalPath =
      typeof this.tasks.taskOutputPhysicalPath === 'function'
        ? this.tasks.taskOutputPhysicalPath.bind(this.tasks)
        : undefined;
    const candidateExternalTaskId =
      outputContext?.useOutputFile !== undefined &&
      outputContext.taskId !== undefined &&
      physicalPath !== undefined
        ? outputContext.taskId
        : undefined;
    const candidateOutputFile =
      candidateExternalTaskId !== undefined && physicalPath !== undefined
        ? physicalPath(candidateExternalTaskId)
        : undefined;

    const builder = new ToolOutputAccumulator();
    if (stopState !== undefined) stopState.builder = builder;
    let proc: IHostProcess;
    let scriptCleanup: (() => void) | undefined;
    const runScriptCleanup = (): void => {
      const cleanup = scriptCleanup;
      scriptCleanup = undefined;
      cleanup?.();
    };
    try {
      const spawned = await this.spawn(
        lease.environment.process!,
        lease,
        view,
        args.cwd,
        command,
        candidateOutputFile,
      );
      scriptCleanup = spawned.cleanup;
      proc = lease.track(spawned.proc, this.ctx.sessionId);
    } catch (error) {
      runScriptCleanup();
      lease.dispose();
      return {
        isError: true,
        output: error instanceof Error ? error.message : String(error),
      };
    }
    closeProcessStdin(proc);

    const externalOutputFile =
      proc.outputFile !== undefined && candidateExternalTaskId !== undefined
        ? proc.outputFile
        : undefined;
    const externalHandle =
      externalOutputFile !== undefined ? outputContext?.useOutputFile?.() : undefined;
    let collectForegroundOutput = !startsInBackground;
    let foregroundOutputPersisted = false;
    let foregroundTaskId: string | undefined;
    const onProcessOutput =
      startsInBackground || externalOutputFile !== undefined
        ? undefined
        : (kind: 'stdout' | 'stderr', text: string): void => {
            if (!collectForegroundOutput) return;
            onUpdate?.({ kind, text });
            builder.write(text);
            if (
              !foregroundOutputPersisted &&
              builder.totalChars > DEFAULT_TOOL_RESULT_MAX_CHARS &&
              foregroundTaskId !== undefined
            ) {
              this.tasks.persistOutput(foregroundTaskId);
              foregroundOutputPersisted = true;
            }
          };

    let taskId: string;
    try {
      taskId = this.tasks.registerTask(
        new ProcessTask(
          proc,
          command,
          description,
          onProcessOutput,
          () => {
            runScriptCleanup();
            lease.dispose();
          },
          toolCallId,
        ),
        {
          taskId: externalOutputFile !== undefined ? candidateExternalTaskId : undefined,
          externalOutputFile,
          detached: startsInBackground,
          detachable: this.flags?.enabled(OPERATION_LOG_FLAG_ID) !== true,
          timeoutMs,
          detachTimeoutMs: this.detachTimeoutMs(),
          autoBackgroundOnTimeout: this.allowBackground() && this.autoBackgroundOnTimeout(),
          signal: startsInBackground ? undefined : signal,
        },
      );
      foregroundTaskId = startsInBackground ? undefined : taskId;
      if (stopState !== undefined) stopState.taskId = taskId;
    } catch (error) {
      collectForegroundOutput = false;
      await killSpawnedProcess(proc);
      runScriptCleanup();
      lease.dispose();
      return {
        isError: true,
        output: error instanceof Error ? error.message : String(error),
      };
    }

    const unsubExternal =
      externalOutputFile === undefined
        ? undefined
        : this.tasks.onDidAppendOutput((chunk) => {
            if (chunk.taskId !== taskId || !collectForegroundOutput) return;
            externalHandle?.emit(chunk.text, chunk.offset);
            builder.write(chunk.text);
          });

    if (!startsInBackground) onForegroundTaskStart?.(taskId);

    try {
      if (startsInBackground) {
        return this.results.backgroundStartedResult(taskId, proc, description, {
          title: 'Background task started',
          brief: `Started ${taskId}`,
        });
      }
      const release = await this.tasks.waitForForegroundRelease(taskId);
      if (release === 'detached' || release === 'timeout_detached') {
        collectForegroundOutput = false;
        if (stopState !== undefined) stopState.detached = true;
        const labels =
          release === 'timeout_detached'
            ? {
                title: 'Command timed out and moved to background',
                brief: `Backgrounded ${taskId} after timeout`,
              }
            : {
                title: 'Task moved to background by the user',
                brief: `Backgrounded ${taskId} by the user`,
              };
        return this.results.backgroundStartedResult(
          taskId,
          proc,
          description,
          labels,
          builder,
          release === 'timeout_detached' ? 'foreground_detached' : 'foreground_detached_by_user',
        );
      }

      return await this.results.foregroundCompletionResult(
        taskId,
        proc,
        builder,
        foregroundTimeoutMs,
        signal.aborted,
        stopState?.origin,
      );
    } finally {
      collectForegroundOutput = false;
      unsubExternal?.dispose();
      if (stopState?.timer !== undefined) {
        clearTimeout(stopState.timer);
        stopState.timer = undefined;
      }
    }
  }
}

registerAgentToolService(IBashTool, BashTool, {
  name: 'Bash',
  domain: 'os/backends',
  requiredEnvironmentCapabilities: ['process'],
});

function hasNonEmptyFile(path: string): boolean {
  try {
    const info = statSync(path);
    return info.isFile() && info.size > 0;
  } catch {
    return false;
  }
}

function closeProcessStdin(proc: IHostProcess): void {
  try {
    proc.stdin.end();
  } catch (error) {
    onUnexpectedError(error);
  }
}

function shellQuote(s: string): string {
  return `'${s.replaceAll("'", "'\\''")}'`;
}

const NUL_TARGET_BOUNDARY = /[\s|&;)]/;

interface HeredocDelimiter {
  readonly delimiter: string;
  readonly start: number;
}

function isNulRedirectAt(text: string, at: number): boolean {
  if (text.slice(at, at + 3).toLowerCase() !== 'nul') return false;
  return at + 3 >= text.length || NUL_TARGET_BOUNDARY.test(text[at + 3]!);
}

function nulRedirectWordStart(text: string, at: number): number | undefined {
  let cursor = at + 1;
  if (text[cursor] === '>') cursor++;
  while (text[cursor] === ' ' || text[cursor] === '\t') cursor++;
  return isNulRedirectAt(text, cursor) ? cursor : undefined;
}

function readHeredocDelimiter(text: string, at: number): HeredocDelimiter | undefined {
  let cursor = at + 2;
  if (text[cursor] === '-') cursor++;
  while (text[cursor] === ' ' || text[cursor] === '\t') cursor++;
  const quote = text[cursor];
  if (quote === "'" || quote === '"') {
    const close = text.indexOf(quote, cursor + 1);
    if (close === -1) return undefined;
    const delimiter = text.slice(cursor + 1, close);
    if (delimiter.length === 0) return undefined;
    return { delimiter, start: at };
  }
  const wordStart = cursor;
  while (cursor < text.length && !/[\s|&;()<>]/.test(text[cursor]!)) cursor++;
  if (cursor === wordStart) return undefined;
  return { delimiter: text.slice(wordStart, cursor), start: at };
}

function endOfLineIncludingNewline(text: string, at: number): number {
  const newline = text.indexOf('\n', at);
  return newline === -1 ? text.length : newline + 1;
}

function heredocBodyEnd(text: string, at: number, delimiter: string): number {
  let cursor = at;
  while (cursor < text.length) {
    const lineEnd = endOfLineIncludingNewline(text, cursor);
    const line = text.slice(cursor, lineEnd);
    cursor = lineEnd;
    if (line.trim() === delimiter || line.trim() === `${delimiter};`) return cursor;
  }
  return text.length;
}

function readSubstitutionBody(text: string, at: number): { body: string; end: number } {
  let depth = 1;
  let cursor = at;
  while (cursor < text.length) {
    const ch = text[cursor]!;
    if (ch === '\\') {
      cursor += 2;
      continue;
    }
    if (ch === "'" || ch === '"') {
      const close = text.indexOf(ch, cursor + 1);
      cursor = close === -1 ? text.length : close + 1;
      continue;
    }
    if (ch === '(') depth++;
    if (ch === ')') {
      depth--;
      if (depth === 0) return { body: text.slice(at, cursor), end: cursor + 1 };
    }
    cursor++;
  }
  return { body: text.slice(at), end: text.length };
}

function readBacktickBody(text: string, at: number): { body: string; end: number } {
  let cursor = at;
  while (cursor < text.length) {
    const ch = text[cursor]!;
    if (ch === '\\') {
      cursor += 2;
      continue;
    }
    if (ch === '`') return { body: text.slice(at, cursor), end: cursor + 1 };
    cursor++;
  }
  return { body: text.slice(at), end: text.length };
}

function rewriteNulRedirects(text: string): string {
  const out: string[] = [];
  let plain = '';
  const flushPlain = (): void => {
    if (plain.length > 0) {
      out.push(plain);
      plain = '';
    }
  };
  const lastPlainChar = (): string => plain.slice(-1);

  let cursor = 0;
  let inSingle = false;
  let inDouble = false;
  while (cursor < text.length) {
    const ch = text[cursor]!;

    if (inSingle) {
      plain += ch;
      if (ch === "'") inSingle = false;
      cursor++;
      continue;
    }

    if (ch === '\\') {
      plain += text.slice(cursor, cursor + 2);
      cursor += 2;
      continue;
    }

    if (inDouble) {
      if (ch === '"') {
        plain += ch;
        inDouble = false;
        cursor++;
        continue;
      }
      if (ch === '$' && text[cursor + 1] === '(') {
        const inner = readSubstitutionBody(text, cursor + 2);
        flushPlain();
        out.push('$(', rewriteNulRedirects(inner.body), ')');
        cursor = inner.end;
        continue;
      }
      if (ch === '`') {
        const inner = readBacktickBody(text, cursor + 1);
        flushPlain();
        out.push('`', rewriteNulRedirects(inner.body), '`');
        cursor = inner.end;
        continue;
      }
      plain += ch;
      cursor++;
      continue;
    }

    if (ch === "'" || ch === '"') {
      flushPlain();
      inSingle = ch === "'";
      inDouble = ch === '"';
      out.push(ch);
      cursor++;
      continue;
    }

    if (ch === '`') {
      const inner = readBacktickBody(text, cursor + 1);
      flushPlain();
      out.push('`', rewriteNulRedirects(inner.body), '`');
      cursor = inner.end;
      continue;
    }

    if (ch === '$' && text[cursor + 1] === '(') {
      const inner = readSubstitutionBody(text, cursor + 2);
      flushPlain();
      out.push('$(', rewriteNulRedirects(inner.body), ')');
      cursor = inner.end;
      continue;
    }

    if (ch === '#' && (lastPlainChar() === '' || /[\s;|&(]/.test(lastPlainChar()))) {
      const lineEnd = endOfLineIncludingNewline(text, cursor);
      plain += text.slice(cursor, lineEnd);
      cursor = lineEnd;
      continue;
    }

    if (ch === '<' && text[cursor + 1] === '<' && text[cursor + 2] !== '<') {
      const heredoc = readHeredocDelimiter(text, cursor);
      if (heredoc === undefined) {
        plain += '<<';
        cursor += 2;
        continue;
      }
      const lineEnd = endOfLineIncludingNewline(text, heredoc.start);
      const bodyEnd = heredocBodyEnd(text, lineEnd, heredoc.delimiter);
      plain += text.slice(cursor, lineEnd);
      flushPlain();
      out.push(text.slice(lineEnd, bodyEnd));
      cursor = bodyEnd;
      continue;
    }

    if (ch === '>') {
      const nulStart = nulRedirectWordStart(text, cursor);
      if (nulStart !== undefined) {
        plain += `${text.slice(cursor, nulStart)}/dev/null`;
        cursor = nulStart + 3;
        continue;
      }
    }

    plain += ch;
    cursor++;
  }
  flushPlain();
  return out.join('');
}

function rewriteWindowsNullRedirect(command: string): string {
  return rewriteNulRedirects(command);
}
