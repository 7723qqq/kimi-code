import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import { afterAll, describe, expect, test } from 'bun:test';

import {
  assertLedgerClosure,
  assertLedgerOpenVerdict,
  classifyCommitFiles,
  classifyVitestProbeResult,
  closureRowsToCheck,
  escapeTestNamePattern,
  isExecutableProbe,
  isVitestSuite,
  leafTestName,
  listCommitFiles,
  listTouchedPaths,
  loadForkState,
  readBunfigIgnorePatterns,
  runFileCompletenessProbe,
  runPatternProbe,
  runProbe,
  runTestProbe,
  setLedgerVerdict,
} from '../lib/upstream-ledger-probes.mjs';

const ROOT = join(import.meta.dirname, '..', '..');
const MISSING = 'scripts/does-not-exist-zzz.ts';

test('an absent probe whose target ripgrep cannot read is a failure, not a verified deletion', () => {
  const outcome = runPatternProbe(ROOT, `absent:zzz-never-present-zzz@${MISSING}`, false);

  expect(outcome.ok).toBe(false);
  expect(outcome.detail).toContain('could not run');
  expect(outcome.detail).toContain('rg exited 2');
});

test('a grep probe whose target ripgrep cannot read is a failure too', () => {
  const outcome = runPatternProbe(ROOT, `grep:workspaces@${MISSING}`, true);

  expect(outcome.ok).toBe(false);
  expect(outcome.detail).toContain('could not run');
  expect(outcome.detail).toContain('rg exited 2');
});

test('an absent probe passes only when ripgrep really searched and found nothing', () => {
  expect(runPatternProbe(ROOT, 'absent:zzz-never-present-zzz@package.json', false)).toEqual({
    ok: true,
    detail: 'absent',
  });
});

test('an absent probe fails while the pattern is still present', () => {
  const outcome = runPatternProbe(ROOT, 'absent:workspaces@package.json', false);

  expect(outcome.ok).toBe(false);
  expect(outcome.detail).toContain('pattern still present');
});

test('a grep probe passes when the pattern is present', () => {
  const outcome = runPatternProbe(ROOT, 'grep:workspaces@package.json', true);

  expect(outcome.ok).toBe(true);
  expect(outcome.detail).toContain('workspaces');
});

test('a malformed probe is rejected instead of being treated as a pass', () => {
  expect(() => runPatternProbe(ROOT, 'absent:no-target-here', false)).toThrow(
    'absent: probe needs <pattern>@<path>: absent:no-target-here',
  );
  expect(() => runPatternProbe(ROOT, 'grep:no-target-here', true)).toThrow(
    'grep: probe needs <pattern>@<path>: grep:no-target-here',
  );
});

test('a historical probe is told apart from a live one', () => {
  expect(isExecutableProbe('test:a.ts#case')).toBe(true);
  expect(isExecutableProbe('grep:x@a.ts')).toBe(true);
  expect(isExecutableProbe('historical:grep:x@a.ts')).toBe(true);
  expect(isExecutableProbe('manual:looked at it by hand')).toBe(false);
  expect(isExecutableProbe('-')).toBe(false);
});

test('a historical probe holds while its wrapped probe no longer resolves', () => {
  const outcome = runProbe(ROOT, 'historical:grep:zzz-never-present-zzz@package.json');

  expect(outcome.ok).toBe(true);
  expect(outcome.detail).toContain('no longer resolves');
});

test('a historical probe fails once its wrapped probe resolves again', () => {
  const outcome = runProbe(ROOT, 'historical:grep:workspaces@package.json');

  expect(outcome.ok).toBe(false);
  expect(outcome.detail).toContain('restore the live probe');
});

test('a historical probe must wrap an executable probe', () => {
  expect(() => runProbe(ROOT, 'historical:manual:nothing to run')).toThrow(
    'historical: probe needs an executable probe inside it',
  );
  expect(() => runProbe(ROOT, 'manual:not executable')).toThrow('not an executable probe');
});

// The probe runner defects the M40 replay proved: Bun 1.4.4 matches the leaf
// test name, not a `describe > test` path; `--test-name-pattern` is a regex;
// and a package's bunfig exclusions or a Vitest-only suite must not read as a
// failed port. The spawns run at module scope because a test body is bounded
// at one second.
const runnerOutcomes = {
  composite: runTestProbe(
    ROOT,
    'test:packages/agent-core-v2/test/features/tower/store.test.ts#merge gate > requires mission-matching tower acceptance for an artifact and performs a real merge',
  ),
  escaped: runTestProbe(
    ROOT,
    'test:packages/agent-core-v2/test/session/agentLifecycle/agentLifecycle.test.ts#seeds [permission] config rules into the agent rules service',
  ),
  vitest: runTestProbe(
    ROOT,
    'test:packages/app-components/test/slashMenuPointer.test.ts#drops highlights that only match the hidden skill prefix when computing ranges from the query',
  ),
};
const joinedProbe = Bun.spawnSync(
  ['bun', 'scripts/upstream-ledger.mjs', '--probe', '4527', 'test:a.ts#x; test:b.ts#y'],
  { cwd: ROOT },
);

test('a describe > test name is reduced to the leaf Bun matches', () => {
  expect(leafTestName('conversation fold tool notes > keeps the note')).toBe('keeps the note');
  expect(leafTestName('plain name')).toBe('plain name');
});

test('a test name is escaped before it becomes a regex', () => {
  expect(escapeTestNamePattern('seeds [permission] (x) a.b')).toBe(
    'seeds \\[permission\\] \\(x\\) a\\.b',
  );
});

test('a Vitest-only suite is detected from its imports', () => {
  expect(isVitestSuite(join(ROOT, 'packages/app-components/test/slashMenuPointer.test.ts'))).toBe(
    true,
  );
  expect(isVitestSuite(join(ROOT, 'packages/agent-core-v2/test/features/tower/store.test.ts'))).toBe(
    false,
  );
});

test('the package bunfig pathIgnorePatterns are read', () => {
  const { patterns } = readBunfigIgnorePatterns(
    ROOT,
    join(ROOT, 'packages/agent-core-v2/test/features/tower/store.test.ts'),
  );

  expect(patterns).toContain('test/features/tower/store.test.ts');
  expect(patterns).toContain('**/*.e2e.test.ts');
});

test('a composite name runs as its leaf even when bunfig excludes the file', () => {
  expect(runnerOutcomes.composite.ok).toBe(true);
  expect(runnerOutcomes.composite.skipped).toBeUndefined();
});

test('a test name with regex metacharacters runs as a literal', () => {
  expect(runnerOutcomes.escaped.ok).toBe(true);
});

test('a Vitest-only suite runs under Vitest and reports a real pass', () => {
  expect(runnerOutcomes.vitest.ok).toBe(true);
  expect(runnerOutcomes.vitest.skipped).toBeUndefined();
  expect(runnerOutcomes.vitest.detail).toContain('pass');
});

test('Vitest probe classification rejects skipped-only runs and wrong names even when Vitest exits 0', () => {
  const name = 'wraps long lines instead of scrolling horizontally';
  const passOut = [
    `  \u2713 test/pastedTextDialog.test.ts > PastedTextDialog > ${name} 68ms`,
    '      Tests  1 passed | 3 skipped (4)',
  ].join('\n');
  expect(classifyVitestProbeResult(0, passOut, name)).toEqual({
    ok: true,
    detail: '1 pass (vitest)',
  });

  const wrongNameOut = [
    '  \u2193 test/pastedTextDialog.test.ts > PastedTextDialog > other test',
    '      Tests  4 skipped (4)',
  ].join('\n');
  const wrongName = classifyVitestProbeResult(0, wrongNameOut, 'zzz nonexistent probe name');
  expect(wrongName.ok).toBe(false);
  expect(wrongName.detail).toContain('test name never ran under vitest');

  const failOut = [
    `  \u00d7 test/pastedTextDialog.test.ts > PastedTextDialog > ${name} 12ms`,
    ' FAIL  test/pastedTextDialog.test.ts > PastedTextDialog > ' + name,
    '      Tests  1 failed (1)',
  ].join('\n');
  const failed = classifyVitestProbeResult(1, failOut, name);
  expect(failed.ok).toBe(false);
  expect(failed.suiteLoadFailed).toBeUndefined();
  expect(failed.detail).toContain('test failed under vitest');

  const loadFailOut = [
    ' FAIL  test/pastedTextDialog.test.ts [ test/pastedTextDialog.test.ts ]',
    "Error: Cannot find module '/@fs/C:/x/app-i18n/src/index.ts'",
    '      Tests  no tests',
  ].join('\n');
  expect(classifyVitestProbeResult(1, loadFailOut, name)).toEqual({
    ok: false,
    suiteLoadFailed: true,
    detail: 'suite failed to load under vitest',
  });

  const vitestFourLoadFailOut = [
    ' FAIL  |agent-core-v2| test/features/task/taskLifecycle.test.ts [ test/features/task/taskLifecycle.test.ts ]',
    'TypeError: undefined is not an object',
    '      Tests  no tests',
  ].join('\n');
  expect(classifyVitestProbeResult(1, vitestFourLoadFailOut, name)).toEqual({
    ok: false,
    suiteLoadFailed: true,
    detail: 'suite failed to load under vitest',
  });
});

test('a bunfig-excluded bun:test that runs and fails is not a skip', () => {
  expect(excludedFailure.ok).toBe(false);
  expect(excludedFailure.skipped).toBeUndefined();
  expect(excludedFailure.detail).toContain('test failed');
});

test('a test probe with two test: halves joined by ; is rejected at write time', () => {
  expect(joinedProbe.exitCode).toBe(1);
  expect(joinedProbe.stderr.toString()).toContain('one probe per row');
});

describe('current checkout evidence', () => {
  const upstream = () => [
    { status: 'A', path: 'src/missing.ts' },
    { status: 'M', path: 'src/consumer.ts' },
    { status: 'A', path: '.changeset/upstream.md' },
  ];
  const forkFiles = new Set(['src/consumer.ts', 'src/existing.ts']);
  const decision = {
    sha: '1'.repeat(40),
    batch_done: 'no',
    verdict: 'equivalent',
    probe: 'test:test/wiring.test.ts#production routing',
    approved_by: 'https://github.com/example/project/pull/42#pullrequestreview-1000',
    evidence: 'mapped: {"summary":"production routing and failure evidence","paths":{"src/missing.ts":"src/existing.ts"}}',
  };

  test('moving code can account for a missing path, but ported cannot use the same map', () => {
    expect(() => {
      assertLedgerClosure(decision, upstream, forkFiles);
    }).not.toThrow();
    expect(() => {
      assertLedgerClosure({ ...decision, verdict: 'ported' }, upstream, forkFiles);
    }).toThrow('requires an equivalent verdict');
  });

  test('a mapping covers only its exact obligation, not a different module or later change', () => {
    const nextUpstream = () => [...upstream(), { status: 'M', path: 'src/new-registration.ts' }];
    expect(() => {
      assertLedgerClosure(decision, nextUpstream, forkFiles);
    }).toThrow('src/new-registration.ts');
  });

  test('an unwired missing file cannot be replaced by a reference to a nonexistent path', () => {
    expect(() => {
      assertLedgerClosure(decision, upstream, new Set(['src/consumer.ts']));
    }).toThrow('missing upstream path and a tracked replacement');
  });

  test('a waiver needs a current approval link rather than an author name', () => {
    const unapproved = { ...decision, approved_by: 'prior audit' };
    expect(() => {
      assertLedgerClosure(unapproved, upstream, forkFiles);
    }).toThrow('approval link');
    expect(() => {
      assertLedgerClosure({ ...unapproved, verdict: 'not-applicable' }, upstream, forkFiles);
    }).toThrow('approval link');
  });

  test('a subsequent patch cannot redirect the approved mapping with the same approval', () => {
    const redirected = { ...decision, evidence: decision.evidence.replace('src/existing.ts', 'src/other.ts') };
    expect(() => closureRowsToCheck([decision], [redirected], forkFiles)).toThrow('new approval link');

    const renewed = { ...redirected, approved_by: decision.approved_by.replace('1000', '1001') };
    expect(closureRowsToCheck([decision], [renewed], forkFiles)).toEqual([renewed]);
  });

  test('an earlier approval cannot close another upstream revision, even from the other ledger', () => {
    const next = { ...decision, sha: '2'.repeat(40) };
    expect(() => closureRowsToCheck([], [next], forkFiles, [decision])).toThrow('different upstream commit');
    expect(closureRowsToCheck([], [decision, next], forkFiles)).toEqual([decision, next]);
  });

  test('removing a recorded replacement rechecks the obligation without editing the ledger', () => {
    expect(closureRowsToCheck([decision], [decision], forkFiles)).toEqual([]);
    expect(closureRowsToCheck([decision], [decision], new Set(['src/consumer.ts']))).toEqual([decision]);
  });

  test('unfinished ledger obligations cannot disappear or be marked complete', () => {
    const blocked = { ...decision, verdict: 'blocked' };
    expect(() => closureRowsToCheck([blocked], [], forkFiles)).toThrow('ledger row removed');
    expect(() => closureRowsToCheck([blocked], [blocked, blocked], forkFiles)).toThrow('duplicate ledger row');
    const batchDone = { ...blocked, batch_done: 'yes' };
    expect(() => closureRowsToCheck([blocked], [batchDone], forkFiles)).toThrow('cannot be marked batch_done');
  });

  const approvalLink = 'https://github.com/example/project/pull/42#issuecomment-1000';
  const renewedLink = 'https://github.com/example/project/pull/42#issuecomment-1001';

  test('blocked and partial writes require a GitHub approval link instead of a spec name', () => {
    const rows = [
      {
        ...decision,
        sha: '3'.repeat(40),
        verdict: 'pending',
        probe: 'manual:checked',
        evidence: '-',
        approved_by: '-',
      },
    ];
    expect(() =>
      setLedgerVerdict(
        rows,
        '3'.repeat(40),
        'blocked',
        {
          evidence: 'missing half',
          approvedBy: 'user (spec nova-cable-black-widow approval 2026-12-16)',
        },
        '2026-12-03',
      ),
    ).toThrow('GitHub approval link');
    expect(() =>
      setLedgerVerdict(
        rows,
        '3'.repeat(40),
        'partial',
        { evidence: 'missing half', approvedBy: 'prior audit' },
        '2026-12-03',
      ),
    ).toThrow('GitHub approval link');
    expect(rows[0]?.verdict).toBe('pending');

    const written = setLedgerVerdict(
      rows,
      '3'.repeat(40),
      'blocked',
      { evidence: 'missing half', approvedBy: approvalLink },
      '2026-12-03',
    );
    expect(written.verdict).toBe('blocked');
    expect(written.approved_by).toBe(approvalLink);
  });

  test('pending and closed rows cannot become blocked or partial without a new approval link', () => {
    const pending = {
      ...decision,
      sha: '4'.repeat(40),
      verdict: 'pending',
      probe: 'manual:checked',
      evidence: '-',
      approved_by: '-',
    };
    const blocked = {
      ...pending,
      verdict: 'blocked',
      evidence: 'blocked on the missing half',
      approved_by: 'user (spec nova-cable-black-widow approval 2026-12-16)',
    };
    expect(() => closureRowsToCheck([pending], [blocked], forkFiles)).toThrow('approval link');
    expect(() =>
      closureRowsToCheck(
        [pending],
        [{ ...pending, verdict: 'partial', evidence: 'half carried', approved_by: 'prior audit' }],
        forkFiles,
      ),
    ).toThrow('approval link');

    const closed = {
      ...decision,
      sha: '5'.repeat(40),
      evidence: 'equivalent with plain evidence',
      approved_by: approvalLink,
    };
    expect(() =>
      closureRowsToCheck(
        [closed],
        [{ ...closed, verdict: 'blocked', approved_by: closed.approved_by }],
        forkFiles,
      ),
    ).toThrow('changed disposition requires a new approval link');
    expect(() =>
      closureRowsToCheck(
        [closed],
        [{ ...closed, verdict: 'partial', approved_by: 'prior audit' }],
        forkFiles,
      ),
    ).toThrow('approval link');

    const approved = { ...blocked, approved_by: approvalLink };
    expect(closureRowsToCheck([pending], [approved], forkFiles)).toEqual([approved]);
  });

  test('editing the evidence or probe of an approved blocked row requires a new approval link', () => {
    const blocked = {
      ...decision,
      sha: '6'.repeat(40),
      verdict: 'blocked',
      evidence: 'blocked on the missing half',
      approved_by: approvalLink,
    };
    expect(() =>
      closureRowsToCheck([blocked], [{ ...blocked, evidence: 'a different story' }], forkFiles),
    ).toThrow('changed blocked row requires a new approval link');
    expect(() =>
      closureRowsToCheck([blocked], [{ ...blocked, probe: 'manual:other' }], forkFiles),
    ).toThrow('changed blocked row requires a new approval link');
    const renewed = { ...blocked, evidence: 'a different story', approved_by: renewedLink };
    expect(closureRowsToCheck([blocked], [renewed], forkFiles)).toEqual([renewed]);
  });

  test('legacy blocked rows stay readable but cannot be edited under the legacy approver', () => {
    const historical = {
      ...decision,
      verdict: 'blocked',
      evidence: 'blocked on the missing half',
      approved_by: approvalLink,
    };
    expect(() => {
      assertLedgerClosure(historical, () => [], new Set());
    }).not.toThrow();
    expect(() => {
      assertLedgerOpenVerdict(historical);
    }).not.toThrow();

    const pending = { ...historical, verdict: 'pending', probe: '-', evidence: '-', approved_by: '-' };
    expect(closureRowsToCheck([pending], [historical], new Set())).toEqual([historical]);
    expect(() =>
      closureRowsToCheck(
        [historical],
        [{ ...historical, evidence: 'edited under the legacy approval' }],
        new Set(),
      ),
    ).toThrow('new approval link');
  });
});

/**
 * A two-branch repository the file-completeness check is pointed at.
 *
 * The fixture is built while the module is evaluated rather than in a hook,
 * because the runner bounds a single test body at one second and the fixture
 * needs a dozen git processes. Every test below then reads the same tree.
 */
const fixture = mkdtempSync(join(tmpdir(), 'ledger-probes-'));

function git(args: readonly string[]): string {
  const result = Bun.spawnSync(['git', ...args], { cwd: fixture, stdout: 'pipe', stderr: 'pipe' });
  if (result.exitCode !== 0) {
    throw new Error(`git ${args.join(' ')} failed: ${result.stderr.toString()}`);
  }
  return result.stdout.toString();
}

function commit(message: string, files: Readonly<Record<string, string | null>>): void {
  for (const [path, contents] of Object.entries(files)) {
    if (contents === null) {
      git(['rm', '-q', path]);
      continue;
    }
    mkdirSync(dirname(join(fixture, path)), { recursive: true });
    writeFileSync(join(fixture, path), contents, 'utf8');
  }
  git(['add', '-A']);
  git(['commit', '-qm', message]);
}

let base = '';
let prSha = '';
let cleanSha = '';
let mergeSha = '';

{
  git(['init', '-q', '-b', 'main']);
  git(['config', 'user.email', 't@example.invalid']);
  git(['config', 'user.name', 't']);
  commit('fork point', {
    'src/a.ts': 'a1\n',
    'src/drop-me.ts': 'drop\n',
    'src/later-removed.ts': 'later\n',
    '.changeset/base.md': 'base\n',
  });
  base = git(['rev-parse', 'HEAD']).trim();

  // The upstream line: one PR that touches every case, then a PR that touches
  // nothing the fork is missing.
  git(['checkout', '-q', '-b', 'upstream-line']);
  commit('the PR under audit', {
    'src/never-carried.ts': 'new\n',
    'src/allowlisted.ts': 'new\n',
    'src/a.ts': 'a2\n',
    'src/later-removed.ts': 'later2\n',
    'src/drop-me.ts': null,
    '.changeset/pr.md': 'pr\n',
  });
  prSha = git(['rev-parse', 'HEAD']).trim();
  commit('a second PR', { 'src/a.ts': 'a3\n' });
  cleanSha = git(['rev-parse', 'HEAD']).trim();

  // The fork line: its own work, and one shared file removed later.
  git(['checkout', '-q', 'main']);
  commit('fork work', { 'src/fork-only.ts': 'fork\n', 'src/a.ts': 'a-fork\n' });
  commit('fork removes a shared file', { 'src/later-removed.ts': null });

  // A merge, because `git show` prints no diff for a merge at all.
  git(['checkout', '-q', '-b', 'side']);
  commit('side work', { 'src/side.ts': 'side\n' });
  git(['checkout', '-q', 'main']);
  git(['merge', '--no-ff', '-qm', 'merge side', 'side']);
  mergeSha = git(['rev-parse', 'HEAD']).trim();

  // Two "evil merges" introduce and then remove a path, each inside the merge
  // commit itself. A plain `git log --name-only` never lists a merge's paths,
  // so this only reaches the ever-carried set when the log is merge-aware.
  git(['checkout', '-q', '-b', 'merge-side2']);
  commit('side work for the first evil merge', { 'src/side2.ts': 'side2\n' });
  git(['checkout', '-q', 'main']);
  git(['merge', '--no-ff', '-qm', 'merge side2', 'merge-side2']);
  writeFileSync(join(fixture, 'src', 'merge-born.ts'), 'born in the merge\n', 'utf8');
  git(['add', '-A']);
  git(['commit', '--amend', '--no-edit']);

  git(['checkout', '-q', '-b', 'merge-side3']);
  commit('side work for the second evil merge', { 'src/side3.ts': 'side3\n' });
  git(['checkout', '-q', 'main']);
  git(['merge', '--no-ff', '-qm', 'merge side3', 'merge-side3']);
  git(['rm', '-q', 'src/merge-born.ts']);
  git(['commit', '--amend', '--no-edit']);

  mkdirSync(join(fixture, 'tools', 'review'), { recursive: true });
  writeFileSync(
    join(fixture, 'tools', 'review', 'upstream-drift-allow.txt'),
    '# deliberate\nsrc/allowlisted.ts\n',
    'utf8',
  );

  // A bunfig-excluded bun:test suite whose named case fails. The exclusion must
  // not turn a run that executed and failed into a skip.
  mkdirSync(join(fixture, 'packages', 'failing', 'test'), { recursive: true });
  writeFileSync(
    join(fixture, 'packages', 'failing', 'package.json'),
    JSON.stringify({ name: 'failing', private: true }),
    'utf8',
  );
  writeFileSync(
    join(fixture, 'packages', 'failing', 'bunfig.toml'),
    '[test]\npathIgnorePatterns = ["**/*.failing.test.ts"]\n',
    'utf8',
  );
  writeFileSync(
    join(fixture, 'packages', 'failing', 'test', 'excluded.failing.test.ts'),
    "import { expect, test } from 'bun:test';\n\ntest('fails under its own assertion', () => {\n  expect(1).toBe(2);\n});\n",
    'utf8',
  );
}

const forkState = loadForkState(fixture, { base, ref: 'HEAD' });
const excludedFailure = runTestProbe(
  fixture,
  'test:packages/failing/test/excluded.failing.test.ts#fails under its own assertion',
);

afterAll(() => {
  rmSync(fixture, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

describe('per-PR file completeness', () => {
  test('a PR file is listed with the status git reports for it', () => {
    const entries = listCommitFiles(fixture, prSha);

    expect(entries).toContainEqual({ status: 'A', path: 'src/never-carried.ts' });
    expect(entries).toContainEqual({ status: 'M', path: 'src/a.ts' });
    expect(entries).toContainEqual({ status: 'D', path: 'src/drop-me.ts' });
  });

  test('a merge commit lists the files it brought in', () => {
    expect(listCommitFiles(fixture, mergeSha)).toEqual([{ status: 'A', path: 'src/side.ts' }]);
  });

  test('a file the fork never carried fails the row, and each other state is named', () => {
    const result = runFileCompletenessProbe(fixture, prSha, forkState);

    expect(result.ok).toBe(false);
    expect(result.never.map((entry) => entry.path)).toEqual(['src/never-carried.ts']);
    expect(result.allowed.map((entry) => entry.path)).toEqual(['src/allowlisted.ts']);
    expect(result.removed.map((entry) => entry.path)).toEqual(['src/later-removed.ts']);
    expect(result.kept.map((entry) => entry.path)).toEqual(['src/drop-me.ts']);
    expect(result.exempt.map((entry) => entry.path)).toEqual(['.changeset/pr.md']);
    expect(result.carried.map((entry) => entry.path)).toEqual(['src/a.ts']);
    expect(result.detail).toContain('1 of 6 files were never carried');
  });

  test('a PR whose files are all accounted for passes', () => {
    const result = runFileCompletenessProbe(fixture, cleanSha, forkState);

    expect(result.ok).toBe(true);
    expect(result.never).toEqual([]);
  });

  test('the fork side is unanswerable without a merge base, so it is not a pass', () => {
    expect(loadForkState(fixture)).toBeNull();
  });

  test('a path introduced only by a merge is still in the ever-carried set', () => {
    expect(listTouchedPaths(fixture, base)).toContain('src/merge-born.ts');

    const result = classifyCommitFiles([{ status: 'A', path: 'src/merge-born.ts' }], forkState);

    expect(result.removed.map((entry) => entry.path)).toEqual(['src/merge-born.ts']);
    expect(result.never).toEqual([]);
  });

  test('classification separates the two ways a path can be missing', () => {
    const result = classifyCommitFiles(
      [
        { status: 'A', path: 'src/present.ts' },
        { status: 'M', path: 'src/base-only.ts' },
        { status: 'M', path: 'src/touched.ts' },
        { status: 'A', path: 'src/allowed.ts' },
        { status: 'A', path: 'src/never.ts' },
        { status: 'D', path: 'src/present.ts' },
        { status: 'D', path: 'src/gone.ts' },
        { status: 'A', path: '.changeset/x.md' },
      ],
      {
        files: new Set(['src/present.ts']),
        baseFiles: new Set(['src/base-only.ts']),
        touched: new Set(['src/touched.ts']),
        allow: new Set(['src/allowed.ts']),
        exemptPrefixes: ['.changeset/'],
      },
    );

    expect(result.carried.map((entry) => entry.path)).toEqual(['src/present.ts', 'src/gone.ts']);
    expect(result.removed.map((entry) => entry.path)).toEqual(['src/base-only.ts', 'src/touched.ts']);
    expect(result.allowed.map((entry) => entry.path)).toEqual(['src/allowed.ts']);
    expect(result.never.map((entry) => entry.path)).toEqual(['src/never.ts']);
    expect(result.kept.map((entry) => entry.path)).toEqual(['src/present.ts']);
    expect(result.exempt.map((entry) => entry.path)).toEqual(['.changeset/x.md']);
  });
});
