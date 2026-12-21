import { mkdirSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const outDir = join(root, 'build', 'backend');
const bundlePath = join(outDir, 'entry.js');
const executablePath = join(outDir, process.platform === 'win32' ? 'kimi-desktop-backend.exe' : 'kimi-desktop-backend');

const rawText = {
  name: 'raw-text',
  setup(build) {
    build.onResolve({ filter: /\?raw$/ }, (args) => {
      const clean = args.path.split('?')[0];
      const absolute = resolve(args.resolveDir, clean);
      return { path: `${absolute}?raw`, namespace: 'raw-text' };
    });
    build.onLoad({ filter: /.*/, namespace: 'raw-text' }, async (args) => {
      const text = await Bun.file(args.path.split('?')[0]).text();
      return { contents: `export default ${JSON.stringify(text)};`, loader: 'js' };
    });
  },
};

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

const result = await Bun.build({
  entrypoints: [join(root, 'src', 'backend', 'entry.ts')],
  outdir: outDir,
  target: 'bun',
  format: 'esm',
  splitting: false,
  sourcemap: 'none',
  external: ['canvas', 'electron', 'node-pty', 'fsevents', 'sharp', '@napi-rs/canvas'],
  plugins: [rawText],
});
if (!result.success) {
  for (const log of result.logs) console.error(log);
  process.exit(1);
}

// Bun 1.5 AOT cuts backend startup latency roughly in half. Dynamic plugin
// entrypoints and external native modules still load from disk, so keep
// code-from-disk enabled. AOT also flips dotenv/bunfig autoload defaults, so
// spell them out to preserve the existing standalone-executable behavior.
const compileArgs = [process.execPath, 'build', '--compile'];
if (process.env.KIMI_CODE_BUN_DISABLE_AOT === '1') {
  compileArgs.push(bundlePath);
} else {
  compileArgs.push(
    '--aot',
    '--aot-allow-code-from-disk',
    '--compile-autoload-dotenv',
    '--compile-autoload-bunfig',
    bundlePath,
  );
}
compileArgs.push('--outfile', executablePath);
const compiled = Bun.spawnSync(compileArgs, {
  cwd: root,
  stdout: 'inherit',
  stderr: 'inherit',
});
if (compiled.exitCode !== 0) process.exit(compiled.exitCode ?? 1);
console.log(`[backend] ${executablePath}`);
