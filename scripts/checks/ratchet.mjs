#!/usr/bin/env bun

import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, matchesGlob, resolve } from 'node:path';

const ROOT = resolve(import.meta.dirname, '../..');
const RATCHET_FILE = 'scripts/checks/ratchet.mjs';
const MAIN_CONFIG = '.oxlintrc.json';
const RATCHET_CONFIG = '.oxlintrc.ratchet.json';
const BASELINE_FILE = 'scripts/checks/baselines/oxlint-ratchet.json';
const UNUSED_DIRECTIVE = /^Unused (?:eslint|oxlint)-disable directive/;
const OXLINT = join(ROOT, 'node_modules/oxlint/bin/oxlint');
const DIAGNOSTIC_SCOPES = new Map([
  ['react-hooks', 'react'],
  ['typescript-eslint', 'typescript'],
  ['eslint-plugin-import', 'import'],
  ['eslint-plugin-unicorn', 'unicorn'],
  ['eslint-plugin-promise', 'promise'],
  ['eslint-plugin-jest', 'jest'],
  ['eslint-plugin-vitest', 'vitest'],
  ['eslint-plugin-react', 'react'],
  ['eslint-plugin-react-hooks', 'react'],
  ['eslint-plugin-node', 'node'],
  ['eslint-plugin-jsx-a11y', 'jsx-a11y'],
]);
const LEVELS = { 0: 'off', allow: 'off', off: 'off', 1: 'warn', warn: 'warn', 2: 'error', deny: 'error', error: 'error' };
const UNCOMPARED_ROOT_KEYS = new Set(['$schema', 'extends', 'rules', 'overrides', 'options', 'categories', 'plugins', 'jsPlugins', 'ignorePatterns']);
const OVERRIDE_KEYS = new Set(['files', 'excludeFiles', 'plugins', 'rules']);
const RAW_RATCHET_ROOT_KEYS = new Set(['$schema', 'extends', 'options', 'rules', 'overrides', 'ignorePatterns']);
const OXLINT_CONFIG = /(?:^|\/)(?:\.oxlintrc\.json|oxlint\.config\.[cm]?[jt]s)$/;

export function levelOf(setting) {
  return LEVELS[Array.isArray(setting) ? setting[0] : setting] ?? 'off';
}

export function describeFiles(files) {
  return files.length <= 2 ? files.join(', ') : `${files[0]} (+${files.length - 1} more)`;
}

export function normalizeRuleName(rule) {
  return rule.includes('/') ? rule : `eslint/${rule}`;
}

function sameJson(a, b) {
  return JSON.stringify(a) === JSON.stringify(b);
}

function stripJsonComments(text) {
  let output = '';
  let index = 0;
  let inString = false;
  let escaped = false;
  while (index < text.length) {
    const char = text[index];
    if (inString) {
      output += char;
      if (escaped) escaped = false;
      else if (char === '\\') escaped = true;
      else if (char === '"') inString = false;
      index += 1;
    } else if (char === '"') {
      inString = true;
      output += char;
      index += 1;
    } else if (char === '/' && text[index + 1] === '/') {
      while (index < text.length && text[index] !== '\n') index += 1;
    } else if (char === '/' && text[index + 1] === '*') {
      index += 2;
      while (index < text.length && !(text[index] === '*' && text[index + 1] === '/')) index += 1;
      index += 2;
    } else {
      output += char;
      index += 1;
    }
  }
  return output;
}

function parseJsonc(text) {
  return JSON.parse(stripJsonComments(text));
}

export function ruleOf(code) {
  const match = /^([\w-]+)\((.+)\)$/.exec(code ?? '');
  return match === null ? undefined : `${DIAGNOSTIC_SCOPES.get(match[1]) ?? match[1]}/${match[2]}`;
}

export function ratchetRules(config, catalog = [], inherited = undefined) {
  const rules = new Set();
  // oxlint's printed config names an `eslint` rule without its plugin prefix
  // (`require-await`), while a diagnostic code maps to `eslint/require-await`.
  const nameOf = (rule) => normalizeRuleName(rule);
  for (const source of [config, inherited]) {
    if (source === undefined || source === null) continue;
    for (const entries of [source.rules, ...(source.overrides ?? []).map((override) => override.rules)]) {
      for (const [rule, setting] of Object.entries(entries ?? {})) {
        if (levelOf(setting) !== 'off') rules.add(nameOf(rule));
      }
    }
    // An override that enables a plugin turns that plugin's other rules on in
    // its scope even with every category off, so those rules have to be
    // countable; otherwise the ratchet would drop their findings as unmatched.
    for (const override of source.overrides ?? []) {
      for (const plugin of override.plugins ?? []) {
        const scope = plugin.replaceAll('_', '-');
        for (const rule of catalog) {
          if (rule.scope.replaceAll('_', '-') === scope) rules.add(`${scope}/${rule.value}`);
        }
      }
    }
  }
  return rules;
}

export const enabledRules = ratchetRules;

export function createMainResolver(mainConfig, catalog = [], rawMain) {
  const rootRules = new Map();
  for (const [rule, setting] of Object.entries(mainConfig.rules ?? {})) {
    rootRules.set(normalizeRuleName(rule), levelOf(setting));
  }
  for (const [rule, setting] of Object.entries(rawMain?.rules ?? {})) {
    const name = normalizeRuleName(rule);
    if (!rootRules.has(name)) rootRules.set(name, levelOf(setting));
  }
  const categories = mainConfig.categories ?? {};
  const overrides = (mainConfig.overrides ?? []).map((override) => {
    const rules = {};
    for (const plugin of override.plugins ?? []) {
      const scope = plugin.replaceAll('_', '-');
      for (const rule of catalog) {
        if (rule.scope.replaceAll('_', '-') !== scope) continue;
        const level = levelOf(categories[rule.category]);
        if (level !== 'off') rules[`${scope}/${rule.value}`] = level;
      }
    }
    for (const [rule, setting] of Object.entries(override.rules ?? {})) {
      rules[normalizeRuleName(rule)] = levelOf(setting);
    }
    return {
      files: override.files ?? [],
      excludeFiles: override.excludeFiles ?? [],
      rules,
    };
  });
  const matchingCache = new Map();
  const matchingOverrides = (file) => {
    const cached = matchingCache.get(file);
    if (cached !== undefined) return cached;
    const matched = overrides.filter(
      (override) =>
        override.files.length > 0 &&
        override.files.some((pattern) => matchesGlob(file, pattern)) &&
        !override.excludeFiles.some((pattern) => matchesGlob(file, pattern)),
    );
    matchingCache.set(file, matched);
    return matched;
  };
  const levelAt = (file, rule) => {
    let level = rootRules.get(rule) ?? 'off';
    for (const override of matchingOverrides(file)) {
      if (rule in override.rules) level = override.rules[rule];
    }
    return level;
  };
  const enforcedRules = new Set();
  for (const [rule, level] of rootRules) {
    if (level !== 'off') enforcedRules.add(rule);
  }
  for (const override of overrides) {
    for (const [rule, level] of Object.entries(override.rules)) {
      if (level !== 'off') enforcedRules.add(rule);
    }
  }
  return {
    enforcedRules,
    levelAt,
    isEnforced: (file, rule) => levelAt(file, rule) !== 'off',
  };
}

function matchesOverride(override, file) {
  const files = override.files ?? [];
  if (files.length === 0 || !files.some((pattern) => matchesGlob(file, pattern))) return false;
  return !(override.excludeFiles ?? []).some((pattern) => matchesGlob(file, pattern));
}

export function rawConfigProblems(rawMain, rawRatchet, mainConfig) {
  const problems = [];
  const expectedExtends = `./${MAIN_CONFIG}`;
  const extendsList = rawRatchet.extends;
  if (!Array.isArray(extendsList) || extendsList.length !== 1 || extendsList[0] !== expectedExtends) {
    problems.push(`extends in ${RATCHET_CONFIG} must be ["${expectedExtends}"]`);
  }
  const mainJsPlugins = rawMain.jsPlugins ?? mainConfig.jsPlugins ?? [];
  if (mainConfig.jsPlugins !== undefined && !sameJson(mainConfig.jsPlugins, mainJsPlugins)) {
    problems.push(`jsPlugins in ${MAIN_CONFIG} differs from its raw config`);
  }
  if (rawRatchet.jsPlugins !== undefined && !sameJson(rawRatchet.jsPlugins, mainJsPlugins)) {
    problems.push(`jsPlugins in ${RATCHET_CONFIG} differs from ${MAIN_CONFIG}`);
  }
  const printedMainRules = new Set(Object.keys(mainConfig.rules ?? {}).map((rule) => normalizeRuleName(rule)));
  const jsPluginRules = new Map();
  for (const [rule, setting] of Object.entries(rawMain.rules ?? {})) {
    const name = normalizeRuleName(rule);
    if (!printedMainRules.has(name) && levelOf(setting) !== 'off') jsPluginRules.set(name, setting);
  }
  if (jsPluginRules.size === 0) return problems;
  const optionsOf = (setting) => (Array.isArray(setting) ? setting.slice(1) : []);
  const ratchetEntries = [
    ...Object.entries(rawRatchet.rules ?? {}).map(([rule, setting]) => ({
      where: 'the root',
      rule: normalizeRuleName(rule),
      setting,
    })),
    ...(rawRatchet.overrides ?? []).flatMap((override) =>
      Object.entries(override.rules ?? {}).map(([rule, setting]) => ({
        where: `override ${describeFiles(override.files ?? [])}`,
        rule: normalizeRuleName(rule),
        setting,
      })),
    ),
  ];
  for (const [rule, mainSetting] of jsPluginRules) {
    for (const entry of ratchetEntries) {
      if (entry.rule !== rule) continue;
      if (levelOf(entry.setting) === levelOf(mainSetting) && sameJson(optionsOf(entry.setting), optionsOf(mainSetting))) continue;
      if (entry.where === 'the root') problems.push(`${rule} is enforced by ${MAIN_CONFIG} and changed at the root`);
      else problems.push(`${entry.where}: ${rule} is changed from ${MAIN_CONFIG}`);
    }
  }
  return problems;
}

export function ratchetConfigProblems(main, ratchet, context = {}) {
  const problems = [];
  const files = context.files ?? [];
  const resolver = context.resolver ?? createMainResolver(main, context.catalog ?? [], context.rawMain);
  const mainIgnores = JSON.stringify((main.ignorePatterns ?? []).toSorted());
  const ratchetIgnores = JSON.stringify((ratchet.ignorePatterns ?? []).toSorted());
  if (mainIgnores !== ratchetIgnores) problems.push(`ignorePatterns differs from ${MAIN_CONFIG}`);
  if (ratchet.jsPlugins !== undefined && !sameJson(ratchet.jsPlugins, main.jsPlugins)) {
    problems.push(`jsPlugins differs from ${MAIN_CONFIG}`);
  }
  for (const key of new Set([...Object.keys(main), ...Object.keys(ratchet)])) {
    if (!UNCOMPARED_ROOT_KEYS.has(key) && !sameJson(main[key], ratchet[key])) {
      problems.push(`${key} differs from ${MAIN_CONFIG}`);
    }
  }
  const rulesOf = (config) => {
    const map = new Map();
    for (const [rule, setting] of Object.entries(config.rules ?? {})) {
      map.set(normalizeRuleName(rule), setting);
    }
    return map;
  };
  const mainRoot = rulesOf(main);
  const ratchetRoot = rulesOf(ratchet);
  for (const rule of new Set([...mainRoot.keys(), ...ratchetRoot.keys()])) {
    if (resolver.enforcedRules.has(rule)) {
      if (!sameJson(mainRoot.get(rule), ratchetRoot.get(rule))) {
        problems.push(`${rule} is enforced by ${MAIN_CONFIG} and changed at the root`);
      }
    } else if (levelOf(ratchetRoot.get(rule)) === 'error') {
      problems.push(`${rule} is set to error at the root`);
    }
  }
  for (const override of ratchet.overrides ?? []) {
    if ((main.overrides ?? []).some((base) => sameJson(base, override))) continue;
    const where = `override ${describeFiles(override.files ?? [])}`;
    for (const key of Object.keys(override)) {
      if (!OVERRIDE_KEYS.has(key) && override[key] !== null) problems.push(`${where}: sets ${key}`);
    }
    const matched = files.filter((file) => matchesOverride(override, file));
    for (const [rule, setting] of Object.entries(override.rules ?? {})) {
      const name = normalizeRuleName(rule);
      const level = levelOf(setting);
      if (level === 'off') {
        if (resolver.enforcedRules.has(name)) {
          problems.push(`${where}: ${name} is turned off but ${MAIN_CONFIG} enforces it`);
        }
        continue;
      }
      if (level === 'error' && !resolver.enforcedRules.has(name)) {
        problems.push(`${where}: ${name} is set to error but ${MAIN_CONFIG} does not enforce it`);
        continue;
      }
      if (level === 'warn' && resolver.enforcedRules.has(name) && matched.some((file) => resolver.isEnforced(file, name))) {
        problems.push(`${where}: ${name} is weakened where ${MAIN_CONFIG} enforces it`);
      }
    }
  }
  return problems;
}

export function isUnreadConfig(file) {
  return OXLINT_CONFIG.test(file) && file !== MAIN_CONFIG;
}

export function countFindings(diagnostics, rules, isEnforced = (diagnostic) => diagnostic.severity !== 'warning') {
  const counts = {};
  const unused = [];
  const enforced = [];
  const unmatched = [];
  for (const diagnostic of diagnostics) {
    if (UNUSED_DIRECTIVE.test(diagnostic.message)) {
      unused.push(diagnostic);
      continue;
    }
    if (isEnforced(diagnostic)) {
      enforced.push(diagnostic);
      continue;
    }
    const rule = ruleOf(diagnostic.code);
    if (rule === undefined || !rules.has(rule)) {
      unmatched.push(diagnostic);
      continue;
    }
    counts[rule] ??= {};
    counts[rule][diagnostic.filename] = (counts[rule][diagnostic.filename] ?? 0) + 1;
  }
  return { counts, unused, enforced, unmatched };
}

export function compareCounts(baseline, current) {
  const changes = [];
  for (const rule of new Set([...Object.keys(baseline), ...Object.keys(current)])) {
    const before = baseline[rule] ?? {};
    const after = current[rule] ?? {};
    for (const file of new Set([...Object.keys(before), ...Object.keys(after)])) {
      const from = before[file] ?? 0;
      const to = after[file] ?? 0;
      if (to > from) changes.push({ kind: 'added', rule, file, from, to });
      if (to < from) changes.push({ kind: 'removed', rule, file, from, to });
    }
  }
  return changes.toSorted((a, b) => {
    for (const key of ['kind', 'rule', 'file']) {
      const order = a[key].localeCompare(b[key]);
      if (order !== 0) return order;
    }
    return 0;
  });
}

function sortCounts(counts) {
  return Object.fromEntries(
    Object.keys(counts)
      .toSorted()
      .map((rule) => [
        rule,
        Object.fromEntries(
          Object.keys(counts[rule])
            .toSorted()
            .map((file) => [file, counts[rule][file]]),
        ),
      ]),
  );
}

function totals(counts) {
  const files = new Set();
  let findings = 0;
  for (const perFile of Object.values(counts)) {
    for (const [file, count] of Object.entries(perFile)) {
      files.add(file);
      findings += count;
    }
  }
  return { findings, files: files.size };
}

function runOxlint(root, args) {
  const result = spawnSync(process.execPath, [OXLINT, ...args], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  });
  try {
    return { status: result.status, output: JSON.parse(result.stdout) };
  } catch {
    const output = result.stderr === '' ? result.stdout : result.stderr;
    throw new Error(`oxlint ${args.join(' ')} exited with ${result.status}: ${output.slice(0, 2000)}`);
  }
}

export function exitMatchesFindings(status, diagnostics) {
  if (!Array.isArray(diagnostics)) return false;
  return (status !== 0) === diagnostics.some((diagnostic) => diagnostic.severity !== 'warning');
}

function describeLocation(diagnostic) {
  const span = diagnostic.labels?.[0]?.span;
  const help = diagnostic.help === undefined ? '' : ` ${diagnostic.help}`;
  return `    ${diagnostic.filename}:${span?.line}:${span?.column}  ${diagnostic.message}${help}`;
}

function byLocation(a, b) {
  const byFile = a.filename.localeCompare(b.filename);
  if (byFile !== 0) return byFile;
  return (a.labels?.[0]?.span?.offset ?? 0) - (b.labels?.[0]?.span?.offset ?? 0);
}

function formatConfigProblems(problems) {
  return [
    `✗ ratchet: linting with ${RATCHET_CONFIG} would not enforce what ${MAIN_CONFIG} does`,
    ...problems.map((problem) => `  - ${problem}`),
    `  Why: \`bun run lint\` runs oxlint once, with ${RATCHET_CONFIG}. That run stands in for ${MAIN_CONFIG} only while the ratchet config adds frozen rules as warnings on top of it and changes nothing else; a rule it turned off, weakened or ignored would stop being checked without a word.`,
    `  What to do: keep root settings other than rules, overrides and options identical to ${MAIN_CONFIG} (extends does not carry ignorePatterns over, so copy that list). Give a frozen rule the level warn; a rule that must have no findings belongs in ${MAIN_CONFIG}. An override here may set only files, excludeFiles, plugins and rules, and must not weaken a rule ${MAIN_CONFIG} enforces for the same files. Move the rules of any other oxlint config file into an override in ${MAIN_CONFIG}: this run reads no nested config.`,
  ];
}

function formatEnforced(enforced) {
  if (enforced.length === 0) return [];
  return [
    `✗ oxlint: ${enforced.length} finding(s) that must be fixed`,
    ...enforced.toSorted(byLocation).map((diagnostic) => `${describeLocation(diagnostic)}  [${diagnostic.code ?? 'no rule code'}]`),
    `  Why: these come from rules that ${MAIN_CONFIG} enforces with no findings allowed, or from code oxlint could not parse.`,
    '  What to do: fix them in the code. `bunx oxlint --type-aware <file>` prints the same findings with their source lines.',
  ];
}

function formatUnmatched(unmatched) {
  if (unmatched.length === 0) return [];
  const shown = unmatched.slice(0, 20);
  return [
    `✗ ratchet: ${unmatched.length} finding(s) match no rule in ${RATCHET_CONFIG}`,
    ...shown.flatMap((diagnostic) => [`  ${diagnostic.code ?? 'no rule code'}`, describeLocation(diagnostic)]),
    ...(unmatched.length > shown.length ? [`  … and ${unmatched.length - shown.length} more`] : []),
    '  Why: the ratchet counts a finding only under a rule it can find in its config, so it would drop these without a word.',
    `  What to do: if oxlint reports a frozen rule under another plugin name (it reports the react hooks rules as react-hooks), map that name in DIAGNOSTIC_SCOPES in ${RATCHET_FILE}. Otherwise fix the findings or add the rule to ${RATCHET_CONFIG} as warn.`,
  ];
}

function formatReport(changes, unused, diagnostics) {
  const lines = [];
  const added = changes.filter((change) => change.kind === 'added');
  const removed = changes.filter((change) => change.kind === 'removed');
  if (unused.length > 0) {
    lines.push(
      `✗ ratchet: ${unused.length} disable directive(s) suppress nothing`,
      ...unused.map(describeLocation),
      '  Why: a suppression that matches no finding hides nothing today and silently hides the next real finding on that line.',
      '  What to do: delete the directive, or the rule names in it that report nothing.',
    );
  }
  if (added.length > 0) {
    lines.push(`✗ ratchet: new findings for rules frozen in ${BASELINE_FILE}`);
    for (const change of added) {
      lines.push(`  ${change.rule} in ${change.file}: ${change.from} → ${change.to}`);
      lines.push(
        ...diagnostics
          .filter((diagnostic) => diagnostic.filename === change.file && ruleOf(diagnostic.code) === change.rule)
          .map(describeLocation),
      );
    }
    lines.push(
      '  Why: these rules already have findings in existing code, so they are frozen at today\'s count per file. New code must not add to them.',
      `  What to do: fix the new occurrence. Do not raise the baseline to pass. If you moved existing code from another file, run \`node ${RATCHET_FILE} --update --allow-increase\` and say so in the PR.`,
    );
  }
  if (removed.length > 0) {
    lines.push(
      `✗ ratchet: ${BASELINE_FILE} allows more findings than the code has`,
      ...removed.map((change) => `  ${change.rule} in ${change.file}: ${change.from} → ${change.to}`),
      '  Why: the baseline only moves down. Lowering it now keeps fixed findings from coming back unnoticed.',
      `  What to do: run \`node ${RATCHET_FILE} --update\` and commit the baseline.`,
    );
  }
  return lines;
}

export function ratchetBaseline(path, counts, args) {
  const changes = compareCounts(existsSync(path) ? JSON.parse(readFileSync(path, 'utf8')) : {}, counts);
  if (!args.includes('--update')) return { status: 'compared', changes };
  const added = changes.filter((change) => change.kind === 'added');
  if (added.length > 0 && !args.includes('--allow-increase')) return { status: 'refused', changes: added };
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, JSON.stringify(sortCounts(counts), null, 2) + String.fromCodePoint(10));
  return { status: 'written', changes };
}

export function reportChanges(changes, describe) {
  const added = changes.filter((change) => change.kind === 'added');
  const removed = changes.filter((change) => change.kind === 'removed');
  return [...(added.length > 0 ? describe.added(added) : []), ...(removed.length > 0 ? describe.removed(removed) : [])];
}

export function runCountCheck({ name, root, checkFile, baselineFile, args, measure, formatReport, summary }) {
  const known = new Set(['--update', '--allow-increase']);
  if (args.some((arg) => !known.has(arg)) || (args.includes('--allow-increase') && !args.includes('--update'))) {
    process.stderr.write('✗ ' + name + ': unsupported arguments ' + args.join(' ') + '. Run `bun run lint`; `node ' + checkFile + ' --update` lowers ' + baselineFile + '.' + String.fromCodePoint(10));
    return 2;
  }
  const counts = measure();
  const outcome = ratchetBaseline(join(root, baselineFile), counts, args);
  if (outcome.status === 'written') {
    process.stdout.write('✓ ' + name + ': wrote ' + baselineFile + String.fromCodePoint(10));
    return 0;
  }
  const report = formatReport(outcome.changes);
  if (report.length > 0) {
    process.stderr.write(report.join(String.fromCodePoint(10)) + String.fromCodePoint(10));
    return 1;
  }
  process.stdout.write('✓ ' + name + ': ' + summary(counts) + String.fromCodePoint(10));
  return 0;
}

export function trackedFiles(root, keep, pathspecs = []) {
  const output = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z', '--', ...pathspecs], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  return output.split('\0').filter((file) => file !== '' && keep(file) && existsSync(join(root, file)));
}

export function main(args, root = ROOT) {
  const known = new Set(['--update', '--allow-increase']);
  const unknown = args.filter((arg) => !known.has(arg));
  if (unknown.length > 0 || (args.includes('--allow-increase') && !args.includes('--update'))) {
    process.stderr.write(
      `✗ ratchet: unsupported arguments ${args.join(' ')}. Run \`bun run lint\`; \`node ${RATCHET_FILE} --update\` lowers ${BASELINE_FILE}.\n`,
    );
    return 2;
  }
  let mainConfig;
  let ratchetConfig;
  let catalog;
  try {
    mainConfig = runOxlint(root, ['-c', MAIN_CONFIG, '--type-aware', '--print-config']).output;
    ratchetConfig = runOxlint(root, ['-c', RATCHET_CONFIG, '--type-aware', '--print-config']).output;
    catalog = runOxlint(root, ['--rules', '--format', 'json']).output;
  } catch (error) {
    process.stderr.write(`✗ ratchet: could not read the oxlint configs. ${error.message}\n`);
    return 1;
  }
  let rawMain;
  let rawRatchet;
  try {
    rawMain = parseJsonc(readFileSync(join(root, MAIN_CONFIG), 'utf8'));
    rawRatchet = parseJsonc(readFileSync(join(root, RATCHET_CONFIG), 'utf8'));
  } catch (error) {
    process.stderr.write(`✗ ratchet: could not read the oxlint configs. ${error.message}\n`);
    return 1;
  }
  const resolver = createMainResolver(mainConfig, catalog, rawMain);
  let tracked;
  let unreadConfigs;
  try {
    tracked = trackedFiles(root, () => true);
    unreadConfigs = trackedFiles(root, isUnreadConfig);
  } catch (error) {
    process.stderr.write(`✗ ratchet: could not list repository files with git ls-files. ${error.message}\n`);
    return 1;
  }
  const problems = [
    ...ratchetConfigProblems(mainConfig, ratchetConfig, { files: tracked, resolver }),
    ...rawConfigProblems(rawMain, rawRatchet, mainConfig),
    ...Object.keys(rawRatchet)
      .filter((key) => !RAW_RATCHET_ROOT_KEYS.has(key))
      .map((key) => `${key} is set in ${RATCHET_CONFIG}; it inherits root settings from ${MAIN_CONFIG}`),
    ...unreadConfigs.map((file) => `${file} is an oxlint config that this run does not read`),
  ];
  if (problems.length > 0) {
    process.stderr.write(`${formatConfigProblems(problems).join('\n')}\n`);
    return 1;
  }
  let run;
  try {
    run = runOxlint(root, ['-c', RATCHET_CONFIG, '--type-aware', '--format', 'json']);
  } catch (error) {
    process.stderr.write(`✗ ratchet: could not run oxlint. ${error.message}\n`);
    return 1;
  }
  const { diagnostics } = run.output;
  if (!exitMatchesFindings(run.status, diagnostics)) {
    process.stderr.write(
      [
        `✗ oxlint: exited with status ${run.status}, which does not match the findings it reported`,
        '  Why: oxlint exits with 0 exactly when it reports no error. A different status means the run broke off or left findings out, so its result cannot be trusted.',
        `  What to do: run \`bunx oxlint -c ${RATCHET_CONFIG} --type-aware\` and fix what it prints. If the installed dependencies are older than the lockfile, run \`bun install\` first.`,
      ].join('\n') + '\n',
    );
    return 1;
  }
  const rules = ratchetRules(ratchetConfig, catalog, mainConfig);
  const { counts, unused, enforced, unmatched } = countFindings(diagnostics, rules, (diagnostic) => {
    const rule = ruleOf(diagnostic.code);
    if (rule === undefined) return diagnostic.severity !== 'warning';
    return resolver.isEnforced(diagnostic.filename, rule);
  });
  if (enforced.length > 0 || unmatched.length > 0) {
    process.stderr.write(`${[...formatEnforced(enforced), ...formatUnmatched(unmatched)].join('\n')}\n`);
    return 1;
  }
  const baselinePath = join(root, BASELINE_FILE);
  const baseline = existsSync(baselinePath) ? JSON.parse(readFileSync(baselinePath, 'utf8')) : {};
  const changes = compareCounts(baseline, counts);
  if (args.includes('--update')) {
    const added = changes.filter((change) => change.kind === 'added');
    if (added.length > 0 && !args.includes('--allow-increase')) {
      process.stderr.write(`${formatReport(added, [], diagnostics).join('\n')}\n`);
      return 1;
    }
    mkdirSync(dirname(baselinePath), { recursive: true });
    writeFileSync(baselinePath, `${JSON.stringify(sortCounts(counts), null, 2)}\n`);
    const { findings, files } = totals(counts);
    process.stdout.write(`✓ ratchet: wrote ${BASELINE_FILE} (${findings} findings in ${files} files)\n`);
    return 0;
  }
  const report = formatReport(changes, unused, diagnostics);
  if (report.length > 0) {
    process.stderr.write(`${report.join('\n')}\n`);
    return 1;
  }
  const { findings, files } = totals(counts);
  process.stdout.write(
    `✓ oxlint: ${run.output.number_of_files} files have no findings from the rules ${MAIN_CONFIG} enforces\n✓ ratchet: ${rules.size} rules frozen at ${findings} findings in ${files} files; nothing new, no unused suppressions\n`,
  );
  return 0;
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = main(process.argv.slice(2));
}
