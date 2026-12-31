import type { NativeHostStage } from './stage-native-host-package.mjs';
export const nativeHostRustTargets: Record<string, string>;
export interface NativeHostPackageOptions {
  version: string;
  target: string;
  outDir: string;
  rustTarget?: string;
  frontend?: string;
  backendDir?: string;
  webAssetsDir?: string;
  webview2Setup?: string;
  buildNumber?: number;
  skipBuild?: boolean;
  stageOnly?: boolean;
  unsigned?: boolean;
  makensis?: string;
}
export function packageNativeHost(options: NativeHostPackageOptions): Promise<NativeHostStage>;
export function createNativeUninstaller(staged: NativeHostStage, options: { outDir: string; makensis?: string }): Promise<void>;
export function createNativeInstallers(staged: NativeHostStage, options: { outDir: string; unsigned?: boolean; makensis?: string }): Promise<void>;
export function writeNativeHostUpdateMetadata(staged: NativeHostStage, outDir: string): Promise<{ url: string; sha512: string; size: number }[]>;
