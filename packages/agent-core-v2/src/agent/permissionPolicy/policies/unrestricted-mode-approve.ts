import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import type { PermissionPolicy, PermissionPolicyResult } from '#/agent/permissionPolicy/types';

export class UnrestrictedModeApprovePermissionPolicyService implements PermissionPolicy {
  readonly name = 'unrestricted-mode-approve';

  constructor(
    @IAgentPermissionModeService private readonly modeService: IAgentPermissionModeService,
  ) {}

  evaluate(): PermissionPolicyResult | undefined {
    return this.modeService.mode === 'unrestricted' ? { kind: 'approve' } : undefined;
  }
}
