import { parseFrontmatter } from '#/_base/text/frontmatter';

import { toHardRule } from './code/rules';
import type { HardRule, MemoryCode, RecallDrop, RecallItem } from './types';

export function codeAllowsEmbeddings(code: MemoryCode): boolean {
  return !code.rules.some((rule) => rule.action === 'block_embed');
}

const MAX_REGEX_PATTERN_LENGTH = 256;
const compiledRegexCache = new Map<string, RegExp | null>();

function readQuantifierEnd(pattern: string, start: number): number | undefined {
  const ch = pattern[start];
  if (ch === '+' || ch === '*' || ch === '?') {
    let end = start + 1;
    if (pattern[end] === '?') end += 1;
    return end;
  }
  if (ch === '{') {
    const match = /^\{\d+(?:,\d*)?\}/.exec(pattern.slice(start));
    if (match !== null) {
      let end = start + match[0].length;
      if (pattern[end] === '?') end += 1;
      return end;
    }
  }
  return undefined;
}

function isRepeatingQuantifier(token: string): boolean {
  if (token.startsWith('+') || token.startsWith('*')) return true;
  const match = /^\{(\d+)(,(\d*))?\}/.exec(token);
  if (match === null) return false;
  if (match[2] === undefined) return Number(match[1]) > 1;
  return match[3] === '' || Number(match[3]) > 1;
}

export function isSafeRegexPattern(pattern: string): boolean {
  if (pattern.length === 0 || pattern.length > MAX_REGEX_PATTERN_LENGTH) return false;
  const stack: Array<{ hasQuantifier: boolean; hasAlternation: boolean }> = [
    { hasQuantifier: false, hasAlternation: false },
  ];
  let inClass = false;
  let lastWasQuantified = false;
  for (let i = 0; i < pattern.length; i += 1) {
    const ch = pattern[i]!;
    if (ch === '\\') {
      const next = pattern[i + 1];
      if (next === undefined) return false;
      if (!inClass && next >= '1' && next <= '9') return false;
      lastWasQuantified = false;
      i += 1;
      continue;
    }
    if (inClass) {
      if (ch === ']') inClass = false;
      continue;
    }
    if (ch === '[') {
      inClass = true;
      lastWasQuantified = false;
      continue;
    }
    if (ch === '(') {
      stack.push({ hasQuantifier: false, hasAlternation: false });
      lastWasQuantified = false;
      continue;
    }
    if (ch === ')') {
      const group = stack.pop();
      if (group === undefined || stack.length === 0) return false;
      const quantEnd = readQuantifierEnd(pattern, i + 1);
      if (quantEnd !== undefined) {
        const token = pattern.slice(i + 1, quantEnd);
        if (isRepeatingQuantifier(token) && (group.hasQuantifier || group.hasAlternation)) {
          return false;
        }
        stack[stack.length - 1]!.hasQuantifier = true;
        lastWasQuantified = true;
        i = quantEnd - 1;
      } else {
        if (group.hasQuantifier) stack[stack.length - 1]!.hasQuantifier = true;
        lastWasQuantified = false;
      }
      continue;
    }
    if (ch === '|') {
      stack[stack.length - 1]!.hasAlternation = true;
      lastWasQuantified = false;
      continue;
    }
    const quantEnd = readQuantifierEnd(pattern, i);
    if (quantEnd !== undefined) {
      if (lastWasQuantified) return false;
      const token = pattern.slice(i, quantEnd);
      if (isRepeatingQuantifier(token)) {
        stack[stack.length - 1]!.hasQuantifier = true;
      }
      lastWasQuantified = true;
      i = quantEnd - 1;
      continue;
    }
    lastWasQuantified = false;
  }
  return !inClass && stack.length === 1;
}

function getCachedRegex(pattern: string): RegExp | null {
  let cached = compiledRegexCache.get(pattern);
  if (cached !== undefined) return cached;
  if (!isSafeRegexPattern(pattern)) {
    cached = null;
  } else {
    try {
      cached = new RegExp(pattern, 'i');
    } catch {
      cached = null;
    }
  }
  if (compiledRegexCache.size >= 512) compiledRegexCache.clear();
  compiledRegexCache.set(pattern, cached);
  return cached;
}

export function ruleMatches(rule: HardRule, text: string): boolean {
  if (rule.regex) {
    const compiled = getCachedRegex(rule.pattern);
    if (compiled === null) return false;
    return compiled.test(text);
  }
  return text.toLowerCase().includes(rule.pattern.toLowerCase());
}

export function applyWriteRules(
  text: string,
  rules: readonly HardRule[],
): { readonly allowed: boolean; readonly matches: readonly HardRule[] } {
  const matches = rules.filter(
    (rule) => (rule.scope === 'note' || rule.scope === 'atom') && ruleMatches(rule, text),
  );
  const blocking = matches.some((rule) => rule.action === 'block_write');
  return { allowed: !blocking, matches };
}

export function applyRecallRules(
  items: readonly RecallItem[],
  rules: readonly HardRule[],
): RecallItem[] {
  return filterRecallItems(items, rules).kept;
}

export function filterRecallItems(
  items: readonly RecallItem[],
  rules: readonly HardRule[],
): { readonly kept: RecallItem[]; readonly dropped: readonly RecallDrop[] } {
  const kept: RecallItem[] = [];
  const dropped: RecallDrop[] = [];
  for (const item of items) {
    const hit = rules.find(
      (rule) =>
        (rule.scope === 'recall' || rule.scope === 'atom') &&
        rule.action === 'block_recall' &&
        ruleMatches(rule, item.text),
    );
    if (hit === undefined) kept.push(item);
    else dropped.push({ id: item.id, rule: hit.id });
  }
  return { kept, dropped };
}

export function resolveConflict(
  items: readonly RecallItem[],
  rules: readonly HardRule[],
): RecallItem[] {
  const pinned = new Set(
    rules.filter((rule) => rule.action === 'pin').map((rule) => rule.pattern),
  );
  return [...items].toSorted((a, b) => {
    if (pinned.has(a.id) !== pinned.has(b.id)) return pinned.has(a.id) ? -1 : 1;
    if (a.confidence !== b.confidence) return b.confidence - a.confidence;
    return b.validFrom - a.validFrom;
  });
}

export function orderConflictGroups(
  items: readonly RecallItem[],
  rules: readonly HardRule[],
): RecallItem[] {
  const byGroup = new Map<string, RecallItem[]>();
  for (const item of items) {
    if (item.conflictGroup === undefined) continue;
    const list = byGroup.get(item.conflictGroup) ?? [];
    list.push(item);
    byGroup.set(item.conflictGroup, list);
  }
  const orderedGroups = new Map<string, readonly RecallItem[]>();
  for (const [group, entries] of byGroup) orderedGroups.set(group, resolveConflict(entries, rules));
  const seen = new Set<string>();
  const out: RecallItem[] = [];
  for (const item of items) {
    if (item.conflictGroup === undefined) {
      out.push(item);
      continue;
    }
    if (seen.has(item.conflictGroup)) continue;
    seen.add(item.conflictGroup);
    out.push(...(orderedGroups.get(item.conflictGroup) ?? []));
  }
  return out;
}

export function parseCode(content: string, defaults: MemoryCode): MemoryCode {
  let data: unknown;
  let body: string;
  try {
    const parsed = parseFrontmatter(content);
    data = parsed.data;
    body = parsed.body;
  } catch {
    return defaults;
  }
  if (typeof data !== 'object' || data === null) {
    return { rules: defaults.rules, guidance: body.trim() || defaults.guidance };
  }
  const raw = (data as { rules?: unknown }).rules;
  const rules = Array.isArray(raw)
    ? raw.map(toHardRule).filter((rule): rule is HardRule => rule !== undefined)
    : [];
  return { rules: [...defaults.rules, ...rules], guidance: body.trim() || defaults.guidance };
}
