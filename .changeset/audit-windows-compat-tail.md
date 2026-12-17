---
"@moonshot-ai/kimi-code": patch
---

Fix the remaining Windows-only issues: the status line now runs commands whose executable path is quoted, the footer shows worktree subpaths with native separators, file updates replace the target without deleting it first, relocated skill paths keep their separator style, and deleting a watched folder no longer raises an error.
