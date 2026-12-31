import type { ClientConfigRequestResult } from '@moonshot-ai/kimi-code-account';
import type { z } from 'zod';

import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import type { IDisposable } from '#/_base/di/lifecycle';
import type { Event } from '#/_base/event';

export const CLIENT_CONFIG_MIN_REFRESH_INTERVAL_MS = 5 * 60_000;

export interface KimiCodeClientConfigOptions<T> {
  readonly name: string;
  readonly minRefreshIntervalMs?: number;
  readonly schema: z.ZodType<T>;
  readonly enabled?: () => boolean;
  readonly workspace?: 'business';
}

export interface KimiCodeClientConfigSnapshot<T> {
  readonly identityKey: string;
  readonly config: T;
}

export interface KimiCodeClientConfig<T> extends IDisposable {
  readonly ready: Promise<void>;
  readonly onDidChange: Event<void>;
  get(): Promise<T | undefined>;
  peek(): KimiCodeClientConfigSnapshot<T> | undefined;
  refreshInBackground(): void;
}

export interface IKimiCodeClientConfigService {
  readonly _serviceBrand: undefined;

  fetch(names: readonly string[]): Promise<ClientConfigRequestResult>;

  track<T>(options: KimiCodeClientConfigOptions<T>): KimiCodeClientConfig<T>;
}

export const IKimiCodeClientConfigService: ServiceIdentifier<IKimiCodeClientConfigService> =
  createDecorator<IKimiCodeClientConfigService>('kimiCodeClientConfigService');
