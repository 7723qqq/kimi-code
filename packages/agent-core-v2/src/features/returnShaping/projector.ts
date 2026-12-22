import type { ContentPart, Message } from '@moonshot-ai/core/llm/message';
import { basename } from 'pathe';

import { isPinnedControlMessage } from './factCard';
import { PrefixByteHashTracker, computeMessagePrefixHashes, diffPrefixHashes } from './prefixHash';
import { canonicalSearchArgsKey, isMutatingShellCommand } from './receipts';
import type { FactCard } from './types';

export interface ProjectionOptions {
   
  readonly hotWindowMessages?: number;
   
  readonly minFoldChars?: number;
   
  readonly markSupersededReads?: boolean;
   
  readonly pruneClosedThinking?: boolean;
   
  readonly minThinkPruneChars?: number;
   
  readonly collapseDuplicateSearches?: boolean;
   
  readonly verifiedPathsInClosedEpoch?: ReadonlySet<string>;
   
  readonly foldEligibleLedgers?: boolean;
   
  readonly factCards?: readonly FactCard[];
   
  readonly thinkingFoldStrategy?:
    | 'drop_closed_turn'
    | 'strip_reasoning_content'
    | 'keep_encrypted_or_drop'
    | 'turn_fold_preserve_active_sig';
}

export interface ProjectionStats {
  readonly supersededReads: number;
  readonly duplicateSearchesCollapsed: number;
  readonly prunedThinkingBlocks: number;
  readonly clearedToolResults: number;
  readonly eligibleUnpinnedLedgers: number;
  readonly estimatedCharsSaved: number;
}

export interface ProjectedResult {
  readonly messages: readonly Message[];
  readonly stats: ProjectionStats;
}

const READ_TOOL_ALIASES = new Set(['read', 'read_file', 'readfile', 'view_file', 'open_file']);
const FULL_WRITE_TOOL_ALIASES = new Set(['write', 'write_file', 'writefile']);
const SEARCH_TOOL_ALIASES = new Set(['grep', 'glob', 'rg', 'search', 'find']);
const EDIT_TOOL_ALIASES = new Set([
  'write',
  'write_file',
  'writefile',
  'edit',
  'edit_file',
  'editfile',
  'str_replace_file',
  'apply_patch',
  'multi_edit',
  'multiedit',
]);
const SHELL_TOOL_ALIASES = new Set(['bash', 'powershell', 'pwsh', 'shell', 'run_command', 'exec']);

function parseJson(raw: string | null): Record<string, unknown> | undefined {
  if (raw === null || raw.trim().length === 0) return undefined;
  try {
    const v: unknown = JSON.parse(raw);
    return typeof v === 'object' && v !== null && !Array.isArray(v)
      ? (v as Record<string, unknown>)
      : undefined;
  } catch {
    return undefined;
  }
}

function normPath(raw: string): string {
  return raw.replaceAll('\\', '/').replace(/^\.\//, '').toLowerCase();
}

function pathOfArgs(args: Record<string, unknown> | undefined): string | undefined {
  if (args === undefined) return undefined;
  for (const k of ['path', 'file_path', 'filePath', 'target_file', 'targetFile', 'file']) {
    const v = args[k];
    if (typeof v === 'string' && v.trim().length > 0) return normPath(v.trim());
  }
  return undefined;
}

function numArg(args: Record<string, unknown> | undefined, keys: readonly string[]): number | undefined {
  if (args === undefined) return undefined;
  for (const k of keys) {
    const v = args[k];
    if (typeof v === 'number' && Number.isFinite(v)) return Math.floor(v);
  }
  return undefined;
}

function readRangeFromArgs(
  args: Record<string, unknown> | undefined,
  text: string,
): readonly [number, number] {
  const start = numArg(args, ['start_line', 'startLine', 'StartLine', 'offset', 'line_offset']);
  const end = numArg(args, ['end_line', 'endLine', 'EndLine']);
  const limit = numArg(args, ['limit', 'n_lines', 'maxLines']);
  const lines = Math.max(1, text.split(/\r?\n/).length);
  if (start !== undefined && end !== undefined && end >= start) {
    return [Math.max(1, start), end];
  }
  if (start !== undefined && limit !== undefined && limit > 0) {
    const s = Math.max(1, start);
    return [s, s + limit - 1];
  }
  if (start !== undefined) {
    const s = Math.max(1, start);
    return [s, s + lines - 1];
  }
  return [1, Number.MAX_SAFE_INTEGER];
}

function textLengthOfParts(parts: readonly ContentPart[]): number {
  let n = 0;
  for (const p of parts) {
    if (p.type === 'text') n += p.text.length;
    else if (p.type === 'think') n += p.think.length;
  }
  return n;
}





export function projectMessagesForModel(
  messages: readonly Message[],
  options: ProjectionOptions = {},
): ProjectedResult {
  const hotWindow = options.hotWindowMessages ?? 12;
  const minFoldChars = options.minFoldChars ?? 300;
  const minThinkChars = options.minThinkPruneChars ?? 400;
  const foldCutoff = Math.max(0, messages.length - hotWindow);
  const foldLedgers = options.foldEligibleLedgers === true;

  const stats = {
    supersededReads: 0,
    duplicateSearchesCollapsed: 0,
    prunedThinkingBlocks: 0,
    clearedToolResults: 0,
    eligibleUnpinnedLedgers: 0,
    estimatedCharsSaved: 0,
  };

  if (foldCutoff === 0) {
    return { messages, stats };
  }

   
  const callsById = new Map<
    string,
    {
      name: string;
      path?: string;
      args?: Record<string, unknown>;
      rawArgs: string | null;
      msgIndex: number;
      mutationEpoch: number;
      queryKey?: string;
    }
  >();
  const readRangesByPath = new Map<string, { msgIndex: number; range: readonly [number, number] }[]>();
  const latestFullWriteByPath = new Map<string, number>();
  const firstSearchByKey = new Map<string, number>();
  let latestVerifyToolIndex = -1;
  let latestPinnedIndex = -1;
  let mutationEpoch = 0;

  for (let i = 0; i < messages.length; i += 1) {
    const msg = messages[i]!;
    if (
      isPinnedControlMessage(
        msg as {
          role: string;
          toolCallId?: string;
          content: readonly { type: string; text?: string }[];
          attributes?: Readonly<Record<string, unknown>>;
        },
      )
    ) {
      latestPinnedIndex = i;
    }

    if (msg.role === 'assistant') {
      for (const call of msg.toolCalls) {
        const lower = call.name.toLowerCase();
        const args = parseJson(call.arguments);
        const path = pathOfArgs(args);
        const queryKey = SEARCH_TOOL_ALIASES.has(lower)
          ? canonicalSearchArgsKey(lower, args, call.arguments, mutationEpoch)
          : undefined;
        callsById.set(call.id, {
          name: lower,
          path,
          args,
          rawArgs: call.arguments,
          msgIndex: i,
          mutationEpoch,
          queryKey,
        });
        if (queryKey !== undefined && !firstSearchByKey.has(queryKey)) {
          firstSearchByKey.set(queryKey, i);
        }
      }
    } else if (msg.role === 'tool') {
      const meta = callsById.get(msg.toolCallId);
      if (meta === undefined) continue;
      const isError = msg.attributes?.isError === true;
      const text = msg.content.filter((p) => p.type === 'text').map((p) => p.text).join('\n');

      if (READ_TOOL_ALIASES.has(meta.name) && meta.path !== undefined && !isError) {
        const range = readRangeFromArgs(meta.args, text);
        const list = readRangesByPath.get(meta.path) ?? [];
        list.push({ msgIndex: meta.msgIndex, range });
        readRangesByPath.set(meta.path, list);
      }

      if (EDIT_TOOL_ALIASES.has(meta.name) && !isError) {
        mutationEpoch += 1;
        if (FULL_WRITE_TOOL_ALIASES.has(meta.name) && meta.path !== undefined) {
          latestFullWriteByPath.set(meta.path, i);
        }
      } else if (SHELL_TOOL_ALIASES.has(meta.name) && !isError) {
        const cmd =
          typeof meta.args?.['command'] === 'string'
            ? meta.args['command']
            : typeof meta.args?.['CommandLine'] === 'string'
              ? meta.args['CommandLine']
              : '';
        if (isMutatingShellCommand(cmd)) mutationEpoch += 1;
        if (/\b(?:RED:|GREEN:|cargo\s+(?:check|test)|pytest|bun\s+test|manifest\.py)/i.test(text)) {
          latestVerifyToolIndex = i;
        }
      }
    }
  }

  const verifiedNorm = new Set<string>(
    options.verifiedPathsInClosedEpoch
      ? [...options.verifiedPathsInClosedEpoch].map(normPath)
      : [],
  );

  const out = messages.slice();
  let changed = false;

  for (let i = 0; i < foldCutoff; i += 1) {
    const msg = messages[i]!;
    const pinned = isPinnedControlMessage(
      msg as {
        role: string;
        toolCallId?: string;
        content: readonly { type: string; text?: string }[];
        attributes?: Readonly<Record<string, unknown>>;
      },
    );
    if (pinned) {
      if (i < latestPinnedIndex) {
         
        stats.eligibleUnpinnedLedgers += 1;
        if (!foldLedgers) continue;
        const len = textLengthOfParts(msg.content);
        if (len >= minFoldChars && msg.role === 'tool' && i !== latestVerifyToolIndex) {
          const marker = `[superseded ledger/verify folded at epoch boundary (msg #${i})]`;
          out[i] = { ...msg, content: [{ type: 'text', text: marker }] };
          stats.clearedToolResults += 1;
          stats.estimatedCharsSaved += Math.max(0, len - marker.length);
          changed = true;
        }
      }
      continue;
    }

    if (msg.role === 'tool' && i !== latestVerifyToolIndex) {
      const meta = callsById.get(msg.toolCallId);
      const len = textLengthOfParts(msg.content);
      if (len < minFoldChars || meta === undefined) continue;

      if (
        options.markSupersededReads !== false &&
        READ_TOOL_ALIASES.has(meta.name) &&
        meta.path !== undefined
      ) {
        const text = msg.content.filter((p) => p.type === 'text').map((p) => p.text).join('\n');
        const myRange = readRangeFromArgs(meta.args, text);
        const coveringRead = (readRangesByPath.get(meta.path) ?? []).find(
          (entry) =>
            entry.msgIndex > meta.msgIndex &&
            entry.range[0] <= myRange[0] &&
            entry.range[1] >= myRange[1],
        );
        const fullWriteIdx = latestFullWriteByPath.get(meta.path);
        const overwrittenByFullWrite =
          fullWriteIdx !== undefined && fullWriteIdx > meta.msgIndex && fullWriteIdx < messages.length;
        const verifiedClosed = verifiedNorm.has(meta.path);

        if (coveringRead !== undefined || overwrittenByFullWrite || verifiedClosed) {
          const why =
            coveringRead !== undefined
              ? `covered by newer read at msg #${coveringRead.msgIndex}`
              : overwrittenByFullWrite
                ? `fully overwritten at msg #${fullWriteIdx}`
                : 'verified green in closed epoch';
          const marker = `[SUPERSEDED read of ${basename(meta.path)} — ${why}; re-read if exact lines needed]`;
          out[i] = { ...msg, content: [{ type: 'text', text: marker }] };
          stats.supersededReads += 1;
          stats.estimatedCharsSaved += Math.max(0, len - marker.length);
          changed = true;
          continue;
        }
      }

      if (
        options.collapseDuplicateSearches !== false &&
        SEARCH_TOOL_ALIASES.has(meta.name) &&
        meta.queryKey !== undefined
      ) {
        const firstIdx = firstSearchByKey.get(meta.queryKey);
        if (firstIdx !== undefined && firstIdx < meta.msgIndex) {
          const marker = `[DUPLICATE search collapsed — identical query within mutationEpoch=${meta.mutationEpoch} already ran at msg #${firstIdx}]`;
          out[i] = { ...msg, content: [{ type: 'text', text: marker }] };
          stats.duplicateSearchesCollapsed += 1;
          stats.estimatedCharsSaved += Math.max(0, len - marker.length);
          changed = true;
          continue;
        }
      }
      continue;
    }

    if (msg.role === 'assistant' && options.pruneClosedThinking === true) {
      const strategy = options.thinkingFoldStrategy ?? 'strip_reasoning_content';
      let prunedHere = false;
      const nextContent: ContentPart[] = [];
      for (const part of msg.content) {
        if (part.type === 'think' && part.think.length >= minThinkChars) {
          if (strategy === 'drop_closed_turn') {
             
            stats.prunedThinkingBlocks += 1;
            stats.estimatedCharsSaved += part.think.length;
            prunedHere = true;
            continue;
          }
          if (strategy === 'keep_encrypted_or_drop') {
            if (part.reasoningKey !== undefined) {
              nextContent.push(part);
            } else {
              stats.prunedThinkingBlocks += 1;
              stats.estimatedCharsSaved += part.think.length;
              prunedHere = true;
            }
            continue;
          }
          if (strategy === 'turn_fold_preserve_active_sig' && part.reasoningKey !== undefined) {
            nextContent.push(part);
            continue;
          }
          const marker = `[closed-epoch thinking pruned (${part.think.length} chars)]`;
          nextContent.push({
            type: 'think',
            think: marker,
            ...(part.reasoningKey === undefined ? {} : { reasoningKey: part.reasoningKey }),
          });
          stats.prunedThinkingBlocks += 1;
          stats.estimatedCharsSaved += Math.max(0, part.think.length - marker.length);
          prunedHere = true;
        } else {
          nextContent.push(part);
        }
      }
      if (prunedHere) {
        out[i] = { ...msg, content: nextContent };
        changed = true;
      }
    }
  }

  return { messages: changed ? out : messages, stats };
}

export interface FrozenProjectionSnapshot {
  readonly epochRevision: number;
  readonly frozenWatermarkIndex: number;
  readonly prefixHashes: readonly string[];
  readonly frozenMessages: readonly Message[];
}






export class FrozenReturnProjector {
  private epochRevision = 0;
  private frozenWatermarkIndex = 0;
  private frozenMessages: Message[] = [];
  private frozenHashes: string[] = [];
  private readonly tracker = new PrefixByteHashTracker();

  project(params: {
    readonly step: number;
    readonly messages: readonly Message[];
    readonly advanceEpoch: boolean;
    readonly options?: ProjectionOptions;
  }): {
    readonly messages: readonly Message[];
    readonly stats: ProjectionStats;
    readonly epochRevision: number;
    readonly frozenWatermarkIndex: number;
    readonly prefixDriftIndex: number;
  } {
    if (params.advanceEpoch) {
      const projected = projectMessagesForModel(params.messages, {
        ...params.options,
        foldEligibleLedgers: params.options?.foldEligibleLedgers ?? true,
      });
      const hotWindow = params.options?.hotWindowMessages ?? 12;
      const nextWatermark = Math.max(0, projected.messages.length - hotWindow);
      this.epochRevision += 1;
      this.frozenWatermarkIndex = nextWatermark;
      this.frozenMessages = projected.messages.slice(0, nextWatermark).map((m) => m);
      this.frozenHashes = computeMessagePrefixHashes(this.frozenMessages);
      const obs = this.tracker.observe({
        step: params.step,
        messages: projected.messages,
        frozenWatermarkIndex: 0,
      });
      return {
        messages: projected.messages,
        stats: projected.stats,
        epochRevision: this.epochRevision,
        frozenWatermarkIndex: this.frozenWatermarkIndex,
        prefixDriftIndex: obs.diff.firstChangedIndex,
      };
    }

    if (
      this.frozenWatermarkIndex > 0 &&
      this.frozenMessages.length !== this.frozenWatermarkIndex &&
      params.messages.length >= this.frozenWatermarkIndex
    ) {
      const frozenSlice = params.messages.slice(0, this.frozenWatermarkIndex);
      const hydrated = projectMessagesForModel(frozenSlice, {
        ...params.options,
        hotWindowMessages: 0,
        foldEligibleLedgers: params.options?.foldEligibleLedgers ?? false,
      });
      this.frozenMessages = hydrated.messages.slice(0, this.frozenWatermarkIndex).map((m) => m);
      const combinedHydrated = [
        ...this.frozenMessages,
        ...params.messages.slice(this.frozenWatermarkIndex),
      ];
      const currentHashes = computeMessagePrefixHashes(this.frozenMessages);
      const drift =
        this.frozenHashes.length > 0
          ? diffPrefixHashes(this.frozenHashes, currentHashes)
          : { firstChangedIndex: -1, unchangedPrefixLength: 0, prevLength: 0, nextLength: 0 };
      this.tracker.observe({
        step: params.step,
        messages: combinedHydrated,
        frozenWatermarkIndex: this.frozenWatermarkIndex,
      });
      return {
        messages: combinedHydrated,
        stats: hydrated.stats,
        epochRevision: this.epochRevision,
        frozenWatermarkIndex: this.frozenWatermarkIndex,
        prefixDriftIndex: drift.firstChangedIndex,
      };
    }

    const tail = params.messages.slice(this.frozenWatermarkIndex);
    const combined =
      this.frozenWatermarkIndex > 0 &&
      this.frozenMessages.length === this.frozenWatermarkIndex &&
      params.messages.length >= this.frozenWatermarkIndex
        ? [...this.frozenMessages, ...tail]
        : params.messages;
    const currentHashes = computeMessagePrefixHashes(
      combined.slice(0, this.frozenWatermarkIndex),
    );
    const drift =
      this.frozenHashes.length > 0
        ? diffPrefixHashes(this.frozenHashes, currentHashes)
        : { firstChangedIndex: -1, unchangedPrefixLength: 0, prevLength: 0, nextLength: 0 };
    this.tracker.observe({
      step: params.step,
      messages: combined,
      frozenWatermarkIndex: this.frozenWatermarkIndex,
    });
    return {
      messages: combined,
      stats: {
        supersededReads: 0,
        duplicateSearchesCollapsed: 0,
        prunedThinkingBlocks: 0,
        clearedToolResults: 0,
        eligibleUnpinnedLedgers: 0,
        estimatedCharsSaved: 0,
      },
      epochRevision: this.epochRevision,
      frozenWatermarkIndex: this.frozenWatermarkIndex,
      prefixDriftIndex: drift.firstChangedIndex,
    };
  }

  exportState(): FrozenProjectionSnapshot {
    return {
      epochRevision: this.epochRevision,
      frozenWatermarkIndex: this.frozenWatermarkIndex,
      prefixHashes: [...this.frozenHashes],
      frozenMessages: [...this.frozenMessages],
    };
  }

  restoreState(snapshot: {
    readonly epochRevision: number;
    readonly frozenWatermarkIndex: number;
    readonly prefixHashes: readonly string[];
  }): void {
    this.epochRevision = snapshot.epochRevision;
    this.frozenWatermarkIndex = snapshot.frozenWatermarkIndex;
    this.frozenHashes = [...snapshot.prefixHashes];
    this.tracker.restoreHashes(snapshot.prefixHashes);
  }
}
