import type { QuestionRequest as CoreQuestionRequest } from '@moonshot-ai/agent-core-v2/features/interaction/question';
import type { ToolInputDisplay } from '@moonshot-ai/agent-core-v2/contract';
import type { ApprovalReviewDetail } from '@moonshot-ai/agent-core-v2/features/interaction/approval';
export { formatApprovalReviewTitle, type ApprovalReviewDetail } from '@moonshot-ai/agent-core-v2/features/interaction/approval';
import type { ContentPart } from '@moonshot-ai/core';

export type { ApprovalDecision, ApprovalResponse } from '@moonshot-ai/agent-core-v2/contract';
export type {
  QuestionAnswerMethod,
  QuestionAnswers,
  QuestionItem,
  QuestionOption,
  QuestionResponse,
  QuestionResult,
} from '@moonshot-ai/agent-core-v2/contract';

export type ApprovalScope = 'session';

export interface ApprovalRequest {
  readonly agentId?: string;
  readonly turnId?: number | undefined;
  readonly toolCallId: string;
  readonly toolName: string;
  readonly action: string;
  readonly display: ToolInputDisplay;
  readonly approvalDetail?: ApprovalReviewDetail;
}

export interface QuestionRequest extends CoreQuestionRequest {
  readonly agentId?: string;
}

export interface ToolCallRequest {
  readonly turnId?: number | undefined;
  readonly toolCallId: string;
  readonly args: unknown;
}

export interface ToolCallResponse {
  readonly output: string | ContentPart[];
  readonly isError?: boolean | undefined;
}
