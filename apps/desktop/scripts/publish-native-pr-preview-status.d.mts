export interface NativePreviewIntegrityStatus {
  state: 'success';
  context: string;
  description: string;
  target_url: string;
}
export function nativePreviewIntegrityStatuses(directory: string, commitSha: string, headRepo: string): Promise<NativePreviewIntegrityStatus[]>;
