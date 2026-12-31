import type { z } from 'zod';

import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import type { IDisposable } from '#/_base/di/lifecycle';

export interface KimiCodeClientConfigOptions<T> {
  readonly name: string;
  readonly schema: z.ZodType<T>;
  readonly enabled?: () => boolean;
  readonly workspace?: 'business';
}

export interface KimiCodeClientConfig<T> extends IDisposable {
  get(): Promise<T | undefined>;
}

export interface IKimiCodeClientConfigService {
  readonly _serviceBrand: undefined;

  track<T>(options: KimiCodeClientConfigOptions<T>): KimiCodeClientConfig<T>;
}

export const IKimiCodeClientConfigService: ServiceIdentifier<IKimiCodeClientConfigService> =
  createDecorator<IKimiCodeClientConfigService>('kimiCodeClientConfigService');
