import { Feature } from '#/features/feature';
import { registerFeature } from '#/features/featureRegistry';

import { IRunCodeTool } from './codeGraph';
import { RunCodeTool } from './runCodeTool';

export class CodeGraphFeature extends Feature {
  static override readonly name = 'codeGraph';

  constructor() {
    super();
    this.contributeTool(IRunCodeTool, RunCodeTool, { name: 'run_code', domain: 'codeGraph' });
  }
}

registerFeature(CodeGraphFeature);
