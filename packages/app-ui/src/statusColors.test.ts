import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync(new URL('./style.css', import.meta.url), 'utf8');
// Comments may contain braces; strip them (keeping line structure) so the
// block regexes below cannot truncate a :root block mid-file.
const tokenSource = css.replaceAll(/\/\*[\s\S]*?\*\//g, (comment) =>
  comment.replaceAll(/[^\n]/g, ' '),
);

function parseTokens(block: string): Record<string, string> {
  const tokens: Record<string, string> = {};
  for (const match of block.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) {
    tokens[match[1]!] = match[2]!.trim();
  }
  return tokens;
}

function blockOf(source: string, marker: string): string {
  const start = source.indexOf(marker);
  if (start === -1) throw new Error(`Missing block: ${marker}`);
  const open = source.indexOf('{', start);
  let depth = 0;
  for (let i = open; i < source.length; i++) {
    if (source[i] === '{') depth += 1;
    if (source[i] === '}') {
      depth -= 1;
      if (depth === 0) return source.slice(open + 1, i);
    }
  }
  throw new Error(`Unclosed block: ${marker}`);
}

// Single source: every colour token lives in a :root block and carries both
// schemes through light-dark(). The scheme blocks only hold non-colour tokens.
const root = Object.assign(
  {},
  ...[...tokenSource.matchAll(/:root\s*\{([^}]*)\}/g)].map((m) => parseTokens(m[1]!)),
);
const darkBlock = parseTokens(blockOf(tokenSource, 'html[data-color-scheme="dark"] {\n  --sheet'));
const systemDarkBlock = parseTokens(
  blockOf(
    tokenSource,
    '@media (prefers-color-scheme: dark) {\n  html[data-color-scheme="system"] {\n    --sheet',
  ),
);

// --color-sidebar-tint intentionally differs between explicit dark and system
// dark (macOS vibrancy wash), so it stays scheme-scoped.
const SCHEME_SCOPED_COLOUR_TOKENS = new Set(['--color-sidebar-tint']);

function colourTokensOutsideRoot(block: Record<string, string>): string[] {
  return Object.keys(block).filter(
    (key) => key.startsWith('--color-') && !SCHEME_SCOPED_COLOUR_TOKENS.has(key),
  );
}

type Oklch = { l: number; c: number; h: number; alpha: number };

function srgbToOklch([r8, g8, b8]: [number, number, number]): Oklch {
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const r = lin(r8);
  const g = lin(g8);
  const b = lin(b8);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const l_ = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const b2 = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  const c = Math.sqrt(a * a + b2 * b2);
  const h = c < 1e-6 ? 0 : ((Math.atan2(b2, a) * 180) / Math.PI + 360) % 360;
  return { l: l_, c, h, alpha: 1 };
}

function oklchToSrgb({ l, c, h, alpha }: Oklch): [number, number, number, number] {
  const hr = (h * Math.PI) / 180;
  const a = c * Math.cos(hr);
  const b = c * Math.sin(hr);
  const l_ = l + 0.3963377774 * a + 0.2158037573 * b;
  const m_ = l - 0.1055613458 * a - 0.0638541728 * b;
  const s_ = l - 0.0894841775 * a - 1.291485548 * b;
  const l3 = l_ ** 3;
  const m3 = m_ ** 3;
  const s3 = s_ ** 3;
  const r = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
  const g = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
  const bl = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.707614701 * s3;
  const enc = (v: number) => {
    const clamped = Math.min(1, Math.max(0, v));
    const out = clamped <= 0.0031308 ? 12.92 * clamped : 1.055 * clamped ** (1 / 2.4) - 0.055;
    return Math.round(out * 255);
  };
  return [enc(r), enc(g), enc(bl), alpha];
}

function mixOklch(a: Oklch, b: Oklch, weightA: number): Oklch {
  const weightB = 1 - weightA;
  const dh = ((b.h - a.h + 540) % 360) - 180;
  return {
    l: a.l * weightA + b.l * weightB,
    c: a.c * weightA + b.c * weightB,
    h: (a.h + dh * weightB + 360) % 360,
    alpha: a.alpha * weightA + b.alpha * weightB,
  };
}

function splitTopLevel(inner: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let current = '';
  for (const ch of inner) {
    if (ch === '(') depth += 1;
    else if (ch === ')') depth -= 1;
    if (ch === ',' && depth === 0) {
      parts.push(current);
      current = '';
      continue;
    }
    current += ch;
  }
  if (current.trim() !== '') parts.push(current);
  return parts.map((part) => part.trim());
}

function stripCall(value: string, name: string): string[] | null {
  const prefix = `${name}(`;
  if (!value.startsWith(prefix) || !value.endsWith(')')) return null;
  return splitTopLevel(value.slice(prefix.length, -1));
}

const NAMED: Record<string, [number, number, number]> = {
  black: [0, 0, 0],
  white: [255, 255, 255],
};

function parseColor(
  raw: string,
  tokens: Record<string, string>,
  scheme: 'light' | 'dark',
  depth = 0,
): Oklch {
  if (depth > 12) throw new Error(`Circular token reference: ${raw}`);
  const value = raw.trim();

  const lightDark = stripCall(value, 'light-dark');
  if (lightDark) {
    if (lightDark.length !== 2) throw new Error(`Malformed light-dark(): ${value}`);
    return parseColor(scheme === 'dark' ? lightDark[1]! : lightDark[0]!, tokens, scheme, depth + 1);
  }

  const alias = value.match(/^var\((--[\w-]+)\)$/);
  if (alias) {
    const next = tokens[alias[1]!];
    if (next === undefined) throw new Error(`Missing token: ${alias[1]}`);
    return parseColor(next, tokens, scheme, depth + 1);
  }

  const mix = stripCall(value, 'color-mix');
  if (mix) {
    const space = mix[0]!.replace(/^in\s+/, '').trim();
    const operands = mix.slice(1).map((operand) => {
      const match = operand.match(/^([\s\S]+?)\s+([\d.]+)%$/);
      return match
        ? { color: match[1]!.trim(), weight: Number(match[2]) / 100 }
        : { color: operand.trim(), weight: undefined as number | undefined };
    });
    if (operands.length !== 2) throw new Error(`Malformed color-mix(): ${value}`);
    const a = parseColor(operands[0]!.color, tokens, scheme, depth + 1);
    const b = parseColor(operands[1]!.color, tokens, scheme, depth + 1);
    let weightA = operands[0]!.weight;
    weightA ??= operands[1]!.weight !== undefined ? 1 - operands[1]!.weight : 0.5;
    if (space === 'oklch') return mixOklch(a, b, weightA);
    const [ar, ag, ab, aa] = oklchToSrgb(a);
    const [br, bg, bb, ba] = oklchToSrgb(b);
    const mixed: [number, number, number] = [
      Math.round(ar * weightA + br * (1 - weightA)),
      Math.round(ag * weightA + bg * (1 - weightA)),
      Math.round(ab * weightA + bb * (1 - weightA)),
    ];
    return { ...srgbToOklch(mixed), alpha: aa * weightA + ba * (1 - weightA) };
  }

  if (value === 'transparent') return { l: 0, c: 0, h: 0, alpha: 0 };
  if (value in NAMED) return { ...srgbToOklch(NAMED[value]!), alpha: 1 };

  const oklch = value.match(/^oklch\(\s*([\d.]+)%?\s+([\d.]+)\s+([\d.]+)\s*\)$/);
  if (oklch) {
    const rawL = Number(oklch[1]);
    return { l: rawL > 1 ? rawL / 100 : rawL, c: Number(oklch[2]), h: Number(oklch[3]), alpha: 1 };
  }

  if (value.startsWith('#')) {
    const hex = value.slice(1);
    return srgbToOklch([
      Number.parseInt(hex.slice(0, 2), 16),
      Number.parseInt(hex.slice(2, 4), 16),
      Number.parseInt(hex.slice(4, 6), 16),
    ]);
  }

  const rgb = value.match(/^rgba?\(([^)]+)\)$/);
  if (rgb) {
    const parts = rgb[1]!.replace(/\//g, ' ').split(/[\s,]+/).filter(Boolean).map(Number);
    const alpha = parts[3] ?? 1;
    return { ...srgbToOklch([parts[0]!, parts[1]!, parts[2]!]), alpha };
  }

  throw new Error(`Unsupported color: ${value}`);
}

function luminance([r, g, b]: [number, number, number]): number {
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return lin(r) * 0.2126 + lin(g) * 0.7152 + lin(b) * 0.0722;
}

function contrast(fg: [number, number, number], bg: [number, number, number]): number {
  const l1 = luminance(fg);
  const l2 = luminance(bg);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function over(fg: Oklch, bg: [number, number, number]): [number, number, number] {
  const [r, g, b, alpha] = oklchToSrgb(fg);
  return [
    Math.round(r * alpha + bg[0] * (1 - alpha)),
    Math.round(g * alpha + bg[1] * (1 - alpha)),
    Math.round(b * alpha + bg[2] * (1 - alpha)),
  ] as [number, number, number];
}

function pairOnSurface(
  tokens: Record<string, string>,
  scheme: 'light' | 'dark',
  fgName: string,
  bgName: string,
  surfaceName = '--color-bg',
): number {
  const surface = oklchToSrgb(parseColor(tokens[surfaceName]!, tokens, scheme)).slice(0, 3) as [number, number, number];
  const bg = over(parseColor(tokens[bgName]!, tokens, scheme), surface);
  const fg = over(parseColor(tokens[fgName]!, tokens, scheme), bg);
  return contrast(fg, bg);
}

describe('status color tokens', () => {
  it('keeps colour tokens in the single :root source (no scheme-specific colour blocks)', () => {
    expect(colourTokensOutsideRoot(darkBlock), 'dark block still declares colour tokens').toEqual([]);
    expect(
      colourTokensOutsideRoot(systemDarkBlock),
      'system dark block still declares colour tokens',
    ).toEqual([]);
  });

  it('meets WCAG AA 4.5:1 for warning, info badge text and diff lines in light mode', () => {
    expect(pairOnSurface(root, 'light', '--color-warning', '--color-warning-soft')).toBeGreaterThanOrEqual(4.5);
    expect(pairOnSurface(root, 'light', '--color-link', '--color-accent-soft')).toBeGreaterThanOrEqual(4.5);
    expect(pairOnSurface(root, 'light', '--color-diff-add-fg', '--color-diff-add-bg')).toBeGreaterThanOrEqual(4.5);
    expect(pairOnSurface(root, 'light', '--color-diff-del-fg', '--color-diff-del-bg')).toBeGreaterThanOrEqual(4.5);
  });

  it('meets WCAG AA 4.5:1 for link text on raised cards and diff lines in dark mode', () => {
    expect(pairOnSurface(root, 'dark', '--color-link', '--color-surface-raised', '--color-surface-raised')).toBeGreaterThanOrEqual(4.5);
    expect(pairOnSurface(root, 'dark', '--color-diff-add-fg', '--color-diff-add-bg')).toBeGreaterThanOrEqual(4.5);
    expect(pairOnSurface(root, 'dark', '--color-diff-del-fg', '--color-diff-del-bg')).toBeGreaterThanOrEqual(4.5);
  });

  it('contains no banned high-saturation hex values or rgba equivalents', () => {
    expect(css).not.toMatch(/#(?:ff3849|ff9500|16c456)\b/i);
    expect(css).not.toMatch(/rgba?\(\s*(?:255[\s,]+56[\s,]+73|255[\s,]+149[\s,]+0|22[\s,]+196[\s,]+86)/i);
  });
});
