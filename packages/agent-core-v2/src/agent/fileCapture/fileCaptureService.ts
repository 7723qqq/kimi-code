import { Disposable } from '#/_base/di/lifecycle';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { LifecycleScope } from '#/app/scopes';

import { IAgentFileCaptureService, type CapturedFileResult } from './fileCapture';

type CapturePhase = 'pre' | 'post';

interface CachedEntry {
  readonly maxBytes: number;
  readonly promise: Promise<CapturedFileResult>;
}

const MAX_CACHED_CALLS = 64;

export class AgentFileCaptureService extends Disposable implements IAgentFileCaptureService {
  declare readonly _serviceBrand: undefined;

  private readonly calls = new Map<string, Map<string, CachedEntry>>();

  capturePreImage(
    callId: string | undefined,
    absolutePath: string,
    maxBytes: number,
    read: () => Promise<CapturedFileResult>,
  ): Promise<CapturedFileResult> {
    return this.capture('pre', callId, absolutePath, maxBytes, read);
  }

  capturePostImage(
    callId: string | undefined,
    absolutePath: string,
    maxBytes: number,
    read: () => Promise<CapturedFileResult>,
  ): Promise<CapturedFileResult> {
    if (callId !== undefined) {
      this.calls.delete(phaseKey('pre', callId));
    }
    return this.capture('post', callId, absolutePath, maxBytes, read);
  }

  clearCall(callId: string | undefined): void {
    if (callId === undefined) return;
    this.calls.delete(phaseKey('pre', callId));
    this.calls.delete(phaseKey('post', callId));
  }

  private async capture(
    phase: CapturePhase,
    callId: string | undefined,
    absolutePath: string,
    maxBytes: number,
    read: () => Promise<CapturedFileResult>,
  ): Promise<CapturedFileResult> {
    if (callId === undefined) {
      return read();
    }
    const callKey = phaseKey(phase, callId);
    const pathKey = normalizePathKey(absolutePath);
    let pathMap = this.calls.get(callKey);
    const existing = pathMap?.get(pathKey);
    if (existing !== undefined) {
      const resolved = await existing.promise;
      if (resolved.kind === 'bytes') {
        if (resolved.bytes.byteLength <= maxBytes) return resolved;
        return { kind: 'oversize', size: resolved.bytes.byteLength, mtimeMs: resolved.mtimeMs };
      }
      if (resolved.kind === 'missing') return resolved;
      if (resolved.kind === 'oversize' && resolved.size > maxBytes) return resolved;
    }

    if (pathMap === undefined) {
      pathMap = new Map<string, CachedEntry>();
      this.calls.set(callKey, pathMap);
      while (this.calls.size > MAX_CACHED_CALLS) {
        const oldest = this.calls.keys().next().value;
        if (oldest === undefined) break;
        this.calls.delete(oldest);
      }
    }

    const promise = read().then((result) => {
      if (result.kind === 'unreadable') {
        const current = this.calls.get(callKey);
        if (current?.get(pathKey)?.promise === promise) {
          current.delete(pathKey);
        }
      }
      return result;
    });
    pathMap.set(pathKey, { maxBytes, promise });
    return promise;
  }

  override dispose(): void {
    this.calls.clear();
    super.dispose();
  }
}

function phaseKey(phase: CapturePhase, callId: string): string {
  return `${phase}:${callId}`;
}

function normalizePathKey(absolutePath: string): string {
  return absolutePath.replaceAll('\\', '/');
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentFileCaptureService,
  AgentFileCaptureService,
  ScopeActivation.OnScopeCreated,
  'fileCapture',
);
