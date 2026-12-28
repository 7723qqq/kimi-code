import { session } from 'electron';

import {
  createPacFeedbackProxyResolver,
  FeedbackProxyResolutionError,
  proxyChainFromPacResult,
  type PacResolvingFeedbackProxyResolver,
} from '../../shared/feedback-proxy';

export { FeedbackProxyResolutionError, proxyChainFromPacResult };
export type DesktopFeedbackProxyResolver = PacResolvingFeedbackProxyResolver;

export function createDesktopFeedbackProxyResolver(
  resolveProxy: (url: string) => Promise<string> = (url) => session.defaultSession.resolveProxy(url),
): DesktopFeedbackProxyResolver {
  return createPacFeedbackProxyResolver(resolveProxy);
}
