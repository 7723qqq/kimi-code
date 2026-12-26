import type { IEdgeCoProcessorClient } from '#/features/edgeCoProcessor/types';

export const DEFAULT_EDGE_NOUL_MIN_CONFIDENCE = 0.7;
const MAX_LABEL_MEMBER_TEXTS = 5;
const MAX_CONCEPT_LABEL_CHARS = 64;

const CONCEPT_LABEL_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    label: { type: 'string' },
  },
  required: ['label'],
  additionalProperties: false,
};

export async function shouldSupersedeWithEdge(
  client: IEdgeCoProcessorClient,
  existingText: string,
  candidateText: string,
  minConfidence = DEFAULT_EDGE_NOUL_MIN_CONFIDENCE,
): Promise<boolean | undefined> {
  const answers = await client.decide(
    'memory',
    `Existing memory: ${existingText}\nCandidate evidence: ${candidateText}`,
    [
      {
        kind: 'noul',
        id: 'supersede_check',
        prompt: 'Does the candidate evidence supersede or directly contradict the existing memory?',
      },
    ],
  );
  const answer = answers[0];
  if (answer === undefined || answer.selected === undefined) return undefined;
  if (answer.confidence < minConfidence) return undefined;
  return answer.selected === 1;
}

export async function proposeConceptLabelWithEdge(
  client: IEdgeCoProcessorClient,
  memberTexts: readonly string[],
): Promise<string | undefined> {
  const cleaned = memberTexts
    .map((text) => text.replaceAll(/\s+/g, ' ').trim())
    .filter((text) => text.length > 0)
    .slice(0, MAX_LABEL_MEMBER_TEXTS);
  if (cleaned.length === 0) return undefined;
  const result = await client.editShort<{ readonly label?: unknown }>(
    'memory',
    {
      system: 'Name the specific shared topic of the notes as a 2-5 word noun phrase in JSON only: {"label":"..."}. Avoid generic words like Release, Development, General, or Notes.',
      state: cleaned.join('\n'),
      prompt: 'Return {"label": "..."}.',
      schema: CONCEPT_LABEL_SCHEMA,
      schemaName: 'concept_label',
      maxTokens: 48,
      temperature: 0,
    },
    (raw) => (typeof raw === 'object' && raw !== null ? (raw as { label?: unknown }) : {}),
  );
  const rawLabel = result.value.label;
  if (typeof rawLabel !== 'string') return undefined;
  const normalized = rawLabel.replaceAll(/\s+/g, ' ').trim();
  if (normalized.length === 0 || normalized.length > MAX_CONCEPT_LABEL_CHARS) return undefined;
  return normalized;
}
