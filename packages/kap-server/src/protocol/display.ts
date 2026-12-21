import { z } from 'zod';

export const TodoListDisplayItemSchema = z.object({
  id: z.string().optional(),
  parentId: z.string().nullable().optional(),
  kind: z.enum(['milestone', 'task']).optional(),
  title: z.string(),
  status: z.string(),
  progress: z.number().optional(),
});

export const CommandIntentActionSchema = z.enum([
  'fork_bomb',
  'disk_write',
  'system_power',
  'download_and_execute',
  'delete_recursive',
  'git_destructive',
  'git_push_force',
  'privilege_escalate',
  'dynamic',
  'unanalyzable',
  'change_permissions',
  'change_owner',
  'write_file',
  'delete',
  'move',
  'git_push',
  'git_commit',
  'install_packages',
  'download',
  'run_script',
  'copy',
  'build',
  'run_tests',
  'run_command',
]);

export const CommandRiskLevelSchema = z.enum(['high', 'medium', 'low']);

export const CommandApprovalSummarySchema = z.object({
  action: CommandIntentActionSchema,
  target: z.string().optional(),
  commandCount: z.number().int().nonnegative(),
  risk: CommandRiskLevelSchema,
  commandName: z.string().optional(),
  privileged: z.boolean().optional(),
});

export const ApprovalPolicyReasonKindSchema = z.enum([
  'dangerous_command',
  'unanalyzable_command',
  'read_only_rejected',
  'sensitive_file',
  'git_control_path',
  'guardian',
  'user_rule',
  'fallback',
]);

export const ApprovalPolicyReasonSchema = z.object({
  kind: ApprovalPolicyReasonKindSchema,
  detail: z.string().optional(),
});

export const ToolInputDisplaySchema = z.discriminatedUnion('kind', [
  z.object({
    kind: z.literal('command'),
    command: z.string(),
    cwd: z.string().optional(),
    description: z.string().optional(),
    language: z.enum(['bash', 'powershell']).optional(),
    summary: CommandApprovalSummarySchema.optional(),
    approvalReason: ApprovalPolicyReasonSchema.optional(),
  }),
  z.object({
    kind: z.literal('file_io'),
    operation: z.enum(['read', 'write', 'edit', 'glob', 'grep']),
    path: z.string(),
    detail: z.string().optional(),
    content: z.string().optional(),
    before: z.string().optional(),
    after: z.string().optional(),
  }),
  z.object({
    kind: z.literal('diff'),
    path: z.string(),
    before: z.string(),
    after: z.string(),
    hunks: z.number().optional(),
  }),
  z.object({
    kind: z.literal('search'),
    query: z.string(),
    scope: z.string().optional(),
  }),
  z.object({
    kind: z.literal('url_fetch'),
    url: z.string(),
    method: z.string().optional(),
  }),
  z.object({
    kind: z.literal('agent_call'),
    agent_name: z.string(),
    prompt: z.string(),
    background: z.boolean().optional(),
  }),
  z.object({
    kind: z.literal('skill_call'),
    skill_name: z.string(),
    args: z.string().optional(),
  }),
  z.object({
    kind: z.literal('todo_list'),
    items: z.array(TodoListDisplayItemSchema),
  }),
  z.object({
    kind: z.literal('task'),
    task_id: z.string(),
    status: z.string(),
    description: z.string(),
    task_kind: z.string().optional(),
  }),
  z.object({
    kind: z.literal('task_stop'),
    task_id: z.string(),
    task_description: z.string(),
  }),
  z.object({
    kind: z.literal('plan_review'),
    plan: z.string(),
    path: z.string().optional(),
    options: z
      .array(
        z.object({
          label: z.string(),
          description: z.string(),
        }),
      )
      .readonly()
      .optional(),
  }),
  z.object({
    kind: z.literal('goal_start'),
    objective: z.string(),
    completionCriterion: z.string().optional(),
    mode: z.enum(['manual', 'yolo']),
  }),
  z.object({
    kind: z.literal('generic'),
    summary: z.string(),
    detail: z.unknown().optional(),
  }),
]);

export const ToolResultDisplaySchema = z.discriminatedUnion('kind', [
  z.object({
    kind: z.literal('command_output'),
    exit_code: z.number(),
    stdout: z.string().optional(),
    stderr: z.string().optional(),
  }),
  z.object({
    kind: z.literal('file_content'),
    path: z.string(),
    content: z.string(),
    range: z.object({ start: z.number(), end: z.number() }).optional(),
    truncated: z.boolean().optional(),
  }),
  z.object({
    kind: z.literal('diff'),
    path: z.string(),
    before: z.string(),
    after: z.string(),
    hunks: z.number().optional(),
  }),
  z.object({
    kind: z.literal('search_results'),
    query: z.string(),
    matches: z.array(z.object({ file: z.string(), line: z.number(), text: z.string() })),
  }),
  z.object({
    kind: z.literal('url_content'),
    url: z.string(),
    status: z.number(),
    preview: z.string().optional(),
    content_type: z.string().optional(),
  }),
  z.object({
    kind: z.literal('agent_summary'),
    agent_name: z.string(),
    result: z.string().optional(),
    steps: z.number().optional(),
  }),
  z.object({
    kind: z.literal('task'),
    task_id: z.string(),
    status: z.string(),
    description: z.string(),
  }),
  z.object({
    kind: z.literal('todo_list'),
    items: z.array(TodoListDisplayItemSchema),
  }),
  z.object({ kind: z.literal('structured'), data: z.unknown() }),
  z.object({
    kind: z.literal('text'),
    text: z.string(),
    truncated: z.boolean().optional(),
  }),
  z.object({
    kind: z.literal('error'),
    message: z.string(),
    code: z.string().optional(),
  }),
  z.object({
    kind: z.literal('generic'),
    summary: z.string(),
    detail: z.unknown().optional(),
  }),
]);

export type ToolInputDisplay = z.infer<typeof ToolInputDisplaySchema>;
export type ToolResultDisplay = z.infer<typeof ToolResultDisplaySchema>;
