import type { KimiRegion } from '#/features/serviceRegion/profile';

import type { FetchLike } from '#/_base/utils/fetchLike';
import type { IPluginMarketplaceService } from '#/features/plugin/app/marketplaceService';
import type { IPluginService } from '#/features/plugin/app/plugin';
import type { IHostProcessService } from '#/os/interface/hostProcess';

export interface CapabilityEntryContext {
  readonly platform: NodeJS.Platform;
  readonly arch: string;
  readonly kimiHomeDir: string;
  readonly userHomeDir: string;
  readonly plugins: IPluginService;
  readonly marketplace: IPluginMarketplaceService;
  readonly hostProcess: IHostProcessService;
  readonly fetchImpl?: FetchLike;
  readonly applicationsDir?: string;
  readonly webbridgeBaseUrl?: string;
  readonly detectProbeTimeoutMs?: number;
  readonly commandTimeoutMs?: number;
  readonly processStopSettleMs?: number;
  readonly serviceStartSettleMs?: number;
  readonly resolveRegion?: () => KimiRegion | Promise<KimiRegion>;
}
