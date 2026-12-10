import type { ContentPart, PassthroughFields } from '#human/llm/message';

function hasPassthrough(passthrough: PassthroughFields | undefined): boolean {
  return passthrough !== undefined &&
    Object.values(passthrough).some((fields) => Object.keys(fields).length > 0);
}

export function isVacuousContentPart(part: ContentPart): boolean {
  switch (part.type) {
    case 'text':
      return !hasPassthrough(part.passthrough) && part.text.trim().length === 0;
    case 'think':
      return !hasPassthrough(part.passthrough) && part.encrypted === undefined && part.think.trim().length === 0;
    case 'image_url':
    case 'audio_url':
    case 'video_url':
    case 'document_url':
      return false;
    default: {
      const exhaustive: never = part;
      void exhaustive;
      return false;
    }
  }
}
