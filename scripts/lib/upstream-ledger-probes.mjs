import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';

/**
 * Paths the file-completeness check does not require the fork to carry.
 *
 * Upstream's `.changeset/` files are consumed by upstream's own release and
 * never become part of this fork's tree, so a PR that adds one is complete
 * without it. The drift check reasons the same way: a changeset deleted on one
 * line and added on the other is not drift.
 */
export const COMPLETENESS_EXEMPT_PREFIXES = ['.changeset/'];

// Exact upstream paths this fork never carries: pnpm-lock.yaml is replaced by
// bun.lock under the Bun-only toolchain rule and already allow-listed as drift.
export const COMPLETENESS_EXEMPT_PATHS = new Set(['pnpm-lock.yaml']);

const DRIFT_ALLOWLIST = join('tools', 'review', 'upstream-drift-allow.txt');
const MAPPED_EVIDENCE = 'mapped:';
const UPSTREAM_URL = 'https://github.com/MoonshotAI/kimi-code.git';
const COMMIT_SHA = /^[0-9a-f]{40}$/;
const GITHUB_APPROVAL =
  /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/(?:issues|pull)\/\d+#((?:issuecomment-|pullrequestreview-|discussion_r)\d+)$/;

// The 2026-12-15/16 2.10.0 blocking pass recorded a spec approval as free text
// before blocked/partial decisions required a GitHub approval link. These exact
// rows stay readable as historical evidence for --verify, --release-verify and
// --check-closures; the list is frozen and no new row may join it, and every
// write or changed key field still requires a real approval link.
const LEGACY_BLOCKED_APPROVAL = 'user (spec nova-cable-black-widow approval 2026-12-16)';
const LEGACY_BLOCKED_SHAS = new Set(
  `
  01c673b5c70435bea95172f746795b0d47fdb299 029555ac695f432bde7db3b810b376b22d048ef0 06b2ad6f014d63f67604e8f6541ffc7948d88bc0 08327d6e09d33020d6200ec64a2c4179334b5868
  0a9c794c0dadf383b9f19955280be8d6c7e26421 0b44c231c5ddbfcac529732d97ed7c7fac258e52 10cbda8cc3f4e39e860caba6f321c26023a4e196 15df3e301d170798b5a69491aa08361249a31d1d
  1761319628ef63e3541218b04826007480456e54 185245529fc138603ee466a2a554f63039ea48e7 186b20b4a0ee5be9b905b6798d6f3fcc7bdc8417 19fed66d25e4f26798721a54ebe3fa13f987a7b2
  1aa1b8808705e84cf7eaca6cf804a9f71c2eaee8 1c9310de1fde2217a57ce6d931014521f73a6762 1e1ceb608ce2ff2e10f4ff09b3894e4c73e56c01 1f5ed305582cac356ccc514235c730f64c292aaf
  225868a3fa53498598f891e3a6acd7148e6c34de 23c7d20173826a4d21b6acbfdc9009143d859ade 242e7b704ed4172800d1595dedecbcfb28178d14 26c22409910da4366029937ae24255d3ddbcd48c
  2818205583d9b9cdef9e0e88e30e03019cedb755 28503b0bee5ce729e85dfd983ca7615140eef5d9 2a6d1cf570d15174d6d5add04eaa8d9d6d45348b 2b0acc0bcc26e00dae09bd50a4208df5eae05ae4
  2e15a7dc61600c83e48bf14e0fe7886317d91495 304a65a293d1f1c6ec273760f6c03d1ece9ced4f 348fa9794acec967cd1fcc3a7239dce371326f58 3509858e33f0d3c870fd959965d796b3216a7669
  37e1da286b01c82b620b0ea740fb2b7280e10d81 38c4777b90c41890ce7595dd698152defa26058d 3cc88fad51f53796fa8db5db59cd283bc0de57db 482a458e345d28ec10afff46a0b8e17ede4be088
  48ee2f2668d490af83f722e97a28384418932bd1 495289937107de20f36f644118f6e9c5d6649e38 4d21e4d4d148c673864c23176a5b5cf544336fc9 4f5c01048540908acee3bdd9e8fa982b66067a0f
  4fb157616e7eac61f067a3943f38a8d6190fed8d 523bc8f74725dc68181df4ddef2fd6f91c0c4543 5772a97bfdd044608d86dbe5cc3f52934a406b6e 583a20875ed8b6119e22fd8f5fbd586b564cf4b0
  59e0a41ab819b1e8d8e6bc697d2bd0ea4f83d9cd 5c3363a8c7eb15fa20551db8410372728ff84a8d 5c6e0e6f5ae3c1d08d0e1c9857ce8256477263ac 5d3480f3200c92220d84a6816b84910079f7d4e2
  5d8332490b4e756ee116a76bd1b4bb05e13b92cb 5e82490dfe70a3ef717d462e1e10867315e31894 64ccf85fd0bf4dbc8e3793b63f10ffe6e8c6f7fa 674a829cf0cf934daeac7bfd5918d064248462e3
  695365e704e1f71d6c2551eeb79aa85fa791ff49 6a0e400b5fa0c30d49f4206a3fe3b99a913a283f 6c573ed6a6f6c96093b57d12dd1af8638aac34a4 6c6021b89e556277b9456ab92f8c52e85143178a
  6def98c150fcb50ef5f7ff6f29419fba3ae0228e 701c7d609785f220969d6a26e3bd2f6c011a3250 718868bef6d53729476368d02d768f421fc5d518 74518cbf6602e4deb769690eb1affe370b67a025
  764ef23492816079796dd4c31fefb636c32baad5 7895ce4cd499070a475abc7b47141cbca1a79f1c 78f74c8be686a663f6baec8a715d3d0542f6e877 7980593a6d7f2f75b01260e5198f1b737a48aa63
  7cfe46e0f0ba78735cbd658b4dfb84beea9367b9 7ed90a8684c90914a0459b9c2eaac07b38b9763d 8167ac38d8e9c655e5e16150525f3f576f46e249 827dc5f507be6660e63b772b3d28fa64bbedfea2
  86a275816f08beb0462f91f4e0c4a8cceeb1857e 8a6d7a27094186f6ce55ef414a677a9e916e576b 8a9fe4c237463b05b3d9a54a7fb76969452b90e8 8c13e9d476e087ffdd7e9cd459781c525012b1bc
  8fffd0ed92fddbaa511c39d1f27f818c1f2ef7e5 93a518d9c492e8fdc5ba708004c8eec11fa1fefc 952fd3fa5a750b1ca840ec919c758ae85fe78105 95f0232e8cba42a46d4ee091753da5d4f74f2289
  98a97453273c9209aaf3fe224e28d1b2050dee9c 9a412f0a6ce7fd0ca762e60bca7d7906f21179ff 9a82686b0e91c532f4d49da0bc088a0eac9bdede 9a98feb557aabb471535fc738a843f93b8f8012a
  9bb6fe6a958d67cc88feb738f7b80891a9c29ca2 9bc79dbe144f44a5f9d62978393e21e22ffe172b 9c123416783a6077ebfd720e4e49f0d070fad6b1 9c8a845014e3073c53e9ae58e224f64ccf66a50e
  9d5cf5cd5d1c638d79982f941565ae4cb23fc039 9f60f3c566f42d8cc6f4829cfc0ce047c8029527 9f7046a1fc1b08613c886b158bfcff983b3b1dce a07b4a650d32bd355c282773ac62394a51289ed3
  a29c2d0379e6ffe95b2bdeafe143bdf149815dac a33f335924664feb9c9517e3b833d1d05f23cde6 a3c2dd4ef7fbf2ddc91c0e85361b3f75cbc4c03e a59c079c50df056ebc08c4cc5857ebf7bd67bb28
  a707dce698e2ce0fcac7c2e175ed44f16809c3a1 a7885e2e583bef8b6748060be85502557d0a56b8 b37c9bb857d556034afcb0004beaba6e2c2bb15a b43156c0b227ae9cf73a033380eabd96ecb6ebb2
  b6e86fb582632926146e85138f12e37cb3cfacba b6fa9a94da49410ceca2d9c28da1d4ffdf47c8be b8249a981a2941c26eff6e1d64a75ec38fdd1723 b8b494542a9ebb76158d06ecd5ba59bea1f9e42b
  b8b87dc567f24e36cc19c55b1c7e5607769ece79 b90ad00eafed6f63812dd40219dd69f86c08ff3d ba689f3990dedf62c9ebb3b95080dd14ab93abee bb10e80020e0205019f5940fe8e50c29138e2742
  bb7cf3bd2b1b9b26070ab537b4f11ee0c9a409f7 bea2c5d3f5b6da7313f557428278b91a7583dfdb bf2ea6114fe3b07fbfef044f690107d50a5711b3 c181c3249e0aa3405bc7a6c32fa4ffea9c60b890
  c2f038c01fce9ad9ce718b0b0d7ffbe1b43bccbd c63cd3ef9f5374d4772fe4c3fb50aeb4f10648dc c69bf8cf7887af1b3f60070e32b58d38856842f8 c6dec96ae1713925ba8d02b09f1ecdb21c9d2cab
  c9ab8947206a48d3710b7edab03a5a180c617c9b ca5a5c217fa8d971ce7039f565303fffcaacb055 cbc9e5d417341d5c29b33c0719f2faaec703e8b6 cc2139d9cdab522ec859df5c513bf1efe5efc074
  ccb3debae8108b8cdc63fc9d3d72dee0a5bb9eb5 ccc476ddd2ee5bdcf89f27cc6cdda14e96cc102b cfdd8806b23db2ea13211fefa40b9c86ec25d3bf d1b971670f2d487990cd678c3b9226566ee6f46b
  d1f947383ee359b20c5b43378296f6fce985264c d219188653561c675768f45cab4aa1d0a732d333 d37f9ccc256fc594aac4bc513916cd73e68e4199 d41820b25f25e4accf8c30bac3b0f9c7fc0448d6
  d4f14dda086bdede47bd656386500981e2ba85a5 d532f4f9adf8633a515d0628bc97247dd91dcfbc d6ad0ce80aeb3cc0c8a0f98beb4e2a996498a3ad dbdb891ddcfb9f8a6c6570fc18aa0aee93c914f9
  dc32f7620c2ada77d16abe85e50f8b9afc7fff27 de5754c19cafb82ee73b7d1925ff8637553d0d82 df90d90ec0714db23dcc830acd2db6232f5c7426 e000517c172905942164cbd8664cfd0f4988f0e1
  e0b1bbdb43faa3922d06777528a504e5d0fd128c e2d4834c3ceac4234b3fc387ef731e6b5404a847 e326f4e53740bec4bcc89145c67a1f2804a06205 e5a18dfbab7d7548e7e05c243ba4300a87d7c9c6
  e5f5e2873f843d4b8cbda0d6c8eb81748143a4cf e9237048c9ece9b72ce287046d719f87f0f8d0e4 e9370caa1ea4124b6299190a4141b42092915b2c e9a080e3d2c63d40d2c085b19de3d84bc6fff6cc
  ea359e3c490e7ef1cc44fdfbcab5511b514f90eb ed2ddb0f5d3ac6fd91046cc984b5d919b72f989f f0ea8ac1c02a3b37586d24c77c518c730a9afb2c f1cac9f29876fd21f1786ce85e4dceed870d0337
  f35cc1165e89bf8d22bf4c78d7707c46714116bc f82e4ba5080551cb339b132432bf42d4fb325767 f94b9a2f3879f9e706310840b64f7dcd91177be1 fa05d60513ad87cee1055f73e1c87b87d782a182
  fa8797a2febca0fde56b35b611a60b7e612ba318 fb9671004f15e994f35cdf56de8f55afd506d261 fd4913da25dd99738f6e24e5cfd9ff25b9521cc9 fe3f7394389c4bceb2a819073eec740cb81b3fe6
  ff9b25f5c1dd5ddc6a4e639929006139fd2236de
  `
    .split(/\s+/)
    .filter((sha) => sha !== ''),
);

function git(root, args) {
  const result = Bun.spawnSync(['git', ...args], { cwd: root, maxBuffer: 1 << 28 });
  return { code: result.exitCode, stdout: result.stdout.toString(), stderr: result.stderr.toString() };
}

/**
 * Every file one upstream commit touched, with the change status git reports
 * for it. Renames are reported as the delete plus the add git records without
 * `-M`, so a path is always classified by its own status.
 *
 * The seven PRs the ledger re-derived are single-parent commits, but a merge
 * commit prints no diff for `git show` at all, so `-m --first-parent` answers
 * "which files did this PR change" for both shapes.
 */
export function listCommitFiles(root, sha) {
  const result = git(root, [
    'diff-tree',
    '--root',
    '--no-commit-id',
    '--name-status',
    '-r',
    '-m',
    '--first-parent',
    '--no-renames',
    '-z',
    sha,
  ]);
  if (result.code !== 0) {
    throw new Error(`git diff-tree ${sha} failed: ${result.stderr.trim()}`);
  }
  return parseChangedFiles(result.stdout);
}

function parseChangedFiles(output) {
  const fields = output.split('\0');
  const entries = [];
  for (let index = 0; index + 1 < fields.length; index += 2) {
    const status = fields[index];
    const path = fields[index + 1];
    if (status === undefined || status === '' || path === undefined || path === '') continue;
    entries.push({ status: status[0], path });
  }
  return entries;
}

export function listTreeFiles(root, ref = 'HEAD') {
  const result = git(root, ['ls-tree', '-r', '--name-only', '-z', ref]);
  if (result.code !== 0) {
    throw new Error(`git ls-tree ${ref} failed: ${result.stderr.trim()}`);
  }
  return new Set(result.stdout.split('\0').filter((path) => path !== ''));
}

export function listIndexFiles(root) {
  const files = listTreeFiles(root);
  const result = git(root, [
    'diff', '--cached', '--no-renames', '--ita-invisible-in-index', '--diff-filter=ADU',
    '--name-status', '-z', 'HEAD', '--',
  ]);
  if (result.code !== 0) throw new Error(`cannot read staged files: ${result.stderr.trim()}`);
  for (const { status, path } of parseChangedFiles(result.stdout)) {
    if (status === 'A') files.add(path);
    else if (status === 'D') files.delete(path);
    else throw new Error(`cannot close a verdict with an unmerged path: ${path}`);
  }
  return files;
}

export function readDriftAllowList(root) {
  const path = join(root, DRIFT_ALLOWLIST);
  if (!existsSync(path)) return new Set();
  return new Set(
    readFileSync(path, 'utf8')
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line !== '' && !line.startsWith('#')),
  );
}

/**
 * One file a PR touched, with the change status git reports for it.
 *
 * @typedef {{status: string, path: string}} CommitFile
 */

/**
 * What a PR did to each file, compared with what the fork carries.
 *
 * @typedef {{
 *   total: number,
 *   exempt: CommitFile[],
 *   carried: CommitFile[],
 *   allowed: CommitFile[],
 *   never: CommitFile[],
 *   removed: CommitFile[],
 *   kept: CommitFile[],
 * }} Completeness
 */

/**
 * Compare what a PR did to each file with what the fork carries now.
 *
 * A file the PR adds or modifies has to exist in the fork, or be listed in the
 * drift allow list as deliberately not carried; a file the PR deletes has to be
 * gone. Both directions are reported; only the first one fails the ledger,
 * because a path this fork still carries is a surplus the known-difference
 * table owns, not a capability that never landed.
 *
 * A path the fork does not carry is split by its history. One the fork never
 * had — absent at the merge base and never touched on this side since — is a
 * change that never landed. One the fork did carry and later removed is this
 * fork's own refactor of code the port brought in, which says nothing about
 * whether the port happened.
 *
 * @param {CommitFile[]} entries
 * @param {{files: Set<string>, baseFiles: Set<string>, touched: Set<string>, allow: Set<string>, exemptPrefixes?: string[]}} fork
 * @returns {Completeness}
 */
export function classifyCommitFiles(entries, fork) {
  const exemptPrefixes = fork.exemptPrefixes ?? COMPLETENESS_EXEMPT_PREFIXES;
  /** @type {Completeness} */
  const result = {
    total: entries.length,
    exempt: [],
    carried: [],
    allowed: [],
    never: [],
    removed: [],
    kept: [],
  };
  for (const { status, path } of entries) {
    if (exemptPrefixes.some((prefix) => path.startsWith(prefix))) {
      result.exempt.push({ status, path });
      continue;
    }
    const exists = fork.files.has(path);
    if (status === 'D') {
      (exists ? result.kept : result.carried).push({ status, path });
      continue;
    }
    if (exists) {
      result.carried.push({ status, path });
      continue;
    }
    if (fork.allow.has(path)) {
      result.allowed.push({ status, path });
      continue;
    }
    const everCarried = fork.baseFiles.has(path) || fork.touched.has(path);
    (everCarried ? result.removed : result.never).push({ status, path });
  }
  return result;
}

/**
 * The fork's side of the comparison, read once per run: what it carries now,
 * what it carried at the merge base, and every path it has touched since.
 *
 * Returns null when there is no merge base with upstream, because "never
 * carried" cannot be answered without one — and an unanswerable gate must not
 * read as a passed gate.
 */
export function loadForkState(root, options = {}) {
  const upstreamRef = options.upstreamRef ?? 'upstream/main';
  const ref = options.ref ?? 'HEAD';
  const base = options.base ?? resolveMergeBase(root, upstreamRef);
  if (base === null) return null;
  return {
    ref,
    base,
    files: listTreeFiles(root, ref),
    baseFiles: listTreeFiles(root, base),
    touched: listTouchedPaths(root, base),
    allow: readDriftAllowList(root),
    exemptPrefixes: options.exemptPrefixes ?? COMPLETENESS_EXEMPT_PREFIXES,
  };
}

export function resolveMergeBase(root, upstreamRef = 'upstream/main') {
  const result = git(root, ['merge-base', upstreamRef, 'HEAD']);
  if (result.code !== 0) return null;
  const base = result.stdout.trim();
  return base.length > 0 ? base : null;
}

/**
 * Every path this side has touched since the merge base. A deletion names its
 * path too, so a path that appears here existed in this fork at some point.
 *
 * `--diff-merges=first-parent`: a plain `git log --name-only` prints no diff for
 * a merge commit, so a path introduced only by a merge would never be listed and
 * would read as never carried.
 */
export function listTouchedPaths(root, base) {
  const result = git(root, [
    '-c',
    'core.quotePath=false',
    'log',
    '--format=',
    '--diff-merges=first-parent',
    '--name-only',
    '--no-renames',
    `${base}..HEAD`,
  ]);
  if (result.code !== 0) {
    throw new Error(`git log ${base}..HEAD failed: ${result.stderr.trim()}`);
  }
  return new Set(
    result.stdout
      .split('\n')
      .map((path) => path.trim())
      .filter((path) => path !== ''),
  );
}

export function runFileCompletenessProbe(root, sha, fork) {
  const entries = listCommitFiles(root, sha);
  const result = classifyCommitFiles(entries, fork);
  const gaps = result.never.length;
  return {
    ...result,
    ok: gaps === 0,
    detail:
      gaps === 0
        ? `${String(result.total)} files, none never carried (${String(result.removed.length)} removed later, ${String(result.kept.length)} kept, ${String(result.allowed.length)} allowlisted, ${String(result.exempt.length)} exempt)`
        : `${String(result.never.length)} of ${String(result.total)} files were never carried by this fork`,
  };
}

function resolveProbeTarget(root, target) {
  const absolute = resolve(root, target);
  if (!absolute.startsWith(root)) {
    throw new Error(`probe target escapes the repository: ${target}`);
  }
  return absolute;
}

function packageDirOf(root, target) {
  let dir = dirname(target);
  while (dir.startsWith(root)) {
    if (existsSync(join(dir, 'package.json'))) return dir;
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return root;
}

/**
 * The test name a probe matches.
 *
 * Bun 1.4.4 matches `--test-name-pattern` against the leaf test name, not the
 * `describe > test` path a reviewer may have written down, so the leaf is what
 * both the runner and the output check use.
 */
export function leafTestName(name) {
  const separator = name.lastIndexOf(' > ');
  return separator === -1 ? name.trim() : name.slice(separator + 3).trim();
}

/**
 * Escape a literal for `--test-name-pattern`, which is a regular expression.
 *
 * A name such as `seeds [permission] config rules ...` otherwise becomes a
 * character class and matches nothing, which reads as a missing test.
 */
export function escapeTestNamePattern(name) {
  return name.replaceAll(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * A suite that only runs under Vitest. Its `it`/`expect` are Vitest's, so
 * running it through `bun test` measures the runner gap, not the port.
 */
export function isVitestSuite(path) {
  const text = readFileSync(path, 'utf8');
  return /@vitest-environment|from\s+['"]vitest['"]/.test(text);
}

function globToRegExp(glob) {
  let out = '^';
  for (let index = 0; index < glob.length; index += 1) {
    const char = glob[index];
    if (char === '*') {
      if (glob[index + 1] === '*') {
        out += '.*';
        index += 1;
      } else {
        out += '[^/]*';
      }
      continue;
    }
    out += /[\\^$.|?+()[\]{}]/.test(char) ? `\\${char}` : char;
  }
  return new RegExp(`${out}$`);
}

/**
 * The package's bunfig `pathIgnorePatterns`, so a file the suite normally
 * skips can be told apart from one that fails on its own merits.
 */
export function readBunfigIgnorePatterns(root, absolute) {
  const dir = packageDirOf(root, absolute);
  const bunfig = join(dir, 'bunfig.toml');
  if (!existsSync(bunfig)) return { dir, patterns: [] };
  const text = readFileSync(bunfig, 'utf8');
  const block = /pathIgnorePatterns\s*=\s*\[([\s\S]*?)\]/.exec(text);
  if (block === null) return { dir, patterns: [] };
  const patterns = [...block[1].matchAll(/'([^']*)'|"([^"]*)"/g)].map(
    (match) => match[1] ?? match[2],
  );
  return { dir, patterns };
}

function readVitestEnvironment(cwd) {
  const manifestPath = join(cwd, 'package.json');
  if (!existsSync(manifestPath)) return undefined;
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  return manifest.kimi?.vitestEnvironment;
}

/**
 * Judge one verbose Vitest run. Vitest exits 0 when `-t` matches nothing and
 * skips every test in the file, so exit code alone cannot certify a probe: a
 * pass requires a non-zero passed count and a check-mark line for the leaf name.
 */
export function classifyVitestProbeResult(exitCode, output, name) {
  const clean = output.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, '');
  const lines = clean.split('\n');
  const summary = /^\s*Tests\s+(\d+) passed\b/m.exec(clean);
  const passedCount = summary ? Number(summary[1]) : 0;
  const leafPassed = lines.some((line) => line.includes('\u2713') && line.includes(name));
  if (exitCode === 0 && passedCount > 0 && leafPassed) {
    return { ok: true, detail: `${passedCount} pass (vitest)` };
  }
  if (/^\s*FAIL\s+.*\[[^\n]*\]\s*$/m.test(clean)) {
    return { ok: false, suiteLoadFailed: true, detail: 'suite failed to load under vitest' };
  }
  if (/^\s*[\u00d7\u2717]/m.test(clean) || /^\s*FAIL\s+\S+\s+>/m.test(clean)) {
    return { ok: false, detail: `test failed under vitest: ${name}` };
  }
  if (passedCount === 0) {
    return { ok: false, detail: `test name never ran under vitest: ${name}` };
  }
  return { ok: false, detail: `test failed under vitest: ${name}` };
}

function runVitestTestProbe(cwd, target, path, name) {
  const environment = readVitestEnvironment(cwd);
  const args = [
    'bun',
    '--bun',
    'vitest',
    'run',
    '--configLoader',
    'native',
    '--reporter=verbose',
  ];
  if (environment !== undefined) args.push('--environment', environment);
  args.push(target, '-t', escapeTestNamePattern(name));
  const result = Bun.spawnSync(args, { cwd });
  const output = `${result.stdout.toString()}${result.stderr.toString()}`;
  const verdict = classifyVitestProbeResult(result.exitCode, output, name);
  if (verdict.ok) return { ok: true, detail: verdict.detail };
  if (verdict.suiteLoadFailed) {
    return {
      ok: true,
      skipped: true,
      detail: `skipped: ${path} failed to load under Vitest in this environment`,
    };
  }
  return { ok: false, detail: verdict.detail };
}

export function runTestProbe(root, probe) {
  const body = probe.slice('test:'.length);
  const separator = body.indexOf('#');
  if (separator === -1) throw new Error(`test probe needs <path>#<name>: ${probe}`);
  const path = body.slice(0, separator).trim();
  const name = leafTestName(body.slice(separator + 1).trim());
  const absolute = resolveProbeTarget(root, path);
  if (!existsSync(absolute)) return { ok: false, detail: `missing file ${path}` };
  const cwd = packageDirOf(root, absolute);
  const target = relative(cwd, absolute).split('\\').join('/');
  // A suite whose `it`/`expect` are Vitest's must run under Vitest, never under
  // `bun test`: a failure there used to become a SKIP that hid real failures.
  if (isVitestSuite(absolute)) return runVitestTestProbe(cwd, target, path, name);
  const ignore = readBunfigIgnorePatterns(root, absolute);
  const excluded = ignore.patterns.some((glob) =>
    globToRegExp(glob).test(relative(ignore.dir, absolute).split('\\').join('/')),
  );
  // `--path-ignore-patterns ""` clears the package's bunfig exclusions for this
  // one explicit target, so a probe of a normally-skipped file still runs.
  const result = Bun.spawnSync(
    [
      'bun',
      'test',
      '--isolate',
      '--path-ignore-patterns',
      '',
      '--test-name-pattern',
      escapeTestNamePattern(name),
      target,
    ],
    { cwd },
  );
  const output = `${result.stdout.toString()}${result.stderr.toString()}`;
  if (result.exitCode !== 0) {
    const executed = output.includes(name);
    // A bunfig exclusion only excuses a run that did not execute the target.
    // An excluded `bun:test` file that ran and failed must fail here: turning
    // #4538's deterministic assertion failure into a skip hid a real gap.
    if (excluded && !executed) {
      return {
        ok: true,
        skipped: true,
        detail: `skipped: ${target} is excluded by the package bunfig pathIgnorePatterns and the named test did not run (bun exited ${result.exitCode})`,
      };
    }
    return {
      ok: false,
      detail: executed ? `test failed: ${name}` : `test exited ${result.exitCode}`,
    };
  }
  if (!output.includes(name)) return { ok: false, detail: `test name never ran: ${name}` };
  const passed = /(\d+)\s+pass/.exec(output);
  if (passed && Number(passed[1]) === 0) return { ok: false, detail: 'zero tests passed' };
  return { ok: true, detail: passed ? `${passed[1]} pass` : 'pass' };
}

function runRipgrep(root, pattern, target) {
  // `-F`: every ledger pattern is a literal. As a regex, `provider?.type` or
  // `context.compare(...)` is consumed as metacharacters and matches nothing,
  // which reads as a missing capability.
  const result = Bun.spawnSync(
    ['rg', '--no-config', '-n', '--no-messages', '-F', '-e', pattern, target],
    {
      cwd: root,
    },
  );
  if (result.exitCode === 0) {
    return { status: 'found', detail: result.stdout.toString().trim().split('\n')[0] };
  }
  if (result.exitCode === 1) return { status: 'absent', detail: '' };
  return { status: 'unavailable', detail: `rg exited ${result.exitCode}` };
}

export function runPatternProbe(root, probe, shouldExist) {
  const kind = shouldExist ? 'grep:' : 'absent:';
  const body = probe.slice(kind.length);
  const separator = body.lastIndexOf('@');
  if (separator === -1) throw new Error(`${kind} probe needs <pattern>@<path>: ${probe}`);
  const pattern = body.slice(0, separator).trim();
  const target = resolveProbeTarget(root, body.slice(separator + 1).trim());
  const hit = runRipgrep(root, pattern, target);
  if (hit.status === 'unavailable') {
    return { ok: false, detail: `probe could not run (${hit.detail})` };
  }
  if (hit.status === 'found') {
    return shouldExist
      ? { ok: true, detail: hit.detail }
      : { ok: false, detail: `pattern still present at ${hit.detail}` };
  }
  return shouldExist ? { ok: false, detail: 'pattern not found' } : { ok: true, detail: 'absent' };
}

/** The probe kinds a run executes; `manual:` is a note, not a check. */
export const EXECUTABLE_PROBE_KINDS = ['test:', 'grep:', 'absent:', 'historical:'];

export function isExecutableProbe(probe) {
  return EXECUTABLE_PROBE_KINDS.some((kind) => probe.startsWith(kind));
}

/**
 * Run one probe of any executable kind.
 *
 * A `historical:` probe wraps a probe whose target this fork has since removed.
 * A probe asserts a current state while a verdict describes a historical port,
 * so a row whose ported code a later refactor deleted has no live probe left to
 * pass; the wrapper states that instead of pretending the row is still checked.
 *
 * What it asserts is that the wrapped probe no longer resolves. If it resolves
 * again, the row belongs back on a live probe and this fails, so a restored
 * target cannot sit behind a historical label.
 */
export function runProbe(root, probe) {
  if (probe.startsWith('historical:')) {
    const inner = probe.slice('historical:'.length);
    if (!isExecutableProbe(inner) || inner.startsWith('historical:')) {
      throw new Error(`historical: probe needs an executable probe inside it: ${probe}`);
    }
    let outcome;
    try {
      outcome = runProbe(root, inner);
    } catch (error) {
      outcome = { ok: false, detail: error instanceof Error ? error.message : String(error) };
    }
    return outcome.ok
      ? {
          ok: false,
          detail: `the wrapped probe resolves again (${outcome.detail}); restore the live probe`,
        }
      : { ok: true, detail: `historical: the wrapped probe no longer resolves (${outcome.detail})` };
  }
  if (probe.startsWith('test:')) return runTestProbe(root, probe);
  if (probe.startsWith('grep:')) return runPatternProbe(root, probe, true);
  if (probe.startsWith('absent:')) return runPatternProbe(root, probe, false);
  throw new Error(`not an executable probe: ${probe}`);
}

export function isPortVerdict(verdict) {
  return verdict === 'ported' || verdict === 'equivalent';
}

function isEvidence(value) {
  return typeof value === 'string' && value.trim() !== '' && value.trim() !== '-';
}

function isClosedVerdict(verdict) {
  return isPortVerdict(verdict) || verdict === 'not-applicable';
}

export function hasMappedEvidence(row) {
  return row.evidence.startsWith(MAPPED_EVIDENCE);
}

function replacementPaths(row) {
  if (!hasMappedEvidence(row)) return new Map();
  if (row.verdict !== 'equivalent') throw new Error('mapped evidence requires an equivalent verdict');
  const mapping = JSON.parse(row.evidence.slice(MAPPED_EVIDENCE.length));
  if (!isEvidence(mapping?.summary) || !mapping.paths || typeof mapping.paths !== 'object' || Array.isArray(mapping.paths)) {
    throw new Error('mapped evidence needs a summary and a paths object');
  }
  return new Map(Object.entries(mapping.paths));
}

function indexLedgerRows(rows) {
  const index = new Map();
  for (const row of rows) {
    if (!COMMIT_SHA.test(row.sha)) throw new Error(`invalid ledger SHA: ${row.sha}`);
    if (!LEDGER_VERDICTS.has(row.verdict)) throw new Error(`${row.sha}: unknown verdict ${row.verdict}`);
    if (index.has(row.sha)) throw new Error(`duplicate ledger row: ${row.sha}`);
    index.set(row.sha, row);
  }
  return index;
}

function approvalId(row) {
  return GITHUB_APPROVAL.exec(row.approved_by)?.[1];
}

function isLegacyBlockedRow(row) {
  return (
    row.verdict === 'blocked' &&
    row.approved_by === LEGACY_BLOCKED_APPROVAL &&
    LEGACY_BLOCKED_SHAS.has(row.sha)
  );
}

function isGrandfatheredLegacyBlocked(row, prior) {
  return isLegacyBlockedRow(row) && (prior === undefined || prior.verdict !== 'blocked');
}

function assertApprovalLink(row) {
  if (row.verdict === 'ported') return;
  if (GITHUB_APPROVAL.test(row.approved_by) || isLegacyBlockedRow(row)) return;
  throw new Error(`${row.verdict} requires an explicit maintainer approval link`);
}

function assertNewApproval(prior, row, before) {
  if (row.verdict === 'ported') return;
  const id = approvalId(row);
  if (id === undefined) {
    if (isGrandfatheredLegacyBlocked(row, prior)) return;
    throw new Error(`${row.sha}: ${row.verdict} requires a new approval link`);
  }
  if (prior === undefined || approvalId(prior) !== id) {
    if (before.some((other) => other.sha !== row.sha && approvalId(other) === id)) {
      throw new Error(`${row.sha}: approval was recorded for a different upstream commit; obtain a new approval link`);
    }
    return;
  }
  if (prior.verdict !== row.verdict) {
    throw new Error(`${row.sha}: changed disposition requires a new approval link`);
  }
  if (
    (row.verdict === 'partial' || row.verdict === 'blocked') &&
    (prior.evidence !== row.evidence || prior.probe !== row.probe || prior.approved_by !== row.approved_by)
  ) {
    throw new Error(`${row.sha}: changed ${row.verdict} row requires a new approval link`);
  }
  if (row.verdict === 'not-applicable' && prior.evidence !== row.evidence) {
    throw new Error(`${row.sha}: changed disposition requires a new approval link`);
  }
  const priorPaths = replacementPaths(prior);
  for (const [path, replacement] of replacementPaths(row)) {
    if (priorPaths.get(path) !== replacement) {
      throw new Error(`${row.sha}: changed equivalent mapping for ${path} requires a new approval link`);
    }
  }
}

export function closureRowsToCheck(before, after, currentFiles, approvalHistory = before) {
  const previous = indexLedgerRows(before);
  const current = indexLedgerRows(after);
  for (const sha of previous.keys()) {
    if (!current.has(sha)) throw new Error(`ledger row removed: ${sha}; keep incomplete work visible`);
  }
  return after.filter((row) => {
    const prior = previous.get(row.sha);
    if (!isClosedVerdict(row.verdict)) {
      if (row.batch_done === 'yes' && (prior?.verdict !== row.verdict || prior.batch_done !== 'yes')) {
        throw new Error(`${row.sha}: ${row.verdict} cannot be marked batch_done`);
      }
      if (row.verdict !== 'blocked' && row.verdict !== 'partial') return false;
      const changed = prior === undefined || ['verdict', 'probe', 'evidence', 'approved_by'].some(
        (field) => row[field] !== prior[field],
      );
      if (!changed) return false;
      assertNewApproval(prior, row, approvalHistory);
      return true;
    }
    const changed = prior === undefined || ['verdict', 'probe', 'evidence', 'approved_by'].some(
      (field) => row[field] !== prior[field],
    );
    if (changed) {
      assertNewApproval(prior, row, approvalHistory);
      return true;
    }
    return [...replacementPaths(row).values()].some((path) => !currentFiles.has(path));
  });
}

export function commitFilesForClosure(root, sha, fetchMissing) {
  if (!COMMIT_SHA.test(sha)) throw new Error(`expected a full upstream commit SHA: ${sha}`);
  const type = git(root, ['cat-file', '-t', sha]);
  if (type.code === 0 && type.stdout.trim() === 'commit') return listCommitFiles(root, sha);
  if (fetchMissing && type.code !== 0) {
    const fetched = git(root, ['fetch', '--quiet', '--no-tags', '--no-write-fetch-head', UPSTREAM_URL, sha]);
    if (fetched.code === 0) return listCommitFiles(root, sha);
    throw new Error(`cannot fetch upstream commit ${sha}: ${fetched.stderr.trim()}`);
  }
  throw new Error(`cannot read upstream commit ${sha}; fetch it before checking the closure`);
}

export function assertLedgerClosure(row, filesOfCommit, currentFiles) {
  if (!isEvidence(row.evidence)) throw new Error('closure requires non-empty evidence');
  assertLedgerProbeShape(row.probe);
  assertApprovalLink(row);
  if (row.verdict === 'blocked' || row.verdict === 'partial') return;
  const originalFiles = filesOfCommit();
  if (row.verdict === 'not-applicable') return;
  const absent = new Set();
  for (const { status, path } of originalFiles) {
    if (
      status === 'D' ||
      COMPLETENESS_EXEMPT_PATHS.has(path) ||
      COMPLETENESS_EXEMPT_PREFIXES.some((prefix) => path.startsWith(prefix))
    )
      continue;
    if (!currentFiles.has(path)) absent.add(path);
  }
  for (const [source, destination] of replacementPaths(row)) {
    if (!absent.has(source) || !currentFiles.has(destination)) {
      throw new Error(`invalid mapped path ${source} -> ${destination}: name a missing upstream path and a tracked replacement`);
    }
    absent.delete(source);
  }
  if (absent.size > 0) {
    throw new Error(`missing current checkout evidence for: ${[...absent].join(', ')}; carry the files, record reviewed equivalents for this commit, or leave it incomplete`);
  }
}

export function assertLedgerOpenVerdict(row) {
  if (!isEvidence(row.evidence)) throw new Error(`${row.verdict} requires non-empty evidence`);
  assertLedgerProbeShape(row.probe);
  assertApprovalLink(row);
}

/** Every verdict a row of either ledger may carry. */
export const LEDGER_VERDICTS = new Set([
  'pending',
  'in_progress',
  'ported',
  'equivalent',
  'partial',
  'blocked',
  'not-applicable',
]);

/** Every probe kind a row may carry; `manual:` is a note, not a check. */
export const LEDGER_PROBE_KINDS = ['test:', 'grep:', 'absent:', 'historical:', 'manual:'];

/**
 * The row a --set/--probe key names: an exact sha, a sha prefix, or nothing.
 * Both ledgers write their verdicts through the helpers below, so the two
 * commands cannot drift apart on validation or on which columns they touch.
 */
export function findLedgerRow(rows, key) {
  return rows.find((row) => row.sha === key || row.sha.startsWith(key)) ?? null;
}

/**
 * Reject a probe the runner could not execute, at write time rather than at
 * verify time. A `test:` probe with no `#<name>` and a `grep:`/`absent:` probe
 * with no `@<path>` both reached the runner and killed the whole verification;
 * the second kind still exists in the ledger and is caught by `runProbe` now.
 */
export function assertLedgerProbeShape(probe) {
  if (!LEDGER_PROBE_KINDS.some((kind) => probe.startsWith(kind))) {
    throw new Error(`probe must start with one of ${LEDGER_PROBE_KINDS.join(' ')} or be -`);
  }
  if (probe.startsWith('test:') && !probe.includes('#')) {
    throw new Error(`test: probe needs <path>#<name>: ${probe}`);
  }
  if ((probe.startsWith('grep:') || probe.startsWith('absent:')) && !probe.includes('@')) {
    throw new Error(`probe needs <pattern>@<path>: ${probe}`);
  }
  // Two test probes joined by `; test:` ran as one name and matched nothing.
  // Keep one probe per row; a second test belongs in the evidence.
  if (/;\s*test:/.test(probe)) {
    throw new Error(`one probe per row: split the joined probes at "; test:": ${probe}`);
  }
  if (probe.startsWith('historical:')) {
    const inner = probe.slice('historical:'.length);
    if (!isExecutableProbe(inner) || inner.startsWith('historical:')) {
      throw new Error(`historical: probe needs an executable probe inside it: ${probe}`);
    }
    assertLedgerProbeShape(inner);
  }
}

/**
 * Attach a probe to a row, or clear it with `-`. The row is mutated in place;
 * the caller owns saving the ledger it came from.
 */
export function setLedgerProbe(rows, sha, probe, today) {
  if (probe !== '-') assertLedgerProbeShape(probe);
  const row = findLedgerRow(rows, sha);
  if (row === null) throw new Error(`no ledger row matches ${sha}`);
  row.probe = probe;
  row.updated = today;
  return row;
}

/**
 * Write a verdict and its evidence onto a row.
 *
 * Closed verdicts require current checkout evidence. Partial and blocked work
 * stays open with its evidence, probe, and a GitHub approval link.
 */
export function setLedgerVerdict(rows, sha, verdict, options, today) {
  if (!LEDGER_VERDICTS.has(verdict)) throw new Error(`unknown verdict ${verdict}`);
  const row = findLedgerRow(rows, sha);
  if (row === null) throw new Error(`no ledger row matches ${sha}`);
  const evidence = options.evidence;
  const approvedBy = options.approvedBy;
  if (verdict !== 'pending' && verdict !== 'in_progress' && row.probe === '-') {
    throw new Error('refusing to close a row that has no probe; set probe first with --probe');
  }
  if (!isEvidence(evidence)) throw new Error('--evidence is required');
  if (verdict === 'partial' || verdict === 'blocked') {
    if (!isEvidence(approvedBy)) throw new Error(`${verdict} requires --approved-by`);
    if (!GITHUB_APPROVAL.test(approvedBy)) {
      throw new Error(
        `${verdict} requires a GitHub approval link in --approved-by, not a free-text approver`,
      );
    }
    const candidate = { ...row, verdict, evidence, approved_by: approvedBy };
    assertNewApproval(row, candidate, options.approvalHistory ?? rows);
  }
  if (isClosedVerdict(verdict)) {
    if (typeof options.checkClosure !== 'function') {
      throw new TypeError(`${verdict} requires current checkout evidence`);
    }
    const candidate = { ...row, verdict, evidence, approved_by: approvedBy ?? '-' };
    assertNewApproval(row, candidate, options.approvalHistory ?? rows);
    options.checkClosure(candidate);
  }
  row.verdict = verdict;
  row.evidence = evidence;
  row.approved_by = approvedBy ?? (isPortVerdict(verdict) ? '-' : row.approved_by);
  row.updated = today;
  if (verdict === 'not-applicable') row.batch_done = 'yes';
  if (!isPortVerdict(verdict) && verdict !== 'not-applicable') row.batch_done = 'no';
  return row;
}

/**
 * The release line the main ledger cannot see.
 *
 * `upstream-ledger --refresh` reads `upstream/main ^main`, so a commit that only
 * ever existed on a `@moonshot-ai/kimi-code@<version>` release branch is never
 * enumerated and never gets a row. The release ledger closes that gap: one row
 * per release-only commit the main ledger does not already track, with the
 * release versions that reach it recorded in a twelfth `tags` column.
 *
 * The functions below are the testable half of both entries: `--release-refresh`
 * and `--release-verify` only read and write files, print, and exit.
 */
const RELEASE_TAG_PREFIX = '@moonshot-ai/kimi-code@';

/** The release line the fork tracks: 2.6.0 is where the release branch diverged. */
export const RELEASE_VERSIONS = [
  '2.6.0',
  '2.6.1',
  '2.6.2',
  '2.6.3',
  '2.7.0',
  '2.7.1',
  '2.7.2',
  '2.7.3',
  '2.8.0',
  '2.8.1',
  '2.9.0',
  '2.9.1',
  '2.10.0',
  '2.10.1',
  '2.10.2',
  '2.11.0',
  '2.11.1',
  '2.12.0',
];

/** The main ledger's columns, in its order, plus the release line's tag list. */
export const RELEASE_LEDGER_COLUMNS = [
  'pr',
  'sha',
  'title',
  'cluster',
  'verdict',
  'probe',
  'evidence',
  'batch_done',
  'approved_by',
  'updated',
  'files',
  'tags',
];

/**
 * Read a tab-separated ledger.
 *
 * A missing file is an empty ledger; a header that does not match `columns`, or
 * a line with the wrong field count, is an error rather than a silently partial
 * read, because both would hide rows from the verify gate.
 *
 * @param {string} path
 * @param {string[]} columns
 * @returns {Array<Record<string, string>>}
 */
export function readTsvLedger(path, columns) {
  return existsSync(path) ? parseTsvLedger(readFileSync(path, 'utf8'), path, columns) : [];
}

export function parseTsvLedger(text, path, columns) {
  const lines = text.split(/\r?\n/).filter((line) => line.length > 0);
  if (lines.length === 0) return [];
  const header = lines[0].split('\t');
  if (header.join('\t') !== columns.join('\t')) {
    throw new Error(`${path} header does not match the ${columns.length} documented columns`);
  }
  return lines.slice(1).map((line, index) => {
    const fields = line.split('\t');
    if (fields.length !== columns.length) {
      throw new Error(`${path} line ${index + 2} has ${fields.length} fields, expected ${columns.length}`);
    }
    const row = {};
    columns.forEach((column, position) => {
      row[column] = fields[position];
    });
    return row;
  });
}

/**
 * Write a tab-separated ledger. A field carrying a tab or a newline would split
 * its own row, so it fails instead of writing a file the reader cannot parse.
 *
 * @param {string} path
 * @param {Array<Record<string, string>>} rows
 * @param {string[]} columns
 */
export function writeTsvLedger(path, rows, columns) {
  const lines = [columns.join('\t')];
  for (const row of rows) {
    lines.push(
      columns
        .map((column) => {
          const value = row[column] ?? '';
          if (value.includes('\t') || value.includes('\n')) {
            throw new Error(`field ${column} of ${row.sha} contains a tab or newline`);
          }
          return value;
        })
        .join('\t'),
    );
  }
  writeFileSync(path, `${lines.join('\n')}\n`, 'utf8');
}

/**
 * One commit's row on the release line.
 *
 * `pr` is only the parenthesised PR number a squash-merged subject ends with.
 * A release commit often ends with a number that is not its PR (a changeset
 * note naming two PRs), and reading that as the PR would match the wrong main
 * row, so the bare `#NNNN` form is not accepted here.
 */
export function releasePrOf(subject) {
  const match = /\(#(\d+)\)\s*$/.exec(subject);
  return match === null ? '-' : match[1];
}

export function releaseTitleOf(subject) {
  return subject.replace(/\s*\(#\d+\)\s*$/, '').slice(0, 80);
}

/**
 * Make the tracked release tags resolvable before enumeration.
 *
 * `git fetch --tags` cannot be used here: this fork carries locally repointed
 * tags, so a bulk tag fetch aborts with "would clobber existing tag", and
 * force-updating a tag a reviewed row rests on is worse than keeping it. Only a
 * tag that is missing locally is fetched, one at a time, which is what lets
 * `--release-refresh` run on a checkout that has no release tags yet.
 *
 * @param {string} root
 * @param {{versions?: string[], remote?: string}} [options]
 */
export function ensureReleaseTags(root, options = {}) {
  const versions = options.versions ?? RELEASE_VERSIONS;
  const remote = options.remote ?? 'upstream';
  for (const version of versions) {
    const tag = `${RELEASE_TAG_PREFIX}${version}`;
    const ref = `refs/tags/${tag}`;
    if (git(root, ['show-ref', '--verify', '--quiet', ref]).code === 0) continue;
    const fetched = git(root, ['fetch', '--quiet', remote, 'tag', tag]);
    if (fetched.code !== 0) {
      const detail = fetched.stderr.trim();
      const reason = detail === '' ? `exit ${fetched.code}` : detail;
      throw new Error(`git fetch ${remote} tag ${tag} failed: ${reason}`);
    }
  }
}

/**
 * The union of `git log --no-merges <tag> ^<upstreamRef>` over the tracked
 * release versions, deduped by commit sha and carrying every version that
 * reaches the commit.
 *
 * @param {string} root
 * @param {{versions?: string[], upstreamRef?: string}} [options]
 * @returns {Array<{sha: string, subject: string, tags: string[]}>}
 */
export function listReleaseOnlyCommits(root, options = {}) {
  const versions = options.versions ?? RELEASE_VERSIONS;
  const upstreamRef = options.upstreamRef ?? 'upstream/main';
  const bySha = new Map();
  for (const version of versions) {
    const tag = `${RELEASE_TAG_PREFIX}${version}`;
    const result = git(root, ['log', '--no-merges', '--format=%H%x1f%s', tag, `^${upstreamRef}`]);
    if (result.code !== 0) {
      throw new Error(`git log ${tag} ^${upstreamRef} failed: ${result.stderr.trim()}`);
    }
    for (const line of result.stdout.split('\n')) {
      if (line === '') continue;
      const separator = line.indexOf('\u001F');
      if (separator === -1) continue;
      const sha = line.slice(0, separator);
      const subject = line.slice(separator + 1);
      let commit = bySha.get(sha);
      if (commit === undefined) {
        commit = { sha, subject, tags: [] };
        bySha.set(sha, commit);
      }
      if (!commit.tags.includes(version)) commit.tags.push(version);
    }
  }
  return [...bySha.values()].toSorted((left, right) => left.sha.localeCompare(right.sha));
}

/**
 * Merge a row's existing tag list with the versions that reach the commit now,
 * in release order. A tag list only grows: a version that no longer reaches the
 * commit means the commit was rewritten, which the refresh reports instead of
 * silently dropping evidence.
 */
export function mergeReleaseTags(existing, tags) {
  const merged = new Set(
    String(existing ?? '')
      .split(',')
      .map((tag) => tag.trim())
      .filter((tag) => tag !== ''),
  );
  for (const tag of tags) merged.add(tag);
  return [...merged]
    .toSorted((left, right) => {
      const leftIndex = RELEASE_VERSIONS.indexOf(left);
      const rightIndex = RELEASE_VERSIONS.indexOf(right);
      if (leftIndex !== -1 && rightIndex !== -1) return leftIndex - rightIndex;
      if (leftIndex !== -1) return -1;
      if (rightIndex !== -1) return 1;
      return left.localeCompare(right);
    })
    .join(',');
}

/**
 * A new row for a release-only commit. It is `pending` with no probe: nothing
 * has been audited yet, and the evidence says exactly that instead of leaving
 * the cell empty.
 */
export function releaseRowFromCommit(commit, files, today) {
  return {
    pr: releasePrOf(commit.subject),
    sha: commit.sha,
    title: releaseTitleOf(commit.subject),
    cluster: 'unassigned',
    verdict: 'pending',
    probe: '-',
    evidence: `not yet audited: release-line-only commit reachable from ${commit.tags.join(', ')}, absent from upstream/main`,
    batch_done: 'no',
    approved_by: '-',
    updated: today,
    files: String(files),
    tags: mergeReleaseTags('', commit.tags),
  };
}

/**
 * Who owns each release-only commit.
 *
 * A commit is owned by the release ledger when it has a row there, or by the
 * main ledger when the main ledger carries its sha or the PR its subject ends
 * with. Anything else is `missing` — the state the verify gate exists to make
 * impossible. `absorbed` lists release rows whose commit is no longer
 * release-only (upstream merged it, or a tag moved); those rows are reported,
 * never deleted, because a reviewed row is evidence.
 *
 * @param {Array<{sha: string, subject: string, tags: string[]}>} commits
 * @param {Array<Record<string, string>>} mainRows
 * @param {Array<Record<string, string>>} releaseRows
 */
export function collectReleaseCoverage(commits, mainRows, releaseRows) {
  const mainBySha = new Map(mainRows.map((row) => [row.sha, row]));
  const mainByPr = new Map(mainRows.map((row) => [row.pr, row]));
  const releaseBySha = new Map(releaseRows.map((row) => [row.sha, row]));
  const owned = [];
  const tracked = [];
  const missing = [];
  for (const commit of commits) {
    const releaseRow = releaseBySha.get(commit.sha);
    if (releaseRow !== undefined) {
      owned.push({ commit, row: releaseRow });
      continue;
    }
    const bySha = mainBySha.get(commit.sha);
    if (bySha !== undefined) {
      tracked.push({ commit, row: bySha, via: 'sha' });
      continue;
    }
    const pr = releasePrOf(commit.subject);
    const byPr = pr === '-' ? undefined : mainByPr.get(pr);
    if (byPr !== undefined) {
      tracked.push({ commit, row: byPr, via: 'pr' });
      continue;
    }
    missing.push(commit);
  }
  const live = new Set(commits.map((commit) => commit.sha));
  const absorbed = releaseRows.filter((row) => !live.has(row.sha));
  return { owned, tracked, missing, absorbed };
}
