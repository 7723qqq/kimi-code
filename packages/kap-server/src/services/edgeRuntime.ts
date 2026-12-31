import {
  activateEdgeRuntimeForHost,
  getActiveNativeEdgeRuntime,
  stopBuiltInEdgeRuntimeForHost,
} from '@moonshot-ai/agent-core-v2';

type NativeRuntime = NonNullable<ReturnType<typeof getActiveNativeEdgeRuntime>>;

interface EdgeRuntimeHost {
  current(): NativeRuntime | undefined;
  activate(env: NodeJS.ProcessEnv): ReturnType<typeof activateEdgeRuntimeForHost>;
  stop(): Promise<void>;
}

interface EdgeRuntimeLease {
  close(): Promise<void>;
}

const INACTIVE_LEASE: EdgeRuntimeLease = { close: () => Promise.resolve() };

export function createServerEdgeRuntimeManager(
  host: EdgeRuntimeHost = {
    current: getActiveNativeEdgeRuntime,
    activate: activateEdgeRuntimeForHost,
    stop: stopBuiltInEdgeRuntimeForHost,
  },
): { acquire(env: NodeJS.ProcessEnv): Promise<EdgeRuntimeLease> } {
  const leases = new Map<NativeRuntime, { users: number; owned: boolean }>();
  let tail = Promise.resolve();
  const enqueue = <T>(operation: () => Promise<T>): Promise<T> => {
    const run = tail.then(operation);
    tail = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  };

  return {
    acquire: (env) => {
      const mode = env['KIMI_CODE_EDGE_LLM_MODE']?.trim().toLowerCase();
      const enabled = env['KIMI_CODE_EDGE_LLM_ENABLED']?.trim().toLowerCase();
      if (
        mode === 'off' || mode === 'none' || mode === 'disabled' ||
        enabled === '0' || enabled === 'false' || enabled === 'no'
      ) {
        return Promise.resolve(INACTIVE_LEASE);
      }
      return enqueue(async () => {
        const previous = host.current();
        const activation = await host.activate(env);
        const runtime = activation.builtInNativeActive ? host.current() : undefined;
        if (runtime === undefined) return INACTIVE_LEASE;
        let lease = leases.get(runtime);
        if (lease === undefined) {
          lease = { users: 0, owned: previous !== runtime };
          leases.set(runtime, lease);
        }
        lease.users += 1;
        const state = lease;
        let closing: Promise<void> | undefined;
        return {
          close: () => {
            closing ??= enqueue(async () => {
              state.users -= 1;
              if (state.users > 0) return;
              leases.delete(runtime);
              if (state.owned && host.current() === runtime) await host.stop();
            });
            return closing;
          },
        };
      });
    },
  };
}

export const serverEdgeRuntime = createServerEdgeRuntimeManager();
