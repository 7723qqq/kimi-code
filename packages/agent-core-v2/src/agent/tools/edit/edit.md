Perform exact replacements in existing files. Use Edit for every change to an existing file; reserve Write for new files or complete replacements.

- Read the file (or the affected region with surrounding context) before editing. Never edit from Grep snippets alone; a match is a lead, not the file content.
- Copy exact file text including indentation. Omit Read line numbers, the separator tab and status text.
- `old_string` must be unique unless `replace_all` is set. If `old_string` is ambiguous or fails to match, re-read the exact region and retry with a tighter anchor instead of rewriting the whole file.
- Keep each edit focused on the requested change; do not regenerate a whole file for a local change.
