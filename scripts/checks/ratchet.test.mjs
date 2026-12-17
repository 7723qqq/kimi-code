import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import {
  compareCounts,
  countFindings,
  createMainResolver,
  describeFiles,
  exitMatchesFindings,
  isUnreadConfig,
  levelOf,
  main,
  ratchetConfigProblems,
  ratchetRules,
  rawConfigProblems,
  ruleOf,
  trackedFiles,
} from './ratchet.mjs';

const BIN = join(import.meta.dirname, '../../node_modules/.bin');
const TSGOLINT = join(BIN, process.platform === 'win32' ? 'tsgolint.exe' : 'tsgolint');

await test('ruleOf turns an oxlint diagnostic code into the config rule name', () => {
  assert.equal(ruleOf('typescript(no-explicit-any)'), 'typescript/no-explicit-any');
  assert.equal(ruleOf('eslint(no-empty)'), 'eslint/no-empty');
  assert.equal(ruleOf('react-hooks(exhaustive-deps)'), 'react/exhaustive-deps');
  assert.equal(ruleOf(undefined), undefined);
  assert.equal(ruleOf(''), undefined);
});

await test('levelOf and describeFiles normalize rule levels and override scopes', () => {
  assert.equal(levelOf('error'), 'error');
  assert.equal(levelOf('deny'), 'error');
  assert.equal(levelOf(['warn', { allowEmptyCatch: true }]), 'warn');
  assert.equal(levelOf('allow'), 'off');
  assert.equal(levelOf(0), 'off');
  assert.equal(levelOf(2), 'error');
  assert.equal(describeFiles(['a.ts']), 'a.ts');
  assert.equal(describeFiles(['a.ts', 'b.ts']), 'a.ts, b.ts');
  assert.equal(describeFiles(['a.ts', 'b.ts', 'c.ts']), 'a.ts (+2 more)');
});

await test('ratchetRules collects the rules that a config turns on at the root and in overrides', () => {
  const rules = ratchetRules({
    rules: { 'eslint/no-empty': 'error', 'eslint/no-console': 'off', 'eslint/no-var': 0, 'eslint/eqeqeq': 1 },
    overrides: [
      { rules: { 'eslint/no-console': 'warn', 'vitest/valid-title': 'allow' } },
      { rules: { 'typescript/switch-exhaustiveness-check': ['error', { considerDefaultExhaustiveForUnions: false }] } },
    ],
  });
  assert.deepEqual(
    rules,
    new Set(['eslint/eqeqeq', 'eslint/no-console', 'eslint/no-empty', 'typescript/switch-exhaustiveness-check']),
  );
});

await test('ratchetRules counts plugin rules turned on only by an override plugin', () => {
  const rules = ratchetRules(
    { overrides: [{ files: ['**/*.test.ts'], plugins: ['vitest'], rules: {} }] },
    [
      { scope: 'vitest', value: 'no-focused-tests', category: 'correctness' },
      { scope: 'jest', value: 'no-hooks', category: 'correctness' },
    ],
  );
  assert.deepEqual(rules, new Set(['vitest/no-focused-tests']));
});

const UNUSED = {
  message: 'Unused oxlint-disable directive (no problems were reported).',
  severity: 'error',
  filename: 'packages/core/src/a.ts',
};

function isEnforcedFixture(diagnostic) {
  return diagnostic.severity !== 'warning' || diagnostic.code === 'eslint(eqeqeq)';
}

await test('countFindings counts the warnings of frozen rules per file and keeps enforced findings, unused directives and unmatched warnings apart', () => {
  const frozen = (code, filename) => ({ code, severity: 'warning', message: 'Frozen finding.', filename });
  const ENFORCED = { code: 'eslint(eqeqeq)', severity: 'error', message: 'Expected ===.', filename: 'packages/core/src/a.ts' };
  const ENFORCED_WARNING = { code: 'eslint(eqeqeq)', severity: 'warning', message: 'Expected ===.', filename: 'packages/core/src/a.ts' };
  const PARSE_ERROR = { severity: 'error', message: 'Unexpected token', filename: 'packages/core/src/c.ts' };
  const NOT_FROZEN = { code: 'eslint(no-var)', severity: 'warning', message: 'Unexpected var.', filename: 'packages/core/src/a.ts' };
  const NO_CODE = { severity: 'warning', message: 'Expected a semicolon.', filename: 'packages/core/src/c.ts' };
  const { counts, unused, enforced, unmatched } = countFindings(
    [
      frozen('eslint(no-empty)', 'apps/desktop/src/a.ts'),
      frozen('eslint(no-empty)', 'apps/desktop/src/a.ts'),
      frozen('eslint(no-empty)', 'apps/desktop/src/b.ts'),
      frozen('react-hooks(exhaustive-deps)', 'apps/vis/web/src/a.tsx'),
      ENFORCED,
      ENFORCED_WARNING,
      PARSE_ERROR,
      NOT_FROZEN,
      NO_CODE,
      UNUSED,
    ],
    new Set(['eslint/no-empty', 'react/exhaustive-deps']),
    isEnforcedFixture,
  );
  assert.deepEqual(counts, {
    'eslint/no-empty': { 'apps/desktop/src/a.ts': 2, 'apps/desktop/src/b.ts': 1 },
    'react/exhaustive-deps': { 'apps/vis/web/src/a.tsx': 1 },
  });
  assert.deepEqual(unused, [UNUSED]);
  assert.deepEqual(enforced, [ENFORCED, ENFORCED_WARNING, PARSE_ERROR]);
  assert.deepEqual(unmatched, [NOT_FROZEN, NO_CODE]);
});

await test('countFindings treats a non-warning finding as enforced by default', () => {
  const error = { code: 'eslint(eqeqeq)', severity: 'error', message: 'Expected ===.', filename: 'a.ts' };
  const warning = { code: 'eslint(eqeqeq)', severity: 'warning', message: 'Expected ===.', filename: 'a.ts' };
  const result = countFindings([error, warning], new Set(['eslint/eqeqeq']));
  assert.deepEqual(result.enforced, [error]);
  assert.deepEqual(result.counts, { 'eslint/eqeqeq': { 'a.ts': 1 } });
});

await test('exitMatchesFindings accepts a failing exit only when an error was reported, and a clean exit only when none was', () => {
  const warning = { severity: 'warning', message: 'Frozen finding.' };
  const error = { severity: 'error', message: 'Expected ===.' };
  assert.equal(exitMatchesFindings(0, []), true);
  assert.equal(exitMatchesFindings(0, [warning]), true);
  assert.equal(exitMatchesFindings(1, [warning, error]), true);
  assert.equal(exitMatchesFindings(1, [UNUSED]), true);
  assert.equal(exitMatchesFindings(1, []), false);
  assert.equal(exitMatchesFindings(1, [warning]), false);
  assert.equal(exitMatchesFindings(null, [warning]), false);
  assert.equal(exitMatchesFindings(0, [error]), false);
});

const MAIN_CONFIG = {
  ignorePatterns: ['dist/'],
  categories: { correctness: 'error' },
  rules: {
    'eslint/eqeqeq': 'error',
    'eslint/no-var': 'error',
    'import/extensions': ['error', 'ignorePackages'],
    'eslint/no-console': 'allow',
  },
  overrides: [
    { files: ['**/*.test.ts'], rules: { 'vitest/no-focused-tests': 'error', 'eslint/no-var': 'off' } },
    { files: ['legacy/**'], rules: { 'eslint/eqeqeq': 'off', 'vitest/no-focused-tests': 'off' } },
  ],
};

function ratchetConfig({ rules = {}, overrides = [], ...root } = {}) {
  return {
    ...structuredClone(MAIN_CONFIG),
    ...root,
    rules: { ...MAIN_CONFIG.rules, ...rules },
    overrides: [...structuredClone(MAIN_CONFIG.overrides), ...overrides],
  };
}

await test('ratchetConfigProblems accepts a ratchet config that adds warns and re-enables rules where the main config turns them off', () => {
  const ratchet = ratchetConfig({
    rules: { 'eslint/prefer-const': 'warn', 'eslint/no-console': 'warn' },
    overrides: [
      { files: ['src/**'], rules: { 'typescript/no-explicit-any': 'warn' } },
      { files: ['legacy/**'], rules: { 'eslint/eqeqeq': 'warn' } },
    ],
  });
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchet, { files: ['legacy/a.ts'] }), []);
});

await test('ratchetConfigProblems reports root settings that differ from the main config', () => {
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ ignorePatterns: [] })), [
    'ignorePatterns differs from .oxlintrc.json',
  ]);
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ env: { browser: true } })), [
    'env differs from .oxlintrc.json',
  ]);
});

await test('ratchetConfigProblems reports a root rule that turns off or changes a rule the main config enforces', () => {
  const changed = (rule) => [`${rule} is enforced by .oxlintrc.json and changed at the root`];
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ rules: { 'eslint/eqeqeq': 'allow' } })), changed('eslint/eqeqeq'));
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ rules: { 'eslint/no-var': 'warn' } })), changed('eslint/no-var'));
  assert.deepEqual(
    ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ rules: { 'import/extensions': 'warn' } })),
    changed('import/extensions'),
  );
});

await test('ratchetConfigProblems reports a root rule that touches a rule the main config enforces only inside an override', () => {
  assert.deepEqual(
    ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ rules: { 'vitest/no-focused-tests': 'warn' } })),
    ['vitest/no-focused-tests is enforced by .oxlintrc.json and changed at the root'],
  );
});

await test('ratchetConfigProblems reports a frozen rule set to error at the root', () => {
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ rules: { 'eslint/prefer-const': 'error' } })), [
    'eslint/prefer-const is set to error at the root',
  ]);
});

await test('ratchetConfigProblems rejects disabling or weakening a main jsPlugin rule hidden from print-config', () => {
  const rawMain = { jsPlugins: ['./scripts/plugin.mjs'], rules: { 'kimi/no-crypto-random-uuid': 'error' } };
  const disabled = ratchetConfig({ overrides: [{ files: ['src/**'], rules: { 'kimi/no-crypto-random-uuid': 'off' } }] });
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, disabled, { rawMain }), [
    'override src/**: kimi/no-crypto-random-uuid is turned off but .oxlintrc.json enforces it',
  ]);
  const weakened = ratchetConfig({ overrides: [{ files: ['src/**'], rules: { 'kimi/no-crypto-random-uuid': 'warn' } }] });
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, weakened, { rawMain, files: ['src/a.ts'] }), [
    'override src/**: kimi/no-crypto-random-uuid is weakened where .oxlintrc.json enforces it',
  ]);
});

await test('rawConfigProblems requires the exact extends, jsPlugins parity and untouched main jsPlugin rules', () => {
  const printed = { ...MAIN_CONFIG, jsPlugins: ['./scripts/plugin.mjs'] };
  const rawMain = {
    jsPlugins: ['./scripts/plugin.mjs'],
    rules: { 'eslint/eqeqeq': 'error', 'eslint/no-var': 'error', 'kimi/no-crypto-random-uuid': 'error' },
  };
  const rawRatchet = {
    extends: ['./.oxlintrc.json'],
    rules: { 'eslint/prefer-const': 'warn' },
    overrides: [{ files: ['legacy/**'], rules: { 'eslint/eqeqeq': 'warn' } }],
  };
  assert.deepEqual(rawConfigProblems(rawMain, rawRatchet, printed), []);
  assert.deepEqual(rawConfigProblems(rawMain, { ...rawRatchet, extends: ['./other.json'] }, printed), [
    'extends in .oxlintrc.ratchet.json must be ["./.oxlintrc.json"]',
  ]);
  assert.deepEqual(rawConfigProblems(rawMain, { rules: rawRatchet.rules, overrides: rawRatchet.overrides }, printed), [
    'extends in .oxlintrc.ratchet.json must be ["./.oxlintrc.json"]',
  ]);
  assert.deepEqual(rawConfigProblems(rawMain, { ...rawRatchet, jsPlugins: [] }, printed), [
    'jsPlugins in .oxlintrc.ratchet.json differs from .oxlintrc.json',
  ]);
  assert.deepEqual(
    rawConfigProblems(
      rawMain,
      { ...rawRatchet, overrides: [{ files: ['src/**'], rules: { 'kimi/no-crypto-random-uuid': 'off' } }] },
      printed,
    ),
    ['override src/**: kimi/no-crypto-random-uuid is changed from .oxlintrc.json'],
  );
  assert.deepEqual(
    rawConfigProblems(rawMain, { ...rawRatchet, rules: { 'kimi/no-crypto-random-uuid': 'warn' } }, printed),
    ['kimi/no-crypto-random-uuid is enforced by .oxlintrc.json and changed at the root'],
  );
});

await test('ratchetConfigProblems reports an override that sets error for a rule the main config does not enforce', () => {
  const ratchet = ratchetConfig({ overrides: [{ files: ['src/**'], rules: { 'eslint/prefer-const': 'error' } }] });
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchet), [
    'override src/**: eslint/prefer-const is set to error but .oxlintrc.json does not enforce it',
  ]);
});

await test('ratchetConfigProblems reports an override that turns off a rule the main config enforces', () => {
  const ratchet = ratchetConfig({ overrides: [{ files: ['src/**'], rules: { 'eslint/no-var': 'allow' } }] });
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchet), [
    'override src/**: eslint/no-var is turned off but .oxlintrc.json enforces it',
  ]);
});

await test('ratchetConfigProblems rejects weakening an enforced rule where the main config still enforces it', () => {
  const weakened = ratchetConfig({ overrides: [{ files: ['src/**'], rules: { 'eslint/eqeqeq': 'warn' } }] });
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, weakened, { files: ['src/a.ts'] }), [
    'override src/**: eslint/eqeqeq is weakened where .oxlintrc.json enforces it',
  ]);
  const relaxed = ratchetConfig({ overrides: [{ files: ['legacy/**'], rules: { 'eslint/eqeqeq': 'warn' } }] });
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, relaxed, { files: ['legacy/a.ts'] }), []);
});

await test('ratchetConfigProblems reports an added override that sets anything besides files, excludeFiles, plugins and rules', () => {
  const override = { files: ['src/**'], env: { browser: true }, globals: { Object: 'writable' }, plugins: ['react'], rules: {} };
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ overrides: [override] })), [
    'override src/**: sets env',
    'override src/**: sets globals',
  ]);
  const printedAsNull = { files: ['src/**'], env: null, globals: null, plugins: null, rules: { 'eslint/prefer-const': 'warn' } };
  assert.deepEqual(ratchetConfigProblems(MAIN_CONFIG, ratchetConfig({ overrides: [printedAsNull] })), []);
});

await test('ratchetConfigProblems ignores a differing $schema, which does not change what is linted', () => {
  assert.deepEqual(
    ratchetConfigProblems({ ...MAIN_CONFIG, $schema: './a.json' }, ratchetConfig({ $schema: './b.json' })),
    [],
  );
});

await test('createMainResolver applies root rules and overrides in order, including plugin categories', () => {
  const resolver = createMainResolver(
    {
      categories: { correctness: 'error', pedantic: 'warn' },
      rules: { 'eslint/eqeqeq': 'error', 'eslint/no-console': 'off' },
      overrides: [
        { files: ['**/*.test.ts'], plugins: ['jest'], rules: { 'jest/no-focused-tests': 'off' } },
        { files: ['legacy/**'], rules: { 'eslint/eqeqeq': 'off' } },
      ],
    },
    [
      { scope: 'jest', value: 'expect-expect', category: 'correctness' },
      { scope: 'jest', value: 'prefer-to-be', category: 'pedantic' },
      { scope: 'jest', value: 'no-focused-tests', category: 'correctness' },
    ],
  );
  assert.equal(resolver.levelAt('src/a.ts', 'eslint/eqeqeq'), 'error');
  assert.equal(resolver.isEnforced('src/a.ts', 'eslint/eqeqeq'), true);
  assert.equal(resolver.levelAt('src/a.ts', 'eslint/no-console'), 'off');
  assert.equal(resolver.levelAt('legacy/a.ts', 'eslint/eqeqeq'), 'off');
  assert.equal(resolver.levelAt('src/a.test.ts', 'jest/expect-expect'), 'error');
  assert.equal(resolver.levelAt('src/a.test.ts', 'jest/prefer-to-be'), 'warn');
  assert.equal(resolver.levelAt('src/a.test.ts', 'jest/no-focused-tests'), 'off');
});

await test('isUnreadConfig picks out every oxlint config other than the root one', () => {
  const files = ['.oxlintrc.json', '.oxlintrc.ratchet.json', 'docs/oxlintrc.json', 'packages/core/.oxlintrc.json', 'oxlint.config.ts', 'apps/vscode/oxlint.config.mjs'];
  assert.deepEqual(files.filter(isUnreadConfig), ['packages/core/.oxlintrc.json', 'oxlint.config.ts', 'apps/vscode/oxlint.config.mjs']);
});

await test('trackedFiles lists tracked and untracked files, skips ignored ones, and narrows to the given paths', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'tracked-files-'));
  t.after(() => {
    rmSync(root, { recursive: true, force: true });
  });
  execFileSync('git', ['init', '-q'], { cwd: root });
  mkdirSync(join(root, 'kept'));
  writeFileSync(join(root, '.gitignore'), 'ignored.ts\n');
  writeFileSync(join(root, 'top.ts'), '');
  writeFileSync(join(root, 'ignored.ts'), '');
  writeFileSync(join(root, 'kept/inner.ts'), '');
  writeFileSync(join(root, 'kept/notes.md'), '');
  execFileSync('git', ['add', 'top.ts'], { cwd: root });
  const sources = (file) => file.endsWith('.ts');
  assert.deepEqual(trackedFiles(root, sources).toSorted(), ['kept/inner.ts', 'top.ts']);
  assert.deepEqual(trackedFiles(root, sources, ['kept/']), ['kept/inner.ts']);
});

function cleanupFixture(root, previousTsgolint) {
  rmSync(root, { recursive: true, force: true });
  if (previousTsgolint === undefined) {
    delete process.env.OXLINT_TSGOLINT_PATH;
  } else {
    process.env.OXLINT_TSGOLINT_PATH = previousTsgolint;
  }
}

function capture(run) {
  const stdout = [];
  const stderr = [];
  const originalOut = process.stdout.write;
  const originalErr = process.stderr.write;
  process.stdout.write = (chunk) => {
    stdout.push(String(chunk));
    return true;
  };
  process.stderr.write = (chunk) => {
    stderr.push(String(chunk));
    return true;
  };
  let code;
  try {
    code = run();
  } finally {
    process.stdout.write = originalOut;
    process.stderr.write = originalErr;
  }
  return { code, text: `${stdout.join('')}${stderr.join('')}` };
}

function writeFixtureFile(root, file, content) {
  mkdirSync(join(root, file, '..'), { recursive: true });
  writeFileSync(join(root, file), content);
}

function fixtureRunner(root) {
  return (args = []) => capture(() => main(args, root));
}

function createFixture({ git = true } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'ratchet-main-'));
  const previousTsgolint = process.env.OXLINT_TSGOLINT_PATH;
  process.env.OXLINT_TSGOLINT_PATH = TSGOLINT;
  const run = fixtureRunner(root);
  if (git) execFileSync('git', ['init', '-q'], { cwd: root });
  const mainConfig = {
    categories: { correctness: 'off' },
    ignorePatterns: [],
    rules: { 'eslint/eqeqeq': 'error' },
    overrides: [{ files: ['legacy/**'], rules: { 'eslint/eqeqeq': 'off' } }],
  };
  const ratchet = {
    extends: ['./.oxlintrc.json'],
    ignorePatterns: [],
    rules: { 'eslint/no-var': 'warn' },
    overrides: [{ files: ['legacy/**'], rules: { 'eslint/eqeqeq': 'warn' } }],
  };
  const baseline = `${JSON.stringify({ 'eslint/eqeqeq': { 'legacy/a.js': 1 }, 'eslint/no-var': { 'legacy/a.js': 1 } }, null, 2)}\n`;
  writeFixtureFile(root, '.oxlintrc.json', JSON.stringify(mainConfig));
  writeFixtureFile(root, '.oxlintrc.ratchet.json', JSON.stringify(ratchet));
  writeFixtureFile(root, 'scripts/checks/baselines/oxlint-ratchet.json', baseline);
  writeFixtureFile(root, 'legacy/a.js', 'var a = 1;\nexport const b = a == 2;\n');
  writeFixtureFile(root, 'src/a.js', 'export const c = 1;\n');
  return { root, previousTsgolint, run, baseline, ratchet };
}

await test('main passes a repository that matches its baseline and fails on enforced findings, new frozen findings and configs that weaken the gate', (t) => {
  const fixture = createFixture();
  t.after(() => {
    cleanupFixture(fixture.root, fixture.previousTsgolint);
  });
  const clean = fixture.run();
  assert.equal(clean.code, 0, clean.text);
  assert.match(clean.text, /✓ oxlint: \d+ files have no findings from the rules \.oxlintrc\.json enforces/);
  assert.match(clean.text, /✓ ratchet: 2 rules frozen at 2 findings in 1 files/);

  writeFixtureFile(fixture.root, 'src/b.js', 'export const d = Math.random() == 2;\n');
  const enforced = fixture.run();
  assert.equal(enforced.code, 1);
  assert.match(enforced.text, /✗ oxlint: 1 finding\(s\) that must be fixed\n {4}src\/b\.js:1:\d+ .*\[eslint\(eqeqeq\)\]/);
  assert.equal(fixture.run(['--update', '--allow-increase']).code, 1);
  assert.equal(readFileSync(join(fixture.root, 'scripts/checks/baselines/oxlint-ratchet.json'), 'utf8'), fixture.baseline);

  writeFixtureFile(fixture.root, 'src/b.js', 'var e = 1;\nexport const f = e;\n');
  const frozen = fixture.run();
  assert.equal(frozen.code, 1);
  assert.match(frozen.text, /eslint\/no-var in src\/b\.js: 0 → 1/);
  assert.equal(fixture.run(['--update']).code, 1);
  rmSync(join(fixture.root, 'src/b.js'));

  writeFixtureFile(fixture.root, 'pkg/.oxlintrc.json', '{}');
  const nested = fixture.run();
  assert.equal(nested.code, 1);
  assert.match(nested.text, /pkg\/\.oxlintrc\.json is an oxlint config that this run does not read/);
  rmSync(join(fixture.root, 'pkg'), { recursive: true, force: true });

  writeFixtureFile(
    fixture.root,
    '.oxlintrc.ratchet.json',
    JSON.stringify({ ...fixture.ratchet, rules: { ...fixture.ratchet.rules, 'eslint/eqeqeq': 'off' } }),
  );
  const weakened = fixture.run();
  assert.equal(weakened.code, 1);
  assert.match(weakened.text, /eslint\/eqeqeq is enforced by \.oxlintrc\.json and changed at the root/);

  writeFixtureFile(
    fixture.root,
    '.oxlintrc.ratchet.json',
    JSON.stringify({ ...fixture.ratchet, categories: { correctness: 'off' } }),
  );
  const rootKey = fixture.run();
  assert.equal(rootKey.code, 1);
  assert.match(rootKey.text, /categories is set in \.oxlintrc\.ratchet\.json/);
});

await test('main reports a formatted error when git ls-files fails', (t) => {
  const fixture = createFixture({ git: false });
  t.after(() => {
    cleanupFixture(fixture.root, fixture.previousTsgolint);
  });
  const result = fixture.run();
  assert.equal(result.code, 1);
  assert.match(result.text, /✗ ratchet: could not list repository files with git ls-files\./);
});

await test('compareCounts reports nothing when every file holds its count', () => {
  const counts = { 'eslint/no-empty': { 'a.ts': 2 } };
  assert.deepEqual(compareCounts(counts, structuredClone(counts)), []);
});

const describeChange = (change) => `${change.kind} ${change.rule} ${change.file} ${change.from}→${change.to}`;

await test('compareCounts reports a file that gains findings, including a file the baseline does not list', () => {
  const changes = compareCounts(
    { 'eslint/no-empty': { 'a.ts': 2 } },
    { 'eslint/no-empty': { 'a.ts': 3, 'b.ts': 1 } },
  );
  assert.deepEqual(changes.map(describeChange), [
    'added eslint/no-empty a.ts 2→3',
    'added eslint/no-empty b.ts 0→1',
  ]);
});

await test('compareCounts reports fixed findings and rules that left the ratchet so the baseline shrinks', () => {
  const changes = compareCounts(
    { 'eslint/no-empty': { 'a.ts': 2 }, 'unicorn/no-array-sort': { 'c.ts': 1 } },
    { 'eslint/no-empty': { 'a.ts': 1 } },
  );
  assert.deepEqual(changes.map(describeChange), [
    'removed eslint/no-empty a.ts 2→1',
    'removed unicorn/no-array-sort c.ts 1→0',
  ]);
});

await test('compareCounts lists new findings before stale ones', () => {
  const changes = compareCounts(
    { 'eslint/no-empty': { 'b.ts': 1 } },
    { 'eslint/no-empty': { 'a.ts': 1 } },
  );
  assert.deepEqual(changes.map((change) => change.kind), ['added', 'removed']);
});
