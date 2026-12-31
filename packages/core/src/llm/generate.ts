import { resolveEndpoint } from '@moonshot-ai/core/llm/endpoint';
import { isAbortError, toLlmErrorMessage, toLlmSyntaxErrorMessage } from '@moonshot-ai/core/llm/protocol/errors';
import type { DecodeSink, LlmModule, ProtocolReply } from '@moonshot-ai/core/llm/protocol/protocol';
import { createThinkingTagParser } from '@moonshot-ai/core/llm/thinking-tags';
import { addUsage, mergeUsagePatch, type TokenUsage } from '@moonshot-ai/core/llm/usage';
import { resetLlmConnections, runWithLlmTransportScope } from '@moonshot-ai/core/llm/transport/headers-timeout';
import type { StreamedMessagePart } from '@moonshot-ai/core/llm/message';
import { passthroughKey, type LlmRequest } from '@moonshot-ai/core/llm/request';
import type {
  LlmDeltaEvent,
  LlmErrorMessage,
  LlmNoticeEvent,
  LlmRemoteErrorMessage,
  LlmTiming,
} from '@moonshot-ai/core/llm/response';
import { onAbort } from '@moonshot-ai/core/utils/abort';
import { clock } from '@moonshot-ai/core/utils/clock';
import { log } from '@moonshot-ai/core/utils/log';

export type LlmGenerateEvent = Exclude<LlmDeltaEvent, { readonly type: 'llm.delta.tool_call_end' }> | LlmNoticeEvent;

export interface LlmGenerateFailure {
  readonly error: LlmErrorMessage;
  readonly rawError?: unknown;
  readonly warmTransportReset?: boolean;
}

export interface LlmGenerateControl {
  readonly signal: AbortSignal;
  readonly onEvent?: (event: LlmGenerateEvent) => void;
  readonly onToolCallEnd?: (index?: number | string) => void;
  readonly onEncoded?: (request: unknown) => void;
  readonly onResponseModel?: (model: string) => void;
}

function moduleOf(request: LlmRequest): LlmModule {
  return {
    model: {
      ...request.model,
      spec: request.model.spec,
    },
    profile: request.profile ?? {},
    content: request.content,
    options: request.protocol.options,
    passthroughKey: passthroughKey(request.model.spec, request.endpoint),
  };
}

function remoteErrorOf(
  request: LlmRequest,
  error: unknown,
  source?: 'stream',
): LlmRemoteErrorMessage {
  if (isAbortError(error)) return toLlmErrorMessage(error);
  return request.protocol.base.decodeError(error, source);
}

interface EventSink extends DecodeSink {
  readonly failure: () => LlmGenerateFailure | undefined;
  readonly flush: () => void;
}

interface AttemptClock {
  sent(): void;
  partArrived(): number;
  partConsumed(arrivedAt: number): void;
  timing(): LlmTiming | undefined;
}

interface EluSnapshot {
  readonly active: number;
}

function eventLoopUtilization(previous?: EluSnapshot): EluSnapshot | undefined {
  return (
    performance as {
      eventLoopUtilization?: (previous?: EluSnapshot) => EluSnapshot,
    }
  ).eventLoopUtilization?.(previous);
}

function createAttemptClock(): AttemptClock {
  const startedAt = clock();
  let sentAt: number | undefined;
  let firstPartAt: number | undefined;
  let lastResumeAt = 0;
  let serverDecodeMs = 0;
  let clientConsumeMs = 0;
  let eluStart: EluSnapshot | undefined;
  return {
    sent: () => {
      sentAt = clock();
    },
    partArrived: () => {
      const arrivedAt = clock();
      if (firstPartAt === undefined) {
        firstPartAt = arrivedAt;
        eluStart = eventLoopUtilization();
      } else {
        serverDecodeMs += arrivedAt - lastResumeAt;
      }
      return arrivedAt;
    },
    partConsumed: (arrivedAt) => {
      lastResumeAt = clock();
      clientConsumeMs += lastResumeAt - arrivedAt;
    },
    timing: () => {
      if (firstPartAt === undefined) return undefined;
      const endedAt = clock();
      const sent = sentAt === undefined ? undefined : Math.min(Math.max(sentAt, startedAt), firstPartAt);
      const consumed = Math.round(clientConsumeMs);
      const active = eluStart === undefined ? undefined : eventLoopUtilization(eluStart)?.active;
      return {
        firstTokenLatencyMs: Math.round(firstPartAt - startedAt),
        streamDurationMs: Math.round(endedAt - firstPartAt),
        requestBuildMs: sent === undefined ? undefined : Math.round(sent - startedAt),
        serverFirstTokenMs: sent === undefined ? undefined : Math.round(firstPartAt - sent),
        serverDecodeMs: Math.round(serverDecodeMs + (endedAt - lastResumeAt)),
        clientConsumeMs: consumed,
        clientBlockedMs: active === undefined ? undefined : Math.max(0, Math.round(active) - consumed),
      };
    },
  };
}

function createEventSink(
  control: LlmGenerateControl,
  attemptClock: AttemptClock,
  parseThinkingTags: boolean,
): EventSink {
  const { onEvent, onToolCallEnd } = control;
  const parser = parseThinkingTags ? createThinkingTagParser() : undefined;
  let messageId: string | undefined;
  let failure: LlmGenerateFailure | undefined;
  const emitPart = (part: StreamedMessagePart): void => {
    const event: LlmGenerateEvent = { type: 'llm.delta.part', part };
    log.debug({ ...event }, 'llm event');
    onEvent?.(event);
  };
  return {
    onDelta: (part) => {
      const arrivedAt = attemptClock.partArrived();
      if (parser === undefined) {
        emitPart(part);
      } else {
        for (const parsed of parser.push(part)) {
          emitPart(parsed);
        }
      }
      attemptClock.partConsumed(arrivedAt);
    },
    onFinish: (finish) => {
      const event: LlmGenerateEvent = { type: 'llm.delta.finish', finish };
      log.debug({ ...event }, 'llm event');
      onEvent?.(event);
    },
    onResponseModel: control.onResponseModel,
    onMessageId: (id) => {
      if (id === messageId) return;
      messageId = id;
      const event: LlmGenerateEvent = { type: 'llm.delta.message_id', messageId: id };
      log.debug({ ...event }, 'llm event');
      onEvent?.(event);
    },
    onUsage: (usage) => {
      const event: LlmGenerateEvent = { type: 'llm.delta.usage', usage };
      log.debug({ ...event }, 'llm event');
      onEvent?.(event);
    },
    onError: (message) => {
      failure = { error: message };
      log.info({ error: message }, 'llm decoder failed');
    },
    onToolCallEnd: (index) => {
      log.info({ index }, 'llm tool call ended');
      onToolCallEnd?.(index);
    },
    failure: () => failure,
    flush: () => {
      if (parser === undefined) return;
      for (const parsed of parser.finish()) {
        emitPart(parsed);
      }
    },
  };
}

function receive<TBody>(
  request: LlmRequest,
  reply: ProtocolReply<TBody>,
  onEvent: ((event: LlmGenerateEvent) => void) | undefined,
): TBody {
  if (reply.headers !== undefined) {
    const headersEvent: LlmGenerateEvent = { type: 'llm.delta.response_header', headers: reply.headers };
    log.debug({ ...headersEvent }, 'llm event');
    onEvent?.(headersEvent);
    const requestId = request.protocol.base.requestId?.(reply.headers);
    if (typeof requestId === 'string' && requestId.length > 0) {
      const requestIdEvent: LlmGenerateEvent = { type: 'llm.delta.request_id', requestId };
      log.debug({ ...requestIdEvent }, 'llm event');
      onEvent?.(requestIdEvent);
    }
  }
  return reply.body;
}

export async function generate(
  request: LlmRequest,
  control: LlmGenerateControl,
): Promise<LlmGenerateFailure | undefined> {
  const { base, options, stream = true } = request.protocol;
  const { signal, onEvent } = control;
  const attemptClock = createAttemptClock();
  const emitTiming = (): void => {
    const timing = attemptClock.timing();
    if (timing === undefined) return;
    const event: LlmGenerateEvent = { type: 'llm.delta.timing', ...timing };
    log.info({ ...event }, 'llm event');
    onEvent?.(event);
  };
  const module = moduleOf(request);
  let encodedRequest: unknown;
  try {
    encodedRequest = base.encode(module, {
      report: (notice) => {
        const event: LlmGenerateEvent = { type: 'llm.notice', notice };
        log.info({ ...event }, 'llm event');
        onEvent?.(event);
      },
    });
  } catch (error) {
    const failure: LlmGenerateFailure = { error: toLlmSyntaxErrorMessage(error) };
    log.info({ ...failure }, 'llm encode failed');
    return failure;
  }
  control.onEncoded?.(encodedRequest);
  let streamStarted = false;
  let sink: EventSink | undefined;
  const attempt = new AbortController();
  const abortListener = onAbort(signal, () => attempt.abort(signal.reason));
  return await runWithLlmTransportScope(async (transportState) => {
    const withTransportReset = (result: LlmGenerateFailure): LlmGenerateFailure =>
      transportState.warmPoolRejected ? { ...result, warmTransportReset: true } : result;
    try {
      const endpoint = await resolveEndpoint(request.endpoint);
      const clientFactory = request.endpoint?.clientFactory;
      const client =
        clientFactory === undefined
          ? base.client(endpoint, options)
          : clientFactory(endpoint);
      sink = createEventSink(control, attemptClock, request.model.responseFormat === undefined);
      attemptClock.sent();
      let additionalUsage: TokenUsage | undefined;
      const received = <T>(reply: ProtocolReply<T>): T => {
        additionalUsage = reply.additionalUsage;
        return receive(request, reply, onEvent);
      };
      const chunks = stream
        ? received(await base.sendStream(client, encodedRequest, attempt.signal))
        : base.replay(received(await base.send(client, encodedRequest, attempt.signal)));
      streamStarted = stream;
      const extra = additionalUsage;
      let responseUsage: TokenUsage | undefined;
      const decoder = base.decoder(module, extra === undefined ? sink : {
        ...sink,
        onUsage: (patch) => {
          responseUsage = mergeUsagePatch(responseUsage, patch);
          sink?.onUsage(addUsage(extra, responseUsage));
        },
      });
      for await (const chunk of chunks) {
        decoder.push(chunk);
        const failure = sink.failure();
        if (failure !== undefined) {
          sink.flush();
          emitTiming();
          return withTransportReset(failure);
        }
      }
      decoder.end();
      if (extra !== undefined && responseUsage === undefined) sink.onUsage({ ...extra, source: 'partial' });
      sink.flush();
      emitTiming();
      const settledFailure = sink.failure();
      return settledFailure === undefined ? undefined : withTransportReset(settledFailure);
    } catch (error) {
      sink?.flush();
      emitTiming();
      const remoteError = remoteErrorOf(request, error, streamStarted ? 'stream' : undefined);
      if (remoteError.kind === 'connection' || remoteError.kind === 'timeout') {
        resetLlmConnections();
      }
      const failure: LlmGenerateFailure = withTransportReset({
        error: remoteError,
        rawError: error,
      });
      log.info({ ...failure, err: error }, 'llm transport failed');
      return failure;
    } finally {
      abortListener[Symbol.dispose]();
    }
  });
}
