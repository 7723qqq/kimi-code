import type { HostRoutingControls, KimiWebApi } from '@moonshot-ai/app-core/api';
import { resetObservationScopes } from './observationScope';

type ClientApiCell = { current: KimiWebApi | null };

const clientApiCell = ((globalThis as { __kimiAppClientApi?: ClientApiCell })
  .__kimiAppClientApi ??= { current: null });

export function initClientApi(api: KimiWebApi): void {
  clientApiCell.current = api;
}

export function resetClientApi(): void {
  resetObservationScopes();
  clientApiCell.current = null;
}

export function getClientApi(): KimiWebApi {
  if (clientApiCell.current === null) {
    throw new Error('[@moonshot-ai/app-client] client api not initialized — call initClientApi() at app bootstrap');
  }
  return clientApiCell.current;
}

export function getDeviceApi(hostId: string | undefined): KimiWebApi {
  const api = getClientApi() as KimiWebApi & Partial<HostRoutingControls>;
  if (api.deviceApi !== undefined) return api.deviceApi(hostId);
  if (hostId === undefined) return api;
  throw new Error(`SSH host "${hostId}" is unavailable without host routing`);
}
