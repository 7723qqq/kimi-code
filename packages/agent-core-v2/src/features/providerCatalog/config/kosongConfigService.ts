import { Disposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import { retryBackoffDelays, sleepForRetry } from '#/_base/utils/retry';
import { type ConfigSectionChangedEvent, IConfigService } from '#/app/config/config';
import { describeUnknownError } from '#/app/config/configPure';
import { deepEqual } from '#/app/config/sectionDiff';
import { IModelService, type ModelsSection } from '#/llm-adapter/model/model';
import {
  IProviderService,
  type ProviderRegistriesSection,
  type ProvidersSection,
} from '#/llm-adapter/provider/provider';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';

import {
  DEFAULT_MODEL_SECTION,
  DEFAULT_PROVIDER_SECTION,
  MODELS_SECTION,
  PROVIDER_REGISTRIES_SECTION,
  PROVIDERS_SECTION,
} from './configSection';
import type { IKosongConfigService } from './kosongConfig';

const PERSIST_MAX_ATTEMPTS = 3;

export class KosongConfigService extends Disposable implements IKosongConfigService {
  declare readonly _serviceBrand: undefined;

  readonly ready: Promise<void>;

  private persistChain: Promise<void> = Promise.resolve();

  private readonly retrySleep: (delayMs: number) => Promise<void>;

  constructor(
    @IConfigService private readonly config: IConfigService,
    @IProviderService private readonly providers: IProviderService,
    @IModelService private readonly models: IModelService,
    @IProviderCatalogService private readonly providerCatalog?: IProviderCatalogService,
    @ILogService private readonly log?: ILogService,
    retrySleep: (delayMs: number) => Promise<void> = sleepForRetry,
  ) {
    super();
    this.retrySleep = retrySleep;
    this.ready = this.initialize();
    void this.ready.catch((error) => {
      this.log?.warn('kosong config bridge initialization failed', {
        error: describeUnknownError(error),
      });
    });
  }

  private async initialize(): Promise<void> {
    await this.config.ready;
    const initialRegistries =
      this.config.get<ProviderRegistriesSection>(PROVIDER_REGISTRIES_SECTION) ?? {};
    const initialProviders = this.config.get<ProvidersSection>(PROVIDERS_SECTION) ?? {};
    const initialDefaultProvider = this.config.get<string>(DEFAULT_PROVIDER_SECTION);
    const initialModels = this.config.get<ModelsSection>(MODELS_SECTION) ?? {};
    const initialDefaultModel = this.config.get<string>(DEFAULT_MODEL_SECTION);
    this.providers.loadProviderRegistries?.(initialRegistries);
    this.providers.loadAll(initialProviders, initialDefaultProvider);
    this.models.loadAll(initialModels, initialDefaultModel);
    this.providerCatalog?.loadProviderRegistries(initialRegistries);
    this.providerCatalog?.loadProviderConfigs(initialProviders, initialDefaultProvider);
    this.providerCatalog?.loadModelRecords(initialModels, initialDefaultModel);
    this._register(this.config.onDidSectionChange((e) => this.onConfigSectionChanged(e)));
    this._register(
      this.providers.onDidChangeProviders((e) => {
        if (this.providerCatalog !== undefined) {
          e.waitUntil(this.providerCatalog.replaceProviderConfigs(this.providers.list()));
        }
        if (
          deepEqual(
            this.config.get<ProvidersSection>(PROVIDERS_SECTION) ?? {},
            this.providers.list(),
          )
        ) {
          return;
        }
        e.waitUntil(this.enqueuePersistProviders());
      }),
    );
    this._register(
      this.providers.onDidChangeDefaultProvider((e) => {
        if (this.providerCatalog !== undefined) {
          e.waitUntil(this.providerCatalog.setDefaultProviderId(e.id));
        }
        if (this.config.get<string>(DEFAULT_PROVIDER_SECTION) === e.id) return;
        e.waitUntil(this.enqueuePersistDefaultPointer(DEFAULT_PROVIDER_SECTION, e.id));
      }),
    );
    this._register(
      this.models.onDidChangeModels((e) => {
        if (this.providerCatalog !== undefined) {
          e.waitUntil(this.providerCatalog.replaceModelRecords(this.models.list()));
        }
        if (deepEqual(this.config.get<ModelsSection>(MODELS_SECTION) ?? {}, this.models.list())) {
          return;
        }
        e.waitUntil(this.enqueuePersistModels());
      }),
    );
    this._register(
      this.models.onDidChangeDefaultModel((e) => {
        if (this.providerCatalog !== undefined) {
          e.waitUntil(this.providerCatalog.setDefaultModelId(e.id));
        }
        if (this.config.get<string>(DEFAULT_MODEL_SECTION) === e.id) return;
        e.waitUntil(this.enqueuePersistDefaultPointer(DEFAULT_MODEL_SECTION, e.id));
      }),
    );
  }

  private onConfigSectionChanged(e: ConfigSectionChangedEvent): void {
    switch (e.domain) {
      case PROVIDERS_SECTION:
        this.providers.loadAll(
          (e.value as ProvidersSection | undefined) ?? {},
          this.providers.getDefaultProvider(),
        );
        break;
      case PROVIDER_REGISTRIES_SECTION: {
        const registries = (e.value as ProviderRegistriesSection | undefined) ?? {};
        this.providers.loadProviderRegistries?.(registries);
        this.providerCatalog?.loadProviderRegistries(registries);
        break;
      }
      case MODELS_SECTION:
        this.models.loadAll(
          (e.value as ModelsSection | undefined) ?? {},
          this.models.getDefaultModel(),
        );
        break;
      case DEFAULT_PROVIDER_SECTION:
        void this.providers
          .setDefaultProvider(e.value as string | undefined)
          .catch((error) => this.logPersistFailure(error));
        break;
      case DEFAULT_MODEL_SECTION:
        void this.models
          .setDefaultModel(e.value as string | undefined)
          .catch((error) => this.logPersistFailure(error));
        break;
    }
  }

  private enqueuePersistProviders(): Promise<void> {
    return this.enqueue(async () => {
      const next = this.providers.list();
      if (deepEqual(this.config.get<ProvidersSection>(PROVIDERS_SECTION) ?? {}, next)) return;
      await this.replaceWithRetry(PROVIDERS_SECTION, next);
    });
  }

  private enqueuePersistModels(): Promise<void> {
    return this.enqueue(async () => {
      const next = this.models.list();
      if (deepEqual(this.config.get<ModelsSection>(MODELS_SECTION) ?? {}, next)) return;
      await this.replaceWithRetry(MODELS_SECTION, next);
    });
  }

  private enqueuePersistDefaultPointer(domain: string, value: string | undefined): Promise<void> {
    return this.enqueue(async () => {
      if (this.config.get<string>(domain) === value) return;
      await this.replaceWithRetry(domain, value);
      const effective = this.config.get<string>(domain);
      if (effective === value) return;
      if (domain === DEFAULT_PROVIDER_SECTION) {
        void this.providers
          .setDefaultProvider(effective)
          .catch((error) => this.logPersistFailure(error));
      } else if (domain === DEFAULT_MODEL_SECTION) {
        void this.models.setDefaultModel(effective).catch((error) => this.logPersistFailure(error));
      }
    });
  }

  private async replaceWithRetry(domain: string, value: unknown): Promise<void> {
    const delays = retryBackoffDelays(PERSIST_MAX_ATTEMPTS);
    for (let attempt = 0; ; attempt += 1) {
      try {
        await this.config.replace(domain, value);
        return;
      } catch (error) {
        const delay = delays[attempt];
        if (delay === undefined) throw error;
        await this.retrySleep(delay);
      }
    }
  }

  private enqueue(task: () => Promise<void>): Promise<void> {
    this.persistChain = this.persistChain
      .then(task)
      .catch((error) => this.logPersistFailure(error));
    return this.persistChain;
  }

  private logPersistFailure(error: unknown): void {
    this.log?.warn('kosong config persist failed', { error: describeUnknownError(error) });
  }
}

