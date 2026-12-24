import { getClientApi, initClientApi, resetClientApi } from './api';
import { resetObservationScopes } from './observationScope';

import type { HostRoutingControls, KimiWebApi } from '@moonshot-ai/app-core/api';
import type { Translator } from '@moonshot-ai/app-core/contracts';

export interface KimiClientDeps {
  api?: () => KimiWebApi;
  t: Translator;
  locale?: () => string;
}

const defaultDeps: KimiClientDeps = {
  t: (key) => key,
  locale: () => 'en',
};

const cell = ((globalThis as { __kimiAppClientDeps?: { current: KimiClientDeps } }).__kimiAppClientDeps ??= {
  current: defaultDeps,
});

export function setKimiClientDeps(deps: KimiClientDeps): void {
  resetObservationScopes();
  cell.current = deps;
  if (deps.api !== undefined) initClientApi(deps.api());
}

export function resetKimiClientDeps(): void {
  resetObservationScopes();
  resetClientApi();
  cell.current = defaultDeps;
}

const lazyApi = new Proxy<KimiWebApi>({} as KimiWebApi, {
  get(_target, prop) {
    const api = (cell.current.api ?? getClientApi)() as unknown as Record<PropertyKey, unknown>;
    return api[prop];
  },
});

export function hasKimiClientApiDeps(): boolean {
  return cell.current.api !== undefined;
}

export function getKimiWebApi(): KimiWebApi {
  return lazyApi;
}

function hostRouting(): Partial<HostRoutingControls> {
  if (cell.current.api === undefined) {
    return getClientApi() as Partial<HostRoutingControls>;
  }
  return (cell.current.api() as Partial<HostRoutingControls> | undefined) ?? {};
}

export function getDeviceApi(hostId: string | undefined): KimiWebApi {
  const deviceApi = hostRouting().deviceApi;
  if (deviceApi !== undefined) return deviceApi(hostId);
  if (hostId === undefined) return getKimiWebApi();
  throw new Error(`SSH host "${hostId}" is unavailable without host routing`);
}

export function t(key: string, params?: Record<string, unknown>): string {
  return cell.current.t(key, params);
}

export function clientLocale(): string {
  return cell.current.locale?.() ?? 'en';
}
