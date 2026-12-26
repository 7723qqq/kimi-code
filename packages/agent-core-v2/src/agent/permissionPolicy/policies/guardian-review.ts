import { IAgentGuardianService } from '#/agent/guardian/guardianService';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import type { PermissionPolicy, PermissionPolicyContext, PermissionPolicyResult } from '#/agent/permissionPolicy/types';

export class GuardianReviewPermissionPolicyService implements PermissionPolicy {
  readonly name = 'guardian-review';

  constructor(
    @IAgentPermissionModeService private readonly modeService: IAgentPermissionModeService,
    @IAgentGuardianService private readonly guardian: IAgentGuardianService,
  ) {}

  async evaluate(
    context: PermissionPolicyContext,
  ): Promise<PermissionPolicyResult | undefined> {
    if (this.modeService.mode !== 'yolo') return undefined;
    if (!this.guardian.enabled) return undefined;
    if (!isHighRisk(context)) return undefined;

    const verdict = await this.guardian.review(context);
    switch (verdict.verdict) {
      case 'allow':
        if (verdict.riskLevel === 'low' || verdict.userAuthorization === 'explicit') {
          return { kind: 'approve', reason: { guardian: verdict.rationale } };
        }
        return {
          kind: 'ask',
          reviewable: 'always',
          reason: {
            guardian: `guardian allowed but risk=${verdict.riskLevel}, authorization=${verdict.userAuthorization}: ${verdict.rationale}`,
          },
        };
      case 'deny':
        return {
          kind: 'ask',
          reviewable: 'always',
          reason: { guardian: `denied (${verdict.riskLevel}): ${verdict.rationale}` },
        };
      case 'bypass':
        return {
          kind: 'ask',
          reviewable: 'always',
          reason: { guardian: `review unavailable (${verdict.reason})` },
        };
    }
  }
}

function isHighRisk(context: PermissionPolicyContext): boolean {
  if (context.toolCall.name === 'Bash' || context.toolCall.name === 'PowerShell') return true;
  for (const access of context.execution.accesses ?? []) {
    if (
      access.kind === 'file' &&
      (access.operation === 'write' || access.operation === 'readwrite')
    ) {
      return true;
    }
  }
  return false;
}
