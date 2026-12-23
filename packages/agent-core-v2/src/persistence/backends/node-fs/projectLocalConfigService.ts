import { randomUUID } from 'node:crypto';

import { dirname, isAbsolute, join, normalize, resolve } from 'pathe';
import { parse as parseToml, stringify as stringifyToml } from 'smol-toml';
import { z } from 'zod';

import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import {
  IProjectLocalConfigService,
  type ProjectAdditionalDirsLoadResult,
  type ProjectPermissionRulesLoadResult,
} from '#/app/projectLocalConfig/projectLocalConfig';
import { LifecycleScope } from '#/app/scopes';
import { ErrorCodes, Error2, unwrapErrorCause } from '#/errors';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { OsFsErrors } from '#/os/interface/hostFsErrors';
import { StorageError, StorageErrors, toStorageIoError } from '#/persistence/interface/storage';

const ProjectLocalTomlSchema = z.object({
  workspace: z
    .object({
      additional_dir: z.array(z.string()),
    })
    .optional(),
});

type ProjectLocalToml = z.infer<typeof ProjectLocalTomlSchema>;

interface ProjectLocalTomlFile {
  readonly raw: Record<string, unknown>;
  readonly parsed: ProjectLocalToml;
}

const permissionWriteTails = new Map<string, Promise<void>>();

export class FileProjectLocalConfigService implements IProjectLocalConfigService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @IBootstrapService private readonly bootstrap: IBootstrapService,
    @IHostFileSystem private readonly fs: IHostFileSystem,
    private readonly homeDir = bootstrap.osHomeDir,
  ) {}

  async readAdditionalDirs(workDir: string): Promise<ProjectAdditionalDirsLoadResult> {
    const projectRoot = await this.findProjectRoot(workDir);
    const configPath = this.getProjectLocalConfigPath(projectRoot);
    const file = await this.readProjectLocalToml(configPath);

    const additionalDirs = file?.parsed.workspace?.additional_dir;
    if (additionalDirs === undefined) {
      return { projectRoot, configPath, additionalDirs: [] };
    }

    return {
      projectRoot,
      configPath,
      additionalDirs: await this.resolveAdditionalDirs(projectRoot, additionalDirs),
    };
  }

  resolveAdditionalDirs(
    baseDir: string,
    additionalDirs: readonly string[],
    source: 'session' | 'config' = 'config',
  ): Promise<string[]> {
    return this.resolveAdditionalDirsInternal(baseDir, additionalDirs, source);
  }

  async appendAdditionalDir(
    workDir: string,
    inputPath: string,
  ): Promise<ProjectAdditionalDirsLoadResult> {
    const projectRoot = await this.findProjectRoot(workDir);
    const configPath = this.getProjectLocalConfigPath(projectRoot);
    const additionalDir = await this.resolveAdditionalDir(workDir, inputPath);
    const file = (await this.readProjectLocalToml(configPath)) ?? { raw: {}, parsed: {} };
    const fileAdditionalDirs = file.parsed.workspace?.additional_dir ?? [];
    const fileExistingDirs = this.resolveExistingAdditionalDirs(projectRoot, fileAdditionalDirs);

    if (this.hasSameAdditionalDir(fileExistingDirs, additionalDir)) {
      return { projectRoot, configPath, additionalDirs: fileExistingDirs };
    }

    const workspace = cloneRecord(file.raw['workspace']);
    workspace['additional_dir'] = [...fileExistingDirs, additionalDir];
    file.raw['workspace'] = workspace;

    try {
      await this.fs.mkdir(dirname(configPath), { recursive: true });
      await this.fs.writeText(configPath, `${stringifyToml(file.raw)}\n`);
    } catch (error: unknown) {
      throw toStorageIoError(error, { path: configPath, op: 'write' });
    }

    return { projectRoot, configPath, additionalDirs: [...fileExistingDirs, additionalDir] };
  }

  async readPermissionRules(workDir: string): Promise<ProjectPermissionRulesLoadResult> {
    const projectRoot = await this.findProjectRoot(workDir);
    const configPath = this.getProjectLocalConfigPath(projectRoot);
    const file = await this.readProjectLocalToml(configPath);
    return { projectRoot, configPath, rules: readRawPermissionRules(file?.raw) };
  }

  async appendPermissionRules(
    workDir: string,
    rules: readonly unknown[],
  ): Promise<ProjectPermissionRulesLoadResult> {
    const projectRoot = await this.findProjectRoot(workDir);
    const configPath = this.getProjectLocalConfigPath(projectRoot);
    return enqueuePermissionWrite(configPath, async () => {
      await this.assertNoSymlinks(projectRoot, configPath);
      const file = (await this.readProjectLocalToml(configPath)) ?? { raw: {}, parsed: {} };
      const existing = readRawPermissionRules(file.raw);
      const permission = cloneRecord(file.raw['permission']);
      permission['rules'] = [...existing, ...rules];
      file.raw['permission'] = permission;

      if (this.fs.rename === undefined) {
        throw new Error2(
          ErrorCodes.CONFIG_INVALID,
          'Project local config filesystem does not support atomic replacement',
        );
      }
      const tempPath = `${configPath}.tmp.${process.pid}.${randomUUID()}`;
      let renamed = false;
      try {
        await this.fs.mkdir(dirname(configPath), { recursive: true });
        await this.fs.writeText(tempPath, `${stringifyToml(file.raw)}\n`);
        await this.fs.rename(tempPath, configPath);
        renamed = true;
      } catch (error: unknown) {
        throw toStorageIoError(error, { path: configPath, op: 'write' });
      } finally {
        if (!renamed) await this.fs.remove(tempPath).catch(() => undefined);
      }

      return { projectRoot, configPath, rules: permission['rules'] as unknown[] };
    });
  }

  private async assertNoSymlinks(projectRoot: string, configPath: string): Promise<void> {
    for (const path of [projectRoot, dirname(configPath), configPath]) {
      let stat: Awaited<ReturnType<IHostFileSystem['lstat']>>;
      try {
        stat = await this.fs.lstat(path);
      } catch (error: unknown) {
        if (isPathMissing(error)) continue;
        throw toStorageIoError(error, { path, op: 'stat' });
      }
      if (stat.isSymbolicLink === true) {
        throw new Error2(
          ErrorCodes.CONFIG_INVALID,
          `Refusing to write project permission rules through symlink ${path}`,
        );
      }
    }
  }

  private getProjectLocalConfigPath(projectRoot: string): string {
    return join(projectRoot, '.kimi-code', 'local.toml');
  }

  private async findProjectRoot(workDir: string): Promise<string> {
    const initial = normalize(workDir);
    let current = initial;

    while (true) {
      if (await this.pathExists(join(current, '.git'))) return current;
      const parent = dirname(current);
      if (parent === current) return initial;
      current = parent;
    }
  }

  private async readProjectLocalToml(
    configPath: string,
  ): Promise<ProjectLocalTomlFile | undefined> {
    let text: string;
    try {
      text = await this.fs.readText(configPath);
    } catch (error: unknown) {
      if (isPathMissing(error)) return undefined;
      throw toStorageIoError(error, { path: configPath, op: 'read' });
    }

    if (text.trim().length === 0) return { raw: {}, parsed: {} };

    let raw: unknown;
    try {
      raw = parseToml(text);
    } catch (error: unknown) {
      throw new StorageError(
        StorageErrors.codes.STORAGE_DECODE_FAILED,
        `Invalid TOML in ${configPath}`,
        {
          details: { path: configPath, format: 'toml' },
          cause: error,
        },
      );
    }

    if (!isPlainObject(raw)) {
      throw new Error2(ErrorCodes.CONFIG_INVALID, `Invalid project local config in ${configPath}`);
    }

    return { raw: cloneRecord(raw), parsed: parseProjectLocalToml(raw) };
  }

  private async resolveAdditionalDirsInternal(
    baseDir: string,
    additionalDirs: readonly string[],
    source: 'session' | 'config',
  ): Promise<string[]> {
    const resolvedDirs: string[] = [];

    for (const additionalDir of normalizeAdditionalDirs(additionalDirs)) {
      const resolvedDir = await this.resolveAdditionalDir(baseDir, additionalDir);
      if (source === 'session') assertSessionDirWithinSandbox(resolvedDir, baseDir, this.bootstrap);
      if (this.hasSameAdditionalDir(resolvedDirs, resolvedDir)) continue;
      resolvedDirs.push(resolvedDir);
    }

    return resolvedDirs;
  }

  private resolveExistingAdditionalDirs(
    projectRoot: string,
    additionalDirs: readonly string[],
  ): string[] {
    const resolvedDirs: string[] = [];

    for (const additionalDir of normalizeAdditionalDirs(additionalDirs)) {
      const resolvedDir = this.resolvePath(projectRoot, additionalDir);
      if (this.hasSameAdditionalDir(resolvedDirs, resolvedDir)) continue;
      resolvedDirs.push(resolvedDir);
    }

    return resolvedDirs;
  }

  private async resolveAdditionalDir(baseDir: string, additionalDir: string): Promise<string> {
    const normalizedInput = normalizeAdditionalDirInput(additionalDir);
    const resolvedDir = this.resolvePath(baseDir, normalizedInput);
    await this.assertDirectory(resolvedDir);
    return resolvedDir;
  }

  private resolvePath(baseDir: string, additionalDir: string): string {
    const expanded = this.expandHome(additionalDir);
    return isAbsolute(expanded) ? normalize(expanded) : resolve(baseDir, expanded);
  }

  private expandHome(value: string): string {
    if (this.homeDir.length === 0 || (value !== '~' && !value.startsWith('~/'))) return value;
    if (value === '~') return this.homeDir;
    return join(this.homeDir, value.slice(2));
  }

  private hasSameAdditionalDir(dirs: readonly string[], target: string): boolean {
    const normalizedTarget = normalize(target);
    const targetKey = process.platform === 'win32' ? normalizedTarget.toLowerCase() : normalizedTarget;
    return dirs.some((dir) => {
      const normalizedDir = normalize(dir);
      return (process.platform === 'win32' ? normalizedDir.toLowerCase() : normalizedDir) === targetKey;
    });
  }

  private async assertDirectory(filePath: string): Promise<void> {
    let stat: Awaited<ReturnType<IHostFileSystem['stat']>>;
    try {
      stat = await this.fs.stat(filePath);
    } catch (error: unknown) {
      if (isPathMissing(error)) {
        throw new Error2(
          ErrorCodes.CONFIG_INVALID,
          `workspace.additional_dir must exist and be a directory: ${filePath}`,
        );
      }
      throw toStorageIoError(error, { path: filePath, op: 'stat' });
    }

    if (!stat.isDirectory) {
      throw new Error2(
        ErrorCodes.CONFIG_INVALID,
        `workspace.additional_dir must exist and be a directory: ${filePath}`,
      );
    }
  }

  private async pathExists(filePath: string): Promise<boolean> {
    try {
      await this.fs.lstat(filePath);
      return true;
    } catch {
      return false;
    }
  }
}

function normalizeAdditionalDirs(additionalDirs: readonly string[]): string[] {
  const seen = new Set<string>();
  const normalizedDirs: string[] = [];

  for (const additionalDir of additionalDirs) {
    const normalized = normalize(additionalDir);
    if (seen.has(normalized)) continue;
    seen.add(normalized);
    normalizedDirs.push(normalized);
  }

  return normalizedDirs;
}

function normalizeAdditionalDirInput(additionalDir: string): string {
  if (typeof additionalDir !== 'string') {
    throw new Error2(
      ErrorCodes.CONFIG_INVALID,
      'workspace.additional_dir must be an array of strings',
    );
  }
  const trimmed = additionalDir.trim();
  if (trimmed.length === 0) {
    throw new Error2(ErrorCodes.CONFIG_INVALID, 'workspace.additional_dir must not be empty');
  }
  return normalize(trimmed);
}

function parseProjectLocalToml(raw: Record<string, unknown>): ProjectLocalToml {
  try {
    return ProjectLocalTomlSchema.parse(raw);
  } catch (error: unknown) {
    if (error instanceof z.ZodError) {
      throw new Error2(ErrorCodes.CONFIG_INVALID, describeProjectLocalValidationError(error), {
        cause: error,
      });
    }
    throw error;
  }
}

function describeProjectLocalValidationError(error: z.ZodError): string {
  const issue = error.issues[0];
  if (issue?.path[0] === 'workspace' && issue.path[1] === 'additional_dir') {
    return 'workspace.additional_dir must be an array of strings';
  }
  if (issue?.path[0] === 'workspace') return 'workspace must be a table';
  return `Invalid project local config: ${error.message}`;
}

function enqueuePermissionWrite<T>(configPath: string, work: () => Promise<T>): Promise<T> {
  const previous = permissionWriteTails.get(configPath) ?? Promise.resolve();
  const run = previous.then(work, work);
  const tail = run.then(
    () => undefined,
    () => undefined,
  );
  permissionWriteTails.set(configPath, tail);
  void tail.finally(() => {
    if (permissionWriteTails.get(configPath) === tail) {
      permissionWriteTails.delete(configPath);
    }
  });
  return run;
}

function readRawPermissionRules(raw: Record<string, unknown> | undefined): unknown[] {
  const permission = raw?.['permission'];
  if (permission === undefined) return [];
  if (!isPlainObject(permission)) {
    throw new Error2(ErrorCodes.CONFIG_INVALID, 'permission must be a table');
  }
  const rules = permission['rules'];
  if (rules === undefined) return [];
  if (!Array.isArray(rules)) {
    throw new Error2(ErrorCodes.CONFIG_INVALID, 'permission.rules must be an array');
  }
  return [...rules];
}

function cloneRecord(value: unknown): Record<string, unknown> {
  if (!isPlainObject(value)) return {};
  return JSON.parse(JSON.stringify(value)) as Record<string, unknown>;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isPathMissing(error: unknown): boolean {
  const code = getErrorCode(unwrapErrorCause(error));
  return (
    code === 'ENOENT' ||
    code === 'ENOTDIR' ||
    code === OsFsErrors.codes.OS_FS_NOT_FOUND ||
    code === OsFsErrors.codes.OS_FS_NOT_DIRECTORY
  );
}

function getErrorCode(error: unknown): unknown {
  if (typeof error !== 'object' || error === null || !('code' in error)) return undefined;
  return (error as { code: unknown }).code;
}

registerScopedService(
  LifecycleScope.App,
  IProjectLocalConfigService,
  FileProjectLocalConfigService,
  ScopeActivation.OnScopeCreated,
  'projectLocalConfig',
);

const POSIX_SYSTEM_DIRS: readonly string[] = [
  '/etc',
  '/usr',
  '/bin',
  '/sbin',
  '/lib',
  '/lib64',
  '/boot',
  '/dev',
  '/proc',
  '/sys',
  '/var',
];

function assertSessionDirWithinSandbox(
  resolvedDir: string,
  baseDir: string,
  bootstrap: IBootstrapService,
): void {
  const target = normalize(resolvedDir);
  const home = normalize(bootstrap.osHomeDir);
  const workspaceRoot = normalize(baseDir);

  const isFilesystemRoot = dirname(target) === target;
  const isHome = target === home;
  const isSystemDir =
    process.platform === 'win32'
      ? isWindowsSystemDir(target) ||
        target === normalize(join(process.env['SystemRoot'] ?? 'C:\\Windows'))
      : POSIX_SYSTEM_DIRS.some((dir) => target === normalize(dir));
  const isWorkspaceAncestor = target !== workspaceRoot && workspaceRoot.startsWith(`${target}/`);

  if (isFilesystemRoot || isHome || isSystemDir || isWorkspaceAncestor) {
    throw new Error2(
      ErrorCodes.CONFIG_INVALID,
      `session additional_dir "${resolvedDir}" is not allowed: it is the filesystem root, the home directory, a system directory, or an ancestor of the workspace`,
    );
  }
}

function isWindowsSystemDir(target: string): boolean {
  const programFiles = process.env['ProgramFiles'];
  const programData = process.env['ProgramData'];
  for (const candidate of [programFiles, programData]) {
    if (candidate === undefined || candidate.length === 0) continue;
    const normalized = normalize(candidate);
    if (target === normalized || target.startsWith(`${normalized}/`)) return true;
  }
  return false;
}
