import type { FsBrowseResult } from '@moonshot-ai/app-core/api';
import { logWarn, resolveLocalPath } from '@moonshot-ai/app-core/lib';
import { getDeviceApi } from '../client/deps';

export function useDeviceFs() {
  function browseFs(path: string | undefined, signal?: AbortSignal, hostId?: string): Promise<FsBrowseResult> {
    if (hostId !== undefined) return getDeviceApi(hostId).browseFs(path, signal);
    return getDeviceApi(hostId).browseFs(path, signal).catch(() => ({ path: '', parent: null, entries: [] }));
  }

  async function searchFs(root: string, query: string, signal: AbortSignal, hostId?: string): Promise<{ path: string; label: string }[]> {
    const result = await getDeviceApi(hostId).suggestFilesAtRoots([root], { query, limit: 150, showHidden: true }, { signal });
    return result.items
      .filter((item) => item.kind === 'directory')
      .map((item) => ({ path: resolveLocalPath(root, item.path), label: item.path }));
  }

  async function getFsHome(hostId?: string): Promise<{ home: string; recentRoots: string[] }> {
    try {
      return await getDeviceApi(hostId).getFsHome();
    } catch {
      return { home: '', recentRoots: [] };
    }
  }

  function mkdirFs(path: string, hostId?: string): Promise<{ path: string }> {
    return getDeviceApi(hostId).mkdirFs(path);
  }

  async function fetchWorkspaceProjectConfigDirs(root: string, hostId?: string): Promise<string[] | undefined> {
    try {
      return await getDeviceApi(hostId).getWorkspaceProjectConfigDirs(root);
    } catch (error) {
      logWarn('[kimi-code] getWorkspaceProjectConfigDirs failed for', root, error);
      return undefined;
    }
  }

  return {
    browseFs,
    searchFs,
    getFsHome,
    mkdirFs,
    fetchWorkspaceProjectConfigDirs,
  };
}
