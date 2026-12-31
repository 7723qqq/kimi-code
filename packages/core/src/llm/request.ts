import type { ResolvedEndpoint } from '@moonshot-ai/core/llm/endpoint';
import type { MediaKind, Message, ToolDescription } from '@moonshot-ai/core/llm/message';
import type { LlmPolicy } from '@moonshot-ai/core/llm/policy/policy';
import type { Protocol, ProtocolName } from '@moonshot-ai/core/llm/protocol/protocol';

export type LlmFetch = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

export const SYSTEM_PROMPT_DYNAMIC_BOUNDARY = '__SYSTEM_PROMPT_DYNAMIC_BOUNDARY__';

export interface SplitSystemPrompt {
  readonly staticPart: string;
  readonly dynamicPart: string;
}

export function splitSystemPrompt(system: string): SplitSystemPrompt {
  const index = system.indexOf(SYSTEM_PROMPT_DYNAMIC_BOUNDARY);
  if (index === -1) return { staticPart: system, dynamicPart: '' };
  return {
    staticPart: system.slice(0, index).trimEnd(),
    dynamicPart: system.slice(index + SYSTEM_PROMPT_DYNAMIC_BOUNDARY.length).trimStart(),
  };
}

export function stripSystemPromptBoundary(system: string): string {
  const index = system.indexOf(SYSTEM_PROMPT_DYNAMIC_BOUNDARY);
  if (index === -1) return system;
  const staticPart = system.slice(0, index).trimEnd();
  const dynamicPart = system.slice(index + SYSTEM_PROMPT_DYNAMIC_BOUNDARY.length).trimStart();
  if (dynamicPart.length === 0) return staticPart;
  if (staticPart.length === 0) return dynamicPart;
  return `${staticPart}\n\n${dynamicPart}`;
}

export interface ModelCapability {
  readonly image_in?: boolean;
  readonly video_in?: boolean;
  readonly audio_in?: boolean;
  readonly thinking?: boolean;
  readonly tool_use?: boolean;
  readonly pdf_in?: boolean;
  readonly dynamically_loaded_tools?: boolean;
}

const MEDIA_CAPABILITY = {
  image: 'image_in',
  audio: 'audio_in',
  video: 'video_in',
} as const satisfies Record<MediaKind, keyof ModelCapability>;

export function capabilityAccepts(capability: ModelCapability | undefined, kind: MediaKind): boolean {
  return capability?.[MEDIA_CAPABILITY[kind]] === true;
}

export interface ModelThinkingMetadata {
  readonly supportEfforts?: readonly string[];
  readonly defaultEffort?: string;
  readonly offEffort?: string;
  readonly alwaysThinking?: boolean;
  readonly adaptiveThinking?: boolean;
}

export interface LlmModelSpec {
  readonly provider: string;
  readonly name: string;
  readonly capability?: ModelCapability;
  readonly thinking?: ModelThinkingMetadata;
  readonly maxContextSize?: number;
  readonly maxInputSize?: number;
}

export type ThinkingEffort = 'off' | 'on' | (string & {});

export interface ThinkingRequestOptions {
  readonly effort: ThinkingEffort;
  readonly keep?: string;
  readonly persistent?: boolean;
}

export type JsonSchemaObject = Record<string, unknown>;

export interface JsonObjectResponseFormat {
  readonly type: 'json_object';
}

export interface JsonSchemaResponseFormat {
  readonly type: 'json_schema';
  readonly jsonSchema: {
    readonly name: string;
    readonly schema: JsonSchemaObject;
    readonly strict?: boolean;
    readonly description?: string;
  };
}

export type ResponseFormat = JsonObjectResponseFormat | JsonSchemaResponseFormat;

export interface LlmSampling {
  readonly temperature?: number;
  readonly topP?: number;
  readonly topK?: number;
  readonly stop?: readonly string[];
  readonly seed?: number;
  readonly presencePenalty?: number;
  readonly frequencyPenalty?: number;
}

export interface LlmRequestModel {
  readonly spec: LlmModelSpec;
  readonly thinking?: ThinkingRequestOptions;
  readonly maxOutputTokens?: number | 'none';
  readonly responseFormat?: ResponseFormat;
  readonly sampling?: LlmSampling;
  readonly cacheKey?: string;
}

export interface LlmCredential {
  readonly apiKey?: string;
  readonly headers?: Record<string, string>;
}

export interface LlmCredentialProvider {
  resolve(): Promise<LlmCredential | undefined> | LlmCredential | undefined;
  canRecover?(error: unknown): boolean;
  invalidate?(): void;
}

export interface LlmFileInput {
  readonly kind: MediaKind;
  readonly data: Uint8Array;
  readonly mimeType: string;
  readonly filename?: string;
}

export interface UploadedMedia {
  readonly url: string;
  readonly id?: string;
  readonly expiresAt?: number;
}

export class MediaUploadFailedError extends Error {}

export interface LlmFiles {
  readonly kinds: ReadonlySet<MediaKind>;
  readonly upload: (
    file: LlmFileInput,
    ctx: { readonly endpoint: ResolvedEndpoint; readonly signal: AbortSignal },
  ) => Promise<UploadedMedia>;
  readonly hasFailed?: (
    id: string,
    ctx: { readonly endpoint: ResolvedEndpoint; readonly signal: AbortSignal },
  ) => Promise<boolean>;
}

export interface LlmEndpoint {
  readonly baseUrl?: string;
  readonly headers?: Record<string, string>;
  readonly credentials?: LlmCredentialProvider;
  readonly defaultBaseUrl?: string;
  readonly clientFactory?: (endpoint: ResolvedEndpoint) => unknown;
  readonly fetch?: LlmFetch;
  readonly files?: LlmFiles;
}

export function modelKey(model: LlmModelSpec, endpoint: LlmEndpoint | undefined): string {
  return endpoint?.baseUrl === undefined ? model.name : `${endpoint.baseUrl}#${model.name}`;
}

export function passthroughKey(model: LlmModelSpec, endpoint: LlmEndpoint | undefined): string {
  const baseUrl = (endpoint?.baseUrl ?? endpoint?.defaultBaseUrl)?.replace(/\/+$/, '');
  return baseUrl === undefined || baseUrl === '' ? model.name : `${baseUrl}#${model.name}`;
}

export interface LlmProtocolBinding<TOptions = any> {
  readonly base: Protocol<TOptions>;
  readonly name?: ProtocolName;
  readonly options?: TOptions;
  readonly stream?: boolean;
  readonly recoveryKey?: string;
}

export interface LlmRequestProfile {
  readonly systemPrompt?: string;
  readonly tools?: readonly ToolDescription[];
}

export interface LlmRequestContent {
  readonly messages: readonly Message[];
  readonly usedTokens?: number;
}

export interface LlmRequestAttributes {
  readonly kind?: 'loop' | 'compaction' | 'prediction' | (string & {});
  readonly turnId?: number;
  readonly step?: number;
  readonly modelAlias?: string;
  readonly providerType?: string;
  readonly logFields?: Readonly<Record<string, unknown>>;
  readonly promptCacheProbe?: 'compaction';
  readonly compactionMetadata?: boolean;
}

export interface LlmRequest {
  readonly protocol: LlmProtocolBinding;
  readonly endpoint?: LlmEndpoint;
  readonly model: LlmRequestModel;
  readonly profile?: LlmRequestProfile;
  readonly content: LlmRequestContent;
  readonly policy?: LlmPolicy;
  readonly attributes?: LlmRequestAttributes;
}
