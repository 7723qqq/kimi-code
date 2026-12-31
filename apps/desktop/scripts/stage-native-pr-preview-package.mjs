import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { chmod, copyFile, lstat, mkdir, open, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

export const nativePreviewTargets = ['win32-x64', 'darwin-arm64', 'darwin-x64', 'linux-x64'];
const repository = 'MoonshotAI/kimi-code';
const manifestName = 'gpui-manifest.json';
const maxFiles = 20_000;
const maxBytes = 2 * 1024 ** 3;
const maxManifestBytes = 8 * 1024 ** 2;

export function nativePreviewPackageName(target) {
  if (!nativePreviewTargets.includes(target)) throw new Error(`Unsupported GPUI preview target: ${target}`);
  return `@moonshot-ai/kimi-code-desktop-gpui-${target}-preview`;
}

export function nativePreviewPackageUrl(target, sha) {
  if (!/^[a-f0-9]{40}$/.test(sha)) throw new Error('Invalid native preview commit SHA');
  return `https://pkg.pr.new/${repository}/${nativePreviewPackageName(target)}@${sha}`;
}

export function assertNativePreviewPath(value) {
  if (!value || value.length > 2048 || /[\\:*?"<>|\p{Cc}]/u.test(value)
      || value.split('/').some((part) => !part || part === '.' || part === '..' || /[. ]$/u.test(part)
        || /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/iu.test(part))) {
    throw new Error(`Unsafe native preview path: ${value}`);
  }
  return value;
}

export async function hashNativePreviewFile(path) {
  const metadata = await lstat(path);
  if (!metadata.isFile() || metadata.isSymbolicLink()) throw new Error(`Native preview hash input must be an ordinary file: ${path}`);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest('hex');
}

export async function verifyNativePreviewMachine(path, target) {
  nativePreviewPackageName(target);
  const file = await open(path, 'r');
  const header = Buffer.alloc(4096);
  let size;
  try { ({ bytesRead: size } = await file.read(header)); } finally { await file.close(); }
  let valid = false;
  if (target === 'win32-x64' && size >= 64 && header.subarray(0, 2).equals(Buffer.from('MZ'))) {
    const offset = header.readUInt32LE(60);
    valid = offset + 6 <= size && header.subarray(offset, offset + 4).equals(Buffer.from('PE\0\0')) && header.readUInt16LE(offset + 4) === 0x8664;
  } else if (target === 'linux-x64' && size >= 20) {
    valid = header.subarray(0, 6).equals(Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1])) && header.readUInt16LE(18) === 62;
  } else if (target.startsWith('darwin-') && size >= 8) {
    const cpu = target === 'darwin-arm64' ? 0x0100000c : 0x01000007;
    valid = header.readUInt32LE(0) === 0xfeedfacf && header.readUInt32LE(4) === cpu;
    const magic = header.readUInt32BE(0);
    if (magic === 0xcafebabe || magic === 0xcafebabf) {
      const wide = magic === 0xcafebabf;
      const count = header.readUInt32BE(4);
      const stride = wide ? 32 : 20;
      if (count > 0 && count <= 64 && 8 + count * stride <= size) {
        const entries = [];
        for (let index = 0; index < count; index++) {
          const entryOffset = 8 + index * stride;
          if (header.readUInt32BE(entryOffset) === cpu) entries.push(entryOffset);
        }
        if (entries.length === 1) {
          const offset = entries[0];
          const start = wide ? header.readBigUInt64BE(offset + 8) : BigInt(header.readUInt32BE(offset + 8));
          const length = wide ? header.readBigUInt64BE(offset + 16) : BigInt(header.readUInt32BE(offset + 12));
          const metadata = await lstat(path);
          if (start >= BigInt(8 + count * stride) && length >= 8n && start + length <= BigInt(metadata.size)) {
            const slice = Buffer.alloc(8);
            const source = await open(path, 'r');
            try {
              const read = await source.read(slice, 0, slice.length, Number(start));
              valid = read.bytesRead === 8 && slice.readUInt32LE(0) === 0xfeedfacf && slice.readUInt32LE(4) === cpu;
            } finally { await source.close(); }
          }
        }
      }
    }
  }
  if (!valid) throw new Error(`Native executable has the wrong format or machine for ${target}: ${path}`);
}

export async function inventory(root) {
  const found = [];
  const names = new Set();
  let bytes = 0;
  let visited = 0;
  const walk = async (directory, depth) => {
    if (depth > 64) throw new Error('Native preview directory nesting exceeds limit');
    const entries = (await readdir(directory, { withFileTypes: true })).sort((a, b) => a.name.localeCompare(b.name, 'en'));
    for (const entry of entries) {
      if (++visited > maxFiles) throw new Error('Native preview inventory exceeds limit');
      const absolute = join(directory, entry.name);
      const path = assertNativePreviewPath(relative(root, absolute).split(sep).join('/'));
      const metadata = await lstat(absolute);
      if (metadata.isSymbolicLink()) throw new Error(`Native preview contains a symbolic link: ${path}`);
      if (metadata.isDirectory()) { await walk(absolute, depth + 1); continue; }
      if (!metadata.isFile() || names.has(path.toLowerCase())) throw new Error(`Duplicate or special native preview file: ${path}`);
      names.add(path.toLowerCase());
      bytes += metadata.size;
      if (bytes > maxBytes) throw new Error('Native preview exceeds size limit');
      found.push({ path, absolute, size: metadata.size, mode: metadata.mode });
    }
  };
  const metadata = await lstat(root);
  if (!metadata.isDirectory() || metadata.isSymbolicLink()) throw new Error('Native preview root must be an ordinary directory');
  await walk(root, 0);
  return found;
}

function assertMetadata(options) {
  nativePreviewPackageName(options.target);
  if (!Number.isSafeInteger(options.pr) || options.pr <= 0) throw new Error('Invalid native preview PR number');
  if (!/^[a-f0-9]{40}$/.test(options.commitSha ?? '')) throw new Error('Invalid native preview commit SHA');
  if (options.headRepo !== repository) throw new Error('Only first-party native previews can be staged');
  if (!options.branch || options.branch.length > 1024 || /[\x00-\x1f]/u.test(options.branch)) throw new Error('Invalid native preview branch');
}

export async function verifyNativeWebAssets(root, files) {
  const paths = new Set(files.map((file) => file.path));
  if (!paths.has('index.html')) throw new Error('Native preview web root is missing index.html');
  const html = await readFile(join(root, 'index.html'), 'utf8');
  const scripts = [...html.matchAll(/<script\b[^>]*\bsrc\s*=\s*["']([^"']+)["'][^>]*>/giu)].map((match) => match[1]);
  const styles = [...html.matchAll(/<link\b[^>]*\bhref\s*=\s*["']([^"']+\.css(?:[?#][^"']*)?)["'][^>]*>/giu)].map((match) => match[1]);
  if (!scripts.length) throw new Error('Native preview web root has no compiled JavaScript entry');
  const entries = [];
  for (const reference of [...scripts, ...styles]) {
    const url = new URL(reference, 'http://native-preview.invalid/');
    if (url.origin !== 'http://native-preview.invalid') throw new Error('Native preview web entry must be packaged locally');
    const path = assertNativePreviewPath(decodeURIComponent(url.pathname.slice(1)));
    if (!/\.(?:m?js|css)$/u.test(path) || !paths.has(path)) throw new Error(`Native preview web entry is missing or uncompiled: ${path}`);
    entries.push(path);
  }
  return entries;
}

function overlaps(left, right) {
  const path = relative(left, right);
  return !path || (!path.startsWith(`..${sep}`) && path !== '..' && !isAbsolute(path));
}

export async function stageNativePrPreviewPackage(options) {
  assertMetadata(options);
  const frontendSource = resolve(options.frontend);
  const backendSource = resolve(options.backendDir);
  const assetsSource = resolve(options.assetsDir);
  const webSource = resolve(options.webAssetsDir);
  const helpersSource = options.nativeHelpersDir ? resolve(options.nativeHelpersDir) : null;
  const output = resolve(options.outDir);
  for (const source of [frontendSource, backendSource, assetsSource, webSource, ...(helpersSource ? [helpersSource] : [])]) {
    if (overlaps(source, output) || overlaps(output, source)) throw new Error('Native preview output must be separate from every source');
  }
  const frontendMetadata = await lstat(frontendSource);
  if (!frontendMetadata.isFile() || frontendMetadata.isSymbolicLink()) throw new Error('Native frontend must be an ordinary file');
  const suffix = options.target.startsWith('win32-') ? '.exe' : '';
  const frontend = `kimi-desktop${suffix}`;
  const backend = `backend/kimi-desktop-backend${suffix}`;
  const backendFiles = await inventory(backendSource);
  const assetsFiles = await inventory(assetsSource);
  const webFiles = await inventory(webSource);
  const helperFiles = helpersSource ? await inventory(helpersSource) : [];
  if (options.target.startsWith('darwin-') && !helperFiles.some((file) => file.path === 'clamshell-tool/clamshell-tool')) {
    throw new Error('Native macOS package is missing clamshell-tool');
  }
  await verifyNativeWebAssets(webSource, webFiles);
  await verifyNativePreviewMachine(frontendSource, options.target);
  await verifyNativePreviewMachine(join(backendSource, `kimi-desktop-backend${suffix}`), options.target);
  if (options.target.startsWith('darwin-')) await verifyNativePreviewMachine(join(helpersSource, 'clamshell-tool/clamshell-tool'), options.target);
  if (!assetsFiles.length) throw new Error('Native preview resources are empty');
  const sources = [
    { path: frontend, absolute: frontendSource, executable: true },
    ...backendFiles.map((file) => ({ ...file, path: `backend/${file.path}`, executable: file.path === `kimi-desktop-backend${suffix}` || (!suffix && (file.mode & 0o111) !== 0) })),
    ...assetsFiles.map((file) => ({ ...file, path: `assets/${file.path}`, executable: false })),
    ...webFiles.map((file) => ({ ...file, path: `web/${file.path}`, executable: false })),
    ...helperFiles.map((file) => ({ ...file, path: `native/${file.path}`, executable: file.path === 'clamshell-tool/clamshell-tool' || (file.mode & 0o111) !== 0 })),
  ];
  if (sources.length + 2 > maxFiles) throw new Error('Native preview inventory exceeds limit');
  await mkdir(dirname(output), { recursive: true });
  await mkdir(output);
  try {
    let total = 0;
    const files = [];
    for (const source of sources.sort((a, b) => a.path.localeCompare(b.path, 'en'))) {
      const destination = join(output, assertNativePreviewPath(source.path));
      await mkdir(dirname(destination), { recursive: true });
      await copyFile(source.absolute, destination);
      if (source.executable) await chmod(destination, 0o755);
      const metadata = await lstat(destination);
      total += metadata.size;
      if (total > maxBytes) throw new Error('Native preview exceeds size limit');
      files.push({ path: source.path, size: metadata.size, sha256: await hashNativePreviewFile(destination), executable: source.executable });
    }
    const cargo = await readFile(resolve(import.meta.dirname, '../../../rust/desktop/Cargo.toml'), 'utf8');
    const desktopVersion = cargo.match(/^version\s*=\s*"([^"]+)"/mu)?.[1];
    if (!desktopVersion) throw new Error('Native desktop Cargo version is missing');
    const manifest = {
      schemaVersion: 1, runtime: 'gpui', launcherProtocol: 1, repo: repository, headRepo: options.headRepo,
      pr: options.pr, commitSha: options.commitSha, branch: options.branch, title: options.title ?? null,
      builtAt: options.builtAt ?? new Date().toISOString(), desktopVersion, target: options.target,
      frontend, backend, resources: 'assets', webAssets: 'web', files,
    };
    const manifestSource = `${JSON.stringify(manifest, null, 2)}\n`;
    if (Buffer.byteLength(manifestSource) > maxManifestBytes) throw new Error('Native preview manifest exceeds size limit');
    await writeFile(join(output, manifestName), manifestSource, { flag: 'wx' });
    const [os, cpu] = options.target.split('-');
    await writeFile(join(output, 'package.json'), `${JSON.stringify({
      name: nativePreviewPackageName(options.target), version: '0.0.0', description: 'Kimi Code GPUI PR preview',
      os: [os], cpu: [cpu], files: ['**/*'], license: 'Apache-2.0',
    }, null, 2)}\n`, { flag: 'wx' });
    const manifestSha256 = await hashNativePreviewFile(join(output, manifestName));
    await verifyNativePrPreviewPackage(output, { target: options.target, pr: options.pr, commitSha: options.commitSha, manifestSha256 });
    return { outDir: output, manifest, manifestSha256, packageUrl: nativePreviewPackageUrl(options.target, options.commitSha) };
  } catch (error) {
    await rm(output, { recursive: true, force: true });
    throw error;
  }
}

export async function verifyNativePrPreviewPackage(directory, expected) {
  const root = resolve(directory);
  const files = await inventory(root);
  const manifestFile = files.find((file) => file.path === manifestName);
  if (!manifestFile || manifestFile.size > maxManifestBytes) throw new Error('Native preview manifest is missing or too large');
  if (await hashNativePreviewFile(join(root, manifestName)) !== expected.manifestSha256) throw new Error('Native preview manifest identity or trusted digest mismatch');
  const manifest = JSON.parse(await readFile(join(root, manifestName), 'utf8'));
  assertMetadata(manifest);
  if (typeof manifest.builtAt !== 'string' || !manifest.builtAt || typeof manifest.desktopVersion !== 'string' || !manifest.desktopVersion) throw new Error('Missing native preview build metadata');
  if (manifest.schemaVersion !== 1 || manifest.runtime !== 'gpui' || manifest.launcherProtocol !== 1
      || manifest.repo !== repository || manifest.headRepo !== repository
      || manifest.target !== expected.target || manifest.pr !== expected.pr || manifest.commitSha !== expected.commitSha) {
    throw new Error('Native preview manifest identity or trusted digest mismatch');
  }
  if (!Array.isArray(manifest.files) || !manifest.files.length || manifest.files.length > maxFiles) throw new Error('Invalid native preview file inventory');
  const suffix = manifest.target.startsWith('win32-') ? '.exe' : '';
  if (manifest.frontend !== `kimi-desktop${suffix}` || manifest.backend !== `backend/kimi-desktop-backend${suffix}` || manifest.resources !== 'assets' || manifest.webAssets !== 'web'
      || !manifest.files.some((file) => file.path === manifest.frontend && file.executable)
      || !manifest.files.some((file) => file.path === manifest.backend && file.executable)
      || !manifest.files.some((file) => file.path.startsWith('assets/'))
      || !manifest.files.some((file) => file.path === 'web/index.html')
      || (manifest.target.startsWith('darwin-') && !manifest.files.some((file) => file.path === 'native/clamshell-tool/clamshell-tool' && file.executable))) throw new Error('Invalid native preview entry paths or resources');
  const actual = new Map(files.filter((file) => ![manifestName, 'package.json'].includes(file.path)).map((file) => [file.path, file]));
  if (actual.size !== manifest.files.length) throw new Error('Native preview contains missing or unlisted files');
  const seen = new Set();
  for (const file of manifest.files) {
    assertNativePreviewPath(file.path);
    const found = actual.get(file.path);
    if (!found || seen.has(file.path.toLowerCase()) || !/^[a-f0-9]{64}$/.test(file.sha256) || found.size !== file.size
        || typeof file.executable !== 'boolean' || await hashNativePreviewFile(found.absolute) !== file.sha256) {
      throw new Error(`Native preview file verification failed: ${file.path}`);
    }
    seen.add(file.path.toLowerCase());
  }
  await verifyNativeWebAssets(join(root, manifest.webAssets), files.filter((file) => file.path.startsWith('web/')).map((file) => ({ ...file, path: file.path.slice(4) })));
  await verifyNativePreviewMachine(join(root, manifest.frontend), manifest.target);
  await verifyNativePreviewMachine(join(root, manifest.backend), manifest.target);
  if (manifest.target.startsWith('darwin-')) await verifyNativePreviewMachine(join(root, 'native/clamshell-tool/clamshell-tool'), manifest.target);
  return manifest;
}

async function main() {
  const args = process.argv.slice(2);
  const option = (name, fallback) => { const index = args.indexOf(`--${name}`); return index < 0 ? fallback : args[index + 1]; };
  const result = await stageNativePrPreviewPackage({
    target: option('target', process.env.KIMI_PR_TARGET), frontend: option('frontend'), backendDir: option('backend-dir'),
    assetsDir: option('assets-dir'), webAssetsDir: option('web-assets-dir'), nativeHelpersDir: option('native-helpers-dir'), outDir: option('out-dir'), pr: Number(option('pr', process.env.KIMI_PR_NUMBER)),
    commitSha: option('sha', process.env.KIMI_PR_HEAD_SHA), branch: option('branch', process.env.KIMI_PR_HEAD_REF),
    headRepo: option('head-repo', process.env.KIMI_PR_HEAD_REPO), title: option('title', process.env.KIMI_PR_TITLE),
  });
  console.log(JSON.stringify({ outDir: result.outDir, manifestSha256: result.manifestSha256, packageUrl: result.packageUrl }));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => { console.error(error.message); process.exitCode = 1; });
}
