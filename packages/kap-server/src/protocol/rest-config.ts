import { z } from 'zod';

export const experimentalBucketSchema = z.record(z.string(), z.boolean());

export const experimentalConfigSchema = z
  .object({
    cli: experimentalBucketSchema.optional(),
    desktop: experimentalBucketSchema.optional(),
  })
  .strict();

export const providerConfigResponseSchema = z.object({
  type: z.string(),
  base_url: z.string().optional(),
  default_model: z.string().optional(),
  api_key_env: z.string().optional(),
  has_api_key: z.boolean(),
});
export type ProviderConfigResponse = z.infer<typeof providerConfigResponseSchema>;

export const configWarningItemSchema = z.object({
  domain: z.string().optional(),
  message: z.string(),
});
export type ConfigWarningItemResponse = z.infer<typeof configWarningItemSchema>;

export const edgeConfigSchema = z
  .object({
    enabled: z.boolean().optional(),
    mode: z.enum(['auto', 'native', 'off']).optional(),
    quant: z.enum(['nvfp4', 'q4k']).optional(),
    idle_unload_ms: z.number().int().min(0).max(86_400_000).optional(),
    guard_mode: z.enum(['off', 'shadow', 'warn', 'block']).optional(),
    fact_card_distill: z.boolean().optional(),
    interference_threshold: z.number().min(0).max(1).optional(),
    guardian: z.boolean().optional(),
    goal_judge: z.boolean().optional(),
    vision_digest: z.boolean().optional(),
    tool_select: z.boolean().optional(),
    knowledge_learner: z.boolean().optional(),
    context_projector: z.boolean().optional(),
    local_refiner: z.boolean().optional(),
  })
  .loose();

export const configResponseSchema = z
  .object({
    providers: z.record(z.string(), providerConfigResponseSchema).default({}),
    default_provider: z.string().optional(),
    default_model: z.string().optional(),
    models: z.record(z.string(), z.unknown()).optional(),
    provider_registries: z.unknown().optional(),
    thinking: z.unknown().optional(),
    plan_mode: z.boolean().optional(),
    yolo: z.boolean().optional(),
    default_permission_mode: z.string().optional(),
    default_plan_mode: z.boolean().optional(),
    auto_session_title: z.boolean().optional(),
    permission: z.unknown().optional(),
    hooks: z.array(z.unknown()).optional(),
    services: z.unknown().optional(),
    merge_all_available_skills: z.boolean().optional(),
    extra_skill_dirs: z.array(z.string()).optional(),
    loop_control: z.unknown().optional(),
    prompt_prediction: z.object({ enabled: z.boolean().optional() }).optional(),
    background: z.unknown().optional(),
    subagent: z.unknown().optional(),
    subagent_backend: z.unknown().optional(),
    secondary_model: z.unknown().optional(),
    auto_review: z.unknown().optional(),
    tools: z
      .object({
        enabled: z.array(z.string()).optional(),
        disabled: z.array(z.string()).optional(),
      })
      .optional(),
    experimental: experimentalConfigSchema.optional(),
    prompt_optimizer: z
      .object({
        timeout_ms: z.number().int().positive().optional(),
        effort: z.string().optional(),
      })
      .optional(),
    advisor: z
      .object({
        enabled: z.boolean().optional(),
        model: z.string().min(1).optional(),
        effort: z.string().optional(),
        timeout_ms: z.number().int().positive().optional(),
      })
      .optional(),
    completion_guard: z
      .object({
        enabled: z.boolean().optional(),
        mode: z
          .enum([
            'off',
            'observe',
            'msg_only',
            'thinking_only',
            'thinking_and_msg',
            'prefill_thinking',
          ])
          .optional(),
        activation_tier: z.enum(['off', 'auto_light', 'queue_driven']).optional(),
        max_stops_without_progress: z.number().int().min(1).max(20).optional(),
        max_attempts_per_item: z.number().int().min(1).max(10).optional(),
        strip_premature_text: z.boolean().optional(),
        proactive_checkpoints: z.boolean().optional(),
        proactive_edit_threshold: z.number().int().min(1).max(50).optional(),
        proactive_line_threshold: z.number().int().min(20).max(5000).optional(),
        detect_blind_write: z.boolean().optional(),
        repeat_action_threshold: z.number().int().min(2).max(10).optional(),
        rehydrate_after_compaction: z.boolean().optional(),
        inject_host_verify_result: z.boolean().optional(),
        refiner_enabled: z.boolean().optional(),
        refiner_model: z.string().optional(),
        audit_log: z.string().optional(),
        state_file: z.string().optional(),
        checks: z.record(z.string(), z.unknown()).optional(),
        providers: z.record(z.string(), z.record(z.string(), z.unknown())).optional(),
      })
      .loose()
      .optional(),
    edge: edgeConfigSchema.optional(),
    draft_review: z.unknown().optional(),
    sandbox: z.unknown().optional(),
    attachment: z.unknown().optional(),
    spill: z.unknown().optional(),
    lsp: z.unknown().optional(),
    telemetry: z.boolean().optional(),
    cloud_instructions: z.boolean().optional(),
    disable_feedback_survey: z.boolean().optional(),
    update_channel: z.enum(['latest', 'canary', 'stable']).optional(),
    default_workspace: z.unknown().optional(),
    raw: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(configWarningItemSchema).optional(),
  })
  .loose();
export type ConfigResponse = z.infer<typeof configResponseSchema>;

export const patchConfigRequestSchema = z
  .object({
    providers: z.record(z.string(), z.unknown()).optional(),
    default_provider: z.string().optional(),
    default_model: z.string().optional(),
    models: z.record(z.string(), z.unknown()).optional(),
    provider_registries: z.unknown().optional(),
    thinking: z.unknown().optional(),
    plan_mode: z.boolean().optional(),
    yolo: z.boolean().optional(),
    default_permission_mode: z.string().optional(),
    default_plan_mode: z.boolean().optional(),
    auto_session_title: z.boolean().optional(),
    permission: z.unknown().optional(),
    hooks: z.array(z.unknown()).optional(),
    services: z.unknown().optional(),
    merge_all_available_skills: z.boolean().optional(),
    extra_skill_dirs: z.array(z.string()).optional(),
    loop_control: z.unknown().optional(),
    prompt_prediction: z.object({ enabled: z.boolean().optional() }).optional(),
    background: z.unknown().optional(),
    subagent: z.unknown().optional(),
    subagent_backend: z.unknown().optional(),
    secondary_model: z.unknown().optional(),
    auto_review: z.unknown().optional(),
    mcp: z.unknown().optional(),
    image: z.unknown().optional(),
    model_catalog: z.unknown().optional(),
    builtin_product_skills: z.unknown().optional(),
    skills: z.unknown().optional(),
    extra_agent_dirs: z.array(z.string()).optional(),
    read: z.unknown().optional(),
    model_overrides: z.unknown().optional(),
    identity: z.unknown().optional(),
    github: z.unknown().optional(),
    github_proxy: z.unknown().optional(),
    swarm: z.unknown().optional(),
    superagent: z.unknown().optional(),
    cron: z.unknown().optional(),
    token_counting: z.unknown().optional(),
    operation_log: z.unknown().optional(),
    draft_review: z.unknown().optional(),
    'spec.run': z.unknown().optional(),
    llm_requester: z.unknown().optional(),
    task: z.unknown().optional(),
    database: z.unknown().optional(),
    watch: z.unknown().optional(),
    tools: z
      .object({
        enabled: z.array(z.string()).optional(),
        disabled: z.array(z.string()).optional(),
      })
      .optional(),
    experimental: experimentalConfigSchema.optional(),
    prompt_optimizer: z
      .object({
        timeout_ms: z.number().int().positive().nullable().optional(),
        effort: z.string().nullable().optional(),
      })
      .optional(),
    advisor: z
      .object({
        enabled: z.boolean().optional(),
        model: z.string().min(1).optional(),
        effort: z.string().optional(),
        timeout_ms: z.number().int().positive().optional(),
      })
      .optional(),
    completion_guard: z
      .object({
        enabled: z.boolean().optional(),
        mode: z
          .enum([
            'off',
            'observe',
            'msg_only',
            'thinking_only',
            'thinking_and_msg',
            'prefill_thinking',
          ])
          .optional(),
        activation_tier: z.enum(['off', 'auto_light', 'queue_driven']).optional(),
        max_stops_without_progress: z.number().int().min(1).max(20).optional(),
        max_attempts_per_item: z.number().int().min(1).max(10).optional(),
        strip_premature_text: z.boolean().optional(),
        proactive_checkpoints: z.boolean().optional(),
        proactive_edit_threshold: z.number().int().min(1).max(50).optional(),
        proactive_line_threshold: z.number().int().min(20).max(5000).optional(),
        detect_blind_write: z.boolean().optional(),
        repeat_action_threshold: z.number().int().min(2).max(10).optional(),
        rehydrate_after_compaction: z.boolean().optional(),
        inject_host_verify_result: z.boolean().optional(),
        refiner_enabled: z.boolean().optional(),
        refiner_model: z.string().optional(),
        audit_log: z.string().optional(),
        state_file: z.string().optional(),
        checks: z.record(z.string(), z.unknown()).optional(),
        providers: z.record(z.string(), z.record(z.string(), z.unknown())).optional(),
      })
      .loose()
      .optional(),
    edge: edgeConfigSchema.optional(),
    sandbox: z.unknown().optional(),
    attachment: z.unknown().optional(),
    spill: z.unknown().optional(),
    lsp: z.unknown().optional(),
    telemetry: z.boolean().optional(),
    cloud_instructions: z.boolean().optional(),
    disable_feedback_survey: z.boolean().optional(),
    update_channel: z.enum(['latest', 'canary', 'stable']).optional(),
    workspace: z.unknown().optional(),
    default_workspace: z.unknown().optional(),
    raw: z.record(z.string(), z.unknown()).optional(),
  })
  .strict();
export type PatchConfigRequest = z.infer<typeof patchConfigRequestSchema>;
