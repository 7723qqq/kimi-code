import { resolve } from 'node:path';
import { Worker } from 'node:worker_threads';

import { createGraphEngineCore } from './graphEngineCore';

export const CODE_GRAPH_RELATIVE_PATH = 'graphify-out/graph.json';

export const MAX_CODE_GRAPH_BYTES = 256 * 1024 * 1024;

export const CODE_GRAPH_METHODS = [
  'info',
  'search',
  'node',
  'neighbors',
  'path',
  'affected',
  'query',
  'god_nodes',
  'communities',
] as const;

export type CodeGraphMethod = (typeof CODE_GRAPH_METHODS)[number];

export class CodeGraphUnavailableError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'CodeGraphUnavailableError';
  }
}

export class CodeGraphError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'CodeGraphError';
  }
}

export interface CodeGraphRuntime {
  readonly displayPath: string;
  call(method: string, args?: unknown): Promise<unknown>;
}

interface WorkerReply {
  readonly id?: number;
  readonly ok?: boolean;
  readonly output?: unknown;
  readonly error?: string;
  readonly name?: string;
}

interface PendingRequest {
  readonly resolve: (value: unknown) => void;
  readonly reject: (error: Error) => void;
}

let graphWorker: Worker | undefined;
let cachedWorkerSource: string | undefined;
const pendingRequests = new Map<number, PendingRequest>();
let nextRequestId = 0;

function isCodeGraphMethod(method: string): method is CodeGraphMethod {
  return (CODE_GRAPH_METHODS as readonly string[]).includes(method);
}

function buildWorkerSource(): string {
  if (cachedWorkerSource !== undefined) return cachedWorkerSource;
  cachedWorkerSource = `
const { parentPort } = require('node:worker_threads');
const fs = require('node:fs/promises');
const path = require('node:path');
const timers = require('node:timers/promises');
const engine = (${createGraphEngineCore.toString()})({
  readFile: (filePath, encoding) => fs.readFile(filePath, encoding),
  stat: (filePath) => fs.stat(filePath),
  resolve: (...parts) => path.resolve(...parts),
  basename: (filePath) => path.basename(filePath),
  yieldToEventLoop: () => timers.setImmediate(),
});
parentPort.on('message', async (message) => {
  if (message.op === 'clear') {
    engine.clear();
    return;
  }
  try {
    const output = await engine.call(message.method, message.args, message.graphPath, message.displayPath);
    parentPort.postMessage({ id: message.id, ok: true, output });
  } catch (error) {
    parentPort.postMessage({
      id: message.id,
      ok: false,
      error: error && typeof error.message === 'string' ? error.message : String(error),
      name: error && typeof error.name === 'string' ? error.name : 'Error',
    });
  }
});
`;
  return cachedWorkerSource;
}

function reviveWorkerError(name: string | undefined, message: string): Error {
  if (name === 'CodeGraphUnavailableError') return new CodeGraphUnavailableError(message);
  return new CodeGraphError(message);
}

function failWorker(worker: Worker, error: Error): void {
  if (graphWorker !== worker) return;
  graphWorker = undefined;
  for (const pending of pendingRequests.values()) pending.reject(error);
  pendingRequests.clear();
  void worker.terminate().catch((error) => {
    void error;
  });
}

function ensureGraphWorker(): Worker {
  if (graphWorker !== undefined) return graphWorker;
  const worker = new Worker(buildWorkerSource(), { eval: true });
  worker.unref();
  worker.on('message', (message: WorkerReply) => {
    if (typeof message.id !== 'number') return;
    const pending = pendingRequests.get(message.id);
    if (pending === undefined) return;
    pendingRequests.delete(message.id);
    if (pendingRequests.size === 0) worker.unref();
    if (message.ok === true) {
      pending.resolve(message.output);
      return;
    }
    pending.reject(reviveWorkerError(message.name, message.error ?? 'code graph worker error'));
  });
  worker.on('error', (error: unknown) => {
    failWorker(
      worker,
      new CodeGraphError(
        `code graph worker failed: ${error instanceof Error ? error.message : String(error)}`,
      ),
    );
  });
  worker.on('exit', (code) => {
    failWorker(worker, new CodeGraphError(`code graph worker exited with code ${String(code)}`));
  });
  graphWorker = worker;
  return worker;
}

function requestGraphWorker(
  method: CodeGraphMethod,
  args: unknown,
  graphPath: string,
  displayPath: string,
): Promise<unknown> {
  const worker = ensureGraphWorker();
  nextRequestId += 1;
  const id = nextRequestId;
  return new Promise<unknown>((resolvePromise, rejectPromise) => {
    pendingRequests.set(id, { resolve: resolvePromise, reject: rejectPromise });
    worker.ref();
    try {
      worker.postMessage({ id, method, args, graphPath, displayPath }, []);
    } catch (error) {
      pendingRequests.delete(id);
      if (pendingRequests.size === 0) worker.unref();
      rejectPromise(
        new CodeGraphError(
          `failed to send code graph request: ${error instanceof Error ? error.message : String(error)}`,
        ),
      );
    }
  });
}

export function clearCodeGraphCache(): void {
  const worker = graphWorker;
  if (worker === undefined) return;
  worker.postMessage({ op: 'clear' }, []);
}

export function createCodeGraphRuntime(options: {
  readonly cwd: string;
  readonly graphPath?: string;
}): CodeGraphRuntime {
  const configured = options.graphPath ?? CODE_GRAPH_RELATIVE_PATH;
  const graphPath = resolve(options.cwd, configured);
  return {
    displayPath: configured,
    async call(method: string, args?: unknown): Promise<unknown> {
      if (!isCodeGraphMethod(method)) {
        throw new CodeGraphError(
          `unknown graph method "${method}"; available: ${CODE_GRAPH_METHODS.join(', ')}`,
        );
      }
      const result = await requestGraphWorker(method, args, graphPath, configured);
      return result;
    },
  };
}
