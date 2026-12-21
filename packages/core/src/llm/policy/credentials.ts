import type { LlmRecovery } from '@moonshot-ai/core/llm/policy/recovery';
import type { LlmCredentialProvider } from '@moonshot-ai/core/llm/request';
import { log } from '@moonshot-ai/core/utils/log';

export async function runWithCredentialRecovery<T>(
  credentialProvider: LlmCredentialProvider | undefined,
  run: () => Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  try {
    return await run();
  } catch (error) {
    if (signal?.aborted === true || credentialProvider?.canRecover?.(error) !== true) throw error;
    log.debug('llm credential recovery: refreshing credential and retrying once');
    credentialProvider.invalidate?.();
    return run();
  }
}

export const credentialRecovery: LlmRecovery = {
  propose: ({ error, appliedRecoveries, endpoint }) => {
    const provider = endpoint?.credentials;
    if (
      provider?.canRecover?.(error) !== true ||
      appliedRecoveries.some((record) => record.strategy === 'credentials')
    ) {
      return undefined;
    }
    return {
      strategy: 'credentials',
      action: 'refresh',
      beforeNextAttempt: () => provider.invalidate?.(),
    };
  },
};
