export interface GraphEngineDeps {
  readonly readFile: (path: string, encoding: 'utf8') => Promise<string>;
  readonly stat: (path: string) => Promise<{ isFile(): boolean; size: number; mtimeMs: number }>;
  readonly resolve: (...paths: string[]) => string;
  readonly basename: (path: string) => string;
  readonly yieldToEventLoop: () => Promise<unknown>;
}

export interface GraphEngine {
  clear(): void;
  call(method: string, args: unknown, graphPath: string, displayPath: string): Promise<unknown>;
}

export function createGraphEngineCore(deps: GraphEngineDeps): GraphEngine {
  const MAX_CODE_GRAPH_BYTES = 256 * 1024 * 1024;
  const MAX_CACHED_GRAPHS = 2;
  const MAX_CACHE_BYTES = 256 * 1024 * 1024;
  const DEFAULT_SEARCH_LIMIT = 20;
  const DEFAULT_NEIGHBOR_LIMIT = 40;
  const DEFAULT_QUERY_LIMIT = 40;
  const DEFAULT_PATH_DEPTH = 6;
  const DEFAULT_AFFECTED_DEPTH = 2;
  const DEFAULT_GOD_NODES = 10;
  const DEFAULT_COMMUNITY_LIMIT = 20;
  const MAX_EDGE_SAMPLE = 200;
  const YIELD_EVERY = 20_000;
  const MAX_ECHO_CHARS = 512;

  class CodeGraphUnavailableError extends Error {
    constructor(message: string) {
      super(message);
      this.name = 'CodeGraphUnavailableError';
    }
  }

  class CodeGraphError extends Error {
    constructor(message: string) {
      super(message);
      this.name = 'CodeGraphError';
    }
  }

  type CodeGraphNode = {
    readonly id: string;
    readonly label?: string;
    readonly file_type?: string;
    readonly source_file?: string;
    readonly source_location?: string;
    readonly community?: number | string;
    readonly community_name?: string;
    readonly [key: string]: unknown;
  };

  type CodeGraphLink = {
    readonly source: string;
    readonly target: string;
    readonly relation?: string;
    readonly confidence?: string;
    readonly context?: string;
    readonly source_file?: string;
    readonly source_location?: string;
    readonly [key: string]: unknown;
  };

  type AliasEntry = string | string[];

  interface LoadedCodeGraph {
    readonly path: string;
    readonly nodes: readonly CodeGraphNode[];
    readonly links: readonly CodeGraphLink[];
    readonly directed: boolean;
    readonly nodesById: ReadonlyMap<string, CodeGraphNode>;
    readonly nodeIndexById: ReadonlyMap<string, number>;
    readonly outOffsets: Int32Array;
    readonly outEdges: Int32Array;
    readonly inOffsets: Int32Array;
    readonly inEdges: Int32Array;
    readonly degrees: Int32Array;
    readonly communities: readonly {
      readonly id: string;
      readonly name: string;
      readonly size: number;
    }[];
    readonly schemaVersion?: unknown;
    readonly graphifyVersion?: unknown;
    readonly builtAtCommit?: unknown;
  }

  interface ResolveIndex {
    readonly byAlias: ReadonlyMap<string, AliasEntry>;
    readonly sourceFiles: ReadonlyMap<string, readonly string[]>;
  }

  interface CachedGraph {
    readonly stamp: string;
    readonly bytes: number;
    readonly graph: LoadedCodeGraph;
  }

  interface InflightGraph {
    readonly stamp: string;
    readonly promise: Promise<LoadedCodeGraph>;
  }

  interface ParsedLinks {
    readonly links: CodeGraphLink[];
    readonly sources: number[];
    readonly targets: number[];
    readonly outCounts: Int32Array;
    readonly inCounts: Int32Array;
    readonly degrees: Int32Array;
  }

  const graphCache = new Map<string, CachedGraph>();
  const inflightGraphs = new Map<string, InflightGraph>();
  let graphCacheBytes = 0;
  let resolveIndexes = new WeakMap<LoadedCodeGraph, Promise<ResolveIndex>>();

  function clearCodeGraphCache(): void {
    graphCache.clear();
    inflightGraphs.clear();
    graphCacheBytes = 0;
    resolveIndexes = new WeakMap<LoadedCodeGraph, Promise<ResolveIndex>>();
  }

  function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
  }

  function asString(value: unknown): string | undefined {
    return typeof value === 'string' && value.length > 0 ? value : undefined;
  }

  function asNonEmptyString(value: unknown): string | undefined {
    if (typeof value === 'string') {
      const trimmed = value.trim();
      return trimmed.length > 0 ? trimmed : undefined;
    }
    if (typeof value === 'number' && Number.isFinite(value)) return String(value);
    return undefined;
  }

  function asIdentifierString(value: unknown): string | undefined {
    if (typeof value === 'string') return value.length > 0 ? value : undefined;
    if (typeof value === 'number' && Number.isFinite(value)) return String(value);
    return undefined;
  }

  function clampInt(value: unknown, fallback: number, min: number, max: number): number {
    if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
    return Math.min(Math.max(Math.trunc(value), min), max);
  }

  function errorMessage(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
  }

  function normalizeSourcePath(value: string): string {
    let normalized = value;
    if (normalized.includes('\\')) normalized = normalized.replaceAll('\\', '/');
    if (normalized.includes('//')) normalized = normalized.replaceAll(/\/+/g, '/');
    while (normalized.startsWith('./')) normalized = normalized.slice(2);
    return normalized.toLowerCase();
  }

  function looksLikePath(ref: string): boolean {
    return ref.includes('/') || ref.includes('\\') || /\.[A-Za-z0-9]+$/.test(ref);
  }

  function stripCallSuffix(label: string): string {
    return label.endsWith('()') ? label.slice(0, -2) : label;
  }

  function addAlias(map: Map<string, AliasEntry>, alias: string, nodeId: string): void {
    if (alias.length === 0) return;
    const existing = map.get(alias);
    if (existing === undefined) {
      map.set(alias, nodeId);
      return;
    }
    if (typeof existing === 'string') {
      if (existing !== nodeId) map.set(alias, [existing, nodeId]);
      return;
    }
    if (!existing.includes(nodeId)) existing.push(nodeId);
  }

  function addSourceFile(map: Map<string, string[]>, sourceFile: string, nodeId: string): void {
    const key = normalizeSourcePath(sourceFile);
    if (key.length === 0) return;
    const existing = map.get(key);
    if (existing === undefined) {
      map.set(key, [nodeId]);
      return;
    }
    if (!existing.includes(nodeId)) existing.push(nodeId);
  }

  function parseNodes(raw: unknown): CodeGraphNode[] {
    if (!Array.isArray(raw)) return [];
    const nodes: CodeGraphNode[] = [];
    const seen = new Set<string>();
    for (const item of raw) {
      if (!isRecord(item)) continue;
      const id = asIdentifierString(item['id']);
      if (id === undefined || seen.has(id)) continue;
      seen.add(id);
      if (item['id'] === id) {
        nodes.push(item as CodeGraphNode);
      } else {
        nodes.push({ ...item, id } as CodeGraphNode);
      }
    }
    return nodes;
  }

  async function parseLinks(
    raw: unknown,
    nodeIndexById: ReadonlyMap<string, number>,
    nodeCount: number,
  ): Promise<ParsedLinks> {
    const links: CodeGraphLink[] = [];
    const sources: number[] = [];
    const targets: number[] = [];
    const outCounts = new Int32Array(nodeCount);
    const inCounts = new Int32Array(nodeCount);
    const degrees = new Int32Array(nodeCount);
    if (!Array.isArray(raw)) return { links, sources, targets, outCounts, inCounts, degrees };
    for (let index = 0; index < raw.length; index += 1) {
      const item: unknown = raw[index];
      if (isRecord(item)) {
        const source = asIdentifierString(item['source']);
        const target = asIdentifierString(item['target']);
        if (source !== undefined && target !== undefined) {
          const sourceIndex = nodeIndexById.get(source);
          const targetIndex = nodeIndexById.get(target);
          if (sourceIndex !== undefined && targetIndex !== undefined) {
            if (item['source'] === source && item['target'] === target) {
              links.push(item as CodeGraphLink);
            } else {
              links.push({ ...item, source, target } as CodeGraphLink);
            }
            sources.push(sourceIndex);
            targets.push(targetIndex);
            outCounts[sourceIndex] = (outCounts[sourceIndex] ?? 0) + 1;
            inCounts[targetIndex] = (inCounts[targetIndex] ?? 0) + 1;
            degrees[sourceIndex] = (degrees[sourceIndex] ?? 0) + 1;
            degrees[targetIndex] = (degrees[targetIndex] ?? 0) + 1;
          }
        }
      }
      if ((index + 1) % YIELD_EVERY === 0) await deps.yieldToEventLoop();
    }
    return { links, sources, targets, outCounts, inCounts, degrees };
  }

  function pickRawLinks(data: Record<string, unknown>): unknown {
    const links = data['links'];
    if (Array.isArray(links) && links.length > 0) return links;
    const edges = data['edges'];
    if (Array.isArray(edges) && edges.length > 0) return edges;
    return Array.isArray(links) ? links : edges;
  }

  function buildOffsets(counts: Int32Array): Int32Array {
    const offsets = new Int32Array(counts.length + 1);
    let total = 0;
    for (let index = 0; index < counts.length; index += 1) {
      offsets[index] = total;
      total += counts[index] ?? 0;
    }
    offsets[counts.length] = total;
    return offsets;
  }

  async function buildGraph(path: string, data: Record<string, unknown>): Promise<LoadedCodeGraph> {
    const nodes = parseNodes(data['nodes']);
    const nodesById = new Map<string, CodeGraphNode>();
    const nodeIndexById = new Map<string, number>();
    for (let index = 0; index < nodes.length; index += 1) {
      const node = nodes[index];
      if (node !== undefined) {
        nodesById.set(node.id, node);
        nodeIndexById.set(node.id, index);
      }
    }

    const { links, sources, targets, outCounts, inCounts, degrees } = await parseLinks(
      pickRawLinks(data),
      nodeIndexById,
      nodes.length,
    );
    const nodeCount = nodes.length;
    const communityMembers = new Map<string, { name: string; count: number }>();

    for (let index = 0; index < nodes.length; index += 1) {
      const node = nodes[index];
      if (node !== undefined) {
        const rawCommunity = node['community'];
        if (typeof rawCommunity === 'string' || typeof rawCommunity === 'number') {
          const key = String(rawCommunity);
          const existing = communityMembers.get(key);
          const name = asString(node['community_name']) ?? existing?.name ?? `Community ${key}`;
          if (existing === undefined) communityMembers.set(key, { name, count: 1 });
          else {
            existing.count += 1;
            if (asString(node['community_name']) !== undefined) existing.name = name;
          }
        }
      }
      if ((index + 1) % YIELD_EVERY === 0) await deps.yieldToEventLoop();
    }

    const outOffsets = buildOffsets(outCounts);
    const inOffsets = buildOffsets(inCounts);
    const outEdges = new Int32Array(links.length);
    const inEdges = new Int32Array(links.length);
    const outCursor = outOffsets.slice(0, nodeCount);
    const inCursor = inOffsets.slice(0, nodeCount);
    for (let index = 0; index < links.length; index += 1) {
      const source = sources[index];
      const target = targets[index];
      if (source !== undefined) {
        const position = outCursor[source] ?? 0;
        outEdges[position] = index;
        outCursor[source] = position + 1;
      }
      if (target !== undefined) {
        const position = inCursor[target] ?? 0;
        inEdges[position] = index;
        inCursor[target] = position + 1;
      }
      if ((index + 1) % YIELD_EVERY === 0) await deps.yieldToEventLoop();
    }

    const communities = [...communityMembers.entries()]
      .map(([id, info]) => ({ id, name: info.name, size: info.count }))
      .toSorted((a, b) => b.size - a.size || a.id.localeCompare(b.id));

    const graphMetadata = isRecord(data['graph']) ? data['graph'] : undefined;
    return {
      path,
      nodes,
      links,
      directed: data['directed'] === true,
      nodesById,
      nodeIndexById,
      outOffsets,
      outEdges,
      inOffsets,
      inEdges,
      degrees,
      communities,
      schemaVersion: graphMetadata?.['schema_version'],
      graphifyVersion: graphMetadata?.['graphify_version'],
      builtAtCommit: data['built_at_commit'],
    };
  }

  function putGraphCache(
    resolvedPath: string,
    stamp: string,
    bytes: number,
    graph: LoadedCodeGraph,
  ): void {
    const existing = graphCache.get(resolvedPath);
    if (existing !== undefined) {
      graphCache.delete(resolvedPath);
      graphCacheBytes -= existing.bytes;
    }
    graphCache.set(resolvedPath, { stamp, bytes, graph });
    graphCacheBytes += bytes;
    while (graphCache.size > MAX_CACHED_GRAPHS || graphCacheBytes > MAX_CACHE_BYTES) {
      const oldest = graphCache.keys().next().value;
      if (oldest === undefined) break;
      const entry = graphCache.get(oldest);
      graphCache.delete(oldest);
      if (entry !== undefined) graphCacheBytes -= entry.bytes;
    }
  }

  async function readAndBuildGraph(
    resolvedPath: string,
    displayPath: string,
    stamp: string,
    bytes: number,
  ): Promise<LoadedCodeGraph> {
    let text: string;
    try {
      text = await deps.readFile(resolvedPath, 'utf8');
    } catch (error) {
      throw new CodeGraphError(`failed to read code graph ${displayPath}: ${errorMessage(error)}`);
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch (error) {
      throw new CodeGraphError(`failed to parse code graph ${displayPath}: ${errorMessage(error)}`);
    }
    text = '';
    if (!isRecord(parsed) || !Array.isArray(parsed['nodes'])) {
      throw new CodeGraphError(
        `code graph ${displayPath} is invalid: expected a JSON object with a nodes array`,
      );
    }
    const graph = await buildGraph(resolvedPath, parsed);
    putGraphCache(resolvedPath, stamp, bytes, graph);
    return graph;
  }

  async function loadCodeGraph(path: string, displayPath: string): Promise<LoadedCodeGraph> {
    const resolved = deps.resolve(path);
    let stamp: string;
    let bytes = 0;
    try {
      const info = await deps.stat(resolved);
      if (!info.isFile()) {
        throw new CodeGraphError(`code graph ${displayPath} is not a file`);
      }
      if (info.size > MAX_CODE_GRAPH_BYTES) {
        throw new CodeGraphError(
          `code graph ${displayPath} is ${String(info.size)} bytes, exceeding the ${String(MAX_CODE_GRAPH_BYTES)} byte limit`,
        );
      }
      bytes = info.size;
      stamp = `${String(info.mtimeMs)}:${String(info.size)}`;
    } catch (error) {
      if (error instanceof CodeGraphError) throw error;
      const code = isRecord(error) && typeof error['code'] === 'string' ? error['code'] : undefined;
      if (code === 'ENOENT') {
        throw new CodeGraphUnavailableError(
          `code graph not found at ${displayPath}; build it with /code-graph or run \`graphify extract . --code-only\` (requires the Graphify CLI; see the code-graph skill)`,
        );
      }
      throw new CodeGraphError(
        `failed to access code graph ${displayPath}: ${errorMessage(error)}`,
      );
    }

    const cached = graphCache.get(resolved);
    if (cached !== undefined && cached.stamp === stamp) {
      graphCache.delete(resolved);
      graphCache.set(resolved, cached);
      return cached.graph;
    }

    const inflight = inflightGraphs.get(resolved);
    if (inflight !== undefined && inflight.stamp === stamp) return inflight.promise;

    const promise = readAndBuildGraph(resolved, displayPath, stamp, bytes);
    inflightGraphs.set(resolved, { stamp, promise });
    try {
      return await promise;
    } finally {
      if (inflightGraphs.get(resolved)?.promise === promise) inflightGraphs.delete(resolved);
    }
  }

  function requireNode(graph: LoadedCodeGraph, id: string): CodeGraphNode {
    const node = graph.nodesById.get(id);
    if (node === undefined) {
      throw new CodeGraphError(`internal graph error: node "${id}" is missing`);
    }
    return node;
  }

  function requireLink(graph: LoadedCodeGraph, index: number): CodeGraphLink {
    const link = graph.links[index];
    if (link === undefined) {
      throw new CodeGraphError('internal graph error: link is missing');
    }
    return link;
  }

  function degreeOf(graph: LoadedCodeGraph, id: string): number {
    const index = graph.nodeIndexById.get(id);
    if (index === undefined) return 0;
    return graph.degrees[index] ?? 0;
  }

  function visitEdges(
    graph: LoadedCodeGraph,
    id: string,
    direction: 'out' | 'in',
    visit: (index: number) => void,
  ): void {
    const nodeIndex = graph.nodeIndexById.get(id);
    if (nodeIndex === undefined) return;
    const offsets = direction === 'out' ? graph.outOffsets : graph.inOffsets;
    const edges = direction === 'out' ? graph.outEdges : graph.inEdges;
    const start = offsets[nodeIndex] ?? 0;
    const end = offsets[nodeIndex + 1] ?? start;
    for (let position = start; position < end; position += 1) {
      const edgeIndex = edges[position];
      if (edgeIndex !== undefined) visit(edgeIndex);
    }
  }

  function collectEdgeIndices(
    graph: LoadedCodeGraph,
    id: string,
    direction: 'out' | 'in',
  ): number[] {
    const indices: number[] = [];
    visitEdges(graph, id, direction, (index) => indices.push(index));
    return indices;
  }

  function compactNode(graph: LoadedCodeGraph, node: CodeGraphNode): Record<string, unknown> {
    const compact: Record<string, unknown> = { id: node.id, degree: degreeOf(graph, node.id) };
    const keys = [
      'label',
      'file_type',
      'source_file',
      'source_location',
      'community',
      'community_name',
    ] as const;
    for (const key of keys) {
      const value = node[key];
      if (value !== undefined) compact[key] = value;
    }
    return compact;
  }

  function compactLink(link: CodeGraphLink): Record<string, unknown> {
    const compact: Record<string, unknown> = { source: link.source, target: link.target };
    const keys = ['relation', 'confidence', 'context', 'source_file', 'source_location'] as const;
    for (const key of keys) {
      const value = link[key];
      if (value !== undefined) compact[key] = value;
    }
    return compact;
  }

  function tokenize(text: string): string[] {
    const lower = text.toLowerCase();
    const tokens = new Set<string>();
    for (const match of lower.matchAll(/[a-z0-9_]+/g)) {
      const token = match[0];
      if (token.length > 0) tokens.add(token);
    }
    for (const match of lower.matchAll(/[\u3400-\u9FFF]+/g)) {
      const run = match[0];
      tokens.add(run);
      if (run.length > 1) {
        for (let index = 0; index < run.length - 1; index += 1) {
          tokens.add(run.slice(index, index + 2));
        }
      }
      for (const char of run) tokens.add(char);
    }
    if (tokens.size === 0) {
      const fallback = lower.trim();
      if (fallback.length > 0) tokens.add(fallback);
    }
    return [...tokens];
  }

  function scoreNode(
    graph: LoadedCodeGraph,
    node: CodeGraphNode,
    tokens: readonly string[],
    phrase: string,
  ): number {
    const label = (asString(node['label']) ?? '').toLowerCase();
    const id = node.id.toLowerCase();
    const sourceFile = (asString(node['source_file']) ?? '').toLowerCase();
    const communityName = (asString(node['community_name']) ?? '').toLowerCase();
    let score = 0;
    if (phrase.length > 0) {
      if (label === phrase || id === phrase) score += 100;
      else if (label.includes(phrase)) score += 40;
      else if (id.includes(phrase)) score += 25;
      else if (sourceFile.includes(phrase)) score += 12;
    }
    for (const token of tokens) {
      const inLabel = label.includes(token);
      const inId = id.includes(token);
      const inSource = sourceFile.includes(token);
      const inCommunity = communityName.includes(token);
      if (!inLabel && !inId && !inSource && !inCommunity) continue;
      if (label === token || stripCallSuffix(label) === token) score += 30;
      else if (inLabel) score += 14;
      if (id === token) score += 20;
      else if (inId) score += 8;
      if (inSource) score += 6;
      if (inCommunity) score += 2;
      score += 1;
    }
    if (score === 0) return 0;
    return score + Math.min(degreeOf(graph, node.id), 20) * 0.25;
  }

  function describeCandidates(ids: readonly string[], graph: LoadedCodeGraph): string {
    return ids
      .slice(0, 8)
      .map((id) => {
        const node = graph.nodesById.get(id);
        const label = node === undefined ? undefined : asString(node['label']);
        const source = node === undefined ? undefined : asString(node['source_file']);
        return `${id}${label === undefined ? '' : ` (${label})`}${source === undefined ? '' : ` [${source}]`}`;
      })
      .join(', ');
  }

  function pickFileCandidate(
    graph: LoadedCodeGraph,
    ids: readonly string[],
    ref: string,
  ): string | undefined {
    if (ids.length === 1) return ids[0];
    const fileHubs = ids.filter((id) => isFileHubNode(requireNode(graph, id)));
    if (fileHubs.length === 1) return fileHubs[0];
    if (fileHubs.length > 1) {
      throw new CodeGraphError(
        `ambiguous source file "${ref}"; candidates: ${describeCandidates(fileHubs, graph)}`,
      );
    }
    const l1 = ids.filter((id) => requireNode(graph, id)['source_location'] === 'L1');
    if (l1.length === 1) return l1[0];
    return undefined;
  }

  async function buildResolveIndex(graph: LoadedCodeGraph): Promise<ResolveIndex> {
    const byAlias = new Map<string, AliasEntry>();
    const sourceFiles = new Map<string, string[]>();
    for (let index = 0; index < graph.nodes.length; index += 1) {
      const node = graph.nodes[index];
      if (node !== undefined) {
        const label = asString(node['label']);
        if (label !== undefined) {
          const lowerLabel = label.toLowerCase();
          addAlias(byAlias, lowerLabel, node.id);
          addAlias(byAlias, stripCallSuffix(lowerLabel), node.id);
        }
        const normLabel = asString(node['norm_label']);
        if (normLabel !== undefined) addAlias(byAlias, normLabel.toLowerCase(), node.id);
        const sourceFile = asString(node['source_file']);
        if (sourceFile !== undefined) addSourceFile(sourceFiles, sourceFile, node.id);
      }
      if ((index + 1) % YIELD_EVERY === 0) await deps.yieldToEventLoop();
    }
    return { byAlias, sourceFiles };
  }

  function ensureResolveIndex(graph: LoadedCodeGraph): Promise<ResolveIndex> {
    const existing = resolveIndexes.get(graph);
    if (existing !== undefined) return existing;
    const promise = buildResolveIndex(graph);
    resolveIndexes.set(graph, promise);
    return promise;
  }

  async function resolveNodeId(graph: LoadedCodeGraph, raw: unknown): Promise<string> {
    const ref = asNonEmptyString(raw);
    if (ref === undefined) {
      throw new CodeGraphError('a node reference (id, label, or source file) is required');
    }
    if (graph.nodesById.has(ref)) return ref;
    const index = await ensureResolveIndex(graph);
    const alias = index.byAlias.get(ref.toLowerCase());
    if (alias !== undefined) {
      if (typeof alias === 'string') return alias;
      if (alias.length === 1) return alias[0] as string;
      throw new CodeGraphError(
        `ambiguous node "${ref}"; candidates: ${describeCandidates(alias, graph)}`,
      );
    }
    if (looksLikePath(ref)) {
      const normalized = normalizeSourcePath(ref);
      const direct = index.sourceFiles.get(normalized);
      if (direct !== undefined && direct.length > 0) {
        const picked = pickFileCandidate(graph, direct, ref);
        if (picked !== undefined) return picked;
        throw new CodeGraphError(
          `ambiguous source file "${ref}"; candidates: ${describeCandidates(direct, graph)}`,
        );
      }
      const suffixMatches: string[] = [];
      for (const [sourceKey, ids] of index.sourceFiles) {
        if (sourceKey.endsWith(`/${normalized}`) || normalized.endsWith(`/${sourceKey}`)) {
          suffixMatches.push(...ids);
        }
      }
      if (suffixMatches.length > 0) {
        const picked = pickFileCandidate(graph, suffixMatches, ref);
        if (picked !== undefined) return picked;
        throw new CodeGraphError(
          `ambiguous source file "${ref}"; candidates: ${describeCandidates(suffixMatches, graph)}`,
        );
      }
    }
    throw new CodeGraphError(`node not found: "${ref}"`);
  }

  function requireArgsRecord(command: string, args: unknown): Record<string, unknown> {
    if (isRecord(args)) return args;
    throw new CodeGraphError(`graph.${command} expects an options object`);
  }

  function infoResult(graph: LoadedCodeGraph, displayPath: string): Record<string, unknown> {
    const result: Record<string, unknown> = {
      path: displayPath,
      nodes: graph.nodes.length,
      links: graph.links.length,
      directed: graph.directed,
      communities: graph.communities.length,
      cache_entries: graphCache.size,
    };
    if (graph.schemaVersion !== undefined) result['schema_version'] = graph.schemaVersion;
    if (graph.graphifyVersion !== undefined) result['graphify_version'] = graph.graphifyVersion;
    if (graph.builtAtCommit !== undefined) result['built_at_commit'] = graph.builtAtCommit;
    return result;
  }

  async function searchResult(
    graph: LoadedCodeGraph,
    args: unknown,
  ): Promise<Record<string, unknown>> {
    let text: string | undefined;
    let record: Record<string, unknown> = {};
    if (typeof args === 'string') {
      text = asNonEmptyString(args);
    } else {
      record = requireArgsRecord('search', args);
      text = asNonEmptyString(record['text'] ?? record['query']);
    }
    if (text === undefined) {
      throw new CodeGraphError('graph.search requires { text: string, limit?: number }');
    }
    const limit = clampInt(record['limit'], DEFAULT_SEARCH_LIMIT, 1, 100);
    const tokens = tokenize(text);
    const phrase = text.trim().toLowerCase();
    const scored: { node: CodeGraphNode; score: number }[] = [];
    for (let index = 0; index < graph.nodes.length; index += 1) {
      const node = graph.nodes[index];
      if (node !== undefined) {
        const score = scoreNode(graph, node, tokens, phrase);
        if (score > 0) scored.push({ node, score });
      }
      if ((index + 1) % YIELD_EVERY === 0) await deps.yieldToEventLoop();
    }
    const ranked = scored.toSorted(
      (a, b) => b.score - a.score || a.node.id.localeCompare(b.node.id),
    );
    return {
      text: text.slice(0, MAX_ECHO_CHARS),
      matches: ranked.slice(0, limit).map((entry) => {
        const match = compactNode(graph, entry.node);
        match['score'] = Math.round(entry.score * 100) / 100;
        return match;
      }),
    };
  }

  async function nodeResult(
    graph: LoadedCodeGraph,
    args: unknown,
  ): Promise<Record<string, unknown>> {
    const record = typeof args === 'string' ? { node: args } : requireArgsRecord('node', args);
    const rawRef = record['node'] ?? record['id'] ?? record['label'];
    const id = await resolveNodeId(graph, rawRef);
    const node = requireNode(graph, id);
    const limit = clampInt(record['limit'], 100, 1, 200);
    const outgoingIndices = collectEdgeIndices(graph, id, 'out');
    const incomingIndices = collectEdgeIndices(graph, id, 'in');
    return {
      node: compactNode(graph, node),
      incoming_count: incomingIndices.length,
      outgoing_count: outgoingIndices.length,
      incoming: incomingIndices
        .slice(0, limit)
        .map((index) => compactLink(requireLink(graph, index))),
      outgoing: outgoingIndices
        .slice(0, limit)
        .map((index) => compactLink(requireLink(graph, index))),
    };
  }

  function incidentEdges(
    graph: LoadedCodeGraph,
    nodeId: string,
  ): { next: string; index: number }[] {
    const steps: { next: string; index: number }[] = [];
    visitEdges(graph, nodeId, 'out', (index) => {
      steps.push({ next: requireLink(graph, index).target, index });
    });
    visitEdges(graph, nodeId, 'in', (index) => {
      steps.push({ next: requireLink(graph, index).source, index });
    });
    return steps;
  }

  function collectNeighborhood(
    graph: LoadedCodeGraph,
    seeds: readonly string[],
    depth: number,
    limit: number,
    followDirection: 'both' | 'incoming' | 'outgoing',
    relation?: string,
  ): { visited: string[]; distances: Map<string, number>; edges: number[] } {
    const distances = new Map<string, number>();
    const visited: string[] = [];
    const edges = new Set<number>();
    const relationFilter = relation?.toLowerCase();
    const queue: string[] = [];
    for (const seed of seeds) {
      if (visited.length >= limit) break;
      if (!graph.nodesById.has(seed) || distances.has(seed)) continue;
      distances.set(seed, 0);
      visited.push(seed);
      queue.push(seed);
    }
    const matchesRelation = (index: number): boolean => {
      if (relationFilter === undefined) return true;
      return (requireLink(graph, index).relation ?? '').toLowerCase() === relationFilter;
    };
    let head = 0;
    while (head < queue.length && visited.length < limit) {
      const current = queue[head] as string;
      head += 1;
      const currentDistance = distances.get(current) ?? 0;
      if (currentDistance >= depth) continue;
      const steps: { next: string; index: number }[] = [];
      if (followDirection === 'both' || followDirection === 'outgoing') {
        visitEdges(graph, current, 'out', (index) => {
          steps.push({ next: requireLink(graph, index).target, index });
        });
      }
      if (followDirection === 'both' || followDirection === 'incoming') {
        visitEdges(graph, current, 'in', (index) => {
          steps.push({ next: requireLink(graph, index).source, index });
        });
      }
      for (const step of steps) {
        if (visited.length >= limit) break;
        if (!matchesRelation(step.index)) continue;
        if (distances.has(step.next)) continue;
        distances.set(step.next, currentDistance + 1);
        visited.push(step.next);
        queue.push(step.next);
      }
    }
    const visitedSet = new Set(visited);
    for (const nodeId of visited) {
      if (edges.size >= MAX_EDGE_SAMPLE) break;
      for (const step of incidentEdges(graph, nodeId)) {
        const link = requireLink(graph, step.index);
        if (!visitedSet.has(link.source) || !visitedSet.has(link.target)) continue;
        if (!matchesRelation(step.index)) continue;
        edges.add(step.index);
        if (edges.size >= MAX_EDGE_SAMPLE) break;
      }
    }
    return { visited, distances, edges: [...edges] };
  }

  function neighborView(
    graph: LoadedCodeGraph,
    visited: readonly string[],
    distances: ReadonlyMap<string, number>,
    edges: readonly number[],
  ): { nodes: Record<string, unknown>[]; links: Record<string, unknown>[] } {
    return {
      nodes: visited.map((id) => {
        const node = compactNode(graph, requireNode(graph, id));
        node['distance'] = distances.get(id) ?? 0;
        return node;
      }),
      links: edges.map((index) => compactLink(requireLink(graph, index))),
    };
  }

  async function neighborsResult(
    graph: LoadedCodeGraph,
    args: unknown,
  ): Promise<Record<string, unknown>> {
    const record = typeof args === 'string' ? { node: args } : requireArgsRecord('neighbors', args);
    const id = await resolveNodeId(graph, record['node'] ?? record['id'] ?? record['label']);
    const depth = clampInt(record['depth'], 1, 1, 4);
    const limit = clampInt(record['limit'], DEFAULT_NEIGHBOR_LIMIT, 1, 200);
    const neighborhood = collectNeighborhood(graph, [id], depth, limit, 'both');
    const view = neighborView(
      graph,
      neighborhood.visited,
      neighborhood.distances,
      neighborhood.edges,
    );
    return { node: compactNode(graph, requireNode(graph, id)), ...view };
  }

  async function pathResult(
    graph: LoadedCodeGraph,
    args: unknown,
  ): Promise<Record<string, unknown>> {
    const record = requireArgsRecord('path', args);
    const fromId = await resolveNodeId(graph, record['from'] ?? record['source']);
    const toId = await resolveNodeId(graph, record['to'] ?? record['target']);
    const maxDepth = clampInt(record['maxDepth'], DEFAULT_PATH_DEPTH, 1, 10);
    const directed = typeof record['directed'] === 'boolean' ? record['directed'] : graph.directed;
    const previous = new Map<string, { node: string; edge: number }>();
    const distance = new Map<string, number>([[fromId, 0]]);
    const queue: string[] = [fromId];
    let head = 0;
    let found = fromId === toId;
    while (head < queue.length && !found) {
      const current = queue[head] as string;
      head += 1;
      const currentDistance = distance.get(current) ?? 0;
      if (currentDistance >= maxDepth) continue;
      const steps: { next: string; edge: number }[] = [];
      visitEdges(graph, current, 'out', (index) => {
        steps.push({ next: requireLink(graph, index).target, edge: index });
      });
      if (!directed) {
        visitEdges(graph, current, 'in', (index) => {
          steps.push({ next: requireLink(graph, index).source, edge: index });
        });
      }
      for (const step of steps) {
        if (distance.has(step.next)) continue;
        distance.set(step.next, currentDistance + 1);
        previous.set(step.next, { node: current, edge: step.edge });
        if (step.next === toId) {
          found = true;
          break;
        }
        queue.push(step.next);
      }
    }
    const pathNodes: string[] = [];
    const pathEdges: number[] = [];
    if (found) {
      let cursor: string | undefined = toId;
      while (cursor !== undefined) {
        pathNodes.push(cursor);
        const parent = previous.get(cursor);
        if (parent === undefined) break;
        pathEdges.push(parent.edge);
        cursor = parent.node;
      }
      pathNodes.reverse();
      pathEdges.reverse();
    }
    return {
      found,
      from: compactNode(graph, requireNode(graph, fromId)),
      to: compactNode(graph, requireNode(graph, toId)),
      distance: found ? pathNodes.length - 1 : null,
      nodes: pathNodes.map((id) => compactNode(graph, requireNode(graph, id))),
      links: pathEdges.map((index) => compactLink(requireLink(graph, index))),
    };
  }

  async function affectedResult(
    graph: LoadedCodeGraph,
    args: unknown,
  ): Promise<Record<string, unknown>> {
    const record = typeof args === 'string' ? { node: args } : requireArgsRecord('affected', args);
    const id = await resolveNodeId(graph, record['node'] ?? record['id'] ?? record['label']);
    const depth = clampInt(record['depth'], DEFAULT_AFFECTED_DEPTH, 1, 4);
    const limit = clampInt(record['limit'], DEFAULT_NEIGHBOR_LIMIT, 1, 200);
    const relation = asString(record['relation']);
    const relationFilter = relation?.toLowerCase();
    const distances = new Map<string, number>([[id, 0]]);
    const via = new Map<string, { relation?: string }>();
    const edges = new Set<number>();
    const visited = [id];
    const queue = [id];
    let head = 0;
    while (head < queue.length && visited.length < limit) {
      const current = queue[head] as string;
      head += 1;
      const currentDistance = distances.get(current) ?? 0;
      if (currentDistance >= depth) continue;
      const steps: { next: string; index: number }[] = [];
      visitEdges(graph, current, 'in', (index) => {
        steps.push({ next: requireLink(graph, index).source, index });
      });
      if (!graph.directed) {
        visitEdges(graph, current, 'out', (index) => {
          steps.push({ next: requireLink(graph, index).target, index });
        });
      }
      for (const step of steps) {
        if (visited.length >= limit) break;
        const link = requireLink(graph, step.index);
        if (
          relationFilter !== undefined &&
          (link.relation ?? '').toLowerCase() !== relationFilter
        ) {
          continue;
        }
        if (distances.has(step.next)) continue;
        distances.set(step.next, currentDistance + 1);
        via.set(step.next, { relation: link.relation });
        edges.add(step.index);
        visited.push(step.next);
        queue.push(step.next);
      }
    }
    return {
      node: compactNode(graph, requireNode(graph, id)),
      count: visited.length - 1,
      nodes: visited.map((nodeId) => {
        const entry = compactNode(graph, requireNode(graph, nodeId));
        entry['distance'] = distances.get(nodeId) ?? 0;
        const hops = via.get(nodeId);
        if (hops?.relation !== undefined) entry['via_relation'] = hops.relation;
        return entry;
      }),
      links: [...edges].map((index) => compactLink(requireLink(graph, index))),
    };
  }

  async function queryResult(
    graph: LoadedCodeGraph,
    args: unknown,
  ): Promise<Record<string, unknown>> {
    let question: string | undefined;
    let record: Record<string, unknown> = {};
    if (typeof args === 'string') {
      question = asNonEmptyString(args);
    } else {
      record = requireArgsRecord('query', args);
      question = asNonEmptyString(record['question'] ?? record['text']);
    }
    if (question === undefined) {
      throw new CodeGraphError(
        'graph.query requires { question: string, depth?: number, limit?: number }',
      );
    }
    const depth = clampInt(record['depth'], 2, 1, 4);
    const limit = clampInt(record['limit'], DEFAULT_QUERY_LIMIT, 1, 120);
    const tokens = tokenize(question);
    const phrase = question.trim().toLowerCase();
    const scored: { node: CodeGraphNode; score: number }[] = [];
    for (let index = 0; index < graph.nodes.length; index += 1) {
      const node = graph.nodes[index];
      if (node !== undefined) {
        const score = scoreNode(graph, node, tokens, phrase);
        if (score > 0) scored.push({ node, score });
      }
      if ((index + 1) % YIELD_EVERY === 0) await deps.yieldToEventLoop();
    }
    const seeds = scored
      .toSorted((a, b) => b.score - a.score || a.node.id.localeCompare(b.node.id))
      .slice(0, Math.min(5, limit))
      .map((entry) => entry.node.id);
    if (seeds.length === 0) {
      return { question: question.slice(0, MAX_ECHO_CHARS), seeds: [], nodes: [], links: [] };
    }
    const neighborhood = collectNeighborhood(graph, seeds, depth, limit, 'both');
    const view = neighborView(
      graph,
      neighborhood.visited,
      neighborhood.distances,
      neighborhood.edges,
    );
    return {
      question: question.slice(0, MAX_ECHO_CHARS),
      seeds: seeds.map((id) => compactNode(graph, requireNode(graph, id))),
      ...view,
    };
  }

  function isFileHubNode(node: CodeGraphNode): boolean {
    const sourceFile = asString(node['source_file']);
    const label = asString(node['label']);
    if (sourceFile === undefined || label === undefined) return false;
    const normalizedSource = sourceFile.replaceAll('\\', '/');
    const normalizedLabel = label.replaceAll('\\', '/');
    const base = deps.basename(normalizedSource);
    return (
      normalizedLabel === base ||
      normalizedLabel === normalizedSource ||
      (normalizedLabel.includes('/') && normalizedSource.endsWith(`/${normalizedLabel}`))
    );
  }

  function isExternalNode(node: CodeGraphNode): boolean {
    return node['external'] === true || node['type'] === 'external';
  }

  function godNodesResult(graph: LoadedCodeGraph, args: unknown): Record<string, unknown> {
    const record = args === undefined ? {} : requireArgsRecord('god_nodes', args);
    const top = clampInt(record['top'], DEFAULT_GOD_NODES, 1, 50);
    const includeFiles = record['includeFiles'] === true;
    const includeExternal = record['includeExternal'] === true;
    const ranked = graph.nodes
      .filter(
        (node) =>
          (includeFiles || !isFileHubNode(node)) && (includeExternal || !isExternalNode(node)),
      )
      .map((node) => ({ node, degree: degreeOf(graph, node.id) }))
      .filter((entry) => entry.degree > 0)
      .toSorted((a, b) => b.degree - a.degree || a.node.id.localeCompare(b.node.id))
      .slice(0, top)
      .map((entry) => {
        const node = compactNode(graph, entry.node);
        node['degree'] = entry.degree;
        return node;
      });
    return { top, nodes: ranked };
  }

  function communitiesResult(graph: LoadedCodeGraph, args: unknown): Record<string, unknown> {
    const record = args === undefined ? {} : requireArgsRecord('communities', args);
    const limit = clampInt(record['limit'], DEFAULT_COMMUNITY_LIMIT, 1, 100);
    return {
      total: graph.communities.length,
      communities: graph.communities.slice(0, limit),
    };
  }

  async function call(
    method: string,
    args: unknown,
    graphPath: string,
    displayPath: string,
  ): Promise<unknown> {
    const graph = await loadCodeGraph(graphPath, displayPath);
    switch (method) {
      case 'info':
        return infoResult(graph, displayPath);
      case 'search':
        return searchResult(graph, args);
      case 'node':
        return nodeResult(graph, args);
      case 'neighbors':
        return neighborsResult(graph, args);
      case 'path':
        return pathResult(graph, args);
      case 'affected':
        return affectedResult(graph, args);
      case 'query':
        return queryResult(graph, args);
      case 'god_nodes':
        return godNodesResult(graph, args);
      case 'communities':
        return communitiesResult(graph, args);
      default:
        throw new CodeGraphError(`unknown graph method "${method}"`);
    }
  }

  return { clear: clearCodeGraphCache, call };
}
