import { Disposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import { isUserCancellation } from '#/_base/utils/abort';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IConfigService } from '#/app/config/config';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import {
  SubagentCancelled,
  SubagentCompleted,
  SubagentFailed,
  SubagentSpawned,
  SubagentStarted,
} from '#/features/subagent/session/mirrorAgentRun';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { IAgentSpecService } from '#/features/spec/spec';
import { IEventDispatcher } from '#/state/eventDispatcher';
import type { TokenUsage } from '@moonshot-ai/core/llm/usage';

import { resolveDraftReviewTimeoutMs } from './configSection';
import {
  DRAFT_REVIEW_AGENT_HELPER,
  type IDraftReviewService,
  type DraftReviewArea,
  type DraftReviewFinding,
  type DraftReviewRequest,
  type DraftReviewSeverity,
  type DraftReviewVerdict,
} from './draftReview';
import { buildDraftReviewPrompt } from './draftReviewPrompt';
import { getInProcessEdgeNativeRuntime } from '#/features/edgeCoProcessor/nativeRuntime';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';

const MAX_USER_REQUEST_CHARS = 24000;
const DRAFT_REVIEW_PRECHECK_THRESHOLD = 0.65;

const SEVERITIES = new Set<DraftReviewSeverity>(['blocking', 'suggestion']);
const AREAS = new Set<DraftReviewArea>([
  'scope',
  'requirements',
  'design',
  'tasks',
  'risk',
  'verification',
  'investigation',
]);

export class DraftReviewService extends Disposable implements IDraftReviewService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @ISessionSubagentService private readonly subagents: ISessionSubagentService,
    @IAgentLifecycleService private readonly lifecycle: IAgentLifecycleService,
    @IAgentScopeContext private readonly scope: IAgentScopeContext,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @ILogService private readonly log: ILogService,
    @IConfigService private readonly config: IConfigService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IAgentSpecService private readonly spec: IAgentSpecService,
  ) {
    super();
  }

  async review(request: DraftReviewRequest): Promise<DraftReviewVerdict> {
    const callerAgentId = this.scope.agentId;
    const plan = await this.subagents.planSpawn({
      callerAgentId,
      profileName: 'draft-reviewer',
    });
    const userRequest = request.userRequest ?? this.userRequestSinceSpecStart();
    const edgeFlagProb = await this.precheckDraftGrounding(userRequest, request.draft);
    const basePrompt = buildDraftReviewPrompt({
      kind: request.kind,
      draft: request.draft,
      draftSha256: request.draftSha256,
      userRequest,
    });
    const prompt =
      edgeFlagProb === undefined
        ? basePrompt
        : `[Local grounding pre-check (p=${edgeFlagProb.toFixed(2)})] Potential unrequested scope or unsupported claims detected. Verify every requirement and repository claim carefully against the user request and codebase.\n\n${basePrompt}`;
    const spawned = await this.subagents.spawn({
      callerAgentId,
      plan,
      prompt,
      labels: { draft_review: request.kind },
    });
    const handle = this.lifecycle.handleOf(spawned.agentId);
    if (handle === undefined) {
      throw new Error(`Draft reviewer agent "${spawned.agentId}" was not created`);
    }
    void this.dispatcher.dispatch(
      new SubagentSpawned({
        subagentId: spawned.agentId,
        subagentName: 'draft-reviewer',
        parentToolCallId: `draft-review:${spawned.agentId}`,
        parentAgentId: callerAgentId,
        callerAgentId,
        description: `Review the ${request.kind} draft`,
        runInBackground: false,
        model: plan.model,
        thinkingEffort: plan.thinking,
      }),
    ).catch(onUnexpectedError);
    const controller = new AbortController();
    const timeoutMs = resolveDraftReviewTimeoutMs(this.config);
    const timer = setTimeout(() => {
      controller.abort(
        new Error(`draft review timed out after ${Math.round(timeoutMs / 60_000)} minutes`),
      );
    }, timeoutMs);
    const onExternalAbort = (): void => {
      controller.abort(request.signal?.reason);
    };
    if (request.signal !== undefined) {
      if (request.signal.aborted) controller.abort(request.signal.reason);
      else request.signal.addEventListener('abort', onExternalAbort, { once: true });
    }
    let terminal = false;
    const startTurn = (): void => {
      void this.dispatcher.dispatch(new SubagentStarted({ subagentId: spawned.agentId })).catch(onUnexpectedError);
    };
    const complete = (summary: string, usage: TokenUsage | undefined): void => {
      if (terminal) return;
      terminal = true;
      void this.dispatcher.dispatch(
        new SubagentCompleted({ subagentId: spawned.agentId, resultSummary: summary, usage }),
      ).catch(onUnexpectedError);
    };
    const fail = (error: unknown): void => {
      if (terminal) return;
      terminal = true;
      const reason: unknown = controller.signal.aborted ? controller.signal.reason : error;
      if (isUserCancellation(reason)) {
        void this.dispatcher.dispatch(new SubagentCancelled({ subagentId: spawned.agentId })).catch(onUnexpectedError);
        return;
      }
      void this.dispatcher.dispatch(
        new SubagentFailed({
          subagentId: spawned.agentId,
          error: error instanceof Error ? error.message : String(error),
        }),
      ).catch(onUnexpectedError);
    };
    try {
      this.log.debug('draft.review.start', {
        kind: request.kind,
        agentId: spawned.agentId,
        draftSha256: request.draftSha256,
      });
      startTurn();
      const run = await this.subagents.run(
        handle.accessor.get(IAgentScopeContext).agentContext,
        { kind: 'prompt', prompt: spawned.promptText, helper: DRAFT_REVIEW_AGENT_HELPER },
        { signal: controller.signal },
      );
      const completion = await run.completion;
      let usage = completion.usage;
      let verdict: DraftReviewVerdict;
      try {
        verdict = parseDraftVerdict(completion.summary);
      } catch (error) {
        startTurn();
        const repair = await this.subagents.run(
          handle.accessor.get(IAgentScopeContext).agentContext,
          {
            kind: 'prompt',
            prompt: [
              'Your previous answer was not valid JSON. Return ONLY the JSON object specified earlier, with no prose and no markdown fence.',
              'Previous answer:',
              completion.summary.slice(0, 4000),
            ].join('\n'),
            helper: DRAFT_REVIEW_AGENT_HELPER,
          },
          { signal: controller.signal },
        );
        const repaired = await repair.completion;
        usage = repaired.usage;
        try {
          verdict = parseDraftVerdict(repaired.summary);
        } catch {
          throw error;
        }
      }
      this.log.debug('draft.review.result', {
        kind: request.kind,
        ok: verdict.ok,
        findings: verdict.findings.length,
      });
      complete(verdict.summary, usage);
      return verdict;
    } catch (error) {
      fail(error);
      throw error;
    } finally {
      clearTimeout(timer);
      request.signal?.removeEventListener('abort', onExternalAbort);
      try {
        if (this.lifecycle.removeById !== undefined) {
          await this.lifecycle.removeById(spawned.agentId);
        } else {
          const target = this.lifecycle.get?.(spawned.agentId);
          if (target !== undefined) await this.lifecycle.remove?.(target);
        }
      } catch (error) {
        this.log.warn('draftReview.cleanupFailed', { agentId: spawned.agentId, error });
      }
    }
  }

  private async precheckDraftGrounding(
    userRequest: string,
    draft: string,
  ): Promise<number | undefined> {
    const runtime = getInProcessEdgeNativeRuntime();
    if (runtime === undefined || userRequest.trim().length === 0 || draft.trim().length === 0) {
      return undefined;
    }
    try {
      await runtime.ensureGpuStarted();
      const result = await runtime.gpuDecideNoul(
        `Document:\nUser request: ${userRequest}\n\nClaim:\nDraft spec/plan:\n${draft}`,
        'Does this summary contain a hallucination not supported by the document?',
        { debias: true },
      );
      const prob = result.probs[1] ?? 0;
      this.log.debug('draft.review.edge_precheck', { prob });
      return prob >= DRAFT_REVIEW_PRECHECK_THRESHOLD ? prob : undefined;
    } catch {
      return undefined;
    }
  }

  private userRequestSinceSpecStart(): string {
    const messages = this.context
      .get()
      .filter((message) => message.role === 'user' && message.origin?.kind !== 'injection');
    const start = this.spec.draftReviewUserRequestStart?.() ?? 0;
    const texts = messages
      .slice(start)
      .map((message) =>
        message.content
          .filter((part) => part.type === 'text')
          .map((part) => part.text)
          .join(' '),
      )
      .filter((text) => text.length > 0);
    const joined = texts.join('\n\n');
    return joined.length <= MAX_USER_REQUEST_CHARS
      ? joined
      : joined.slice(joined.length - MAX_USER_REQUEST_CHARS);
  }
}

function parseDraftVerdict(text: string): DraftReviewVerdict {
  const trimmed = text.trim();
  const fence = /```(?:json)?\s*\n?([\s\S]*?)\n?```/.exec(trimmed);
  const start = trimmed.indexOf('{');
  const end = trimmed.lastIndexOf('}');
  const candidates = [
    trimmed,
    fence?.[1]?.trim(),
    start >= 0 && end > start ? trimmed.slice(start, end + 1) : undefined,
  ].filter((candidate): candidate is string => candidate !== undefined && candidate.length > 0);
  for (const candidate of candidates) {
    try {
      const parsed: unknown = JSON.parse(candidate);
      const verdict = normalizeVerdict(parsed);
      if (verdict !== undefined) return verdict;
    } catch (error) {
      if (!(error instanceof SyntaxError)) throw error;
    }
  }
  throw new Error(`Draft reviewer returned no valid JSON verdict: ${trimmed.slice(0, 200)}`);
}

function normalizeVerdict(value: unknown): DraftReviewVerdict | undefined {
  if (value === null || typeof value !== 'object') return undefined;
  const record = value as Record<string, unknown>;
  if (typeof record['ok'] !== 'boolean' || typeof record['summary'] !== 'string') return undefined;
  const findings = normalizeFindings(record['findings']);
  const checked = normalizeChecked(record['checked']);
  if (findings === undefined || checked === undefined) return undefined;
  return {
    ok: record['ok'] && findings.every((finding) => finding.severity !== 'blocking'),
    summary: record['summary'],
    findings,
    checked,
  };
}

function normalizeFindings(value: unknown): readonly DraftReviewFinding[] | undefined {
  if (value === undefined) return [];
  if (!Array.isArray(value)) return undefined;
  const findings: DraftReviewFinding[] = [];
  for (const item of value) {
    if (item === null || typeof item !== 'object') return undefined;
    const record = item as Record<string, unknown>;
    const severity = record['severity'];
    const area = record['area'];
    const finding = record['finding'];
    const requiredFix = record['requiredFix'];
    if (
      typeof severity !== 'string' ||
      !SEVERITIES.has(severity as DraftReviewSeverity) ||
      typeof area !== 'string' ||
      area.trim().length === 0 ||
      typeof finding !== 'string' ||
      finding.trim().length === 0
    ) {
      return undefined;
    }
    findings.push({
      severity: severity as DraftReviewSeverity,
      area: (AREAS.has(area as DraftReviewArea) ? area : 'scope') as DraftReviewArea,
      finding,
      requiredFix:
        typeof requiredFix === 'string' && requiredFix.trim().length > 0
          ? requiredFix
          : 'Address this finding before approval.',
    });
  }
  return findings;
}

function normalizeChecked(value: unknown): readonly string[] | undefined {
  if (value === undefined) return [];
  if (!Array.isArray(value)) return undefined;
  return value.filter((item): item is string => typeof item === 'string');
}

