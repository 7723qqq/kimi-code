let composing = false;
let compositionEndedAt = Number.NEGATIVE_INFINITY;
let installedDocument: Document | null = null;

const COMPOSITION_END_GUARD_MS = 100;

function onCompositionStart(): void {
  composing = true;
  compositionEndedAt = Number.NEGATIVE_INFINITY;
}

function onCompositionEnd(): void {
  composing = false;
  compositionEndedAt = Date.now();
}

export function resetImeComposition(): void {
  composing = false;
  compositionEndedAt = Number.NEGATIVE_INFINITY;
}

function install(): void {
  if (typeof document === 'undefined' || installedDocument === document) return;
  installedDocument = document;
  document.addEventListener('compositionstart', onCompositionStart, true);
  document.addEventListener('compositionend', onCompositionEnd, true);
  document.addEventListener('focusin', resetImeComposition, true);
  document.addEventListener('focusout', resetImeComposition, true);
}

install();

export function isImeKeyEvent(event: KeyboardEvent): boolean {
  install();
  return (
    composing ||
    event.isComposing ||
    event.keyCode === 229 ||
    Date.now() - compositionEndedAt < COMPOSITION_END_GUARD_MS
  );
}
