export interface WorkGraphNode {
  readonly id: string;
  readonly label: string;
  readonly filePath: string;
  readonly dependsOn?: readonly string[];
  readonly exportedSymbols?: readonly string[];
}

export interface WorkGraphEdge {
  readonly from: string;
  readonly to: string;
}

export interface WorkGraphDag {
  readonly nodes: ReadonlyMap<string, WorkGraphNode>;
  readonly dependencies: ReadonlyMap<string, ReadonlySet<string>>;
  readonly dependents: ReadonlyMap<string, ReadonlySet<string>>;
  readonly topologicalOrder: readonly string[];
  readonly hasCycle: boolean;
}

export interface OrphanModuleFinding {
  readonly filePath: string;
  readonly exportedSymbols: readonly string[];
  readonly reason: string;
}

export interface WiringCheckResult {
  readonly ok: boolean;
  readonly orphanModules: readonly OrphanModuleFinding[];
}

export const WORK_GRAPH_CONVENTIONS_MAX_LINES = 50;

const ENTRYPOINT_OR_NON_ORPHAN_RE =
  /(?:^|\/)(?:index|main|mod|lib|cli|app|server|worker|entry)\.[cm]?[jt]sx?$|(?:\.(?:test|spec|d)\.[cm]?[jt]sx?$)|(?:^|\/)(?:tests?|__tests__|scripts?)\//i;

const SOURCE_MODULE_RE = /\.(?:[cm]?[jt]sx?|rs|py)$/i;

const TS_EXPORT_SYMBOL_RE =
  /^\+(?!\+).*\bexport\s+(?:async\s+)?(?:function|class|const|let|var|enum)\s+([A-Za-z_][A-Za-z0-9_]*)/;

const RUST_EXPORT_SYMBOL_RE =
  /^\+(?!\+).*\bpub(?:\([^)]*\))?\s+(?:async\s+)?(?:fn|struct|enum|trait|const|static)\s+([A-Za-z_][A-Za-z0-9_]*)/;

const PY_EXPORT_SYMBOL_RE =
  /^\+(?!\+)\s*(?:async\s+)?(?:def|class)\s+([A-Za-z][A-Za-z0-9_]*)/;

function directoryOf(filePath: string): string {
  const normalized = filePath.replaceAll('\\', '/');
  const idx = normalized.lastIndexOf('/');
  return idx <= 0 ? '.' : normalized.slice(0, idx);
}

function stemOf(filePath: string): string {
  const normalized = filePath.replaceAll('\\', '/');
  const base = normalized.slice(normalized.lastIndexOf('/') + 1);
  return base.replace(/\.[^.]+$/, '');
}

export class WorkGraphScheduler {
  private dag: WorkGraphDag = {
    nodes: new Map(),
    dependencies: new Map(),
    dependents: new Map(),
    topologicalOrder: [],
    hasCycle: false,
  };

  buildDag(items: readonly WorkGraphNode[]): WorkGraphDag {
    const nodes = new Map<string, WorkGraphNode>();
    const dependencies = new Map<string, Set<string>>();
    const dependents = new Map<string, Set<string>>();

    for (const item of items) {
      nodes.set(item.id, item);
      dependencies.set(item.id, new Set());
      dependents.set(item.id, new Set());
    }

    for (const item of items) {
      for (const dep of item.dependsOn ?? []) {
        if (!nodes.has(dep) || dep === item.id) continue;
        dependencies.get(item.id)!.add(dep);
        dependents.get(dep)!.add(item.id);
      }
    }

    const inDegree = new Map<string, number>();
    const queue: string[] = [];
    for (const [id, deps] of dependencies) {
      inDegree.set(id, deps.size);
      if (deps.size === 0) queue.push(id);
    }

    const order: string[] = [];
    while (queue.length > 0) {
      const current = queue.shift()!;
      order.push(current);
      for (const dependentId of dependents.get(current) ?? []) {
        const nextDeg = (inDegree.get(dependentId) ?? 1) - 1;
        inDegree.set(dependentId, nextDeg);
        if (nextDeg === 0) {
          queue.push(dependentId);
        }
      }
    }

    const hasCycle = order.length < nodes.size;
    if (hasCycle) {
      for (const id of nodes.keys()) {
        if (!order.includes(id)) {
          order.push(id);
        }
      }
    }

    this.dag = {
      nodes,
      dependencies,
      dependents,
      topologicalOrder: order,
      hasCycle,
    };
    return this.dag;
  }

  nextBottomUpCluster(
    completedIds: ReadonlySet<string>,
    blockedIds: ReadonlySet<string> = new Set(),
    maxClusterSize = 4,
  ): readonly WorkGraphNode[] {
    const ready: WorkGraphNode[] = [];
    for (const id of this.dag.topologicalOrder) {
      if (completedIds.has(id) || blockedIds.has(id)) continue;
      const deps = this.dag.dependencies.get(id);
      const allDepsDone =
        deps === undefined || [...deps].every((depId) => completedIds.has(depId));
      if (!allDepsDone) continue;
      const node = this.dag.nodes.get(id);
      if (node !== undefined) ready.push(node);
    }
    if (ready.length === 0) return [];

    const anchorDir = directoryOf(ready[0]!.filePath);
    const sameDir = ready.filter((node) => directoryOf(node.filePath) === anchorDir);
    const limit = Math.max(1, maxClusterSize);
    if (sameDir.length > 0) {
      return sameDir.slice(0, limit);
    }
    return ready.slice(0, limit);
  }

  invalidateDependentsOnExportChange(
    changedIdOrPath: string,
    changedExports: readonly string[] = [],
  ): readonly string[] {
    let sourceId: string | undefined;
    if (this.dag.nodes.has(changedIdOrPath)) {
      sourceId = changedIdOrPath;
    } else {
      const normalized = changedIdOrPath.replaceAll('\\', '/').toLowerCase();
      for (const [id, node] of this.dag.nodes) {
        const nodePath = node.filePath.replaceAll('\\', '/').toLowerCase();
        if (nodePath === normalized || nodePath.endsWith(`/${normalized}`)) {
          sourceId = id;
          break;
        }
      }
    }
    if (sourceId === undefined) return [];

    const sourceNode = this.dag.nodes.get(sourceId);
    if (
      changedExports.length > 0 &&
      sourceNode?.exportedSymbols !== undefined &&
      sourceNode.exportedSymbols.length > 0
    ) {
      const exportedSet = new Set(sourceNode.exportedSymbols);
      const touchesExport = changedExports.some((sym) => exportedSet.has(sym));
      if (!touchesExport) return [];
    }

    const visited = new Set<string>();
    const queue: string[] = [...(this.dag.dependents.get(sourceId) ?? [])];
    while (queue.length > 0) {
      const current = queue.shift()!;
      if (visited.has(current)) continue;
      visited.add(current);
      for (const next of this.dag.dependents.get(current) ?? []) {
        if (!visited.has(next)) queue.push(next);
      }
    }
    return [...visited];
  }

  injectConventions(
    conventions: readonly string[],
    maxLines = WORK_GRAPH_CONVENTIONS_MAX_LINES,
  ): string {
    const cap = Math.max(1, Math.min(maxLines, WORK_GRAPH_CONVENTIONS_MAX_LINES));
    const lines: string[] = [];
    for (const entry of conventions) {
      for (const rawLine of entry.split(/\r?\n/)) {
        const trimmed = rawLine.trim();
        if (trimmed.length === 0) continue;
        lines.push(trimmed);
        if (lines.length >= cap) {
          return lines.join('\n');
        }
      }
    }
    return lines.join('\n');
  }
}

export function checkWiringAndOrphans(
  diffText: string,
  extraReferenceTexts: readonly string[] = [],
): WiringCheckResult {
  if (diffText.trim().length === 0) {
    return { ok: true, orphanModules: [] };
  }

  const sections = diffText.split(/(?=^diff --git )/m).filter((s) => s.trim().length > 0);
  const sectionByFile = new Map<string, string>();
  const newModuleExports = new Map<string, Set<string>>();

  for (const section of sections) {
    const header = /^diff --git a\/(.+?) b\/(.+)$/m.exec(section);
    if (header === null) continue;
    const relPath = (header[2] ?? header[1] ?? '').trim().replaceAll('\\', '/');
    sectionByFile.set(relPath, section);

    if (!SOURCE_MODULE_RE.test(relPath) || ENTRYPOINT_OR_NON_ORPHAN_RE.test(relPath)) {
      continue;
    }

    const isNewFile =
      /^new file mode /m.test(section) ||
      /^--- \/dev\/null$/m.test(section) ||
      !/^--- a\//m.test(section);
    if (!isNewFile) continue;

    const symbols = new Set<string>();
    for (const line of section.split(/\r?\n/)) {
      if (!line.startsWith('+') || line.startsWith('+++')) continue;
      const tsMatch = TS_EXPORT_SYMBOL_RE.exec(line);
      if (tsMatch?.[1] !== undefined) symbols.add(tsMatch[1]);
      const rustMatch = RUST_EXPORT_SYMBOL_RE.exec(line);
      if (rustMatch?.[1] !== undefined) symbols.add(rustMatch[1]);
      const pyMatch = PY_EXPORT_SYMBOL_RE.exec(line);
      if (pyMatch?.[1] !== undefined && !pyMatch[1].startsWith('_')) symbols.add(pyMatch[1]);
    }

    if (symbols.size > 0) {
      newModuleExports.set(relPath, symbols);
    }
  }

  const orphanModules: OrphanModuleFinding[] = [];
  for (const [filePath, symbols] of newModuleExports) {
    const stem = stemOf(filePath);
    const otherDiffText = [...sectionByFile.entries()]
      .filter(([otherPath]) => otherPath !== filePath)
      .map(([, content]) => content)
      .join('\n');
    const corpus = `${otherDiffText}\n${extraReferenceTexts.join('\n')}`;

    const stemReferenced =
      stem.length >= 2 && new RegExp(`(?:^|[^A-Za-z0-9_])${stem}(?:[^A-Za-z0-9_]|$)`).test(corpus);
    const symbolReferenced = [...symbols].some((sym) =>
      new RegExp(`\\b${sym}\\b`).test(corpus),
    );

    if (!stemReferenced && !symbolReferenced) {
      orphanModules.push({
        filePath,
        exportedSymbols: [...symbols],
        reason: `Newly added module "${filePath}" exports [${[...symbols].slice(0, 4).join(', ')}] but is not imported or wired anywhere.`,
      });
    }
  }

  return {
    ok: orphanModules.length === 0,
    orphanModules,
  };
}
