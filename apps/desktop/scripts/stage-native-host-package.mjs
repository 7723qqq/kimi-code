import { chmod, copyFile, lstat, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import semver from 'semver';
import { hashNativePreviewFile, inventory, nativePreviewTargets, verifyNativePreviewMachine, verifyNativeWebAssets } from './stage-native-pr-preview-package.mjs';

const root = resolve(import.meta.dirname, '../../..');
const xml = (value) => String(value).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;').replaceAll("'", '&apos;');

export function nativeHostIdentity(version) {
  if (!semver.valid(version)) throw new Error('Native host version must be a valid semantic version');
  const channel = version.includes('-canary.') ? 'canary' : version.includes('-preview.') ? 'preview' : 'stable';
  if (semver.prerelease(version) && channel === 'stable') throw new Error('Native host prerelease version must identify canary or preview');
  const suffix = channel === 'stable' ? '' : `-${channel}`;
  return {
    version, channel, appId: `com.kimi.code.desktop${channel === 'stable' ? '' : `.${channel}`}`,
    name: `Kimi Code${channel === 'stable' ? '' : channel === 'canary' ? ' Canary' : ' Preview'}`,
    executable: `kimi-code${suffix}`, scheme: channel === 'preview' ? null : `kimi-code${suffix}`,
    icon: channel === 'stable' ? 'icon' : `icon-${channel}`,
  };
}

export function nativeMacInfoPlist(version, buildNumber = 1) {
  const identity = nativeHostIdentity(version);
  if (!Number.isSafeInteger(buildNumber) || buildNumber < 1 || buildNumber > 99989999) throw new Error('Invalid native macOS bundle build number');
  const shortVersion = semver.parse(version).version.split('-')[0].split('+')[0];
  const descriptions = {
    NSDesktopFolderUsageDescription: 'Kimi Code only accesses files in your Desktop folder when you open a project located there.',
    NSDocumentsFolderUsageDescription: 'Kimi Code only accesses files in your Documents folder when you open a project located there.',
    NSDownloadsFolderUsageDescription: 'Kimi Code only accesses your Downloads folder when you open a project or save a download there.',
    NSCameraUsageDescription: 'Kimi Code only accesses your camera when you allow a website in the built-in browser to use it.',
    NSMicrophoneUsageDescription: 'Kimi Code only accesses your microphone when you allow a website in the built-in browser to use it.',
    NSLocationUsageDescription: 'Kimi Code only accesses your location when you allow a website in the built-in browser to use it.',
    NSLocalNetworkUsageDescription: 'Kimi Code only accesses your local network when agents, terminals or the built-in browser connect to devices or pages on your local network.',
  };
  const values = {
    CFBundleDevelopmentRegion: 'en', CFBundleDisplayName: identity.name, CFBundleName: identity.name,
    CFBundleExecutable: identity.executable, CFBundleIdentifier: identity.appId, CFBundlePackageType: 'APPL',
    CFBundleShortVersionString: shortVersion, CFBundleVersion: `${Math.floor(buildNumber / 10000) + 1}.${Math.floor(buildNumber / 100) % 100}.${buildNumber % 100}`, 
    CFBundleInfoDictionaryVersion: '6.0', CFBundleIconFile: 'icon.icns', LSMinimumSystemVersion: '13.0',
    LSApplicationCategoryType: 'public.app-category.developer-tools', ...descriptions,
  };
  return `<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0"><dict>\n${Object.entries(values).map(([key, value]) => `<key>${xml(key)}</key><string>${xml(value)}</string>`).join('\n')}\n<key>NSHighResolutionCapable</key><true/>\n<key>CFBundleLocalizations</key><array><string>en</string><string>zh_CN</string></array>\n${identity.scheme ? `<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>${xml(identity.appId)}</string><key>CFBundleTypeRole</key><string>Viewer</string><key>CFBundleURLSchemes</key><array><string>${identity.scheme}</string></array></dict></array>` : ''}\n</dict></plist>\n`;
}

export function nativeLinuxDesktopEntry(version) {
  const identity = nativeHostIdentity(version);
  return `[Desktop Entry]\nVersion=1.0\nType=Application\nName=${identity.name}\nComment=Kimi Code native desktop\nExec=/usr/lib/${identity.executable}/${identity.executable} %U\nIcon=${identity.executable}\nTerminal=false\nCategories=Development;\nStartupNotify=true\nStartupWMClass=${identity.appId}\n${identity.scheme ? `MimeType=x-scheme-handler/${identity.scheme};\n` : ''}`;
}

function separate(source, output) {
  for (const [left, right] of [[source, output], [output, source]]) {
    const path = relative(left, right);
    if (!path || (!isAbsolute(path) && path !== '..' && !path.startsWith(`..${sep}`))) throw new Error('Native host output must be separate from every source');
  }
}

export async function refreshNativeHostManifest(staged) {
  const identity = nativeHostIdentity(staged.version);
  if (!nativePreviewTargets.includes(staged.target)) throw new Error('Unsupported native host platform');
  const output = resolve(staged.output);
  const payload = staged.target.startsWith('darwin-') ? join(output, `${identity.name}.app/Contents/Resources`) : staged.target === 'linux-x64' ? join(output, `usr/lib/${identity.executable}`) : output;
  const binary = staged.target.startsWith('darwin-') ? join(output, `${identity.name}.app/Contents/MacOS`, identity.executable) : join(payload, `${identity.executable}${staged.target.startsWith('win32-') ? '.exe' : ''}`);
  if (resolve(staged.payload) !== payload || resolve(staged.binary) !== binary) throw new Error('Native host staging paths differ from the platform layout');
  await verifyNativePreviewMachine(binary, staged.target);
  const path = join(payload, 'native-host.json');
  const files = (await inventory(output)).filter((file) => file.absolute !== path && !file.path.startsWith('DEBIAN/') && !(staged.target.startsWith('darwin-') && file.absolute === binary) && !file.path.split('/').includes('_CodeSignature') && !file.path.endsWith('/CodeResources'));
  await writeFile(path, `${JSON.stringify({ schemaVersion: 1, runtime: 'gpui', ...identity, target: staged.target, executable: binary.slice(output.length + 1).split(sep).join('/'), signatureManagedFiles: staged.target.startsWith('darwin-') ? [binary.slice(output.length + 1).split(sep).join('/')] : [], files: await Promise.all(files.map(async (file) => ({ path: file.path, sha256: await hashNativePreviewFile(file.absolute), size: file.size }))) }, null, 2)}\n`);
}

export async function stageNativeHostPackage(options) {
  if (!nativePreviewTargets.includes(options.target)) throw new Error('Unsupported native host platform');
  const identity = nativeHostIdentity(options.version);
  const output = resolve(options.outDir);
  const frontend = resolve(options.frontend);
  const backend = resolve(options.backendDir);
  const web = resolve(options.webAssetsDir);
  const helpers = options.nativeHelpersDir ? resolve(options.nativeHelpersDir) : null;
  const windowsBash = options.windowsBashDir ? resolve(options.windowsBashDir) : null;
  const setup = options.webview2Setup ? resolve(options.webview2Setup) : null;
  for (const source of [frontend, backend, web, ...(helpers ? [helpers] : []), ...(windowsBash ? [windowsBash] : []), ...(setup ? [setup] : [])]) separate(source, output);
  const metadata = await lstat(frontend);
  if (!metadata.isFile() || metadata.isSymbolicLink()) throw new Error('Native host frontend must be an ordinary file');
  await verifyNativePreviewMachine(frontend, options.target);
  const backendFiles = await inventory(backend);
  const webFiles = await inventory(web);
  const helpersFiles = helpers ? await inventory(helpers) : [];
  const windowsBashFiles = windowsBash ? await inventory(windowsBash) : [];
  const windows = options.target.startsWith('win32-');
  const mac = options.target.startsWith('darwin-');
  const executable = `${identity.executable}${windows ? '.exe' : ''}`;
  const backendName = `kimi-desktop-backend${windows ? '.exe' : ''}`;
  await verifyNativePreviewMachine(join(backend, backendName), options.target);
  await verifyNativeWebAssets(web, webFiles);
  if (mac) {
    if (!helpersFiles.some((file) => file.path === 'clamshell-tool/clamshell-tool')) throw new Error('Native macOS host requires clamshell-tool');
    await verifyNativePreviewMachine(join(helpers, 'clamshell-tool/clamshell-tool'), options.target);
  }
  if (windows && (!windowsBashFiles.some((file) => file.path.endsWith('bash.exe')) || !setup)) throw new Error('Native Windows host requires bundled Bash and the WebView2 bootstrapper');
  if (setup) {
    const metadata = await lstat(setup);
    if (!metadata.isFile() || metadata.isSymbolicLink()) throw new Error('WebView2 bootstrapper must be an ordinary file');
    const header = await readFile(setup);
    const offset = header.length >= 64 ? header.readUInt32LE(60) : header.length;
    if (header.toString('ascii', 0, 2) !== 'MZ' || offset + 6 > header.length || header.toString('ascii', offset, offset + 4) !== 'PE\0\0' || ![0x14c, 0x8664].includes(header.readUInt16LE(offset + 4))) throw new Error('Invalid Windows WebView2 bootstrapper executable');
  }
  await mkdir(dirname(output), { recursive: true });
  await mkdir(output);
  try {
    const payload = mac ? join(output, `${identity.name}.app/Contents/Resources`) : options.target === 'linux-x64' ? join(output, `usr/lib/${identity.executable}`) : output;
    const binary = mac ? join(output, `${identity.name}.app/Contents/MacOS`, executable) : join(payload, executable);
    const copy = async (source, destination, mode) => { await mkdir(dirname(destination), { recursive: true }); await copyFile(source, destination); await chmod(destination, mode); };
    await copy(frontend, binary, 0o755);
    for (const [files, prefix] of [[backendFiles, 'backend'], [webFiles, 'desktop-dist'], [helpersFiles, 'native'], [windowsBashFiles, 'windows-bash']]) {
      for (const file of files) await copy(file.absolute, join(payload, prefix, file.path), prefix === 'backend' && file.path === backendName || prefix === 'native' || (file.mode & 0o111) !== 0 ? 0o755 : 0o644);
    }
    const build = join(root, 'apps/desktop/build');
    for (const name of ['tray.ico', 'tray.png', 'trayTemplate.png', 'trayTemplate@2x.png']) {
      const source = join(build, name);
      if (await lstat(source).then((stat) => stat.isFile(), () => false)) await copy(source, join(payload, 'build', name), 0o644);
    }
    if (windows) {
      await copy(setup, join(payload, 'native/MicrosoftEdgeWebview2Setup.exe'), 0o755);
      await copy(join(build, `${identity.icon}.ico`), join(payload, 'build/icon.ico'), 0o644);
    }
    if (mac) {
      const contents = join(output, `${identity.name}.app/Contents`);
      await writeFile(join(contents, 'Info.plist'), nativeMacInfoPlist(identity.version, options.buildNumber ?? 1), { flag: 'wx' });
      await copy(join(build, `${identity.icon}.icns`), join(payload, 'icon.icns'), 0o644);
      for (const file of await inventory(join(build, 'lproj'))) await copy(file.absolute, join(payload, file.path), 0o644);
    }
    if (options.target === 'linux-x64') {
      const desktop = join(output, `usr/share/applications/${identity.executable}.desktop`);
      await mkdir(dirname(desktop), { recursive: true });
      await writeFile(desktop, nativeLinuxDesktopEntry(identity.version), { flag: 'wx' });
      await copy(join(build, `${identity.icon}.png`), join(output, `usr/share/icons/hicolor/512x512/apps/${identity.executable}.png`), 0o644);
      const metainfo = (await readFile(join(build, 'linux/com.kimi.code.desktop.metainfo.xml'), 'utf8'))
        .replaceAll('com.kimi.code.desktop', identity.appId).replaceAll('Kimi Code', identity.name).replaceAll('kimi-code', identity.executable)
        .replaceAll('@APP_VERSION@', xml(identity.version)).replaceAll('@RELEASE_DATE@', new Date().toISOString().slice(0, 10));
      await mkdir(join(output, 'usr/share/metainfo'), { recursive: true });
      await writeFile(join(output, `usr/share/metainfo/${identity.appId}.metainfo.xml`), metainfo, { flag: 'wx' });
    }
    const staged = { output, payload, binary, ...identity, target: options.target };
    await refreshNativeHostManifest(staged);
    return staged;
  } catch (error) { await rm(output, { recursive: true, force: true }); throw error; }
}
