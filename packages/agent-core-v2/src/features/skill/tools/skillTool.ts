import { randomUUID } from 'node:crypto';

import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import type { SkillActivationOrigin } from '#/agent/contextMemory/types';
import { IAgentTaskOutputService } from '#/features/task/agent/taskOutput';
import { defaultToolResultLimiter, preserveInTaskOutputs } from '#/agent/toolExecutor/toolResultLimit';
import { isInlineSkillType, normalizeSkillName } from '#/features/skill/catalog/types';
import { renderModelToolSkillPrompt } from '#/features/skill/prompt';
import { ISessionSkillCatalog } from '#/features/skill/session/skillCatalog';
import { IAgentSkillService } from '#/features/skill/skillService';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { toInputJsonSchema } from '#/tool/input-schema';
import { matchesGlobRuleSubject } from '#/tool/rule-match';
import {
  RepoMutations,
  ToolSideEffects,
  type ToolDeliveryMessage,
} from '#/tool/toolContract';

import {
  ISkillTool,
  SkillToolInputSchema,
  type SkillToolInput,
} from './skill';
import skillDescription from './skill.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export interface SkillPrepared extends AgentToolPrepared {
  readonly workspaceDir?: string | undefined;
}

export class SkillTool implements ISkillTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'Skill';
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = skillDescription;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SkillToolInputSchema);

  constructor(
    @ISessionSkillCatalog private readonly catalog: ISessionSkillCatalog,
    @IAgentSkillService private readonly skill: IAgentSkillService,
    @ISessionContext private readonly sessionContext: ISessionContext,
    @IAgentTaskOutputService private readonly taskOutputs: IAgentTaskOutputService,
  ) {}

  prepare({ args }: ToolPrepareContext<SkillToolInput>): ToolPreparation<SkillPrepared> {
    const context = this.skill.modelToolContext();
    return {
      type: 'execute',
      prepared: {
        description: `Invoke skill ${args.skill}`,
        display: { kind: 'skill_call', skill_name: args.skill, args: args.args },
        approvalRule: this.name,
        matchesRule: (ruleArgs, decision) => matchesGlobRuleSubject(ruleArgs, args.skill, decision),
        workspaceDir: context.workspaceDir,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<SkillToolInput, AgentToolContext, AgentToolFields, SkillPrepared>,
  ): Promise<ToolReturn> {
    const { args, call, prepared } = ctx;
    const result = await executeModelSkill(
      this.catalog,
      this.skill,
      this.taskOutputs,
      args,
      this.sessionContext.sessionId,
      call.id,
      prepared.workspaceDir,
    );
    if (result.delivery !== undefined) {
      ctx.set({ delivery: result.delivery });
    }
    return toolResultToReturn(result, this.name);
  }
}

export async function executeModelSkill(
  catalog: ISessionSkillCatalog,
  skillService: IAgentSkillService,
  taskOutputs: IAgentTaskOutputService,
  args: SkillToolInput,
  sessionId: string,
  toolCallId: string,
  parentWorkspaceDir?: string,
): Promise<AgentToolResultData> {
  await catalog.ready;
  const skill =
    args.path === undefined && parentWorkspaceDir !== undefined
      ? (catalog.catalog.listSkills().find(
          (candidate) =>
            candidate.workspaceDir === parentWorkspaceDir &&
            normalizeSkillName(candidate.name) === normalizeSkillName(args.skill),
        ) ?? catalog.catalog.getSkill(args.skill))
      : catalog.catalog.getSkill(args.skill, args.path);
  if (skill === undefined) {
    if (catalog.catalog.isDisabled(args.skill, args.path)) {
      return errorResult(`Skill "${args.skill}" is disabled.`);
    }
    return errorResult(`Skill "${args.skill}" not found in the current skill listing.`);
  }
  if (skill.metadata.disableModelInvocation === true) {
    return errorResult(
      `Skill "${args.skill}" can only be triggered by the user (model invocation is disabled).`,
    );
  }
  if (!isInlineSkillType(skill.metadata.type)) {
    return errorResult(
      `Skill "${skill.name}" is not an inline skill and cannot be invoked by the model in v1.`,
    );
  }

  const skillArgs = args.args ?? '';
  const origin: SkillActivationOrigin = {
    kind: 'skill_activation',
    activationId: randomUUID(),
    skillName: skill.name,
    skillArgs: skillArgs.length > 0 ? skillArgs : undefined,
    trigger: 'model-tool',
    skillType: skill.metadata.type,
    skillPath: skill.path,
    skillSource: skill.source,
  };
  const skillContent = catalog.catalog.renderSkillPrompt(skill, skillArgs, { sessionId });
  const limited = await defaultToolResultLimiter.limit(skillContent, {
    call: { id: toolCallId, name: 'Skill' },
    preserve: preserveInTaskOutputs(taskOutputs, 'Skill'),
  });
  const limitedContent = typeof limited.body === 'string' ? limited.body : skillContent;
  const message: ToolDeliveryMessage = {
    role: 'user',
    content: [
      {
        type: 'text',
        text: renderModelToolSkillPrompt({
          skillName: skill.name,
          skillArgs,
          skillContent: limitedContent,
          skillSource: skill.source,
          skillDir: skill.dir,
        }),
      },
    ],
    toolCalls: [],
    origin,
  };
  skillService.recordModelToolActivation(origin);
  return {
    output: `Skill "${skill.name}" loaded inline. Follow its instructions.`,
    delivery: { kind: 'steer', message },
  };
}

function errorResult(message: string): AgentToolResultData {
  return { isError: true, output: message };
}
