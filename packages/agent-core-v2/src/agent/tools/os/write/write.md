Create, append to, or replace a file entirely.

- Use Write only for new files, complete replacements, or content with little continuity.
- Do not create unsolicited documentation files (`*.md` write-ups, `README`s, summaries) unless asked or required (e.g. the plan-mode plan file, a mandated changeset).
- Read before overwriting an existing file.
- Write ignores the Read/Edit line-number view. NEVER include line prefixes.
- Write outputs content literally, including supplied line endings: \n stays LF, \r\n stays CRLF.
- For new content too large for one call, overwrite the first chunk, then append subsequent chunks. Never chunk Write to modify an existing file.
