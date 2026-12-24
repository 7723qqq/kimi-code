#!/usr/bin/env bun
import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';

const ROOT = resolve(import.meta.dirname, '..');
const DEFAULT_CATALOG_PATH = join(ROOT, 'fork-features', 'catalog.json');
const DEFAULT_INDEX_PATH = join(ROOT, 'fork-features', 'INDEX.md');

export const VALID_CATEGORIES = [
  'agent-modes',
  'memory-and-context',
  'safety-and-guards',
  'tools-and-runtime',
  'ui-and-i18n',
  'behavioral-contracts',
  'repo-infrastructure',
];

export const VALID_RISKS = ['critical', 'high', 'medium', 'low'];
export const VALID_STATUSES = ['active', 'experimental', 'retained-deviation', 'deprecated', 'planned'];

export const CATEGORY_META = {
  'agent-modes': {
    title: 'Agent 模式与编排',
    guide: 'guides/agent-modes.md',
    description: '独立于上游的多阶段流程、常驻编排、顾问咨询、外部子 Agent 与 Goal 验证模式。',
  },
  'memory-and-context': {
    title: '记忆、知识与上下文工程',
    guide: 'guides/memory-and-context.md',
    description: '联想记忆、Git 确定性记忆、项目记忆、知识库、微压缩、媒体投影与返回塑形系统。',
  },
  'safety-and-guards': {
    title: '安全、守卫与质量门',
    guide: 'guides/safety-and-guards.md',
    description: '完成度守卫、工具前评审、测试范围守卫、进展跟踪、文件快照、检查点与 jj 风格操作日志。',
  },
  'tools-and-runtime': {
    title: '工具、沙箱与运行时',
    guide: 'guides/tools-and-runtime.md',
    description: '隔离代码执行、LSP、会话检索、沙箱工作流、Shell 按需供给、Prompt 优化器、Bun 工具链与 Windows 启动器。',
  },
  'ui-and-i18n': {
    title: '多语言、CLI/TUI/KAP 与桌面独有面',
    guide: 'guides/ui-and-i18n.md',
    description: '中英双语 i18n、独有 Slash/CLI/KAP 接口、内置工具可配置清单、Transcript 包与桌面端保留能力。',
  },
  'behavioral-contracts': {
    title: '核心行为偏离与模型适配',
    guide: 'guides/behavioral-contracts.md',
    description: '实验 Flag 系统有意偏离、DeepSeek/MiniMax 精编适配、六条核心契约与 Loop 执行语义保留。',
  },
  'repo-infrastructure': {
    title: '仓库治理与自研工具链',
    guide: 'guides/repo-infrastructure.md',
    description: '上游对齐台账、Zig 结构审查器、Bun 迁移审计、零注释/反空壳门禁、CI 与专家提示词库。',
  },
};

function todayIsoDate() {
  return new Date().toISOString().slice(0, 10);
}

function currentHeadSha(rootDir) {
  const result = spawnSync('git', ['rev-parse', '--short=10', 'HEAD'], {
    cwd: rootDir,
    encoding: 'utf8',
  });
  if (result.status !== 0) return 'unknown';
  return result.stdout.trim() || 'unknown';
}

function readJson(filePath) {
  return JSON.parse(readFileSync(filePath, 'utf8'));
}

function writeJson(filePath, value) {
  writeFileSync(filePath, `${JSON.stringify(value, null, 2)}\n`, 'utf8');
}

const BOOLEAN_FLAGS = new Set(['json', 'run-tests', 'update-verified', 'strict']);

function parseFlagArgs(argv) {
  const positional = [];
  const flags = new Map();
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (!token.startsWith('--')) {
      positional.push(token);
      continue;
    }
    const eqIndex = token.indexOf('=');
    if (eqIndex !== -1) {
      const key = token.slice(2, eqIndex);
      const val = token.slice(eqIndex + 1);
      const existing = flags.get(key) ?? [];
      existing.push(val);
      flags.set(key, existing);
      continue;
    }
    const key = token.slice(2);
    if (BOOLEAN_FLAGS.has(key)) {
      flags.set(key, ['true']);
      continue;
    }
    const next = argv[i + 1];
    if (next !== undefined && !next.startsWith('--')) {
      const existing = flags.get(key) ?? [];
      existing.push(next);
      flags.set(key, existing);
      i += 1;
      continue;
    }
    flags.set(key, ['true']);
  }
  return { positional, flags };
}

function resolveInsideRoot(rootDir, relPath) {
  const rootAbs = resolve(rootDir);
  const targetAbs = resolve(rootAbs, relPath);
  const rel = relative(rootAbs, targetAbs);
  if (rel.startsWith('..') || resolve(rel) === rel) {
    return { ok: false, error: `path escapes repository root: ${relPath}` };
  }
  return { ok: true, path: targetAbs };
}

function getFlag(flags, key) {
  const values = flags.get(key);
  return values && values.length > 0 ? values[values.length - 1] : undefined;
}

function getFlags(flags, key) {
  return flags.get(key) ?? [];
}

function hasFlag(flags, key) {
  return flags.has(key);
}

function resolvePaths(flags) {
  const catalogPath = getFlag(flags, 'catalog') ? resolve(getFlag(flags, 'catalog')) : DEFAULT_CATALOG_PATH;
  const indexPath = getFlag(flags, 'index') ? resolve(getFlag(flags, 'index')) : DEFAULT_INDEX_PATH;
  const rootDir = getFlag(flags, 'root') ? resolve(getFlag(flags, 'root')) : ROOT;
  return { catalogPath, indexPath, rootDir };
}

export function validateEntry(entry, indexLabel) {
  const errors = [];
  const label = entry && typeof entry.id === 'string' ? entry.id : `#${indexLabel}`;
  if (!entry || typeof entry !== 'object' || Array.isArray(entry)) {
    return [`${label}: entry must be a JSON object`];
  }
  for (const field of ['id', 'name', 'category', 'risk', 'status', 'summary', 'guide']) {
    if (typeof entry[field] !== 'string' || entry[field].trim().length === 0) {
      errors.push(`${label}: missing or empty string field "${field}"`);
    }
  }
  if (typeof entry.id === 'string' && !/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(entry.id)) {
    errors.push(`${label}: id must be kebab-case ([a-z0-9-]+)`);
  }
  if (typeof entry.category === 'string' && !VALID_CATEGORIES.includes(entry.category)) {
    errors.push(`${label}: invalid category "${entry.category}"`);
  }
  if (typeof entry.risk === 'string' && !VALID_RISKS.includes(entry.risk)) {
    errors.push(`${label}: invalid risk "${entry.risk}"`);
  }
  if (typeof entry.status === 'string' && !VALID_STATUSES.includes(entry.status)) {
    errors.push(`${label}: invalid status "${entry.status}"`);
  }
  if (!Array.isArray(entry.paths) || entry.paths.length === 0) {
    errors.push(`${label}: "paths" must be a non-empty array`);
  }
  if (!Array.isArray(entry.probes) || entry.probes.length === 0) {
    errors.push(`${label}: "probes" must be a non-empty array`);
  } else {
    for (const probe of entry.probes) {
      const check = parseProbe(probe);
      if (!check.ok) {
        errors.push(`${label}: invalid probe "${probe}" (${check.error})`);
      }
    }
  }
  for (const arrField of ['entryPoints', 'tests', 'conflictSurface', 'tags']) {
    if (entry[arrField] !== undefined) {
      if (!Array.isArray(entry[arrField])) {
        errors.push(`${label}: "${arrField}" must be an array when provided`);
      } else if (!entry[arrField].every((item) => typeof item === 'string')) {
        errors.push(`${label}: "${arrField}" must contain only strings`);
      }
    }
  }
  if (Array.isArray(entry.paths) && !entry.paths.every((item) => typeof item === 'string')) {
    errors.push(`${label}: "paths" must contain only strings`);
  }
  if (entry.flag !== undefined && entry.flag !== null) {
    if (typeof entry.flag !== 'object' || typeof entry.flag.id !== 'string') {
      errors.push(`${label}: "flag" must be an object with string field "id"`);
    }
  }
  return errors;
}

export function validateCatalog(catalog, rootDir) {
  const errors = [];
  if (!catalog || typeof catalog !== 'object' || Array.isArray(catalog)) {
    return ['catalog must be a JSON object'];
  }
  if (catalog.schemaVersion !== 1) {
    errors.push(`unsupported schemaVersion: ${String(catalog.schemaVersion)} (expected 1)`);
  }
  if (!Array.isArray(catalog.features)) {
    return ['catalog.features must be an array'];
  }
  const seenIds = new Set();
  for (let i = 0; i < catalog.features.length; i += 1) {
    const entry = catalog.features[i];
    errors.push(...validateEntry(entry, i));
    if (entry && typeof entry.id === 'string') {
      if (seenIds.has(entry.id)) {
        errors.push(`duplicate feature id: "${entry.id}"`);
      }
      seenIds.add(entry.id);
    }
    if (rootDir && entry && typeof entry.guide === 'string') {
      const checkedGuide = resolveInsideRoot(join(rootDir, 'fork-features'), entry.guide);
      if (!checkedGuide.ok) {
        errors.push(`${entry.id}: ${checkedGuide.error}`);
      } else if (!existsSync(checkedGuide.path)) {
        errors.push(`${entry.id}: guide file not found: fork-features/${entry.guide}`);
      }
    }
  }
  return errors;
}

export function parseProbe(raw) {
  if (typeof raw !== 'string' || raw.trim().length === 0) {
    return { ok: false, error: 'probe must be a non-empty string' };
  }
  const colonIdx = raw.indexOf(':');
  if (colonIdx === -1) {
    return { ok: false, error: 'missing probe type prefix (file:, dir-nonempty:, contains:, regex:, json-key:)' };
  }
  const kind = raw.slice(0, colonIdx);
  const body = raw.slice(colonIdx + 1);
  if (!body) {
    return { ok: false, error: 'empty probe target' };
  }
  if (kind === 'file' || kind === 'dir-nonempty') {
    return { ok: true, kind, path: body };
  }
  if (kind === 'contains' || kind === 'regex' || kind === 'json-key') {
    const sepIdx = body.indexOf('::');
    if (sepIdx === -1) {
      return { ok: false, error: `${kind}: requires "<path>::<needle>"` };
    }
    const path = body.slice(0, sepIdx);
    const needle = body.slice(sepIdx + 2);
    if (!path || !needle) {
      return { ok: false, error: `${kind}: path and needle must both be non-empty` };
    }
    if (kind === 'regex') {
      try {
        new RegExp(needle);
      } catch (err) {
        return { ok: false, error: `invalid regex: ${err instanceof Error ? err.message : String(err)}` };
      }
    }
    return { ok: true, kind, path, needle };
  }
  return { ok: false, error: `unknown probe type "${kind}"` };
}

function readNestedKey(obj, dotPath) {
  const parts = dotPath.split('.');
  let current = obj;
  for (const part of parts) {
    if (current === null || current === undefined || typeof current !== 'object') {
      return { found: false };
    }
    if (!Object.hasOwn(current, part)) {
      return { found: false };
    }
    current = current[part];
  }
  return { found: true, value: current };
}

export function evaluateProbe(raw, rootDir) {
  const parsed = parseProbe(raw);
  if (!parsed.ok) {
    return { probe: raw, ok: false, reason: parsed.error };
  }
  const checked = resolveInsideRoot(rootDir, parsed.path);
  if (!checked.ok) {
    return { probe: raw, ok: false, reason: checked.error };
  }
  const target = checked.path;
  if (parsed.kind === 'file') {
    return existsSync(target)
      ? { probe: raw, ok: true }
      : { probe: raw, ok: false, reason: `missing path: ${parsed.path}` };
  }
  if (parsed.kind === 'dir-nonempty') {
    if (!existsSync(target)) {
      return { probe: raw, ok: false, reason: `missing directory: ${parsed.path}` };
    }
    const stat = statSync(target);
    if (!stat.isDirectory()) {
      return { probe: raw, ok: false, reason: `not a directory: ${parsed.path}` };
    }
    const entries = readdirSync(target);
    return entries.length > 0
      ? { probe: raw, ok: true }
      : { probe: raw, ok: false, reason: `directory is empty: ${parsed.path}` };
  }
  if (!existsSync(target)) {
    return { probe: raw, ok: false, reason: `missing file: ${parsed.path}` };
  }
  if (!statSync(target).isFile()) {
    return { probe: raw, ok: false, reason: `not a file: ${parsed.path}` };
  }
  const content = readFileSync(target, 'utf8');
  if (parsed.kind === 'contains') {
    return content.includes(parsed.needle)
      ? { probe: raw, ok: true }
      : { probe: raw, ok: false, reason: `substring not found in ${parsed.path}` };
  }
  if (parsed.kind === 'regex') {
    const pattern = new RegExp(parsed.needle);
    return pattern.test(content)
      ? { probe: raw, ok: true }
      : { probe: raw, ok: false, reason: `regex did not match in ${parsed.path}` };
  }
  let json;
  try {
    json = JSON.parse(content);
  } catch (err) {
    return {
      probe: raw,
      ok: false,
      reason: `invalid JSON in ${parsed.path}: ${err instanceof Error ? err.message : String(err)}`,
    };
  }
  const lookup = readNestedKey(json, parsed.needle);
  return lookup.found
    ? { probe: raw, ok: true }
    : { probe: raw, ok: false, reason: `JSON key "${parsed.needle}" missing in ${parsed.path}` };
}

function escapeCell(text) {
  return String(text ?? '')
    .replaceAll('|', '\\|')
    .replaceAll(/\r?\n/g, ' ');
}

function sortFeatures(features) {
  return [...features].sort((a, b) => {
    const catDiff = VALID_CATEGORIES.indexOf(a.category) - VALID_CATEGORIES.indexOf(b.category);
    if (catDiff !== 0) return catDiff;
    return a.id.localeCompare(b.id);
  });
}

function riskBadge(risk) {
  const badges = {
    critical: 'P0 critical',
    high: 'P1 high',
    medium: 'P2 medium',
    low: 'P3 low',
  };
  return badges[risk] ?? risk;
}

export function renderIndexMarkdown(catalog) {
  const features = sortFeatures(catalog.features);
  const byCategory = new Map();
  const byRisk = { critical: 0, high: 0, medium: 0, low: 0 };
  const byStatus = new Map();
  let totalProbes = 0;

  for (const cat of VALID_CATEGORIES) {
    byCategory.set(cat, []);
  }
  for (const feat of features) {
    byCategory.get(feat.category)?.push(feat);
    byRisk[feat.risk] = (byRisk[feat.risk] ?? 0) + 1;
    byStatus.set(feat.status, (byStatus.get(feat.status) ?? 0) + 1);
    totalProbes += feat.probes.length;
  }

  const lines = [];
  lines.push('# Fork 独有功能总索引（自动生成）');
  lines.push('');
  lines.push('> 本文件由 `bun scripts/fork-features.mjs render` 从 [catalog.json](catalog.json) 自动生成，请勿手工直接编辑。');
  lines.push('> 每次合并上游或重构后，运行 `bun scripts/fork-features.mjs verify` 可在数秒内验证全部探针。');
  lines.push('');
  lines.push('## 总览');
  lines.push('');
  lines.push('| 指标 | 数值 |');
  lines.push('| --- | ---: |');
  lines.push(`| 登记独有功能总数 | ${features.length} |`);
  lines.push(`| 可执行验证探针总数 | ${totalProbes} |`);
  lines.push(`| 风险分级（critical / high / medium / low） | ${byRisk.critical} / ${byRisk.high} / ${byRisk.medium} / ${byRisk.low} |`);
  const statusSummary = [...byStatus.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([k, v]) => `${k}: ${v}`)
    .join(' · ');
  lines.push(`| 状态分布 | ${statusSummary || 'none'} |`);
  lines.push(`| 权威数据源 | \`fork-features/catalog.json\` |`);
  lines.push('');
  lines.push('## 分类导航');
  lines.push('');
  lines.push('| 分类 | 数量 | 专题手册 | 说明 |');
  lines.push('| --- | ---: | --- | --- |');
  for (const cat of VALID_CATEGORIES) {
    const meta = CATEGORY_META[cat];
    const count = byCategory.get(cat)?.length ?? 0;
    lines.push(`| [\`${cat}\`](#${cat}) ${meta.title} | ${count} | [${meta.guide}](${meta.guide}) | ${escapeCell(meta.description)} |`);
  }
  lines.push('');

  const flaggedFeatures = features.filter((f) => f.flag && f.flag.id);
  lines.push('## 实验 Flag 速查表');
  lines.push('');
  lines.push('| Flag ID | 环境变量 | 默认阶段 | 功能 ID |');
  lines.push('| --- | --- | --- | --- |');
  for (const feat of flaggedFeatures) {
    lines.push(
      `| \`${escapeCell(feat.flag.id)}\` | \`${escapeCell(feat.flag.env ?? '-')}\` | ${escapeCell(feat.flag.stage ?? '-')} | \`${feat.id}\` |`,
    );
  }
  lines.push('');

  for (const cat of VALID_CATEGORIES) {
    const meta = CATEGORY_META[cat];
    const items = byCategory.get(cat) ?? [];
    lines.push(`## ${cat}`);
    lines.push('');
    lines.push(`**${meta.title}** · 共 ${items.length} 项 · 详见 [${meta.guide}](${meta.guide})`);
    lines.push('');
    lines.push('| ID | 功能 | 风险 | 状态 | 入口 / Flag | 探针数 | 摘要 |');
    lines.push('| --- | --- | --- | --- | --- | ---: | --- |');
    for (const feat of items) {
      const entryBits = [];
      if (feat.flag?.id) entryBits.push(`flag:\`${feat.flag.id}\``);
      for (const ep of (feat.entryPoints ?? []).slice(0, 3)) {
        entryBits.push(`\`${ep}\``);
      }
      const entryText = entryBits.length > 0 ? entryBits.join(', ') : '-';
      lines.push(
        `| \`${feat.id}\` | ${escapeCell(feat.name)} | ${riskBadge(feat.risk)} | ${feat.status} | ${escapeCell(entryText)} | ${feat.probes.length} | ${escapeCell(feat.summary)} |`,
      );
    }
    lines.push('');
  }

  lines.push('## 常用维护命令');
  lines.push('');
  lines.push('```sh');
  lines.push('bun scripts/fork-features.mjs verify                   # 验证全部活跃功能的存在与关键接线边');
  lines.push('bun scripts/fork-features.mjs verify --risk critical   # 仅验证 P0 核心独有功能');
  lines.push('bun scripts/fork-features.mjs verify --id operation-log # 验证单个功能');
  lines.push('bun scripts/fork-features.mjs verify --run-tests       # 同时执行条目关联的聚焦测试');
  lines.push('bun scripts/fork-features.mjs list --search memory     # 按关键字检索');
  lines.push('bun scripts/fork-features.mjs show spec-mode-and-run   # 查看完整功能卡片');
  lines.push('bun scripts/fork-features.mjs add --from-json item.json # 录入新独有功能');
  lines.push('bun scripts/fork-features.mjs render                   # 重新生成本 INDEX.md');
  lines.push('bun scripts/fork-features.mjs check-index              # 校验 schema 与 INDEX.md 同步状态');
  lines.push('```');
  lines.push('');

  return `${lines.join('\n')}`;
}

function filterFeatures(features, flags) {
  const category = getFlag(flags, 'category');
  const risk = getFlag(flags, 'risk');
  const status = getFlag(flags, 'status');
  const id = getFlag(flags, 'id');
  const search = getFlag(flags, 'search')?.toLowerCase();

  return features.filter((feat) => {
    if (category && feat.category !== category) return false;
    if (risk && feat.risk !== risk) return false;
    if (status && feat.status !== status) return false;
    if (id && feat.id !== id) return false;
    if (search) {
      const haystack = JSON.stringify({
        id: feat.id,
        name: feat.name,
        summary: feat.summary,
        paths: feat.paths,
        entryPoints: feat.entryPoints,
        tags: feat.tags,
        flag: feat.flag,
      }).toLowerCase();
      if (!haystack.includes(search)) return false;
    }
    return true;
  });
}

function runTestCommand(command, rootDir) {
  const isWin = process.platform === 'win32';
  const shell = isWin ? 'cmd' : 'sh';
  const shellArgs = isWin ? ['/d', '/s', '/c', command] : ['-c', command];
  const result = spawnSync(shell, shellArgs, {
    cwd: rootDir,
    encoding: 'utf8',
    timeout: 180_000,
  });
  const detail = [
    result.error ? `error: ${result.error.message}` : '',
    (result.stderr || result.stdout || '').trim().slice(-400),
  ]
    .filter(Boolean)
    .join('\n');
  return {
    command,
    ok: result.status === 0 && !result.error,
    status: result.status,
    stderr: detail,
  };
}

function cmdVerify(flags) {
  const { catalogPath, rootDir } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const schemaErrors = validateCatalog(catalog, rootDir);
  if (schemaErrors.length > 0) {
    console.error('Catalog schema validation failed:');
    for (const err of schemaErrors) console.error(`  - ${err}`);
    return 1;
  }

  const runTests = hasFlag(flags, 'run-tests');
  const updateVerified = hasFlag(flags, 'update-verified');
  const asJson = hasFlag(flags, 'json');
  const selected = sortFeatures(filterFeatures(catalog.features, flags));

  if (selected.length === 0) {
    console.error('No features matched the provided filters.');
    return 1;
  }

  const results = [];
  let failedFeatures = 0;
  let passedProbes = 0;
  let totalProbes = 0;
  let failedTests = 0;
  const nowDate = todayIsoDate();
  const headSha = currentHeadSha(rootDir);

  for (const feat of selected) {
    const probeResults = feat.probes.map((probe) => evaluateProbe(probe, rootDir));
    const failingProbes = probeResults.filter((r) => !r.ok);
    totalProbes += probeResults.length;
    passedProbes += probeResults.length - failingProbes.length;

    const testResults = [];
    if (runTests && Array.isArray(feat.tests)) {
      for (const cmd of feat.tests) {
        const res = runTestCommand(cmd, rootDir);
        testResults.push(res);
        if (!res.ok) failedTests += 1;
      }
    }

    const enforcing = feat.status !== 'deprecated' && feat.status !== 'planned';
    const featureOk = failingProbes.length === 0 && testResults.every((t) => t.ok);
    if (!featureOk && enforcing) failedFeatures += 1;

    if (updateVerified && featureOk) {
      feat.lastVerified = nowDate;
      feat.lastVerifiedCommit = headSha;
    }

    results.push({
      id: feat.id,
      name: feat.name,
      category: feat.category,
      risk: feat.risk,
      status: feat.status,
      ok: featureOk,
      enforcing,
      probeCount: probeResults.length,
      failingProbes,
      testResults,
    });
  }

  if (updateVerified) {
    catalog.updatedAt = nowDate;
    writeJson(catalogPath, catalog);
  }

  if (asJson) {
    console.log(
      JSON.stringify(
        {
          head: headSha,
          checkedFeatures: selected.length,
          failedFeatures,
          passedProbes,
          totalProbes,
          failedTests,
          results,
        },
        null,
        2,
      ),
    );
    return failedFeatures > 0 ? 1 : 0;
  }

  console.log(`Fork features verification (${headSha})`);
  console.log(`Checked: ${selected.length} features | Probes: ${passedProbes}/${totalProbes} passed`);
  if (runTests) {
    console.log(`Tests failed: ${failedTests}`);
  }
  console.log('');

  const failures = results.filter((r) => !r.ok);
  if (failures.length === 0) {
    console.log('ALL CLEAR: every checked fork-unique feature and wiring probe passed.');
    return 0;
  }

  for (const item of failures) {
    const tag = item.enforcing ? 'FAIL' : 'WARN';
    console.log(`[${tag}] ${item.id} (${item.risk}, ${item.status}) — ${item.name}`);
    for (const fp of item.failingProbes) {
      console.log(`   probe failed: ${fp.probe}`);
      console.log(`     reason: ${fp.reason}`);
    }
    for (const ft of item.testResults.filter((t) => !t.ok)) {
      console.log(`   test failed (exit ${ft.status}): ${ft.command}`);
      if (ft.stderr) console.log(`     ${ft.stderr.replaceAll('\n', '\n     ')}`);
    }
  }
  console.log('');
  console.log(`Summary: ${failedFeatures} enforcing feature(s) failed verification.`);
  return failedFeatures > 0 ? 1 : 0;
}

function cmdList(flags) {
  const { catalogPath } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const selected = sortFeatures(filterFeatures(catalog.features, flags));
  if (hasFlag(flags, 'json')) {
    console.log(JSON.stringify(selected, null, 2));
    return 0;
  }
  if (selected.length === 0) {
    console.log('No matching features.');
    return 0;
  }
  console.log(`Found ${selected.length} feature(s):`);
  for (const feat of selected) {
    const flagPart = feat.flag?.id ? ` [flag:${feat.flag.id}]` : '';
    console.log(
      `  ${feat.id.padEnd(32)} ${feat.risk.padEnd(9)} ${feat.category.padEnd(21)} ${feat.name}${flagPart}`,
    );
  }
  return 0;
}

function cmdShow(positional, flags) {
  const targetId = positional[0];
  if (!targetId) {
    console.error('Usage: bun scripts/fork-features.mjs show <id>');
    return 1;
  }
  const { catalogPath } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const feat = catalog.features.find((item) => item.id === targetId);
  if (!feat) {
    console.error(`Feature not found: ${targetId}`);
    return 1;
  }
  if (hasFlag(flags, 'json')) {
    console.log(JSON.stringify(feat, null, 2));
    return 0;
  }
  console.log(`${feat.name} (${feat.id})`);
  console.log(`Category: ${feat.category} | Risk: ${feat.risk} | Status: ${feat.status}`);
  console.log(`Guide: fork-features/${feat.guide}`);
  console.log(`Summary: ${feat.summary}`);
  if (feat.flag) {
    console.log(`Flag: ${feat.flag.id} (env: ${feat.flag.env ?? '-'}, stage: ${feat.flag.stage ?? '-'})`);
  }
  if (feat.entryPoints?.length) {
    console.log(`Entry points: ${feat.entryPoints.join(', ')}`);
  }
  console.log('Paths:');
  for (const p of feat.paths) console.log(`  - ${p}`);
  console.log('Probes:');
  for (const p of feat.probes) console.log(`  - ${p}`);
  if (feat.tests?.length) {
    console.log('Tests:');
    for (const t of feat.tests) console.log(`  - ${t}`);
  }
  if (feat.conflictSurface?.length) {
    console.log('Upstream conflict surface:');
    for (const c of feat.conflictSurface) console.log(`  - ${c}`);
  }
  if (feat.notes) {
    console.log(`Notes: ${feat.notes}`);
  }
  if (feat.lastVerified) {
    console.log(`Last verified: ${feat.lastVerified} (${feat.lastVerifiedCommit ?? '-'})`);
  }
  return 0;
}

function cmdAdd(flags) {
  const { catalogPath, rootDir } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const fromJsonPath = getFlag(flags, 'from-json');
  let entry;
  if (fromJsonPath) {
    entry = readJson(resolve(fromJsonPath));
  } else {
    const category = getFlag(flags, 'category');
    const guide = getFlag(flags, 'guide') ?? (category && CATEGORY_META[category]?.guide);
    entry = {
      id: getFlag(flags, 'id'),
      name: getFlag(flags, 'name'),
      category,
      risk: getFlag(flags, 'risk') ?? 'medium',
      status: getFlag(flags, 'status') ?? 'active',
      summary: getFlag(flags, 'summary'),
      guide,
      paths: getFlags(flags, 'path'),
      entryPoints: getFlags(flags, 'entry'),
      probes: getFlags(flags, 'probe'),
      tests: getFlags(flags, 'test'),
      conflictSurface: getFlags(flags, 'conflict'),
      tags: getFlags(flags, 'tag'),
    };
    const flagId = getFlag(flags, 'flag-id');
    if (flagId) {
      entry.flag = {
        id: flagId,
        env: getFlag(flags, 'flag-env') ?? '',
        stage: getFlag(flags, 'flag-stage') ?? 'experimental',
      };
    }
    const notes = getFlag(flags, 'notes');
    if (notes) entry.notes = notes;
  }

  if (entry.lastVerified === undefined) entry.lastVerified = todayIsoDate();
  if (entry.lastVerifiedCommit === undefined) entry.lastVerifiedCommit = currentHeadSha(rootDir);

  const entryErrors = validateEntry(entry, catalog.features.length);
  if (entryErrors.length > 0) {
    console.error('Invalid feature entry:');
    for (const err of entryErrors) console.error(`  - ${err}`);
    return 1;
  }
  if (catalog.features.some((item) => item.id === entry.id)) {
    console.error(`Feature id already exists: ${entry.id}`);
    return 1;
  }

  catalog.features = sortFeatures([...catalog.features, entry]);
  catalog.updatedAt = todayIsoDate();
  writeJson(catalogPath, catalog);
  console.log(`Added "${entry.id}" to ${catalogPath}`);
  console.log('Next: run `bun scripts/fork-features.mjs render` and `bun scripts/fork-features.mjs verify --id ' + entry.id + '`');
  return 0;
}

function cmdUpdate(positional, flags) {
  const targetId = positional[0];
  if (!targetId) {
    console.error('Usage: bun scripts/fork-features.mjs update <id> [options]');
    return 1;
  }
  const { catalogPath, rootDir } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const idx = catalog.features.findIndex((item) => item.id === targetId);
  if (idx === -1) {
    console.error(`Feature not found: ${targetId}`);
    return 1;
  }

  const current = { ...catalog.features[idx] };
  const fromJsonPath = getFlag(flags, 'from-json');
  if (fromJsonPath) {
    const patch = readJson(resolve(fromJsonPath));
    Object.assign(current, patch, { id: targetId });
  }
  for (const field of ['name', 'category', 'risk', 'status', 'summary', 'guide', 'notes']) {
    const val = getFlag(flags, field);
    if (val !== undefined) current[field] = val;
  }
  let verificationInputsChanged = false;
  for (const probe of getFlags(flags, 'add-probe')) {
    current.probes = [...new Set([...(current.probes ?? []), probe])];
    verificationInputsChanged = true;
  }
  for (const probe of getFlags(flags, 'remove-probe')) {
    current.probes = (current.probes ?? []).filter((p) => p !== probe);
    verificationInputsChanged = true;
  }
  for (const p of getFlags(flags, 'add-path')) {
    current.paths = [...new Set([...(current.paths ?? []), p])];
    verificationInputsChanged = true;
  }
  for (const t of getFlags(flags, 'add-test')) {
    current.tests = [...new Set([...(current.tests ?? []), t])];
  }
  if (verificationInputsChanged) {
    delete current.lastVerified;
    delete current.lastVerifiedCommit;
  }

  const errors = validateEntry(current, idx);
  if (errors.length > 0) {
    console.error('Updated feature entry is invalid:');
    for (const err of errors) console.error(`  - ${err}`);
    return 1;
  }

  catalog.features[idx] = current;
  catalog.features = sortFeatures(catalog.features);
  catalog.updatedAt = todayIsoDate();
  writeJson(catalogPath, catalog);
  const headSha = currentHeadSha(rootDir);
  console.log(`Updated "${targetId}" (HEAD ${headSha}). Run render and verify to confirm.`);
  return 0;
}

function cmdRender(flags) {
  const { catalogPath, indexPath, rootDir } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const errors = validateCatalog(catalog, rootDir);
  if (errors.length > 0) {
    console.error('Catalog validation failed; refusing to render INDEX.md:');
    for (const err of errors) console.error(`  - ${err}`);
    return 1;
  }
  const md = renderIndexMarkdown(catalog);
  writeFileSync(indexPath, md, 'utf8');
  console.log(`Rendered ${indexPath} (${catalog.features.length} features).`);
  return 0;
}

function cmdCheckIndex(flags) {
  const { catalogPath, indexPath, rootDir } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const errors = validateCatalog(catalog, rootDir);
  if (errors.length > 0) {
    console.error('Catalog validation failed:');
    for (const err of errors) console.error(`  - ${err}`);
    return 1;
  }
  const expected = renderIndexMarkdown(catalog);
  if (!existsSync(indexPath)) {
    console.error(`INDEX.md missing: ${indexPath}. Run \`bun scripts/fork-features.mjs render\`.`);
    return 1;
  }
  const actual = readFileSync(indexPath, 'utf8').replaceAll('\r\n', '\n');
  if (actual !== expected.replaceAll('\r\n', '\n')) {
    console.error('INDEX.md is out of date with catalog.json. Run `bun scripts/fork-features.mjs render`.');
    return 1;
  }
  console.log(`OK: catalog schema valid and INDEX.md in sync (${catalog.features.length} features).`);
  return 0;
}

function normalizeRepoPath(p) {
  return String(p ?? '').replaceAll('\\', '/').replace(/\/+$/, '');
}

function isCoveredByCatalog(candidatePath, catalog) {
  const normCandidate = normalizeRepoPath(candidatePath);
  for (const item of catalog.knownNonUnique ?? []) {
    const normKnown = normalizeRepoPath(item.path);
    if (normCandidate === normKnown || normCandidate.startsWith(`${normKnown}/`)) {
      return { covered: true, by: `knownNonUnique:${normKnown}` };
    }
  }
  for (const feat of catalog.features ?? []) {
    for (const rawPath of feat.paths ?? []) {
      const normPath = normalizeRepoPath(rawPath);
      if (normCandidate === normPath || normCandidate.startsWith(`${normPath}/`)) {
        return { covered: true, by: feat.id };
      }
    }
  }
  return { covered: false };
}

function isSlashCommandCovered(commandName, catalog) {
  const escaped = commandName.replaceAll(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const epPattern = new RegExp(`(?:^|[:\\s])/${escaped}(?:$|\\s|\\()`);
  for (const feat of catalog.features ?? []) {
    for (const ep of feat.entryPoints ?? []) {
      if (epPattern.test(ep)) return { covered: true, by: feat.id };
    }
    for (const probe of feat.probes ?? []) {
      if (probe.includes(`name: '${commandName}'`)) return { covered: true, by: feat.id };
    }
  }
  return { covered: false };
}

function isFlagCovered(flagId, catalog) {
  for (const feat of catalog.features ?? []) {
    if (feat.flag?.id === flagId) return { covered: true, by: feat.id };
    if (feat.id === flagId.replaceAll('_', '-')) return { covered: true, by: feat.id };
  }
  return { covered: false };
}

function gitLsTreeNames(rootDir, ref, prefix) {
  const result = spawnSync('git', ['ls-tree', '--name-only', `${ref}:${prefix}`], {
    cwd: rootDir,
    encoding: 'utf8',
  });
  if (result.status !== 0) return null;
  return result.stdout
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

function extractSlashCommandNames(source) {
  const names = new Set();
  for (const match of source.matchAll(/^\s*name:\s*'([^']+)'/gm)) {
    const name = match[1];
    if (name !== undefined) names.add(name);
  }
  return [...names].sort((a, b) => String(a).localeCompare(String(b)));
}

function collectFlagIdsFromGit(rootDir, ref) {
  const flagIds = [];
  const listResult = spawnSync(
    'git',
    ['ls-tree', '-r', '--name-only', ref, 'packages/agent-core-v2/src'],
    { cwd: rootDir, encoding: 'utf8' },
  );
  if (listResult.status !== 0) return flagIds;
  const tsFiles = listResult.stdout
    .split(/\r?\n/)
    .map((p) => p.trim())
    .filter((p) => p.endsWith('.ts'));
  for (const rel of tsFiles) {
    if (!/flag\.ts$/i.test(rel) && !rel.endsWith('promptPrediction.ts')) continue;
    const showResult = spawnSync('git', ['show', `${ref}:${rel}`], {
      cwd: rootDir,
      encoding: 'utf8',
    });
    if (showResult.status !== 0) continue;
    const text = showResult.stdout;
    if (!text.includes('registerFlagDefinition(')) continue;
    const constIds = [...text.matchAll(/FLAG_ID\s*=\s*['"]([a-z0-9_]+)['"]/g)].map((m) => m[1]);
    const directIds = [...text.matchAll(/\bid:\s*['"]([a-z0-9_]+)['"]/g)].map((m) => m[1]);
    for (const id of new Set([...constIds, ...directIds])) {
      flagIds.push({ id, path: normalizeRepoPath(rel) });
    }
  }
  return flagIds;
}

export function findUncatalogedItems(catalog, rootDir, upstreamRef = 'upstream/main') {
  const refCheck = spawnSync('git', ['rev-parse', '--verify', upstreamRef], {
    cwd: rootDir,
    encoding: 'utf8',
  });
  if (refCheck.status !== 0) {
    return { ok: false, reason: `git ref "${upstreamRef}" not found`, uncataloged: [] };
  }

  const uncataloged = [];
  const treeSurfaces = [
    { surface: 'packages', prefix: 'packages' },
    { surface: 'agent-core-v2/features', prefix: 'packages/agent-core-v2/src/features' },
    { surface: 'agent-core-v2/agent', prefix: 'packages/agent-core-v2/src/agent' },
    { surface: 'agent-core-v2/app', prefix: 'packages/agent-core-v2/src/app' },
    { surface: 'kap-server/routes', prefix: 'packages/kap-server/src/routes' },
    { surface: 'cli/sub', prefix: 'apps/kimi-code/src/cli/sub' },
  ];

  for (const { surface, prefix } of treeSurfaces) {
    const headNames = gitLsTreeNames(rootDir, 'HEAD', prefix);
    const upNames = gitLsTreeNames(rootDir, upstreamRef, prefix);
    if (!headNames || !upNames) continue;
    const upSet = new Set(upNames);
    for (const name of headNames) {
      if (upSet.has(name)) continue;
      const fullRel = `${prefix}/${name}`;
      if (!isCoveredByCatalog(fullRel, catalog).covered) {
        uncataloged.push({ surface, id: fullRel, path: fullRel });
      }
    }
  }

  const headRegistry = spawnSync('git', ['show', 'HEAD:apps/kimi-code/src/tui/commands/registry.ts'], {
    cwd: rootDir,
    encoding: 'utf8',
  });
  const upRegistry = spawnSync('git', ['show', `${upstreamRef}:apps/kimi-code/src/tui/commands/registry.ts`], {
    cwd: rootDir,
    encoding: 'utf8',
  });
  if (headRegistry.status === 0 && upRegistry.status === 0) {
    const upCmds = new Set(extractSlashCommandNames(upRegistry.stdout));
    for (const cmd of extractSlashCommandNames(headRegistry.stdout)) {
      if (upCmds.has(cmd)) continue;
      if (!isSlashCommandCovered(cmd, catalog).covered) {
        uncataloged.push({
          surface: 'tui/slash-commands',
          id: `/${String(cmd)}`,
          path: 'apps/kimi-code/src/tui/commands/registry.ts',
        });
      }
    }
  }

  const upFlagIds = new Set(collectFlagIdsFromGit(rootDir, upstreamRef).map((item) => item.id));
  for (const { id, path } of collectFlagIdsFromGit(rootDir, 'HEAD')) {
    if (upFlagIds.has(id)) continue;
    if (isCoveredByCatalog(path, catalog).covered) continue;
    if (!isFlagCovered(id, catalog).covered) {
      uncataloged.push({ surface: 'experimental-flags', id, path });
    }
  }

  return { ok: true, upstreamRef, uncataloged };
}

const BUN_TEST_VALUE_FLAGS = new Set([
  '-t',
  '--test-name-pattern',
  '--timeout',
  '--cwd',
  '--path-ignore-patterns',
  '--rerun-each',
  '--seed',
  '--shard',
]);

function tokenizeShellArgs(input) {
  const matches = input.match(/(?:[^\s"']|"[^"\\]*(?:\\.[^"\\]*)*"|'[^']*')+/g);
  return matches ?? [];
}

function stripOuterQuotes(token) {
  if (token.length >= 2) {
    const first = token[0];
    const last = token[token.length - 1];
    if ((first === '"' && last === '"') || (first === "'" && last === "'")) {
      return token.slice(1, -1);
    }
  }
  return token;
}

export function extractTestPathsFromCommand(command) {
  const results = [];
  const cdMatch = /^cd\s+([^\s&;]+)\s*&&\s*(.+)$/.exec(command.trim());
  const cwd = cdMatch ? cdMatch[1] : '.';
  const rest = cdMatch ? cdMatch[2] : command.trim();

  const bunTestMatch = /^bun\s+test\b(.*)$/.exec(rest);
  if (bunTestMatch) {
    const tokens = tokenizeShellArgs(bunTestMatch[1].trim());
    for (let i = 0; i < tokens.length; i += 1) {
      const token = tokens[i];
      if (token.startsWith('-')) {
        if (!token.includes('=') && BUN_TEST_VALUE_FLAGS.has(token)) {
          i += 1;
        }
        continue;
      }
      const unquoted = stripOuterQuotes(token);
      results.push(cwd === '.' ? unquoted : join(cwd, unquoted).replaceAll('\\', '/'));
    }
    return results;
  }

  const cargoMatch = /--manifest-path\s+([^\s]+)/.exec(rest);
  if (cargoMatch) {
    results.push(cwd === '.' ? cargoMatch[1] : join(cwd, cargoMatch[1]).replaceAll('\\', '/'));
  }

  return results;
}

function cmdAudit(flags) {
  const { catalogPath, rootDir } = resolvePaths(flags);
  const upstreamRef = getFlag(flags, 'upstream') ?? 'upstream/main';
  const strict = hasFlag(flags, 'strict');
  const catalog = readJson(catalogPath);
  const report = findUncatalogedItems(catalog, rootDir, upstreamRef);

  if (!report.ok) {
    console.error(`Audit skipped: ${report.reason}`);
    return strict ? 1 : 0;
  }

  if (hasFlag(flags, 'json')) {
    console.log(JSON.stringify(report, null, 2));
    return strict && report.uncataloged.length > 0 ? 1 : 0;
  }

  if (report.uncataloged.length === 0) {
    console.log(`AUDIT OK: no uncataloged fork-only items found against ${upstreamRef}.`);
    return 0;
  }

  console.log(`AUDIT: found ${report.uncataloged.length} uncataloged fork-only item(s) vs ${upstreamRef}:`);
  for (const item of report.uncataloged) {
    console.log(`  [${item.surface}] ${item.id} (${item.path})`);
  }
  console.log('Add genuine fork-only features with `bun scripts/fork-features.mjs add`, or list path-shifted upstream equivalents under `knownNonUnique` in fork-features/catalog.json.');
  return strict ? 1 : 0;
}

function cmdCheckTests(flags) {
  const { catalogPath, rootDir } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const pkgJson = readJson(join(rootDir, 'package.json'));
  const rootScripts = pkgJson.scripts ?? {};
  const missing = [];
  let checked = 0;

  for (const feat of catalog.features) {
    for (const cmd of feat.tests ?? []) {
      const bunRunMatch = /^bun\s+run\s+([^\s]+)$/.exec(cmd.trim());
      if (bunRunMatch) {
        checked += 1;
        const scriptName = bunRunMatch[1];
        if (!Object.hasOwn(rootScripts, scriptName)) {
          missing.push({ id: feat.id, command: cmd, missing: `root script "${scriptName}"` });
        }
        continue;
      }
      const paths = extractTestPathsFromCommand(cmd);
      for (const relPath of paths) {
        checked += 1;
        const checkedPath = resolveInsideRoot(rootDir, relPath);
        if (!checkedPath.ok || !existsSync(checkedPath.path)) {
          missing.push({ id: feat.id, command: cmd, missing: checkedPath.ok ? relPath : checkedPath.error });
        }
      }
    }
  }

  if (missing.length === 0) {
    console.log(`OK: all ${checked} test reference(s) across ${catalog.features.length} features exist.`);
    return 0;
  }
  console.error(`FAIL: ${missing.length} broken test reference(s):`);
  for (const item of missing) {
    console.error(`  - ${item.id}: missing ${item.missing} (from: ${item.command})`);
  }
  return 1;
}

function cmdSummary(flags) {
  const { catalogPath, rootDir } = resolvePaths(flags);
  const catalog = readJson(catalogPath);
  const head = currentHeadSha(rootDir);
  const byCat = {};
  const byRisk = {};
  let totalProbes = 0;
  for (const f of catalog.features) {
    byCat[f.category] = (byCat[f.category] ?? 0) + 1;
    byRisk[f.risk] = (byRisk[f.risk] ?? 0) + 1;
    totalProbes += f.probes.length;
  }
  if (hasFlag(flags, 'json')) {
    console.log(JSON.stringify({ head, total: catalog.features.length, totalProbes, byCat, byRisk }, null, 2));
    return 0;
  }
  console.log(`HEAD: ${head} | Total features: ${catalog.features.length} | Total probes: ${totalProbes}`);
  console.log(`Risk: critical=${byRisk.critical ?? 0}, high=${byRisk.high ?? 0}, medium=${byRisk.medium ?? 0}, low=${byRisk.low ?? 0}`);
  for (const cat of VALID_CATEGORIES) {
    console.log(`  ${cat.padEnd(22)} ${byCat[cat] ?? 0}`);
  }
  return 0;
}

function printHelp() {
  console.log(`Usage: bun scripts/fork-features.mjs <command> [options]

Commands:
  verify        Run executable probes for active fork-unique features
                Options: --id <id> --category <cat> --risk <level> --status <s>
                         --run-tests --update-verified --json
  list          List cataloged features
                Options: --category <cat> --risk <level> --status <s> --search <text> --json
  show <id>     Display full feature card (--json supported)
  add           Add a new feature entry
                Options: --from-json <file> OR --id --name --category --summary --path --probe ...
  update <id>   Update an existing feature entry
                Options: --from-json <file> --status --risk --summary --notes
                         --add-probe --remove-probe --add-path --add-test
  render        Regenerate fork-features/INDEX.md from fork-features/catalog.json
  check-index   Validate catalog.json schema, guide paths, and INDEX.md freshness
  check-tests   Verify every test path and root script referenced in catalog.json exists
  audit         Reverse-scan HEAD vs upstream/main for uncataloged fork-only code
                Options: --upstream <ref> --strict --json
  summary       Print concise feature counts and HEAD SHA (--json supported)
`);
}

export function main(argv = process.argv.slice(2)) {
  const [command, ...rest] = argv;
  const { positional, flags } = parseFlagArgs(rest);

  switch (command) {
    case 'verify':
      return cmdVerify(flags);
    case 'list':
      return cmdList(flags);
    case 'show':
      return cmdShow(positional, flags);
    case 'add':
      return cmdAdd(flags);
    case 'update':
      return cmdUpdate(positional, flags);
    case 'render':
      return cmdRender(flags);
    case 'check-index':
      return cmdCheckIndex(flags);
    case 'check-tests':
      return cmdCheckTests(flags);
    case 'audit':
      return cmdAudit(flags);
    case 'summary':
      return cmdSummary(flags);
    case 'help':
    case '--help':
    case '-h':
    case undefined:
      printHelp();
      return command ? 0 : 1;
    default:
      console.error(`Unknown command: ${command}`);
      printHelp();
      return 1;
  }
}

if (import.meta.main) {
  process.exitCode = main();
}
