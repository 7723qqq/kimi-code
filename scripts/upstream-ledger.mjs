#!/usr/bin/env bun
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

import {
  assertLedgerClosure,
  assertLedgerOpenVerdict,
  closureRowsToCheck,
  collectReleaseCoverage,
  commitFilesForClosure,
  ensureReleaseTags,
  hasMappedEvidence,
  isExecutableProbe,
  isPortVerdict,
  LEDGER_VERDICTS,
  listCommitFiles,
  listIndexFiles,
  listReleaseOnlyCommits,
  listTreeFiles,
  loadForkState,
  mergeReleaseTags,
  parseTsvLedger,
  readTsvLedger,
  releasePrOf,
  releaseRowFromCommit,
  runFileCompletenessProbe,
  runProbe,
  setLedgerProbe,
  setLedgerVerdict,
  writeTsvLedger,
  RELEASE_LEDGER_COLUMNS,
  RELEASE_VERSIONS,
} from './lib/upstream-ledger-probes.mjs';

const ROOT = resolve(import.meta.dirname, '..');
const LEDGER = join(ROOT, '.upstream', 'ledger.tsv');
const RELEASE_LEDGER = join(ROOT, '.upstream', 'release-ledger.tsv');
const COLUMNS = [
  'pr',
  'sha',
  'title',
  'cluster',
  'verdict',
  'probe',
  'evidence',
  'batch_done',
  'approved_by',
  'updated',
  'files',
];
const BATCHES = ['B1', 'B2', 'B3', 'B4', 'B5', 'B6', 'B7', 'B8', 'B9', 'B10', 'B11', 'B12'];

function fail(message) {
  process.stderr.write(`upstream-ledger: ${message}\n`);
  process.exit(1);
}

function git(args) {
  const result = Bun.spawnSync(['git', ...args], { cwd: ROOT });
  if (result.exitCode !== 0) {
    fail(`git ${args.join(' ')} failed: ${result.stderr.toString().trim()}`);
  }
  return result.stdout.toString();
}

function today() {
  return new Date().toISOString().slice(0, 10);
}

function checkClosure(row, currentFiles, fetchMissing = false) {
  assertLedgerClosure(row, () => commitFilesForClosure(ROOT, row.sha, fetchMissing), currentFiles);
}

function checkChangedClosures(base, fetchMissing) {
  const resolvedBase = git(['rev-parse', '--verify', '--end-of-options', `${base}^{commit}`]).trim();
  const files = listTreeFiles(ROOT);
  let checked = 0;
  let failures = 0;
  const ledgers = [
    { path: '.upstream/ledger.tsv', columns: COLUMNS },
    { path: '.upstream/release-ledger.tsv', columns: RELEASE_LEDGER_COLUMNS },
  ].map(({ path, columns }) => ({
    path,
    before: parseTsvLedger(git(['show', `${resolvedBase}:${path}`]), path, columns),
    after: parseTsvLedger(git(['show', `HEAD:${path}`]), path, columns),
  }));
  const approvalHistory = ledgers.flatMap(({ before }) => before);
  for (const { path, before, after } of ledgers) {
    let rows;
    try {
      rows = closureRowsToCheck(before, after, files, approvalHistory);
    } catch (error) {
      failures += 1;
      process.stderr.write(`${path}: ${error.message}\n`);
      continue;
    }
    for (const row of rows) {
      checked += 1;
      try {
        checkClosure(row, files, fetchMissing);
      } catch (error) {
        failures += 1;
        process.stderr.write(`${path} ${row.sha} ${row.verdict}: ${error.message}\n`);
      }
    }
  }
  process.stdout.write(`check-closures: ${checked} new or changed closure verdicts, ${failures} failed\n`);
  if (failures > 0) process.exitCode = 1;
}

function verifyFileEvidence(row, fork) {
  try {
    if (!hasMappedEvidence(row)) return runFileCompletenessProbe(ROOT, row.sha, fork);
    checkClosure(row, fork.files);
    return { ok: true };
  } catch (error) {
    return { ok: false, detail: error.message };
  }
}

function emptyLedger() {
  return [];
}

function loadLedger() {
  if (!existsSync(LEDGER)) return emptyLedger();
  const text = readFileSync(LEDGER, 'utf8');
  const lines = text.split('\n').filter((line) => line.length > 0);
  if (lines.length === 0) return emptyLedger();
  const header = lines[0].split('\t');
  if (header.join('\t') !== COLUMNS.join('\t')) {
    fail(`ledger header does not match the ${COLUMNS.length} documented columns`);
  }
  return lines.slice(1).map((line, index) => {
    const fields = line.split('\t');
    if (fields.length !== COLUMNS.length) {
      fail(`ledger line ${index + 2} has ${fields.length} fields, expected ${COLUMNS.length}`);
    }
    const row = {};
    COLUMNS.forEach((column, position) => {
      row[column] = fields[position];
    });
    return row;
  });
}

function saveLedger(rows) {
  const lines = [COLUMNS.join('\t')];
  for (const row of rows) {
    const fields = COLUMNS.map((column) => {
      const value = String(row[column] ?? '');
      if (value.includes('\t') || value.includes('\n')) {
        fail(`field ${column} of ${row.sha} contains a tab or newline`);
      }
      return value;
    });
    lines.push(fields.join('\t'));
  }
  writeFileSync(LEDGER, `${lines.join('\n')}\n`, 'utf8');
}

function loadReleaseLedger() {
  try {
    return readTsvLedger(RELEASE_LEDGER, RELEASE_LEDGER_COLUMNS);
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
}

function saveReleaseLedger(rows) {
  try {
    writeTsvLedger(RELEASE_LEDGER, rows, RELEASE_LEDGER_COLUMNS);
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
}

function releaseCommits() {
  try {
    return listReleaseOnlyCommits(ROOT);
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
}

function clusterIndex(rows) {
  const index = new Map();
  for (const row of rows) {
    if (!index.has(row.sha)) index.set(row.sha, row.cluster);
  }
  return index;
}

function clusterOf(sha, hints) {
  return hints.get(sha) ?? 'unassigned';
}

function refresh() {
  git(['fetch', '--quiet', 'upstream']);
  const commitLines = git([
    'log',
    '--no-merges',
    '--reverse',
    '--format=%H%x1f%s',
    'upstream/main',
    '^main',
  ])
    .split('\n')
    .filter((line) => line.length > 0);
  const existing = loadLedger();
  const hints = clusterIndex(existing);
  const kept = new Map(existing.map((row) => [row.sha, row]));
  const added = [];
  for (const line of commitLines) {
    const [sha, subject] = line.split('\x1f');
    if (kept.has(sha)) continue;
    const match = /#(\d+)\)?\s*$/.exec(subject);
    const files = git([
      'diff-tree',
      '--no-commit-id',
      '--name-only',
      '-r',
      '-m',
      '--first-parent',
      sha,
    ])
      .split('\n')
      .filter((path) => path.length > 0).length;
    added.push({
      pr: match ? match[1] : '-',
      sha,
      title: subject.replace(/\s*\(#\d+\)$/, '').slice(0, 80),
      cluster: clusterOf(sha, hints),
      verdict: 'pending',
      probe: '-',
      evidence: '-',
      batch_done: 'no',
      approved_by: '-',
      updated: today(),
      files: String(files),
    });
  }
  const rows = [...existing, ...added].sort((a, b) => a.sha.localeCompare(b.sha));
  saveLedger(rows);
  process.stdout.write(
    `refresh: ${commitLines.length} open upstream commits, ${added.length} new rows\n`,
  );
}

/**
 * Add a row for every release-only commit that no ledger owns.
 *
 * The main ledger reads `upstream/main ^main` and is structurally blind to the
 * release branch, so a commit that only ever existed on a
 * `@moonshot-ai/kimi-code@<version>` tag would never be enumerated. This reads
 * the tags instead, keeps every existing row, refreshes its tag list, and adds
 * a pending row for each commit neither ledger owns.
 *
 * Rows whose commit is no longer release-only are reported, never deleted: a
 * row carries a reviewed verdict and its evidence, and upstream merging the
 * commit does not make that review wrong.
 */
function releaseRefresh() {
  // Fetch the moving baseline, then only the release tags this checkout lacks.
  // A bulk `--tags` fetch aborts when this fork has repointed a tag locally.
  git(['fetch', '--quiet', 'upstream', 'main']);
  try {
    ensureReleaseTags(ROOT);
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
  const commits = releaseCommits();
  const main = loadLedger();
  const release = loadReleaseLedger();
  const coverage = collectReleaseCoverage(commits, main, release);
  const kept = new Map(release.map((row) => [row.sha, row]));
  let retagged = 0;
  for (const { commit } of coverage.owned) {
    const row = kept.get(commit.sha);
    const merged = mergeReleaseTags(row.tags, commit.tags);
    if (merged === row.tags) continue;
    row.tags = merged;
    row.updated = today();
    retagged += 1;
  }
  const added = [];
  for (const commit of coverage.missing) {
    kept.set(commit.sha, releaseRowFromCommit(commit, listCommitFiles(ROOT, commit.sha).length, today()));
    added.push(commit.sha);
  }
  const rows = [...kept.values()].toSorted((left, right) => left.sha.localeCompare(right.sha));
  saveReleaseLedger(rows);
  process.stdout.write(
    `release-refresh: ${String(commits.length)} release-only commits over ${String(RELEASE_VERSIONS.length)} tags, ${String(coverage.tracked.length)} tracked by the main ledger, ${String(rows.length)} rows (${String(added.length)} added, ${String(retagged)} tag lists updated)\n`,
  );
  if (coverage.absorbed.length > 0) {
    process.stdout.write(
      `release-refresh: ${String(coverage.absorbed.length)} rows are no longer release-only and were kept: ${coverage.absorbed.map((row) => row.sha.slice(0, 10)).join(' ')}\n`,
    );
  }
  const mainShas = new Set(main.map((row) => row.sha));
  const duplicated = rows.filter((row) => mainShas.has(row.sha));
  if (duplicated.length > 0) {
    process.stdout.write(
      `release-refresh: ${String(duplicated.length)} release rows duplicate a main-ledger sha: ${duplicated.map((row) => row.sha.slice(0, 10)).join(' ')}\n`,
    );
  }
}

/**
 * The release line's gate: every release-only commit has an owner, every probe
 * runs, and every `ported` row carries every file its commit touched.
 *
 * The missing-row check is the reason this ledger exists. A release tag commit
 * with no row in either ledger is a capability nobody tracks, so it fails the
 * run by name instead of disappearing into a count. A commit owned by the main
 * ledger also has its live probe run here, which keeps the three known-present
 * release commits (#4875, #4905, #4922) on their probes rather than on a
 * duplicated row.
 */
function releaseVerify(rows) {
  const commits = releaseCommits();
  const main = loadLedger();
  const coverage = collectReleaseCoverage(commits, main, rows);

  const fork = loadForkState(ROOT);
  if (fork === null) {
    process.stdout.write(
      'FAIL completeness no merge base with upstream/main; run `git fetch upstream main`\n',
    );
    process.stdout.write('release-verify: not run; no merge base means no file evidence\n');
    process.exit(1);
  }

  const failures = [];
  let passes = 0;
  let historical = 0;
  let skipped = 0;
  let probeFailures = 0;
  for (const commit of coverage.missing) {
    const label = `#${releasePrOf(commit.subject)} ${commit.sha.slice(0, 10)}`;
    const detail = `release-only commit reachable from ${commit.tags.join(',')} has no row in .upstream/ledger.tsv or .upstream/release-ledger.tsv`;
    failures.push({ label, detail });
    process.stdout.write(`MISSING ${label} ${commit.subject}\n`);
  }

  for (const { row } of coverage.owned) {
    if (!isExecutableProbe(row.probe)) continue;
    const isHistorical = row.probe.startsWith('historical:');
    if (isHistorical) historical += 1;
    let outcome;
    try {
      outcome = runProbe(ROOT, row.probe);
    } catch (error) {
      outcome = { ok: false, detail: error instanceof Error ? error.message : String(error) };
    }
    const label = `#${row.pr} ${row.sha.slice(0, 10)}${isHistorical ? ' [historical]' : ''}`;
    if (outcome.skipped) {
      skipped += 1;
      process.stdout.write(`SKIP ${label} ${outcome.detail}\n`);
      continue;
    }
    if (!outcome.ok) {
      probeFailures += 1;
      failures.push({ label, detail: outcome.detail });
      process.stdout.write(`FAIL ${label} ${outcome.detail}\n`);
      continue;
    }
    passes += 1;
    process.stdout.write(`PASS ${label} ${outcome.detail} (verdict unchanged: ${row.verdict})\n`);
  }

  const openRows = rows.filter((row) => row.verdict === 'blocked' || row.verdict === 'partial');
  let approvedOpenRows = 0;
  for (const row of openRows) {
    try {
      assertLedgerOpenVerdict(row);
      approvedOpenRows += 1;
    } catch (error) {
      const label = `#${row.pr} ${row.sha.slice(0, 10)}`;
      const detail = error instanceof Error ? error.message : String(error);
      failures.push({ label, detail });
      process.stdout.write(`FAIL ${label} ${row.verdict} approval: ${detail}\n`);
    }
  }
  process.stdout.write(
    `open dispositions: ${String(openRows.length)} blocked/partial rows, ${String(approvedOpenRows)} approved\n`,
  );

  const closedRows = rows.filter((row) => isPortVerdict(row.verdict));
  let completeRows = 0;
  for (const row of closedRows) {
    const result = verifyFileEvidence(row, fork);
    if (result.ok) {
      completeRows += 1;
      continue;
    }
    const label = `#${row.pr} ${row.sha.slice(0, 10)}`;
    failures.push({ label, detail: result.detail });
    process.stdout.write(`FAIL ${label} completeness: ${result.detail}\n`);
  }
  process.stdout.write(
    `completeness: ${String(closedRows.length)} closed rows, ${String(completeRows)} carry every file of their commit\n`,
  );

  for (const { commit, row, via } of coverage.tracked) {
    if (!isExecutableProbe(row.probe)) continue;
    let outcome;
    try {
      outcome = runProbe(ROOT, row.probe);
    } catch (error) {
      outcome = { ok: false, detail: error instanceof Error ? error.message : String(error) };
    }
    const label = `TRACKED #${row.pr} ${commit.sha.slice(0, 10)} main-row-by-${via} ${row.verdict}`;
    if (outcome.skipped) {
      skipped += 1;
      process.stdout.write(`SKIP ${label} ${outcome.detail}\n`);
      continue;
    }
    if (!outcome.ok) {
      probeFailures += 1;
      failures.push({ label, detail: outcome.detail });
      process.stdout.write(`FAIL ${label} ${outcome.detail}\n`);
      continue;
    }
    passes += 1;
    process.stdout.write(`PASS ${label} ${outcome.detail}\n`);
  }

  process.stdout.write(
    `release-ledger: ${String(commits.length)} release-only commits over ${String(RELEASE_VERSIONS.length)} tags, ${String(rows.length)} rows, ${String(coverage.tracked.length)} tracked by the main ledger\n`,
  );
  process.stdout.write(
    `release-verify: ${String(passes)} probes pass (${String(historical)} of them historical), ${String(skipped)} skipped, ${String(probeFailures)} probe fail, ${String(failures.length - probeFailures)} completeness/missing-row/approval fail\n`,
  );
  if (failures.length > 0) process.exit(1);
}

/** Check live probes and recorded file evidence without advancing a verdict. */
function verify(rows, onlyBatch) {
  const inScope = (row) => onlyBatch === undefined || row.cluster === onlyBatch;
  const probeRows = rows.filter((row) => inScope(row) && isExecutableProbe(row.probe));
  const openRows = rows.filter(
    (row) => inScope(row) && (row.verdict === 'blocked' || row.verdict === 'partial'),
  );
  const closedRows = rows.filter((row) => inScope(row) && isPortVerdict(row.verdict));

  // The historical file audit cannot distinguish omissions from later removals without a merge base.
  const fork = loadForkState(ROOT);
  if (fork === null) {
    process.stdout.write(
      'FAIL completeness no merge base with upstream/main; run `git fetch upstream main`\n',
    );
    process.stdout.write('verify: not run; no merge base means no file evidence\n');
    process.exit(1);
  }

  const failures = [];
  let probeFailures = 0;
  let historical = 0;
  let skipped = 0;
  let passes = 0;
  for (const row of probeRows) {
    const isHistorical = row.probe.startsWith('historical:');
    if (isHistorical) historical += 1;
    let outcome;
    try {
      outcome = runProbe(ROOT, row.probe);
    } catch (error) {
      outcome = { ok: false, detail: error instanceof Error ? error.message : String(error) };
    }
    const label = `#${row.pr} ${row.cluster}${isHistorical ? ' [historical]' : ''}`;
    if (outcome.skipped) {
      // A runner mismatch is not a verdict on the port: Vitest-only suites and
      // bunfig-excluded files are printed and counted apart from pass/fail.
      skipped += 1;
      process.stdout.write(`SKIP ${label} ${outcome.detail}\n`);
      continue;
    }
    if (!outcome.ok) {
      probeFailures += 1;
      failures.push({ label, detail: outcome.detail });
      process.stdout.write(`FAIL ${label} ${outcome.detail}\n`);
      continue;
    }
    passes += 1;
    process.stdout.write(`PASS ${label} ${outcome.detail} (verdict unchanged: ${row.verdict})\n`);
  }

  let complete = 0;
  for (const row of closedRows) {
    const result = verifyFileEvidence(row, fork);
    if (result.ok) {
      complete += 1;
      continue;
    }
    const label = `#${row.pr} ${row.cluster}`;
    failures.push({ label, detail: result.detail });
    process.stdout.write(`FAIL ${label} completeness: ${result.detail}\n`);
  }
  process.stdout.write(
    `completeness: ${String(closedRows.length)} closed rows, ${String(complete)} carry every file of their PR\n`,
  );

  let approvedOpenRows = 0;
  for (const row of openRows) {
    try {
      assertLedgerOpenVerdict(row);
      approvedOpenRows += 1;
    } catch (error) {
      const label = `#${row.pr} ${row.cluster}`;
      const detail = error instanceof Error ? error.message : String(error);
      failures.push({ label, detail });
      process.stdout.write(`FAIL ${label} ${row.verdict} approval: ${detail}\n`);
    }
  }
  process.stdout.write(
    `open dispositions: ${String(openRows.length)} blocked/partial rows, ${String(approvedOpenRows)} approved\n`,
  );

  process.stdout.write(
    `verify: ${String(passes)} probes pass (${String(historical)} of them historical), ${String(skipped)} skipped, ${String(probeFailures)} probe fail, ${String(failures.length - probeFailures)} completeness/approval fail\n`,
  );
  if (failures.length > 0) process.exit(1);
}

/**
 * Print what one PR did to each file and what the fork carries now. This is the
 * evidence behind a completeness verdict, so it names paths rather than counts.
 */
function showFiles(rows, key) {
  const row =
    rows.find((candidate) => candidate.sha === key || candidate.sha.startsWith(key)) ??
    rows.find((candidate) => candidate.pr === key.replace(/^#/, ''));
  if (!row) fail(`no ledger row matches ${key}`);
  const fork = loadForkState(ROOT);
  if (fork === null) fail('no merge base with upstream/main; run `git fetch upstream main`');
  const result = runFileCompletenessProbe(ROOT, row.sha, fork);
  process.stdout.write(
    `#${row.pr} ${row.verdict} ${row.sha} — ${String(result.total)} files, base ${fork.base}\n`,
  );
  /** @type {Array<{title: string, entries: Array<{status: string, path: string}>}>} */
  const sections = [
    { title: 'never carried by this fork', entries: result.never },
    { title: 'carried and removed later', entries: result.removed },
    { title: 'kept after upstream deleted them', entries: result.kept },
    { title: 'allowlisted as deliberately not carried', entries: result.allowed },
    { title: 'exempt', entries: result.exempt },
  ];
  for (const section of sections) {
    process.stdout.write(`  ${section.title}: ${String(section.entries.length)}\n`);
    for (const entry of section.entries) {
      process.stdout.write(`    ${entry.status} ${entry.path}\n`);
    }
  }
  process.stdout.write(`  carried: ${String(result.carried.length)}\n`);
}

function report(rows) {
  const counts = new Map();
  const verdicts = new Set();
  for (const row of rows) {
    const key = row.cluster;
    if (!counts.has(key)) counts.set(key, new Map());
    const bucket = counts.get(key);
    bucket.set(row.verdict, (bucket.get(row.verdict) ?? 0) + 1);
    verdicts.add(row.verdict);
  }
  const ordered = [...verdicts];
  const header = ['batch', 'rows', ...ordered, 'closed', 'remaining'];
  process.stdout.write(`${header.join('\t')}\n`);
  let totalRemaining = 0;
  let totalRows = 0;
  for (const batch of [...counts.keys()].sort((a, b) => a.localeCompare(b))) {
    const bucket = counts.get(batch);
    const rowCount = [...bucket.values()].reduce((sum, value) => sum + value, 0);
    const cells = ordered.map((verdict) => String(bucket.get(verdict) ?? 0));
    const closed =
      (bucket.get('ported') ?? 0) +
      (bucket.get('equivalent') ?? 0) +
      (bucket.get('not-applicable') ?? 0);
    const remaining = rowCount - closed;
    totalRows += rowCount;
    totalRemaining += remaining;
    process.stdout.write(
      [batch, String(rowCount), ...cells, String(closed), String(remaining)].join('\t'),
    );
    process.stdout.write('\n');
  }
  process.stdout.write(
    `total\t${totalRows}\tclosed=${totalRows - totalRemaining}\tremaining=${totalRemaining}\n`,
  );
  if (totalRemaining > 0) process.stdout.write('STATUS: open\n');
  else process.stdout.write('STATUS: clear\n');
}

function checkClosureBeforeWrite(row) {
  checkClosure(row, row.verdict === 'not-applicable' ? new Set() : listIndexFiles(ROOT));
}

function setRow(rows, sha, verdict, options) {
  let row;
  try {
    row = setLedgerVerdict(rows, sha, verdict, options, today());
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
  saveLedger(rows);
  process.stdout.write(`set ${row.pr} (${row.cluster}) -> ${verdict}\n`);
}

function setProbe(rows, sha, probe) {
  let row;
  try {
    row = setLedgerProbe(rows, sha, probe, today());
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
  saveLedger(rows);
  process.stdout.write(`probe ${row.pr} (${row.cluster}) -> ${probe}\n`);
}

function releaseSetRow(rows, sha, verdict, options) {
  let row;
  try {
    row = setLedgerVerdict(rows, sha, verdict, options, today());
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
  saveReleaseLedger(rows);
  process.stdout.write(`release-set ${row.pr} (${row.cluster}) -> ${verdict}\n`);
}

function releaseSetProbe(rows, sha, probe) {
  let row;
  try {
    row = setLedgerProbe(rows, sha, probe, today());
  } catch (error) {
    fail(error instanceof Error ? error.message : String(error));
  }
  saveReleaseLedger(rows);
  process.stdout.write(`release-probe ${row.pr} (${row.cluster}) -> ${probe}\n`);
}

function setBatch(rows, batch) {
  const affected = rows.filter((row) => row.cluster === batch);
  if (affected.length === 0) fail(`no rows in ${batch}`);
  const unfinished = affected.filter(
    (row) => !isPortVerdict(row.verdict) && row.verdict !== 'not-applicable',
  );
  if (unfinished.length > 0) fail(`${batch} still has ${unfinished.length} unfinished rows`);
  for (const row of affected) {
    row.batch_done = 'yes';
    row.updated = today();
  }
  saveLedger(rows);
  process.stdout.write(`batch ${batch} marked done (${affected.length} rows)\n`);
}

function setCluster(rows, sha, cluster) {
  if (cluster !== 'unassigned' && !BATCHES.includes(cluster)) {
    fail(`cluster must be one of ${BATCHES.join(' ')} or unassigned`);
  }
  const row = rows.find((candidate) => candidate.sha === sha || candidate.sha.startsWith(sha));
  if (!row) fail(`no ledger row matches ${sha}`);
  row.cluster = cluster;
  row.updated = today();
  saveLedger(rows);
  process.stdout.write(`cluster ${row.pr} -> ${cluster}\n`);
}

function usage() {
  process.stdout.write(
    [
      'usage: bun scripts/upstream-ledger.mjs <command>',
      '',
      '  --refresh                  fetch upstream and add open commits as pending rows',
      '  --verify [--batch B4]       check probes and file evidence without changing verdicts',
      '  --release-refresh          fetch upstream main and any missing release tags, then add pending rows',
      '  --release-verify           verify release coverage and probes without changing verdicts',
      '  --check-closures <base> [--fetch-missing]',
      '                            check both committed ledgers against the base; fetch missing upstream objects only if requested',
      '  --files <sha|pr>           list what one PR did to each file and what the fork carries',
      '  --report                   batch x verdict matrix, plus remaining count',
      '  --set <sha> <verdict> --evidence <text> [--approved-by <github-link>]',
      '                            blocked/partial/not-applicable/equivalent need a GitHub approval link',
      '  --probe <sha> <probe>     attach test:/grep:/absent:/historical:/manual:  to a row',
      '  --release-set <sha> <verdict> --evidence <text> [--approved-by <github-link>]',
      '                            the same verdict write against the release ledger',
      '  --release-probe <sha> <probe>',
      '                            the same probe write against the release ledger',
      '  --cluster <sha> <batch>   move a row into B1..B12 or unassigned',
      '  --batch-done <B4>          mark a batch finished once nothing is open in it',
      '',
      `verdicts: ${[...LEDGER_VERDICTS].join(' ')}`,
      `batches: ${BATCHES.join(' ')}`,
    ].join('\n'),
  );
  process.stdout.write('\n');
}

function main() {
  const argv = process.argv.slice(2);
  const command = argv[0];
  if (!command || command === '--help') {
    usage();
    return;
  }
  if (command === '--check-closures') {
    const [, base, flag, extra] = argv;
    if (!base || (flag !== undefined && flag !== '--fetch-missing') || extra !== undefined) {
      fail('--check-closures needs <base> [--fetch-missing]');
    }
    try {
      checkChangedClosures(base, flag === '--fetch-missing');
    } catch (error) {
      fail(error.message);
    }
    return;
  }
  const rows = loadLedger();
  const readOption = (name) => {
    const index = argv.indexOf(name);
    return index === -1 ? undefined : argv[index + 1];
  };
  if (command === '--refresh') {
    refresh();
    return;
  }
  if (command === '--release-refresh') {
    releaseRefresh();
    return;
  }
  if (command === '--release-verify') {
    releaseVerify(loadReleaseLedger());
    return;
  }
  if (command === '--release-set') {
    const sha = argv[1];
    const verdict = argv[2];
    if (!sha || !verdict) fail('--release-set needs <sha> <verdict>');
    const releaseRows = loadReleaseLedger();
    releaseSetRow(releaseRows, sha, verdict, {
      evidence: readOption('--evidence'),
      approvedBy: readOption('--approved-by'),
      approvalHistory: [...rows, ...releaseRows],
      checkClosure: checkClosureBeforeWrite,
    });
    return;
  }
  if (command === '--release-probe') {
    const sha = argv[1];
    const probe = argv[2];
    if (!sha || !probe) fail('--release-probe needs <sha> <probe>');
    releaseSetProbe(loadReleaseLedger(), sha, probe);
    return;
  }
  if (rows.length === 0 && command !== '--refresh') fail('ledger is empty; run --refresh first');
  if (command === '--report') {
    report(rows);
    return;
  }
  if (command === '--verify') {
    const index = argv.indexOf('--batch');
    verify(rows, index === -1 ? undefined : argv[index + 1]);
    return;
  }
  if (command === '--files') {
    const key = argv[1];
    if (!key) fail('--files needs <sha|pr>');
    showFiles(rows, key);
    return;
  }
  if (command === '--set') {
    const sha = argv[1];
    const verdict = argv[2];
    if (!sha || !verdict) fail('--set needs <sha> <verdict>');
    setRow(rows, sha, verdict, {
      evidence: readOption('--evidence'),
      approvedBy: readOption('--approved-by'),
      approvalHistory: [...rows, ...loadReleaseLedger()],
      checkClosure: checkClosureBeforeWrite,
    });
    return;
  }
  if (command === '--probe') {
    const sha = argv[1];
    const probe = argv[2];
    if (!sha || !probe) fail('--probe needs <sha> <probe>');
    setProbe(rows, sha, probe);
    return;
  }
  if (command === '--batch-done') {
    const batch = argv[1];
    if (!batch) fail('--batch-done needs a batch id');
    setBatch(rows, batch);
    return;
  }
  if (command === '--cluster') {
    const sha = argv[1];
    const cluster = argv[2];
    if (!sha || !cluster) fail('--cluster needs <sha> <batch|unassigned>');
    setCluster(rows, sha, cluster);
    return;
  }
  fail(`unknown command ${command}`);
}

main();
