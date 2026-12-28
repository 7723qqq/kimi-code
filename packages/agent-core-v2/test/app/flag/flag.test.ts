import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';

import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore } from '#/_base/di/lifecycle';
import { TestInstantiationService } from '#/_base/di/test';
import { ILogService } from '#/_base/log/log';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IConfigRegistry, IConfigService } from '#/app/config/config';
import { ConfigRegistry, ConfigService } from '#/app/config/configService';
import {
  experimentalFromToml,
  experimentalToToml,
  MASTER_ENV,
} from '#/app/flag/experimentalConfig';
import { EXPERIMENTAL_SECTION, IFlagService } from '#/app/flag/flag';
import { IFlagRegistry, type ExperimentalProfile, type ExperimentalSurface, type FlagDefinitionInput } from '#/app/flag/flagRegistry';
import { FlagRegistryService } from '#/app/flag/flagRegistryService';
import { EXPERIMENTAL_MIGRATIONS_FILENAME, FlagService } from '#/app/flag/flagService';
import { TOWER_FLAG_ENV, TOWER_FLAG_ID } from '#/features/tower/tower';
import { FileStorageService } from '#/persistence/backends/node-fs/fileStorageService';
import { InMemoryStorageService } from '#/persistence/backends/memory/inMemoryStorageService';
import { TomlAtomicDocumentStore } from '#/persistence/backends/node-fs/atomicDocumentStore';
import { IAtomicTomlDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import { IFileSystemStorageService } from '#/persistence/interface/storage';

import { stubLog } from '../../_base/log/stubs';
import { stubBootstrap } from '../bootstrap/stubs';

const allSurfaces = { tui: 'experimental', desktop: 'experimental', web: 'experimental' } as const;

const exampleFlag: FlagDefinitionInput = {
  id: 'example_flag',
  title: 'Example flag',
  description: 'Example experimental flag used to exercise the flag registry.',
  env: 'KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG',
  stages: { tui: 'ga', desktop: 'ga', web: 'ga' },
  effectTiming: 'immediate',
};

const offFlag: FlagDefinitionInput = {
  id: 'off_flag',
  title: 'Off-by-default flag',
  description: 'Experimental flag that stays off until something turns it on.',
  env: 'KIMI_CODE_EXPERIMENTAL_OFF_FLAG',
  stages: { ...allSurfaces },
};

const betaFlag: FlagDefinitionInput = {
  id: 'beta_flag',
  title: 'Beta flag',
  description: 'Flag released through the Beta master switch.',
  env: 'KIMI_CODE_EXPERIMENTAL_BETA_FLAG',
  stages: { tui: 'beta', desktop: 'beta', web: 'beta' },
};

async function verifySymlinkMigration(
  tempDir: string,
  bootDiskFlags: (options?: {
    readonly env?: NodeJS.ProcessEnv;
  }) => { readonly flags: IFlagService; readonly startupTowerEnabled: boolean },
): Promise<void> {
  if (process.platform === 'win32') {
    rmSync(join(tempDir, 'config.toml'), { force: true });
    return;
  }
  const configPath = join(tempDir, 'config.toml');
  const dotfileTarget = join(tempDir, 'dotfiles-config.toml');
  rmSync(configPath, { force: true });
  writeFileSync(dotfileTarget, 'default_model = "kimi-k2"\n', 'utf8');
  symlinkSync(dotfileTarget, configPath);

  const symlinked = bootDiskFlags({ env: { [MASTER_ENV]: '1' } });
  expect(symlinked.startupTowerEnabled).toBe(true);
  await symlinked.flags.ready;
  expect(lstatSync(configPath).isSymbolicLink()).toBe(true);
  expect(readFileSync(dotfileTarget, 'utf8')).toBe('default_model = "kimi-k2"\n');
}

describe('experimental config section', () => {
  it('normalizes legacy flat [experimental] TOML keys without leaking CLI-only keys into desktop', () => {
    const parsed = experimentalFromToml({
      notify_user: true,
      wait_for: true,
      prompt_prediction: true,
      tower: false,
      desktop: {
        prompt_prediction: false,
      },
    });
    expect(parsed).toEqual({
      cli: {
        notify_user: true,
        wait_for: true,
        prompt_prediction: true,
        tower: false,
      },
      desktop: {
        wait_for: true,
        prompt_prediction: false,
        tower: false,
      },
    });
    expect(experimentalToToml({ cli: {}, desktop: { notify_user: true } })).toEqual({
      desktop: { notify_user: true },
    });
    expect(experimentalToToml({})).toEqual({});
  });

  it('keeps an explicit bucket value over the legacy flat key', () => {
    expect(
      experimentalFromToml({ notify_user: true, desktop: { notify_user: false } }),
    ).toEqual({
      cli: { notify_user: true },
      desktop: { notify_user: false },
    });
  });

  it('passes an already bucketed section through unchanged', () => {
    expect(experimentalFromToml({ cli: { tower: true } })).toEqual({ cli: { tower: true } });
  });

  it('writes buckets back as nested tables and drops an empty bucket', () => {
    expect(experimentalToToml({ cli: { tower: true }, desktop: {} })).toEqual({
      cli: { tower: true },
    });
  });
});

describe('FlagRegistryService', () => {
  it('registers and resolves by id', () => {
    const reg = new FlagRegistryService();
    reg.register(exampleFlag);
    expect(reg.list().map((d) => d.id)).toEqual(['example_flag']);
    expect(reg.get('example_flag')?.env).toBe('KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG');
  });

  it('returns undefined for an unknown id', () => {
    const reg = new FlagRegistryService();
    expect(reg.get('does_not_exist')).toBeUndefined();
  });

  it('throws on a duplicate id', () => {
    const reg = new FlagRegistryService();
    reg.register(exampleFlag);
    expect(() => reg.register(exampleFlag)).toThrow();
  });

  it('unregisters when the returned disposable is disposed', () => {
    const reg = new FlagRegistryService();
    const handle = reg.register(exampleFlag);
    handle.dispose();
    expect(reg.get('example_flag')).toBeUndefined();
  });
});

describe('FlagService', () => {
  let disposables: DisposableStore;
  let homeDir: string;

  beforeEach(() => {
    disposables = new DisposableStore();
    homeDir = `/tmp/kimi-code-flag-${process.pid}-${Date.now()}-${Math.random().toString(36).slice(2)}`;
  });
  afterEach(() => disposables.dispose());

  function makeFlags(env: Readonly<Record<string, string | undefined>> = {}) {
    const warnings: { message: string; payload: unknown }[] = [];
    const ix = disposables.add(new TestInstantiationService());
    ix.stub(IBootstrapService, stubBootstrap(homeDir, env));
    ix.stub(ILogService, {
      ...stubLog(),
      warn: (message: string, payload?: unknown) => {
        warnings.push({ message, payload });
      },
    });
    ix.stub(IFileSystemStorageService, new InMemoryStorageService());
    ix.set(IAtomicTomlDocumentStore, new SyncDescriptor(TomlAtomicDocumentStore));
    ix.set(IConfigRegistry, new SyncDescriptor(ConfigRegistry));
    ix.set(IConfigService, new SyncDescriptor(ConfigService));
    ix.set(IFlagRegistry, new SyncDescriptor(FlagRegistryService));
    ix.set(IFlagService, new SyncDescriptor(FlagService));
    ix.get(IFlagRegistry).register(exampleFlag);
    ix.get(IFlagRegistry).register(offFlag);
    ix.get(IFlagRegistry).register(betaFlag);
    return {
      registry: ix.get(IConfigRegistry),
      flagRegistry: ix.get(IFlagRegistry),
      config: ix.get(IConfigService),
      flags: ix.get(IFlagService),
      warnings,
    };
  }

  it('registers the experimental config section downward', () => {
    const { registry } = makeFlags();
    expect(registry.getSection(EXPERIMENTAL_SECTION)).toMatchObject({
      domain: EXPERIMENTAL_SECTION,
    });
    expect(registry.getSection(EXPERIMENTAL_SECTION)?.schema).toBeDefined();
  });

  it('resolves a ga flag to on when nothing overrides it', () => {
    const { flags } = makeFlags();
    const state = flags.explain('example_flag');
    expect(state?.enabled).toBe(true);
    expect(state?.source).toBe('default');
    expect(state?.stage).toBe('ga');
    expect(flags.enabled('example_flag')).toBe(true);
  });

  it('resolves an experimental flag to off when nothing overrides it', () => {
    const { flags } = makeFlags();
    expect(flags.explain('off_flag')?.enabled).toBe(false);
    expect(flags.explain('off_flag')?.source).toBe('default');
  });

  it('returns undefined for an unregistered flag', () => {
    const { flags } = makeFlags();
    expect(flags.explain('does_not_exist')).toBeUndefined();
    expect(flags.enabled('does_not_exist')).toBe(false);
  });

  it('applies config overrides above the default', async () => {
    const { config, flags } = makeFlags();
    await config.set(EXPERIMENTAL_SECTION, { cli: { example_flag: false } });
    const state = flags.explain('example_flag');
    expect(state?.enabled).toBe(false);
    expect(state?.source).toBe('config');
    expect(state?.configValue).toBe(false);
  });

  it('lets per-feature env override config and the master env', async () => {
    const { config, flags } = makeFlags({
      KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG: 'true',
      [MASTER_ENV]: '1',
    });
    await config.set(EXPERIMENTAL_SECTION, { cli: { example_flag: false } });
    const state = flags.explain('example_flag');
    expect(state?.enabled).toBe(true);
    expect(state?.source).toBe('env');
    expect(state?.configValue).toBe(false);
  });

  it('lets per-feature env force a flag off against config and the master env', async () => {
    const { config, flags } = makeFlags({
      KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG: 'false',
      [MASTER_ENV]: '1',
    });
    await config.set(EXPERIMENTAL_SECTION, { cli: { example_flag: true } });
    const state = flags.explain('example_flag');
    expect(state?.enabled).toBe(false);
    expect(state?.source).toBe('env');
    expect(state?.configValue).toBe(true);
  });

  it('lets config override the master env', async () => {
    const { config, flags } = makeFlags({ [MASTER_ENV]: '1' });
    await config.set(EXPERIMENTAL_SECTION, { cli: { off_flag: false } });
    const state = flags.explain('off_flag');
    expect(state?.enabled).toBe(false);
    expect(state?.source).toBe('config');
    expect(state?.configValue).toBe(false);
  });

  it('lets the master env switch turn experimental flags on when nothing else is set', () => {
    const { flags } = makeFlags({ [MASTER_ENV]: '1' });
    const state = flags.explain('off_flag');
    expect(state?.enabled).toBe(true);
    expect(state?.source).toBe('master-env');
  });

  it('treats a falsy master env as unset', () => {
    const { flags } = makeFlags({ [MASTER_ENV]: '0' });
    const state = flags.explain('off_flag');
    expect(state?.enabled).toBe(false);
    expect(state?.source).toBe('default');
  });

  it('keeps a ga flag on for the master env, which only ever turns flags on', () => {
    const { flags } = makeFlags({ [MASTER_ENV]: '1' });
    expect(flags.explain('example_flag')?.enabled).toBe(true);
  });

  it('lets an explicit config value turn a ga flag off', async () => {
    const { config, flags } = makeFlags();
    await config.set(EXPERIMENTAL_SECTION, { cli: { example_flag: false } });
    expect(flags.enabled('example_flag')).toBe(false);
    expect(flags.explain('example_flag')?.source).toBe('config');
  });

  it('reads the beta master switch from config and reports it', async () => {
    const { config, flags } = makeFlags();
    expect(flags.betaState()).toMatchObject({ profile: 'cli', enabled: false, source: 'default' });
    await config.set(EXPERIMENTAL_SECTION, { cli: { beta: true } });
    expect(flags.betaState()).toMatchObject({ enabled: true, source: 'config', configValue: true });
  });

  it('turns a beta flag on through the beta master switch', async () => {
    const { config, flags } = makeFlags();
    expect(flags.enabled('beta_flag')).toBe(false);
    await config.set(EXPERIMENTAL_SECTION, { cli: { beta: true } });
    const state = flags.explain('beta_flag');
    expect(state?.enabled).toBe(true);
    expect(state?.source).toBe('beta-config');
    expect(state?.stage).toBe('beta');
  });

  it('turns a beta flag on through the master env', () => {
    const { flags } = makeFlags({ [MASTER_ENV]: '1' });
    const state = flags.explain('beta_flag');
    expect(state?.enabled).toBe(true);
    expect(state?.source).toBe('master-env');
  });

  it('lets the beta master switch win over an explicit off in config', async () => {
    const { config, flags } = makeFlags();
    await config.set(EXPERIMENTAL_SECTION, { cli: { beta: true, beta_flag: false } });
    expect(flags.enabled('beta_flag')).toBe(true);
  });

  it('falls back to config for a beta flag when the beta master switch is off', async () => {
    const { config, flags } = makeFlags();
    await config.set(EXPERIMENTAL_SECTION, { cli: { beta_flag: true } });
    const state = flags.explain('beta_flag');
    expect(state?.enabled).toBe(true);
    expect(state?.source).toBe('config');
  });

  it('resolves the profile and surface from the host identity', () => {
    const { flags } = makeFlags();
    expect(flags.profile).toBe('cli');
  });

  it('omits a flag that declares no stage for the current surface', () => {
    const { flagRegistry, flags } = makeFlags();
    flagRegistry.register({
      id: 'desktop_only',
      title: 'Desktop-only flag',
      description: 'Only meaningful on the desktop surface.',
      env: 'KIMI_CODE_EXPERIMENTAL_DESKTOP_ONLY',
      stages: { desktop: 'experimental' },
    });
    expect(flags.explainAll().map((state) => state.id)).not.toContain('desktop_only');
    expect(flags.enabled('desktop_only')).toBe(false);
    expect(flags.snapshot()['desktop_only']).toBe(false);
  });

  it('refreshes overrides when the experimental config section changes', async () => {
    const { config, flags } = makeFlags();
    expect(flags.enabled('example_flag')).toBe(true);
    await config.set(EXPERIMENTAL_SECTION, { cli: { example_flag: false } });
    expect(flags.enabled('example_flag')).toBe(false);
    await config.set(EXPERIMENTAL_SECTION, { cli: { example_flag: true } });
    expect(flags.enabled('example_flag')).toBe(true);
  });

  it('fires onDidChangeFlags when the experimental config section changes', async () => {
    const { config, flags } = makeFlags();
    let fired = 0;
    const subscription = flags.onDidChangeFlags(() => {
      fired += 1;
    });
    await config.set(EXPERIMENTAL_SECTION, { cli: { example_flag: false } });
    expect(fired).toBe(1);
    subscription.dispose();
  });

  it('ignores unrelated config section changes', async () => {
    const { config, flags } = makeFlags();
    await config.set('agent', { modelAlias: 'k2' });
    expect(flags.explain('off_flag')?.source).toBe('default');
  });

  it('supports imperative setConfigOverrides', () => {
    const { flags } = makeFlags();
    flags.setConfigOverrides({ example_flag: false });
    expect(flags.enabled('example_flag')).toBe(false);
    flags.setConfigOverrides(undefined);
    expect(flags.enabled('example_flag')).toBe(true);
  });

  it('fires onDidChangeFlags for imperative setConfigOverrides', () => {
    const { flags } = makeFlags();
    let fired = 0;
    const subscription = flags.onDidChangeFlags(() => {
      fired += 1;
    });
    flags.setConfigOverrides({ example_flag: false });
    expect(fired).toBe(1);
    subscription.dispose();
  });

  it('exposes snapshot / enabledIds / explainAll', () => {
    const { flags } = makeFlags();
    expect(flags.snapshot()).toEqual({ example_flag: true, off_flag: false, beta_flag: false });
    expect(flags.enabledIds()).toEqual(['example_flag']);
    expect(flags.explainAll().map((s) => s.id)).toEqual(['example_flag', 'off_flag', 'beta_flag']);
  });

  it('keeps a ga flag in exposedIds so it stays in session_started.experimental_flags', () => {
    const { flags } = makeFlags();
    expect(flags.exposedIds()).toEqual(['example_flag']);
  });

  it('filters enabled flags out of exposedIds when their isExposed predicate fails', () => {
    const { flagRegistry, flags } = makeFlags();
    flagRegistry.register({
      id: 'assembled_only',
      title: 'Assembled-only flag',
      description: 'Enabled but only exposed once its feature is assembled.',
      env: 'KIMI_CODE_EXPERIMENTAL_ASSEMBLED_ONLY',
      stages: { ...allSurfaces },
      isExposed: () => false,
    });
    flags.setConfigOverrides({ assembled_only: true, off_flag: true });

    expect(flags.enabledIds().toSorted()).toEqual([
      'assembled_only',
      'example_flag',
      'off_flag',
    ]);
    expect(flags.exposedIds()).toEqual(['example_flag', 'off_flag']);
    expect(flags.explain('assembled_only')?.active).toBe(false);
    expect(flags.explain('off_flag')?.active).toBe(true);
  });

  it('treats truthy env values case-insensitively', () => {
    const { flags } = makeFlags({ KIMI_CODE_EXPERIMENTAL_OFF_FLAG: 'YES' });
    expect(flags.enabled('off_flag')).toBe(true);
  });

  it('treats falsy env values case-insensitively', () => {
    const { flags } = makeFlags({ KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG: 'off' });
    expect(flags.enabled('example_flag')).toBe(false);
  });

  it('reads only the env name declared in the registry', () => {
    const { flags } = makeFlags({ KIMI_CODE_EXPERIMENTAL_UNKNOWN: 'false' });
    expect(flags.enabled('example_flag')).toBe(true);
  });

  it('ignores garbage env values', () => {
    const { flags } = makeFlags({ KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG: 'maybe' });
    expect(flags.enabled('example_flag')).toBe(true);
  });

  it('warns with the variable, original value and accepted values for garbage env', () => {
    const { flags, warnings } = makeFlags({ KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG: 'maybe' });
    expect(flags.enabled('example_flag')).toBe(true);
    expect(warnings).toHaveLength(1);
    expect(warnings[0]?.message).toContain('KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG');
    expect(warnings[0]?.message).toContain('maybe');
    expect(warnings[0]?.message).toContain('1/true/yes/on');
    expect(warnings[0]?.message).toContain('0/false/no/off');
  });

  it('does not warn for accepted env values', () => {
    const { warnings } = makeFlags({
      KIMI_CODE_EXPERIMENTAL_EXAMPLE_FLAG: 'YES',
      [MASTER_ENV]: 'off',
    });
    expect(warnings).toHaveLength(0);
  });

  it('warns for an invalid master env value', () => {
    const { flags, warnings } = makeFlags({ [MASTER_ENV]: 'sometimes' });
    expect(flags.enabled('example_flag')).toBe(true);
    expect(warnings).toHaveLength(1);
    expect(warnings[0]?.message).toContain(MASTER_ENV);
    expect(warnings[0]?.message).toContain('sometimes');
    expect(warnings[0]?.message).toContain('1/true/yes/on');
    expect(warnings[0]?.message).toContain('0/false/no/off');
  });

  it('ignores obsolete config ids outside the registry', async () => {
    const { config, flags } = makeFlags();
    await config.set(EXPERIMENTAL_SECTION, {
      cli: { obsolete_flag: false, example_flag: false },
    });

    expect(flags.snapshot()).toEqual({
      example_flag: false,
      off_flag: false,
      beta_flag: false,
    });
    expect(flags.explain('obsolete_flag')).toBeUndefined();
  });

  it('accepts a hyphenated config key for a registered flag id', async () => {
    const { config, flags } = makeFlags();
    await config.set(EXPERIMENTAL_SECTION, { cli: { 'off-flag': true } });
    expect(flags.enabled('off_flag')).toBe(true);
  });
});

describe('FlagService legacy tower migration', () => {
  let disposables: DisposableStore;
  let tempDir: string;

  const towerTestFlag: FlagDefinitionInput = {
    id: TOWER_FLAG_ID,
    title: 'Tower',
    description: 'Tower test flag.',
    env: TOWER_FLAG_ENV,
    stages: { tui: 'experimental', desktop: 'experimental', web: 'experimental' },
    effectTiming: 'restart',
  };

  beforeEach(() => {
    disposables = new DisposableStore();
    tempDir = mkdtempSync(join(tmpdir(), 'kimi-legacy-tower-migration-'));
  });

  afterEach(() => {
    disposables.dispose();
    rmSync(tempDir, { recursive: true, force: true });
  });

  function bootDiskFlags(options: {
    readonly homeDir?: string;
    readonly configPath?: string;
    readonly env?: NodeJS.ProcessEnv;
    readonly profile?: ExperimentalProfile;
  } = {}) {
    const targetHome = options.homeDir ?? tempDir;
    const targetConfigPath = options.configPath ?? join(targetHome, 'config.toml');
    const profile = options.profile ?? 'cli';
    const surface: ExperimentalSurface = profile === 'desktop' ? 'desktop' : 'tui';
    const base = stubBootstrap(targetHome, options.env ?? {}, { surface, experimentalProfile: profile });
    const store = disposables.add(new DisposableStore());
    const ix = store.add(new TestInstantiationService());
    ix.stub(IBootstrapService, {
      ...base,
      configPath: targetConfigPath,
      configKey: basename(targetConfigPath),
    });
    ix.stub(ILogService, stubLog());
    ix.stub(IFileSystemStorageService, new FileStorageService(targetHome));
    ix.set(IAtomicTomlDocumentStore, new SyncDescriptor(TomlAtomicDocumentStore));
    ix.set(IConfigRegistry, new SyncDescriptor(ConfigRegistry));
    ix.set(IConfigService, new SyncDescriptor(ConfigService));
    ix.set(IFlagRegistry, new SyncDescriptor(FlagRegistryService));
    ix.set(IFlagService, new SyncDescriptor(FlagService));
    ix.get(IFlagRegistry).register(towerTestFlag);
    const flags = ix.get(IFlagService);
    return { store, flags, startupTowerEnabled: flags.enabled(TOWER_FLAG_ID) };
  }

  it('stamps both profiles on fresh install without writing config.toml', async () => {
    const first = bootDiskFlags({ env: { [MASTER_ENV]: '1' }, profile: 'desktop' });
    await first.flags.ready;
    expect(existsSync(join(tempDir, 'config.toml'))).toBe(false);

    mkdirSync(join(tempDir, 'sessions'));
    writeFileSync(join(tempDir, 'config.toml'), 'default_model = "kimi-k2"\n', 'utf8');
    const second = bootDiskFlags({ env: { [MASTER_ENV]: '1' }, profile: 'cli' });
    await second.flags.ready;
    expect(readFileSync(join(tempDir, 'config.toml'), 'utf8')).toBe('default_model = "kimi-k2"\n');
  });

  it('migrates existing installations per profile while preserving comments and subsequent opt-outs', async () => {
    const configPath = join(tempDir, 'config.toml');
    writeFileSync(configPath, '# user comment\ndefault_model = "kimi-k2"\n', 'utf8');

    const cliRun = bootDiskFlags({ env: { [MASTER_ENV]: '1' }, profile: 'cli' });
    expect(cliRun.startupTowerEnabled).toBe(true);
    await cliRun.flags.ready;
    expect(cliRun.flags.explain(TOWER_FLAG_ID)).toMatchObject({
      enabled: true,
      source: 'config',
      configValue: true,
    });
    const cliText = readFileSync(configPath, 'utf8');
    expect(cliText).toContain('# user comment');
    expect(cliText).toContain('[experimental.cli]');
    expect(cliText).not.toContain('[experimental.desktop]');

    const desktopRun = bootDiskFlags({ env: { [MASTER_ENV]: '1' }, profile: 'desktop' });
    expect(desktopRun.startupTowerEnabled).toBe(true);
    await desktopRun.flags.ready;
    expect(readFileSync(configPath, 'utf8')).toContain('[experimental.desktop]');

    writeFileSync(configPath, '[experimental]\ntower = false\n', 'utf8');
    const afterOptOut = bootDiskFlags({ env: { [MASTER_ENV]: '1' }, profile: 'cli' });
    expect(afterOptOut.startupTowerEnabled).toBe(false);
    await afterOptOut.flags.ready;
    expect(readFileSync(configPath, 'utf8')).toContain('tower = false');
  });

  it('keeps tower active in memory without writing when config.toml is invalid or symlinked, and recovers once fixed', async () => {
    const configPath = join(tempDir, 'config.toml');
    writeFileSync(configPath, '[experimental\nbroken =', 'utf8');

    const broken = bootDiskFlags({ env: { [MASTER_ENV]: '1' } });
    expect(broken.startupTowerEnabled).toBe(true);
    await broken.flags.ready;
    expect(broken.flags.explain(TOWER_FLAG_ID)).toMatchObject({
      enabled: true,
      source: 'env',
      configValue: undefined,
    });
    expect(existsSync(join(tempDir, EXPERIMENTAL_MIGRATIONS_FILENAME))).toBe(false);

    await verifySymlinkMigration(tempDir, bootDiskFlags);

    rmSync(configPath, { force: true });
    writeFileSync(configPath, 'default_model = "kimi-k2"\n', 'utf8');
    const fixed = bootDiskFlags({ env: { [MASTER_ENV]: '1' } });
    await fixed.flags.ready;
    expect(readFileSync(configPath, 'utf8')).toContain('tower = true');
  });
});
