import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { mkdirSync } from 'node:fs';
import { dirname, isAbsolute, resolve } from 'node:path';

import {
  COMPLETION_GUARD_ENABLED_ENV,
  COMPLETION_GUARD_MODE_ENV,
  CompletionGuardConfigSchema,
  CompletionGuardModeSchema,
  completionGuardFromToml,
  exportPreferencePairs,
  loadPersistedStateSync,
  preferencePairsToJsonl,
  resolveStateFilePath,
  type CompletionGuardConfig,
  type GuardAuditEvent,
} from '@moonshot-ai/agent-core-v2';
import { parse as parseToml } from 'smol-toml';

import type { DoctorDeps } from './doctor';

export interface DoctorGuardOptions {
  readonly configPath?: string;
  readonly exportDataset?: string;
  readonly json?: boolean;
}

export interface DoctorGuardReport {
  readonly configPath: string;
  readonly enabled: boolean;
  readonly mode: string;
  readonly injectHostVerifyResult: boolean;
  readonly proactiveCheckpoints: boolean;
  readonly rehydrateAfterCompaction: boolean;
  readonly auditLog: string | undefined;
  readonly stateFile: string | undefined;
  readonly downgradedModels: readonly string[];
  readonly prefillDisabledModels: readonly string[];
  readonly ledgers: readonly {
    readonly scope: string;
    readonly items: number;
    readonly done: number;
    readonly quarantined: number;
    readonly unverifiedFiles: number;
    readonly unverifiedLines: number;
    readonly remainingCount: number | undefined;
    readonly activeItemId: string | undefined;
  }[];
  readonly auditEventCounts: Readonly<Record<string, number>>;
  readonly datasetPairCount: number;
  readonly avgRewardDeltaRemaining: number | undefined;
  readonly exportedDatasetPath: string | undefined;
  readonly warnings: readonly string[];
}

function parseBoolEnv(raw: string | undefined): boolean | undefined {
  if (raw === undefined) return undefined;
  const lower = raw.trim().toLowerCase();
  if (lower === '1' || lower === 'true' || lower === 'yes' || lower === 'on') return true;
  if (lower === '0' || lower === 'false' || lower === 'no' || lower === 'off') return false;
  return undefined;
}

function resolvePath(cwd: string, input: string): string {
  return isAbsolute(input) ? input : resolve(cwd, input);
}

function readGuardConfig(
  configPath: string,
  fileExists: (path: string) => boolean,
  getEnv: (name: string) => string | undefined,
): { readonly config: CompletionGuardConfig | undefined; readonly warnings: string[] } {
  const warnings: string[] = [];
  let fileConfig: CompletionGuardConfig | undefined;

  if (fileExists(configPath)) {
    try {
      const parsed = parseToml(readFileSync(configPath, 'utf8')) as Record<string, unknown>;
      const rawSection = parsed['completion_guard'];
      if (rawSection !== undefined) {
        const camel = completionGuardFromToml(rawSection);
        const result = CompletionGuardConfigSchema.safeParse(camel);
        if (result.success) {
          fileConfig = result.data;
        } else {
          warnings.push(
            `Invalid [completion_guard] in ${configPath}: ${result.error.issues.map((i) => `${i.path.join('.') || '<root>'}: ${i.message}`).join('; ')}`,
          );
        }
      }
    } catch (error) {
      warnings.push(
        `Failed to read ${configPath}: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }

  const envEnabled = parseBoolEnv(getEnv(COMPLETION_GUARD_ENABLED_ENV));
  const envModeRaw = getEnv(COMPLETION_GUARD_MODE_ENV);
  const envModeParsed =
    envModeRaw === undefined
      ? undefined
      : CompletionGuardModeSchema.safeParse(envModeRaw.trim().toLowerCase());
  const envMode = envModeParsed?.success === true ? envModeParsed.data : undefined;

  if (fileConfig === undefined && envEnabled === undefined && envMode === undefined) {
    return { config: undefined, warnings };
  }

  return {
    config: {
      ...fileConfig,
      ...(envEnabled === undefined ? {} : { enabled: envEnabled }),
      ...(envMode === undefined ? {} : { mode: envMode }),
    },
    warnings,
  };
}

function readAuditEvents(auditLog: string | undefined, warnings: string[]): GuardAuditEvent[] {
  if (auditLog === undefined || !existsSync(auditLog)) return [];
  try {
    const raw = readFileSync(auditLog, 'utf8');
    const events: GuardAuditEvent[] = [];
    for (const line of raw.split(/\r?\n/)) {
      if (line.trim().length === 0) continue;
      try {
        events.push(JSON.parse(line) as GuardAuditEvent);
      } catch {
        // Skip partial/corrupt trailing line safely.
      }
    }
    return events;
  } catch (error) {
    warnings.push(
      `Failed to read audit log ${auditLog}: ${error instanceof Error ? error.message : String(error)}`,
    );
    return [];
  }
}

export async function inspectCompletionGuard(
  deps: Pick<DoctorDeps, 'cwd' | 'defaultConfigPath' | 'fileExists'>,
  options: DoctorGuardOptions,
  getEnv: (name: string) => string | undefined = (name) => process.env[name],
): Promise<DoctorGuardReport> {
  const cwd = deps.cwd();
  const fileExists = deps.fileExists ?? existsSync;
  const configPath =
    options.configPath === undefined
      ? await deps.defaultConfigPath()
      : resolvePath(cwd, options.configPath);

  const { config, warnings } = readGuardConfig(configPath, fileExists, getEnv);
  const enabled = config?.enabled === true;
  const mode = config?.mode ?? (enabled ? 'thinking_and_msg' : 'off');
  const stateFile = resolveStateFilePath(config?.stateFile, config?.auditLog);
  const persisted =
    stateFile !== undefined && existsSync(stateFile)
      ? loadPersistedStateSync(stateFile, (error) => {
          warnings.push(
            `Failed to read guard state ${stateFile}: ${error instanceof Error ? error.message : String(error)}`,
          );
        })
      : undefined;

  const ledgers = Object.entries(persisted?.ledgerByScope ?? {}).map(([scope, snap]) => ({
    scope,
    items: snap.items.length,
    done: snap.items.filter((i) => i.status === 'done').length,
    quarantined: snap.items.filter((i) => i.status === 'quarantined').length,
    unverifiedFiles: snap.unverifiedFiles.length,
    unverifiedLines: snap.unverifiedLines,
    remainingCount: snap.remainingCount,
    activeItemId: snap.activeItemId,
  }));

  const events = readAuditEvents(config?.auditLog, warnings);
  const auditEventCounts: Record<string, number> = {};
  for (const ev of events) {
    auditEventCounts[ev.kind] = (auditEventCounts[ev.kind] ?? 0) + 1;
  }

  const pairs = exportPreferencePairs(events);
  const deltaRewards = pairs
    .filter((p) => p.rewardSource === 'delta_remaining' && p.reward !== undefined)
    .map((p) => p.reward!);
  const avgRewardDeltaRemaining =
    deltaRewards.length > 0
      ? Number((deltaRewards.reduce((acc, v) => acc + v, 0) / deltaRewards.length).toFixed(3))
      : undefined;

  let exportedDatasetPath: string | undefined;
  if (options.exportDataset !== undefined) {
    const outPath = resolvePath(cwd, options.exportDataset);
    mkdirSync(dirname(outPath), { recursive: true });
    writeFileSync(outPath, preferencePairsToJsonl(pairs), 'utf8');
    exportedDatasetPath = outPath;
  }

  return {
    configPath,
    enabled,
    mode,
    injectHostVerifyResult: config?.injectHostVerifyResult ?? true,
    proactiveCheckpoints: config?.proactiveCheckpoints ?? true,
    rehydrateAfterCompaction: config?.rehydrateAfterCompaction ?? true,
    auditLog: config?.auditLog,
    stateFile,
    downgradedModels: persisted?.downgradedModels ?? [],
    prefillDisabledModels: persisted?.prefillDisabledModels ?? [],
    ledgers,
    auditEventCounts,
    datasetPairCount: pairs.length,
    avgRewardDeltaRemaining,
    exportedDatasetPath,
    warnings,
  };
}

export function formatDoctorGuardReport(report: DoctorGuardReport): string {
  const lines: string[] = [
    'completion_guard diagnostics',
    `  config: ${report.configPath}`,
    `  enabled: ${String(report.enabled)}  mode: ${report.mode}`,
    `  host_verify: ${String(report.injectHostVerifyResult)}  proactive: ${String(report.proactiveCheckpoints)}  rehydrate: ${String(report.rehydrateAfterCompaction)}`,
    `  audit_log: ${report.auditLog ?? '(none)'}`,
    `  state_file: ${report.stateFile ?? '(none)'}`,
    `  downgraded_models: ${report.downgradedModels.length > 0 ? report.downgradedModels.join(', ') : '(none)'}`,
    `  prefill_disabled_models: ${report.prefillDisabledModels.length > 0 ? report.prefillDisabledModels.join(', ') : '(none)'}`,
  ];
  if (report.ledgers.length > 0) {
    lines.push('  ledgers:');
    for (const l of report.ledgers) {
      lines.push(
        `    - ${l.scope}: items=${l.items} done=${l.done} quarantined=${l.quarantined} unverified=${l.unverifiedFiles}/${l.unverifiedLines}L remaining=${l.remainingCount ?? 'n/a'} active=${l.activeItemId ?? 'none'}`,
      );
    }
  }
  const counts = Object.entries(report.auditEventCounts);
  if (counts.length > 0) {
    lines.push(`  audit_events: ${counts.map(([k, v]) => `${k}=${v}`).join(' ')}`);
  }
  lines.push(
    `  dataset_pairs: ${report.datasetPairCount}${report.avgRewardDeltaRemaining === undefined ? '' : `  avg_reward=${report.avgRewardDeltaRemaining}`}`,
  );
  if (report.exportedDatasetPath !== undefined) {
    lines.push(`  exported_dataset: ${report.exportedDatasetPath}`);
  }
  for (const w of report.warnings) {
    lines.push(`  WARNING: ${w}`);
  }
  return `${lines.join('\n')}\n`;
}

export async function handleDoctorGuard(
  deps: DoctorDeps,
  options: DoctorGuardOptions,
): Promise<number> {
  const report = await inspectCompletionGuard(deps, options);
  deps.stdout.write(
    options.json === true ? `${JSON.stringify(report, null, 2)}\n` : formatDoctorGuardReport(report),
  );
  return report.warnings.length > 0 ? 1 : 0;
}

export async function runDoctorGuardCli(
  options: DoctorGuardOptions,
  deps?: Partial<DoctorDeps>,
): Promise<void> {
  const { resolveConfigPath } = await import('@moonshot-ai/kimi-code-sdk/lite');
  const resolved: DoctorDeps = {
    cwd: deps?.cwd ?? (() => process.cwd()),
    defaultConfigPath: deps?.defaultConfigPath ?? (() => resolveConfigPath({})),
    defaultTuiConfigPath: deps?.defaultTuiConfigPath ?? (() => ''),
    stdout: deps?.stdout ?? process.stdout,
    stderr: deps?.stderr ?? process.stderr,
    exit: deps?.exit ?? ((code) => process.exit(code)),
    fileExists: deps?.fileExists ?? existsSync,
  };
  const code = await handleDoctorGuard(resolved, options);
  if (code !== 0) resolved.exit(code);
}
