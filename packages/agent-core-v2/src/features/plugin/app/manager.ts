import { randomUUID } from 'node:crypto';
import { cp, lstat, mkdir, mkdtemp, readdir, realpath, rename, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';

import type { ILogger } from '#/_base/log/log';
import type { PluginNodeRunner } from '#/app/bootstrap/bootstrap';
import { ManagedPolicyErrors } from '#/app/managedPolicy/errors';
import {
  blockedErrorMessage,
  isPluginAllowedByPolicy,
  type ManagedPluginDescriptor,
  type ManagedPluginsPolicy,
} from '#/app/managedPolicy/managedPolicy';
import { BugIndicatingError, Error2, ErrorCodes, PluginErrors, toErrorMessage } from '#/errors';
import type { HookDef } from '#/features/externalHooks/internal/types';
import { discoverFileSkills } from '#/features/skill/catalog/fileSkillDiscovery';
import type { SkillDiscoveryResult } from '#/features/skill/catalog/skillDiscovery';
import type { SkillRoot } from '#/features/skill/catalog/types';
import type { McpServerConfig } from '#/mcpCore/config-schema';

import {
  assertValidZipBuffer,
  downloadZip,
  extractZip,
  hasZipMagicBytes,
  looksLikeHtmlPayload,
} from './archive';
import { PluginAvailabilityStore } from './availability';
import { loadPluginCommand } from './commands';
import {
  checkoutGitSource,
  deriveSshFallbackRepoUrl,
  resolveRemoteGitBranchSha,
} from './git-resolver';
import { resolveGithubCommitSha, resolveGithubSource } from './github-resolver';
import { parseManifest, type ParsedManifestResult } from './manifest';
import { KIMI_NODE_FALLBACK_SUBCOMMAND } from './nodeFallback';
import { PluginPackageCache } from './packageCache';
import { isBareGitRepoCandidateUrl, resolveInstallSource, type ResolvedSource } from './source';
import { readInstalled, writeInstalled, type InstalledRecord } from './store';
import { discoverSubdirectoryPlugins } from './subpath';
import {
  type PluginAgentRoot,
  normalizePluginId,
  type EnabledPluginSessionStart,
  type EnabledPluginSystemPrompt,
  type PluginCapabilities,
  type PluginCapabilityState,
  type PluginCommandDef,
  type PluginGitMetadata,
  type PluginGithubMetadata,
  type PluginInfo,
  type PluginInterface,
  type PluginMcpServerEntry,
  type PluginMcpServerInfo,
  type PluginOrigin,
  type PluginSkillInfo,
  type PluginRecord,
  type PluginSource,
  type PluginSummary,
  type PluginUpdateStatus,
  type ReloadSummary,
} from './types';

export interface PluginManagerOptions {
  readonly kimiHomeDir: string;
  readonly discoverSkills?: (roots: readonly SkillRoot[]) => Promise<SkillDiscoveryResult>;
  readonly client?: 'desktop' | 'cli';
  readonly platform?: NodeJS.Platform;
  readonly availability?: PluginAvailabilityStore;
  readonly log?: ILogger;
  readonly pluginNodeRunner?: PluginNodeRunner;
  readonly managedPlugins?: () => readonly ManagedPluginDescriptor[];
  readonly pluginsPolicy?: () => ManagedPluginsPolicy;
}

export interface PluginInspectionOptions {
  readonly expectedSha256?: string;
  readonly expectedPluginId: string;
  readonly locale?: string;
  readonly fetchImpl?: typeof fetch;
}

export interface PluginInstallOptions {
  readonly expectedSha256?: string;
  readonly expectedPluginId?: string;
  readonly origin?: PluginOrigin;
  readonly catalogId?: string;
  readonly marketplaceSource?: string;
  readonly migrateFrom?: string;
  readonly requiredSkill?: string;
  readonly fetchImpl?: typeof fetch;
}

export interface PluginInspectionOptions {
  readonly expectedSha256?: string;
  readonly expectedPluginId: string;
  readonly locale?: string;
  readonly fetchImpl?: typeof fetch;
}

interface ManagedPluginCopy {
  readonly root: string;
  readonly previousRoot?: string;
}

interface RequiredPluginSkill {
  readonly pluginId: string;
  readonly name: string;
}

export interface PluginInstallReloadResult {
  readonly record: PluginRecord;
  readonly summary: ReloadSummary;
}

type PluginInspection = Pick<
  PluginRecord,
  'id' | 'capabilities' | 'manifest' | 'interfaceLocales' | 'skills'
>;

const INSPECTION_CACHE_LIMIT = 20;

const PRESERVED_PLUGIN_DATA_FILES: readonly string[] = ['watchlist.json'];

export class PluginManager {
  private readonly kimiHomeDir: string;
  private readonly discoverSkills: (roots: readonly SkillRoot[]) => Promise<SkillDiscoveryResult>;
  private readonly client: 'desktop' | 'cli';
  private readonly platform: NodeJS.Platform;
  private readonly availability: PluginAvailabilityStore;
  private readonly log: ILogger | undefined;
  private readonly pluginNodeRunner: PluginNodeRunner | undefined;
  private readonly managedPlugins: () => readonly ManagedPluginDescriptor[];
  private readonly pluginsPolicy: () => ManagedPluginsPolicy;
  private readonly packages: PluginPackageCache;
  private readonly inspections = new Map<string, PluginInspection>();
  private readonly inspectionLoads = new Map<string, Promise<PluginInspection>>();
  private userRecords = new Map<string, PluginRecord>();
  private managedRecords = new Map<string, PluginRecord>();

  constructor(options: PluginManagerOptions) {
    this.kimiHomeDir = options.kimiHomeDir;
    this.discoverSkills = options.discoverSkills ?? discoverFileSkills;
    this.client = options.client ?? 'cli';
    this.platform = options.platform ?? process.platform;
    this.availability = options.availability ?? new PluginAvailabilityStore(options.kimiHomeDir);
    this.log = options.log;
    this.managedPlugins = options.managedPlugins ?? (() => []);
    this.pluginsPolicy = options.pluginsPolicy ?? (() => ({}));
    this.packages = new PluginPackageCache(options.kimiHomeDir);
    this.pluginNodeRunner =
      options.pluginNodeRunner ??
      (isKimiNativeBinary()
        ? { command: process.execPath, args: [KIMI_NODE_FALLBACK_SUBCOMMAND] }
        : undefined);
  }

  async load(): Promise<void> {
    await this.availability.refresh();
    const [file, managed] = await Promise.all([
      readInstalled(this.kimiHomeDir),
      this.loadManagedRecords(),
    ]);
    const materialized = await Promise.all(
      file.plugins.map(async (entry) => [entry.id, await this.materialize(entry)] as const),
    );
    const next = new Map<string, PluginRecord>(materialized);
    this.userRecords = next;
    this.managedRecords = managed;
  }

  private recordAvailable(record: PluginRecord): boolean {
    return this.availability.supports(record, this.client, this.platform);
  }

  private recordAllowed(record: PluginRecord): boolean {
    return isPluginAllowedByPolicy(this.pluginsPolicy(), record.id, record.managed === true);
  }

  private requireAvailable(record: PluginRecord): void {
    if (!this.recordAvailable(record)) throw pluginNotFound(record.id);
  }

  private assertMutablePlugin(id: string): void {
    const key = normalizePluginId(id);
    if (this.managedPlugins().some((descriptor) => descriptor.id === key)) {
      throw new Error2(
        ManagedPolicyErrors.codes.MANAGED_POLICY_BLOCKED,
        blockedErrorMessage(`plugin "${key}" is managed by your organization`),
        { details: { id: key } },
      );
    }
    if (!isPluginAllowedByPolicy(this.pluginsPolicy(), key, false)) {
      throw new Error2(
        ManagedPolicyErrors.codes.MANAGED_POLICY_BLOCKED,
        blockedErrorMessage(`plugin "${key}" is not allowed`),
        { details: { id: key } },
      );
    }
  }

  private activeRecords(): Map<string, PluginRecord> {
    const merged = new Map<string, PluginRecord>();
    for (const [id, record] of this.managedRecords) {
      if (this.recordAllowed(record) && this.recordAvailable(record)) merged.set(id, record);
    }
    for (const [id, record] of this.userRecords) {
      if (merged.has(id)) continue;
      if (!this.recordAllowed(record) || !this.recordAvailable(record)) continue;
      merged.set(id, record);
    }
    return merged;
  }

  private async loadManagedRecords(): Promise<Map<string, PluginRecord>> {
    const next = new Map<string, PluginRecord>();
    for (const descriptor of this.managedPlugins()) {
      const parsed = await parseManifest(descriptor.root);
      if (parsed.manifest === undefined || parsed.diagnostics.some((d) => d.severity === 'error')) {
        const message =
          parsed.diagnostics.find((d) => d.severity === 'error')?.message ?? 'no manifest';
        throw new Error2(
          ManagedPolicyErrors.codes.MANAGED_POLICY_INVALID,
          `Invalid managed plugin at ${descriptor.root}: ${message}`,
          { details: { path: descriptor.manifestPath } },
        );
      }
      const stats = await stat(descriptor.manifestPath).catch(() => { return; });
      const record = await recordFrom({
        id: descriptor.id,
        root: descriptor.root,
        enabled: true,
        installedAt: stats?.mtime.toISOString() ?? new Date(0).toISOString(),
        source: 'local-path',
        origin: 'custom',
        managed: true,
        parsed,
        discoverSkills: this.discoverSkills,
      });
      next.set(record.id, record);
    }
    return next;
  }

  list(): readonly PluginRecord[] {
    return [...this.activeRecords().values()].toSorted((a, b) => a.id.localeCompare(b.id));
  }

  get(id: string): PluginRecord | undefined {
    return this.activeRecords().get(normalizePluginId(id));
  }

  async install(source: string, options: PluginInstallOptions = {}): Promise<PluginRecord> {
    return this.installInternal(source, options, false);
  }

  async installAndReload(
    source: string,
    options: PluginInstallOptions = {},
  ): Promise<PluginInstallReloadResult> {
    return this.installInternal(source, options, true);
  }

  private async installInternal(
    source: string,
    options: PluginInstallOptions,
    reloadAfterInstall: false,
  ): Promise<PluginRecord>;
  private async installInternal(
    source: string,
    options: PluginInstallOptions,
    reloadAfterInstall: true,
  ): Promise<PluginInstallReloadResult>;
  private async installInternal(
    source: string,
    options: PluginInstallOptions,
    reloadAfterInstall: boolean,
  ): Promise<PluginRecord | PluginInstallReloadResult> {
    const resolved = resolveInstallSource(source);
    const migrateFrom =
      options.migrateFrom === undefined ? undefined : normalizePluginId(options.migrateFrom);
    if (migrateFrom !== undefined) this.assertMutablePlugin(migrateFrom);
    const legacy = migrateFrom === undefined ? undefined : this.userRecords.get(migrateFrom);
    if (options.expectedSha256 !== undefined && resolved.kind !== 'zip-url') {
      throw new Error2(
        ErrorCodes.VALIDATION_FAILED,
        'Marketplace plugin installation requires an HTTP(S) ZIP source',
        { details: { source } },
      );
    }

    const cleanupDirs: string[] = [];
    let managedCopy: ManagedPluginCopy | undefined;
    const previousRecords = this.userRecords;
    let persisted = false;

    try {
      const acquired = await this.acquirePluginSource(resolved, source, options, cleanupDirs);
      const { sourceRoot, originalSource, sourceType, github, git } = acquired;

      const parsed = await parseManifest(sourceRoot);
      if (parsed.manifest === undefined) {
        const msg = await formatMissingOrInvalidManifestReason({
          parsed,
          sourceRoot,
          originalSource,
          sourceType,
          github,
          git,
        });
        throw new Error2(
          ErrorCodes.PLUGIN_LOAD_FAILED,
          sourceType === 'local-path'
            ? `Cannot install plugin at ${sourceRoot}: ${msg}`
            : `Cannot install plugin from ${originalSource}: ${msg}`,
          { details: { sourceType } },
        );
      }
      if (
        options.expectedPluginId !== undefined &&
        normalizePluginId(parsed.manifest.name) !== normalizePluginId(options.expectedPluginId)
      ) {
        throw new Error2(
          ErrorCodes.PLUGIN_LOAD_FAILED,
          `Plugin manifest ID mismatch: expected "${options.expectedPluginId}", got "${parsed.manifest.name}"`,
          {
            details: {
              expectedPluginId: options.expectedPluginId,
              actualPluginId: parsed.manifest.name,
            },
          },
        );
      }

      const id = normalizePluginId(parsed.manifest.name);
      if (migrateFrom === id) {
        throw new Error2(
          ErrorCodes.VALIDATION_FAILED,
          `Plugin migration source and target must differ (both are "${id}")`,
          { details: { migrateFrom, pluginId: id } },
        );
      }
      this.assertMutablePlugin(id);
      managedCopy = await copyPluginToManagedRoot(this.kimiHomeDir, id, sourceRoot);
      const normalizedRoot = managedCopy.root;
      const managedParsed = await parseManifest(normalizedRoot);
      const existing = this.userRecords.get(id);
      const now = new Date().toISOString();
      const record = await recordFrom({
        id,
        root: normalizedRoot,
        enabled: existing?.enabled ?? legacy?.enabled ?? true,
        installedAt: existing?.installedAt ?? legacy?.installedAt ?? now,
        updatedAt: now,
        originalSource,
        origin: options.origin ?? legacy?.origin ?? 'custom',
        catalogId: options.catalogId,
        marketplaceSource:
          options.marketplaceSource ?? existing?.marketplaceSource ?? legacy?.marketplaceSource,
        source: sourceType,
        capabilities: existing?.capabilities ?? legacy?.capabilities,
        github,
        git,
        parsed: managedParsed,
        requiredSkill: options.requiredSkill,
        discoverSkills: this.discoverSkills,
      });
      const next = new Map(this.userRecords);
      if (migrateFrom !== undefined) next.delete(migrateFrom);
      next.set(id, record);
      await this.persist(next);
      this.userRecords = next;
      persisted = true;
      let result: PluginRecord | PluginInstallReloadResult = record;
      if (reloadAfterInstall) {
        const requiredSkill =
          options.requiredSkill === undefined
            ? undefined
            : { pluginId: id, name: options.requiredSkill };
        const summary = await this.reload(requiredSkill);
        const targetErrors = summary.errors.filter((entry) => entry.id === id);
        if (targetErrors.length > 0) {
          throw new Error2(
            ErrorCodes.PLUGIN_LOAD_FAILED,
            `Plugin "${id}" failed to reload after installation: ${targetErrors.map((entry) => `${entry.id}: ${entry.message}`).join('; ')}`,
            { details: { pluginId: id, errors: targetErrors } },
          );
        }
        const installedRecord = this.userRecords.get(id);
        if (installedRecord === undefined) {
          throw new Error2(
            ErrorCodes.PLUGIN_LOAD_FAILED,
            `Plugin "${id}" is missing after installation reload`,
            { details: { pluginId: id, errors: summary.errors } },
          );
        }
        if (
          options.requiredSkill !== undefined &&
          (installedRecord.state !== 'ok' || installedRecord.manifest === undefined)
        ) {
          throw new Error2(
            ErrorCodes.PLUGIN_LOAD_FAILED,
            `Plugin "${id}" is not healthy after installation reload`,
            { details: { pluginId: id, diagnostics: installedRecord.diagnostics } },
          );
        }
        result = { record: installedRecord, summary };
      }
      if (managedCopy.previousRoot !== undefined) {
        await rm(managedCopy.previousRoot, { recursive: true, force: true }).catch(() => { return; });
      }
      managedCopy = undefined;
      await removeUnusedManagedCopies(normalizedRoot, id);
      return result;
    } catch (error) {
      const restorationErrors: unknown[] = [];
      if (persisted) {
        try {
          await this.persist(previousRecords);
        } catch (restoreError) {
          restorationErrors.push(restoreError);
        }
        this.userRecords = previousRecords;
      }
      if (managedCopy !== undefined) {
        try {
          await rollbackManagedPluginCopy(managedCopy);
        } catch (rollbackError) {
          restorationErrors.push(rollbackError);
        }
      }
      if (restorationErrors.length > 0) {
        const message =
          'Plugin installation failed and the previous plugin state could not be fully restored';
        throw new Error2(ErrorCodes.PLUGIN_LOAD_FAILED, message, {
          cause: new AggregateError([error, ...restorationErrors], message, { cause: error }),
        });
      }
      throw error;
    } finally {
      for (const dir of cleanupDirs) {
        await rm(dir, { recursive: true, force: true });
      }
    }
  }

  private requireMutableUserRecord(id: string): { key: string; current: PluginRecord } {
    const key = normalizePluginId(id);
    this.assertMutablePlugin(key);
    const current = this.userRecords.get(key);
    if (current === undefined) throw pluginNotFound(id);
    this.requireAvailable(current);
    return { key, current };
  }

  async setEnabled(id: string, enabled: boolean): Promise<void> {
    const { key, current } = this.requireMutableUserRecord(id);
    if (current.enabled === enabled) return;
    const next = new Map(this.userRecords);
    next.set(key, { ...current, enabled, updatedAt: new Date().toISOString() });
    await this.persist(next);
    this.userRecords = next;
  }

  async setMcpServerEnabled(id: string, server: string, enabled: boolean): Promise<void> {
    const { key, current } = this.requireMutableUserRecord(id);
    if (current.manifest?.mcpServers?.[server] === undefined) {
      throw new Error2(
        ErrorCodes.MCP_SERVER_NOT_FOUND,
        `Plugin "${id}" does not declare MCP server "${server}"`,
        { details: { id, server } },
      );
    }
    const currentMcpServers = current.capabilities?.mcpServers ?? {};
    const nextCapabilities: PluginCapabilityState = {
      ...current.capabilities,
      mcpServers: {
        ...currentMcpServers,
        [server]: { enabled },
      },
    };
    const next = new Map(this.userRecords);
    next.set(key, {
      ...current,
      capabilities: nextCapabilities,
      updatedAt: new Date().toISOString(),
    });
    await this.persist(next);
    this.userRecords = next;
  }

  async remove(id: string): Promise<void> {
    const { key, current: record } = this.requireMutableUserRecord(id);
    await assertManagedPluginRoot(record.root, this.kimiHomeDir);
    const next = new Map(this.userRecords);
    next.delete(key);
    await this.persist(next);
    this.userRecords = next;
    const managedRoot = path.join(this.kimiHomeDir, 'plugins', 'managed', key);
    if (
      record.root === managedRoot ||
      record.root.startsWith(`${managedRoot}${path.sep}`) ||
      record.root.startsWith(`${managedRoot}${MANAGED_COPY_SEPARATOR}`)
    ) {
      for (const root of await listManagedCopies(path.dirname(managedRoot), key)) {
        await rm(root, { recursive: true, force: true }).catch(() => { return; });
      }
    }
  }

  async checkUpdates(): Promise<readonly PluginUpdateStatus[]> {
    const records = [...this.userRecords.values()].filter(
      (record) =>
        this.recordAllowed(record) &&
        this.recordAvailable(record) &&
        ((record.source === 'github' && record.github !== undefined) ||
          (record.source === 'git' && record.git !== undefined)),
    );
    const results = await Promise.all(
      records.map(async (record) => {
        try {
          return record.source === 'git'
            ? await checkGitUpdate(record)
            : await checkGithubUpdate(record);
        } catch (error) {
          this.log?.warn('plugin update check failed', { id: record.id, error });
          return failedUpdateStatus(record, error);
        }
      }),
    );
    return results.toSorted((a, b) => a.id.localeCompare(b.id));
  }

  async update(id: string, options: PluginInstallOptions = {}): Promise<PluginRecord> {
    const { current } = this.requireMutableUserRecord(id);
    if (current.originalSource === undefined) {
      throw new Error2(
        ErrorCodes.VALIDATION_FAILED,
        `Plugin "${current.id}" has no recorded install source to update from`,
        { details: { id: current.id } },
      );
    }
    if (current.source === 'git' && current.git !== undefined) {
      const status = await checkGitUpdate(current);
      if (!status.updateAvailable) return current;
    } else if (current.source === 'github' && current.github !== undefined) {
      const status = await checkGithubUpdate(current);
      if (!status.updateAvailable) return current;
    }
    return this.install(current.originalSource, {
      origin: current.origin === 'unknown' ? undefined : current.origin,
      catalogId: current.catalogId,
      marketplaceSource: current.marketplaceSource,
      ...options,
    });
  }

  async reload(requiredSkill?: RequiredPluginSkill): Promise<ReloadSummary> {
    const prevIds = new Set(this.list().map((record) => record.id));
    await this.availability.refresh();
    const [file, managed] = await Promise.all([
      readInstalled(this.kimiHomeDir),
      this.loadManagedRecords(),
    ]);
    const next = new Map<string, PluginRecord>();
    const errors: Array<{ id: string; message: string }> = [];
    const settled = await Promise.all(
      file.plugins.map(async (entry) => {
        try {
          return {
            id: entry.id,
            record: await this.materialize(entry, requiredSkill),
            error: undefined,
          };
        } catch (error) {
          return { id: entry.id, record: undefined, error: (error as Error).message };
        }
      }),
    );
    for (const result of settled) {
      if (result.record !== undefined) next.set(result.id, result.record);
      else errors.push({ id: result.id, message: result.error });
    }
    this.userRecords = next;
    this.managedRecords = managed;
    const nextIds = new Set(this.list().map((record) => record.id));
    const added: string[] = [];
    for (const id of nextIds) if (!prevIds.has(id)) added.push(id);
    const removed: string[] = [];
    for (const id of prevIds) if (!nextIds.has(id)) removed.push(id);
    return { added, removed, errors };
  }

  enabledHooks(managed = false): readonly HookDef[] {
    const out: HookDef[] = [];
    for (const record of this.activeRecords().values()) {
      if ((record.managed === true) !== managed) continue;
      if (!record.enabled || record.state !== 'ok' || record.manifest === undefined) continue;
      for (const hook of record.manifest.hooks ?? []) {
        out.push({
          ...hook,
          cwd: record.root,
          env: {
            KIMI_CODE_HOME: this.kimiHomeDir,
            KIMI_PLUGIN_ROOT: record.root,
          },
        });
      }
    }
    return out;
  }

  enabledManagedHooks(): readonly HookDef[] {
    return this.enabledHooks(true);
  }

  async enabledCommands(): Promise<readonly PluginCommandDef[]> {
    const tasks: Promise<PluginCommandDef | undefined>[] = [];
    for (const record of this.activeRecords().values()) {
      if (!record.enabled || record.state !== 'ok' || record.manifest === undefined) continue;
      for (const entry of record.manifest.commands ?? []) {
        tasks.push(
          loadPluginCommand({
            commandPath: entry.path,
            pluginId: record.id,
            fallbackName: entry.name,
          }),
        );
      }
    }
    const defs = await Promise.all(tasks);
    return defs.filter((def): def is PluginCommandDef => def !== undefined);
  }

  pluginSkillRoots(managed = false): readonly SkillRoot[] {
    const roots: SkillRoot[] = [];
    for (const record of this.activeRecords().values()) {
      if ((record.managed === true) !== managed) continue;
      if (!record.enabled || record.state !== 'ok' || record.manifest === undefined) continue;
      for (const dir of record.manifest.skills ?? []) {
        roots.push({
          path: dir,
          source: 'extra',
          plugin: { id: record.id, instructions: record.skillInstructions },
          scanMode: record.manifest.rootSkillFallback ? 'root-skill-only' : undefined,
        });
      }
    }
    return roots;
  }

  managedPluginSkillRoots(): readonly SkillRoot[] {
    return this.pluginSkillRoots(true);
  }

  pluginAgentRoots(managed = false): readonly PluginAgentRoot[] {
    const roots: PluginAgentRoot[] = [];
    for (const record of this.activeRecords().values()) {
      if ((record.managed === true) !== managed) continue;
      if (!record.enabled || record.state !== 'ok' || record.manifest === undefined) continue;
      for (const dir of record.manifest.agents ?? []) {
        roots.push({ path: dir, source: 'plugin' });
      }
    }
    return roots;
  }

  managedPluginAgentRoots(): readonly PluginAgentRoot[] {
    return this.pluginAgentRoots(true);
  }

  enabledSessionStarts(): readonly EnabledPluginSessionStart[] {
    const out: EnabledPluginSessionStart[] = [];
    for (const record of this.activeRecords().values()) {
      if (!record.enabled || record.state !== 'ok') continue;
      const skill = record.manifest?.sessionStart?.skill;
      if (skill === undefined) continue;
      out.push({ pluginId: record.id, skillName: skill });
    }
    return out;
  }

  enabledSystemPrompts(): readonly EnabledPluginSystemPrompt[] {
    const out: EnabledPluginSystemPrompt[] = [];
    for (const record of this.activeRecords().values()) {
      if (record.managed === true) continue;
      if (!record.enabled || record.state !== 'ok') continue;
      const content = record.manifest?.systemPrompt;
      if (content === undefined) continue;
      out.push({ pluginId: record.id, content });
    }
    return out;
  }

  enabledMcpServers(managed = false): Record<string, McpServerConfig> {
    const out: Record<string, McpServerConfig> = {};
    for (const record of this.activeRecords().values()) {
      if ((record.managed === true) !== managed) continue;
      if (!record.enabled || record.state !== 'ok' || record.manifest === undefined) continue;
      for (const [name, config] of Object.entries(record.manifest.mcpServers ?? {})) {
        if (!isMcpServerEnabled(record, name, config)) continue;
        out[pluginMcpRuntimeName(record.id, name)] = withPluginMcpRuntime(
          withMcpServerEnabled(config, true),
          record.root,
          this.kimiHomeDir,
          this.pluginNodeRunner,
        );
      }
    }
    return out;
  }

  enabledManagedMcpServers(): Record<string, McpServerConfig> {
    return this.enabledMcpServers(true);
  }

  mcpServerEntries(): readonly PluginMcpServerEntry[] {
    const out: PluginMcpServerEntry[] = [];
    for (const record of this.activeRecords().values()) {
      if (record.state !== 'ok' || record.manifest === undefined) continue;
      for (const [name, config] of Object.entries(record.manifest.mcpServers ?? {})) {
        const enabled = record.enabled && isMcpServerEnabled(record, name, config);
        const effective = withPluginMcpRuntime(
          withMcpServerEnabled(config, enabled),
          record.root,
          this.kimiHomeDir,
          this.pluginNodeRunner,
        );
        out.push({
          name: pluginMcpRuntimeName(record.id, name),
          config: effective,
          pluginId: record.id,
          serverName: name,
          managed: record.managed === true,
        });
      }
    }
    return out;
  }

  summaries(): readonly PluginSummary[] {
    return this.list().map((record) => recordToSummary(record));
  }

  info(id: string, locale?: string): PluginInfo | undefined {
    const record = this.get(id);
    return record === undefined ? undefined : recordToInfo(record, locale);
  }

  async inspect(source: string, options: PluginInspectionOptions): Promise<PluginCapabilities> {
    const resolved = resolveInstallSource(source);
    if (resolved.kind === 'local-path') {
      if (options.expectedSha256 !== undefined) {
        throw new Error2(
          ErrorCodes.VALIDATION_FAILED,
          'A local plugin cannot satisfy an archive digest assertion',
        );
      }
      return pluginCapabilities(
        await this.inspectResolvedSource(resolved, source, options),
        options.locale,
      );
    }
    if (
      options.expectedSha256 !== undefined &&
      resolved.kind !== 'zip-url' &&
      resolved.kind !== 'github'
    ) {
      throw new Error2(
        ErrorCodes.VALIDATION_FAILED,
        'Marketplace plugin inspection requires an HTTP(S) ZIP source',
        { details: { source } },
      );
    }
    const isBareGit =
      resolved.kind === 'zip-url' &&
      options.expectedSha256 === undefined &&
      isBareGitRepoCandidateUrl(resolved.path);
    if (resolved.kind === 'git' || isBareGit) {
      return pluginCapabilities(
        await this.inspectResolvedSource(resolved, source, options),
        options.locale,
      );
    }
    if (resolved.kind === 'zip-url' && options.expectedSha256 === undefined) {
      return pluginCapabilities(
        await this.inspectResolvedSource(resolved, source, options),
        options.locale,
      );
    }
    const cacheKey = `${options.expectedSha256?.toLowerCase() ?? (resolved.kind === 'zip-url' ? resolved.path : source.trim())}:${options.expectedPluginId}`;
    const cached = this.inspections.get(cacheKey);
    if (cached !== undefined) {
      this.inspections.delete(cacheKey);
      this.inspections.set(cacheKey, cached);
      return pluginCapabilities(cached, options.locale);
    }
    const pending = this.inspectionLoads.get(cacheKey);
    if (pending !== undefined) return pluginCapabilities(await pending, options.locale);
    const load = this.inspectResolvedSource(resolved, source, options);
    this.inspectionLoads.set(cacheKey, load);
    try {
      const record = await load;
      this.inspections.set(cacheKey, record);
      if (this.inspections.size > INSPECTION_CACHE_LIMIT) {
        const oldest = this.inspections.keys().next().value;
        if (oldest !== undefined) this.inspections.delete(oldest);
      }
      return pluginCapabilities(record, options.locale);
    } finally {
      if (this.inspectionLoads.get(cacheKey) === load) this.inspectionLoads.delete(cacheKey);
    }
  }

  private async inspectResolvedSource(
    resolved: ResolvedSource,
    rawSource: string,
    options: PluginInspectionOptions,
  ): Promise<PluginInspection> {
    const cleanupDirs: string[] = [];
    try {
      const { sourceRoot, originalSource, sourceType, github, git } =
        await this.acquirePluginSource(resolved, rawSource, options, cleanupDirs);

      const parsed = await parseManifest(sourceRoot);
      if (parsed.manifest === undefined) {
        const message = await formatMissingOrInvalidManifestReason({
          parsed,
          sourceRoot,
          originalSource,
          sourceType,
          github,
          git,
        });
        throw new Error2(
          ErrorCodes.PLUGIN_LOAD_FAILED,
          `Cannot inspect plugin from ${rawSource}: ${message}`,
          { details: { source: rawSource } },
        );
      }
      if (normalizePluginId(parsed.manifest.name) !== normalizePluginId(options.expectedPluginId)) {
        throw new Error2(
          ErrorCodes.PLUGIN_LOAD_FAILED,
          `Plugin manifest ID mismatch: expected "${options.expectedPluginId}", got "${parsed.manifest.name}"`,
          {
            details: {
              expectedPluginId: options.expectedPluginId,
              actualPluginId: parsed.manifest.name,
            },
          },
        );
      }
      const record = await recordFrom({
        id: normalizePluginId(parsed.manifest.name),
        root: sourceRoot,
        enabled: true,
        installedAt: new Date(0).toISOString(),
        source: sourceType,
        origin: 'marketplace',
        parsed,
        discoverSkills: this.discoverSkills,
      });
      if (record.state === 'error') {
        throw new Error2(
          ErrorCodes.PLUGIN_LOAD_FAILED,
          `Plugin "${record.id}" has an invalid manifest`,
          { details: { pluginId: record.id, diagnostics: record.diagnostics } },
        );
      }
      return {
        id: record.id,
        capabilities: record.capabilities,
        manifest: record.manifest,
        interfaceLocales: record.interfaceLocales,
        skills: record.skills,
      };
    } finally {
      for (const dir of cleanupDirs) {
        await rm(dir, { recursive: true, force: true });
      }
    }
  }

  private async acquirePluginSource(
    resolved: ResolvedSource,
    rawSource: string,
    options: {
      readonly expectedSha256?: string;
      readonly expectedPluginId?: string;
      readonly fetchImpl?: typeof fetch;
    },
    cleanupDirs: string[],
  ): Promise<{
    readonly sourceRoot: string;
    readonly originalSource: string;
    readonly sourceType: PluginSource;
    readonly github?: PluginGithubMetadata;
    readonly git?: PluginGitMetadata;
  }> {
    if (resolved.kind === 'local-path') {
      const sourceRoot = await normalizeInstallRoot(resolved.path);
      return { sourceRoot, originalSource: resolved.path, sourceType: 'local-path' };
    }

    const originalSource = rawSource.trim();
    if (resolved.kind === 'git') {
      const gitTmpDir = await mkdtemp(path.join(tmpdir(), 'kimi-plugin-git-'));
      cleanupDirs.push(gitTmpDir);
      const checkout = await checkoutGitSource(resolved, gitTmpDir);
      return {
        sourceRoot: checkout.pluginRoot,
        originalSource,
        sourceType: 'git',
        git: checkout.metadata,
      };
    }

    if (resolved.kind === 'github') {
      const resolution = await resolveGithubSource(resolved);
      const installedSha = await installedGithubSha(resolved.owner, resolved.repo, resolution.ref);
      const github: PluginGithubMetadata = {
        owner: resolved.owner,
        repo: resolved.repo,
        ref: resolution.ref,
        installedSha,
      };
      const zipUrl =
        installedSha !== undefined
          ? `https://codeload.github.com/${resolved.owner}/${resolved.repo}/zip/${installedSha}`
          : resolution.tarballUrl;
      const buffer = await this.packages.load(zipUrl, {
        expectedSha256: options.expectedSha256,
        expectedPluginId: options.expectedPluginId,
        fetchImpl: options.fetchImpl,
      });
      assertValidZipBuffer(buffer, zipUrl);
      const zipTmpDir = await mkdtemp(path.join(tmpdir(), 'kimi-plugin-zip-'));
      cleanupDirs.push(zipTmpDir);
      const sourceRoot = await extractZip(buffer, zipTmpDir);
      return { sourceRoot, originalSource, sourceType: 'github', github };
    }

    if (options.expectedSha256 === undefined && isBareGitRepoCandidateUrl(resolved.path)) {
      const gitTmpDir = await mkdtemp(path.join(tmpdir(), 'kimi-plugin-git-'));
      cleanupDirs.push(gitTmpDir);
      try {
        const checkout = await checkoutGitSource(
          { kind: 'git', repoUrl: resolved.path },
          gitTmpDir,
        );
        return {
          sourceRoot: checkout.pluginRoot,
          originalSource,
          sourceType: 'git',
          git: checkout.metadata,
        };
      } catch (gitError) {
        if (String(gitError).includes('SSH fallback to ')) {
          throw gitError;
        }
        let buffer: Buffer | undefined;
        try {
          buffer = await downloadZip(resolved.path, AbortSignal.timeout(15_000), options.fetchImpl);
        } catch {
          throw gitError;
        }
        if (hasZipMagicBytes(buffer)) {
          const zipTmpDir = await mkdtemp(path.join(tmpdir(), 'kimi-plugin-zip-'));
          cleanupDirs.push(zipTmpDir);
          const sourceRoot = await extractZip(buffer, zipTmpDir);
          return { sourceRoot, originalSource, sourceType: 'zip-url' };
        }
        if (
          looksLikeHtmlPayload(buffer) &&
          /not valid:.*is this a git repository\?/i.test(String(gitError))
        ) {
          assertValidZipBuffer(buffer, resolved.path);
        }
        throw gitError;
      }
    }

    const buffer = await this.packages.load(resolved.path, {
      expectedSha256: options.expectedSha256,
      expectedPluginId: options.expectedPluginId,
      fetchImpl: options.fetchImpl,
    });
    assertValidZipBuffer(buffer, resolved.path);
    const zipTmpDir = await mkdtemp(path.join(tmpdir(), 'kimi-plugin-zip-'));
    cleanupDirs.push(zipTmpDir);
    const sourceRoot = await extractZip(buffer, zipTmpDir);
    return { sourceRoot, originalSource, sourceType: 'zip-url' };
  }

  private async persist(records: ReadonlyMap<string, PluginRecord>): Promise<void> {
    const installed: InstalledRecord[] = [...records.values()].map((record) => ({
      id: record.id,
      root: record.root,
      source: record.source,
      origin: record.origin,
      catalogId: record.catalogId,
      marketplaceSource: record.marketplaceSource,
      enabled: record.enabled,
      installedAt: record.installedAt,
      updatedAt: record.updatedAt,
      originalSource: record.originalSource,
      capabilities: record.capabilities,
      github: record.github,
      git: record.git,
    }));
    await writeInstalled(this.kimiHomeDir, { version: 1, plugins: installed });
  }

  private async materialize(
    entry: InstalledRecord,
    requiredSkill?: RequiredPluginSkill,
  ): Promise<PluginRecord> {
    const parsed = await parseManifest(entry.root);
    return recordFrom({
      id: entry.id,
      root: entry.root,
      enabled: entry.enabled,
      installedAt: entry.installedAt,
      updatedAt: entry.updatedAt,
      originalSource: entry.originalSource,
      origin: entry.origin,
      catalogId: entry.catalogId,
      marketplaceSource: entry.marketplaceSource,
      capabilities: entry.capabilities,
      github: entry.github,
      git: entry.git,
      source: entry.source,
      parsed,
      requiredSkill: requiredSkill?.pluginId === entry.id ? requiredSkill.name : undefined,
      discoverSkills: this.discoverSkills,
    });
  }
}

async function installedGithubSha(
  owner: string,
  repo: string,
  ref: PluginGithubMetadata['ref'],
): Promise<string | undefined> {
  if (ref.kind === 'sha' && ref.value.length === 40) return ref.value.toLowerCase();
  return resolveGithubCommitSha(owner, repo, ref.value);
}

function failedUpdateStatus(record: PluginRecord, error: unknown): PluginUpdateStatus {
  if (record.source === 'git' && record.git !== undefined) {
    const current = record.git.ref;
    return {
      id: record.id,
      source: 'git',
      current,
      latest: current,
      displayVersion: current.value,
      updateAvailable: false,
      checkFailed: true,
      errorMessage: toErrorMessage(error),
    };
  }
  const current = record.github!.ref;
  return {
    id: record.id,
    source: 'github',
    current,
    latest: current,
    displayVersion: current.value,
    updateAvailable: false,
    checkFailed: true,
    errorMessage: toErrorMessage(error),
  };
}

const MAX_LISTED_MONOREPO_SUBDIRS = 6;

async function formatMissingOrInvalidManifestReason(input: {
  readonly parsed: ParsedManifestResult;
  readonly sourceRoot: string;
  readonly originalSource: string;
  readonly sourceType: PluginSource;
  readonly github?: PluginGithubMetadata;
  readonly git?: PluginGitMetadata;
}): Promise<string> {
  const defaultMsg =
    input.parsed.diagnostics.find((diagnostic) => diagnostic.severity === 'error')?.message ??
    'no manifest';
  if (input.parsed.manifestPath !== undefined) return defaultMsg;

  const subpaths = await discoverSubdirectoryPlugins(input.sourceRoot, {
    unwrapSingleRootDir: input.sourceType === 'github' || input.sourceType === 'zip-url',
  });
  if (subpaths.length === 0) return defaultMsg;

  const countLabel =
    subpaths.length === 1
      ? '1 plugin in a subdirectory'
      : `${subpaths.length} plugins in subdirectories`;
  const listed =
    subpaths.length <= MAX_LISTED_MONOREPO_SUBDIRS
      ? subpaths.join(', ')
      : `${subpaths.slice(0, MAX_LISTED_MONOREPO_SUBDIRS).join(', ')}, ...`;
  const example = buildMonorepoSubdirExample(input, subpaths[0]!);
  return `No kimi.plugin.json at repository root, but found ${countLabel} (${listed}). Install a specific plugin subdirectory, e.g. ${example}`;
}

function buildMonorepoSubdirExample(
  input: {
    readonly sourceRoot: string;
    readonly originalSource: string;
    readonly sourceType: PluginSource;
    readonly github?: PluginGithubMetadata;
    readonly git?: PluginGitMetadata;
  },
  exampleSubpath: string,
): string {
  if (input.sourceType === 'github' && input.github !== undefined) {
    const branch =
      input.github.ref.value.length > 0 && input.github.ref.value !== 'HEAD'
        ? input.github.ref.value
        : 'main';
    return `https://github.com/${input.github.owner}/${input.github.repo}/tree/${branch}/${exampleSubpath}`;
  }

  if (input.sourceType === 'git') {
    const branch =
      input.git !== undefined && input.git.ref.value.length > 0 && input.git.ref.value !== 'HEAD'
        ? input.git.ref.value
        : 'main';
    const rawBase = input.originalSource.split('#')[0]!.trim();
    if (rawBase.startsWith('http://') || rawBase.startsWith('https://')) {
      try {
        const parsed = new URL(rawBase);
        if (parsed.hostname === 'github.com' || parsed.hostname === 'www.github.com') {
          const [owner, repoRaw] = parsed.pathname
            .split('/')
            .filter((segment) => segment.length > 0);
          if (owner !== undefined && repoRaw !== undefined) {
            const repo = repoRaw.replace(/\.git$/i, '');
            return `https://github.com/${owner}/${repo}/tree/${branch}/${exampleSubpath}`;
          }
        }
        const cleanPathname = parsed.pathname
          .replace(/\/-\/tree\/.*$/, '')
          .replace(/\/+$/, '')
          .replace(/\.git$/i, '');
        const webBase = `${parsed.origin}${cleanPathname}`;
        const treeExample = `${webBase}/-/tree/${branch}/${exampleSubpath}`;
        const sshUrl =
          input.git !== undefined &&
          (input.git.repoUrl.startsWith('git@') || input.git.repoUrl.startsWith('ssh://'))
            ? input.git.repoUrl
            : deriveSshFallbackRepoUrl(webBase);
        const fragmentExample =
          sshUrl !== undefined
            ? `${sshUrl}#${branch}:${exampleSubpath}`
            : `${webBase}.git#${branch}:${exampleSubpath}`;
        return `${treeExample} or ${fragmentExample}`;
      } catch {
        return `${rawBase}#${branch}:${exampleSubpath}`;
      }
    }
    return `${rawBase}#${branch}:${exampleSubpath}`;
  }

  if (input.sourceType === 'local-path') {
    return path.join(input.sourceRoot, exampleSubpath);
  }

  return exampleSubpath;
}

async function checkGitUpdate(record: PluginRecord): Promise<PluginUpdateStatus> {
  const git = record.git;
  if (git === undefined) {
    throw new BugIndicatingError(`Plugin "${record.id}" has no Git metadata`);
  }
  const current = git.ref;
  if (current.kind === 'tag' || current.kind === 'sha') {
    return {
      id: record.id,
      source: 'git',
      current,
      latest: current,
      displayVersion: current.value,
      updateAvailable: false,
    };
  }
  const latestSha = await resolveRemoteGitBranchSha(git.repoUrl, current.value);
  return {
    id: record.id,
    source: 'git',
    current,
    latest: current,
    displayVersion: latestSha.slice(0, 12),
    updateAvailable: git.installedSha === undefined || git.installedSha.toLowerCase() !== latestSha,
  };
}

async function checkGithubUpdate(record: PluginRecord): Promise<PluginUpdateStatus> {
  const github = record.github;
  if (github === undefined)
    throw new BugIndicatingError(`Plugin "${record.id}" has no GitHub metadata`);
  const current = github.ref;
  const pinned = explicitGithubRef(record);

  if (pinned?.kind === 'tag' || pinned?.kind === 'sha') {
    return {
      id: record.id,
      source: 'github',
      current,
      latest: current,
      displayVersion: current.value,
      updateAvailable: false,
    };
  }

  if (pinned?.kind === 'branch') {
    const latestSha = await resolveGithubCommitSha(github.owner, github.repo, pinned.value);
    return {
      id: record.id,
      source: 'github',
      current,
      latest: current,
      displayVersion: latestSha.slice(0, 12),
      updateAvailable: github.installedSha === undefined || github.installedSha !== latestSha,
    };
  }

  const latest = await resolveGithubSource({
    kind: 'github',
    owner: github.owner,
    repo: github.repo,
  });
  let updateAvailable = current.kind !== latest.ref.kind || current.value !== latest.ref.value;
  if (!updateAvailable && (latest.ref.kind === 'branch' || latest.ref.kind === 'tag')) {
    const latestSha = await resolveGithubCommitSha(github.owner, github.repo, latest.ref.value);
    updateAvailable = github.installedSha === undefined || github.installedSha !== latestSha;
  }
  return {
    id: record.id,
    source: 'github',
    current,
    latest: latest.ref,
    displayVersion: latest.displayVersion,
    updateAvailable,
  };
}

function explicitGithubRef(record: PluginRecord): PluginGithubMetadata['ref'] | undefined {
  const fallback =
    record.github?.ref.kind === 'sha' ||
    (record.github?.ref.kind === 'branch' && record.github.ref.value !== 'HEAD')
      ? record.github.ref
      : undefined;
  if (record.originalSource === undefined) return fallback;
  try {
    const source = resolveInstallSource(record.originalSource);
    return source.kind === 'github' ? source.ref : fallback;
  } catch {
    return fallback;
  }
}

function pluginNotFound(id: string): Error2 {
  return new Error2(PluginErrors.codes.PLUGIN_NOT_FOUND, `Plugin "${id}" is not installed`, {
    details: { id },
  });
}

async function assertManagedPluginRoot(root: string, kimiHomeDir: string): Promise<void> {
  const managedDir = path.join(kimiHomeDir, 'plugins', 'managed');
  let rootReal: string;
  try {
    rootReal = await realpath(root);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return;
    throw error;
  }
  const managedReal = await realpath(managedDir).catch(() => managedDir);
  if (!rootReal.startsWith(`${managedReal}${path.sep}`)) {
    throw new BugIndicatingError(
      `Refusing to remove plugin root outside the managed directory: ${rootReal}`,
    );
  }
}

async function normalizeInstallRoot(rootPath: string): Promise<string> {
  const trimmed = rootPath.trim();
  if (!path.isAbsolute(trimmed)) {
    throw new Error2(
      ErrorCodes.VALIDATION_FAILED,
      `Plugin root must be an absolute path (got "${rootPath}")`,
      { details: { path: rootPath } },
    );
  }
  let resolved: string;
  try {
    resolved = await realpath(trimmed);
  } catch (error) {
    throw new Error2(ErrorCodes.FS_PATH_NOT_FOUND, `Plugin root does not exist: ${trimmed}`, {
      cause: error,
      details: { path: trimmed },
    });
  }
  if (!(await stat(resolved)).isDirectory()) {
    throw new Error2(ErrorCodes.VALIDATION_FAILED, `Plugin root is not a directory: ${trimmed}`, {
      details: { path: trimmed },
    });
  }
  return resolved;
}

const MANAGED_COPY_SEPARATOR = '~';

function isFolderInUse(error: unknown): boolean {
  if (process.platform !== 'win32') return false;
  const code = (error as NodeJS.ErrnoException).code;
  return code === 'EBUSY' || code === 'EPERM' || code === 'EACCES';
}

async function listManagedCopies(managedDir: string, id: string): Promise<string[]> {
  const names = await readdir(managedDir).catch(() => []);
  return names
    .filter((name) => name === id || name.startsWith(`${id}${MANAGED_COPY_SEPARATOR}`))
    .map((name) => path.join(managedDir, name));
}

async function removeUnusedManagedCopies(currentRoot: string, id: string): Promise<void> {
  const managedDir = path.dirname(currentRoot);
  for (const root of await listManagedCopies(managedDir, id)) {
    if (root === currentRoot) continue;
    const discarded = path.join(
      managedDir,
      `${id}${MANAGED_COPY_SEPARATOR}unused-${randomUUID().slice(0, 8)}`,
    );
    try {
      await rename(root, discarded);
    } catch {
      continue;
    }
    await rm(discarded, { recursive: true, force: true }).catch(() => { return; });
  }
}

async function copyPluginToManagedRoot(
  kimiHomeDir: string,
  id: string,
  sourceRoot: string,
): Promise<ManagedPluginCopy> {
  const managedRoot = path.join(kimiHomeDir, 'plugins', 'managed', id);
  const managedDir = path.dirname(managedRoot);
  await mkdir(managedDir, { recursive: true });
  const stagingRoot = await mkdtemp(path.join(managedDir, `${id}-`));
  const previousRoot = `${stagingRoot}-previous`;
  let publishedRoot = managedRoot;
  let movedPreviousRoot = false;
  let published = false;
  try {
    await cp(sourceRoot, stagingRoot, { recursive: true });
    try {
      await rename(managedRoot, previousRoot);
      movedPreviousRoot = true;
    } catch (error) {
      if (isFolderInUse(error)) {
        publishedRoot = `${managedRoot}${MANAGED_COPY_SEPARATOR}${randomUUID().slice(0, 8)}`;
      } else if ((error as NodeJS.ErrnoException).code !== 'ENOENT') {
        throw error;
      }
    }
    if (movedPreviousRoot) await preservePluginData(previousRoot, stagingRoot);
    await rename(stagingRoot, publishedRoot);
    published = true;
    return {
      root: await realpath(publishedRoot),
      previousRoot: movedPreviousRoot ? previousRoot : undefined,
    };
  } catch (error) {
    await rm(published ? publishedRoot : stagingRoot, { recursive: true, force: true });
    if (movedPreviousRoot) await rename(previousRoot, managedRoot);
    throw error;
  }
}

async function preservePluginData(previousRoot: string, stagingRoot: string): Promise<void> {
  const declared = new Set<string>(PRESERVED_PLUGIN_DATA_FILES);
  for (const root of [previousRoot, stagingRoot]) {
    const parsed = await readManifestIfPresent(root);
    for (const entry of parsed?.manifest?.persistentFiles ?? []) declared.add(entry);
  }
  const previousReal = await realpath(previousRoot).catch(() => previousRoot);
  for (const relativePath of declared) {
    const source = path.resolve(previousReal, relativePath);
    if (!isContainedPath(source, previousReal)) continue;
    const info = await lstatIfPresent(source);
    if (info === undefined || (!info.isFile() && !info.isDirectory())) continue;
    const target = path.resolve(stagingRoot, relativePath);
    if (!isContainedPath(target, stagingRoot)) continue;
    await mkdir(path.dirname(target), { recursive: true });
    await rm(target, { recursive: true, force: true });
    await cp(source, target, { recursive: true });
  }
}

async function readManifestIfPresent(root: string): Promise<ParsedManifestResult | undefined> {
  try {
    return await parseManifest(root);
  } catch {
    return;
  }
}

async function lstatIfPresent(target: string) {
  try {
    return await lstat(target);
  } catch {
    return;
  }
}

function isContainedPath(candidate: string, root: string): boolean {
  const relative = path.relative(root, candidate);
  if (relative.length === 0 || path.isAbsolute(relative)) return false;
  return relative !== '..' && !relative.startsWith(`..${path.sep}`);
}

async function rollbackManagedPluginCopy(copy: ManagedPluginCopy): Promise<void> {
  await rm(copy.root, { recursive: true, force: true });
  if (copy.previousRoot !== undefined) {
    await rename(copy.previousRoot, copy.root);
  }
}

async function recordFrom(input: {
  id: string;
  root: string;
  enabled: boolean;
  installedAt: string;
  updatedAt?: string;
  originalSource?: string;
  capabilities?: PluginCapabilityState;
  github?: PluginGithubMetadata;
  git?: PluginGitMetadata;
  source?: PluginSource;
  origin?: PluginOrigin;
  catalogId?: string;
  marketplaceSource?: string;
  managed?: boolean;
  parsed: ParsedManifestResult;
  requiredSkill?: string;
  discoverSkills: (roots: readonly SkillRoot[]) => Promise<SkillDiscoveryResult>;
}): Promise<PluginRecord> {
  const { parsed } = input;
  const hasError = parsed.diagnostics.some((d) => d.severity === 'error');
  const state = hasError || parsed.manifest === undefined ? 'error' : 'ok';
  if (input.requiredSkill !== undefined && state === 'error') {
    const message =
      parsed.diagnostics.find((diagnostic) => diagnostic.severity === 'error')?.message ??
      'manifest is unavailable';
    throw new Error2(
      ErrorCodes.PLUGIN_LOAD_FAILED,
      `Plugin "${input.id}" has an unhealthy manifest: ${message}`,
      { details: { pluginId: input.id, diagnostics: parsed.diagnostics } },
    );
  }
  const discovered = await discoverPluginSkills(input.id, parsed.manifest, input.discoverSkills);
  if (
    input.requiredSkill !== undefined &&
    !discovered.skills.some(
      (skill) => skill.name === input.requiredSkill && skill.plugin?.id === input.id,
    )
  ) {
    throw new Error2(
      ErrorCodes.PLUGIN_LOAD_FAILED,
      `Plugin "${input.id}" does not provide required skill "${input.requiredSkill}"`,
      {
        details: {
          pluginId: input.id,
          requiredSkill: input.requiredSkill,
          discoveredSkills: discovered.skills.map((skill) => skill.name),
        },
      },
    );
  }
  return {
    id: input.id,
    root: input.root,
    source: input.source ?? 'local-path',
    origin: input.origin ?? 'unknown',
    catalogId: input.catalogId,
    marketplaceSource: input.marketplaceSource,
    enabled: input.enabled,
    state,
    installedAt: input.installedAt,
    updatedAt: input.updatedAt,
    originalSource: input.originalSource,
    capabilities: input.capabilities,
    github: input.github,
    git: input.git,
    skills: discovered.skills.map((skill) => {
      const override = parsed.manifest?.interface?.skillOverrides?.[path.basename(skill.dir)];
      return {
        name: skill.name,
        displayName: override?.displayName,
        description: override?.description ?? skill.description,
        overrideKey: path.basename(skill.dir),
      };
    }),
    skillCount: discovered.skills.length,
    manifest: parsed.manifest,
    interfaceLocales: parsed.interfaceLocales,
    manifestKind: parsed.manifestKind,
    manifestPath: parsed.manifestPath,
    shadowedManifestPath: parsed.shadowedManifestPath,
    diagnostics: parsed.diagnostics,
    skillInstructions: parsed.manifest?.skillInstructions,
    managed: input.managed,
  };
}

function recordToSummary(record: PluginRecord): PluginSummary {
  return {
    id: record.id,
    managed: record.managed,
    displayName: record.manifest?.interface?.displayName ?? record.id,
    description: record.manifest?.description,
    shortDescription: record.manifest?.interface?.shortDescription,
    longDescription: record.manifest?.interface?.longDescription,
    version: record.manifest?.version,
    enabled: record.enabled,
    state: record.state,
    skillCount: record.skillCount,
    mcpServerCount: Object.keys(record.manifest?.mcpServers ?? {}).length,
    enabledMcpServerCount: pluginMcpServersInfo(record).filter((server) => server.enabled).length,
    hookCount: record.manifest?.hooks?.length ?? 0,
    commandCount: record.manifest?.commands?.length ?? 0,
    hasErrors: record.diagnostics.some((d) => d.severity === 'error'),
    source: record.source,
    origin: record.origin,
    catalogId: record.catalogId,
    installedAt: record.installedAt,
    marketplaceSource: record.marketplaceSource,
    originalSource: record.originalSource,
    github: record.github,
  };
}

function recordToInfo(record: PluginRecord, locale?: string): PluginInfo {
  return {
    ...recordToSummary(record),
    root: record.root,
    updatedAt: record.updatedAt,
    manifestKind: record.manifestKind,
    manifestPath: record.manifestPath,
    manifest: record.manifest,
    skills: pluginSkillsInfo(record, locale),
    mcpServers: pluginMcpServersInfo(record, locale),
    shadowedManifestPath: record.shadowedManifestPath,
    diagnostics: record.diagnostics,
  };
}

function pluginCapabilities(record: PluginInspection, locale?: string): PluginCapabilities {
  return {
    skills: pluginSkillsInfo(record, locale),
    mcpServers: pluginMcpServersInfo(record, locale),
  };
}

function pluginSkillsInfo(record: PluginInspection, locale?: string): readonly PluginSkillInfo[] {
  const localized = pluginInterfaceForLocale(record, locale);
  return (record.skills ?? []).map((skill) => {
    const override = localized?.skillOverrides?.[skill.overrideKey];
    return {
      name: skill.name,
      displayName: override?.displayName ?? skill.displayName,
      description: override?.description ?? skill.description,
    };
  });
}

function isMcpServerEnabled(
  record: PluginInspection,
  name: string,
  config: McpServerConfig,
): boolean {
  return record.capabilities?.mcpServers?.[name]?.enabled ?? config.enabled !== false;
}

function pluginMcpServersInfo(
  record: PluginInspection,
  locale?: string,
): readonly PluginMcpServerInfo[] {
  const localized = pluginInterfaceForLocale(record, locale);
  return Object.entries(record.manifest?.mcpServers ?? {})
    .map(([name, config]) => pluginMcpServerInfo(record, name, config, localized))
    .toSorted((a, b) => a.name.localeCompare(b.name));
}

function pluginInterfaceForLocale(
  record: PluginInspection,
  locale?: string,
): PluginInterface | undefined {
  if (locale === undefined) return undefined;
  const entries = Object.entries(record.interfaceLocales ?? {}).map(
    ([key, value]) => [normalizedLocale(key), value] as const,
  );
  const normalized = normalizedLocale(locale);
  const base = normalized.split('-')[0];
  const exact = entries.find(([key]) => key === normalized);
  if (exact !== undefined) return exact[1];
  if (base !== normalized) {
    const baseEntry = entries.find(([key]) => key === base);
    if (baseEntry !== undefined) return baseEntry[1];
  }
  const defaultLocale = record.manifest?.interface?.defaultLocale;
  if (defaultLocale !== undefined && normalizedLocale(defaultLocale).split('-')[0] === base) {
    const normalizedDefault = normalizedLocale(defaultLocale);
    return entries.find(([key]) => key === normalizedDefault)?.[1];
  }
  return entries
    .filter(([key]) => key.split('-')[0] === base)
    .toSorted(([a], [b]) => a.localeCompare(b))[0]?.[1];
}

function normalizedLocale(value: string): string {
  return value.replaceAll('_', '-').toLowerCase();
}

function pluginMcpServerInfo(
  record: PluginInspection,
  name: string,
  config: McpServerConfig,
  localized?: PluginInterface,
): PluginMcpServerInfo {
  const baseOverride = record.manifest?.interface?.mcpOverrides?.[name];
  const override = localized?.mcpOverrides?.[name];
  const presentation = {
    displayName: override?.displayName ?? baseOverride?.displayName,
    description: override?.description ?? baseOverride?.description,
    iconUrl: override?.iconUrl ?? baseOverride?.iconUrl,
  };
  if (config.transport === 'http' || config.transport === 'sse') {
    return {
      name,
      ...presentation,
      runtimeName: pluginMcpRuntimeName(record.id, name),
      enabled: isMcpServerEnabled(record, name, config),
      transport: config.transport,
      url: config.url,
      headerKeys: config.headers === undefined ? undefined : Object.keys(config.headers).toSorted(),
    };
  }
  return {
    name,
    ...presentation,
    runtimeName: pluginMcpRuntimeName(record.id, name),
    enabled: isMcpServerEnabled(record, name, config),
    transport: 'stdio',
    command: config.command,
    args: config.args,
    cwd: config.cwd,
    envKeys: config.env === undefined ? undefined : Object.keys(config.env).toSorted(),
  };
}

function pluginMcpRuntimeName(pluginId: string, serverName: string): string {
  return `plugin-${pluginId}:${serverName}`;
}

export { KIMI_NODE_FALLBACK_SUBCOMMAND } from './nodeFallback';

function withMcpServerEnabled(config: McpServerConfig, enabled: boolean): McpServerConfig {
  return { ...config, enabled };
}

function withPluginMcpRuntime(
  config: McpServerConfig,
  pluginRoot: string,
  kimiHomeDir: string,
  pluginNodeRunner: PluginNodeRunner | undefined,
): McpServerConfig {
  if (config.transport === 'http' || config.transport === 'sse') return config;

  const env = {
    ...config.env,
    KIMI_CODE_HOME: kimiHomeDir,
    KIMI_PLUGIN_ROOT: pluginRoot,
  };

  if (config.command === 'node' && isElectron()) {
    return {
      ...config,
      command: process.execPath,
      args: config.args ?? [],
      cwd: config.cwd ?? pluginRoot,
      env: { ...env, ELECTRON_RUN_AS_NODE: '1' },
    };
  }

  if (config.command === 'node' && pluginNodeRunner !== undefined) {
    return {
      ...config,
      command: pluginNodeRunner.command,
      args: [...pluginNodeRunner.args, ...(config.args ?? [])],
      cwd: config.cwd ?? pluginRoot,
      env,
    };
  }

  return { ...config, cwd: config.cwd ?? pluginRoot, env };
}

function isElectron(): boolean {
  return typeof process.versions['electron'] === 'string';
}

function isKimiNativeBinary(): boolean {
  if (!path.basename(process.execPath).toLowerCase().startsWith('node')) {
    const assets = (globalThis as { __KIMI_BUN_ASSETS__?: Record<string, unknown> })
      .__KIMI_BUN_ASSETS__;
    return assets !== undefined && assets !== null && Object.keys(assets).length > 0;
  }
  return false;
}

async function discoverPluginSkills(
  pluginId: string,
  manifest: PluginRecord['manifest'],
  discoverSkills: (roots: readonly SkillRoot[]) => Promise<SkillDiscoveryResult>,
): Promise<SkillDiscoveryResult> {
  const dirs = manifest?.skills ?? [];
  if (dirs.length === 0) {
    return { skills: [], variants: [], skipped: [], scannedRoots: [], scannedDirectories: [] };
  }
  const roots: SkillRoot[] = dirs.map((dir) => ({
    path: dir,
    source: 'extra',
    plugin: { id: pluginId, instructions: manifest?.skillInstructions },
    scanMode: manifest?.rootSkillFallback ? 'root-skill-only' : undefined,
  }));
  return discoverSkills(roots);
}
