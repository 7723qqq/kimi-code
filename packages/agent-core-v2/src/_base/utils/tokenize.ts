const LATIN = /[a-z0-9]+/g;
const CJK = /[\u3400-\u9FFF\u3040-\u30FF\uFF00-\uFFEF]+/g;
const MAX_TERM_CHARS = 0xffff;

export function normalizeLiteral(text: string): string {
  return text.normalize('NFKC').toLowerCase();
}

export function tokenize(input: unknown): string[] {
  const text = normalizeLiteral(String(input));
  const terms: string[] = [];
  const latin = text.match(LATIN);
  if (latin) {
    for (const term of latin) {
      if (term.length <= MAX_TERM_CHARS) terms.push(term);
    }
  }
  const runs = text.match(CJK) ?? [];
  for (const run of runs) {
    for (let index = 0; index < run.length; index++) {
      const current = run.charAt(index);
      terms.push(current);
      if (index + 1 < run.length) terms.push(current + run.charAt(index + 1));
    }
  }
  return terms;
}
