import type { IImageLimitsService } from '#/agent/media/imageLimits';
import { detectFileType, sniffImageDimensions } from '#/agent/media/file-type';
import {
  IMAGE_BYTE_BUDGET,
  MAX_IMAGE_DECODE_BYTES,
  compressImageForModel,
  cropImageForModel,
  formatByteSize,
  isRecodableImage,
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
}

interface ImageDelivery {
  readonly kind: 'untouched' | 'downsampled' | 'crop' | 'full';
  readonly width: number;
  readonly height: number;
  readonly byteLength: number;
  readonly mimeType: string;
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
  if (delivery?.kind === 'downsampled') {
    parts.push(
      `The attached image was downsampled to ${String(delivery.width)}x${String(delivery.height)} pixels ` +
        `(${delivery.mimeType}, ${formatByteSize(delivery.byteLength)}) to fit model limits; ` +
        'fine detail may be lost.',
      'To inspect fine detail, call Read again with the region parameter ' +
        '(original-image pixel coordinates). Choose a small crop and check the delivered size.',
    );
  } else if (delivery?.kind === 'crop' && delivery.region) {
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
  readonly readByteBudget: number;
  readonly maxEdge: number;
}): string {
  return (
    `Image is too large to send safely after compression (${String(input.finalBytes)} bytes; ` +
    `limit ${String(input.readByteBudget)} bytes and ${String(input.maxEdge)}px on the longest edge). ` +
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
): Promise<ExecutableToolResult> {
  const telemetry = ctx.telemetry;
  const telemetrySource = 'read_media';
  const inlineImageByteBudget = providerImagePolicy(ctx.providerType).inlineByteBudget;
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
      readByteBudget: ctx.imageLimits.readByteBudget(),
      maxEdge: ctx.imageLimits.maxEdgePx(),
    };
    const fullResolutionByteLimit = Math.max(IMAGE_BYTE_BUDGET, imageDeliveryLimits.readByteBudget);
    if (
      fileType.kind === 'image' &&
      args.region === undefined &&
      args.full_resolution === true &&
      stat.size > fullResolutionByteLimit
    ) {
      return {
        isError: true,
        output: buildFullResolutionLimitError(args.path, stat.size, fullResolutionByteLimit),
      };
    }
    if (
      fileType.kind === 'image' &&
      args.region === undefined &&
      args.full_resolution !== true &&
      stat.size > MAX_IMAGE_DECODE_BYTES &&
      stat.size > imageDeliveryLimits.readByteBudget
    ) {
      return {
        isError: true,
        output: buildImageDeliveryLimitError({
          finalBytes: stat.size,
          ...imageDeliveryLimits,
        }),
      };
    }

    const data = Buffer.from(await fs.readBytes(safePath));
    let dimensions = fileType.kind === 'image' ? sniffImageDimensions(data) : null;
    let mediaPart: ContentPart;
    let delivery: ImageDelivery | undefined;
    if (fileType.kind === 'image') {
      if (args.region !== undefined) {
        const outcome = await cropImageForModel(data, fileType.mimeType, args.region, {
          maxEdge: imageDeliveryLimits.maxEdge,
          skipResize: args.full_resolution === true,
          telemetry,
          telemetrySource,
        });
        if (!outcome.ok) {
          return {
            isError: true,
            output: `Cannot read region from "${args.path}": ${outcome.error}`,
          };
        }
        const base64 = Buffer.from(outcome.data).toString('base64');
        mediaPart = {
          type: 'image_url',
          imageUrl: {
            url: `data:${outcome.mimeType};base64,${base64}`,
            ...(outcome.width > 0 && outcome.height > 0
              ? { dimensions: { width: outcome.width, height: outcome.height } }
              : {}),
          },
        };
        delivery = {
          kind: 'crop',
          width: outcome.width,
          height: outcome.height,
          byteLength: outcome.finalByteLength,
          mimeType: outcome.mimeType,
          region: outcome.region,
          resized: outcome.resized,
        };
        dimensions = { width: outcome.originalWidth, height: outcome.originalHeight };
      } else if (args.full_resolution === true) {
        if (data.length > fullResolutionByteLimit) {
          return {
            isError: true,
            output: buildFullResolutionLimitError(args.path, data.length, fullResolutionByteLimit),
          };
        }
        const base64 = data.toString('base64');
        mediaPart = {
          type: 'image_url',
          imageUrl: {
            url: `data:${fileType.mimeType};base64,${base64}`,
            ...(dimensions !== null && dimensions.width > 0 && dimensions.height > 0
              ? { dimensions: { width: dimensions.width, height: dimensions.height } }
              : {}),
          },
        };
        delivery = {
          kind: 'full',
          width: dimensions?.width ?? 0,
          height: dimensions?.height ?? 0,
          byteLength: data.length,
          mimeType: fileType.mimeType,
        };
      } else {
        const { readByteBudget, maxEdge } = imageDeliveryLimits;
        const inlineOnly = !isRecodableImage(data, fileType.mimeType);
        const compressed = await compressImageForModel(data, fileType.mimeType, {
          byteBudget: readByteBudget,
          maxEdge,
          telemetry,
          telemetrySource,
        });
        if (inlineOnly) {
          const inlineLimit = Math.max(readByteBudget, inlineImageByteBudget);
          if (compressed.finalByteLength > inlineLimit) {
            return {
              isError: true,
              output: buildOversizedImageConversionGuidance(
                args.path,
                fileType.mimeType,
                env?.osKind ?? '',
                compressed.finalByteLength,
                inlineLimit,
              ),
            };
          }
        } else if (
          compressed.finalByteLength > readByteBudget ||
          Math.max(compressed.width, compressed.height) > maxEdge
        ) {
          return {
            isError: true,
            output: buildImageDeliveryLimitError({
              finalBytes: compressed.finalByteLength,
              readByteBudget,
              maxEdge,
            }),
          };
        }
        const base64 = Buffer.from(compressed.data).toString('base64');
        mediaPart = {
          type: 'image_url',
          imageUrl: {
            url: `data:${compressed.mimeType};base64,${base64}`,
            ...(compressed.width > 0 && compressed.height > 0
              ? { dimensions: { width: compressed.width, height: compressed.height } }
              : {}),
          },
        };
        delivery = {
          kind: compressed.changed ? 'downsampled' : 'untouched',
          width: compressed.width,
          height: compressed.height,
          byteLength: compressed.finalByteLength,
          mimeType: compressed.mimeType,
        };
        if (compressed.changed) {
          dimensions = { width: compressed.originalWidth, height: compressed.originalHeight };
        }
      }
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
