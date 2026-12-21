export interface LcovFileCoverage {
  readonly filePath: string;
  readonly lineHits: ReadonlyMap<number, number>;
}

export interface UncoveredDiffLine {
  readonly filePath: string;
  readonly line: number;
  readonly code: string;
}

export interface DifferentialCoverageResult {
  readonly ok: boolean;
  readonly totalExecutableAddedLines: number;
  readonly coveredAddedLines: number;
  readonly hitRatio: number;
  readonly uncoveredLines: readonly UncoveredDiffLine[];
  readonly summary: string;
}

export interface CandidateCoverageItem {
  readonly id: string;
  readonly filePaths: readonly string[];
}

export interface CandidatePromotionResult {
  readonly promotedIds: readonly string[];
  readonly rejectedIds: readonly string[];
  readonly uncoveredByItem: ReadonlyMap<string, readonly UncoveredDiffLine[]>;
}

export interface DifferentialCoverageOptions {
  readonly minLineHitRatio?: number;
}

const DIFF_TEST_FILE_RE =
  /(?:^|\/)(?:tests?|__tests__|spec)\/|\.(?:test|spec)\.[cm]?[jt]sx?$|(?:^|\/)test_[^/]+\.py$|_test\.py$|_test\.go$/i;

const NON_EXECUTABLE_LINE_RE =
  /^\s*(?:$|[{}[\]();,]+$|import\b|export\s+type\b|type\s+[A-Za-z_]|interface\s+[A-Za-z_]|declare\b|readonly\s+[A-Za-z_]+\??:)/;

function normalizePath(raw: string): string {
  return raw.trim().replaceAll('\\', '/').replace(/^\.\//, '');
}

export function parseLcov(lcovText: string): ReadonlyMap<string, LcovFileCoverage> {
  const result = new Map<string, LcovFileCoverage>();
  let currentFile: string | undefined;
  let currentHits = new Map<number, number>();

  for (const rawLine of lcovText.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (line.startsWith('SF:')) {
      currentFile = normalizePath(line.slice(3));
      currentHits = new Map<number, number>();
      continue;
    }
    if (line.startsWith('DA:') && currentFile !== undefined) {
      const body = line.slice(3);
      const parts = body.split(',');
      const lineNo = Number.parseInt(parts[0] ?? '', 10);
      const hits = Number.parseInt(parts[1] ?? '', 10);
      if (Number.isFinite(lineNo) && Number.isFinite(hits)) {
        const prev = currentHits.get(lineNo) ?? 0;
        currentHits.set(lineNo, Math.max(prev, hits));
      }
      continue;
    }
    if (line === 'end_of_record' && currentFile !== undefined) {
      result.set(currentFile, { filePath: currentFile, lineHits: currentHits });
      currentFile = undefined;
      currentHits = new Map<number, number>();
    }
  }

  if (currentFile !== undefined) {
    result.set(currentFile, { filePath: currentFile, lineHits: currentHits });
  }
  return result;
}

interface AddedSourceLine {
  readonly filePath: string;
  readonly line: number;
  readonly code: string;
}

export function extractAddedExecutableLines(diffText: string): readonly AddedSourceLine[] {
  const added: AddedSourceLine[] = [];
  let currentFile: string | undefined;
  let currentNewLine = 0;

  for (const rawLine of diffText.split(/\r?\n/)) {
    const header = /^diff --git a\/(.+?) b\/(.+)$/.exec(rawLine);
    if (header !== null) {
      currentFile = normalizePath(header[2] ?? header[1] ?? '');
      currentNewLine = 0;
      continue;
    }
    if (rawLine.startsWith('+++ b/')) {
      currentFile = normalizePath(rawLine.slice('+++ b/'.length));
      continue;
    }
    const hunk = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(rawLine);
    if (hunk?.[1] !== undefined) {
      currentNewLine = Number.parseInt(hunk[1], 10);
      continue;
    }
    if (currentFile === undefined || DIFF_TEST_FILE_RE.test(currentFile)) {
      continue;
    }
    if (rawLine.startsWith('+') && !rawLine.startsWith('+++')) {
      const code = rawLine.slice(1);
      if (currentNewLine > 0 && !NON_EXECUTABLE_LINE_RE.test(code)) {
        added.push({ filePath: currentFile, line: currentNewLine, code: code.trim() });
      }
      currentNewLine += 1;
      continue;
    }
    if (rawLine.startsWith(' ')) {
      currentNewLine += 1;
    }
  }
  return added;
}

function findCoverageForFile(
  lcovMap: ReadonlyMap<string, LcovFileCoverage>,
  relPath: string,
): LcovFileCoverage | undefined {
  const exact = lcovMap.get(relPath);
  if (exact !== undefined) return exact;
  const lower = relPath.toLowerCase();
  for (const [key, cov] of lcovMap) {
    const keyLower = key.toLowerCase();
    if (keyLower === lower || keyLower.endsWith(`/${lower}`) || lower.endsWith(`/${keyLower}`)) {
      return cov;
    }
  }
  return undefined;
}

export class DifferentialCoverageGate {
  evaluate(
    lcovText: string,
    diffText: string,
    options: DifferentialCoverageOptions = {},
  ): DifferentialCoverageResult {
    const minRatio = options.minLineHitRatio ?? 1.0;
    const lcovMap = parseLcov(lcovText);
    const addedLines = extractAddedExecutableLines(diffText);

    if (addedLines.length === 0) {
      return {
        ok: true,
        totalExecutableAddedLines: 0,
        coveredAddedLines: 0,
        hitRatio: 1,
        uncoveredLines: [],
        summary: 'No newly added executable lines require differential coverage.',
      };
    }

    const uncoveredLines: UncoveredDiffLine[] = [];
    let coveredAddedLines = 0;

    for (const entry of addedLines) {
      const fileCov = findCoverageForFile(lcovMap, entry.filePath);
      const hits = fileCov?.lineHits.get(entry.line) ?? 0;
      if (hits > 0) {
        coveredAddedLines += 1;
      } else {
        uncoveredLines.push({
          filePath: entry.filePath,
          line: entry.line,
          code: entry.code,
        });
      }
    }

    const hitRatio = coveredAddedLines / addedLines.length;
    const ok = hitRatio >= minRatio;
    const sample = uncoveredLines
      .slice(0, 4)
      .map((u) => `${u.filePath}:${u.line}`)
      .join(', ');
    const summary = ok
      ? `Differential coverage passed (${coveredAddedLines}/${addedLines.length} added executable lines covered).`
      : `Differential coverage failed (${coveredAddedLines}/${addedLines.length} covered; uncovered: ${sample}).`;

    return {
      ok,
      totalExecutableAddedLines: addedLines.length,
      coveredAddedLines,
      hitRatio,
      uncoveredLines,
      summary,
    };
  }

  promoteCandidateItems(
    candidates: readonly CandidateCoverageItem[],
    lcovText: string,
    diffText: string,
    options: DifferentialCoverageOptions = {},
  ): CandidatePromotionResult {
    const minRatio = options.minLineHitRatio ?? 1.0;
    const lcovMap = parseLcov(lcovText);
    const allAdded = extractAddedExecutableLines(diffText);

    const promotedIds: string[] = [];
    const rejectedIds: string[] = [];
    const uncoveredByItem = new Map<string, readonly UncoveredDiffLine[]>();

    for (const candidate of candidates) {
      const normalizedTargets = candidate.filePaths.map((p) => normalizePath(p).toLowerCase());
      const itemAdded = allAdded.filter((entry) => {
        const lower = entry.filePath.toLowerCase();
        return normalizedTargets.some(
          (t) => lower === t || lower.endsWith(`/${t}`) || t.endsWith(`/${lower}`),
        );
      });

      if (itemAdded.length === 0) {
        promotedIds.push(candidate.id);
        continue;
      }

      const uncovered: UncoveredDiffLine[] = [];
      let covered = 0;
      for (const entry of itemAdded) {
        const fileCov = findCoverageForFile(lcovMap, entry.filePath);
        const hits = fileCov?.lineHits.get(entry.line) ?? 0;
        if (hits > 0) covered += 1;
        else uncovered.push({ filePath: entry.filePath, line: entry.line, code: entry.code });
      }

      const ratio = covered / itemAdded.length;
      if (ratio >= minRatio) {
        promotedIds.push(candidate.id);
      } else {
        rejectedIds.push(candidate.id);
        uncoveredByItem.set(candidate.id, uncovered);
      }
    }

    return {
      promotedIds,
      rejectedIds,
      uncoveredByItem,
    };
  }
}
