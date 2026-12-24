import { chmod, mkdir, rename, rm, stat } from 'node:fs/promises';

import { basename, dirname, join } from 'pathe';

import { ErrorCodes, Error2 } from '#/errors';

async function readArchiveFiles(archivePath: string, toolName: string): Promise<Map<string, File>> {
  try {
    const bytes = await Bun.file(archivePath).bytes();
    return await new Bun.Archive(bytes).files();
  } catch (error) {
    throw new Error2(
      ErrorCodes.OS_FS_UNAVAILABLE,
      `Failed to open ${toolName.toLowerCase()} archive: ${error instanceof Error ? error.message : String(error)}`,
      { cause: error instanceof Error ? error : undefined },
    );
  }
}

async function tryUnlinkPath(targetPath: string): Promise<void> {
  try {
    await rm(targetPath, { force: true });
  } catch (error) {
    void error;
  }
}

async function tryMakeWritable(targetPath: string): Promise<void> {
  try {
    await chmod(targetPath, 0o644);
  } catch (error) {
    void error;
  }
}

export async function verifyBinaryArchiveChecksum(
  archivePath: string,
  archiveName: string,
  expectedSha256: string,
  toolName: string,
): Promise<void> {
  const actualSha256 = new Bun.CryptoHasher('sha256')
    .update(await Bun.file(archivePath).bytes())
    .digest('hex');
  if (actualSha256 !== expectedSha256) {
    throw new Error2(
      ErrorCodes.OS_FS_UNAVAILABLE,
      `${toolName} archive checksum mismatch for ${archiveName}: expected ${expectedSha256}, ` +
        `got ${actualSha256}. CDN content may have changed.`,
      { details: { archiveName, expectedSha256, actualSha256 } },
    );
  }
}

export async function extractBinaryFromTarGz(
  archivePath: string,
  relativeBinaryPath: string,
  extractDir: string,
  toolName: string,
): Promise<string> {
  const extracted = join(extractDir, relativeBinaryPath);
  await mkdir(extractDir, { recursive: true });
  const files = await readArchiveFiles(archivePath, toolName);
  const file = files.get(relativeBinaryPath.replaceAll('\\', '/'));
  if (file === undefined) {
    throw new Error2(
      ErrorCodes.OS_FS_UNAVAILABLE,
      `${toolName} archive did not contain expected binary at ${extracted}. ` +
        'CDN content may have changed.',
      { details: { path: extracted } },
    );
  }
  await mkdir(dirname(extracted), { recursive: true });
  await Bun.write(extracted, await file.bytes());
  await chmod(extracted, 0o755);
  return extracted;
}

export async function extractBinaryFromZip(
  archivePath: string,
  binName: string,
  destination: string,
  toolName: string,
): Promise<void> {
  const files = await readArchiveFiles(archivePath, toolName);
  let file: File | undefined;
  for (const [entryPath, entry] of files) {
    if (!entryPath.endsWith('/') && basename(entryPath) === binName) {
      file = entry;
      break;
    }
  }
  if (file === undefined) {
    throw new Error2(
      ErrorCodes.OS_FS_UNAVAILABLE,
      `${toolName} archive did not contain expected binary '${binName}'. ` +
        'CDN content may have changed.',
      { details: { binary: binName } },
    );
  }
  const staging = `${destination}.partial-${String(process.pid)}-${String(Date.now())}`;
  try {
    await Bun.write(staging, await file.bytes());
    await chmod(staging, 0o755);
    const destInfo = await stat(destination).catch(() => {});
    if (destInfo?.isFile() === true) await tryMakeWritable(destination);
    await rename(staging, destination);
  } catch (error) {
    await tryUnlinkPath(staging);
    throw new Error2(
      ErrorCodes.OS_FS_UNAVAILABLE,
      error instanceof Error ? error.message : String(error),
      { cause: error },
    );
  }
}
