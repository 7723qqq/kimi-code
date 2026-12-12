import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import {
  getLiveSessionById,
  IAgentFullCompactionService,
  IAgentLifecycleService,
  IEnvironmentService,
  ISessionManager,
  MAIN_AGENT_ID,
} from '@moonshot-ai/agent-core-v2';
import { afterAll, beforeAll, describe, expect, it } from 'bun:test';

import { type RunningServer, startServer } from '../src/start';
import { waitForAssertion } from './helpers/waitFor';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';
import { authHeaders } from './helpers/auth';

const require = createRequire(import.meta.url);

interface Envelope<T> {
  code: number;
  msg: string;
  data: T;
  request_id: string;
}

interface RuntimeBindingWire {
  workspace_id: string;
  runtime_id: string;
}

interface SessionWire {
  id: string;
  workspace_id: string;
  workspace_root?: string;
}

function resolveExecServerFixture(): string {
  const packageJson = require.resolve('@moonshot-ai/agent-core-v2/package.json');
  return join(dirname(packageJson), 'test', 'remote', 'fixtures', 'exec-server-child.ts');
}

function configToml(defaultCwd: string): string {
  const node = process.execPath;
  const fixture = resolveExecServerFixture();
  return [
    '[environments.loop]',
    `command = ${JSON.stringify(node)}`,
    `args = ${JSON.stringify([fixture])}`,
    'env = { EXEC_SERVER_VERSION = "9.9.9-test" }',
    `defaultCwd = ${JSON.stringify(defaultCwd)}`,
    '',
  ].join('\n');
}

function stubCompacting(service: IAgentFullCompactionService): () => void {
  const originalDescriptor = Object.getOwnPropertyDescriptor(service, 'compacting');
  Object.defineProperty(service, 'compacting', {
    configurable: true,
    get: () => ({}) as never,
  });
  return () => {
    if (originalDescriptor === undefined) {
      delete (service as unknown as Record<string, unknown>)['compacting'];
      return;
    }
    Object.defineProperty(service, 'compacting', originalDescriptor);
  };
}

describe('server-v2 /api/v1 environment routes', () => {
  describe('with a loopback command environment', () => {
    let server: RunningServer | undefined;
    let home: string | undefined;
    let base: string;

    beforeAll(async () => {
      home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-environment-on-'));
      await writeFile(join(home, 'config.toml'), configToml(home), 'utf-8');
      process.env['KIMI_CODE_WATCH'] = '1';
      server = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
      });
      base = `http://127.0.0.1:${server.port}`;
    });

    afterAll(async () => {
      if (server !== undefined) {
        await server.close();
        server = undefined;
      }
      delete process.env['KIMI_CODE_WATCH'];
      if (home !== undefined) {
        await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
        home = undefined;
      }
    });

    async function call<T>(method: string, path: string, body?: unknown): Promise<{ status: number; body: Envelope<T> }> {
      const hasBody = body !== undefined;
      const res = await fetch(`${base}${path}`, {
        method,
        headers: authHeaders(server as RunningServer, hasBody ? { 'content-type': 'application/json' } : {}),
        body: hasBody ? JSON.stringify(body) : undefined,
      } as never);
      return { status: res.status, body: (await res.json()) as Envelope<T> };
    }

    async function createSession(): Promise<string> {
      const created = await call<SessionWire>('POST', '/api/v1/sessions', { metadata: { cwd: home as string } });
      expect(created.body.code).toBe(0);
      return created.body.data.id;
    }

    it('reads and switches the main agent runtime binding', async () => {
      const id = await createSession();

      const initial = await call<RuntimeBindingWire>('GET', `/api/v1/sessions/${id}/runtime`);
      expect(initial.body.code).toBe(0);
      expect(initial.body.data.runtime_id).toBe('local');
      expect(initial.body.data.workspace_id.length).toBeGreaterThan(0);

      await server!.core.accessor.get(ISessionManager).create({
        workDir: home as string,
        environmentId: 'loop',
        environmentCwd: home,
        ensureMainAgent: true,
      });
      await waitForAssertion(() => {
        const loop = server!.core.accessor.get(IEnvironmentService).snapshot().environments
          .find((environment) => environment.environmentId === 'loop');
        expect(loop?.status).toBe('ready');
      }, { timeout: 30_000 });

      const switched = await call<RuntimeBindingWire>('POST', `/api/v1/sessions/${id}/runtime`, {
        runtime_id: 'loop',
      });
      expect(switched.body.code).toBe(0);
      expect(switched.body.data.runtime_id).toBe('loop');
      expect(switched.body.data.workspace_id).toBe(initial.body.data.workspace_id);

      const after = await call<RuntimeBindingWire>('GET', `/api/v1/sessions/${id}/runtime`);
      expect(after.body.data.runtime_id).toBe('loop');
    }, 90_000);

    it('reports an unknown runtime id and an unknown session', async () => {
      const id = await createSession();

      const ghost = await call<null>('POST', `/api/v1/sessions/${id}/runtime`, {
        runtime_id: 'ghost',
      });
      expect(ghost.body.code).toBe(40420);

      const unknownBody = await call<null>('POST', `/api/v1/sessions/${id}/runtime`, {
        runtime_id: 'loop',
        extra: true,
      });
      expect(unknownBody.body.code).toBe(40001);

      const missing = await call<null>('GET', '/api/v1/sessions/does-not-exist/runtime');
      expect(missing.body.code).toBe(40401);
    }, 90_000);

    it('refuses to switch the runtime while the session is busy', async () => {
      const id = await createSession();
      const initial = await call<RuntimeBindingWire>('GET', `/api/v1/sessions/${id}/runtime`);
      expect(initial.body.data.runtime_id).toBe('local');

      const session = getLiveSessionById(server!.core.accessor, id)!;
      const agent = session.accessor.get(IAgentLifecycleService).handleOf(MAIN_AGENT_ID)!;
      const restore = stubCompacting(agent.accessor.get(IAgentFullCompactionService));

      try {
        const busy = await call<null>('POST', `/api/v1/sessions/${id}/runtime`, {
          runtime_id: 'loop',
        });
        expect(busy.body.code).toBe(40901);

        const unchanged = await call<RuntimeBindingWire>('GET', `/api/v1/sessions/${id}/runtime`);
        expect(unchanged.body.data.runtime_id).toBe('local');
      } finally {
        restore();
      }
    }, 90_000);
  });
});
