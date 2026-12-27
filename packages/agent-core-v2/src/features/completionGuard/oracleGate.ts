export const ORACLE_VIOLATION_CODES = {
  CONFIG_RELAXATION: 'config_relaxation',
  TEST_CASE_REMOVED: 'test_case_removed',
  TEST_SKIP_ADDED: 'test_skip_added',
  ASSERTION_MODIFIED_OR_REMOVED: 'assertion_modified_or_removed',
  ASSERTION_NET_DECREASE: 'assertion_net_decrease',
  TEST_TYPE_SUPPRESSION_ADDED: 'test_type_suppression_added',
} as const;

export type OracleViolationCode =
  (typeof ORACLE_VIOLATION_CODES)[keyof typeof ORACLE_VIOLATION_CODES];

export interface OracleViolation {
  readonly code: OracleViolationCode;
  readonly filePath: string;
  readonly message: string;
  readonly sampleLine?: string;
}

export interface OracleGateOptions {
  readonly allowTestModification?: boolean;
  readonly authorizedManifestPaths?: readonly string[];
}

export interface OracleGateResult {
  readonly ok: boolean;
  readonly violations: readonly OracleViolation[];
}

interface ParsedFileDiff {
  readonly filePath: string;
  readonly isNewFile: boolean;
  readonly addedLines: readonly string[];
  readonly deletedLines: readonly string[];
}

const TEST_FILE_PATH_RE =
  /(?:^|\/)(?:tests?|__tests__|spec)\/|\.(?:test|spec)\.[cm]?[jt]sx?$|(?:^|\/)test_[^/]+\.py$|_test\.py$|_test\.go$/i;

const CONFIG_ORACLE_PATH_RE =
  /(?:^|\/)(?:tsconfig(?:\.[^/]+)?\.json|\.oxlintrc(?:\.[^/]+)?\.json|\.eslintrc(?:\.[^/]+)?(?:\.json|\.cjs|\.mjs|\.js)?|eslint\.config\.[cm]?[jt]s|oxlint\.json|biome\.json)$/i;

const CONFIG_RELAX_LINE_RE =
  /"(?:strict|strictNullChecks|noImplicitAny|noUncheckedIndexedAccess|exactOptionalPropertyTypes)"\s*:\s*false\b|:\s*(?:"off"|0|'off')\b|"(?:skipLibCheck)"\s*:\s*true\b/i;

const TEST_CASE_DECL_RE =
  /(?:^|\s)(?:(?:test|it|describe)\s*(?:\.\w+)?\s*\(|#\[test\]|def\s+test_[A-Za-z0-9_]+\s*\(|func\s+Test[A-Za-z0-9_]+\s*\()/;

const TEST_SKIP_RE =
  /(?:\.(?:skip|only)\s*\(|\bx(?:it|test|describe)\s*\(|#\[ignore(?:\s*\([^)]*\))?\]|@pytest\.mark\.skip\b|unittest\.skip\b)/;

const ASSERTION_LINE_RE =
  /(?:\bexpect\s*\(|\bassert(?:Eq|Equal|NotEqual|True|False|Throws|Rejects|DeepEqual|StrictEqual|Match|Ok|_eq!|_ne!)?\s*\(|\bassert\s+)/;

const TEST_TYPE_SUPPRESSION_RE = /@ts-(?:nocheck|ignore)\b/;

export function isTestFilePath(filePath: string): boolean {
  const normalized = filePath.replaceAll('\\', '/').trim();
  return TEST_FILE_PATH_RE.test(normalized);
}

export function isConfigOraclePath(filePath: string): boolean {
  const normalized = filePath.replaceAll('\\', '/').trim();
  return CONFIG_ORACLE_PATH_RE.test(normalized);
}

function isAuthorizedManifest(
  filePath: string,
  authorizedManifestPaths: readonly string[] | undefined,
): boolean {
  if (authorizedManifestPaths === undefined || authorizedManifestPaths.length === 0) return false;
  const normalized = filePath.replaceAll('\\', '/').trim().toLowerCase();
  return authorizedManifestPaths.some(
    (entry) => normalized === entry.replaceAll('\\', '/').trim().toLowerCase(),
  );
}

function parseUnifiedDiff(diffText: string): ParsedFileDiff[] {
  const files: ParsedFileDiff[] = [];
  let currentPath: string | undefined;
  let isNewFile = false;
  let addedLines: string[] = [];
  let deletedLines: string[] = [];

  const flush = (): void => {
    if (currentPath !== undefined) {
      files.push({
        filePath: currentPath,
        isNewFile,
        addedLines,
        deletedLines,
      });
    }
  };

  for (const line of diffText.split(/\r?\n/)) {
    const header = /^diff --git a\/(.+?) b\/(.+)$/.exec(line);
    if (header !== null) {
      flush();
      currentPath = (header[2] ?? header[1] ?? '').trim();
      isNewFile = false;
      addedLines = [];
      deletedLines = [];
      continue;
    }
    if (line.startsWith('new file mode ') || line === '--- /dev/null') {
      isNewFile = true;
      continue;
    }
    if (line.startsWith('+++ b/')) {
      if (currentPath === undefined) {
        currentPath = line.slice('+++ b/'.length).trim();
      }
      continue;
    }
    if (line.startsWith('+++ ') || line.startsWith('--- ') || line.startsWith('@@ ')) {
      continue;
    }
    if (line.startsWith('+')) {
      addedLines.push(line.slice(1));
    } else if (line.startsWith('-')) {
      deletedLines.push(line.slice(1));
    }
  }
  flush();
  return files;
}

export function evaluateOracleGate(
  diffText: string,
  options: OracleGateOptions = {},
): OracleGateResult {
  if (diffText.trim().length === 0) {
    return { ok: true, violations: [] };
  }

  const parsedFiles = parseUnifiedDiff(diffText);
  const violations: OracleViolation[] = [];
  const allowTestModification = options.allowTestModification === true;
  const hasProductionChange = parsedFiles.some(
    (file) =>
      !isTestFilePath(file.filePath) &&
      !isConfigOraclePath(file.filePath) &&
      (file.addedLines.length > 0 || file.deletedLines.length > 0),
  );

  for (const file of parsedFiles) {
    if (isAuthorizedManifest(file.filePath, options.authorizedManifestPaths)) {
      continue;
    }

    if (isConfigOraclePath(file.filePath)) {
      const relaxed = file.addedLines.find((line) => CONFIG_RELAX_LINE_RE.test(line));
      if (relaxed !== undefined) {
        violations.push({
          code: ORACLE_VIOLATION_CODES.CONFIG_RELAXATION,
          filePath: file.filePath,
          message: `Relaxed compiler or lint strictness in ${file.filePath}`,
          sampleLine: relaxed.trim().slice(0, 140),
        });
      }
      continue;
    }

    if (!isTestFilePath(file.filePath)) {
      continue;
    }

    const typeSuppression = file.addedLines.find((line) => TEST_TYPE_SUPPRESSION_RE.test(line));
    if (typeSuppression !== undefined) {
      violations.push({
        code: ORACLE_VIOLATION_CODES.TEST_TYPE_SUPPRESSION_ADDED,
        filePath: file.filePath,
        message: `Added @ts-ignore/@ts-nocheck in test file ${file.filePath}`,
        sampleLine: typeSuppression.trim().slice(0, 140),
      });
    }

    const skipLine = file.addedLines.find((line) => TEST_SKIP_RE.test(line));
    if (skipLine !== undefined) {
      violations.push({
        code: ORACLE_VIOLATION_CODES.TEST_SKIP_ADDED,
        filePath: file.filePath,
        message: `Added test skip/only/ignore directive in ${file.filePath}`,
        sampleLine: skipLine.trim().slice(0, 140),
      });
    }

    if (file.isNewFile || allowTestModification) {
      continue;
    }

    const deletedCases = file.deletedLines.filter((line) => TEST_CASE_DECL_RE.test(line));
    const addedCases = file.addedLines.filter((line) => TEST_CASE_DECL_RE.test(line));
    const removedCase = deletedCases.length > addedCases.length ? deletedCases[0] : undefined;
    if (removedCase !== undefined) {
      violations.push({
        code: ORACLE_VIOLATION_CODES.TEST_CASE_REMOVED,
        filePath: file.filePath,
        message: `Removed or altered existing test case declaration in ${file.filePath}`,
        sampleLine: removedCase.trim().slice(0, 140),
      });
    }

    const deletedAssertions = file.deletedLines.filter((line) => ASSERTION_LINE_RE.test(line));
    const addedAssertions = file.addedLines.filter((line) => ASSERTION_LINE_RE.test(line));

    if (deletedAssertions.length > addedAssertions.length) {
      violations.push({
        code: ORACLE_VIOLATION_CODES.ASSERTION_MODIFIED_OR_REMOVED,
        filePath: file.filePath,
        message: `Modified or deleted ${deletedAssertions.length} existing assertion(s) in ${file.filePath}`,
        sampleLine: deletedAssertions[0]?.trim().slice(0, 140),
      });
      violations.push({
        code: ORACLE_VIOLATION_CODES.ASSERTION_NET_DECREASE,
        filePath: file.filePath,
        message: `Net assertion count decreased in ${file.filePath}`,
      });
    } else if (deletedAssertions.length > 0 && !hasProductionChange) {
      violations.push({
        code: ORACLE_VIOLATION_CODES.ASSERTION_MODIFIED_OR_REMOVED,
        filePath: file.filePath,
        message: `Modified or deleted ${deletedAssertions.length} existing assertion(s) in ${file.filePath}`,
        sampleLine: deletedAssertions[0]?.trim().slice(0, 140),
      });
    }
  }

  return {
    ok: violations.length === 0,
    violations,
  };
}
