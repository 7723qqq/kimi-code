import { type LiveRef, ref } from '#/_base/di/instantiation';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentStateService } from '#/agent/state/agentState';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { LifecycleScope } from '#/app/scopes';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAssociativeMemoryService } from '#/features/associativeMemory/service';
import { resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import { isEdgeModuleEnabledForHost } from '#/features/edgeCoProcessor/edgeLifecycle';
import {
  formatVisionDigestNote,
  requestVisionDigest,
} from '#/features/edgeCoProcessor/visionDigest';
import type { Message } from '#/llm-adapter/contract/message';
import { defineState } from '#/state/state';

import {
  IAgentContextProjectorService,
  MEDIA_DEGRADE_KEEP_RECENT,
  type MediaEvictionPlan,
  type MediaStripSnapshot,
  type ProjectionPolicy,
} from './contextProjector';
import {
  captureMediaStripSnapshot,
  collectEvictedImageUrls,
  countMediaParts,
  degradeLeadingMediaParts,
  stripMediaPartsBySnapshot,
} from './mediaProjection';
import {
  project,
  projectStrict,
  summarizeProjectionRepairs,
  type OnAnomaly,
  type ProjectionAnomaly,
} from './projection';
import { estimateLlmRequestBytes } from './requestSize';

export const contextProjectorLastRepairSignatureKey = defineState<string | null>(
  'contextProjector.lastRepairSignature',
  () => null,
);

export class AgentContextProjectorService implements IAgentContextProjectorService {
  declare readonly _serviceBrand: undefined;

  private readonly digestedImageUrls = new Set<string>();

  constructor(
    @ILogService private readonly log: ILogService,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IAgentStateService private readonly states: IAgentStateService,
    @ref(IBootstrapService) private readonly bootstrap?: LiveRef<IBootstrapService>,
    @ref(IAssociativeMemoryService)
    private readonly associativeMemory?: LiveRef<IAssociativeMemoryService>,
  ) {
    this.states.contributeState(contextProjectorLastRepairSignatureKey);
  }

  private get lastRepairSignature(): string | null {
    return this.states.get(contextProjectorLastRepairSignatureKey);
  }

  private set lastRepairSignature(value: string | null) {
    this.states.set(contextProjectorLastRepairSignatureKey, value);
  }

  project(
    messages: readonly ContextMessage[],
    policy: ProjectionPolicy = {},
  ): readonly Message[] {
    const projected = this.projectWithTrace(
      messages,
      policy.structure === 'strict' ? projectStrict : project,
    );
    const media = policy.media;
    if (media === undefined) return projected;
    if ('degradeCount' in media) return degradeLeadingMediaParts(projected, media.degradeCount);
    return stripMediaPartsBySnapshot(projected, media.strip);
  }

  captureMediaStripSnapshot(messages: readonly ContextMessage[]): MediaStripSnapshot {
    return captureMediaStripSnapshot(this.projectWithTrace(messages, project));
  }

  captureMediaDegradeCount(messages: readonly ContextMessage[]): number {
    const mediaCount = countMediaParts(this.projectWithTrace(messages, project));
    return Math.max(0, mediaCount - MEDIA_DEGRADE_KEEP_RECENT);
  }

  planMediaEviction(
    messages: readonly Message[],
    estimatedBytes: number,
    budgetBytes: number,
  ): MediaEvictionPlan | undefined {
    if (estimatedBytes <= budgetBytes) return undefined;
    const degradeCount = Math.max(0, countMediaParts(messages) - MEDIA_DEGRADE_KEEP_RECENT);
    const evictedUrls = collectEvictedImageUrls(messages, degradeCount);
    if (evictedUrls.length > 0) {
      void this.digestEvictedImages(evictedUrls);
    }
    const degraded = degradeLeadingMediaParts(messages, degradeCount);
    const degradedBytes = estimateLlmRequestBytes(degraded);
    if (degradedBytes <= budgetBytes) {
      return {
        projection: 'media-degraded',
        degradeCount,
        estimatedBytes: degradedBytes,
        evictedMediaCount: countMediaParts(messages) - countMediaParts(degraded),
      };
    }
    const stripped = stripMediaPartsBySnapshot(messages, captureMediaStripSnapshot(messages));
    return {
      projection: 'media-stripped',
      estimatedBytes: estimateLlmRequestBytes(stripped),
      evictedMediaCount: countMediaParts(messages) - countMediaParts(stripped),
    };
  }

  private projectWithTrace(
    messages: readonly ContextMessage[],
    fn: (history: readonly ContextMessage[], onAnomaly?: OnAnomaly) => Message[],
  ): readonly Message[] {
    const anomalies: ProjectionAnomaly[] = [];
    const result = fn(messages, (anomaly) => anomalies.push(anomaly));
    this.reportProjectionRepairs(anomalies);
    return result;
  }

  private reportProjectionRepairs(anomalies: readonly ProjectionAnomaly[]): void {
    const notable = anomalies.filter(
      (anomaly) => !(anomaly.kind === 'tool_result_synthesized' && anomaly.trailing),
    );
    if (notable.length === 0) {
      this.lastRepairSignature = null;
      return;
    }
    const signature = notable
      .map((anomaly) =>
        'toolCallId' in anomaly ? `${anomaly.kind}:${anomaly.toolCallId}` : anomaly.kind,
      )
      .toSorted()
      .join('|');
    if (signature === this.lastRepairSignature) return;
    this.lastRepairSignature = signature;

    const {
      reordered,
      synthesized,
      droppedOrphan,
      duplicateCallsDropped,
      duplicateResultsDropped,
      leadingDropped,
      assistantsMerged,
      whitespaceDropped,
      vacuousDropped,
    } = summarizeProjectionRepairs(notable);
    const toolCallIds = [
      ...new Set(
        notable.flatMap((anomaly) => ('toolCallId' in anomaly ? [anomaly.toolCallId] : [])),
      ),
    ].slice(0, 5);
    this.log.warn('repaired the request to keep it wire-valid', {
      reordered,
      synthesized,
      droppedOrphan,
      duplicateCallsDropped,
      duplicateResultsDropped,
      leadingDropped,
      assistantsMerged,
      whitespaceDropped,
      vacuousDropped,
      toolCallIds,
    });
    this.telemetry.track2('context_projection_repaired', {
      reordered,
      synthesized,
      dropped_orphan: droppedOrphan,
      duplicate_calls_dropped: duplicateCallsDropped,
      duplicate_results_dropped: duplicateResultsDropped,
      leading_dropped: leadingDropped,
      assistants_merged: assistantsMerged,
      whitespace_dropped: whitespaceDropped,
      vacuous_dropped: vacuousDropped,
    });
  }

  private async digestEvictedImages(urls: readonly string[]): Promise<void> {
    if (!isEdgeModuleEnabledForHost('contextProjector')) return;
    const boot = this.bootstrap?.current;
    if (boot === undefined) return;
    const options = resolveEdgeCoProcessorOptions(boot);
    if (options === undefined || (options.mode !== 'sidecar' && options.mode !== 'native')) {
      return;
    }
    for (const url of urls) {
      if (this.digestedImageUrls.has(url)) continue;
      this.digestedImageUrls.add(url);
      if (this.digestedImageUrls.size > 256) {
        const oldest = this.digestedImageUrls.values().next().value;
        if (oldest !== undefined) this.digestedImageUrls.delete(oldest);
      }
      try {
        const digest = await requestVisionDigest(options, url);
        if (digest !== undefined) {
          this.log.info('vision digest captured before media eviction', {
            sha256: digest.sha256,
            cacheHit: digest.cacheHit,
            status: digest.digest.status,
          });
          const memory = this.associativeMemory?.current;
          if (memory !== undefined && digest.digest.summary.trim().length > 0) {
            await memory.writeNote(formatVisionDigestNote(digest), 'project', 'tool');
          }
        }
      } catch (error) {
        this.log.warn('vision digest before media eviction failed', { error });
      }
    }
  }
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentContextProjectorService,
  AgentContextProjectorService,
  ScopeActivation.OnScopeCreated,
  'contextProjector',
);
