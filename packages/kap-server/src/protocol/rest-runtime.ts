import { z } from 'zod';

export const sessionRuntimeParamsSchema = z.object({
  session_id: z.string().min(1),
});

export const runtimeBindingResponseSchema = z.object({
  workspace_id: z.string(),
  runtime_id: z.string(),
});

export const switchRuntimeRequestSchema = z.object({
  runtime_id: z.string().min(1),
}).strict();

export type RuntimeBindingResponse = z.infer<typeof runtimeBindingResponseSchema>;
export type SwitchRuntimeRequest = z.infer<typeof switchRuntimeRequestSchema>;
