import fs from 'node:fs/promises';

const sleep = (ms: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, ms);
  });

export interface RenameReplaceOptions {
  retries?: number;
  baseDelayMs?: number;
}

export async function retryEperm<T>(
  op: () => Promise<T>,
  opts: RenameReplaceOptions = {},
): Promise<T> {
  const retries = opts.retries ?? 100;
  const base = opts.baseDelayMs ?? 20;
  for (let attempt = 0; ; attempt++) {
    try {
      return await op();
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'EPERM' || attempt >= retries) throw error;
      await sleep(base + Math.floor(Math.random() * (base + 10)));
    }
  }
}

export function withWindowsEpermRetry<T>(
  op: () => Promise<T>,
  opts: RenameReplaceOptions = {},
): Promise<T> {
  if (process.platform !== 'win32') return op();
  return retryEperm(op, opts);
}

export function renameReplace(
  src: string,
  dst: string,
  opts: RenameReplaceOptions = {},
): Promise<void> {
  return withWindowsEpermRetry(() => fs.rename(src, dst), opts);
}
