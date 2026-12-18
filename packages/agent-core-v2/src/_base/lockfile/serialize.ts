export function createSerializer(): <T>(fn: () => Promise<T>) => Promise<T> {
  let chain: Promise<void> = Promise.resolve();
  return async function serialized<T>(fn: () => Promise<T>): Promise<T> {
    const prev = chain;
    let done!: () => void;
    chain = new Promise<void>((resolve) => {
      done = resolve;
    });
    await prev;
    try {
      return await fn();
    } finally {
      done();
    }
  };
}
