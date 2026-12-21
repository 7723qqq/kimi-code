import { createHash } from 'node:crypto';

export interface RedactionOptions {
  readonly filePath?: string;
  readonly toolName?: string;
}

export interface RedactionResult {
  readonly text: string;
  readonly redactedSecrets: number;
  readonly elidedBlobs: number;
  readonly containsRedactions: boolean;
}

const MAX_REGEX_LINE_CHARS = 4_096;
const MAX_REGEX_TOTAL_CHARS = 262_144;
const LINE_SPLIT_LOOKBACK_CHARS = 512;
const FAST_SECRET_HINT_RE =
  /(?:sk-|rk-|pk-|gh[pousr]_|xox[baprs]-|AIza|AKIA|bearer\s+|api[_-]?key|access[_-]?token|secret[_-]?key|password)/i;

const PRIVATE_KEY_RE =
  /-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]{0,32768}?-----END [A-Z0-9 ]*PRIVATE KEY-----/g;

const STRICT_SECRET_PATTERNS: readonly RegExp[] = [
  /\b(?:sk|rk|pk)-[A-Za-z0-9_-]{20,}\b/g,
  /\bgh[pousr]_[A-Za-z0-9]{20,}\b/g,
  /\bxox[baprs]-[A-Za-z0-9-]{16,}\b/g,
  /\bAIza[0-9A-Za-z_-]{30,}\b/g,
  /\bAKIA[0-9A-Z]{16}\b/g,
];

const BEARER_RE = /\b(Bearer\s+)[A-Za-z0-9._~+/=-]{24,}\b/gi;
const KV_SECRET_RE =
  /\b((?:api[_-]?key|access[_-]?token|secret[_-]?key|password)\s*[:=]\s*["']?)[A-Za-z0-9._~+/=-]{16,}(["']?)/gi;

const DATA_URI_BLOB_RE =
  /data:([a-z0-9.+/-]+);base64,([A-Za-z0-9+/=\r\n]{1024,})/gi;

const LONG_BASE64_RE = /(?:^|[\s"'=:])([A-Za-z0-9+/]{2048,}={0,2})(?=$|[\s"'&,;}\]])/g;

function tag(kind: 'PRIVATE_KEY' | 'SECRET' | 'TOKEN', matched: string): string {
  const short = createHash('sha256').update(matched).digest('hex').slice(0, 6);
  return `<REDACTED:${kind}:${short}>`;
}

function isRelaxedCodePath(filePath: string | undefined): boolean {
  if (filePath === undefined || filePath.trim().length === 0) return false;
  const norm = filePath.replaceAll('\\', '/').toLowerCase();
  if (/(?:^|\/)\.env(?:\.[^/]+)?$/.test(norm)) return false;
  return (
    /(?:^|\/)(?:pnpm-lock\.yaml|package-lock\.json|yarn\.lock|bun\.lockb?|cargo\.lock|poetry\.lock)$/.test(
      norm,
    ) ||
    norm.endsWith('.lock') ||
    /(?:^|\/)(?:__fixtures__|fixtures|__snapshots__|testdata)\//.test(norm) ||
    /\.(?:spec|test)\.[a-z0-9]+$/.test(norm)
  );
}

function looksLikeBase64Blob(payload: string): boolean {
  let mask = 0;
  const sample = payload.length > 512 ? payload.slice(0, 512) : payload;
  const seen = new Set<string>();
  for (let i = 0; i < sample.length; i += 1) {
    const ch = sample[i]!;
    seen.add(ch);
    if (ch >= 'A' && ch <= 'Z') mask |= 1;
    else if (ch >= 'a' && ch <= 'z') mask |= 2;
    else if (ch >= '0' && ch <= '9') mask |= 4;
    else if (ch === '+' || ch === '/' || ch === '=') mask |= 8;
  }
  const classes = (mask & 1) + ((mask >> 1) & 1) + ((mask >> 2) & 1) + ((mask >> 3) & 1);
  return classes >= 3 && seen.size >= 16;
}

function isSafeChunkDelimiter(ch: string): boolean {
  return (
    ch === ' ' ||
    ch === '\t' ||
    ch === ',' ||
    ch === ';' ||
    ch === '}' ||
    ch === ']' ||
    ch === '"' ||
    ch === "'" ||
    ch === '&'
  );
}

function applySecretPatternsToChunk(
  chunk: string,
  relaxed: boolean,
  onSecret: () => void,
): string {
  let out = chunk;

  for (const pattern of STRICT_SECRET_PATTERNS) {
    pattern.lastIndex = 0;
    out = out.replace(pattern, (matched) => {
      onSecret();
      return tag('SECRET', matched);
    });
  }

  if (!relaxed) {
    BEARER_RE.lastIndex = 0;
    out = out.replace(BEARER_RE, (full, prefix: string) => {
      onSecret();
      return `${prefix}${tag('TOKEN', full.slice(prefix.length))}`;
    });
    KV_SECRET_RE.lastIndex = 0;
    out = out.replace(KV_SECRET_RE, (full, prefix: string, suffix: string) => {
      const value = full.slice(prefix.length, full.length - suffix.length);
      onSecret();
      return `${prefix}${tag('SECRET', value)}${suffix}`;
    });
  }

  return out;
}

function applySecretPatternsToLine(
  line: string,
  relaxed: boolean,
  onSecret: () => void,
): string {
  if (line.length <= MAX_REGEX_LINE_CHARS) {
    return applySecretPatternsToChunk(line, relaxed, onSecret);
  }
  const chunks: string[] = [];
  let offset = 0;
  while (offset < line.length) {
    let end = Math.min(line.length, offset + MAX_REGEX_LINE_CHARS);
    if (end < line.length) {
      const minSplit = Math.max(offset + 1, end - LINE_SPLIT_LOOKBACK_CHARS);
      for (let idx = end - 1; idx >= minSplit; idx -= 1) {
        if (isSafeChunkDelimiter(line[idx]!)) {
          end = idx + 1;
          break;
        }
      }
    }
    chunks.push(applySecretPatternsToChunk(line.slice(offset, end), relaxed, onSecret));
    offset = end;
  }
  return chunks.join('');
}

export function redactSecretsAndBlobs(
  input: string,
  options: RedactionOptions = {},
): RedactionResult {
  const relaxed = isRelaxedCodePath(options.filePath);
  let text = input;
  let redactedSecrets = 0;
  let elidedBlobs = 0;

  if (text.includes('-----BEGIN ')) {
    PRIVATE_KEY_RE.lastIndex = 0;
    text = text.replace(PRIVATE_KEY_RE, (matched) => {
      redactedSecrets += 1;
      return tag('PRIVATE_KEY', matched);
    });
  }

  if (text.includes(';base64,')) {
    DATA_URI_BLOB_RE.lastIndex = 0;
    text = text.replace(DATA_URI_BLOB_RE, (_full, mime: string, payload: string) => {
      elidedBlobs += 1;
      const approxBytes = Math.round((payload.replaceAll(/\s+/g, '').length * 3) / 4);
      return `[blob_elided: ~${approxBytes} bytes, mime=${mime}]`;
    });
  }

  if (!relaxed && text.length >= 2048) {
    LONG_BASE64_RE.lastIndex = 0;
    text = text.replace(LONG_BASE64_RE, (full, payload: string) => {
      if (!looksLikeBase64Blob(payload)) return full;
      elidedBlobs += 1;
      const approxBytes = Math.round((payload.length * 3) / 4);
      const prefix = full.slice(0, full.length - payload.length);
      return `${prefix}[blob_elided: ~${approxBytes} bytes, base64]`;
    });
  }

  const lines = text.split('\n');
  let scannedChars = 0;
  const maxLines = lines.length;
  for (let i = 0; i < maxLines; i += 1) {
    const line = lines[i]!;
    const inTail = text.length > MAX_REGEX_TOTAL_CHARS && i >= maxLines - 200;
    if (
      text.length > MAX_REGEX_TOTAL_CHARS &&
      scannedChars > MAX_REGEX_TOTAL_CHARS &&
      !inTail &&
      !FAST_SECRET_HINT_RE.test(line)
    ) {
      continue;
    }
    scannedChars += Math.min(line.length, MAX_REGEX_LINE_CHARS);
    lines[i] = applySecretPatternsToLine(line, relaxed, () => {
      redactedSecrets += 1;
    });
  }
  text = lines.join('\n');

  return {
    text,
    redactedSecrets,
    elidedBlobs,
    containsRedactions: redactedSecrets > 0 || elidedBlobs > 0,
  };
}
