import { renderPrompt } from '#/_base/utils/render-prompt';
import { acquireOrWhenReady, type IAgentEnvironmentService, pinnedGeneration } from '#/agent/environmentBinding/agentEnvironment';
import type { IImageLimitsService } from '#/agent/media/imageLimits';
import type { IMediaReadContext } from '#/agent/media/mediaReadContext';
import type { ISessionMediaStore } from '#/agent/media/sessionMediaStore';
import {
  buildDaemonFileUrl,
  isDaemonFileUrl,
  parseDaemonFileUrl,
  type MediaDeliveryBudget,
} from '#/agent/media/mediaRef';
import { MEDIA_SNIFF_BYTES, detectFileType, sniffImageDimensions } from '#/agent/media/file-type';
import {
  MAX_IMAGE_DECODE_BYTES,
  cropImageForModel,
  isRecodableImage,
  type ImageCropRegion,
} from '#/agent/media/image-compress';
import {
  buildImageConversionGuidance,
  buildOversizedImageConversionGuidance,
  isModelAcceptedImageMime,
} from '#/agent/media/image-format-policy';
import { attachmentFileSource, environmentFileSource, withAttachmentLocation, type FileReadSource } from '#/agent/tools/fileReadSource';
import type { ITelemetryService } from '#/app/telemetry/telemetry';
import { EnvironmentWorkspaceView } from '#/environment/environmentWorkspaceView';
import { isUnknownCapability, type ModelCapability } from '#/llm-adapter/contract/capability';
import type { HostEnvironmentInfo } from '#/os/interface/hostEnvironment';
import type { HostFileHead, IHostFileSystem } from '#/os/interface/hostFileSystem';
import { isHostFsNotDirectory, isHostFsNotFound } from '#/os/interface/hostFsErrors';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields, NativeAgentTool } from '#/agent/toolExecutor/toolExecutor';
import {
  toolResultToReturn,
  type AgentToolPrepared,
} from '#/agent/toolExecutor/toolPrepared';
import { toInputJsonSchema } from '#/tool/input-schema';
import { resolvePathAccessPath, type WorkspaceConfig } from '#/tool/path-access';
import { literalRulePattern, matchesGlobRuleSubject, matchesPathRuleSubject } from '#/tool/rule-match';
import {
  RepoMutations,
  ToolAccesses,
  ToolSideEffects,
} from '#/tool/toolContract';
import { providerImagePolicy } from '#human/llm/media/image-formats';
import type { ContentPart } from '#human/llm/message';

import {
  MAX_MEDIA_BYTES,
  MAX_MEDIA_MEGABYTES,
  READ_MEDIA_FILE_TOOL_NAME,
  ReadMediaFileInputSchema,
  type ReadMediaFileInput,
  type VideoUploader,
} from './read-media-file';
import readMediaDescriptionHead from './read-media.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';
import type { ToolInputDisplay } from '#/tool/toolInputDisplay';

export interface MediaReadRegion {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface MediaReadArgs {
  readonly path: string;
  readonly region?: MediaReadRegion;
  readonly full_resolution?: boolean;
}

export interface MediaReadContext {
  readonly capabilities: ModelCapability;
  readonly videoUploader?: VideoUploader;
  readonly inlineVideoSupported: boolean;
  readonly providerType?: string;
  readonly telemetry?: ITelemetryService;
  readonly imageLimits: IImageLimitsService;
  readonly attachmentStore?: ISessionMediaStore;
}

interface ImageDelivery {
  readonly kind: 'crop' | 'full';
  readonly region?: ImageCropRegion;
  readonly nativeResolution?: boolean;
}

function buildMediaNote(input: {
  readonly kind: 'image' | 'video' | 'document';
  readonly mimeType: string;
  readonly byteSize: number;
  readonly dimensions: { readonly width: number; readonly height: number } | null;
  readonly delivery?: ImageDelivery;
}): string {
  const parts: string[] = [
    `Read ${input.kind} file.`,
    `Mime type: ${input.mimeType}.`,
    `Size: ${String(input.byteSize)} bytes.`,
  ];
  if (input.kind === 'image' && input.dimensions) {
    parts.push(
      `Original dimensions: ${String(input.dimensions.width)}x${String(input.dimensions.height)} pixels.`,
    );
  }
  const delivery = input.delivery;
  if (delivery?.kind === 'crop' && delivery.region) {
    const { x, y, width, height } = delivery.region;
    if (delivery.nativeResolution === true) {
      parts.push(
        `Showing region (x=${String(x)}, y=${String(y)}, width=${String(width)}, height=${String(height)}) ` +
          'of the original image at native resolution.',
        'To output coordinates in original-image pixels, locate them within this crop and add ' +
          `the region offset (x=${String(x)}, y=${String(y)}).`,
      );
    } else {
      parts.push(
        `Showing region (x=${String(x)}, y=${String(y)}, width=${String(width)}, height=${String(height)}) ` +
          'of the original image.',
        'To output coordinates in original-image pixels, output relative coordinates within this crop first, ' +
          `scale by the region size (${String(width)}x${String(height)}), and add ` +
          `the region offset (x=${String(x)}, y=${String(y)}).`,
      );
    }
  } else if (delivery?.kind === 'full') {
    parts.push('Shown at native resolution; no downscaling applied.');
  }
  if (input.kind === 'image' && input.dimensions && delivery?.kind !== 'crop') {
    parts.push(
      'If you need to output coordinates, output relative coordinates first ' +
        'and compute absolute coordinates using the original image size.',
    );
  }
  if (input.kind !== 'document') {
    parts.push('If you generate or edit images or videos, read the result back to verify it.');
  }
  return `<system>${parts.join(' ')}</system>`;
}

function buildImageDecodeLimitError(finalBytes: number): string {
  return (
    `Image is too large to process safely for region or full_resolution (${String(finalBytes)} bytes; ` +
    `safe decode limit ${String(MAX_IMAGE_DECODE_BYTES)} bytes). ` +
    'The original image was not sent to the model. Do not retry the same file unchanged. ' +
    'Use Bash or an available image-processing tool to create a smaller copy or crop the needed ' +
    'region into a separate image, then call Read on the resulting file.'
  );
}

export async function executeMediaRead(
  ctx: MediaReadContext,
  args: MediaReadArgs,
  source: FileReadSource,
  env: HostEnvironmentInfo | undefined,
  header: Uint8Array,
  signal?: AbortSignal,
  fallbackAttachmentStore?: ISessionMediaStore,
): Promise<AgentToolResultData> {
  const telemetry = ctx.telemetry;
  const telemetrySource = 'read_media';
  const safePath = source.name;
  const fs: Pick<IHostFileSystem, 'stat' | 'readBytes'> = {
    stat: () => source.stat(),
    readBytes: () => source.readBytes(),
  };

  try {
    signal?.throwIfAborted();
    const fileType = detectFileType(safePath, header, 'media');

    if (fileType.kind === 'text') {
      return {
        isError: true,
        output: `"${args.path}" is a text file. Use Read without region or full_resolution to read text files.`,
      };
    }
    if (fileType.kind === 'unknown') {
      return {
        isError: true,
        output:
          `"${args.path}" is not a supported image or video file. ` +
          'Use Read for text files, or Bash or an MCP tool for other binary formats.',
      };
    }

    const capabilitiesUnknown = isUnknownCapability(ctx.capabilities);
    if (fileType.kind === 'image' && !ctx.capabilities.image_in && !capabilitiesUnknown) {
      return {
        isError: true,
        output:
          'The current model does not support image input. ' +
          'Tell the user to use a model with image input capability.',
      };
    }
    if (
      fileType.kind === 'image' &&
      !isModelAcceptedImageMime(fileType.mimeType, ctx.providerType)
    ) {
      return {
        isError: true,
        output: buildImageConversionGuidance(args.path, fileType.mimeType, env?.osKind),
      };
    }
    if (fileType.kind === 'video' && !ctx.capabilities.video_in && !capabilitiesUnknown) {
      return {
        isError: true,
        output:
          'The current model does not support video input. ' +
          'Tell the user to use a model with video input capability.',
      };
    }
    if (fileType.kind === 'document' && !ctx.capabilities.pdf_in && !capabilitiesUnknown) {
      return {
        isError: true,
        output:
          'The current model does not support PDF input. ' +
          'Tell the user to use a model with PDF input capability, ' +
          'or convert the file to text first.',
      };
    }

    const stat = await fs.stat(safePath);
    if (stat.size === 0) {
      return { isError: true, output: `"${args.path}" is empty.` };
    }
    if (stat.size > MAX_MEDIA_BYTES) {
      return {
        isError: true,
        output:
          `"${args.path}" is ${String(stat.size)} bytes, which exceeds the ` +
          `maximum ${String(MAX_MEDIA_MEGABYTES)}MB for media files.`,
      };
    }

    if (
      (fileType.kind === 'video' || fileType.kind === 'document') &&
      (args.region !== undefined || args.full_resolution === true)
    ) {
      return {
        isError: true,
        output: 'region and full_resolution apply only to image files.',
      };
    }

    if (
      fileType.kind === 'image' &&
      stat.size > MAX_IMAGE_DECODE_BYTES &&
      (args.region !== undefined || args.full_resolution === true)
    ) {
      return {
        isError: true,
        output: buildImageDecodeLimitError(stat.size),
      };
    }

    const data = Buffer.from(await fs.readBytes(safePath));
    let dimensions = fileType.kind === 'image' ? sniffImageDimensions(data) : null;
    let partDimensions = dimensions;
    let mediaBytes: Uint8Array = data;
    let mediaMimeType: string = fileType.mimeType;
    let delivery: ImageDelivery | undefined;
    let deliveryBudget: MediaDeliveryBudget | undefined;
    if (fileType.kind === 'image') {
      if (args.region !== undefined) {
        const outcome = await cropImageForModel(data, fileType.mimeType, args.region, {
          signal,
          telemetry,
          telemetrySource,
        });
        if (!outcome.ok) {
          return {
            isError: true,
            output: `Cannot read region from "${args.path}": ${outcome.error}`,
          };
        }
        mediaBytes = outcome.data;
        mediaMimeType = outcome.mimeType;
        partDimensions =
          outcome.width > 0 && outcome.height > 0
            ? { width: outcome.width, height: outcome.height }
            : null;
        const nativeResolution = args.full_resolution === true;
        delivery = {
          kind: 'crop',
          region: outcome.region,
          nativeResolution,
        };
        dimensions = { width: outcome.originalWidth, height: outcome.originalHeight };
        if (nativeResolution) deliveryBudget = 'original';
      } else if (args.full_resolution === true) {
        delivery = { kind: 'full' };
        deliveryBudget = 'original';
      } else if (!isRecodableImage(data, fileType.mimeType)) {
        const inlineLimit = Math.max(
          ctx.imageLimits.readByteBudget(),
          providerImagePolicy(ctx.providerType).inlineByteBudget,
        );
        if (data.length > inlineLimit) {
          return {
            isError: true,
            output: buildOversizedImageConversionGuidance(
              args.path,
              fileType.mimeType,
              env?.osKind ?? '',
              data.length,
              inlineLimit,
            ),
          };
        }
      }
    }
    let mediaPart: ContentPart;
    if (fileType.kind === 'image' || fileType.kind === 'video') {
      const store = ctx.attachmentStore ?? fallbackAttachmentStore;
      const storedBytes = fileType.kind === 'image' ? mediaBytes : data;
      const storedMime = fileType.kind === 'image' ? mediaMimeType : fileType.mimeType;
      let reference: string;
      if (store !== undefined) {
        const storedUrl = await store.put({
          bytes: storedBytes,
          mimeType: storedMime,
          filename: safePath.split(/[\\/]/).at(-1) ?? safePath,
          signal,
        });
        const storedFileId = parseDaemonFileUrl(storedUrl)?.fileId;
        reference = deliveryBudget !== undefined && storedFileId !== undefined
          ? buildDaemonFileUrl(storedFileId, { budget: deliveryBudget })
          : storedUrl;
      } else {
        reference = `data:${storedMime};base64,${Buffer.from(storedBytes).toString('base64')}`;
      }
      mediaPart =
        fileType.kind === 'image'
          ? {
              type: 'image_url',
              imageUrl: {
                url: reference,
                ...(partDimensions !== null && partDimensions.width > 0 && partDimensions.height > 0
                  ? { dimensions: { width: partDimensions.width, height: partDimensions.height } }
                  : {}),
              },
            }
          : {
              type: 'video_url',
              videoUrl: { url: reference },
            };
    } else {
      mediaPart = {
        type: 'document_url',
        documentUrl: {
          url: `data:${fileType.mimeType};base64,${data.toString('base64')}`,
          mimeType: fileType.mimeType,
          name: safePath,
        },
      };
    }

    const tag = fileType.kind === 'image' ? 'image' : fileType.kind;
    const openText = `<${tag} path="${safePath}">`;
    const closeText = `</${tag}>`;

    const note = buildMediaNote({
      kind: fileType.kind,
      mimeType: fileType.mimeType,
      byteSize: stat.size,
      dimensions,
      delivery,
    });

    const output: ContentPart[] = [
      { type: 'text', text: openText },
      mediaPart,
      { type: 'text', text: closeText },
    ];

    return { output, note, isError: false };
  } catch (error) {
    if (signal?.aborted) throw error;
    return {
      isError: true,
      output: `Failed to read ${args.path}: ${error instanceof Error ? error.message : String(error)}`,
    };
  }
}

function buildDescription(): string {
  return [
    renderPrompt(readMediaDescriptionHead, { MAX_MEDIA_MEGABYTES }),
    '- This tool supports image and video files.',
  ].join('\n');
}

type ToolExecution =
  | AgentToolResultData
  | {
      readonly accesses?: ToolAccesses;
      readonly description?: string;
      readonly display?: ToolInputDisplay;
      readonly approvalRule: string;
      readonly matchesRule?: (ruleArgs: string) => boolean;
      readonly execute: (ctx: { readonly signal: AbortSignal }) => Promise<AgentToolResultData>;
    };

export interface ReadMediaFilePrepared extends AgentToolPrepared {
  readonly run: (signal: AbortSignal) => Promise<AgentToolResultData>;
}

export class ReadMediaFileTool implements NativeAgentTool<ReadMediaFileInput, ReadMediaFilePrepared> {
  declare readonly _serviceBrand: undefined;
  readonly name = READ_MEDIA_FILE_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description = buildDescription();
  readonly parameters: Record<string, unknown> = toInputJsonSchema(ReadMediaFileInputSchema);

  constructor(
    private readonly environment: IAgentEnvironmentService,
    private readonly workspace: WorkspaceConfig,
    private readonly mediaRead: IMediaReadContext,
    private readonly attachmentStore: ISessionMediaStore,
    private readonly telemetry?: ITelemetryService,
  ) {}

  private workspaceConfig(view: EnvironmentWorkspaceView): WorkspaceConfig {
    return { workspaceDir: view.workDir, additionalDirs: view.additionalDirs };
  }

  async prepare({ args }: ToolPrepareContext<ReadMediaFileInput>): Promise<ToolPreparation<ReadMediaFilePrepared>> {
    const execution = await this.buildExecution(args);
    if ('execute' in execution) {
      return {
        type: 'execute',
        prepared: {
          accesses: execution.accesses,
          description: execution.description,
          display: execution.display,
          approvalRule: execution.approvalRule,
          matchesRule: execution.matchesRule,
          run: (signal) =>
            execution.execute({
              signal,
              turnId: 0,
              toolCallId: '',
            } as { readonly signal: AbortSignal }),
        },
      };
    }
    return {
      type: 'synthetic',
      prepared: { approvalRule: this.name, run: () => Promise.resolve(execution) },
      result: toolResultToReturn(execution, this.name),
    };
  }

  async execute(
    ctx: ToolExecuteContext<ReadMediaFileInput, AgentToolContext, AgentToolFields, ReadMediaFilePrepared>,
  ): Promise<ToolReturn> {
    const result = await ctx.prepared.run(ctx.signal);
    const brief = (result as AgentToolResultData & { readonly brief?: string }).brief;
    if (brief !== undefined) ctx.set({ brief });
    if (result.note !== undefined) ctx.set({ note: result.note });
    if (result.truncated !== undefined) ctx.set({ truncated: result.truncated });
    if (result.spill !== undefined) ctx.set({ spill: result.spill });
    if (result.isError !== undefined) ctx.set({ isError: result.isError });
    if (result.delivery !== undefined) ctx.set({ delivery: result.delivery });
    return toolResultToReturn(result, this.name);
  }

  private async buildExecution(args: ReadMediaFileInput): Promise<ToolExecution> {
    if (!args.path) {
      return { isError: true, output: 'File path cannot be empty.' };
    }
    if (isDaemonFileUrl(args.path)) {
      let source: FileReadSource;
      try {
        source = await attachmentFileSource(args.path, this.attachmentStore);
      } catch (error) {
        return { isError: true, output: error instanceof Error ? error.message : String(error) };
      }
      return {
        accesses: ToolAccesses.readFile(source.localPath ?? args.path),
        description: `Reading media: ${args.path}`,
        display: { kind: 'file_io', operation: 'read', path: source.localPath ?? args.path },
        approvalRule: literalRulePattern(this.name, args.path),
        matchesRule: (ruleArgs) => matchesGlobRuleSubject(ruleArgs, args.path),
        execute: async ({ signal }) =>
          withAttachmentLocation(
            await this.executeSource(args, source, undefined, signal),
            source,
          ),
      };
    }
    const resolutionLease = await acquireOrWhenReady(this.environment, ['fs']);
    try {
      const inspected = resolutionLease.environment;
      const expectedGeneration = pinnedGeneration(inspected);
      const view = new EnvironmentWorkspaceView(inspected, {
        workDir: this.workspace.workspaceDir,
        additionalDirs: this.workspace.additionalDirs,
      });
      const env = { _serviceBrand: undefined, ...view.host, ready: Promise.resolve() };
      const workspace = this.workspaceConfig(view);
      const path = resolvePathAccessPath(args.path, {
        env,
        shellPathBridge: view.shellPathBridge,
        workspace,
        operation: 'read',
      });
      return {
        accesses: ToolAccesses.readFile(path),
        description: `Reading media: ${args.path}`,
        display: { kind: 'file_io', operation: 'read', path },
        approvalRule: literalRulePattern(this.name, path),
        matchesRule: (ruleArgs) =>
          matchesPathRuleSubject(ruleArgs, path, {
            cwd: workspace.workspaceDir,
            pathClass: env.pathClass,
            homeDir: env.homeDir,
          }),
        execute: async ({ signal }) => {
          const lease = await acquireOrWhenReady(this.environment, ['fs']);
          try {
            if (
              expectedGeneration !== undefined &&
              lease.environment.identity.generation !== expectedGeneration
            ) {
              return {
                isError: true,
                output: 'Environment changed before execution. Retry the tool call.',
              };
            }
            const fs = lease.environment.fs;
            if (fs === undefined) {
              return {
                isError: true,
                output: 'Environment does not expose a filesystem.',
              };
            }
            return await this.executeSource(
              args,
              environmentFileSource(fs, path),
              lease.environment.host,
              signal,
            );
          } finally {
            lease.dispose();
          }
        },
      };
    } finally {
      resolutionLease.dispose();
    }
  }

  private async executeSource(
    args: ReadMediaFileInput,
    source: FileReadSource,
    env: HostEnvironmentInfo | undefined,
    signal?: AbortSignal,
  ): Promise<AgentToolResultData> {
    const mediaCtx = this.mediaRead.getMediaReadContext();
    if (mediaCtx === undefined) {
      return { isError: true, output: 'Media reading is unavailable in the current runtime.' };
    }
    try {
      signal?.throwIfAborted();
      let head: HostFileHead;
      try {
        head = await source.readHead(MEDIA_SNIFF_BYTES);
      } catch (error) {
        if (isHostFsNotFound(error) || isHostFsNotDirectory(error)) {
          return { isError: true, output: `"${args.path}" does not exist.` };
        }
        throw error;
      }
      if (!head.stat.isFile) {
        return { isError: true, output: `"${args.path}" is not a file.` };
      }
      const ctx =
        mediaCtx.telemetry === undefined && this.telemetry !== undefined
          ? { ...mediaCtx, telemetry: this.telemetry }
          : mediaCtx;
      return await executeMediaRead(ctx, args, source, env, head.bytes, signal, this.attachmentStore);
    } catch (error) {
      if (signal?.aborted) throw error;
      return {
        isError: true,
        output: error instanceof Error ? error.message : String(error),
      };
    }
  }
}
