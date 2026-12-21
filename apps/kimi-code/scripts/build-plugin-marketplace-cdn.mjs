#!/usr/bin/env bun
import { cp, mkdir, readdir, rm, stat, writeFile } from 'node:fs/promises';
import { basename, dirname, extname, isAbsolute, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';

import { readPluginManifestVersion } from './plugin-manifest-version.mjs';

const SCRIPT_DIR = import.meta.dirname;
const REPO_ROOT = resolve(SCRIPT_DIR, '../../..');
const DEFAULT_PLUGINS_ROOT = resolve(REPO_ROOT, 'plugins');
const DEFAULT_OUT_DIR = resolve(DEFAULT_PLUGINS_ROOT, 'cdn');
const SENTINEL = '.kimi-plugin-marketplace-build.json';
const SKIP_DIRS = new Set(['.git', 'node_modules']);
const SKIP_FILES = new Set(['.DS_Store']);
const EXTRA_CDN_PLUGIN_SOURCES = ['./official/kimi-webbridge'];

const isMain =
  process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href;
if (isMain) {
  try {
    const options = parseArgs(process.argv.slice(2));
    const pluginsRoot = resolve(options.pluginsRoot ?? DEFAULT_PLUGINS_ROOT);
    const outDir = resolve(options.outDir ?? DEFAULT_OUT_DIR);
    await buildPluginMarketplaceCdn({ pluginsRoot, outDir });
  } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    process.exit(1);
  }
}

export async function buildPluginMarketplaceCdn({ pluginsRoot, outDir }) {
  assertSafeOutputDir(pluginsRoot, outDir);
  await prepareOutputDir(outDir);

  const marketplacePath = resolveInsideRoot(pluginsRoot, 'marketplace.json');
  const raw = await Bun.file(marketplacePath).text();
  const parsed = JSON.parse(raw);
  if (!isRecord(parsed) || !Array.isArray(parsed.plugins)) {
    throw new Error('plugins/marketplace.json must contain a "plugins" array.');
  }

  const archives = [];
  const plugins = [];
  for (const entry of parsed.plugins) {
    if (!isRecord(entry) || typeof entry.source !== 'string') {
      plugins.push(entry);
      continue;
    }
    const result = await materializeEntrySource(entry.source, pluginsRoot, outDir);
    let stamped = { ...entry, source: result.source };
    if (result.sha256sum !== undefined) stamped = { ...stamped, sha256sum: result.sha256sum };
    if (isLocalRelativeSource(entry.source)) {
      // Stamp the version from the plugin's real manifest so "latest" stays truthful.
      const version = await readPluginManifestVersion(resolveInsideRoot(pluginsRoot, entry.source));
      if (version !== undefined) stamped = { ...stamped, version };
    }
    plugins.push(stamped);
    if (result.archive !== undefined) archives.push(result.archive);
  }

  // WebBridge is injected by v2 clients rather than listed in the remote
  // catalog, but its managed plugin still needs a CDN artifact.
  for (const source of EXTRA_CDN_PLUGIN_SOURCES) {
    const archive = stripRelativePrefix(withZipExtension(source));
    if (archives.includes(archive)) continue;
    const result = await materializeEntrySource(source, pluginsRoot, outDir);
    if (result.archive !== undefined) archives.push(result.archive);
  }

  const outputMarketplace = {
    ...parsed,
    plugins,
  };
  await writeFile(
    resolveInsideRoot(outDir, 'marketplace.json'),
    JSON.stringify(outputMarketplace, null, 2) + '\n',
    'utf8',
  );
  await writeFile(
    resolveInsideRoot(outDir, SENTINEL),
    JSON.stringify(
      {
        generatedBy: 'build-plugin-marketplace-cdn',
        generatedAt: new Date().toISOString(),
        pluginsRoot,
      },
      null,
      2,
    ) + '\n',
    'utf8',
  );

  process.stdout.write(`Plugin marketplace CDN artifacts written to ${outDir}\n`);
  process.stdout.write(`  marketplace.json\n`);
  for (const archive of archives) {
    process.stdout.write(`  ${archive}\n`);
  }
}

async function materializeEntrySource(source, pluginsRoot, outDir) {
  if (!isLocalRelativeSource(source)) return { source };

  const sourcePath = resolveInsideRoot(pluginsRoot, source);
  const info = await stat(sourcePath).catch(() => undefined);
  if (info === undefined) {
    throw new Error(`Marketplace source does not exist: ${source}`);
  }

  if (info.isDirectory()) {
    const zipSource = withZipExtension(source);
    const zipRel = stripRelativePrefix(zipSource);
    const outputFile = resolveInsideRoot(outDir, zipRel);
    await zipDirectory(sourcePath, outputFile);
    return { source: zipSource, archive: zipRel, sha256sum: await fileSha256(outputFile) };
  }

  if (info.isFile() && extname(sourcePath) === '.zip') {
    const zipRel = stripRelativePrefix(source);
    await mkdir(dirname(resolveInsideRoot(outDir, zipRel)), { recursive: true });
    const outputFile = resolveInsideRoot(outDir, zipRel);
    await cp(sourcePath, outputFile);
    return { source, archive: zipRel, sha256sum: await fileSha256(outputFile) };
  }

  throw new Error(`Marketplace source must be a directory or .zip file: ${source}`);
}

async function fileSha256(file) {
  const hash = new Bun.CryptoHasher('sha256');
  const reader = Bun.file(file).stream().getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    hash.update(value);
  }
  return hash.digest('hex');
}

async function zipDirectory(sourceRoot, outputFile) {
  await mkdir(dirname(outputFile), { recursive: true });
  const entries = {};
  await addDirectoryToZip(entries, sourceRoot, sourceRoot, basename(sourceRoot));
  await Bun.Archive.write(outputFile, entries, { format: 'zip' });
}

async function addDirectoryToZip(entries, root, baseRoot, zipRoot) {
  const dirEntries = await readdir(root, { withFileTypes: true });
  dirEntries.sort((a, b) => a.name.localeCompare(b.name));
  for (const entry of dirEntries) {
    if (entry.isDirectory() && SKIP_DIRS.has(entry.name)) continue;
    if (entry.isFile() && SKIP_FILES.has(entry.name)) continue;

    const absolutePath = resolve(root, entry.name);
    if (entry.isDirectory()) {
      await addDirectoryToZip(entries, absolutePath, baseRoot, zipRoot);
    } else if (entry.isFile()) {
      const relativePath = relative(baseRoot, absolutePath).replaceAll(sep, '/');
      entries[`${zipRoot}/${relativePath}`] = Bun.file(absolutePath);
    }
  }
}

async function prepareOutputDir(outDir) {
  const existing = await stat(outDir).catch(() => undefined);
  if (existing === undefined) {
    await mkdir(outDir, { recursive: true });
    return;
  }
  if (!existing.isDirectory()) {
    throw new Error(`Output path exists and is not a directory: ${outDir}`);
  }
  const entries = await readdir(outDir);
  if (entries.length > 0 && !entries.includes(SENTINEL)) {
    throw new Error(
      `Refusing to overwrite non-generated output directory: ${outDir}\n` +
        `Choose an empty --out-dir or remove it manually.`,
    );
  }
  await rm(outDir, { recursive: true, force: true });
  await mkdir(outDir, { recursive: true });
}

function assertSafeOutputDir(pluginsRoot, outDir) {
  if (outDir === pluginsRoot) {
    throw new Error('Output directory must not be the plugins root.');
  }
  if (isWithin(pluginsRoot, outDir)) {
    throw new Error('Output directory must not contain the plugins root.');
  }
}

function resolveInsideRoot(root, input) {
  const resolved = resolve(root, input);
  if (!isWithin(resolved, root)) {
    throw new Error(`Path escapes root: ${input}`);
  }
  return resolved;
}

function isWithin(candidate, root) {
  const relativePath = relative(root, candidate);
  return relativePath === '' || (!relativePath.startsWith('..') && !isAbsolute(relativePath));
}

function isLocalRelativeSource(source) {
  const trimmed = source.trim();
  return (
    trimmed.length > 0 &&
    !trimmed.startsWith('http://') &&
    !trimmed.startsWith('https://') &&
    !trimmed.startsWith('file://') &&
    !trimmed.startsWith('/') &&
    !trimmed.startsWith('~/') &&
    trimmed !== '~'
  );
}

function withZipExtension(source) {
  const trimmed = source.trim().replace(/\/+$/, '');
  return extname(trimmed) === '.zip' ? trimmed : `${trimmed}.zip`;
}

function stripRelativePrefix(source) {
  return source.trim().replace(/^\.\//, '');
}

function isRecord(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function parseArgs(args) {
  const out = {};
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === '--plugins-root') {
      out.pluginsRoot = requiredValue(args, ++i, arg);
      continue;
    }
    if (arg === '--out-dir') {
      out.outDir = requiredValue(args, ++i, arg);
      continue;
    }
    if (arg === '-h' || arg === '--help') {
      printHelp();
      process.exit(0);
    }
    throw new Error(`Unknown argument: ${arg}`);
  }
  return out;
}

function requiredValue(args, index, flag) {
  const value = args[index];
  if (value === undefined || value.startsWith('--')) {
    throw new Error(`${flag} requires a value.`);
  }
  return value;
}

function printHelp() {
  process.stdout.write(`Usage: bun run build:plugin-marketplace [-- --out-dir <dir>]\n`);
  process.stdout.write(`\n`);
  process.stdout.write(`Build CDN-ready plugin marketplace artifacts.\n`);
  process.stdout.write(`\n`);
  process.stdout.write(`Options:\n`);
  process.stdout.write(
    `  --plugins-root <dir>  Source plugins root. Default: ${DEFAULT_PLUGINS_ROOT}\n`,
  );
  process.stdout.write(`  --out-dir <dir>       Output directory. Default: ${DEFAULT_OUT_DIR}\n`);
}
