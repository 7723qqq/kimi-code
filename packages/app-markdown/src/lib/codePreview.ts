import { getMarkdown } from 'markstream-vue';

export function markdownFenceSources(text: string): string[] {
  if (!/(?:`{3,}|~{3,})[ \t]*(?:markdown|md)\b/i.test(text)) return [];
  return getMarkdown('markdown-code-preview').parse(text, {})
    .filter(token => token.type === 'fence' && /^(?:markdown|md)(?:\s|$)/i.test(token.info.trim()))
    .map(token => token.content);
}

export function codeFileReferences(text: string) {
  if (!/(?:`{3,}|~{3,})[ \t]*[\w+-]+[ \t]+\S/.test(text)) return [];
  return getMarkdown('markdown-code-preview').parse(text, {})
    .filter(token => token.level === 0 && (token.type === 'code_block' || token.type === 'fence'))
    .map(token => {
      const match = /^[\w+-]+\s+(?:filename=|title=)?(?:"([^"\r\n]+)"|([^\s"']+))$/i.exec(token.info.trim());
      const reference = match?.[1] ?? match?.[2];
      if (!reference) return null;
      const parts = /^([^:#?<>|\u0000-\u001F]+?)(?:(?:#L|:)([1-9]\d*))?$/.exec(reference);
      const path = parts?.[1]?.replaceAll('\\', '/');
      if (!path || path.startsWith('/') || path.startsWith('~') || path.split('/').includes('..')) return null;
      const line = parts?.[2] === undefined ? undefined : Number(parts[2]);
      if (line !== undefined && !Number.isSafeInteger(line)) return null;
      return { path, line };
    });
}

export function isMarkdownCodeHeader(title: string | null | undefined, caption: string | null | undefined): boolean {
  const matches = (text: string | null | undefined) => text != null && ['markdown', 'md'].includes(text.trim().toLowerCase());
  return matches(title) || matches(caption);
}
