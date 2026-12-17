---
"@moonshot-ai/app-client": patch
"@moonshot-ai/app-components": patch
---

Extract pinned ordering, workspace file actions and file diff loading into the `usePinnedOrdering`, `useWorkspaceFiles` and `useFileDiffs` composables; the client stores keep only the primitive state mutations, and the client facade and file tree sidebar read the actions from the composables.
