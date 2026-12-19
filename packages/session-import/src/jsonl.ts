import { zstdDecompressionStream } from '#/zstd';

export async function* readJsonLines(path: string): AsyncGenerator<string> {
  const source = Bun.file(path);
  const stream = path.endsWith('.zst')
    ? source.stream().pipeThrough(zstdDecompressionStream())
    : source.stream();
  const decoder = new TextDecoder('utf8');
  let pending: string[] = [];
  for await (const chunk of stream) {
    const text = decoder.decode(chunk, { stream: true });
    let start = 0;
    while (start <= text.length) {
      const end = text.indexOf('\n', start);
      if (end < 0) {
        const tail = text.slice(start);
        if (tail.length > 0) pending.push(tail);
        break;
      }
      let line =
        pending.length === 0 ? text.slice(start, end) : pending.join('') + text.slice(start, end);
      if (line.endsWith('\r')) line = line.slice(0, -1);
      yield line;
      pending = [];
      start = end + 1;
    }
  }
  const tail = pending.join('') + decoder.decode();
  if (tail.length > 0) {
    yield tail.endsWith('\r') ? tail.slice(0, -1) : tail;
  }
}
