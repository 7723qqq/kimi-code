import { homedir } from 'node:os';

import type { KimiHostIdentity } from '@moonshot-ai/kimi-code-account';
import { join } from 'pathe';

import type { ServiceIdentifier } from '#/_base/di/instantiation';
import type { ScopeSeed } from '#/_base/di/scope';
import type { ExperimentalProfile, ExperimentalSurface } from '#/app/flag/flagRegistry';
import type { ClientKind } from '#/app/clientKind/clientKind';

import { IBootstrapOptions } from './tokens';
import { resolveKimiHome } from './home';

export { IBootstrapOptions, IBootstrapService } from './tokens';

export type HostUiCapability = 'update_panel';

export interface PluginNodeRunner {
  readonly command: string;
  readonly args: readonly string[];
}

export interface HostArgs {
  readonly agentFiles?: readonly string[];
  readonly skillDirs?: readonly string[];
  readonly requestHeaders: Readonly<Record<string, string>>;
  readonly displayName?: string;
  readonly replyRendering?: string;
  readonly nonInteractive?: boolean;
  readonly uiCapabilities?: readonly HostUiCapability[];
  readonly pluginNodeRunner?: PluginNodeRunner;
  readonly surface?: ExperimentalSurface;
  readonly experimentalProfile?: ExperimentalProfile;
  readonly clientKind?: ClientKind;
}

export interface HostArgsInput {
  readonly agentFiles?: readonly string[];
  readonly skillDirs?: readonly string[];
  readonly requestHeaders?: Readonly<Record<string, string>>;
  readonly displayName?: string;
  readonly replyRendering?: string;
  readonly nonInteractive?: boolean;
  readonly uiCapabilities?: readonly HostUiCapability[];
  readonly pluginNodeRunner?: PluginNodeRunner;
  readonly surface?: ExperimentalSurface;
  readonly experimentalProfile?: ExperimentalProfile;
  readonly clientKind?: ClientKind;
}

export function resolveExperimentalSurface(
  identity?: KimiHostIdentity,
  explicit?: ExperimentalSurface,
): ExperimentalSurface {
  if (explicit !== undefined) return explicit;
  if (identity?.platform === 'kimi_code_desktop') return 'desktop';
  if (identity?.userAgentSuffix === 'web') return 'web';
  return 'tui';
}

export function resolveExperimentalProfile(
  identity?: KimiHostIdentity,
  surface?: ExperimentalSurface,
  explicit?: ExperimentalProfile,
): ExperimentalProfile {
  if (explicit !== undefined) return explicit;
  if (identity?.platform === 'kimi_code_desktop' || surface === 'desktop') return 'desktop';
  return 'cli';
}

export function resolveHostArgs(
  input: HostArgsInput | undefined,
  identity?: KimiHostIdentity,
): HostArgs {
  const surface = resolveExperimentalSurface(identity, input?.surface);
  return {
    agentFiles: input?.agentFiles,
    skillDirs: input?.skillDirs,
    requestHeaders: input?.requestHeaders ?? {},
    displayName: input?.displayName,
    replyRendering: input?.replyRendering,
    nonInteractive: input?.nonInteractive,
    uiCapabilities: input?.uiCapabilities,
    pluginNodeRunner: input?.pluginNodeRunner,
    surface,
    experimentalProfile: resolveExperimentalProfile(
      identity,
      surface,
      input?.experimentalProfile,
    ),
    clientKind: input?.clientKind,
  };
}

export type PersistenceScopeName =
  | 'config'
  | 'sessions'
  | 'blobs'
  | 'store'
  | 'logs'
  | 'cache'
  | 'credentials';

export interface BootstrapInput {
  readonly homeDir?: string;
  readonly configPath?: string;
  readonly env?: NodeJS.ProcessEnv;
  readonly osHomeDir?: string;
  readonly platform?: NodeJS.Platform;
  readonly arch?: string;
  readonly cwd?: string;
  readonly clientIdentity: KimiHostIdentity;
  readonly args?: HostArgsInput;
}

export function resolveBootstrapOptions(input: BootstrapInput): IBootstrapOptions {
  const env = input.env ?? process.env;
  const osHomeDir = input.osHomeDir ?? homedir();
  const homeDir = resolveKimiHome(input.homeDir, env, osHomeDir);
  const configPath = input.configPath ?? join(homeDir, 'config.toml');
  return {
    homeDir,
    configPath,
    osHomeDir,
    platform: input.platform ?? process.platform,
    arch: input.arch ?? process.arch,
    cwd: input.cwd ?? process.cwd(),
    env,
    clientIdentity: input.clientIdentity,
    args: resolveHostArgs(input.args, input.clientIdentity),
  };
}

export function bootstrapSeed(input: BootstrapInput): ScopeSeed {
  return [[IBootstrapOptions as ServiceIdentifier<unknown>, resolveBootstrapOptions(input)]];
}

export { ensureKimiHome, resolveConfigPath, resolveKimiHome } from './home';
