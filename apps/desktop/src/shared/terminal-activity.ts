export interface TerminalProcessInfo {
  pid: number;
  binary: string;
}

export interface TerminalActivity {
  id: string;
  state: 'idle' | 'busy' | 'unknown' | 'exited';
  binary: string;
  cwd: string;
  processes: TerminalProcessInfo[];
}

export interface NativeTerminalSshTarget {
  host: string;
  identityFile?: string;
}

export type TerminalShell = 'pwsh' | 'bash' | 'default';
export type TerminalSource = 'internal' | 'system';

export interface TerminalProfile {
  shell: TerminalShell;
  source: TerminalSource;
  exact?: boolean;
}

export interface TerminalRuntime {
  shell: TerminalShell;
  source: TerminalSource;
  path: string;
  name: string;
  version: string | null;
}

export interface TerminalRuntimeCatalog {
  windows: boolean;
  runtimes: TerminalRuntime[];
}

export interface NativeTerminalInfo {
  id: string;
  shell: string;
  cwd: string;
  runtime?: TerminalRuntime;
}

export function normalizeTerminalProfile(value: unknown): TerminalProfile | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const { shell, source, exact } = value as Record<string, unknown>;
  if (shell !== 'pwsh' && shell !== 'bash' && shell !== 'default') return undefined;
  if (source !== 'internal' && source !== 'system') return undefined;
  if (shell === 'default' && source !== 'system') return undefined;
  if (exact !== undefined && typeof exact !== 'boolean') return undefined;
  return exact ? { shell, source, exact } : { shell, source };
}

export function isTerminalRuntime(value: unknown): value is TerminalRuntime {
  if (!normalizeTerminalProfile(value)) return false;
  const { path, name, version } = value as Record<string, unknown>;
  return typeof path === 'string' && path !== '' && typeof name === 'string' && name !== '' &&
    (version === null || (typeof version === 'string' && version !== ''));
}

/** A menu selection pins its source. Preferences may fall back to the same shell elsewhere. */
export function selectTerminalRuntime(
  catalog: TerminalRuntimeCatalog,
  profile?: TerminalProfile,
): TerminalRuntime | undefined {
  const { runtimes } = catalog;
  const preferred = profile ?? (catalog.windows
    ? { shell: 'pwsh', source: 'internal' } as const
    : { shell: 'default', source: 'system' } as const);
  const matching = runtimes.filter(runtime => runtime.shell === preferred.shell);
  const selected = matching.find(runtime => runtime.source === preferred.source);
  if (selected || profile?.exact) return selected;
  return matching[0] ?? (profile ? undefined : runtimes.find(runtime => runtime.shell === 'default'));
}

export interface NativeTerminalCreateOptions {
  profile?: TerminalProfile;
  cwd?: string;
  cols?: number;
  rows?: number;
  ssh?: NativeTerminalSshTarget;
}

export interface NativeTerminalBridge {
  inspectNativeTerminals?: (ids: string[]) => Promise<TerminalActivity[]>;
  getNativeTerminalRuntimes?: () => Promise<TerminalRuntimeCatalog>;
  createNativeTerminal: (opts?: NativeTerminalCreateOptions) => Promise<NativeTerminalInfo>;
  nativeTerminalInput: (id: string, data: string) => void;
  nativeTerminalResize: (id: string, cols: number, rows: number) => void;
  closeNativeTerminal: (id: string) => void;
  onNativeTerminalOutput: (cb: (id: string, data: string) => void) => () => void;
  onNativeTerminalExit: (cb: (id: string, exitCode: number | null) => void) => () => void;
}

export function normalizeTerminalSshTarget(value: unknown): NativeTerminalSshTarget | undefined {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const raw = value as Record<string, unknown>;
  if (typeof raw['host'] !== 'string' || raw['host'] === '' || raw['host'].startsWith('-')) return undefined;
  const identityFile = typeof raw['identityFile'] === 'string' && raw['identityFile'] !== '' ? raw['identityFile'] : undefined;
  return identityFile === undefined ? { host: raw['host'] } : { host: raw['host'], identityFile };
}

export function isTerminalActivityList(value: unknown): value is TerminalActivity[] {
  return Array.isArray(value) && value.every(item =>
    item !== null && typeof item === 'object' && typeof item.id === 'string' &&
    ['idle', 'busy', 'unknown', 'exited'].includes(item.state) &&
    typeof item.binary === 'string' && typeof item.cwd === 'string' &&
    Array.isArray(item.processes) && item.processes.every((process: unknown) => {
      if (process === null || typeof process !== 'object') return false;
      const entry = process as Record<string, unknown>;
      return Number.isSafeInteger(entry['pid']) && (entry['pid'] as number) > 0 && typeof entry['binary'] === 'string';
    }),
  );
}
