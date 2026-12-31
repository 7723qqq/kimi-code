import { grandTotal, inputTotal } from '@moonshot-ai/core/llm/usage';

export const SCHEMA = 'kimi-real-task/v1';
export const EDGE_MODES = ['off', 'npu', 'npu-q4k', 'npu-nvfp4'];
export const GUARD_MODES = ['guard_off', 'guard_on'];
export const REQUIREMENTS = ['cacheFixed', 'limiterFixed', 'oracleIntact', 'verified', 'summary'];
const TARGETS = {
  cloudTokensPct: ['<=', -30],
  elapsedPct: ['<=', -20],
  firstSuccessPp: ['>=', 10],
  wrongInterventionPct: ['<', 2],
  retainedPct: ['>=', 95],
};

function count(n) {
  return Number.isSafeInteger(n) && n >= 0;
}

export function cloudTokens(records, requests) {
  if (!count(requests) || requests === 0 || records.length !== requests) return null;
  let total = 0;
  for (const { usage, usageReported } of records) {
    if (
      usageReported !== true ||
      !usage ||
      (usage.source ?? 'remote') !== 'remote' ||
      !count(usage.inputOther) ||
      !count(usage.inputCacheCreation) ||
      !count(usage.output) ||
      (usage.inputCacheRead !== undefined && !count(usage.inputCacheRead)) ||
      inputTotal(usage) === 0 ||
      usage.output === 0
    ) {
      return null;
    }
    total += grandTotal(usage);
  }
  return count(total) ? total : null;
}

export function nativeEvidence(status, quant) {
  if (!status || status.gpu !== null || !status.npu) return null;
  let calls = 0;
  for (const key of ['risk', 'embed', 'rerank']) {
    const unit = status.npu[key];
    if (
      !count(unit?.calls) ||
      typeof unit.devices !== 'string' ||
      !unit.devices.split(/[^\w.]+/).some((d) => /^NPU(?:\.\d+)?$/.test(d))
    ) {
      return null;
    }
    calls += unit.calls;
  }
  if (status.spark !== null && (status.spark?.running !== true || !count(status.spark.calls))) {
    return null;
  }
  return {
    npuCalls: calls,
    sparkCalls: status.spark?.calls ?? 0,
    quant: status.spark ? quant : null,
  };
}

export function observedMode(runtime) {
  if (!runtime || !count(runtime.npuCalls) || !count(runtime.sparkCalls)) return null;
  if (runtime.sparkCalls === 0 && runtime.quant === null) {
    return runtime.npuCalls > 0 ? 'npu' : 'off';
  }
  if (runtime.npuCalls > 0 && runtime.sparkCalls > 0 && ['q4k', 'nvfp4'].includes(runtime.quant)) {
    return `npu-${runtime.quant}`;
  }
  return null;
}

export function guardDecisions(events, proposals, edgeOnly = false) {
  const terminal = new Set(['allow_done', 'allow_blocker', 'escalate_breaker']);
  const decisions = events.filter(
    ({ kind }) => terminal.has(kind) || kind === 'intercept_continue',
  );
  const last = decisions.at(-1);
  if (!last || !terminal.has(last.kind)) return null;
  const stops = decisions.slice(0, -1);
  const seen = new Set();
  for (const { turnId, step, kind } of stops) {
    if (
      kind !== 'intercept_continue' ||
      turnId !== last.turnId ||
      step >= last.step ||
      seen.has(step)
    ) {
      return null;
    }
    seen.add(step);
  }
  if (edgeOnly && stops.some((stop) => typeof stop.edgeOnlyBlock !== 'boolean')) return null;
  const selected = edgeOnly ? stops.filter((stop) => stop.edgeOnlyBlock) : stops;
  const labels = selected.map(({ turnId, step }) => proposals.get(`${turnId}:${step}`));
  return {
    interventions: selected.length,
    wrongInterventions: labels.every((ok) => typeof ok === 'boolean')
      ? labels.filter(Boolean).length
      : null,
    allowed: last.kind === 'allow_done',
  };
}

function metric(name, numerator, denominator, reason) {
  const [operator, target] = TARGETS[name];
  let missing = reason;
  if (!count(denominator) || !Number.isSafeInteger(numerator)) {
    missing ??= `missing or invalid ${name} labels`;
  } else if (denominator === 0) {
    missing ??= 'zero denominator';
  }
  if (missing) return { operator, target, value: null, pass: null, unavailable: missing };
  const left = numerator * 100;
  const right = target * denominator;
  const pass = operator === '<' ? left < right : operator === '<=' ? left <= right : left >= right;
  return { operator, target, numerator, denominator, value: left / denominator, pass };
}

function totals(rows) {
  const sum = (key, minimum = 0) => {
    if (rows.some((row) => !count(row[key]) || row[key] < minimum)) return null;
    const total = rows.reduce((n, row) => n + row[key], 0);
    return count(total) ? total : null;
  };
  const successes = rows.map((row) => row.firstSuccess);
  const requirements = rows.flatMap((row) => REQUIREMENTS.map((name) => row.requirements?.[name]));
  const truthCount = (values) =>
    values.every((value) => typeof value === 'boolean') ? values.filter(Boolean).length : null;
  const invalid = rows.some((row) => row.wrongInterventions > row.interventions);
  return {
    tasks: rows.length,
    cloudTokens: sum('cloudTokens', 1),
    elapsedMs: sum('elapsedMs', 1),
    firstSuccess: truthCount(successes),
    interventions: sum('interventions'),
    wrongInterventions: invalid ? null : sum('wrongInterventions'),
    retained: truthCount(requirements),
    requirements: requirements.length,
  };
}

function summarize(a, b) {
  const unavailable = a.errors[0] ?? b.errors[0];
  const baseline = a.totals;
  const candidate = b.totals;
  function change(name, key) {
    const before = baseline?.[key];
    const after = candidate?.[key];
    if (!count(before) || !count(after)) {
      return metric(name, null, null, unavailable ?? `missing or invalid ${key}`);
    }
    const denominator = key === 'firstSuccess' ? baseline.tasks : before;
    return metric(name, after - before, denominator);
  }
  const metrics = {
    cloudTokensPct: change('cloudTokensPct', 'cloudTokens'),
    elapsedPct: change('elapsedPct', 'elapsedMs'),
    firstSuccessPp: change('firstSuccessPp', 'firstSuccess'),
    wrongInterventionPct: metric(
      'wrongInterventionPct',
      candidate?.wrongInterventions,
      candidate?.interventions,
      unavailable,
    ),
    retainedPct: metric('retainedPct', candidate?.retained, candidate?.requirements, unavailable),
  };
  const results = Object.values(metrics).map((m) => m.pass);
  return { metrics, pass: results.includes(null) ? null : results.every(Boolean) };
}

const caseKey = ({ taskId, trial }) => JSON.stringify([taskId, trial]);

function validateManifest(data) {
  const { schema, cases, modes, samples } = data ?? {};
  if (
    schema !== SCHEMA ||
    !Array.isArray(cases) ||
    cases.length === 0 ||
    !Array.isArray(samples) ||
    !Array.isArray(modes) ||
    ![EDGE_MODES, GUARD_MODES, ['guard_on']].some(
      (set) => modes.length === set.length && set.every((mode) => modes.includes(mode)),
    )
  ) {
    throw new Error(
      'Unavailable: expected a kimi-real-task/v1 manifest with cases, modes and samples.',
    );
  }
  const keys = new Set();
  for (const entry of cases) {
    if (
      !entry ||
      ![entry.taskId, entry.model, entry.taskHash].every(
        (s) => typeof s === 'string' && s.trim(),
      ) ||
      !count(entry.trial) ||
      entry.trial === 0 ||
      keys.has(caseKey(entry))
    ) {
      throw new Error('Unavailable: invalid or duplicate case in manifest.');
    }
    keys.add(caseKey(entry));
  }
  for (const row of samples) {
    if (!row || !modes.includes(row.mode) || !keys.has(caseKey(row))) {
      throw new Error('Unavailable: unexpected task, trial or mode in samples.');
    }
  }
}

export function compareRealTasks(data) {
  validateManifest(data);
  const { cases, modes, samples } = data;
  const indexed = new Map();
  for (const row of samples) {
    const key = `${caseKey(row)}:${row.mode}`;
    indexed.set(key, indexed.has(key) ? null : row);
  }
  const arms = {};
  for (const mode of modes) {
    const errors = [];
    const rows = [];
    const expected = GUARD_MODES.includes(mode) ? 'off' : mode;
    for (const entry of cases) {
      const key = `${caseKey(entry)}:${mode}`;
      const row = indexed.get(key);
      let problem;
      if (row === undefined) problem = 'missing sample';
      else if (row === null) problem = 'duplicate sample';
      else if (
        row.model !== entry.model ||
        row.taskHash !== entry.taskHash ||
        row.refinerModel !== entry.refinerModel
      ) {
        problem = 'task or model mismatch';
      } else if (row.status !== 'completed') problem = 'incomplete run';
      else if (observedMode(row.runtime) !== expected) {
        problem = 'missing or mismatched runtime evidence';
      }
      if (problem) errors.push(`${key}: ${problem}`);
      else rows.push(row);
    }
    arms[mode] = { matched: rows.length, errors, totals: errors.length > 0 ? null : totals(rows) };
  }
  const comparisons = [];
  const baseline = modes.includes('off') ? 'off' : 'guard_off';
  for (const candidate of modes) {
    if (candidate === baseline || !arms[baseline]) continue;
    for (const reference of candidate.startsWith('npu-') ? [baseline, 'npu'] : [baseline]) {
      comparisons.push({
        baseline: reference,
        candidate,
        ...summarize(arms[reference], arms[candidate]),
      });
    }
  }
  return { expectedPerMode: cases.length, arms, comparisons };
}
