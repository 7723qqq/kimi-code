const LATIN = /[a-z0-9]+/g;
const CJK = /[\u3400-\u9FFF\u3040-\u30FF\uFF00-\uFFEF]+/g;
const MAX_TERM_CHARS = 0xffff;
export const MAX_TERM_BYTES = 0xffff;

export function normalizeLiteral(text: string): string {
  return text.normalize('NFKC').toLowerCase();
}

export function tokenize(str: unknown): string[] {
  const s = normalizeLiteral(String(str));
  const terms: string[] = [];
  const latin = s.match(LATIN);
  if (latin) for (const t of latin) if (t.length <= MAX_TERM_CHARS) terms.push(t);
  const runs = s.match(CJK) ?? [];
  for (const r of runs) {
    for (let i = 0; i < r.length; i++) {
      const ch = r.charAt(i);
      terms.push(ch);
      if (i + 1 < r.length) terms.push(ch + r.charAt(i + 1));
    }
  }
  return terms;
}
