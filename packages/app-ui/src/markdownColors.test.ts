import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

const css = readFileSync(new URL('./markdown-tokens.css', import.meta.url), 'utf8');
const styleCss = readFileSync(new URL('./style.css', import.meta.url), 'utf8');

type Rgb = [number, number, number];
type Oklch = { l: number; c: number; h: number };
type Scheme = 'light' | 'dark';

function tokenDecl(name: string): string {
  const match = new RegExp(`--${name}:\\s*([^;]+);`).exec(css) ?? new RegExp(`--${name}:\\s*([^;]+);`).exec(styleCss);
  if (!match) throw new Error(`token --${name} is not declared`);
  return match[1]!.trim();
}

function splitTopLevel(text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let current = '';
  for (const char of text) {
    if (char === '(') depth += 1;
    if (char === ')') depth -= 1;
    if (char === ',' && depth === 0) {
      parts.push(current.trim());
      current = '';
      continue;
    }
    current += char;
  }
  if (current.trim()) parts.push(current.trim());
  return parts;
}

function parseOklch(text: string): Oklch {
  const match = /^oklch\(\s*([\d.]+)(%?)\s+([\d.]+)\s+([\d.]+)\s*\)$/.exec(text.trim());
  if (!match) throw new Error(`unsupported colour expression: ${text}`);
  const rawL = Number(match[1]);
  return {
    l: match[2] === '%' ? rawL / 100 : rawL,
    c: Number(match[3]),
    h: Number(match[4]),
  };
}

function mixOklch(a: Oklch, b: Oklch, weightA: number, weightB: number): Oklch {
  const total = weightA + weightB;
  return {
    l: (a.l * weightA + b.l * weightB) / total,
    c: (a.c * weightA + b.c * weightB) / total,
    h: (a.h * weightA + b.h * weightB) / total,
  };
}

function resolveColor(expression: string, scheme: Scheme, depth = 0): Oklch {
  if (depth > 8) throw new Error(`token nesting too deep at ${expression}`);
  const text = expression.trim();

  const lightDark = /^light-dark\(([\s\S]+)\)$/.exec(text);
  if (lightDark) {
    const parts = splitTopLevel(lightDark[1]!);
    if (parts.length !== 2) throw new Error(`malformed light-dark(): ${text}`);
    return resolveColor(scheme === 'light' ? parts[0]! : parts[1]!, scheme, depth + 1);
  }

  const mix = /^color-mix\(in oklch,\s*([\s\S]+)\)$/.exec(text);
  if (mix) {
    const parts = splitTopLevel(mix[1]!);
    if (parts.length !== 2) throw new Error(`malformed color-mix(): ${text}`);
    const weighted = parts.map((part) => {
      const match = /^([\s\S]+?)\s+([\d.]+)%$/.exec(part);
      return match
        ? { color: resolveColor(match[1]!, scheme, depth + 1), weight: Number(match[2]) }
        : { color: resolveColor(part, scheme, depth + 1), weight: 100 };
    });
    return mixOklch(weighted[0]!.color, weighted[1]!.color, weighted[0]!.weight, weighted[1]!.weight);
  }

  const reference = /^var\(--([\w-]+)\)$/.exec(text);
  if (reference) return resolveColor(tokenDecl(reference[1]!), scheme, depth + 1);

  return parseOklch(text);
}

function oklchToRgb({ l, c, h }: Oklch): Rgb {
  const hue = (h * Math.PI) / 180;
  const a = c * Math.cos(hue);
  const b = c * Math.sin(hue);
  const lCube = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const mCube = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const sCube = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const linear = [
    4.0767416621 * lCube - 3.3077115913 * mCube + 0.2309699292 * sCube,
    -1.2684380046 * lCube + 2.6097574011 * mCube - 0.3413193965 * sCube,
    -0.0041960863 * lCube - 0.7034186147 * mCube + 1.707614701 * sCube,
  ];
  return linear.map((value) => {
    const encoded = value <= 0.0031308 ? 12.92 * value : 1.055 * value ** (1 / 2.4) - 0.055;
    return Math.max(0, Math.min(255, Math.round(encoded * 255)));
  }) as Rgb;
}

function parseHex(hex: string): Rgb {
  return [1, 3, 5].map((index) => parseInt(hex.slice(index, index + 2), 16)) as Rgb;
}

function luminance([r, g, b]: Rgb): number {
  const [lr, lg, lb] = [r, g, b]
    .map((value) => value / 255)
    .map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4));
  return 0.2126 * lr! + 0.7152 * lg! + 0.0722 * lb!;
}

function contrast(a: Rgb, b: Rgb): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function syntaxDeclaration(role: string): RegExpMatchArray | null {
  return css.match(
    new RegExp(`--markdown-syntax-${role}-color: light-dark\\((#[\\da-f]{6}), (#[\\da-f]{6})\\)`),
  );
}

function syntaxBranch(role: string, scheme: Scheme): string {
  const index = scheme === 'light' ? 1 : 2;
  return syntaxDeclaration(role)?.[index] ?? '';
}

it('keeps keyword and number syntax readable on both code surfaces', () => {
  for (const role of ['keyword', 'number']) {
    expect(syntaxDeclaration(role), `--markdown-syntax-${role}-color`).not.toBeNull();
    for (const scheme of ['light', 'dark'] as const) {
      const surface = oklchToRgb(resolveColor(tokenDecl('markdown-code-background'), scheme));
      expect(
        contrast(parseHex(syntaxBranch(role, scheme)), surface),
        `${role} on the ${scheme} code surface`,
      ).toBeGreaterThanOrEqual(4.5);
    }
  }
});
