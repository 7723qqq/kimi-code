import { mkdtemp, mkdir, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { afterEach, expect, test } from 'bun:test';
import { parse } from 'yaml';
import { expectRejection } from '../../packages/agent-core-v2/test/helpers/assertions';
import {
  assertNativePreviewPath,
  hashNativePreviewFile,
  nativePreviewPackageName,
  nativePreviewTargets,
  stageNativePrPreviewPackage,
  verifyNativePrPreviewPackage,
  type NativePreviewStageOptions,
} from '../../apps/desktop/scripts/stage-native-pr-preview-package.mjs';
import { nativePreviewIntegrityStatuses } from '../../apps/desktop/scripts/publish-native-pr-preview-status.mjs';
import { nativeHostIdentity, nativeMacInfoPlist, nativeLinuxDesktopEntry, refreshNativeHostManifest, stageNativeHostPackage } from '../../apps/desktop/scripts/stage-native-host-package.mjs';
import { nativeHostRustTargets, writeNativeHostUpdateMetadata } from '../../apps/desktop/scripts/package-native-host.mjs';

const root = resolve(import.meta.dirname, '../..');
const sha = '0123456789abcdef0123456789abcdef01234567';
const temporary: string[] = [];

afterEach(async () => {
  for (const directory of temporary.splice(0)) await rm(directory, { recursive: true, force: true });
});

async function expectFailure(promise: Promise<unknown>, message = ''): Promise<void> {
  await expectRejection(promise, (error) => error instanceof Error && error.message.includes(message));
}

function executable(target: string): Buffer {
  const bytes = Buffer.alloc(256);
  if (target.startsWith('win32')) {
    bytes.write('MZ');
    bytes.writeUInt32LE(128, 60);
    bytes.write('PE\0\0', 128);
    bytes.writeUInt16LE(0x8664, 132);
  } else if (target.startsWith('linux')) {
    Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1]).copy(bytes);
    bytes.writeUInt16LE(62, 18);
  } else {
    bytes.writeUInt32LE(0xfeedfacf);
    bytes.writeUInt32LE(target === 'darwin-arm64' ? 0x0100000c : 0x01000007, 4);
  }
  return bytes;
}

async function fixture(target = 'win32-x64'): Promise<NativePreviewStageOptions> {
  await mkdir(join(root, '.tmp'), { recursive: true });
  const directory = await mkdtemp(join(root, '.tmp/native-preview-script-'));
  temporary.push(directory);
  const frontend = join(directory, 'input-frontend');
  const backendDir = join(directory, 'backend');
  const assetsDir = join(directory, 'assets');
  const webAssetsDir = join(directory, 'web');
  await mkdir(join(webAssetsDir, 'assets'), { recursive: true });
  await writeFile(join(webAssetsDir, 'index.html'), '<html><script type="module" src="/assets/main-fixture.js"></script></html>');
  await writeFile(join(webAssetsDir, 'assets/main-fixture.js'), 'export const fixture = true;');
  await mkdir(backendDir);
  await mkdir(assetsDir);
  await writeFile(frontend, executable(target));
  await writeFile(join(backendDir, `kimi-desktop-backend${target.startsWith('win32') ? '.exe' : ''}`), executable(target));
  await writeFile(join(backendDir, 'companion.node'), 'backend-companion');
  await writeFile(join(assetsDir, 'index.html'), '<html>native-assets</html>');
  const nativeHelpersDir = target.startsWith('darwin-') ? join(directory, 'native') : undefined;
  if (nativeHelpersDir) {
    await mkdir(join(nativeHelpersDir, 'clamshell-tool'), { recursive: true });
    await writeFile(join(nativeHelpersDir, 'clamshell-tool/clamshell-tool'), executable(target));
  }
  return { target, frontend, backendDir, assetsDir, webAssetsDir, nativeHelpersDir, outDir: join(directory, 'package'), pr: 42, commitSha: sha, branch: 'feat/native', headRepo: 'MoonshotAI/kimi-code' };
}

test('native preview stages and verifies the complete four-platform layout', async () => {
  for (const target of nativePreviewTargets) {
    const options = await fixture(target);
    const result = await stageNativePrPreviewPackage(options);
    const manifest = await verifyNativePrPreviewPackage(options.outDir, { target, pr: 42, commitSha: sha, manifestSha256: result.manifestSha256 });
    expect(manifest.runtime).toBe('gpui');
    expect(manifest.launcherProtocol).toBe(1);
    expect(manifest.files.map((file) => file.path)).toContain('backend/companion.node');
    expect(manifest.files.map((file) => file.path)).toContain('assets/index.html');
    expect(manifest.resources).toBe('assets');
    expect(manifest.webAssets).toBe('web');
    expect(manifest.files.map((file) => file.path)).toContain('web/index.html');
    expect(manifest.files.map((file) => file.path)).toContain('web/assets/main-fixture.js');
    expect(manifest.files.find((file) => file.path === manifest.frontend)?.executable).toBe(true);
    expect(manifest.files.find((file) => file.path === manifest.backend)?.executable).toBe(true);
    if (target.startsWith('darwin-')) expect(manifest.files.find((file) => file.path === 'native/clamshell-tool/clamshell-tool')?.executable).toBe(true);
    expect(await hashNativePreviewFile(join(options.outDir, 'gpui-manifest.json'))).toBe(result.manifestSha256);
    const pkg: { name: string } = JSON.parse(await readFile(join(options.outDir, 'package.json'), 'utf8'));
    expect(pkg.name).toBe(nativePreviewPackageName(target));
  }
});

test('native macOS preview requires a hashed helper for the selected architecture', async () => {
  const options = await fixture('darwin-arm64');
  const helperRoot = options.nativeHelpersDir;
  if (!helperRoot) throw new Error('macOS fixture helper directory missing');
  await expectFailure(stageNativePrPreviewPackage({ ...options, nativeHelpersDir: undefined }), 'clamshell-tool');
  await writeFile(join(helperRoot, 'clamshell-tool/clamshell-tool'), executable('darwin-x64'));
  await expectFailure(stageNativePrPreviewPackage(options), 'format or machine');
  const universal = Buffer.alloc(512 + 256);
  universal.writeUInt32BE(0xcafebabe);
  universal.writeUInt32BE(2, 4);
  for (const [index, target] of ['darwin-arm64', 'darwin-x64'].entries()) {
    const entry = 8 + index * 20;
    universal.writeUInt32BE(target === 'darwin-arm64' ? 0x0100000c : 0x01000007, entry);
    universal.writeUInt32BE(256 + index * 256, entry + 8);
    universal.writeUInt32BE(256, entry + 12);
    executable(target).copy(universal, 256 + index * 256);
  }
  await writeFile(join(helperRoot, 'clamshell-tool/clamshell-tool'), universal);
  const staged = await stageNativePrPreviewPackage(options);
  expect(staged.manifest.files.find((file) => file.path === 'native/clamshell-tool/clamshell-tool')?.sha256).toMatch(/^[a-f0-9]{64}$/u);
});

test('native preview requires a compiled web root separately from GPUI resources', async () => {
  const options = await fixture();
  for (const source of ['<html>missing entry</html>', '<script type="module" src="/src/main.ts"></script>', '<script src="/assets/absent.js"></script>']) {
    await writeFile(join(options.webAssetsDir, 'index.html'), source);
    await expectFailure(stageNativePrPreviewPackage(options), 'web');
  }
  await expectFailure(stageNativePrPreviewPackage({ ...options, webAssetsDir: options.assetsDir }), 'web');
});

test('native preview refuses existing or overlapping output without deleting prior files', async () => {
  const options = await fixture();
  await mkdir(options.outDir);
  await writeFile(join(options.outDir, 'keep'), 'existing user output');
  await expectFailure(stageNativePrPreviewPackage(options));
  expect(await readFile(join(options.outDir, 'keep'), 'utf8')).toBe('existing user output');
  await expectFailure(stageNativePrPreviewPackage({ ...options, outDir: join(options.backendDir, 'nested') }), 'separate');
});

test('native preview rejects tampering, changed identities, unlisted files and wrong machines', async () => {
  const options = await fixture();
  const result = await stageNativePrPreviewPackage(options);
  const expected = { target: options.target, pr: 42, commitSha: sha, manifestSha256: result.manifestSha256 };
  await expectFailure(verifyNativePrPreviewPackage(options.outDir, { ...expected, manifestSha256: '0'.repeat(64) }), 'digest');
  await expectFailure(verifyNativePrPreviewPackage(options.outDir, { ...expected, target: 'linux-x64' }), 'identity');
  await writeFile(join(options.outDir, 'extra'), 'unlisted');
  await expectFailure(verifyNativePrPreviewPackage(options.outDir, expected), 'unlisted');
  await rm(join(options.outDir, 'extra'));
  await writeFile(join(options.outDir, 'assets/index.html'), 'tampered');
  await expectFailure(verifyNativePrPreviewPackage(options.outDir, expected), 'verification failed');
  await writeFile(join(options.outDir, 'gpui-manifest.json'), Buffer.alloc(8 * 1024 ** 2 + 1));
  await expectFailure(verifyNativePrPreviewPackage(options.outDir, expected), 'too large');
  const wrongMachine = await fixture('linux-x64');
  await writeFile(wrongMachine.frontend, executable('darwin-arm64'));
  await expectFailure(stageNativePrPreviewPackage(wrongMachine), 'wrong format or machine');
});

test('native preview path and publisher guards cover Windows names, forks and symlinks', async () => {
  for (const path of ['../escape', '/absolute', 'C:/escape', 'a\\b', 'a//b', 'NUL.txt', 'com1.log', 'a/name.', 'a/name ', 'a/x:stream', 'a/\0', 'a/\u0085']) {
    expect(() => assertNativePreviewPath(path)).toThrow();
  }
  const options = await fixture();
  await expectFailure(stageNativePrPreviewPackage({ ...options, headRepo: 'external/fork' }), 'first-party');
  await expectFailure(stageNativePrPreviewPackage({ ...options, commitSha: '123' }), 'SHA');
  await expectFailure(stageNativePrPreviewPackage({ ...options, target: 'win32-arm64' }), 'Unsupported');
  if (process.platform !== 'win32') {
    await symlink(options.frontend, join(options.assetsDir, 'link'));
    await expectFailure(stageNativePrPreviewPackage(options), 'symbolic link');
  }
});

test('native preview publishes four exact-commit trusted digest status payloads after package verification', async () => {
  const first = await fixture();
  const directory = join(first.outDir, '..', 'published');
  await mkdir(directory);
  for (const target of nativePreviewTargets) {
    const options = await fixture(target);
    await stageNativePrPreviewPackage({ ...options, outDir: join(directory, `desktop-pr-preview-gpui-${target}`) });
  }
  const statuses = await nativePreviewIntegrityStatuses(directory, sha, 'MoonshotAI/kimi-code');
  expect(statuses).toHaveLength(4);
  for (const status of statuses) {
    expect(status.state).toBe('success');
    expect(status.description).toMatch(/^sha256:[a-f0-9]{64}$/u);
    expect(status.target_url).toEndWith(`@${sha}`);
    expect(status.context).toStartWith('gpui-preview/');
  }
  await writeFile(join(directory, 'desktop-pr-preview-gpui-win32-x64/assets/index.html'), 'tampered');
  await expectFailure(nativePreviewIntegrityStatuses(directory, sha, 'MoonshotAI/kimi-code'), 'verification failed');
});

test('native CI builds head-commit executables for four targets and publishes integrity only after pkg.pr.new', async () => {
  const workflow = parse(await readFile(join(root, '.github/workflows/pkg-pr-new.yml'), 'utf8')) as {
    jobs: { backend: { steps: { with?: { ref?: string } }[] }; gpui: { strategy: { matrix: { include: { target: string }[] } }; steps: { uses?: string; name?: string; run?: string; with?: { ref?: string } }[] }; publish: { permissions: { statuses: string }; steps: { name?: string; with?: { ref?: string } }[] } };
  };
  expect(workflow.jobs.gpui.strategy.matrix.include.map((entry) => entry.target).sort()).toEqual([...nativePreviewTargets].sort());
  expect(workflow.jobs.backend.steps[0]?.with?.ref).toBe('${{ github.event.pull_request.head.sha }}');
  expect(workflow.jobs.gpui.steps[0]?.with?.ref).toBe('${{ github.event.pull_request.head.sha }}');
  expect(workflow.jobs.publish.steps[0]?.with?.ref).toBe('${{ github.event.pull_request.head.sha }}');
  expect(workflow.jobs.publish.permissions.statuses).toBe('write');
  const nativeSteps = workflow.jobs.gpui.steps;
  expect(nativeSteps.find((step) => step.name === 'Install dependencies and build backend Web root')?.run).toContain('build:web');
  expect(nativeSteps.find((step) => step.name === 'Stage complete GPUI platform package')?.run).toContain('--web-assets-dir apps/desktop/web-dist');
  expect(nativeSteps.find((step) => step.name === 'Start staged backend and verify packaged Web assets')?.run).toContain('verify-native-pr-preview-runtime.mjs');
  expect(nativeSteps.find((step) => step.name === 'Verify real macOS URL-open across host and preview processes')?.run).toContain('verify-native-pr-preview-url-open.mjs');
  const steps = workflow.jobs.publish.steps.map((step) => step.name);
  expect(steps.indexOf('Publish native manifest integrity statuses')).toBeGreaterThan(steps.indexOf('Publish pkg.pr.new preview'));
});


test('native installed channels declare platform URL handlers with distinct identities', () => {
  expect(nativeHostIdentity('1.8.1')).toMatchObject({ channel: 'stable', scheme: 'kimi-code', appId: 'com.kimi.code.desktop' });
  expect(nativeHostIdentity('1.8.2-canary.10')).toMatchObject({ channel: 'canary', scheme: 'kimi-code-canary', executable: 'kimi-code-canary' });
  expect(nativeHostIdentity('1.8.2-preview.4')).toMatchObject({ channel: 'preview', scheme: null });
  expect(() => nativeHostIdentity('1.8.2-beta.1')).toThrow('canary or preview');
  for (const version of ['1.8.1', '1.8.2-canary.10', '1.8.2-preview.4']) {
    const identity = nativeHostIdentity(version);
    const plist = nativeMacInfoPlist(version, 12345);
    expect(plist).toContain(`<key>CFBundleExecutable</key><string>${identity.executable}</string>`);
    expect(plist).toContain('<key>CFBundleVersion</key><string>2.23.45</string>');
    const desktop = nativeLinuxDesktopEntry(version);
    expect(desktop).toContain(`Exec=/usr/lib/${identity.executable}/${identity.executable} %U`);
    if (identity.scheme) {
      expect(plist).toContain(`<key>CFBundleURLSchemes</key><array><string>${identity.scheme}</string>`);
      expect(desktop).toContain(`MimeType=x-scheme-handler/${identity.scheme};`);
    } else {
      expect(plist).not.toContain('CFBundleURLTypes');
      expect(desktop).not.toContain('MimeType=');
    }
  }
  expect(() => nativeMacInfoPlist('1.8.1', 0)).toThrow('build number');
  expect(() => nativeMacInfoPlist('1.8.1', 99990000)).toThrow('build number');
  expect(Object.keys(nativeHostRustTargets).sort()).toEqual([...nativePreviewTargets].sort());
});

test('native installed host stages real backend and Web roots for all supported platforms', async () => {
  for (const target of nativePreviewTargets) {
    const input = await fixture(target);
    const directory = join(input.outDir, '..');
    const windowsBashDir = join(directory, 'bash');
    const webview2Setup = join(directory, 'webview2.exe');
    if (target.startsWith('win32')) {
      await mkdir(join(windowsBashDir, 'usr/bin'), { recursive: true });
      await writeFile(join(windowsBashDir, 'usr/bin/bash.exe'), executable(target));
      await writeFile(webview2Setup, executable(target));
    }
    const staged = await stageNativeHostPackage({ ...input, version: '1.8.2-canary.1', windowsBashDir: target.startsWith('win32') ? windowsBashDir : undefined, webview2Setup: target.startsWith('win32') ? webview2Setup : undefined });
    expect(await readFile(join(staged.payload, 'backend/companion.node'), 'utf8')).toBe('backend-companion');
    expect(await readFile(join(staged.payload, 'desktop-dist/index.html'), 'utf8')).toContain('main-fixture.js');
    const manifestPath = join(staged.payload, 'native-host.json');
    const before = JSON.parse(await readFile(manifestPath, 'utf8')) as { executable: string; signatureManagedFiles: string[]; files: { path: string; sha256: string }[] };
    expect(before.signatureManagedFiles).toEqual(target.startsWith('darwin-') ? [before.executable] : []);
    expect(before.files.some((file) => file.path === before.executable)).toBe(!target.startsWith('darwin-'));
    const companion = before.files.find((file) => file.path.endsWith('backend/companion.node'));
    expect(companion?.sha256).toBe(await hashNativePreviewFile(join(staged.payload, 'backend/companion.node')));
    await writeFile(join(staged.payload, 'backend/companion.node'), 'signed-backend-companion');
    await refreshNativeHostManifest(staged);
    const after = JSON.parse(await readFile(manifestPath, 'utf8')) as { files: { path: string; sha256: string }[] };
    expect(after.files.find((file) => file.path.endsWith('backend/companion.node'))?.sha256).not.toBe(companion?.sha256);
    expect(after.files.some((file) => file.path.endsWith('native-host.json'))).toBe(false);
    await expectFailure(refreshNativeHostManifest({ ...staged, binary: join(directory, 'elsewhere') }), 'staging paths');
    if (target.startsWith('darwin-')) expect(await readFile(join(staged.output, `${staged.name}.app/Contents/Info.plist`), 'utf8')).toContain('kimi-code-canary');
    if (target === 'linux-x64') expect(await readFile(join(staged.output, 'usr/share/applications/kimi-code-canary.desktop'), 'utf8')).toContain('x-scheme-handler/kimi-code-canary');
  }
});

test('native installed staging rejects missing prerequisites before touching output', async () => {
  const windows = await fixture('win32-x64');
  await expectFailure(stageNativeHostPackage({ ...windows, version: '1.8.1' }), 'bundled Bash');
  const mac = await fixture('darwin-arm64');
  await expectFailure(stageNativeHostPackage({ ...mac, version: '1.8.1', nativeHelpersDir: undefined }), 'clamshell-tool');
  const linux = await fixture('linux-x64');
  await mkdir(linux.outDir);
  await writeFile(join(linux.outDir, 'keep'), 'existing-user-content');
  await expectFailure(stageNativeHostPackage({ ...linux, version: '1.8.1' }));
  expect(await readFile(join(linux.outDir, 'keep'), 'utf8')).toBe('existing-user-content');
});

test('native update metadata hashes final artifacts and publishes each architecture independently', async () => {
  for (const target of nativePreviewTargets) {
    const input = await fixture(target);
    const out = join(input.outDir, '..');
    const identity = nativeHostIdentity('1.8.2-canary.1');
    const extensions = target.startsWith('win32') ? ['exe'] : target.startsWith('darwin') ? ['dmg', 'zip'] : ['deb', 'rpm'];
    for (const extension of extensions) await writeFile(join(out, `KimiCodeNative-${identity.version}-${target}.${extension}`), `final-signed-${extension}`);
    const staged = { ...identity, target, output: input.outDir, payload: input.outDir, binary: input.frontend };
    const files = await writeNativeHostUpdateMetadata(staged, out);
    expect(files).toHaveLength(extensions.length);
    expect(files.every((file) => /^[a-zA-Z0-9+/]{86}==$/u.test(file.sha512))).toBe(true);
    const feed = parse(await readFile(join(out, `native-canary-${target}.yml`), 'utf8')) as { runtime: string; files: { url: string }[] };
    expect(feed.runtime).toBe('gpui');
    expect(feed.files.every((file) => file.url.includes(`-${target}.`) && !file.url.endsWith('.zip'))).toBe(true);
    const publication = JSON.parse(await readFile(join(out, `native-publication-${target}.json`), 'utf8')) as { files: { destination: string }[] };
    expect(publication.files.every((file) => file.destination.startsWith(`desktop/native/${target}/`))).toBe(true);
    expect(publication.files.some((file) => file.destination.endsWith('/canary.yml'))).toBe(true);
    const previous = files[0]?.sha512;
    const first = files[0];
    if (!first) throw new Error('Missing native update artifact');
    await writeFile(join(out, first.url), 'new-signature');
    expect((await writeNativeHostUpdateMetadata(staged, out))[0]?.sha512).not.toBe(previous);
  }
});

test('native delivery workflow signs both installed executables and installer before writing feed hashes', async () => {
  const workflow = parse(await readFile(join(root, '.github/workflows/desktop-native-build.yml'), 'utf8')) as { jobs: { package: { steps: { name?: string; run?: string }[] } } };
  const steps = workflow.jobs.package.steps;
  const names = steps.map((step) => step.name);
  expect(names.indexOf('Produce Windows uninstaller for signing')).toBeLessThan(names.indexOf('Sign Windows native host and uninstaller'));
  expect(names.indexOf('Sign Windows native backend')).toBeLessThan(names.indexOf('Build Windows native installer'));
  expect(names.indexOf('Sign Windows native installer')).toBeLessThan(names.indexOf('Produce final signed Windows checksums and native feed'));
  expect(steps.find((step) => step.name === 'Build signed native macOS or Linux installers')?.run).toContain('dist:native');
  const entry = parse(await readFile(join(root, '.github/workflows/desktop-build.yml'), 'utf8')) as { jobs: Record<string, { uses?: string; needs?: string[] }> };
  expect(entry.jobs['native-package']?.uses).toBe('./.github/workflows/desktop-native-build.yml');
  expect(entry.jobs['publish-canary']?.needs).toContain('native-package');
});
