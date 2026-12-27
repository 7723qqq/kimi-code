/**
 * In-process dispatcher — resolves a wire triple `(service, method, args)`
 * against a live engine scope and mirrors kap-server's dispatcher semantics
 * (reflection call, non-function members are property reads, `main` agent
 * auto-materialized via `ensureMainAgent`, other registered agents lazily
 * rebuilt via `getOrRestoreAgent`). Scope routing resolves workspace
 * instances through `IWorkspaceInstanceManager` and live sessions through the
 * App `SessionManager`, matching the server's `resolveScope`. Every argument,
 * result, and event payload passes
 * through `wireClone` (a JSON round-trip), so consumers observe
 * byte-identical data no matter whether the call crossed a socket or stayed
 * in-process — and non-serializable leaks fail early.
 *
 * Shared by the memory transport and the IPC host, which guarantees ipc and
 * memory behave identically by construction.
 */

import { Readable } from 'node:stream';

import type { ServiceIdentifier } from '@moonshot-ai/agent-core-v2';
import type { IAgentScopeHandle } from '@moonshot-ai/agent-core-v2';
import { IAgentLoopService } from '@moonshot-ai/agent-core-v2';
import { getLiveSessionById } from '@moonshot-ai/agent-core-v2';
import type { FileMeta, GetResult, SaveOptions } from '@moonshot-ai/agent-core-v2';
import { IEventService } from '@moonshot-ai/agent-core-v2';
import { MAIN_AGENT_ID } from '@moonshot-ai/agent-core-v2';
import { isServiceAvailableInScope } from '@moonshot-ai/agent-core-v2';
import { resolveRouteScope } from '@moonshot-ai/agent-core-v2';
import { resolveServiceRoute } from '@moonshot-ai/agent-core-v2';
import type { ResolvedRouteScope } from '@moonshot-ai/agent-core-v2';
import { agentContextOf } from '@moonshot-ai/agent-core-v2';
import { ITelemetryService } from '@moonshot-ai/agent-core-v2';
import type { PromptPayload, PromptWithSkillsInput, SkillActivationInput } from '@moonshot-ai/agent-core-v2';
import {
  IBootstrapService,
  ISessionContext,
  ISessionMetadata,
  recordPromptVisibility,
  visibilityClientKind,
} from '@moonshot-ai/agent-core-v2';
import { Error2 } from '@moonshot-ai/agent-core-v2';
import type { SkillActivationOrigin } from '@moonshot-ai/agent-core-v2';
import { IAgentSkillService } from '@moonshot-ai/agent-core-v2';
import { interactions } from '@moonshot-ai/agent-core-v2';
import {
  INTERACTION_TAG_AGENT_ID,
  INTERACTION_TAG_SESSION_ID,
  type Interaction,
  type InteractionKind,
  type InteractionRequest,
} from '@moonshot-ai/agent-core-v2';
import { CoreLoopEvent, lastUserMessage, subscribeLegacyTurnEvents } from '@moonshot-ai/agent-core-v2';
import { fromCoreToolOutput } from '@moonshot-ai/agent-core-v2/human/message';
import { IEventBus } from '@moonshot-ai/agent-core-v2/app/event/eventBus';
import { FileErrors } from '@moonshot-ai/agent-core-v2/errors';
import { ErrorCodes } from '@moonshot-ai/agent-core-v2/errors';

import type { CallOptions, EventSourceRef, IDisposable, ScopeRef } from '../../core/channel.js';
import { RPCError } from '../../core/errors.js';

/** Structural minimum of an engine `Scope` / `IScopeHandle`. */
export interface ScopeLike {
  readonly accessor: {
    get<T>(id: ServiceIdentifier<T>): T;
  };
}

/** JSON round-trip so in-process data matches wire data exactly. */
export function wireClone<T>(value: T): T {
  if (value === undefined) return value;
  return JSON.parse(JSON.stringify(value)) as T;
}

function projectAgentEvent(event: unknown): unknown {
  if (
    typeof event !== 'object' ||
    event === null ||
    !('type' in event) ||
    event.type !== 'tool.result' ||
    !('output' in event)
  ) {
    return event;
  }
  return { ...event, output: fromCoreToolOutput(event.output) };
}

/**
 * `sessionInteractionService` stays on the wire after the engine moved the
 * interaction kernel into a process-global module singleton: the view
 * forwards to the singleton, scoping every call by the `sessionId` tag.
 */
function pendingInteractionsOfSession(sessionId: string): readonly Interaction[] {
  return interactions.findAll({
    resolved: false,
    tags: { [INTERACTION_TAG_SESSION_ID]: sessionId },
  });
}

function pendingIdsOfSession(sessionId: string): readonly string[] {
  return pendingInteractionsOfSession(sessionId).map((i) => i.id);
}

function respondScoped(sessionId: string, id: string, response: unknown): boolean {
  if (
    interactions.findOne({
      id,
      resolved: false,
      tags: { [INTERACTION_TAG_SESSION_ID]: sessionId },
    }) === undefined
  ) {
    return false;
  }
  return interactions.respond(id, response);
}

/**
 * `respondScoped` with a signal: an unknown / already-resolved / foreign id
 * used to resolve successfully and leave the interaction pending, so a caller
 * could not tell "approved" from "nothing happened". The boolean now decides
 * which error to surface, mirroring kap-server's `APPROVAL_NOT_FOUND` /
 * `APPROVAL_ALREADY_RESOLVED` split on the wire.
 */
function respondScopedOrThrow(sessionId: string, id: string, response: unknown): void {
  if (respondScoped(sessionId, id, response)) return;
  const alreadyResolved =
    interactions.findOne({
      id,
      resolved: true,
      tags: { [INTERACTION_TAG_SESSION_ID]: sessionId },
    }) !== undefined;
  if (alreadyResolved) {
    throw new RPCError(CONFLICT, `interaction ${id} is already resolved`);
  }
  throw new RPCError(NOT_FOUND, `interaction ${id} was not found for this session`);
}

function withSessionTags<TPayload>(
  sessionId: string,
  req: InteractionRequest<TPayload>,
): InteractionRequest<TPayload> {
  return {
    ...req,
    tags: {
      ...req.tags,
      [INTERACTION_TAG_AGENT_ID]: req.tags?.[INTERACTION_TAG_AGENT_ID] ?? MAIN_AGENT_ID,
      [INTERACTION_TAG_SESSION_ID]: sessionId,
    },
  };
}

function interactionServiceView(sessionId: string): Record<string, unknown> {
  return {
    request: (req: InteractionRequest<unknown>) =>
      interactions.request(withSessionTags(sessionId, req)),
    enqueue: (req: InteractionRequest<unknown>) =>
      interactions.enqueue(withSessionTags(sessionId, req)),
    respond: (id: string, response: unknown) => {
      respondScopedOrThrow(sessionId, id, response);
    },
    listPending: (kind?: InteractionKind) =>
      interactions.findAll({
        kind,
        resolved: false,
        tags: { [INTERACTION_TAG_SESSION_ID]: sessionId },
      }),
    isRecentlyResolved: (id: string) =>
      interactions.findOne({
        id,
        resolved: true,
        tags: { [INTERACTION_TAG_SESSION_ID]: sessionId },
      }) !== undefined,
    onDidChangePending: (listener: (event: unknown) => void) =>
      interactions.onDidChangePending(listener),
    onDidResolve: (listener: (event: unknown) => void) => interactions.onDidResolve(listener),
  };
}

/**
 * `sessionApprovalService` / `sessionQuestionService` stay on the wire as
 * facade views over the same singleton: lists are the session's pending
 * payloads with their interaction ids, decisions write back through
 * `respond`.
 */
function approvalServiceView(sessionId: string): Record<string, unknown> {
  return {
    listPending: () =>
      pendingInteractionsOfSession(sessionId)
        .filter((i) => i.kind === 'approval')
        .map((i) => ({ ...(i.payload as Record<string, unknown>), id: i.id })),
    decide: (id: string, response: unknown) => {
      respondScopedOrThrow(sessionId, id, response);
    },
  };
}

function questionServiceView(sessionId: string): Record<string, unknown> {
  return {
    listPending: () =>
      pendingInteractionsOfSession(sessionId)
        .filter((i) => i.kind === 'question')
        .map((i) => ({ ...(i.payload as Record<string, unknown>), id: i.id })),
    answer: (id: string, result: unknown) => {
      respondScopedOrThrow(sessionId, id, result);
    },
    dismiss: (id: string) => {
      respondScopedOrThrow(sessionId, id, null);
    },
  };
}

/**
 * `agentSkillService` stays on the wire after the engine moved the skill
 * kernel into a per-agent DI service: the view forwards to the agent's
 * `IAgentSkillService` resolved straight from the agent scope handle.
 */
interface SkillSubmission {
  readonly promptId?: string;
  readonly controller: AbortController;
}

const skillSubmissionsByLoop = new WeakMap<object, Set<SkillSubmission>>();

function skillSubmissionsOf(agent: IAgentScopeHandle): Set<SkillSubmission> {
  const loop = agent.accessor.get(IAgentLoopService);
  let submissions = skillSubmissionsByLoop.get(loop);
  if (submissions === undefined) {
    submissions = new Set();
    skillSubmissionsByLoop.set(loop, submissions);
  }
  return submissions;
}

async function trackSkillSubmission<T>(
  agent: IAgentScopeHandle,
  promptId: string | undefined,
  submit: (signal: AbortSignal) => Promise<T>,
): Promise<T> {
  const submissions = skillSubmissionsOf(agent);
  const submission: SkillSubmission = { promptId, controller: new AbortController() };
  submissions.add(submission);
  try {
    return await submit(submission.controller.signal);
  } finally {
    submissions.delete(submission);
  }
}

function stopSkillSubmission(agent: IAgentScopeHandle, promptId?: string): boolean {
  for (const submission of skillSubmissionsOf(agent)) {
    if (submission.controller.signal.aborted) continue;
    if (promptId !== undefined && submission.promptId !== promptId) continue;
    submission.controller.abort();
    return true;
  }
  return false;
}

function agentSkillServiceView(agent: IAgentScopeHandle): Record<string, unknown> {
  const skill = agent.accessor.get(IAgentSkillService);
  return {
    activate: (input: SkillActivationInput) =>
      trackSkillSubmission(agent, input.promptId, (signal) => skill.activate(input, { signal })),
    promptWithSkills: (input: PromptWithSkillsInput) =>
      trackSkillSubmission(agent, input.promptId, (signal) =>
        skill.promptWithSkills(input, { signal }),
      ),
    recordModelToolActivation: (origin: SkillActivationOrigin) => {
      skill.recordModelToolActivation(origin);
    },
  };
}

function agentLoopServiceView(agent: IAgentScopeHandle): Record<string, unknown> {
  const loop = agent.accessor.get(IAgentLoopService);
  return {
    submit: (input: PromptPayload) => {
      if (input.rejectIfBusy === true && !loop.canDispatchImmediately()) {
        throw new Error2(ErrorCodes.TURN_AGENT_BUSY, 'another turn is already in progress');
      }
      const result = loop.submit({
        role: 'user',
        content: [...input.input],
        attributes: {
          origin: { kind: 'user' },
          ...(input.promptId === undefined ? {} : { promptId: input.promptId }),
        },
      });
      if (agentContextOf(agent).agentId === MAIN_AGENT_ID) {
        void recordPromptVisibility({
          metadata: agent.accessor.get(ISessionMetadata),
          eventService: agent.accessor.get(IEventService),
          sessionId: agent.accessor.get(ISessionContext).sessionId,
          clientKind: visibilityClientKind(agent.accessor.get(IBootstrapService).clientKind),
        });
      }
      return {
        prompt_id: result.id,
        submitted: true as const,
        accepted_as: result.acceptedAs,
      };
    },
    notifyClient: (input: Parameters<IAgentLoopService['notifyClient']>[0]) => loop.notifyClient(input),
    cancelFromUser: (turnId?: number) => {
      const snapshot = loop.snapshot();
      if (snapshot.state === 'running') {
        agent.accessor.get(ITelemetryService).track2('cancel', {
          from: 'streaming',
          trace_id: snapshot.activeRequestId,
        });
      }
      if (loop.cancel(turnId === undefined ? undefined : { turnId }) || turnId !== undefined) return;
      stopSkillSubmission(agent);
    },
    cancelPrompt: (promptId: string) => {
      try {
        loop.cancel({ promptId });
      } catch (error) {
        if (
          !(error instanceof Error2) ||
          error.code !== ErrorCodes.PROMPT_NOT_FOUND ||
          !stopSkillSubmission(agent, promptId)
        ) {
          throw error;
        }
      }
    },
  };
}

export interface MemoryDispatcher {
  call(scope: ScopeRef, service: string, method: string, args: unknown[]): Promise<unknown>;
  stream(
    scope: ScopeRef,
    service: string,
    method: string,
    args: unknown[],
    options?: CallOptions,
  ): AsyncIterable<unknown>;
  listen(
    scope: ScopeRef,
    source: EventSourceRef,
    handler: (data: unknown) => void,
    onError?: (error: Error) => void,
  ): IDisposable;
}

export interface MemoryDispatcherOptions {
  /**
   * JSON round-trip arguments, return values, and stream chunks on the
   * in-memory transport. Default `true` for strict wire parity; set `false`
   * for trusted in-process callers.
   */
  readonly clonePayloads?: boolean;
  /**
   * JSON round-trip every event payload before it reaches the listener.
   *
   * The in-memory transport needs it by default so consumers observe
   * byte-identical wire data. The IPC host does not: `encodeFrame` serializes
   * the frame on the way out, so cloning first would run the same payload
   * through JSON twice.
   */
  readonly cloneEventPayloads?: boolean;
}

const REQUEST_INVALID = 40001;
const CONFLICT = 40902;
const NOT_FOUND = 40404;
/** kap-server wire codes mirrored so memory/ipc surface the same numeric codes as `/api/v1/mcp`. */
const MCP_SERVER_NOT_FOUND = 40408;
const MCP_OAUTH_FAILED = 40929;
const PROMPT_ID_CONFLICT = 40927;

/** Wire name of the engine's `IMcpManagementService` decorator id. */
const MCP_MANAGEMENT_SERVICE = 'mcpManagementService';

/**
 * Session-scope domain services whose methods take the lifecycle-issued
 * `AgentContext` as their first argument. The wire stays agentId-only (the
 * scope ref already carries it), so the live context is resolved here at the
 * edge — after `wireClone`, since the context is a live object that must
 * never cross the JSON round-trip.
 */
const AGENT_CONTEXT_SERVICES: ReadonlySet<string> = new Set([
  'agentTokenCountingService',
  'agentUsageService',
]);

/**
 * Engine file errors cross the facade as public `RPCError`s, never as the
 * engine's raw `Error2`. The dispatcher is shared by both transports, so
 * memory and ipc then surface the identical `NOT_FOUND` code for a stale or
 * expired upload id.
 */
function rethrowFileErrorAsRpc(error: unknown): never {
  if (error instanceof Error2 && error.code === FileErrors.codes.FILE_NOT_FOUND) {
    throw new RPCError(NOT_FOUND, error.message, error.details);
  }
  throw error;
}

/**
 * Same treatment for the MCP management plane: its coded rejections cross as
 * `RPCError`s carrying the kap-server wire codes, so memory and ipc behave
 * identically (a raw `Error2` would cross ipc as a generic 50001) and both
 * match `/api/v1/mcp` — `mcp.server_not_found` → 40408, `request.invalid` /
 * `config.invalid` → 40001, `mcp.oauth_failed` → 40929.
 */
function rethrowMcpManagementErrorAsRpc(error: unknown): never {
  if (error instanceof Error2) {
    switch (error.code) {
      case ErrorCodes.MCP_SERVER_NOT_FOUND:
        throw new RPCError(MCP_SERVER_NOT_FOUND, error.message, error.details);
      case ErrorCodes.REQUEST_INVALID:
      case ErrorCodes.CONFIG_INVALID:
        throw new RPCError(REQUEST_INVALID, error.message, error.details);
      case ErrorCodes.MCP_OAUTH_FAILED:
        throw new RPCError(MCP_OAUTH_FAILED, error.message, error.details);
    }
  }
  throw error;
}

type ResolvedScope = ResolvedRouteScope;

/** Structural view of the engine's `IFileService` used by the wire adaptation. */
type FileServiceWireTarget = {
  save(source: Readable, filename: string, options?: SaveOptions): Promise<FileMeta>;
  get(fileId: string): Promise<GetResult>;
};

export function createMemoryDispatcher(
  root: ScopeLike,
  options: MemoryDispatcherOptions = {},
): MemoryDispatcher {
  const clonePayloads = options.clonePayloads ?? true;
  const clonePayload = <T>(value: T): T => (clonePayloads ? wireClone(value) : value);
  const cloneEventPayloads = options.cloneEventPayloads ?? clonePayloads;
  const cloneEvent = <T>(value: T): T => (cloneEventPayloads ? wireClone(value) : value);

  /** Mirrors kap-server's `resolveScope`, incl. main-agent materialization. */
  async function resolveScope(scope: ScopeRef): Promise<ResolvedScope> {
    if (scope.workspaceId !== undefined) {
      // An engine `WorkspaceInstance` is not a `ScopeLike` (it has no
      // `accessor.get`), so a workspace-scoped call cannot be served here. It
      // used to materialize the workspace and then answer from the root app
      // scope — silently the wrong data, and the materialized instance was
      // dropped on the floor. Refuse instead of faking it.
      throw new RPCError(
        REQUEST_INVALID,
        'workspace scope is not supported by the memory transport',
      );
    }
    const resolved = await resolveRouteScope(root, scope);
    if (resolved !== undefined) return resolved;
    if (
      scope.sessionId !== undefined &&
      getLiveSessionById(root.accessor, scope.sessionId) === undefined
    ) {
      throw new RPCError(NOT_FOUND, `session not found: ${scope.sessionId}`);
    }
    if (scope.agentId === MAIN_AGENT_ID) {
      throw new RPCError(NOT_FOUND, 'main agent was not found');
    }
    throw new RPCError(NOT_FOUND, `agent not found: ${scope.agentId}`);
  }

  function sessionInteractionView(
    resolved: ResolvedScope,
    service: string,
  ): Record<string, unknown> | undefined {
    if (resolved.kind !== 'session') return undefined;
    const sessionId = resolved.sessionId as string;
    if (service === 'sessionInteractionService') return interactionServiceView(sessionId);
    if (service === 'sessionApprovalService') return approvalServiceView(sessionId);
    if (service === 'sessionQuestionService') return questionServiceView(sessionId);
    return undefined;
  }

  function resolveService(resolved: ResolvedScope, service: string): Record<string, unknown> {
    if (
      service === 'sessionInteractionService' ||
      service === 'sessionApprovalService' ||
      service === 'sessionQuestionService'
    ) {
      const view = sessionInteractionView(resolved, service);
      if (view === undefined) {
        throw new RPCError(
          REQUEST_INVALID,
          `service not available in ${resolved.kind} scope: ${service}`,
        );
      }
      return view;
    }
    if (service === 'agentSkillService') {
      if (resolved.kind !== 'agent') {
        throw new RPCError(
          REQUEST_INVALID,
          `service not available in ${resolved.kind} scope: ${service}`,
        );
      }
      return agentSkillServiceView(resolved.handle as IAgentScopeHandle);
    }
    if (service === 'agentLoopService') {
      if (resolved.kind !== 'agent') {
        throw new RPCError(
          REQUEST_INVALID,
          `service not available in ${resolved.kind} scope: ${service}`,
        );
      }
      return agentLoopServiceView(resolved.handle as IAgentScopeHandle);
    }
    const route = resolveServiceRoute(service);
    if (route === undefined) {
      throw new RPCError(REQUEST_INVALID, `unknown service: ${service}`);
    }
    if (!isServiceAvailableInScope(route.scope, resolved.kind)) {
      throw new RPCError(
        REQUEST_INVALID,
        `service not available in ${resolved.kind} scope: ${service}`,
      );
    }
    return resolved.handle.accessor.get(route.id) as Record<string, unknown>;
  }

  /** Mirrors kap-server's WS `eventMap` per scope kind. */
  function subscribeStream(
    resolved: ResolvedScope,
    name: string,
    handler: (data: unknown) => void,
  ): IDisposable {
    if (resolved.kind === 'core' && name === 'events') {
      const bus = resolved.handle.accessor.get(IEventService);
      return bus.subscribe((event) => {
        handler(cloneEvent(event));
      });
    }
    if (resolved.kind === 'session' && name === 'interactions') {
      const sessionId = resolved.sessionId as string;
      let last = pendingIdsOfSession(sessionId).join('');
      return {
        dispose: interactions.onDidChangePending(() => {
          const next = pendingIdsOfSession(sessionId).join('');
          if (next === last) return;
          last = next;
          handler(cloneEvent(pendingInteractionsOfSession(sessionId)));
        }),
      };
    }
    if (resolved.kind === 'session' && name === 'interactions:resolved') {
      const sessionId = resolved.sessionId as string;
      const known = new Set(pendingIdsOfSession(sessionId));
      const detachChange = interactions.onDidChangePending(() => {
        for (const id of pendingIdsOfSession(sessionId)) known.add(id);
      });
      const detachResolve = interactions.onDidResolve((resolution) => {
        if (!known.delete(resolution.id)) return;
        handler(cloneEvent(resolution));
      });
      return {
        dispose: () => {
          detachChange();
          detachResolve();
        },
      };
    }
    if (resolved.kind === 'agent' && name === 'events') {
      const agent = resolved.handle;
      const bus = agent.accessor.get(IEventBus);
      const loop = agent.accessor.get(IAgentLoopService) as IAgentLoopService | undefined;
      const legacy = subscribeLegacyTurnEvents(bus, {
        agentId: agent.id,
        fallbackMessage: () => (loop === undefined ? undefined : lastUserMessage(loop.rawHistory())),
        isTurnEnding: () => loop?.snapshot().turn?.ending === true,
        snapshot: () => loop?.snapshot(),
        onEvent: (event) => {
          handler(cloneEvent(event));
        },
      });
      const subscription = bus.subscribe((event) => {
        if (event instanceof CoreLoopEvent || event.type === CoreLoopEvent.type) return;
        handler(cloneEvent(projectAgentEvent(event)));
      });
      return {
        dispose: () => {
          legacy.dispose();
          subscription.dispose();
        },
      };
    }
    throw new RPCError(REQUEST_INVALID, `unknown event stream: ${name} (${resolved.kind})`);
  }

  function subscribeSource(
    resolved: ResolvedScope,
    source: EventSourceRef,
    handler: (data: unknown) => void,
  ): IDisposable {
    if (source.kind === 'stream') {
      return subscribeStream(resolved, source.name, handler);
    }
    if (!/^on[A-Z]/.test(source.event)) {
      throw new RPCError(REQUEST_INVALID, `not an event property: ${source.event}`);
    }
    const instance = resolveService(resolved, source.service);
    const emitter = instance[source.event];
    if (typeof emitter !== 'function') {
      throw new RPCError(REQUEST_INVALID, `event not found: ${source.service}.${source.event}`);
    }
    return (emitter as (listener: (data: unknown) => void) => IDisposable).call(
      instance,
      (data) => {
        handler(cloneEvent(data));
      },
    );
  }

  return {
    async call(scope, service, method, args) {
      const resolved = await resolveScope(scope);
      const instance = resolveService(resolved, service);
      // `fileService` adapts bytes ⇄ streams: the JSON wire cannot carry
      // `save`'s Readable source or `get`'s result stream, so both cross as
      // base64 strings (the same kind of wire adaptation as
      // `modelResolver.generate` in `stream`).
      if (service === 'fileService' && method === 'save') {
        const [data, filename, options] = args as [string, string, SaveOptions | undefined];
        const files = instance as FileServiceWireTarget;
        try {
          const meta = await files.save(
            Readable.from(Buffer.from(data, 'base64')),
            filename,
            options,
          );
          return clonePayload(meta);
        } catch (error) {
          rethrowFileErrorAsRpc(error);
        }
      }
      if (service === 'fileService' && method === 'get') {
        const [fileId] = args as [string];
        const files = instance as FileServiceWireTarget;
        try {
          const { meta, stream } = await files.get(fileId);
          const chunks: Buffer[] = [];
          for await (const chunk of stream()) {
            chunks.push(Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk as Uint8Array));
          }
          return { meta: clonePayload(meta), data: Buffer.concat(chunks).toString('base64') };
        } catch (error) {
          rethrowFileErrorAsRpc(error);
        }
      }
      const member = instance[method];
      if (member === undefined) {
        throw new RPCError(REQUEST_INVALID, `method not found: ${service}.${method}`);
      }
      if (typeof member !== 'function') {
        return clonePayload(member);
      }
      const clonedArgs = clonePayloads ? args.map(wireClone) : args;
      const callArgs = AGENT_CONTEXT_SERVICES.has(service)
        ? [agentContextOf(resolved.handle as IAgentScopeHandle), ...clonedArgs]
        : clonedArgs;
      try {
        const result = await (member as (...a: unknown[]) => unknown).apply(instance, callArgs);
        return clonePayload(result);
      } catch (error) {
        if (service === 'modelsDevImport' && error instanceof Error2) {
          throw new RPCError(REQUEST_INVALID, error.message, error.details);
        }
        if (service === MCP_MANAGEMENT_SERVICE) {
          rethrowMcpManagementErrorAsRpc(error);
        }
        if (error instanceof Error2 && error.code === ErrorCodes.PROMPT_ID_CONFLICT) {
          throw new RPCError(PROMPT_ID_CONFLICT, error.message, error.details);
        }
        if (
          service === 'agentLoopService' &&
          method === 'submit' &&
          error instanceof Error2 &&
          error.code === ErrorCodes.TURN_AGENT_BUSY
        ) {
          throw new RPCError(REQUEST_INVALID, error.message, { code: error.code });
        }
        throw error;
      }
    },

    stream(scope, service, method, args, options?): AsyncIterable<unknown> {
      // Special case: modelResolver.generate routes to IModelCatalog.generate
      // (which owns credential recovery); the dispatcher only supplies the
      // abort signal so client cancellation still reaches the request.
      if (service === 'modelResolver' && method === 'generate') {
        return {
          [Symbol.asyncIterator]() {
            let source: AsyncIterator<unknown> | undefined;
            let started: Promise<void> | undefined;
            let settled = false;
            const controller = new AbortController();
            const signal = options?.signal;
            const onAbort = (): void => {
              controller.abort();
            };
            if (signal !== undefined) {
              if (signal.aborted) controller.abort();
              else signal.addEventListener('abort', onAbort, { once: true });
            }
            const detachSignal = (): void => {
              signal?.removeEventListener('abort', onAbort);
            };

            const ensureStarted = (): Promise<void> => {
              started ??= (async () => {
                const resolved = await resolveScope(scope);
                const catalog = resolveService(resolved, 'modelResolver');
                const [modelId, input, params] = args;
                const iterable = (
                  catalog as {
                    generate(
                      id: string,
                      input: unknown,
                      signal: AbortSignal,
                      params: unknown,
                    ): AsyncIterable<unknown>;
                  }
                ).generate(
                  modelId as string,
                  clonePayload(input),
                  controller.signal,
                  clonePayload(params),
                );
                source = iterable[Symbol.asyncIterator]();
              })();
              return started;
            };

            return {
              async next() {
                await ensureStarted();
                try {
                  const result = await source!.next();
                  if (result.done) {
                    settled = true;
                    detachSignal();
                    return { done: true, value: undefined };
                  }
                  return { done: false, value: clonePayload(result.value) };
                } catch (error) {
                  detachSignal();
                  throw error;
                }
              },
              async return(value?: unknown) {
                if (!settled) {
                  settled = true;
                  detachSignal();
                  controller.abort();
                  await source?.return?.(value);
                }
                return { done: true as const, value: undefined };
              },
            };
          },
        };
      }

      // The underlying service method returns an AsyncIterable; we wire-clone
      // each yielded chunk so in-process consumers observe the same data as
      // networked ones.
      return {
        [Symbol.asyncIterator]() {
          let source: AsyncIterator<unknown> | undefined;
          let started: Promise<void> | undefined;

          const ensureStarted = (): Promise<void> => {
            started ??= (async () => {
              const resolved = await resolveScope(scope);
              const instance = resolveService(resolved, service);
              const member = instance[method];
              if (member === undefined) {
                throw new RPCError(REQUEST_INVALID, `method not found: ${service}.${method}`);
              }
              if (typeof member !== 'function') {
                throw new RPCError(REQUEST_INVALID, `not a streaming method: ${service}.${method}`);
              }
              const clonedArgs = clonePayloads ? args.map(wireClone) : args;
              const iterable = (member as (...a: unknown[]) => unknown).apply(
                instance,
                clonedArgs,
              ) as AsyncIterable<unknown>;
              source = iterable[Symbol.asyncIterator]();
            })();
            return started;
          };

          return {
            async next() {
              await ensureStarted();
              const result = await source!.next();
              if (result.done) return { done: true, value: undefined };
              return { done: false, value: clonePayload(result.value) };
            },
            async return(value?: unknown) {
              await source?.return?.(value);
              return { done: true as const, value: undefined };
            },
          };
        },
      };
    },

    listen(scope, source, handler, onError) {
      // Scope resolution can be async (main-agent materialization); the
      // subscription attaches once settled. Disposing early cancels it.
      let inner: IDisposable | undefined;
      let disposed = false;
      void resolveScope(scope).then(
        (resolved) => {
          if (disposed) return;
          try {
            inner = subscribeSource(resolved, source, handler);
          } catch (error) {
            onError?.(error instanceof Error ? error : new Error(String(error)));
          }
        },
        (error: unknown) => {
          onError?.(error instanceof Error ? error : new Error(String(error)));
        },
      );
      return {
        dispose: () => {
          disposed = true;
          inner?.dispose();
        },
      };
    },
  };
}
