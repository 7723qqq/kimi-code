import type { ContentPart, ToolCall, ToolDescription } from '@moonshot-ai/core/llm/message';

import type { ToolExecutionResult } from '#/agent/toolExecutor/toolExecutor';
import { sanitizeBoundaryTags } from '#/features/edgeCoProcessor/grounding';
import type {
  InProcessEdgeNativeRuntime,
  NativeLoraSpec,
} from '#/features/edgeCoProcessor/nativeRuntime';
import { SPARK_BOS, SPARK_EOS } from '#/features/edgeCoProcessor/protocol';

import {
  PROMPT_OPTIMIZER_SPARK_MAX_TOKENS,
  PROMPT_OPTIMIZER_SPARK_MAX_TOOL_ROUNDS,
  PROMPT_OPTIMIZER_SPARK_TOOL_OUTPUT_MAX_CHARS,
} from './promptOptimizer';

export interface ParsedSparkToolCall {
  readonly name: string;
  readonly args: Readonly<Record<string, unknown>>;
}

export interface SparkThinkSplit {
  readonly think: string;
  readonly answer: string;
  readonly closed: boolean;
}

export interface RunSparkToolLoopOptions {
  readonly runtime: Pick<InProcessEdgeNativeRuntime, 'sparkGenerate'>;
  readonly systemPrompt: string;
  readonly userInput: string;
  readonly tools: readonly ToolDescription[];
  readonly allowedTools: ReadonlySet<string>;
  readonly executeTools?: (
    calls: ToolCall[],
    options: { readonly signal: AbortSignal; readonly turnId: number },
  ) => AsyncIterable<ToolExecutionResult>;
  readonly signal: AbortSignal;
  readonly maxTokens?: number;
  readonly maxToolRounds?: number;
  readonly toolOutputMaxChars?: number;
  readonly temperature?: number;
  readonly topP?: number;
  readonly repeatPenalty?: number;
  readonly loopEscape?: boolean;
  readonly escapeTemp?: number;
  readonly escapeBurst?: number;
  readonly loras?: readonly NativeLoraSpec[];
  readonly onToolEvidence?: (evidence: string) => void;
}

const THINK_OPEN = '<think>';
const THINK_CLOSE = '</think>';
const TOOL_CALL_PATTERN = /<tool_call>\s*([A-Za-z0-9_.-]+)\s*([\s\S]*?)<\/tool_call>/g;
const ARG_PAIR_PATTERN = /<arg_key>([\s\S]*?)<\/arg_key>\s*<arg_value>([\s\S]*?)<\/arg_value>/g;

export function renderSparkToolSystemPrompt(
  systemPrompt: string,
  tools: readonly ToolDescription[],
): string {
  const reasoning =
    '\n`thinking_effort` guides on how much to think in your thinking channel (not including the response channel), supported values include `low` and `high`.\nNow the system is invoked with `thinking_effort=low`.';
  const toolBlock =
    tools.length === 0
      ? ''
      : `\n\n## Tools\nYou have access to the following functions:\n<tools>\n${tools
          .map((tool) =>
            JSON.stringify({
              name: tool.name,
              description: tool.description,
              parameters: tool.parameters,
            }),
          )
          .join('\n')}\n</tools>`;
  return `${SPARK_BOS}<|System|>\nyou are a helpful assistant.${reasoning}${toolBlock}\n\n${sanitizeBoundaryTags(systemPrompt)}${SPARK_EOS}`;
}

export function stripSparkThink(text: string): SparkThinkSplit {
  const closeIdx = text.indexOf(THINK_CLOSE);
  if (closeIdx === -1) {
    return { think: text, answer: '', closed: false };
  }
  const think = text.slice(0, closeIdx).replace(THINK_OPEN, '').trim();
  const answer = text.slice(closeIdx + THINK_CLOSE.length);
  return { think, answer, closed: true };
}

function schemaPropertyType(
  tool: ToolDescription | undefined,
  key: string,
): string | undefined {
  const props = tool?.parameters['properties'];
  if (typeof props !== 'object' || props === null || Array.isArray(props)) return undefined;
  const spec = (props as Record<string, unknown>)[key];
  if (typeof spec !== 'object' || spec === null || Array.isArray(spec)) return undefined;
  const rawType = (spec as Record<string, unknown>)['type'];
  if (typeof rawType === 'string') return rawType;
  if (Array.isArray(rawType)) {
    return rawType.find((entry): entry is string => typeof entry === 'string' && entry !== 'null');
  }
  return undefined;
}

function parseArgValue(raw: string, expectedType: string | undefined): unknown {
  if (
    expectedType === 'integer' ||
    expectedType === 'number' ||
    expectedType === 'boolean' ||
    expectedType === 'array' ||
    expectedType === 'object'
  ) {
    try {
      return JSON.parse(raw);
    } catch {
      return raw;
    }
  }
  return raw;
}

export function parseSparkToolCalls(
  text: string,
  tools: readonly ToolDescription[] = [],
): readonly ParsedSparkToolCall[] {
  const byName = new Map(tools.map((tool) => [tool.name, tool]));
  const calls: ParsedSparkToolCall[] = [];
  for (const match of text.matchAll(TOOL_CALL_PATTERN)) {
    const name = match[1];
    const body = match[2];
    if (name === undefined || body === undefined) continue;
    const tool = byName.get(name);
    const args: Record<string, unknown> = {};
    for (const pair of body.matchAll(ARG_PAIR_PATTERN)) {
      const key = pair[1]?.trim();
      const rawValue = pair[2]?.trim();
      if (key === undefined || key.length === 0 || rawValue === undefined) continue;
      args[key] = parseArgValue(rawValue, schemaPropertyType(tool, key));
    }
    calls.push({ name, args });
  }
  return calls;
}

function extractText(content: readonly ContentPart[]): string {
  const parts: string[] = [];
  for (const part of content) {
    if (part.type === 'text') parts.push(part.text);
  }
  return parts.join('\n');
}

function formatToolResultText(result: ToolExecutionResult, maxChars: number): string {
  const rawText = extractText(result.result.content).trim();
  const failed = result.result.outcome.type !== 'success';
  const body =
    failed && rawText.length > 0 && !rawText.startsWith('Error:')
      ? `Error: ${rawText}`
      : rawText;
  const safe = sanitizeBoundaryTags(body);
  return safe.length <= maxChars ? safe : `${safe.slice(0, maxChars)}
...(truncated)`;
}

export async function runSparkToolLoop(
  options: RunSparkToolLoopOptions,
): Promise<string | undefined> {
  const sparkGenerate = options.runtime.sparkGenerate;
  if (sparkGenerate === undefined) return undefined;
  const maxTokens = options.maxTokens ?? PROMPT_OPTIMIZER_SPARK_MAX_TOKENS;
  const maxToolRounds = options.maxToolRounds ?? PROMPT_OPTIMIZER_SPARK_MAX_TOOL_ROUNDS;
  const toolOutputMaxChars =
    options.toolOutputMaxChars ?? PROMPT_OPTIMIZER_SPARK_TOOL_OUTPUT_MAX_CHARS;

  const system = renderSparkToolSystemPrompt(options.systemPrompt, options.tools);
  let prompt = `${system}${SPARK_BOS}<|User|>${sanitizeBoundaryTags(options.userInput)}${SPARK_EOS}${SPARK_BOS}<|Bot|>${THINK_OPEN}`;
  let callCounter = 0;

  for (let step = 0; step <= maxToolRounds; step += 1) {
    if (options.signal.aborted) {
      throw options.signal.reason instanceof Error
        ? options.signal.reason
        : new Error('Prompt rewrite aborted.');
    }
    const generated = await sparkGenerate(prompt, {
      maxTokens,
      temperature: options.temperature ?? 0,
      loopEscape: options.loopEscape ?? true,
      ...(options.topP === undefined ? {} : { topP: options.topP }),
      ...(options.repeatPenalty === undefined ? {} : { repeatPenalty: options.repeatPenalty }),
      ...(options.escapeTemp === undefined ? {} : { escapeTemp: options.escapeTemp }),
      ...(options.escapeBurst === undefined ? {} : { escapeBurst: options.escapeBurst }),
      ...(options.loras === undefined ? {} : { loras: options.loras }),
    });
    const split = stripSparkThink(generated.text);
    if (!split.closed) return undefined;
    if (split.answer.includes(THINK_CLOSE) || split.answer.includes(THINK_OPEN)) {
      return undefined;
    }
    const parsedCalls = parseSparkToolCalls(split.answer, options.tools);
    if (parsedCalls.length === 0) {
      if (generated.stopReason === 'limit') return undefined;
      if (split.answer.includes('<tool_call>')) return undefined;
      const cleaned = split.answer.trim();
      return cleaned.length > 0 ? cleaned : undefined;
    }
    if (step >= maxToolRounds || options.executeTools === undefined) {
      return undefined;
    }
    const toolCalls: ToolCall[] = [];
    const responsesById = new Map<string, string>();
    for (const parsed of parsedCalls) {
      callCounter += 1;
      const id = `spark_opt_tc_${String(callCounter)}`;
      if (!options.allowedTools.has(parsed.name)) {
        responsesById.set(
          id,
          `Error: tool "${parsed.name}" is disabled while rewriting a prompt.`,
        );
        continue;
      }
      toolCalls.push({
        type: 'function',
        id,
        name: parsed.name,
        arguments: JSON.stringify(parsed.args),
      });
    }
    if (toolCalls.length > 0) {
      for await (const executed of options.executeTools(toolCalls, {
        signal: options.signal,
        turnId: step,
      })) {
        const formatted = formatToolResultText(executed, toolOutputMaxChars);
        responsesById.set(executed.toolCallId, formatted);
        if (executed.result.outcome.type === 'success' && formatted.length > 0 && options.onToolEvidence !== undefined) {
          options.onToolEvidence(`[${executed.toolName}] ${formatted}`);
        }
      }
    }
    const orderedIds = Array.from({ length: parsedCalls.length }, (item, idx) => {
      void item;
      const idNum = callCounter - parsedCalls.length + idx + 1;
      return `spark_opt_tc_${String(idNum)}`;
    });
    const toolPayload = orderedIds
      .map((id) => `<tool_response>${responsesById.get(id) ?? ''}</tool_response>`)
      .join('');
    prompt = `${prompt}${generated.text}${SPARK_EOS}${SPARK_BOS}<|Tool|>${toolPayload}${SPARK_EOS}${SPARK_BOS}<|Bot|>${THINK_OPEN}`;
  }
  return undefined;
}
