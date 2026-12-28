import { Disposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { onCoreTurnLifecycle } from '#/agent/loop/coreLoopEvent';
import type { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IEventBus } from '#/app/event/eventBus';
import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
import { resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import { isEdgeModuleEnabledForHost } from '#/features/edgeCoProcessor/edgeLifecycle';
import type { EdgeCoProcessorOptions } from '#/features/edgeCoProcessor/types';

import { IAgentKnowledgeService } from './knowledge';

export const LEARNED_CONFIDENCE = 0.4;
const EDGE_LEARN_MIN_CONFIDENCE = 0.7;
const MAX_IN_FLIGHT_LEARN = 16;

const KNOWLEDGE_EXTRACT_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    title: { type: 'string' },
    category: { type: 'string', enum: ['coding-style', 'pitfall', 'architecture', 'workflow'] },
    content: { type: 'string' },
    tags: { type: 'array', items: { type: 'string' } },
    sourceRefs: { type: 'array', items: { type: 'string' } },
  },
  required: ['title', 'category', 'content', 'tags', 'sourceRefs'],
  additionalProperties: false,
};

const CORRECTION_PATTERNS = [
  /不对[，,]?应该/,
  /错了[，,]?是/,
  /不是.*而是/,
  /应该用.*不是/,
  /用\s*\S+\s*不要用/,
  /别用.*用/,
  /must use|should use|don't use|do not use/i,
  /规范是|标准是|约定是/,
  /记住[：:]/,
  /以后.*要/,
];

export class KnowledgeLearner extends Disposable {
  private readonly inFlightTexts = new Set<string>();

  constructor(
    @IAgentKnowledgeService private readonly knowledge: IAgentKnowledgeService,
    @IEventBus private readonly eventBus: IEventBus,
    @IAgentContextMemoryService private readonly contextMemory: IAgentContextMemoryService,
    @ILogService private readonly log: ILogService,
    private readonly bootstrap?: IBootstrapService,
  ) {
    super();
    this._register(onCoreTurnLifecycle(this.eventBus, { onEnded: () => this.onTurnEnded() }));
  }

  private onTurnEnded(): void {
    const history = this.contextMemory.get();

    for (let i = history.length - 1; i >= Math.max(0, history.length - 5); i--) {
      const msg = history[i];
      if (msg?.role !== 'user') continue;
      if (msg.origin !== undefined && msg.origin.kind !== 'user') continue;

      for (const part of msg.content ?? []) {
        if (!('text' in part) || !part.text) continue;
        const text = part.text;

        for (const pattern of CORRECTION_PATTERNS) {
          if (pattern.test(text)) {
            const edgeOpts =
              this.bootstrap === undefined || !isEdgeModuleEnabledForHost('knowledgeLearner')
                ? undefined
                : resolveEdgeCoProcessorOptions(this.bootstrap);
            if (edgeOpts !== undefined) {
              void this.learnWithEdge(edgeOpts, text);
            } else {
              this.learnFromCorrection(text);
            }
            return;
          }
        }
      }
    }
  }

  private async learnWithEdge(edgeOpts: EdgeCoProcessorOptions, text: string): Promise<void> {
    if (this.inFlightTexts.has(text) || this.inFlightTexts.size >= MAX_IN_FLIGHT_LEARN) return;
    this.inFlightTexts.add(text);
    try {
      const client = createHttpEdgeCoProcessorClient(edgeOpts);
      const [gate] = await client.decide('memory', text.slice(0, 1200), [
        {
          kind: 'noul',
          id: 'durable_correction',
          prompt:
            'Is this message a durable engineering rule, coding convention, or explicit technical correction worth remembering across sessions?',
        },
      ]);
      if (gate !== undefined && gate.selected === 0 && gate.confidence >= EDGE_LEARN_MIN_CONFIDENCE) {
        return;
      }
      const extracted = await client.editShort<{
        readonly title?: unknown;
        readonly category?: unknown;
        readonly content?: unknown;
        readonly tags?: unknown;
      }>(
        'memory',
        {
          system:
            'Extract one durable engineering knowledge rule from the user correction. Keep it concise, grounded in the message, and return JSON only.',
          state: text.slice(0, 1200),
          prompt: 'Allowed sourceRefs: ["user_turn"]. Return JSON only.',
          schema: KNOWLEDGE_EXTRACT_SCHEMA,
          schemaName: 'knowledge_entry',
          allowedSourceRefs: ['user_turn'],
          maxTokens: 160,
          temperature: 0,
        },
        (raw) => (typeof raw === 'object' && raw !== null ? (raw as Record<string, unknown>) : {}),
      );
      if (extracted.verifiedSourceRefs.length === 0) return;
      const title =
        typeof extracted.value.title === 'string'
          ? extracted.value.title.replaceAll(/[\n\r]/g, ' ').trim().slice(0, 60)
          : '';
      const content =
        typeof extracted.value.content === 'string' ? extracted.value.content.trim() : '';
      const rawCat = extracted.value.category;
      const category: 'coding-style' | 'pitfall' | 'architecture' | 'workflow' =
        rawCat === 'coding-style' ||
        rawCat === 'architecture' ||
        rawCat === 'workflow' ||
        rawCat === 'pitfall'
          ? rawCat
          : 'pitfall';
      const tags = Array.isArray(extracted.value.tags)
        ? extracted.value.tags.filter((item): item is string => typeof item === 'string').slice(0, 6)
        : [];
      if (title.length < 5 || content.length < 5) {
        this.learnFromCorrection(text);
        return;
      }
      const entry = this.knowledge.add({
        title,
        category,
        content,
        tags,
        source: 'ai-learned',
        confidence: LEARNED_CONFIDENCE,
      });
      if (entry) {
        this.log.info('knowledge learned from a user correction via edge', {
          id: entry.id,
          category: entry.category,
          title: entry.title,
        });
      }
    } catch (error) {
      this.log.warn('knowledge edge extraction failed; falling back to regex learner', { error });
      this.learnFromCorrection(text);
    } finally {
      this.inFlightTexts.delete(text);
    }
  }

  private learnFromCorrection(text: string): void {
    const title = text
      .slice(0, 60)
      .replaceAll(/[\n\r]/g, ' ')
      .trim();
    if (title.length < 5) return;

    let category: 'coding-style' | 'pitfall' | 'architecture' | 'workflow' = 'pitfall';
    if (/import|命名|格式|style|naming/i.test(text)) category = 'coding-style';
    if (/架构|设计|依赖|architecture/i.test(text)) category = 'architecture';
    if (/流程|提交|commit|push|workflow/i.test(text)) category = 'workflow';

    const tags: string[] = [];
    if (/typescript|\.ts/i.test(text)) tags.push('typescript');
    if (/rust|\.rs/i.test(text)) tags.push('rust');
    if (/import/i.test(text)) tags.push('import');
    if (/git|commit|push/i.test(text)) tags.push('git');

    const entry = this.knowledge.add({
      title,
      category,
      content: text,
      tags,
      source: 'ai-learned',
      confidence: LEARNED_CONFIDENCE,
    });

    if (entry) {
      this.log.info('knowledge learned from a user correction', {
        id: entry.id,
        category: entry.category,
        title: entry.title,
      });
    } else {
      this.log.warn('knowledge learn failed; the correction was not stored', {
        title,
        category,
      });
    }
  }
}
