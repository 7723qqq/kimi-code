import { mkdir, writeFile } from 'node:fs/promises';
import {
  createCipheriv,
  createDecipheriv,
  createHash,
  randomBytes,
} from 'node:crypto';
import { readFileSync } from 'node:fs';
import { hostname, userInfo } from 'node:os';

import { dirname } from 'pathe';
import lockfile from 'proper-lockfile';

import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import { ILogService } from '#/_base/log/log';
import type { McpOAuthStore } from '#/mcpCore/oauth/store';
import { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import { IFileSystemStorageService } from '#/persistence/interface/storage';

export interface IMcpOAuthStore extends McpOAuthStore {
  readonly _serviceBrand: undefined;
}

export const IMcpOAuthStore: ServiceIdentifier<IMcpOAuthStore> =
  createDecorator<IMcpOAuthStore>('mcpOAuthStore');

const CREDENTIALS_SCOPE = 'credentials/mcp';
const LOCK_SCOPE = 'oauth';
const ALGORITHM = 'aes-256-gcm';
const IV_LENGTH = 12;

let machineIdPromise: Promise<string | null> | undefined;

function loadMachineId(): string | undefined {
  try {
    if (process.platform === 'win32') {
      const result = Bun.spawnSync(
        ['reg.exe', 'query', 'HKLM\\SOFTWARE\\Microsoft\\Cryptography', '/v', 'MachineGuid'],
        { stdout: 'pipe', stderr: 'ignore', timeout: 3000, windowsHide: true },
      );
      const stdout = result.stdout.toString('utf8');
      return /MachineGuid\s+REG_SZ\s+([0-9a-fA-F-]+)/.exec(stdout)?.[1];
    }
    for (const p of ['/etc/machine-id', '/var/lib/dbus/machine-id']) {
      try {
        const id = readFileSync(p, 'utf8').trim();
        if (id !== '') return id;
      } catch {
        continue;
      }
    }
    if (process.platform === 'darwin') {
      const result = Bun.spawnSync(['ioreg', '-rd1', '-c', 'IOPlatformExpertDevice'], {
        stdout: 'pipe',
        stderr: 'ignore',
        timeout: 3000,
      });
      const stdout = result.stdout.toString('utf8');
      return /"IOPlatformUUID"\s*=\s*"([^"]+)"/.exec(stdout)?.[1];
    }
  } catch {
    return undefined;
  }
  return undefined;
}

function hostMachineId(): Promise<string | undefined> {
  machineIdPromise ??= Promise.resolve(loadMachineId() ?? null);
  return machineIdPromise.then((id) => id ?? undefined);
}

async function deriveKey(): Promise<Buffer> {
  let username: string;
  try {
    username = userInfo().username;
  } catch {
    username = 'unknown-user';
  }
  const machineId = await hostMachineId();
  const raw = `${hostname()}:${machineId ?? 'no-machine-id'}:${username}:kimi-code-mcp-oauth-v1`;
  return createHash('sha256').update(raw).digest();
}

interface EncryptedBlob {
  iv: string;
  tag: string;
  data: string;
}

async function encrypt(value: string): Promise<EncryptedBlob> {
  const key = await deriveKey();
  const iv = randomBytes(IV_LENGTH);
  const cipher = createCipheriv(ALGORITHM, key, iv);
  const encrypted = Buffer.concat([cipher.update(value, 'utf8'), cipher.final()]);
  const tag = cipher.getAuthTag();
  return {
    iv: iv.toString('hex'),
    tag: tag.toString('hex'),
    data: encrypted.toString('hex'),
  };
}

async function decrypt(blob: EncryptedBlob): Promise<string> {
  const key = await deriveKey();
  const decipher = createDecipheriv(ALGORITHM, key, Buffer.from(blob.iv, 'hex'));
  decipher.setAuthTag(Buffer.from(blob.tag, 'hex'));
  const decrypted = Buffer.concat([
    decipher.update(Buffer.from(blob.data, 'hex')),
    decipher.final(),
  ]);
  return decrypted.toString('utf8');
}

function isEncryptedBlob(raw: unknown): raw is EncryptedBlob {
  return (
    typeof raw === 'object' &&
    raw !== null &&
    'iv' in raw &&
    'tag' in raw &&
    'data' in raw
  );
}

function createEncryptedMcpOAuthStore(
  docs: IAtomicDocumentStore,
  onUnreadable: (key: string, error: unknown) => void,
): McpOAuthStore {
  return {
    async read<T>(key: string): Promise<T | undefined> {
      let raw: EncryptedBlob | T | undefined;
      try {
        raw = await docs.get<EncryptedBlob | T>(CREDENTIALS_SCOPE, key);
      } catch (error) {
        onUnreadable(key, error);
        return undefined;
      }
      if (raw === undefined) return undefined;
      if (!isEncryptedBlob(raw)) return raw as T;
      let plaintext: string;
      try {
        plaintext = await decrypt(raw);
      } catch (error) {
        onUnreadable(key, error);
        return undefined;
      }
      try {
        return JSON.parse(plaintext) as T;
      } catch (error) {
        onUnreadable(key, error);
        return undefined;
      }
    },
    async write(key, data) {
      const encrypted = await encrypt(JSON.stringify(data));
      return docs.set(CREDENTIALS_SCOPE, key, encrypted);
    },
    remove(key) {
      return docs.delete(CREDENTIALS_SCOPE, key);
    },
    list(prefix) {
      return docs.list(CREDENTIALS_SCOPE, prefix);
    },
  };
}

export function createMcpOAuthStore(docs: IAtomicDocumentStore): McpOAuthStore {
  return {
    async read<T>(key: string): Promise<T | undefined> {
      try {
        return await docs.get<T>(CREDENTIALS_SCOPE, key);
      } catch {
        return undefined;
      }
    },
    write(key, data) {
      return docs.set(CREDENTIALS_SCOPE, key, data);
    },
    remove(key) {
      return docs.delete(CREDENTIALS_SCOPE, key);
    },
    list(prefix) {
      return docs.list(CREDENTIALS_SCOPE, prefix);
    },
  };
}

export class McpOAuthStoreAdapter implements IMcpOAuthStore {
  declare readonly _serviceBrand: undefined;

  private readonly delegate: McpOAuthStore;

  constructor(
    @IAtomicDocumentStore docs: IAtomicDocumentStore,
    @IFileSystemStorageService private readonly storage: IFileSystemStorageService,
    @ILogService private readonly log?: ILogService,
  ) {
    this.delegate = createEncryptedMcpOAuthStore(docs, (key, error) => {
      this.log?.warn('mcp oauth credential could not be read; keeping the stored ciphertext', {
        key,
        error: error instanceof Error ? error.message : String(error),
      });
    });
  }

  read<T>(key: string): Promise<T | undefined> {
    return this.delegate.read<T>(key);
  }

  write(key: string, data: unknown): Promise<void> {
    return this.delegate.write(key, data);
  }

  remove(key: string): Promise<void> {
    return this.delegate.remove(key);
  }

  list(prefix?: string): Promise<readonly string[]> {
    return this.delegate.list(prefix);
  }

  async acquireLock(key: string): Promise<() => Promise<void>> {
    const target = this.storage.pathFor(LOCK_SCOPE, `mcp-${key}`);
    if (target === undefined) return () => Promise.resolve();
    await mkdir(dirname(target), { recursive: true });
    await writeFile(target, '', { flag: 'a' });
    const release = await lockfile.lock(target, {
      retries: { retries: 600, factor: 1, minTimeout: 100, maxTimeout: 100 },
      stale: 5_000,
      realpath: false,
      onCompromised: () => { return; },
    });
    return () => release().catch(() => { return; });
  }
}
