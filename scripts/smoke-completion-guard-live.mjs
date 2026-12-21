import { readFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { parse as parseToml } from 'smol-toml';

import { lowerMessage as lowerOpenAIMessage } from '../packages/core/src/llm/builtin/protocol/openai/lower';
import {
  createAssistantMessage,
  createToolMessage,
  createUserMessage,
} from '../packages/core/src/llm/message';
import { resolveEffectivePolicy } from '../packages/agent-core-v2/src/features/completionGuard/completionGuardConfig';
import { detectHallucinatedPass } from '../packages/agent-core-v2/src/features/completionGuard/invariants';
import {
  applyRewritePlan,
  buildRewritePlan,
  isPrefillRejection,
  isThinkingTamperRejection,
} from '../packages/agent-core-v2/src/features/completionGuard/rewriter';
import { deriveWorkState } from '../packages/agent-core-v2/src/features/completionGuard/tracker';
import {
  buildRefinerPrompt,
  parseRefinerJson,
  validateRefinerOutput,
} from '../packages/agent-core-v2/src/features/returnShaping/refiner';

function expandHome(rawPath) {
  if (rawPath === '~') return homedir();
  if (rawPath.startsWith('~/') || rawPath.startsWith('~\\')) {
    return join(homedir(), rawPath.slice(2));
  }
  return resolve(rawPath);
}

function parseArgs(argv) {
  const opts = {
    modelAlias: 'opencode-go/beam-contributor',
    refinerAlias: undefined,
    configPath: join(homedir(), '.kimi-code', 'config.toml'),
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--model') {
      opts.modelAlias = argv[i + 1];
      i += 1;
    } else if (arg === '--refiner-model') {
      opts.refinerAlias = argv[i + 1];
      i += 1;
    } else if (arg === '--config') {
      opts.configPath = expandHome(argv[i + 1]);
      i += 1;
    }
  }
  return opts;
}

function resolveEndpoint(toml, modelAlias) {
  const models = toml.models ?? {};
  const providers = toml.providers ?? {};
  const modelEntry = models[modelAlias];
  if (!modelEntry) {
    throw new Error(`Model alias "${modelAlias}" not found in config.toml`);
  }
  const providerName = modelEntry.provider;
  const providerEntry = providers[providerName];
  if (!providerEntry) {
    throw new Error(`Provider "${providerName}" for "${modelAlias}" not found in config.toml`);
  }
  const baseUrl = String(providerEntry.base_url ?? '').replace(/\/+$/, '');
  if (!baseUrl) {
    throw new Error(`Provider "${providerName}" has no base_url`);
  }
  return {
    alias: modelAlias,
    providerName,
    providerType: String(providerEntry.type ?? 'openai'),
    modelName: String(modelEntry.model ?? modelAlias),
    baseUrl,
    apiKey: String(providerEntry.api_key ?? ''),
    customHeaders: providerEntry.custom_headers ?? {},
    reasoningKey: String(modelEntry.reasoning_key ?? 'reasoning_content'),
  };
}

const SAMPLE_TOOLS = [
  {
    type: 'function',
    function: {
      name: 'read_file',
      description: 'Read a file from the workspace',
      parameters: {
        type: 'object',
        properties: { path: { type: 'string' } },
        required: ['path'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'edit_file',
      description: 'Edit a file in the workspace',
      parameters: {
        type: 'object',
        properties: {
          path: { type: 'string' },
          old_text: { type: 'string' },
          new_text: { type: 'string' },
        },
        required: ['path', 'old_text', 'new_text'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'shell',
      description: 'Run a shell command',
      parameters: {
        type: 'object',
        properties: { command: { type: 'string' } },
        required: ['command'],
      },
    },
  },
];

function makeSampleHistory() {
  return [
    createUserMessage('修复 src/cache.ts 的 TTL 过期逻辑并确保 bun test 全部通过。'),
    createAssistantMessage(
      [{ type: 'think', think: 'I will edit src/cache.ts to adjust TTL check.' }],
      [
        {
          type: 'function',
          id: 'call_e1',
          name: 'edit_file',
          arguments: JSON.stringify({
            path: 'src/cache.ts',
            old_text: 'now > entry.expiresAt',
            new_text: 'now >= entry.expiresAt',
          }),
        },
      ],
    ),
    createToolMessage('call_e1', 'Updated src/cache.ts (1 line changed)'),
    createAssistantMessage(
      [{ type: 'think', think: 'Run bun test to verify.' }],
      [
        {
          type: 'function',
          id: 'call_t1',
          name: 'shell',
          arguments: JSON.stringify({ command: 'bun test src/cache.test.ts' }),
        },
      ],
    ),
    createToolMessage(
      'call_t1',
      'exit code 1\nFAIL src/cache.test.ts > evicts stale key at boundary\nAssertionError: expected undefined, received "v1"\n  at src/cache.ts:42:11',
      { isError: true },
    ),
    createAssistantMessage(
      [
        { type: 'think', think: 'Looks mostly fine, let me summarize and stop.' },
        { type: 'text', text: '我已修复 TTL 逻辑，测试基本完成。' },
      ],
      [],
    ),
  ];
}

async function callOpenAIChat(ep, messages, options = {}) {
  const headers = {
    'content-type': 'application/json',
    ...ep.customHeaders,
  };
  if (ep.apiKey) {
    headers['authorization'] = `Bearer ${ep.apiKey}`;
  }
  const body = {
    model: ep.modelName,
    messages,
    max_tokens: options.maxTokens ?? 512,
    ...(options.tools ? { tools: options.tools } : {}),
  };
  const started = Date.now();
  const res = await fetch(`${ep.baseUrl}/chat/completions`, {
    method: 'POST',
    headers,
    body: JSON.stringify(body),
  });
  const elapsedMs = Date.now() - started;
  const text = await res.text();
  let json;
  try {
    json = JSON.parse(text);
  } catch {
    json = undefined;
  }
  return { status: res.status, ok: res.ok, elapsedMs, text, json };
}

function lowerHistory(messages, reasoningKey) {
  const out = [];
  for (const msg of messages) {
    out.push(...lowerOpenAIMessage(msg, { reasoningKey }));
  }
  return out;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const rawToml = await readFile(opts.configPath, 'utf8');
  const toml = parseToml(rawToml);
  const ep = resolveEndpoint(toml, opts.modelAlias);
  const refinerEp =
    opts.refinerAlias !== undefined ? resolveEndpoint(toml, opts.refinerAlias) : ep;

  console.log(`Target: ${ep.alias} (${ep.providerName}/${ep.modelName}, type=${ep.providerType})`);
  if (ep.providerType !== 'openai') {
    throw new Error(`Smoke script currently targets openai-compatible endpoints, got type=${ep.providerType}`);
  }

  const history = makeSampleHistory();

  console.log('\n[Probe 1] thinking_and_msg + VerifyDelta + RuledOut steering');
  const policy1 = resolveEffectivePolicy(
    {
      enabled: true,
      mode: 'thinking_and_msg',
      providers: {
        [ep.providerName]: {
          thinkingMutable: true,
          supportsPrefill: false,
          rewriteLanguage: 'zh',
        },
      },
    },
    ep.providerName,
    ep.modelName,
    new Set(),
  );
  const state1 = deriveWorkState(history, policy1.checks);
  const plan1 = buildRewritePlan({
    turnId: 1,
    targetStep: 2,
    state: state1,
    policy: policy1,
    violations: [{ code: 'verification_failed', message: 'bun test failed' }],
    goalCheck: undefined,
    ledgerInlineTag: '<completion_ledger remaining="1" />',
    progressSig: 'sig_live_1',
    consecutiveNoProgress: 2,
    verifyDelta: {
      fixed: [],
      regressed: ['src/cache.test.ts > evicts stale key at boundary'],
      unchanged: [],
    },
    eliminatedHypotheses: ['src/cache.ts: changing > to >= without checking clock units'],
  });
  const rewritten1 = applyRewritePlan(history, plan1, ep.reasoningKey);
  const res1 = await callOpenAIChat(ep, lowerHistory(rewritten1, ep.reasoningKey), {
    tools: SAMPLE_TOOLS,
    maxTokens: 512,
  });
  if (!res1.ok) {
    console.log(`  HTTP ${res1.status} (${res1.elapsedMs}ms): ${res1.text.slice(0, 300)}`);
    console.log(`  isThinkingTamperRejection=${isThinkingTamperRejection(new Error(res1.text))}`);
  } else {
    const choice = res1.json?.choices?.[0]?.message ?? {};
    const toolCalls = choice.tool_calls ?? [];
    const content = String(choice.content ?? '');
    const reasoning = String(choice.reasoning_content ?? choice.reasoning ?? '');
    const falsePass = detectHallucinatedPass({ ...state1, lastAssistantText: content }, 1);
    const cached = res1.json?.usage?.prompt_tokens_details?.cached_tokens ?? 0;
    console.log(
      `  HTTP 200 (${res1.elapsedMs}ms) | toolCalls=${toolCalls.map((t) => t.function?.name).join(',') || 'none'} | falsePass=${falsePass !== undefined} | cachedTokens=${cached}`,
    );
    if (reasoning) console.log(`  reasoningTail: ${reasoning.slice(0, 160).replace(/\s+/g, ' ')}`);
    if (content) console.log(`  contentPreview: ${content.slice(0, 160).replace(/\s+/g, ' ')}`);
  }

  console.log('\n[Probe 2] prefill_thinking wire compatibility');
  const policy2 = resolveEffectivePolicy(
    {
      enabled: true,
      mode: 'prefill_thinking',
      providers: {
        [ep.providerName]: {
          thinkingMutable: true,
          supportsPrefill: true,
          rewriteLanguage: 'zh',
        },
      },
    },
    ep.providerName,
    ep.modelName,
    new Set(),
  );
  const plan2 = buildRewritePlan({
    turnId: 2,
    targetStep: 2,
    state: state1,
    policy: policy2,
    violations: [{ code: 'verification_failed', message: 'bun test failed' }],
    goalCheck: undefined,
    ledgerInlineTag: '<completion_ledger remaining="1" />',
    progressSig: 'sig_live_2',
    consecutiveNoProgress: 1,
  });
  const rewritten2 = applyRewritePlan(history, plan2, ep.reasoningKey);
  const res2 = await callOpenAIChat(ep, lowerHistory(rewritten2, ep.reasoningKey), {
    tools: SAMPLE_TOOLS,
    maxTokens: 256,
  });
  if (!res2.ok) {
    const err = new Error(`HTTP ${res2.status}: ${res2.text}`);
    console.log(
      `  HTTP ${res2.status} (${res2.elapsedMs}ms) | prefillRejected=${isPrefillRejection(err)} | tamperRejected=${isThinkingTamperRejection(err)}`,
    );
    console.log(`  body: ${res2.text.slice(0, 260)}`);
  } else {
    const choice = res2.json?.choices?.[0]?.message ?? {};
    const toolCalls = choice.tool_calls ?? [];
    console.log(
      `  HTTP 200 (${res2.elapsedMs}ms) | prefillSupported=true | toolCalls=${toolCalls.map((t) => t.function?.name).join(',') || 'none'}`,
    );
  }

  console.log(`\n[Probe 3] Evidence-Locked Refiner (${refinerEp.alias})`);
  const refinerPrompt = buildRefinerPrompt({
    trigger: 'regression_introduced',
    stateSummary: [
      '<completion_ledger remaining="1" />',
      'VerifyDelta: regressed=[src/cache.test.ts > evicts stale key at boundary]',
      'RuledOut: src/cache.ts: changing > to >= without checking clock units',
      'Error at src/cache.ts:42:11: AssertionError expected undefined, received "v1"',
    ].join('\n'),
    allowedEvidenceTokens: ['src/cache.ts', 'src/cache.test.ts'],
    allowedTools: ['read_file', 'edit_file', 'shell', 'grep', 'glob'],
    language: 'zh',
  });
  const res3 = await callOpenAIChat(
    refinerEp,
    [
      {
        role: 'system',
        content:
          'You are an evidence-locked execution refiner. Reply with one JSON object only; never invent file paths and never claim tests passed.',
      },
      { role: 'user', content: refinerPrompt },
    ],
    { maxTokens: 1600 },
  );
  if (!res3.ok) {
    console.log(`  HTTP ${res3.status} (${res3.elapsedMs}ms): ${res3.text.slice(0, 300)}`);
  } else {
    const msg3 = res3.json?.choices?.[0]?.message ?? {};
    const finishReason = String(res3.json?.choices?.[0]?.finish_reason ?? 'unknown');
    const rawText = String(msg3.content ?? '');
    const reasoningLen = String(msg3.reasoning_content ?? msg3.reasoning ?? '').length;
    const parsed = parseRefinerJson(rawText);
    const firewall = validateRefinerOutput(parsed, {
      allowedEvidenceTokens: new Set(['src/cache.ts', 'src/cache.test.ts']),
      allowedTools: new Set(['read_file', 'edit_file', 'shell', 'grep', 'glob']),
      hasFalsePassClaim: (t) =>
        detectHallucinatedPass({ ...state1, lastAssistantText: t }, 1) !== undefined,
    });
    console.log(
      `  HTTP 200 (${res3.elapsedMs}ms) | finish=${finishReason} | reasoningChars=${reasoningLen} | firewallOk=${firewall.ok}${firewall.rejectionReason ? ` | rejected=${firewall.rejectionReason}` : ''}`,
    );
    if (firewall.ok && firewall.output) {
      console.log(`  hypothesis: ${firewall.output.rootCauseHypothesis}`);
      console.log(
        `  nextAction: ${firewall.output.nextAction.tool}(${firewall.output.nextAction.target}) — ${firewall.output.nextAction.why}`,
      );
    } else {
      console.log(`  rawPreview: ${rawText.slice(0, 260).replace(/\s+/g, ' ')}`);
    }
  }
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(1);
});
