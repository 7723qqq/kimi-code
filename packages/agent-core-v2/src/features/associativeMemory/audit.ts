import { randomBytes } from 'node:crypto';
import { appendFile, mkdir, rename, rm, stat, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'pathe';

export type AuditKind =
  | 'write_blocked'
  | 'write_allowed'
  | 'write_noop'
  | 'write_updated'
  | 'recall_filtered'
  | 'recall_gated'
  | 'injection_filtered'
  | 'consolidate'
  | 'evict_atoms'
  | 'evict_notes'
  | 'pin'
  | 'forget'
  | 'supersede'
  | 'reconsolidate'
  | 'embeddings_blocked'
  | 'embeddings_failed'
  | 'replay'
  | 'rebuild'
  | 'code_proposed'
  | 'code_approved'
  | 'label';

export interface AuditEntry {
  readonly at: number;
  readonly kind: AuditKind;
  readonly detail: Readonly<Record<string, unknown>>;
}

export const AUDIT_MAX_ENTRIES = 1000;
export const AUDIT_ROTATE_AT = 2000;
const AUDIT_TAIL_BYTES = 262_144;

const pathQueues = new Map<string, Promise<void>>();

async function withPathLock<T>(path: string, task: () => Promise<T>): Promise<T> {
  const key = resolve(path);
  const previous = pathQueues.get(key) ?? Promise.resolve();
  let release!: () => void;
  const gate = new Promise<void>((done) => {
    release = done;
  });
  const current = previous.then(
    () => gate,
    () => gate,
  );
  pathQueues.set(key, current);
  await previous.catch(() => {});
  try {
    return await task();
  } finally {
    release();
    if (pathQueues.get(key) === current) pathQueues.delete(key);
  }
}

async function writeFileAtomic(path: string, content: string): Promise<void> {
  await mkdir(dirname(path), { recursive: true });
  const tmpPath = `${path}.${process.pid}.${randomBytes(6).toString('hex')}.tmp`;
  try {
    await writeFile(tmpPath, content, 'utf8');
    await rename(tmpPath, path);
  } catch (error) {
    await rm(tmpPath, { force: true }).catch(() => {});
    throw error;
  }
}

export function auditPath(storeDir: string, storeRoot: string): string {
  return join(storeDir, storeRoot, 'audit.jsonl');
}

export async function appendAudit(path: string, entry: AuditEntry): Promise<void> {
  await withPathLock(path, async () => {
    await mkdir(dirname(path), { recursive: true });
    await appendFile(path, `${JSON.stringify(entry)}\n`, 'utf8');
    await rotateAudit(path);
  });
}

async function rotateAudit(path: string): Promise<void> {
  const size = (await stat(path)).size;
  if (size <= AUDIT_TAIL_BYTES * 2) return;
  const content = await Bun.file(path).text();
  const lines = content.split('\n').filter((line) => line.trim().length > 0);
  if (lines.length <= AUDIT_ROTATE_AT) return;
  const kept = lines.slice(lines.length - AUDIT_MAX_ENTRIES);
  await writeFileAtomic(path, `${kept.join('\n')}\n`);
}

export async function readAudit(path: string, limit: number): Promise<readonly AuditEntry[]> {
  const file = Bun.file(path);
  let content: string;
  try {
    const size = file.size;
    const start = Math.max(0, size - AUDIT_TAIL_BYTES);
    content = await file.slice(start).text();
    if (start > 0) {
      const firstBreak = content.indexOf('\n');
      content = firstBreak === -1 ? '' : content.slice(firstBreak + 1);
    }
  } catch {
    return [];
  }
  const entries: AuditEntry[] = [];
  for (const line of content.split('\n')) {
    if (line.trim().length === 0) continue;
    try {
      entries.push(JSON.parse(line) as AuditEntry);
    } catch {
      continue;
    }
  }
  return entries.toReversed().slice(0, limit);
}

export async function writeAudit(path: string, entries: readonly AuditEntry[]): Promise<void> {
  await withPathLock(path, async () => {
    await writeFileAtomic(path, `${entries.map((entry) => JSON.stringify(entry)).join('\n')}\n`);
  });
}
