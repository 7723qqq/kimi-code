import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, stat, unlink, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';

import { z } from 'zod';

import { DEFAULT_EDGE_GUARD_WARN_CONF, DEFAULT_NPU_FAST_HIGH } from '../src/features/completionGuard/edgeJudge';
import {
  resolveDefaultNativeEdgePathsForHost,
  startBuiltInEdgeRuntimeForHost,
  stopBuiltInEdgeRuntimeForHost,
} from '../src/features/edgeCoProcessor/edgeLifecycle';
import { sanitizeBoundaryTags } from '../src/features/edgeCoProcessor/grounding';
import { getInProcessEdgeNativeRuntime } from '../src/features/edgeCoProcessor/nativeRuntime';
import {
  calibratedRisk,
  decideRisk,
  DEFECT_QUESTION,
  defectProbability,
  isProbability,
} from '../src/features/edgeCoProcessor/riskGate';
import { redactSecretsAndBlobs } from '../src/features/returnShaping/redact';

const receipt = z.object({
  summary: z.string().trim().min(1).max(4096),
  label: z.boolean(),
  session: z.string().min(1).optional(),
  category: z.string(),
  exit_code: z.number().int().optional(),
  is_masked: z.boolean().optional(),
});
const chinese = z.object({ text: z.string().trim().min(1).max(4096), label: z.union([z.literal(0), z.literal(1)]) });

type Receipt = z.infer<typeof receipt>;
type Example = Pick<Receipt, 'summary' | 'label'>;
type Prediction = { label: boolean; probability: number };

async function rows<T>(path: string, schema: z.ZodType<T>): Promise<T[]> {
  const lines = (await readFile(path, 'utf8')).trim().split(/\r?\n/);
  return lines.map((line, i) => {
    try {
      return schema.parse(JSON.parse(line));
    } catch {
      throw new Error(`Invalid evaluation row: ${path}:${i + 1}`);
    }
  });
}

function key(row: Example): string {
  return sanitizeBoundaryTags(row.summary).trim().replaceAll(/\s+/g, ' ');
}

export function splitReceipts(test: Receipt[], pool: Receipt[], train: Receipt[]) {
  const reserved = new Set(test.map(key));
  const sessions = new Set(test.map((row) => row.session).filter((v) => v !== undefined));
  if (reserved.size !== test.length) throw new Error('Overlapping evaluation summaries');
  for (const row of train) {
    if (!row.session || sessions.has(row.session) || reserved.has(key(row))) {
      throw new Error('Training set is not isolated from evaluation');
    }
  }
  for (const row of train) {
    reserved.add(key(row));
    if (row.session) sessions.add(row.session);
  }
  const calibration = pool.filter((row) => {
    if (!row.session || sessions.has(row.session) || reserved.has(key(row))) return false;
    reserved.add(key(row));
    return true;
  });
  return { calibration, train };
}

export function fitTemperature(rows: readonly Prediction[]): number {
  const positives = rows.filter((r) => r.label).length;
  if (Math.min(positives, rows.length - positives) < 10) {
    throw new Error('Calibration requires at least 10 independent examples of each class');
  }
  let best = 1;
  let loss = Infinity;
  for (let step = 20; step <= 120; step++) {
    const temperature = step / 20;
    let sum = 0;
    for (const row of rows) {
      const p = calibratedRisk(row.probability, temperature);
      sum -= Math.log(Math.max(1e-12, row.label ? p : 1 - p));
    }
    if (sum < loss) {
      best = temperature;
      loss = sum;
    }
  }
  return best;
}

export function metrics(rows: readonly Prediction[], minimum: number) {
  if (rows.length === 0) throw new Error('Missing evaluation samples');
  let accepted = 0;
  let clean = 0;
  let fp = 0;
  let fn = 0;
  let brier = 0;
  for (const { probability, label } of rows) {
    if (!isProbability(probability)) throw new Error('Invalid risk probability');
    brier += (probability - Number(label)) ** 2;
    if (!label) clean++;
    const result = decideRisk(probability, minimum);
    if (result === undefined) continue;
    accepted++;
    if (result && !label) fp++;
    if (!result && label) fn++;
  }
  return {
    count: rows.length, accepted, abstained: rows.length - accepted, fp, fn,
    accuracyOnAccepted: accepted ? (accepted - fp - fn) / accepted : null,
    falsePositiveRate: clean ? fp / clean : null,
    brier: brier / rows.length,
  };
}

export function feedbackPool(train: Receipt[], perClass: number) {
  const unique = new Map<string, Receipt>();
  const conflicts = new Set<string>();
  for (const row of train) {
    const id = key(row);
    if (unique.has(id) && unique.get(id)?.label !== row.label) conflicts.add(id);
    unique.set(id, row);
  }
  const result: Receipt[] = [];
  for (const label of [false, true]) {
    const eligible = [...unique.values()].filter((row) => {
      if (row.label !== label || row.is_masked !== false || conflicts.has(key(row))) return false;
      if (row.exit_code === undefined || !row.summary.startsWith(`Command (exit=${row.exit_code}):`)) return false;
      if (label ? row.exit_code === 0 || row.category !== 'real_verify_error'
        : row.exit_code !== 0 || !['hard_clean_verify', 'clean_verify'].includes(row.category)) return false;
      return !redactSecretsAndBlobs(row.summary).containsRedactions &&
        !/(?:password|secret|authorization|token[=:]|cookie|api[-_]?key|@|:\/\/|[a-f0-9]{24})/i.test(row.summary);
    });
    if (eligible.length < perClass) throw new Error('Insufficient verified training receipts');
    for (let i = 0; i < perClass; i++) {
      const row = eligible[Math.floor(i * eligible.length / perClass)];
      if (row) result.push(row);
    }
  }
  return result;
}

export function selectFeedback(scored: readonly (Example & Prediction)[], perClass: number) {
  const margin = (row: Prediction) => row.label ? row.probability : 1 - row.probability;
  const paired = [false, true].map((label) => {
    const ranked = scored.filter((row) => row.label === label).toSorted((a, b) => margin(a) - margin(b));
    if (ranked.length < perClass) throw new Error('Unbalanced feedback');
    const hard = Math.ceil(perClass / 2);
    return ranked.slice(0, hard).concat(ranked.slice(ranked.length - (perClass - hard)));
  });
  const batch = paired[0]?.flatMap((row, i) => [row, paired[1]?.[i]]) ?? [];
  return batch.map((row) => {
    if (!row || !isProbability(row.probability)) throw new Error('Incomplete feedback pair');
    return { summary: sanitizeBoundaryTags(row.summary), label: row.label, verified: true };
  });
}

async function loadEvaluation(bench: string) {
  const read = (name: string) => rows(join(bench, 'train-data', 'real-eval-v2', `${name}.jsonl`), receipt);
  const zh = async (name: string) => (await rows(join(bench, 'train-data', 'bilingual-v6', `${name}.jsonl`), chinese))
    .map(({ text, label }) => ({ summary: text, label: label === 1, category: 'zh' }));
  const [balanced, ood, benign, risky, pool, training] = await Promise.all([
    read('eval_balanced_v3'), read('unseen_ood_60'), zh('zh_benign_eval_50'), zh('zh_risky_eval_15'),
    read('eval_pool_v3'), read('train_pool_v3'),
  ]);
  const test = { balanced, ood, zh: [...benign, ...risky] };
  const { calibration, train } = splitReceipts(Object.values(test).flat(), pool, training);
  return { test, calibration, train };
}

type GateMetrics = ReturnType<typeof metrics>;
type Suite = {
  raw: GateMetrics;
  adjusted: GateMetrics;
  npu: GateMetrics;
  cascade: GateMetrics;
  escalated: number;
  pairedInferenceMs: number;
};

export function regressions(before: Record<string, Suite>, after: Record<string, Suite>) {
  const findings: string[] = [];
  for (const [name, suite] of Object.entries(before)) {
    const next = after[name];
    if (!next || next.raw.count !== suite.raw.count) throw new Error(`Unpaired suite: ${name}`);
    for (const mode of ['raw', 'adjusted', 'cascade'] as const) {
      const a = suite[mode];
      const b = next[mode];
      if (b.fp > a.fp) findings.push(`${name}.${mode}.falsePositives`);
      if (b.fn > a.fn) findings.push(`${name}.${mode}.falseNegatives`);
      if (b.accepted < a.accepted) findings.push(`${name}.${mode}.coverage`);
    }
  }
  return findings;
}

const workDir = resolve(import.meta.dirname, '../../../.tmp/edge4-check');

async function evaluate(
  bench: string,
  quant: 'nvfp4' | 'q4k',
  data: Awaited<ReturnType<typeof loadEvaluation>>,
  adapter: string | undefined,
  collect: boolean,
) {
  const env = { KIMI_CODE_HOME: workDir, KIMI_CODE_EDGE_BENCH_DIR: resolve(bench), KIMI_CODE_EDGE_SPARK_QUANT: quant };
  const paths = resolveDefaultNativeEdgePathsForHost(env);
  const lora = adapter ? resolve(adapter) : paths.sparkDefaultLoraPath;
  if (!lora || !(await stat(lora)).isFile() || paths.gpuBackend !== 'spark-cuda' ||
      !paths.gpuModelPath || (await stat(paths.gpuModelPath)).isDirectory() !== (quant === 'nvfp4')) {
    throw new Error('Requested quantization or adapter unavailable');
  }
  const { test, calibration, train } = data;
  const adapterHash = createHash('sha256').update(await readFile(lora)).digest('hex');
  await mkdir(workDir, { recursive: true });
  if (!(await startBuiltInEdgeRuntimeForHost(env, {
    npuCacheDir: join(workDir, 'cache'), sparkDefaultLoraPath: lora, idleUnloadMs: 0,
  }))) throw new Error('Missing native edge prerequisites');
  try {
    const runtime = getInProcessEdgeNativeRuntime();
    if (!runtime) throw new Error('Native runtime unavailable');
    await runtime.ensureGpuStarted();
    const gpu = async (row: Example) => {
      const gate = await runtime.gpuDecideNoul(sanitizeBoundaryTags(row.summary), DEFECT_QUESTION, {
        temperatureScale: 1, debias: true,
      });
      const probability = defectProbability(gate);
      if (probability === undefined) throw new Error('Invalid native defect decision');
      return { ...row, probability };
    };
    const fit: Prediction[] = [];
    for (const row of calibration) fit.push(await gpu(row));
    const temperature = fitTemperature(fit);
    const report = {
      quant, adapterHash, calibration: fit.length, temperature,
      runtimeTemperature: runtime.guardTemperature ?? 1,
      suites: {} as Record<string, Suite>,
    };
    for (const [name, suite] of Object.entries(test)) {
      const raw: Prediction[] = [];
      const adjusted: Prediction[] = [];
      const npu: Prediction[] = [];
      const cascade: Prediction[] = [];
      const started = performance.now();
      let escalated = 0;
      for (const row of suite) {
        const risk = await runtime.risk(row.summary);
        if (!isProbability(risk?.riskProb)) throw new Error('NPU risk unavailable');
        const { probability, label } = await gpu(row);
        const scaled = calibratedRisk(probability, temperature);
        raw.push({ label, probability });
        adjusted.push({ label, probability: scaled });
        npu.push({ label, probability: risk.riskProb });
        const fast = decideRisk(risk.riskProb, DEFAULT_NPU_FAST_HIGH);
        if (fast === undefined) escalated++;
        cascade.push({ label, probability: fast === undefined ? scaled : risk.riskProb });
      }
      report.suites[name] = {
        raw: metrics(raw, 0.5), adjusted: metrics(adjusted, DEFAULT_EDGE_GUARD_WARN_CONF),
        npu: metrics(npu, 0.5), cascade: metrics(cascade, DEFAULT_EDGE_GUARD_WARN_CONF),
        escalated, pairedInferenceMs: Math.round(performance.now() - started),
      };
    }
    const scored = [];
    if (collect) {
      for (const row of feedbackPool(train, 64)) scored.push(await gpu(row));
    }
    return {
      report,
      batch: collect ? selectFeedback(scored, 32) : [],
      corrections: scored.filter((r) => (r.probability > 0.5) !== r.label).length,
    };
  } finally {
    await stopBuiltInEdgeRuntimeForHost();
  }
}

async function main() {
  const { values } = parseArgs({ options: {
    bench: { type: 'string' }, quant: { type: 'string' }, lora: { type: 'string' },
    feedback: { type: 'string' }, report: { type: 'string' }, train: { type: 'string' },
  } });
  const { bench, quant, train, feedback, lora } = values;
  if (!bench || (quant !== 'nvfp4' && quant !== 'q4k') || (train && feedback) ||
      [train, feedback, lora, values.report].some((path) => path?.trim() === '')) {
    throw new Error('Usage: --bench DIR --quant q4k|nvfp4 [--lora GGUF] [--report NEW.json] [--feedback NEW.jsonl | --train NEW.gguf]');
  }
  const data = await loadEvaluation(bench);
  const collect = train !== undefined || feedback !== undefined;
  const baseline = await evaluate(bench, quant, data, lora, collect);
  const result: Record<string, unknown> = { baseline: baseline.report };
  if (collect) {
    const input = feedback ?? join(workDir, `verified-${process.pid}.jsonl`);
    const lines = baseline.batch.map((row) => JSON.stringify(row)).join('\n') + '\n';
    await writeFile(input, lines, { flag: 'wx', mode: 0o600 });
    result['feedbackRows'] = baseline.batch.length;
    result['probeErrors'] = baseline.corrections;
    if (train) {
      const crate = resolve(import.meta.dirname, '../../../rust/spark-cuda');
      try {
        execFileSync('cargo', [
          'run', '--release', '--frozen', '--manifest-path', join(crate, 'Cargo.toml'),
          '--bin', 'train_core_unified', '--', '--feedback', input, '--bench-dir', resolve(bench),
          '--output', resolve(train), ...(lora ? ['--init-lora', resolve(lora)] : []),
        ], { stdio: ['ignore', 2, 2] });
      } finally {
        await unlink(input);
      }
      const candidate = await evaluate(bench, quant, data, train, false);
      result['candidate'] = candidate.report;
      result['regressions'] = regressions(baseline.report.suites, candidate.report.suites);
    }
  }
  const json = `${JSON.stringify(result)}\n`;
  if (values.report) await writeFile(values.report, json, { flag: 'wx' });
  process.stdout.write(json);
}

if (import.meta.main) await main();
