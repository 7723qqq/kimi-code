import { afterEach, describe, expect, it } from 'bun:test';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import {
  configToTomlData,
  parseConfigString,
  readConfigFileForUpdate,
  writeConfigFile,
} from '#/config/index';
import { KimiConfigSchema } from '#/config/schema';
import { createKimiConfigRpc, loadRuntimeConfigSafe } from '#/index';
import { KIMI_CONFIG_DOMAINS, resolvedConfigToKimiConfig } from '#/v2/config-mapper';

const toPosix = (p: string): string => p.replaceAll('\\', '/');


const tempDirs: string[] = [];

afterEach(async () => {
  for (const dir of tempDirs.splice(0)) {
    await rm(dir, { recursive: true, force: true });
  }
});

async function makeTempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), 'kimi-sdk-config-'));
  tempDirs.push(dir);
  return dir;
}

describe('SDK config TOML', () => {
  it('resolves config paths through the config RPC wrapper', async () => {
    const dir = await makeTempDir();
    const rpc = createKimiConfigRpc();

    await expect(rpc.resolveConfigPath({ homeDir: dir })).resolves.toBe(
      toPosix(join(dir, 'config.toml')),
    );
  });

  it('returns structured validation issues through the config RPC wrapper', async () => {
    const rpc = createKimiConfigRpc();

    await expect(
      rpc.validateConfigToml({
        text: `
[providers.kimi]
type = "kimi"

[models.kimi]
provider = "kimi"
model = "kimi"
max_context_size = "large"
`,
        filePath: 'broken.toml',
      }),
    ).rejects.toMatchObject({
      details: {
        validationIssues: [
          {
            path: ['models', 'kimi', 'maxContextSize'],
          },
        ],
      },
    });
  });

  it('reads [permission] dangerous_command_guard and writes a change back to config.toml', async () => {
    const dir = await makeTempDir();
    const file = join(dir, 'config.toml');
    await writeFile(file, '[permission]\ndangerous_command_guard = false\n');

    const { config, fileWarnings } = loadRuntimeConfigSafe(file, {});
    expect(fileWarnings).toEqual([]);
    expect(config.permission).toEqual({ dangerousCommandGuard: false });

    await writeConfigFile(file, {
      ...config,
      permission: { ...config.permission, dangerousCommandGuard: true },
    });
    expect(await readFile(file, 'utf-8')).toBe('[permission]\ndangerous_command_guard = true\n');
  });

  it('rejects a non-boolean [permission] dangerous_command_guard the way the engine does', async () => {
    const dir = await makeTempDir();
    const file = join(dir, 'config.toml');
    const text = [
      '[permission]',
      'dangerous_command_guard = "false"',
      '',
      '[[permission.rules]]',
      'decision = "deny"',
      'pattern = "Bash(rm *)"',
      '',
    ].join('\n');
    await writeFile(file, text);

    await expect(createKimiConfigRpc().validateConfigToml({ text })).rejects.toMatchObject({
      details: { validationIssues: [{ path: ['permission', 'dangerousCommandGuard'] }] },
    });
    const { config, fileWarnings } = loadRuntimeConfigSafe(file, {});
    expect(config.permission).toBeUndefined();
    expect(fileWarnings).toEqual([
      `Ignored invalid config in ${file}: permission. Run \`kimi doctor\` for details.`,
    ]);
  });

  it.each([
    ['a hook on an event added after the SDK schema', '[[hooks]]\nevent = "TurnStarted"\ncommand = "echo hi"\n'],
    [
      'a model on the google-genai protocol',
      '[providers.g]\ntype = "openai"\n\n[models.g]\nprovider = "g"\nmodel = "gm"\nmax_context_size = 1000\nprotocol = "google-genai"\n',
    ],
  ])('accepts %s the way the engine does and writes it back unchanged', async (_name, text) => {
    const dir = await makeTempDir();
    const file = join(dir, 'config.toml');
    await writeFile(file, text);

    expect(loadRuntimeConfigSafe(file, {}).fileWarnings).toEqual([]);
    await writeConfigFile(file, readConfigFileForUpdate(file));
    expect(await readFile(file, 'utf-8')).toBe(text);
  });

  it('reads [loop_control] with the engine field names and leaves deprecated keys alone on write', async () => {
    const dir = await makeTempDir();
    const file = join(dir, 'config.toml');
    const text =
      '[loop_control]\nmax_attempts_per_step = 5\nmax_retries_per_step = 2\nmax_steps_per_run = 42\n';
    await writeFile(file, text);

    expect(loadRuntimeConfigSafe(file, {}).config.loopControl).toEqual({ maxAttemptsPerStep: 5 });
    await writeConfigFile(file, readConfigFileForUpdate(file));
    expect(await readFile(file, 'utf-8')).toBe(text);
  });

  it('round-trips exclusive compaction triggers alongside other loop settings', async () => {
    const dir = await makeTempDir();
    const file = join(dir, 'config.toml');
    const text = '[loop_control]\ncompaction_trigger_mode = "turns"\ncompaction_trigger_turns = 37\ncompaction_trigger_ratio = 0.7\nmax_steps_per_turn = 11\n';
    await writeFile(file, text);
    const config = readConfigFileForUpdate(file);
    expect(config.loopControl).toEqual({
      compactionTriggerMode: 'turns',
      compactionTriggerTurns: 37,
      compactionTriggerRatio: 0.7,
      maxStepsPerTurn: 11,
    });
    await writeConfigFile(file, {
      ...config,
      loopControl: { ...config.loopControl, compactionTriggerMode: 'tokens' },
    });
    expect(loadRuntimeConfigSafe(file, {}).config.loopControl).toEqual({
      ...config.loopControl,
      compactionTriggerMode: 'tokens',
    });
  });

  it('rejects an invalid [loop_control] max_attempts_per_step the way the engine does', async () => {
    const dir = await makeTempDir();
    const file = join(dir, 'config.toml');
    const text = '[loop_control]\nmax_attempts_per_step = -1\n';
    await writeFile(file, text);

    const validation = await createKimiConfigRpc()
      .validateConfigToml({ text })
      .then(
        () => undefined,
        (error: unknown) => error,
      );
    expect(validation).toMatchObject({
      details: { validationIssues: [{ path: ['loopControl', 'maxAttemptsPerStep'] }] },
    });
    const { config, fileWarnings } = loadRuntimeConfigSafe(file, {});
    expect(config.loopControl).toBeUndefined();
    expect(fileWarnings).toEqual([
      `Ignored invalid config in ${file}: loop_control. Run \`kimi doctor\` for details.`,
    ]);
  });

  it('round-trips provider compression settings and reports an invalid reply limit', async () => {
    const text = `[providers.example]
type = "openai_responses"
max_model_turns = 100
compact_turn_ratio = 0.75
compaction_mode = "responses"
compaction_metadata = true`;
    const rpc = createKimiConfigRpc();
    await expect(rpc.validateConfigToml({ text })).resolves.toBeUndefined();
    const config = parseConfigString(text);
    expect(config.providers['example']).toMatchObject({
      maxModelTurns: 100, compactTurnRatio: 0.75, compactionMode: 'responses', compactionMetadata: true,
    });
    expect(configToTomlData(config)).toMatchObject({ providers: { example: {
      max_model_turns: 100, compact_turn_ratio: 0.75, compaction_mode: 'responses', compaction_metadata: true,
    } } });
    await expect(rpc.validateConfigToml({ text: text.replace('100', '0') })).rejects.toMatchObject({
      details: { validationIssues: [{ path: ['providers', 'example', 'maxModelTurns'] }] },
    });
  });

  it('parses a provider api_key_env into camelCase apiKeyEnv', async () => {
    const rpc = createKimiConfigRpc();
    const text = `
[providers.acme]
type = "openai"
api_key_env = "ACME_API_KEY"

[providers.bedrock]
type = "bedrock"

[providers.bedrock.env]
AWS_REGION = "us-east-1"

[models."bedrock/kimi"]
provider = "bedrock"
model = "global.moonshotai.kimi-k3"
protocol = "openai"
max_context_size = 1000000
`;

    await expect(rpc.validateConfigToml({ text })).resolves.toBeUndefined();
    const config = parseConfigString(text);
    expect(config.providers['acme']?.apiKeyEnv).toBe('ACME_API_KEY');
    expect(config.providers['bedrock']).toMatchObject({
      type: 'bedrock',
      env: { AWS_REGION: 'us-east-1' },
    });
    expect(config.models?.['bedrock/kimi']?.protocol).toBe('openai');
  });

  it('normalizes flat [experimental] keys into profile buckets for legacy keys', () => {
    const config = parseConfigString('[experimental]\nnotify_user = true\nwait_for = true\n');
    expect(config.experimental).toEqual({
      cli: { notify_user: true, wait_for: true },
      desktop: { notify_user: true, wait_for: true },
    });
  });

  it('lets an explicit [experimental.desktop] bucket win over the flat key', () => {
    const config = parseConfigString(
      '[experimental]\nwait_for = true\n\n[experimental.desktop]\nwait_for = false\n',
    );
    expect(config.experimental).toEqual({
      cli: { wait_for: true },
      desktop: { wait_for: false },
    });
  });

  it('keeps a valid [environments] section through parseConfigString', () => {
    const text = `
[environments.dev-box]
type = "ssh"
host = "dev-box"
defaultCwd = "/remote/dev"

[environments.sandbox]
command = "bwrap"
args = ["--unshare-all"]
env = { SANDBOX_TOKEN = "x" }
`;
    const config = parseConfigString(text);
    expect(config.environments?.['dev-box']).toEqual({
      type: 'ssh',
      host: 'dev-box',
      defaultCwd: '/remote/dev',
    });
    expect(config.environments?.['sandbox']).toEqual({
      command: 'bwrap',
      args: ['--unshare-all'],
      env: { SANDBOX_TOKEN: 'x' },
    });
  });

  it('preserves underscored environment ids and camel-cases entry fields', () => {
    const text = `
[environments]
default = "dev_box"

[environments.dev_box]
type = "ssh"
host = "dev-box"
default_cwd = "/remote/dev"
remote_bin = "~/.kimi-code/bin/kimi"
`;
    const config = parseConfigString(text);
    expect(config.environments?.default).toBe('dev_box');
    expect(config.environments?.['dev_box']).toEqual({
      type: 'ssh',
      host: 'dev-box',
      defaultCwd: '/remote/dev',
      remoteBin: '~/.kimi-code/bin/kimi',
    });
  });

  it('preserves and removes model upgrade metadata', () => {
    const config = parseConfigString(`
[models."acme/current"]
provider = "acme"
model = "current"
max_context_size = 131072

[models."acme/current".upgrade]
model = "next"
migration_markdown = "Use {model_to}"
retirement_at = "2030-01-01T00:00:00Z"
`);

    expect(config.models?.['acme/current']?.upgrade).toEqual({
      model: 'next',
      migrationMarkdown: 'Use {model_to}',
      retirementAt: '2030-01-01T00:00:00Z',
    });

    const rawModels = configToTomlData(config)['models'] as Record<
      string,
      { upgrade?: Record<string, unknown> }
    >;
    expect(rawModels['acme/current']?.upgrade).toEqual({
      model: 'next',
      migration_markdown: 'Use {model_to}',
      retirement_at: '2030-01-01T00:00:00Z',
    });

    const current = config.models?.['acme/current'];
    if (current === undefined) throw new Error('missing test model');
    current.upgrade = { model: 'next', migrationMarkdown: 'Use {model_to}' };
    const withoutRetirement = configToTomlData(config)['models'] as Record<
      string,
      { upgrade?: Record<string, unknown> }
    >;
    expect(withoutRetirement['acme/current']?.upgrade).toEqual({
      model: 'next',
      migration_markdown: 'Use {model_to}',
    });

    delete current.upgrade;
    const withoutUpgrade = configToTomlData(config)['models'] as Record<
      string,
      { upgrade?: Record<string, unknown> }
    >;
    expect(withoutUpgrade['acme/current']).not.toHaveProperty('upgrade');
  });

  it('preserves and removes provider search_url and feedback_url', () => {
    const config = parseConfigString(`
[providers.acme]
type = "kimi"
base_url = "https://registry.example.test/v1"
api_key = "YOUR_API_KEY"
search_url = "https://registry.example.test/v1/search"
feedback_url = "https://registry.example.test/v1/feedback"
`);

    expect(config.providers['acme']).toMatchObject({
      searchUrl: 'https://registry.example.test/v1/search',
      feedbackUrl: 'https://registry.example.test/v1/feedback',
    });

    config.providers['acme'] = {
      type: 'kimi',
      baseUrl: 'https://registry.example.test/v1',
      apiKey: 'YOUR_API_KEY',
      searchUrl: 'https://registry.example.test/v1/search',
    };
    const updatedProviders = configToTomlData(config)['providers'] as Record<
      string,
      Record<string, unknown>
    >;
    expect(updatedProviders['acme']).toMatchObject({
      search_url: 'https://registry.example.test/v1/search',
    });
    expect(updatedProviders['acme']).not.toHaveProperty('feedback_url');
  });

  it('keeps a provider display_name when reading and writing the config', () => {
    const config = parseConfigString(`
[providers.acme]
type = "openai"
display_name = "Acme Gateway"
base_url = "https://api.example.test/v1"
`);

    expect(config.providers['acme']?.displayName).toBe('Acme Gateway');
    const providers = configToTomlData(config)['providers'] as Record<string, Record<string, unknown>>;
    expect(providers['acme']?.['display_name']).toBe('Acme Gateway');
  });

  it('reads and writes [auto_review] settings', () => {
    const config = parseConfigString(`
[auto_review]
model = "acme/reviewer"
effort = "low"
timeout_ms = 20000
`);

    expect(config.autoReview).toEqual({
      model: 'acme/reviewer',
      effort: 'low',
      timeoutMs: 20000,
    });
    expect(configToTomlData(config)['auto_review']).toEqual({
      model: 'acme/reviewer',
      effort: 'low',
      timeout_ms: 20000,
    });
  });

  it('preserves the auto_review reviewer setting used by the local edge reviewer', () => {
    const config = parseConfigString(`
[auto_review]
reviewer = "edge_necessary"
`);

    expect(config.autoReview).toEqual({ reviewer: 'edge_necessary' });
    expect(configToTomlData(config)['auto_review']).toEqual({ reviewer: 'edge_necessary' });
  });

  it('preserves comments and table order in writeConfigFile when updating config', async () => {
    const dir = await makeTempDir();
    const filePath = join(dir, 'config.toml');
    const seed = [
      'default_model = "acme/old"',
      '',
      '[providers.acme]',
      'type = "openai"',
      'base_url = "https://api.example.test/v1"',
      'api_key = "YOUR_API_KEY"',
      '',
      '[secondary_model]',
      'default_model = "acme/old"',
      '',
      '# example-hook: managed Kimi hook - do not edit',
      '[[hooks]]',
      'event = "Stop"',
      'command = "example-hook run"',
      '',
    ].join('\n');
    await writeFile(filePath, seed, 'utf-8');
    const config = parseConfigString(seed);
    expect(config.secondaryModel).toEqual({ models: { 'acme/old': '' } });
    config.defaultModel = 'acme/new';
    config.models = {
      'acme/new': { provider: 'acme', model: 'new', maxContextSize: 262144 },
    };

    await writeConfigFile(filePath, config);

    const written = await readFile(filePath, 'utf-8');
    expect(written.startsWith('default_model = "acme/new"\n\n[providers.acme]\n')).toBe(true);
    expect(written).toContain('[secondary_model]\ndefault_model = "acme/old"\n');
    expect(
      written.endsWith(
        '\n# example-hook: managed Kimi hook - do not edit\n[[hooks]]\nevent = "Stop"\ncommand = "example-hook run"\n[models."acme/new"]\nprovider = "acme"\nmodel = "new"\nmax_context_size = 262144\n',
      ),
    ).toBe(true);
  });

  it('adds table-valued and plain secondary model entries after the existing lines and drops removed keys', async () => {
    const dir = await makeTempDir();
    const filePath = join(dir, 'config.toml');
    const seed =
      '# mine\n[secondary_model]\ndefault_model = "acme/a"\nrule = "Cost first."\n\n[secondary_model.models]\n"acme/a" = "first" # keep\n';
    await writeFile(filePath, seed, 'utf-8');
    const config = parseConfigString(seed);
    const models = { 'acme/a': 'first', 'acme/b': { effort: 'low' }, 'acme/c': 'third' };
    config.secondaryModel = { rule: 'Cost first.', models };

    await writeConfigFile(filePath, config);

    const written = await readFile(filePath, 'utf-8');
    expect(written).toBe(
      '# mine\n[secondary_model]\nrule = "Cost first."\n\n[secondary_model.models]\n"acme/a" = "first" # keep\n"acme/c" = "third"\n[secondary_model.models."acme/b"]\neffort = "low"\n',
    );
    expect(parseConfigString(written).secondaryModel?.models).toEqual(models);
  });

  it('serializes secondaryModel through the side-effect-free schema module without importing configSection', async () => {
    const srcConfigDir = resolve(import.meta.dirname, '..', 'src', 'config');
    const [schemaSource, tomlSource] = await Promise.all([
      readFile(join(srcConfigDir, 'schema.ts'), 'utf-8'),
      readFile(join(srcConfigDir, 'toml.ts'), 'utf-8'),
    ]);
    expect(schemaSource).not.toContain('session/subagent/configSection');
    expect(tomlSource).not.toContain('session/subagent/configSection');

    expect(
      configToTomlData({
        providers: {},
        secondaryModel: {
          followMain: true,
          providers: ['acme', 'acme'],
          rule: '   ',
          models: {
            'acme/fast': 'quick',
            'acme/deep': { description: 'hard', effort: 'high' },
          },
        },
      })['secondary_model'],
    ).toEqual({
      follow_main: true,
      providers: ['acme'],
      models: {
        'acme/fast': 'quick',
        'acme/deep': { description: 'hard', effort: 'high' },
      },
    });
  });
});

describe('config domain allowlist', () => {
  it('carries every schema section, so getConfig cannot silently drop one', () => {
    // `KIMI_CONFIG_DOMAINS` is the read path from the engine's per-domain
    // config to the SDK shape. A domain missing here survives every type
    // check — the parity assertions are structural — and the value is lost
    // between a successful write and the next read. The [prompt_optimizer]
    // settings shipped exactly this hole: writes landed, reads dropped the
    // section, and the panel reopened over stored values with defaults.
    const schemaDomains = Object.keys(KimiConfigSchema.shape).filter((key) => key !== 'raw');
    const missing = schemaDomains.filter(
      (domain) => !KIMI_CONFIG_DOMAINS.includes(domain as (typeof KIMI_CONFIG_DOMAINS)[number]),
    );
    expect(missing).toEqual([]);
  });

  it('round-trips every allowlisted domain through the read projection', () => {
    const resolved: Record<string, unknown> = {};
    for (const domain of KIMI_CONFIG_DOMAINS) {
      resolved[domain] = { marker: domain };
    }
    const config = resolvedConfigToKimiConfig(resolved) as Record<string, unknown>;
    for (const domain of KIMI_CONFIG_DOMAINS) {
      expect(config[domain]).toEqual({ marker: domain });
    }
  });
});
