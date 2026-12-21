export type CommandIntentAction =
  | 'fork_bomb'
  | 'disk_write'
  | 'system_power'
  | 'download_and_execute'
  | 'delete_recursive'
  | 'git_destructive'
  | 'git_push_force'
  | 'privilege_escalate'
  | 'dynamic'
  | 'unanalyzable'
  | 'change_permissions'
  | 'change_owner'
  | 'write_file'
  | 'delete'
  | 'move'
  | 'git_push'
  | 'git_commit'
  | 'install_packages'
  | 'download'
  | 'run_script'
  | 'copy'
  | 'build'
  | 'run_tests'
  | 'run_command';

export type CommandRiskLevel = 'high' | 'medium' | 'low';

export interface CommandApprovalSummary {
  action: CommandIntentAction;
  target?: string;
  commandCount: number;
  risk: CommandRiskLevel;
  commandName?: string;
  privileged?: boolean;
}

export type ApprovalPolicyReasonKind =
  | 'dangerous_command'
  | 'unanalyzable_command'
  | 'read_only_rejected'
  | 'sensitive_file'
  | 'git_control_path'
  | 'guardian'
  | 'user_rule'
  | 'fallback';

export interface ApprovalPolicyReason {
  kind: ApprovalPolicyReasonKind;
  detail?: string;
}

export type ToolInputDisplay =
  | {
      kind: 'command';
      command: string;
      cwd?: string | undefined;
      description?: string | undefined;
      language?: 'bash' | 'powershell' | undefined;
      summary?: CommandApprovalSummary;
      approvalReason?: ApprovalPolicyReason;
    }
  | {
      kind: 'file_io';
      operation: 'read' | 'write' | 'edit' | 'glob' | 'grep';
      path: string;
      detail?: string | undefined;
      content?: string | undefined;
      before?: string | undefined;
      after?: string | undefined;
    }
  | {
      kind: 'diff';
      path: string;
      before: string;
      after: string;
      hunks?: number | undefined;
    }
  | {
      kind: 'search';
      query: string;
      scope?: string | undefined;
    }
  | {
      kind: 'url_fetch';
      url: string;
      method?: string | undefined;
    }
  | {
      kind: 'agent_call';
      agent_name: string;
      prompt: string;
      background?: boolean | undefined;
    }
  | {
      kind: 'skill_call';
      skill_name: string;
      args?: string | undefined;
    }
  | {
      kind: 'todo_list';
      items: {
        id?: string | undefined;
        parentId?: string | null | undefined;
        kind?: 'milestone' | 'task' | undefined;
        title: string;
        status: string;
        progress?: number | undefined;
      }[];
    }
  | {
      kind: 'task';
      task_id: string;
      status: string;
      description: string;
      task_kind?: string | undefined;
    }
  | {
      kind: 'task_stop';
      task_id: string;
      task_description: string;
    }
  | {
      kind: 'plan_review';
      plan: string;
      path?: string | undefined;
      draftSha256?: string | undefined;
      preflight?: {
        readonly ok: boolean;
        readonly summary: string;
        readonly findings: readonly {
          readonly severity: 'blocking' | 'suggestion';
          readonly area: string;
          readonly finding: string;
          readonly requiredFix?: string | undefined;
        }[];
      } | undefined;
      options?: readonly { label: string; description: string }[] | undefined;
    }
  | {
      kind: 'spec_review';
      dir: string;
      draftSha256?: string | undefined;
      documents: readonly { readonly name: string; readonly content: string }[];
      preflight?: {
        readonly ok: boolean;
        readonly summary: string;
        readonly findings: readonly {
          readonly severity: 'blocking' | 'suggestion';
          readonly area: string;
          readonly finding: string;
        }[];
      } | undefined;
      options?: readonly { label: string; description: string }[] | undefined;
    }
  | {
      kind: 'goal_start';
      objective: string;
      completionCriterion?: string | undefined;
      mode: 'manual' | 'yolo';
    }
  | {
      kind: 'generic';
      summary: string;
      detail?: unknown;
    };
