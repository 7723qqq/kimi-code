import { resolveExecutionForTest } from '#test/tools/fixtures/execute-tool';
import { describe, expect, it, mock } from 'bun:test';
import * as posixPath from 'node:path/posix';
import { Readable } from 'node:stream';

import { Jimp } from 'jimp';

import { stubImageLimits } from '../stubs';
import { MEDIA_SNIFF_BYTES, sniffImageDimensions } from '#/agent/media/file-type';
import { parseDaemonFileUrl } from '#/agent/media/mediaRef';
import type { ISessionMediaStore, SessionMediaContent } from '#/agent/media/sessionMediaStore';
import { MAX_IMAGE_DECODE_BYTES } from '#/agent/media/image-compress';
import type { IImageLimitsService } from '#/agent/media/imageLimits';
import type {
  IMediaReadContext} from '#/agent/media/mediaReadContext';
import {
  createVideoUploader,
  MediaReadContextService,
} from '#/agent/media/mediaReadContext';
import type { IAgentProfileService } from '#/agent/profile/profile';
import type { IAgentEnvironmentService } from '#/agent/environmentBinding/agentEnvironment';
import type { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import type { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import type { IAgentReadMediaModeService } from '#/agent/media/readMediaMode';
import { ReadInputSchema, type ReadInput } from '#/agent/tools/os/read/read';
import { ReadTool } from '#/agent/tools/os/read/readTool';
import {
  executeMediaRead,
  ReadMediaFileTool,
  type MediaReadContext,
} from '#/agent/tools/read-media-file/readMediaFileTool';
import {
  ReadMediaFileInputSchema,
  type ReadMediaFileInput,
  type VideoUploader,
} from '#/agent/tools/read-media-file/read-media-file';
import { environmentFileSource } from '#/agent/tools/fileReadSource';
import type { ITelemetryService, TelemetryProperties } from '#/app/telemetry/telemetry';
import type { ISessionSkillCatalog } from '#/features/skill/session/skillCatalog';
import { UNKNOWN_CAPABILITY, type ModelCapability } from '#/llm-adapter/contract/capability';
import type { IModelCatalog } from '#/llm-adapter/model/catalog';
import type { ModelRequester } from '#/llm-adapter/model/model-requester';
import type { IHostEnvironment } from '#/os/interface/hostEnvironment';
import type { IHostFileSystem } from '#/os/interface/hostFileSystem';
import type { Environment } from '#/environment/environment';
import type { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import type { WorkspaceConfig } from '#/tool/path-access';
import { ToolAccesses } from '#/tool/toolContract';
import type { ExecutableToolContext, ExecutableToolResult } from '#test/harness/legacyTypes';

import type { ContentPart } from '#human/llm/message';
import { waitForAssertion } from '#test/helpers/waitFor';

import { stubBootstrap } from '../../../app/bootstrap/stubs';
import { stubConfigService } from '../../../app/config/stubs';

const WORKSPACE: WorkspaceConfig = { workspaceDir: '/workspace', additionalDirs: [] };

const PNG_WIDTH = 1920;
const PNG_HEIGHT = 1080;

function pngBuffer(width = PNG_WIDTH, height = PNG_HEIGHT): Buffer {
  const buf = Buffer.alloc(24);
  buf.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  buf.writeUInt32BE(13, 8);
  buf.write('IHDR', 12, 'latin1');
  buf.writeUInt32BE(width, 16);
  buf.writeUInt32BE(height, 20);
  return buf;
}

function pdfBuffer(body = 'Hello PDF'): Buffer {
  return Buffer.from(`%PDF-1.7\n${body}\n%%EOF`);
}

function mp4Buffer(): Buffer {
  return Buffer.concat([
    Buffer.from([0x00, 0x00, 0x00, 0x18]),
    Buffer.from('ftyp'),
    Buffer.from('mp42'),
    Buffer.from([0x00, 0x00, 0x00, 0x00]),
    Buffer.from('mp42isom'),
  ]);
}

function withExifOrientation(jpeg: Uint8Array, orientation: number): Buffer {
  const tiff = Buffer.alloc(26);
  tiff.write('II', 0, 'latin1');
  tiff.writeUInt16LE(42, 2);
  tiff.writeUInt32LE(8, 4);
  tiff.writeUInt16LE(1, 8);
  tiff.writeUInt16LE(0x0112, 10);
  tiff.writeUInt16LE(3, 12);
  tiff.writeUInt32LE(1, 14);
  tiff.writeUInt16LE(orientation, 18);
  tiff.writeUInt32LE(0, 22);
  const exifBody = Buffer.concat([Buffer.from('Exif\0\0', 'latin1'), tiff]);
  const app1Header = Buffer.alloc(4);
  app1Header.writeUInt16BE(0xff_e1, 0);
  app1Header.writeUInt16BE(exifBody.length + 2, 2);
  return Buffer.concat([
    Buffer.from(jpeg.subarray(0, 2)),
    app1Header,
    exifBody,
    Buffer.from(jpeg.subarray(2)),
  ]);
}

interface TelemetryRecord {
  readonly event: string;
  readonly properties: Readonly<Record<string, unknown>> | undefined;
}

function recordingTelemetry(records: TelemetryRecord[]): ITelemetryService {
  const telemetry: ITelemetryService = {
    _serviceBrand: undefined,
    track(event, properties) {
      records.push({ event, properties });
    },
    track2(event, properties) {
      records.push({ event, properties: properties as TelemetryProperties });
    },
    withContext: () => telemetry,
    setContext: () => {},
    getContext: () => ({}),
    addAppender: () => ({ dispose: () => {} }),
    removeAppender: () => {},
    setEnabled: () => {},
    flush: async () => {},
    shutdown: async () => {},
  };
  return telemetry;
}

function storedBytes(content: SessionMediaContent | undefined): Buffer {
  return Buffer.from(content === undefined ? [] : content.bytes);
}

function testMediaStore(): ISessionMediaStore {
  let next = 0;
  const files = new Map<string, SessionMediaContent>();
  const store: ISessionMediaStore = {
    _serviceBrand: undefined,
    put(input) {
      next += 1;
      const id = `media-${String(next)}`;
      files.set(id, { bytes: input.bytes, mimeType: input.mimeType, filename: input.filename });
      return Promise.resolve(`kimi-file://${id}`);
    },
    get(reference) {
      const id = parseDaemonFileUrl(reference)?.fileId;
      return Promise.resolve(files.get(id ?? ''));
    },
    pathFor: () => undefined,
    resolveDisplayPath: () => Promise.resolve().then(() => undefined),
    read(fileId) {
      const file = files.get(fileId);
      return Promise.resolve(file && { data: file.bytes, name: file.filename });
    },
    async open(fileId) {
      await Promise.resolve();
      const file = files.get(fileId);
      if (file === undefined) return;
      return {
        name: file.filename,
        mediaType: file.mimeType,
        size: file.bytes.byteLength,
        stream: () => Readable.from([file.bytes]),
      };
    },
    materialize: () => Promise.resolve().then(() => undefined),
  };
  return store;
}

function capabilities(overrides: Partial<ModelCapability> = {}): ModelCapability {
  return {
    image_in: true,
    video_in: true,
    audio_in: false,
    thinking: false,
    tool_use: true,
    max_context_tokens: 0,
    ...overrides,
  };
}

interface FakeFile {
  readonly data: Buffer;
  readonly size?: number;
}

function createTestFs(files: Record<string, FakeFile>): IHostFileSystem {
  const lookup = (path: string): FakeFile | undefined => files[path];
  const fs: IHostFileSystem = {
    readFileHead: mock(async (path: string, maxBytes: number) => ({
      stat: await fs.stat(path),
      bytes: await fs.readBytes(path, maxBytes),
    })),
    readBytes: mock((path: string, n?: number) => {
      const data = lookup(path)?.data ?? Buffer.alloc(0);
      return Promise.resolve(n === undefined ? data : data.subarray(0, n));
    }),
    readLines: async function* (path: string) {
      const text = (lookup(path)?.data ?? Buffer.alloc(0)).toString('utf8');
      if (text.length > 0) yield `${text}\n`;
    },
    stat: mock((path: string) => {
      const file = lookup(path);
      return Promise.resolve({
        isFile: true,
        isDirectory: false,
        size: file?.size ?? file?.data.length ?? 0,
      });
    }),
    lstat: mock((path: string) => Promise.resolve(fs.stat(path))),
    realpath: mock((path: string) => Promise.resolve(path)),
  } as unknown as IHostFileSystem;
  return fs;
}

function createTestEnv(): IHostEnvironment {
  return {
    _serviceBrand: undefined,
    osKind: 'Linux',
    osArch: 'x86_64',
    osVersion: 'test',
    shellName: 'bash',
    shellPath: '/bin/bash',
    pathClass: 'posix',
    homeDir: '/home',
    ready: Promise.resolve(),
  };
}

function runtimeFor(
  fs: IHostFileSystem,
  env: IHostEnvironment = createTestEnv(),
): IAgentEnvironmentService {
  const runtime = {
    identity: { environmentId: 'local', generation: 'test' },
    capabilities: new Set(['fs'] as const),
    host: env,
    path: posixPath,
    workspace: {
      mapRoots: (roots: { workDir: string; additionalDirs?: readonly string[] }) => roots,
    },
    fs,
    status: 'ready',
    onDidChangeStatus: () => ({ dispose: () => {} }),
    dispose: () => {},
  } as unknown as Environment;
  return {
    _serviceBrand: undefined,
    onDidChange: () => ({ dispose: () => {} }),
    isAvailable: (required = []) =>
      required.every((capability) => runtime.capabilities.has(capability)),
    inspect: () => runtime,
    acquire: () => ({
      environment: runtime,
      track: (resource) => resource,
      dispose: () => {},
    }),
    acquireWhenReady: () =>
      Promise.resolve({
        environment: runtime,
        track: (resource) => resource,
        dispose: () => {},
      }),
    workspaceRoots: () => ({ workDir: '/workspace', additionalDirs: [] }),
  };
}

function mediaContext(
  caps: ModelCapability,
  videoUploader?: VideoUploader,
  telemetry?: ITelemetryService,
  inlineVideoSupported?: boolean,
  providerType?: string,
  imageLimits: IImageLimitsService = stubImageLimits(),
  attachmentStore: ISessionMediaStore = testMediaStore(),
): MediaReadContext {
  return {
    capabilities: caps,
    videoUploader,
    inlineVideoSupported: inlineVideoSupported ?? false,
    providerType,
    telemetry,
    imageLimits,
    attachmentStore,
  };
}

const mediaTools = new WeakMap<ReadTool, ReadMediaFileTool>();

function makeReadTool(fs: IHostFileSystem, mediaCtx: MediaReadContext, merged = true): ReadTool {
  const tool = new ReadTool(
    runtimeFor(fs),
    {
      workDir: WORKSPACE.workspaceDir,
      additionalDirs: WORKSPACE.additionalDirs,
    } as ISessionWorkspaceContext,
    { catalog: { getSkillRoots: () => [] } } as unknown as ISessionSkillCatalog,
    { getMediaReadContext: () => mediaCtx } as IMediaReadContext,
    stubBootstrap(),
    stubConfigService(),
    {
      getModelCapabilities: () => capabilities({ image_in: true, video_in: true }),
    } as unknown as IAgentProfileService,
    { isToolActive: () => true } as unknown as IAgentToolPolicyService,
    { resolve: () => ({}) } as unknown as IAgentToolRegistryService,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    {
      _serviceBrand: undefined,
      merged: () => merged,
      registersMediaTool: () => !merged,
    } as unknown as IAgentReadMediaModeService,
  );
  mediaTools.set(
    tool,
    new ReadMediaFileTool(
      runtimeFor(fs),
      WORKSPACE,
      { getMediaReadContext: () => mediaCtx } as IMediaReadContext,
      mediaCtx.attachmentStore ?? testMediaStore(),
    ),
  );
  return tool;
}

function makeTool(
  files: Record<string, FakeFile>,
  caps: ModelCapability = capabilities(),
  videoUploader?: VideoUploader,
  telemetry?: ITelemetryService,
  inlineVideoSupported?: boolean,
  providerType?: string,
  attachmentStore?: ISessionMediaStore,
): ReadTool {
  return makeReadTool(
    createTestFs(files),
    mediaContext(
      caps,
      videoUploader,
      telemetry,
      inlineVideoSupported,
      providerType,
      stubImageLimits(),
      attachmentStore,
    ),
  );
}

async function execute(
  tool: ReadTool,
  args: ReadInput | ReadMediaFileInput,
): Promise<ExecutableToolResult> {
  const target =
    'region' in args || 'full_resolution' in args ? (mediaTools.get(tool) ?? tool) : tool;
  const execution = await resolveExecutionForTest(target as ReadTool, args as ReadInput);
  if (!('execute' in execution)) {
    return execution;
  }
  const ctx: ExecutableToolContext = {
    turnId: 1,
    toolCallId: 'call_media',
    signal: new AbortController().signal,
  };
  return execution.execute(ctx);
}

function outputParts(result: ExecutableToolResult): ContentPart[] {
  expect(result.isError).toBeFalsy();
  expect(Array.isArray(result.output)).toBe(true);
  return result.output as ContentPart[];
}

function noteText(result: ExecutableToolResult): string {
  expect(typeof result.note).toBe('string');
  return result.note as string;
}

describe('Read tool media reads', () => {
  const testBody1 = async () => {
    const tool = makeTool({ '/workspace/sample.png': { data: pngBuffer() } });

    expect(tool.name).toBe('Read');
    expect(ReadInputSchema.safeParse({ path: '/workspace/sample.png' }).success).toBe(true);
    expect(Object.keys(ReadInputSchema.shape)).not.toContain('region');
    expect(Object.keys(ReadInputSchema.shape)).not.toContain('full_resolution');
    expect(JSON.stringify(tool.parameters)).not.toContain('full_resolution');
    expect(
      ReadMediaFileInputSchema.safeParse({
        path: '/workspace/sample.png',
        region: { x: 0, y: 0, width: 10, height: 10 },
      }).success,
    ).toBe(true);
    expect(
      ReadMediaFileInputSchema.safeParse({
        path: '/workspace/sample.png',
        region: { x: -1, y: 0, width: 10, height: 10 },
      }).success,
    ).toBe(false);
    expect(
      ReadMediaFileInputSchema.safeParse({
        path: '/workspace/sample.png',
        region: { x: 0, y: 0, width: 0, height: 10 },
      }).success,
    ).toBe(false);
    expect(
      ReadMediaFileInputSchema.safeParse({
        path: '/workspace/sample.png',
        full_resolution: true,
      }).success,
    ).toBe(true);
    expect(tool.description).toContain('region');
    expect(tool.description).not.toContain('ReadMediaFile');

    const execution = await resolveExecutionForTest(tool, { path: '/workspace/sample.png' });
    if (!('accesses' in execution)) {
      throw new Error('expected executable execution');
    }
    expect(execution.accesses).toEqual(ToolAccesses.readFile('/workspace/sample.png'));
    expect(execution.approvalRule).toBe('Read(/workspace/sample.png)');
  };
  it('keeps media parameters on the ReadMediaFile schema and scopes read access', testBody1);

  it('rejects line paging together with media files', async () => {
    const result = await execute(makeTool({ '/workspace/sample.png': { data: pngBuffer() } }), {
      path: '/workspace/sample.png',
      line_offset: 1,
    });
    expect(result.isError).toBe(true);
    expect(result.output).toContain('line_offset and n_lines apply only to text files');
  });

  it('rejects region and full_resolution together with text files', async () => {
    const source = environmentFileSource(
      createTestFs({ '/workspace/note.txt': { data: Buffer.from('hello world') } }),
      '/workspace/note.txt',
    );
    const head = await source.readHead(MEDIA_SNIFF_BYTES);
    const result = await executeMediaRead(
      mediaContext(capabilities()),
      { path: '/workspace/note.txt', region: { x: 0, y: 0, width: 1, height: 1 } },
      source,
      undefined,
      head.bytes,
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('is a text file. Use Read without region or full_resolution');
  });

  it('rejects empty paths', async () => {
    const result = await execute(makeTool({}), { path: '' });
    expect(result.isError).toBe(true);
    expect(result.output).toContain('File path cannot be empty');
  });

  it('reads text files as text', async () => {
    const result = await execute(
      makeTool({ '/workspace/note.txt': { data: Buffer.from('hello world') } }),
      { path: '/workspace/note.txt' },
    );
    expect(result.isError).toBeFalsy();
    expect(result.output).toContain('hello world');
  });

  it('refuses unsupported binary formats as non-text', async () => {
    const result = await execute(
      makeTool({ '/workspace/archive.zip': { data: Buffer.from([0x50, 0x4b, 0x03, 0x04]) } }),
      { path: '/workspace/archive.zip' },
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('not readable as UTF-8 text');
  });

  it('returns a text/image/text wrap plus a <system> note for PNG files', async () => {
    const result = await execute(makeTool({ '/workspace/sample.png': { data: pngBuffer() } }), {
      path: '/workspace/sample.png',
    });

    const systemText = noteText(result);
    expect(systemText).toMatch(/^<system>.*<\/system>$/s);
    expect(systemText).toContain('Mime type: image/png');
    expect(systemText).toContain(`Original dimensions: ${PNG_WIDTH}x${PNG_HEIGHT}`);
    expect(systemText).toMatch(/relative coordinates first/i);
    expect(systemText).toMatch(/read the result back/i);

    const parts = outputParts(result);
    expect(parts).toHaveLength(3);
    expect(parts[0]).toEqual({ type: 'text', text: '<image path="/workspace/sample.png">' });
    expect((parts[1] as { imageUrl: { url: string } }).imageUrl.url).toMatch(
      /^kimi-file:\/\/media-\d+$/,
    );
    expect(parts[2]).toEqual({ type: 'text', text: '</image>' });
  });

  it('stores the lossless original as a bare reference for request-time fitting', async () => {
    const big = Buffer.from(
      await new Jimp({ width: 2200, height: 2200, color: 0x3366ccff }).getBuffer('image/png'),
    );
    expect(sniffImageDimensions(big)).toEqual({ width: 2200, height: 2200 });
    const store = testMediaStore();

    const result = await execute(
      makeTool({ '/workspace/big.png': { data: big } }, undefined, undefined, undefined, undefined, undefined, store),
      { path: '/workspace/big.png' },
    );

    const systemText = noteText(result);
    expect(systemText).toContain('Original dimensions: 2200x2200 pixels.');
    expect(systemText).toContain(`${String(big.length)} bytes`);
    expect(systemText).not.toMatch(/downsampled|re-encoded/i);

    const parts = outputParts(result);
    const url = (parts[1] as { imageUrl: { url: string } }).imageUrl.url;
    expect(url).toMatch(/^kimi-file:\/\/media-\d+$/);
    const stored = await store.get(url);
    expect(stored?.mimeType).toBe('image/png');
    expect(storedBytes(stored)).toEqual(big);
  });

  it('stores undecodable images over the edge or byte limits untouched for resolver fallback', async () => {
    const wide = pngBuffer(2001, 1000);
    const oversized = Buffer.concat([pngBuffer(), Buffer.alloc(4 * 1024 * 1024, 1)]);
    const store = testMediaStore();
    const tool = makeTool(
      {
        '/workspace/wide.png': { data: wide },
        '/workspace/oversized.png': { data: oversized },
      },
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      store,
    );

    const wideResult = await execute(tool, { path: '/workspace/wide.png' });
    const wideUrl = (outputParts(wideResult)[1] as { imageUrl: { url: string } }).imageUrl.url;
    expect(wideUrl).toMatch(/^kimi-file:\/\/media-\d+$/);
    expect(storedBytes(await store.get(wideUrl)).equals(wide)).toBe(true);

    const oversizedResult = await execute(tool, { path: '/workspace/oversized.png' });
    const oversizedUrl = (
      outputParts(oversizedResult)[1] as { imageUrl: { url: string } }
    ).imageUrl.url;
    expect(oversizedUrl).toMatch(/^kimi-file:\/\/media-\d+$/);
    expect(storedBytes(await store.get(oversizedUrl)).equals(oversized)).toBe(true);
  });

  it('stores default reads above the safe decode allocation without decoding at tool time', async () => {
    const fs = createTestFs({
      '/workspace/huge.png': { data: pngBuffer(), size: MAX_IMAGE_DECODE_BYTES + 1 },
    });
    const store = testMediaStore();
    const tool = makeReadTool(fs, mediaContext(capabilities(), undefined, undefined, undefined, undefined, undefined, store));

    const result = await execute(tool, { path: '/workspace/huge.png' });

    expect(result.isError).toBeFalsy();
    const url = (outputParts(result)[1] as { imageUrl: { url: string } }).imageUrl.url;
    expect(url).toMatch(/^kimi-file:\/\/media-\d+$/);
    expect(fs.readBytes).toHaveBeenCalledTimes(2);
  });

  it('does not treat the decode allocation cap as a hard limit when the configured delivery budget accepts the file', async () => {
    const fs = createTestFs({
      '/workspace/large.png': { data: pngBuffer(), size: MAX_IMAGE_DECODE_BYTES + 1 },
    });
    const tool = makeReadTool(
      fs,
      mediaContext(capabilities(), undefined, undefined, undefined, undefined, stubImageLimits({ readByteBudget: 70 * 1024 * 1024 })),
    );

    const result = await execute(tool, { path: '/workspace/large.png' });

    expect(result.isError).toBe(false);
    expect(fs.readBytes).toHaveBeenCalledTimes(2);
    expect(fs.readBytes).toHaveBeenLastCalledWith('/workspace/large.png', undefined);
  });

  it('returns external preprocessing guidance before loading an oversized region source', async () => {
    const fs = createTestFs({
      '/workspace/huge.png': { data: pngBuffer(), size: MAX_IMAGE_DECODE_BYTES + 1 },
    });
    const tool = makeReadTool(fs, mediaContext(capabilities()));

    const result = await execute(tool, {
      path: '/workspace/huge.png',
      region: { x: 0, y: 0, width: 100, height: 100 },
    });

    expect(result).toEqual({
      isError: true,
      output:
        'Image is too large to process safely for region or full_resolution (67108865 bytes; safe decode limit 67108864 bytes). ' +
        'The original image was not sent to the model. Do not retry the same file unchanged. ' +
        'Use Bash or an available image-processing tool to create a smaller copy or crop the needed ' +
        'region into a separate image, then call Read on the resulting file.',
    });
    expect(fs.readBytes).toHaveBeenCalledTimes(1);
    expect(fs.readBytes).toHaveBeenCalledWith('/workspace/huge.png', 512);
  });

  it('does not claim downsampling for an image sent untouched', async () => {
    const png = Buffer.from(
      '89504e470d0a1a0a0000000d49484452000000030000000408020000003a' +
        '63dc1c0000001949444154789c63606060f8cf80019aa0a8a020' +
        '00000000ffff03000c1d03014b0000000049454e44ae426082',
      'hex',
    );
    const result = await execute(makeTool({ '/workspace/small.png': { data: png } }), {
      path: '/workspace/small.png',
    });
    expect(noteText(result)).not.toMatch(/downsampled/i);
  });

  it('reads image regions at native resolution', async () => {
    const big = Buffer.from(
      await new Jimp({ width: 2100, height: 2100, color: 0x3366ccff }).getBuffer('image/png'),
    );
    const store = testMediaStore();
    const result = await execute(
      makeTool({ '/workspace/big.png': { data: big } }, undefined, undefined, undefined, undefined, undefined, store),
      {
        path: '/workspace/big.png',
        region: { x: 100, y: 50, width: 400, height: 300 },
      },
    );
    const parts = outputParts(result);
    const url = (parts[1] as { imageUrl: { url: string } }).imageUrl.url;
    expect(url).toContain('kimi-file://');
    const stored = await store.get(url);
    expect(stored).toBeDefined();
    expect(sniffImageDimensions(storedBytes(stored))).toEqual({
      width: 400,
      height: 300,
    });
    expect((parts[1] as { imageUrl: { dimensions?: unknown } }).imageUrl.dimensions).toEqual({
      width: 400,
      height: 300,
    });
    const systemText = noteText(result);
    expect(systemText).toContain('2100x2100');
    expect(systemText).toContain(
      'Showing region (x=100, y=50, width=400, height=300) of the original image.',
    );
    expect(systemText).not.toMatch(/native resolution/);
    expect(systemText).toContain('scale by the region size (400x300)');
    expect(systemText).toContain('offset (x=100, y=50)');

    const nativeResult = await execute(
      makeTool({ '/workspace/big.png': { data: big } }, undefined, undefined, undefined, undefined, undefined, store),
      {
        path: '/workspace/big.png',
        region: { x: 100, y: 50, width: 400, height: 300 },
        full_resolution: true,
      },
    );
    const nativeText = noteText(nativeResult);
    expect(nativeText).toContain(
      'Showing region (x=100, y=50, width=400, height=300) of the original image at native resolution.',
    );
    expect(nativeText).toContain('locate them within this crop and add the region offset (x=100, y=50)');
  });

  it('keeps an oversized region crop at native resolution for request-time fitting', async () => {
    const big = Buffer.from(
      await new Jimp({ width: 2220, height: 1110, color: 0x3366ccff }).getBuffer('image/png'),
    );
    const store = testMediaStore();
    const result = await execute(
      makeTool({ '/workspace/big.png': { data: big } }, undefined, undefined, undefined, undefined, undefined, store),
      {
        path: '/workspace/big.png',
        region: { x: 20, y: 10, width: 2200, height: 1100 },
      },
    );
    const parts = outputParts(result);
    const stored = await store.get((parts[1] as { imageUrl: { url: string } }).imageUrl.url);
    expect(sniffImageDimensions(storedBytes(stored))).toEqual({ width: 2200, height: 1100 });
    const text = noteText(result);
    expect(text).not.toMatch(/downsampled/i);
    expect(text).toContain('scale by the region size (2200x1100)');
  });

  it('rejects a region outside the image with the original size in the error', async () => {
    const big = Buffer.from(
      await new Jimp({ width: 2100, height: 2100, color: 0x3366ccff }).getBuffer('image/png'),
    );
    const result = await execute(makeTool({ '/workspace/big.png': { data: big } }), {
      path: '/workspace/big.png',
      region: { x: 5000, y: 0, width: 100, height: 100 },
    });
    expect(result.isError).toBe(true);
    expect(result.output).toContain('2100x2100');
  });

  it('serves full_resolution when the bytes fit the per-image budget', async () => {
    const big = Buffer.from(
      await new Jimp({ width: 2100, height: 1050, color: 0x3366ccff }).getBuffer('image/png'),
    );
    const result = await execute(makeTool({ '/workspace/big.png': { data: big } }), {
      path: '/workspace/big.png',
      full_resolution: true,
    });

    const parts = outputParts(result);
    expect((parts[1] as { imageUrl: { url: string } }).imageUrl.url).toContain('kimi-file://');
    expect(noteText(result)).toMatch(/native resolution/);
  });

  it('serves full_resolution above the read byte budget without compressing it', async () => {
    const data = Buffer.concat([pngBuffer(), Buffer.alloc(1024 * 1024, 1)]);
    const store = testMediaStore();
    const result = await execute(
      makeTool({ '/workspace/screenshot.png': { data } }, undefined, undefined, undefined, undefined, undefined, store),
      { path: '/workspace/screenshot.png', full_resolution: true },
    );

    const parts = outputParts(result);
    const url = (parts[1] as { imageUrl: { url: string } }).imageUrl.url;
    const stored = await store.get(url);
    expect(storedBytes(stored).equals(data)).toBe(true);
    expect(noteText(result)).toMatch(/native resolution/);
  });

  it('serves full_resolution up to a read byte budget configured above the per-image limit', async () => {
    const data = Buffer.concat([pngBuffer(), Buffer.alloc(4 * 1024 * 1024, 1)]);
    const fs = createTestFs({ '/workspace/huge.png': { data } });
    const store = testMediaStore();
    const tool = makeReadTool(
      fs,
      mediaContext(
        capabilities(),
        undefined,
        undefined,
        undefined,
        undefined,
        stubImageLimits({ readByteBudget: 8 * 1024 * 1024 }),
        store,
      ),
    );
    const result = await execute(tool, { path: '/workspace/huge.png', full_resolution: true });

    const parts = outputParts(result);
    const url = (parts[1] as { imageUrl: { url: string } }).imageUrl.url;
    const stored = await store.get(url);
    expect(storedBytes(stored).equals(data)).toBe(true);
  });

  it('serves full_resolution above the baseline inline limit untouched for request-time delivery checks', async () => {
    const data = Buffer.concat([pngBuffer(), Buffer.alloc(4 * 1024 * 1024, 1)]);
    const fs = createTestFs({ '/workspace/huge.png': { data } });
    const store = testMediaStore();
    const tool = makeReadTool(
      fs,
      mediaContext(capabilities(), undefined, undefined, undefined, undefined, undefined, store),
    );

    const result = await execute(tool, {
      path: '/workspace/huge.png',
      full_resolution: true,
    });
    expect(result.isError).toBeFalsy();
    const url = (outputParts(result)[1] as { imageUrl: { url: string } }).imageUrl.url;
    expect(url).toMatch(/\?budget=original$/);
    expect(storedBytes(await store.get(url)).equals(data)).toBe(true);
  });

  it('prioritizes external preprocessing guidance for full_resolution above the decode cap', async () => {
    const fs = createTestFs({
      '/workspace/huge.png': { data: pngBuffer(), size: MAX_IMAGE_DECODE_BYTES + 1 },
    });
    const tool = makeReadTool(fs, mediaContext(capabilities()));

    const result = await execute(tool, {
      path: '/workspace/huge.png',
      full_resolution: true,
    });

    expect(result).toEqual({
      isError: true,
      output:
        'Image is too large to process safely for region or full_resolution (67108865 bytes; safe decode limit 67108864 bytes). ' +
        'The original image was not sent to the model. Do not retry the same file unchanged. ' +
        'Use Bash or an available image-processing tool to create a smaller copy or crop the needed ' +
        'region into a separate image, then call Read on the resulting file.',
    });
    expect(fs.readBytes).toHaveBeenCalledTimes(1);
    expect(fs.readBytes).toHaveBeenCalledWith('/workspace/huge.png', 512);
  });

  it('reports an EXIF-rotated original in the decoded coordinate space', async () => {
    const portrait = withExifOrientation(
      new Uint8Array(
        await new Jimp({ width: 2200, height: 1100, color: 0x3366ccff }).getBuffer('image/jpeg', {
          quality: 90,
        }),
      ),
      6,
    );
    const result = await execute(makeTool({ '/workspace/portrait.jpg': { data: portrait } }), {
      path: '/workspace/portrait.jpg',
    });

    const systemText = noteText(result);
    expect(systemText).toContain('Original dimensions: 1100x2200');
    expect(systemText).not.toMatch(/downsampled/i);
  }, 15000);

  it('reports the decoded size for a region read of an EXIF-rotated image', async () => {
    const portrait = withExifOrientation(
      new Uint8Array(
        await new Jimp({ width: 120, height: 80, color: 0x3366ccff }).getBuffer('image/jpeg', {
          quality: 90,
        }),
      ),
      6,
    );
    const result = await execute(makeTool({ '/workspace/portrait.jpg': { data: portrait } }), {
      path: '/workspace/portrait.jpg',
      region: { x: 0, y: 0, width: 40, height: 40 },
    });

    expect(noteText(result)).toContain('Original dimensions: 80x120');
  });

  it('reports display-space dimensions for an EXIF-rotated image sent untouched', async () => {
    const portrait = withExifOrientation(
      new Uint8Array(
        await new Jimp({ width: 120, height: 80, color: 0x3366ccff }).getBuffer('image/jpeg', {
          quality: 90,
        }),
      ),
      6,
    );
    const result = await execute(makeTool({ '/workspace/portrait.jpg': { data: portrait } }), {
      path: '/workspace/portrait.jpg',
    });

    const systemText = noteText(result);
    expect(systemText).toContain('Original dimensions: 80x120');
    expect(systemText).not.toMatch(/downsampled/i);
  });

  it('emits image_compress and image_crop telemetry tagged read_media', async () => {
    const records: TelemetryRecord[] = [];
    const big = Buffer.from(
      await new Jimp({ width: 2200, height: 1100, color: 0x3366ccff }).getBuffer('image/png'),
    );
    const tool = makeTool(
      { '/workspace/big.png': { data: big } },
      capabilities(),
      undefined,
      recordingTelemetry(records),
    );

    await execute(tool, { path: '/workspace/big.png' });
    expect(records).toHaveLength(0);

    await execute(tool, {
      path: '/workspace/big.png',
      region: { x: 0, y: 0, width: 100, height: 100 },
    });
    expect(records).toHaveLength(1);
    expect(records[0]!.event).toBe('image_crop');
    expect(records[0]!.properties?.['source']).toBe('read_media');
    expect(records[0]!.properties?.['ok']).toBe(true);
  });

  it('errors when reading an image without image input capability', async () => {
    const result = await execute(
      makeTool(
        { '/workspace/sample.png': { data: pngBuffer() } },
        capabilities({ image_in: false, video_in: true }),
      ),
      { path: '/workspace/sample.png' },
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('does not support image input');
  });

  it('attempts the read when image capability is unknown instead of hard-blocking', async () => {
    const result = await execute(
      makeTool({ '/workspace/sample.png': { data: pngBuffer() } }, UNKNOWN_CAPABILITY),
      { path: '/workspace/sample.png' },
    );
    expect(result.isError).not.toBe(true);
    expect(result.output).not.toContain('does not support image input');
  });

  it('sends a PDF to a model that declares pdf input', async () => {
    const result = await execute(
      makeTool({ '/workspace/report.pdf': { data: pdfBuffer() } }, capabilities({ pdf_in: true })),
      { path: '/workspace/report.pdf' },
    );

    expect(result.isError).not.toBe(true);
    const parts = outputParts(result);
    expect(parts).toHaveLength(3);
    expect(parts[0]).toEqual({ type: 'text', text: '<document path="/workspace/report.pdf">' });
    expect(parts[1]).toMatchObject({
      type: 'document_url',
      documentUrl: {
        mimeType: 'application/pdf',
        name: '/workspace/report.pdf',
      },
    });
    expect((parts[1] as { documentUrl: { url: string } }).documentUrl.url).toMatch(
      /^data:application\/pdf;base64,/,
    );
    expect(parts[2]).toEqual({ type: 'text', text: '</document>' });
    expect(noteText(result)).toContain('document');
    expect(noteText(result)).not.toContain('generate or edit images');
  });

  it('errors when reading a PDF without pdf input capability', async () => {
    const result = await execute(
      makeTool({ '/workspace/report.pdf': { data: pdfBuffer() } }, capabilities()),
      { path: '/workspace/report.pdf' },
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('does not support PDF input');
  });

  it('attempts the PDF read when capability is unknown instead of hard-blocking', async () => {
    const result = await execute(
      makeTool({ '/workspace/report.pdf': { data: pdfBuffer() } }, UNKNOWN_CAPABILITY),
      { path: '/workspace/report.pdf' },
    );
    expect(result.isError).not.toBe(true);
    expect(result.output).not.toContain('does not support PDF input');
  });

  it('rejects region and full_resolution for a PDF', async () => {
    const result = await execute(
      makeTool({ '/workspace/report.pdf': { data: pdfBuffer() } }, capabilities({ pdf_in: true })),
      { path: '/workspace/report.pdf', region: { x: 0, y: 0, width: 10, height: 10 } },
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('apply only to image files');
  });

  it('routes a .pdf whose bytes are neither PDF nor text away from the document path', async () => {
    const result = await execute(
      makeTool(
        { '/workspace/report.pdf': { data: Buffer.from('not a pdf at all\u0000') } },
        capabilities({ pdf_in: true }),
      ),
      { path: '/workspace/report.pdf' },
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('is not readable as UTF-8 text');
  });

  it('wraps a video as a kimi-file reference', async () => {
    const result = await execute(makeTool({ '/workspace/clip.mp4': { data: mp4Buffer() } }), {
      path: '/workspace/clip.mp4',
    });

    const systemText = noteText(result);
    expect(systemText).toMatch(/^<system>.*<\/system>$/s);
    expect(systemText).toContain('video/mp4');

    const parts = outputParts(result);
    expect(parts).toHaveLength(3);
    expect(parts[0]).toEqual({ type: 'text', text: '<video path="/workspace/clip.mp4">' });
    expect(parts[1]).toMatchObject({
      type: 'video_url',
      videoUrl: { url: expect.stringMatching(/^kimi-file:\/\/media-\d+$/) },
    });
    expect(parts[2]).toEqual({ type: 'text', text: '</video>' });
  });

  it('rejects region and full_resolution for videos', async () => {
    const tool = makeTool({ '/workspace/clip.mp4': { data: mp4Buffer() } });
    const withRegion = await execute(tool, {
      path: '/workspace/clip.mp4',
      region: { x: 0, y: 0, width: 10, height: 10 },
    });
    expect(withRegion.isError).toBe(true);
    expect(withRegion.output).toMatch(/image files/i);

    const withFullResolution = await execute(tool, {
      path: '/workspace/clip.mp4',
      full_resolution: true,
    });
    expect(withFullResolution.isError).toBe(true);
    expect(withFullResolution.output).toMatch(/image files/i);
  });

  const testBody2 = async () => {
    const store = testMediaStore();
    const videoUploader = mock<VideoUploader>();
    const result = await execute(
      makeTool(
        { '/workspace/clip.mp4': { data: mp4Buffer() } },
        capabilities(),
        videoUploader,
        undefined,
        undefined,
        undefined,
        store,
      ),
      { path: '/workspace/clip.mp4' },
    );
    const parts = outputParts(result);
    expect(videoUploader).not.toHaveBeenCalled();
    const url = (parts[1] as { videoUrl: { url: string } }).videoUrl.url;
    expect(url).toMatch(/^kimi-file:\/\/media-\d+$/);
    const stored = await store.get(url);
    expect(stored?.mimeType).toBe('video/mp4');
    expect(stored?.filename).toBe('clip.mp4');
    expect(Buffer.from(stored?.bytes ?? []).equals(mp4Buffer())).toBe(true);
  };
  it('stores a video as a kimi-file part without uploading during execution', testBody2);

  const testBody3 = async () => {
    const controller = new AbortController();
    let seenSignal: AbortSignal | undefined;
    const baseStore = testMediaStore();
    const store: ISessionMediaStore = {
      ...baseStore,
      put: (input) => {
        seenSignal = input.signal;
        return Promise.resolve('kimi-file://media-1');
      },
    };
    const tool = makeTool(
      { '/workspace/clip.mp4': { data: mp4Buffer() } },
      capabilities(),
      undefined,
      undefined,
      undefined,
      undefined,
      store,
    );
    const execution = await resolveExecutionForTest(tool, { path: '/workspace/clip.mp4' });
    if (!('execute' in execution)) throw new Error('Expected an executable tool call');

    const pending = execution.execute({
      turnId: 1,
      toolCallId: 'call_media',
      signal: controller.signal,
    });
    await waitForAssertion(() => {
      expect(seenSignal).toBe(controller.signal);
    });
    await pending;
  };
  it('passes the execution abort signal to media storage', testBody3);

  const testBody4 = async () => {
    const store = testMediaStore();
    const result = await execute(
      makeTool({ '/workspace/clip.mp4': { data: mp4Buffer() } }, undefined, undefined, undefined, undefined, undefined, store),
      { path: '/workspace/clip.mp4' },
    );
    const url = (outputParts(result)[1] as { videoUrl: { url: string } }).videoUrl.url;
    const stored = await store.get(url);
    expect(stored?.mimeType).toBe('video/mp4');
    expect(stored?.filename).toBe('clip.mp4');
    expect(Buffer.from(stored?.bytes ?? []).equals(mp4Buffer())).toBe(true);
  };
  it('reads stored video bytes and metadata for deferred resolution', testBody4);

  it('does not perform an auth-bearing upload during execution', async () => {
    const result = await execute(makeTool({ '/workspace/clip.mp4': { data: mp4Buffer() } }), {
      path: '/workspace/clip.mp4',
    });
    expect(result.isError).not.toBe(true);
    const url = (outputParts(result)[1] as { videoUrl: { url: string } }).videoUrl.url;
    expect(url).toMatch(/^kimi-file:\/\//);
  });

  it('rejects empty files', async () => {
    const result = await execute(
      makeTool({ '/workspace/sample.png': { data: pngBuffer(), size: 0 } }),
      { path: '/workspace/sample.png' },
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('is empty');
  });

  it('rejects files larger than the media limit', async () => {
    const oversized = 101 * 1024 * 1024;
    const result = await execute(
      makeTool({ '/workspace/sample.png': { data: pngBuffer(), size: oversized } }),
      { path: '/workspace/sample.png' },
    );
    expect(result.isError).toBe(true);
    expect(result.output).toContain('exceeds the maximum');
  });
});

describe('MediaReadContextService', () => {
  function createService(options?: {
    runtimeAvailable?: boolean;
    alias?: string;
    caps?: ModelCapability;
    brokenAlias?: boolean;
    uploadVideo?: ModelRequester['uploadVideo'];
    telemetry?: ITelemetryService;
  }): MediaReadContextService {
    const profile = {
      getModelCapabilities: () =>
        options?.caps ?? capabilities({ image_in: false, video_in: false }),
      getModel: () => options?.alias ?? '',
    } as unknown as IAgentProfileService;
    const modelCatalog = {
      getRequester: (id: string) => {
        if (options?.brokenAlias) {
          throw new Error(`Model "${id}" is not configured in config.toml.`);
        }
        return {
          model: { id, name: id, providerName: 'test', protocol: 'openai' },
          uploadVideo: options?.uploadVideo,
        };
      },
    } as unknown as IModelCatalog;
    const baseRuntime = runtimeFor(createTestFs({}));
    const runtime: IAgentEnvironmentService = {
      _serviceBrand: undefined,
      onDidChange: () => ({ dispose: () => {} }),
      isAvailable: (required = []) =>
        (options?.runtimeAvailable ?? true) && baseRuntime.isAvailable(required),
      inspect: () => baseRuntime.inspect(),
      acquire: (required = []) => baseRuntime.acquire(required),
      acquireWhenReady: (required = []) => baseRuntime.acquireWhenReady(required),
      workspaceRoots: () => baseRuntime.workspaceRoots(),
    };
    return new MediaReadContextService(
      profile,
      modelCatalog,
      runtime,
      options?.telemetry ?? recordingTelemetry([]),
      stubImageLimits(),
      testMediaStore(),
    );
  }

  it('returns undefined when the runtime lacks filesystem availability', () => {
    const service = createService({ runtimeAvailable: false, caps: capabilities() });
    expect(service.getMediaReadContext()).toBeUndefined();
  });

  it('exposes the bound profile capabilities and telemetry', () => {
    const caps = capabilities({ image_in: true, video_in: false });
    const telemetry = recordingTelemetry([]);
    const service = createService({ alias: 'vision-model', caps, telemetry });
    const ctx = service.getMediaReadContext();
    expect(ctx).toBeDefined();
    expect(ctx!.capabilities).toBe(caps);
    expect(ctx!.telemetry).toBe(telemetry);
  });

  it('builds a video uploader when the bound alias resolves', () => {
    const service = createService({ alias: 'vision-model', caps: capabilities() });
    expect(service.getMediaReadContext()?.videoUploader).toBeUndefined();

    const withUpload = createService({
      alias: 'vision-model',
      caps: capabilities(),
      uploadVideo: mock(),
    });
    expect(typeof withUpload.getMediaReadContext()?.videoUploader).toBe('function');
  });

  it('survives an unconfigured bound alias without throwing', () => {
    const service = createService({
      alias: 'stale-model',
      brokenAlias: true,
      caps: capabilities(),
    });
    const ctx = service.getMediaReadContext();
    expect(ctx).toBeDefined();
    expect(ctx!.videoUploader).toBeUndefined();
  });
});

describe('createVideoUploader', () => {
  const uploadResult = {
    type: 'video_url' as const,
    videoUrl: { url: 'https://example.com/uploaded.mp4' },
  };
  const input = { data: new Uint8Array(2048), mimeType: 'video/mp4', filename: 'clip.mp4' };

  function modelWith(
    uploadVideo: ModelRequester['uploadVideo'],
  ): Pick<ModelRequester, 'uploadVideo'> {
    return { uploadVideo } as Pick<ModelRequester, 'uploadVideo'>;
  }

  it('returns undefined when the model does not support video upload', () => {
    expect(createVideoUploader(undefined)).toBeUndefined();
    expect(createVideoUploader({} as Pick<ModelRequester, 'uploadVideo'>)).toBeUndefined();
  });

  it('binds uploadVideo without telemetry', async () => {
    const uploadVideo = mock().mockResolvedValue(uploadResult);
    const uploader = createVideoUploader(modelWith(uploadVideo));
    await expect(uploader!(input)).resolves.toEqual(uploadResult);
    expect(uploadVideo).toHaveBeenCalledWith(input, undefined);
  });

  it('reports video_upload telemetry on success', async () => {
    const records: TelemetryRecord[] = [];
    const uploader = createVideoUploader(modelWith(mock().mockResolvedValue(uploadResult)), {
      client: recordingTelemetry(records),
      props: { model: 'example-model', protocol: 'kimi' },
    });
    await expect(uploader!(input)).resolves.toEqual(uploadResult);
    expect(records).toHaveLength(1);
    expect(records[0]!.event).toBe('video_upload');
    expect(records[0]!.properties).toMatchObject({
      outcome: 'success',
      mime_type: 'video/mp4',
      size_bytes: 2048,
      model: 'example-model',
      protocol: 'kimi',
    });
    expect(records[0]!.properties?.['duration_ms']).toEqual(expect.any(Number));
  });

  it('reports an error outcome with the error type and rethrows', async () => {
    const records: TelemetryRecord[] = [];
    const failure = new TypeError('upload exploded');
    const uploader = createVideoUploader(modelWith(mock().mockRejectedValue(failure)), {
      client: recordingTelemetry(records),
    });
    await expect(uploader!(input)).rejects.toBe(failure);
    expect(records).toHaveLength(1);
    expect(records[0]!.event).toBe('video_upload');
    expect(records[0]!.properties).toMatchObject({
      outcome: 'error',
      error_type: 'TypeError',
      mime_type: 'video/mp4',
      size_bytes: 2048,
    });
  });

  it('never lets a throwing telemetry client break the upload', async () => {
    const throwing = {
      ...recordingTelemetry([]),
      track2: () => {
        throw new Error('sink down');
      },
    } as ITelemetryService;
    const uploader = createVideoUploader(modelWith(mock().mockResolvedValue(uploadResult)), {
      client: throwing,
    });
    await expect(uploader!(input)).resolves.toEqual(uploadResult);
  });

  function heicBytes(): Buffer {
    return Buffer.from([
      0x00, 0x00, 0x00, 0x18, 0x66, 0x74, 0x79, 0x70, 0x68, 0x65, 0x69, 0x63, 0x00, 0x00, 0x00,
      0x00, 0x68, 0x65, 0x69, 0x63, 0x00, 0x00, 0x00, 0x00,
    ]);
  }

  it('refuses HEIC with a conversion command for the execution environment', async () => {
    const result = await execute(makeTool({ '/workspace/photo.heic': { data: heicBytes() } }), {
      path: '/workspace/photo.heic',
    });

    expect(result.isError).toBe(true);
    expect(result.output).toContain('image/heic');
    expect(result.output).toContain('Convert it to JPEG first');
    expect(result.output).toContain('/workspace/photo.jpg');
    expect(result.output).toMatch(/sips -s format jpeg|heif-convert|magick/);
  });

  function ftypBytes(brand: string): Buffer {
    const buf = Buffer.alloc(24);
    buf.writeUInt32BE(24, 0);
    buf.write('ftyp', 4, 'latin1');
    buf.write(brand, 8, 'latin1');
    buf.write(brand, 16, 'latin1');
    return buf;
  }

  it('refuses every format outside the provider-accepted set, not just HEIC', async () => {
    const result = await execute(
      makeTool({ '/workspace/photo.avif': { data: ftypBytes('avif') } }),
      {
        path: '/workspace/photo.avif',
      },
    );

    expect(result.isError).toBe(true);
    expect(result.output).toContain('image/avif');
    expect(result.output).toContain('Convert it to JPEG first');
    expect(result.output).toContain('/workspace/photo.jpg');
    expect(result.output).toMatch(/sips -s format jpeg|magick/);
    expect(result.output).not.toContain('heif-convert');
  });

  function kimiTool(files: Record<string, FakeFile>, store: ISessionMediaStore = testMediaStore()): ReadTool {
    return makeTool(files, capabilities(), undefined, undefined, undefined, 'kimi', store);
  }

  it('sends HEIC untouched when the provider is kimi', async () => {
    const store = testMediaStore();
    const result = await execute(kimiTool({ '/workspace/photo.heic': { data: heicBytes() } }, store), {
      path: '/workspace/photo.heic',
    });

    expect(result.isError).toBeFalsy();
    const parts = outputParts(result);
    const url = (parts[1] as { imageUrl: { url: string } }).imageUrl.url;
    expect(url).toMatch(/^kimi-file:\/\/media-\d+$/);
    const stored = await store.get(url);
    expect(stored?.mimeType).toBe('image/heic');
    expect(storedBytes(stored)).toEqual(heicBytes());
    expect(noteText(result)).toContain('Mime type: image/heic.');
  });

  it('preserves a HEIC above the read budget for deferred inline resolution', async () => {
    const heic = Buffer.concat([heicBytes(), Buffer.alloc(4 * 1024 * 1024, 1)]);
    const store = testMediaStore();
    const result = await execute(kimiTool({ '/workspace/photo.heic': { data: heic } }, store), {
      path: '/workspace/photo.heic',
    });

    expect(result.isError).toBeFalsy();
    const url = (outputParts(result)[1] as { imageUrl: { url: string } }).imageUrl.url;
    expect(url).toMatch(/^kimi-file:\/\/media-\d+$/);
    expect(storedBytes(await store.get(url)).equals(heic)).toBe(true);
  });

  it('refuses a HEIC above the kimi inline limit with a conversion command', async () => {
    const heic = Buffer.concat([heicBytes(), Buffer.alloc(6 * 1024 * 1024, 1)]);
    const result = await execute(kimiTool({ '/workspace/photo.heic': { data: heic } }), {
      path: '/workspace/photo.heic',
    });

    expect(result.isError).toBe(true);
    expect(result.output).toContain('image/heic');
    expect(result.output).toContain('Convert it to JPEG first');
    expect(result.output).toContain('/workspace/photo.jpg');
  });
});
