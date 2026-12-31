import { randomBytes } from 'node:crypto';
import { spawn } from 'node:child_process';
import { chmod, mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { hashNativePreviewFile, verifyNativePrPreviewPackage, verifyNativeWebAssets } from './stage-native-pr-preview-package.mjs';

function within(promise, milliseconds, message) {
  let timer;
  return Promise.race([promise, new Promise((resolve, reject) => {
    timer = setTimeout(() => reject(new Error(message)), milliseconds);
  })]).finally(() => clearTimeout(timer));
}

export async function verifyNativePrPreviewRuntime(directory) {
  const root = resolve(directory);
  const raw = JSON.parse(await readFile(join(root, 'gpui-manifest.json'), 'utf8'));
  const manifest = await verifyNativePrPreviewPackage(root, {
    target: raw.target, pr: raw.pr, commitSha: raw.commitSha,
    manifestSha256: await hashNativePreviewFile(join(root, 'gpui-manifest.json')),
  });
  const target = `${process.platform}-${process.arch}`;
  if (manifest.target !== target) throw new Error(`Runtime smoke requires ${target}, received ${manifest.target}`);
  const webRoot = join(root, manifest.webAssets);
  const entries = await verifyNativeWebAssets(webRoot, manifest.files.filter((file) => file.path.startsWith('web/')).map((file) => ({ path: file.path.slice(4) })));
  const temporaryRoot = resolve(import.meta.dirname, '../../../.tmp');
  await mkdir(temporaryRoot, { recursive: true });
  const home = await mkdtemp(join(temporaryRoot, 'native-preview-runtime-'));
  const executable = join(root, manifest.backend);
  if (process.platform !== 'win32') await chmod(executable, 0o755);
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('KIMI_') && !name.startsWith('KIMICODE_')));
  Object.assign(env, {
    HOME: home, USERPROFILE: home, APPDATA: home, LOCALAPPDATA: home, XDG_CONFIG_HOME: home,
    KIMI_CODE_HOME: home, KIMI_DESKTOP_TOKEN: randomBytes(32).toString('hex'),
    KIMI_DESKTOP_WEB_ASSETS: webRoot, KIMI_CODE_TELEMETRY: '0',
  });
  const child = spawn(executable, [], { cwd: home, env, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
  const exited = new Promise((resolve, reject) => { child.once('exit', (code, signal) => resolve({ code, signal })); child.once('error', reject); });
  let diagnostics = '';
  child.stderr.on('data', (chunk) => { diagnostics = (diagnostics + chunk.toString()).slice(-8192); });
  child.stdin.on('error', (error) => { diagnostics = (diagnostics + error.message).slice(-8192); });
  const lines = createInterface({ input: child.stdout });
  try {
    const ready = await within(new Promise((resolve, reject) => {
      lines.on('line', (line) => {
        try { const message = JSON.parse(line); if (message.type === 'ready') resolve(message); } catch { diagnostics = (diagnostics + line).slice(-8192); }
      });
      exited.then((status) => reject(new Error(`Staged backend exited before ready: ${JSON.stringify(status)} ${diagnostics}`)), reject);
    }), 90_000, 'Staged backend did not report ready within 90 seconds');
    const origin = new URL(ready.origin);
    if (origin.protocol !== 'http:' || !['127.0.0.1', 'localhost', '[::1]'].includes(origin.hostname) || origin.port !== String(ready.port)) throw new Error('Staged backend reported an invalid loopback origin');
    for (const path of ['index.html', ...entries]) {
      const response = await fetch(new URL(path === 'index.html' ? '/' : path, origin), { signal: AbortSignal.timeout(15_000), headers: { authorization: `Bearer ${env.KIMI_DESKTOP_TOKEN}` } });
      if (!response.ok) throw new Error(`Staged backend failed to serve ${path}: ${response.status}`);
      const body = Buffer.from(await response.arrayBuffer());
      if (!body.equals(await readFile(join(webRoot, path)))) throw new Error(`Staged backend served different bytes for ${path}`);
    }
    child.stdin.end(`${JSON.stringify({ type: 'engine.stop' })}\n`);
    const status = await within(exited, 30_000, 'Staged backend did not stop after engine.stop');
    if (status.code !== 0) throw new Error(`Staged backend shutdown failed: ${JSON.stringify(status)} ${diagnostics}`);
    return { target, entries: ['index.html', ...entries], backend: manifest.backend };
  } finally {
    lines.close();
    if (child.pid !== undefined && child.exitCode === null && child.signalCode === null) {
      if (!child.stdin.destroyed && !child.stdin.writableEnded) child.stdin.end(`${JSON.stringify({ type: 'engine.stop' })}\n`);
      try { await within(exited, 5000, 'Owned smoke backend cleanup timeout'); }
      catch { child.kill('SIGKILL'); await within(exited, 5000, 'Owned smoke backend did not exit after cleanup'); }
    }
    await rm(home, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === resolve(import.meta.filename)) {
  verifyNativePrPreviewRuntime(process.argv[2]).then((result) => console.log(JSON.stringify(result))).catch((error) => { console.error(error); process.exitCode = 1; });
}
