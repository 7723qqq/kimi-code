/* oxlint-disable typescript-eslint/no-unsafe-declaration-merging -- Event2 class+payload-interface declaration merging is the sanctioned event-declaration idiom. */
import { randomUUID } from 'node:crypto';

import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { Service } from '#/_base/di/service';
import { abortable, isUserCancellation } from '#/_base/utils/abort';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import type {
  ApprovalResponse,
  PermissionPolicyResolution,
  PermissionPolicyResult,
} from '#/agent/permissionPolicy/types';
import { IAgentPermissionRulesService } from '#/agent/permissionRules/permissionRules';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { denyToolExecution } from '#/agent/toolExecutor/beforeToolExecuteEvent';
import type {
  BeforeExecuteDecision,
  ResolvedToolExecutionHookContext,
} from '#/agent/toolExecutor/toolHooks';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { AgentEvent2 } from '#/app/event/event2';
import { LifecycleScope } from '#/app/scopes';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import type { ApprovalResult } from '#/features/interaction/approval';
import { interactions } from '#/human/interaction/facade';
import {
  INTERACTION_TAG_AGENT_ID,
  INTERACTION_TAG_SESSION_ID,
  INTERACTION_TAG_TOOL_CALL_ID,
  INTERACTION_TAG_TURN_ID,
  type InteractionTags,
} from '#/human/interaction/interaction';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { IEventDispatcher } from '#/state/eventDispatcher';
import type { ApprovalPolicyReason, ToolInputDisplay } from '#/tool/toolInputDisplay';

import { IAgentToolApprovalService } from './toolApproval';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';

export interface PermissionApprovalRequestedPayload {
  readonly id?: string;
  readonly sessionId?: string;
  readonly agentId: string;
  readonly turnId: number;
  readonly toolCallId: string;
  readonly toolName: string;
  readonly action: string;
  readonly display: ToolInputDisplay;
  readonly toolInput: unknown;
}

export class PermissionApprovalRequested extends AgentEvent2<PermissionApprovalRequestedPayload> {
  static override readonly type = 'permission.approval.requested';
  static override readonly observable = true;
}
export interface PermissionApprovalRequested extends PermissionApprovalRequestedPayload {}

export interface PermissionApprovalResolvedPayload extends PermissionApprovalRequestedPayload {
  readonly decision: 'approved' | 'rejected' | 'cancelled' | 'error';
  readonly scope?: 'session';
  readonly feedback?: string;
  readonly selectedLabel?: string;
  readonly error?: string;
}

export class PermissionApprovalResolved extends AgentEvent2<PermissionApprovalResolvedPayload> {
  static override readonly type = 'permission.approval.resolved';
  static override readonly observable = true;
}
export interface PermissionApprovalResolved extends PermissionApprovalResolvedPayload {}

export class AgentToolApprovalService extends Service implements IAgentToolApprovalService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
    @IAgentPermissionModeService private readonly modeService: IAgentPermissionModeService,
    @IAgentPermissionRulesService private readonly rulesService: IAgentPermissionRulesService,
    @ISessionContext private readonly session: ISessionContext,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IBootstrapService private readonly bootstrap: IBootstrapService,
  ) {
    super();
  }

  async resolvePermissionResolution(
    result: PermissionPolicyResolution,
    context: ResolvedToolExecutionHookContext,
    origin: string,
  ): Promise<BeforeExecuteDecision | undefined> {
    switch (result.kind) {
      case 'approve':
        return result.executionMetadata === undefined
          ? undefined
          : { executionMetadata: result.executionMetadata };
      case 'deny':
        return {
          veto: denyToolExecution(
            this.formatDenyMessage(
              result.message ?? `Tool "${context.toolCall.name}" was denied by permission policy.`,
            ),
          ),
        };
      case 'ask':
        return this.requestToolApproval(context, result, origin);
      case 'result':
        return { veto: result.result };
    }
  }

  async requestToolApproval(
    context: ResolvedToolExecutionHookContext,
    result: Extract<PermissionPolicyResult, { kind: 'ask' }>,
    origin: string,
  ): Promise<BeforeExecuteDecision | undefined> {
    const name = context.toolCall.name;
    if (this.bootstrap.args.nonInteractive === true) {
      const detail =
        result.reason === undefined ? '' : ` (reason: ${JSON.stringify(result.reason)})`;
      return this.resolvePermissionResolution(
        result.resolveNonInteractive?.() ?? {
          kind: 'deny',
          message: `Tool "${name}" needs approval${detail}, but nobody can approve it in a non-interactive run.`,
        },
        context,
        origin,
      );
    }
    const action = context.execution.description ?? `Approve ${name}`;
    const baseDisplay =
      context.execution.display ??
      ({
        kind: 'generic',
        summary: action,
        detail: context.args,
      } as ToolInputDisplay);
    const approvalReason = toApprovalPolicyReason(origin, result.reason);
    const display: ToolInputDisplay =
      baseDisplay.kind === 'command'
        ? { ...baseDisplay, approvalReason }
        : baseDisplay;
    const approvalRequest = {
      id: `approval_${randomUUID()}`,
      sessionId: this.session.sessionId,
      agentId: this.scopeContext.agentId,
      turnId: context.turnId,
      toolCallId: context.toolCall.id,
      toolName: name,
      action,
      display,
    };
    const approvalContext = {
      ...approvalRequest,
      toolInput: context.args,
    } satisfies PermissionApprovalRequestedPayload;
    const startedAt = Date.now();

    const tags: InteractionTags = {
      [INTERACTION_TAG_AGENT_ID]: this.scopeContext.agentId,
      [INTERACTION_TAG_SESSION_ID]: this.session.sessionId,
      [INTERACTION_TAG_TURN_ID]: context.turnId,
      [INTERACTION_TAG_TOOL_CALL_ID]: context.toolCall.id,
    };
    let response: ApprovalResult;
    void this.dispatcher.dispatch(new PermissionApprovalRequested(approvalContext)).catch(onUnexpectedError);
    try {
      response = await abortable(
        interactions.request<typeof approvalRequest, ApprovalResult>({
          id: approvalRequest.id,
          kind: 'approval',
          payload: approvalRequest,
          tags,
        }),
        context.signal,
      );
      context.signal.throwIfAborted();
    } catch (error) {
      interactions.respond(
        approvalRequest.id,
        { decision: 'cancelled' } satisfies ApprovalResponse,
      );
      if (isUserCancellation(error)) throw error;
      this.telemetry.track2('permission_approval_result', {
        turn_id: context.turnId,
        tool_call_id: context.toolCall.id,
        policy_name: origin,
        tool_name: name,
        permission_mode: this.modeService.mode,
        result: 'error',
        approval_surface: display.kind,
        duration_ms: Date.now() - startedAt,
        session_cache_written: false,
        has_feedback: false,
        trace_id: context.trace?.requestId,
      });
      void this.dispatcher.dispatch(
        new PermissionApprovalResolved({
          ...approvalContext,
          decision: 'error',
          error: error instanceof Error ? error.message : String(error),
        }),
      ).catch(onUnexpectedError);
      const resolved = result.resolveError?.(error);
      if (resolved !== undefined) {
        return this.resolvePermissionResolution(resolved, context, origin);
      }
      throw error;
    }

    if (response.decision === 'error') {
      this.telemetry.track2('permission_approval_result', {
        turn_id: context.turnId,
        tool_call_id: context.toolCall.id,
        policy_name: origin,
        tool_name: name,
        permission_mode: this.modeService.mode,
        result: 'error',
        approval_surface: display.kind,
        duration_ms: Date.now() - startedAt,
        session_cache_written: false,
        has_feedback: false,
        trace_id: context.trace?.requestId,
      });
      void this.dispatcher.dispatch(
        new PermissionApprovalResolved({
          ...approvalContext,
          decision: 'error',
          error: response.error,
        }),
      ).catch(onUnexpectedError);
      const custom = result.resolveApprovalError?.();
      if (custom !== undefined) return { veto: custom };
      const message = `Tool "${name}" was not run because approval failed.`;
      return { veto: denyToolExecution(this.formatDenyMessage(message)) };
    }

    const sessionApprovalRule =
      response.decision === 'approved' && response.scope === 'session'
        ? context.execution.approvalRule
        : undefined;
    void this.dispatcher.dispatch(
      new PermissionApprovalResolved({
        ...approvalContext,
        ...response,
      }),
    ).catch(onUnexpectedError);
    this.rulesService.recordApprovalResult({
      turnId: context.turnId,
      toolCallId: context.toolCall.id,
      toolName: name,
      action,
      sessionApprovalRule,
      result: response,
    });
    this.telemetry.track2('permission_approval_result', {
      turn_id: context.turnId,
      tool_call_id: context.toolCall.id,
      policy_name: origin,
      tool_name: name,
      permission_mode: this.modeService.mode,
      result:
        response.decision === 'approved' && response.scope === 'session'
          ? 'approved_for_session'
          : response.decision,
      approval_surface: display.kind,
      duration_ms: Date.now() - startedAt,
      session_cache_written: sessionApprovalRule !== undefined,
      has_feedback: response.feedback !== undefined && response.feedback.length > 0,
      trace_id: context.trace?.requestId,
    });

    const resolved = result.resolveApproval?.(response);
    if (resolved !== undefined) {
      return this.resolvePermissionResolution(resolved, context, origin);
    }

    if (response.decision === 'approved') return undefined;
    return {
      veto: denyToolExecution(this.formatApprovalRejectionMessage(name, response)),
    };
  }

  formatApprovalRejectionMessage(
    toolName: string,
    result: Pick<ApprovalResponse, 'decision' | 'feedback'>,
  ): string {
    const suffix =
      result.feedback !== undefined && result.feedback.length > 0
        ? ` Reason: ${result.feedback}`
        : '';
    const prefix =
      result.decision === 'cancelled'
        ? `Tool "${toolName}" was not run because the approval request was cancelled.`
        : `Tool "${toolName}" was not run because the user rejected the approval request.`;
    if (this.usesWorkerRejectionGuidance()) {
      return `${prefix}${suffix} Try a different approach — don't retry the same call, don't attempt to bypass the restriction.`;
    }
    return `${prefix}${suffix}`;
  }

  formatDenyMessage(message: string): string {
    if (this.usesWorkerRejectionGuidance()) {
      return `${message} Try a different approach — don't retry the same call, don't attempt to bypass the restriction.`;
    }
    return message;
  }

  private usesWorkerRejectionGuidance(): boolean {
    return this.scopeContext.agentId !== 'main';
  }
}

function toApprovalPolicyReason(
  origin: string,
  reason: Extract<PermissionPolicyResult, { kind: 'ask' }>['reason'],
): ApprovalPolicyReason {
  if (reason !== undefined) {
    if (typeof reason['dangerous_command'] === 'string') {
      return { kind: 'dangerous_command', detail: reason['dangerous_command'] };
    }
    if (reason['unanalyzable_command'] === true) {
      return { kind: 'unanalyzable_command' };
    }
    if (typeof reason['sensitive_file'] === 'string') {
      return { kind: 'sensitive_file', detail: reason['sensitive_file'] };
    }
    if (typeof reason['git_control_path'] === 'string') {
      return { kind: 'git_control_path', detail: reason['git_control_path'] };
    }
    if (typeof reason['guardian'] === 'string') {
      return { kind: 'guardian', detail: reason['guardian'] };
    }
    if (typeof reason['read_only_rejection'] === 'string') {
      const executable = reason['executable_name'];
      return {
        kind: 'read_only_rejected',
        detail: typeof executable === 'string' ? executable : reason['read_only_rejection'],
      };
    }
  }
  if (origin === 'user-configured-ask') return { kind: 'user_rule' };
  if (origin === 'sensitive-file-access-ask') return { kind: 'sensitive_file' };
  if (origin === 'git-control-path-access-ask') return { kind: 'git_control_path' };
  if (origin === 'dangerous-command-ask') return { kind: 'dangerous_command' };
  if (origin === 'guardian-review') return { kind: 'guardian' };
  return { kind: 'fallback' };
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentToolApprovalService,
  AgentToolApprovalService,
  ScopeActivation.OnScopeCreated,
  'toolApproval',
);
