import { filesStore } from '../stores/files';

export function useWorkspaceFiles() {
  return filesStore();
}
