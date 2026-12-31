import { createHash } from 'node:crypto';

import { join } from 'pathe';

import { createDecorator, type LiveRef, ref } from '#/_base/di/instantiation';
import { Disposable } from '#/_base/di/lifecycle';
import { toErrorMessage } from '#/_base/errors/errorMessage';
import { ILogService } from '#/_base/log/log';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentLoopService } from '#/agent/loop/loop';
import { historyFromContextPreservingToolNotes } from '#/agent/loop/history';
import { runOperationRequest } from '#/agent/loop/operationRequest';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import { createUserMessage, extractText, type Message } from '@moonshot-ai/core/llm/message';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
import { resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import { isEdgeModuleEnabledForHost } from '#/features/edgeCoProcessor/edgeLifecycle';
import { getInProcessEdgeNativeRuntime } from '#/features/edgeCoProcessor/nativeRuntime';
import { isProbability } from '#/features/edgeCoProcessor/riskGate';
import { IFlagService } from '#/app/flag/flag';
import { IGitService } from '#/app/git/git';
import type {
  GoalJudgeMode,
  GoalJudgePath,
  GoalJudgePhaseUpdate,
  GoalSnapshot,
} from '#/features/goal/types';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';

import {
  GOAL_SUBAGENT_VERIFIER_FLAG_ID,
  GOAL_VERIFIER_PROFILE_NAME,
} from './goalVerifierProfile';
import {
  JUDGE_SYSTEM_PROMPT,
  buildJudgeUserPrompt,
  buildJudgeVerificationPrompt,
} from './judgePrompt';

const RETRY_SYSTEM_PROMPT = `You are a judge. Return ONLY a JSON object with fields "ok" (boolean), optional "impossible" (boolean, true only for genuine impossibility or unresolvable external blockers), and "reason" (string). No other text.`;

const GOAL_JUDGE_EDGE_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    ok: { type: 'boolean' },
    impossible: { type: 'boolean' },
    reason: { type: 'string' },
  },
  required: ['ok', 'reason'],
  additionalProperties: false,
};

const GOAL_JUDGE_EDGE_RISK_CEILING = 0.4;

const DEFAULT_SUBAGENT_VERIFIER_TIMEOUT_MS = 120_000;

const REJECTED_VERIFIER_SHELL_PATTERNS = [
  /\bbun\s+-e\b/,
  /\bnode\s+-e\b/,
  /\bpython\s+-c\b/,
  /\b(?:sh|bash)\s+-c\b/,
  /(^|[^>])>(?!>)/,
  /\btee\b/,
  /\brm\b/,
  /\bmv\b/,
  /\bcp\b/,
  /\bmkdir\b/,
  /\btouch\b/,
  /\bgit\s+(?:commit|add|checkout|reset|restore|clean|push|merge|rebase)\b/,
] as const;

export interface JudgeVerdict {
  readonly ok: boolean;
  readonly impossible?: boolean;
  readonly reason: string;
}

export type { GoalJudgeMode, GoalJudgePath, GoalJudgePhaseUpdate };

export interface GoalJudgeEvaluateOptions {
  readonly signal?: AbortSignal;
  readonly mode?: GoalJudgeMode;
  readonly useSubagent?: boolean;
  readonly subagentTimeoutMs?: number;
  readonly onPhase?: ((update: GoalJudgePhaseUpdate) => void) | undefined;
}

export interface IAgentGoalJudgeService {
  readonly _serviceBrand: undefined;
  evaluate(
    goal: GoalSnapshot,
    signalOrOptions?: AbortSignal | GoalJudgeEvaluateOptions,
  ): Promise<JudgeVerdict>;
}

export const IAgentGoalJudgeService =
  createDecorator<IAgentGoalJudgeService>('agentGoalJudgeService');

export class AgentGoalJudgeService extends Disposable implements IAgentGoalJudgeService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @IAgentLoopService private readonly loopService: IAgentLoopService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentProfileService private readonly profile: IAgentProfileService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
    @ILogService private readonly log: ILogService,
    @ISessionSubagentService private readonly subagents: ISessionSubagentService,
    @ISessionContext private readonly sessionContext: ISessionContext,
    @ref(IAgentLifecycleService) private readonly lifecycle?: LiveRef<IAgentLifecycleService>,
    @ref(ISessionWorkspaceContext) private readonly workspace?: LiveRef<ISessionWorkspaceContext>,
    @ref(IGitService) private readonly git?: LiveRef<IGitService>,
    @ref(IHostFileSystem) private readonly hostFs?: LiveRef<IHostFileSystem>,
    @ref(IFlagService) private readonly flags?: LiveRef<IFlagService>,
    @ref(IBootstrapService) private readonly bootstrap?: LiveRef<IBootstrapService>,
  ) {
    super();
  }

  async evaluate(
    goal: GoalSnapshot,
    signalOrOptions?: AbortSignal | GoalJudgeEvaluateOptions,
  ): Promise<JudgeVerdict> {
    if (this.scopeContext.agentId !== 'main') {
      return {
        ok: false,
        reason: 'Judge unavailable: not main agent; treating the condition as not met.',
      };
    }

    const options = normalizeEvaluateOptions(signalOrOptions);
    const mode: GoalJudgeMode = options.mode ?? 'completion';
    const subagentVerdict = await this.evaluateViaSubagent(goal, options);
    if (subagentVerdict !== undefined) {
      emitJudgePhase(this.log, options, {
        phase: 'completed',
        mode,
        path: 'subagent',
        ok: subagentVerdict.ok,
        impossible: subagentVerdict.impossible,
        reason: subagentVerdict.reason,
      });
      return subagentVerdict;
    }

    const verdict = await this.evaluateFromTranscript(goal, mode, options.signal, () => {
      emitJudgePhase(this.log, options, { phase: 'started', mode, path: 'transcript' });
    });
    emitJudgePhase(this.log, options, {
      phase: 'completed',
      mode,
      path: 'transcript',
      ok: verdict.ok,
      impossible: verdict.impossible,
      reason: verdict.reason,
    });
    return verdict;
  }

  private async evaluateViaSubagent(
    goal: GoalSnapshot,
    options: GoalJudgeEvaluateOptions,
  ): Promise<JudgeVerdict | undefined> {
    if (options.mode === 'checkin') {
      return undefined;
    }
    const subagentDisabled =
      options.useSubagent !== true &&
      this.flags?.current?.enabled(GOAL_SUBAGENT_VERIFIER_FLAG_ID) === false;
    if (subagentDisabled) {
      return undefined;
    }
    const lifecycle = this.lifecycle?.current;
    if (
      typeof this.subagents?.planSpawn !== 'function' ||
      typeof this.subagents?.spawn !== 'function' ||
      typeof this.subagents?.run !== 'function' ||
      lifecycle === undefined
    ) {
      return undefined;
    }

    this.log.debug('goal.judge.subagent.start', { goalId: goal.goalId });
    const callerAgentId = this.scopeContext.agentId;
    const cwd = this.workspace?.current?.workDir;

    let spawnedAgentId: string | undefined;
    let commandGuard: { dispose(): void } | undefined;
    const controller = new AbortController();
    const timeoutMs = options.subagentTimeoutMs ?? DEFAULT_SUBAGENT_VERIFIER_TIMEOUT_MS;
    const timer = setTimeout(() => {
      controller.abort(new Error('goal verification timed out'));
    }, timeoutMs);
    timer.unref?.();
    const externalSignal = options.signal;
    const onExternalAbort = (): void => {
      controller.abort(externalSignal?.reason);
    };
    if (externalSignal !== undefined) {
      if (externalSignal.aborted) controller.abort(externalSignal.reason);
      else externalSignal.addEventListener('abort', onExternalAbort, { once: true });
    }

    try {
      const plan = await this.subagents.planSpawn({
        callerAgentId,
        profileName: GOAL_VERIFIER_PROFILE_NAME,
      });
      const prompt = buildJudgeVerificationPrompt(goal.objective, goal.completionCriterion, cwd);
      const spawned = await this.subagents.spawn({
        callerAgentId,
        plan,
        prompt,
        labels: { goal_verifier: goal.goalId },
      });
      spawnedAgentId = spawned.agentId;
      emitJudgePhase(this.log, options, {
        phase: 'started',
        mode: options.mode ?? 'completion',
        path: 'subagent',
        agentId: spawned.agentId,
      });
      const handle = lifecycle.handleOf(spawned.agentId);
      if (handle === undefined) {
        return undefined;
      }
      handle.accessor.get(IAgentPermissionModeService).setMode('auto');
      commandGuard = handle.accessor.get(IAgentToolExecutorService).registerHook({
        starting: (context) => {
          const name = context.call.name;
          if (name !== 'Bash' && name !== 'PowerShell') return;
          const command = shellCommandOf(context.args);
          if (command === undefined || isMutatingVerifierShellCommand(command)) {
            return rejectToolCall(context, {
              isError: true,
              output: 'Goal verifier shell command rejected: mutating operations are not allowed.',
            });
          }
          return;
        },
      });

      const before = await this.workspaceFingerprint();
      const run = await this.subagents.run(
        handle.accessor.get(IAgentScopeContext).agentContext,
        { kind: 'prompt', prompt: spawned.promptText },
        { signal: controller.signal },
      );
      const completion = await run.completion;
      const after = await this.workspaceFingerprint();
      if (before !== null && after !== null && before !== after) {
        this.log.warn('goal.judge.subagent.workspace_mutated', { goalId: goal.goalId });
        return {
          ok: false,
          reason: 'Independent verification rejected because the verifier modified workspace files.',
        };
      }

      const parsed = parseVerdict(completion.summary.trim());
      if (parsed !== undefined) {
        this.log.debug('goal.judge.subagent.result', {
          goalId: goal.goalId,
          ok: parsed.ok,
          reason: parsed.reason.slice(0, 200),
        });
        return parsed;
      }

      const repair = await this.subagents.run(
        handle.accessor.get(IAgentScopeContext).agentContext,
        {
          kind: 'prompt',
          prompt: [
            'Your previous answer was not valid JSON. Return ONLY one JSON object: {"ok": true, "reason": "..."}, {"ok": false, "reason": "..."}, or {"ok": false, "impossible": true, "reason": "..."} (use impossible: true only for genuine impossibility or an unresolvable external blocker).',
            'Previous answer:',
            completion.summary.slice(0, 4000),
          ].join('\n'),
        },
        { signal: controller.signal },
      );
      const repaired = parseVerdict((await repair.completion).summary.trim());
      if (repaired !== undefined) {
        return repaired;
      }
      this.log.warn('goal.judge.subagent.parseFailed', { goalId: goal.goalId });
      return undefined;
    } catch (error) {
      this.log.warn('goal.judge.subagent.fallback', {
        goalId: goal.goalId,
        error: toErrorMessage(error),
      });
      return undefined;
    } finally {
      clearTimeout(timer);
      externalSignal?.removeEventListener('abort', onExternalAbort);
      commandGuard?.dispose();
      if (spawnedAgentId !== undefined) {
        try {
          if (lifecycle.removeById !== undefined) {
            await lifecycle.removeById(spawnedAgentId);
          } else {
            const target = lifecycle.get?.(spawnedAgentId);
            if (target !== undefined) await lifecycle.remove?.(target);
          }
        } catch (error) {
          this.log.warn('goal.judge.subagent.cleanup_failed', {
            goalId: goal.goalId,
            agentId: spawnedAgentId,
            error: toErrorMessage(error),
          });
        }
      }
    }
  }

  private async workspaceFingerprint(): Promise<string | null> {
    const workDir = this.workspace?.current?.workDir;
    const git = this.git?.current;
    const hostFs = this.hostFs?.current;
    if (workDir === undefined || git === undefined || hostFs === undefined) return null;
    const status = await git.status(workDir).catch(() => null);
    if (status === null) return null;
    const lines: string[] = [];
    for (const [path, value] of Object.entries(status.entries).toSorted(([a], [b]) =>
      a.localeCompare(b),
    )) {
      if (value === 'ignored') continue;
      lines.push(`${path}:${value}:${await this.fileFingerprint(hostFs, join(workDir, path))}`);
    }
    return lines.join('\n');
  }

  private async fileFingerprint(
    hostFs: IHostFileSystem,
    absPath: string,
  ): Promise<string> {
    try {
      const stat = await hostFs.stat(absPath);
      if (!stat.isFile) return 'non-file';
      const headLimit = 1024 * 1024;
      const bytes =
        stat.size <= 8 * 1024 * 1024
          ? await hostFs.readBytes(absPath)
          : await hostFs.readBytes(absPath, headLimit);
      return `${String(stat.size)}:${createHash('sha256').update(bytes).digest('hex')}`;
    } catch {
      return 'unreadable';
    }
  }

  private async evaluateFromTranscript(
    goal: GoalSnapshot,
    mode: GoalJudgeMode,
    signal: AbortSignal | undefined,
    onStarted: () => void,
  ): Promise<JudgeVerdict> {
    const history = historyFromContextPreservingToolNotes(this.context.get());
    const judgeUser = buildJudgeUserPrompt(goal.objective, goal.completionCriterion);
    const messages: Message[] = [...history, createUserMessage(judgeUser)];

    const modelContext = this.profile.resolveModelContext();
    const maxOutputSize = Math.min(modelContext.maxOutputSize ?? 4096, 4096);

    this.log.debug('goal.judge.transcript.start', {
      goalId: goal.goalId,
      messageCount: messages.length,
    });
    onStarted();

    const edgeVerdict = mode === 'checkin' ? await this.tryEvaluateViaEdge(goal, history) : undefined;
    if (edgeVerdict !== undefined) {
      this.log.debug('goal.judge.edge.result', {
        goalId: goal.goalId,
        ok: edgeVerdict.ok,
        reason: edgeVerdict.reason.slice(0, 200),
      });
      return edgeVerdict;
    }

    let finish: Awaited<ReturnType<typeof runOperationRequest>>;
    try {
      finish = await runOperationRequest(
        this.loopService.requester,
        {
          messages,
          profile: { systemPrompt: JUDGE_SYSTEM_PROMPT, tools: [] },
          maxOutputTokens: this.loopService.resolveMaxOutputTokens(maxOutputSize),
          attributes: { kind: 'goal_judge' },
        },
        { signal },
      );
    } catch (error) {
      this.log.warn('goal.judge.transcript.error', {
        goalId: goal.goalId,
        error: error instanceof Error ? error.message : String(error),
      });
      return {
        ok: false,
        reason:
          'The judge could not evaluate the goal because its request failed; continue working toward the condition.',
      };
    }

    const responseText = extractText(finish.message).trim();
    const verdict = parseVerdict(responseText);

    if (verdict !== undefined) {
      this.log.debug('goal.judge.transcript.result', {
        goalId: goal.goalId,
        ok: verdict.ok,
        reason: verdict.reason.slice(0, 200),
      });
      return verdict;
    }

    this.log.warn('goal.judge.transcript.parseFailed', {
      goalId: goal.goalId,
      responsePreview: responseText.slice(0, 200),
    });

    let retryFinish: Awaited<ReturnType<typeof runOperationRequest>>;
    try {
      const retryUserPrompt =
        `The goal objective is: ${goal.objective}\n` +
        (goal.completionCriterion ? `Completion criterion: ${goal.completionCriterion}\n` : '') +
        'Based on the conversation transcript above, is this goal complete? Return ONLY {"ok": true/false, "reason": "..."} (or {"ok": false, "impossible": true, "reason": "..."} only if genuinely impossible or externally blocked).';
      retryFinish = await runOperationRequest(
        this.loopService.requester,
        {
          messages: [...history, createUserMessage(retryUserPrompt)],
          profile: { systemPrompt: RETRY_SYSTEM_PROMPT, tools: [] },
          maxOutputTokens: this.loopService.resolveMaxOutputTokens(512),
          attributes: { kind: 'goal_judge_retry' },
        },
        { signal },
      );
    } catch (error) {
      this.log.warn('goal.judge.transcript.retryFailed', {
        goalId: goal.goalId,
        error: toErrorMessage(error),
      });
      return {
        ok: false,
        reason:
          'The judge could not evaluate the goal because its retry request failed; ' +
          'continue working toward the condition.',
      };
    }

    const retryText = extractText(retryFinish.message).trim();
    const retryVerdict = parseVerdict(retryText);
    if (retryVerdict !== undefined) return retryVerdict;

    this.log.warn('goal.judge.transcript.retryFailed', { goalId: goal.goalId });
    return {
      ok: false,
      reason: `The judge response could not be parsed after retry; continue working toward the condition. Response: ${responseText.slice(0, 200)}`,
    };
  }

  private async tryEvaluateViaEdge(
    goal: GoalSnapshot,
    history: readonly Message[],
  ): Promise<JudgeVerdict | undefined> {
    if (!isEdgeModuleEnabledForHost('goalJudge')) return undefined;
    const boot = this.bootstrap?.current;
    const edgeOpts = boot === undefined ? undefined : resolveEdgeCoProcessorOptions(boot);
    if (edgeOpts === undefined || history.length > 8) return undefined;
    const lines: string[] = [];
    for (const msg of history) {
      const text = extractText(msg).trim();
      if (text.length > 700 || msg.attributes?.partial) return undefined;
      if (msg.role === 'tool' && msg.attributes?.isError) return undefined;
      if (text.length > 0) lines.push(`${msg.role}: ${text}`);
    }
    const tail = lines.join('\n');
    if (!tail || tail.length > 1500) return undefined;
    try {
      const risk = await getInProcessEdgeNativeRuntime()?.risk(tail);
      if (
        !risk || typeof risk.risky !== 'boolean' || risk.risky || !isProbability(risk.riskProb) ||
        risk.riskProb >= GOAL_JUDGE_EDGE_RISK_CEILING
      ) return undefined;
      const client = createHttpEdgeCoProcessorClient(edgeOpts);
      const res = await client.editShort<unknown>('micro-review', {
        system: RETRY_SYSTEM_PROMPT,
        state: tail,
        prompt:
          `Goal objective: ${goal.objective}\n` +
          (goal.completionCriterion ? `Completion criterion: ${goal.completionCriterion}\n` : '') +
          'Evaluate strictly from verified evidence above. Return JSON only.',
        schema: GOAL_JUDGE_EDGE_SCHEMA,
        schemaName: 'goal_judge_verdict',
        maxTokens: 256,
        temperature: 0,
      });
      const parsed = parseVerdict(JSON.stringify(res.value));
      if (!parsed || parsed.ok || parsed.impossible || parsed.reason.trim().length === 0) return undefined;
      return parsed;
    } catch {
      return undefined;
    }
  }
}

function emitJudgePhase(
  log: ILogService,
  options: GoalJudgeEvaluateOptions,
  update: GoalJudgePhaseUpdate,
): void {
  try {
    options.onPhase?.(update);
  } catch (error) {
    log.warn('goal.judge.phase.listener_failed', {
      phase: update.phase,
      error: toErrorMessage(error),
    });
  }
}

function normalizeEvaluateOptions(
  signalOrOptions?: AbortSignal | GoalJudgeEvaluateOptions,
): GoalJudgeEvaluateOptions {
  if (signalOrOptions === undefined) return {};
  if (signalOrOptions instanceof AbortSignal) return { signal: signalOrOptions };
  return signalOrOptions;
}

function shellCommandOf(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null) return undefined;
  const command = (args as Record<string, unknown>)['command'];
  return typeof command === 'string' && command.trim().length > 0 ? command : undefined;
}

function isMutatingVerifierShellCommand(command: string): boolean {
  const trimmed = command.trim();
  if (trimmed.length === 0) return true;
  return REJECTED_VERIFIER_SHELL_PATTERNS.some((pattern) => pattern.test(trimmed));
}

function parseVerdict(text: string): JudgeVerdict | undefined {
  const directResult = tryParseVerdictJson(text);
  if (directResult !== undefined) return directResult;

  const fenceMatch = text.match(/```(?:json)?\s*\n?([\s\S]*?)\n?```/);
  if (fenceMatch) {
    const fenceResult = tryParseVerdictJson(fenceMatch[1]!.trim());
    if (fenceResult !== undefined) return fenceResult;
  }

  const candidates = extractJsonCandidates(text);
  for (let i = candidates.length - 1; i >= 0; i--) {
    const result = tryParseVerdictJson(candidates[i]!);
    if (result !== undefined) return result;
  }

  return undefined;
}

function extractJsonCandidates(text: string): string[] {
  const candidates: string[] = [];
  for (let i = 0; i < text.length; i++) {
    if (text[i] !== '{') continue;
    let depth = 0;
    let inString = false;
    let escape = false;
    for (let j = i; j < text.length; j++) {
      const ch = text[j]!;
      if (escape) {
        escape = false;
        continue;
      }
      if (ch === '\\' && inString) {
        escape = true;
        continue;
      }
      if (ch === '"') {
        inString = !inString;
        continue;
      }
      if (inString) continue;
      if (ch === '{') depth++;
      else if (ch === '}') {
        depth--;
        if (depth === 0) {
          candidates.push(text.slice(i, j + 1));
          break;
        }
      }
    }
  }
  return candidates;
}

function tryParseVerdictJson(raw: string): JudgeVerdict | undefined {
  try {
    const parsed = JSON.parse(raw) as Partial<JudgeVerdict>;
    if (typeof parsed.ok === 'boolean' && typeof parsed.reason === 'string') {
      const impossible = parsed.impossible === true;
      return {
        ok: impossible ? false : parsed.ok,
        impossible: impossible ? true : undefined,
        reason: parsed.reason,
      };
    }
  } catch {}
  return undefined;
}
