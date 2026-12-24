import { IAgentProfileService } from '#/agent/profile/profile';
import { LifecycleScope } from '#/app/scopes';
import { Feature } from '#/features/feature';
import { registerFeature } from '#/features/featureRegistry';

import { IWebFetchService } from './app/web';
import { IWebSearchProviderService } from './app/webSearch/webSearch';
import { WebSearchProviderService } from './app/webSearch/webSearchService';
import { WebFetchService } from './app/webService';
import { IFetchURLTool } from './tools/fetch-url/fetch-url';
import { FetchURLTool } from './tools/fetch-url/fetchUrlTool';
import { IWebSearchTool } from './tools/web-search/web-search';
import { WebSearchTool } from './tools/web-search/webSearchTool';

export class WebFeature extends Feature {
  static override readonly name = 'web';

  constructor() {
    super();
    this.contributeService(LifecycleScope.App, IWebFetchService, WebFetchService);
    this.contributeService(LifecycleScope.App, IWebSearchProviderService, WebSearchProviderService);
    this.contributeTool(IFetchURLTool, FetchURLTool, { name: 'FetchURL', domain: 'web' });
    this.contributeTool(IWebSearchTool, WebSearchTool, {
      name: 'WebSearch',
      domain: 'auth',
      disclosure: 'inline',
      when: (accessor) =>
        accessor
          .get(IWebSearchProviderService)
          .hasWebSearchProvider(accessor.get(IAgentProfileService).getModel()),
    });
  }
}

registerFeature(WebFeature);
