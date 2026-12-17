Find files by glob pattern, sorted by modification time (most recent first). Glob finds paths; use Read on relevant matches before editing or concluding.

Matches are files only. Use `ls` for directory entries, including empty directories. A pattern like `**/fixtures/**` finds files inside matching directories, not the directories themselves.

Good patterns:
- `*.ts` — recursive from the search root; `src/*.ts` — only directly inside `src/`
- `src/**/*.ts` — recursive beneath `src/`
- `*.{ts,tsx}` and `{src,test}/**/*.ts` — brace expansion

Follow returned continuation offsets with unchanged search arguments. If results are partial, narrow the search and retry.

Avoid broad searches in dependency or build-output directories, especially with `include_ignored`; prefer a narrow `path` or `pattern`.
