import { mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { mkdir, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';

import { join } from 'pathe';
import { afterEach, describe, expect, it } from 'bun:test';

import { Event } from '#/_base/event';
import type { IEnvironmentService } from '#/app/environment/environment';
import { projectDirAt } from '#/app/project/projectWorkDir';
import { noopTelemetryService } from '#/app/telemetry/telemetry';
import type { McpServerConfig } from '#/mcpCore/config-schema';
import { McpOAuthService } from '#/mcpCore/oauth/service';
import { FakeEnvironment } from '#/environment/fakeEnvironment';
import { HostFileSystem } from '#/os/backends/host/hostFsService';
import { HostProcessService } from '#/os/backends/host/hostProcessService';
import type { ProgramDependencies } from '#/program/programDependencies';
import { ProgramMcpSets } from '#/program/programMcpSets';
import type { IProjectContext } from '#/project/projectContext/projectContext';
import type { IProjectDirs } from '#/project/projectDirs/projectDirs';
import type { WorkspaceTrustChange } from '#/project/projectTrust/projectTrust';

import { stubLog } from '../_base/log/stubs';
import { stubAgentIdentity } from '../app/agentIdentity/stubs';
import { linkedWorktree, mainCheckout } from '../app/git/checkoutLayouts';
import { createMemoryMcpOAuthStore } from '../mcpCore/stubs';

function disabledServer(): McpServerConfig {
  return { transport: 'stdio', command: 'never-runs', enabled: false };
}

async function writeMcpJson(dir: string, servers: Record<string, McpServerConfig>): Promise<void> {
  await mkdir(dir, { recursive: true });
  await writeFile(join(dir, '.mcp.json'), JSON.stringify({ mcpServers: servers }), 'utf8');
}

describe('ProgramMcpSets', () => {
  const cleanup: string[] = [];
  const setsList: ProgramMcpSets[] = [];
  const oauth = new McpOAuthService({ store: createMemoryMcpOAuthStore() });

  afterEach(async () => {
    await Promise.all(setsList.map((sets) => sets.dispose()));
    await oauth.dispose();
    rmSync(cleanup[0] ?? '', { recursive: true, force: true });
    rmSync(cleanup[1] ?? '', { recursive: true, force: true });
    cleanup.length = 0;
    setsList.length = 0;
  });

  function tempDir(prefix: string): string {
    const dir = realpathSync(mkdtempSync(join(tmpdir(), prefix)));
    cleanup.push(dir);
    return dir;
  }

  function createSets(primary: string, homeDir: string): ProgramMcpSets {
    const environment = Object.assign(
      new FakeEnvironment({ environmentId: 'local', generation: 'test' }, { capabilities: ['process'] }),
      { process: new HostProcessService() },
    );
    const lease = { environment, track: <T,>(resource: T): T => resource, dispose: () => {} };
    const dependencies = {
      bootstrap: { homeDir },
      config: { ready: Promise.resolve(), onDidSectionChange: Event.None, get: () => undefined },
      configStore: { onDidWrite: Event.None },
      identity: stubAgentIdentity(),
      log: stubLog(),
      oauth,
      plugins: {
        enabledMcpServers: async () => ({}),
        enabledManagedMcpServers: () => Promise.resolve({}),
        mcpServerEntries: async () => [],
        onDidReload: Event.None,
      },
      sessionManager: { current: undefined, onDidChange: Event.None },
      telemetry: noopTelemetryService,
      workspaces: {
        projectDirAt: ({ root }: { readonly root: string }, dir: string) =>
          projectDirAt(root, dir, { fs: new HostFileSystem(), homeDirs: [homeDir] }),
      },
    } as unknown as ProgramDependencies;
    const sets = new ProgramMcpSets(
      {
        _serviceBrand: undefined,
        inspect: () => environment,
        acquire: () => lease,
        acquireWhenReady: async () => lease,
      } as unknown as IEnvironmentService,
      { workspaceId: 'workspace' } as IProjectContext,
      dependencies,
      new HostFileSystem(),
      {
        ready: Promise.resolve(),
        get primary() {
          return primary;
        },
        onDidChange: Event.None,
      } as unknown as IProjectDirs,
      {
        _serviceBrand: undefined,
        ready: Promise.resolve(),
        get: async () => true,
        isTrusted: () => true,
        trust: async () => undefined,
        untrust: async () => undefined,
        onDidChange: Event.None as Event<WorkspaceTrustChange>,
      },
    );
    setsList.push(sets);
    return sets;
  }

  it('serves primary, linked worktree and missing workdirs from separate sets with effective work dirs', async () => {
    const checkout = tempDir('kimi-mcp-sets-checkout-');
    const homeDir = tempDir('kimi-mcp-sets-home-');
    mainCheckout(checkout);
    const worktree = linkedWorktree(join(checkout, '.git'), join(tempDir('kimi-mcp-sets-wt-'), 'feature'));
    await writeMcpJson(checkout, { main: disabledServer() });
    await writeMcpJson(worktree, { worktree: disabledServer() });
    const sets = createSets(checkout, homeDir);
    const worktreeSrc = join(worktree, 'src');
    const nested = join(checkout, 'nested');
    await mkdir(worktreeSrc, { recursive: true });
    await mkdir(nested, { recursive: true });

    const primary = await sets.acquire();
    const atWorktree = await sets.acquire(worktreeSrc);
    const atMissing = await sets.acquire(join(checkout, 'gone'));

    expect((await sets.acquire(nested)).service).toBe(primary.service);
    expect(atWorktree.service).not.toBe(primary.service);
    expect((await sets.acquire(worktree)).service).toBe(atWorktree.service);
    expect(atMissing.service).not.toBe(primary.service);
    expect((await sets.acquire(join(checkout, 'gone'))).service).toBe(atMissing.service);
    expect(Object.keys(sets.servers())).toEqual(['main']);
    await expect(sets.effectiveWorkDir()).resolves.toBe(checkout);
    expect(realpathSync.native(await sets.effectiveWorkDir(worktreeSrc))).toBe(realpathSync.native(worktree));
    await expect(sets.effectiveWorkDir(join(checkout, 'gone'))).resolves.toBe(join(checkout, 'gone'));
    primary.dispose();
    atWorktree.dispose();
    atMissing.dispose();
  });
});
