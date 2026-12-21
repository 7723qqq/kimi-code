import { oauthWorkspaceTargetSchema } from '@moonshot-ai/agent-core-v2/features/auth/oauthProtocol';
import { z } from 'zod';

export const oauthLoginStartRequestSchema = z
  .object({
    provider: z.string().min(1).optional(),
    region: z.enum(['mainland-cn', 'global']).optional(),
  })
  .strict();
export type OAuthLoginStartRequest = z.infer<typeof oauthLoginStartRequestSchema>;

export const oauthLoginQuerySchema = z
  .object({
    provider: z.string().min(1).optional(),
  })
  .strict();
export type OAuthLoginQuery = z.infer<typeof oauthLoginQuerySchema>;

export const oauthLogoutRequestSchema = z
  .object({
    provider: z.string().min(1).optional(),
    reason: z.enum(['revoked']).optional(),
  })
  .strict();
export type OAuthLogoutRequest = z.infer<typeof oauthLogoutRequestSchema>;

export const oauthWorkspaceSwitchRequestSchema = z
  .object({
    provider: z.string().min(1).optional(),
    target: oauthWorkspaceTargetSchema,
  })
  .strict();
export type OAuthWorkspaceSwitchRequest = z.infer<typeof oauthWorkspaceSwitchRequestSchema>;

export const openPlatformModelsRequestSchema = z
  .object({
    platform_id: z.string().min(1),
    api_key: z.string().min(1),
  })
  .strict();
export type OpenPlatformModelsRequest = z.infer<typeof openPlatformModelsRequestSchema>;

export const openPlatformModelSchema = z.object({
  id: z.string(),
  display_name: z.string().optional(),
  context_length: z.number(),
  supports_reasoning: z.boolean(),
  supports_image_in: z.boolean(),
  supports_video_in: z.boolean(),
  supports_tool_use: z.boolean().optional(),
  supports_thinking_type: z.enum(['only', 'both', 'no']).optional(),
  support_efforts: z.array(z.string()).optional(),
  default_effort: z.string().optional(),
});
export type OpenPlatformModel = z.infer<typeof openPlatformModelSchema>;

export const openPlatformModelsResponseSchema = z.object({
  models: z.array(openPlatformModelSchema),
});
export type OpenPlatformModelsResponse = z.infer<typeof openPlatformModelsResponseSchema>;

export const openPlatformApplyRequestSchema = z
  .object({
    platform_id: z.string().min(1),
    api_key: z.string().min(1),
    model_id: z.string().min(1),
    thinking: z.boolean().optional(),
    effort: z.string().optional(),
  })
  .strict();
export type OpenPlatformApplyRequest = z.infer<typeof openPlatformApplyRequestSchema>;

export const openPlatformApplyResponseSchema = z.object({
  default_model: z.string(),
  default_thinking: z.boolean(),
});
export type OpenPlatformApplyResponse = z.infer<typeof openPlatformApplyResponseSchema>;

export const googleAIPlanLoginStatusSchema = z.enum([
  'idle',
  'pending',
  'authenticated',
  'failed',
  'cancelled',
]);

export const googleAIPlanLoginStateSchema = z.object({
  status: googleAIPlanLoginStatusSchema,
  auth_url: z.string().optional(),
  email: z.string().optional(),
  error: z.string().optional(),
  default_model: z.string().optional(),
});
export type GoogleAIPlanLoginState = z.infer<typeof googleAIPlanLoginStateSchema>;

export const googleAIPlanCancelResponseSchema = z.object({
  cancelled: z.literal(true),
});
export type GoogleAIPlanCancelResponse = z.infer<typeof googleAIPlanCancelResponseSchema>;
