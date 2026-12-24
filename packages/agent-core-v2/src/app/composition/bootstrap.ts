import { setLog, type LogArgs, type LogImpl } from '@moonshot-ai/core/utils/log';

import { SyncDescriptor } from '#/_base/di/descriptors';
import type { ServiceIdentifier } from '#/_base/di/instantiation';
import {
  createAppScope,
  getScopedServiceDescriptors,
  registerScopedService,
  ScopeActivation,
  type Scope,
  type ScopeSeed,
} from '#/_base/di/scope';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { ILogService, type ILogger } from '#/_base/log/log';
import { ILogOptions, logSeed, resolveLoggingConfig } from '#/_base/log/logConfig';
import { AppLogService } from '#/_base/log/logService';
import {
  bootstrapSeed,
  resolveBootstrapOptions,
  type BootstrapInput,
  type IBootstrapOptions,
} from '#/app/bootstrap/bootstrap';
import { LifecycleScope } from '#/app/scopes';
import { FileSkillDiscovery } from '#/features/skill/catalog/fileSkillDiscovery';
import { ISkillDiscovery } from '#/features/skill/catalog/skillDiscovery';
import { FileStorageService } from '#/persistence/backends/node-fs/fileStorageService';
import { IFileSystemStorageService } from '#/persistence/interface/storage';

import { createDefaultScopedServices } from './defaultComposition';

export interface BootstrapResult {
  readonly app: Scope;
}

export function bootstrap(input: BootstrapInput, extraSeeds: ScopeSeed = []): BootstrapResult {
  const options = resolveBootstrapOptions(input);
  ensureAppLogServiceRegistered();
  const app = createAppScope({
    servicesByScope: createDefaultScopedServices(options),
    seeds: [
      ...bootstrapSeed(input),
      ...storageSeed(options),
      ...skillSeed(),
      ...defaultLogSeed(options, extraSeeds),
      ...extraSeeds,
    ],
  });
  let logger: ILogger;
  try {
    logger = app.accessor.get(ILogService);
  } catch (error) {
    app.dispose();
    throw error;
  }
  const previous = setLog(coreLogImpl(logger));
  app.ledger.register(() => {
    setLog(previous);
  }, 'core-log');
  return { app };
}

function ensureAppLogServiceRegistered(): void {
  const registered = getScopedServiceDescriptors(LifecycleScope.App).some(
    (entry) => entry.id === (ILogService as ServiceIdentifier<unknown>),
  );
  if (registered) return;
  registerScopedService(
    LifecycleScope.App,
    ILogService,
    AppLogService,
    ScopeActivation.OnScopeCreated,
    'log',
  );
}

function defaultLogSeed(options: IBootstrapOptions, extraSeeds: ScopeSeed): ScopeSeed {
  const provided = extraSeeds.some(([id]) => id === (ILogOptions as ServiceIdentifier<unknown>));
  if (provided) return [];
  return logSeed(resolveLoggingConfig({ homeDir: options.homeDir, env: options.env }));
}

function coreLogImpl(logger: ILogger): LogImpl {
  const forward = (level: 'debug' | 'info' | 'warn' | 'error', args: LogArgs): void => {
    try {
      if (args.length === 1) logger[level](args[0]);
      else logger[level](args[1], args[0]);
    } catch (error) {
      onUnexpectedError(error);
    }
  };
  return {
    debug: (...args) => {
      forward('debug', args);
    },
    info: (...args) => {
      forward('info', args);
    },
    warn: (...args) => {
      forward('warn', args);
    },
    error: (...args) => {
      forward('error', args);
    },
  };
}

function storageSeed(options: IBootstrapOptions): ScopeSeed {
  const file = (): SyncDescriptor<IFileSystemStorageService> =>
    new SyncDescriptor(FileStorageService, [options.homeDir, 0o700, 0o600]);
  return [[IFileSystemStorageService as ServiceIdentifier<unknown>, file()]];
}

function skillSeed(): ScopeSeed {
  return [
    [
      ISkillDiscovery as ServiceIdentifier<unknown>,
      new SyncDescriptor(FileSkillDiscovery, []),
    ],
  ];
}
