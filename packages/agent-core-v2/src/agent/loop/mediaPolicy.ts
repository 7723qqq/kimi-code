/* oxlint-disable typescript-eslint/no-unsafe-declaration-merging -- Event2 class+payload-interface declaration merging is the sanctioned event-declaration idiom. */
import { z } from 'zod';

import { createMediaDegradeRecovery } from '@moonshot-ai/core/llm/builtin/policy/media-degrade';
import { isMediaPart, type Message, type ToolMessage, type UserMessage } from '@moonshot-ai/core/llm/message';
import type { PolicyRegistry } from '@moonshot-ai/core/llm/policy/registry';
import type { LlmErrorMessage } from '@moonshot-ai/core/llm/response';
import { ContextClear } from '#/agent/contextMemory/contextEvents';
import type { IAgentMediaResolverService } from '#/agent/media/mediaResolver';
import { buildMediaPathTag, matchMediaPathTags, type MediaPathTag } from '#/agent/media/mediaRef';
import { READ_TOOL_NAME } from '#/agent/tools/os/read/read';
import { READ_MEDIA_FILE_TOOL_NAME } from '#/agent/tools/read-media-file/read-media-file';
import { AgentEvent2, registerEvent2Class } from '#/app/event/event2';
import { defineState } from '#/state/state';

const mediaReadCallsHiddenSchema = z.object({
  agentId: z.string(),
  callIds: z.array(z.string()).readonly(),
});

export class MediaReadCallsHidden extends AgentEvent2<z.infer<typeof mediaReadCallsHiddenSchema>> {
  static override readonly type = 'media.hidden_read_calls';
  static override readonly durable = true;
  static override readonly schema = mediaReadCallsHiddenSchema;
}
export interface MediaReadCallsHidden {
  readonly agentId: string;
  readonly callIds: readonly string[];
}

registerEvent2Class(MediaReadCallsHidden);

export const loopHiddenReadMediaCallIdsKey = defineState(
  'loop.hiddenReadMediaCallIds',
  (): readonly string[] => [],
)
  .replayable({ schema: z.custom<readonly string[]>() })
  .on(MediaReadCallsHidden, (s, e) => {
    for (const id of e.callIds) {
      if (!s.includes(id)) s.push(id);
    }
  })
  .on(ContextClear, () => []);

function mediaTagOf(message: ToolMessage): MediaPathTag | undefined {
  const text = message.content
    .flatMap((part) => (part.type === 'text' ? [part.text] : []))
    .join('\n');
  return matchMediaPathTags(text).find((entry) => entry.kind === 'image' || entry.kind === 'video');
}

function omittedReadMediaResult(toolName: string, tag: MediaPathTag): UserMessage {
  const hint =
    `[${tag.kind} omitted: a ${toolName} tool result was hidden because the current model does not support ${tag.kind} input; ` +
    `use a model with ${tag.kind} input capability to view it]`;
  return {
    role: 'user',
    content: [{ type: 'text', text: `${hint}\n${buildMediaPathTag(tag.kind, tag.path)}` }],
  };
}

function hideReadMediaResults(
  messages: readonly Message[],
  options: {
    readonly sticky?: Set<string>;
    readonly recordNew?: boolean;
    readonly onHide?: (callIds: readonly string[]) => void;
  } = {},
): readonly Message[] {
  const sticky = options.sticky;
  const recordNew = options.recordNew !== false;
  const onHide = options.onHide;
  const callNames = new Map<string, string>();
  for (const message of messages) {
    if (message.role !== 'assistant') continue;
    for (const call of message.toolCalls) {
      if (call.name === READ_MEDIA_FILE_TOOL_NAME || call.name === READ_TOOL_NAME) {
        callNames.set(call.id, call.name);
      }
    }
  }
  if (callNames.size === 0) return messages;
  const hiddenCallIds = new Set<string>();
  const mediaTags = new Map<string, MediaPathTag>();
  if (!recordNew && sticky !== undefined) {
    for (const id of sticky) {
      if (callNames.has(id)) hiddenCallIds.add(id);
    }
  }
  if (recordNew) {
    for (const [id, name] of callNames) {
      if (name === READ_MEDIA_FILE_TOOL_NAME) hiddenCallIds.add(id);
    }
  }
  for (const message of messages) {
    if (message.role !== 'tool') continue;
    const toolName = callNames.get(message.toolCallId);
    if (toolName === undefined) continue;
    const tag = mediaTagOf(message);
    if (tag === undefined) continue;
    if (recordNew) {
      if (toolName === READ_MEDIA_FILE_TOOL_NAME || message.content.some(isMediaPart)) {
        hiddenCallIds.add(message.toolCallId);
        mediaTags.set(message.toolCallId, tag);
      }
    } else if (hiddenCallIds.has(message.toolCallId)) {
      mediaTags.set(message.toolCallId, tag);
    }
  }
  if (hiddenCallIds.size === 0) return messages;
  if (recordNew && (sticky !== undefined || onHide !== undefined)) {
    const newlyHidden: string[] = [];
    for (const id of hiddenCallIds) {
      if (sticky?.has(id) === true) continue;
      sticky?.add(id);
      newlyHidden.push(id);
    }
    if (newlyHidden.length > 0) onHide?.(newlyHidden);
  }
  return messages.flatMap((message): Message | Message[] => {
    if (message.role === 'tool') {
      if (!hiddenCallIds.has(message.toolCallId)) return message;
      const tag = mediaTags.get(message.toolCallId);
      return tag === undefined ? [] : omittedReadMediaResult(callNames.get(message.toolCallId)!, tag);
    }
    if (message.role !== 'assistant') return message;
    const toolCalls = message.toolCalls.filter((call) => !hiddenCallIds.has(call.id));
    if (toolCalls.length === message.toolCalls.length) return message;
    if (toolCalls.length > 0 || message.content.length > 0) return { ...message, toolCalls };
    return [];
  });
}

export interface AgentMediaToolsOptions {
  readonly onHide?: (callIds: readonly string[]) => void;
  readonly getHiddenCallIds?: () => ReadonlySet<string>;
}

export function registerAgentMediaTools(
  policy: PolicyRegistry,
  hiddenCallIds: Set<string> = new Set<string>(),
  options: AgentMediaToolsOptions = {},
): () => void {
  let mediaToolsHidden = false;
  return policy.addResolver({
    id: 'agent-media-tools',
    recoveryRequest: 'resolved',
    resolve: async (current) => {
      const capability = current.model.spec.capability;
      const vision = capability?.image_in === true || capability?.video_in === true;
      if (!vision) mediaToolsHidden = true;
      const sticky =
        options.getHiddenCallIds === undefined
          ? hiddenCallIds
          : new Set(options.getHiddenCallIds());
      if (vision && sticky.size === 0 && !mediaToolsHidden) return current;
      const messages =
        vision && sticky.size === 0
          ? current.content.messages
          : hideReadMediaResults(current.content.messages, {
              sticky,
              recordNew: !vision,
              onHide: options.onHide,
            });
      const profile =
        !mediaToolsHidden || current.profile === undefined
          ? current.profile
          : {
              ...current.profile,
              tools: current.profile.tools?.filter((tool) => tool.name !== READ_MEDIA_FILE_TOOL_NAME),
            };
      if (messages === current.content.messages && profile === current.profile) return current;
      return {
        ...current,
        profile,
        content:
          messages === current.content.messages
            ? current.content
            : { ...current.content, messages },
      };
    },
  });
}

const MEDIA_UPLOAD_FAILED = 'media-upload-failed';
const PROVIDER_INVALID_REQUEST_MESSAGE = 'Invalid request Error';

function isUploadedMediaRequestError(error: LlmErrorMessage, rawError: unknown): boolean {
  if (/invalid param:\s*image url must be (?:http\(s\)|https?):\/\/|data:/i.test(error.message)) {
    return true;
  }
  if (error.kind !== 'status' || error.statusCode !== 400) return false;
  if (/failed to validate image_url content:\s*blob ID \S+ does not exist\b/i.test(error.message)) {
    return true;
  }
  if (error.message.trim() !== PROVIDER_INVALID_REQUEST_MESSAGE) return false;
  if (typeof rawError !== 'object' || rawError === null) return false;
  const body = (rawError as { error?: unknown }).error;
  if (typeof body !== 'object' || body === null) return false;
  const { type, error: nested } = body as { type?: unknown; error?: { type?: unknown } };
  return (nested?.type ?? type) === 'invalid_request_error';
}

export function registerAgentMediaPolicy(
  policy: PolicyRegistry,
  service: IAgentMediaResolverService,
): () => void {
  const degradeRecovery = createMediaDegradeRecovery();
  const checkedUploadRuns = new WeakSet<AbortSignal>();
  const removeResolver = policy.addResolver({
    id: 'agent-media',
    resolve: async (current, control) => {
      const messages = await service.resolve(
        current.content.messages,
        current,
        control.signal,
      );
      return messages === current.content.messages
        ? current
        : { ...current, content: { ...current.content, messages } };
    },
  });
  const removeRecovery = policy.addRecovery({
    propose: async (ctx) => {
      const alreadyChecked = ctx.signal !== undefined && checkedUploadRuns.has(ctx.signal);
      if (
        !alreadyChecked &&
        !ctx.appliedRecoveries.some(({ strategy }) => strategy === MEDIA_UPLOAD_FAILED) &&
        ctx.resolvedRequest !== undefined &&
        isUploadedMediaRequestError(ctx.error, ctx.rawError)
      ) {
        if (ctx.signal !== undefined) checkedUploadRuns.add(ctx.signal);
        if (await service.recoverFailedUploads(ctx.resolvedRequest.content.messages, ctx.resolvedRequest, ctx.signal)) {
          return { strategy: MEDIA_UPLOAD_FAILED, action: 'retry' };
        }
      }
      return degradeRecovery.propose(ctx);
    },
  });
  return () => {
    removeResolver();
    removeRecovery();
  };
}
