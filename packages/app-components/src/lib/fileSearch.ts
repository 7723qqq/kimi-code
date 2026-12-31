import { escapeRegExp } from '@moonshot-ai/app-core/lib';

export interface FileMatch {
  line: number;
  start: number;
  end: number;
}

// Store a prefix count per line, not an object per occurrence. Even a single-character
// search in a large file only needs extra offsets for the active line.
export function fileSearch(rows: readonly string[], query: string) {
  const pattern = new RegExp(escapeRegExp(query), 'giu');
  const counts = new Uint32Array(rows.length);
  let total = 0;
  if (query) {
    for (const [i, row] of rows.entries()) {
      while (pattern.test(row)) total++;
      counts[i] = total;
    }
  }
  let active = -1;
  let starts = new Uint32Array(0);

  function matchAt(index: number): FileMatch | undefined {
    if (!Number.isInteger(index) || index < 0 || index >= total) return undefined;
    let lo = 0;
    let hi = counts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if ((counts[mid] ?? 0) <= index) lo = mid + 1;
      else hi = mid;
    }
    const previous = counts[lo - 1] ?? 0;
    if (active !== lo) {
      active = lo;
      starts = new Uint32Array((counts[lo] ?? 0) - previous);
      const row = rows[lo] ?? '';
      let i = 0;
      while (pattern.test(row)) starts[i++] = pattern.lastIndex - query.length;
    }
    const start = starts[index - previous] ?? 0;
    return { line: lo + 1, start, end: start + query.length };
  }

  return { total, matchAt };
}
