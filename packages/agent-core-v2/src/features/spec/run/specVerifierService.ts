import { createHash } from 'node:crypto';

import { join } from 'pathe';

import { Disposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import { IConfigService } from '#/app/config/config';
import { resolveSpecRunConfig } from '#/features/spec/configSection';
import { IGitService } from '#/app/git/git';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';

import {
  type ISpecVerifierService,
  type SpecVerificationCheck,
  type SpecVerificationItem,
  type SpecVerificationRequest,
  type SpecVerificationResult,
  type SpecVerificationStatus,
} from './specVerifier';
import { buildSpecVerificationPrompt } from './specVerificationPrompt';
import { isSpecVerifierCommandAllowed } from './specVerifierCommandGuard';
import { attachTaskDataFlow } from './specVerifierDataFlow';

interface RawVerdict {
  readonly ok: boolean;
  readonly reason: string;
  readonly impossible?: boolean;
  readonly specDefect?: boolean;
  readonly requirements: readonly SpecVerificationItem[];
  readonly tasks: readonly SpecVerificationItem[];
  readonly checks: readonly SpecVerificationCheck[];
  readonly unverifiable: readonly string[];
}

export class SpecVerifierService extends Disposable implements ISpecVerifierService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @ISessionSubagentService private readonly subagents: ISessionSubagentService,
    @IAgentLifecycleService private readonly lifecycle: IAgentLifecycleService,
    @IAgentScopeContext private readonly scope: IAgentScopeContext,
    @IConfigService private readonly config: IConfigService,
    @IGitService private readonly git: IGitService,
    @ISessionWorkspaceContext private readonly workspace: ISessionWorkspaceContext,
    @ILogService private readonly log: ILogService,
    @IHostFileSystem private readonly hostFs: IHostFileSystem,
  ) {
    super();
  }

  async verify(request: SpecVerificationRequest): Promise<SpecVerificationResult> {
    const callerAgentId = this.scope.agentId;
    const plan = await this.subagents.planSpawn({
      callerAgentId,
      profileName: 'spec-verifier',
    });
    const prompt = buildSpecVerificationPrompt({
      spec: request.spec,
      round: request.round,
      acceptanceReport: request.acceptanceReport,
      requirementIds: idsFromMarkdown(request.spec.files['requirements.md'] ?? '', 'R'),
      taskIds: idsFromMarkdown(request.spec.files['tasks.md'] ?? '', 'T'),
    });
    const spawned = await this.subagents.spawn({
      callerAgentId,
      plan,
      prompt,
      labels: { spec_verifier: request.spec.id },
    });
    const handle = this.lifecycle.handleOf(spawned.agentId);
    if (handle === undefined) {
      throw new Error(`Spec verifier agent "${spawned.agentId}" was not created`);
    }
    handle.accessor.get(IAgentPermissionModeService).setMode('auto');
    const commandGuard = handle.accessor.get(IAgentToolExecutorService).registerHook({
      starting: (context) => {
        const name = context.call.name;
        if (name !== 'Bash' && name !== 'PowerShell') return;
        const command = shellCommandOf(context.args);
        if (command === undefined) {
          return rejectToolCall(context, {
            isError: true,
            output: 'Verifier shell command could not be verified against the allowlist.',
          });
        }
        const decision = isSpecVerifierCommandAllowed(command, this.workspace.workDir);
        if (!decision.allowed) {
          return rejectToolCall(context, {
            isError: true,
            output: `Verifier command rejected: ${decision.reason ?? 'not allowed'}`,
          });
        }
        return;
      },
    });
    const controller = new AbortController();
    const timeoutMs = resolveSpecRunConfig(this.config).verifierTimeoutMs;
    const timer = setTimeout(() => {
      controller.abort(new Error('spec verification timed out'));
    }, timeoutMs);
    const signal = request.signal;
    const onExternalAbort = (): void => {
      controller.abort(signal?.reason);
    };
    if (signal !== undefined) {
      if (signal.aborted) controller.abort(signal.reason);
      else signal.addEventListener('abort', onExternalAbort, { once: true });
    }
    const before = await this.workspaceFingerprint(request.spec.id);
    try {
      this.log.debug('spec.verify.start', {
        specId: request.spec.id,
        round: request.round,
        agentId: spawned.agentId,
      });
      const run = await this.subagents.run(
        handle.accessor.get(IAgentScopeContext).agentContext,
        { kind: 'prompt', prompt: spawned.promptText },
        { signal: controller.signal },
      );
      const completion = await run.completion;
      const after = await this.workspaceFingerprint(request.spec.id);
      if (before !== null || after !== null) {
        const changed = changedFingerprintPaths(before, after);
        if (changed.length > 0) {
          throw new Error(
            `verifier modified workspace files: ${changed.slice(0, 20).join(', ')}${changed.length > 20 ? ` (+${String(changed.length - 20)} more)` : ''}`,
          );
        }
      } else {
        this.log.warn('spec.verify.workspace_unchecked', {
          specId: request.spec.id,
          round: request.round,
        });
      }
      let verdict: RawVerdict;
      try {
        verdict = parseVerdict(completion.summary);
      } catch (error) {
        const repair = await this.subagents.run(
          handle.accessor.get(IAgentScopeContext).agentContext,
          {
            kind: 'prompt',
            prompt: [
              'Your previous answer was not valid JSON. Return ONLY the JSON object specified earlier, with no prose and no markdown fence.',
              'Previous answer:',
              completion.summary.slice(0, 4000),
            ].join('\n'),
          },
          { signal: controller.signal },
        );
        const repaired = await repair.completion;
        try {
          verdict = parseVerdict(repaired.summary);
        } catch {
          throw error;
        }
      }
      verdict = withCoverage(verdict, request.spec);
      verdict = {
        ...verdict,
        tasks: attachTaskDataFlow(verdict.tasks, request.spec.files['tasks.md'] ?? ''),
      };
      const result = toResult(verdict, request);
      this.log.debug('spec.verify.result', {
        specId: request.spec.id,
        round: request.round,
        status: result.status,
      });
      return result;
    } finally {
      clearTimeout(timer);
      signal?.removeEventListener('abort', onExternalAbort);
      commandGuard.dispose();
      try {
        if (this.lifecycle.removeById !== undefined) {
          await this.lifecycle.removeById(spawned.agentId);
        } else {
          const target = this.lifecycle.get?.(spawned.agentId);
          if (target !== undefined) await this.lifecycle.remove?.(target);
        }
      } catch (error) {
        this.log.warn('spec.verify.cleanup_failed', {
          agentId: spawned.agentId,
          error: error instanceof Error ? error.message : String(error),
        });
      }
    }
  }

  private async workspaceFingerprint(specId: string): Promise<Map<string, string> | null> {
    const status = await this.git.status(this.workspace.workDir).catch(() => null);
    if (status === null) return null;
    const specPrefix = `specs/${specId}/`;
    const entries = new Map<string, string>();
    for (const [path, value] of Object.entries(status.entries).toSorted(([a], [b]) =>
      a.localeCompare(b),
    )) {
      if (value === 'ignored') continue;
      if (path.startsWith(specPrefix) || path.startsWith('apps/kimi-code/dist-web/')) continue;
      entries.set(
        path,
        `${value}:${await this.fileFingerprint(join(this.workspace.workDir, path))}`,
      );
    }
    return entries;
  }

  private async fileFingerprint(absPath: string): Promise<string> {
    try {
      const stat = await this.hostFs.stat(absPath);
      if (!stat.isFile) return 'non-file';
      const headLimit = 1024 * 1024;
      const bytes =
        stat.size <= 8 * 1024 * 1024
          ? await this.hostFs.readBytes(absPath)
          : await this.hostFs.readBytes(absPath, headLimit);
      return `${String(stat.size)}:${createHash('sha256').update(bytes).digest('hex')}`;
    } catch {
      return 'unreadable';
    }
  }
}

function changedFingerprintPaths(
  before: Map<string, string> | null,
  after: Map<string, string> | null,
): readonly string[] {
  if (before === null || after === null) return ['<unavailable fingerprint>'];
  const changed: string[] = [];
  for (const path of new Set([...before.keys(), ...after.keys()])) {
    if (before.get(path) !== after.get(path)) changed.push(path);
  }
  return changed.toSorted((a, b) => a.localeCompare(b));
}

function shellCommandOf(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null) return undefined;
  const command = (args as Record<string, unknown>)['command'];
  return typeof command === 'string' && command.trim().length > 0 ? command : undefined;
}

function withCoverage(verdict: RawVerdict, spec: SpecVerificationRequest['spec']): RawVerdict {
  const requirementIds = idsFromMarkdown(spec.files['requirements.md'] ?? '', 'R');
  const taskIds = idsFromMarkdown(spec.files['tasks.md'] ?? '', 'T');
  if (requirementIds.length === 0 || taskIds.length === 0) {
    const defects = [
      ...(requirementIds.length === 0 ? ['no requirement ids detected in requirements.md'] : []),
      ...(taskIds.length === 0 ? ['no task ids detected in tasks.md'] : []),
    ];
    const defectText = defects.join('; ');
    const fix = 'add ## R1-style requirement headings and ### T task headings before approval';
    return {
      ...verdict,
      ok: false,
      specDefect: true,
      reason:
        verdict.reason.trim().length > 0
          ? `${verdict.reason} (spec defect: ${defectText}; ${fix})`
          : `spec defect: ${defectText}; ${fix}`,
      unverifiable: [
        ...verdict.unverifiable,
        'no verifiable criteria detected in spec documents',
        ...defects,
      ],
    };
  }
  const missing = [
    ...missingIds(spec.files['requirements.md'] ?? '', 'R', verdict.requirements),
    ...missingIds(spec.files['tasks.md'] ?? '', 'T', verdict.tasks),
  ];
  const undetectable = [
    ...(requirementIds.length === 0 ? ['no requirement ids detected in requirements.md'] : []),
    ...(taskIds.length === 0 ? ['no task ids detected in tasks.md'] : []),
  ];
  if (missing.length === 0 && undetectable.length === 0) return verdict;
  return {
    ...verdict,
    ok: false,
    unverifiable: [
      ...verdict.unverifiable,
      ...missing.map((id) => `verifier did not report ${id}`),
      ...undetectable,
    ],
  };
}

export function idsFromMarkdown(markdown: string, prefix: 'R' | 'T'): readonly string[] {
  const pattern = new RegExp(`^#{2,4}\\s+(${prefix}[0-9][\\w.-]*)\\b`, 'gm');
  return [...markdown.matchAll(pattern)]
    .map((match) => match[1])
    .filter((id): id is string => id !== undefined);
}

export function missingIds(
  markdown: string,
  prefix: 'R' | 'T',
  reported: readonly { readonly id: string }[],
): readonly string[] {
  const expected = idsFromMarkdown(markdown, prefix);
  const seen = new Set(reported.map((item) => normalizeId(item.id)));
  return expected.filter((id) => !seen.has(normalizeId(id)));
}

function normalizeId(id: string): string {
  return id.trim().replace(/[:\s]+$/, '').toLowerCase();
}

function toResult(verdict: RawVerdict, request: SpecVerificationRequest): SpecVerificationResult {
  const items = [...verdict.requirements, ...verdict.tasks];
  const allItemsOk = items.every((item) => item.ok);
  const status: SpecVerificationStatus =
    verdict.specDefect === true
      ? 'spec_defect'
      : verdict.impossible === true
        ? 'impossible'
        : verdict.ok && allItemsOk && verdict.unverifiable.length === 0
          ? 'passed'
          : 'failed';
  const missing = [
    ...items.filter((item) => !item.ok).map((item) => `${item.id}: ${item.missing ?? item.evidence}`),
    ...verdict.unverifiable,
  ];
  return {
    status,
    ok: status === 'passed',
    reason: verdict.reason,
    items,
    checks: verdict.checks,
    unverifiable: verdict.unverifiable,
    report: buildVerificationReport(verdict, request, status, missing),
  };
}

function buildVerificationReport(
  verdict: RawVerdict,
  request: SpecVerificationRequest,
  status: SpecVerificationStatus,
  missing: readonly string[],
): string {
  const lines = [
    `# Spec Verification — Round ${String(request.round)}`,
    '',
    `- spec: ${request.spec.id}`,
    `- status: ${status}`,
    `- reason: ${verdict.reason}`,
    '',
    '## Requirements',
    '',
    '| id | ok | evidence |',
    '| --- | --- | --- |',
  ];
  for (const item of verdict.requirements) {
    lines.push(`| ${item.id} | ${item.ok ? 'yes' : 'no'} | ${escapeCell(item.evidence)} |`);
  }
  lines.push('', '## Tasks', '', '| id | ok | evidence |', '| --- | --- | --- |');
  for (const item of verdict.tasks) {
    lines.push(`| ${item.id} | ${item.ok ? 'yes' : 'no'} | ${escapeCell(item.evidence)} |`);
  }
  lines.push('', '## Commands', '', '| command | exit | summary |', '| --- | --- | --- |');
  for (const check of verdict.checks) {
    lines.push(`| ${escapeCell(check.command)} | ${String(check.exitCode)} | ${escapeCell(check.summary)} |`);
  }
  lines.push('', '## Missing', '');
  if (missing.length === 0) lines.push('(none)');
  else for (const item of missing) lines.push(`- ${item}`);
  lines.push('', '## Implementer report', '', '<untrusted_acceptance_report>', request.acceptanceReport, '</untrusted_acceptance_report>');
  return `${lines.join('\n')}\n`;
}

function escapeCell(text: string): string {
  return text.replaceAll('|', '\\|').replaceAll('\n', ' ');
}

function parseVerdict(text: string): RawVerdict {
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
  throw new Error(`Spec verifier returned no valid JSON verdict: ${trimmed.slice(0, 200)}`);
}

function normalizeVerdict(value: unknown): RawVerdict | undefined {
  if (value === null || typeof value !== 'object') return undefined;
  const record = value as Record<string, unknown>;
  if (typeof record['ok'] !== 'boolean' || typeof record['reason'] !== 'string') return undefined;
  const requirements = normalizeItems(record['requirements'], 'requirement');
  const tasks = normalizeItems(record['tasks'], 'task');
  const checks = normalizeChecks(record['checks']);
  const unverifiable = normalizeStrings(record['unverifiable']);
  if (requirements === undefined || tasks === undefined || checks === undefined || unverifiable === undefined) {
    return undefined;
  }
  return {
    ok: record['ok'],
    reason: record['reason'],
    impossible: record['impossible'] === true,
    specDefect: record['specDefect'] === true,
    requirements,
    tasks,
    checks,
    unverifiable,
  };
}

function normalizeItems(value: unknown, kind: 'requirement' | 'task'): readonly SpecVerificationItem[] | undefined {
  if (!Array.isArray(value)) return undefined;
  const items: SpecVerificationItem[] = [];
  for (const entry of value) {
    if (entry === null || typeof entry !== 'object') return undefined;
    const record = entry as Record<string, unknown>;
    if (
      typeof record['id'] !== 'string' ||
      record['id'].trim().length === 0 ||
      typeof record['ok'] !== 'boolean' ||
      typeof record['evidence'] !== 'string' ||
      record['evidence'].trim().length === 0
    ) {
      return undefined;
    }
    items.push({
      id: record['id'],
      kind,
      ok: record['ok'],
      evidence: record['evidence'],
      missing: typeof record['missing'] === 'string' ? record['missing'] : undefined,
      dataFlow: typeof record['dataFlow'] === 'string' ? record['dataFlow'] : undefined,
      trace: record['trace'],
      command: typeof record['command'] === 'string' ? record['command'] : undefined,
      exitCode: typeof record['exitCode'] === 'number' && Number.isInteger(record['exitCode'])
        ? record['exitCode']
        : undefined,
      fileLine: typeof record['fileLine'] === 'string' ? record['fileLine'] : undefined,
    });
  }
  return items;
}

function normalizeChecks(value: unknown): readonly SpecVerificationCheck[] | undefined {
  if (value === undefined) return [];
  if (!Array.isArray(value)) return undefined;
  const checks: SpecVerificationCheck[] = [];
  for (const entry of value) {
    if (entry === null || typeof entry !== 'object') return undefined;
    const record = entry as Record<string, unknown>;
    if (
      typeof record['command'] !== 'string' ||
      typeof record['exitCode'] !== 'number' ||
      typeof record['summary'] !== 'string'
    ) {
      return undefined;
    }
    checks.push({
      command: record['command'],
      exitCode: record['exitCode'],
      summary: record['summary'],
      taskId: typeof record['taskId'] === 'string' ? record['taskId'] : undefined,
    });
  }
  return checks;
}

function normalizeStrings(value: unknown): readonly string[] | undefined {
  if (value === undefined) return [];
  if (!Array.isArray(value)) return undefined;
  return value.filter((item): item is string => typeof item === 'string');
}