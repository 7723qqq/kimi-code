import { createHash } from 'node:crypto';

import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import type { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { isHostFsNotFound } from '#/os/interface/hostFsErrors';

export type CapturedFileResult =
  | {
      readonly kind: 'bytes';
      readonly bytes: Uint8Array;
      readonly sha256: string;
      readonly mtimeMs?: number;
    }
  | { readonly kind: 'missing' }
  | { readonly kind: 'oversize'; readonly size: number; readonly mtimeMs?: number }
  | { readonly kind: 'unreadable' };

export interface ReadCapturedFileOptions {
  readonly verifyExactSize?: boolean;
  readonly restatOnOversize?: boolean;
}

export interface IAgentFileCaptureService {
  readonly _serviceBrand: undefined;
  capturePreImage(
    callId: string | undefined,
    absolutePath: string,
    maxBytes: number,
    read: () => Promise<CapturedFileResult>,
  ): Promise<CapturedFileResult>;
  capturePostImage(
    callId: string | undefined,
    absolutePath: string,
    maxBytes: number,
    read: () => Promise<CapturedFileResult>,
  ): Promise<CapturedFileResult>;
  clearCall(callId: string | undefined): void;
}

export const IAgentFileCaptureService: ServiceIdentifier<IAgentFileCaptureService> =
  createDecorator<IAgentFileCaptureService>('agentFileCaptureService');

const warnedMissingCaptureOwners = new WeakSet<object>();

export function warnMissingFileCaptureOnce(owner: object): void {
  if (warnedMissingCaptureOwners.has(owner)) return;
  warnedMissingCaptureOwners.add(owner);
  onUnexpectedError(
    new Error(
      'IAgentFileCaptureService is not bound in this scope; file capture is falling back to direct reads',
    ),
  );
}

export function sha256Hex(value: Uint8Array | string): string {
  return createHash('sha256').update(value).digest('hex');
}

export async function readCapturedFile(
  fs: Pick<IHostFileSystem, 'stat' | 'readBytes'>,
  absolutePath: string,
  maxBytes: number,
  options: ReadCapturedFileOptions = {},
): Promise<CapturedFileResult> {
  let info: Awaited<ReturnType<IHostFileSystem['stat']>>;
  try {
    info = await fs.stat(absolutePath);
  } catch (error) {
    return isHostFsNotFound(error) ? { kind: 'missing' } : { kind: 'unreadable' };
  }
  if (!info.isFile) return { kind: 'unreadable' };
  if (info.size > maxBytes) {
    return { kind: 'oversize', size: info.size, mtimeMs: info.mtimeMs };
  }
  try {
    const readLimit = options.verifyExactSize === true ? info.size + 1 : maxBytes + 1;
    const bytes = await fs.readBytes(absolutePath, readLimit);
    if (bytes.byteLength > maxBytes) {
      if (options.restatOnOversize === true) {
        let grownSize = bytes.byteLength;
        let grownMtimeMs: number | undefined;
        try {
          const grown = await fs.stat(absolutePath);
          grownSize = grown.size;
          grownMtimeMs = grown.mtimeMs;
        } catch {
          grownSize = bytes.byteLength;
        }
        return {
          kind: 'oversize',
          size: grownSize,
          mtimeMs: grownMtimeMs,
        };
      }
      return { kind: 'oversize', size: bytes.byteLength, mtimeMs: info.mtimeMs };
    }
    if (options.verifyExactSize === true && bytes.byteLength !== info.size) {
      return { kind: 'unreadable' };
    }
    return {
      kind: 'bytes',
      bytes,
      sha256: sha256Hex(bytes),
      mtimeMs: info.mtimeMs,
    };
  } catch {
    return { kind: 'unreadable' };
  }
}
