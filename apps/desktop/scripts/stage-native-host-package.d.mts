export interface NativeHostIdentity {
  version: string;
  channel: 'stable' | 'canary' | 'preview';
  appId: string;
  name: string;
  executable: string;
  scheme: string | null;
  icon: string;
}
export interface NativeHostStageOptions {
  version: string;
  target: string;
  frontend: string;
  backendDir: string;
  webAssetsDir: string;
  nativeHelpersDir?: string;
  windowsBashDir?: string;
  webview2Setup?: string;
  buildNumber?: number;
  outDir: string;
}
export interface NativeHostStage extends NativeHostIdentity {
  target: string;
  output: string;
  payload: string;
  binary: string;
}
export function nativeHostIdentity(version: string): NativeHostIdentity;
export function nativeMacInfoPlist(version: string, buildNumber?: number): string;
export function nativeLinuxDesktopEntry(version: string): string;
export function refreshNativeHostManifest(staged: NativeHostStage): Promise<void>;
export function stageNativeHostPackage(options: NativeHostStageOptions): Promise<NativeHostStage>;
