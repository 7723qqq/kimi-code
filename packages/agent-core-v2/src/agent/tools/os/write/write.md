Create, append to, or replace a file entirely. Use Write for new files or genuine full-file replacements; for a small change to an existing file use Edit instead.

- Read an existing file before overwriting it.
- Never regenerate a whole file to apply a localized fix; rewrite loses prior context and risks regressions. Use Edit for the affected lines.
- Do not create unsolicited documentation files (`*.md` write-ups, `README`s, summaries) unless asked or required (e.g. the plan-mode plan file, a mandated changeset).
- Write ignores the Read/Edit line-number view. NEVER include line prefixes.
- Write outputs content literally, including supplied line endings: \n stays LF, \r\n stays CRLF.
- For a new file too large for one call, write the first chunk, then append only each new chunk. Append adds no newline.
