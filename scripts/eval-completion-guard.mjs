import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

import {
  exportPreferencePairs,
  preferencePairsToJsonl,
} from '../packages/agent-core-v2/src/features/completionGuard/dataset';
import {
  computeGuardEvalReport,
  formatGuardEvalReport,
  parseAuditJsonl,
} from '../packages/agent-core-v2/src/features/completionGuard/evalMetrics';

function expandHome(rawPath) {
  if (rawPath === '~') return homedir();
  if (rawPath.startsWith('~/') || rawPath.startsWith('~\\')) {
    return join(homedir(), rawPath.slice(2));
  }
  return resolve(rawPath);
}

function printUsage() {
  console.error(
    [
      'Usage: bun scripts/eval-completion-guard.mjs <audit.jsonl> [options]',
      'Options:',
      '  --compare <baseline.jsonl>  Compare metrics against a baseline audit log',
      '  --export-pairs <out.jsonl>  Export SFT/DPO preference pairs to JSONL',
      '  --min-reward <number>       Minimum reward filter when exporting pairs',
      '  --all-pairs                 Include pairs without a follow-up tool call',
      '  --json                      Output full report as JSON',
    ].join('\n'),
  );
}

function parseArgs(argv) {
  const opts = {
    input: undefined,
    compare: undefined,
    exportPairs: undefined,
    minReward: undefined,
    allPairs: false,
    json: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      printUsage();
      process.exit(0);
    } else if (arg === '--json') {
      opts.json = true;
    } else if (arg === '--all-pairs') {
      opts.allPairs = true;
    } else if (arg === '--compare') {
      opts.compare = argv[i + 1];
      i += 1;
    } else if (arg === '--export-pairs') {
      opts.exportPairs = argv[i + 1];
      i += 1;
    } else if (arg === '--min-reward') {
      const parsed = Number(argv[i + 1]);
      if (!Number.isFinite(parsed)) {
        throw new Error(`Invalid --min-reward value: ${argv[i + 1]}`);
      }
      opts.minReward = parsed;
      i += 1;
    } else if (!arg.startsWith('-') && opts.input === undefined) {
      opts.input = arg;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return opts;
}

function fmtDeltaPct(nextVal, baseVal) {
  if (nextVal === undefined || baseVal === undefined) return 'n/a';
  const diff = (nextVal - baseVal) * 100;
  const sign = diff >= 0 ? '+' : '';
  return `${sign}${diff.toFixed(1)}pp`;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.input === undefined) {
    printUsage();
    process.exit(1);
  }

  const inputPath = expandHome(opts.input);
  const raw = await readFile(inputPath, 'utf8');
  const events = parseAuditJsonl(raw);
  const report = computeGuardEvalReport(events);

  let baselineReport;
  if (opts.compare !== undefined) {
    const baselineRaw = await readFile(expandHome(opts.compare), 'utf8');
    baselineReport = computeGuardEvalReport(parseAuditJsonl(baselineRaw));
  }

  if (opts.exportPairs !== undefined) {
    const pairs = exportPreferencePairs(events, {
      requireToolCall: !opts.allPairs,
      minReward: opts.minReward,
    });
    const outPath = expandHome(opts.exportPairs);
    await mkdir(dirname(outPath), { recursive: true });
    await writeFile(outPath, `${preferencePairsToJsonl(pairs)}${pairs.length > 0 ? '\n' : ''}`, 'utf8');
    console.error(`Exported ${pairs.length} preference pairs -> ${outPath}`);
  }

  if (opts.json) {
    console.log(
      JSON.stringify(
        baselineReport === undefined ? report : { current: report, baseline: baselineReport },
        null,
        2,
      ),
    );
    return;
  }

  console.log(formatGuardEvalReport(report));
  if (baselineReport !== undefined) {
    console.log('');
    console.log('Delta vs Baseline:');
    console.log(`- Clean Solve Rate: ${fmtDeltaPct(report.cleanSolveRate, baselineReport.cleanSolveRate)}`);
    console.log(`- Overall Solve Rate: ${fmtDeltaPct(report.overallSolveRate, baselineReport.overallSolveRate)}`);
    console.log(`- 3-Step Recovery Rate: ${fmtDeltaPct(report.recoveryRate3Step, baselineReport.recoveryRate3Step)}`);
    console.log(`- Breaker Escalation Rate: ${fmtDeltaPct(report.breakerEscalationRate, baselineReport.breakerEscalationRate)}`);
    console.log(
      `- KV Cache Retention: ${fmtDeltaPct(report.avgCacheRetentionRatio, baselineReport.avgCacheRetentionRatio)}`,
    );
  }
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(1);
});
