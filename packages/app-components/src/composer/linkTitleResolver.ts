import { getKimiWebApi } from '@moonshot-ai/app-client/client';
import { createLinkTitleResolver } from '@moonshot-ai/app-composer/features/link';

export const resolveComposerLinkTitle = createLinkTitleResolver(async (href) => {
  const metadata = await getKimiWebApi().getUrlMetadata(href);
  return metadata.title;
});
