import type { IImageLimitsService } from '#/agent/media/imageLimits';
import type { ISessionMediaStore } from '#/agent/media/sessionMediaStore';
import {
  buildDaemonFileUrl,
  parseDaemonFileUrl,
  type MediaDeliveryBudget,
} from '#/agent/media/mediaRef';
import { detectFileType, sniffImageDimensions } from '#/agent/media/file-type';
import {
  IMAGE_BYTE_BUDGET,
  MAX_IMAGE_DECODE_BYTES,
  cropImageForModel,
  formatByteSize,
  isRecodableImage,
  verifyImageDecodable,
  type ImageCropRegion,
} from '#/agent/media/image-compress';
import {
  buildImageConversionGuidance,
  buildOversizedImageConversionGuidance,
  isModelAcceptedImageMime,
} from '#/agent/media/image-format-policy';
import { inlineVideoPart, isMediaUploadAuthError } from '#/agent/media/videoUpload';
import type { FileReadSource } from '#/agent/tools/fileReadSource';
import type { ITelemetryService } from '#/app/telemetry/telemetry';
import { isUnknownCapability, type ModelCapability } from '#/llm-adapter/contract/capability';
import { VideoUploadUnsupportedError } from '#/llm-adapter/contract/errors';
import type { HostEnvironmentInfo } from '#/os/interface/hostEnvironment';
import type { IHostFileSystem } from '#/os/interface/hostFileSystem';
import type { ExecutableToolResult } from '#/tool/toolContract';
import { providerImagePolicy } from '#human/llm/media/image-formats';
import type { ContentPart } from '#human/llm/message';

import { MAX_MEDIA_BYTES, MAX_MEDIA_MEGABYTES, type VideoUploader } from './read-media-file';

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
  readonly width: number;
  readonly height: number;
  readonly region?: ImageCropRegion;
  readonly resized?: boolean;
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
    parts.push(
      `Showing region (x=${String(x)}, y=${String(y)}, width=${String(width)}, height=${String(height)}) ` +
        `of the original image${
          delivery.resized === true
            ? `, downsampled to ${String(delivery.width)}x${String(delivery.height)} pixels`
            : ' at native resolution'
        }.`,
      delivery.resized === true
        ? `Map crop pixels (u, v) to original pixels: x = ${String(x)} + u * ${String(width)}/${String(delivery.width)}, y = ${String(y)} + v * ${String(height)}/${String(delivery.height)}.`
        : `For original-image coordinates, add the region offset (x=${String(x)}, y=${String(y)}) to crop pixels.`,
    );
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

function buildImageDeliveryLimitError(input: {
  readonly finalBytes: number;
  readonly byteLimit: number;
  readonly maxEdge: number;
}): string {
  return (
    `Image is too large to send safely after compression (${String(input.finalBytes)} bytes; ` +
    `limit ${String(input.byteLimit)} bytes and ${String(input.maxEdge)}px on the longest edge). ` +
    'The original image was not sent to the model. Do not retry the same file unchanged. ' +
    'Use Bash or an available image-processing tool to create a smaller copy within both limits, ' +
    'then call Read on the smaller copy.'
  );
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

function buildFullResolutionLimitError(
  path: string,
  finalBytes: number,
  inlineByteBudget: number,
): string {
  return (
    `"${path}" is ${String(finalBytes)} bytes (${formatByteSize(finalBytes)}), ` +
    `over the ${String(inlineByteBudget)}-byte (${formatByteSize(inlineByteBudget)}) ` +
    'per-image limit, so full_resolution cannot be honored. ' +
    'Use region to view a crop at full fidelity instead.'
  );
}

function shouldSurfaceVideoUploadError(error: unknown, inlineVideoSupported: boolean): boolean {
  if (error instanceof VideoUploadUnsupportedError) return !inlineVideoSupported;
  return isMediaUploadAuthError(error);
}

async function videoContentPart(
  ctx: MediaReadContext,
  data: Buffer,
  mimeType: string,
  safePath: string,
  signal?: AbortSignal,
): Promise<ContentPart> {
  signal?.throwIfAborted();
  if (ctx.videoUploader !== undefined) {
    try {
      return await ctx.videoUploader(
        {
          data,
          mimeType,
          filename: safePath.split(/[\\/]/).at(-1),
        },
        { signal },
      );
    } catch (error) {
      if (signal?.aborted) throw error;
      if (shouldSurfaceVideoUploadError(error, ctx.inlineVideoSupported)) throw error;
    }
  }
  return inlineVideoPart(data, mimeType);
}

export async function executeMediaRead(
  ctx: MediaReadContext,
  args: MediaReadArgs,
  source: FileReadSource,
  env: HostEnvironmentInfo | undefined,
  header: Uint8Array,
  signal?: AbortSignal,
  fallbackAttachmentStore?: ISessionMediaStore,
): Promise<ExecutableToolResult> {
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

    const imageDeliveryLimits = {
      byteLimit: Math.max(IMAGE_BYTE_BUDGET, ctx.imageLimits.readByteBudget()),
      maxEdge: ctx.imageLimits.maxEdgePx(),
    };
    if (
      fileType.kind === 'image' &&
      args.region === undefined &&
      args.full_resolution === true &&
      stat.size > imageDeliveryLimits.byteLimit
    ) {
      return {
        isError: true,
        output: buildFullResolutionLimitError(args.path, stat.size, imageDeliveryLimits.byteLimit),
      };
    }
    if (
      fileType.kind === 'image' &&
      args.region === undefined &&
      args.full_resolution !== true &&
      stat.size > MAX_IMAGE_DECODE_BYTES &&
      stat.size > imageDeliveryLimits.byteLimit
    ) {
      return {
        isError: true,
        output: buildImageDeliveryLimitError({
          finalBytes: stat.size,
          byteLimit: imageDeliveryLimits.byteLimit,
          maxEdge: imageDeliveryLimits.maxEdge,
        }),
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
          maxEdge: imageDeliveryLimits.maxEdge,
          byteBudget: imageDeliveryLimits.byteLimit,
          skipResize: args.full_resolution === true,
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
        delivery = {
          kind: 'crop',
          width: outcome.width,
          height: outcome.height,
          region: outcome.region,
          resized: outcome.resized,
        };
        dimensions = { width: outcome.originalWidth, height: outcome.originalHeight };
      } else if (args.full_resolution === true) {
        if (data.length > imageDeliveryLimits.byteLimit) {
          return {
            isError: true,
            output: buildFullResolutionLimitError(args.path, data.length, imageDeliveryLimits.byteLimit),
          };
        }
        delivery = {
          kind: 'full',
          width: dimensions?.width ?? 0,
          height: dimensions?.height ?? 0,
        };
      } else {
        const { byteLimit, maxEdge } = imageDeliveryLimits;
        if (!isRecodableImage(data, fileType.mimeType)) {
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
        const longestEdge = dimensions === null ? 0 : Math.max(dimensions.width, dimensions.height);
        const requiresCompression = data.length > byteLimit || longestEdge > maxEdge;
        if (requiresCompression && isRecodableImage(data, fileType.mimeType)) {
          const decoded = await verifyImageDecodable(data, fileType.mimeType, signal);
          if (decoded === null) {
            return {
              isError: true,
              output: buildImageDeliveryLimitError({
                finalBytes: data.length,
                byteLimit,
                maxEdge,
              }),
            };
          }
          dimensions = decoded;
        }
        deliveryBudget = 'read';
      }
    }
    let mediaPart: ContentPart;
    if (fileType.kind === 'image') {
      const store = ctx.attachmentStore ?? fallbackAttachmentStore;
      let reference: string;
      if (store !== undefined) {
        const storedUrl = await store.put({
          bytes: mediaBytes,
          mimeType: mediaMimeType,
          filename: safePath.split(/[\\/]/).at(-1) ?? safePath,
          signal,
        });
        const storedFileId = parseDaemonFileUrl(storedUrl)?.fileId;
        reference = deliveryBudget !== undefined && storedFileId !== undefined
          ? buildDaemonFileUrl(storedFileId, { budget: deliveryBudget })
          : storedUrl;
      } else {
        reference = `data:${mediaMimeType};base64,${Buffer.from(mediaBytes).toString('base64')}`;
      }
      mediaPart = {
        type: 'image_url',
        imageUrl: {
          url: reference,
          ...(partDimensions !== null && partDimensions.width > 0 && partDimensions.height > 0
            ? { dimensions: { width: partDimensions.width, height: partDimensions.height } }
            : {}),
        },
      };
    } else if (fileType.kind === 'document') {
      mediaPart = {
        type: 'document_url',
        documentUrl: {
          url: `data:${fileType.mimeType};base64,${data.toString('base64')}`,
          mimeType: fileType.mimeType,
          name: safePath,
        },
      };
    } else {
      mediaPart = await videoContentPart(ctx, data, fileType.mimeType, safePath, signal);
    }

    const tag = fileType.kind === 'image' ? 'image' : fileType.kind;
    const openText = `<${tag} path="${safePath}">`;
    const closeText = `</${tag}>`;

    const note = buildMediaNote({
      kind: fileType.kind,
      mimeType: fileType.kind === 'image' ? mediaMimeType : fileType.mimeType,
      byteSize: fileType.kind === 'image' ? mediaBytes.byteLength : data.byteLength,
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
