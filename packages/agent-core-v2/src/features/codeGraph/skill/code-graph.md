---
name: code-graph
description: "Use for codebase architecture, call-chain, impact, or dependency questions — query the workspace code graph through run_code's read-only graphify API before reading many files; also covers building and refreshing graphify-out/graph.json."
---

# Code graph (`code-graph`)

Use the local code graph to answer architecture, call-chain, dependency, and impact questions without reading dozens of files. The graph is built by Graphify into `graphify-out/graph.json` at the workspace root and queried through the read-only `graphify` object available inside `run_code` programs.

## When to use it

- Architecture questions: what the main modules are, which nodes are hubs, how components connect.
- Call-chain and dependency questions: who calls or references a symbol, shortest path between two nodes.
- Impact analysis before refactoring: reverse traversal from a function, class, file, or module.
- Prefer plain `Grep`/`Read` when a single targeted text search answers the question cheaper.

## Query inside `run_code`

Start with `graphify.info()` to confirm the graph exists, then combine lookups in one program. The `graphify` object is read-only and cached in a background worker; each query is bounded (at most 200 graph calls and 256 KB per call/result). Node references accept an id, a label, or a source path; ambiguous references throw an error listing candidate ids.

```js
const info = await graphify.info();
if (info.nodes === 0) return info;
const hits = await graphify.search({ text: 'runCodeInSubprocess', limit: 5 });
const impact = await graphify.affected({
  node: 'runCodeInSubprocess',
  depth: 2,
  relation: 'calls',
});
const path = await graphify.path({ from: 'RunCodeTool', to: 'runCodeInSubprocess' });
return { info, hits: hits.matches, impact: impact.nodes, path: path.nodes };
```

Methods:

- `await graphify.info()` — graph path, node/link counts, `directed`, community count, metadata.
- `await graphify.search({ text, limit? })` — ranked node matches by label, id, source path, community.
- `await graphify.node({ node, limit? })` — compact node plus incoming/outgoing edges with relations.
- `await graphify.neighbors({ node, depth?, limit? })` — bounded undirected neighborhood (`depth` 1–4).
- `await graphify.path({ from, to, maxDepth?, directed? })` — shortest path; `directed` defaults to the graph flag.
- `await graphify.affected({ node, depth?, relation?, limit? })` — impact set; directed graphs walk incoming edges (callers/importers), undirected graphs walk both directions.
- `await graphify.query({ question, depth?, limit? })` — keyword seeds plus bounded neighborhood for open questions.
- `await graphify.god_nodes({ top?, includeFiles?, includeExternal? })` — highest-degree symbols (file hubs and external refs excluded by default).
- `await graphify.communities({ limit? })` — community summary; empty when the graph was built without clustering.

If the graph is missing, calls throw `code graph not found at graphify-out/graph.json`. Building or refreshing requires the Graphify CLI (`uv tool install graphifyy` or `pip install graphifyy`; verify with `graphify --version`). From the workspace root:

```bash
graphify extract . --code-only
```

Refresh after code changes with `graphify update .`, or rebuild with `graphify extract . --code-only --force`. `graphify-out/` is normally gitignored.

## Reading the results

- `relation` names tell you the edge kind (`calls`, `imports`, `contains`, `references`, …); pass `relation` to `affected` to filter noise.
- Default `graphify extract` output is undirected (`directed: false` in `info`); `path` and `affected` then traverse both directions. Use `--directed` when building if you need strict source→target semantics.
- A node's `source_file` and `source_location` point at the definition; read that region with `Read` only after the graph narrows the search.
- `search` ranks labels and ids highest; if a name is common (`run`, `Value`), add a second token or scope by file path.
