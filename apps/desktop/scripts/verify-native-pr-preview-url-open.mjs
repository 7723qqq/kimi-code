import { randomBytes } from 'node:crypto';
import { spawn } from 'node:child_process';
import { chmod, copyFile, cp, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { hashNativePreviewFile, verifyNativePrPreviewPackage } from './stage-native-pr-preview-package.mjs';

async function within(promise, milliseconds, message) {
  let timer;
  try { return await Promise.race([promise, new Promise((resolve, reject) => { timer = setTimeout(() => reject(new Error(message)), milliseconds); })]); }
  finally { clearTimeout(timer); }
}

function execute(command, args) {
  const child = spawn(command, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  let output = '';
  child.stdout.on('data', (chunk) => { output = (output + chunk.toString()).slice(-8192); });
  child.stderr.on('data', (chunk) => { output = (output + chunk.toString()).slice(-8192); });
  const exited = new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('exit', (code, signal) => code === 0 ? resolve(output) : reject(new Error(`${command} failed (${code}, ${signal}): ${output}`)));
  });
  return { child, exited };
}

export async function verifyNativePrPreviewUrlOpen(directory) {
  if (process.platform !== 'darwin') throw new Error('Native LaunchServices verification requires macOS');
  const source = resolve(directory);
  const raw = JSON.parse(await readFile(join(source, 'gpui-manifest.json'), 'utf8'));
  const hash = await hashNativePreviewFile(join(source, 'gpui-manifest.json'));
  const manifest = await verifyNativePrPreviewPackage(source, { target: raw.target, pr: raw.pr, commitSha: raw.commitSha, manifestSha256: hash });
  const parent = resolve(import.meta.dirname, '../../../.tmp');
  await mkdir(parent, { recursive: true });
  const root = await mkdtemp(join(parent, 'native-url-open-'));
  const app = join(root, 'KimiNativeUrlProbe.app');
  const macos = join(app, 'Contents/MacOS');
  const identifier = `ai.kimi.native-url-probe.${randomBytes(12).toString('hex')}`;
  const cache = join(root, 'user-data/pr-preview/gpui-bundles', manifest.commitSha);
  await mkdir(macos, { recursive: true });
  await cp(source, cache, { recursive: true, errorOnExist: true, force: false });
  await copyFile(join(source, manifest.frontend), join(macos, 'kimi-desktop'));
  await chmod(join(macos, 'kimi-desktop'), 0o755);
  await writeFile(join(app, 'Contents/Info.plist'), `<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>${identifier}</string><key>CFBundleExecutable</key><string>kimi-desktop</string><key>CFBundleName</key><string>KimiNativeUrlProbe</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>${identifier}</string><key>CFBundleURLSchemes</key><array><string>kimi-code-canary</string></array></dict></array></dict></plist>`);
  const active = { pr: manifest.pr, commitSha: manifest.commitSha, shortSha: manifest.commitSha.slice(0, 7), branch: manifest.branch, title: manifest.title, author: null, builtAt: manifest.builtAt, activatedAt: new Date().toISOString(), nativeIncluded: true, nativeFallback: false };
  await writeFile(join(root, 'probe-plan.json'), JSON.stringify({ selection: { schemaVersion: 1, active, native: { target: manifest.target, manifestSha256: hash }, bootFailures: 0, lastRollback: null } }));
  const launched = execute('/usr/bin/open', ['-n', '-W', '-a', app, '--args', '--native-url-open-probe', root]);
  let exitFailure;
  let didExit = false;
  launched.exited.then(() => { didExit = true; }, (error) => { didExit = true; exitFailure = error; });
  let stopped = false;
  try {
    const results = [];
    for (const [phase, pr, preview] of [['host', 42, false], ['preview', 43, true], ['returned', 44, false]]) {
      const deadline = Date.now() + 60_000;
      for (;;) {
        if (exitFailure) throw exitFailure;
        if (didExit) throw new Error(`Native URL-open probe exited before phase ${phase} completed`);
        try { await readFile(join(root, `ready-${phase}`)); break; }
        catch (error) { if (error.code !== 'ENOENT') throw error; }
        if (Date.now() >= deadline) throw new Error(`Native URL-open probe did not become ready in phase ${phase}`);
        await delay(25);
      }
      await within(execute('/usr/bin/open', ['-a', app, `kimi-code-canary://pr-preview/${pr}`]).exited, 15_000, 'LaunchServices did not complete its URL-open command');
      const received = join(root, `received-${phase}.json`);
      let record;
      for (;;) {
        if (exitFailure) throw exitFailure;
        try { record = JSON.parse(await readFile(received, 'utf8')); break; }
        catch (error) { if (error.code !== 'ENOENT' && !(error instanceof SyntaxError)) throw error; }
        if (didExit) throw new Error(`Native URL-open probe exited before phase ${phase} completed`);
        if (Date.now() >= deadline) throw new Error(`Native URL-open event was not routed in phase ${phase}`);
        await delay(25);
      }
      if (record.pr !== pr || record.preview !== preview || record.hostVersion !== '9.0.0-canary.1' || record.hostPackaged !== true) throw new Error(`Native URL-open event identity mismatch during ${phase}`);
      results.push(record);
    }
    await within(launched.exited, 30_000, 'Native URL-open probe did not stop after returning to its original host');
    stopped = true;
    if (results[0].executable !== results[2].executable || results[0].executable === results[1].executable) throw new Error('Native URL-open probe did not execute its original/preview/original handoff');
    return { target: manifest.target, phases: results.map(({ phase, pr, preview }) => ({ phase, pr, preview })) };
  } finally {
    if (!stopped) {
      try { await within(launched.exited, 100_000, `Owned URL-open probe cleanup did not finish; fixture retained at ${root}`); stopped = true; }
      catch (error) { if (didExit) stopped = true; else console.error(error.message); }
    }
    if (stopped) {
      const register = '/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister';
      await within(execute(register, ['-u', app]).exited, 15_000, 'Owned URL-open app could not unregister from LaunchServices');
      await rm(root, { recursive: true, force: true });
    }
  }
}

if (process.argv[1] && resolve(process.argv[1]) === resolve(import.meta.filename)) {
  verifyNativePrPreviewUrlOpen(process.argv[2]).then((result) => console.log(JSON.stringify(result))).catch((error) => { console.error(error); process.exitCode = 1; });
}
