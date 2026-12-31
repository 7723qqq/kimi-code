import { extname, resolve } from 'node:path';

const VERIFIABLE_SOURCE_EXTENSIONS: ReadonlySet<string> = new Set([
  '.ts',
  '.tsx',
  '.js',
  '.jsx',
  '.mjs',
  '.cjs',
  '.vue',
  '.rs',
  '.py',
  '.go',
]);

type VerifyEcosystem = 'js' | 'rust' | 'python' | 'go';

export interface VerifyCoverageOptions {
  readonly workspaceRoot?: string;
}

const JS_EXTENSIONS = new Set(['.ts', '.tsx', '.js', '.jsx', '.mjs', '.cjs', '.vue']);
const SOURCE_EXT_RE = /\.(?:[cm]?[jt]sx?|vue|rs|py|go)$/i;
const TEST_DIR_RE = /^(?:tests?|__tests__|specs?)$/i;

function stripQuotes(raw: string): string {
  const trimmed = raw.trim();
  if (trimmed.length >= 2) {
    const first = trimmed[0];
    const last = trimmed[trimmed.length - 1];
    if ((first === '"' && last === '"') || (first === "'" && last === "'")) {
      return trimmed.slice(1, -1);
    }
  }
  return trimmed;
}

function normalizePath(raw: string): string {
  return raw.replaceAll('\\', '/').replace(/\/+/g, '/').replace(/\/$/, '');
}

function foldPath(raw: string): string {
  return process.platform === 'win32' ? raw.toLowerCase() : raw;
}

function resolvePath(raw: string, base: string): string {
  return normalizePath(resolve(base, stripQuotes(raw)));
}

function withinDir(targetAbs: string, dirAbs: string): boolean {
  const target = foldPath(normalizePath(targetAbs));
  const dir = foldPath(normalizePath(dirAbs));
  if (target === dir) return true;
  const prefix = dir.endsWith('/') ? dir : `${dir}/`;
  return target.startsWith(prefix);
}

function fileStem(file: string): string {
  const normalized = normalizePath(stripQuotes(file));
  const base = normalized.split('/').at(-1) ?? '';
  return base
    .replace(/\.[^.]+$/, '')
    .toLowerCase()
    .replace(/(?:_test|_spec|\.test|\.spec)$/, '')
    .replace(/^(?:test_|spec_)/, '');
}

export function isVerifiableEditTarget(target: string, workspaceRoot?: string): boolean {
  const cleaned = stripQuotes(target);
  if (cleaned.length === 0 || cleaned.startsWith('<')) return false;
  if (!VERIFIABLE_SOURCE_EXTENSIONS.has(extname(cleaned).toLowerCase())) return false;
  if (workspaceRoot !== undefined && workspaceRoot.trim().length > 0) {
    const root = resolve(workspaceRoot);
    const abs = resolvePath(cleaned, root);
    if (!withinDir(abs, root)) return false;
  }
  return true;
}

function fileEcosystem(file: string): VerifyEcosystem | undefined {
  const ext = extname(stripQuotes(file)).toLowerCase();
  if (JS_EXTENSIONS.has(ext)) return 'js';
  if (ext === '.rs') return 'rust';
  if (ext === '.py') return 'python';
  if (ext === '.go') return 'go';
  return undefined;
}

function detectEcosystems(cmd: string): ReadonlySet<VerifyEcosystem> {
  const out = new Set<VerifyEcosystem>();
  if (
    /\b(?:bun|node|npm|pnpm|yarn|npx|bunx|vitest|jest|tsc|vue-tsc|oxlint|eslint|typecheck)\b/i.test(
      cmd,
    )
  ) {
    out.add('js');
  }
  if (/\b(?:cargo|rustc)\b/i.test(cmd)) out.add('rust');
  if (/\b(?:pytest|mypy|pyright|python3?)\b/i.test(cmd)) out.add('python');
  if (/\b(?:go\s+test|golangci-lint)\b/i.test(cmd)) out.add('go');
  return out;
}

function extractCdDirs(cmd: string): readonly string[] {
  const dirs: string[] = [];
  const re = /\bcd\s+("[^"]+"|'[^']+'|[^\s;&|]+)/g;
  let match: RegExpExecArray | null;
  while ((match = re.exec(cmd)) !== null) {
    const value = stripQuotes(match[1] ?? '');
    if (value.length > 0) dirs.push(value);
  }
  return dirs;
}

function stripCdSegments(cmd: string): string {
  return cmd
    .split(/&&|\|\||;|\n/)
    .filter((segment) => !/^\s*cd\s+/.test(segment))
    .join(' && ');
}

function isNarrowTestCommand(cmd: string): boolean {
  return /\bbun\s+test\b|\b(?:npx\s+|bunx\s+)?(?:vitest|jest)\b|\bpytest\b|\bgo\s+test\b|\bplaywright\s+test\b|\brun\s+(?:test|e2e)\b/.test(
    cmd,
  );
}

function extractNarrowTargets(cmd: string): readonly string[] {
  if (!isNarrowTestCommand(cmd)) return [];
  const out: string[] = [];
  const re = /"([^"]+)"|'([^']+)'|([^\s;&|]+)/g;
  let match: RegExpExecArray | null;
  while ((match = re.exec(cmd)) !== null) {
    const token = stripQuotes(match[1] ?? match[2] ?? match[3] ?? '');
    if (token.length === 0) continue;
    if (token.startsWith('-')) continue;
    if (/^[A-Za-z_][A-Za-z0-9_]*=/.test(token)) continue;
    if (/^[<>&\d]/.test(token)) continue;
    if (token.includes('://')) continue;
    if (/^\d+$/.test(token)) continue;
    if (token === 'cd') continue;
    const normalized = normalizePath(token);
    if (
      normalized.startsWith('/tmp/') ||
      normalized.startsWith('/var/tmp/') ||
      normalized.startsWith('/dev/')
    ) {
      continue;
    }
    const ext = extname(normalized).toLowerCase();
    if (ext.length > 0) {
      if (!SOURCE_EXT_RE.test(normalized)) continue;
      out.push(token);
      continue;
    }
    if (normalized.includes('/') || token.includes('/') || token.includes('\\')) {
      out.push(token);
    }
  }
  return [...new Set(out)];
}

export function isNarrowVerifyCommand(cmd: string): boolean {
  return isNarrowTestCommand(cmd) && extractNarrowTargets(stripCdSegments(cmd)).length > 0;
}

interface ParsedVerifyCommand {
  readonly ecosystems: ReadonlySet<VerifyEcosystem>;
  readonly baseDir: string | undefined;
  readonly targets: readonly string[];
}

function parseVerifyCommand(cmd: string, workspaceRoot?: string): ParsedVerifyCommand {
  const rootBase =
    workspaceRoot !== undefined && workspaceRoot.trim().length > 0
      ? resolve(workspaceRoot)
      : process.cwd();
  const cdDirs = extractCdDirs(cmd);
  const baseDir =
    cdDirs.length > 0 ? resolvePath(cdDirs[cdDirs.length - 1] ?? '', rootBase) : undefined;
  return {
    ecosystems: detectEcosystems(cmd),
    baseDir,
    targets: extractNarrowTargets(stripCdSegments(cmd)),
  };
}

function targetScopeDir(targetAbs: string): string {
  const segments = normalizePath(targetAbs).split('/');
  const index = segments.findIndex((segment) => TEST_DIR_RE.test(segment));
  if (index > 0) {
    const prefix = segments.slice(0, index).join('/');
    return prefix.length > 0 ? prefix : '/';
  }
  if (index === 0) return '/';
  return normalizePath(targetAbs);
}

function targetMatchesFile(
  target: string,
  targetBase: string,
  fileAbs: string,
  fileRaw: string,
): boolean {
  const normalizedTarget = resolvePath(target, targetBase);
  if (normalizedTarget.endsWith('/...')) {
    const wildcardDir = normalizePath(normalizedTarget.slice(0, -4));
    return withinDir(fileAbs, wildcardDir);
  }
  const ext = extname(normalizedTarget).toLowerCase();
  if (ext.length === 0) {
    return withinDir(fileAbs, targetScopeDir(normalizedTarget));
  }
  if (foldPath(normalizedTarget) === foldPath(normalizePath(fileAbs))) return true;
  if (VERIFIABLE_SOURCE_EXTENSIONS.has(ext) && fileStem(normalizedTarget) === fileStem(fileRaw)) {
    return true;
  }
  return false;
}

export function verifyCommandCoversFile(
  cmd: string,
  file: string,
  options: VerifyCoverageOptions = {},
): boolean {
  const rootBase =
    options.workspaceRoot !== undefined && options.workspaceRoot.trim().length > 0
      ? resolve(options.workspaceRoot)
      : process.cwd();
  const parsed = parseVerifyCommand(cmd, options.workspaceRoot);
  const ecosystem = fileEcosystem(file);
  if (parsed.ecosystems.size > 0) {
    if (ecosystem === undefined || !parsed.ecosystems.has(ecosystem)) return false;
  }
  const fileAbs = resolvePath(file, rootBase);
  if (parsed.baseDir !== undefined && !withinDir(fileAbs, parsed.baseDir)) return false;
  if (parsed.targets.length > 0) {
    const targetBase = parsed.baseDir ?? rootBase;
    return parsed.targets.some((target) =>
      targetMatchesFile(target, targetBase, fileAbs, file),
    );
  }
  return true;
}

export function verifyCommandCoversFiles(
  cmd: string,
  files: readonly string[],
  options: VerifyCoverageOptions = {},
): boolean {
  return files.every((file) => verifyCommandCoversFile(cmd, file, options));
}

export function suggestedVerifyCommand(files: readonly string[]): string | undefined {
  const ecosystems = new Set<VerifyEcosystem>();
  for (const file of files) {
    const ecosystem = fileEcosystem(file);
    if (ecosystem !== undefined) ecosystems.add(ecosystem);
  }
  const parts: string[] = [];
  if (ecosystems.has('js')) parts.push('bun test');
  if (ecosystems.has('rust')) parts.push('cargo check / cargo test');
  if (ecosystems.has('python')) parts.push('pytest');
  if (ecosystems.has('go')) parts.push('go test ./...');
  return parts.length === 0 ? undefined : parts.join(' / ');
}
