interface FenceState {
  readonly marker: string;
  readonly length: number;
}

type JsonBlockScan =
  | { readonly kind: 'complete'; readonly end: number; readonly nextLineStart: number }
  | { readonly kind: 'unfinished' }
  | { readonly kind: 'invalid' };

const FENCE_OPEN_RE = /^( {0,3})(`{3,}|~{3,})(.*)$/;
const FENCE_CLOSE_RE = /^( {0,3})(`{3,}|~{3,})[ \t]*$/;
const JSON_TOKEN_RE = /^(?:"|\{|\[|\}|\]|-?\d|true\b|false\b|null\b)/;

function openingFenceOf(line: string): FenceState | null {
  const match = FENCE_OPEN_RE.exec(line);
  if (match === null) return null;
  const marker = match[2]!.charAt(0);
  const info = match[3]!.trim();
  if (marker === '`' && info.includes('`')) return null;
  return { marker, length: match[2]!.length };
}

function closesFence(line: string, fence: FenceState): boolean {
  const match = FENCE_CLOSE_RE.exec(line);
  if (match === null) return false;
  return match[2]!.charAt(0) === fence.marker && match[2]!.length >= fence.length;
}

function scanJsonBlock(text: string, start: number): JsonBlockScan {
  let depth = 0;
  let inString = false;
  let escaped = false;
  for (let i = start; i < text.length; i += 1) {
    const ch = text.charAt(i);
    if (inString) {
      if (escaped) escaped = false;
      else if (ch === '\\') escaped = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') {
      inString = true;
    } else if (ch === '{' || ch === '[') {
      depth += 1;
    } else if (ch === '}' || ch === ']') {
      depth -= 1;
      if (depth < 0) return { kind: 'invalid' };
      if (depth === 0) {
        const newline = text.indexOf('\n', i);
        const lineEnd = newline === -1 ? text.length : newline;
        if (text.slice(i + 1, lineEnd).trim() !== '') return { kind: 'invalid' };
        return {
          kind: 'complete',
          end: i + 1,
          nextLineStart: newline === -1 ? text.length : newline + 1,
        };
      }
    }
  }
  return depth > 0 ? { kind: 'unfinished' } : { kind: 'invalid' };
}

function looksLikeUnfinishedJson(text: string, start: number, lineEnd: number): boolean {
  const line = text.slice(start, lineEnd);
  const rest = line.slice(1).trimStart();
  if (rest.length > 0) return JSON_TOKEN_RE.test(rest);
  let pos = lineEnd + 1;
  let sawLine = false;
  while (pos < text.length) {
    const newline = text.indexOf('\n', pos);
    const end = newline === -1 ? text.length : newline;
    const next = text.slice(pos, end).trim();
    if (next.length > 0) {
      if (!JSON_TOKEN_RE.test(next)) return false;
      sawLine = true;
    }
    if (newline === -1) break;
    pos = newline + 1;
  }
  return sawLine;
}

function isValidJson(block: string): boolean {
  try {
    JSON.parse(block);
    return true;
  } catch {
    return false;
  }
}

function fenceMarkerFor(block: string): string {
  let longest = 0;
  let run = 0;
  for (const ch of block) {
    if (ch === '`') {
      run += 1;
      if (run > longest) longest = run;
    } else {
      run = 0;
    }
  }
  return '`'.repeat(Math.max(3, longest + 1));
}

export function fenceBareJsonBlocks(text: string): string {
  if (!text.includes('{') && !text.includes('[')) return text;
  let fence: FenceState | null = null;
  let changed = false;
  let cursor = 0;
  let out = '';
  let lineStart = 0;
  while (lineStart <= text.length) {
    const newline = text.indexOf('\n', lineStart);
    const lineEnd = newline === -1 ? text.length : newline;
    const rawLine = text.slice(lineStart, lineEnd);
    const line = rawLine.endsWith('\r') ? rawLine.slice(0, -1) : rawLine;
    if (fence !== null) {
      if (closesFence(line, fence)) fence = null;
    } else {
      const opening = openingFenceOf(line);
      if (opening !== null) {
        fence = opening;
      } else if (
        (line.startsWith('{') || line.startsWith('[')) &&
        !(line.startsWith('[') && (/^\[[^\]]*\]:/.test(line) || line.includes('](')))
      ) {
        const block = scanJsonBlock(text, lineStart);
        if (block.kind === 'complete') {
          const candidate = text.slice(lineStart, block.end);
          if (isValidJson(candidate)) {
            const marker = fenceMarkerFor(candidate);
            out += `${text.slice(cursor, lineStart)}${marker}json\n${candidate}\n${marker}`;
            cursor = block.end;
            changed = true;
            lineStart = block.nextLineStart;
            continue;
          }
        } else if (
          block.kind === 'unfinished' &&
          looksLikeUnfinishedJson(text, lineStart, lineEnd)
        ) {
          const candidate = text.slice(lineStart);
          const marker = fenceMarkerFor(candidate);
          const trailingNewline = candidate.endsWith('\n');
          const content = trailingNewline ? candidate.slice(0, -1) : candidate;
          out += `${text.slice(cursor, lineStart)}${marker}json\n${content}\n${marker}${trailingNewline ? '\n' : ''}`;
          cursor = text.length;
          changed = true;
          break;
        }
      }
    }
    if (newline === -1) break;
    lineStart = newline + 1;
  }
  if (!changed) return text;
  return out + text.slice(cursor);
}
