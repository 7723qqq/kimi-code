import { parseCode } from '../code';
import type { MemoryCode } from '../types';

function isEnoent(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    (error as { readonly code?: unknown }).code === 'ENOENT'
  );
}

export async function loadCodeFile(path: string, defaults: MemoryCode): Promise<MemoryCode> {
  let content: string;
  try {
    content = await Bun.file(path).text();
  } catch (error) {
    if (isEnoent(error)) return defaults;
    throw error;
  }
  return parseCode(content, defaults);
}
