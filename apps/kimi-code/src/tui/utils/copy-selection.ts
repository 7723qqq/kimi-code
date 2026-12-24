import { t } from '#/i18n';
import { copyTextToClipboard } from '#/utils/clipboard/clipboard-text';

import { formatErrorMessage } from './event-payload';

export async function copySelection(text: string): Promise<true | string> {
  try {
    const method = await copyTextToClipboard(text);
    return method === 'native' ? true : t('tui.statusMessages.copiedViaTerminal');
  } catch (error) {
    return formatErrorMessage(error);
  }
}
