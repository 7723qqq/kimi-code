export function sliceOnCodePointBoundary(text: string, end: number): string {
  if (end >= text.length) return text;
  let boundary = end;
  if (boundary > 0) {
    const codePoint = text.codePointAt(boundary - 1);
    if (codePoint !== undefined && (codePoint > 0xffff || isHighSurrogate(codePoint))) boundary -= 1;
  }
  return text.slice(0, boundary);
}

export function codePointBoundaryStart(text: string, start: number): number {
  if (start > 0 && start < text.length) {
    const atStart = text.codePointAt(start);
    const before = text.codePointAt(start - 1);
    if (
      atStart !== undefined &&
      before !== undefined &&
      isLowSurrogate(atStart) &&
      (before > 0xffff || isHighSurrogate(before))
    ) {
      return start + 1;
    }
  }
  return start;
}

function isHighSurrogate(codeUnit: number): boolean {
  return codeUnit >= 0xd800 && codeUnit <= 0xdbff;
}

function isLowSurrogate(codeUnit: number): boolean {
  return codeUnit >= 0xdc00 && codeUnit <= 0xdfff;
}
