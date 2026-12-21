import { llmStatusErrorMessage } from '@moonshot-ai/core/llm/response';

import type { LlmRecovery } from '@moonshot-ai/core/llm/policy/recovery';
import { resetLlmConnections } from '@moonshot-ai/core/llm/transport/headers-timeout';
import { log } from '@moonshot-ai/core/utils/log';

export const TRANSPORT_RECOVERY_ID = 'transport';

export const transportRecovery: LlmRecovery = {
  propose: ({ error, appliedRecoveries, warmTransportReset }) => {
    if (warmTransportReset !== true) return;
    const status = llmStatusErrorMessage(error)?.statusCode;
    if (status !== 403 && status !== 407) return;
    if (appliedRecoveries.some((record) => record.strategy === TRANSPORT_RECOVERY_ID)) {
      return;
    }
    return {
      strategy: TRANSPORT_RECOVERY_ID,
      action: 'reconnect',
      beforeNextAttempt: () => {
        log.debug({ status }, 'llm transport recovery: resetting connection pool and retrying once');
        resetLlmConnections();
      },
    };
  },
};
