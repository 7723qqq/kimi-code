import { deflateSync } from 'node:zlib';

import { DEFAULT_MAX_BUFFER_BYTES } from './clipboard-common';

const FILE_HEADER = 14;
const V5_HEADER = 124;
const BI_BITFIELDS = 3;
const RGB_MASKS = Buffer.from('0000ff0000ff0000ff000000', 'hex');
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[i] = c >>> 0;
  }
  return table;
})();

function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    crc = CRC_TABLE[(crc ^ bytes[i]!) & 0xff]! ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const typeBytes = Buffer.from(type, 'ascii');
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const body = Buffer.concat([typeBytes, data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body), 0);
  return Buffer.concat([len, body, crc]);
}

function encodeRgbaPng(width: number, height: number, rgba: Buffer): Buffer {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 0;
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  }
  const idat = deflateSync(raw);

  return Buffer.concat([
    PNG_SIGNATURE,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', idat),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

export async function decodeRepeatedMaskBitmap(
  raw: Uint8Array | null | undefined,
): Promise<Buffer | undefined> {
  const offset = FILE_HEADER + V5_HEADER;
  const start = offset + RGB_MASKS.length;
  if (!raw || raw.length < start || raw.length > DEFAULT_MAX_BUFFER_BYTES) return undefined;
  const bmp = Buffer.from(raw.buffer, raw.byteOffset, raw.byteLength);
  if (
    bmp.toString('ascii', 0, 2) !== 'BM' ||
    bmp.readUInt32LE(2) !== bmp.length ||
    bmp.readUInt32LE(10) !== offset
  ) {
    return undefined;
  }

  const dib = bmp.subarray(FILE_HEADER, offset);
  if (dib.readUInt32LE(0) !== V5_HEADER || dib.readUInt16LE(12) !== 1 || dib.readUInt16LE(14) !== 32) {
    return undefined;
  }
  if (
    dib.readUInt32LE(16) !== BI_BITFIELDS ||
    dib.readUInt32LE(32) !== 0 ||
    dib.readUInt32LE(112) !== 0
  ) {
    return undefined;
  }
  if (!dib.subarray(40, 52).equals(RGB_MASKS) || !bmp.subarray(offset, start).equals(RGB_MASKS)) {
    return undefined;
  }
  const alpha = dib.readUInt32LE(52);
  if (alpha !== 0 && alpha !== 0xff000000) return undefined;

  const width = dib.readInt32LE(4);
  const signedHeight = dib.readInt32LE(8);
  const height = Math.abs(signedHeight);
  const size = width * height * 4;
  if (
    width <= 0 ||
    height === 0 ||
    size !== dib.readUInt32LE(20) ||
    size !== bmp.length - start
  ) {
    return undefined;
  }

  const rgba = Buffer.alloc(size);
  for (let y = 0; y < height; y++) {
    const row = signedHeight < 0 ? y : height - 1 - y;
    let source = start + row * width * 4;
    let destination = y * width * 4;
    for (let x = 0; x < width; x++, source += 4, destination += 4) {
      rgba[destination] = bmp[source + 2]!;
      rgba[destination + 1] = bmp[source + 1]!;
      rgba[destination + 2] = bmp[source]!;
      rgba[destination + 3] = alpha ? bmp[source + 3]! : 255;
    }
  }
  return encodeRgbaPng(width, height, rgba);
}
