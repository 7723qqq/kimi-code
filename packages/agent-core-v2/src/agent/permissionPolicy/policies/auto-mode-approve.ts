import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import type {
  PermissionPolicy,
  PermissionPolicyContext,
  PermissionPolicyEvaluationState,
  PermissionPolicyResult,
} from '#/agent/permissionPolicy/types';

export class AutoModeApprovePermissionPolicyService implements PermissionPolicy {
  readonly name = 'auto-mode-approve';

  constructor(
    @IAgentPermissionModeService private readonly modeService: IAgentPermissionModeService,
  ) {}

  evaluate(
    context: PermissionPolicyContext,
    state?: PermissionPolicyEvaluationState,
  ): PermissionPolicyResult | undefined {
    void context;
    return (state?.mode ?? this.modeService.mode) === 'auto'
      ? { kind: 'approve', unconditional: true }
      : undefined;
  }
}
