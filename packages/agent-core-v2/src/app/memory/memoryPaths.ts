import { join } from 'pathe';

import { resolveProjectIdentity } from './projectIdentity';

export type { ProjectIdentity, ProjectIdentityKind } from './projectIdentity';
export { legacyProjectIdFromCwd, resolveProjectIdentity } from './projectIdentity';

export type MemoryScope = 'global' | 'project' | 'session';
export type MemoryType = 'note' | 'decision' | 'pattern' | 'lesson' | 'reference';

export interface MemoryEntry {
  readonly path: string;
  readonly scope: MemoryScope;
  readonly scopeId: string;
  readonly type: MemoryType;
  readonly title: string;
  readonly body: string;
  readonly fingerprint: string;
  readonly updatedAt: number;
  readonly sha?: string;
  readonly intent?: string;
  readonly note?: string;
  readonly appliesTo?: readonly string[];
}

export interface MemorySearchResult {
  readonly path: string;
  readonly scope: MemoryScope;
  readonly scopeId: string;
  readonly type: MemoryType;
  readonly title: string;
  readonly snippet: string;
  readonly score: number;
}

export function projectIdFromCwd(cwd: string): string {
  return resolveProjectIdentity(cwd).id;
}

export function memoryDir(homeDir: string): string {
  return join(homeDir, 'memory');
}

export function scopeDir(base: string, scope: MemoryScope, scopeId: string): string {
  if (scope === 'global') return join(base, 'global');
  if (scope === 'project') return join(base, 'projects', scopeId);
  return join(base, 'sessions', scopeId);
}

export function parseMemoryPath(
  relPath: string,
): { scope: MemoryScope; scopeId: string; fileName: string } | undefined {
  const parts = relPath.split('/');
  if (parts.length < 2) return undefined;
  if (parts[0] === 'global') {
    return { scope: 'global', scopeId: '', fileName: parts.slice(1).join('/') };
  }
  if (parts[0] === 'projects' && parts.length >= 3) {
    return { scope: 'project', scopeId: parts[1]!, fileName: parts.slice(2).join('/') };
  }
  if (parts[0] === 'sessions' && parts.length >= 3) {
    return { scope: 'session', scopeId: parts[1]!, fileName: parts.slice(2).join('/') };
  }
  return undefined;
}

export function extractTitle(body: string, fileName: string): string {
  const h1Match = body.match(/^#\s+(.+)$/m);
  if (h1Match && h1Match[1]) return h1Match[1].trim();
  return fileName.replace(/\.md$/i, '');
}

export function detectType(body: string): MemoryType {
  const front = body.match(/^---[ \t]*\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)/);
  if (front !== null && front[1] !== undefined) {
    const fmMatch = front[1].match(/^type:\s*(\w+)/m);
    if (fmMatch && fmMatch[1]) {
      const t = fmMatch[1] as MemoryType;
      if (isValidMemoryType(t)) return t;
    }
  }
  const headingMatch = body.match(/^##\s+(decision|pattern|lesson|reference)/im);
  if (headingMatch && headingMatch[1]) {
    const t = headingMatch[1].toLowerCase() as MemoryType;
    if (isValidMemoryType(t)) return t;
  }
  return 'note';
}

function isValidMemoryType(t: string): boolean {
  return t === 'note' || t === 'decision' || t === 'pattern' || t === 'lesson' || t === 'reference';
}

export function parseAppliesTo(body: string): string[] {
  const front = body.match(/^---[ \t]*\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)/);
  if (front === null) return [];
  const block = front[0];
  const patterns: string[] = [];
  const inline = block.match(/applies_to:\s*\[([^\]]*)\]/);
  if (inline !== null) {
    for (const item of inline[1]!.split(',')) {
      const value = item.trim().replace(/^['"]|['"]$/g, '');
      if (value.length > 0) patterns.push(value);
    }
    return patterns;
  }
  const list = block.match(/applies_to:\s*\n((?:\s*-\s*[^\n]+\n?)+)/);
  if (list !== null) {
    for (const line of list[1]!.split('\n')) {
      const value = line
        .trim()
        .replace(/^-\s*/, '')
        .replace(/^['"]|['"]$/g, '');
      if (value.length > 0) patterns.push(value);
    }
  }
  return patterns;
}

export function buildSnippet(body: string, query: string, maxLen = 200): string {
  const lowerBody = body.toLowerCase();
  const lowerQuery = query.toLowerCase();
  const idx = lowerBody.indexOf(lowerQuery);
  if (idx === -1) {
    return body.slice(0, maxLen).trim();
  }
  const start = Math.max(0, idx - 40);
  const end = Math.min(body.length, idx + lowerQuery.length + 80);
  let snippet = body.slice(start, end).trim();
  if (start > 0) snippet = `...${snippet}`;
  if (end < body.length) snippet = `${snippet}...`;
  return snippet;
}
