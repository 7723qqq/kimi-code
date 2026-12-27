import { isIPv4, Socket } from 'node:net';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { TestkitError } from '#/errors';

export interface NetworkGuard {
  violations(): readonly string[];
  assertNoViolations(): void;
  uninstall(): void;
}

export interface NetworkGuardOptions {
  readonly allowHosts?: readonly string[];
  readonly onViolation?: (target: string) => void;
}

export const NETWORK_LOG_ENV = 'TESTKIT_NETWORK_LOG';
export const FETCH_STUBS_ENV = 'TESTKIT_FETCH_STUBS';
export const NETWORK_GUARD_PRELOAD = pathToFileURL(join(import.meta.dirname, 'network-preload.ts'));

export interface FetchStub {
  readonly method: string;
  readonly url: string;
  readonly status: number;
  readonly prefix?: boolean;
}

export function matchesFetchStub(stub: FetchStub, method: string, url: string): boolean {
  if (stub.method.toUpperCase() !== method.toUpperCase()) return false;
  return stub.prefix === true ? url.startsWith(stub.url) : stub.url === url;
}

export function networkGuardEnv(log: string, stubs: readonly FetchStub[] = []): Record<string, string> {
  return { [NETWORK_LOG_ENV]: log, ...(stubs.length === 0 ? {} : { [FETCH_STUBS_ENV]: JSON.stringify(stubs) }) };
}

type Connect = (this: Socket, ...args: unknown[]) => Socket;

interface GuardScope {
  readonly hosts: ReadonlySet<string>;
  readonly onViolation?: (target: string) => void;
}

interface InstalledGuard {
  readonly original: Connect;
  originalFetch?: typeof fetch;
  originalWebSocket?: typeof WebSocket;
  originalXhrOpen?: unknown;
  originalXhrSend?: unknown;
  readonly violations: string[];
  readonly scopes: GuardScope[];
}

let installed: InstalledGuard | undefined;

export function installNetworkGuard(options: NetworkGuardOptions = {}): NetworkGuard {
  const guard = installed ?? install();
  const allowHosts = new Set(options.allowHosts?.map((host) => host.toLowerCase()));
  const scope = { hosts: allowHosts, onViolation: options.onViolation };
  guard.scopes.push(scope);
  return {
    violations: () => [...guard.violations],
    assertNoViolations: () => {
      if (guard.violations.length === 0) return;
      throw new TestkitError(
        [
          `The test tried to reach ${guard.violations.length} non-loopback address(es); tests must stay offline:`,
          ...guard.violations.map((violation) => `- ${violation}`),
          'Point the code under test at a fake (for example the testkit fake model) instead of a real service.',
        ].join('\n'),
      );
    },
    uninstall: () => {
      const index = guard.scopes.indexOf(scope);
      if (index < 0) return;
      guard.scopes.splice(index, 1);
      if (guard.scopes.length > 0) return;
      Socket.prototype.connect = guard.original as typeof Socket.prototype.connect;
      if (guard.originalFetch !== undefined) globalThis.fetch = guard.originalFetch;
      if (guard.originalWebSocket !== undefined) globalThis.WebSocket = guard.originalWebSocket;
      const xhr = (globalThis as unknown as { XMLHttpRequest?: { prototype: Record<string, unknown> } }).XMLHttpRequest;
      if (guard.originalXhrOpen !== undefined && guard.originalXhrSend !== undefined && xhr !== undefined) {
        xhr.prototype['open'] = guard.originalXhrOpen;
        xhr.prototype['send'] = guard.originalXhrSend;
      }
      installed = undefined;
    },
  };
}

function recordViolation(guard: InstalledGuard, target: Target): string {
  const description = `${target.host}:${target.port ?? '?'}`;
  guard.violations.push(description);
  for (const scope of guard.scopes) scope.onViolation?.(description);
  return description;
}

function blockedUrlTarget(raw: string, guard: InstalledGuard): Target | undefined {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return undefined;
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:' && url.protocol !== 'ws:' && url.protocol !== 'wss:') {
    return undefined;
  }
  const host = url.hostname.replace(/^\[|\]$/g, '');
  if (isLoopback(host) || guard.scopes.some(({ hosts }) => hosts.has(host.toLowerCase()))) return undefined;
  const port = url.port === '' ? (url.protocol === 'https:' || url.protocol === 'wss:' ? 443 : 80) : Number(url.port);
  return { host, port };
}

function install(): InstalledGuard {
  const descriptor = Object.getOwnPropertyDescriptor(Socket.prototype, 'connect');
  const original = descriptor?.value as Connect;
  const originalFetch = globalThis.fetch;
  const guard: InstalledGuard = { original, originalFetch, violations: [], scopes: [] };
  const patched: Connect = function guardedConnect(this: Socket, ...args: unknown[]): Socket {
    const target = tcpTargetOf(args);
    if (target === undefined || isLoopback(target.host) || guard.scopes.some(({ hosts }) => hosts.has(target.host.toLowerCase()))) {
      return Reflect.apply(original, this, args) as Socket;
    }
    const description = recordViolation(guard, target);
    process.nextTick(() => {
      this.destroy(Object.assign(new Error(`testkit network guard blocked a connection to ${description}`), { code: 'ECONNREFUSED' }));
    });
    return this;
  };
  Socket.prototype.connect = patched as typeof Socket.prototype.connect;
  const bunDom = typeof Bun !== 'undefined' && (globalThis as { document?: unknown }).document !== undefined;
  if (bunDom) {
  globalThis.fetch = ((input: Parameters<typeof fetch>[0], init?: Parameters<typeof fetch>[1]): Promise<Response> => {
    const raw = input instanceof Request ? input.url : input instanceof URL ? input.href : String(input);
    const target = blockedUrlTarget(raw, guard);
    if (target === undefined) return originalFetch(input, init);
    const description = recordViolation(guard, target);
    return Promise.reject(
      new TypeError('fetch failed', {
        cause: Object.assign(new Error(`testkit network guard blocked a connection to ${description}`), { code: 'ECONNREFUSED' }),
      }),
    );
  }) as typeof fetch;
  const originalWebSocket = (globalThis as { WebSocket?: typeof WebSocket }).WebSocket;
  if (originalWebSocket !== undefined) {
    guard.originalWebSocket = originalWebSocket;
    const GuardedWebSocket = function GuardedWebSocket(url: string | URL, protocols?: string | string[]): unknown {
      const raw = url instanceof URL ? url.href : String(url);
      const target = blockedUrlTarget(raw, guard);
      if (target === undefined) return new originalWebSocket(url, protocols);
      recordViolation(guard, target);
      const events = new EventTarget();
      const socket = Object.assign(events, {
        url: raw,
        readyState: 3,
        close: () => undefined,
        send: () => undefined,
      });
      queueMicrotask(() => {
        try {
          events.dispatchEvent(new Event('error'));
        } catch (error) {
          void error;
        }
      });
      return socket;
    } as unknown as typeof WebSocket;
    Object.setPrototypeOf(GuardedWebSocket, originalWebSocket);
    GuardedWebSocket.prototype = originalWebSocket.prototype;
    globalThis.WebSocket = GuardedWebSocket;
  }
  const xhr = (globalThis as unknown as { XMLHttpRequest?: { prototype: Record<string, unknown> } }).XMLHttpRequest;
  if (xhr !== undefined) {
    const open = xhr.prototype['open'];
    const send = xhr.prototype['send'];
    if (typeof open === 'function' && typeof send === 'function') {
      guard.originalXhrOpen = open;
      guard.originalXhrSend = send;
      const blocked = new WeakMap<object, Target>();
      xhr.prototype['open'] = function guardedXhrOpen(method: unknown, url: unknown, ...rest: unknown[]): unknown {
        const self = this as object;
        const raw = url instanceof URL ? url.href : typeof url === 'string' ? url : undefined;
        const target = raw === undefined ? undefined : blockedUrlTarget(raw, guard);
        if (target === undefined) blocked.delete(self);
        else blocked.set(self, target);
        return Reflect.apply(open, self, [method, url, ...rest]);
      };
      xhr.prototype['send'] = function guardedXhrSend(...args: unknown[]): unknown {
        const self = this as object;
        const target = blocked.get(self);
        if (target !== undefined) {
          recordViolation(guard, target);
          queueMicrotask(() => {
            try {
              (self as unknown as EventTarget).dispatchEvent(new Event('error'));
            } catch (error) {
              void error;
            }
          });
          return undefined;
        }
        return Reflect.apply(send, self, args);
      };
    }
  }
  }
  installed = guard;
  return guard;
}

interface Target {
  readonly host: string;
  readonly port?: number | string;
}

export function tcpTargetOf(args: readonly unknown[]): Target | undefined {
  const first = Array.isArray(args[0]) ? (args[0] as readonly unknown[])[0] : args[0];
  if (typeof first === 'string' || typeof first === 'number') {
    if (typeof first === 'string') {
      const port = Number(first);
      if (first.trim() === '' || !Number.isInteger(port) || port < 0 || port > 65535) return undefined;
    }
    const host = typeof args[1] === 'string' && args[1] !== '' ? args[1] : 'localhost';
    return { host, port: first };
  }
  if (typeof first !== 'object' || first === null) return undefined;
  const options = first as { readonly host?: unknown; readonly port?: unknown; readonly path?: unknown };
  if (typeof options.path === 'string' && options.path !== '') return undefined;
  const host = typeof options.host === 'string' && options.host !== '' ? options.host : 'localhost';
  const port = typeof options.port === 'number' || typeof options.port === 'string' ? options.port : undefined;
  return { host, port };
}

export function isLoopback(host: string): boolean {
  const normalized = host.toLowerCase().replace(/^\[|\]$/g, '');
  return (
    normalized === 'localhost' ||
    normalized.endsWith('.localhost') ||
    normalized === '::1' ||
    normalized === '0:0:0:0:0:0:0:1' ||
    (host.startsWith('127.') && isIPv4(host)) ||
    normalized === '::ffff:127.0.0.1'
  );
}
