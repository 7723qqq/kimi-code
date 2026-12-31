import { lstat, readFile, readdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { hashNativePreviewFile, nativePreviewPackageUrl, nativePreviewTargets, verifyNativePrPreviewPackage } from './stage-native-pr-preview-package.mjs';

export async function nativePreviewIntegrityStatuses(directory, commitSha, headRepo) {
  if (headRepo !== 'MoonshotAI/kimi-code' || !/^[a-f0-9]{40}$/.test(commitSha)) throw new Error('Native preview statuses require an exact first-party commit');
  const statuses = [];
  const entries = await readdir(directory, { withFileTypes: true });
  for (const target of nativePreviewTargets) {
    const name = `desktop-pr-preview-gpui-${target}`;
    if (!entries.some((entry) => entry.name === name && entry.isDirectory())) throw new Error(`Missing native preview package: ${target}`);
    const root = join(directory, name);
    const metadata = await lstat(join(root, 'gpui-manifest.json'));
    if (!metadata.isFile() || metadata.isSymbolicLink() || metadata.size > 8 * 1024 ** 2) throw new Error('Native preview manifest is missing or too large');
    const manifestSha256 = await hashNativePreviewFile(join(root, 'gpui-manifest.json'));
    const manifest = JSON.parse(await readFile(join(root, 'gpui-manifest.json'), 'utf8'));
    await verifyNativePrPreviewPackage(root, { target, commitSha, pr: manifest.pr, manifestSha256 });
    statuses.push({
      state: 'success', context: `gpui-preview/${target}`, description: `sha256:${manifestSha256}`,
      target_url: nativePreviewPackageUrl(target, commitSha),
    });
  }
  return statuses;
}

async function main() {
  const commitSha = process.env.KIMI_PR_HEAD_SHA;
  const statuses = await nativePreviewIntegrityStatuses(resolve(process.argv[2]), commitSha, process.env.KIMI_PR_HEAD_REPO);
  const token = process.env.GITHUB_TOKEN;
  if (!token) throw new Error('GitHub workflow token is required to publish native integrity statuses');
  for (const status of statuses) {
    const response = await fetch(`https://api.github.com/repos/MoonshotAI/kimi-code/statuses/${commitSha}`, {
      method: 'POST', headers: { authorization: `Bearer ${token}`, accept: 'application/vnd.github+json', 'content-type': 'application/json', 'user-agent': 'kimi-code-native-preview-ci' },
      body: JSON.stringify(status), signal: AbortSignal.timeout(30_000),
    });
    if (!response.ok) throw new Error(`Native integrity status publication failed: HTTP ${response.status}`);
    console.log(`Published ${status.context}`);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => { console.error(error.message); process.exitCode = 1; });
}
