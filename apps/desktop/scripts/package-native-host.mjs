import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { chmod, copyFile, mkdir, open, readFile, readdir, symlink, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import semver from 'semver';
import { inventory, hashNativePreviewFile } from './stage-native-pr-preview-package.mjs';
import { nativeHostIdentity, refreshNativeHostManifest, stageNativeHostPackage } from './stage-native-host-package.mjs';

export const nativeHostRustTargets = {
  'win32-x64': 'x86_64-pc-windows-msvc',
  'darwin-arm64': 'aarch64-apple-darwin',
  'darwin-x64': 'x86_64-apple-darwin',
  'linux-x64': 'x86_64-unknown-linux-gnu',
};

const root = resolve(import.meta.dirname, '../../..');
const desktop = join(root, 'apps/desktop');
function run(command, args, options = {}) {
  const result = Bun.spawnSync([command, ...args], { cwd: root, stdout: 'inherit', stderr: 'inherit', ...options });
  if (result.exitCode !== 0) throw new Error(`Native packaging command failed: ${command} (exit ${result.exitCode})`);
}
function nsis(value) {
  if (/[\r\n\0]/u.test(value)) throw new Error('Invalid NSIS value');
  return value.replaceAll('$', '$$').replaceAll('"', '$\\"');
}

export async function packageNativeHost(options) {
  const identity = nativeHostIdentity(options.version);
  const target = options.target;
  const rustTarget = nativeHostRustTargets[target];
  if (!rustTarget || options.rustTarget && options.rustTarget !== rustTarget) throw new Error('Native host target and Rust target differ');
  if (target !== `${process.platform}-${process.arch}`) throw new Error('Native installers must be built on their matching platform and architecture');
  const out = resolve(options.outDir);
  await mkdir(out, { recursive: true });
  const stage = join(out, 'stage');
  const windows = target === 'win32-x64';
  const mac = target.startsWith('darwin-');
  if (!options.skipBuild) {
    run(process.execPath, ['run', 'build:packages']);
    run(process.execPath, ['--filter', 'kimi-code-app', 'run', 'build:web']);
    run(process.execPath, ['--filter', 'kimi-code-app', 'run', 'backend:build']);
    if (mac) run(process.execPath, ['--filter', 'kimi-code-app', 'run', 'build:native:clamshell']);
    if (windows) run(process.execPath, ['--filter', 'kimi-code-app', 'run', 'prepare:windows-bash']);
    run('cargo', ['build', '--locked', '--release', '-p', 'kimi-desktop', '--target', rustTarget], { cwd: join(root, 'rust'), env: { ...process.env, KIMI_DESKTOP_BUILD_VERSION: identity.version } });
  }
  const frontend = resolve(options.frontend ?? join(root, 'rust/target', rustTarget, 'release', `kimi-desktop${windows ? '.exe' : ''}`));
  const check = Bun.spawnSync([frontend, '--native-package-identity'], { cwd: root, stdout: 'pipe', stderr: 'pipe' });
  if (check.exitCode !== 0) throw new Error(`Cannot inspect native host build identity: ${new TextDecoder().decode(check.stderr)}`);
  const actual = JSON.parse(new TextDecoder().decode(check.stdout));
  if (actual.runtime !== 'gpui' || actual.version !== identity.version || actual.packaged !== true || actual.target !== target) throw new Error('Native host executable build version, packaging or target differs from the installer');
  let bootstrap = options.webview2Setup;
  if (windows && !bootstrap) {
    bootstrap = join(out, 'MicrosoftEdgeWebview2Setup.exe');
    const response = await fetch('https://go.microsoft.com/fwlink/p/?LinkId=2124703');
    if (!response.ok) throw new Error(`Cannot acquire WebView2 bootstrapper: ${response.status}`);
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (bytes.length > 16 * 1024 * 1024) throw new Error('WebView2 bootstrapper exceeds 16 MiB');
    await writeFile(bootstrap, bytes, { flag: 'wx' });
  }
  if (windows) {
    run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', '$s=Get-AuthenticodeSignature -LiteralPath $env:KIMI_WEBVIEW_SETUP; if($s.Status -ne "Valid" -or $s.SignerCertificate.Subject -notmatch "O=Microsoft Corporation") { throw "WebView2 bootstrapper signature is invalid" }'], { env: { ...process.env, KIMI_WEBVIEW_SETUP: resolve(bootstrap) } });
  }
  const nativeHelpersDir = mac ? join(out, 'helpers') : undefined;
  if (mac) {
    await mkdir(join(nativeHelpersDir, 'clamshell-tool'), { recursive: true });
    await copyFile(join(desktop, 'native/clamshell-tool/dist/clamshell-tool'), join(nativeHelpersDir, 'clamshell-tool/clamshell-tool'));
  }
  const staged = await stageNativeHostPackage({ target, version: identity.version, buildNumber: options.buildNumber, frontend,
    backendDir: options.backendDir ?? join(desktop, 'build/backend'), webAssetsDir: options.webAssetsDir ?? join(desktop, 'web-dist'), nativeHelpersDir,
    windowsBashDir: windows ? join(desktop, 'resources-stage/windows-bash') : undefined, webview2Setup: bootstrap, outDir: stage });
  await writeFile(join(out, 'native-stage.json'), `${JSON.stringify(staged, null, 2)}\n`, { flag: 'wx' });
  if (options.stageOnly) return staged;
  if (windows) {
    if (!options.unsigned) throw new Error('Windows release packaging requires --stage-only, signed payload and uninstaller, then --installers-only');
    await createNativeUninstaller(staged, { ...options, outDir: out });
  }
  await createNativeInstallers(staged, { ...options, outDir: out });
  if (windows && options.unsigned) await writeNativeHostUpdateMetadata(staged, out);
  return staged;
}

function nativeUninstallCommands(files) {
  const owned = files.filter((file) => file.path !== 'Uninstall.exe');
  const folders = new Set();
  for (const file of owned) { let path = dirname(file.path); while (path !== '.') { folders.add(path); path = dirname(path); } }
  return `${[...owned.map((file) => `Delete "$INSTDIR\\${nsis(file.path.replaceAll('/', '\\'))}"`), ...[...folders].sort((a, b) => b.length - a.length).map((path) => `RMDir "$INSTDIR\\${nsis(path.replaceAll('/', '\\'))}"`)].join('\n')}\n`;
}

export async function createNativeUninstaller(staged, options) {
  if (staged.target !== 'win32-x64') throw new Error('NSIS uninstaller requires win32-x64');
  const out = resolve(options.outDir);
  const definitions = { PRODUCT_NAME: staged.name, APP_VERSION: staged.version, FILE_VERSION: `${staged.version.split(/[+-]/u)[0]}.0`, APP_ID: staged.appId, EXECUTABLE: `${staged.executable}.exe`, PAYLOAD: staged.payload, INSTALLER: join(out, 'write-native-uninstaller.exe'), UNINSTALLER_OUTPUT: join(staged.payload, 'Uninstall.exe'), DELETE_MANIFEST: join(out, 'uninstall-files.nsh'), ...(staged.scheme ? { PROTOCOL: staged.scheme } : {}) };
  await writeFile(definitions.DELETE_MANIFEST, nativeUninstallCommands(await inventory(staged.payload)), { flag: 'wx' });
  run(options.makensis ?? 'makensis', [...Object.entries(definitions).map(([key, value]) => `-D${key}=${value}`), join(desktop, 'build/installer-native.nsi')]);
  run(definitions.INSTALLER, ['/S']);
}

export async function createNativeInstallers(staged, options) {
  const out = resolve(options.outDir);
  const stem = `KimiCodeNative-${staged.version}-${staged.target}`;
  if (staged.target.startsWith('darwin-')) {
    const app = join(staged.output, `${staged.name}.app`);
    const signing = options.unsigned ? '-' : process.env.APPLE_SIGNING_IDENTITY;
    if (!signing) throw new Error('Native macOS distribution requires APPLE_SIGNING_IDENTITY or explicit --unsigned');
    const sign = (path) => run('codesign', ['--force', '--sign', signing, '--entitlements', join(desktop, 'build/entitlements.mac.plist'), ...(signing === '-' ? [] : ['--timestamp', '--options', 'runtime']), path]);
    for (const file of await inventory(app)) {
      const source = await open(file.absolute, 'r');
      const header = Buffer.alloc(4);
      try { await source.read(header); } finally { await source.close(); }
      if ([0xfeedfacf, 0xcffaedfe, 0xcafebabe, 0xcafebabf, 0xbebafeca, 0xbfbafeca].includes(header.readUInt32BE())) sign(file.absolute);
    }
    await refreshNativeHostManifest(staged);
    sign(app);
    if (!options.unsigned) {
      if (!process.env.APPLE_API_KEY || !process.env.APPLE_API_KEY_ID || !process.env.APPLE_API_ISSUER) throw new Error('Native macOS notarization requires APPLE_API_KEY, APPLE_API_KEY_ID and APPLE_API_ISSUER');
      const submission = join(out, 'notarization.zip');
      run('ditto', ['-c', '-k', '--norsrc', '--keepParent', app, submission]);
      run('xcrun', ['notarytool', 'submit', submission, '--key', process.env.APPLE_API_KEY, '--key-id', process.env.APPLE_API_KEY_ID, '--issuer', process.env.APPLE_API_ISSUER, '--wait', '--timeout', '20m']);
      run('xcrun', ['stapler', 'staple', app]);
    }
    run('codesign', ['--verify', '--deep', '--strict', app]);
    run('ditto', ['-c', '-k', '--norsrc', '--keepParent', app, join(out, `${stem}.zip`)]);
    const dmgRoot = join(out, 'dmg-root');
    await mkdir(dmgRoot);
    run('ditto', [app, join(dmgRoot, `${staged.name}.app`)]);
    await symlink('/Applications', join(dmgRoot, 'Applications'));
    run('hdiutil', ['create', '-volname', staged.name, '-srcfolder', dmgRoot, '-format', 'UDZO', join(out, `${stem}.dmg`)]);
  } else if (staged.target === 'win32-x64') {
    if (!options.unsigned) run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', '$ErrorActionPreference="Stop"; $files=@($env:KIMI_NATIVE_MAIN,$env:KIMI_NATIVE_UNINSTALLER,$env:KIMI_NATIVE_BACKEND); foreach($file in $files) { $signature=Get-AuthenticodeSignature -LiteralPath $file; if($signature.Status -ne "Valid") { throw "Native payload signature is invalid: $file" } }'], { env: { ...process.env, KIMI_NATIVE_MAIN: staged.binary, KIMI_NATIVE_UNINSTALLER: join(staged.payload, 'Uninstall.exe'), KIMI_NATIVE_BACKEND: join(staged.payload, 'backend/kimi-desktop-backend.exe') } });
    await refreshNativeHostManifest(staged);
    const manifest = join(out, 'uninstall-files.nsh');
    if (await readFile(manifest, 'utf8') !== nativeUninstallCommands(await inventory(staged.payload))) throw new Error('Native payload file set changed after uninstaller creation');
    const installer = join(out, `${stem}.exe`);
    const definitions = { PRODUCT_NAME: staged.name, APP_VERSION: staged.version, FILE_VERSION: `${staged.version.split(/[+-]/u)[0]}.0`, APP_ID: staged.appId, EXECUTABLE: `${staged.executable}.exe`, PAYLOAD: staged.payload, INSTALLER: installer, DELETE_MANIFEST: manifest, ...(staged.scheme ? { PROTOCOL: staged.scheme } : {}) };
    run(options.makensis ?? 'makensis', [...Object.entries(definitions).map(([key, value]) => `-D${key}=${value}`), join(desktop, 'build/installer-native.nsi')]);
  } else if (staged.target === 'linux-x64') {
    const debVersion = staged.version.replace('-', '~');
    const control = join(staged.output, 'DEBIAN');
    await mkdir(control);
    await writeFile(join(control, 'control'), `Package: ${staged.executable}-native\nVersion: ${debVersion}\nArchitecture: amd64\nMaintainer: Moonshot AI\nSection: devel\nPriority: optional\nDepends: libwebkit2gtk-4.1-0, libgtk-3-0, libxkbcommon0, libxkbcommon-x11-0, libvulkan1, libasound2t64 | libasound2, libfontconfig1, libfreetype6, libwayland-client0, libxcb-xfixes0, libxcb-shape0, libxcb-randr0, libxcb-xinerama0, libxcb-cursor0, libx11-xcb1, policykit-1\nDescription: ${staged.name} native desktop\n`);
    const refresh = '#!/bin/sh\nset -e\nif command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications; fi\nif command -v gtk-update-icon-cache >/dev/null 2>&1; then gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true; fi\n';
    for (const name of ['postinst', 'postrm']) { await writeFile(join(control, name), refresh); await chmod(join(control, name), 0o755); }
    await refreshNativeHostManifest(staged);
    run('dpkg-deb', ['--root-owner-group', '--build', staged.output, join(out, `${stem}.deb`)]);
    const rpm = join(out, 'rpm');
    for (const name of ['BUILD', 'RPMS', 'SOURCES', 'SPECS', 'SRPMS', 'BUILDROOT']) await mkdir(join(rpm, name), { recursive: true });
    const parsedVersion = semver.parse(staged.version);
    if (!parsedVersion) throw new Error('Native RPM version is invalid');
    const releaseVersion = `${parsedVersion.major}.${parsedVersion.minor}.${parsedVersion.patch}`;
    const prerelease = parsedVersion.prerelease.join('.');
    const metadata = parsedVersion.build.join('.');
    const release = `${prerelease ? `0.${prerelease.replaceAll(/[^a-zA-Z0-9.]/gu, '.')}` : '1'}${metadata ? `.${metadata.replaceAll(/[^a-zA-Z0-9.]/gu, '.')}` : ''}`;
    const spec = `Name: ${staged.executable}-native\nVersion: ${releaseVersion}\nRelease: ${release}\nSummary: ${staged.name} native desktop\nLicense: MIT\nBuildArch: x86_64\nRequires: webkit2gtk4.1, gtk3, vulkan-loader, libxkbcommon, libxkbcommon-x11, alsa-lib, fontconfig, freetype, wayland-libs, libxcb, xcb-util-cursor, libX11-xcb, polkit\n%description\n${staged.name} native desktop\n%install\nmkdir -p %{buildroot}\ncp -a "${staged.output}/usr" %{buildroot}/\n%files\n/usr/lib/${staged.executable}\n/usr/share/applications/${staged.executable}.desktop\n/usr/share/icons/hicolor/512x512/apps/${staged.executable}.png\n/usr/share/metainfo/${staged.appId}.metainfo.xml\n%post\nupdate-desktop-database -q /usr/share/applications >/dev/null 2>&1 || :\n%postun\nupdate-desktop-database -q /usr/share/applications >/dev/null 2>&1 || :\n`;
    const specPath = join(rpm, 'SPECS/native.spec');
    await writeFile(specPath, spec, { flag: 'wx' });
    run('rpmbuild', ['--define', `_topdir ${rpm}`, '-bb', specPath]);
    for (const name of await readdir(join(rpm, 'RPMS/x86_64'))) if (name.endsWith('.rpm')) await copyFile(join(rpm, 'RPMS/x86_64', name), join(out, `${stem}.rpm`));
  } else { throw new Error('Unsupported native installer platform'); }
  if (staged.target !== 'win32-x64') await writeNativeHostUpdateMetadata(staged, out);
}

export async function writeNativeHostUpdateMetadata(staged, outDir) {
  const identity = nativeHostIdentity(staged.version);
  if (!nativeHostRustTargets[staged.target]) throw new Error('Unsupported native host target');
  const out = resolve(outDir);
  const stem = `KimiCodeNative-${identity.version}-${staged.target}`;
  const extensions = staged.target.startsWith('darwin-') ? ['dmg', 'zip'] : staged.target === 'win32-x64' ? ['exe'] : ['deb', 'rpm'];
  const files = [];
  const checksums = [];
  for (const extension of extensions) {
    const name = `${stem}.${extension}`;
    const path = join(out, name);
    const hash = createHash('sha512');
    let size = 0;
    for await (const chunk of createReadStream(path)) { hash.update(chunk); size += chunk.length; }
    files.push({ url: name, sha512: hash.digest('base64'), size });
    checksums.push(`${await hashNativePreviewFile(path)}  ${name}`);
  }
  await writeFile(join(out, `${stem}.sha256`), `${checksums.join('\n')}\n`);
  const publication = files.map((file) => ({ source: file.url, destination: `desktop/native/${staged.target}/${file.url}` }));
  publication.push({ source: `${stem}.sha256`, destination: `desktop/native/${staged.target}/${stem}.sha256` });
  if (identity.channel !== 'preview') {
    const channel = identity.channel === 'stable' ? 'latest' : identity.channel;
    const name = `native-${channel}-${staged.target}.yml`;
    const now = new Date().toISOString();
    const downloadable = files.filter((file) => !file.url.endsWith('.zip'));
    const feed = `runtime: gpui\nversion: ${identity.version}\nreleaseDate: '${now}'\npublishedAt: '${now}'\nfiles:\n${downloadable.map((file) => `  - url: ${file.url}\n    sha512: ${file.sha512}\n    size: ${file.size}\n`).join('')}`;
    await writeFile(join(out, name), feed);
    publication.push({ source: name, destination: `desktop/native/${staged.target}/${channel}.yml` });
  }
  await writeFile(join(out, `native-publication-${staged.target}.json`), `${JSON.stringify({ schemaVersion: 1, runtime: 'gpui', version: identity.version, target: staged.target, files: publication }, null, 2)}\n`);
  return files;
}

async function main() {
  const args = process.argv.slice(2);
  const option = (name, fallback) => { const index = args.indexOf(`--${name}`); if (index < 0) return fallback; const value = args[index + 1]; if (!value || value.startsWith('--')) throw new Error(`Missing --${name} value`); return value; };
  const outDir = option('out-dir', join(desktop, 'dist-native'));
  if (args.includes('--finalize-only')) {
    const staged = JSON.parse(await readFile(join(outDir, 'native-stage.json'), 'utf8'));
    await writeNativeHostUpdateMetadata(staged, outDir);
  } else if (args.includes('--uninstaller-only')) {
    const staged = JSON.parse(await readFile(join(outDir, 'native-stage.json'), 'utf8'));
    await createNativeUninstaller(staged, { outDir, makensis: option('makensis') });
  } else if (args.includes('--installers-only')) {
    const staged = JSON.parse(await readFile(join(outDir, 'native-stage.json'), 'utf8'));
    await createNativeInstallers(staged, { outDir, unsigned: args.includes('--unsigned'), makensis: option('makensis') });
  } else {
    const version = option('version', JSON.parse(await readFile(join(desktop, 'package.json'), 'utf8')).version);
    await packageNativeHost({ version, target: option('target', `${process.platform}-${process.arch}`), rustTarget: option('rust-target'), frontend: option('frontend'), outDir,
      buildNumber: Number(option('build-number', '1')), skipBuild: args.includes('--skip-build'), stageOnly: args.includes('--stage-only'), unsigned: args.includes('--unsigned'), webview2Setup: option('webview2-setup') });
  }
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main().catch((error) => { console.error(error.message); process.exitCode = 1; });
