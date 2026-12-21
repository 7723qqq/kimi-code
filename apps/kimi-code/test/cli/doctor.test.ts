import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { mkdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import { getFeatureRecipes } from '@moonshot-ai/agent-core-v2/features/featureRegistry';
import { Command } from 'commander';

import { handleDoctor, registerDoctorCommand, type DoctorDeps } from '#/cli/sub/doctor';
import { restoreEnvs } from '#test/helpers/stubs';

let dir: string;

beforeEach(async () => {
  dir = join(tmpdir(), `kimi-doctor-${Date.now()}-${Math.random().toString(36).slice(2)}`);
  await mkdir(dir, { recursive: true });
});

afterEach(async () => {
  restoreEnvs();
  await rm(dir, { recursive: true, force: true });
});

function makeDeps(): {
  deps: DoctorDeps;
  stdout: string[];
  stderr: string[];
  exitCodes: number[];
} {
  const stdout: string[] = [];
  const stderr: string[] = [];
  const exitCodes: number[] = [];
  return {
    deps: {
      cwd: () => dir,
      defaultConfigPath: () => join(dir, 'config.toml'),
      defaultTuiConfigPath: () => join(dir, 'tui.toml'),
      stdout: { write: (chunk) => stdout.push(chunk) > 0 },
      stderr: { write: (chunk) => stderr.push(chunk) > 0 },
      exit: (code) => {
        exitCodes.push(code);
        throw new Error(`exit ${String(code)}`);
      },
    },
    stdout,
    stderr,
    exitCodes,
  };
}

async function writeValidConfig(path = join(dir, 'config.toml')): Promise<void> {
  await writeFile(
    path,
    `
[providers.kimi]
type = "kimi"
base_url = "https://api.example.com/v1"
api_key = "YOUR_API_KEY"

[models.kimi]
provider = "kimi"
model = "kimi"
max_context_size = 262144
`,
    'utf-8',
  );
}

async function writeValidTuiConfig(path = join(dir, 'tui.toml')): Promise<void> {
  await writeFile(
    path,
    `
theme = "dark"

[editor]
command = "code --wait"

[notifications]
enabled = true
notification_condition = "unfocused"

[upgrade]
auto_install = true
`,
    'utf-8',
  );
}

describe('kimi doctor', () => {
  it('skips missing default config files without failing', async () => {
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, {});

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    const out = stdout.join('');
    expect(out).toContain('SKIP config.toml');
    expect(out).toContain('SKIP tui.toml');
    expect(out).toContain('built-in defaults will apply');
  });

  it('keeps v2 validation for a valid config', async () => {
    const configPath = join(dir, 'config.toml');
    await writeFile(
      configPath,
      `
default_model = "kimi"

[providers.kimi]
type = "kimi"
base_url = "https://api.example.com/v1"
api_key = "YOUR_API_KEY"

[models.kimi]
provider = "kimi"
model = "kimi"
protocol = "openai"
max_context_size = 262144
`,
      'utf-8',
    );
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    expect(stdout.join('')).toContain(`OK config.toml  ${configPath}`);
  });

  it('reports schema-invalid sections', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
[models.kimi]
provider = "kimi"
model = "kimi"
max_context_size = "large"
`,
      'utf-8',
    );
    const { deps, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(1);
    const err = stderr.join('');
    expect(err).toContain('Validation issues:');
    expect(err).toContain('models.kimi.max_context_size:');
  });

  it('checks only config.toml when the config target is selected', async () => {
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    const out = stdout.join('');
    expect(out).toContain('SKIP config.toml');
    expect(out).not.toContain('tui.toml');
  });

  it('checks only tui.toml when the tui target is selected', async () => {
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'tui' });

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    const out = stdout.join('');
    expect(out).toContain('SKIP tui.toml');
    expect(out).not.toContain('config.toml');
  });

  it('treats a missing explicit target path as an error', async () => {
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config', path: './missing.toml' });

    expect(code).toBe(1);
    expect(stdout.join('')).toBe('');
    const err = stderr.join('');
    expect(err).toContain('Kimi doctor found 1 issue.');
    expect(err).toContain(`ERROR config.toml  ${resolve(dir, 'missing.toml')}`);
    expect(err).toContain('File does not exist.');
    expect(err).not.toContain('tui.toml');
  });

  it('checks a valid explicit config path routed through commander', async () => {
    const configPath = join(dir, 'candidate-config.toml');
    await writeValidConfig(configPath);
    const { deps, stdout, stderr, exitCodes } = makeDeps();
    const program = new Command('kimi');
    registerDoctorCommand(program, deps);

    await program.parseAsync(['node', 'kimi', 'doctor', 'config', './candidate-config.toml']);

    expect(exitCodes).toEqual([]);
    expect(stderr.join('')).toBe('');
    const out = stdout.join('');
    expect(out).toContain(`OK config.toml  ${configPath}`);
    expect(out).not.toContain('tui.toml');
    expect(out).toContain('All checked config files are valid.');
  });

  it('does not resolve the default config path when an explicit config path is provided', async () => {
    const configPath = join(dir, 'candidate-config.toml');
    await writeValidConfig(configPath);
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(
      {
        ...deps,
        defaultConfigPath: () => {
          throw new Error('default config path should not be resolved');
        },
      },
      { target: 'config', path: './candidate-config.toml' },
    );

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    expect(stdout.join('')).toContain(`OK config.toml  ${configPath}`);
  });

  it('checks a valid explicit tui path routed through commander', async () => {
    const tuiConfigPath = join(dir, 'candidate-tui.toml');
    await writeValidTuiConfig(tuiConfigPath);
    const { deps, stdout, stderr, exitCodes } = makeDeps();
    const program = new Command('kimi');
    registerDoctorCommand(program, deps);

    await program.parseAsync(['node', 'kimi', 'doctor', 'tui', './candidate-tui.toml']);

    expect(exitCodes).toEqual([]);
    expect(stderr.join('')).toBe('');
    const out = stdout.join('');
    expect(out).toContain(`OK tui.toml     ${tuiConfigPath}`);
    expect(out).not.toContain('config.toml');
    expect(out).toContain('All checked config files are valid.');
  });

  it('aggregates config.toml and tui.toml parse errors', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
[providers.kimi]
type = "kimi"

[models.kimi]
provider = "kimi"
model = "kimi"
max_context_size = 0
`,
      'utf-8',
    );
    await writeFile(join(dir, 'tui.toml'), 'editor = 123\n', 'utf-8');
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, {});

    expect(code).toBe(1);
    expect(stdout.join('')).toBe('');
    const err = stderr.join('');
    expect(err).toContain('Kimi doctor found 2 issues.');
    expect(err).toContain(`ERROR config.toml  ${join(dir, 'config.toml')}`);
    expect(err).toContain('max_context_size');
    expect(err).toContain(`ERROR tui.toml     ${join(dir, 'tui.toml')}`);
    expect(err).toContain('editor');
  });

  it('formats Zod validation issues with field paths for tui.toml', async () => {
    await writeFile(
      join(dir, 'tui.toml'),
      `
editor = 123

[notifications]
enabled = "yes"
`,
      'utf-8',
    );
    const { deps, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'tui' });

    expect(code).toBe(1);
    const err = stderr.join('');
    expect(err).toContain('Validation issues:');
    expect(err).toContain('editor:');
    expect(err).toContain('notifications.enabled:');
  });

  it('formats wrapped Zod validation issues with TOML-style field paths for config.toml', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
[providers.kimi]
type = "kimi"

[models.kimi]
provider = "kimi"
model = "kimi"
max_context_size = "large"
`,
      'utf-8',
    );
    const { deps, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(1);
    const err = stderr.join('');
    expect(err).toContain('Validation issues:');
    expect(err).toContain('models.kimi.max_context_size:');
  });
});

describe('kimi doctor (default v2 config validation)', () => {
  afterEach(() => {
    delete process.env['KIMI_LOOP_MAX_RETRIES_PER_STEP'];
    delete process.env['KIMI_LOOP_MAX_ATTEMPTS_PER_STEP'];
  });

  it('accepts a config valid for the v2 engine, including schema-less keys', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
default_model = "kimi"

[providers.kimi]
type = "kimi"
base_url = "https://api.example.com/v1"
api_key = "YOUR_API_KEY"

[models.kimi]
provider = "kimi"
model = "kimi"
max_context_size = 262144
`,
      'utf-8',
    );
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    expect(stdout.join('')).toContain(`OK config.toml  ${join(dir, 'config.toml')}`);
  });

  it('validates config.toml without loading the agent engine', async () => {
    await writeValidConfig();
    const { deps } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(getFeatureRecipes()).toEqual([]);
  });

  it('reports schema-invalid sections with TOML-style field paths', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
[models.kimi]
provider = "kimi"
model = "kimi"
max_context_size = "large"
`,
      'utf-8',
    );
    const { deps, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(1);
    const err = stderr.join('');
    expect(err).toContain('Validation issues:');
    expect(err).toContain('models.kimi.max_context_size:');
  });

  it('warns about unknown top-level keys without failing', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
[providrs.kimi]
type = "kimi"
`,
      'utf-8',
    );
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    const out = stdout.join('');
    expect(out).toContain(`OK config.toml  ${join(dir, 'config.toml')}`);
    expect(out).toContain('Unknown top-level key ignored by the v2 engine: providrs.');
  });

  it('reports TOML syntax errors with line and column', async () => {
    await writeFile(join(dir, 'config.toml'), '[providers.kimi\ntype = "kimi"\n', 'utf-8');
    const { deps, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(1);
    const err = stderr.join('');
    expect(err).toContain('Invalid TOML in');
    expect(err).toMatch(/\(line \d+, column \d+\)/);
  });

  it('warns about deprecated config keys without failing', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
[loop_control]
max_retries_per_step = 3
`,
      'utf-8',
    );
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    const out = stdout.join('');
    expect(out).toContain(`OK config.toml  ${join(dir, 'config.toml')}`);
    expect(out).toContain("'max_retries_per_step' is deprecated");
    expect(out).toContain("rename it to 'max_attempts_per_step'");
  });

  it('warns about a deprecated env var that supplies a value', async () => {
    await writeFile(join(dir, 'config.toml'), '[loop_control]\n', 'utf-8');
    process.env['KIMI_LOOP_MAX_RETRIES_PER_STEP'] = '5';
    const { deps, stdout, stderr } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    expect(stdout.join('')).toContain(
      'Environment variable KIMI_LOOP_MAX_RETRIES_PER_STEP is deprecated; use KIMI_LOOP_MAX_ATTEMPTS_PER_STEP instead.',
    );
  });

  it('does not warn about the deprecated env var when the primary one is set', async () => {
    await writeFile(join(dir, 'config.toml'), '[loop_control]\n', 'utf-8');
    process.env['KIMI_LOOP_MAX_RETRIES_PER_STEP'] = '5';
    process.env['KIMI_LOOP_MAX_ATTEMPTS_PER_STEP'] = '5';
    const { deps, stdout } = makeDeps();

    const code = await handleDoctor(deps, { target: 'config' });

    expect(code).toBe(0);
    expect(stdout.join('')).not.toContain('KIMI_LOOP_MAX_RETRIES_PER_STEP');
  });

  it('validates [completion_guard] in config.toml without unknown-key warnings', async () => {
    await writeFile(
      join(dir, 'config.toml'),
      `
[completion_guard]
enabled = true
mode = "prefill_thinking"
inject_host_verify_result = true
proactive_checkpoints = true
max_attempts_per_item = 3
rehydrate_after_compaction = true
`,
      'utf-8',
    );
    const { deps, stdout, stderr } = makeDeps();
    const code = await handleDoctor(deps, { target: 'config' });
    expect(code).toBe(0);
    expect(stderr.join('')).toBe('');
    expect(stdout.join('')).not.toContain('completion_guard');

    await writeFile(
      join(dir, 'config.toml'),
      '[completion_guard]\nenabled = true\nmode = "bogus_mode"\n',
      'utf-8',
    );
    const bad = makeDeps();
    const badCode = await handleDoctor(bad.deps, { target: 'config' });
    expect(badCode).toBe(1);
    expect(bad.stderr.join('')).toContain('completion_guard.mode');
  });

  it('reports persisted state, audit metrics, and exports DPO dataset via doctor guard', async () => {
    const auditLog = join(dir, 'audit.jsonl');
    const stateFile = join(dir, 'guard-state.json');
    const datasetOut = join(dir, 'pairs.jsonl');
    const configPath = join(dir, 'config.toml');
    const norm = (p: string) => p.replaceAll('\\', '/');

    await writeFile(
      configPath,
      `
[completion_guard]
enabled = true
mode = "prefill_thinking"
audit_log = "${norm(auditLog)}"
state_file = "${norm(stateFile)}"
`,
      'utf-8',
    );
    await writeFile(
      stateFile,
      JSON.stringify({
        version: 1,
        updatedAt: '2026-12-19T06:00:00Z',
        downgradedModels: [],
        prefillDisabledModels: ['foo:bar'],
        ledgerByScope: {
          'main::/repo': {
            items: [{ id: 'mod_a', label: 'mod_a', status: 'done', attempts: 1 }],
            activeItemId: undefined,
            remainingCount: 0,
            unverifiedFiles: [],
            unverifiedLines: 0,
            lastVerifyExit: 0,
            lastGoalObjective: undefined,
            updatedAt: '2026-12-19T06:00:00Z',
          },
        },
        modelStatsByKey: {
          'minimax-cn-coding-plan:DeepSeek-Flash': {
            samples: 4,
            hallucinatedPassRate: 0.25,
            blindWriteFailRate: 0,
            prefillDriftRate: 0,
            stallRate: 0,
            lastUpdatedAt: '2026-12-19T06:00:00Z',
          },
        },
        verifiedRecipesByScope: {
          'main::/repo': [
            {
              id: 'rec_1',
              scopeKey: 'main::/repo',
              errorSig: 'NameError EXPIRY_MARGIN_MS',
              hint: 'Define EXPIRY_MARGIN_MS',
              confirmedCount: 2,
              updatedAt: '2026-12-19T06:00:00Z',
            },
          ],
        },
      }),
      'utf-8',
    );
    await writeFile(
      auditLog,
      [
        JSON.stringify({
          ts: '2026-12-19T06:00:00Z',
          agentId: 'main',
          turnId: 1,
          step: 1,
          provider: 'minimax-cn-coding-plan',
          model: 'DeepSeek-Flash',
          mode: 'prefill_thinking',
          kind: 'intercept_continue',
          violations: ['unverified_edits'],
          hostVerifyInjected: true,
          originalThinkingTail: 'good enough',
          injectedThinking: 'fix ttl_cache.py:4 directly',
          remainingBefore: 2,
        }),
        JSON.stringify({
          ts: '2026-12-19T06:00:02Z',
          agentId: 'main',
          turnId: 1,
          step: 2,
          provider: 'minimax-cn-coding-plan',
          model: 'DeepSeek-Flash',
          mode: 'prefill_thinking',
          kind: 'followup_step',
          nextTools: ['Write'],
        }),
        JSON.stringify({
          ts: '2026-12-19T06:00:05Z',
          agentId: 'main',
          turnId: 1,
          step: 4,
          provider: 'minimax-cn-coding-plan',
          model: 'DeepSeek-Flash',
          mode: 'prefill_thinking',
          kind: 'allow_done',
          remainingAfter: 0,
        }),
      ].join('\n'),
      'utf-8',
    );

    const { deps, stdout, stderr } = makeDeps();
    const program = new Command();
    registerDoctorCommand(program, deps);
    await program.parseAsync([
      'node',
      'kimi',
      'doctor',
      'guard',
      configPath,
      '--export-dataset',
      datasetOut,
      '--json',
    ]);
    expect(stderr.join('')).toBe('');
    const report = JSON.parse(stdout.join('')) as {
      enabled: boolean;
      mode: string;
      prefillDisabledModels: string[];
      datasetPairCount: number;
      avgRewardDeltaRemaining: number;
      verifiedRecipeCount: number;
      modelStats: Record<string, { samples: number; hallucinatedPassRate: number }>;
      exportedDatasetPath: string;
      ledgers: { scope: string; done: number }[];
    };
    expect(report.enabled).toBe(true);
    expect(report.mode).toBe('prefill_thinking');
    expect(report.prefillDisabledModels).toEqual(['foo:bar']);
    expect(report.ledgers[0]?.done).toBe(1);
    expect(report.verifiedRecipeCount).toBe(1);
    expect(report.modelStats['minimax-cn-coding-plan:DeepSeek-Flash']?.samples).toBe(4);
    expect(report.datasetPairCount).toBe(1);
    expect(report.avgRewardDeltaRemaining).toBe(1);
    expect(report.exportedDatasetPath).toBe(resolve(datasetOut));
  });
});
