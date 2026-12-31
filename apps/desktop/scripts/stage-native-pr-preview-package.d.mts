export interface NativePreviewFile {
  path: string;
  sha256: string;
  size: number;
  executable: boolean;
}
export interface NativePreviewManifest {
  schemaVersion: 1;
  runtime: 'gpui';
  launcherProtocol: 1;
  repo: string;
  headRepo: string;
  pr: number;
  commitSha: string;
  branch: string;
  title: string | null;
  builtAt: string;
  desktopVersion: string;
  target: string;
  frontend: string;
  backend: string;
  resources: string;
  webAssets: string;
  files: NativePreviewFile[];
}
export interface NativePreviewStageOptions {
  target: string;
  frontend: string;
  backendDir: string;
  assetsDir: string;
  webAssetsDir: string;
  nativeHelpersDir?: string;
  outDir: string;
  pr: number;
  commitSha: string;
  branch: string;
  headRepo: string;
  title?: string;
  builtAt?: string;
}
export interface NativePreviewExpectedIdentity {
  target: string;
  pr: number;
  commitSha: string;
  manifestSha256: string;
}
export function inventory(root: string): Promise<{ path: string; absolute: string; size: number; mode: number }[]>;
export const nativePreviewTargets: string[];
export function nativePreviewPackageName(target: string): string;
export function nativePreviewPackageUrl(target: string, sha: string): string;
export function assertNativePreviewPath(value: string): string;
export function hashNativePreviewFile(path: string): Promise<string>;
export function verifyNativePreviewMachine(path: string, target: string): Promise<void>;
export function verifyNativeWebAssets(root: string, files: { path: string }[]): Promise<string[]>;
export function stageNativePrPreviewPackage(options: NativePreviewStageOptions): Promise<{
  outDir: string;
  manifest: NativePreviewManifest;
  manifestSha256: string;
  packageUrl: string;
}>;
export function verifyNativePrPreviewPackage(directory: string, expected: NativePreviewExpectedIdentity): Promise<NativePreviewManifest>;
