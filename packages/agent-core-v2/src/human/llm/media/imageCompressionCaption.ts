export const IMAGE_COMPRESSION_CAPTION_LEAD = 'Image compressed to fit model limits:';

export const IMAGE_COMPRESSION_CAPTION_OPENING = `<system>${IMAGE_COMPRESSION_CAPTION_LEAD}`;

function escapeRegExp(literal: string): string {
  return literal.replaceAll(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

const CAPTION_PATTERN = new RegExp(
  String.raw`<system>(${escapeRegExp(IMAGE_COMPRESSION_CAPTION_LEAD)}[\s\S]*?)</system>`,
  'g',
);

export interface ImageCompressionCaptionExtraction {
  readonly captions: readonly string[];
  readonly text: string;
}

export function extractImageCompressionCaptions(text: string): ImageCompressionCaptionExtraction {
  if (!text.includes(IMAGE_COMPRESSION_CAPTION_OPENING)) return { captions: [], text };
  const captions: string[] = [];
  const remainder = text.replace(CAPTION_PATTERN, (_match, body: string) => {
    captions.push(body);
    return '';
  });
  return { captions, text: remainder };
}
