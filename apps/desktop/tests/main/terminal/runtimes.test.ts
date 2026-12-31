import { describe, expect, it, vi } from 'vitest';
import { parseTerminalVersion, terminalRuntimePaths } from '../../../src/main/terminal/runtimes';
import { normalizeTerminalProfile, selectTerminalRuntime } from '../../../src/shared/terminal-activity';

vi.mock('electron', () => ({ app: {} }));
vi.mock('../../../src/main/diagnostics/log', () => ({
  log: { info: vi.fn<(message: string) => void>() },
}));

const bundledBash = 'C:\\app\\windows-bash\\usr\\bin\\bash.exe';
const gitBash = 'C:\\Program Files\\Git\\usr\\bin\\bash.exe';
const pwsh = 'C:\\Program Files\\PowerShell\\7\\pwsh.exe';
const managedPowerShell = 'C:\\home\\shells\\pwsh-7.6.9\\pwsh.exe';
const legacy = 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe';

function windows(files: string[]) {
  return terminalRuntimePaths({
    windows: true, env: { Path: 'C:\\Windows\\System32;.;relative' },
    bundledBash, managedPowerShell,
    defaultShell: files.includes(pwsh) ? pwsh : legacy,
    isFile: file => files.includes(file),
  });
}

describe('local terminal runtime discovery', () => {
  it('uses both source preferences, allowing only a same-shell fallback for a saved preference', () => {
    const catalog = windows([bundledBash, gitBash, managedPowerShell, pwsh]);
    expect(selectTerminalRuntime(catalog)?.path).toBe(managedPowerShell);
    expect(selectTerminalRuntime(catalog, { shell: 'pwsh', source: 'system' })?.path).toBe(pwsh);
    expect(selectTerminalRuntime(catalog, { shell: 'bash', source: 'internal' })?.path).toBe(bundledBash);
    expect(selectTerminalRuntime(catalog, { shell: 'bash', source: 'system' })?.path).toBe(gitBash);
    const system = windows([gitBash]);
    expect(selectTerminalRuntime(system, { shell: 'bash', source: 'internal' })?.path).toBe(gitBash);
    expect(selectTerminalRuntime(system, { shell: 'bash', source: 'internal', exact: true })).toBeUndefined();
    expect(selectTerminalRuntime(system, { shell: 'pwsh', source: 'internal' })).toBeUndefined();
    expect(selectTerminalRuntime(system)?.path).toBe(legacy);
  });

  it('does not mistake WSL, relative tools or Windows PowerShell for a selected runtime', () => {
    const catalog = windows(['C:\\Windows\\System32\\bash.exe', 'relative\\pwsh.exe', legacy]);
    expect(catalog.runtimes.map(item => item.shell)).toEqual(['default']);
    expect(normalizeTerminalProfile({ shell: 'custom', source: 'system' })).toBeUndefined();
    expect(normalizeTerminalProfile({ shell: 'bash', source: 'system', path: 'custom' }))
      .toEqual({ shell: 'bash', source: 'system' });
  });

  it('keeps a POSIX login shell as default and still supports explicit Bash', () => {
    const catalog = terminalRuntimePaths({
      windows: false, env: { PATH: '/opt/bin:/usr/bin' }, defaultShell: '/bin/zsh',
      isFile: path => path === '/usr/bin/bash',
    });
    expect(selectTerminalRuntime(catalog)?.path).toBe('/bin/zsh');
    expect(selectTerminalRuntime(catalog, { shell: 'bash', source: 'system' })?.path).toBe('/usr/bin/bash');
  });

  it('only reports versions from actual version banners, not manifest pins or unrelated text', () => {
    expect(parseTerminalVersion('pwsh', 'PowerShell 7.6.1\r\n')).toBe('7.6.1');
    expect(parseTerminalVersion('bash', 'GNU bash, version 5.3.2(1)-release (x86_64-pc-msys)')).toBe('5.3.2');
    expect(parseTerminalVersion('pwsh', 'Windows PowerShell 5.1.0')).toBeNull();
    expect(parseTerminalVersion('bash', 'not available')).toBeNull();
  });
});
