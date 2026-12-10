import { randomUUID } from 'node:crypto';

import type { SkillActivationOrigin } from '#/agent/contextMemory/types';
import { IAgentToolResultTruncationService } from '#/agent/toolResultTruncation/toolResultTruncation';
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
  type ExecutableToolResult,
  type ToolDeliveryMessage,
  type ToolExecution,
} from '#/tool/toolContract';

import {
  ISkillTool,
  SkillToolInputSchema,
  type SkillToolInput,
} from './skill';
import skillDescription from './skill.md?raw';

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
    @IAgentToolResultTruncationService
    private readonly truncation: IAgentToolResultTruncationService,
  ) {}

  resolveExecution(args: SkillToolInput): ToolExecution {
    const context = this.skill.modelToolContext();
    return {
      description: `Invoke skill ${args.skill}`,
      display: { kind: 'skill_call', skill_name: args.skill, args: args.args },
      approvalRule: this.name,
      matchesRule: (ruleArgs) => matchesGlobRuleSubject(ruleArgs, args.skill),
      execute: (executionContext) =>
        executeModelSkill(
          this.catalog,
          this.skill,
          this.truncation,
          args,
          this.sessionContext.sessionId,
          executionContext.toolCallId,
          context.workspaceDir,
        ),
    };
  }
}

export async function executeModelSkill(
  catalog: ISessionSkillCatalog,
  skillService: IAgentSkillService,
  truncation: IAgentToolResultTruncationService,
  args: SkillToolInput,
  sessionId: string,
  toolCallId: string,
  parentWorkspaceDir?: string,
): Promise<ExecutableToolResult> {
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
  const truncated = await truncation.truncateForModel({
    toolName: 'Skill',
    toolCallId,
    result: { output: skillContent },
  });
  const message: ToolDeliveryMessage = {
    role: 'user',
    content: [
      {
        type: 'text',
        text: renderModelToolSkillPrompt({
          skillName: skill.name,
          skillArgs,
          skillContent: truncated.output,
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

function errorResult(message: string): ExecutableToolResult {
  return { isError: true, output: message };
}
