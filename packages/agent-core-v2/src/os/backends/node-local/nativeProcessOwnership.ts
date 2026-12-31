import { isIP } from 'node:net';
import { isAbsolute } from 'node:path';

export const NATIVE_PROCESS_OWNER_ENV = 'KIMI_DESKTOP_PROCESS_OWNER';
export const NATIVE_OWNED_PROCESS_SWITCH = '--native-owned-process';

export function nativeOwnedSpawn(
  command: readonly string[],
  detached: boolean,
  env: NodeJS.ProcessEnv = process.env,
  platform: NodeJS.Platform = process.platform,
): { cmd: string[]; detached: boolean } {
  const raw = env[NATIVE_PROCESS_OWNER_ENV];
  if (platform === 'win32' || !detached || raw === undefined) {
    return { cmd: [...command], detached };
  }
  const value: unknown = JSON.parse(raw);
  if (typeof value !== 'object' || value === null) throw new Error('Invalid native process owner');
  const owner = value as Record<string, unknown>;
  const { executable, address, token, protocol } = owner;
  if (protocol !== 1 || typeof executable !== 'string' || !isAbsolute(executable)
    || typeof address !== 'string' || typeof token !== 'string' || !/^[a-f0-9]{64}$/u.test(token)) {
    throw new Error('Invalid native process owner identity');
  }
  const endpoint = new URL(`http://${address}`);
  if (isIP(endpoint.hostname) !== 4 || endpoint.hostname !== '127.0.0.1'
    || endpoint.port === '' || endpoint.host !== address || endpoint.pathname !== '/'
    || endpoint.username || endpoint.password || endpoint.search || endpoint.hash) {
    throw new Error('Invalid native process owner loopback address');
  }
  if (command.length === 0) throw new Error('Native owned process requires a command');
  return { cmd: [executable, NATIVE_OWNED_PROCESS_SWITCH, '--', ...command], detached };
}
