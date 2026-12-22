import type { LlmRecovery, LlmRecoveryRecord } from '@moonshot-ai/core/llm/policy/recovery';
import type { LlmResolver } from '@moonshot-ai/core/llm/policy/resolver';
import {
  projectMessages,
  projectMessagesStrict,
  type StructureRepairOptions,
} from '@moonshot-ai/core/llm/protocol/rules/structure';
import type { LlmRequest } from '@moonshot-ai/core/llm/request';
import type { LlmNoticeInput, LlmNoticeSink } from '@moonshot-ai/core/llm/response';

export const STRUCTURE_RECOVERY_STRATEGY = 'structure';

export interface StructurePolicyOptions extends StructureRepairOptions {
  readonly onRepair?: (notices: readonly LlmNoticeInput[]) => void;
}

export function hasStrictStructureRecovery(
  recoveries: readonly LlmRecoveryRecord[],
): boolean {
  return recoveries.some(
    (recovery) =>
      recovery.strategy === STRUCTURE_RECOVERY_STRATEGY && recovery.action === 'strict',
  );
}

function projectRequest(
  request: LlmRequest,
  strict: boolean,
  options: StructurePolicyOptions,
): LlmRequest {
  const kind = request.attributes?.kind;
  const allowCompact = kind === undefined || kind === 'loop';
  const effectiveOptions =
    allowCompact || options.compact === undefined ? options : { ...options, compact: undefined };
  const project = strict ? projectMessagesStrict : projectMessages;
  if (effectiveOptions.onRepair === undefined) {
    return {
      ...request,
      content: {
        ...request.content,
        messages: project(request.content.messages, effectiveOptions),
      },
    };
  }
  const notices: LlmNoticeInput[] = [];
  const report: LlmNoticeSink = (notice) => {
    notices.push(notice);
    effectiveOptions.report?.(notice);
  };
  const messages = project(request.content.messages, { ...effectiveOptions, report });
  effectiveOptions.onRepair(notices);
  return {
    ...request,
    content: { ...request.content, messages },
  };
}

export function createStructureResolver(options: StructurePolicyOptions = {}): LlmResolver {
  return {
    id: 'structure',
    resolve: (request, control) =>
      hasStrictStructureRecovery(control.appliedRecoveries)
        ? Promise.resolve(request)
        : Promise.resolve(projectRequest(request, false, options)),
  };
}

export function createStructureRecovery(options: StructurePolicyOptions = {}): LlmRecovery {
  return {
    propose: ({ error, request: recoveryRequest, appliedRecoveries }) => {
      if (error.kind !== 'request_structure') return;
      if (hasStrictStructureRecovery(appliedRecoveries)) return;
      return {
        strategy: STRUCTURE_RECOVERY_STRATEGY,
        action: 'strict',
        rewrite: (request) =>
          projectRequest(
            {
              ...request,
              content: { ...request.content, messages: recoveryRequest.content.messages },
            },
            true,
            options,
          ),
      };
    },
  };
}
