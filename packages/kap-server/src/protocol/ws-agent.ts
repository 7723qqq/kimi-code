import { isoDateTimeSchema } from '@moonshot-ai/agent-core-v2/_base/utils/isoDateTime';
import { z } from 'zod';

import { goalBudgetReportSchema } from './events-zod';
import { messageContentSchema } from './message';
import { promptSkillActivationSchema } from './rest-prompt';

const agentFrameFields = {
  session_id: z.string().min(1),
  agent_id: z.string().min(1),
  event_created_at: isoDateTimeSchema,
};

export const pendingCompactionSchema = z.object({
  prompt_id: z.string().min(1),
  instruction: z.string().optional(),
});
export type PendingCompactionState = z.infer<typeof pendingCompactionSchema>;

export const agentStateSchema = z.object({
  status: z.enum(['idle', 'running', 'ended']),
  compacting: z.boolean(),
  compacting_started_at: isoDateTimeSchema.optional(),
  pending_compaction: pendingCompactionSchema.optional(),
  model: z.string().optional(),
  missing_model: z.string().optional(),
  thinking: z.string().optional(),
  permission_mode: z.enum(['manual', 'yolo', 'auto', 'unrestricted']).optional(),
  plan_mode: z.boolean(),
  spec_mode: z.boolean().optional(),
  spec_goal: z
    .object({
      phase: z.enum(['implementing', 'verifying', 'blocked', 'complete']),
      round: z.number().int().nonnegative(),
    })
    .optional(),
  swarm_mode: z.boolean(),
  hello_world_mode: z.boolean().optional(),
  tower_mode: z.boolean(),
  profile_revision: z.number().int().nonnegative().optional(),
  plan_mode_available: z.boolean(),
  swarm_mode_available: z.boolean(),
  tower_mode_available: z.boolean(),
  goal_mode_available: z.boolean(),
});
export type AgentState = z.infer<typeof agentStateSchema>;

export const agentEventMessageSchema = agentStateSchema.extend({
  type: z.literal('agent'),
  ...agentFrameFields,
});
export type AgentEventMessage = z.infer<typeof agentEventMessageSchema>;

export const usageStateSchema = z.object({
  context_tokens: z.number().int().nonnegative(),
  max_context_tokens: z.number().int().positive().optional(),
});
export type UsageState = z.infer<typeof usageStateSchema>;

export const usageEventMessageSchema = usageStateSchema.extend({
  type: z.literal('usage'),
  ...agentFrameFields,
});
export type UsageEventMessage = z.infer<typeof usageEventMessageSchema>;

export const goalStateSchema = z.object({
  goal_id: z.string().optional(),
  budget: goalBudgetReportSchema.optional(),
  terminal_reason: z.string().optional(),
  objective: z.string(),
  status: z.enum(['active', 'paused', 'blocked', 'complete', 'budget_limited', 'usage_limited']),
  completion_criterion: z.string().optional(),
  turns_used: z.number().int().nonnegative(),
  tokens_used: z.number().int().nonnegative(),
  wall_clock_ms: z.number().nonnegative(),
});
export type GoalState = z.infer<typeof goalStateSchema>;

export const goalJudgeStateSchema = z.object({
  phase: z.enum(['started', 'completed']),
  mode: z.enum(['checkin', 'completion']),
  path: z.enum(['subagent', 'transcript']).optional(),
  ok: z.boolean().optional(),
  impossible: z.boolean().optional(),
  reason: z.string().optional(),
  agent_id: z.string().optional(),
});
export type GoalJudgeState = z.infer<typeof goalJudgeStateSchema>;

export const goalEventMessageSchema = z.object({
  type: z.literal('goal'),
  ...agentFrameFields,
  goal: goalStateSchema.optional(),
  judge: goalJudgeStateSchema.optional(),
});
export type GoalEventMessage = z.infer<typeof goalEventMessageSchema>;

export const todoItemSchema = z.object({
  title: z.string(),
  status: z.enum(['pending', 'in_progress', 'done']),
});
export type TodoItemState = z.infer<typeof todoItemSchema>;

export const todoEventMessageSchema = z.object({
  type: z.literal('todo'),
  ...agentFrameFields,
  items: z.array(todoItemSchema),
});
export type TodoEventMessage = z.infer<typeof todoEventMessageSchema>;

export const queuedInputSchema = z.object({
  prompt_id: z.string().min(1),
  user_message_id: z.string().min(1).optional(),
  content: z.array(messageContentSchema).optional(),
  skills: z.array(promptSkillActivationSchema).optional(),
  client_metadata: z.record(z.string(), z.unknown()).optional(),
  created_at: isoDateTimeSchema,
});
export type QueuedInput = z.infer<typeof queuedInputSchema>;

export const queueEventMessageSchema = z.object({
  type: z.literal('queue'),
  ...agentFrameFields,
  inputs: z.array(queuedInputSchema),
  canceled_prompt_ids: z.array(z.string().min(1)).optional(),
});
export type QueueEventMessage = z.infer<typeof queueEventMessageSchema>;

export type AgentFeedMessage =
  | AgentEventMessage
  | UsageEventMessage
  | GoalEventMessage
  | TodoEventMessage
  | QueueEventMessage;
