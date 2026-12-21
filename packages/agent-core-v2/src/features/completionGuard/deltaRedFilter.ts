import type { WorkGraphScheduler } from './workGraph';

export interface FailureSignature {
  readonly id: string;
  readonly filePath?: string;
  readonly message: string;
}

export interface DebouncedFailureResult {
  readonly confirmed: readonly FailureSignature[];
  readonly flaky: readonly FailureSignature[];
}

export interface DeltaRedResult {
  readonly ok: boolean;
  readonly newlyIntroduced: readonly FailureSignature[];
  readonly preExisting: readonly FailureSignature[];
  readonly fixed: readonly FailureSignature[];
  readonly affectedFailures: readonly FailureSignature[];
  readonly ignoredOutOfScope: readonly FailureSignature[];
}

export interface DeltaRedFilterOptions {
  readonly workGraph?: WorkGraphScheduler;
}

function normalizePath(raw: string): string {
  return raw.trim().replaceAll('\\', '/').replace(/^\.\//, '').toLowerCase();
}

function matchesAnyTarget(filePath: string | undefined, targets: ReadonlySet<string>): boolean {
  if (filePath === undefined || filePath.trim().length === 0) return false;
  const norm = normalizePath(filePath);
  for (const target of targets) {
    if (norm === target || norm.endsWith(`/${target}`) || target.endsWith(`/${norm}`)) {
      return true;
    }
  }
  return false;
}

export class DeltaRedFilter {
  filterAffectedFailures(
    failures: readonly FailureSignature[],
    touchedFiles: readonly string[],
    options: DeltaRedFilterOptions = {},
  ): {
    readonly affected: readonly FailureSignature[];
    readonly ignoredOutOfScope: readonly FailureSignature[];
  } {
    if (touchedFiles.length === 0) {
      return { affected: [], ignoredOutOfScope: [...failures] };
    }

    const scopePaths = new Set<string>(touchedFiles.map(normalizePath));
    if (options.workGraph !== undefined) {
      for (const file of touchedFiles) {
        const dependentIds = options.workGraph.invalidateDependentsOnExportChange(file);
        for (const depId of dependentIds) {
          scopePaths.add(normalizePath(depId));
        }
      }
    }

    const affected: FailureSignature[] = [];
    const ignoredOutOfScope: FailureSignature[] = [];
    for (const failure of failures) {
      if (matchesAnyTarget(failure.filePath, scopePaths) || scopePaths.has(normalizePath(failure.id))) {
        affected.push(failure);
      } else {
        ignoredOutOfScope.push(failure);
      }
    }
    return { affected, ignoredOutOfScope };
  }

  evaluateWithDebounce(
    run1Failures: readonly FailureSignature[],
    run2Failures: readonly FailureSignature[],
  ): DebouncedFailureResult {
    const run1Ids = new Set(run1Failures.map((f) => f.id));
    const run2Ids = new Set(run2Failures.map((f) => f.id));

    const confirmed: FailureSignature[] = [];
    const flaky: FailureSignature[] = [];
    const seen = new Set<string>();

    for (const failure of run2Failures) {
      seen.add(failure.id);
      if (run1Ids.has(failure.id)) {
        confirmed.push(failure);
      } else {
        flaky.push(failure);
      }
    }
    for (const failure of run1Failures) {
      if (seen.has(failure.id)) continue;
      if (!run2Ids.has(failure.id)) {
        flaky.push(failure);
      }
    }

    return { confirmed, flaky };
  }

  computeDeltaRed(
    baselineFailures: readonly FailureSignature[],
    currentFailures: readonly FailureSignature[],
    touchedFiles: readonly string[],
    options: DeltaRedFilterOptions = {},
  ): DeltaRedResult {
    const baselineIds = new Set(baselineFailures.map((f) => f.id));
    const currentIds = new Set(currentFailures.map((f) => f.id));

    const { affected, ignoredOutOfScope } = this.filterAffectedFailures(
      currentFailures,
      touchedFiles,
      options,
    );

    const newlyIntroduced: FailureSignature[] = [];
    const preExisting: FailureSignature[] = [];
    for (const failure of affected) {
      if (baselineIds.has(failure.id)) {
        preExisting.push(failure);
      } else {
        newlyIntroduced.push(failure);
      }
    }

    const fixed = baselineFailures.filter((f) => !currentIds.has(f.id));
    return {
      ok: newlyIntroduced.length === 0,
      newlyIntroduced,
      preExisting,
      fixed,
      affectedFailures: affected,
      ignoredOutOfScope,
    };
  }
}
