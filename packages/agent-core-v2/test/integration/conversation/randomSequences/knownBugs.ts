export interface KnownBug {
  readonly issue: string;
  readonly title: string;
}

export const UNDO_DROPS_SETTLED_TOOLS: KnownBug = {
  issue: '091',
  title: 'restoring an undo drops the tool list the undone turn settled',
};

export const KNOWN_BUGS: readonly KnownBug[] = [UNDO_DROPS_SETTLED_TOOLS];
